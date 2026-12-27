// Ao vivo, nos dois sentidos: Ana usa a biblioteca oficial (o código da versão em Electron) e Bia usa o Rust.
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { abre } from './oficial.mjs';
import { ANA, BIA, CAR, DID, FOTO, GID, SALA, TXT, mid, semente } from './dados.mjs';
import { Bia, Olha, espera, recusa, servidor } from './roda.mjs';
const [A, D] = [Number(process.argv[2] || 9111), Number(process.argv[3] || 8111)];
const srv = await servidor(A, D);
let falhas = 0, feitos = 0;
const certo = (nome, ok, extra) => { feitos++; if (!ok) { falhas++; console.log('✗', nome, extra === undefined ? '' : JSON.stringify(extra).slice(0, 700)); } };
const igual = (nome, a, b) => {
  let x = a, y = b;   // em listas, mostra só o primeiro item diferente
  if (Array.isArray(a) && Array.isArray(b)) { const i = Math.max(0, a.findIndex((v, k) => JSON.stringify(v) !== JSON.stringify(b[k]))); x = { i, de: a.length, v: a[i] }; y = { i, de: b.length, v: b[i] }; }
  certo(nome, JSON.stringify(a) === JSON.stringify(b), { bia: x, ana: y });
};
const t0 = Date.now(), marca = (n) => { if (process.env.SP_TEMPO) console.log(`${((Date.now() - t0) / 1000).toFixed(1)}s ${n}`); };
const T = { gid: GID, cid: TXT };
// A mensagem como a versão oficial entrega, arrumada do jeito que o Rust conta.
const EMOJIS = ['👍', '❤️', '😂', '😮', '😢', '🔥', '🎉', '👀'];
const ord = (o) => (o && typeof o === 'object' && !Array.isArray(o) ? Object.fromEntries(Object.keys(o).sort().map((k) => [k, ord(o[k])])) : Array.isArray(o) ? o.map(ord) : o);
const comoBia = (m) => { const r = {}; for (const e of EMOJIS) { const u = Object.entries(m.r).filter(([, l]) => l.includes(e)).map(([x]) => x).sort(); if (u.length) r[e] = u; } const att = m.att && { ...m.att, mime: m.att.mime || '' }; return ord({ id: m.id, uid: m.uid, name: m.name, text: m.text, at: Math.floor(m.at), att: att || null, r }); };
const bat = async (nome, f) => { const t0 = Date.now(); for (;;) { const [x, y] = f(); if (JSON.stringify(x) === JSON.stringify(y)) { feitos++; return; } if (Date.now() - t0 > 4000) { igual(nome, x, y); return; } await espera(15); } };

const conta = path.join(os.tmpdir(), `sp-bia-${process.pid}.dat`);
const S = await abre(A, D);
await srv.pede('semente', semente({ membros: [ANA, BIA, CAR] }));
const bia = new Bia(srv.env, conta), ana = new Olha();
try {
  await Promise.all([S.signIn('ana@x.com', 'senha123'), bia.pede('entra', { email: 'bia@x.com', senha: 'senha123' })]);
  while (!S.profile()) await espera(20);
  S.groups.watchGroups(ana.em('g'), ana.erro('g')); S.chat.watch(T, ana.em('c'), ana.erro('c')); S.dms.watch(ana.em('p'), ana.erro('p')); S.pings.watch(ana.em('a'), ana.erro('a'));
  S.groups.watchChannels(GID, ana.em('ch'), ana.erro('ch')); S.groups.watchRooms(GID, ana.em('s'), ana.erro('s')); S.watchProfile(BIA, ana.em('pf')); S.watchPresence(BIA, ana.em('st'));
  await Promise.all([bia.ouve('g', 'grupos'), bia.ouve('c', 'conversa', T), bia.ouve('p', 'privadas'), bia.ouve('a', 'avisos'), bia.ouve('ch', 'canais', T), bia.ouve('s', 'salas', T), bia.ouve('pf', 'perfil', { uid: ANA }), bia.ouve('st', 'status', { uid: ANA })]);

  // grupos
  const g0 = await bia.ate('g', (l) => l.length === 1);
  certo('grupo', g0[0].name === 'Amigos' && g0[0].owner === ANA && g0[0].invite === 'ABCDEFGH' && g0[0].names[ANA] === 'Ana' && g0[0].uids.length === 3 && g0[0].created > 1e12, g0);
  const novo = await S.groups.createGroup('Novo');
  const cod = (await ana.ate('g', (l) => l.some((x) => x.id === novo))).find((x) => x.id === novo).invite;
  await espera(100); certo('grupo dos outros não aparece', bia.v('g').length === 1);
  igual('entrar no grupo', await bia.pede('entra_grupo', { codigo: `${cod.slice(0, 4)} - ${cod.slice(4).toLowerCase()}` }), { already: false, gid: novo, name: 'Novo' });
  igual('entrar de novo', await bia.pede('entra_grupo', { codigo: cod }), { already: true, gid: novo, name: 'Novo' });
  await bia.ate('g', (l) => l.length === 2); await ana.ate('g', (l) => l.find((x) => x.id === novo).memberUids.includes(BIA)); feitos++;
  await S.groups.updateGroup(novo, { name: 'Renomeado' }); await S.groups.updateGroup(novo, { photo: FOTO });
  await bia.ate('g', (l) => l.some((x) => x.name === 'Renomeado' && x.photo === FOTO)); feitos++;
  await bia.ouve('ch2', 'canais', { gid: novo }); await bia.ate('ch2', (l) => l.length === 2);
  certo('canais novos em ordem', bia.v('ch2').map((c) => c.name).join() === 'geral,Transmissão' && bia.v('ch2')[0].text && !bia.v('ch2')[1].text);
  await bia.pede('para', { k: 'ch2' });
  await bia.pede('sai_grupo', { gid: novo }); await bia.ate('g', (l) => l.length === 1); await ana.ate('g', (l) => !l.find((x) => x.id === novo).memberUids.includes(BIA)); feitos++;
  certo('dono não sai do grupo', await recusa(S.groups.leaveGroup(novo)) === 'permission-denied');
  certo('membro não muda o grupo', await recusa(bia.pede('apaga_grupo', { gid: GID })) === 'permission-denied');
  // tirada do grupo enquanto olha: um erro só, e nada de insistir
  await bia.pede('entra_grupo', { codigo: cod }); await bia.ate('g', (l) => l.length === 2);
  const c2 = (await uma((cb) => S.groups.watchChannels(novo, cb)))[0].id;
  await Promise.all([bia.ouve('x1', 'canais', { gid: novo }), bia.ouve('x2', 'conversa', { gid: novo, cid: c2 }), bia.ouve('x3', 'salas', { gid: novo })]);
  await Promise.all(['x1', 'x2', 'x3'].map((k) => bia.ate(k, () => true)));
  await srv.pede(`membro?gid=${novo}&uid=${BIA}&sai=1`); await bia.ate('g', (l) => l.length === 1); await espera(400);
  for (const k of ['x1', 'x2', 'x3']) certo(`tirada do grupo: erro em ${k}`, bia.visto.get(k).erro === 'permission-denied' && bia.visto.get(k).erros === 1, bia.visto.get(k));
  await srv.pede('pedidos'); await espera(1500); certo('não insiste depois da recusa', !JSON.stringify(await srv.pede('pedidos')).includes(novo));
  await S.groups.deleteGroup(novo); await ana.ate('g', (l) => l.length === 1); feitos++;

  // canais e salas
  marca('canais e salas');
  const nc = await S.groups.createChannel(GID, 'depois', 'text'); await bia.ate('ch', (l) => l.length === 3 && l[2].id === nc);
  await S.groups.renameChannel(GID, nc, 'mudou'); await bia.ate('ch', (l) => l[2].name === 'mudou'); await S.groups.deleteChannel(GID, nc); await bia.ate('ch', (l) => l.length === 2); feitos += 3;
  await S.groups.setRoom(GID, SALA, [{ uid: ANA, name: 'Ana', live: false }, { uid: BIA, name: 'Bia', live: true }]);
  await bia.ate('s', (s) => s[SALA].people.length === 2 && s[SALA].people[1].live === true && Math.abs(s[SALA].at - Date.now()) < 3000); feitos++;
  await bia.pede('sala', { ...T, cid: SALA, people: [] }); await ana.ate('s', (s) => s[SALA].people.length === 0); feitos++;
  certo('só o dono mexe nos canais', await recusa(bia.pede('sala', { gid: 'outro', cid: 'x', people: [] })) === 'permission-denied');

  // conversa
  marca('conversa');
  const c = await bia.ate('c', (l) => l.length === 50);
  certo('as 50 mais novas, em ordem', c[0].text === 'mensagem 71' && c[49].text === 'mensagem 120');
  await bat('conversa igual', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  const v1 = await bia.pede('velhas', { k: 'c', ...T }), v2 = await bia.pede('velhas', { k: 'c', ...T }), v3 = await bia.pede('velhas', { k: 'c', ...T });
  igual('páginas antigas sem buraco nem repetição', [...v3, ...v2, ...v1, ...c].map((m) => m.id), Array.from({ length: 120 }, (_, i) => mid(i + 1)));
  await S.chat.send(T, 'oi Bia ❤️ "aspas" \\ barra\nlinha'); await bia.ate('c', (l) => l.at(-1).text === 'oi Bia ❤️ "aspas" \\ barra\nlinha' && l.length === 50); feitos++;
  await bia.pede('manda', { ...T, texto: '  oi Ana 😀  ' }); await ana.ate('c', (l) => l.at(-1).text === 'oi Ana 😀' && l.at(-1).uid === BIA && l.at(-1).name === 'Bia'); feitos++;
  await bat('depois das novas', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  const alvo = bia.v('c').at(-1).id;
  await S.chat.react(T, alvo, '🔥', true); await bia.pede('reage', { ...T, mid: alvo, emoji: '🔥', on: true }); await bia.pede('reage', { ...T, mid: alvo, emoji: '👍', on: true });
  await bia.ate('c', (l) => l.at(-1).r['🔥']?.length === 2 && l.at(-1).r['👍']?.length === 1); await bat('reações', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  await bia.pede('reage', { ...T, mid: alvo, emoji: '🔥', on: false }); await S.chat.react(T, alvo, '🔥', false); await bia.ate('c', (l) => !l.at(-1).r['🔥']); await bat('sem reações', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  certo('não apaga a dos outros', await recusa(bia.pede('apaga', { ...T, mid: mid(119) })) === 'permission-denied');
  await bia.pede('apaga', { ...T, mid: alvo }); await S.chat.remove(T, { id: mid(100) }); await S.chat.remove(T, { id: mid(110) });
  await bia.ate('c', (l) => l.length === 50 && !l.some((m) => [alvo, mid(100), mid(110)].includes(m.id))); await bat('apagadas: a janela puxa as mais velhas', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  await Promise.all(Array.from({ length: 30 }, (_, i) => (i % 2 ? S.chat.send(T, `rajada ${i}`) : bia.pede('manda', { ...T, texto: `rajada ${i}` }))));
  await bia.ate('c', (l) => l.filter((m) => m.text.startsWith('rajada')).length === 30); await bat('rajada nos dois sentidos', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  await recusa(bia.pede('manda', { ...T, texto: '   ' })); certo('texto vazio não vai', bia.v('c').at(-1).text !== '');

  // anexos, nos dois sentidos
  marca('anexos, nos dois sentidos');
  const sha = (b) => crypto.createHash('sha256').update(b).digest('base64');
  for (const n of [1, 540000, 540001, 8 * 1024 * 1024]) {
    const b = crypto.randomBytes(n), partes = []; for (let i = 0; i < n; i += 540000) partes.push(b.subarray(i, i + 540000).toString('base64'));
    marca(`anexo de ${n}`);
    const base = { kind: 'file', name: `a ${n}.bin`, size: n, mime: 'application/octet-stream' };
    const up = await S.chat.upload(T, partes); await S.chat.send(T, '', { ...base, ...up });
    const m = (await bia.ate('c', (l) => l.at(-1).att?.name === base.name)).at(-1);
    igual(`Ana manda ${n}, Bia baixa`, await bia.pede('baixa', { ...T, att: m.att }), { sha: sha(b), size: n });
    const f = path.join(os.tmpdir(), `sp-anexo-${process.pid}`); fs.writeFileSync(f, b);
    const up2 = await bia.pede('guarda', { ...T, arquivo: f }); fs.unlinkSync(f); igual('mesmos pedaços', up2.chunks, up.chunks);
    await bia.pede('manda', { ...T, texto: 'olha', att: { ...base, ...up2 } });
    const m2 = (await ana.ate('c', (l) => l.at(-1).att?.fid === up2.fid)).at(-1);
    certo(`Bia manda ${n}, Ana baixa`, sha(Buffer.concat((await S.chat.download(T, m2.att)).map((p) => Buffer.from(p, 'base64')))) === sha(b));
    await bia.pede('apaga', { ...T, mid: m2.id, att: m2.att }); await S.chat.remove(T, { id: m.id, att: m.att });
  }
  certo('apagar leva os pedaços junto', !(await srv.pede('docs')).some((p) => p.includes('/files/')));
  const img = await S.chat.upload(T, ['AAAA']); await S.chat.send(T, 'foto', { kind: 'image', name: 'f.png', size: 3, mime: 'image/png', w: 64, h: 32, thumb: FOTO, ...img });
  const dir = await S.chat.announce(T); const D1 = { kind: 'direct', name: 'filme.mkv', size: 987654321, peer: 'ABCDEFGHJKLMNPQR', sha: 'a'.repeat(43), chunks: 1, ...dir };
  await S.chat.send(T, 'olha o filme', D1); await S.chat.send(T, '', D1);
  await bia.ate('c', (l) => l.at(-1).att?.kind === 'direct' && l.at(-1).text === '' && l.at(-2).text === 'olha o filme' && l.at(-1).att.size === 987654321 && l.at(-3).att.kind === 'image'); await bat('imagem e arquivo grande', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);

  // e a Bia manda um arquivo grande: a Ana vê a etiqueta certa, sem o recado das versões antigas, e a Bia consegue apagar
  const D2 = { kind: 'direct', name: 'jogo.zip', size: 1024 ** 3, peer: 'RQPNMLKJHGFEDCBA', sha: 'Zz-_'.repeat(10) + 'abc', chunks: 1, fid: await bia.pede('anuncia', T) };
  const g1 = await bia.pede('manda', { ...T, texto: 'o meu', att: D2 }); await bia.pede('manda', { ...T, texto: '', att: D2 });
  await ana.ate('c', (l) => l.at(-1).att?.name === 'jogo.zip' && l.at(-2).att?.name === 'jogo.zip'); const [g2, g3] = ana.v('c').slice(-2);
  igual('arquivo grande da Bia na Ana', ord(g2.att), ord(D2)); igual('textos', [g2.text, g3.text], ['o meu', '']); await bat('arquivo grande nos dois', () => [bia.v('c').map(ord), ana.v('c').map(comoBia)]);
  await bia.pede('apaga', { ...T, mid: g1, att: D2 }); await ana.ate('c', (l) => !l.some((m) => m.id === g1)); feitos++;

  // privadas
  marca('privadas');
  const p0 = await bia.ate('p', (l) => l.length === 1); certo('privada não lida', p0[0].last.text === 'oi Bia' && !p0[0].read[BIA] && p0[0].names[ANA] === 'Ana', p0);
  await bia.ouve('pc', 'conversa', { did: DID }); await bia.ate('pc', (l) => l.length === 1);
  await S.chat.send({ did: DID }, 'segredo'); await bia.ate('p', (l) => l[0].last.text === 'segredo' && l[0].last.at === l[0].at); await bia.ate('pc', (l) => l.at(-1).text === 'segredo'); feitos++;
  await bia.pede('li', { did: DID }); await ana.ate('p', (l) => l[0].read[BIA] >= l[0].at); feitos++;
  await bia.pede('manda', { did: DID, texto: 'x'.repeat(300) }); await ana.ate('p', (l) => l[0].last.text === 'x'.repeat(120) && l[0].last.uid === BIA && l[0].read[BIA] >= l[0].at); feitos++;
  igual('abrir a que já existe', await bia.pede('privada', { uid: ANA, gid: GID }), DID);
  igual('abrir uma nova', await bia.pede('privada', { uid: CAR, gid: GID }), `${BIA}_${CAR}`); await bia.ate('p', (l) => l.length === 2); feitos++;
  certo('comigo mesma não', await recusa(bia.pede('privada', { uid: BIA, gid: GID })) === 'dm/self'); certo('ninguém', await recusa(bia.pede('privada', { uid: 'x'.repeat(28), gid: GID })) === 'dm/no-user');

  // menções, perfil e status
  marca('menções, perfil e status');
  await S.pings.send(GID, TXT, 'geral', 'olha\n isso @Bia', [BIA]); await bia.ate('a', (l) => l.length === 2 && l[0].text === 'olha isso @Bia' && l[0].name === 'Ana' && l[0].ch === 'geral'); feitos++;
  await bia.pede('limpa_avisos', { ids: bia.v('a').map((x) => x.id) }); await bia.ate('a', (l) => l.length === 0); feitos++;
  await bia.pede('marca', { ...T, canal: 'geral', texto: 'oi @Ana', uids: [ANA] }); await ana.ate('a', (l) => l.length === 1 && l[0].from === BIA); feitos++;
  igual('perfil', bia.v('pf'), { fx: 'fire', photo: FOTO }); await S.saveProfile({ fx: '' }); await bia.ate('pf', (p) => p.fx === '' && p.photo === FOTO);
  await bia.pede('perfil', { fx: 'neon' }); await ana.ate('pf', (p) => p.fx === 'neon' && p.photo === ''); await bia.pede('perfil', { photo: FOTO }); await ana.ate('pf', (p) => p.fx === 'neon' && p.photo === FOTO); feitos += 3;
  certo('efeito que não existe', await recusa(bia.pede('perfil', { fx: 'sangue' })) === 'fx/invalid');
  certo('status', bia.v('st').on && bia.v('st').st === 'dnd'); await S.setPresence(false); await bia.ate('st', (s) => !s.on && s.st === '');
  await bia.pede('status', { on: true, st: 'idle' }); await ana.ate('st', (s) => s.on && s.st === 'idle' && Math.abs(s.at - Date.now()) < 3000); feitos += 2;
  await bia.ouve('n1', 'perfil', { uid: CAR }); igual('perfil que não existe', await bia.ate('n1', () => true), { fx: '', photo: '' }); await bia.ouve('n2', 'status', { uid: CAR }); igual('status que não existe', await bia.ate('n2', () => true), { at: 0, on: false, st: '' });

  // nick novo aparece para os outros
  marca('nick novo aparece para os outros');
  await bia.pede('nick', { nick: 'Bia Nova' }); await bia.pede('manda', { ...T, texto: 'nick novo' }); await ana.ate('c', (l) => l.at(-1).name === 'Bia Nova'); feitos++;
  certo('nick de outro', await recusa(bia.pede('nick', { nick: 'ANA' })) === 'nick/taken'); certo('nick livre', await bia.pede('nick_livre', { nick: 'bia' }) && !(await bia.pede('nick_livre', { nick: 'Ana' })));
  const cr = await bia.pede('credencial'); certo('credencial leva o nick novo', cr.name === 'Bia Nova' && cr.uid === BIA, cr);
  certo('Rust confere a credencial da Ana', (await bia.pede('confere', { token: await S.idToken() }))?.name === 'Ana'); certo('Ana confere a do Rust', (await S.verifyToken(await bia.pede('token')))?.uid === BIA);
  certo('é do grupo', await bia.pede('membro', { gid: GID, uid: ANA }) && !(await bia.pede('membro', { gid: GID, uid: 'zz' })));

  // grupo apagado com a Bia dentro
  marca('grupo apagado com a Bia dentro');
  await S.groups.deleteGroup(GID); await bia.ate('g', (l) => l.length === 0); await espera(300);
  for (const k of ['c', 'ch', 's']) certo(`grupo apagado: ${k} acaba uma vez`, bia.visto.get(k).erros === 1, { erros: bia.visto.get(k).erros, erro: bia.visto.get(k).erro });
  certo('nada sobrou do grupo', !(await srv.pede('docs')).some((p) => p.startsWith(`groups/${GID}`) || p.startsWith('invites/ABC')), (await srv.pede('docs')).filter((p) => p.startsWith('groups/')).slice(0, 5));
} catch (e) { falhas++; console.log('✗ parou:', e.message, '| recusas:', await srv.pede('recusas')); }
bia.fecha(); srv.kill();
console.log(`vivo: ${feitos} conferências, ${falhas} falhas`);
process.exit(falhas ? 1 : 0);
function uma(liga) { return new Promise((ok) => { let para, foi = false; para = liga((v) => { foi = true; ok(v); para?.(); }); if (foi) para(); }); }
