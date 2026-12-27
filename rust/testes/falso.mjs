// Firebase de mentira para os testes: contas (REST, como o emulador) e Firestore (gRPC), só na memória deste PC.
// Nada daqui fala com o Firebase de verdade. uso: node falso.mjs [porta das contas] [porta do banco]
import { createRequire } from 'node:module';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Time, regras, val } from './regras.mjs';
const require = createRequire(import.meta.url);
const grpc = require('@grpc/grpc-js');
const loader = require('@grpc/proto-loader');

// A definição das mensagens vem de dentro da biblioteca oficial.
const dist = path.join(path.dirname(require.resolve('@firebase/firestore/package.json')), 'dist');
const lib = fs.readdirSync(dist).find((f) => /^common-.*\.node\.cjs\.js$/.test(f));
const src = fs.readFileSync(path.join(dist, lib), 'utf8');
const nested = new Function(src.slice(src.indexOf('\nconst nested = {'), src.indexOf('\nvar protos = {')) + '\nreturn nested;')();
const def = loader.fromJSON({ nested }, { longs: String, enums: String, defaults: false, oneofs: false });
const { Firestore } = grpc.loadPackageDefinition(def).google.firestore.v1;

const PROJECT = 'screenplay-77fc4';
const ROOT = `projects/${PROJECT}/databases/(default)/documents/`;
const [authPort, dbPort] = [Number(process.argv[2] || 9099), Number(process.argv[3] || 8080)];

// ---------------- contas ----------------
const { privateKey, publicKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
const users = new Map();   // uid -> { uid, email, pass, name }
const b64 = (o) => Buffer.from(typeof o === 'string' ? o : JSON.stringify(o)).toString('base64url');
let ttl = 3600;
function idToken(u) {
  const now = Math.floor(Date.now() / 1000);
  const body = `${b64({ alg: 'RS256', kid: 'k1', typ: 'JWT' })}.${b64({ iss: `https://securetoken.google.com/${PROJECT}`, aud: PROJECT, auth_time: now, user_id: u.uid, sub: u.uid, iat: now, exp: now + ttl, email: u.email, name: u.name || undefined, firebase: { identities: {}, sign_in_provider: 'password' } })}`;
  return `${body}.${crypto.sign('RSA-SHA256', Buffer.from(body), privateKey).toString('base64url')}`;
}
const session = (u) => ({ idToken: idToken(u), refreshToken: `r.${u.uid}`, expiresIn: String(ttl), localId: u.uid, email: u.email, displayName: u.name || '' });
const uidOf = (token) => { try { return JSON.parse(Buffer.from(String(token).split('.')[1], 'base64url')).sub || ''; } catch { return ''; } };
const byMail = (m) => [...users.values()].find((u) => u.email === String(m).toLowerCase());
const newUid = () => 'z' + crypto.randomBytes(21).toString('base64').replace(/[+/]/g, 'x').slice(0, 27);   // com z: fica sempre depois dos nomes fixos dos testes
const oob = [];
function account(what, b) {
  if (what === 'signInWithPassword') { const u = byMail(b.email); if (!u || u.pass !== b.password) throw 'INVALID_LOGIN_CREDENTIALS'; return session(u); }
  if (what === 'signUp') {
    if (byMail(b.email)) throw 'EMAIL_EXISTS';
    if (String(b.password || '').length < 6) throw 'WEAK_PASSWORD : Password should be at least 6 characters';
    const u = { uid: b.uid || newUid(), email: String(b.email).toLowerCase(), pass: b.password, name: '' }; users.set(u.uid, u); return session(u);
  }
  if (what === 'sendOobCode') { oob.push(b.email); return { email: b.email }; }
  const u = users.get(uidOf(b.idToken));
  if (!u) throw 'INVALID_ID_TOKEN';
  if (what === 'update') { if ('displayName' in b) u.name = b.displayName; return session(u); }
  if (what === 'delete') { users.delete(u.uid); return {}; }
  if (what === 'lookup') return { users: [{ localId: u.uid, email: u.email, displayName: u.name, providerUserInfo: [], validSince: '0', lastLoginAt: '0', createdAt: '0' }] };
  throw 'OPERATION_NOT_ALLOWED';
}
const log = [];      // tudo que foi gravado, para comparar
const server = http.createServer(async (req, res) => {
  const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*', 'Access-Control-Allow-Methods': '*' };
  const send = (code, body) => { res.writeHead(code, { 'Content-Type': 'application/json', ...cors }); res.end(JSON.stringify(body)); };
  if (req.method === 'OPTIONS') return send(200, {});
  let raw = ''; for await (const c of req) raw += c;
  const url = new URL(req.url, 'http://x');
  if (contasFora && !url.pathname.startsWith('/teste/')) { req.socket.destroy(); return; }
  try {
    if (url.pathname === '/jwks') return send(200, { keys: [{ kid: 'k1', alg: 'RS256', ...publicKey.export({ format: 'jwk' }) }] });
    const m = /accounts:(\w+)$/.exec(url.pathname);
    if (m) return send(200, account(m[1], JSON.parse(raw || '{}')));
    if (url.pathname.endsWith('/v1/token')) {
      const u = users.get(String(new URLSearchParams(raw).get('refresh_token')).slice(2)); if (!u) throw 'USER_NOT_FOUND';
      const s = session(u); return send(200, { id_token: s.idToken, access_token: s.idToken, refresh_token: s.refreshToken, expires_in: s.expiresIn, user_id: u.uid, project_id: '1', token_type: 'Bearer' });
    }
    // Controles dos testes.
    if (url.pathname === '/teste/pedidos') return send(200, asked.splice(0));
    if (url.pathname === '/teste/gravado') { const l = log.splice(0); return send(200, l); }
    if (url.pathname === '/teste/corta') { for (const s of streams) s.call.emit('error', { code: 14, details: 'cortado pelo teste' }); streams.clear(); return send(200, {}); }
    if (url.pathname === '/teste/validade') { ttl = Number(url.searchParams.get('s')); return send(200, {}); }
    if (url.pathname === '/teste/escutas') return send(200, [...streams].map((s) => [...s.targets.values()].map((t) => t.label)));
    if (url.pathname === '/teste/docs') return send(200, [...docs.keys()].map((k) => k.slice(ROOT.length)));
    if (url.pathname === '/teste/recusas') return send(200, denied.splice(0));
    if (url.pathname === '/teste/oob') return send(200, oob);
    if (url.pathname === '/teste/meio') { meio = true; return send(200, {}); }
    if (url.pathname === '/teste/resumo') { resumo = url.searchParams.get('m'); return send(200, {}); }
    if (url.pathname === '/teste/cota') { cota = url.searchParams.has('fim'); return send(200, {}); }
    if (url.pathname === '/teste/chamadas') { const c = { ...chamadas }; for (const k in chamadas) delete chamadas[k]; return send(200, c); }
    if (url.pathname === '/teste/conversa') {   // o que a conversa tem de verdade agora: as 50 mais novas
      const q = (k) => url.searchParams.get(k), l = run({ parent: `${ROOT}groups/${q('gid')}/channels/${q('cid')}`, structuredQuery: { from: [{ collectionId: 'messages' }], orderBy: [{ field: { fieldPath: 'at' }, direction: 'DESCENDING' }, { field: { fieldPath: '__name__' }, direction: 'DESCENDING' }], limit: { value: 50 } } });
      return send(200, l.reverse().map((d) => [d.name.split('/').at(-1), d.fields.text.stringValue]));
    }
    if (url.pathname === '/teste/engole') { engole = Number(url.searchParams.get('n')); return send(200, {}); }
    if (url.pathname === '/teste/apaga_conta') { users.delete(url.searchParams.get('uid')); return send(200, {}); }
    if (url.pathname === '/teste/cai') {   // some da rede por um tempo (com contas=1, as contas também)
      contasFora = url.searchParams.has('contas'); g.forceShutdown(); streams.clear();
      setTimeout(() => { contasFora = false; sobe(); }, Number(url.searchParams.get('ms'))); return send(200, {});
    }
    if (url.pathname === '/teste/inteiros') { const em = url.searchParams.get('em') || ''; return send(200, [...docs.values()].filter((d) => d.name.startsWith(ROOT + em)).map((d) => ({ caminho: d.name.slice(ROOT.length), fields: d.fields }))); }
    if (url.pathname === '/teste/filtro') { trick = url.searchParams.get('q') || ''; return send(200, {}); }
    if (url.pathname === '/teste/membro') {   // põe (ou, com sai=1, tira) alguém de um grupo, como se a própria pessoa tivesse feito
      const q = (k) => url.searchParams.get(k), name = `${ROOT}groups/${q('gid')}`, f = clone(docs.get(name).fields), l = f.memberUids.arrayValue.values.filter((v) => v.stringValue !== q('uid')), m = f.members.mapValue.fields;
      delete m[q('uid')]; if (!q('sai')) { l.push({ stringValue: q('uid') }); m[q('uid')] = enc({ name: q('nome'), via: f.invite.stringValue }); }
      f.memberUids = { arrayValue: { values: l } }; commit([{ update: { name, fields: f } }], '', true); return send(200, {});
    }
    if (url.pathname === '/teste/semente') { const b = JSON.parse(raw, (k, v) => (v && typeof v.$ms === 'number' ? new Date(v.$ms) : v)); for (const u of b.users || []) users.set(u.uid, { ...u, email: u.email.toLowerCase() }); commit((b.docs || []).map(([p, f]) => (f === null ? { delete: ROOT + p } : { update: { name: ROOT + p, fields: enc(f).mapValue.fields } })), '', true); return send(200, {}); }
    send(404, { error: { message: 'NOT_FOUND' } });
  } catch (e) { if (typeof e !== 'string') console.error(e); send(400, { error: { code: 400, message: String(e && e.message || e) } }); }
});

// ---------------- banco ----------------
const docs = new Map();   // nome -> { name, fields, createTime, updateTime, v }
let version = 1;
const stamp = () => { const us = BigInt(Date.now()) * 1000n + BigInt(version % 1000); return { seconds: String(us / 1000000n), nanos: Number(us % 1000000n) * 1000 }; };
function enc(v) {   // JS -> valor do Firestore
  if (v === null) return { nullValue: 'NULL_VALUE' };
  if (typeof v === 'boolean') return { booleanValue: v };
  if (typeof v === 'number') return Number.isInteger(v) ? { integerValue: String(v) } : { doubleValue: v };
  if (typeof v === 'string' && /^\d{4}-\d\d-\d\dT[\d:.]+Z$/.test(v)) v = new Date(v);   // data das sementes, que viajou como texto
  if (typeof v === 'string') return { stringValue: v };
  if (v instanceof Date) return { timestampValue: { seconds: String(Math.floor(v / 1000)), nanos: (v % 1000) * 1e6 } };
  if (Array.isArray(v)) return { arrayValue: { values: v.map(enc) } };
  return { mapValue: { fields: Object.fromEntries(Object.entries(v).map(([k, x]) => [k, enc(x)])) } };
}
const same = (a, b) => JSON.stringify(plain(a)) === JSON.stringify(plain(b));
function plain(v) {   // valor do Firestore -> algo legível (e comparável)
  if (!v) return null;
  if (v.mapValue) return Object.fromEntries(Object.entries(v.mapValue.fields || {}).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, x]) => [k, plain(x)]));
  if (v.arrayValue) return (v.arrayValue.values || []).map(plain);
  if (v.integerValue !== undefined) return Number(v.integerValue);
  if (v.doubleValue !== undefined) return `num:${v.doubleValue}`;
  if (v.timestampValue) return `hora:${v.timestampValue.seconds}.${String(v.timestampValue.nanos || 0).padStart(9, '0')}`;
  for (const k of ['stringValue', 'booleanValue', 'referenceValue', 'bytesValue']) if (v[k] !== undefined) return v[k];
  return null;
}
const parts = (p) => [...p.matchAll(/`((?:[^`\\]|\\.)*)`|([^.`]+)/g)].map((m) => (m[1] !== undefined ? m[1].replace(/\\(.)/g, '$1') : m[2]));
function at(fields, ps) { let v = { mapValue: { fields } }; for (const p of ps) { v = v && v.mapValue && v.mapValue.fields ? v.mapValue.fields[p] : undefined; } return v; }
function put(fields, ps, v) {
  let f = fields;
  for (const p of ps.slice(0, -1)) { if (!f[p] || !f[p].mapValue) f[p] = { mapValue: { fields: {} } }; f[p].mapValue.fields ||= {}; f = f[p].mapValue.fields; }
  if (v === undefined) delete f[ps.at(-1)]; else f[ps.at(-1)] = v;
}
const err = (code, details) => Object.assign(new Error(details), { code, details });
const clone = (x) => structuredClone(x || {});
let rules = path.dirname(fileURLToPath(import.meta.url));
while (!fs.existsSync(path.join(rules, 'firestore.rules'))) rules = path.dirname(rules);
const pode = regras(path.join(rules, 'firestore.rules'));
const data = (d) => (d ? val({ mapValue: { fields: d.fields } }) : undefined);
const cached = (from) => { const m = new Map(); return (p) => { if (!m.has(p)) m.set(p, data(from(ROOT + p))); return m.get(p); }; };
function canRead(op, name, uid, d) {   // d = documento (ou o que a pergunta garante sobre ele)
  const before = cached((n) => docs.get(n));
  return pode(op, name.slice(ROOT.length), { uid, old: d, before, after: before, usados: new Set() });
}
const denied = [];   // recusas das regras, para os testes verem o motivo
// uid = undefined: sem conta. admin: sementes dos testes, sem regra nenhuma.
function commit(writes, uid, admin) {
  const when = stamp(); version++;
  for (const w of writes) {   // confere tudo antes de mexer
    const name = w.update ? w.update.name : w.delete || w.verify, old = docs.get(name), pre = w.currentDocument;
    if (pre && pre.exists === true && !old) throw err(5, `No document to update: ${name}`);
    if (pre && pre.exists === false && old) throw err(6, `Document already exists: ${name}`);
    if (pre && pre.updateTime && (!old || JSON.stringify([old.updateTime.seconds, old.updateTime.nanos || 0]) !== JSON.stringify([pre.updateTime.seconds, pre.updateTime.nanos || 0]))) throw err(9, 'the stored version does not match the required base version');
  }
  const next = new Map(), get = (n) => (next.has(n) ? next.get(n) : docs.get(n));   // como fica, antes de valer
  const steps = [];
  for (const w of writes) {
    if (w.verify) continue;
    const name = w.delete || w.update.name, old = get(name);
    if (w.delete) { next.set(name, undefined); steps.push(['delete', name, old, undefined]); continue; }
    const fields = w.update.fields || {};
    let f = clone(fields);
    if (w.updateMask) { f = clone(old && old.fields); for (const p of w.updateMask.fieldPaths || []) { const v = at(fields, parts(p)); put(f, parts(p), v && clone(v)); } }
    for (const t of w.updateTransforms || []) {
      const ps = parts(t.fieldPath);
      if (t.setToServerValue) put(f, ps, { timestampValue: when });
      const now = () => ((at(f, ps) || {}).arrayValue || {}).values || [];
      if (t.appendMissingElements) { const l = [...now()]; for (const v of t.appendMissingElements.values || []) if (!l.some((x) => same(x, v))) l.push(v); put(f, ps, { arrayValue: { values: l } }); }
      if (t.removeAllFromArray) put(f, ps, { arrayValue: { values: now().filter((x) => !(t.removeAllFromArray.values || []).some((v) => same(x, v))) } });
    }
    const d = { name, fields: f, createTime: old ? old.createTime : when, updateTime: when, v: version };
    next.set(name, d);
    steps.push([old ? 'update' : 'create', name, old, d]);
  }
  if (!admin) {
    const usados = new Set(), before = cached((n) => docs.get(n)), after = cached(get), time = new Time(`${when.seconds}.${String(when.nanos).padStart(9, '0')}`);
    for (const [op, name, old, now] of steps) {
      if (JSON.stringify(now || 0).length > 1048000) throw err(3, `documento grande demais: ${name}`);
      if (!pode(op, name.slice(ROOT.length), { uid, time, old: data(old), now: data(now), before, after, usados })) { denied.push(`${uid || 'sem conta'} ${op} ${name.slice(ROOT.length)}`); throw err(7, 'Missing or insufficient permissions.'); }
    }
    if (usados.size > (writes.length > 1 ? 20 : 10)) { denied.push(`consultas demais nas regras: ${usados.size}`); throw err(7, 'consultas demais nas regras'); }
  }
  for (const [n, d] of next) { if (d) { docs.set(n, d); gone.delete(n); } else { docs.delete(n); gone.set(n, version); } }
  for (const s of streams) s.refresh();
  return when;
}
const gone = new Map();
// O que cada transformação deu (hora do servidor; listas voltam vazias, como no de verdade).
const results = (w, t) => w.map((x) => ({ updateTime: t, transformResults: (x.updateTransforms || []).map((f) => (f.setToServerValue ? { timestampValue: t } : { nullValue: 'NULL_VALUE' })) }));
const asked = [];   // perguntas recebidas, para comparar
const plainQuery = ({ parent, structuredQuery: q }) => ({ parent: parent.slice(ROOT.length), ...JSON.parse(JSON.stringify(q)) });
// Lista: as regras valem para cada documento que a pergunta pode trazer (o filtro garante a parte dele).
function canList(t, uid) {
  const ff = (t.structuredQuery.where || {}).fieldFilter, base = `${t.parent}/${t.structuredQuery.from[0].collectionId}/`;
  const sure = val({ mapValue: { fields: ff ? { [ff.field.fieldPath]: { arrayValue: { values: [ff.value] } } } : {} } });
  return canRead('list', `${base}x`, uid, sure);
}
function run({ parent, structuredQuery: q }) {
  const base = `${parent}/${q.from[0].collectionId}/`;
  let l = [...docs.values()].filter((d) => d.name.startsWith(base) && !d.name.slice(base.length).includes('/'));
  const ff = q.where && (q.where.fieldFilter || (q.where.compositeFilter && q.where.compositeFilter.filters[0].fieldFilter));
  if (ff) {
    if (ff.op !== 'ARRAY_CONTAINS') throw err(12, `filtro ${ff.op}`);
    l = l.filter((d) => (((at(d.fields, parts(ff.field.fieldPath)) || {}).arrayValue || {}).values || []).some((x) => same(x, ff.value)));
  }
  const orders = q.orderBy || [{ field: { fieldPath: '__name__' }, direction: 'ASCENDING' }];
  for (const o of orders) if (o.field.fieldPath !== '__name__') l = l.filter((d) => at(d.fields, parts(o.field.fieldPath)));
  const key = (d, o) => (o.field.fieldPath === '__name__' ? d.name : plain(at(d.fields, parts(o.field.fieldPath))));
  const cmp = (a, b) => { for (let i = 0; i < orders.length; i++) { if (a[i] !== b[i]) return (a[i] < b[i] ? -1 : 1) * (orders[i].direction === 'DESCENDING' ? -1 : 1); } return 0; };
  const keys = new Map(l.map((d) => [d, orders.map((o) => key(d, o))]));
  l.sort((a, b) => cmp(keys.get(a), keys.get(b)));
  if (q.startAt) { const c = (q.startAt.values || []).map(plain); l = l.filter((d) => { const r = cmp(keys.get(d).slice(0, c.length), c); return q.startAt.before ? r >= 0 : r > 0; }); }
  return q.limit && q.limit.value ? l.slice(0, q.limit.value) : l;
}
const show = (d) => ({ name: d.name, fields: d.fields, createTime: d.createTime, updateTime: d.updateTime });
const uidFrom = (call) => {
  const a = String(call.metadata.get('authorization')[0] || '').replace(/^Bearer /, '');
  if (!a) return '';
  const falta = Number(JSON.parse(Buffer.from(a.split('.')[1], 'base64url')).exp) * 1000 - Date.now();
  if (falta <= 0) throw err(16, 'credencial vencida');
  call.falta = falta;
  return uidOf(a);
};
const guard = (call, fn) => { try { fn(); } catch (e) { if (!e.code) console.error(e); call.emit('error', { code: e.code || 13, details: e.details || String(e) }); } };

let trick = '';        // escuta que deve mandar uma contagem errada (testa a conferência do app)
let resumo = 'filtro';  // ao retomar: 'filtro' = só o que entrou e a contagem (o app descobre o que saiu); 'exato' = avisa também o que saiu; 'preciso' = avisa o que saiu e não manda contagem
let meio = false;       // a próxima novidade chega e a ligação cai antes do marcador
const streams = new Set();
const saved = new Map();   // token -> o que cada escuta já tinha mandado naquele instante
const KEEP = 5000;
function listen(call) {
  conta('Listen');
  if (cota) { call.emit('error', { code: 8, details: 'Quota exceeded.' }); return; }
  let uid; try { uid = uidFrom(call); } catch (e) { call.emit('error', { code: e.code, details: e.details }); return; }
  const targets = new Map();
  if (uid) { const t = setTimeout(() => { streams.delete(s); call.emit('error', { code: 16, details: 'a credencial venceu' }); }, call.falta); call.on('end', () => clearTimeout(t)); call.on('cancelled', () => clearTimeout(t)); }   // como o de verdade
  const token = () => {
    const k = `t${version}.${saved.size}.${Math.random().toString(36).slice(2, 8)}`;
    saved.set(k, new Map([...targets.values()].map((t) => [t.key, new Map(t.known)])));
    if (saved.size > KEEP) saved.delete(saved.keys().next().value);
    return Buffer.from(k);
  };
  const refuse = (id) => { targets.delete(id); call.write({ targetChange: { targetChangeType: 'REMOVE', targetIds: [id], cause: { code: 7, message: 'Missing or insufficient permissions.' } } }); };
  const s = { call, targets, uid, refresh() { let any = false; for (const [id, t] of [...targets]) { if (!allowed(t)) { refuse(id); any = true; } else any = update(id, t) || any; } if (any && meio) { meio = false; streams.delete(s); call.emit('error', { code: 14, details: 'caiu no meio' }); return; } if (any) call.write({ targetChange: { readTime: stamp(), resumeToken: token() } }); } };
  const allowed = (t) => (t.query ? canList(t.query, uid) : canRead('get', t.documents.documents[0], uid, data(docs.get(t.documents.documents[0]))));
  const wanted = (t) => (t.query ? run(t.query) : t.documents.documents.map((n) => docs.get(n)).filter(Boolean));
  function update(id, t, quiet) {   // manda a diferença para o que a pessoa já tem
    const now = new Map(wanted(t).map((d) => [d.name, d])); let any = false;
    for (const [n, d] of now) if (t.known.get(n) !== d.v) { any = true; call.write({ documentChange: { document: show(d), targetIds: [id] } }); }
    for (const n of t.known.keys()) if (!now.has(n)) { any = true; if (!quiet) call.write(docs.has(n) ? { documentRemove: { document: n, removedTargetIds: [id], readTime: stamp() } } : { documentDelete: { document: n, removedTargetIds: [id], readTime: stamp() } }); }
    t.known = new Map([...now].map(([n, d]) => [n, d.v]));
    return any;
  }
  streams.add(s);
  call.on('data', (r) => guard(call, () => {
    if (r.removeTarget) { targets.delete(r.removeTarget); call.write({ targetChange: { targetChangeType: 'REMOVE', targetIds: [r.removeTarget] } }); return; }
    const t = r.addTarget, id = t.targetId, label = t.query ? `${t.query.parent.slice(ROOT.length)}/${t.query.structuredQuery.from[0].collectionId}` : t.documents.documents[0].slice(ROOT.length);
    asked.push(t.query ? { q: plainQuery(t.query) } : { d: t.documents.documents.map((n) => n.slice(ROOT.length)) });
    if (!allowed(t)) { refuse(id); return; }
    const key = JSON.stringify([t.query, t.documents]), had = t.resumeToken && t.resumeToken.length ? (saved.get(Buffer.from(t.resumeToken).toString()) || new Map()).get(key) : undefined;
    const me = { ...t, key, label, known: new Map(had) };
    targets.set(id, me);
    call.write({ targetChange: { targetChangeType: 'ADD', targetIds: [id] } });
    update(id, me, resumo === 'filtro');
    let n = me.known.size;
    if (trick && label.includes(trick)) { trick = ''; n += 3; call.write({ filter: { targetId: id, count: n } }); } else if (had && resumo !== 'preciso') call.write({ filter: { targetId: id, count: n } });
    if (!n && t.documents) call.write({ documentDelete: { document: t.documents.documents[0], removedTargetIds: [id], readTime: stamp() } });
    call.write({ targetChange: { targetChangeType: 'CURRENT', targetIds: [id], resumeToken: token(), readTime: stamp() } });
    call.write({ targetChange: { readTime: stamp(), resumeToken: token() } });
  }));
  const end = () => { streams.delete(s); try { call.end(); } catch { /* já fechou */ } };
  call.on('end', end); call.on('cancelled', () => streams.delete(s)); call.on('error', () => streams.delete(s));
}
const chamadas = {};
const conta = (k) => { chamadas[k] = (chamadas[k] || 0) + 1; };
let cota = false;   // o limite do dia acabou
let engole = 0, contasFora = false, g = null;
const servico = {
  Listen: listen,
  Commit(call, cb) {
    conta('Commit');
    try {
      const uid = uidFrom(call);
      const w = call.request.writes || [];
      log.push({ uid, writes: clone(w) });
      const t = commit(w, uid);
      if (engole > 0) { engole--; call.call.stream.close(2); return; }   // gravou, mas a resposta se perdeu no caminho
      cb(null, { writeResults: results(w, t), commitTime: t });
    } catch (e) { if (!e.code) console.error(e); cb({ code: e.code || 13, details: e.details || String(e) }); }
  },
  // A biblioteca oficial grava por aqui: apresentação, e depois um lote por mensagem.
  Write(call) {
    let uid, first = true;
    call.on('data', (r) => guard(call, () => {
      uid = uidFrom(call);
      if (first) { first = false; call.write({ streamId: 's1', streamToken: Buffer.from('t0') }); return; }
      const w = r.writes || [];
      if (w.length) log.push({ uid, writes: clone(w) });
      const t = commit(w, uid);
      call.write({ streamToken: Buffer.from(`t${version}`), writeResults: results(w, t), commitTime: t });
    }));
    call.on('end', () => call.end());
  },
  BatchGetDocuments(call) {
    guard(call, () => {
      const uid = uidFrom(call);
      asked.push({ d: call.request.documents.map((n) => n.slice(ROOT.length)) });
      for (const n of call.request.documents || []) {
        const d = docs.get(n);
        if (!canRead('get', n, uid, data(d))) throw err(7, 'Missing or insufficient permissions.');
        call.write(d ? { found: show(d), readTime: stamp() } : { missing: n, readTime: stamp() });
      }
      call.end();
    });
  },
  RunQuery(call) { guard(call, () => { if (!canList(call.request, uidFrom(call))) throw err(7, 'Missing or insufficient permissions.'); asked.push({ q: plainQuery(call.request) }); const l = run(call.request); for (const d of l) call.write({ document: show(d), readTime: stamp() }); if (!l.length) call.write({ readTime: stamp() }); call.end(); }); },
};
const sobe = () => new Promise((ok) => {
  g = new grpc.Server({ 'grpc.max_receive_message_length': 20e6, ...(process.env.SP_IDADE ? { 'grpc.max_connection_age_ms': Number(process.env.SP_IDADE), 'grpc.max_connection_age_grace_ms': 1500 } : {}) });
  g.addService(Firestore.service, servico);
  g.bindAsync(`127.0.0.1:${dbPort}`, grpc.ServerCredentials.createInsecure(), (e) => { if (e) { console.error(e.message); process.exit(1); } g.start(); ok(); });
});
server.listen(authPort, '127.0.0.1');
await sobe();
console.log(`pronto ${authPort} ${dbPort}`);
