// Runs one plain WebAssembly app library for one session, in turns (LLP 1279 D1, D2; LLP 1279.000 D3).
import {
  SESSION,
  LIMIT_BYTES,
  LIMIT_KEPT,
  EVENT_LIFE_TASK_RESULT,
  EVENT_SECRET_RESULT,
  EVENT_FILE_RESULT,
  EVENT_BG_RESULT,
  EVENT_PACKAGE_RESULT,
  EVENT_PLATFORM_MAIN_RESULT,
  EVENT_HTTP_HEAD,
  EVENT_HTTP_CHUNK,
  EVENT_HTTP_BODY_WANT,
  EVENT_HTTP_FAILED,
  EVENT_HTTP_FILE_DONE,
  EVENT_TRANSFER_RESULT,
  EVENT_HTTP_PROGRESS,
  EVENT_WS_OPENED,
  EVENT_WS_MESSAGE,
  EVENT_WS_SENT,
  EVENT_WS_CLOSED,
  EVENT_WS_FAILED,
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
  WORK_HTTP_OPEN,
  WORK_HTTP_READ,
  WORK_HTTP_BODY_CHUNK,
  WORK_HTTP_CANCEL,
  WORK_TRANSFER,
  TRANSFER_START_UPLOAD,
  TRANSFER_CANCEL,
  WORK_WS_CONNECT,
  WORK_WS_SEND,
  WORK_WS_READ,
  WORK_WS_CLOSE,
  LIFE_FOREGROUND,
  LIFE_BACKGROUND,
  FILE_ASSET,
  BG_AVAILABILITY,
  PKG_EVENT_ITEM,
  PKG_EVENT_ERROR,
  STREAM_LATEST,
  HTTP_BODY_BYTES,
  NET_ERR_OTHER,
  NET_ERR_CANCELLED,
} from './abi.mjs';
import {
  Events,
  LibraryFailure,
  WEB_REFUSAL_BACKGROUND,
  WEB_REFUSAL_LIFE_BG_TASK,
  WEB_REFUSAL_PLATFORM,
  WEB_REFUSAL_SECRETS,
  asBytes,
  copyWorkOut,
  createOpfsStore,
  createWebStream,
  decodeWorkBatch,
  directSymbol,
  handleWebFileWork,
  inspectWasmModule,
  instantiateModule,
  reserve,
  scheduleChunkedTimeout,
} from './services.mjs';
import {
  WEB_REFUSAL_BACKGROUND_TRANSFER,
  createWebNetService,
  decodeNetWork,
  isWriteHttp,
  writeNetEvent,
} from './net.mjs';

export { LIMIT_BYTES, LibraryFailure, createWebNetService, directSymbol, reserve };

const VIEW_SIZE = 16;
const BATCH_SIZE = 16;
const HOST_SIZE = 16;

export const align8 = (n) => Math.ceil(n / 8) * 8;

const newEvents = () => new Events();

export function inspectModule(module) {
  return inspectWasmModule(module);
}

/**
 * Starts one WebAssembly library for one session. The library opens at the first `ask`.
 * `services` is `(replies, opfs) => ({ send, stop, ... })` or `{ send, stop, ... }`.
 */
export function start(module, services) {
// @local
  const { exports: libraryExports, instance: initialDirect } = inspectModule(module);
// @worker exports
  const opfs = createOpfsStore();

  let directInstance = initialDirect;
  let nextCallId = 1;
  let openings = 0;
  let opening = null;
  let failed = false;
  let ended = null;
  let closed = false;
  let flushing = false;
  let scheduled = null;
  let channel = null;
  const inbox = [];

  const replies = {
    give(token, reply) {
      if (closed || !token) return;
      inbox.push({ type: 'reply', token, reply });
      scheduleMicrotask();
    },
    giveHttpEvent(token, event) {
      if (closed || !token) return;
      inbox.push({ type: 'http_event', token, event });
      scheduleMicrotask();
    },
    giveWsEvent(token, event) {
      if (closed || !token) return;
      inbox.push({ type: 'ws_event', token, event });
      scheduleMicrotask();
    },
    giveService(token, kind, payload) {
      if (closed || !token) return;
      inbox.push({ type: 'service_reply', token, kind, payload });
      scheduleMicrotask();
    },
    pushLife(kind, taskId = 0) {
      if (closed) return;
      inbox.push({ type: 'life', kind, taskId });
      scheduleMicrotask();
    },
    givePackage(token, payload) {
      if (closed || !token) return;
      inbox.push({ type: 'service_reply', token, kind: EVENT_PACKAGE_RESULT, payload });
      scheduleMicrotask();
    },
    pushPackageEvent(openingNum, event) {
      if (closed) return;
      inbox.push({ type: 'pkg_event', opening: openingNum, event });
      scheduleMicrotask();
    },
  };

  const hostServices = typeof services === 'function'
    ? services(replies, opfs)
    : (services ?? { send() {}, stop() {} });

  let lastLife = LIFE_FOREGROUND;
  const emitLife = (kind) => {
    if (kind === lastLife) return;
    lastLife = kind;
    replies.pushLife(kind, 0);
  };
  const onVisibilityChange = () => {
    if (typeof document === 'undefined') return;
    emitLife(document.visibilityState === 'hidden' ? LIFE_BACKGROUND : LIFE_FOREGROUND);
  };
  const onPageHide = () => emitLife(LIFE_BACKGROUND);
  if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
    document.addEventListener('visibilitychange', onVisibilityChange);
  }
  if (
    typeof window !== 'undefined'
    && typeof document !== 'undefined'
    && typeof window.addEventListener === 'function'
  ) {
    window.addEventListener('pagehide', onPageHide);
  }

  function closeChannel() {
    if (!channel) return;
    channel.port1.onmessage = null;
    channel.port1.close();
    channel.port2.close();
    channel = null;
  }

  function scheduleMicrotask() {
    if (closed || flushing || scheduled !== null) return;
    scheduled = 'microtask';
    queueMicrotask(flush);
  }

  function scheduleMessage() {
    if (closed || scheduled !== null) return;
    scheduled = 'message';
    if (!channel) {
      channel = new MessageChannel();
      channel.port1.onmessage = () => {
        if (scheduled === 'message') flush();
      };
      channel.port1.unref?.();
      channel.port2.unref?.();
    }
    channel.port2.postMessage(null);
  }

  function isReady() {
// @local
// @worker ready
    return opening !== null && (opening.again || !opening.events.isEmpty());
  }

  function flush() {
    scheduled = null;
    if (closed) return;
    flushing = true;
    try {
      while (inbox.length > 0) {
        take(inbox.shift());
        if (opening !== null && opening.events.isFull()) break;
      }
      if (isReady()) {
        runTurn();
      }
      if (closed) {
        closeSession('the session closed');
      }
    } finally {
      flushing = false;
    }
    if (!closed && (inbox.length > 0 || isReady())) {
      // Yield to the event loop between consecutive turns so macrotasks and close never starve.
      scheduleMessage();
    }
  }

  function take(message) {
    switch (message.type) {
      case 'ask':
        handleAsk(message);
        break;
      case 'drop':
// @local
// @worker cancel
        if (opening !== null) {
          const stream = opening.streams.get(message.id);
          if (stream) {
            opening.streams.delete(message.id);
            opening.events.dropped(message.id);
            opening.dropped.add(message.id);
          } else {
            const call = opening.calls.get(message.id);
            if (call && call.resolve !== null) {
// @local
// @worker drop
              call.resolve = null;
              call.reject = null;
              opening.events.dropped(message.id);
              opening.dropped.add(message.id);
            }
          }
        }
        break;
      case 'stream_demand':
        if (
          opening !== null
          && opening.number === message.opening
          && opening.streams.has(message.call)
        ) {
          opening.events.streamDemand(message.call, message.credits);
        }
        break;
      case 'pkg_event':
        if (
          opening !== null
          && opening.number === message.opening
          && opening.pkgSubs.has(message.event.subId)
        ) {
          const ev = message.event;
          if (ev.kind !== PKG_EVENT_ITEM) opening.pkgSubs.delete(ev.subId);
          const viewEntries = (ev.views ?? []).map((b) => [++opening.lastHandle, b]);
          opening.events.packageEvent(
            ev.subId,
            ev.kind,
            ev.payload ?? null,
            viewEntries,
            ev.code ?? '',
            ev.message ?? '',
          );
        }
        break;
      case 'reply':
        if (
          opening !== null
          && opening.number === message.token.opening
          && opening.requests.delete(message.token.request)
        ) {
          if (opening.streamBridged.delete(message.token.request)) {
            const reqId = message.token.request;
            const rep = message.reply;
            if (rep.ok) {
              writeNetEvent(
                opening.events,
                EVENT_HTTP_HEAD,
                { request: reqId, status: rep.status, headers: rep.headers ?? [] },
                () => (opening.lastHandle += 1n));
              writeNetEvent(
                opening.events,
                EVENT_HTTP_CHUNK,
                { request: reqId, bytes: rep.body ? asBytes(rep.body) : null, done: true },
                () => (opening.lastHandle += 1n));
            } else {
              writeNetEvent(
                opening.events,
                EVENT_HTTP_FAILED,
                { request: reqId, errorKind: rep.errorKind, reason: rep.reason },
                () => (opening.lastHandle += 1n));
            }
          } else {
            opening.lastHandle += 1n;
            opening.events.reply(message.token.request, message.reply, opening.lastHandle);
          }
        }
        break;
      case 'http_event':
        if (
          opening !== null
          && opening.number === message.token.opening
          && opening.requests.has(message.token.request)
        ) {
          const ev = message.event;
          const reqId = message.token.request;
          const terminal = ev.kind === 'failed' || ev.kind === 'file_done' || (ev.kind === 'chunk' && ev.done);
          if (terminal) opening.requests.delete(reqId);
          const kindMap = {
            head: EVENT_HTTP_HEAD,
            chunk: EVENT_HTTP_CHUNK,
            body_want: EVENT_HTTP_BODY_WANT,
            progress: EVENT_HTTP_PROGRESS,
            file_done: EVENT_HTTP_FILE_DONE,
            failed: EVENT_HTTP_FAILED,
          };
          const eventKind = kindMap[ev.kind];
          if (eventKind !== undefined) {
            writeNetEvent(
              opening.events,
              eventKind,
              { ...ev, request: reqId },
              () => (opening.lastHandle += 1n));
          }
        }
        break;
      case 'ws_event':
        if (
          opening !== null
          && opening.number === message.token.opening
          && opening.sockets.has(message.token.socket)
        ) {
          const ev = message.event;
          const sockId = message.token.socket;
          if (ev.kind === 'closed' || ev.kind === 'failed') {
            opening.sockets.delete(sockId);
          }
          const kindMap = {
            opened: EVENT_WS_OPENED,
            message: EVENT_WS_MESSAGE,
            sent: EVENT_WS_SENT,
            closed: EVENT_WS_CLOSED,
            failed: EVENT_WS_FAILED,
          };
          const eventKind = kindMap[ev.kind];
          if (eventKind !== undefined) {
            writeNetEvent(
              opening.events,
              eventKind,
              { ...ev, socket: sockId },
              () => (opening.lastHandle += 1n));
          }
        }
        break;
      case 'timer_fired':
        if (
          opening !== null
          && opening.number === message.opening
          && opening.timers.delete(message.timerId)
        ) {
          opening.events.timerFired(message.timerId);
        }
        break;
      case 'life':
        if (opening !== null) {
          opening.events.life(message.kind, message.taskId);
        }
        break;
      case 'service_reply':
        if (
          opening !== null
          && opening.number === message.token.opening
          && opening.requests.delete(message.token.request)
        ) {
          opening.assetAborts.delete(message.token.request);
          const p = message.payload;
          if (message.kind === EVENT_LIFE_TASK_RESULT) {
            opening.events.lifeTaskResult(
              message.token.request,
              p.ok,
              p.taskId ?? 0,
              p.remainingMs ?? null,
              p.code ?? '',
              p.message ?? '',
            );
          } else if (message.kind === EVENT_SECRET_RESULT || message.kind === EVENT_FILE_RESULT) {
            const handle = p.ok && p.data != null ? (opening.lastHandle += 1n) : 0n;
            opening.events.dataMetaResult(
              message.kind,
              message.token.request,
              p.ok,
              p.data ?? null,
              handle,
              p.meta,
              p.code ?? '',
              p.message ?? '',
            );
          } else if (message.kind === EVENT_BG_RESULT) {
            opening.events.bgResult(
              message.token.request,
              p.ok,
              p.value,
              p.code ?? '',
              p.message ?? '',
            );
          } else if (message.kind === EVENT_PACKAGE_RESULT) {
            const viewEntries = p.ok ? (p.views ?? []).map((b) => [++opening.lastHandle, b]) : [];
            opening.events.packageResult(
              message.token.request,
              p.ok,
              p.value ?? null,
              viewEntries,
              p.code ?? '',
              p.message ?? '',
            );
          } else if (message.kind === EVENT_PLATFORM_MAIN_RESULT) {
            opening.events.platformMainResult(
              message.token.request,
              p.ok,
              p.code ?? '',
              p.message ?? '',
            );
          } else if (message.kind === EVENT_TRANSFER_RESULT) {
            writeNetEvent(
              opening.events,
              EVENT_TRANSFER_RESULT,
              { request: message.token.request, ...p },
              () => (opening.lastHandle += 1n));
          }
        }
        break;
    }
  }

  function handleAsk(asked) {
    if (opening === null) {
      const error = openLibrary();
      if (error !== null) {
        asked.reject(new LibraryFailure('unavailable', error));
        return;
      }
    }
// @local
// @worker defer
    const tables = asked.tables.map((bytes) => {
      opening.lastHandle += 1n;
      return [opening.lastHandle, bytes];
    });
    opening.events.call(asked.id, asked.source, asked.args, tables);
    opening.calls.set(asked.id, {
      source: asked.source,
      allowStream: asked.allowStream,
      resolve: asked.resolve,
      reject: asked.reject,
      wrote: false,
    });
  }

  function openLibrary() {
    if (ended !== null) return ended;
    const number = ++openings;
    const state = {
      number,
      instance: null,
      memory: null,
      app: 0,
      trapped: false,
      live: true,
      calls: new Map(),
      requests: new Map(),
      streamBridged: new Set(),
      sockets: new Set(),
      assetAborts: new Map(),
      timers: new Map(),
      pkgSubs: new Map(),
      streams: new Map(),
      monoStartMs: typeof performance !== 'undefined' ? performance.now() : Date.now(),
      lastRequest: 0,
      lastHandle: 0n,
      kept: new Map(),
      keptBytes: 0,
      turnViews: null,
      events: newEvents(),
      dropped: new Set(),
      again: false,
      afterFailure: failed,
      answered: false,
    };

// @local
    const imports = {
      exact: {
        wake(openingArg) {
          const target = BigInt.asUintN(64, openingArg);
          if (closed || opening === null || BigInt(opening.number) !== target) return;
          if (opening.again) return;
          opening.again = true;
          if (!flushing) scheduleMicrotask();
        },
        read(handleArg, fromArg, lengthArg, intoArg) {
          if (!state.live) return 1;
          const handle = BigInt.asUintN(64, handleArg);
          const data = state.turnViews?.get(handle) ?? state.kept.get(handle);
          if (!data) return 1;
          const start = fromArg >>> 0;
          const len = lengthArg >>> 0;
          const dst = intoArg >>> 0;
          if (start + len > data.byteLength) return 1;
          const mem = new Uint8Array(state.memory.buffer);
          if (dst + len > mem.byteLength) return 1;
          if (len > 0) mem.set(data.subarray(start, start + len), dst);
          return 0;
        },
      },
    };

    const failOpen = (why) => {
      state.live = false;
      if (failed) ended = why;
      failed = true;
      console.error(`exact: ${why}`);
      return why;
    };

    let instance;
    try {
      instance = instantiateModule(module, imports);
    } catch (err) {
      return failOpen(`the library could not start: ${err.message}`);
    }
    state.instance = instance;
    state.memory = instance.exports.memory;

    let hostPtr;
    try {
      hostPtr = reserve(instance, HOST_SIZE);
    } catch (err) {
      return failOpen(`the library trapped: ${err.message}`);
    }
    if (hostPtr === 0) return failOpen('the library reserved no memory');
    const dv = new DataView(state.memory.buffer);
    dv.setBigUint64(hostPtr, BigInt(number), true);
    dv.setUint32(hostPtr + 8, 0, true);
    dv.setUint32(hostPtr + 12, 0, true);

    let app;
    try {
      app = instance.exports.exact_open(hostPtr) >>> 0;
    } catch (err) {
      return failOpen(`the library trapped: ${err.message}`);
    }
    if (app === 0) return failOpen('the library could not start');

    state.app = app;
// @worker opening
    state.events.opened(failed);
    opening = state;
    return null;
  }

  function checkWork(state, work, events, streams) {
    const answered = new Set();
    const kept = new Set(state.kept.keys());
    const timers = new Set(state.timers.keys());
    const pkgSubs = new Set(state.pkgSubs.keys());
    const sockets = new Set(state.sockets);
    let lastRequest = state.lastRequest;
    for (const item of work) {
      const waits = (id) => state.calls.has(id) && !answered.has(id);
      switch (item.kind) {
        case WORK_ANSWER:
        case WORK_ANSWER_VIEW:
          if (!waits(item.call) || streams.has(item.call)) return 'an answer to a call that does not wait';
          answered.add(item.call);
          break;
        case WORK_FAIL:
          if (!waits(item.call)) return 'an answer to a call that does not wait';
          answered.add(item.call);
          streams.delete(item.call);
          break;
        case WORK_ANSWER_HANDLE:
          if (!waits(item.call) || streams.has(item.call)) return 'an answer to a call that does not wait';
          if (events.viewed(item.handle) === undefined && !kept.has(item.handle)) {
            return 'it answers with a handle that it does not hold';
          }
          answered.add(item.call);
          break;
        case WORK_SEND:
        case WORK_HTTP_OPEN:
        case WORK_TRANSFER:
        case WORK_LIFE_BEGIN_TASK:
        case WORK_SECRET:
        case WORK_FILE:
        case WORK_BG:
        case WORK_PACKAGE_CALL:
        case WORK_PLATFORM_MAIN:
          if (item.call !== SESSION && !waits(item.call)) return 'a request for a call that does not wait';
          if (item.request <= lastRequest) return 'the number of a request is used twice';
          lastRequest = item.request;
          break;
        case WORK_PACKAGE_SUBSCRIBE:
          if (item.call !== SESSION && !waits(item.call)) return 'a package subscription for a call that does not wait';
          if (pkgSubs.has(item.subId)) return 'the number of a package subscription is already active';
          pkgSubs.add(item.subId);
          break;
        case WORK_PACKAGE_UNSUBSCRIBE:
          pkgSubs.delete(item.subId);
          break;
        case WORK_STREAM_OPEN:
          if (!waits(item.call) || streams.has(item.call)) return 'a stream open for a call that cannot stream';
          streams.add(item.call);
          break;
        case WORK_STREAM_EMIT:
        case WORK_STREAM_EMIT_VIEW:
          if (!waits(item.call) || !streams.has(item.call)) return 'a stream sample for a call that is not streaming';
          break;
        case WORK_STREAM_EMIT_HANDLE:
          if (!waits(item.call) || !streams.has(item.call)) return 'a stream sample for a call that is not streaming';
          if (events.viewed(item.handle) === undefined && !kept.has(item.handle)) {
            return 'it streams a handle that it does not hold';
          }
          break;
        case WORK_STREAM_END:
          if (!waits(item.call) || !streams.delete(item.call)) return 'a stream end for a call that is not streaming';
          answered.add(item.call);
          break;
        case WORK_REFRESH:
          break;
        case WORK_WS_CONNECT:
          if (item.call !== SESSION && !waits(item.call)) return 'a socket for a call that does not wait';
          if (item.socket === 0 || sockets.has(item.socket)) return 'the number of a socket is used twice';
          sockets.add(item.socket);
          break;
        case WORK_HTTP_READ:
        case WORK_HTTP_BODY_CHUNK:
        case WORK_HTTP_CANCEL:
        case WORK_WS_SEND:
        case WORK_WS_READ:
        case WORK_WS_CLOSE:
          break;
        case WORK_TIMER_SET:
          if (item.call !== SESSION && !waits(item.call)) return 'a timer for a call that does not wait';
          if (timers.has(item.timerId)) return 'the number of a timer is already active';
          timers.add(item.timerId);
          break;
        case WORK_TIMER_CLEAR:
          timers.delete(item.timerId);
          break;
        case WORK_KEEP:
          if (events.viewed(item.handle) === undefined && !kept.has(item.handle)) {
            return 'it keeps a handle that it was not given';
          }
          kept.add(item.handle);
          break;
        case WORK_RELEASE:
          if (!kept.delete(item.handle)) return 'it releases a handle that it does not keep';
          break;
      }
    }
    return null;
  }

  function armTimer(state, timerId, call, delayMs) {
    const openingNum = state.number;
    const entry = { call, handle: null };
    state.timers.set(timerId, entry);
    scheduleChunkedTimeout(
      delayMs,
      () => !closed && opening === state && state.timers.get(timerId) === entry,
      (handle) => {
        entry.handle = handle;
      },
      () => {
        inbox.push({ type: 'timer_fired', opening: openingNum, timerId });
        scheduleMicrotask();
      },
    );
  }

  function isLiveCall(state, callId) {
    const call = state.calls.get(callId);
    return Boolean(call && (call.resolve !== null || state.streams.has(callId)));
  }

  function startWorkItem(state, item, events) {
    switch (item.kind) {
      case WORK_ANSWER:
      case WORK_ANSWER_VIEW: {
        state.answered = true;
        const call = state.calls.get(item.call);
        state.calls.delete(item.call);
        call?.resolve?.(item.value);
        break;
      }
      case WORK_ANSWER_HANDLE: {
        state.answered = true;
        const call = state.calls.get(item.call);
        state.calls.delete(item.call);
        const bytes = state.kept.get(item.handle) ?? events.viewed(item.handle);
        call?.resolve?.(bytes);
        break;
      }
      case WORK_FAIL: {
        state.answered = true;
        const stream = state.streams.get(item.call);
        if (stream) {
          state.streams.delete(item.call);
          state.calls.delete(item.call);
          stream.fail(new LibraryFailure('app', item.message, item.code));
        } else {
          const call = state.calls.get(item.call);
          state.calls.delete(item.call);
          call?.reject?.(new LibraryFailure('app', item.message, item.code));
        }
        break;
      }
      case WORK_SEND: {
        state.lastRequest = item.request;
        const req = item.requestObj;
        if (item.call !== SESSION) {
          if (!isLiveCall(state, item.call)) {
            state.events.reply(item.request, { ok: false, reason: 'nobody waits for this call any more' }, 0n);
            return;
          }
          if (isWriteHttp(req.method, req.headers)) state.calls.get(item.call).wrote = true;
        }
        state.requests.set(item.request, item.call);
        hostServices.send({ opening: state.number, request: item.request }, req);
        break;
      }
      case WORK_HTTP_OPEN: {
        state.lastRequest = item.request;
        const req = item.requestObj;
        if (item.call !== SESSION) {
          if (!isLiveCall(state, item.call)) {
            writeNetEvent(
              state.events,
              EVENT_HTTP_FAILED,
              {
                request: item.request,
                errorKind: NET_ERR_CANCELLED,
                reason: 'nobody waits for this call any more',
              },
              () => (state.lastHandle += 1n));
            return;
          }
          if (isWriteHttp(req.method, req.headers)) state.calls.get(item.call).wrote = true;
        }
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        if (typeof hostServices.httpOpen === 'function') {
          hostServices.httpOpen(token, req);
        } else if (typeof hostServices.send === 'function') {
          state.streamBridged.add(item.request);
          hostServices.send(token, {
            method: req.method,
            url: req.url,
            headers: req.headers,
            body: req.body.kind === HTTP_BODY_BYTES ? req.body.bytes : null,
            timeout: req.timeout,
          });
        } else {
          replies.giveHttpEvent(token, { kind: 'failed', reason: 'HTTP is not available' });
        }
        break;
      }
      case WORK_HTTP_READ:
        if (state.requests.has(item.request) && typeof hostServices.httpRead === 'function') {
          hostServices.httpRead({ opening: state.number, request: item.request });
        }
        break;
      case WORK_HTTP_BODY_CHUNK:
        if (state.requests.has(item.request) && typeof hostServices.httpBodyChunk === 'function') {
          hostServices.httpBodyChunk({ opening: state.number, request: item.request }, item.bytes, item.eof);
        }
        break;
      case WORK_HTTP_CANCEL:
        if (state.requests.delete(item.request)) {
          state.streamBridged.delete(item.request);
          hostServices.stop?.({ opening: state.number, request: item.request });
        }
        break;
      case WORK_TRANSFER: {
        state.lastRequest = item.request;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        if (item.call !== SESSION && !isLiveCall(state, item.call)) {
          replies.giveService(token, EVENT_TRANSFER_RESULT, {
            ok: false, code: 'E_CANCELLED', message: 'nobody waits for this call any more',
          });
          break;
        }
        if (hostServices.transfer) {
          if (item.call !== SESSION && (item.action === TRANSFER_START_UPLOAD || item.action === TRANSFER_CANCEL)) {
            state.calls.get(item.call).wrote = true;
          }
          hostServices.transfer(token, item);
          break;
        }
        replies.giveService(token, EVENT_TRANSFER_RESULT, {
          ok: false,
          code: 'E_UNSUPPORTED',
          message: WEB_REFUSAL_BACKGROUND_TRANSFER,
        });
        break;
      }
      case WORK_WS_CONNECT: {
        if (item.call !== SESSION && !isLiveCall(state, item.call)) {
          writeNetEvent(
            state.events,
            EVENT_WS_FAILED,
            {
              socket: item.socket,
              errorKind: NET_ERR_CANCELLED,
              reason: 'nobody waits for this call any more',
              status: null,
              headers: [],
            },
            () => (state.lastHandle += 1n));
          return;
        }
        state.sockets.add(item.socket);
        const token = { opening: state.number, socket: item.socket };
        if (typeof hostServices.wsConnect === 'function') {
          hostServices.wsConnect(token, item.requestObj);
        } else {
          replies.giveWsEvent(token, {
            kind: 'failed',
            errorKind: NET_ERR_OTHER,
            reason: 'WebSockets are not available',
            status: null,
            headers: [],
          });
        }
        break;
      }
      case WORK_WS_SEND:
        if (state.sockets.has(item.socket) && typeof hostServices.wsSend === 'function') {
          hostServices.wsSend({ opening: state.number, socket: item.socket }, item.seq, item.msgKind, item.payload);
        }
        break;
      case WORK_WS_READ:
        if (state.sockets.has(item.socket) && typeof hostServices.wsRead === 'function') {
          hostServices.wsRead({ opening: state.number, socket: item.socket }, item.credits);
        }
        break;
      case WORK_WS_CLOSE:
        if (state.sockets.has(item.socket) && typeof hostServices.wsClose === 'function') {
          hostServices.wsClose({ opening: state.number, socket: item.socket }, item.code, item.reason);
        }
        break;
      case WORK_KEEP: {
        const viewed = state.kept.has(item.handle) ? undefined : events.viewed(item.handle);
        const bytes = state.keptBytes + (viewed ? viewed.byteLength : 0);
        const fits = bytes <= LIMIT_KEPT;
        if (fits && viewed !== undefined) {
          state.kept.set(item.handle, viewed);
          state.keptBytes = bytes;
        }
        state.events.kept(item.handle, fits);
        break;
      }
      case WORK_RELEASE: {
        const table = state.kept.get(item.handle);
        if (table !== undefined) {
          state.kept.delete(item.handle);
          state.keptBytes -= table.byteLength;
        }
        break;
      }
      case WORK_AGAIN:
        state.again = true;
        break;
      case WORK_TIMER_SET: {
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        const delayMs = item.delaySecs * 1000 + item.delayNanos / 1e6;
        armTimer(state, item.timerId, item.call, delayMs);
        break;
      }
      case WORK_TIMER_CLEAR: {
        const entry = state.timers.get(item.timerId);
        if (entry) {
          state.timers.delete(item.timerId);
          clearTimeout(entry.handle);
        }
        break;
      }
      case WORK_LIFE_BEGIN_TASK: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        replies.giveService(token, EVENT_LIFE_TASK_RESULT, {
          ok: false,
          code: 'E_UNSUPPORTED',
          message: WEB_REFUSAL_LIFE_BG_TASK,
        });
        break;
      }
      case WORK_LIFE_END_TASK:
        break;
      case WORK_SECRET: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        replies.giveService(token, EVENT_SECRET_RESULT, {
          ok: false,
          code: 'E_UNSUPPORTED',
          message: WEB_REFUSAL_SECRETS,
        });
        break;
      }
      case WORK_FILE: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        let signal;
        if (item.action === FILE_ASSET && typeof AbortController === 'function') {
          const ac = new AbortController();
          state.assetAborts.set(item.request, ac);
          signal = ac.signal;
        }
        handleWebFileWork(opfs, hostServices, replies, token, item, signal);
        break;
      }
      case WORK_BG: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        if (item.action === BG_AVAILABILITY) {
          replies.giveService(token, EVENT_BG_RESULT, {
            ok: true,
            value: ['none', WEB_REFUSAL_BACKGROUND],
          });
        } else {
          replies.giveService(token, EVENT_BG_RESULT, {
            ok: false,
            code: 'E_UNSUPPORTED',
            message: WEB_REFUSAL_BACKGROUND,
          });
        }
        break;
      }
      case WORK_PACKAGE_CALL: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        const token = { opening: state.number, request: item.request };
        if (typeof hostServices.packageCall === 'function') {
          hostServices.packageCall(token, item, replies);
        } else {
          replies.givePackage(token, {
            ok: false,
            code: 'E_UNAVAILABLE',
            message: `package ${item.pkg}.${item.operation} is unavailable on this host`,
          });
        }
        break;
      }
      case WORK_PACKAGE_SUBSCRIBE: {
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.pkgSubs.set(item.subId, item.call);
        if (typeof hostServices.packageSubscribe === 'function') {
          hostServices.packageSubscribe(state.number, item.subId, item, replies);
        } else {
          replies.pushPackageEvent(state.number, {
            subId: item.subId,
            kind: PKG_EVENT_ERROR,
            code: 'E_UNAVAILABLE',
            message: `package event ${item.pkg}.${item.event} is unavailable on this host`,
          });
        }
        break;
      }
      case WORK_PACKAGE_UNSUBSCRIBE: {
        if (state.pkgSubs.delete(item.subId)) {
          hostServices.packageUnsubscribe?.(state.number, item.subId);
        }
        break;
      }
      case WORK_PLATFORM_MAIN: {
        state.lastRequest = item.request;
        if (item.call !== SESSION && !isLiveCall(state, item.call)) return;
        state.requests.set(item.request, item.call);
        replies.giveService({ opening: state.number, request: item.request }, EVENT_PLATFORM_MAIN_RESULT, {
          ok: false,
          code: 'E_UNSUPPORTED',
          message: WEB_REFUSAL_PLATFORM,
        });
        break;
      }
      case WORK_STREAM_OPEN: {
        state.answered = true;
        const call = state.calls.get(item.call);
        const openingNum = state.number;
        const callId = item.call;
        if (!call?.resolve) break;
        if (!call.allowStream) {
          const reject = call.reject;
          call.resolve = null;
          call.reject = null;
          state.events.dropped(callId);
          state.dropped.add(callId);
          reject?.(
            new LibraryFailure(
              'unavailable',
              `source \`${call.source}\` opened a stream, which this caller cannot receive`,
            ),
          );
          break;
        }
        const policy = libraryExports.find(e => !e.function && e.name === call?.source)?.digest;
        const bounded = /^(every|recent)\/([1-9][0-9]*)$/.exec(policy);
        const stream = createWebStream(
          policy === 'latest' || (!bounded && item.streamKind === STREAM_LATEST),
          bounded ? Number(bounded[2]) : item.capacity,
          (credits) => {
            inbox.push({ type: 'stream_demand', opening: openingNum, call: callId, credits });
            scheduleMicrotask();
          },
          () => {
            if (!closed) {
              inbox.push({ type: 'drop', id: callId });
              scheduleMicrotask();
            }
          },
          bounded?.[1] === 'recent',
        );
        state.streams.set(callId, stream);
        if (call) {
          const resolve = call.resolve;
          call.resolve = null;
          call.reject = null;
          resolve?.(stream.handle);
        }
        break;
      }
      case WORK_STREAM_EMIT: {
        state.streams.get(item.call)?.push({ bytes: item.value, isView: false, isBytes: false });
        break;
      }
      case WORK_STREAM_EMIT_VIEW: {
        state.streams.get(item.call)?.push({ bytes: item.value, isView: true, isBytes: item.isBytes });
        break;
      }
      case WORK_STREAM_EMIT_HANDLE: {
        const bytes = state.kept.get(item.handle) ?? events.viewed(item.handle);
        if (bytes !== undefined) {
          state.streams.get(item.call)?.push({ bytes, isView: true, isBytes: item.isBytes });
        }
        break;
      }
      case WORK_STREAM_END: {
        const stream = state.streams.get(item.call);
        state.streams.delete(item.call);
        state.calls.delete(item.call);
        stream?.end();
        break;
      }
      case WORK_REFRESH: {
        const owned = libraryExports.filter((e) => !e.function).map((e) => e.name);
        const filtered = item.names.length === 0
          ? owned
          : item.names.filter((n) => owned.includes(n));
        if (filtered.length > 0) hostServices.onRefresh?.(filtered);
        break;
      }
    }
  }

// @local
  function executeTurn(state, events, streams) {
    const records = events.recordsBytes();
    const views = events.views;
    const total = BATCH_SIZE + BATCH_SIZE + views.length * VIEW_SIZE + records.byteLength;

    let base;
    try {
      base = reserve(state.instance, total);
    } catch (err) {
      state.trapped = true;
      return { error: `the library trapped: ${err.message}` };
    }
    if (base === 0) return { error: 'the library reserved no memory' };

    const buf = state.memory.buffer;
    const dv = new DataView(buf);
    const mem = new Uint8Array(buf);
    const eventsPtr = base;
    const workPtr = base + BATCH_SIZE;
    const viewsPtr = workPtr + BATCH_SIZE;
    const recordsPtr = viewsPtr + views.length * VIEW_SIZE;

    mem.set(records, recordsPtr);
    for (let i = 0; i < views.length; i++) {
      const [handle, bytes] = views[i];
      const off = viewsPtr + i * VIEW_SIZE;
      dv.setBigUint64(off, handle, true);
      dv.setUint32(off + 8, 0, true);
      dv.setUint32(off + 12, bytes.byteLength, true);
    }
    dv.setUint32(eventsPtr, recordsPtr, true);
    dv.setUint32(eventsPtr + 4, records.byteLength, true);
    dv.setUint32(eventsPtr + 8, views.length > 0 ? viewsPtr : 0, true);
    dv.setUint32(eventsPtr + 12, views.length, true);
    mem.fill(0, workPtr, workPtr + BATCH_SIZE);

    state.turnViews = events.viewMap;
    let code;
    try {
      code = state.instance.exports.exact_turn(state.app, eventsPtr, workPtr);
    } catch (err) {
      state.trapped = true;
      return { error: `the library trapped: ${err.message}` };
    } finally {
      state.turnViews = null;
    }
    if (code !== 0) {
      return { error: `the library failed with code ${code}` };
    }

    // Re-read memory.buffer after exact_turn in case linear memory grew.
    const copied = copyWorkOut(state.memory, workPtr);
    try {
      state.instance.exports.exact_release(state.app);
    } catch (err) {
      state.trapped = true;
      return { error: `the library trapped: ${err.message}` };
    }
// @worker batch
    if (copied.error) {
      return { error: `the library's work was refused: ${copied.error}` };
    }
    let work;
    try {
      work = decodeWorkBatch(copied.records, copied.views, decodeNetWork);
    } catch (err) {
      return { error: `the library's work was refused: ${err.message}` };
    }
    const checkError = checkWork(state, work, events, streams);
    if (checkError) {
      return { error: `the library's work was refused: ${checkError}` };
    }
    return { work };
  }

  function runTurn() {
    const state = opening;
    state.again = false;
    const events = state.events;
    state.events = newEvents();
    const dropped = state.dropped;
    state.dropped = new Set();

    // Deliver fresh turn wall/monotonic clock + CSPRNG entropy before events unless disabled.
    if (hostServices.clock !== false) {
      const clk = globalThis.exactClock;
      const monoMs = clk
        ? Math.max(0, clk.now())
        : Math.max(0, (typeof performance !== 'undefined' ? performance.now() : Date.now()) - state.monoStartMs);
      const wallRaw = Date.now();
      const nowMs = clk && wallRaw < 1_600_000_000_000 ? 1_700_000_000_000 + monoMs : wallRaw;
      const wallSecs = Math.floor(nowMs / 1000);
      const wallNanos = Math.min(999_999_999, Math.floor((nowMs - wallSecs * 1000) * 1e6));
      const monoSecs = Math.floor(monoMs / 1000);
      const monoNanos = Math.min(999_999_999, Math.floor((monoMs - monoSecs * 1000) * 1e6));
      const entropy = crypto.getRandomValues(new Uint32Array(8));
      events.prependClock(wallSecs, wallNanos, monoSecs, monoNanos, entropy);
    }

// @local
    const result = executeTurn(state, events, new Set(state.streams.keys()));
// @worker run
    if (result.error) {
      if (state.afterFailure && !state.answered) ended = result.error;
      failed = true;
      closeOpening(result.error);
      return;
    }

    const work = result.work;
    const reopen = work.some((item) => item.kind === WORK_REOPEN);
    for (const item of work) {
      if (closed) break;
      if (
        !reopen
        || item.kind === WORK_ANSWER
        || item.kind === WORK_ANSWER_VIEW
        || item.kind === WORK_ANSWER_HANDLE
        || item.kind === WORK_FAIL
      ) {
        startWorkItem(state, item, events);
      }
    }
    if (dropped.size > 0) {
      for (const id of dropped) state.calls.delete(id);
      for (const [request, callId] of [...state.requests.entries()]) {
        if (dropped.has(callId)) {
          state.requests.delete(request);
          state.streamBridged.delete(request);
          const ac = state.assetAborts.get(request);
          if (ac) {
            state.assetAborts.delete(request);
            ac.abort();
          }
          hostServices.stop({ opening: state.number, request });
        }
      }
      for (const [timerId, entry] of [...state.timers.entries()]) {
        if (dropped.has(entry.call)) {
          state.timers.delete(timerId);
          clearTimeout(entry.handle);
        }
      }
      for (const [subId, callId] of [...state.pkgSubs.entries()]) {
        if (dropped.has(callId)) {
          state.pkgSubs.delete(subId);
          hostServices.packageUnsubscribe?.(state.number, subId);
        }
      }
    }
    if (reopen) {
      failed = false;
      closeOpening('the app closed its library');
    }
  }

  function closeOpening(why) {
    const state = opening;
    if (state === null) return;
    opening = null;
    for (const ac of state.assetAborts.values()) {
      ac.abort();
    }
    state.assetAborts.clear();
    for (const request of state.requests.keys()) {
      hostServices.stop?.({ opening: state.number, request });
    }
    state.requests.clear();
    hostServices.clearTransfers?.();
    state.streamBridged.clear();
    for (const socket of state.sockets) {
      hostServices.wsDrop?.({ opening: state.number, socket });
    }
    state.sockets.clear();
    for (const entry of state.timers.values()) {
      clearTimeout(entry.handle);
    }
    state.timers.clear();
    for (const subId of state.pkgSubs.keys()) {
      hostServices.packageUnsubscribe?.(state.number, subId);
    }
    state.pkgSubs.clear();
    for (const stream of state.streams.values()) {
      stream.fail(new LibraryFailure('unavailable', why));
    }
    state.streams.clear();
// @local
    // Do not call exact_close on an instance that trapped.
    if (!state.trapped) {
      try {
        state.instance.exports.exact_close(state.app);
      } catch {
        // A trap while closing stays inside the library.
      }
    }
// @worker close
    state.live = false;
    state.kept.clear();
    state.keptBytes = 0;
    for (const call of state.calls.values()) {
      call.reject?.(new LibraryFailure(call.wrote ? 'unknown' : 'unavailable', why));
    }
    state.calls.clear();
  }

  function closeSession(why) {
    closed = true;
    scheduled = null;
    closeChannel();
    if (typeof document !== 'undefined' && typeof document.removeEventListener === 'function') {
      document.removeEventListener('visibilitychange', onVisibilityChange);
    }
    if (
      typeof window !== 'undefined'
      && typeof document !== 'undefined'
      && typeof window.removeEventListener === 'function'
    ) {
      window.removeEventListener('pagehide', onPageHide);
    }
    const droppedIds = new Set();
    for (const message of inbox) {
      if (message.type === 'drop') droppedIds.add(message.id);
    }
    if (opening !== null) {
      for (const id of droppedIds) {
        const call = opening.calls.get(id);
        if (call) {
          call.resolve = null;
          call.reject = null;
        }
      }
    }
    closeOpening(why);
    while (inbox.length > 0) {
      const message = inbox.shift();
      if (message.type === 'ask' && !droppedIds.has(message.id)) {
        message.reject(new LibraryFailure('unavailable', why));
      }
    }
  }

  function ensureDirectInstance() {
    if (directInstance !== null) return directInstance;
    const inert = { exact: { wake() {}, read() { return 1; } } };
    const instance = instantiateModule(module, inert);
    instance.exports.exact_library();
    directInstance = instance;
    return directInstance;
  }

  return {
    exports: libraryExports,

    offers(taken) {
      for (const want of taken) {
        const found = libraryExports.some(
          (entry) => entry.function === Boolean(want.function)
            && entry.name === want.name
            && entry.digest === want.digest,
        );
        if (!found) {
          throw new Error(`the library does not offer ${want.function ? 'function' : 'source'} ${want.name} (${want.digest})`);
        }
      }
    },

    function(name, digest) {
      const found = libraryExports.some(
        (entry) => entry.function && entry.name === name && entry.digest === digest,
      );
      if (!found) return null;
      const symbol = directSymbol(name);
      return (views = [], outSize = 0) => {
        const instance = ensureDirectInstance();
        const byteViews = views.map(asBytes);
        const outAligned = align8(outSize);
        let total = byteViews.length * VIEW_SIZE + outAligned;
        for (const v of byteViews) total += align8(v.byteLength);

        let base;
        try {
          base = reserve(instance, total);
        } catch (err) {
          directInstance = null;
          throw new Error(`direct function ${name} trapped: ${err.message}`);
        }
        if (base === 0) throw new Error(`direct function ${name}: the library reserved no memory`);

        const memory = instance.exports.memory;
        const buf = memory.buffer;
        const dv = new DataView(buf);
        const mem = new Uint8Array(buf);
        const outPtr = base + byteViews.length * VIEW_SIZE;
        let dataPtr = outPtr + outAligned;
        const viewPtrs = new Array(byteViews.length);
        for (let i = 0; i < byteViews.length; i++) {
          const bytes = byteViews[i];
          const vPtr = base + i * VIEW_SIZE;
          viewPtrs[i] = vPtr;
          if (bytes.byteLength > 0) mem.set(bytes, dataPtr);
          dv.setBigUint64(vPtr, 1n, true);
          dv.setUint32(vPtr + 8, dataPtr, true);
          dv.setUint32(vPtr + 12, bytes.byteLength, true);
          dataPtr += align8(bytes.byteLength);
        }
        if (outSize > 0) mem.fill(0, outPtr, outPtr + outSize);

        let code;
        try {
          code = outSize > 0
            ? instance.exports[symbol](...viewPtrs, outPtr)
            : instance.exports[symbol](...viewPtrs);
        } catch (err) {
          directInstance = null;
          throw new Error(`direct function ${name} trapped: ${err.message}`);
        }
        if (code !== 0) {
          throw new Error(`direct function ${name} failed with code ${code}`);
        }
        if (outSize === 0) return new Uint8Array(0);
        // Re-read memory.buffer after the call in case memory grew.
        const outBuf = memory.buffer;
        if (outPtr + outSize > outBuf.byteLength) {
          throw new Error(`direct function ${name}: output outside memory`);
        }
        return new Uint8Array(outBuf, outPtr, outSize).slice();
      };
    },

    ask(source, args, tables = [], options = undefined) {
      const id = nextCallId++;
      const argsBytes = asBytes(args);
      const tableBytes = tables.map(asBytes);
      const allowStream = options?.stream !== false;
      let resolve, reject;
      const promise = new Promise((res, rej) => {
        resolve = res;
        reject = rej;
      });
      promise.id = id;
      if (closed) {
        reject(new LibraryFailure('unavailable', 'the session closed'));
        return promise;
      }
      inbox.push({
        type: 'ask',
        id,
        source: String(source),
        allowStream,
        args: argsBytes,
        tables: tableBytes,
        resolve,
        reject,
      });
      scheduleMicrotask();
      return promise;
    },

    drop(id) {
      if (closed) return;
      inbox.push({ type: 'drop', id });
      scheduleMicrotask();
    },

    pushLife(kind, taskId = 0) {
      replies.pushLife(kind, taskId);
    },

    close() {
      if (closed) return;
      if (flushing) {
        closed = true;
        return;
      }
      closeSession('the session closed');
    },
  };
}
