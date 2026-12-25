const { app, BrowserWindow, Menu, desktopCapturer, dialog, ipcMain, powerMonitor, powerSaveBlocker, screen, session, shell } = require('electron');
const { spawn, execFileSync } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const { autoUpdater } = require('electron-updater');
const presence = require('./discord');
const { linkPreview } = require('./link-preview');
const bigFiles = require('./big-files');

// Permite abrir duas cópias separadas no mesmo PC (útil para testar): TAV_PROFILE=b
if (process.env.TAV_PROFILE) {
  app.setPath('userData', path.join(app.getPath('temp'), 'screenplay-' + process.env.TAV_PROFILE));
}
app.setAppUserModelId('com.screenplay.app');
// Janela coberta por outras continua desenhando a imagem. Sem isso o Chromium "pausa" a janela
// separada quando ela fica atrás de outra, e o OBS (Captura de janela) pega a imagem congelada.
app.commandLine.appendSwitch('disable-features', 'CalculateNativeWinOcclusion');

const ICON = path.join(__dirname, 'assets', 'icon.png');
// Aplicativo "ScreenPLAY" no Discord Developer Portal (o nome dele aparece em "Jogando ScreenPLAY").
const DISCORD_APP_ID = '1562274053866127552';
const PRELOAD = path.join(__dirname, 'preload.js');
const CHECK_TIMEOUT = 15000;            // GitHub não respondeu: abre assim mesmo
const STALL_TIMEOUT = 30000;            // download parado: abre e termina em segundo plano
const RECHECK_EVERY = 30 * 60 * 1000;   // com o app aberto, procura de novo a cada 30 min

let splash = null;
let mainWin = null;
let allowClose = false;   // true = a página já se despediu (ou passou do tempo), pode fechar
function finishClose() {
  allowClose = true;
  if (mainWin && !mainWin.isDestroyed()) mainWin.close();
}
let splashState = { text: 'Iniciando…', progress: null, version: app.getVersion() };
let readyVersion = null;     // atualização baixada esperando reiniciar
let pendingSource = null;    // fonte escolhida no seletor, usada no próximo getDisplayMedia
let awakeBlocker = null;
let audioProc = null;        // ScreenPLAYAudio.exe (som app por app, sem o Discord)

// Aberto pelo Windows ao ligar o PC com "Abrir minimizado" ligado.
const launchedMinimized = process.argv.includes('--minimized');
// TAV_HIDDEN=1 nos testes: a janela existe (e desenha), mas transparente, fora da tela, sem barra de tarefas,
// sem Alt+Tab e sem nunca pegar o foco nem o mouse — quem está usando o PC não vê nada.
const HIDDEN = process.env.TAV_HIDDEN === '1';
const hiddenOpts = HIDDEN ? { x: -24000, y: -24000, opacity: 0, skipTaskbar: true, focusable: false, type: 'toolbar' } : {};
const RELEASES_URL = 'https://github.com/TheNIKITO/ScreenPLAY/releases';

// Configurações que o lado Windows precisa antes da página abrir (salvas em userData/settings.json).
let settings = { startMinimized: false, windowBg: '#0b0c0e', windowFg: '', obsKey: '', gpuCapture: null };
function settingsFile() { return path.join(app.getPath('userData'), 'settings.json'); }
function loadSettings() {
  try { settings = { ...settings, ...JSON.parse(fs.readFileSync(settingsFile(), 'utf8')) }; } catch { /* primeira vez */ }
}
function saveSettings() {
  try { fs.writeFileSync(settingsFile(), JSON.stringify(settings, null, 2)); } catch (err) { console.warn('[settings]', err.message); }
}
loadSettings();

// Captura rápida: o quadro da tela vai da captura para o codificador sem sair da placa de vídeo. Do jeito
// comum ele passa pelo processador; com o jogo usando tudo, cada captura demora, o Chromium espaça as
// próximas e a transmissão cai para poucos quadros por segundo. Vem desligado de fábrica no Chromium, então
// só liga sozinho onde foi testado: Windows 11 24H2 ou mais novo, só com placa NVIDIA. Nos outros PCs dá
// para ligar em Configurações. gpuCapture: null = automático; true/false = escolha da pessoa.
function onlyNvidia() {
  try {
    // O DirectX anota no registro as placas que viu desde que o Windows ligou (mesmo LastSeen da raiz).
    const out = execFileSync('reg', ['query', 'HKLM\\SOFTWARE\\Microsoft\\DirectX', '/s'], { encoding: 'utf8', windowsHide: true, timeout: 3000 });
    const seen = (/LastSeen\s+REG_QWORD\s+(0x[0-9a-f]+)/i.exec(out) || [])[1];
    const vendors = out.split(/\r?\n(?=HKEY_)/)
      .filter((key) => /^\s*HKEY_[^\r\n]*\\\{[0-9a-f-]+\}/i.test(key) && seen && key.includes(seen))
      .map((key) => Number((/VendorId\s+REG_DWORD\s+(0x[0-9a-f]+)/i.exec(key) || [])[1]))
      .filter((v) => v && v !== 0x1414);   // 0x1414 = placa "de mentira" do próprio Windows
    return vendors.length > 0 && vendors.every((v) => v === 0x10de);
  } catch { return false; }
}
let gpuCaptureAuto = null;
function gpuCaptureWanted() {
  if (typeof settings.gpuCapture === 'boolean') return settings.gpuCapture;
  if (gpuCaptureAuto === null) gpuCaptureAuto = process.platform === 'win32' && Number(os.release().split('.')[2]) >= 26100 && onlyNvidia();
  return gpuCaptureAuto;
}
const gpuCapture = gpuCaptureWanted();
if (gpuCapture) app.commandLine.appendSwitch('enable-features', 'WebRtcAllowWgcUsingTexture');

const isHex = (v) => typeof v === 'string' && /^#[0-9a-f]{6}$/i.test(v);
const windowBg = () => (isHex(settings.windowBg) ? settings.windowBg : '#0b0c0e');
// Os botões minimizar/maximizar/fechar ficam por cima da barra do topo, com as cores do tema.
// Quem veio de uma versão antiga ainda não tem a cor dos desenhos salva: escolhe pelo fundo.
function titleBar() {
  const color = windowBg();
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
  const light = r * 0.299 + g * 0.587 + b * 0.114 > 140;
  return { color, symbolColor: isHex(settings.windowFg) ? settings.windowFg : light ? '#121418' : '#f3f4f5', height: 45 };
}

// Iniciar com o Windows: só no app instalado (no modo de desenvolvimento abriria o Electron puro).
const canAutoStart = () => app.isPackaged;
const loginArgs = () => (settings.startMinimized ? ['--minimized'] : []);
function getAppSettings() {
  const openAtLogin = canAutoStart()
    ? app.getLoginItemSettings({ path: process.execPath, args: loginArgs() }).openAtLogin
    : false;
  return {
    openAtLogin, startMinimized: !!settings.startMinimized, canAutoStart: canAutoStart(), version: app.getVersion(),
    gpuCapture: gpuCaptureWanted(),   // o que vai valer na próxima vez que o app abrir
    gpuCaptureNow: gpuCapture,        // o que está valendo agora
  };
}
function setAppSettings(patch) {
  const before = getAppSettings();
  const old = JSON.stringify(settings);
  if (patch && typeof patch.startMinimized === 'boolean') settings.startMinimized = patch.startMinimized;
  if (patch && (typeof patch.gpuCapture === 'boolean' || patch.gpuCapture === null)) settings.gpuCapture = patch.gpuCapture;
  if (patch && isHex(patch.windowBg)) settings.windowBg = patch.windowBg;
  if (patch && isHex(patch.windowFg)) settings.windowFg = patch.windowFg;
  if (JSON.stringify(settings) !== old) {
    saveSettings();
    if (mainWin && !mainWin.isDestroyed()) { try { mainWin.setTitleBarOverlay(titleBar()); } catch {} }
  }
  const openAtLogin = patch && typeof patch.openAtLogin === 'boolean' ? patch.openAtLogin : before.openAtLogin;
  // Só mexe no "iniciar com o Windows" se a mudança for dele (trocar de cor não encosta nisso).
  const login = patch && (typeof patch.openAtLogin === 'boolean' || typeof patch.startMinimized === 'boolean');
  if (canAutoStart() && login) {
    // Mesmo nome de registro sempre: trocar "abrir minimizado" só reescreve a linha de comando.
    app.setLoginItemSettings({ openAtLogin, path: process.execPath, args: loginArgs() });
  }
  return getAppSettings();
}

// Apps que nunca entram no som da transmissão de tela inteira.
const AUDIO_EXCLUDE_NAMES = ['discord.exe', 'discordptb.exe', 'discordcanary.exe', 'screenplay.exe'];

// Uma janela só (como o Discord): abrir de novo só traz o app pra frente.
const gotLock = !!process.env.TAV_PROFILE || app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    const win = mainWin || splash;
    if (win && !win.isDestroyed()) {
      if (win.isMinimized()) win.restore();
      win.focus();
    }
  });
  app.whenReady().then(start);
  app.on('window-all-closed', () => app.quit());
  app.on('will-quit', () => {
    stopAppAudio();
    presence.stop();
  });
}

async function start() {
  Menu.setApplicationMenu(null);
  registerIpc();
  startObsServer();
  // TAV_NO_DISCORD=1 nos testes: as cópias de teste não mexem no status do Discord de quem usa o PC.
  if (!process.env.TAV_NO_DISCORD) presence.start(DISCORD_APP_ID, (msg) => console.log('[discord]', msg));
  registerDisplayMedia();
  createSplash();

  const minSplash = new Promise((r) => setTimeout(r, 1500));   // não pisca na tela
  const installing = await startupUpdate();
  if (installing) return;   // o app fecha, instala e abre de novo sozinho
  await minSplash;
  setSplash({ text: 'Iniciando…', progress: null });
  createMain();
  scheduleBackgroundChecks();
}

// ---------------- janelas ----------------
function lockDown(win) {
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  win.webContents.on('will-navigate', (e) => e.preventDefault());
}

// Janela separada com a imagem de uma pessoa (pra capturar no OBS). A página abre com
// window.open('about:blank', 'sp-pop-N') e monta o conteúdo ela mesma; qualquer outro window.open
// continua bloqueado. Sem "parent": assim ela não some quando a principal é minimizada.
const popOuts = new Set();
function allowPopOuts(win) {
  win.webContents.setWindowOpenHandler(({ url, frameName }) => {
    if (url !== 'about:blank' || !/^sp-pop-\d+$/.test(frameName || '')) return { action: 'deny' };
    // Testes: TAV_POP_AT=x,y abre a janela fora da tela (sem atrapalhar quem está usando o PC).
    const at = /^(-?\d+),(-?\d+)$/.exec(process.env.TAV_POP_AT || '');
    return {
      action: 'allow',
      overrideBrowserWindowOptions: {
        width: 960,
        height: 540,
        useContentSize: true,
        minWidth: 320,
        minHeight: 180,
        ...(at ? { x: Number(at[1]), y: Number(at[2]) } : {}),
        ...hiddenOpts,
        title: 'ScreenPLAY',
        backgroundColor: '#000000',
        autoHideMenuBar: true,
        icon: ICON,
        webPreferences: { backgroundThrottling: false },
      },
    };
  });
  win.webContents.on('did-create-window', (child) => {
    lockDown(child);
    popOuts.add(child);
    child.on('closed', () => popOuts.delete(child));
  });
}

function createSplash() {
  splash = new BrowserWindow({
    width: 300,
    height: 340,
    frame: false,
    resizable: false,
    maximizable: false,
    minimizable: false,
    fullscreenable: false,
    show: false,
    center: true,
    title: 'ScreenPLAY',
    backgroundColor: windowBg(),
    icon: ICON,
    webPreferences: { preload: PRELOAD, contextIsolation: true, nodeIntegration: false, sandbox: true },
  });
  lockDown(splash);
  splash.webContents.on('did-finish-load', sendSplash);
  splash.once('ready-to-show', () => { if (!launchedMinimized && !HIDDEN) splash.show(); });   // minimizado: sem tela de abertura
  splash.on('closed', () => { splash = null; });
  splash.loadFile(path.join(__dirname, 'splash.html'));
}

function setSplash(patch) {
  splashState = { ...splashState, ...patch };
  sendSplash();
}
function sendSplash() {
  if (splash && !splash.isDestroyed()) splash.webContents.send('tav:splash', splashState);
}

function createMain() {
  mainWin = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 1040,
    minHeight: 620,
    show: false,
    title: 'ScreenPLAY',
    backgroundColor: windowBg(),
    icon: ICON,
    autoHideMenuBar: true,
    titleBarStyle: 'hidden',
    titleBarOverlay: titleBar(),
    ...hiddenOpts,
    webPreferences: {
      preload: PRELOAD,
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      backgroundThrottling: false, // continua transmitindo com o app minimizado
      autoplayPolicy: 'no-user-gesture-required',   // sons de aviso e áudio das telas tocam direto
    },
  });
  if (HIDDEN) mainWin.setIgnoreMouseEvents(true);
  lockDown(mainWin);
  allowPopOuts(mainWin);
  mainWin.webContents.on('did-finish-load', notifyUpdateReady);
  mainWin.webContents.on('did-finish-load', () => { for (const [sid, ses] of obsSessions) toPage({ type: 'open', sid, slot: ses.slot }); });
  mainWin.once('ready-to-show', () => {
    if (HIDDEN) mainWin.showInactive();
    else if (launchedMinimized) mainWin.minimize();   // aparece só na barra de tarefas
    else mainWin.show();
    if (splash && !splash.isDestroyed()) splash.close();
  });
  // Antes de fechar, a página avisa os amigos que você ficou offline (espera no máximo 1,5 s).
  let closeAsked = false;
  let askedAt = 0;        // perguntei "fechar mesmo assim?" (arquivo grande no meio do caminho)
  let closeAnyway = false;
  ipcMain.on('tav:close-answer', (_e, yes) => {
    askedAt = 0;
    if (!yes || !mainWin || mainWin.isDestroyed()) return;
    closeAnyway = true;
    mainWin.close();
  });
  mainWin.on('close', (e) => {
    if (allowClose || mainWin.webContents.isDestroyed()) return;
    e.preventDefault();
    if (closeAsked) return;
    // Alguém baixando de mim (ou eu baixando): pergunta antes. Clicar no X de novo fecha, mesmo se a página travou.
    if (bigFiles.busy() && !closeAnyway && !(askedAt && Date.now() - askedAt > 1500)) {
      if (!askedAt) {
        askedAt = Date.now();
        if (!HIDDEN) {
          if (mainWin.isMinimized()) mainWin.restore();
          mainWin.focus();
        }
        mainWin.webContents.send('tav:close-ask');
      }
      return;
    }
    closeAsked = true;
    mainWin.hide();   // some na hora; a despedida acontece por trás
    mainWin.webContents.send('tav:closing');
    setTimeout(finishClose, 1500);
  });
  mainWin.on('closed', () => {
    mainWin = null;
    stopAppAudio();
    for (const w of popOuts) if (!w.isDestroyed()) w.destroy();   // sem a principal, o app fecha de vez
  });
  mainWin.loadFile(path.join(__dirname, 'index.html'));
}

// ---------------- links para o OBS ("Fonte de navegador") ----------------
// Um servidorzinho só no próprio PC (127.0.0.1). O OBS abre http://127.0.0.1:47830/eu?k=… (a sua câmera)
// ou /u/<conta>?k=… (a câmera de um amigo); a página (obs-page.html) recebe a imagem do ScreenPLAY por
// WebRTC local. A chave k fica salva no PC: sem ela, nenhum site aberto no navegador consegue pegar a
// imagem. Os recados da conexão passam por aqui (EventSource pra lá, POST pra cá) até a página do app.
const OBS_PORTS = [47830, 47831, 47832, 47833, 47834];
const obsSessions = new Map();   // sid -> { slot, res }
let obsPort = 0;
const OBS_SLOT = /^(eu|u\/[A-Za-z0-9_-]{1,128}(\/[1-8])?)$/;   // /u/<conta>/2 = só o 2º monitor

function obsKey() {
  if (!/^[a-f0-9]{32}$/.test(settings.obsKey || '')) {
    settings.obsKey = crypto.randomBytes(16).toString('hex');
    saveSettings();
  }
  return settings.obsKey;
}
function toPage(msg) {
  if (mainWin && !mainWin.isDestroyed()) mainWin.webContents.send('tav:obs', msg);
}
function keyOk(k) {
  const a = Buffer.from(String(k || ''));
  const b = Buffer.from(obsKey());
  return a.length === b.length && crypto.timingSafeEqual(a, b);
}

function startObsServer() {
  const server = http.createServer((req, res) => {
    const deny = (code, text) => { res.writeHead(code, { 'Content-Type': 'text/plain; charset=utf-8' }); res.end(text); };
    // Só o próprio PC e só esta página (protege contra sites tentando falar com o 127.0.0.1).
    const host = String(req.headers.host || '');
    if (host !== `127.0.0.1:${obsPort}` && host !== `localhost:${obsPort}`) return deny(403, 'Endereço inválido.');
    const origin = req.headers.origin;
    if (origin && origin !== `http://${host}`) return deny(403, 'Origem inválida.');
    let url;
    try { url = new URL(req.url, `http://${host}`); } catch { return deny(400, 'Endereço inválido.'); }
    const slot = url.pathname.replace(/^\//, '');

    if (req.method === 'GET' && OBS_SLOT.test(slot)) {
      if (!keyOk(url.searchParams.get('k'))) return deny(403, 'Link inválido. Copie o link de novo no ScreenPLAY.');
      fs.readFile(path.join(__dirname, 'obs-page.html'), (err, html) => {
        if (err) return deny(500, 'Erro.');
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
        res.end(html);
      });
      return;
    }
    if (req.method === 'GET' && slot === 's') {
      const sid = String(url.searchParams.get('sid') || '');
      const want = String(url.searchParams.get('slot') || '');
      if (!keyOk(url.searchParams.get('k')) || !OBS_SLOT.test(want) || !/^[a-z0-9]{8,40}$/.test(sid)) return deny(403, 'Não.');
      res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store', Connection: 'keep-alive' });
      res.write('retry: 3000\n\n');
      const old = obsSessions.get(sid);
      if (old) { try { old.res.end(); } catch {} }
      const ses = { slot: want, res };
      obsSessions.set(sid, ses);
      const beat = setInterval(() => { try { res.write(': ok\n\n'); } catch {} }, 20000);
      req.on('close', () => {
        clearInterval(beat);
        if (obsSessions.get(sid) !== ses) return;
        obsSessions.delete(sid);
        toPage({ type: 'close', sid });
      });
      toPage({ type: 'open', sid, slot: want });
      return;
    }
    if (req.method === 'POST' && slot === 's') {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', (c) => { body += c; if (body.length > 200000) req.destroy(); });
      req.on('end', () => {
        let data;
        try { data = JSON.parse(body); } catch { return deny(400, 'Não.'); }
        if (!data || !keyOk(data.k) || !obsSessions.has(String(data.sid)) || !data.msg || typeof data.msg !== 'object') return deny(403, 'Não.');
        toPage({ type: 'msg', sid: String(data.sid), msg: data.msg });
        res.writeHead(204);
        res.end();
      });
      return;
    }
    deny(404, 'Não encontrado.');
  });
  let i = 0;
  const tryListen = () => {
    if (i >= OBS_PORTS.length) { console.warn('[obs] nenhuma porta livre'); return; }
    const port = OBS_PORTS[i++];
    server.once('error', tryListen);
    server.listen(port, '127.0.0.1', () => {
      server.removeListener('error', tryListen);
      obsPort = port;
    });
  };
  tryListen();

  ipcMain.handle('tav:obs-info', () => ({ port: obsPort, key: obsKey() }));
  ipcMain.on('tav:obs-send', (_e, sid, msg) => {
    const ses = obsSessions.get(String(sid));
    if (!ses || !msg || typeof msg !== 'object') return;
    try { ses.res.write(`data: ${JSON.stringify(msg)}\n\n`); } catch {}
  });
}

// ---------------- atualização automática ----------------
function updatesEnabled() {
  return app.isPackaged || !!process.env.TAV_UPDATE_URL;
}

// Sempre existe alguém ouvindo 'error' (sem isso um erro de rede derrubaria o app).
autoUpdater.on('error', (err) => console.error('[update]', err && err.message));

// Procura atualização com a tela de abertura na frente. Resolve true se vai instalar e reiniciar.
function startupUpdate() {
  if (!updatesEnabled()) return Promise.resolve(false);
  if (process.env.TAV_UPDATE_URL) {
    autoUpdater.setFeedURL({ provider: 'generic', url: process.env.TAV_UPDATE_URL });   // testes locais
  }
  autoUpdater.autoDownload = true;
  autoUpdater.autoInstallOnAppQuit = true;

  return new Promise((resolve) => {
    let settled = false;
    let timer = null;
    const arm = (ms) => {
      clearTimeout(timer);
      timer = setTimeout(() => settle(false), ms);
    };
    const settle = (installing) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      for (const [ev, fn] of handlers) autoUpdater.removeListener(ev, fn);
      resolve(installing);
    };
    const handlers = [
      ['checking-for-update', () => setSplash({ text: 'Procurando atualizações…', progress: null })],
      ['update-not-available', () => settle(false)],
      ['update-available', (info) => {
        arm(STALL_TIMEOUT);
        setSplash({ text: `Baixando a versão ${info.version}…`, progress: 0 });
      }],
      ['download-progress', (p) => {
        arm(STALL_TIMEOUT);
        setSplash({ text: `Baixando atualização… ${Math.floor(p.percent)}%`, progress: p.percent / 100 });
      }],
      ['update-downloaded', () => {
        setSplash({ text: 'Instalando atualização…', progress: 1 });
        settle(true);
        setTimeout(() => autoUpdater.quitAndInstall(true, true), 900);   // instala quieto e reabre
      }],
      ['error', () => {
        setSplash({ text: 'Não deu pra atualizar agora. Abrindo…', progress: null });
        setTimeout(() => settle(false), 1200);
      }],
    ];
    for (const [ev, fn] of handlers) autoUpdater.on(ev, fn);
    arm(CHECK_TIMEOUT);
    autoUpdater.checkForUpdates().catch(() => {});   // o erro chega pelo evento 'error'
  });
}

// Com o app aberto: baixa novidades em segundo plano e avisa que dá pra reiniciar.
function scheduleBackgroundChecks() {
  if (!updatesEnabled()) return;
  autoUpdater.on('update-downloaded', (info) => {
    readyVersion = info.version;
    notifyUpdateReady();
  });
  setInterval(() => autoUpdater.checkForUpdates().catch(() => {}), RECHECK_EVERY);
}

function notifyUpdateReady() {
  if (readyVersion && mainWin && !mainWin.isDestroyed()) mainWin.webContents.send('tav:update-ready', readyVersion);
}

// ---------------- ponte com a página ----------------
// Marca do processador e da placa de vídeo (Intel / AMD / NVIDIA), para a caixa de codificador.
let hardwareCache = null;
async function hardwareInfo() {
  if (hardwareCache) return hardwareCache;
  const cpuModel = (os.cpus()[0] || {}).model || '';
  const cpu = /intel/i.test(cpuModel) ? 'Intel' : /\bamd\b|ryzen|athlon/i.test(cpuModel) ? 'AMD' : '';
  let gpu = '';
  try {
    const info = await app.getGPUInfo('basic');
    const devices = (info && info.gpuDevice) || [];
    const dev = devices.find((d) => d.active) || devices[0];
    if (dev) gpu = { 0x10de: 'NVIDIA', 0x1002: 'AMD', 0x1022: 'AMD', 0x8086: 'Intel' }[dev.vendorId] || '';
  } catch (err) {
    console.warn('[hardware]', err && err.message);
  }
  hardwareCache = { cpu, gpu };
  return hardwareCache;
}

const pageWindow = () => (mainWin && !mainWin.isDestroyed() ? mainWin : undefined);
function registerIpc() {
  bigFiles.register(pageWindow);
  ipcMain.handle('tav:version', () => app.getVersion());
  ipcMain.handle('tav:hardware', () => hardwareInfo());
  ipcMain.handle('tav:settings-get', () => getAppSettings());
  // Testes: TAV_FIREBASE_EMULATOR=127.0.0.1 usa o Firebase local (emulador) em vez do de verdade.
  ipcMain.handle('tav:dev-flags', () => ({ emulator: process.env.TAV_FIREBASE_EMULATOR || '', relay: process.env.TAV_RELAY_URL || '' }));
  // Ausente automático: se o PC está parado (sem mouse/teclado) há `secs` segundos, ou com a tela bloqueada.
  ipcMain.handle('tav:idle-state', (_e, secs) => {
    const s = Math.max(60, Math.min(3600, Number(secs) || 600));
    // TAV_IDLE_TEST=1 nos testes: finge que o PC está parado.
    if (process.env.TAV_IDLE_TEST === '1') return 'idle';
    try { return powerMonitor.getSystemIdleState(s); } catch { return 'unknown'; }
  });
  ipcMain.handle('tav:settings-set', (_e, patch) => setAppSettings(patch || {}));

  // "Procurar atualização agora" (Configurações → Sobre). Se tiver, baixa em segundo plano e o
  // aviso "Versão X pronta" aparece quando terminar.
  ipcMain.handle('tav:check-update', async () => {
    if (!updatesEnabled()) return { status: 'dev', version: app.getVersion() };
    if (readyVersion) return { status: 'ready', version: readyVersion };
    try {
      const result = await autoUpdater.checkForUpdates();
      const latest = result && result.updateInfo && result.updateInfo.version;
      const available = result && typeof result.isUpdateAvailable === 'boolean'
        ? result.isUpdateAvailable
        : !!latest && latest !== app.getVersion();
      return available ? { status: 'available', version: latest } : { status: 'latest', version: app.getVersion() };
    } catch (err) {
      return { status: 'error', message: err && err.message };
    }
  });

  // Só abre a página de versões do ScreenPLAY no navegador.
  ipcMain.on('tav:open-releases', () => { shell.openExternal(RELEASES_URL); });
  // Links do chat abrem no navegador (só http/https).
  ipcMain.on('tav:open-link', (_e, raw) => {
    try {
      const url = new URL(String(raw));
      if (url.protocol === 'http:' || url.protocol === 'https:') shell.openExternal(url.href);
    } catch { /* link inválido: ignora */ }
  });
  // Prévia de um link do chat (título, descrição, miniatura).
  ipcMain.handle('tav:link-preview', (_e, raw) => linkPreview(String(raw || '')));
  // Salvar um anexo do chat: pergunta onde (começa em Downloads) e grava.
  ipcMain.handle('tav:save-file', async (_e, name, data) => {
    const r = await dialog.showSaveDialog(pageWindow(), { defaultPath: path.join(app.getPath('downloads'), bigFiles.safeName(name)) });
    if (r.canceled || !r.filePath) return null;
    await fs.promises.writeFile(r.filePath, Buffer.from(data));
    return r.filePath;
  });
  ipcMain.on('tav:show-file', (_e, file) => { if (typeof file === 'string' && file) shell.showItemInFolder(file); });

  // Status no Discord (Rich Presence). A página manda só o estado; o texto é montado em discord.js.
  ipcMain.on('tav:presence', (_e, state) => {
    if (!state || typeof state !== 'object') return presence.set(null);
    presence.set({
      mode: ['share', 'watch', 'room'].includes(state.mode) ? state.mode : null,
      who: String(state.who || '').slice(0, 60),
      people: Number(state.people) || 1,
      viewers: Number(state.viewers) || 0,
      since: Number(state.since) || 0,
    });
  });

  ipcMain.on('tav:restart-update', () => {
    if (!readyVersion) return;
    allowClose = true;   // a página já avisou que ficou offline
    autoUpdater.quitAndInstall(true, true);
  });
  ipcMain.on('tav:can-close', finishClose);

  ipcMain.handle('tav:sources', async () => {
    const sources = await desktopCapturer.getSources({
      types: ['screen', 'window'],
      thumbnailSize: { width: 320, height: 180 },
      fetchWindowIcons: true,
    });
    const displays = screen.getAllDisplays();
    const primaryId = screen.getPrimaryDisplay().id;
    // Os monitores saem na ordem em que estão na mesa (esquerda → direita, de cima pra baixo).
    const at = (s) => (displays.find((x) => String(x.id) === s.display_id) || { bounds: { x: 0, y: 0 } }).bounds;
    const isScreen = (s) => s.id.startsWith('screen:');
    const ordered = [
      ...sources.filter(isScreen).sort((a, b) => at(a).x - at(b).x || at(a).y - at(b).y),
      ...sources.filter((s) => !isScreen(s)),
    ];
    return ordered.map((s) => {
      const d = displays.find((x) => String(x.id) === s.display_id);
      return {
        id: s.id,
        name: s.name,
        isScreen: s.id.startsWith('screen:'),
        width: d ? Math.round(d.size.width * d.scaleFactor) : 0,
        height: d ? Math.round(d.size.height * d.scaleFactor) : 0,
        primary: !!d && d.id === primaryId,
        thumb: s.thumbnail && !s.thumbnail.isEmpty() ? s.thumbnail.toDataURL() : '',
        icon: s.appIcon && !s.appIcon.isEmpty() ? s.appIcon.toDataURL() : '',
      };
    });
  });

  ipcMain.handle('tav:select', (_e, id, withAudio) => {
    pendingSource = { id: String(id), audio: !!withAudio };
  });

  ipcMain.handle('tav:audio-start', (e, opts) => startAppAudio(e.sender, opts || {}));
  ipcMain.handle('tav:audio-stop', () => stopAppAudio());

  ipcMain.on('tav:sharing', (_e, on) => boost(!!on));

  ipcMain.on('tav:awake', (_e, on) => {
    if (on && awakeBlocker === null) {
      awakeBlocker = powerSaveBlocker.start('prevent-display-sleep');
    } else if (!on && awakeBlocker !== null) {
      powerSaveBlocker.stop(awakeBlocker);
      awakeBlocker = null;
    }
  });
}

// ---------------- preferência no processador enquanto transmite ----------------
// Com o jogo ocupando o processador inteiro, a captura e o envio ficavam na fila e a transmissão travava
// (medido: de 8–18 para mais de 30 quadros por segundo só com isto). Enquanto você transmite, os processos
// do ScreenPLAY ficam "acima do normal"; ao parar, voltam ao que eram. O Chromium pode mexer nisso sozinho
// (janela minimizada, processo novo), então confere de novo a cada 3 s.
const ABOVE_NORMAL = os.constants.priority.PRIORITY_ABOVE_NORMAL;
const boosted = new Map();   // processo → prioridade que ele tinha
let boostTimer = null;
function ownPids() {
  const pids = app.getAppMetrics().map((m) => m.pid);
  if (audioProc && audioProc.pid) pids.push(audioProc.pid);
  return pids;
}
function raisePids() {
  for (const pid of ownPids()) {
    try {
      const now = os.getPriority(pid);
      if (now <= ABOVE_NORMAL) continue;   // já está acima (número menor = mais prioridade)
      os.setPriority(pid, ABOVE_NORMAL);
      if (!boosted.has(pid)) boosted.set(pid, now);
    } catch { /* o processo acabou de fechar */ }
  }
}
function boost(on) {
  if (process.platform !== 'win32' || on === !!boostTimer) return;
  if (on) {
    raisePids();
    boostTimer = setInterval(raisePids, 3000);
    return;
  }
  clearInterval(boostTimer);
  boostTimer = null;
  const alive = new Set(ownPids());
  for (const [pid, before] of boosted) {
    if (alive.has(pid)) { try { os.setPriority(pid, before); } catch { /* fechou */ } }
  }
  boosted.clear();
}

// ---------------- som app por app (ScreenPLAYAudio.exe) ----------------
function audioHelperPath() {
  return app.isPackaged
    ? path.join(process.resourcesPath, 'ScreenPLAYAudio.exe')
    : path.join(__dirname, 'native', 'ScreenPLAYAudio.exe');
}

// Tela inteira: som do PC menos Discord e o próprio ScreenPLAY. Janela: só o som daquele app.
// Resolve { ok, mode } — se não der (Windows antigo etc.), a página usa o som do PC inteiro.
function startAppAudio(sender, { sourceId }) {
  stopAppAudio();
  return new Promise((resolve) => {
    const exe = audioHelperPath();
    if (process.platform !== 'win32' || !fs.existsSync(exe)) return resolve({ ok: false, error: 'missing helper' });
    const win = /^window:(\d+):/.exec(String(sourceId || ''));
    const args = win
      ? ['--include-hwnd', win[1]]
      : ['--exclude-pids', String(process.pid), '--exclude-names', AUDIO_EXCLUDE_NAMES.join(',')];
    const proc = spawn(exe, args, { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] });
    audioProc = proc;

    let settled = false;
    const done = (result) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(result);
    };
    const timer = setTimeout(() => {
      done({ ok: false, error: 'timeout' });
      if (audioProc === proc) stopAppAudio();
    }, 3000);

    let errText = '';
    proc.stderr.setEncoding('utf8');
    proc.stderr.on('data', (text) => {
      errText += text;
      let nl;
      while ((nl = errText.indexOf('\n')) >= 0) {
        const line = errText.slice(0, nl).trim();
        errText = errText.slice(nl + 1);
        if (line === 'READY') done({ ok: true, mode: win ? 'app' : 'system' });
        else if (line.startsWith('ERROR')) done({ ok: false, error: line });
        else if (line) console.log('[audio]', line);
      }
    });

    // PCM 48 kHz/16 bits/estéreo: manda para a página em blocos de ~20 ms (múltiplos de 4 bytes).
    let pending = Buffer.alloc(0);
    proc.stdout.on('data', (chunk) => {
      if (audioProc !== proc || sender.isDestroyed()) return;
      pending = pending.length ? Buffer.concat([pending, chunk]) : chunk;
      const usable = pending.length - (pending.length % 4);
      if (usable >= 3840) {
        sender.send('tav:pcm', pending.subarray(0, usable));
        pending = pending.subarray(usable);
      }
    });

    proc.on('error', (err) => done({ ok: false, error: err.message }));
    proc.on('exit', (code) => {
      done({ ok: false, error: 'exit ' + code });
      if (audioProc === proc) {
        audioProc = null;
        if (!sender.isDestroyed()) sender.send('tav:audio-ended');
      }
    });
  });
}

function stopAppAudio() {
  if (!audioProc) return;
  const proc = audioProc;
  audioProc = null;
  try { proc.stdin.end(); } catch {}
  try { proc.kill(); } catch {}
}

// Responde ao getDisplayMedia da página com a tela/janela escolhida no seletor do app.
// 'loopback' é o áudio do sistema no Windows — nunca o microfone.
function registerDisplayMedia() {
  session.defaultSession.setDisplayMediaRequestHandler(async (request, callback) => {
    const sel = pendingSource;
    pendingSource = null;
    try {
      if (!sel) return callback({});
      const sources = await desktopCapturer.getSources({
        types: ['screen', 'window'],
        thumbnailSize: { width: 0, height: 0 },
      });
      const source = sources.find((s) => s.id === sel.id);
      if (!source) return callback({});
      if (sel.audio && request.audioRequested) callback({ video: source, audio: 'loopback' });
      else callback({ video: source });
    } catch (err) {
      console.error('[display-media]', err);
      callback({});
    }
  });
}
