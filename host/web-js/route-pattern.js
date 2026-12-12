// Location and pattern matching shared by the JS router and web servers.
import { Refusal } from './shape.js';
import { canonical, cleanURL, dec, enc, fragmentOf, locationOf, mountedHref, withBase } from '../web/navigation/urls.js';

export { canonical, cleanURL, dec, enc, fragmentOf, locationOf, mountedHref, withBase };

export const segmentOf = v => { if (["", ".", ".."].includes(v)) throw new Refusal("a path parameter cannot be empty, `.` or `..`"); return enc(v, b => !/[A-Za-z0-9\-_.!~*'()]/.test(String.fromCharCode(b))); };
/** A built page's filesystem path keeps separators, percent signs and filename-reserved bytes escaped, and a Windows
 * device name (`CON`, `NUL`, `COM1`, `LPT¹`…, with any extension) its first letter, so no segment is a name Windows
 * refuses ("Naming Files, Paths, and Namespaces"). */
export function filePathOf(path) {
  const escape = c => '%' + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0');
  return path.split('/').map(s => decodeURIComponent(s)
    .replace(/[%/\\:*?"<>|\x00-\x1f]/g, escape)
    .replace(/[. ]+$/, s => [...s].map(escape).join(''))
    .replace(/^(?:con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])(?=\.|$)/i, s => escape(s[0]) + s.slice(1))).join('/');
}
/** A canonical location's path, its base kept and empty segments dropped: the form in which a page's path and the
 * browser's are compared (page-checkpoint.js `read`; capture.js makes the browser's side itself). */
export const documentPath = location => '/' + location.split('?')[0].split('/').filter(Boolean).join('/');
const segments = p => p === "/" ? [] : p.replace(/^\//, "").split("/");
const Index = new WeakMap();
function indexOf(table) {
  let idx = Index.get(table);
  if (idx) return idx;
  const exact = new Map(), params = [];
  for (let i = 0; i < table.length; i++) {
    const r = table[i]; if (r.notfound) continue;
    const canon = canonical(r.pattern), pat = segments(canon);
    if (pat.some(s => s[0] === ":")) params.push([i, pat]);
    else if (!exact.has(canon)) exact.set(canon, i);
  }
  idx = { exact, params };
  Index.set(table, idx);
  return idx;
}
/** Pattern-only matching (route/src/table.rs): notfound never declares a path.
 * `url` is canonical; escaped slashes stay inside their segment. */
export function matchPattern(table, url, bind = () => {}) {
  const path = url.split("?")[0];
  if (path !== "/" && path.endsWith("/")) return -1;
  const { exact, params } = indexOf(table), hit = exact.get(path);
  if (!params.length) return hit ?? -1;
  const parts = segments(path);
  for (const [i, pat] of params) {
    if (hit !== undefined && i > hit) return hit;
    if (pat.length !== parts.length || !pat.every((s, k) => s[0] === ":" ? parts[k] !== "" : s === parts[k])) continue;
    pat.forEach((s, k) => { if (s[0] === ":") bind(s.slice(1), dec(parts[k], false)); });
    return i;
  }
  return hit ?? -1;
}

/** A browser location relative to a mounted site, or null when it is outside it. */
export function withoutBase(location, base = "/") {
  if (base === "/") return location;
  const root = base.slice(0, -1);
  if (location === root || location.startsWith(root + "?") || location.startsWith(root + "#")) return "/" + location.slice(root.length);
  return location.startsWith(base) ? location.slice(root.length) : null;
}
