// Persisted state's first value on the web JS target. Run alone, `bun test ./host/web-js/persist.test.js`: it loads
// rt.js under the same stand-ins as store.test.js.
import { test, expect, mock } from "bun:test";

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
      "persisted state mode: the stored value does not fit list<enum<\"light\", \"dark\">>: the initial value stands",
    ]);
  } finally {
    if (saved) Object.defineProperty(globalThis, "localStorage", saved); else delete globalThis.localStorage;
  }
});
