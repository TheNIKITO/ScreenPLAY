// Controla uma janela de teste do app em Rust (SP_CTRL): clicar pelo nome, escrever, fotografar.
import { spawn, spawnSync } from 'node:child_process';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const here = path.dirname(fileURLToPath(import.meta.url));
export const EXE = process.env.SP_EXE_RUST || path.join(here, '..', 'target', 'debug', 'screenplay-rust.exe');
export const espera = (ms) => new Promise((r) => setTimeout(r, ms));

export class Janela {
  // conta = e-mail de uma conta do servidor de mentira. A janela fica fora da tela e muda.
  static async abre({ porta, contas, banco, dados, conta, env = {}, log = null }) {
    const j = new Janela();
    j.p = spawn(EXE, [], { env: { ...process.env, TAV_HIDDEN: '1', SP_CTRL: String(porta), SP_LOG: '1', SP_FALSO: `127.0.0.1:${contas}:${banco}`, SP_DADOS: dados, SP_ENTRA: `${conta}|segredo1`, ...env }, stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true });
    j.log = []; j.p.stderr.on('data', (d) => { j.log.push(String(d)); if (log) process.stdout.write(String(d).replace(/^(?=.)/gm, `   [${log}] `)); });
    j.p.on('exit', (c) => { j.saiu = c ?? -1; });
    for (let i = 0; i < 150 && !j.s; i++) { await espera(100); j.s = await new Promise((ok) => { const s = net.connect(porta, '127.0.0.1', () => ok(s)); s.on('error', () => ok(null)); }); }
    if (!j.s) throw new Error('a janela em Rust não abriu');
    j.fila = []; let resto = '';
    j.s.setEncoding('utf8'); j.s.on('data', (d) => { const l = (resto + d).split('\n'); resto = l.pop(); for (const x of l) j.fila.shift()?.(JSON.parse(x)); }); j.s.on('error', () => {});
    await j.pede({ cmd: 'focus' });
    return j;
  }
  pede(o) { return new Promise((ok, no) => { const t = setTimeout(() => { if (process.env.SP_PILHA) console.log(spawnSync('python', [path.join(here, 'apoio', 'pilha.py'), String(this.p.pid)], { encoding: 'utf8', env: { ...process.env, PYTHONIOENCODING: 'utf-8' } }).stdout); no(new Error(`a janela não respondeu a ${JSON.stringify(o)}`)); }, process.env.SP_PILHA ? 8000 : 25000); this.fila.push((r) => { clearTimeout(t); ok(r); }); this.s.write(`${JSON.stringify(o)}\n`); }); }
  async nomes() { return (await this.pede({ cmd: 'dump' })).map((x) => x[0]); }
  async tem(l) { return (await this.nomes()).some((x) => (l instanceof RegExp ? l.test(x) : x === l)); }
  async ate(l, ms = 15000, sumir = false) { const fim = Date.now() + ms; while (Date.now() < fim) { if ((await this.tem(l)) !== sumir) return true; await espera(120); } throw new Error(`${sumir ? 'não sumiu' : 'não apareceu'} na janela em Rust: ${l} — tem: ${(await this.nomes()).join(' | ').slice(0, 900)}`); }
  async clica(l, extra = {}) {
    await this.ate(l);
    const r = await this.pede(l instanceof RegExp ? { cmd: 'click', label: (await this.nomes()).find((x) => l.test(x)), ...extra } : { cmd: 'click', label: l, ...extra });
    if (r.erro) throw new Error(r.erro); await espera(80); return r;
  }
  async escreve(t) { await this.pede({ cmd: 'key', vk: 0x41, ctrl: true }); await this.pede({ cmd: 'text', text: t }); }
  // ---- caminhos prontos ----
  async entra(sala = 'Sala') {   // enquanto conecta, só existe o "Transmitir" desligado da coluna
    await this.clica(sala); const fim = Date.now() + 30000;
    while (Date.now() < fim) { if ((await this.pede({ cmd: 'dump' })).some((x) => x[0] === 'Transmitir' && x[2] < 200)) return; await espera(100); } throw new Error('não entrou na sala');
  }
  // fonte: qual cartão do seletor (padrão: o monitor principal ou o único).
  async transmite(fonte = /^Tela (1|inteira) ·/) { await this.clica('Transmitir'); await this.ate(fonte); await this.clica(fonte); await this.clica(/^Transmitir/); await this.ate('Parar transmissão', 15000); }
  async assiste(ms = 20000) { await this.clica('Assistir'); await this.ate(/^quadro /, ms); }
  sala() { return this.pede({ cmd: 'sala' }); }
  tecla(vk) { return this.pede({ cmd: 'key', vk }); }
  foto(arq) { return this.pede({ cmd: 'shot', path: arq.replace(/\\/g, '/') }); }
  fecha() { if (this.p && this.saiu === undefined) this.p.kill(); this.s?.destroy(); }
}
