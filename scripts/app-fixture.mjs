// Diagnostic source-capture fixture runner extracted from scripts/app.mjs.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from '../host/apple/toolchain.mjs';
import { removePrivateTree } from './filesystem.mjs';
import { readManifest } from './app.mjs';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));

/** Diagnostics that edit inputs run on the deploy snapshot's closed source
 * graph. Build outputs and child process state belong to this invocation.
 * `warm` keeps one Cargo target per checkout and app between runs: the capture
 * and run directories sit at stable paths (Cargo keys path crates by path),
 * staged files keep the live files' mtimes (so only real edits rebuild), and
 * a lock refuses a concurrent run on the same directories. */
export async function withAppFixture(app, use, { warm = false } = {}) {
  const key = createHash('sha256').update(`${realpathSync(ROOT)}\0${app.dir}`).digest('hex').slice(0, 16);
  if (!warm) return fixtureRun(app, use, realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-diagnostic-'))), null);
  const run = resolve(realpathSync(tmpdir()), `exact-diagnostic-${key}`);
  mkdirSync(run, { recursive: true });
  // An OS lock a helper process holds: released however this process ends, never mistaken for a reused process id.
  const { filesystemLock } = await import('./filesystem.mjs');
  let entered = false;
  try {
    return await filesystemLock(run, 'held/.lock', () => { entered = true; return fixtureRun(app, use, run, key); });
  } catch (error) {
    if (!entered && error.message.includes('locked by another')) throw new Error(`another diagnostic run is using ${run}; wait for it`);
    throw error;
  }
}

async function fixtureRun(app, use, run, key) {
  const started = Date.now(), warm = key !== null;
  const { snapshotOf, materializeSnapshot, disposeSnapshot } = await import('./deploy.mjs');
  let snapshot;
  try {
    snapshot = snapshotOf(app, { dirty: true, ...(warm ? { captureRoot: resolve(realpathSync(tmpdir()), `exact-capture-${key}`) } : {}) }, ROOT);
    // materializeSnapshot honors the caller's target override. Scope this synchronous call to the diagnostic's private target, then restore it.
    const previousTarget = process.env.CARGO_TARGET_DIR;
    let fixture;
    try {
      process.env.CARGO_TARGET_DIR = resolve(run, 'target');
      fixture = materializeSnapshot(snapshot, run, app);
    } finally {
      if (previousTarget === undefined) delete process.env.CARGO_TARGET_DIR;
      else process.env.CARGO_TARGET_DIR = previousTarget;
    }
    // Hermes (js/build.rs) is provisioned beside the checkout, in `ibex`; a capture has none there, so a TypeScript app's bake failed in it. Link the
    // live checkout's, as that layout expects.
    const ibex = resolve(dirname(ROOT), 'ibex'), besideCapture = resolve(dirname(fixture.exactRoot), 'ibex');
    if (existsSync(ibex) && !existsSync(besideCapture)) symlinkSync(ibex, besideCapture);
    const env = { ...process.env, EXACT_APP_DIR: fixture.app.dir, EXACT: fixture.exactRoot, EXACT2: fixture.exactRoot,
      CARGO_TARGET_DIR: resolve(run, 'target'), EXACT_WEB_DIST: resolve(fixture.exactRoot, 'host/web/dist'),
      EXACT_BAKE_OUTPUT: resolve(run, 'bake'), EXACT_UPDATE_DIR: resolve(run, 'update'),
      EXACT_DIAGNOSTIC_ROOT: fixture.exactRoot, GIT_CEILING_DIRECTORIES: dirname(fixture.sourceRoot),
      GIT_DISCOVERY_ACROSS_FILESYSTEM: '0', EXACT_DIAGNOSTIC_SOURCE: JSON.stringify({
        app: { name: app.name, id: app.id, dir: app.dir }, snapshot: snapshot.id, started,
        sources: snapshot.sources.map(({ repo, roles, commit, workingSha256 }) => ({ repo, roles, commit, workingSha256 })),
      }) };
    for (const name of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE',
      'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'EXACT_DEPLOY_CAPSULE',
      'EXACT_UPDATE_RECEIPT', 'EXACT_UPDATE_GENESIS', 'EXACT_UPDATE_ORIGIN', 'EXACT_GPU_DYLIB', 'EXACT_RUST_BUNDLE', 'EXACT_NATIVE_SOURCE',
      'EXACT_DEV_PLAN', 'EXACT_PLAN', 'EXACT_ASSETS']) delete env[name];
    const barrier = resolve(fixture.sourceRoot, '.git');
    if (readFileSync(barrier, 'utf8') !== 'exact deploy source boundary\n') throw new Error('unexpected diagnostic Git boundary');
    rmSync(barrier);
    const git = (args) => {
      const result = spawnSync('git', ['-c', 'gc.auto=0', '-c', 'maintenance.auto=false', '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false',
        '-c', 'user.name=Exact diagnostic', '-c', 'user.email=diagnostic@exact.invalid', ...args],
      { cwd: fixture.sourceRoot, env, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
      if (result.status !== 0) throw new Error(`diagnostic git ${args[0]}: ${result.stderr || result.error?.message}`);
      return result.stdout;
    };
    // The capture's installed node_modules and the workspace generated in it are outputs, as in the live checkout.
    const installed = [...[...new Set([fixture.exactRoot, fixture.app.workspace, fixture.app.dir])].map((root) => resolve(root, 'node_modules')), ...fixture.generated].map((path) => `:(exclude)${relative(fixture.sourceRoot, path)}`);
    for (const args of [['init', '-q', '-b', 'main'], ['add', '-f', '-A', '--', '.', ...installed], ['commit', '-qm', 'Captured diagnostic source']]) git(args);
    const manifest = readManifest(fixture.app.dir, app.name);
    return await use({ ...fixture, run, env, git, snapshot, app: { ...app, ...fixture.app,
      target: env.CARGO_TARGET_DIR, manifest, id: manifest.app.id, displayName: manifest.app.name,
      origin: manifest.app.origin ?? null } });
  } finally {
    try { if (snapshot) disposeSnapshot(snapshot); }
    finally {
      if (!warm) removePrivateTree(run);
      else for (const entry of readdirSync(run)) if (entry !== 'target' && entry !== 'held') removePrivateTree(resolve(run, entry));
    }
  }
}
