// Teste 7: 1 GB inteiro de um PC para o outro, com quem baixa fechando o app no meio.
import { launch, kill, sleep } from './cdp.mjs';
import { MB, anexa, baixado, cartao, clica, conversa, cria, leva, retrato, sha, zera } from './arquivos.mjs';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const N = Number(process.env.SP_N) || 0;
const dir = path.join(os.tmpdir(), 'screenplay-teste7' + (N || ''));
const rec = path.join(dir, 'recebidos');
fs.rmSync(dir, { recursive: true, force: true });
fs.mkdirSync(rec, { recursive: true });
process.env.TAV_SAVE_DIR = rec;
zera('ea', 'eb');
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };
const mem = (p) => p.eval(`performance.memory ? Math.round(performance.memory.usedJSHeapSize / 1048576) : 0`);

let A, B;
const bia = () => launch({ profile: 'eb', port: 9312, uid: 'ub', nick: 'Bia', room: 'x' });
try {
  const original = path.join(dir, 'filme.mkv');
  const h = cria(original, 1024 * MB);
  [A, B] = await Promise.all([launch({ profile: 'ea', port: 9311, uid: 'ua', nick: 'Ana', room: 'x' }), bia()]);
  const a = A.page;
  let b = B.page;
  await Promise.all([conversa(a), conversa(b)]);
  await anexa(a, [original]);
  await a.until('tray.length === 1', 8000, 'na bandeja');
  const t0 = Date.now();
  await a.eval(`sendChat(); true`);
  await a.until('!sendingChat && !tray.length', 40000, 'mandou');
  ok('1 GB pronto para mandar', (Date.now() - t0) < 20000, `${((Date.now() - t0) / 1000).toFixed(1)} s para conferir o arquivo`);
  await leva(a, b);
  await b.until(`document.querySelector('.mfile.big')`, 8000, 'Bia recebeu');
  const t1 = Date.now();
  await clica(b, 'filme.mkv');
  await b.until(`[...BIG.downs.values()].some((d) => d.got > ${400 * MB})`, 60000, '40%');
  const meio = await cartao(b, 'filme.mkv');
  const v = (Date.now() - t1) / 1000;
  const memoria = [await mem(a), await mem(b)];
  kill(B);   // o PC de quem baixa "caiu" no meio
  await sleep(1500);
  B = await bia();
  b = B.page;
  await conversa(b);
  const volta = await b.eval(`[...BIG.downs.values()].map((d) => ({ got: d.got, s: d.state }))[0]`);
  ok('quem baixa caiu e reabriu: lembra o que já tinha', volta && volta.got > 300 * MB, volta && `${Math.round(volta.got / MB)} MB guardados; antes: ${meio.texto}`);
  await b.until(baixado(b, 'filme.mkv'), 80000, 'terminou');
  ok('1 GB chega idêntico ao original', sha(path.join(rec, 'filme.mkv')) === h, `400 MB em ${v.toFixed(1)} s (${Math.round(400 * 8.39 / v)} Mbps neste PC)`);
  ok('não acumula o arquivo na memória', Math.max(...memoria) < 250, `Ana ${memoria[0]} MB, Bia ${memoria[1]} MB`);
  ok('não sobra pedaço', fs.readdirSync(rec).join() === 'filme.mkv');
} catch (err) {
  ok('sem erro no meio', false, err.message);
  for (const x of [A, B]) if (x) console.log('   ', await retrato(x.page));
} finally {
  kill(A);
  kill(B);
  await sleep(700);
  fs.rmSync(dir, { recursive: true, force: true });
}
const bad = results.filter((r) => r.startsWith('FALHOU')).length;
console.log(`\n${results.length - bad} de ${results.length} passaram`);
process.exit(bad ? 1 : 0);
