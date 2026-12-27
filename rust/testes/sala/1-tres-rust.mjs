// Três pessoas, todas em Rust: criar a sala, entrar, transmitir, assistir, reagir, parar e voltar, dono saindo, último saindo.
import { Quarto, ok, testa, sala, sleep, movimento } from './kit.mjs';
await testa('três em Rust', async () => {
  const s = sala();
  const ana = new Quarto(s, 'ua', 'Ana', { SP_VAZIA: '1' });
  ok('Ana criou a sala', true, `${await ana.ate((x) => x.dentro && x.dono === x.eu, 20000)} ms`);
  const bia = new Quarto(s, 'ub', 'Bia'); await bia.ate((x) => x.dentro && x.gente.length === 2, 25000, 'Bia dentro');
  const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000, 'Caio dentro');
  await ana.ate((x) => x.gente.length === 3);
  ok('todos se veem na mesma ordem', [ana, bia, caio].every((q) => q.gente().join() === 'Ana,Bia,Caio'), caio.gente().join());
  ok('avisos e sons de entrada', ana.avisos().join() === 'Bia entrou na sala,Caio entrou na sala' && ana.toques().join() === 'Join,Join,Join' && caio.toques().join() === 'Join', { avisos: ana.avisos(), sons: ana.toques() });
  movimento(50);
  bia.cmd('transmite 0 1080 60'); await bia.ate((x) => x.minha && x.minha.telas[0].tamanho, 8000, 'prévia');
  ok('prévia pequena', bia.s.minha.telas[0].tamanho[0] <= 480, bia.s.minha.telas);
  await ana.ate((x) => x.gente[1].tx); ana.cmd('assiste Bia'); caio.cmd('assiste Bia mudo');
  ok('Ana vendo', true, `${await ana.ate((x) => x.vendo[0] && x.vendo[0].telas[0] && x.vendo[0].telas[0].tamanho, 12000, 'imagem da Bia')} ms`);
  await caio.ate((x) => x.vendo[0].telas[0].tamanho, 12000);
  await bia.ate((x) => x.minha.vendo.length === 2); await sleep(900);
  ok('Bia sabe quem assiste', bia.s.minha.vendo.sort().join() === 'Ana,Caio' && bia.s.minha.codec === 'HEVC' && bia.s.minha.placa, bia.s.minha);
  ok('aviso de quem assiste', bia.avisos().some((t) => /está assistindo sua tela|estão assistindo sua tela/.test(t)) && bia.toques().includes('Viewer'), bia.avisos().slice(-2));
  const n0 = await ana.numeros(); await sleep(4000); const n1 = await ana.numeros();
  const f = (n) => n.vendo[0].telas[0], fps = (f(n1).mostrados - f(n0).mostrados) / 4;
  ok('imagem fluida', fps > 50, { fps, atrasados: f(n1).atrasados - f(n0).atrasados, pedidos: f(n1).completos_pedidos });
  ok('ping', ana.s.gente[1].ping !== null && bia.s.gente[0].ping !== null, { ana: ana.s.gente.map((p) => p.ping), bia: bia.s.gente.map((p) => p.ping) });
  ana.cmd('reage Bia 🔥'); await caio.ate((_, q) => q.ev.some((e) => e.ev === 'reacao' && e.em === 'Bia' && e.de === 'Ana')); await bia.ate((_, q) => q.ev.some((e) => e.ev === 'reacao' && e.em === 'Bia'));
  ok('reação chega em quem transmite, em quem assiste e em mim', ana.ev.some((e) => e.ev === 'reacao' && e.de === 'Ana'), ana.ev.find((e) => e.ev === 'reacao'));
  bia.cmd('para'); await ana.ate((x) => !x.vendo.length); await caio.ate((x) => !x.vendo.length && !x.gente[1].tx); await sleep(200);
  ok('parou para todos', ana.avisos().at(-1) === 'Bia parou de transmitir' && ana.toques().at(-1) === 'LiveEnd' && bia.toques().at(-1) === 'LiveEnd', ana.avisos().at(-1));
  bia.cmd('transmite 0 720 30'); await ana.ate((x) => x.gente[1].tx && x.gente[1].seq === 2); ana.cmd('assiste Bia'); await ana.ate((x) => x.vendo[0].telas[0].tamanho, 12000, 'imagem de novo');
  ok('voltou a transmitir em 720p', ana.s.vendo[0].telas[0].tamanho.join('x') === '1280x720', ana.s.vendo[0]);
  // O dono da sala sai: a Bia assume e a transmissão nem pisca.
  caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0].telas[0].tamanho, 12000);
  const c0 = (await caio.numeros()).vendo[0].telas[0].mostrados, t0 = Date.now();
  const saida = await ana.pede('sai', 'saiu');
  await bia.ate((x) => x.dono === x.eu && x.gente.length === 2 && x.ok, 15000, 'Bia assumiu');
  await caio.ate((x) => x.gente.length === 2 && x.ok && x.dono === x.gente[0].pid, 15000, 'Caio na sala nova');
  ok('Bia assumiu a sala', true, `${Date.now() - t0} ms; Ana saiu em ${saida.ms} ms; ordem ${caio.gente()}`);
  await sleep(1500); const c1 = (await caio.numeros()).vendo[0];
  ok('transmissão seguiu na troca de dono', c1 && (c1.telas[0].mostrados - c0) / ((Date.now() - t0) / 1000) > 24, { quadros: c1 && c1.telas[0].mostrados - c0, s: (Date.now() - t0) / 1000 });
  ok('avisou que a Ana saiu', caio.avisos().at(-1) === 'Ana saiu da sala', caio.avisos().at(-1));
  // Alguém entra na sala que trocou de dono.
  const duda = new Quarto(s, 'ud', 'Duda'); await duda.ate((x) => x.dentro && x.gente.length === 3, 25000, 'Duda dentro');
  ok('entrou depois da troca', duda.gente().join() === 'Bia,Caio,Duda', duda.gente().join());
  duda.cmd('sai'); await duda.saida.catch(() => {}); await caio.ate((x) => x.gente.length === 2);
  caio.cmd('sai'); await bia.ate((x) => x.gente.length === 1 && !x.minha.vendo.length);
  const fim = await bia.pede('sai', 'saiu');
  ok('último a sair deixa a lista vazia', fim.publicado.at(-1) === '' && fim.publicado.length > 1, fim);
}, 100000);
