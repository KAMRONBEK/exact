import {Machine, encode, decode} from './kept.js';

export function operationId(now) {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  let time = BigInt(now);
  for (let i = 5; i >= 0; i--, time >>= 8n) bytes[i] = Number(time & 255n);
  bytes[6] = bytes[6] & 15 | 112;
  bytes[8] = bytes[8] & 63 | 128;
  const hex = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}

function bounded(run, abort = () => {}) {
  return new Promise((resolve, reject) => {
    let ended = false;
    const finish = (error, value) => {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      error ? reject(error) : resolve(value);
    };
    const timer = setTimeout(() => { abort(); finish(Error('storage timeout')); }, 10000);
    try { run(value => finish(null, value), error => finish(error || Error('storage')), () => ended); }
    catch (error) { finish(error); }
  });
}
const unsettled = operations => operations.some(o => !o.record.seen || ['Send', 'Closing'].includes(o.record.phase));

export class KeptAdapter {
  constructor(config) {
    this.config = config;
    this.name = 'exact-kept:' + config.app;
    this.mutation = config.mutation ?? config.names[0];
    this.operations = [];
    this.tells = new Map();
    this.keepers = new Set();
    this.hide = () => { this.paused = true; for (const k of this.keepers) k.stop(); this.channel?.close(); this.channel = null; };
    this.show = () => {
      this.paused = false;
      this.connect();
      if (this.keeper) { this.keeper.following = false; this.keeper.wake(); }
      for (const k of this.keepers) if (k.retired && k.inputs/*servers{*/.filter(i => !i.failure)/*}else{*//*}servers*/.length) k.wake();
      this.tell();
    };
    this.visibility = () => {
      this.keeper?.publish();
      if (document.visibilityState === 'visible') this.show();
    };
    this.events = [
      ['pagehide', this.hide],
      ['pageshow', this.show],
      ['freeze', this.hide],
      ['resume', this.show],
      ['visibilitychange', this.visibility]
    ];
    for (const [type, run] of this.events) addEventListener(type, run, true);
    this.connect();
    this.setOwner(config.owner);
  }
  connect() {
    if (this.channel || this.closed) return;
    try {
      const channel = this.channel = new BroadcastChannel(this.name);
      channel.onmessage = ({data}) => { if (channel === this.channel) this.hear(data); };
    } catch {}
  }
  setOwner(owner) {
    if (this.turn) { this.turn.owner = owner; return; }
    if (owner === this.owner) return;
    const old = this.keeper;
    this.owner = owner;
    this.operations = [];
    this.config.changed([]);
    this.keeper = owner === null ? null : [...this.keepers].find(k => k.owner === owner);
    if (owner !== null) {
      if (!this.keeper) { this.keeper = new Keeper(this, owner); this.keepers.add(this.keeper); }
      if (this.keeper.ready) this.keeper.step({type: 'Owner', owner});
      else this.keeper.wake();
    }
    old?.retire();
    queueMicrotask(() => this.tell());
  }
  submit(input) {
    const owner = input.record?.owner ?? input.owner ?? this.owner;
    if (owner !== this.owner || !this.keeper) return;
    if (this.turn) { this.turn.inputs.push({...input, owner}); return; }
    if (input.type === 'Send' && !input.queue && [...this.tells.values()].some(t => t.record.owner === owner)) return;
    this.keeper.submit({...input, owner});
  }
  hear(data) {
    const k = this.keeper;
    if (!k || data.key !== k.key || this.paused) return;
    if (data.type === 'Hello') k.publish();
    if (data.type !== 'State' || data.fence < (k.fence ?? 0)) return;
    k.contact = performance.now();
    if (k.ready && data.fence > k.fence) k.recover();
    if (!k.ready) {
      this.operations = data.operations;
      this.config.changed(this.operations);
      // A failed read has its own short retry, and until it succeeds this tab refuses each send.
      if (!k.readFailed) {
        clearTimeout(k.retry);
        k.retry = setTimeout(()=>k.wake(),k.inputs.length ? 500 : 10000);
      }
      if (data.hidden && document.visibilityState === 'visible' && (data.untold || unsettled(data.operations))) k.acquire(true);
    }
  }
  publish(k, operations) {
    if (this.keeper !== k || this.paused) return;
    this.operations = operations;
    this.config.changed(operations);
    if (k.held) this.channel?.postMessage({type: 'State', key: k.key, fence: k.fence ?? 0, operations,
      hidden: document.visibilityState !== 'visible', untold: k.machine?.ops.some(o=>!o.record.seen)});
  }
  deliver(k, record, outcome, acknowledge = true) {
    if (k.retired && acknowledge) return;
    this.tells.set(record.id, {keeper: k, record, outcome, acknowledge});
    queueMicrotask(() => this.tell());
  }
  tell() {
    if (this.paused || this.closed || document.visibilityState !== 'visible') return;
    for (const [id, entry] of this.tells) {
      if (entry.running) continue;
      const {record, outcome, acknowledge} = entry;
      const keeper = acknowledge ? entry.keeper : this.keeper;
      if (!keeper || keeper !== this.keeper || record.owner !== this.owner) continue;
      const epoch = keeper.epoch, turn = {inputs: [], owner: this.owner};
      const alive = () => !this.closed && !this.paused && this.keeper === keeper && keeper.epoch === epoch && this.tells.get(id) === entry;
      const scope = {alive, enter: () => { const before = this.turn; this.turn = turn; return before; }, leave: before => { this.turn = before; }};
      entry.running = true;
      const before = scope.enter();
      let result = false;
      try { result = this.config.tell(record, outcome, scope); } catch {}
      scope.leave(before);
      Promise.resolve(result).then(ran => {
        if (!alive()) { if (this.tells.get(id) === entry) this.tells.delete(id); return; }
        this.turn = turn;
        if (ran !== false) {
          for (const input of turn.inputs) keeper.submit(input);
          if (acknowledge) keeper.step({type: 'Told', id});
        }
        this.turn = null;
        this.tells.delete(id);
        this.setOwner(turn.owner);
        keeper.settle();
        keeper.publish();
      });
    }
  }
  suspend() { this.hide(); }
  resume() { this.show(); }
  close() {
    this.closed = true;
    this.hide();
    this.tells.clear();
    for (const [type, run] of this.events) removeEventListener(type, run, true);
  }
}

class Keeper {
  constructor(page, owner) {
    this.page = page;
    this.owner = owner;
    this.key = JSON.stringify([page.mutation, owner]);
    this.inputs = [];
    this.calls = new Map();
    this.transactions = new Set();
    this.disk = new Map();
    this.epoch = 0;
  }
  stop(keepLock) {
    ++this.epoch;
    this.loading = this.taking = false;
    clearTimeout(this.timer);
    clearTimeout(this.retry);
    for (const controller of this.calls.values()) controller.abort();
    this.calls.clear();
    for (const tx of this.transactions) this.abort(tx);
    this.transactions.clear();
    this.db?.close(); this.db = null;
    if (!keepLock) {
      this.lock?.abort(); this.lock = null;
      this.release?.(); this.release = null;
    }
    this.machine = null;
    for (const [id, tell] of this.page.tells) if (tell.keeper === this && tell.acknowledge) this.page.tells.delete(id);
  }
  retire() {
    if (this.ready) this.batch();
    else if (this.inputs/*servers{*/.filter(i => !i.failure)/*}else{*//*}servers*/.length) this.wake();
    else this.finish();
  }
  finish() {
    // A refused send needs no storage, so it holds no lock while its owner is away.
    if (this.retired && !this.inputs/*servers{*/.filter(i => !i.failure)/*}else{*//*}servers*/.length && !this.calls.size && !this.transactions.size && !this.machine?.ops.some(o => o.work !== undefined || this.machine.canStore(o))) {
      this.stop();
      /*servers{*/if (!this.inputs.length)/*}else{*//*}servers*/ this.page.keepers.delete(this);
    }
  }
  recover() {
    this.following = true;
    this.stop();
    if (!this.closed && !this.page.paused) this.retry = setTimeout(() => this.wake(), 500 + Math.floor(Math.random() * 500));
  }
  async open() {
    if (this.db) return;
    const epoch = this.epoch;
    const open = version => bounded((done, fail, dead) => {
      const request = indexedDB.open(this.page.name, version);
      request.onupgradeneeded = () => { for (const name of ['records', 'fences']) if (!request.result.objectStoreNames.contains(name)) request.result.createObjectStore(name); };
      request.onsuccess = () => { if (dead()) request.result.close(); else done(request.result); };
      request.onerror = request.onblocked = () => fail(request.error);
    });
    let db = await open();
    if (db.version < 2 || !db.objectStoreNames.contains('fences')) { const version = Math.max(2, db.version + 1); db.close(); db = await open(version); }
    if (epoch !== this.epoch) { db.close(); throw Error('retired'); }
    db.onclose = db.onversionchange = () => { if (this.db === db) this.recover(); };
    this.db = db;
  }
  abort(tx) {
    try { tx.abort(); } catch { return false; }
    for (const input of this.inputs) if (input.taken === tx) input.taken = false;
    return true;
  }
  transaction(mode, run) {
    let tx;
    return bounded((done, fail) => {
      let result, failure;
      try { tx = this.db.transaction(['records', 'fences'], mode, {durability: 'strict'}); }
      catch (error) { this.failed(); throw error; }
      this.transactions.add(tx);
      const safe = fn => () => { try { fn(); } catch (error) { failure = error; tx.abort(); } };
      const end = () => this.transactions.delete(tx);
      tx.oncomplete = () => { end(); done(result?.()); };
      tx.onabort = () => { for (const input of this.inputs) if (input.taken === tx) input.taken = false; end(); fail(failure || tx.error); };
      if (tx.durability !== 'strict') { tx.abort(); return; }
      try { result = run(tx, safe); } catch (error) { failure = error; tx.abort(); }
    }, () => { if (!this.abort(tx)) this.recover(); });
  }
  read(launch) {
    return this.transaction(launch ? 'readwrite' : 'readonly', (tx, safe) => {
      const store = tx.objectStore('records'), keys = store.getAllKeys(), values = store.getAll(), number = tx.objectStore('fences').get(this.key);
      /*servers{*/if (launch && this.inputs.some(i => i.failure)) {
        const cleared = tx.objectStore('fences').get('forget:' + this.key);
        cleared.onsuccess = safe(() => {
          this.inputs = this.inputs.filter(i => !i.failure || !(i.fence < cleared.result));
        });
      }
      /*}else{*//*}servers*/let records;
      values.onsuccess = safe(() => {
        records = keys.result.flatMap((key, i) => {
          const text = values.result[i], r = decode(text);
          return r?.mutation === this.page.mutation && r.owner === this.owner ? [[key, text]] : [];
        });
        if (launch) {
          this.disk = new Map(records);
          for (const [key, text] of records) store.put(text, key);
        }
      });
      number.onsuccess = safe(() => { if (launch) tx.objectStore('fences').put((number.result ?? 0) + 1, this.key); });
      return () => ({records, fence: (number.result ?? 0) + (launch ? 1 : 0)});
    });
  }
  get ready() { return !!this.machine; }
  get held() { return !!this.release; }
  get retired() { return this.page.keeper !== this; }
  get closed() { return this.page.closed || !this.page.keepers.has(this); }
  async wake() {
    if (this.closed || this.page.paused || this.loading) return;
    if (!navigator.locks || !this.page.channel) { this.failed(); return; }
    if (this.ready) { this.step({type:'Time'}); return; }
    // Left waiting for the lock, it would show this owner nothing when they come back.
    if (this.retired && !this.inputs/*servers{*/.filter(i => !i.failure)/*}else{*//*}servers*/.length) { this.finish(); return; }
    if (this.lock && !this.held) {
      if (this.inputs.length) { this.acquire(true); return; }
      if (document.visibilityState !== 'visible' || !unsettled(this.page.operations)) return;
      this.page.channel.postMessage({type:'Hello',key:this.key});
      if (performance.now() - this.contact >= 30000) this.acquire(true);
      else this.retry = setTimeout(()=>this.wake(),10000);
      return;
    }
    const epoch = this.epoch, held = this.held;
    if (!held) this.page.channel.postMessage({type:'Hello',key:this.key});
    this.loading = true;
    try {
      const {records, fence} = await bounded((done, fail, dead) => {
        (async () => {
          await this.open();
          if (dead()) throw Error('storage timeout');
          return this.read(held);
        })().then(done, fail);
      }, () => { for (const tx of this.transactions) { try { tx.abort(); } catch {} } });
      if (epoch !== this.epoch) return;
      this.disk = new Map(records);
      this.readFailed = false;
      if (held) {
        this.fence = fence;
        this.machine = new Machine();
        this.batch({type:'Launch',owner:this.owner,records});
      } else {
        const operations = this.preview();
        this.loading = false;
        const visible = document.visibilityState === 'visible';
        this.acquire(this.inputs.length || visible && !this.retired && !this.following && unsettled(operations));
      }
    } catch { if (epoch === this.epoch) this.failed(); }
    finally { if (epoch === this.epoch) this.loading = false; }
  }
  acquire(steal) {
    if (this.closed || this.page.paused || this.held && this.loading || this.lock && !steal) return;
    this.stop();
    this.following = false;
    this.taking = steal;
    this.contact = performance.now();
    const epoch = this.epoch, lock = this.lock = new AbortController();
    navigator.locks.request(this.page.name + ':' + this.key, steal ? {steal: true} : {signal: lock.signal}, async () => {
      if (epoch !== this.epoch) return;
      const held = new Promise(resolve => this.release = resolve);
      await this.wake();
      return held;
    }).catch(error => { if (lock === this.lock) error.name === 'AbortError' ? this.recover() : this.failed(); });
    this.retry = setTimeout(()=>this.wake(),10000);
  }
  preview() {
    const machine = new Machine();
    machine.step({type:'Launch',owner:this.owner,records:[...this.disk],now:Date.now()},0);
    const operations = machine.operations();
    this.page.publish(this, operations);
    return operations;
  }
  failed() {
    this.stop(this.held);
    this.readFailed = true;
    this.preview();
    const failed = this.inputs.filter(i => i.type === 'Send' && !i.taken && !this.disk.has(i.record.id));
    this.inputs = this.inputs.filter(i => !failed.includes(i));
    for (const input of failed) this.submit(input);
    if (!this.closed && !this.page.paused) this.retry = setTimeout(() => this.wake(), 500 + Math.floor(Math.random()*500));
  }
  submit(input) {
    if (input.owner !== this.owner) return;
    /*servers{*/if (input.failure && (!input.queue || this.readFailed)) {
      // After a failed read, the next one settles what waits.
      if (input.queue && (this.retired || this.behind(input))) this.inputs.push(input);
      else this.page.deliver(this, input.record, {type:'Failed', failure:input.failure}, false);
      return;
    }/*}else{*//*}servers*/
    if (this.readFailed && input.type === 'Send') {
      this.page.deliver(this,input.record,{type:'Failed',failure:{code:'storage',message:'This device could not save the request.',reason:''}},false);
      return;
    }
    if (input.type === 'Forget') {
      input.at ??= Date.now();
      input.ids ??= [...this.page.operations.map(o=>o.record.id), ...this.inputs.flatMap(i=>i.record?[i.record.id]:[])];
      this.inputs = this.inputs.filter(i=>/*servers{*/!i.failure && /*}else{*//*}servers*/i.record?.phase !== 'Send');
    }
    this.inputs.push(input);
    if (this.ready) this.batch();
    else if (this.held) this.wake();
    else if (!this.lock || !this.taking) this.acquire(true);
  }
  /*servers{*/// Whether the app has yet to see the end of a send ahead of this refused one.
  behind(input) {
    const records = this.machine?.ops.filter(o => !o.removing).map(o => o.record) ?? [...this.disk.values()].map(decode);
    return records.some(r => !r.seen && !(r.place > input.after));
  }/*}else{*//*}servers*/
  settle() {
    if (!this.ready) return;
    this.inputs = this.inputs.filter(input => {
      /*servers{*/if (input.failure) {
        // The reply handler can switch owners. Its turn ends after Told and before the next failure.
        if (this.page.turn || this.retired || this.behind(input)) return true;
        this.page.deliver(this, input.record, {type:'Failed', failure:input.failure}, false);
        return false;
      }/*}else{*//*}servers*/
      if (input.type === 'Send') {
        const op = this.machine.ops.find(o => o.record.id === input.record.id);
        if (op && op.record.phase !== 'Send') input.record = {...op.record};
        return !this.disk.has(input.record.id) && !!op;
      }
      return input.epoch !== this.epoch || this.machine.ops.some(o => o.work !== undefined || this.machine.canStore(o));
    });
    this.finish();
  }
  batch(first) {
    if (!this.ready) return;
    const effects = [], step = input => effects.push(...this.machine.step({...input,now:Date.now()},Math.random()));
    if (first) step(first);
    for (const input of this.inputs) {
      if (input.epoch === this.epoch) continue;
      input.epoch = this.epoch;
      /*servers{*/if (input.failure) {
        // Wait for the sends ahead of this one without giving it a record on disk.
        input.fence ??= this.fence;
        input.after ??= this.machine.ops.at(-1)?.record.place ?? 0;
        continue;
      }/*}else{*//*}servers*/
      if (input.type === 'Forget' && this.machine.ops.some(o => o.record.since >= input.at && !input.ids.includes(o.record.id))) continue;
      step(input);
    }
    if (this.retired && this.machine.owner === this.owner) step({type:'Owner',owner:this.page.owner});
    this.run(effects);
  }
  step(input) { if (this.ready) this.run(this.machine.step({...input,now:Date.now()},Math.random())); }
  publish() { this.page.publish(this, this.machine?.operations() ?? this.page.operations); }
  run(effects) {
    const epoch = this.epoch;
    for (const effect of effects) {
      if (epoch !== this.epoch) break;
      const id = effect.id ?? effect.record?.id, op = this.machine.ops.find(o => o.record.id === id);
      if (effect.type === 'Save' || effect.type === 'Remove') this.store(effect).then(succeeded => {
        if (epoch !== this.epoch) return;
        if (succeeded) {
          if (effect.type === 'Save') this.disk.set(id, encode(effect.record));
          else this.disk.delete(id);
        }
        this.step({type:'Stored',id,succeeded});
      });
      else if (effect.type === 'Start') {
        if (!op?.call || op.call.type !== effect.call) continue;
        if (effect.call === 'Request' && (op.record.phase !== 'Send' || this.retired)) { this.step({type:'Ended',id,end:{type:'Unsent'}}); continue; }
        const controller = new AbortController();
        this.calls.set(id,controller);
        this.attempt(effect,controller).then(end => {
          if (this.calls.get(id) !== controller) return;
          this.calls.delete(id); this.step({type:'Ended',id,end});
        });
      } else if (effect.type === 'Cancel') { this.calls.get(id)?.abort(); this.calls.delete(id); }
      else if (effect.type === 'Tell') {
        // The machine does not take a request that is too large, and only tells its end.
        const record = op?.record ?? this.inputs.find(i => i.record?.id === id)?.record;
        if (record && !this.retired) this.page.deliver(this,record,effect.outcome,!!op);
      } else if (effect.type === 'Wake') {
        clearTimeout(this.timer);
        this.timer = setTimeout(()=>this.step({type:'Time'}),Math.max(0,Math.min(86400000,effect.at-Date.now())));
      }
    }
    this.settle();
    this.publish();
  }
  store(effect, id = effect.id ?? effect.record.id) {
    if (effect.type === 'Remove' && !this.disk.has(id)) return Promise.resolve(true);
    return this.transaction('readwrite',(tx,safe)=>{
      const input = this.inputs.find(i=>i.record?.id===id);
      if (input) input.taken = tx;
      const number = tx.objectStore('fences').get(this.key);
      number.onsuccess = safe(()=>{
        if (number.result !== this.fence) { tx.abort(); this.recover(); return; }
        const store = tx.objectStore('records');
        if (effect.type === 'Save') store.put(encode(effect.record),effect.record.id);
        else store.delete(effect.id);/*servers{*/
        // A returning tab can still hold a failure from before this queue was cleared.
        if (effect.type === 'Remove' && this.inputs.some(i => i.type === 'Forget' && i.ids.includes(id))) {
          tx.objectStore('fences').put(this.fence, 'forget:' + this.key);
        }/*}else{*//*}servers*/
      });
      return () => {
        this.inputs = this.inputs.filter(i => i.record?.id !== id);
        return true;
      };
    }).catch(() => false);
  }

  async attempt(effect, controller) {
    const config = this.page.config;
    let timer;
    try {
      const request = JSON.parse(effect.request);
      const record = this.machine.ops.find(o => o.record.id === effect.id).record;
      const owner = config.currentOwner ? config.currentOwner() : this.page.owner;
      if (owner !== this.page.owner) this.page.setOwner(owner);
      if (this.retired || record.owner !== owner || navigator.onLine === false) return {type: 'Unsent'};
      timer = setTimeout(() => controller.abort(), request.timeout ?? 60000);
      const response = await config.fetch(request, controller, record.owner);
      if (response.status >= 200 && response.status < 300) {
        const reader = response.body?.getReader();
        let answer = '';
        if (reader) {
          const decoder = new TextDecoder();
          let size = 0;
          try {
            for (;;) {
              const {done, value} = await reader.read();
              if (done) break;
              if ((size += value.length) > 67108864) throw Error('HTTP response exceeds limit');
              answer += decoder.decode(value, {stream: true});
            }
            answer += decoder.decode();
          } catch (error) { await reader.cancel().catch(() => {}); throw error; }
        } else answer = await response.text();
        const parsed = JSON.parse(answer);
        const value = config.select ? config.select(parsed, request) : parsed;
        if (effect.call === 'Closing' && value === null) return {type: 'None'};
        config.validate(record, value, request);
        return {type: 'Answer', answer: JSON.stringify({body: answer, pointer: request.pointer ?? ''})};
      }
      if ([408, 409, 425, 429].includes(response.status) || response.status >= 500) return {type: 'Lost'};
      if (response.status >= 400 && response.status < 500) {
        let body = '';
        try { body = await response.text(); } catch {}
        return {type: 'Refused', failure: config.failure(request, response, body)};
      }
      return {type: 'Lost'};
    } catch { return {type: 'Lost'}; }
    finally { clearTimeout(timer); }
  }
}
