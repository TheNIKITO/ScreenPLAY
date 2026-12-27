// O banco em Rust com a internet ruim: quedas, respostas perdidas, credencial vencendo, conta desativada… Cada cena tem o seu servidor.
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { ANA, BIA, CAR, DID, FOTO, GID, TXT, mid, semente } from './dados.mjs';
import { Bia, espera, recusa, servidor } from './roda.mjs';
const T = { gid: GID, cid: TXT };
let falhas = 0, feitos = 0;
const certo = (nome, ok, extra) => { feitos++; if (!ok) { falhas++; console.log('✗', nome, extra === undefined ? '' : JSON.stringify(extra).slice(0, 600)); } };
const msg = (id, texto, quem = ANA) => [`groups/${GID}/channels/${TXT}/messages/${id}`, { uid: quem, name: quem === ANA ? 'Ana' : 'Bia', text: texto, at: new Date() }];
async function cena(nome, porta, f, { dbVia, antes, env } = {}) {
  const srv = await servidor(9100 + porta, 8100 + porta, env);
  if (dbVia) srv.env.SP_FALSO = `127.0.0.1:${9100 + porta}:${dbVia}`;
  if (antes) await antes(srv);
  await srv.pede('semente', semente({ membros: [ANA, BIA, CAR] }));
  const bia = new Bia(srv.env, path.join(os.tmpdir(), `sp-firme-${process.pid}-${porta}.dat`));
  const t0 = Date.now();
  try { await bia.pede('entra', { email: 'bia@x.com', senha: 'senha123' }); await f(srv, bia); } catch (e) { falhas++; console.log(`✗ ${nome} parou:`, e.message); }
  if (bia.saiu !== undefined) { falhas++; console.log(`✗ ${nome}: o Rust fechou sozinho (${bia.saiu})`); }
  bia.fecha(); srv.kill();
  console.log(`  ${nome}: ${((Date.now() - t0) / 1000).toFixed(1)} s`);
}
const conversa = (srv) => srv.pede(`conversa?gid=${GID}&cid=${TXT}`);
const vendo = (bia, srv, ms) => conversa(srv).then((x) => bia.ate('c', (l) => JSON.stringify(l.map((m) => [m.id, m.text])) === JSON.stringify(x), ms));

// Cai 12 vezes; enquanto está fora, mensagens entram, mudam e somem. Na volta, a tela tem de bater com o banco.
const cortes = (modo) => async (srv, bia) => {
  await srv.pede(`resumo?m=${modo}`);
  await bia.ouve('c', 'conversa', T); await bia.ouve('g', 'grupos'); await bia.ouve('ch', 'canais', T); await vendo(bia, srv); await bia.ate('ch', (l) => l.length === 2);
  let n = 120, vivos = Array.from({ length: 120 }, (_, i) => mid(i + 1));
  for (let i = 0; i < 12; i++) {
    await srv.pede(`cai?ms=${100 + 60 * (i % 4)}`);
    const docs = [];
    for (let k = 0; k <= i % 3; k++) { docs.push(msg(mid(++n), `nova ${n}`)); vivos.push(mid(n)); }
    for (let k = 0; k < i % 4; k++) { const x = vivos.splice(vivos.length - 1 - ((i * 7 + k * 11) % 40), 1)[0]; docs.push([`groups/${GID}/channels/${TXT}/messages/${x}`, null]); }
    docs.push(msg(vivos.at(-3), `mudada ${i}`), [`groups/${GID}/channels/extra`, i % 2 ? null : { name: `extra ${i}`, type: 'text', pos: 3 }]);
    await srv.pede('semente', { docs });
    const antes = bia.visto.get('c').n;
    await vendo(bia, srv, 9000); await bia.ate('ch', (l) => l.length === (i % 2 ? 2 : 3));
    await espera(60); certo(`corte ${i} (${modo}): sem piscar`, bia.visto.get('c').n - antes <= 2, bia.visto.get('c').n - antes);
  }
  certo(`cortes (${modo}): grupos sem repetir à toa`, bia.visto.get('g').n <= 2, bia.visto.get('g').n);
};
// Chega a mensagem, a ligação cai antes do marcador do servidor, e a mensagem é apagada antes de voltar. O servidor nem sabe
// que ela chegou aqui, então não avisa que saiu: quem tem de desconfiar é o app.
const fantasma = async (srv, bia) => {
  await srv.pede('resumo?m=preciso'); await bia.ouve('c', 'conversa', T); await vendo(bia, srv);
  for (let i = 0; i < 5; i++) {
    await srv.pede('meio'); await srv.pede('semente', { docs: [msg(`some${i}`, `some ${i}`)] }); await espera(60);
    await srv.pede('semente', { docs: [[msg(`some${i}`)[0], null], msg(`fica${i}`, `fica ${i}`)] });
    const l = await bia.ate('c', (x) => x.at(-1).text === `fica ${i}`, 5000); certo(`fantasma ${i}: a apagada não ficou na tela`, !l.some((m) => m.text.startsWith('some')), l.slice(-3).map((m) => m.text));
  }
  await vendo(bia, srv);
};
// Cortes no meio de uma conversa correndo: nada se perde nem se repete.
const correndo = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv);
  const manda = (async () => { for (let i = 0; i < 40; i++) { await srv.pede('semente', { docs: [msg(`corre${String(i).padStart(15, '0')}`, `corre ${i}`)] }); await espera(100); } })();
  for (let i = 0; i < 5; i++) { await espera(700); await srv.pede('corta'); }
  await manda; const l = await vendo(bia, srv, 9000);
  certo('correndo: todas, uma vez só e em ordem', l.filter((m) => m.text.startsWith('corre')).map((m) => m.text).join() === Array.from({ length: 40 }, (_, i) => `corre ${i}`).join());
};
const queda = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv);
  await srv.pede('cai?ms=10000'); const t0 = Date.now();
  const r = await recusa(bia.pede('reage', { ...T, mid: mid(120), emoji: '🔥', on: true })); certo('reagir sem internet avisa', r === 'unavailable' && Date.now() - t0 < 9500, [r, Date.now() - t0]);
  await bia.ate('rede', (v) => v === false, 9000);
  const p = bia.pede('manda', { ...T, texto: 'durante a queda' }), q = bia.pede('manda', { did: DID, texto: 'privada na queda' });
  await Promise.all([p, q]); await bia.ate('rede', (v) => v === true, 25000); await bia.ate('c', (l) => l.at(-1).text === 'durante a queda', 15000);
  certo('mandada na queda: uma vez só', (await conversa(srv)).filter((m) => m[1] === 'durante a queda').length === 1);
  certo('avisos da rede: caiu e voltou', bia.visto.get('rede').n === 2, bia.visto.get('rede')); certo('voltou logo', Date.now() - t0 < 26000, Date.now() - t0);
};
const perdida = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv);
  for (let i = 0; i < 5; i++) { await srv.pede('engole?n=1'); await bia.pede('manda', { ...T, texto: `só uma ${i}` }); }
  certo('resposta perdida não duplica', (await conversa(srv)).filter((m) => m[1].startsWith('só uma')).length === 5);
  await srv.pede('engole?n=1'); await bia.pede('manda', { did: DID, texto: 'só uma' }); certo('nem na privada', (await srv.pede('docs')).filter((d) => d.startsWith(`dms/${DID}/messages/`)).length === 2);
  // tentar de novo a mesma mensagem (o botão de reenviar) também não duplica
  await bia.pede('manda', { ...T, mid: 'mesma', texto: 'igual' }); await bia.pede('manda', { ...T, mid: 'mesma', texto: 'igual' }); await bia.pede('manda', { did: DID, mid: 'mesma', texto: 'igual' }); await bia.pede('manda', { did: DID, mid: 'mesma', texto: 'igual' });
  certo('reenviar não duplica', (await srv.pede('docs')).filter((d) => d.endsWith('/mesma')).length === 2);
};
const contagem = async (srv, bia) => {
  await srv.pede('filtro?q=messages'); await srv.pede('pedidos'); await bia.ouve('c', 'conversa', T); await vendo(bia, srv); await espera(300);
  certo('contagem errada: pede de novo uma vez', (await srv.pede('pedidos')).filter((p) => p.q && p.q.from[0].collectionId === 'messages').length === 2);
  // limite do dia: espera bastante entre as tentativas
  await srv.pede('cota?fim=1'); await srv.pede('chamadas'); await srv.pede('corta'); await espera(8000);
  const n = (await srv.pede('chamadas')).Listen; certo('limite do dia: não fica insistindo', n <= 2, n);
};
const vence = (s, ms) => async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await bia.ouve('g', 'grupos'); await vendo(bia, srv);
  const t0 = Date.now(); let i = 0;
  while (Date.now() - t0 < ms) { await srv.pede('semente', { docs: [msg(`vence${String(++i).padStart(15, '0')}`, `vence ${i}`)] }); await espera(400); }
  const l = await vendo(bia, srv, 5000); certo(`credencial de ${s} s: nada se perdeu`, l.at(-1).text === `vence ${i}`);
  const c = await srv.pede('chamadas'); certo(`credencial de ${s} s: trocou de ligação sem exagero`, c.Listen >= 2 && c.Listen <= 5, c); certo(`credencial de ${s} s: ninguém percebeu`, !bia.visto.get('rede'), bia.visto.get('rede'));
};
// O Google encerra a ligação de tempos em tempos (GOAWAY): pedidos e escuta passam para outra sem ninguém notar.
const troca = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv); const t0 = Date.now(); let i = 0;
  while (Date.now() - t0 < 14000) { await bia.pede('manda', { ...T, texto: `troca ${++i}` }); await bia.pede('membro', { gid: GID, uid: ANA }); await espera(120); }
  const l = await vendo(bia, srv, 5000); certo('ligação encerrada pelo servidor: tudo chegou uma vez só', l.at(-1).text === `troca ${i}` && (await srv.pede('docs')).filter((d) => d.includes('/messages/')).length === 121 + i, i);
  certo('ligação encerrada: ninguém percebeu', !bia.visto.get('rede'), bia.visto.get('rede')); console.log(`  ${i} mensagens com a ligação trocando a cada 2,5 s: ${JSON.stringify(await srv.pede('chamadas'))}`);
};
const contas = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await bia.ouve('g', 'grupos'); await vendo(bia, srv);
  // acordou do sono: volta na hora, sem mudar nada na tela
  const n = bia.visto.get('c').n; await srv.pede('semente', { docs: [msg('sono', 'enquanto dormia')] }); await bia.pede('acorda'); await vendo(bia, srv); await espera(200); certo('acordar não pisca', bia.visto.get('c').n - n === 1, bia.visto.get('c').n - n);
  // sair ouvindo: para tudo
  await bia.pede('sai'); await espera(100); const m = bia.visto.get('c').n; await srv.pede('semente', { docs: [msg('depois', 'depois de sair')] }); await espera(300);
  certo('saiu: não vê mais nada', bia.visto.get('c').n === m && !(await srv.pede('escutas')).flat().length, await srv.pede('escutas')); certo('sem conta não grava', await recusa(bia.pede('manda', { ...T, texto: 'x' })) === 'auth/no-user');
  certo('sem conta ainda confere nick', !(await bia.pede('nick_livre', { nick: 'carla' })) && await bia.pede('nick_livre', { nick: 'Zé da Silva' }));
  // outra conta no mesmo programa
  await srv.pede('semente', { docs: [['groups/socarlasocarlasocar1', { name: 'Só da Carla', ownerUid: CAR, invite: 'CARLACAR', memberUids: [CAR], members: { [CAR]: { name: 'Carla', via: '' } }, createdAt: new Date() }]] });
  const eu = await bia.pede('entra', { email: 'carla@x.com', senha: 'senha123' }); certo('outra conta', eu.uid === CAR && eu.nick === 'Carla', eu); await bia.ouve('g', 'grupos'); await bia.ate('g', (l) => l.length === 2 && l.some((x) => x.name === 'Só da Carla'));
  // conta apagada pelo dono do projeto: avisa e volta para a tela de entrar
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv); await srv.pede(`apaga_conta?uid=${CAR}`); certo('renovar falha', await recusa(bia.pede('renova')) === 'auth/user-not-found'); await bia.ate('conta', (v) => v === 'perdida'); await espera(200);
  certo('conta perdida: parou de ouvir e esqueceu', !(await srv.pede('escutas')).flat().length && await bia.pede('carrega') === null);
  await srv.pede('chamadas'); await espera(1500); certo('conta perdida: quieto', !(await srv.pede('chamadas')).Listen);
  await bia.pede('entra', { email: 'bia@x.com', senha: 'senha123' }); await bia.ouve('g', 'grupos'); await bia.ate('g', (l) => l.length === 1); feitos++;
};
// Cabo solto: os pacotes somem sem ninguém avisar.
const via = 8170; let mudo = false;
const proxy = net.createServer((a) => { const b = net.connect(8160, '127.0.0.1'), calado = () => mudo || a.morto; a.on('data', (d) => { if (calado()) a.morto = true; else b.write(d); }); b.on('data', (d) => { if (calado()) a.morto = true; else a.write(d); }); a.on('close', () => b.destroy()); b.on('close', () => { if (!calado()) a.destroy(); }); a.on('error', () => {}); b.on('error', () => {}); });
const cabo = async (srv, bia) => {
  await bia.ouve('c', 'conversa', T); await vendo(bia, srv);
  mudo = true; await srv.pede('semente', { docs: [msg('cabo1', 'sem cabo')] }); await espera(1500); mudo = false; const t0 = Date.now(); await bia.pede('acorda'); await vendo(bia, srv, 4000); certo('cabo solto + acordar: volta logo', Date.now() - t0 < 3000, Date.now() - t0);
  mudo = true; await srv.pede('semente', { docs: [msg('cabo2', 'sem cabo de novo')] }); await espera(3000); mudo = false; const t1 = Date.now(); await vendo(bia, srv, 58000); console.log(`  cabo solto: percebeu sozinho em ${((Date.now() - t1) / 1000).toFixed(0)} s`); feitos++;
};
const parado = async (srv, bia) => {
  // muita gente e imagens grandes na conversa
  await srv.pede('semente', { docs: Array.from({ length: 60 }, (_, i) => [`profiles/pessoa${i}`, { fx: 'ice', photo: FOTO }]) });
  await Promise.all(Array.from({ length: 60 }, (_, i) => [bia.ouve(`p${i}`, 'perfil', { uid: `pessoa${i}` }), bia.ouve(`q${i}`, 'status', { uid: `pessoa${i}` })]).flat());
  await Promise.all(Array.from({ length: 60 }, (_, i) => [bia.ate(`p${i}`, (p) => p.fx === 'ice'), bia.ate(`q${i}`, (p) => p.on === false)]).flat()); feitos++;
  const grande = `data:image/png;base64,${'A'.repeat(78000)}`;
  await srv.pede('semente', { docs: Array.from({ length: 50 }, (_, i) => { const m = msg(`img${i}`, `imagem ${i}`); m[1].att = { kind: 'image', name: 'a.png', size: 9, mime: 'image/png', w: 1, h: 1, thumb: grande, fid: 'f', chunks: 1 }; return m; }) });
  const t0 = Date.now(); await bia.ouve('c', 'conversa', T); await bia.ate('c', (l) => l.filter((m) => m.att?.thumb.length === grande.length).length === 50); console.log(`  50 mensagens com imagem (4 MB): ${Date.now() - t0} ms`); feitos++;
  await bia.ouve('c', 'conversa', T); await espera(1000);
  const a = await bia.pede('cpu'); await srv.pede('chamadas'); await espera(20000); const gasto = await bia.pede('cpu') - a; const c = await srv.pede('chamadas');
  console.log(`  parado por 20 s com 121 escutas: ${gasto} ms de processador, pedidos: ${JSON.stringify(c)}`); certo('parado não gasta', gasto <= 32 && !Object.keys(c).length, { gasto, c });
};
const so = process.argv[2];
const todas = [
  ['cortes (contagem)', 31, cortes('filtro')], ['cortes (exato)', 32, cortes('exato')], ['conversa correndo', 33, correndo], ['fantasma', 43, fantasma], ['queda de 10 s', 34, queda], ['resposta perdida', 35, perdida], ['contagem e limite', 36, contagem],
  ['credencial de 20 s', 37, vence(20, 45000), { antes: (s) => s.pede('validade?s=20') }], ['credencial de 272 s', 38, vence(272, 45000), { antes: (s) => s.pede('validade?s=272') }], ['contas', 39, contas], ['ligação encerrada', 42, troca, { env: { SP_IDADE: '2500' } }], ['cabo solto', 60, cabo, { dbVia: via }], ['parado', 41, parado],
].filter((c) => !so || c[0].includes(so));
await new Promise((r) => proxy.listen(via, '127.0.0.1', r));
await Promise.all(todas.map((c) => cena(...c)));
console.log(`firme: ${feitos} conferências, ${falhas} falhas`);
process.exit(falhas ? 1 : 0);
