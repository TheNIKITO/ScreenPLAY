// Quem pode entrar: credencial falsa, conta de fora do grupo, nome e conta tirados da credencial (e não do que a pessoa diz).
// Depois: trocar de nome, cair sem avisar, sair sem segurar a tela, último a sair. Tudo em Rust.
import { Quarto, ok, testa, sala, sleep } from './kit.mjs';
const NEGADO = 'Não consegui confirmar sua conta. Saia da conta e entre de novo.';
await testa('porta da sala', async () => {
  const s = sala(), ana = new Quarto(s, 'ua', 'Ana', { SP_VAZIA: '1', SP_GRUPO: 'ua,ub,uc' }); await ana.ate((x) => x.dentro && x.dono === x.eu, 20000);
  const fora = async (nome, uid, cred, rot) => { const q = new Quarto(s, uid, nome, cred ? { SP_CREDENCIAL: cred } : {}); const t = await q.ate((_, z) => z.ev.some((e) => e.ev === 'fim'), 25000, 'recusado'); const f = q.ev.find((e) => e.ev === 'fim'); ok(rot, f.motivo === NEGADO, `${t} ms: ${f.motivo}`); q.mata(); };
  await Promise.all([fora('Zeca', 'ux', 'lixo', 'credencial falsa: recusado'), fora('Yuri', 'uy', '', 'conta de fora do grupo: recusado'), fora('Vera', 'ub', 'eyJhbGciOiJub25lIn0.eyJzdWIiOiJ1YiJ9.', 'credencial inventada no formato certo: recusado')]);
  await sleep(300); ok('a sala não viu nenhum deles', ana.gente().join() === 'Ana' && !ana.avisos().length, { gente: ana.gente(), avisos: ana.avisos() });
  // A Bia diz ser uma pessoa e a credencial é de outra: vale a credencial.
  const bia = new Quarto(s, 'uc', 'Impostora', { SP_CREDENCIAL: 'mock.ub.Beatriz' }); await bia.ate((x) => x.dentro && x.gente.length === 2, 25000); await ana.ate((x) => x.gente.length === 2);
  ok('nome e conta vêm da credencial', ana.s.gente[1].nome === 'Beatriz' && ana.s.gente[1].uid === 'ub' && bia.s.gente[1].nome === 'Beatriz', ana.s.gente[1]);
  const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000);
  caio.cmd('nick Carlos'); const t = await ana.ate((x) => x.gente[2].nome === 'Carlos', 5000, 'nome novo na Ana'); await bia.ate((x) => x.gente[2].nome === 'Carlos', 5000); await caio.ate((x) => x.gente[2].nome === 'Carlos', 1000);
  ok('trocar de nome no meio aparece para todos', caio.gente().join() === 'Ana,Beatriz,Carlos' && ana.avisos().length === 2, `${t} ms; ${caio.gente()}`);
  // Cai sem avisar (processo morto).
  const t0 = Date.now(); caio.cmd('morre'); await ana.ate((x) => x.gente.length === 2, 30000, 'Ana tirou o Carlos'); const t1 = Date.now() - t0; await bia.ate((x) => x.gente.length === 2, 3000);
  ok('quem cai sem avisar sai da lista em uns 20 s', t1 > 8000 && t1 < 26000 && ana.avisos().at(-1) === 'Carlos saiu da sala' && ana.toques().at(-1) === 'Leave', `${(t1 / 1000).toFixed(1)} s; ${ana.avisos().at(-1)}`);
  // Sair como a interface faz: solta a sala e segue a vida.
  const d = await bia.pede('solta', 'saiu'), t2 = Date.now(); await ana.ate((x) => x.gente.length === 1, 3000, 'Beatriz saiu'); ok('sair não segura a tela', d.us < 20000, `${d.us} µs; a Ana soube em ${Date.now() - t2} ms`);
  const f = await ana.pede('solta', 'saiu'); await ana.ate((_, q) => q.ev.some((e) => e.ev === 'depois'), 4000); const p = ana.ev.find((e) => e.ev === 'depois').publicado;
  ok('último a sair esvazia a lista do grupo, mesmo soltando', f.us < 20000 && p.at(-1) === '', `${f.us} µs; ${JSON.stringify(p)}`);
}, 90000);
