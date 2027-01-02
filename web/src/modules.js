// Session-scoped native-module host for `exact-static-web` (LLP 1241 D3, P9, P12).
// Supports both package modules (`implementation(ctx)`, `roster[tag].view`) and app-owned
// `modules/web/index.js` ABI-1 modules (`abi === 1`, `roster`, `create`, `setProps`, `destroy`, `later`).
// Loaded only by publications whose plan reaches a native package or app-owned native view; 0 B otherwise.
/*views{*/const NATIVE_EVENT_NAMES = ["press", "change", "hover", "focus", "blur", "key", "submit", "load", "message"];
// Invalid provider data never enters a turn. Say so without printing the data.
const dropped = (event, {message}) => console.error(`exact: dropped the view event ${event}: ${message}`);

/*}else{*//*}views*//*streams{*/const standardStreams = {};
/*}else{*//*}streams*//*local{*/
/*pinned*/

function mapFields(api, fields, value, encode) {
  return Object.fromEntries(Object.entries(fields).map(([name, type]) =>
    [name, convert(api, type, value?.[name], encode)]));
}

/*}else{*//*}local*//*typed{*/function convert(api, type, v, encode) {
  switch (type?.kind) {
    case "float": if (!Number.isFinite(v)) throw Error("expected number"); break;
    /*local{*/
    case "option": return v == null ? null : convert(api, type.inner, v, encode);
    case "named": return mapFields(api, api.types[type.name], v, encode);
    case "list":
      if (!Array.isArray(v) || (type.max_len != null && v.length > type.max_len)) throw Error("invalid list");
      return v.map(item => convert(api, type.item, item, encode));
    case "bool": if (typeof v !== "boolean") throw Error("expected boolean"); break;
    case "string": if (typeof v !== "string") throw Error("expected string"); break;
    case "int": if (!Number.isSafeInteger(v)) throw Error("expected integer"); break;
    case "bytes":
      if (!encode) return Uint8Array.from(atob(v), c => c.charCodeAt(0));
      if (!(v instanceof Uint8Array)) throw Error("expected Uint8Array");
      let text = "";
      for (let i = 0; i < v.length; i += 16384) text += String.fromCharCode(...v.subarray(i, i + 16384));
      return btoa(text);
    /*}else{*//*}local*/
  }
  return v;
}

// An idle push source may release its listener only in return(). Give
// retirement its own way to finish next(), even before the first sample.
async function* liveValues(stream, signal) {
  const source = stream[Symbol.asyncIterator]();
  let finish, completed = false;
  const cancel = () => finish?.({done:true});
  signal.addEventListener("abort", cancel, {once:true});
  try {
    while (!signal.aborted) {
      const stop = new Promise(resolve => { finish = resolve; });
      const next = await Promise.race([source.next(), stop]);
      if (signal.aborted) return;
      if (next.done) { completed = true; return; }
      yield next.value;
    }
  } finally {
    signal.removeEventListener("abort", cancel);
    if (!completed) await source.return?.();
  }
}

// Hold one sample until the next frame. Keep at most one read outstanding
// across the frame and yield to the browser even for an always-ready iterator.
async function* latestValues(stream, clock, signal) {
  const reader = stream[Symbol.asyncIterator]();
  let frame, late, wake, pending, done = false;
  const cancel = () => {
    if (frame != null) clock.cancelAnimationFrame(frame);
    clock.clearTimeout(late);
    frame = null;
    wake?.(null);
  };
  signal.addEventListener("abort", cancel, {once:true});
  try {
    while (!signal.aborted) {
      const step = await (pending ?? reader.next());
      if (step.done || signal.aborted) { done = step.done; return; }
      let latest = step.value;
      const tick = new Promise(resolve => {
        wake = resolve;
        frame = clock.requestAnimationFrame(cancel);
        // A hidden page has no frames.
        late = clock.setTimeout(cancel, 100);
      });
      for (let reads = 0; reads < 64 && !signal.aborted; reads++) {
        pending = reader.next();
        const next = await Promise.race([pending, tick]);
        if (!next) break;
        pending = null;
        if (next.done) { done = true; break; }
        latest = next.value;
      }
      if (!done) await tick;
      if (!signal.aborted) yield latest;
      if (done) return;
    }
  } finally {
    cancel();
    signal.removeEventListener("abort", cancel);
    if (!done) await reader.return?.();
  }
}

/*}else{*//*}typed*/
/*views{*/function viewProps(mod, name, raw) {
  /*local{*/
  const api = mod?.__exact, schema = api?.props[name];
  if (!schema) return raw;
  const props = {};
  for (const [key, field] of Object.entries(schema)) {
    if (!Object.hasOwn(raw, key)) continue;
    const ty = field.kind === "option" ? field.inner : field;
    const value = ["string", "bytes"].includes(ty.kind) ? raw[key] : JSON.parse(raw[key]);
    props[key] = convert(api, field, value, false);
  }
  return props;
  /*}else{*/return raw;/*}local*/
}

/*}else{*//*}views*/export function modules(rows = {}, bound = {}, views = {}, events = {}, options = {}) {
  /*write-queue{*/let queueOwner;
  /*}else{*//*}write-queue*/let mountRoot = null, destroyed = false, callQueue = Promise.resolve();
  const instances = new Map(), loading = new Map();
  /*targets{*/const mountedViews = new Map();
  /*}else{*//*}targets*//*typed{*/
  const calls = new Set();
  /*local{*/let presenting = false, idle;/*}else{*//*}local*/
  /*}else{*//*}typed*/
  const configs = options.configs ?? {}, grants = options.grants ?? "";
  const onEvent = typeof options.onEvent === "function" ? options.onEvent : () => {};

  function defineTag(tag) {
    /*embedded{*/const {customElements, HTMLElement} = mountRoot?.ownerDocument?.defaultView ?? globalThis;
    /*}else{*//*}embedded*/if (typeof customElements === "object" && typeof HTMLElement === "function" && tag.includes("-") && !customElements.get(tag)) {
      try { customElements.define(tag, class extends HTMLElement {}); } catch {}
    }
  }

  /*crop{*/const crops = new Map();
  /*}else{*//*}crop*//*files{*/
  const files = new Map();
  function temporaryFile(blob) {
    const path = `app:/tmp/${Math.random().toString(36).slice(2)}`;
    files.set(path, blob);/*clips{*/
    // An `app:` path means nothing to a browser, so the page keeps an address for its players.
    (mountRoot._picked ??= new Map()).set(path, URL.createObjectURL(blob));/*}else{*//*}clips*/
    return path;
  }
  function fileContext(extension, api) {
    if (extension === "media") return {temporaryFile};
    /*local{*/
    if (extension.startsWith("local/")) {
      // Preflight checked app:/tmp for each operation this provider declared.
      const access = new Set(api.grants.map(g => g.name));
      function lookup(path, capability) {
        if (!access.has(capability)) throw Object.assign(Error("File access denied"), {code: "EACCES"});
        const file = files.get(path);
        if (!file) throw Object.assign(Error("File not found"), {code: "ENOENT"});
        return file;
      }
      const fs = {
        async readFile(path) {
          return lookup(path, "fs.read").arrayBuffer();
        },
        async rm(path) {
          lookup(path, "fs.write");
          files.delete(path);/*clips{*/
          URL.revokeObjectURL(mountRoot._picked?.get(path));
          mountRoot._picked?.delete(path);/*}else{*//*}clips*/
        },
      };
      return {storage: {fs}};
    }
    /*}else{*//*}local*/
    return {};
  }

  /*}else{*//*}files*/function contextFor(extension, api) {
    /*embedded{*/const document = mountRoot?.ownerDocument ?? globalThis.document;
    /*}else{*//*}embedded*/return {
      /*crop{*/...(extension === "vision" && {
        photo: id => instances.get("photos")?.impl.photo(id),
        crops,
        sources: () => bound.app && (options.pageSources ?? mounted.dataSources)(),
      }),
      /*}else{*//*}crop*//*files{*/...fileContext(extension, api),
      /*}else{*//*}files*/config: configs[extension] ?? {},
      grants: api ? grants.split("\n").filter(g => api.grants.some(s => s.name === g.split(/\s+/)[0])).join("\n") : grants,
      foreground: () => typeof document !== "object" || document.visibilityState !== "hidden",
      now: () => (typeof performance === "object" && typeof performance.now === "function" ? performance.now() : Date.now()),
      nowMs: () => Date.now(),
      get root() { return mountRoot; },
      emit: (name, args) => {
        if (destroyed) return;
        const key = `${extension}.${name}`;
        const list = Array.isArray(args) ? args : args === undefined ? [] : [args];
        onEvent(key, list);
        if (typeof events[key] === "function") events[key](...list);
      },
    };
  }

  async function ensure(extension) {
    if (destroyed) return null;
    /*login{*/const login = extension === "app" && options.login?.();
    /*}else{*//*}login*/if (instances.has(extension)) return instances.get(extension);
    if (loading.has(extension)) return loading.get(extension);
    const loader = bound[extension];
    if (typeof loader !== "function") throw new Error(`module-unimplemented: ${extension} has no web implementation`);
    const pending = (async () => {
      let mod;
      for (let attempt = 0; attempt < 3; attempt++) {
        /*login{*/if (login) login.signal.throwIfAborted();
        /*}else{*//*}login*/try { mod = await loader(); break; }
        catch (err) {
          if (destroyed || attempt === 2) throw err;
          await new Promise((r) => setTimeout(r, 10 * (attempt + 1)));
        }
      }
      if (destroyed) return null;
      /*crop-app{*/if (extension === "app" && bound.vision && mod.create) {
        const build = mod.create;
        const create = env => build({...env, temporary: path => crops.get(path)});
        mod = options.login || options.pageSources ? {create} : await create({});
      }
      /*}else{*//*}crop-app*//*login{*/if (login) {
        login.signal.throwIfAborted();
        mod = await mod.create(login);
        login.signal.throwIfAborted();/*named{*/
        // A source named implementation, destroy or dispose is an ordinary call.
        const entry = {impl: mod, named: true};
        instances.set(extension, entry);
        return entry;/*}else{*//*}named*/
      }
      /*}else{*//*}login*/if (mod?.roster && typeof mod.roster === "object") {
        for (const tag of Object.keys(mod.roster)) defineTag(tag);
      }
      const impl = typeof mod?.implementation === "function" ? mod.implementation(contextFor(extension, mod.__exact)) : mod;
      const entry = { mod, impl };
      instances.set(extension, entry);
      return entry;
    })();
    loading.set(extension, pending);
    /*login{*/if (login) login.signal.addEventListener("abort", () => {
      loading.delete(extension);
      const {impl, named} = instances.get(extension) ?? {};
      instances.delete(extension);
      if (named) return;
      try { impl?.destroy?.(); } catch {}
      try { impl?.dispose?.(); } catch {}
    }, {once:true});
    /*}else{*//*}login*/try { return await pending; } finally { /*login{*/if (loading.get(extension) === pending) /*}else{*//*}login*/loading.delete(extension); }
  }

  function prime() {
    for (const extension of Object.keys(bound)) {
      /*login{*/if (extension === "app" && options.login) continue;
      /*}else{*//*}login*//*actor{*/if (extension === "app") continue;
      /*}else{*//*}actor*/if (!extension.startsWith("local/") && !instances.has(extension) && !loading.has(extension)) void ensure(extension).catch(() => {});
    }
  }
  function mounted(root) {
    mountRoot = root ?? null; prime();/*local{*/
    // A page can go offline before it first shows or calls one of the app's own modules.
    function preload() {
      idle = null;
      Object.keys(bound).forEach(async id => {
        if (id.startsWith("local/")) try { await bound[id](); } catch {}
      });
    }
    idle = globalThis.requestIdleCallback?.(preload, {timeout: 2000}) ?? setTimeout(preload);/*}else{*//*}local*/
  }
  mounted.dataSources = async () => (await ensure("app")).impl;
  mounted.call = (extension, op, args = [], signal, command, sample) => {
    /*typed{*/
    if (extension.startsWith("local/")/*streams{*/ || standardStreams[extension]?.streams[op]/*}else{*//*}streams*/) {
      if (destroyed || signal?.aborted) return Promise.reject(Error("module-cancelled"));
      const lease = new AbortController(), cancel = () => lease.abort();
      calls.add(lease);
      signal?.addEventListener("abort", cancel, {once:true});
      const cancelled = new Promise((_, reject) => {
        lease.signal.addEventListener("abort", () => reject(Error("module-cancelled")), {once:true});
      });
      /*script-streams{*/if (op.startsWith("@stream ")) {
        const close = () => {
          signal?.removeEventListener("abort", cancel);
          calls.delete(lease);
          lease.abort();
        };
        const opening = localCall(extension, op.slice(8), args[0], lease.signal, command, {close});
        return Promise.race([opening, cancelled]).catch(error => { close(); throw error; });
      }
      /*}else{*//*}script-streams*/const result = localCall(extension, op, args[0], lease.signal, command, sample);
      return Promise.race([result, cancelled]).finally(() => {
        signal?.removeEventListener("abort", cancel);
        calls.delete(lease);
      });
    }
    /*}else{*//*}typed*//*login{*/const login = options.login?.();/*}else{*//*}login*//*write-queue{*/
    // Each login owns its queue and its temporary pictures.
    if (login && login.signal !== queueOwner) {
      login.signal.addEventListener("abort", () => {
        instances.get("clipboard")?.impl.destroy();
        instances.delete("clipboard");/*crop{*/
        for (const id of ["photos", "vision"]) {
          instances.get(id)?.impl.destroy();
          instances.delete(id);
        }/*}else{*//*}crop*/
      }, {once:true});
      queueOwner = login.signal;
      callQueue = Promise.resolve();
    }
    /*}else{*//*}write-queue*//*waits{*/
    // This call waits for a person. Other calls must not queue behind it.
    if (extension === "location") return ensure(extension).then(entry => {
      /*login{*/login?.signal.throwIfAborted();
      /*}else{*//*}login*/if (!entry || destroyed || signal?.aborted) throw Error("Cancelled");
      return entry.impl[op](args[0], signal);
    });
    /*}else{*//*}waits*/
    // Calls take turns. A cancelled call may never settle, so it gives up its turn at once.
    const turn = /*pastes{*/
      // Safari reads a picture only in the task of the press, so this call takes no turn.
      extension === "clipboard" && op === "readImage" ? Promise.resolve() : /*}else{*//*}pastes*/callQueue, run = turn.then(async () => {
      // app.ts can give up on this call while it is queued, or while its package loads.
      signal?.throwIfAborted();
      /*login{*/if (login) login.signal.throwIfAborted();
      /*}else{*//*}login*/const entry = await ensure(extension);
      /*login{*/if (login) login.signal.throwIfAborted();
      /*}else{*//*}login*/if (!entry || destroyed) throw new Error("module-destroyed");
      const fn = entry.impl?.[op];
      if (typeof fn !== "function") throw new Error(`module-operation-missing: ${extension}.${op}`);
      signal?.throwIfAborted();
      return signal ? fn(args[0], signal) : fn(...args);
    });
    /*reads{*/
    // The browser can ask the person before it reads the clipboard. Later calls must not wait for that.
    if (extension === "clipboard" && op.startsWith("read")) return run;
    /*}else{*//*}reads*/callQueue = turn.then(() => signal ? signal.aborted || Promise.race([run, new Promise(done => signal.addEventListener("abort", done, {once: true}))]) : run).catch(() => {});
    return run;
  };
  /*typed{*/
  async function localCall(extension, op, options = {}, signal, command, sample) {
    const doc = mountRoot?.ownerDocument;
    /*local{*/const activated = doc && !doc.hidden && doc.defaultView?.navigator?.userActivation?.isActive;
    let target;
    if (command) {
      const matches = [...mountedViews].filter(([node, s]) => node.isConnected &&
        s.tag === command.tag && JSON.parse(s.propsJson)["@exact:id"] === options.target);
      if (matches.length !== 1) throw Error("missing or ambiguous view command target"/*answers{*/, {cause: "targetGone"}/*}else{*//*}answers*/);
      target = [...matches[0], matches[0][1].revision];
    }
    /*}else{*//*}local*/const entry = await ensure(extension);
    if (!entry || destroyed || signal?.aborted) throw Error("module-cancelled");
    /*local{*/if (target) {
      const [node, s, revision] = target;
      if (revision !== s.revision || !s.ready || s.destroyed || mountedViews.get(node) !== s || !node.isConnected ||
          node.closest("[inert],[hidden],[aria-hidden=true]") || !node.getClientRects().length)
        throw Error("view command target retired or hidden"/*answers{*/, {cause: "targetGone"}/*}else{*//*}answers*/);
      const {target: _, ...args} = options;
      const schema = s.mod.__exact.commands?.[s.viewName]?.[command.command];
      if (!schema) throw Error("unknown view command");
      /*answers{*/if (Array.isArray(schema)) {
        const answer = await s.instance.command(command.command, mapFields(s.mod.__exact, schema[0], args, false));
        // The view can go away while its command waits. Another one may stand in its place.
        if (s.destroyed || mountedViews.get(node) !== s) throw Error("view command target retired", {cause: "targetGone"});
        return convert(s.mod.__exact, schema[1], answer, true);
      }
      /*}else{*//*}answers*/return s.instance.command(command.command, mapFields(s.mod.__exact, schema, args, false));
    }
    /*}else{*//*}local*/const {impl, mod} = entry, api = mod.__exact/*streams{*/ ?? standardStreams[extension]/*}else{*//*}streams*/;
    const fn = impl?.[op];
    if (Object.hasOwn(api.streams, op)) {
      if (!sample) throw Error("stream needs a resource");
      const [type, delivery/*local{*/, fields/*}else{*//*}local*/] = api.streams[op], context = Object.freeze({signal/*keyed{*/, ...(mod.__exact ? {} : {options})/*}else{*//*}keyed*/});
      const stream = liveValues(/*local{*/fields ? fn.call(impl, mapFields(api, fields, options, false), context) : /*}else{*//*}local*/fn.call(impl, context), signal);
      const values = delivery.kind === "latest-value" ? latestValues(stream, doc?.defaultView ?? globalThis, signal) : stream;
      /*script-streams{*/if (sample.close) {
        // While the script is between reads, abort must still release a suspended provider.
        const reader = values[Symbol.asyncIterator]();
        let closing;
        const close = () => {
          if (!closing) {
            signal.removeEventListener("abort", retire);
            sample.close();
            closing = reader.return();
          }
          return closing;
        };
        const retire = () => { close().catch(() => {}); };
        signal.addEventListener("abort", retire, {once:true});
        return (async function* () {
          try {
            for (;;) {
              if (signal.aborted) throw Error("module-cancelled");
              const step = await reader.next();
              if (signal.aborted) throw Error("module-cancelled");
              if (step.done) return;
              yield convert(api, type, step.value, true);
            }
          } finally {
            await close();
          }
        })();
      }
      /*}else{*//*}script-streams*/let seen = false, last;
      // Ordered sources are backpressured by the synchronous commit.
      for await (const value of values) {
        if (destroyed || signal?.aborted) throw Error("module-cancelled");
        /*keyed{*/// This stream goes on after a failure, for the next file of its player.
        if (value instanceof Error) { sample(value); continue; }
        /*}else{*//*}keyed*/last = convert(api, type, value, true);
        sample(last);
        if (destroyed || signal?.aborted) throw Error("module-cancelled");
        seen = true;
      }
      if (!seen) throw Error("empty stream");
      return last;
    }
    /*local{*/const decl = api.ops[op];
    if (Object.hasOwn(api.values, op)) {
      const value = typeof fn === "function" ? await fn.call(impl) : fn;
      return convert(api, api.values[op], value, true);
    }
    if (!decl || typeof fn !== "function") throw Error("missing operation " + op);
    const present = decl[2];
    if (present) {
      if (!activated || doc.hidden || !doc.defaultView?.navigator?.userActivation?.isActive)
        throw Error("user activation required");
      if (presenting) throw Error("presenter busy");
      presenting = true;
    }
    try {
      const context = Object.freeze(present ? {signal, document: doc} : {signal});
      const answer = await fn.call(impl, mapFields(api, decl[0], options, false), context);
      if (destroyed || signal.aborted) throw Error("module-cancelled");
      return convert(api, decl[1], answer, true);
    } finally {
      // The underlying platform call can outlive its recipient. Reserve
      // its slot until the original completion, even after cancellation.
      if (present) presenting = false;
    }
    /*}else{*//*}local*/
  }
  /*}else{*//*}typed*/
  mounted.command = (extension, op, args = []) => mounted.call(extension, op, args);
  mounted.later = (request) => mounted.call("app", "later", [request]);

  /*views{*/function normalizeProps(props) {
    if (typeof props === "string") {
      try { return { json: props, obj: JSON.parse(props) }; }
      catch { return { json: "{}", obj: {} }; }
    }
    const obj = props && typeof props === "object" ? props : {};
    return { json: JSON.stringify(obj), obj };
  }

  let nonce = 0;
  const fallbacks = new Map();
  function clearFallback(node) {
    const retry = fallbacks.get(node);
    if (!retry) return;
    retry.onclick = null;
    retry.remove();
    fallbacks.delete(node);
  }
  function failedMount(node, state, error) {
    if (!state || mountedViews.get(node) !== state || state.destroyed || destroyed) return null;
    mounted.unmountView(node);
    (options.onError ?? console.error)(error);
    if (!node.isConnected || !node.ownerDocument) return null;
    const retry = node.ownerDocument.createElement("button");
    retry.textContent = "View unavailable. Retry";
    retry.onclick = () => {
      if (!destroyed && retry.parentNode === node && !mountedViews.has(node)) {
        retry.remove();
        void mounted.mountView(node, state.tag, state.propsJson, state.emit);
      }
    };
    fallbacks.set(node, retry);
    node.replaceChildren(retry);
    return null;
  }

  mounted.mountView = (node, tag, rawProps = {}, emitViewEvent = () => {}) => {
    clearFallback(node);
    const pending = mount(node, tag, rawProps, emitViewEvent);
    const state = mountedViews.get(node);
    return pending.catch(error => failedMount(node, state, error));
  };
  // A view reports on its own, so another page over it does not stop the report. An `inert` that the
  // app wrote does. The live patch keeps a cover in `row.inert` and the app's own in `row.attrs`.
  function silenced(node, name) {
    if (!/^(load$|message$|exact:event:)/.test(name)) return node.closest("[inert],[hidden],[aria-hidden=true]");
    for (let at = node; at; at = /*modal{*/at.matches?.("dialog:modal") ? null : /*}else{*//*}modal*/at.parentElement) {
      const row = at._row;
      if (at.inert && (row ? row.attrs?.inert === "" : at.dataset?.routePane !== "")) return true;
    }
    return false;
  }
  async function mount(node, tag, rawProps, emitViewEvent) {
    if (destroyed) return null;
    const spec = views[tag];
    if (!spec) return null;
    const extension = Array.isArray(spec) ? spec[0] : spec.extension;
    const viewName = Array.isArray(spec) ? (spec[1] ?? tag) : (spec.view ?? tag);
    const { json: propsJson, obj: propsObj } = normalizeProps(rawProps);
    const existing = mountedViews.get(node);
    if (existing && existing.tag === tag) {
      existing.emit = emitViewEvent;
      if (existing.propsJson === propsJson) return existing.instance;
      existing.propsJson = propsJson;
      existing.revision++;
      if (existing.ready) {
        if (existing.abi === 1) existing.mod.setProps(existing.instance, propsJson);
        else existing.instance.setProps?.(viewProps(existing.mod, viewName, propsObj));
      }
      return existing.instance;
    }
    if (existing) mounted.unmountView(node);
    const mine = ++nonce;
    const state = {
      tag,
      viewName,
      revision: 0,
      nonce: mine,
      propsJson,
      emit: emitViewEvent,
      ready: false,
      abi: 0,
      mod: null,
      instance: null,
      destroyed: false,
    };
    mountedViews.set(node, state);
    defineTag(tag);
    const entry = await ensure(extension);
    if (!entry || destroyed || state.destroyed || mountedViews.get(node) !== state) return null;
    const mod = entry.mod;
    const live = () => !destroyed && !state.destroyed && state.nonce === mine && mountedViews.get(node) === state && node.isConnected;
    const dispatchKind = (kind, payload) => {
      if (!live()) return;
      const name = typeof kind === "number" ? NATIVE_EVENT_NAMES[kind] : String(kind);
      if (!name) return;
      const value = payload === undefined ? null : payload;
      // A prop update keeps the mount, so its reports still arrive (LLP 1172.008.003).
      queueMicrotask(() => {
        if (!live() || silenced(node, name)) return;
        state.emit(name, value);
      });
    };
    const isAbi1 = mod?.abi === 1 && typeof mod.create === "function" && typeof mod.setProps === "function" && typeof mod.destroy === "function";
    if (isAbi1) {
      if (mod.roster && !Object.hasOwn(mod.roster, tag) && !Object.hasOwn(mod.roster, viewName)) {
        mountedViews.delete(node);
        return null;
      }
      const handle = mod.create(tag, node, state.propsJson, dispatchKind, () => {});
      if (!live()) {
        try { mod.destroy(handle); } catch {}
        return null;
      }
      state.abi = 1;
      state.mod = mod;
      state.instance = handle;
      state.ready = true;
      return handle;
    }
    const ViewCtor = mod?.roster?.[viewName]?.view ?? mod?.roster?.[tag]?.view;
    if (typeof ViewCtor !== "function") {
      if (mod?.__exact) throw Error("missing view provider " + viewName);
      mountedViews.delete(node);
      return null;
    }
    const namedEvents = Object.fromEntries(NATIVE_EVENT_NAMES.map((n, i) => [n, (p) => dispatchKind(i, p)]));
    namedEvents.emit = (name, ...args) => {
      /*finder{*/if (extension === "media") return dispatchKind("exact:event:" + name, args);
      /*}else{*//*}finder*//*local{*/
      if (extension.startsWith("local/")) {
        const type = mod.__exact.events[viewName]?.[name];
        try {
          if (!type) throw Error("module.contract does not declare it");
          const takes = type.kind === "unit" ? 0 : 1;
          if (args.length !== takes) throw Error(`it takes ${takes} arguments, not ${args.length}`);
          dispatchKind("exact:event:" + name, args.map(v => convert(mod.__exact, type, v, true)));
        } catch (error) { dropped(name, error); }
      }
      else /*}else{*//*}local*/if (NATIVE_EVENT_NAMES.includes(name)) dispatchKind(name, args.length <= 1 ? args[0] : args);
      else dispatchKind(8, JSON.stringify({ "exact:event": String(name), args }));
    };
    const instance = new ViewCtor({
      implementation: entry.impl,
      element: node,
      props: viewProps(mod,viewName,normalizeProps(state.propsJson).obj),
      events: namedEvents,
    });
    if (!live()) {
      try { instance.destroy?.(); } catch {}
      return null;
    }
    state.mod = mod;
    state.instance = instance;
    state.ready = true;
    return instance;
  }

  mounted.unmountView = (node) => {
    clearFallback(node);
    const prev = mountedViews.get(node);
    if (prev) {
      prev.destroyed = true;
      prev.nonce = 0;
      mountedViews.delete(node);
      if (prev.ready) {
        try {
          if (prev.abi === 1) prev.mod.destroy(prev.instance);
          else prev.instance?.destroy?.();
        } catch {}
      }
    }
    if (node?.children) {
      for (const child of node.children) mounted.unmountView(child);
    }
  };
  /*}else{*//*}views*/mounted.destroy = () => {
    if (destroyed) return;
    destroyed = true;/*local{*/
    if (idle != null) (globalThis.requestIdleCallback ? globalThis.cancelIdleCallback : clearTimeout)(idle);/*}else{*//*}local*/
    /*files{*//*clips{*/for (const path of files.keys()) URL.revokeObjectURL(mountRoot?._picked?.get(path));
    /*}else{*//*}clips*/files.clear();
    /*}else{*//*}files*//*typed{*/
    for (const lease of calls) lease.abort();
    calls.clear();
    /*}else{*//*}typed*/
    /*views{*/for (const node of [...mountedViews.keys()]) mounted.unmountView(node);
    mountedViews.clear();
    for (const node of fallbacks.keys()) clearFallback(node);
    /*}else{*//*}views*/for (const { impl/*named{*/, named/*}else{*//*}named*/ } of instances.values()) {/*named{*/
      if (named) continue;/*}else{*//*}named*/
      try { impl?.destroy?.(); } catch {}
      try { impl?.dispose?.(); } catch {}
    }
    instances.clear();
    loading.clear();
    mountRoot = null;
  };
  /*views{*/function decode(value, shape) {
    if (shape === null && value == null) return null;
    if (typeof shape === "string" && typeof value === shape && (shape !== "number" || Number.isFinite(value))) return value;
    switch (shape?.[0]) {
      case "enum": if (shape[1].includes(value)) return value; break;
      case "option": return value == null ? null : decode(value, shape[1]);
      case "list":
        if (Array.isArray(value) && (shape[2] == null || value.length <= shape[2])) return value.map(x => decode(x, shape[1]));
        break;
      case "record":
        if (value && typeof value === "object" && !Array.isArray(value)) return shape[1].map(([name,type]) => decode(Object.hasOwn(value,name) ? value[name] : undefined,type));
    }
    throw new Error("invalid module value");
  }
  mounted.decode = (args, shapes, event) => {
    if (!Array.isArray(args) || args.length !== shapes.length) return null;
    try { return shapes.map((shape,i) => decode(args[i], shape)); }
    catch (error) { dropped(event.slice("exact:event:".length), error); return null; }
  };
  /*}else{*//*}views*/mounted.rows = rows;
  mounted.views = views;
  mounted.ready = () => Promise.all([...loading.values()]);
  return mounted;
}
