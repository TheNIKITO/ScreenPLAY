// O app em Rust (a janela inteira, invisível) e a versão atual (Electron 2.1.0) na mesma sala: entrar, transmitir e assistir dos dois lados.
// uso: node testes/junto.mjs [rust|atual = quem abre a sala] [fotos=<pasta>] [real] [rele] [n=<0..9>: portas próprias]
// rele = o amigo da versão atual tem internet fechada: tudo passa pelo servidor de ajuda.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { here, servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
import { abre, kill, token } from './atual.mjs';
const arg = (k, d) => process.argv.find((x) => x.startsWith(`${k}=`))?.slice(k.length + 1) ?? d;
const primeiro = process.argv.includes('atual') ? 'atual' : 'rust', real = process.argv.includes('real'), n = Number(arg('n', '0')), fotos = arg('fotos', '');
const [P, A, D, E] = [9340 + n, 9240 + n, 8240 + n, 9440 + n], sala = `jt${Date.now()}`;
const dados = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-rust-'));
let srv, r, a, ajuda, falhas = 0;
const rele = process.argv.includes('rele') ? `http://127.0.0.1:${9540 + n}/` : '';
const ok = (nome, x, extra = '') => { if (!x) falhas++; console.log(`${x ? 'ok   ' : 'FALHA'} ${nome}${extra ? ` — ${extra}` : ''}`); return x; };
const passo = async (nome, f) => { try { const x = await f(); ok(nome, true, typeof x === 'string' ? x : ''); return x; } catch (e) { ok(nome, false, e.message); } };
const fim = () => { r?.fecha(); kill(a); srv?.kill(); ajuda?.kill(); fs.rmSync(dados, { recursive: true, force: true }); };
setTimeout(() => { console.log('PRAZO'); fim(); process.exit(1); }, 110000).unref();
const FPS = `(async () => { const t = [...S.tiles.values()][0]; if (!t || !t.call) return null; const o = {}; for (const x of (await t.call.peerConnection.getStats()).values()) { if (x.type === 'inbound-rtp' && x.kind === 'video') Object.assign(o, { dec: x.framesDecoded, by: x.bytesReceived, w: x.frameWidth, h: x.frameHeight, frz: x.freezeCount, perd: x.packetsLost }); if (x.type === 'inbound-rtp' && x.kind === 'audio') o.som = x.packetsReceived; } return o; })()`;
try {
  srv = await servidor(A, D);
  if (rele) { ajuda = spawn(process.execPath, [path.join(here, 'apoio', 'rele.mjs'), String(9540 + n)], { stdio: ['ignore', 'pipe', 'inherit'] }); await new Promise((k) => ajuda.stdout.once('data', k)); }
  const membros = { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } };
  await srv.pede('semente', {
    users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }], ['groups/gteste', { name: 'Teste Câmera', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: membros, createdAt: { $ms: Date.now() } }],
      ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]],
  });
  const ficha = await token(A, 'ub@teste.com');
  [r, a] = await Promise.all([Janela.abre({ porta: P, contas: A, banco: D, dados, conta: 'ua@teste.com', env: rele ? { SP_RELE: rele } : {} }), abre({ perfil: `jt${n}`, porta: E, uid: 'ub', nick: 'Bia', sala, ficha, real, rele })]);
  const p = a.page; await r.ate('Sala');
  const entraRust = async () => { await r.clica('Sala'); await r.ate('Transmitir', 30000); }, entraAtual = async () => { await p.eval(`joinStream('gteste', { id: '${sala}', name: 'Sala' }); true`); await p.until('S.entered', 40000, 'entrou na sala'); };
  await passo(`${primeiro === 'rust' ? 'o Rust' : 'a versão atual'} abre a sala`, primeiro === 'rust' ? entraRust : entraAtual);
  await passo(`${primeiro === 'rust' ? 'a versão atual' : 'o Rust'} entra na sala aberta`, primeiro === 'rust' ? entraAtual : entraRust);
  await passo('a versão atual vê a Ana', () => p.until(`[...S.view.values()].some((x) => x.name === 'Ana')`, 10000));
  await passo('o Rust vê a Bia', () => r.ate('Bia', 10000));

  // ---- a versão atual transmite, o Rust assiste ----
  const foto = async (k) => { if (fotos) await r.foto(path.join(fotos, `jt_${primeiro}_${k}.png`)); };
  const vendo = async () => (await r.sala()).vendo?.[0], quadros = (v) => v?.telas?.[0]?.mostrados ?? 0;
  await passo('a versão atual começa a transmitir', async () => {
    await p.eval(`store('tav-quality', '1080-60'); store('tav-encoder', 'gpu'); store('tav-audio', '0'); store('tav-pick-kind', 'screen'); store('tav-pick-all', '0'); startShare(); true`);
    await p.until(`picker && picker.picked.length && !$('pickGo').disabled`, 15000, 'seletor'); await p.send('Runtime.evaluate', { expression: `$('pickGo').click()`, userGesture: true }); await p.until('S.localStream', 15000, 'transmitindo');
  });
  await passo('o Rust recebe o cartão e assiste', async () => { await r.ate('Assistir', 10000); await foto('cartao'); await r.assiste(); });
  await passo('chega imagem no Rust', async () => { const fim_ = Date.now() + 15000; while (Date.now() < fim_ && !quadros(await vendo())) await espera(150); if (!quadros(await vendo())) throw new Error(JSON.stringify(await r.sala())); });
  await espera(2500);
  await passo('sem travar', async () => {
    const x = await vendo(), t = Date.now(); await espera(5000); const y = await vendo(), s = (Date.now() - t) / 1000, fps = (quadros(y) - quadros(x)) / s;
    if (fps < (real ? 25 : 12)) throw new Error(`${fps.toFixed(1)} quadros/s ${JSON.stringify(y)}`); return `${fps.toFixed(1)} quadros/s (a tela falsa tem 20)`;
  });
  if (!real) await foto('assistindo');
  await passo('a versão atual conta 1 assistindo', () => p.until(`S.watchers.size === 1`, 8000));
  await passo('tela cheia e volta com Esc', async () => { await r.clica(/^Tela cheia/); await r.ate(/^Sair da tela cheia/, 3000); await r.tecla(27); await r.ate(/^Tela cheia/, 3000); });
  await passo('reação do Rust chega na versão atual', async () => {
    await p.eval(`window.__re = []; { const f = showReaction; showReaction = function (t, e, w) { __re.push([t === S.myId, e, w]); return f.apply(this, arguments); }; } true`);
    await r.clica(/^(🔥|😂|👏)$/u); await p.until(`__re.some((x) => x[0] && x[2] === 'Ana')`, 5000);
  });
  await passo('reação da versão atual aparece no Rust', async () => { /* conferida nas fotos: sobe por 3 s */ await p.eval(`react(S.myId, '🔥'); true`); await espera(500); if (!real) await foto('reacao'); });
  await passo('parar de assistir', async () => { await r.clica('Parar de assistir'); await r.ate('Assistir', 5000); await p.until('S.watchers.size === 0', 8000); });
  await passo('assistir de novo', async () => { await r.assiste(); const x = quadros(await vendo()); await espera(2500); if (quadros(await vendo()) <= x) throw new Error('sem quadros'); });
  await passo('a versão atual para e a tela some no Rust', async () => { await p.eval('stopShare(); true'); await r.ate(/^quadro /, 8000, true); });

  // ---- o Rust transmite a tela de verdade, a versão atual assiste ----
  await passo('o Rust transmite pelo seletor', () => r.transmite());
  await passo('a versão atual vê a transmissão', () => p.until(`[...S.view.values()].some((x) => x.name === 'Ana' && x.sharing)`, 10000));
  await passo('a versão atual assiste', async () => { await p.eval(`watch([...S.view].find(([, x]) => x.name === 'Ana')[0]); true`); await p.until(`(${FPS}).then((x) => x && x.dec > 0)`, 20000, 'imagem'); });
  await espera(3000);
  await passo('sem travar do outro lado', async () => { const x = await p.eval(FPS); await espera(5000); const y = await p.eval(FPS); if (y.dec <= x.dec || y.frz - x.frz > 1) throw new Error(JSON.stringify([x, y])); return `${((y.dec - x.dec) / 5).toFixed(1)} quadros/s, ${y.w}x${y.h}, travadas ${y.frz - x.frz}, perdidos ${y.perd - x.perd}`; });
  await passo('o Rust conta 1 assistindo', async () => { const f = Date.now() + 8000; let n; while (Date.now() < f) { n = (await r.sala()).saindo?.para?.length; if (n === 1) return; await espera(200); } throw new Error(`contou ${n}`); });
  await passo('o Rust para e a tela some na versão atual', async () => { await r.clica('Parar transmissão'); await p.until(`S.tiles.size === 0 && ![...S.view.values()].some((x) => x.name === 'Ana' && x.sharing)`, 8000); });

  // ---- quem cuida da sala sai: o outro assume, e quem saiu consegue voltar ----
  if (primeiro === 'rust') {
    await passo('o Rust (que cuidava da sala) sai', async () => { await r.clica('Sair da sala'); await r.ate('Sair da sala', 5000, true); });
    await passo('a versão atual assume a sala', () => p.until(`S.entered && S.view.size === 1 && ![...S.view.values()].some((x) => x.name === 'Ana')`, 40000));
    await passo('o Rust volta e vê a Bia', async () => { await r.entra(); await r.ate('Bia', 10000); });
  } else {
    await passo('a versão atual (que cuidava da sala) sai', () => p.eval('leaveRoom(); true'));
    await passo('o Rust assume a sala', async () => { const f = Date.now() + 40000; while (Date.now() < f) { const n = await r.sala(); if (n && n.cuido) return; await espera(300); } throw new Error(JSON.stringify(await r.sala())); });
    await passo('a versão atual volta e vê a Ana', async () => { await p.eval(`joinStream('gteste', { id: '${sala}', name: 'Sala' }); true`); await p.until(`S.entered && [...S.view.values()].some((x) => x.name === 'Ana')`, 40000); });
  }
} catch (e) { ok('teste', false, e.stack); }
if (rele) { const c = await (await fetch(`${rele}conta`)).json(); ok('tudo passou pelo servidor de ajuda', c.ida > 100000 && c.volta > 100000, JSON.stringify(c)); }
console.log('falhas', falhas); fim(); process.exit(falhas ? 1 : 0);
