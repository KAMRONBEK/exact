// Plan faces (`ExactPlanStack<n>`, src/faces.rs) use `font-display: optional`. Wait up to 100 ms
// for pending faces; on WebKit, drop errored plan rules before the sheet swap and hold each slot
// with a failed buffer-backed `FontFace` so strict CSP and loaded siblings stay intact (#3657).
const PLAN = /^ExactPlanStack\d+$/, FONT_WAIT_MS = 100, MAX_DEPTH = 16;
const DESC = [
  ['weight', 'font-weight'], ['stretch', 'font-stretch'], ['style', 'font-style'],
  ['unicodeRange', 'unicode-range'], ['display', 'font-display'],
];
const ALIAS = {
  bold: '700', 'ultra-condensed': '50%', 'extra-condensed': '62.5%', condensed: '75%', 'semi-condensed': '87.5%',
  'semi-expanded': '112.5%', expanded: '125%', 'extra-expanded': '150%', 'ultra-expanded': '200%',
};
const unquoted = (s) => String(s ?? '').trim().replace(/^["']|["']$/g, '');
const norm = (s, def) => {
  const p = (String(s ?? '').trim().toLowerCase() || def).split(/\s+/).map((t) => (t === 'normal' ? def : ALIAS[t] ?? t));
  return p.length === 2 && p[0] === p[1] ? p[0] : p.join(' ');
};
const ur = (s) => (String(s ?? '').trim() || 'U+0-10FFFF').replace(/\s+/g, '').toUpperCase().replace(/([+-])0+(?=[0-9A-F])/g, '$1');
const keyOf = (fam, w, wd, st, u, dp) => [unquoted(fam), norm(w, '400'), norm(wd, '100%'), norm(st, 'normal'), ur(u), norm(dp, 'auto')].join('\0');
const planFaces = (doc) => (typeof doc === 'object' && doc?.fonts ? [...doc.fonts].filter((f) => PLAN.test(unquoted(f.family))) : []);
const isWebKit = (doc) => ((doc?.defaultView ?? globalThis)?.navigator?.vendor ?? 'Apple Computer, Inc.') === 'Apple Computer, Inc.';
const isFaceRule = (r, Ctor) => Boolean(r?.style && (typeof Ctor === 'function' ? r instanceof Ctor : r.type === 5));
const ruleKey = (r) => {
  const s = r.style, fam = unquoted(s.getPropertyValue('font-family'));
  return PLAN.test(fam) && String(s.getPropertyValue('src') ?? '').trim() ? keyOf(fam, ...DESC.map(([, d]) => s.getPropertyValue(d))) : null;
};
const check = (q, fn, trivial = '') => {
  const t = String(q ?? '').trim();
  if (!t || (trivial && t.toLowerCase() === trivial)) return 1;
  if (!fn) return -1;
  try { return fn(t) ? 1 : 0; } catch { return -1; }
};
const mediaOf = (view, q) => check(q, view?.matchMedia && ((x) => view.matchMedia(x)?.matches), 'all');
const supportsOf = (view, q) => check(q, view?.CSS?.supports && ((x) => view.CSS.supports(x)));

function countRules(rules, seen, ctx, depth) {
  if (!rules) return true;
  if (depth >= MAX_DEPTH) return false;
  const { view, Ctor, LayerCtor, visited } = ctx;
  for (let i = 0; i < rules.length; i++) {
    const r = rules[i];
    if (!r) continue;
    if (isFaceRule(r, Ctor)) {
      const k = ruleKey(r);
      if (k) seen.set(k, (seen.get(k) ?? 0) + 1);
    } else if (r.type === 3) {
      const m = mediaOf(view, r.media?.mediaText), sp = supportsOf(view, r.supportsText);
      if (m < 0 || sp < 0) return false;
      if (!m || !sp || !r.styleSheet || r.styleSheet.disabled || visited.has(r.styleSheet)) continue;
      visited.add(r.styleSheet);
      try { if (!countRules(r.styleSheet.cssRules, seen, ctx, depth + 1)) return false; }
      catch { return false; }
      finally { visited.delete(r.styleSheet); }
    } else if (r.cssRules && r.type !== 1 && r.type !== 6 && r.type !== 7) {
      const isLayer = typeof LayerCtor === 'function'
        ? r instanceof LayerCtor
        : r.type === 0 && typeof r.name === 'string' && !('conditionText' in r);
      const c = r.type === 4 ? mediaOf(view, r.conditionText ?? r.media?.mediaText)
        : r.type === 12 ? supportsOf(view, r.conditionText)
        : isLayer ? 1 : -1;
      if (c < 0) {
        const probe = new Map();
        if (!countRules(r.cssRules, probe, ctx, depth + 1) || probe.size) return false;
        continue;
      }
      if (c && !countRules(r.cssRules, seen, ctx, depth + 1)) return false;
    }
  }
  return true;
}

export function waitForFaces(doc = typeof document === 'object' ? document : null) {
  const pending = planFaces(doc).filter((f) => f.status !== 'loaded' && f.status !== 'error');
  if (!pending.length) return null;
  let timer;
  const loads = Promise.all(pending.map((f) => { try { return f.load().catch(() => {}); } catch { return null; } }));
  return Promise.race([loads, new Promise((r) => { timer = setTimeout(r, FONT_WAIT_MS); })]).finally(() => clearTimeout(timer));
}

export function disableLateFaces(doc = typeof document === 'object' ? document : null) {
  if (!isWebKit(doc)) return 0; // Mutating the face sheet in Chromium rebuilds FontFaceCache (#3490).
  const byKey = new Map();
  let hasError = false;
  for (const f of planFaces(doc)) {
    const k = keyOf(f.family, f.weight, f.stretch, f.style, f.unicodeRange, f.display);
    (byKey.get(k) ?? byKey.set(k, []).get(k)).push(f);
    if (f.status === 'error') hasError = true;
  }
  const view = doc?.defaultView, sheet = hasError ? doc.querySelector?.('style[data-exact-faces]')?.sheet : null;
  if (!sheet || sheet.disabled || mediaOf(view, sheet.media?.mediaText) === 0) return 0;
  const Ctor = view?.CSSFontFaceRule ?? globalThis.CSSFontFaceRule;
  const LayerCtor = view?.CSSLayerBlockRule ?? globalThis.CSSLayerBlockRule;
  const FaceCtor = view?.FontFace ?? globalThis.FontFace;
  if (typeof FaceCtor !== 'function' || typeof doc.fonts.add !== 'function') return 0;
  // CSS Font Loading §4.1 orders CSS-connected faces by stylesheet and rule ahead of script-added
  // faces; align plan rules by order when every preceding stylesheet is readable, else require every
  // face sharing the key to be errored.
  const seen = new Map(), visited = new Set([sheet]), ctx = { view, Ctor, LayerCtor, visited };
  const sheets = doc.styleSheets, at = sheets ? Array.from(sheets).indexOf(sheet) : -1;
  let exactOrder = at >= 0;
  for (let i = 0; exactOrder && i < at; i++) {
    const s = sheets[i];
    if (!s || s.disabled || visited.has(s)) continue;
    const m = mediaOf(view, s.media?.mediaText);
    if (m < 0) { exactOrder = false; break; }
    if (!m) continue;
    visited.add(s);
    try { if (!countRules(s.cssRules, seen, ctx, 0)) exactOrder = false; }
    catch { exactOrder = false; }
    finally { visited.delete(s); }
  }
  let disabled = 0;
  try {
    const rules = sheet.cssRules, targets = [];
    for (let i = 0; i < (rules?.length ?? 0); i++) {
      const r = rules[i];
      if (!r) continue;
      if (!isFaceRule(r, Ctor)) {
        if (r.type !== 1 && r.type !== 6 && r.type !== 7 && (r.type === 3 || r.cssRules) && !countRules([r], seen, ctx, 0)) exactOrder = false;
        continue;
      }
      const k = ruleKey(r);
      if (!k) continue;
      const list = byKey.get(k), idx = seen.get(k) ?? 0;
      seen.set(k, idx + 1);
      const isError = exactOrder
        ? list?.[idx]?.status === 'error'
        : Boolean(list?.length && list.every((f) => f.status === 'error'));
      if (!isError) continue;
      const s = r.style, desc = {};
      for (const [p, d] of DESC) { const v = String(s.getPropertyValue(d) ?? '').trim(); if (v) desc[p] = v; }
      targets.push([i, unquoted(s.getPropertyValue('font-family')), desc]);
    }
    for (let t = targets.length - 1; t >= 0; t--) {
      const [i, fam, desc] = targets[t];
      const stub = new FaceCtor(fam, new ArrayBuffer(0), desc);
      stub.loaded?.catch?.(() => {});
      doc.fonts.add(stub);
      try { sheet.deleteRule(i); } catch (e) { try { doc.fonts.delete?.(stub); } catch {} throw e; }
      disabled++;
    }
  } catch { /* cross-origin or inaccessible sheet */ }
  return disabled;
}

export function beforeSheetSwap(fonts, swap, doc = typeof document === 'object' ? document : null) {
  if (!isWebKit(doc)) return swap?.();
  if (!swap) disableLateFaces(doc);
  const run = () => { disableLateFaces(doc); swap?.(); };
  return fonts ? fonts.then(run, run) : swap && run();
}
