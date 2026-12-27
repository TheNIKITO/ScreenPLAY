// A troca inteira, numa pasta à parte (nada do ScreenPLAY instalado é tocado): a 2.1.0 empacotada, com conta e ajustes, acha a versão
// nova num servidor local, baixa, instala e reabre já em Rust, na mesma conta. Depois o Rust se atualiza sozinho para outra versão.
// uso: node testes/troca.mjs
import { fileURLToPath } from 'node:url';
import { spawn, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { servidor } from './roda.mjs';
import { EXE, Janela, espera } from './janela.mjs';
const { Page } = await import('../../tools/teste/cdp.mjs');
const VELHO = fileURLToPath(new URL('../../dist/win-unpacked', import.meta.url));
const [A, D, W, C, E] = [9721, 9722, 9723, 9724, 9725];
const raiz = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-troca-')), perfil = path.basename(raiz), app = path.join(raiz, 'Programs', 'screenplay'), exe = path.join(app, 'ScreenPLAY.exe');
const dados = path.join(os.tmpdir(), `screenplay-${perfil}`), REG = `HKCU\\Software\\ScreenPLAY-teste\\${perfil}`;
let falhas = 0; const ok = (n, x, extra = '') => { if (!x) falhas++; console.log(`${x ? 'ok   ' : 'FALHA'} ${n}${extra !== '' ? ` — ${extra}` : ''}`); return x; };
const ate = async (f, ms = 20000) => { const fim = Date.now() + ms; while (Date.now() < fim) { const v = await f(); if (v) return v; await espera(100); } return null; };
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', c], { encoding: 'utf8', windowsHide: true }).stdout.trim();
const vivos = () => { const o = ps(`Get-Process | Where-Object { $_.Path -like '${raiz}*' } | ForEach-Object { "$($_.Id) $($_.Path)" }`); return o ? o.split(/\r?\n/) : []; };
const mata = () => { for (const l of vivos()) try { process.kill(Number(l.split(' ')[0])); } catch {} };
const leia = (f) => { try { return fs.readFileSync(f, 'utf8'); } catch { return ''; } };
const valor = (k, n) => { const r = spawnSync('reg', ['query', k, '/v', n], { encoding: 'utf8', windowsHide: true }); return /REG_\w+\s+(.*)/.exec(r.stdout)?.[1].trim() ?? null; };
const pede = (porta, o) => new Promise((r) => { const s = net.connect(porta, '127.0.0.1', () => s.write(JSON.stringify(o) + '\n')); let b = ''; s.on('data', (d) => { b += d; if (b.includes('\n')) { s.destroy(); r(JSON.parse(b)); } }); s.on('error', () => r(null)); setTimeout(() => { s.destroy(); r(null); }, 3000); });
const nomes = async (porta) => (await pede(porta, { cmd: 'dump' }))?.map((x) => x[0]) ?? [];

// servidor das versões, como o GitHub (com desvio)
let oferta = null, estraga = false, pedidos = [];
const web = http.createServer((q, r) => {
  pedidos.push(q.url);
  if (!oferta || q.url.includes('blockmap')) { r.writeHead(404); return r.end(); }
  if (q.url.startsWith('/latest.yml')) return r.end(oferta.yml);
  if (!q.url.startsWith('/cdn/')) { r.writeHead(302, { location: `/cdn${q.url}` }); return r.end(); }
  const b = Buffer.from(oferta.bytes); if (estraga) b[b.length >> 1] ^= 1;
  r.writeHead(200, { 'content-length': b.length }); r.end(b);
}).listen(W, '127.0.0.1');
const lança = (versao) => {   // troca a versão dentro do programa (mesmo tamanho): só para o teste
  let b = fs.readFileSync(EXE); const de = Buffer.from('SPVERSAO=3.0.0'), para = Buffer.from(`SPVERSAO=${versao}`);
  if (versao !== '3.0.0') for (let i = b.indexOf(de); i >= 0; i = b.indexOf(de, i + 14)) para.copy(b, i);
  const sha = crypto.createHash('sha512').update(b).digest('base64'), nome = `ScreenPLAY-Setup-${versao}.exe`;
  oferta = { versao, bytes: b, yml: `version: ${versao}\nfiles:\n  - url: ${nome}\n    sha512: ${sha}\n    size: ${b.length}\npath: ${nome}\nsha512: ${sha}\nreleaseDate: '2026-12-27T20:00:00.000Z'\n` };
};
const env = { ...process.env, TAV_HIDDEN: '1', TAV_NO_DISCORD: '1', TAV_PROFILE: perfil, TAV_FIREBASE_EMULATOR: '127.0.0.1:9', TAV_RELAY_URL: 'http://127.0.0.1:9/', TAV_UPDATE_URL: `http://127.0.0.1:${W}`, SP_ATUALIZA: `http://127.0.0.1:${W}`, SP_RAIZ: raiz, LOCALAPPDATA: path.join(raiz, 'Local'), SP_DADOS: dados, SP_TESTE_DADOS: path.join(raiz, 'nada'), SP_CTRL: String(C), SP_FALSO: `127.0.0.1:${A}:${D}` };
delete env.ELECTRON_RUN_AS_NODE; delete env.SP_ENTRA;
let srv;
const fim = () => { mata(); srv?.kill(); web.close(); spawnSync('reg', ['delete', REG, '/f'], { windowsHide: true }); for (const d of [raiz, dados]) fs.rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); };
setTimeout(() => { console.log('PRAZO'); console.log(leia(path.join(dados, 'registro.txt')), leia(path.join(dados, 'instalacao.txt'))); fim(); process.exit(1); }, 170000).unref();
try {
  srv = await servidor(A, D);
  const uid = 'conta-antiga-da-ana-0001';
  await srv.pede('semente', { users: [{ uid, name: 'Ana', email: 'ana@teste.com', pass: 'segredo1' }], docs: [[`users/${uid}`, { name: 'Ana', nameLower: 'ana' }], ['groups/g1', { name: 'Turma', photo: '', ownerUid: uid, invite: 'ABCDEFGH', memberUids: [uid], members: { [uid]: { name: 'Ana', via: '' } }, createdAt: { $ms: Date.now() } }], ['groups/g1/channels/c1', { name: 'geral', type: 'text', pos: 1 }]] });
  fs.mkdirSync(path.dirname(app), { recursive: true }); fs.cpSync(VELHO, app, { recursive: true });
  fs.writeFileSync(path.join(app, 'Uninstall ScreenPLAY.exe'), 'x'); fs.writeFileSync(path.join(app, 'minhas notas.txt'), 'guardei aqui');
  fs.mkdirSync(env.LOCALAPPDATA, { recursive: true });

  // ---- 1) a 2.1.0 em uso: conta e ajustes guardados pelo próprio Chromium ----
  spawn(exe, [`--remote-debugging-port=${E}`, '--mute-audio'], { env, stdio: 'ignore' });
  const alvo = await ate(async () => { try { return (await (await fetch(`http://127.0.0.1:${E}/json/list`)).json()).find((x) => /index\.html/.test(x.url)); } catch { return null; } }, 40000);
  if (!ok('a 2.1.0 de teste abriu', alvo)) throw new Error('sem 2.1.0');
  const p = await Page.open(alvo.webSocketDebuggerUrl);
  await p.until('window.SP_THEME && document.readyState === "complete"', 20000, 'página pronta');
  const tema = await p.eval(`JSON.stringify({ id: 'roxo', vars: SP_THEME.PRESETS.roxo.vars })`);
  await p.eval(`(async () => {
    localStorage.setItem('tav-theme', ${JSON.stringify(tema)}); localStorage.setItem('tav-quality', '1080-60'); localStorage.setItem('tav-sfx-vol', '35'); localStorage.setItem('tav-watch-muted', '1'); localStorage.setItem('sp-members', '1'); localStorage.setItem('sp-members', '0');
    localStorage.setItem('sp-nav-${uid}', JSON.stringify({ gid: 'g1', last: { g1: 'c1' } })); localStorage.setItem('sp-free-rects', JSON.stringify({ 'u:ção': { x: .1, y: .2, w: .5, h: .5 } }));
    const db = await new Promise((r, n) => { const q = indexedDB.open('firebaseLocalStorageDb', 1); q.onupgradeneeded = () => q.result.createObjectStore('firebaseLocalStorage', { keyPath: 'fbase_key' }); q.onsuccess = () => r(q.result); q.onerror = n; });
    const put = (uid, email, nome, tok) => new Promise((r) => { const t = db.transaction('firebaseLocalStorage', 'readwrite'); t.objectStore('firebaseLocalStorage').put({ fbase_key: 'firebase:authUser:chave:[DEFAULT]', value: { uid, email, emailVerified: false, displayName: nome, isAnonymous: false, providerData: [{ providerId: 'password', uid: email, displayName: nome, email, phoneNumber: null, photoURL: null }], stsTokenManager: { refreshToken: tok, accessToken: 'x'.repeat(1200), expirationTime: 1 }, createdAt: '1', lastLoginAt: '1', apiKey: 'chave', appName: '[DEFAULT]' } }); t.oncomplete = r; });
    await put('outra-conta-que-saiu', 'velha@teste.com', 'Velha', 'r.outra-conta-que-saiu-daqui'); await put('${uid}', 'ana@teste.com', 'Ana Ção ✨', 'r.${uid}'); return true; })()`);
  const settings = path.join(dados, 'settings.json'); fs.writeFileSync(settings, JSON.stringify({ ...JSON.parse(leia(settings) || '{}'), obsKey: 'chave-do-obs' }));
  await espera(1500);
  ps(`Get-Process | Where-Object { $_.Path -like '${app}*' -and $_.MainWindowHandle -ne 0 } | ForEach-Object { [void]$_.CloseMainWindow() }`);
  await p.send('Browser.close').catch(() => {}); await ate(() => !vivos().length, 10000); mata();

  // ---- 2) abre de novo com a versão nova publicada: ela se troca sozinha ----
  lança('3.0.0'); pedidos = [];
  const t0 = Date.now(); spawn(exe, ['--mute-audio'], { env, stdio: 'ignore' });
  const la = await ate(async () => (await nomes(C)).includes('geral') || null, 60000);
  ok('a 2.1.0 baixou, instalou e reabriu em Rust, já dentro da conta', la, `${((Date.now() - t0) / 1000).toFixed(1)} s`);
  const inst = leia(path.join(dados, 'instalacao.txt')), reg = leia(path.join(dados, 'registro.txt'));
  ok('conta e ajustes vieram', /conta trazida da versão anterior/.test(reg), /\[trazer\].*/.exec(reg)?.[0]);
  const aj = JSON.parse(leia(path.join(dados, 'ajustes.json')) || '{}');
  ok('tema, qualidade, volume, mudo, membros, lugares e chave do OBS', aj.tema?.[0] === '#0E0915' && aj.qualidade === '1080-60' && aj['som.avisos'] === .35 && aj['assistir.mudo'] === true && aj.membros === false && aj['palco.lugares']?.[0]?.[0] === 'u:ção' && aj['obs.chave'] === 'chave-do-obs', JSON.stringify(aj).slice(0, 160));
  await ate(() => fs.readdirSync(app).length === 2, 10000);
  ok('ficou só o necessário na pasta', fs.readdirSync(app).sort().join() === 'ScreenPLAY.exe,minhas notas.txt', fs.readdirSync(app).join(', '));
  const U = `${REG}\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\c4e9fe9e-d20b-5853-b961-07028c367102`;
  ok('aparece em Aplicativos do Windows', valor(U, 'DisplayVersion') === '3.0.0' && /--desinstalar$/.test(valor(U, 'UninstallString') ?? ''), valor(U, 'UninstallString'));
  ok('não recria o atalho que a pessoa apagou da área de trabalho', !fs.existsSync(path.join(raiz, 'Desktop', 'ScreenPLAY.lnk')));
  ok('uma cópia só aberta', vivos().length === 1, vivos().join());

  ok('os instaladores velhos (200 MB) saíram', await ate(() => !fs.existsSync(path.join(env.LOCALAPPDATA, 'screenplay-updater')), 12000));

  // ---- 3) o Rust se atualiza: em segundo plano, "Reiniciar agora" ----
  const clica = async (l) => { await pede(C, { cmd: 'focus' }); const tem = await ate(async () => (await nomes(C)).includes(l), 6000); if (!tem) throw new Error(`sem "${l}": ${(await nomes(C)).join(' | ').slice(0, 500)}`); const r = await pede(C, { cmd: 'click', label: l }); await espera(150); return r; };
  estraga = true; lança('3.0.1');
  await clica('Configurações'); await clica('Sobre'); await clica('Procurar agora');
  await ate(() => /não baixou/.test(leia(path.join(dados, 'registro.txt'))), 15000);
  ok('arquivo estragado no caminho é recusado', /veio diferente do publicado/.test(leia(path.join(dados, 'registro.txt'))) && !(await nomes(C)).includes('Versão 3.0.1 pronta!'));
  estraga = false; await clica('Procurar agora');
  ok('avisa quando a nova está pronta', await ate(async () => (await nomes(C)).includes('Versão 3.0.1 pronta!'), 20000));
  await pede(C, { cmd: 'shot', path: path.join(raiz, 'aviso.png').replace(/\\/g, '/') }); if (process.argv[2]) fs.copyFileSync(path.join(raiz, 'aviso.png'), process.argv[2]);
  const t1 = Date.now(); await clica('Reiniciar agora');
  ok('reinicia na 3.0.1, na mesma conta', await ate(async () => valor(U, 'DisplayVersion') === '3.0.1' && (await nomes(C)).includes('geral'), 30000), `${((Date.now() - t1) / 1000).toFixed(1)} s`);

  // ---- 4) baixada e fechou no X: a próxima já é a nova; e fechou de repente: entra ao abrir ----
  lança('3.0.2'); await clica('Configurações'); await clica('Sobre'); await clica('Procurar agora'); await ate(async () => (await nomes(C)).includes('Versão 3.0.2 pronta!'), 20000);
  mata(); await ate(() => !vivos().length);
  spawn(exe, [], { env, stdio: 'ignore' });
  ok('fechou de repente com a nova baixada: entra ao abrir', await ate(async () => valor(U, 'DisplayVersion') === '3.0.2' && (await nomes(C)).includes('geral'), 30000));
  lança('3.0.3'); await clica('Configurações'); await clica('Sobre'); await clica('Procurar agora'); await ate(async () => (await nomes(C)).includes('Versão 3.0.3 pronta!'), 20000);
  await clica('Fechar'); 
  ok('fechou no X: instala quieto e não reabre', await ate(async () => valor(U, 'DisplayVersion') === '3.0.3' && !vivos().length, 20000));

  // ---- 5) sem internet abre normal; arquivo preso não estraga a instalação ----
  oferta = null; spawn(exe, [], { env, stdio: 'ignore' });
  ok('sem achar o servidor, abre normal', await ate(async () => (await nomes(C)).includes('geral'), 15000));
  mata(); await ate(() => !vivos().length);
  const antes = fs.statSync(exe).size, trava = spawn('powershell', ['-NoProfile', '-Command', `$f=[IO.File]::Open('${exe}','Open','Read','Read'); 'preso'; Start-Sleep 30`], { windowsHide: true });
  await new Promise((r) => trava.stdout.once('data', r));
  const s = spawnSync(EXE, ['--updated', '/S'], { env, windowsHide: true, timeout: 40000 }); trava.kill();
  ok('arquivo preso: falha avisando no registro e o app antigo continua inteiro', s.status === 2 && fs.statSync(exe).size === antes && fs.readdirSync(app).length === 2, `código ${s.status}; ${fs.readdirSync(app).join(', ')}`);

  // ---- 6) desinstalar e instalar do zero, pelo nome do arquivo baixado ----
  spawnSync(exe, ['--desinstalar', '/S'], { env, windowsHide: true });
  ok('desinstala, mas deixa o arquivo da pessoa e a conta', await ate(() => !fs.existsSync(exe) && valor(U, 'DisplayName') === null, 15000) && fs.existsSync(path.join(app, 'minhas notas.txt')) && fs.existsSync(path.join(dados, 'conta.bin')));
  const baixado = path.join(raiz, 'ScreenPLAY-Setup-3.0.0.exe'); fs.copyFileSync(EXE, baixado); fs.writeFileSync(`${baixado}:Zone.Identifier`, '[ZoneTransfer]\r\nZoneId=3\r\n');
  await espera(1500); spawn(baixado, [], { env, stdio: 'ignore' });
  ok('instala do zero com dois cliques e abre', await ate(async () => (await nomes(C)).includes('geral'), 20000));
  const lnk = path.join(raiz, 'Desktop', 'ScreenPLAY.lnk');
  ok('cria os atalhos', fs.existsSync(lnk) && fs.existsSync(path.join(raiz, 'Menu', 'ScreenPLAY.lnk')) && ps(`(New-Object -ComObject WScript.Shell).CreateShortcut('${lnk}').TargetPath`).toLowerCase() === exe.toLowerCase());
  ok('sem a marca de "baixado da internet"', !fs.existsSync(`${exe}:Zone.Identifier`));
  await clica('Configurações'); await clica('Geral'); await clica('Iniciar junto com o Windows'); const R = `${REG}\\Software\\Microsoft\\Windows\\CurrentVersion\\Run`;
  const v1 = valor(R, 'com.screenplay.app'); await clica('Abrir minimizado'); const v2 = valor(R, 'com.screenplay.app'); await clica('Iniciar junto com o Windows');
  ok('iniciar com o Windows liga, minimiza e desliga', v1 === `"${exe}"` && v2 === `"${exe}" --minimized` && valor(R, 'com.screenplay.app') === null, v2);
} catch (e) { ok('o teste foi até o fim', false, e.message); console.log(leia(path.join(dados, 'registro.txt')).slice(-1500), leia(path.join(dados, 'instalacao.txt'))); }
fim(); console.log(`falhas ${falhas}`); process.exit(falhas ? 1 : 0);
