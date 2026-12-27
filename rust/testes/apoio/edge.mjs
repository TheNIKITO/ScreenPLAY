// Um Edge invisível, mudo e de perfil próprio no papel do navegador do OBS (os dois são Chromium).
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
const { Page, sleep } = await import('../../../tools/teste/cdp.mjs');
export async function edge(porta) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-edge-'));
  const p = spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', ['--headless=new', '--mute-audio', `--remote-debugging-port=${porta}`, `--user-data-dir=${dir}`, '--autoplay-policy=no-user-gesture-required', '--no-first-run', 'about:blank'], { stdio: 'ignore', windowsHide: true });
  for (let i = 0; i < 60; i++) { try { await fetch(`http://127.0.0.1:${porta}/json/version`); break; } catch { await sleep(250); } }
  return {
    async abre(url) { const t = await (await fetch(`http://127.0.0.1:${porta}/json/new?${encodeURIComponent(url)}`, { method: 'PUT' })).json(); const g = await Page.open(t.webSocketDebuggerUrl); await g.send('Runtime.enable'); g.frente = () => g.send('Page.bringToFront'); g.some = () => fetch(`http://127.0.0.1:${porta}/json/close/${t.id}`); return g; },
    fecha() { try { execFileSync('taskkill', ['/PID', String(p.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} setTimeout(() => { try { fs.rmSync(dir, { recursive: true, force: true }); } catch {} }, 700); },
  };
}
export const VIVO = `document.getElementById('v').videoWidth > 0 && !document.getElementById('v').classList.contains('off')`, VAZIO = `document.getElementById('v').classList.contains('off')`;
/** Quadros em 2 s, tamanho, faixas, e as cores no meio de cada casa de uma grade 3x2 de cada vídeo. */
export const QUADROS = `new Promise((res) => { const v = document.getElementById('v'); if (!v.srcObject) return res({ n: 0, w: 0, on: false });
  let n = 0; const tick = () => { n++; v.requestVideoFrameCallback(tick); }; v.requestVideoFrameCallback(tick); const all = [...document.querySelectorAll('video')];
  setTimeout(() => res({ n: n / 2, w: v.videoWidth, h: v.videoHeight, on: !v.classList.contains('off'), faixas: v.srcObject.getTracks().map((t) => t.kind).sort().join(','), videos: all.map((x) => x.videoWidth + 'x' + x.videoHeight),
    cores: all.map((x) => { const c = new OffscreenCanvas(x.videoWidth || 1, x.videoHeight || 1), g = c.getContext('2d'); g.drawImage(x, 0, 0); return [0,1,2,3,4,5].map((i) => [...g.getImageData(c.width * ((i % 3) + .5) / 3, c.height * ((i / 3 | 0) + .5) / 2, 1, 1).data].slice(0, 3)); }) }), 2000); })`;
