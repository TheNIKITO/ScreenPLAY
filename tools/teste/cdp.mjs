// Kit de teste do ScreenPLAY: abre cópias de desenvolvimento em segundo plano, com conta falsa
// (SPAuth falso injetado pelo CDP — nada do Firebase de verdade) e câmera/microfone falsos.
import { spawn, execSync } from 'node:child_process';
import path from 'node:path';

export const REPO = 'C:/Users/nicks/ScreenPLAY';
const ELECTRON = path.join(REPO, 'node_modules/electron/dist/electron.exe');
// SP_EXE=dist/win-unpacked/ScreenPLAY.exe: testa o app já empacotado em vez do código.
const EXE = process.env.SP_EXE;
// SP_N=1, 2…: outra dupla de cópias (perfil e portas próprios), para rodar dois testes ao mesmo tempo.
const N = Number(process.env.SP_N) || 0;
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export function mockScript({ uid, nick, room }) {
  return `(() => {
  const ME = { uid: ${JSON.stringify(uid)}, email: '', nick: ${JSON.stringify(nick)}, nickKey: ${JSON.stringify(nick.toLowerCase())} };
  const group = { id: 'gteste', name: 'Teste Câmera', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH',
    memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: Date.now() };
  const channels = [{ id: 'txt-teste', name: 'geral', type: 'text', pos: 1 }, { id: ${JSON.stringify(room)}, name: 'Sala', type: 'stream', pos: 2 }];
  const listeners = new Set();
  const noop = () => {};
  const ok = async () => {};
  const later = (fn) => { setTimeout(fn, 0); return noop; };
  const mock = {
    groups: {
      watchGroups: (cb) => later(() => cb([group])), watchChannels: (gid, cb) => later(() => cb(channels)),
      watchRooms: (gid, cb) => later(() => cb({})), setRoom: ok, isMember: async () => true, syncMemberName: ok,
      createGroup: ok, joinGroup: ok, leaveGroup: ok, deleteGroup: ok, updateGroup: ok, newInvite: ok,
      createChannel: ok, renameChannel: ok, deleteChannel: ok,
    },
    chat: { chunkBytes: 540000, reactions: ['😂','🔥','👍','😮','❤️','😢','🎉','👀'],
      watch: (t, cb) => later(() => cb([], false)), older: async () => ({ list: [], more: false }),
      send: ok, remove: ok, react: ok, upload: ok, download: ok },
    dms: { idFor: (a, b) => [a, b].sort().join('_'), watch: (cb) => later(() => cb([])), ensure: async () => 'x', markRead: ok },
    pings: { watch: (cb) => later(() => cb([])), send: ok, clear: ok },
    init: async () => { setTimeout(() => { for (const cb of listeners) cb(ME); }, 0); return ME; },
    onChange(cb) { listeners.add(cb); return () => listeners.delete(cb); },
    profile: () => ME,
    checkNick: (r) => ({ nick: r, key: String(r).toLowerCase() }),
    nickAvailable: async () => true,
    signIn: ok, signUp: ok, setNick: async () => ME, resetPassword: ok, signOut: ok,
    idToken: async () => 'mock.' + ME.uid + '.' + encodeURIComponent(ME.nick),
    verifyToken: async (t) => { const m = /^mock\\.([^.]+)\\.(.+)$/.exec(t || ''); return m ? { uid: m[1], name: decodeURIComponent(m[2]) } : null; },
    watchProfile: (uid, cb) => later(() => cb({ photo: '', fx: '' })),
    watchPresence: (uid, cb) => later(() => cb({ on: true, at: Date.now(), st: '', pending: false })),
    setPresence: ok, saveProfile: ok,
  };
  Object.defineProperty(window, 'SPAuth', { get: () => mock, set: () => {}, configurable: false });
})();`;
}

export class Page {
  constructor(ws) {
    this.ws = ws; this.id = 0; this.wait = new Map(); this.events = [];
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.id && this.wait.has(m.id)) { this.wait.get(m.id)(m); this.wait.delete(m.id); }
      else if (m.method) this.events.push(m);
    };
  }
  static async open(wsUrl) {
    const ws = new WebSocket(wsUrl);
    await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
    return new Page(ws);
  }
  send(method, params = {}, timeout = 20000) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((res, rej) => {
      const t = setTimeout(() => { this.wait.delete(id); rej(new Error('timeout ' + method)); }, timeout);
      this.wait.set(id, (m) => { clearTimeout(t); m.error ? rej(new Error(method + ': ' + m.error.message)) : res(m.result); });
    });
  }
  async eval(expr, timeout) {
    const r = await this.send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }, timeout);
    if (r.exceptionDetails) throw new Error('eval: ' + (r.exceptionDetails.exception && r.exceptionDetails.exception.description || r.exceptionDetails.text));
    return r.result.value;
  }
  async until(expr, ms = 20000, label = expr) {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      try { if (await this.eval(expr)) return true; } catch {}
      await sleep(250);
    }
    throw new Error('não aconteceu: ' + label);
  }
  close() { try { this.ws.close(); } catch {} }
}

export async function targets(port) {
  const r = await fetch(`http://127.0.0.1:${port + N * 10}/json/list`);
  return r.json();
}

// Abre uma cópia: TAV_PROFILE separado, invisível (TAV_HIDDEN), popups fora da tela, sem Discord, relé falso.
export async function launch({ profile, port, uid, nick, room, extra = [] }) {
  const env = {
    ...process.env, TAV_PROFILE: profile + (N || ''), TAV_NO_DISCORD: '1', TAV_POP_AT: '-24000,-24000', TAV_HIDDEN: '1', TAV_UPDATE_URL: process.env.TAV_UPDATE_URL || (EXE ? 'http://127.0.0.1:9/' : ''),
    TAV_RELAY_URL: 'http://127.0.0.1:9/',
  };
  delete env.ELECTRON_RUN_AS_NODE;
  const proc = spawn(EXE || ELECTRON, [...(EXE ? [] : ['.']), `--remote-debugging-port=${port + N * 10}`,
    '--use-fake-device-for-media-stream=device-count=2', '--use-fake-ui-for-media-stream', '--mute-audio', ...extra], { cwd: REPO, env, stdio: ['ignore', 'pipe', 'pipe'] });
  const log = [];
  proc.stdout.on('data', (d) => log.push(String(d)));
  proc.stderr.on('data', (d) => log.push(String(d)));
  let page = null;
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try {
      const t = (await targets(port)).find((x) => x.type === 'page' && /index\.html/.test(x.url));
      if (t) page = await Page.open(t.webSocketDebuggerUrl);
    } catch {}
  }
  if (!page) throw new Error('não abriu ' + profile);
  await page.send('Page.enable');
  await page.send('Runtime.enable');
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: mockScript({ uid, nick, room }) });
  await page.send('Page.reload', { ignoreCache: true });
  await sleep(1500);
  await page.until('typeof G !== "undefined" && G.list && G.list.size === 1', 30000, `${profile}: grupo falso carregou`);
  return { proc, page, log, port };
}

export function kill(app) {
  if (!app || !app.proc || app.proc.exitCode !== null) return;
  try { execSync(`taskkill /PID ${app.proc.pid} /T /F`, { stdio: 'ignore' }); } catch {}
}
