// Thin browser WASI reactor adapter for Swift 6.4.4 WebAssembly (`wasm32-unknown-wasip1`)
// app libraries (LLP 1279 D6).
//
// Bridges `wasi_snapshot_preview1` reactor imports and calls `_initialize()` once per
// `WebAssembly.Instance`, returning the exact `{ exports }` shape `carrier.mjs` and `direct.mjs`
// consume. Each instantiation owns its own linear memory so sessions share no state (P12).

const ESUCCESS = 0;
const EBADF = 8;
const ENOSYS = 52;

const WASI_STUB_NAMES = [
  'fd_advise',
  'fd_allocate',
  'fd_datasync',
  'fd_fdstat_set_flags',
  'fd_fdstat_set_rights',
  'fd_filestat_get',
  'fd_filestat_set_size',
  'fd_filestat_set_times',
  'fd_pread',
  'fd_prestat_dir_name',
  'fd_pwrite',
  'fd_read',
  'fd_readdir',
  'fd_renumber',
  'fd_seek',
  'fd_sync',
  'fd_tell',
  'path_create_directory',
  'path_filestat_get',
  'path_filestat_set_times',
  'path_link',
  'path_open',
  'path_readlink',
  'path_remove_directory',
  'path_rename',
  'path_symlink',
  'path_unlink_file',
  'poll_oneoff',
  'proc_raise',
  'sock_accept',
  'sock_recv',
  'sock_send',
  'sock_shutdown',
];

function createWasiPreview1(getMemory) {
  const view = () => new DataView(getMemory().buffer);
  const bytes = () => new Uint8Array(getMemory().buffer);
  const printer = (show) => {
    const decoder = new TextDecoder();
    let line = '';
    return (part) => {
      const lines = (line + decoder.decode(part, { stream: true })).split('\n');
      line = lines.pop();
      for (const whole of lines) show(whole);
    };
  };
  const print = {
    1: printer((line) => console.log(line)),
    2: printer((line) => console.error(line)),
  };
  const wasi = {
    args_sizes_get(argcPtr, argvBufSizePtr) {
      const dv = view();
      dv.setUint32(argcPtr >>> 0, 0, true);
      dv.setUint32(argvBufSizePtr >>> 0, 0, true);
      return ESUCCESS;
    },
    args_get() {
      return ESUCCESS;
    },
    environ_sizes_get(countPtr, bufSizePtr) {
      const dv = view();
      dv.setUint32(countPtr >>> 0, 0, true);
      dv.setUint32(bufSizePtr >>> 0, 0, true);
      return ESUCCESS;
    },
    environ_get() {
      return ESUCCESS;
    },
    clock_res_get(_id, outPtr) {
      view().setBigUint64(outPtr >>> 0, 1_000_000n, true);
      return ESUCCESS;
    },
    clock_time_get(id, _precision, outPtr) {
      const ns = id === 0
        ? BigInt(Date.now()) * 1_000_000n
        : BigInt(Math.round((globalThis.performance?.now?.() ?? Date.now()) * 1_000_000));
      view().setBigUint64(outPtr >>> 0, ns, true);
      return ESUCCESS;
    },
    fd_prestat_get() {
      return EBADF;
    },
    fd_close(fd) {
      return fd <= 2 ? ESUCCESS : EBADF;
    },
    fd_fdstat_get(fd, outPtr) {
      if (fd > 2) return EBADF;
      const dv = view();
      const base = outPtr >>> 0;
      dv.setUint8(base, 2); // FILETYPE_CHARACTER_DEVICE
      dv.setUint16(base + 2, 0, true);
      dv.setBigUint64(base + 8, 0n, true);
      dv.setBigUint64(base + 16, 0n, true);
      return ESUCCESS;
    },
    fd_write(fd, iovsPtr, iovsLen, nwrittenPtr) {
      if (fd !== 1 && fd !== 2) return EBADF;
      const dv = view();
      let written = 0;
      let off = iovsPtr >>> 0;
      for (let i = 0; i < (iovsLen >>> 0); i++) {
        const at = dv.getUint32(off, true);
        const length = dv.getUint32(off + 4, true);
        print[fd](bytes().subarray(at, at + length));
        written += length;
        off += 8;
      }
      dv.setUint32(nwrittenPtr >>> 0, written, true);
      return ESUCCESS;
    },
    random_get(bufPtr, bufLen) {
      const len = bufLen >>> 0;
      const slice = bytes().subarray(bufPtr >>> 0, (bufPtr >>> 0) + len);
      if (globalThis.crypto?.getRandomValues) {
        for (let off = 0; off < len; off += 65536) {
          globalThis.crypto.getRandomValues(slice.subarray(off, Math.min(len, off + 65536)));
        }
      } else {
        for (let i = 0; i < len; i++) slice[i] = (Math.random() * 256) | 0;
      }
      return ESUCCESS;
    },
    sched_yield() {
      return ESUCCESS;
    },
    proc_exit(code) {
      throw new Error(`app.swift exited with WASI code ${code}`);
    },
  };
  for (const name of WASI_STUB_NAMES) {
    wasi[name] = () => ENOSYS;
  }
  return wasi;
}

/**
 * Wraps a compiled Swift `wasm32-unknown-wasip1` `WebAssembly.Module` into a browser-kind
 * library descriptor accepted by `app-library/web/carrier.mjs` and `app-library/web/direct.mjs`.
 *
 * Pre-instantiates via async `WebAssembly.instantiate` because Chrome forbids synchronous
 * `new WebAssembly.Instance(...)` on the main thread for modules larger than 8 MB (such as
 * Swift modules that import Foundation or debug builds). Each instantiation owns its own
 * `WebAssembly.Instance` and linear memory (P12).
 */
export async function adaptSwiftWasm(wasmModule) {
  async function makeAsync() {
    let memory = null;
    let currentExact = { wake() {}, read() { return 1; } };
    const exactProxy = {
      wake(opening) {
        return currentExact.wake(opening);
      },
      read(handle, from, len, dst) {
        return currentExact.read(handle, from, len, dst);
      },
    };
    const imports = {
      exact: exactProxy,
      wasi_snapshot_preview1: createWasiPreview1(() => memory),
    };
    const raw = await WebAssembly.instantiate(wasmModule, imports);
    memory = raw.exports.memory;
    return {
      raw,
      bind(exact) {
        currentExact = exact;
      },
    };
  }

  // Two pre-instantiated reactors cover `inspectModule` plus the first `open()` (or direct
  // open plus one post-trap restart) without blocking the browser main thread.
  const pool = await Promise.all([makeAsync(), makeAsync()]);

  return {
    instantiate(exactImports) {
      let entry = pool.shift();
      if (entry) {
        makeAsync().then(
          (next) => pool.push(next),
          () => {},
        );
      } else {
        let memory = null;
        const imports = {
          exact: exactImports.exact,
          wasi_snapshot_preview1: createWasiPreview1(() => memory),
        };
        const raw = new WebAssembly.Instance(wasmModule, imports);
        memory = raw.exports.memory;
        entry = { raw, bind() {} };
      }
      entry.bind(exactImports.exact);
      if (typeof entry.raw.exports._initialize === 'function') {
        entry.raw.exports._initialize();
      }
      return entry.raw;
    },
  };
}
