// The web host's file groups (scripts/app.mjs WEB_HOST_GROUPS): a file's static imports ship with it. A build ships
// base always and another group only with its capability, so a group's file may import statically only from its own
// group or base (or a group that always ships with it). documents-glue.js (base) importing storage-environment.js (then storage only) left an app with no
// storage capability without its drops and pastes on the wasm page (the module 404'd; conform's synthetic-file-drag).
import { expect, test } from 'bun:test';
import { chmodSync, closeSync, copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, readlinkSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { webHostFiles } from './app.mjs';
import { suiteBrowser } from './agent-launch.mjs';
import { engineTests } from './coverage.mjs';
import { buildHostGlue, copyBytes, HOST_WEB_GLUE, MODULE_PRELUDE, stageHostGlue } from '../host/web-js/glue.mjs';
import { glueDeclarations } from '../host/web/tests/glue-fixture.mjs';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const engineTest = await engineTests(['chromium']);
const GROUPS = ['base', 'module', 'storage', 'rust', 'gpu', 'gpuModules', 'native', 'development'];
// Groups that always ship with another: storage ships whenever module does (an app with app.ts; scripts/app.mjs).
const WITH = { module: ['storage'] };

test('staged JS motion and fault glue link without the source tree', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-web-motion-'));
  try {
    stageHostGlue(ROOT, dir);
    const { reorderPress } = await import(join(dir, 'motion-glue.js'));
    expect(reorderPress({ pointerType: 'mouse' }).move()).toBe(true);
    const { faultOp } = await import(join(dir, 'faults.js'));
    expect(faultOp({ holdSource: 'feedWindow' })).toEqual({ error: 'fault operation `holdSource` is unavailable on the web' });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the JS glue stages from a read-only checkout, and again over its own copies', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-web-read-only-')), web = join(dir, 'root/host/web'), stage = join(dir, 'stage'), tree = join(dir, 'tree');
  mkdirSync(web, { recursive: true });
  try {
    for (const f of HOST_WEB_GLUE) {
      copyFileSync(join(ROOT, 'host/web', f), join(web, f));
      chmodSync(join(web, f), 0o444);
    }
    chmodSync(web, 0o555);
    for (let run = 0; run < 2; run++) stageHostGlue(join(dir, 'root'), stage);
    expect(readFileSync(join(stage, 'input-glue.js'), 'utf8')).toMatch(/\bWASM_HOST = false\b/);
    // A read-only directory's copy is one a build can write into, copy over and clear.
    copyBytes(web, tree);
    writeFileSync(join(tree, 'added.js'), '');
    copyBytes(web, tree);
    expect(readdirSync(tree).sort()).toEqual([...HOST_WEB_GLUE, 'added.js'].sort());
    rmSync(tree, { recursive: true });
  } finally {
    chmodSync(web, 0o755);
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a copied tree keeps its links as written and follows none', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-web-links-')), tree = join(dir, 'tree'), copy = join(dir, 'copy');
  mkdirSync(join(tree, 'sub'), { recursive: true });
  try {
    writeFileSync(join(dir, 'outside.txt'), 'outside the tree');
    writeFileSync(join(tree, 'sub/own.js'), 'own');
    // A link that names nothing, files outside the tree, and the directory above itself.
    const links = { 'dangling.js': 'nothing-there.js', 'outside.txt': '../outside.txt', 'absolute.txt': join(dir, 'outside.txt'), 'sub/up': '..' };
    for (const [name, target] of Object.entries(links)) symlinkSync(target, join(tree, name));
    // Twice: the second copies over the first's links.
    for (let run = 0; run < 2; run++) copyBytes(tree, copy);
    expect(Object.keys(links).map(name => lstatSync(join(copy, name)).isSymbolicLink() && readlinkSync(join(copy, name)))).toEqual(Object.values(links));
    expect(readFileSync(join(copy, 'sub/own.js'), 'utf8')).toBe('own');
    // A directory replaces a link an earlier copy left in its place, and writes nothing through it.
    rmSync(join(tree, 'sub/up'));
    mkdirSync(join(tree, 'sub/up'));
    writeFileSync(join(tree, 'sub/up/now.js'), 'now');
    copyBytes(tree, copy);
    expect([readdirSync(join(copy, 'sub/up')), existsSync(join(copy, 'now.js'))]).toEqual([['now.js'], false]);
    // The path a caller names is read through a link: its copy is the build's own file.
    copyBytes(join(tree, 'outside.txt'), join(dir, 'named.txt'));
    expect([lstatSync(join(dir, 'named.txt')).isFile(), readFileSync(join(dir, 'named.txt'), 'utf8')]).toEqual([true, 'outside the tree']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

engineTest.chromium('built wasm storage saves across reloads without declared documents', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-web-storage-'));
  let server, browser;
  try {
    await buildHostGlue(ROOT, { out: dir });
    for (const [name, source] of Object.entries(webHostFiles('base', 'storage'))) {
      if (!source.startsWith('target/web-host/')) copyFileSync(join(ROOT, source), join(dir, name));
    }
    server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === '/') return new Response('<!doctype html>', { headers: { 'content-type': 'text/html' } });
      if (!/^\/[\w.-]+\.js$/.test(path)) return new Response(null, { status: 404 });
      return new Response(readFileSync(join(dir, path.slice(1))), { headers: { 'content-type': 'text/javascript' } });
    } });
    browser = await suiteBrowser();
    const page = await browser.newPage();
    await page.goto(server.url.href);
    for (const write of [true, false]) {
      const result = await page.evaluate(async write => {
        globalThis.exact = {};
        const { createStorageRequests } = await import('/storage-request.js');
        const { createGrantSet } = await import('/grant-admission.js');
        const grants = createGrantSet({ version: 1, entries: [
          [1, 'fs.read app:/data', ['fs-read', 'app:', 'data'], null],
          [2, 'fs.write app:/data', ['fs-write', 'app:', 'data'], null],
        ], error: null, seal: '855d78ac7052db66' });
        const storage = createStorageRequests('test.web-storage', grants);
        const run = async (op, args) => JSON.parse(new TextDecoder().decode(await storage.run(JSON.stringify({ version: 1, op, args }))));
        try {
          if (write) {
            const saved = await run('fs.atomicWriteFile', { path: 'app:/data/save', text: 'saved game' });
            if (saved !== null) throw new Error(JSON.stringify(saved));
          }
          return await run('fs.readFile', { path: 'app:/data/save' });
        } finally { storage.dispose(); }
      }, write);
      expect(result).toEqual({ base64: btoa('saved game') });
      if (write) await page.reload();
    }
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
});

test.each([false, true])('built wasm host admits agent parameters only in development (production: %s)', async production => {
  mkdirSync(join(ROOT, 'target'), { recursive: true });
  const root = mkdtempSync(join(ROOT, 'target/web-host-agent-'));
  try {
    await buildHostGlue(ROOT, { production, out: root });
    const code = readFileSync(join(root, 'glue.js'), 'utf8');
    const declarations = glueDeclarations(code, ['AGENT_ADMITTED', 'launchURL', 'agentMode']);
    const read = new Function('location', `${declarations}\nreturn agentMode;`);
    expect(read({ href: 'https://example.test/?agent' })).toBe(!production);
    const navigation = await import(join(root, 'navigation.js'));
    const admission = await import(join(root, 'grant-admission.js'));
    expect(admission.socketProtocols(['chat.v2', 'chat.v1'])).toEqual(['chat.v2', 'chat.v1']);
    const params = new URLSearchParams('agent&epoch=1&seed=3&locale=de&timeZone=UTC');
    const platform = {
      Date: class extends Date { static now() { return 1000; } getTimezoneOffset() { return 60; } },
      navigator: { language: 'fr' },
      crypto: { getRandomValues: array => array.fill(17) },
      Intl: { DateTimeFormat: () => ({ resolvedOptions: () => ({ timeZone: 'Europe/Paris', locale: 'fr-FR' }) }) },
    };
    expect(navigation.timeReporter(params, platform)(10)).toEqual(production ? [990, -60] : [1, 0]);
    expect(navigation.placeReporter(params, platform)()).toBe((production ? ['fr', 'Europe/Paris', 17, 'fr-FR'] : ['de', 'UTC', 3, '']).join('\0'));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

/** A source's static relative imports (import and export forms, comments and line breaks anywhere), by file name, as
 * Bun's own parser reads them (`import-statement`: export … from too); dynamic import() and require() are not. */
export function staticImports(source) {
  const found = new Bun.Transpiler({ loader: 'js' }).scanImports(source);
  return [...new Set(found.filter(i => i.kind === 'import-statement' && i.path.startsWith('./')).map(i => i.path.slice(2)))];
}

// The module hash of a development build (host/web-js/build.mjs, `--dev`) walks the tree `copyBytes` made.
test('a development build hashes the files of an app\'s web modules and reads through no link among them', () => {
  mkdirSync(join(ROOT, 'target'), { recursive: true });
  const dir = mkdtempSync(join(ROOT, 'target/module-links-')), modules = join(dir, 'modules/web'), out = join(dir, 'dist');
  try {
    mkdirSync(modules, { recursive: true });
    writeFileSync(join(dir, 'app.json'), JSON.stringify({ name: 'Links', app: { id: 'test.links', name: 'Links' } }));
    writeFileSync(join(dir, 'app.contract'), 'component App\n  view\n    text "links"\n');
    writeFileSync(join(modules, 'index.js'), 'export const later = () => 1;\n');
    const logic = () => {
      const built = spawnSync(process.execPath, ['host/web-js/build.mjs', 'links', '--out', out, '--render', 'none', '--dev'], { cwd: ROOT, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8' });
      expect(built.status, built.stdout + built.stderr).toBe(0);
      return readFileSync(join(out, '.exact-dev-logic.json'), 'utf8');
    };
    const plain = logic();
    // A link that names nothing and one to a directory: the server sends nothing for either, so neither is part of what the page loads.
    const links = { 'dangling.js': 'nothing-there.js', up: '..' };
    for (const [name, target] of Object.entries(links)) symlinkSync(target, join(modules, name));
    expect(logic()).toBe(plain);
    expect(Object.keys(links).map(name => readlinkSync(join(out, 'modules', name)))).toEqual(Object.values(links));
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 120000);

test('static imports: import, export and side-effect forms, with comments, not dynamic import()', () => {
  expect(staticImports(`import { a } from './a.js';\nimport './b.js';\nexport { c } from "./c.js";\nconst d = await import('./d.js');`)).toEqual(['a.js', 'b.js', 'c.js']);
  // Comments and line breaks inside the statement (Astra's quick review).
  expect(staticImports(`export * /* public API */ from './e.js';\nimport {\n  f, // the f\n  g,\n} from './f.js';`)).toEqual(['e.js', 'f.js']);
  // A function's own `require` parameter is no static import (Astra's narrow re-check).
  expect(staticImports(`function h(require) { return require('./h.js'); }`)).toEqual([]);
});

test('the shipped wasm drag-out, faults and GPU host modules have no static imports for a retry to reuse', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-web-drag-out-'));
  try {
    await buildHostGlue(ROOT, { out: dir });
    const files = webHostFiles('base');
    for (const name of ['drag-out.js', 'faults.js']) {
      const source = files[name];
      const code = readFileSync(source.startsWith('target/web-host/') ? join(dir, name) : join(ROOT, source), 'utf8');
      expect(new Bun.Transpiler({ loader: 'js' }).scanImports(code), name).toEqual([]);
    }
    expect(files).not.toHaveProperty('drag-input.js');
    expect(files).not.toHaveProperty('agent-parameters.js');
    expect(Object.keys(webHostFiles('gpu'))).toEqual(['gpu-glue.js']);
    for (const name of ['gpu-glue.js', 'gpu-modules.js']) {
      const built = readFileSync(join(dir, name), 'utf8');
      expect(staticImports(built), name).toEqual([]);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("each group's files import statically only from their own group or base", async () => {
  await buildHostGlue(ROOT);
  const base = new Set(Object.keys(webHostFiles('base')));
  const strays = [];
  for (const group of GROUPS) {
    const files = webHostFiles(group), own = new Set(Object.keys(webHostFiles(group, ...(WITH[group] ?? []))));
    for (const [name, path] of Object.entries(files)) {
      if (!/\.m?js$/.test(name) || !(path.startsWith('host/web/') || path.startsWith('target/web-host/'))) continue;
      for (const dep of staticImports(readFileSync(join(ROOT, path), 'utf8')))
        if (!own.has(dep) && !base.has(dep)) strays.push(`${group}/${name} imports ${dep}`);
    }
  }
  expect(strays).toEqual([]);
});

/** A repository at `root` with these host/web modules and the module realm's prelude scripts. */
function hostFixture(root, modules) {
  mkdirSync(join(root, 'host/web'), { recursive: true });
  for (const [name, text] of Object.entries(modules)) writeFileSync(join(root, 'host/web', name), text);
  // The module realm's prelude, joined from its scripts.
  for (const file of MODULE_PRELUDE) {
    mkdirSync(dirname(join(root, file)), { recursive: true });
    writeFileSync(join(root, file), `// ${file}\n`);
  }
}

test('concurrent host builds preserve modules already opened by a reader', async () => {
  mkdirSync(join(ROOT, 'target'), { recursive: true });
  const root = mkdtempSync(join(ROOT, 'target/web-host-reader-'));
  const held = [];
  try {
    const out = join(root, 'target/web-host');
    mkdirSync(out, { recursive: true });
    const modules = {
      'glue.js': "export { value } from './navigation.js';\n",
      'navigation.js': "export { grant } from './grant-admission.js';\nexport const value = 'complete';\n",
      'grant-admission.js': 'export const grant = true;\n',
      'drag-out.js': 'export const drag = true;\n',
      'faults.js': 'export const faults = true;\n',
      'gpu-glue.js': 'export const gpu = true;\n',
      'gpu-modules.js': 'export const router = true;\n',
    };
    hostFixture(root, modules);
    for (const name of Object.keys(modules)) {
      writeFileSync(join(out, name), 'export const previous = true;\n');
      held.push(openSync(join(out, name), 'r'));
    }
    // A copy can open a published file before another build replaces it.
    await Promise.all([buildHostGlue(root), buildHostGlue(root)]);
    for (const fd of held) {
      expect(readFileSync(fd, 'utf8')).toBe('export const previous = true;\n');
    }
    expect(staticImports(readFileSync(join(out, 'glue.js'), 'utf8'))).toEqual(['navigation.js']);
    expect((await import(join(out, 'glue.js'))).value).toBe('complete');
    expect((await import(join(out, 'grant-admission.js'))).grant).toBe(true);
    expect(readFileSync(join(out, 'module-prelude.js'), 'utf8')).toBe(MODULE_PRELUDE.map(file => `// ${file}\n`).join('\n'));
  } finally {
    for (const fd of held) closeSync(fd);
    rmSync(root, { recursive: true, force: true });
  }
});

// The shipped grant-admission.js asks navigation.js for each of its names; one navigation.js lacks left every module
// that imports it unlinked, and the page's storage and documents undefined at run time (204f72106's isLoopback).
test('a host build fails when navigation.js lacks a grant-admission name', async () => {
  mkdirSync(join(ROOT, 'target'), { recursive: true });
  const root = mkdtempSync(join(ROOT, 'target/web-host-facade-'));
  try {
    hostFixture(root, {
      'glue.js': "export { grant } from './navigation.js';\n",
      'navigation.js': "export { grant } from './grant-admission.js';\n",
      'grant-admission.js': 'export const grant = true, loopback = true, cloud = false;\n',
      'drag-out.js': 'export const drag = true;\n',
      'faults.js': 'export const faults = true;\n',
      'gpu-glue.js': 'export const gpu = true;\n',
      'gpu-modules.js': 'export const router = true;\n',
    });
    await expect(buildHostGlue(root)).rejects.toThrow(
      'host/web/grant-admission.js exports cloud, loopback, which navigation.js does not re-export');
    expect(readdirSync(join(root, 'target/web-host'))).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
