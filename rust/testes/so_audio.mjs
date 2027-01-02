// A aba "Só o áudio" no app: escolher, ir ao ar, ouvir, e as fotos. SP_ANTIGO=1 (com SP_EXE_RUST de uma versão antiga): só assiste. portas 9660–9664
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
import { here, servidor } from './roda.mjs'; import { Janela, espera } from './janela.mjs'; import { token } from './atual.mjs'; import { Quarto, ok, sala as nome, testa, programa } from './sala/kit.mjs';
const velho = !!process.env.SP_ANTIGO, base = velho ? 9665 : 9660, [A, D, P, O] = [base, base + 1, base + 2, base + 3], sala = nome(), dados = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-rust-')); let srv, r;
fs.writeFileSync(path.join(dados, 'ajustes.json'), JSON.stringify({ 'assistir.mudo': true }));
const foto = (n) => r.foto(path.join(process.env.FOTOS || os.tmpdir(), n + '.png'));
await testa('só o áudio no app', async () => { try {
  const t = programa('toca', ['90', 'min']), h = await new Promise((k) => t.stdout.on('data', (d) => k(String(d).trim())));
  srv = await servidor(A, D);
  await srv.pede('semente', { users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }], ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { __ts: Date.now() } }],
      ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]] });
  const ficha = await token(A, 'ub@teste.com'); r = await Janela.abre({ porta: P, contas: A, banco: D, dados, conta: 'ua@teste.com', env: { SP_OBS: String(O), SP_FONTES: '2', SP_TOCA: h } }); await r.ate('Sala'); await r.entra();
  const bia = new Quarto(sala, 'ub', 'Bia', { SP_CREDENCIAL: ficha, SP_OUVE: '1' }); await bia.ate((x) => x.dentro && x.gente.length === 2, 30000);
  if (!velho) {
    await r.clica('Transmitir'); await r.clica('Uma janela'); await espera(600); ok('minimizada não aparece em "Uma janela"', !(await r.tem('Tocador de teste')) && await r.tem('Calculadora'));
    await r.clica('Só o áudio'); await r.ate('Tocador de teste'); await r.clica('Tocador de teste'); await espera(900); await foto('1-escolher');
    await r.clica('Transmitir áudio'); await r.ate('Parar transmissão', 15000); await bia.ate((x) => x.gente.find((g) => g.nome === 'Ana').so, 8000); bia.cmd('assiste Ana'); await bia.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000); await bia.numeros(); await espera(2500);
    const som = (await bia.numeros()).vendo[0].som; ok('o som escolhido chega no amigo', som.pico > 0.0015, som); await foto('2-no-ar');
    await r.clica('Parar transmissão'); await r.ate('Transmitir'); await r.clica('Transmitir'); await r.ate('Transmitir áudio'); ok('lembra a última aba', true); await r.clica('Cancelar');
  }
  bia.cmd(`audio ${h}`); const botao = velho ? 'Assistir' : 'Ouvir'; await r.ate(botao, 15000); await espera(400); await foto('3-cartao'); await r.clica(botao); await r.ate(/^quadro /, 20000);
  let v; for (let i = 0; i < 60 && !(v = (await r.sala()).vendo?.[0])?.telas?.[0]?.mostrados; i++) await espera(150); await r.sala(); await espera(2500); v = (await r.sala()).vendo[0]; ok(velho ? 'a 3.0.0 vê o cartão' : 'vê o cartão', v.telas[0].mostrados > 0, v);
  await foto('4-ouvindo');
} catch (e) { console.log(r?.log.join('').slice(-1500)); throw e; } finally { r?.fecha(); srv?.kill(); } }, 80000);
