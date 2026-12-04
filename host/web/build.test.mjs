import { test, expect, setSystemTime } from 'bun:test';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, relative, resolve } from 'node:path';
import { chromium, webChanges, webInputDigests } from '../../scripts/agent-launch.mjs';
import { need } from '../../scripts/coverage.mjs';
import { versionFile, webSourceRoots } from './build.mjs';
import { appSources } from './serve.mjs';
import { WEB_TOOLCHAIN } from '../../scripts/app.mjs';

const root = resolve(import.meta.dir, '../..');
const write = (dir, file, text) => {
  const path = resolve(dir, file);
  mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text);
  return path;
};

function outputFixture() {
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(root, 'target/web-output-'));
  const app = resolve(dir, 'app');
  const contract = name => `routes nav\n  ${name} "/"\ncomponent App\n  view\n    text "${name}"\n`;
  write(app, 'app.json', JSON.stringify({ name: 'Output', app: { id: 'test.web-output', name: 'Output' } }));
  write(app, 'app.contract', contract('app'));
  const build = (flags, { cwd = dir, entry = 'host/web-js/build.mjs', env = {}, umask } = {}) => {
    const main = [resolve(root, entry), app, '--render', 'none', ...flags];
    const command = umask === undefined ? main : ['-e', `process.umask(${umask}); await import(${JSON.stringify(main[0])});`, ...main];
    const result = spawnSync(process.execPath, command, {
      cwd, env: { ...process.env, EXACT_APP_DIR: '', EXACT_WEB_DIST: '', ...env }, encoding: 'utf8', timeout: 120_000,
    });
    if (result.error) throw result.error;
    return result;
  };
  const built = (flags, options) => {
    const result = build(flags, options);
    expect(result.status, result.stdout + result.stderr).toBe(0);
  };
  return { dir, app, contract, build, built, close: () => rmSync(dir, { recursive: true, force: true }) };
}

const mkdirMode = (parent, name, umask) => {
  const path = resolve(parent, name);
  const previous = process.umask(umask);
  try { mkdirSync(path); } finally { process.umask(previous); }
  return statSync(path).mode & 0o777;
};

test('a web rebuild refuses a flag inside its own output before removing any files', () => {
  const { dir, build, built, close } = outputFixture();
  try {
    built(['--out', 'dist']);
    const plan = resolve(dir, 'dist/app.plan');
    const before = readFileSync(plan);
    symlinkSync(resolve(dir, 'dist'), resolve(dir, 'alias'), 'junction');
    writeFileSync(resolve(dir, 'outside.plan'), before);
    symlinkSync(plan, resolve(dir, 'linked.plan'));
    symlinkSync(resolve(dir, 'outside.plan'), resolve(dir, 'dist/outside-link.plan'));
    symlinkSync(resolve(dir, 'dist/outside-link.plan'), resolve(dir, 'hop.plan'));
    symlinkSync('dist/../outside.plan', resolve(dir, 'escape.plan'));
    symlinkSync(resolve(dir, 'missing.plan'), resolve(dir, 'dist/dangling.plan'));
    symlinkSync(resolve(dir, 'dist/dangling.plan'), resolve(dir, 'hop-dangling.plan'));
    symlinkSync(resolve(dir, 'missing.plan'), resolve(dir, 'dist/.gen/dangling.plan'));
    symlinkSync(resolve(dir, 'missing.plan'), resolve(dir, 'outside-dangling.plan'));
    const entries = readdirSync(resolve(dir, 'dist'));
    for (const [flag, path] of [['--plan', 'dist/app.plan'], ['--contract', 'dist/app.plan'], ['--data', 'dist'],
      ['--frame', '../dist/app.plan'], ['--plan', 'alias/app.plan'], ['--plan', 'linked.plan'],
      ['--plan', 'dist/outside-link.plan'], ['--plan', 'hop.plan'],
      ['--plan', 'dist/dangling.plan'], ['--plan', 'hop-dangling.plan'], ['--plan', 'dist/.gen/dangling.plan'],
      ['--plan', 'dist/missing.plan'], ['--data', 'dist/dangling.plan']]) {
      const result = build([flag, path, '--out', 'dist']);
      expect(result.stderr).toContain(`${flag} ${path} is inside --out dist`);
      expect(result.status).toBe(2);
      expect(readFileSync(plan)).toEqual(before);
      expect(readdirSync(resolve(dir, 'dist'))).toEqual(entries);
    }
    for (const [flag, path] of [['--plan', 'missing.plan'], ['--plan', 'outside-dangling.plan'], ['--contract', 'missing.contract']]) {
      const result = build([flag, path, '--out', 'dist']);
      expect(result.status).toBe(2);
      expect(result.stderr).toContain(`${flag} ${path} does not exist`);
      expect(readFileSync(plan)).toEqual(before);
      expect(readdirSync(resolve(dir, 'dist'))).toEqual(entries);
    }
    const duplicate = build(['--plan', 'outside.plan', '--plan', 'dist/app.plan', '--out', 'dist', '--check']);
    expect(duplicate.status).toBe(2);
    expect(duplicate.stderr).toContain('--plan');
    expect(readFileSync(plan)).toEqual(before);
    expect(readdirSync(resolve(dir, 'dist'))).toEqual(entries);
    built(['--plan', 'escape.plan', '--out', 'dist', '--check']);
    expect(readFileSync(resolve(dir, 'outside.plan'))).toEqual(before);
    // An optional --data path inside --out that does not exist succeeds on both the first build and rebuilds.
    built(['--data', 'absent/fallback', '--out', 'absent', '--check']);
    built(['--data', 'absent/fallback', '--out', 'absent', '--check']);
    built(['--data', 'absent/.gen/fallback', '--out', 'absent', '--check']);
    write(dir, 'absent/fallback/rust/wasm/app.module.wasm', 'wasm');
    const existingData = build(['--data', 'absent/fallback', '--out', 'absent', '--check']);
    expect(existingData.status).toBe(2);
    expect(existingData.stderr).toContain('--data absent/fallback is inside --out absent');
    expect(readFileSync(resolve(dir, 'absent/fallback/rust/wasm/app.module.wasm'), 'utf8')).toBe('wasm');
  } finally { close(); }
}, 180_000);

test('a relative web plan names the same file for the compiler, routes, digest and output', () => {
  const { dir, contract, built, close } = outputFixture();
  try {
    const caller = resolve(dir, 'caller');
    const path = relative(root, resolve(dir, 'bake/app.plan'));
    const decoy = write(dir, 'decoy.contract', contract('decoy'));
    const actual = write(caller, 'actual.contract', contract('actual'));
    built(['--contract', decoy, '--out', 'bake'], { cwd: dir });
    built(['--contract', actual, '--out', dirname(path)], { cwd: caller });
    built(['--plan', path, '--out', 'dist'], { cwd: caller });
    const out = resolve(caller, 'dist');
    const routes = JSON.parse(readFileSync(resolve(out, 'routes.json'), 'utf8'));
    const plan = readFileSync(resolve(caller, path));
    const entry = readFileSync(resolve(out, routes.files['app.js']), 'utf8');
    expect(readFileSync(resolve(out, 'app.plan'))).toEqual(plan);
    expect(routes.routes.map(route => route.name)).toEqual(['actual']);
    expect(entry.includes('`actual`')).toBe(true);
    expect(entry.includes('`decoy`')).toBe(false);
    expect(entry).toContain(createHash('sha256').update(plan).digest('hex'));
    built(['--contract', 'actual.contract', '--out', 'dist'], { cwd: caller });
    expect(readFileSync(resolve(out, 'app.plan'))).toEqual(plan);
  } finally { close(); }
}, 180_000);

test('the web builds refuse to replace source directories', () => {
  const { dir, app, build, close } = outputFixture();
  try {
    write(app, 'app.json', JSON.stringify({
      name: 'Output', app: { id: 'test.web-output', name: 'Output' },
      rust: { module: { package: 'output-data' } },
      watch: { source: 'watch.contract', component: 'Watch' },
      typescript: { sources: { shared: '../shared' } },
    }));
    write(app, 'watch.contract', 'use Card from "./watch-ui/card.contract"\ncomponent Watch\n  view\n    Card()\n');
    write(app, 'app.ts', 'import "./shared/data.ts";\n');
    const sources = [
      ['app/strings', 'en.json', '{"greeting":"Hello"}\n'],
      ['app/logic', 'Cargo.toml', '[package]\nname = "output-data"\nversion = "0.1.0"\nworkspace = "../.exact/shells"\n'],
      ['app/logic', 'src/lib.rs', ''],
      ['app/watch-ui', 'card.contract', 'component Card\n  view\n    text "Watch"\n'],
      ['app/dist', 'keep.txt', 'keep\n'],
      ['shared', 'data.ts', 'export const data = "shared";\n'],
      ['app/.exact/receipts/retained', '.exact-build.json', '{"exactBuild":1,"target":"js"}\n'],
    ];
    for (const [folder, file, contents] of sources) write(dir, `${folder}/${file}`, contents);
    const options = { entry: 'host/web/build.mjs' };
    for (const folder of new Set(sources.map(([folder]) => folder))) {
      for (const result of [
        build(['--out', folder]),
        build(['--wasm'], { ...options, env: { EXACT_WEB_DIST: folder } }),
      ]) {
        expect(result.status).not.toBe(0);
        expect(result.stderr).toContain(`--out ${folder} holds files this build did not write`);
      }
      const wrapped = build(['--out', folder], options);
      expect(wrapped.status).not.toBe(0);
      expect(wrapped.stderr).toContain(folder.startsWith('app/') && folder !== 'app/dist'
        ? 'inside the app, the build goes in dist' : `--out ${folder} holds files this build did not write`);
    }
    for (const [folder, file, contents] of sources) expect(readFileSync(resolve(dir, folder, file), 'utf8')).toBe(contents);
  } finally { close(); }
}, 120_000);

test.each(['host/web-js/build.mjs', 'host/web/build.mjs'])('%s accepts a new, empty or previously built output', entry => {
  const { dir, built, close } = outputFixture();
  try {
    for (const out of ['new', 'empty']) {
      if (out === 'empty') mkdirSync(resolve(dir, out));
      built(['--out', out], { entry });
      built(['--out', out], { entry });
      expect(existsSync(resolve(dir, out, 'app.plan'))).toBe(true);
    }
    if (entry === 'host/web-js/build.mjs' && process.platform !== 'win32') {
      const longOut = 'o'.repeat(240);
      built(['--out', longOut, '--check'], { entry });
      built(['--out', longOut, '--check'], { entry });
      expect(existsSync(resolve(dir, longOut, '.gen/app.bind.plan'))).toBe(true);
    }
  } finally { close(); }
}, 180_000);

test('the web wrapper publishes static assets through a symlinked output parent and keeps its validated target', () => {
  const { dir, app, built, close } = outputFixture();
  try {
    write(app, 'assets/static.txt', 'static asset');
    mkdirSync(resolve(dir, 'real'));
    symlinkSync(resolve(dir, 'real'), resolve(dir, 'alias'), 'junction');
    built(['--out', 'alias/site'], { entry: 'host/web/build.mjs' });
    expect(readFileSync(resolve(dir, 'real/site/assets/static.txt'), 'utf8')).toBe('static asset');
    // Retargeting the parent link after validation must not redirect publication into the app.
    const wrapper = resolve(root, 'host/web/build.mjs');
    const retargeted = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as cp from 'node:child_process';
      import { rmSync, symlinkSync } from 'node:fs';
      const { spawnSync } = cp;
      const [wrapper, alias, app] = process.argv.slice(1, 4);
      process.argv = [process.execPath, wrapper, ...process.argv.slice(4)];
      let swapped = false;
      mock.module('node:child_process', () => ({ ...cp, spawnSync(cmd, args, options) {
        if (!swapped && Array.isArray(args) && args.some(a => String(a).endsWith('web-js/build.mjs'))) {
          swapped = true;
          rmSync(alias);
          symlinkSync(app, alias, 'junction');
        }
        return spawnSync(cmd, args, options);
      } }));
      await import(wrapper);
    `, wrapper, resolve(dir, 'alias'), app, app, '--render', 'none', '--out', 'alias/site'], {
      cwd: dir, env: { ...process.env, EXACT_APP_DIR: '', EXACT_WEB_DIST: '' }, encoding: 'utf8', timeout: 120_000,
    });
    expect(retargeted.status, retargeted.stdout + retargeted.stderr).toBe(0);
    expect(existsSync(resolve(app, 'site'))).toBe(false);
    expect(readFileSync(resolve(dir, 'real/site/assets/static.txt'), 'utf8')).toBe('static asset');
  } finally { close(); }
}, 180_000);

test.skipIf(process.platform === 'win32')('a published build has mkdir permissions under the caller’s umask', () => {
  const { dir, built, close } = outputFixture();
  try {
    const expected = mkdirMode(dir, 'expected-002', 0o002);
    for (const name of ['dist', 'checked']) {
      const path = resolve(dir, name);
      mkdirSync(path);
      chmodSync(path, 0o555);
    }
    built(['--out', 'dist'], { entry: 'host/web/build.mjs', umask: 0o002 });
    built(['--out', 'checked', '--check'], { umask: 0o002 });
    for (const name of ['dist', 'checked']) expect(statSync(resolve(dir, name)).mode & 0o777).toBe(expected);
  } finally { close(); }
}, 180_000);

test('a direct JS check replaces legacy compiler output', () => {
  const { dir, build, built, close } = outputFixture();
  try {
    const flags = ['--check', '--out', 'checked'];
    built(flags);
    expect(existsSync(resolve(dir, 'checked/.gen/app.bind.plan'))).toBe(true);
    expect(existsSync(resolve(dir, 'checked/app.plan'))).toBe(false);
    rmSync(resolve(dir, 'checked/.exact-web-output')); // A check before the ownership mark existed.
    const source = write(dir, 'checked/source.ts', 'export const source = 1;\n');
    const result = build(flags);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain('--out checked holds files this build did not write');
    expect(readFileSync(source, 'utf8')).toBe('export const source = 1;\n');
    rmSync(source);
    built(flags);
  } finally { close(); }
}, 180_000);

test('the web builds refuse live and dangling output links', () => {
  const { dir, build, built, close } = outputFixture();
  try {
    built(['--check', '--out', 'checked']);
    const target = resolve(dir, 'checked'), alias = resolve(dir, 'alias');
    const before = readdirSync(target);
    write(dir, 'outside.plan', 'external input');
    symlinkSync(resolve(dir, 'outside.plan'), resolve(target, 'input.plan'));
    symlinkSync(target, alias, 'junction');
    symlinkSync(resolve(dir, 'missing'), resolve(dir, 'dangling'), 'junction');
    for (const entry of ['host/web-js/build.mjs', 'host/web/build.mjs']) {
      const flags = entry.includes('web-js') ? ['--plan', 'checked/input.plan'] : [];
      for (const out of ['alias', 'dangling']) {
        const result = build(['--out', out, ...flags], { entry });
        expect(result.status).toBe(2);
        expect(result.stderr).toContain(`--out ${out} is a symbolic link; name the directory itself`);
        expect(lstatSync(resolve(dir, out)).isSymbolicLink()).toBe(true);
      }
    }
    expect(readdirSync(target).sort()).toEqual([...before, 'input.plan'].sort());
    expect(readFileSync(resolve(target, 'input.plan'), 'utf8')).toBe('external input');
    expect(existsSync(resolve(dir, 'missing'))).toBe(false);
  } finally { close(); }
}, 180_000);

test.skipIf(process.platform === 'win32')('a direct JS rebuild sets the output mode from the current umask', () => {
  const { dir, built, close } = outputFixture();
  try {
    const flags = ['--check', '--out', 'checked'];
    const restricted = mkdirMode(dir, 'expected-077', 0o077);
    const open = mkdirMode(dir, 'expected-022', 0o022);
    built(flags, { umask: 0o077 });
    expect(statSync(resolve(dir, 'checked')).mode & 0o777).toBe(restricted);
    built(flags, { umask: 0o022 });
    expect(statSync(resolve(dir, 'checked')).mode & 0o777).toBe(open);
  } finally { close(); }
}, 180_000);

test.each(['directory', 'symlink'])('the wrapper refuses an unowned %s at .previous', type => {
  const { dir, build, close } = outputFixture();
  try {
    const dist = resolve(dir, 'dist'), previous = dist + '.previous', unrelated = resolve(dir, 'unrelated');
    mkdirSync(unrelated);
    if (type === 'symlink') symlinkSync(unrelated, previous, 'junction');
    else mkdirSync(previous);
    const result = build(['--out', 'dist'], { entry: 'host/web/build.mjs' });
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(previous);
    expect(lstatSync(previous).isSymbolicLink()).toBe(type === 'symlink');
    expect(readdirSync(previous)).toEqual([]);
    expect(readdirSync(unrelated)).toEqual([]);
    expect(existsSync(dist)).toBe(false);
  } finally { close(); }
}, 180_000);

test.skipIf(process.platform === 'win32')('the wrapper refuses foreign default output after normal app setup', () => {
  const { app, dir, build, close } = outputFixture();
  try {
    const keep = write(app, 'target/web-dist/keep.txt', 'keep');
    const result = build([], { entry: 'host/web/build.mjs', env: { CARGO_TARGET_DIR: resolve(app, 'target') } });
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(`--out ${resolve(dir, 'app/target/web-dist')} holds files this build did not write (keep.txt)`);
    expect(readFileSync(keep, 'utf8')).toBe('keep');
    expect(existsSync(resolve(app, 'target/.exact-app-use.lock'))).toBe(true);
  } finally { close(); }
});

test('a direct JS build checks ownership when a directory appears before mkdir', () => {
  const { dir, close } = outputFixture();
  try {
    const dist = resolve(dir, 'dist'), note = resolve(dist, 'notes.txt');
    const probe = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      const { mkdirSync, statSync, writeFileSync } = fs;
      const [path, note, module] = process.argv.slice(1);
      let appeared = false;
      function createForeignDirectory() {
        if (appeared) return;
        appeared = true;
        mkdirSync(path);
        writeFileSync(note, 'keep');
      }
      mock.module('node:fs', () => ({ ...fs,
        statSync(dir, options) {
          const info = statSync(dir, options);
          if (dir === path && !info) createForeignDirectory();
          return info;
        },
        mkdirSync(dir, options) {
          if (dir === path) createForeignDirectory();
          return mkdirSync(dir, options);
        },
      }));
      const { prepareWebOutput } = await import(module);
      prepareWebOutput({ arg: 'dist', path });
    `, dist, note, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(probe.status, probe.stderr).toBe(2);
    expect(probe.stderr).toContain('--out dist holds files this build did not write (notes.txt)');
    expect(readFileSync(note, 'utf8')).toBe('keep');
    // A directory that disappears after EEXIST and is replaced by foreign files must not be removed unchecked.
    const raced = resolve(dir, 'raced'), racedNote = resolve(raced, 'notes.txt');
    mkdirSync(raced);
    const vanished = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      const { lstatSync, mkdirSync, rmSync, writeFileSync } = fs;
      const [path, note, module] = process.argv.slice(1);
      let phase = 0;
      mock.module('node:fs', () => ({ ...fs,
        lstatSync(target, options) {
          if (target === path && phase === 0) {
            phase = 1;
            rmSync(path, { recursive: true, force: true });
            const info = lstatSync(target, options);
            mkdirSync(path);
            writeFileSync(note, 'keep');
            return info;
          }
          return lstatSync(target, options);
        },
      }));
      const { prepareWebOutput } = await import(module);
      prepareWebOutput({ arg: 'raced', path });
    `, raced, racedNote, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(vanished.status, vanished.stderr).toBe(2);
    expect(vanished.stderr).toContain('--out raced holds files this build did not write (notes.txt)');
    expect(readFileSync(racedNote, 'utf8')).toBe('keep');
  } finally { close(); }
});

test('the web output check retries if the directory moves during its inspection', () => {
  const { dir, close } = outputFixture();
  try {
    const dist = resolve(dir, 'dist'), stage = resolve(dir, 'stage');
    mkdirSync(dist);
    write(stage, 'index.html', '<p>new');
    write(stage, '.exact-web-output', '');
    const probe = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      const { readdirSync, renameSync } = fs;
      const [dist, stage, module] = process.argv.slice(1);
      let move;
      mock.module('node:fs', () => ({ ...fs, readdirSync(path, options) {
        if (path === dist && move) {
          renameSync(dist, dist + '.previous');
          if (move === 'replace') renameSync(stage, dist);
          move = null;
        }
        return readdirSync(path, options);
      } }));
      const { webOutputRefusal } = await import(module);
      for (const transition of ['remove', 'replace']) {
        move = transition;
        const refusal = webOutputRefusal({ arg: 'dist', path: dist });
        if (move || refusal) throw new Error(refusal ?? 'directory was never moved');
        if (transition === 'remove') renameSync(dist + '.previous', dist);
      }
    `, realpathSync(dist), stage, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(probe.status, probe.stderr).toBe(0);
  } finally { close(); }
});

test('the web output check handles case sensitivity, deep symlink walks, and survives killed cleanup', () => {
  const { dir, built, close } = outputFixture();
  try {
    const dist = resolve(dir, 'dist');
    built(['--out', 'dist']);
    const planBytes = readFileSync(resolve(dist, 'app.plan'));
    write(dist, 'keep.txt', 'keep-bytes');
    writeFileSync(resolve(dir, 'outside.plan'), planBytes);
    // 1. Simulated case-insensitive volume (DIST maps to dist's inode) and case-sensitive vs identity-less Windows paths.
    symlinkSync('DIST/../outside.plan', resolve(dir, 'escape-ci.plan'));
    const ciProbe = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      import { join, sep } from 'node:path';
      import assert from 'node:assert/strict';
      const { lstatSync, readlinkSync } = fs;
      const [dir, dist, module] = process.argv.slice(1);
      const upper = join(dir, 'DIST');
      const folded = p => typeof p === 'string' && (p === upper || p.startsWith(upper + sep)) ? dist + p.slice(upper.length) : p;
      mock.module('node:fs', () => ({ ...fs,
        lstatSync(p, options) { return lstatSync(folded(p), options); },
        readlinkSync(p, options) { return readlinkSync(folded(p), options); },
      }));
      const { webOutputRefusal } = await import(module);
      assert.equal(webOutputRefusal({ arg: 'dist', path: dist }, { '--plan': { arg: 'DIST/app.plan', path: join(upper, 'app.plan') } }), '--plan DIST/app.plan is inside --out dist');
      assert.equal(webOutputRefusal({ arg: 'dist', path: dist }, { '--data': { arg: 'DIST', path: upper } }), '--data DIST is inside --out dist');
      assert.equal(webOutputRefusal({ arg: 'dist', path: dist }, { '--data': { arg: 'DIST/missing', path: join(upper, 'missing') } }), null);
      assert.equal(webOutputRefusal({ arg: 'dist', path: dist }, { '--plan': { arg: 'escape-ci.plan', path: join(dir, 'escape-ci.plan') } }), null);
    `, dir, dist, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(ciProbe.status, ciProbe.stderr).toBe(0);
    const winCaseProbe = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      import path from 'node:path';
      import assert from 'node:assert/strict';
      const win = path.win32;
      mock.module('node:path', () => ({ ...win, default: win }));
      const node = (ino, dir) => ({ dev: 1n, ino, ctimeNs: 1n, isDirectory: () => dir, isFile: () => !dir, isSymbolicLink: () => false });
      let upperIno = 200n, distIno = 100n;
      const lookup = p => new Map([
        ['C:\\\\', node(1n, true)], ['C:\\\\dir', node(2n, true)],
        ['C:\\\\dir\\\\dist', node(distIno, true)], ['C:\\\\dir\\\\dist\\\\.exact-web-output', node(101n, false)],
        ['C:\\\\dir\\\\DIST', node(upperIno, true)], ['C:\\\\dir\\\\DIST\\\\app.plan', node(201n, false)],
      ]).get(p);
      mock.module('node:fs', () => ({ ...fs,
        lstatSync(p) { const e = lookup(p); if (!e) { const err = new Error('ENOENT'); err.code = 'ENOENT'; throw err; } return e; },
        realpathSync: Object.assign(p => p, { native: p => p }),
      }));
      const { webOutputRefusal } = await import(process.argv[1]);
      const check = () => webOutputRefusal({ arg: 'dist', path: 'C:\\\\dir\\\\dist' }, { '--plan': { arg: 'DIST/app.plan', path: 'C:\\\\dir\\\\DIST\\\\app.plan' } });
      assert.equal(check(), null); // Distinct inodes in a case-sensitive Windows directory.
      upperIno = distIno;
      assert.equal(check(), '--plan DIST/app.plan is inside --out dist'); // Same inode on case-insensitive NTFS.
      distIno = 0n; upperIno = 0n;
      assert.equal(check(), '--plan DIST/app.plan is inside --out dist'); // Spelling fallback when filesystem identity is unavailable.
    `, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(winCaseProbe.status, winCaseProbe.stderr).toBe(0);
    // 2. Deep symlink chains (>4,096 components, keeping every link target well under Darwin's 1,024-byte PATH_MAX) and a 41-link chain.
    const chain = (prefix, count, pad, leaf) => {
      for (let i = count; i >= 1; i--) {
        const target = pad + (i === count ? leaf : `${prefix}${i + 1}`);
        expect(target.length).toBeLessThan(1024);
        symlinkSync(target, resolve(dir, `${prefix}${i}`));
      }
    };
    mkdirSync(resolve(dir, 'a'));
    chain('d', 25, './'.repeat(200), 'dist/app.plan');
    chain('b', 25, 'a/../'.repeat(90), 'dist/app.plan');
    chain('e', 25, 'a/../'.repeat(90), 'outside.plan');
    symlinkSync('e1', resolve(dir, 'external-deep.plan'));
    symlinkSync('dist/app.plan', resolve(dir, 'c41'));
    for (let i = 40; i >= 1; i--) symlinkSync(`c${i + 1}`, resolve(dir, `c${i}`));
    for (const [name, expected] of [
      ['d1', '--plan d1 is inside --out dist'],
      ['b1', '--plan b1 is inside --out dist'],
      ['c1', 'too many symbolic links'],
    ]) {
      const probe = spawnSync(process.execPath, ['-e', `
        const [dist, plan, name, module] = process.argv.slice(1);
        const { prepareWebOutput } = await import(module);
        prepareWebOutput({ arg: 'dist', path: dist }, { '--plan': { arg: name, path: plan } });
      `, dist, resolve(dir, name), name, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
      expect(probe.status, name + ': ' + probe.stderr).toBe(2);
      expect(probe.stderr, name).toContain(expected);
      expect(readFileSync(resolve(dist, 'app.plan'))).toEqual(planBytes);
      expect(readFileSync(resolve(dist, 'keep.txt'), 'utf8')).toBe('keep-bytes');
    }
    // A valid external plan reached across >4,096 components succeeds on both the first build and rebuilds.
    built(['--plan', 'external-deep.plan', '--out', 'deep-out', '--check']);
    built(['--plan', 'external-deep.plan', '--out', 'deep-out', '--check']);
    // 3. Symlink disappearing mid-walk between lstat and readlink fails closed and deletes nothing.
    symlinkSync('dist/app.plan', resolve(dir, 'vanish.plan'));
    const vanishProbe = spawnSync(process.execPath, ['-e', `
      import { mock } from 'bun:test';
      import * as fs from 'node:fs';
      const { readlinkSync, rmSync } = fs;
      const [dist, link, module] = process.argv.slice(1);
      mock.module('node:fs', () => ({ ...fs,
        readlinkSync(p, options) {
          if (p === link) { rmSync(link); }
          return readlinkSync(p, options);
        },
      }));
      const { prepareWebOutput } = await import(module);
      prepareWebOutput({ arg: 'dist', path: dist }, { '--plan': { arg: 'vanish.plan', path: link } });
    `, dist, resolve(dir, 'vanish.plan'), resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
    expect(vanishProbe.status, vanishProbe.stderr).toBe(2);
    expect(vanishProbe.stderr).toContain('changed during check');
    expect(readFileSync(resolve(dist, 'app.plan'))).toEqual(planBytes);
    expect(readFileSync(resolve(dist, 'keep.txt'), 'utf8')).toBe('keep-bytes');
    // 4. Hard kill mid-way through cleanup keeps .exact-web-output on disk, leaves no stray sibling, and recovers cleanly (both marked and legacy outputs).
    for (const legacy of [false, true]) {
      const target = resolve(dir, legacy ? 'legacy-kill' : 'marked-kill');
      mkdirSync(target);
      if (legacy) {
        write(target, '.exact-build.json', '{"exactBuild":1}\n');
        writeFileSync(resolve(target, 'app.plan'), planBytes);
      } else {
        write(target, '.exact-web-output', '');
      }
      for (let i = 0; i < 40; i++) write(target, `entry-${i}.txt`, String(i));
      const killed = spawnSync(process.execPath, ['-e', `
        import { mock } from 'bun:test';
        import * as fs from 'node:fs';
        import { basename, resolve } from 'node:path';
        const { existsSync, readdirSync, rmSync } = fs;
        const [dist, module] = process.argv.slice(1);
        let removed = 0;
        mock.module('node:fs', () => ({ ...fs,
          rmSync(target, options) {
            if (target === dist && readdirSync(dist).some(n => n !== '.exact-web-output')) {
              throw new Error('removed output directory while non-marker entries remained');
            }
            if (basename(target) === '.exact-web-output' && existsSync(target) && readdirSync(dist).some(n => n !== '.exact-web-output')) {
              throw new Error('removed ownership marker before remaining entries');
            }
            rmSync(target, options);
            if (++removed === 10) {
              if (process.platform === 'win32') process.exit(137);
              process.kill(process.pid, 'SIGKILL');
            }
          },
        }));
        const { prepareWebOutput } = await import(module);
        prepareWebOutput({ arg: basename(dist), path: dist });
      `, target, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
      if (process.platform === 'win32') expect(killed.status, killed.stderr).toBe(137);
      else expect(killed.signal, killed.stderr).toBe('SIGKILL');
      expect(existsSync(resolve(target, '.exact-web-output'))).toBe(true);
      expect(readdirSync(dir).filter(n => n.startsWith(`${legacy ? 'legacy-kill' : 'marked-kill'}.stage-`))).toEqual([]);
      const recover = spawnSync(process.execPath, ['-e', `
        import { basename } from 'node:path';
        const [dist, module] = process.argv.slice(1);
        const { prepareWebOutput } = await import(module);
        prepareWebOutput({ arg: basename(dist), path: dist });
      `, target, resolve(root, 'scripts/web-build.mjs')], { encoding: 'utf8', timeout: 5000 });
      expect(recover.status, recover.stderr).toBe(0);
      expect(readdirSync(target)).toEqual(['.exact-web-output']);
      expect(readdirSync(dir).filter(n => n.startsWith(`${legacy ? 'legacy-kill' : 'marked-kill'}.stage-`))).toEqual([]);
    }
  } finally { close(); }
}, 120_000);

test('a declarative web roster needs the page ABI and checks the current artifact', async () => {
  const { webModuleTags } = await import('../web-js/module.mjs');
  const dir = mkdtempSync(resolve(tmpdir(), 'web-module-roster-'));
  const tags = () => webModuleTags(dir, '/', ['map-view'], true);
  try {
    const declarations = "export const abi = 1, roster = { 'map-view': {} };";
    write(dir, 'modules/index.js', declarations);
    expect(await tags()).toEqual([]);
    write(dir, 'modules/index.js', declarations + 'export function create() {} export function setProps() {} export function destroy() {}');
    expect(await tags()).toEqual(['map-view']);
    write(dir, 'modules/table.js', readFileSync(resolve(dir, 'modules/index.js'), 'utf8'));
    write(dir, 'modules/index.js', "export * from './table.js';");
    expect(await tags()).toEqual(['map-view']);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('webModuleBackend configures Chrome without sandbox off macOS', async () => {
  const { webModuleBackend } = await import('../web-js/module.mjs');
  expect(webModuleBackend(null, 'darwin')).toBe('webkit');
  expect(webModuleBackend({ executable: '/usr/bin/chrome', unavailable: null }, 'linux')).toEqual({
    type: 'chrome', path: '/usr/bin/chrome', argv: ['--no-sandbox', '--disable-dev-shm-usage'],
  });
  expect(webModuleBackend({ executable: 'C:\\chrome.exe', unavailable: null }, 'win32')).toEqual({
    type: 'chrome', path: 'C:\\chrome.exe', argv: ['--no-sandbox'],
  });
  expect(() => webModuleBackend({ executable: null, unavailable: 'no chrome' }, 'linux')).toThrow('no chrome');
});

need('chrome', chromium().unavailable)('a DOM-dependent roster reads the staged page and its assets in headless Chrome without sandbox', async () => {
  const { webModuleTags } = await import('../web-js/module.mjs');
  const dir = mkdtempSync(resolve(tmpdir(), 'web-page-roster-chrome-'));
  try {
    write(dir, 'index.html', '<meta name="table" content="./assets/table.json">');
    write(dir, 'assets/table.json', '{"map-view":{}}');
    write(dir, 'modules/index.js', `
      const table = document.querySelector('meta[name=table]').content;
      export const abi = 1, roster = await (await fetch(table)).json();
      export function create() {} export function setProps() {} export function destroy() {}
    `);
    expect(await webModuleTags(dir, '/mounted/', ['map-view'], true, { platform: 'linux' })).toEqual(['map-view']);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 30_000);

test.skipIf(process.platform !== 'darwin')('a DOM-dependent roster reads the staged page and its assets in system WebKit', async () => {
  const { webModuleTags } = await import('../web-js/module.mjs');
  const dir = mkdtempSync(resolve(tmpdir(), 'web-page-roster-'));
  try {
    write(dir, 'index.html', '<meta name="table" content="./assets/table.json">');
    write(dir, 'assets/table.json', '{"map-view":{}}');
    write(dir, 'modules/index.js', `
      const table = document.querySelector('meta[name=table]').content;
      export const abi = 1, roster = await (await fetch(table)).json();
      export function create() {} export function setProps() {} export function destroy() {}
    `);
    expect(await webModuleTags(dir, '/mounted/', ['map-view'], true)).toEqual(['map-view']);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.each([false, true].flatMap(game => [null, WEB_TOOLCHAIN].map(toolchain => [game, toolchain])))('web receipts include external Cargo inputs (generated game: %s, toolchain: %s)', (game, toolchain) => {
  const dir = mkdtempSync(resolve(root, 'target/web-external-'));
  try {
    const shell = game ? 'app/.shells/web' : 'app/web', up = game ? '../../../' : '../../';
    write(dir, 'Cargo.toml', `[workspace]\nmembers=["${shell}"${game ? ',"app/.shells/gpu"' : ''}]\nresolver="2"\n`);
    write(dir, `${shell}/Cargo.toml`, '[package]\nname="fixture-web"\nversion="0.1.0"\nedition="2021"\n');
    // The app's own text: a picture, log or note beside app.json is no input unless the compiler read it.
    write(dir, `${shell}/src/lib.rs`, `pub const CONTENT: &str = include_str!("../${up}shared/content.contract");\npub const NOTE: &str = include_str!("../${up}app/content.txt");\n`);
    if (game) {
      write(dir, 'app/.shells/gpu/Cargo.toml', '[package]\nname="fixture-gpu"\nversion="0.1.0"\nedition="2021"\n');
      write(dir, 'app/.shells/gpu/src/lib.rs', '');
      write(dir, 'app/logic/src/lib.rs', '');
    }
    write(dir, `${game ? 'app/.shells/gpu' : shell}/build.rs`, `#[path="${up}shared/helper.rs"] mod helper;\nfn main() { helper::watch(); }\n`);
    const paths = [write(dir, 'shared/content.contract', 'original'),
      write(dir, 'shared/helper.rs', `pub fn watch() { println!("cargo:rerun-if-changed=${up}shared/config.json"); }\n`),
      write(dir, 'shared/config.json', '{}'), write(dir, 'app/content.txt', 'original')];
    const built = spawnSync('cargo', [...toolchain ? [`+${toolchain}`] : [], 'build', '--offline', '--target-dir', resolve(dir, 'target')], { cwd: dir, encoding: 'utf8' });
    expect(built.status, built.stderr).toBe(0);
    const metadata = JSON.parse(spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], { cwd: dir, encoding: 'utf8' }).stdout);
    const app = { dir: resolve(dir, 'app'), target: resolve(dir, 'target'), workspace: dir, manifest: game ? { game: {} } : {},
      crate: kind => `fixture-${kind}`, prepare: () => metadata };
    const inputRoots = webSourceRoots(app, false), inputs = webInputDigests(app, false, inputRoots);
    const dist = resolve(dir, 'dist');
    write(dist, '.exact-build.json', JSON.stringify({ inputs, inputRoots, inputsAt: Date.now() }));
    for (const path of paths) {
      const shown = game ? path : relative(root, path), before = readFileSync(path);
      expect(inputs[shown], shown).toBeString();
      expect(webChanges(dist, app).all).toEqual([]);
      const side = path.startsWith(app.dir + '/') ? 'app' : 'shared';
      writeFileSync(path, 'changed');
      expect(webChanges(dist, app)[side]).toContain(shown);
      rmSync(path);
      expect(webChanges(dist, app)[side]).toContain(shown);
      writeFileSync(path, before);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 60_000); // Each case builds its fixture with Cargo, cold.

test('web source discovery follows added, rewritten and removed Cargo records', () => {
  const dir = mkdtempSync(resolve(root, 'target/web-dep-inputs-'));
  const target = resolve(dir, 'target'), app = { dir, target, manifest: {} };
  const sourceNames = ['old', 'new', 'added', 'nested', 'removed', 'dropped', 'before', 'change', 'watch', 'ignored'];
  const unit = hash => `debug/build/exact-web-js/${hash.repeat(16)}`;
  const cross = 'wasm32-unknown-unknown/web';
  const dep = (subdir, source, file = 'exact_web_js.d') => write(dir, `target/${subdir}/${file}`,
    `exact_web_js: host/web-js/src/main.rs ${relative(root, resolve(dir, `${source}.rs`)).replaceAll(' ', '\\ ')}\n`);
  const inputs = () => webSourceRoots(app, false).map(entry => entry.file).filter(file => file?.startsWith(dir) && file.endsWith('.rs'));
  try {
    // A stamp is kept only once it is two seconds old: with the clock ahead, the first call keeps what it reads.
    const now = Date.now();
    setSystemTime(new Date(now + 5000));
    const sources = Object.fromEntries(sourceNames.map(name => [name, write(dir, `${name}.rs`, '')]));
    write(dir, 'target/debug/.cargo-lock', '');
    write(dir, `target/${cross}/.cargo-build-lock`, '');
    dep(`${unit('a')}/out`, 'old');
    dep(`${unit('b')}/out`, 'removed');
    const dropped = dep('debug', 'dropped', 'exact-web-js.d');
    const retimed = dep(`${unit('c')}/out`, 'before');
    mkdirSync(resolve(target, unit('d'), 'out'), { recursive: true });
    write(dir, `target/${unit('e')}/run/stdout`, `cargo:rerun-if-changed=${sources.watch}\n`);
    const obsolete = 'debug/build/exact-web-js-0123456789abcdef';
    write(dir, `target/${obsolete}/output`, `cargo:rerun-if-changed=${sources.ignored}\n`);
    for (const subdir of ['debug/deps', 'debug/.fingerprint', obsolete, `${unit('e')}/out`]) dep(subdir, 'ignored');
    // Use a whole-second mtime so that utimes can restore it exactly.
    const second = Math.ceil(now / 1000);
    utimesSync(retimed, second, second);
    const { mtimeMs, size } = statSync(retimed);
    expect(new Set(inputs())).toEqual(new Set([sources.old, sources.removed, sources.dropped, sources.before, sources.watch]));

    dep(`${unit('d')}/out`, 'added');
    dep(`${unit('a')}/out`, 'new');
    dep(cross, 'nested', 'exact-web-js.d');
    dep(`${unit('c')}/out`, 'change');
    utimesSync(retimed, mtimeMs / 1000, mtimeMs / 1000);
    expect(statSync(retimed)).toMatchObject({ mtimeMs, size });
    // Only directories below the fixture's target change, so its own listing is the kept one.
    rmSync(resolve(target, unit('b')), { recursive: true });
    rmSync(dropped);
    const updated = inputs();
    for (const name of ['added', 'new', 'nested', 'change', 'watch']) expect(updated, name).toContain(sources[name]);
    for (const name of ['old', 'removed', 'dropped', 'before', 'ignored']) expect(updated, name).not.toContain(sources[name]);
  } finally { setSystemTime(); rmSync(dir, { recursive: true, force: true }); }
});

test('a relocated warm proof refreshes roots and digests together', async () => {
  const dir = mkdtempSync(resolve(root, 'target/web-relocated-'));
  const original = resolve(dir, 'original'), snapshot = resolve(dir, 'snapshot'), dist = resolve(snapshot, 'dist');
  try {
    const manifest = { game: {} };
    write(original, 'logic/src/lib.rs', 'source');
    write(original, '.shells/.cargo/config.toml', '[build]\n');
    const app = { dir: original, manifest };
    const inputRoots = [...webSourceRoots(app, false), { file: resolve(original, '.shells/.cargo/config') }];
    write(original, 'dist/.exact-build.json', JSON.stringify({ inputs: webInputDigests(app, false, inputRoots), inputRoots }));
    cpSync(original, snapshot, { recursive: true });
    // Exercise the same relocation step the warm-build branch of the proof runs.
    const source = readFileSync(resolve(root, 'game/proof.mjs'), 'utf8');
    const from = source.indexOf("        const marker = resolve(dist, '.exact-build.json');");
    const to = source.indexOf('\n        return;', from);
    const { publicFileCards } = await import('./serve.mjs');
    const { closeFilesystemReader } = await import('../../scripts/filesystem.mjs');
    const bindings = { resolve, dist, readFileSync, writeFileSync, webInputDigests, webSourceRoots, appInfo: { dir: snapshot, manifest }, publicFileCards, closeFilesystemReader };
    await new (async function () {}).constructor(...Object.keys(bindings), source.slice(from, to))(...Object.values(bindings));
    rmSync(original, { recursive: true });
    expect(webChanges(dist, bindings.appInfo).all).toEqual([]);
    write(snapshot, 'logic/src/lib.rs', 'changed');
    expect(webChanges(dist, bindings.appInfo).app).toContain(resolve(snapshot, 'logic/src/lib.rs'));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// Whether a leaf is built and fresh is the test's to say, not the checkout's: a markdown leaf another command
// built would otherwise excuse the toolchain this asks for.
test.each(['rust', 'markdown', 'markdown-taken', 'motion', 'editor', 'flow', 'plain', 'gpu', 'gpu-ready', 'gpu-broken'])('JS prerequisites follow the %s artifacts', mode => {
  const dir = mkdtempSync(resolve(root, 'target/web-prerequisites-'));
  try {
    write(dir, 'app.json', JSON.stringify({ app: { id: 'com.exact.fixture', name: 'Fixture' }, name: 'fixture', rust: mode === 'rust' ? { module: { package: 'fixture-data' } } : false }));
    write(dir, 'app.contract', 'component App\n  text "ready"\n');
    if (mode.startsWith('gpu')) write(dir, 'gpu/src/lib.rs', '');
    const script = `
      import { mock } from 'bun:test';
      import { mkdirSync, writeFileSync } from 'node:fs';
      import { resolve } from 'node:path';
      import * as processes from 'node:child_process';
      const appPath = ${JSON.stringify(resolve(root, 'scripts/app.mjs'))};
      const actual = await import(appPath);
      mock.module(appPath, () => ({ ...actual,
        resolveApp: () => ({ hasGpu: true, manifest: {}, crate: kind => 'fixture-' + kind, target: ${JSON.stringify(resolve(dir, 'target'))} }),
        webToolchainEnv() { throw new Error('missing test rust-src'); } }));
      mock.module('node:child_process', () => ({ ...processes, spawnSync(command, args, options) {
        if (command === 'wasm-bindgen') return ${JSON.stringify(mode)} === 'gpu-ready' ? { status: 0 }
          : { status: ${mode === 'gpu-broken' ? 1 : 'null'}, error: { code: 'ENOENT' } };
        if (args.includes('js')) {
          const gen = args[args.indexOf('-o') + 1]; mkdirSync(gen, { recursive: true });
          writeFileSync(resolve(gen, 'app.js'), 'export const sources={};export const wait=0;');
          if (${JSON.stringify(mode)} !== 'plain' && ${JSON.stringify(mode)} !== 'rust') writeFileSync(resolve(gen, ${JSON.stringify(mode.replace('-taken', '') + '.flag')}), '');
          return { status: 0 };
        }
        return processes.spawnSync(command, args, options);
      } }));
      const modulePath = ${JSON.stringify(resolve(root, 'host/web-js/module.mjs'))};
      const modules = await import(modulePath);
      mock.module(modulePath, () => ({ ...modules, webCompiler() { return { cmd: 'fixture-compiler', pre: [], done() {} }; },
        leafTaken: () => ${JSON.stringify(mode.endsWith('-taken'))} }));
      process.argv = [process.execPath, ${JSON.stringify(resolve(root, 'host/web-js/build.mjs'))}, 'fixture', '--prerequisites', '--out', ${JSON.stringify(resolve(dir, 'out'))}];
      await import(${JSON.stringify(resolve(root, 'host/web-js/build.mjs'))});
    `;
    const checked = spawnSync(process.execPath, ['-e', script], { encoding: 'utf8', timeout: 30000, env: { ...process.env, EXACT_APP_DIR: dir } });
    if (['plain', 'gpu-ready', 'markdown-taken'].includes(mode)) expect(checked.status, checked.stderr).toBe(0);
    else { expect(checked.status).not.toBe(0); expect(checked.stderr).toContain(mode.startsWith('gpu') ? 'wasm-bindgen' : 'missing test rust-src'); }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.each(['ready', 'missing', 'broken'])('a clean game prepares its workspace before checking prerequisites (%s GPU tools)', tools => {
  const dir = mkdtempSync(resolve(root, 'target/web-game-order-'));
  const script = `
    import { mock } from 'bun:test';
    import * as processes from 'node:child_process';
    import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
    import { resolve } from 'node:path';
    import assert from 'node:assert/strict';
    const appPath = ${JSON.stringify(resolve(root, 'scripts/app.mjs'))};
    const actual = await import(appPath), run = processes.spawnSync, dir = ${JSON.stringify(dir)}, shells = resolve(dir, '.shells'), calls = [];
    assert.ok(!existsSync(shells));
    mock.module(appPath, () => ({ ...actual, resolveApp: () => ({ name: 'fixture', dir, target: resolve(dir, 'target'),
      manifest: { game: {} }, hasGpu: true, workspace: shells, crate: kind => 'fixture-' + kind,
      prepare() {
        calls.push('prepare'); mkdirSync(shells);
        return { workspace_root: shells,
          packages: ['web', 'gpu'].map(id => ({ id, name: 'fixture-' + id, manifest_path: resolve(shells, id, 'Cargo.toml') })),
          resolve: { nodes: ['web', 'gpu'].map(id => ({ id, deps: [] })) } };
      },
    }), webToolchainEnv(env) { assert.ok(existsSync(shells)); calls.push('toolchain'); return env; } }));
    mock.module('node:child_process', () => ({ ...processes, spawnSync(command, args, options) {
      if (command === 'wasm-bindgen') {
        assert.ok(existsSync(shells)); calls.push('wasm-bindgen');
        return { status: ${tools === 'ready' ? 0 : tools === 'broken' ? 1 : 'null'}, error: ${tools === 'missing' ? "{code:'ENOENT'}" : 'null'} };
      }
      if (command === 'cargo') {
        assert.ok(existsSync(shells), 'Cargo ran before the game workspace existed');
        assert.equal(args[0], 'metadata'); calls.push('metadata');
      }
      return run(command, args, options);
    } }));
    process.argv = [process.execPath, ${JSON.stringify(resolve(root, 'host/web/build.mjs'))}, 'fixture', '--check'];
    await import(${JSON.stringify(resolve(root, 'host/web/build.mjs'))});
    assert.deepEqual(calls, ['prepare', 'metadata', 'toolchain', 'wasm-bindgen']);
    assert.ok(!existsSync(resolve(dir, 'target/web-dist')));
    writeFileSync(resolve(dir, 'checked'), 'ready');
  `;
  try {
    const checked = spawnSync(process.execPath, ['-e', script], { encoding: 'utf8', timeout: 30_000 });
    if (tools === 'ready') {
      expect(checked.status, checked.stderr).toBe(0);
      expect(checked.stdout).toMatch(/web build prerequisites ready/);
      expect(existsSync(resolve(dir, 'checked'))).toBe(true);
    } else {
      expect(checked.status).not.toBe(0);
      expect(checked.stderr).toMatch(/wasm-bindgen unavailable/);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// The dev loop watches the directory roots (LLP 1153.003 D1.6).
test('web freshness follows data, render and GPU dependencies outside the app, and no crate that only depends on the data crate', () => {
  const dir = mkdtempSync(resolve(root, 'target/web-closure-')), appDir = resolve(dir, 'app');
  const write = (path, text) => { mkdirSync(dirname(resolve(dir, path)), { recursive: true }); writeFileSync(resolve(dir, path), text); };
  // Each crate's directory, its package and the directory of the crate it depends on. `app/module` stands for the
  // wrapper a build generates around the data crate: a build output that nothing the build names depends on.
  const crates = [['app/web', 'fixture-web'], ['app/linux', 'fixture-linux', 'render-input'], ['app/gpu', 'fixture-gpu', 'gpu-input'],
    ['app/gpu-addon', 'fixture-gpu-addon', 'addon-input'], ['app/data', 'fixture-data', 'data-input'], ['app/module', 'fixture-module', 'app/data'],
    ...['render-input', 'gpu-input', 'addon-input', 'data-input'].map(name => [name, name])];
  const packages = new Map(crates.map(([at, name]) => [at, name]));
  try {
    write('Cargo.toml', `[workspace]\nresolver="2"\nmembers=${JSON.stringify(crates.map(([at]) => at))}\n`);
    for (const [at, name, needs] of crates) {
      write(`${at}/Cargo.toml`, `[package]\nname="${name}"\nversion="0.1.0"\nedition="2021"\n` +
        (needs ? `[dependencies]\n${packages.get(needs)}={path=${JSON.stringify(resolve(dir, needs))}}\n` : ''));
      write(`${at}/src/lib.rs`, 'pub fn source() {}\n');
    }
    write('app/linux/src/bin/fixture-render.rs', 'fn main() {}\n');
    const metadata = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], { cwd: dir, encoding: 'utf8' });
    expect(metadata.status).toBe(0);
    const manifest = { rust: { data: { crate: 'fixture-data', type: 'fixture_data::Data' } }, gpu: { modules: { addon: ['addon'] } } };
    const app = { dir: appDir, workspace: dir, manifest, crate: kind => `fixture-${kind}` };
    const dist = resolve(dir, 'dist'); mkdirSync(dist);
    for (const js of [true, false]) {
      const inputRoots = webSourceRoots(app, js), inputs = webInputDigests(app, js, inputRoots);
      const watched = inputRoots.filter(root => typeof root === 'string');
      expect(watched).toContain(resolve(dir, 'data-input'));
      expect(watched).not.toContain(resolve(appDir, 'module'));
      write('dist/.exact-build.json', JSON.stringify({ target: js ? 'js' : 'wasm', inputs, inputRoots, inputsAt: Date.now() }));
      const drive = { ...app, get workspace() { throw new Error('a drive queried Cargo'); } };
      expect(inputs['host/web-js/src/main.rs']).toBeString();
      expect(webChanges(dist, drive).all).toEqual([]);
      for (const crate of ['render-input', 'gpu-input', 'addon-input', 'data-input']) {
        const path = resolve(dir, crate, 'src/lib.rs');
        const shown = path.slice(root.length + 1);
        expect(inputs[shown]).toBeString();
        writeFileSync(path, 'pub fn changed() {}\n');
        expect(webChanges(dist, drive).shared).toContain(shown);
        writeFileSync(path, 'pub fn source() {}\n');
        expect(webChanges(dist, drive).all).toEqual([]);
        rmSync(path);
        expect(webChanges(dist, drive).shared).toContain(shown);
        writeFileSync(path, 'pub fn source() {}\n');
      }
      const entry = resolve(appDir, 'linux/src/bin/fixture-render.rs');
      writeFileSync(entry, 'fn main() { panic!(); }\n');
      expect(webChanges(dist, drive).app).toContain(entry.slice(root.length + 1));
      writeFileSync(entry, 'fn main() {}\n');
      write('dist/.exact-build.json', JSON.stringify({ target: js ? 'js' : 'wasm', inputs, inputsAt: Date.now() }));
      expect(webChanges(dist, drive).all).toEqual([resolve(dir, 'dist/.exact-build.json').slice(root.length + 1)]);
      write('render-input/src/lib.rs', 'pub fn changed() {}\n');
      expect(webChanges(dist, drive).all).toEqual([resolve(dir, 'dist/.exact-build.json').slice(root.length + 1)]);
      write('render-input/src/lib.rs', 'pub fn source() {}\n');
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 30_000);

test('a web marker without digests checks backend selection by time', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'web-marker-time-')), dist = resolve(dir, 'dist');
  const marker = resolve(dist, '.exact-build.json'), selection = resolve(dir, '.exact/backend-origin');
  // After every shared source was last written: those are checked by time too.
  const now = Date.now(), app = { dir, manifest: {} }, before = new Date(now + 30_000), built = new Date(now + 60_000), after = new Date(now + 90_000);
  try {
    mkdirSync(dist); mkdirSync(resolve(dir, '.exact'));
    writeFileSync(marker, JSON.stringify({ target: 'js' })); utimesSync(marker, built, built);
    expect(webChanges(dist, app).all).toEqual([]);
    writeFileSync(selection, 'http://127.0.0.1:4412'); utimesSync(selection, before, before);
    expect(webChanges(dist, app).all).toEqual([]);
    utimesSync(selection, after, after);
    expect(webChanges(dist, app).app).toEqual([selection]);
    rmSync(selection);
    expect(webChanges(dist, app).all).toEqual([]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a web marker without roots checks the shared runtime by time, as the dev loop writes it', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'web-dev-marker-')), dist = resolve(dir, 'dist'), marker = resolve(dist, '.exact-build.json');
  try {
    mkdirSync(dist);
    writeFileSync(marker, JSON.stringify({ exactBuild: 1, target: 'js' }));
    const later = new Date(Date.now() + 60_000); utimesSync(marker, later, later);
    expect(webChanges(dist, { dir, manifest: {} }).all).toEqual([]);
    // Built before the runtime's sources were last written: host/web-js/rt.js changed since.
    utimesSync(marker, new Date(10_000), new Date(10_000));
    expect(webChanges(dist, { dir, manifest: {} }).shared).toContain('host/web-js/rt.js');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// expo/exact#415: what a build writes under the app is no source of it, wherever Cargo's target directory is, so a
// build's receipt and `serve` list the same sources before and after it.
test('the sources a receipt lists leave out the build output, dependencies and Cargo\'s target directory', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'web-sources-')), out = resolve(dir, 'dist'), was = process.env.CARGO_TARGET_DIR;
  try {
    write(dir, 'app.contract', 'component App\n  view\n    text "a"\n');
    write(dir, 'assets/a.txt', 'a');
    process.env.CARGO_TARGET_DIR = resolve(dir, 'build');
    const before = appSources(dir, out);
    for (const file of ['build/web-js-dev-stage/0123/app.js', 'target/debug/x', 'node_modules/p/index.js', 'dist/index.html', 'dist.gen/x/app.js', 'app.contract.d.ts', '.exact/x'])
      write(dir, file, 'x');
    expect(appSources(dir, out).digest).toBe(before.digest);
    // The app named through a link, and the output by its real path (as `web-build --out` names it): the same files.
    const link = `${dir}-link`;
    symlinkSync(dir, link);
    try { expect(appSources(link, resolve(realpathSync(dir), 'dist')).digest).toBe(before.digest); } finally { rmSync(link, { force: true }); }
    write(dir, 'assets/b.txt', 'b');
    const added = appSources(dir, out).digest;
    rmSync(resolve(dir, 'assets/a.txt'));
    expect([added === before.digest, appSources(dir, out).digest === added]).toEqual([false, false]);
  } finally {
    if (was === undefined) delete process.env.CARGO_TARGET_DIR; else process.env.CARGO_TARGET_DIR = was;
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a wasm build's app.version.json carries the bake's version and whether its trust is production", () => {
  expect(JSON.parse(versionFile({ version: '2.3.4', buildNumber: '56', trust: 'production', seq: 0 }))).toEqual({ version: '2.3.4', buildNumber: '56', production: true });
  expect(JSON.parse(versionFile({ version: '', buildNumber: '', trust: 'development' }))).toEqual({ version: '', buildNumber: '', production: false });
  expect(versionFile({ version: '1', buildNumber: '1', trust: 'development' }).endsWith('}\n')).toBe(true);
});

// expo/exact#812: a dev-only bin in a dependency crate (and another build's dep-info for it)
// is not an input of the web build.
test('web freshness ignores dev-only bins and foreign dep-info in GPU dependencies', () => {
  const dir = mkdtempSync(resolve(root, 'target/web-devbin-')), appDir = resolve(dir, 'app');
  const put = (path, text) => { mkdirSync(dirname(resolve(dir, path)), { recursive: true }); writeFileSync(resolve(dir, path), text); };
  try {
    put('Cargo.toml', '[workspace]\nresolver="2"\nmembers=["app/web","app/gpu","physics"]\n');
    put('app/web/Cargo.toml', '[package]\nname="devbin-web"\nversion="0.1.0"\nedition="2021"\n');
    put('app/web/src/lib.rs', 'pub fn web() {}\n');
    put('app/gpu/Cargo.toml', '[package]\nname="devbin-gpu"\nversion="0.1.0"\nedition="2021"\n[dependencies]\nphysics={path="../../physics"}\n[[bin]]\nname="gallery-trace"\npath="src/bin/gallery-trace.rs"\n');
    put('app/gpu/src/lib.rs', 'pub fn gpu() { physics::step(); }\n');
    put('app/gpu/src/bin/gallery-trace.rs', 'fn main() {}\n');
    put('physics/Cargo.toml', '[package]\nname="physics"\nversion="0.1.0"\nedition="2021"\n[features]\ntrace=[]\n[[bin]]\nname="trace"\npath="src/bin/trace.rs"\nrequired-features=["trace"]\n');
    put('physics/src/lib.rs', 'pub fn step() {}\n');
    put('physics/src/bin/trace.rs', 'fn main() {}\n');
    put('physics/src/bin/extra.rs', 'pub fn extra() {}\n');
    // Simulate a prior native build of `trace` leaving dep-info in target/debug.
    put('target/debug/.cargo-lock', '');
    put('target/debug/trace.d', `target/debug/trace: ${resolve(dir, 'physics/src/bin/trace.rs')} ${resolve(dir, 'physics/src/bin/extra.rs')}\n`);
    const meta = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], { cwd: dir, encoding: 'utf8' });
    expect(meta.status).toBe(0);
    const app = { dir: appDir, workspace: dir, target: resolve(dir, 'target'), manifest: {}, crate: kind => `devbin-${kind}` };
    const dist = resolve(dir, 'dist'); mkdirSync(dist);
    const inputRoots = webSourceRoots(app, false), inputs = webInputDigests(app, false, inputRoots);
    put('dist/.exact-build.json', JSON.stringify({ target: 'wasm', inputs, inputRoots, inputsAt: Date.now() }));
    const traceShown = resolve(dir, 'physics/src/bin/trace.rs').slice(root.length + 1);
    const galleryShown = resolve(dir, 'app/gpu/src/bin/gallery-trace.rs').slice(root.length + 1);
    const libShown = resolve(dir, 'physics/src/lib.rs').slice(root.length + 1);
    expect(inputs[traceShown]).toBeUndefined();
    expect(inputs[galleryShown]).toBeUndefined();
    expect(inputs[libShown]).toBeString();
    const drive = { ...app, get workspace() { throw new Error('a drive queried Cargo'); } };
    writeFileSync(resolve(dir, 'physics/src/bin/trace.rs'), 'fn main() { println!("edit"); }\n');
    writeFileSync(resolve(dir, 'app/gpu/src/bin/gallery-trace.rs'), 'fn main() { println!("edit"); }\n');
    expect(webChanges(dist, drive).all).toEqual([]);
    writeFileSync(resolve(dir, 'physics/src/lib.rs'), 'pub fn step() { let _ = 1; }\n');
    expect(webChanges(dist, drive).shared).toContain(libShown);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
