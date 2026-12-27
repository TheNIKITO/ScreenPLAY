// Confere cada leitura e gravação com o firestore.rules DE VERDADE (o mesmo arquivo colado no console do Firebase).
// Entende só a parte da linguagem que o arquivo usa; o que não conhecer vira erro, nunca "pode".
import fs from 'node:fs';
class Erro extends Error {}
const bad = (m) => { throw new Erro(m); };
export class Dbl { constructor(v) { this.v = v; } }
export class Time { constructor(s) { this.s = s; } }
class RSet { constructor(l) { this.l = []; for (const v of l) if (!has(this.l, v)) this.l.push(v); } }
class Diff { constructor(a, b) { this.a = a; this.b = b; } }
class Caminho { constructor(s) { this.s = s; } }
const isMap = (v) => v !== null && typeof v === 'object' && Object.getPrototypeOf(v) === null;
const M = (o = {}) => Object.assign(Object.create(null), o);
export function val(v) {   // valor do Firestore -> valor das regras
  if (!v) return null;
  if (v.mapValue) return M(Object.fromEntries(Object.entries(v.mapValue.fields || {}).map(([k, x]) => [k, val(x)])));
  if (v.arrayValue) return (v.arrayValue.values || []).map(val);
  if (v.integerValue !== undefined) return Number(v.integerValue);
  if (v.doubleValue !== undefined) return new Dbl(Number(v.doubleValue));
  if (v.timestampValue) return new Time(`${v.timestampValue.seconds || 0}.${String(v.timestampValue.nanos || 0).padStart(9, '0')}`);
  for (const k of ['stringValue', 'booleanValue', 'referenceValue']) if (v[k] !== undefined) return v[k];
  return null;
}
function eq(a, b) {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return false;
  if (a instanceof Time) return b instanceof Time && a.s === b.s;
  if (a instanceof Dbl) return b instanceof Dbl && a.v === b.v;
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((x, i) => eq(x, b[i]));
  if (a instanceof RSet) return b instanceof RSet && a.l.length === b.l.length && a.l.every((x) => has(b.l, x));
  if (isMap(a) && isMap(b)) { const k = Object.keys(a); return k.length === Object.keys(b).length && k.every((x) => x in b && eq(a[x], b[x])); }
  return false;
}
const has = (l, v) => l.some((x) => eq(x, v));
const items = (v) => (Array.isArray(v) ? v : v instanceof RSet ? v.l : bad('não é lista'));

// ---------------- leitura do arquivo ----------------
function lex(src) {
  const re = /(?:\s+|\/\/[^\n]*|\/\*[\s\S]*?\*\/)|('(?:[^'\\]|\\.)*')|(\d+)|([A-Za-z_]\w*)|(&&|\|\||==|!=|<=|>=|[-+!<>=(){}[\],:;./$])/gy;
  const out = [];
  while (re.lastIndex < src.length) {
    const at = re.lastIndex, m = re.exec(src);
    if (!m) throw new Error(`regras: não entendi "${src.slice(at, at + 30)}"`);
    if (m[1]) out.push({ k: 's', v: m[1].slice(1, -1).replace(/\\(.)/g, '$1') }); else if (m[2]) out.push({ k: 'n', v: Number(m[2]) });
    else if (m[3]) out.push({ k: 'i', v: m[3] }); else if (m[4]) out.push({ k: 'p', v: m[4] });
  }
  return out;
}
class Parser {
  constructor(t) { this.t = t; this.i = 0; }
  get cur() { return this.t[this.i] || { k: 'fim', v: '' }; }
  is(v) { return this.cur.v === v && this.cur.k !== 's'; }
  eat(v) { if (!this.is(v)) return false; this.i++; return true; }
  need(v) { if (!this.eat(v)) throw new Error(`regras: esperava ${v}, veio ${this.cur.v} (${this.i})`); }
  id() { const c = this.cur; if (c.k !== 'i') throw new Error(`regras: esperava nome, veio ${c.v}`); this.i++; return c.v; }
  file() { this.id(); this.need('='); this.i++; this.need(';'); this.id(); this.id(); this.need('.'); this.id(); this.need('{'); const b = this.body(); return b; }
  body() {
    const b = { fns: {}, kids: [], allows: [] };
    while (!this.eat('}')) {
      const w = this.id();
      if (w === 'function') {
        const name = this.id(), args = []; this.need('('); while (!this.eat(')')) { args.push(this.id()); this.eat(','); }
        this.need('{'); if (this.id() !== 'return') throw new Error('regras: só sei funções com um return'); const e = this.expr(); this.need(';'); this.need('}');
        b.fns[name] = { args, e };
      } else if (w === 'match') {
        const pat = []; while (this.eat('/')) { if (this.eat('{')) { pat.push({ v: this.id() }); this.need('}'); } else pat.push({ s: this.id() }); }
        this.need('{'); b.kids.push({ pat, ...this.body() });
      } else if (w === 'allow') {
        const ops = [this.id()]; while (this.eat(',')) ops.push(this.id());
        this.need(':'); if (this.id() !== 'if') throw new Error('regras: allow sem if'); const e = this.expr(); this.need(';');
        b.allows.push({ ops: ops.flatMap((o) => ({ read: ['get', 'list'], write: ['create', 'update', 'delete'] }[o] || [o])), e });
      } else throw new Error(`regras: ${w}?`);
    }
    return b;
  }
  // Erro de um lado do || (ou do &&) não estraga se o outro lado já decide: é assim no Firestore.
  expr() { return this.or(); }
  or() { let a = this.and(); while (this.eat('||')) { const x = a, y = this.and(); a = (c) => { let e; try { if (bool(x(c))) return true; } catch (z) { if (!(z instanceof Erro)) throw z; e = z; } if (bool(y(c))) return true; if (e) throw e; return false; }; } return a; }
  and() { let a = this.cmp(); while (this.eat('&&')) { const x = a, y = this.cmp(); a = (c) => { let e; try { if (!bool(x(c))) return false; } catch (z) { if (!(z instanceof Erro)) throw z; e = z; } if (!bool(y(c))) return false; if (e) throw e; return true; }; } return a; }
  cmp() { let a = this.rel(); for (;;) { const x = a; if (this.eat('==')) { const y = this.rel(); a = (c) => eq(x(c), y(c)); } else if (this.eat('!=')) { const y = this.rel(); a = (c) => !eq(x(c), y(c)); } else return a; } }
  rel() {
    let a = this.add();
    for (;;) {
      const x = a, op = this.cur.v;
      if (this.cur.k === 'p' && ['<', '<=', '>', '>='].includes(op)) { this.i++; const y = this.add(); a = (c) => { const [p, q] = [num(x(c)), num(y(c))]; if (typeof p !== typeof q) bad('comparação de tipos diferentes'); return op === '<' ? p < q : op === '<=' ? p <= q : op === '>' ? p > q : p >= q; }; } else if (this.eat('in')) { const y = this.add(); a = (c) => { const [k, l] = [x(c), y(c)]; return isMap(l) ? typeof k === 'string' && k in l : has(items(l), k); }; } else if (this.eat('is')) { const t = this.id(); a = (c) => type(x(c), t); } else return a;
    }
  }
  add() { let a = this.un(); while (this.eat('+')) { const x = a, y = this.un(); a = (c) => { const [p, q] = [x(c), y(c)]; if (typeof p !== typeof q || !['string', 'number'].includes(typeof p)) bad('+'); return p + q; }; } return a; }
  un() { if (this.eat('!')) { const x = this.un(); return (c) => !bool(x(c)); } return this.post(); }
  post() {
    let a = this.prim();
    for (;;) {
      const x = a;
      if (this.eat('.')) {
        const f = this.id();
        if (this.eat('(')) { const args = this.list(')'); a = (c) => method(x(c), f, args.map((g) => g(c))); } else a = (c) => prop(x(c), f);
      } else if (this.eat('[')) { const k = this.expr(); this.need(']'); a = (c) => { const [o, i] = [x(c), k(c)]; if (Array.isArray(o)) return i in o ? o[i] : bad('fora da lista'); return prop(o, i); }; } else return a;
    }
  }
  list(end) { const l = []; while (!this.eat(end)) { l.push(this.expr()); if (!this.is(end)) this.need(','); } return l; }
  prim() {
    const c = this.cur;
    if (c.k === 's' || c.k === 'n') { this.i++; return () => c.v; }
    if (this.eat('(')) { const e = this.expr(); this.need(')'); return e; }
    if (this.eat('[')) { const l = this.list(']'); return (x) => l.map((g) => g(x)); }
    if (this.eat('{')) { this.need('}'); return () => M(); }
    if (this.is('/')) {
      const seg = [];
      while (this.eat('/')) { if (this.eat('$')) { this.need('('); seg.push(this.expr()); this.need(')'); } else { const n = this.id(); seg.push(() => n); } }
      return (x) => new Caminho(seg.map((g) => { const s = g(x); return typeof s === 'string' ? s : bad('caminho com valor que não é texto'); }).join('/'));
    }
    const name = this.id();
    if (name === 'true' || name === 'false') return () => name === 'true';
    if (name === 'null') return () => null;
    if (this.eat('(')) { const args = this.list(')'); return (x) => x.call(name, args.map((g) => g(x))); }
    return (x) => x.look(name);
  }
}
const bool = (v) => (typeof v === 'boolean' ? v : bad('não é verdadeiro/falso'));
const num = (v) => (v instanceof Dbl ? v.v : v instanceof Time ? v.s : typeof v === 'number' || typeof v === 'string' ? v : bad('não dá para comparar'));
const type = (v, t) => ({ string: typeof v === 'string', int: typeof v === 'number', float: v instanceof Dbl, number: typeof v === 'number' || v instanceof Dbl, bool: typeof v === 'boolean', list: Array.isArray(v), map: isMap(v), timestamp: v instanceof Time }[t] ?? bad(`tipo ${t}`));
const prop = (o, k) => (isMap(o) && typeof k === 'string' && k in o ? o[k] : bad(`sem ${k}`));
function method(o, f, a) {
  if (typeof o === 'string') {
    if (f === 'size') return [...o].length;
    if (f === 'lower') return o.toLowerCase();
    if (f === 'matches') return new RegExp(`^(?:${a[0]})$`, 's').test(o);
  } else if (Array.isArray(o) || o instanceof RSet) {
    const l = items(o);
    if (f === 'size') return l.length;
    if (f === 'toSet') return new RSet(l);
    if (f === 'hasOnly') return l.every((x) => has(items(a[0]), x));
    if (f === 'hasAll') return items(a[0]).every((x) => has(l, x));
    if (f === 'difference' && o instanceof RSet) return new RSet(l.filter((x) => !has(items(a[0]), x)));
  } else if (isMap(o)) {
    if (f === 'size') return Object.keys(o).length;
    if (f === 'keys') return Object.keys(o);
    if (f === 'get') return a[0] in o ? o[a[0]] : a[1];
    if (f === 'diff') return isMap(a[0]) ? new Diff(o, a[0]) : bad('diff');
  } else if (o instanceof Diff && f === 'affectedKeys') return new RSet([...new Set([...Object.keys(o.a), ...Object.keys(o.b)])].filter((k) => !(k in o.a && k in o.b && eq(o.a[k], o.b[k]))));
  return bad(`${f}() não existe aqui`);
}

// ---------------- conferir ----------------
export function regras(file) {
  const root = new Parser(lex(fs.readFileSync(file, 'utf8'))).file();
  // op: get|list|create|update|delete. before/after: caminho curto -> campos (já no formato das regras) ou undefined.
  return function pode(op, path, { uid, time, old, now, before, after, usados }) {
    const segs = ['databases', '(default)', 'documents', ...path.split('/')];
    const ler = (from) => ([p]) => {
      if (!(p instanceof Caminho)) bad('get');
      const s = p.s.split('/').slice(3).join('/');
      usados?.add(s);
      const d = from(s);
      return d ? M({ data: d }) : null;
    };
    const base = {
      request: M({ auth: uid ? M({ uid }) : null, time, resource: now ? M({ data: now }) : null }), resource: old ? M({ data: old }) : null,
    };
    const mk = (parent, node, vars) => {
      const c = {
        look: (n) => (n in vars ? vars[n] : parent ? parent.look(n) : n in base ? base[n] : bad(`${n}?`)),
        call(n, args) {
          if (n in node.fns) { const f = node.fns[n]; const inner = { look: (k) => { const i = f.args.indexOf(k); return i >= 0 ? args[i] : c.look(k); }, call: c.call }; return f.e(inner); }
          if (parent) return parent.call(n, args);
          return n === 'get' ? ler(before)(args) : n === 'getAfter' ? ler(after)(args) : bad(`${n}()?`);
        },
      };
      return c;
    };
    const walk = (node, rest, ctx) => {
      for (const k of node.kids) {
        if (k.pat.length > rest.length) continue;
        const vars = Object.create(null); let ok = true;
        k.pat.forEach((p, i) => { if (p.v) vars[p.v] = rest[i]; else if (p.s !== rest[i]) ok = false; });
        if (!ok) continue;
        const c = mk(ctx, k, vars), left = rest.slice(k.pat.length);
        if (left.length) { if (walk(k, left, c)) return true; continue; }
        for (const a of k.allows) if (a.ops.includes(op)) { try { if (a.e(c) === true) return true; } catch (e) { if (!(e instanceof Erro)) throw e; } }
      }
      return false;
    };
    return walk(root, segs, mk(null, root, Object.create(null)));
  };
}
