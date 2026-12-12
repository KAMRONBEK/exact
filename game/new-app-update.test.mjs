import { test } from 'bun:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { applyPattern, createApp } from './new.mjs';
import { dependencyTables, editManifest, reconcileAuthoredHosts, replaceFileAtomically, updateManifests, updateScaffold } from './update-manifests.mjs';
import { copiedBuildScripts, ensureShells, settleLock } from '../scripts/app-shells.mjs';
import { linkCheckout, pathWithin, useShellCheckout } from '../scripts/paths.mjs';
import { APPLE_BUILD_SCRIPT, EARLIER_APPLE_BUILD_SCRIPT, androidLinkable } from '../scripts/linked-plan.mjs';
import { ANDROID_TARGET } from '../scripts/android-abi.mjs';
import { PINNED_RUST, pathFrom, resolveApp } from '../scripts/app.mjs';
import { APP_ANDROID_LOCK_COMMAND } from '../scripts/android-maven.mjs';
import { takeLock } from '../host/web/build-lock.mjs';

const root = resolve(import.meta.dir, '..');
const sqlite = 'vendor/ibex/crates/ibex2-sqlite';
const target = 'cfg(target_os = "macos")';
const scopes = ['dependencies', `target.'${target}'.dependencies`, 'workspace.dependencies'];
const dependencies = (doc, scope) => scope === scopes[0] ? doc.dependencies : scope === scopes[1] ? doc.target[target].dependencies : doc.workspace.dependencies;
const write = (file, text) => { mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, text); };
const packageText = (name, path = 'lib.rs') => `[package]\nname = "${name}"\nversion = "0.1.0"\nedition = "2021"\n[lib]\npath = "${path}"\n`;

const refreshGradleLock = `so run \`${APP_ANDROID_LOCK_COMMAND}\` to refresh the app's Gradle lock.`;
const androidLockNotice = `Exact's Android dependency files changed, ${refreshGradleLock}`;
const unknownPinNotice = `Exact could not compare Android dependency files with the previous checkout, ${refreshGradleLock}`;

function captureNotice(fn) {
  const lines = [], original = console.log;
  console.log = (...args) => lines.push(args.join(' '));
  let error = null;
  try { fn(); }
  catch (caught) { error = caught; }
  finally { console.log = original; }
  return { error, advice: lines.filter(line => line.includes(APP_ANDROID_LOCK_COMMAND)) };
}

function withEnv(env, fn) {
  const saved = { ...process.env };
  for (const key of Object.keys(process.env)) if (!Object.hasOwn(env, key)) delete process.env[key];
  Object.assign(process.env, env);
  try {
    return fn();
  } finally {
    for (const key of Object.keys(process.env)) if (!Object.hasOwn(saved, key)) delete process.env[key];
    Object.assign(process.env, saved);
  }
}

function updateTestEnv(dir) {
  const gitConfig = resolve(dir, 'fixture.gitconfig');
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !/^(?:GIT_|EXACT)/i.test(key)),
  );
  const safeRoot = process.platform === 'win32' ? realpathSync(root).replaceAll('\\', '/') : realpathSync(root);
  const configured = spawnSync('git', ['config', '--file', gitConfig, '--add', 'safe.directory', safeRoot], { cwd: dir, env, encoding: 'utf8' });
  assert.equal(configured.status, 0, configured.stderr);
  return {
    ...env,
    EXACT_FEEDBACK: '0',
    CARGO_NET_OFFLINE: 'true',
    GIT_CONFIG_GLOBAL: gitConfig,
    GIT_CONFIG_SYSTEM: gitConfig,
    GIT_CONFIG_NOSYSTEM: '1',
  };
}

function androidUpdateContext(env) {
  const hasCommit = ref => spawnSync('git', ['-C', root, '--git-dir=.git', 'cat-file', '-e', `${ref}^{commit}`], { env, encoding: 'utf8' }).status === 0;
  const rev = ref => {
    const result = spawnSync('git', ['-C', root, '--git-dir=.git', 'rev-parse', ref], { env, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  const head = rev('HEAD');
  // Keep checkoutHead() working when the checkout is owned by another user.
  const differentOwner = spawnSync('git', ['-C', root, 'rev-parse', 'HEAD'], {
    env: { ...env, GIT_TEST_ASSUME_DIFFERENT_OWNER: '1' },
    encoding: 'utf8',
  });
  assert.equal(differentOwner.status, 0, differentOwner.stderr);
  assert.equal(differentOwner.stdout.trim(), head);
  const fullHistory = hasCommit('80b1a2613~1');
  return {
    head,
    changedPin: fullHistory ? rev('80b1a2613~1') : 'f'.repeat(40),
    expectedNotice: fullHistory ? androidLockNotice : unknownPinNotice,
  };
}

test('createApp --update advises refreshing the Gradle lock when writing a new pin, including in authored workspaces', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-android-pin-')));
  const app = resolve(parent, 'app');
  try {
    const env = updateTestEnv(parent);
    withEnv(env, () => {
      const { head, changedPin, expectedNotice } = androidUpdateContext(env);
      createApp(app, { with: ['android'] });
      const manifest = resolve(app, 'app.json'), lock = resolve(app, 'gradle.lockfile'), launcher = resolve(app, 'exact.mjs');
      const android = JSON.parse(readFileSync(manifest, 'utf8'));
      const scaffold = readFileSync(launcher, 'utf8');
      const record = (recorded, suffix = '') => writeFileSync(launcher, scaffold.replace(/^const commit = .*;$/m, `const commit = ${JSON.stringify(recorded)};`) + suffix);
      const pin = () => /^const commit = (.*);$/m.exec(readFileSync(launcher, 'utf8'))?.[1];

      for (const [label, recorded, host, locked, expected] of [
        ['changed checkout pin', changedPin, android.host, true, [expectedNotice]],
        ['same commit', head, android.host, true, []],
        ['no Android host', changedPin, { linux: {} }, true, []],
        ['no Gradle lock', changedPin, android.host, false, []],
        ['no recorded commit', null, android.host, true, [unknownPinNotice]],
        ['commit missing from checkout', 'f'.repeat(40), android.host, true, [unknownPinNotice]],
      ]) {
        writeFileSync(manifest, JSON.stringify({ ...android, host }));
        if (locked) writeFileSync(lock, 'empty=\n');
        else rmSync(lock, { force: true });
        record(recorded, label === 'same commit' ? '\n// older launcher\n' : '');
        const { error, advice } = captureNotice(() => createApp(app, { update: true }));
        assert.equal(error, null, `${label}: ${error?.message}`);
        assert.deepEqual(advice, expected, label);
        assert.equal(pin(), JSON.stringify(head), label);
      }

      // CRLF launchers keep their recorded commit comparison instead of falling back to unknown-pin advice.
      writeFileSync(launcher, scaffold.replace(/^const commit = .*;$/m, `const commit = ${JSON.stringify(changedPin)};`).replaceAll('\n', '\r\n'));
      const crlf = captureNotice(() => createApp(app, { update: true }));
      assert.equal(crlf.error, null, crlf.error?.message);
      assert.deepEqual(crlf.advice, [expectedNotice]);
      assert.equal(pin(), JSON.stringify(head));

      // Non-authored --without android / --with android honour the requested host change.
      record(changedPin);
      const removed = captureNotice(() => createApp(app, { update: true, without: 'android' }));
      assert.equal(removed.error, null, removed.error?.message);
      assert.deepEqual(removed.advice, []);
      record(changedPin);
      const added = captureNotice(() => createApp(app, { update: true, with: ['android'] }));
      assert.equal(added.error, null, added.error?.message);
      assert.deepEqual(added.advice, [expectedNotice]);

      // Authored Cargo workspace: preserve origin/main write order while matching the final host state.
      const authored = resolve(parent, 'authored');
      createApp(authored, { with: ['linux'] });
      const aManifest = resolve(authored, 'app.json'), aLock = resolve(authored, 'gradle.lockfile'), aLauncher = resolve(authored, 'exact.mjs');
      const aScaffold = readFileSync(aLauncher, 'utf8');
      const aRecord = recorded => writeFileSync(aLauncher, aScaffold.replace(/^const commit = .*;$/m, `const commit = ${JSON.stringify(recorded)};`));
      const aPin = () => /^const commit = (.*);$/m.exec(readFileSync(aLauncher, 'utf8'))?.[1];
      write(resolve(authored, 'Cargo.toml'), '[workspace]\nmembers = ["linux"]\nresolver = "2"\n[workspace.package]\nedition = "2021"\nversion = "0.1.0"\nlicense = "MIT"\n');
      write(resolve(authored, 'linux/Cargo.toml'), packageText('authored-linux', 'src/lib.rs'));
      write(resolve(authored, 'linux/src/lib.rs'), '');
      cpSync(resolve(root, 'Cargo.lock'), resolve(authored, 'Cargo.lock'));
      writeFileSync(aLock, 'empty=\n');

      aRecord(changedPin);
      const authAdded = captureNotice(() => createApp(authored, { update: true, with: ['android'] }));
      assert.equal(authAdded.error, null, authAdded.error?.message);
      assert.deepEqual(authAdded.advice, [expectedNotice]);
      assert.equal(aPin(), JSON.stringify(head));

      // A read-only launcher fails before --without android removes the crate or manifest entry.
      if (process.platform === 'win32' || process.getuid?.() !== 0) {
        aRecord(changedPin);
        chmodSync(aLauncher, 0o444);
        try {
          const readOnly = captureNotice(() => createApp(authored, { update: true, without: 'android' }));
          assert.ok(readOnly.error, 'expected read-only launcher write to throw');
          assert.match(readOnly.error.message, /EACCES|EPERM/);
          assert.deepEqual(readOnly.advice, []);
          assert.equal(aPin(), JSON.stringify(changedPin));
          assert.ok(existsSync(resolve(authored, 'android/Cargo.toml')));
          assert.ok('android' in (JSON.parse(readFileSync(aManifest, 'utf8')).host ?? {}));
        } finally {
          chmodSync(aLauncher, 0o755);
        }
      }

      // A failing --without android writes the pin and rolls back the manifest/crate, so the notice still fires.
      const cargo = resolve(authored, 'Cargo.toml'), originalCargo = readFileSync(cargo, 'utf8');
      writeFileSync(cargo, `${originalCargo}\n[workspace]\n`);
      aRecord(changedPin);
      const refused = captureNotice(() => createApp(authored, { update: true, without: 'android' }));
      assert.ok(refused.error, 'expected malformed Cargo.toml to fail --without android');
      assert.deepEqual(refused.advice, [expectedNotice]);
      assert.equal(aPin(), JSON.stringify(head));
      assert.ok(existsSync(resolve(authored, 'android/Cargo.toml')));
      assert.ok('android' in (JSON.parse(readFileSync(aManifest, 'utf8')).host ?? {}));
      writeFileSync(cargo, originalCargo);

      aRecord(changedPin);
      const authRemoved = captureNotice(() => createApp(authored, { update: true, without: 'android' }));
      assert.equal(authRemoved.error, null, authRemoved.error?.message);
      assert.deepEqual(authRemoved.advice, []);
      assert.equal(aPin(), JSON.stringify(head));
    });
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('CLI update and new --update emit the Gradle lock notice on success and before manifest errors', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-android-cli-update-')));
  const app = resolve(parent, 'app');
  try {
    const env = updateTestEnv(parent);
    const launch = (entry, args) => spawnSync(process.execPath, [entry, ...args], { cwd: app, env, encoding: 'utf8' });
    const advice = result => {
      assert.doesNotMatch(result.stderr, /android --write-locks/);
      return result.stdout.split('\n').filter(line => line.includes(APP_ANDROID_LOCK_COMMAND));
    };
    withEnv(env, () => {
      const { head, changedPin, expectedNotice } = androidUpdateContext(env);
      createApp(app, { with: ['android'] });
      const manifest = resolve(app, 'app.json'), lock = resolve(app, 'gradle.lockfile'), launcher = resolve(app, 'exact.mjs');
      const android = JSON.parse(readFileSync(manifest, 'utf8'));
      const scaffold = readFileSync(launcher, 'utf8');
      const record = recorded => writeFileSync(launcher, scaffold.replace(/^const commit = .*;$/m, `const commit = ${JSON.stringify(recorded)};`));
      const pin = () => /^const commit = (.*);$/m.exec(readFileSync(launcher, 'utf8'))?.[1];
      writeFileSync(lock, 'empty=\n');

      // `bun exact.mjs update` emits the notice and still prints `run bun install` before a later manifest refusal throws.
      record(changedPin);
      const pkg = resolve(app, 'package.json');
      writeFileSync(pkg, '{"dependencies":{"@exact/motion":"file:../old-sdk/packages/motion"}}\n');
      writeFileSync(manifest, JSON.stringify({ ...android, host: { android: { ...android.host.android, unknownKey: true } } }));
      const invalid = launch(launcher, ['update']);
      assert.equal(invalid.status, 1, invalid.stdout + invalid.stderr);
      assert.match(invalid.stderr, /host\.android\.unknownKey/);
      assert.deepEqual(advice(invalid), [expectedNotice]);
      assert.equal(pin(), JSON.stringify(head));
      assert.match(invalid.stdout, /package\.json.*run bun install/);
      const motion = JSON.parse(readFileSync(pkg, 'utf8')).dependencies['@exact/motion'];
      assert.notEqual(motion, 'file:../old-sdk/packages/motion');
      assert.ok(existsSync(resolve(app, motion.slice('file:'.length), 'package.json')), motion);

      // Restoring app.json: retry sees the already-advanced pin and stays silent; both CLI entry points advise when pin moves.
      writeFileSync(manifest, JSON.stringify(android));
      const retried = launch(launcher, ['update']);
      assert.equal(retried.status, 0, retried.stdout + retried.stderr);
      assert.deepEqual(advice(retried), []);
      assert.equal(pin(), JSON.stringify(head));

      record(changedPin);
      const cliUpdate = launch(launcher, ['update']);
      assert.equal(cliUpdate.status, 0, cliUpdate.stdout + cliUpdate.stderr);
      assert.deepEqual(advice(cliUpdate), [expectedNotice]);
      assert.equal(pin(), JSON.stringify(head));

      record(changedPin);
      const scaffoldUpdate = launch(resolve(root, 'scripts/exact.mjs'), ['new', app, '--update']);
      assert.equal(scaffoldUpdate.status, 0, scaffoldUpdate.stdout + scaffoldUpdate.stderr);
      assert.deepEqual(advice(scaffoldUpdate), [expectedNotice]);
      assert.equal(pin(), JSON.stringify(head));
    });
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 180_000);

test('SDK-named app folders keep one crate identity through update, regeneration and renaming', () => {
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const parent = mkdtempSync(resolve(root, 'target/app-identity-'));
  try {
    for (const [index, folder, title, name] of [
      [0, 'exact', 'Everbloom', 'everbloom'],
      [1, 'exact-js', 'Éver Bloom!', 'ever-bloom'],
      [2, 'exact', 'Exact_JS', 'exact-js-app'],
      [3, 'exact', '123 Garden', 'app-123-garden'],
      [4, 'exact', '🌱', 'app'],
      [5, 'exact', undefined, 'exact-app'],
    ]) {
      let dir = resolve(parent, String(index), folder);
      createApp(dir, { title, with: ['ios', 'linux'] });
      const pkg = () => JSON.parse(readFileSync(resolve(dir, 'package.json'), 'utf8'));
      assert.equal(pkg().name, name);
      assert.match(applyPattern(dir, 'one-screen').said, /^one-screen: wrote/);
      for (let pass = 0; pass < 3; pass++) {
        if (pass === 1) {
          const manifest = JSON.parse(readFileSync(resolve(dir, 'app.json'), 'utf8'));
          manifest.name = manifest.app.name = 'Changed Display Name';
          writeFileSync(resolve(dir, 'app.json'), JSON.stringify(manifest));
          const moved = resolve(parent, String(index), 'Exact Feature');
          renameSync(dir, moved);
          dir = moved;
        }
        createApp(dir, { update: true });
        assert.match(readFileSync(resolve(dir, 'exact.mjs'), 'utf8'), new RegExp(`name: "${name}",`));
        const { workspace, crates } = ensureShells(dir);
        assert.deepEqual(crates, ['web', 'apple', 'linux']);
        for (const kind of crates) {
          const doc = Bun.TOML.parse(readFileSync(resolve(workspace, kind, 'Cargo.toml'), 'utf8'));
          assert.equal(doc.package.name, `${name}-${kind}`);
          assert.equal(resolveApp(dir).crate(kind), doc.package.name);
        }
        assert.equal(ensureShells(dir).wrote, false);
        rmSync(workspace, { recursive: true, force: true });
      }
      assert.equal(pkg().name, name);
    }
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('authored crate names win over the package name and an SDK-named directory', () => {
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const parent = mkdtempSync(resolve(root, 'target/app-identity-'));
  try {
    const made = resolve(parent, 'original'), moved = resolve(parent, 'exact');
    createApp(made, { with: ['ios'] });
    const { workspace, crates } = ensureShells(made);
    for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...crates]) {
      cpSync(resolve(workspace, entry), resolve(made, entry), { recursive: true });
    }
    rmSync(workspace, { recursive: true, force: true });
    for (const kind of crates) {
      const file = resolve(made, kind, 'Cargo.toml');
      writeFileSync(file, readFileSync(file, 'utf8').replace(`original-${kind}`, `authored-${kind}`));
    }
    renameSync(made, moved);
    for (let pass = 0; pass < 2; pass++) {
      createApp(moved, { update: true, with: ['linux', 'android'] });
      assert.match(readFileSync(resolve(moved, 'exact.mjs'), 'utf8'), /name: "authored",/);
      for (const kind of ['web', 'apple', 'linux', 'android']) {
        const doc = Bun.TOML.parse(readFileSync(resolve(moved, kind, 'Cargo.toml'), 'utf8'));
        assert.equal(doc.package.name, `authored-${kind}`);
        assert.equal(resolveApp(moved).crate(kind), doc.package.name);
      }
    }
    assert.equal(JSON.parse(readFileSync(resolve(moved, 'package.json'), 'utf8')).name, 'original');
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('update adds Linux and Android hosts for the data sources the app declares', () => {
  const scratch = mkdtempSync(resolve(tmpdir(), 'exact-update-data-'));
  try {
    for (const mixed of [false, true]) {
      const dir = resolve(scratch, mixed ? 'mixed' : 'rust');
      createApp(dir, { with: ['android'] });
      if (!mixed) rmSync(resolve(dir, 'app.ts'));
      const manifest = JSON.parse(readFileSync(resolve(dir, 'app.json'), 'utf8'));
      manifest.rust = { data: { crate: 'pins-data', type: 'pins_data::Pins', source: 'pins_data::Pins::new(3)' } };
      manifest.deploy.store.android = 'A';
      write(resolve(dir, 'app.json'), JSON.stringify(manifest));
      write(resolve(dir, 'Cargo.toml'), '[workspace]\nmembers = ["logic"]\nresolver = "2"\n[workspace.package]\nedition = "2021"\nversion = "0.1.0"\nlicense = "MIT"\n');
      write(resolve(dir, 'logic/Cargo.toml'), packageText('pins-data'));
      write(resolve(dir, 'logic/lib.rs'), '');

      createApp(dir, { update: true });
      for (const kind of ['linux', 'android']) {
        const read = file => readFileSync(resolve(dir, kind, file), 'utf8');
        const deps = Bun.TOML.parse(read('Cargo.toml'));
        assert.equal(deps['build-dependencies']['pins-data']?.path, '../logic');
        const runtime = deps.dependencies ?? deps.target['cfg(target_os = "android")'].dependencies;
        assert.equal(runtime['pins-data'].path, '../logic');
        assert.equal('exact-js' in runtime, mixed);
        assert.equal('exact-painted-update' in runtime, kind === 'android');
        assert.match(read('build.rs'), /pins_data::Pins::new\(3\)/);
        assert.match(read('build.rs'), mixed ? /exact_js_bake::build_beside/ : /exact_bake::host::app/);
      }
    }
  } finally { rmSync(scratch, { recursive: true, force: true }); }
}, 60_000);

function withIsolatedCargoEnv(scratch, fn) {
  const realHome = process.env.CARGO_HOME || resolve(homedir(), '.cargo');
  const cargoHome = resolve(scratch, 'cargo-home');
  mkdirSync(cargoHome, { recursive: true });
  for (const entry of ['registry', 'git', 'bin', 'hermes-lean-sys']) {
    const src = resolve(realHome, entry);
    if (existsSync(src)) symlinkSync(realpathSync(src), resolve(cargoHome, entry), 'junction');
  }
  const env = { ...process.env, CARGO_HOME: cargoHome };
  delete env.CARGO_RESOLVER_LOCKFILE_PATH;
  return withEnv(env, fn);
}

test('update --with linux on an authored web-only workspace sets deploy.store.linux = "0" while keeping the stock shell gate-eligible', () => {
  const scratch = mkdtempSync(resolve(tmpdir(), 'exact-update-with-linux-'));
  try {
    withIsolatedCargoEnv(scratch, () => {
      const dir = resolve(scratch, 'web-only');
      createApp(dir);
      const { workspace, crates } = ensureShells(dir);
      for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...crates]) {
        cpSync(resolve(workspace, entry), resolve(dir, entry), { recursive: true });
      }
      rmSync(workspace, { recursive: true, force: true });

      createApp(dir, { update: true, with: ['linux'] });
      const manifest = JSON.parse(readFileSync(resolve(dir, 'app.json'), 'utf8'));
      assert.equal(manifest.deploy?.store?.linux, '0');
      const linuxDoc = Bun.TOML.parse(readFileSync(resolve(dir, 'linux/Cargo.toml'), 'utf8'));
      assert.ok(linuxDoc['build-dependencies']?.['exact-update-trust-gate']?.path);
      assert.equal(linuxDoc.dependencies?.['exact-update-trust-gate'], undefined);
      assert.equal(linuxDoc.target?.['cfg(unix)']?.dependencies?.['exact-update-trust-gate'], undefined);
      assert.equal(linuxDoc.features?.['update-trust-gate'], undefined);
      assert.match(readFileSync(resolve(dir, 'linux/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      assert.doesNotMatch(readFileSync(resolve(dir, 'linux/src/main.rs'), 'utf8'), /exact_update_trust_gate/);
    });
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}, 60_000);

test('update reconciles exact-update-trust-gate in [build-dependencies] on stock authored TypeScript shells, honors Rust 2015, workspace-inherited exact-js-bake, read-only build.rs, and skips custom/build_beside/rust.data scripts', () => {
  const scratch = mkdtempSync(resolve(tmpdir(), 'exact-update-reconcile-gate-'));
  const jsBakePath = resolve(root, 'js/bake');
  const stripGate = text => text
    .replace(/^\[build-dependencies\.exact-update-trust-gate\]\n(?:[^\n[]+\n)*/gm, '')
    .replace(/^exact-update-trust-gate = [^\n]+\n/gm, '');
  const stripGateExtern = text => text
    .replace(/^extern crate exact_update_trust_gate as _;\n+/gm, '')
    .replace(/\n+extern crate exact_update_trust_gate as _;\n*$/m, '\n');
  const stripJsBake = text => text.replace(/^exact-js-bake = [^\n]+\n/gm, '');
  const copyAuthored = (dir, opts, store) => {
    createApp(dir, opts);
    const manifestPath = resolve(dir, 'app.json');
    const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
    manifest.deploy = { ...manifest.deploy, store };
    writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + '\n');
    const { workspace, crates } = ensureShells(dir);
    for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...crates]) {
      cpSync(resolve(workspace, entry), resolve(dir, entry), { recursive: true });
    }
    rmSync(workspace, { recursive: true, force: true });
    return { manifestPath, manifest };
  };
  try {
    withIsolatedCargoEnv(scratch, () => {
      // 1. Existing stock authored TypeScript shells gain [build-dependencies] exact-update-trust-gate
      // and `extern crate exact_update_trust_gate as _;` in build.rs (never editing src/lib.rs or src/main.rs),
      // even while deploy.store is "0", so toggling "0" -> "A" enforces early admission without another update.
      const stock = resolve(scratch, 'stock');
      copyAuthored(stock, { with: ['ios', 'macos', 'linux', 'android'] }, { web: '0', android: '0', linux: '0', ios: '0', macos: '0' });
      const origRoots = {};
      for (const [kind, srcRel] of [['android', 'src/lib.rs'], ['linux', 'src/main.rs'], ['apple', 'src/lib.rs']]) {
        const file = resolve(stock, kind, 'Cargo.toml');
        writeFileSync(file, stripGate(readFileSync(file, 'utf8')));
        const buildRs = resolve(stock, kind, 'build.rs');
        writeFileSync(buildRs, stripGateExtern(readFileSync(buildRs, 'utf8')));
        origRoots[kind] = readFileSync(resolve(stock, kind, srcRel), 'utf8');
        assert.doesNotMatch(readFileSync(file, 'utf8'), /exact-update-trust-gate/, `pre-upgrade ${kind}`);
        assert.doesNotMatch(readFileSync(buildRs, 'utf8'), /exact_update_trust_gate/, `pre-upgrade ${kind} build.rs`);
        assert.doesNotMatch(origRoots[kind], /exact_update_trust_gate/, `pre-upgrade ${kind} crate root`);
      }

      createApp(stock, { update: true });
      const parse = kind => Bun.TOML.parse(readFileSync(resolve(stock, kind, 'Cargo.toml'), 'utf8'));
      for (const [kind, srcRel] of [['android', 'src/lib.rs'], ['linux', 'src/main.rs'], ['apple', 'src/lib.rs']]) {
        const doc = parse(kind);
        assert.equal(doc.features?.['update-trust-gate'], undefined, `${kind} feature`);
        assert.ok(doc['build-dependencies']?.['exact-update-trust-gate']?.path, `${kind} build-dep`);
        assert.equal(doc.dependencies?.['exact-update-trust-gate'], undefined, `${kind} runtime dep`);
        assert.equal(Object.values(doc.target ?? {}).some(t => t?.dependencies?.['exact-update-trust-gate']), false, `${kind} target runtime dep`);
        assert.match(readFileSync(resolve(stock, kind, 'build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/, `${kind} build.rs extern`);
        assert.equal(readFileSync(resolve(stock, kind, srcRel), 'utf8'), origRoots[kind], `${kind} crate root must stay untouched`);
      }
      assert.equal(parse('android').lints, undefined);

      // Reconciled Android shell remains Android-linkable.
      const stockMeta = JSON.parse(spawnSync('cargo', ['metadata', '--no-deps', '--offline', '--format-version', '1'], { cwd: stock, encoding: 'utf8' }).stdout);
      const androidPkg = stockMeta.packages.find(p => p.name.endsWith('-android'));
      assert.equal(androidLinkable(androidPkg, false), true);

      // Repeating update is idempotent on both Cargo.toml and build.rs.
      const trackedFiles = [
        'android/Cargo.toml', 'android/build.rs', 'android/src/lib.rs',
        'linux/Cargo.toml', 'linux/build.rs', 'linux/src/main.rs',
        'apple/Cargo.toml', 'apple/build.rs', 'apple/src/lib.rs',
      ];
      const beforeSecond = trackedFiles.map(rel => readFileSync(resolve(stock, rel), 'utf8'));
      createApp(stock, { update: true });
      assert.deepEqual(trackedFiles.map(rel => readFileSync(resolve(stock, rel), 'utf8')), beforeSecond);

      // 1b. Rust 2015 authored Android + Linux shells inheriting `unused_crate_dependencies = "deny"`
      // and `unused_extern_crates = "deny"` keep runtime crate roots untouched and pass `cargo check` (no E0432).
      const strictDir = resolve(scratch, 'strict-2015-unused-deps');
      const stockAndroidNoExtern = stripGateExtern(copiedBuildScripts().android[1]);
      const stockLinuxNoExtern = stripGateExtern(copiedBuildScripts().linux[1]);
      write(resolve(strictDir, 'rust-toolchain.toml'), readFileSync(resolve(root, 'rust-toolchain.toml'), 'utf8'));
      write(resolve(strictDir, 'Cargo.toml'), '[workspace]\nmembers = ["android", "linux"]\nresolver = "2"\n\n[workspace.lints.rust]\nunused_crate_dependencies = "deny"\nunused_extern_crates = "deny"\n');
      write(resolve(strictDir, 'android/Cargo.toml'), `[package]\nname = "strict-android"\nversion = "0.1.0"\nedition = "2015"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n\n[lints]\nworkspace = true\n`);
      write(resolve(strictDir, 'android/build.rs'), stockAndroidNoExtern);
      write(resolve(strictDir, 'android/src/lib.rs'), 'pub fn ready() -> bool { true }\n');
      write(resolve(strictDir, 'linux/Cargo.toml'), `[package]\nname = "strict-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[[bin]]\nname = "strict-linux"\npath = "src/main.rs"\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n\n[lints]\nworkspace = true\n`);
      write(resolve(strictDir, 'linux/build.rs'), stockLinuxNoExtern);
      write(resolve(strictDir, 'linux/src/main.rs'), 'fn main() {}\n');
      reconcileAuthoredHosts(strictDir, { deploy: { store: { android: '0', linux: '0' } } });
      assert.deepEqual(Bun.TOML.parse(readFileSync(resolve(strictDir, 'android/Cargo.toml'), 'utf8')).lints, { workspace: true });
      assert.deepEqual(Bun.TOML.parse(readFileSync(resolve(strictDir, 'linux/Cargo.toml'), 'utf8')).lints, { workspace: true });
      assert.equal(readFileSync(resolve(strictDir, 'android/src/lib.rs'), 'utf8'), 'pub fn ready() -> bool { true }\n', 'Rust 2015 crate root untouched');
      assert.equal(readFileSync(resolve(strictDir, 'linux/src/main.rs'), 'utf8'), 'fn main() {}\n', 'Linux crate root untouched');
      assert.match(readFileSync(resolve(strictDir, 'android/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      assert.match(readFileSync(resolve(strictDir, 'linux/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      // Drop exact-js-bake and stub main() while keeping `extern crate exact_update_trust_gate as _;`
      // so `cargo check` verifies both edition = "2015" and unused_crate_dependencies/unused_extern_crates = "deny".
      write(resolve(strictDir, 'android/Cargo.toml'), stripJsBake(readFileSync(resolve(strictDir, 'android/Cargo.toml'), 'utf8')));
      write(resolve(strictDir, 'linux/Cargo.toml'), stripJsBake(readFileSync(resolve(strictDir, 'linux/Cargo.toml'), 'utf8')));
      write(resolve(strictDir, 'android/build.rs'), 'fn main() {}\n\nextern crate exact_update_trust_gate as _;\n');
      write(resolve(strictDir, 'linux/build.rs'), 'fn main() {}\n\nextern crate exact_update_trust_gate as _;\n');
      const strictEnv = {
        ...process.env,
        CARGO_TARGET_DIR: resolve(strictDir, 'target'),
        CARGO_RESOLVER_LOCKFILE_PATH: resolve(strictDir, 'Cargo.lock'),
      };
      const strictLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: strictDir, env: strictEnv, encoding: 'utf8' });
      assert.equal(strictLock.status, 0, strictLock.stderr);
      const strictLinuxCheck = spawnSync('cargo', ['check', '--locked', '--offline', '-p', 'strict-linux'], { cwd: strictDir, env: strictEnv, encoding: 'utf8' });
      assert.equal(strictLinuxCheck.status, 0, strictLinuxCheck.stderr);
      const installedTargets = spawnSync('rustup', ['target', 'list', '--installed', '--toolchain', PINNED_RUST], { encoding: 'utf8' });
      const hasAndroidTarget = installedTargets.status === 0 && installedTargets.stdout.split('\n').includes(ANDROID_TARGET);
      if (hasAndroidTarget) {
        const strictAndroidCheck = spawnSync('cargo', ['check', '--locked', '--offline', '-p', 'strict-android', '--target', ANDROID_TARGET], { cwd: strictDir, env: strictEnv, encoding: 'utf8' });
        assert.equal(strictAndroidCheck.status, 0, strictAndroidCheck.stderr);
      }

      // 1c. Workspace-inherited renamed exact-js-bake (`baker.workspace = true` where
      // `[workspace.dependencies] baker = { package = "exact-js-bake", ... }`) is resolved through Cargo metadata.
      const inheritedDir = resolve(scratch, 'workspace-inherited-baker');
      write(resolve(inheritedDir, 'rust-toolchain.toml'), readFileSync(resolve(root, 'rust-toolchain.toml'), 'utf8'));
      write(resolve(inheritedDir, 'Cargo.toml'), `[workspace]\nmembers = ["android"]\nresolver = "2"\n\n[workspace.dependencies]\nbaker = { package = "exact-js-bake", path = ${JSON.stringify(jsBakePath)} }\n`);
      write(resolve(inheritedDir, 'android/Cargo.toml'), '[package]\nname = "inherited-android"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[build-dependencies]\nbaker.workspace = true\n');
      write(resolve(inheritedDir, 'android/build.rs'), stockAndroidNoExtern.replaceAll('exact_js_bake', 'baker'));
      write(resolve(inheritedDir, 'android/src/lib.rs'), '');
      reconcileAuthoredHosts(inheritedDir, { deploy: { store: { android: 'A' } } });
      assert.ok(Bun.TOML.parse(readFileSync(resolve(inheritedDir, 'android/Cargo.toml'), 'utf8'))['build-dependencies']?.['exact-update-trust-gate']?.path, 'workspace-inherited baker must reconcile');
      assert.match(readFileSync(resolve(inheritedDir, 'android/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);

      // 1d. Symlinked host crate directories, manifests, and build scripts outside the app are never modified.
      const symApp = resolve(scratch, 'symlink-app');
      const siblingCrate = resolve(scratch, 'sibling-android');
      mkdirSync(symApp, { recursive: true });
      const sibCargo = `[package]\nname = "sib-android"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`;
      write(resolve(siblingCrate, 'Cargo.toml'), sibCargo);
      write(resolve(siblingCrate, 'build.rs'), stockAndroidNoExtern);
      write(resolve(siblingCrate, 'src/lib.rs'), '// untouched sibling crate\n');
      symlinkSync(siblingCrate, resolve(symApp, 'android'), 'dir');
      const outsideCargo = resolve(scratch, 'outside-linux-Cargo.toml');
      const outsideBuild = resolve(scratch, 'outside-apple-build.rs');
      const outCargoText = `[package]\nname = "out-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[[bin]]\nname = "out-linux"\npath = "src/main.rs"\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`;
      write(outsideCargo, outCargoText);
      write(resolve(symApp, 'linux/build.rs'), stockLinuxNoExtern);
      write(resolve(symApp, 'linux/src/main.rs'), 'fn main() {}\n');
      symlinkSync(outsideCargo, resolve(symApp, 'linux/Cargo.toml'));
      write(outsideBuild, APPLE_BUILD_SCRIPT);
      const appleSymCargo = `[package]\nname = "sym-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["rlib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`;
      write(resolve(symApp, 'apple/Cargo.toml'), appleSymCargo);
      symlinkSync(outsideBuild, resolve(symApp, 'apple/build.rs'));
      write(resolve(symApp, 'apple/src/lib.rs'), '');
      reconcileAuthoredHosts(symApp, { deploy: { store: { android: '0', linux: '0', ios: '0', macos: '0' } } });
      assert.equal(readFileSync(resolve(siblingCrate, 'Cargo.toml'), 'utf8'), sibCargo, 'symlinked android/ Cargo.toml untouched');
      assert.equal(readFileSync(resolve(siblingCrate, 'build.rs'), 'utf8'), stockAndroidNoExtern, 'symlinked android/ build.rs untouched');
      assert.equal(readFileSync(outsideCargo, 'utf8'), outCargoText, 'symlinked Cargo.toml untouched');
      assert.equal(readFileSync(resolve(symApp, 'apple/Cargo.toml'), 'utf8'), appleSymCargo, 'apple with symlinked build.rs left unchanged');
      assert.equal(readFileSync(outsideBuild, 'utf8'), APPLE_BUILD_SCRIPT, 'symlinked build.rs untouched');

      // 1e. Hard-linked manifests and build scripts are replaced via same-directory atomic rename
      // preserving mode, so a sibling app sharing an inode is never mutated.
      const hardApp = resolve(scratch, 'hardlink-app');
      const hardSibling = resolve(scratch, 'hardlink-sibling');
      const hardCargoText = `[package]\nname = "hard-android"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`;
      write(resolve(hardSibling, 'android/Cargo.toml'), hardCargoText);
      write(resolve(hardSibling, 'android/build.rs'), stockAndroidNoExtern);
      if (process.platform !== 'win32') {
        chmodSync(resolve(hardSibling, 'android/Cargo.toml'), 0o640);
        chmodSync(resolve(hardSibling, 'android/build.rs'), 0o640);
      }
      mkdirSync(resolve(hardApp, 'android/src'), { recursive: true });
      write(resolve(hardApp, 'android/src/lib.rs'), '');
      linkSync(resolve(hardSibling, 'android/Cargo.toml'), resolve(hardApp, 'android/Cargo.toml'));
      linkSync(resolve(hardSibling, 'android/build.rs'), resolve(hardApp, 'android/build.rs'));
      const sibBuildIno = lstatSync(resolve(hardSibling, 'android/build.rs')).ino;
      const sibCargoIno = lstatSync(resolve(hardSibling, 'android/Cargo.toml')).ino;
      reconcileAuthoredHosts(hardApp, { deploy: { store: { android: '0' } } });
      assert.equal(readFileSync(resolve(hardSibling, 'android/build.rs'), 'utf8'), stockAndroidNoExtern, 'hard-linked sibling build.rs untouched');
      assert.equal(readFileSync(resolve(hardSibling, 'android/Cargo.toml'), 'utf8'), hardCargoText, 'hard-linked sibling Cargo.toml untouched');
      assert.match(readFileSync(resolve(hardApp, 'android/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      assert.match(readFileSync(resolve(hardApp, 'android/Cargo.toml'), 'utf8'), /exact-update-trust-gate/);
      if (process.platform !== 'win32') {
        assert.notEqual(lstatSync(resolve(hardApp, 'android/build.rs')).ino, sibBuildIno, 'edited build.rs must replace via rename');
        assert.notEqual(lstatSync(resolve(hardApp, 'android/Cargo.toml')).ino, sibCargoIno, 'edited Cargo.toml must replace via rename');
        assert.equal(lstatSync(resolve(hardApp, 'android/build.rs')).mode & 0o777, 0o640, 'mode preserved on build.rs');
        assert.equal(lstatSync(resolve(hardApp, 'android/Cargo.toml')).mode & 0o777, 0o640, 'mode preserved on Cargo.toml');
      }

      // 1f. Read-only files (including Apple EARLIER_APPLE_BUILD_SCRIPT in a writable directory, and
      // read-only android/build.rs) throw EACCES inside replaceFileAtomically instead of unlinking/replacing
      // or leaving a half-edited manifest; retry repairs partial writes.
      const roDir = resolve(scratch, 'readonly-retry');
      write(resolve(roDir, 'apple/Cargo.toml'), `[package]\nname = "ro-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["rlib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`);
      write(resolve(roDir, 'apple/build.rs'), EARLIER_APPLE_BUILD_SCRIPT);
      write(resolve(roDir, 'apple/src/lib.rs'), '');
      write(resolve(roDir, 'android/Cargo.toml'), `[package]\nname = "ro-android"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`);
      write(resolve(roDir, 'android/build.rs'), stockAndroidNoExtern);
      write(resolve(roDir, 'android/src/lib.rs'), '');
      if (process.getuid?.() !== 0) {
        chmodSync(resolve(roDir, 'apple/build.rs'), 0o444);
        assert.throws(() => reconcileAuthoredHosts(roDir, { deploy: { store: { ios: '0', android: '0' } } }), { code: 'EACCES' }, 'read-only apple/build.rs in writable dir must return EACCES');
        assert.equal(readFileSync(resolve(roDir, 'apple/build.rs'), 'utf8'), EARLIER_APPLE_BUILD_SCRIPT, 'read-only apple/build.rs must remain untouched');
        chmodSync(resolve(roDir, 'apple/build.rs'), 0o644);
        chmodSync(resolve(roDir, 'android/build.rs'), 0o444);
        assert.throws(() => reconcileAuthoredHosts(roDir, { deploy: { store: { ios: '0', android: '0' } } }), { code: 'EACCES' }, 'read-only android/build.rs must return EACCES');
        assert.doesNotMatch(readFileSync(resolve(roDir, 'android/Cargo.toml'), 'utf8'), /exact-update-trust-gate/, 'read-only android/build.rs must not partially mutate Cargo.toml');
        chmodSync(resolve(roDir, 'android/build.rs'), 0o644);
      }
      reconcileAuthoredHosts(roDir, { deploy: { store: { ios: '0', android: '0' } } });
      assert.match(readFileSync(resolve(roDir, 'apple/build.rs'), 'utf8'), /Ok\("ios" \| "tvos" \| "watchos"\)/);
      assert.match(readFileSync(resolve(roDir, 'apple/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      assert.match(readFileSync(resolve(roDir, 'android/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);
      // Retry after partial write (dependency present, extern crate absent in build.rs) repairs build.rs.
      write(resolve(roDir, 'android/build.rs'), stockAndroidNoExtern);
      reconcileAuthoredHosts(roDir, { deploy: { store: { ios: '0', android: '0' } } });
      assert.match(readFileSync(resolve(roDir, 'android/build.rs'), 'utf8'), /extern crate exact_update_trust_gate as _;/);

      // 2. `[package] build = true`, unknown `autobuild = false`, and commented `// App shell` / nested `/* */`
      // stock build.rs files all reconcile cleanly.
      for (const [label, setting, prefix] of [
        ['build-true', 'build = true', ''],
        ['autobuild-false', 'autobuild = false', ''],
        ['commented-build-rs', 'build = "build.rs"', '// App shell\n/* outer /* nested */ */\n'],
      ]) {
        const dir = resolve(scratch, label);
        copyAuthored(dir, { with: ['android'] }, { web: '0', android: 'A', linux: '0' });
        const manifestPath = resolve(dir, 'android/Cargo.toml');
        writeFileSync(manifestPath, stripGate(readFileSync(manifestPath, 'utf8')).replace(/^build = "build\.rs"\n/m, `${setting}\n`));
        const buildRs = resolve(dir, 'android/build.rs');
        writeFileSync(buildRs, prefix + stripGateExtern(readFileSync(buildRs, 'utf8')));
        createApp(dir, { update: true });
        assert.ok(Bun.TOML.parse(readFileSync(manifestPath, 'utf8'))['build-dependencies']?.['exact-update-trust-gate']?.path, label);
        assert.match(readFileSync(buildRs, 'utf8'), /extern crate exact_update_trust_gate as _;/, label);
      }

      // 3. Custom authored build.rs (e.g. setting EXACT_UPDATE_GENESIS=1 before exact_js_bake::build_android),
      // authored build_beside shells, disabled build (`build = false`), non-exact-js-bake crates, and
      // authored rust.data shells are NEVER modified by reconciliation.
      for (const [label, customScript] of [
        ['custom-genesis-build-rs', `fn main() {\n    std::env::set_var("EXACT_UPDATE_GENESIS", "1");\n    exact_js_bake::build_android(std::path::Path::new("..")).unwrap_or_else(|error| {\n        eprintln!("{error}");\n        std::process::exit(1);\n    });\n}\n`],
        ['custom-build-beside', `fn main() {\n    exact_js_bake::build_beside(std::path::Path::new(".."), "android", &(), false, &[], |j, _, _| Box::new(j)).unwrap();\n}\n`],
      ]) {
        const customDir = resolve(scratch, label);
        copyAuthored(customDir, { with: ['android'] }, { web: '0', android: 'A', linux: '0' });
        const customManifest = resolve(customDir, 'android/Cargo.toml');
        writeFileSync(customManifest, stripGate(readFileSync(customManifest, 'utf8')));
        writeFileSync(resolve(customDir, 'android/build.rs'), customScript);
        createApp(customDir, { update: true });
        assert.doesNotMatch(readFileSync(customManifest, 'utf8'), /exact-update-trust-gate/, `${label}: manifest untouched`);
        assert.equal(readFileSync(resolve(customDir, 'android/build.rs'), 'utf8'), customScript, `${label}: build.rs untouched`);
      }

      const disabledDir = resolve(scratch, 'build-false');
      copyAuthored(disabledDir, { with: ['android'] }, { web: '0', android: 'A', linux: '0' });
      const disabledManifest = resolve(disabledDir, 'android/Cargo.toml');
      writeFileSync(disabledManifest, stripGate(readFileSync(disabledManifest, 'utf8')).replace(/^build = "build\.rs"\n/m, 'build = false\n'));
      createApp(disabledDir, { update: true });
      assert.doesNotMatch(readFileSync(disabledManifest, 'utf8'), /exact-update-trust-gate/, 'build = false');

      const nonBakeDir = resolve(scratch, 'non-js-bake');
      write(resolve(nonBakeDir, 'android/Cargo.toml'), '[package]\nname = "custom-android"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib"]\n');
      write(resolve(nonBakeDir, 'android/build.rs'), 'fn main() {}\n');
      write(resolve(nonBakeDir, 'android/src/lib.rs'), '');
      reconcileAuthoredHosts(nonBakeDir, { deploy: { store: { android: 'A' } } });
      assert.doesNotMatch(readFileSync(resolve(nonBakeDir, 'android/Cargo.toml'), 'utf8'), /exact-update-trust-gate/, 'non-exact-js-bake crate');

      const rustDir = resolve(scratch, 'rust-authored');
      const { manifestPath: rustManifestPath, manifest: rustManifest } = copyAuthored(rustDir, { with: ['android'] }, { web: '0', android: 'A', linux: '0' });
      writeFileSync(resolve(rustDir, 'android/Cargo.toml'), stripGate(readFileSync(resolve(rustDir, 'android/Cargo.toml'), 'utf8')));
      write(resolve(rustDir, 'data/Cargo.toml'), '[package]\nname = "rust-authored-data"\nversion = "0.1.0"\nedition = "2021"\nworkspace = ".."\n');
      write(resolve(rustDir, 'data/src/lib.rs'), 'pub struct Data;\n');
      writeFileSync(rustManifestPath, JSON.stringify({ ...rustManifest, rust: { data: { crate: 'rust-authored-data', type: 'rust_authored_data::Data' } } }, null, 2) + '\n');
      createApp(rustDir, { update: true });
      assert.doesNotMatch(readFileSync(resolve(rustDir, 'android/Cargo.toml'), 'utf8'), /exact-update-trust-gate/);
    });
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}, 60_000);

function declaration(key, form, scope, path) {
  if (form === 'inline') return `${key} = { path = ${JSON.stringify(path)} }\n`;
  if (form === 'workspace') return `${key}.workspace = true\n`;
  if (form === 'dotted') return `${key}.path = ${JSON.stringify(path)}\n`;
  return `[${scope}.${key}]\npath = ${JSON.stringify(path)}\n`;
}

function tableText(scope, parent, host, provider, sdk, from) {
  const entries = [['exact-apple', host, 'host/apple'], ['ibex2-sqlite', provider, sqlite]].filter(([, form]) => form !== 'missing');
  if (parent === 'inline') {
    const prefix = scope === scopes[0] ? '' : scope === scopes[1] ? `[target.'${target}']\n` : '[workspace]\n';
    return prefix + 'dependencies = { ' + entries.map(([key, form, path]) => declaration(key, form, scope, pathFrom(from, resolve(sdk, path))).trim()).join(', ') + ' }\n';
  }
  const ordinary = entries.filter(([, form]) => form !== 'subtable');
  const children = entries.filter(([, form]) => form === 'subtable');
  return (parent === 'headerless' ? '' : `[${scope}]\n`) + [...ordinary, ...children]
    .map(([key, form, path]) => declaration(key, form, scope, pathFrom(from, resolve(sdk, path)))).join('');
}

// Inline parents cannot contain headers. Their expressible dependency forms are inline values and dotted keys.
// Headerless cases retain the child-table-only manifests that the updater itself writes.
const cases = [];
for (const scope of scopes) for (const parent of ['header', 'inline']) {
  const forms = ['inline', 'workspace', 'dotted', ...(parent === 'header' ? ['subtable'] : [])];
  for (const host of forms) for (const provider of ['missing', ...forms]) cases.push({ scope, parent, host, provider });
}
for (const scope of scopes) for (const provider of ['missing', 'subtable']) cases.push({ scope, parent: 'headerless', host: 'subtable', provider });

test('update adds the SQLite provider across dependency and parent table forms', () => {
  const parentDir = mkdtempSync(resolve(tmpdir(), 'exact-sqlite-matrix-')), failures = [];
  let operations = 0, refusals = 0, loads = 0;
  const check = (label, body) => { try { body(); } catch (error) { failures.push(`${label}: ${error.stack}`); } };
  try {
    for (const [index, c] of cases.entries()) {
      const label = `${c.scope}/${c.parent}/${c.host}/${c.provider}`;
      check(label, () => {
        const fixture = resolve(parentDir, `case-${index}`), app = resolve(fixture, 'app');
        let sdk = resolve(fixture, 'sdk-before');
        const crates = () => new Map([['exact-apple', resolve(sdk, 'host/apple')], ['ibex2-sqlite', resolve(sdk, sqlite)]]);
        write(resolve(sdk, 'Cargo.toml'), '[workspace]\nmembers = ["host/apple", "vendor/ibex/crates/ibex2-sqlite"]\nresolver = "2"\n');
        for (const [name, path] of crates()) { write(resolve(path, 'Cargo.toml'), packageText(name)); write(resolve(path, 'lib.rs'), ''); }
        const workspace = c.scope === 'workspace.dependencies';
        const file = resolve(app, workspace ? 'Cargo.toml' : 'member/Cargo.toml');
        mkdirSync(dirname(file), { recursive: true });
        const before = tableText(c.scope, c.parent, c.host, c.provider, sdk, dirname(file));
        const workspaceHeader = '[workspace]\nmembers = ["member"]\nresolver = "2"\n';
        const member = resolve(app, 'member/Cargo.toml'), rootFile = resolve(app, 'Cargo.toml');
        write(member, !workspace && c.parent === 'inline' && c.scope === 'dependencies'
          ? before + packageText('matrix-member') : packageText('matrix-member') + (workspace ? '' : before));
        write(resolve(app, 'member/lib.rs'), '');
        if (workspace) {
          // An inline workspace dependency table shares the workspace's header with members and resolver.
          write(rootFile, c.parent === 'inline' ? workspaceHeader + before.replace('[workspace]\n', '') : workspaceHeader + before);
        } else {
          write(rootFile, workspaceHeader + `[workspace.dependencies]\nexact-apple = { path = ${JSON.stringify(pathFrom(app, resolve(sdk, 'host/apple')))} }\n`);
        }
        const refused = c.parent === 'inline' && c.provider === 'missing';
        const oldSdk = sdk;
        let previous;
        for (const operation of ['update', 'update again', 'move SDK and update']) {
          if (operation === 'move SDK and update') { sdk = resolve(fixture, 'sdk-after'); renameSync(oldSdk, sdk); }
          check(`${label}: ${operation}`, () => {
            operations++;
            const original = readFileSync(file, 'utf8');
            let error;
            // Exercise the same checked file writer as exact update, including refusal aggregation and persistence.
            try { updateManifests(app, crates()); } catch (caught) { error = caught; }
            const text = readFileSync(file, 'utf8'), doc = Bun.TOML.parse(text), deps = dependencies(doc, c.scope);
            if (refused) {
              refusals++;
              assert.ok(error, 'inline insertion must refuse');
              assert.equal(text, original, 'a refused manifest must remain byte for byte unchanged');
              assert.ok(error.message.includes(file), error.message);
              assert.match(error.message, /add: ibex2-sqlite = \{ (?:path = "[^"]+"|workspace = true) \}/);
            } else {
              assert.ifError(error);
              assert.ok(deps['ibex2-sqlite'], 'native host has its provider in the same table');
              if (!workspace && c.provider === 'missing') assert.deepEqual(deps['ibex2-sqlite'], { workspace: true });
              if (operation === 'update again') assert.equal(text, previous, 'second update is byte for byte idempotent');
              if (operation === 'update' && c.provider !== 'missing') assert.equal(text, original, 'existing declarations keep their authored form');
              for (const manifest of [rootFile, member]) {
                const contents = readFileSync(manifest, 'utf8');
                const parsed = Bun.TOML.parse(contents);
                for (const [, table] of dependencyTables(parsed)) for (const [name, dep] of Object.entries(table)) {
                  if (dep.path) assert.equal(resolve(dirname(manifest), dep.path), crates().get(name), `${manifest}: ${name}`);
                }
                if (operation === 'move SDK and update') assert.ok(!contents.includes('sdk-before'), contents);
              }
            }
            // Attempt every load, including authored workspace inheritance and refused paths after the SDK moved.
            // A refusal can still leave a loadable workspace when the host inherits its path from the root.
            const loaded = spawnSync('cargo', ['metadata', '--no-deps', '--offline', '--format-version', '1'], { cwd: app, encoding: 'utf8' });
            if (loaded.status === 0) loads++;
            else {
              const authoredInheritance = workspace && (c.host === 'workspace' || c.provider === 'workspace');
              const retainedOldPath = refused && operation === 'move SDK and update' && Object.values(deps).some(dep => dep.path);
              assert.ok(authoredInheritance || retainedOldPath, loaded.stderr);
              assert.match(loaded.stderr, /workspace|dependency|sdk-before/);
            }
            previous = text;
          });
        }
      });
    }
    console.log(`SQLite manifest matrix: ${cases.length} cases, ${operations} operations, ${refusals} refusals, ${loads} offline Cargo loads`);
    assert.deepEqual(failures, [], failures.join('\n\n'));
    assert.equal(operations, 306);
    assert.equal(refusals, 27);
  } finally { rmSync(parentDir, { recursive: true, force: true }); }
}, 120_000);

test('update adds the SQLite provider to existing authored native shells and follows a moved SDK', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-sqlite-update-')), dir = resolve(parent, 'notes');
  try {
    createApp(dir, { with: ['macos', 'linux', 'android', 'windows'] });
    const { crates: generated, workspace } = ensureShells(dir);
    for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...generated]) cpSync(resolve(workspace, entry), resolve(dir, entry), { recursive: true });
    rmSync(workspace, { recursive: true, force: true });
    const crates = generated.filter(kind => kind !== 'web');
    for (const kind of crates) {
      const file = resolve(dir, kind, 'Cargo.toml');
      writeFileSync(file, readFileSync(file, 'utf8').replace(/^ibex2-sqlite = .*\n/m, '')
        .replace(/^(\[build-dependencies\]\n)/m, '$1contract = { path = "<exact2>/contract/cli" }\n'));
    }
    createApp(dir, { update: true });
    for (const kind of crates) {
      const file = resolve(dir, kind, 'Cargo.toml');
      const doc = Bun.TOML.parse(readFileSync(file, 'utf8')), provider = (doc.dependencies ?? Object.values(doc.target)[0].dependencies)['ibex2-sqlite'];
      assert.equal(provider.path, pathFrom(resolve(dir, kind), resolve(import.meta.dir, '../vendor/ibex/crates/ibex2-sqlite')), kind);
      assert.equal(Bun.TOML.parse(readFileSync(file, 'utf8'))['build-dependencies'].contract.path,
        pathFrom(resolve(dir, kind), resolve(import.meta.dir, '../contract/cli')), kind);
    }
    // Keep the appended provider child tables. Only the path text changes when the previous SDK disappears.
    for (const kind of generated) {
      const file = resolve(dir, kind, 'Cargo.toml');
      const prefix = pathFrom(resolve(dir, kind), root);
      writeFileSync(file, readFileSync(file, 'utf8').replaceAll(prefix + '/host/', '/nowhere/old-sdk/host/').replaceAll(prefix + '/vendor/', '/nowhere/old-sdk/vendor/').replaceAll(prefix + '/logic', '/nowhere/old-sdk/logic')
        // The build script's compiler too, a [build-dependencies] path that is no exact- crate.
        .replaceAll(prefix + '/contract/', '/nowhere/old-sdk/contract/'));
    }
    createApp(dir, { update: true });
    const manifests = crates.map(kind => readFileSync(resolve(dir, kind, 'Cargo.toml'), 'utf8'));
    for (const text of manifests) assert.ok(!text.includes('/nowhere'), text);
    createApp(dir, { update: true });
    assert.deepEqual(crates.map(kind => readFileSync(resolve(dir, kind, 'Cargo.toml'), 'utf8')), manifests);
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

// An app's own crate that shares a name with one of the checkout's (here `contract`) is not moved into the checkout,
// even at the same place under the app: only a path into a checkout (gone, or one with scripts/app-cli.mjs) is.
test('update leaves an app-local crate named like a checkout crate where it is', () => {
  const app = mkdtempSync(resolve(tmpdir(), 'exact-app-local-')), from = resolve(app, 'apple');
  try {
    for (const dir of ['apple', 'contract/cli']) mkdirSync(resolve(app, dir), { recursive: true });
    const crates = new Map([['contract', resolve(root, 'contract/cli')]]);
    for (const own of ['../contract', '../contract/cli']) {
      const local = `[package]\nname = "x"\n\n[build-dependencies]\ncontract = { path = "${own}" }\n`;
      assert.equal(editManifest(local, from, crates).text, local, own);
    }
    const moved = editManifest('[build-dependencies]\ncontract = { path = "/nowhere/old-sdk/contract/cli" }\n', from, crates).text;
    assert.equal(Bun.TOML.parse(moved)['build-dependencies'].contract.path, pathFrom(from, resolve(root, 'contract/cli')));
  } finally { rmSync(app, { recursive: true, force: true }); }
});

test('update adds the SQLite provider only after checking the complete root manifest', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-sqlite-refusal-')), dir = resolve(parent, 'notes');
  try {
    createApp(dir);
    const file = resolve(dir, 'Cargo.toml');
    const original = `[workspace]\nmembers = []\ndependencies = { exact-apple = { path = ${JSON.stringify(pathFrom(dir, resolve(root, 'host/apple')))} } }\n`;
    write(file, original);
    const result = spawnSync(process.execPath, [resolve(dir, 'exact.mjs'), 'update'], { cwd: dir, env: process.env, encoding: 'utf8' });
    assert.notEqual(result.status, 0, result.stdout);
    assert.ok(result.stderr.includes(file), result.stderr);
    assert.match(result.stderr, /inside workspace.dependencies, add: ibex2-sqlite = \{ path = "[^"]+" \}/);
    assert.equal(readFileSync(file, 'utf8'), original, 'refusal also leaves the pending patch-table edit unwritten');
    assert.deepEqual(Bun.TOML.parse(readFileSync(file, 'utf8')), Bun.TOML.parse(original));
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('update refreshes an older Android scaffold, relative and absolute packages and the named checkout', () => {
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const parent = mkdtempSync(resolve(root, 'target/update-scaffold-')), dir = resolve(parent, 'notes');
  try {
    createApp(dir, { with: ['android'] });
    const { workspace, crates } = ensureShells(dir);
    for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...crates]) cpSync(resolve(workspace, entry), resolve(dir, entry), { recursive: true });
    rmSync(workspace, { recursive: true, force: true });
    const manifest = resolve(dir, 'android/Cargo.toml'), source = resolve(dir, 'android/src/lib.rs');
    writeFileSync(manifest, readFileSync(manifest, 'utf8').replace('exact-painted =', 'exact-linux =').replace('/host/painted', '/host/linux'));
    writeFileSync(source, readFileSync(source, 'utf8').replace('exact_painted::canvas_jni!', 'exact_linux::canvas_jni!'));
    const pkg = resolve(dir, 'package.json');
    const original = '{"name":"notes","large":9007199254740993,"dependencies":{"@exact/motion":"file:../old-sdk/packages/motion"},"devDependencies":{"@exact/device":"file:/old/sdk/packages/device"},"optionalDependencies":{"@exact/unknown":"file:/old/sdk/packages/unknown"},"overrides":{"@exact/motion":"file:../old-sdk/packages/motion"},"resolutions":{"@exact/device":"file:/old/sdk/packages/device"}}\n';
    writeFileSync(pkg, original);
    const launcher = resolve(dir, 'exact.mjs');
    writeFileSync(launcher, 'const EXACT2 = process.env.EXACT2 ?? "../old-sdk";');
    const said = createApp(dir, { update: true });
    assert.match(readFileSync(source, 'utf8'), /exact_painted::canvas_jni!/);
    const deps = Object.values(Bun.TOML.parse(readFileSync(manifest, 'utf8')).target)[0].dependencies;
    assert.ok(deps['exact-linux'], 'generated includes may still use exact-linux');
    assert.equal(realpathSync(resolve(dir, 'android', deps['exact-painted'].path)), resolve(root, 'host/painted'));
    assert.equal(readFileSync(pkg, 'utf8'), original.replaceAll('"@exact/motion":"file:../old-sdk/packages/motion"', `"@exact/motion":${JSON.stringify('file:' + pathFrom(dir, resolve(root, 'packages/motion')))}`)
      .replaceAll('"@exact/device":"file:/old/sdk/packages/device"', `"@exact/device":${JSON.stringify('file:' + pathFrom(dir, resolve(root, 'packages/device')))}`));
    assert.match(said, /exact_painted::canvas_jni!/);
    assert.match(said, /package.json.*bun install/);
    assert.match(said, /exact.mjs now bootstraps .exact\/checkout/);
    const again = createApp(dir, { update: true });
    assert.doesNotMatch(again, /canvas_jni|package.json.*bun install|now bootstraps/);
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('update explains authored Android dependencies before changing either file', () => {
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const parent = mkdtempSync(resolve(root, 'target/update-android-'));
  try {
    const forms = [
      '[dependencies.exact-linux]\npath = "<exact2>/host/linux"\n',
      '[dependencies]\nexact-linux = { workspace = true }\n',
      '[dependencies]\nlinux-host = { package = "exact-linux", path = "<exact2>/host/linux" }\n',
      '[dependencies]\nexact-linux = { path = "<exact2>/host/linux" }\n[dependencies.exact-painted]\npath = "<exact2>/host/painted"\n',
    ];
    for (const [index, dependencies] of forms.entries()) {
      const dir = resolve(parent, `notes-${index}`);
      createApp(dir);
      write(resolve(dir, 'Cargo.toml'), '[workspace]\nmembers = ["android"]\n[workspace.dependencies]\nexact-linux = { path = "<exact2>/host/linux" }\n');
      const manifest = resolve(dir, 'android/Cargo.toml'), source = resolve(dir, 'android/src/lib.rs');
      write(manifest, packageText(`notes-${index}-android`, 'src/lib.rs') + dependencies);
      write(source, 'exact_linux::canvas_jni!(AppData);\n');
      const said = createApp(dir, { update: true });
      const loaded = spawnSync('cargo', ['metadata', '--no-deps', '--offline', '--format-version', '1'], { cwd: dir, encoding: 'utf8' });
      assert.equal(loaded.status, 0, loaded.stderr);
      assert.equal(JSON.parse(loaded.stdout).packages[0].targets.find(t => t.kind.includes('lib')).src_path, source);
      assert.equal(readFileSync(source, 'utf8'), 'exact_linux::canvas_jni!(AppData);\n');
      assert.match(said, /android\/src\/lib.rs.*change.*exact_linux::canvas_jni!.*exact_painted::canvas_jni!/);
      assert.match(said, /android\/Cargo.toml.*exact-painted/);
      const parsed = Bun.TOML.parse(readFileSync(manifest, 'utf8'));
      assert.equal(Boolean(parsed.dependencies['exact-painted']), index === 3);
    }
    const dir = resolve(parent, 'other-uses');
    createApp(dir);
    write(resolve(dir, 'Cargo.toml'), '[workspace]\nmembers = ["android"]\n');
    write(resolve(dir, 'android/Cargo.toml'), packageText('other-uses-android', 'src/lib.rs') + '[dependencies]\nexact-linux = { path = "<exact2>/host/linux" }\n');
    write(resolve(dir, 'android/src/lib.rs'), 'exact_linux::canvas_jni!(AppData);\nmod other;\n');
    write(resolve(dir, 'android/src/other.rs'), 'use exact_linux::run_empty;\n');
    createApp(dir, { update: true });
    const deps = Bun.TOML.parse(readFileSync(resolve(dir, 'android/Cargo.toml'), 'utf8')).dependencies;
    assert.ok(deps['exact-linux'] && deps['exact-painted']);
    assert.match(readFileSync(resolve(dir, 'android/src/lib.rs'), 'utf8'), /exact_painted::canvas_jni!/);
    assert.equal(readFileSync(resolve(dir, 'android/src/other.rs'), 'utf8'), 'use exact_linux::run_empty;\n');
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('Android canvas migration retains dependencies used outside src or by uncertain sources', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-android-sources-'));
  const cases = [
    ['example', '', 'examples/headless.rs', 'use exact_linux::run_empty;\n'],
    ['test', '', 'tests/headless.rs', 'use exact_linux::run_empty;\n'],
    ['bench', '', 'benches/headless.rs', 'use exact_linux::run_empty;\n'],
    ['bin', '\n[[bin]]\nname = "headless"\npath = "tools/main.rs"\n', 'tools/main.rs', 'use exact_linux::run_empty;\n'],
    ['external-target', '\n[[example]]\nname = "external"\npath = "../shared/main.rs"\n', '../shared/main.rs', 'use exact_linux::run_empty;\n'],
    ['external-module', '', '../shared/other.rs', 'use exact_linux::run_empty;\n', '#[path = "../../shared/other.rs"]\nmod other;\n'],
    ['generated-module', '', 'build.rs', 'fn main() {}\n', 'include!(concat!(env!("OUT_DIR"), "/bindings.rs"));\n'],
    ['unused', '', 'src/other.rs', '', '', false],
  ];
  try {
    for (const [name, targets, file, contents, extra = '', keep = true] of cases) {
      const dir = resolve(parent, name), android = resolve(dir, 'android');
      write(resolve(android, 'Cargo.toml'), packageText(name, 'src/lib.rs') + '[dependencies]\nexact-linux = { path = "/old/sdk/host/linux" }\n' + targets);
      write(resolve(android, 'src/lib.rs'), 'exact_linux::canvas_jni!(AppData);\n' + extra);
      write(resolve(android, file), contents);
      updateScaffold(dir);
      const deps = Bun.TOML.parse(readFileSync(resolve(android, 'Cargo.toml'), 'utf8')).dependencies;
      assert.equal(Boolean(deps['exact-linux']), keep, name);
      assert.ok(deps['exact-painted'], name);
      assert.match(readFileSync(resolve(android, 'src/lib.rs'), 'utf8'), /exact_painted::canvas_jni!/);
      assert.equal(readFileSync(resolve(android, file), 'utf8'), contents);
    }
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('update migrates the historical EXACT2 launcher to local bootstrap', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-old-launcher-')), dir = resolve(parent, 'notes');
  try {
    createApp(dir);
    write(resolve(dir, 'exact.mjs'), 'import { resolve } from "node:path";\nconst EXACT2 = resolve(import.meta.dir, process.env.EXACT2 ?? "../sdk");\n');
    const said = createApp(dir, { update: true });
    assert.ok(readFileSync(resolve(dir, 'exact.mjs'), 'utf8').includes('const seed = '));
    assert.match(said, /exact.mjs now bootstraps .exact\/checkout/);
    assert.doesNotMatch(createApp(dir, { update: true }), /now bootstraps/);
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('package path updates accept JSONC and leave unparseable files while updating Cargo', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-jsonc-update-'));
  const spec = 'file:/old/sdk/packages/motion';
  const cases = [
    ['trailing', `{"dependencies":{"@exact/motion":"${spec}",},}\n`, true],
    ['comments', `{// a lone " and a fake "${spec}"\n"dependencies":{/* " */"@exact/motion":"${spec}"},"overrides":{"@exact/motion":"${spec}"}}\n`, true],
    ['invalid', '{"dependencies": {', false],
  ];
  try {
    for (const [name, original, valid] of cases) {
      const dir = resolve(parent, name);
      createApp(dir);
      write(resolve(dir, 'Cargo.toml'), '[workspace]\nmembers = ["android"]\n');
      write(resolve(dir, 'android/Cargo.toml'), packageText(`${name}-android`, 'src/lib.rs') + '[dependencies]\nexact-painted = { path = "/old/sdk/host/painted" }\n');
      write(resolve(dir, 'android/src/lib.rs'), '');
      write(resolve(dir, 'package.json'), original);
      const said = createApp(dir, { update: true });
      const expected = valid ? original.replaceAll(`"@exact/motion":"${spec}"`, `"@exact/motion":${JSON.stringify('file:' + pathFrom(dir, resolve(root, 'packages/motion')))}`) : original;
      assert.equal(readFileSync(resolve(dir, 'package.json'), 'utf8'), expected, name);
      assert.match(said, valid ? /package.json.*bun install/ : /package.json.*left unchanged/);
      const deps = Bun.TOML.parse(readFileSync(resolve(dir, 'android/Cargo.toml'), 'utf8')).dependencies;
      assert.equal(realpathSync(resolve(dir, 'android', deps['exact-painted'].path)), resolve(root, 'host/painted'));
    }
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('update preserves a game name from logic/Cargo.toml or Game::ID inside a differently named checkout', () => {
  const parent = mkdtempSync(resolve(tmpdir(), 'exact-game-worktree-'));
  try {
    // 1. Authored logic/Cargo.toml crate prefix wins over both checkout directory and Game::ID.
    const cargoDir = resolve(parent, 'wt-1289cfa3');
    write(resolve(cargoDir, 'app.contract'), 'component App\n  view\n    text "hi"\n');
    write(resolve(cargoDir, 'logic/Cargo.toml'), '[package]\nname = "voxel-craft-logic"\nversion = "0.1.0"\nedition = "2021"\n');
    write(resolve(cargoDir, 'logic/src/lib.rs'), 'impl Game for VoxelCraft {\n    const ID: &\'static str = "other-id";\n}\n');
    createApp(cargoDir, { update: true });
    assert.match(readFileSync(resolve(cargoDir, 'exact.mjs'), 'utf8'), /name: "voxel-craft"/);
    assert.match(readFileSync(resolve(cargoDir, 'AGENTS.md'), 'utf8'), /^# voxel-craft: an Exact game$/m);
    assert.doesNotMatch(readFileSync(resolve(cargoDir, 'exact.mjs'), 'utf8'), /wt-1289cfa3/);
    assert.doesNotMatch(readFileSync(resolve(cargoDir, 'AGENTS.md'), 'utf8'), /wt-1289cfa3/);

    // 2. Starter game without logic/Cargo.toml preserves Game::ID instead of the checkout folder name.
    const starterDir = resolve(parent, 'wt-starter-99');
    write(resolve(starterDir, 'app.contract'), 'component App\n  view\n    text "hi"\n');
    write(resolve(starterDir, 'logic/src/lib.rs'), 'impl Game for SkyHop {\n    const ID: &\'static str = "sky-hop";\n}\n');
    createApp(starterDir, { update: true });
    assert.match(readFileSync(resolve(starterDir, 'exact.mjs'), 'utf8'), /name: "sky-hop"/);
    assert.match(readFileSync(resolve(starterDir, 'AGENTS.md'), 'utf8'), /^# sky-hop: an Exact game$/m);
    assert.doesNotMatch(readFileSync(resolve(starterDir, 'exact.mjs'), 'utf8'), /wt-starter-99/);
    assert.doesNotMatch(readFileSync(resolve(starterDir, 'AGENTS.md'), 'utf8'), /wt-starter-99/);

    // 3. Crate not ending in -logic (or degenerate "-logic") falls back safely to the directory name.
    const fallbackDir = resolve(parent, 'plain-game');
    write(resolve(fallbackDir, 'app.contract'), 'component App\n  view\n    text "hi"\n');
    write(resolve(fallbackDir, 'logic/Cargo.toml'), '[package]\nname = "-logic"\nversion = "0.1.0"\nedition = "2021"\n');
    write(resolve(fallbackDir, 'logic/src/lib.rs'), 'impl Game for Plain {\n    const ID: &\'static str = "plain";\n}\n');
    createApp(fallbackDir, { update: true });
    assert.match(readFileSync(resolve(fallbackDir, 'exact.mjs'), 'utf8'), /name: "plain-game"/);
    assert.match(readFileSync(resolve(fallbackDir, 'AGENTS.md'), 'utf8'), /^# plain-game: an Exact game$/m);
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('an iOS archive repairs manifests overwritten under a matching stamp (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-update-shells-')));
  const env = updateTestEnv(parent);
  try {
    withEnv(env, () => {
      const checkout = realpathSync(root), oldCheckout = resolve(parent, 'old-exact');
      write(resolve(oldCheckout, 'scripts/app-cli.mjs'), '');
      const head = spawnSync('git', ['-C', checkout, 'rev-parse', 'HEAD'], { env, encoding: 'utf8' });
      assert.equal(head.status, 0, head.stderr);
      const app = resolve(parent, 'photo-report');
      createApp(app, { with: ['ios'] });
      const run = (args, environment = env) => spawnSync(process.execPath, ['exact.mjs', ...args], {
        cwd: app, env: environment, encoding: 'utf8',
      });
      const { workspace } = ensureShells(app);
      const shellLock = resolve(workspace, 'Cargo.lock');
      // Resolve the workspace lock from the index, even when the crate sources are absent.
      const locked = spawnSync('cargo', ['update', '--workspace', '--offline'], { cwd: workspace, env, encoding: 'utf8' });
      assert.equal(locked.status, 0, locked.stderr || locked.error?.message);
      const captured = readFileSync(shellLock, 'utf8') + '\n# captured by the app\n';
      write(resolve(app, 'Cargo.lock'), captured);
      const stampPath = resolve(workspace, '.stamp.json');
      const stamp = () => JSON.parse(readFileSync(stampPath, 'utf8'));
      linkCheckout(app, undefined, oldCheckout);
      // An older generator can rewrite the manifests and then fail before replacing the stamp.
      const manifests = ['Cargo.toml', 'apple/Cargo.toml'].map(file => {
        const path = resolve(workspace, file), current = readFileSync(path, 'utf8');
        const from = dirname(path);
        const stale = current.replaceAll(pathWithin(from, checkout) + '/', pathWithin(from, oldCheckout) + '/');
        assert.notEqual(stale, current, file);
        writeFileSync(path, stale);
        return { path, current, stale };
      });
      const update = run(['update'], { ...env, EXACT: checkout });
      assert.equal(update.status, 0, update.stdout + update.stderr);
      assert.equal(realpathSync(resolve(app, '.exact/checkout')), checkout);
      assert.equal(stamp().exact2, checkout);
      for (const { path, stale } of manifests) assert.equal(readFileSync(path, 'utf8'), stale);

      const archive = run(['ios', '--device', '--archive', 'out.ipa', '--unsigned']);
      if (process.platform === 'win32') {
        assert.equal(archive.status, 2, archive.stdout + archive.stderr);
        assert.match(archive.stderr, /iOS builds run on Linux through WSL/);
      } else {
        assert.equal(archive.status, 1, archive.stdout + archive.stderr);
        assert.match(archive.stderr, /distribution bundle requires an AppIcon/);
      }
      assert.equal(stamp().exact2, checkout);
      assert.equal(stamp().commit, head.stdout.trim());
      for (const { path, current } of manifests) assert.equal(readFileSync(path, 'utf8'), current);
      assert.equal(readFileSync(shellLock, 'utf8'), captured);
      const metadata = spawnSync('cargo', ['metadata', '--no-deps', '--offline', '--format-version', '1'], {
        cwd: workspace, env, encoding: 'utf8',
      });
      assert.equal(metadata.status, 0, metadata.stderr || metadata.error?.message);
      const apple = JSON.parse(metadata.stdout).packages.find(pkg => pkg.name === 'photo-report-apple');
      assert.equal(realpathSync(apple.dependencies.find(dep => dep.name === 'exact-apple').path), realpathSync(resolve(checkout, 'host/apple')));
    });
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('a process from the previous checkout cannot rewrite the app workspace (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-shells-checkout-')));
  try {
    const app = resolve(parent, 'photo-report'), next = resolve(parent, 'next-exact');
    createApp(app, { with: ['ios'] });
    write(resolve(next, 'scripts/app-cli.mjs'), '');
    write(resolve(app, 'Cargo.lock'), 'version = 4\n');
    linkCheckout(app, undefined, next);
    assert.throws(() => ensureShells(app), error => {
      assert.match(error.message, /From the app, run `EXACT=.* bun exact.mjs <verb>` to select this checkout/);
      assert.ok(error.message.includes(realpathSync(root)), error.message);
      assert.ok(error.message.includes(next), error.message);
      return true;
    });
    assert.equal(existsSync(resolve(app, '.exact/shells/Cargo.toml')), false);
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('a checkout switch cannot replace a native workspace in use (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-shells-in-use-')));
  try {
    const app = resolve(parent, 'photo-report'), oldCheckout = resolve(parent, 'old-exact');
    createApp(app);
    write(resolve(app, 'Cargo.lock'), 'version = 4\n');
    const { workspace } = ensureShells(app);
    const stampPath = resolve(workspace, '.stamp.json');
    const stamp = readFileSync(stampPath, 'utf8');
    const manifestPath = resolve(workspace, 'Cargo.toml'), original = readFileSync(manifestPath, 'utf8');
    write(resolve(oldCheckout, 'scripts/app-cli.mjs'), '');
    const release = useShellCheckout(app);
    try {
      assert.throws(() => linkCheckout(app, undefined, oldCheckout), /Stop that build or dev loop/);
      assert.equal(readFileSync(stampPath, 'utf8'), stamp);
      assert.equal(readFileSync(manifestPath, 'utf8'), original);
      assert.equal(realpathSync(resolve(app, '.exact/checkout')), realpathSync(root));
    } finally { release(); }
    assert.equal(linkCheckout(app, undefined, oldCheckout).retargeted, true);
    assert.equal(realpathSync(resolve(app, '.exact/checkout')), oldCheckout);
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test('a failed refresh cannot leave a stamp that accepts the rewritten manifests (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-shells-interrupted-')));
  try {
    const app = resolve(parent, 'interrupted');
    createApp(app);
    const manifest = JSON.parse(readFileSync(resolve(app, 'app.json'), 'utf8'));
    const captured = resolve(app, 'Cargo.lock'), lock = 'version = 4\n';
    writeFileSync(captured, lock);
    const emptyPath = resolve(parent, 'empty-bin');
    mkdirSync(emptyPath);
    const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => key.toLowerCase() !== 'path'));
    withEnv({ ...env, PATH: emptyPath }, () => {
      const { workspace } = ensureShells(app, manifest);
      const workspaceManifest = resolve(workspace, 'Cargo.toml'), stampPath = resolve(workspace, '.stamp.json');
      const original = readFileSync(workspaceManifest, 'utf8');
      rmSync(captured);
      rmSync(resolve(workspace, 'Cargo.lock'));
      const ios = { ...manifest, host: { ...manifest.host, ios: {} } };
      assert.throws(() => ensureShells(app, ios), /cargo was not found on PATH/);
      assert.match(readFileSync(workspaceManifest, 'utf8'), /members = \["web", "apple"\]/);
      const stampedAfterFailure = existsSync(stampPath);

      const release = takeLock(resolve(app, '.exact/shells.use.lock'), { shared: true });
      try {
        writeFileSync(captured, lock);
        ensureShells(app, manifest);
      } finally { release(); }
      assert.equal(readFileSync(workspaceManifest, 'utf8'), original);
      assert.equal(stampedAfterFailure, false);
    });
  } finally { rmSync(parent, { recursive: true, force: true }); }
});

test.skipIf(process.platform === 'win32')('adding iOS refreshes the derived lock before the archive hook (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-update-shell-lock-')));
  try {
    const env = updateTestEnv(parent), app = resolve(parent, 'photo-report');
    withEnv(env, () => createApp(app));
    const { workspace } = withEnv(env, () => ensureShells(app));
    const check = (...flags) => spawnSync('cargo', ['update', '--workspace', '--offline', ...flags], { cwd: workspace, env, encoding: 'utf8' });
    const initial = check();
    assert.equal(initial.status, 0, initial.stderr || initial.error?.message);
    const shellLock = resolve(workspace, 'Cargo.lock'), oldLock = readFileSync(shellLock, 'utf8');
    assert.doesNotMatch(oldLock, /name = "photo-report-apple"/);

    const manifestPath = resolve(app, 'app.json');
    const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
    manifest.host.ios = {};
    manifest.before_build = ['cargo', 'update', '--manifest-path', '.exact/shells/Cargo.toml', '--workspace', '--locked', '--offline'];
    writeFileSync(manifestPath, JSON.stringify(manifest));
    const archive = spawnSync(process.execPath, ['exact.mjs', 'ios', '--device', '--archive', 'out.ipa', '--unsigned'], {
      cwd: app, env, encoding: 'utf8',
    });
    assert.equal(archive.status, 1, archive.stdout + archive.stderr);
    assert.match(archive.stderr, /distribution bundle requires an AppIcon/);
    assert.match(readFileSync(shellLock, 'utf8'), /name = "photo-report-apple"/);
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 120_000);

test('a stale generated workspace recovers a truncated derived lock (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-shells-damaged-lock-')));
  try {
    const env = updateTestEnv(parent), app = resolve(parent, 'photo-report');
    withEnv(env, () => {
      const workspace = resolve(app, '.exact/shells'), shellLock = resolve(workspace, 'Cargo.lock');
      const truncated = 'version = 4\n[[package';
      write(shellLock, truncated);
      if (process.platform !== 'win32') chmodSync(shellLock, 0o000);
      writeFileSync(resolve(workspace, '.stamp.json'), '{}');
      ensureShells(app);
      assert.match(readFileSync(shellLock, 'utf8'), /name = "photo-report-web"/);

      const captured = resolve(app, 'Cargo.lock');
      writeFileSync(captured, truncated);
      assert.throws(() => settleLock(app, workspace, captured, { metadata: false }), /failed to parse lock file/);
      assert.equal(readFileSync(captured, 'utf8'), truncated);
    });
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 120_000);

test.skipIf(process.platform === 'win32')('an iOS before_build can create a local Cargo dependency while holding the checkout (#3684)', () => {
  const parent = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-shells-before-build-')));
  try {
    const env = updateTestEnv(parent), app = resolve(parent, 'photo-report');
    withEnv(env, () => createApp(app, { rust: true, with: ['ios'] }));
    const next = resolve(parent, 'next-exact');
    write(resolve(next, 'scripts/app-cli.mjs'), '');
    const manifestPath = resolve(app, 'app.json'), manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
    const dependency = 'data/generated/Cargo.toml';
    const hook = `import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { linkCheckout } from ${JSON.stringify(import.meta.resolve('../scripts/paths.mjs'))};
assert.throws(() => linkCheckout(process.cwd(), undefined, ${JSON.stringify(next)}), /Stop that build or dev loop/);
mkdirSync('data/generated', { recursive: true });
writeFileSync(${JSON.stringify(dependency)}, ${JSON.stringify(packageText('generated'))});
writeFileSync('data/generated/lib.rs', '');`;
    writeFileSync(manifestPath, JSON.stringify({ ...manifest, before_build: ['bun', '-e', hook] }));
    const data = resolve(app, 'data/Cargo.toml');
    writeFileSync(data, `${readFileSync(data, 'utf8')}generated = { path = "generated" }\n`);
    const archive = spawnSync(process.execPath, ['exact.mjs', 'ios', '--device', '--archive', 'out.ipa', '--unsigned'], {
      cwd: app, env, encoding: 'utf8',
    });
    assert.equal(archive.status, 1, archive.stdout + archive.stderr);
    assert.match(archive.stderr, /distribution bundle requires an AppIcon/);
    assert.equal(readFileSync(resolve(app, dependency), 'utf8'), packageText('generated'));
    assert.equal(linkCheckout(app, undefined, next).retargeted, true);
  } finally { rmSync(parent, { recursive: true, force: true }); }
}, 60_000);

test('update preserves app-owned exact-update-trust-gate, normalizes commented older Apple build.rs, and creates atomic temps exclusively', () => {
  const scratch = mkdtempSync(resolve(tmpdir(), 'exact-trust-gate-r16-'));
  try {
    // 1. App-owned dependency named `exact-update-trust-gate` pointing at `../local-helper` must
    // never be relocated to Exact's tools/update-trust-gate or mistaken for Exact's gate, while a
    // genuine old-checkout path IS relocated.
    const aliasApp = resolve(scratch, 'alias-helper');
    createApp(aliasApp, { with: ['android'] });
    const { workspace, crates } = ensureShells(aliasApp);
    for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...crates]) {
      cpSync(resolve(workspace, entry), resolve(aliasApp, entry), { recursive: true });
    }
    rmSync(workspace, { recursive: true, force: true });
    write(resolve(aliasApp, 'local-helper/Cargo.toml'), '[package]\nname = "exact-update-trust-gate"\nversion = "0.1.0"\nedition = "2021"\n');
    write(resolve(aliasApp, 'local-helper/src/lib.rs'), 'pub fn helper_fn() -> u32 { 42 }\n');
    const rootToml = readFileSync(resolve(aliasApp, 'Cargo.toml'), 'utf8');
    writeFileSync(resolve(aliasApp, 'Cargo.toml'), rootToml.replace(/^members\s*=\s*\[/m, 'members = ["local-helper", '));
    const androidTomlPath = resolve(aliasApp, 'android/Cargo.toml');
    const androidToml = readFileSync(androidTomlPath, 'utf8')
      .replace(/^exact-update-trust-gate\s*=\s*\{[^\n]*\}\n/m, '')
      .replace(/\[build-dependencies\]\n/, '[build-dependencies]\nmy-helper = { package = "exact-update-trust-gate", path = "../local-helper" }\n')
      + '\n[dependencies]\nmy-helper = { package = "exact-update-trust-gate", path = "../local-helper" }\n';
    writeFileSync(androidTomlPath, androidToml);
    const customAndroidBuild = 'fn main() {\n    let _ = my_helper::helper_fn();\n    exact_js_bake::build_android(std::path::Path::new("..")).unwrap();\n}\n';
    writeFileSync(resolve(aliasApp, 'android/build.rs'), customAndroidBuild);
    createApp(aliasApp, { update: true });
    const updatedDoc = Bun.TOML.parse(readFileSync(androidTomlPath, 'utf8'));
    assert.equal(updatedDoc.dependencies?.['my-helper']?.path, '../local-helper', 'runtime aliased local helper preserved');
    assert.equal(updatedDoc['build-dependencies']?.['my-helper']?.path, '../local-helper', 'build aliased local helper preserved');
    assert.equal(updatedDoc['build-dependencies']?.['exact-update-trust-gate'], undefined, 'must not install Exact gate beside custom build.rs');
    assert.equal(readFileSync(resolve(aliasApp, 'android/build.rs'), 'utf8'), customAndroidBuild);

    const movedCrates = new Map([['exact-update-trust-gate', resolve(root, 'tools/update-trust-gate')]]);
    const localOwn = '[build-dependencies]\nmy-helper = { package = "exact-update-trust-gate", path = "../local-helper" }\n';
    assert.equal(editManifest(localOwn, resolve(aliasApp, 'android'), movedCrates).text, localOwn, 'local-helper stays put');
    const relocated = editManifest('[build-dependencies]\nexact-update-trust-gate = { path = "/nowhere/old-exact/tools/update-trust-gate" }\n', resolve(aliasApp, 'android'), movedCrates).text;
    assert.equal(Bun.TOML.parse(relocated)['build-dependencies']['exact-update-trust-gate'].path, pathFrom(resolve(aliasApp, 'android'), resolve(root, 'tools/update-trust-gate')));

    // 2. Commented older Apple `build.rs` (both plain and with workspace-renamed `baker`) is
    // normalized by tokens to `Ok("ios" | "tvos" | "watchos")` before enabling the gate, preserving
    // comments and respecting read-only permissions atomically.
    const jsBakePath = pathFrom(resolve(scratch, 'apple-commented/apple'), resolve(root, 'js/bake'));
    const commentedApple = resolve(scratch, 'apple-commented');
    const commentedOlder = `// App shell\n${EARLIER_APPLE_BUILD_SCRIPT}`;
    write(resolve(commentedApple, 'apple/Cargo.toml'), `[package]\nname = "commented-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["rlib"]\n\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\n`);
    write(resolve(commentedApple, 'apple/build.rs'), commentedOlder);
    write(resolve(commentedApple, 'apple/src/lib.rs'), '');
    if (process.getuid?.() !== 0) {
      chmodSync(resolve(commentedApple, 'apple/build.rs'), 0o444);
      assert.throws(() => reconcileAuthoredHosts(commentedApple, { deploy: { store: { macos: '0', ios: 'A' } } }), { code: 'EACCES' });
      assert.doesNotMatch(readFileSync(resolve(commentedApple, 'apple/Cargo.toml'), 'utf8'), /exact-update-trust-gate/, 'read-only commented older Apple build.rs leaves Cargo.toml untouched');
      chmodSync(resolve(commentedApple, 'apple/build.rs'), 0o644);
    }
    reconcileAuthoredHosts(commentedApple, { deploy: { store: { macos: '0', ios: 'A' } } });
    const upgradedAppleText = readFileSync(resolve(commentedApple, 'apple/build.rs'), 'utf8');
    assert.ok(upgradedAppleText.startsWith('// App shell\n'), 'leading comment preserved');
    assert.match(upgradedAppleText, /Ok\("ios" \| "tvos" \| "watchos"\)/, 'tvos/watchos arm added');
    assert.match(upgradedAppleText, /extern crate exact_update_trust_gate as _;/);
    assert.ok(Bun.TOML.parse(readFileSync(resolve(commentedApple, 'apple/Cargo.toml'), 'utf8'))['build-dependencies']?.['exact-update-trust-gate']?.path);
    const notesSecond = reconcileAuthoredHosts(commentedApple, { deploy: { store: { macos: '0', ios: 'A' } } });
    assert.deepEqual(notesSecond, [], 'second reconciliation is idempotent');

    // Workspace-inherited renamed `baker` with commented older Apple build.rs.
    const renamedApple = resolve(scratch, 'apple-renamed-older');
    write(resolve(renamedApple, 'Cargo.toml'), `[workspace]\nmembers = ["apple"]\nresolver = "2"\n\n[workspace.dependencies]\nbaker = { package = "exact-js-bake", path = ${JSON.stringify(pathFrom(renamedApple, resolve(root, 'js/bake')))} }\n`);
    write(resolve(renamedApple, 'apple/Cargo.toml'), '[package]\nname = "renamed-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["rlib"]\n\n[build-dependencies]\nbaker.workspace = true\n');
    write(resolve(renamedApple, 'apple/build.rs'), `// Custom header\n${EARLIER_APPLE_BUILD_SCRIPT.replace('exact_js_bake::build', 'baker::build')}`);
    write(resolve(renamedApple, 'apple/src/lib.rs'), '');
    reconcileAuthoredHosts(renamedApple, { deploy: { store: { macos: '0', ios: 'A' } } });
    const renamedUpgraded = readFileSync(resolve(renamedApple, 'apple/build.rs'), 'utf8');
    assert.ok(renamedUpgraded.startsWith('// Custom header\n'));
    assert.match(renamedUpgraded, /Ok\("ios" \| "tvos" \| "watchos"\)/);
    assert.match(renamedUpgraded, /baker::build\(/);
    assert.match(renamedUpgraded, /extern crate exact_update_trust_gate as _;/);

    // 3. `replaceFileAtomically` creates temporary files exclusively (O_CREAT|O_EXCL), retries past
    // collisions without touching pre-existing hard-linked siblings, and removes nothing on exhaustion.
    const atomDir = resolve(scratch, 'atomic-excl');
    const targetFile = resolve(atomDir, 'build.rs');
    const siblingFile = resolve(atomDir, 'sibling.rs');
    write(targetFile, 'original\n');
    write(siblingFile, 'sibling-contents\n');
    if (process.platform !== 'win32') chmodSync(targetFile, 0o640);
    const exclScript = `
      import assert from 'node:assert/strict';
      import { existsSync, linkSync, readFileSync } from 'node:fs';
      import { resolve } from 'node:path';
      import { replaceFileAtomically } from ${JSON.stringify(resolve(import.meta.dir, 'update-manifests.mjs'))};
      const dir = ${JSON.stringify(atomDir)};
      const target = resolve(dir, 'build.rs');
      const sibling = resolve(dir, 'sibling.rs');
      for (let seq = 1; seq <= 3; seq++) {
        linkSync(sibling, resolve(dir, \`.build.rs.exact-update.\${process.pid}.\${seq}.tmp\`));
      }
      replaceFileAtomically(target, 'updated\\n');
      assert.equal(readFileSync(target, 'utf8'), 'updated\\n');
      assert.equal(readFileSync(sibling, 'utf8'), 'sibling-contents\\n', 'hard-linked sibling untouched');
      for (let seq = 1; seq <= 3; seq++) {
        const colliding = resolve(dir, \`.build.rs.exact-update.\${process.pid}.\${seq}.tmp\`);
        assert.ok(existsSync(colliding), \`colliding file \${seq} must not be deleted\`);
        assert.equal(readFileSync(colliding, 'utf8'), 'sibling-contents\\n');
      }
      for (let seq = 5; seq <= 68; seq++) {
        linkSync(sibling, resolve(dir, \`.build.rs.exact-update.\${process.pid}.\${seq}.tmp\`));
      }
      assert.throws(() => replaceFileAtomically(target, 'third\\n'), /could not create unique temporary file/);
      assert.equal(readFileSync(target, 'utf8'), 'updated\\n');
      assert.equal(readFileSync(sibling, 'utf8'), 'sibling-contents\\n');
      for (let seq = 5; seq <= 68; seq++) {
        assert.ok(existsSync(resolve(dir, \`.build.rs.exact-update.\${process.pid}.\${seq}.tmp\`)));
      }
    `;
    const exclRun = spawnSync(process.execPath, ['-e', exclScript], { cwd: root, encoding: 'utf8' });
    assert.equal(exclRun.status, 0, exclRun.stderr || exclRun.stdout);
  } finally { rmSync(scratch, { recursive: true, force: true }); }
}, 60_000);
