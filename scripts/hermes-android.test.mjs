import { expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { ANDROID_ABIS, androidHermesDir, androidToolchainEnv } from './android-abi.mjs';
import { ANDROID_HERMES_TARGETS, androidHermesTarget, hermesAndroidBundle, hermesAndroidCache } from './hermes-android.mjs';

test('an Android Hermes target is one of the three ABI triples', () => {
  expect(new Set(ANDROID_HERMES_TARGETS)).toEqual(new Set(Object.values(ANDROID_ABIS)));
  for (const target of ANDROID_HERMES_TARGETS) expect(androidHermesTarget(target)).toBe(target);
  expect(androidHermesTarget()).toBe('aarch64-linux-android');
  expect(() => androidHermesTarget('mips-linux-android')).toThrow('--target');
});

test('arm64 keeps the cache root and armv7, x86_64 get a directory named for the triple', () => {
  const root = '/cache/exact/hermes-android';
  expect(hermesAndroidCache('aarch64-linux-android', root)).toBe(root);
  expect(hermesAndroidCache('armv7-linux-androideabi', root)).toBe(resolve(root, 'armv7-linux-androideabi'));
  expect(hermesAndroidCache('x86_64-linux-android', root)).toBe(resolve(root, 'x86_64-linux-android'));
});

test('a bundle installed for one ABI is not the bundle another ABI names', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-hermes-android-'));
  try {
    const install = (cache, name) => {
      const bundle = resolve(cache, name);
      mkdirSync(bundle, { recursive: true });
      writeFileSync(resolve(bundle, 'hermes-input-receipt.json'), '{}');
      symlinkSync(name, resolve(cache, 'current'));
      return bundle;
    };
    const arm64 = install(hermesAndroidCache('aarch64-linux-android', dir), 'sha-arm64');
    expect(hermesAndroidBundle('aarch64-linux-android', dir)).toBe(arm64);
    expect(hermesAndroidBundle('armv7-linux-androideabi', dir)).toBeNull();
    const armv7 = install(hermesAndroidCache('armv7-linux-androideabi', dir), 'sha-armv7');
    expect(hermesAndroidBundle('armv7-linux-androideabi', dir)).toBe(armv7);
    expect(hermesAndroidBundle('aarch64-linux-android', dir)).toBe(arm64);
    const target = ANDROID_ABIS['armeabi-v7a'];
    const bin = resolve(dir, 'toolchains/llvm/prebuilt/darwin-x86_64/bin');
    mkdirSync(bin, { recursive: true });
    writeFileSync(resolve(bin, 'armv7a-linux-androideabi29-clang'), '');
    const env = { EXACT_HERMES_ANDROID_CACHE: dir, ANDROID_NDK_HOME: dir, CARGO_HOME: dir, HERMES_LEAN_SYS_DIR: '/host' };
    for (const named of [undefined, '/named']) {
      const build = { ...env, HERMES_LEAN_SYS_DIR_armv7_linux_androideabi: named };
      expect(androidHermesDir(build, undefined, target)).toBe(named ?? armv7);
      expect(androidToolchainEnv(build, 'darwin', 29, target).HERMES_LEAN_SYS_DIR_armv7_linux_androideabi).toBe(named ?? armv7);
    }
    // Without a receipt the directory is not a bundle, whatever `current` names.
    rmSync(resolve(armv7, 'hermes-input-receipt.json'));
    expect(hermesAndroidBundle('armv7-linux-androideabi', dir)).toBeNull();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the helper names a bundle per target from the command line', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-hermes-android-cli-'));
  try {
    const run = (...args) => spawnSync(process.execPath, [resolve(import.meta.dir, 'hermes-android.mjs'), ...args], {
      encoding: 'utf8', env: { ...process.env, EXACT_HERMES_ANDROID_CACHE: dir, HOME: dir },
    });
    expect(run('path', '--target', 'armv7-linux-androideabi').stdout.trim()).toBe('');
    const bundle = resolve(dir, 'armv7-linux-androideabi', 'sha-armv7');
    mkdirSync(bundle, { recursive: true });
    writeFileSync(resolve(bundle, 'hermes-input-receipt.json'), '{}');
    symlinkSync('sha-armv7', resolve(dir, 'armv7-linux-androideabi', 'current'));
    const path = run('path', '--target', 'armv7-linux-androideabi');
    expect(path.status).toBe(0);
    expect(path.stdout.trim()).toBe(bundle);
    expect(run('path').stdout.trim()).toBe('');
    for (const args of [[], ['mips'], ['armv7-linux-androideabi', '--target', 'aarch64-linux-android']]) {
      const refused = run('path', '--target', ...args);
      expect(refused.status).not.toBe(0);
      expect(refused.stderr).toContain('--target');
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the local Hermes builder targets Android 10 even when its caller requests a newer API', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-hermes-api-'));
  try {
    mkdirSync(resolve(dir, 'scripts'));
    writeFileSync(resolve(dir, 'scripts/build-hermes-vanilla-release.sh'), `#!/bin/sh
# aarch64-linux-android)
printf '%s' "$IBEX_ANDROID_API" > api
exit 17
`);
    const built = spawnSync(process.execPath, ['scripts/hermes-android.mjs', 'build'], {
      encoding: 'utf8', env: { ...process.env, IBEX_DIR: dir, IBEX_ANDROID_API: '30',
        EXACT_HERMES_ANDROID_CACHE: resolve(dir, 'cache') },
    });
    expect(built.status).toBe(17);
    expect(readFileSync(resolve(dir, 'api'), 'utf8')).toBe('29');
    expect(readdirSync(resolve(dir, 'cache'))).toEqual([]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
