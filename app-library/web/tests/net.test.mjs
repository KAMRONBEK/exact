// Step 5b web tests: streaming >16 MiB fetch replies, streaming uploads, OPFS file transfers,
// method-override write safety & grant checks (Known Fault #2), upload transfers,
// and browser WebSocket round-trip & browser-limit refusals.
import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import {
  TRANSFER_START_UPLOAD,
  TRANSFER_CANCEL,
  TRANSFER_STATUS,
  TRANSFER_FORGET,
  TRANSFER_LIST,
} from '../abi.mjs';
import { createOpfsStore } from '../services.mjs';
import { LibraryFailure, createWebNetService, start } from '../carrier.mjs';
import {
  ROOT,
  buildRustWasm,
  decodeValue,
  encodeArgs,
  text,
} from './support.mjs';

let mod;
let server;
let baseUrl;
let wsUrl;
let serverHits = 0;

beforeAll(async () => {
  mod = await buildRustWasm(
    join(ROOT, 'app-library/web/tests/net_fixture.rs'),
    'exact_library_net_fixture',
  );
  const bigChunk = new Uint8Array(1024 * 1024).fill(65); // 1 MiB
  const filePayload = new Uint8Array(100_000);
  for (let i = 0; i < filePayload.length; i++) filePayload[i] = i % 251;

  server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(req, srv) {
      const url = new URL(req.url);
      if (url.pathname === '/ws') {
        const reqProto = req.headers.get('sec-websocket-protocol');
        const chosen = reqProto ? reqProto.split(',')[0].trim() : undefined;
        const ok = srv.upgrade(req, {
          data: { mode: 'echo' },
          headers: chosen ? { 'Sec-WebSocket-Protocol': chosen } : undefined,
        });
        return ok ? undefined : new Response('upgrade failed', { status: 400 });
      }
      if (url.pathname === '/ws-50') {
        const ok = srv.upgrade(req, { data: { mode: 'fifty' } });
        return ok ? undefined : new Response('upgrade failed', { status: 400 });
      }
      serverHits++;
      if (url.pathname === '/slow') {
        await new Promise((r) => setTimeout(r, 400));
        return new Response('late', { status: 200 });
      }
      if (url.pathname === '/not-found') {
        return new Response('404 body should not overwrite', { status: 404 });
      }
      if (url.pathname === '/big') {
        // 20 MiB (> 16 MiB old web cap!) streamed in 20 x 1 MiB chunks.
        let sent = 0;
        const stream = new ReadableStream({
          pull(controller) {
            if (sent >= 20) {
              controller.close();
              return;
            }
            sent++;
            controller.enqueue(bigChunk);
          },
        });
        return new Response(stream, { status: 200 });
      }
      if (url.pathname === '/echo-upload') {
        const body = await req.text();
        return new Response(body, { status: 200 });
      }
      if (url.pathname === '/file-up') {
        const bytes = new Uint8Array(await req.arrayBuffer());
        const ok = bytes.byteLength === filePayload.byteLength
          && bytes.every((b, idx) => b === filePayload[idx]);
        return new Response(ok ? 'ok' : `bad:${bytes.byteLength}`, { status: 200 });
      }
      if (url.pathname === '/file-range') {
        const bytes = new Uint8Array(await req.arrayBuffer());
        const ok = bytes.byteLength === 4000
          && bytes.every((b, idx) => b === filePayload[1000 + idx]);
        return new Response(ok ? 'range' : `bad:${bytes.byteLength}`, { status: 200 });
      }
      if (url.pathname === '/file-down') {
        return new Response(filePayload, { status: 200 });
      }
      if (url.pathname === '/override') {
        return new Response(req.headers.get('x-http-method-override') ?? '', { status: 200 });
      }
      return new Response('not found', { status: 404 });
    },
    websocket: {
      open(ws) {
        if (ws.data?.mode === 'fifty') {
          for (let i = 0; i < 50; i++) ws.send(`m-${i}`);
          ws.close(1000, 'done-50');
        }
      },
      message(ws, message) {
        if (ws.data?.mode === 'echo') ws.send(message);
      },
    },
  });
  baseUrl = `http://127.0.0.1:${server.port}`;
  wsUrl = `ws://127.0.0.1:${server.port}/ws`;
}, 120_000);

afterAll(() => {
  server?.stop(true);
});

describe('Step 5b web streaming HTTP, OPFS files, method-override safety, and WebSockets', () => {
  test('streams >16 MiB replies through open() and send() without hitting the 16 MiB batch cap', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: (u) => u.origin === baseUrl,
        allowWs: () => false,
      }),
    );
    try {
      const n1 = decodeValue(await carrier.ask('bigStream', encodeArgs([text(`${baseUrl}/big`)])));
      expect(n1.value).toBe(20 * 1024 * 1024);

      const n2 = decodeValue(await carrier.ask('bigSend', encodeArgs([text(`${baseUrl}/big`)])));
      expect(n2.value).toBe(20 * 1024 * 1024);
    } finally {
      carrier.close();
    }
  });

  test('streams chunked upload bodies and performs OPFS file upload/range/download', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: (u) => u.origin === baseUrl,
        allowWs: () => false,
      }),
    );
    try {
      const echoed = decodeValue(
        await carrier.ask('streamUpload', encodeArgs([text(`${baseUrl}/echo-upload`)])),
      );
      expect(echoed.value).toBe('hello web-stream');

      const rt = decodeValue(
        await carrier.ask(
          'fileRoundtrip',
          encodeArgs([
            text(`${baseUrl}/file-up`),
            text(`${baseUrl}/file-range`),
            text(`${baseUrl}/file-down`),
          ]),
        ),
      );
      expect(rt.value).toBe('ok|range|100000');
    } finally {
      carrier.close();
    }
  });

  test('file uploads read only a granted handle, a live object URL or a private path', async () => {
    const files = createOpfsStore();
    const file = new File(['abcdef'], 'part.txt');
    const url = URL.createObjectURL(file);
    try {
      for (const source of [file, {getFile: async () => file}, url]) {
        expect(await (await files.openReadBlob(source, 1, 3)).text()).toBe('bcd');
        expect(await (await files.openReadBlob(source, 4)).text()).toBe('ef');
        expect(await (await files.openReadBlob(source, 6, 0)).text()).toBe('');
        await expect(files.openReadBlob(source, 1, 6)).rejects.toThrow('remaining bytes');
        await expect(files.openReadBlob(source, 0.5)).rejects.toThrow('whole number');
      }
    } finally {
      URL.revokeObjectURL(url);
    }
    await expect(files.openReadBlob(url)).rejects.toThrow('picked file');
    for (const path of ['/etc/hosts', '../other', 'file:///other', 'https://denied.invalid/']) {
      await expect(files.openReadBlob(path)).rejects.toThrow('private');
    }
  });

  test('Known Fault #2: GET with X-HTTP-Method-Override enforces method grants and counts as a write', async () => {
    const hitsBefore = serverHits;
    const readOnly = start(
      mod,
      createWebNetService({
        allowHttp: (u, m) => u.origin === baseUrl && m === 'GET',
        allowWs: () => false,
      }),
    );
    try {
      // GET + X-HTTP-Method-Override: DELETE must be refused on a GET-only grant before hitting server!
      await expect(
        readOnly.ask('overrideGet', encodeArgs([text(`${baseUrl}/override`), text('DELETE')])),
      ).rejects.toThrow(/Grant net\.fetch/);
      expect(serverHits).toBe(hitsBefore);

      // GET + X-HTTP-Method-Override: GET is still permitted.
      const ok = decodeValue(
        await readOnly.ask('overrideGet', encodeArgs([text(`${baseUrl}/override`), text('GET')])),
      );
      expect(ok.value).toBe('200:GET');
    } finally {
      readOnly.close();
    }

    // Crashing after GET with X-HTTP-Method-Override: POST must produce unknown=true (write!).
    const rw = start(
      mod,
      createWebNetService({
        allowHttp: (u) => u.origin === baseUrl,
        allowWs: () => false,
      }),
    );
    try {
      let caught = null;
      try {
        await rw.ask('overrideThenCrash', encodeArgs([text(`${baseUrl}/override`)]));
      } catch (err) {
        caught = err;
      }
      expect(caught).toBeInstanceOf(LibraryFailure);
      expect(caught.unknown).toBe(true);
    } finally {
      rw.close();
    }
  });

  test('a trap after a transfer can leave an upload on the server', async () => {
    const carrier = start(mod, createWebNetService({ allowHttp: url => url.origin === baseUrl }));
    const file = URL.createObjectURL(new File(['bytes'], 'clip'));
    try {
      const args = encodeArgs([text(`${baseUrl}/echo-upload`), text(file)]);
      await expect(carrier.ask('uploadThenCrash', args)).rejects.toMatchObject({ unknown: true });
    } finally {
      URL.revokeObjectURL(file);
      carrier.close();
    }
  });

  test('only an admitted transfer can open a file and cancellation ends its read', async () => {
    const replies = new Map();
    const reads = [];
    const net = createWebNetService({ allowHttp: url => url.origin === baseUrl })({
      giveService(token, kind, reply) { replies.set(token.request, reply); },
    }, {
      openReadBlob(path, start, length, signal) {
        reads.push(path);
        return new Promise((_, reject) => {
          signal.addEventListener('abort', () => reject(signal.reason), { once: true });
        });
      },
    });
    const op = async (request, action, url = baseUrl) => {
      await net.transfer({ opening: 1, request }, {
        action, transferId: 'clip', extra: ['PUT', url, [], 'clip.bin'],
      });
      return replies.get(request);
    };
    expect((await op(1, TRANSFER_START_UPLOAD, 'https://denied.invalid')).code).toBe('E_DENIED');
    const pending = op(2, TRANSFER_START_UPLOAD);
    expect((await op(3, TRANSFER_START_UPLOAD)).code).toBe('E_ALREADY_RUNNING');
    expect((await op(4, TRANSFER_FORGET)).value).toBe(false);
    expect((await op(5, TRANSFER_LIST)).value[0][4]).toBe('running');
    expect((await op(6, TRANSFER_CANCEL)).value).toBe(true);
    expect((await pending).code).toBe('E_CANCELLED');
    expect((await op(7, TRANSFER_STATUS)).value.some[4]).toBe('cancelled');
    expect((await op(8, TRANSFER_FORGET)).value).toBe(true);
    expect((await op(9, TRANSFER_STATUS)).value).toBeNull();
    expect(reads).toEqual(['clip.bin']);
  });

  test('refuses background HTTP downloads on the web', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: (u) => u.origin === baseUrl,
        allowWs: () => false,
      }),
    );
    try {
      let caught = null;
      try {
        await carrier.ask('tryBgTransfer', encodeArgs([text(`${baseUrl}/file-down`)]));
      } catch (err) {
        caught = err;
      }
      expect(caught).toBeInstanceOf(LibraryFailure);
      expect(caught.code).toBe('E_UNSUPPORTED');
      expect(caught.message).toContain('cannot keep HTTP transfers running');
    } finally {
      carrier.close();
    }
  });

  test('WebSocket round-trips text/binary/subprotocol/close and refuses custom headers and ping', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: () => false,
        allowWs: (u) => u.origin === `ws://127.0.0.1:${server.port}`,
      }),
    );
    try {
      const rt = decodeValue(await carrier.ask('wsRoundtrip', encodeArgs([text(wsUrl)])));
      expect(rt.value).toBe('chat.v2|hello ws|[1, 2, 3, 4]|4001:bye-web');

      await expect(
        carrier.ask('wsWithHeader', encodeArgs([text(wsUrl)])),
      ).rejects.toThrow(/cannot send custom upgrade headers/);

      await expect(
        carrier.ask('wsPing', encodeArgs([text(wsUrl)])),
      ).rejects.toThrow(/cannot send application pings/);
    } finally {
      carrier.close();
    }
  });

  test('delivers all 50 WebSocket messages before close to a 20ms slow reader (Item 19)', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: () => false,
        allowWs: (u) => u.origin === `ws://127.0.0.1:${server.port}`,
      }),
    );
    try {
      const res = decodeValue(
        await carrier.ask('wsFiftySlow', encodeArgs([text(`ws://127.0.0.1:${server.port}/ws-50`)])),
      );
      expect(res.value).toBe('50:true:1000');
    } finally {
      carrier.close();
    }
  });

  test('a read without a count takes what has arrived, and a counted one its count', () => {
    const browserSocket = globalThis.WebSocket;
    let socket;
    globalThis.WebSocket = class extends EventTarget {
      constructor() {
        super();
        socket = this;
      }
    };
    try {
      const sizes = [];
      const giveWsEvent = (_, event) => event.kind === 'message' && sizes.push(event.payload.byteLength);
      const net = createWebNetService({ allowWs: () => true })({ giveWsEvent }, null);
      const token = { opening: 1, socket: 1 };
      const receive = (size) =>
        socket.dispatchEvent(new MessageEvent('message', { data: new ArrayBuffer(size) }));
      const taken = (credits) => {
        net.wsRead(token, credits);
        return sizes.splice(0).length;
      };
      net.wsConnect(token, { url: 'ws://127.0.0.1/', headers: [], protocols: [] });
      socket.dispatchEvent(new Event('open'));
      for (let i = 0; i < 300; i++) receive(1);
      expect([taken(2), taken(null), taken(null), taken(null)]).toEqual([2, 256, 42, 0]);
      for (let i = 0; i < 3; i++) receive(3 << 20);
      // The read that found nothing took the first message alone.
      expect(sizes.splice(0)).toEqual([3 << 20]);
      expect([taken(null), taken(null)]).toEqual([1, 1]);
    } finally {
      globalThis.WebSocket = browserSocket;
    }
  });

  test('does not overwrite file on 404 save_to_file, emits progress, reports ErrorKind, and rejects bad file range', async () => {
    const carrier = start(
      mod,
      createWebNetService({
        allowHttp: (u) => u.origin === baseUrl,
        allowWs: () => false,
      }),
    );
    try {
      const s404 = decodeValue(
        await carrier.ask('saveFile404', encodeArgs([text(`${baseUrl}/not-found`)])),
      );
      expect(s404.value).toBe('404:0:original');

      const prog = decodeValue(
        await carrier.ask('progressCheck', encodeArgs([text(`${baseUrl}/file-down`)])),
      );
      const [written, count, maxDl] = prog.value.split(':').map(Number);
      expect(written).toBe(100_000);
      expect(count).toBeGreaterThan(0);
      expect(maxDl).toBe(100_000);

      const kinds = decodeValue(
        await carrier.ask(
          'errorKinds',
          encodeArgs([text('https://denied.example.test/x'), text(`${baseUrl}/slow`)]),
        ),
      );
      expect(kinds.value).toBe('RefusedByGrant|Timeout');

      const range = decodeValue(
        await carrier.ask('badRange', encodeArgs([text(`${baseUrl}/file-up`)])),
      );
      expect(range.value).toBe('err:InvalidInput');
    } finally {
      carrier.close();
    }
  });
});
