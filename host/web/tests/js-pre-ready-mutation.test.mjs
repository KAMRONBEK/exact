import { describe, expect, test } from 'bun:test';
import { appendFileSync, cpSync } from 'node:fs';
import { resolve } from 'node:path';
import { runtimeHarness, webJs } from './js-runtime-harness.mjs';

const { root, dir } = runtimeHarness();
cpSync(webJs('checkpoint.js'), resolve(dir, 'checkpoint.js'));
appendFileSync(resolve(dir, 'navigation.js'), '\nexport const scrollPadding = () => 0;\n');
appendFileSync(resolve(dir, 'focus.js'), '\nexport const offerAll = () => {}, restartAutofocus = () => {};\n');

let next = 0;
async function setup() {
  const own = resolve(root, `web-js-pre-${++next}`);
  cpSync(dir, own, { recursive: true });
  const rt = await import(resolve(own, 'rt.js'));
  const { answers } = await import(resolve(own, 'checkpoint.js'));
  const { queues } = await import(resolve(own, 'schedule.js'));
  const flushReady = () => {
    for (const f of rt.data.q.splice(0)) f();
  };
  return { rt, answers, queues, flushReady };
}

describe('pre-ready mutation sends (#2316)', () => {
  test('newest-wins send queues while source is unready and drains on data.ready', async () => {
    const { rt, flushReady } = await setup();
    const calls = [];
    let ready = false;
    rt.data.answer = (source, args) => {
      if (!ready) return null;
      calls.push([source, ...args]);
      return { v: `ok:${args[0]}` };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const slot = rt.sig(null);
    const save = rt.mut('save', slot, [], 's', 0);

    expect(rt.commit(() => rt.M(save, 'save', ['first']), 'send 1')).toBe(true);
    expect([save.p(), save.f(), calls.length]).toEqual([true, false, 0]);

    expect(rt.commit(() => rt.M(save, 'save', ['second']), 'send 2')).toBe(true);
    expect(save.p()).toBe(true);

    ready = true;
    flushReady();
    expect(calls).toEqual([['save', 'second']]);
    expect([slot(), save.p(), save.f(), save.requests]).toEqual(['ok:second', false, false, 1]);
  });

  test('slot write forgets an unsent newest-wins send, and rollback leaks no callback', async () => {
    const { rt, flushReady } = await setup();
    const calls = [];
    let ready = false;
    rt.data.answer = (source, args) => {
      if (!ready) return null;
      calls.push([source, ...args]);
      return { v: args[0] };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const slot = rt.sig(null);
    const save = rt.mut('save', slot, [], 's', 0);

    expect(rt.commit(() => {
      rt.M(save, 'save', ['rolled']);
      throw new rt.Refusal('boom');
    }, 'refused')).toBe(false);
    expect([save.p(), rt.data.q.length]).toEqual([false, 0]);

    expect(rt.commit(() => rt.M(save, 'save', ['forgotten']), 'send')).toBe(true);
    expect(save.p()).toBe(true);
    expect(rt.commit(() => rt.W(slot, 'manual'), 'override')).toBe(true);
    expect(save.p()).toBe(false);

    ready = true;
    flushReady();
    expect(calls).toEqual([]);
    expect(slot()).toBe('manual');
  });

  test('parallel and queued pre-ready sends preserve order, and module load failure clears pending', async () => {
    const { rt, queues, flushReady } = await setup();
    const calls = [];
    let mode = 'unready';
    rt.data.answer = (source, args) => {
      if (mode === 'unready') return null;
      if (mode === 'fail') throw new Error('module failed to load');
      calls.push([source, ...args]);
      return { v: args[0] };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const pSlot = rt.sig(null);
    const par = rt.mut('par', pSlot, [], 's', 2);
    expect(rt.commit(() => {
      rt.M(par, 'par', ['a']);
      rt.M(par, 'par', ['b']);
    }, 'parallel')).toBe(true);
    expect(par.p()).toBe(true);

    const qSlot = rt.sig(null);
    const q = rt.mut('q', qSlot, [], 's', 1);
    queues([]);
    expect(rt.commit(() => {
      rt.M(q, 'q', ['one']);
      rt.M(q, 'q', ['two']);
    }, 'queued')).toBe(true);
    expect([q.p(), q.unsent.length, q.wait.length]).toEqual([true, 1, 1]);

    mode = 'ready';
    flushReady();
    expect(calls).toEqual([['par', 'a'], ['par', 'b'], ['q', 'one']]);
    expect([pSlot(), par.p(), qSlot(), q.p()]).toEqual(['b', false, 'one', true]);

    const fSlot = rt.sig(null);
    const failMut = rt.mut('failMut', fSlot, [], 's', 0);
    mode = 'unready';
    expect(rt.commit(() => rt.M(failMut, 'failMut', ['x']), 'pre-fail')).toBe(true);
    expect(failMut.p()).toBe(true);
    mode = 'fail';
    flushReady();
    expect([failMut.p(), failMut.f()]).toEqual([false, true]);
    expect(failMut.e()[1]).toContain('module failed to load');
  });

  test('retrying a parallel send passes its own sequence without rewriting m.sends, and a third send while retry 1 is pending gets 3', async () => {
    const { rt, flushReady } = await setup();
    const seen = [];
    const resolvers = new Map();
    let ready = false;
    rt.data.answer = (source, args, _store, _target, mutation, _forced, owner, send) => {
      if (!ready) return null;
      seen.push({ source, arg: args[0], mutation, ownerSends: owner.sends, send });
      return { promise: new Promise(ok => resolvers.set(args[0], ok)) };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const slot = rt.sig(null);
    const par = rt.mut('par', slot, [], 's', 2);
    expect(rt.commit(() => {
      rt.M(par, 'par', ['first']);
      rt.M(par, 'par', ['second']);
    }, 'accept two')).toBe(true);
    expect(par.sends).toBe(2);
    expect(par.unsent.map(e => e.send)).toEqual([1, 2]);

    ready = true;
    flushReady();
    expect(par.p()).toBe(true);
    expect(par.sends).toBe(2);

    // While retry 1's answer is still pending, a third send gets sequence 3.
    expect(rt.commit(() => rt.M(par, 'par', ['third']), 'send third')).toBe(true);
    expect(par.sends).toBe(3);
    expect(seen).toEqual([
      { source: 'par', arg: 'first', mutation: true, ownerSends: 2, send: 1 },
      { source: 'par', arg: 'second', mutation: true, ownerSends: 2, send: 2 },
      { source: 'par', arg: 'third', mutation: true, ownerSends: 3, send: 3 },
    ]);

    resolvers.get('first')('one');
    resolvers.get('second')('two');
    resolvers.get('third')('three');
    await Promise.resolve();
    await Promise.resolve();
    expect([slot(), par.p(), par.f()]).toEqual(['three', false, false]);
  });
});

describe('checkpoint.answers preserves stale/failed baked answers and omits placeholders (#2315)', () => {
  test('omits placeholder rows and marks stale/failed non-placeholder answers open', async () => {
    const { answers } = await setup();
    const baked = { name: 'pieces', source: 'shop', settled: [], value: ['a'], stale: true, failed: [] };
    const ph = { name: 'empty', source: 'slow', settled: [], value: [], placeholder: true };
    const fresh = { name: 'ok', source: 'ok', settled: [], value: 'v' };
      const out = answers([{ r: baked }, { r: ph }, { r: fresh }], [['l', 's'], ['l', 's'], 's'], { shop: [[]], slow: [[]], ok: [[]] });
    expect(JSON.parse(out.answers)).toEqual([
      ['pieces', 'shop', [], ['a']],
      ['ok', 'ok', [], 'v'],
    ]);
    expect(out.open).toEqual([0]);
  });
});
