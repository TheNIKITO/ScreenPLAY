// Abre a versão atual do ScreenPLAY (Electron, a empacotada em dist) invisível e muda, com a conta de mentira ligada ao mesmo servidor do Rust.
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';
const { mockScript, Page, targets, kill, sleep } = await import('../../tools/teste/cdp.mjs');
export { kill, sleep };
export async function token(contas, email) {
  const r = await (await fetch(`http://127.0.0.1:${contas}/v1/accounts:signInWithPassword`, { method: 'POST', body: JSON.stringify({ email, password: 'segredo1', returnSecureToken: true }) })).json();
  if (!r.idToken) throw new Error(`sem ficha de ${email}: ${JSON.stringify(r)}`); return r.idToken;
}
// real = captura a tela de verdade (senão, a tela falsa do Chromium). ficha = de token(): o Rust confere a assinatura dela.
// rele = endereço do serviço de ajuda (rele.mjs); com ele, só conecta passando por lá, como quem tem internet fechada.
export async function abre({ perfil, porta, uid, nick, sala, ficha, real = false, rele = '', extra = [], exe = fileURLToPath(new URL('../../dist/win-unpacked/ScreenPLAY.exe', import.meta.url)) }) {
  const env = { ...process.env, TAV_PROFILE: `${perfil}g`, TAV_NO_DISCORD: '1', TAV_POP_AT: '-24000,-24000', TAV_HIDDEN: '1', TAV_UPDATE_URL: 'http://127.0.0.1:9/', TAV_RELAY_URL: rele || 'http://127.0.0.1:9/' }; delete env.ELECTRON_RUN_AS_NODE;
  // TAV_UPDATE_URL: sem isso a 2.1.0 acha a versão nova no GitHub e instala por cima do ScreenPLAY de verdade deste PC.
  const falso = real ? [] : ['--use-fake-device-for-media-stream=device-count=2', '--use-fake-ui-for-media-stream'];
  const proc = spawn(exe, [`--remote-debugging-port=${porta}`, '--mute-audio', ...falso, ...extra], { env, stdio: 'ignore' });
  let page = null;
  for (let i = 0; i < 80 && !page; i++) { await sleep(400); try { const t = (await targets(porta)).find((x) => x.type === 'page' && /index\.html/.test(x.url)); if (t) page = await Page.open(t.webSocketDebuggerUrl); } catch { /* ainda abrindo */ } }
  if (!page) { kill({ proc }); throw new Error(`a versão atual não abriu (${perfil})`); }
  await page.send('Page.enable'); await page.send('Runtime.enable');
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `${mockScript({ uid, nick, room: sala })}
    if (${!!rele}) { const R = window.RTCPeerConnection; window.RTCPeerConnection = class extends R { constructor(c, ...a) { super({ ...c, iceTransportPolicy: 'relay' }, ...a); } }; }
    SPAuth.idToken = async () => ${JSON.stringify(ficha)};
    SPAuth.verifyToken = async (t) => { try { const p = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(t.split('.')[1].replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0)))); return { uid: p.user_id || p.sub, name: p.name }; } catch { return null; } };` });
  await page.send('Page.reload', { ignoreCache: true }); await sleep(1000);
  await page.until('typeof G !== "undefined" && G.list && G.list.size === 1', 30000, `${perfil}: grupo`);
  return { proc, page };
}
