// Covers `app-library/carrier/tests/library.rs` over both Rust and C wasm32 modules (except
// threads, which are native-only) plus WebAssembly memory, import, trap and range checks.
import { beforeAll, describe, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { LibraryFailure, start } from '../carrier.mjs';
import {
  ROOT,
  SOURCES,
  TYPES,
  buildCWasm,
  buildFixtures,
  buildRustWasm,
  countVal,
  decodeBest,
  decodeValue,
  encodeArgs,
  encodeValue,
  errReply,
  list,
  noteVal,
  num,
  okReply,
  openSession,
  orders,
  putVal,
  text,
  unit,
} from './support.mjs';

let fixtures;
let carelessMod;
let hostileMod;
let libraries = [];

beforeAll(async () => {
  fixtures = await buildFixtures();
  libraries = [['Rust', fixtures.rustModule]];
  if (fixtures.cModule) libraries.push(['C', fixtures.cModule]);
  if (fixtures.kotlin) libraries.push(['Kotlin', fixtures.kotlin.library]);
  carelessMod = await buildRustWasm(
    join(ROOT, 'app-library/web/tests/careless.rs'),
    'exact_library_careless',
  );
  hostileMod = await buildCWasm(
    join(ROOT, 'app-library/web/tests/hostile.c'),
    'exact_library_hostile',
  );
}, 120_000);

async function eachLanguage(fn) {
  for (const [language, mod] of libraries) {
    await fn(language, mod);
  }
}

/** Temporarily intercepts `WebAssembly.Instance` construction to observe ABI calls & imports. */
async function withInstanceSpy(fn) {
  const RealInstance = WebAssembly.Instance;
  const log = {
    instances: 0,
    opens: 0,
    turns: 0,
    releases: 0,
    closes: 0,
    reserves: [],
    reads: [],
    wakes: [],
    capturedWakes: [],
    onTurn: null,
  };
  WebAssembly.Instance = function SpyInstance(mod, imports) {
    log.instances++;
    let wrappedImports = imports;
    if (imports?.exact) {
      const origRead = imports.exact.read;
      const origWake = imports.exact.wake;
      const trackedWake = (opening) => {
        log.wakes.push(opening);
        return origWake(opening);
      };
      log.capturedWakes.push(trackedWake);
      wrappedImports = {
        ...imports,
        exact: {
          ...imports.exact,
          wake: trackedWake,
          read(handle, from, length, into) {
            const rc = origRead(handle, from, length, into);
            log.reads.push({ handle, from: from >>> 0, length: length >>> 0, into: into >>> 0, rc });
            return rc;
          },
        },
      };
    }
    const inst = new RealInstance(mod, wrappedImports);
    const ex = inst.exports;
    const wrappedExports = { ...ex };
    if (typeof ex.exact_open === 'function') {
      wrappedExports.exact_open = (...a) => { log.opens++; return ex.exact_open(...a); };
    }
    if (typeof ex.exact_turn === 'function') {
      wrappedExports.exact_turn = (...a) => {
        log.turns++;
        const rc = ex.exact_turn(...a);
        log.onTurn?.(log.turns);
        return rc;
      };
    }
    if (typeof ex.exact_release === 'function') {
      wrappedExports.exact_release = (...a) => { log.releases++; return ex.exact_release(...a); };
    }
    if (typeof ex.exact_close === 'function') {
      wrappedExports.exact_close = (...a) => { log.closes++; return ex.exact_close(...a); };
    }
    if (typeof ex.exact_reserve === 'function') {
      wrappedExports.exact_reserve = (len) => {
        const ptr = ex.exact_reserve(len);
        log.reserves.push({ len, ptr: ptr >>> 0 });
        return ptr;
      };
    }
    return { exports: wrappedExports };
  };
  try {
    return await fn(log);
  } finally {
    WebAssembly.Instance = RealInstance;
  }
}

/** Builds a minimal valid wasm32 binary with customizable header/imports/exports for refusal tests. */
function bareWasm({
  version = 1,
  size = 44,
  libraryPtr = 64,
  exportsBytes = encodeValue(list([])),
  exportsPtr = 128,
  functionCount = 0,
  direct = null,
  openReturns = 1,
  extraImport = null,
  omitExport = null,
} = {}) {
  const uleb = (n) => {
    const out = [];
    do {
      let b = n & 0x7f;
      n >>>= 7;
      if (n !== 0) b |= 0x80;
      out.push(b);
    } while (n !== 0);
    return out;
  };
  const sleb = (n) => {
    const out = [];
    let more = true;
    while (more) {
      let b = n & 0x7f;
      n >>= 7;
      if ((n === 0 && (b & 0x40) === 0) || (n === -1 && (b & 0x40) !== 0)) more = false;
      else b |= 0x80;
      out.push(b);
    }
    return out;
  };
  const str = (s) => {
    const b = [...new TextEncoder().encode(s)];
    return [...uleb(b.length), ...b];
  };
  const sec = (id, body) => [id, ...uleb(body.length), ...body];

  // Types: 0: ()->i32, 1: (i32)->i32, 2: (i32,i32,i32)->i32, 3: (i32)->(), 4: ()->()
  const types = [
    [0x60, 0, 1, 0x7f],
    [0x60, 1, 0x7f, 1, 0x7f],
    [0x60, 3, 0x7f, 0x7f, 0x7f, 1, 0x7f],
    [0x60, 1, 0x7f, 0],
    [0x60, 0, 0],
  ];
  const typeSec = sec(1, [...uleb(types.length), ...types.flat()]);

  const importSec = extraImport
    ? sec(2, [1, ...str(extraImport.module), ...str(extraImport.name), 0x00, 4])
    : [];
  const fnBase = extraImport ? 1 : 0;

  // Functions: exact_library(0), exact_reserve(1), exact_open(1), exact_turn(2), exact_release(3), exact_close(3)
  const fnTypes = [0, 1, 1, 2, 3, 3];
  const fnSec = sec(3, [...uleb(fnTypes.length), ...fnTypes]);
  const memSec = sec(5, [1, 0x00, 1]);

  const exportList = [
    ['memory', 0x02, 0],
    ['exact_library', 0x00, fnBase + 0],
    ['exact_reserve', 0x00, fnBase + 1],
    ['exact_open', 0x00, fnBase + 2],
    ['exact_turn', 0x00, fnBase + 3],
    ['exact_release', 0x00, fnBase + 4],
    ['exact_close', 0x00, fnBase + 5],
    ...(direct ? [[direct, 0x00, fnBase + 3]] : []),
  ].filter(([name]) => name !== omitExport);
  const expSec = sec(7, [
    ...uleb(exportList.length),
    ...exportList.flatMap(([name, kind, idx]) => [...str(name), kind, ...uleb(idx)]),
  ]);

  const body = (code) => [...uleb(code.length + 1), 0, ...code];
  const bodies = [
    body([0x41, ...sleb(libraryPtr), 0x0b]), // exact_library
    body([0x41, ...sleb(256), 0x0b]),        // exact_reserve
    body([0x41, ...sleb(openReturns), 0x0b]), // exact_open
    body([0x41, 0x00, 0x0b]),                // exact_turn
    body([0x0b]),                            // exact_release
    body([0x0b]),                            // exact_close
  ];
  const codeSec = sec(10, [...uleb(bodies.length), ...bodies.flat()]);

  const table = new Uint8Array(44);
  const dv = new DataView(table.buffer);
  dv.setUint32(0, version, true);
  dv.setUint32(4, size, true);
  dv.setUint32(8, exportsPtr, true);
  dv.setUint32(12, exportsBytes.byteLength, true);
  dv.setUint32(20, functionCount, true);

  const segs = [
    [0, 0x41, ...sleb(64), 0x0b, ...uleb(table.length), ...table],
    [0, 0x41, ...sleb(128), 0x0b, ...uleb(exportsBytes.length), ...exportsBytes],
  ];
  const dataSec = sec(11, [...uleb(segs.length), ...segs.flat()]);

  return new WebAssembly.Module(
    new Uint8Array([
      0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
      ...typeSec,
      ...importSec,
      ...fnSec,
      ...memSec,
      ...expSec,
      ...codeSec,
      ...dataSec,
    ]),
  );
}

describe('app-library wasm32 carrier', () => {
  test('the header and the Rust types agree on wasm32', async () => {
    expect(hostileMod).not.toBeNull();
    const rustSession = openSession(carelessMod);
    const cSession = openSession(hostileMod);
    try {
      const rustLayout = await rustSession.get('layout');
      const cLayout = await cSession.get('layout');
      expect(cLayout).toEqual(rustLayout);
      // Verify key wasm32 ABI sizes assumed by carrier.mjs.
      const values = rustLayout.items.map((x) => x.value);
      expect(values[0]).toBe(8);  // sizeof(Bytes)
      expect(values[2]).toBe(16); // sizeof(View)
      expect(values[4]).toBe(16); // sizeof(Batch)
      expect(values[7]).toBe(16); // sizeof(Host)
      expect(values[10]).toBe(44); // sizeof(Library)
      expect(values[18]).toBe(40); // offsetof(Library, drop_view)
      expect(values[19]).toBe(4096);
      expect(values[20]).toBe(16 << 20);
    } finally {
      rustSession.close();
      cSession.close();
    }
  });

  test('a library offers what the plan takes or is refused', async () => {
    await eachLanguage(async (_, mod) => {
      const carrier = start(mod, () => ({ send() {}, stop() {} }));
      const make = (name, digest) => ({ function: name === 'best', name, digest });
      const taken = [...SOURCES, 'best'].map((name) => make(name, TYPES));
      expect(() => carrier.offers(taken)).not.toThrow();
      expect(() => carrier.offers([])).not.toThrow();
      expect(() => carrier.offers([make('count', 'notes-2')])).toThrow();
      expect(() => carrier.offers([make('absent', TYPES)])).toThrow();
      expect(carrier.function('best', 'notes-2')).toBeNull();
      expect(carrier.function('count', TYPES)).toBeNull();
      expect(typeof carrier.function('best', TYPES)).toBe('function');
      carrier.close();
    });
  });

  test('a direct function reads a table copied into reserved memory', async () => {
    const { table, expected } = orders(4096);
    await eachLanguage(async (language, mod) => {
      const carrier = start(mod, () => ({ send() {}, stop() {} }));
      const best = carrier.function('best', TYPES);
      expect(best).not.toBeNull();
      const found = decodeBest(best([table], 16));
      expect(found, language).toEqual(expected);
      carrier.close();
    });

    // A trap in a direct call throws and resets the direct instance so later calls succeed.
    const carrier = start(fixtures.rustModule, () => ({ send() {}, stop() {} }));
    const best = carrier.function('best', TYPES);
    expect(() => best([new Uint8Array(4)], 16)).toThrow(/trapped/);
    expect(decodeBest(best([table], 16))).toEqual(expected);
    carrier.close();
  });

  test('turns run asynchronously, never synchronously inside ask', async () => {
    await eachLanguage(async (language, mod) => {
      await withInstanceSpy(async (log) => {
        const session = openSession(mod);
        const answer = session.ask('count');
        expect(log.opens, language).toBe(0);
        expect(log.turns, language).toBe(0);
        expect(decodeValue(await answer)).toEqual(countVal(1, false));
        expect(log.opens, language).toBe(1);
        expect(log.turns, language).toBe(1);
        session.close();
      });
    });
  });

  test('a write waits for its reply and delays no other call', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      let addedSettled = false;
      const added = session.ask('addNote', [text('Milk')]);
      added.then(() => { addedSettled = true; }, () => { addedSettled = true; });

      const [token, request] = await session.sent();
      expect(request.method, language).toBe('POST');
      expect(request.headers, language).toEqual([['Content-Type', 'text/plain']]);
      expect(new TextDecoder().decode(request.body)).toBe('Milk');

      expect(await session.get('count')).toEqual(countVal(1, false));

      const read = session.ask('readNotes');
      const [second, readReq] = await session.sent();
      expect(readReq.method, language).toBe('GET');
      expect(readReq.headers, language).toEqual([]);
      session.replies.give(second, okReply(200, '[]'));
      expect(decodeValue(await read)).toEqual(noteVal(200, '[]'));
      expect(addedSettled).toBe(false);

      session.replies.give(token, okReply(201, 'Milk'));
      expect(decodeValue(await added)).toEqual(noteVal(201, 'Milk'));

      // Duplicate reply is ignored.
      session.replies.give(token, okReply(201, 'Milk'));
      expect(await session.get('count')).toEqual(countVal(2, false));

      // Network failure reply.
      const refused = session.ask('readNotes');
      const [third] = await session.sent();
      session.replies.give(third, errReply('no route'));
      const netErr = await refused.catch((e) => e);
      expect(netErr).toBeInstanceOf(LibraryFailure);
      expect(netErr.kind).toBe('app');
      expect(netErr.code).toBe('E_NETWORK');
      expect(netErr.message).toBe('no route');

      // App validation failure.
      const emptyErr = await session.ask('addNote', [text('')]).catch((e) => e);
      expect(emptyErr).toBeInstanceOf(LibraryFailure);
      expect(emptyErr.kind).toBe('app');
      expect(emptyErr.code).toBe('E_EMPTY');
      session.close();
    });
  });

  test('a request carries headers and method and reads reply headers', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      const put = session.ask('putNote', [text('Milk'), text('Bearer tok')]);
      const [token, request] = await session.sent();
      expect(request.method, language).toBe('PUT');
      expect(request.url, language).toBe('https://notes.test/notes');
      expect(request.headers, language).toEqual([
        ['Authorization', 'Bearer tok'],
        ['X-Tag', 'a'],
        ['X-Tag', 'b'],
      ]);
      expect(new TextDecoder().decode(request.body), language).toBe('Milk');

      const replyHeaders = [
        ['Content-Type', 'text/plain'],
        ['ETag', '"v1"'],
        ['etag', '"v2"'],
        ['Set-Cookie', 'a=1'],
        ['Set-Cookie', 'b=2'],
      ];
      session.replies.give(token, okReply(200, 'saved', replyHeaders));
      expect(decodeValue(await put), language).toEqual(putVal(200, 'saved', '"v1"', replyHeaders));

      const absent = session.ask('putNote', [text('Plain'), text('Bearer 2')]);
      const [token2] = await session.sent();
      session.replies.give(token2, okReply(204, ''));
      expect(decodeValue(await absent), language).toEqual(putVal(204, '', '', []));

      // PUT is a write: ending during it reports an unknown outcome.
      const writing = session.ask('putNote', [text('Eggs'), text('Bearer 3')]);
      await session.sent();
      const [crashErr, writeErr] = await Promise.all([
        session.ask('crash').catch((e) => e),
        writing.catch((e) => e),
      ]);
      expect(crashErr.kind, language).toBe('unavailable');
      expect(writeErr.kind, language).toBe('unknown');
      expect(writeErr.unknown, language).toBe(true);
      session.close();
    });
  });

  test('a library that ends during a write never loses or repeats it', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      const added = session.ask('addNote', [text('Milk')]);
      const [write] = await session.sent();
      const read = session.ask('readNotes');
      const [reading] = await session.sent();
      const crashed = session.ask('crash');

      const [crashedErr, addedErr, readErr] = await Promise.all([
        crashed.catch((e) => e),
        added.catch((e) => e),
        read.catch((e) => e),
      ]);
      expect(crashedErr.kind, language).toBe('unavailable');
      expect(crashedErr.unknown, language).toBe(false);
      expect(addedErr.kind, language).toBe('unknown');
      expect(addedErr.unknown, language).toBe(true);
      expect(readErr.kind, language).toBe('unavailable');
      expect(readErr.unknown, language).toBe(false);
      expect([await session.stopped(), await session.stopped()]).toEqual([write, reading]);

      // New opening knows an earlier one failed and ignores old replies.
      expect(await session.get('count')).toEqual(countVal(1, true));
      let read2Settled = false;
      const read2 = session.ask('readNotes');
      read2.then(() => { read2Settled = true; }, () => { read2Settled = true; });
      const [reading2] = await session.sent();
      session.replies.give(write, okReply(201, 'Milk'));
      expect(await session.get('count')).toEqual(countVal(2, true));
      expect(read2Settled).toBe(false);
      session.replies.give(reading2, okReply(200, '[]'));
      expect(decodeValue(await read2)).toEqual(noteVal(200, '[]'));

      // Reply arrived, then the library ended before answering.
      const added2 = session.ask('addThenCrash', [text('Eggs')]);
      const [write2] = await session.sent();
      session.replies.give(write2, okReply(201, 'Eggs'));
      const added2Err = await added2.catch((e) => e);
      expect(added2Err.kind).toBe('unknown');
      expect(added2Err.unknown).toBe(true);
      expect(await session.get('count')).toEqual(countVal(1, true));
      expect(session.events.length).toBe(0);
      session.close();
    });
  });

  test('seeded: a retry after an unknown outcome writes twice', async () => {
    async function countWrites(mod, allowRetry) {
      const session = openSession(mod);
      let writes = 0;
      try {
        for (;;) {
          const added = session.ask('addThenCrash', [text('Eggs')]);
          const [token] = await session.sent();
          session.replies.give(token, okReply(201, 'Eggs'));
          writes++;
          const failure = await added.catch((e) => e);
          expect(await session.get('count')).toEqual(countVal(1, true));
          if (!allowRetry(failure) || writes === 2) return writes;
        }
      } finally {
        session.close();
      }
    }
    await eachLanguage(async (language, mod) => {
      expect(await countWrites(mod, (err) => !err.unknown), language).toBe(1);
      expect(await countWrites(mod, () => true), language).toBe(2);
    });
  });

  test('a library that fails twice before it answers stays closed', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      for (let i = 0; i < 3; i++) {
        const err = await session.ask('crash').catch((e) => e);
        expect(err.kind, language).toBe('unavailable');
      }
      const err = await session.ask('count').catch((e) => e);
      expect(err.kind, language).toBe('unavailable');
      session.close();
    });
  });

  test('a trap fails the turn without calling exact_close, while a non-zero code calls exact_close', async () => {
    // Rust `crash` panics -> traps on wasm32.
    await withInstanceSpy(async (log) => {
      const session = openSession(fixtures.rustModule);
      const err = await session.ask('crash').catch((e) => e);
      expect(err.kind).toBe('unavailable');
      expect(err.message).toContain('trapped');
      expect(log.releases).toBe(0);
      expect(log.closes).toBe(0);
      // Next call opens a fresh instance cleanly.
      expect(await session.get('count')).toEqual(countVal(1, true));
      session.close();
      expect(log.closes).toBe(1);
    });

    // C `crash` returns 3 (non-zero, no trap) -> exact_close IS called.
    if (fixtures.cModule) {
      await withInstanceSpy(async (log) => {
        const session = openSession(fixtures.cModule);
        const err = await session.ask('crash').catch((e) => e);
        expect(err.kind).toBe('unavailable');
        expect(err.message).toContain('code 3');
        expect(log.releases).toBe(0);
        expect(log.closes).toBe(1);
        session.close();
      });
    }
  });

  test('a source answers from a kept table through exact.read', async () => {
    const { table, expected } = orders(4096);
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      const total = await session.get('sum', [num(20)], [table]);
      expect(total, language).toEqual(num(expected.total));
      expect(await session.get('reading')).toEqual({ tag: 1, value: true });
      session.close();
    });
  });

  test('Table::read_range and Kept::read_range copy only the requested range', async () => {
    const data = new Uint8Array(4096);
    for (let i = 0; i < data.length; i++) data[i] = (i * 7 + 3) & 0xff;
    let expected = 0;
    for (let i = 1000; i < 1032; i++) expected += data[i];

    await withInstanceSpy(async (log) => {
      const session = openSession(carelessMod);
      expect(await session.get('read range', [num(1000), num(1032)], [data])).toEqual(num(expected));
      expect(log.reads).toEqual([
        expect.objectContaining({ from: 1000, length: 32, rc: 0 }),
      ]);
      log.reads.length = 0;

      expect(await session.get('kept range', [num(1000), num(1032)], [data])).toEqual(num(expected));
      expect(log.reads).toEqual([
        expect.objectContaining({ from: 1000, length: 32, rc: 0 }),
      ]);
      session.close();
    });
  });

  test('a reply runs only the one call that waits for it', async () => {
    for (const waiting of [10, 100, 1000]) {
      const session = openSession(carelessMod);
      const calls = Array.from({ length: waiting }, () => session.ask('wait'));
      const tokens = [];
      for (let i = 0; i < waiting; i++) tokens.push((await session.sent())[0]);
      // Clear initial poll count.
      await session.get('polls');
      const mid = Math.floor(waiting / 2);
      session.replies.give(tokens[mid], okReply(200, ''));
      expect(decodeValue(await calls[mid])).toEqual(unit());
      expect(await session.get('polls')).toEqual(num(1));
      // Silence rejections when closing remaining waiting calls.
      for (const c of calls) c.catch(() => {});
      session.close();
    }
  });

  test('a table that is kept twice stays until both are released', async () => {
    const session = openSession(carelessMod);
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

  test('a kept table stays when one of two futures is dropped', async () => {
    const session = openSession(carelessMod);
    const table = new Uint8Array(100_000).fill(1);
    const sum = session.ask('keep and drop', [], [table]);
    const [token] = await session.sent();
    session.replies.give(token, okReply(200, ''));
    expect(decodeValue(await sum)).toEqual(num(100_000));
    session.close();
  });

  test('a call that always has more to do holds no other', async () => {
    const session = openSession(carelessMod);
    const spins = session.ask('spin');
    const out = await session.get('sign out');
    expect(out).toEqual(num(0));
    expect((await spins.catch((e) => e)).kind).toBe('unavailable');

    const spin2 = session.ask('spin');
    const held = session.ask('hold', [], [new Uint8Array([1])]);
    expect(decodeValue(await held)).toEqual(num(0));
    session.carrier.drop(spin2.id);
    session.close();
  });

  test('work that no batch can hold fails alone', async () => {
    const session = openSession(carelessMod);
    const large = session.ask('large');
    const post = session.ask('large post');
    const largeErr = await large.catch((e) => e);
    expect(largeErr.kind).toBe('app');
    expect(largeErr.code).toBe('E_TOO_LARGE');
    expect(largeErr.message).toContain('WebAssembly memory limit');
    expect(decodeValue(await post)).toEqual(num(1));
    session.close();
  });

  test('a library hands over a table (copied once) and passes one through without copying', async () => {
    const input = new Uint8Array(4096);
    for (let i = 0; i < input.length; i++) input[i] = i % 251;
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      const made = await session.ask('makeTable', [num(4096)]);
      expect(made.length, language).toBe(4096);
      expect(made[0], language).toBe(0);
      expect(made[4095], language).toBe(4095 % 251);

      // Same-turn passthrough via WORK_ANSWER_HANDLE returns the exact same Uint8Array without copying.
      const echoedNow = await session.ask('echoTable', [num(0)], [input]);
      expect(echoedNow, language).toBe(input);

      // Kept across an HTTP turn and returned via WORK_ANSWER_HANDLE without copying.
      const echoedLaterPromise = session.ask('echoTable', [num(1)], [input]);
      const [token] = await session.sent();
      session.replies.give(token, okReply(200, 'ok'));
      const echoedLater = await echoedLaterPromise;
      expect(echoedLater, language).toBe(input);

      session.close();
    });
  });

  test('a dropped call leaves nothing behind that another waits for', async () => {
    const session = openSession(carelessMod);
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
    const session = openSession(carelessMod);
    const flood = session.ask('flood');
    await session.sent();
    session.carrier.drop(flood.id);
    const held = await session.get('hold', [], [new Uint8Array([1])]);
    expect(held).toEqual(num(0));
    session.close();
    const sentCount = session.events.filter((e) => e.kind === 'sent').length;
    expect(sentCount).toBeLessThan(39_999);
  });

  test('panics while a library closes stay inside it', async () => {
    const session = openSession(carelessMod);
    const bombs = [session.ask('bomb'), session.ask('bomb'), session.ask('bomb')];
    expect(await session.get('hold', [], [new Uint8Array([1])])).toEqual(num(0));
    expect(() => session.close()).not.toThrow();
    for (const bomb of bombs) {
      expect((await bomb.catch((e) => e)).kind).toBe('unavailable');
    }
  });

  test('a reply takes one turn', async () => {
    await withInstanceSpy(async (log) => {
      const session = openSession(carelessMod);
      const sent = session.ask('send');
      for (let i = 0; i < 3; i++) {
        const [t] = await session.sent();
        session.replies.give(t, okReply(200, ''));
      }
      expect(decodeValue(await sent)).toEqual(num(3));
      session.close();
      expect(log.turns).toBe(4);
    });
  });

  test('a library that fills every batch still closes', async () => {
    expect(hostileMod).not.toBeNull();
    await withInstanceSpy(async (log) => {
      let threeTurnsDone;
      const threeTurns = new Promise((resolve) => { threeTurnsDone = resolve; });
      log.onTurn = (n) => { if (n === 3) threeTurnsDone(); };
      const session = openSession(hostileMod);
      const asked = session.ask('fill', [], [new Uint8Array([1])]);
      await threeTurns;
      session.close();
      const err = await asked.catch((e) => e);
      expect(err.kind).toBe('unavailable');
    });
  });

  test('a qualified direct call uses its own library’s local Wasm symbol', () => {
    const name = '$local$deck$score';
    const library = start(bareWasm({
      exportsBytes: encodeValue(list([list([num(2), text(name), text('types')])])),
      functionCount: 1,
      direct: 'exact_function_score',
    }));
    expect(library.function('score', 'types')).toBeNull();
    expect(library.function(name, 'types')()).toEqual(new Uint8Array());
    library.close();
  });

  test('a library gives each function that it exports', () => {
    const exportEntry = (name) => list([num(2), text(name), text('types')]);
    const twoFns = encodeValue(list([exportEntry('one'), exportEntry('two')]));
    expect(() => start(bareWasm({ exportsBytes: twoFns, functionCount: 0 }))).toThrow(/exports 2 functions and gives 0/);
    expect(() => start(bareWasm({ exportsBytes: twoFns, functionCount: 1 }))).toThrow(/exports 2 functions and gives 1/);
    // Matching function_count but missing exact_function_one export.
    expect(() => start(bareWasm({ exportsBytes: twoFns, functionCount: 2 }))).toThrow(/exact_function_one/);
  });

  test('a table cannot be read after its turn ends or while the library closes', async () => {
    // Rust SDK traps if a non-kept Table is read in a later turn.
    const session = openSession(carelessMod);
    const late = session.ask('read late', [], [new Uint8Array([1, 2, 3, 4])]);
    const [token] = await session.sent();
    session.replies.give(token, okReply(200, ''));
    const err = await late.catch((e) => e);
    expect(err.kind).toBe('unavailable');
    expect(err.message).toContain('trapped');
    session.close();

    // Rust SDK traps when Careless::drop reads a saved turn table during close (caught by carrier).
    await withInstanceSpy(async (log) => {
      const s2 = openSession(carelessMod);
      expect(await s2.get('hold', [], [new Uint8Array(64).fill(1)])).toEqual(num(0));
      expect(() => s2.close()).not.toThrow();
      // `exact.read` was never even reached because turn check failed first.
      expect(log.reads.length).toBe(0);
    });
  });

  test('exact.read refuses unknown, expired, released, and out-of-bounds ranges', async () => {
    expect(hostileMod).not.toBeNull();
    const session = openSession(hostileMod);
    const buf = new Uint8Array(16).fill(9);
    // Valid read in current turn.
    expect(await session.get('read_probe', [num(0), num(0), num(16)], [buf])).toEqual(num(0));
    // Range past end of view.
    expect(await session.get('read_probe', [num(0), num(10), num(10)], [buf])).toEqual(num(1));
    // 32-bit wraparound range (from = 0xfffffff0, len = 32).
    expect(await session.get('read_probe', [num(0), num(0xfffffff0), num(32)], [buf])).toEqual(num(1));
    // Unknown handle.
    expect(await session.get('read_probe', [num(1), num(0), num(4)], [buf])).toEqual(num(1));
    // Out-of-bounds destination `into`.
    expect(await session.get('read_probe', [num(3), num(0), num(8)], [buf])).toEqual(num(1));
    // Remember a handle without keeping it; reading it in the next turn returns 1.
    await session.get('remember', [], [buf]);
    expect(await session.get('read_probe', [num(2), num(0), num(4)])).toEqual(num(1));
    // Keep a handle, release it on KEPT, then reading it in a later turn returns 1.
    await session.get('keep_then_release', [], [buf]);
    await session.get('count'); // drains KEPT -> emits RELEASE
    expect(await session.get('read_probe', [num(2), num(0), num(4)])).toEqual(num(1));
    session.close();
  });

  test('many calls at once can each send several requests', async () => {
    const session = openSession(carelessMod);
    const calls = Array.from({ length: 4000 }, () => session.ask('burst'));
    for (let i = 0; i < 5 * calls.length; i++) {
      const [token] = await session.sent();
      session.replies.give(token, okReply(200, ''));
    }
    const results = await Promise.all(calls);
    for (const r of results) expect(decodeValue(r)).toEqual(num(5));
    session.close();
  });

  test('two sessions share no state', async () => {
    await eachLanguage(async (language, mod) => {
      const sessions = [openSession(mod), openSession(mod)];
      const one = sessions[0].ask('addNote', [text('one')]);
      const two = sessions[1].ask('addNote', [text('two')]);
      const tokens = [(await sessions[0].sent())[0], (await sessions[1].sent())[0]];
      for (let round = 1; round <= 50; round++) {
        for (const s of sessions) {
          expect(await s.get('count'), language).toEqual(countVal(round, false));
        }
      }
      expect((await sessions[0].ask('crash').catch((e) => e)).kind).toBe('unavailable');
      sessions[1].replies.give(tokens[1], okReply(201, 'two'));
      expect(decodeValue(await two)).toEqual(noteVal(201, 'two'));
      expect((await one.catch((e) => e)).kind).toBe('unknown');
      expect(await sessions[0].get('count')).toEqual(countVal(1, true));
      expect(await sessions[1].get('count')).toEqual(countVal(51, false));
      sessions[0].close();
      sessions[1].close();
    });
  });

  test('an app closes its own library and drops writes in that batch', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      expect(await session.get('count'), language).toEqual(countVal(1, false));
      const added = session.ask('addNote', [text('Milk')]);
      const [token] = await session.sent();
      expect(await session.get('signOut')).toEqual(unit());
      expect((await added.catch((e) => e)).kind).toBe('unknown');
      expect(await session.get('count')).toEqual(countVal(1, false));
      expect(await session.stopped()).toEqual(token);

      // Both asks batch into the same turn; the write is never sent.
      const added2 = session.ask('addNote', [text('Eggs')]);
      const out = session.ask('signOut');
      expect(decodeValue(await out)).toEqual(unit());
      expect((await added2.catch((e) => e)).kind).toBe('unavailable');
      session.close();
      expect(session.events.length).toBe(0);
    });
  });

  test('a dropped call gets no answer and stops its request', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      let read1Settled = false;
      const read1 = session.ask('readNotes');
      read1.then(() => { read1Settled = true; }, () => { read1Settled = true; });
      const [token1] = await session.sent();
      session.carrier.drop(read1.id);
      expect(await session.stopped(), language).toEqual(token1);
      session.replies.give(token1, okReply(200, '[]'));
      expect(await session.get('count')).toEqual(countVal(1, false));
      expect(read1Settled).toBe(false);

      // Reply and drop arrive in the same batch; library answers before seeing drop, answer not delivered.
      let read2Settled = false;
      const read2 = session.ask('readNotes');
      read2.then(() => { read2Settled = true; }, () => { read2Settled = true; });
      const [token2] = await session.sent();
      session.replies.give(token2, okReply(200, '[]'));
      session.carrier.drop(read2.id);
      expect(await session.get('count')).toEqual(countVal(2, false));
      expect(read2Settled).toBe(false);
      session.close();
    });
  });

  test('fanOut runs 200 concurrent requests with timeout and spawnWork outlives caller drop', async () => {
    await eachLanguage(async (language, mod) => {
      const session = openSession(mod);
      const fan = session.ask('fanOut', [num(200)]);
      const tokens = [];
      for (let i = 0; i < 200; i++) {
        const [token, req] = await session.sent();
        expect(req.method, language).toBe('GET');
        expect(req.timeout, language).toBe(2500);
        tokens.push(token);
      }
      for (const token of tokens) {
        session.replies.give(token, okReply(200, 'ok'));
      }
      expect(decodeValue(await fan), language).toEqual(num(200));

      const spawn = session.ask('spawnWork');
      let fgToken = null;
      let bgToken = null;
      for (let i = 0; i < 2; i++) {
        const [token, req] = await session.sent();
        if (req.url.endsWith('/bg')) {
          expect(req.timeout, language).toBe(0);
          bgToken = token;
        } else if (req.url.endsWith('/fg')) {
          expect(req.timeout, language).toBeNull();
          fgToken = token;
        }
      }
      expect(fgToken, language).not.toBeNull();
      expect(bgToken, language).not.toBeNull();
      session.carrier.drop(spawn.id);
      expect(await session.stopped(), language).toEqual(fgToken);
      expect(session.events.length, language).toBe(0);
      expect(await session.get('signOut'), language).toEqual(unit());
      expect(await session.stopped(), language).toEqual(bgToken);
      session.close();
    });
  });

  test('work that is not allowed ends the library before any of it happens', async () => {
    expect(fixtures.cModule).not.toBeNull();
    for (let how = 0; how <= 14; how++) {
      await withInstanceSpy(async (log) => {
        const session = openSession(fixtures.cModule);
        const err = await session.ask('misbehave', [num(how)]).catch((e) => e);
        expect(err.kind, `misbehave ${how}`).toBe('unavailable');
        expect(session.events.length, `misbehave ${how} sent something`).toBe(0);
        // exact_release and exact_close both ran because exact_turn returned 0 without trapping.
        expect(log.releases).toBe(1);
        expect(log.closes).toBe(1);
        expect(await session.get('count')).toEqual(countVal(1, true));
        session.close();
      });
    }
  });

  test('out-of-bounds work pointers, reserve failures, and memory growth are handled safely', async () => {
    expect(hostileMod).not.toBeNull();
    // Memory growth during exact_turn (both C explicit memory.grow and Rust 2 MiB allocation).
    const cGrow = openSession(hostileMod);
    const pages = await cGrow.get('grow');
    expect(pages.tag).toBe(0);
    expect(pages.value).toBeGreaterThanOrEqual(5);
    cGrow.close();

    const rGrow = openSession(carelessMod);
    expect(await rGrow.get('grow')).toEqual(num(2 << 20));
    rGrow.close();

    // Bad work pointers (0: OOB records, 1: >16MiB, 2: misaligned views, 3: non-zero handle, 4: OOB view).
    for (let mode = 0; mode <= 4; mode++) {
      await withInstanceSpy(async (log) => {
        const session = openSession(hostileMod);
        const err = await session.ask('bad_work', [num(mode)]).catch((e) => e);
        expect(err.kind, `bad_work ${mode}`).toBe('unavailable');
        expect(log.releases, `exact_release must run on mode ${mode}`).toBe(1);
        expect(log.closes).toBe(1);
        session.close();
      });
    }

    // Reserve failures (1: returns 0, 2: unaligned, 3: OOB).
    for (const mode of [1, 2, 3]) {
      const session = openSession(hostileMod);
      expect(await session.get('set_reserve_mode', [num(mode)])).toEqual(num(mode));
      const err = await session.ask('count').catch((e) => e);
      expect(err.kind, `reserve mode ${mode}`).toBe('unavailable');
      expect(err.message).toContain('reserved no memory');
      session.close();
    }
  });

  test('only the open library can ask for a turn via exact.wake', async () => {
    expect(hostileMod).not.toBeNull();
    await withInstanceSpy(async (log) => {
      const session = openSession(hostileMod);
      // Opening 1 fails with non-zero code; capture its wake import.
      expect((await session.ask('fail').catch((e) => e)).kind).toBe('unavailable');
      const oldWake = log.capturedWakes[log.capturedWakes.length - 1];
      // Opening 2 opens cleanly.
      expect(await session.get('count')).toEqual(num(1));
      const turnsBefore = log.turns;
      // Calling wake with opening 1 schedules no turn (microtask drains with zero turns).
      oldWake(1n);
      await Promise.resolve();
      await Promise.resolve();
      expect(log.turns).toBe(turnsBefore);
      // Calling wake with opening 2 runs one more turn.
      let woke;
      const turned = new Promise((resolve) => { woke = resolve; });
      log.onTurn = () => woke();
      const currentWake = log.capturedWakes[log.capturedWakes.length - 1];
      currentWake(2n);
      await turned;
      expect(log.turns).toBe(turnsBefore + 1);
      // Calling wake after close is ignored safely.
      session.close();
      currentWake(2n);
      oldWake(1n);
      await Promise.resolve();
      await Promise.resolve();
      expect(log.turns).toBe(turnsBefore + 1);
    });
  });

  test('another version, bad table, missing export, or disallowed import is refused', async () => {
    expect(() => start(bareWasm({ version: 2 }))).toThrow(/version 2/);
    expect(() => start(bareWasm({ size: 32 }))).toThrow(/32 bytes/);
    expect(() => start(bareWasm({ libraryPtr: 0 }))).toThrow(/no valid table/);
    expect(() => start(bareWasm({ libraryPtr: 65532 }))).toThrow(/no valid table/);
    expect(() => start(bareWasm({ exportsPtr: 0 }))).toThrow(/no exports/);
    expect(() => start(bareWasm({ omitExport: 'memory' }))).toThrow(/export memory memory/);
    expect(() => start(bareWasm({ omitExport: 'exact_reserve' }))).toThrow(/export function exact_reserve/);
    expect(() => start(bareWasm({
      extraImport: { module: 'wasi_snapshot_preview1', name: 'proc_exit' },
    }))).toThrow(/disallowed WebAssembly import/);

    // exact_open returning 0 fails twice and stays closed.
    const nullOpen = openSession(bareWasm({ openReturns: 0 }));
    const e1 = await nullOpen.ask('any').catch((e) => e);
    const e2 = await nullOpen.ask('any').catch((e) => e);
    expect(e1.kind).toBe('unavailable');
    expect(e2.kind).toBe('unavailable');
    nullOpen.close();
  });

  test('exact_app::thread does not exist on wasm32 (compile error)', async () => {
    const { rlibs } = await buildFixtures();
    const dir = mkdtempSync(join(tmpdir(), 'exact-wasm-no-thread-'));
    try {
      const src = join(dir, 'uses_thread.rs');
      writeFileSync(src, 'pub fn f() { let _ = exact_app::thread(|| 1u32); }\n');
      const proc = Bun.spawnSync(
        [
          'rustc', '--edition=2021', '--crate-type=lib', '--target=wasm32-unknown-unknown',
          '-L', `dependency=${dirname(rlibs.exact_library_abi)}`,
          '-L', `dependency=${dirname(rlibs.exact_app)}`,
          '--extern', `exact_app=${rlibs.exact_app}`,
          '--out-dir', dir, src,
        ],
        { cwd: ROOT, stdout: 'pipe', stderr: 'pipe' },
      );
      expect(proc.exitCode).not.toBe(0);
      expect(proc.stderr.toString()).toContain('thread');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
