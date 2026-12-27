// Cartão dos links e status no Discord, com um site e um Discord de mentira. uso: node testes/extras.mjs [fotos=<pasta>]
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
const fotos = (process.argv.find((x) => x.startsWith('fotos=')) || '').slice(6);
const [A, D, P1, P2, W] = [9690, 9691, 9692, 9693, 9694], raiz = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-extras-')), CANO = `sp-teste-dc-${process.pid}-`;
let srv, a, b, site, disc, falhas = 0;
const ok = (n, x, extra = '') => { if (!x) falhas++; console.log(`${x ? 'ok   ' : 'FALHA'} ${n}${extra ? ` — ${extra}` : ''}`); };
const ate = async (f, ms = 8000) => { const t = Date.now() + ms; for (;;) { const x = await f(); if (x) return x; if (Date.now() > t) return null; await espera(80); } };
const fim = async () => { a?.fecha(); b?.fecha(); srv?.kill(); site?.close(); disc?.close(); await espera(500); fs.rmSync(raiz, { recursive: true, force: true }); };
setTimeout(async () => { console.log('PRAZO'); await fim(); process.exit(1); }, 100000).unref();
// ---- site ----
const pedidos = [], png = fs.readFileSync(new URL('../../assets/icon.png', import.meta.url)), S = `http://127.0.0.1:${W}`;
site = http.createServer((q, r) => {
  pedidos.push(q.url); const html = (s, c = 200, h = {}) => { r.writeHead(c, { 'Content-Type': 'text/html; charset=utf-8', ...h }); r.end(s); };
  if (q.url === '/noticia') return html(`<head><title>velho</title><meta property="og:title" content="T&iacute;tulo &amp; not&#237;cia de verdade"><meta property="og:site_name" content="Jornal"><meta name="description" content="Uma descrição bem comprida. ${'palavra '.repeat(60)}"><meta property="og:image" content="/foto.png"></head>`);
  if (q.url === '/grande') return html(`<head><title>Vídeo novo</title><meta name="twitter:card" content="summary_large_image"><meta name="twitter:image" content="foto.png"></head>`);
  if (q.url === '/foto.png') { r.writeHead(200, { 'Content-Type': 'image/png' }); return r.end(png); }
  if (q.url === '/manda') return html('', 302, { Location: '/simples' });
  if (q.url === '/simples') return html('<title>Só um título</title>');
  if (q.url === '/roda') return html('', 302, { Location: '/roda' });
  if (q.url === '/trava') return undefined;   // nunca responde
  if (q.url === '/zip') { r.writeHead(200, { 'Content-Type': 'application/zip' }); return r.end('PK'); }
  html('nada', 404);
}).listen(W, '127.0.0.1');
// ---- Discord ----
const status = []; let cliente = null, aperto = null, pong = null;
const quadro = (op, o) => { const c = Buffer.from(JSON.stringify(o)), h = Buffer.alloc(8); h.writeInt32LE(op, 0); h.writeInt32LE(c.length, 4); return Buffer.concat([h, c]); };
const liga = () => { disc = net.createServer((s) => { cliente = s; let buf = Buffer.alloc(0); s.on('error', () => {}); s.on('data', (d) => { buf = Buffer.concat([buf, d]); while (buf.length >= 8 && buf.length >= 8 + buf.readInt32LE(4)) { const op = buf.readInt32LE(0), n = buf.readInt32LE(4), m = JSON.parse(buf.subarray(8, 8 + n)); buf = buf.subarray(8 + n); if (op === 0) { aperto = m; const q = quadro(1, { cmd: 'DISPATCH', evt: 'READY', data: { user: { username: 'teste' } } }); s.write(q.subarray(0, 5)); setTimeout(() => s.write(q.subarray(5)), 50); } else if (op === 4) pong = m; else if (m.cmd === 'SET_ACTIVITY') status.push({ t: Date.now(), ...m.args }); } }); }); return new Promise((k) => disc.listen(`\\\\.\\pipe\\${CANO}1`, k)); };
try {
  await liga();
  srv = await servidor(A, D);
  const nomes = { ua: 'Ana', ub: 'Bia' }, links = ['/noticia', '/grande', '/manda', '/roda', '/zip', '/foto.png', '/trava'];
  await srv.pede('semente', {
    users: Object.entries(nomes).map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [...Object.entries(nomes).map(([u, name]) => [`users/${u}`, { name, nameLower: name.toLowerCase() }]),
      ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }],
      ['groups/gteste/channels/txt', { name: 'geral', type: 'text', pos: 1 }], ['groups/gteste/channels/sala', { name: 'Sala', type: 'stream', pos: 2 }],
      ...links.map((l, i) => [`groups/gteste/channels/txt/messages/mensagem${i}00000000`, { uid: i % 2 ? 'ua' : 'ub', name: i % 2 ? 'Ana' : 'Bia', text: `olha isso ${S}${l}`, at: { $ms: Date.now() - 60000 + i * 1000 } }])],
  });
  const abre = (uid, porta, env) => { const dados = path.join(raiz, uid); fs.mkdirSync(dados); return Janela.abre({ porta, contas: A, banco: D, dados, conta: `${uid}@teste.com`, env: { SP_MEXE: '1', ...env } }); };
  // Primeiro a versão com as regras normais: o endereço deste PC não pode nem ser procurado.
  b = await abre('ub', P2, { SP_LINKS: 'normal' }); await b.ate(/^olha isso/); await espera(3000);
  ok('regras normais: nenhum pedido para este PC', pedidos.length === 0 && !(await b.tem(/^cartão/)), pedidos.join());
  a = await abre('ua', P1, { SP_LINKS: 'local', SP_DISCORD: CANO }); await a.ate(/^olha isso/);
  ok('segue o redirecionamento (só título)', await ate(() => a.tem('cartão Só um título')));
  ok('imagem direta', await ate(async () => (await a.nomes()).filter((x) => x === 'imagem do link').length >= 1), `${pedidos.length} pedidos`);
  if (fotos) await a.foto(path.join(fotos, 'links_baixo.png'));
  await a.pede({ cmd: 'size', w: 1280, h: 1000 }); for (let i = 0; i < 6; i++) { await a.pede({ cmd: 'wheel', x: 700, y: 400, d: 6 }); await espera(150); }
  ok('cartão de notícia', await ate(() => a.tem('Título & notícia de verdade')) || await a.tem(/^T.*notícia de verdade/), (await a.nomes()).filter((x) => /cartão/.test(x)).join(' | '));
  ok('cartão grande', await ate(() => a.tem('cartão Vídeo novo')));
  if (fotos) { await espera(600); await a.foto(path.join(fotos, 'links.png')); }
  ok('laço de redirecionamento para em 5', pedidos.filter((x) => x === '/roda').length === 5, String(pedidos.filter((x) => x === '/roda').length));
  await a.clica('Título & notícia de verdade').catch(() => a.clica(/^T.*notícia de verdade/)); ok('clicar no título abre o link', await ate(() => a.log.join('').includes(`[abrir] ${S}/noticia`)));
  const n = pedidos.length; await a.pede({ cmd: 'key', vk: 0x21 }); await espera(300); ok('não busca de novo o que já tem', pedidos.length === n);
  await a.pede({ cmd: 'size', w: 1280, h: 800 });
  // ---- Discord ----
  await espera(1500); ok('fora de sala: nem liga para o Discord', !aperto);
  await b.entra(); await a.entra(); const t0 = Date.now();
  await ate(() => status.length, 9000);
  ok('na sala', status.at(-1)?.activity?.details === 'Na sala' && status.at(-1).activity.type === 0 && aperto?.client_id === '1562274053866127552', JSON.stringify(status.at(-1)));
  await ate(() => status.at(-1)?.activity?.state === 'Na sala com 2 pessoas', 9000); ok('conta as pessoas', status.at(-1)?.activity?.state === 'Na sala com 2 pessoas');
  await b.transmite(); await a.assiste(); await ate(() => status.at(-1)?.activity?.type === 3, 9000);
  ok('assistindo', status.at(-1)?.activity?.details === 'Bia' && status.at(-1).activity.status_display_type === 2 && status.at(-1).activity.timestamps.start > t0 - 60000, JSON.stringify(status.at(-1)?.activity));
  await b.clica('Parar transmissão'); await a.transmite(); await b.assiste(); await ate(() => status.at(-1)?.activity?.state === '1 pessoa assistindo', 12000);
  ok('transmitindo', status.at(-1)?.activity?.details === 'Transmitindo a tela' && status.at(-1).activity.state === '1 pessoa assistindo', JSON.stringify(status.at(-1)?.activity));
  const passo = status.slice(1).map((x, i) => x.t - status[i].t); ok('no mínimo 4 s entre um aviso e outro', Math.min(...passo) >= 3900, passo.join());
  cliente.write(quadro(3, { oi: 1 })); ok('responde o "está aí?"', await ate(() => pong?.oi === 1, 3000));
  await a.clica('Sair da sala'); await ate(() => status.at(-1) && !status.at(-1).activity, 9000); ok('saiu da sala: limpa', !status.at(-1).activity);
  const k = status.length; cliente.destroy(); await a.entra(); await ate(() => status.length > k, 22000); ok('o Discord caiu: liga de novo sozinho', status.length > k);
  { const c = (await a.pede({ cmd: 'dump' })).find((x) => x[0] === 'Fechar'); await a.pede({ cmd: 'click', x: 250, y: 754 }); } await a.clica('Geral').catch(() => {}); if (fotos) await a.foto(path.join(fotos, 'geral.png'));
  await a.clica('Status no Discord'); await ate(() => !status.at(-1).activity, 9000); ok('desligou nas configurações: limpa', !status.at(-1).activity);
  await a.clica('Prévia de links no chat'); await a.tecla(27); await a.clica('geral'); await espera(500); ok('prévia desligada: some', !(await a.tem(/^cartão/)));
} catch (e) { ok('teste', false, e.stack); }
console.log('falhas', falhas); await fim(); process.exit(falhas ? 1 : 0);
