// HEVC não serve para todo mundo: quem não abre recebe H.264, sem mudar nada para os outros.
import { Quarto, electron, ok, testa, sala, sleep, movimento, programa, erroCor } from './kit.mjs';
await testa('H.264', async () => {
  const s = sala(), j = programa('janela', ['80', '960', '540']); let h = ''; j.stdout.on('data', (d) => h += d);
  // 1) Quem transmite não codifica HEVC.
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1', SP_SEM_HEVC: '1' }), ana = await electron('Ana', 'ua', s, 9620);
  await bia.ate((x) => x.dentro, 20000); await ana.entra(); movimento(60);
  bia.cmd(`transmite j${h.trim()} 1080 60`); await ana.assiste('Bia'); await bia.ate((x) => x.minha && x.minha.vendo.length === 1, 15000, 'Ana vendo'); await sleep(3000);
  let v = (await ana.video('Bia'))[0], c = await ana.cores('Bia');
  ok('sem HEVC em quem transmite: Electron recebe H.264', v.formato === 'video/H264' && bia.s.minha.codec === 'H.264' && erroCor(c) <= 6 && v.dec > 100, `${v.w}x${v.h} ${v.dec} quadros, travadas ${v.trava}, erro de cor ${erroCor(c)}, placa ${bia.s.minha.placa}`);
  bia.cmd('para'); await ana.ate('S.tiles.size === 0');
  // 2) Quem transmite codifica HEVC; a Ana (Electron) abre HEVC e o Caio (Rust) não.
  const caio = new Quarto(s, 'uc', 'Caio', { SP_SEM_HEVC: '1' }), duda = new Quarto(s, 'ud', 'Duda');
  await caio.ate((x) => x.dentro && x.gente.length >= 3, 25000); await duda.ate((x) => x.dentro && x.gente.length === 4, 25000);
  duda.cmd('transmite 0 1080 60'); await ana.assiste('Duda'); caio.cmd('assiste Duda'); await duda.ate((x) => x.minha && x.minha.vendo.length === 2, 15000, 'os dois vendo a Duda'); await sleep(2000);
  const a0 = (await ana.video('Duda'))[0], c0 = (await caio.numeros()).vendo[0].telas[0], t0 = Date.now(); await sleep(5000); const a1 = (await ana.video('Duda'))[0], c1 = (await caio.numeros()).vendo[0].telas[0], sec = (Date.now() - t0) / 1000;
  ok('cada um no seu formato, os dois a 60', a1.formato === 'video/H265' && !c1.hevc && (a1.dec - a0.dec) / sec > 50 && (c1.mostrados - c0.mostrados) / sec > 50, { ana: `${a1.formato} ${((a1.dec - a0.dec) / sec).toFixed(1)} q/s`, caio: `H.264 ${((c1.mostrados - c0.mostrados) / sec).toFixed(1)} q/s`, camadas: (await duda.numeros()).saindo.para.map((p) => [p.quem, p.camadas]) });
  // 3) O Electron transmite e o Caio (sem HEVC) assiste.
  duda.cmd('para'); await ana.transmite(); await caio.ate((x) => x.gente.find((p) => p.nome === 'Ana').tx); caio.cmd('assiste Ana'); await caio.ate((x) => x.vendo[0].telas[0] && x.vendo[0].telas[0].tamanho, 15000, 'tela da Ana'); await sleep(2000);
  const e = (await caio.numeros()).vendo[0].telas[0]; ok('Electron → Rust em H.264', !e.hevc && e.mostrados > 20, e);
}, 80000);
