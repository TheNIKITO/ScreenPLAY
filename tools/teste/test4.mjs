// Teste 4: entrar sem som, vários monitores juntos, separar/juntar, tamanho livre, tema da janela.
// Usa os monitores de verdade deste PC (precisa de 2 ou mais).
import { launch, kill, sleep } from './cdp.mjs';

const ROOM = 'testemon' + Math.random().toString(36).slice(2, 10);
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };
const mouse = async (p, type, x, y, buttons = 0) => p.send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' && !buttons ? 'none' : 'left', buttons, clickCount: 1 });
const drag = async (p, x, y, dx, dy) => {
  await mouse(p, 'mouseMoved', x, y);
  await mouse(p, 'mousePressed', x, y, 1);
  for (let i = 1; i <= 6; i++) { await mouse(p, 'mouseMoved', x + dx * i / 6, y + dy * i / 6, 1); await sleep(30); }
  await mouse(p, 'mouseReleased', x + dx, y + dy);
  await sleep(150);
};
const click = async (p, sel) => {
  const r = await p.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: e.left + e.width / 2, y: e.top + e.height / 2 }; })()`);
  await mouse(p, 'mouseMoved', r.x, r.y); await mouse(p, 'mousePressed', r.x, r.y, 1); await mouse(p, 'mouseReleased', r.x, r.y);
};
const RECTS = `(() => { const g = $('grid').getBoundingClientRect(); return allFrames().map((f) => { const r = f.el.getBoundingClientRect();
  return { key: f.key, x: Math.round(r.left - g.left), y: Math.round(r.top - g.top), w: Math.round(r.width), h: Math.round(r.height), gw: Math.round(g.width), gh: Math.round(g.height) }; }); })()`;

let A, B;
try {
  [A, B] = await Promise.all([
    launch({ profile: 'ca', port: 9311, uid: 'ua', nick: 'Ana', room: ROOM }),
    launch({ profile: 'cb', port: 9312, uid: 'ub', nick: 'Bia', room: ROOM }),
  ]);
  const a = A.page, b = B.page;
  for (const p of [a, b]) await p.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 760, deviceScaleFactor: 1, mobile: false });
  const where = await a.eval('({ x: screenX, y: screenY })');
  ok('a cópia de teste fica fora da tela', where.x < -10000 && where.y < -10000, JSON.stringify(where));
  await b.eval(`for (const k of ['sp-free', 'sp-free-rects', 'tav-watch-muted']) localStorage.removeItem(k); FREE.on = false; FREE.rects = {}; true`);
  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou');
  await b.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await b.until('S.entered && S.view.size === 2', 45000, 'Bia entrou');

  // ---- transmitir todos os monitores (cliques de verdade) ----
  await a.eval(`store('tav-pick-kind', 'screen'); store('tav-pick-all', '0'); store('tav-audio', '1'); true`);
  await click(a, '#roomShare');
  await a.until(`picker && picker.picked.length && !$('pickGo').disabled`, 15000, 'seletor carregou');
  const n = await a.eval('picker.sources.filter((s) => s.isScreen).length');
  if (n < 2) throw new Error('este PC tem só um monitor');
  ok('sem mexer em nada, transmite só o monitor principal', await a.eval(`picker.picked.length === 1 && $('pickGo').textContent === 'Transmitir'`));
  await click(a, '.src-all');
  const go = await a.eval(`$('pickGo').textContent`);
  ok('cartão "juntos" marca todos', go === `Transmitir ${n} monitores`, go);
  await click(a, '#pickGo');
  await a.until(`S.localStream && S.screens.length === ${n}`, 20000, 'Ana transmitindo todos');
  const mine = await a.eval(`({ v: S.localStream.getVideoTracks().map((t) => t.getSettings().width + 'x' + t.getSettings().height), a: S.localStream.getAudioTracks().length,
    mode: S.audioMode, prev: $('selfVids').querySelectorAll('video').length, hint: $('shareHint').textContent, names: S.screens.map((s) => s.label) })`);
  ok('um vídeo por monitor e um som só', mine.v.length === n && mine.a === 1, JSON.stringify(mine));
  ok('a prévia mostra todos', mine.prev === n);

  // ---- Bia: entrar sem som ----
  await b.until(`[...S.view.values()].some((p) => p.name === 'Ana' && p.sharing && p.screens === ${n})`, 10000, 'Bia sabe quantos monitores');
  const card = await b.eval(`document.querySelector('.card-stream .cs-aud').textContent`);
  ok('cartão avisa quantos monitores', card === `${n} monitores · com som`, card);
  await click(b, '.cs-mute input');
  ok('marcar "Entrar sem som" fica salvo', await b.eval(`store('tav-watch-muted') === '1' && document.querySelector('.cs-mute input').checked`));
  await click(b, '.card-stream .btn');
  const T = `[...S.tiles.values()][0]`;
  await b.until(`S.tiles.size === 1 && ${T}.parts.length === ${n} && ${T}.parts.every((p) => p.video.videoWidth > 0)`, 30000, 'Bia recebeu todos os monitores');
  const got = await b.eval(`({ frames: ${T}.frames.length, vids: ${T}.frames[0].el.querySelectorAll('video').length, muted: ${T}.parts.map((p) => p.video.muted),
    chip: !${T}.el.querySelector('.unmute').classList.contains('hidden'), name: ${T}.el.querySelector('.tname').textContent, names: ${T}.names })`);
  ok('os monitores chegam juntos num quadro só', got.frames === 1 && got.vids === n, JSON.stringify(got));
  ok('entrou totalmente sem som, com aviso para ouvir', got.muted.every(Boolean) && got.chip);
  await click(b, '.tile .unmute');
  ok('um clique liga o som (só uma vez, sem eco)', await b.eval(`!${T}.parts[0].video.muted && ${T}.parts.slice(1).every((p) => p.video.muted) && ${T}.el.querySelector('.unmute').classList.contains('hidden')`));
  const frames = await b.eval(`Promise.all(${T}.parts.map((p) => new Promise((res) => { const q = () => p.video.getVideoPlaybackQuality().totalVideoFrames; const s = q(); setTimeout(() => res(q() - s), 3000); })))`, 10000);
  ok('todos os monitores estão andando', frames.every((f) => f > 0), frames.join(' e ') + ' quadros em 3 s');

  // ---- tamanho livre ----
  const [r0] = await b.eval(RECTS);
  await drag(b, ...(await b.eval(`(() => { const r = ${T}.el.querySelector('.rz.se').getBoundingClientRect(); return [r.left + 9, r.top + 9]; })()`)), -260, -40);
  const [r1] = await b.eval(RECTS);
  ok('puxar o canto muda o tamanho e liga o modo livre', await b.eval('FREE.on') && Math.abs(r1.w - (r0.w - 260)) <= 3 && r1.x === r0.x, `${r0.w}x${r0.h} → ${r1.w}x${r1.h}`);
  await drag(b, ...(await b.eval(`(() => { const r = ${T}.el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 3]; })()`)), 90, 60);
  const [r2] = await b.eval(RECTS);
  ok('arrastar a imagem muda o lugar, sem mudar o tamanho', r2.x > r1.x && r2.w === r1.w && r2.h === r1.h, JSON.stringify([r1, r2]));
  await drag(b, ...(await b.eval(`(() => { const r = ${T}.el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 3]; })()`)), 3000, 3000);
  const [r3] = await b.eval(RECTS);
  ok('não dá para perder a transmissão fora do palco', r3.x + r3.w <= r3.gw + 1 && r3.y + r3.h <= r3.gh + 1, JSON.stringify(r3));
  ok('o lugar fica salvo', await b.eval(`!!JSON.parse(store('sp-free-rects'))['u:ua']`));

  // ---- separar e juntar ----
  await b.eval(`${T}.el.querySelector('.split').click(); true`);
  const menu = await b.eval(`[...document.querySelectorAll('#menu button b')].map((x) => x.textContent)`);
  ok('botão de separar oferece no app ou em janelas', menu.length === 2, menu.join(' | '));
  await click(b, '#menu button');
  await sleep(500);
  const sep = await b.eval(`({ n: ${T}.frames.length, one: ${T}.frames.every((f) => f.el.querySelectorAll('video').length === 1), names: ${T}.frames.map((f) => f.el.querySelector('.tname').textContent), playing: ${T}.parts.every((p) => !p.video.paused) })`);
  ok('separar: um quadro por monitor', sep.n === n && sep.one && sep.playing, JSON.stringify(sep));
  const rs = await b.eval(RECTS);
  const over = rs.some((p, i) => rs.some((q, j) => j > i && p.x < q.x + q.w - 1 && q.x < p.x + p.w - 1 && p.y < q.y + q.h - 1 && q.y < p.y + p.h - 1));
  ok('os quadros separados não ficam um em cima do outro', !over, JSON.stringify(rs));
  await b.eval(`${T}.frames[1].el.querySelector('.stopw').click(); true`);
  ok('fechar um monitor deixa o outro', await b.eval(`allFrames().length === ${n - 1} && S.tiles.size === 1`));
  await b.eval(`${T}.frames[0].el.querySelector('.split').click(); true`);
  await sleep(300);
  ok('juntar traz todos de volta', await b.eval(`${T}.frames.length === 1 && ${T}.frames[0].el.querySelectorAll('video').length === ${n} && ${T}.parts.every((p) => !p.video.paused)`));
  await click(b, '#layoutBtn');
  ok('"Arrumar sozinho" volta ao automático', await b.eval(`!FREE.on && !${T}.el.style.width && $('grid').classList.contains('spot')`));

  // ---- janelas do Windows ----
  await b.eval(`${T}.el.querySelector('.split').click(); document.querySelectorAll('#menu button')[1].click(); true`);
  await b.until(`POPS.size === ${n} && [...POPS.values()].every((p) => p.win.document.getElementById('v').videoWidth > 0)`, 10000, 'uma janela por monitor');
  const wins = await b.eval(`[...POPS.values()].map((p) => ({ t: p.win.document.title, n: p.win.document.querySelectorAll('video').length }))`);
  ok('uma janela do Windows por monitor', wins.every((w) => w.n === 1) && new Set(wins.map((w) => w.t)).size === n, JSON.stringify(wins));

  // ---- um monitor some no meio ----
  await b.eval('S.sound.values().next().value.vol = 0.4; true');
  await a.eval(`(() => { const t = S.localStream.getVideoTracks()[1]; t.stop(); onShareEnded(S.localStream, t); return true; })()`);
  await b.until(`S.tiles.size === 1 && ${T}.parts.length === ${n - 1} && ${T}.video.videoWidth > 0`, 30000, 'segue com o monitor que sobrou');
  ok('desligar um monitor não derruba a transmissão', await a.eval(`!!S.localStream && S.screens.length === ${n - 1}`));
  ok('a reconexão mantém o som como a Bia deixou', await b.eval(`!${T}.video.muted && ${T}.video.volume === 0.4`));
  await a.eval('stopShare(); true');
  await b.until('S.tiles.size === 0', 15000, 'parou');
  ok('parar limpa tudo', await a.eval(`$('selfBox').classList.contains('hidden') && $('selfVids').querySelectorAll('video').length === 1`));

  const errs = [A, B].flatMap((x) => x.page.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.exception?.description || e.params.exceptionDetails.text));
  ok('nenhum erro de JavaScript', errs.length === 0, errs.slice(0, 3).join(' / '));
} catch (err) {
  console.log('ERRO NO TESTE:', err.message);
  results.push('ERRO ' + err.message);
} finally {
  kill(A); kill(B);
  console.log(`\n${results.filter((r) => r.startsWith('OK')).length} de ${results.length} ok`);
}
