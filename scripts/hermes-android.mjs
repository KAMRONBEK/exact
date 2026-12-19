// Build or install Android Hermes with the same receipt checks as Cargo (LLP 1107).
// The Android build passes the selected directory as HERMES_LEAN_SYS_DIR_<target>.
// This overrides the release pin for that target and leaves the host compiler alone.
//
//   IBEX_DIR=/path/to/ibex bun scripts/hermes-android.mjs build --intl
//   IBEX_DIR=/path/to/ibex bun scripts/hermes-android.mjs build --target armv7-linux-androideabi
//   bun scripts/hermes-android.mjs install <tar.gz> [--target <triple>]
//   bun scripts/hermes-android.mjs path [--target <triple>]
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, renameSync, rmSync, symlinkSync } from 'node:fs';
import { homedir } from 'node:os';
import { resolve } from 'node:path';
import { parseArgs } from 'node:util';

export const HERMES_ANDROID_CACHE = resolve(process.env.EXACT_HERMES_ANDROID_CACHE ?? resolve(homedir(), '.cache/exact/hermes-android'));
export const ANDROID_MIN_API = 29;
const ARM64 = 'aarch64-linux-android';
export const ANDROID_HERMES_TARGETS = [ARM64, 'armv7-linux-androideabi', 'x86_64-linux-android'];

/** An Android target this cache holds a bundle for. */
export function androidHermesTarget(target = ARM64) {
  if (!ANDROID_HERMES_TARGETS.includes(target)) throw new Error(`--target takes ${ANDROID_HERMES_TARGETS.join(', ')}`);
  return target;
}

/** Keep existing arm64 installs at the root. Each other ABI has its own `current` link. */
export function hermesAndroidCache(target = ARM64, root = HERMES_ANDROID_CACHE) {
  return target === ARM64 ? root : resolve(root, target);
}

/** The installed bundle's directory for `target`, or null. */
export function hermesAndroidBundle(target = ARM64, root = HERMES_ANDROID_CACHE) {
  const cache = hermesAndroidCache(target, root), current = resolve(cache, 'current');
  if (!existsSync(current)) return null;
  const bundle = resolve(cache, readlinkSync(current));
  return existsSync(resolve(bundle, 'hermes-input-receipt.json')) ? bundle : null;
}

const hasAndroidTarget = (dir, target) => {
  const script = resolve(dir, 'scripts/build-hermes-vanilla-release.sh');
  return existsSync(script) && readFileSync(script, 'utf8').includes(target);
};

function build(target, intl) {
  const named = process.env.IBEX_DIR;
  const candidates = named ? [named] : [resolve(homedir(), 'projects/ibex2-android-hermes'), resolve(homedir(), 'projects/ibex2')];
  const ibex = candidates.find((dir) => hasAndroidTarget(dir, target));
  if (!ibex) throw new Error(`set IBEX_DIR to an Ibex checkout whose scripts/build-hermes-vanilla-release.sh supports ${target} (checked ${candidates.join(', ')})`);
  const cache = hermesAndroidCache(target);
  mkdirSync(cache, { recursive: true });
  // Everything a run writes before publishing is its own: concurrent builds never share a path.
  const work = mkdtempSync(resolve(cache, '.build-'));
  try {
    const archive = resolve(work, `hermes-vanilla-${target}.tar.gz`);
    const built = spawnSync('bash', ['scripts/build-hermes-vanilla-release.sh', target, archive], {
      cwd: ibex, stdio: 'inherit', env: { ...process.env, IBEX_ANDROID_API: String(ANDROID_MIN_API), IBEX_ANDROID_INTL: String(intl) },
    });
    if (built.error) throw built.error;
    if (built.status !== 0) {
      process.exitCode = built.status ?? 1;
      return;
    }
    console.log(install(archive, work, target, intl));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** Format a non-zero `spawnSync` result with its spawn error, terminating signal, or exit code. */
export function formatSpawnFailure(prefix, result) {
  const detail = result.error ? result.error.message : result.signal ? `signal ${result.signal}` : `exit ${result.status}`;
  return `${prefix} (${detail})`;
}

/** Build `hermes-lean-sys-installer` into `targetDir` and return env overrides so checks avoid contending on `<checkout>/target`. */
export function buildHermesInstaller(targetDir) {
  const manifest = resolve(import.meta.dir, '../vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml');
  const built = spawnSync('cargo', ['build', '--quiet', '--locked', '--manifest-path', manifest, '--target-dir', targetDir], { encoding: 'utf8' });
  if (built.status !== 0) throw new Error(formatSpawnFailure(`cannot build hermes-lean-sys-installer: ${built.stderr ?? ''}`.trim(), built));
  const bin = resolve(targetDir, 'debug', process.platform === 'win32' ? 'hermes-lean-sys-installer.exe' : 'hermes-lean-sys-installer');
  return { CARGO_TARGET_DIR: targetDir, EXACT_HERMES_INSTALLER_BIN: bin };
}

/** Publish a built bundle archive: unpack it as its digest's directory, then point `current` at it. */
function install(archive, work, target, intl = false) {
  const cache = hermesAndroidCache(target);
  const digest = createHash('sha256').update(readFileSync(archive)).digest('hex');
  const root = resolve(cache, digest);
  const staging = resolve(work, 'bundle');
  mkdirSync(staging);
  const unpacked = spawnSync('tar', ['-xzf', archive, '-C', staging], { stdio: 'inherit' });
  if (unpacked.status !== 0) throw new Error(formatSpawnFailure('cannot unpack the Android Hermes bundle', unpacked));
  // Use the build resolver's schema, layout, digest and compiler-pairing checks
  // before publishing the candidate or changing the working installation.
  const installer = process.env.EXACT_HERMES_INSTALLER_BIN;
  const targetDir = process.env.CARGO_TARGET_DIR || resolve(import.meta.dir, '../target');
  const checked = installer
    ? spawnSync(installer, ['--check-dir', staging, target], { stdio: ['ignore', 'inherit', 'inherit'] })
    : spawnSync('cargo', ['run', '--quiet', '--locked', '--manifest-path',
      resolve(import.meta.dir, '../vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml'),
      '--target-dir', targetDir, '--', '--check-dir', staging, target],
    { stdio: ['ignore', 'inherit', 'inherit'] });
  if (checked.status !== 0) throw new Error(formatSpawnFailure('invalid Android Hermes bundle; the installed bundle is unchanged', checked));
  const receipt = JSON.parse(readFileSync(resolve(staging, 'hermes-input-receipt.json'), 'utf8'));
  if (intl && !receipt?.build?.flags?.includes('-DHERMES_ENABLE_INTL=true'))
    throw new Error('the Ibex builder did not produce Intl; apply the Android Intl changes in Ibex');
  // A published digest directory is never replaced: the same digest is the same bundle.
  if (!existsSync(root)) {
    try { renameSync(staging, root); } catch (error) { if (!existsSync(root)) throw error; }
  }
  // `current` moves by renaming a fresh link over it, so a reader always finds one.
  const link = resolve(work, 'current');
  symlinkSync(digest, link);
  renameSync(link, resolve(cache, 'current'));
  return root;
}

function installArchive(archive, target) {
  const cache = hermesAndroidCache(target);
  mkdirSync(cache, { recursive: true });
  const work = mkdtempSync(resolve(cache, '.install-'));
  try {
    // Hash and unpack one private copy, never the caller's path twice: a file
    // replaced between the two reads would publish its bytes under the other's digest.
    const snapshot = resolve(work, 'archive.tar.gz');
    copyFileSync(resolve(archive), snapshot);
    console.log(install(snapshot, work, target));
  } finally { rmSync(work, { recursive: true, force: true }); }
}

if (import.meta.main) {
  const { values, positionals } = parseArgs({
    args: process.argv.slice(3), allowPositionals: true,
    options: { target: { type: 'string', multiple: true }, intl: { type: 'boolean' } },
  });
  if (values.target?.length > 1) throw new Error('pass --target once per bundle');
  const target = androidHermesTarget(values.target?.[0]);
  const verb = process.argv[2];
  if (verb === 'build' && !positionals.length) build(target, values.intl ?? false);
  else if (verb === 'install' && !values.intl && positionals.length === 1) installArchive(positionals[0], target);
  else if (verb === 'path' && !values.intl && !positionals.length) console.log(hermesAndroidBundle(target) ?? '');
  else {
    console.error('usage: bun scripts/hermes-android.mjs (build [--intl] | install <archive.tar.gz> | path) [--target <triple>]');
    process.exitCode = 2;
  }
}
