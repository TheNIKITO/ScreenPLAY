// O Rust transmite uma janela com seis cores conhecidas (invisível para quem usa o PC). Confere as cores no Electron e no Rust,
// muda o tamanho no meio, congela a imagem e fecha a janela.
import { Quarto, electron, ok, testa, sala, sleep, programa, erroCor } from './kit.mjs';
await testa('janela', async () => {
  const s = sala(), j = programa('janela', ['80', '960', '540']); let h = ''; j.stdout.on('data', (d) => h += d); j.stderr.on('data', (d) => console.log('janela:', String(d)));
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }), ana = await electron('Ana', 'ua', s, 9620);
  await bia.ate((x) => x.dentro, 20000); await ana.entra(); const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000);
  h = h.trim(); bia.cmd(`transmite j${h} 1080 60 som`); await bia.ate((x) => x.minha && x.minha.telas[0].tamanho, 9000, 'janela capturada');
  ok('som só do programa da janela', bia.s.minha.som === 'app', bia.s.minha.som);
  await ana.assiste('Bia'); caio.cmd('assiste Bia mudo'); await caio.ate((x) => x.vendo[0].telas[0].tamanho, 15000, 'imagem no Caio');
  await ana.ate(`(() => { const t = [...S.tiles.values()][0]; return !!(t && t.call); })()`); await sleep(3000);
  const v = (await ana.video('Bia'))[0]; ok('tamanho da janela no Electron', v.w === 960 && v.h === 540, `${v.w}x${v.h} ${v.formato}`);
  let c = await ana.cores('Bia'); ok('cores no Electron', erroCor(c) <= 6, `erro ${erroCor(c)}: ${JSON.stringify(c)}`);
  c = (await caio.cores('Bia')).cores; ok('cores no Rust', erroCor(c) <= 6, `erro ${erroCor(c)}: ${JSON.stringify(c)}`);
  c = (await bia.cores('eu')).cores; ok('cores na prévia', erroCor(c) <= 6, `erro ${erroCor(c)}: ${JSON.stringify(c)}`);
  j.stdin.write('tamanho 1280 800\n'); await caio.ate((x) => x.vendo[0].telas[0].tamanho[0] === 1280, 8000, 'tamanho novo no Caio');
  await ana.ate(`(async () => { const t = [...S.tiles.values()][0]; for (const x of (await t.call.peerConnection.getStats()).values()) if (x.type === 'inbound-rtp' && x.kind === 'video') return x.frameWidth === 1280 && x.frameHeight === 800; })()`, 8000, 'tamanho novo na Ana'); await sleep(500);
  c = await ana.cores('Bia'); ok('cores depois de mudar de tamanho', erroCor(c) <= 6, `erro ${erroCor(c)}; Caio ${caio.s.vendo[0].telas[0].tamanho}, prévia ${bia.s.minha.telas[0].tamanho}`);
  // Janela parada: quem entra agora também precisa ver.
  j.stdin.write('congela\n'); await sleep(1500); const duda = new Quarto(s, 'ud', 'Duda'); await duda.ate((x) => x.dentro && x.gente.length === 4, 25000); duda.cmd('assiste Bia');
  const t = await duda.ate((x) => x.vendo[0].telas[0].tamanho, 15000, 'imagem parada na Duda'); await sleep(1500); c = (await duda.cores('Bia')).cores; ok('janela parada: quem chega agora vê', erroCor(c) <= 6, `${t} ms, erro ${erroCor(c)}`);
  j.stdin.write('fecha\n'); await bia.ate((x) => !x.minha, 6000, 'parou sozinho'); await ana.ate('S.tiles.size === 0', 6000, 'sumiu na Ana'); await caio.ate((x) => !x.vendo.length);
  ok('janela fechada: a transmissão acaba para todos, sem aviso de defeito', !bia.avisos().some((a) => /parou sozinha|Não consegui/.test(a)) && bia.toques().at(-1) === 'LiveEnd', bia.avisos().slice(-2));
}, 80000);
