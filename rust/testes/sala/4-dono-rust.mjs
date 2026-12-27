// O Rust cria a sala; duas cópias em Electron entram; som e imagem nos dois sentidos; o Rust sai e um Electron assume.
import { Quarto, electron, ok, testa, sala, sleep, movimento } from './kit.mjs';
await testa('dono Rust', async () => {
  const s = sala();
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' });
  const [ana, duda] = await Promise.all([electron('Ana', 'ua', s, 9620), electron('Duda', 'ud', s, 9630)]);
  await bia.ate((x) => x.dentro && x.dono === x.eu, 20000, 'Bia criou');
  await ana.entra(); await duda.entra(); await bia.ate((x) => x.gente.length === 3);
  ok('lista igual para todos', bia.gente().join() === 'Bia,Ana,Duda' && await ana.gente() === 'Bia,Ana,Duda', [bia.gente().join(), await duda.gente()]);
  movimento(40);
  bia.cmd('transmite 0 1080 60 som'); await Promise.all([ana.assiste('Bia'), duda.assiste('Bia')]);
  await bia.ate((x) => x.minha.vendo.length === 2, 15000, 'as duas vendo a Bia');
  await sleep(2500); const a0 = [await ana.video('Bia'), await duda.video('Bia')], t0 = Date.now(); await sleep(5000);
  const a1 = [await ana.video('Bia'), await duda.video('Bia')], sec = (Date.now() - t0) / 1000;
  ok('as duas veem 60 quadros', a1.every((x, i) => (x[0].dec - a0[i][0].dec) / sec > 50), a1.map((x, i) => `${x[0].w}x${x[0].h} ${((x[0].dec - a0[i][0].dec) / sec).toFixed(1)} q/s travadas ${x[0].trava - a0[i][0].trava} ${x[0].formato} ${x[0].com}`));
  const n = await bia.numeros(); ok('um codificador só para as duas', n.saindo.para.every((p) => p.camadas.join() === 'Hevc'), n.saindo.para);
  const som = await ana.ev(`(async () => { const t = [...S.tiles.values()][0]; for (const x of (await t.call.peerConnection.getStats()).values()) if (x.type === 'inbound-rtp' && x.kind === 'audio') return { pacotes: x.packetsReceived, perdidos: x.packetsLost, remendos: x.concealedSamples, total: x.totalSamplesReceived }; })()`);
  ok('som do PC chega no Electron', som && som.pacotes > 200 && bia.s.minha.som === 'system', som);
  // Electron transmite com som para o dono em Rust.
  await ana.transmite({ som: true }); await bia.ate((x) => x.gente[1].tx); bia.cmd('assiste Ana'); await bia.ate((x) => x.vendo[0].telas[0] && x.vendo[0].telas[0].tamanho, 15000, 'tela da Ana');
  await sleep(3000); const v = (await bia.numeros()).vendo[0]; ok('Rust vê e ouve o Electron', v.telas[0].mostrados > 40 && (!bia.s.gente[1].som || v.som && v.som.pacotes > 100), v);
  await ana.ev('stopShare(); true'); await bia.ate((x) => !x.gente[1].tx && !x.vendo.length); ok('Electron parou', bia.avisos().at(-1) === 'Ana parou de transmitir', bia.avisos());
  // Mudei o nick no meio.
  bia.cmd('nick Beatriz'); await duda.ate(`[...S.view.values()].some((p) => p.name === 'Beatriz')`, 5000, 'nick novo'); ok('nick novo do dono', true, await duda.gente());
  // O dono (Rust) sai: a Ana (Electron) assume.
  const t1 = Date.now(); const fim = await bia.pede('sai', 'saiu');
  await duda.ate(`S.view.size === 2 && S.roomConn && S.roomConn.open && S.tiles.size === 0`, 25000, 'Duda na sala nova');
  ok('Electron assumiu a sala do Rust', await duda.gente() === 'Ana,Duda', `${Date.now() - t1} ms; ${await duda.gente()}; Rust saiu em ${fim.ms} ms e publicou ${JSON.stringify(fim.publicado)}`);
  const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000, 'Caio dentro'); ok('Rust entra na sala que voltou para o Electron', caio.gente().join() === 'Ana,Duda,Caio', caio.gente().join());
}, 100000);
