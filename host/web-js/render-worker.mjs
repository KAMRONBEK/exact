// Worker thread for JS rendering:
// - serve mode (`workerData` is a `dist` path string): `sitePages` for `serve` (render.mjs `workerPages`, LLP 1153.001 D9).
// - build mode (`workerData` is `{ mode: 'build', dist, buildOrigin }`): renders one `render=build` page at a
//   time in its own thread, routing outbound fetches through the coordinator's shared HTTP cache (`http-cache.mjs`)
//   and streaming raw console diagnostic chunks immediately to the coordinator.
import { workerData } from 'node:worker_threads';
import {
  BODY_KIND, captureInitBody, chunkToBytes, MAX_IPC_CHUNK_BYTES,
  MAX_PENDING_DIAGNOSTIC_BYTES, restoreError, serializeError, takeIpcChunk,
} from './render-build.mjs';
import { renderer, sitePages } from './render.mjs';
import { FRESH } from './http-cache.mjs';

const NULL_BODY_STATUS = new Set([101, 204, 205, 304]);
const isStandardResponseStatus = status => Number.isInteger(status) && (status === 101 || (status >= 200 && status <= 599));
// What a render threw may be a page's own value: one that cannot be read as text is still an error to tell.
const told = error => { try { return String(error?.message ?? error); } catch { return 'the render threw a value that has no text'; } };

if (typeof workerData === 'string') {
  const pages = sitePages(workerData);
  self.onmessage = async ({ data: { type, id, generation, location, headers, path } }) => {
    const send = (type, value) => postMessage({ type, id, value });
    // Before any work, so the server hears from a thread that goes from one computing render to the next.
    send('begun');
    try {
      if (type === 'answers') return send('result', pages.answers(path));
      const page = await pages(generation, location, name => headers[name]);
      if (!page?.stream) return send('result', page);
      const { stream, ...fields } = page, parts = stream.getReader();
      send('head', { fields, head: (await parts.read()).value });
      for (let part; !(part = await parts.read()).done;) send('rest', part.value);
      send('end');
    } catch (error) { send('error', told(error)); }
  };
  postMessage({ type: 'ready' });
} else if (workerData?.mode === 'build') {
  const pendingFetches = new Map();
  let nextFetchId = 1, busy = false, activeRenderId = null;
  const diagFlow = workerData.diagFlow instanceof SharedArrayBuffer ? new Int32Array(workerData.diagFlow) : null;
  const reserveDiagBytes = n => {
    if (!diagFlow) return true;
    if (n <= 0 || n > MAX_IPC_CHUNK_BYTES) throw new RangeError(`invalid diagnostic chunk size: ${n}`);
    for (;;) {
      const cur = Atomics.load(diagFlow, 0);
      if (cur < 0) return false;
      if (cur + n <= MAX_PENDING_DIAGNOSTIC_BYTES) {
        if (Atomics.compareExchange(diagFlow, 0, cur, cur + n) === cur) return true;
        continue;
      }
      Atomics.wait(diagFlow, 0, cur);
    }
  };
  const releaseDiagBytes = n => {
    if (!diagFlow || n <= 0) return;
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
  const emitDiagnostic = (stream, bytes) => {
    if (activeRenderId === null) return;
    let view = bytes;
    while (view && view.byteLength > 0) {
      const { chunk, remainder } = takeIpcChunk(view);
      if (!reserveDiagBytes(chunk.byteLength)) return;
      try {
        postMessage({ type: 'diag', id: activeRenderId, stream, chunk }, [chunk.buffer]);
      } catch (error) {
        releaseDiagBytes(chunk.byteLength);
        throw error;
      }
      view = remainder;
    }
  };
  // Wrap each unread response branch so aborting `signal` rejects body reads even after
  // `admission.js` (`within`) has drained a clone and the IPC transport has cleaned up.
  const makeAbortableStream = (state, signal) => {
    let reader = null, done = false, controller = null;
    const finish = () => {
      if (done) return;
      done = true;
      signal?.removeEventListener('abort', onAbort);
    };
    const cancelSource = reason => {
      const r = reader;
      reader = null;
      if (r) {
        r.cancel(reason).catch(() => {});
        try { r.releaseLock(); } catch {}
      } else if (state.source && !state.source.locked) {
        state.source.cancel(reason).catch(() => {});
      }
      state.source = null;
    };
    const onAbort = () => {
      if (done) return;
      const reason = signal.reason;
      finish();
      const ctl = controller;
      controller = null;
      cancelSource(reason);
      if (ctl) { try { ctl.error(reason); } catch {} }
    };
    return new ReadableStream({
      start(ctl) {
        controller = ctl;
        if (signal?.aborted) { onAbort(); return; }
        signal?.addEventListener('abort', onAbort, { once: true });
      },
      async pull(ctl) {
        if (done) return;
        if (signal?.aborted) { onAbort(); return; }
        if (!reader) {
          if (!state.source) { finish(); controller = null; ctl.close(); return; }
          reader = state.source.getReader();
        }
        try {
          const { done: eof, value } = await reader.read();
          if (done) return;
          if (signal?.aborted) { onAbort(); return; }
          if (eof) {
            finish();
            const r = reader;
            reader = null;
            state.source = null;
            try { r?.releaseLock(); } catch {}
            controller = null;
            ctl.close();
            return;
          }
          ctl.enqueue(value);
        } catch (error) {
          if (done) return;
          finish();
          const r = reader;
          reader = null;
          state.source = null;
          try { r?.releaseLock(); } catch {}
          controller = null;
          ctl.error(error);
        }
      },
      cancel(reason) {
        finish();
        controller = null;
        cancelSource(reason);
      },
    }, { highWaterMark: 0 });
  };
  const markResponse = (res, msg, standardStatus, state, signal) => Object.defineProperties(res, {
    ...(standardStatus ? {} : {
      status: { value: msg.status, configurable: true },
      ok: { value: msg.status >= 200 && msg.status <= 299, configurable: true },
    }),
    url: { value: msg.url, configurable: true },
    ...(msg.redirected ? { redirected: { value: true, configurable: true } } : {}),
    [FRESH]: { value: msg.fresh, configurable: true },
    ...(state ? {
      // Match Bun's Blob-backed fetched Response decoding (e.g. UTF-16LE BOM) and MIME-preserving `.blob()`.
      text: {
        configurable: true,
        writable: true,
        async value() {
          const buf = await Response.prototype.arrayBuffer.call(this);
          return await new Response(new Blob([buf]), { headers: this.headers }).text();
        },
      },
      json: {
        configurable: true,
        writable: true,
        async value() {
          const buf = await Response.prototype.arrayBuffer.call(this);
          return await new Response(new Blob([buf]), { headers: this.headers }).json();
        },
      },
      blob: {
        configurable: true,
        writable: true,
        async value() {
          const buf = await Response.prototype.arrayBuffer.call(this);
          return await new Response(new Blob([buf]), { headers: this.headers }).blob();
        },
      },
      formData: {
        configurable: true,
        writable: true,
        async value() {
          if (!this.bodyUsed && !this.body?.locked && signal?.aborted) throw signal.reason;
          return await Response.prototype.formData.call(this);
        },
      },
    } : {}),
    clone: {
      configurable: true,
      writable: true,
      value() {
        if (!state) return markResponse(Response.prototype.clone.call(this), msg, standardStatus, null, signal);
        if (this.bodyUsed || this.body?.locked) return Response.prototype.clone.call(this);
        let cloneSource = null;
        if (state.source) {
          const [left, right] = state.source.tee();
          state.source = left;
          cloneSource = right;
        }
        return makeResponse(cloneSource, msg, signal, new Headers(this.headers), true);
      },
    },
  });
  // Native `fetch` can deliver non-standard status codes (e.g. 600) that `new Response` rejects;
  // construct with 200 and preserve the upstream status and `ok` across the response and its clones.
  const makeResponse = (sourceStream, msg, signal, headers = msg.headers, hasBody = sourceStream !== null) => {
    const resHeaders = headers instanceof Headers ? headers : new Headers(headers);
    const standardStatus = isStandardResponseStatus(msg.status);
    const state = hasBody ? { source: sourceStream } : null;
    const body = state ? makeAbortableStream(state, signal) : null;
    let res;
    try {
      res = new Response(body, { status: standardStatus ? msg.status : 200, statusText: msg.statusText, headers: resHeaders });
    } catch (error) {
      body?.cancel().catch(() => {});
      throw error;
    }
    return markResponse(res, msg, standardStatus, state, signal);
  };
  const maybeDelete = (reqId, entry) => {
    if (entry.resDone && entry.reqDone) {
      entry.cleanup();
      pendingFetches.delete(reqId);
    }
  };
  const closeReqReader = (entry, reason) => {
    if (entry.reqDone) return;
    entry.reqDone = true;
    entry.reqRemainder = null;
    const reader = entry.reqReader;
    entry.reqReader = null;
    if (reader) {
      reader.cancel(reason).catch(() => {});
      try { reader.releaseLock(); } catch {}
    }
  };
  const wakeResPull = entry => {
    const wake = entry.resPullResolve;
    entry.resPullResolve = null;
    wake?.();
  };
  const pumpReqChunk = async (reqId, entry) => {
    if (entry.aborted || entry.reqDone || entry.reqPulling) return;
    entry.reqPulling = true;
    try {
      if (entry.reqRemainder) {
        const { chunk, remainder } = takeIpcChunk(entry.reqRemainder);
        entry.reqRemainder = remainder;
        postMessage({ type: 'fetch-req-chunk', reqId, chunk }, [chunk.buffer]);
        return;
      }
      if (!entry.reqReader) {
        entry.reqDone = true;
        postMessage({ type: 'fetch-req-end', reqId });
        maybeDelete(reqId, entry);
        return;
      }
      for (;;) {
        const reader = entry.reqReader;
        if (!reader || entry.aborted || entry.reqDone) return;
        const { done, value } = await reader.read();
        if (entry.aborted || entry.reqDone) return;
        if (done) {
          entry.reqDone = true;
          entry.reqReader = null;
          try { reader.releaseLock(); } catch {}
          postMessage({ type: 'fetch-req-end', reqId });
          maybeDelete(reqId, entry);
          return;
        }
        const bytes = chunkToBytes(value);
        if (bytes.byteLength === 0) continue;
        const { chunk, remainder } = takeIpcChunk(bytes);
        entry.reqRemainder = remainder;
        postMessage({ type: 'fetch-req-chunk', reqId, chunk }, [chunk.buffer]);
        return;
      }
    } catch (error) {
      if (!entry.reqDone) {
        entry.reqDone = true;
        entry.reqRemainder = null;
        const reader = entry.reqReader;
        entry.reqReader = null;
        try { reader?.releaseLock(); } catch {}
        if (!entry.aborted) {
          postMessage({ type: 'fetch-req-error', reqId, ...serializeError(error) });
        }
        maybeDelete(reqId, entry);
      }
    } finally {
      entry.reqPulling = false;
    }
  };
  const proxiedFetch = async (input, extraInit) => {
    const { hasBody: hasExtraBody, bodyKind: extraBodyKind, superInit } = captureInitBody(extraInit);
    const inheritedBodyKind = input instanceof Request && !hasExtraBody
      ? (Object.hasOwn(input, BODY_KIND) ? input[BODY_KIND] : (input.body === null ? 'none' : 'stream'))
      : null;
    const request = input instanceof Request && !hasExtraBody ? input : new Request(input, superInit);
    const redirect = superInit?.redirect ?? request.redirect;
    const signal = superInit?.signal ?? request.signal;
    if (signal?.aborted) throw signal.reason;
    const method = request.method;
    const canHaveBody = method !== 'GET' && method !== 'HEAD';
    const bodyKind = !canHaveBody
      ? 'none'
      : inheritedBodyKind !== null
        ? inheritedBodyKind
        : extraBodyKind();
    let fixedBody, fixedBytes = null, reqReader = null, bodyLength;
    if (bodyKind === 'fixed') {
      const bytes = new Uint8Array(await request.arrayBuffer());
      if (signal?.aborted) throw signal.reason;
      if (bytes.byteLength <= MAX_IPC_CHUNK_BYTES) fixedBody = bytes;
      else { fixedBytes = bytes; bodyLength = bytes.byteLength; }
    } else if (bodyKind === 'stream') {
      reqReader = request.body?.getReader() ?? null;
    }
    const hasReqBody = fixedBody !== undefined || fixedBytes !== null || reqReader !== null;
    const isStreamingReq = fixedBytes !== null || reqReader !== null;
    const reqId = nextFetchId++;
    return await new Promise((resolve, reject) => {
      const entry = {
        resolve, reject, signal,
        resController: null, resPullResolve: null, resHeadReceived: false, resDone: false,
        reqReader, reqRemainder: fixedBytes, reqPulling: false, reqDone: !isStreamingReq,
        aborted: false,
        cleanup() { signal?.removeEventListener('abort', onAbort); },
      };
      const onAbort = () => {
        if (entry.aborted || (entry.resDone && entry.reqDone)) return;
        entry.aborted = true;
        entry.cleanup();
        closeReqReader(entry, signal.reason);
        const resWasDone = entry.resDone;
        entry.resDone = true;
        const ctl = entry.resController;
        entry.resController = null;
        pendingFetches.delete(reqId);
        postMessage({ type: 'fetch-abort', reqId });
        if (!entry.resHeadReceived && !resWasDone) entry.reject(signal.reason);
        else if (!resWasDone && ctl) { try { ctl.error(signal.reason); } catch {} }
        wakeResPull(entry);
      };
      pendingFetches.set(reqId, entry);
      signal?.addEventListener('abort', onAbort, { once: true });
      const msg = {
        type: 'fetch', reqId, url: request.url, method, headers: [...request.headers],
        hasBody: hasReqBody, cache: request.cache, redirect, mode: request.mode,
        referrer: request.referrer, referrerPolicy: request.referrerPolicy,
        integrity: request.integrity, keepalive: request.keepalive,
      };
      if (fixedBody !== undefined) msg.fixedBody = fixedBody;
      if (bodyLength !== undefined) msg.bodyLength = bodyLength;
      if (fixedBody?.byteLength) postMessage(msg, [fixedBody.buffer]);
      else postMessage(msg);
    });
  };
  let render;
  try {
    render = renderer(workerData.dist, {
      buildOrigin: workerData.buildOrigin,
      fetched: proxiedFetch,
      captureConsole: true,
      onDiagnostic: emitDiagnostic,
    });
    render.ahead = false;
  } catch (error) {
    postMessage({ type: 'init-error', ...serializeError(error) });
  }
  if (render) {
    self.onmessage = async ({ data }) => {
      if (data.type === 'fetch-req-pull') {
        const entry = pendingFetches.get(data.reqId);
        if (entry) pumpReqChunk(data.reqId, entry);
        return;
      }
      if (data.type === 'fetch-req-cancel') {
        const entry = pendingFetches.get(data.reqId);
        if (entry) {
          closeReqReader(entry, new Error(data.message || 'request body cancelled'));
          maybeDelete(data.reqId, entry);
        }
        return;
      }
      if (data.type === 'fetch-head') {
        const entry = pendingFetches.get(data.reqId);
        if (!entry || entry.aborted) return;
        const noBody = !data.hasBody || NULL_BODY_STATUS.has(data.status);
        let body = null;
        if (!noBody) {
          // Use a byte stream so `tee()` copies chunks per branch (preventing clone mutations from corrupting siblings).
          body = new ReadableStream({
            type: 'bytes',
            start(controller) { entry.resController = controller; },
            pull() {
              if (entry.aborted || entry.resDone) return;
              return new Promise(resolve => {
                entry.resPullResolve = resolve;
                postMessage({ type: 'fetch-pull', reqId: data.reqId });
              });
            },
            cancel() {
              if (entry.resDone || entry.aborted) return;
              entry.resDone = true;
              entry.resController = null;
              wakeResPull(entry);
              if (entry.reqDone) {
                entry.aborted = true;
                entry.cleanup();
                pendingFetches.delete(data.reqId);
                postMessage({ type: 'fetch-abort', reqId: data.reqId });
              } else {
                postMessage({ type: 'fetch-res-cancel', reqId: data.reqId });
              }
            },
          }, { highWaterMark: 0 });
        }
        let response;
        try {
          response = makeResponse(body, data, entry.signal, data.headers, !noBody);
        } catch (error) {
          // Reject only this fetch and abort the coordinator's side rather than terminating the worker.
          entry.aborted = true;
          entry.resDone = true;
          entry.resController = null;
          closeReqReader(entry, error);
          entry.cleanup();
          pendingFetches.delete(data.reqId);
          postMessage({ type: 'fetch-abort', reqId: data.reqId });
          entry.reject(error);
          return;
        }
        entry.resHeadReceived = true;
        if (noBody) {
          entry.resDone = true;
          maybeDelete(data.reqId, entry);
        }
        entry.resolve(response);
        return;
      }
      if (data.type === 'fetch-chunk') {
        const entry = pendingFetches.get(data.reqId);
        if (entry && !entry.aborted && !entry.resDone && entry.resController) {
          if (data.chunk?.byteLength > 0) { try { entry.resController.enqueue(data.chunk); } catch {} }
          wakeResPull(entry);
        }
        return;
      }
      if (data.type === 'fetch-end') {
        const entry = pendingFetches.get(data.reqId);
        if (!entry || entry.resDone) return;
        entry.resDone = true;
        const ctl = entry.resController;
        entry.resController = null;
        maybeDelete(data.reqId, entry);
        if (!entry.aborted && ctl) { try { ctl.close(); } catch {} }
        wakeResPull(entry);
        return;
      }
      if (data.type === 'fetch-error') {
        const entry = pendingFetches.get(data.reqId);
        if (!entry) return;
        const wasAborted = entry.aborted, wasResDone = entry.resDone;
        entry.resDone = true;
        closeReqReader(entry);
        entry.cleanup();
        pendingFetches.delete(data.reqId);
        const ctl = entry.resController;
        entry.resController = null;
        if (!wasAborted && !wasResDone) {
          const err = restoreError(data);
          if (!entry.resHeadReceived) entry.reject(err);
          else if (ctl) { try { ctl.error(err); } catch {} }
        }
        wakeResPull(entry);
        return;
      }
      if (data.type !== 'render') return;
      if (busy) {
        postMessage({ type: 'error', id: data.id, message: 'build render worker received concurrent render' });
        return;
      }
      busy = true;
      activeRenderId = data.id;
      try {
        const page = await render(data.location, data.deadline);
        const { rest: _rest, ...built } = page;
        postMessage({ type: 'result', id: data.id, value: built });
      } catch (error) {
        postMessage({ type: 'error', id: data.id, ...serializeError(error) });
      } finally {
        activeRenderId = null;
        busy = false;
      }
    };
    postMessage({ type: 'ready' });
  }
} else {
  throw new Error('render-worker: unexpected workerData');
}
