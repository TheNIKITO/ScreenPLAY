// Ajuda dos testes: sobe o servidor de mentira, roda o exemplo em Rust e fala com os controles.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
export const here = path.dirname(fileURLToPath(import.meta.url));
export const exe = path.join(here, '..', 'target', 'debug', 'examples', 'banco.exe');
export const espera = (ms) => new Promise((r) => setTimeout(r, ms));
export async function servidor(A, D, env = {}) {
  const srv = spawn(process.execPath, [path.join(here, 'falso.mjs'), A, D], { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, ...env } });
  await new Promise((ok, no) => { srv.stdout.once('data', ok); srv.once('exit', () => no(new Error('servidor não abriu'))); });
  srv.pede = async (p, body) => (await fetch(`http://127.0.0.1:${A}/teste/${p}`, body ? { method: 'POST', body: JSON.stringify(body) } : {})).json();
  srv.env = { ...process.env, SP_FALSO: `127.0.0.1:${A}:${D}` };
  return srv;
}
// A "Bia": o banco em Rust, controlado por aqui.
export class Bia {
  constructor(env, conta) {
    process.on('exit', () => { for (const f of [conta, conta.replace(/\.dat$/, '.novo')]) fs.rmSync(f, { force: true }); });   // não deixa conta de teste para trás
    this.p = spawn(exe, ['bia', conta], { env, stdio: ['pipe', 'pipe', 'inherit'] });
    this.n = 0; this.pedidos = new Map(); this.visto = new Map(); this.quem = [];
    let resto = '';
    this.p.stdout.on('data', (d) => { const l = (resto + d).split('\n'); resto = l.pop(); for (const x of l) if (x.trim()) this.chegou(JSON.parse(x)); });
    this.p.on('exit', (c) => { this.saiu = c; for (const [, no] of this.pedidos.values()) no(new Error(`o Rust fechou (${c})`)); });
  }
  chegou(m) {
    if (m.id !== undefined) { const [ok, no] = this.pedidos.get(m.id); this.pedidos.delete(m.id); if (m.erro) no(Object.assign(new Error(m.erro), { code: m.erro })); else ok(m.ok); return; }
    const x = this.visto.get(m.k) || { n: 0, erros: 0 }; x.n++; if (m.erro) { x.erro = m.erro; x.erros++; } else x.v = m.v; this.visto.set(m.k, x);
    this.quem = this.quem.filter((f) => !f());
  }
  pede(op, args = {}) { return new Promise((ok, no) => { const id = ++this.n; this.pedidos.set(id, [ok, no]); this.p.stdin.write(`${JSON.stringify({ id, op, ...args })}\n`); }); }
  ouve(k, de, args = {}) { this.visto.delete(k); return this.pede('ouve', { k, de, ...args }); }
  v(k) { return (this.visto.get(k) || {}).v; }
  // Espera até o que ela vê em `k` passar na conferência.
  ate(k, ok, ms = 6000) {
    return new Promise((r, no) => {
      const f = () => { const x = this.visto.get(k); let sim = false; try { sim = !!x && !!ok(x.v, x); } catch { /* ainda não */ } if (sim) { clearTimeout(t); r(x.v); } return sim; };
      const t = setTimeout(() => { this.quem = this.quem.filter((g) => g !== f); no(new Error(`Bia não viu a tempo (${k}): ${JSON.stringify(this.visto.get(k)).slice(0, 600)}`)); }, ms);
      if (!f()) this.quem.push(f);
    });
  }
  fecha() { this.p.stdin.end(); this.p.kill(); }
}
export const recusa = async (p) => { try { await p; } catch (e) { return e.code || e.message; } return 'aceitou'; };
// O mesmo para quem usa a biblioteca oficial: guarda o último retrato de cada coisa.
export class Olha {
  constructor() { this.x = new Map(); this.quem = []; }
  em(k) { return (v) => { const o = this.x.get(k) || { n: 0 }; o.n++; o.v = v; this.x.set(k, o); this.quem = this.quem.filter((f) => !f()); }; }
  erro(k) { return (e) => { const o = this.x.get(k) || { n: 0 }; o.erro = e.code; this.x.set(k, o); this.quem = this.quem.filter((f) => !f()); }; }
  v(k) { return (this.x.get(k) || {}).v; }
}
Olha.prototype.ate = Bia.prototype.ate;
Object.defineProperty(Olha.prototype, 'visto', { get() { return this.x; } });
