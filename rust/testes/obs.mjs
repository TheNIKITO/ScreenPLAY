// Câmera pela janela do app e links do OBS (Fonte de navegador), com a versão atual (Electron 2.1.0) do outro lado e um Edge invisível no papel do OBS.
// uso: node testes/obs.mjs [fotos=<pasta>]      portas 9600–9614
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
import { abre, kill, token } from './atual.mjs';
import { edge, VIVO, VAZIO, QUADROS } from './apoio/edge.mjs';
const fotos = process.argv.find((x) => x.startsWith('fotos='))?.slice(6) ?? '', [A, D, P, E, G, O] = [9600, 9601, 9602, 9604, 9605, 9610], sala = `ob${Date.now()}`, CHAVE = '0123456789abcdef0123456789abcdef';
const dados = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-rust-')); fs.writeFileSync(path.join(dados, 'ajustes.json'), JSON.stringify({ 'obs.chave': CHAVE, qualidade: '720-30' }));
let srv, r, a, g, falhas = 0, t0 = Date.now();
const ok = (nome, x, extra = '') => { if (!x) falhas++; console.log(`${((Date.now() - t0) / 1000).toFixed(0).padStart(3)}s ${x ? 'ok   ' : 'FALHA'} ${nome}${extra ? ` — ${typeof extra === 'string' ? extra : JSON.stringify(extra)}` : ''}`); return x; };
const fim = () => { r?.fecha(); kill(a); g?.fecha(); srv?.kill(); };
setTimeout(() => { console.log('PRAZO', r?.log.join('').slice(-2500)); fim(); process.exit(1); }, 115000).unref();
const CORES = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255], [128, 128, 128], [200, 60, 20]], erro = (l) => (l ? Math.max(...l.flatMap((c, i) => c.map((v, k) => Math.abs(v - CORES[i][k])))) : 999);
const obs = () => r.pede({ cmd: 'obs' }), foto = async (n) => { if (fotos) await r.foto(path.join(fotos, `cam_${n}.png`)); };
const ate = async (nome, f, ms = 15000) => { const e = Date.now() + ms; let x; while (Date.now() < e) { x = await f(); if (x) return x; await espera(150); } throw new Error(`não aconteceu: ${nome} ${JSON.stringify(await r.sala()).slice(0, 1500)}`); };
try {
  srv = await servidor(A, D);
  await srv.pede('semente', {
    users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }], ['groups/gteste', { name: 'Teste Câmera', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }],
      ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]],
  });
  const ficha = await token(A, 'ub@teste.com');
  [r, a, g] = await Promise.all([Janela.abre({ porta: P, contas: A, banco: D, dados, conta: 'ua@teste.com', env: { SP_OBS: String(O), SP_FONTES: '2', SP_MIC: 'Microfone (Mesa)', SP_CAMERA: 'Webcam C920:1280x720@30;Webcam presa:!uso;Webcam fechada:!negada' } }), abre({ perfil: 'ob', porta: E, uid: 'ub', nick: 'Bia', sala, ficha }), edge(G)]);
  const p = a.page; await r.ate('Sala');
  const eu = `http://127.0.0.1:${O}/eu?k=${CHAVE}`, amigo = `http://127.0.0.1:${O}/u/ub?k=${CHAVE}`;
  ok('o link tem a chave guardada e a porta', (await obs()).meu === eu);

  // ---- segurança ----
  const st = async (u, o) => (await fetch(u, o)).status, b = `http://127.0.0.1:${O}`;
  const l = [await st(`${b}/eu`), await st(`${b}/eu?k=${'0'.repeat(32)}`), await st(eu, { headers: { Origin: 'https://site-qualquer.com' } }), await st(`${b}/s`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }), await st(`${b}/s?slot=eu&k=${CHAVE}&sid=X`), await st(`${b}/u/ub/9?k=${CHAVE}`), await st(`${b}/`), await st(eu)];
  ok('sem chave, com chave errada ou de outro site não abre', l.join() === '403,403,403,403,403,404,404,200', l.join());
  const net = await import('node:net'), host = await new Promise((k) => { const s = net.connect(O, '127.0.0.1', () => s.write(`GET /eu?k=${CHAVE} HTTP/1.1\r\nHost: site.com\r\n\r\n`)); s.once('data', (d) => { k(String(d).split('\r\n')[0]); s.destroy(); }); });
  ok('com outro endereço (site.com apontado para cá) não abre', /403/.test(host), host);
  const pg = await (await fetch(eu)).text(); ok('é a mesma página da 2.1.0', pg.replace(/\r/g, '') === fs.readFileSync(new URL('../../obs-page.html', import.meta.url), 'utf8').replace(/\r/g, ''));

  const f1 = await g.abre(eu), f2 = await g.abre(amigo); await f1.frente(); await ate('duas fontes', async () => (await obs()).numeros.fontes.length === 2);
  await espera(800); const v0 = await f1.eval(QUADROS); ok('sem câmera: a fonte fica transparente', v0.n === 0 && !v0.on, v0);

  // ---- seletor ----
  await r.entra(); await p.eval(`joinStream('gteste', { id: '${sala}', name: 'Sala' }); true`); await p.until('S.entered && S.view.size === 2', 40000, 'Bia na sala');
  await r.clica('Transmitir'); await r.clica('Câmera'); await foto('abrindo');
  const est = async () => (await r.pede({ cmd: 'escolhido' })).camera;
  await ate('prévia', async () => /On/.test(await est())); await ate('lista de câmeras', async () => r.tem('Microfone')); await espera(500); await foto('seletor');
  await r.clica('Câmera', { n: 1 }); await r.ate('Webcam presa'); await foto('menu'); await r.clica('Webcam presa'); await ate('em uso', async () => /usada por outro programa/.test(await est())); await espera(200); await foto('em_uso');
  await r.clica('Transmitir', { n: 99 }).catch(() => {}); await r.clica('Câmera', { n: 1 }); await r.clica('Webcam fechada'); await ate('bloqueada', async () => /Privacidade e segurança/.test(await est())); ok('em uso e bloqueada: cada uma com o seu aviso', true);
  await r.clica('Câmera', { n: 1 }); await r.clica('Webcam C920'); await ate('prévia', async () => /On/.test(await est()));
  await r.clica('Microfone'); await r.clica('Microfone (Mesa)'); await espera(150); await foto('pronta');
  await r.clica('Transmitir'); await r.ate('Link OBS', 9000); ok('transmite pela aba Câmera', true); await espera(700); await foto('no_ar');
  await r.clica('Link OBS'); const x = await obs(), av = await r.pede({ cmd: 'avisos' }); ok('botão "Link OBS" copia o link e explica', x.link === eu && av.some((t) => t.startsWith('Link da câmera sua copiado! No OBS: Fontes → + → “Navegador”')), av.at(-1));

  // ---- /eu ----
  await f1.until(VIVO, 15000, 'câmera no OBS'); await espera(500); const v1 = await f1.eval(QUADROS);
  ok('/eu: a minha câmera chega, sem som e sem espelhar', v1.n > 27 && v1.w === 1280 && v1.faixas === 'video' && erro(v1.cores[0]) <= 8, `${v1.n} q/s ${v1.w}x${v1.h} ${v1.faixas} erro ${erro(v1.cores[0])}`);
  await p.until(`[...S.view.values()].some((x) => x.name === 'Ana' && x.sharing && x.cam)`, 8000, 'a 2.1.0 vê que é câmera');
  await p.eval(`watch([...S.view].find(([, x]) => x.name === 'Ana')[0]); true`); await p.until(`[...S.tiles.values()][0]?.video?.videoWidth > 0`, 20000, 'imagem na 2.1.0');
  const Q = `(async () => { const o = {}; for (const x of (await [...S.tiles.values()][0].call.peerConnection.getStats()).values()) { if (x.type === 'inbound-rtp' && x.kind === 'video') { o.q = x.framesDecoded; o.w = x.frameWidth; o.trava = x.freezeCount; } if (x.type === 'inbound-rtp' && x.kind === 'audio') o.som = x.packetsReceived; } return o; })()`;
  await espera(1500); const q1 = await p.eval(Q); await espera(4000); const q2 = await p.eval(Q); ok('a 2.1.0 assiste à câmera do Rust, com som', (q2.q - q1.q) / 4 > 27 && q2.som > q1.som && q2.trava === q1.trava, `${((q2.q - q1.q) / 4).toFixed(1)} q/s, ${q2.w}, som ${q2.som - q1.som} pacotes, travadas ${q2.trava - q1.trava}`);
  const f3 = await g.abre(eu); await f3.until(VIVO, 15000, 'segunda fonte igual'); const cam = (await r.sala()).saindo; ok('duas fontes iguais ao mesmo tempo (um codificador só)', (await obs()).numeros.imagens.find((i) => i.nome === 'eu').olhando === 2, cam.telas); f3.some(); await ate('fechar a fonte solta', async () => (await obs()).numeros.fontes.length === 2, 8000); ok('fechar a fonte no OBS desliga a ligação', true);
  await r.clica('Parar transmissão'); await f1.frente(); await f1.until(VAZIO, 8000, 'fonte vazia'); await r.clica('Transmitir'); await ate('prévia de novo', async () => /On/.test(await est())); await r.clica('Transmitir'); await f1.until(VIVO, 15000, 'voltou'); ok('parei e voltei: a fonte volta sozinha (e o seletor lembra da câmera)', true); await r.clica('Parar transmissão');

  // ---- /u/<amigo>: a 2.1.0 transmite a câmera; o link já estava aberto e ninguém clicou em Assistir ----
  await p.eval(`store('tav-quality', '1080-30'); store('tav-encoder', 'gpu'); store('tav-pick-kind', 'camera'); startShare(); true`); await p.until('CAM.stream', 15000, 'prévia na 2.1.0');
  await p.eval(`(() => { const o = [...$('camSel').options].find((x) => x.text === 'fake_device_0'); if (!o.selected) { $('camSel').value = o.value; $('camSel').dispatchEvent(new Event('change')); } return true; })()`); await espera(1200); await p.until('CAM.stream', 15000, 'câmera 0');
  await p.eval(`$('micSel').value = [...$('micSel').options].map((o) => o.value).find((v) => v && v !== 'default'); $('pickGo').click(); true`); await p.until('S.localStream && S.cam', 10000, '2.1.0 transmitindo a câmera');
  await f2.frente(); await f2.until(VIVO, 25000, 'câmera do amigo no OBS'); await espera(1000); const v2 = await f2.eval(QUADROS); await foto('amigo');
  ok('/u/<amigo>: a câmera da 2.1.0 chega no OBS sozinha, com som', v2.n > 15 && v2.w >= 1280 && v2.faixas === 'audio,video', `${v2.n} q/s ${v2.w}x${v2.h} ${v2.faixas}`);
  const s = (await r.sala()).vendo[0]; ok('sem codificar de novo: veio em H.264 e foi igual', s.telas[0].hevc === false && s.telas[0].mostrados > 0, s.telas[0]);
  await r.clica(/^Copiar o link desta imagem/); ok('botão de link na imagem do amigo', (await obs()).link === amigo, (await r.pede({ cmd: 'avisos' })).at(-1).slice(0, 34)); await foto('quadro');
  await r.clica('Parar de assistir'); await f2.until(VAZIO, 8000, 'vazia'); await espera(4000); ok('"Parar de assistir" vale: não volta sozinho', !(await r.sala()).vendo.length);
  await p.eval('stopShare(); true'); await espera(1000); await p.eval(`startShare(); true`); await p.until('CAM.stream', 15000, 'prévia 2'); await p.eval(`$('pickGo').click(); true`); await f2.until(VIVO, 25000, 'transmissão nova'); ok('transmissão nova: volta a assistir e a fonte volta', true);
  const errs = p.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.text); ok('nenhum erro na 2.1.0', !errs.length, errs.slice(0, 2).join());
} catch (e) { ok('teste', false, e.stack); console.log(r?.log.join('').slice(-2500)); }
console.log('falhas', falhas); fim(); setTimeout(() => { fs.rmSync(dados, { recursive: true, force: true }); process.exit(falhas ? 1 : 0); }, 900);
