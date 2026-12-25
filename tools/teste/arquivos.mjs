// Ajuda dos testes 6 e 7 (arquivos grandes): conversa de mentira que passa de uma cópia para a outra,
// arquivos de teste e a "etiqueta" de verdade (a mesma que vai para o Firebase).
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { directFromDb, directToDb, addNote, dropNote } from '../../src/direct-att.js';

export const MB = 1024 * 1024;
export const CHAT = 'txt-teste';

// A cópia de teste lembra, entre uma rodada e outra, o que ofereceu e o que faltava baixar: começa do zero.
export function zera(...profiles) {
  const n = Number(process.env.SP_N) || '';
  for (const p of profiles) fs.rmSync(path.join(os.tmpdir(), `screenplay-${p}${n}`, 'big-files.json'), { force: true });
}

// Conversa em memória dentro da cópia: o que ela manda fica em __sai até o teste levar para a outra.
const FAKE = `(() => {
  if (window.__msgs) return true;
  const c = SPAuth.chat; const cbs = {}; window.__msgs = {}; window.__sai = [];
  const key = (t) => t.did || t.cid; const lista = (k) => [...(__msgs[k] || [])];
  const conta = (k) => { for (const cb of cbs[k] || []) cb(lista(k), false); };
  window.__poe = (k, m) => { (__msgs[k] = __msgs[k] || []).push(m); conta(k); };
  c.watch = (t, cb) => { const k = key(t); (cbs[k] = cbs[k] || new Set()).add(cb); setTimeout(() => cb(lista(k), false), 0); return () => cbs[k].delete(cb); };
  c.announce = async () => ({ fid: 'f' + (Math.random().toString(36).slice(2) + Math.random().toString(36).slice(2)).slice(0, 19).padEnd(19, '0') });
  c.upload = async (t, parts, p) => { p && p(1); return { fid: 'pequeno' + Date.now(), chunks: parts.length }; };
  c.send = async (t, text, att) => { const m = { id: 'm' + Math.random().toString(36).slice(2), uid: G.uid, name: S.myName, text: String(text || ''), att: att || null, r: {}, at: Date.now(), pending: false }; __sai.push({ k: key(t), m }); __poe(key(t), m); };
  c.remove = async (t, m) => { const k = key(t); __msgs[k] = lista(k).filter((x) => x.id !== m.id); conta(k); };
  return true; })()`;
export async function conversa(page, grupo = true) {
  await page.eval(FAKE);
  // A lista de mensagens já aberta estava ligada na conversa vazia do kit: abre de novo.
  if (grupo) await page.eval(`stopMessages(); openChat('${CHAT}'); true`);
  await page.until(`G.view === 'chat' && M.loaded`, 10000, 'conversa aberta');
}

// Confere a etiqueta com as mesmas exigências do firestore.rules (validAtt e validMsg).
export function cabeNasRegras(att, text) {
  const so = (o, l) => Object.keys(o).every((k) => l.includes(k));
  return att.name.length >= 1 && att.name.length <= 120 && Number.isInteger(att.size) && att.size >= 0 && att.size <= 8388608
    && att.mime.length <= 100 && att.fid.length >= 1 && att.fid.length <= 40 && Number.isInteger(att.chunks) && att.chunks >= 1 && att.chunks <= 16
    && att.kind === 'file' && so(att, ['kind', 'name', 'size', 'mime', 'fid', 'chunks']) && text.length <= 2000;
}
// Leva as mensagens novas de uma cópia para a outra, passando pelo formato que fica gravado no Firebase.
export async function leva(de, para) {
  const novas = await de.eval('__sai.splice(0)');
  const gravadas = [];
  for (const { k, m } of novas) {
    let msg = m;
    if (m.att && m.att.kind === 'direct') {
      const att = directToDb(m.att);
      const text = addNote(m.text, m.att.size);
      gravadas.push({ att, text });
      msg = { ...m, text: dropNote(text), att: { kind: 'direct', name: att.name, fid: att.fid, chunks: 1, ...directFromDb(att.mime) } };
    }
    if (para) await para.eval(`__poe(${JSON.stringify(k)}, ${JSON.stringify(msg)}); true`);
  }
  return { novas: novas.map((x) => x.m), gravadas };
}

// Arquivo de teste; devolve o sha256. Até 64 MB, tudo aleatório. Os grandes são "esparsos": cada MB tem uma marca
// própria e o resto é zero, sem ocupar o disco (gravar GBs a cada teste deixa o SSD lento e o teste falha à toa).
export function cria(caminho, bytes) {
  const cheio = bytes <= 64 * MB;
  const bloco = cheio ? crypto.randomBytes(MB) : Buffer.alloc(MB);
  const hash = crypto.createHash('sha256');
  fs.closeSync(fs.openSync(caminho, 'w'));
  if (!cheio) spawnSync('fsutil', ['sparse', 'setflag', caminho], { windowsHide: true });
  const fd = fs.openSync(caminho, 'r+');
  fs.ftruncateSync(fd, bytes);
  for (let at = 0, n = 0; at < bytes; at += MB, n++) {
    if (!cheio) crypto.randomFillSync(bloco, 0, 4096);
    bloco.writeUInt32LE(n, 0);
    bloco.writeUInt32LE(n * 7919, MB - 8);
    const p = bloco.subarray(0, Math.min(MB, bytes - at));
    if (cheio) fs.writeSync(fd, p, 0, p.length, at);
    else {
      fs.writeSync(fd, p, 0, Math.min(4096, p.length), at);
      if (p.length === MB) fs.writeSync(fd, p, MB - 8, 8, at + MB - 8);
    }
    hash.update(p);
  }
  fs.closeSync(fd);
  return hash.digest('hex');
}
export function sha(caminho) {
  const hash = crypto.createHash('sha256');
  const fd = fs.openSync(caminho, 'r');
  const b = Buffer.allocUnsafe(4 * MB);
  for (let n; (n = fs.readSync(fd, b, 0, b.length, null)) > 0;) hash.update(b.subarray(0, n));
  fs.closeSync(fd);
  return hash.digest('hex');
}
// Põe arquivos do disco na bandeja do chat, como se tivessem sido escolhidos no botão "+".
export async function anexa(page, caminhos) {
  const r = await page.send('Runtime.evaluate', { expression: `(() => { const i = document.createElement('input'); i.type = 'file'; i.multiple = true; return i; })()` });
  const { objectId } = r.result;
  await page.send('DOM.setFileInputFiles', { files: caminhos, objectId });
  await page.send('Runtime.callFunctionOn', { objectId, functionDeclaration: 'function () { addFiles(this.files); }' });
}
// O cartão do arquivo, como aparece na tela.
export const cartao = (page, nome) => page.eval(`(() => { const el = [...document.querySelectorAll('.mfile.big')].filter((e) => e.querySelector('b').textContent === ${JSON.stringify(nome)}).at(-1);
  if (!el) return null; const b = el.querySelector('button'); const bar = el.querySelector('.mf-bar');
  return { texto: el.querySelector('small').textContent, botao: b.classList.contains('hidden') ? '' : b.textContent, barra: bar.classList.contains('hidden') ? '' : bar.firstChild.style.width }; })()`);
export const clica = (page, nome) => page.eval(`[...document.querySelectorAll('.mfile.big')].filter((e) => e.querySelector('b').textContent === ${JSON.stringify(nome)}).at(-1).querySelector('button').click(); true`);
export const baixado = (page, nome) => `[...BIG.downs.values()].some((d) => d.name === ${JSON.stringify(nome)} && d.state === 'done')`;
// Retrato do que está acontecendo, para entender uma falha.
export const retrato = (page) => page.eval(`JSON.stringify({ eu: G.uid, peer: BIG.peer && { id: BIG.peer.id, aberto: BIG.peer.open, caiu: BIG.peer.disconnected }, abrindo: !!BIG.opening,
  ofereco: [...BIG.shares.values()].map((s) => s.name + (s.ok ? '' : ' (sumiu)')), mandando: [...BIG.ups.values()].map((u) => u.name + ' ' + u.done), ligados: [...BIG.sessions].map((s) => s.key || 'sem conferir'),
  baixando: [...BIG.downs.values()].map((d) => [d.name, d.state, d.why, d.got + '/' + d.size, d.peer]) })`).catch((e) => 'sem resposta: ' + e.message);
export const toasts = (page) => page.eval(`[...document.querySelectorAll('#toasts .toast')].map((t) => t.textContent).join(' | ')`);
