// Unit tests for web carrier/service edge cases: timer cleanup & >24.8-day chunking,
// dropped-call guard on service work, asset fetch AbortController cancellation, and OPFS
// writable abort on write error (LLP 1279 step 5).
import { expect, test } from 'bun:test';
import { start } from '../carrier.mjs';
import { Writer, createOpfsStore } from '../services.mjs';

function makeFakeLibrary(onTurn, policy = '') {
  const memory = new WebAssembly.Memory({ initial: 4 });
  let bump = 1024;

  const alloc = (len) => {
    bump = Math.ceil(bump / 8) * 8;
    const ptr = bump;
    bump += Math.max(8, len);
    return ptr;
  };

  // Build static exports: one source `run` (`[[1, "run", ""]]`).
  const expWriter = new Writer();
  expWriter.list(1);
  expWriter.list(3);
  expWriter.number(1);
  expWriter.text('run');
  expWriter.text(policy);
  const expBytes = expWriter.buf.subarray(0, expWriter.length);
  const expPtr = alloc(expBytes.length);
  new Uint8Array(memory.buffer, expPtr, expBytes.length).set(expBytes);

  const tablePtr = alloc(44);
  const dv = new DataView(memory.buffer);
  dv.setUint32(tablePtr + 0, 1, true); // VERSION
  dv.setUint32(tablePtr + 4, 44, true); // LIBRARY_SIZE
  dv.setUint32(tablePtr + 8, expPtr, true);
  dv.setUint32(tablePtr + 12, expBytes.length, true);
  dv.setUint32(tablePtr + 16, 0, true);
  dv.setUint32(tablePtr + 20, 0, true);

  let turnIdx = 0;

  return {
    instantiate() {
      return {
        exports: {
          memory,
          exact_library: () => tablePtr,
          exact_reserve: (len) => alloc(len),
          exact_open: () => 1,
          exact_release: () => {},
          exact_close: () => {},
          exact_turn: (_app, eventsPtr, workPtr) => {
            const mem = new Uint8Array(memory.buffer);
            const view = new DataView(memory.buffer);
            const recPtr = view.getUint32(eventsPtr, true);
            const recLen = view.getUint32(eventsPtr + 4, true);
            const eventBytes = mem.slice(recPtr, recPtr + recLen);
            const w = new Writer();
            const outViews = [];
            onTurn(turnIdx++, eventBytes, w, outViews);
            if (w.length > 0) {
              const outPtr = alloc(w.length);
              new Uint8Array(memory.buffer, outPtr, w.length).set(w.buf.subarray(0, w.length));
              let viewsPtr = 0;
              if (outViews.length > 0) {
                viewsPtr = alloc(outViews.length * 16);
                const vdv = new DataView(memory.buffer);
                for (let i = 0; i < outViews.length; i++) {
                  const vb = outViews[i];
                  const bp = alloc(vb.byteLength);
                  new Uint8Array(memory.buffer, bp, vb.byteLength).set(vb);
                  const off = viewsPtr + i * 16;
                  vdv.setBigUint64(off, 0n, true);
                  vdv.setUint32(off + 8, bp, true);
                  vdv.setUint32(off + 12, vb.byteLength, true);
                }
              }
              const outView = new DataView(memory.buffer);
              outView.setUint32(workPtr + 0, outPtr, true);
              outView.setUint32(workPtr + 4, w.length, true);
              outView.setUint32(workPtr + 8, viewsPtr, true);
              outView.setUint32(workPtr + 12, outViews.length, true);
            }
            return 0;
          },
        },
      };
    },
  };
}

function encodeUnitArgs() {
  const w = new Writer();
  w.list(0);
  return w.buf.subarray(0, w.length).slice();
}

test('web timers clean up fired timers and chunk delays beyond 2^31-1 ms without overflowing', async () => {
  const seenDelays = [];
  let activeHandles = 0;
  const origSet = globalThis.setTimeout;
  const origClear = globalThis.clearTimeout;
  const handles = new Set();
  globalThis.setTimeout = (fn, delay, ...rest) => {
    seenDelays.push(delay);
    let h;
    h = origSet(() => {
      handles.delete(h);
      activeHandles = handles.size;
      fn();
    }, delay, ...rest);
    handles.add(h);
    activeHandles = handles.size;
    return h;
  };
  globalThis.clearTimeout = (h) => {
    if (handles.delete(h)) activeHandles = handles.size;
    return origClear(h);
  };

  let firedLong = false;
  let firedShortCount = 0;
  let clearedOnCloseBefore = 0;
  try {
    const mod = makeFakeLibrary((turn, _ev, w) => {
      if (turn === 0) {
        // Arm 3 short timers (1 ms) + 1 long timer (~28.9 days > 0x7fffffff ms).
        w.list(4);
        for (let id = 1; id <= 3; id++) {
          w.list(5);
          w.number(20); // WORK_TIMER_SET
          w.number(1); // call 1
          w.number(id);
          w.number(0);
          w.number(1_000_000); // 1 ms
        }
        w.list(5);
        w.number(20); // WORK_TIMER_SET
        w.number(1); // call 1
        w.number(99);
        w.number(2_500_000); // ~28.9 days
        w.number(0);
      } else {
        // Count how many turns arrived from timer firings (check if timer 99 fired early).
        firedShortCount++;
        if (firedShortCount >= 4) firedLong = true;
      }
    });

    const carrier = start(mod, { send() {}, stop() {} });
    const p = carrier.ask('run', encodeUnitArgs());
    p.catch(() => {});
    await new Promise((r) => origSet(r, 40));

    expect(firedLong).toBe(false);
    for (const d of seenDelays) {
      expect(d).toBeLessThanOrEqual(0x7fffffff);
    }
    // Only the single long timer (99) should still be active after the 3 short timers fired.
    clearedOnCloseBefore = activeHandles;
    expect(clearedOnCloseBefore).toBe(1);
    carrier.close();
    expect(activeHandles).toBe(0);
  } finally {
    globalThis.setTimeout = origSet;
    globalThis.clearTimeout = origClear;
  }
});

test('web carrier aborts in-flight FILE_ASSET fetch on drop/close and skips work for dropped calls', async () => {
  const origFetch = globalThis.fetch;
  const fetchCalls = [];
  globalThis.fetch = (url, init) => {
    fetchCalls.push({ url: String(url), signal: init?.signal });
    return new Promise(() => {}); // stays pending until aborted
  };

  try {
    // 1. In-flight FILE_ASSET fetch receives an AbortSignal that is aborted when the call drops.
    const mod1 = makeFakeLibrary((turn, _ev, w) => {
      if (turn === 0) {
        w.list(1);
        w.list(7);
        w.number(25); // WORK_FILE
        w.number(1); // call 1
        w.number(1); // request 1
        w.number(2); // FILE_ASSET
        w.text('hello.txt');
        w.none();
        w.unit();
      }
    });
    const c1 = start(mod1, { send() {}, stop() {}, assetBase: 'https://example.test/' });
    const p1 = c1.ask('run', encodeUnitArgs());
    p1.catch(() => {});
    await new Promise((r) => setTimeout(r, 10));
    expect(fetchCalls.length).toBe(1);
    expect(fetchCalls[0].signal).toBeDefined();
    expect(fetchCalls[0].signal.aborted).toBe(false);
    c1.drop(p1.id);
    await new Promise((r) => setTimeout(r, 10));
    expect(fetchCalls[0].signal.aborted).toBe(true);
    c1.close();

    // 2. Call dropped before its turn emits WORK_FILE must not start a new fetch at all.
    fetchCalls.length = 0;
    const mod2 = makeFakeLibrary((turn, _ev, w) => {
      if (turn === 0) {
        w.list(1);
        w.list(7);
        w.number(25); // WORK_FILE
        w.number(1); // call 1 (already dropped in same batch!)
        w.number(1);
        w.number(2); // FILE_ASSET
        w.text('dropped.txt');
        w.none();
        w.unit();
      }
    });
    const c2 = start(mod2, { send() {}, stop() {}, assetBase: 'https://example.test/' });
    const p2 = c2.ask('run', encodeUnitArgs());
    p2.catch(() => {});
    c2.drop(p2.id);
    await new Promise((r) => setTimeout(r, 10));
    expect(fetchCalls.length).toBe(0);
    c2.close();
  } finally {
    globalThis.fetch = origFetch;
  }
});

test('createOpfsStore.write aborts writable stream when write fails', async () => {
  const origNav = globalThis.navigator;
  let aborted = false;
  const fakeStorage = {
    async getDirectory() {
      return {
        async getDirectoryHandle() {
          return this;
        },
        async getFileHandle() {
          return {
            async createWritable() {
              return {
                async write() {
                  throw new Error('disk full');
                },
                async close() {},
                async abort() {
                  aborted = true;
                },
              };
            },
          };
        },
      };
    },
  };
  Object.defineProperty(globalThis, 'navigator', {
    value: { storage: fakeStorage },
    configurable: true,
  });
  try {
    const store = createOpfsStore();
    await expect(store.write('notes/a.txt', new Uint8Array([1, 2, 3]))).rejects.toThrow('disk full');
    expect(aborted).toBe(true);
  } finally {
    Object.defineProperty(globalThis, 'navigator', {
      value: origNav,
      configurable: true,
    });
  }
});

test('web carrier dispatches parallel package calls, package events, refuses platform_main, and filters refresh', async () => {
  const pkgCalls = [];
  const unsubscribed = [];
  const refreshed = [];
  let pushEvent = null;

  let repliesSeen = 0;
  let gotEvent = false;
  const mod = makeFakeLibrary((turn, evBytes, w, outViews) => {
    if (turn === 0) {
      // Emit: 2 parallel PACKAGE_CALLs, 1 PACKAGE_SUBSCRIBE, 1 PLATFORM_MAIN (refused on web),
      // and 2 REFRESH records (one with owned + foreign source, one empty = refresh_all).
      outViews.push(new Uint8Array([1, 2, 3, 4]));
      w.list(6);
      // 1. PACKAGE_CALL req 1
      w.list(7); w.number(60); w.number(1); w.number(1); w.text('@exact/device'); w.text('getInfo'); w.list(0); w.list(0);
      // 2. PACKAGE_CALL req 2
      w.list(7); w.number(60); w.number(1); w.number(2); w.text('@exact/device'); w.text('getNetwork'); w.list(0); w.list(0);
      // 3. PACKAGE_SUBSCRIBE sub 10
      w.list(7); w.number(61); w.number(1); w.number(10); w.text('@exact/device'); w.text('networkChanges'); w.list(0); w.list(0);
      // 4. PLATFORM_MAIN req 3 (must be refused on web with E_UNSUPPORTED)
      w.list(4); w.number(63); w.number(1); w.number(3); w.number(0);
      // 5. REFRESH ["run", "other_lib_source"] -> must filter to ["run"]
      w.list(2); w.number(69); w.list(2); w.text('run'); w.text('other_lib_source');
      // 6. REFRESH [] -> must expand to owned ["run"]
      w.list(2); w.number(69); w.list(0);
    } else {
      repliesSeen++;
      if (gotEvent) {
        w.list(2);
        w.list(2); w.number(62); w.number(10); // PACKAGE_UNSUBSCRIBE
        w.list(3); w.number(1); w.number(1); w.text('done'); // ANSWER
      }
    }
  });

  const carrier = start(mod, {
    send() {},
    stop() {},
    onRefresh(names) {
      refreshed.push(names);
    },
    packageCall(token, req, replies) {
      pkgCalls.push(`${req.pkg}.${req.operation}`);
      const w = new Writer();
      w.text(`ok:${req.operation}`);
      replies.giveService(token, 60, {
        ok: true,
        value: w.buf.subarray(0, w.length).slice(),
        views: [],
      });
    },
    packageSubscribe(opening, subId, req, replies) {
      pkgCalls.push(`sub:${req.pkg}.${req.event}`);
      pushEvent = (payload) =>
        replies.pushPackageEvent(opening, { subId, kind: 1, payload, views: [] });
    },
    packageUnsubscribe(_opening, subId) {
      unsubscribed.push(subId);
    },
  });

  const p = carrier.ask('run', encodeUnitArgs());
  await new Promise((r) => setTimeout(r, 20));
  expect(pkgCalls).toEqual([
    '@exact/device.getInfo',
    '@exact/device.getNetwork',
    'sub:@exact/device.networkChanges',
  ]);
  expect(refreshed).toEqual([['run'], ['run']]);
  expect(repliesSeen).toBeGreaterThanOrEqual(1);

  gotEvent = true;
  const ew = new Writer();
  ew.number(7);
  pushEvent(ew.buf.subarray(0, ew.length).slice());

  const ans = await p;
  expect(ans).toBeInstanceOf(Uint8Array);
  expect(unsubscribed).toEqual([10]);
  carrier.close();
});

test('web carrier delivers every-value streams with demand credits', async () => {
  const demands = [];
  let stage = 0;

  const mod = makeFakeLibrary((turn, evBytes, w) => {
    if (turn === 0) {
      // Open EVERY stream with capacity 2, emit 2 values, then wait for STREAM_DEMAND.
      w.list(3);
      w.list(4); w.number(64); w.number(1); w.number(2); w.number(2); // STREAM_OPEN(EVERY, cap=2)
      w.list(3); w.number(65); w.number(1); w.number(10); // STREAM_EMIT(10)
      w.list(3); w.number(65); w.number(1); w.number(20); // STREAM_EMIT(20)
      stage = 1;
    } else if (stage === 1) {
      // Receive EVENT_STREAM_DEMAND (63) and emit final item + STREAM_END (68).
      demands.push(evBytes.length);
      w.list(2);
      w.list(3); w.number(65); w.number(1); w.number(30);
      w.list(2); w.number(68); w.number(1);
      stage = 2;
    }
  });

  const carrier = start(mod, { send() {}, stop() {} });
  const stream = await carrier.ask('run', encodeUnitArgs());
  expect(stream.__exactStream).toBe(true);
  expect(stream.isLatest).toBe(false);
  const reader = stream.readable.getReader();
  const seen = [];
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    seen.push(value.bytes);
  }
  expect(seen.length).toBe(3);
  expect(demands.length).toBeGreaterThanOrEqual(1);
  carrier.close();
});

test('web carrier fails immediately naming source when stream is disallowed', async () => {
  const mod = makeFakeLibrary((turn, _evBytes, w) => {
    if (turn === 0) {
      w.list(1);
      w.list(4); w.number(64); w.number(1); w.number(1); w.number(1); // STREAM_OPEN(LATEST)
    }
  });
  const carrier = start(mod, { send() {}, stop() {} });
  let err = null;
  try {
    await carrier.ask('livePrices', encodeUnitArgs(), [], { stream: false });
  } catch (e) {
    err = e;
  }
  expect(err).not.toBeNull();
  expect(err.message).toContain('livePrices');
  carrier.close();
});

test('web latest-value stream still delivers newest value when hidden (rAF paused)', async () => {
  const { createWebStream } = await import('../services.mjs');
  const origRaf = globalThis.requestAnimationFrame;
  const origCaf = globalThis.cancelAnimationFrame;
  let rafCalled = 0;
  // Simulate a hidden browser tab where requestAnimationFrame never fires.
  globalThis.requestAnimationFrame = () => ++rafCalled;
  globalThis.cancelAnimationFrame = () => {};
  try {
    const s = createWebStream(true, 1, () => {}, () => {});
    for (let i = 0; i < 500; i++) {
      s.push({ bytes: new Uint8Array([i & 0xff]), isBytes: false });
    }
    const reader = s.handle.readable.getReader();
    const got = await Promise.race([
      reader.read(),
      new Promise((resolve) => setTimeout(() => resolve({ timeout: true }), 250)),
    ]);
    await reader.cancel();
    expect(got.timeout).not.toBe(true);
    expect(got.done).toBe(false);
    expect(got.value.bytes[0]).toBe(499 & 0xff);
  } finally {
    globalThis.requestAnimationFrame = origRaf;
    globalThis.cancelAnimationFrame = origCaf;
  }
});

test('a scripted unsent fetch reaches compiled app code with its kind', async () => {
  const {createWebNetService} = await import('../net.mjs');
  const {NET_ERR_UNSENT, NET_ERR_NO_CONNECTION} = await import('../abi.mjs');
  const load = globalThis.fetch;
  try {
    for (const received of [false, true]) for (const kind of ['Unsent', 'Network']) for (const path of ['write', 'timeout']) {
      const url = 'https://fixture.example/' + path;
      const message = kind === 'Network' ? `fetch failed (driver fault): ${url}` : `the verification world returned Unsent for ${url}`;
      const error = Object.assign(new TypeError(message), {kind});
      globalThis.fetch = async () => {
        if (!received) throw error;
        return new Response(new ReadableStream({start(controller) {controller.error(error);}}));
      };
      let finish;
      const failed = new Promise(resolve => finish = resolve);
      const events = [];
      const service = createWebNetService({allowHttp: () => true})({giveHttpEvent: (_, event) => {
        events.push(event);
        if (event.kind === 'failed') finish();
      }}, {});
      await service.httpOpen({opening: 1, request: 1}, {
        url, method: 'POST', headers: [],
        body: {kind: 0}, response: {kind: 0},
      });
      await failed;
      expect(events.at(-1)).toEqual({kind: 'failed', errorKind: !received && kind === 'Unsent' ? NET_ERR_UNSENT : NET_ERR_NO_CONNECTION, reason: message});
    }
  } finally { globalThis.fetch = load; }
});

test('the declared loss-tolerant stream keeps only the two newest waiting samples', async () => {
  const mod = makeFakeLibrary((turn, _, w) => {
    if (turn) return;
    w.list(6);
    w.list(4);
    for (const n of [64, 1, 2, 64]) w.number(n);
    for (const value of [1, 2, 3, 4]) {
      w.list(3);
      for (const n of [65, 1, value]) w.number(n);
    }
    w.list(2);
    w.number(68);
    w.number(1);
  }, 'recent/2');
  const carrier = start(mod, { send() {}, stop() {} });
  try {
    const stream = await carrier.ask('run', encodeUnitArgs());
    const seen = [];
    for await (const sample of stream.readable) {
      seen.push(new DataView(sample.bytes.buffer, sample.bytes.byteOffset).getFloat64(1, true));
    }
    expect(seen).toEqual([3, 4]);
  } finally {
    carrier.close();
  }
});
