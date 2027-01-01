// What a page does after a stolen release key was replaced (LLP 1193 D1).
import { expect, test } from 'bun:test';
import {
  memoryCaches,
  memoryStorage,
  T0,
  K2,
  S2,
  S3,
  makeRoot,
  makeRelease,
  bootstrapFor,
  tab,
  stored,
  edit,
  bootHealthy,
} from './delivery-harness.mjs';

const RANGE = 2 ** 40;
const ROOT2 = makeRoot({ version: 2, targets: [K2], timestamp: [S2] });
// A release under root 2, whose release keys are new. `issued_at` follows small sequences only.
const renewed = (seq, extra = {}) =>
  makeRelease({ seq, issuedAt: T0 + 5, targetsKey: K2, tsKey: S2, rootChain: [ROOT2], ...extra });
const thief = (seq, extra = {}) => makeRelease({ seq, issuedAt: T0 + 3, ...extra });

// Boots `seq` twice without a first pixel, and returns what the third launch runs.
async function failTwice(storage, seq) {
  for (const name of ['fail-1', 'fail-2']) {
    const t = tab(storage, name);
    expect((await t.launch()).sequence).toBe(seq);
    await t.unpin();
  }
  return tab(storage, 'fail-3').launch();
}

test('a renewal after a stolen key opens higher sequences, and its release never falls back to the thief', async () => {
  const top = 2 * RANGE - 1;
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(2));
  await bootHealthy(storage, 'tab-1');
  for (const seq of [top + 1, Number.MAX_SAFE_INTEGER]) {
    await expect(t.applySignedBundle(thief(seq))).rejects.toThrow(/root 1 does not open sequence/);
  }
  expect(stored(storage).targetsSeqFloor).toBe(2);
  await t.applySignedBundle(thief(top));
  await bootHealthy(storage, 'tab-2');
  expect(stored(storage).stable).toBe(true);

  // The timestamp key signs the same number, so its floor has to start again with the new key.
  expect((await t.applySignedBundle(renewed(top + 1, { tsSeq: 1 }))).sequence).toBe(top + 1);
  expect(stored(storage).fallback).toBe(null);
  expect((await failTwice(storage, top + 1)).kind).toBe('embedded');
  await expect(t.applySignedBundle(thief(top))).rejects.toThrow(/targets/);

  const clean = memoryStorage();
  expect((await tab(clean, 'tab-1').applySignedBundle(renewed(top + 1))).sequence).toBe(top + 1);
});

test('a fallback of another range that an older client stored is dropped', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(2 * RANGE - 1));
  await bootHealthy(storage, 'tab-1');
  const before = stored(storage);
  await t.applySignedBundle(renewed(2 * RANGE));
  edit(storage, (st) => {
    st.fallback = before.active;
    st.releases = { ...before.releases, ...st.releases };
    st.blobs = { ...before.blobs, ...st.blobs };
  });
  expect((await failTwice(storage, 2 * RANGE)).kind).toBe('embedded');
});

test('a recovery release starts without a fallback when only the range leaves none', async () => {
  const both = { min_read: 1, max_read: 2, writes: 1 };
  const migrate = { min_read: 1, max_read: 2, writes: 2 };
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(2 * RANGE - 1, { schema: both }));
  await bootHealthy(storage, 'tab-1');
  await t.applySignedBundle(renewed(2 * RANGE, { schema: migrate }));
  expect(stored(storage).fallback).toBe(null);
  expect((await tab(storage, 'tab-2').launch()).sequence).toBe(2 * RANGE);
  expect(stored(storage).persistedSchema).toBe(2);
});

const KEEP = { min_read: 1, max_read: 2, writes: 1 };
const MIGRATE = { min_read: 1, max_read: 2, writes: 2 };
const ROOT3 = makeRoot({ version: 3, targets: [S3], timestamp: [S3] });

test('the same bytes signed again under the next root are another release', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  const payloads = { 'app.html': '<h1>good</h1>' };
  await t.applySignedBundle(thief(3));
  await bootHealthy(storage, 'tab-1');
  await t.applySignedBundle(thief(4, { payloads, schema: KEEP }));
  const open = tab(storage, 'tab-2');
  await open.launch();
  await open.markFirstPixel(1_000);
  expect(stored(storage).fallback.sequence).toBe(3);

  // The attempt of the open page belongs to the old release, and no older release stays behind it.
  await t.applySignedBundle(renewed(2 * RANGE, { payloads, schema: KEEP }));
  expect(stored(storage).active.sequence).toBe(2 * RANGE);
  expect(stored(storage).fallback).toBe(null);
  expect(await open.markHealthy(31_000)).toBe(false);
  await expect(open.reportUnhealthy('broken', 2_000)).rejects.toThrow(/stale boot attempt/);
  expect(stored(storage).quarantined).toEqual({});
  expect((await failTwice(storage, 2 * RANGE)).kind).toBe('embedded');

  // The failure binds these bytes in this range alone.
  await expect(t.applySignedBundle(renewed(2 * RANGE + 1, { payloads, schema: KEEP }))).rejects.toThrow(/quarantined/);
  const third = { payloads, schema: KEEP, targetsKey: S3, tsKey: S3, rootChain: [ROOT2, ROOT3] };
  expect((await t.applySignedBundle(renewed(3 * RANGE, third))).sequence).toBe(3 * RANGE);
  expect((await tab(storage, 'tab-3').launch()).sequence).toBe(3 * RANGE);
});

test('the failures of a sequence do not count for the same bytes in a later range', async () => {
  const payloads = { 'app.html': '<h1>good</h1>' };
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(4, { payloads }));
  await tab(storage, 'fail-1').launch();
  await tab(storage, 'fail-2').launch();
  expect(stored(storage).abnormal).toBe(1);
  await t.applySignedBundle(renewed(2 * RANGE, { payloads }));
  // The launch of the open page does not count either.
  expect(stored(storage).abnormal).toBe(0);
  expect(stored(storage).pending).toBe(null);
  const next = tab(storage, 'tab-1');
  expect((await next.launch()).sequence).toBe(2 * RANGE);
  await next.markFirstPixel(1_000);
  await next.markHealthy(31_000);
  const third = { payloads, targetsKey: S3, tsKey: S3, rootChain: [ROOT2, ROOT3] };
  await t.applySignedBundle(renewed(3 * RANGE, third));
  expect(stored(storage).stable).toBe(true);
});

test('a release that failed without a recovery starts with no failures in a later range', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(4, { schema: KEEP }));
  await bootHealthy(storage, 'tab-1');
  const payloads = { 'app.html': '<h1>good</h1>' };
  await t.applySignedBundle(renewed(2 * RANGE, { payloads, schema: MIGRATE }));
  for (const name of ['fail-1', 'fail-2', 'fail-3']) await tab(storage, name).launch();
  expect(stored(storage).active.failed).toBe(true);
  const third = { payloads, schema: MIGRATE, targetsKey: S3, tsKey: S3, rootChain: [ROOT2, ROOT3] };
  await t.applySignedBundle(renewed(3 * RANGE, third));
  expect(stored(storage).active.failed).toBe(undefined);
});

test('failures count on within a range', async () => {
  const payloads = { 'app.html': '<h1>bad</h1>' };
  const storage = memoryStorage();
  await tab(storage, 'tab-u').applySignedBundle(thief(4, { payloads }));
  await tab(storage, 'fail-1').launch();
  await tab(storage, 'fail-2').launch();
  await tab(storage, 'tab-v', { hasBootLease: () => false }).applySignedBundle(thief(5, { payloads }));
  expect((await tab(storage, 'tab-1').launch()).kind).toBe('embedded');
});

test('bytes that an older client quarantined can be signed again under the next root', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  const payloads = { 'app.html': '<h1>good</h1>' };
  await t.applySignedBundle(thief(4, { payloads }));
  await failTwice(storage, 4);
  edit(storage, (st) => {
    for (const sha of Object.keys(st.quarantined)) st.quarantined[sha] = 'abnormal-exits';
  });
  await expect(t.applySignedBundle(thief(5, { payloads }))).rejects.toThrow(/quarantined/);
  expect((await t.applySignedBundle(renewed(2 * RANGE, { payloads }))).sequence).toBe(2 * RANGE);
});

test('the same bytes that have yet to migrate start without the fallback that their range drops', async () => {
  const storage = memoryStorage();
  const bundle = { payloads: { 'app.html': '<h1>good</h1>' }, schema: MIGRATE };
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(3, { schema: KEEP }));
  await bootHealthy(storage, 'tab-1');
  await t.applySignedBundle(thief(4, bundle));
  await t.applySignedBundle(renewed(2 * RANGE, bundle));
  expect((await tab(storage, 'tab-2').launch()).sequence).toBe(2 * RANGE);
  expect(stored(storage).persistedSchema).toBe(2);
});

test('a release whose fallback is missing does not migrate unless staging let it go without one', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(makeRelease({ seq: 2, schema: KEEP }));
  await bootHealthy(storage, 'tab-1');
  await t.applySignedBundle(makeRelease({ seq: 3, schema: MIGRATE }));
  edit(storage, (st) => {
    st.fallback = null;
  });
  expect((await tab(storage, 'tab-2').launch()).kind).toBe('embedded');
  expect(stored(storage).persistedSchema).toBe(1);
});

test('a lost blob of an older range does not lock the recovery release out', async () => {
  globalThis.caches = memoryCaches();
  try {
    const storage = memoryStorage();
    const t = tab(storage, 'tab-u', { hasBootLease: () => false });
    await t.applySignedBundle(thief(3, { schema: KEEP }));
    await bootHealthy(storage, 'tab-1');
    await t.applySignedBundle(thief(4, { schema: MIGRATE }));
    await bootHealthy(storage, 'tab-2');
    globalThis.caches = memoryCaches();
    const evicted = tab(storage, 'tab-3');
    await expect(evicted.launch()).rejects.toThrow(/lost its cached blobs/);
    await evicted.applySignedBundle(renewed(2 * RANGE, { schema: MIGRATE }));
    expect((await evicted.launch()).sequence).toBe(2 * RANGE);

    // Nor does it before the data is migrated, which the embedded build could not follow.
    const before = memoryStorage();
    await tab(before, 'tab-u', { hasBootLease: () => false }).applySignedBundle(thief(3, { schema: KEEP }));
    await bootHealthy(before, 'tab-1');
    globalThis.caches = memoryCaches();
    await tab(before, 'tab-2').applySignedBundle(renewed(2 * RANGE, { schema: MIGRATE }));
    expect(stored(before).active.sequence).toBe(2 * RANGE);
  } finally {
    delete globalThis.caches;
  }
});

test('a recovery release that lost its blobs before it was healthy gives way to its fix', async () => {
  globalThis.caches = memoryCaches();
  try {
    for (const migrated of [true, false]) {
      const storage = memoryStorage();
      const t = tab(storage, 'tab-u', { hasBootLease: () => false });
      await t.applySignedBundle(thief(4, { schema: KEEP }));
      await bootHealthy(storage, 'tab-1');
      await t.applySignedBundle(renewed(2 * RANGE, { schema: MIGRATE }));
      if (migrated) await tab(storage, 'fail-1').launch();
      globalThis.caches = memoryCaches();
      const evicted = tab(storage, 'tab-2');
      const fix = () => evicted.applySignedBundle(renewed(2 * RANGE + 1, { schema: MIGRATE }));
      if (migrated) {
        await expect(evicted.launch()).rejects.toThrow(/lost its cached blobs/);
        await fix();
        expect((await evicted.launch()).sequence).toBe(2 * RANGE + 1);
      } else {
        // The embedded build still reads the data, so a page runs without the fix.
        await expect(fix()).rejects.toThrow(/install intact recovery/);
        expect((await evicted.launch()).kind).toBe('embedded');
      }
    }
  } finally {
    delete globalThis.caches;
  }
});

test('a release that never became healthy is no reason to go without a recovery', async () => {
  const storage = memoryStorage();
  const t = tab(storage, 'tab-u', { hasBootLease: () => false });
  await t.applySignedBundle(thief(4, { schema: KEEP }));
  await expect(t.applySignedBundle(renewed(2 * RANGE, { schema: MIGRATE }))).rejects.toThrow(/install intact recovery/);
  expect((await failTwice(storage, 4)).kind).toBe('embedded');
  // One that the embedded build can follow installs, as on a clean client.
  await t.applySignedBundle(renewed(2 * RANGE + 1));
  expect(stored(storage).active.sequence).toBe(2 * RANGE + 1);
});

test('a release that fails without a recovery gives way in its third launch', async () => {
  for (const [seq, extra] of [
    [2 * RANGE + 1, {}],
    [3 * RANGE, { targetsKey: S3, tsKey: S3, rootChain: [ROOT2, ROOT3] }],
  ]) {
    const storage = memoryStorage();
    const t = tab(storage, 'tab-u', { hasBootLease: () => false });
    await t.applySignedBundle(thief(4, { schema: KEEP }));
    await bootHealthy(storage, 'tab-1');
    await t.applySignedBundle(renewed(2 * RANGE, { schema: MIGRATE }));
    // The data is migrated, so the embedded build cannot take over.
    for (const name of ['fail-1', 'fail-2', 'fail-3']) {
      const failing = tab(storage, name);
      expect((await failing.launch()).sequence).toBe(2 * RANGE);
      const taken = t.applySignedBundle(renewed(seq, { schema: MIGRATE, ...extra }));
      if (name === 'fail-3') expect((await taken).sequence).toBe(seq);
      else await expect(taken).rejects.toThrow(/install intact recovery/);
      await failing.unpin();
    }
    expect((await tab(storage, 'tab-2').launch()).sequence).toBe(seq);
  }
});

test('an embedded floor above the range of its root keeps its stream open', async () => {
  const date = 20_270_101_120_000;
  const bootstrap = bootstrapFor({ targets_seq_floor: date });
  const storage = memoryStorage();
  const t = tab(storage, 'tab-1', { bootstrap });
  expect((await t.applySignedBundle(thief(date + 1))).sequence).toBe(date + 1);
  await expect(t.applySignedBundle(thief(19 * RANGE))).rejects.toThrow(/does not open/);
  // The floor that a key raised in the store opens nothing.
  const raised = memoryStorage();
  await tab(raised, 'tab-1').applySignedBundle(thief(2));
  edit(raised, (st) => {
    st.targetsSeqFloor = date;
  });
  await expect(tab(raised, 'tab-1').applySignedBundle(thief(date + 1))).rejects.toThrow(/does not open/);
});
