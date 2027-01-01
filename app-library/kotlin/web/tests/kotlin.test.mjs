// Kotlin/Wasm-specific SDK limit tests (Careless over browser WebAssembly) plus Chrome timings
// beside Rust and C (LLP 1279, step 1, items 10 & 11).
import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cdpBrowser } from '../../../../tools/browser/launch.mjs';
import {
  ROOT,
  TARGET,
  buildFixtures,
  buildKotlinWasm,
  decodeValue,
  num,
  okReply,
  openSession,
  text,
  unit,
} from '../../../web/tests/support.mjs';

const HAS_KOTLIN = Boolean(process.env.EXACT_JAVA_HOME && process.env.EXACT_KOTLIN_HOME);

describe.if(HAS_KOTLIN)('Kotlin/Wasm Careless SDK limits', () => {
  let careless;

  beforeAll(async () => {
    careless = await buildKotlinWasm(
      [
        'app-library/kotlin/fixture/src/Careless.kt',
        'app-library/kotlin/fixture/src/Rules.kt',
        'app-library/kotlin/fixture/src/CarelessWasm.kt',
      ],
      'careless_kotlin',
    );
  }, 120_000);

  test('a table that is kept twice stays until both are released', async () => {
    const session = openSession(careless.library);
    const table = new Uint8Array(100_000).fill(1);
    const sum = session.ask('keep twice', [], [table]);
    const [token] = await session.sent();
    session.replies.give(token, okReply(200, ''));
    expect(decodeValue(await sum)).toEqual(num(100_000));

    const sent = session.ask('send');
    for (let i = 0; i < 3; i++) {
      const [t] = await session.sent();
      session.replies.give(t, okReply(200, ''));
    }
    expect(decodeValue(await sent)).toEqual(num(3));
    session.close();
  });

  test('a kept table stays when one of two coroutines is cancelled', async () => {
    const session = openSession(careless.library);
    const table = new Uint8Array(100_000).fill(1);
    const sum = session.ask('keep and cancel', [], [table]);
    const [token] = await session.sent();
    session.replies.give(token, okReply(200, ''));
    expect(decodeValue(await sum)).toEqual(num(100_000));
    session.close();
  });

  test('a call that always yields holds no other and close is bounded', async () => {
    const session = openSession(careless.library);
    const spins = session.ask('spin');
    expect(await session.get('sign out')).toEqual(num(0));
    expect((await spins.catch((e) => e)).kind).toBe('unavailable');

    const spin2 = session.ask('spin uncooperative');
    expect(await session.get('hold', [], [new Uint8Array([1, 2])])).toEqual(num(2));
    session.close();
    expect((await spin2.catch((e) => e)).kind).toBe('unavailable');
  });

  test('work that no batch can hold fails alone', async () => {
    const session = openSession(careless.library);
    const large = session.ask('large');
    const post = session.ask('large post');
    const largeErr = await large.catch((e) => e);
    expect(largeErr.kind).toBe('app');
    expect(largeErr.code).toBe('E_TOO_LARGE');
    expect(largeErr.message).toContain('WebAssembly memory limit');
    expect(decodeValue(await post)).toEqual(num(1));

    const boundary = session.ask('large boundary');
    const boundaryPost = session.ask('large post boundary');
    const boundaryErr = await boundary.catch((e) => e);
    expect(boundaryErr.kind).toBe('app');
    expect(boundaryErr.code).toBe('E_TOO_LARGE');
    expect(decodeValue(await boundaryPost)).toEqual(num(1));

    const deepErr = await session.ask('deep', [num(100)]).catch((e) => e);
    expect(deepErr.kind).toBe('app');
    expect(deepErr.code).toBe('E_TOO_DEEP');
    session.close();
  });

  test('shared deferred wakes all awaiters and parent exit cancels async children', async () => {
    const session = openSession(careless.library);
    const both = session.ask('shared deferred');
    const [tok] = await session.sent();
    session.replies.give(tok, okReply(200, 'tok'));
    expect(decodeValue(await both)).toEqual(text('tok:tok'));

    expect(await session.get('orphan spin')).toEqual(num(1));
    expect(await session.get('orphan grandchild spin')).toEqual(num(2));
    expect(await session.get('noop')).toEqual(unit());
    session.close();
  });

  test('a dropped call leaves nothing behind that another waits for', async () => {
    const session = openSession(careless.library);
    const lend = session.ask('lend');
    const [token] = await session.sent();
    const borrow = session.ask('borrow');
    session.carrier.drop(lend.id);
    expect(await session.stopped()).toEqual(token);
    const err = await borrow.catch((e) => e);
    expect(err.kind).toBe('app');
    expect(err.code).toBe('E_NETWORK');
    session.close();
  });

  test('a dropped call sends no more of its requests', async () => {
    const session = openSession(careless.library);
    const flood = session.ask('flood', [num(10_000)]);
    await session.sent();
    session.carrier.drop(flood.id);
    expect(await session.get('hold', [], [new Uint8Array([1])])).toEqual(num(1));
    session.close();
    const sentCount = session.events.filter((e) => e.kind === 'sent').length;
    expect(sentCount).toBeLessThan(9_999);
  });

  test('a reply runs only the one call that waits for it', async () => {
    for (const waiting of [10, 100, 1000]) {
      const session = openSession(careless.library);
      const calls = Array.from({ length: waiting }, () => session.ask('wait'));
      const tokens = [];
      for (let i = 0; i < waiting; i++) tokens.push((await session.sent())[0]);
      const mid = Math.floor(waiting / 2);
      session.replies.give(tokens[mid], okReply(200, ''));
      expect(decodeValue(await calls[mid])).toEqual(unit());
      // Reads the exact dispatcher job count of the reply turn (O(1), independent of `waiting`).
      expect(await session.get('polls')).toEqual(num(1));
      for (const c of calls) c.catch(() => {});
      session.close();
    }
  });

  test('Table.readRange and Kept.readRange copy only the requested range', async () => {
    const data = new Uint8Array(4096);
    for (let i = 0; i < data.length; i++) data[i] = (i * 7 + 3) & 0xff;
    let expected = 0;
    for (let i = 1000; i < 1032; i++) expected += data[i];

    const reads = [];
    const wrapped = {
      instantiate(exactImports) {
        const origRead = exactImports.exact.read;
        return careless.library.instantiate({
          exact: {
            ...exactImports.exact,
            read(handle, from, length, into) {
              const rc = origRead(handle, from, length, into);
              reads.push({ from: from >>> 0, length: length >>> 0, rc });
              return rc;
            },
          },
        });
      },
    };

    const session = openSession(wrapped);
    expect(await session.get('read range', [num(1000), num(1032)], [data])).toEqual(num(expected));
    expect(reads).toEqual([{ from: 1000, length: 32, rc: 0 }]);
    reads.length = 0;

    expect(await session.get('kept range', [num(1000), num(1032)], [data])).toEqual(num(expected));
    expect(reads).toEqual([{ from: 1000, length: 32, rc: 0 }]);
    session.close();
  });

  test('a table cannot be read after its turn ends, on failed exact.read, or while closing', async () => {
    const session = openSession(careless.library);
    const late = session.ask('read late', [], [new Uint8Array([1, 2, 3, 4])]);
    const [token] = await session.sent();
    session.replies.give(token, okReply(200, ''));
    const err = await late.catch((e) => e);
    expect(err.kind).toBe('unavailable');

    // Fresh opening after failure: stale read and stale keep each end the library.
    expect(await session.get('hold', [], [new Uint8Array(64).fill(1)])).toEqual(num(64));
    const staleErr = await session.ask('read stale').catch((e) => e);
    expect(staleErr.kind).toBe('unavailable');

    expect(await session.get('hold', [], [new Uint8Array(64).fill(1)])).toEqual(num(64));
    const keepErr = await session.ask('keep stale').catch((e) => e);
    expect(keepErr.kind).toBe('unavailable');
    session.close();

    // A non-zero status from host `exact.read` ends the library (matching Rust).
    const failRead = {
      instantiate(exactImports) {
        return careless.library.instantiate({
          exact: {
            ...exactImports.exact,
            read() { return 1; },
          },
        });
      },
    };
    const sFail = openSession(failRead);
    const readErr = await sFail.ask('read range', [num(0), num(4)], [new Uint8Array([1, 2, 3, 4])]).catch((e) => e);
    expect(readErr.kind).toBe('unavailable');
    sFail.close();

    // Closing with a saved turn Table never calls `exact.read` (turn check fails first).
    let closeReads = 0;
    const spyRead = {
      instantiate(exactImports) {
        const origRead = exactImports.exact.read;
        return careless.library.instantiate({
          exact: {
            ...exactImports.exact,
            read(handle, from, length, into) {
              closeReads++;
              return origRead(handle, from, length, into);
            },
          },
        });
      },
    };
    const sClose = openSession(spyRead);
    expect(await sClose.get('hold for close', [], [new Uint8Array(64).fill(1)])).toEqual(num(64));
    closeReads = 0;
    sClose.close();
    expect(closeReads).toBe(0);
  });

  test('many calls at once can each send several requests', async () => {
    const session = openSession(careless.library);
    const calls = Array.from({ length: 1000 }, () => session.ask('burst'));
    for (let i = 0; i < 5 * calls.length; i++) {
      const [token] = await session.sent();
      session.replies.give(token, okReply(200, ''));
    }
    const results = await Promise.all(calls);
    for (const r of results) expect(decodeValue(r)).toEqual(num(5));
    session.close();
  });

  test('exports larger than 4 KiB load and work on Kotlin/Wasm', async () => {
    const dir = join(TARGET, 'kotlin-wasm', 'many_exports_src');
    mkdirSync(dir, { recursive: true });
    const srcPath = join(dir, 'ManyExportsWasm.kt');
    writeFileSync(
      srcPath,
      `@file:OptIn(kotlin.wasm.ExperimentalWasmInterop::class, kotlin.wasm.unsafe.UnsafeWasmMemoryApi::class)
package exact.many

import exact.app.App
import exact.app.Export
import exact.app.RawTable
import exact.app.Value
import exact.app.WasmLibrary
import kotlin.wasm.WasmExport
import kotlin.wasm.unsafe.Pointer

private val DIGEST = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

private class ManyApp : App {
    override suspend fun call(source: String, args: List<Value>, tables: List<RawTable>): Value =
        Value.Text(source)
}

private fun makeExports(): ByteArray {
    val list = ArrayList<Export>(65)
    for (i in 0 until 60) list.add(Export.source("source_\$i", DIGEST))
    list.add(Export.function("echo", DIGEST))
    return Export.encode(list)
}

private val lib = WasmLibrary(makeExports(), 1) { ManyApp() }

@WasmExport("exact_library") fun exactLibrary(): Int = lib.library()
@WasmExport("exact_reserve") fun exactReserve(length: Int): Int = lib.reserve(length)
@WasmExport("exact_open") fun exactOpen(hostPtr: Int): Int = lib.open(hostPtr)
@WasmExport("exact_turn") fun exactTurn(app: Int, e: Int, w: Int): Int = lib.turn(app, e, w)
@WasmExport("exact_release") fun exactRelease(app: Int) = lib.release(app)
@WasmExport("exact_close") fun exactClose(app: Int) = lib.close(app)

@WasmExport("exact_function_echo")
fun exactFunctionEcho(viewPtr: Int, outPtr: Int): Int {
    val len = (Pointer(viewPtr.toUInt()) + 12).loadInt()
    Pointer(outPtr.toUInt()).storeInt(len)
    return 0
}
`,
    );
    const built = await buildKotlinWasm([srcPath], 'many_exports_kotlin');
    const session = openSession(built.library);
    expect(session.carrier.exports.length).toBe(61);
    expect(await session.get('source_59')).toEqual(text('source_59'));
    const echo = session.carrier.function('echo', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');
    const out = echo([new Uint8Array(123)], 4);
    expect(new DataView(out.buffer, out.byteOffset, out.byteLength).getInt32(0, true)).toBe(123);
    session.close();
  }, 120_000);
});

describe.if(HAS_KOTLIN)('Chrome timings beside Rust and C', () => {
  let fixtures;
  let server;
  let browser;

  beforeAll(async () => {
    fixtures = await buildFixtures();
    const carrierFile = join(ROOT, 'app-library/web/carrier.mjs');
    const abiFile = join(ROOT, 'app-library/web/abi.mjs');
    const servicesFile = join(ROOT, 'app-library/web/services.mjs');
    const netFile = join(ROOT, 'app-library/web/net.mjs');
    const kotlinAdapterFile = join(ROOT, 'app-library/kotlin/web/adapter.mjs');
    const html = `<!doctype html><meta charset="utf-8"><title>app-library chrome timings</title>
<script type="module">
import { start } from '/carrier.mjs';
import { adaptKotlinWasm, KOTLIN_WASM_OPTIONS } from '/kotlin/adapter.mjs';

const ENC = new TextEncoder();

function encodeValue(v) {
  const parts = [];
  const u32 = (n) => { const b = new Uint8Array(4); new DataView(b.buffer).setUint32(0, n, true); return b; };
  const write = (val) => {
    if (val.tag === 0) { const b = new Uint8Array(9); b[0] = 0; new DataView(b.buffer).setFloat64(1, val.value, true); parts.push(b); }
    else if (val.tag === 6) { parts.push(new Uint8Array([6]), u32(val.items.length)); for (const x of val.items) write(x); }
  };
  write(v);
  let len = 0; for (const p of parts) len += p.length;
  const out = new Uint8Array(len); let at = 0; for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

function orders(rows) {
  const HEADER = 64, DIR = 24, STRIDE = 32;
  const rowsOff = HEADER + rows * DIR, poolOff = rowsOff + rows * STRIDE;
  let random = 1;
  const p = new Float64Array(rows), q = new Float64Array(rows), a = new Uint8Array(rows);
  const names = new Array(rows); let poolLen = 0;
  for (let i = 0; i < rows; i++) {
    random = (Math.imul(random, 1664525) + 1013904223) >>> 0;
    p[i] = random >>> 16; q[i] = (random >>> 8) & 0xff; a[i] = (random >>> 31) === 1 ? 1 : 0;
    const s = ENC.encode('order ' + i); names[i] = s; poolLen += s.length;
  }
  const buf = new Uint8Array(Math.ceil((poolOff + poolLen) / 8) * 8);
  const dv = new DataView(buf.buffer);
  dv.setUint32(0, 0x4c534249, true); dv.setUint32(4, 1, true);
  dv.setUint32(24, rows, true); dv.setUint32(28, STRIDE, true); dv.setUint32(32, 1, true);
  dv.setUint32(36, HEADER, true); dv.setUint32(40, rowsOff, true);
  dv.setUint32(44, poolOff, true); dv.setUint32(48, poolLen, true); dv.setUint32(52, poolLen, true);
  let at = 0;
  for (let i = 0; i < rows; i++) {
    const off = rowsOff + i * STRIDE;
    dv.setFloat64(off, p[i], true); dv.setFloat64(off + 8, q[i], true); dv.setUint32(off + 16, a[i], true);
    dv.setUint32(off + 20, at, true); dv.setUint32(off + 24, names[i].length, true);
    buf.set(names[i], poolOff + at); at += names[i].length;
  }
  return buf;
}

async function timeAsync(samples, batchCalls, fn) {
  for (let i = 0; i < Math.max(2, Math.floor(samples / 10)); i++) {
    for (let j = 0; j < batchCalls; j++) await fn();
  }
  const times = new Array(samples);
  for (let i = 0; i < samples; i++) {
    const t0 = performance.now();
    for (let j = 0; j < batchCalls; j++) await fn();
    times[i] = ((performance.now() - t0) * 1000) / batchCalls;
  }
  times.sort((a, b) => a - b);
  return { p50: times[Math.floor(samples / 2)], p95: times[Math.floor(samples * 0.95)] };
}

function timeSync(samples, batchCalls, fn) {
  for (let i = 0; i < 20; i++) for (let j = 0; j < batchCalls; j++) fn();
  const times = new Array(samples);
  for (let i = 0; i < samples; i++) {
    const t0 = performance.now();
    for (let j = 0; j < batchCalls; j++) fn();
    times[i] = ((performance.now() - t0) * 1000) / batchCalls;
  }
  times.sort((a, b) => a - b);
  return { p50: times[Math.floor(samples / 2)], p95: times[Math.floor(samples * 0.95)] };
}

window.measure = async (url, kind) => {
  const bytes = await (await fetch(url)).arrayBuffer();
  const tCompile0 = performance.now();
  let mod;
  if (kind === 'kotlin') {
    const { importObject } = await import('/kotlin/notes_kotlin.import-object.mjs');
    const wasmMod = await WebAssembly.compile(bytes, KOTLIN_WASM_OPTIONS);
    mod = adaptKotlinWasm(wasmMod, importObject);
  } else {
    mod = await WebAssembly.compile(bytes);
  }
  const compileMs = performance.now() - tCompile0;

  const t1 = orders(1);
  const t4096 = orders(4096);
  const emptyArgs = encodeValue({ tag: 6, items: [] });
  const sumArgs = encodeValue({ tag: 6, items: [{ tag: 0, value: 1 }] });

  const c = start(mod, () => ({ send() {}, stop() {} }));
  const tFirst0 = performance.now();
  await c.ask('count', emptyArgs);
  const firstTurnUs = (performance.now() - tFirst0) * 1000;

  const best = c.function('best', 'notes-1');
  const direct1 = timeSync(100, 1000, () => best([t1], 16));
  const direct4096 = timeSync(60, 100, () => best([t4096], 16));
  const oneCall = await timeAsync(80, 100, () => c.ask('count', emptyArgs));
  const manyCalls = await timeAsync(40, 1, () => {
    const ps = new Array(1000);
    for (let i = 0; i < 1000; i++) ps[i] = c.ask('count', emptyArgs);
    return Promise.all(ps);
  });
  const keptSum = await timeAsync(40, 20, () => c.ask('sum', sumArgs, [t4096]));
  c.close();
  return {
    compileMs,
    firstTurnUs,
    direct1Us: direct1.p50,
    direct4096Us: direct4096.p50,
    oneP50Us: oneCall.p50,
    oneP95Us: oneCall.p95,
    manyEachUs: manyCalls.p50 / 1000,
    keptP50Us: keptSum.p50,
    keptP95Us: keptSum.p95,
  };
};
</script>`;

    const headers = (ct) => ({
      'Content-Type': ct,
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    });
    server = Bun.serve({
      hostname: '127.0.0.1',
      port: 0,
      fetch(req) {
        const path = new URL(req.url).pathname;
        if (path === '/') return new Response(html, { headers: headers('text/html') });
        if (path === '/carrier.mjs') {
          return new Response(Bun.file(carrierFile), { headers: headers('text/javascript') });
        }
        if (path === '/abi.mjs') {
          return new Response(Bun.file(abiFile), { headers: headers('text/javascript') });
        }
        if (path === '/services.mjs') {
          return new Response(Bun.file(servicesFile), { headers: headers('text/javascript') });
        }
        if (path === '/net.mjs') {
          return new Response(Bun.file(netFile), { headers: headers('text/javascript') });
        }
        if (path === '/rust.wasm') {
          return new Response(Bun.file(fixtures.rustPath), { headers: headers('application/wasm') });
        }
        if (path === '/c.wasm' && fixtures.cPath) {
          return new Response(Bun.file(fixtures.cPath), { headers: headers('application/wasm') });
        }
        if (path === '/kotlin/adapter.mjs') {
          return new Response(Bun.file(kotlinAdapterFile), { headers: headers('text/javascript') });
        }
        if (path === '/kotlin/notes_kotlin.wasm') {
          return new Response(Bun.file(fixtures.kotlin.wasmPath), { headers: headers('application/wasm') });
        }
        if (path === '/kotlin/notes_kotlin.import-object.mjs') {
          return new Response(Bun.file(fixtures.kotlin.importObjectPath), { headers: headers('text/javascript') });
        }
        if (path === '/kotlin/notes_kotlin.js-builtins.mjs') {
          return new Response(Bun.file(fixtures.kotlin.jsBuiltinsPath), { headers: headers('text/javascript') });
        }
        if (path === '/kotlin/exact-host.mjs') {
          return new Response(Bun.file(fixtures.kotlin.hostStubPath), { headers: headers('text/javascript') });
        }
        return new Response(null, { status: 404 });
      },
    });
    browser = await cdpBrowser();
  }, 120_000);

  afterAll(async () => {
    await browser?.close();
    server?.stop(true);
  });

  test('a page that stays open reuses the memory of what it has sent', async () => {
    let memory;
    const session = openSession({
      instantiate(imports) {
        const instance = fixtures.kotlin.library.instantiate(imports);
        memory = instance.exports.memory;
        return instance;
      },
    });
    let size = 1;
    const postAtOnce = async (rounds) => {
      for (let i = 0; i < rounds; i++) {
        const asks = [];
        for (let j = 0; j < 4; j++) {
          size = (size * 48271) % 2147483647;
          asks.push(session.ask('addNote', [text('a'.repeat(1 + (size % 20_000)))]));
        }
        for (let j = 0; j < 4; j++) {
          const [token] = await session.sent();
          session.replies.give(token, okReply(200, '{}'));
        }
        await Promise.all(asks);
      }
      return memory.buffer.byteLength;
    };
    const settled = await postAtOnce(200);
    expect(await postAtOnce(600)).toBe(settled);
    session.close();
  }, 120_000);

  test('measures Rust, C, and Kotlin/Wasm in real Chrome', async () => {
    const { sessionId } = await browser.page('about:blank');
    const send = (method, params = {}) => browser.cdp.send(method, params, sessionId, 60_000);
    await send('Page.enable');
    const loaded = new Promise((resolve) => {
      const onMsg = (msg) => {
        if (msg.sessionId === sessionId && msg.method === 'Page.loadEventFired') {
          const idx = browser.cdp.listeners.indexOf(onMsg);
          if (idx >= 0) browser.cdp.listeners.splice(idx, 1);
          resolve();
        }
      };
      browser.cdp.listeners.push(onMsg);
    });
    await send('Page.navigate', { url: server.url.href });
    await loaded;

    const targets = [['Rust', '/rust.wasm', 'plain']];
    if (fixtures.cPath) targets.push(['C', '/c.wasm', 'plain']);
    targets.push(['Kotlin', '/kotlin/notes_kotlin.wasm', 'kotlin']);

    for (const [language, url, kind] of targets) {
      const ev = await send('Runtime.evaluate', {
        expression: `window.measure(${JSON.stringify(url)}, ${JSON.stringify(kind)})`,
        awaitPromise: true,
        returnByValue: true,
      });
      expect(ev.exceptionDetails, `${language} Chrome timing exception`).toBeUndefined();
      const r = ev.result.value;
      console.log(
        `Chrome ${language}: compile=${r.compileMs.toFixed(2)}ms firstTurn=${r.firstTurnUs.toFixed(0)}us ` +
        `best(1)=${r.direct1Us.toFixed(2)}us best(4096)=${r.direct4096Us.toFixed(2)}us ` +
        `count(p50=${r.oneP50Us.toFixed(1)}us,p95=${r.oneP95Us.toFixed(1)}us) ` +
        `1000x=${r.manyEachUs.toFixed(2)}us/call sum(p50=${r.keptP50Us.toFixed(1)}us,p95=${r.keptP95Us.toFixed(1)}us)`,
      );
      expect(r.direct1Us).toBeGreaterThan(0);
      expect(r.oneP50Us).toBeGreaterThan(0);
    }
  }, 120_000);
});
