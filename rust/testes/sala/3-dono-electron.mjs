// O Electron (2.1.0) cria a sala; duas pessoas em Rust entram, transmitem e assistem. Depois o dono sai e o Rust assume.
import { Quarto, electron, ok, testa, sala, sleep, movimento } from './kit.mjs';
await testa('dono Electron', async () => {
  const s = sala();
  const ana = await electron('Ana', 'ua', s, 9620); await ana.entra();
  const bia = new Quarto(s, 'ub', 'Bia'); await bia.ate((x) => x.dentro && x.gente.length === 2, 25000, 'Bia dentro');
  const caio = new Quarto(s, 'uc', 'Caio'); await caio.ate((x) => x.dentro && x.gente.length === 3, 25000, 'Caio dentro');
  ok('todos na lista do Electron', await ana.gente() === 'Ana,Bia,Caio', await ana.gente());
  // Electron transmite dois monitores com som; Rust assiste.
  await ana.transmite({ todos: true, som: false });
  await bia.ate((x) => x.gente[0].tx && x.gente[0].telas >= 1); const n = bia.s.gente[0].telas;
  bia.cmd('assiste Ana'); await bia.ate((x) => x.vendo[0].telas.length === n && x.vendo[0].telas.every((t) => t.tamanho), 15000, 'telas da Ana');
  await sleep(2000); const v = (await bia.numeros()).vendo[0].telas;
  ok(`Rust vê o Electron (${n} tela${n > 1 ? 's' : ''})`, v.every((t) => t.mostrados > 20), v.map((t) => [t.nome, t.tamanho, t.mostrados, t.hevc]));
  // Rust transmite; Electron e Rust assistem.
  movimento(45);
  bia.cmd('transmite 0,1 1080 60'); await ana.assiste('Bia'); caio.cmd('assiste Bia');
  await ana.ate(`(() => { const t = S.tiles.get([...S.view].find(([, p]) => p.name === 'Bia')[0]); return !!(t && t.call); })()`, 15000, "chamada da Bia");
  await caio.ate((x) => x.vendo[0].telas.length === 2 && x.vendo[0].telas.every((t) => t.tamanho), 15000, 'duas telas da Bia');
  await sleep(2500); const a0 = await ana.video('Bia'), t0 = Date.now(); await sleep(5000); const a1 = await ana.video('Bia'), sec = (Date.now() - t0) / 1000;
  ok('Electron vê os dois monitores do Rust', a1.length === 2 && a1.every((x, i) => (x.dec - a0[i].dec) / sec > 50), a1.map((x, i) => `${x.w}x${x.h} ${((x.dec - a0[i].dec) / sec).toFixed(1)} q/s ${((x.by - a0[i].by) * 8 / sec / 1e6).toFixed(1)} Mbps travadas ${x.trava - a0[i].trava} ${x.formato}`));
  ok('nomes dos monitores no Electron', await ana.ev(`JSON.stringify([...document.querySelectorAll('.tile .lbl, .tile .name, .tile')].slice(0, 6).map((e) => e.textContent.trim().slice(0, 60)))`));
  const cn = (await caio.numeros()).vendo[0].telas; ok('Rust vê os dois monitores do Rust', cn.every((t) => t.mostrados > 200), cn.map((t) => [t.nome, t.mostrados, t.atrasados]));
  // Reações nos dois sentidos.
  await ana.ev(`react([...S.view].find(([, p]) => p.name === 'Bia')[0], '🔥'); true`); await bia.ate((_, q) => q.ev.some((e) => e.ev === 'reacao' && e.de === 'Ana' && e.em === 'Bia'), 5000, 'reação da Ana');
  await ana.ev(`window.__r = []; const f0 = window.floatReaction || null; new MutationObserver((l) => { for (const m of l) for (const n of m.addedNodes) if (/👍/.test(n.textContent || '')) window.__r.push(n.textContent); }).observe(document.body, { childList: true, subtree: true }); true`);
  caio.cmd('reage Bia 👍'); await ana.ate(`window.__r.length > 0`, 5000, 'reação do Caio na tela');
  ok('reações nos dois sentidos', true, await ana.ev('window.__r[0]'));
  // Dono Electron sai: Bia (Rust) assume e Caio continua vendo.
  const q0 = (await caio.numeros()).vendo[0].telas[0].mostrados, t1 = Date.now();
  await ana.ev('leaveRoom(); true');
  await bia.ate((x) => x.dono === x.eu && x.gente.length === 2 && x.ok, 20000, 'Bia assumiu'); const b = Date.now() - t1;
  await caio.ate((x) => x.gente.length === 2 && x.ok && x.dono === x.gente[0].pid, 20000, 'Caio na sala nova');
  await sleep(1000); const q1 = (await caio.numeros()).vendo[0].telas[0].mostrados;
  ok('Rust assumiu a sala do Electron', (q1 - q0) / ((Date.now() - t1) / 1000) > 45, `Bia em ${b} ms; Caio seguiu com ${((q1 - q0) / ((Date.now() - t1) / 1000)).toFixed(0)} q/s`);
  // Ana (Electron) volta, agora como convidada do Rust.
  await ana.entra(); await bia.ate((x) => x.gente.length === 3); ok('Electron volta como convidado do Rust', await ana.gente() === 'Bia,Caio,Ana', await ana.gente());
}, 100000);
