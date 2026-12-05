// Persisted state (LLP 1116 D5) lives in the page's `localStorage`.
// `persist window` uses `sessionStorage` and adds "#window." to the key.
// The encoding is the runner's (runner/src/runner/persist.rs): JSON text, a number as JSON's (non-finite
// ones as "NaN", "Infinity", "-Infinity", -0 as `-0`), an option as `null`
// or its value, a list as an array. Read as the slot is made, before the
// first commit; a key absent at launch stays absent until a standing commit
// leaves the slot at another storable value, and from then on every standing
// value is stored. Types are the emitter's `surface_type_json`: "n",
// "s", "b", ["e", members] for an enum, ["?", t], ["[", t].
import { After, statePrefix, W, recommit, say, Origin, usePersistCommit } from './rt.js';

const LIMIT = 16384, APP = statePrefix(), WINDOW = APP + '#window.', Kept = [], Initial = new Map(), BootRead = new Map(), Resting = new Map();
const NONFINITE = { NaN: NaN, Infinity: Infinity, '-Infinity': -Infinity };
const UTF8 = new TextEncoder();
const bytes = text => UTF8.encode(text).length;
// Every UTF-16 code unit encodes to at most 3 UTF-8 bytes, so short strings skip TextEncoder.
const overLimit = text => (text.length * 3 > LIMIT ? bytes(text) : 0);
// A type as the runner's journal names it (`type_name`, runner/src/runner/persist.rs).
const name = t => typeof t === 'string' ? { n: 'number', s: 'string', b: 'bool' }[t]
  : t[0] === 'e' ? `enum<${t[1].map(m => JSON.stringify(m)).join(', ')}>` : t[0] === '?' ? `option<${name(t[1])}>` : `${name(t[1])}[]`;
// Invariants: `k.rest !== undefined` implies `Resting.has(k.s.n) && (k.s.n.devPersist === 0 || k.s.n.devPersist === k.rest)`;
// `k.oversized !== null` and `k.unread` each imply `k.rest !== undefined`;
// `k.s.n.devPersist === 1` iff this slot is not resting and its key is known to be absent from storage.
const leaveRest = k => {
  if (k.rest === undefined) return;
  k.rest = undefined;
  k.restSize = 0;
  k.oversized = null;
  k.unread = false;
  k.s.n.devPersist = k.last === null ? 1 : undefined;
  Resting.delete(k.s.n);
};

/** `v`, parsed JSON, as a value of type `t`; `undefined` when it is not one. */
function revive(v, t) {
  if (t === 'n') return typeof v === 'number' ? v : typeof v === 'string' && Object.hasOwn(NONFINITE, v) ? NONFINITE[v] : undefined;
  if (t === 's') return typeof v === 'string' ? v : undefined;
  if (t === 'b') return typeof v === 'boolean' ? v : undefined;
  // A member a later version of the app dropped does not fit, as the runner's `conforms` has it.
  if (t[0] === 'e') return typeof v === 'string' && t[1].includes(v) ? v : undefined;
  if (t[0] === '?') return v === null ? null : revive(v, t[1]);
  if (t[0] !== '[' || !Array.isArray(v)) return undefined;
  const out = v.map(x => revive(x, t[1]));
  return out.includes(undefined) ? undefined : out;
}

function encode(v, t) {
  if (t === 'n') return Number.isFinite(v) ? (Object.is(v, -0) ? '-0' : JSON.stringify(v)) : `"${v}"`;
  if (typeof t === 'string' || t[0] === 'e') return JSON.stringify(v);
  if (t[0] === '?') return v == null ? 'null' : encode(v, t[1]);
  return `[${v.map(x => encode(x, t[1])).join(',')}]`;
}

/** Leave a resting key as soon as a standing commit moves the slot off it, before any view transition defers `After`. */
function onCommitted(writes) {
  if (!Resting.size) return;
  let first = null, seen = null;
  for (const w of writes) {
    const n = w[0], k = Resting.get(n);
    if (!k || n === first) continue;
    if (seen) { if (seen.has(n)) continue; seen.add(n); }
    else if (first) seen = new Set([first, n]);
    else first = n;
    if (k.last !== null) { leaveRest(k); if (!Resting.size) return; continue; }
    const text = encode(n.v, k.t);
    if (text !== k.rest && text !== k.oversized && overLimit(text) <= LIMIT) {
      leaveRest(k);
      if (!Resting.size) return;
    } else {
      k.s.n.devPersist = k.restSize <= LIMIT && text !== k.rest ? k.rest : 0;
    }
  }
}

/** Persisted slot `slot`'s first value: the stored one where it fits type `t`, else `initial`. */
export function stored(slot, initial, t, windowScoped = false) {
  Initial.set(slot, initial);
  const key = (windowScoped ? WINDOW : APP) + slot;
  let text = null;
  BootRead.delete(key);
  try {
    text = windowScoped ? sessionStorage.getItem(key) : localStorage.getItem(key);
    BootRead.set(key, text == null);
  } catch {}
  if (text == null) return initial;
  let v;
  try { if (overLimit(text) <= LIMIT) v = revive(JSON.parse(text), t); } catch {}
  if (v !== undefined) return v;
  say(`persisted state ${slot}: the stored value does not fit ${name(t)}: the initial value stands`);
  return initial;
}

/** Keep signal `s` (persisted slot `slot` of type `t`) in the store; a key absent at launch stays absent until it changes. */
export function keep(s, slot, t, windowScoped = false) {
  const area = windowScoped ? 'sessionStorage' : 'localStorage', key = (windowScoped ? WINDOW : APP) + slot;
  const carried = s.n.devPersistCarried;
  delete s.n.devPersistCarried;
  const bootAbsent = BootRead.get(key);
  BootRead.delete(key);
  let last = null, absent = bootAbsent === true, unread = false;
  try {
    last = globalThis[area].getItem(key) ?? null;
    absent = last == null;
  } catch {
    if (bootAbsent === undefined) { absent = true; unread = true; }
  }
  let rest, restSize = 0;
  if (absent && carried !== 1) {
    const carriedSize = typeof carried === 'string' ? overLimit(carried) : LIMIT + 1;
    rest = carriedSize <= LIMIT ? carried : encode(s.n.v, t);
    restSize = carriedSize <= LIMIT ? carriedSize : overLimit(rest);
  } else {
    unread = false;
  }
  s.n.devPersist = rest !== undefined
    ? (restSize <= LIMIT && typeof carried === 'string' && encode(s.n.v, t) !== rest ? rest : 0)
    : last === null && carried === 1 ? 1 : undefined;
  const k = { s, slot, t, area, key, last, rest, restSize, unread, oversized: null, failed: null };
  if (rest !== undefined) Resting.set(s.n, k);
  Kept.push(k);
  if (Kept.length === 1) {
    usePersistCommit(onCommitted);
    After.push(flush);
    globalThis.addEventListener?.('storage', peer);
  }
}

/** Another tab of the app wrote a persisted slot, or removed it (LLP 1030.004 D2): the value is app-wide, as a Mac app's
 * `UserDefaults` are, so this tab takes it, or the initial value, in a commit of its own. */
function peer(e) {
  for (const k of Kept) {
    if (e.key != null && e.key !== k.key) continue;
    try { if (e.storageArea !== globalThis[k.area]) continue; } catch { continue; }
    const text = e.key == null ? null : e.newValue;
    if (text === k.last && !(text == null && k.rest !== undefined && encode(k.s.n.v, k.t) !== k.rest)) continue;
    let v;
    try { v = text == null ? Initial.get(k.slot) : overLimit(text) <= LIMIT ? revive(JSON.parse(text), k.t) : undefined; } catch {}
    if (v === undefined) continue;
    k.last = text;
    k.unread = false;
    if (k.rest === undefined) k.s.n.devPersist = text === null ? 1 : undefined;
    Origin.asNone(() => recommit(() => W(k.s, v), "another tab's persisted state"));
  }
}

function flush() {
  for (const k of Kept) {
    const text = encode(k.s.n.v, k.t);
    if (text !== k.failed) k.failed = null;
    if (text === k.last) continue;
    if (text === k.oversized) continue;
    k.oversized = null;
    if (k.unread) {
      let existing;
      try { existing = globalThis[k.area].getItem(k.key) ?? null; } catch {
        if (text === k.rest && k.restSize <= LIMIT) continue;
      }
      if (existing !== undefined) {
        k.unread = false;
        if (existing !== null) leaveRest(k);
      }
    }
    if (text === k.rest && k.restSize <= LIMIT) continue;
    const size = text === k.rest ? k.restSize : overLimit(text);
    if (size > LIMIT) {
      say(`persisted state ${k.slot}: ${size} bytes is over the ${LIMIT} a persisted value may hold: not kept (the store keeps its last value)`);
      if (k.rest !== undefined) k.oversized = text;
      else k.last = text;
      continue;
    }
    leaveRest(k);
    try { globalThis[k.area].setItem(k.key, text); k.last = text; k.failed = null; k.s.n.devPersist = undefined; say(`store ${k.key}`); }
    catch (e) {
      if (k.last === null) k.s.n.devPersist = 1;
      if (k.failed !== text) { k.failed = text; say(`persisted state ${k.slot}: write failed: ${e}`); }
    }
  }
}
