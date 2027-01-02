// Só o áudio de um programa: o som certo chega, o cartão aparece, a imagem e o título da janela nunca vão; minimizado; fechar só a janela; fechar o programa.
import { Quarto, ok, testa, sala, sleep, programa } from './kit.mjs';
export const toca = (...a) => { const p = programa('toca', ['90', ...a]); return new Promise((k) => { let t = ''; p.stdout.on('data', (d) => { t += d; if (t.includes('\n')) k({ p, h: t.trim() }); }); }); };
await testa('só o áudio', async () => {
  const s = sala(), [t, m] = await Promise.all([toca(), toca('min')]), bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1' }); await bia.ate((x) => x.dentro, 20000);
  const caio = new Quarto(s, 'uc', 'Caio', { SP_OUVE: '1' }); await caio.ate((x) => x.dentro && x.gente.length === 2, 25000); const som = async () => (await caio.numeros()).vendo[0]?.som;
  const ouve = async () => { caio.cmd('assiste Bia'); await caio.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000, 'cartão'); await som(); await sleep(3000); return som(); };
  bia.cmd(`audio ${t.h}`); await bia.ate((x) => x.minha, 9000, 'no ar'); await caio.ate((x) => x.gente[0].tx); const g = caio.s.gente[0];
  ok('a sala sabe que é só áudio', g.so && g.som && !g.cam && g.telas === 1 && bia.s.minha.som === 'only', g);
  ok('aviso certo', caio.avisos().includes('Bia começou a transmitir só o áudio'), caio.avisos().at(-1));
  let v = await ouve(); ok('o som do programa chega (440 Hz a -54 dB)', v.pico > 0.0015 && v.pico < 0.0026 && v.perdidos === 0, v);
  ok('o nome é o do programa, não o título da janela', caio.s.vendo[0].telas[0].nome === 'ScreenPLAY' && !JSON.stringify([bia.todos, caio.todos, bia.log]).includes('SECRETO'), caio.s.vendo[0].telas[0]);
  ok('cartão em 1280x720', caio.s.vendo[0].telas[0].tamanho.join('x') === '1280x720'); await bia.ate(() => bia.avisos().includes('Caio está ouvindo seu áudio'), 3000);
  const a = (await caio.numeros()).vendo[0].telas[0]; await sleep(5000); const b = (await caio.numeros()).vendo[0].telas[0]; ok('o cartão quase não usa internet', (b.mbytes - a.mbytes) * 8 / 5 < 0.1, `${((b.mbytes - a.mbytes) * 8000 / 5).toFixed(0)} kbps, ${(b.mostrados - a.mostrados) / 5} q/s`);
  t.p.stdin.write('esconde\n'); await sleep(3000); await som(); await sleep(1500); v = await som(); ok('fechar só a janela: o som segue', bia.s.minha && v?.pico > 0.0015, v);
  t.p.stdin.write('fecha\n'); const t0 = Date.now(); await bia.ate((x) => !x.minha, 6000, 'parou'); ok('o programa fechou: para e avisa', bia.avisos().includes('ScreenPLAY fechou — a transmissão do áudio terminou.'), `${Date.now() - t0} ms`); await caio.ate((x) => !x.vendo.length && !x.gente[0].tx);
  bia.cmd(`audio ${m.h}`); await bia.ate((x) => x.minha, 9000, 'minimizado'); v = await ouve(); ok('programa minimizado também serve', v.pico > 0.0015, v);
  bia.cmd('para'); await caio.ate((x) => !x.gente[0].tx); const q = programa('janela', ['40', '320', '200']), hq = await new Promise((k) => q.stdout.on('data', (d) => k(String(d).trim())));
  bia.cmd(`audio ${hq}`); await bia.ate((x) => x.minha, 9000, 'programa quieto'); v = await ouve(); ok('o som dos outros programas não vai junto', v.pacotes > 50 && v.pico < 0.0001, v);
  bia.cmd('para'); await caio.ate((x) => !x.gente[0].tx); bia.cmd('transmite 0 720 30'); await bia.ate((x) => x.minha, 9000); await caio.ate((x) => x.gente[0].tx); ok('depois, uma tela comum não fica marcada', !caio.s.gente[0].so); bia.cmd('para'); await bia.ate((x) => !x.minha);
  bia.cmd('audio 999999999'); await bia.ate(() => bia.avisos().some((x) => x.startsWith('Não consegui pegar o som desse programa')), 8000); ok('janela que não existe: avisa e não transmite', !bia.s.minha);
}, 80000);
