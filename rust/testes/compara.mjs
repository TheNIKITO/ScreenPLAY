// Mesmas operações pela biblioteca oficial e pelo Rust: o que cada um grava no banco tem de ser igual.
import { execFileSync } from 'node:child_process';
import { abre, uma } from './oficial.mjs';
import * as dados from './dados.mjs';
import { Bia, espera, exe, servidor } from './roda.mjs';
const [A, D] = [9191, 8191];
const [srv, srv2] = await Promise.all([servidor(A, D), servidor(A + 1, D + 1)]);   // um banco novinho para cada um
let pede = srv.pede;
const FOTO = 'data:image/png;base64,iVBORw0KGgo=';
const BIA = 'BiaBiaBiaBiaBiaBiaBiaBiaBia1', CAR = 'CarCarCarCarCarCarCarCarCar1';
const semente = (eu) => pede('semente', {
  users: [{ uid: BIA, email: 'bia@x.com', pass: 'senha123', name: 'Bia' }],
  docs: [
    [`users/${BIA}`, { name: 'Bia', nameLower: 'bia' }], ['usernames/bia', { uid: BIA, name: 'Bia' }],
    ['groups/grupocarlagrupocarla', { name: 'Da Carla', ownerUid: CAR, invite: 'ABCDEFGH', memberUids: [CAR], members: { [CAR]: { name: 'Carla', via: '' } } }],
    ['invites/ABCDEFGH', { gid: 'grupocarlagrupocarla' }],
    ...(eu ? [[`pings/${eu}/items/aviso1aviso1aviso111`, { from: BIA, name: 'Bia', gid: 'x', cid: 'y', ch: 'geral', text: 'oi', at: new Date() }]] : []),
  ],
});
const arquivo = Buffer.alloc(600000, 0).map((_, i) => (i * 7 + (i >> 8)) & 255);

async function oficial() {
  const S = await abre(A, D);
  await S.signUp('Ana Teste', 'ana@x.com', 'senha123');
  const eu = S.profile().uid;
  await semente(eu);
  await S.setNick('Ana  Nova');
  const gid = await S.groups.createGroup('  Grupo   da Ana ');
  const c1 = await S.groups.createChannel(gid, 'jogos', 'text');
  const c2 = await S.groups.createChannel(gid, 'Sala 2', 'stream');
  await S.groups.renameChannel(gid, c1, 'jogos e memes');
  const t = { gid, cid: c1 };
  await S.chat.send(t, '  oi, tudo bem? 😀\r\nsegunda linha ');
  const m = (await uma((cb) => S.chat.watch(t, (l) => { if (l.length && !l.at(-1).pending) cb(l); }))).at(-1);
  await S.chat.react(t, m.id, '🔥', true);
  await S.chat.react(t, m.id, '🔥', false);
  const up = await S.chat.upload(t, [arquivo.subarray(0, 540000).toString('base64'), arquivo.subarray(540000).toString('base64')]);
  await S.chat.send(t, '', { kind: 'file', name: 'teste.bin', size: 600000, mime: 'application/octet-stream', ...up });
  await S.chat.send(t, 'foto', { kind: 'image', name: 'foto.png', size: 8, mime: 'image/png', w: 10, h: 20, thumb: FOTO, fid: up.fid, chunks: 2 });
  const grande = { kind: 'direct', name: 'filme.mkv', size: 987654321, peer: 'ABCDEFGHJKLMNPQR', sha: 'a'.repeat(43), chunks: 1, ...(await S.chat.announce(t)) };
  await S.chat.send(t, 'olha', grande); await S.chat.send(t, '', { ...grande, size: 1024 ** 3 }); await S.chat.send(t, 'y'.repeat(1950), { ...grande, size: 9e6 });
  await S.chat.remove(t, { id: m.id, att: { fid: up.fid, chunks: 2 } });
  await S.groups.updateGroup(gid, { name: 'Outro nome' });
  await S.groups.updateGroup(gid, { photo: FOTO });
  await S.groups.newInvite(gid);
  await S.groups.setRoom(gid, c2, [{ uid: eu, name: 'Ana', live: true }]);
  await S.setPresence(true, ''); await S.setPresence(true, 'idle'); await S.setPresence(false);
  await S.saveProfile({ fx: 'fire' }); await S.saveProfile({ photo: FOTO });
  await pede(`membro?gid=${gid}&uid=${BIA}&nome=Bia`);
  await S.pings.send(gid, c1, 'jogos', 'ei  @Bia\nvem', [BIA, BIA, eu]);
  const did = await S.dms.ensure(BIA, gid);
  await S.chat.send({ did }, 'oi, no privado');
  await S.chat.send({ did }, '', { ...grande, size: 9e6, ...(await S.chat.announce({ did })) });
  await S.dms.markRead(did);
  await S.groups.syncMemberName(gid);
  await S.groups.joinGroup('abcd-efgh');
  await S.groups.leaveGroup('grupocarlagrupocarla');
  await S.pings.clear(['aviso1aviso1aviso111']);
  await S.groups.deleteChannel(gid, c1);
  await S.groups.deleteGroup(gid);
  const l = await pede('gravado');
  await S.signOut();
  return l;
}
async function rust() {
  pede = srv2.pede;
  await semente('');
  process.stdout.write(execFileSync(exe, ['grava'], { env: srv2.env, encoding: 'utf8' }));
  return pede('gravado');
}

// Troca nomes sorteados por apelidos na ordem em que aparecem.
function limpa(l) {
  const vistos = new Map(); const conta = {};
  const apelido = (tipo) => (s) => { if ([BIA, CAR].includes(s)) return s; if (!vistos.has(s)) vistos.set(s, `${tipo}${conta[tipo] = (conta[tipo] || 0) + 1}`); return vistos.get(s); };
  const texto = (s) => (s.length > 3000 ? `texto de ${s.length}: ${s.slice(0, 20)}…${s.slice(-20)}` : s.replace(/(?<![A-Za-z0-9])[A-Za-z0-9]{28}(?![A-Za-z0-9])/g, apelido('conta')).replace(/(?<![A-Za-z0-9])(?!grupocarla|aviso1)[A-Za-z0-9]{20}(?![A-Za-z0-9])/g, apelido('doc')).replace(/(?<![A-Za-z0-9])(?!ABCDEFGH)[A-HJ-NP-Z2-9]{8}(?![A-Za-z0-9])/g, apelido('convite')));
  const anda = (v) => {
    if (typeof v === 'string') return /^1[789]\d{11}$/.test(v) ? 'agora' : texto(v);
    if (Array.isArray(v)) return v.map(anda);
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [texto(k), k === 'updateTime' ? 'hora' : anda(x)]).sort(([a], [b]) => (a < b ? -1 : 1)));
    return v;
  };
  // Máscara e transformações são conjuntos: a ordem não importa.
  const arruma = (w) => { if (w.updateMask) w.updateMask.fieldPaths = [...(w.updateMask.fieldPaths || [])].sort(); if (w.updateTransforms) { w.updateTransforms.sort((a, b) => (a.fieldPath < b.fieldPath ? -1 : 1)); if (!w.updateTransforms.length) delete w.updateTransforms; } if (w.update && w.update.fields && !Object.keys(w.update.fields).length) delete w.update.fields; return w; };
  // Só apagando: a ordem vem dos códigos sorteados dos canais, então não conta.
  return l.map((c) => { const x = (c.writes || []).map((w) => JSON.stringify(anda(arruma(w)))); return c.writes.every((w) => w.delete) ? x.sort() : x; });
}
// ---------------- as perguntas ao banco ----------------
const T = { gid: dados.GID, cid: dados.TXT };
async function perguntasOficiais() {
  const S = await abre(A, D);
  await srv.pede('semente', dados.semente());
  await S.signIn('bia@x.com', 'senha123');
  while (!S.profile()) await espera(20);
  await srv.pede('pedidos');
  await uma((cb, no) => S.groups.watchGroups(cb, no)); await uma((cb, no) => S.groups.watchChannels(T.gid, cb, no)); await uma((cb, no) => S.groups.watchRooms(T.gid, cb, no));
  const l = await uma((cb, no) => S.chat.watch(T, cb, no)); await S.chat.older(T, l[0]);
  await uma((cb, no) => S.dms.watch(cb, no)); await uma((cb, no) => S.chat.watch({ did: dados.DID }, cb, no)); await uma((cb, no) => S.pings.watch(cb, no));
  await uma((cb) => S.watchProfile(dados.ANA, cb)); await uma((cb) => S.watchPresence(dados.ANA, cb));
  await S.groups.isMember(T.gid, dados.ANA);
  const p = await srv.pede('pedidos'); await S.signOut(); return p;
}
async function perguntasRust() {
  await srv2.pede('semente', dados.semente());
  const b = new Bia(srv2.env, exe + '.conta');
  await b.pede('entra', { email: 'bia@x.com', senha: 'senha123' });
  await srv2.pede('pedidos');
  let n = 0;
  const uma = async (de, x = {}) => { const k = `k${++n}`; await b.ouve(k, de, x); await b.ate(k, () => true); if (de !== 'conversa') await b.pede('para', { k }); return k; };
  await uma('grupos'); await uma('canais', T); await uma('salas', T);
  await b.pede('velhas', { k: await uma('conversa', T), ...T });
  await uma('privadas'); await uma('conversa', { did: dados.DID }); await uma('avisos');
  await uma('perfil', { uid: dados.ANA }); await uma('status', { uid: dados.ANA });
  await b.pede('membro', { gid: T.gid, uid: dados.ANA });
  const p = await srv2.pede('pedidos'); await b.pede('sai'); b.fecha(); return p;
}
// Um conjunto: a oficial às vezes repete (confere o próprio cache), e a ordem entre conversas diferentes não importa.
const junta = (l) => [...new Set(l.map((x) => JSON.stringify(x.d ? { doc: x.d } : { ...x.q, limit: x.q.limit && x.q.limit.value }).replace(/"seconds":"\d+"/g, '"seconds":"…"').replace(/"nanos":\d+/g, '"nanos":…').replace(',"before":false', '')))].sort();

let falhas = 0;
try {
  const a = limpa(await oficial()), b = limpa(await rust());
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const x = (a[i] || []).join('\n  '), y = (b[i] || []).join('\n  ');
    if (x !== y) { falhas++; if (falhas < 6) console.log(`\n✗ gravação ${i + 1}\n oficial:\n  ${x.slice(0, 1500)}\n rust:\n  ${y.slice(0, 1500)}`); }
  }
  for (const [quem, s] of [['oficial', srv], ['rust', srv2]]) { const r = await s.pede('recusas'); if (r.length) { console.log(`recusas das regras (${quem}):`, r); falhas++; } }
  console.log(`gravações: ${a.length} oficiais, ${b.length} em Rust, ${falhas} diferentes`);
  const [p, q] = (await Promise.all([perguntasOficiais(), perguntasRust()])).map(junta);
  for (const x of p) if (!q.includes(x)) { falhas++; console.log('só a oficial pergunta:', x); }
  for (const x of q) if (!p.includes(x)) { falhas++; console.log('só o Rust pergunta:', x); }
  console.log(`perguntas: ${p.length} oficiais, ${q.length} em Rust`);
} catch (e) { console.error(e, await srv.pede('recusas'), await srv2.pede('recusas')); falhas++; }
srv.kill(); srv2.kill();
process.exit(falhas ? 1 : 0);
