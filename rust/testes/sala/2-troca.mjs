// Troca de dono só entre pessoas em Rust: saída normal e saída sem aviso (programa morto), com o tempo de cada uma.
import { Quarto, ok, testa, sala, sleep } from './kit.mjs';
await testa('troca de dono', async () => {
  const s = sala(), q = [];
  for (const [u, n] of [['ua', 'Ana'], ['ub', 'Bia'], ['uc', 'Caio'], ['ud', 'Duda']]) { const x = new Quarto(s, u, n, u === 'ua' ? { SP_VAZIA: '1' } : {}); await x.ate((v) => v.dentro && v.gente.length === q.length + 1, 25000, n + ' dentro'); q.push(x); }
  const [ana, bia, caio, duda] = q;
  let t = Date.now(); ana.cmd('sai');
  await bia.ate((x) => x.dono === x.eu && x.gente.length === 3 && x.ok, 15000, 'Bia assumiu'); const a = Date.now() - t;
  await caio.ate((x) => x.gente.length === 3 && x.ok); await duda.ate((x) => x.gente.length === 3 && x.ok);
  ok('saída normal', true, `Bia em ${a} ms, todos em ${Date.now() - t} ms`);
  await sleep(1000);
  ok('ordem mantida', [bia, caio, duda].every((x) => x.gente().join() === 'Bia,Caio,Duda'), duda.s.gente.map((p) => p.nome + p.ordem));
  t = Date.now(); bia.cmd('morre'); await bia.saida;
  await caio.ate((x) => x.rede !== 'Conectado', 30000, 'Caio percebeu'); const p = Date.now() - t;
  await caio.ate((x) => x.dono === x.eu && x.gente.length === 2 && x.ok, 30000, 'Caio assumiu'); const c = Date.now() - t;
  await duda.ate((x) => x.gente.length === 2 && x.ok && x.dono === x.gente[0].pid, 30000, 'Duda voltou');
  ok('dono morto sem aviso', true, `percebeu em ${p} ms, assumiu em ${c} ms, todos em ${Date.now() - t} ms`);
  ok('só um aviso de saída', duda.avisos().filter((x) => x === 'Bia saiu da sala').length === 1, duda.avisos());
  for (const x of [caio, duda]) console.log(x.nome, x.log.filter((l) => /sala|peer/.test(l)));
}, 100000);
