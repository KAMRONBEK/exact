import vm from 'node:vm';

const clone = value => structuredClone(value);
const error = name => Object.assign(new Error(name), {name});
const target = () => {
  const listeners = new Map();
  return {
    addEventListener(type, fn) { const list = listeners.get(type) ?? new Set(); list.add(fn); listeners.set(type, list); },
    removeEventListener(type, fn) { listeners.get(type)?.delete(fn); },
    dispatch(type) { for (const fn of listeners.get(type) ?? []) fn({type}); },
  };
};

export class World {
  constructor(seed, source) {
    this.seed = seed; this.random = seed || 1; this.source = source;
    this.now = 1_000_000; this.serial = 0; this.queue = []; this.trace = [];
    this.tabs = []; this.locks = new Map(); this.channels = new Set();
    this.database = {version: 0, stores: new Map(), connections: new Set(), transactions: [], blocked: new Map()};
    this.presses = new Map(); this.orders = new Map(); this.fates = new Map(); this.calls = [];
    this.failures = new Map(); this.full = false; this.silent = false; this.network = 'random';
  }
  get available() {
    return !this.database.blocked.size && !this.database.transactions.some(tx => tx.active && tx.tab.paused);
  }
  below(n) {
    let x = this.random; x ^= x << 13; x ^= x >>> 17; x ^= x << 5;
    this.random = x >>> 0; return this.random % n;
  }
  note(text) { this.trace.push(`${this.now - 1_000_000} ${text}`); }
  bad(statement, detail, id) {
    const key = `${statement}: ${detail}`;
    if (this.failures.has(key)) return;
    let trace = this.trace;
    if (id) {
      const short = id.slice(-6);
      trace = trace.filter((line, i, lines) => line.includes(short) || lines[i - 1]?.includes(short) || lines[i + 1]?.includes(short));
    }
    if (trace.length > 13) {
      const critical = trace.filter(line => /cancel |lock stolen |launch failed |hidden steal /.test(line) && (!id || line.includes(id.slice(-6))));
      trace = [...new Set([...trace.slice(0, 3), ...critical.filter(s => s.includes('cancel ')).slice(-1), ...critical.filter(s => !s.includes('cancel ')).slice(-2), ...trace.slice(-7)])].sort((a, b) => parseInt(a) - parseInt(b));
    }
    trace.push(`${this.now - 1_000_000} checkpoint network=${this.network} full=${this.full} silent=${this.silent} recovered=${this.recovered} tabs=${this.tabs.filter(t => !t.dead).map(t => `${t.id}:${t.owner}:${t.paused ? 'paused' : t.visible ? 'visible' : 'hidden'}`).join(',')}`);
    this.failures.set(key, `seed=${this.seed} ${key}\n${trace.join('\n')}`);
  }
  later(delay, tab, fn) {
    const event = {at: this.now + Math.max(1, delay), serial: ++this.serial, tab, fn};
    this.queue.push(event); return event;
  }
  async pump(ms = 100) {
    await new Promise(resolve => setImmediate(resolve));
    this.check();
    const until = this.now + ms;
    for (let count = 0; count < 20000; count++) {
      this.queue.sort((a, b) => a.at - b.at || a.serial - b.serial);
      const index = this.queue.findIndex(e => !e.cancelled && !e.tab?.dead && !e.tab?.paused && !(e.storage && (this.silent === true || this.silent === e.storage)) && e.at <= until);
      if (index < 0) { this.now = until; this.check(); return; }
      const [event] = this.queue.splice(index, 1);
      this.now = Math.max(this.now, event.at);
      event.fn();
      await new Promise(resolve => setImmediate(resolve));
      this.check();
    }
    throw Error(`event budget seed=${this.seed}\n${this.trace.slice(-14).join('\n')}`);
  }
  idb(tab) {
    const world = this, state = this.database;
    const storageTask = (delay, fn, kind = 'transaction') => { const event = world.later(delay, tab, fn); event.storage = kind; };
    const connect = () => {
      const db = {version: state.version, closed: false, transactions: new Set(),
        objectStoreNames: {contains: name => state.stores.has(name)},
        createObjectStore(name, options = {}) { state.stores.set(name, {options, rows: new Map()}); },
        close() {
          db.closed = true; state.connections.delete(db);
          if (!state.connections.size) {
            for (const {tab, attempt} of state.blocked.values()) world.later(1, tab, attempt).storage = 'open';
            state.blocked.clear();
          }
        },
        transaction(names, mode = 'readonly', options = {}) {
          if (db.closed) throw error('InvalidStateError');
          names = typeof names === 'string' ? [names] : [...names];
          if (names.some(n => !state.stores.has(n))) throw error('NotFoundError');
          const tx = {names, mode, options, durability: options.durability ?? 'default', tab, pending: [], writes: [], active: false, ended: false, copies: null,
            abort() {
              if (tx.ended) throw error('InvalidStateError');
              tx.ended = true; tx.error = error('AbortError'); world.aborted?.(tab, tx); finish(false);
            },
            objectStore(name) {
              const request = (kind, key, value) => {
                if (tx.ended) throw error('TransactionInactiveError');
                const req = {}; tx.pending.push({kind, key, value: clone(value), name, req});
                if (tx.active) run(); return req;
              };
              return {
                get: key => request('get', key), getAll: () => request('all'), getAllKeys: () => request('keys'),
                put(value, key) { return request('put', key ?? value[state.stores.get(name).options.keyPath], value); },
                delete: key => request('delete', key),
              };
            },
          };
          let scheduled = false;
          const finish = success => {
            db.transactions.delete(tx);
            state.transactions = state.transactions.filter(t => t !== tx);
            world.later(1, tab, () => success ? tx.oncomplete?.({target: tx}) : tx.onabort?.({target: tx}));
            startNext();
          };
          const run = () => {
            if (scheduled || tx.ended) return;
            scheduled = true;
            storageTask(1 + world.below(4), () => {
              scheduled = false;
              if (tx.ended) return;
              const task = tx.pending.shift();
              if (!task) {
                tx.ended = true;
                if (mode === 'readonly') world.read?.(tab, tx.copies);
                world.written?.(tab, tx.writes);
                if (mode === 'readwrite') for (const [name, rows] of tx.copies) {
                  world.committed?.(tab, name, state.stores.get(name).rows, rows);
                  state.stores.get(name).rows = rows;
                }
                finish(true); return;
              }
              const {kind, key, value, name, req} = task, rows = tx.copies.get(name);
              if (world.full && kind === 'put') {
                tx.error = req.error = error('QuotaExceededError');
                req.onerror?.({target: req, preventDefault() {}}); tx.abort(); return;
              }
              if (kind === 'get') req.result = clone(rows.get(key));
              const ordered = () => [...rows].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
              if (kind === 'all') req.result = clone(ordered().map(([, value]) => value));
              if (kind === 'keys') req.result = ordered().map(([key]) => key);
              if (kind === 'put') { rows.set(key, value); req.result = key; tx.writes.push(task); }
              if (kind === 'delete') { tx.writes.push({...task, value: rows.get(key)}); rows.delete(key); }
              req.onsuccess?.({target: req}); run();
            });
          };
          const startNext = () => {
            const next = state.transactions[0];
            if (!next || next.active) return;
            next.active = true;
            next.copies = new Map(next.names.map(n => [n, clone(state.stores.get(n).rows)]));
            next.run();
          };
          tx.run = run; db.transactions.add(tx); state.transactions.push(tx); startNext();
          return tx;
        },
      };
      state.connections.add(db); tab.dbs.add(db); return db;
    };
    return {open(name, version) {
      const req = {};
      const attempt = () => {
        const next = version ?? (state.version || 1);
        if (next < state.version) { req.error = error('VersionError'); req.onerror?.(); return; }
        if (next > state.version && state.connections.size) {
          if (!req.notified) {
            req.notified = true;
            for (const db of state.connections) world.later(1, world.tabs.find(t => t.dbs.has(db)), () => db.onversionchange?.({newVersion: next}));
            world.later(2, tab, () => { if (state.connections.size) req.onblocked?.(); });
          }
          state.blocked.set(req, {tab, attempt}); return;
        }
        const oldVersion = state.version; state.version = next;
        req.result = connect();
        if (oldVersion < next) req.onupgradeneeded?.({oldVersion, newVersion: next, target: req});
        world.later(1, tab, () => req.onsuccess?.({target: req}));
      };
      storageTask(1, attempt, 'open'); return req;
    }};
  }
  requestLock(tab, name, options, callback) {
    return new Promise((resolve, reject) => {
      const lease = {tab, owner: tab.owner, name, callback, resolve, reject, options, granted: false, ended: false};
      const abort = () => {
        if (lease.granted || lease.ended) return;
        lease.ended = true; this.later(1, tab, () => reject(error('AbortError')));
      };
      options.signal?.addEventListener('abort', abort, {once: true});
      if (options.signal?.aborted) { abort(); return; }
      const list = this.locks.get(name) ?? []; this.locks.set(name, list);
      if (options.steal) for (const old of list.filter(l => l.granted)) {
        list.splice(list.indexOf(old), 1);
        this.onSteal?.(old, lease);
        old.ended = true; this.later(this.revokeDelay ?? 1 + this.below(40), old.tab, () => {
          old.reject(error('AbortError'));
        });
      }
      if (options.steal) list.unshift(lease); else list.push(lease);
      this.grant(name);
    });
  }
  grant(name) {
    const list = this.locks.get(name);
    while (list?.[0]?.ended) list.shift();
    const lease = list?.[0];
    if (!lease || lease.granted) return;
    lease.granted = this.now;
    this.later(1, lease.tab, () => {
      if (lease.ended) return;
      this.note(`t${lease.tab.id} lock ${name}`);
      Promise.resolve(lease.callback({name, mode: 'exclusive'})).then(value => {
        lease.ended = true; lease.resolve(value); this.grant(name);
      }, reason => { lease.ended = true; lease.reject(reason); this.grant(name); });
    });
  }
  open(owner = 'a', visible = true) {
    const world = this, tab = {id: this.tabs.length, owner, visible, paused: false, dead: false, dbs: new Set(), view: [], reads: new Map()};
    this.tabs.push(tab); this.note(`t${tab.id} open owner=${owner} ${visible ? 'visible' : 'hidden'}`);
    const document = Object.assign(target(), {visibilityState: visible ? 'visible' : 'hidden'}), window = target();
    const dispatch = document.dispatch;
    document.dispatch = type => { window.dispatch(type); dispatch(type); };
    tab.document = document; tab.window = window;
    const globals = {...window, document, performance: {now: () => world.now}, TextEncoder, TextDecoder, AbortController, URL,
      Date: class extends Date { static now() { return world.now; } },
      Math: Object.assign(Object.create(Math), {random: () => world.below(1_000_000) / 1_000_000}),
      crypto: {getRandomValues(bytes) { for (let i = 0; i < bytes.length; i++) bytes[i] = world.below(256); return bytes; }},
      navigator: {onLine: true, locks: {request: (...args) => this.requestLock(tab, ...args)}},
      indexedDB: this.idb(tab),
      setTimeout: (fn, delay) => this.later(delay, tab, fn), clearTimeout: timer => { if (timer) timer.cancelled = true; },
      queueMicrotask: fn => queueMicrotask(() => { if (!tab.dead) fn(); }),
      BroadcastChannel: class {
        constructor(name) { this.name = name; this.tab = tab; this.closed = false; world.channels.add(this); }
        postMessage(data) {
          for (const channel of world.channels) if (channel !== this && channel.name === this.name) {
            const copy = clone(data), at = world.now;
            world.later(world.channelDelay ?? 1, channel.tab, () => { if (!channel.closed) { world.onMessage?.(channel.tab, tab, copy, at); channel.onmessage?.({data: copy}); } });
          }
        }
        close() { this.closed = true; world.channels.delete(this); }
      },
    };
    const context = vm.createContext(globals);
    new vm.Script(this.source + '\nglobalThis.Adapter = KeptAdapter; globalThis.newId = operationId;').runInContext(context);
    tab.newId = context.newId;
    tab.adapter = new context.Adapter({app: 'tabs', mutation: 'bought', owner,
      currentOwner: () => tab.owner,
      changed: operations => { tab.view = clone(operations); world.view?.(tab, tab.view); },
      tell: (record, outcome) => this.told(tab, clone(record), clone(outcome)),
      fetch: (request, controller, recordOwner) => this.fetch(tab, request, controller, recordOwner),
      validate(record, value) { if (value?.id !== record.id) throw error('ShapeError'); },
      failure: () => ({code: 'refused', message: 'Refused', reason: ''}),
    });
    return tab;
  }
  end(tab, graceful = false) {
    this.note(`t${tab.id} ${graceful ? 'close' : 'crash'}`);
    this.onEnd?.(tab);
    if (graceful && !tab.paused) tab.adapter.close();
    tab.dead = true;
    for (const db of tab.dbs) { for (const tx of db.transactions) if (!tx.ended) tx.abort(); db.close(); }
    for (const channel of this.channels) if (channel.tab === tab) channel.close();
    for (const [name, list] of this.locks) {
      for (const lease of list) if (lease.tab === tab) lease.ended = true;
      this.grant(name);
    }
  }
  show(tab, visible) {
    tab.visible = visible; tab.document.visibilityState = visible ? 'visible' : 'hidden';
    this.note(`t${tab.id} ${visible ? 'show' : 'hide'}`);
    this.later(1, tab, () => tab.document.dispatch('visibilitychange'));
  }
  storage(kind) {
    this.note(`store ${kind}`);
    if (kind === 'abort') { const tx = this.database.transactions[0]; if (tx && !tx.ended) tx.abort(); }
    if (kind === 'close') for (const db of [...this.database.connections]) {
      for (const tx of db.transactions) if (!tx.ended) tx.abort();
      db.close(); this.later(1, this.tabs.find(t => t.dbs.has(db)), () => db.onclose?.());
    }
    if (kind === 'upgrade') {
      const admin = {dbs: new Set()}, req = this.idb(admin).open('exact-kept:tabs', this.database.version + 1);
      req.onsuccess = () => req.result.close();
    }
  }
  fetch(tab, request, controller, owner) {
    const {id, closing} = JSON.parse(request.body), press = this.presses.get(id);
    this.note(`t${tab.id} ${closing ? 'close-call' : 'request'} ${id.slice(-6)} owner=${owner}`);
    const call = {tab, id, closing, owner, controller, ends: 0}; this.calls.push(call);
    this.onCall?.(call, press, request);
    const mode = this.network === 'good' ? 0 : Number.isInteger(this.network) ? this.network : this.below(8);
    return new Promise((resolve, reject) => {
      let settled = false;
      const deliver = (status, value, cut = false) => {
        if (settled) return;
        settled = true; call.ends++;
        this.later(1, tab, () => {
          if (status === 0) reject(error('NetworkError'));
          else resolve({status, text: async () => { if (cut) throw error('Cut'); return JSON.stringify(value); }});
        });
      };
      controller.signal.addEventListener('abort', () => {
        call.aborted = true; this.note(`t${tab.id} abort ${id.slice(-6)}`); this.onAbort?.(call); deliver(0);
      }, {once: true});
      this.later(mode === 1 ? 5000 : 2 + this.below(20), null, () => {
        if (mode === 2 || this.network === 'off') { deliver(0); return; }
        if (mode === 3) { deliver(503); return; }
        let fate = this.fates.get(id);
        if (owner !== press?.owner || request.headers.Authorization !== `Bearer ${owner}`) { deliver(401); return; }
        if (fate && fate.state !== 'working' && this.now >= Math.max(fate.at, press.record.since) + 400000) { this.fates.delete(id); fate = undefined; }
        if (fate && fate.owner !== owner || !fate && this.now >= press.record.close_until) { deliver(409); return; }
        if (!fate) {
          fate = {owner, at: this.now, state: closing ? 'closed' : mode === 4 ? 'refused' : 'working'};
          this.fates.set(id, fate);
          if (fate.state === 'working') this.later(mode === 5 ? 1500 : 1, null, () => {
            fate.state = 'done'; fate.at = this.now; fate.answer = {id}; this.orders.set(id, (this.orders.get(id) ?? 0) + (this.serverCopies ?? 1));
            this.note(`server ${id.slice(-6)} order`);
          });
        }
        this.later(2, null, () => {
          this.note(`server ${id.slice(-6)} ${fate.state}${mode === 6 ? ' answer-lost' : ''}`);
          if (mode === 6) deliver(0);
          else if (fate.state === 'working') deliver(409);
          else if (closing) deliver(200, fate.state === 'done' ? fate.answer : null, mode === 7);
          else if (fate.state === 'done') deliver(200, fate.answer, mode === 7);
          else deliver(422);
        });
      });
    });
  }
}
