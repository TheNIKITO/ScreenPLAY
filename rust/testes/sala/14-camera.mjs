// A câmera na sala: imagem e cores do outro lado, formatos de webcam (YUY2 e MJPEG), microfone, em uso, bloqueada, sai da USB, liga de novo.
import { Quarto, ok, testa, sala, sleep, erroCor } from './kit.mjs';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
const avi = (n) => new URL(`../../target/cam/${n}.avi`, import.meta.url).pathname.slice(1), some = avi('some').replace('.avi', '.txt'); fs.rmSync(some, { force: true });
const pc = (q) => JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', `$p = Get-Process -Id ${q.p.pid}; @{ threads = $p.Threads.Count; cpu = $p.TotalProcessorTime.TotalSeconds; mb = [math]::Round($p.PrivateMemorySize64 / 1MB); priv = [math]::Round((Get-Counter "\\Process(quarto*)\\ID Process" -ErrorAction SilentlyContinue).CounterSamples.Count) } | ConvertTo-Json -Compress`], { encoding: 'utf8' }));
await testa('câmera', async () => {
  const s = sala(), env = { SP_CAMERA: `Web:1280x720@30;Presa:!uso;Fechada:!negada;Yuy2:=${avi('yuy2')};Mjpeg:=${avi('mjpeg')}`, SP_CAMERA_SOME: some, SP_MIC: 'Mesa;quebrado' };
  const bia = new Quarto(s, 'ub', 'Bia', { ...env, SP_VAZIA: '1' }); await bia.ate((x) => x.dentro, 20000); const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 2, 25000); await sleep(1000);
  const antes = pc(bia), conta = async () => (await caio.numeros()).vendo[0]?.telas?.[0]?.mostrados ?? 0;
  bia.cmd('camera Web 720 30 Mesa'); await bia.ate((x) => x.minha, 9000, 'câmera no ar'); await caio.ate((x) => x.gente[0].tx); const g = caio.s.gente[0];
  ok('a sala sabe que é câmera, com som', g.cam && g.som && g.telas === 1 && bia.s.minha.som === 'mic', { cam: g.cam, som: g.som, modo: bia.s.minha.som });
  ok('aviso certo', caio.avisos().includes('Bia ligou a câmera'), caio.avisos().at(-1));
  caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000, 'imagem'); await sleep(1500);
  const c = (await caio.cores('Bia')).cores; ok('cores certas e sem espelhar', erroCor(c) <= 8, `erro ${erroCor(c)} ${caio.s.vendo[0].telas[0].tamanho.join('x')}`);
  const a = await conta(), t = Date.now(); await sleep(4000); const fps = (await conta() - a) / ((Date.now() - t) / 1000); ok('30 quadros por segundo', fps > 28 && fps < 32, fps.toFixed(1));
  const som = (await caio.numeros()).vendo[0].som; ok('o som do microfone chega', som && som.pacotes > 150 && som.perdidos === 0, som);
  await bia.ate((x) => x.minha.telas[0].tamanho, 3000, 'prévia');
  fs.writeFileSync(some, ''); const t0 = Date.now(); await bia.ate((x) => !x.minha, 5000, 'parou sozinha'); ok('saiu da USB: para e avisa', bia.avisos().includes('A câmera foi desligada.'), `${Date.now() - t0} ms`); fs.rmSync(some); await caio.ate((x) => !x.vendo.length);
  for (const [nome, cor] of [['Yuy2', 10], ['Mjpeg', 12]]) {
    bia.cmd(`camera ${nome} 720 30`); await bia.ate((x) => x.minha, 9000, nome); await caio.ate((x) => x.gente[0].tx && !x.gente[0].som); caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000, 'imagem'); await sleep(1200);
    const c = (await caio.cores('Bia')).cores, a = await conta(), t = Date.now(); await sleep(2000); const f = (await conta() - a) / ((Date.now() - t) / 1000);
    ok(`webcam em ${nome}: cores e ritmo`, erroCor(c) <= cor && f > 26, `erro ${erroCor(c)}, ${f.toFixed(1)} q/s, ${bia.log.filter((l) => /modo/.test(l)).at(-1)?.slice(-90)}`);
    bia.cmd('para'); await caio.ate((x) => !x.vendo.length && !x.gente[0].tx);
  }
  bia.cmd('camera Web 1080 30 quebrado'); await bia.ate((x) => x.minha, 9000); ok('microfone não abre: segue sem som e avisa', bia.s.minha.som === 'none' && bia.avisos().at(-1) === 'Não consegui abrir o microfone — transmitindo a câmera sem som.', bia.avisos().at(-1));
  bia.cmd('para'); await bia.ate((x) => !x.minha); await sleep(4000); const d = pc(bia), e = pc(bia); await sleep(3000); const f = pc(bia);
  ok('parado, solta tudo', d.threads <= antes.threads + 12 && (f.cpu - e.cpu) / 3 < 0.03, { threads: [antes.threads, d.threads], mb: [antes.mb, d.mb], cpu: `${((f.cpu - e.cpu) / 3 * 100).toFixed(1)}%` });
  if (process.env.VEJA) console.log(bia.log.join('\n'));
}, 100000);
