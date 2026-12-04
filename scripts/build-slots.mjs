// Machine-wide slots that bound how many native builds and simulator boots run at once.
//
// Each slot is an OS file lock (flock on macOS and Linux, LockFileEx on Windows, through
// host/web/build-lock.mjs), so a process that crashes or is killed frees its slot with no daemon
// and no stale lock file. An owner file beside the lock names the holder for a waiter's message; it
// is read only while the lock is held.
//
// Holds of one pool within a process share that process's slot and free it when the last ends.
// While it is held through `process.env`, the pool's token is in EXACT_HELD_SLOTS, so a build
// script the holder spawns shares the slot rather than waiting on its parent.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, homedir, totalmem } from 'node:os';
import { resolve } from 'node:path';
import { lockHeld, takeLock } from '../host/web/build-lock.mjs';

const HELD_ENV = 'EXACT_HELD_SLOTS';
const POLL_MS = 50;
const GiB = 1024 ** 3;
const MINUTE = 60_000;
const SLEEP_BUF = new Int32Array(new SharedArrayBuffer(4));

const sleepSync = (ms) => { Atomics.wait(SLEEP_BUF, 0, 0, Math.max(1, ms)); };
const sleepAsync = (ms, signal) => new Promise((done, reject) => {
  if (signal?.aborted) return reject(abortError(signal));
  const onAbort = () => { clearTimeout(timer); reject(abortError(signal)); };
  const timer = setTimeout(() => { signal?.removeEventListener('abort', onAbort); done(); }, Math.max(1, ms));
  signal?.addEventListener('abort', onAbort, { once: true });
});

function abortError(signal) {
  const reason = signal?.reason;
  if (reason instanceof Error) return reason;
  return Object.assign(new Error(typeof reason === 'string' && reason ? reason : 'slot wait aborted'), { name: 'AbortError', code: 'ABORT_ERR' });
}

// `waitMs` is how long a waiter goes without any slot changing hands before it gives up: a cold build
// of a large app takes about 15 minutes, and a simulator boot is given up after 10 (devices.mjs).
const pools = {
  'native-build': {
    envVar: 'EXACT_MAX_NATIVE_BUILDS',
    cap: (mem) => Math.max(1, Math.min(3, Math.floor(mem / (16 * GiB)))),
    waitMs: 30 * MINUTE,
  },
  'sim-boot': {
    envVar: 'EXACT_MAX_SIM_BOOTS',
    cap: (mem) => (mem <= 16 * GiB ? 1 : 2),
    waitMs: 15 * MINUTE,
  },
};

/** The directory of the slot locks: `EXACT_SLOTS_DIR`, else `~/.cache/exact/slots`. */
export function slotsRoot(env = process.env) {
  const raw = env.EXACT_SLOTS_DIR || resolve(env.HOME ?? homedir(), '.cache/exact/slots');
  mkdirSync(raw, { recursive: true });
  try { return realpathSync(raw); } catch { return resolve(raw); }
}

/** How many slots `pool` has: `cap`, else the pool's variable, else its default for this machine's
 *  memory. 0 turns the limit off. */
export function slotCap(pool, { env = process.env, totalMem = totalmem(), cap } = {}) {
  if (cap !== undefined) return Math.max(0, Math.floor(Number(cap)));
  const spec = pools[pool];
  const raw = spec ? env[spec.envVar] : undefined;
  if (raw !== undefined && raw !== '') {
    const parsed = Number.parseInt(String(raw), 10);
    if (Number.isInteger(parsed) && parsed >= 0) return parsed;
  }
  return spec ? spec.cap(totalMem) : 1;
}

// A token names the pool and a digest of the slot directory, so it never holds the separator.
const heldToken = (root, pool) => `${pool}@${createHash('sha256').update(root).digest('hex').slice(0, 16)}`;
const heldSet = (env) => new Set(String(env[HELD_ENV] ?? '').split(',').filter(Boolean));

function setHeld(token, held) {
  const tokens = heldSet(process.env);
  if (held) tokens.add(token); else tokens.delete(token);
  if (tokens.size) process.env[HELD_ENV] = [...tokens].join(',');
  else delete process.env[HELD_ENV];
}

function writeOwner(path, owner) {
  const tmp = `${path}.${process.pid}.tmp`;
  try {
    writeFileSync(tmp, JSON.stringify(owner) + '\n');
    renameSync(tmp, path);
  } catch {
    try { rmSync(tmp, { force: true }); } catch {}
  }
}

function readOwner(path) {
  try { return JSON.parse(readFileSync(path, 'utf8')); } catch { return null; }
}

const slotPaths = (root, pool, index) => ({
  lock: resolve(root, pool, `slot-${index}.lock`),
  owner: resolve(root, pool, `slot-${index}.owner.json`),
});

/** The processes holding slots of `pool` now, with what each owner file says of them. */
export function liveSlotHolders(pool, { env = process.env, cap } = {}) {
  const root = slotsRoot(env);
  const dir = resolve(root, pool);
  if (!existsSync(dir)) return [];
  const indices = new Set();
  for (let i = 0; i < slotCap(pool, { env, cap }); i++) indices.add(i);
  // A slot past the cap is one a holder took under a larger cap.
  try {
    for (const name of readdirSync(dir)) {
      const m = /^slot-(\d+)\.lock$/.exec(name);
      if (m) indices.add(Number(m[1]));
    }
  } catch {}
  const holders = [];
  for (const index of [...indices].sort((a, b) => a - b)) {
    const { lock, owner } = slotPaths(root, pool, index);
    // A shared probe: it fails only against a holder's exclusive lock, never against another probe.
    if (!lockHeld(lock)) continue;
    const meta = readOwner(owner);
    holders.push({
      slot: index,
      pid: meta?.pid ?? null,
      label: meta?.label ?? 'another build',
      worktree: meta?.worktree ?? null,
      started: meta?.started ?? null,
    });
  }
  return holders;
}

/** How many slots of `pool` live processes hold. */
export function activeSlotCount(pool, options = {}) {
  return liveSlotHolders(pool, options).length;
}

function formatHolders(holders) {
  if (!holders.length) return 'another process';
  return holders.map((h) => `${h.label}${h.pid ? ` (pid ${h.pid}${h.worktree ? ` in ${h.worktree}` : ''})` : ''}`).join(', ');
}

// This process's holds by token: the slot, how many holds share it, and how many of them hold it
// through `process.env` (which exports the token while any does).
const local = new Map();

function share(token, entry, env) {
  entry.count++;
  const exported = env === process.env;
  if (exported && entry.exported++ === 0) setHeld(token, true);
  let released = false;
  return {
    pool: entry.pool,
    slot: entry.slot,
    inherited: entry.count > 1,
    disabled: false,
    release() {
      if (released) return;
      released = true;
      if (exported && --entry.exported === 0) setHeld(token, false);
      if (--entry.count === 0) { local.delete(token); entry.free(); }
    },
  };
}

function tryClaim(root, pool, limit, { label, worktree }) {
  mkdirSync(resolve(root, pool), { recursive: true });
  for (let i = 0; i < limit; i++) {
    const { lock, owner } = slotPaths(root, pool, i);
    let unlock;
    try {
      unlock = takeLock(lock, { waitMs: 0 });
    } catch (error) {
      if (error?.code === 'ELOCKED') continue;
      throw error;
    }
    writeOwner(owner, { pid: process.pid, label, worktree, pool, slot: i, started: new Date().toISOString() });
    return {
      pool,
      slot: i,
      count: 0,
      exported: 0,
      free() {
        try { if (readOwner(owner)?.pid === process.pid) rmSync(owner, { force: true }); } catch {}
        unlock();
      },
    };
  }
  return null;
}

const bypassLease = (pool, { inherited = false, disabled = false }) => ({ pool, slot: null, inherited, disabled, release() {} });

// One wait for a slot, shared by the sync and async forms: `attempt()` returns `{ lease }` once it
// has one, else `{ delay }` before the next attempt, and throws when the wait has gone on too long.
function waitFor(pool, { label = pool, worktree = process.cwd(), cap, env = process.env, waitMs, say = (line) => console.error(line) }) {
  const limit = slotCap(pool, { env, cap });
  if (limit <= 0) return { attempt: () => ({ lease: bypassLease(pool, { disabled: true }) }) };
  const root = slotsRoot(env), token = heldToken(root, pool);
  const patience = waitMs ?? pools[pool]?.waitMs ?? 30 * MINUTE;
  let seen = null, since = Date.now();
  return {
    attempt() {
      const held = local.get(token);
      if (held) return { lease: share(token, held, env) };
      if (heldSet(env).has(token)) return { lease: bypassLease(pool, { inherited: true }) };
      const claimed = tryClaim(root, pool, limit, { label, worktree });
      if (claimed) { local.set(token, claimed); return { lease: share(token, claimed, env) }; }
      const holders = liveSlotHolders(pool, { env, cap: limit });
      if (seen === null) say(`build-slot: waiting for ${pool} (${holders.length}/${limit} held: ${formatHolders(holders)})`);
      // The wait gives up only after no slot has changed hands for `patience`, so a queue that moves never times out.
      const now = Date.now(), current = holders.map((h) => `${h.slot}:${h.pid}:${h.started}`).join(',');
      if (current !== seen) { seen = current; since = now; }
      if (now - since >= patience) {
        throw Object.assign(
          new Error(`build-slot: no ${pool} slot came free in ${patience >= MINUTE ? `${Math.round(patience / MINUTE)} min` : `${patience} ms`}; held by ${formatHolders(holders)}. Stop a holder that is stuck, or raise ${pools[pool]?.envVar ?? 'the cap'} (0 turns the limit off).`),
          { code: 'ESLOT_TIMEOUT', pool, holders },
        );
      }
      return { delay: Math.min(POLL_MS, since + patience - now) };
    },
  };
}

/** A slot of `pool`, waiting until one frees. It gives up when no slot has changed hands for
 *  `waitMs` (by default 30 minutes for a native build and 15 for a simulator boot). */
export function acquireSlotSync(pool, options = {}) {
  const wait = waitFor(pool, options);
  for (;;) {
    const { lease, delay } = wait.attempt();
    if (lease) return lease;
    sleepSync(delay);
  }
}

/** `acquireSlotSync`, waiting without blocking, and ending the wait when `signal` aborts. */
export async function acquireSlot(pool, { signal, ...options } = {}) {
  const wait = waitFor(pool, options);
  for (;;) {
    if (signal?.aborted) throw abortError(signal);
    const { lease, delay } = wait.attempt();
    if (lease) return lease;
    await sleepAsync(delay, signal);
  }
}

/** A slot of `pool` and `release` ended by one call: the slot first, then `release`, once. A build
 *  makes the call when its products are in place, so a launch after it (`--run`, `--logs`) holds no slot. */
export async function acquireSlotWith(pool, release, options) {
  const lease = await acquireSlot(pool, options);
  let held = true;
  return () => {
    if (!held) return;
    held = false;
    try { lease.release(); } finally { release(); }
  };
}

/** `fn(lease)` while holding a slot of `pool`. */
export function withSlotSync(pool, options, fn) {
  if (typeof options === 'function') { fn = options; options = {}; }
  const lease = acquireSlotSync(pool, options);
  try { return fn(lease); } finally { lease.release(); }
}

/** `await fn(lease)` while holding a slot of `pool`. */
export async function withSlot(pool, options, fn) {
  if (typeof options === 'function') { fn = options; options = {}; }
  const lease = await acquireSlot(pool, options);
  try { return await fn(lease); } finally { lease.release(); }
}

/** The jobs each native build gets when several hold slots (the CPUs divided among them), or null for one. */
export function scaledBuildJobs({ pool = 'native-build', env = process.env, cpuCount = availableParallelism(), active, cap } = {}) {
  const concurrent = active ?? activeSlotCount(pool, { env, cap });
  if (concurrent <= 1) return null;
  return Math.max(1, Math.floor(Math.max(1, cpuCount) / concurrent));
}

/** `env` with `CARGO_BUILD_JOBS` set to `scaledBuildJobs`, unless it already names a value. */
export function applyScaledBuildJobs(env, options = {}) {
  const jobs = scaledBuildJobs({ ...options, env: options.slotEnv ?? process.env });
  if (jobs == null || env.CARGO_BUILD_JOBS) return { env, jobs };
  return { env: { ...env, CARGO_BUILD_JOBS: String(jobs) }, jobs };
}
