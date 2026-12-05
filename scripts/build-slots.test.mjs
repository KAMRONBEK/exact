// Slots held by real processes and real OS locks: the cap across processes, a killed holder,
// holds shared within a process and with its children, the shared probe, and job scaling.
import { expect, test } from 'bun:test';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { takeLock } from '../host/web/build-lock.mjs';
import {
  acquireSlot,
  acquireSlotSync,
  acquireSlotWith,
  activeSlotCount,
  applyScaledBuildJobs,
  liveSlotHolders,
  scaledBuildJobs,
  slotCap,
  withSlotSync,
} from './build-slots.mjs';

const MODULE = JSON.stringify(fileURLToPath(new URL('./build-slots.mjs', import.meta.url)));
const GiB = 1024 ** 3;
const makeDir = (prefix) => mkdtempSync(resolve(tmpdir(), prefix));

// A Bun process running `code`, whose output a test waits on and whose stdin it writes to.
function worker(code, env) {
  const child = spawn(process.execPath, ['-e', code], { env: { ...process.env, EXACT_HELD_SLOTS: '', ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
  const w = { child, out: '', err: '', waits: [] };
  const check = () => { w.waits = w.waits.filter((wait) => !wait.test()); };
  child.stdout.on('data', (d) => { w.out += d; check(); });
  child.stderr.on('data', (d) => { w.err += d; check(); });
  w.exited = new Promise((done) => child.on('close', (status, signal) => {
    check();
    for (const wait of w.waits) wait.fail(new Error(`worker exited (${status ?? signal}) first; stderr: ${w.err}`));
    done({ status, signal });
  }));
  // Resolves once `predicate(w)` holds, rejecting if the process exits before it does.
  w.until = (predicate) => new Promise((done, fail) => {
    const wait = { test: () => predicate(w) && (done(), true), fail };
    if (!wait.test()) w.waits.push(wait);
  });
  w.send = (line) => child.stdin.end(line + '\n');
  return w;
}

const nextLine = `await new Promise((r) => process.stdin.once('data', r));`;

test('slotCap derives each pool from memory and honours its variable, 0 included', () => {
  expect(slotCap('native-build', { env: {}, totalMem: 16 * GiB })).toBe(1);
  expect(slotCap('native-build', { env: {}, totalMem: 32 * GiB })).toBe(2);
  expect(slotCap('native-build', { env: {}, totalMem: 128 * GiB })).toBe(3);
  expect(slotCap('native-build', { env: { EXACT_MAX_NATIVE_BUILDS: '0' } })).toBe(0);
  expect(slotCap('native-build', { env: { EXACT_MAX_NATIVE_BUILDS: '5' } })).toBe(5);
  expect(slotCap('native-build', { env: { EXACT_MAX_NATIVE_BUILDS: 'bogus' }, totalMem: 32 * GiB })).toBe(2);
  expect(slotCap('sim-boot', { env: {}, totalMem: 8 * GiB })).toBe(1);
  expect(slotCap('sim-boot', { env: {}, totalMem: 16 * GiB })).toBe(1);
  expect(slotCap('sim-boot', { env: {}, totalMem: 24 * GiB })).toBe(2);
  expect(slotCap('sim-boot', { env: { EXACT_MAX_SIM_BOOTS: '0' } })).toBe(0);
  expect(slotCap('sim-boot', { env: { EXACT_MAX_SIM_BOOTS: '4' } })).toBe(4);
});

test('a cap of 0 takes no lock', async () => {
  const dir = makeDir('exact-slots-disabled-');
  try {
    const env = { EXACT_SLOTS_DIR: dir, EXACT_MAX_NATIVE_BUILDS: '0' };
    const lease = acquireSlotSync('native-build', { env });
    expect(lease).toMatchObject({ disabled: true, slot: null });
    expect((await acquireSlot('native-build', { env })).disabled).toBe(true);
    expect(existsSync(resolve(dir, 'native-build'))).toBe(false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('four processes for two slots: two hold, two wait naming the holders, and never more than two hold', async () => {
  const dir = makeDir('exact-slots-contention-');
  const events = resolve(dir, 'events.log');
  try {
    const code = `
      import { appendFileSync } from 'node:fs';
      import { withSlot } from ${MODULE};
      await withSlot('native-build', { label: 'app-' + process.env.WORKER_ID, cap: 2 }, async (lease) => {
        appendFileSync(${JSON.stringify(events)}, 'enter ' + lease.slot + '\\n');
        console.log('entered');
        ${nextLine}
        appendFileSync(${JSON.stringify(events)}, 'leave ' + lease.slot + '\\n');
      });
    `;
    const workers = [1, 2, 3, 4].map((id) => worker(code, { EXACT_SLOTS_DIR: dir, WORKER_ID: String(id) }));
    let entered = 0;
    await new Promise((done) => { for (const w of workers) w.until((x) => x.out.includes('entered')).then(() => { if (++entered === 2) done(); }, () => {}); });
    const waiting = workers.filter((w) => !w.out.includes('entered'));
    expect(waiting.length).toBe(2);
    await Promise.all(waiting.map((w) => w.until((x) => x.err.includes('build-slot: waiting for native-build'))));
    // A waiter that reads its line before it enters leaves as soon as it does.
    for (const w of workers) w.send('go');
    for (const { status } of await Promise.all(workers.map((w) => w.exited))) expect(status).toBe(0);
    const held = new Set();
    let peak = 0;
    for (const [ev, slot] of readFileSync(events, 'utf8').trim().split('\n').map((l) => l.split(' '))) {
      if (ev === 'enter') { expect(held.has(slot)).toBe(false); held.add(slot); peak = Math.max(peak, held.size); }
      else held.delete(slot);
    }
    expect(peak).toBe(2);
    expect(activeSlotCount('native-build', { env: { EXACT_SLOTS_DIR: dir }, cap: 2 })).toBe(0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 30_000);

test('a killed holder frees its slot, and a wait that times out names the holder', async () => {
  const dir = makeDir('exact-slots-sigkill-');
  try {
    const holder = worker(`
      import { acquireSlotSync } from ${MODULE};
      acquireSlotSync('native-build', { label: 'doomed-build', cap: 1 });
      console.log('held');
      setInterval(() => {}, 10_000);
    `, { EXACT_SLOTS_DIR: dir });
    await holder.until((x) => x.out.includes('held'));
    const env = { EXACT_SLOTS_DIR: dir };
    expect(liveSlotHolders('native-build', { env, cap: 1 })).toMatchObject([{ label: 'doomed-build', pid: holder.child.pid }]);
    const said = [];
    const timedOut = await acquireSlot('native-build', { env, cap: 1, waitMs: 80, say: (line) => said.push(line) }).catch((e) => e);
    expect(said).toEqual([`build-slot: waiting for native-build (1/1 held: doomed-build (pid ${holder.child.pid} in ${process.cwd()}))`]);
    expect(timedOut.code).toBe('ESLOT_TIMEOUT');
    expect(timedOut.message).toContain(`doomed-build (pid ${holder.child.pid}`);
    holder.child.kill('SIGKILL');
    await holder.exited;
    // The owner file outlives the process; only the lock decides.
    expect(existsSync(resolve(dir, 'native-build/slot-0.owner.json'))).toBe(true);
    expect(liveSlotHolders('native-build', { env, cap: 1 })).toEqual([]);
    const lease = acquireSlotSync('native-build', { env, cap: 1, waitMs: 0, label: 'survivor' });
    expect(lease.slot).toBe(0);
    lease.release();
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 15_000);

test('overlapping holds in one process share its slot until the last ends', async () => {
  const dir = makeDir('exact-slots-overlap-');
  const saved = { held: process.env.EXACT_HELD_SLOTS, dir: process.env.EXACT_SLOTS_DIR };
  try {
    process.env.EXACT_SLOTS_DIR = dir;
    delete process.env.EXACT_HELD_SLOTS;
    const env = { EXACT_SLOTS_DIR: dir };
    const first = await acquireSlot('native-build', { label: 'first', cap: 1 });
    const second = await acquireSlot('native-build', { label: 'second', cap: 1, waitMs: 0 });
    expect([first.inherited, second.inherited]).toEqual([false, true]);
    first.release();
    // The first hold ending leaves the lock, and the token children inherit, to the second.
    expect(liveSlotHolders('native-build', { env, cap: 1 })).toMatchObject([{ label: 'first', pid: process.pid }]);
    expect(process.env.EXACT_HELD_SLOTS).toMatch(/^native-build@[0-9a-f]+$/);
    const other = worker(`
      import { acquireSlotSync } from ${MODULE};
      try { acquireSlotSync('native-build', { cap: 1, waitMs: 0, say: () => {} }); } catch (e) { console.log(e.code); }
    `, { EXACT_SLOTS_DIR: dir });
    await other.exited;
    expect(other.out.trim()).toBe('ESLOT_TIMEOUT');
    second.release();
    expect(liveSlotHolders('native-build', { env, cap: 1 })).toEqual([]);
    expect(process.env.EXACT_HELD_SLOTS).toBeUndefined();
  } finally {
    if (saved.held === undefined) delete process.env.EXACT_HELD_SLOTS; else process.env.EXACT_HELD_SLOTS = saved.held;
    if (saved.dir === undefined) delete process.env.EXACT_SLOTS_DIR; else process.env.EXACT_SLOTS_DIR = saved.dir;
    rmSync(dir, { recursive: true, force: true });
  }
}, 15_000);

test('a child of a holder shares its slot, and a hold through its own env leaves process.env alone', async () => {
  // A comma in the slot directory, which the variable's tokens are separated by.
  const base = makeDir('exact-slots-reentrant-'), dir = resolve(base, 'a,b');
  mkdirSync(dir);
  const saved = { held: process.env.EXACT_HELD_SLOTS, dir: process.env.EXACT_SLOTS_DIR };
  try {
    const other = 'sim-boot@0123456789abcdef';
    process.env.EXACT_HELD_SLOTS = other;
    acquireSlotSync('native-build', { env: { EXACT_SLOTS_DIR: dir }, cap: 1 }).release();
    expect(process.env.EXACT_HELD_SLOTS).toBe(other);
    process.env.EXACT_SLOTS_DIR = dir;
    const lease = acquireSlotSync('native-build', { label: 'parent', cap: 1 });
    expect(process.env.EXACT_HELD_SLOTS.split(',').length).toBe(2);
    const child = worker(`
      import { acquireSlotSync } from ${MODULE};
      const lease = acquireSlotSync('native-build', { label: 'child', cap: 1, waitMs: 0 });
      console.log(JSON.stringify({ inherited: lease.inherited, slot: lease.slot }));
    `, { EXACT_SLOTS_DIR: dir, EXACT_HELD_SLOTS: process.env.EXACT_HELD_SLOTS });
    await child.exited;
    expect(JSON.parse(child.out)).toEqual({ inherited: true, slot: null });
    lease.release();
    expect(process.env.EXACT_HELD_SLOTS).toBe(other);
  } finally {
    if (saved.held === undefined) delete process.env.EXACT_HELD_SLOTS; else process.env.EXACT_HELD_SLOTS = saved.held;
    if (saved.dir === undefined) delete process.env.EXACT_SLOTS_DIR; else process.env.EXACT_SLOTS_DIR = saved.dir;
    rmSync(base, { recursive: true, force: true });
  }
}, 15_000);

test('inspecting a free slot probes with a shared lock, so another probe does not read as a holder', () => {
  const dir = makeDir('exact-slots-probe-');
  try {
    const env = { EXACT_SLOTS_DIR: dir };
    acquireSlotSync('native-build', { env, cap: 1 }).release();
    // Another inspector's probe in progress: a shared lock on the free slot.
    const probing = takeLock(resolve(dir, 'native-build/slot-0.lock'), { waitMs: 0, shared: true });
    try { expect(liveSlotHolders('native-build', { env, cap: 1 })).toEqual([]); } finally { probing(); }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('acquireSlotWith frees the slot before the claim it ends, and only once', async () => {
  const dir = makeDir('exact-slots-with-');
  try {
    const env = { EXACT_SLOTS_DIR: dir };
    const seen = [];
    const release = await acquireSlotWith('native-build', () => seen.push(activeSlotCount('native-build', { env, cap: 1 })), { env, cap: 1 });
    expect(activeSlotCount('native-build', { env, cap: 1 })).toBe(1);
    release();
    release();
    expect(seen).toEqual([0]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a wait ends when its signal aborts', async () => {
  const dir = makeDir('exact-slots-abort-');
  try {
    const holder = worker(`
      import { acquireSlotSync } from ${MODULE};
      acquireSlotSync('sim-boot', { label: 'boot-1', cap: 1 });
      console.log('held');
      setInterval(() => {}, 10_000);
    `, { EXACT_SLOTS_DIR: dir });
    try {
      await holder.until((x) => x.out.includes('held'));
      const ac = new AbortController();
      const result = await acquireSlot('sim-boot', { env: { EXACT_SLOTS_DIR: dir }, cap: 1, signal: ac.signal, say: () => ac.abort('cancelled') }).catch((e) => e);
      expect(result.name).toBe('AbortError');
    } finally { holder.child.kill('SIGKILL'); await holder.exited; }
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 15_000);

test('scaledBuildJobs divides the CPUs among concurrent builds and keeps an explicit CARGO_BUILD_JOBS', () => {
  expect(scaledBuildJobs({ active: 0, cpuCount: 12 })).toBeNull();
  expect(scaledBuildJobs({ active: 1, cpuCount: 12 })).toBeNull();
  expect(scaledBuildJobs({ active: 2, cpuCount: 12 })).toBe(6);
  expect(scaledBuildJobs({ active: 3, cpuCount: 10 })).toBe(3);
  expect(scaledBuildJobs({ active: 8, cpuCount: 4 })).toBe(1);
  expect(applyScaledBuildJobs({ FOO: '1' }, { active: 2, cpuCount: 12 })).toEqual({ env: { FOO: '1', CARGO_BUILD_JOBS: '6' }, jobs: 6 });
  expect(applyScaledBuildJobs({ CARGO_BUILD_JOBS: '9' }, { active: 2, cpuCount: 12 })).toEqual({ env: { CARGO_BUILD_JOBS: '9' }, jobs: 6 });
});

test('withSlotSync frees the slot when its callback throws', () => {
  const dir = makeDir('exact-slots-throw-');
  const env = { EXACT_SLOTS_DIR: dir };
  try {
    expect(() => withSlotSync('sim-boot', { env, cap: 1 }, () => { throw new Error('boom'); })).toThrow('boom');
    expect(activeSlotCount('sim-boot', { env, cap: 1 })).toBe(0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
