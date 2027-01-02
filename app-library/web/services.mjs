// Step 5a web host services for compiled app libraries: OPFS private files, bundled assets,
// and table-driven refusal messages (LLP 1279 step 5, P15).

import {
  VERSION,
  LIMIT_RECORDS,
  LIMIT_BYTES,
  EXPORT_SOURCE,
  EXPORT_FUNCTION,
  EVENT_OPENED,
  EVENT_CALL,
  EVENT_DROPPED,
  EVENT_REPLY,
  EVENT_REPLY_FAILED,
  EVENT_KEPT,
  EVENT_CLOCK,
  EVENT_TIMER_FIRED,
  EVENT_LIFE,
  EVENT_LIFE_TASK_RESULT,
  EVENT_FILE_RESULT,
  EVENT_BG_RESULT,
  EVENT_PACKAGE_RESULT,
  EVENT_PACKAGE_EVENT,
  EVENT_PLATFORM_MAIN_RESULT,
  EVENT_STREAM_DEMAND,
  WORK_ANSWER,
  WORK_FAIL,
  WORK_SEND,
  WORK_KEEP,
  WORK_RELEASE,
  WORK_AGAIN,
  WORK_REOPEN,
  WORK_ANSWER_VIEW,
  WORK_ANSWER_HANDLE,
  WORK_TIMER_SET,
  WORK_TIMER_CLEAR,
  WORK_LIFE_BEGIN_TASK,
  WORK_LIFE_END_TASK,
  WORK_SECRET,
  WORK_FILE,
  WORK_BG,
  WORK_PACKAGE_CALL,
  WORK_PACKAGE_SUBSCRIBE,
  WORK_PACKAGE_UNSUBSCRIBE,
  WORK_PLATFORM_MAIN,
  WORK_STREAM_OPEN,
  WORK_STREAM_EMIT,
  WORK_STREAM_EMIT_VIEW,
  WORK_STREAM_EMIT_HANDLE,
  WORK_STREAM_END,
  WORK_REFRESH,
  TAG_NUMBER,
  TAG_BOOL,
  TAG_TEXT,
  TAG_UNIT,
  TAG_NONE,
  TAG_SOME,
  TAG_LIST,
  TAG_RECORD,
  FILE_ASSET,
  FILE_PRIVATE_READ,
  FILE_PRIVATE_WRITE,
  FILE_PRIVATE_REMOVE,
  FILE_PRIVATE_LIST,
  STREAM_LATEST,
  STREAM_EVERY,
  NET_ERR_OTHER,
} from './abi.mjs';

const UTF8_DECODE = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const UTF8_ENCODE = new TextEncoder();
const DEEPEST = 64;

export const WEB_REFUSAL_LIFE_BG_TASK =
  'A web page cannot request extra background execution time after the page hides.';
export const WEB_REFUSAL_SECRETS =
  'A web page has no hardware-backed system secret store; keep secrets on a native host or on your server.';
export const WEB_REFUSAL_HOST_FILES =
  'A web page has no native filesystem folders or OS file watchers; use exact_app::files::private (OPFS) or exact_app::files::asset.';
export const WEB_REFUSAL_PLATFORM =
  'A web page has no native window, activity, or view controller handles; use browser APIs or device packages instead.';
export const WEB_REFUSAL_BACKGROUND =
  'A web page cannot wake an app in the background after the tab closes.';

/** Why a call has no answer. `unknown` is true when a write may have happened. */
export class LibraryFailure extends Error {
  constructor(kind, message, code = null) {
    super(message);
    this.name = 'LibraryFailure';
    this.kind = kind;
    this.code = code;
    this.unknown = kind === 'unknown';
  }
}

/** Plan value writer for event batches. */
export class Writer {
  constructor(capacity = 256) {
    this.buf = new Uint8Array(capacity);
    this.view = new DataView(this.buf.buffer);
    this.length = 0;
  }

  ensure(extra) {
    const need = this.length + extra;
    if (need <= this.buf.byteLength) return;
    let cap = this.buf.byteLength;
    while (cap < need) cap *= 2;
    const grown = new Uint8Array(cap);
    grown.set(this.buf.subarray(0, this.length));
    this.buf = grown;
    this.view = new DataView(this.buf.buffer);
  }

  number(v) {
    this.ensure(9);
    this.buf[this.length++] = TAG_NUMBER;
    this.view.setFloat64(this.length, v, true);
    this.length += 8;
  }

  bool(v) {
    this.ensure(2);
    this.buf[this.length++] = TAG_BOOL;
    this.buf[this.length++] = v ? 1 : 0;
  }

  text(s) {
    const bytes = UTF8_ENCODE.encode(s);
    this.ensure(5 + bytes.byteLength);
    this.buf[this.length++] = TAG_TEXT;
    this.view.setUint32(this.length, bytes.byteLength, true);
    this.length += 4;
    this.buf.set(bytes, this.length);
    this.length += bytes.byteLength;
  }

  list(count) {
    this.ensure(5);
    this.buf[this.length++] = TAG_LIST;
    this.view.setUint32(this.length, count, true);
    this.length += 4;
  }

  raw(bytes) {
    this.ensure(bytes.byteLength);
    this.buf.set(bytes, this.length);
    this.length += bytes.byteLength;
  }

  unit() {
    this.ensure(1);
    this.buf[this.length++] = TAG_UNIT;
  }

  none() {
    this.ensure(1);
    this.buf[this.length++] = TAG_NONE;
  }

  some() {
    this.ensure(1);
    this.buf[this.length++] = TAG_SOME;
  }

  value(v) {
    if (v === undefined) this.unit();
    else if (v === null) this.none();
    else if (typeof v === 'boolean') this.bool(v);
    else if (typeof v === 'number') this.number(v);
    else if (typeof v === 'string') this.text(v);
    else if (Array.isArray(v)) {
      this.list(v.length);
      for (const item of v) this.value(item);
    } else if (v && typeof v === 'object' && 'some' in v) {
      this.some();
      this.value(v.some);
    } else {
      throw new TypeError(`unsupported value ${typeof v}`);
    }
  }
}

/** Validates and decodes values in the plan's encoding (matches `exact-plan`). */
export class Reader {
  constructor(bytes) {
    this.bytes = bytes;
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    this.at = 0;
  }

  left() {
    return this.bytes.byteLength - this.at;
  }

  u8() {
    if (this.at >= this.bytes.byteLength) throw new Error('truncated value');
    return this.bytes[this.at++];
  }

  u32() {
    if (this.left() < 4) throw new Error('truncated count');
    const v = this.view.getUint32(this.at, true);
    this.at += 4;
    return v;
  }

  f64() {
    if (this.left() < 8) throw new Error('truncated number');
    const v = this.view.getFloat64(this.at, true);
    this.at += 8;
    if (!Number.isFinite(v)) throw new Error('non-finite number');
    return v;
  }

  text() {
    const len = this.u32();
    if (len > this.left()) throw new Error('truncated text');
    const slice = this.bytes.subarray(this.at, this.at + len);
    this.at += len;
    return UTF8_DECODE.decode(slice);
  }

  sliceValue(depth = 0) {
    const start = this.at;
    this.skip(depth);
    return this.bytes.slice(start, this.at);
  }

  readValue(depth = 0) {
    if (depth > DEEPEST) throw new Error('value too deep');
    const tag = this.u8();
    switch (tag) {
      case TAG_NUMBER:
        return this.f64();
      case TAG_BOOL:
        return this.u8() !== 0;
      case TAG_TEXT:
        return this.text();
      case TAG_UNIT:
        return undefined;
      case TAG_NONE:
        return null;
      case TAG_SOME:
        return { some: this.readValue(depth + 1) };
      case TAG_LIST:
      case TAG_RECORD: {
        const count = this.u32();
        if (count > this.left()) throw new Error('truncated container');
        const arr = new Array(count);
        for (let i = 0; i < count; i++) arr[i] = this.readValue(depth + 1);
        return arr;
      }
      default:
        throw new Error(`unknown value tag ${tag}`);
    }
  }

  skip(depth = 0) {
    if (depth > DEEPEST) throw new Error('value too deep');
    const tag = this.u8();
    switch (tag) {
      case TAG_NUMBER:
        this.f64();
        return;
      case TAG_BOOL:
        this.u8();
        return;
      case TAG_TEXT:
        this.text();
        return;
      case TAG_UNIT:
      case TAG_NONE:
        return;
      case TAG_SOME:
        this.skip(depth + 1);
        return;
      case TAG_LIST:
      case TAG_RECORD: {
        const count = this.u32();
        if (count > this.left()) throw new Error('truncated container');
        for (let i = 0; i < count; i++) this.skip(depth + 1);
        return;
      }
      default:
        throw new Error(`unknown value tag ${tag}`);
    }
  }
}

export function asBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  throw new TypeError('expected bytes as a Uint8Array');
}

export function isWhole(n) {
  return typeof n === 'number' && Number.isFinite(n) && n >= 0 && n < 9e15 && Math.trunc(n) === n;
}

const MAX_TIMEOUT_MS = 0x7fffffff;

/**
 * Arms a timer that may exceed JavaScript's 32-bit signed `setTimeout` limit (~24.8 days),
 * re-arming in chunks until `delayMs` elapses while `isLive()` stays true.
 */
export function scheduleChunkedTimeout(delayMs, isLive, onHandle, onFire) {
  const step = (remainingMs) => {
    const slice = Math.min(remainingMs, MAX_TIMEOUT_MS);
    const next = remainingMs - slice;
    const handle = setTimeout(() => {
      if (!isLive()) return;
      if (next > 0) {
        step(next);
        return;
      }
      onFire();
    }, slice);
    handle?.unref?.();
    onHandle(handle);
  };
  step(Math.max(0, delayMs));
}

export function decodeExports(bytes) {
  const reader = new Reader(bytes);
  try {
    if (reader.u8() !== TAG_LIST) return null;
    const count = reader.u32();
    if (count > reader.left()) return null;
    const result = new Array(count);
    for (let i = 0; i < count; i++) {
      if (reader.u8() !== TAG_LIST || reader.u32() !== 3) return null;
      if (reader.u8() !== TAG_NUMBER) return null;
      const kind = reader.f64();
      let isFunction;
      if (kind === EXPORT_SOURCE) isFunction = false;
      else if (kind === EXPORT_FUNCTION) isFunction = true;
      else return null;
      if (reader.u8() !== TAG_TEXT) return null;
      const name = reader.text();
      if (reader.u8() !== TAG_TEXT) return null;
      const digest = reader.text();
      result[i] = Object.freeze({ function: isFunction, name, digest });
    }
    return reader.left() === 0 ? Object.freeze(result) : null;
  } catch {
    return null;
  }
}

const BATCH_SIZE = 16;
const VIEW_SIZE = 16;

export function copyWorkOut(memory, workPtr) {
  const buf = memory.buffer;
  if (workPtr + BATCH_SIZE > buf.byteLength) {
    return { error: 'work batch outside memory' };
  }
  const dv = new DataView(buf);
  const recData = dv.getUint32(workPtr, true);
  const recLen = dv.getUint32(workPtr + 4, true);
  const viewsData = dv.getUint32(workPtr + 8, true);
  const viewCount = dv.getUint32(workPtr + 12, true);

  let room = LIMIT_BYTES;
  if (recLen > room) return { error: 'WebAssembly memory limit: batch exceeds 16 MiB' };
  room -= recLen;
  let records;
  if (recLen === 0) {
    records = new Uint8Array(0);
  } else {
    if (recData === 0 || recData + recLen > buf.byteLength) {
      return { error: 'bytes outside memory' };
    }
    records = new Uint8Array(buf, recData, recLen).slice();
  }
  if (viewCount > LIMIT_RECORDS) {
    return { error: 'WebAssembly memory limit: too many views in batch' };
  }
  const views = new Array(viewCount);
  if (viewCount > 0) {
    const viewsBytes = viewCount * VIEW_SIZE;
    if (viewsData === 0 || (viewsData & 7) !== 0 || viewsData + viewsBytes > buf.byteLength) {
      return { error: 'views outside memory' };
    }
    for (let i = 0; i < viewCount; i++) {
      const off = viewsData + i * VIEW_SIZE;
      const handle = dv.getBigUint64(off, true);
      if (handle !== 0n) return { error: 'a view in work with a handle' };
      const vData = dv.getUint32(off + 8, true);
      const vLen = dv.getUint32(off + 12, true);
      if (vLen > room) return { error: 'WebAssembly memory limit: batch exceeds 16 MiB' };
      room -= vLen;
      if (vLen === 0) {
        views[i] = new Uint8Array(0);
      } else {
        if (vData === 0 || vData + vLen > buf.byteLength) {
          return { error: 'view bytes outside memory' };
        }
        views[i] = new Uint8Array(buf, vData, vLen).slice();
      }
    }
  }
  return { records, views };
}

export function splitPrivatePath(raw) {
  if (typeof raw !== 'string') {
    throw Object.assign(new Error('invalid path'), { code: 'E_INVALID' });
  }
  const parts = raw.split('/').filter((p) => p.length > 0 && p !== '.');
  for (const part of parts) {
    if (part === '..' || part.includes('\\') || part.includes('\0')) {
      throw Object.assign(new Error(`path escapes private root: ${raw}`), { code: 'E_INVALID' });
    }
  }
  return parts;
}

/**
 * Origin Private File System store (`navigator.storage.getDirectory()`) with an isolated
 * in-memory fallback when run outside a browser context (such as unit tests).
 */
export function createOpfsStore() {
  const memFallback = new Map();
  const hasOpfs =
    typeof navigator !== 'undefined' && typeof navigator?.storage?.getDirectory === 'function';

  async function walkDir(parts, create) {
    let dir = await navigator.storage.getDirectory();
    for (const part of parts) {
      dir = await dir.getDirectoryHandle(part, { create });
    }
    return dir;
  }

  async function uploadFile(source, signal) {
    if (source instanceof Blob) return source;
    if (typeof source?.getFile === 'function') return source.getFile();
    if (typeof source === 'string' && source.startsWith('blob:')) {
      try {
        const res = await fetch(source, { mode: 'same-origin', credentials: 'omit', signal });
        if (!res.ok) throw new Error(res.statusText);
        return await res.blob();
      } catch (err) {
        if (signal?.aborted) throw err;
        throw Object.assign(new Error('The picked file is no longer available.'), { code: 'E_NOT_FOUND' });
      }
    }
    const parts = splitPrivatePath(source);
    if (!parts.length || /^(\/|[a-z][\w+.-]*:)/i.test(source)) {
      throw Object.assign(new Error('Expected a relative private path or a picked file.'), { code: 'E_INVALID' });
    }
    if (!hasOpfs) {
      const bytes = memFallback.get(parts.join('/'));
      if (bytes) return bytes;
      throw Object.assign(new Error(`file not found: ${source}`), { code: 'E_NOT_FOUND' });
    }
    const dir = await walkDir(parts.slice(0, -1), false);
    const handle = await dir.getFileHandle(parts.at(-1));
    return handle.getFile();
  }

  return {
    async read(rel) {
      const parts = splitPrivatePath(rel);
      if (parts.length === 0) throw Object.assign(new Error('empty path'), { code: 'E_INVALID' });
      if (!hasOpfs) {
        const key = parts.join('/');
        return memFallback.has(key) ? memFallback.get(key).slice() : null;
      }
      try {
        const dir = await walkDir(parts.slice(0, -1), false);
        const fh = await dir.getFileHandle(parts[parts.length - 1], { create: false });
        return new Uint8Array(await (await fh.getFile()).arrayBuffer());
      } catch (err) {
        if (err?.name === 'NotFoundError') return null;
        throw err;
      }
    },

    async write(rel, bytes) {
      const parts = splitPrivatePath(rel);
      if (parts.length === 0) throw Object.assign(new Error('empty path'), { code: 'E_INVALID' });
      const data = asBytes(bytes);
      if (!hasOpfs) {
        memFallback.set(parts.join('/'), data.slice());
        return;
      }
      const dir = await walkDir(parts.slice(0, -1), true);
      const fh = await dir.getFileHandle(parts[parts.length - 1], { create: true });
      const writable = await fh.createWritable();
      try {
        await writable.write(data);
        await writable.close();
      } catch (err) {
        if (typeof writable.abort === 'function') {
          await writable.abort().catch(() => {});
        }
        throw err;
      }
    },

    async remove(rel) {
      const parts = splitPrivatePath(rel);
      if (parts.length === 0) throw Object.assign(new Error('empty path'), { code: 'E_INVALID' });
      if (!hasOpfs) {
        memFallback.delete(parts.join('/'));
        return;
      }
      try {
        const dir = await walkDir(parts.slice(0, -1), false);
        await dir.removeEntry(parts[parts.length - 1], { recursive: false });
      } catch (err) {
        if (err?.name !== 'NotFoundError') throw err;
      }
    },

    async list(rel) {
      const parts = splitPrivatePath(rel);
      if (!hasOpfs) {
        const prefix = parts.length ? `${parts.join('/')}/` : '';
        const names = new Set();
        for (const key of memFallback.keys()) {
          if (key.startsWith(prefix)) {
            const rest = key.slice(prefix.length);
            const seg = rest.split('/')[0];
            if (seg) names.add(seg);
          }
        }
        return [...names].sort();
      }
      try {
        const dir = await walkDir(parts, false);
        const names = [];
        for await (const [name] of dir.entries()) names.push(name);
        names.sort();
        return names;
      } catch (err) {
        if (err?.name === 'NotFoundError') return [];
        throw err;
      }
    },

    async openReadBlob(source, start = 0, length = null, signal) {
      if (!Number.isSafeInteger(start) || (length != null && !Number.isSafeInteger(length))) {
        throw Object.assign(new Error('upload offsets must be whole numbers'), { code: 'E_INVALID' });
      }
      const file = await uploadFile(source, signal);
      const size = file.size ?? file.byteLength;
      if (start < 0 || start > size) {
        throw Object.assign(new Error(`upload start ${start} exceeds file length ${size}`), { code: 'E_INVALID' });
      }
      if (length != null && (length < 0 || length > size - start)) {
        throw Object.assign(
          new Error(`upload length ${length} exceeds remaining bytes ${size - start}`),
          { code: 'E_INVALID' },
        );
      }
      const end = length == null ? size : start + length;
      return file instanceof Uint8Array ? file.subarray(start, end) : file.slice(start, end);
    },

    async openWritable(rel) {
      const parts = splitPrivatePath(rel);
      if (parts.length === 0) throw Object.assign(new Error('empty path'), { code: 'E_INVALID' });
      if (!hasOpfs) {
        const key = parts.join('/');
        const chunks = [];
        let total = 0;
        return {
          async write(chunk) {
            const b = asBytes(chunk);
            chunks.push(b.slice());
            total += b.byteLength;
          },
          async close() {
            const out = new Uint8Array(total);
            let at = 0;
            for (const c of chunks) {
              out.set(c, at);
              at += c.byteLength;
            }
            memFallback.set(key, out);
          },
          async abort() {
            chunks.length = 0;
            total = 0;
          },
        };
      }
      const dir = await walkDir(parts.slice(0, -1), true);
      const fh = await dir.getFileHandle(parts[parts.length - 1], { create: true });
      const writable = await fh.createWritable();
      return {
        write: (chunk) => writable.write(chunk),
        close: () => writable.close(),
        abort: () => writable.abort(),
      };
    },
  };
}

/** Dispatches a `WORK_FILE` record on the web (OPFS private storage, bundled assets, refusals). */
export function handleWebFileWork(opfs, hostServices, replies, token, item, signal) {
  const fail = (code, message) => {
    replies.giveService(token, EVENT_FILE_RESULT, { ok: false, code, message });
  };
  const ok = (meta, data = null) => {
    replies.giveService(token, EVENT_FILE_RESULT, { ok: true, meta, data });
  };
  if (typeof hostServices.file === 'function') {
    hostServices.file(token, item, replies);
    return;
  }
  switch (item.action) {
    case FILE_PRIVATE_READ:
      opfs.read(item.arg).then(
        (bytes) => (bytes === null ? ok(false, null) : ok(true, bytes)),
        (err) => fail(err?.code ?? 'E_IO', String(err?.message ?? err)),
      );
      break;
    case FILE_PRIVATE_WRITE:
      opfs.write(item.arg, item.data ?? new Uint8Array(0)).then(
        () => ok(undefined),
        (err) => fail(err?.code ?? 'E_IO', String(err?.message ?? err)),
      );
      break;
    case FILE_PRIVATE_REMOVE:
      opfs.remove(item.arg).then(
        () => ok(undefined),
        (err) => fail(err?.code ?? 'E_IO', String(err?.message ?? err)),
      );
      break;
    case FILE_PRIVATE_LIST:
      opfs.list(item.arg).then(
        (names) => ok(names),
        (err) => fail(err?.code ?? 'E_IO', String(err?.message ?? err)),
      );
      break;
    case FILE_ASSET: {
      try {
        const parts = splitPrivatePath(item.arg);
        if (parts.length === 0) {
          fail('E_INVALID', 'empty asset path');
          return;
        }
        const base =
          typeof hostServices.assetBase === 'string'
            ? hostServices.assetBase
            : (globalThis.location?.href ?? null);
        if (!base || typeof fetch !== 'function') {
          fail('E_NOT_FOUND', `asset not available: ${item.arg}`);
          return;
        }
        const url = new URL(`assets/${parts.join('/')}`, base);
        fetch(url, signal ? { signal } : undefined)
          .then(async (res) => {
            if (!res.ok) {
              fail('E_NOT_FOUND', `asset ${item.arg} returned HTTP ${res.status}`);
              return;
            }
            ok(undefined, new Uint8Array(await res.arrayBuffer()));
          })
          .catch((err) => fail('E_IO', String(err?.message ?? err)));
      } catch (err) {
        fail(err?.code ?? 'E_INVALID', String(err?.message ?? err));
      }
      break;
    }
    default:
      fail('E_UNSUPPORTED', WEB_REFUSAL_HOST_FILES);
      break;
  }
}

const LIBRARY_SIZE = 44;
const REQUIRED_EXPORTS = [
  ['memory', 'memory'],
  ['exact_library', 'function'],
  ['exact_reserve', 'function'],
  ['exact_open', 'function'],
  ['exact_turn', 'function'],
  ['exact_release', 'function'],
  ['exact_close', 'function'],
];

/** Reserves `length` bytes aligned to 8 in `instance` memory; returns 0 if refused. */
export function reserve(instance, length) {
  if (length < 0 || length > 0x7fffffff) return 0;
  const ptr = instance.exports.exact_reserve(length) >>> 0;
  const buf = instance.exports.memory.buffer;
  if (ptr === 0 || (ptr & 7) !== 0 || ptr + length > buf.byteLength) return 0;
  return ptr;
}

export function isBrowserLibrary(module) {
  return module !== null && typeof module === 'object' && typeof module.instantiate === 'function';
}

export function instantiateModule(module, imports) {
  return isBrowserLibrary(module)
    ? module.instantiate(imports)
    : new WebAssembly.Instance(module, imports);
}

function checkModuleShape(module) {
  if (!(module instanceof WebAssembly.Module)) {
    throw new TypeError('expected a WebAssembly.Module');
  }
  for (const imp of WebAssembly.Module.imports(module)) {
    if (imp.module !== 'exact' || imp.kind !== 'function' || (imp.name !== 'wake' && imp.name !== 'read')) {
      throw new Error(`disallowed WebAssembly import ${imp.module}.${imp.name} (${imp.kind})`);
    }
  }
  const exportKinds = new Map();
  for (const exp of WebAssembly.Module.exports(module)) {
    exportKinds.set(exp.name, exp.kind);
  }
  for (const [name, kind] of REQUIRED_EXPORTS) {
    if (exportKinds.get(name) !== kind) {
      throw new Error(`the library does not export ${kind} ${name}`);
    }
  }
  return exportKinds;
}

function checkBrowserExports(exports) {
  if (!exports || typeof exports !== 'object') {
    throw new TypeError('expected browser library instantiate() to return { exports }');
  }
  const exportKinds = new Map();
  for (const [name, value] of Object.entries(exports)) {
    if (value instanceof WebAssembly.Memory) exportKinds.set(name, 'memory');
    else if (typeof value === 'function') exportKinds.set(name, 'function');
  }
  for (const [name, kind] of REQUIRED_EXPORTS) {
    if (exportKinds.get(name) !== kind) {
      throw new Error(`the library does not export ${kind} ${name}`);
    }
  }
  return exportKinds;
}

// The descriptor qualifies a module function as $scope$package$name.
// Each Wasm instance exports the author's local identifier.
export function directSymbol(name) {
  return 'exact_function_' + name.slice(name.lastIndexOf('$') + 1);
}

export function inspectWasmModule(module) {
  const inert = { exact: { wake() {}, read() { return 1; } } };
  let exportKinds;
  let instance;
  if (isBrowserLibrary(module)) {
    instance = module.instantiate(inert);
    exportKinds = checkBrowserExports(instance.exports);
  } else {
    exportKinds = checkModuleShape(module);
    instance = new WebAssembly.Instance(module, inert);
  }
  const ptr = instance.exports.exact_library() >>> 0;
  const buf = instance.exports.memory.buffer;
  if (ptr === 0 || (ptr & 3) !== 0 || ptr + LIBRARY_SIZE > buf.byteLength) {
    throw new Error('the library gave no valid table');
  }
  const dv = new DataView(buf);
  const modVersion = dv.getUint32(ptr, true);
  const size = dv.getUint32(ptr + 4, true);
  if (modVersion !== VERSION || size !== LIBRARY_SIZE) {
    throw new Error(
      `the library has version ${modVersion} of the interface in ${size} bytes, and this build of Exact has version ${VERSION} in ${LIBRARY_SIZE} bytes`,
    );
  }
  const exportsPtr = dv.getUint32(ptr + 8, true);
  const exportsLen = dv.getUint32(ptr + 12, true);
  const functionCount = dv.getUint32(ptr + 20, true);
  if (exportsPtr === 0 || exportsLen > LIMIT_BYTES || exportsPtr + exportsLen > buf.byteLength) {
    throw new Error('the library gave no exports');
  }
  const exportsBytes = new Uint8Array(buf, exportsPtr, exportsLen).slice();
  const exports = decodeExports(exportsBytes);
  if (!exports) throw new Error("the library's exports do not decode");
  const functions = exports.filter((entry) => entry.function);
  if (functions.length !== functionCount) {
    throw new Error(`the library exports ${functions.length} functions and gives ${functionCount}`);
  }
  for (const fn of functions) {
    const symbol = directSymbol(fn.name);
    if (exportKinds.get(symbol) !== 'function') {
      throw new Error(`the library exports function ${fn.name} without ${symbol}`);
    }
  }
  return { exports, instance };
}

export class Events {
  constructor() {
    this.count = 0;
    this.writer = new Writer();
    this.writer.list(0);
    this.views = [];
    this.viewMap = new Map();
  }

  isEmpty() {
    return this.count === 0;
  }

  isFull() {
    return this.count >= LIMIT_RECORDS;
  }

  begin(kind, fields) {
    this.count++;
    this.writer.list(fields + 1);
    this.writer.number(kind);
  }

  addView(handle, bytes) {
    const place = this.views.length;
    this.writer.number(place);
    this.views.push([handle, bytes]);
    this.viewMap.set(handle, bytes);
  }

  opened(afterFailure) {
    this.begin(EVENT_OPENED, 1);
    this.writer.bool(afterFailure);
  }

  call(id, source, args, tables) {
    this.begin(EVENT_CALL, 4);
    this.writer.number(id);
    this.writer.text(source);
    this.writer.raw(args);
    this.writer.list(tables.length);
    for (const [handle, bytes] of tables) this.addView(handle, bytes);
  }

  dropped(id) {
    this.begin(EVENT_DROPPED, 1);
    this.writer.number(id);
  }

  reply(request, reply, handle) {
    if (reply.ok) {
      const headers = reply.headers ?? [];
      this.begin(EVENT_REPLY, 4);
      this.writer.number(request);
      this.writer.number(reply.status);
      this.writer.list(headers.length);
      for (const [name, value] of headers) {
        this.writer.list(2);
        this.writer.text(String(name));
        this.writer.text(String(value));
      }
      this.addView(handle, asBytes(reply.body));
    } else {
      this.begin(EVENT_REPLY_FAILED, 3);
      this.writer.number(request);
      this.writer.text(String(reply.reason));
      this.writer.number(reply.errorKind ?? NET_ERR_OTHER);
    }
  }

  kept(handle, ok) {
    this.begin(EVENT_KEPT, 2);
    this.writer.number(Number(handle));
    this.writer.bool(ok);
  }

  clock(wallSecs, wallNanos, monoSecs, monoNanos, entropy) {
    this.begin(EVENT_CLOCK, 5);
    this.writer.number(wallSecs);
    this.writer.number(wallNanos);
    this.writer.number(monoSecs);
    this.writer.number(monoNanos);
    this.writer.list(8);
    for (let i = 0; i < 8; i++) this.writer.number(entropy[i] >>> 0);
  }

  timerFired(timerId) {
    this.begin(EVENT_TIMER_FIRED, 1);
    this.writer.number(timerId);
  }

  life(kind, taskId = 0) {
    this.begin(EVENT_LIFE, 2);
    this.writer.number(kind);
    this.writer.number(taskId);
  }

  lifeTaskResult(request, ok, taskId, remainingMs, code, message) {
    this.begin(EVENT_LIFE_TASK_RESULT, 6);
    this.writer.number(request);
    this.writer.bool(ok);
    this.writer.number(taskId);
    if (remainingMs === null || remainingMs === undefined) {
      this.writer.none();
    } else {
      this.writer.some();
      this.writer.number(remainingMs);
    }
    this.writer.text(code);
    this.writer.text(message);
  }

  dataMetaResult(eventKind, request, ok, dataBytes, handle, meta, code, message) {
    this.begin(eventKind, 6);
    this.writer.number(request);
    this.writer.bool(ok);
    if (ok && dataBytes !== null && dataBytes !== undefined) {
      this.writer.some();
      this.addView(handle, asBytes(dataBytes));
    } else {
      this.writer.none();
    }
    this.writer.value(ok ? meta : undefined);
    this.writer.text(code);
    this.writer.text(message);
  }

  bgResult(request, ok, value, code, message) {
    this.begin(EVENT_BG_RESULT, 5);
    this.writer.number(request);
    this.writer.bool(ok);
    this.writer.value(ok ? value : undefined);
    this.writer.text(code);
    this.writer.text(message);
  }

  packageResult(request, ok, valueBytes, viewEntries, code, message) {
    this.begin(EVENT_PACKAGE_RESULT, 6);
    this.writer.number(request);
    this.writer.bool(ok);
    if (ok && valueBytes && valueBytes.byteLength > 0) this.writer.raw(valueBytes);
    else this.writer.unit();
    const list = ok && Array.isArray(viewEntries) ? viewEntries : [];
    this.writer.list(list.length);
    for (const [handle, bytes] of list) this.addView(handle, asBytes(bytes));
    this.writer.text(code);
    this.writer.text(message);
  }

  packageEvent(subId, evKind, payloadBytes, viewEntries, code, message) {
    this.begin(EVENT_PACKAGE_EVENT, 6);
    this.writer.number(subId);
    this.writer.number(evKind);
    if (payloadBytes && payloadBytes.byteLength > 0) this.writer.raw(payloadBytes);
    else this.writer.unit();
    const list = Array.isArray(viewEntries) ? viewEntries : [];
    this.writer.list(list.length);
    for (const [handle, bytes] of list) this.addView(handle, asBytes(bytes));
    this.writer.text(code);
    this.writer.text(message);
  }

  platformMainResult(request, ok, code, message) {
    this.begin(EVENT_PLATFORM_MAIN_RESULT, 4);
    this.writer.number(request);
    this.writer.bool(ok);
    this.writer.text(code);
    this.writer.text(message);
  }

  streamDemand(call, credits) {
    this.begin(EVENT_STREAM_DEMAND, 2);
    this.writer.number(call);
    this.writer.number(credits);
  }

  viewed(handle) {
    return this.viewMap.get(handle);
  }

  prependClock(wallSecs, wallNanos, monoSecs, monoNanos, entropy) {
    const pre = new Writer(128);
    pre.list(this.count + 1);
    pre.list(6);
    pre.number(EVENT_CLOCK);
    pre.number(wallSecs);
    pre.number(wallNanos);
    pre.number(monoSecs);
    pre.number(monoNanos);
    pre.list(8);
    for (let i = 0; i < 8; i++) pre.number(entropy[i] >>> 0);
    const rest = this.writer.buf.subarray(5, this.writer.length);
    pre.raw(rest);
    this.writer = pre;
    this.count += 1;
  }

  recordsBytes() {
    this.writer.view.setUint32(1, this.count, true);
    return this.writer.buf.subarray(0, this.writer.length);
  }
}

export function decodeWorkBatch(records, views, decodeExtra) {
  if (records.byteLength === 0) return [];
  const reader = new Reader(records);
  if (reader.u8() !== TAG_LIST) throw new Error('the work is not a list');
  const count = reader.u32();
  if (count > LIMIT_RECORDS) throw new Error('WebAssembly memory limit: batch exceeds 4,096 records');
  if (count > reader.left()) throw new Error('truncated work');
  const out = new Array(count);
  const expectWhole = () => {
    if (reader.u8() !== TAG_NUMBER) throw new Error('expected a whole number');
    const n = reader.f64();
    if (!isWhole(n)) throw new Error('expected a whole number');
    return n;
  };
  const expectText = () => {
    if (reader.u8() !== TAG_TEXT) throw new Error('expected text');
    return reader.text();
  };
  const expectBool = () => {
    if (reader.u8() !== TAG_BOOL) throw new Error('expected bool');
    const b = reader.u8();
    if (b > 1) throw new Error('invalid bool');
    return b === 1;
  };
  const expectViewList = () => {
    if (reader.u8() !== TAG_LIST) throw new Error('wrong view list');
    const vc = reader.u32();
    if (vc > reader.left()) throw new Error('truncated view list');
    const list = new Array(vc);
    for (let j = 0; j < vc; j++) {
      const place = expectWhole();
      if (place >= views.length) throw new Error('view index out of range');
      list[j] = views[place];
    }
    return list;
  };
  const readOptView = (label) => {
    const tag = reader.u8();
    if (tag === TAG_NONE) return null;
    if (tag === TAG_SOME) {
      const place = expectWhole();
      if (place >= views.length) throw new Error('view index out of range');
      return views[place];
    }
    throw new Error(`wrong ${label} option`);
  };
  for (let i = 0; i < count; i++) {
    if (reader.u8() !== TAG_LIST) throw new Error('a record is not a list');
    const fields = reader.u32();
    if (fields === 0) throw new Error('empty record');
    const kind = expectWhole();
    switch (kind) {
      case WORK_ANSWER:
        if (fields !== 3) throw new Error('wrong answer record');
        out[i] = { kind, call: expectWhole(), value: reader.sliceValue(2) };
        break;
      case WORK_ANSWER_VIEW: {
        if (fields !== 3) throw new Error('wrong answer view record');
        const call = expectWhole();
        const place = expectWhole();
        if (place >= views.length) throw new Error('view index out of range');
        out[i] = { kind, call, value: views[place] };
        break;
      }
      case WORK_ANSWER_HANDLE:
        if (fields !== 3) throw new Error('wrong answer handle record');
        out[i] = { kind, call: expectWhole(), handle: BigInt(expectWhole()) };
        break;
      case WORK_FAIL:
        if (fields !== 4) throw new Error('wrong fail record');
        out[i] = { kind, call: expectWhole(), code: expectText(), message: expectText() };
        break;
      case WORK_SEND: {
        if (fields !== 8) throw new Error('wrong send record');
        const call = expectWhole();
        const request = expectWhole();
        const method = expectText();
        const url = expectText();
        if (reader.u8() !== TAG_LIST) throw new Error('wrong headers list');
        const headerCount = reader.u32();
        if (headerCount > reader.left()) throw new Error('truncated headers');
        const headers = [];
        for (let j = 0; j < headerCount; j++) {
          if (reader.u8() !== TAG_LIST || reader.u32() !== 2) throw new Error('wrong header pair');
          headers.push([expectText(), expectText()]);
        }
        const body = readOptView('body');
        const timeoutTag = reader.u8();
        let timeout = null;
        if (timeoutTag === TAG_SOME) timeout = expectWhole();
        else if (timeoutTag !== TAG_NONE) throw new Error('wrong timeout option');
        out[i] = { kind, call, request, requestObj: { method, url, headers, body, timeout } };
        break;
      }
      case WORK_KEEP:
        if (fields !== 2) throw new Error('wrong keep record');
        out[i] = { kind, handle: BigInt(expectWhole()) };
        break;
      case WORK_RELEASE:
        if (fields !== 2) throw new Error('wrong release record');
        out[i] = { kind, handle: BigInt(expectWhole()) };
        break;
      case WORK_AGAIN:
        if (fields !== 1) throw new Error('wrong again record');
        out[i] = { kind };
        break;
      case WORK_REOPEN:
        if (fields !== 1) throw new Error('wrong reopen record');
        out[i] = { kind };
        break;
      case WORK_TIMER_SET: {
        if (fields !== 5) throw new Error('wrong timer_set record');
        const call = expectWhole();
        const timerId = expectWhole();
        if (timerId === 0) throw new Error('zero timer id');
        const delaySecs = expectWhole();
        const delayNanos = expectWhole();
        if (delayNanos >= 1_000_000_000) throw new Error('invalid delay nanos');
        out[i] = { kind, call, timerId, delaySecs, delayNanos };
        break;
      }
      case WORK_TIMER_CLEAR:
        if (fields !== 2) throw new Error('wrong timer_clear record');
        out[i] = { kind, timerId: expectWhole() };
        break;
      case WORK_LIFE_BEGIN_TASK:
        if (fields !== 4) throw new Error('wrong life_begin_task record');
        out[i] = { kind, call: expectWhole(), request: expectWhole(), name: expectText() };
        break;
      case WORK_LIFE_END_TASK:
        if (fields !== 2) throw new Error('wrong life_end_task record');
        out[i] = { kind, taskId: expectWhole() };
        break;
      case WORK_SECRET: {
        if (fields !== 7) throw new Error('wrong secret record');
        const call = expectWhole();
        const request = expectWhole();
        const action = expectWhole();
        const key = expectText();
        const data = readOptView('secret data');
        out[i] = { kind, call, request, action, key, data, options: reader.readValue(2) };
        break;
      }
      case WORK_FILE: {
        if (fields !== 7) throw new Error('wrong file record');
        const call = expectWhole();
        const request = expectWhole();
        const action = expectWhole();
        const arg = expectText();
        const data = readOptView('file data');
        out[i] = { kind, call, request, action, arg, data, extra: reader.readValue(2) };
        break;
      }
      case WORK_BG: {
        if (fields !== 6) throw new Error('wrong bg record');
        out[i] = {
          kind,
          call: expectWhole(),
          request: expectWhole(),
          action: expectWhole(),
          taskId: expectText(),
          extra: reader.readValue(2),
        };
        break;
      }
      case WORK_PACKAGE_CALL: {
        if (fields !== 7) throw new Error('wrong package_call record');
        const call = expectWhole();
        const request = expectWhole();
        const pkg = expectText();
        const operation = expectText();
        const argsBytes = reader.sliceValue(2);
        const viewList = expectViewList();
        out[i] = { kind, call, request, pkg, operation, argsBytes, views: viewList };
        break;
      }
      case WORK_PACKAGE_SUBSCRIBE: {
        if (fields !== 7) throw new Error('wrong package_subscribe record');
        const call = expectWhole();
        const subId = expectWhole();
        if (subId === 0) throw new Error('zero package sub id');
        const pkg = expectText();
        const event = expectText();
        const argsBytes = reader.sliceValue(2);
        const viewList = expectViewList();
        out[i] = { kind, call, subId, pkg, event, argsBytes, views: viewList };
        break;
      }
      case WORK_PACKAGE_UNSUBSCRIBE:
        if (fields !== 2) throw new Error('wrong package_unsubscribe record');
        out[i] = { kind, subId: expectWhole() };
        break;
      case WORK_PLATFORM_MAIN: {
        if (fields !== 4) throw new Error('wrong platform_main record');
        const call = expectWhole();
        const request = expectWhole();
        const place = expectWhole();
        if (place >= views.length) throw new Error('view index out of range');
        out[i] = { kind, call, request };
        break;
      }
      case WORK_STREAM_OPEN: {
        if (fields !== 4) throw new Error('wrong stream_open record');
        const call = expectWhole();
        const streamKind = expectWhole();
        const capacity = expectWhole();
        if (streamKind !== STREAM_LATEST && streamKind !== STREAM_EVERY) {
          throw new Error('invalid stream kind');
        }
        if (streamKind === STREAM_EVERY && capacity === 0) {
          throw new Error('zero every-value stream capacity');
        }
        out[i] = { kind, call, streamKind, capacity };
        break;
      }
      case WORK_STREAM_EMIT:
        if (fields !== 3) throw new Error('wrong stream_emit record');
        out[i] = { kind, call: expectWhole(), value: reader.sliceValue(2) };
        break;
      case WORK_STREAM_EMIT_VIEW: {
        if (fields !== 4) throw new Error('wrong stream_emit_view record');
        const call = expectWhole();
        const place = expectWhole();
        if (place >= views.length) throw new Error('view index out of range');
        const isBytes = expectBool();
        out[i] = { kind, call, value: views[place], isBytes };
        break;
      }
      case WORK_STREAM_EMIT_HANDLE:
        if (fields !== 4) throw new Error('wrong stream_emit_handle record');
        out[i] = {
          kind,
          call: expectWhole(),
          handle: BigInt(expectWhole()),
          isBytes: expectBool(),
        };
        break;
      case WORK_STREAM_END:
        if (fields !== 2) throw new Error('wrong stream_end record');
        out[i] = { kind, call: expectWhole() };
        break;
      case WORK_REFRESH: {
        if (fields !== 2) throw new Error('wrong refresh record');
        if (reader.u8() !== TAG_LIST) throw new Error('wrong refresh names');
        const nc = reader.u32();
        if (nc > reader.left()) throw new Error('truncated refresh names');
        const names = new Array(nc);
        for (let j = 0; j < nc; j++) names[j] = expectText();
        out[i] = { kind, names };
        break;
      }
      default: {
        const extra = decodeExtra(kind, fields, reader, views, expectWhole, expectText);
        if (extra === null) throw new Error(`unknown work kind ${kind}`);
        out[i] = extra;
        break;
      }
    }
  }
  if (reader.left() !== 0) throw new Error('trailing bytes in work');
  return out;
}

/**
 * Bridges a compiled stream (`STREAM_LATEST` or `STREAM_EVERY`) into a standard `ReadableStream`
 * consumed by `web/src/source-stream.js`.
 */
export function createWebStream(isLatest, capacity, onDemand, onCancel, recent = false) {
  let controller = null;
  let closed = false;
  let ended = false;
  let latest = null;
  let hasLatest = false;
  let rafId = null;
  let timerId = null;
  let microScheduled = false;
  const queue = [];
  let waiting = false;
  let pendingCredits = 0;
  const demandThreshold = Math.max(1, Math.floor((capacity || 64) / 2));

  const clearScheduled = () => {
    if (rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (timerId !== null) {
      clearTimeout(timerId);
      timerId = null;
    }
  };

  const fireLatest = () => {
    clearScheduled();
    flushLatest();
  };

  const scheduleLatestFlush = () => {
    if (closed || rafId !== null || timerId !== null || microScheduled) return;
    const hidden = typeof document !== 'undefined' && document.visibilityState === 'hidden';
    if (!hidden && typeof requestAnimationFrame === 'function') {
      rafId = requestAnimationFrame(fireLatest);
      // A hidden or occluded tab pauses rAF; coalesce on a fallback timer so it still gets the newest value.
      if (typeof setTimeout === 'function') {
        timerId = setTimeout(fireLatest, 100);
      }
    } else if (typeof setTimeout === 'function') {
      timerId = setTimeout(fireLatest, 50);
    } else {
      microScheduled = true;
      queueMicrotask(() => {
        microScheduled = false;
        flushLatest();
      });
    }
  };

  const flushLatest = () => {
    if (closed || !controller) return;
    if (hasLatest) {
      const sample = latest;
      latest = null;
      hasLatest = false;
      try {
        controller.enqueue(sample);
      } catch {
        closed = true;
        return;
      }
    }
    if (ended && !closed) {
      closed = true;
      try {
        controller.close();
      } catch {}
    }
  };

  const flushDemand = () => {
    if (closed || isLatest || pendingCredits === 0) return;
    const grant = pendingCredits;
    pendingCredits = 0;
    onDemand(grant);
  };

  const readable = new ReadableStream({
    start(c) {
      controller = c;
    },
    pull(c) {
      if (closed || isLatest) return;
      if (recent && queue.length === 0 && !ended) {
        waiting = true;
        return;
      }
      if (queue.length > 0) {
        const sample = queue.shift();
        if (!recent) pendingCredits += 1;
        c.enqueue(sample);
        if (pendingCredits >= demandThreshold || queue.length === 0) flushDemand();
      } else if (ended) {
        closed = true;
        c.close();
      } else {
        flushDemand();
      }
    },
    cancel() {
      if (closed) return;
      closed = true;
      clearScheduled();
      queue.length = 0;
      latest = null;
      hasLatest = false;
      onCancel();
    },
  }, {highWaterMark: recent ? 0 : 1});

  return {
    handle: { __exactStream: true, isLatest, readable },
    push(sample) {
      if (closed || ended) return;
      if (isLatest) {
        latest = sample;
        hasLatest = true;
        scheduleLatestFlush();
        return;
      }
      if (recent) {
        if (waiting) {
          waiting = false;
          controller.enqueue(sample);
        } else {
          if (queue.length === capacity) queue.shift();
          queue.push(sample);
        }
        onDemand(1);
        return;
      }
      if (controller && controller.desiredSize > 0 && queue.length === 0) {
        pendingCredits += 1;
        try {
          controller.enqueue(sample);
        } catch {
          closed = true;
          return;
        }
        if (pendingCredits >= demandThreshold) flushDemand();
      } else {
        queue.push(sample);
      }
    },
    end() {
      if (closed || ended) return;
      ended = true;
      if (isLatest) {
        if (!hasLatest) {
          closed = true;
          try {
            controller?.close();
          } catch {}
        } else {
          scheduleLatestFlush();
        }
      } else if (queue.length === 0) {
        closed = true;
        try {
          controller?.close();
        } catch {}
      }
    },
    fail(err) {
      if (closed) return;
      closed = true;
      if (rafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      queue.length = 0;
      latest = null;
      hasLatest = false;
      try {
        controller?.error(err);
      } catch {}
    },
  };
}
