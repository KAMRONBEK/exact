import { isDeepStrictEqual } from 'node:util';
import { basename, dirname, isAbsolute, relative, resolve, sep } from 'node:path';
import { accessSync, chmodSync, closeSync, constants, existsSync, lstatSync, openSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, writeFileSync, writeSync } from 'node:fs';
import { INHERITING_KEYS, checkoutPathDependencies, pathFrom } from '../scripts/app.mjs';
import { within } from '../scripts/paths.mjs';
import { MEMBER_OF, appCrates, hasBuildScriptGateRef, isStockJsBakeBuildScript, localWorkspaceMetadata, selectedBuildScript, upgradeEarlierAppleBuildScript } from '../scripts/cargo-check.mjs';
import { copiedBuildScripts, exact2Crates } from '../scripts/app-shells.mjs';
import { APPLE_BUILD_SCRIPT, EARLIER_APPLE_BUILD_SCRIPT } from '../scripts/linked-plan.mjs';

const ROOT = resolve(import.meta.dir, '..');
// The workspaces exact2 generates, as a crate that joins one names it in package.workspace.
const GENERATED = [...Object.values(MEMBER_OF), '../.shells'];
const hosts = ['exact-apple', 'exact-apple-update', 'exact-linux', 'exact-painted', 'exact-linux-update', 'exact-windows'];
const tableAt = (doc, keys) => keys.reduce((value, key) => value?.[key], doc);
const keyText = keys => keys.map(key => /^[\w-]+$/.test(key) ? key : JSON.stringify(key)).join('.');

export const nativeHosts = table => Object.entries(table).some(([name, value]) => hosts.includes(value?.package ?? name));
export function dependencyTables(doc, kinds = ['dependencies']) {
  return kinds.flatMap(kind => [
    [[kind], doc?.[kind]],
    ...Object.entries(doc?.target ?? {}).map(([target, value]) => [['target', target, kind], value[kind]]),
    [['workspace', kind], doc?.workspace?.[kind]],
  ]).filter(([, table]) => table);
}

/** String spans, including quoted keys. The parsed document below decides which ones are dependency paths. */
function strings(text) {
  const found = [];
  for (let i = 0; i < text.length;) {
    if (text[i] === '#') { const end = text.indexOf('\n', i); i = end < 0 ? text.length : end; continue; }
    const quote = ['"""', "'''", '"', "'"].find(q => text.startsWith(q, i));
    if (!quote) { i++; continue; }
    const start = i;
    i += quote.length;
    while (i < text.length) {
      if (text[i] === '\\' && quote[0] === '"') { i += 2; continue; }
      if (text.startsWith(quote, i)) {
        i += quote.length;
        if (quote.length === 3) while (text[i] === quote[0]) i++;
        break;
      }
      i++;
    }
    const literal = text.slice(start, i);
    let value; try { value = Bun.TOML.parse(`value = ${literal}`).value; } catch { continue; }
    found.push({ start, end: i, value, quote });
  }
  return found;
}

function replaceSpans(text, edits) {
  for (const { start, end, value } of edits.sort((a, b) => b.start - a.start)) text = text.slice(0, start) + value + text.slice(end);
  return text;
}

/** Whether a path dependency on another of the checkout's crates (the build script's `contract`, say) points into a
 * checkout: it ends in that crate's place in this one, and either that target path is gone (a moved checkout or
 * copied-up shell) or what precedes it is an exact2 checkout (its scripts/app-cli.mjs), so an app's own crate of
 * the same name, even at the same place under the app, stays. A path that holds `<exact2>` is `exact2Placeholders`'
 * to resolve or name as unresolved. */
function intoCheckout(path, from, dir) {
  const at = relative(ROOT, dir).split(sep).join('/'), p = path.replace(/\\/g, '/').replace(/\/+$/, '');
  if (path.includes('<exact2>') || at.startsWith('..') || isAbsolute(at) || !(p + '/').endsWith(`/${at}/`)) return false;
  const old = resolve(from, p.slice(0, p.length - at.length) || '.');
  return !existsSync(resolve(from, path)) || existsSync(resolve(old, 'scripts/app-cli.mjs'));
}

/** Mark candidate strings, then let TOML resolve their locations. This covers dotted keys, child tables and inline
 * parents without treating comments, quoted keys or unrelated strings as dependency declarations. */
function relocate(text, expected, from, crates, advice) {
  const paths = [];
  for (const [keys, table] of dependencyTables(expected, ['dependencies', 'build-dependencies', 'dev-dependencies'])) {
    for (const [name, dep] of Object.entries(table)) {
      const crate = dep?.package ?? name;
      if (typeof dep?.path !== 'string' || !crates.has(crate) || !((crate.startsWith('exact-') && crate !== 'exact-update-trust-gate') || crate === 'ibex2-sqlite' || intoCheckout(dep.path, from, crates.get(crate)))) continue;
      const path = pathFrom(from, crates.get(crate));
      if (dep.path !== path) paths.push({ keys: [...keys, name], old: dep.path, path });
    }
  }
  if (!paths.length) return text;
  let prefix = '__exact_update_path_';
  while (text.includes(prefix)) prefix += '_';
  const candidates = strings(text).filter(s => paths.some(p => p.old === s.value));
  const marked = Bun.TOML.parse(replaceSpans(text, candidates.map((s, i) => ({ ...s, value: JSON.stringify(prefix + i) }))));
  const edits = [];
  for (const { keys, path } of paths) {
    advice.push(`in ${keyText(keys)}, change: path = ${JSON.stringify(path)}`);
    const marker = tableAt(marked, keys)?.path;
    const span = candidates.find((_, i) => marker === prefix + i);
    if (!span) throw new Error('could not locate a dependency path');
    const value = path.includes(span.quote[0]) || path.includes('\\') ? JSON.stringify(path) : span.quote + path + span.quote;
    edits.push({ ...span, value });
    tableAt(expected, keys).path = path;
  }
  return replaceSpans(text, edits);
}

/** A crate that joins a generated workspace, its paths through the app's link into the checkout written as
 * `<key>.workspace = true` (scripts/paths.mjs `cargoCheckout`), keeping the keys an inheriting dependency may keep. A
 * dependency the workspace cannot provide under its key (one renamed, versioned, or not a crate exact2 lists) is left,
 * and the build's refusal says what to write. */
function inheritCheckout(text, expected, manifest, advice) {
  const named = checkoutPathDependencies(manifest, expected);
  if (!named.length) return text;
  const offered = exact2Crates(), found = named.filter(({ key, dep, dir }) => offered.has(key) && realpathSync(offered.get(key)) === dir &&
    Object.keys(dep).every(k => k === 'path' || INHERITING_KEYS.includes(k)));
  let prefix = '__exact_update_inherit_';
  while (text.includes(prefix)) prefix += '_';
  const candidates = strings(text).filter(s => found.some(f => f.dep.path === s.value));
  const marked = Bun.TOML.parse(replaceSpans(text, candidates.map((s, i) => ({ ...s, value: JSON.stringify(prefix + i) }))));
  const edits = [];
  for (const { keys, key } of found) {
    const at = [...keys, key];
    advice.push(`in ${keyText(at)}, remove path and write workspace = true`);
    const span = candidates.find((_, i) => tableAt(marked, at)?.path === prefix + i);
    const head = span && /(?:\bpath|"path"|'path')[ \t]*=[ \t]*$/.exec(text.slice(0, span.start));
    if (!head) throw new Error('could not locate a dependency path');
    edits.push({ start: span.start - head[0].length, end: span.end, value: 'workspace = true' });
    const table = tableAt(expected, at);
    delete table.path;
    table.workspace = true;
  }
  return replaceSpans(text, edits);
}

/** Each crate beside app.json that joins a generated workspace, written with `inheritCheckout`; the notes to print. */
function inheritInMembers(dir) {
  const notes = [];
  for (const { manifest } of appCrates(dir)) {
    const text = readFileSync(manifest, 'utf8'), advice = [];
    let expected; try { expected = Bun.TOML.parse(text); } catch { continue; } // The build names an unreadable manifest.
    if (!GENERATED.includes(expected.package?.workspace?.replace?.(/\/+$/, ''))) continue;
    try {
      const next = inheritCheckout(text, expected, manifest, advice);
      if (!isDeepStrictEqual(Bun.TOML.parse(next), expected)) throw new Error('the edit changed the manifest meaning');
      if (next !== text) { writeFileSync(manifest, next); notes.push(`${relative(dir, manifest)} takes exact2's crates from its workspace`); }
    } catch (error) { notes.push(`${manifest}: left unchanged; ${advice.join('; ')} (${error.message})`); }
  }
  return notes;
}

export function editManifest(text, from, crates, { prepared = text, workspaceProvider = false, rootProvider = false } = {}) {
  const before = Bun.TOML.parse(text), advice = [];
  let next = prepared;
  try {
    const preparedDoc = Bun.TOML.parse(next);
    if (!isDeepStrictEqual(dependencyTables(before, ['dependencies', 'build-dependencies', 'dev-dependencies']),
      dependencyTables(preparedDoc, ['dependencies', 'build-dependencies', 'dev-dependencies']))) throw new Error('preparation changed dependencies');
    const resolved = exact2Placeholders(next, from);
    next = resolved.text;
    const expected = Bun.TOML.parse(next);
    next = relocate(next, expected, from, crates, advice);
    const tables = dependencyTables(expected);
    if (rootProvider && !expected.workspace?.dependencies) {
      (expected.workspace ??= {}).dependencies = {};
      tables.push([['workspace', 'dependencies'], expected.workspace.dependencies]);
    }
    for (const [keys, table] of tables) {
      if ('ibex2-sqlite' in table || !(nativeHosts(table) || keys[0] === 'workspace' && rootProvider)) continue;
      const value = keys[0] !== 'workspace' && workspaceProvider ? 'workspace = true'
        : `path = ${JSON.stringify(pathFrom(from, crates.get('ibex2-sqlite')))}`;
      advice.push(`inside ${keyText(keys)}, add: ibex2-sqlite = { ${value} }`);
      table['ibex2-sqlite'] = Bun.TOML.parse(value);
      next = `${next.trimEnd()}\n\n[${keyText(keys)}.ibex2-sqlite]\n${value}\n`;
    }
    // An inline parent cannot be extended by a child header. Refuse that edit before any bytes reach the file.
    if (!isDeepStrictEqual(Bun.TOML.parse(next), expected)) throw new Error('the edit changed the manifest meaning');
    return { text: next, unresolved: resolved.unresolved };
  } catch (error) {
    throw new Error(`${advice.length ? advice.join('; ') : 'restore the Cargo tables and paths by hand'} (${error.message})`);
  }
}
/** `text`, a Cargo.toml in `from`, with each string whose text begins `<exact2>/` (exact2's own token: the docs
 * write a path into this checkout that way) naming that place in this checkout, written with `/` in the string's
 * own quotes. TOML's four string forms and its comments (a `#` outside every string, to the end of the line) are
 * told apart; escapes are not decoded, so a string that holds a backslash or a newline is not rewritten. `unresolved`:
 * a string left with the token at its start, or with the token and a backslash or a newline. Text that only
 * mentions the token is not a path. */
export function exact2Placeholders(text, from) {
  let out = '', at = 0, unresolved = false;
  for (let i = 0; i < text.length;) {
    if (text[i] === '#') { const end = text.indexOf('\n', i); i = end < 0 ? text.length : end; continue; }
    const quote = ['"""', "'''", '"', "'"].find(q => text.startsWith(q, i));
    if (!quote) { i++; continue; }
    // A basic string's backslash escapes the next character; a literal one's does not. A single-line string
    // ends at its line; a multiline one only at its triple quote.
    let end = i + quote.length;
    while (end < text.length && !text.startsWith(quote, end) && (quote.length === 3 || text[end] !== '\n')) end += quote[0] === '"' && text[end] === '\\' ? 2 : 1;
    const value = text.slice(i + quote.length, end).replace(quote.length === 3 ? /^\r?\n/ : /^$/, '');
    if (value.startsWith('<exact2>/') && !/[\\\n]/.test(value)) {
      const to = pathFrom(from, resolve(ROOT, value.slice('<exact2>/'.length)));
      out += text.slice(at, i) + (to.includes(quote[0]) || to.includes('\\') ? JSON.stringify(to) : quote + to + quote);
      at = end + quote.length;
    } else if (value.startsWith('<exact2>') || value.includes('<exact2>') && /[\\\n]/.test(value)) unresolved = true;
    i = end + quote.length;
  }
  return { text: out + text.slice(at), unresolved };
}

/** Cargo otherwise treats path dependencies below .exact/checkout as members of the app's workspace. */
function excludeCheckout(text) {
  const doc = Bun.TOML.parse(text);
  if (!doc.workspace || doc.workspace.exclude?.includes('.exact/checkout')) return text;
  const expected = structuredClone(doc);
  expected.workspace.exclude = [...(doc.workspace.exclude ?? []), '.exact/checkout'];
  const candidates = [];
  if (doc.workspace.exclude) {
    for (const match of text.matchAll(/\bexclude\s*=\s*\[/g)) {
      const at = match.index + match[0].length;
      candidates.push(text.slice(0, at) + '".exact/checkout", ' + text.slice(at));
    }
    expected.workspace.exclude = ['.exact/checkout', ...doc.workspace.exclude];
  } else {
    candidates.push(text.replace(/^(\[workspace\][^\n]*\n)/m, '$1exclude = [".exact/checkout"]\n'));
    for (const match of text.matchAll(/\bworkspace\s*=\s*\{/g)) {
      const at = match.index + match[0].length;
      candidates.push(text.slice(0, at) + ' exclude = [".exact/checkout"], ' + text.slice(at));
    }
    candidates.push('workspace.exclude = [".exact/checkout"]\n' + text);
  }
  for (const next of candidates) {
    try { if (isDeepStrictEqual(Bun.TOML.parse(next), expected)) return next; } catch {}
  }
  throw new Error('set workspace.exclude to include ".exact/checkout", then run update again');
}

/** Validate each edited manifest before writing it; report all refusals together. */
export function updateManifests(dir, crates, rootText) {
  const changed = [], unresolved = [], refused = [];
  const manifestsIn = (at, prefix = '') => readdirSync(at, { withFileTypes: true }).flatMap(entry => {
    if (['.exact', 'target', 'dist', 'node_modules', '.git'].includes(entry.name)) return [];
    const name = prefix + entry.name;
    return entry.isDirectory() ? manifestsIn(resolve(at, entry.name), name + '/') : entry.name === 'Cargo.toml' ? [name] : [];
  });
  const manifests = manifestsIn(dir)
    .map(file => {
      const path = resolve(dir, file), text = readFileSync(path, 'utf8');
      let doc; try { doc = Bun.TOML.parse(text); } catch {} // Cargo below reports invalid authored manifests with their paths.
      return { file, path, text, doc };
    });
  const root = manifests.find(m => m.path === resolve(dir, 'Cargo.toml'));
  const inherited = dependencyTables(root.doc).some(([keys, table]) => keys[0] === 'workspace' && nativeHosts(table)) ||
    manifests.some(m => dependencyTables(m.doc).some(([, table]) => table['ibex2-sqlite']?.workspace));
  const workspaceProvider = root.doc?.workspace?.dependencies?.['ibex2-sqlite'] !== undefined || inherited;
  for (const { file, path, text, doc } of manifests) {
    if (!doc) continue;
    try {
      const result = editManifest(text, dirname(path), crates, {
        prepared: path === root.path ? existsSync(resolve(dir, '.exact/checkout')) ? excludeCheckout(rootText ?? text) : rootText ?? text : text, workspaceProvider, rootProvider: path === root.path && inherited,
      });
      if (result.unresolved) unresolved.push(file);
      if (result.text !== text) { writeFileSync(path, result.text); changed.push(file); }
    } catch (error) { refused.push(`${path}: left unchanged; ${error.message}`); }
  }
  if (refused.length) throw new Error(`update: edit these manifests by hand, then run update again:\n${refused.join('\n')}`);
  return { changed, unresolved };
}

/** Scan every target's local sources. External modules, generated code and unreadable sources keep the dependency. */
function usesLinux(android, doc, source, migrated) {
  try {
    const paths = [doc.lib, ...['bin', 'example', 'test', 'bench'].flatMap(kind => doc[kind] ?? [])].map(t => t?.path);
    if (typeof doc.package?.build === 'string') paths.push(doc.package.build);
    if (paths.some(path => path && (!path.endsWith('.rs') || !resolve(android, path).startsWith(android + '/') ||
      resolve(android, path).startsWith(resolve(android, 'target') + '/') || !existsSync(resolve(android, path))))) return true;
    const pending = [android];
    while (pending.length) {
      const dir = pending.pop();
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const file = resolve(dir, entry.name);
        if (entry.isSymbolicLink()) return true;
        if (entry.isDirectory()) {
          if (dir !== android || entry.name !== 'target') pending.push(file);
        } else if (entry.name.endsWith('.rs')) {
          const text = file === source ? migrated : readFileSync(file, 'utf8');
          // Rust may load sources outside the crate or from OUT_DIR. Do not guess their module graph.
          if (/\bexact_linux\b|\bpath\s*=|\binclude\b/.test(text)) return true;
        }
      }
    }
    return false;
  } catch { return true; }
}

/** Whether `path` exists as a non-symlink of `kind` ('dir' | 'file') whose canonical target stays within `rootReal`. */
function safeWithin(rootReal, path, kind) {
  try {
    const stat = lstatSync(path);
    if (stat.isSymbolicLink()) return false;
    if (kind === 'dir' ? !stat.isDirectory() : !stat.isFile()) return false;
    return within(rootReal, realpathSync(path));
  } catch { return false; }
}

/** Rewrite only the old inline path declaration; authored Cargo forms get the complete manual edit instead. */
function androidCanvas(dir) {
  const realApp = realpathSync(dir), androidDir = resolve(dir, 'android');
  if (!safeWithin(realApp, androidDir, 'dir')) return [];
  const realAndroid = realpathSync(androidDir);
  const manifest = resolve(androidDir, 'Cargo.toml'), source = resolve(androidDir, 'src/lib.rs');
  if (!safeWithin(realAndroid, source, 'file')) return [];
  const text = readFileSync(source, 'utf8'), macro = /\bexact_linux\s*::\s*canvas_jni\s*!/g;
  if (!macro.test(text)) return [];
  const advice = `android/src/lib.rs: change exact_linux::canvas_jni! to exact_painted::canvas_jni!; android/Cargo.toml: add exact-painted = { path = ${JSON.stringify(pathFrom(androidDir, resolve(ROOT, 'host/painted')))} } in the macro's dependency table (edit an existing entry instead of adding a second), and remove exact-linux only if no other code uses it`;
  if (!safeWithin(realAndroid, manifest, 'file')) return [advice];
  const cargo = readFileSync(manifest, 'utf8');
  const entries = [...cargo.matchAll(/^exact-linux[ \t]*=[ \t]*\{[ \t]*path[ \t]*=[ \t]*("(?:\\.|[^"\\])*")[ \t]*\}[ \t]*$/gm)];
  let doc; try { doc = Bun.TOML.parse(cargo); } catch { return [advice]; }
  const tables = dependencyTables(doc).filter(([, table]) => table['exact-linux']);
  if (entries.length !== 1 || tables.length !== 1 || tables[0][0][0] === 'workspace' || (cargo.match(/exact-linux/g) ?? []).length !== 1 || cargo.includes('exact-painted')) return [advice];
  const old = tables[0][1]['exact-linux'];
  if (Object.keys(old).length !== 1 || typeof old.path !== 'string' || !old.path.endsWith('/host/linux')) return [advice];
  const entry = entries[0], keep = usesLinux(resolve(dir, 'android'), doc, source, text.replace(macro, ''));
  const dependency = `exact-painted = { path = ${JSON.stringify(pathFrom(resolve(dir, 'android'), resolve(ROOT, 'host/painted')))} }`;
  const next = cargo.slice(0, entry.index) + (keep ? entry[0] + '\n' : '') + dependency + cargo.slice(entry.index + entry[0].length);
  tables[0][1]['exact-painted'] = { path: pathFrom(resolve(dir, 'android'), resolve(ROOT, 'host/painted')) };
  if (!keep) delete tables[0][1]['exact-linux'];
  try { if (!isDeepStrictEqual(Bun.TOML.parse(next), doc)) return [advice]; } catch { return [advice]; }
  writeFileSync(manifest, next);
  writeFileSync(source, text.replace(macro, 'exact_painted::canvas_jni!'));
  return [`android/src/lib.rs now uses exact_painted::canvas_jni!; android/Cargo.toml ${keep ? 'keeps exact-linux and adds' : 'replaces exact-linux with'} exact-painted`];
}

/** Locate dependency values through parsed JSON so unrelated pairs and the rest of the file keep their bytes. */
function packagePaths(dir) {
  const file = resolve(dir, 'package.json');
  if (!existsSync(file)) return [];
  try {
    const text = readFileSync(file, 'utf8'), doc = Bun.JSONC.parse(text), paths = [];
    for (const group of ['dependencies', 'devDependencies', 'optionalDependencies', 'overrides', 'resolutions']) {
      for (const [name, spec] of Object.entries(doc[group] ?? {})) {
        const module = /^@exact\/([a-z0-9-]+)$/.exec(name)?.[1];
        if (!module || typeof spec !== 'string' || !spec.startsWith('file:')) continue;
        const target = resolve(ROOT, 'packages', module);
        if (!existsSync(resolve(target, 'package.json'))) continue;
        const next = 'file:' + pathFrom(dir, target);
        if (spec !== next) paths.push({ group, name, spec, next });
      }
    }
    if (!paths.length) return [];
    let prefix = '__exact_update_package_';
    while (text.includes(prefix)) prefix += '_';
    const spans = [...text.matchAll(/\/\/[^\r\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"/g)].filter(m => m[0][0] === '"')
      .map(m => ({ start: m.index, end: m.index + m[0].length, value: JSON.parse(m[0]) }))
      .filter(s => paths.some(p => p.spec === s.value));
    const marked = Bun.JSONC.parse(replaceSpans(text, spans.map((s, i) => ({ ...s, value: JSON.stringify(prefix + i) }))));
    const edits = paths.map(p => {
      const span = spans.find((_, i) => marked[p.group]?.[p.name] === prefix + i);
      if (!span) throw new Error(`update: package.json: set ${p.group}.${p.name} to ${JSON.stringify(p.next)} and run bun install`);
      return { ...span, value: JSON.stringify(p.next) };
    });
    writeFileSync(file, replaceSpans(text, edits));
    return ['package.json: refreshed @exact package paths; run bun install'];
  } catch (error) { return [`package.json: left unchanged; could not refresh @exact package paths (${error.message})`]; }
}

const MAX_ATOMIC_TMP_ATTEMPTS = 64;
let atomicEditSeq = 0;

/** Replace `file` through a same-directory rename preserving its mode, after verifying write
 * permission on both `file` and its parent directory, so read-only files return `EACCES` and
 * hard-linked sibling files keep their original inode untouched. Temporary files are created
 * exclusively (`O_CREAT | O_EXCL`) with bounded retry on collision, and only a file this call
 * created is removed on failure. */
export function replaceFileAtomically(file, text) {
  const st = lstatSync(file);
  if (st.isSymbolicLink() || !st.isFile()) throw new Error(`${file}: expected regular file`);
  accessSync(file, constants.W_OK);
  accessSync(dirname(file), constants.W_OK);
  const mode = st.mode & 0o777;
  let tmp = null;
  let fd = -1;
  for (let attempt = 0; attempt < MAX_ATOMIC_TMP_ATTEMPTS; attempt++) {
    const candidate = resolve(dirname(file), `.${basename(file)}.exact-update.${process.pid}.${++atomicEditSeq}.tmp`);
    try {
      fd = openSync(candidate, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL, mode);
      tmp = candidate;
      break;
    } catch (error) {
      if (error?.code === 'EEXIST') continue;
      throw error;
    }
  }
  if (tmp === null) throw new Error(`${file}: could not create unique temporary file after ${MAX_ATOMIC_TMP_ATTEMPTS} attempts`);
  try {
    const buf = Buffer.from(text, 'utf8');
    let written = 0;
    while (written < buf.length) {
      const n = writeSync(fd, buf, written, buf.length - written);
      if (n <= 0) throw new Error(`${file}: short write to temporary file`);
      written += n;
    }
    closeSync(fd);
    fd = -1;
    if (process.platform !== 'win32') chmodSync(tmp, mode);
    renameSync(tmp, file);
  } catch (error) {
    if (fd >= 0) { try { closeSync(fd); } catch {} }
    rmSync(tmp, { force: true });
    throw error;
  }
}

/** Reconcile authored host shells on `exact update`: normalize older Apple and copied build scripts,
 * and install `[build-dependencies]` `exact-update-trust-gate` (plus `extern crate` in `build.rs`)
 * only on stock TypeScript host shells whose `build.rs` runs no author logic before `exact_js_bake::build*`
 * (never touching runtime crate roots, custom build scripts, `build_beside`, or symlinked crates). */
export function reconcileAuthoredHosts(dir, manifest, skip = []) {
  const notes = [];
  const note = entry => { if (!notes.includes(entry)) notes.push(entry); };
  const realApp = realpathSync(dir);
  // The Apple entry's plan and compatibility document come with its host.rs (`exact_plan()`, `exact_compat()`): an
  // Apple build links them (`exact_apple::baked`), and the constants an older entry declares read a file it no longer writes.
  // And the build script `exact new` wrote before, which mapped iOS alone, is the one it writes now.
  for (const crate of ['apple', 'ios', 'macos']) {
    const crateDir = resolve(dir, crate);
    if (!safeWithin(realApp, crateDir, 'dir')) continue;
    const realCrate = realpathSync(crateDir);
    const entry = resolve(crateDir, 'src/lib.rs');
    if (safeWithin(realCrate, entry, 'file')) {
      const source = readFileSync(entry, 'utf8');
      const entryNow = source.replace(/^const (?:PLAN|COMPAT): [^\n]*"\/(?:app\.plan|compat\.json)"\)\);\n/gm, '');
      if (entryNow !== source && source.includes('/host.rs"')) { replaceFileAtomically(entry, entryNow); note(`${crate}/src/lib.rs`); }
    }
    const script = resolve(crateDir, 'build.rs');
    if (safeWithin(realCrate, script, 'file') && readFileSync(script, 'utf8') === EARLIER_APPLE_BUILD_SCRIPT) {
      replaceFileAtomically(script, APPLE_BUILD_SCRIPT); note(`${crate}/build.rs`);
    }
  }
  // A host crate copied up from .exact/shells/ (LLP 1153 D1.4) bakes the app three levels up; beside app.json it is one.
  // Only a script that is still exactly the generated one is replaced: one the author wrote or edited is theirs.
  const stripLeadingGateExtern = text => text.replace(/^extern crate exact_update_trust_gate as _;\n\n/, '');
  for (const [crate, [shell, authored]] of Object.entries(copiedBuildScripts())) {
    const crateDir = resolve(dir, crate);
    if (!safeWithin(realApp, crateDir, 'dir')) continue;
    const script = resolve(crateDir, 'build.rs');
    if (!safeWithin(realpathSync(crateDir), script, 'file')) continue;
    const current = readFileSync(script, 'utf8');
    if (current === shell) {
      replaceFileAtomically(script, authored); note(`${crate}/build.rs`);
    } else if (current === stripLeadingGateExtern(shell)) {
      replaceFileAtomically(script, stripLeadingGateExtern(authored)); note(`${crate}/build.rs`);
    }
  }
  if (manifest?.rust?.data) return notes;
  // Resolve workspace-inherited and renamed build-dependencies (`baker.workspace = true`) and
  // Cargo's selected build script through local metadata when a workspace root exists.
  const workspacePkgs = new Map();
  if (existsSync(resolve(dir, 'Cargo.toml'))) {
    try {
      for (const pkg of localWorkspaceMetadata(dir).packages ?? []) {
        try { workspacePkgs.set(realpathSync(pkg.manifest_path), pkg); } catch { /* ignore */ }
      }
    } catch { /* fall back to direct Cargo.toml inspection */ }
  }
  const ownGate = realpathSync(resolve(ROOT, 'tools/update-trust-gate'));
  const sameReal = path => { try { return realpathSync(path) === ownGate; } catch { return false; } };
  const tomlBuildDep = (doc, pkgName, plainOnly = false) => {
    const tables = plainOnly ? (doc['build-dependencies'] ? [['build-dependencies', doc['build-dependencies']]] : []) : dependencyTables(doc, ['build-dependencies']);
    for (const [, table] of tables) {
      for (const [key, value] of Object.entries(table)) {
        if ((value?.package ?? key) === pkgName && !value?.optional) {
          return { name: pkgName, rename: value?.package && value.package !== key ? key : null, path: typeof value?.path === 'string' ? value.path : null };
        }
      }
    }
    return null;
  };
  for (const kind of ['android', 'linux', 'apple', 'ios', 'macos']) {
    if (skip.includes(kind)) continue;
    const crateDir = resolve(dir, kind), manifestPath = resolve(crateDir, 'Cargo.toml');
    if (!safeWithin(realApp, crateDir, 'dir')) continue;
    const realCrate = realpathSync(crateDir);
    if (!safeWithin(realCrate, manifestPath, 'file')) continue;
    const text = readFileSync(manifestPath, 'utf8');
    let doc; try { doc = Bun.TOML.parse(text); } catch { continue; }
    const pkg = workspacePkgs.get(realpathSync(manifestPath));
    const scriptPath = pkg
      ? (pkg.targets?.find(t => t.kind?.includes('custom-build'))?.src_path ?? null)
      : selectedBuildScript(crateDir, doc);
    if (!scriptPath || !safeWithin(realCrate, scriptPath, 'file')) continue;
    const jsBakeDep = pkg
      ? pkg.dependencies?.find(d => d.kind === 'build' && d.name === 'exact-js-bake')
      : tomlBuildDep(doc, 'exact-js-bake');
    if (!jsBakeDep) continue;
    const gateDep = pkg
      ? pkg.dependencies?.find(d => d.kind === 'build' && !d.optional && !d.target && d.name === 'exact-update-trust-gate')
      : tomlBuildDep(doc, 'exact-update-trust-gate', true);
    if (gateDep) {
      const resolvedGatePath = pkg ? gateDep.path : (gateDep.path ? resolve(crateDir, gateDep.path) : null);
      if (!resolvedGatePath || !sameReal(resolvedGatePath)) continue;
    }
    const jsBakeCrate = (jsBakeDep.rename ?? jsBakeDep.name).replaceAll('-', '_');
    const gateCrate = (gateDep?.rename ?? gateDep?.name ?? 'exact-update-trust-gate').replaceAll('-', '_');
    const scriptSource = readFileSync(scriptPath, 'utf8');
    const upgradedApple = ['apple', 'ios', 'macos'].includes(kind)
      ? upgradeEarlierAppleBuildScript(scriptSource, jsBakeCrate, gateCrate)
      : null;
    const workingScript = upgradedApple ?? scriptSource;
    const scriptUpgraded = upgradedApple !== null && upgradedApple !== scriptSource;
    if (!isStockJsBakeBuildScript(workingScript, kind, jsBakeCrate, gateCrate)) continue;
    const needDep = !gateDep;
    const needExtern = !hasBuildScriptGateRef(workingScript, gateCrate);
    const needScript = scriptUpgraded || needExtern;
    if (!needDep && !needScript) continue;
    const gatePath = pathFrom(crateDir, resolve(ROOT, 'tools/update-trust-gate'));
    let nextManifest = text, manifestOk = true;
    if (needDep) {
      const expected = structuredClone(doc);
      (expected['build-dependencies'] ??= {})['exact-update-trust-gate'] = { path: gatePath };
      nextManifest = `${text.trimEnd()}\n\n[build-dependencies.exact-update-trust-gate]\npath = ${JSON.stringify(gatePath)}\n`;
      let parsed; try { parsed = Bun.TOML.parse(nextManifest); } catch {}
      manifestOk = isDeepStrictEqual(parsed, expected);
    }
    if (!manifestOk) {
      note(`${kind}/Cargo.toml: left unchanged; add exact-update-trust-gate = { path = ${JSON.stringify(gatePath)} } under [build-dependencies] and extern crate ${gateCrate} as _; to ${relative(dir, scriptPath).replaceAll('\\', '/')}`);
      continue;
    }
    const externLine = `extern crate ${gateCrate} as _;\n`;
    const nextScript = needExtern
      ? (workingScript.trim() ? `${workingScript.trimEnd()}\n\n${externLine}` : externLine)
      : workingScript;
    // Check write permissions on every target file before editing so a read-only build.rs cannot
    // leave a half-edited Cargo.toml.
    const checkWritable = file => {
      accessSync(file, constants.W_OK);
      accessSync(dirname(file), constants.W_OK);
    };
    if (needDep) checkWritable(manifestPath);
    if (needScript) checkWritable(scriptPath);
    if (needDep) {
      replaceFileAtomically(manifestPath, nextManifest);
      note(`${kind}/Cargo.toml`);
    }
    if (needScript) {
      replaceFileAtomically(scriptPath, nextScript);
      note(relative(dir, scriptPath).replaceAll('\\', '/'));
    }
  }
  return notes;
}

export const updateScaffold = dir => [...androidCanvas(dir), ...packagePaths(dir), ...inheritInMembers(dir)];
