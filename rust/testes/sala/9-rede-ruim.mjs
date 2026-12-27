// Só Rust: quem assiste perde a internet de várias formas (queda brusca, apagão de 3 s, fila curta, fila longa). O outro não pode sentir.
import { Quarto, ok, testa, sala, sleep, programa } from './kit.mjs';
await testa('rede ruim', async () => {
  const s = sala(), j = programa('janela', ['110', '1920', '1080']); let h = ''; j.stdout.on('data', (d) => h += d); j.stdin.write('chuvisco\n');
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }); await bia.ate((x) => x.dentro, 20000);
  const caio = new Quarto(s, 'uc', 'Caio'), duda = new Quarto(s, 'ud', 'Duda'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000); await duda.ate((x) => x.dentro && x.gente.length === 3, 25000);
  bia.cmd(`transmite j${h.trim()} 1080 60`); await caio.ate((x) => x.gente[0].tx, 9000); caio.cmd('assiste Bia'); duda.cmd('assiste Bia'); await bia.ate((x) => x.minha.vendo.length === 2, 15000);
  const passo = async (q) => { const n = (await q.numeros()).vendo[0]; return n && n.telas ? n.telas[0] : { mostrados: 0, mbytes: 0, completos_pedidos: 0, folga_ms: 0 }; };
  let a = null, t = 0;
  const mede = async (rot, ms) => { a = [await passo(caio), await passo(duda)]; t = Date.now(); await sleep(ms); const b = [await passo(caio), await passo(duda)], d = (Date.now() - t) / 1000, p = (await bia.numeros()).saindo.para, r = [0, 1].map((k) => ({ qs: (b[k].mostrados - a[k].mostrados) / d, mbps: (b[k].mbytes - a[k].mbytes) * 8 / d, pedidos: b[k].completos_pedidos - a[k].completos_pedidos }));
    console.log(`     ${rot}: ` + ['Caio', 'Duda'].map((n, k) => { const x = p.find((y) => y.quem === n); return `${n} ${r[k].qs.toFixed(0)} q/s ${r[k].mbps.toFixed(1)} Mbps pedidos ${r[k].pedidos} folga ${b[k].folga_ms.toFixed(0)} [${x ? x.mbps.toFixed(1) + (x.lenta ? ' LENTA' : ' normal') : 'sem ligação'}]`; }).join(' · ')); return r; };
  await sleep(2500); await mede('normal', 1500);
  const casos = { queda: [['rede 5000 400', 'queda para 5 Mbps, fila de 0,4 s']], longa: [['rede 3000 2000', 'queda para 3 Mbps, fila de 2 s']], curta: [['rede 6000 60', 'queda para 6 Mbps, fila de 60 ms']] };
  for (const [nome, [[cmd, rot]]] of Object.entries(casos).filter(([k]) => !process.argv[2] || process.argv[2] === k)) {
    duda.cmd(cmd); for (let i = 1; i <= 5; i++) await mede(`${rot}, ${i} s`, 1000);
    const r = await mede(`${rot}, firme`, 4000); ok(`${rot}: Duda segue vendo`, r[1].qs > 24, r[1]); ok(`${rot}: Caio não sente`, r[0].qs > 52, r[0]);
    duda.cmd('rede 0'); await sleep(1500);
  }
  if (!process.argv[2] || process.argv[2] === 'apagao') {
    duda.cmd('rede 1 300'); await mede('apagão', 3000); duda.cmd('rede 0'); const t1 = Date.now(), m0 = (await passo(duda)).mostrados; let v = 0; while (Date.now() - t1 < 6000) { await sleep(100); if ((await passo(duda)).mostrados > m0 + 10) { v = Date.now() - t1; break; } }
    ok('depois de 3 s sem internet a imagem volta sozinha', v > 0 && v < 2500, `${v} ms`); const r = await mede('depois do apagão', 3000); ok('e segue lisa', r[1].qs > 24, r[1]);
  }
  console.log(bia.log.filter((l) => /engasgou|foi para|fechou/.test(l)).join('\n'));
}, 100000);
