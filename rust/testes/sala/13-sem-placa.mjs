// PC de amigo sem NVIDIA: placa que não codifica (1) e PC sem placa nenhuma (2). Transmitir e assistir têm de funcionar, mesmo que com menos quadros.
import { Quarto, electron, ok, testa, sala, sleep, movimento, programa, erroCor } from './kit.mjs';
const n = Number(process.argv[2] || 1);
await testa(`sem placa (${n})`, async () => {
  const s = sala(), j = programa('janela', ['50', '960', '540']); let h = ''; j.stdout.on('data', (d) => h += d);
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1', SP_SEM_PLACA: String(n) }), ana = await electron('Ana', 'ua', s, 9630 + n);
  await bia.ate((x) => x.dentro, 20000); await ana.entra(); movimento(40);
  bia.cmd(`transmite j${h.trim()} 1080 60`); await ana.assiste('Bia'); await bia.ate((x) => x.minha && x.minha.vendo.length === 1, 15000, 'Ana vendo'); await sleep(2500);
  const a = (await ana.video('Bia'))[0], t0 = Date.now(); await sleep(5000); const b = (await ana.video('Bia'))[0], c = await ana.cores('Bia');
  ok('transmite pelo processador', b.dec - a.dec > 50 && erroCor(c) <= 6, `${b.formato} ${b.w}x${b.h} ${((b.dec - a.dec) / (Date.now() - t0) * 1000).toFixed(1)} q/s, erro de cor ${erroCor(c)}, placa ${bia.s.minha.placa}`);
  bia.cmd('para'); await ana.ate('S.tiles.size === 0');
  await ana.transmite(); await bia.ate((x) => x.gente.find((p) => p.nome === 'Ana').tx); bia.cmd('assiste Ana'); await bia.ate((x) => x.vendo[0].telas[0] && x.vendo[0].telas[0].tamanho, 20000, 'tela da Ana'); await sleep(2000);
  const e0 = (await bia.numeros()).vendo[0].telas[0], t1 = Date.now(); await sleep(4000); const e = (await bia.numeros()).vendo[0].telas[0];
  ok('assiste', e.mostrados > e0.mostrados + 20, `${((e.mostrados - e0.mostrados) / (Date.now() - t1) * 1000).toFixed(1)} q/s, HEVC ${e.hevc}`);
}, 70000);
