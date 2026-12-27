// Abrir, ser derrubado e abrir de novo: a janela tem de responder logo, sempre. uso: node testes/reabre.mjs [vezes] [n=<0..5>] [arquivo: oferecendo um arquivo grande]
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
import { servidor } from './roda.mjs'; import { Janela, espera } from './janela.mjs';
const N = Number(process.argv.find((x) => x.startsWith('n='))?.slice(2) ?? 0), [A, D, P] = [9731 + N * 3, 9732 + N * 3, 9733 + N * 3], dados = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-rust-')), m = { ua: { name: 'Ana', via: '' } }; let ruim = 0;
const srv = await servidor(A, D);
await srv.pede('semente', { users: [{ uid: 'ua', name: 'Ana', email: 'ua@teste.com', pass: 'segredo1' }], docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['groups/g', { name: 'Turma', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua'], members: m, createdAt: { $ms: Date.now() } }], ['groups/g/channels/c', { name: 'geral', type: 'text', pos: 1 }]] });
for (let i = 0; i < Number(process.argv[2] || 4); i++) {
  const t = Date.now(), r = await Janela.abre({ porta: P, contas: A, banco: D, dados, conta: 'ua@teste.com', env: { SP_ANEXOS: path.join(dados, 'lista.txt') } }); const a = Date.now() - t; await r.ate('geral', 25000); const b = Date.now() - t; let pior = 0;
  for (let k = 0; k < 30; k++) { const q = Date.now(); await r.nomes(); pior = Math.max(pior, Date.now() - q); await espera(50); }
  if (b > 3000 || pior > 300) ruim++; console.log(`abertura ${i + 1}: responde em ${a} ms, dentro da conta em ${b} ms, pior resposta ${pior} ms`, i ? '' : '(primeira)'); if (b > 3000) console.log(r.log.join('')); 
  if (!i && process.argv.includes('arquivo')) { const f = path.join(dados, 'jogo.bin'); fs.writeFileSync(f, ''); fs.truncateSync(f, 20 << 20); fs.writeFileSync(path.join(dados, 'lista.txt'), f); await espera(2000); await r.clica(/^Enviar imagem ou arquivo/); await r.ate('Tirar'); await r.tecla(13); for (let k = 0; k < 60 && !(await r.pede({ cmd: 'arquivos' }))?.ofereco?.length; k++) await espera(200); console.log('oferecendo', JSON.stringify((await r.pede({ cmd: 'arquivos' })).ofereco)); await espera(1500); }
  await espera((i % 5) * 700); await r.nomes(); r.fecha(); await espera(400);
}
srv.kill(); fs.rmSync(dados, { recursive: true, force: true }); console.log(`falhas ${ruim}`); process.exit(ruim ? 1 : 0);
