// Quanto o app em Rust gasta, com a janela inteira: parado, transmitindo e assistindo em 1080p a 60 (captura da tela de verdade).
// uso: node testes/gasto.mjs [segundos=10]      SP_EXE_RUST=<exe compilado com --release --features teste>
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { here, servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
const seg = Number(process.argv.find((x) => x.startsWith('segundos='))?.slice(9) ?? 10), [A, D, P1, P2] = [9237, 8237, 9337, 9338], sala = `gs${Date.now()}`;
const pastas = [1, 2].map(() => { const d = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-gasto-')); fs.writeFileSync(path.join(d, 'ajustes.json'), JSON.stringify({ qualidade: '1080-60', 'som.pc': false })); return d; });
export const mede = (pids, s) => new Promise((ok, no) => execFile('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(here, 'apoio', 'gasto.ps1'), '-Raizes', pids.join(','), '-Segundos', String(s)], { windowsHide: true }, (e, o) => (e ? no(e) : ok(JSON.parse(o)))));
const mostra = (titulo, r, nomes) => { console.log(`${titulo} (PC inteiro a ${r.pcInteiro}%)`); r.apps.forEach((x, i) => console.log(`  ${nomes[i].padEnd(11)} ${String(x.memoriaMB).padStart(4)} MB (${x.reservadaMB} reservados) · CPU ${x.cpu}% · ${x.processos} processo(s) · placa ${x.placaMB} MB, ${x.placa || 'parada'}`)); };
let srv, a, b, anima;
const fim = () => { a?.fecha(); b?.fecha(); srv?.kill(); anima?.kill(); for (const d of pastas) fs.rmSync(d, { recursive: true, force: true }); };
setTimeout(() => { console.log('PRAZO'); fim(); process.exit(1); }, 110000).unref();
try {
  srv = await servidor(A, D);
  await srv.pede('semente', {
    users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }],
      ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }],
      ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]],
  });
  [a, b] = await Promise.all([Janela.abre({ porta: P1, contas: A, banco: D, dados: pastas[0], conta: 'ua@teste.com' }), Janela.abre({ porta: P2, contas: A, banco: D, dados: pastas[1], conta: 'ub@teste.com' })]);
  await a.ate('Sala'); await b.ate('Sala'); await espera(6000);
  const pids = [a.p.pid, b.p.pid];
  mostra('PARADO, com o grupo aberto', await mede(pids, seg), ['cópia 1', 'cópia 2']);
  await a.entra(); await b.entra();
  if (process.env.SP_ANIMA) { const { spawn } = await import('node:child_process'); anima = spawn(process.env.SP_ANIMA, ['90'], { windowsHide: true, stdio: 'ignore' }); }   // algo se mexendo na tela a 60 por segundo
  await a.transmite(); await b.assiste(); await espera(8000);
  const n0 = await b.sala(), t0 = Date.now(), r = await mede(pids, seg), n1 = await b.sala(), s = (Date.now() - t0) / 1000;
  const conta = (n) => n.vendo?.[0]?.telas?.[0]?.mostrados ?? 0;
  mostra(`TRANSMITINDO → ASSISTINDO: ${((conta(n1) - conta(n0)) / s).toFixed(1)} quadros/s`, r, ['transmite', 'assiste']);
  console.log(JSON.stringify(n1.vendo), JSON.stringify((await a.sala()).saindo));
} catch (e) { console.log('ERRO', e.stack); } finally { fim(); process.exit(0); }
