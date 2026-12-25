// Teste 6: arquivos grandes no chat (de 8 MB a 1 GB, direto de um PC para o outro) — limites, envio, quem pode
// baixar, arquivo mudado ou apagado, cancelar, cair no meio e continuar, e a pergunta ao fechar o app.
import { launch, kill, sleep } from './cdp.mjs';
import { MB, anexa, baixado, cabeNasRegras, cartao, clica, conversa, cria, leva, retrato, sha, toasts, zera } from './arquivos.mjs';
import { addNote, directFromDb, directToDb, dropNote } from '../../src/direct-att.js';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const N = Number(process.env.SP_N) || 0;
const dir = path.join(os.tmpdir(), 'screenplay-teste6' + (N || ''));
const rec = path.join(dir, 'recebidos');
fs.rmSync(dir, { recursive: true, force: true });
fs.mkdirSync(rec, { recursive: true });
process.env.TAV_SAVE_DIR = rec;   // sem a janela "Salvar como"
zera('da', 'db');
const results = [];
const ok = (name, cond, extra = '') => { results.push(`${cond ? 'OK  ' : 'FALHOU'} ${name}${extra ? ' — ' + extra : ''}`); console.log(results.at(-1)); };
const arq = (nome) => path.join(dir, nome);
const pedacos = () => fs.readdirSync(rec).filter((f) => f.endsWith('.baixando'));

let A, B;
const ana = () => launch({ profile: 'da', port: 9311, uid: 'ua', nick: 'Ana', room: 'x' });
try {
  // ---- a etiqueta que vai na mensagem ----
  const maior = { name: 'x'.repeat(116) + '.zip', size: 1024 ** 3, peer: 'A'.repeat(16), sha: 'b'.repeat(43), fid: 'c'.repeat(20) };
  const g = directToDb(maior);
  const volta = directFromDb(g.mime);
  ok('etiqueta de 1 GB cabe nas regras já publicadas e volta igual', cabeNasRegras(g, addNote('oi', maior.size))
    && volta.size === maior.size && volta.peer === maior.peer && volta.sha === maior.sha, `${g.mime.length} de 100 letras`);
  ok('recado para versões antigas some nas novas', dropNote(addNote('oi\ntudo bem?', 5e8)) === 'oi\ntudo bem?' && dropNote(addNote('', 9e8)) === ''
    && addNote('a'.repeat(1990), 5e8).length <= 2000 && directFromDb('application/zip') === null);

  [A, B] = await Promise.all([ana(), launch({ profile: 'db', port: 9312, uid: 'ub', nick: 'Bia', room: 'x' })]);
  let a = A.page;
  const b = B.page;
  await Promise.all([conversa(a), conversa(b)]);
  const manda = async (nomes, texto = '') => {
    await anexa(a, nomes.map(arq));
    await a.until(`tray.length === ${nomes.length}`, 10000, 'na bandeja');
    await a.eval(`$('msgInput').value = ${JSON.stringify(texto)}; sendChat(); true`);
    await a.until('!sendingChat && !tray.length', 30000, 'mandou');
    const r = await leva(a, b);
    await b.until(`[...document.querySelectorAll('.mfile.big b')].some((x) => x.textContent === ${JSON.stringify(nomes.at(-1))})`, 5000, 'Bia recebeu a mensagem');
    return r;
  };

  // ---- limites ----
  fs.closeSync(fs.openSync(arq('enorme.zip'), 'w')); fs.truncateSync(arq('enorme.zip'), 1024 ** 3 + 1);
  fs.closeSync(fs.openSync(arq('justo.zip'), 'w')); fs.truncateSync(arq('justo.zip'), 1024 ** 3);
  cria(arq('oito.bin'), 8 * MB); cria(arq('oito-e-um.bin'), 8 * MB + 1); cria(arq('foto.png'), 41 * MB); fs.writeFileSync(arq('vazio.txt'), '');
  await anexa(a, ['enorme.zip', 'justo.zip', 'oito.bin', 'oito-e-um.bin', 'foto.png', 'vazio.txt'].map(arq));
  await a.until('tray.length === 4', 5000, 'bandeja com 4');
  const kinds = await a.eval(`tray.map((x) => x.file.name + ':' + x.kind).join(' ')`);
  ok('1 GB passa; 1 byte a mais não; até 8 MB continua na nuvem', kinds === 'justo.zip:big oito.bin:file oito-e-um.bin:big foto.png:big', kinds);
  const av = await toasts(a);
  ok('avisa o que ficou de fora', /enorme\.zip.*máximo é 1 GB/.test(av) && /vazio\.txt.*compacte em \.zip/.test(av), av);
  await a.eval(`clearTray(); $('toasts').textContent = ''; true`);

  // ---- mandar e baixar ----
  const h1 = cria(arq('video.mp4'), 30 * MB + 777);
  const r1 = await manda(['video.mp4'], 'olha esse vídeo');
  ok('mensagem sai com a etiqueta certa', r1.gravadas.length === 1 && cabeNasRegras(r1.gravadas[0].att, r1.gravadas[0].text) && r1.novas[0].text === 'olha esse vídeo');
  const c1 = await cartao(a, 'video.mp4'); const c2 = await cartao(b, 'video.mp4');
  ok('cartões: quem mandou sabe que precisa deixar aberto; quem recebe pode baixar', /direto do seu PC. Deixe o ScreenPLAY aberto/.test(c1.texto) && !c1.botao && /direto do PC de Ana/.test(c2.texto) && c2.botao === 'Baixar', c2.texto);
  await clica(b, 'video.mp4');
  await b.until(baixado(b, 'video.mp4'), 30000, 'baixou o vídeo');
  ok('arquivo chega idêntico e sem sobra', sha(path.join(rec, 'video.mp4')) === h1 && !pedacos().length);
  await a.until(`Object.values(BIG.shares.values().next().value.got).length === 1`, 5000, 'Ana soube');
  ok('quem mandou vê quem já baixou', /baixado por Bia/.test((await cartao(a, 'video.mp4')).texto) && /Bia baixou/.test(await toasts(a)));
  ok('depois de baixar, o botão abre a pasta', (await cartao(b, 'video.mp4')).botao === 'Abrir pasta');

  // ---- só quem é da conversa ----
  await a.eval(`SPAuth.groups.isMember = async () => false; true`);
  ok('conversa privada: só as duas pessoas', await a.eval(`(async () => !!(await bigMayGet({ did: 'ua_ub' }, 'ub')) && !(await bigMayGet({ did: 'ua_ub' }, 'uc')))()`));
  await manda(['oito-e-um.bin']);
  await b.eval(`window.__tk = SPAuth.idToken; SPAuth.idToken = async () => 'mock.ux.Xico'; true`);
  await clica(b, 'oito-e-um.bin');
  await b.until(`[...BIG.downs.values()].some((d) => d.state === 'error')`, 20000, 'recusado');
  ok('gente de fora do grupo não baixa', /não confirmou/.test((await cartao(b, 'oito-e-um.bin')).texto) && !pedacos().length);
  await b.eval(`SPAuth.idToken = window.__tk; true`);
  await clica(b, 'oito-e-um.bin');
  await b.until(baixado(b, 'oito-e-um.bin'), 20000, 'agora baixou');
  ok('com a conta certa, "Tentar de novo" funciona', sha(path.join(rec, 'oito-e-um.bin')) === sha(arq('oito-e-um.bin')));

  // ---- arquivo mudado, apagado e mensagem apagada ----
  cria(arq('mudou.bin'), 9 * MB); cria(arq('sumiu.bin'), 9 * MB); cria(arq('apaguei.bin'), 9 * MB);
  await manda(['mudou.bin', 'sumiu.bin', 'apaguei.bin']);
  cria(arq('mudou.bin'), 9 * MB);
  fs.unlinkSync(arq('sumiu.bin'));
  await a.eval(`(async () => { const m = __msgs['txt-teste'].find((x) => x.att && x.att.name === 'apaguei.bin'); await deleteMessage(m, true); })()`);
  for (const n of ['mudou.bin', 'sumiu.bin', 'apaguei.bin']) await clica(b, n);
  await b.until(`[...BIG.downs.values()].filter((d) => d.state === 'error').length === 3`, 25000, 'os três avisaram');
  const txt = [];
  for (const n of ['mudou.bin', 'sumiu.bin', 'apaguei.bin']) txt.push((await cartao(b, n)).texto);
  ok('mudou / sumiu / mensagem apagada: explica e não deixa sobra', /mudou no PC de Ana/.test(txt[0]) && /não está mais/.test(txt[1]) && /não está mais/.test(txt[2]) && !pedacos().length, txt.join(' | '));
  ok('quem mandou também é avisado no cartão', /moveu, mudou ou apagou/.test((await cartao(a, 'sumiu.bin')).texto));
  ok('apagar a mensagem não toca no arquivo original', fs.existsSync(arq('apaguei.bin')));

  // ---- apagaram o pedaço incompleto no meio do caminho ----
  const h3 = cria(arq('pedaco.bin'), 150 * MB);
  await manda(['pedaco.bin']);
  await clica(b, 'pedaco.bin');
  await b.until(`[...BIG.downs.values()].some((d) => d.name === 'pedaco.bin' && d.got > ${15 * MB})`, 30000, 'baixando o pedaço');
  for (const f of pedacos()) fs.unlinkSync(path.join(rec, f));
  await b.until(baixado(b, 'pedaco.bin'), 40000, 'recomeçou sozinho');
  ok('apagaram o pedaço incompleto: recomeça sozinho e chega idêntico', sha(path.join(rec, 'pedaco.bin')) === h3 && !pedacos().length);

  // ---- cancelar, fechar no meio, cair e continuar ----
  const h2 = cria(arq('jogo.zip'), 400 * MB + 5);
  await manda(['jogo.zip']);
  await clica(b, 'jogo.zip');
  await b.until(`[...BIG.downs.values()].some((d) => d.name === 'jogo.zip' && d.got > ${20 * MB})`, 30000, 'baixando o jogo');
  const meio = await cartao(b, 'jogo.zip');
  ok('andamento na tela', /^\d+% de 400 MB · [\d,]+ MB\/s · falta/.test(meio.texto) && meio.botao === 'Cancelar' && parseFloat(meio.barra) > 1, meio.texto);
  await clica(b, 'jogo.zip');
  await sleep(800);
  ok('cancelar para e apaga o pedaço', !pedacos().length && (await cartao(b, 'jogo.zip')).botao === 'Baixar');

  await clica(b, 'jogo.zip');
  await b.until(`[...BIG.downs.values()].some((d) => d.name === 'jogo.zip' && d.got > ${60 * MB})`, 30000, 'baixando de novo');
  // Ana clica no X da janela (WM_CLOSE na janela dela, pelo id do processo).
  const ps = path.join(dir, 'fecha.ps1');
  fs.writeFileSync(ps, `param([int]$alvo)
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class J { public delegate bool F(IntPtr h, IntPtr l); [DllImport("user32.dll")] public static extern bool EnumWindows(F f, IntPtr l); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l); [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 public static int Fecha(int alvo) { int n = 0; EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var s = new StringBuilder(200); GetWindowText(h, s, 200); if (p == alvo && IsWindowVisible(h) && s.ToString().Contains("ScreenPLAY")) { PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); n++; } return true; }, IntPtr.Zero); return n; } }
"@
[J]::Fecha($alvo)`);
  const fecha = () => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ps, String(A.proc.pid)], { windowsHide: true }).toString().trim();
  const nj = fecha();
  await a.until(`!$('dlg').classList.contains('hidden')`, 8000, 'pergunta ao fechar');
  const per = await a.eval(`$('dlgTitle').textContent + ' ' + $('dlgText').textContent`);
  ok('fechar no meio pergunta antes', /Fechar o ScreenPLAY\?/.test(per) && /Bia está baixando “jogo\.zip”/.test(per), `${nj} janela: ${per}`);
  await a.eval(`closeDlg(null); true`);
  await sleep(1200);
  ok('"Cancelar" mantém o app aberto', A.proc.exitCode === null && await a.eval('true'));
  fecha();
  await a.until(`!$('dlg').classList.contains('hidden')`, 8000, 'pergunta de novo');
  await a.eval(`$('dlgOk').click(); true`).catch(() => {});
  for (let i = 0; i < 40 && A.proc.exitCode === null; i++) await sleep(200);
  ok('"Fechar mesmo assim" fecha', A.proc.exitCode !== null);
  await b.eval(`window.__on = isOnline; isOnline = (u) => u !== 'ua' && __on(u); true`);   // a conta falsa não "sai" sozinha
  await b.until(`[...BIG.downs.values()].some((d) => d.name === 'jogo.zip' && d.why === 'offline')`, 30000, 'Bia espera');
  const espera = await cartao(b, 'jogo.zip');
  const tinha = await b.eval(`[...BIG.downs.values()].find((d) => d.name === 'jogo.zip').got`);
  ok('quem baixa espera e guarda o que já veio', /^\d+% · Esperando Ana abrir o ScreenPLAY\. Continua sozinho\./.test(espera.texto) && tinha > 60 * MB, `${espera.texto} (${Math.round(tinha / MB)} MB guardados)`);

  A = await ana();
  a = A.page;
  await b.eval(`isOnline = __on; bigPresence('ua'); true`);   // "Ana ficou online"
  await b.until(baixado(b, 'jogo.zip'), 60000, 'terminou o jogo');
  ok('Ana voltou: continua de onde parou e chega idêntico', sha(path.join(rec, 'jogo.zip')) === h2 && !pedacos().length);
  await sleep(500);
  ok('depois de reabrir, Ana lembra o que ofereceu e quem baixou', await a.eval(`[...BIG.shares.values()].some((s) => s.name === 'jogo.zip' && s.ok && s.got.ub === 'Bia')`));
} catch (err) {
  ok('sem erro no meio', false, err.message);
  for (const x of [A, B]) if (x) console.log('   ', await retrato(x.page));
} finally {
  kill(A);
  kill(B);
  await sleep(700);
  fs.rmSync(dir, { recursive: true, force: true });
}
const bad = results.filter((r) => r.startsWith('FALHOU')).length;
console.log(`\n${results.length - bad} de ${results.length} passaram`);
process.exit(bad ? 1 : 0);
