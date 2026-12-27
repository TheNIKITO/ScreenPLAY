// Uma pessoa com internet bem pior que a outra: ela vai para a camada lenta e ninguém mais perde qualidade. Depois a internet melhora e ela volta.
import { Quarto, electron, ok, testa, sala, sleep, programa } from './kit.mjs';
const limite = Number(process.argv[2] || 4) * 1e6;
await testa('camada lenta', async () => {
  const s = sala(), j = programa('janela', ['110', '1920', '1080']); let h = ''; j.stdout.on('data', (d) => h += d); j.stdin.write('chuvisco\n');
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }), ana = await electron('Ana', 'ua', s, 9620);
  // O limite só vale para ligações criadas com ele já ligado: começa altíssimo.
  const rede = (bps, latency, fila) => ana.p.send('Network.emulateNetworkConditions', { offline: false, latency, downloadThroughput: bps / 8, uploadThroughput: 1e9 / 8, packetLoss: 0, packetQueueLength: fila, packetReordering: false });
  await ana.p.send('Network.enable'); await rede(1e9, 0, 5000);
  await bia.ate((x) => x.dentro, 20000); await ana.entra(); const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000);
  bia.cmd(`transmite j${h.trim()} 1080 60`); await bia.ate((x) => x.minha, 9000); caio.cmd('assiste Bia'); await ana.assiste('Bia');
  await bia.ate((x) => x.minha.vendo.length === 2, 15000, 'as duas vendo');
  const mede = async (rot, seg = 1) => { const a0 = (await ana.video('Bia'))[0], c0 = (await caio.numeros()).vendo[0].telas[0], t0 = Date.now(); await sleep(seg * 1000); const a1 = (await ana.video('Bia'))[0], c1 = (await caio.numeros()).vendo[0].telas[0], q = (Date.now() - t0) / 1000, n = (await bia.numeros()).saindo.para;
    const r = { ana: { qs: (a1.dec - a0.dec) / q, mbps: (a1.by - a0.by) * 8 / q / 1e6, travas: a1.trava - a0.trava, pli: a1.pli, perdidos: a1.perdidos - a0.perdidos }, caio: { qs: (c1.mostrados - c0.mostrados) / q, mbps: (c1.mbytes - c0.mbytes) * 8 / q, pedidos: c1.completos_pedidos }, para: n };
    const x = (n) => { const p = r.para.find((p) => p.quem === n); return p ? `${p.mbps.toFixed(1)} Mbps ${p.lenta ? 'LENTA' : 'normal'}` : 'sem ligação'; };
    console.log(`     ${rot}: Ana ${r.ana.qs.toFixed(0)} q/s ${r.ana.mbps.toFixed(1)} Mbps travas ${r.ana.travas} perdidos ${r.ana.perdidos} [${x('Ana')}] · Caio ${r.caio.qs.toFixed(0)} q/s ${r.caio.mbps.toFixed(1)} Mbps [${x('Caio')}]`); return r; };
  for (let i = 0; i < 6; i++) await mede('livre ' + (i + 1));
  await rede(limite, 15, 100);
  for (let i = 0; i < 12; i++) await mede(`limite ${limite / 1e6} Mbps, ${i + 1} s`);
  const m = await mede('limitada, firme', 6);
  ok('Ana foi para a camada lenta', m.para.find((p) => p.quem === 'Ana').lenta, m.ana);
  ok('Ana recebe imagem contínua dentro da internet dela', m.ana.qs > 24 && m.ana.mbps < limite / 1e6 && m.ana.travas <= 1, m.ana);
  ok('Caio não perdeu nada', m.caio.qs > 50 && m.caio.mbps > 12, m.caio);
  await rede(1e9, 0, 5000);
  for (let i = 0; i < 14; i++) { const r = await mede(`livre de novo ${i + 1}`); if (!r.para.find((p) => p.quem === 'Ana').lenta) break; }
  const f = await mede('no fim', 4); ok('Ana voltou para a camada normal', !f.para.find((p) => p.quem === 'Ana').lenta && f.ana.qs > 50, f.ana);
}, 100000);
