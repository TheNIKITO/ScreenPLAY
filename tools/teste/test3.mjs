// Teste 3: links para o OBS (Fonte de navegador). Um Edge invisível (headless, perfil separado)
// faz o papel do navegador do OBS — os dois são Chromium.
import { launch, kill, sleep, Page } from './cdp.mjs';
import { spawn, execSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

const EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const EDGE_PORT = 9330;
const ROOM = 'testeobs' + Math.random().toString(36).slice(2, 10);
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };

async function edgeTab(url) {
  const r = await fetch(`http://127.0.0.1:${EDGE_PORT}/json/new?${encodeURIComponent(url)}`, { method: 'PUT' });
  const t = await r.json();
  const p = await Page.open(t.webSocketDebuggerUrl);
  await p.send('Runtime.enable');
  return p;
}
// Quadros chegando na página do OBS em 2 s
const FRAMES = `new Promise((res) => { const v = document.getElementById('v'); if (!v.srcObject) return res({ n: 0, w: 0, on: false });
  let n = 0; const tick = () => { n++; v.requestVideoFrameCallback(tick); }; v.requestVideoFrameCallback(tick);
  setTimeout(() => res({ n, w: v.videoWidth, h: v.videoHeight, on: !v.classList.contains('off'),
    kinds: v.srcObject.getTracks().map((t) => t.kind).sort().join(',') }), 2000); })`;
const SENT = `(async () => { const out = []; for (const s of OBS.sessions.values()) { if (!s.pc) continue;
  (await s.pc.getStats()).forEach((r) => { if (r.type === 'outbound-rtp' && r.kind === 'video') out.push((r.encoderImplementation || '?') + ' ' + (r.frameWidth || 0)); });
  const c = [...(await s.pc.getStats()).values()].find((r) => r.type === 'codec' && /video/.test(r.mimeType)); if (c) out.push(c.mimeType); } return out.join(' | '); })()`;

let A, B, edge;
try {
  [A, B] = await Promise.all([
    launch({ profile: 'ca', port: 9311, uid: 'ua', nick: 'Ana', room: ROOM }),
    launch({ profile: 'cb', port: 9312, uid: 'ub', nick: 'Bia', room: ROOM }),
  ]);
  const a = A.page, b = B.page;
  const edgeDir = path.join(os.tmpdir(), 'screenplay-teste-edge');
  edge = spawn(EDGE, ['--headless=new', `--remote-debugging-port=${EDGE_PORT}`, `--user-data-dir=${edgeDir}`,
    '--autoplay-policy=no-user-gesture-required', '--no-first-run', 'about:blank'], { stdio: 'ignore' });

  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou');
  await b.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await b.until('S.entered && S.view.size === 2', 45000, 'Bia entrou');

  const linkA = await a.eval(`obsLink('eu')`);
  const linkB = await b.eval(`obsLink('u/ua')`);
  console.log(linkA, '\n', linkB);
  ok('cada cópia tem seu link (portas diferentes)', /^http:\/\/127\.0\.0\.1:4783\d\/eu\?k=[a-f0-9]{32}$/.test(linkA) && /\/u\/ua\?k=/.test(linkB) && new URL(linkA).port !== new URL(linkB).port);

  // ---- segurança ----
  const base = new URL(linkA).origin;
  const st = async (url, opts) => (await fetch(url, opts)).status;
  const noKey = await st(`${base}/eu`);
  const badKey = await st(`${base}/eu?k=${'0'.repeat(32)}`);
  const goodKey = await st(linkA);
  const evil = await st(`${base}/s`, { method: 'POST', headers: { Origin: 'https://site-qualquer.com', 'Content-Type': 'application/json' }, body: '{}' });
  ok('sem a chave (ou de outro site) não abre', noKey === 403 && badKey === 403 && evil === 403 && goodKey === 200, `${noKey} ${badKey} ${evil} / com chave ${goodKey}`);
  const k = await a.eval('store("tav-x"), OBS.info.key');
  ok('o link usa a chave salva no PC', linkA.endsWith(k));

  // ---- link aberto ANTES de transmitir: fica transparente ----
  for (let i = 0; i < 40; i++) { try { await fetch(`http://127.0.0.1:${EDGE_PORT}/json/version`); break; } catch { await sleep(250); } }
  const obsEu = await edgeTab(linkA);
  const obsBia = await edgeTab(linkB);
  await sleep(2500);
  const before = await obsEu.eval(FRAMES);
  ok('sem câmera ligada: a fonte fica vazia (transparente)', before.n === 0 && !before.on, JSON.stringify(before));
  const sesA = await a.eval('[...OBS.sessions.values()].map((s) => s.slot).join()');
  ok('o ScreenPLAY viu o OBS conectar', sesA === 'eu', sesA);

  // ---- Ana liga a câmera (com microfone) ----
  await a.eval(`store('tav-pick-kind', 'camera'); startShare(); true`);
  await a.until('CAM.stream', 15000, 'prévia');
  await a.eval(`(() => { const o = [...$('camSel').options].find((x) => x.text === 'fake_device_0'); if (!o.selected) { $('camSel').value = o.value; $('camSel').dispatchEvent(new Event('change')); } return true; })()`);
  await sleep(1200);
  await a.until('CAM.stream', 15000, 'prévia 0');
  await a.eval(`$('micSel').value = [...$('micSel').options].map((o) => o.value).find((v) => v && v !== 'default'); $('pickGo').click(); true`);
  await a.until('S.localStream && S.cam', 10000, 'Ana na câmera');
  await obsEu.send('Page.bringToFront');   // no Edge invisível só a aba da frente desenha (no OBS cada fonte é visível)
  await obsEu.until(`document.getElementById('v').videoWidth > 0`, 15000, 'OBS recebeu a câmera da Ana');
  const eu = await obsEu.eval(FRAMES);
  ok('/eu: a sua câmera chega no OBS com o app minimizado', eu.n >= 25 && eu.w === 1920 && eu.on, `${eu.n} quadros em 2 s, ${eu.w}x${eu.h}`);
  ok('/eu: só imagem (o seu microfone o OBS já pega direto)', eu.kinds === 'video', eu.kinds);
  ok('botão "Link OBS" aparece na sua prévia', await a.eval(`!$('selfObs').classList.contains('hidden')`));
  console.log('Ana → OBS:', await a.eval(SENT));

  // ---- câmera da Ana no OBS da Bia: o link já estava aberto, a Bia nem clicou em Assistir ----
  await b.until(`S.tiles.size === 1`, 30000, 'Bia começou a assistir sozinha por causa do link');
  ok('link do amigo aberto no OBS: começa a assistir sozinho', true);
  await obsBia.send('Page.bringToFront');
  await obsBia.until(`document.getElementById('v').videoWidth > 0`, 20000, 'OBS da Bia recebeu a Ana');
  const amigo = await obsBia.eval(FRAMES);
  ok('/u/<amigo>: a câmera do amigo chega no OBS', amigo.n >= 25 && amigo.w === 1920, `${amigo.n} quadros, ${amigo.w}x${amigo.h}`);
  ok('/u/<amigo>: com o som dele', amigo.kinds === 'audio,video', amigo.kinds);
  console.log('Bia → OBS:', await b.eval(SENT));
  ok('a imagem da Ana tem o botão de link do OBS', await b.eval(`!!document.querySelector('.tile .ib.obs')`));

  // ---- Ana para e volta: o OBS volta sozinho ----
  await a.eval('stopShare(); true');
  await obsEu.until(`document.getElementById('v').classList.contains('off')`, 10000, 'OBS da Ana vazio');
  await obsBia.until(`document.getElementById('v').classList.contains('off')`, 15000, 'OBS da Bia vazio');
  ok('Ana parou: as duas fontes ficam vazias', true);
  await a.eval(`startShare(); true`);
  await a.until('CAM.stream', 15000, 'prévia 2');
  await a.eval(`$('pickGo').click(); true`);
  await obsEu.send('Page.bringToFront');
  await obsEu.until(`document.getElementById('v').videoWidth > 0 && !document.getElementById('v').classList.contains('off')`, 15000, 'OBS da Ana voltou');
  await obsBia.send('Page.bringToFront');
  await obsBia.until(`document.getElementById('v').videoWidth > 0 && !document.getElementById('v').classList.contains('off')`, 30000, 'OBS da Bia voltou');
  ok('Ana voltou: as duas fontes voltam sozinhas', true);

  // ---- Bia para de assistir de propósito: não volta sozinho até a Ana religar ----
  const idA = await b.eval(`[...S.tiles.keys()][0]`);
  await b.eval(`unwatch(${JSON.stringify(idA)}); true`);
  await sleep(4000);
  ok('"Parar de assistir" respeita a Bia (não volta sozinho)', await b.eval('S.tiles.size === 0 && S.watching.size === 0'));

  // ---- navegador sem H.264: cai pro VP8 ----
  const obsVp8 = await edgeTab(linkA + '&teste=vp8');
  await obsVp8.until(`document.getElementById('v').videoWidth > 0`, 15000, 'OBS sem H.264 recebeu');
  await sleep(2000);   // o VP8 (sem placa de vídeo) demora um pouco pra pegar o ritmo
  const v8 = await obsVp8.eval(FRAMES);
  const sent = await a.eval(SENT);
  ok('navegador sem H.264 também funciona (VP8)', v8.n >= 25 && /VP8/.test(sent), `${v8.n} quadros · ${sent}`);
  obsVp8.close();

  // ---- fechar o OBS (aba) limpa a conexão ----
  await fetch(`http://127.0.0.1:${EDGE_PORT}/json/close/${(await (await fetch(`http://127.0.0.1:${EDGE_PORT}/json/list`)).json()).find((t) => t.url.includes('teste=vp8'))?.id}`).catch(() => {});
  await a.until('OBS.sessions.size === 1', 8000, 'fechar a fonte no OBS desliga a conexão');
  ok('fechar a fonte no OBS desliga a conexão', true);

  const errs = [A, B].flatMap((x) => x.page.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.text));
  ok('nenhum erro de JavaScript', errs.length === 0, errs.slice(0, 3).join(' / '));
} catch (err) {
  console.log('ERRO NO TESTE:', err.message);
  results.push('ERRO ' + err.message);
} finally {
  kill(A); kill(B);
  // Fecha só o Edge de teste (pelo perfil separado), nunca o Edge de quem usa o PC.
  try {
    execSync(`powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \\"Name='msedge.exe'\\" | ` +
      `Where-Object { $_.CommandLine -like '*screenplay-teste-edge*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"`, { stdio: 'ignore' });
  } catch {}
  console.log('\n' + results.join('\n'));
}
