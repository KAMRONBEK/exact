export { fixedExit, px, lt, presenceUse } from './presence-bindings.js';
// Exits and bound layout transitions: presence-bindings.js's probes, which the compiler hands over only when a plan
// binds one (LLP 1047.002 D1)
export let Probes = null;
export function usePresenceBindings(b) {
  Probes = b;
}
export const presentArm = (view, ...a) => (Probes ? Probes.arm(view, ...a) : view);
export const presentRows = (row, ...a) => (Probes ? Probes.rows(row, ...a) : row);
import { resourceInspection, retainedAnswer } from './resource-inspection.js';
export { canvasColor } from './said.js';
export { syncThemeColor } from './theme-color.js';
import { rt as Link } from './rt-link.js';
export { resolveShortcuts, formatShortcut as x_formatShortcut } from "./navigation.js";
export { liveTime } from './live-time.js';
import { liveById, installFits, installSymbolEffects } from './navigation.js';
// synced animations (LLP 1055.002, emit.rs `clocks`)
export { animationClocks, launchVisits } from './navigation.js';
import { launchLocation as browserLocation } from './navigation.js';
/** The browser's location once it is the page's own (mount.js `checkpoint`). */
function pageLocation() {
  const { alias } = checkpoint();
  if (!alias || location.pathname !== alias.from) return browserLocation();
  return browserLocation({ location: { pathname: alias.to, search: location.search, hash: location.hash }, performance });
}
export const launchLocation = pageLocation;
export { fontFamily } from './font-family.js';
export { cssNames, hasCssFunction } from './regions.js';
import { Head, Tabs, unopened, tp, rc } from './document.js';
export { Head, unopened, tp, rc };
export { canSetStatus, statusSubject, fitViewport } from './document.js';
export { navigationRoots, pageHistory, navigateTo, navigateRoot } from './document.js';
export { locationOf, segmentOf } from './route-pattern.js';
import { conforms, eq, equal, Refusal, Failed } from './shape.js';
import { autofocus } from './focus.js';
// The compiler installs `Paint` only when a plan can layer boxes.
export let Paint;
export function usePaint(pass) {
  Paint = pass;
}
export { conforms, eq, equal, Refusal, Failed };
// optimistic writes shown over answers (the runner's writes.rs)
import * as Ov from './overlay.js';
import { heldAsks, heldReplies, Open, closeLetGo } from './held.js';
export { heldAsks, heldReplies };
// the agent's `state.writes`
export const writeRecords = () => Ov.Writes.list.map(w => ({ id: w.id, mutation: w.m.name, landed: !!w.landed }));
// media.js only where a plan has a `video` or `audio`; router.js's `traversal` and the page's navigation.js (the link
// a deferred tree update keeps) only where a plan has routes or a back control (document.js `navigationRoots`): a plan
// without either never links them (LLP 1047.002 D1)
export let Media = null;
export function useMedia(m) {
  Media = m;
}
let Traversal = null,
  Nav = null;
export function useTraversal(f, nav = null) {
  Traversal = f;
  Nav = nav;
}
// router.js's check of the router slot at each commit, only where a plan has one (router.js `router`)
let RouterValid;
export function useRouterValidation(validate) {
  RouterValid = validate;
}
// links.js only where a plan binds a link's `href`, `rel` or `target` (LLP 1047.002 D1)
export let Links = null;
export function useLinks(l) {
  Links = l;
}
// The runtime's other parts, each its own file, which import what they share from here.
import { clock, time, armedAt, agentMode, every, advance, drive, unpark, fire, pauseTimers } from './clock.js';
import { Resources, Mutations, lateReaders, lateIdle } from './resources.js';
import { Hooks, Views, viewId } from './tree.js';
import { KeyEvent, Propagating } from './events.js';
import { Pres, Present, Sh, Input, pressFeedback } from './pieces.js';
import { Booting, start, checkpoint, PrepareTasks, Portals } from './mount.js';
export * from './clock.js';
export * from './resources.js';
export * from './tree.js';
export * from './events.js';
export * from './pieces.js';
export * from './mount.js';
export * from './strings.js';
// The JS runtime is imported by name, so a bundle carries only what its generated plan uses.
// Semantics kept from the runner (LLP 1005 §6):
// - an action's writes land together at its commit (the VM collects `StoreSlot`s), then one
//   synchronous flush updates the DOM, then its commands run (focus after the tree is there);
// - derives and resources settle by glitch-free, lazy pulls; equal values keep their identity, so
//   nothing downstream reruns;
// - a resource admits its compiled value only while its arguments equal the
//   compiled ones; a source not ready keeps the value and asks again when it
//   is; a later answer lands in its own commit, if its ticket is current;
// - timers fire on a clock the host moves (`advance`), each at its own time.
export let Listener = null,
  Owner = null,
  Queue = [],
  FocusQueue = [],
  Flushing = false,
  Rev = 0,
  // A store write outside a commit (an answer's after an `await`, a let-go answer's code) owes a commit of its own
  // (LLP 1146 D2): the join of the causes of the writes that commit carries, null while none is owed.
  LateStoreCause = null;
const CLEAN = 0,
  CHECK = 1,
  DIRTY = 2;
function node(fn, v, effect) {
  const n = { fn, v, effect, s: fn ? DIRTY : CLEAN, src: [], obs: new Set(), kids: null, gone: 0 };
  if (Owner) {
    (Owner.kids ??= []).push(n);
    n.up = Owner;
  }
  return n;
}
export function read(n) {
  if (Listener && !n.obs.has(Listener)) {
    n.obs.add(Listener);
    Listener.src.push(n);
  }
  if (n.fn) fresh(n);
  return n.v;
}
function fresh(n) {
  if (n.s === CHECK)
    for (const s of n.src) {
      if (s.fn) fresh(s);
      if (n.s === DIRTY) break;
    }
  if (n.s === DIRTY) run(n);
  n.s = CLEAN;
}
function drop(n) {
  for (const s of n.src) if (!s.dead) s.obs.delete(n);
  n.src = [];
  if (n.kids) {
    for (const k of n.kids) dispose(k);
    n.kids = null;
  }
}
function dispose(n) {
  n.gone = 1;
  n.deferMount = false;
  n.mounts = null;
  if (n.mountRefs) {
    for (const item of n.mountRefs) item[2]?.mounts?.delete(item[3]);
    n.mountRefs = null;
  }
  Settle.delete(n);
  drop(n);
  if (n.ends) for (const f of n.ends.splice(0)) f();
}
/** Run `f` when the scope that owns this code ends (a region's arm or row). */
function onEnd(f) {
  if (Owner) (Owner.ends ??= []).push(f);
}
function run(n) {
  if (n.busy) throw new Refusal('a cycle: a derive or resource reads itself');
  drop(n);
  const [l, o] = [Listener, Owner];
  Listener = Owner = n;
  n.busy = 1;
  let v;
  try {
    v = n.fn(n.v);
  } finally {
    Listener = l;
    Owner = o;
    n.busy = 0;
  }
  if (!n.effect && !eq(n.v, v)) {
    n.v = v;
    for (const o of n.obs) {
      o.s = DIRTY;
      if (globalThis.__exactCommitTraps !== false) touch(o);
    }
  }
}
function stale(n, state) {
  if (globalThis.__exactCommitTraps !== false) {
    if (Touched && state === DIRTY) touch(n);
    else if (Flushing && UpdateActions && n.effect) n.by = addActions(n.by, UpdateActions);
  }
  if (n.s < state) {
    if (n.s === CLEAN && n.effect) Queue.push(n);
    n.s = state;
    for (const o of n.obs) stale(o, CHECK);
  }
}
function write(n, v) {
  if (eq(n.v, v)) return;
  n.v = v;
  if (!CatchingUp) Rev++;
  for (const o of n.obs) stale(o, DIRTY);
}
/** A row's new item: an effect `fm` marked re-runs only if a field it reads changed (LLP 1071.000 D3). */
export function writeItem(n, v) {
  const o = n.v;
  if (eq(o, v)) return;
  let m = -1;
  if (Array.isArray(o) && Array.isArray(v) && o.length === v.length) {
    m = 0;
    for (let k = 0; k < v.length && k < 31; k++) if (!eq(o[k], v[k])) m |= 1 << k;
  }
  n.v = v;
  if (!CatchingUp) Rev++;
  for (const x of n.obs) if (!x.m || x.m & m) stale(x, DIRTY);
}
/** Writes in `f` publish what an earlier commit already made, to a row or arm whose region's update is still queued
 * (presence-bindings.js): they are no change of this commit's, so `rev` does not count them. */
let CatchingUp = false;
export function catchUp(f) {
  const was = CatchingUp;
  CatchingUp = true;
  try {
    return f();
  } finally {
    CatchingUp = was;
  }
}
let Mask = 0; // effects made in `fm`'s `g` read a row's item only as the fields in `m`
export function fm(m, g) {
  const o = Mask;
  Mask = m;
  try {
    g();
  } finally {
    Mask = o;
  }
}
// The hooks `mounted` publishes, and their drain: `flush` reaches them through `PendingMounts`, which only `mounted`
// sets, so a plan that prepares no scope links neither (LLP 1047.002 D1).
let PendingMounts;
const mountQueue = {
  items: [],
  at: 0,
  reset() {
    this.items.length = 0;
    this.at = 0;
  },
  drain() {
    // A cursor, not `Array.shift()`: a synchronous commit inside one hook drains the hooks still queued (even of the
    // same prepared scope) before its nested `After` runs, in O(1) a hook.
    while (this.at < this.items.length) {
      if (Poisoned) break;
      const item = this.items[this.at];
      this.items[this.at++] = null;
      const [own, f] = item;
      item[2] = null;
      own?.mountRefs?.delete(item);
      if (own?.gone) continue;
      const o = Owner;
      Owner = own;
      const prevActions = globalThis.__exactCommitTraps !== false ? UpdateActions : null;
      if (globalThis.__exactCommitTraps !== false) UpdateActions = item[4] ?? null;
      try {
        f();
      } catch (err) {
        // Poisoned before the rest are dropped, so no later hook commits or sends commands against a failed tree update.
        poison(err);
        this.reset();
        FocusQueue.length = 0;
        throw err;
      } finally {
        Owner = o;
        if (globalThis.__exactCommitTraps !== false) UpdateActions = prevActions;
      }
    }
    this.reset();
  },
};
function flush() {
  if (Flushing) return;
  Flushing = true;
  const savedActions = globalThis.__exactCommitTraps !== false ? UpdateActions : null;
  let flushedActions = null;
  try {
    if (globalThis.__exactCommitTraps !== false) {
      for (let i = 0; i < Queue.length; i++) {
        const n = Queue[i];
        const by = n.by;
        n.by = null;
        if (n.gone) continue;
        UpdateActions = by ?? null;
        if (by) flushedActions = addActions(flushedActions, by);
        fresh(n);
      }
      UpdateActions = flushedActions ?? savedActions;
    } else {
      for (let i = 0; i < Queue.length; i++) if (!Queue[i].gone) fresh(Queue[i]);
    }
  } catch (e) {
    if (globalThis.__exactCommitTraps !== false) for (const n of Queue) n.by = null;
    PendingMounts?.reset();
    FocusQueue.length = 0;
    throw e;
  } finally {
    Queue = [];
    Flushing = false;
  }
  PendingMounts?.drain();
  if (Poisoned) {
    FocusQueue.length = 0;
    return;
  }
  while (FocusQueue.length) FocusQueue.shift()();
}
/** Whether the flush will run an effect. An effect queued because a derive it reads might change runs only if that
 * derive did, and settlement marks the readers of each derive that changed: an effect not marked is due only while a
 * derive it reads has still to settle. */
const due = () => Queue.some(n => !n.gone && (n.s === DIRTY || n.src.some(s => s.fn && s.s !== CLEAN)));
function untracked(f) {
  const l = Listener;
  Listener = null;
  try {
    return f();
  } finally {
    Listener = l;
  }
}
/** A host fact a roster read depends on (`sharedFiles`' tokens, LLP 1133.024 D3): `get` tracked, `bump` in a commit
 * re-evaluates its readers. */
export function fact() {
  const o = Owner;
  Owner = null;
  const n = node(null, 0);
  Owner = o;
  return {
    get: () => read(n),
    bump() {
      n.v++;
      for (const o of n.obs) stale(o, DIRTY);
    },
  };
}
/** A slot: a getter, `.n` its node; `t` its declared type (writes conform); `name` a string slot's, which a write past
 * MAX_STRING names. An initial value outside `t`: the runner refuses the boot, or the row's creation poisons
 * (SlotType). */
export function sig(v, t, name) {
  if (t && !conforms(v, t)) throw new Error(`a slot's initial value does not conform to its type: ${v}`);
  const n = node(null, v);
  n.t = t;
  n.name = name;
  const g = () => read(n);
  g.n = n;
  return g;
}
// Each late slot's node and initializer, in the order the app's body made them
const Late = [];
/** A child's state used outside every region (LLP 1017 P4c): its signal now, for what is declared after it, and its
 * value from `init` when the boot's commit starts (`startLate`). */
export function late(init, t, name) {
  const n = node(null, undefined);
  n.t = t;
  n.name = name;
  const g = () => read(n);
  g.n = n;
  Late.push([n, init]);
  return g;
}
/** Each late slot's first value, in order, as the boot's commit starts (mount). The runner starts them after the boot's
 * settlement (`init_late_slots`); here the root's derives and resources settle as an initializer reads them, so it
 * reads what that settlement gives, and what it asks lands with the commit's asks. A boot that builds afresh in a
 * second commit starts them again, and a reader the first commit made sees the new value. */
export function startLate() {
  for (const [n, init] of Late) {
    const v = init();
    if (n.t && !conforms(v, n.t)) throw new Error(`a slot's initial value does not conform to its type: ${v}`);
    write(n, v);
  }
}
/** A string past MAX_STRING's UTF-8 bytes (runner `too_long`): one test, TextEncoder's U+FFFD for a lone surrogate
 * (LLP 1090 D6). */
const long = s =>
  typeof s === 'string' &&
  s.length > 22369621 &&
  (s.length > 67108864 || new TextEncoder().encode(s).length > 67108864);
const tooLong = name => new Refusal(`StringTooLong { name: ${JSON.stringify(name)} }`);
const Settle = new Set();
/** A derive: lazy, cached, equal results keep their object; settled at
 * every commit before the tree; its value conforms to its type. */
export function memo(fn, t, name) {
  // Against its last value, which conformed: an unchanged part is not checked again.
  const n = node(
    t
      ? last => {
          let v;
          try {
            v = fn();
          } catch (e) {
            if (name && e?.typeRefusal) e.message = `derive ${JSON.stringify(name)}: ${e.message}`;
            throw e;
          }
          if (!conforms(v, t, [0], last)) {
            const r = n.resource;
            const error = new Refusal(
              `${r ? `resource ${JSON.stringify(r.name)} (source ${JSON.stringify(r.source)})` : `derive${name ? ` ${JSON.stringify(name)}` : ''}`}: value does not conform to its type${r?.error ? `; source failed: ${r.error}` : ''}`,
            );
            if (!r && name) {
              const seen = new Set(),
                visit = s => {
                  if (seen.has(s)) return;
                  seen.add(s);
                  const upstream = s.resource;
                  if (upstream?.error)
                    error.message += `; read resource ${JSON.stringify(upstream.name)} (source ${JSON.stringify(upstream.source)}) failed: ${upstream.error}`;
                  for (const input of s.src) visit(input);
                };
              for (const input of n.src) visit(input);
            }
            error.typeRefusal = true;
            throw error;
          }
          return v;
        }
      : fn,
  );
  Settle.add(n);
  const g = () => read(n);
  g.n = n;
  return g;
}
/** A binding probe's lazy cache; settlement leaves its errors to the tree update. */
export function bindingMemo(fn) {
  const n = node(fn);
  return () => read(n);
}
export function effect(fn) {
  const n = node(fn, undefined, 1);
  if (Mask) n.m = Mask;
  fresh(n);
  return n;
}
/** A scope whose effects `dispose` ends, owned by `parent` (a region's
 * arms and rows belong to the region's scope, never to its effect, which
 * drops what it owns each time it reruns). With `deferMount`, mount hooks
 * wait until `mounted` runs after its fragment enters the document. */
function scope(f, parent = Owner, deferMount = false) {
  const o = Owner;
  Owner = parent;
  const n = node(null);
  if (deferMount) n.deferMount = true;
  Owner = n;
  try {
    f();
  } catch (e) {
    dispose(n);
    throw e;
  } finally {
    Owner = o;
  }
  return n;
}
/** Nearest enclosing prepared scope not yet inserted into the document. */
function preparedScope(s = Owner) {
  for (; s; s = s.up) if (s.deferMount) return s;
  return null;
}
/** Run `f` once every enclosing prepared scope has been inserted into the document, or now when mounting live.
 * An optional `key` coalesces repeated pre-mount updates for the same binding to the latest callback. */
function onMount(f, key) {
  const s = preparedScope();
  if (!s) return f();
  const map = (s.mounts ??= new Map());
  const k = key ?? {};
  const prev = map.get(k);
  if (prev) {
    prev[0]?.mountRefs?.delete(prev);
    map.delete(k);
  }
  const item = globalThis.__exactCommitTraps !== false
    ? [Owner, f, s, k, Writes ? (Writes.actions ?? null) : UpdateActions]
    : [Owner, f, s, k];
  map.set(k, item);
  if (Owner) (Owner.mountRefs ??= new Set()).add(item);
}
/** Publish a prepared scope's mount hooks once its fragment is in the DOM (mount.js, document.js). Inside `flush()`
 * they wait until queued child effects have caught up, so a hook reads fresh state. */
export function mounted(s) {
  if (!s?.deferMount) return;
  s.deferMount = false;
  const q = s.mounts;
  s.mounts = null;
  if (!q?.size) return;
  const up = preparedScope(s.up);
  if (up) {
    const target = (up.mounts ??= new Map());
    for (const [k, item] of q) {
      if (item[0]?.gone) continue;
      const prev = target.get(k);
      if (prev) {
        prev[0]?.mountRefs?.delete(prev);
        target.delete(k);
      }
      item[2] = up;
      target.set(k, item);
    }
    return;
  }
  PendingMounts ??= mountQueue;
  for (const item of q.values()) PendingMounts.items.push(item);
  if (!Flushing) PendingMounts.drain();
}
function end(n) {
  dispose(n);
  const k = n.up?.kids;
  if (k) k.splice(k.indexOf(n), 1);
}
/** Leaving rows' scopes end, owner's kids filtered once; nothing unsubscribes from their own signals. */
export function endAll(rows) {
  let up = null;
  for (const r of rows.values())
    if (r.s) {
      r.item.n.dead = r.index.n.dead = 1;
      dispose(r.s);
      up = r.s.up;
    }
  if (up?.kids) up.kids = up.kids.filter(k => !k.gone);
}
// For loaded pieces (list.js): scopes, untracked reads, writes, the owner in
// force, and a count of what commits changed (an edge's no-op, runner/collection.rs).
export { scope, end, untracked, write, onEnd, onMount, preparedScope };
export const owner = () => Owner,
  rev = () => Rev,
  // Run `f` once this commit stands (each.js).
  stood = f => Out.push(f),
  restoring = () => Restoring,
  unasked = n => Unasked.push(n);
// `Why`: the step the last commit was refused in and the exception's own words, cut (`why`): a boot refusal's
// reason (`mount`); the journal keeps them whole.
export let Writes = null,
  Commands = [],
  Out = [],
  Landed = [],
  Sends = [],
  Refresh = [],
  Finishes = null,
  Poisoned = false,
  Refused = null,
  Why = '',
  Sched = null;
// What settles physical output on a page freeze (output.js): null unless the plan makes sounds, haptics or MIDI
let Output = null;
export const useOutput = o => { Output = o; };
// Locale slot comparison once per commit (strings.js): null unless the plan has strings tables.
let LocaleCommit = null;
export const useLocaleCommit = f => { LocaleCommit = f; };
// Persisted-slot write observation as a commit stands (persist.js): null unless the plan has persisted slots.
let PersistCommit = null;
export const usePersistCommit = f => { PersistCommit = f; };
// Cut by code point; a write's value or a source's error may be long, or private.
const why = (step, m, c = [...m]) =>
    `while ${step}: ${c.length > WHY_MAX ? `${c.slice(0, WHY_MAX).join('')}… (${c.length - WHY_MAX} more characters in the journal)` : m}`,
  WHY_MAX = 300;
/** Queued sends and gated tasks (schedule.js, LLP 1092), installed by a plan that declares them; the last commit's
 * refusal. */
export const useSchedule = s => {
    Sched = s;
  },
  refused = () => Refused;
// The runner's ring (JOURNAL_RING): `start` is the oldest line's index.
export const journal = Object.assign([], {
  start: 0,
  push(...l) {
    const over = Array.prototype.push.apply(this, l) - 4096;
    if (over > 0) this.start += this.splice(0, over).length;
    return this.length;
  },
});
export const say = line => journal.push(`t=${clock.now} ${line}`);
// A development build's app directory, as storage-environment.js's (host/web-js/build.mjs writes both).
export const DEVELOPMENT_STORE = null;
const STAGE_BOUND = 4096;
let Stage = null;
const printAlert = (line, err) => {
  if (err !== undefined) console.error(`exact: ${line}`, err);
  else console.error(`exact: ${line}`);
};
const emitConsole = (line, err) => {
  if (Stage) {
    if (Stage.items.length < STAGE_BOUND) Stage.items.push([line, err]);
    else Stage.dropped++;
    return;
  }
  printAlert(line, err);
};
/** An LLP 1142 D4 alert on the JS target: journal always, development console once the attempt stands. */
export const alert = !globalThis.__exactProduction && DEVELOPMENT_STORE
  ? (line, err) => {
      say(line);
      emitConsole(line, err);
    }
  : say;
/** A resource failure alert: tracked on the resource while staging so a full buffer never drops a surviving failure. */
export const alertResource = !globalThis.__exactProduction && DEVELOPMENT_STORE
  ? (r, line, args) => {
      say(line);
      if (Stage) r.pendingAlert = [line, args];
      else {
        r.pendingAlert = null;
        printAlert(line);
      }
    }
  : null;
export const consoleAlert = !globalThis.__exactProduction && DEVELOPMENT_STORE ? line => emitConsole(line) : null;
let Quiet = 0;
export const setQuiet = !globalThis.__exactProduction && DEVELOPMENT_STORE ? level => { Quiet = level; } : null;
/** Stage development console alerts for a speculative adoption attempt; journal writes stay synchronous. */
export const stageConsole = !globalThis.__exactProduction && DEVELOPMENT_STORE
  ? () => {
      const prev = Stage;
      const frame = (Stage = { items: [], dropped: 0 });
      let active = true;
      return keep => {
        if (!active) return;
        active = false;
        Stage = prev;
        if (keep) {
          for (const [line, err] of frame.items) emitConsole(line, err);
          if (frame.dropped) {
            if (prev) prev.dropped += frame.dropped;
            else console.error(`exact: ${frame.dropped} more alert${frame.dropped === 1 ? '' : 's'} omitted during adoption; see journal`);
          }
        }
        if (!prev) {
          for (const r of Resources) {
            const pending = r.pendingAlert;
            if (!pending) continue;
            r.pendingAlert = null;
            if (!r.gone && r.failed === pending[1]) printAlert(pending[0]);
          }
        }
      };
    }
  : null;
export class EvaluationTrap extends Refusal {}
let SilentPoison = 0;
let UpdateActions = null;
let Touched = null;
export let CommitAlerted = false;
const actionNames = actions => (actions ? ` (${actions.join(', ')})` : '');
const pushAction = (list, name) => {
  if (name === '…') { if (list.length === 4) list.push('…'); }
  else if (list.length <= 4 && !list.includes(name)) list.push(list.length === 4 ? '…' : name);
};
const enterAction = name => { if (name) pushAction((Writes.actions ??= []), name); };
const addActions = (into, from) => {
  if (!from?.length) return into;
  const list = into ?? [];
  for (const name of from) pushAction(list, name);
  return list;
};
function touch(n) {
  if (!Touched || Touched.has(n)) return;
  Touched.add(n);
  if (!n.effect && !Settle.has(n)) for (const o of n.obs) touch(o);
}
function refuseTrap(what, actions, e, quiet) {
  const line = `refused ${what}${actionNames(actions)}: ${e.message}`;
  say(line);
  if (!globalThis.__exactProduction && DEVELOPMENT_STORE && !quiet) {
    printAlert(line);
    return true;
  }
  return false;
}
function poison(e) {
  if (Poisoned) return;
  Poisoned = true;
  Why = why('updating the tree', String(e));
  // An unwrapped trap has the runner's InstanceError form (LLP 1090 D6).
  const names = globalThis.__exactCommitTraps !== false && e instanceof EvaluationTrap ? actionNames(UpdateActions) : '';
  if (!globalThis.__exactProduction && DEVELOPMENT_STORE && !SilentPoison)
    alert(`poisoned${names}: ${e.pc != null ? `Instance(${e.message})` : e.message}`, e instanceof Refusal ? undefined : e);
  else {
    say(`poisoned${names}: ${e.pc != null ? `Instance(${e.message})` : e.message}`);
    if (!(e instanceof Refusal)) console.error(e);
  }
}
/** A write inside an action: collected, applied at commit. */
export function W(s, v) {
  Writes.push([s.n, v]);
  if (s.n === Assigned.n) Assigned.v = v;
}
// The router slot's last value written (router.js `assigned`).
export const Assigned = { n: null, v: undefined };
/** A host command inside an action: run after the commit. */
export function C(name, args) {
  Commands.push([name, args, Origin.cause()]);
  Rev++;
}
// Provenance on the JS target (LLP 1133.002 D12, LLP 1133.023 D7a, LLP 1133.035 D16; runner/src/runner/provenance.rs):
// a single immutable cause value carrying folded origin, invocation/owner, full cause bitset, D4a call flag,
// background-action flag, data-code flag and user-input flag, restored by one helper (`Origin.as`).
const ORIGIN_RANK = { device: 0, wake: 1, tool: 2, action: 3, app: 4 };
const ORIGIN_BIT = { device: 1, wake: 2, tool: 4, action: 8, app: 16 };
const mkCause = (origin, id = 0, call = false, extra = null) =>
  Object.freeze({
    origin,
    id,
    owner: id,
    causes: ORIGIN_BIT[origin] ?? 1,
    call,
    backgroundAction: false,
    data: false,
    input: false,
    none: false,
    ...extra,
  });
const PERSON = mkCause('app', 0, false);
const PERSON_INPUT = mkCause('app', 0, false, { input: true });
const DEVICE = mkCause('device', 0, false);
const NO_CAUSE = mkCause('device', 0, false, { none: true });
const MODEL_TOOL = mkCause('tool', 0, false);
const defaultNow = () => (Origin.current ?? PERSON).origin;
const isLive = id => !!id && (!!Origin.callLive?.(id) || !!Origin.wakeLive?.(id));
export const Origin = {
  least: (a, b) => ((ORIGIN_RANK[b] ?? 0) < (ORIGIN_RANK[a] ?? 0) ? b : a),
  current: null,
  input: false,
  toolCauses: new Set(),
  now: defaultNow,
  person: (input = false) => (input ? PERSON_INPUT : PERSON),
  boot: () => PERSON,
  device: () => DEVICE,
  none: () => NO_CAUSE,
  wakeCause: id => mkCause('wake', id, false),
  backgroundAction: id => mkCause('action', id, false, { backgroundAction: true }),
  callCause: (id, press = false, foreground = true) =>
    mkCause(press ? 'action' : 'tool', id, true, press && !foreground ? { backgroundAction: true } : null),
  modelTool: () => MODEL_TOOL,
  ofOrigin(origin, id = 0, input = false) {
    if (origin === 'app') return id ? mkCause('app', id, false, { input }) : input ? PERSON_INPUT : PERSON;
    if (origin === 'action') return mkCause('action', id, false, { backgroundAction: true });
    if (origin === 'tool') return mkCause('tool', id, true);
    if (origin === 'wake') return mkCause('wake', id, false);
    return mkCause('device', id, false);
  },
  from: x => (x && typeof x === 'object' && 'causes' in x ? x : Origin.ofOrigin(x ?? 'device')),
  has: (c, word) => ((c?.causes ?? 0) & (ORIGIN_BIT[word] ?? 0)) !== 0,
  only: (c, word) => c?.causes === (ORIGIN_BIT[word] ?? 0),
  unowned: c => (c.owner ? Object.freeze({ ...c, owner: 0 }) : c),
  ownedBy: (c, owner) => (c.owner === owner ? c : Object.freeze({ ...c, owner })),
  withoutInvocation: c => (c.id || c.owner ? Object.freeze({ ...c, id: 0, owner: 0 }) : c),
  noInput: c => (c.input ? Object.freeze({ ...c, input: false }) : c),
  withInput: (c, on) =>
    on && Origin.only(c, 'app') ? (c.input ? c : Object.freeze({ ...c, input: true })) : Origin.noInput(c),
  inputStarted: c => !!c?.input && Origin.only(c, 'app'),
  persons: c => c.origin === 'app' || (c.origin === 'action' && isLive(c.id)),
  join(a, b) {
    if (!a) return b;
    if (!b) return a;
    if (a === b) return a;
    const grants = c => c.origin === 'app' || c.origin === 'action';
    const ra = ORIGIN_RANK[a.origin] ?? 0, rb = ORIGIN_RANK[b.origin] ?? 0;
    const pa = !grants(a) || Origin.persons(a), pb = !grants(b) || Origin.persons(b);
    const least = rb < ra || (rb === ra && !pb && pa) ? b : a;
    return Object.freeze({
      origin: least.origin,
      id: least.id,
      owner: a.owner === b.owner ? a.owner : 0,
      causes: a.causes | b.causes,
      call: a.call || b.call,
      backgroundAction: a.backgroundAction || b.backgroundAction,
      data: a.data || b.data,
      input: a.input && b.input,
      none: false,
    });
  },
  pageShown: () =>
    (clock.agent
      ? (globalThis.exact?.page?.read?.()['visibility-state'] ?? globalThis.document?.visibilityState)
      : globalThis.document?.visibilityState) !== 'hidden',
  cause() {
    if (Origin.now !== defaultNow) return Origin.ofOrigin(Origin.now(), Invocation.id, Origin.input);
    if (Origin.current) return Origin.current;
    return Origin.input ? PERSON_INPUT : PERSON;
  },
  as(cause, f) {
    const c = cause ? Origin.from(cause) : null;
    const prev = Origin.current, prevId = Invocation.id, prevInput = Origin.input;
    Origin.current = c;
    Invocation.id = c?.owner ?? 0;
    Origin.input = !!c?.input;
    try {
      return f();
    } finally {
      Origin.current = prev;
      Invocation.id = prevId;
      Origin.input = prevInput;
    }
  },
  asShown: (shown, f) => Origin.as(shown ? PERSON : (Origin.current ?? NO_CAUSE), f),
  asNone: f => Origin.as(NO_CAUSE, f),
  run(origin, f, input = false) {
    const base = Origin.from(origin);
    return Origin.as(input ? Origin.withInput(base, true) : base, f);
  },
  // Data code's cause (runner `data_cause`): folds the running commit (if any), every still-held pending ticket
  // (including open streams and parallel mutations), and every awaiting module tool handler; none -> device.
  dataCause(extra = null) {
    let folded = null;
    const fold = c => {
      if (c) folded = folded ? Origin.join(folded, c) : c;
    };
    if (Origin.now !== defaultNow) fold(Origin.ofOrigin(Origin.now(), Invocation.id, Origin.input));
    else if (Origin.current && !Origin.current.none) fold(Origin.current);
    if (extra) fold(Origin.from(extra));
    for (const r of Resources) {
      const t = !r.gone && r.ticket;
      if (t?.cause && (!t.held || t.held())) fold(t.cause);
    }
    for (const m of Mutations) {
      if (m.gone) continue;
      const list = m.parallel ? m.tickets : m.ticket ? [m.ticket] : [];
      for (const t of list) if (t?.cause && (!t.held || t.held())) fold(t.cause);
    }
    for (const entry of Origin.toolCauses) if (entry.cause) fold(entry.cause);
    const base = folded ?? NO_CAUSE;
    return Object.freeze({ ...base, owner: 0, data: true, none: false });
  },
  refused(name, from, args) {
    const c = Origin.from(from);
    if (c.call && Origin.callRefuses?.(name, c)) return true;
    if ((Origin.has(c, 'wake') || Origin.has(c, 'action')) && Origin.wakeRefuses?.(name, c, args)) return true;
    return false;
  },
};
/** A call's id follows its requests, replies, queued sends and `then`s (LLP 1133.023 D7); a person's commit has 0.
 * `letGo` is calls.js's once the app has tools: until then every commit is a person's. `pending` is what a
 * call waits for besides its requests, each with the call's `id`: a supersession a replacing commit has not published,
 * and a tree update of its own that a view transition defers (shared.js). */
export const Invocation = {
  id: 0,
  pending: new Set(),
  run(id, f) {
    const prev = Origin.current, prevId = Invocation.id, nextId = id ?? 0;
    Invocation.id = nextId;
    if (Origin.current && Origin.current.owner !== nextId) {
      Origin.current =
        nextId && Origin.current.id === 0 && Origin.current.origin === 'tool'
          ? Origin.callCause(nextId)
          : Origin.ownedBy(Origin.current, nextId);
    }
    try {
      return f();
    } finally {
      Origin.current = prev;
      Invocation.id = prevId;
    }
  },
  letGo() {},
};
/** `refresh r`: forced at this commit's settlement (merged, LLP 1054.000.000 D2). */
export function R(r, reasking = false) {
  Refresh.push([r.r ?? r, reasking]);
}
/** Pull every derive and resource in plan order: the settlement pass. */
function settle() {
  for (const n of Settle) if (!n.gone) fresh(n);
}
// Keep a document handoff's checkpoint still. Defer the whole reply or
// recommit, including what its caller does on refusal, under its own cause.
export function deferForReplacement(f) {
  if (Writes || !DEVELOPMENT_STORE) return false;
  const cause = Origin.current;
  return globalThis.__exactDevReplacement?.defer(() => (cause ? Origin.as(cause, f) : f())) ?? false;
}
/** One commit: `f` runs; its writes, sends and refreshes land; settlement
 * runs; a refusal anywhere up to here puts everything back and leaves the
 * tree untouched; then the tree updates, completion callbacks run, requests go out, commands run. With `presenceSnap`,
 * it plays no layout transition and ends those under way (presence-glue.js). */
export function commit(f, what = 'commit', finished, presenceSnap = false) {
  if (Writes) {
    if (finished) Finishes.push(finished);
    return f();
  }
  const quiet = !globalThis.__exactProduction && DEVELOPMENT_STORE ? Quiet : 0;
  if (!globalThis.__exactProduction && DEVELOPMENT_STORE && Quiet) Quiet = 0;
  if (Poisoned) {
    if (!globalThis.__exactProduction && DEVELOPMENT_STORE) CommitAlerted = false;
    return say(`refused ${what}: the runner is poisoned; reload`);
  }
  if (!globalThis.__exactProduction && DEVELOPMENT_STORE && Stage && quiet !== 2) {
    const prev = Stage;
    Stage = null;
    if (quiet) Quiet = quiet;
    try { return commit(f, what, finished, presenceSnap); }
    finally {
      Quiet = 0;
      Stage = prev;
    }
  }
  Probes?.capture();
  const attempt = (Writes = []);
  const touched = globalThis.__exactCommitTraps !== false ? new Set() : null;
  Commands = [];
  Out = [];
  Landed = [];
  Sends = [];
  Refresh = [];
  Finishes = finished ? [finished] : [];
  Refused = null;
  Why = '';
  let refused = null,
    refusalAlerted = false;
  for (const n of Unasked.splice(0)) if (!n.gone) stale(n, DIRTY);
  time();
  const was = Now.v,
    wasFrozen = Sounds.frozen === true,
    undo = [],
    saved = Resources.map(r => r.save()),
    // by mutation: an instance's come and go with it (each.js `ownMut`)
    held = Mutations.map(m => [m, m.ticket, m.tickets, m.unsent, m.concluded, m.sends]),
    store = Store.save(),
    queued = Sched?.save(),
    writes = Ov.save();
  const cause = Origin.cause();
  let sound, ok = true,
    // where a refusal stops it (`Why`)
    step = Booting ? 'building the view' : `running the ${what}`;
  Origin.as(cause, () => {
    try {
      if (globalThis.__exactCommitTraps !== false) Touched = touched;
      const beforeLocale = LocaleCommit?.();
      untracked(f);
      step = 'landing its writes and sends';
      tick();
      for (const [n, v] of Writes) {
        if (n.t && !conforms(v, n.t))
          throw new Refusal(`a write does not conform to its slot's type: ${JSON.stringify(v)}`);
        if (n.name && long(v)) throw tooLong(n.name);
        undo.push([n, n.v]);
        write(n, v);
        if (n.m && !n.landing) n.m.forget(undo);
      }
      LocaleCommit?.(beforeLocale);
      for (const [m, source, args, own] of Sends) m.send(source, args, undo, own);
      // an assignment beside a send wins
      for (const [n] of Writes) if (n.m && !n.landing && Sends.some(x => x[0] === n.m)) n.m.forget(undo);
      for (const [r, reasking] of Refresh) r.force(undo, reasking);
      // runner/src/runner/router.rs `change`
      if (RouterValid && !RouterValid()) throw new Refusal('invalid router value');
      step = 'settling its derives and resources';
      settle();
      // A store write re-asks the resources that read the store, until quiet.
      for (let k = 0; Store.dirty && k < 4; k++) {
        Store.dirty = false;
        for (const r of Resources) if (r.store) r.revise(undo);
        settle();
      }
      // gated tasks and sequences over the settled state, inside the rollback (LLP 1092 D8, LLP 1125 D2)
      step = 'arming its tasks and sequences';
      Tabs.prepare?.();
      Sched?.gates();
      sound = Sounds.gate?.();
      if (globalThis.__exactCommitTraps !== false) Touched = null;
    } catch (e) {
      if (globalThis.__exactCommitTraps !== false) Touched = null;
      ok = false;
      for (const [n, v] of undo.reverse()) write(n, v);
      // nor its time: the clock's readers read as they did
      if (Now.v !== was) {
        Now.v = was;
        for (const o of Now.obs) stale(o, DIRTY);
      }
      // new list members end through their refusal callbacks (each.js)
      Resources.forEach((r, k) => k < saved.length && r.restore(saved[k]));
      for (const [m, ...h] of held) [m.ticket, m.tickets, m.unsent, m.concluded, m.sends] = h;
      Sched?.restore(queued);
      Ov.restore(writes);
      Store.restore(store);
      // what would have gone says so (ts-stream.js, ts-data.js)
      for (const go of Out) go.refused?.(e?.message ?? e);
      Out = [];
      Commands = [];
      Landed = [];
      Refused = e;
      if (!globalThis.__exactProduction && DEVELOPMENT_STORE) refused = e;
      if (globalThis.__exactCommitTraps !== false && e instanceof EvaluationTrap) {
        refusalAlerted = refuseTrap(what, attempt.actions, e, quiet);
      } else say(`refused ${what}: ${e.message}`);
      // `String`: a TypeError's name too
      Why = why(step, e instanceof Refusal ? e.message : String(e));
      if (!(e instanceof Refusal)) console.error(e);
      Restoring = true;
      try {
        settle();
      } catch {
      } finally {
        Restoring = false;
      }
    }
  });
  if (globalThis.__exactCommitTraps !== false && ok && attempt.actions)
    for (const n of touched) if (n.effect) n.by = addActions(n.by, attempt.actions);
  const writesList = PersistCommit ? Writes : null,
    [out, cmds, landed, finishes] = [Out, Commands, Landed, Finishes],
    changed = Sched?.changed(queued);
  Output?.made(cmds, cause);
  // A key handler's preventDefault/stopPropagation act on its event before the dispatch ends, a tree update a view
  // transition defers too (review C3).
  if (KeyEvent || Propagating)
    for (const c of cmds.filter(c => c[0] === 'preventDefault' || c[0] === 'stopPropagation')) {
      cmds.splice(cmds.indexOf(c), 1);
      command(...c);
    }
  Writes = Finishes = null;
  unpark();
  // Freeze releases streams and stops sequences even when the tree waits for a view transition.
  if (ok) {
    if (PersistCommit && writesList.length) PersistCommit(writesList);
    PrepareTasks?.(); // retires the task preparations this commit superseded (mount.js)
    if (Sounds.frozen && Open.size) closeLetGo(inflight, say);
    if (Output && Sounds.frozen === true && !wasFrozen) Output.freeze(cmds, sound);
    else Sounds.committed?.(sound);
  }
  // What the commit would have sent and did not is refused, whatever stopped its tree update (a hook that threw, a
  // poisoned tree, a tail a view transition never ran): an answer's batches that wait for it too (ts-stream.js).
  let sent = 0, finishesDone = false;
  const finish = applied => {
    if (finishesDone) return;
    finishesDone = true;
    let firstErr, threw = false;
    for (const f of finishes) {
      try { f(applied); }
      catch (err) { if (!threw) { firstErr = err; threw = true; } else console.error(err); }
    }
    if (threw) throw firstErr;
  };
  const unrun = why => {
    let firstErr, threw = false;
    const safe = g => { try { g(); } catch (err) { if (!threw) { firstErr = err; threw = true; } else console.error(err); } };
    safe(() => finish(false));
    safe(() => Output?.done(cmds));
    for (const go of out.splice(sent)) safe(() => go.refused?.(why));
    for (const follow of out.followUps ?? []) safe(() => follow.refused());
    for (const f of LetGo) safe(f);
    if (threw) throw firstErr;
  };
  const link = Nav?.holdLink();
  const tail = Object.assign(
    () => {
      Output?.done(cmds);
      const wasPoisoned = !globalThis.__exactProduction && DEVELOPMENT_STORE && Poisoned;
      try {
        const result = Origin.as(cause, () => (link ? Nav.withLink(link, update) : update()));
        if (!globalThis.__exactProduction && DEVELOPMENT_STORE && result === false)
          CommitAlerted = refused ? refusalAlerted : !wasPoisoned && Poisoned && quiet !== 2;
        return result;
      } finally {
        unrun('its tree update failed');
      }
    },
    { unrun: () => unrun('its tree update never ran') },
  );
  // the tree update; inside a view transition when it may hand on a shared element's name (LLP 1013.000 D7)
  const update = () => {
    if (Poisoned) {
      say(`refused ${what}: the runner is poisoned; reload`);
      return false;
    }
    for (const f of Before) f();
    // presence measures what it tracks, and what may gain the row, before the tree changes (LLP 1063); when the flush
    // will run no effect it writes nothing, and presence measures nothing (`still`)
    if (Pres) {
      const ops = Probes?.gains() ?? [], still = !due();
      const regions = !still && Queue.some(n => !n.gone && (n.$r || n.$listRows));
      Pres.before({ ops, still, presenceSnap }, Views, regions ? Probes?.departures?.() : undefined);
    }
    const prevActions = globalThis.__exactCommitTraps !== false ? UpdateActions : null;
    if (globalThis.__exactCommitTraps !== false) UpdateActions = attempt.actions ?? null;
    if (!globalThis.__exactProduction && DEVELOPMENT_STORE && quiet === 2) SilentPoison++;
    try {
      flush();
      if (!Poisoned) Tabs.open?.();
      if (!Poisoned) Sched?.made();
    } catch (e) {
      poison(e);
      Sched?.forget();
      finish(false);
      return false;
    } finally {
      if (globalThis.__exactCommitTraps !== false) UpdateActions = prevActions;
      if (!globalThis.__exactProduction && DEVELOPMENT_STORE && quiet === 2) SilentPoison--;
    }
    // A nested commit inside a mount hook or tab open may have poisoned the runner
    // and caught its own error; abort before finishing or running outer commands.
    if (Poisoned) {
      Sched?.forget();
      finish(false);
      return false;
    }
    finish(ok);
    if (Poisoned) {
      Sched?.forget();
      settled(false);
      return false;
    }
    settled(true);
    if (Poisoned) {
      Sched?.forget();
      return false;
    }
    if (!ok) {
      for (const f of LetGo) f();
      return (Sched?.scan(false), false);
    }
    clock.epoch++;
    Store.persist();
    for (const r of Resources) retainedAnswer(r, say);
    while (sent < out.length) out[sent++]();
    if (Open.size) closeLetGo(inflight, say);
    for (const f of LetGo) f();
    for (const c of cmds) command(...c);
    if (!Output?.settled(cmds)) {
      Sounds.apply?.(cmds);
      Sounds.midiApply?.(cmds);
    }
    Sounds.stood?.(sound);
    // after its focus commands, as the wasm host (focus.js); then the focus follows the route (input-glue.js;
    // LLP 1115.000 D4.2)
    if (!Booting) {
      autofocus();
      Input?.arrive();
    }
    // An answer's `then` is armed, due now, once however many land: the next advance runs it as its own commit
    // (LLP 1016.001 D3), under its answer's cause (LLP 1133.002 D12, LLP 1133.023 D7a).
    for (const m of landed)
      if (m.then) {
        m.due = armedAt();
        m.thenCause = cause;
        if (!clock.agent) drive();
      }
    Sched?.scan(true, Sched?.changed(queued) ?? changed); // a free queue's waiting send is due (LLP 1092 D3)
    // The next answer can be synchronous. Dispatch this answer's storage
    // requests first so SQLite receives its writes in answer order.
    const followUps = out.followUps;
    if (followUps) {
      out.followUps = null;
      for (const follow of followUps) follow();
    }
    return true;
  };
  // a Back or Forward is mirrored to the history first, and one the browser animated cuts (router.js `traversal`)
  const deferred = Sh && ok && !Traversal?.();
  if (deferred) Output?.hold(cmds);
  return deferred
    ? Sh.commit(
        tail,
        Queue,
        inflight,
        After,
        cmds.some(c => c[0] === 'startViewTransition'),
        cmds.filter(c => c[0] === 'scrollIntoView').map(c => (c[1]?.[5] != null ? '*' : c[1]?.[0])),
      )
    : tail();
}
/** A commit made again after a write ended or the source became ready (the runner's `commit_again`). Refused while
 * reads are owed (a reconciling ask), they fail, keeping what they show, before a commit publishes it; a refusal of
 * that leaves nothing owed. */
export function recommit(f, what, reader) {
  if (deferForReplacement(() => recommit(f, what, reader))) return;
  const done = commit(f, what),
    owed = done === false ? Resources.filter(r => r.reconciling || r === reader) : [],
    why = Refused?.message;
  if (owed.length) {
    for (const r of owed) r.giveUp(`the commit that asked it again was refused: ${why}`);
    commit(() => {}, 'the reads a refused commit owed');
  }
  return done;
}
/** What runs after each commit's tree update (a loaded piece's publication), before it (the text flow piece puts
 * flowed paragraphs back), and as the clock moves: before each timer or `then` fires, and where an advance lands. */
/** Whether an element's resize report is being delivered (`observers.js`), which a geometry fact's chain reads
 * (`facts.js`). */
export const Reporting = { now: null, watched: new Set(), own: new Set() };
export const After = [],
  Before = [],
  Clocked = [],
  LetGo = [];
/** `-exact-fit` (LLP 1116.001 D1.4): fitted texts are scaled after each tree update (navigation.js `fitText`). */
export const fitTexts = () => installFits(After);
/** SF Symbol effects' stand-ins (LLP 1077 D12) play after each tree update (navigation.js `playSymbolEffects`). */
export const symbolEffects = () => installSymbolEffects(After);
/** Authored scroll offsets (`scrollTop`, `scrollLeft`), set once the commit's tree is in place, as the web host's
 * `pendingScrolls` (a virtualized list builds the rows there first: `$jump`, list.js); and a select's committed
 * `$value` once written or its options change, as glue.js `settleValue` (a reader's pick stands until its action). */
export const Scrolls = new Map(),
  Selects = new Set();
/** What a commit does once its tree is in place: authored scrolls, then the
 * loaded pieces' publications (also after a list's report, list.js). */
export function settled(inCommit) {
  Portals?.place();
  drain();
  Hooks.documentScroll?.mark();
  Paint?.flush();
  Present?.();
  for (const f of After) f();
  globalThis.exact?.documents?.refreshDrag?.();
  // a list's own mounts (list.js); a commit's scan follows its commands
  if (!inCommit && !Booting) autofocus();
}
// `Restoring`: a refused commit's settle over what it put back, which asks nothing. `Unasked`: the resources that
// settle read, and the lists whose elements the refusal took away, which the next commit reads again as it starts: one
// the refused commit was the first to read has nothing put back that answers its arguments. The boot's own offsets
// (`Booting`, mount.js) are no reader's scroll (the web host hears none: its input opens after them): `scroll` skips one
export let Restoring = false;
const Unasked = [];
function drain() {
  for (const [e, o] of Scrolls)
    for (const name in o) {
      const at = o[name];
      if (e[name] !== at) globalThis.exact?.fragment?.cancel(false);
      if (e.$jump) e.$jump(name, at);
      else if (e[name] !== at) {
        if (
          Booting &&
          (at < 0 ||
            Math.min(at, name === 'scrollTop' ? e.scrollHeight - e.clientHeight : e.scrollWidth - e.clientWidth) !==
              e[name])
        )
          // only an offset that moves fires
          e.$bootScroll = e.$bootScrollEnd = true;
        if (clock.agent && e.style.scrollBehavior === 'smooth')
          e.scrollTo({ [name === 'scrollTop' ? 'top' : 'left']: at, behavior: 'instant' });
        else e[name] = at;
      }
    }
  // Options compare as nodes and values: a branch that replaces them with equal values still resets the pick.
  // Reapply an equal value too: the render DOM must mark the first option selected explicitly.
  Scrolls.clear();
  for (const e of Selects)
    if (!e.isConnected) Selects.delete(e);
    else {
      const o = [...e.options],
        v = o.map(x => x.value);
      if (e.$set || o.length !== e.$options?.length || o.some((x, i) => x !== e.$options[i] || v[i] !== e.$values[i])) {
        e.$set = false;
        e.$options = o;
        e.$values = v;
        e.value = e.$value;
      }
    }
}
/** An action: each call is one commit. Its arguments conform to its parameters' types (`types`, after `skip` leading
 * arguments: a row action's row), each then within MAX_STRING when `names` names it a string's, or it is refused before
 * its body runs, as the runner's ArgumentType and StringTooLong. `.t(f)` is a handler whose arguments `f` makes inside
 * the commit (a trap refuses it, LLP 1090 D1), then the event's; on a poisoned runner `f` still runs first, as the
 * runner evaluates them before its poisoned check. */
export function act(fn, types, skip = 0, names, name) {
  const go = a => {
    for (let i = 0; types && i < types.length; i++) {
      if (!conforms(a[i + skip], types[i]))
        throw new Refusal(`argument ${i + 1} does not conform to its parameter's type`);
      if (names?.[i] && long(a[i + skip])) throw tooLong(names[i]);
    }
    fn(...a);
  };
  const a = (...x) => {
    if (deferForReplacement(() => a(...x))) return true;
    return commit(
      globalThis.__exactCommitTraps !== false
        ? () => {
            enterAction(name);
            go(x);
          }
        : () => go(x),
      'action',
    );
  };
  a.t =
    f =>
    function action(...v) {
      if (deferForReplacement(() => action(...v))) return true;
      if (Poisoned)
        try {
          f();
        } catch (e) {
          if (globalThis.__exactCommitTraps !== false && e instanceof EvaluationTrap) {
            if (!globalThis.__exactProduction && DEVELOPMENT_STORE) CommitAlerted = true;
            refuseTrap('action', name ? [name] : null, e, false);
            return false;
          }
          if (!globalThis.__exactProduction && DEVELOPMENT_STORE) CommitAlerted = false;
          return say(`refused action: ${e.message}`);
        }
      return commit(
        globalThis.__exactCommitTraps !== false
          ? () => {
              enterAction(name);
              go([...f(), ...v]);
            }
          : () => go([...f(), ...v]),
        'action',
      );
    };
  return a;
}
/** The emitter registers actions in table order. */
export function namedActions(table) {
  const names = table.split(' ');
  let i = 0;
  return (fn, types, skip, labels) => act(fn, types, skip, labels, names[i++]);
}
/** The host commands, by name; a loaded piece adds its own (list.js `scrollIntoView`). */
export const Hosts = {
  // media.js's where a plan has media; without any, the same refusal
  requestFullscreen: id =>
    id === undefined ? say('requestFullscreen refused: not built on this host yet')
    : Media ? Media.requestFullscreen(id) : say(`requestFullscreen: refused: no video with id "${id}"`),
  // an element's, by id (minesweeper F3); list.js takes a row's
  scrollIntoView: (id, block, inline, behavior) => {
    const e = liveById(id);
    if (e) e.scrollIntoView({ block: block ?? 'start', inline: inline ?? 'nearest', behavior: behavior ?? 'auto' });
    else say(`scrollIntoView "${id}" refused: no live node with that id`);
  },
  // LLP 1101.004 R3
  scrollBy: (id, x, y) => {
    const e = liveById(id);
    if (e) e.scrollBy(x, y);
    else say(`scrollBy "${id}" refused: no live node with that id`);
  },
};
// commands.js's, each by name as the compiled plan imported it for an action that names it (emit.rs, LLP 1047.002 D1):
// a factory over the journal and whether the agent drives the page; one no action names is never linked
export function useCommands(table) {
  for (const name in table) Hosts[name] = table[name](say, () => agentMode());
}
// The voice table's and the MIDI queue's commands (LLP 1096 D5, LLP 1125 D7): the runtime's own, never a host's;
// sounds.js and midi.js apply a commit's once it stood, and transport.js reads the sequences in the gate step and plays
// them once it stood (LLP 1125 D2).
export const Sounds = {
  apply: null,
  own: new Set(['playSound', 'playSounds', 'stopSounds', 'setSounds', 'sendMIDI', 'requestMIDIAccess']),
  gate: null,
  committed: null,
  stood: null,
  seq: null,
  midi: null,
  midiApply: null,
  settling: false,
  beatAt: null,
};
function command(name, args, from) {
  const f = Hosts[name], cause = Origin.from(from);
  say(`command ${name}`);
  if (Sounds.own.has(name)) return;
  if (Origin.refused?.(name, cause, args)) return;
  if (f) Origin.as(cause, () => (f.cause ? f(cause, ...args) : f.origin ? f(cause.origin, ...args) : f(...args)));
  else say(`refused: ${name} is not a command this runtime carries`);
}
// `performanceNow()` is elapsed time: the driver's clock under the agent and in a render, else the
// page's since it started; a timer commits at its due time. A reader of `performanceNow()` is
// re-evaluated at each commit made at a later time, as the runner marks the clock read dirty
// (instance/deps.rs), and never by the clock moving alone. Not a write: no commit counts it as a change.
export const Now = node(null, 0);
export function tick() {
  if (Now.v !== clock.now) {
    Now.v = clock.now;
    for (const o of Now.obs) stale(o, DIRTY);
  }
}
// The runtime's objects for lazy chunks (rt-link.js).
Object.assign(Link, {
  clock,
  every,
  commit,
  journal,
  advance,
  drive,
  wall: () => performance.now() - start,
  nextMutation: () => Mutations.reduce((due, m) => Math.min(due, m.due ?? Infinity, m.next ?? Infinity), Infinity),
  fireTimer: t => fire(t.cause ? () => Origin.as(t.cause, t.action) : t.action),
  busy: () => !!Writes,
  poisoned: () => Poisoned,
  untracked,
  catchUp,
  write,
  writeItem,
  waitingShared: (next, leaving) => Tabs.waitingShared?.(next, leaving) ?? null,
  pauseTimers,
  Origin,
  Invocation,
  LetGo,
});
/** The app's data sources (LLP 1016). `answer(source, args, store)` gives `{v}` now, `{req}` (an HTTP request the host
 * runs, then `parse`s), a Promise (an executor-local continuation: TypeScript), or `null` while the source is not
 * ready; `ready(f)` calls `f` once it is. `uploads`: the uploads asked, none until ts-data.js installs uploads.js's
 * `ledger` (LLP 1016.000 D10). */
export const data = {
  answer: () => null,
  parse: null,
  q: [],
  ready: f => data.q.push(f),
  uploads: { at() {}, ends: (r, t, ...c) => c, kept: r => r.value },
};
/** The page's `localStorage` keys of a kind: "exact.<kind>.<name>", or in a development build
 * "exact.<kind>.@<digest>/<name>", its app's own on the origin the dev server's apps share (LLP 1116.004 D8).
 * The durable store's kind is "secret" (LLP 1018). */
export const Kept = kind => `exact.${kind}.${DEVELOPMENT_STORE ? `@${DEVELOPMENT_STORE}/` : ''}`;
// Release builds bind the same prefix for persisted slots, the kept scheme, and the kept locale.
const RELEASE_STATE = null;
export const statePrefix = () => RELEASE_STATE ?? Kept("state");
export const Store = {
  map: new Map(),
  writes: [],
  pending: new Map(),
  dirty: false,
  get(k) {
    return globalThis.__exactRender ? undefined : this.map.get(k);
  },
  // Outside a render, keeping what is already kept is no write, as the runner's `Store::set`.
  // `wrote`: the cause of the answer that writes, from its store facade (admission.js `createSecretFacade`); null
  // where no answer can be named.
  set(k, v, wrote = null) {
    if (globalThis.__exactRender) throw new Error("a render's store is empty and refuses writes"); // LLP 1048.000 D9
    const same = v == null ? !this.map.has(k) : this.map.get(k) === v;
    if (v != null && same) return;
    if (!same) this.leased?.get(k)?.(); // a lease's write arms its recovery (storage-environment.js `exclusiveSecret`)
    if (v == null) this.map.delete(k);
    else this.map.set(k, v);
    this.writes.push([k, v]);
    if (Writes) this.dirty = true;
    Rev++;
    if (Writes) return;
    // The runner asks the store's readers again under the cause of the answer that wrote, in its reply's commit or its
    // let-go continuation's (`reply.rs`, `module_work.rs`). Here data code runs outside every commit and the answer
    // that wrote is not known for certain, so the commit that follows has what a data-code call made at the write is
    // admitted under (LLP 1133.023 D7a, "Data code"), joined with `wrote`: never more than the answer whose facade
    // wrote, and no input. A write no answer made, from a commit with no cause, has none.
    const cause = !wrote && Origin.current?.none ? Origin.current : Origin.noInput(Origin.join(Origin.dataCause(), wrote));
    const owed = LateStoreCause;
    LateStoreCause = Origin.join(owed, cause);
    if (owed) return;
    queueMicrotask(() => {
      const cause = LateStoreCause;
      LateStoreCause = null;
      Store.persist();
      lateReaders(cause.none ? null : cause);
      Origin.as(cause, () => recommit(lateIdle, 'a store write outside a commit'));
    });
  }, // kept now, whatever that commit's settlement does; the commit asks the store's readers again
  save() {
    return [new Map(this.map), this.writes.length];
  },
  restore([m, n]) {
    this.map = m;
    this.writes.length = n;
    this.dirty = false;
  },
  // Kept across visits by store.js, which a plan whose data module reads or writes the store links; without one,
  // nothing writes it and there is nothing to load.
  persist() {},
  load() {},
  /** Another tab's write of key `k` (`v`, or null removed): taken, unless this tab's own write of it is owed, and the
   * store's readers asked again, as after a write outside a commit (the runner's `store_changed`). */
  peer(k, v) {
    if (this.pending.has(k) || this.writes.some(w => w[0] === k) || (this.map.get(k) ?? null) === v) return;
    if (v == null) this.map.delete(k);
    else this.map.set(k, v);
    Rev++;
    lateReaders();
    Origin.asNone(() => recommit(lateIdle, "another tab's store write"));
  },
};
// A release build's DEVELOPMENT_STORE is null: it inspects nothing, and its bundle drops the inspection's code.
export const Inspections = DEVELOPMENT_STORE
  ? resourceInspection(true, () => clock.now)
  : { track() {}, begin() {}, placeholder() {}, stoodIn() {}, take() {}, fail() {} };
// Each new request can interrupt an agent clock jump so its reply lands before the next timer.
// A queued style refresh runs at the browser's microtask checkpoint without interrupting the jump.
export const inflight = { n: 0 };
// A development build's only: the dev page's hold asks for it so, as a bundled page serves no rt.js; not on `exact`,
// which says the runtime is up.
if (DEVELOPMENT_STORE) globalThis.__exactPressFeedback = pressFeedback;
// The launch and agent ledger names busy elements by test ID or the view ID that `tree` uses.
export const busy = () =>
  [...document.querySelectorAll('[aria-busy="true"]')].map(el => el.getAttribute('data-testid') ?? String(viewId(el)));
export { gridValue } from './grid.js';
export { Pc } from './lower.js';
export { svgTransform, svgGeometry } from './svg-transform.js';
export { ds, x_querySelectorAll } from './dataset.js';
export { ht } from './hatches.js';
export { pf } from './perf.js';
export { onResize, onIntersect } from './observers.js';
export { decorationRecord, atomFacesRecord } from './shape.js';
// ---------------------------------------------------------------- the roster (runner/src/stdlib.rs)
export * from './roster.js'; // the roster's pure entries
// the router (LLP 1038), its own file
export * from './router.js';
export { queues, gated, ownedTasks } from './schedule.js'; // queued sends and gated tasks (LLP 1092), their own file
export { timerWaits } from './timer-waits.js';
export { resEach, owned, own, ownedMut, ownMut, keptOwned, rowPath } from './each.js';
