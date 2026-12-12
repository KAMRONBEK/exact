import { test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { ANDROID_TARGET, androidHermesDir, androidToolchainEnv } from './android-abi.mjs';
import { androidJavaEnv } from './agent-android.mjs';
import { PINNED_RUST } from './app.mjs';
// Reference tested modules directly so scripts/affected.mjs traces this suite's inputs.
import '../game/new.mjs';
import './app-shells.mjs';
import './cargo-check.mjs';
import './linked-plan.mjs';

const REPO_ROOT = resolve(import.meta.dir, '..');

const ISOLATED_ENV_KEYS = [
  'CARGO_RESOLVER_LOCKFILE_PATH',
  'EXACT_UPDATE_TRUST',
  'EXACT_UPDATE_RECEIPT',
  'EXACT_UPDATE_GENESIS',
  'EXACT_BAKE_ANALYSIS',
  'EXACT_UPDATE_TRUST_GATE',
  'EXACT_APPSTORE',
  'CARGO_TARGET_DIR',
  'CARGO_BUILD_BUILD_DIR',
  'CARGO_BUILD_TARGET',
  'SDKROOT',
  'EXACT_APP_DIR',
  'EXACT_VARIANT',
  'EXACT_VARIANT_APP',
  'RUSTFLAGS',
  'CARGO_ENCODED_RUSTFLAGS',
  'CARGO_BUILD_RUSTFLAGS',
];

function cleanTrustEnv(extra = {}) {
  const env = { ...process.env, ...extra };
  for (const key of ISOLATED_ENV_KEYS) {
    if (!(key in extra)) delete env[key];
  }
  return env;
}

/** Run a fixture in a fresh Bun process with an isolated CARGO_HOME (no caller config.toml) and
 * lockfile, trust and cross-target variables cleared before any build helper loads or invokes Cargo. */
function runIsolated(fn, extra = {}) {
  const realCargoHome = process.env.CARGO_HOME || resolve(homedir(), '.cargo');
  const cargoHome = mkdtempSync(resolve(tmpdir(), 'exact-trust-gate-cargo-home-'));
  for (const entry of ['registry', 'git', 'bin', 'hermes-lean-sys']) {
    const src = resolve(realCargoHome, entry);
    if (existsSync(src)) symlinkSync(realpathSync(src), resolve(cargoHome, entry), 'junction');
  }
  try {
    const result = spawnSync(
      process.execPath,
      ['-e', `await (${fn.toString()})(${JSON.stringify(REPO_ROOT)})`],
      { cwd: REPO_ROOT, env: cleanTrustEnv({ CARGO_HOME: cargoHome, ...extra }), encoding: 'utf8', maxBuffer: 64 << 20 },
    );
    if (result.error || result.status !== 0) {
      throw new Error(
        `isolated trust-gate fixture failed (exit ${result.status ?? result.signal}):\n`
        + `${result.error?.message ?? ''}\n${result.stdout ?? ''}\n${result.stderr ?? ''}`,
      );
    }
  } finally {
    rmSync(cargoHome, { recursive: true, force: true });
  }
}

const hasAndroidTrustGateEnv = (() => {
  if (process.platform === 'win32' || !androidJavaEnv()) return false;
  try {
    const targets = spawnSync('rustup', ['target', 'list', '--installed', '--toolchain', PINNED_RUST], { encoding: 'utf8' });
    return targets.status === 0 && targets.stdout.split('\n').includes(ANDROID_TARGET) && !!androidHermesDir() && !!androidToolchainEnv();
  } catch { return false; }
})();

test('generated and authored shells attach idle exact-update-trust-gate in [build-dependencies] across TypeScript and rust.data shells without runtime crate-root edits', () => {
  runIsolated(async (repoRoot) => {
    const assert = await import('node:assert/strict');
    const { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const { resolve } = await import('node:path');
    const { createApp } = await import(resolve(repoRoot, 'game/new.mjs'));
    const { authoredCrates, ensureShells } = await import(resolve(repoRoot, 'scripts/app-shells.mjs'));

    const scratch = mkdtempSync(resolve(tmpdir(), 'exact-shells-trust-gate-'));
    const hasBuildGate = toml => Boolean(Bun.TOML.parse(toml)['build-dependencies']?.['exact-update-trust-gate']?.path);
    const hasRuntimeGate = toml => {
      const doc = Bun.TOML.parse(toml);
      if (doc.dependencies?.['exact-update-trust-gate']) return true;
      return Object.values(doc.target ?? {}).some(t => Boolean(t?.dependencies?.['exact-update-trust-gate']));
    };
    try {
      const dir = resolve(scratch, 'demo');
      createApp(dir, { with: ['ios', 'macos', 'linux', 'android', 'windows'] });
      const manifestPath = resolve(dir, 'app.json');
      const base = JSON.parse(readFileSync(manifestPath, 'utf8'));
      const expectGated = { web: false, apple: true, linux: true, android: true, windows: false };
      const setStore = store => {
        const next = { ...base, deploy: { ...base.deploy, store } };
        writeFileSync(manifestPath, JSON.stringify(next, null, 2) + '\n');
        return next;
      };

      for (const [label, store, expectAndroidUpdate] of [
        ['all-0', { web: '0', ios: '0', macos: '0', linux: '0', android: '0', windows: '0' }, false],
        ['android-A', { web: '0', ios: '0', macos: '0', linux: '0', android: 'A', windows: '0' }, true],
        ['linux-A', { web: '0', ios: '0', macos: '0', linux: 'A', android: '0', windows: '0' }, false],
        ['all-A', { web: '0', ios: 'A', macos: 'A', linux: 'A', android: 'A', windows: '0' }, true],
      ]) {
        const manifest = setStore(store);
        const { workspace } = ensureShells(dir);
        const authored = authoredCrates(dir, manifest, 'demo', ['web', 'apple', 'linux', 'android', 'windows']);
        for (const kind of ['web', 'apple', 'linux', 'android', 'windows']) {
          const genToml = readFileSync(resolve(workspace, kind, 'Cargo.toml'), 'utf8');
          const authToml = authored[kind]['Cargo.toml'];
          assert.equal(hasBuildGate(genToml), expectGated[kind], `${label} generated ${kind} build-dep`);
          assert.equal(hasBuildGate(authToml), expectGated[kind], `${label} authored ${kind} build-dep`);
          assert.equal(hasRuntimeGate(genToml), false, `${label} generated ${kind} must have no runtime dep`);
          assert.equal(hasRuntimeGate(authToml), false, `${label} authored ${kind} must have no runtime dep`);
          const genDoc = Bun.TOML.parse(genToml), authDoc = Bun.TOML.parse(authToml);
          // No Cargo feature may activate enforcement, so `--all-features` never demands a receipt for store "0".
          assert.equal(genDoc.features?.['update-trust-gate'], undefined, `${label} generated ${kind} feature`);
          assert.equal(authDoc.features?.['update-trust-gate'], undefined, `${label} authored ${kind} feature`);
          const genBuild = readFileSync(resolve(workspace, kind, 'build.rs'), 'utf8');
          if (expectGated[kind]) assert.match(genBuild, /^extern crate exact_update_trust_gate as _;/, `${label} ${kind} build.rs`);
          else assert.doesNotMatch(genBuild, /exact_update_trust_gate/, `${label} ${kind} build.rs`);
        }
        assert.equal(Bun.TOML.parse(readFileSync(resolve(workspace, 'android/Cargo.toml'), 'utf8')).lints, undefined, `${label} generated android lints`);
        assert.equal(Bun.TOML.parse(authored.android['Cargo.toml']).lints, undefined, `${label} authored android lints`);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'android/src/lib.rs'), 'utf8'), /exact_update_trust_gate/);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'linux/src/main.rs'), 'utf8'), /exact_update_trust_gate/);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'apple/src/lib.rs'), 'utf8'), /exact_update_trust_gate/);
        assert.equal(readFileSync(resolve(workspace, 'android/Cargo.toml'), 'utf8').includes('exact-painted-update ='), expectAndroidUpdate);
        assert.equal(ensureShells(dir).wrote, false);
      }

      // Generated rust.data shells (both mixed with app.ts and Rust-only) also attach idle
      // exact-update-trust-gate in [build-dependencies] so store-"A" production builds fail early.
      mkdirSync(resolve(dir, 'data/src'), { recursive: true });
      writeFileSync(resolve(dir, 'data/Cargo.toml'), '[package]\nname = "demo-data"\nversion = "0.1.0"\nedition = "2021"\nworkspace = "../.exact/shells"\n');
      writeFileSync(resolve(dir, 'data/src/lib.rs'), '#[derive(Default)]\npub struct Demo;\n');
      const rustAllA = { ...base, rust: { data: { crate: 'demo-data', type: 'demo_data::Demo' } }, deploy: { ...base.deploy, store: { web: '0', ios: 'A', macos: 'A', linux: 'A', android: 'A', windows: '0' } } };
      for (const [label, dropTs] of [['mixed rust+ts', false], ['rust-only', true]]) {
        if (dropTs) rmSync(resolve(dir, 'app.ts'));
        writeFileSync(manifestPath, JSON.stringify(rustAllA, null, 2) + '\n');
        const { workspace } = ensureShells(dir);
        const authored = authoredCrates(dir, rustAllA, 'demo', ['web', 'apple', 'linux', 'android', 'windows']);
        for (const kind of ['web', 'apple', 'linux', 'android', 'windows']) {
          assert.equal(hasBuildGate(readFileSync(resolve(workspace, kind, 'Cargo.toml'), 'utf8')), expectGated[kind], `${label} generated ${kind}`);
          assert.equal(hasBuildGate(authored[kind]['Cargo.toml']), expectGated[kind], `${label} authored ${kind}`);
          assert.equal(hasRuntimeGate(readFileSync(resolve(workspace, kind, 'Cargo.toml'), 'utf8')), false, `${label} generated ${kind} runtime`);
          assert.equal(hasRuntimeGate(authored[kind]['Cargo.toml']), false, `${label} authored ${kind} runtime`);
        }
        assert.match(readFileSync(resolve(workspace, 'android/Cargo.toml'), 'utf8'), /exact-painted-update =/);
        assert.match(readFileSync(resolve(workspace, 'android/build.rs'), 'utf8'), /^extern crate exact_update_trust_gate as _;/);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'android/src/lib.rs'), 'utf8'), /exact_update_trust_gate/);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'linux/src/main.rs'), 'utf8'), /exact_update_trust_gate/);
        assert.doesNotMatch(readFileSync(resolve(workspace, 'apple/src/lib.rs'), 'utf8'), /exact_update_trust_gate/);
      }
    } finally { rmSync(scratch, { recursive: true, force: true }); }
  });
}, 60000);

test('linked Apple TypeScript admission uses the baker environment, rejects empty receipts, and resists cross targets, SDKROOT, and cold vendored registries', () => {
  runIsolated(async (repoRoot) => {
    const assert = await import('node:assert/strict');
    const { spawnSync } = await import('node:child_process');
    const { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const { resolve } = await import('node:path');
    const { checkUpdateTrustGate } = await import(resolve(repoRoot, 'scripts/app.mjs'));
    const { APPLE_BUILD_SCRIPT } = await import(resolve(repoRoot, 'scripts/linked-plan.mjs'));

    const gatePath = resolve(repoRoot, 'tools/update-trust-gate');
    const scratch = mkdtempSync(resolve(tmpdir(), 'exact-linked-trust-gate-'));
    const prodEnv = { ...process.env, EXACT_UPDATE_TRUST: 'production', CARGO_BUILD_JOBS: '1' };
    const write = (rootDir, rel, text) => {
      const file = resolve(rootDir, rel);
      mkdirSync(resolve(file, '..'), { recursive: true });
      writeFileSync(file, text);
    };

    try {
      // 1. Linked Apple TypeScript baker environment: runs in cargoEnvironment(env)
      // without .cargo/config.toml [env] overrides, matching bakeOutside.
      const linkedDir = resolve(scratch, 'linked-apple-ts');
      write(linkedDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
      write(linkedDir, '.cargo/config.toml', '[env]\nEXACT_UPDATE_GENESIS = { value = "0", force = true }\n');
      write(linkedDir, 'Cargo.toml', '[workspace]\nmembers = ["apple"]\nresolver = "2"\n');
      write(linkedDir, 'apple/Cargo.toml', `[package]\nname = "linked-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[lib]\ncrate-type = ["rlib"]\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
      write(linkedDir, 'apple/build.rs', `extern crate exact_update_trust_gate as _;\n\n${APPLE_BUILD_SCRIPT}`);
      write(linkedDir, 'apple/src/lib.rs', '');
      write(linkedDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.linked', name: 'Linked' }, deploy: { store: { macos: 'A', ios: 'A' } } }));
      const linkedLockEnv = { ...prodEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(linkedDir, 'Cargo.lock') };
      const linkedLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: linkedDir, env: linkedLockEnv, encoding: 'utf8' });
      assert.equal(linkedLock.status, 0, linkedLock.stderr);
      const linkedApp = {
        dir: linkedDir, workspace: linkedDir, target: resolve(linkedDir, 'target'), generated: true,
        id: 'com.exact.linked', name: 'linked',
        manifest: { app: { id: 'com.exact.linked', name: 'Linked' }, deploy: { store: { macos: 'A', ios: 'A' } } },
        crate: kind => `linked-${kind}`,
      };
      const linkedEnv = { ...linkedLockEnv, CARGO_TARGET_DIR: resolve(linkedDir, 'target'), CARGO_BUILD_BUILD_DIR: resolve(linkedDir, 'build') };

      // Shell has genesis=1 while .cargo/config.toml forces genesis=0: linked baker sees 1, so admission passes.
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-darwin', profile: 'release',
        env: { ...linkedEnv, EXACT_UPDATE_GENESIS: '1' }, linkedBaker: true, platform: 'macos',
      }), true);

      // Symmetric case: .cargo/config.toml sets genesis=1 while shell omits it: linked baker sees unset, so admission refuses.
      write(linkedDir, '.cargo/config.toml', '[env]\nEXACT_UPDATE_GENESIS = "1"\n');
      assert.throws(() => checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-darwin', profile: 'release',
        env: linkedEnv, linkedBaker: true, platform: 'macos',
      }), /exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT/);

      // Explicitly empty EXACT_UPDATE_RECEIPT="" refuses both alone and with EXACT_UPDATE_GENESIS=1,
      // preserving receipt precedence over genesis.
      for (const extra of [{ EXACT_UPDATE_RECEIPT: '' }, { EXACT_UPDATE_RECEIPT: '', EXACT_UPDATE_GENESIS: '1' }]) {
        assert.throws(() => checkUpdateTrustGate(linkedApp, {
          kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
          env: { ...linkedEnv, ...extra }, linkedBaker: true, platform: 'ios',
        }), /exact-update-trust-gate: EXACT_UPDATE_RECEIPT is empty/);
      }

      // Mac App Store EXACT_APPSTORE=1 passes for macos and refuses for ios in linked baker mode.
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-darwin', profile: 'release',
        env: { ...linkedEnv, EXACT_APPSTORE: '1' }, linkedBaker: true, platform: 'macos',
      }), true);
      assert.throws(() => checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: { ...linkedEnv, EXACT_APPSTORE: '1' }, linkedBaker: true, platform: 'ios',
      }), /exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT/);

      // Cross-target CARGO_BUILD_TARGET, configured [build] target, app-local [build].rustflags under
      // the default app-local target directory, and inherited SDKROOT never break host helper compilation.
      write(linkedDir, '.cargo/config.toml', '[build]\ntarget = "thumbv7em-none-eabihf"\nrustflags = ["-C", "link-arg=-framework", "-C", "link-arg=UIKit"]\n');
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: {
          ...linkedLockEnv,
          CARGO_TARGET_DIR: resolve(linkedDir, 'target-app-rustflags'),
          CARGO_BUILD_BUILD_DIR: resolve(linkedDir, 'build-app-rustflags'),
          EXACT_UPDATE_GENESIS: '1',
        },
        linkedBaker: true, platform: 'ios',
      }), true, 'app-local [build].rustflags under app target dir');
      for (const crossTarget of ['thumbv7em-none-eabihf', 'aarch64-apple-ios']) {
        assert.equal(checkUpdateTrustGate(linkedApp, {
          kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
          env: {
            ...linkedEnv,
            CARGO_TARGET_DIR: resolve(scratch, `cross-${crossTarget}`),
            CARGO_BUILD_BUILD_DIR: resolve(scratch, `cross-build-${crossTarget}`),
            CARGO_BUILD_TARGET: crossTarget,
            SDKROOT: resolve(scratch, 'nonexistent-iPhoneOS.sdk'),
            EXACT_UPDATE_GENESIS: '1',
          },
          linkedBaker: true, platform: 'ios',
        }), true, crossTarget);
      }

      // Global `$CARGO_HOME/config.toml` `[build].rustflags` and `[target.<host>].rustflags` overridden by
      // caller `CARGO_ENCODED_RUSTFLAGS=""` must never leak into compiling the linked host checker.
      const globalFlagsHome = resolve(scratch, 'global-rustflags-cargo-home');
      write(globalFlagsHome, 'config.toml', `[build]\nrustflags = ["-C", "link-arg=-lnonexistent_global_flag"]\n[target.${process.platform === 'darwin' ? (process.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin') : (process.arch === 'arm64' ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu')}]\nrustflags = ["-C", "link-arg=-lnonexistent_host_target_flag"]\n`);
      const globalFlagsEnv = {
        ...linkedLockEnv,
        CARGO_HOME: globalFlagsHome,
        CARGO_ENCODED_RUSTFLAGS: '',
        CARGO_TARGET_DIR: resolve(scratch, 'global-flags-target'),
        CARGO_BUILD_BUILD_DIR: resolve(scratch, 'global-flags-build'),
      };
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: { ...globalFlagsEnv, EXACT_UPDATE_GENESIS: '1' }, linkedBaker: true, platform: 'ios',
      }), true, 'global config rustflags overridden by empty CARGO_ENCODED_RUSTFLAGS');
      assert.throws(() => checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: globalFlagsEnv, linkedBaker: true, platform: 'ios',
      }), /exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT/);

      // Relative compiler/wrapper paths (e.g. RUSTC_WRAPPER=../tools/rustc-wrapper shared by sibling
      // workspaces) are resolved before Cargo changes cwd to the filesystem root.
      if (process.platform !== 'win32') {
        const { chmodSync } = await import('node:fs');
        const { delimiter } = await import('node:path');
        const wrapperPath = resolve(scratch, 'tools/rustc-wrapper');
        write(scratch, 'tools/rustc-wrapper', '#!/bin/sh\nexec "$@"\n');
        chmodSync(wrapperPath, 0o755);
        for (const [label, extra] of [
          ['relative RUSTC_WRAPPER', { RUSTC_WRAPPER: '../tools/rustc-wrapper' }],
          ['relative CARGO_BUILD_RUSTC_WRAPPER', { CARGO_BUILD_RUSTC_WRAPPER: '../tools/rustc-wrapper' }],
          ['relative PATH + bare RUSTC_WRAPPER', { RUSTC_WRAPPER: 'rustc-wrapper', PATH: `../tools${delimiter}${process.env.PATH}` }],
        ]) {
          const wrapEnv = {
            ...linkedLockEnv,
            ...extra,
            CARGO_TARGET_DIR: resolve(scratch, `wrap-target-${label.replace(/\W+/g, '-')}`),
            CARGO_BUILD_BUILD_DIR: resolve(scratch, `wrap-build-${label.replace(/\W+/g, '-')}`),
          };
          assert.equal(checkUpdateTrustGate(linkedApp, {
            kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
            env: { ...wrapEnv, EXACT_UPDATE_GENESIS: '1' }, linkedBaker: true, platform: 'ios',
          }), true, label);
          assert.throws(() => checkUpdateTrustGate(linkedApp, {
            kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
            env: wrapEnv, linkedBaker: true, platform: 'ios',
          }), /exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT/, label);
        }
      }

      // 2. App-local vendored dependencies with a completely cold Cargo registry and CARGO_NET_OFFLINE=true:
      // linked admission never resolves Exact's root workspace (e.g. windows-desk / windows-sys).
      const vendorDir = resolve(scratch, 'vendored-apple');
      const emptyCargoHome = resolve(scratch, 'empty-cargo-home');
      mkdirSync(emptyCargoHome, { recursive: true });
      write(vendorDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
      write(vendorDir, 'vendor/local-dep/Cargo.toml', '[package]\nname = "local-dep"\nversion = "0.1.0"\nedition = "2021"\n');
      write(vendorDir, 'vendor/local-dep/src/lib.rs', 'pub const READY: bool = true;\n');
      write(vendorDir, 'vendor/local-dep/.cargo-checksum.json', '{"files":{}}\n');
      write(vendorDir, '.cargo/config.toml', `[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "vendor"\n`);
      write(vendorDir, 'Cargo.toml', '[workspace]\nmembers = ["apple"]\nresolver = "2"\n');
      write(vendorDir, 'apple/Cargo.toml', `[package]\nname = "vendored-apple"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[lib]\ncrate-type = ["rlib"]\n[dependencies]\nlocal-dep = "0.1.0"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
      write(vendorDir, 'apple/build.rs', `extern crate exact_update_trust_gate as _;\n\n${APPLE_BUILD_SCRIPT}`);
      write(vendorDir, 'apple/src/lib.rs', '');
      write(vendorDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.vendored', name: 'Vendored' }, deploy: { store: { macos: 'A', ios: 'A' } } }));
      const coldEnv = {
        ...prodEnv,
        CARGO_HOME: emptyCargoHome,
        CARGO_NET_OFFLINE: 'true',
        CARGO_RESOLVER_LOCKFILE_PATH: resolve(vendorDir, 'Cargo.lock'),
        CARGO_TARGET_DIR: resolve(vendorDir, 'target'),
        CARGO_BUILD_BUILD_DIR: resolve(vendorDir, 'build'),
      };
      const vendorLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: vendorDir, env: coldEnv, encoding: 'utf8' });
      assert.equal(vendorLock.status, 0, vendorLock.stderr);
      const vendorApp = {
        dir: vendorDir, workspace: vendorDir, target: resolve(vendorDir, 'target'), generated: true,
        id: 'com.exact.vendored', name: 'vendored',
        manifest: { app: { id: 'com.exact.vendored', name: 'Vendored' }, deploy: { store: { macos: 'A', ios: 'A' } } },
        crate: kind => `vendored-${kind}`,
      };
      assert.equal(checkUpdateTrustGate(vendorApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: { ...coldEnv, EXACT_UPDATE_GENESIS: '1' }, linkedBaker: true, platform: 'ios',
      }), true);
      assert.throws(() => checkUpdateTrustGate(vendorApp, {
        kind: 'apple', target: 'aarch64-apple-ios', profile: 'release',
        env: coldEnv, linkedBaker: true, platform: 'ios',
      }), /exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT/);

      // 2b. WatchOS companion builds (`aarch64-apple-watchos`) run admission as a host-tuple check without
      // `-Zbuild-std` or watchOS target compilation (for both development and production builds), while still
      // honoring `.cargo/config.toml` `[env]` and rejecting `EXACT_APPSTORE=1` on non-macOS targets.
      const watchTarget = resolve(scratch, 'watch-gate-target');
      const watchBuildDir = resolve(scratch, 'watch-gate-build');
      const watchBaseEnv = {
        ...linkedLockEnv,
        CARGO_TARGET_DIR: watchTarget,
        CARGO_BUILD_BUILD_DIR: watchBuildDir,
        SDKROOT: resolve(scratch, 'nonexistent-WatchOS.sdk'),
        CARGO_BUILD_TARGET: 'aarch64-apple-watchos',
      };
      write(linkedDir, '.cargo/config.toml', '[build]\nrustflags = ["-C", "link-arg=-framework", "-C", "link-arg=WatchKit"]\n');
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-watchos', platform: 'ios',
        env: { ...watchBaseEnv, EXACT_UPDATE_TRUST: 'development' },
      }), true, 'watchOS development build passes host gate without -Zbuild-std');
      assert.equal(existsSync(resolve(watchTarget, 'update-trust-gate/aarch64-apple-watchos')), false, 'watchOS gate must not build watchOS target or std');
      assert.throws(() => checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-watchos', platform: 'ios',
        env: { ...watchBaseEnv, EXACT_APPSTORE: '1' },
      }), /production embedding requires EXACT_UPDATE_RECEIPT/, 'watchOS refuses EXACT_APPSTORE=1 without receipt');
      write(linkedDir, '.cargo/config.toml', '[build]\nrustflags = ["-C", "link-arg=-framework", "-C", "link-arg=WatchKit"]\n[env]\nEXACT_UPDATE_GENESIS = "1"\n');
      assert.equal(checkUpdateTrustGate(linkedApp, {
        kind: 'apple', target: 'aarch64-apple-watchos', platform: 'ios',
        env: watchBaseEnv,
      }), true, 'watchOS honors .cargo/config.toml [env] genesis');
      assert.equal(existsSync(resolve(watchTarget, 'update-trust-gate/aarch64-apple-watchos')), false, 'watchOS gate never creates watchOS target artifacts');
      assert.equal(existsSync(resolve(watchBuildDir, 'update-trust-gate/aarch64-apple-watchos')), false, 'watchOS gate never creates watchOS build-dir artifacts');

      // 3. Direct `cargo check` and `cargo check --all-features` on a shell carrying exact-update-trust-gate
      // stay idle without EXACT_UPDATE_TRUST_GATE=1.
      const idleDir = resolve(scratch, 'idle-all-features');
      write(idleDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
      write(idleDir, 'Cargo.toml', '[workspace]\nmembers = ["shell"]\nresolver = "2"\n');
      write(idleDir, 'shell/Cargo.toml', `[package]\nname = "idle-shell"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
      write(idleDir, 'shell/build.rs', 'extern crate exact_update_trust_gate as _;\nfn main() {}\n');
      write(idleDir, 'shell/src/lib.rs', '');
      const idleEnv = {
        ...prodEnv,
        CARGO_RESOLVER_LOCKFILE_PATH: resolve(idleDir, 'Cargo.lock'),
        CARGO_TARGET_DIR: resolve(idleDir, 'target'),
        CARGO_BUILD_BUILD_DIR: resolve(idleDir, 'build'),
      };
      const idleLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: idleDir, env: idleEnv, encoding: 'utf8' });
      assert.equal(idleLock.status, 0, idleLock.stderr);
      for (const extra of [[], ['--all-features']]) {
        const direct = spawnSync('cargo', ['check', '--locked', '--offline', '-p', 'idle-shell', ...extra], { cwd: idleDir, env: idleEnv, encoding: 'utf8' });
        assert.equal(direct.status, 0, `${extra.join(' ')}: ${direct.stderr}`);
      }
    } finally { rmSync(scratch, { recursive: true, force: true }); }
  });
}, 120000);

test.skipIf(process.platform === 'win32')(
  'Linux admission keeps host crate fresh across receipt transitions, runs after app.prepare and before GPU compilation, honors [patch.crates-io], skips custom build.rs and non-Exact gate crates, and preserves offline builds', () => {
    runIsolated(async (repoRoot) => {
      const assert = await import('node:assert/strict');
      const { spawnSync } = await import('node:child_process');
      const { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } = await import('node:fs');
      const { homedir, tmpdir } = await import('node:os');
      const { resolve } = await import('node:path');
      const { copiedBuildScripts } = await import(resolve(repoRoot, 'scripts/app-shells.mjs'));
      const { bakeTarget, buildBake, checkUpdateTrustGate, patchLines, resolveApp } = await import(resolve(repoRoot, 'scripts/app.mjs'));

      const gatePath = resolve(repoRoot, 'tools/update-trust-gate');
      const jsBakePath = resolve(repoRoot, 'js/bake');
      const target = bakeTarget('linux');
      const scratch = mkdtempSync(resolve(tmpdir(), 'exact-trust-gate-linux-'));
      const prodEnv = { ...process.env, EXACT_UPDATE_TRUST: 'production', CARGO_BUILD_JOBS: '1' };
      const write = (rootDir, rel, text) => {
        const file = resolve(rootDir, rel);
        mkdirSync(resolve(file, '..'), { recursive: true });
        writeFileSync(file, text);
      };
      const stockLinuxBuild = copiedBuildScripts().linux[1];

      try {
        // 1. Host-reuse invariant: transitioning EXACT_BAKE_ANALYSIS=1 -> EXACT_UPDATE_RECEIPT=r1 ->
        // EXACT_UPDATE_RECEIPT=r2 -> EXACT_UPDATE_GENESIS=1 -> development keeps the host crate `fresh: true`
        // and never re-runs its build script or relinks its binary through buildBake.
        const reuseDir = resolve(scratch, 'host-reuse');
        const reuseCompat = { target, inputs: { platform: 'linux', app: 'com.exact.reuse', store: { L: 'A' }, keys: [] } };
        const runsFile = resolve(reuseDir, 'build-script-runs.txt');
        write(reuseDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(reuseDir, 'Cargo.toml', '[workspace]\nmembers = ["linux"]\nresolver = "2"\n');
        write(reuseDir, 'linux/Cargo.toml', `[package]\nname = "reuse-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[[bin]]\nname = "reuse-linux"\npath = "src/main.rs"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(reuseDir, 'linux/build.rs', `extern crate exact_update_trust_gate as _;\nfn main() {
      println!("cargo::rerun-if-changed=build.rs");
      println!("cargo::rerun-if-env-changed=EXACT_BAKED");
      assert!(std::env::var_os("EXACT_UPDATE_TRUST_GATE").is_none(), "host build must leave EXACT_UPDATE_TRUST_GATE unset");
      let runs = std::path::Path::new(${JSON.stringify(runsFile)});
      let n: u32 = std::fs::read_to_string(runs).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
      std::fs::write(runs, (n + 1).to_string()).unwrap();
      let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
      std::fs::write(out.join("compat.json"), r#"${JSON.stringify(reuseCompat)}"#).unwrap();
      std::fs::write(out.join("artifacts.json"), r#"{"version":1,"artifacts":[],"sources":{}}"#).unwrap();
      std::fs::write(out.join("app.plan"), b"fixture").unwrap();
    }\n`);
        write(reuseDir, 'linux/src/main.rs', 'fn main() {}\n');
        write(reuseDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.reuse', name: 'Reuse' }, deploy: { store: { linux: 'A' } } }));
        const reuseTarget = resolve(reuseDir, 'target');
        const reuseBuildDir = resolve(reuseDir, 'build');
        const reuseBaseEnv = {
          ...prodEnv,
          CARGO_RESOLVER_LOCKFILE_PATH: resolve(reuseDir, 'Cargo.lock'),
          CARGO_TARGET_DIR: reuseTarget,
          CARGO_BUILD_BUILD_DIR: reuseBuildDir,
        };
        const reuseLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: reuseDir, env: reuseBaseEnv, encoding: 'utf8' });
        assert.equal(reuseLock.status, 0, reuseLock.stderr);
        const reuseApp = {
          dir: reuseDir, workspace: reuseDir, target: reuseTarget, generated: true,
          id: 'com.exact.reuse', name: 'reuse', hasGpu: false,
          manifest: { app: { id: 'com.exact.reuse', name: 'Reuse' }, deploy: { store: { linux: 'A' } } },
          crate: kind => `reuse-${kind}`,
        };

        // Pass 1: EXACT_BAKE_ANALYSIS=1 builds host once; gate uses isolated update-trust-gate subdir.
        buildBake(reuseApp, 'linux', target, { profile: 'dev', output: resolve(reuseDir, 'bakes'), analysis: true, env: reuseBaseEnv });
        assert.equal(readFileSync(runsFile, 'utf8').trim(), '1');
        const hostBin = resolve(reuseTarget, target, 'debug', 'reuse-linux');
        const firstMtime = statSync(hostBin).mtimeMs;
        assert.equal(existsSync(resolve(reuseTarget, 'update-trust-gate')), true);
        assert.equal(existsSync(resolve(reuseBuildDir, 'update-trust-gate')), true);

        // Passes 2-5: receipt r1 -> receipt r2 -> genesis -> development never re-run host build.rs or relink host.
        const receipt1 = resolve(reuseDir, 'receipt-1.json'), receipt2 = resolve(reuseDir, 'receipt-2.json');
        writeFileSync(receipt1, '{}\n');
        writeFileSync(receipt2, '{}\n');
        for (const [label, extra] of [
          ['receipt-r1', { EXACT_UPDATE_RECEIPT: receipt1 }],
          ['receipt-r2', { EXACT_UPDATE_RECEIPT: receipt2 }],
          ['genesis', { EXACT_UPDATE_GENESIS: '1' }],
          ['development', { EXACT_UPDATE_TRUST: 'development' }],
        ]) {
          buildBake(reuseApp, 'linux', target, { profile: 'dev', output: resolve(reuseDir, 'bakes'), env: { ...reuseBaseEnv, ...extra } });
          assert.equal(readFileSync(runsFile, 'utf8').trim(), '1', `${label}: host build.rs must stay cached`);
          assert.equal(statSync(hostBin).mtimeMs, firstMtime, `${label}: host binary must not relink`);
        }

        // Missing receipt and empty EXACT_UPDATE_RECEIPT="" (alone or with genesis) refuse early without touching the host binary.
        for (const [label, extra] of [
          ['missing', {}],
          ['empty-receipt', { EXACT_UPDATE_RECEIPT: '' }],
          ['empty-receipt-with-genesis', { EXACT_UPDATE_RECEIPT: '', EXACT_UPDATE_GENESIS: '1' }],
        ]) {
          assert.throws(() => buildBake(reuseApp, 'linux', target, {
            profile: 'dev', output: resolve(reuseDir, 'bakes'), env: { ...reuseBaseEnv, ...extra },
          }), /exact-update-trust-gate|check .* failed/, label);
          assert.equal(readFileSync(runsFile, 'utf8').trim(), '1', label);
        }

        // Confirm Cargo's JSON compiler-artifact reports fresh: true directly across checkUpdateTrustGate + host build
        // transitions: EXACT_BAKE_ANALYSIS=1 -> EXACT_UPDATE_RECEIPT=r1 -> EXACT_UPDATE_RECEIPT=r2 -> EXACT_UPDATE_GENESIS=1.
        const jsonTarget = resolve(reuseDir, 'json-target');
        const jsonBuildDir = resolve(reuseDir, 'json-build');
        const jsonBaseEnv = {
          ...prodEnv,
          CARGO_RESOLVER_LOCKFILE_PATH: resolve(reuseDir, 'Cargo.lock'),
          CARGO_TARGET_DIR: jsonTarget,
          CARGO_BUILD_BUILD_DIR: jsonBuildDir,
        };
        for (const [label, extra, expectFresh] of [
          ['analysis', { EXACT_BAKE_ANALYSIS: '1' }, false],
          ['receipt-r1', { EXACT_UPDATE_RECEIPT: receipt1 }, true],
          ['receipt-r2', { EXACT_UPDATE_RECEIPT: receipt2 }, true],
          ['genesis', { EXACT_UPDATE_GENESIS: '1' }, true],
        ]) {
          const stepEnv = { ...jsonBaseEnv, ...extra };
          assert.equal(checkUpdateTrustGate(reuseApp, { kind: 'linux', target, profile: 'dev', env: stepEnv }), true);
          const step = spawnSync('cargo', [
            'build', '--locked', '--offline', '-p', 'reuse-linux', '--target', target, '--bin', 'reuse-linux', '--message-format=json',
          ], { cwd: reuseDir, env: stepEnv, encoding: 'utf8' });
          assert.equal(step.status, 0, `${label}: ${step.stderr}`);
          const artifacts = step.stdout.split('\n').filter(l => l.startsWith('{')).map(JSON.parse).filter(m => m.reason === 'compiler-artifact');
          assert.equal(artifacts.find(m => m.target.name === 'reuse-linux')?.fresh, expectFresh, `${label}: host crate fresh`);
          assert.equal(artifacts.find(m => m.target.name === 'exact_update_trust_gate')?.fresh, expectFresh, `${label}: gate crate fresh`);
        }

        // 2. Input-producing preparation (`app.prepare`) runs before admission, while GPU payload compilation
        // (both app-owned `gpu/` crates and package GPU modules like `@exact/shader`) runs only after admission.
        const gpuDir = resolve(scratch, 'gpu-prepare-order');
        const compat = store => ({ target, inputs: { platform: 'linux', app: 'com.exact.gpuprep', store: { L: store }, keys: [] } });
        const hostRunsFile = resolve(gpuDir, 'host-build-runs.txt');
        const gpuRunsFile = resolve(gpuDir, 'gpu-build-runs.txt');
        write(gpuDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(gpuDir, '.cargo/config.toml', '');
        write(gpuDir, 'Cargo.toml', '[workspace]\nmembers = ["gpu", "linux"]\nresolver = "2"\n');
        write(gpuDir, 'gpu/Cargo.toml', '[package]\nname = "gpuprep-gpu"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[lib]\nname = "gpuprep_gpu"\ncrate-type = ["cdylib"]\n');
        write(gpuDir, 'gpu/build.rs', `fn main() {
      let runs = std::path::Path::new(${JSON.stringify(gpuRunsFile)});
      let n: u32 = std::fs::read_to_string(runs).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
      std::fs::write(runs, (n + 1).to_string()).unwrap();
    }\n`);
        write(gpuDir, 'gpu/src/lib.rs', '#[no_mangle]\npub extern "C" fn fixture() -> u32 { 1 }\n');
        write(gpuDir, 'linux/Cargo.toml', `[package]\nname = "gpuprep-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[[bin]]\nname = "gpuprep-linux"\npath = "src/main.rs"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(gpuDir, 'linux/build.rs', `extern crate exact_update_trust_gate as _;\nfn main() {
      println!("cargo::rerun-if-changed=../app.json");
      let runs = std::path::Path::new(${JSON.stringify(hostRunsFile)});
      let n: u32 = std::fs::read_to_string(runs).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
      std::fs::write(runs, (n + 1).to_string()).unwrap();
      let manifest = std::fs::read_to_string("../app.json").unwrap();
      let store = if manifest.contains("\\"linux\\":\\"0\\"") { "0" } else { "A" };
      if store == "A" {
        assert_eq!(std::env::var("EXACT_UPDATE_GENESIS").as_deref(), Ok("1"), "host bake must see prepared genesis");
      }
      let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
      let compat = if store == "0" { r#"${JSON.stringify(compat('0'))}"# } else { r#"${JSON.stringify(compat('A'))}"# };
      std::fs::write(out.join("compat.json"), compat).unwrap();
      std::fs::write(out.join("artifacts.json"), r#"{"version":1,"artifacts":[],"sources":{}}"#).unwrap();
      std::fs::write(out.join("app.plan"), b"fixture").unwrap();
    }\n`);
        write(gpuDir, 'linux/src/main.rs', 'fn main() {}\n');
        write(gpuDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.gpuprep', name: 'GPU Prep' }, deploy: { store: { linux: 'A' } } }));
        const gpuEnv = { ...prodEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(gpuDir, 'Cargo.lock') };
        const gpuLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: gpuDir, env: gpuEnv, encoding: 'utf8' });
        assert.equal(gpuLock.status, 0, gpuLock.stderr);
        const gpuApp = (capturedStore, { writeGenesis, writeStore }) => ({
          dir: gpuDir, workspace: gpuDir, target: resolve(gpuDir, 'target'), generated: true,
          id: 'com.exact.gpuprep', name: 'gpuprep', hasGpu: true,
          manifest: { app: { id: 'com.exact.gpuprep', name: 'GPU Prep' }, deploy: { store: { linux: capturedStore } } },
          crate: kind => `gpuprep-${kind}`,
          prepare() {
            write(gpuDir, '.cargo/config.toml', writeGenesis ? '[env]\nEXACT_UPDATE_GENESIS = "1"\n' : '');
            if (writeStore) {
              write(gpuDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.gpuprep', name: 'GPU Prep' }, deploy: { store: { linux: writeStore } } }) + '\n');
            }
          },
        });

        // Refusing on missing receipt happens BEFORE app-owned `gpu/` compiles.
        assert.throws(() => buildBake(gpuApp('A', { writeGenesis: false, writeStore: 'A' }), 'linux', target, {
          profile: 'dev', output: resolve(gpuDir, 'bakes'), env: gpuEnv,
        }), /exact-update-trust-gate|production embedding requires EXACT_UPDATE_RECEIPT/);
        assert.equal(existsSync(gpuRunsFile), false, 'app-owned gpu/ crate must not compile before admission');
        assert.equal(existsSync(hostRunsFile), false, 'host crate must not compile before admission');

        // When app.prepare supplies genesis via .cargo/config.toml, admission sees it and the build succeeds.
        const gpuReceipt = buildBake(gpuApp('A', { writeGenesis: true, writeStore: 'A' }), 'linux', target, {
          profile: 'dev', output: resolve(gpuDir, 'bakes'), env: gpuEnv,
        });
        assert.equal(gpuReceipt.compat.inputs.app, 'com.exact.gpuprep');
        assert.equal(readFileSync(gpuRunsFile, 'utf8').trim(), '1');

        // Captured app.manifest has store "A", but app.prepare changes app.json to store "0":
        // admission reads the post-prepare manifest and allows the updater-free host without a receipt.
        const downgraded = buildBake(gpuApp('A', { writeGenesis: false, writeStore: '0' }), 'linux', target, {
          profile: 'dev', output: resolve(gpuDir, 'bakes'), env: gpuEnv,
        });
        assert.equal(downgraded.compat.inputs.store.L, '0');
        const runsBeforeUpgrade = readFileSync(hostRunsFile, 'utf8').trim();
        const gpuRunsBeforeUpgrade = readFileSync(gpuRunsFile, 'utf8').trim();

        // Symmetric case: captured app.manifest has store "0", app.prepare changes app.json to store "A":
        // admission reads the post-prepare manifest and refuses before GPU or host compilation.
        assert.throws(() => buildBake(gpuApp('0', { writeGenesis: false, writeStore: 'A' }), 'linux', target, {
          profile: 'dev', output: resolve(gpuDir, 'bakes'), env: gpuEnv,
        }), /exact-update-trust-gate|production embedding requires EXACT_UPDATE_RECEIPT/);
        assert.equal(readFileSync(gpuRunsFile, 'utf8').trim(), gpuRunsBeforeUpgrade);
        assert.equal(readFileSync(hostRunsFile, 'utf8').trim(), runsBeforeUpgrade);

        // App-owned `gpu/` crate plus a package GPU module (`@exact/shader`): NEITHER compiles before admission.
        const comboDir = resolve(scratch, 'gpu-plus-pkg-gpu');
        const comboGpuRan = resolve(comboDir, 'gpu-ran.txt');
        write(comboDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(comboDir, '.cargo/config.toml', '');
        write(comboDir, 'Cargo.toml', '[workspace]\nmembers = ["gpu", "linux"]\nresolver = "2"\n');
        write(comboDir, 'gpu/Cargo.toml', '[package]\nname = "combo-gpu"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[lib]\nname = "combo_gpu"\ncrate-type = ["cdylib"]\n');
        write(comboDir, 'gpu/build.rs', `fn main() { std::fs::write(${JSON.stringify(comboGpuRan)}, "1").unwrap(); }\n`);
        write(comboDir, 'gpu/src/lib.rs', '#[no_mangle]\npub extern "C" fn fixture() -> u32 { 1 }\n');
        write(comboDir, 'linux/Cargo.toml', `[package]\nname = "combo-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[[bin]]\nname = "combo-linux"\npath = "src/main.rs"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(comboDir, 'linux/build.rs', stockLinuxBuild);
        write(comboDir, 'linux/src/main.rs', 'fn main() {}\n');
        write(comboDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.combo', name: 'Combo' }, deploy: { store: { linux: 'A' } } }));
        write(comboDir, 'package.json', JSON.stringify({ name: 'combo', dependencies: { '@exact/shader': `file:${resolve(repoRoot, 'packages/shader')}` } }, null, 2) + '\n');
        mkdirSync(resolve(comboDir, 'node_modules/@exact'), { recursive: true });
        symlinkSync(resolve(repoRoot, 'packages/shader'), resolve(comboDir, 'node_modules/@exact/shader'), 'dir');
        const comboLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: comboDir, env: prodEnv, encoding: 'utf8' });
        assert.equal(comboLock.status, 0, comboLock.stderr);
        const { packageGpuManifest } = await import(resolve(repoRoot, 'scripts/app-shells.mjs'));
        const comboApp = {
          dir: comboDir, workspace: comboDir, target: resolve(comboDir, 'target'), generated: true,
          id: 'com.exact.combo', name: 'combo', hasGpu: true,
          manifest: packageGpuManifest({ app: { id: 'com.exact.combo', name: 'Combo' }, deploy: { store: { linux: 'A' } } }, comboDir),
          crate: kind => `combo-${kind}`,
        };
        assert.throws(() => buildBake(comboApp, 'linux', target, {
          profile: 'dev', output: resolve(comboDir, 'bakes'), env: prodEnv,
        }), /exact-update-trust-gate|production embedding requires EXACT_UPDATE_RECEIPT/);
        assert.equal(existsSync(comboGpuRan), false, 'app-owned gpu/ crate must not compile before admission');
        assert.equal(existsSync(resolve(comboDir, 'target', target, 'debug/libcombo_gpu_exact_shader.so')), false, 'package GPU module must not compile before admission');

        // 3. Caltrain (in-repo) and external authored shell with resolver.lockfile-path:
        // refuses at "A", passes with genesis, skips at "0", and passes `cargo check --all-features` at "0".
        const caltrain = resolveApp('caltrain');
        const caltrainProdEnv = {
          ...prodEnv,
          CARGO_RESOLVER_LOCKFILE_PATH: resolve(repoRoot, 'Cargo.lock'),
          CARGO_TARGET_DIR: resolve(scratch, 'caltrain-target'),
          CARGO_BUILD_BUILD_DIR: resolve(scratch, 'caltrain-build'),
        };
        assert.throws(() => checkUpdateTrustGate(caltrain, { kind: 'linux', profile: 'host-dev', env: caltrainProdEnv }));
        assert.equal(checkUpdateTrustGate(caltrain, { kind: 'linux', profile: 'host-dev', env: { ...caltrainProdEnv, EXACT_UPDATE_GENESIS: '1' } }), true);

        const optDir = resolve(scratch, 'store-edit');
        write(optDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(optDir, '.cargo/config.toml', `${readFileSync(resolve(repoRoot, '.cargo/config.toml'), 'utf8').trimEnd()}\n\n[resolver]\nlockfile-path = ${JSON.stringify(resolve(optDir, 'Cargo.lock'))}\n`);
        write(optDir, 'Cargo.toml', '[workspace]\nmembers = ["linux"]\nresolver = "2"\n');
        write(optDir, 'linux/Cargo.toml', `[package]\nname = "edit-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[build-dependencies]\nexact-js-bake = { path = ${JSON.stringify(jsBakePath)} }\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(optDir, 'linux/build.rs', stockLinuxBuild);
        write(optDir, 'linux/src/main.rs', 'fn main() {}\n');
        const optApp = {
          dir: optDir, workspace: optDir, target: resolve(optDir, 'target'), id: 'com.exact.edit', name: 'edit',
          manifest: { app: { id: 'com.exact.edit', name: 'Edit' }, deploy: { store: { linux: 'A' } } },
          crate: kind => `edit-${kind}`,
        };
        const setOptStore = store => write(optDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.edit', name: 'Edit' }, deploy: { store: { linux: store } } }));
        const optEnv = { ...prodEnv, CARGO_TARGET_DIR: resolve(optDir, 'target'), CARGO_BUILD_BUILD_DIR: resolve(optDir, 'build') };
        setOptStore('A');
        assert.throws(() => checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: optEnv }));
        assert.throws(() => checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: { ...optEnv, EXACT_UPDATE_RECEIPT: '' } }));
        assert.throws(() => checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: { ...optEnv, EXACT_UPDATE_RECEIPT: '', EXACT_UPDATE_GENESIS: '1' } }));
        assert.equal(checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: { ...optEnv, EXACT_UPDATE_GENESIS: '1' } }), true);
        setOptStore('0');
        assert.equal(checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: optEnv }), false);
        // Customizing build.rs on an authored shell (e.g. supplying EXACT_UPDATE_GENESIS=1 or calling
        // build_beside) automatically defers admission to exact-bake even when exact-update-trust-gate is present.
        setOptStore('A');
        for (const [label, customScript] of [
          ['custom-genesis', 'extern crate exact_update_trust_gate as _;\nfn main() {\n    std::env::set_var("EXACT_UPDATE_GENESIS", "1");\n    exact_js_bake::build(std::path::Path::new(".."), "linux").unwrap_or_else(|error| { eprintln!("{error}"); std::process::exit(1); });\n}\n'],
          ['build-beside', 'extern crate exact_update_trust_gate as _;\nfn main() {\n    exact_js_bake::build_beside(std::path::Path::new(".."), "linux", &(), false, &[], |j, _, _| Box::new(j)).unwrap();\n}\n'],
        ]) {
          write(optDir, 'linux/build.rs', customScript);
          assert.equal(checkUpdateTrustGate(optApp, { kind: 'linux', profile: 'dev', env: optEnv }), false, label);
        }
        // Drop exact-js-bake and stub build.rs so direct cargo check tests --all-features idleness.
        write(optDir, 'linux/Cargo.toml', `[package]\nname = "edit-linux"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[build-dependencies]\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(optDir, 'linux/build.rs', 'extern crate exact_update_trust_gate as _;\nfn main() {}\n');
        const optLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: optDir, env: optEnv, encoding: 'utf8' });
        assert.equal(optLock.status, 0, optLock.stderr);
        for (const extra of [[], ['--all-features']]) {
          const directStoreZero = spawnSync('cargo', ['check', '--locked', '--offline', '-p', 'edit-linux', ...extra], { cwd: optDir, env: optEnv, encoding: 'utf8' });
          assert.equal(directStoreZero.status, 0, `${extra.join(' ')}: ${directStoreZero.stderr}`);
        }

        // 4. [patch.crates-io] in `.cargo/config.toml` (including workspace-inherited patches),
        // workspace-inherited `baker.workspace = true`, and third-party non-Exact crates named
        // `exact-update-trust-gate` are all handled cleanly without touching Cargo.lock.
        const patchDir = resolve(scratch, 'patch-crates-io-ws');
        const fakeGateDir = resolve(scratch, 'third-party-gate');
        write(fakeGateDir, 'Cargo.toml', '[package]\nname = "exact-update-trust-gate"\nversion = "0.1.0"\nedition = "2021"\n');
        write(fakeGateDir, 'src/lib.rs', '');
        write(patchDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(patchDir, 'patched/Cargo.toml', '[package]\nname = "local-patched"\nversion.workspace = true\nedition.workspace = true\n');
        write(patchDir, 'patched/src/lib.rs', 'pub fn ok() -> bool { true }\n');
        write(patchDir, 'vendor/local-patched/Cargo.toml', '[package]\nname = "local-patched"\nversion = "0.1.0"\nedition = "2021"\n');
        write(patchDir, 'vendor/local-patched/src/lib.rs', 'pub fn ok() -> bool { false }\n');
        write(patchDir, 'vendor/local-patched/.cargo-checksum.json', '{"files":{}}\n');
        write(patchDir, '.cargo/config.toml', '[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "vendor"\n\n[patch.crates-io]\nlocal-patched = { path = "patched" }\n\n[env]\nEXACT_UPDATE_GENESIS = "1"\n');
        write(patchDir, 'Cargo.toml', `[workspace]\nmembers = ["patched", "linux", "third-party"]\nresolver = "2"\n\n[workspace.package]\nversion = "0.1.0"\nedition = "2021"\n\n[workspace.dependencies]\nbaker = { package = "exact-js-bake", path = ${JSON.stringify(jsBakePath)} }\n`);
        write(patchDir, 'linux/Cargo.toml', `[package]\nname = "patched-linux"\nversion.workspace = true\nedition.workspace = true\nbuild = "build.rs"\n[[bin]]\nname = "patched-linux"\npath = "src/main.rs"\n[dependencies]\nlocal-patched = "0.1.0"\n[build-dependencies]\nbaker.workspace = true\nexact-update-trust-gate = { path = ${JSON.stringify(gatePath)} }\n`);
        write(patchDir, 'linux/build.rs', stockLinuxBuild.replaceAll('exact_js_bake', 'baker'));
        write(patchDir, 'linux/src/main.rs', 'fn main() { assert!(local_patched::ok()); }\n');
        write(patchDir, 'third-party/Cargo.toml', `[package]\nname = "third-party-linux"\nversion.workspace = true\nedition.workspace = true\nbuild = "build.rs"\n[[bin]]\nname = "third-party-linux"\npath = "src/main.rs"\n[build-dependencies]\nbaker.workspace = true\nexact-update-trust-gate = { path = ${JSON.stringify(fakeGateDir)} }\n`);
        write(patchDir, 'third-party/build.rs', stockLinuxBuild.replaceAll('exact_js_bake', 'baker'));
        write(patchDir, 'third-party/src/main.rs', 'fn main() {}\n');
        write(patchDir, 'app.json', JSON.stringify({ app: { id: 'com.exact.patched', name: 'Patched' }, deploy: { store: { linux: 'A' } } }));
        const patchEnv = { ...prodEnv, CARGO_TARGET_DIR: resolve(patchDir, 'target'), CARGO_BUILD_BUILD_DIR: resolve(patchDir, 'build') };
        const patchApp = { dir: patchDir, workspace: patchDir, target: resolve(patchDir, 'target'), id: 'com.exact.patched', name: 'patched', manifest: { deploy: { store: { linux: 'A' } } }, crate: () => 'patched-linux' };
        const fakeGateApp = { ...patchApp, crate: () => 'third-party-linux' };
        // Non-Exact exact-update-trust-gate path is ignored.
        assert.equal(checkUpdateTrustGate(fakeGateApp, { kind: 'linux', target, env: patchEnv }), false);
        // Valid [patch.crates-io] + workspace-inherited baker + .cargo/config.toml [env] genesis passes.
        assert.equal(checkUpdateTrustGate(patchApp, { kind: 'linux', target, env: patchEnv }), true);
        // Removing [env] genesis while keeping [patch.crates-io] refuses with missing receipt.
        write(patchDir, '.cargo/config.toml', '[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "vendor"\n\n[patch.crates-io]\nlocal-patched = { path = "patched" }\n');
        assert.throws(() => checkUpdateTrustGate(patchApp, { kind: 'linux', target, env: patchEnv }), /production embedding requires EXACT_UPDATE_RECEIPT/);

        // 5. Non-GPU dev Linux build offline succeeds even when an unrelated workspace member has an uncached dependency.
        const offDir = resolve(scratch, 'offline-member');
        const oldTime = new Date('2020-01-01T00:00:00Z');
        write(offDir, 'rust-toolchain.toml', readFileSync(resolve(repoRoot, 'rust-toolchain.toml')));
        write(offDir, 'Cargo.toml', `[workspace]\nmembers = ["linux", "other"]\nresolver = "2"\n\n[patch.crates-io]\n${patchLines(offDir).join('\n')}\n`);
        write(offDir, 'app.json', JSON.stringify({ name: 'Offline', short_name: 'Offline', id: 'com.exact.offline', start_url: '/', display: 'standalone', app: { id: 'com.exact.offline', name: 'Offline' }, host: { linux: {} }, deploy: { store: { linux: 'A' } } }));
        write(offDir, 'app.contract', 'component App\n  view\n    text "hi"\n');
        write(offDir, 'linux/Cargo.toml', '[package]\nname = "offline-linux"\nversion = "0.1.0"\nedition = "2021"\n[[bin]]\nname = "offline-linux"\npath = "src/main.rs"\n');
        write(offDir, 'linux/src/main.rs', 'fn main() {}\n');
        write(offDir, 'other/Cargo.toml', '[package]\nname = "other-member"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\ncfg-if = "1.0.4"\n');
        write(offDir, 'other/src/lib.rs', '');
        const offLockEnv = { ...prodEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(offDir, 'Cargo.lock') };
        const offLock = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: offDir, env: offLockEnv, encoding: 'utf8' });
        assert.equal(offLock.status, 0, offLock.stderr);
        mkdirSync(resolve(offDir, '.exact'), { recursive: true });
        mkdirSync(resolve(offDir, 'target'), { recursive: true });
        for (const rel of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'app.json', 'linux/Cargo.toml', 'other/Cargo.toml']) {
          utimesSync(resolve(offDir, rel), oldTime, oldTime);
        }
        const remembered = spawnSync(process.execPath, ['-e', `import { resolveApp, linuxBuild } from './scripts/app.mjs'; linuxBuild(resolveApp('offline'));`], {
          cwd: repoRoot, env: { ...process.env, EXACT_APP_DIR: offDir, CARGO_RESOLVER_LOCKFILE_PATH: resolve(offDir, 'Cargo.lock') }, encoding: 'utf8',
        });
        assert.equal(remembered.status, 0, remembered.stderr);
        assert.equal(existsSync(resolve(offDir, '.exact/cargo-check.json')), true);
        const realCargoHome = process.env.CARGO_HOME ?? resolve(homedir(), '.cargo');
        const indexDir = resolve(realCargoHome, 'registry/index');
        assert.equal(existsSync(indexDir), true);
        const emptyCargoHome = resolve(scratch, 'empty-cargo-home');
        mkdirSync(resolve(emptyCargoHome, 'registry'), { recursive: true });
        symlinkSync(realpathSync(indexDir), resolve(emptyCargoHome, 'registry/index'), 'junction');
        const offlineEnv = {
          ...process.env,
          CARGO_HOME: emptyCargoHome, CARGO_NET_OFFLINE: 'true',
          CARGO_RESOLVER_LOCKFILE_PATH: resolve(offDir, 'Cargo.lock'),
          EXACT_APP_DIR: offDir, EXACT_UPDATE_TRUST: 'development',
        };
        const fullMeta = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], { cwd: offDir, env: offlineEnv, encoding: 'utf8' });
        assert.notEqual(fullMeta.status, 0);
        const built = spawnSync(process.execPath, [resolve(repoRoot, 'scripts/build-linux.mjs'), 'offline'], {
          cwd: repoRoot, env: offlineEnv, encoding: 'utf8', maxBuffer: 16 << 20,
        });
        assert.equal(built.status, 0, `${built.stdout}\n${built.stderr}`);
        assert.equal(existsSync(resolve(offDir, 'target/host-dev/offline-linux')), true);
      } finally { rmSync(scratch, { recursive: true, force: true }); }
    });
  }, 120000);

test.skipIf(!hasAndroidTrustGateEnv)(
  'production Android and Linux builds fail in exact-update-trust-gate before compiling GPU or engine crates, honor store-0, commented build.rs, build = false, custom build.rs, and generated rust.data + store A, and isolate gate build dirs', () => {
    runIsolated(async (repoRoot) => {
      const assert = await import('node:assert/strict');
      const { spawnSync } = await import('node:child_process');
      const { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } = await import('node:fs');
      const { tmpdir } = await import('node:os');
      const { resolve } = await import('node:path');
      const { createApp } = await import(resolve(repoRoot, 'game/new.mjs'));
      const { ANDROID_TARGET, androidToolchainEnv } = await import(resolve(repoRoot, 'scripts/android-abi.mjs'));
      const { ensureShells } = await import(resolve(repoRoot, 'scripts/app-shells.mjs'));
      const { checkUpdateTrustGate, resolveApp } = await import(resolve(repoRoot, 'scripts/app.mjs'));

      const scratch = mkdtempSync(resolve(tmpdir(), 'exact-android-trust-gate-'));
      const targetDir = resolve(scratch, 'target');
      const buildDir = resolve(scratch, 'build');
      const baseEnv = {
        ...process.env,
        ...androidToolchainEnv(),
        CARGO_TARGET_DIR: targetDir, CARGO_BUILD_BUILD_DIR: buildDir, CARGO_BUILD_JOBS: '1',
        EXACT_UPDATE_TRUST: 'production',
      };

      const forbiddenEngineCrates = [
        'exact-kernel', 'exact-runner', 'taffy', 'wgpu', 'contract-lower',
        'exact-bake', 'exact-js-bake', 'exact-painted', 'hermes-lean-sys',
      ];
      const assertEarlyGateRefusal = (result, label, expected = 'production embedding requires EXACT_UPDATE_RECEIPT') => {
        assert.notEqual(result.status, 0, `${label}\n${result.stderr}`);
        assert.ok(result.stderr.includes('exact-update-trust-gate'), `${label}\n${result.stderr}`);
        assert.ok(result.stderr.includes(expected), `${label}\n${result.stderr}`);
        for (const crate of forbiddenEngineCrates) {
          assert.ok(!result.stderr.includes(`Compiling ${crate} `), `${label} must not compile ${crate}`);
          assert.ok(!result.stderr.includes(`Checking ${crate} `), `${label} must not check ${crate}`);
        }
      };
      const stripGate = text => text
        .replace(/^exact-update-trust-gate = .*\n/m, '')
        .replace(/^\[build-dependencies\.exact-update-trust-gate\]\n(?:[^\n[]+\n)*/gm, '');

      try {
        // 1. Store-"0" in-repo Android shells never depend on exact-update-trust-gate, and no in-repo
        // shell carries exact-update-trust-gate in normal runtime dependencies.
        const repoEnv = { ...baseEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(repoRoot, 'Cargo.lock') };
        for (const pkg of ['shelf-android', 'caltrain-android', 'caltrain-linux']) {
          const normalTree = spawnSync('cargo', ['tree', '--locked', '--offline', '-p', pkg, '--target', ANDROID_TARGET, '-e', 'normal'], {
            cwd: repoRoot, env: repoEnv, encoding: 'utf8', maxBuffer: 16 << 20,
          });
          assert.equal(normalTree.status, 0, `${pkg}: ${normalTree.stderr}`);
          assert.ok(!normalTree.stdout.includes('exact-update-trust-gate '), `${pkg} normal deps`);
          if (pkg !== 'caltrain-linux') {
            const fullTree = spawnSync('cargo', ['tree', '--locked', '--offline', '-p', pkg, '--target', ANDROID_TARGET], {
              cwd: repoRoot, env: repoEnv, encoding: 'utf8', maxBuffer: 16 << 20,
            });
            assert.equal(fullTree.status, 0, `${pkg}: ${fullTree.stderr}`);
            assert.ok(!fullTree.stdout.includes('exact-update-trust-gate '), `${pkg} full deps`);
            assert.ok(!fullTree.stdout.includes('exact-painted-update '), pkg);
          }
        }

        // 2. Cold production Android release APK build refuses in exact-update-trust-gate with 0 engine crates
        // compiled inside the isolated update-trust-gate subdir, both when receipt is unset and when empty.
        const dir = resolve(scratch, 'store-a-demo');
        createApp(dir, { with: ['android'] });
        const manifestPath = resolve(dir, 'app.json');
        const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
        manifest.deploy = {
          ...manifest.deploy,
          store: { ...(manifest.deploy?.store ?? {}), android: 'A' },
          signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } },
          channels: { prod: 'https://updates.example' },
        };
        writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + '\n');
        const { workspace } = ensureShells(dir);
        const demoEnv = { ...baseEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(workspace, 'Cargo.lock') };
        const androidBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'store-a-demo', '--apk', '--release', '--optimize', 'speed', '--no-install'],
          { cwd: repoRoot, env: { ...demoEnv, EXACT_APP_DIR: dir }, encoding: 'utf8', maxBuffer: 32 << 20 },
        );
        assertEarlyGateRefusal(androidBuild, 'cold production Android APK release build');
        assert.equal(existsSync(resolve(buildDir, 'update-trust-gate/debug/build')), true);
        assert.equal(existsSync(resolve(buildDir, 'release/build')), false);

        for (const [label, extra] of [
          ['production Android APK release build with empty EXACT_UPDATE_RECEIPT', { EXACT_UPDATE_RECEIPT: '' }],
          ['production Android APK release build with empty EXACT_UPDATE_RECEIPT and genesis', { EXACT_UPDATE_RECEIPT: '', EXACT_UPDATE_GENESIS: '1' }],
        ]) {
          const emptyReceiptBuild = spawnSync(
            process.execPath,
            [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'store-a-demo', '--apk', '--release', '--optimize', 'speed', '--no-install'],
            { cwd: repoRoot, env: { ...demoEnv, EXACT_APP_DIR: dir, ...extra }, encoding: 'utf8', maxBuffer: 32 << 20 },
          );
          assertEarlyGateRefusal(emptyReceiptBuild, label, 'EXACT_UPDATE_RECEIPT is empty');
          assert.equal(existsSync(resolve(buildDir, 'release/build')), false);
        }

        // 3. Cold production Android --headless build refuses in exact-update-trust-gate before any engine crate.
        const headlessBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'store-a-demo', '--headless'],
          { cwd: repoRoot, env: { ...demoEnv, EXACT_APP_DIR: dir, CARGO_TARGET_DIR: resolve(scratch, 'headless-target'), CARGO_BUILD_BUILD_DIR: resolve(scratch, 'headless-build') }, encoding: 'utf8', maxBuffer: 32 << 20 },
        );
        assertEarlyGateRefusal(headlessBuild, 'cold production Android --headless build');

        // 4. Cold production non-GPU Linux build (`build-linux.mjs`) refuses in exact-update-trust-gate before any engine crate.
        const linuxManifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
        linuxManifest.host = { ...(linuxManifest.host ?? {}), linux: {} };
        linuxManifest.deploy.store.linux = 'A';
        writeFileSync(manifestPath, JSON.stringify(linuxManifest, null, 2) + '\n');
        ensureShells(dir);
        const linuxBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/build-linux.mjs'), 'store-a-demo'],
          { cwd: repoRoot, env: { ...demoEnv, EXACT_APP_DIR: dir, CARGO_TARGET_DIR: resolve(scratch, 'linux-target'), CARGO_BUILD_BUILD_DIR: resolve(scratch, 'linux-build') }, encoding: 'utf8', maxBuffer: 32 << 20 },
        );
        assertEarlyGateRefusal(linuxBuild, 'cold production Linux build');

        // 5. Supplying EXACT_UPDATE_GENESIS=1 or EXACT_BAKE_ANALYSIS=1 passes the gate immediately.
        const app = resolveApp(dir, { useOutput: false });
        for (const extra of [{ EXACT_UPDATE_GENESIS: '1' }, { EXACT_BAKE_ANALYSIS: '1' }]) {
          assert.doesNotThrow(() => checkUpdateTrustGate(app, {
            kind: 'android', target: ANDROID_TARGET, profile: 'release', env: { ...demoEnv, ...extra },
          }));
        }

        // 6. Authored shell lifecycle: store "A" -> "0", `exact update` at "0" -> restore "A", `build = true`,
        // commented `build.rs`, custom `build.rs` setting EXACT_UPDATE_GENESIS=1, `build = false`, `autobuild = false`.
        const copied = resolve(scratch, 'copied-authored');
        createApp(copied, { with: ['android'] });
        const copiedManifestPath = resolve(copied, 'app.json');
        const copiedManifest = JSON.parse(readFileSync(copiedManifestPath, 'utf8'));
        copiedManifest.deploy = {
          ...copiedManifest.deploy, store: { ...(copiedManifest.deploy?.store ?? {}), android: 'A' },
          signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } }, channels: { prod: 'https://updates.example' },
        };
        writeFileSync(copiedManifestPath, JSON.stringify(copiedManifest, null, 2) + '\n');
        const copiedShells = ensureShells(copied);
        for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...copiedShells.crates]) {
          cpSync(resolve(copiedShells.workspace, entry), resolve(copied, entry), { recursive: true });
        }
        rmSync(copiedShells.workspace, { recursive: true, force: true });
        const copiedEnv = { ...baseEnv, CARGO_RESOLVER_LOCKFILE_PATH: resolve(copied, 'Cargo.lock') };

        // Store "A" -> "0": gate skips early admission, and updating a stripped pre-gate shell at store "0"
        // still installs [build-dependencies] exact-update-trust-gate so restoring "A" enforces early admission.
        const copiedStoreZero = { ...copiedManifest, deploy: { ...copiedManifest.deploy, store: { ...copiedManifest.deploy.store, android: '0' } } };
        writeFileSync(copiedManifestPath, JSON.stringify(copiedStoreZero, null, 2) + '\n');
        assert.equal(checkUpdateTrustGate(resolveApp(copied, { useOutput: false }), { kind: 'android', target: ANDROID_TARGET, profile: 'release', env: copiedEnv }), false);

        // Simulate pre-gate authored shell with `[package] build = true` while store.android is "0".
        const copiedAndroidToml = resolve(copied, 'android/Cargo.toml');
        writeFileSync(copiedAndroidToml, stripGate(readFileSync(copiedAndroidToml, 'utf8')).replace(/^build = "build\.rs"\n/m, 'build = true\n'));
        createApp(copied, { update: true });
        assert.ok(Bun.TOML.parse(readFileSync(copiedAndroidToml, 'utf8'))['build-dependencies']?.['exact-update-trust-gate']);
        const relockCopied = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], {
          cwd: copied, env: copiedEnv, encoding: 'utf8', maxBuffer: 16 << 20,
        });
        assert.equal(relockCopied.status, 0, relockCopied.stderr);
        assert.equal(checkUpdateTrustGate(resolveApp(copied, { useOutput: false }), { kind: 'android', target: ANDROID_TARGET, profile: 'release', env: copiedEnv }), false);

        // Restoring store "A" without re-running `exact update` enforces early admission (including with `build = true`).
        writeFileSync(copiedManifestPath, JSON.stringify(copiedManifest, null, 2) + '\n');
        const upgradedBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'copied-authored', '--apk', '--release', '--optimize', 'speed', '--no-install'],
          {
            cwd: repoRoot,
            env: {
              ...copiedEnv, EXACT_APP_DIR: copied,
              CARGO_TARGET_DIR: resolve(scratch, 'upgraded-target'), CARGO_BUILD_BUILD_DIR: resolve(scratch, 'upgraded-build'),
            },
            encoding: 'utf8', maxBuffer: 32 << 20,
          },
        );
        assertEarlyGateRefusal(upgradedBuild, 'upgraded stock authored Android APK release build (0 -> A with build = true)');

        // Adding a comment (`// App shell`) to an authored stock `android/build.rs` keeps early admission active.
        const stockBuildRs = readFileSync(resolve(copied, 'android/build.rs'), 'utf8');
        writeFileSync(resolve(copied, 'android/build.rs'), `// App shell\n${stockBuildRs}`);
        const commentedBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'copied-authored', '--apk', '--release', '--optimize', 'speed', '--no-install'],
          {
            cwd: repoRoot,
            env: {
              ...copiedEnv, EXACT_APP_DIR: copied,
              CARGO_TARGET_DIR: resolve(scratch, 'commented-target'), CARGO_BUILD_BUILD_DIR: resolve(scratch, 'commented-build'),
            },
            encoding: 'utf8', maxBuffer: 32 << 20,
          },
        );
        assertEarlyGateRefusal(commentedBuild, 'authored Android APK release build with commented build.rs');

        // Customizing an authored `android/build.rs` to supply EXACT_UPDATE_GENESIS=1 defers admission
        // to exact-bake even when exact-update-trust-gate is still in [build-dependencies].
        writeFileSync(
          resolve(copied, 'android/build.rs'),
          stockBuildRs.replace('fn main() {', 'fn main() {\n    std::env::set_var("EXACT_UPDATE_GENESIS", "1");'),
        );
        assert.equal(checkUpdateTrustGate(resolveApp(copied, { useOutput: false }), {
          kind: 'android', target: ANDROID_TARGET, profile: 'release', env: copiedEnv,
        }), false, 'custom authored android/build.rs setting EXACT_UPDATE_GENESIS=1 must defer to bake');
        writeFileSync(resolve(copied, 'android/build.rs'), stockBuildRs);

        // Disabling the build script (`build = false`) skips early admission; unknown `autobuild = false`
        // still selects `build.rs` in Cargo, so early admission still runs.
        const baseToml = readFileSync(copiedAndroidToml, 'utf8');
        writeFileSync(copiedAndroidToml, baseToml.replace(/^build = true\n/m, 'build = false\n'));
        assert.equal(checkUpdateTrustGate(resolveApp(copied, { useOutput: false }), { kind: 'android', target: ANDROID_TARGET, profile: 'release', env: copiedEnv }), false, 'build = false');
        writeFileSync(copiedAndroidToml, baseToml.replace(/^build = true\n/m, 'autobuild = false\n'));
        assert.throws(
          () => checkUpdateTrustGate(resolveApp(copied, { useOutput: false }), { kind: 'android', target: ANDROID_TARGET, profile: 'release', env: copiedEnv }),
          /exact-update-trust-gate|production embedding requires EXACT_UPDATE_RECEIPT/,
          'autobuild = false still selects build.rs in Cargo',
        );

        // 7. A shell without exact-update-trust-gate defers to bake.
        const androidToml = resolve(workspace, 'android/Cargo.toml');
        writeFileSync(androidToml, stripGate(readFileSync(androidToml, 'utf8')));
        assert.equal(checkUpdateTrustGate(app, { kind: 'android', target: ANDROID_TARGET, profile: 'release', env: demoEnv }), false);

        // 8. Cold production Android APK release build with BOTH an app-owned `gpu/` surface crate (depending on
        // `exact-gpu` and `exact-gpu-reflect`) AND `@exact/shader` refuses in exact-update-trust-gate before
        // compiling `wgpu`, `exact-plan`, `exact-gpu`, `exact-gpu-reflect`, `exact-shader`, or `naga`.
        const shaderDir = resolve(scratch, 'shader-store-a');
        createApp(shaderDir, { with: ['android'] });
        const shaderManifestPath = resolve(shaderDir, 'app.json');
        const shaderManifest = JSON.parse(readFileSync(shaderManifestPath, 'utf8'));
        shaderManifest.deploy = {
          ...shaderManifest.deploy,
          store: { ...(shaderManifest.deploy?.store ?? {}), android: 'A' },
          signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } },
          channels: { prod: 'https://updates.example' },
        };
        writeFileSync(shaderManifestPath, JSON.stringify(shaderManifest, null, 2) + '\n');
        mkdirSync(resolve(shaderDir, 'gpu/src'), { recursive: true });
        writeFileSync(resolve(shaderDir, 'gpu/Cargo.toml'), '[package]\nname = "shader-store-a-gpu"\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\npublish = false\nworkspace = "../.exact/gpu"\nbuild = "build.rs"\n\n[lib]\ncrate-type = ["cdylib", "rlib"]\n\n[dependencies]\nexact-gpu.workspace = true\n\n[build-dependencies]\nexact-gpu-reflect.workspace = true\n');
        writeFileSync(resolve(shaderDir, 'gpu/build.rs'), 'fn main() {}\n');
        writeFileSync(resolve(shaderDir, 'gpu/src/lib.rs'), 'use exact_gpu::Registry;\npub static REGISTRY: Registry = Registry { surfaces: &[], shaders: &[] };\nexact_gpu::module!(REGISTRY);\n');
        const shaderPkgPath = resolve(shaderDir, 'package.json');
        const shaderPkg = JSON.parse(readFileSync(shaderPkgPath, 'utf8'));
        shaderPkg.dependencies = { ...(shaderPkg.dependencies ?? {}), '@exact/shader': `file:${resolve(repoRoot, 'packages/shader')}` };
        writeFileSync(shaderPkgPath, JSON.stringify(shaderPkg, null, 2) + '\n');
        mkdirSync(resolve(shaderDir, 'node_modules/@exact'), { recursive: true });
        symlinkSync(resolve(repoRoot, 'packages/shader'), resolve(shaderDir, 'node_modules/@exact/shader'), 'dir');
        const shaderBuild = spawnSync(
          process.execPath,
          [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'shader-store-a', '--apk', '--release', '--optimize', 'speed', '--no-install'],
          {
            cwd: repoRoot,
            env: {
              ...baseEnv,
              EXACT_APP_DIR: shaderDir,
              CARGO_TARGET_DIR: resolve(scratch, 'shader-target'),
              CARGO_BUILD_BUILD_DIR: resolve(scratch, 'shader-build'),
            },
            encoding: 'utf8',
            maxBuffer: 32 << 20,
          },
        );
        assertEarlyGateRefusal(shaderBuild, 'cold production Android APK release build with app gpu/ and @exact/shader');
        for (const gpuCrate of ['wgpu', 'exact-plan', 'exact-gpu', 'exact-gpu-reflect', 'exact-shader', 'shader-store-a-gpu', 'naga']) {
          assert.ok(!shaderBuild.stderr.includes(`Compiling ${gpuCrate} `), `GPU build must not compile ${gpuCrate}`);
        }

        // 9. Generated Android app with `rust.data` + store `"A"` fails early in exact-update-trust-gate
        // before compiling engine or data crates (and without scanning unreadable `data/src/` subdirs),
        // while passing immediately with EXACT_UPDATE_GENESIS=1 or development trust.
        const { chmodSync } = await import('node:fs');
        const rustAppDir = resolve(scratch, 'rust-store-a');
        createApp(rustAppDir, { with: ['android'] });
        rmSync(resolve(rustAppDir, 'app.ts'));
        mkdirSync(resolve(rustAppDir, 'data/src/unreadable'), { recursive: true });
        writeFileSync(resolve(rustAppDir, 'data/Cargo.toml'), '[package]\nname = "rust-store-a-data"\nversion = "0.1.0"\nedition = "2021"\nworkspace = "../.exact/shells"\n');
        writeFileSync(resolve(rustAppDir, 'data/src/lib.rs'), '#[derive(Default)]\npub struct Data;\n');
        const rustManifestPath = resolve(rustAppDir, 'app.json');
        const rustManifest = JSON.parse(readFileSync(rustManifestPath, 'utf8'));
        rustManifest.rust = { data: { crate: 'rust-store-a-data', type: 'rust_store_a_data::Data' } };
        rustManifest.deploy = {
          ...rustManifest.deploy, store: { ...(rustManifest.deploy?.store ?? {}), android: 'A' },
          signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } }, channels: { prod: 'https://updates.example' },
        };
        writeFileSync(rustManifestPath, JSON.stringify(rustManifest, null, 2) + '\n');
        const rustShells = ensureShells(rustAppDir);
        const rustEnv = {
          ...baseEnv,
          EXACT_APP_DIR: rustAppDir,
          CARGO_RESOLVER_LOCKFILE_PATH: resolve(rustShells.workspace, 'Cargo.lock'),
          CARGO_TARGET_DIR: resolve(scratch, 'rust-data-target'),
          CARGO_BUILD_BUILD_DIR: resolve(scratch, 'rust-data-build'),
        };
        if (process.getuid?.() !== 0) chmodSync(resolve(rustAppDir, 'data/src/unreadable'), 0o000);
        try {
          const rustApkBuild = spawnSync(
            process.execPath,
            [resolve(repoRoot, 'scripts/agent-android.mjs'), 'build', 'rust-store-a', '--apk', '--release', '--optimize', 'speed', '--no-install'],
            { cwd: repoRoot, env: rustEnv, encoding: 'utf8', maxBuffer: 32 << 20 },
          );
          assertEarlyGateRefusal(rustApkBuild, 'cold production Android APK release build with rust.data + store A');
          assert.ok(!rustApkBuild.stderr.includes('Compiling rust-store-a-data '), 'must not compile data crate before refusal');
          assert.equal(existsSync(resolve(scratch, 'rust-data-build/release/build')), false);
          assert.equal(checkUpdateTrustGate(resolveApp(rustAppDir, { useOutput: false }), {
            kind: 'android', target: ANDROID_TARGET, env: { ...rustEnv, EXACT_UPDATE_TRUST: 'development' },
          }), true, 'rust.data development build passes without scanning unreadable data/src subdir');
          assert.equal(checkUpdateTrustGate(resolveApp(rustAppDir, { useOutput: false }), {
            kind: 'android', target: ANDROID_TARGET, env: { ...rustEnv, EXACT_UPDATE_GENESIS: '1' },
          }), true, 'rust.data production build passes with EXACT_UPDATE_GENESIS=1');
        } finally {
          if (process.getuid?.() !== 0) chmodSync(resolve(rustAppDir, 'data/src/unreadable'), 0o755);
        }
      } finally { rmSync(scratch, { recursive: true, force: true }); }
    });
  }, 120000);

test('vendored Git [patch.crates-io] and un-normalized older Apple build.rs on tvOS', () => {
  runIsolated(async (repoRoot) => {
    const assert = (await import('node:assert/strict')).default;
    const { spawnSync } = await import('node:child_process');
    const { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const { resolve } = await import('node:path');
    const { createApp } = await import(resolve(repoRoot, 'game/new.mjs'));
    const { ensureShells } = await import(resolve(repoRoot, 'scripts/app-shells.mjs'));
    const { ANDROID_TARGET } = await import(resolve(repoRoot, 'scripts/android-abi.mjs'));
    const { EARLIER_APPLE_BUILD_SCRIPT } = await import(resolve(repoRoot, 'scripts/linked-plan.mjs'));
    const { checkUpdateTrustGate, patchLines, pathFrom, resolveApp } = await import(resolve(repoRoot, 'scripts/app.mjs'));

    const scratch = mkdtempSync(resolve(tmpdir(), 'exact-trust-gate-r16-'));
    try {
      // 1. Vendored Git dependency in `.cargo/config.toml` `[patch.crates-io]` (both default
      // read-only `Cargo.lock` and custom `[resolver] lockfile-path = "locks/Cargo.lock"`):
      // the locked offline app check passes, and `checkUpdateTrustGate` passes with
      // `EXACT_UPDATE_GENESIS=1` and refuses without it without modifying the app's lockfile.
      const gitUrl = 'https://example.invalid/vendored-git.git';
      const gitRev = '599b3e4dc6a9509a9674b6abd56eae7b3aa690d7';
      const gatePath = resolve(repoRoot, 'tools/update-trust-gate');
      const toolchainToml = readFileSync(resolve(repoRoot, 'rust-toolchain.toml'));
      for (const [label, customLockRel] of [['default-lock', null], ['custom-lock', 'locks/Cargo.lock']]) {
        const dir = resolve(scratch, `vendored-git-${label}`);
        createApp(dir, { with: ['android'] });
        writeFileSync(resolve(dir, 'rust-toolchain.toml'), toolchainToml);
        const manifestPath = resolve(dir, 'app.json');
        const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
        manifest.deploy = {
          ...manifest.deploy,
          store: { ...(manifest.deploy?.store ?? {}), android: 'A' },
          signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } },
          channels: { prod: 'https://updates.example' },
        };
        writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + '\n');
        for (const [sub, ret] of [['vendor-git/vendored-git', 'true'], ['vendor-crates/vendored-git', 'false']]) {
          mkdirSync(resolve(dir, sub, 'src'), { recursive: true });
          writeFileSync(resolve(dir, sub, 'Cargo.toml'), '[package]\nname = "vendored-git"\nversion = "0.1.0"\nedition = "2021"\n');
          writeFileSync(resolve(dir, sub, 'src/lib.rs'), `pub fn ok() -> bool { ${ret} }\n`);
          writeFileSync(resolve(dir, sub, '.cargo-checksum.json'), '{"files":{}}\n');
        }
        mkdirSync(resolve(dir, 'stub-js-bake/src'), { recursive: true });
        writeFileSync(resolve(dir, 'stub-js-bake/Cargo.toml'), '[package]\nname = "exact-js-bake"\nversion = "0.1.0"\nedition = "2021"\n');
        writeFileSync(resolve(dir, 'stub-js-bake/src/lib.rs'), 'pub fn build_android(_: &std::path::Path) -> Result<(), String> { Ok(()) }\n');
        mkdirSync(resolve(dir, '.cargo'), { recursive: true });
        const resolverSection = customLockRel ? `[resolver]\nlockfile-path = ${JSON.stringify(customLockRel)}\n\n` : '';
        writeFileSync(
          resolve(dir, '.cargo/config.toml'),
          `${resolverSection}[source.crates-io]\nreplace-with = "vendored-crates"\n[source.vendored-crates]\ndirectory = "vendor-crates"\n\n[source."git+${gitUrl}"]\ngit = "${gitUrl}"\nreplace-with = "vendored-git-src"\n[source.vendored-git-src]\ndirectory = "vendor-git"\n\n[patch.crates-io]\nvendored-git = { git = "${gitUrl}" }\n`,
        );
        const crateName = `vendored-git-${label}-android`;
        writeFileSync(resolve(dir, 'Cargo.toml'), `[workspace]\nmembers = ["android"]\nexclude = [".exact/checkout"]\nresolver = "2"\n\n[patch.crates-io]\n${patchLines(dir).join('\n')}\n`);
        mkdirSync(resolve(dir, 'android/src'), { recursive: true });
        writeFileSync(
          resolve(dir, 'android/Cargo.toml'),
          `[package]\nname = ${JSON.stringify(crateName)}\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[dependencies]\nvendored-git = "0.1.0"\n\n[build-dependencies]\nexact-js-bake = { path = "../stub-js-bake" }\nexact-update-trust-gate = { path = ${JSON.stringify(pathFrom(resolve(dir, 'android'), gatePath))} }\n`,
        );
        writeFileSync(
          resolve(dir, 'android/build.rs'),
          'extern crate exact_update_trust_gate as _;\n\nfn main() {\n    exact_js_bake::build_android(std::path::Path::new("..")).unwrap_or_else(|error| {\n        eprintln!("{error}");\n        std::process::exit(1);\n    });\n}\n',
        );
        writeFileSync(resolve(dir, 'android/src/lib.rs'), 'pub fn ok() -> bool { vendored_git::ok() }\n');
        const lockFile = customLockRel ? resolve(dir, customLockRel) : resolve(dir, 'Cargo.lock');
        mkdirSync(resolve(lockFile, '..'), { recursive: true });
        const lockText = `version = 4\n\n[[package]]\nname = "exact-js-bake"\nversion = "0.1.0"\n\n[[package]]\nname = "exact-update-trust-gate"\nversion = "0.1.0"\n\n[[package]]\nname = ${JSON.stringify(crateName)}\nversion = "0.1.0"\ndependencies = [\n "exact-js-bake",\n "exact-update-trust-gate",\n "vendored-git",\n]\n\n[[package]]\nname = "vendored-git"\nversion = "0.1.0"\nsource = "git+${gitUrl}#${gitRev}"\n`;
        writeFileSync(lockFile, lockText);

        // Settle the unused Exact patch entries in the lockfile while preserving the pinned Git rev,
        // then verify the app's own locked offline check passes before locking the file read-only.
        const targetDir = resolve(scratch, `target-${label}`);
        const settle = spawnSync('cargo', ['check', '--offline', '-p', crateName], {
          cwd: dir, env: { ...process.env, CARGO_TARGET_DIR: targetDir }, encoding: 'utf8',
        });
        assert.equal(settle.status, 0, `${label}: offline settle check failed:\n${settle.stderr}`);
        const settledLock = readFileSync(lockFile, 'utf8');
        assert.ok(settledLock.includes(`git+${gitUrl}#${gitRev}`), `${label}: lockfile keeps pinned Git rev`);
        const appCheck = spawnSync('cargo', ['check', '--offline', '--locked', '-p', crateName], {
          cwd: dir, env: { ...process.env, CARGO_TARGET_DIR: targetDir }, encoding: 'utf8',
        });
        assert.equal(appCheck.status, 0, `${label}: locked offline app check failed:\n${appCheck.stderr}`);

        if (process.getuid?.() !== 0) chmodSync(lockFile, 0o444);
        try {
          const app = resolveApp(dir, { useOutput: false });
          const gateEnv = { ...process.env, EXACT_UPDATE_TRUST: 'production', CARGO_TARGET_DIR: targetDir };
          assert.equal(
            checkUpdateTrustGate(app, { kind: 'android', target: ANDROID_TARGET, env: { ...gateEnv, EXACT_UPDATE_GENESIS: '1' } }),
            true,
            `${label}: vendored Git [patch.crates-io] must pass with EXACT_UPDATE_GENESIS=1`,
          );
          assert.throws(
            () => checkUpdateTrustGate(app, { kind: 'android', target: ANDROID_TARGET, env: gateEnv }),
            /production embedding requires EXACT_UPDATE_RECEIPT/,
            `${label}: vendored Git [patch.crates-io] must refuse without receipt or genesis`,
          );
          assert.equal(readFileSync(lockFile, 'utf8'), settledLock, `${label}: app lockfile must remain untouched`);
          const locksDir = resolve(targetDir, 'update-trust-gate/locks');
          if (existsSync(locksDir)) assert.deepEqual(readdirSync(locksDir), [], `${label}: temp lock dirs cleaned up`);
        } finally {
          if (process.getuid?.() !== 0) chmodSync(lockFile, 0o644);
        }
      }

      // 2. Commented older Apple `build.rs` (`Ok("ios") => "ios", _ => "macos"`) with store.macos="0"
      // and store.ios="A": on tvOS (`aarch64-apple-tvos`), an un-normalized older script must NOT
      // trigger early refusal (since the script maps tvOS to macOS where store="0"); once `exact update`
      // normalizes it to `Ok("ios" | "tvos" | "watchos")`, the gate enforces on tvOS.
      const tvosDir = resolve(scratch, 'tvos-commented-app');
      createApp(tvosDir, { with: ['ios', 'macos'] });
      const tvosManifestPath = resolve(tvosDir, 'app.json');
      const tvosManifest = JSON.parse(readFileSync(tvosManifestPath, 'utf8'));
      tvosManifest.deploy = {
        ...tvosManifest.deploy,
        store: { ...(tvosManifest.deploy?.store ?? {}), macos: '0', ios: 'A' },
        signing: { keys: { k1: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' } },
        channels: { prod: 'https://updates.example' },
      };
      writeFileSync(tvosManifestPath, JSON.stringify(tvosManifest, null, 2) + '\n');
      const tvosShells = ensureShells(tvosDir);
      for (const entry of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo', ...tvosShells.crates]) {
        cpSync(resolve(tvosShells.workspace, entry), resolve(tvosDir, entry), { recursive: true });
      }
      rmSync(tvosShells.workspace, { recursive: true, force: true });
      const appleBuildPath = resolve(tvosDir, 'apple/build.rs');
      writeFileSync(appleBuildPath, `// App shell\nextern crate exact_update_trust_gate as _;\n\n${EARLIER_APPLE_BUILD_SCRIPT}`);
      const tvosEnv = {
        ...process.env,
        EXACT_UPDATE_TRUST: 'production',
        CARGO_TARGET_DIR: resolve(scratch, 'tvos-target'),
      };
      assert.equal(
        checkUpdateTrustGate(resolveApp(tvosDir, { useOutput: false }), { kind: 'apple', target: 'aarch64-apple-tvos', platform: 'ios', env: tvosEnv }),
        false,
        'un-normalized older Apple build.rs must defer on tvOS when store.macos=0 and store.ios=A',
      );
      createApp(tvosDir, { update: true });
      const normalizedAppleBuild = readFileSync(appleBuildPath, 'utf8');
      assert.ok(normalizedAppleBuild.startsWith('// App shell\n'), 'leading comment kept after update');
      assert.match(normalizedAppleBuild, /Ok\("ios" \| "tvos" \| "watchos"\)/, 'tvOS arm added by update');
      assert.throws(
        () => checkUpdateTrustGate(resolveApp(tvosDir, { useOutput: false }), { kind: 'apple', target: 'aarch64-apple-tvos', platform: 'ios', env: tvosEnv }),
        /production embedding requires EXACT_UPDATE_RECEIPT/,
        'normalized Apple build.rs enforces early refusal on tvOS',
      );
      assert.equal(
        checkUpdateTrustGate(resolveApp(tvosDir, { useOutput: false }), { kind: 'apple', target: 'aarch64-apple-tvos', platform: 'ios', env: { ...tvosEnv, EXACT_UPDATE_GENESIS: '1' } }),
        true,
        'normalized Apple build.rs admits tvOS with EXACT_UPDATE_GENESIS=1',
      );
    } finally { rmSync(scratch, { recursive: true, force: true }); }
  });
}, 120000);
