// Várias telas ao mesmo tempo quando uma some ou não abre; e o PC solto depois de parar (prioridade, threads, placa).
import { Quarto, ok, testa, sala, sleep, programa, movimento, erroCor } from './kit.mjs';
import { execFileSync } from 'node:child_process';
const pc = (q) => JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', `$p = Get-Process -Id ${q.p.pid}; @{ prio = "$($p.PriorityClass)"; threads = $p.Threads.Count; cpu = $p.TotalProcessorTime.TotalSeconds; mb = [math]::Round($p.PrivateMemorySize64 / 1MB) } | ConvertTo-Json -Compress`], { encoding: 'utf8' }));
const placa = (q) => { const l = execFileSync('nvidia-smi', ['--query-compute-apps=pid,used_memory', '--format=csv,noheader'], { encoding: 'utf8' }); return l.split('\n').filter((x) => x.startsWith(q.p.pid + ',')).join(); };
await testa('fontes', async () => {
  const s = sala(), j = programa('janela', ['80', '960', '540']); let h = ''; j.stdout.on('data', (d) => h += d); movimento(80);
  const bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }); await bia.ate((x) => x.dentro, 20000); const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 2, 25000); await sleep(1500);
  const antes = pc(bia); h = h.trim();
  // Uma das duas telas não existe: transmite o resto e avisa.
  bia.cmd(`transmite 0,j12345 1080 60`); await bia.ate((x) => x.minha, 9000, 'transmitindo sem a janela que não existe'); ok('uma das telas não abre: segue com a outra e avisa', bia.s.minha.telas.length === 1 && /Não consegui capturar .* — transmitindo sem ele/.test(bia.avisos().join()), bia.avisos());
  await caio.ate((x) => x.gente[0].tx && x.gente[0].telas === 1); bia.cmd('para'); await bia.ate((x) => !x.minha); const n = bia.ev.length;
  // Nenhuma abre: não transmite e avisa.
  bia.cmd('transmite j12345 1080 60'); await bia.ate((_, q) => q.ev.slice(n).some((e) => e.ev === 'aviso'), 9000, 'aviso'); await sleep(300); ok('nenhuma tela abre: não transmite e avisa', !bia.s.minha && !caio.s.gente[0].tx, bia.ev.slice(n));
  // Monitor + janela; a janela fecha no meio.
  bia.cmd(`transmite 0,j${h} 1080 60`); await bia.ate((x) => x.minha && x.minha.telas.length === 2, 9000); await caio.ate((x) => x.gente[0].tx); caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0] && x.vendo[0].telas.length === 2 && x.vendo[0].telas.every((t) => t.tamanho), 15000, 'duas telas no Caio'); await sleep(1500);
  const c = (await caio.cores('Bia', 1)).cores; ok('duas telas de uma vez, cada uma no seu lugar', erroCor(c) <= 6 && caio.s.vendo[0].telas[1].tamanho.join('x') === '960x540', `erro ${erroCor(c)}; ${caio.s.vendo[0].telas.map((t) => t.tamanho.join('x'))}`);
  const durante = pc(bia), t0 = Date.now(); j.stdin.write('fecha\n'); await bia.ate((x) => x.minha && x.minha.telas.length === 1, 9000, 'sobrou uma'); const t1 = Date.now() - t0; await caio.ate((x) => x.vendo[0] && x.vendo[0].telas.length === 1 && x.vendo[0].telas[0].tamanho, 15000, 'Caio segue com uma'); const t2 = Date.now() - t0;
  const a = (await caio.numeros()).vendo[0].telas[0].mostrados; await sleep(2000); const b = (await caio.numeros()).vendo[0].telas[0].mostrados;
  ok('a janela fecha no meio: a transmissão segue com o monitor', (b - a) / 2 > 45 && bia.avisos().at(-1).endsWith('foi desconectado — a transmissão segue com o resto.'), `${t1} ms para notar, ${t2} ms para o Caio seguir a ${((b - a) / 2).toFixed(0)} q/s; ${bia.avisos().at(-1)}`);
  // Parou: o PC volta ao normal.
  bia.cmd('para'); await caio.ate((x) => !x.vendo.length); await sleep(6000); const d = pc(bia), e0 = pc(bia); await sleep(3000); const e1 = pc(bia);
  ok('transmitindo tem prioridade; parado, volta ao normal', antes.prio === 'Normal' && durante.prio === 'AboveNormal' && d.prio === 'Normal', { antes: antes.prio, durante: durante.prio, depois: d.prio });
  ok('parado, solta as threads e quase não gasta processador', d.threads <= antes.threads + 12 && (e1.cpu - e0.cpu) / 3 < 0.03, { threads: [antes.threads, durante.threads, d.threads], mb: [antes.mb, durante.mb, d.mb], cpu: `${((e1.cpu - e0.cpu) / 3 * 100).toFixed(1)}% de um núcleo` });
}, 90000);
