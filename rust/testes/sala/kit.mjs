// Kit dos testes da sala: pessoas de mentira em Rust (examples/quarto) e cópias invisíveis e mudas da versão em Electron.
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import readline from 'node:readline';
import { launch, kill as fecha, sleep } from '../../../tools/teste/cdp.mjs';
export { sleep, fecha };
const EXE = fileURLToPath(new URL('../../target/debug/examples/', import.meta.url));
const vivos = new Set();
export const res = [];
const inicio = Date.now();
export const ok = (nome, certo, detalhe = '') => { res.push(!!certo); console.log(`${((Date.now() - inicio) / 1000).toFixed(0).padStart(3)}s ${certo ? '  ok ' : 'FALHA'} ${nome}${detalhe !== '' ? ' — ' + (typeof detalhe === 'string' ? detalhe : JSON.stringify(detalhe)) : ''}`); return !!certo; };

/** Uma pessoa em Rust. `env` extra: SP_SEM_HEVC, SP_CREDENCIAL, SP_GRUPO, SP_VAZIA… */
export class Quarto {
  static todos = [];
  constructor(sala, uid, nome, env = {}) {
    this.nome = nome; this.ev = []; this.s = null; this.log = []; this.t0 = Date.now(); this.vivo = true;
    this.p = spawn(EXE + 'quarto.exe', [sala], { windowsHide: true, env: { ...process.env, SP_CONTA: `${uid}.${nome}`, SP_LOG: '1', ...env } });
    vivos.add(this.p); Quarto.todos.push(this);
    readline.createInterface({ input: this.p.stdout }).on('line', (l) => { let v; try { v = JSON.parse(l); } catch { return console.log(`[${nome}] ${l}`); } if (v.ev === 'snap') this.s = v; else this.ev.push(v); (this.todos ||= []).push(v); if (process.env.VE) console.log(`[${nome}]`, l.slice(0, 400)); });
    readline.createInterface({ input: this.p.stderr }).on('line', (l) => { this.log.push(l); if (process.env.VE) console.log(`[${nome}] ${l}`); });
    this.saida = new Promise((r) => this.p.on('exit', (c) => { this.vivo = false; vivos.delete(this.p); if (c && !this.acabou) ok(`${nome} não caiu`, false, `código ${(c >>> 0).toString(16)}; ${this.log.slice(-4).join(' | ')}`); r(c); }));
    this.p.stdin.on('error', () => {});
  }
  cmd(t) { if (t === 'morre') this.acabou = true; this.p.stdin.write(t + '\n'); }
  async ate(f, ms = 15000, nome = String(f)) {
    const t = Date.now();
    for (;;) { let r; try { r = f(this.s, this); } catch {} if (r) return Date.now() - t || 1; if (Date.now() - t > ms) throw new Error(`${this.nome}: não aconteceu: ${nome}\n   último: ${JSON.stringify(this.s)}\n   avisos: ${this.avisos().join(' | ')}\n   ${this.log.slice(-12).join('\n   ')}`); await sleep(20); }
  }
  avisos() { return this.ev.filter((e) => e.ev === 'aviso').map((e) => e.texto); }
  toques() { return this.ev.filter((e) => e.ev === 'toque').map((e) => e.qual); }
  async pede(cmd, ev) { const n = this.ev.length; this.cmd(cmd); await this.ate((_, q) => q.ev.slice(n).some((e) => e.ev === ev), 4000, cmd); return this.ev.slice(n).find((e) => e.ev === ev); }
  numeros() { return this.pede('numeros', 'numeros'); }
  cores(de, i = 0) { return this.pede(`cores ${de} ${i}`, 'cores'); }
  gente() { return this.s ? this.s.gente.map((p) => p.nome) : []; }
  mata() { this.acabou = true; try { this.p.kill(); } catch {} }
}
/** Uma pessoa na versão em Electron (código 2.1.0). Tela falsa do kit (20 quadros por segundo). */
export async function electron(nome, uid, sala, porta, extra) {
  const a = await launch({ profile: 'sala-' + uid, port: porta, uid, nick: nome, room: sala, extra });
  vivos.add(a);
  const p = a.page;
  return {
    a, p, nome, ev: (x) => p.eval(x), ate: (x, ms = 20000, n) => p.until(x, ms, `${nome} (Electron): ${n || x}`),
    entra: async () => { await p.eval(`joinStream('gteste', { id: '${sala}', name: 'Sala' }); true`); await p.until('S.entered', 45000, nome + ' na sala'); },
    pid: (n) => p.eval(`([...S.view].find(([, p]) => p.name === ${JSON.stringify(n)}) || [''])[0]`),
    gente: () => p.eval(`[...S.view.values()].map((p) => p.name).join(',')`),
    assiste: async (n) => { await p.until(`[...S.view.values()].some((p) => p.name === ${JSON.stringify(n)} && p.sharing)`, 15000, `${nome} vê ${n} transmitindo`); await p.eval(`watch([...S.view].find(([, p]) => p.name === ${JSON.stringify(n)})[0]); true`); },
    transmite: async ({ todos = false, q = '1080-60', som = false } = {}) => {
      await p.eval(`store('tav-quality', '${q}'); store('tav-encoder', 'gpu'); store('tav-audio', '${som ? 1 : 0}'); store('tav-pick-kind', 'screen'); store('tav-pick-all', '${todos ? 1 : 0}'); startShare(); true`);
      await p.until(`picker && picker.picked.length && !$('pickGo').disabled`, 15000, 'seletor');
      await p.send('Runtime.evaluate', { expression: `$('pickGo').click()`, userGesture: true });
      await p.until('S.localStream', 15000, nome + ' transmitindo');
    },
    /** Números do vídeo que chega de `n`: um por monitor. */
    video: (n) => p.eval(`(async () => { const id = [...S.view].find(([, p]) => p.name === ${JSON.stringify(n)})[0], t = S.tiles.get(id); if (!t || !t.call) return []; const l = []; for (const x of (await t.call.peerConnection.getStats()).values()) if (x.type === 'inbound-rtp' && x.kind === 'video') l.push({ mid: x.mid, dec: x.framesDecoded, w: x.frameWidth, h: x.frameHeight, trava: x.freezeCount, perdidos: x.packetsLost, by: x.bytesReceived, pli: x.pliCount, formato: ((await t.call.peerConnection.getStats()).get(x.codecId) || {}).mimeType, com: x.decoderImplementation }); return l.sort((a, b) => a.mid - b.mid); })()`),
    /** As cores no meio de cada casa de uma grade 3x2 do vídeo `i` que chega de `n`. */
    cores: (n, i = 0) => p.eval(`(async () => { const id = [...S.view].find(([, p]) => p.name === ${JSON.stringify(n)})[0], t = S.tiles.get(id); const tr = t.call.peerConnection.getReceivers().map((r) => r.track).filter((x) => x.kind === 'video')[${i}];
      const rd = new MediaStreamTrackProcessor({ track: tr }).readable.getReader(); const { value: f } = await rd.read(); const c = new OffscreenCanvas(f.displayWidth, f.displayHeight), x = c.getContext('2d'); x.drawImage(f, 0, 0);
      const o = [0,1,2,3,4,5].map((i) => [...x.getImageData(c.width * ((i % 3) + .5) / 3, c.height * ((i / 3 | 0) + .5) / 2, 1, 1).data].slice(0, 3)); f.close(); rd.cancel(); return o; })()`),
    fecha: () => { fecha(a); vivos.delete(a); },
  };
}
export function limpa() { for (const q of Quarto.todos) q.acabou = true; for (const v of vivos) { if (v.page) fecha(v); else try { v.kill(); } catch {} } vivos.clear(); }
/** Corre o teste com prazo; no fim fecha tudo que ele abriu. */
export async function testa(nome, f, prazo = 58000) {
  const t = Date.now(), fim = (c) => { limpa(); console.log(`${nome}: ${res.filter(Boolean).length}/${res.length} certos em ${((Date.now() - t) / 1000).toFixed(0)} s`); process.exit(c); };
  const alarme = setTimeout(() => { console.log('PRAZO'); fim(1); }, prazo);
  try { await f(); } catch (e) { ok('sem erro no meio', false, e.message); }
  clearTimeout(alarme); fim(res.every(Boolean) ? 0 : 1);
}
export const sala = () => 'rs' + Date.now() + Math.floor(Math.random() * 1000);
/** Diferença máxima entre as cores que chegaram e as da janela de teste. */
export const CORES = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255], [128, 128, 128], [200, 60, 20]];
export const erroCor = (l) => l && l.length === 6 ? Math.max(...l.flatMap((c, i) => c.map((v, k) => Math.abs(v - CORES[i][k])))) : 999;
export function programa(nome, args) { const p = spawn(EXE + nome + '.exe', args, { windowsHide: true }); vivos.add(p); p.on('exit', () => vivos.delete(p)); return p; }
/** Movimento invisível em cada monitor, para a captura ter imagem nova o tempo todo. */
export function movimento(seg) { const p = spawn(fileURLToPath(new URL('../apoio/ponto3.exe', import.meta.url)), [String(seg)], { windowsHide: true, stdio: 'ignore' }); vivos.add(p); p.on('exit', () => vivos.delete(p)); return p; }
