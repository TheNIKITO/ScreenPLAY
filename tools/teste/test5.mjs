// Teste 5: transmissão que não trava — captura rápida (e o plano B), preferência no processador,
// prévia leve, quadro completo no começo e aviso do codificador do processador.
import { launch, kill, sleep, targets, Page } from './cdp.mjs';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const N = Number(process.env.SP_N) || 0;
const ROOM = 'testefps' + Math.random().toString(36).slice(2, 10);
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };
const NORMAL = 0;
const ACIMA = os.constants.priority.PRIORITY_ABOVE_NORMAL;

let A, B;
try {
  [A, B] = await Promise.all([
    launch({ profile: 'ca', port: 9311, uid: 'ua', nick: 'Ana', room: ROOM }),
    launch({ profile: 'cb', port: 9312, uid: 'ub', nick: 'Bia', room: ROOM }),
  ]);
  const a = A.page, b = B.page;
  const arquivo = path.join(os.tmpdir(), 'screenplay-ca' + (N || ''), 'settings.json');
  const salvo = () => { try { return JSON.parse(fs.readFileSync(arquivo, 'utf8')).gpuCapture; } catch { return undefined; } };
  const toasts = () => a.eval(`[...document.querySelectorAll('#toasts .toast')].map((t) => t.textContent).join(' | ')`);
  const semToasts = () => a.eval(`$('toasts').textContent = ''; true`);

  // ---- ajuste "Captura rápida" ----
  await a.eval(`tav.settingsSet({ gpuCapture: null })`);
  const st = await a.eval('tav.settingsGet()');
  ok('captura rápida ligada sozinha (este PC: só NVIDIA, Windows 11 24H2+)', st.gpuCapture === true && st.gpuCaptureNow === true, JSON.stringify([st.gpuCapture, st.gpuCaptureNow]));
  await a.eval(`openSettings('transmissao'); true`);
  await a.until(`$('setGpuCaptureNote').textContent.length > 10`, 5000, 'ajuste na tela');
  const ui = await a.eval(`({ vis: $('setGpuCaptureRow').offsetHeight > 20, on: $('setGpuCapture').checked, nota: $('setGpuCaptureNote').textContent })`);
  ok('ajuste aparece ligado, com a explicação', ui.vis && ui.on && /placa de vídeo/.test(ui.nota), ui.nota.slice(0, 60) + '…');
  await a.eval(`$('setGpuCapture').click(); true`);
  await a.until(`/Vai desligar/.test($('setGpuCaptureNote').textContent)`, 5000, 'aviso de reabrir');
  ok('desligar avisa que vale ao reabrir e fica salvo', salvo() === false, 'salvo: ' + salvo());
  await a.eval(`$('setGpuCapture').click(); true`);
  await a.until(`!/Vai/.test($('setGpuCaptureNote').textContent)`, 5000, 'voltou');
  ok('ligar de novo volta ao normal', salvo() === true);
  await a.eval('closeSettings(); true');

  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou');
  await b.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await b.until('S.entered && S.view.size === 2', 45000, 'Bia entrou');

  // ---- preferência no processador ----
  const v = await (await fetch(`http://127.0.0.1:${9311 + N * 10}/json/version`)).json();
  const br = await Page.open(v.webSocketDebuggerUrl);
  const procs = async () => (await br.send('SystemInfo.getProcessInfo')).processInfo.map((p) => { let pr = null; try { pr = os.getPriority(p.id); } catch {} return { tipo: p.type, id: p.id, pr }; }).filter((p) => p.pr !== null);
  const resumo = (l) => l.map((p) => `${p.tipo.split('.').pop()} ${p.pr}`).join(', ');
  const antes = await procs();
  ok('parado: prioridade normal', antes.filter((p) => p.tipo !== 'GPU').every((p) => p.pr === NORMAL), resumo(antes));
  const share = async (enc = 'gpu') => {
    await a.eval(`store('tav-pick-kind', 'screen'); store('tav-pick-all', '0'); store('tav-audio', '0'); store('tav-quality', '1080-30'); store('tav-encoder', '${enc}'); startShare(); true`);
    await a.until(`picker && picker.picked.length && !$('pickGo').disabled`, 15000, 'seletor de telas');
    await a.send('Runtime.evaluate', { expression: `$('pickGo').click()`, userGesture: true });
    await a.until('S.localStream && !S.cam', 15000, 'Ana transmitindo');
  };
  await share();
  await sleep(800);
  const durante = await procs();
  ok('transmitindo: todos os processos na frente do jogo', durante.length >= 4 && durante.every((p) => p.pr <= ACIMA), resumo(durante));
  const aba = durante.find((p) => p.tipo === 'renderer');
  os.setPriority(aba.id, NORMAL);   // o Chromium faz isso sozinho quando a janela é minimizada
  await sleep(3600);
  ok('se o Chromium baixar, o app sobe de novo', os.getPriority(aba.id) <= ACIMA, String(os.getPriority(aba.id)));

  // ---- prévia leve ----
  const pv = await a.eval(`({ previa: $('selfPreview').srcObject.getVideoTracks()[0].getSettings().frameRate, envio: S.localStream.getVideoTracks()[0].getSettings().frameRate, mesma: $('selfPreview').srcObject.getVideoTracks()[0] === S.localStream.getVideoTracks()[0], w: $('selfPreview').videoWidth })`);
  ok('prévia a 5 quadros por segundo sem mexer no envio', pv.previa === 5 && pv.envio >= 29 && !pv.mesma && pv.w > 0, JSON.stringify(pv));

  // ---- quadro completo logo no começo ----
  const idA = await b.eval(`[...S.view].find(([, p]) => p.name === 'Ana')[0]`);
  await b.eval(`watch(${JSON.stringify(idA)}); true`);
  await b.until(`S.tiles.size === 1 && [...S.tiles.values()][0].video.videoWidth > 0`, 30000, 'Bia recebe');
  await sleep(2500);
  const kf = await b.eval(`(async () => { for (const x of (await [...S.tiles.values()][0].call.peerConnection.getStats()).values()) if (x.type === 'inbound-rtp' && x.kind === 'video') return { completos: x.keyFramesDecoded, quadros: x.framesDecoded, pediu: x.pliCount }; })()`);
  ok('amigo recebe os quadros completos do começo sem precisar pedir', kf.completos >= 3 && kf.pediu === 0 && kf.quadros > 30, JSON.stringify(kf));

  // ---- parar ----
  await a.eval('globalThis.__pv = previews.slice(); stopShare(); true');
  await sleep(700);
  const fim = await a.eval(`({ n: globalThis.__pv.length, vivos: globalThis.__pv.filter((t) => t.readyState === 'live').length, resto: previews.length, src: $('selfPreview').srcObject === null })`);
  ok('parar desliga a prévia também (não fica capturando)', fim.n === 1 && fim.vivos === 0 && fim.resto === 0 && fim.src, JSON.stringify(fim));
  const depois = await procs();
  ok('parou: prioridade volta ao normal', depois.filter((p) => p.tipo !== 'GPU').every((p) => p.pr === NORMAL), resumo(depois));

  // ---- plano B: a captura caiu sozinha ----
  const cair = `(() => { const t = S.localStream.getVideoTracks()[0]; t.stop(); t.dispatchEvent(new Event('ended')); return true; })()`;
  await share();
  await semToasts();
  await a.eval(`S.screens[0].id = 'screen:999999:0'; ${cair}`);
  await sleep(2500);
  ok('monitor desconectado: para sem culpar a captura rápida', !(await a.eval('!!S.localStream')) && !/captura/i.test(await toasts()) && salvo() === true, await toasts());
  await share();
  await semToasts();
  await a.eval(`S.since.share = Date.now() - 60000; ${cair}`);
  await a.until(`/parou sozinha/.test($('toasts').textContent)`, 8000, 'aviso de que parou');
  ok('caiu no meio da transmissão: avisa e não desliga a captura rápida', salvo() === true, await toasts());
  await share();
  await semToasts();
  await a.eval(cair);
  await a.until(`/captura rápida não funcionou/.test($('toasts').textContent)`, 8000, 'aviso do plano B');
  ok('caiu logo no começo: desliga a captura rápida e avisa', salvo() === false && !(await a.eval('!!S.localStream')), (await toasts()).slice(0, 70) + '…');
  await a.eval(`tav.settingsSet({ gpuCapture: null })`);

  // ---- câmera: prévia normal ----
  await a.eval(`store('tav-pick-kind', 'camera'); store('tav-mic', ''); startShare(); true`);
  await a.until('CAM.stream', 15000, 'câmera');
  await a.eval(`$('pickGo').click(); true`);
  await a.until('S.localStream && S.cam', 10000, 'Ana na câmera');
  ok('a câmera continua com a prévia lisa', await a.eval(`previews.length === 0 && $('selfPreview').srcObject.getVideoTracks()[0] === S.localStream.getVideoTracks()[0]`));
  await a.eval('stopShare(); true');

  // ---- codificador do processador sem fôlego ----
  await share('cpu');
  await semToasts();
  await b.until('[...S.view.values()].some((p) => p.sharing && !p.cam)', 10000, 'Bia vê de novo');
  await b.eval(`watch(${JSON.stringify(idA)}); true`);
  await a.until(`S.encoderUsed === 'cpu'`, 20000, 'codificando no processador');
  await a.eval(`S.quality = { ...S.quality, fps: 1e6 }; true`);   // faz de conta que cada quadro estoura o tempo
  await a.until(`/não está dando conta/.test($('toasts').textContent)`, 20000, 'aviso do processador');
  await a.eval(`[...document.querySelectorAll('#toasts .toast')].find((t) => /não está dando conta/.test(t.textContent)).click(); true`);
  ok('processador sem fôlego: avisa e o clique abre os ajustes', await a.eval(`!$('settings').classList.contains('hidden') && $('setEncoder').offsetHeight > 0`));
  await a.eval('closeSettings(); stopShare(); true');
  br.close();
} catch (err) {
  ok('sem erro no meio do teste', false, err.message);
} finally {
  kill(A); kill(B);
}
const bad = results.filter((r) => r.startsWith('FALHOU')).length;
console.log(`\n${results.length - bad} de ${results.length} passaram`);
process.exit(bad ? 1 : 0);
