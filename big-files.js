// Arquivos grandes do chat (mais de 8 MB, até 1 GB): vão direto do PC de quem manda para o de quem baixa.
// Este lado só mexe no disco: lê o arquivo original e grava o que chega. Quem liga um PC ao outro é a
// página (big-transfer.js). O que este PC oferece e o que falta baixar ficam em userData/big-files.json,
// para continuar de onde parou depois de fechar o app.
const { app, dialog, ipcMain, powerSaveBlocker } = require('electron');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const fsp = fs.promises;
const BIG_MAX = 1024 ** 3;
const SEG = 1024 * 1024;               // lê e grava de 1 em 1 MB
const SPARE = 64 * SEG;                // folga que precisa sobrar no disco
const KEEP_PART = 30 * 24 * 3600000;   // download parado há mais de 30 dias: apaga o pedaço
const FID = /^[A-Za-z0-9_-]{6,40}$/;
const SHA = /^[A-Za-z0-9_-]{43}$/;

let db = null;             // { peer: { id, token }, shares: { fid: … }, downs: { fid: … } }
let saveTimer = null;
const bits = new Map();    // fid -> Buffer: 1 bit por MB já gravado (do que está baixando agora)
const offers = new Map();  // arquivo já conferido, esperando a mensagem sair
const reading = new Map(); // fid -> { fh, timer }   arquivo meu aberto para mandar
const writing = new Map(); // fid -> Promise<fh>     pedaço aberto para gravar

const dbFile = () => path.join(app.getPath('userData'), 'big-files.json');
function rand(n) {
  const abc = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
  return Array.from({ length: n }, () => abc[crypto.randomInt(abc.length)]).join('');
}
function load() {
  if (db) return db;
  let old = {};
  try { old = JSON.parse(fs.readFileSync(dbFile(), 'utf8')) || {}; } catch { /* primeira vez */ }
  const obj = (v) => (v && typeof v === 'object' && !Array.isArray(v) ? v : {});
  db = { peer: obj(old.peer), shares: obj(old.shares), downs: obj(old.downs) };
  if (!/^[A-Za-z0-9]{16}$/.test(db.peer.id || '')) {
    db.peer = { id: rand(16), token: rand(16) };   // o "endereço" deste PC para quem vai baixar
    save();
  }
  return db;
}
function save() {
  clearTimeout(saveTimer);
  saveTimer = null;
  if (!db) return;
  for (const [fid, b] of bits) if (db.downs[fid]) db.downs[fid].have = b.toString('base64');
  try {
    // Grava ao lado e troca: se o PC desligar no meio, o arquivo antigo continua inteiro.
    fs.writeFileSync(`${dbFile()}.novo`, JSON.stringify(db));
    fs.renameSync(`${dbFile()}.novo`, dbFile());
  } catch (err) { console.warn('[arquivo grande]', err.message); }
}
function saveSoon() { if (!saveTimer) saveTimer = setTimeout(save, 2000); }

const segCount = (size) => Math.ceil(size / SEG);
const segSize = (size, seg) => Math.min(SEG, size - seg * SEG);
const safeName = (name) => path.basename(String(name || 'arquivo')).replace(/[<>:"|?*\u0000-\u001f]/g, '_').trim().slice(0, 150) || 'arquivo';
const fail = (code) => Object.assign(new Error(code), { code });

// Impressão digital do arquivo. De 1 em 1 MB, para não segurar o resto do app.
async function hashFile(file, onProgress) {
  const hash = crypto.createHash('sha256');
  const fh = await fsp.open(file, 'r');
  try {
    const buf = Buffer.allocUnsafe(SEG);
    let at = 0;
    for (;;) {
      const { bytesRead } = await fh.read(buf, 0, SEG, at);
      if (!bytesRead) break;
      hash.update(buf.subarray(0, bytesRead));
      at += bytesRead;
      onProgress(at);
    }
  } finally {
    await fh.close();
  }
  return hash.digest('base64url');
}
// Avisa a página do andamento, no máximo 10 vezes por segundo.
function progressTo(sender, key, size) {
  let last = 0;
  return (at) => {
    const now = Date.now();
    if (now - last < 100 && at < size) return;
    last = now;
    if (!sender.isDestroyed()) sender.send('tav:big-progress', { key, p: size ? at / size : 1 });
  };
}

// ---------------- quem manda ----------------
const same = (st, s) => st.isFile() && st.size === s.size && Math.abs(st.mtimeMs - s.mtime) < 2;

async function offer(sender, file, key) {
  if (!file) return { error: 'path' };
  try {
    const st = await fsp.stat(file);
    if (!st.isFile()) return { error: 'folder' };
    if (st.size > BIG_MAX) return { error: 'size' };
    const sha = await hashFile(file, progressTo(sender, key, st.size));
    if (!same(await fsp.stat(file), { size: st.size, mtime: st.mtimeMs })) return { error: 'changed' };
    const id = rand(12);
    offers.set(id, { path: file, size: st.size, mtime: st.mtimeMs, sha });
    return { id, size: st.size, sha };
  } catch (err) {
    return { error: err.code === 'ENOENT' ? 'gone' : err.code || 'read' };
  }
}
function share(id, fid, info) {
  const o = offers.get(id);
  if (!o || !FID.test(fid)) return false;
  offers.delete(id);
  load().shares[fid] = { ...o, uid: String(info.uid), t: info.t, name: String(info.name), at: Date.now(), got: {} };
  save();
  return true;
}
async function openSame(s) {
  let fh;
  try { fh = await fsp.open(s.path, 'r'); } catch { throw fail('gone'); }
  if (same(await fh.stat(), s)) return fh;
  await fh.close();
  throw fail('changed');
}
function closeRead(fid) {
  const o = reading.get(fid);
  if (!o) return;
  reading.delete(fid);
  clearTimeout(o.timer);
  o.fh.then((fh) => fh.close()).catch(() => {});
}
// Um pedaço do meu arquivo (ou { error } se ele mudou, foi movido ou apagado).
async function read(fid, at, len) {
  const s = load().shares[fid];
  if (!s) return { error: 'gone' };
  if (!reading.has(fid)) reading.set(fid, { fh: openSame(s), timer: null });
  const o = reading.get(fid);
  clearTimeout(o.timer);
  o.timer = setTimeout(() => closeRead(fid), 30000);
  try {
    const fh = await o.fh;
    const buf = Buffer.allocUnsafe(Math.max(0, Math.min(SEG, Number(len) || 0)));
    const { bytesRead } = await fh.read(buf, 0, buf.length, Number(at) || 0);
    return buf.subarray(0, bytesRead);
  } catch (err) {
    closeRead(fid);
    return { error: err.code === 'changed' ? 'changed' : 'gone' };
  }
}

// ---------------- quem baixa ----------------
const pub = (fid, d) => ({
  fid, name: d.name, size: d.size, peer: d.peer, from: d.from, author: d.author, sha: d.sha, done: !!d.done, path: d.done ? d.path : '',
  have: bits.has(fid) ? bits.get(fid).toString('base64') : d.have || '',
});
function bitsOf(fid, d) {
  if (!bits.has(fid)) {
    const b = Buffer.alloc(Math.ceil(segCount(d.size) / 8));
    Buffer.from(d.have || '', 'base64').copy(b);
    bits.set(fid, b);
  }
  return bits.get(fid);
}
async function freeSpace(dir) {
  try {
    const st = await fsp.statfs(dir);
    return st.bavail * st.bsize;
  } catch { return Infinity; }   // não deu para saber: tenta assim mesmo
}
// O pedaço fica ao lado do arquivo final, com um nome que ainda não existe (nunca mexe em arquivo dos outros).
async function newPart(target) {
  for (let i = 1; i < 50; i++) {
    const part = `${target}${i > 1 ? `.${i}` : ''}.baixando`;
    try {
      await (await fsp.open(part, 'wx')).close();
      return part;
    } catch (err) {
      if (err.code !== 'EEXIST') throw err;
    }
  }
  throw fail('EEXIST');
}
async function saveAs(win, a) {
  if (!a || !FID.test(a.fid) || !SHA.test(a.sha) || !(a.size > 0) || !Number.isInteger(a.size)) return { error: 'bad' };
  let target = '';
  // Testes: TAV_SAVE_DIR=pasta salva direto nela, sem a janela "Salvar como".
  if (process.env.TAV_SAVE_DIR) {
    target = path.join(process.env.TAV_SAVE_DIR, safeName(a.name));
  } else {
    const r = await dialog.showSaveDialog(win, { defaultPath: path.join(app.getPath('downloads'), safeName(a.name)) });
    if (r.canceled || !r.filePath) return null;
    target = r.filePath;
  }
  const free = await freeSpace(path.dirname(target));
  if (free < a.size + SPARE) return { error: 'space', free };
  await drop(a.fid);   // sobra de uma tentativa anterior do mesmo arquivo
  let part;
  try { part = await newPart(target); } catch (err) { return { error: err.code || 'write' }; }
  const d = {
    uid: String(a.uid), name: String(a.name), size: a.size, sha: a.sha, peer: String(a.peer), from: String(a.from),
    author: String(a.author), path: target, part, have: '', at: Date.now(),
  };
  load().downs[a.fid] = d;
  save();
  return pub(a.fid, d);
}
async function write(fid, seg, data) {
  const d = load().downs[fid];
  if (!d || d.done) return { error: 'gone' };
  if (!Number.isInteger(seg) || seg < 0 || seg >= segCount(d.size) || !data || data.byteLength !== segSize(d.size, seg)) return { error: 'bad' };
  try {
    if (!writing.has(fid)) writing.set(fid, fsp.open(d.part, 'r+'));
    const fh = await writing.get(fid);
    await fh.write(data, 0, data.byteLength, seg * SEG);
  } catch (err) {
    await closeWrite(fid);
    return { error: err.code || 'write' };
  }
  bitsOf(fid, d)[seg >> 3] |= 1 << (seg & 7);
  saveSoon();
  return true;
}
async function closeWrite(fid) {
  const p = writing.get(fid);
  if (!p) return;
  writing.delete(fid);
  try { await (await p).close(); } catch { /* já fechou */ }
}
// Tudo chegou: confere com a impressão digital que veio na mensagem e põe o nome certo.
async function finish(sender, fid) {
  const d = load().downs[fid];
  if (!d) return { error: 'gone' };
  await closeWrite(fid);
  try {
    if (await hashFile(d.part, progressTo(sender, fid, d.size)) !== d.sha) {
      bits.delete(fid);
      d.have = '';
      save();
      return { error: 'hash' };
    }
    for (let i = 0; ; i++) {
      try { await fsp.rename(d.part, d.path); break; } catch (err) {
        if (i >= 10 || !['EPERM', 'EBUSY', 'EACCES'].includes(err.code)) throw err;   // antivírus olhando: espera um pouco
        await new Promise((r) => setTimeout(r, 400));
      }
    }
  } catch (err) {
    if (err.code !== 'ENOENT') return { error: err.code || 'write' };
    // Apagaram ou moveram o pedaço no meio do download: recomeça num novo.
    bits.delete(fid);
    d.have = '';
    try { d.part = await newPart(d.path); } catch (e) { return { error: e.code || 'write' }; }
    save();
    return { error: 'part' };
  }
  bits.delete(fid);
  delete d.have;
  delete d.part;
  d.done = true;
  save();
  return { path: d.path };
}
// Desiste (ou esquece) um download: apaga só o pedaço incompleto, nunca um arquivo pronto.
async function drop(fid) {
  const d = load().downs[fid];
  if (!d) return;
  await closeWrite(fid);
  bits.delete(fid);
  delete db.downs[fid];
  save();
  if (!d.done && d.part) await fsp.unlink(d.part).catch(() => {});
}

// O que é desta conta: o que ofereço (e se o arquivo continua lá) e o que estou baixando ou já baixei.
async function list(uid) {
  const { peer, shares, downs } = load();
  const soon = (p, other) => Promise.race([p, new Promise((r) => setTimeout(r, 1500, other))]);   // disco de rede fora do ar não segura
  const mine = Object.entries(shares).filter(([, s]) => s.uid === uid);
  const out = { peer, shares: [], downs: [] };
  out.shares = await Promise.all(mine.map(async ([fid, s]) => ({
    fid, t: s.t, name: s.name, size: s.size, got: s.got || {}, ok: await soon(fsp.stat(s.path).then((st) => same(st, s), () => false), true),
  })));
  for (const [fid, d] of Object.entries(downs)) {
    if (d.uid !== uid) continue;
    const file = d.done ? d.path : d.part;
    const st = await soon(fsp.stat(file).catch(() => null), undefined);
    if (d.done && st === null) { await drop(fid); continue; }                    // apagou ou moveu: dá para baixar de novo
    if (!d.done && Date.now() - d.at > KEEP_PART) { await drop(fid); continue; }
    if (!d.done && st === null) {                                                // sumiu o pedaço: recomeça do zero
      d.have = '';
      try { d.part = await newPart(d.path); } catch { await drop(fid); continue; }
    }
    out.downs.push(pub(fid, d));
  }
  return out;
}

// ---------------- ligação com a página ----------------
let moving = 0;        // transferências acontecendo agora
let blocker = null;
function setMoving(n) {
  moving = Math.max(0, Number(n) || 0);
  if (moving && blocker === null) blocker = powerSaveBlocker.start('prevent-app-suspension');   // o PC não dorme no meio
  else if (!moving && blocker !== null) { powerSaveBlocker.stop(blocker); blocker = null; }
}
function register(getWindow) {
  ipcMain.handle('tav:big-offer', (e, file, key) => offer(e.sender, String(file || ''), String(key)));
  ipcMain.handle('tav:big-share', (_e, id, fid, info) => share(String(id), String(fid), info || {}));
  ipcMain.handle('tav:big-unshare', (_e, fid) => {
    if (!load().shares[fid]) return;
    closeRead(fid);
    delete db.shares[fid];
    save();
  });
  ipcMain.handle('tav:big-got', (_e, fid, uid, name) => {
    const s = load().shares[fid];
    if (!s) return;
    s.got = { ...s.got, [String(uid)]: String(name) };
    save();
  });
  ipcMain.handle('tav:big-read', (_e, fid, at, len) => read(String(fid), at, len));
  ipcMain.handle('tav:big-list', (_e, uid) => list(String(uid)));
  ipcMain.handle('tav:big-save', (_e, a) => saveAs(getWindow(), a));
  ipcMain.handle('tav:big-write', (_e, fid, seg, data) => write(String(fid), seg, data));
  ipcMain.handle('tav:big-finish', (e, fid) => finish(e.sender, String(fid)));
  ipcMain.handle('tav:big-drop', (_e, fid) => drop(String(fid)));
  ipcMain.on('tav:big-moving', (_e, n) => setMoving(n));
  app.on('will-quit', () => { if (saveTimer) save(); });
}

module.exports = { register, busy: () => moving > 0, safeName };
