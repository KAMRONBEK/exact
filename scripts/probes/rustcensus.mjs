// LLP 1172.019 §2: what the seam ratchets count outside the Swift census (`seamcensus.mjs`): the
// runner's public receipt-returning methods and Apple's C ABI exports.
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { slashRelative } from '../paths.mjs';
import { swiftStringValue, swiftTokens } from './seamcensus.mjs';

const ROOT = resolve(import.meta.dir, '../..');

// A lexical census, not a Rust compiler: count the union of cfg branches and macro
// definitions, without expanding a macro once for every app that invokes it.
function tokens(source) {
  const out = [];
  let i = 0, line = 1;
  function consume(end, value) {
    if (value !== undefined) out.push({ value, at: i, end, line });
    line += source.slice(i, end).split('\n').length - 1;
    i = end;
  }
  while (i < source.length) {
    if (/\s/.test(source[i])) { consume(i + 1); continue; }
    if (source.startsWith('//', i)) {
      const end = source.indexOf('\n', i);
      consume(end < 0 ? source.length : end); continue;
    }
    if (source.startsWith('/*', i)) {
      let end = i + 2, depth = 1;
      while (end < source.length && depth) {
        if (source.startsWith('/*', end)) { depth++; end += 2; }
        else if (source.startsWith('*/', end)) { depth--; end += 2; }
        else end++;
      }
      if (depth) throw new Error(`unterminated comment at line ${line}`);
      consume(end); continue;
    }
    const raw = /^(?:b|c)?r(#{0,255})"/.exec(source.slice(i));
    if (raw) {
      const close = `"${raw[1]}`, end = source.indexOf(close, i + raw[0].length);
      if (end < 0) throw new Error(`unterminated raw string at line ${line}`);
      consume(end + close.length, '<literal>'); continue;
    }
    const literal = /^(?:b|c)?"|^(?:b)?'(?:\\u\{[0-9a-fA-F]+\}|\\.|[^'\\\n])'/.exec(source.slice(i));
    if (literal) {
      if (!literal[0].endsWith('"')) { consume(i + literal[0].length, '<literal>'); continue; }
      let end = i + literal[0].length;
      while (end < source.length && source[end] !== '"') end += source[end] === '\\' ? 2 : 1;
      if (end >= source.length) throw new Error(`unterminated string at line ${line}`);
      const value = source.slice(i + literal[0].length, end);
      consume(end + 1, ['C', 'C-unwind', 'system'].includes(value) ? `"${value}"` : '<literal>');
      continue;
    }
    const word = /^(?:r#)?[A-Za-z_][A-Za-z_0-9]*|^\d+|^(?:->|::|\+=|-=|\*=|\/=|==|!=|=>)/.exec(source.slice(i));
    consume(i + (word?.[0].length ?? 1), word?.[0].replace(/^r#/, '') ?? source[i]);
  }
  return out;
}

function pairs(t) {
  const stack = [], paired = new Map(), close = { ')': '(', ']': '[', '}': '{' };
  for (let i = 0; i < t.length; i++) {
    const v = t[i].value;
    if (['(', '[', '{'].includes(v)) stack.push(i);
    else if (Object.hasOwn(close, v)) {
      const open = stack.pop();
      if (t[open]?.value !== close[v]) throw new Error(`unbalanced ${v} at line ${t[i].line}`);
      paired.set(open, i);
    }
  }
  if (stack.length) throw new Error('unclosed Rust delimiter');
  return paired;
}

export function rustFunctions(file, source) {
  if (/(?:^|\/)(?:tests?|[^/]*_tests)(?:\/|\.rs$)/.test(file)) return { functions: [], t: [], macros: [] };
  const t = tokens(source), paired = pairs(t), ignored = [], impls = [], functions = [], macros = [];
  const words = (a, b) => t.slice(a, b).map(t => t.value).join(' ');
  function generics(at) {
    if (t[at]?.value !== '<') return at;
    let depth = 0;
    do {
      if (t[at].value === '<') depth++;
      if (t[at].value === '>') depth--;
      at++;
    } while (at < t.length && depth);
    return at;
  }
  for (let i = 0; i < t.length; i++) {
    if (t[i].value === 'macro_rules' && t[i + 1]?.value === '!' && t[i + 3]?.value === '{') {
      macros.push({ name: t[i + 2].value, start: i + 3, end: paired.get(i + 3) });
    }
    if (words(i, i + 7) === '# [ cfg ( test ) ]') {
      let end = i + 7;
      while (end < t.length && ![';', '{', ',', '}'].includes(t[end].value)) {
        if (['(', '['].includes(t[end].value)) end = paired.get(end);
        end++;
      }
      ignored.push([i, paired.get(end) ?? end]);
    }
    if (t[i].value === 'impl') {
      let end = i + 1;
      while (end < t.length && !['{', ';'].includes(t[end].value)) end++;
      if (t[end]?.value !== '{') continue;
      let head = words(generics(i + 1), end).split(' where ')[0];
      if (head.includes(' for ')) head = head.split(' for ').at(-1);
      impls.push({ start: end, end: paired.get(end), owner: head.match(/^(?:\w+ :: )*(\w+)/)?.[1] ?? '?' });
    }
  }
  for (let i = 0; i < t.length - 2; i++) {
    if (t[i].value !== 'fn') continue;
    if (ignored.some(([a, b]) => a <= i && i <= b)) continue;
    let start = i;
    while (start && ![';', '{', '}'].includes(t[start - 1].value)) start--;
    const prefix = words(start, i), owner = impls.filter(s => s.start < i && i < s.end).at(-1)?.owner;
    if (t[i + 1].value === '$' && /\b(?:no_mangle|export_name|pub)\b/.test(prefix)) {
      throw new Error(`${file}:${t[i].line}: computed API name needs an explicit census parser`);
    }
    if (!/^[A-Za-z_]\w*$/.test(t[i + 1].value)) continue;
    let args = generics(i + 2);
    while (args < t.length && !['(', ';', '{'].includes(t[args].value)) args++;
    if (t[args]?.value !== '(') continue;
    const afterArgs = paired.get(args) + 1;
    let body = afterArgs, returnEnd;
    while (body < t.length && !['{', ';'].includes(t[body].value)) {
      if (t[body].value === 'where') returnEnd ??= body;
      if (['(', '['].includes(t[body].value)) body = paired.get(body);
      body++;
    }
    const end = paired.get(body) ?? body;
    const named = t.slice(start, i).findIndex((v, n, a) => v.value === 'export_name' && a[n + 1]?.value === '=');
    let exportName;
    if (named >= 0) {
      const literal = t[start + named + 2], raw = source.slice(literal.at, literal.end);
      const unquoted = /^r(#{0,255})"([\s\S]*)"\1$/.exec(raw);
      exportName = unquoted ? unquoted[2] : JSON.parse(raw);
    }
    functions.push({ file, line: t[i].line, name: t[i + 1].value, owner, exportName,
      public: /\bpub\b(?!\s*\()/.test(prefix),
      cExport: /\bextern(?: "(?:C(?:-unwind)?|system)"|$)/.test(prefix) && /\b(?:no_mangle|export_name)\b/.test(prefix),
      jni: prefix.includes('extern "system"'),
      returnType: t[afterArgs]?.value === '->' ? words(afterArgs + 1, returnEnd ?? body) : '',
      start: i, end });
  }
  return { functions, t, macros };
}

function files(dir, extension = '.rs') {
  return readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))
    .flatMap(e => e.isDirectory() && !['target', 'node_modules', 'tests', 'fixtures'].includes(e.name)
      ? files(join(dir, e.name), extension) : e.isFile() && e.name.endsWith(extension) ? [join(dir, e.name)] : []);
}

function swiftCExports(root) {
  const exports = [];
  for (const path of files(join(root, 'host/apple'), '.swift')) {
    const source = readFileSync(path, 'utf8');
    if (!/@\s*_cdecl/.test(source)) continue;
    const t = swiftTokens(source), file = slashRelative(root, path);
    for (let i = 0; i < t.length - 4; i++) {
      if (t[i].text !== '@' || t[i + 1].text !== '_cdecl' || t[i + 2].text !== '(') continue;
      const literal = t[i + 3];
      const name = swiftStringValue(source.slice(literal.at, literal.end));
      let fn = i + 5;
      while (fn < t.length && t[fn].text !== 'func') fn++;
      let body = fn;
      while (body < t.length && t[body].text !== '{') body++;
      if (body === t.length) throw new Error(`${file}:${t[i].line}: @_cdecl without a function body`);
      exports.push({ file, name, line: t[i].line });
    }
  }
  return exports;
}

/** The runner's public `Runner` methods that return a commit receipt, and Apple's exports, one for
 *  each source definition (a cfg alternative is another definition). */
export function discover(root = ROOT) {
  const parse = dir => files(join(root, dir)).map(path => {
    const file = slashRelative(root, path);
    return rustFunctions(file, readFileSync(path, 'utf8'));
  });
  const runner = parse('runner/src'), apple = parse('host/apple/src');
  const receipts = runner.flatMap(r => r.functions).filter(f => f.public && f.owner === 'Runner' &&
    /\b(?:CommitReceipt|Advanced|Dispatched|Timed)\b/.test(f.returnType));
  // Apple re-exports runner-defined macros (frame health today). A macro's exports are Apple's
  // where an Apple file invokes it by name, once however many files do.
  const invoked = name => apple.some(({ t }) => t.some((v, i) => v.value === name && t[i + 1]?.value === '!'));
  const imported = new Map();
  for (const { functions, macros } of runner) {
    for (const m of macros) {
      const exports = functions.filter(f => f.cExport && m.start < f.start && f.end < m.end);
      if (exports.length && !imported.has(m.name) && invoked(m.name)) imported.set(m.name, exports);
    }
  }
  const exports = [...[...imported.values()].flat(),
    ...apple.flatMap(a => a.functions).filter(f => f.cExport && !f.jni), ...swiftCExports(root)];
  const site = f => ({ file: f.file, line: f.line, symbol: `${f.owner ? `${f.owner}::` : ''}${f.exportName ?? f.name}` });
  return { receipts: receipts.map(site), exports: exports.map(site) };
}
