import { expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  checkpointFaults,
  decodeSourceValue,
  faultOp,
  faultSpecOf,
  faultsJson,
  matchFault,
  parseFaults,
  takeSourceAnswer,
  takeSourceFault,
} from '../host/web/faults.js';
import { stageRuntime } from '../host/web/tests/stand-ins.mjs';
import { hostFixtureFile } from '../host/web/tests/glue-fixture.mjs';

const ROOT = resolve(import.meta.dir, '..');

test('relative /path fetch faults match location.origin and render.invalid checkpoints (#2317)', () => {
  const prevLocation = globalThis.location;
  const prevFaults = globalThis.__exactFaults;
  try {
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.location = { origin: 'https://tenant.example', href: 'https://tenant.example/' };
    expect(faultOp({ fail: '/api/items' }).error).toBeUndefined();
    expect(matchFault('https://tenant.example/api/items?p=1')).toBeTruthy();
    expect(matchFault('https://other.example/api/items')).toBeFalsy();
    expect(checkpointFaults({ urls: [['https://tenant.example/api/items'], ['http://render.invalid/api/items'], ['https://other.example/api/items']] })).toEqual([0, 1]);
  } finally {
    globalThis.location = prevLocation;
    globalThis.__exactFaults = prevFaults;
  }
});

test('answer source decodes typed records with optional defaults, round-trips TSV with zero failureHits, and invalidates checkpoints (#2322)', () => {
  const prevFaults = globalThis.__exactFaults;
  const prevTypes = globalThis.__exactSourceTypes;
  try {
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.__exactSourceTypes = {
      pairing: [[], { phase: 's', code: ['?', 's'] }],
      loadOrders: [[], { rows: ['[', { id: 'n' }], hasMore: 'b' }],
      maybeCount: [[], ['?', 'n']],
    };
    expect(decodeSourceValue({ phase: 'idle' }, globalThis.__exactSourceTypes.pairing[1])).toEqual(['idle', null]);
    expect(decodeSourceValue({ phase: 'code', code: '123456' }, globalThis.__exactSourceTypes.pairing[1])).toEqual(['code', '123456']);
    expect(() => decodeSourceValue({ phase: 'idle', extra: 1 }, globalThis.__exactSourceTypes.pairing[1])).toThrow(/not in the shape/);
    expect(() => decodeSourceValue({}, globalThis.__exactSourceTypes.pairing[1])).toThrow(/`phase` is missing/);

    expect(faultOp({ answerSource: 'missing', value: {} }).error).toContain('no source `missing`');
    expect(faultOp({ answerSource: 'pairing', value: { wrong: true } }).error).toContain('not in the shape');

    expect(faultOp({ answerSource: 'pairing', value: { phase: 'idle' } }).error).toBeUndefined();
    expect(faultOp({ answerSource: 'maybeCount', value: null }).error).toBeUndefined();
    expect(takeSourceFault('pairing')).toBeNull();
    expect(takeSourceAnswer('pairing')).toEqual({ value: ['idle', null] });
    expect(takeSourceAnswer('maybeCount')).toEqual({ value: null });

    const table = faultsJson();
    expect(table.find(f => f.prefix === 'pairing').failureHits).toBe(0);
    expect(table.find(f => f.prefix === 'pairing').hits).toBe(1);
    const roundTripped = parseFaults(faultSpecOf(table));
    expect(roundTripped.find(f => f.prefix === 'pairing')).toMatchObject({
      family: 'source',
      prefix: 'pairing',
      hasAnswer: true,
      answer: { phase: 'idle' },
      hits: 1,
      failureHits: 0,
      armed: true,
    });
    expect(roundTripped.find(f => f.prefix === 'maybeCount')).toMatchObject({
      family: 'source',
      prefix: 'maybeCount',
      hasAnswer: true,
      answer: null,
      failureHits: 0,
    });

    expect(checkpointFaults({ urls: [], answers: [['p', 'pairing', [], ['live', null]], ['o', 'other', [], 1]] })).toEqual([0]);
  } finally {
    globalThis.__exactFaults = prevFaults;
    globalThis.__exactSourceTypes = prevTypes;
  }
});

test('web-js resources and mutations settle from answer source without calling data.answer (#2322)', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-answer-source-rt-'));
  const REAL = ['rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js', 'strings.js', 'held.js', 'font-family.js', 'observers.js', 'grid.js', 'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js', 'shape.js', 'persist.js', 'store.js'];
  stageRuntime(dir, REAL);
  writeFileSync(resolve(dir, 'faults.js'), hostFixtureFile(resolve(ROOT, 'host/web/faults.js')));
  const prevFaults = globalThis.__exactFaults;
  const prevTypes = globalThis.__exactSourceTypes;
  try {
    const { sig, commit, res, mut, data, sourceChanged } = await import(pathToFileURL(resolve(dir, 'rt.js')).href);
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.__exactSourceTypes = {
      loadOrders: [[], { rows: ['[', 's'], hasMore: 'b' }],
      saveOrder: [[], { ok: 'b' }],
    };
    let calls = 0;
    data.answer = () => { calls++; return { v: [['live'], true] }; };
    expect(faultOp({ answerSource: 'loadOrders', value: { rows: [], hasMore: false } }).error).toBeUndefined();
    expect(faultOp({ answerSource: 'saveOrder', value: { ok: true } }).error).toBeUndefined();

    const orders = res('orders', 'loadOrders', () => [], undefined, undefined, '{[sb}', undefined);
    expect(orders()).toEqual([[], false]);
    expect(orders.f()).toBe(false);
    expect(calls).toBe(0);

    // Mid-test answer source update + sourceChanged immediately refreshes the resource.
    expect(faultOp({ answerSource: 'loadOrders', value: { rows: ['a'], hasMore: true } }).error).toBeUndefined();
    commit(() => { sourceChanged(orders.r, 'answer source'); }, 'answer source');
    expect(orders()).toEqual([['a'], true]);
    expect(calls).toBe(0);

    // Mutation settles from answer source too.
    const slot = sig(null);
    const saved = mut('saved', slot, [], '{b}', 0);
    commit(() => { saved.send('saveOrder', [], []); }, 'save');
    expect(slot()).toEqual([true]);
    expect(saved.f()).toBe(false);
    expect(calls).toBe(0);
  } finally {
    globalThis.__exactFaults = prevFaults;
    globalThis.__exactSourceTypes = prevTypes;
    rmSync(dir, { recursive: true, force: true });
  }
});

test('web-js answer source intercepts reserved sources like exactTime before data.reserved (#2571)', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-answer-reserved-rt-'));
  const REAL = ['rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js', 'strings.js', 'held.js', 'font-family.js', 'observers.js', 'grid.js', 'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js', 'shape.js', 'persist.js', 'store.js'];
  stageRuntime(dir, REAL);
  writeFileSync(resolve(dir, 'faults.js'), hostFixtureFile(resolve(ROOT, 'host/web/faults.js')));
  const prevFaults = globalThis.__exactFaults;
  const prevTypes = globalThis.__exactSourceTypes;
  try {
    const { commit, res, data, sourceChanged } = await import(pathToFileURL(resolve(dir, 'rt.js')).href);
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.__exactSourceTypes = {
      exactTime: [[], { epochAtZero: 'n', utcOffset: 'n', seed: 'n' }],
    };
    let reservedCalls = 0;
    data.reserved = { exactTime: () => { reservedCalls++; return [999999, -480, 42]; } };

    expect(faultOp({ answerSource: 'exactTime', value: { epochAtZero: 1000, utcOffset: 0, seed: 0 } }).error).toBeUndefined();
    const now = res('now', 'exactTime', () => [], undefined, undefined, '{nnn}', undefined);
    expect(now()).toEqual([1000, 0, 0]);
    expect(now.f()).toBe(false);
    expect(reservedCalls).toBe(0);

    // Mid-test answer source updates reserved resources too.
    expect(faultOp({ answerSource: 'exactTime', value: { epochAtZero: 2500, utcOffset: 60, seed: 7 } }).error).toBeUndefined();
    commit(() => { sourceChanged(now.r, 'answer source'); }, 'answer source');
    expect(now()).toEqual([2500, 60, 7]);
    expect(reservedCalls).toBe(0);
  } finally {
    globalThis.__exactFaults = prevFaults;
    globalThis.__exactSourceTypes = prevTypes;
    rmSync(dir, { recursive: true, force: true });
  }
});

test('leading launch lines do not advance testMutationClock before the first delivered step (#2571)', async () => {
  const { spawnSync } = await import('node:child_process');
  const { fileURLToPath } = await import('node:url');
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-leading-mut-clock-'));
  const script = resolve(dir, 'check.mjs');
  writeFileSync(resolve(dir, 'app.contract'), 'component App\n  view\n    button "Press" testId="p"\n');
  writeFileSync(
    resolve(dir, 'app.test.contract'),
    'test "leading answer does not tick boot mutation"\n  answer source exactTime with {"epochAtZero": 1000}\n  tap "p"\n  clock settle\n  tap "p"\n',
  );
  writeFileSync(
    script,
    `
    import assert from 'node:assert/strict';
    import { mock } from 'bun:test';
    import * as agent from ${JSON.stringify(fileURLToPath(new URL('./agent.mjs', import.meta.url)))};
    let now = 0, requests = 1;
    const tapTimes = [];
    mock.module(${JSON.stringify(fileURLToPath(new URL('./agent.mjs', import.meta.url)))}, () => ({
      ...agent,
      open: async () => ({
        host: 'web',
        session: 'main',
        get now() { return now; },
        set now(v) { now = v; },
        op: async () => ({ clock: now, lines: [] }),
        tap: async () => { tapTimes.push(now); if (tapTimes.length === 1) requests++; return { tapped: 1 }; },
        clock: async (spec) => {
          if (typeof spec === 'string' && spec.startsWith('+')) now += Number(spec.slice(1));
          return { clock: now, settled: true };
        },
        state: async () => ({ mutationRequests: requests, slots: {}, pending: [], failed: {} }),
        logs: async () => ({ lines: [] }),
        close: async () => {},
      }),
    }));
    const { runTests } = await import(${JSON.stringify(fileURLToPath(new URL('./agent-test.mjs', import.meta.url)))});
    const r = await runTests({ host: 'web', app: ${JSON.stringify(dir)}, file: ${JSON.stringify(resolve(dir, 'app.test.contract'))} });
    assert.equal(r.failed, 0, JSON.stringify(r));
    assert.deepEqual(tapTimes, [0, 2]);
    console.log('ok');
  `,
  );
  try {
    const r = spawnSync(process.execPath, [script], { encoding: 'utf8', timeout: 30000 });
    expect(r.status, r.stdout + r.stderr).toBe(0);
    expect(r.stdout).toContain('ok');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
