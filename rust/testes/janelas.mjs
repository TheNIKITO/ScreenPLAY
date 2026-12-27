// Janelas separadas: abrir (junto e uma por monitor), imagem certa vista por outro programa (como a "Captura de janela" do OBS), principal minimizada,
// fechar de cada jeito, e voltar sozinha quando a pessoa volta. A câmera e as telas são de mentira. portas 9615–9625
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { servidor } from './roda.mjs';
import { Janela } from './janela.mjs';
import { token } from './atual.mjs';
import { Quarto, ok, sala as nome, testa, sleep, programa, erroCor } from './sala/kit.mjs';
import { edge, VIVO, QUADROS } from './apoio/edge.mjs';
const [A, D, P, G, O] = [9615, 9616, 9617, 9618, 9620], sala = nome(), CHAVE = 'a'.repeat(32), dados = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-rust-'));
fs.writeFileSync(path.join(dados, 'ajustes.json'), JSON.stringify({ 'obs.chave': CHAVE }));
let srv, r, g;
await testa('janelas separadas', async () => {
  try {
    srv = await servidor(A, D);
    await srv.pede('semente', {
      users: [['ua', 'Ana'], ['ub', 'Bia']].map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
      docs: [['users/ua', { name: 'Ana', nameLower: 'ana' }], ['users/ub', { name: 'Bia', nameLower: 'bia' }], ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }],
        ['groups/gteste/channels/txt-teste', { name: 'geral', type: 'text', pos: 1 }], [`groups/gteste/channels/${sala}`, { name: 'Sala', type: 'stream', pos: 2 }]],
    });
    const ficha = await token(A, 'ub@teste.com'); r = await Janela.abre({ porta: P, contas: A, banco: D, dados, conta: 'ua@teste.com', env: { SP_OBS: String(O) } }); await r.ate('Sala'); await r.entra();
    const env = { SP_CREDENCIAL: ficha, SP_CAMERA: 'Web:1280x720@30' }; let bia = new Quarto(sala, 'ub', 'Bia', env); await bia.ate((x) => x.dentro && x.gente.length === 2, 30000, 'Bia na sala');
    const jan = () => r.pede({ cmd: 'janelas' }), conta = async () => (await r.sala()).vendo?.[0]?.telas?.[0]?.mostrados ?? 0, ritmo = async (s = 2) => { const a = await conta(), t = Date.now(); await sleep(s * 1000); return (await conta() - a) / ((Date.now() - t) / 1000); };
    const ate = async (n, f, ms = 15000) => { const e = Date.now() + ms; let x; while (Date.now() < e) { x = await f(); if (x) return x; await sleep(120); } throw new Error(`não aconteceu: ${n} ${JSON.stringify([await jan(), await r.sala()]).slice(0, 1800)}`); };
    // ---- uma imagem ----
    bia.cmd('camera Web 720 30'); await r.assiste(); await ate('imagem', async () => await conta() > 20); await r.clica('Abrir numa janela do Windows'); let j = await ate('janela', async () => { const l = await jan(); return l[0]?.imagens[0]?.ligada && l; });
    ok('abre com nome e tamanho da 2.1.0', j[0].titulo === 'ScreenPLAY - Bia' && j[0].tamanho.join('x') === '960x540' && j[0].imagens[0].w === 960, j[0]);
    ok('explica o OBS na primeira vez', (await r.pede({ cmd: 'avisos' })).some((t) => t.startsWith('No OBS: Fonte → “Captura de janela” → escolha esta janela.')));
    // Outro programa captura a janela (o que o OBS faz): sozinha e com a principal minimizada.
    const s2 = nome(), olho = new Quarto(s2, 'uo', 'Olho', { SP_VAZIA: '1' }); await olho.ate((x) => x.dentro, 20000); const dez = new Quarto(s2, 'ud', 'Dez'); await dez.ate((x) => x.dentro && x.gente.length === 2, 25000); olho.cmd(`transmite j${j[0].hwnd} 540 30`); await olho.ate((x) => x.minha?.telas[0]?.tamanho, 9000, 'captura da janela'); dez.cmd('assiste Olho'); await dez.ate((x) => x.vendo[0]?.telas[0]?.tamanho, 15000, 'Dez vê'); await sleep(900); const fora = async () => { const n = async () => (await dez.numeros()).vendo[0].telas[0].mostrados, a = await n(), t = Date.now(); await sleep(2000); return (await n() - a) / ((Date.now() - t) / 1000); };
    const c = (await dez.cores('Olho')).cores; ok('outro programa vê a imagem certa na janela', erroCor(c) <= 40, `erro ${erroCor(c)}`);
    await r.pede({ cmd: 'minimiza', on: true }); await sleep(600); const m = await r.pede({ cmd: 'minimizada' }); const f1 = await ritmo(); const v = await fora();
    ok('principal minimizada: a janela continua se mexendo', m && f1 > 27 && v > 24, `${f1.toFixed(1)} q/s mostrados, ${v.toFixed(0)} q/s vistos por fora`);
    // Bia sai do app e volta: a mesma janela volta sozinha, com a principal minimizada.
    bia.mata(); await ate('janela esperando', async () => (await jan())[0]?.imagens.length === 0, 30000); bia = new Quarto(sala, 'ub', 'Bia', env); await bia.ate((x) => x.dentro && x.gente.length === 2, 30000); bia.cmd('camera Web 720 30'); j = await ate('voltou', async () => { const l = await jan(); return l[0]?.imagens[0]?.ligada && l; }, 25000); ok('a pessoa saiu e voltou: a mesma janela mostra de novo', j.length === 1 && await ritmo() > 27);
    // Fechar a janela não para de assistir; sem ela, minimizado não gasta.
    execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -Name W -Namespace T -MemberDefinition '[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);'; [T.W]::PostMessage([IntPtr]${j[0].hwnd}, 16, 0, 0)`]); await ate('fechou', async () => !(await jan()).length); await sleep(500); const f2 = await ritmo(); ok('fechar a janela: segue assistindo, e minimizado deixa de desenhar', (await r.sala()).vendo.length === 1 && f2 < 1, `${f2.toFixed(1)} q/s`);
    await r.pede({ cmd: 'minimiza', on: false }); await r.pede({ cmd: 'focus' }); await ate('volta', async () => await ritmo(1) > 20); await r.clica('Abrir numa janela do Windows'); await ate('abriu', async () => (await jan()).length === 1); await r.clica('Parar de assistir'); ok('parar de assistir fecha a janela', await ate('fechada', async () => !(await jan()).length)); dez.cmd('sai'); olho.cmd('sai');
    bia.cmd('para'); await r.ate('Assistir', 8000, true);
    // ---- dois monitores ----
    const h = await Promise.all([['80', '960', '540'], ['80', '640', '480']].map((a) => { const p = programa('janela', a); return new Promise((k) => { let t = ''; p.stdout.on('data', (d) => { t += d; if (t.includes('\n')) k(t.trim().split(/\s/)[0]); }); }); }));
    bia.cmd(`transmite j${h[0]},j${h[1]} 720 30`); await r.assiste(); await ate('dois', async () => (await r.sala()).vendo[0]?.telas?.filter((t) => t.mostrados > 3).length === 2); await r.clica('Abrir numa janela do Windows'); j = await ate('junto', async () => { const l = await jan(); return l[0]?.imagens.filter((i) => i.ligada).length === 2 && l; });
    const [a, b] = j[0].imagens; ok('os dois juntos numa janela, sem cobrir um ao outro', a.x + a.w <= b.x + 1 || a.y + a.h <= b.y + 1, j[0].imagens);
    await r.clica('Separar monitores'); await r.clica('Abrir em janelas do Windows'); j = await ate('uma por monitor', async () => { const l = await jan(); return l.length === 3 && l; }); ok('uma janela para cada monitor, com o nome de cada um', j.slice(1).every((x) => /^ScreenPLAY - Bia \(.+\)$/.test(x.titulo) && x.imagens.length === 1), j.map((x) => x.titulo));
    await r.clica('Abrir numa janela do Windows'); ok('abrir de novo não duplica', (await jan()).length === 3);
    // Link de um monitor só e dos dois, no mesmo OBS.
    g = await edge(G); const u = (s) => `http://127.0.0.1:${O}/u/ub${s}?k=${CHAVE}`, t2 = await g.abre(u('/2')); await t2.frente(); await t2.until(VIVO, 20000, 'segundo monitor'); await sleep(600); const q2 = await t2.eval(QUADROS); const t1 = await g.abre(u('')); await t1.frente(); await t1.until(`document.querySelectorAll('video').length === 2 && [...document.querySelectorAll('video')].every((v) => v.videoWidth)`, 20000, 'os dois'); await sleep(600); const q1 = await t1.eval(QUADROS);
    ok('/u/<amigo>/2 mostra só o segundo; /u/<amigo> os dois', q2.videos.length === 1 && q2.w / q2.h < 1.5 && q1.videos.length === 2 && erroCor(q1.cores[0]) <= 8 && erroCor(q2.cores[0]) <= 8, { so2: q2.videos, juntos: q1.videos, erro: [erroCor(q2.cores[0]), ...q1.cores.map(erroCor)] });
    const nome2 = (await r.nomes()).includes('Sair da sala'); if (nome2) await r.clica('Sair da sala'); await ate('sala', async () => !(await jan()).length); ok('sair da sala fecha todas', true);
    if (process.env.VEJA) console.log(r.log.join('').slice(-3000));
  } catch (e) { console.log(r?.log.join('').slice(-1800)); throw e; } finally { r?.fecha(); g?.fecha(); srv?.kill(); }
}, 112000);
