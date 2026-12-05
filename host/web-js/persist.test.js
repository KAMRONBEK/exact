// Persisted state on the web JS target (LLP 1116 D5). Run with --isolate alongside other files that mock rt.js.
import { afterAll, afterEach, expect, mock, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { appDigest, suiteBrowser } from "../../scripts/agent-launch.mjs";
import { engineTests } from "../../scripts/coverage.mjs";
import { spawnOwned, stopAll } from "../../scripts/test-children.mjs";
import { developmentStatePrefix } from "./glue.mjs";

mock.module("./navigation.js", () => import("../web/navigation.js"));
mock.module("./prompt-glue.js", () => ({}));
mock.module("./alert-message.js", () => ({}));
mock.module("./menu-rows.js", () => ({}));
mock.module("./names.js", () => ({ sourceTypes: {} }));
const { Kept, journal } = await import("./rt.js");
const { stored } = await import("./persist.js");

// Only the runner's three spellings revive as a number (runner/src/runner/persist.rs); a stored name that
// Object.prototype holds is a value that does not fit, and the initial value stands.
test("a stored string revives as a number only when it spells NaN, Infinity or -Infinity", () => {
  const saved = Object.getOwnPropertyDescriptor(globalThis, "localStorage"), disk = new Map();
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: key => disk.get(key) ?? null } });
  const first = (text, t) => { disk.set(Kept("state") + "q", text); return stored("q", 7, t); };
  try {
    expect(["\"NaN\"", "\"Infinity\"", "\"-Infinity\"", "-0"].map(text => first(text, "n"))).toEqual([NaN, Infinity, -Infinity, -0]);
    for (const name of ["constructor", "toString", "valueOf", "hasOwnProperty", "__proto__"]) {
      expect([name, first(JSON.stringify(name), "n"), first(JSON.stringify(["Infinity", name]), ["[", "n"])]).toEqual([name, 7, 7]);
    }
  } finally {
    if (saved) Object.defineProperty(globalThis, "localStorage", saved); else delete globalThis.localStorage;
  }
});

// An enum slot keeps a stored member only while the app still declares it, as the runner's conforms() does: a member
// a later version dropped is a value that does not fit, the initial value stands, and the journal names the enum.
test("a stored enum member the app no longer declares does not revive", () => {
  const saved = Object.getOwnPropertyDescriptor(globalThis, "localStorage"), disk = new Map();
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: key => disk.get(key) ?? null } });
  const mode = ["e", ["light", "dark"]];
  const first = (text, initial, t) => { disk.set(Kept("state") + "mode", text); return stored("mode", initial, t); };
  try {
    expect(first("\"dark\"", "light", mode)).toBe("dark");
    expect(first("\"dark\"", null, ["?", mode])).toBe("dark");
    expect(first("null", "light", ["?", mode])).toBe(null);
    expect(first("[\"dark\",\"light\"]", [], ["[", mode])).toEqual(["dark", "light"]);
    const before = journal.length;
    expect(first("\"system\"", "light", mode)).toBe("light");
    expect(first("\"system\"", null, ["?", mode])).toBe(null);
    expect(first("[\"dark\",\"system\"]", [], ["[", mode])).toEqual([]);
    expect(journal.slice(before).map(line => line.replace(/^t=\S* /, ""))).toEqual([
      "persisted state mode: the stored value does not fit enum<\"light\", \"dark\">: the initial value stands",
      "persisted state mode: the stored value does not fit option<enum<\"light\", \"dark\">>: the initial value stands",
      "persisted state mode: the stored value does not fit enum<\"light\", \"dark\">[]: the initial value stands",
    ]);
  } finally {
    if (saved) Object.defineProperty(globalThis, "localStorage", saved); else delete globalThis.localStorage;
  }
});

// ------------------------------------------------------------------ differential against origin/main baseline
// Verbatim origin/main (33ea3333b) persist.js used as the reference oracle for slots that start stored.
const MAIN_PERSIST_SRC = `
const LIMIT = 16384, APP = statePrefix(), WINDOW = APP + '#window.', Kept = [], Initial = new Map();
const NONFINITE = { NaN: NaN, Infinity: Infinity, '-Infinity': -Infinity };
const bytes = text => new TextEncoder().encode(text).length;
const name = t => typeof t === 'string' ? { n: 'number', s: 'string', b: 'bool' }[t]
  : t[0] === 'e' ? \`enum<\${t[1].map(m => JSON.stringify(m)).join(', ')}>\` : t[0] === '?' ? \`option<\${name(t[1])}>\` : \`\${name(t[1])}[]\`;
function revive(v, t) {
  if (t === 'n') return typeof v === 'number' ? v : typeof v === 'string' && Object.hasOwn(NONFINITE, v) ? NONFINITE[v] : undefined;
  if (t === 's') return typeof v === 'string' ? v : undefined;
  if (t === 'b') return typeof v === 'boolean' ? v : undefined;
  if (t[0] === 'e') return typeof v === 'string' && t[1].includes(v) ? v : undefined;
  if (t[0] === '?') return v === null ? null : revive(v, t[1]);
  if (t[0] !== '[' || !Array.isArray(v)) return undefined;
  const out = v.map(x => revive(x, t[1]));
  return out.includes(undefined) ? undefined : out;
}
function encode(v, t) {
  if (t === 'n') return Number.isFinite(v) ? (Object.is(v, -0) ? '-0' : JSON.stringify(v)) : \`"\${v}"\`;
  if (typeof t === 'string' || t[0] === 'e') return JSON.stringify(v);
  if (t[0] === '?') return v == null ? 'null' : encode(v, t[1]);
  return \`[\${v.map(x => encode(x, t[1])).join(',')}]\`;
}
function stored(slot, initial, t, windowScoped = false) {
  Initial.set(slot, initial);
  let text = null;
  try { text = windowScoped ? sessionStorage.getItem(WINDOW + slot) : localStorage.getItem(APP + slot); } catch {}
  if (text == null) return initial;
  let v;
  try { if (bytes(text) <= LIMIT) v = revive(JSON.parse(text), t); } catch {}
  if (v !== undefined) return v;
  say(\`persisted state \${slot}: the stored value does not fit \${name(t)}: the initial value stands\`);
  return initial;
}
function keep(s, slot, t, windowScoped = false) {
  const area = windowScoped ? 'sessionStorage' : 'localStorage', key = (windowScoped ? WINDOW : APP) + slot;
  let last = null;
  try { last = globalThis[area].getItem(key); } catch {}
  Kept.push({ s, slot, t, area, key, last, failed: null });
  if (Kept.length === 1) {
    After.push(flush);
    globalThis.addEventListener?.('storage', peer);
  }
}
function peer(e) {
  for (const k of Kept) {
    if (e.key != null && e.key !== k.key) continue;
    try { if (e.storageArea !== globalThis[k.area]) continue; } catch { continue; }
    const text = e.key == null ? null : e.newValue;
    if (text === k.last) continue;
    let v;
    try { v = text == null ? Initial.get(k.slot) : bytes(text) <= LIMIT ? revive(JSON.parse(text), k.t) : undefined; } catch {}
    if (v === undefined) continue;
    k.last = text;
    Origin.asNone(() => recommit(() => W(k.s, v), "another tab's persisted state"));
  }
}
function flush() {
  for (const k of Kept) {
    const text = encode(k.s.n.v, k.t);
    if (text !== k.failed) k.failed = null;
    if (text === k.last) continue;
    if (bytes(text) > LIMIT) { say(\`persisted state \${k.slot}: \${bytes(text)} bytes is over the \${LIMIT} a persisted value may hold: not kept (the store keeps its last value)\`); k.last = text; continue; }
    try { globalThis[k.area].setItem(k.key, text); k.last = text; k.failed = null; say(\`store \${k.key}\`); }
    catch (e) { if (k.failed !== text) { k.failed = text; say(\`persisted state \${k.slot}: write failed: \${e}\`); } }
  }
}
return { stored, keep };
`;

function compilePersistBody(src) {
  const rtImport = /^import \{[^}]+\} from '\.\/rt\.js';\n/m;
  expect(rtImport.test(src)).toBe(true);
  return src
    .replace(rtImport, "")
    .replace(/\bexport function /g, "function ")
    + "\nreturn { stored, keep };\n";
}

function makeHarness(factory, specs, initialLocal, initialSession, opts = {}) {
  const PREFIX = "exact.app/test.diff/state.";
  const local = new Map(initialLocal), session = new Map(initialSession);
  const writes = [], journalOut = [];
  let failRead = opts.failRead ?? 0, failWrite = opts.failWrite ?? false, readCount = 0;
  const makeArea = (area, map) => ({
    getItem(key) {
      const idx = ++readCount;
      if (typeof failRead === "function" ? failRead(idx, area, key) : failRead > 0) {
        if (typeof failRead === "number") failRead--;
        throw new Error("read blocked");
      }
      return map.has(key) ? map.get(key) : null;
    },
    setItem(key, val) {
      if (failWrite) throw new Error("quota");
      const text = String(val);
      map.set(key, text);
      writes.push([area, key, text]);
    },
    removeItem(key) { map.delete(key); },
    clear() { map.clear(); },
  });
  const localStorage = makeArea("localStorage", local);
  const sessionStorage = makeArea("sessionStorage", session);
  const otherArea = makeArea("other", new Map());
  let tab = null;

  function boot(checkpoint = null, overrideSpecs = specs) {
    const After = [], listeners = { storage: [], pagehide: [], pageshow: [] };
    const pendingAfter = [], deferred = [];
    let persistCommit = null, frozen = false, activeWrites = null, liveDiv = false;
    const fakeGlobal = {
      localStorage, sessionStorage,
      addEventListener(type, fn) { (listeners[type] ??= []).push(fn); },
    };
    const Origin = { asNone: fn => fn() };
    const say = msg => journalOut.push(msg);
    const W = (s, v) => {
      if (activeWrites) activeWrites.push([s.n, s.n.v]);
      s.n.v = v;
    };
    const runCommit = (fn, { refuse = false, animate = false } = {}) => {
      const prevWrites = activeWrites;
      const list = [];
      activeWrites = list;
      let ok = true;
      try {
        fn();
        if (refuse || (liveDiv && slots.denom && slots.denom.n.v === 0)) ok = false;
      } catch { ok = false; }
      finally { activeWrites = prevWrites; }
      if (!ok) {
        for (let i = list.length - 1; i >= 0; i--) list[i][0].v = list[i][1];
      } else if (persistCommit && list.length) {
        persistCommit(list);
      }
      const runAfter = () => { for (const f of After) f(); };
      if (ok && animate) pendingAfter.push(runAfter);
      else runAfter();
      return ok;
    };
    const recommit = fn => {
      if (frozen) { deferred.push(() => runCommit(fn)); return undefined; }
      return runCommit(fn);
    };
    const mod = factory(After, () => PREFIX, W, recommit, say, Origin, f => { persistCommit = f; }, fakeGlobal, localStorage, sessionStorage);
    const slots = {};
    for (const spec of overrideSpecs) {
      const fromStore = mod.stored(spec.slot, spec.initial, spec.t, !!spec.window);
      const entry = checkpoint && Object.hasOwn(checkpoint, spec.slot) ? checkpoint[spec.slot] : undefined;
      const hasMeta = entry !== null && typeof entry === "object" && Object.hasOwn(entry, "$carried");
      const val = entry !== undefined ? (hasMeta ? entry.$carried : entry) : fromStore;
      const n = { v: val };
      if (hasMeta && (entry.devPersist === 0 || entry.devPersist === 1 || typeof entry.devPersist === "string")) n.devPersistCarried = entry.devPersist;
      const s = { n };
      mod.keep(s, spec.slot, spec.t, !!spec.window);
      slots[spec.slot] = s;
    }
    runCommit(() => {});
    tab = {
      slots,
      write: (slot, val) => W(slots[slot], val),
      commit: (fn, o) => runCommit(fn, o),
      setDiv: v => { liveDiv = v; },
      finishTransition() { const f = pendingAfter.shift(); if (f) f(); },
      flushAllTransitions() { while (pendingAfter.length) pendingAfter.shift()(); },
      freeze() { frozen = true; },
      thaw() { frozen = false; while (deferred.length) deferred.shift()(); },
      pagehide() { deferred.length = 0; frozen = false; for (const f of listeners.pagehide) f({ persisted: true }); },
      pageshow() { for (const f of listeners.pageshow) f({ persisted: true }); },
      peer(key, newValue, area = "localStorage") {
        const map = area === "localStorage" ? local : area === "sessionStorage" ? session : null;
        if (map) {
          if (key == null) map.clear();
          else if (newValue == null) map.delete(key);
          else map.set(key, String(newValue));
        }
        const storageArea = area === "localStorage" ? localStorage : area === "sessionStorage" ? sessionStorage : otherArea;
        for (const f of listeners.storage) f({ key, newValue, storageArea });
      },
      checkpoint(withPersistFlag = true) {
        const cp = {};
        for (const spec of overrideSpecs) {
          const n = slots[spec.slot].n;
          cp[spec.slot] = withPersistFlag && n.devPersist !== undefined ? { $carried: n.v, devPersist: n.devPersist } : n.v;
        }
        return cp;
      },
    };
    return tab;
  }

  boot();
  return {
    get tab() { return tab; },
    boot,
    has: (area, key) => (area === "session" ? session : local).has(key),
    setFailWrite: v => { failWrite = v; },
    setFailRead: n => { failRead = n; },
    snapshot: () => ({
      writes: writes.slice(),
      local: [...local.entries()].sort(),
      session: [...session.entries()].sort(),
      values: Object.fromEntries(specs.map(sp => [sp.slot, tab.slots[sp.slot].n.v])),
      journal: journalOut.slice(),
    }),
  };
}

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0; a = (a + 0x6D2B79F5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test("differential: stored slots match origin/main byte-for-byte across commits, transitions, checkpoints, pagehide and restores", () => {
  const realSrc = readFileSync(resolve(import.meta.dir, "persist.js"), "utf8");
  const args = ["After", "statePrefix", "W", "recommit", "say", "Origin", "usePersistCommit", "globalThis", "localStorage", "sessionStorage"];
  const mainFactory = new Function(...args, MAIN_PERSIST_SRC);
  const realFactory = new Function(...args, compilePersistBody(realSrc));
  const mode = ["e", ["light", "dark"]];
  const specs = [
    { slot: "tone", initial: "default", t: "s", window: false },
    { slot: "denom", initial: 1, t: "n", window: false },
    { slot: "mode", initial: "light", t: mode, window: false },
    { slot: "draft", initial: "blank", t: "s", window: true },
  ];
  const PREFIX = "exact.app/test.diff/state.";
  const BIG_A = "a".repeat(16500), BIG_B = "b".repeat(16500);
  const strVals = ["default", "dark", "light", BIG_A, BIG_B];
  const numVals = [0, 1, 2, -0];
  const modeVals = ["light", "dark"];
  const peerPayloads = [null, '"dark"', '"light"', '"default"', "42", '"system"', JSON.stringify(BIG_A), "{bad"];

  // 500 seeded runs with all slots starting stored (including valid and invalid boot bytes).
  for (let seed = 1; seed <= 500; seed++) {
    const rng = mulberry32(seed);
    const pick = arr => arr[Math.floor(rng() * arr.length)];
    const initLocal = [
      [PREFIX + "tone", pick(['"dark"', '"default"', "42", "{bad"])],
      [PREFIX + "denom", pick(["2", "1", '"nope"'])],
      [PREFIX + "mode", pick(['"dark"', '"light"', '"system"'])],
    ];
    const initSession = [[PREFIX + "#window.draft", pick(['"saved"', '"blank"', "99"])]];
    const failBoot = rng() < 0.15 ? Math.floor(rng() * 6) : 0;
    const base = makeHarness(mainFactory, specs, initLocal, initSession, { failRead: failBoot });
    const cur = makeHarness(realFactory, specs, initLocal, initSession, { failRead: failBoot });
    expect(cur.snapshot(), `seed ${seed} boot`).toEqual(base.snapshot());

    const both = fn => { fn(base); fn(cur); };
    for (let step = 0; step < 24; step++) {
      const op = Math.floor(rng() * 11);
      if (op <= 3) {
        const slot = pick(specs).slot;
        const val = slot === "denom" ? pick(numVals) : slot === "mode" ? pick(modeVals) : pick(strVals);
        const refuse = rng() < 0.15, animate = rng() < 0.35;
        both(h => h.tab.commit(() => h.tab.write(slot, val), { refuse, animate }));
      } else if (op === 4) {
        both(h => h.tab.finishTransition());
      } else if (op === 5) {
        both(h => h.tab.freeze());
      } else if (op === 6) {
        both(h => h.tab.thaw());
      } else if (op === 7) {
        const bf = rng() < 0.5;
        both(h => { h.tab.pagehide(); if (bf) h.tab.pageshow(); });
      } else if (op === 8) {
        const allPresent = specs.every(sp => base.has(sp.window ? "session" : "local", PREFIX + (sp.window ? "#window." : "") + sp.slot));
        const carry = !allPresent || rng() < 0.7;
        both(h => h.boot(carry ? h.tab.checkpoint() : null));
      } else if (op === 9) {
        const isClear = rng() < 0.25;
        const spec = pick(specs);
        const area = rng() < 0.1 ? "other" : spec.window ? "sessionStorage" : "localStorage";
        const key = isClear ? null : rng() < 0.1 ? PREFIX + "other" : PREFIX + (spec.window ? "#window." : "") + spec.slot;
        const payload = isClear ? null : pick(peerPayloads);
        both(h => h.tab.peer(key, payload, area));
      } else {
        const fw = rng() < 0.4, div = rng() < 0.2;
        both(h => { h.setFailWrite(fw); h.tab.setDiv(div); });
      }
      expect(cur.snapshot(), `seed ${seed} step ${step} op ${op}`).toEqual(base.snapshot());
    }
    both(h => { h.tab.thaw(); h.tab.flushAllTransitions(); });
    expect(cur.snapshot(), `seed ${seed} end`).toEqual(base.snapshot());
  }

  // Mixed store: slots starting stored still match origin/main byte-for-byte even beside unstored siblings.
  for (let seed = 1; seed <= 100; seed++) {
    const rng = mulberry32(1000 + seed);
    const pick = arr => arr[Math.floor(rng() * arr.length)];
    const initLocal = [[PREFIX + "tone", pick(['"dark"', "42"])], [PREFIX + "mode", pick(['"dark"', '"system"'])]];
    const base = makeHarness(mainFactory, specs, initLocal, []);
    const cur = makeHarness(realFactory, specs, initLocal, []);
    const storedOnly = snap => ({
      writes: snap.writes.filter(([, k]) => k === PREFIX + "tone" || k === PREFIX + "mode"),
      local: snap.local.filter(([k]) => k === PREFIX + "tone" || k === PREFIX + "mode"),
      values: { tone: snap.values.tone, mode: snap.values.mode },
    });
    expect(storedOnly(cur.snapshot()), `mixed ${seed} boot`).toEqual(storedOnly(base.snapshot()));
    const both = fn => { fn(base); fn(cur); };
    for (let step = 0; step < 16; step++) {
      const slot = pick(specs).slot;
      const val = slot === "denom" ? pick(numVals) : slot === "mode" ? pick(modeVals) : pick(strVals);
      const refuse = rng() < 0.15, animate = rng() < 0.3;
      both(h => h.tab.commit(() => h.tab.write(slot, val), { refuse, animate }));
      if (rng() < 0.4) both(h => h.tab.finishTransition());
      expect(storedOnly(cur.snapshot()), `mixed ${seed} step ${step}`).toEqual(storedOnly(base.snapshot()));
    }
    both(h => h.tab.flushAllTransitions());
    expect(storedOnly(cur.snapshot()), `mixed ${seed} end`).toEqual(storedOnly(base.snapshot()));
  }
});

test("unstored slots stay absent until a standing commit leaves rest, handle boot read throws, and avoid per-commit UTF-8 work", () => {
  const realSrc = readFileSync(resolve(import.meta.dir, "persist.js"), "utf8");
  const args = ["After", "statePrefix", "W", "recommit", "say", "Origin", "usePersistCommit", "globalThis", "localStorage", "sessionStorage"];
  const mainFactory = new Function(...args, MAIN_PERSIST_SRC);
  const realFactory = new Function(...args, compilePersistBody(realSrc));
  const PREFIX = "exact.app/test.diff/state.";
  const BIG1 = "z".repeat(16500), BIG2 = "y".repeat(16500);

  // 1. Boot getItem throw in keep() matches origin/main when storage already holds a value or invalid bytes.
  for (const seedVal of ['"dark"', "42"]) {
    const specs = [{ slot: "tone", initial: "default", t: "s", window: false }];
    const base = makeHarness(mainFactory, specs, [[PREFIX + "tone", seedVal]], [], { failRead: 2 });
    const cur = makeHarness(realFactory, specs, [[PREFIX + "tone", seedVal]], [], { failRead: 2 });
    expect(cur.snapshot()).toEqual(base.snapshot());
    base.tab.commit(() => base.tab.write("tone", "default"));
    cur.tab.commit(() => cur.tab.write("tone", "default"));
    expect(cur.snapshot()).toEqual(base.snapshot());
    expect(cur.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);
  }

  // 2. Same-commit write-and-revert stays absent; two standing commits during a held view transition store the return.
  const h = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  expect(h.snapshot().local).toEqual([]);
  h.tab.commit(() => {
    h.tab.write("tone", "dark");
    h.tab.write("tone", "default");
  });
  expect(h.snapshot().local).toEqual([]);
  // Two standing commits while view transition defers After: first leaves rest, second returns to default.
  h.tab.commit(() => h.tab.write("tone", "dark"), { animate: true });
  h.tab.commit(() => h.tab.write("tone", "default"), { animate: true });
  h.tab.flushAllTransitions();
  expect(h.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  // 3. Peer write to an unstored slot moves it out of rest; subsequent return to initial writes through.
  const hp = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  expect(hp.snapshot().local).toEqual([]);
  hp.tab.peer(PREFIX + "tone", '"dark"');
  expect(hp.tab.slots.tone.n.v).toBe("dark");
  hp.tab.commit(() => hp.tab.write("tone", "default"));
  expect(hp.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  // 4. Zero per-commit TextEncoder.encode() allocations for unchanged stored or oversized values.
  const origEncode = TextEncoder.prototype.encode;
  let encodeCalls = 0;
  TextEncoder.prototype.encode = function (...a) { encodeCalls++; return origEncode.apply(this, a); };
  try {
    const bigSpecs = Array.from({ length: 64 }, (_, i) => ({ slot: `s${i}`, initial: "x".repeat(16000), t: "s", window: false }));
    const seeded = bigSpecs.map(sp => [PREFIX + sp.slot, JSON.stringify(sp.initial)]);
    const perf = makeHarness(realFactory, bigSpecs, seeded, []);
    encodeCalls = 0;
    for (let i = 0; i < 60; i++) perf.tab.commit(() => {});
    expect(encodeCalls).toBe(0);

    // 4a. Zero per-commit TextEncoder.encode() allocations for untouched 16,000-char resting slots too.
    const restingOne = makeHarness(realFactory, [{ slot: "long", initial: "x".repeat(16000), t: "s", window: false }], [], []);
    expect(restingOne.snapshot().local).toEqual([]);
    encodeCalls = 0;
    for (let i = 0; i < 60; i++) restingOne.tab.commit(() => {});
    expect(encodeCalls).toBe(0);

    const restingMany = makeHarness(realFactory, bigSpecs, [], []);
    expect(restingMany.snapshot().local).toEqual([]);
    encodeCalls = 0;
    for (let i = 0; i < 60; i++) restingMany.tab.commit(() => {});
    expect(encodeCalls).toBe(0);

    const over = makeHarness(realFactory, [{ slot: "big", initial: BIG1, t: "s", window: false }], [], []);
    expect(over.snapshot().local).toEqual([]);
    expect(over.snapshot().journal.filter(l => l.includes("16502 bytes"))).toHaveLength(1);
    encodeCalls = 0;
    for (let i = 0; i < 16; i++) over.tab.commit(() => over.tab.write("big", BIG1));
    expect(encodeCalls).toBe(0);
    // Switching to another oversized string and back logs all three occurrences, matching origin/main.
    over.tab.commit(() => over.tab.write("big", BIG2));
    over.tab.commit(() => over.tab.write("big", BIG1));
    expect(over.snapshot().journal.filter(l => l.includes("16502 bytes"))).toHaveLength(3);
    expect(over.snapshot().local).toEqual([]);
    // 4b. Assigning a 1 MiB string 64 times to the same resting slot in one commit encodes no more than origin/main.
    const BIG_1M = "a".repeat(1024 * 1024);
    const repeatBase = makeHarness(mainFactory, [
      { slot: "tone", initial: "default", t: "s", window: false },
      { slot: "draft", initial: "blank", t: "s", window: true },
    ], [], []);
    const repeatCur = makeHarness(realFactory, [
      { slot: "tone", initial: "default", t: "s", window: false },
      { slot: "draft", initial: "blank", t: "s", window: true },
    ], [], []);
    encodeCalls = 0;
    repeatBase.tab.commit(() => { for (let i = 0; i < 64; i++) repeatBase.tab.write("tone", BIG_1M); });
    const baseSingle = encodeCalls;
    encodeCalls = 0;
    repeatCur.tab.commit(() => { for (let i = 0; i < 64; i++) repeatCur.tab.write("tone", BIG_1M); });
    expect(encodeCalls).toBeLessThanOrEqual(baseSingle);
    encodeCalls = 0;
    repeatCur.tab.commit(() => { for (let i = 0; i < 64; i++) repeatCur.tab.write("tone", BIG_1M); });
    expect(encodeCalls).toBe(0);
    encodeCalls = 0;
    repeatBase.tab.commit(() => {
      for (let i = 0; i < 64; i++) { repeatBase.tab.write("tone", BIG_1M + "x"); repeatBase.tab.write("draft", BIG_1M + "y"); }
    });
    const baseDual = encodeCalls;
    encodeCalls = 0;
    repeatCur.tab.commit(() => {
      for (let i = 0; i < 64; i++) { repeatCur.tab.write("tone", BIG_1M + "x"); repeatCur.tab.write("draft", BIG_1M + "y"); }
    });
    expect(encodeCalls).toBeLessThanOrEqual(baseDual);
  } finally {
    TextEncoder.prototype.encode = origEncode;
  }

  // 5. Confirmed miss in stored() survives a throwing second getItem() in keep().
  const missThenThrow = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], [], {
    failRead: idx => idx === 2,
  });
  expect(missThenThrow.snapshot().local).toEqual([]);
  expect(missThenThrow.snapshot().writes).toEqual([]);
  missThenThrow.tab.commit(() => missThenThrow.tab.write("tone", "dark"));
  expect(missThenThrow.snapshot().local).toEqual([[PREFIX + "tone", '"dark"']]);
  // Contrast: invalid stored bytes read in stored() followed by a throwing keep() getItem still match origin/main.
  const badThenThrowBase = makeHarness(mainFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", "42"]], [], {
    failRead: idx => idx === 2,
  });
  const badThenThrowCur = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", "42"]], [], {
    failRead: idx => idx === 2,
  });
  expect(badThenThrowCur.snapshot()).toEqual(badThenThrowBase.snapshot());

  // 6. Peer localStorage.clear() resets a resting slot whose displayed value moved to an oversized string.
  const overClearBase = makeHarness(mainFactory, [{ slot: "tone", initial: BIG1, t: "s", window: false }], [], []);
  const overClearCur = makeHarness(realFactory, [{ slot: "tone", initial: BIG1, t: "s", window: false }], [], []);
  overClearBase.tab.commit(() => overClearBase.tab.write("tone", BIG2));
  overClearCur.tab.commit(() => overClearCur.tab.write("tone", BIG2));
  overClearBase.tab.peer(null, null);
  overClearCur.tab.peer(null, null);
  expect(overClearCur.tab.slots.tone.n.v).toBe(BIG1);
  expect(overClearCur.tab.slots.tone.n.v).toBe(overClearBase.tab.slots.tone.n.v);
  expect(overClearCur.snapshot().local).toEqual([]);
  // Also normal initializer -> oversized (including under a deferred view transition) -> clear() resets and stays absent.
  for (const animate of [false, true]) {
    const normOver = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
    normOver.tab.commit(() => normOver.tab.write("tone", BIG2), { animate });
    normOver.tab.peer(null, null);
    normOver.tab.flushAllTransitions();
    expect(normOver.tab.slots.tone.n.v).toBe("default");
    expect(normOver.snapshot().local).toEqual([]);
  }

  // 7. Refused or deferred peer recommit on a resting slot leaves the key absent and peer bytes intact.
  const refusedPeer = makeHarness(realFactory, [
    { slot: "denom", initial: 1, t: "n", window: false },
    { slot: "tone", initial: "default", t: "s", window: false },
  ], [], []);
  refusedPeer.tab.setDiv(true);
  refusedPeer.tab.peer(PREFIX + "denom", "0");
  expect(refusedPeer.tab.slots.denom.n.v).toBe(1);
  expect(refusedPeer.snapshot().writes).toEqual([]);
  refusedPeer.tab.commit(() => refusedPeer.tab.write("tone", "dark"));
  expect(refusedPeer.snapshot().local).toEqual([[PREFIX + "denom", "0"], [PREFIX + "tone", '"dark"']]);
  expect(refusedPeer.snapshot().writes).toEqual([["localStorage", PREFIX + "tone", '"dark"']]);

  const deferredPeer = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  deferredPeer.tab.freeze();
  deferredPeer.tab.peer(PREFIX + "tone", '"dark"');
  deferredPeer.tab.commit(() => {});
  expect(deferredPeer.snapshot().writes).toEqual([]);
  deferredPeer.tab.thaw();
  expect(deferredPeer.tab.slots.tone.n.v).toBe("dark");
  expect(deferredPeer.snapshot().writes).toEqual([]);
  deferredPeer.tab.commit(() => deferredPeer.tab.write("tone", "default"));
  expect(deferredPeer.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  // Peer writing the initial value itself while resting stands and leaves rest cleanly.
  const samePeer = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  samePeer.tab.peer(PREFIX + "tone", '"default"');
  expect(samePeer.tab.slots.tone.n.devPersist).toBeUndefined();
  samePeer.tab.commit(() => samePeer.tab.write("tone", "dark"));
  samePeer.tab.commit(() => samePeer.tab.write("tone", "default"));
  expect(samePeer.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  // 8. Dev reload checkpoints flush owed unstored choices (including return-to-initial and multi-reload retry)
  // while keeping untouched resting slots absent.
  const devFail = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], [], { failWrite: true });
  devFail.tab.commit(() => devFail.tab.write("tone", "dark"));
  expect(devFail.snapshot().local).toEqual([]);
  const cpFail = devFail.tab.checkpoint(true);
  devFail.setFailWrite(false);
  devFail.boot(cpFail);
  expect(devFail.tab.slots.tone.n.v).toBe("dark");
  expect(devFail.snapshot().local).toEqual([[PREFIX + "tone", '"dark"']]);
  devFail.boot(null);
  expect(devFail.tab.slots.tone.n.v).toBe("dark");
  // Deferred view transition choice carried across dev reload flushes on replacement boot.
  const devAnim = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  devAnim.tab.commit(() => devAnim.tab.write("tone", "dark"), { animate: true });
  expect(devAnim.snapshot().local).toEqual([]);
  devAnim.boot(devAnim.tab.checkpoint(true));
  expect(devAnim.snapshot().local).toEqual([[PREFIX + "tone", '"dark"']]);
  // Chosen "dark" then returned to "default" while setItem threw -> still owed -> flushes "default" across two reloads.
  const devReturn = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], [], { failWrite: true });
  devReturn.tab.commit(() => devReturn.tab.write("tone", "dark"));
  devReturn.tab.commit(() => devReturn.tab.write("tone", "default"));
  devReturn.boot(devReturn.tab.checkpoint(true));
  expect(devReturn.snapshot().local).toEqual([]);
  devReturn.setFailWrite(false);
  devReturn.boot(devReturn.tab.checkpoint(true));
  expect(devReturn.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);
  // Untouched dependent slot (`state b = a persist` after `a` changed) and edited default stay absent on dev reload.
  const devDep = makeHarness(realFactory, [
    { slot: "a", initial: "before", t: "s", window: false },
    { slot: "b", initial: "before", t: "s", window: false },
    { slot: "tone", initial: "default", t: "s", window: false },
  ], [], []);
  devDep.tab.commit(() => devDep.tab.write("a", "after"));
  expect(devDep.snapshot().local).toEqual([[PREFIX + "a", '"after"']]);
  devDep.boot(devDep.tab.checkpoint(true), [
    { slot: "a", initial: "before", t: "s", window: false },
    { slot: "b", initial: "after", t: "s", window: false },
    { slot: "tone", initial: "system", t: "s", window: false },
  ]);
  expect(devDep.tab.slots.b.n.v).toBe("before");
  expect(devDep.tab.slots.tone.n.v).toBe("default");
  expect(devDep.snapshot().local).toEqual([[PREFIX + "a", '"after"']]);
  // Normal default -> oversized (still resting) -> dev reload -> return to default stays absent.
  const devOverRest = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], []);
  devOverRest.tab.commit(() => devOverRest.tab.write("tone", BIG1));
  devOverRest.boot(devOverRest.tab.checkpoint(true));
  devOverRest.tab.commit(() => devOverRest.tab.write("tone", "default"));
  expect(devOverRest.snapshot().local).toEqual([]);

  // 9. Storage access denied at boot (both reads and writes throw), then granted before an unrelated commit:
  // an empty store stays empty; a non-empty store matches origin/main; an explicit choice while denied still flushes.
  let denied = true;
  const deniedEmpty = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], [], {
    failRead: () => denied, failWrite: true,
  });
  expect(deniedEmpty.snapshot().local).toEqual([]);
  expect(deniedEmpty.snapshot().writes).toEqual([]);
  deniedEmpty.tab.commit(() => {});
  expect(deniedEmpty.snapshot().local).toEqual([]);
  denied = false;
  deniedEmpty.setFailWrite(false);
  deniedEmpty.tab.commit(() => {});
  expect(deniedEmpty.snapshot().local).toEqual([]);
  expect(deniedEmpty.snapshot().writes).toEqual([]);
  deniedEmpty.tab.commit(() => deniedEmpty.tab.write("tone", "dark"));
  expect(deniedEmpty.snapshot().local).toEqual([[PREFIX + "tone", '"dark"']]);

  let deniedStored = true;
  const dsBase = makeHarness(mainFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], [], {
    failRead: () => deniedStored, failWrite: true,
  });
  const dsCur = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], [], {
    failRead: () => deniedStored, failWrite: true,
  });
  deniedStored = false;
  dsBase.setFailWrite(false);
  dsCur.setFailWrite(false);
  dsBase.tab.commit(() => {});
  dsCur.tab.commit(() => {});
  expect(dsCur.snapshot().local).toEqual(dsBase.snapshot().local);
  expect(dsCur.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  let deniedChosen = true;
  const dc = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [], [], {
    failRead: () => deniedChosen, failWrite: true,
  });
  dc.tab.commit(() => dc.tab.write("tone", "dark"));
  dc.tab.commit(() => dc.tab.write("tone", "default"));
  deniedChosen = false;
  dc.setFailWrite(false);
  dc.tab.commit(() => {});
  expect(dc.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  // 10. A slot that first gains `persist` during development rests at the value it carried onto the screen.
  const gainPersist = makeHarness(realFactory, [{ slot: "tone", initial: "new", t: "s", window: false }], [], []);
  gainPersist.boot({ tone: "old" }, [{ slot: "tone", initial: "new", t: "s", window: false }]);
  expect(gainPersist.tab.slots.tone.n.v).toBe("old");
  expect(gainPersist.snapshot().local).toEqual([]);
  gainPersist.boot(null, [{ slot: "tone", initial: "new", t: "s", window: false }]);
  expect(gainPersist.tab.slots.tone.n.v).toBe("new");
  expect(gainPersist.snapshot().local).toEqual([]);
  gainPersist.boot({ tone: "old" }, [{ slot: "tone", initial: "new", t: "s", window: false }]);
  gainPersist.tab.commit(() => gainPersist.tab.write("tone", "new"));
  expect(gainPersist.snapshot().local).toEqual([[PREFIX + "tone", '"new"']]);

  // 11. Stored "dark" -> peer removes key while setItem fails (or frozen) -> writes recover -> dev reload flushes.
  const peerFailBase = makeHarness(mainFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], []);
  const peerFailCur = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], []);
  peerFailBase.setFailWrite(true);
  peerFailCur.setFailWrite(true);
  peerFailBase.tab.peer(PREFIX + "tone", null);
  peerFailCur.tab.peer(PREFIX + "tone", null);
  expect(peerFailCur.snapshot()).toEqual(peerFailBase.snapshot());
  peerFailBase.setFailWrite(false);
  peerFailCur.setFailWrite(false);
  peerFailBase.boot(peerFailBase.tab.checkpoint());
  peerFailCur.boot(peerFailCur.tab.checkpoint());
  expect(peerFailCur.snapshot()).toEqual(peerFailBase.snapshot());
  expect(peerFailCur.snapshot().local).toEqual([[PREFIX + "tone", '"default"']]);

  const peerFreezeBase = makeHarness(mainFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], []);
  const peerFreezeCur = makeHarness(realFactory, [{ slot: "tone", initial: "default", t: "s", window: false }], [[PREFIX + "tone", '"dark"']], []);
  peerFreezeBase.tab.freeze();
  peerFreezeCur.tab.freeze();
  peerFreezeBase.tab.peer(PREFIX + "tone", null);
  peerFreezeCur.tab.peer(PREFIX + "tone", null);
  peerFreezeBase.boot(peerFreezeBase.tab.checkpoint());
  peerFreezeCur.boot(peerFreezeCur.tab.checkpoint());
  expect(peerFreezeCur.snapshot()).toEqual(peerFreezeBase.snapshot());
  expect(peerFreezeCur.snapshot().local).toEqual([[PREFIX + "tone", '"dark"']]);

  // 12. Normal "before" -> oversized -> initializer edited to "after" during dev -> choosing "after" writes it;
  // an oversized initializer itself is never duplicated in the checkpoint.
  const devOverEdit = makeHarness(realFactory, [{ slot: "tone", initial: "before", t: "s", window: false }], [], []);
  devOverEdit.tab.commit(() => devOverEdit.tab.write("tone", BIG1));
  const cpOver = devOverEdit.tab.checkpoint(true);
  expect(cpOver.tone.devPersist).toBe('"before"');
  devOverEdit.boot(cpOver, [{ slot: "tone", initial: "after", t: "s", window: false }]);
  expect(devOverEdit.tab.slots.tone.n.v).toBe(BIG1);
  expect(devOverEdit.snapshot().local).toEqual([]);
  devOverEdit.boot(devOverEdit.tab.checkpoint(true), [{ slot: "tone", initial: "after", t: "s", window: false }]);
  expect(devOverEdit.snapshot().local).toEqual([]);
  devOverEdit.tab.commit(() => devOverEdit.tab.write("tone", "after"));
  expect(devOverEdit.snapshot().local).toEqual([[PREFIX + "tone", '"after"']]);

  const devHugeInit = makeHarness(realFactory, [{ slot: "huge", initial: BIG1, t: "s", window: false }], [], []);
  expect(devHugeInit.tab.checkpoint(true).huge.devPersist).toBe(0);
  devHugeInit.tab.commit(() => devHugeInit.tab.write("huge", BIG2));
  expect(devHugeInit.tab.checkpoint(true).huge.devPersist).toBe(0);
  devHugeInit.boot(devHugeInit.tab.checkpoint(true), [{ slot: "huge", initial: "after", t: "s", window: false }]);
  expect(devHugeInit.snapshot().local).toEqual([]);
  devHugeInit.tab.commit(() => devHugeInit.tab.write("huge", "after"));
  expect(devHugeInit.snapshot().local).toEqual([[PREFIX + "huge", '"after"']]);
});

// ------------------------------------------------------------------ Browser end-to-end bar
const ENGINES = ["chromium", "firefox", "webkit"];
const engineTest = await engineTests(ENGINES);
const root = resolve(import.meta.dir, "../..");
const BIG_Z = "z".repeat(16500), BIG_Y = "y".repeat(16500), BIG_X = "x".repeat(16500);
const source = `routes nav
  home "/" render=client

component Repro
  state tone = "default" persist
  state a = "before" persist
  state b = a persist
  state denom = 1 persist
  state mode: enum<"light", "dark"> = "light" persist
  state huge = "${BIG_Z}" persist
  state draft = "blank" persist window
  state enabled = false
  derive quotient = enabled ? 1 / denom : 0
  action pick(next: string)
    tone = next
  action pickAnimated(next: string)
    tone = next
    startViewTransition()
  action pickA(next: string)
    a = next
  action pickB(next: string)
    b = next
  action pickHuge(next: string)
    huge = next
  action pickDraft(next: string)
    draft = next
  action refuse
    tone = "bad"
    denom = 0
    enabled = true
  view
    column
      text \`Tone: \${tone}\` testId="tone"
      text \`Pair: \${a}:\${b}\` testId="pair"
      text \`Mode: \${mode}\` testId="mode"
      text \`Draft: \${draft}\` testId="draft"
      text \`Huge: \${huge.length}\` testId="huge"
      text \`Quotient: \${quotient}\` testId="quotient"
      button "Dark" testId="dark" press=pick("dark")
      button "Default" testId="default" press=pick("default")
      button "Dark animated" testId="dark-anim" press=pickAnimated("dark")
      button "Default animated" testId="default-anim" press=pickAnimated("default")
      button "Big tone" testId="tone-big" press=pick("${BIG_X}")
      button "Change a" testId="change-a" press=pickA("after")
      button "Choose b" testId="change-b" press=pickB("custom")
      button "Reset b" testId="reset-b" press=pickB("before")
      button "Huge2" testId="huge2" press=pickHuge("${BIG_Y}")
      button "Huge1" testId="huge1" press=pickHuge("${BIG_Z}")
      button "HugeShort" testId="huge-short" press=pickHuge("short")
      button "Draft1" testId="draft1" press=pickDraft("note")
      button "Refuse" testId="refuse" press=refuse
`;

let dir, server, prefix;
async function ensureFixture() {
  if (server) return;
  mkdirSync(resolve(root, "target"), { recursive: true });
  dir = mkdtempSync(resolve(root, "target/persist-test-"));
  const dist = resolve(dir, "dist");
  prefix = developmentStatePrefix(appDigest(realpathSync(dir)));
  writeFileSync(resolve(dir, "app.json"), JSON.stringify({ name: "Persist", app: { id: "test.persist", name: "Persist" } }));
  writeFileSync(resolve(dir, "app.contract"), source);
  const build = Bun.spawn([process.execPath, "host/web-js/build.mjs", dir, "--render", "none", "--out", dist], {
    cwd: root, stdout: "pipe", stderr: "pipe",
  });
  const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
  expect(status, stdout + stderr).toBe(0);
  server = Bun.serve({
    hostname: "127.0.0.1", port: 0,
    async fetch({ url }) {
      const path = new URL(url).pathname;
      const file = Bun.file(resolve(dist, path === "/" ? "index.html" : path.slice(1)));
      return await file.exists() ? new Response(file) : new Response(null, { status: 404 });
    },
  });
}

async function withPage(engine, fn) {
  await ensureFixture();
  const browser = await suiteBrowser(engine);
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    await fn(page);
  } finally {
    await context.close();
  }
}

const open = async page => {
  await page.goto(server.url.href);
  await page.waitForSelector("#exact-root[data-boot-ms]");
};
const storeOf = (page, area = "localStorage") => page.evaluate(a => ({ ...globalThis[a] }), area);

afterEach(() => stopAll());
afterAll(() => {
  server?.stop(true);
  if (dir) rmSync(dir, { recursive: true, force: true });
});

for (const engine of ENGINES) {
  engineTest[engine](`${engine}: issue #2792 defect 1: fresh mount keeps no persisted keys until a choice, and returning to the initial value writes it`, () => withPage(engine, async page => {
    await open(page);
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: default");
    expect(await storeOf(page, "localStorage")).toEqual({});
    expect(await storeOf(page, "sessionStorage")).toEqual({});

    // Re-assigning the initial value or refusing a commit still writes nothing.
    await page.getByTestId("default").click();
    await page.getByTestId("refuse").click();
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: default");
    expect(await storeOf(page, "localStorage")).toEqual({});

    // Choosing Dark stores only tone; reload restores Dark.
    await page.getByTestId("dark").click();
    expect(await storeOf(page, "localStorage")).toEqual({ [prefix + "tone"]: '"dark"' });
    await open(page);
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: dark");

    // Returning to the initial value stores "default" (it does not remove the key).
    await page.getByTestId("default").click();
    expect(await storeOf(page, "localStorage")).toEqual({ [prefix + "tone"]: '"default"' });
    await open(page);
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: default");
    expect(await storeOf(page, "localStorage")).toEqual({ [prefix + "tone"]: '"default"' });

    // Window-scoped persisted state writes only to sessionStorage once chosen.
    await page.getByTestId("draft1").click();
    expect(await storeOf(page, "sessionStorage")).toEqual({ [prefix + "#window.draft"]: '"note"' });
    expect(await storeOf(page, "localStorage")).toEqual({ [prefix + "tone"]: '"default"' });
  }), 60000);
}

engineTest.chromium("changing an initializer's dependency leaves the untouched persisted slot absent", () => withPage("chromium", async page => {
  await open(page);
  expect(await storeOf(page)).toEqual({});
  await page.getByTestId("change-a").click();
  expect(await page.getByTestId("pair").textContent()).toBe("Pair: after:before");
  expect(await storeOf(page)).toEqual({ [prefix + "a"]: '"after"' });

  await page.getByTestId("change-b").click();
  expect(await storeOf(page)).toEqual({ [prefix + "a"]: '"after"', [prefix + "b"]: '"custom"' });
  await page.getByTestId("reset-b").click();
  expect(await storeOf(page)).toEqual({ [prefix + "a"]: '"after"', [prefix + "b"]: '"before"' });
}), 60000);

engineTest.chromium("animated choice followed by returning to the initial value before the view transition finishes writes the key", () => withPage("chromium", async page => {
  await open(page);
  await page.evaluate(() => {
    const callbacks = [];
    document.startViewTransition = cb => {
      let resolveDone;
      const done = new Promise(r => { resolveDone = r; });
      callbacks.push(() => { cb(); resolveDone(); });
      return { ready: Promise.resolve(), updateCallbackDone: done, finished: done, skipTransition() {} };
    };
    globalThis.__releaseTransitions = () => { while (callbacks.length) callbacks.shift()(); };
  });
  await page.getByTestId("dark-anim").click();
  await page.getByTestId("default-anim").click();
  await page.evaluate(() => globalThis.__releaseTransitions());
  expect(await page.getByTestId("tone").textContent()).toBe("Tone: default");
  expect(await storeOf(page)).toEqual({ [prefix + "tone"]: '"default"' });
}), 60000);

engineTest.chromium("oversized initializers and values diagnose once per transition while keeping untouched keys absent", () => withPage("chromium", async page => {
  await open(page);
  const hugeNotices = () => page.evaluate(() => exact.journal.filter(l => l.includes("persisted state huge:") && l.includes("16502 bytes")).length);
  expect(await hugeNotices()).toBe(1);
  expect(await storeOf(page)).toEqual({});

  await page.getByTestId("default").click();
  expect(await hugeNotices()).toBe(1);
  expect(await storeOf(page)).toEqual({});

  await page.getByTestId("huge2").click();
  expect(await hugeNotices()).toBe(2);
  await page.getByTestId("huge1").click();
  expect(await hugeNotices()).toBe(3);
  expect(await storeOf(page)).toEqual({});

  await page.getByTestId("tone-big").click();
  await page.getByTestId("default").click();
  expect(await storeOf(page)).toEqual({});

  await page.getByTestId("huge-short").click();
  expect(await storeOf(page)).toEqual({ [prefix + "huge"]: '"short"' });
}), 60000);

engineTest.chromium("stored invalid bytes and dropped enum members are replaced by the initial value at boot", () => withPage("chromium", async page => {
  await open(page);
  await page.evaluate(p => {
    localStorage.setItem(p + "tone", "42");
    localStorage.setItem(p + "mode", '"system"');
  }, prefix);
  await open(page);
  expect(await page.getByTestId("tone").textContent()).toBe("Tone: default");
  expect(await page.getByTestId("mode").textContent()).toBe("Mode: light");
  expect(await storeOf(page)).toEqual({ [prefix + "tone"]: '"default"', [prefix + "mode"]: '"light"' });
}), 60000);

engineTest.chromium("dev reload flushes an unstored choice after setItem recovers while leaving untouched slots absent", async () => {
  const devDir = mkdtempSync(join(tmpdir(), "exact-persist-dev-"));
  const dist = join(mkdtempSync(join(tmpdir(), "exact-persist-dev-dist-")), "dist");
  const listener = createServer();
  await new Promise(ok => listener.listen(0, "127.0.0.1", ok));
  const port = listener.address().port;
  await new Promise(ok => listener.close(ok));
  const devPrefix = developmentStatePrefix(appDigest(realpathSync(devDir)));
  const contract = (label, gainPersist) => `component App
  state tone = "default" persist
  state mode = "light" persist
  state a = "before" persist
  state b = a persist
  state newly = ${gainPersist ? '"new" persist' : '"old"'}
  action pick(next: string)
    tone = next
  action pickMode(next: string)
    mode = next
  action pickA(next: string)
    a = next
  view
    column
      text "${label}" testId="label"
      text \`Tone: \${tone}\` testId="tone"
      text \`Pair: \${a}:\${b}\` testId="pair"
      text \`Newly: \${newly}\` testId="newly"
      button "Dark" testId="dark" press=pick("dark")
      button "ModeDark" testId="mode-dark" press=pickMode("dark")
      button "ModeLight" testId="mode-light" press=pickMode("light")
      button "Change a" testId="change-a" press=pickA("after")
`;
  writeFileSync(join(devDir, "app.json"), JSON.stringify({ name: "PersistDev", app: { id: "test.persist.dev", name: "PersistDev" } }));
  writeFileSync(join(devDir, "app.contract"), contract("v1", false));
  const dev = spawnOwned(process.execPath, [resolve(root, "host/web/dev.mjs"), "--app", devDir, "--port", String(port)], {
    cwd: root, env: { ...process.env, EXACT_WEB_DIST: dist }, stdio: ["ignore", "pipe", "pipe"],
  });
  let out = "", err = "";
  dev.stderr.on("data", d => { err = (err + d).slice(-4000); });
  const browser = await suiteBrowser("chromium");
  const context = await browser.newContext();
  try {
    await new Promise((ok, fail) => {
      dev.stdout.on("data", d => { out += d; if (out.includes(`127.0.0.1:${port}/`)) ok(); });
      dev.on("error", fail);
      dev.on("exit", code => fail(new Error(`dev loop exited ${code}: ${out}${err}`)));
    });
    const page = await context.newPage();
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.waitForSelector("#exact-root[data-boot-ms]");
    expect(await storeOf(page)).toEqual({});
    await page.getByTestId("change-a").click();
    expect(await storeOf(page)).toEqual({ [devPrefix + "a"]: '"after"' });
    // Block localStorage.setItem while choosing "dark" (and toggling mode back to "light"), then dev reload.
    await page.evaluate(() => {
      Storage.prototype.setItem = () => { throw new Error("quota"); };
    });
    await page.getByTestId("dark").click();
    await page.getByTestId("mode-dark").click();
    await page.getByTestId("mode-light").click();
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: dark");
    expect(await storeOf(page)).toEqual({ [devPrefix + "a"]: '"after"' });
    writeFileSync(join(devDir, "app.contract"), contract("v2", true));
    await page.waitForFunction(() => document.querySelector('[data-testid="label"]')?.textContent === "v2");
    await page.waitForSelector("#exact-root[data-boot-ms]");
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: dark");
    expect(await page.getByTestId("pair").textContent()).toBe("Pair: after:before");
    expect(await page.getByTestId("newly").textContent()).toBe("Newly: old");
    expect(await storeOf(page)).toEqual({
      [devPrefix + "a"]: '"after"',
      [devPrefix + "tone"]: '"dark"',
      [devPrefix + "mode"]: '"light"',
    });
    // Ordinary reload confirms "dark" and "light" persisted, untouched "b" was not written,
    // and newly-persisted "newly" shows its new default "new".
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.waitForSelector("#exact-root[data-boot-ms]");
    expect(await page.getByTestId("tone").textContent()).toBe("Tone: dark");
    expect(await page.getByTestId("newly").textContent()).toBe("Newly: new");
    expect(await storeOf(page)).toEqual({
      [devPrefix + "a"]: '"after"',
      [devPrefix + "tone"]: '"dark"',
      [devPrefix + "mode"]: '"light"',
    });
  } finally {
    await context.close();
    await dev.stop(30_000);
    rmSync(devDir, { recursive: true, force: true });
    rmSync(dirname(dist), { recursive: true, force: true });
  }
}, 180000);

test("a plan without persisted slots drops the persist commit hook from its bundle", async () => {
  const { rolldown } = await import("rolldown");
  const rtPath = resolve(import.meta.dir, "rt.js");
  const bundle = async src => {
    const b = await rolldown({
      input: "entry", tsconfig: false, external: [/^\.\/(?!rt\.js$)/],
      plugins: [{ name: "entry", resolveId: id => id === "entry" ? id : null, load: id => id === "entry" ? src : null }],
    });
    try { return (await b.generate({ format: "es", minify: "dce-only" })).output[0].code; }
    finally { await b.close(); }
  };
  const withoutPersist = await bundle(`import { commit } from ${JSON.stringify(rtPath)}; globalThis.run = commit;`);
  const withPersist = await bundle(`import { commit, usePersistCommit } from ${JSON.stringify(rtPath)}; globalThis.run = [commit, usePersistCommit];`);
  expect(withoutPersist).not.toContain("PersistCommit");
  expect(withoutPersist).not.toContain("writesList");
  expect(withPersist).toMatch(/PersistCommit\s*\(/);
});
