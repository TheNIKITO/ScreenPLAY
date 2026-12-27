// Gente, grupo e conversas de mentira para os testes.
export const ANA = 'AnaAnaAnaAnaAnaAnaAnaAnaAna1', BIA = 'BiaBiaBiaBiaBiaBiaBiaBiaBia1', CAR = 'CarCarCarCarCarCarCarCarCar1';
export const GID = 'grupoumgrupoumgrupo1', TXT = 'canaltextocanaltext1', SALA = 'canalsalacanalsalas1';
export const DID = `${ANA}_${BIA}`;
export const FOTO = 'data:image/png;base64,iVBORw0KGgo=';
const gente = [[ANA, 'Ana'], [BIA, 'Bia'], [CAR, 'Carla']];
export const mid = (i) => `mensagem${String(i).padStart(12, '0')}`;
export function semente({ mensagens = 120, membros = [ANA, BIA] } = {}) {
  const t0 = Date.now() - 3600e3, m = { mensagens: [] };
  for (let i = 1; i <= mensagens; i++) m.mensagens.push([`groups/${GID}/channels/${TXT}/messages/${mid(i)}`, { uid: i % 2 ? ANA : BIA, name: i % 2 ? 'Ana' : 'Bia', text: `mensagem ${i}`, at: new Date(t0 + i * 1000) }]);
  return {
    users: gente.map(([uid, nome]) => ({ uid, email: `${nome.toLowerCase()}@x.com`, pass: 'senha123', name: nome })),
    docs: [
      ...gente.flatMap(([uid, nome]) => [[`users/${uid}`, { name: nome, nameLower: nome.toLowerCase() }], [`usernames/${nome.toLowerCase()}`, { uid, name: nome }]]),
      [`groups/${GID}`, { name: 'Amigos', ownerUid: ANA, invite: 'ABCDEFGH', memberUids: membros, members: Object.fromEntries(membros.map((u) => [u, { name: gente.find((g) => g[0] === u)[1], via: u === ANA ? '' : 'ABCDEFGH' }])), createdAt: new Date(t0) }],
      ['invites/ABCDEFGH', { gid: GID }],
      [`groups/${GID}/channels/${TXT}`, { name: 'geral', type: 'text', pos: 1 }], [`groups/${GID}/channels/${SALA}`, { name: 'Sala', type: 'stream', pos: 2 }],
      [`groups/${GID}/rooms/${SALA}`, { people: [{ uid: ANA, name: 'Ana', live: true }], at: new Date(t0), by: ANA }],
      [`dms/${DID}`, { uids: [ANA, BIA], names: { [ANA]: 'Ana', [BIA]: 'Bia' }, via: GID, at: new Date(t0 + 5000), read: { [ANA]: new Date(t0 + 5000) }, last: { uid: ANA, text: 'oi Bia', at: new Date(t0 + 5000) } }],
      [`dms/${DID}/messages/${mid(1)}`, { uid: ANA, name: 'Ana', text: 'oi Bia', at: new Date(t0 + 5000) }],
      [`pings/${BIA}/items/${mid(1)}`, { from: ANA, name: 'Ana', gid: GID, cid: TXT, ch: 'geral', text: 'ei @Bia', at: new Date(t0) }],
      [`profiles/${ANA}`, { photo: FOTO, fx: 'fire' }], [`presence/${ANA}`, { on: true, at: new Date(), st: 'dnd' }],
      ...m.mensagens,
    ],
  };
}
