// Teste 1: câmera na sala + janela separada pro OBS.
import { launch, kill, sleep, targets } from './cdp.mjs';

const ROOM = 'testecam' + Math.random().toString(36).slice(2, 10);
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };

let A, B;
try {
  [A, B] = await Promise.all([
    launch({ profile: 'ca', port: 9311, uid: 'ua', nick: 'Ana', room: ROOM }),
    launch({ profile: 'cb', port: 9312, uid: 'ub', nick: 'Bia', room: ROOM }),
  ]);
  const a = A.page, b = B.page;

  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou na sala');
  await b.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await b.until('S.entered && S.view.size === 2', 45000, 'Bia entrou e vê a Ana');
  ok('as duas entraram na mesma sala', true);

  // ---- Ana abre o seletor já na aba Câmera ----
  await a.eval(`store('tav-pick-kind', 'camera'); startShare(); true`);
  await a.until('CAM.stream && CAM.stream.getVideoTracks()[0].readyState === "live"', 15000, 'prévia da câmera');
  const pick = await a.eval(`({
    tab: document.querySelector('#picker .tab.active').dataset.kind,
    gridHidden: $('srcGrid').classList.contains('hidden'), camVisible: !$('camPick').classList.contains('hidden'),
    cams: [...$('camSel').options].map((o) => o.text), mics: [...$('micSel').options].map((o) => o.text),
    go: !$('pickGo').disabled, note: $('pickNote').textContent, msgHidden: $('camMsg').classList.contains('hidden'),
    size: CAM.stream.getVideoTracks()[0].getSettings(),
  })`);
  console.log(JSON.stringify(pick));
  ok('seletor abre direto na aba Câmera', pick.tab === 'camera' && pick.gridHidden && pick.camVisible);
  ok('lista as câmeras com nome', pick.cams.length === 2 && pick.cams.every((t) => t && !/^Câmera \d$/.test(t)), pick.cams.join(' | '));
  ok('microfone começa em "Sem microfone"', /^Sem microfone/.test(pick.mics[0]) && pick.mics.length >= 2, pick.mics.join(' | '));
  ok('prévia na qualidade escolhida (1080p)', pick.size.width === 1920 && pick.size.height === 1080, `${pick.size.width}x${pick.size.height}@${pick.size.frameRate}`);

  // troca de câmera
  const otherCam = await a.eval(`[...$('camSel').options].find((o) => !o.selected).value`);
  await a.eval(`$('camSel').value = ${JSON.stringify(otherCam)}; $('camSel').dispatchEvent(new Event('change')); true`);
  await a.until(`CAM.stream && CAM.stream.getVideoTracks()[0].getSettings().deviceId === ${JSON.stringify(otherCam)}`, 10000, 'trocou de câmera');
  ok('trocar de câmera na lista troca a prévia', true);
  // volta pra fake_device_0 (a fake_device_1 imita câmera de profundidade Y16, que nenhum codificador aceita)
  const cam0 = await a.eval(`[...$('camSel').options].find((o) => o.text === 'fake_device_0').value`);
  await a.eval(`$('camSel').value = ${JSON.stringify(cam0)}; $('camSel').dispatchEvent(new Event('change')); true`);
  await a.until(`CAM.stream && CAM.stream.getVideoTracks()[0].getSettings().deviceId === ${JSON.stringify(cam0)}`, 10000, 'voltou pra câmera 0');

  // escolhe um microfone e transmite
  const mic = await a.eval(`[...$('micSel').options].map((o) => o.value).find((v) => v && v !== 'default')`);
  await a.eval(`$('micSel').value = ${JSON.stringify(mic)}; $('micSel').dispatchEvent(new Event('change')); $('pickGo').click(); true`);
  await a.until('S.localStream && S.cam', 10000, 'Ana transmitindo a câmera');
  const aState = await a.eval(`({ pickerHidden: $('picker').classList.contains('hidden'), audio: S.audioMode, tracks: S.localStream.getTracks().map((t) => t.kind + ':' + t.readyState),
    hint: $('shareHint').textContent, selfCam: $('selfBox').classList.contains('cam'), btn: $('voiceShare').textContent,
    savedCam: store('tav-cam'), savedMic: store('tav-mic'), camStreamLeft: CAM.stream })`);
  console.log(JSON.stringify(aState));
  ok('transmitindo câmera + microfone', aState.pickerHidden && aState.audio === 'mic' && aState.tracks.slice().sort().join() === 'audio:live,video:live');
  ok('painel mostra "Câmera ao vivo" e prévia espelhada', /Câmera ao vivo/.test(aState.hint) && aState.selfCam && aState.btn === 'Parar');
  ok('lembra câmera e microfone escolhidos', aState.savedCam === cam0 && aState.savedMic === mic);

  // ---- Bia vê o cartão da câmera e assiste ----
  await b.until('[...S.view.values()].some((p) => p.name === "Ana" && p.sharing && p.cam)', 10000, 'Bia sabe que é câmera');
  const card = await b.eval(`document.querySelector('.card-stream .cs-aud').textContent`);
  ok('cartão diz "câmera · com som"', card === 'câmera · com som', card);
  const idA = await b.eval(`[...S.view].find(([, p]) => p.name === 'Ana')[0]`);
  await b.eval(`watch(${JSON.stringify(idA)}); true`);
  await b.until(`S.tiles.has(${JSON.stringify(idA)}) && S.tiles.get(${JSON.stringify(idA)}).video.srcObject && S.tiles.get(${JSON.stringify(idA)}).video.srcObject.getVideoTracks().length`, 30000, 'Bia recebeu a câmera');
  const hasPopBtn = await b.eval(`!!S.tiles.get(${JSON.stringify(idA)}).el.querySelector('.ib.pop')`);
  ok('a tela da Ana tem o botão de janela separada', hasPopBtn);

  // ---- janela separada ----
  await b.eval(`S.tiles.get(${JSON.stringify(idA)}).el.querySelector('.ib.pop').click(); true`);
  await b.until('POPS.size === 1', 5000, 'janela aberta');
  await sleep(1500);
  const pop = await b.eval(`(() => { const p = [...POPS.values()][0]; const v = p.win.document.getElementById('v');
    return { title: p.win.document.title, hasVideo: !!v, src: !!(v && v.srcObject), muted: v && v.muted,
      same: v && v.srcObject === S.tiles.get(p.id).video.srcObject, kids: p.win.document.body.children.length,
      bg: getComputedStyle(p.win.document.body).backgroundColor }; })()`);
  console.log(JSON.stringify(pop));
  ok('janela limpa: só o vídeo, mudo, mesma imagem', pop.hasVideo && pop.src && pop.muted && pop.same && pop.kids === 1);
  ok('título da janela "ScreenPLAY - Ana"', pop.title === 'ScreenPLAY - Ana', pop.title);
  const tlist = await targets(9312);
  const popTarget = tlist.find((t) => t.type === 'page' && t.title === 'ScreenPLAY - Ana');
  ok('o Windows vê a janela com esse título', !!popTarget, tlist.map((t) => t.title).join(' | '));

  // Quadros chegando na janela separada (ela está fora da tela, como se estivesse atrás de outras janelas)
  const frames = await b.eval(`new Promise((res) => { const v = [...POPS.values()][0].win.document.getElementById('v'); let n = 0;
    const tick = () => { n++; v.requestVideoFrameCallback(tick); }; v.requestVideoFrameCallback(tick);
    setTimeout(() => res({ n, w: v.videoWidth, h: v.videoHeight, rs: v.readyState }), 3000); })`, 10000);
  console.log('quadros na janela separada em 3 s:', JSON.stringify(frames));
  ok('a janela separada recebe quadros (fora da tela)', frames.n >= 30, `${frames.n} quadros, ${frames.w}x${frames.h}`);

  // ---- Ana para e volta: a janela volta sozinha ----
  await a.eval('stopShare(); true');
  await b.until(`(() => { const v = [...POPS.values()][0].win.document.getElementById('v'); return !v.srcObject; })()`, 10000, 'janela ficou preta');
  ok('Ana parou: janela fica preta (sem texto)', true);
  await a.eval(`store('tav-pick-kind', 'camera'); startShare(); true`);
  await a.until('CAM.stream', 15000, 'prévia de novo');
  await a.eval(`$('pickGo').click(); true`);
  await a.until('S.localStream && S.cam', 10000, 'Ana transmitindo de novo');
  await b.until(`(() => { const p = [...POPS.values()][0]; const v = p.win.document.getElementById('v'); return v.srcObject && v.readyState >= 2; })()`, 30000, 'janela voltou sozinha');
  ok('Ana voltou: a janela volta sozinha, sem clicar em Assistir', true);

  // ---- Ana sai e entra de novo na sala (outro id): a janela continua seguindo a Ana ----
  await a.eval('leaveRoom(); true');
  await b.until('S.view.size === 1', 30000, 'Bia viu a Ana sair');
  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou de novo');
  await a.eval(`store('tav-pick-kind', 'camera'); startShare(); true`);
  await a.until('CAM.stream', 15000, 'prévia 3');
  await a.eval(`$('pickGo').click(); true`);
  await b.until(`(() => { const p = [...POPS.values()][0]; const v = p.win.document.getElementById('v'); return p.id !== ${JSON.stringify(idA)} && v.srcObject && v.readyState >= 2; })()`, 45000, 'janela seguiu a Ana com id novo');
  ok('Ana saiu e voltou à sala: a mesma janela pega a câmera dela de novo', true);

  // ---- Parar de assistir fecha a janela ----
  const idA2 = await b.eval(`[...POPS.values()][0].id`);
  const popWin = await b.eval(`window.__w = [...POPS.values()][0].win; true`);
  await b.eval(`unwatch(${JSON.stringify(idA2)}); true`);
  await sleep(800);
  const after = await b.eval(`({ pops: POPS.size, closed: window.__w.closed, tiles: S.tiles.size })`);
  ok('"Parar de assistir" fecha a janela separada', after.pops === 0 && after.closed && after.tiles === 0, JSON.stringify(after));
  await sleep(3500);
  const rewatch = await b.eval(`S.watching.size + S.tiles.size`);
  ok('e não volta a assistir sozinho depois disso', rewatch === 0);

  // ---- seletor: trocar de aba desliga a câmera da prévia ----
  await a.eval('stopShare(); store("tav-pick-kind", "camera"); startShare(); true');
  await a.until('CAM.stream', 15000, 'prévia 4');
  await a.eval(`document.querySelector('#picker .tab[data-kind="screen"]').click(); true`);
  await sleep(300);
  const sw = await a.eval(`({ cam: !!CAM.stream, grid: !$('srcGrid').classList.contains('hidden'), camHidden: $('camPick').classList.contains('hidden') })`);
  ok('voltar para "Tela inteira" desliga a câmera da prévia', !sw.cam && sw.grid && sw.camHidden, JSON.stringify(sw));
  await a.eval(`document.querySelector('#picker .tab[data-kind="camera"]').click(); true`);
  await a.until('CAM.stream', 15000, 'prévia 5');
  await a.eval(`$('pickCancel').click(); true`);
  await sleep(300);
  const cancel = await a.eval(`({ cam: !!CAM.stream, sharing: !!S.localStream, hidden: $('picker').classList.contains('hidden') })`);
  ok('Cancelar desliga a câmera e não transmite', !cancel.cam && !cancel.sharing && cancel.hidden, JSON.stringify(cancel));

  const errs = [A, B].flatMap((x) => x.page.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.exception && e.params.exceptionDetails.exception.description || e.params.exceptionDetails.text));
  ok('nenhum erro de JavaScript', errs.length === 0, errs.slice(0, 3).join(' / '));
} catch (err) {
  console.log('ERRO NO TESTE:', err.message);
  results.push('ERRO ' + err.message);
} finally {
  kill(A); kill(B);
  console.log('\n' + results.join('\n'));
}
