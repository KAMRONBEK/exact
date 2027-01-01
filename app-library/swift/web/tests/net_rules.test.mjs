// Verifies `app.swift` compiled to `wasm32-unknown-wasip1` follows all 12 rules of
// `app-library/fixtures/net_rules.rs` when driven by `app-library/web/carrier.mjs` and
// `app-library/swift/web/adapter.mjs` (LLP 1279 step 6e).

import { afterAll, beforeAll, describe, expect, spyOn, test } from 'bun:test';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  NET_ERR_OTHER,
  NET_ERR_UNSENT,
  PKG_EVENT_ERROR,
  PKG_EVENT_ITEM,
  WS_TEXT,
} from '../../../web/abi.mjs';
import { start } from '../../../web/carrier.mjs';
import { Reader, Writer } from '../../../web/services.mjs';
import { adaptSwiftWasm } from '../adapter.mjs';

const ROOT = resolve(import.meta.dir, '../../../..');
const EMPTY_ARGS = new Uint8Array([6, 0, 0, 0, 0]);

const RULES_ENTRY_SWIFT = `
import CExactLibrary
import ExactApp

private let ruleSources = [
  "rules open and keep",
  "rules read kept",
  "rules two socket readers",
  "rules two reply readers",
  "rules stopped read",
  "rules read in time",
  "rules refused upload",
  "rules closed upload",
  "rules package bytes",
  "rules package events",
  "rules stopped event",
  "rules http error",
  "rules socket error",
  "rules transfer error",
  "hold",
  "let go",
  "print",
]

private final class RulesApp: App {
  private let rules = Rules()
  private var held: [Kept] = []
  init(afterFailure: Bool) {}
  func call(source: String, args: [Value], tables: [RawTable]) async throws -> Value {
    switch source {
    case "hold":
      held += try await withThrowingTaskGroup(of: Kept.self) { group in
        for table in tables { group.addTask { try await table.keep() } }
        var all: [Kept] = []
        for try await one in group {
          all.append(one)
          await Task.yield()
        }
        return all
      }
      return .text("\\(held.count)")
    case "let go":
      held = []
      return .text("gone")
    case "print":
      print("one é\\ntwo")
      return .text("printed")
    default: return try await rules.call(source: source)
    }
  }
}

private enum RulesLibrary {
  static let table: LibraryTable = makeLibrary(
    exports: Export.encode(ruleSources.map { .source($0, digest: "") }),
    functions: [],
    open: { host in ExactApp.open(RulesApp.self, host: host) }
  )
}

@_cdecl("exact_library")
public func exactWasmLibrary() -> UnsafePointer<exact_library> {
  RulesLibrary.table.pointer
}

@_cdecl("exact_open")
public func exactWasmOpenEntry(_ host: UnsafePointer<exact_host>?) -> UnsafeMutableRawPointer? {
  exactWasmOpen(host, table: RulesLibrary.table.pointer)
}
`;

function resolveSwiftWasmTools() {
  const tc = process.env.EXACT_SWIFT_TOOLCHAIN;
  const sdk = process.env.EXACT_SWIFT_WASM_SDK;
  if (!tc || !sdk) return null;
  const swiftc = join(tc, 'usr/bin/swiftc');
  const sdkRoot = join(
    sdk.endsWith('.artifactbundle') ? sdk : join(sdk, 'swift-6.4.4-RELEASE_wasm.artifactbundle'),
    'swift-6.4.4-RELEASE_wasm/wasm32-unknown-wasip1',
  );
  return { swiftc, sdkRoot };
}

function encodeTextValue(s) {
  const w = new Writer();
  w.text(s);
  return w.buf.slice(0, w.length);
}

function encodeUnitValue() {
  const w = new Writer();
  w.unit();
  return w.buf.slice(0, w.length);
}

function decodeTextAnswer(bytes) {
  const r = new Reader(bytes);
  return r.readValue();
}

function createRuleHost(wasmMod) {
  const ops = [];
  const waiters = [];
  let repliesRef = null;

  const pushOp = (op) => {
    if (waiters.length > 0) {
      waiters.shift()(op);
    } else {
      ops.push(op);
    }
  };

  const nextOp = () =>
    new Promise((resolveOp, rejectOp) => {
      if (ops.length > 0) {
        resolveOp(ops.shift());
        return;
      }
      const timer = setTimeout(() => rejectOp(new Error('timed out waiting for library op')), 10_000);
      waiters.push((op) => {
        clearTimeout(timer);
        resolveOp(op);
      });
    });

  const carrier = start(wasmMod, (replies) => {
    repliesRef = replies;
    return {
      send() {},
      stop(token) {
        pushOp({ kind: 'http_cancel', token });
      },
      httpOpen(token, req) {
        pushOp({ kind: 'http_open', token, req });
      },
      httpRead(token) {
        pushOp({ kind: 'http_read', token });
      },
      httpBodyChunk(token, bytes, eof) {
        pushOp({ kind: 'http_body_chunk', token, bytes, eof });
      },
      wsConnect(token, req) {
        pushOp({ kind: 'ws_connect', token, req });
      },
      wsRead(token, credits) {
        pushOp({ kind: 'ws_read', token, credits });
      },
      wsClose(token, code, reason) {
        pushOp({ kind: 'ws_close', token, code, reason });
      },
      packageCall(token, item) {
        pushOp({ kind: 'pkg_call', token, item });
      },
      packageSubscribe(opening, subId, item) {
        pushOp({ kind: 'pkg_sub', opening, subId, item });
      },
      packageUnsubscribe(opening, subId) {
        pushOp({ kind: 'pkg_unsub', opening, subId });
      },
    };
  });

  const ask = (source, tables = []) => {
    const p = carrier.ask(source, EMPTY_ARGS, tables);
    return {
      id: p.id,
      answer: async () => decodeTextAnswer(await p),
    };
  };

  const openSocket = async () => {
    const op = await nextOp();
    expect(op.kind).toBe('ws_connect');
    repliesRef.giveWsEvent(op.token, { kind: 'opened', protocol: '', headers: [] });
    return op.token;
  };

  const sendMessage = async (token, text) => {
    const op = await nextOp();
    expect(op.kind).toBe('ws_read');
    repliesRef.giveWsEvent(token, {
      kind: 'message',
      msgKind: WS_TEXT,
      payload: new TextEncoder().encode(text),
    });
  };

  const head = (token, status) => {
    repliesRef.giveHttpEvent(token, { kind: 'head', status, headers: [] });
  };

  const chunk = (token, text, done) => {
    repliesRef.giveHttpEvent(token, {
      kind: 'chunk',
      bytes: text ? new TextEncoder().encode(text) : null,
      done,
    });
  };

  return {
    carrier,
    get replies() {
      return repliesRef;
    },
    ask,
    nextOp,
    openSocket,
    sendMessage,
    head,
    chunk,
  };
}

let scratchDir = null;
let wasmModule = null;
const tools = resolveSwiftWasmTools();

describe('Swift WebAssembly net_rules (all 12 rules of app-library/fixtures/net_rules.rs)', () => {
  beforeAll(async () => {
    if (!tools) return;
    scratchDir = mkdtempSync(join(tmpdir(), 'exact-swift-wasm-rules-'));
    const sdkSrcDir = join(ROOT, 'app-library/swift/Sources/ExactApp');
    const sdkSources = readdirSync(sdkSrcDir)
      .filter((f) => f.endsWith('.swift'))
      .sort()
      .map((f) => join(sdkSrcDir, f));
    const cInclude = join(ROOT, 'app-library/swift/Sources/CExactLibrary');
    const rulesSwift = join(ROOT, 'app-library/swift/fixture/src/Rules.swift');
    const entrySwift = join(scratchDir, 'RulesEntry.swift');
    writeFileSync(entrySwift, RULES_ENTRY_SWIFT);

    const mc = join(scratchDir, 'mc');
    const exactAppLib = join(scratchDir, 'libExactApp.a');
    const wasmOut = join(scratchDir, 'swift_rules.wasm');

    execFileSync(
      tools.swiftc,
      [
        '-swift-version', '6',
        '-enable-upcoming-feature', 'NonisolatedNonsendingByDefault',
        '-warnings-as-errors',
        '-target', 'wasm32-unknown-wasip1',
        '-sdk', join(tools.sdkRoot, 'WASI.sdk'),
        '-resource-dir', join(tools.sdkRoot, 'swift.xctoolchain/usr/lib/swift_static'),
        '-module-cache-path', mc,
        '-parse-as-library',
        '-I', cInclude,
        '-emit-library', '-static', '-emit-module',
        '-module-name', 'ExactApp',
        '-emit-module-path', join(scratchDir, 'ExactApp.swiftmodule'),
        '-O', '-whole-module-optimization',
        '-o', exactAppLib,
        ...sdkSources,
      ],
      { stdio: 'pipe' },
    );

    execFileSync(
      tools.swiftc,
      [
        '-swift-version', '6',
        '-enable-upcoming-feature', 'NonisolatedNonsendingByDefault',
        '-target', 'wasm32-unknown-wasip1',
        '-sdk', join(tools.sdkRoot, 'WASI.sdk'),
        '-resource-dir', join(tools.sdkRoot, 'swift.xctoolchain/usr/lib/swift_static'),
        '-static-stdlib',
        '-tools-directory', join(tools.sdkRoot, 'swift.xctoolchain/usr/bin'),
        '-Xclang-linker', '-resource-dir',
        '-Xclang-linker', join(tools.sdkRoot, 'swift.xctoolchain/usr/lib/clang'),
        '-Xclang-linker', '-mexec-model=reactor',
        '-Xlinker', '--gc-sections',
        '-Xlinker', '--strip-all',
        '-Xlinker', '-zstack-size=1048576',
        '-Xlinker', '--stack-first',
        '-Xlinker', '--global-base=1048576',
        '-Xlinker', '--export=exact_library',
        '-Xlinker', '--export=exact_reserve',
        '-Xlinker', '--export=exact_alloc',
        '-Xlinker', '--export=exact_free',
        '-Xlinker', '--export=exact_drop_view',
        '-Xlinker', '--export=exact_open',
        '-Xlinker', '--export=exact_turn',
        '-Xlinker', '--export=exact_release',
        '-Xlinker', '--export=exact_close',
        '-module-cache-path', mc,
        '-parse-as-library',
        '-I', cInclude,
        '-I', scratchDir,
        '-O', '-whole-module-optimization',
        rulesSwift,
        entrySwift,
        exactAppLib,
        '-o', wasmOut,
      ],
      { stdio: 'pipe' },
    );

    wasmModule = await adaptSwiftWasm(new WebAssembly.Module(readFileSync(wasmOut)));
  }, 120_000);

  afterAll(() => {
    if (scratchDir) rmSync(scratchDir, { recursive: true, force: true });
  });

  test('releases_more_tables_than_one_turn_takes', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const tables = Array.from({ length: 1_500 }, () => new Uint8Array(8));
      for (const held of ['1500', '3000', '4500']) {
        expect(await h.ask('hold', tables).answer()).toBe(held);
      }
      expect(await h.ask('let go').answer()).toBe('gone');
      expect(await h.ask('hold', tables).answer()).toBe('1500');
    } finally {
      h.carrier.close();
    }
  });

  test('print_writes_whole_lines_to_the_console', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    const log = spyOn(console, 'log').mockImplementation(() => {});
    try {
      expect(await h.ask('print').answer()).toBe('printed');
      expect(log.mock.calls).toEqual([['one é'], ['two']]);
    } finally {
      log.mockRestore();
      h.carrier.close();
    }
  });

  test('open_socket_outlives_its_call', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules open and keep');
      const sock = await h.openSocket();
      await new Promise((r) => setTimeout(r, 15));
      h.carrier.drop(a.id);
      const b = h.ask('rules read kept');
      await h.sendMessage(sock, 'still here');
      expect(await b.answer()).toBe('still here');
    } finally {
      h.carrier.close();
    }
  });

  test('connecting_socket_closes_with_its_call', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules open and keep');
      const conn = await h.nextOp();
      expect(conn.kind).toBe('ws_connect');
      h.carrier.drop(a.id);
      const closed = await h.nextOp();
      expect(closed.kind).toBe('ws_close');
      expect(closed.token.socket).toBe(conn.token.socket);
    } finally {
      h.carrier.close();
    }
  });

  test('two_tasks_read_one_socket', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules two socket readers');
      const sock = await h.openSocket();
      await h.sendMessage(sock, 'one');
      await h.sendMessage(sock, 'two');
      expect(await a.answer()).toBe('one two');
    } finally {
      h.carrier.close();
    }
  });

  test('two_tasks_read_one_reply', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules two reply readers');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.head(req.token, 200);
      await new Promise((r) => setTimeout(r, 15));
      h.chunk(req.token, 'one', false);
      const read2 = await h.nextOp();
      expect(read2.kind).toBe('http_read');
      h.chunk(req.token, 'two', false);
      expect(await a.answer()).toBe('one two');
    } finally {
      h.carrier.close();
    }
  });

  test('stopped_read_leaves_the_reply_open', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules stopped read');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.head(req.token, 200);
      // Let both 1 ms timers (readBriefly + sleep(1)) expire before delivering chunk.
      await new Promise((r) => setTimeout(r, 30));
      h.chunk(req.token, 'later', false);
      expect(await a.answer()).toBe('later');
      const cancel = await h.nextOp();
      expect(cancel.kind).toBe('http_cancel');
      expect(cancel.token.request).toBe(req.token.request);
    } finally {
      h.carrier.close();
    }
  });

  test('time_limit_loses_no_bytes', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules read in time');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.head(req.token, 200);
      await new Promise((r) => setTimeout(r, 20));
      h.chunk(req.token, 'in time', true);
      expect(await a.answer()).toBe('in time');
    } finally {
      h.carrier.close();
    }
  });

  test('reply_that_ends_first_ends_the_upload', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules refused upload');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.head(req.token, 413);
      h.chunk(req.token, '', true);
      expect(await a.answer()).toBe('413 E_CLOSED E_CLOSED');
    } finally {
      h.carrier.close();
    }
  });

  test('closed_upload_ends_a_waiting_send', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules closed upload');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.head(req.token, 200);
      const eof = await h.nextOp();
      expect(eof.kind).toBe('http_body_chunk');
      expect(eof.eof).toBe(true);
      h.chunk(req.token, '', true);
      expect(await a.answer()).toBe('200 E_INVALID');
    } finally {
      h.carrier.close();
    }
  });

  test('package_bytes_travel_beside_the_value', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules package bytes');
      const op = await h.nextOp();
      expect(op.kind).toBe('pkg_call');
      expect(decodeTextAnswer(op.item.argsBytes)).toEqual(['@0']);
      expect(new TextDecoder().decode(op.item.views[0])).toBe('to');
      h.replies.givePackage(op.token, {
        ok: true,
        value: encodeTextValue('@0'),
        views: [new TextEncoder().encode('back')],
      });
      expect(await a.answer()).toBe('back');
    } finally {
      h.carrier.close();
    }
  });

  test('package_events_wait_for_a_reader', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules package events');
      const sub = await h.nextOp();
      expect(sub.kind).toBe('pkg_sub');
      const call = await h.nextOp();
      expect(call.kind).toBe('pkg_call');
      h.replies.pushPackageEvent(sub.opening, {
        subId: sub.subId,
        kind: PKG_EVENT_ITEM,
        payload: encodeTextValue('a'),
        views: [],
      });
      h.replies.pushPackageEvent(sub.opening, {
        subId: sub.subId,
        kind: PKG_EVENT_ITEM,
        payload: encodeTextValue('b'),
        views: [],
      });
      h.replies.pushPackageEvent(sub.opening, {
        subId: sub.subId,
        kind: PKG_EVENT_ERROR,
        payload: encodeTextValue('gone'),
        views: [],
        code: 'E_GONE',
        message: 'gone',
      });
      h.replies.givePackage(call.token, {
        ok: true,
        value: encodeUnitValue(),
        views: [],
      });
      expect(await a.answer()).toBe('a b E_GONE');
    } finally {
      h.carrier.close();
    }
  });

  test('stopped_event_read_still_unsubscribes', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules stopped event');
      const sub = await h.nextOp();
      expect(sub.kind).toBe('pkg_sub');
      await new Promise((r) => setTimeout(r, 30));
      h.replies.pushPackageEvent(sub.opening, {
        subId: sub.subId,
        kind: PKG_EVENT_ITEM,
        payload: encodeTextValue('later'),
        views: [],
      });
      expect(await a.answer()).toBe('later');
      const unsub = await h.nextOp();
      expect(unsub.kind).toBe('pkg_unsub');
      expect(unsub.subId).toBe(sub.subId);
    } finally {
      h.carrier.close();
    }
  });

  test('errors_have_the_same_codes', async () => {
    if (!wasmModule) return;
    const h = createRuleHost(wasmModule);
    try {
      const a = h.ask('rules http error');
      const req = await h.nextOp();
      expect(req.kind).toBe('http_open');
      h.replies.giveHttpEvent(req.token, {
        kind: 'failed',
        errorKind: NET_ERR_UNSENT,
        reason: 'no server has it',
      });
      expect(await a.answer()).toBe('E_NETWORK unsent');

      const b = h.ask('rules socket error');
      const conn = await h.nextOp();
      expect(conn.kind).toBe('ws_connect');
      h.replies.giveWsEvent(conn.token, {
        kind: 'failed',
        errorKind: NET_ERR_OTHER,
        reason: 'refused',
        status: 403,
        headers: [],
      });
      expect(await b.answer()).toBe('E_SOCKET http status 403');

      const c = h.ask('rules transfer error');
      // On the web carrier, WORK_TRANSFER is refused synchronously with E_UNSUPPORTED.
      expect(await c.answer()).toBe('E_UNSUPPORTED other');
    } finally {
      h.carrier.close();
    }
  });
});
