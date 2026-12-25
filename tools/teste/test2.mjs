// Teste 2: transmitir a tela continua igual; fotos; fechar o app fecha a janela separada.
import { launch, kill, sleep, targets, Page } from './cdp.mjs';
import { execSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const OUT = process.argv[2];
const ROOM = 'testecam' + Math.random().toString(36).slice(2, 10);
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };
const shot = async (page, file, w, h) => {
  await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false });
  await sleep(600);
  const r = await page.send('Page.captureScreenshot', { format: 'png' }, 15000);
  fs.writeFileSync(file, Buffer.from(r.data, 'base64'));
};

let A, B;
try {
  [A, B] = await Promise.all([
    launch({ profile: 'ca', port: 9311, uid: 'ua', nick: 'Ana', room: ROOM }),
    launch({ profile: 'cb', port: 9312, uid: 'ub', nick: 'Bia', room: ROOM }),
  ]);
  const a = A.page, b = B.page;
  await a.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await a.until('S.entered', 45000, 'Ana entrou');
  await b.eval(`joinStream('gteste', { id: '${ROOM}', name: 'Sala' }); true`);
  await b.until('S.entered && S.view.size === 2', 45000, 'Bia entrou');

  // ---- tela inteira (como antes) ----
  await a.eval(`store('tav-pick-kind', 'screen'); store('tav-pick-all', '0'); store('tav-audio', '0'); startShare(); true`);
  await a.until(`picker && picker.picked.length && !$('pickGo').disabled`, 15000, 'seletor de telas carregou');
  const scr = await a.eval(`({ tab: document.querySelector('#picker .tab.active').dataset.kind, cards: document.querySelectorAll('#srcGrid .src').length, cam: !!CAM.stream, camHidden: $('camPick').classList.contains('hidden') })`);
  ok('seletor abre em "Tela inteira" com as telas e sem ligar a câmera', scr.tab === 'screen' && scr.cards > 0 && !scr.cam && scr.camHidden, JSON.stringify(scr));
  await a.eval(`$('pickGo').click(); true`);
  await a.until('S.localStream && !S.cam', 15000, 'Ana transmitindo a tela');
  const hint = await a.eval(`$('shareHint').textContent + ' | cam=' + $('selfBox').classList.contains('cam')`);
  ok('painel mostra "Ao vivo" (sem "Câmera") e prévia sem espelho', /^● Ao vivo/.test(hint) && /cam=false/.test(hint), hint);
  await b.until('[...S.view.values()].some((p) => p.name === "Ana" && p.sharing && !p.cam)', 10000, 'Bia vê a tela (não câmera)');
  const card = await b.eval(`document.querySelector('.card-stream .cs-aud').textContent`);
  ok('cartão da tela continua "sem som" (sem "câmera")', card === 'sem som', card);
  const idA = await b.eval(`[...S.view].find(([, p]) => p.name === 'Ana')[0]`);
  await b.eval(`watch(${JSON.stringify(idA)}); true`);
  await b.until(`S.tiles.has(${JSON.stringify(idA)}) && S.tiles.get(${JSON.stringify(idA)}).video.videoWidth > 0`, 30000, 'Bia recebe a tela');
  const w = await b.eval(`S.tiles.get(${JSON.stringify(idA)}).video.videoWidth + 'x' + S.tiles.get(${JSON.stringify(idA)}).video.videoHeight`);
  ok('transmitir a tela continua funcionando', true, w);
  await a.eval('stopShare(); true');
  await b.until('S.tiles.size === 0', 15000, 'tela some ao parar');

  // ---- foto 1: aba Câmera do seletor (Ana) ----
  await a.eval(`store('tav-pick-kind', 'camera'); store('tav-mic', ''); startShare(); true`);
  await a.until('CAM.stream', 15000, 'prévia');
  await sleep(1200);
  if (OUT) {
    try { await shot(a, `${OUT}/1-aba-camera.png`, 1280, 760); ok('foto da aba Câmera', true); } catch (e) { ok('foto da aba Câmera', false, e.message); }
  }
  await a.eval(`$('pickGo').click(); true`);
  await a.until('S.localStream && S.cam', 10000, 'Ana na câmera');
  await b.until('[...S.view.values()].some((p) => p.sharing && p.cam)', 10000, 'Bia vê a câmera');
  await b.eval(`watch(${JSON.stringify(idA)}); true`);
  await b.until(`S.tiles.has(${JSON.stringify(idA)}) && S.tiles.get(${JSON.stringify(idA)}).video.videoWidth > 0`, 30000, 'Bia recebe a câmera');
  await b.eval(`popOut(${JSON.stringify(idA)}); true`);
  await b.until(`POPS.size === 1 && [...POPS.values()][0].win.document.getElementById('v').videoWidth > 0`, 10000, 'janela separada com imagem');
  await sleep(1500);

  // ---- foto 2: a janela separada (Bia) ----
  if (OUT) {
    try {
      const t = (await targets(9312)).find((x) => x.type === 'page' && x.title === 'ScreenPLAY - Ana');
      const p = await Page.open(t.webSocketDebuggerUrl);
      const r = await p.send('Page.captureScreenshot', { format: 'png' }, 15000);
      fs.writeFileSync(`${OUT}/2-janela-obs.png`, Buffer.from(r.data, 'base64'));
      p.close();
      ok('foto da janela separada', true);
    } catch (e) { ok('foto da janela separada', false, e.message); }
  }

  // ---- fechar o app (botão X) com a janela separada aberta: tudo fecha ----
  const pid = B.proc.pid;
  const ps = `
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class W { public delegate bool P(IntPtr h, IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
[DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
"@
$hit = $null
[W]::EnumWindows({ param($h, $l) $p = 0; [void][W]::GetWindowThreadProcessId($h, [ref]$p)
  if ($p -eq ${pid} -and [W]::IsWindowVisible($h)) { $sb = New-Object Text.StringBuilder 256; [void][W]::GetWindowText($h, $sb, 256)
    if ($sb.ToString() -eq 'ScreenPLAY') { $script:hit = $h } }
  return $true }, [IntPtr]::Zero) | Out-Null
if ($hit) { [void][W]::PostMessage($hit, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero); 'fechou' } else { 'sem janela' }`;
  const psFile = path.join(os.tmpdir(), 'screenplay-close-win.ps1');
  fs.writeFileSync(psFile, ps, 'utf8');
  const r = execSync(`powershell -NoProfile -ExecutionPolicy Bypass -File "${psFile}"`).toString().trim();
  let gone = false;
  for (let i = 0; i < 30 && !gone; i++) { await sleep(250); gone = B.proc.exitCode !== null; }
  ok('fechar o app com a janela separada aberta fecha tudo', r === 'fechou' && gone, `${r}, saiu=${gone}`);

  const errs = [A].flatMap((x) => x.page.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.text));
  ok('nenhum erro de JavaScript', errs.length === 0, errs.slice(0, 3).join(' / '));
} catch (err) {
  console.log('ERRO NO TESTE:', err.message);
  results.push('ERRO ' + err.message);
} finally {
  kill(A); kill(B);
  console.log('\n' + results.join('\n'));
}
