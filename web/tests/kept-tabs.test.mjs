import {test, expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {World} from './support/kept-world.mjs';
import {decode} from '../src/kept.js';

const machine = readFileSync(new URL('../src/kept.js', import.meta.url), 'utf8').replaceAll('export ', '');
const adapter = readFileSync(new URL('../src/kept-adapter.js', import.meta.url), 'utf8');
const source = text => machine + '\n' + text.replace(/^import .*;\n/m, '').replaceAll('export ', '');
const statements = [
  'one press makes at most one order',
  'a cancel prevents requests in its tab and after it is saved',
  'a visible press never vanishes',
  'a told end agrees with the server',
  'a visible owner eventually hears every end',
  'an operation and its credentials belong to its owner',
  'an attempt survives sign-out and ends once',
  'a former keeper cannot write after a later launch',
  'a readable store shows every open operation',
  'a visible press reaches an end within bounded time',
  'an idle hidden page never steals a visible keeper',
];
const open = state => ['Sending', 'Waiting', 'Checking', 'Closing'].includes(state);
const BOUND = 90000, VIEW_BOUND = 5000;

function model(seed, text = adapter) {
  const w = new World(seed, source(text));
  w.heard = new Map(); w.signouts = []; w.fences = new Map(); w.launches = new Map(); w.disk = new Map();
  const interrupt = (p, kind) => {
    p.interrupted = kind;
    w.note(`t${p.cancelTab.id} ${kind} ${p.record.id.slice(-6)}`);
  };
  w.read = (tab, stores) => {
    for (const [id] of stores.get('records')) if (!tab.reads.has(id)) {
      tab.reads.set(id, w.now);
      w.note(`t${tab.id} read ${id.slice(-6)} full=${w.full}`);
    }
  };
  w.aborted = (tab, tx) => {
    for (const p of w.presses.values()) if (p.cancelTab === tab && p.pendingCancel && !p.cancelDurable && tx.pending.some(t => t.name === 'fences' && t.kind === 'put' && !t.key.startsWith('forget:') && JSON.parse(t.key)[1] === p.owner)) interrupt(p, 'launch failed');
  };
  w.onEnd = tab => {
    for (const [id, p] of w.presses) if ((p.memory ?? p.tab) === tab && !p.durable && !p.requests && !w.heard.has(id)) p.abandoned = true;
  };
  w.view = (tab, operations) => {
    for (const p of w.presses.values()) if (p.tab === tab && !p.durable && !p.requests && !w.heard.has(p.record.id)) {
      const earlier = operations.find(o => o.record.owner === p.owner && o.record.id !== p.record.id && (open(o.state) || !o.record.seen));
      if (earlier) p.joined = earlier.record.id;
    }
  };
  // A nonqueued press can join the operation the keeper already has instead of creating another.
  const answered = p => w.heard.has(p.record.id) || p.joined && (w.heard.has(p.joined) || w.presses.get(p.joined)?.cancelled);
  w.check = () => {
    for (const tab of w.tabs.filter(t => !t.dead && !t.inTurn)) for (const op of tab.view) {
      if (op.record.owner !== tab.owner) w.bad(statements[5], 'another owner is shown');
      if (op.state === 'Closing' && w.presses.get(op.record.id)?.cancelTab === tab) w.presses.get(op.record.id).pendingCancel = false;
    }
    for (const [id, count] of w.orders) {
      if (count > 1) w.bad(statements[0], `duplicate ${id}`);
      if (w.heard.get(id)?.type === 'Failed') w.bad(statements[3], 'failed but an order exists', id);
    }
    for (const tab of w.tabs.filter(t => !t.dead)) for (const [id, since] of tab.reads ?? []) {
      const r = w.disk.get(id), p = w.presses.get(id);
      if (!tab.visible || tab.paused || r?.owner !== tab.owner || !['Send', 'Closing'].includes(r.phase) || p?.cancelled || w.silent === true || w.silent === 'transaction') { tab.reads.delete(id); continue; }
      if (!tab.view.some(o => o.record.id === id) && w.now - since >= VIEW_BOUND) w.bad(statements[8], `${w.full ? 'full' : 'writable'} store: t${tab.id} read at ${since - 1_000_000}`, id);
    }
    for (const [id, p] of w.presses) {
      const visible = w.tabs.some(t => !t.dead && !t.paused && t.visible && t.owner === p.owner);
      // Its tab may show another owner by now, and never the operation that it joins.
      if (!p.durable && !p.requests && !p.joined && !w.heard.has(id)) {
        p.joined = [...w.disk.values()].find(r => r.owner === p.owner && r.id !== id && ['Send', 'Closing'].includes(r.phase))?.id;
      }
      // An input or end without a stored record survives only in its tab, whose turn waits for its visible owner.
      const memory = p.memory ?? p.tab;
      const eligible = visible && !p.abandoned && !answered(p) && (p.durable || !memory.dead && !memory.paused && memory.visible && memory.owner === p.owner);
      // D4 cannot finish a saved operation while its store is silent or blocked by a frozen connection or transaction.
      const target = w.presses.get(p.joined) ?? p;
      const storage = !target.durable || !w.full && !w.silent && w.available;
      p.waitSince = eligible && !p.cancelled && !w.orders.has(id) && storage ? p.waitSince ?? w.now : null;
      if (p.waitSince !== null && w.now - p.waitSince >= (target.requests ? 440000 : BOUND)) w.bad(statements[9], `silent=${w.silent}`, id);
      const healthy = eligible && !(p.cancelled && p.cancelDurable && !w.disk.has(id)) && (w.orders.has(id) || ['Done', 'Failed', 'Lost'].includes(w.disk.get(id)?.phase)) && w.network === 'good' && !w.full && !w.silent && w.available;
      p.healthySince = healthy ? Math.max(p.healthySince ?? w.now, w.changedAt ?? w.now) : null;
      const keeper = w.fences.get(JSON.stringify(['bought', p.owner]))?.tab;
      if (p.healthySince !== null && w.now - p.healthySince >= BOUND) w.bad(statements[4], keeper && !keeper.visible && !keeper.paused ? p.hiddenTakeover && !p.hiddenTakeover.dead && !p.hiddenTakeover.paused && p.hiddenTakeover.visible && p.hiddenTakeover.owner === p.owner ? 'hidden takeover holds the end' : 'hidden keeper holds the end' : 'end never told without lifecycle changes', id);
      if (w.settling && storage && eligible && !p.cancelled && !w.orders.has(id) && p.waitSince !== null && w.now - p.waitSince > BOUND && !w.tabs.some(t => !t.dead && t.owner === p.owner && t.view.some(o => o.record.id === id || o.record.id === p.joined))) w.bad(statements[2], 'press has no order, told failure or open operation', id);
    }
  };
  // A cancel not saved cannot bind another keeper: D4 permits it to read the old Send.
  w.onCall = (call, press, request) => {
    if (!press || call.owner !== press.owner || call.tab.owner !== press.owner || request.headers.Authorization !== `Bearer ${press.owner}`) w.bad(statements[5], 'another owner is sent');
    const launched = w.launches.get(call.tab)?.get(press?.owner) >= press?.cancelAt;
    if (!call.closing && press?.cancelled && (press.knows.has(call.tab) || press.cancelDurable && launched)) w.bad(statements[1], press.interrupted ?? (call.tab === press.cancelTab && launched ? 'takeover' : 'later keeper') + (press.requests ? ' repeats before cancel' : ' sends first request'), call.id);
    if (!call.closing && press) press.requests++;
  };
  w.onSteal = (old, next) => {
    if (old.tab.visible && !next.tab.visible && !next.tab.acted) w.bad(statements[10], 'hidden startup steals');
    for (const p of w.presses.values()) if (p.cancelTab === old.tab && old.tab !== next.tab && old.owner === p.owner && p.pendingCancel && (w.launches.get(old.tab)?.get(p.owner) ?? -1) < p.queuedAt && !p.cancelDurable) interrupt(p, 'lock stolen');
    for (const call of w.calls.filter(c => old.granted && c.tab === old.tab && c.owner === old.owner && c.ends === 0 && !c.aborted)) {
      call.stealer = next.owner;
      if (old.tab.visible && !next.tab.visible) {
        w.presses.get(call.id).hiddenTakeover = old.tab; w.note(`t${next.tab.id} hidden steal ${call.id.slice(-6)} from t${old.tab.id}`);
      }
    }
  };
  w.onAbort = call => {
    if (w.detectSteals && call.stealer !== undefined && call.stealer !== call.owner || w.cancelling && w.cancelling.owner !== call.owner) w.bad(statements[5], 'another owner cancels a call', call.id);
  };
  w.written = (tab, writes) => {
    for (const {name, key, value} of writes) if (name === 'fences') {
      if (key.startsWith('forget:')) {
        const holder = w.fences.get(key.slice('forget:'.length));
        if (holder?.tab !== tab || holder.value !== value) w.bad(statements[7], 'stale queue clear', key);
        continue;
      }
      w.fences.set(key, {tab, value});
      if (!w.launches.has(tab)) w.launches.set(tab, new Map());
      w.launches.get(tab).set(JSON.parse(key)[1], w.now);
    }
    for (const {name, value} of writes) if (name === 'records') {
      const record = decode(value); if (!record) continue;
      const keeper = w.fences.get(JSON.stringify([record.mutation, record.owner]));
      if (keeper && keeper.tab !== tab) w.bad(statements[7], 'stale record write', record.id);
    }
  };
  w.committed = (tab, name, before, after) => {
    if (name !== 'fences') for (const id of new Set([...before.keys(), ...after.keys()])) {
      const value = after.get(id);
      if (value === before.get(id)) continue;
      const record = decode(value ?? before.get(id));
      if (!record) continue;
      if (value) w.disk.set(id, record); else w.disk.delete(id);
      const p = w.presses.get(id);
      if (p) { p.durable = !!value; if (value) delete p.joined; else p.memory = tab; if (p.cancelled && (!value || record.phase !== 'Send')) p.cancelDurable = true; }
      w.note(`t${tab.id} ${value ? 'save' : 'remove'} ${id.slice(-6)} ${record.phase}${record.seen ? ' seen' : ''}`);
    }
  };
  w.told = (tab, record, outcome) => {
    if (tab.owner !== record.owner || !tab.visible) return false;
    w.note(`t${tab.id} tell ${record.id.slice(-6)} ${outcome.type}${outcome.type === 'Failed' ? `(${outcome.failure.code})` : ''}`);
    w.heard.set(record.id, outcome);
    const fate = w.fates.get(record.id);
    if (outcome.type === 'Done') {
      let answer;
      try { answer = JSON.parse(JSON.parse(outcome.answer).body); } catch {}
      if (JSON.stringify(answer) !== JSON.stringify(fate?.answer)) w.bad(statements[3], 'done without the server answer');
    }
    if (outcome.type === 'Failed' && (w.orders.has(record.id) || fate?.state === 'working')) w.bad(statements[3], 'failed while work can complete');
    const action = w.settling ? 9 : w.below(12);
    if (action === 0) cancel(w, tab);
    if (action === 1) press(w, tab);
    if (action === 2) turn(w, tab, 'b');
    return true;
  };
  return w;
}

function press(w, tab) {
  if (!tab.visible || tab.dead || tab.paused || tab.owner === null) return;
  if (tab.view.some(o => o.record.owner === tab.owner && (open(o.state) || !w.heard.has(o.record.id)))) return;
  // A press while its earlier send is pending is ignored by D4, even before the first view.
  if ([...w.presses.values()].some(p => p.tab === tab && p.owner === tab.owner && !p.cancelled && !p.abandoned && !w.heard.has(p.record.id))) return;
  tab.acted = true;
  const id = tab.newId(w.now), owner = tab.owner;
  const request = closing => JSON.stringify({url: closing ? '/close' : '/buy', method: 'POST',
    headers: {Authorization: `Bearer ${owner}`, 'Idempotency-Key': id}, body: JSON.stringify({id, closing}), timeout: 8000});
  const record = {id, owner, mutation: 'bought', place: 0, since: w.now, send_until: w.now + 20000,
    close_until: w.now + 400000, request: request(false), closing: request(true),
    phase: 'Send', may_have: false, attempts: 0, refusal: null, answer: null, seen: false};
  w.presses.set(id, {owner, record, requests: 0, tab, knows: new Set()});
  w.note(`t${tab.id} buy ${id.slice(-6)} owner=${owner}`);
  tab.adapter.submit({type: 'Send', queue: false, record});
}
function cancel(w, tab) {
  if (!tab.visible || tab.dead || tab.paused) return;
  tab.acted = true;
  w.note(`t${tab.id} cancel owner=${tab.owner}`);
  const ids = tab.view.filter(o => o.record.owner === tab.owner && open(o.state)).map(o => o.record.id);
  const holder = [...w.locks.values()].flat().find(l => l.tab === tab && l.owner === tab.owner && !l.ended && l.granted);
  // Forget covers the owner's records read during takeover, including ids absent from the old view.
  // A press that another tab has not saved is known to nobody else.
  for (const [id, p] of w.presses) if (p.owner === tab.owner && (p.tab === tab || p.durable) && !w.heard.has(id) && !p.abandoned && p.record.since <= w.now) ids.push(id);
  for (const id of new Set(ids)) {
    const p = w.presses.get(id); if (!p) continue;
    Object.assign(p, {cancelled: true, cancelAt: p.cancelAt ?? w.now, queuedAt: w.now, cancelTab: tab, interrupted: undefined, pendingCancel: !holder || (w.launches.get(tab)?.get(p.owner) ?? -1) < holder.granted});
    p.knows.add(tab); w.note(`cancel ${id.slice(-6)} requests=${p.requests} beforeLaunch=${p.pendingCancel}`);
  }
  w.cancelling = tab; tab.adapter.submit({type: 'Forget', mutation: 'bought'}); w.cancelling = null;
}
function turn(w, tab, owner, action, first = false) {
  if (tab.dead || tab.paused) return;
  const act = () => { if (action === 'buy') press(w, tab); if (action === 'cancel') cancel(w, tab); };
  tab.inTurn = true;
  act();
  const underway = owner === tab.owner ? [] : w.calls.filter(c => c.tab === tab && c.ends === 0 && !c.aborted);
  w.signouts.push(...underway);
  w.note(`t${tab.id} turn owner=${tab.owner}->${owner}${action ? ` ${action}` : ''}`);
  tab.owner = owner;
  tab.adapter.setOwner(owner);
  tab.inTurn = false;
  if (underway.some(c => c.aborted)) w.bad(statements[6], 'sign-out aborts an attempt');
}
async function settle(w) {
  w.settling = true; w.note('quiet: preserve tabs, visibility, owners and store faults');
  w.changedAt = w.now;
  await w.pump(BOUND + 1);
  w.note('network and store recover'); w.network = 'good'; w.full = w.silent = false; w.recovered = w.now - 1_000_000;
  w.changedAt = w.now;
  await w.pump(500000);
  for (const call of w.signouts) {
    if (w.tabs.some(t => !t.dead && t.visible && !t.paused && t.owner === call.owner) && w.available && (!call.tab.dead && call.ends !== 1 || !w.heard.has(call.id))) w.bad(statements[6], 'sign-out loses the end', call.id);
  }
}
async function randomRun(seed, text = adapter) {
  const w = model(seed, text);
  for (let i = 0, count = 1 + w.below(3); i < count; i++) w.open(i === 0 || w.below(2) ? 'a' : 'b', i === 0);
  await w.pump(50);
  for (let step = 0; step < 45; step++) {
    w.changedAt = w.now;
    const live = w.tabs.filter(t => !t.dead), tab = live[w.below(live.length)];
    switch (w.below(18)) {
      case 0: case 1: case 2: press(w, tab); break;
      case 3: cancel(w, tab); break;
      case 4: turn(w, tab, ['a', 'b', null, ''][w.below(4)]); break;
      case 5: turn(w, tab, ['a', 'b', null][w.below(3)], w.below(2) ? 'buy' : 'cancel', !!w.below(2)); break;
      case 6: w.show(tab, !tab.visible); break;
      case 7: {
        const {owner, visible} = tab; w.end(tab, !!w.below(2)); w.open(owner, visible); break;
      }
      case 8: tab.paused = !tab.paused;
        if (!tab.paused && tab.frozen) { tab.frozen = false; tab.document.dispatch('resume'); }
        w.note(`t${tab.id} ${tab.paused ? 'suspend' : 'continue'}`); break;
      case 9: w.full = !w.full; w.note(`store full=${w.full}`); break;
      case 10: w.silent = w.silent ? false : ['open', 'transaction'][w.below(2)]; w.note(`store silent=${w.silent}`); break;
      case 11: w.network = w.network === 'off' ? 'random' : 'off'; w.note(`network ${w.network}`); break;
      case 12: if (live.length < 3) w.open(w.below(2) ? 'a' : 'b', !!w.below(2)); break;
      case 13: if (!tab.paused) tab.document.dispatch('freeze'); tab.paused = tab.frozen = true; w.note(`t${tab.id} freeze`); break;
      case 14: tab.paused = tab.frozen = false; tab.document.dispatch('resume'); w.note(`t${tab.id} resume`); break;
      case 15: case 16: w.storage(['close', 'upgrade', 'abort'][w.below(3)]); break;
      case 17: w.note('quiet recovery without lifecycle changes'); w.network = 'good'; w.full = w.silent = false; w.recovered = w.now - 1_000_000; await w.pump(500000); break;
    }
    await w.pump([1, 2, 4, 20, 100, 1000][w.below(6)]);
  }
  await settle(w);
  return w;
}

const runs = Number(process.env.EXACT_KEPT_TAB_RUNS ?? 128);
test('random tabs keep the promises of LLP 1283.000 D4', async () => {
  expect(Number.isSafeInteger(runs) && runs > 0).toBe(true);
  const failures = new Map();
  const first = Number(process.env.EXACT_KEPT_TAB_SEED ?? 1);
  expect(Number.isSafeInteger(first) && first >= 0).toBe(true);
  for (let seed = first; seed < first + runs; seed++) {
    const w = await randomRun(seed);
    for (const [name, trace] of w.failures) if (!failures.has(name)) failures.set(name, trace);
  }
  expect([...failures.values()].join('\n\n')).toBe('');
}, Math.max(10000, runs * 200));

const replace = (text, from, to) => {
  expect(text.split(from).length, `source replacement: ${from}`).toBe(2);
  return text.replace(from, to);
};
const faults = {
  noFence: text => replace(text, 'number.result !== this.fence', 'false'),
  ownerlessLock: text => replace(text, "this.page.name + ':' + this.key", "this.page.name + ':' + this.page.mutation"),
  lostSend: text => replace(text, "if (input.epoch === this.epoch) continue;", "if (input.type === 'Send' || input.epoch === this.epoch) continue;"),
  ignoreCancel: text => replace(text, 'submit(input) {\n    const owner', "submit(input) { if (input.type === 'Forget') return;\n    const owner"),
  falseFailure: text => replace(text, 'this.page.deliver(this,record,effect.outcome,!!op)', "this.page.deliver(this,record,{type:'Failed',failure:{code:'fault'}},!!op)"),
  noTell: text => replace(text, 'this.config.tell(record, outcome, scope)', 'false'),
  abortSignout: text => replace(text, 'old?.retire();', 'for(const c of old?.calls.values()??[])c.abort();old?.retire();'),
  launchFirst: text => replace(text, 'if (first) step(first);', 'if(first)this.run(this.machine.step({...first,now:Date.now()},Math.random()));'),
  hiddenSteal: text => replace(text, "const visible = document.visibilityState === 'visible';", 'const visible = true;'),
  retiredAbort: text => replace(text, 'retire() {', 'retire() {for(const c of this.calls.values())c.abort();'),
  failedInput: text => replace(text, 'this.inputs = this.inputs.filter(i => !failed.includes(i));', 'void failed;'),
};
async function exercise(name, text) {

  const w = model(701, text); w.network = 'off';
  const a = w.open('a'); await w.pump(50);
  if (name === 'noFence') {
    w.channelDelay = 10000; press(w, a); await w.pump(100); a.paused = true; w.revokeDelay = 10000;
    w.open('a'); await w.pump(100); a.paused = false; await w.pump(2000);
  } else if (name === 'ownerlessLock') {
    w.detectSteals = true;
    w.network = 1; press(w, a);
    await w.pump(20); const b = w.open('b'); press(w, b); await w.pump(200);
  } else if (name === 'lostSend') {
    w.silent = true; w.revokeDelay = 1; press(w, a); await w.pump(5);
    const b = w.open('a'); press(w, b); await w.pump(5);
    w.silent = false; await w.pump(1200); await settle(w);
  } else if (name === 'ignoreCancel') {
    w.silent = true; press(w, a); cancel(w, a); w.silent = false; await w.pump(100);
  } else if (name === 'launchFirst') {
    w.network = 1; press(w, a); await w.pump(40);
    w.silent = 'transaction'; const b = w.open('a'); await w.pump(5); cancel(w, b); w.silent = false; await w.pump(100);
  } else if (name === 'hiddenSteal') {
    w.network = 1; press(w, a); await w.pump(40); w.open('a', false); await w.pump(100);
  } else if (name === 'failedInput') {
    w.settling = true; w.network = 'good'; w.silent = 'open'; w.storage('close');
    await w.pump(5); press(w, a); await w.pump(11000); w.silent = false; await w.pump(3000);
  } else if (name === 'abortSignout' || name === 'retiredAbort') {
    w.network = 1; press(w, a); await w.pump(20); turn(w, a, 'b');
  } else {
    w.network = 'good'; w.settling = true;
    if (name === 'duplicateServer') w.serverCopies = 2;
    press(w, a); await w.pump(100); await settle(w);
  }
  return [...w.failures.keys()];
}
for (const [name, fault] of Object.entries(faults)) test(`source fault: ${name}`, async () => {
  const statement = statements[{noFence: 7, ownerlessLock: 5, lostSend: 2, ignoreCancel: 1, falseFailure: 3, noTell: 4, abortSignout: 6, launchFirst: 1, hiddenSteal: 10, retiredAbort: 6, failedInput: 3}[name]];
  expect((await exercise(name, adapter)).filter(s => s.startsWith(statement))).toEqual([]);
  const found = await exercise(name, fault(adapter));
  expect(found.some(s => s.startsWith(statement)), found.join('\n')).toBe(true);
}, 10000);

test('server fault: one claim creates two orders', async () => {
  expect((await exercise('soundServer', adapter)).some(s => s.startsWith(statements[0]))).toBe(false);
  expect((await exercise('duplicateServer', adapter)).some(s => s.startsWith(statements[0]))).toBe(true);
});
test('a seed replays the same events and verdict', async () => {
  const first = await randomRun(19), again = await randomRun(19);
  expect(again.trace).toEqual(first.trace);
  expect([...again.failures]).toEqual([...first.failures]);
});
