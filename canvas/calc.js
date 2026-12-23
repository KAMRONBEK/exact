// `calc()`, `min()`, `max()` and `clamp()` in a canvas colour or font
// (color/src/calc.rs): the caller reads the literals.

export const NUMBER = 0, PERCENT = 1, ANGLE = 2, LENGTH = 3;
const MAX_DEPTH = 32;
const CONSTANTS = new Map([["e", Math.E], ["pi", Math.PI], ["infinity", Infinity], ["-infinity", -Infinity], ["nan", NaN]]);

/**
 * The math function `text` starts with, as `{ value, kind, end }`, or null.
 * `literal` reads one lowercase number, percentage or dimension as `[value, kind]`.
 */
export function math(text, literal) {
  let at = 0, depth = 0;
  const eat = (char) => { const found = text[at] === char; if (found) at++; return found; };
  // A comment alone does not separate `+` or `-` from its operands.
  function space() {
    for (let found = false; ;) {
      if (/[ \t\n\r\f]/.test(text.charAt(at))) { found = true; at++; }
      else if (text.startsWith("/*", at)) { const end = text.indexOf("*/", at + 2); at = end < 0 ? text.length : end + 2; }
      else return found;
    }
  }
  function word() {
    const start = at;
    while (/[\w.%+-]/.test(text.charAt(at))) at++;
    return text.slice(start, at).toLowerCase();
  }
  function sum() {
    let a = product();
    while (a) {
      const start = at, spaced = space(), op = text[at];
      if (!spaced || (op !== "+" && op !== "-")) { at = start; break; }
      at++;
      const b = space() ? product() : null;
      a = b && b[1] === a[1] ? [op === "+" ? a[0] + b[0] : a[0] - b[0], a[1]] : null;
    }
    return a;
  }
  function product() {
    let a = value();
    while (a) {
      const start = at;
      space();
      if (eat("*")) {
        const b = value();
        a = b && (a[1] === NUMBER || b[1] === NUMBER) ? [a[0] * b[0], a[1] || b[1]] : null;
      } else if (eat("/")) {
        const b = value();
        a = b && (b[1] === NUMBER || b[1] === a[1]) ? [a[0] / b[0], b[1] === NUMBER ? a[1] : NUMBER] : null;
      } else { at = start; break; }
    }
    return a;
  }
  function value() {
    space();
    const name = word();
    if (eat("(")) return call(name);
    return CONSTANTS.has(name) ? [CONSTANTS.get(name), NUMBER] : literal(name);
  }
  // What follows `name(`, up to its `)`. Bare parentheses have no name.
  function call(name) {
    if (++depth > MAX_DEPTH) return null;
    const v = name === "" || name === "calc" ? sum() : name === "min" || name === "max" ? fold(Math[name]) : name === "clamp" ? clamp() : null;
    space();
    depth--;
    return v && eat(")") ? v : null;
  }
  const comma = () => { space(); return eat(","); };
  function fold(pick) {
    let a = sum();
    while (a && comma()) {
      const b = sum();
      a = b && b[1] === a[1] ? [pick(a[0], b[0]), a[1]] : null;
    }
    return a;
  }
  // `none` leaves a side of clamp() open.
  function clamp() {
    const low = bound(-Infinity), v = comma() ? sum() : null, high = comma() ? bound(Infinity) : null;
    if (!low || !v || !high || [low, high].some(([, kind]) => kind !== null && kind !== v[1])) return null;
    return [Math.max(low[0], Math.min(v[0], high[0])), v[1]];
  }
  function bound(open) {
    space();
    const start = at;
    if (word() === "none") return [open, null];
    at = start;
    return sum();
  }

  const name = word(), result = name && eat("(") ? call(name) : null;
  if (!result) return null;
  // A NaN that leaves the outermost function is zero.
  const most = 3.4028234663852886e38, number = Number.isNaN(result[0]) ? 0 : Math.max(-most, Math.min(most, result[0]));
  return { value: number, kind: result[1], end: at };
}

/**
 * A colour function's arguments with the value of each math function in its
 * place, or null when one does not read (color/src/lib.rs `computed`).
 */
export function computed(args, literal) {
  let out = "";
  for (let open; (open = args.indexOf("(")) >= 0;) {
    let start = open;
    while (/[\w-]/.test(args.charAt(start - 1))) start--;
    const v = math(args.slice(start), literal);
    if (!v) return null;
    // A function ends the word before it and starts a new one after it.
    out += `${args.slice(0, start)} ${v.value}${["", "%", "deg"][v.kind]} `;
    args = args.slice(start + v.end);
  }
  return out + args;
}
