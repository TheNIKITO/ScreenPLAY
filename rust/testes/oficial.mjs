// A biblioteca oficial do Firebase com o MESMO código da versão em Electron (src/auth-entry.js), rodando no Node:
// serve de referência e de "amigo" nos testes. Só fala com o servidor de mentira.
import { createRequire } from 'node:module';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url);
let root = path.dirname(fileURLToPath(import.meta.url));   // sobe até achar o projeto
while (!fs.existsSync(path.join(root, 'src', 'auth-entry.js'))) root = path.dirname(root);
let n = 0;
export async function abre(authPort, dbPort) {
  const out = path.join(os.tmpdir(), `sp-oficial-${process.pid}-${n++}.cjs`);
  await require('esbuild').build({
    entryPoints: [path.join(root, 'src', 'auth-entry.js')], bundle: true, platform: 'node', format: 'cjs', outfile: out, logLevel: 'error',
    plugins: [{ name: 'node', setup(b) { b.onLoad({ filter: /auth-entry\.js$/ }, (a) => ({ contents: fs.readFileSync(a.path, 'utf8').replace('window.SPAuth =', 'module.exports ='), loader: 'js', resolveDir: path.dirname(a.path) })); } }],
  });
  const warn = console.warn; console.warn = () => {};
  const SP = require(out); fs.unlinkSync(out);
  await SP.init({ emulator: `127.0.0.1:${authPort}:${dbPort}` });
  console.warn = warn;
  return SP;
}
export const uma = (liga) => new Promise((ok, erro) => { let para; let feito = false; para = liga((v) => { feito = true; ok(v); if (para) para(); }, erro); if (feito) para(); });
