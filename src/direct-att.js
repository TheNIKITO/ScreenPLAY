// Arquivo grande do chat (mais de 8 MB, até 1 GB): a mensagem leva só uma "etiqueta"; o arquivo vai direto do PC
// de quem mandou (big-transfer.js). A etiqueta é um anexo comum para as regras já publicadas no Firebase
// (tamanho até 8 MB, mime até 100 letras), então não precisa colar regra nova:
//   mime = sp-direto;<tamanho em base 36>;<PC de quem mandou>;<sha256 do arquivo>
// Com o sha256 escrito na mensagem (que só o autor consegue criar), quem baixa confere que recebeu exatamente
// o arquivo que a pessoa mandou.
const RULES_MAX = 8 * 1024 * 1024;
const TAG = /^sp-direto;([0-9a-z]{1,8});([A-Za-z0-9]{16});([A-Za-z0-9_-]{43})$/;

// { name, size, peer, sha, fid } → como fica gravado na mensagem.
export function directToDb(a) {
  return {
    kind: 'file', name: a.name, size: RULES_MAX,
    mime: `sp-direto;${a.size.toString(36)};${a.peer};${a.sha}`, fid: a.fid, chunks: 1,
  };
}
// mime gravado → { size, peer, sha }, ou null se for um anexo comum.
export function directFromDb(mime) {
  const m = TAG.exec(String(mime || ''));
  if (!m) return null;
  const size = parseInt(m[1], 36);
  return size > 0 ? { size, peer: m[2], sha: m[3] } : null;
}

// Quem ainda está numa versão antiga vê este recado junto do anexo; as novas escondem.
const NOTE = /(?:^|\n)📦 Arquivo de [\d,]+ [MG]B: para baixar, feche e abra o ScreenPLAY \(ele se atualiza sozinho\)\.$/;
const label = (n) => (n < 1024 ** 3 ? `${Math.round(n / 1024 ** 2)} MB` : `${(n / 1024 ** 3).toFixed(1).replace('.', ',')} GB`);
export function addNote(text, size) {
  const note = `📦 Arquivo de ${label(size)}: para baixar, feche e abra o ScreenPLAY (ele se atualiza sozinho).`;
  if (!text) return note;
  return text.length + note.length < 2000 ? `${text}\n${note}` : text;   // legenda enorme: não corta, fica sem o recado
}
export const dropNote = (text) => String(text || '').replace(NOTE, '');
