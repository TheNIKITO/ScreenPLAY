// A mesma porta entre as duas versões: credencial falsa, conta de fora e quem cai sem avisar. uso: 12-porta-electron rust|electron (quem cuida da sala)
import { Quarto, electron, ok, testa, sala, sleep } from './kit.mjs';
import { execSync } from 'node:child_process';
const NEGADO = 'Não consegui confirmar sua conta. Saia da conta e entre de novo.';
const casos = {
  async rust() {
    const s = sala(), bia = new Quarto(s, 'ub', 'Bia', { SP_VAZIA: '1', SP_GRUPO: 'ua,ub' }), ana = await electron('Ana', 'ua', s, 9620);
    await ana.ev(`(() => { window.__id = SPAuth.idToken; SPAuth.idToken = async () => 'lixo'; window.__t = []; const v = window.toast; new MutationObserver(() => { const t = document.body.innerText; if (t.includes('Não consegui confirmar')) window.__t.push(1); }).observe(document.body, { subtree: true, childList: true, characterData: true }); joinStream('gteste', { id: '${s}', name: 'Sala' }); return true; })()`);
    await ana.ate('window.__t.length > 0 && !S.entered', 20000, 'recusada'); ok('sala do Rust recusa o Electron com credencial falsa', bia.gente().join() === 'Bia' && !bia.avisos().length, bia.gente());
    await ana.ev('SPAuth.idToken = window.__id; true'); await sleep(500); await ana.entra(); await bia.ate((x) => x.gente.length === 2, 5000); ok('com a credencial certa entra', bia.gente().join() === 'Bia,Ana', bia.gente());
    const t0 = Date.now(); execSync(`taskkill /PID ${ana.a.proc.pid} /T /F`, { stdio: 'ignore' }); await bia.ate((x) => x.gente.length === 1, 30000, 'tirou a Ana'); ok('Electron que some sem avisar sai da lista', bia.avisos().at(-1) === 'Ana saiu da sala', `${((Date.now() - t0) / 1000).toFixed(1)} s`);
  },
  async electron() {
    const s = sala(), ana = await electron('Ana', 'ua', s, 9620); await ana.ev(`SPAuth.groups.isMember = async (g, u) => ['ua', 'ub'].includes(u); true`); await ana.entra(); await ana.ate('S.room && S.view.size === 1', 20000, 'Ana criou a sala');
    const fora = async (nome, uid, cred, rot) => { const q = new Quarto(s, uid, nome, cred ? { SP_CREDENCIAL: cred } : {}); const t = await q.ate((_, z) => z.ev.some((e) => e.ev === 'fim'), 25000, 'recusado'); ok(rot, q.ev.find((e) => e.ev === 'fim').motivo === NEGADO, `${t} ms`); q.mata(); };
    await Promise.all([fora('Zeca', 'ux', 'lixo', 'sala do Electron recusa credencial falsa do Rust'), fora('Yuri', 'uy', '', 'sala do Electron recusa conta de fora do grupo')]);
    const bia = new Quarto(s, 'ub', 'Bia'); await bia.ate((x) => x.dentro && x.gente.length === 2, 25000); ok('a certa entra e a sala só tem as duas', await ana.gente() === 'Ana,Bia', await ana.gente());
    const t0 = Date.now(); bia.cmd('morre'); await ana.ate('S.view.size === 1', 30000, 'Ana tirou a Bia'); ok('Rust que some sem avisar sai da lista', true, `${((Date.now() - t0) / 1000).toFixed(1)} s`);
  },
};
await testa('porta entre versões', casos[process.argv[2] || 'rust'], 75000);
