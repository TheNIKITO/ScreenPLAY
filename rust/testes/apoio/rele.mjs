// Servidor de ajuda (TURN) de mentira, só para testes nesta máquina, e o "serviço" que entrega a senha dele, como o da Cloudflare.
// uso: node rele.mjs <porta http>     → GET / devolve { iceServers, ttl }; GET /conta devolve quanto passou por ele
import dgram from 'node:dgram';
import crypto from 'node:crypto';
import http from 'node:http';
import os from 'node:os';
const IP = Object.values(os.networkInterfaces()).flat().find((i) => i.family === 'IPv4' && !i.internal).address;
const COOKIE = 0x2112a442, REALM = 'teste', USER = 'amigo', PASS = 'segredo', KEY = crypto.createHash('md5').update(`${USER}:${REALM}:${PASS}`).digest();
const nonce = crypto.randomBytes(8).toString('hex'), clientes = new Map(), conta = { pedidos: 0, alocacoes: 0, ida: 0, volta: 0, recusados: 0 };
const attr = (t, v) => { const b = Buffer.alloc(4 + Math.ceil(v.length / 4) * 4); b.writeUInt16BE(t, 0); b.writeUInt16BE(v.length, 2); v.copy(b, 4); return b; };
const endereco = (a, p) => { const b = Buffer.alloc(8); b[1] = 1; b.writeUInt16BE(p ^ (COOKIE >>> 16), 2); b.writeUInt32BE((Buffer.from(a.split('.').map(Number)).readUInt32BE(0) ^ COOKIE) >>> 0, 4); return b; };
const le = (v) => ({ porta: v.readUInt16BE(2) ^ (COOKIE >>> 16), ip: [...(() => { const b = Buffer.alloc(4); b.writeUInt32BE((v.readUInt32BE(4) ^ COOKIE) >>> 0, 0); return b; })()].join('.') });
function monta(tipo, id, attrs, assina) {
  let corpo = Buffer.concat(attrs); const cab = Buffer.alloc(20); cab.writeUInt16BE(tipo, 0); cab.writeUInt32BE(COOKIE, 4); id.copy(cab, 8);
  if (assina) { cab.writeUInt16BE(corpo.length + 24, 2); corpo = Buffer.concat([corpo, attr(8, crypto.createHmac('sha1', KEY).update(Buffer.concat([cab, corpo])).digest())]); }
  cab.writeUInt16BE(corpo.length, 2); return Buffer.concat([cab, corpo]);
}
function abre(m) { const a = new Map(); let mi = -1; for (let i = 20; i + 4 <= m.length;) { const t = m.readUInt16BE(i), n = m.readUInt16BE(i + 2); if (t === 8) mi = i; a.set(t, m.subarray(i + 4, i + 4 + n)); i += 4 + Math.ceil(n / 4) * 4; } return { a, mi }; }
function confere(m, { a, mi }) { if (mi < 0) return false; const c = Buffer.from(m.subarray(0, mi)); c.writeUInt16BE(mi + 24 - 20, 2); return crypto.createHmac('sha1', KEY).update(c).digest().equals(a.get(8)); }
const srv = dgram.createSocket('udp4');
srv.on('message', (m, r) => {
  const quem = `${r.address}:${r.port}`; let c = clientes.get(quem);
  if (m[0] & 0x40) {   // dados por um canal
    if (!c) return; const p = c.canais.get(m.readUInt16BE(0)); if (!p) return; const n = m.readUInt16BE(2);
    conta.ida += n; c.s.send(m.subarray(4, 4 + n), p.porta, p.ip); return;
  }
  if (m.length < 20 || m.readUInt32BE(4) !== COOKIE) return;
  const tipo = m.readUInt16BE(0), id = m.subarray(8, 20), x = abre(m), manda = (t, at, ass = true) => srv.send(monta(t, id, at, ass), r.port, r.address);
  if (tipo === 1) return manda(0x101, [attr(0x20, endereco(r.address, r.port))], false);
  if (tipo === 0x16) { if (!c) return; const p = le(x.a.get(0x12)), d = x.a.get(0x13); if (!c.pode.has(p.ip)) { conta.recusados++; return; } conta.ida += d.length; c.s.send(d, p.porta, p.ip); return; }   // recado solto
  conta.pedidos++;
  if (!confere(m, x)) return manda(tipo | 0x110, [attr(9, Buffer.concat([Buffer.from([0, 0, 4, 1]), Buffer.from('Unauthorized')])), attr(0x14, Buffer.from(REALM)), attr(0x15, Buffer.from(nonce))], false);
  const vida = attr(0x0d, Buffer.from([0, 0, 2, 0x58]));
  if (tipo === 3) {
    const pronto = () => manda(0x103, [attr(0x16, endereco(IP, c.s.address().port)), attr(0x20, endereco(r.address, r.port)), vida]);
    if (c) return pronto();
    c = { s: dgram.createSocket('udp4'), canais: new Map(), volta: new Map(), pode: new Set() }; clientes.set(quem, c); conta.alocacoes++;
    c.s.on('message', (d, de) => {
      if (!c.pode.has(de.address)) { conta.recusados++; return; } conta.volta += d.length;
      const canal = c.volta.get(`${de.address}:${de.port}`);
      if (canal) { const b = Buffer.alloc(4 + d.length); b.writeUInt16BE(canal, 0); b.writeUInt16BE(d.length, 2); d.copy(b, 4); srv.send(b, r.port, r.address); }
      else srv.send(monta(0x17, crypto.randomBytes(12), [attr(0x12, endereco(de.address, de.port)), attr(0x13, d)], false), r.port, r.address);
    });
    c.s.bind(0, IP, pronto); return;
  }
  if (!c) return manda(tipo | 0x110, [attr(9, Buffer.from([0, 0, 4, 37]))]);
  if (tipo === 4) { manda(0x104, [vida]); if (x.a.get(0x0d)?.readUInt32BE(0) === 0) { c.s.close(); clientes.delete(quem); } return; }
  if (tipo === 8) { c.pode.add(le(x.a.get(0x12)).ip); return manda(0x108, []); }
  if (tipo === 9) { const p = le(x.a.get(0x12)), n = x.a.get(0x0c).readUInt16BE(0); c.pode.add(p.ip); c.canais.set(n, p); c.volta.set(`${p.ip}:${p.porta}`, n); return manda(0x109, []); }
});
srv.bind(0, IP, () => {
  const iceServers = [{ urls: [`stun:${IP}:${srv.address().port}`, `turn:${IP}:${srv.address().port}?transport=udp`], username: USER, credential: PASS }];
  http.createServer((q, s) => {
    const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': 'Authorization', 'Content-Type': 'application/json' };
    if (q.method === 'OPTIONS') { s.writeHead(204, cors); return s.end(); }
    s.writeHead(200, cors); s.end(JSON.stringify(q.url === '/conta' ? { ...conta, abertos: clientes.size } : { iceServers, ttl: 172800 }));
  }).listen(Number(process.argv[2]), '127.0.0.1', () => console.log('pronto'));
});
