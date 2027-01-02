// Step 5b web networking for compiled app libraries: streaming fetch replies (no 16 MiB cap),
// streaming request bodies, private and picked files, method-override write safety, and browser
// WebSockets (LLP 1279 step 5b, P12, P15).

import {
  EVENT_HTTP_HEAD,
  EVENT_HTTP_CHUNK,
  EVENT_HTTP_BODY_WANT,
  EVENT_HTTP_FAILED,
  EVENT_HTTP_FILE_DONE,
  EVENT_TRANSFER_RESULT,
  EVENT_TRANSFER_EVENT,
  TRANSFER_EVENT_COMPLETED,
  TRANSFER_EVENT_FAILED,
  TRANSFER_EVENT_CANCELLED,
  EVENT_HTTP_PROGRESS,
  EVENT_WS_OPENED,
  EVENT_WS_MESSAGE,
  EVENT_WS_SENT,
  EVENT_WS_CLOSED,
  EVENT_WS_FAILED,
  WORK_HTTP_OPEN,
  WORK_HTTP_READ,
  WORK_HTTP_BODY_CHUNK,
  WORK_HTTP_CANCEL,
  WORK_TRANSFER,
  TRANSFER_START_UPLOAD,
  TRANSFER_LIST,
  TRANSFER_CANCEL,
  TRANSFER_STATUS,
  TRANSFER_FORGET,
  WORK_WS_CONNECT,
  WORK_WS_SEND,
  WORK_WS_READ,
  WORK_WS_CLOSE,
  TAG_BOOL,
  TAG_NONE,
  TAG_SOME,
  TAG_LIST,
  HTTP_BODY_NONE,
  HTTP_BODY_BYTES,
  HTTP_BODY_STREAM,
  HTTP_BODY_FILE,
  HTTP_RESPONSE_STREAM,
  HTTP_RESPONSE_FILE,
  NET_ERR_OTHER,
  NET_ERR_TIMEOUT,
  NET_ERR_NO_CONNECTION,
  NET_ERR_UNSENT,
  NET_ERR_NAME_NOT_FOUND,
  NET_ERR_TLS,
  NET_ERR_REFUSED_BY_GRANT,
  NET_ERR_CANCELLED,
  NET_ERR_INVALID_INPUT,
  NET_ERR_PROTOCOL,
} from './abi.mjs';
import { asBytes, scheduleChunkedTimeout } from './services.mjs';

export const WEB_REFUSAL_BACKGROUND_TRANSFER =
  'A web page cannot keep HTTP transfers running after the tab closes; stream with fetch while open or use a native host.';
export const WEB_REFUSAL_WS_HEADERS =
  'The browser WebSocket API cannot send custom upgrade headers; pass authentication in the URL or subprotocol.';
export const WEB_REFUSAL_WS_PING =
  'The browser WebSocket API manages ping and pong frames itself and cannot send application pings.';

const UTF8_ENCODE = new TextEncoder();

const FORBIDDEN_HEADER =
  /^(accept-charset|accept-encoding|access-control-request-headers|access-control-request-method|connection|content-length|cookie|cookie2|date|dnt|expect|host|keep-alive|origin|referer|set-cookie|te|trailer|transfer-encoding|upgrade|via|proxy-.*|sec-.*)$/;
const METHOD_OVERRIDE_HEADER = /^(x-http-method|x-http-method-override|x-method-override)$/;
const FORBIDDEN_METHOD = /^(CONNECT|TRACE|TRACK)$/;
const METHOD_TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Z]+$/;

/** Maximum single chunk passed across one Wasm turn (well under the 16 MiB batch cap). */
const MAX_STREAM_CHUNK = 4 << 20;
const UPLOAD_WANT_BYTES = 256 * 1024;
/** What one read of a WebSocket without a count takes, if more than one message has arrived. */
const READ_MESSAGES = 256;
const READ_BYTES = 4 << 20;

/**
 * Extracts every effective uppercased HTTP method from `X-HTTP-Method`, `X-HTTP-Method-Override`,
 * and `X-Method-Override` headers so method-restricted grants and write tracking enforce overrides.
 */
export function overrideMethods(headers) {
  const out = [];
  if (!headers) return out;
  for (const [name, value] of headers) {
    if (METHOD_OVERRIDE_HEADER.test(String(name).toLowerCase())) {
      for (const part of String(value).split(',')) {
        const tok = part.trim().toUpperCase();
        if (tok.length > 0) out.push(tok);
      }
    }
  }
  return out;
}

/** True when a request must be treated as a write (non-GET/HEAD method or method override). */
export function isWriteHttp(method, headers) {
  const upper = String(method).toUpperCase();
  if (upper !== 'GET' && upper !== 'HEAD') return true;
  return overrideMethods(headers).some((m) => m !== 'GET' && m !== 'HEAD');
}

function readOptWhole(reader, expectWhole) {
  const tag = reader.u8();
  if (tag === TAG_NONE) return null;
  if (tag === TAG_SOME) return expectWhole();
  throw new Error('wrong optional whole number');
}

function readOptView(reader, views, expectWhole) {
  const tag = reader.u8();
  if (tag === TAG_NONE) return null;
  if (tag === TAG_SOME) {
    const place = expectWhole();
    if (place >= views.length) throw new Error('view index out of range');
    return views[place];
  }
  throw new Error('wrong optional view');
}

function readHeaders(reader, expectText) {
  if (reader.u8() !== TAG_LIST) throw new Error('wrong headers list');
  const count = reader.u32();
  if (count > reader.left()) throw new Error('truncated headers');
  const headers = [];
  for (let i = 0; i < count; i++) {
    if (reader.u8() !== TAG_LIST || reader.u32() !== 2) throw new Error('wrong header pair');
    headers.push([expectText(), expectText()]);
  }
  return headers;
}

function readStrings(reader, expectText) {
  if (reader.u8() !== TAG_LIST) throw new Error('wrong string list');
  const count = reader.u32();
  if (count > reader.left()) throw new Error('truncated string list');
  const out = [];
  for (let i = 0; i < count; i++) out.push(expectText());
  return out;
}

/** Decodes Step 5b streaming HTTP, transfer, and WebSocket work records. */
export function decodeNetWork(kind, fields, reader, views, expectWhole, expectText) {
  switch (kind) {
    case WORK_HTTP_OPEN: {
      if (fields !== 10) throw new Error('wrong http_open record');
      const call = expectWhole();
      const request = expectWhole();
      const method = expectText();
      const url = expectText();
      const headers = readHeaders(reader, expectText);
      if (reader.u8() !== TAG_LIST) throw new Error('wrong body spec');
      const bFields = reader.u32();
      if (bFields === 0) throw new Error('empty body spec');
      const bodyKind = expectWhole();
      let body;
      if (bodyKind === HTTP_BODY_NONE && bFields === 1) {
        body = { kind: bodyKind };
      } else if (bodyKind === HTTP_BODY_BYTES && bFields === 2) {
        const place = expectWhole();
        if (place >= views.length) throw new Error('view index out of range');
        body = { kind: bodyKind, bytes: views[place] };
      } else if (bodyKind === HTTP_BODY_STREAM && bFields === 2) {
        body = { kind: bodyKind, length: readOptWhole(reader, expectWhole) };
      } else if (bodyKind === HTTP_BODY_FILE && bFields === 4) {
        body = {
          kind: bodyKind,
          path: expectText(),
          start: expectWhole(),
          length: readOptWhole(reader, expectWhole),
        };
      } else {
        throw new Error('invalid body spec');
      }
      if (reader.u8() !== TAG_LIST) throw new Error('wrong response spec');
      const rFields = reader.u32();
      if (rFields === 0) throw new Error('empty response spec');
      const respKind = expectWhole();
      let response;
      if (respKind === HTTP_RESPONSE_STREAM && rFields === 1) {
        response = { kind: respKind };
      } else if (respKind === HTTP_RESPONSE_FILE && rFields === 2) {
        response = { kind: respKind, path: expectText() };
      } else {
        throw new Error('invalid response spec');
      }
      const timeout = readOptWhole(reader, expectWhole);
      if (reader.u8() !== TAG_BOOL) throw new Error('wrong report_progress bool');
      const reportProgress = reader.u8() !== 0;
      return {
        kind,
        call,
        request,
        requestObj: { method, url, headers, body, response, timeout, reportProgress },
      };
    }
    case WORK_HTTP_READ:
      if (fields !== 2) throw new Error('wrong http_read record');
      return { kind, request: expectWhole() };
    case WORK_HTTP_BODY_CHUNK: {
      if (fields !== 4) throw new Error('wrong http_body_chunk record');
      const request = expectWhole();
      const bytes = readOptView(reader, views, expectWhole);
      if (reader.u8() !== TAG_BOOL) throw new Error('wrong eof bool');
      const eof = reader.u8() !== 0;
      return { kind, request, bytes, eof };
    }
    case WORK_HTTP_CANCEL:
      if (fields !== 2) throw new Error('wrong http_cancel record');
      return { kind, request: expectWhole() };
    case WORK_TRANSFER: {
      if (fields !== 6) throw new Error('wrong transfer record');
      return {
        kind,
        call: expectWhole(),
        request: expectWhole(),
        action: expectWhole(),
        transferId: expectText(),
        extra: reader.readValue(2),
      };
    }
    case WORK_WS_CONNECT: {
      if (fields !== 6) throw new Error('wrong ws_connect record');
      return {
        kind,
        call: expectWhole(),
        socket: expectWhole(),
        requestObj: {
          url: expectText(),
          headers: readHeaders(reader, expectText),
          protocols: readStrings(reader, expectText),
        },
      };
    }
    case WORK_WS_SEND: {
      if (fields !== 5) throw new Error('wrong ws_send record');
      return {
        kind,
        socket: expectWhole(),
        seq: expectWhole(),
        msgKind: expectWhole(),
        payload: readOptView(reader, views, expectWhole),
      };
    }
    case WORK_WS_READ:
      if (fields === 2) return { kind, socket: expectWhole(), credits: null };
      if (fields !== 3) throw new Error('wrong ws_read record');
      return { kind, socket: expectWhole(), credits: expectWhole() };
    case WORK_WS_CLOSE:
      if (fields !== 4) throw new Error('wrong ws_close record');
      return { kind, socket: expectWhole(), code: expectWhole(), reason: expectText() };
    default:
      return null;
  }
}

/** Encodes a Step 5b HTTP stream, transfer, or WebSocket event into an `Events` batch. */
export function writeNetEvent(events, kind, p, handleFn) {
  switch (kind) {
    case EVENT_HTTP_HEAD: {
      const headers = p.headers ?? [];
      events.begin(EVENT_HTTP_HEAD, 3);
      events.writer.number(p.request);
      events.writer.number(p.status);
      events.writer.list(headers.length);
      for (const [k, v] of headers) {
        events.writer.list(2);
        events.writer.text(String(k));
        events.writer.text(String(v));
      }
      break;
    }
    case EVENT_HTTP_CHUNK: {
      events.begin(EVENT_HTTP_CHUNK, 3);
      events.writer.number(p.request);
      if (p.bytes != null && p.bytes.byteLength > 0) {
        events.writer.some();
        events.addView(handleFn(), asBytes(p.bytes));
      } else {
        events.writer.none();
      }
      events.writer.bool(Boolean(p.done));
      break;
    }
    case EVENT_HTTP_BODY_WANT:
      events.begin(EVENT_HTTP_BODY_WANT, 2);
      events.writer.number(p.request);
      events.writer.number(p.maxBytes);
      break;
    case EVENT_HTTP_FILE_DONE:
      events.begin(EVENT_HTTP_FILE_DONE, 2);
      events.writer.number(p.request);
      events.writer.number(p.bytesWritten);
      break;
    case EVENT_HTTP_PROGRESS:
      events.begin(EVENT_HTTP_PROGRESS, 4);
      events.writer.number(p.request);
      events.writer.number(p.upload ? 0 : 1);
      events.writer.number(p.bytesDone);
      if (p.bytesTotal != null) {
        events.writer.some();
        events.writer.number(p.bytesTotal);
      } else {
        events.writer.none();
      }
      break;
    case EVENT_HTTP_FAILED:
      events.begin(EVENT_HTTP_FAILED, 3);
      events.writer.number(p.request);
      events.writer.number(p.errorKind ?? 0);
      events.writer.text(String(p.reason));
      break;
    case EVENT_TRANSFER_RESULT:
      events.begin(EVENT_TRANSFER_RESULT, 5);
      events.writer.number(p.request);
      events.writer.bool(Boolean(p.ok));
      events.writer.value(p.ok ? p.value : undefined);
      events.writer.text(p.code ?? '');
      events.writer.text(p.message ?? '');
      if (p.event) {
        events.begin(EVENT_TRANSFER_EVENT, 8);
        for (const field of p.event) events.writer.value(field);
      }
      break;
    case EVENT_WS_OPENED: {
      const headers = p.headers ?? [];
      events.begin(EVENT_WS_OPENED, 3);
      events.writer.number(p.socket);
      events.writer.text(String(p.protocol ?? ''));
      events.writer.list(headers.length);
      for (const [k, v] of headers) {
        events.writer.list(2);
        events.writer.text(String(k));
        events.writer.text(String(v));
      }
      break;
    }
    case EVENT_WS_MESSAGE:
      events.begin(EVENT_WS_MESSAGE, 3);
      events.writer.number(p.socket);
      events.writer.number(p.msgKind);
      if (p.payload != null && p.payload.byteLength > 0) {
        events.writer.some();
        events.addView(handleFn(), asBytes(p.payload));
      } else {
        events.writer.none();
      }
      break;
    case EVENT_WS_SENT:
      events.begin(EVENT_WS_SENT, 4);
      events.writer.number(p.socket);
      events.writer.number(p.seq);
      events.writer.bool(Boolean(p.ok));
      events.writer.text(String(p.reason ?? ''));
      break;
    case EVENT_WS_CLOSED:
      events.begin(EVENT_WS_CLOSED, 4);
      events.writer.number(p.socket);
      events.writer.number(p.code);
      events.writer.text(String(p.reason ?? ''));
      events.writer.bool(Boolean(p.clean));
      break;
    case EVENT_WS_FAILED: {
      const headers = p.headers ?? [];
      events.begin(EVENT_WS_FAILED, 5);
      events.writer.number(p.socket);
      events.writer.number(p.errorKind ?? 0);
      events.writer.text(String(p.reason ?? ''));
      if (p.status != null) {
        events.writer.some();
        events.writer.number(p.status);
      } else {
        events.writer.none();
      }
      events.writer.list(headers.length);
      for (const [k, v] of headers) {
        events.writer.list(2);
        events.writer.text(String(k));
        events.writer.text(String(v));
      }
      break;
    }
  }
}

function classifyWebError(err, timedOut, received) {
  if (timedOut) return NET_ERR_TIMEOUT;
  if (err?.kind === 'Network') return NET_ERR_NO_CONNECTION;
  if (err?.kind === 'Unsent') return received ? NET_ERR_NO_CONNECTION : NET_ERR_UNSENT;
  if (err?.code === 'E_INVALID') return NET_ERR_INVALID_INPUT;
  if (err?.name === 'AbortError') return NET_ERR_CANCELLED;
  const msg = String(err?.message ?? err ?? '').toLowerCase();
  if (msg.includes('timed out') || msg.includes('timeout')) return NET_ERR_TIMEOUT;
  if (msg.includes('certificate') || msg.includes('tls') || msg.includes('ssl')) return NET_ERR_TLS;
  if (msg.includes('dns') || msg.includes('enotfound') || msg.includes('name not resolved')) {
    return NET_ERR_NAME_NOT_FOUND;
  }
  if (
    err instanceof TypeError
    || msg.includes('failed to fetch')
    || msg.includes('network')
    || msg.includes('econnrefused')
    || msg.includes('connection')
  ) {
    return NET_ERR_NO_CONNECTION;
  }
  return NET_ERR_OTHER;
}

function uncompressedContentLength(headers) {
  if (!headers) return null;
  const enc = headers.get('content-encoding');
  if (enc && enc.trim().toLowerCase() !== 'identity') return null;
  const cl = headers.get('content-length');
  if (!cl) return null;
  const n = Number(cl.trim());
  return Number.isSafeInteger(n) && n >= 0 ? n : null;
}

function validateHttpRequest(req, allowHttp) {
  let target;
  try {
    target = new URL(req.url, globalThis.location?.href);
  } catch {
    return { error: `Invalid URL: ${req.url}`, errorKind: NET_ERR_INVALID_INPUT };
  }
  if (target.protocol !== 'http:' && target.protocol !== 'https:') {
    return { error: `Unsupported HTTP scheme: ${target.protocol}`, errorKind: NET_ERR_INVALID_INPUT };
  }
  if (target.username || target.password) {
    return { error: 'HTTP URL must not contain userinfo credentials', errorKind: NET_ERR_INVALID_INPUT };
  }
  const method = String(req.method).toUpperCase();
  if (!METHOD_TOKEN.test(method) || FORBIDDEN_METHOD.test(method)) {
    return { error: `Invalid or forbidden HTTP method: ${req.method}`, errorKind: NET_ERR_INVALID_INPUT };
  }
  if (!allowHttp(target, method)) {
    return { error: `Grant net.fetch for ${target.origin}`, errorKind: NET_ERR_REFUSED_BY_GRANT };
  }
  let headers;
  if (req.headers && req.headers.length) {
    if (!req.headers.every(pair => Array.isArray(pair) && pair.length === 2)) {
      return { error: 'Invalid HTTP header pair', errorKind: NET_ERR_INVALID_INPUT };
    }
    headers = new Headers();
    for (const [name, value] of req.headers) {
      const lower = String(name).toLowerCase();
      if (FORBIDDEN_HEADER.test(lower)) {
        return {
          error: `The browser forbids the \`${name}\` request header`,
          errorKind: NET_ERR_INVALID_INPUT,
        };
      }
      if (METHOD_OVERRIDE_HEADER.test(lower)) {
        for (const part of String(value).split(',')) {
          const ov = part.trim().toUpperCase();
          if (!ov) continue;
          if (FORBIDDEN_METHOD.test(ov)) {
            return {
              error: `The browser forbids the \`${name}\` request header`,
              errorKind: NET_ERR_INVALID_INPUT,
            };
          }
          if (!allowHttp(target, ov)) {
            return {
              error: `Grant net.fetch for ${target.origin} (${ov})`,
              errorKind: NET_ERR_REFUSED_BY_GRANT,
            };
          }
        }
      }
      try {
        if (/[\0-\x08\n-\x1f\x7f]/.test(value)) throw 0;
        headers.append(name, value);
      } catch {
        return { error: `Invalid request header \`${name}\``, errorKind: NET_ERR_INVALID_INPUT };
      }
    }
  }
  return { target, method, headers };
}

function fetchOptions({ target, method, headers }, signal, file, allowHttp) {
  const init = { method, headers, credentials: 'omit', redirect: 'error', signal };
  if (headers?.get('cache-control')?.split(',').some(v => v.trim().toLowerCase() === 'only-if-cached')) {
    init.cache = 'only-if-cached';
    init.mode = 'same-origin';
  }
  // Fetch can replay a Blob on a 307/308. Constrain every hop, including a change to GET on 303.
  if (file && target.origin === globalThis.location?.origin && allowHttp(target, 'GET')) {
    init.mode = 'same-origin';
    init.redirect = 'follow';
  }
  return init;
}

function base64(bytes) {
  if (bytes.toBase64) return bytes.toBase64();
  let raw = '';
  for (let i = 0; i < bytes.length; i += 16384) {
    raw += String.fromCharCode(...bytes.subarray(i, i + 16384));
  }
  return btoa(raw);
}

/**
 * Browser networking service for compiled WebAssembly app libraries.
 * Supports streaming `fetch` replies (no 16 MiB cap), streaming uploads (`ReadableStream` with
 * `duplex: 'half'`), direct OPFS file upload/download, and browser `WebSocket`s.
 */
export function createWebNetService({ allowHttp = () => false, allowWs = () => false } = {}) {
  return (replies, opfs) => {
    const httpActive = new Map();
    const wsActive = new Map();
    const uploads = new Map();

    const httpKey = (t) => `${t.opening}:${t.request}`;
    const wsKey = (t) => `${t.opening}:${t.socket}`;

    function clearTimer(entry) {
      if (entry.timer !== null) {
        clearTimeout(entry.timer);
        entry.timer = null;
      }
    }

    function armHttpTimeout(entry, timeoutMs) {
      if (typeof timeoutMs !== 'number' || timeoutMs <= 0) return;
      scheduleChunkedTimeout(
        timeoutMs,
        () => !entry.closed,
        (handle) => {
          entry.timer = handle;
        },
        () => {
          if (entry.closed) return;
          entry.timedOut = true;
          entry.ac.abort();
        },
      );
    }

    function sendChunkQueue(entry) {
      while (!entry.closed && entry.credits > 0 && entry.pendingChunks.length > 0) {
        const next = entry.pendingChunks.shift();
        entry.credits -= 1;
        entry.downloadDone += next.byteLength;
        const done = entry.eof && entry.pendingChunks.length === 0;
        if (entry.reportProgress) {
          replies.giveHttpEvent(entry.token, {
            kind: 'progress',
            upload: false,
            bytesDone: entry.downloadDone,
            bytesTotal: entry.downloadTotal,
          });
        }
        replies.giveHttpEvent(entry.token, { kind: 'chunk', bytes: next, done });
        if (done) {
          entry.closed = true;
          clearTimer(entry);
          httpActive.delete(entry.key);
          return;
        }
      }
      if (!entry.closed && entry.eof && entry.pendingChunks.length === 0 && entry.credits > 0) {
        entry.closed = true;
        clearTimer(entry);
        httpActive.delete(entry.key);
        if (entry.reportProgress) {
          replies.giveHttpEvent(entry.token, {
            kind: 'progress',
            upload: false,
            bytesDone: entry.downloadDone,
            bytesTotal: entry.downloadTotal,
          });
        }
        replies.giveHttpEvent(entry.token, { kind: 'chunk', bytes: null, done: true });
        return;
      }
      if (!entry.closed && entry.credits > 0 && !entry.reading && entry.reader) {
        pumpReader(entry);
      }
    }

    function pumpReader(entry) {
      entry.reading = true;
      entry.reader.read().then(
        ({ done, value }) => {
          entry.reading = false;
          if (entry.closed) return;
          if (done) {
            entry.eof = true;
            sendChunkQueue(entry);
            return;
          }
          const bytes = asBytes(value);
          for (let off = 0; off < bytes.byteLength; off += MAX_STREAM_CHUNK) {
            entry.pendingChunks.push(bytes.subarray(off, Math.min(bytes.byteLength, off + MAX_STREAM_CHUNK)));
          }
          sendChunkQueue(entry);
        },
        (err) => {
          entry.reading = false;
          if (entry.closed) return;
          entry.closed = true;
          clearTimer(entry);
          httpActive.delete(entry.key);
          replies.giveHttpEvent(entry.token, {
            kind: 'failed',
            errorKind: classifyWebError(err, entry.timedOut, entry.received),
            reason: entry.timedOut ? 'The request timed out.' : String(err?.message ?? err),
          });
        },
      );
    }

    function flushUploadQueue(entry) {
      const ctrl = entry.uploadCtrl;
      if (!ctrl || entry.closed) return;
      while (entry.uploadQueue.length > 0 && (ctrl.desiredSize == null || ctrl.desiredSize > 0)) {
        const chunk = entry.uploadQueue.shift();
        try {
          ctrl.enqueue(chunk);
        } catch {
          entry.uploadCtrl = null;
          return;
        }
        entry.uploadDone += chunk.byteLength;
        if (entry.reportProgress) {
          replies.giveHttpEvent(entry.token, {
            kind: 'progress',
            upload: true,
            bytesDone: entry.uploadDone,
            bytesTotal: entry.uploadTotal,
          });
        }
      }
      if (entry.uploadEof && entry.uploadQueue.length === 0) {
        entry.uploadCtrl = null;
        try {
          ctrl.close();
        } catch {}
        return;
      }
      if (
        !entry.uploadEof
        && !entry.uploadWanted
        && entry.uploadQueue.length === 0
        && (ctrl.desiredSize == null || ctrl.desiredSize > 0)
      ) {
        entry.uploadWanted = true;
        replies.giveHttpEvent(entry.token, { kind: 'body_want', maxBytes: UPLOAD_WANT_BYTES });
      }
    }

    function giveMessage(entry, msg) {
      replies.giveWsEvent(entry.token, { kind: 'message', msgKind: msg.msgKind, payload: msg.payload });
    }

    function drainWs(entry) {
      if (!entry.dropped && entry.readPending && entry.queue.length > 0) {
        entry.readPending = false;
        // A read without a count takes what has arrived, within what one turn holds.
        let count = 1;
        let size = entry.queue[0].payload.byteLength;
        while (count < entry.queue.length && count < READ_MESSAGES) {
          size += entry.queue[count].payload.byteLength;
          if (size > READ_BYTES) break;
          count += 1;
        }
        for (const msg of entry.queue.splice(0, count)) giveMessage(entry, msg);
      }
      while (!entry.dropped && entry.credits > 0 && entry.queue.length > 0) {
        entry.credits -= 1;
        giveMessage(entry, entry.queue.shift());
      }
      if (!entry.dropped && entry.pendingClose !== null && entry.queue.length === 0 && entry.decoding === 0) {
        const c = entry.pendingClose;
        entry.pendingClose = null;
        entry.dropped = true;
        wsActive.delete(entry.key);
        if (!entry.opened) {
          replies.giveWsEvent(entry.token, {
            kind: 'failed',
            errorKind: NET_ERR_NO_CONNECTION,
            reason: c.reason || `WebSocket closed (${c.code})`,
            status: null,
            headers: [],
          });
        } else {
          replies.giveWsEvent(entry.token, {
            kind: 'closed',
            code: c.code,
            reason: c.reason,
            clean: c.clean,
          });
        }
      }
    }

    return {
      // Legacy buffered send (used by C/Kotlin or older carriers; capped at 16 MiB by single view).
      send(token, req) {
        const checked = validateHttpRequest(req, allowHttp);
        if (checked.error) {
          replies.give(token, {
            ok: false,
            errorKind: checked.errorKind ?? NET_ERR_INVALID_INPUT,
            reason: checked.error,
          });
          return;
        }
        const key = httpKey(token);
        const ac = new AbortController();
        const entry = { key, token, ac, timer: null, timedOut: false, closed: false };
        armHttpTimeout(entry, req.timeout);
        httpActive.set(key, entry);
        const body = req.body && req.body.byteLength ? req.body : undefined;
        fetch(checked.target, { ...fetchOptions(checked, ac.signal, false, allowHttp), body })
          .then(async (res) => {
            const bytes = new Uint8Array(await res.arrayBuffer());
            clearTimer(entry);
            if (httpActive.delete(key)) {
              entry.closed = true;
              replies.give(token, { ok: true, status: res.status, headers: [...res.headers], body: bytes });
            }
          })
          .catch((err) => {
            clearTimer(entry);
            if (httpActive.delete(key)) {
              entry.closed = true;
              replies.give(token, {
                ok: false,
                errorKind: classifyWebError(err, entry.timedOut, false),
                reason: entry.timedOut ? 'The request timed out.' : String(err?.message ?? err),
              });
            }
          });
      },

      clearTransfers() {
        uploads.clear();
      },

      // There is no browser upload daemon. Keep the call alive through the reply and
      // expose its record only to this opening of the library.
      async transfer(token, { action, transferId, extra }) {
        const reply = payload => replies.giveService(token, EVENT_TRANSFER_RESULT, payload);
        const ok = value => reply({ ok: true, value });
        const fail = (code, message) => reply({ ok: false, code, message });
        const prior = uploads.get(transferId);
        switch (action) {
          case TRANSFER_LIST:
            return ok(Array.from(uploads.values(), u => u.info));
          case TRANSFER_STATUS:
            return ok(prior ? { some: prior.info } : null);
          case TRANSFER_FORGET:
            return ok(!prior?.ac && uploads.delete(transferId));
          case TRANSFER_CANCEL:
            prior?.ac?.abort();
            return ok(Boolean(prior?.ac));
          case TRANSFER_START_UPLOAD:
            if (prior?.ac) return fail('E_ALREADY_RUNNING', 'This upload is already running.');
            break;
          default:
            return fail('E_UNSUPPORTED', WEB_REFUSAL_BACKGROUND_TRANSFER);
        }
        if (!Array.isArray(extra) || !Array.isArray(extra[2])) return fail('E_INVALID', 'Invalid upload.');
        const [method, url, headers, path] = extra;
        const checked = validateHttpRequest({ method, url, headers }, allowHttp);
        if (checked.error) {
          return fail(checked.errorKind === NET_ERR_REFUSED_BY_GRANT ? 'E_DENIED' : 'E_INVALID', checked.error);
        }
        const key = httpKey(token);
        const id = transferId || crypto.randomUUID();
        const ac = new AbortController();
        const record = { ac, timer: null, closed: false, info: [id, 'upload', url, path, 'running', 0, null, null, null, [], null] };
        uploads.set(id, record);
        httpActive.set(key, record);
        try {
          const init = fetchOptions(checked, ac.signal, true, allowHttp);
          init.body = await opfs.openReadBlob(path, 0, null, ac.signal);
          const size = init.body.size ?? init.body.byteLength;
          record.info[6] = { some: size };
          ac.signal.throwIfAborted();
          const res = await fetch(checked.target, init);
          const body = new Uint8Array(await res.arrayBuffer());
          record.info = [
            id, 'upload', url, path, res.ok ? 'completed' : 'failed', size, { some: size },
            { some: res.status }, res.ok ? null : { some: `HTTP ${res.status}` },
            [...res.headers], { some: base64(body) },
          ];
          if (record.closed) return;
          const kind = res.ok ? TRANSFER_EVENT_COMPLETED : TRANSFER_EVENT_FAILED;
          reply({ ok: true, value: record.info, event: [id, kind, ...record.info.slice(5)] });
        } catch (err) {
          if (record.closed) {
            if (uploads.get(id) === record) uploads.delete(id);
            return;
          }
          const cancelled = ac.signal.aborted;
          const message = String(err.message ?? err);
          const kind = cancelled ? TRANSFER_EVENT_CANCELLED : TRANSFER_EVENT_FAILED;
          const code = cancelled ? 'E_CANCELLED' : typeof err.code === 'string' ? err.code : 'E_NETWORK';
          record.info[4] = cancelled ? 'cancelled' : 'failed';
          record.info[8] = { some: message };
          reply({ ok: false, code, message, event: [id, kind, ...record.info.slice(5)] });
        } finally {
          record.ac = null;
          httpActive.delete(key);
        }
      },

      async httpOpen(token, req) {
        const checked = validateHttpRequest(req, allowHttp);
        if (checked.error) {
          replies.giveHttpEvent(token, {
            kind: 'failed',
            errorKind: checked.errorKind ?? NET_ERR_INVALID_INPUT,
            reason: checked.error,
          });
          return;
        }
        const key = httpKey(token);
        const ac = new AbortController();
        const entry = {
          key,
          token,
          ac,
          timer: null,
          timedOut: false,
          closed: false,
          reportProgress: Boolean(req.reportProgress),
          credits: 1,
          reading: false,
          eof: false,
          reader: null,
          pendingChunks: [],
          downloadDone: 0,
          downloadTotal: null,
          uploadCtrl: null,
          uploadQueue: [],
          uploadEof: false,
          uploadWanted: false,
          uploadDone: 0,
          uploadTotal: null,
        };
        armHttpTimeout(entry, req.timeout);
        httpActive.set(key, entry);

        const init = fetchOptions(checked, ac.signal, req.body.kind === HTTP_BODY_FILE, allowHttp);
        let fixedUploadBytes = 0;
        try {
          if (req.body.kind === HTTP_BODY_BYTES && req.body.bytes && req.body.bytes.byteLength > 0) {
            init.body = req.body.bytes;
            fixedUploadBytes = req.body.bytes.byteLength;
          } else if (req.body.kind === HTTP_BODY_STREAM) {
            entry.uploadTotal = req.body.length ?? null;
            init.duplex = 'half';
            init.body = new ReadableStream({
              start(controller) {
                entry.uploadCtrl = controller;
              },
              pull() {
                flushUploadQueue(entry);
              },
              cancel() {
                entry.uploadCtrl = null;
              },
            });
          } else if (req.body.kind === HTTP_BODY_FILE) {
            const blob = await opfs.openReadBlob(req.body.path, req.body.start, req.body.length, ac.signal);
            init.body = blob;
            fixedUploadBytes = blob.size ?? blob.byteLength ?? 0;
          }
          if (entry.closed) return;

          const res = await fetch(checked.target, init);
          entry.received = true;
          if (entry.closed) {
            res.body?.cancel?.().catch(() => {});
            return;
          }
          if (entry.reportProgress && fixedUploadBytes > 0) {
            replies.giveHttpEvent(token, {
              kind: 'progress',
              upload: true,
              bytesDone: fixedUploadBytes,
              bytesTotal: fixedUploadBytes,
            });
          }
          entry.downloadTotal = uncompressedContentLength(res.headers);
          replies.giveHttpEvent(token, { kind: 'head', status: res.status, headers: [...res.headers] });

          if (req.response.kind === 1) {
            if (res.status < 200 || res.status >= 300) {
              res.body?.cancel?.().catch(() => {});
              clearTimer(entry);
              if (!entry.closed && httpActive.delete(key)) {
                entry.closed = true;
                replies.giveHttpEvent(token, { kind: 'file_done', bytesWritten: 0 });
              }
              return;
            }
            const writable = await opfs.openWritable(req.response.path);
            let written = 0;
            try {
              if (res.body) {
                const reader = res.body.getReader();
                entry.reader = reader;
                for (;;) {
                  const { done, value } = await reader.read();
                  if (entry.closed) {
                    await writable.abort();
                    return;
                  }
                  if (done) break;
                  const b = asBytes(value);
                  await writable.write(b);
                  written += b.byteLength;
                  if (entry.reportProgress && !entry.closed) {
                    replies.giveHttpEvent(token, {
                      kind: 'progress',
                      upload: false,
                      bytesDone: written,
                      bytesTotal: entry.downloadTotal,
                    });
                  }
                }
              }
              if (entry.closed) {
                await writable.abort();
                return;
              }
              await writable.close();
              clearTimer(entry);
              if (!entry.closed && httpActive.delete(key)) {
                entry.closed = true;
                if (entry.reportProgress) {
                  replies.giveHttpEvent(token, {
                    kind: 'progress',
                    upload: false,
                    bytesDone: written,
                    bytesTotal: entry.downloadTotal ?? written,
                  });
                }
                replies.giveHttpEvent(token, { kind: 'file_done', bytesWritten: written });
              }
            } catch (err) {
              await writable.abort().catch(() => {});
              throw err;
            }
            return;
          }

          if (!res.body) {
            const bytes = new Uint8Array(await res.arrayBuffer());
            if (entry.closed) return;
            for (let off = 0; off < bytes.byteLength; off += MAX_STREAM_CHUNK) {
              entry.pendingChunks.push(bytes.subarray(off, Math.min(bytes.byteLength, off + MAX_STREAM_CHUNK)));
            }
            entry.eof = true;
            sendChunkQueue(entry);
            return;
          }
          entry.reader = res.body.getReader();
          sendChunkQueue(entry);
        } catch (err) {
          clearTimer(entry);
          if (!entry.closed && httpActive.delete(key)) {
            entry.closed = true;
            replies.giveHttpEvent(token, {
              kind: 'failed',
              errorKind: classifyWebError(err, entry.timedOut, entry.received),
              reason: entry.timedOut ? 'The request timed out.' : String(err?.message ?? err),
            });
          }
        }
      },

      httpRead(token) {
        const entry = httpActive.get(httpKey(token));
        if (!entry || entry.closed) return;
        entry.credits += 1;
        sendChunkQueue(entry);
      },

      httpBodyChunk(token, bytes, eof) {
        const entry = httpActive.get(httpKey(token));
        if (!entry || entry.closed) return;
        entry.uploadWanted = false;
        if (bytes && bytes.byteLength > 0) {
          entry.uploadQueue.push(bytes);
        }
        if (eof) {
          entry.uploadEof = true;
        }
        flushUploadQueue(entry);
      },

      stop(token) {
        const key = httpKey(token);
        const entry = httpActive.get(key);
        if (!entry) return;
        entry.closed = true;
        httpActive.delete(key);
        clearTimer(entry);
        try {
          entry.uploadCtrl?.error?.(new Error('cancelled'));
        } catch {}
        entry.reader?.cancel?.().catch(() => {});
        entry.ac.abort();
      },

      wsConnect(token, req) {
        let target;
        try {
          target = new URL(req.url, globalThis.location?.href);
        } catch {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_INVALID_INPUT,
            reason: `Invalid WebSocket URL: ${req.url}`,
            status: null,
            headers: [],
          });
          return;
        }
        if (target.protocol !== 'ws:' && target.protocol !== 'wss:') {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_INVALID_INPUT,
            reason: `Unsupported WebSocket scheme: ${target.protocol}`,
            status: null,
            headers: [],
          });
          return;
        }
        if (!allowWs(target)) {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_REFUSED_BY_GRANT,
            reason: `Grant net.websocket for ${target.origin}`,
            status: null,
            headers: [],
          });
          return;
        }
        if (req.headers && req.headers.length > 0) {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_INVALID_INPUT,
            reason: WEB_REFUSAL_WS_HEADERS,
            status: null,
            headers: [],
          });
          return;
        }
        if (typeof WebSocket !== 'function') {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_OTHER,
            reason: 'WebSocket is not available in this environment.',
            status: null,
            headers: [],
          });
          return;
        }
        const key = wsKey(token);
        let ws;
        try {
          ws = req.protocols && req.protocols.length > 0
            ? new WebSocket(target.href, req.protocols)
            : new WebSocket(target.href);
        } catch (err) {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_INVALID_INPUT,
            reason: String(err?.message ?? err),
            status: null,
            headers: [],
          });
          return;
        }
        ws.binaryType = 'arraybuffer';
        const entry = {
          key,
          token,
          ws,
          opened: false,
          dropped: false,
          closing: false,
          pendingClose: null,
          credits: 0,
          readPending: false,
          queue: [],
          decoding: 0,
          decodeChain: Promise.resolve(),
        };
        wsActive.set(key, entry);

        ws.addEventListener('open', () => {
          if (entry.dropped) return;
          entry.opened = true;
          replies.giveWsEvent(token, { kind: 'opened', protocol: ws.protocol || '', headers: [] });
        });
        ws.addEventListener('message', (ev) => {
          if (entry.dropped) return;
          if (typeof ev.data === 'string' && entry.decoding === 0) {
            entry.queue.push({ msgKind: 1, payload: UTF8_ENCODE.encode(ev.data) });
            drainWs(entry);
            return;
          }
          if (ev.data instanceof ArrayBuffer && entry.decoding === 0) {
            entry.queue.push({ msgKind: 2, payload: new Uint8Array(ev.data) });
            drainWs(entry);
            return;
          }
          // Preserve strict FIFO ordering if Blob decoding is async.
          entry.decoding += 1;
          const raw = ev.data;
          entry.decodeChain = entry.decodeChain
            .then(async () => {
              if (entry.dropped) return;
              if (typeof raw === 'string') {
                entry.queue.push({ msgKind: 1, payload: UTF8_ENCODE.encode(raw) });
              } else if (raw instanceof ArrayBuffer) {
                entry.queue.push({ msgKind: 2, payload: new Uint8Array(raw) });
              } else if (raw && typeof raw.arrayBuffer === 'function') {
                entry.queue.push({ msgKind: 2, payload: new Uint8Array(await raw.arrayBuffer()) });
              }
            })
            .catch(() => {})
            .finally(() => {
              entry.decoding -= 1;
              drainWs(entry);
            });
        });
        ws.addEventListener('error', () => {
          if (entry.dropped || entry.opened) return;
          entry.dropped = true;
          wsActive.delete(key);
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_NO_CONNECTION,
            reason: 'WebSocket connection failed',
            status: null,
            headers: [],
          });
        });
        ws.addEventListener('close', (ev) => {
          if (entry.dropped) return;
          entry.pendingClose = {
            code: ev.code || 1005,
            reason: ev.reason || '',
            clean: Boolean(ev.wasClean),
          };
          drainWs(entry);
        });
      },

      wsSend(token, seq, msgKind, payload) {
        const entry = wsActive.get(wsKey(token));
        if (!entry || entry.dropped || entry.closing || entry.pendingClose !== null) {
          replies.giveWsEvent(token, { kind: 'sent', seq, ok: false, reason: 'socket is closed' });
          return;
        }
        if (msgKind === 3 || msgKind === 4) {
          replies.giveWsEvent(token, { kind: 'sent', seq, ok: false, reason: WEB_REFUSAL_WS_PING });
          return;
        }
        if (msgKind !== 1 && msgKind !== 2) {
          replies.giveWsEvent(token, { kind: 'sent', seq, ok: false, reason: `invalid message kind ${msgKind}` });
          return;
        }
        try {
          if (msgKind === 1) {
            const text = payload ? new TextDecoder('utf-8', { fatal: true }).decode(payload) : '';
            entry.ws.send(text);
          } else {
            entry.ws.send(payload ?? new Uint8Array(0));
          }
          replies.giveWsEvent(token, { kind: 'sent', seq, ok: true, reason: '' });
        } catch (err) {
          replies.giveWsEvent(token, { kind: 'sent', seq, ok: false, reason: String(err?.message ?? err) });
        }
      },

      wsRead(token, credits) {
        const entry = wsActive.get(wsKey(token));
        if (!entry || entry.dropped) return;
        if (credits === null) entry.readPending = true;
        else entry.credits += credits;
        drainWs(entry);
      },

      wsClose(token, code, reason) {
        const entry = wsActive.get(wsKey(token));
        if (!entry || entry.dropped || entry.closing) return;
        const text = reason || '';
        const reasonBytes = UTF8_ENCODE.encode(text).byteLength;
        const validCode = code === 0 || code === 1000 || (code >= 3000 && code <= 4999);
        if (!validCode || reasonBytes > 123) {
          entry.dropped = true;
          wsActive.delete(entry.key);
          try {
            entry.ws.close(1002);
          } catch {}
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_INVALID_INPUT,
            reason: !validCode
              ? `invalid WebSocket close code ${code}`
              : 'WebSocket close reason exceeds 123 UTF-8 bytes',
            status: null,
            headers: [],
          });
          return;
        }
        entry.closing = true;
        try {
          if (code === 0) entry.ws.close();
          else entry.ws.close(code, text);
        } catch (err) {
          entry.dropped = true;
          wsActive.delete(entry.key);
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_PROTOCOL,
            reason: String(err?.message ?? err),
            status: null,
            headers: [],
          });
        }
      },

      wsDrop(token) {
        const key = wsKey(token);
        const entry = wsActive.get(key);
        if (!entry) return;
        entry.dropped = true;
        wsActive.delete(key);
        try {
          entry.ws.close();
        } catch {}
      },
    };
  };
}
