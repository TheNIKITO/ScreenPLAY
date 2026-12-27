// Quanto a câmera gasta: parado, prévia do seletor, transmitindo para um amigo, com o link do OBS aberto, com janela separada, e parado de novo.
// A câmera é um filme em MJPEG 1280x720 a 30 passando pelo mesmo caminho de uma webcam. SP_EXE_RUST=<exe --release --features teste>   portas 9630–9644
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { here, servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
import { edge, VIVO, QUADROS } from './apoio/edge.mjs';
const [A, D, P1, P2, G, O1, O2] = [9630, 9631, 9632, 9633, 9634, 9635, 9640], sala = `gc${Date.now()}`, K = 'b'.repeat(32), seg = 8;
const pastas = [1, 2].map(() => { const d = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-gasto-')); fs.writeFileSync(path.join(d, 'ajustes.json'), JSON.stringify({ qualidade: '720-30', 'escolher.tipo': 'camera', 'obs.chave': K })); return d; });
const mede = (pids) => new Promise((ok, no) => execFile('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(here, 'apoio', 'gasto.ps1'), '-Raizes', pids.join(','), '-Segundos', String(seg)], { windowsHide: true }, (e, o) => (e ? no(e) : ok(JSON.parse(o)))));
let srv, a, b, g; const fim = () => { a?.fecha(); b?.fecha(); g?.fecha(); srv?.kill(); };
const mostra = async (t) => { const r = await mede([a.p.pid, b.p.pid]); console.log(`${t} (PC a ${r.pcInteiro}%)`); r.apps.forEach((x, i) => console.log(`  ${['transmite', 'assiste'][i].padEnd(10)} ${String(x.memoriaMB).padStart(4)} MB (${x.reservadaMB} reservados) · CPU ${x.cpu}% · placa ${x.placaMB} MB, ${JSON.stringify(x.placa) || 'parada'}`)); };
setTimeout(() => { console.log('PRAZO'); fim(); process.exit(1); }, 170000).unref();
try {
  srv = await servidor(A, D);
  await srv.pede('semente', { users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }], ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }], ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]] });
  [a, b] = await Promise.all([Janela.abre({ porta: P1, contas: A, banco: D, dados: pastas[0], conta: 'ua@teste.com', env: { SP_OBS: String(O1), SP_CAMERA: `Webcam:=${path.join(here, '..', 'target', 'cam', 'hd.avi').replace(/\\/g, '/')}` } }), Janela.abre({ porta: P2, contas: A, banco: D, dados: pastas[1], conta: 'ub@teste.com', env: { SP_OBS: String(O2) } })]);
  await a.ate('Sala'); await b.ate('Sala'); await espera(6000); await mostra('PARADO (servidor dos links aberto)');
  await a.entra(); await b.entra(); await a.clica('Transmitir'); for (let i = 0; i < 60 && !/On/.test((await a.pede({ cmd: 'escolhido' })).camera); i++) await espera(100); await espera(1500); await mostra('PRÉVIA no seletor');
  await a.clica('Transmitir'); await a.ate('Link OBS', 9000); await b.assiste(); await espera(4000); await mostra('CÂMERA NO AR, um amigo assistindo');
  g = await edge(G); const p = await g.abre(`http://127.0.0.1:${O1}/eu?k=${K}`); await p.frente(); await p.until(VIVO, 15000, 'obs'); await espera(1500); const q = p.eval(QUADROS); await mostra(`+ LINK DO OBS (${(await q).n} q/s na fonte)`); g.fecha(); g = null;
  await b.clica('Abrir numa janela do Windows'); await espera(1500); await mostra('+ JANELA SEPARADA em quem assiste');
  await a.clica('Parar transmissão'); await espera(6000); await mostra('PAROU');
} catch (e) { console.log('ERRO', e.stack, a?.log.join('').slice(-1500)); } finally { fim(); setTimeout(() => { for (const d of pastas) fs.rmSync(d, { recursive: true, force: true }); process.exit(0); }, 900); }
