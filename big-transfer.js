'use strict';

// Arquivos grandes do chat (mais de 8 MB, até 1 GB): vão direto do PC de quem mandou para o de quem baixa.
// Nada fica na nuvem (o banco gratuito tem 1 GB no total), então quem mandou precisa estar com o app aberto.
//
// Como funciona:
//  - Quem mandou fica atendendo num Peer próprio deste PC; o endereço dele vai na mensagem.
//  - Quem baixa liga para esse Peer, mostra a credencial da conta (a mesma conferência das salas) e combina,
//    por essa ligação, até 8 conexões só de dados.
//  - Quem baixa PEDE blocos de 16 KB e regula quantos pedidos ficam no ar por um "eco" 20 vezes por segundo:
//    se o eco demora mais que o normal, a fila do roteador está enchendo, então pede menos. Medido numa internet
//    simulada de 100 Mbps: uma conexão sem esse freio despenca para 1–6 Mbps; com ele, 94. Com 0,1% de perda,
//    uma conexão dá 15 e oito dão 87. E o ping de quem manda não vai às alturas.
//  - Quem está transmitindo dá a vez para a imagem: o arquivo só usa a internet que sobra (bigYield).
//  - Grava de 1 em 1 MB e lembra o que já chegou: se cair, continua de onde parou, até depois de fechar o app.
// O disco (ler, gravar, conferir) fica em big-files.js.

const BIG_MAX = 1024 ** 3;             // 1 GB
const BIG_PREFIX = 'screenplay-f1-';
const BIG_BLOCK = 16 * 1024;           // cada pedido
const BIG_SEG = 1024 * 1024;           // cada gravação
const BIG_PER = BIG_SEG / BIG_BLOCK;
const BIG_LINES = 8;                   // conexões de dados ao mesmo tempo
const BIG_AIR = 512;                   // máximo de pedidos no ar (8 MB)
const BIG_QUEUE = 50;                  // fila que pode ficar no roteador (ms): enche a internet sem estragar o ping
const BIG_QUEUE_SHY = 20;              // idem com alguém transmitindo ou assistindo
const BIG_STALL = 15000;               // nada chegando nesse tempo = caiu
// O eco vai numa faixa própria da ligação de controle, sem reenvio: só mede o caminho, não espera os dados.
const BIG_ECHO = { negotiated: true, id: 500, ordered: false, maxRetransmits: 0 };
const BIG_SLOW = 6e6;                  // transmitindo ou assistindo: no máximo 48 Mbps para o arquivo

const BIG = {
  uid: '', me: null,       // minha conta e o endereço deste PC ({ id, token })
  peer: null, opening: null, retry: null, refresh: null,
  shares: new Map(),       // fid -> { fid, t, name, size, got: {uid: nome}, ok, cache }   o que ofereço deste PC
  downs: new Map(),        // fid -> download (ver bigDown)
  ups: new Map(),          // 'fid|uid' -> { fid, uid, name, done, speed }                 quem está baixando de mim
  sessions: new Set(),     // ligações abertas com quem está baixando de mim
  moving: 0,
  saving: '',
};
const bigOn = () => IS_APP && !!window.tav.bigList;
const bigPct = (v) => `${Math.floor(Math.min(1, v) * 100)}%`;
const bigNames = (list) => (list.length < 2 ? list.join('') : `${list.slice(0, -1).join(', ')} e ${list.at(-1)}`);

// ---------------- entrar e sair da conta ----------------
async function bigStart(uid) {
  bigStop();
  if (!bigOn()) return;
  BIG.uid = uid;
  let r;
  try { r = await window.tav.bigList(uid); } catch (err) { console.warn('[arquivo grande]', err); return; }
  if (BIG.uid !== uid) return;
  BIG.me = r.peer;
  for (const s of r.shares) BIG.shares.set(s.fid, { ...s, cache: new Map() });
  for (const x of r.downs) BIG.downs.set(x.fid, bigDown(x));
  // A senha do relé vence: renova para quem ligar daqui a horas também conseguir.
  BIG.refresh = setInterval(() => {
    relayServers().then((iceServers) => { if (BIG.peer) BIG.peer.options.config = { iceServers }; });
  }, 3600000);
  bigPaint();
  bigListen();
  for (const d of BIG.downs.values()) if (d.state !== 'done') bigRun(d);   // continua o que ficou pela metade
}
function bigStop() {
  for (const d of BIG.downs.values()) bigHalt(d);
  for (const s of [...BIG.sessions]) s.end();
  clearTimeout(BIG.retry);
  clearInterval(BIG.refresh);
  const { peer } = BIG;
  Object.assign(BIG, { uid: '', me: null, peer: null, opening: null, shares: new Map(), downs: new Map(), ups: new Map() });
  if (peer) { try { peer.destroy(); } catch {} }
  bigMoving();
}

function bigPeer() {
  if (BIG.peer && !BIG.peer.destroyed) return Promise.resolve(BIG.peer);
  if (!BIG.me) return Promise.reject(new Error('sem conta'));
  if (!BIG.opening) {
    const { uid } = BIG;
    // Com a mesma senha (token), fechar e abrir o app rápido não dá "endereço em uso".
    const opening = openPeer(BIG_PREFIX + BIG.me.id, { token: BIG.me.token }).then((peer) => {
      if (BIG.uid !== uid) { peer.destroy(); throw new Error('saiu da conta'); }
      BIG.peer = peer;
      peer.on('connection', bigServe);
      peer.on('error', (err) => {
        if (err.type !== 'peer-unavailable') return;   // queda do servidor: openPeer já reconecta
        for (const d of BIG.downs.values()) if (d.session && String(err.message).includes(d.session.id)) d.session.end('offline');
      });
      peer.on('close', () => {
        if (BIG.peer !== peer) return;
        BIG.peer = null;
        BIG.retry = setTimeout(bigListen, 5000);
      });
      return peer;
    });
    BIG.opening = opening;
    opening.catch(() => {}).then(() => { if (BIG.opening === opening) BIG.opening = null; });
  }
  return BIG.opening;
}
// Tem arquivo meu para alguém baixar: fica atendendo (sem internet, tenta de novo daqui a pouco).
function bigListen(fails = 0) {
  clearTimeout(BIG.retry);
  if (!BIG.shares.size) return;
  bigPeer().catch(() => { if (BIG.uid) BIG.retry = setTimeout(bigListen, Math.min(30000, 2000 * 2 ** fails), fails + 1); });
}

// Quantas transferências estão acontecendo: o PC não dorme e o app pergunta antes de fechar.
function bigMoving() {
  const n = BIG.ups.size + [...BIG.downs.values()].filter((d) => d.state === 'running' || d.state === 'checking').length;
  if (n === BIG.moving) return;
  BIG.moving = n;
  if (bigOn()) window.tav.bigMoving(n);
}
// Transmitindo, a imagem vem primeiro. O arquivo começa com pouco, sobe devagar e recua no primeiro sinal de que
// encheu a internet (a fila que quem baixa sente no eco, ou a imagem caindo). Devagar porque, se encher de
// repente, a transmissão se assusta e fica um tempão com menos qualidade. E lembra até onde a internet foi, para
// ficar abaixo disso, com espaço para tudo o que a imagem vinha usando.
const bigStreaming = () => !!S.localStream && S.outCalls.size > 0;
const bigGive = { pace: 0, cap: Infinity, need: 0, video: 0, file: 0, sent: 0, at: 0, hit: 0 };   // tudo em bytes por segundo
// Nunca para de vez: fica com 15% do que a imagem usa (entre 0,5 e 2 Mbps).
const bigFit = (pace) => Math.max(
  Math.min(250e3, Math.max(60e3, bigGive.need * .15)),
  Math.min(BIG_SLOW, bigGive.cap * .9 - bigGive.need, pace),
);
function bigFull(crowd) {   // encheu (crowd: quem baixa sentiu a fila; aí o total de agora é o limite da internet)
  const g = bigGive;
  const now = performance.now();
  if (!g.pace || now - g.hit < 3000) return;
  g.hit = now;
  if (crowd) g.cap = g.video + g.file;
  g.pace = bigFit(g.pace * .5);
}
async function bigYield() {
  const g = bigGive;
  if (!BIG.ups.size || !bigStreaming()) { Object.assign(g, { pace: 0, cap: Infinity }); return; }
  let hurt = false;
  let need = 0;
  let video = 0;
  for (const entry of [...S.outCalls.values()]) {   // cada pessoa que está assistindo
    const pc = entry.call.peerConnection;
    let stats;
    try { stats = await pc.getStats(); } catch { continue; }
    const max = Math.min(...pc.getSenders().filter((x) => x.track && x.track.kind === 'video')
      .map((x) => ((x.getParameters().encodings || [])[0] || {}).maxBitrate || S.quality.bitrate)) / 8;
    const was = entry.sent || {};
    let give = 0;       // o que a internet deixa a imagem usar
    let full = false;   // ela usa tudo isso e queria mais
    entry.sent = {};
    stats.forEach((r) => {
      if (r.type !== 'outbound-rtp' || r.kind !== 'video' || !r.targetBitrate) return;
      entry.sent[r.id] = r;
      const old = was[r.id];
      const rate = old ? ((r.bytesSent - old.bytesSent) * 1000) / (r.timestamp - old.timestamp) : 0;
      give += r.targetBitrate / 8;
      video += rate;
      if (r.targetBitrate / 8 < max * .9 && rate > (r.targetBitrate / 8) * .7) full = true;
    });
    // Quem assiste com internet lenta tem a imagem apertada sempre, sem culpa do arquivo. Por isso só conta como
    // estrago uma queda de repente, e a reserva dela é o que ela vinha recebendo (esquecendo bem aos poucos).
    if (full && give < (entry.give || 0) * .88) hurt = true;
    entry.give = give;
    entry.had = Math.max(give, (entry.had || 0) * .997);
    need += entry.had;
  }
  const now = performance.now();
  Object.assign(g, { need, video, file: g.pace ? (g.sent * 1000) / (now - g.at) : 0, sent: 0, at: now });
  g.cap *= 1.002;   // de vez em quando confere, bem de leve, se a internet melhorou
  if (hurt) bigFull(false);
  else g.pace = bigFit(g.pace + (video + g.file) * .02);   // 2% do total por segundo
}
setInterval(bigYield, 1000);
const bigLimit = (dir) => {
  if (dir === 'up') return bigStreaming() ? bigGive.pace || 60e3 : 0;
  return S.localStream || S.tiles.size ? BIG_SLOW : 0;
};
const bigBusyUntil = { up: 0, down: 0 };
function bigDelay(dir, bytes) {   // quantos ms esperar antes de mais este tanto
  const max = bigLimit(dir);
  const now = performance.now();
  bigBusyUntil[dir] = max ? Math.max(bigBusyUntil[dir], now) + (bytes / max) * 1000 : 0;
  return Math.max(0, bigBusyUntil[dir] - now);
}

// ---------------- quem manda ----------------
const BIG_OFFER_ERR = {
  path: 'não achei o arquivo no PC. Use o botão + ou arraste ele da pasta.',
  gone: 'não achei o arquivo no PC. Ele foi movido ou apagado?',
  folder: 'pasta não dá para mandar. Compacte em .zip e mande o .zip.',
  size: 'o máximo é 1 GB.',
  changed: 'ele mudou enquanto eu lia. Espere terminar de salvar e mande de novo.',
};
// Confere o arquivo, guarda onde ele está neste PC e devolve a etiqueta que vai na mensagem.
async function bigPrepare(t, item, onProgress) {
  const { file } = item;
  const name = shortName(file.name);
  if (!BIG.me) throw Object.assign(new Error('sem conta'), { userMsg: 'Ainda estou ligando. Tente de novo em alguns segundos.' });
  const key = `o${randCode(8)}`;
  const off = window.tav.onBigProgress((x) => { if (x.key === key) onProgress(x.p); });
  let r;
  try { r = await window.tav.bigOffer(file, key); } finally { off(); }
  if (r.error) {
    throw Object.assign(new Error(r.error), { userMsg: `“${file.name}”: ${BIG_OFFER_ERR[r.error] || `o Windows não deixou ler (${r.error}).`}` });
  }
  const { fid } = await CHAT().announce(t);
  await window.tav.bigShare(r.id, fid, { uid: BIG.uid, t, name });
  BIG.shares.set(fid, { fid, t, name, size: r.size, got: {}, ok: true, cache: new Map() });
  bigListen();
  // A mensagem só sai com este PC já atendendo (ou depois de 8 s): quem clicar na hora não dá de cara com a porta.
  await Promise.race([bigPeer().catch(() => {}), sleep(8000)]);
  return { kind: 'direct', name, size: r.size, peer: BIG.me.id, sha: r.sha, fid, chunks: 1 };
}
// Apagou a mensagem (ou ela não saiu): para de oferecer o arquivo. O arquivo em si não é tocado.
function bigUnshare(fid) {
  if (!BIG.shares.delete(fid)) return;
  for (const s of [...BIG.sessions]) if (s.share && s.share.fid === fid) s.end();
  window.tav.bigUnshare(fid);
}

// 1 MB do meu arquivo, já adiantando o próximo (num HD, ler em ordem é bem mais rápido).
function bigSegment(share, seg) {
  const get = (n) => {
    if (n * BIG_SEG >= share.size) return null;
    let p = share.cache.get(n);
    if (!p) {
      p = window.tav.bigRead(share.fid, n * BIG_SEG, BIG_SEG).catch(() => ({ error: 'gone' })).then((r) => {
        if (!(r instanceof Uint8Array)) share.cache.delete(n);
        return r;
      });
      share.cache.set(n, p);
      if (share.cache.size > 24) share.cache.delete(share.cache.keys().next().value);
    }
    return p;
  };
  const p = get(seg);
  get(seg + 1);
  return p;
}
const bigMayGet = (t, uid) => (t.did ? t.did.split('_').includes(uid) : memberOk(t.gid, uid));

// Alguém ligou para baixar um arquivo meu.
function bigServe(conn) {
  const s = { conn, share: null, up: null, key: '', asked: false, lines: new Map(), ice: null, seen: Date.now(), over: false };
  s.say = (m) => { if (conn.open) { try { conn.send(m); } catch {} } };
  s.no = (why) => { s.say({ t: 'no', why }); setTimeout(s.end, 800); };
  s.end = () => {
    if (s.over) return;
    s.over = true;
    clearInterval(timer);
    BIG.sessions.delete(s);
    for (const pc of s.lines.values()) pc.close();
    try { conn.close(); } catch {}
    if (!s.up) return;
    if (BIG.ups.get(s.key) === s.up) BIG.ups.delete(s.key);
    if (![...BIG.ups.values()].some((u) => u.fid === s.share.fid)) s.share.cache.clear();
    bigPaint(s.share.fid);
    bigMoving();
  };
  const timer = setInterval(() => { if (Date.now() - s.seen > BIG_STALL * 2) s.end(); }, 5000);
  BIG.sessions.add(s);
  conn.on('data', (m) => {
    if (s.over || !m || typeof m !== 'object') return;
    s.seen = Date.now();
    bigAnswer(s, m).catch((err) => { console.warn('[arquivo grande]', err); s.end(); });
  });
  conn.on('close', s.end);
  conn.on('error', s.end);
}
async function bigAnswer(s, m) {
  if (m.t === 'oi') {
    if (s.asked) return;
    s.asked = true;
    const share = BIG.shares.get(String(m.fid));
    if (!share) return s.no('gone');
    // A credencial é assinada pelo Google; e só quem é da conversa baixa.
    const who = await window.SPAuth.verifyToken(m.token);
    if (!who || !who.name || !(await bigMayGet(share.t, who.uid))) return s.no('denied');
    const first = await bigSegment(share, 0);   // o arquivo continua no lugar e igual?
    share.ok = first instanceof Uint8Array;
    if (!share.ok) { bigPaint(share.fid); return s.no(first.error); }
    s.ice = await relayServers();
    if (s.over) return;
    s.share = share;
    s.key = `${share.fid}|${who.uid}`;
    s.up = { fid: share.fid, uid: who.uid, name: cleanName(who.name), done: Number(m.done) || 0, speed: 0 };
    BIG.ups.set(s.key, s.up);
    const echo = s.conn.peerConnection.createDataChannel('eco', BIG_ECHO);
    echo.binaryType = 'arraybuffer';
    echo.onmessage = ({ data }) => {   // vem número + "encheu a fila?"; volta número + "estou transmitindo?"
      if (data.byteLength !== 5 || echo.readyState !== 'open') return;
      const back = new Uint8Array(data);
      if (back[4]) bigFull(true);
      back[4] = bigStreaming() ? 1 : 0;
      echo.send(back);
    };
    s.say({ t: 'ok', size: share.size });
    bigPaint(share.fid);
    bigMoving();
    return;
  }
  if (!s.share) return;   // o resto, só de quem já foi conferido
  if (m.t === 'sdp') {
    const k = Number(m.k);
    if (!Number.isInteger(k) || k < 0 || k >= BIG_LINES || typeof m.sdp !== 'string') return;
    if (s.lines.has(k)) s.lines.get(k).close();
    const pc = new RTCPeerConnection({ iceServers: s.ice });
    s.lines.set(k, pc);
    pc.early = [];   // caminhos que chegarem antes da hora
    pc.onicecandidate = ({ candidate }) => { if (candidate) s.say({ t: 'ice', k, c: candidate.toJSON() }); };
    pc.ondatachannel = ({ channel }) => bigFeed(s, channel);
    await pc.setRemoteDescription({ type: 'offer', sdp: m.sdp });
    for (const c of pc.early.splice(0)) pc.addIceCandidate(c).catch(() => {});
    await pc.setLocalDescription();
    s.say({ t: 'sdp', k, sdp: pc.localDescription.sdp });
  } else if (m.t === 'ice') {
    const pc = s.lines.get(Number(m.k));
    if (!pc) return;
    if (pc.remoteDescription) pc.addIceCandidate(m.c).catch(() => {});
    else pc.early.push(m.c);
  } else if (m.t === 'p') {
    s.up.done = Math.max(0, Math.min(s.share.size, Number(m.done) || 0));
    s.up.speed = Math.max(0, Number(m.speed) || 0);
    bigPaint(s.share.fid);
  } else if (m.t === 'fim') {
    s.share.got[s.up.uid] = s.up.name;
    window.tav.bigGot(s.share.fid, s.up.uid, s.up.name);
    toast(`${s.up.name} baixou “${s.share.name}”.`, 'ok');
    s.end();
  }
}
// Uma das conexões de dados: cada pedido (o número do bloco) recebe de volta o número + os 16 KB dele.
function bigFeed(s, ch) {
  ch.binaryType = 'arraybuffer';
  let waiting = 0;
  ch.onmessage = async ({ data }) => {
    if (s.over || !(data instanceof ArrayBuffer) || data.byteLength !== 4) return;
    const i = new DataView(data).getUint32(0);
    if (i * BIG_BLOCK >= s.share.size) return;
    if (waiting >= BIG_AIR) { s.end(); return; }   // pedindo sem parar: não é o ScreenPLAY
    waiting++;
    const seg = await bigSegment(s.share, Math.floor(i / BIG_PER));
    const wait = bigDelay('up', BIG_BLOCK);
    if (wait > 10) await sleep(wait);
    waiting--;
    if (s.over) return;
    if (!(seg instanceof Uint8Array)) {
      s.share.ok = false;
      bigPaint(s.share.fid);
      s.no(seg.error);
      return;
    }
    const from = (i % BIG_PER) * BIG_BLOCK;
    const part = seg.subarray(from, from + BIG_BLOCK);
    const out = new Uint8Array(4 + part.length);
    out.set(new Uint8Array(data));
    out.set(part, 4);
    if (ch.readyState !== 'open') return;
    try { ch.send(out); } catch { s.end(); return; }
    bigGive.sent += part.length;
  };
}

// ---------------- quem baixa ----------------
function bigDown(x) {
  const segs = Math.ceil(x.size / BIG_SEG);
  const have = new Uint8Array(segs);   // 1 = este MB já está gravado
  const saved = atob(x.have || '');
  let got = 0;
  for (let i = 0; i < segs; i++) {
    if (!x.done && !((saved.charCodeAt(i >> 3) >> (i & 7)) & 1)) continue;
    have[i] = 1;
    got += Math.min(BIG_SEG, x.size - i * BIG_SEG);
  }
  return {
    ...x, segs, have, got, live: got, speed: 0, check: 0,
    state: x.done ? 'done' : 'waiting',   // waiting | connecting | running | checking | done | error
    why: '', running: false, stop: false, redo: false, wake: null, session: null, conn: null,
  };
}
function bigState(d, state, why = '') {
  d.state = state;
  d.why = why;
  bigPaint(d.fid);
  bigMoving();
}
function bigHalt(d) {
  d.stop = true;
  if (d.session) d.session.end('stop');
  if (d.wake) d.wake();
}

const BIG_FINAL = ['gone', 'changed', 'denied'];   // tentar de novo sozinho não adianta
const BIG_WHY = {
  gone: (d) => `O arquivo não está mais no PC de ${d.author}.`,
  changed: (d) => `O arquivo mudou no PC de ${d.author}. Peça para mandar de novo.`,
  denied: (d) => `O PC de ${d.author} não confirmou que você é desta conversa.`,
  space: () => 'Acabou o espaço no disco. Libere espaço e continue.',
  disk: () => 'Não consegui gravar no disco.',
};

async function bigGet(m) {
  const a = m.att;
  const old = BIG.downs.get(a.fid);
  if (old && old.state === 'error' && !BIG_FINAL.includes(old.why)) { bigRun(old); return; }   // continua de onde parou
  if ((old && old.state !== 'error') || BIG.saving === a.fid) return;
  BIG.saving = a.fid;   // a janela "Salvar como" deste arquivo já está aberta
  let r;
  try {
    r = await window.tav.bigSave({
      uid: BIG.uid, fid: a.fid, name: a.name, size: a.size, sha: a.sha, peer: a.peer, from: m.uid, author: authorName(m),
    });
  } catch (err) { r = { error: String(err && err.message) }; }
  BIG.saving = '';
  if (!r) return;   // desistiu na janela "Salvar como"
  if (r.error) {
    toast(r.error === 'space' ? `Não cabe nesse disco: o arquivo tem ${sizeLabel(a.size)} e só há ${sizeLabel(r.free)} livres.`
      : `Não consegui salvar nessa pasta (${r.error}). Escolha outra.`, 'err', 7000);
    return;
  }
  const d = bigDown(r);
  BIG.downs.set(a.fid, d);
  bigRun(d);
}
function bigCancel(fid) {
  const d = BIG.downs.get(fid);
  if (!d) return;
  bigHalt(d);
  BIG.downs.delete(fid);
  window.tav.bigDrop(fid);
  bigPaint(fid);
  bigMoving();
}

// Baixa até o fim: se cair, espera e continua de onde parou.
async function bigRun(d) {
  if (d.running) { if (d.wake) d.wake(); return; }
  d.running = true;
  for (let fails = 0; !d.stop;) {
    if (d.got < d.size) {
      if (d.state !== 'waiting') bigState(d, 'connecting');
      const before = d.got;
      const why = await bigSession(d);
      if (d.stop) break;
      if (BIG_FINAL.includes(why)) {
        window.tav.bigDrop(d.fid);
        bigState(d, 'error', why);
        toast(`“${d.name}”: ${BIG_WHY[why](d)}`, 'err', 7000);
        break;
      }
      if (why === 'space' || why === 'disk') { bigState(d, 'error', why); break; }
      if (why !== 'full') {
        fails = d.got > before ? 0 : fails + 1;
        bigState(d, 'waiting', why);
        const most = why === 'offline' && !isOnline(d.from) ? 60000 : 15000;   // se a pessoa abrir o app, acorda na hora
        await Promise.race([sleep(Math.min(most, 1500 * 2 ** fails)), new Promise((r) => { d.wake = r; })]);
        d.wake = null;
        continue;
      }
    }
    // Chegou tudo: confere com a impressão digital que está na mensagem.
    d.check = 0;
    bigState(d, 'checking');
    let r;
    try { r = await window.tav.bigFinish(d.fid); } catch { r = { error: 'write' }; }
    const { conn } = d;
    d.conn = null;
    if (r.path && conn && conn.open) { try { conn.send({ t: 'fim' }); } catch {} }
    if (conn) setTimeout(() => { try { conn.close(); } catch {} }, 1500);
    if (d.stop) break;
    if (r.path) {
      Object.assign(d, { path: r.path, done: true });
      bigState(d, 'done');
      toast(`“${d.name}” baixado — clique para mostrar na pasta.`, '', 7000, () => window.tav.showFile(d.path));
      break;
    }
    if ((r.error === 'hash' || r.error === 'part') && !d.redo) {   // não bateu (ou apagaram o pedaço): baixa de novo, uma vez
      d.redo = true;
      d.have.fill(0);
      d.got = 0;
      d.live = 0;
      continue;
    }
    if (r.error === 'hash') window.tav.bigDrop(d.fid);
    bigState(d, 'error', r.error === 'hash' ? 'changed' : r.error === 'ENOSPC' ? 'space' : 'disk');
    break;
  }
  d.running = false;
}

// Uma ligação com o PC de quem mandou. Resolve com 'full' (chegou tudo; a ligação fica em d.conn para avisar
// quando terminar de conferir) ou com o motivo da parada.
async function bigSession(d) {
  let peer;
  let token;
  let iceServers;
  try {
    [peer, token, iceServers] = await Promise.all([bigPeer(), window.SPAuth.idToken(), relayServers()]);
  } catch { return 'net'; }
  if (d.stop) return 'stop';
  const id = BIG_PREFIX + d.peer;
  const conn = peer.disconnected ? null : peer.connect(id, { reliable: true, serialization: 'json' });
  if (!conn) return 'net';

  return new Promise((resolve) => {
    const started = performance.now();
    const lines = new Map();   // k -> { pc, ch, out: Map(bloco -> hora do pedido), early }
    const bufs = new Map();    // MB sendo montado -> { data, left }
    const again = [];          // blocos pedidos em conexões que caíram
    const seen = [];           // [hora, bytes que chegaram] para a velocidade
    let over = false;
    let ok = false;
    let seg = 0;               // próximo bloco a pedir: MB e bloco dentro dele
    let block = 0;
    let out = 0;               // pedidos no ar
    let writing = 0;
    let came = 0;
    let last = started;
    let told = 0;
    const say = (m) => { if (conn.open) { try { conn.send(m); } catch {} } };

    const end = (why) => {
      if (over) return;
      over = true;
      clearInterval(timer);
      for (const l of lines.values()) l.pc.close();
      d.session = null;
      d.speed = 0;
      d.live = d.got;
      if (why === 'full') d.conn = conn;
      else { try { conn.close(); } catch {} }
      resolve(why);
    };
    d.session = { end, id };

    // ----- quantos pedidos deixar no ar -----
    // best = eco mais rápido que já vi (a internet sem fila). O que passar disso é fila: até o limite, pede mais;
    // acima, pede menos. No começo cresce rápido, até a primeira fila. Perda de pacotes não mexe no eco, então
    // internet ruim não faz ele frear à toa. Com alguém transmitindo ou assistindo, fica bem mais tímido.
    let echo = null;
    let echoN = 0;
    const sent = new Map();    // nº do eco -> quando saiu
    const back = [];           // [hora, ms] dos ecos que voltaram
    let live = false;          // quem manda está transmitindo
    let crowd = false;         // tem fila demais agora
    let first = Infinity;      // o menor eco de todos
    let best = Infinity;
    let rtt = 100;
    let air = bigLimit('down') ? 2 : 8;   // abaixo de 2, vira intervalo entre um pedido e outro
    let peak = 0;              // quanto já coube sem fila (esquece aos poucos)
    let ramp = true;
    let held = false;          // o limite estava segurando pedidos?
    let nextTune = 0;
    let nextAsk = 0;
    let lowSince = 0;
    let usual = 200;           // demora comum de um bloco (para achar conexão emperrada)
    const tune = (now) => {
      while (back.length && now - back[0][0] > 350) back.shift();
      if (now < nextTune) return;
      if (!back.length) {      // o eco não volta: sem medida, fica no meio-termo
        if (now - last < 1000 && now - started > 4000 && best === Infinity) air = 32;
        return;
      }
      const shy = live || bigLimit('down') > 0;
      const room = shy ? BIG_QUEUE_SHY : BIG_QUEUE;
      const least = shy ? .5 : Math.max(1, peak / 4);
      // O menor eco dos últimos instantes: um atraso solto do Wi-Fi não engana. No arranque, só os três últimos,
      // para notar logo que encheu.
      rtt = Math.min(...(ramp ? back.slice(-3) : back).map((x) => x[1]));
      crowd = rtt - best > room;
      if (crowd) {
        ramp = false;
        peak *= .97;
        air = Math.max(least, ((air * (best + room)) / rtt) * .95);
        // Já no mínimo e continua alto: a demora não é por minha causa (PC ocupado, mais gente usando a internet).
        // Aceita essa demora como normal, com um teto, em vez de quase parar.
        if (air > least) lowSince = 0;
        else if (!lowSince) lowSince = now;
        else if (now - lowSince > (shy ? 5000 : 1200)) { best = Math.min(rtt, first + 150); lowSince = 0; }
        nextTune = now + Math.max(100, rtt);   // espera fazer efeito
      } else {
        lowSince = 0;
        peak = Math.max(peak * .99, air);
        if (!held) return;
        // Nunca muito mais que o necessário para encher o caminho (vazão × ida e volta).
        const old = seen.length > 5 ? seen[seen.length - 5] : seen[0];
        const rate = old && now > old[0] ? (came - old[1]) / (now - old[0]) : 0;   // bytes por ms, no último segundo
        const cap = Math.min(BIG_AIR, Math.max(shy ? 16 : 64, (4 * rate * rtt) / BIG_BLOCK));
        const more = shy ? Math.max(.25, air * (ramp ? .15 : .02)) : ramp ? air * .5 : Math.max(.5, air * .06);
        air = Math.max(air, Math.min(cap, air + more));
        nextTune = now + Math.max(100, rtt);
      }
      held = false;
    };
    const ping = (now) => {
      if (!echo || echo.readyState !== 'open') return;
      const data = new DataView(new ArrayBuffer(5));
      data.setUint32(0, ++echoN);
      data.setUint8(4, crowd ? 1 : 0);
      try { echo.send(data.buffer); } catch { return; }
      sent.set(echoN, now);
      sent.delete(echoN - 50);
    };
    const onEcho = ({ data }) => {
      const n = data.byteLength === 5 ? new DataView(data).getUint32(0) : 0;
      if (!sent.has(n)) return;
      live = new Uint8Array(data)[4] === 1;
      d.slow = live;
      const now = performance.now();
      const ms = now - sent.get(n);
      sent.delete(n);
      first = Math.min(first, ms);
      best = Math.min(best, ms);
      back.push([now, ms]);
    };

    // ----- pedir -----
    const segSize = (n) => Math.min(BIG_SEG, d.size - n * BIG_SEG);
    const nextBlock = () => {
      if (again.length) return again.shift();
      while (seg < d.segs && d.have[seg]) { seg++; block = 0; }
      if (seg >= d.segs) return -1;
      const i = seg * BIG_PER + block++;
      if (block * BIG_BLOCK >= segSize(seg)) { seg++; block = 0; }
      return i;
    };
    const pump = () => {
      if (over || !ok || writing > 24) return;   // disco lento: espera gravar
      const now = performance.now();
      for (;;) {
        if (out >= Math.max(1, Math.floor(air)) || now < nextAsk) { held = true; return; }
        if (bigLimit('down') && bigBusyUntil.down > now + 40) return;
        let l = null;
        for (const x of lines.values()) if (x.ch.readyState === 'open' && x.out.size < 64 && (!l || x.out.size < l.out.size)) l = x;
        if (!l) return;
        const i = nextBlock();
        if (i < 0) return;
        bigDelay('down', BIG_BLOCK);
        const want = new ArrayBuffer(4);
        new DataView(want).setUint32(0, i);
        try { l.ch.send(want); } catch { again.push(i); l.gone(); return; }
        l.out.set(i, now);
        out++;
        if (air < 2) { nextAsk = now + rtt / air; setTimeout(pump, rtt / air + 1); }
      }
    };
    const onBlock = (l, data) => {
      if (over || !(data instanceof ArrayBuffer) || data.byteLength < 5) return;
      const i = new DataView(data).getUint32(0);
      const asked = l.out.get(i);
      if (asked === undefined) return;   // não pedi
      l.out.delete(i);
      out--;
      const bytes = new Uint8Array(data, 4);
      const n = Math.floor(i / BIG_PER);
      const at = (i % BIG_PER) * BIG_BLOCK;
      if (bytes.length !== Math.min(BIG_BLOCK, segSize(n) - at)) { end('lost'); return; }
      const now = performance.now();
      last = now;
      came += bytes.length;
      d.live += bytes.length;
      if (!bufs.has(n)) bufs.set(n, { data: new Uint8Array(segSize(n)), left: segSize(n) });
      const b = bufs.get(n);
      b.data.set(bytes, at);
      b.left -= bytes.length;
      usual += (now - asked - usual) * 0.05;
      if (!b.left) { bufs.delete(n); keep(n, b.data); }
      pump();
    };
    const keep = async (n, data) => {
      writing++;
      let r;
      try { r = await window.tav.bigWrite(d.fid, n, data); } catch { r = { error: 'write' }; }
      writing--;
      last = performance.now();
      if (r !== true) { end(r.error === 'ENOSPC' ? 'space' : 'disk'); return; }
      if (!d.have[n]) { d.have[n] = 1; d.got += data.length; }
      if (d.got >= d.size) end('full');
      else pump();
    };

    // ----- conexões de dados -----
    const addLine = (k) => {
      const pc = new RTCPeerConnection({ iceServers });
      const ch = pc.createDataChannel('f', { ordered: false });
      ch.binaryType = 'arraybuffer';
      const l = { pc, ch, out: new Map(), early: [] };
      lines.set(k, l);
      l.gone = () => {   // caiu: os blocos dela vão por outra, e ela tenta voltar
        if (over || lines.get(k) !== l) return;
        lines.delete(k);
        out -= l.out.size;
        for (const i of l.out.keys()) again.push(i);
        pc.close();
        setTimeout(() => { if (!over && !lines.has(k)) addLine(k); }, 2000);
        pump();
      };
      pc.onicecandidate = ({ candidate }) => { if (candidate) say({ t: 'ice', k, c: candidate.toJSON() }); };
      pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') l.gone(); };
      ch.onopen = pump;
      ch.onclose = l.gone;
      ch.onmessage = (e) => onBlock(l, e.data);
      pc.setLocalDescription().then(() => say({ t: 'sdp', k, sdp: pc.localDescription.sdp })).catch(l.gone);
    };

    conn.on('open', () => say({ t: 'oi', fid: d.fid, token, done: d.got }));
    conn.on('data', (m) => {
      if (over || !m || typeof m !== 'object') return;
      if (m.t === 'no') {
        end(BIG_FINAL.includes(m.why) ? m.why : 'lost');
      } else if (m.t === 'ok' && !ok) {
        if (Number(m.size) !== d.size) { end('changed'); return; }
        ok = true;
        last = performance.now();
        echo = conn.peerConnection.createDataChannel('eco', BIG_ECHO);
        echo.binaryType = 'arraybuffer';
        echo.onmessage = onEcho;
        bigState(d, 'running');
        const n = Math.min(BIG_LINES, Math.max(2, Math.ceil((d.size - d.got) / (4 * BIG_SEG))));
        for (let k = 0; k < n; k++) addLine(k);
      } else if (m.t === 'sdp' && lines.has(m.k)) {
        const l = lines.get(m.k);
        l.pc.setRemoteDescription({ type: 'answer', sdp: String(m.sdp) }).then(() => {
          for (const c of l.early.splice(0)) l.pc.addIceCandidate(c).catch(() => {});
        }).catch(l.gone);
      } else if (m.t === 'ice' && lines.has(m.k)) {
        const l = lines.get(m.k);
        if (l.pc.remoteDescription) l.pc.addIceCandidate(m.c).catch(() => {});
        else l.early.push(m.c);
      }
    });
    conn.on('close', () => end('lost'));
    conn.on('error', () => end(ok ? 'lost' : 'route'));

    let ticks = 0;
    const timer = setInterval(() => {   // 20 vezes por segundo
      const now = performance.now();
      if (!ok) { if (now - started > 25000) end('route'); return; }
      ping(now);
      tune(now);
      if (++ticks % 5 === 0) look(now);
      pump();
    }, 50);
    const look = (now) => {
      if (now - last > BIG_STALL && !writing) { end('lost'); return; }
      // Uma conexão emperrada enquanto as outras andam: troca por uma nova.
      for (const l of [...lines.values()]) {
        const oldest = l.out.values().next().value;
        if (oldest !== undefined && now - oldest > Math.max(6000, usual * 8) && now - last < 2000) l.gone();
      }
      seen.push([now, came]);
      while (seen.length > 17) seen.shift();   // os últimos 4 s
      d.speed = now > seen[0][0] ? ((came - seen[0][1]) * 1000) / (now - seen[0][0]) : 0;
      if (now - told > 1000) {
        told = now;
        say({ t: 'p', done: d.live, speed: Math.round(d.speed) });
      }
      bigPaint(d.fid);
    };
  });
}

// ---------------- na tela ----------------
function bigLeft(sec) {
  if (!Number.isFinite(sec)) return '';
  if (sec < 60) return ` · ${sec < 1.5 ? 'falta 1 s' : `faltam ${Math.round(sec)} s`}`;
  const min = Math.round(sec / 60);
  if (min < 60) return ` · ${min === 1 ? 'falta 1 min' : `faltam ${min} min`}`;
  return ` · faltam ${Math.floor(min / 60)} h ${min % 60} min`;
}
const bigSpeed = (v) => (v > 0 ? ` · ${sizeLabel(v)}/s` : '');
function bigWaiting(d) {
  const at = d.got ? `${bigPct(d.got / d.size)} · ` : '';
  if (d.why === 'offline' && isOnline(d.from)) return `${at}${d.author} está online, mas não no PC de onde mandou o arquivo. Tentando de novo…`;
  if (d.why === 'offline') return `${at}Esperando ${d.author} abrir o ScreenPLAY. ${d.got ? 'Continua' : 'Começa'} sozinho.`;
  if (d.why === 'route') return `${at}Não consegui falar com o PC de ${d.author}. Tentando de novo…`;
  if (d.why === 'net') return `${at}Sem conexão com o servidor. Tentando de novo…`;
  if (d.why === 'lost') return `${at}A conexão caiu. Continuando de onde parou…`;
  return `${at}Conectando com o PC de ${d.author}…`;
}
// O que o cartão do arquivo mostra agora: { text, p (barra, 0 a 1), btn: [nome, ícone, ação, dica] }
function bigView(m) {
  const a = m.att;
  const size = sizeLabel(a.size);
  if (!bigOn()) return { text: `${size} · abra no ScreenPLAY para baixar` };
  const mine = BIG.shares.get(a.fid);
  if (mine) {
    if (!mine.ok) return { text: 'Você moveu, mudou ou apagou este arquivo no PC. Mande de novo.' };
    const ups = [...BIG.ups.values()].filter((u) => u.fid === a.fid);
    if (ups.length) {
      const speed = ups.reduce((n, u) => n + u.speed, 0);
      return {
        text: `Baixando: ${ups.map((u) => `${u.name} ${bigPct(u.done / a.size)}`).join(', ')}${bigSpeed(speed)}${bigStreaming() ? ' · devagar, para não travar sua transmissão' : ''}`,
        p: ups.reduce((n, u) => n + u.done, 0) / ups.length / a.size,
      };
    }
    const got = Object.values(mine.got);
    if (got.length) return { text: `${size} · baixado por ${bigNames(got)}` };
    return { text: `${size} · vai direto do seu PC. Deixe o ScreenPLAY aberto até baixarem.` };
  }
  const d = BIG.downs.get(a.fid);
  const cancel = ['Cancelar', ICON.close, () => bigCancel(a.fid), 'Parar e apagar o pedaço que já veio'];
  if (d) {
    const p = d.live / d.size;
    if (d.state === 'done') return { text: `${size} · baixado`, btn: ['Abrir pasta', ICON.folder, () => window.tav.showFile(d.path), d.path] };
    if (d.state === 'error') return { text: BIG_WHY[d.why](d), btn: ['Tentar de novo', ICON.reload, () => bigGet(m), ''] };
    if (d.state === 'checking') return { text: `Conferindo se chegou inteiro… ${bigPct(d.check)}`, p: d.check };
    if (d.state === 'running' && d.live >= d.size) return { text: 'Chegou tudo. Terminando de gravar no disco…', p: 1, btn: cancel };
    if (d.state === 'running') {
      const slow = d.slow ? ` · devagar porque ${d.author} está transmitindo` : '';
      return { text: `${bigPct(p)} de ${size}${bigSpeed(d.speed)}${bigLeft((d.size - d.live) / d.speed)}${slow}`, p, btn: cancel };
    }
    return { text: d.state === 'connecting' ? bigWaiting({ ...d, why: '' }) : bigWaiting(d), p: d.got ? p : undefined, btn: cancel };
  }
  const name = authorName(m);
  const off = !PR.denied && !!presenceOf(m.uid) && !isOnline(m.uid);
  return {
    text: off ? `${size} · ${name} está offline` : `${size} · direto do PC de ${name}`,
    btn: ['Baixar', ICON.download, () => bigGet(m), off ? `Começa sozinho quando ${name} abrir o ScreenPLAY` : ''],
  };
}
function bigFill(el) {
  const v = bigView(el.big);
  const small = el.querySelector('small');
  if (small.textContent !== v.text) small.textContent = v.text;
  const bar = el.querySelector('.mf-bar');
  bar.classList.toggle('hidden', v.p === undefined);
  if (v.p !== undefined) bar.firstChild.style.width = `${Math.min(100, v.p * 100).toFixed(1)}%`;
  const btn = el.querySelector('button');
  btn.classList.toggle('hidden', !v.btn);
  if (!v.btn) return;
  const [label, icon, run, tip] = v.btn;
  btn.onclick = run;
  btn.title = tip;
  if (btn.dataset.label === label) return;   // não refaz o botão embaixo do mouse
  btn.dataset.label = label;
  btn.innerHTML = `${svg(icon, 15)}<span>${label}</span>`;
}
function bigEl(m) {
  const el = document.createElement('div');
  el.className = 'mfile big';
  el.dataset.fid = m.att.fid;
  el.innerHTML = `${svg(ICON.file, 28)}<div class="mf-text"><b></b><small></small><div class="mf-bar hidden"><i></i></div></div>`
    + '<button type="button" class="btn sm"></button>';
  el.querySelector('b').textContent = m.att.name;
  el.querySelector('b').title = m.att.name;
  el.big = m;
  bigFill(el);
  return el;
}
// Atualiza os cartões que estão na tela (de um arquivo ou de todos).
function bigPaint(fid) {
  for (const el of document.querySelectorAll('.mfile.big')) if (!fid || el.dataset.fid === fid) bigFill(el);
}
// Alguém entrou ou saiu: muda o cartão e acorda o download que esperava essa pessoa.
function bigPresence(uid) {
  for (const el of document.querySelectorAll('.mfile.big')) if (el.big.uid === uid) bigFill(el);
  if (!isOnline(uid)) return;
  for (const d of BIG.downs.values()) if (d.from === uid && d.wake && d.why === 'offline') d.wake();
}

// Vai fechar (ou reiniciar para atualizar) no meio de uma transferência: pergunta antes. true = pode parar.
async function bigAskStop(title, ok) {
  const ups = [...BIG.ups.values()];
  const downs = [...BIG.downs.values()].filter((d) => d.state === 'running' || d.state === 'checking');
  if (!ups.length && !downs.length) return true;
  const who = bigNames([...new Set(ups.map((u) => u.name))]);
  const file = ups.length ? (BIG.shares.get(ups[0].fid) || {}).name : downs[0].name;
  const text = ups.length
    ? `${who} ${who.includes(' e ') ? 'estão' : 'está'} baixando “${file}” do seu PC. Se parar agora, continua de onde parou quando você abrir o ScreenPLAY de novo.`
    : `“${file}” ainda está baixando. Se parar agora, continua de onde parou na próxima vez.`;
  return !!(await ask({ title, text, ok, danger: true }));
}
if (window.tav && window.tav.onCloseAsk) {
  window.tav.onCloseAsk(async () => window.tav.closeAnswer(await bigAskStop('Fechar o ScreenPLAY?', 'Fechar mesmo assim')));
  window.tav.onBigProgress(({ key, p }) => {   // conferindo o que chegou
    const d = BIG.downs.get(key);
    if (!d || d.state !== 'checking') return;
    d.check = p;
    bigPaint(d.fid);
    const now = Date.now();
    if (d.conn && d.conn.open && now - (d.told || 0) > 3000) {   // "ainda estou aqui" para quem mandou
      d.told = now;
      try { d.conn.send({ t: 'p', done: d.size, speed: 0 }); } catch {}
    }
  });
}
