// Concurrent `render=build` orchestration: ordered bounded execution (`mapOrdered`),
// worker-thread build pool with pull-driven streaming fetch proxy (`createBuildPool`),
// and bounded-memory per-page console diagnostic spooling (`createDiagnosticCapture`, `flushDiagnostics`).
import { randomBytes } from 'node:crypto';
import { closeSync, constants as fsConstants, existsSync, fstatSync, ftruncateSync, mkdirSync, openSync, readdirSync, readSync, rmSync, writeSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { basename, dirname, resolve } from 'node:path';
import { types } from 'node:util';
import { threadId } from 'node:worker_threads';
import { cachingFetch, FRESH } from './http-cache.mjs';
import { withBase } from './route-pattern.js';

export const MAX_IPC_CHUNK_BYTES = 64 << 10;
export const MAX_PENDING_DIAGNOSTIC_BYTES = 256 << 10;
export const BODY_KIND = Symbol('exact.requestBodyKind');
const DIAG_FLOW_CLOSED = -1;
const MAX_INLINE_DIAGNOSTIC_BYTES = 64 << 10;
const NULL_BODY_STATUS = new Set([101, 204, 205, 304]);
const REQUEST_BODY_GETTER = typeof Request === 'function'
  ? Object.getOwnPropertyDescriptor(Request.prototype, 'body')?.get ?? null
  : null;
const SPOOL_FILE_NAME = /^diag-\d+-\d+-\d+-[0-9a-f]{8}\.bin$/;
const utf8 = new TextEncoder();
const ownedDiagnostics = new WeakMap();
let diagnosticSpoolSeq = 0;

const findDescriptor = (obj, prop) => {
  for (let cur = obj; cur !== null; cur = Object.getPrototypeOf(cur)) {
    const desc = Object.getOwnPropertyDescriptor(cur, prop);
    if (desc) return desc;
  }
  return undefined;
};

/** Wrap `init` so `'body'` returns `bodyValue` while every other getter and method executes with
 * `init` itself as receiver (preserving internal-slot checks on `Request` and private fields, and
 * avoiding Proxy invariant violations on frozen `init` objects). */
const wrapInitBody = (init, bodyValue) => new Proxy({}, {
  get(_target, prop) {
    if (prop === 'body') return bodyValue;
    const value = Reflect.get(init, prop, init);
    return typeof value === 'function' ? value.bind(init) : value;
  },
  has(_target, prop) {
    return (prop === 'body' && bodyValue !== undefined) || Reflect.has(init, prop);
  },
  getPrototypeOf() {
    return Reflect.getPrototypeOf(init);
  },
});

/** Return the known Fetch `BodyInit` kind without probing `[Symbol.asyncIterator]`, or `null`
 * when an arbitrary object/function must be observed during `Request` construction. */
const knownBodyKind = body => {
  if (body == null) return 'none';
  if (typeof body !== 'object' && typeof body !== 'function') return 'fixed';
  if (
    ArrayBuffer.isView(body) ||
    types.isAnyArrayBuffer(body) ||
    (typeof Blob === 'function' && body instanceof Blob) ||
    (typeof FormData === 'function' && body instanceof FormData) ||
    (typeof URLSearchParams === 'function' && body instanceof URLSearchParams)
  ) return 'fixed';
  if (body instanceof ReadableStream) return 'stream';
  return null;
};

/** Capture `init.body` in a single read and record its kind during `Request` normalization so
 * neither `RequestInit.body` getters nor one-shot `[Symbol.asyncIterator]` getters are consulted
 * again after `Request` opens the body. */
export const captureInitBody = init => {
  if (init == null || (typeof init !== 'object' && typeof init !== 'function')) {
    return { hasBody: false, bodyKind: () => 'none', superInit: init };
  }
  if (init instanceof Request && !types.isProxy(init) && findDescriptor(init, 'body')?.get === REQUEST_BODY_GETTER) {
    return {
      hasBody: true,
      bodyKind: () => (Object.hasOwn(init, BODY_KIND) ? init[BODY_KIND] : (init.body === null ? 'none' : 'stream')),
      superInit: init,
    };
  }
  let body, needsInitOverride = false;
  if (!types.isProxy(init)) {
    const desc = Object.getOwnPropertyDescriptor(init, 'body');
    if (desc && 'value' in desc) {
      body = desc.value;
    } else if (!('body' in init)) {
      return { hasBody: false, bodyKind: () => 'none', superInit: init };
    } else {
      body = init.body;
      needsInitOverride = true;
    }
  } else {
    body = init.body;
    needsInitOverride = true;
  }
  if (body === undefined) {
    const superInit = needsInitOverride ? wrapInitBody(init, undefined) : init;
    return { hasBody: false, bodyKind: () => 'none', superInit };
  }
  const fixedOrStream = knownBodyKind(body);
  if (fixedOrStream !== null) {
    const superInit = needsInitOverride ? wrapInitBody(init, body) : init;
    return { hasBody: true, bodyKind: () => fixedOrStream, superInit };
  }
  let resolvedKind = null, hasCachedAsyncIter = false, cachedAsyncIter;
  const trackedBody = new Proxy(body, {
    get(target, prop) {
      const desc = Object.getOwnPropertyDescriptor(target, prop);
      const lockedData = desc && !desc.configurable && !desc.writable && 'value' in desc;
      if (prop === Symbol.asyncIterator) {
        if (!hasCachedAsyncIter) {
          cachedAsyncIter = Reflect.get(target, prop, target);
          hasCachedAsyncIter = true;
          resolvedKind = typeof cachedAsyncIter === 'function' ? 'stream' : 'fixed';
        }
        if (lockedData) return cachedAsyncIter;
        return typeof cachedAsyncIter === 'function' ? cachedAsyncIter.bind(target) : cachedAsyncIter;
      }
      const value = Reflect.get(target, prop, target);
      if (lockedData) return value;
      return typeof value === 'function' ? value.bind(target) : value;
    },
  });
  return { hasBody: true, bodyKind: () => resolvedKind ?? 'fixed', superInit: wrapInitBody(init, trackedBody) };
};

/** Normalize any Fetch stream chunk (`string`, `ArrayBufferView`, `ArrayBuffer`, or
 * `SharedArrayBuffer`, including cross-realm instances from `node:vm`) into a byte view matching
 * Bun's native `fetch` encoding. */
export const chunkToBytes = value => {
  if (typeof value === 'string') return utf8.encode(value);
  if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  if (types.isAnyArrayBuffer(value)) return new Uint8Array(value);
  throw Object.assign(new TypeError('stream chunk must be a string, ArrayBufferView, or ArrayBuffer'), { code: 'ERR_INVALID_ARG_TYPE' });
};

/** Split at most `MAX_IPC_CHUNK_BYTES` off `bytes` into an owned, tightly backed `Uint8Array`
 * (safe to transfer via `[chunk.buffer]`) plus any remaining local view. */
export const takeIpcChunk = bytes => bytes.byteLength > MAX_IPC_CHUNK_BYTES
  ? { chunk: bytes.slice(0, MAX_IPC_CHUNK_BYTES), remainder: bytes.subarray(MAX_IPC_CHUNK_BYTES) }
  : { chunk: bytes.slice(), remainder: null };

/** Default bounded concurrency for `render=build` pages: available CPUs, capped at 8. */
export const BUILD_CONCURRENCY = Math.min(8, Math.max(1, availableParallelism?.() ?? 4));

export const makeSpoolDirPath = () => resolve(tmpdir(), `exact-render-diag-${process.pid}-${randomBytes(6).toString('hex')}`);

const writeAllSync = (fd, buf, pos) => {
  let offset = 0;
  while (offset < buf.byteLength) {
    const n = writeSync(fd, buf, offset, buf.byteLength - offset, pos + offset);
    if (n <= 0) throw new Error('short write to diagnostic spool');
    offset += n;
  }
  return pos + offset;
};
const readExactSync = (fd, buf, offset, length) => {
  let total = 0;
  while (total < length) {
    const n = readSync(fd, buf, offset + total, length - total, null);
    if (n === 0) break;
    total += n;
  }
  return total;
};
const writeSpoolRecord = (fd, stream, buf, pos) => {
  if (buf.byteLength > 0xffffffff) throw new RangeError('diagnostic chunk exceeds 4 GiB record limit');
  const header = Buffer.allocUnsafe(5);
  header[0] = stream === 'stderr' ? 1 : 0;
  header.writeUInt32BE(buf.byteLength, 1);
  const afterHeader = writeAllSync(fd, header, pos);
  return writeAllSync(fd, buf, afterHeader);
};
const resolveOwnedSpool = (spoolPath, spoolDir) => {
  if (typeof spoolPath !== 'string' || typeof spoolDir !== 'string' || !spoolDir) return null;
  const rootDir = resolve(spoolDir), target = resolve(spoolPath);
  if (dirname(target) !== rootDir || !SPOOL_FILE_NAME.test(basename(target))) return null;
  return target;
};
const ERROR_TYPES = {
  Error,
  EvalError,
  RangeError,
  ReferenceError,
  SyntaxError,
  TypeError,
  URIError,
};
const attachedDiagnostics = new WeakMap();

export const serializeError = error => {
  let message, name = 'Error', stack = null, domException = false;
  try { message = String(error?.message ?? error); } catch { message = 'the render threw a value that has no text'; }
  try {
    if (typeof error?.name === 'string' && error.name) name = error.name;
  } catch {}
  try {
    if (typeof error?.stack === 'string' && error.stack) stack = error.stack;
  } catch {}
  try {
    domException = error instanceof DOMException || error?.[Symbol.toStringTag] === 'DOMException';
  } catch {}
  return { name, message, stack, domException };
};

export const restoreError = ({ name, message, stack, domException } = {}) => {
  const msg = typeof message === 'string' ? message : String(message ?? '');
  let error;
  if (domException) {
    error = new DOMException(msg, typeof name === 'string' && name ? name : 'Error');
  } else if (typeof name === 'string' && Object.hasOwn(ERROR_TYPES, name)) {
    error = new ERROR_TYPES[name](msg);
  } else {
    error = new Error(msg);
    if (typeof name === 'string' && name) error.name = name;
  }
  if (typeof stack === 'string' && stack) error.stack = stack;
  return error;
};

class RenderDiagnosticError extends Error {
  constructor(cause) {
    const { name, message, stack } = serializeError(cause);
    super(message, { cause });
    if (name && name !== 'Error') this.name = name;
    if (stack) this.stack = stack;
  }
}
const inspectIndented = (val, opts, pad) => {
  const s = typeof Bun?.inspect === 'function' ? Bun.inspect(val, opts) : String(val);
  return pad ? s.replace(/\n/g, `\n${pad}`) : s;
};
const formatConsoleArgs = (args, pad) => {
  if (args.length === 0) return '';
  const opts = { colors: false };
  let out = '';
  for (let i = 0; i < args.length; i++) {
    if (i > 0) out += ' ';
    const arg = args[i];
    if (typeof arg === 'string' && i + 1 < args.length && arg.includes('%')) {
      let piece = '', at = 0;
      for (let j = 0; j < arg.length; j++) {
        if (arg.charCodeAt(j) !== 37 || j + 1 >= arg.length) continue;
        const spec = arg[j + 1];
        if (spec === '%') {
          piece += arg.slice(at, j) + '%';
          j++;
          at = j + 1;
          continue;
        }
        if (i + 1 >= args.length) break;
        let replacement = null;
        if (spec === 's') replacement = `${args[++i]}`;
        else if (spec === 'd' || spec === 'i') {
          const v = args[++i];
          if (typeof v === 'symbol') replacement = 'NaN';
          else {
            const n = +v;
            replacement = Number.isFinite(n) ? String(Math.trunc(n)) : 'NaN';
          }
        } else if (spec === 'f') {
          const v = args[++i];
          replacement = typeof v === 'symbol' ? 'NaN' : String(+v);
        } else if (spec === 'j') {
          const s = JSON.stringify(args[++i]);
          replacement = s === undefined ? '' : s;
        } else if (spec === 'o' || spec === 'O') {
          const v = args[++i];
          replacement = typeof v === 'string' ? v : inspectIndented(v, opts, pad);
        } else if (spec === 'c') {
          i++;
          replacement = '';
        }
        if (replacement !== null) {
          piece += arg.slice(at, j) + replacement;
          j++;
          at = j + 1;
        }
      }
      out += piece + arg.slice(at);
    } else if (typeof arg === 'string') {
      out += arg;
    } else {
      out += inspectIndented(arg, opts, pad);
    }
  }
  return out;
};
const noop = () => {};

const consoleWrite = emit => (...args) => {
  if (args.length === 0) {
    throw Object.assign(new TypeError('write() expects a string, ArrayBufferView, or ArrayBuffer'), { code: 'ERR_STREAM_NULL_VALUES' });
  }
  let total = 0;
  for (const arg of args) {
    if (arg === null || arg === undefined) {
      throw Object.assign(new TypeError('write() expects a string, ArrayBufferView, or ArrayBuffer'), { code: 'ERR_STREAM_NULL_VALUES' });
    }
    let bytes;
    try { bytes = chunkToBytes(arg); } catch {
      throw Object.assign(new TypeError('write() expects a string, ArrayBufferView, or ArrayBuffer'), { code: 'ERR_INVALID_ARG_TYPE' });
    }
    if (bytes.byteLength > 0) emit('stdout', bytes);
    total += bytes.byteLength;
  }
  return total;
};

/** Create a page-owned `console` matching Bun's formatting and silent missing-label semantics
 * (never emitting `process.emitWarning` directly to stderr), routing all output as raw bytes
 * to `emit(stream, bytes)`. */
export const createCapturedConsole = emit => {
  const counts = new Map(), timers = new Map();
  let indent = 0;
  const pad = () => (indent > 0 ? ' '.repeat(indent) : '');
  const emitText = (stream, text) => {
    if (text.length > 0) emit(stream, utf8.encode(text));
  };
  const emitLine = (stream, args) => {
    const p = pad();
    emitText(stream, args.length ? `${p}${formatConsoleArgs(args, p)}\n` : '\n');
  };
  const enterGroup = (...data) => {
    if (data.length) emitLine('stdout', data);
    indent += 2;
  };
  const labelOf = label => (label === undefined ? 'default' : `${label}`);
  const captured = {
    log(...args) { emitLine('stdout', args); },
    info(...args) { emitLine('stdout', args); },
    debug(...args) { emitLine('stdout', args); },
    dirxml(...args) { emitLine('stdout', args); },
    warn(...args) { emitLine('stderr', args); },
    error(...args) { emitLine('stderr', args); },
    assert(condition, ...data) {
      if (condition) return;
      const p = pad();
      emitText('stderr', `${p}${data.length ? formatConsoleArgs(data, p) : 'Assertion failed'}\n`);
    },
    count(label) {
      const key = labelOf(label);
      const next = (counts.get(key) ?? 0) + 1;
      counts.set(key, next);
      emitText('stdout', `${key}: ${next}\n`);
    },
    countReset(label) { counts.delete(labelOf(label)); },
    time(label) {
      const key = labelOf(label);
      if (!timers.has(key)) timers.set(key, performance.now());
    },
    timeLog(label, ...data) {
      const key = labelOf(label);
      const start = timers.get(key);
      if (start === undefined) return;
      const elapsed = (performance.now() - start).toFixed(2);
      const suffix = data.length ? ` ${formatConsoleArgs(data, '')}` : '';
      emitText('stderr', `[${elapsed}ms] ${key}${suffix}\n`);
    },
    timeEnd(label) {
      const key = labelOf(label);
      const start = timers.get(key);
      if (start === undefined) return;
      timers.delete(key);
      const elapsed = (performance.now() - start).toFixed(2);
      emitText('stderr', `[${elapsed}ms] ${key}\n`);
    },
    group: enterGroup,
    groupCollapsed: enterGroup,
    groupEnd() { if (indent >= 2) indent -= 2; },
    dir(item, options) {
      if (arguments.length === 0) return;
      const p = pad();
      const formatted = typeof item === 'string'
        ? item
        : inspectIndented(item, options && typeof options === 'object' ? { ...options, colors: false } : { colors: false }, p);
      emitText('stdout', `${p}${formatted}\n`);
    },
    table(tabularData, properties) {
      if (arguments.length === 0) return;
      const formatted = typeof Bun?.inspect?.table === 'function'
        ? Bun.inspect.table(tabularData, properties, { colors: false })
        : '';
      if (formatted) { emitText('stdout', formatted); return; }
      emitText('stdout', `${formatConsoleArgs([tabularData], '')}\n`);
    },
    trace(...args) {
      const err = new Error();
      const stack = typeof err.stack === 'string'
        ? err.stack.split('\n').slice(2).map(line => `      ${line.trimStart()}`).join('\n')
        : '';
      const p = pad();
      const body = args.length ? `${p}${formatConsoleArgs(args, p)}` : '';
      const text = body && stack ? `${body}\n${stack}\n` : body ? `${body}\n` : stack ? `${stack}\n` : '\n';
      emitText('stdout', text);
    },
    write: consoleWrite(emit),
    clear: noop,
    profile: noop,
    profileEnd: noop,
    timeStamp: noop,
    takeHeapSnapshot: noop,
    record: noop,
    recordEnd: noop,
    screenshot: noop,
    Console: console.Console,
  };
  Object.defineProperty(captured, Symbol.toStringTag, { value: 'console', configurable: true });
  return captured;
};

/** Coordinator-owned raw-byte diagnostic sink: buffers up to `MAX_INLINE_DIAGNOSTIC_BYTES` in
 * memory as owned byte slices and spills larger output to a private mode-`0600` file inside a
 * mode-`0700` spool directory. Calling `finish()` always closes any open spool descriptor, and
 * write/open failures never leave `spoolPath` pointing at a missing or truncated file. */
export const createDiagnosticSink = spoolDir => {
  const ownDir = resolve(spoolDir ?? makeSpoolDirPath());
  let entries = [], inlineBytes = 0, spoolPath = null, spoolFd = null, spoolBytes = 0, closed = false, finished = null;
  const append = (stream, chunk) => {
    if (closed) return;
    if (stream !== 'stdout' && stream !== 'stderr') throw new RangeError(`invalid diagnostic stream: ${stream}`);
    const bytes = chunk instanceof Uint8Array ? chunk : Buffer.from(String(chunk), 'utf8');
    if (bytes.byteLength === 0) return;
    if (spoolFd !== null) {
      try {
        spoolBytes = writeSpoolRecord(spoolFd, stream, bytes, spoolBytes);
      } catch (error) {
        try {
          ftruncateSync(spoolFd, spoolBytes);
        } catch {
          const fd = spoolFd, path = spoolPath;
          spoolFd = null;
          spoolPath = null;
          spoolBytes = 0;
          try { closeSync(fd); } catch {}
          if (path) { try { rmSync(path, { force: true }); } catch {} }
        }
        throw error;
      }
      return;
    }
    if (inlineBytes + bytes.byteLength <= MAX_INLINE_DIAGNOSTIC_BYTES) {
      // Keep raw owned bytes so split multi-byte UTF-8 writes are never corrupted and caller
      // mutations after returning cannot alter captured output.
      entries.push([stream, bytes.slice()]);
      inlineBytes += bytes.byteLength;
      return;
    }
    mkdirSync(ownDir, { recursive: true, mode: 0o700 });
    const nextPath = resolve(ownDir, `diag-${process.pid}-${threadId}-${++diagnosticSpoolSeq}-${randomBytes(4).toString('hex')}.bin`);
    const fd = openSync(nextPath, 'wx', 0o600);
    try {
      let pos = 0;
      for (const [s, prev] of entries) pos = writeSpoolRecord(fd, s, prev, pos);
      pos = writeSpoolRecord(fd, stream, bytes, pos);
      spoolPath = nextPath;
      spoolFd = fd;
      spoolBytes = pos;
      entries = [];
      inlineBytes = 0;
    } catch (error) {
      try { closeSync(fd); } catch {}
      try { rmSync(nextPath, { force: true }); } catch {}
      throw error;
    }
  };
  const finish = () => {
    if (closed) return finished;
    closed = true;
    if (spoolFd !== null) {
      const fd = spoolFd;
      spoolFd = null;
      try { closeSync(fd); } catch {}
    }
    if (spoolPath) {
      finished = { entries: [], spoolPath };
      ownedDiagnostics.set(finished, ownDir);
    } else if (entries.length) {
      finished = { entries, spoolPath: null };
      ownedDiagnostics.set(finished, null);
    }
    return finished;
  };
  return { append, finish };
};

export const createDiagnosticCapture = (spoolDir, onError = null) => {
  const sink = createDiagnosticSink(spoolDir);
  let sinkError = null;
  const emit = (stream, bytes) => {
    if (sinkError !== null) return;
    try {
      sink.append(stream, bytes);
    } catch (error) {
      sinkError = error;
      onError?.(error);
    }
  };
  return { console: createCapturedConsole(emit), finish: sink.finish, error: () => sinkError };
};
export const hasDiagnostics = d => Boolean(d && (d.spoolPath || d.entries?.length));
/** Return host-captured diagnostics for `error`, ignoring any `.diagnostics` property placed on
 * an error thrown by page code. */
export const errorDiagnostics = error =>
  ((typeof error === 'object' && error !== null) || typeof error === 'function')
    ? (attachedDiagnostics.get(error) ?? null)
    : null;
export const attachDiagnostics = (error, diagnostics) => {
  if (!hasDiagnostics(diagnostics) || !ownedDiagnostics.has(diagnostics)) return error;
  if ((typeof error === 'object' && error !== null) || typeof error === 'function') {
    if (!attachedDiagnostics.has(error)) attachedDiagnostics.set(error, diagnostics);
    return error;
  }
  const wrapped = new RenderDiagnosticError(error);
  attachedDiagnostics.set(wrapped, diagnostics);
  return wrapped;
};
const writeStream = (out, buf) => new Promise((resolve, reject) => {
  out.write(buf, err => err ? reject(err) : resolve());
});
export const flushDiagnostics = async (diagnostics, spoolDir = null) => {
  if (!diagnostics) return;
  if (!ownedDiagnostics.has(diagnostics)) throw new Error('refused untrusted diagnostic metadata');
  if (diagnostics.entries?.length) {
    for (const [stream, data] of diagnostics.entries) await writeStream(stream === 'stderr' ? process.stderr : process.stdout, data);
  }
  if (!diagnostics.spoolPath) return;
  const ownerDir = ownedDiagnostics.get(diagnostics);
  if (spoolDir != null && resolve(spoolDir) !== ownerDir) throw new Error('diagnostic spool directory mismatch');
  const path = resolveOwnedSpool(diagnostics.spoolPath, ownerDir);
  diagnostics.spoolPath = null;
  if (!path) throw new Error('refused diagnostic spool path outside build spool directory');
  let fd = null, openedRegular = false;
  try {
    fd = openSync(path, fsConstants.O_RDONLY | (fsConstants.O_NOFOLLOW ?? 0));
    if (!fstatSync(fd).isFile()) throw new Error('diagnostic spool is not a regular file');
    openedRegular = true;
    const header = Buffer.allocUnsafe(5);
    const chunk = Buffer.allocUnsafe(MAX_INLINE_DIAGNOSTIC_BYTES);
    for (;;) {
      const got = readExactSync(fd, header, 0, 5);
      if (got === 0) break;
      if (got < 5) throw new Error('truncated diagnostic spool header');
      const out = header[0] === 1 ? process.stderr : process.stdout;
      let remaining = header.readUInt32BE(1);
      while (remaining > 0) {
        const want = Math.min(remaining, chunk.byteLength);
        const n = readExactSync(fd, chunk, 0, want);
        if (n === 0) throw new Error('truncated diagnostic spool payload');
        await writeStream(out, n === chunk.byteLength ? chunk : chunk.subarray(0, n));
        remaining -= n;
      }
    }
  } finally {
    if (fd !== null) try { closeSync(fd); } catch {}
    if (openedRegular) rmSync(path, { force: true });
  }
};
const discardDiagnostics = (diagnostics, spoolDir = null) => {
  if (!diagnostics?.spoolPath) return;
  const ownerDir = ownedDiagnostics.get(diagnostics);
  if (!ownerDir || (spoolDir != null && resolve(spoolDir) !== ownerDir)) return;
  const path = resolveOwnedSpool(diagnostics.spoolPath, ownerDir);
  diagnostics.spoolPath = null;
  if (path) rmSync(path, { force: true });
};
const cleanupSpoolDir = (dir, keepPath = null) => {
  if (!dir || !existsSync(dir)) return;
  const verifiedKeep = keepPath ? resolveOwnedSpool(keepPath, dir) : null;
  if (!verifiedKeep) { rmSync(dir, { recursive: true, force: true }); return; }
  for (const name of readdirSync(dir)) {
    const file = resolve(dir, name);
    if (file !== verifiedKeep) rmSync(file, { recursive: true, force: true });
  }
  if (readdirSync(dir).length === 0) rmSync(dir, { recursive: true, force: true });
};

/** Run `work(item, index, { slot, signal })` over `items` with at most `concurrency` in flight,
 * delivering each outcome to `onResult(value, item, index)` strictly in index order. Reorder
 * buffering is bounded to `2 * limit` completed entries by reserving capacity on dispatch. On a
 * throw, no higher index is started; once items before the lowest failing index have been
 * delivered, `signal` aborts any remaining work past it and that lowest-index error is rethrown. */
export async function mapOrdered(items, work, onResult, concurrency = BUILD_CONCURRENCY, onDiscard = null) {
  if (!items.length) return;
  const limit = Math.min(items.length, Number.isFinite(concurrency) ? Math.max(1, Math.floor(concurrency)) : BUILD_CONCURRENCY);
  const maxBuffered = limit * 2;
  const results = new Map();
  const abort = new AbortController();
  let next = 0, committed = 0, firstError = Infinity, hasFatal = false, fatalError;
  const waiters = new Set();
  const wakeAll = () => {
    for (const wake of [...waiters]) { waiters.delete(wake); wake(); }
  };
  const failAt = error => {
    hasFatal = true;
    fatalError = error;
    firstError = Math.min(firstError, committed);
    if (onDiscard) for (const outcome of results.values()) onDiscard(outcome);
    results.clear();
    // Cancel in-flight sibling work with a distinct cancellation reason so cancelled slots never
    // alias or discard the failing item's diagnostic spool.
    abort.abort(new DOMException('build render cancelled', 'AbortError'));
    wakeAll();
  };
  let draining = false, drainPromise = null;
  const drain = () => {
    if (draining) return drainPromise;
    draining = true;
    drainPromise = (async () => {
      try {
        while (!hasFatal && results.has(committed)) {
          const index = committed;
          const outcome = results.get(index);
          results.delete(index);
          if (!outcome.ok) { failAt(outcome.error); return; }
          try {
            const pending = onResult(outcome.value, items[index], index);
            if (pending?.then) await pending;
          } catch (error) { failAt(error); return; }
          committed++;
          wakeAll();
        }
        if (!hasFatal && results.size > maxBuffered) {
          failAt(new Error(`mapOrdered: reorder buffer ${results.size} exceeded bound ${maxBuffered}`));
          return;
        }
        wakeAll();
      } finally {
        draining = false;
        drainPromise = null;
      }
    })();
    return drainPromise;
  };
  const worker = async slot => {
    while (!hasFatal && next < items.length && next < firstError) {
      // Reserve reorder capacity before assigning `next`: at most `maxBuffered` items ahead of
      // `committed` may be in flight or completed, so `results.size` never exceeds `maxBuffered`.
      while (!hasFatal && next < items.length && next < firstError && next - committed > maxBuffered) {
        await new Promise(resolve => waiters.add(resolve));
      }
      if (hasFatal || next >= items.length || next >= firstError) return;
      const index = next++;
      let outcome;
      try {
        outcome = { ok: true, value: await work(items[index], index, { slot, signal: abort.signal }) };
      } catch (error) {
        outcome = { ok: false, error };
        if (index < firstError) firstError = index;
      }
      if (!hasFatal) results.set(index, outcome);
      else if (outcome.ok || outcome.error !== fatalError) onDiscard?.(outcome);
      await drain();
    }
  };
  await Promise.all(Array.from({ length: limit }, (_, slot) => worker(slot)));
  if (drainPromise) await drainPromise;
  if (hasFatal) throw fatalError;
}

/** A pool of `size` build worker threads (`render-worker.mjs`, mode `build`), each rendering at
 * most one page at a time so synchronous work on sibling pages cannot consume another page's
 * render deadline. Outbound fetches route through `fetched` (the coordinator's shared HTTP cache)
 * with pull-driven request and response streaming bounded to `MAX_IPC_CHUNK_BYTES` in transit, and
 * diagnostics stream immediately to coordinator-owned sinks so abrupt worker termination never
 * leaks spool descriptors or drops earlier output from a crashing page. */
async function createBuildPool(dist, { buildOrigin, fetched, size, diagnosticSpoolDir }) {
  if (!Number.isInteger(size) || size < 1) throw new RangeError(`build pool size must be a positive integer, got ${size}`);
  const spawnSlot = () => {
    const diagFlowBuf = new SharedArrayBuffer(4);
    const diagFlow = new Int32Array(diagFlowBuf);
    const closeDiagFlow = () => {
      Atomics.store(diagFlow, 0, DIAG_FLOW_CLOSED);
      Atomics.notify(diagFlow, 0);
    };
    const releaseDiagBytes = n => {
      if (n <= 0) return;
      for (;;) {
        const cur = Atomics.load(diagFlow, 0);
        if (cur < 0) return;
        const next = Math.max(0, cur - n);
        if (Atomics.compareExchange(diagFlow, 0, cur, next) === cur) {
          Atomics.notify(diagFlow, 0);
          return;
        }
      }
    };
    const worker = new Worker(new URL('./render-worker.mjs', import.meta.url), {
      workerData: { mode: 'build', dist, buildOrigin, diagFlow: diagFlowBuf },
    });
    try {
      const activeFetches = new Map();
      const ready = Promise.withResolvers();
      const closed = Promise.withResolvers();
      ready.promise.catch(() => {});
      let readySettled = false, dead = null, current = null, nextId = 1;
      const stopFetchState = (reqId, state, reason = new DOMException('The operation was aborted.', 'AbortError')) => {
        state.aborted = true;
        state.resDone = true;
        state.reqDone = true;
        state.resRemainder = null;
        state.abort.abort(reason);
        const reqCtl = state.reqController;
        state.reqController = null;
        const wake = state.reqPullResolve;
        state.reqPullResolve = null;
        if (reqCtl) { try { reqCtl.error(reason); } catch {} }
        wake?.();
        const reader = state.resReader;
        state.resReader = null;
        reader?.cancel().catch(() => {});
        activeFetches.delete(reqId);
      };
      const abortFetches = () => {
        for (const [reqId, state] of [...activeFetches]) stopFetchState(reqId, state);
      };
      const failSlot = (error, { discardDiag = false } = {}) => {
        if (dead) return;
        dead = error;
        closeDiagFlow();
        abortFetches();
        try { worker.terminate(); } catch { closed.resolve(); }
        if (!readySettled) { readySettled = true; ready.reject(error); }
        if (current) {
          const pending = current;
          current = null;
          const diag = pending.diag.finish();
          if (discardDiag) {
            discardDiagnostics(diag, diagnosticSpoolDir);
            pending.reject(error);
          } else {
            pending.reject(attachDiagnostics(error, diag));
          }
        }
      };
      const safePost = (msg, transfer) => {
        if (dead) return;
        try {
          if (transfer?.length) worker.postMessage(msg, transfer);
          else worker.postMessage(msg);
        } catch (error) { failSlot(error); }
      };
      const maybeDeleteState = (reqId, state) => {
        if (state.resDone && state.reqDone) activeFetches.delete(reqId);
      };
      const pumpResChunk = async (reqId, state) => {
        if (state.aborted || dead || state.resDone || state.resPulling) return;
        state.resPulling = true;
        try {
          if (state.resRemainder) {
            const { chunk, remainder } = takeIpcChunk(state.resRemainder);
            state.resRemainder = remainder;
            safePost({ type: 'fetch-chunk', reqId, chunk }, [chunk.buffer]);
            return;
          }
          for (;;) {
            const reader = state.resReader;
            if (!reader || state.aborted || dead || state.resDone) return;
            const { done, value } = await reader.read();
            if (state.aborted || dead || state.resDone) { reader.cancel().catch(() => {}); return; }
            if (done) {
              state.resDone = true;
              state.resReader = null;
              try { reader.releaseLock(); } catch {}
              safePost({ type: 'fetch-end', reqId });
              maybeDeleteState(reqId, state);
              return;
            }
            const bytes = chunkToBytes(value);
            if (bytes.byteLength === 0) continue;
            const { chunk, remainder } = takeIpcChunk(bytes);
            state.resRemainder = remainder;
            safePost({ type: 'fetch-chunk', reqId, chunk }, [chunk.buffer]);
            return;
          }
        } catch (error) {
          const reader = state.resReader;
          state.resReader = null;
          try { reader?.releaseLock(); } catch {}
          if (!state.aborted && !dead) {
            safePost({ type: 'fetch-error', reqId, ...serializeError(error) });
          }
          // The worker tears down both sides on `fetch-error`; mirror that on the coordinator so an
          // open streaming upload cannot leak `activeFetches` or leave `request.signal` unaborted.
          stopFetchState(reqId, state, error);
        } finally {
          state.resPulling = false;
        }
      };
      const handleFetch = async msg => {
        const { reqId, url, method, headers, hasBody, fixedBody, bodyLength, cache, redirect, mode, referrer, referrerPolicy, integrity, keepalive } = msg;
        const hasFixedBody = fixedBody !== undefined;
        const isStreamingReq = hasBody && !hasFixedBody && method !== 'GET' && method !== 'HEAD';
        const abort = new AbortController();
        const state = {
          abort,
          resReader: null, resRemainder: null, resPulling: false, resDone: false,
          reqController: null, reqPullResolve: null, reqDone: !isStreamingReq,
          aborted: false,
        };
        activeFetches.set(reqId, state);
        try {
          const reqHeaders = isStreamingReq && Number.isSafeInteger(bodyLength) && bodyLength >= 0
            ? [...headers.filter(([k]) => k.toLowerCase() !== 'content-length'), ['content-length', String(bodyLength)]]
            : headers;
          const init = { method, headers: reqHeaders, cache, redirect, mode, referrer, referrerPolicy, integrity, signal: abort.signal };
          if (keepalive !== undefined) init.keepalive = keepalive;
          if (hasFixedBody && method !== 'GET' && method !== 'HEAD') {
            init.body = fixedBody;
          } else if (isStreamingReq) {
            init.body = new ReadableStream({
              start(controller) { state.reqController = controller; },
              pull() {
                if (state.aborted || dead || state.reqDone) return;
                return new Promise(resolve => {
                  state.reqPullResolve = resolve;
                  safePost({ type: 'fetch-req-pull', reqId });
                });
              },
              cancel(reason) {
                if (state.reqDone) return;
                state.reqDone = true;
                state.reqController = null;
                const wake = state.reqPullResolve;
                state.reqPullResolve = null;
                wake?.();
                if (!state.aborted && !dead) {
                  safePost({ type: 'fetch-req-cancel', reqId, message: reason?.message ?? String(reason ?? 'cancelled') });
                }
                maybeDeleteState(reqId, state);
              },
            }, { highWaterMark: 0 });
            init.duplex = 'half';
          }
          const response = await fetched(new Request(url, init));
          if (state.aborted || dead) { response.body?.cancel().catch(() => {}); state.resDone = true; maybeDeleteState(reqId, state); return; }
          const resHasBody = response.body !== null && !NULL_BODY_STATUS.has(response.status);
          if (resHasBody) state.resReader = response.body.getReader();
          else { state.resDone = true; maybeDeleteState(reqId, state); }
          safePost({
            type: 'fetch-head', reqId, status: response.status, statusText: response.statusText,
            headers: [...response.headers], url: response.url, redirected: response.redirected,
            fresh: response[FRESH] ?? 0, hasBody: resHasBody,
          });
        } catch (error) {
          if (!state.aborted && !dead) {
            safePost({ type: 'fetch-error', reqId, ...serializeError(error) });
          }
          stopFetchState(reqId, state, error);
        }
      };
      worker.addEventListener('error', event => failSlot(new Error(`build render worker failed: ${event.message || 'uncaught error'}`)));
      worker.addEventListener('close', event => { closed.resolve(); failSlot(new Error(`build render worker exited with code ${event.code}`)); });
      worker.addEventListener('message', ({ data }) => {
        if (dead) return;
        if (data.type === 'ready') { if (!readySettled) { readySettled = true; ready.resolve(); } return; }
        if (data.type === 'init-error') { failSlot(restoreError(data)); return; }
        if (data.type === 'fetch') { handleFetch(data); return; }
        if (data.type === 'fetch-pull') {
          const state = activeFetches.get(data.reqId);
          if (state) pumpResChunk(data.reqId, state);
          return;
        }
        if (data.type === 'fetch-req-chunk') {
          const state = activeFetches.get(data.reqId);
          if (state && !state.aborted && !state.reqDone && state.reqController) {
            try { state.reqController.enqueue(data.chunk); } catch {}
            const wake = state.reqPullResolve;
            state.reqPullResolve = null;
            wake?.();
          }
          return;
        }
        if (data.type === 'fetch-req-end') {
          const state = activeFetches.get(data.reqId);
          if (state && !state.reqDone) {
            state.reqDone = true;
            const ctl = state.reqController;
            state.reqController = null;
            const wake = state.reqPullResolve;
            state.reqPullResolve = null;
            if (!state.aborted && ctl) { try { ctl.close(); } catch {} }
            wake?.();
            maybeDeleteState(data.reqId, state);
          }
          return;
        }
        if (data.type === 'fetch-req-error') {
          const state = activeFetches.get(data.reqId);
          if (state && !state.reqDone) {
            state.reqDone = true;
            const ctl = state.reqController;
            state.reqController = null;
            const wake = state.reqPullResolve;
            state.reqPullResolve = null;
            if (!state.aborted && ctl) {
              try { ctl.error(restoreError(data)); } catch {}
            }
            wake?.();
            maybeDeleteState(data.reqId, state);
          }
          return;
        }
        if (data.type === 'fetch-res-cancel') {
          const state = activeFetches.get(data.reqId);
          if (state && !state.resDone) {
            state.resDone = true;
            state.resRemainder = null;
            const reader = state.resReader;
            state.resReader = null;
            reader?.cancel().catch(() => {});
            maybeDeleteState(data.reqId, state);
          }
          return;
        }
        if (data.type === 'fetch-abort') {
          const state = activeFetches.get(data.reqId);
          if (state) stopFetchState(data.reqId, state);
          return;
        }
        if (data.type === 'diag') {
          const byteLength = data.chunk instanceof Uint8Array ? data.chunk.byteLength : 0;
          try {
            if (current && data.id === current.id && (data.stream === 'stdout' || data.stream === 'stderr') && data.chunk instanceof Uint8Array) {
              current.diag.append(data.stream, data.chunk);
            }
          } catch (error) {
            failSlot(error);
          } finally {
            releaseDiagBytes(byteLength);
          }
          return;
        }
        if (!current || data.id !== current.id) return;
        const pending = current;
        current = null;
        if (data.type === 'result') {
          try {
            const value = data.value;
            const diag = pending.diag.finish();
            if (value && typeof value === 'object') value.diagnostics = diag;
            else discardDiagnostics(diag, diagnosticSpoolDir);
            pending.resolve(value);
          } catch (error) { pending.reject(error); }
        } else if (data.type === 'error') {
          try {
            const diag = pending.diag.finish();
            pending.reject(attachDiagnostics(restoreError(data), diag));
          } catch (error) { pending.reject(error); }
        }
      });
      const abortError = () => new DOMException('build render aborted', 'AbortError');
      return {
        ready: ready.promise,
        async render(location, deadline, signal) {
          if (dead) throw dead;
          if (signal?.aborted) throw abortError();
          if (current) throw new Error('build render worker is already busy');
          await ready.promise;
          if (dead) throw dead;
          if (signal?.aborted) throw abortError();
          const id = nextId++;
          const diag = createDiagnosticSink(diagnosticSpoolDir);
          return await new Promise((resolve, reject) => {
            const onAbort = () => { if (current?.id === id) failSlot(abortError(), { discardDiag: true }); };
            const cleanup = () => { signal?.removeEventListener('abort', onAbort); };
            current = {
              id,
              diag,
              resolve: value => { cleanup(); resolve(value); },
              reject: error => { cleanup(); reject(error); },
            };
            signal?.addEventListener('abort', onAbort, { once: true });
            safePost({ type: 'render', id, location, deadline });
          });
        },
        close() {
          failSlot(new Error('build render pool closed'), { discardDiag: true });
          let timer;
          return Promise.race([
            closed.promise,
            new Promise(resolve => { timer = setTimeout(resolve, 1000); }),
          ]).finally(() => clearTimeout(timer));
        },
      };
    } catch (error) {
      closeDiagFlow();
      try { worker.terminate(); } catch {}
      throw error;
    }
  };
  const slots = [];
  try {
    for (let i = 0; i < size; i++) slots.push(spawnSlot());
  } catch (error) {
    await Promise.allSettled(slots.map(slot => slot.close()));
    throw error;
  }
  return {
    ready: () => Promise.all(slots.map(slot => slot.ready)),
    render: (slotIndex, location, deadline, signal) => slots[slotIndex].render(location, deadline, signal),
    close: () => Promise.all(slots.map(slot => slot.close())),
  };
}

/** Render `pages` for a `--build` run, using isolated worker threads when `limit > 1` so sibling
 * synchronous work cannot exhaust another page's deadline, and sharing one HTTP cache across all
 * pages. Outcomes are delivered to `onResult(page, entry, index)` strictly in index order. */
export async function runBuildPages(dist, pages, { renderer, buildOrigin, base = '/', fetched, concurrency = BUILD_CONCURRENCY, deadline = 3000, mainRender, diagnosticSpoolDir = null, onResult } = {}) {
  if (!pages.length) return;
  const outbound = globalThis.fetch;
  const sharedFetch = fetched ?? cachingFetch((input, init) => outbound(input, { ...init, credentials: 'omit' }));
  const limit = Math.min(pages.length, Number.isFinite(concurrency) ? Math.max(1, Math.floor(concurrency)) : BUILD_CONCURRENCY);
  const ownSpoolDir = diagnosticSpoolDir ? null : makeSpoolDirPath();
  const spoolDir = diagnosticSpoolDir ?? ownSpoolDir;
  const discardOutcome = outcome => discardDiagnostics(
    outcome.ok ? outcome.value?.diagnostics : errorDiagnostics(outcome.error),
    spoolDir,
  );
  let pool = null, thrown = null;
  try {
    if (limit === 1) {
      const render = mainRender ? mainRender() : Object.assign(
        renderer(dist, { buildOrigin, fetched: sharedFetch, captureConsole: true, diagnosticSpoolDir: spoolDir }),
        { ahead: false },
      );
      await mapOrdered(pages, p => render(withBase(p.location, base), deadline), onResult, 1, discardOutcome);
      return;
    }
    pool = await createBuildPool(dist, { buildOrigin, fetched: sharedFetch, size: limit, diagnosticSpoolDir: spoolDir });
    // Wait for every worker to read `shell.html`/`index.html` before any `onResult` writes files.
    await pool.ready();
    await mapOrdered(
      pages,
      (p, _index, { slot, signal }) => pool.render(slot, withBase(p.location, base), deadline, signal),
      onResult,
      limit,
      discardOutcome,
    );
  } catch (error) {
    thrown = error;
    throw error;
  } finally {
    if (pool) await pool.close();
    if (ownSpoolDir) cleanupSpoolDir(ownSpoolDir, errorDiagnostics(thrown)?.spoolPath ?? null);
  }
}
