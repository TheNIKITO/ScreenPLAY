// Só o áudio com gente na 2.1.0 (Electron): assistindo, e cuidando da sala.
import { Quarto, electron, ok, testa, sala, sleep, programa } from './kit.mjs';
await testa('só o áudio e a 2.1.0', async () => {
  const p = programa('toca', ['90']), h = await new Promise((k) => p.stdout.on('data', (d) => k(String(d).trim()))), s = sala();
  const ana = await electron('Ana', 'ua', s, 9650); await ana.entra(); const bia = new Quarto(s, 'ub', 'Bia'); await bia.ate((x) => x.dentro && x.gente.length === 2, 25000); const caio = new Quarto(s, 'uc', 'Caio', { SP_OUVE: '1' }); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000);
  bia.cmd(`audio ${h}`); await bia.ate((x) => x.minha, 9000); await ana.assiste('Bia'); await ana.ate(`(() => { const t = [...S.tiles.values()][0]; return !!(t && t.call); })()`); await sleep(4000);
  const v = (await ana.video('Bia'))[0]; ok('a 2.1.0 vê o cartão', v?.w === 1280 && v?.h === 720, v);
  const nivel = await ana.ev(`(async () => { const l = [], t = [...S.tiles.values()][0]; for (const x of (await t.call.peerConnection.getStats()).values()) if (x.type === 'inbound-rtp' && x.kind === 'audio') l.push({ p: x.packetsReceived, perdidos: x.packetsLost, e: x.totalAudioEnergy, d: x.totalSamplesDuration }); return l; })()`);
  ok('a 2.1.0 recebe o som', nivel[0]?.p > 100 && nivel[0].e > 0, nivel);
  await caio.ate((x) => x.gente.find((g) => g.nome === 'Bia').tx); caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000); await sleep(2000); const som = (await caio.numeros()).vendo[0].som; ok('com a 2.1.0 cuidando da sala, chega para todos', som.pico > 0.0015, som);
  bia.cmd('para'); await ana.ate('!S.tiles.size'); ok('parou nos dois', true);
}, 75000);
