// Direct-function and IBSL v1 table runtime for plain WebAssembly app libraries on the web
// (LLP 1279 D1, D4). Tables are written once into Wasm linear memory via `exact_alloc` (or
// returned from Rust direct functions and reclaimed via `exact_drop_view`), passed by address
// on synchronous main-thread calls, and reclaimed via `FinalizationRegistry`.
// All JS reads and UTF-8 encoding complete before any view over `memory.buffer` is taken.

import { align8, directSymbol, inspectModule, LIMIT_BYTES, reserve } from './carrier.mjs';

const UTF8_ENCODE = new TextEncoder();
const UTF8_DECODE = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const DIRECT_ARG_SIZE = 16;
const DIRECT_SCRATCH_CAP = 256;
const WASM_VIEW_SIZE = 16;

function writeIbsl(rows, sLo, sHi, stride, hasNull, cols, alloc) {
  if (!Array.isArray(rows)) throw new TypeError('expected an array of rows');
  const n = rows.length;
  if (!Number.isInteger(n) || n < 0) {
    throw new RangeError('table length must be a non-negative integer');
  }
  const cLen = cols.length;
  const rowsOff = 64 + n * 24;
  const poolOff = rowsOff + n * stride;
  if (!Number.isFinite(poolOff) || align8(poolOff) > LIMIT_BYTES) {
    throw new RangeError('WebAssembly memory limit: table exceeds 16 MiB');
  }

  // Pass 1: read, validate, and UTF-8-encode every row/field from JS before allocating or taking
  // any view over `memory.buffer` (getters cannot observe or detach linear-memory views).
  const vals = new Array(n * cLen);
  const nLoArr = hasNull ? new Uint32Array(n) : null;
  const nHiArr = hasNull ? new Uint32Array(n) : null;
  let poolLen = 0;
  let ascii = 1;

  for (let r = 0; r < n; r++) {
    const row = rows[r];
    if (row == null || typeof row !== 'object') throw new TypeError('expected record row');
    let nLo = 0;
    let nHi = 0;
    const rowBase = r * cLen;
    for (let c = 0; c < cLen; c++) {
      const [name, kind, nullable] = cols[c];
      const v = row[name];
      if (v == null) {
        if (!nullable) throw new TypeError(`missing required field ${name}`);
        if (c < 32) nLo |= 1 << c;
        else nHi |= 1 << (c - 32);
        vals[rowBase + c] = null;
        continue;
      }
      if (kind === 1) {
        if (typeof v !== 'number' || !Number.isFinite(v)) {
          throw new TypeError(`expected finite number for ${name}`);
        }
        vals[rowBase + c] = v;
      } else if (kind === 4) {
        if (typeof v !== 'boolean') throw new TypeError(`expected bool for ${name}`);
        vals[rowBase + c] = v;
      } else if (kind === 5) {
        if (typeof v !== 'string') throw new TypeError(`expected string for ${name}`);
        let isAscii = true;
        for (let k = 0; k < v.length; k++) {
          if (v.charCodeAt(k) >= 128) {
            isAscii = false;
            break;
          }
        }
        if (isAscii) {
          if (align8(poolOff + poolLen + v.length) > LIMIT_BYTES) {
            throw new RangeError('WebAssembly memory limit: table exceeds 16 MiB');
          }
          vals[rowBase + c] = v;
          poolLen += v.length;
        } else {
          ascii = 0;
          if (align8(poolOff + poolLen + v.length) > LIMIT_BYTES) {
            throw new RangeError('WebAssembly memory limit: table exceeds 16 MiB');
          }
          const u = UTF8_ENCODE.encode(v);
          if (align8(poolOff + poolLen + u.byteLength) > LIMIT_BYTES) {
            throw new RangeError('WebAssembly memory limit: table exceeds 16 MiB');
          }
          vals[rowBase + c] = u;
          poolLen += u.byteLength;
        }
      } else {
        throw new TypeError(`unsupported table column kind ${kind} for ${name}`);
      }
    }
    if (hasNull) {
      nLoArr[r] = nLo >>> 0;
      nHiArr[r] = nHi >>> 0;
    }
  }

  const total = align8(poolOff + poolLen);
  if (!Number.isFinite(total) || total > LIMIT_BYTES) {
    throw new RangeError('WebAssembly memory limit: table exceeds 16 MiB');
  }

  // Pass 2: allocate and copy purely from the snapshotted JS primitives / Uint8Arrays.
  const { buf, ptr, finish } = alloc(total, n);
  const out = new Uint8Array(buf, ptr, total);
  out.fill(0);
  const dv = new DataView(buf, ptr, total);
  dv.setUint32(0, 0x4c534249, true);
  dv.setUint32(4, 1, true);
  dv.setUint32(8, sLo, true);
  dv.setUint32(12, sHi, true);
  dv.setUint32(16, 1, true);
  dv.setUint32(24, n, true);
  dv.setUint32(28, stride, true);
  dv.setUint32(32, ascii | (hasNull ? 4 : 0), true);
  dv.setUint32(36, 64, true);
  dv.setUint32(40, rowsOff, true);
  dv.setUint32(44, poolOff, true);
  dv.setUint32(48, poolLen, true);
  dv.setUint32(56, total, true);
  let pAt = 0;
  for (let r = 0; r < n; r++) {
    dv.setUint32(64 + r * 24 + 8, 1, true);
    const base = rowsOff + r * stride;
    const rowBase = r * cLen;
    if (hasNull) {
      dv.setUint32(base, nLoArr[r], true);
      dv.setUint32(base + 4, nHiArr[r], true);
    }
    for (let c = 0; c < cLen; c++) {
      const v = vals[rowBase + c];
      if (v === null) continue;
      const [, kind, , off] = cols[c];
      if (kind === 1) {
        dv.setFloat64(base + off, v, true);
      } else if (kind === 4) {
        dv.setUint32(base + off, v ? 1 : 0, true);
      } else if (kind === 5) {
        if (typeof v === 'string') {
          const len = v.length;
          dv.setUint32(base + off, pAt, true);
          dv.setUint32(base + off + 4, len, true);
          const dst = poolOff + pAt;
          for (let k = 0; k < len; k++) out[dst + k] = v.charCodeAt(k);
          pAt += len;
        } else {
          const len = v.byteLength;
          dv.setUint32(base + off, pAt, true);
          dv.setUint32(base + off + 4, len, true);
          out.set(v, poolOff + pAt);
          pAt += len;
        }
      }
    }
  }
  return finish();
}

function validateIbslHeader(buf, ptr, len, sLo, sHi, stride, hasNull) {
  if (len < 64 || ptr + len > buf.byteLength) {
    return { error: 'truncated table header' };
  }
  const dv = new DataView(buf, ptr, len);
  if (dv.getUint32(0, true) !== 0x4c534249 || dv.getUint32(4, true) !== 1) {
    return { error: 'invalid table magic or version' };
  }
  if (dv.getUint32(8, true) !== (sLo >>> 0) || dv.getUint32(12, true) !== (sHi >>> 0)) {
    return { error: 'table schema does not match expected row type' };
  }
  const rowCount = dv.getUint32(24, true);
  const rowStride = dv.getUint32(28, true);
  const flags = dv.getUint32(32, true);
  if (rowStride !== stride) {
    return { error: 'table row stride does not match expected row type' };
  }
  if ((flags & ~7) !== 0 || (flags & 2) !== 0 || ((flags & 4) !== 0) !== Boolean(hasNull)) {
    return { error: 'table flags do not match schema' };
  }
  const dirOff = dv.getUint32(36, true);
  const rowsOff = dv.getUint32(40, true);
  const poolOff = dv.getUint32(44, true);
  const poolLen = dv.getUint32(48, true);
  const totalLo = dv.getUint32(56, true);
  const totalHi = dv.getUint32(60, true);
  const expRows = 64 + rowCount * 24;
  const expPool = rowsOff + rowCount * rowStride;
  const poolEnd = poolOff + poolLen;
  if (
    dirOff !== 64
    || rowsOff !== expRows
    || poolOff !== expPool
    || totalHi !== 0
    || totalLo !== len
    || poolEnd > len
  ) {
    return { error: 'table section offsets or total length are invalid' };
  }
  return { rowCount, rowsOff, poolOff, poolEnd };
}

function readIbslRow(buf, ptr, len, stride, hasNull, cols, index) {
  const bytes = new Uint8Array(buf, ptr, len);
  const dv = new DataView(buf, ptr, len);
  const rowsOff = dv.getUint32(40, true);
  const poolOff = dv.getUint32(44, true);
  const poolLen = dv.getUint32(48, true);
  const base = rowsOff + index * stride;
  const nLo = hasNull ? dv.getUint32(base, true) : 0;
  const nHi = hasNull ? dv.getUint32(base + 4, true) : 0;
  const row = {};
  for (let c = 0; c < cols.length; c++) {
    const [name, kind, nullable, off] = cols[c];
    if (nullable) {
      const bit = c < 32 ? (nLo & (1 << c)) : (nHi & (1 << (c - 32)));
      if (bit !== 0) {
        row[name] = null;
        continue;
      }
    }
    if (kind === 1) {
      const num = dv.getFloat64(base + off, true);
      if (!Number.isFinite(num)) {
        throw Object.assign(Error(`the answer does not fit its type: non-finite number for ${name}`), { code: 'shape' });
      }
      row[name] = num;
    } else if (kind === 4) {
      row[name] = dv.getUint32(base + off, true) !== 0;
    } else if (kind === 5) {
      const sOff = dv.getUint32(base + off, true);
      const sLen = dv.getUint32(base + off + 4, true);
      if (sOff + sLen > poolLen) {
        throw Object.assign(Error(`the answer does not fit its type: string range out of bounds for ${name}`), { code: 'shape' });
      }
      row[name] = UTF8_DECODE.decode(bytes.subarray(poolOff + sOff, poolOff + sOff + sLen));
    }
  }
  return row;
}

/** Encodes a flat record list into a standalone IBSL v1 byte buffer for `ask(..., tables)`. */
export function encodeIbsl(rows, sLo, sHi, stride, hasNull, cols) {
  return writeIbsl(rows, sLo, sHi, stride, hasNull, cols, (total) => {
    const out = new Uint8Array(total);
    return { buf: out.buffer, ptr: 0, finish: () => out };
  });
}

/** Decodes an IBSL v1 byte buffer answered by a compiled source into an array of JS records. */
export function decodeIbsl(bytes, sLo, sHi, stride, hasNull, cols) {
  const hdr = validateIbslHeader(
    bytes.buffer,
    bytes.byteOffset,
    bytes.byteLength,
    sLo,
    sHi,
    stride,
    hasNull,
  );
  if (hdr.error) {
    throw Object.assign(Error(`the answer does not fit its type: ${hdr.error}`), { code: 'shape' });
  }
  const out = new Array(hdr.rowCount);
  for (let i = 0; i < hdr.rowCount; i++) {
    out[i] = readIbslRow(
      bytes.buffer,
      bytes.byteOffset,
      bytes.byteLength,
      stride,
      hasNull,
      cols,
      i,
    );
  }
  return out;
}

function readDirectReturn(memory, outPtr, ret, wrapReturnedTable, decodeReturnedString) {
  if (ret === 'U') return undefined;
  const dv = new DataView(memory.buffer);
  if (ret === 'N') return dv.getFloat64(outPtr, true);
  if (ret === 'B') return dv.getUint8(outPtr) !== 0;
  if (ret === 'S') {
    const handle = dv.getBigUint64(outPtr, true);
    const ptr = dv.getUint32(outPtr + 8, true);
    const len = dv.getUint32(outPtr + 12, true);
    return decodeReturnedString(handle, ptr, len);
  }
  if (ret.kind === 'T') {
    const handle = dv.getBigUint64(outPtr, true);
    const ptr = dv.getUint32(outPtr + 8, true);
    const len = dv.getUint32(outPtr + 12, true);
    return wrapReturnedTable(handle, ptr, len, ret);
  }
  const obj = {};
  for (let i = 0; i < ret.fields.length; i++) {
    const [fieldName, kind, offset] = ret.fields[i];
    obj[fieldName] = kind === 'N'
      ? dv.getFloat64(outPtr + offset, true)
      : dv.getUint8(outPtr + offset) !== 0;
  }
  return obj;
}

/**
 * Opens one synchronous direct-function instance on the JS main thread (LLP 1279 D1, D4).
 * Tables are written once into linear memory via `exact_alloc` (or returned from Rust direct
 * functions and reclaimed via `exact_drop_view`) and reclaimed via `FinalizationRegistry`.
 * After a Wasm trap, the next call or table construction opens a fresh instance; handles from
 * before the trap fail with an error asking to make the table again.
 */
export function openDirect(module, imports = []) {
  // Per-instance handle table: cannot cross instances, leak a Symbol, or trigger Proxy traps.
  const handles = new WeakMap();
  let closed = false;
  let instance = null;
  let memory = null;
  let exactAlloc = null;
  let exactFree = null;
  let exactDropView = null;
  let scratchPtr = 0;
  let libraryExports = null;
  let gen = 1;

  function openInstance() {
    const inspected = inspectModule(module);
    const inst = inspected.instance;
    const ex = inspected.exports;
    const byName = new Map();
    for (const entry of ex) {
      if (entry.function) byName.set(entry.name, entry.digest);
    }
    for (const [name, digest] of imports) {
      const offered = byName.get(name);
      if (offered === undefined || typeof inst.exports[directSymbol(name)] !== 'function') {
        throw new Error(`app.ts imports direct function \`${name}\`, which app.rs does not offer.`);
      }
      if (offered !== digest) {
        throw new Error(`app.ts imports direct function \`${name}\` with other types than app.rs offers.`);
      }
    }
    if (
      typeof inst.exports.exact_alloc !== 'function'
      || typeof inst.exports.exact_free !== 'function'
    ) {
      throw new Error('the library does not export exact_alloc and exact_free');
    }
    const mem = inst.exports.memory;
    const allocFn = inst.exports.exact_alloc;
    const freeFn = inst.exports.exact_free;
    const dropViewFn = typeof inst.exports.exact_drop_view === 'function'
      ? inst.exports.exact_drop_view
      : null;
    const scratch = allocFn(DIRECT_SCRATCH_CAP) >>> 0;
    if (
      scratch === 0
      || (scratch & 7) !== 0
      || scratch + DIRECT_SCRATCH_CAP > mem.buffer.byteLength
    ) {
      throw new RangeError('the library reserved no scratch memory');
    }
    libraryExports = ex;
    instance = inst;
    memory = mem;
    exactAlloc = allocFn;
    exactFree = freeFn;
    exactDropView = dropViewFn;
    scratchPtr = scratch;
  }

  function resetAfterTrap() {
    instance = null;
    memory = null;
    exactAlloc = null;
    exactFree = null;
    exactDropView = null;
    scratchPtr = 0;
    gen++;
  }

  function ensureInstance() {
    if (closed) throw new Error('the library closed');
    if (instance === null) openInstance();
    return instance;
  }

  openInstance();

  const registry = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry((token) => {
      if (!closed && instance !== null && token.g === gen) {
        try {
          if (token.kind === 'view') {
            exactDropView?.(token.handle);
          } else {
            exactFree(token.ptr, token.len);
          }
        } catch {
          resetAfterTrap();
        }
      }
    })
    : null;

  function makeFrozenHandle(n, ptr, total, g, sLo, sHi, stride, hasNull, colsCopy, arcHandle, regToken) {
    const handle = Object.freeze({
      length: n,
      get(index) {
        if (closed) throw new Error('the library closed');
        if (g !== gen || instance === null) {
          throw new Error(
            'table handle is from before a library restart; make the table again',
          );
        }
        if (
          typeof index !== 'number'
          || !Number.isInteger(index)
          || index < 0
          || index >= n
        ) {
          throw new RangeError(`table index ${index} out of bounds (length ${n})`);
        }
        return readIbslRow(memory.buffer, ptr, total, stride, hasNull, colsCopy, index);
      },
    });
    handles.set(handle, { ptr, len: total, g, sLo, sHi, arcHandle });
    registry?.register(handle, regToken);
    return handle;
  }

  function wrapReturnedTable(arcHandle, ptr, len, retSpec) {
    const g = gen;
    const dropNow = () => {
      if (arcHandle !== 0n && exactDropView !== null) {
        try {
          exactDropView(arcHandle);
        } catch {
          resetAfterTrap();
        }
      }
    };
    if (arcHandle !== 0n && exactDropView === null) {
      throw new Error('the library does not export exact_drop_view for returned tables');
    }
    const hdr = validateIbslHeader(
      memory.buffer,
      ptr,
      len,
      retSpec.sLo,
      retSpec.sHi,
      retSpec.stride,
      retSpec.hasNull,
    );
    if (hdr.error) {
      dropNow();
      throw new TypeError(`direct function returned an invalid table: ${hdr.error}`);
    }
    const colsCopy = retSpec.cols.map((c) => c.slice());
    const regToken = arcHandle !== 0n
      ? { kind: 'view', handle: arcHandle, g }
      : { kind: 'alloc', ptr, len, g };
    return makeFrozenHandle(
      hdr.rowCount,
      ptr,
      len,
      g,
      retSpec.sLo,
      retSpec.sHi,
      retSpec.stride,
      retSpec.hasNull,
      colsCopy,
      arcHandle,
      regToken,
    );
  }

  function decodeReturnedString(arcHandle, ptr, len) {
    const dropNow = () => {
      if (arcHandle !== 0n && exactDropView !== null) {
        try {
          exactDropView(arcHandle);
        } catch {
          resetAfterTrap();
        }
      }
    };
    if (arcHandle !== 0n && exactDropView === null) {
      throw new Error('the library does not export exact_drop_view for returned strings');
    }
    try {
      if (len === 0) return '';
      const buf = memory.buffer;
      if (ptr === 0 || ptr + len > buf.byteLength) {
        throw new TypeError('direct function returned an invalid string view');
      }
      return UTF8_DECODE.decode(new Uint8Array(buf, ptr, len));
    } finally {
      dropNow();
    }
  }

  return {
    exports: libraryExports,
    get memory() {
      return memory;
    },

    makeTable(sLo, sHi, stride, hasNull, cols, rows) {
      if (closed) throw new Error('the library closed');
      const colsCopy = cols.map((c) => c.slice());
      return writeIbsl(rows, sLo, sHi, stride, hasNull, colsCopy, (total, n) => {
        ensureInstance();
        let ptr;
        try {
          ptr = exactAlloc(total) >>> 0;
        } catch (err) {
          resetAfterTrap();
          throw new Error(`table allocation trapped: ${err.message}`);
        }
        const buf = memory.buffer;
        if (ptr === 0 || (ptr & 7) !== 0 || ptr + total > buf.byteLength) {
          throw new RangeError('the library reserved no memory for table');
        }
        const g = gen;
        return {
          buf,
          ptr,
          finish: () => makeFrozenHandle(
            n,
            ptr,
            total,
            g,
            sLo,
            sHi,
            stride,
            hasNull,
            colsCopy,
            0n,
            { kind: 'alloc', ptr, len: total, g },
          ),
        };
      });
    },

    bind(name, params, ret) {
      const fnSym = directSymbol(name);
      if (typeof ensureInstance().exports[fnSym] !== 'function') {
        throw new Error(`app.ts imports direct function \`${name}\`, which app.rs does not offer.`);
      }
      const pLen = params.length;
      const argBytes = pLen * DIRECT_ARG_SIZE;
      const outSize = ret === 'U'
        ? 0
        : ret === 'N'
          ? 8
          : ret === 'B'
            ? 1
            : (ret === 'S' || ret.kind === 'T')
              ? WASM_VIEW_SIZE
              : ret.size;
      const outBytes = align8(outSize);
      const hasStrings = params.some((p) => p[0] === 'S');
      const useScratch = !hasStrings && argBytes + outBytes <= DIRECT_SCRATCH_CAP;

      return (...jsArgs) => {
        if (closed) throw new Error('the library closed');
        if (jsArgs.length !== pLen) {
          throw new TypeError(
            `direct function ${name} expects ${pLen} arguments, got ${jsArgs.length}`,
          );
        }

        // Validate and snapshot every JS argument before calling reserve() or taking buffer views.
        const snap = new Array(pLen);
        let extraBytes = 0;
        for (let i = 0; i < pLen; i++) {
          const p = params[i];
          const v = jsArgs[i];
          switch (p[0]) {
            case 'T': {
              const meta = v && typeof v === 'object' ? handles.get(v) : null;
              if (!meta) {
                throw new TypeError(`direct function ${name} expects a live table handle`);
              }
              if (meta.g !== gen) {
                throw new TypeError(
                  `direct function ${name}: table handle is from before a library restart; make the table again`,
                );
              }
              if (meta.sLo !== p[1] || meta.sHi !== p[2]) {
                throw new TypeError(`direct function ${name} table schema mismatch`);
              }
              snap[i] = meta;
              break;
            }
            case 'N':
              if (typeof v !== 'number' || !Number.isFinite(v)) {
                throw new TypeError(`direct function ${name} expects a finite number argument`);
              }
              snap[i] = v;
              break;
            case 'B':
              if (typeof v !== 'boolean') {
                throw new TypeError(`direct function ${name} expects a boolean argument`);
              }
              snap[i] = v ? 1 : 0;
              break;
            case 'S': {
              if (typeof v !== 'string') {
                throw new TypeError(`direct function ${name} expects a string argument`);
              }
              const enc = UTF8_ENCODE.encode(v);
              snap[i] = enc;
              extraBytes += align8(enc.byteLength);
              break;
            }
          }
        }

        const inst = ensureInstance();
        const fn = inst.exports[fnSym];
        let base;
        let outPtr;
        if (useScratch) {
          base = scratchPtr;
          outPtr = base + argBytes;
        } else {
          const total = argBytes + outBytes + extraBytes;
          try {
            base = reserve(inst, total);
          } catch (err) {
            resetAfterTrap();
            throw new Error(`direct function ${name} trapped: ${err.message}`);
          }
          if (base === 0) throw new Error(`direct function ${name}: the library reserved no memory`);
          outPtr = base + argBytes;
        }

        // Take fresh views over `memory.buffer` only after all JS argument checks & reserve().
        const buf = memory.buffer;
        const dv = new DataView(buf);
        const mem = hasStrings ? new Uint8Array(buf) : null;
        let strCursor = outPtr + outBytes;

        for (let i = 0; i < pLen; i++) {
          const slot = base + i * DIRECT_ARG_SIZE;
          const v = snap[i];
          switch (params[i][0]) {
            case 'T':
              dv.setBigUint64(slot, v.arcHandle ?? 0n, true);
              dv.setUint32(slot + 8, v.ptr, true);
              dv.setUint32(slot + 12, v.len, true);
              break;
            case 'N':
              dv.setFloat64(slot, v, true);
              break;
            case 'B':
              dv.setUint8(slot, v);
              break;
            case 'S':
              if (v.byteLength > 0) mem.set(v, strCursor);
              dv.setUint32(slot, strCursor, true);
              dv.setUint32(slot + 4, v.byteLength, true);
              strCursor += align8(v.byteLength);
              break;
          }
        }

        let code;
        try {
          code = fn(base, outPtr);
        } catch (err) {
          resetAfterTrap();
          throw new Error(`direct function ${name} trapped: ${err.message}`);
        }
        if (code !== 0) {
          throw new Error(`direct function ${name} failed with code ${code}`);
        }
        // Re-take a fresh view of `memory.buffer` after the call in case memory grew.
        return readDirectReturn(memory, outPtr, ret, wrapReturnedTable, decodeReturnedString);
      };
    },

    close() {
      if (closed) return;
      closed = true;
      gen++;
      if (instance !== null) {
        try {
          exactFree(scratchPtr, DIRECT_SCRATCH_CAP);
        } catch {
          // Ignore teardown failures on a trapped instance.
        }
      }
      instance = null;
      memory = null;
      exactAlloc = null;
      exactFree = null;
      exactDropView = null;
      scratchPtr = 0;
    },
  };
}
