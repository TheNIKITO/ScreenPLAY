// Arquivos grandes (8 MB a 1 GB) direto de um PC para o outro: o app em Rust com ele mesmo e com a versão atual (2.1.0).
// uso: node testes/grandes.mjs <rr|extra|rele|ra|ar|muda|gb|junto> [n=<0..4>: portas próprias, 9650 a 9699] [log]
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { here, servidor } from './roda.mjs';
import { Janela, espera } from './janela.mjs';
import { abre, kill, token } from './atual.mjs';
const T = await import('../../tools/teste/arquivos.mjs');
const { directFromDb, dropNote } = await import('../../src/direct-att.js');
const { MB, cria, sha } = T;
const parte = process.argv[2] || 'rr', n = Number((process.argv.find((x) => x.startsWith('n=')) || 'n=0').slice(2)), log = process.argv.includes('log');
const base = 9650 + n * 10, [A, D, P1, P2, P3, E, R] = [0, 1, 2, 3, 4, 5, 6].map((i) => base + i);
const raiz = fs.mkdtempSync(path.join(os.tmpdir(), 'sp-grande-')), CANAL = 'groups/gteste/channels/txt-teste';
const pasta = (q) => { const d = path.join(raiz, q); fs.mkdirSync(d, { recursive: true }); return d; };
let srv, ajuda, falhas = 0; const janelas = new Set(); let atual = null;
const ok = (nome, x, extra = '') => { if (!x) falhas++; console.log(`${x ? 'ok   ' : 'FALHA'} ${nome}${extra ? ` — ${extra}` : ''}`); return x; };
const passo = async (nome, f) => { try { const x = await f(); ok(nome, true, typeof x === 'string' ? x : ''); return x; } catch (e) { ok(nome, false, log ? e.stack : e.message); for (const j of janelas) if (j.saiu === undefined) console.log('    ', j.nome, JSON.stringify(await j.arq().catch((e) => e.message))); if (atual) console.log('     atual', await T.retrato(atual.page)); throw e; } };
const fim = async () => { for (const j of janelas) j.fecha(); if (atual) kill(atual); srv?.kill(); ajuda?.kill(); await espera(700); for (let i = 0; i < 5; i++) { try { fs.rmSync(raiz, { recursive: true, force: true }); break; } catch { await espera(500); } } };
setTimeout(async () => { console.log('PRAZO'); await fim(); process.exit(1); }, 175000).unref();
const ate = async (f, ms, oque) => { const t = Date.now() + ms; for (;;) { const x = await f(); if (x) return x; if (Date.now() > t) throw new Error(`não aconteceu a tempo: ${oque}`); await espera(60); } };
const dec = (v) => ('stringValue' in v ? v.stringValue : 'integerValue' in v ? Number(v.integerValue) : 'mapValue' in v ? Object.fromEntries(Object.entries(v.mapValue.fields || {}).map(([k, x]) => [k, dec(x)])) : v.timestampValue ?? v.booleanValue ?? null);
const mensagens = async (em = CANAL) => (await srv.pede(`inteiros?em=${encodeURIComponent(`${em}/messages/`)}`)).map((d) => ({ id: d.caminho.split('/').pop(), ...dec({ mapValue: { fields: d.fields } }) }));
const nomes = { ua: 'Ana', ub: 'Bia', uc: 'Carla' };
async function rust(uid, porta, env = {}) {
  const dados = pasta(`dados-${uid}`), lista = path.join(raiz, `lista-${uid}.txt`);
  if (parte === 'junto') fs.writeFileSync(path.join(dados, 'ajustes.json'), JSON.stringify({ qualidade: '1080-60', 'som.pc': false }));
  const j = await Janela.abre({ porta, contas: A, banco: D, dados, conta: `${uid}@teste.com`, env: { SP_ANEXOS: lista, ...env }, log: log ? nomes[uid] : null });
  Object.assign(j, {
    nome: nomes[uid], dados, arq: () => j.pede({ cmd: 'arquivos' }),
    async manda(arqs) { fs.writeFileSync(lista, arqs.join('\n')); await j.clica(/^Enviar imagem ou arquivo/); await j.ate('Tirar'); const antes = (await mensagens()).length; await j.tecla(0x0D); await ate(async () => (await mensagens()).length >= antes + arqs.length, 60000, 'mandar'); },
    // o cartão pelo nome do arquivo: texto de estado e onde clicar
    async cartao(nome) { const d = await j.pede({ cmd: 'dump' }), c = d.filter((x) => x[0] === nome && x[3] > 200).at(-1); if (!c) return null; const dentro = d.filter((x) => x[0] !== nome && x[1] >= c[1] && x[1] < c[1] + c[3] && x[2] >= c[2] - 1 && x[2] < c[2] + c[4]); const b = dentro.find((x) => /^(Baixar|Cancelar|Tentar de novo|Abrir pasta)$/.test(x[0])); return { botao: b?.[0] || '', b, altura: c[4] }; },
    async aperta(nome, qual) { const c = await ate(async () => { const c = await j.cartao(nome); return c?.botao === qual && c; }, 15000, `botão ${qual} em ${nome} (${JSON.stringify(await j.cartao(nome))})`); await j.pede({ cmd: 'click', x: c.b[1] + c.b[3] / 2, y: c.b[2] + c.b[4] / 2 }); },
    baixa: (nome) => j.aperta(nome, 'Baixar'),
    down: async (nome) => (await j.arq()).baixando.find((d) => d.nome === nome),
    pronto: (nome, ms = 60000) => ate(async () => { const d = await j.down(nome); if (d?.estado === 'Error') throw new Error(`erro: ${d.porque}`); return d?.estado === 'Done' && d; }, ms, `${nome} baixado`),
    texto: async (re, ms = 8000) => { await j.ate(re, ms); return (await j.nomes()).find((x) => re.test(x)); },
  });
  janelas.add(j); return j;
}
const mata = async (j) => { j.fecha(); janelas.delete(j); await espera(400); };
const arquivo = (nome, mb) => { const p = path.join(pasta('origem'), nome); return [p, cria(p, Math.round(mb * MB))]; };
const confere = async (j, nome, h, ms) => { const t = Date.now(), d = await j.pronto(nome, ms); if (sha(d.caminho) !== h) throw new Error('chegou diferente'); if (fs.readdirSync(j.dados).some((f) => f.endsWith('.baixando'))) throw new Error('sobrou pedaço'); return `${((Date.now() - t) / 1000).toFixed(1)} s, sha256 igual`; };
const veloc = (d) => `${Math.round(d.vel * 8 / 1e6)} Mbps`;

const tudo = async () => {
  srv = await servidor(A, D);
  if (parte === 'rele') { ajuda = spawn(process.execPath, [path.join(here, 'apoio', 'rele.mjs'), String(R)], { stdio: ['ignore', 'pipe', 'inherit'] }); await new Promise((k) => ajuda.stdout.once('data', k)); }
  const env = parte === 'rele' ? { SP_RELE: `http://127.0.0.1:${R}/`, SP_SO_RELE: '1' } : {};
  await srv.pede('semente', {
    users: Object.entries(nomes).map(([uid, name]) => ({ uid, name, email: `${uid}@teste.com`, pass: 'segredo1' })),
    docs: [...Object.entries(nomes).flatMap(([u, name]) => [[`users/${u}`, { name, nameLower: name.toLowerCase() }], [`usernames/${name.toLowerCase()}`, { uid: u, name }]]),
      ['groups/gteste', { name: 'Teste', photo: '', ownerUid: 'ua', invite: 'ABCDEFGH', memberUids: ['ua', 'ub'], members: { ua: { name: 'Ana', via: '' }, ub: { name: 'Bia', via: '' } }, createdAt: { $ms: Date.now() } }],
      [CANAL, { name: 'geral', type: 'text', pos: 1 }], ['groups/gteste/channels/sala', { name: 'Sala', type: 'stream', pos: 2 }]],
  });
  if (['rr', 'extra', 'rele', 'gb', 'junto'].includes(parte)) {
    let [a, b] = await Promise.all([rust('ua', P1, parte === 'junto' ? { SP_MEXE: '1' } : env), rust('ub', P2, parte === 'junto' ? { SP_FILA: '1' } : env)]);
    await Promise.all([a.ate(/^Enviar imagem/), b.ate(/^Enviar imagem/)]);
    if (parte === 'rr' || parte === 'rele') {
      const [p, h] = arquivo('música.wav', parte === 'rele' ? 12 : 40.3);
      await passo('manda', async () => { await a.manda([p]); const m = (await mensagens()).at(-1); if (!/^sp-direto;/.test(m.att.mime) || !T.cabeNasRegras(m.att, m.text)) throw new Error(JSON.stringify(m)); return `${m.text} · ${m.att.mime.length} letras na etiqueta`; });
      await passo('quem mandou vê o aviso', () => a.texto(/vai direto do seu PC\. Deixe o ScreenPLAY aberto/));
      await passo('quem recebe vê o cartão', () => b.texto(/direto do PC de Ana$/));
      await passo('baixa', async () => { await b.baixa('música.wav'); if (process.env.FOTOS) { await ate(async () => (await b.down('música.wav'))?.tem > 8 * MB, 5000, 'foto').catch(() => {}); await b.foto(path.join(process.env.FOTOS, 'baixando.png')); } return confere(b, 'música.wav', h); });
      await passo('avisos dos dois lados', async () => { await b.texto(/^“música.wav” baixado — clique/); await a.texto(/^Bia baixou “música.wav”\.$/); return a.texto(/baixado por Bia$/); });
      await passo('nada fica aberto depois', () => ate(async () => (await a.arq()).ligacoes === 0 && !(await a.arq()).mandando.length, 5000, 'fechar'));
      if (parte === 'rele') { const c = await (await fetch(`http://127.0.0.1:${R}/conta`)).json(); ok('passou pelo servidor de ajuda', c.ida + c.volta > 12e6, JSON.stringify(c)); }
      else {
        const [p2, h2] = arquivo('jogo.zip', 300);
        await passo('manda 300 MB', () => a.manda([p2]));
        await passo('quem baixa cai no meio e continua', async () => {
          await b.baixa('jogo.zip'); await ate(async () => (await b.down('jogo.zip'))?.tem > 60 * MB, 30000, '60 MB'); const v = await b.down('jogo.zip');
          await espera(2100); const antes = (await b.down('jogo.zip')).tem; await mata(b); if (antes >= 300 * MB) throw new Error('acabou antes de cair'); b = await rust('ub', P3, env); const d = await ate(() => b.down('jogo.zip'), 5000, 'lembrar'); if (d.tem < 40 * MB) throw new Error(`só lembrou ${d.tem}`);
          return `${veloc(v)}; lembrou ${Math.round(d.tem / MB)} de ${Math.round(antes / MB)} MB; ${await confere(b, 'jogo.zip', h2)}`;
        });
      }
    }
    if (parte === 'extra') {
      const [p, h] = arquivo('a.bin', 260);
      await a.manda([p]);
      await passo('quem manda fecha no meio: espera e continua sozinho', async () => {
        await b.baixa('a.bin'); await ate(async () => (await b.down('a.bin'))?.tem > 50 * MB, 30000, '50 MB'); await mata(a);
        const t = await b.texto(/Continua sozinho|Continuando de onde parou/, 25000); await espera(1500); a = await rust('ua', P1, env); return `“${t}” → ${await confere(b, 'a.bin', h, 40000)}`;
      });
      const [q, hq] = arquivo('b.bin', 30);
      await a.manda([q]);
      await passo('cancelar apaga o pedaço e dá para baixar de novo', async () => { await b.baixa('b.bin'); await ate(async () => (await b.arq()).baixando.some((d) => d.nome === 'b.bin'), 5000, 'começou'); const c = await b.cartao('b.bin'); if (c.botao === 'Cancelar') await b.aperta('b.bin', 'Cancelar'); await espera(800); const sobra = fs.readdirSync(b.dados).filter((f) => f.startsWith('b.bin')); if (c.botao === 'Cancelar') { if (sobra.length) throw new Error(sobra.join()); await b.baixa('b.bin'); } return `${c.botao}; ${await confere(b, 'b.bin', hq)}`; });
      const [m] = arquivo('c.bin', 20);
      await a.manda([m]);
      await passo('arquivo alterado é recusado', async () => { fs.appendFileSync(m, 'x'); await b.baixa('c.bin'); const t = await b.texto(/O arquivo mudou no PC de Ana/); await a.texto(/^Você moveu, mudou ou apagou este arquivo/); if (fs.existsSync(path.join(b.dados, 'c.bin')) || fs.existsSync(path.join(b.dados, 'c.bin.baixando'))) throw new Error('deixou sobra'); return t; });
      const [g] = arquivo('d.bin', 20);
      await a.manda([g]);
      await passo('arquivo apagado do PC', async () => { fs.rmSync(g); await b.baixa('d.bin'); return b.texto(/O arquivo não está mais no PC de Ana/); });
      const [x] = arquivo('e.bin', 20);
      await a.manda([x]);
      await passo('conta de fora do grupo é recusada', async () => {
        const msg = (await mensagens()).find((y) => y.att?.name === 'e.bin'), did = 'ua_uc';   // a Carla recebe a mesma etiqueta numa conversa privada, sem ser do grupo
        await srv.pede('semente', { docs: [[`dms/${did}`, { uids: ['ua', 'uc'], names: { ua: 'Ana', uc: 'Carla' }, via: 'gteste', at: { $ms: Date.now() }, read: {}, last: { uid: 'ua', text: 'oi', at: { $ms: Date.now() } } }], [`dms/${did}/messages/roubo0000001`, { uid: 'ua', name: 'Ana', text: '', att: msg.att, at: { $ms: Date.now() } }]] });
        const c = await rust('uc', P3, env); await c.ate(/Ana/); if (!(await c.cartao('e.bin'))) await c.clica(/^(Ana|.*Ana.*)$/); await c.baixa('e.bin'); const t = await c.texto(/não confirmou que você é desta conversa/); if (fs.existsSync(path.join(c.dados, 'e.bin'))) throw new Error('baixou!'); await mata(c); return t;
      });
      await passo('apagou a mensagem: para de oferecer', async () => {
        const antes = (await a.arq()).ofereco.length, l = (await a.pede({ cmd: 'dump' })).filter((y) => y[0] === 'e.bin').at(-1);
        await a.pede({ cmd: 'move', x: l[1] + 5, y: l[2] + 5 }); const k = (await a.nomes()).find((y) => /^Apagar mensagem/.test(y)); if (!k) throw new Error('sem botão'); await a.clica(k); await a.clica('Apagar'); await ate(async () => (await a.arq()).ofereco.length === antes - 1, 6000, 'parar');
      });
      await passo('fechar no meio pergunta antes', async () => {
        const [z] = arquivo('f.bin', 200); await a.manda([z]); await b.baixa('f.bin'); await ate(async () => (await b.down('f.bin'))?.estado === 'Running', 10000, 'baixando');
        await b.clica(/^Fechar$/); await b.ate('Fechar mesmo assim', 3000); await b.clica('Cancelar'); await espera(300); if (b.saiu !== undefined) throw new Error('fechou'); await b.clica(/^Fechar$/); await b.clica('Fechar mesmo assim'); await ate(() => b.saiu !== undefined, 5000, 'fechar'); return 'cancelar mantém aberto; confirmar fecha';
      });
    }
    if (parte === 'gb') {
      const [p, h] = arquivo('filme.mkv', 1024); const t0 = Date.now();
      await passo('prepara 1 GB', async () => { await a.manda([p]); return `${((Date.now() - t0) / 1000).toFixed(1)} s`; });
      await passo('1 GB chega igual', async () => { const t = Date.now(); let pico = 0; await b.baixa('filme.mkv'); await ate(async () => { const d = await b.down('filme.mkv'); if (d) pico = Math.max(pico, d.vel); return ['Checking', 'Done', 'Error'].includes(d?.estado); }, 140000, 'terminar'); const s = (Date.now() - t) / 1000; return `${s.toFixed(1)} s (média ${Math.round(1024 * 8.39 / s)} Mbps, pico ${Math.round(pico * 8 / 1e6)} Mbps); ${await confere(b, 'filme.mkv', h, 30000)}`; });
    }
    if (parte === 'junto') {   // kbps=N: internet de mentira de quem baixa, dividida entre a imagem e o arquivo
      const kbps = Number((process.argv.find((x) => x.startsWith('kbps=')) || 'kbps=0').slice(5));
      const [p, h] = arquivo('grande.bin', kbps ? 60 : 150); await a.manda([p]);
      await a.entra(); await b.entra(); await a.transmite(); await b.assiste(); if (kbps) await b.pede({ cmd: 'rede', kbps, fila: 200 }); await espera(kbps ? 15000 : 6000);
      const olha = async () => (await b.sala()).vendo[0].telas[0], mede = async (s) => { const x = await olha(), t = Date.now(); await espera(s * 1000); const y = await olha(), d = (Date.now() - t) / 1000; return { q: (y.abertos - x.abertos) / d, mbps: (y.mbytes - x.mbytes) * 8 / d }; };
      const sem = await mede(8), m = (x) => `${x.q.toFixed(1)} quadros/s, ${x.mbps.toFixed(1)} Mbps`;
      await b.clica('geral'); await b.baixa('grande.bin'); await ate(async () => (await b.down('grande.bin'))?.estado === 'Running', 10000, 'baixando');
      const juntos = []; for (let i = 0; i < 4; i++) { const x = await mede(6); juntos.push(x); console.log(`       ${m(x)} · arquivo ${veloc(await b.down('grande.bin'))} · ${JSON.stringify((await a.arq()).ceder)}`); }
      const q = juntos.reduce((s, x) => s + x.q, 0) / 4; ok('a imagem não perde quadros com o arquivo junto', q > sem.q * 0.95, `sem arquivo ${m(sem)}; com arquivo ${q.toFixed(1)} quadros/s`);
      await passo('o cartão explica a demora', () => b.texto(/devagar porque Ana está transmitindo/));
      if (!kbps) { await a.clica('Parar transmissão'); await passo('parou a transmissão: o arquivo acelera e chega', () => confere(b, 'grande.bin', h, 60000)); }
    }
  } else {
    const ficha = await token(A, 'ub@teste.com'); process.env.TAV_SAVE_DIR = pasta('recebidos'); T.zera(`gr${n}g`);
    let r; [r, atual] = await Promise.all([rust('ua', P1), abre({ perfil: `gr${n}`, porta: E, uid: 'ub', nick: 'Bia', sala: 'x', ficha })]);
    const pg = atual.page; await T.conversa(pg); await r.ate(/^Enviar imagem/);
    if (parte === 'ra') {
      const leva = async () => { for (const m of (await mensagens()).filter((x) => x.uid === 'ua')) await pg.eval(`(() => { const m = ${JSON.stringify({ id: m.id, uid: m.uid, name: m.name, text: dropNote(m.text), att: { kind: 'direct', name: m.att.name, fid: m.att.fid, chunks: 1, ...directFromDb(m.att.mime) }, r: {}, at: Date.now(), pending: false })}; if (!(__msgs['txt-teste'] || []).some((x) => x.id === m.id)) __poe('txt-teste', m); return true; })()`); };
      const [p, h] = arquivo('do rust.bin', 45.7), [p2, h2] = arquivo('maior.bin', 300);
      await passo('o Rust manda, a 2.1.0 baixa', async () => { await r.manda([p]); await leva(); const t = Date.now(); await T.clica(pg, 'do rust.bin'); await pg.until(T.baixado(pg, 'do rust.bin'), 40000, 'baixado'); if (sha(path.join(process.env.TAV_SAVE_DIR, 'do rust.bin')) !== h) throw new Error('diferente'); return `${((Date.now() - t) / 1000).toFixed(1)} s, sha256 igual`; });
      await passo('o Rust fica sabendo', () => r.texto(/^Bia baixou “do rust.bin”\.$/));
      await passo('queda do Rust no meio: a 2.1.0 continua', async () => { await r.manda([p2]); await leva(); const t = Date.now(); await T.clica(pg, 'maior.bin'); await pg.until(`[...BIG.downs.values()].some((d) => d.name === 'maior.bin' && d.got > ${80 * MB})`, 40000, '80 MB'); const v = 80 * 8.39 / ((Date.now() - t) / 1000); await mata(r); await espera(1500); r = await rust('ua', P1); await pg.until(T.baixado(pg, 'maior.bin'), 60000, 'terminou'); if (sha(path.join(process.env.TAV_SAVE_DIR, 'maior.bin')) !== h2) throw new Error('diferente'); return `~${Math.round(v)} Mbps, sha256 igual`; });
    } else {
      const [p, h] = arquivo('da atual.bin', 45.7), [p2, h2] = arquivo('maior.bin', 300);
      const leva = async () => { const { gravadas } = await T.leva(pg, null); for (const g of gravadas) await srv.pede('semente', { docs: [[`${CANAL}/messages/m${Date.now()}00000`, { uid: 'ub', name: 'Bia', text: g.text, att: g.att, at: { $ms: Date.now() } }]] }); };
      const manda = async (q) => { await T.anexa(pg, [q]); await pg.until('tray.length === 1', 8000, 'bandeja'); await pg.eval('sendChat(); true'); await pg.until('!sendingChat && !tray.length', 60000, 'mandou'); await leva(); };
      await passo('a 2.1.0 manda, o Rust baixa', async () => { await manda(p); await r.baixa('da atual.bin'); return confere(r, 'da atual.bin', h); });
      await passo('a 2.1.0 fica sabendo', async () => { await pg.until(`document.body.textContent.includes('Ana baixou “da atual.bin”')`, 5000); });
      if (parte === 'muda') return await passo('trocou a 2.1.0 pela versão em Rust: continua oferecendo', async () => {
        const de = path.join(os.tmpdir(), `screenplay-gr${n}g`, 'big-files.json'); await espera(2500); kill(atual); atual = null; await espera(1500);
        fs.copyFileSync(de, path.join(pasta('dados-ub'), 'big-files.json')); const b = await rust('ub', P2); fs.rmSync(path.join(r.dados, 'da atual.bin')); r.fecha(); janelas.delete(r); await espera(400); r = await rust('ua', P3);
        await b.ate('da atual.bin'); await r.baixa('da atual.bin'); return `${await b.texto(/baixado por Ana/)}; ${await confere(r, 'da atual.bin', h)}`; });
      await passo('queda do Rust no meio e retomada', async () => { await manda(p2); await r.baixa('maior.bin'); await ate(async () => (await r.down('maior.bin'))?.tem > 60 * MB, 40000, '60 MB'); const v = await r.down('maior.bin'); await espera(2100); await mata(r); r = await rust('ua', P2); return `${veloc(v)}; ${await confere(r, 'maior.bin', h2)}`; });
    }
  }
};
try { await tudo(); } catch (e) { if (!falhas) ok('teste', false, e.stack); }
console.log('falhas', falhas); await fim(); process.exit(falhas ? 1 : 0);
