'use strict';

// Prefixo dos IDs no servidor público de sinalização do PeerJS (evita colidir com outros apps).
// v2: sala sobrevive à saída do dono e "clique para assistir". v3: entrar exige conta (credencial
// conferida por quem cuida da sala). Versões antigas não acham as salas novas — a atualização
// automática resolve isso ao abrir. As salas agora moram nos grupos: o código é o ID do canal.
const PREFIX = 'screenplay-v3-';
// Relé (TURN da Cloudflare): quando a internet de alguém não aceita conexão direta, a imagem passa por
// ele. O serviço em cloud/turn-worker.js entrega uma senha temporária só pra quem está logado.
const RELAY_URL = 'https://screenplay-turn.streamplay-pix.workers.dev/';
let relayUrl = RELAY_URL;   // TAV_RELAY_URL troca, só pra testes
const STUN_ONLY = [{ urls: 'stun:stun.cloudflare.com:3478' }, { urls: 'stun:stun.l.google.com:19302' }];
const ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
// hint 'detail' = segura a resolução. ('motion' derrubava 1080p60 para 640x360 enquanto a banda subia.)
// bitrate = teto. Com 10 Mbps no 1080p60, cenas pesadas faziam o codificador jogar quadros fora
// (caía para ~22 fps); com 20 Mbps não houve queda. Tela parada continua usando só ~2–3 Mbps.
const QUALITY = {
  '720-30':  { w: 1280, h: 720,  fps: 30, bitrate: 6000000,  hint: 'detail' },
  '1080-30': { w: 1920, h: 1080, fps: 30, bitrate: 12000000, hint: 'detail' },
  '1080-60': { w: 1920, h: 1080, fps: 60, bitrate: 20000000, hint: 'detail' },
};
const REACTIONS = ['😂', '🔥', '👍', '😮', '❤️'];
// Sinal de vida entre quem cuida da sala e os outros: a cada 5 s. Quem fica 20 s calado (PC travou,
// desligou, internet caiu) sai da lista — e se for quem cuida da sala, outra pessoa assume.
const ALIVE_EVERY = 5000;
const ROOM_SILENCE = 20000;
const ICON = {
  smile:  '<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/>',
  vol:   '<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M19 5a10 10 0 0 1 0 14"/>',
  mute:   '<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="m22 9-6 6M16 9l6 6"/>',
  fs:     '<path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/>',
  split:  '<rect x="2" y="5" width="8.5" height="14" rx="1.5"/><rect x="13.5" y="5" width="8.5" height="14" rx="1.5"/>',
  join:   '<rect x="2" y="5" width="20" height="14" rx="2"/><path d="m7 9 3 3-3 3M17 9l-3 3 3 3"/>',
  close:  '<path d="M18 6 6 18M6 6l12 12"/>',
  screen: '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>',
  cam:    '<path d="m16 13 5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 11"/><rect x="2" y="6" width="14" height="12" rx="2"/>',
  link:   '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
  popout: '<path d="M15 3h6v6M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
  file:   '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/>',
  download: '<path d="M12 3v12M7 10l5 5 5-5M5 21h14"/>',
  folder: '<path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  hash:   '<path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18"/>',
  plus:   '<path d="M12 5v14M5 12h14"/>',
  more:   '<circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/>',
  trash:  '<path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6"/>',
  pencil: '<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  invite: '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M19 8v6M22 11h-6"/>',
  reload: '<path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/>',
  door:   '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>',
  crown:  '<path d="M3 7l4.5 5L12 5l4.5 7L21 7l-2 11H5L3 7z"/>',
  cog:    '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
};
const svg = (paths, size = 18) =>
  `<svg viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;

const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const IS_APP = !!window.tav;   // rodando dentro do app de Windows (Electron)
const canShare = IS_APP ||
  (!!(navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia) && window.isSecureContext);

// Como a sala funciona:
//  - Cada sala de transmissão de um grupo tem um código fixo: o ID do canal no Firebase.
//  - Cada pessoa é um "participante" (um Peer com ID <prefixo><código>-<aleatório>).
//  - O "dono" roda, além disso, o papel de SALA: um segundo Peer com o ID <prefixo><código>, que
//    guarda a lista de quem está na sala e repassa recados. Todo mundo (inclusive o dono) se conecta
//    a esse Peer da sala.
//  - Se o dono sai, a conexão com a sala cai e o próximo da lista (por ordem de chegada) assume o
//    papel de sala com o mesmo código. As transmissões vão direto de um participante pro outro,
//    então continuam funcionando durante a troca.
const S = {
  peer: null, myId: '', myName: '', code: '',
  roomSeen: 0, aliveTimer: null,   // última vez que a sala deu sinal de vida / meu sinal de vida
  group: null,            // { gid, cid, name } — a sala de transmissão (canal) em que estou
  entered: false,         // já entrei de fato (conectado à sala)
  focus: '',              // a transmissão em destaque (grande); as outras ficam pequenas embaixo
  busy: false, leaving: false, joining: null,
  room: null,             // { peer, conns, roster, order, rebuildUntil, timer } — só no PC do dono
  roomConn: null,         // minha conexão com a sala
  ownerId: '',            // participante que é o dono agora
  lostOwner: '',          // dono que acabou de sair (durante a troca)
  migrating: false,
  view: new Map(),        // id -> { name, sharing, seq, audio, order }
  viewReady: false,
  localStream: null, seq: 0, quality: QUALITY['1080-30'],
  cam: false,             // o que estou transmitindo é a câmera (e não a tela)
  screens: [],            // [{ label }] — um item por monitor que estou transmitindo (vai cada um numa faixa de vídeo)
  sound: new Map(),       // id -> { seq, muted, vol } das transmissões que assisto (sobrevive a uma reconexão)
  audioMode: 'none',      // 'system' (PC sem Discord) | 'app' (só a janela) | 'loopback' (PC inteiro) | 'mic' | 'none'
  wanted: new Set(),      // quem pediu para assistir minha transmissão atual
  watchers: new Set(),    // quem já está vendo de fato (conexão aberta)
  watching: new Map(),    // id -> seq das transmissões que EU escolhi assistir
  encoder: 'gpu',         // escolha: 'gpu' (placa de vídeo, H.264) | 'cpu' (processador, VP8)
  encoderUsed: null,      // o que o navegador realmente está usando: 'gpu' | 'cpu'
  encoderCodec: '',       // e com qual codec: 'HEVC' | 'H.264' | 'VP8'
  hw: { cpu: '', gpu: '' },   // marcas detectadas (Intel / AMD / NVIDIA)
  pings: new Map(),       // id -> ping em ms (conexões diretas que eu tenho com cada pessoa)
  since: { room: 0, share: 0, watch: 0 },   // quando entrei / comecei a transmitir / a assistir (Discord)
  outCalls: new Map(),    // id -> { call, seq }  (quem está recebendo minha tela)
  tiles: new Map(),       // id -> tile  (telas que estou assistindo)
};

// ---------------- utilidades ----------------
function randCode(n) {
  const bytes = crypto.getRandomValues(new Uint8Array(n));
  return Array.from(bytes, (b) => ALPHABET[b % ALPHABET.length]).join('');
}
const cleanName = (v) => String(v || '').replace(/\s+/g, ' ').trim().slice(0, 24) || 'Anônimo';
const initial = (name) => (Array.from(String(name || '').trim())[0] || '?').toUpperCase();
const roomId = () => PREFIX + S.code;
const nScreens = (v) => Math.min(8, Math.max(1, Math.floor(Number(v)) || 1));
const nameOf = (id) => (S.view.get(id) || {}).name || 'Alguém';
const hasAudio = () => !!(S.localStream && S.localStream.getAudioTracks().length);
function colorOf(id) {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `hsl(0 0% ${22 + (h % 21)}%)`;   // tons de cinza, com o texto branco legível
}
function store(key, val) {
  try {
    if (val === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, val);
  } catch { /* sem armazenamento: tudo bem */ }
  return null;
}

function toast(text, kind = '', ms = 4000, onClick) {
  const el = document.createElement('div');
  el.className = 'toast ' + kind + (onClick ? ' click' : '');
  if (kind === 'msg') {
    el.title = text;
    el.appendChild(document.createElement('span')).textContent = text;
  } else {
    el.textContent = text;
  }
  if (onClick) el.onclick = () => { el.remove(); onClick(); };
  $('toasts').appendChild(el);
  setTimeout(() => el.remove(), ms);
}
function setNet(text, cls) {
  for (const el of [$('netStatus'), $('voiceStatus')]) {
    el.textContent = text;
    el.className = 'status ' + (cls || '');
  }
}
async function copy(text, okMsg, ms) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text; document.body.appendChild(ta); ta.select();
    try { document.execCommand('copy'); } catch {}
    ta.remove();
  }
  toast(okMsg, ms ? 'ok' : '', ms || 4000);
}
function peerErrMsg(err) {
  switch (err && err.type) {
    case 'browser-incompatible':
      return 'Seu sistema não é compatível com a transmissão.';
    case 'network': case 'server-error': case 'socket-error': case 'socket-closed': case 'timeout':
      return 'Não consegui falar com o servidor de salas. Confira sua internet e tente de novo.';
    case 'unavailable-id':
      return 'Esse código já está em uso. Tente de novo.';
    default:
      return 'Erro ao conectar: ' + ((err && (err.message || err.type)) || 'desconhecido');
  }
}
function libOk() {
  if (typeof Peer === 'undefined') {
    toast('Não consegui carregar o app. Feche e abra de novo.', 'err');
    return false;
  }
  return true;
}
function readName() {
  const me = window.SPAuth && window.SPAuth.profile();
  if (!me || !me.nick) {
    showAuth('login');
    return '';
  }
  S.myName = me.nick;
  return S.myName;
}
function updateAwake() {
  // Não deixa o monitor apagar enquanto você transmite ou assiste.
  if (!IS_APP) return;
  window.tav.keepAwake(!!S.localStream || S.tiles.size > 0);
  // Transmitindo, o ScreenPLAY passa na frente no processador (senão o jogo toma tudo e a imagem trava).
  const sharing = !!S.localStream;
  if (window.tav.sharing && sharing !== sharingSent) { sharingSent = sharing; window.tav.sharing(sharing); }
}
let sharingSent = null;

// ---------------- status no Discord (Rich Presence) ----------------
// Transmitindo tem prioridade; senão, assistindo alguém; senão, só na sala. Manda só quando muda
// (o Discord limita a poucas atualizações por segundo).
let presenceTimer = null;
let presenceLast = '';
function updatePresence() {
  if (!IS_APP || !window.tav.presence) return;
  clearTimeout(presenceTimer);
  presenceTimer = setTimeout(() => {
    let state = null;
    if (S.code && S.peer && !S.leaving) {
      const people = S.view.size || 1;
      if (S.localStream) {
        state = { mode: 'share', viewers: S.watchers.size, people, since: S.since.share };
      } else if (S.tiles.size) {
        const names = [...S.tiles.keys()].map(nameOf);
        const who = names.length === 1 ? names[0] : names.slice(0, -1).join(', ') + ' e ' + names[names.length - 1];
        state = { mode: 'watch', who, people, since: S.since.watch };
      } else {
        state = { mode: 'room', people, since: S.since.room };
      }
    }
    const key = JSON.stringify(state);
    if (key === presenceLast) return;
    presenceLast = key;
    window.tav.presence(state);
  }, 800);
}

// ---------------- sons de aviso (estilo Discord, gerados na hora) ----------------
let sfxCtx = null;
// Volume dos avisos (Configurações → Sons), de 0 a 1.
let sfxVolume = (() => {
  const v = store('tav-sfx-vol');
  return v === null ? 1 : Math.min(1, Math.max(0, Number(v) / 100 || 0));
})();
const SFX = {
  join:    [[587.33, 0, 0.16], [880, 0.09, 0.24]],                                   // alguém entrou
  leave:   [[880, 0, 0.16], [523.25, 0.09, 0.26]],                                   // alguém saiu
  live:    [[523.25, 0, 0.3], [659.25, 0.07, 0.3], [783.99, 0.14, 0.3], [1046.5, 0.21, 0.4]], // começou a transmitir
  liveEnd: [[783.99, 0, 0.24], [659.25, 0.07, 0.24], [523.25, 0.14, 0.3]],          // parou de transmitir
  viewer:  [[1318.5, 0, 0.12], [1760, 0.06, 0.2]],                                  // alguém começou a te assistir
  message: [[987.77, 0, 0.1], [1318.5, 0.07, 0.16]],                                // mensagem privada nova
};
function sfx(name) {
  if (!SFX[name] || sfxVolume <= 0) return;
  try {
    if (!sfxCtx) sfxCtx = new AudioContext();
    if (sfxCtx.state === 'suspended') sfxCtx.resume();
    const now = sfxCtx.currentTime + 0.01;
    for (const [freq, at, dur] of SFX[name]) {
      const osc = sfxCtx.createOscillator();
      const gain = sfxCtx.createGain();
      osc.type = name === 'join' || name === 'leave' ? 'triangle' : 'sine';
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.0001, now + at);
      gain.gain.exponentialRampToValueAtTime(0.16 * sfxVolume, now + at + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + at + dur);
      osc.connect(gain).connect(sfxCtx.destination);
      osc.start(now + at);
      osc.stop(now + at + dur + 0.05);
    }
  } catch (e) { console.warn('[sfx]', e); }
}

// Avisa "Fulano está assistindo" — junta quem chegar quase junto num aviso só.
let viewerQueue = [];
let viewerTimer = null;
function announceViewer(id) {
  if (S.watchers.has(id)) return;
  S.watchers.add(id);
  viewerQueue.push(nameOf(id));
  clearTimeout(viewerTimer);
  viewerTimer = setTimeout(() => {
    const names = viewerQueue;
    viewerQueue = [];
    if (!names.length || !S.localStream) return;
    const who = names.length === 1 ? names[0] : names.slice(0, -1).join(', ') + ' e ' + names[names.length - 1];
    toast(`${who} ${names.length === 1 ? 'está' : 'estão'} assistindo sua tela`);
    sfx('viewer');
  }, 700);
  renderShareUI();
}

// Ajusta a negociação (SDP) de cada conexão:
//  - som estéreo e com mais qualidade no Opus (o padrão do WebRTC é pensado pra voz);
//  - vídeo começa já com banda alta (senão os primeiros segundos ficam borrados);
//  - quem transmite escolhe o codificador: 'gpu' prefere HEVC (H.265) e depois H.264, codificados pela
//    placa de vídeo (NVIDIA/AMD/Intel); 'cpu' prefere VP8, codificado pelo processador. O H.264 da placa
//    a 60 fps sai em rajadas (quem assiste descarta quadros e acumula atraso); o HEVC não. Se quem
//    assiste não decodifica HEVC, a resposta dele não traz o H265 e fica o H.264.
//    Quem assiste não reordena nada (a resposta segue a ordem de quem transmite).
const VIDEO_BITRATES = 'x-google-start-bitrate=3000;x-google-min-bitrate=1000;x-google-max-bitrate=25000';
function tuneSdp(sdp, encoder) {
  const lines = sdp.split('\r\n');
  const videoPts = new Set();
  const byCodec = { VP8: [], VP9: [], H264: [], H265: [], AV1: [] };
  let section = '';
  for (const l of lines) {
    if (l.startsWith('m=')) section = l.slice(2, l.indexOf(' '));
    const m = /^a=rtpmap:(\d+) (VP8|VP9|H264|H265|AV1)\//i.exec(l);
    if (m && section === 'video') {
      videoPts.add(m[1]);
      byCodec[m[2].toUpperCase()].push(m[1]);
    }
  }
  for (const k of Object.keys(byCodec)) byCodec[k] = [...new Set(byCodec[k])];   // dois monitores = duas seções de vídeo
  const withFmtp = new Set(lines.map((l) => (/^a=fmtp:(\d+) /.exec(l) || [])[1]).filter(Boolean));
  const opus = (/a=rtpmap:(\d+) opus\/48000\/2/i.exec(sdp) || [])[1];
  let preferred = [];
  if (encoder === 'gpu') {
    // HEVC primeiro; depois H.264 "packetization-mode=1" (é o que a placa de vídeo usa).
    const h264 = byCodec.H264;
    const pm1 = h264.filter((pt) => lines.some((l) => l.startsWith(`a=fmtp:${pt} `) && l.includes('packetization-mode=1')));
    preferred = [...byCodec.H265, ...pm1, ...h264.filter((pt) => !pm1.includes(pt))];
  } else if (encoder === 'cpu') {
    preferred = byCodec.VP8;
  }

  const out = [];
  for (const l of lines) {
    if (l.startsWith('m=video') && preferred.length) {
      const parts = l.split(' ');
      const pts = parts.slice(3);
      out.push([...parts.slice(0, 3), ...preferred.filter((p) => pts.includes(p)), ...pts.filter((p) => !preferred.includes(p))].join(' '));
      continue;
    }
    const f = /^a=fmtp:(\d+) (.*)$/.exec(l);
    if (f && f[1] === opus) {
      const extra = ['stereo=1', 'sprop-stereo=1', 'maxaveragebitrate=160000'].filter((p) => !f[2].includes(p.split('=')[0] + '='));
      out.push(extra.length ? `${l};${extra.join(';')}` : l);
      continue;
    }
    if (f && videoPts.has(f[1]) && !f[2].includes('x-google-')) {
      out.push(`${l};${VIDEO_BITRATES}`);
      continue;
    }
    out.push(l);
    const r = /^a=rtpmap:(\d+) /.exec(l);
    if (r && videoPts.has(r[1]) && !withFmtp.has(r[1])) out.push(`a=fmtp:${r[1]} ${VIDEO_BITRATES}`);
  }
  return out.join('\r\n');
}

// ---------------- conexão com o servidor de sinalização ----------------
// Servidores de conexão: os do relé (se o serviço responder) ou só os de conexão direta.
// A senha do relé vale 48 h; o app reaproveita por metade disso.
const RELAY = { servers: null, until: 0, failUntil: 0, loading: null, last: '' };
function relayServers() {
  const now = Date.now();
  if (RELAY.servers && now < RELAY.until) return Promise.resolve(RELAY.servers);
  if (!relayUrl || now < RELAY.failUntil) return Promise.resolve(STUN_ONLY);
  if (!RELAY.loading) {
    RELAY.loading = (async () => {
      try {
        const token = await window.SPAuth.idToken();
        const ctl = new AbortController();
        const timer = setTimeout(() => ctl.abort(), 6000);
        let res;
        try {
          res = await fetch(relayUrl, { headers: { Authorization: `Bearer ${token}` }, cache: 'no-store', signal: ctl.signal });
        } finally {
          clearTimeout(timer);
        }
        if (!res.ok) throw new Error(`o serviço do relé respondeu ${res.status}`);
        const data = await res.json();
        if (!Array.isArray(data.iceServers) || !data.iceServers.length) throw new Error('o serviço do relé veio vazio');
        RELAY.servers = data.iceServers;
        RELAY.until = Date.now() + Math.max(600, (Number(data.ttl) || 0) / 2) * 1000;
        RELAY.last = '';
      } catch (err) {
        console.warn('[relé]', err);
        RELAY.last = err && err.name === 'AbortError' ? 'o serviço do relé não respondeu' : String((err && err.message) || err);
        RELAY.servers = null;
        RELAY.until = 0;
        RELAY.failUntil = Date.now() + 60000;   // não fica tentando a cada sala
      } finally {
        RELAY.loading = null;
      }
      return RELAY.servers;
    })();
  }
  return RELAY.loading.then((servers) => servers || STUN_ONLY);
}

async function openPeer(id, extra) {
  const iceServers = await relayServers();
  return new Promise((resolve, reject) => {
    const peer = new Peer(id, { debug: 1, config: { iceServers }, ...extra });
    let opened = false;
    const timer = setTimeout(() => {
      if (!opened) { peer.destroy(); reject({ type: 'timeout' }); }
    }, 15000);
    peer.on('open', () => {
      if (opened) return;
      opened = true;
      clearTimeout(timer);
      resolve(peer);
    });
    peer.on('error', (err) => {
      if (opened) return;
      clearTimeout(timer);
      peer.destroy();
      reject(err);
    });
    // Caiu a ligação com o servidor de sinalização: reconecta (as conexões diretas continuam).
    peer.on('disconnected', () => {
      setTimeout(() => { if (!peer.destroyed && peer.disconnected) peer.reconnect(); }, 1500);
    });
  });
}

function setupParticipant(peer) {
  S.peer = peer;
  S.myId = peer.id;
  peer.on('error', (err) => { if (S.peer === peer) onPeerError(err); });
  peer.on('call', onIncomingCall);
  peer.on('disconnected', () => {
    if (S.peer === peer && !S.leaving) setNet('Reconectando ao servidor…', 'bad');
  });
  peer.on('open', () => {   // de novo = reconectou ao servidor
    if (S.peer !== peer) return;
    if (S.roomConn) setNet('Conectado', 'ok');
    syncCalls();
  });
}

function onPeerError(err) {
  if (err.type === 'peer-unavailable') {
    if (S.joining) S.joining.fail();
    return;   // fora isso: alguém saiu enquanto eu ligava pra ele — normal
  }
  if (['network', 'server-error', 'socket-error', 'socket-closed', 'disconnected'].includes(err.type)) {
    setNet('Sem conexão com o servidor…', 'bad');
    return;
  }
  console.warn('[peer]', err.type, err);
}

// ---------------- papel de "sala" (roda no PC do dono) ----------------
async function startHosting(code, rebuilding) {
  const peer = await openPeer(PREFIX + code);
  const room = { peer, conns: new Map(), roster: new Map(), seen: new Map(), order: 0, rebuildUntil: 0, timer: null, beat: null, sweep: null };
  peer.on('connection', (conn) => roomAccept(room, conn));
  peer.on('error', (err) => console.warn('[sala]', err.type));
  if (rebuilding) {
    // Durante a troca de dono, a lista ainda está sendo remontada: os outros não removem ninguém.
    room.rebuildUntil = Date.now() + 6000;
    room.timer = setTimeout(() => roomBroadcast(room), 6200);
  }
  S.room = room;
  room.beat = setInterval(() => publishRoom(true), ROOM_BEAT);   // "ainda estamos aqui" pra quem olha de fora
  room.sweep = setInterval(() => roomSweep(room), ALIVE_EVERY);
  return room;
}

function stopHosting() {
  const room = S.room;
  S.room = null;
  if (!room) return;
  clearTimeout(room.timer);
  clearInterval(room.beat);
  clearInterval(room.sweep);
  try { room.peer.destroy(); } catch {}
}

function roomAccept(room, conn) {
  if (!conn.peer.startsWith(roomId() + '-')) { conn.close(); return; }
  const pid = conn.peer;
  conn.on('data', (msg) => {
    if (S.room !== room || !msg || typeof msg !== 'object') return;
    room.seen.set(pid, Date.now());
    if (msg.t === 'alive') return;
    if (msg.t === 'hello') {
      // Confere a conta (credencial assinada pelo Google) e se a pessoa é mesmo do grupo.
      const gid = S.group && S.group.gid;
      window.SPAuth.verifyToken(msg.token).then(async (who) => (
        who && who.name && gid && await memberOk(gid, who.uid) ? who : null
      )).then((who) => {
        if (S.room !== room || !conn.open) return;
        if (!who) {
          try { conn.send({ t: 'denied' }); } catch {}
          setTimeout(() => { try { conn.close(); } catch {} }, 300);
          return;
        }
        room.conns.set(pid, conn);
        let order = Number(msg.order) || 0;
        if (order > 0) room.order = Math.max(room.order, order);
        else order = ++room.order;
        room.roster.set(pid, {
          name: cleanName(who.name), uid: who.uid, sharing: !!msg.sharing, seq: Number(msg.seq) || 0, audio: !!msg.audio,
          cam: !!msg.cam, screens: nScreens(msg.screens), order,
        });
        roomBroadcast(room);
      });
    } else if (msg.t === 'state') {
      const p = room.roster.get(pid);
      if (!p) return;
      p.sharing = !!msg.sharing;
      p.seq = Number(msg.seq) || 0;
      p.audio = !!msg.audio;
      p.cam = !!msg.cam;
      p.screens = nScreens(msg.screens);
      roomBroadcast(room);
      // Trocou o nick: vale o que está na credencial nova (e só se for a mesma conta).
      if (typeof msg.token === 'string') {
        window.SPAuth.verifyToken(msg.token).then((who) => {
          if (S.room !== room || !who || who.uid !== p.uid || !who.name) return;
          p.name = cleanName(who.name);
          roomBroadcast(room);
        });
      }
    } else if (!room.roster.has(pid)) {
      // recados só de quem já foi conferido
    } else if (msg.t === 'relay' && typeof msg.to === 'string') {
      const target = room.conns.get(msg.to);
      if (target && target.open) { try { target.send({ t: 'relayed', from: pid, msg: msg.msg }); } catch {} }
    } else if (msg.t === 'cast') {
      for (const [id, c] of room.conns) {
        if (id !== pid && c.open) { try { c.send({ t: 'relayed', from: pid, msg: msg.msg }); } catch {} }
      }
    }
  });
  const drop = () => {
    if (room.conns.get(pid) !== conn) return;
    room.conns.delete(pid);
    if (room.roster.delete(pid)) roomBroadcast(room);
  };
  conn.on('close', drop);
  conn.on('error', drop);
}

// Manda sinal de vida pra todo mundo e tira da sala quem ficou calado demais.
function roomSweep(room) {
  if (S.room !== room) return;
  const now = Date.now();
  for (const [pid, c] of [...room.conns]) {
    if (now - (room.seen.get(pid) || 0) > ROOM_SILENCE) {
      room.conns.delete(pid);
      room.seen.delete(pid);
      try { c.close(); } catch {}
      if (room.roster.delete(pid)) roomBroadcast(room);
    } else if (c.open) {
      try { c.send({ t: 'alive' }); } catch {}
    }
  }
}

function roomBroadcast(room) {
  if (S.room !== room) return;
  const list = [...room.roster].map(([id, p]) => ({ id, ...p })).sort((a, b) => a.order - b.order);
  const msg = { t: 'roster', list, owner: S.myId, merge: Date.now() < room.rebuildUntil };
  for (const c of room.conns.values()) {
    if (c.open) { try { c.send(msg); } catch {} }
  }
  publishRoom();
}

// ---------------- eu (participante) <-> sala ----------------
function connectRoom(timeoutMs) {
  return new Promise((resolve) => {
    if (!S.peer || S.peer.destroyed) return resolve({ error: 'offline' });
    let conn;
    try { conn = S.peer.connect(roomId(), { reliable: true, serialization: 'json' }); } catch { conn = null; }
    if (!conn) return resolve({ error: 'offline' });
    let done = false;
    const hook = { fail: () => finish({ error: 'missing' }) };
    const timer = setTimeout(() => finish({ error: 'timeout' }), timeoutMs);
    function finish(result) {
      if (done) return;
      done = true;
      clearTimeout(timer);
      if (S.joining === hook) S.joining = null;
      if (!result.conn) { try { conn.close(); } catch {} }
      resolve(result);
    }
    S.joining = hook;
    conn.on('open', () => finish({ conn }));
    conn.on('error', () => finish({ error: 'error' }));
  });
}

function attachRoom(conn) {
  S.roomConn = conn;
  S.roomSeen = Date.now();
  clearInterval(S.aliveTimer);
  S.aliveTimer = setInterval(() => {
    if (S.roomConn !== conn) return;
    if (Date.now() - S.roomSeen > ROOM_SILENCE) {   // quem cuidava da sala sumiu sem avisar
      try { conn.close(); } catch {}
      onRoomLost(conn);
      return;
    }
    sendRoom({ t: 'alive' });
  }, ALIVE_EVERY);
  conn.on('data', onRoomMessage);
  conn.on('close', () => onRoomLost(conn));
  conn.on('error', () => onRoomLost(conn));
  const me = S.view.get(S.myId);
  // Leva a credencial da conta: quem cuida da sala confere e usa o nick que está nela.
  window.SPAuth.idToken().catch(() => '').then((token) => {
    if (S.roomConn !== conn || !conn.open) return;
    conn.send({
      t: 'hello', token, name: S.myName, order: me && me.order ? me.order : undefined,
      sharing: !!S.localStream, seq: S.seq, audio: hasAudio(), cam: !!S.localStream && S.cam, screens: S.screens.length || 1,
    });
  });
  if (S.entered) setNet('Conectado', 'ok');
}

function onRoomMessage(msg) {
  if (!msg || typeof msg !== 'object') return;
  S.roomSeen = Date.now();
  if (msg.t === 'roster' && Array.isArray(msg.list)) applyRoster(msg.list, msg.owner, !!msg.merge);
  else if (msg.t === 'relayed' && typeof msg.from === 'string' && msg.msg && typeof msg.msg === 'object') onRelayed(msg.from, msg.msg);
  else if (msg.t === 'denied') leaveRoom('Não consegui confirmar sua conta. Saia da conta e entre de novo.');
}

function sendRoom(msg) {
  if (!S.roomConn || !S.roomConn.open) return false;
  try { S.roomConn.send(msg); return true; } catch { return false; }
}
const relay = (to, msg) => sendRoom({ t: 'relay', to, msg });
const cast = (msg) => sendRoom({ t: 'cast', msg });
// withIdentity: manda junto a credencial (depois de trocar o nick, pra sala atualizar o nome).
function sendState(withIdentity) {
  const state = { t: 'state', sharing: !!S.localStream, seq: S.seq, audio: hasAudio(), cam: !!S.localStream && S.cam, screens: S.screens.length || 1 };
  if (!withIdentity) return sendRoom(state);
  window.SPAuth.idToken().catch(() => '').then((token) => sendRoom({ ...state, token }));
  return true;
}

// A conexão com a sala caiu: o dono saiu (ou a internet piscou). Alguém assume a sala.
function onRoomLost(conn) {
  if (S.leaving || S.roomConn !== conn) return;
  S.roomConn = null;
  S.lostOwner = S.ownerId;
  setNet('Reconectando à sala…', 'warn');
  migrate();
}

async function migrate() {
  if (S.migrating) return;
  S.migrating = true;
  // Quem assume primeiro: o próximo da lista por ordem de chegada (sem o dono que saiu).
  const order = [...S.view]
    .filter(([id]) => id !== S.lostOwner)
    .sort((a, b) => (a[1].order || 0) - (b[1].order || 0))
    .map(([id]) => id);
  const myTurn = Math.max(0, order.indexOf(S.myId));
  const deadline = Date.now() + 75000;
  for (let attempt = 0; !S.leaving && S.peer && Date.now() < deadline; attempt++) {
    // A sala já voltou (com outro dono, ou era só a internet)? Entra nela.
    if (!(attempt === 0 && myTurn === 0)) {
      const r = await connectRoom(4000);
      if (S.leaving) break;
      if (r.conn) { attachRoom(r.conn); S.migrating = false; return; }
    }
    // Na minha vez (ou se ninguém assumiu ainda), eu assumo a sala.
    if (attempt >= myTurn && !S.room) {
      try {
        await startHosting(S.code, true);
        const r = await connectRoom(6000);
        if (r.conn) { attachRoom(r.conn); S.migrating = false; return; }
        stopHosting();
      } catch { /* outra pessoa assumiu primeiro (ou o código antigo ainda está preso) */ }
    }
    await sleep(1500);
  }
  S.migrating = false;
  if (!S.leaving && S.peer) leaveRoom('A sala caiu e não deu para reconectar.');
}

// ---------------- entrar / sair de uma sala de transmissão ----------------
// A sala de um grupo é fixa (o código é o ID do canal). Quem entra numa sala vazia passa a cuidar
// dela (papel de "sala"); se essa pessoa sair, a próxima assume, como sempre.
async function connectStream() {
  let peer;
  try {
    peer = await openPeer(`${roomId()}-${randCode(8)}`);
  } catch (err) {
    return { error: peerErrMsg(err) };
  }
  if (S.leaving) { try { peer.destroy(); } catch {} return { error: '' }; }
  setupParticipant(peer);
  S.view = new Map([[S.myId, { name: S.myName, uid: G.uid, sharing: false, seq: 0, audio: false, order: 0 }]]);
  const deadline = Date.now() + 40000;
  while (!S.leaving && Date.now() < deadline) {
    const r = await connectRoom(8000);
    if (S.leaving) break;
    if (r.conn) { attachRoom(r.conn); return { ok: true }; }
    if (r.error === 'missing' && !S.room) {
      // Sala vazia: eu passo a cuidar dela. (Se outra pessoa assumiu junto, entro na dela.)
      try { await startHosting(S.code, false); } catch (err) { if (err.type !== 'unavailable-id') await sleep(1500); }
    } else {
      await sleep(1000);
    }
  }
  stopHosting();
  try { peer.destroy(); } catch {}
  if (S.peer === peer) S.peer = null;
  return {
    error: S.leaving ? '' : 'Não consegui me conectar com quem está na sala. Se acontecer sempre com a mesma pessoa, '
      + 'vocês dois podem usar Configurações → Transmissão → Testar conexão.',
  };
}

async function joinStream(gid, ch) {
  if (S.busy || !readName() || !libOk()) return;
  if (S.peer || S.group) leaveRoom();
  S.busy = true;
  S.leaving = false;
  S.code = ch.id;
  S.group = { gid, cid: ch.id, name: ch.name };
  setNet('Conectando…', 'warn');
  renderVoice();
  renderChannels();
  const r = await connectStream();
  S.busy = false;
  if (!r.ok) {
    if (r.error) leaveRoom(r.error, true);   // sem erro = a pessoa desistiu enquanto conectava
    return;
  }
  enterRoom();
}

function enterRoom() {
  S.entered = true;
  S.since = { room: Date.now(), share: 0, watch: 0 };
  setNet('Conectado', 'ok');
  showView('room');
  renderRoomHead();
  renderPeople();
  renderShareUI();
  renderStage();
  renderVoice();
  sfx('join');
  clearInterval(pingTimer);
  pingTimer = setInterval(measurePings, 2000);
  measurePings();
}

// quiet: sem o som de saída (nem chegou a entrar).
function leaveRoom(reason, quiet) {
  if (S.leaving && !S.peer && !S.group) return;
  S.leaving = true;
  if (!quiet) sfx('leave');
  clearInterval(pingTimer);
  pingTimer = null;
  clearInterval(S.aliveTimer);
  closePicker(null);
  stopShare(true);
  for (const id of [...S.tiles.keys()]) removeTile(id);
  // Eu cuidava da sala e era o último: quem olha de fora já vê a sala vazia.
  if (S.room && S.group && S.room.roster.size <= 1) {
    GAPI().setRoom(S.group.gid, S.group.cid, []).catch(() => {});
  }
  stopHosting();   // se eu cuidava da sala, a próxima pessoa assume
  try { if (S.peer) S.peer.destroy(); } catch {}
  Object.assign(S, {
    peer: null, myId: '', code: '', group: null, entered: false, joining: null, room: null, roomConn: null,
    ownerId: '', lostOwner: '', migrating: false, view: new Map(), viewReady: false, outCalls: new Map(),
    tiles: new Map(), seq: 0, wanted: new Set(), watchers: new Set(), watching: new Map(), audioMode: 'none',
    encoderUsed: null, pings: new Map(), focus: '', sound: new Map(),
  });
  $('grid').textContent = '';
  $('reactLayer').textContent = '';
  renderVoice();
  if (G.view === 'room') showDefaultView();
  else renderChannels();
  if (reason) toast(reason, 'err', 6000);
  updateAwake();
  updatePresence();
}

// ---------------- ping ----------------
// Mede o tempo de ida e volta (RTT) das conexões diretas: convidado <-> dono da sala, dono <-> cada
// convidado, e com quem eu estou assistindo. Verde até 80 ms, amarelo até 150 ms, vermelho acima.
let pingTimer = null;
const PING_GOOD = 80;
const PING_OK = 150;

async function rttOf(pc) {
  if (!pc || pc.connectionState === 'closed') return null;
  try {
    const stats = await pc.getStats();
    let selected = null;
    let rtt = null;
    stats.forEach((r) => { if (r.type === 'transport' && r.selectedCandidatePairId) selected = r.selectedCandidatePairId; });
    stats.forEach((r) => {
      if (r.type !== 'candidate-pair' || typeof r.currentRoundTripTime !== 'number') return;
      if (selected ? r.id === selected : (r.nominated && r.state === 'succeeded')) rtt = r.currentRoundTripTime;
    });
    return rtt === null ? null : Math.max(1, Math.round(rtt * 1000));
  } catch {
    return null;
  }
}

async function measurePings() {
  if (!S.peer) return;
  const targets = new Map();
  if (S.room) {
    for (const [id, conn] of S.room.conns) if (id !== S.myId) targets.set(id, conn.peerConnection);
  } else if (S.roomConn && S.ownerId) {
    targets.set(S.ownerId, S.roomConn.peerConnection);
  }
  for (const [id, tile] of S.tiles) if (!targets.has(id)) targets.set(id, tile.call.peerConnection);
  const pings = new Map();
  await Promise.all([...targets].map(async ([id, pc]) => {
    const ms = await rttOf(pc);
    if (ms !== null) pings.set(id, ms);
  }));
  if (!S.peer) return;
  S.pings = pings;
  renderPing();
}

function renderPing() {
  const el = $('pingBadge');
  const others = [...S.view.keys()].filter((id) => id !== S.myId);
  const entries = [...S.pings].filter(([id]) => S.view.has(id) && id !== S.myId);
  let level = 'none';
  let tip;
  if (!others.length) {
    tip = 'Sozinho na sala — sem ping para medir';
  } else if (!entries.length) {
    tip = 'Medindo ping…';
  } else {
    const worst = Math.max(...entries.map(([, ms]) => ms));
    level = worst <= PING_GOOD ? 'good' : worst <= PING_OK ? 'warn' : 'bad';
    tip = entries.length === 1
      ? `Ping: ${entries[0][1]} ms`
      : 'Ping\n' + entries.map(([id, ms]) => `${nameOf(id)}: ${ms} ms`).join('\n');
  }
  el.className = 'ping ' + level;
  el.dataset.tip = tip;
  const bars = { good: 4, warn: 3, bad: 1, none: 0 }[level];
  el.querySelectorAll('rect').forEach((r, i) => r.classList.toggle('on', i < bars));
}

// ---------------- lista da sala ----------------
function applyRoster(list, owner, merge) {
  const next = new Map();
  for (const p of list) {
    if (!p || typeof p.id !== 'string') continue;
    next.set(p.id, {
      name: cleanName(p.name), uid: typeof p.uid === 'string' ? p.uid : '', sharing: !!p.sharing, seq: Number(p.seq) || 0,
      audio: !!p.audio, cam: !!p.cam, screens: nScreens(p.screens), order: Number(p.order) || 0,
    });
  }
  // Durante a troca de dono a lista ainda está chegando: mantém quem já estava (menos quem saiu).
  if (merge) for (const [id, p] of S.view) if (!next.has(id) && id !== S.lostOwner) next.set(id, p);
  if (typeof owner === 'string' && owner) S.ownerId = owner;

  if (S.viewReady) {
    // Um som só por atualização, do mais importante pro menos.
    const sounds = new Set();
    for (const [id, p] of next) {
      if (id === S.myId) continue;
      const old = S.view.get(id);
      if (!old) { toast(`${p.name} entrou na sala`); sounds.add('join'); }
      if (old && p.sharing && !old.sharing) { toast(p.cam ? `${p.name} ligou a câmera` : `${p.name} começou a transmitir${p.screens > 1 ? ` ${p.screens} monitores` : ''}`); sounds.add('live'); }
      if (old && !p.sharing && old.sharing) { toast(`${p.name} parou de transmitir`); sounds.add('liveEnd'); }
    }
    for (const [id, p] of S.view) {
      if (id !== S.myId && !next.has(id)) { toast(`${p.name} saiu da sala`); sounds.add('leave'); }
    }
    const pick = ['live', 'join', 'liveEnd', 'leave'].find((s) => sounds.has(s));
    if (pick) sfx(pick);
  }
  S.view = next;
  S.viewReady = true;

  // Some a tela de quem saiu ou parou de transmitir (o seq evita apagar uma transmissão nova
  // que chegou antes da lista atualizada).
  for (const [id, tile] of [...S.tiles]) {
    const p = next.get(id);
    if (!p || (!p.sharing && p.seq >= tile.seq)) {
      removeTile(id);
      S.watching.delete(id);
    } else {
      dressTile(tile);
    }
  }
  for (const [id, seq] of [...S.watching]) {
    const p = next.get(id);
    if (!p || !p.sharing || p.seq > seq) S.watching.delete(id);
  }
  syncCalls();
  popsFollow();
  renderPeople();
  renderShareUI();
  renderStage();
}

function renderPeople() {
  renderPing();
  updatePresence();
  if (S.group && S.group.gid === G.gid) renderChannels();   // embaixo do canal e na lista de membros
}

// Opções de transmissão (Configurações → Transmissão).
function sharePrefs() {
  const q = store('tav-quality');
  return {
    quality: QUALITY[q] ? q : '1080-30',
    encoder: store('tav-encoder') === 'cpu' ? 'cpu' : 'gpu',
    audio: store('tav-audio') !== '0',
  };
}

function renderShareUI() {
  const sharing = !!S.localStream;
  $('selfBox').classList.toggle('hidden', !sharing);
  const hint = $('shareHint');
  hint.classList.toggle('hidden', !sharing);
  if (sharing) {
    const n = S.watchers.size;
    const som = {
      system: 'som do PC (sem Discord)',
      app: 'som só deste app',
      loopback: 'som do PC inteiro',
      mic: 'com microfone',
    }[S.audioMode] || 'sem som';
    const enc = {
      gpu: ` · ${S.encoderCodec || 'H.264'} na placa${S.hw.gpu ? ' ' + S.hw.gpu : ' de vídeo'}`,
      cpu: ` · ${S.encoderCodec || 'VP8'} no processador${S.hw.cpu ? ' ' + S.hw.cpu : ''}`,
    }[S.encoderUsed] || '';
    const what = S.cam ? 'Câmera ao vivo' : S.screens.length > 1 ? `${S.screens.length} monitores ao vivo` : 'Ao vivo';
    hint.textContent = `● ${what} · ${n} assistindo`;
    hint.title = `${what} · ${n} ${n === 1 ? 'pessoa assistindo' : 'pessoas assistindo'} · ${som}${enc}`;
  }
  $('selfBox').classList.toggle('cam', sharing && S.cam);
  $('selfObs').classList.toggle('hidden', !(sharing && S.cam && IS_APP));
  renderVoice();
  updateAwake();
  updatePresence();
}

// ---------------- palco ----------------
// Cada transmissão que assisto (S.tiles) aparece em um ou mais "quadros" (tile.frames): um quadro só
// com todos os monitores juntos, ou um quadro por monitor quando estão separados.
// Dois jeitos de arrumar:
//  - automático: a escolhida grande, as outras pequenas embaixo;
//  - livre (FREE.on): cada quadro onde e do tamanho que a pessoa quiser.
function allFrames() {
  return [...S.tiles.values()].flatMap((t) => t.frames.filter((f) => !f.hidden));
}
function renderStage() {
  const grid = $('grid');
  for (const el of [...grid.querySelectorAll('.card-stream')]) el.remove();
  const live = [...S.view].filter(([id, p]) => id !== S.myId && p.sharing && !S.tiles.has(id));
  live.forEach(([id, p], i) => {
    const card = makeCard(id, p);
    card.style.setProperty('--i', i);
    grid.appendChild(card);
  });
  const frames = allFrames();
  if (!frames.some((f) => f.key === S.focus) && !S.watching.has(S.focus)) S.focus = '';
  const main = frames.find((f) => f.key === S.focus) || frames[0] || null;
  const free = FREE.on && frames.length > 0;
  const spot = !!main && !free;
  // Monitores separados da mesma pessoa ficam grandes juntos, lado a lado.
  const big = (f) => !!main && f.tile === main.tile;
  const minis = frames.filter((f) => !big(f)).length + live.length;
  grid.classList.toggle('spot', spot);
  grid.classList.toggle('free', free);
  grid.style.setProperty('--strip', spot && minis ? '128px' : '0px');
  grid.style.setProperty('--n', main ? main.tile.frames.filter((f) => !f.hidden).length : 1);
  for (const f of frames) {
    f.el.classList.toggle('main', spot && big(f));
    f.el.classList.toggle('tmini', spot && !big(f));
    if (free) placeFrame(f); else clearPlace(f);
  }
  for (const el of grid.querySelectorAll('.card-stream')) el.classList.toggle('tmini', spot || free);
  const n = frames.length + live.length;
  $('empty').classList.toggle('hidden', n > 0);
  $('emptyTitle').textContent = S.localStream ? 'Você está transmitindo' : 'Ninguém está transmitindo agora';
  $('emptyText').textContent = S.localStream
    ? 'As reações de quem assiste aparecem aqui. Quando outra pessoa transmitir, ela aparece aqui também.'
    : 'Comece você: escolha um monitor, os dois juntos, uma janela ou a câmera.';
  $('emptyShare').classList.toggle('hidden', !!S.localStream || !canShare);
  grid.classList.toggle('solo', !main && n === 1);
  $('layoutBtn').classList.toggle('hidden', !frames.length);
  $('layoutBtn').classList.toggle('on', free);
  $('layoutText').textContent = free ? 'Arrumar sozinho' : 'Tamanho livre';
  $('layoutBtn').title = free
    ? 'Volta para o tamanho automático'
    : 'Arraste as bordas para mudar o tamanho e arraste a imagem para mudar de lugar';
  updateAwake();
  updatePresence();
}
function focusTile(key) {
  if (S.focus === key || !allFrames().some((f) => f.key === key)) return;
  S.focus = key;
  renderStage();
}

// ----- tamanho livre -----
// As posições ficam em % do palco (acompanham a janela) e salvas por pessoa: da próxima vez que ela
// transmitir, volta pro mesmo lugar.
const FREE = {
  on: store('sp-free') === '1',
  rects: (() => { try { return JSON.parse(store('sp-free-rects') || '{}') || {}; } catch { return {}; } })(),
  z: 1,
};
const MIN_W = 200;
const MIN_H = 112;
const clamp = (v, lo, hi) => Math.min(Math.max(v, lo), Math.max(lo, hi));
const rectKey = (f) => popKey(f.tile.id) + (f.tile.split ? '#' + f.idx[0] : '');
function saveRects() {
  const keys = Object.keys(FREE.rects);
  for (const k of keys.slice(0, Math.max(0, keys.length - 60))) delete FREE.rects[k];
  store('sp-free-rects', JSON.stringify(FREE.rects));
}
const okRect = (r) => !!r && ['x', 'y', 'w', 'h'].every((k) => Number.isFinite(r[k])) && r.w > 0.02 && r.h > 0.02;
function setRect(f, r) {
  const key = rectKey(f);
  delete FREE.rects[key];   // vai pro fim da fila (os mais antigos saem primeiro)
  FREE.rects[key] = r;
}
// Onde um quadro que ainda não tem lugar aparece: no meio, deslocando um pouco a cada novo.
function newRect(f) {
  const box = $('grid').getBoundingClientRect();
  if (!box.width || !box.height) return { x: .1, y: .1, w: .8, h: .8 };
  const n = allFrames().filter((o) => o !== f && okRect(FREE.rects[rectKey(o)])).length;
  const w = Math.min(box.width * .66, box.height * .8 * frameAspect(f));
  const h = w / frameAspect(f);
  const off = (n % 6) * 28;
  return {
    x: clamp((box.width - w) / 2 + off, 0, box.width - w) / box.width, w: w / box.width,
    y: clamp((box.height - h) / 2 + off, 0, box.height - h) / box.height, h: h / box.height,
  };
}
function placeFrame(f) {
  if (!okRect(FREE.rects[rectKey(f)])) setRect(f, newRect(f));
  const r = FREE.rects[rectKey(f)];
  const st = f.el.style;
  st.left = r.x * 100 + '%';
  st.top = r.y * 100 + '%';
  st.width = r.w * 100 + '%';
  st.height = r.h * 100 + '%';
}
function clearPlace(f) {
  for (const k of ['left', 'top', 'width', 'height', 'zIndex']) f.el.style[k] = '';
}
function setFree(on) {
  // Ligando: tudo continua exatamente onde está; daí em diante é só arrastar.
  if (on && !FREE.on) for (const f of allFrames()) keepRect(f);
  FREE.on = on;
  store('sp-free', on ? '1' : '0');
  if (on) saveRects();
  renderStage();
}
function keepRect(f) {
  const g = $('grid').getBoundingClientRect();
  const r = f.el.getBoundingClientRect();
  if (!g.width || !g.height || !r.width) return;
  // O palco livre ocupa a área toda (o automático pode ser menor que ela quando centraliza).
  setRect(f, { x: (r.left - g.left) / g.width, y: (r.top - g.top) / g.height, w: r.width / g.width, h: r.height / g.height });
}
// Arrastar: `dir` = borda/canto (n, s, e, w, ne…) para redimensionar, ou '' para mover.
// Encosta na proporção certa quando chega perto (sem faixa preta). Com Shift, trava nela.
function dragFrame(f, dir, e) {
  if (e.button !== 0) return;
  const box = $('grid').getBoundingClientRect();
  const start = f.el.getBoundingClientRect();
  const from = { l: start.left - box.left, t: start.top - box.top, r: start.right - box.left, b: start.bottom - box.top };
  const sx = e.clientX;
  const sy = e.clientY;
  let moved = false;
  const el = e.currentTarget;
  try { el.setPointerCapture(e.pointerId); } catch {}
  f.el.style.zIndex = ++FREE.z;
  const onMove = (ev) => {
    const dx = ev.clientX - sx;
    const dy = ev.clientY - sy;
    if (!moved) {
      if (Math.abs(dx) + Math.abs(dy) < (dir ? 2 : 6)) return;
      moved = true;
      if (!FREE.on) setFree(true);
      f.el.classList.add('dragging');
    }
    let { l, t, r, b } = from;
    if (!dir) {
      const w = r - l;
      const h = b - t;
      l = clamp(l + dx, 0, box.width - w);
      t = clamp(t + dy, 0, box.height - h);
      r = l + w;
      b = t + h;
    } else {
      if (dir.includes('w')) l = clamp(l + dx, 0, r - MIN_W);
      if (dir.includes('e')) r = clamp(r + dx, l + MIN_W, box.width);
      if (dir.includes('n')) t = clamp(t + dy, 0, b - MIN_H);
      if (dir.includes('s')) b = clamp(b + dy, t + MIN_H, box.height);
      const w = r - l;
      const h = b - t;
      const want = frameShapes(f).map((ar) => ({ ar, off: Math.abs(w / h / ar - 1) })).sort((a, c) => a.off - c.off)[0];
      if (want && (ev.shiftKey || want.off < .035)) {
        if (/[ns]/.test(dir) && !/[ew]/.test(dir)) r = Math.min(box.width, l + h * want.ar);
        else if (dir.includes('n')) t = Math.max(0, b - w / want.ar);
        else b = Math.min(box.height, t + w / want.ar);
      }
    }
    setRect(f, { x: l / box.width, y: t / box.height, w: (r - l) / box.width, h: (b - t) / box.height });
    placeFrame(f);
  };
  const onUp = () => {
    el.removeEventListener('pointermove', onMove);
    el.removeEventListener('pointerup', onUp);
    el.removeEventListener('pointercancel', onUp);
    f.el.classList.remove('dragging');
    if (moved) saveRects();
  };
  el.addEventListener('pointermove', onMove);
  el.addEventListener('pointerup', onUp);
  el.addEventListener('pointercancel', onUp);
}

// ----- vários monitores num quadro -----
const videoAspect = (v) => (v && v.videoWidth && v.videoHeight ? v.videoWidth / v.videoHeight : 16 / 9);
const frameVideos = (f) => f.idx.map((i) => f.tile.parts[i].video);
// Lado a lado, como na mesa.
const frameAspect = (f) => frameVideos(f).reduce((sum, v) => sum + videoAspect(v), 0);
// Formatos sem sobra: lado a lado ou empilhados.
function frameShapes(f) {
  const vids = frameVideos(f);
  const row = frameAspect(f);
  return vids.length > 1 ? [row, row / vids.length / vids.length] : [row];
}
// Quantas colunas deixam a imagem maior neste espaço? (quadro largo: lado a lado; alto: empilhado)
function fitVideos(box, vids, w, h) {
  if (!vids.length || !w || !h) return;
  const ar = vids.reduce((sum, v) => sum + videoAspect(v), 0) / vids.length;
  let best = null;
  for (let cols = vids.length; cols >= 1; cols--) {
    const rows = Math.ceil(vids.length / cols);
    const cw = Math.min(w / cols, (h / rows) * ar);
    if (!best || cw > best.cw * 1.01) best = { cols, cw };
  }
  box.style.gridTemplateColumns = `repeat(${best.cols}, ${Math.floor(best.cw)}px)`;
  box.style.gridAutoRows = `${Math.floor(best.cw / ar)}px`;
}
function layoutFrame(f) {
  f.el.style.setProperty('--ar', frameAspect(f).toFixed(4));
  const box = f.el.querySelector('.vids');
  if (f.idx.length > 1) fitVideos(box, frameVideos(f), box.clientWidth, box.clientHeight);
  else { box.style.gridTemplateColumns = ''; box.style.gridAutoRows = ''; }
}
const frameOfEl = new WeakMap();
const frameSizer = new ResizeObserver((list) => {
  for (const it of list) { const f = frameOfEl.get(it.target); if (f) layoutFrame(f); }
});

// Separar: um quadro por monitor. Juntar: todos de volta no primeiro quadro.
function splitTile(id) {
  const tile = S.tiles.get(id);
  if (!tile || tile.split || tile.parts.length < 2) return;
  const first = tile.frames[0];
  keepRect(first);
  const old = FREE.rects[popKey(id)];
  tile.split = true;
  first.idx = [0];
  tile.parts.forEach((p, i) => { if (i) tile.frames.push(makeFrame(tile, [i])); });
  // Primeira vez: ocupam o palco em partes iguais. Depois, cada um volta pra onde foi deixado.
  const n = tile.parts.length;
  const box = $('grid').getBoundingClientRect();
  tile.frames.forEach((f, i) => {
    if (okRect(FREE.rects[rectKey(f)]) || !box.width || !box.height) return;
    const cols = Math.ceil(Math.sqrt(n));
    const rows = Math.ceil(n / cols);
    const w = Math.min((box.width - 12 * (cols - 1)) / cols, ((box.height - 12 * (rows - 1)) / rows) * frameAspect(f));
    const h = w / frameAspect(f);
    const top = clamp(old ? (old.y + old.h / 2) * box.height - (h * rows) / 2 : 0, 0, box.height - h * rows - 12 * (rows - 1));
    setRect(f, {
      x: ((i % cols) * (w + 12)) / box.width, w: w / box.width,
      y: (top + Math.floor(i / cols) * (h + 12)) / box.height, h: h / box.height,
    });
  });
  if (!FREE.on) { FREE.on = true; store('sp-free', '1'); }   // duas janelas = cada uma no seu lugar
  saveRects();
  dressTile(tile);
  renderStage();
}
function joinTile(id) {
  const tile = S.tiles.get(id);
  if (!tile || !tile.split) return;
  const [first, ...rest] = tile.frames;
  tile.split = false;
  first.idx = tile.parts.map((_, i) => i);
  first.hidden = false;
  first.el.classList.remove('hidden');
  for (const f of rest) dropFrame(f);
  tile.frames = [first];
  S.focus = first.key;
  dressTile(tile);
  renderStage();
}
function dropFrame(f) {
  frameSizer.unobserve(f.el);
  if (document.fullscreenElement === f.el) document.exitFullscreen().catch(() => {});
  f.el.remove();
}
// Fechar um dos monitores separados: some só ele (o som continua). O último fecha a transmissão.
function hideFrame(f) {
  const tile = f.tile;
  if (tile.frames.filter((o) => !o.hidden).length <= 1) { unwatch(tile.id); return; }
  f.hidden = true;
  f.el.classList.add('hidden');
  applySound(tile);
  toast('Monitor fechado. Para trazer de volta, use “Juntar monitores” no outro.', '', 5000);
  renderStage();
}

function makeCard(id, p) {
  const pending = S.watching.get(id) === p.seq;
  const el = document.createElement('div');
  el.className = 'tile card-stream';
  el.innerHTML = `
    <div class="cs">
      <span class="cs-ico">${p.cam ? svg(ICON.cam, 40) : svg(ICON.screen, 40).repeat(Math.min(p.screens, 3))}</span>
      <div class="cs-name"></div>
      <div class="cs-meta"><span class="pill live">AO VIVO</span><span class="cs-aud"></span></div>
      <button class="btn primary" type="button"></button>
      <label class="cs-mute"><input type="checkbox"> Entrar sem som</label>
    </div>`;
  el.querySelector('.cs-name').textContent = p.name;
  el.querySelector('.cs-aud').textContent = (p.cam ? 'câmera · ' : p.screens > 1 ? `${p.screens} monitores · ` : '') + (p.audio ? 'com som' : 'sem som');
  const btn = el.querySelector('button');
  btn.textContent = pending ? 'Conectando…' : 'Assistir';
  btn.disabled = pending;
  btn.onclick = () => watch(id);
  const mute = el.querySelector('.cs-mute');
  mute.classList.toggle('hidden', !p.audio);
  mute.firstElementChild.checked = watchMuted();
  mute.firstElementChild.onchange = (e) => {
    store('tav-watch-muted', e.target.checked ? '1' : '0');
    renderStage();
  };
  return el;
}
// Configurações → Transmissão → "Entrar sem som" (também no cartão de cada transmissão).
const watchMuted = () => store('tav-watch-muted') === '1';

// ---------------- assistir quando quiser (estilo Discord) ----------------
function watch(id) {
  const p = S.view.get(id);
  if (!p || !p.sharing || S.tiles.has(id)) return;
  const seq = p.seq;
  noAuto.delete(popKey(id));
  S.watching.set(id, seq);
  S.focus = id;   // a que eu escolhi assistir abre em destaque
  if (!relay(id, { t: 'watch', on: true, seq })) {
    S.watching.delete(id);
    toast('Sem conexão com a sala agora — tente de novo em instantes.', 'warn');
  }
  renderStage();
  setTimeout(() => {
    if (S.watching.get(id) === seq && !S.tiles.has(id)) {
      S.watching.delete(id);
      renderStage();
      toast(`Não consegui abrir a transmissão de ${nameOf(id)}.`, 'warn');
    }
  }, 15000);
}

function unwatch(id) {
  closePop(popKey(id));   // parou de assistir de propósito: a janela separada fecha junto
  const p = S.view.get(id);
  if (p) noAuto.set(popKey(id), p.seq);
  S.watching.delete(id);
  S.sound.delete(id);   // da próxima vez começa do zero (com ou sem som, conforme a opção)
  relay(id, { t: 'watch', on: false });
  removeTile(id);
}

// Recados de outras pessoas (repassados pela sala).
function onRelayed(from, msg) {
  if (msg.t === 'watch') {
    if (msg.on) {
      if (!S.localStream || (msg.seq && Number(msg.seq) !== S.seq) || !S.view.has(from)) return;
      S.wanted.add(from);
      syncCalls();
    } else {
      S.wanted.delete(from);
      closeOut(from);
      S.watchers.delete(from);
      renderShareUI();
    }
  } else if (msg.t === 'react') {
    if (!REACTIONS.includes(msg.emoji) || typeof msg.target !== 'string') return;
    if (msg.target !== S.myId && !S.tiles.has(msg.target)) return;
    showReaction(msg.target, msg.emoji, nameOf(from));
  }
}

// ---------------- reações na tela ----------------
let lastReact = 0;
function react(target, emoji) {
  const now = Date.now();
  if (now - lastReact < 250) return;
  lastReact = now;
  showReaction(target, emoji, S.myName);
  cast({ t: 'react', target, emoji });
}

// Quem transmite vê as reações subindo no canto da área principal; quem assiste, por cima da tela.
function showReaction(target, emoji, who) {
  let layer;
  let left;
  if (target === S.myId) {
    layer = $('reactLayer');
    left = 62 + Math.random() * 28;
  } else {
    const tile = S.tiles.get(target);
    if (!tile) return;
    layer = (tile.frames.find((f) => !f.hidden) || tile.frames[0]).el.querySelector('.react-layer');
    left = 8 + Math.random() * 72;
  }
  const el = document.createElement('div');
  el.className = 'react';
  el.style.left = left + '%';
  const e = document.createElement('span');
  e.className = 'emoji';
  e.textContent = emoji;
  const n = document.createElement('span');
  n.className = 'who';
  n.textContent = who;
  el.append(e, n);
  layer.appendChild(el);
  while (layer.children.length > 30) layer.firstChild.remove();
  setTimeout(() => el.remove(), 3000);
}

// ---------------- seletor de tela/janela (app de Windows) ----------------
let picker = null;   // { resolve, kind, chosen, sources }

function closePicker(value) {
  if (!picker) return;
  const { resolve } = picker;
  picker = null;
  camStop();
  $('picker').classList.add('hidden');
  document.removeEventListener('keydown', onPickerKey);
  resolve(value);
}
// "Transmitir": a tela/janela marcada, ou a câmera que já está aberta na prévia (vai direto pra
// transmissão, sem fechar e abrir de novo).
function pickConfirm() {
  if (!picker) return;
  store('tav-pick-kind', picker.kind);
  if (picker.kind !== 'camera') {
    const list = picker.sources.filter((s) => picker.picked.includes(s.id));   // na ordem dos monitores na mesa
    if (!list.length) return;
    if (picker.kind === 'screen') store('tav-pick-all', list.length > 1 ? '1' : '0');
    closePicker({ sources: list.map((s) => ({ id: s.id, label: s.short || s.label })) });
    return;
  }
  if (!CAM.stream) return;
  const choice = { cam: CAM.stream, mic: $('micSel').value };
  CAM.stream = null;
  $('camPreview').srcObject = null;
  closePicker(choice);
}
function onPickerKey(e) {
  if (e.key === 'Escape') closePicker(null);
  else if (e.key === 'Enter' && picker && e.target.tagName !== 'SELECT') pickConfirm();
}

function renderPicker() {
  const grid = $('srcGrid');
  grid.textContent = '';
  for (const t of document.querySelectorAll('#picker .tab')) {
    t.classList.toggle('active', t.dataset.kind === picker.kind);
  }
  const isCam = picker.kind === 'camera';
  grid.classList.toggle('hidden', isCam);
  $('camPick').classList.toggle('hidden', !isCam);
  if (isCam) { renderCamPick(); return; }
  const list = picker.sources.filter((s) => (picker.kind === 'screen') === s.isScreen);
  if (!list.length) {
    const empty = document.createElement('div');
    empty.className = 'src-empty';
    empty.textContent = picker.sources.length ? 'Nada para mostrar aqui.' : 'Carregando…';
    grid.appendChild(empty);
  }
  const multi = picker.kind === 'screen' && list.length > 1;
  if (multi) grid.appendChild(allScreensCard(list));
  for (const s of list) grid.appendChild(sourceCard(s, multi));
  const n = picker.picked.length;
  $('pickGo').disabled = !n;
  $('pickGo').textContent = n > 1 ? `Transmitir ${n} monitores` : 'Transmitir';
  $('pickNote').textContent = n > 1
    ? `Os ${n} monitores vão juntos numa transmissão só${sharePrefs().audio ? ', com o som do PC (sem o Discord)' : ', sem som'}.`
    : !sharePrefs().audio ? 'Sem som.'
    : picker.kind === 'screen' ? 'Com o som do PC, sem o Discord. O microfone não vai junto.'
    : 'Com o som só deste app. O microfone não vai junto.';
}
function thumbEl(s) {
  const thumb = document.createElement('div');
  thumb.className = 'thumb';
  if (s.thumb) {
    const img = document.createElement('img');
    img.src = s.thumb; img.alt = '';
    thumb.appendChild(img);
  }
  return thumb;
}
// Clicar escolhe só aquele; a caixinha no canto soma ou tira (pra quem tem 3 ou mais e quer só alguns).
function sourceCard(s, multi) {
  const card = document.createElement('div');
  card.className = 'src' + (picker.picked.includes(s.id) ? ' sel' : '');
  card.tabIndex = 0;
  card.setAttribute('role', 'button');
  const nm = document.createElement('div');
  nm.className = 'sname';
  if (s.icon) {
    const ic = document.createElement('img');
    ic.src = s.icon; ic.alt = '';
    nm.appendChild(ic);
  }
  const label = document.createElement('span');
  label.textContent = s.label;
  label.title = s.label;
  nm.appendChild(label);
  card.append(thumbEl(s), nm);
  if (multi) {
    const add = document.createElement('input');
    add.type = 'checkbox';
    add.className = 'src-add';
    add.checked = picker.picked.includes(s.id);
    add.title = 'Somar este monitor à transmissão';
    add.setAttribute('aria-label', `Somar ${s.label} à transmissão`);
    add.onclick = (e) => e.stopPropagation();
    add.onchange = () => {
      picker.picked = add.checked ? [...picker.picked, s.id] : picker.picked.filter((x) => x !== s.id);
      renderPicker();
    };
    card.appendChild(add);
  }
  card.onclick = () => { picker.picked = [s.id]; renderPicker(); };
  card.onkeydown = (e) => { if (e.key === ' ') { e.preventDefault(); card.onclick(); } };
  card.ondblclick = () => { picker.picked = [s.id]; pickConfirm(); };
  return card;
}
function allScreensCard(list) {
  const all = list.map((s) => s.id);
  const card = document.createElement('button');
  card.type = 'button';
  card.className = 'src src-all' + (all.every((id) => picker.picked.includes(id)) ? ' sel' : '');
  const row = document.createElement('div');
  row.className = 'all-thumbs';
  for (const s of list) row.appendChild(thumbEl(s));
  const text = document.createElement('div');
  text.className = 'all-text';
  text.appendChild(document.createElement('b')).textContent = list.length === 2 ? 'Os dois monitores juntos' : `Os ${list.length} monitores juntos`;
  text.appendChild(document.createElement('span')).textContent = 'Seus amigos veem todos na mesma transmissão e podem separar em janelas.';
  card.append(row, text);
  card.onclick = () => { picker.picked = all; renderPicker(); };
  card.ondblclick = () => { picker.picked = all; pickConfirm(); };
  return card;
}

// "Tela 1 · 1920×1080 (principal)" — com dois monitores dá pra saber qual é qual.
function screenLabel(s, screens) {
  const size = s.width ? ` · ${s.width}×${s.height}` : '';
  const main = s.primary && screens.length > 1 ? ' (principal)' : '';
  return (screens.length > 1 ? `Tela ${screens.indexOf(s) + 1}` : 'Tela inteira') + size + main;
}
// Já deixa marcada a tela principal — ou todas, se da última vez foram todas.
function defaultScreens(sources) {
  const screens = sources.filter((s) => s.isScreen);
  if (screens.length > 1 && store('tav-pick-all') === '1') return screens.map((s) => s.id);
  const main = screens.find((s) => s.primary) || screens[0];
  return main ? [main.id] : [];
}

// Resolve com { sources: [{ id, label }] } (telas/janela), com { cam, mic } (câmera) ou null (cancelou).
function pickSource() {
  if (picker) closePicker(null);
  return new Promise((resolve) => {
    const last = store('tav-pick-kind');
    picker = { resolve, kind: ['window', 'camera'].includes(last) ? last : 'screen', picked: [], sources: [] };
    $('picker').classList.remove('hidden');
    document.addEventListener('keydown', onPickerKey);
    if (picker.kind === 'camera') camOpen(store('tav-cam') || '');
    renderPicker();

    const mine = picker;
    window.tav.sources().then((sources) => {
      if (picker !== mine) return;
      const screens = sources.filter((s) => s.isScreen);
      mine.sources = sources
        .filter((s) => s.isScreen || s.name !== document.title)   // não lista o próprio app
        .map((s) => ({
          ...s, label: s.isScreen ? screenLabel(s, screens) : s.name,
          short: s.isScreen && screens.length > 1 ? `Tela ${screens.indexOf(s) + 1}` : '',
        }));
      if (mine.kind === 'screen') mine.picked = defaultScreens(mine.sources);
      renderPicker();
    }).catch((err) => {
      if (picker !== mine) return;
      closePicker(null);
      toast('Não consegui listar suas telas: ' + (err && err.message), 'err');
    });
  });
}

$('pickGo').onclick = pickConfirm;
$('pickCancel').onclick = () => closePicker(null);
$('pickClose').onclick = () => closePicker(null);
for (const t of document.querySelectorAll('#picker .tab')) {
  t.onclick = () => {
    if (!picker || picker.kind === t.dataset.kind) return;
    picker.kind = t.dataset.kind;
    picker.picked = picker.kind === 'screen' ? defaultScreens(picker.sources) : [];
    if (picker.kind === 'camera') camOpen(store('tav-cam') || '');
    else camStop();
    renderPicker();
  };
}

// ---------------- câmera (aba "Câmera" do seletor) ----------------
// A prévia já é a câmera de verdade, na qualidade escolhida em Configurações → Transmissão. Ao
// clicar em Transmitir ela segue aberta direto pra transmissão.
const CAM = { stream: null, token: 0, err: '', cams: [], mics: [] };

function camStop() {
  CAM.token += 1;
  if (CAM.stream) CAM.stream.getTracks().forEach((t) => t.stop());
  CAM.stream = null;
  CAM.err = '';
  const v = $('camPreview');
  if (v) v.srcObject = null;
}

async function camOpen(deviceId, retried) {
  camStop();
  const my = CAM.token;
  renderCamPick();
  const q = QUALITY[sharePrefs().quality];
  const video = { width: { ideal: q.w }, height: { ideal: q.h }, frameRate: { ideal: q.fps } };
  if (deviceId) video.deviceId = { exact: deviceId };
  let stream = null;
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video, audio: false });
  } catch (err) {
    if (my !== CAM.token) return;
    // A câmera salva sumiu (desligada da USB etc.): tenta a padrão do Windows.
    if (deviceId && !retried && (err.name === 'NotFoundError' || err.name === 'OverconstrainedError')) {
      return camOpen('', true);
    }
    CAM.err = camError(err);
    console.warn('[câmera]', err && err.name, err && err.message);
  }
  if (my !== CAM.token || !picker || picker.kind !== 'camera') {
    if (stream) stream.getTracks().forEach((t) => t.stop());
    return;
  }
  CAM.stream = stream;
  if (stream) {
    $('camPreview').srcObject = stream;
    const track = stream.getVideoTracks()[0];
    track.addEventListener('ended', () => {
      if (CAM.stream !== stream) return;
      CAM.stream = null;
      CAM.err = 'A câmera foi desligada.';
      renderCamPick();
    });
  }
  await camDevices();
  if (my === CAM.token) renderCamPick();
}

function camError(err) {
  const n = err && err.name;
  if (n === 'NotFoundError' || n === 'OverconstrainedError') {
    return 'Nenhuma câmera encontrada. Confira se ela está ligada no PC.';
  }
  if (n === 'NotReadableError' || n === 'AbortError' || n === 'TrackStartError') {
    return 'A câmera está sendo usada por outro programa (o OBS, por exemplo). Tire a webcam do OBS (ou feche o ' +
      'programa que está com ela) e tente de novo. Depois, leve a câmera pro OBS pelo botão “Link OBS” da sua prévia.';
  }
  if (n === 'NotAllowedError') {
    return 'O Windows não deixou usar a câmera. Em Configurações do Windows → Privacidade e segurança → Câmera, ' +
      'ligue “Permitir que aplicativos da área de trabalho acessem a câmera”.';
  }
  return 'Não consegui abrir a câmera' + (err && err.message ? `: ${err.message}` : '.');
}

// Lista câmeras e microfones (os nomes só aparecem depois que a câmera abre uma vez).
async function camDevices() {
  let all = [];
  try { all = await navigator.mediaDevices.enumerateDevices(); } catch { all = []; }
  CAM.cams = all.filter((d) => d.kind === 'videoinput');
  CAM.mics = all.filter((d) => d.kind === 'audioinput' && d.deviceId !== 'communications');
}

function renderCamPick() {
  if (!picker || picker.kind !== 'camera') return;
  const track = CAM.stream && CAM.stream.getVideoTracks()[0];
  const now = track ? track.getSettings() : {};

  const camSel = $('camSel');
  camSel.textContent = '';
  CAM.cams.forEach((d, i) => camSel.add(new Option(d.label || `Câmera ${i + 1}`, d.deviceId)));
  if (!CAM.cams.length) camSel.add(new Option(CAM.err || !track ? 'Nenhuma câmera' : 'Câmera', ''));
  if (now.deviceId) camSel.value = now.deviceId;
  else if (store('tav-cam') && CAM.cams.some((d) => d.deviceId === store('tav-cam'))) camSel.value = store('tav-cam');
  camSel.disabled = !CAM.cams.length;

  const micSel = $('micSel');
  const micWas = store('tav-mic') || '';
  micSel.textContent = '';
  micSel.add(new Option('Sem microfone (falo pelo Discord)', ''));
  CAM.mics.forEach((d, i) => {
    const label = d.deviceId === 'default' ? 'Microfone padrão do Windows' : (d.label || `Microfone ${i + 1}`);
    micSel.add(new Option(label, d.deviceId));
  });
  micSel.value = CAM.mics.some((d) => d.deviceId === micWas) ? micWas : '';

  const msg = $('camMsg');
  msg.textContent = CAM.err || (track ? '' : 'Abrindo a câmera…');
  msg.classList.toggle('hidden', !!track && !CAM.err);
  $('pickGo').disabled = !track;
  const size = now.width ? `${now.width}×${now.height}${now.frameRate ? ` · ${Math.round(now.frameRate)} fps` : ''}` : '';
  $('pickNote').textContent = track
    ? `Câmera${size ? ' ' + size : ''} · ${micSel.value ? 'com microfone' : 'sem microfone'}`
    : '';
}

$('selfObs').onclick = () => copyObsLink('eu', 'sua');
$('setObsCopy').onclick = () => copyObsLink('eu', 'sua');
$('camSel').onchange = () => {
  store('tav-cam', $('camSel').value);
  camOpen($('camSel').value);
};
$('micSel').onchange = () => {
  store('tav-mic', $('micSel').value);
  renderCamPick();
};

// ---------------- som app por app (app de Windows) ----------------
// O ScreenPLAYAudio.exe manda o som já sem o Discord (ou só o da janela escolhida);
// aqui ele vira uma faixa de áudio normal para a transmissão.
const AppAudio = {
  ctx: null,
  off: null,

  async start(sourceId) {
    if (!IS_APP || !window.tav.audioStart) return null;
    let result;
    try { result = await window.tav.audioStart({ sourceId }); } catch (e) { result = { ok: false, error: e.message }; }
    if (!result || !result.ok) {
      console.warn('[app-audio]', result && result.error);
      return null;
    }
    try {
      const ctx = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' });
      await ctx.audioWorklet.addModule('pcm-worklet.js');
      const node = new AudioWorkletNode(ctx, 'pcm-player', { numberOfInputs: 0, outputChannelCount: [2] });
      const dest = ctx.createMediaStreamDestination();
      node.connect(dest);
      this.off = window.tav.onPcm((bytes) => {
        const ab = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
        node.port.postMessage(ab, [ab]);
      });
      this.ctx = ctx;
      return { track: dest.stream.getAudioTracks()[0], mode: result.mode };
    } catch (e) {
      console.warn('[app-audio]', e);
      this.stop();
      return null;
    }
  },

  stop() {
    if (this.off) this.off();
    this.off = null;
    if (IS_APP && window.tav.audioStop) window.tav.audioStop().catch(() => {});
    if (this.ctx) this.ctx.close().catch(() => {});
    this.ctx = null;
  },
};
if (IS_APP && window.tav.onAudioEnded) {
  window.tav.onAudioEnded(() => {
    if (S.localStream && (S.audioMode === 'system' || S.audioMode === 'app')) {
      toast('O som da transmissão parou. Pare e transmita de novo para voltar.', 'warn', 7000);
    }
  });
}

// ---------------- transmitir minha tela ----------------
async function startShare() {
  if (!canShare || S.localStream) return;
  const prefs = sharePrefs();
  const q = QUALITY[prefs.quality];
  const withAudio = prefs.audio;
  const audio = withAudio
    ? { echoCancellation: false, noiseSuppression: false, autoGainControl: false,
        suppressLocalAudioPlayback: false, restrictOwnAudio: true }
    : false;
  const video = { width: { ideal: q.w }, height: { ideal: q.h }, frameRate: { ideal: q.fps, max: q.fps } };

  let appAudio = null;
  let sources = [{ id: '', label: '' }];
  if (IS_APP) {
    const choice = await pickSource();
    if (choice && choice.cam) return startCamera(choice, prefs);
    if (!choice || !S.peer) return;
    sources = choice.sources;
    // Primeiro tenta o som separado por app; se o Windows não deixar, usa o som do PC inteiro.
    if (withAudio) appAudio = await AppAudio.start(sources[0].id);
    if (!S.peer) { AppAudio.stop(); return; }
  }

  // Um monitor = uma captura. Com vários, cada um vira uma faixa de vídeo da mesma transmissão
  // (qualidade cheia em cada um, e quem assiste consegue separar). O som vai só uma vez.
  let stream = null;
  const screens = [];
  for (const src of sources) {
    const first = !stream;
    const options = IS_APP
      ? { video, audio: first && withAudio && !appAudio ? audio : false }
      : { video, audio, systemAudio: withAudio ? 'include' : 'exclude', selfBrowserSurface: 'exclude', surfaceSwitching: 'include' };
    try {
      if (IS_APP) await window.tav.select(src.id, first && withAudio && !appAudio);
      // Captura só a tela e o áudio do sistema — nunca o microfone.
      const got = await navigator.mediaDevices.getDisplayMedia(options);
      if (stream) got.getVideoTracks().forEach((t) => stream.addTrack(t));
      else stream = got;
      screens.push({ id: src.id, label: src.label });
    } catch (err) {
      if (stream) { toast(`Não consegui capturar ${src.label || 'um dos monitores'} — transmitindo sem ele.`, 'warn', 7000); continue; }
      if (sources.length > 1 && src !== sources[sources.length - 1]) continue;   // tenta o próximo monitor
      if (appAudio) AppAudio.stop();
      if (err && err.name !== 'NotAllowedError' && err.name !== 'AbortError') {
        toast('Não foi possível capturar a tela: ' + (err.message || err.name), 'err');
      }
      return;
    }
  }
  if (!stream) { if (appAudio) AppAudio.stop(); return; }
  if (!S.peer || S.localStream) {
    stream.getTracks().forEach((t) => t.stop());
    if (appAudio) AppAudio.stop();
    return;
  }

  if (!withAudio) {
    for (const t of stream.getAudioTracks()) { t.stop(); stream.removeTrack(t); }
  } else if (appAudio) {
    stream.addTrack(appAudio.track);
  } else if (!stream.getAudioTracks().length) {
    toast(IS_APP
      ? 'Não consegui pegar o som do PC — transmitindo sem som.'
      : 'Transmitindo SEM som: na janela de compartilhamento, ative “Compartilhar áudio”.', 'warn', 8000);
  } else if (IS_APP) {
    toast('Este Windows não deixa separar o som do Discord — transmitindo o som do PC inteiro.', 'warn', 8000);
  }
  S.audioMode = appAudio ? appAudio.mode : (stream.getAudioTracks().length ? 'loopback' : 'none');
  beginShare(stream, q, prefs, false, screens);
}

// Câmera (+ microfone, se escolheu um). A imagem já vem aberta da prévia do seletor.
async function startCamera({ cam, mic }, prefs) {
  const q = QUALITY[prefs.quality];
  const stream = new MediaStream(cam.getVideoTracks());
  let micFailed = false;
  if (mic && S.peer && !S.localStream) {
    const audio = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
    if (mic !== 'default') audio.deviceId = { exact: mic };
    try {
      const a = await navigator.mediaDevices.getUserMedia({ audio, video: false });
      for (const t of a.getAudioTracks()) stream.addTrack(t);
    } catch (err) {
      micFailed = true;
      console.warn('[microfone]', err && err.name, err && err.message);
    }
  }
  if (!S.peer || S.localStream) { stream.getTracks().forEach((t) => t.stop()); return; }
  if (micFailed) toast('Não consegui abrir o microfone — transmitindo a câmera sem som.', 'warn', 7000);
  S.audioMode = stream.getAudioTracks().length ? 'mic' : 'none';
  beginShare(stream, q, prefs, true, [{ label: '' }]);
}

function beginShare(stream, q, prefs, cam, screens) {
  for (const track of stream.getVideoTracks()) {
    // Tela: segura a resolução. Câmera: deixa o navegador equilibrar (gente se mexendo).
    if (!cam) { try { track.contentHint = q.hint; } catch {} }
    track.addEventListener('ended', () => onShareEnded(stream, track));   // janela fechada, monitor ou câmera desligados…
  }

  S.localStream = stream;
  S.cam = cam;
  S.screens = screens;
  S.quality = q;
  S.encoder = prefs.encoder;
  S.encoderUsed = null;
  S.encoderCodec = '';
  S.seq += 1;
  S.since.share = Date.now();
  S.wanted = new Set();
  S.watchers = new Set();
  renderSelf();
  sendState();
  renderShareUI();
  renderStage();
  obsSync();
  sfx('live');
}

// Um dos monitores sumiu (cabo, energia): segue com os que sobraram. Se não sobrou nenhum, para.
function onShareEnded(stream, track) {
  if (S.localStream !== stream) return;
  const i = stream.getVideoTracks().indexOf(track);
  if (!S.cam && S.screens[i]) checkCapture(S.screens[i].id, Date.now() - S.since.share);
  if (stream.getVideoTracks().filter((t) => t.readyState === 'live').length === 0) { stopShare(); return; }
  stream.removeTrack(track);
  const [gone] = S.screens.splice(i, 1);
  for (const id of [...S.outCalls.keys()]) closeOut(id);
  syncCalls();
  sendState();
  renderSelf();
  renderShareUI();
  toast(`${(gone && gone.label) || 'Um monitor'} foi desconectado — a transmissão segue com o resto.`, 'warn', 7000);
}

// A captura parou sozinha com o monitor (ou a janela) ainda lá: foi a captura que falhou. Se foi logo no
// começo, a captura rápida não serve neste PC — desliga e avisa que vale ao abrir o app de novo.
async function checkCapture(id, lasted) {
  if (!IS_APP || !id) return;
  try {
    const list = await window.tav.sources();
    if (!list.some((x) => x.id === id)) return;   // monitor desligado ou janela fechada: normal
    const app = await window.tav.settingsGet();
    if (lasted < 15000 && app.gpuCaptureNow) {
      await window.tav.settingsSet({ gpuCapture: false });
      toast('A captura rápida não funcionou neste PC e foi desligada. Feche e abra o ScreenPLAY para transmitir do jeito comum.', 'warn', 15000);
    } else {
      toast('A captura da tela parou sozinha. Clique em Transmitir para voltar.', 'warn', 9000);
    }
  } catch (err) { console.warn('[captura]', err && err.message); }
}

// A sua prévia: um quadrinho por monitor, lado a lado. As telas aparecem nela a 5 quadros por segundo:
// a 60, só a prévia gastava quase meio núcleo do processador e, com o ScreenPLAY aparecendo na tela
// transmitida, cada quadro dela virava mais um quadro para capturar e enviar. A câmera segue normal.
const PREVIEW_FPS = 5;
let previews = [];
function previewTrack(track) {
  if (S.cam || track.readyState !== 'live') return track;
  const light = track.clone();
  light.applyConstraints({ frameRate: { max: PREVIEW_FPS } }).catch(() => {});
  previews.push(light);
  return light;
}
function renderSelf() {
  const box = $('selfVids');
  for (const v of [...box.querySelectorAll('video')].slice(1)) { v.srcObject = null; v.remove(); }
  for (const t of previews) t.stop();   // cópia esquecida = captura do monitor ligada para sempre
  previews = [];
  const tracks = S.localStream ? S.localStream.getVideoTracks().map(previewTrack) : [];
  $('selfPreview').srcObject = tracks.length ? new MediaStream([tracks[0]]) : null;
  for (const t of tracks.slice(1)) {
    const v = newVideo();
    v.srcObject = new MediaStream([t]);
    box.appendChild(v);
  }
  $('selfBox').style.setProperty('--n', Math.max(1, tracks.length));
}
function newVideo() {
  const v = document.createElement('video');
  v.muted = true;
  v.autoplay = true;
  v.playsInline = true;
  return v;
}

function stopShare(silent) {
  if (!S.localStream) return;
  const stream = S.localStream;
  S.localStream = null;
  stream.getTracks().forEach((t) => t.stop());
  AppAudio.stop();
  S.cam = false;
  S.screens = [];
  S.audioMode = 'none';
  S.encoderUsed = null;
  S.encoderCodec = '';
  S.wanted = new Set();
  S.watchers = new Set();
  for (const id of [...S.outCalls.keys()]) closeOut(id);
  renderSelf();
  obsSync();
  $('reactLayer').textContent = '';
  if (!silent) {
    sendState();
    sfx('liveEnd');
  }
  renderShareUI();
  renderStage();
}

// Manda minha tela só para quem pediu para assistir (e ainda está na sala).
function syncCalls() {
  for (const id of [...S.wanted]) if (!S.view.has(id)) S.wanted.delete(id);
  for (const id of [...S.outCalls.keys()]) if (!S.wanted.has(id)) closeOut(id);
  for (const id of [...S.watchers]) if (!S.wanted.has(id)) S.watchers.delete(id);
  if (!S.localStream) return;
  for (const id of S.wanted) {
    if (id !== S.myId && !S.outCalls.has(id)) callPeer(id);
  }
}

function callPeer(id, tries = 0) {
  if (!S.localStream || !S.peer || S.peer.destroyed || S.peer.disconnected) return;
  const seq = S.seq;
  const encoder = S.encoder;
  const call = S.peer.call(id, S.localStream, { metadata: { seq, screens: S.screens.map((x) => x.label) }, sdpTransform: (sdp) => tuneSdp(sdp, encoder) });
  if (!call) return;
  const entry = { call, seq };
  S.outCalls.set(id, entry);
  tuneSender(call);
  // Quando a conexão abre, essa pessoa começou a ver minha tela.
  const pc = call.peerConnection;
  if (pc) {
    const onConnected = () => {
      if (pc.connectionState !== 'connected') return;
      pc.removeEventListener('connectionstatechange', onConnected);
      if (S.outCalls.get(id) === entry && S.seq === seq) {
        announceViewer(id);
        if (!S.encoderUsed) detectEncoder(pc, seq);
      }
    };
    pc.addEventListener('connectionstatechange', onConnected);
  }
  let retried = false;
  const retry = () => {
    if (retried || S.outCalls.get(id) !== entry) return;
    retried = true;
    S.outCalls.delete(id);
    S.watchers.delete(id);
    renderShareUI();
    if (tries >= 3) return;
    setTimeout(() => {
      if (S.localStream && S.seq === seq && S.wanted.has(id) && S.view.has(id) && !S.outCalls.has(id)) callPeer(id, tries + 1);
    }, 2000);
  };
  call.on('close', retry);
  call.on('error', retry);
}

// Confere qual codificador o navegador realmente usou (a placa pode não estar disponível).
async function detectEncoder(pc, seq) {
  await sleep(1500);
  if (S.seq !== seq || !S.localStream || S.encoderUsed) return;
  try {
    const stats = await pc.getStats();
    stats.forEach((r) => {
      if (r.type !== 'outbound-rtp' || r.kind !== 'video' || !r.encoderImplementation) return;
      const hw = r.powerEfficientEncoder === true || /MediaFoundation|NVIDIA|AMD|Intel|QuickSync/i.test(r.encoderImplementation);
      S.encoderUsed = hw ? 'gpu' : 'cpu';
      const codec = r.codecId && stats.get(r.codecId);
      S.encoderCodec = { 'video/H265': 'HEVC', 'video/H264': 'H.264', 'video/VP8': 'VP8', 'video/VP9': 'VP9', 'video/AV1': 'AV1' }[codec && codec.mimeType] || '';
    });
  } catch { return; }
  if (S.encoder === 'gpu' && S.encoderUsed === 'cpu') {
    toast('A placa de vídeo não pôde codificar a transmissão — usando o processador.', 'warn', 7000);
  }
  if (S.encoderUsed === 'cpu') watchCpu(seq);
  renderShareUI();
}

// Codificando no processador: se cada quadro demora mais do que o tempo que tem até o próximo, quem
// assiste vê travar. Mede por alguns segundos e avisa uma vez por transmissão.
async function watchCpu(seq) {
  let last = null;
  let slow = 0;
  while (S.seq === seq && S.localStream && S.encoderUsed === 'cpu') {
    let frames = 0;
    let time = 0;
    for (const { call } of S.outCalls.values()) {
      try {
        (await call.peerConnection.getStats()).forEach((r) => {
          if (r.type === 'outbound-rtp' && r.kind === 'video') { frames += r.framesEncoded || 0; time += r.totalEncodeTime || 0; }
        });
      } catch { /* essa conexão acabou de fechar */ }
    }
    const n = last ? frames - last.frames : 0;
    if (n >= 30) slow = (time - last.time) / n > .9 / S.quality.fps ? slow + 1 : 0;   // tela parada quase não gera quadro: não conta
    if (slow >= 2) {
      const gpu = S.encoder === 'cpu';
      toast(gpu
        ? 'O processador não está dando conta de codificar e a transmissão pode travar. Clique aqui e troque o codificador para a placa de vídeo.'
        : 'O processador não está dando conta de codificar e a transmissão pode travar. Clique aqui e escolha uma qualidade menor.',
      'warn', 15000, () => openSettings('transmissao'));
      return;
    }
    last = { frames, time };
    await sleep(4000);
  }
}

function closeOut(id) {
  const entry = S.outCalls.get(id);
  S.outCalls.delete(id);
  if (entry) { try { entry.call.close(); } catch {} }
}

// Sobe o limite de bitrate (o padrão deixa a tela borrada em 1080p).
function tuneSender(call) {
  const pc = call.peerConnection;
  if (!pc) return;
  const apply = async () => {
    // Dois monitores não dobram o upload: cada um leva um pouco menos que um sozinho.
    const n = S.screens.length;
    const cut = n > 2 ? .6 : n > 1 ? .75 : 1;
    for (const sender of pc.getSenders()) {
      if (!sender.track || sender.track.kind !== 'video') continue;
      try {
        const params = sender.getParameters();
        if (!params.encodings || !params.encodings.length) continue;
        params.encodings[0].maxBitrate = Math.round(S.quality.bitrate * cut);
        params.encodings[0].maxFramerate = S.quality.fps;
        await sender.setParameters(params);
      } catch (e) { console.warn('[bitrate]', e); }
    }
  };
  const onState = () => {
    if (pc.connectionState === 'connected') {
      pc.removeEventListener('connectionstatechange', onState);
      apply();
      if (S.encoder === 'gpu') for (const ms of FRESH_FRAMES) setTimeout(() => freshFrame(pc), ms);
    }
  };
  pc.addEventListener('connectionstatechange', onState);
}

// Ao conectar, o Chromium testa a velocidade da internet repetindo os pacotes que acabou de mandar. Com uma
// imagem simples (poucos pacotes), as repetições confundem quem recebe HEVC e a imagem congela por 3 s,
// até ele pedir outra. Um quadro completo logo depois da rajada resolve — e um segundo, por garantia.
const FRESH_FRAMES = [400, 1200];
async function freshFrame(pc) {
  if (pc.connectionState !== 'connected') return;
  for (const sender of pc.getSenders()) {
    if (!sender.track || sender.track.kind !== 'video') continue;
    try {
      const params = sender.getParameters();
      await sender.setParameters(params, { encodingOptions: params.encodings.map(() => ({ keyFrame: true })) });
    } catch (e) { console.warn('[quadro completo]', e && e.message); }
  }
}

// ---------------- assistir a tela dos outros ----------------
function onIncomingCall(call) {
  // Só aceita transmissões desta sala que eu pedi para assistir.
  if (!S.code || !call.peer.startsWith(roomId() + '-') || !S.watching.has(call.peer)) { call.close(); return; }
  const seq = Number(call.metadata && call.metadata.seq) || 0;
  const old = S.tiles.get(call.peer);
  if (old && old.seq > seq) { call.close(); return; }
  closeMenu();   // o menu "Separar" é do quadro antigo
  if (old) removeTile(call.peer);

  call.answer(undefined, { sdpTransform: (sdp) => tuneSdp(sdp, null) });   // não envio nada de volta
  if (!S.tiles.size) S.since.watch = Date.now();
  const tile = makeTile(call.peer, seq, call);
  S.tiles.set(call.peer, tile);
  call.on('stream', (stream) => attachStream(tile, stream));
  const end = () => { if (S.tiles.get(call.peer) === tile) removeTile(call.peer); };
  call.on('close', end);
  call.on('error', end);
  renderStage();
}

function makeTile(id, seq, call) {
  // Quem transmite manda o nome de cada monitor junto da chamada ("Tela 1", "Tela 2").
  const names = call.metadata && Array.isArray(call.metadata.screens) ? call.metadata.screens : [];
  const tile = { id, seq, call, parts: [], frames: [], split: false, names: names.slice(0, 8).map((n) => String(n || '').slice(0, 40)) };
  tile.video = newVideo();   // o primeiro monitor; é ele que carrega o som
  tile.video.muted = false;
  tile.parts.push({ video: tile.video });
  // Começa do jeito escolhido; se for só uma reconexão, continua como estava.
  const was = S.sound.get(id);
  tile.sound = was && was.seq === seq ? was : { seq, muted: watchMuted(), vol: 1, quiet: watchMuted() };
  S.sound.set(id, tile.sound);
  tile.frames.push(makeFrame(tile, [0]));
  tile.el = tile.frames[0].el;
  dressTile(tile);
  tile.video.addEventListener('playing', () => {
    tile.playing = true;
    for (const f of tile.frames) f.el.querySelector('.tile-wait').classList.add('hidden');
  });
  setTimeout(() => {
    if (!tile.el.isConnected || tile.video.readyState >= 2) return;
    tile.el.querySelector('.tile-wait span').textContent =
      'Ainda conectando… Se não abrir, a rede de um de vocês pode estar bloqueando a conexão direta.';
  }, 20000);
  return tile;
}

// Um quadro na tela, com os botões. Todos os quadros da mesma pessoa mandam no mesmo som.
function makeFrame(tile, idx) {
  const { id } = tile;
  const el = document.createElement('div');
  el.className = 'tile';
  el.innerHTML = `
    <div class="vids"></div>
    <div class="react-layer"></div>
    <div class="tile-wait"><div class="spin"></div><span>Conectando à transmissão…</span></div>
    <button class="unmute hidden" type="button">${svg(ICON.mute, 16)}<span>Sem som. Clique para ouvir</span></button>
    <div class="tile-bar">
      <span class="tname"></span>
      <span class="aud-off hidden">sem som</span>
      <div class="reacts"></div>
      <div class="aud hidden">
        <button class="ib mute" type="button" title="Silenciar">${svg(ICON.vol)}</button>
        <input class="vol" type="range" min="0" max="1" step="0.05" value="1" aria-label="Volume">
      </div>
      <button class="ib split hidden" type="button"></button>
      <button class="ib obs" type="button" title="Copiar o link desta imagem para o OBS (Fonte de navegador)">${svg(ICON.link)}</button>
      <button class="ib pop" type="button" title="Abrir numa janela do Windows">${svg(ICON.popout)}</button>
      <button class="ib fs" type="button" title="Tela cheia (ou clique duas vezes)">${svg(ICON.fs)}</button>
      <button class="ib stopw" type="button">${svg(ICON.close)}</button>
    </div>
    ${['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'].map((d) => `<i class="rz ${d}" data-d="${d}"></i>`).join('')}`;
  const f = { tile, idx, el, key: idx.includes(0) ? id : `${id}#${idx[0]}`, hidden: false };
  frameOfEl.set(el, f);
  const vids = el.querySelector('.vids');

  const reacts = el.querySelector('.reacts');
  for (const emoji of REACTIONS) {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = emoji;
    b.title = 'Reagir';
    b.onclick = () => react(id, emoji);
    reacts.appendChild(b);
  }

  const snd = tile.sound;
  el.querySelector('.mute').onclick = () => {
    snd.muted = !snd.muted && snd.vol > 0;
    if (!snd.muted && snd.vol === 0) snd.vol = .8;
    applySound(tile);
  };
  el.querySelector('.vol').oninput = (e) => {
    snd.vol = Number(e.target.value);
    snd.muted = snd.vol === 0;
    applySound(tile);
  };
  el.querySelector('.unmute').onclick = () => {
    snd.muted = false;
    if (snd.vol === 0) snd.vol = .8;
    applySound(tile);
    tile.video.play().catch(() => {});
  };

  const toggleFs = () => {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else el.requestFullscreen().catch(() => {});
  };
  el.querySelector('.fs').onclick = toggleFs;
  vids.ondblclick = toggleFs;
  const part = () => (tile.split ? f.idx[0] : null);
  el.querySelector('.pop').onclick = () => popOut(id, part());
  el.querySelector('.obs').onclick = () => {
    const key = popKey(id);
    if (!key.startsWith('u:')) { toast('Não deu pra gerar o link dessa pessoa.', 'err'); return; }
    copyObsLink('u/' + key.slice(2) + (tile.split ? `/${f.idx[0] + 1}` : ''), `de ${nameOf(id)}`);
  };
  el.querySelector('.split').onclick = (e) => {
    if (tile.split) { joinTile(id); return; }
    const btn = e.currentTarget;
    if (menuOpen() && menuAnchor === btn) { closeMenu(); return; }
    const r = btn.getBoundingClientRect();
    openMenu([
      { icon: ICON.split, label: 'Separar aqui no app', sub: 'Cada monitor vira um quadro que você move e redimensiona', run: () => splitTile(id) },
      { icon: ICON.popout, label: 'Abrir em janelas do Windows', sub: 'Uma janela para cada monitor, em qualquer lugar da sua tela',
        run: () => tile.parts.forEach((_, i) => popOut(id, i)) },
    ], r.left - 120, r.top - 128, btn);
  };
  el.querySelector('.stopw').onclick = () => hideFrame(f);

  // Clicar numa tela pequena (embaixo) traz ela pro destaque.
  el.addEventListener('click', (e) => {
    if (el.classList.contains('tmini') && !e.target.closest('button, input')) focusTile(f.key);
  });
  // Tamanho livre: borda ou canto muda o tamanho; arrastar a imagem muda o lugar.
  for (const h of el.querySelectorAll('.rz')) h.addEventListener('pointerdown', (e) => { e.preventDefault(); dragFrame(f, h.dataset.d, e); });
  vids.addEventListener('pointerdown', (e) => { if (FREE.on && !document.fullscreenElement) dragFrame(f, '', e); });

  // Esconde a barra quando o mouse fica parado (ou sai).
  let idleTimer;
  const rest = () => el.classList.add('idle');
  const wake = () => {
    el.classList.remove('idle');
    clearTimeout(idleTimer);
    idleTimer = setTimeout(rest, 2500);
  };
  el.addEventListener('mousemove', wake);
  el.addEventListener('mouseleave', () => { clearTimeout(idleTimer); idleTimer = setTimeout(rest, 400); });
  wake();

  $('grid').prepend(el);
  frameSizer.observe(el);
  return f;
}

// Põe cada vídeo no seu quadro e acerta nomes e botões (depois de separar, juntar, trocar de nome…).
function dressTile(tile) {
  const many = tile.parts.length > 1;
  const label = (i) => tile.names[i] || `Tela ${i + 1}`;
  for (const f of tile.frames) {
    const box = f.el.querySelector('.vids');
    for (const v of frameVideos(f)) {
      if (v.parentNode === box) continue;
      box.appendChild(v);   // trocar de lugar pausa o vídeo
      if (v.srcObject) v.play().catch(() => {});
    }
    f.el.classList.toggle('multi', f.idx.length > 1);
    f.el.querySelector('.tname').textContent = nameOf(tile.id) + (tile.split ? ` · ${label(f.idx[0])}` : many ? ` · ${tile.parts.length} monitores` : '');
    f.el.querySelector('.tile-wait').classList.toggle('hidden', !!tile.playing);
    const split = f.el.querySelector('.split');
    split.classList.toggle('hidden', !many);
    split.innerHTML = svg(tile.split ? ICON.join : ICON.split);
    split.title = tile.split ? 'Juntar monitores' : 'Separar monitores';
    f.el.querySelector('.stopw').title = tile.split ? 'Fechar este monitor' : 'Parar de assistir';
    layoutFrame(f);
  }
  applySound(tile);
}

function applySound(tile) {
  const snd = tile.sound;
  const has = !!tile.stream && tile.stream.getAudioTracks().length > 0;
  if (!snd.muted) snd.quiet = false;
  tile.video.muted = snd.muted;
  tile.video.volume = snd.vol;
  const first = tile.frames.find((f) => !f.hidden);
  for (const f of tile.frames) {
    const q = (sel) => f.el.querySelector(sel);
    q('.aud').classList.toggle('hidden', !has);
    q('.aud-off').classList.toggle('hidden', has || !tile.stream);
    q('.unmute').classList.toggle('hidden', !(has && snd.quiet && f === first));   // só quando começou sem som, e uma vez só
    q('.mute').innerHTML = svg(snd.muted ? ICON.mute : ICON.vol);
    q('.mute').title = snd.muted ? 'Ativar som' : 'Silenciar';
    q('.mute').classList.toggle('off', snd.muted);
    q('.vol').value = snd.muted ? 0 : snd.vol;
  }
}

function attachStream(tile, stream) {
  if (tile.stream === stream) return;
  tile.stream = stream;
  const sync = () => {
    if (tile.stream !== stream) return;
    // A ordem dos monitores é a ordem das faixas na conexão.
    const pc = tile.call.peerConnection;
    const order = pc ? pc.getTransceivers().map((t) => t.receiver.track) : [];
    const vids = stream.getVideoTracks().sort((a, b) => order.indexOf(a) - order.indexOf(b));
    const audio = stream.getAudioTracks();
    if (vids.length > 1) {
      setTracks(tile.video, [vids[0], ...audio]);
      vids.slice(1).forEach((t, i) => {
        let part = tile.parts[i + 1];
        if (!part) {
          part = { video: newVideo() };
          part.video.addEventListener('resize', () => tile.frames.forEach(layoutFrame));
          tile.parts.push(part);
        }
        setTracks(part.video, [t]);
      });
      if (!tile.split) tile.frames[0].idx = tile.parts.map((_, i) => i);
    } else if (tile.video.srcObject !== stream) {
      tile.video.srcObject = stream;
    }
    dressTile(tile);
  };
  sync();
  tile.video.addEventListener('resize', () => tile.frames.forEach(layoutFrame));
  stream.addEventListener('addtrack', () => { sync(); popsFollow(); });
  stream.addEventListener('removetrack', sync);
  tile.video.play().catch(() => {
    // Som automático bloqueado: toca mudo e oferece um botão.
    tile.sound.muted = true;
    tile.sound.quiet = true;
    applySound(tile);
    tile.video.play().catch(() => {});
  });
  for (const p of tile.parts.slice(1)) p.video.play().catch(() => {});
  renderStage();
  popsFollow();
}
// Troca as faixas de um vídeo sem recarregar à toa.
function setTracks(video, tracks) {
  const now = video.srcObject ? video.srcObject.getTracks() : [];
  if (now.length === tracks.length && tracks.every((t) => now.includes(t))) return;
  video.srcObject = new MediaStream(tracks);
  video.play().catch(() => {});
}

function removeTile(id) {
  const tile = S.tiles.get(id);
  if (!tile) return;
  S.tiles.delete(id);
  try { tile.call.close(); } catch {}
  for (const f of tile.frames) dropFrame(f);
  for (const p of tile.parts) p.video.srcObject = null;
  renderStage();
  popsFollow();
  // A conexão caiu mas a pessoa continua transmitindo: se tem janela separada aberta, reconecta.
  setTimeout(popsFollow, 2500);
}

// ---------------- janela separada (pra capturar no OBS) ----------------
// Uma janela limpa, só com a imagem de uma pessoa (sem botões nem textos), que o OBS pega com
// "Captura de janela". Ela fica ligada à PESSOA (conta), não à transmissão: se a pessoa parar e
// voltar, sair e entrar de novo na sala, ou a conexão cair, a imagem volta sozinha na mesma
// janela — o OBS não perde a captura. Sem som (o som continua saindo pela janela principal).
const POPS = new Map();   // chave da pessoa (+ '#n' se for só um monitor) -> { key, base, part, id, win, title }
let popSeq = 0;
function popKey(id) {
  const p = S.view.get(id);
  return p && p.uid ? 'u:' + p.uid : 'p:' + id;
}
function popVideo(pop) {
  try { return pop.win.closed ? null : pop.win.document.getElementById('v'); } catch { return null; }   // o primeiro vídeo
}
// Monta a página da janela (de novo, se o Electron trocou o documento em branco por outro).
function popBuild(pop) {
  let doc;
  try { doc = pop.win.document; } catch { return null; }
  if (!doc || !doc.body) return null;
  let video = doc.getElementById('v');
  if (video) return video;
  doc.title = pop.title;
  doc.documentElement.style.cssText = 'height:100%;background:#000';
  doc.body.style.cssText = 'margin:0;height:100%;background:#000;overflow:hidden';
  video = doc.createElement('video');
  video.id = 'v';
  video.autoplay = true;
  video.muted = true;
  video.playsInline = true;
  video.style.cssText = POP_VIDEO;
  const wall = doc.createElement('div');   // os monitores juntos (ou um só)
  wall.id = 'w';
  wall.style.cssText = 'width:100%;height:100%;display:grid;place-content:center;gap:0';
  wall.appendChild(video);
  doc.body.appendChild(wall);
  pop.win.addEventListener('resize', () => popFit(pop));
  // O cursor some com o mouse parado (pra não aparecer na live). Duplo clique = tela cheia.
  let idle = null;
  const wake = () => {
    doc.body.style.cursor = '';
    clearTimeout(idle);
    idle = setTimeout(() => { doc.body.style.cursor = 'none'; }, 1500);
  };
  doc.addEventListener('mousemove', wake);
  wake();
  wall.addEventListener('dblclick', () => {
    if (doc.fullscreenElement) doc.exitFullscreen().catch(() => {});
    else doc.documentElement.requestFullscreen().catch(() => {});
  });
  pop.win.addEventListener('pagehide', () => setTimeout(() => {
    if (POPS.get(pop.key) === pop && pop.win.closed) POPS.delete(pop.key);
  }, 0));
  return video;
}
const POP_VIDEO = 'width:100%;height:100%;min-width:0;min-height:0;object-fit:contain;display:block;background:#000';
function popFit(pop) {
  const video = popVideo(pop);
  if (!video) return;
  const wall = video.parentNode;
  const vids = [...wall.querySelectorAll('video')];
  if (vids.length > 1) fitVideos(wall, vids, pop.win.innerWidth, pop.win.innerHeight);
  else { wall.style.gridTemplateColumns = '100%'; wall.style.gridAutoRows = '100%'; }
}
// part = número do monitor (0, 1…) ou null para todos juntos.
function popOut(id, part = null) {
  if (!IS_APP) return;
  const base = popKey(id);
  const key = base + (part === null ? '' : '#' + part);
  const old = POPS.get(key);
  if (old && !old.win.closed) {
    old.id = id;
    feedPop(old);
    old.win.focus();
    return;
  }
  const tile = S.tiles.get(id);
  const title = `ScreenPLAY - ${nameOf(id)}` + (part === null ? '' : ` (${(tile && tile.names[part]) || `Tela ${part + 1}`})`);
  const win = window.open('about:blank', 'sp-pop-' + (++popSeq));
  if (!win) { toast('Não consegui abrir a janela separada.', 'err'); return; }
  const pop = { key, base, part, id, win, title };
  POPS.set(key, pop);
  popBuild(pop);
  win.addEventListener('load', () => { popBuild(pop); feedPop(pop); });
  setTimeout(() => { popBuild(pop); feedPop(pop); }, 400);
  feedPop(pop);
  if (!store('tav-pop-tip')) {
    store('tav-pop-tip', '1');
    toast('No OBS: Fonte → “Captura de janela” → escolha esta janela. Ela pode ficar atrás das outras, ' +
      'só não minimize.', 'ok', 12000);
  }
}
// Põe na janela a imagem que estou recebendo dessa pessoa agora (ou deixa preta se não tem).
function feedPop(pop) {
  const first = popVideo(pop) || popBuild(pop);
  if (!first) return;
  const tile = S.tiles.get(pop.id);
  const parts = !tile ? [] : pop.part === null ? tile.parts : tile.parts.slice(pop.part, pop.part + 1);
  const wall = first.parentNode;
  const vids = [...wall.querySelectorAll('video')];
  while (vids.length > Math.max(1, parts.length)) { const v = vids.pop(); v.srcObject = null; v.remove(); }
  while (vids.length < parts.length) {
    const v = pop.win.document.createElement('video');
    v.autoplay = true;
    v.muted = true;
    v.playsInline = true;
    v.style.cssText = POP_VIDEO;
    wall.appendChild(v);
    vids.push(v);
  }
  vids.forEach((v, i) => {
    const stream = (parts[i] && parts[i].video.srcObject) || null;
    if (v.srcObject === stream) return;
    v.srcObject = stream;
    v.onresize = () => popFit(pop);
    if (stream) v.play().catch(() => {});
  });
  popFit(pop);
}
// Depois de qualquer mudança na sala: acha a pessoa de cada janela (pode ter voltado com outro id)
// e, se ela está transmitindo e eu não estou assistindo, volta a assistir sozinho.
// Vale também pra quem tem link do OBS aberto. Se eu parei de assistir de propósito, só volta
// sozinho quando a pessoa começar uma transmissão nova.
const noAuto = new Map();   // chave da pessoa -> seq da transmissão que eu fechei
function popsFollow() {
  for (const pop of [...POPS.values()]) {
    if (pop.win.closed) { POPS.delete(pop.key); continue; }
    const id = [...S.view.keys()].find((pid) => pid !== S.myId && popKey(pid) === pop.base);
    if (id) pop.id = id;
  }
  const keys = new Set([...[...POPS.values()].map((p) => p.base), ...obsKeys()]);
  for (const [id, p] of S.view) {
    if (id === S.myId || !keys.has(popKey(id))) continue;
    if (p.sharing && S.entered && !S.leaving && !S.tiles.has(id) && !S.watching.has(id) && noAuto.get(popKey(id)) !== p.seq) watch(id);
  }
  for (const pop of POPS.values()) feedPop(pop);
  obsSync();
}
// ---------------- links para o OBS ("Fonte de navegador") ----------------
// O OBS abre uma página do próprio PC (servida pelo main.js) e ela recebe daqui, por WebRTC local,
// só uma imagem: a minha câmera (/eu) ou a de um amigo (/u/<conta>). Funciona com o ScreenPLAY
// minimizado. Se a imagem trocar (a pessoa religou a câmera, voltou à sala), a conexão é refeita.
const OBS = { sessions: new Map(), info: null };   // sid -> { sid, slot, pc, n, sig }
const OBS_BITRATE = 20000000;   // no mesmo PC: qualidade alta sem custo de internet

async function obsLink(slot) {
  if (!IS_APP || !window.tav.obsInfo) return '';
  try { OBS.info = await window.tav.obsInfo(); } catch { OBS.info = null; }
  if (!OBS.info || !OBS.info.port) return '';
  return `http://127.0.0.1:${OBS.info.port}/${slot}?k=${OBS.info.key}`;
}
async function copyObsLink(slot, who) {
  const url = await obsLink(slot);
  if (!url) { toast('O link do OBS não está disponível (outro programa ocupando a porta?). Feche e abra o ScreenPLAY.', 'err', 8000); return; }
  await copy(url, `Link da câmera ${who} copiado! No OBS: Fontes → + → “Navegador” → cole o link em URL e use ` +
    'largura 1920 e altura 1080. Pode deixar o ScreenPLAY minimizado.', 12000);
}
// A imagem que vai pra cada link: a minha câmera (sem o meu microfone — o OBS já pega o seu) ou a
// tela que estou recebendo do amigo (com o som dele).
function obsSource(slot) {
  if (slot === 'eu') {
    if (!S.localStream || !S.cam) return null;
    const v = S.localStream.getVideoTracks();
    return v.length ? new MediaStream(v) : null;
  }
  const [, uid, part] = slot.split('/');   // u/<conta> = todos os monitores; u/<conta>/2 = só o segundo
  for (const [id, tile] of S.tiles) {
    if (popKey(id) !== 'u:' + uid || !tile.video.srcObject) continue;
    const parts = part ? tile.parts.slice(Number(part) - 1, Number(part)) : tile.parts;
    if (!parts.length) return null;
    if (tile.parts.length === 1) return tile.video.srcObject;
    return new MediaStream([...parts.flatMap((p) => p.video.srcObject.getVideoTracks()), ...tile.stream.getAudioTracks()]);
  }
  return null;
}
const trackSig = (stream) => (stream ? stream.getTracks().map((t) => t.id).sort().join(',') : '');

function obsSync() {
  for (const ses of OBS.sessions.values()) {
    const src = obsSource(ses.slot);
    const sig = trackSig(src);
    if (sig === ses.sig) continue;
    ses.sig = sig;
    obsOffer(ses, src).catch((err) => console.warn('[obs]', err));
  }
}
async function obsOffer(ses, src) {
  if (ses.pc) { try { ses.pc.close(); } catch {} }
  ses.pc = null;
  const n = ++ses.n;
  if (!src) { window.tav.obsSend(ses.sid, { t: 'idle' }); return; }
  const pc = new RTCPeerConnection({ iceServers: [] });
  ses.pc = pc;
  for (const track of src.getTracks()) {
    const tr = pc.addTransceiver(track, { direction: 'sendonly', streams: [src] });
    if (track.kind === 'video') {
      // H.264 primeiro (placa de vídeo); se o navegador do OBS não tiver, cai pro VP8 sozinho.
      const caps = RTCRtpSender.getCapabilities('video').codecs;
      const rank = (c) => (/h264/i.test(c.mimeType) ? 0 : /vp8/i.test(c.mimeType) ? 1 : /h265|av1|vp9/i.test(c.mimeType) ? 3 : 2);
      try { tr.setCodecPreferences(caps.slice().sort((a, b) => rank(a) - rank(b)).filter((c) => !/h265/i.test(c.mimeType))); } catch {}
    }
  }
  pc.addEventListener('connectionstatechange', async () => {
    if (pc.connectionState !== 'connected') return;
    for (const sender of pc.getSenders()) {
      if (!sender.track || sender.track.kind !== 'video') continue;
      try {
        const params = sender.getParameters();
        if (!params.encodings || !params.encodings.length) continue;
        params.encodings[0].maxBitrate = OBS_BITRATE;
        params.degradationPreference = 'maintain-resolution';
        await sender.setParameters(params);
      } catch (e) { console.warn('[obs] bitrate', e); }
    }
  });
  await pc.setLocalDescription(await pc.createOffer());
  await new Promise((res) => {
    if (pc.iceGatheringState === 'complete') return res();
    const t = setTimeout(res, 2000);
    pc.addEventListener('icegatheringstatechange', () => { if (pc.iceGatheringState === 'complete') { clearTimeout(t); res(); } });
  });
  if (ses.pc !== pc || ses.n !== n) return;
  window.tav.obsSend(ses.sid, { t: 'offer', n, sdp: pc.localDescription.sdp });
}
function onObsEvent(ev) {
  if (!ev || typeof ev.sid !== 'string') return;
  if (ev.type === 'open') {
    const old = OBS.sessions.get(ev.sid);
    if (old && old.pc) { try { old.pc.close(); } catch {} }
    OBS.sessions.set(ev.sid, { sid: ev.sid, slot: String(ev.slot || ''), pc: null, n: 0, sig: null });
    popsFollow();   // link de um amigo que está transmitindo: começa a assistir sozinho
    obsSync();
  } else if (ev.type === 'close') {
    const ses = OBS.sessions.get(ev.sid);
    OBS.sessions.delete(ev.sid);
    if (ses && ses.pc) { try { ses.pc.close(); } catch {} }
  } else if (ev.type === 'msg') {
    const ses = OBS.sessions.get(ev.sid);
    const msg = ev.msg || {};
    if (ses && ses.pc && msg.t === 'answer' && msg.n === ses.n && typeof msg.sdp === 'string') {
      ses.pc.setRemoteDescription({ type: 'answer', sdp: msg.sdp }).catch((err) => console.warn('[obs] answer', err));
    }
  }
}
if (IS_APP && window.tav.onObs) window.tav.onObs(onObsEvent);
// Pessoas que têm link do OBS aberto (chave igual à da janela separada: 'u:<conta>').
const obsKeys = () => new Set([...OBS.sessions.values()].filter((s) => s.slot.startsWith('u/')).map((s) => 'u:' + s.slot.split('/')[1]));

function closePop(base) {   // todas as janelas dessa pessoa
  for (const pop of [...POPS.values()]) {
    if (pop.base !== base) continue;
    POPS.delete(pop.key);
    if (!pop.win.closed) { try { pop.win.close(); } catch {} }
  }
}
function closeAllPops() {
  for (const pop of [...POPS.values()]) closePop(pop.base);
}

// O codificador só vale depois de "Aplicar" (assim fica claro que mudou).
function markEncoderApply() {
  const pending = $('setEncoder').value !== sharePrefs().encoder;
  const btn = $('setEncoderApply');
  btn.disabled = !pending;
  btn.classList.toggle('primary', pending);
  btn.textContent = pending ? 'Aplicar' : 'Aplicado ✓';
}

function applyEncoder() {
  const encoder = $('setEncoder').value === 'cpu' ? 'cpu' : 'gpu';
  store('tav-encoder', encoder);
  markEncoderApply();
  const name = encoder === 'gpu' ? `placa de vídeo${S.hw.gpu ? ' ' + S.hw.gpu : ''}` : `processador${S.hw.cpu ? ' ' + S.hw.cpu : ''}`;
  if (S.localStream && S.encoder !== encoder) {
    // Já transmitindo: reconecta quem está assistindo com o novo codificador.
    S.encoder = encoder;
    S.encoderUsed = null;
    S.encoderCodec = '';
    for (const id of [...S.outCalls.keys()]) closeOut(id);
    syncCalls();
    renderShareUI();
    toast(`Codificador aplicado: ${name}. Reconectando quem está assistindo…`, 'ok');
  } else {
    toast(`Codificador aplicado: ${name}. Vale na próxima vez que você transmitir.`, 'ok');
  }
}

// ---------------- marca do processador e da placa de vídeo ----------------
function labelEncoders() {
  for (const o of $('setEncoder').options) {
    if (o.value === 'gpu') o.textContent = S.hw.gpu ? `HEVC / H.264 · Placa ${S.hw.gpu}` : 'HEVC / H.264 · Placa de vídeo';
    if (o.value === 'cpu') o.textContent = S.hw.cpu ? `VP8 · Processador ${S.hw.cpu}` : 'VP8 · Processador';
  }
}
if (IS_APP && window.tav.hardware) {
  window.tav.hardware().then((hw) => {
    S.hw = { cpu: (hw && hw.cpu) || '', gpu: (hw && hw.gpu) || '' };
    labelEncoders();
    renderShareUI();
  }).catch(() => {});
}

// ---------------- grupos (estilo Discord) ----------------
// Barra da esquerda = seus grupos. Dentro de cada grupo: canais de texto (conversa ao vivo pelo
// Firebase) e salas de transmissão (a sala de sempre, pelo PeerJS — o código é o ID do canal).
// Só o dono do grupo cria, renomeia e apaga canais.
const ROOM_BEAT = 2 * 60 * 1000;    // quem cuida da sala avisa "ainda estamos aqui" a cada 2 min
const ROOM_FRESH = 5 * 60 * 1000;   // aviso mais velho que isso = sala vazia (o PC de quem cuidava caiu)
const MSG_GAP = 7 * 60 * 1000;      // mensagens seguidas da mesma pessoa (até 7 min) ficam juntas
const G = {
  uid: '', list: new Map(), ready: false, unsub: null, error: '',
  gid: '', channels: null, chError: '', chUnsub: null, rooms: {}, roomsUnsub: null,
  cid: '', view: 'welcome',
  goneOk: new Set(),    // grupos que eu mesmo saí ou apaguei (sem aviso)
  synced: new Set(),    // grupos onde já atualizei meu nome
  wantGid: '',          // abrir assim que aparecer na lista (acabei de criar ou entrar)
  wantCid: '',          // idem, para um canal de texto que acabei de criar
  dm: '',               // conversa privada aberta (no Início)
  wantDm: '',           // abrir assim que a conversa nova aparecer
};
// Mensagens do canal de texto aberto.
const M = { t: null, key: '', live: [], older: [], more: false, loaded: false, loading: false, error: '', unsub: null, atBottom: true };
const GAPI = () => window.SPAuth.groups;

const GROUP_ERRORS = {
  'group/name': 'Dê um nome para o grupo.',
  'channel/name': 'Dê um nome para o canal.',
  'invite/invalid': 'O convite tem 8 letras e números. Confira e tente de novo.',
  'invite/not-found': 'Não achei nenhum grupo com esse convite. Confira o código (o dono pode ter trocado).',
  'permission-denied': 'O Firebase não deixou. Confira se as regras novas do Firestore foram publicadas.',
  'unavailable': 'Sem conexão com o banco de dados. Confira sua internet.',
  'auth/no-user': 'Entre na sua conta de novo.',
};
function groupErr(err, what) {
  return GROUP_ERRORS[err && err.code] || `${what || 'Não deu certo'}${err && err.code ? ` (${err.code})` : ''}.`;
}
const groupOf = (gid) => G.list.get(gid);
function isOwner(gid = G.gid) {
  const g = groupOf(gid);
  return !!(g && g.ownerUid === G.uid);
}
const sortedGroups = () => [...G.list.values()].sort((a, b) => (a.createdAt || 0) - (b.createdAt || 0) || a.name.localeCompare(b.name));
function groupInitials(name) {
  const words = String(name || '').trim().split(/\s+/).filter(Boolean);
  if (!words.length) return '?';
  const first = (w) => Array.from(w)[0] || '';
  return (words.length > 1 ? first(words[0]) + first(words[1]) : Array.from(words[0]).slice(0, 2).join('')).toUpperCase();
}

// Último grupo e último canal abertos (por conta).
function loadNav() {
  try { return JSON.parse(store('sp-nav-' + G.uid) || '{}') || {}; } catch { return {}; }
}
function saveNav() {
  if (!G.uid) return;
  const nav = loadNav();
  nav.gid = G.gid;
  nav.last = nav.last && typeof nav.last === 'object' ? nav.last : {};
  if (G.gid && G.cid) nav.last[G.gid] = G.cid;
  store('sp-nav-' + G.uid, JSON.stringify(nav));
}

// ----- ligar / desligar (entrar e sair da conta) -----
function startGroups(uid) {
  if (G.uid === uid && G.unsub) return;
  stopGroups();
  G.uid = uid;
  startDms();
  startPings();
  bigStart(uid);
  G.unsub = GAPI().watchGroups(onGroups, (err) => {
    G.ready = true;
    G.error = groupErr(err, 'Não consegui carregar seus grupos');
    renderAll();
  });
  renderAll();
}
function stopGroups() {
  if (G.unsub) { try { G.unsub(); } catch {} }
  closeGroup();
  stopMessages();
  stopDms();
  stopPings();
  bigStop();
  Object.assign(G, { uid: '', list: new Map(), ready: false, unsub: null, error: '', goneOk: new Set(), synced: new Set(), wantGid: '', dm: '', wantDm: '' });
}
// Para de ouvir o grupo aberto.
function closeGroup() {
  if (G.chUnsub) { try { G.chUnsub(); } catch {} }
  if (G.roomsUnsub) { try { G.roomsUnsub(); } catch {} }
  stopMessages();
  Object.assign(G, { gid: '', cid: '', wantCid: '', channels: null, chError: '', chUnsub: null, rooms: {}, roomsUnsub: null });
}
function renderAll() {
  renderRail();
  renderGroupHead();
  renderChannels();
  refreshView();
}

function onGroups(list) {
  const prev = G.list;
  G.list = new Map(list.map((g) => [g.id, g]));
  G.error = '';
  for (const [gid, g] of prev) {
    if (G.list.has(gid)) continue;
    if (!G.goneOk.delete(gid)) toast(`Você não está mais no grupo “${g.name}”.`, 'warn', 6000);
    if (S.group && S.group.gid === gid) leaveRoom();
    if (G.gid === gid) closeGroup();
  }
  syncMemberNames();
  const first = !G.ready;
  G.ready = true;
  if (G.wantGid && G.list.has(G.wantGid)) {
    const gid = G.wantGid;
    G.wantGid = '';
    openGroup(gid);
  } else if (first) {
    // Abre onde parou (ou o primeiro grupo). Se da última vez estava no Início, continua lá.
    const nav = loadNav();
    const pick = G.list.has(nav.gid) ? nav.gid : nav.gid === '' ? '' : (sortedGroups()[0] || {}).id;
    if (pick) openGroup(pick);
    else renderAll();
  } else {
    renderAll();
  }
  if (S.group) { renderRoomHead(); renderVoice(); }
}

// Meu nome dentro de cada grupo acompanha o usuário da conta.
function syncMemberNames() {
  const me = window.SPAuth.profile();
  if (!me || !me.nick) return;
  for (const g of G.list.values()) {
    const mine = g.members[G.uid];
    const key = `${g.id}:${me.nick}`;
    if (!mine || mine.name === me.nick || G.synced.has(key)) continue;
    G.synced.add(key);
    GAPI().syncMemberName(g.id).catch((err) => console.warn('[grupos] nome', err && err.code));
  }
}

// ----- navegação -----
function openHome() {
  closeGroup();
  G.dm = '';
  saveNav();
  renderRail();
  renderGroupHead();
  showView('welcome');
}

function openGroup(gid) {
  if (!G.list.has(gid)) return openHome();
  if (G.gid !== gid) {
    closeGroup();
    G.gid = gid;
    G.chUnsub = GAPI().watchChannels(gid, (list) => onChannels(gid, list), (err) => {
      if (G.gid !== gid) return;
      G.chError = groupErr(err, 'Não consegui carregar os canais');
      renderChannels();
      refreshView();
    });
    G.roomsUnsub = GAPI().watchRooms(gid, (rooms) => {
      if (G.gid !== gid) return;
      G.rooms = rooms;
      renderChannels();
    });
  }
  saveNav();
  renderRail();
  renderGroupHead();
  // Estou vendo a sala deste grupo: continuo nela. Senão, abre o canal de texto.
  if (G.view === 'room' && S.group && S.group.gid === gid) renderChannels();
  else showDefaultView();
}

function onChannels(gid, list) {
  if (G.gid !== gid) return;
  G.channels = list;
  G.chError = '';
  if (S.group && S.group.gid === gid) {
    const ch = list.find((c) => c.id === S.group.cid);
    if (!ch) {
      leaveRoom('A sala foi apagada pelo dono do grupo.');
    } else if (ch.name !== S.group.name) {
      S.group.name = ch.name;
      renderRoomHead();
      renderVoice();
    }
  }
  if (G.cid && !list.some((c) => c.id === G.cid && c.type === 'text')) {
    G.cid = '';
    stopMessages();
  }
  if (G.wantCid && list.some((c) => c.id === G.wantCid)) {
    const cid = G.wantCid;
    G.wantCid = '';
    openChat(cid, true);
    return;
  }
  renderChannels();
  refreshView();
}

// Mostra de novo o que faz sentido, sem tirar a pessoa de onde ela está.
function refreshView() {
  if (G.view === 'room') return;
  if (G.view === 'chat' && M.t) {
    const dmOk = M.t.did && !G.gid && D.list.has(M.t.did);
    const chOk = !M.t.did && G.cid && M.key === chatKey({ gid: G.gid, cid: G.cid })
      && (G.channels || []).some((c) => c.id === G.cid);
    if (dmOk || chOk) {
      renderChatHead();
      return;
    }
  }
  showDefaultView();
}
function showDefaultView() {
  if (!G.gid) {
    if (G.dm && openDm(G.dm)) return;
    return showView('welcome');
  }
  if (G.channels === null) return showView('nochan');
  const texts = G.channels.filter((c) => c.type === 'text');
  const want = G.cid || (loadNav().last || {})[G.gid];
  const pick = texts.find((c) => c.id === want) || texts[0];
  if (pick) openChat(pick.id);
  else showView('nochan');
}

function showView(name) {
  G.view = name;
  for (const [id, v] of [['welcomeView', 'welcome'], ['noChanView', 'nochan'], ['chatView', 'chat'], ['roomView', 'room']]) {
    $(id).classList.toggle('hidden', v !== name);
  }
  renderVoice();   // dentro da sala os botões ficam no cabeçalho dela
  if (name === 'welcome') renderWelcome();
  if (name === 'nochan') renderNoChan();
  if (name === 'chat' && M.atBottom) $('msgList').scrollTop = $('msgList').scrollHeight;
  renderChannels();
}

function renderWelcome() {
  const has = G.list.size > 0;
  $('welcomeTitle').textContent = !G.ready ? 'Carregando seus grupos…'
    : G.error ? 'Não consegui carregar seus grupos'
    : has ? `Olá, ${S.myName}!` : 'Crie seu primeiro grupo';
  $('welcomeText').textContent = !G.ready ? '' : G.error || (has
    ? 'Escolha um grupo lá em cima, crie outro ou entre num com convite.'
    : 'Um grupo é o cantinho seu e dos seus amigos: canais de texto pra conversar e salas pra transmitir a tela.');
  $('welcomeCreate').classList.toggle('hidden', !G.ready || !!G.error);
  $('welcomeJoin').classList.toggle('hidden', !G.ready || !!G.error);
}
function renderNoChan() {
  const loading = !G.chError && G.channels === null;
  $('noChanTitle').textContent = G.chError ? 'Não consegui abrir o grupo' : loading ? 'Carregando…' : 'Nenhum canal de texto';
  $('noChanText').textContent = G.chError || (loading ? '' : isOwner()
    ? 'Crie um no + ao lado de “Conversas”.'
    : 'O dono do grupo ainda não criou canais de texto.');
}

// ----- barra dos grupos -----
function renderRail() {
  const box = $('groupList');
  box.textContent = '';
  for (const g of sortedGroups()) {
    const item = document.createElement('div');
    item.className = 'rail-item' + (g.id === G.gid ? ' active' : '');
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'rail-btn';
    b.title = g.name;
    const pic = document.createElement('span');
    pic.className = 'g-pic';
    if (g.photo) paintPhoto(pic, g.photo);
    else pic.textContent = groupInitials(g.name);
    const name = document.createElement('span');
    name.className = 'g-name';
    name.textContent = g.name;
    b.append(pic, name);
    b.onclick = () => openGroup(g.id);
    b.oncontextmenu = (e) => { e.preventDefault(); groupMenu(g.id, e.clientX, e.clientY); };
    if (S.group && S.group.gid === g.id) {   // estou numa sala deste grupo (vermelho = transmitindo)
      const dot = document.createElement('span');
      dot.className = 'here-dot' + (S.localStream ? ' live' : '');
      dot.innerHTML = svg(ICON.screen, 15);
      b.appendChild(dot);
    }
    item.appendChild(b);
    const pings = pingCount(g.id);
    if (pings) {
      const badge = document.createElement('span');
      badge.className = 'badge';
      badge.textContent = pings > 9 ? '9+' : String(pings);
      badge.title = 'Marcaram você neste grupo';
      item.appendChild(badge);
    }
    box.appendChild(item);
  }
  $('homeItem').classList.toggle('active', !G.gid);
}

function renderGroupHead() {
  const g = groupOf(G.gid);
  $('groupName').textContent = g ? g.name : 'Início';
  $('groupHead').disabled = !g;
}

// ----- coluna dos canais (e a lista de membros da direita, que depende das mesmas coisas) -----
function renderChannels() {
  renderChannelList();
  renderMembers();
}
function renderChannelList() {
  const box = $('chanList');
  const keep = box.scrollTop;
  box.textContent = '';
  const g = groupOf(G.gid);
  if (!g) {
    renderDmList(box);   // Início: as conversas privadas
    box.scrollTop = keep;
    return;
  }
  if (G.chError) { box.appendChild(chanNote(G.chError)); return; }
  if (G.channels === null) { box.appendChild(chanNote('Carregando canais…')); return; }
  const owner = g.ownerUid === G.uid;
  const texts = G.channels.filter((c) => c.type === 'text');
  const streams = G.channels.filter((c) => c.type === 'stream');
  box.appendChild(chanSection('Salas de transmissão', owner ? 'Criar sala de transmissão' : '', () => newChannel('stream')));
  for (const ch of streams) {
    const people = roomPeople(ch.id);
    const room = document.createElement('div');
    room.className = 'room-box' + (people.length ? ' busy' : '') + (people.some((p) => p.live) ? ' live' : '');
    room.appendChild(chanEl(ch, owner));
    if (people.length) room.appendChild(peopleList(people));
    box.appendChild(room);
  }
  if (!streams.length) box.appendChild(chanNote('Nenhuma sala ainda.'));
  box.appendChild(chanSection('Conversas', owner ? 'Criar canal de texto' : '', () => newChannel('text')));
  for (const ch of texts) box.appendChild(chanEl(ch, owner));
  if (!texts.length) box.appendChild(chanNote('Nenhum canal ainda.'));
  box.scrollTop = keep;
}
function chanNote(text) {
  const el = document.createElement('div');
  el.className = 'chan-note';
  el.textContent = text;
  return el;
}
function chanSection(title, addTitle = '', onAdd = null) {
  const el = document.createElement('div');
  el.className = 'chan-sec';
  const t = document.createElement('span');
  t.textContent = title;
  el.appendChild(t);
  if (addTitle) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'mini';
    b.title = addTitle;
    b.setAttribute('aria-label', addTitle);
    b.innerHTML = svg(ICON.plus, 16);
    b.onclick = onAdd;
    el.appendChild(b);
  }
  return el;
}
function chanEl(ch, owner) {
  const text = ch.type === 'text';
  const here = !text && !!S.group && S.group.cid === ch.id;
  const active = text ? G.view === 'chat' && G.cid === ch.id : G.view === 'room' && here;
  const el = document.createElement('div');
  el.className = 'chan' + (active ? ' active' : '') + (here ? ' here' : '');
  el.tabIndex = 0;
  el.setAttribute('role', 'button');
  el.innerHTML = `<span class="cico">${svg(text ? ICON.hash : ICON.screen, 18)}</span><span class="cname"></span>`;
  el.querySelector('.cname').textContent = ch.name;
  const pings = text ? pingCount(G.gid, ch.id) : 0;
  if (pings) {
    el.classList.add('pinged');
    const b = document.createElement('span');
    b.className = 'ping-badge';
    b.textContent = pings > 9 ? '@9+' : `@${pings}`;
    b.title = pings === 1 ? 'Alguém marcou você aqui' : `Marcaram você ${pings} vezes aqui`;
    el.appendChild(b);
  }
  el.title = text ? `#${ch.name}` : here ? ch.name : `${ch.name} — clique para entrar`;
  if (owner) {
    const more = document.createElement('button');
    more.type = 'button';
    more.className = 'mini';
    more.title = 'Opções';
    more.setAttribute('aria-label', 'Opções do canal');
    more.innerHTML = svg(ICON.more, 16);
    more.onclick = (e) => {
      e.stopPropagation();
      const r = more.getBoundingClientRect();
      channelMenu(ch, r.left, r.bottom + 4, more);
    };
    el.appendChild(more);
    el.oncontextmenu = (e) => { e.preventDefault(); channelMenu(ch, e.clientX, e.clientY); };
  }
  const go = () => (text ? openChat(ch.id, true) : openStream(ch));
  el.onclick = go;
  el.onkeydown = (e) => {
    if (e.target === el && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); go(); }
  };
  return el;
}

// Quem está na sala: a lista ao vivo (se eu estou nela) ou o último aviso de quem cuida dela.
function roomPeople(cid) {
  if (S.group && S.group.gid === G.gid && S.group.cid === cid && S.entered) {
    return [...S.view.values()].sort((a, b) => (a.order || 0) - (b.order || 0))
      .map((p) => ({ uid: p.uid || '', name: p.name, live: p.sharing }));
  }
  const r = G.rooms[cid];
  if (!r || Date.now() - r.at > ROOM_FRESH) return [];
  return r.people.filter((p) => p && typeof p.name === 'string').slice(0, 30);
}
function peopleList(people) {
  const ul = document.createElement('ul');
  ul.className = 'chan-people';
  for (const p of people) {
    const li = document.createElement('li');
    const av = document.createElement('span');
    av.className = 'av';
    paintAv(av, p.uid, p.name);
    if (p.uid) li.onclick = (e) => { e.stopPropagation(); openUserCard(p.uid, cleanName(p.name), li, 'right'); };
    const nm = document.createElement('span');
    nm.className = 'pname ' + fxClass(p.uid);
    nm.textContent = cleanName(p.name);
    li.append(av, nm);
    if (p.live) {
      li.className = 'live';
      const b = document.createElement('span');
      b.className = 'pill live';
      b.textContent = 'AO VIVO';
      li.appendChild(b);
    }
    ul.appendChild(li);
  }
  return ul;
}

// ----- membros do grupo (direita, igual ao Discord) -----
let membersOn = store('sp-members') !== '0';
// Onde a pessoa está agora: { room, live } ou null.
function memberStatus(uid) {
  if (S.entered && S.group && S.group.gid === G.gid) {
    for (const p of S.view.values()) if (p.uid === uid) return { room: S.group.name, live: !!p.sharing };
  }
  for (const ch of (G.channels || []).filter((c) => c.type === 'stream')) {
    if (S.entered && S.group && S.group.cid === ch.id) continue;
    const r = G.rooms[ch.id];
    if (!r || Date.now() - r.at > ROOM_FRESH) continue;
    const p = r.people.find((x) => x && x.uid === uid);
    if (p) return { room: ch.name, live: !!p.live };
  }
  return null;
}
function renderMembers() {
  const g = groupOf(G.gid);
  const show = !!g && membersOn && G.view !== 'welcome';
  $('members').classList.toggle('hidden', !show);
  for (const b of document.querySelectorAll('.members-toggle')) {
    b.classList.toggle('hidden', !g);
    b.classList.toggle('on', membersOn);
    b.title = membersOn ? 'Esconder os membros do grupo' : 'Mostrar os membros do grupo';
  }
  if (!show) return;
  const box = $('memberList');
  const keep = box.scrollTop;
  box.textContent = '';
  const people = g.memberUids.map((uid) => {
    const room = memberStatus(uid);
    const status = shownStatus(uid, room);
    const online = status !== 'offline' && status !== 'invisible';
    return {
      uid, st: online || uid === PR.uid ? room : null, owner: uid === g.ownerUid, online, status,
      name: cleanName((g.members[uid] && g.members[uid].name) || 'Alguém'),
    };
  });
  const rank = (p) => (p.st ? (p.st.live ? 0 : 1) : 2);   // transmitindo, numa sala, o resto
  const byName = (a, b) => a.name.localeCompare(b.name, 'pt-BR', { sensitivity: 'base' });
  const sections = PR.denied
    ? [['Membros', people.sort((a, b) => rank(a) - rank(b) || byName(a, b))]]
    : [
      ['Online', people.filter((p) => p.online).sort((a, b) => rank(a) - rank(b) || byName(a, b))],
      ['Offline', people.filter((p) => !p.online).sort(byName)],
    ];
  for (const [title, list] of sections) {
    if (!list.length) continue;
    const h = document.createElement('div');
    h.className = 'mem-sec';
    h.textContent = `${title} — ${list.length}`;
    box.appendChild(h);
    for (const p of list) box.appendChild(memberEl(p));
  }
  box.scrollTop = keep;
}
function memberEl(p) {
  const known = !PR.denied;   // sem as regras novas no Firebase não dá pra saber quem está online
  const el = document.createElement('div');
  el.className = 'mem' + (known && !p.online ? ' off' : '');
  const wrap = document.createElement('span');
  wrap.className = 'av-wrap';
  const av = document.createElement('span');
  av.className = 'av';
  paintAv(av, p.uid, p.name);
  wrap.appendChild(av);
  if (known) {
    const dot = document.createElement('span');
    const s = p.status;
    dot.className = dotClass(s);
    dot.title = STATUS[s].label;
    wrap.appendChild(dot);
  }
  const text = document.createElement('div');
  text.className = 'mem-text';
  const line = document.createElement('div');
  line.className = 'mem-line';
  const nm = document.createElement('span');
  nm.className = 'mem-name' + (p.online || !known ? ' ' + fxClass(p.uid) : '');
  nm.textContent = p.name;
  line.appendChild(nm);
  if (p.owner) {
    const c = document.createElement('span');
    c.className = 'crown';
    c.title = 'Dono do grupo';
    c.innerHTML = svg(ICON.crown, 14);
    line.appendChild(c);
  }
  text.appendChild(line);
  if (p.st) {
    const st = document.createElement('div');
    st.className = 'mem-status' + (p.st.live ? ' live' : '');
    st.innerHTML = svg(ICON.screen, 12);
    const t = document.createElement('span');
    t.textContent = p.st.live ? `Transmitindo em ${p.st.room}` : `Em ${p.st.room}`;
    st.appendChild(t);
    text.appendChild(st);
  }
  el.append(wrap, text);
  if (p.uid === G.uid) el.title = 'Você';
  el.onclick = () => openUserCard(p.uid, p.name, el, 'left');
  return el;
}

// ----- sala de transmissão do grupo -----
function openStream(ch) {
  if (S.group && S.group.cid === ch.id) {
    if (S.entered) showView('room');
    return;
  }
  joinStream(G.gid, ch);
}
function renderRoomHead() {
  if (!S.group) return;
  const g = groupOf(S.group.gid);
  $('roomTitle').textContent = S.group.name;
  $('roomSub').textContent = g ? g.name : '';
}
// Painel "conectado" no pé da coluna dos canais (igual ao do Discord).
function renderVoice() {
  const on = !!S.group;
  $('voicePanel').classList.toggle('hidden', !on);
  $('voicePanel').classList.toggle('inroom', G.view === 'room');
  renderRail();
  if (!on) return;
  const g = groupOf(S.group.gid);
  $('voiceWhere').textContent = g ? `${S.group.name} · ${g.name}` : S.group.name;
  $('voiceOpen').disabled = !S.entered;
  $('voiceShare').disabled = !S.entered || !canShare;
  $('voiceShare').textContent = S.localStream ? 'Parar' : 'Transmitir';
  $('voiceShare').classList.toggle('live', !!S.localStream);
  $('roomShare').disabled = !S.entered || !canShare;
  $('roomShareText').textContent = S.localStream ? 'Parar transmissão' : 'Transmitir';
  $('roomShare').classList.toggle('on', !!S.localStream);
}
// Quem cuida da sala avisa no Firebase quem está nela (pra quem olha de fora ver).
let roomPubTimer = null;
function publishRoom(now) {
  clearTimeout(roomPubTimer);
  roomPubTimer = setTimeout(() => {
    const room = S.room;
    if (!room || !S.group) return;
    const people = [...room.roster.values()].sort((a, b) => a.order - b.order)
      .map((p) => ({ uid: p.uid || '', name: p.name, live: !!p.sharing }));
    GAPI().setRoom(S.group.gid, S.group.cid, people).catch((err) => console.warn('[sala] lista', err && err.code));
  }, now ? 0 : 1500);
}
// A pessoa é mesmo do grupo? (a lista que já tenho; se não estiver nela, pergunta ao servidor)
async function memberOk(gid, uid) {
  const g = groupOf(gid);
  if (g && g.memberUids.includes(uid)) return true;
  return GAPI().isMember(gid, uid);
}

// ----- conversa (canal de texto do grupo ou mensagem privada) -----
// M.t = { gid, cid } (canal de texto) ou { did } (mensagem privada).
const chatKey = (t) => (!t ? '' : t.did ? `d:${t.did}` : `g:${t.gid}:${t.cid}`);
const CHAT = () => window.SPAuth.chat;
// Até 8 MB o anexo fica guardado no banco gratuito do Firebase. Maior que isso (até 1 GB), vai direto do PC
// de quem mandou para o de quem baixa (big-transfer.js).
const FILE_MAX = 8 * 1024 * 1024;

function openChat(cid, focus) {
  const ch = (G.channels || []).find((c) => c.id === cid && c.type === 'text');
  if (!ch) return false;
  G.cid = cid;
  saveNav();
  const t = { gid: G.gid, cid };
  if (M.key !== chatKey(t)) watchMessages(t);
  showView('chat');
  renderChatHead();
  if (focus) $('msgInput').focus();
  clearViewedPings();
  renderRail();
  return true;
}
function renderChatHead() {
  const title = $('chatTitle');
  const icon = $('chatIcon');
  if (M.t && M.t.did) {
    const o = dmOther(D.list.get(M.t.did));
    icon.textContent = '';
    const av = document.createElement('span');
    av.className = 'av chat-head-av';
    paintAv(av, o.uid, o.name);
    icon.appendChild(av);
    title.textContent = o.name;
    title.className = fxClass(o.uid);
    $('msgInput').placeholder = `Conversar com @${o.name}`;
    return;
  }
  const ch = (G.channels || []).find((c) => c.id === G.cid);
  if (!ch) return;
  icon.innerHTML = svg(ICON.hash, 20);
  title.textContent = ch.name;
  title.className = '';
  $('msgInput').placeholder = `Conversar em #${ch.name}`;
}

function stopMessages() {
  if (M.unsub) { try { M.unsub(); } catch {} }
  Object.assign(M, { t: null, key: '', live: [], older: [], more: false, loaded: false, loading: false, error: '', unsub: null, atBottom: true });
  $('msgList').textContent = '';
  clearTray();
}
function watchMessages(t) {
  stopMessages();
  M.t = t;
  M.key = chatKey(t);
  const key = M.key;
  renderMessages();
  M.unsub = CHAT().watch(t, (list, more) => {
    if (M.key !== key) return;
    // Mensagens que saíram da janela ao vivo só por serem antigas continuam na tela.
    const oldest = list.length ? list[0].at : Infinity;
    const ids = new Set(list.map((m) => m.id));
    const slid = M.live.filter((m) => !ids.has(m.id) && !m.pending && m.at < oldest);
    if (slid.length) M.older = [...M.older, ...slid];
    M.live = list;
    if (!M.loaded) M.more = more;
    M.loaded = true;
    M.error = '';
    renderMessages();
  }, (err) => {
    if (M.key !== key) return;
    M.error = groupErr(err, 'Não consegui carregar as mensagens');
    M.loaded = true;
    renderMessages();
  });
}
function allMessages() {
  const seen = new Set();
  const out = [];
  for (const m of [...M.older, ...M.live]) {
    if (seen.has(m.id)) continue;
    seen.add(m.id);
    out.push(m);
  }
  return out.sort((a, b) => a.at - b.at);
}

function dayLabel(at) {
  const d = new Date(at).toDateString();
  const today = new Date();
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (d === today.toDateString()) return 'Hoje';
  if (d === yesterday.toDateString()) return 'Ontem';
  return new Date(at).toLocaleDateString('pt-BR', { day: 'numeric', month: 'long', year: 'numeric' });
}
const timeLabel = (at) => new Date(at).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
function sizeLabel(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 / 1024).toFixed(bytes < 100 * 1024 * 1024 ? 1 : 0).replace('.', ',')} MB`;
  return `${String(Number((bytes / 1024 ** 3).toFixed(2))).replace('.', ',')} GB`;   // 1 GB · 1,3 GB · 1,04 GB
}
// O nome cabe em 120 letras sem perder o final (.zip, .mp4…).
function shortName(raw) {
  const name = String(raw || '').trim() || 'arquivo';
  if (name.length <= 120) return name;
  const ext = (/\.[^.\s]{1,10}$/.exec(name) || [''])[0];
  return name.slice(0, 120 - ext.length) + ext;
}

function chatNote(text) {
  const el = document.createElement('div');
  el.className = 'chat-note';
  el.textContent = text;
  return el;
}
function chatIntro() {
  const el = document.createElement('div');
  el.className = 'chat-intro';
  if (M.t && M.t.did) {
    const o = dmOther(D.list.get(M.t.did));
    const av = document.createElement('span');
    av.className = 'av';
    paintAv(av, o.uid, o.name);
    const h = document.createElement('h3');
    const nm = document.createElement('span');
    nm.className = fxClass(o.uid);
    nm.textContent = o.name;
    h.appendChild(nm);
    const p = document.createElement('p');
    p.textContent = `Este é o começo da sua conversa privada com @${o.name}. Só vocês dois veem estas mensagens.`;
    el.append(av, h, p);
    return el;
  }
  const ch = (G.channels || []).find((c) => c.id === (M.t && M.t.cid));
  const name = ch ? ch.name : '';
  el.innerHTML = `<div class="big-ico">${svg(ICON.hash, 34)}</div><h3></h3><p></p>`;
  el.querySelector('h3').textContent = `Bem-vindo a #${name}!`;
  el.querySelector('p').textContent = `Este é o começo do canal #${name}.`;
  return el;
}

// mode 'older': acabou de carregar mensagens antigas em cima — mantém a posição de leitura.
function renderMessages(mode) {
  const box = $('msgList');
  const visible = box.clientHeight > 0;
  const oldHeight = box.scrollHeight;
  const oldTop = box.scrollTop;
  box.textContent = '';
  if (!M.t) return;
  if (!M.loaded) { box.appendChild(chatNote('Carregando mensagens…')); return; }
  if (M.error) { box.appendChild(chatNote(M.error)); return; }
  if (M.more) box.appendChild(chatNote(M.loading ? 'Carregando mensagens antigas…' : 'Role para cima para ver mensagens antigas'));
  else box.appendChild(chatIntro());
  const owner = !M.t.did && isOwner(M.t.gid);
  let prev = null;
  let day = '';
  for (const m of allMessages()) {
    const d = new Date(m.at).toDateString();
    if (d !== day) {
      const sep = document.createElement('div');
      sep.className = 'day-sep';
      sep.textContent = dayLabel(m.at);
      box.appendChild(sep);
      day = d;
      prev = null;
    }
    const first = !prev || prev.uid !== m.uid || m.at - prev.at > MSG_GAP;
    box.appendChild(messageEl(m, first, owner));
    prev = m;
  }
  if (!visible) return;
  if (mode === 'older') box.scrollTop = box.scrollHeight - oldHeight + oldTop;
  else box.scrollTop = M.atBottom ? box.scrollHeight : oldTop;
}

// Nome atual de quem mandou (o do grupo ou o da conversa privada; senão, o que veio na mensagem).
function authorName(m) {
  if (M.t && M.t.did) {
    const d = D.list.get(M.t.did);
    return cleanName((d && d.names[m.uid]) || m.name);
  }
  const g = M.t && groupOf(M.t.gid);
  return cleanName((g && g.members[m.uid] && g.members[m.uid].name) || m.name);
}

function messageEl(m, first, owner) {
  const el = document.createElement('div');
  el.className = 'cm' + (first ? ' first' : '') + (m.pending ? ' pending' : '');
  const name = authorName(m);
  const full = new Date(m.at).toLocaleString('pt-BR', { dateStyle: 'full', timeStyle: 'short' });
  if (first) {
    const av = document.createElement('span');
    av.className = 'av';
    paintAv(av, m.uid, name);
    const head = document.createElement('div');
    head.className = 'mhead';
    const b = document.createElement('b');
    b.className = fxClass(m.uid);
    b.textContent = name;
    const t = document.createElement('time');
    t.textContent = timeLabel(m.at);
    t.title = full;
    head.append(b, t);
    el.append(av, head);
    av.onclick = () => openUserCard(m.uid, name, av, 'right');
    b.onclick = () => openUserCard(m.uid, name, b, 'right');
  } else {
    const t = document.createElement('time');
    t.className = 'mside';
    t.textContent = timeLabel(m.at);
    t.title = full;
    el.appendChild(t);
  }
  if (m.text) {
    const txt = document.createElement('div');
    txt.className = 'mtext';
    richText(txt, m.text, M.t && M.t.gid ? groupNicks(M.t.gid) : []);
    el.appendChild(txt);
  }
  if (m.att) {
    const box = document.createElement('div');
    box.className = 'matt';
    box.appendChild(attEl(m));
    el.appendChild(box);
  }
  const link = m.text && !m.att && previewsOn() ? firstLink(m.text) : '';
  if (link) el.appendChild(previewSlot(link));
  if (Object.keys(m.r || {}).length) el.appendChild(reactsEl(m));
  // Alguém me marcou (@meu nick): a mensagem fica destacada.
  if (M.t && M.t.gid && m.uid !== G.uid && findMentions(m.text, groupNicks(M.t.gid)).some((x) => x.uid === G.uid)) {
    el.classList.add('mention-me');
  }
  if (!m.pending) {
    const tools = document.createElement('div');
    tools.className = 'mtools';
    const react = document.createElement('button');
    react.type = 'button';
    react.className = 'mtool';
    react.title = 'Reagir';
    react.setAttribute('aria-label', 'Reagir');
    react.innerHTML = svg(ICON.smile, 16);
    react.onclick = (e) => { e.stopPropagation(); openReactPick(m, react); };
    tools.appendChild(react);
    if (m.uid === G.uid || owner) {
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'mtool';
      del.title = 'Apagar mensagem (Shift + clique apaga sem perguntar)';
      del.setAttribute('aria-label', 'Apagar mensagem');
      del.innerHTML = svg(ICON.trash, 15);
      del.onclick = (e) => deleteMessage(m, e.shiftKey);
      tools.appendChild(del);
    }
    el.appendChild(tools);
  }
  return el;
}

// Links viram clicáveis (abrem no navegador) e @nick de quem é do grupo fica destacado.
const URL_RE = /\b(?:https?:\/\/|www\.)[^\s<>"]+/gi;
// Pontuação no fim não faz parte do link ("veja www.site.com." → sem o ponto), nem um ")" que fecha a frase.
function trimUrl(url) {
  const count = (ch) => url.split(ch).length - 1;
  for (let prev = ''; prev !== url;) {
    prev = url;
    url = url.replace(/[.,!?;:'"]+$/, '');
    if (url.endsWith(')') && count(')') > count('(')) url = url.slice(0, -1);
  }
  return url;
}
const fullUrl = (url) => (/^https?:\/\//i.test(url) ? url : `https://${url}`);
function firstLink(text) {
  const found = URL_RE.exec(text);
  URL_RE.lastIndex = 0;
  return found ? fullUrl(trimUrl(found[0])) : '';
}
// Texto comum, com as menções viradas em destaque.
function plainText(el, text, nicks) {
  let last = 0;
  for (const mt of findMentions(text, nicks)) {
    if (mt.at > last) el.append(text.slice(last, mt.at));
    const span = document.createElement('span');
    span.className = 'mention' + (mt.uid === G.uid ? ' me' : '');
    span.textContent = text.slice(mt.at, mt.at + mt.len);
    span.onclick = () => openUserCard(mt.uid, mt.name, span, 'right');
    el.appendChild(span);
    last = mt.at + mt.len;
  }
  if (last < text.length) el.append(text.slice(last));
}
function richText(el, text, nicks = []) {
  let last = 0;
  for (const found of text.matchAll(URL_RE)) {
    const url = trimUrl(found[0]);
    if (found.index > last) plainText(el, text.slice(last, found.index), nicks);
    const href = fullUrl(url);
    const a = document.createElement('a');
    a.className = 'mlink';
    a.href = href;
    a.title = href;
    a.textContent = url;
    a.onclick = (e) => { e.preventDefault(); openLink(href); };
    el.appendChild(a);
    last = found.index + url.length;
  }
  if (last < text.length) plainText(el, text.slice(last), nicks);
}
function openLink(url) {
  if (IS_APP && window.tav.openLink) window.tav.openLink(url);
  else window.open(url, '_blank', 'noopener');
}

// ----- anexos -----
function attEl(m) {
  const a = m.att;
  if (a.kind === 'image') {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'mimg';
    b.title = `${a.name} · clique para abrir`;
    const img = document.createElement('img');
    img.alt = a.name;
    img.draggable = false;
    const scale = Math.min(1, 380 / (a.w || 380), 300 / (a.h || 300));
    img.width = Math.max(40, Math.round((a.w || 380) * scale));
    img.height = Math.max(40, Math.round((a.h || 300) * scale));
    img.src = a.thumb;
    b.appendChild(img);
    b.onclick = () => openViewer(m);
    return b;
  }
  if (a.kind === 'direct') return bigEl(m);
  const box = document.createElement('div');
  box.className = 'mfile';
  box.innerHTML = `${svg(ICON.file, 28)}<div class="mf-text"><b></b><small></small></div>`;
  box.querySelector('b').textContent = a.name;
  box.querySelector('b').title = a.name;
  box.querySelector('small').textContent = sizeLabel(a.size);
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'btn sm';
  btn.innerHTML = `${svg(ICON.download, 15)}<span>Baixar</span>`;
  btn.onclick = () => saveAttachment(M.t, a, btn);
  box.appendChild(btn);
  return box;
}

// Os pedaços (base64) viram bytes.
function partsToBytes(parts) {
  const arrays = parts.map((p) => Uint8Array.from(atob(p), (c) => c.charCodeAt(0)));
  const out = new Uint8Array(arrays.reduce((n, a) => n + a.length, 0));
  let at = 0;
  for (const a of arrays) { out.set(a, at); at += a.length; }
  return out;
}
async function saveBytes(name, bytes) {
  if (IS_APP && window.tav.saveFile) {
    const where = await window.tav.saveFile(name, bytes);
    if (where) toast(`Salvo em ${where} — clique para mostrar na pasta.`, '', 6000, () => window.tav.showFile(where));
    return;
  }
  const a = document.createElement('a');   // navegador: download normal
  a.href = URL.createObjectURL(new Blob([bytes]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
}
async function saveAttachment(t, a, btn) {
  const label = btn && btn.innerHTML;
  if (btn) btn.disabled = true;
  try {
    const parts = await CHAT().download(t, a, (p) => { if (btn) btn.textContent = `${Math.round(p * 100)}%`; });
    await saveBytes(a.name, partsToBytes(parts));
  } catch (err) {
    toast(groupErr(err, 'Não consegui baixar o arquivo'), 'err');
  } finally {
    if (btn) { btn.disabled = false; btn.innerHTML = label; }
  }
}

// Imagem aberta grande (a miniatura aparece na hora; a imagem inteira chega em seguida).
const fullCache = new Map();   // fid -> data URL (as últimas abertas)
let viewing = null;
async function openViewer(m) {
  const a = m.att;
  const t = M.t;
  viewing = { m, t };
  $('viewerImg').src = fullCache.get(a.fid) || a.thumb;
  $('viewerName').textContent = a.name;
  $('viewerNote').textContent = `${a.w}×${a.h} · ${sizeLabel(a.size)}`;
  $('viewer').classList.remove('hidden');
  if (fullCache.has(a.fid)) return;
  try {
    const parts = await CHAT().download(t, a, (p) => {
      if (viewing && viewing.m === m && p < 1) $('viewerNote').textContent = `Carregando ${Math.round(p * 100)}%…`;
    });
    const url = `data:${a.mime || 'image/webp'};base64,${parts.join('')}`;
    fullCache.set(a.fid, url);
    while (fullCache.size > 12) fullCache.delete(fullCache.keys().next().value);
    if (viewing && viewing.m === m) {
      $('viewerImg').src = url;
      $('viewerNote').textContent = `${a.w}×${a.h} · ${sizeLabel(a.size)}`;
    }
  } catch (err) {
    if (viewing && viewing.m === m) $('viewerNote').textContent = 'Não consegui carregar a imagem inteira.';
  }
}
function closeViewer() {
  viewing = null;
  $('viewer').classList.add('hidden');
  $('viewerImg').removeAttribute('src');
}

// Anexos esperando para ir junto com a próxima mensagem.
let tray = [];   // { file, kind: 'image' | 'file' | 'big', preview, state: 'ready' | 'sending' | 'error', progress }
let sendingChat = false;
function clearTray() {
  tray = [];
  renderTray();
}
async function addFiles(list) {
  if (!M.t) return;
  for (const file of [...list]) {
    if (tray.length >= 10) { toast('Dá para mandar até 10 anexos de uma vez.', 'warn'); break; }
    // A imagem vai reduzida para o chat; uma enorme (mais de 40 MB) vai como arquivo, do jeito que está.
    const image = /^image\/(png|jpeg|webp|gif|bmp)$/.test(file.type) && file.size <= 40 * 1024 * 1024;
    if (!file.size) { toast(`“${file.name}” está vazio ou é uma pasta. Para mandar uma pasta, compacte em .zip.`, 'warn', 6000); continue; }
    if (file.size > (bigOn() ? BIG_MAX : 40 * 1024 * 1024) || (!image && !bigOn() && file.size > FILE_MAX)) {
      toast(`“${file.name}” tem ${sizeLabel(file.size)} — o máximo é ${bigOn() ? '1 GB' : '8 MB'}.`, 'err', 6000);
      continue;
    }
    const item = { file, kind: image ? 'image' : file.size > FILE_MAX ? 'big' : 'file', preview: '', state: 'ready', progress: 0 };
    tray.push(item);
    if (image) {
      makeThumb(file, 160, 0.7).then((url) => { item.preview = url; renderTray(); }).catch(() => {});
    }
  }
  renderTray();
  $('msgInput').focus();
}
function renderTray() {
  const box = $('attTray');
  box.textContent = '';
  box.classList.toggle('hidden', !tray.length);
  for (const item of tray) {
    const chip = document.createElement('div');
    chip.className = 'att-chip' + (item.state === 'error' ? ' error' : '');
    const th = document.createElement('div');
    th.className = 'att-thumb';
    if (item.preview) {
      const img = document.createElement('img');
      img.src = item.preview;
      img.alt = '';
      th.appendChild(img);
    } else {
      th.innerHTML = svg(ICON.file, 30);
    }
    const nm = document.createElement('div');
    nm.className = 'att-name';
    nm.textContent = item.file.name || 'imagem';
    nm.title = nm.textContent;
    const sz = document.createElement('div');
    sz.className = 'att-size';
    if (item.kind === 'big') sz.title = 'Vai direto do seu PC para o de quem baixar';
    sz.textContent = item.state === 'sending' ? `${item.kind === 'big' ? 'Preparando' : 'Enviando'} ${Math.round(item.progress * 100)}%…`
      : item.state === 'error' ? 'Não foi — tente de novo' : sizeLabel(item.file.size);
    chip.append(th, nm, sz);
    if (item.state === 'sending') {
      const bar = document.createElement('div');
      bar.className = 'att-bar';
      bar.innerHTML = '<i></i>';
      bar.firstChild.style.width = `${Math.round(item.progress * 100)}%`;
      chip.appendChild(bar);
    } else {
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'att-del';
      del.title = 'Tirar';
      del.innerHTML = svg(ICON.close, 13);
      del.onclick = () => { tray = tray.filter((x) => x !== item); renderTray(); };
      chip.appendChild(del);
    }
    box.appendChild(chip);
  }
}
function pickFiles() {
  const input = document.createElement('input');
  input.type = 'file';
  input.multiple = true;
  input.addEventListener('change', () => { if (input.files && input.files.length) addFiles(input.files); });
  input.click();
}

// Desenha a imagem reduzida (lado maior = max) e devolve como data URL.
async function makeThumb(file, max, quality) {
  const bmp = await createImageBitmap(file);
  try {
    return drawSmall(bmp, max, 'image/webp', quality).toDataURL('image/webp', quality);
  } finally {
    bmp.close();
  }
}
function drawSmall(bmp, max) {
  const scale = Math.min(1, max / Math.max(bmp.width, bmp.height));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(bmp.width * scale));
  canvas.height = Math.max(1, Math.round(bmp.height * scale));
  const ctx = canvas.getContext('2d');
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(bmp, 0, 0, canvas.width, canvas.height);
  return canvas;
}
const canvasBlob = (canvas, type, q) => new Promise((resolve) => canvas.toBlob(resolve, type, q));
function readDataUrl(blob) {
  return new Promise((resolve, reject) => {
    const fr = new FileReader();
    fr.onload = () => resolve(String(fr.result));
    fr.onerror = () => reject(fr.error);
    fr.readAsDataURL(blob);
  });
}
// Arquivo → pedaços em base64 (cada um com o tamanho que o Firebase aceita).
async function fileParts(blob) {
  const size = CHAT().chunkBytes;
  const parts = [];
  for (let at = 0; at < blob.size; at += size) {
    parts.push((await readDataUrl(blob.slice(at, at + size))).split(',')[1] || '');
  }
  return parts;
}

// Prepara e manda um anexo (a legenda vai junto na mesma mensagem).
async function sendAttachment(t, item, caption) {
  const file = item.file;
  const onProgress = (p) => { item.progress = p; renderTray(); };
  let att;
  if (item.kind === 'image') {
    const bmp = await createImageBitmap(file);
    const w = bmp.width;
    const h = bmp.height;
    let thumb;
    let full;
    let mime;
    try {
      // Miniatura que aparece no chat (GIF pequeno continua animado).
      thumb = file.type === 'image/gif' && file.size <= 56000 ? await readDataUrl(file) : '';
      for (const [max, q] of [[480, 0.75], [400, 0.6], [320, 0.5]]) {
        if (thumb) break;
        const url = drawSmall(bmp, max).toDataURL('image/webp', q);
        if (url.length <= 78000) thumb = url;
      }
      // Imagem inteira: GIF até 4 MB fica como está (anima); o resto vira WEBP de até 2048 px.
      if (file.type === 'image/gif' && file.size <= 4 * 1024 * 1024) {
        full = file;
        mime = 'image/gif';
      } else {
        full = await canvasBlob(drawSmall(bmp, 2048), 'image/webp', 0.9);
        mime = 'image/webp';
      }
    } finally {
      bmp.close();
    }
    if (!thumb || !full) throw Object.assign(new Error('imagem'), { userMsg: `Não consegui preparar a imagem “${file.name}”.` });
    if (full.size > FILE_MAX) throw Object.assign(new Error('grande'), { userMsg: `A imagem “${file.name}” ficou grande demais.` });
    const base = (file.name || 'imagem').replace(/\.[^.]+$/, '') || 'imagem';
    const name = (mime === 'image/gif' ? `${base}.gif` : `${base}.webp`).slice(0, 120);
    const up = await CHAT().upload(t, await fileParts(full), onProgress);
    att = { kind: 'image', name, size: full.size, mime, w, h, thumb, ...up };
  } else if (item.kind === 'big') {
    att = await bigPrepare(t, item, onProgress);
    try {
      await CHAT().send(t, caption, att);
    } catch (err) {
      bigUnshare(att.fid);
      throw err;
    }
    return;
  } else {
    const up = await CHAT().upload(t, await fileParts(file), onProgress);
    att = {
      kind: 'file', name: shortName(file.name), size: file.size,
      mime: (file.type || '').slice(0, 100), ...up,
    };
  }
  await CHAT().send(t, caption, att);
}

async function loadOlder() {
  if (!M.more || M.loading || !M.loaded || M.error) return;
  const all = allMessages().filter((m) => !m.pending);
  if (!all.length) return;
  const { key, t } = M;
  M.loading = true;
  renderMessages('older');
  try {
    const r = await CHAT().older(t, all[0]);
    if (M.key !== key) return;
    M.older = [...r.list, ...M.older];
    M.more = r.more;
  } catch (err) {
    console.warn('[mensagens] antigas', err && err.code);
    if (M.key === key) M.more = false;
  } finally {
    if (M.key === key) {
      M.loading = false;
      renderMessages('older');
    }
  }
}

function sizeComposer() {
  const ta = $('msgInput');
  ta.style.height = 'auto';
  ta.style.height = Math.min(ta.scrollHeight, 220) + 'px';
}
async function sendChat() {
  const ta = $('msgInput');
  const text = ta.value;
  const t = M.t;
  if (!t || sendingChat || (!text.trim() && !tray.length)) return;
  ta.value = '';
  sizeComposer();
  closeMentionPop();
  M.atBottom = true;
  if (!tray.length) {
    CHAT().send(t, text).then(() => notifyMentions(t, text), (err) => {
      toast(groupErr(err, 'Não consegui mandar a mensagem'), 'err');
      if (!ta.value && M.t === t) { ta.value = text; sizeComposer(); }
    });
    return;
  }
  // Com anexos: um por mensagem; a legenda vai com o primeiro.
  sendingChat = true;
  let caption = text;
  for (const item of tray.slice()) {
    if (M.t !== t) break;
    item.state = 'sending';
    item.progress = 0;
    renderTray();
    try {
      await sendAttachment(t, item, caption);
      notifyMentions(t, caption);
      caption = '';
      tray = tray.filter((x) => x !== item);
    } catch (err) {
      console.warn('[anexo]', err);
      item.state = 'error';
      toast(err.userMsg || groupErr(err, `Não consegui mandar “${item.file.name}”`), 'err', 6000);
    }
    renderTray();
  }
  sendingChat = false;
  if (caption && M.t === t && !ta.value) { ta.value = caption; sizeComposer(); }
}
async function deleteMessage(m, now) {
  const t = M.t;
  if (!now) {
    const ok = await ask({
      title: 'Apagar mensagem?',
      text: t && t.did ? 'Ela some para vocês dois.' : 'Ela some para todo mundo do grupo.',
      ok: 'Apagar',
      danger: true,
    });
    if (!ok) return;
  }
  try {
    await CHAT().remove(t, m);
    if (m.att && m.att.kind === 'direct') bigUnshare(m.att.fid);
    if (M.t === t) {
      M.older = M.older.filter((x) => x.id !== m.id);
      renderMessages();
    }
  } catch (err) {
    toast(groupErr(err, 'Não consegui apagar a mensagem'), 'err');
  }
}

// ----- menções (@nick) -----
// Nicks de quem é do grupo, os mais longos primeiro ("@Ana Clara" ganha de "@Ana").
const nickCache = { members: null, list: [] };
function groupNicks(gid) {
  const g = groupOf(gid);
  if (!g) return [];
  if (nickCache.members !== g.members) {
    nickCache.members = g.members;
    nickCache.list = Object.entries(g.members)
      .map(([uid, mb]) => ({ uid, name: cleanName(mb && mb.name), low: cleanName(mb && mb.name).toLowerCase() }))
      .sort((a, b) => b.name.length - a.name.length);
  }
  return nickCache.list;
}
const WORD_CH = /[A-Za-zÀ-ÖØ-öø-ÿ0-9_]/;
// Acha "@nick" de membros no texto: [{ at, len, uid, name }].
function findMentions(text, nicks) {
  const out = [];
  if (!text || !nicks.length || !text.includes('@')) return out;
  const low = text.toLowerCase();
  for (let i = low.indexOf('@'); i !== -1; i = low.indexOf('@', i + 1)) {
    if (i > 0 && WORD_CH.test(text[i - 1])) continue;   // e-mail (fulano@site.com)
    const hit = nicks.find((n) => low.startsWith(n.low, i + 1) && !WORD_CH.test(text[i + 1 + n.name.length] || ''));
    if (!hit) continue;
    out.push({ at: i, len: hit.name.length + 1, uid: hit.uid, name: hit.name });
    i += hit.name.length;
  }
  return out;
}
// Mandei uma mensagem num canal: avisa quem eu marquei.
function notifyMentions(t, text) {
  if (!t || !t.gid || !text) return;
  const uids = findMentions(text, groupNicks(t.gid)).map((x) => x.uid).filter((u) => u !== G.uid);
  if (!uids.length) return;
  const ch = (G.channels || []).find((c) => c.id === t.cid);
  window.SPAuth.pings.send(t.gid, t.cid, ch ? ch.name : 'canal', text, uids)
    .catch((err) => console.warn('[menções]', err && err.code));
}

// Minhas menções (de todos os grupos), ao vivo: aviso + "@" no canal e no grupo até eu abrir o canal.
const P = { list: [], unsub: null, ready: false, clearing: new Set() };
function startPings() {
  stopPings();
  P.unsub = window.SPAuth.pings.watch(onPings, (err) => console.warn('[menções]', err && err.code));
}
function stopPings() {
  if (P.unsub) { try { P.unsub(); } catch {} }
  Object.assign(P, { list: [], unsub: null, ready: false, clearing: new Set() });
}
const viewingChannel = (gid, cid) => G.view === 'chat' && !!M.t && M.t.gid === gid && M.t.cid === cid;
function onPings(list) {
  const first = !P.ready;
  const old = new Set(P.list.map((p) => p.id));
  P.list = list;
  P.ready = true;
  const gone = list.filter((p) => G.ready && !G.list.has(p.gid));   // de grupo que eu saí
  if (gone.length) clearPingIds(gone.map((p) => p.id));
  for (const p of list) {
    if (first || old.has(p.id) || !G.list.has(p.gid)) continue;
    if (viewingChannel(p.gid, p.cid) && document.hasFocus()) continue;   // já estou vendo: some sozinho
    if (dnd()) continue;   // não perturbar: só o "@" na lista
    sfx('message');
    toast(`@ ${cleanName(p.name)} marcou você em #${p.ch}: ${p.text}`, 'msg', 7000, () => goToPing(p));
  }
  clearViewedPings();
  renderRail();
  if (G.gid) renderChannelList();
}
function clearPingIds(ids) {
  const todo = ids.filter((id) => !P.clearing.has(id));
  if (!todo.length) return;
  todo.forEach((id) => P.clearing.add(id));
  window.SPAuth.pings.clear(todo).catch(() => todo.forEach((id) => P.clearing.delete(id)));
}
// Estou com o canal aberto (e olhando a janela): as menções dele já foram vistas.
function clearViewedPings() {
  if (!M.t || !M.t.gid || G.view !== 'chat' || !document.hasFocus()) return;
  clearPingIds(P.list.filter((p) => p.gid === M.t.gid && p.cid === M.t.cid).map((p) => p.id));
}
const pingCount = (gid, cid) => P.list.filter((p) => p.gid === gid && (!cid || p.cid === cid) && !P.clearing.has(p.id)).length;
function goToPing(p) {
  if (!G.list.has(p.gid)) return;
  if (G.gid !== p.gid) openGroup(p.gid);
  if (!openChat(p.cid, true)) G.wantCid = p.cid;   // canais ainda chegando
}

// ----- reações nas mensagens -----
function reactsEl(m) {
  const box = document.createElement('div');
  box.className = 'mreacts';
  const by = new Map();   // emoji -> [uid]
  for (const [uid, list] of Object.entries(m.r || {})) {
    for (const e of list) by.set(e, [...(by.get(e) || []), uid]);
  }
  for (const e of CHAT().reactions || []) {
    const uids = by.get(e);
    if (!uids || !uids.length) continue;
    const mine = uids.includes(G.uid);
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'mreact' + (mine ? ' mine' : '');
    b.innerHTML = '<span class="re"></span><span class="rn"></span>';
    b.querySelector('.re').textContent = e;
    b.querySelector('.rn').textContent = String(uids.length);
    const names = uids.map((u) => (u === G.uid ? 'Você' : reactorName(u)));
    b.title = `${names.join(', ')} ${uids.length === 1 && !mine ? 'reagiu' : 'reagiram'} com ${e}`;
    b.onclick = () => toggleReact(m, e);
    box.appendChild(b);
  }
  const add = document.createElement('button');
  add.type = 'button';
  add.className = 'mreact add';
  add.title = 'Reagir';
  add.setAttribute('aria-label', 'Reagir');
  add.innerHTML = svg(ICON.smile, 15);
  add.onclick = (e) => { e.stopPropagation(); openReactPick(m, add); };
  box.appendChild(add);
  return box;
}
function reactorName(uid) {
  if (M.t && M.t.did) return cleanName((D.list.get(M.t.did) || { names: {} }).names[uid] || 'Alguém');
  const g = M.t && groupOf(M.t.gid);
  return cleanName((g && g.members[uid] && g.members[uid].name) || 'Alguém');
}
function toggleReact(m, emoji) {
  const t = M.t;
  if (!t) return;
  const mine = ((m.r || {})[G.uid] || []).includes(emoji);
  CHAT().react(t, m.id, emoji, !mine).catch((err) => toast(groupErr(err, 'Não consegui reagir'), 'err'));
}
// Escolher a reação (fica em cima do botão que abriu).
function openReactPick(m, anchor) {
  const pick = $('reactPick');
  pick.textContent = '';
  for (const e of CHAT().reactions || []) {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = e;
    b.classList.toggle('mine', ((m.r || {})[G.uid] || []).includes(e));
    b.onclick = () => { closeReactPick(); toggleReact(m, e); };
    pick.appendChild(b);
  }
  pick.classList.remove('hidden');
  const r = anchor.getBoundingClientRect();
  const w = pick.offsetWidth;
  const h = pick.offsetHeight;
  pick.style.left = Math.max(8, Math.min(window.innerWidth - w - 8, r.right - w)) + 'px';
  pick.style.top = (r.top - h - 6 >= 8 ? r.top - h - 6 : r.bottom + 6) + 'px';
}
function closeReactPick() { $('reactPick').classList.add('hidden'); }

// ----- prévia de links -----
const previewsOn = () => IS_APP && !!window.tav.linkPreview && store('tav-link-preview') !== '0';
const PREV = new Map();   // url -> prévia | false (sem prévia) | null (buscando)
function previewSlot(url) {
  const box = document.createElement('div');
  box.className = 'mprev';
  box.dataset.url = url;
  if (!PREV.has(url)) {
    PREV.set(url, null);
    while (PREV.size > 300) PREV.delete(PREV.keys().next().value);
    window.tav.linkPreview(url).catch(() => null).then((p) => {
      PREV.set(url, p || false);
      if (!p) return;
      const list = $('msgList');
      const stick = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
      for (const slot of list.querySelectorAll('.mprev')) {
        if (slot.dataset.url === url && !slot.firstChild) fillPreview(slot, p);
      }
      if (stick) list.scrollTop = list.scrollHeight;
    });
  } else if (PREV.get(url)) {
    fillPreview(box, PREV.get(url));
  }
  return box;
}
function fillPreview(box, p) {
  const card = document.createElement('div');
  card.className = 'lp' + (p.image && p.big ? ' big' : '');
  const text = document.createElement('div');
  text.className = 'lp-text';
  if (p.site) {
    const s = document.createElement('small');
    s.textContent = p.site;
    text.appendChild(s);
  }
  if (p.title) {
    const a = document.createElement('a');
    a.href = p.url;
    a.title = p.url;
    a.textContent = p.title;
    a.onclick = (e) => { e.preventDefault(); openLink(p.url); };
    text.appendChild(a);
  }
  if (p.desc) {
    const d = document.createElement('p');
    d.textContent = p.desc;
    text.appendChild(d);
  }
  card.appendChild(text);
  if (p.image && p.image.src) {
    const img = document.createElement('img');
    img.src = p.image.src;
    img.alt = '';
    img.draggable = false;
    if (p.image.w && p.image.h) {
      const scale = Math.min(1, (p.big ? 400 : 80) / p.image.w, (p.big ? 300 : 80) / p.image.h);
      img.width = Math.round(p.image.w * scale);
      img.height = Math.round(p.image.h * scale);
    }
    img.onclick = () => openLink(p.url);
    card.appendChild(img);
  }
  box.appendChild(card);
}

// ----- @ no campo de mensagem: lista de membros para escolher -----
const MP = { list: [], sel: 0, start: -1 };
function mentionQuery() {
  const ta = $('msgInput');
  if (!M.t || !M.t.gid || ta.selectionStart !== ta.selectionEnd) return null;
  const before = ta.value.slice(0, ta.selectionStart);
  const mt = /(^|[^A-Za-zÀ-ÖØ-öø-ÿ0-9_])@([^@\n]{0,20})$/.exec(before);
  return mt ? { start: before.length - mt[2].length - 1, q: mt[2].toLowerCase() } : null;
}
function updateMentionPop() {
  const pop = $('mentionPop');
  const mq = mentionQuery();
  const list = mq ? groupNicks(M.t.gid).filter((n) => n.uid !== G.uid && n.low.startsWith(mq.q))
    .sort((a, b) => a.name.localeCompare(b.name)).slice(0, 8) : [];
  if (!list.length) { closeMentionPop(); return; }
  const keep = MP.list[MP.sel] && list.findIndex((n) => n.uid === MP.list[MP.sel].uid);
  Object.assign(MP, { list, sel: keep > 0 ? keep : 0, start: mq.start });
  pop.textContent = '';
  const head = document.createElement('div');
  head.className = 'mp-head';
  head.textContent = 'Membros';
  pop.appendChild(head);
  list.forEach((n, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'mp-item' + (i === MP.sel ? ' sel' : '');
    const av = document.createElement('span');
    av.className = 'av';
    paintAv(av, n.uid, n.name);
    const nm = document.createElement('span');
    nm.textContent = n.name;
    b.append(av, nm);
    b.onmousedown = (e) => { e.preventDefault(); pickMention(i); };
    pop.appendChild(b);
  });
  pop.classList.remove('hidden');
}
function closeMentionPop() {
  $('mentionPop').classList.add('hidden');
  MP.list = [];
}
function pickMention(i) {
  const n = MP.list[i];
  const ta = $('msgInput');
  if (!n || MP.start < 0) return;
  const after = ta.value.slice(ta.selectionStart);
  const insert = `@${n.name} `;
  ta.value = ta.value.slice(0, MP.start) + insert + after.replace(/^ /, '');
  const pos = MP.start + insert.length;
  ta.setSelectionRange(pos, pos);
  closeMentionPop();
  sizeComposer();
  ta.focus();
}
// Setas, Enter/Tab e Esc com a lista aberta. Devolve true se usou a tecla.
function mentionKey(e) {
  if (!MP.list.length || $('mentionPop').classList.contains('hidden')) return false;
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    MP.sel = (MP.sel + (e.key === 'ArrowDown' ? 1 : -1) + MP.list.length) % MP.list.length;
    $('mentionPop').querySelectorAll('.mp-item').forEach((b, i) => b.classList.toggle('sel', i === MP.sel));
  } else if (e.key === 'Enter' || e.key === 'Tab') {
    pickMention(MP.sel);
  } else if (e.key === 'Escape') {
    closeMentionPop();
  } else {
    return false;
  }
  e.preventDefault();
  return true;
}

// ----- mensagens privadas -----
const D ={ list: new Map(), unsub: null, ready: false, marking: new Set() };
const DMS = () => window.SPAuth.dms;
// A outra pessoa da conversa: { uid, name }.
function dmOther(d) {
  const uid = d ? d.uids.find((u) => u !== G.uid) || '' : '';
  return { uid, name: cleanName((d && d.names[uid]) || 'Alguém') };
}
const dmUnread = (d) => !!(d.last && d.last.uid !== G.uid && d.last.at > (d.read[G.uid] || 0));

function startDms() {
  stopDms();
  D.unsub = DMS().watch(onDms, (err) => console.warn('[privadas]', err && err.code));
}
function stopDms() {
  if (D.unsub) { try { D.unsub(); } catch {} }
  Object.assign(D, { list: new Map(), unsub: null, ready: false, marking: new Set() });
  renderUnread();
}
function onDms(list) {
  const first = !D.ready;
  const prev = D.list;
  D.list = new Map(list.map((d) => [d.id, d]));
  D.ready = true;
  // Mensagem nova de alguém: som + aviso (se não estou olhando essa conversa agora).
  for (const d of list) {
    if (first || !dmUnread(d)) continue;
    const old = prev.get(d.id);
    if (old && old.last && old.last.at >= d.last.at) continue;
    if (M.t && M.t.did === d.id && G.view === 'chat' && document.hasFocus()) continue;
    if (dnd()) continue;   // não perturbar: só a bolinha de não lida
    sfx('message');
    toast(`💬 ${dmOther(d).name}: ${d.last.text}`, 'msg', 6000, () => openDm(d.id, true));
  }
  if (G.wantDm && D.list.has(G.wantDm)) {
    const did = G.wantDm;
    G.wantDm = '';
    openDm(did, true);
  }
  if (M.t && M.t.did && G.view === 'chat' && document.hasFocus()) markDmRead(M.t.did);
  renderUnread();
  if (!G.gid) renderChannelList();
  if (M.t && M.t.did) renderChatHead();
}
function markDmRead(did) {
  const d = D.list.get(did);
  if (!d || !dmUnread(d) || D.marking.has(did)) return;
  D.marking.add(did);
  DMS().markRead(did).catch(() => {}).finally(() => D.marking.delete(did));
}
// Bolinha vermelha no ícone do Início com quantas conversas têm mensagem nova.
function renderUnread() {
  const n = [...D.list.values()].filter(dmUnread).length;
  $('homeBadge').textContent = n > 9 ? '9+' : String(n);
  $('homeBadge').classList.toggle('hidden', !n);
  document.title = n ? `(${n}) ScreenPLAY` : 'ScreenPLAY';
}
function openDm(did, focus) {
  if (!D.list.has(did)) return false;
  if (G.gid) closeGroup();
  G.dm = did;
  saveNav();
  const t = { did };
  if (M.key !== chatKey(t)) watchMessages(t);
  renderRail();
  renderGroupHead();
  showView('chat');
  renderChatHead();
  if (focus) $('msgInput').focus();
  markDmRead(did);
  return true;
}
// Lista de conversas privadas (coluna da esquerda, no Início).
function renderDmList(box) {
  box.appendChild(chanSection('Mensagens privadas', '', null));
  const list = [...D.list.values()]
    .filter((d) => d.last || d.id === G.dm)
    .sort((a, b) => (b.at || 0) - (a.at || 0));
  if (!list.length) {
    box.appendChild(chanNote('Para mandar uma mensagem privada, clique em alguém na lista de membros de um grupo.'));
    return;
  }
  for (const d of list) {
    const o = dmOther(d);
    const el = document.createElement('div');
    const active = G.view === 'chat' && M.t && M.t.did === d.id;
    el.className = 'chan dm' + (active ? ' active' : '') + (dmUnread(d) ? ' unread' : '');
    el.tabIndex = 0;
    el.setAttribute('role', 'button');
    const wrap = document.createElement('span');
    wrap.className = 'av-wrap';
    const av = document.createElement('span');
    av.className = 'av';
    paintAv(av, o.uid, o.name);
    const dot = document.createElement('span');
    const s = statusOf(o.uid);
    dot.className = dotClass(s);
    dot.title = STATUS[s].label;
    wrap.append(av, dot);
    const text = document.createElement('span');
    text.className = 'dm-text';
    const nm = document.createElement('span');
    nm.className = 'dm-name ' + fxClass(o.uid);
    nm.textContent = o.name;
    const last = document.createElement('span');
    last.className = 'dm-last';
    last.textContent = d.last ? (d.last.uid === G.uid ? `Você: ${d.last.text}` : d.last.text) : '';
    text.append(nm, last);
    el.append(wrap, text);
    if (dmUnread(d)) {
      const u = document.createElement('span');
      u.className = 'unread-dot';
      el.appendChild(u);
    }
    el.onclick = () => openDm(d.id, true);
    el.onkeydown = (e) => { if (e.key === 'Enter') openDm(d.id, true); };
    box.appendChild(el);
  }
}

// ----- cartão de perfil (clicar em alguém da lista de membros ou do chat) -----
function openUserCard(uid, name, anchor, side) {
  if (!uid) return;
  const card = $('ucard');
  const me = uid === G.uid;
  const g = groupOf(G.gid);
  paintAv($('ucAv'), uid, name);
  $('ucName').textContent = name;
  $('ucName').className = fxClass(uid);
  $('ucCrown').classList.toggle('hidden', !(g && g.ownerUid === uid));
  const st = g ? memberStatus(uid) : null;
  const s = shownStatus(uid, st);
  $('ucDot').className = dotClass(s);
  $('ucDot').title = STATUS[s].label;
  $('ucStatus').textContent = st && s !== 'offline' ? (st.live ? `Transmitindo em ${st.room}` : `Em ${st.room}`)
    : s === 'online' ? 'Online' : STATUS[s].label;
  $('ucForm').classList.toggle('hidden', me);
  $('ucEdit').classList.toggle('hidden', !me);
  $('ucMsg').value = '';
  $('ucMsg').disabled = false;
  $('ucMsg').placeholder = `Mensagem para @${name}`;
  card.dataset.uid = uid;
  card.dataset.name = name;
  card.classList.remove('hidden');
  const r = anchor.getBoundingClientRect();
  const w = card.offsetWidth;
  const h = card.offsetHeight;
  let x = side === 'left' ? r.left - w - 12 : r.right + 12;
  if (x + w > innerWidth - 8) x = r.left - w - 12;
  if (x < 8) x = Math.min(innerWidth - w - 8, r.right + 12);
  card.style.left = `${Math.max(8, x)}px`;
  card.style.top = `${Math.max(8, Math.min(r.top - 20, innerHeight - h - 8))}px`;
  if (!me) setTimeout(() => $('ucMsg').focus(), 0);
}
function closeUserCard() {
  $('ucard').classList.add('hidden');
}
const cardOpen = () => !$('ucard').classList.contains('hidden');
async function sendFromCard(e) {
  e.preventDefault();
  const card = $('ucard');
  const uid = card.dataset.uid;
  const text = $('ucMsg').value.trim();
  if (!uid || !text || $('ucMsg').disabled) return;
  // Grupo em comum: o aberto agora (ou qualquer um que tenha nós dois).
  const via = (groupOf(G.gid) && G.gid)
    || ([...G.list.values()].find((g) => g.memberUids.includes(uid)) || {}).id || '';
  $('ucMsg').disabled = true;
  try {
    const did = await DMS().ensure(uid, via);
    await CHAT().send({ did }, text);
    closeUserCard();
    if (!openDm(did, true)) G.wantDm = did;   // a conversa nova ainda não chegou na lista
  } catch (err) {
    console.warn('[privadas]', err);
    toast(groupErr(err, 'Não consegui mandar a mensagem'), 'err');
    $('ucMsg').disabled = false;
  }
}

// ----- criar / entrar / convidar / sair -----
function createGroupDlg() {
  const me = window.SPAuth.profile();
  ask({
    title: 'Criar um grupo',
    text: 'É o cantinho seu e dos seus amigos. Já vem com um canal de texto e uma sala de transmissão — depois é só mandar o convite.',
    input: { label: 'Nome do grupo', value: me && me.nick ? `Grupo de ${me.nick}` : '', max: 40 },
    ok: 'Criar grupo',
    busy: 'Criando…',
    run: (v) => GAPI().createGroup(v.text),
  }).then((gid) => {
    if (!gid) return;
    G.wantGid = gid;
    if (G.list.has(gid)) { G.wantGid = ''; openGroup(gid); }
    toast('Grupo criado! Pra chamar os amigos, clique no nome do grupo → “Convidar pessoas”.', '', 6000);
  });
}

function joinGroupDlg() {
  ask({
    title: 'Entrar num grupo',
    text: 'Cole o código de convite que seu amigo mandou.',
    input: { label: 'Código de convite', placeholder: 'Ex.: K7P2QX9M', max: 12, code: true },
    ok: 'Entrar',
    busy: 'Entrando…',
    run: async (v) => {
      try {
        return await GAPI().joinGroup(v.text);
      } catch (err) {
        if (err.code === 'permission-denied') err.userMsg = 'Esse convite não vale mais. Peça um novo para quem te convidou.';
        throw err;
      }
    },
  }).then((r) => {
    if (!r) return;
    G.wantGid = r.gid;
    if (G.list.has(r.gid)) { G.wantGid = ''; openGroup(r.gid); }
    toast(r.already ? `Você já está no grupo “${r.name}”.` : `Você entrou no grupo “${r.name}”!`);
    if (!r.already) sfx('join');
  });
}

function showInvite(gid, code) {
  const g = groupOf(gid);
  if (!g) return;
  const invite = code || g.invite;
  const box = document.createElement('div');
  box.className = 'invite-box';
  const shown = document.createElement('div');
  shown.className = 'invite-code';
  shown.textContent = invite;
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'btn';
  btn.textContent = 'Copiar';
  btn.onclick = () => copy(invite, 'Convite copiado! Mande pros seus amigos.');
  box.append(shown, btn);
  ask({
    title: `Convidar amigos para ${g.name}`,
    text: 'Mande este código. No ScreenPLAY, a pessoa clica em “Entrar com convite” (na barra da esquerda) e cola o código.',
    body: box,
    ok: 'Pronto',
    cancel: false,
  });
}

// Nome e foto do grupo — só quem criou o grupo vê esta opção (e o Firebase só deixa o dono salvar).
function groupSettingsDlg(gid) {
  const g = groupOf(gid);
  if (!g || g.ownerUid !== G.uid) return;
  let photo = g.photo || '';
  const top = document.createElement('div');
  top.className = 'gs-photo';
  const pic = document.createElement('button');
  pic.type = 'button';
  pic.className = 'gs-pic';
  pic.title = 'Trocar foto do grupo';
  const side = document.createElement('div');
  side.className = 'gs-side';
  const acts = document.createElement('div');
  acts.className = 'row-actions';
  const change = document.createElement('button');
  change.type = 'button';
  change.className = 'btn sm';
  change.textContent = 'Trocar foto';
  const remove = document.createElement('button');
  remove.type = 'button';
  remove.className = 'btn sm danger';
  remove.textContent = 'Remover';
  const note = document.createElement('small');
  note.textContent = 'A foto aparece na barra da esquerda para todo mundo do grupo.';
  acts.append(change, remove);
  side.append(acts, note);
  top.append(pic, side);
  const paint = () => {
    pic.style.backgroundImage = '';
    pic.textContent = '';
    if (photo) paintPhoto(pic, photo);
    else pic.textContent = groupInitials(($('dlgInput') && $('dlgInput').value) || g.name);
    remove.disabled = !photo;
  };
  const choose = async () => {
    const url = await pickImage();
    if (url) { photo = url; paint(); }
  };
  pic.onclick = choose;
  change.onclick = choose;
  remove.onclick = () => { photo = ''; paint(); };
  paint();
  ask({
    title: 'Configurações do grupo',
    top,
    input: { label: 'Nome do grupo', value: g.name, max: 40 },
    ok: 'Salvar',
    busy: 'Salvando…',
    run: async (v) => {
      const patch = {};
      if (v.text.trim() !== g.name) patch.name = v.text;
      if (photo !== (g.photo || '')) patch.photo = photo;
      if (Object.keys(patch).length) await GAPI().updateGroup(gid, patch);
      return Object.keys(patch).length > 0;
    },
  }).then((changed) => { if (changed) toast('Grupo atualizado!'); });
  $('dlgInput').addEventListener('input', paint);
}

async function resetInviteDlg(gid) {
  const code = await ask({
    title: 'Trocar o código de convite?',
    text: 'O código atual para de funcionar. Quem já está no grupo continua nele.',
    ok: 'Trocar código',
    run: () => GAPI().newInvite(gid),
  });
  if (code) showInvite(gid, code);
}

function deleteGroupDlg(gid) {
  const g = groupOf(gid);
  if (!g) return;
  ask({
    title: `Apagar “${g.name}”?`,
    text: 'O grupo, todos os canais e todas as mensagens somem para todo mundo. Não dá para desfazer.',
    ok: 'Apagar grupo',
    danger: true,
    busy: 'Apagando tudo…',
    run: async () => {
      if (S.group && S.group.gid === gid) leaveRoom();
      G.goneOk.add(gid);
      if (G.gid === gid) openHome();
      try {
        await GAPI().deleteGroup(gid);
      } catch (err) {
        G.goneOk.delete(gid);
        throw err;
      }
      return true;
    },
  }).then((done) => { if (done) toast(`O grupo “${g.name}” foi apagado.`); });
}

function leaveGroupDlg(gid) {
  const g = groupOf(gid);
  if (!g) return;
  ask({
    title: `Sair de “${g.name}”?`,
    text: 'Você pode voltar depois com um convite.',
    ok: 'Sair do grupo',
    danger: true,
    run: async () => {
      if (S.group && S.group.gid === gid) leaveRoom();
      G.goneOk.add(gid);
      if (G.gid === gid) openHome();
      try {
        await GAPI().leaveGroup(gid);
      } catch (err) {
        G.goneOk.delete(gid);
        throw err;
      }
      return true;
    },
  }).then((done) => { if (done) toast(`Você saiu do grupo “${g.name}”.`); });
}

function groupMenu(gid, x, y, anchor) {
  const g = groupOf(gid);
  if (!g) return;
  const items = [{ label: 'Convidar pessoas', icon: ICON.invite, run: () => showInvite(gid) }];
  if (g.ownerUid === G.uid) {
    items.push(
      '-',
      { label: 'Criar canal de texto', icon: ICON.hash, run: () => newChannel('text', gid) },
      { label: 'Criar sala de transmissão', icon: ICON.screen, run: () => newChannel('stream', gid) },
      '-',
      { label: 'Configurações do grupo', icon: ICON.cog, run: () => groupSettingsDlg(gid) },
      { label: 'Trocar código de convite', icon: ICON.reload, run: () => resetInviteDlg(gid) },
      '-',
      { label: 'Apagar grupo', icon: ICON.trash, danger: true, run: () => deleteGroupDlg(gid) },
    );
  } else {
    items.push('-', { label: 'Sair do grupo', icon: ICON.door, danger: true, run: () => leaveGroupDlg(gid) });
  }
  openMenu(items, x, y, anchor);
}

// ----- canais (só o dono do grupo) -----
function newChannel(type, gid = G.gid) {
  const text = type === 'text';
  ask({
    title: text ? 'Criar canal de texto' : 'Criar sala de transmissão',
    text: text
      ? 'Um canal para conversar por mensagens.'
      : 'Uma sala fixa do grupo: quem quiser entra, e cada um transmite a tela quando quiser.',
    input: { label: text ? 'Nome do canal' : 'Nome da sala', placeholder: text ? 'Ex.: jogos, memes, avisos' : 'Ex.: Sala 2, Jogatina', max: 30 },
    ok: 'Criar',
    run: (v) => GAPI().createChannel(gid, v.text, type),
  }).then((cid) => {
    if (cid && text && G.gid === gid && !openChat(cid, true)) G.wantCid = cid;   // ainda não chegou na lista
  });
}
function channelMenu(ch, x, y, anchor) {
  const text = ch.type === 'text';
  openMenu([
    { label: text ? 'Renomear canal' : 'Renomear sala', icon: ICON.pencil, run: () => renameChannelDlg(ch) },
    { label: text ? 'Apagar canal' : 'Apagar sala', icon: ICON.trash, danger: true, run: () => deleteChannelDlg(ch) },
  ], x, y, anchor);
}
function renameChannelDlg(ch) {
  const gid = G.gid;
  ask({
    title: ch.type === 'text' ? 'Renomear canal' : 'Renomear sala',
    input: { label: 'Nome', value: ch.name, max: 30 },
    ok: 'Salvar',
    run: (v) => GAPI().renameChannel(gid, ch.id, v.text),
  });
}
function deleteChannelDlg(ch) {
  const gid = G.gid;
  const text = ch.type === 'text';
  ask({
    title: text ? `Apagar #${ch.name}?` : `Apagar a sala “${ch.name}”?`,
    text: text
      ? 'O canal e todas as mensagens dele somem para todo mundo. Não dá para desfazer.'
      : 'A sala some para todo mundo do grupo.',
    ok: 'Apagar',
    danger: true,
    busy: 'Apagando…',
    run: async () => {
      if (S.group && S.group.cid === ch.id) leaveRoom();
      await GAPI().deleteChannel(gid, ch.id);
      return true;
    },
  });
}

// ----- menu (clique no nome do grupo, nos "…" ou com o botão direito) -----
let menuAnchor = null;
const menuOpen = () => !$('menu').classList.contains('hidden');
function openMenu(items, x, y, anchor) {
  closeMenu();
  const m = $('menu');
  m.textContent = '';
  for (const it of items) {
    if (it === '-') { m.appendChild(document.createElement('hr')); continue; }
    const b = document.createElement('button');
    b.type = 'button';
    b.setAttribute('role', 'menuitem');
    if (it.danger) b.className = 'danger';
    if (it.sel) b.classList.add('sel');
    if ('dot' in it) {
      const d = document.createElement('span');
      d.className = 'sdot ' + it.dot;
      b.appendChild(d);
    } else {
      b.innerHTML = svg(it.icon, 16);
    }
    const t = document.createElement('span');
    t.textContent = it.label;
    if (it.sub) {
      t.className = 'mtext';
      t.textContent = '';
      t.appendChild(document.createElement('b')).textContent = it.label;
      t.appendChild(document.createElement('small')).textContent = it.sub;
    }
    b.appendChild(t);
    b.onclick = () => { closeMenu(); it.run(); };
    m.appendChild(b);
  }
  menuAnchor = anchor || null;
  if (menuAnchor) menuAnchor.classList.add('open');
  m.classList.remove('hidden');
  m.style.left = Math.max(8, Math.min(x, innerWidth - m.offsetWidth - 8)) + 'px';
  m.style.top = Math.max(8, Math.min(y, innerHeight - m.offsetHeight - 8)) + 'px';
}
function closeMenu() {
  $('menu').classList.add('hidden');
  $('menu').classList.remove('status-menu');
  if (menuAnchor) menuAnchor.classList.remove('open');
  menuAnchor = null;
}

// ----- caixinha de pergunta -----
// ask({ title, text, top, input: {label, value, placeholder, max, code}, body, ok, danger, cancel, busy, run })
// Resolve com o que run() devolver (ou os valores digitados), ou null se cancelar.
let dlg = null;
function ask(opts) {
  closeMenu();
  if (dlg) closeDlg(null);
  return new Promise((resolve) => {
    dlg = { resolve, run: opts.run, busy: false, busyText: opts.busy || '' };
    $('dlgTitle').textContent = opts.title;
    $('dlgText').textContent = opts.text || '';
    $('dlgText').classList.toggle('hidden', !opts.text);
    const body = $('dlgBody');
    body.textContent = '';
    if (opts.top) body.appendChild(opts.top);
    let input = null;
    if (opts.input) {
      const label = document.createElement('label');
      label.className = 'field';
      const span = document.createElement('span');
      span.textContent = opts.input.label;
      input = document.createElement('input');
      input.type = 'text';
      input.id = 'dlgInput';
      input.maxLength = opts.input.max || 40;
      input.value = opts.input.value || '';
      input.placeholder = opts.input.placeholder || '';
      input.autocomplete = 'off';
      input.spellcheck = false;
      if (opts.input.code) {
        input.classList.add('code-input');
        input.addEventListener('input', () => { input.value = input.value.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 8); });
      }
      label.append(span, input);
      body.appendChild(label);
    }
    if (opts.body) body.appendChild(opts.body);
    $('dlgOk').textContent = opts.ok || 'OK';
    $('dlgOk').className = 'btn ' + (opts.danger ? 'live' : 'primary');
    $('dlgOk').disabled = false;
    $('dlgCancel').classList.toggle('hidden', opts.cancel === false);
    dlgMsg('');
    $('dlg').classList.remove('hidden');
    setTimeout(() => {
      if (input) { input.focus(); input.select(); } else $('dlgOk').focus();
    }, 0);
  });
}
function dlgMsg(text, kind = 'err') {
  const el = $('dlgMsg');
  el.textContent = text || '';
  el.className = 'msg' + (text && kind ? ' ' + kind : '');
  el.classList.toggle('hidden', !text);
}
function closeDlg(value) {
  if (!dlg) return;
  const d = dlg;
  dlg = null;
  $('dlg').classList.add('hidden');
  d.resolve(value);
}

$('dlgForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  const d = dlg;
  if (!d || d.busy) return;
  const values = { text: $('dlgInput') ? $('dlgInput').value : '' };
  if (!d.run) { closeDlg(values); return; }
  d.busy = true;
  $('dlgOk').disabled = true;
  dlgMsg(d.busyText, '');
  try {
    const result = await d.run(values);
    if (dlg === d) closeDlg(result === undefined ? values : result);
  } catch (err) {
    if (!err.userMsg && !GROUP_ERRORS[err.code]) console.warn('[grupos]', err);
    if (dlg === d) dlgMsg(err.userMsg || groupErr(err));
  } finally {
    d.busy = false;
    if (dlg === d) $('dlgOk').disabled = false;
  }
});
$('dlgCancel').onclick = () => { if (dlg && !dlg.busy) closeDlg(null); };
$('dlg').addEventListener('mousedown', (e) => { if (e.target === $('dlg') && dlg && !dlg.busy) closeDlg(null); });
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (!$('viewer').classList.contains('hidden')) closeViewer();
  else if (cardOpen()) closeUserCard();
  else if (menuOpen()) closeMenu();
  else if (dlg && !dlg.busy) closeDlg(null);
});
document.addEventListener('mousedown', (e) => {
  if (menuOpen() && !$('menu').contains(e.target) && !(menuAnchor && menuAnchor.contains(e.target))) closeMenu();
}, true);
window.addEventListener('blur', closeMenu);
window.addEventListener('resize', closeMenu);

// ----- dica com o nome do grupo (passar o mouse na barra do topo) -----
function showTip(el) {
  const t = $('tip');
  t.textContent = el.dataset.tip;
  t.classList.remove('hidden');
  const r = el.getBoundingClientRect();
  t.style.left = Math.max(8, Math.min(r.left, innerWidth - t.offsetWidth - 8)) + 'px';
  t.style.top = r.bottom + 6 + 'px';
}
const hideTip = () => $('tip').classList.add('hidden');
$('rail').addEventListener('mouseover', (e) => {
  const el = e.target.closest('[data-tip]');
  if (el) showTip(el);
});
$('rail').addEventListener('mouseout', (e) => {
  const el = e.target.closest('[data-tip]');
  if (el && !el.contains(e.relatedTarget)) hideTip();
});
$('rail').addEventListener('mouseleave', hideTip);
// Muitos grupos: a rodinha do mouse anda pelas abas.
$('groupList').addEventListener('wheel', (e) => { if (e.deltaY) $('groupList').scrollLeft += e.deltaY; }, { passive: true });

// ----- eventos -----
$('homeBtn').onclick = () => { hideTip(); openHome(); };
$('addGroupBtn').onclick = () => { hideTip(); createGroupDlg(); };
$('joinGroupBtn').onclick = () => { hideTip(); joinGroupDlg(); };
$('welcomeCreate').onclick = createGroupDlg;
$('welcomeJoin').onclick = joinGroupDlg;
$('groupHead').onclick = () => {
  if (menuOpen() && menuAnchor === $('groupHead')) { closeMenu(); return; }
  const r = $('groupHead').getBoundingClientRect();
  groupMenu(G.gid, r.left + 8, r.bottom + 6, $('groupHead'));
};
$('voiceLeave').onclick = () => leaveRoom();
$('voiceOpen').onclick = () => {
  if (!S.entered) return;
  if (G.gid !== S.group.gid) openGroup(S.group.gid);   // a sala é de outro grupo: abre ele
  showView('room');
};
for (const b of document.querySelectorAll('.members-toggle')) {
  b.onclick = () => {
    membersOn = !membersOn;
    store('sp-members', membersOn ? '1' : '0');
    renderMembers();
  };
}
for (const id of ['voiceShare', 'roomShare', 'emptyShare']) {
  $(id).onclick = () => {
    if (S.localStream) stopShare();
    else if (S.entered) startShare();
  };
}
$('roomLeave').onclick = () => leaveRoom();
$('layoutBtn').onclick = () => setFree(!FREE.on);
$('msgInput').addEventListener('keydown', (e) => {
  if (mentionKey(e)) { e.stopPropagation(); return; }
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); sendChat(); }
});
$('msgInput').addEventListener('input', () => { sizeComposer(); updateMentionPop(); });
$('msgInput').addEventListener('click', updateMentionPop);
$('msgInput').addEventListener('keyup', (e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') updateMentionPop(); });
$('msgInput').addEventListener('blur', closeMentionPop);
// Reações: a lista de emojis fecha ao clicar fora, rolar o chat ou apertar Esc.
document.addEventListener('mousedown', (e) => { if (!$('reactPick').contains(e.target)) closeReactPick(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeReactPick(); });
$('msgList').addEventListener('scroll', closeReactPick);
window.addEventListener('focus', clearViewedPings);
// Anexos: botão +, colar (Ctrl+V) e arrastar pra dentro do chat.
$('attachBtn').onclick = pickFiles;
$('msgInput').addEventListener('paste', (e) => {
  const files = e.clipboardData ? [...e.clipboardData.files] : [];
  if (!files.length) return;
  e.preventDefault();
  addFiles(files);
});
let dragDepth = 0;
const dragHasFiles = (e) => e.dataTransfer && [...e.dataTransfer.types].includes('Files');
$('chatView').addEventListener('dragenter', (e) => {
  if (!dragHasFiles(e) || !M.t) return;
  dragDepth++;
  $('dropHint').classList.remove('hidden');
});
$('chatView').addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1);
  if (!dragDepth) $('dropHint').classList.add('hidden');
});
$('chatView').addEventListener('drop', (e) => {
  dragDepth = 0;
  $('dropHint').classList.add('hidden');
  if (dragHasFiles(e) && M.t) addFiles(e.dataTransfer.files);
});
// Soltar arquivo fora do chat não abre nada.
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => e.preventDefault());
// Imagem aberta grande.
$('viewerClose').onclick = closeViewer;
$('viewer').addEventListener('mousedown', (e) => { if (e.target === $('viewer')) closeViewer(); });
$('viewerSave').onclick = () => {
  if (!viewing) return;
  const { m, t } = viewing;
  const url = fullCache.get(m.att.fid);
  if (url) saveBytes(m.att.name, partsToBytes([url.split(',')[1]]));
  else saveAttachment(t, m.att, $('viewerSave'));
};
// Cartão de perfil.
$('ucForm').addEventListener('submit', sendFromCard);
$('ucEdit').onclick = () => { closeUserCard(); openSettings('perfil'); };
document.addEventListener('mousedown', (e) => {
  if (cardOpen() && !$('ucard').contains(e.target)) closeUserCard();
}, true);
window.addEventListener('focus', () => {
  if (M.t && M.t.did && G.view === 'chat') markDmRead(M.t.did);
});
$('composer').addEventListener('submit', (e) => { e.preventDefault(); sendChat(); });
$('msgList').addEventListener('scroll', () => {
  const box = $('msgList');
  if (!box.clientHeight) return;
  M.atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  if (box.scrollTop < 120) loadOlder();
});
// De minuto em minuto: tira das salas quem "sumiu" e passa pra offline quem parou de avisar.
setInterval(() => { if (G.gid) renderChannels(); }, 60000);

// ---------------- perfis (foto e efeito no nome) ----------------
// Cada conta tem um perfil público (foto + efeito no nome). O app só ouve o perfil de quem aparece
// na tela (chat, salas, listas) e redesenha quando algum muda.
const FX = { fire: 'Fogo', bolt: 'Raio', water: 'Água', ice: 'Gelo', neon: 'Neon', rainbow: 'Arco-íris' };
const PHOTO_RE = /^data:image\/(webp|jpeg|png);base64,[A-Za-z0-9+/=]+$/;
const PF = { map: new Map(), subs: new Map(), raf: 0 };

function profileOf(uid) {
  if (!uid) return null;
  if (!PF.subs.has(uid) && window.SPAuth && window.SPAuth.profile()) {
    PF.subs.set(uid, window.SPAuth.watchProfile(uid, (prof) => {
      PF.map.set(uid, prof);
      profilesChanged();
    }));
  }
  return PF.map.get(uid) || null;
}
function stopProfiles() {
  for (const unsub of PF.subs.values()) { try { unsub(); } catch {} }
  PF.subs.clear();
  PF.map.clear();
}
function fxClass(uid) {
  const prof = profileOf(uid);
  return prof && FX[prof.fx] ? `fx fx-${prof.fx}` : '';
}
function paintPhoto(el, photo) {
  if (!PHOTO_RE.test(photo)) return false;
  el.style.backgroundImage = `url("${photo}")`;
  el.style.backgroundSize = 'cover';
  el.style.backgroundPosition = 'center';
  el.textContent = '';
  return true;
}
// Bolinha com a foto da pessoa (ou a inicial do nome, num tom de cinza).
function paintAv(el, uid, name) {
  const prof = profileOf(uid);
  el.style.background = colorOf(uid || name || '?');
  if (!(prof && prof.photo && paintPhoto(el, prof.photo))) el.textContent = initial(name);
}
function profilesChanged() {
  if (PF.raf) return;
  PF.raf = requestAnimationFrame(() => {
    PF.raf = 0;
    paintMe();
    if (M.t && M.loaded) renderMessages();
    if (M.t && M.t.did) renderChatHead();
    if (S.entered) renderPeople();
    renderChannels();
  });
}

// Escolhe uma imagem do PC e devolve um quadrado 160x160 (WEBP) pronto pra guardar.
function pickImage() {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp,image/gif';
    input.addEventListener('cancel', () => resolve(null));
    input.addEventListener('change', async () => {
      const file = input.files && input.files[0];
      if (!file) return resolve(null);
      try {
        resolve(await squarePhoto(file));
      } catch {
        toast('Não consegui abrir essa imagem. Tente outra (PNG, JPG, WEBP ou GIF).', 'err');
        resolve(null);
      }
    });
    input.click();
  });
}
async function squarePhoto(file, size = 160) {
  if (file.size > 25 * 1024 * 1024) throw new Error('grande demais');
  const bmp = await createImageBitmap(file);
  const side = Math.min(bmp.width, bmp.height);
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(bmp, (bmp.width - side) / 2, (bmp.height - side) / 2, side, side, 0, 0, size, size);
  bmp.close();
  let url = canvas.toDataURL('image/webp', 0.86);
  if (!url.startsWith('data:image/webp')) url = canvas.toDataURL('image/jpeg', 0.88);
  return url;
}

// Meu nome e foto no rodapé da coluna dos canais (e no Perfil, se estiver aberto).
function paintMe() {
  const me = window.SPAuth && window.SPAuth.profile();
  if (!me || !me.nick) return;
  $('meName').textContent = me.nick;
  $('meName').className = fxClass(me.uid);
  paintAv($('meAv'), me.uid, me.nick);
  if (!$('settings').classList.contains('hidden')) renderProfileCard();
}

// Aba Perfil das configurações.
function renderProfileCard() {
  const me = window.SPAuth && window.SPAuth.profile();
  if (!me || !me.nick) return;
  const mine = profileOf(me.uid) || { photo: '', fx: '' };
  paintAv($('pfAv'), me.uid, me.nick);
  $('pfName').textContent = me.nick;
  $('pfName').className = fxClass(me.uid);
  $('pfEmail').textContent = me.email;
  $('pfRemove').disabled = !mine.photo;
  const grid = $('fxGrid');
  grid.textContent = '';
  for (const [key, label] of [['', 'Nenhum'], ...Object.entries(FX)]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'fx-opt' + ((mine.fx || '') === key ? ' sel' : '');
    const sample = document.createElement('span');
    sample.className = 'fx-sample' + (key ? ` fx fx-${key}` : '');
    sample.textContent = me.nick;
    const name = document.createElement('small');
    name.textContent = label;
    b.append(sample, name);
    b.onclick = () => {
      if ((mine.fx || '') === key) return;
      saveMine({ fx: key }, key ? `Efeito “${label}” no seu nome!` : 'Seu nome voltou ao normal.');
    };
    grid.appendChild(b);
  }
}
// Salva meu perfil e já mostra a mudança (volta atrás se o Firebase recusar).
async function saveMine(patch, okMsg) {
  const me = window.SPAuth.profile();
  if (!me) return;
  const before = PF.map.get(me.uid) || { photo: '', fx: '' };
  PF.map.set(me.uid, { ...before, ...patch });
  profilesChanged();
  try {
    await window.SPAuth.saveProfile(patch);
    if (okMsg) toast(okMsg);
  } catch (err) {
    PF.map.set(me.uid, before);
    profilesChanged();
    toast(groupErr(err, 'Não consegui salvar seu perfil'), 'err');
  }
}
async function changeMyPhoto() {
  const url = await pickImage();
  if (url) saveMine({ photo: url }, 'Foto de perfil atualizada!');
}

$('pfAv').onclick = changeMyPhoto;
$('pfPhoto').onclick = changeMyPhoto;
$('pfRemove').onclick = () => saveMine({ photo: '' }, 'Foto de perfil removida.');
// Clicar em mim no rodapé: menu de status (igual ao Discord) + editar perfil.
function openStatusMenu() {
  const anchor = $('meBtn');
  if (menuOpen() && menuAnchor === anchor) { closeMenu(); return; }
  const cur = MY.choice;
  const items = ['online', 'idle', 'dnd', 'invisible'].map((k) => ({
    dot: STATUS[k].dot, label: STATUS[k].label, sub: STATUS[k].sub, sel: k === cur, run: () => setMyStatus(k),
  }));
  if (MY.auto && cur === 'online') items[1].sub = 'Automático: o PC está parado';
  items.push('-', { icon: ICON.pencil, label: 'Editar perfil', run: () => openSettings('perfil') });
  const r = anchor.getBoundingClientRect();
  openMenu(items, r.left, r.top, anchor);
  const m = $('menu');
  m.classList.add('status-menu');
  m.style.top = Math.max(8, r.top - m.offsetHeight - 8) + 'px';
}
$('meBtn').onclick = openStatusMenu;

// ---------------- online / offline ----------------
// Com o app aberto, cada um avisa no Firebase a cada 4 min; ao fechar o app ou sair da conta, avisa
// que saiu. Quem parou de avisar há mais de 9 min (PC desligou, app travou) aparece offline.
const PRESENCE_BEAT = 4 * 60 * 1000;
const PRESENCE_FRESH = 9 * 60 * 1000;
const PR = { map: new Map(), subs: new Map(), timer: null, uid: '', denied: false, raf: 0, noSt: false, sent: '' };

// Meu status, igual ao Discord: escolhido no menu do meu perfil (fica salvo neste PC) + ausente
// automático quando o PC fica parado (sem mexer no mouse/teclado) por IDLE_SECS ou com a tela bloqueada.
const IDLE_SECS = 10 * 60;
const STATUS = {
  online:    { label: 'Disponível', short: 'Online', dot: 'on' },
  idle:      { label: 'Ausente', short: 'Ausente', dot: 'idle' },
  dnd:       { label: 'Não perturbar', short: 'Não perturbar', dot: 'dnd',
               sub: 'Você não vai receber avisos nem sons de mensagens' },
  invisible: { label: 'Invisível', short: 'Invisível', dot: 'inv', sub: 'Você vai aparecer offline' },
  offline:   { label: 'Offline', short: 'Offline', dot: '' },
};
const MY = {
  choice: ['idle', 'dnd', 'invisible'].includes(store('sp-status')) ? store('sp-status') : 'online',
  auto: false,      // PC parado agora
  timer: null,
  lastInput: Date.now(),
};
// O que os outros (e eu) vemos: invisível > não perturbar > ausente (escolhido ou automático) > disponível.
function myStatus() {
  if (MY.choice !== 'online') return MY.choice;
  return MY.auto ? 'idle' : 'online';
}
function setMyStatus(choice) {
  if (!STATUS[choice] || choice === 'offline') return;
  MY.choice = choice;
  store('sp-status', choice);
  onMyStatus();
}
function onMyStatus() {
  paintMyStatus();
  sendPresence();
  renderMembersSoon();
}
function paintMyStatus() {
  const s = myStatus();
  const dot = $('meDot');
  dot.className = dotClass(s);
  dot.title = STATUS[s].label;
  $('meStatus').textContent = STATUS[s].short;
}
function dotClass(s) {
  return 'dot' + (STATUS[s] && STATUS[s].dot ? ' ' + STATUS[s].dot : '');
}
// Status de qualquer um: online | idle | dnd | offline (o meu pode ser invisible).
function statusOf(uid) {
  if (uid && uid === PR.uid) return myStatus();
  const st = presenceOf(uid);
  if (!(st && st.on && Date.now() - st.at < PRESENCE_FRESH)) return 'offline';
  return st.st === 'idle' || st.st === 'dnd' ? st.st : 'online';
}
// Status mostrado na lista/cartão: quem está numa sala conta como online (mesmo com app antigo ou sem
// as regras novas), MENOS quem escolheu Invisível (avisa "offline" de 4 em 4 min mesmo com o app aberto).
function shownStatus(uid, room) {
  const s = statusOf(uid);
  if (!room || s !== 'offline') return s;
  const p = PR.map.get(uid);
  if (p && !p.on && Date.now() - p.at < PRESENCE_FRESH) return 'offline';
  return 'online';
}
const dnd = () => !!PR.uid && myStatus() === 'dnd';
// Confere se o PC está parado (a cada 20 s). No navegador (sem o app) vale o mouse/teclado nesta página.
async function checkIdle() {
  let idle = false;
  if (IS_APP && window.tav.idleState) {
    try { idle = (await window.tav.idleState(IDLE_SECS)) !== 'active'; } catch { idle = false; }
  } else {
    idle = Date.now() - MY.lastInput > IDLE_SECS * 1000;
  }
  if (idle === MY.auto || !PR.uid) return;
  MY.auto = idle;
  if (MY.choice === 'online') onMyStatus();
}
for (const ev of ['mousemove', 'keydown', 'mousedown', 'wheel']) {
  addEventListener(ev, () => {
    MY.lastInput = Date.now();
    if (MY.auto && !IS_APP) checkIdle();
  }, { passive: true, capture: true });
}
// Avisa o Firebase agora (mudou o status) ou no "estou aqui" de 4 em 4 min.
function sendPresence(force) {
  if (!PR.uid || !window.SPAuth || !window.SPAuth.profile()) return;
  const s = myStatus();
  const on = s !== 'invisible';
  const st = PR.noSt || !on || s === 'online' ? '' : s;
  const key = `${on}|${st}`;
  if (!force && key === PR.sent) return;
  PR.sent = key;
  window.SPAuth.setPresence(on, st).catch((err) => {
    if (!(err && err.code === 'permission-denied')) return;
    if (st && !PR.noSt) {
      // Regras antigas no Firebase (sem "st"): continua avisando só online/offline.
      PR.noSt = true;
      PR.sent = '';
      sendPresence(true);
      return;
    }
    PR.denied = true;
    renderMembersSoon();
  });
}

function presenceOf(uid) {
  if (!uid) return null;
  if (!PR.subs.has(uid) && window.SPAuth && window.SPAuth.profile()) {
    PR.subs.set(uid, window.SPAuth.watchPresence(uid, (st, err) => {
      if (st) PR.map.set(uid, st);
      else if (err && err.code === 'permission-denied') PR.denied = true;
      renderMembersSoon();
      bigPresence(uid);
    }));
  }
  return PR.map.get(uid) || null;
}
function isOnline(uid) {
  const s = statusOf(uid);
  return s !== 'offline' && s !== 'invisible';
}
function startPresence(uid) {
  if (PR.uid === uid && PR.timer) return;
  stopPresence();
  PR.uid = uid;
  sendPresence(true);
  PR.timer = setInterval(() => sendPresence(true), PRESENCE_BEAT);
  MY.timer = setInterval(checkIdle, 20 * 1000);
  checkIdle();
  paintMyStatus();
}
function stopPresence() {
  clearInterval(PR.timer);
  clearInterval(MY.timer);
  for (const unsub of PR.subs.values()) { try { unsub(); } catch {} }
  Object.assign(PR, { map: new Map(), subs: new Map(), timer: null, uid: '', denied: false, noSt: false, sent: '' });
  Object.assign(MY, { auto: false, timer: null });
}
// Avisa "offline" (sair da conta, fechar o app, reiniciar pra atualizar). Espera no máximo `ms`.
function goOffline(ms = 1200) {
  clearInterval(PR.timer);
  PR.timer = null;
  if (!PR.uid || !window.SPAuth.profile()) return Promise.resolve();
  return Promise.race([window.SPAuth.setPresence(false).catch(() => {}), sleep(ms)]);
}
function renderMembersSoon() {
  if (PR.raf) return;
  PR.raf = requestAnimationFrame(() => {
    PR.raf = 0;
    renderMembers();
    if (!G.gid) renderChannelList();
  });
}
// Fechando a janela: sai da sala, avisa que ficou offline e libera o fechamento.
if (IS_APP && window.tav.onClosing) {
  window.tav.onClosing(async () => {
    closeAllPops();
    const inRoom = !!(S.peer || S.group);
    if (inRoom) leaveRoom();
    await Promise.all([goOffline(1200), sleep(inRoom ? 500 : 0)]);   // o "saí" da sala precisa de um instante
    window.tav.canClose();
  });
}

// ---------------- conta (entrar / criar conta) ----------------
const AUTH_ERRORS = {
  'auth/invalid-email': 'Esse e-mail não parece válido.',
  'auth/missing-email': 'Digite seu e-mail.',
  'auth/invalid-credential': 'E-mail ou senha incorretos.',
  'auth/invalid-login-credentials': 'E-mail ou senha incorretos.',
  'auth/wrong-password': 'E-mail ou senha incorretos.',
  'auth/user-not-found': 'E-mail ou senha incorretos.',
  'auth/missing-password': 'Digite sua senha.',
  'auth/email-already-in-use': 'Já existe uma conta com esse e-mail. Use “Entrar” ou “Esqueci minha senha”.',
  'auth/weak-password': 'A senha precisa ter pelo menos 6 caracteres.',
  'auth/too-many-requests': 'Muitas tentativas seguidas. Espere um pouco e tente de novo.',
  'auth/network-request-failed': 'Sem conexão com a internet. Confira e tente de novo.',
  'auth/user-disabled': 'Essa conta foi desativada.',
  'auth/operation-not-allowed': 'O login por e-mail ainda não foi ativado no Firebase.',
  'auth/configuration-not-found': 'O login por e-mail ainda não foi ativado no Firebase.',
  'nick/invalid': 'O usuário precisa ter de 3 a 20 caracteres: letras, números, espaço, _ - .',
  'nick/taken': 'Esse usuário já tem dono. Escolha outro.',
  'permission-denied': 'O Firebase recusou salvar o usuário. Confira as regras do Firestore.',
  'not-found': 'O banco de dados (Firestore) ainda não foi criado no Firebase.',
  'unavailable': 'Não consegui acessar o banco de dados. Confira sua internet (ou se o Firestore já foi criado no Firebase).',
};
function authErr(err) {
  return AUTH_ERRORS[err && err.code] || ('Não deu certo: ' + ((err && (err.code || err.message)) || 'erro desconhecido'));
}
function authMsg(text, kind) {
  const el = $('authMsg');
  el.textContent = text || '';
  el.className = 'msg' + (kind ? ' ' + kind : '');
}
let authBusy = false;
function setAuthBusy(on) {
  authBusy = on;
  for (const b of $('auth').querySelectorAll('form button')) b.disabled = on;
}

// Qual parte mostrar: 'loading' | 'login' | 'signup' | 'nick'.
function showAuth(view) {
  $('auth').classList.remove('hidden');
  $('app').classList.add('hidden');
  closeMenu();
  closeDlg(null);
  $('authLoading').classList.toggle('hidden', view !== 'loading');
  for (const [id, v] of [['loginForm', 'login'], ['signupForm', 'signup'], ['nickForm', 'nick']]) {
    $(id).classList.toggle('hidden', view !== v);
  }
  authMsg('');
  const first = { login: 'loginEmail', signup: 'signupNick', nick: 'nickOnly' }[view];
  if (first) setTimeout(() => $(first).focus(), 0);
}

function applyNick(me) {
  S.myName = me.nick;
  paintMe();
  syncMemberNames();
}

function showApp() {
  $('auth').classList.add('hidden');
  $('app').classList.remove('hidden');
}

function onAccountChange(me) {
  if (!me) {
    if (S.peer || S.group) leaveRoom();
    stopGroups();
    stopProfiles();
    stopPresence();
    $('loginPass').value = '';
    showAuth('login');
    return;
  }
  if (!me.nick) {
    if (!authBusy) showAuth('nick');   // criando a conta: o nick chega já já
    return;
  }
  applyNick(me);
  startPresence(me.uid);
  startGroups(me.uid);
  showApp();
}

async function startAccount() {
  showAuth('loading');
  if (!window.SPAuth) {
    $('authLoading').classList.add('hidden');
    authMsg('Não consegui carregar o login. Feche e abra o ScreenPLAY de novo.', 'err');
    return;
  }
  let flags = {};
  if (IS_APP && window.tav.devFlags) {
    try { flags = await window.tav.devFlags(); } catch { flags = {}; }
  }
  if (flags.relay) relayUrl = flags.relay;
  window.SPAuth.onChange(onAccountChange);
  try {
    await window.SPAuth.init({ emulator: flags.emulator || '' });
  } catch (err) {
    $('authLoading').classList.add('hidden');
    authMsg(authErr(err), 'err');
  }
}

async function logout() {
  closeSettings();
  closeAllPops();
  if (S.peer || S.group) leaveRoom();
  await goOffline();
  stopGroups();
  stopProfiles();
  stopPresence();
  try { await window.SPAuth.signOut(); } catch (err) { toast(authErr(err), 'err'); }
}

$('loginForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  if (authBusy) return;
  const email = $('loginEmail').value.trim();
  const pass = $('loginPass').value;
  if (!email) return authMsg('Digite seu e-mail.', 'err');
  if (!pass) return authMsg('Digite sua senha.', 'err');
  setAuthBusy(true);
  authMsg('Entrando…');
  try {
    await window.SPAuth.signIn(email, pass);
  } catch (err) {
    authMsg(authErr(err), 'err');
  } finally {
    setAuthBusy(false);
  }
});

$('signupForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  if (authBusy) return;
  const nickRaw = $('signupNick').value;
  const email = $('signupEmail').value.trim();
  const pass = $('signupPass').value;
  try { window.SPAuth.checkNick(nickRaw); } catch (err) { return authMsg(authErr(err), 'err'); }
  if (!email) return authMsg('Digite seu e-mail.', 'err');
  if (pass.length < 6) return authMsg('A senha precisa ter pelo menos 6 caracteres.', 'err');
  if (pass !== $('signupPass2').value) return authMsg('As duas senhas não são iguais.', 'err');
  setAuthBusy(true);
  authMsg('Criando sua conta…');
  try {
    await window.SPAuth.signUp(nickRaw, email, pass);
    $('signupPass').value = '';
    $('signupPass2').value = '';
    toast(`Conta criada! Bem-vindo, ${window.SPAuth.profile().nick} 👋`);
  } catch (err) {
    authMsg(authErr(err), 'err');
  } finally {
    setAuthBusy(false);
  }
});

$('nickForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  if (authBusy) return;
  setAuthBusy(true);
  try {
    await window.SPAuth.setNick($('nickOnly').value);
  } catch (err) {
    authMsg(authErr(err), 'err');
  } finally {
    setAuthBusy(false);
  }
});

$('forgotBtn').onclick = async () => {
  const email = $('loginEmail').value.trim();
  if (!email) {
    authMsg('Digite seu e-mail no campo acima e clique de novo em “Esqueci minha senha”.', 'err');
    $('loginEmail').focus();
    return;
  }
  setAuthBusy(true);
  try {
    await window.SPAuth.resetPassword(email);
    authMsg('Se existir uma conta com esse e-mail, mandamos um link pra criar uma senha nova. Olhe também o spam.', 'ok');
  } catch (err) {
    authMsg(authErr(err), 'err');
  } finally {
    setAuthBusy(false);
  }
};
$('toSignup').onclick = () => {
  showAuth('signup');
  if ($('loginEmail').value) $('signupEmail').value = $('loginEmail').value;
};
$('toLogin').onclick = () => {
  showAuth('login');
  if ($('signupEmail').value) $('loginEmail').value = $('signupEmail').value;
};
$('nickLogout').onclick = logout;
$('setLogout').onclick = logout;

// ---------------- configurações (engrenagem) ----------------
function openSettings(tab) {
  $('settings').classList.remove('hidden');
  showSettingsTab(tab || 'perfil');
  fillSettings();
  document.addEventListener('keydown', onSettingsKey);
}
function closeSettings() {
  $('settings').classList.add('hidden');
  document.removeEventListener('keydown', onSettingsKey);
}
function onSettingsKey(e) {
  if (e.key === 'Escape') closeSettings();
}
function showSettingsTab(tab) {
  for (const b of document.querySelectorAll('.set-tab')) b.classList.toggle('active', b.dataset.tab === tab);
  for (const page of document.querySelectorAll('.set-page')) page.classList.toggle('hidden', page.dataset.page !== tab);
  $('settings').querySelector('.set-body').scrollTop = 0;
}

async function fillSettings() {
  const me = window.SPAuth && window.SPAuth.profile();
  $('setName').value = me ? me.nick : '';
  $('setName').disabled = !me;
  $('setEmail').textContent = me ? me.email : 'Você ainda não entrou numa conta.';
  $('setLogout').classList.toggle('hidden', !me);
  const prefs = sharePrefs();
  $('setQuality').value = prefs.quality;
  $('setEncoder').value = prefs.encoder;
  markEncoderApply();
  $('setAudio').checked = prefs.audio;
  $('setWatchMuted').checked = watchMuted();
  if (!netTesting) { $('netTestNote').textContent = NET_TEST_HINT; $('netTestNote').style.color = ''; }
  $('setLinkPreview').checked = store('tav-link-preview') !== '0';
  const vol = Math.round(sfxVolume * 100);
  $('setSfxVol').value = vol;
  $('setSfxVolText').textContent = vol + '%';
  renderProfileCard();
  renderThemeEditor(currentTheme());
  $('updateStatus').textContent = 'O ScreenPLAY se atualiza sozinho sempre que abre.';
  let app = null;
  if (IS_APP && window.tav.settingsGet) {
    try { app = await window.tav.settingsGet(); } catch { app = null; }
  }
  renderAutoStart(app);
  renderGpuCapture(app);
  $('aboutVersion').textContent = app ? 'Versão ' + app.version : '';
}

// Iniciar com o Windows / abrir minimizado (só no app instalado).
function renderAutoStart(app) {
  const can = !!(app && app.canAutoStart);
  const on = !!(app && app.openAtLogin);
  $('setAutoStart').checked = on;
  $('setMinimized').checked = !!(app && app.startMinimized);
  $('setAutoStart').disabled = !can;
  $('setMinimized').disabled = !can || !on;
  $('autoStartNote').textContent = can
    ? 'O ScreenPLAY abre sozinho quando você liga o PC.'
    : 'Disponível no ScreenPLAY instalado.';
}
// Captura rápida: muda na próxima vez que o app abrir (é uma opção de quando o motor liga).
function renderGpuCapture(app) {
  const has = !!(app && typeof app.gpuCapture === 'boolean');
  $('setGpuCaptureRow').classList.toggle('hidden', !has);
  if (!has) return;
  $('setGpuCapture').checked = app.gpuCapture;
  $('setGpuCaptureNote').textContent = app.gpuCapture !== app.gpuCaptureNow
    ? `Vai ${app.gpuCapture ? 'ligar' : 'desligar'} quando você fechar e abrir o ScreenPLAY.`
    : app.gpuCapture
      ? 'A placa de vídeo captura a tela sem ocupar o processador. Desligue só se a sua tela chegar preta ou com defeito nos amigos.'
      : 'Deixa a captura por conta da placa de vídeo e alivia o processador. Testada com placa NVIDIA no Windows 11 24H2 ou mais novo.';
}
async function changeAutoStart(patch) {
  if (!IS_APP || !window.tav.settingsSet) return;
  try {
    renderAutoStart(await window.tav.settingsSet(patch));
  } catch {
    toast('Não consegui mudar essa opção agora.', 'err');
  }
}

// Trocar o nick: reserva o novo (tem que estar livre) e vale na hora, inclusive dentro da sala.
async function applyName() {
  const me = window.SPAuth && window.SPAuth.profile();
  if (!me) return;
  let nick;
  try {
    nick = window.SPAuth.checkNick($('setName').value);
  } catch (err) {
    toast(authErr(err), 'err');
    $('setName').value = me.nick;
    return;
  }
  if (nick.display === me.nick) return;
  $('setName').disabled = true;
  try {
    const updated = await window.SPAuth.setNick(nick.display);
    applyNick(updated);
    if (S.peer && S.code) {
      const mine = S.view.get(S.myId);
      if (mine) mine.name = updated.nick;
      renderPeople();
      sendState(true);
    }
    toast(`Usuário alterado para ${updated.nick}`);
  } catch (err) {
    toast(authErr(err), 'err');
    $('setName').value = me.nick;
  } finally {
    $('setName').disabled = false;
  }
}

async function checkUpdateNow() {
  const out = $('updateStatus');
  if (!IS_APP || !window.tav.checkUpdate) {
    out.textContent = 'As atualizações automáticas só funcionam no ScreenPLAY instalado.';
    return;
  }
  $('checkUpdateBtn').disabled = true;
  out.textContent = 'Procurando…';
  let r;
  try { r = await window.tav.checkUpdate(); } catch { r = { status: 'error' }; }
  $('checkUpdateBtn').disabled = false;
  out.textContent = {
    dev: 'As atualizações automáticas só funcionam no ScreenPLAY instalado.',
    latest: `Você já está na versão mais nova (${r.version}).`,
    available: `Baixando a versão ${r.version}… quando terminar, aparece o aviso para reiniciar.`,
    ready: `A versão ${r.version} já foi baixada — clique em “Reiniciar agora” no aviso lá em cima.`,
    error: 'Não consegui procurar agora. Confira sua internet e tente de novo.',
  }[r.status] || 'Não consegui procurar agora.';
  if (r.status === 'ready') {
    $('updateText').textContent = `Versão ${r.version} pronta!`;
    $('updateBar').classList.remove('hidden');
  }
}

// ---------------- testar conexão (Configurações → Transmissão) ----------------
// Mostra se esta internet consegue conexão direta e se o relé responde — pra quando alguém não entra na sala.
const NET_TEST_HINT = 'Confere se a sua internet fala direto com os amigos e se o relé está funcionando. '
  + 'Use quando alguém não conseguir entrar na sala (vocês dois).';
let netTesting = false;
async function gatherKinds(iceServers, ms) {
  const pc = new RTCPeerConnection({ iceServers });
  pc.createDataChannel('teste');
  const kinds = new Set();
  pc.onicecandidate = (e) => {
    const m = e.candidate && / typ (\w+)/.exec(e.candidate.candidate);
    if (m) kinds.add(m[1]);
  };
  await pc.setLocalDescription(await pc.createOffer());
  await new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    pc.onicegatheringstatechange = () => {
      if (pc.iceGatheringState === 'complete') { clearTimeout(timer); resolve(); }
    };
  });
  pc.close();
  return kinds;
}
async function testConnection() {
  if (netTesting) return;
  netTesting = true;
  const btn = $('netTestBtn');
  const out = $('netTestNote');
  btn.disabled = true;
  out.style.color = '';
  out.textContent = 'Testando… (uns 10 segundos)';
  try {
    RELAY.until = 0;        // pega uma senha nova do relé
    RELAY.failUntil = 0;
    const servers = await relayServers();
    const kinds = await gatherKinds(servers, 9000);
    const direct = kinds.has('srflx');
    const relay = kinds.has('relay');
    const parts = [direct ? '✓ Conexão direta: ok' : '✗ Conexão direta: sua internet não respondeu'];
    if (!relayUrl) parts.push('— Relé: ainda não configurado');
    else if (relay) parts.push('✓ Relé: funcionando (se a conexão direta falhar, a imagem passa por ele)');
    else parts.push(`✗ Relé: não funcionou${RELAY.last ? ` (${RELAY.last})` : ''}`);
    out.textContent = parts.join(' · ');
    out.style.color = relay || (!relayUrl && direct) ? 'var(--good)' : direct || relay ? 'var(--warn)' : 'var(--bad)';
  } catch (err) {
    out.textContent = 'Não consegui testar agora: ' + ((err && err.message) || err);
    out.style.color = 'var(--bad)';
  } finally {
    btn.disabled = false;
    netTesting = false;
  }
}

// ---------------- personalizar (cores) ----------------
// As cores ficam no localStorage (theme-boot.js aplica antes de desenhar) e a cor de fundo também
// vai para o lado Windows, pra janela já abrir com ela.
let themeVars = {};
let themeSaveTimer = null;
const themeDefaults = () => ({ ...window.SP_THEME.PRESETS.mono.vars });
function currentTheme() {
  const saved = window.SP_THEME.load();
  return { ...themeDefaults(), ...(saved ? saved.vars : {}) };
}
function sameTheme(a, b) {
  return window.SP_THEME.KEYS.every(([k]) => String(a[k]).toLowerCase() === String(b[k]).toLowerCase());
}
// A barra da janela (minimizar, maximizar, fechar) é do Windows: acompanha as cores do tema.
function syncWindowColors(vars) {
  if (IS_APP && window.tav.settingsSet) window.tav.settingsSet({ windowBg: vars['--bg'], windowFg: vars['--text'] }).catch(() => {});
}
function persistTheme() {
  clearTimeout(themeSaveTimer);
  themeSaveTimer = setTimeout(() => {
    window.SP_THEME.save({ vars: themeVars });
    syncWindowColors(themeVars);
  }, 250);
}
function markPresets() {
  for (const b of $('presetGrid').children) {
    b.classList.toggle('sel', sameTheme(window.SP_THEME.PRESETS[b.dataset.preset].vars, themeVars));
  }
}
function setThemeColor(key, value) {
  themeVars[key] = value;
  window.SP_THEME.apply(themeVars);
  persistTheme();
  markPresets();
}
function useTheme(vars) {
  themeVars = { ...themeDefaults(), ...vars };
  window.SP_THEME.apply(themeVars);
  persistTheme();
  renderThemeEditor(themeVars);
}
function resetTheme() {
  clearTimeout(themeSaveTimer);
  window.SP_THEME.save(null);
  window.SP_THEME.apply(null);
  syncWindowColors(themeDefaults());
  renderThemeEditor(themeDefaults());
  toast('Cores voltaram ao padrão.');
}

syncWindowColors(currentTheme());   // ao abrir vale o tema da página (o que o Windows guardou pode ser de antes)

function renderThemeEditor(vars) {
  themeVars = { ...vars };
  const presets = $('presetGrid');
  presets.textContent = '';
  for (const [id, preset] of Object.entries(window.SP_THEME.PRESETS)) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'preset';
    b.dataset.preset = id;
    const sw = document.createElement('span');
    sw.className = 'sw';
    for (const k of ['--bg', '--panel-2', '--text', '--accent', '--live']) {
      const i = document.createElement('i');
      i.style.background = preset.vars[k];
      sw.appendChild(i);
    }
    const label = document.createElement('span');
    label.textContent = preset.name;
    b.append(sw, label);
    b.onclick = () => useTheme(preset.vars);
    presets.appendChild(b);
  }
  const grid = $('colorGrid');
  grid.textContent = '';
  for (const [key, labelText] of window.SP_THEME.KEYS) {
    const row = document.createElement('label');
    row.className = 'color-row';
    const label = document.createElement('span');
    label.textContent = labelText;
    const color = document.createElement('input');
    color.type = 'color';
    color.value = themeVars[key];
    const hex = document.createElement('input');
    hex.type = 'text';
    hex.className = 'hex';
    hex.maxLength = 7;
    hex.spellcheck = false;
    hex.value = themeVars[key];
    color.addEventListener('input', () => {
      hex.value = color.value;
      setThemeColor(key, color.value);
    });
    hex.addEventListener('change', () => {
      let v = hex.value.trim();
      if (!v.startsWith('#')) v = '#' + v;
      if (window.SP_THEME.isHex(v)) {
        v = v.toLowerCase();
        color.value = v;
        hex.value = v;
        setThemeColor(key, v);
      } else {
        hex.value = themeVars[key];
      }
    });
    row.append(label, color, hex);
    grid.appendChild(row);
  }
  markPresets();
}

for (const b of document.querySelectorAll('[data-settings]')) b.onclick = () => openSettings();
for (const b of document.querySelectorAll('.set-tab')) b.onclick = () => showSettingsTab(b.dataset.tab);
$('setClose').onclick = closeSettings;
$('settings').addEventListener('mousedown', (e) => { if (e.target === $('settings')) closeSettings(); });   // clique fora fecha
$('setName').addEventListener('change', applyName);
$('setName').addEventListener('keydown', (e) => { if (e.key === 'Enter') e.target.blur(); });
$('setQuality').addEventListener('change', (e) => store('tav-quality', e.target.value));
$('setEncoder').addEventListener('change', markEncoderApply);
$('setEncoderApply').onclick = applyEncoder;
$('setAudio').addEventListener('change', (e) => store('tav-audio', e.target.checked ? '1' : '0'));
$('setWatchMuted').addEventListener('change', (e) => { store('tav-watch-muted', e.target.checked ? '1' : '0'); renderStage(); });
$('netTestBtn').onclick = testConnection;
$('setLinkPreview').addEventListener('change', (e) => {
  store('tav-link-preview', e.target.checked ? '1' : '0');
  renderMessages();
});
$('setSfxVol').addEventListener('input', (e) => {
  sfxVolume = Number(e.target.value) / 100;
  store('tav-sfx-vol', String(e.target.value));
  $('setSfxVolText').textContent = e.target.value + '%';
});
$('setSfxVol').addEventListener('change', () => sfx('join'));
$('setSfxTest').onclick = () => sfx('live');
$('setAutoStart').addEventListener('change', (e) => changeAutoStart({ openAtLogin: e.target.checked }));
$('setMinimized').addEventListener('change', (e) => changeAutoStart({ startMinimized: e.target.checked }));
$('setGpuCapture').addEventListener('change', async (e) => {
  try { renderGpuCapture(await window.tav.settingsSet({ gpuCapture: e.target.checked })); } catch { e.target.checked = !e.target.checked; }
});
$('themeReset').onclick = resetTheme;
$('checkUpdateBtn').onclick = checkUpdateNow;
$('openReleases').onclick = () => { if (IS_APP && window.tav.openReleases) window.tav.openReleases(); };

// ---------------- eventos da página ----------------
if (!IS_APP) {
  $('setAudioNote').textContent = 'Na janela que abrir, ative “Compartilhar áudio” (Tela inteira ou Guia). O microfone nunca vai junto.';
}

// Versão e aviso de "atualização pronta" (baixada em segundo plano com o app aberto).
if (IS_APP) {
  window.tav.version().then((v) => { $('appVersion').textContent = 'ScreenPLAY v' + v; }).catch(() => {});
  window.tav.onUpdateReady((v) => {
    $('updateText').textContent = `Versão ${v} pronta!`;
    $('updateBar').classList.remove('hidden');
  });
}
$('updateBtn').onclick = async () => {
  if (!(await bigAskStop('Reiniciar para atualizar?', 'Reiniciar mesmo assim'))) return;
  if (S.peer || S.group) leaveRoom();
  goOffline(1000).then(() => window.tav.restartToUpdate());
};
$('updateLater').onclick = () => {
  $('updateBar').classList.add('hidden');
  toast('Tudo bem — a atualização instala sozinha quando você fechar o ScreenPLAY.');
};

window.addEventListener('pagehide', () => {
  stopHosting();
  try { if (S.peer) S.peer.destroy(); } catch {}
  bigStop();
});

// Abre pela conta: se já entrou antes, vai direto pra tela inicial.
startAccount();
