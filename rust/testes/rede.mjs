// O leitor de HTTP contra respostas esquisitas: aos pedaços, sem tamanho, cortadas, grandes demais, e um endereço IPv6 que não atende.
import crypto from 'node:crypto';
import net from 'node:net';
import { exe, espera } from './roda.mjs';
const corpo = crypto.randomBytes(300000), sha = (b) => crypto.createHash('sha256').update(b).digest('base64');
const pedacos = (b, n, extra = '') => Buffer.concat([...Array.from({ length: Math.ceil(b.length / n) }, (_, i) => { const x = b.subarray(i * n, i * n + n); return Buffer.concat([Buffer.from(`${x.length.toString(16)}${extra}\r\n`), x, Buffer.from('\r\n')]); }), Buffer.from('0\r\n\r\n')]);
const T = 'HTTP/1.1 200 OK\r\nContent-Type: x\r\n';
const casos = {
  '/tamanho': [`${T}Content-Length: 300000\r\n\r\n`, corpo], '/pedacos': [`${T}Transfer-Encoding: chunked\r\n\r\n`, pedacos(corpo, 7919)], '/pedacinhos': [`${T}transfer-encoding: Chunked\r\n\r\n`, pedacos(corpo.subarray(0, 999), 1, ';x=1')],
  '/semtamanho': [`${T}\r\n`, corpo], '/vazio': ['HTTP/1.1 204 No Content\r\n\r\n', Buffer.alloc(0)], '/grande': [`${T}\r\n`, Buffer.alloc(3 << 20)], '/quebrado': ['nada a ver\r\n\r\n', corpo], '/calado': ['', Buffer.alloc(0)],
};
const srv = net.createServer((s) => { s.on('error', () => {}); s.once('data', async (d) => { const c = casos[String(d).split(' ')[1]]; const tudo = Buffer.concat([Buffer.from(c[0]), c[1]]); if (!tudo.length) return; for (let i = 0; i < tudo.length && !s.destroyed; i += 40001) { s.write(tudo.subarray(i, i + 40001)); if (i < 200000) await espera(1); } s.end(); }); });
srv.listen(9180, '127.0.0.1', () => {
  import('node:child_process').then(({ execFile }) => execFile(exe, ['http', ...Object.keys(casos).map((p) => `http://localhost:9180${p}`)], { encoding: 'utf8' }, (e, out) => {
    const r = out.trim().split('\n').map((l) => JSON.parse(l)), v = [corpo, corpo, corpo.subarray(0, 999), corpo, Buffer.alloc(0), Buffer.alloc(1 << 20), null, null];
    let falhas = 0; r.forEach((x, i) => { const ok = v[i] ? x.size === v[i].length && x.sha === sha(v[i]) && x.ms < 1200 : x.erro; if (!ok) { falhas++; console.log('✗', Object.keys(casos)[i], x); } });
    console.log(`rede: ${r.length} respostas, ${falhas} falhas (localhost com ::1 fechado: ${r[0].ms} ms)`); process.exit(falhas || r.length !== v.length ? 1 : 0);
  }));
});
