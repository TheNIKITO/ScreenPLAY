// Os primeiros segundos de quem começa a assistir uma imagem pesada (chuvisco): a imagem tem de aparecer logo e andar lisa,
// e quem já estava assistindo não pode sentir.
import { Quarto, ok, testa, sala, sleep, programa } from './kit.mjs';
await testa('começo', async () => {
  const s = sala(), j = programa('janela', ['60', '1920', '1080']); let h = ''; j.stdout.on('data', (d) => h += d); j.stdin.write('chuvisco\n');
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }); await bia.ate((x) => x.dentro, 20000);
  const caio = new Quarto(s, 'uc', 'Caio'), duda = new Quarto(s, 'ud', 'Duda'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000); await duda.ate((x) => x.dentro && x.gente.length === 3, 25000);
  bia.cmd(`transmite j${h.trim()} 1080 60`); await caio.ate((x) => x.gente[0].tx, 9000);
  const passo = async (q) => { const n = (await q.numeros()).vendo[0]; return n && n.telas ? n.telas[0] : { mostrados: 0, atrasados: 0, abertos: 0, mbytes: 0, completos_pedidos: 0, folga_ms: 0 }; };
  const mede = async (quem, n) => { const l = []; let a = await Promise.all(quem.map(passo)), t = Date.now(); for (let i = 0; i < n; i++) { await sleep(500); const b = await Promise.all(quem.map(passo)), d = (Date.now() - t) / 1000; t = Date.now(); const p = (await bia.numeros()).saindo.para;
    l.push(quem.map((q, k) => ({ qs: Math.round((b[k].mostrados - a[k].mostrados) / d), pulos: b[k].atrasados - a[k].atrasados }))); console.log('     ' + quem.map((q, k) => `${q.nome} ${l.at(-1)[k].qs} q/s ${((b[k].mbytes - a[k].mbytes) * 8 / d).toFixed(1)} Mbps pulos ${l.at(-1)[k].pulos} folga ${b[k].folga_ms.toFixed(0)} pedidos ${b[k].completos_pedidos}`).join(' · ') + ' | ' + p.map((x) => `${x.quem} ${x.mbps.toFixed(0)} ${x.lenta ? 'lenta' : 'normal'}`).join(', ')); a = b; } return l; };
  const t0 = Date.now(); caio.cmd('assiste Bia'); const t = await caio.ate((x) => x.vendo[0].telas[0].tamanho, 9000, 'imagem'); console.log(`     primeira imagem em ${Date.now() - t0} ms`);
  const c = await mede([caio], 10);
  ok('começo liso', c.slice(1).every((x) => x[0].qs >= 45), `primeira imagem em ${t} ms; ${c.map((x) => x[0].qs)}`);
  const t1 = Date.now(); duda.cmd('assiste Bia'); await duda.ate((x) => x.vendo[0].telas[0].tamanho, 9000, 'imagem na Duda'); const td = Date.now() - t1;
  const d = await mede([duda, caio], 10);
  ok('quem chega depois: imagem logo e sem parar', td < 2500 && d.slice(1).every((x) => x[0].qs >= 24) && d.at(-1)[0].qs > 50, `primeira imagem em ${td} ms; ${d.map((x) => x[0].qs)}`);
  ok('quem já assistia não sente', d.every((x) => x[1].qs >= 50), `${d.map((x) => x[1].qs)}`);
}, 55000);
