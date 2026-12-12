// @ref LLP 1080.002 — `tree --ax`: the accessibility tree the platform
// exposes, joined to Exact's views, with the four fixed findings over it.
// The web's is read here, over the carrier's CDP pipe (D4); a native host
// answers `{"op":"tree","ax":true}` itself (D2, D3). Either way the driver
// adds the intent of the views it joined and the findings (D7, D8).
// Observations only: Chrome's names and roles are kept as Chrome gives them.

const ROLES_INTERACTIVE = new Set(['button', 'link', 'textbox', 'searchbox', 'checkbox', 'radio', 'switch', 'slider', 'tab', 'menuitem', 'combobox', 'option']);
const FIELD = 200, BYTES = 256 * 1024, DEPTH = 64, EXCLUDED = 8;

/** A request's `limit`, validated (D7): an integer 1–2000, 500 when absent. */
export function axLimit(limit) {
  if (limit == null) return 500;
  if (!Number.isInteger(limit) || limit < 1 || limit > 2000) throw new Error('tree --ax: limit is an integer from 1 to 2000');
  return limit;
}

/** Cut a string field at 200 characters, counting the cut. A whitespace-only
 * string cuts to empty so an unnamed control cannot masquerade as `"…"`. */
function cut(value, truncated) {
  if (value == null) return undefined;
  const s = String(value);
  if (s.length <= FIELD) return s;
  truncated.fields++;
  if (!s.trim()) return '';
  return s.slice(0, FIELD - 1) + '…';
}

/** Whether truncation dropped elements or coverage metadata rather than only
 * shortening long string fields (LLP 1080.002 D8). */
export function axCoverageTruncated(ax) {
  const t = ax?.truncated;
  return Boolean(t && (t.elements || t.excluded || t.ancestors));
}

/** Cycle-bounded ancestor chain `[id, ...]`, stopping when `ok(c)` fails. */
function chainOf(id, ok, next) {
  const out = [], seen = new Set();
  for (let c = id; c != null && !seen.has(c) && ok(c); c = next(c)) {
    seen.add(c);
    out.push(c);
  }
  return out;
}
const intentChain = (intent, id) => chainOf(id, c => intent && Object.hasOwn(intent, c), c => intent[c].parent);
const chainComplete = (intent, chain) => chain.length > 0 && intent[chain.at(-1)].parent == null;
/** Memoized ancestor walk from `start` (inclusive), returning the first non-null `hit(c)` or `miss(end, path, cyclic)`. */
function memoWalk(next, hit, ok, miss = () => null) {
  const cache = new Map();
  return start => {
    if (!ok(start)) return miss(start, [], false);
    if (cache.has(start)) return cache.get(start);
    let ans = hit(start);
    if (ans != null) return cache.set(start, ans).get(start);
    let cur = next(start);
    if (!ok(cur)) { ans = miss(cur, [start], false); return cache.set(start, ans).get(start); }
    if (cache.has(cur)) return cache.set(start, cache.get(cur)).get(start);
    const path = [start], seen = new Set([start]);
    let cyclic = false, hitCache = false;
    for (; ok(cur); cur = next(cur)) {
      if (cache.has(cur)) { ans = cache.get(cur); hitCache = true; break; }
      if (seen.has(cur)) { cyclic = true; break; }
      seen.add(cur);
      path.push(cur);
      if ((ans = hit(cur)) != null) break;
    }
    if (!hitCache && ans == null) ans = miss(cur, path, cyclic);
    if (!cyclic) for (const x of path) cache.set(x, ans);
    return ans;
  };
}
const memoNearest = (next, hit, ok) => {
  const walk = memoWalk(next, hit, ok);
  return start => { const p = next(start); return ok(p) ? walk(p) : null; };
};

const sameStamp = (a, b) => a.generation === b.generation && a.epoch === b.epoch && a.incarnation === b.incarnation;
const sameSurfaceEntry = (a, b) => a === b || (a != null && b != null && ['kind', 'modal', 'node', 'serial', 'revision'].every(k => a[k] === b[k]));
const sameSurface = (a, b) => sameSurfaceEntry(a, b) && (a == null
  || (Array.isArray(a.open) === Array.isArray(b.open)
    && (!Array.isArray(a.open) || (a.open.length === b.open.length && a.open.every((x, i) => sameSurfaceEntry(x, b.open[i]))))));
const stateSheet = st => (st?.bars && !st.bars.unavailable && Object.hasOwn(st.bars, 'sheet') ? st.bars.sheet : undefined);
const isSurfaceWindow = s => s?.serial != null;
const BARE_ARIA_MODAL = 'aria-modal is declared without platform modality, so outside-modal cannot be judged';
const androidFrontOnly = ax => (Array.isArray(ax?.coverage?.roots) && ax.coverage.roots.includes('surface window') && !ax.coverage.roots.includes('window'))
  || Boolean(ax?.modal?.present && ax.modal.by === 'window' && ax.modal.element == null);
function axExclude(ax, key, label, reason) {
  const cov = (ax.coverage ??= {}), cur = (cov.excluded ??= []), t = { fields: 0 };
  cov.complete = false;
  if (cur.length >= EXCLUDED) return void (cov.excludedMore = (cov.excludedMore ?? 0) + 1);
  cur.push({ [key]: cut(label, t), reason });
  if (t.fields) ax.truncated = { ...(ax.truncated ?? { elements: 0 }), fields: (ax.truncated?.fields ?? 0) + t.fields };
}
/** Why the Android read is not of the surface `state` reports (`s`), or null. A surface window (an alert, a menu, a
 * select) is a window of its own, opened and closed apart from the tree's statements, so the window walked is checked
 * against it, and an alert's or menu's rows against those the window shows. */
function androidSurfaceMismatch(ax, s) {
  if (s === undefined || s?.unavailable) return null;
  const front = androidFrontOnly(ax);
  if (!isSurfaceWindow(s)) return front ? 'surface window did not match state.surface' : null;
  const kind = s.kind === 'alert' || s.kind === 'menu' ? s.kind : 'surface';
  if (!front) return `open ${kind} window was not walked by tree --ax`;
  const live = ax.elements?.filter(e => !e.excluded?.length) ?? [];
  if (s.kind === 'alert' && s.node != null && !live.some(e => e.parent == null && e.id === s.node)) return 'open alert window did not match state.surface';
  if ((s.kind === 'menu' || s.kind === 'alert') && Array.isArray(s.rows) && s.rows.length) {
    // A row the presenter does not say shows is not expected, so a walk that exposes it is a mismatch.
    const visIds = new Set(s.rows.filter(r => r?.visible === true && r.id != null).map(r => r.id));
    const isContainer = e => e.role === 'listbox' || /^android\.widget\.(Horizontal)?ScrollView$/.test(e.native?.class ?? '')
      || (s.kind === 'alert' && e.parent == null && e.id === s.node);
    if (s.node != null && live.some(e => isContainer(e) && e.id != null && e.id !== s.node)) return `open ${s.kind} window did not match state.surface`;
    const rowIds = new Set(live.filter(e => e.id != null && e.role !== 'heading' && !isContainer(e)).map(e => e.id));
    const cut = axCoverageTruncated(ax);
    if ([...rowIds].some(id => !visIds.has(id)) || (!cut && [...visIds].some(id => !rowIds.has(id)))) return `open ${s.kind} window did not match state.surface`;
  }
  return null;
}
function hasBareAriaModal(ax) {
  if (ax?.source !== 'android' || ax.modal?.present || !Array.isArray(ax.elements)) return false;
  const intent = ax.intent ?? {}, has = c => c != null && Object.hasOwn(intent, c), next = c => intent[c].parent;
  const hidden = memoWalk(next, c => (intent[c].inert || intent[c].ariaHidden ? true : null), has, () => false);
  const modal = memoWalk(next, c => (intent[c].modal ? true : null), has, () => false);
  return ax.elements.some(e => !e.excluded?.length && e.id != null && !hidden(e.id) && modal(e.id));
}
function androidSheetState(ax) {
  const m = ax?.modal;
  if (ax?.source !== 'android' || !m?.present || m.by !== 'sheet') return null;
  if (m.id == null || m.joined === false) return { joined: false, reason: m.reason ?? null };
  if (m.joined === true) return { joined: true, reason: null };
  const intent = ax.intent ?? {}, has = c => c != null && Object.hasOwn(intent, c);
  const under = memoWalk(c => intent[c].parent, c => (c === m.id ? true : null), has, () => false);
  if (m.element == null && !ax.elements?.some(e => !e.excluded?.length && under(e.id))) return { joined: false, reason: null };
  return chainComplete(ax.intent, intentChain(ax.intent, m.id)) ? { joined: true, reason: null }
    : { joined: false, reason: 'the open sheet ancestor chain is incomplete, so outside-modal cannot be judged' };
}

/** Coverage gaps beyond `coverage.complete` and `truncated` (front-window-only, unjoined modal/views, bare `aria-modal`). */
export function axCoverageGaps(ax, spanned = false) {
  const gaps = [], frontOnly = androidFrontOnly(ax), sheet = androidSheetState(ax);
  if (frontOnly) gaps.push('only the front surface window is read, so outside-modal cannot be judged');
  else if (sheet ? !sheet.joined : (ax?.modal?.present && ax.modal.element == null && ax.source !== 'uikit'))
    gaps.push(sheet?.reason ?? ax.modal.reason ?? 'the open modal could not be joined, so outside-modal cannot be judged');
  if (ax?.source !== 'android' || !Array.isArray(ax.elements)) return gaps;
  const live = ax.elements.filter(e => !e.excluded?.length);
  if (!spanned && hasBareAriaModal(ax) && !ax.coverage?.excluded?.some(x => x.root === 'modal')) gaps.push(BARE_ARIA_MODAL);
  // Synthetic `view == 0` nodes (`host/painted/src/presenter/access*.rs`): Up arrow, page scroller, select listbox, alert text.
  const chrome = e => e.id == null && ((e.parent == null && (/^android\.widget\.(Horizontal)?ScrollView$/.test(e.native?.class ?? '') || (e.native?.class === 'android.widget.ImageButton' && Boolean(e.name?.trim()))))
    || (e.native?.class === 'android.widget.ListView' && e.role === 'listbox')
    || (frontOnly && e.parent != null && e.native?.class === 'android.widget.TextView' && !e.interactive));
  const intent = ax.intent ?? {}, has = c => c != null && Object.hasOwn(intent, c);
  const completeOf = memoWalk(c => intent[c].parent, () => null, has, (end, path, cyclic) => !cyclic && path.length > 0 && end == null);
  if (live.some(e => (e.id == null || e.via === 'none' ? !chrome(e) : !(spanned && ax.intent == null) && !completeOf(e.id))))
    gaps.push('some elements could not be joined to views');
  return gaps;
}

/** Record Android surface mismatches and the in-page modality the reader does not report: an open modal dialog
 * (`surface.modal`), else the presenter's top sheet (`state.bars.sheet`), above which the non-modal surfaces open
 * (`surface.open`) are presented. */
function applyAndroidAx(reply, surface, sheet) {
  const ax = reply?.ax;
  if (ax?.source !== 'android' || !Array.isArray(ax.elements) || surface === undefined) return;
  const frontOnly = androidFrontOnly(ax);
  if (surface?.unavailable) return axExclude(ax, 'root', frontOnly ? 'surface' : 'modal', frontOnly ? 'surface state could not be read' : 'modal state could not be read, so outside-modal cannot be judged');
  const mismatch = androidSurfaceMismatch(ax, surface);
  if (mismatch) return axExclude(ax, 'root', 'surface', mismatch);
  if (ax.modal?.present || isSurfaceWindow(surface)) return;
  const by = surface?.modal === true ? 'surface' : 'sheet';
  if (by === 'sheet' && sheet === undefined) return axExclude(ax, 'root', 'modal', 'sheet state could not be read, so outside-modal cannot be judged');
  const node = by === 'surface' ? surface.node : sheet;
  if (node == null) return;
  const hit = ax.elements.find(e => !e.excluded?.length && e.id === node && (e.via === 'self' || e.via === 'owner'));
  const presented = by === 'sheet' && surface?.modal === false ? [...new Set((Array.isArray(surface.open) && surface.open.length
    ? surface.open.filter(o => !o.modal).map(o => o.node) : [surface.node]).filter(v => v != null))] : [];
  ax.modal = { present: true, ...(hit ? { element: hit.i, id: hit.id } : { id: node }), by, ...(presented.length ? { presented } : {}) };
}

/** The views' own intent, from the plain `tree` the host already answers:
 * ids to `{inert, ariaHidden, handlers}` and each view's parent. */
export function axIntent(tree) {
  const parent = new Map(), facts = new Map();
  for (const n of tree.nodes ?? []) {
    if (n.parent != null) parent.set(n.id, n.parent);
    for (const c of n.children ?? []) parent.set(c, n.id);
    const p = n.props ?? {}, f = {};
    if (p.inert === true || p.inert === 'true') f.inert = true;
    if (p.accessibilityElementsHidden === true || p.accessibilityElementsHidden === 'true') f.ariaHidden = true;
    if (p.accessibilityModal === true || p.accessibilityModal === 'true') f.modal = true;
    if (p.semanticTag === 'dialog') f.dialog = true;
    if (n.handlers?.length) f.handlers = n.handlers;
    if (p.testId != null) f.testId = p.testId;
    facts.set(n.id, f);
  }
  return { parent, facts };
}

/** Chrome's computed tree, the oracle (D2, D4): one stamp, the plain tree
 * (the views' intent), the AX tree, one DOM snapshot, the stamp again — all
 * inside one document nonce, retried twice when the document moved. */
export async function webAx(carrier, opts = {}, readPlain = async () => null) {
  if (carrier.browser !== 'chrome' || !carrier.call) return { reply: { ax: { unavailable: true, reason: `the Accessibility domain is CDP's; the ${carrier.browser} carrier has none` } }, plain: null };
  const limit = axLimit(opts.limit);
  if (!carrier.axEnabled) { await carrier.call('Accessibility.enable'); carrier.axEnabled = (await carrier.evaluate("navigator.userAgent.match(/Chrome\\/[\\d.]+/)?.[0] ?? 'Chrome'")).replace('/', ' '); }
  let last;
  for (let attempt = 0; attempt < 3; attempt++) {
    const before = await carrier.ask({ op: 'axStamp' });
    if (before.error) return { reply: before, plain: null };
    const plain = await readPlain();
    const { nodes } = await carrier.call('Accessibility.getFullAXTree');
    const snapshot = await carrier.call('DOMSnapshot.captureSnapshot', { computedStyles: [], includeDOMRects: true });
    const after = await carrier.ask({ op: 'axStamp' });
    last = { reply: collectWeb(nodes, snapshot, limit), before, after, snapshot, plain };
    // Every part the page stamped, as exposed or not: whether an element of the tree joined it.
    if (before.parts?.length) {
      const joined = new Set(last.reply.ax.elements.map(e => e.part).filter(Boolean));
      last.reply.ax.coverage.parts = before.parts.map(p => ({ node: p.node, id: p.id, ax: joined.has(`${p.node}/${p.id}`) ? 'exposed' : 'not exposed' }));
    }
    const same = ['generation', 'epoch', 'incarnation', 'nonce'].every(k => before[k] === after[k]) && (!plain || (plain.generation === before.generation && plain.epoch === before.epoch && plain.incarnation === before.incarnation));
    if (same) break;
    last.spanned = true;
  }
  const { reply, before, after, snapshot, spanned, plain } = last;
  reply.ax.platform = carrier.axEnabled;
  return { reply: { generation: before.generation, epoch: before.epoch, incarnation: before.incarnation, clock: before.clock, ...(spanned ? { spanned: true } : {}), ...reply },
    plain: spanned ? corroboratedWebPlain(plain, snapshot, before, after, reply.ax.elements) : plain };
}

function domReader(snapshot) {
  const doc = snapshot?.documents?.[0], str = i => (i < 0 ? null : snapshot.strings[i]);
  const attrs = i => {
    const a = doc.nodes.attributes[i] ?? [], o = {};
    for (let k = 0; k < a.length; k += 2) o[str(a[k])] = str(a[k + 1]);
    return o;
  };
  return doc && { doc, str, parentOf: i => doc.nodes.parentIndex[i], isElement: i => doc.nodes.nodeType[i] === 1, attrs };
}
/** Nearest strict ancestor of each node in `ids` common to `pOf` and `qOf` (matching `keep`, O(N log N)). */
function commonParents(ids, pOf, qOf, keep = () => true) {
  const walk = (next, enter, exit) => {
    const kids = new Map(), roots = [];
    for (const id of ids.keys()) {
      const p = next(id);
      if (p != null && p !== id && ids.has(p)) (kids.get(p) ?? kids.set(p, []).get(p)).push(id);
      else roots.push(id);
    }
    for (const r of roots) {
      for (const stack = [[r, 0]]; stack.length;) {
        const top = stack.at(-1), [id, idx] = top, ks = kids.get(id);
        if (!idx) enter(id, stack.length, ks);
        if (ks && top[1] < ks.length) stack.push([ks[top[1]++], 0]);
        else {
          exit(id, ks);
          stack.pop();
        }
      }
    }
  };
  const tin = new Map(), tout = new Map(), out = new Map();
  walk(qOf, id => tin.set(id, tin.size), id => tout.set(id, tin.size - 1));
  const n = tin.size, seg = Array.from({ length: 2 * n }, () => []);
  const span = (id, fn) => {
    for (let a = tin.get(id) + n, b = tout.get(id) + n + 1; a < b; a >>= 1, b >>= 1) {
      if (a & 1) fn(seg[a++]);
      if (b & 1) fn(seg[--b]);
    }
  };
  const active = (id, ks) => tin.has(id) && Boolean(ks?.length) && keep(id);
  walk(pOf, (id, d, ks) => {
    let best = null;
    for (let k = tin.has(id) ? tin.get(id) + n : 0; k > 0; k >>= 1) {
      const b = seg[k].at(-1);
      if (b && (!best || b[0] > best[0])) best = b;
    }
    out.set(id, best ? best[1] : null);
    if (active(id, ks)) span(id, st => st.push([d, id]));
  }, (id, ks) => active(id, ks) && span(id, st => st.pop()));
  return out;
}

/** On a spanned Chrome read within one document, corroborate only the returned elements and their needed ancestors. */
function corroboratedWebPlain(plain, snapshot, before, after, elements) {
  const dom = plain && before.nonce === after.nonce && sameStamp(plain, before) && elements?.some(e => e.id != null) ? domReader(snapshot) : null;
  if (!dom) return null;
  const { parent: plainParent, facts: plainFacts } = axIntent(plain), need = new Set();
  for (const e of elements) {
    for (let c = e.id; c != null && !need.has(c); c = plainParent.get(c)) need.add(c);
  }
  const snap = new Map(), dup = new Set();
  for (let i = 0; i < (dom.doc.nodes.nodeType?.length ?? 0); i++) {
    const a = dom.isElement(i) ? dom.attrs(i) : null, id = a?.['data-agent-view'] == null ? NaN : Number(a['data-agent-view']);
    if (!need.has(id)) continue;
    if (dup.has(id) || snap.has(id)) {
      dup.add(id);
      snap.delete(id);
      continue;
    }
    snap.set(id, { domIndex: i, testId: a['data-testid'] || undefined, inert: Object.hasOwn(a, 'inert'), ariaHidden: a['aria-hidden'] === 'true' });
  }
  if (!snap.size) return null;
  const domToId = new Map([...snap].map(([id, s]) => [s.domIndex, id]));
  const nearSnap = memoNearest(dom.parentOf, p => domToId.get(p), p => p >= 0);
  const nearPlain = memoNearest(c => plainParent.get(c), p => (snap.has(p) ? p : null), p => p != null);
  const snapPar = new Map([...snap].map(([id, s]) => [id, nearSnap(s.domIndex)]));
  const isHidden = (f, s) => Boolean((f?.inert && s?.inert) || (f?.ariaHidden && s?.ariaHidden));
  const parents = [...snap.keys()].every(id => nearPlain(id) === snapPar.get(id)) ? snapPar
    : commonParents(snap, nearPlain, id => snapPar.get(id), id => isHidden(plainFacts.get(id), snap.get(id)));
  return { nodes: [...snap].map(([id, s]) => {
    const f = plainFacts.get(id) ?? {}, props = { ...(f.testId != null && s.testId === f.testId ? { testId: f.testId } : {}),
      ...(f.inert && s.inert ? { inert: true } : {}), ...(f.ariaHidden && s.ariaHidden ? { accessibilityElementsHidden: true } : {}) };
    return { id, parent: parents.get(id) ?? null, props };
  }) };
}

/** CDP boolean and tristate AX values arrive as booleans, strings, or numeric flags (`busy: 1`). */
const axBool = v => v === true || v === 'true' || (typeof v === 'number' && Number.isFinite(v) && v !== 0);

function collectWeb(nodes, snapshot, limit) {
  const truncated = { fields: 0 };
  const { doc, str, attrs, parentOf, isElement } = domReader(snapshot);
  const dom = new Map(); // backendNodeId → {index}
  doc.nodes.backendNodeId.forEach((b, i) => dom.set(b, i));
  const stamp = i => { const v = isElement(i) ? attrs(i)['data-agent-view'] : null; return v == null ? null : Number(v); };
  const bounds = new Map();
  doc.layout.nodeIndex.forEach((n, k) => { if (!bounds.has(n)) bounds.set(n, doc.layout.bounds[k]); });
  const sx = doc.scrollOffsetX ?? 0, sy = doc.scrollOffsetY ?? 0;
  const byId = new Map(nodes.map(n => [n.nodeId, n]));
  const root = nodes.find(n => n.parentId == null) ?? nodes[0];
  const elements = [];
  let visited = 0, more = 0, cutoff = 0, modal = { present: false };
  const prop = (n, name) => n.properties?.find(p => p.name === name)?.value?.value;
  // Depth-first through childIds; an ignored node's children take its place.
  const walk = (n, parent, depth) => {
    visited++;
    const role = n.role?.value;
    const kept = !n.ignored && role !== 'InlineTextBox' && role !== 'RootWebArea';
    let me = parent;
    if (kept) {
      if (elements.length >= limit) { more++; return; }
      const i = elements.length, d = n.backendDOMNodeId != null ? dom.get(n.backendDOMNodeId) : undefined;
      let id = null, via = 'none';
      // A node the snapshot does not carry (a user-agent shadow tree's, an input's inner editor) stands under its AX parent's view.
      if (d === undefined && parent != null && elements[parent].id != null) { id = elements[parent].id; via = 'ancestor'; }
      if (d !== undefined) {
        const own = stamp(d);
        if (own != null) { id = own; via = 'self'; } else {
          const p = parentOf(d);
          if (!isElement(d) && p >= 0 && stamp(p) != null) { id = stamp(p); via = 'owner'; } else {
            for (let a = p; a >= 0; a = parentOf(a)) if (stamp(a) != null) { id = stamp(a); via = 'ancestor'; break; }
          }
        }
      }
      const states = {};
      for (const name of ['disabled', 'selected', 'expanded', 'focused', 'busy', 'modal', 'required']) { const v = prop(n, name); if (v != null) states[name] = axBool(v); }
      // ARIA's word-valued states, kept as their words; `false` is their absence.
      for (const [name, as] of [['invalid', 'invalid'], ['hasPopup', 'haspopup']]) { const v = prop(n, name); if (v != null && v !== 'false' && v !== false) states[as] = String(v); }
      const orientation = prop(n, 'orientation');
      if (orientation === 'horizontal' || orientation === 'vertical') states.orientation = orientation;
      const checked = prop(n, 'checked'); if (checked != null) states.checked = checked === 'mixed' ? 'mixed' : axBool(checked);
      // An aria-pressed toggle's state (Chrome's `pressed`), as `checked` is kept.
      const pressed = prop(n, 'pressed'); if (pressed != null) states.pressed = pressed === 'mixed' ? 'mixed' : axBool(pressed);
      const level = prop(n, 'level'); if (level != null) states.level = Number(level);
      // The option a focused field names as active (LLP 1166.001 D2), as the view Chrome resolved it to.
      const active = n.properties?.find(p => p.name === 'activedescendant')?.value?.relatedNodes?.[0]?.backendDOMNodeId;
      if (active != null && dom.has(active)) { const view = stamp(dom.get(active)); if (view != null) states.activedescendant = view; }
      const el = d !== undefined && isElement(d) ? attrs(d) : {};
      const tag = d !== undefined ? str(doc.nodes.nodeName[d]) : null;
      if (tag === 'INPUT' && el.type === 'password') states.protected = true;
      const name = String(n.name?.value ?? '');
      const e = { i, parent: parent ?? null, id, via, role: cut(role, truncated) ?? 'unknown', name: cut(name, truncated) };
      if (e.name !== name) e.nameTruncated = true;
      // A hatch's part, by ownership: the element is the part's bound one or inside it, below its node (LLP 1075.003.000.001 §3.5).
      let part = d === undefined && parent != null ? elements[parent].part : undefined;
      for (let a = d ?? -1; a >= 0 && part === undefined; a = parentOf(a)) {
        if (!isElement(a)) continue;
        const at = attrs(a);
        if (at['data-agent-part'] != null) part = at['data-agent-part']; else if (at['data-agent-view'] != null) break;
      }
      if (part !== undefined) e.part = part;
      const from = n.name?.sources?.find(s => s.value != null && !s.superseded)?.type;
      if (from) e.nameFrom = from;
      const value = n.value?.value;
      if (value != null && value !== '' && !states.protected) e.value = cut(value, truncated);
      if (n.description?.value) e.description = cut(n.description.value, truncated);
      e.states = states;
      e.interactive = ROLES_INTERACTIVE.has(role);
      const b = d !== undefined ? bounds.get(d) : undefined;
      if (b) e.frame = { x: round(b[0] - sx), y: round(b[1] - sy), w: round(b[2]), h: round(b[3]), source: 'layout' };
      e.native = { role, ...(tag ? { class: tag.toLowerCase() } : {}) };
      if (states.modal) modal = { present: true, element: i, id, by: 'dialog:modal' };
      elements.push(e);
      me = i;
    }
    if (depth >= DEPTH * 4) { if (n.childIds?.length) cutoff++; return; }
    for (const c of n.childIds ?? []) { const child = byId.get(c); if (child) walk(child, me, depth + 1); }
  };
  if (root) walk(root, null, 0);
  // Guest frames are named, each URL cut and at most EXCLUDED of them; the rest are counted.
  const frames = snapshot.documents.slice(1);
  const excluded = frames.slice(0, EXCLUDED).map(d => ({ frame: cut(str(d.documentURL), truncated), reason: 'frame-scoped AX tree; the carrier attaches one page target' }));
  const ax = { source: 'chrome-cdp', platform: '', order: 'tree',
    coverage: { roots: ['document'], complete: more === 0 && cutoff === 0 && frames.length === 0, visited, ...(excluded.length ? { excluded } : {}),
      ...(frames.length > EXCLUDED ? { excludedMore: frames.length - EXCLUDED } : {}) },
    modal, elements };
  // A depth cutoff leaves descendants unread and uncounted: the remainder is unknown.
  if (more || cutoff || truncated.fields) ax.truncated = { elements: cutoff ? 'unknown' : more, fields: truncated.fields };
  return { ax };
}
const round = x => Math.round(x * 100) / 100;

/** The joined views' intent and the findings (D7, D8), added to any host's
 * reply. Findings are computed over everything collected (so a target inside
 * a modal is judged against the whole modal); a target then keeps its
 * subtree's elements and the chain above; the reply then fits its bytes. */
export function axFinish(reply, tree, target, { surface, sheet: obsSheet } = {}) {
  const ax = reply.ax;
  if (!ax || ax.unavailable) return reply;
  const { parent, facts } = tree ? axIntent(tree) : { parent: new Map(), facts: new Map() };
  if (tree) for (const e of ax.elements) if (e.id != null && e.testId == null && facts.get(e.id)?.testId != null) e.testId = facts.get(e.id).testId;
  const intentFor = elements => {
    const intent = {};
    for (const e of elements) {
      if (e.id == null) continue;
      for (const id of chainOf(e.id, c => !(c in intent), c => parent.get(c))) {
        const f = facts.get(id);
        if (f) intent[id] = { ...f, ...(parent.has(id) ? { parent: parent.get(id) } : {}) };
      }
    }
    return intent;
  };
  if (tree) {
    ax.intent = intentFor(ax.elements);
    applyAndroidAx(reply, surface, obsSheet);
    if (!reply.spanned && hasBareAriaModal(ax) && !ax.coverage?.excluded?.some(x => x.root === 'modal')) axExclude(ax, 'root', 'modal', BARE_ARIA_MODAL);
  }
  const sheet = androidSheetState(ax);
  if (sheet?.reason) ax.modal = { ...ax.modal, joined: false, reason: sheet.reason };
  const all = axFindings(reply);
  if (tree && target != null) {
    // `target` is the id the host resolved (its own selection: the active
    // route's view first); the subtree is every descendant, however deep.
    const hit = tree.nodes.find(n => n.id === target);
    if (!hit) throw new Error(`tree --ax: no view matches ${target}`);
    const kids = new Map(tree.nodes.map(n => [n.id, n.children ?? []]));
    for (const [id, p] of parent) if (!kids.get(p)?.includes(id)) kids.set(p, [...(kids.get(p) ?? []), id]);
    const inside = new Set([hit.id]);
    for (const queue = [hit.id]; queue.length;) for (const c of kids.get(queue.pop()) ?? []) if (!inside.has(c)) { inside.add(c); queue.push(c); }
    const every = ax.elements, byIndex = new Map(every.map(e => [e.i, e]));
    const joined = e => e?.id != null && e.via !== 'none' && facts.has(e.id);
    const axInTarget = ax.source === 'android' ? memoNearest(i => byIndex.get(i)?.parent, i => (joined(byIndex.get(i)) ? inside.has(byIndex.get(i).id) : null), i => byIndex.has(i)) : null;
    const keep = every.filter(e => inside.has(e.id) || (axInTarget != null && !joined(e) && axInTarget(e.i) === true));
    const chain = chainOf(keep[0]?.parent, i => byIndex.has(i), i => byIndex.get(i).parent)
      .reverse().map(p => ({ id: byIndex.get(p).id, role: byIndex.get(p).role, name: byIndex.get(p).name }));
    if (sheet && ax.modal.joined == null) ax.modal = { ...ax.modal, joined: sheet.joined };
    ax.elements = keep;
    ax.ancestors = chain;
    ax.target = hit.id;
  }
  // Rebuilt from the elements kept, so intent and findings never outrun them. The findings judged every popover
  // open above the sheet; the reply names only those a kept element lies under, so the open set cannot outgrow its bytes.
  const presented = tree && ax.source === 'android' ? ax.modal?.presented : undefined;
  const settle = () => {
    const kept = new Set(ax.elements.map(e => e.i));
    if (tree) ax.intent = intentFor(ax.elements);
    ax.findings = all.filter(f => kept.has(f.i));
    if (!presented) return;
    const named = presented.filter(id => Object.hasOwn(ax.intent, id));
    if (named.length) ax.modal.presented = named;
    else delete ax.modal.presented;
  };
  settle();
  // The serialized UTF-8 budget (D7), measured with every field the reply
  // will carry, truncation included: elements go from the end; then the
  // metadata (excluded frames, the ancestor chain) gives way, counted.
  const size = () => Buffer.byteLength(JSON.stringify(reply));
  const base = typeof ax.truncated?.elements === 'number' ? ax.truncated.elements : ax.truncated?.elements;
  let dropped = 0;
  const mark = () => {
    ax.truncated = { ...(ax.truncated ?? { fields: 0 }), elements: typeof base === 'string' ? base : (base ?? 0) + dropped };
    ax.coverage.complete = false;
  };
  while (ax.elements.length && size() > BYTES) {
    const n = Math.max(1, Math.min(ax.elements.length, Math.ceil((size() - BYTES) / 200)));
    ax.elements = ax.elements.slice(0, ax.elements.length - n);
    dropped += n;
    settle();
    mark();
  }
  for (const key of ['excluded', 'ancestors']) {
    if (size() <= BYTES) break;
    const holder = key === 'excluded' ? ax.coverage : ax;
    if (!holder[key]?.length) continue;
    ax.truncated = { ...(ax.truncated ?? { elements: 0, fields: 0 }), [key]: holder[key].length };
    holder[key] = [];
    ax.coverage.complete = false;
  }
  if (size() > BYTES) throw new Error(`tree --ax: the reply cannot be bounded to ${BYTES} bytes`);
  return reply;
}

/** The four fixed findings over one reply (D8); `parity` comes from axParity. */
export function axFindings(reply) {
  const ax = reply.ax, out = [];
  if (!ax?.elements) return out;
  const intent = ax.intent ?? {}, hasIntent = c => c != null && Object.hasOwn(intent, c);
  const hiddenBy = memoWalk(c => intent[c].parent, c => {
    const f = intent[c];
    return f.inert || f.ariaHidden ? { id: c, why: f.inert ? 'inert' : 'aria-hidden' } : null;
  }, hasIntent);
  const byIndex = new Map(ax.elements.map(e => [e.i, e])), flagged = new Map();
  const axParent = i => byIndex.get(i).parent, hasAx = i => byIndex.has(i);
  const modalEl = ax.modal?.element;
  const modalAxAnc = modalEl != null ? new Set(chainOf(modalEl, hasAx, axParent)) : null;
  const inModalAx = modalEl != null ? memoWalk(axParent, i => (i === modalEl ? true : null), hasAx, () => false) : null;
  const appKitPres = ax.source === 'appkit' && ax.modal?.presented?.length ? new Set(ax.modal.presented) : null;
  const inAppKitPres = appKitPres ? memoWalk(axParent, i => (appKitPres.has(i) ? true : null), hasAx, () => false) : null;
  const sheet = androidSheetState(ax), sheetJoined = Boolean(sheet?.joined);
  const modalChain = sheetJoined ? intentChain(intent, ax.modal.id) : [];
  const modalSet = sheetJoined ? new Set(modalChain) : null;
  const sheetSet = sheetJoined ? new Set([ax.modal.id, ...(ax.modal.presented ?? [])]) : null;
  const sheetOk = sheetJoined && chainComplete(intent, modalChain);
  const inSheet = sheetJoined ? memoWalk(c => intent[c].parent, c => (sheetSet.has(c) ? true : null), hasIntent,
    (end, path, cyclic) => cyclic || !path.length || end != null) : null;
  const sheetCovers = e => !sheetOk || modalSet.has(e.id) || inSheet(e.id);
  const inModal = e => (modalEl != null && (inModalAx(e.i) || modalAxAnc.has(e.i))) || (sheetJoined && sheetCovers(e));
  for (const e of ax.elements) {
    if (e.excluded?.length) continue;
    // Platform chrome (`via: none`) is named by the platform's own rules (a scroller part by its subrole); only Exact's views are held to a name.
    if (e.via !== 'none' && (e.interactive || ROLES_INTERACTIVE.has(e.role)) && !(e.name ?? '').trim()) out.push({ kind: 'unnamed', i: e.i, id: e.id, testId: e.testId, detail: e.role });
    // One finding per exposed subtree: an element whose parent was flagged under the same view is that finding's.
    const h = hiddenBy(e.id);
    if (h) flagged.set(e.i, h.id);
    if (h && flagged.get(e.parent) !== h.id) out.push({ kind: 'exposed-hidden', i: e.i, id: e.id, testId: e.testId, detail: `${e.role} "${e.name}" under #${h.id} (${h.why})`, under: h.id });
    // UIKit applies its own rule. Elsewhere, the modal's ancestor chain is structural; siblings can leak.
    const leaks = ax.source === 'uikit' ? e.outsideModal === true
      : ax.modal?.present && (sheet ? sheetJoined : modalEl != null) && e.via !== 'none'
        && !inModal(e) && !(inAppKitPres && inAppKitPres(e.i));
    if (leaks) out.push({ kind: 'outside-modal', i: e.i, id: e.id, testId: e.testId, detail: `${e.role} "${e.name}"`, basis: ax.source === 'uikit' ? 'documented-rule' : (ax.source === 'appkit' || ax.modal.by === 'sheet') ? 'sheet' : 'platform' });
  }
  return out;
}

/** How each platform says a role and its states (LLP 1115.000 D14.4): the
 * comparison reads each side through its own row, so a platform's own form
 * of a control is what is expected of it, never a disagreement with the web.
 * `role` is the common role an element stands for (the fixture's control
 * kinds; anything else passes through); `checked` its checked state, absent
 * when the platform's form of it is missing, which is a finding; `observes`
 * the states the platform can report; `trueOnly` those whose absence means
 * only "not true". `disabled` is reported only when true on every platform,
 * so absence is its false; `checked` and `level` are always reported where
 * they apply, so absence is missing; `expanded` where a control has it. */
const PLATFORMS = {
  'chrome-cdp': {
    observes: ['checked', 'pressed', 'level', 'disabled', 'expanded'],
    role: e => e.role,
    checked: e => e.states?.checked,
    pressed: e => e.states?.pressed,
  },
  uikit: {
    // UIKit exposes no heading level; its expanded status needs iOS 18 (the reply's `observes` says).
    observes: ['checked', 'pressed', 'disabled', 'expanded'],
    role(e) {
      const traits = Array.isArray(e.native?.role) ? e.native.role : [];
      if (e.native?.class === 'UITextField' || e.native?.class === 'UITextView') return 'textbox';
      // UIKit has no radio trait: the host's drawn radio says so by its class (x2apps survey #2).
      if (e.native?.class === 'ExactRadio') return 'radio';
      // A toggle is UIKit's one form for a checkbox, a switch and a pressed button: which it is, is
      // what the view's author wrote, which the host's reply carries from the view it joined.
      if ((traits.includes('toggleButton') || e.native?.class === 'UISwitch') && (e.role === 'checkbox' || e.role === 'switch')) return e.role;
      if (traits.includes('link')) return 'link';
      if (traits.includes('header')) return 'heading';
      // An aria-pressed toggle: Chrome's is a `button` with a pressed state.
      if (traits.includes('button') || traits.includes('toggleButton')) return 'button';
      return e.role;
    },
    // UIKit's toggle value (D13.3) is expected here: "1" on, "0" off, "2" mixed, which VoiceOver
    // speaks in the reader's language. Another value (Safari's English "checked") is not the
    // platform's, so the state is missing. A radio has no toggle: its reply carries its state.
    checked(e) {
      const traits = Array.isArray(e.native?.role) ? e.native.role : [];
      if (!traits.includes('toggleButton') && e.native?.class !== 'UISwitch') return e.states?.checked;
      return { 1: true, 0: false, 2: 'mixed' }[e.value];
    },
    pressed(e) {
      const traits = Array.isArray(e.native?.role) ? e.native.role : [];
      return traits.includes('toggleButton') ? { 1: true, 0: false, 2: 'mixed' }[e.value] : e.states?.pressed;
    },
  },
  appkit: {
    observes: ['checked', 'pressed', 'level', 'disabled', 'expanded'],
    // AppKit's accessor cannot tell an unexpanded control from one with no such state.
    trueOnly: ['expanded'],
    role(e) {
      const raw = e.native?.role;
      // An aria-pressed toggle is AXCheckBox/AXToggle on AppKit, a `button` on the web.
      if (raw === 'AXCheckBox' && e.native?.subrole === 'AXToggle') return 'button';
      if (raw === 'AXCheckBox' && e.native?.subrole === 'AXSwitch') return 'switch';
      return { AXButton: 'button', AXLink: 'link', AXHeading: 'heading', AXTextField: 'textbox', AXTextArea: 'textbox', AXCheckBox: 'checkbox', AXRadioButton: 'radio', AXSlider: 'slider', AXPopUpButton: 'combobox' }[raw] ?? e.role;
    },
    checked: e => e.states?.checked,
    pressed: e => e.states?.pressed,
  },
  android: {
    // Android says a heading by a flag with no level, a link and a tab by a role description (as Material's own
    // tabs and navigation bar items say "Tab"), and everything else by its class: `android.widget.Button`,
    // `CheckBox`, `Switch`, `RadioButton`, `SeekBar`, `EditText`, `Spinner` (LLP 1115.001 D13). A pressed button
    // is a `ToggleButton`, a `button` on the web. Its checked state is the node's own, true or false.
    observes: ['checked', 'disabled', 'expanded'],
    role(e) {
      const n = e.native ?? {}, kind = String(n.class ?? '').split('.').pop();
      if (n.heading) return 'heading';
      if (n.role === 'link') return 'link';
      if (n.role === 'Tab') return 'tab';
      return { Button: 'button', ImageButton: 'button', ToggleButton: 'button', CheckBox: 'checkbox', Switch: 'switch', RadioButton: 'radio',
        SeekBar: 'slider', EditText: 'textbox', Spinner: 'combobox' }[kind] ?? e.role;
    },
    checked: e => e.states?.checked,
  },
};
// The roles a state applies to (D6).
const APPLIES = { pressed: r => r === 'button', checked: r => r === 'checkbox' || r === 'radio' || r === 'switch', level: r => r === 'heading', disabled: () => true, expanded: () => true };
const ABSENT_IS_FALSE = new Set(['disabled']);

/** Parity between two hosts by unique testId (D6), which is what the author
 * wrote: role, name, and the states both can observe, each read through its
 * platform's row of `PLATFORMS` (LLP 1115.000 D14.4). A missing element is
 * unjoined and a missing state a finding, as before. Refuses a truncated or
 * spanned side. */
export function axParity(web, other, testIds) {
  for (const r of [web, other]) if (r.spanned || r.ax?.truncated || r.ax?.coverage?.complete === false) throw new Error('axParity: a side is truncated, spanned or incomplete');
  // The view's own element first; an owned one (its text) only when the view exposes none.
  const index = r => {
    const m = new Map(), dup = new Set();
    for (const via of ['self', 'owner']) for (const e of r.ax.elements) {
      if (e.testId == null || e.via !== via || (via === 'owner' && m.get(e.testId)?.via === 'self')) continue;
      if (m.has(e.testId)) dup.add(e.testId); else m.set(e.testId, e);
    }
    for (const d of dup) m.delete(d);
    return { m, dup };
  };
  const a = index(web), b = index(other), sa = web.ax.source, sb = other.ax.source;
  const pa = PLATFORMS[sa], pb = PLATFORMS[sb];
  if (!pa || !pb) throw new Error(`axParity: no platform table for ${pa ? sb : sa}`);
  const findings = [], unjoined = [];
  for (const t of testIds ?? [...a.m.keys()]) {
    const x = a.m.get(t), y = b.m.get(t);
    if (!x || !y) { unjoined.push(t); continue; }
    const rx = pa.role(x), ry = pb.role(y);
    if (rx !== ry) findings.push({ kind: 'parity', testId: t, detail: `role ${rx} (web) vs ${ry} (${sb})` });
    const nx = (x.name ?? '').trim().replace(/\s+/g, ' '), ny = (y.name ?? '').trim().replace(/\s+/g, ' ');
    if (nx !== ny) findings.push({ kind: 'parity', testId: t, detail: `name ${JSON.stringify(nx)} (web) vs ${JSON.stringify(ny)} (${sb})` });
    // A state both can observe and that applies to the role: missing on either side is a finding before any comparison.
    // A reply that names what this runtime can observe (UIKit's expanded needs iOS 18) narrows the table.
    const can = (r, p) => p.observes.filter(s => !Array.isArray(r.ax.observes) || r.ax.observes.includes(s));
    for (const s of can(web, pa).filter(s => can(other, pb).includes(s))) {
      if (!APPLIES[s](rx) || !APPLIES[s](ry)) continue;
      let vx = pa[s] ? pa[s](x) : x.states?.[s], vy = pb[s] ? pb[s](y) : y.states?.[s];
      if (s === 'pressed' && vx == null && vy == null) continue;
      if (ABSENT_IS_FALSE.has(s)) { vx ??= false; vy ??= false; }
      // Expanded applies where either side reports it.
      if (s === 'expanded' && vx == null && vy == null) continue;
      // A true-only report: absence is "not true", which agrees with false.
      if (pb.trueOnly?.includes(s) && vy == null) { if (vx === true) findings.push({ kind: 'parity', testId: t, detail: `${s} true (web) vs not reported (${sb})` }); continue; }
      if (vx == null || vy == null) findings.push({ kind: 'parity', testId: t, detail: `${s} missing on ${vx == null ? 'web' : sb} (${vx ?? '—'} vs ${vy ?? '—'})` });
      else if (vx !== vy) findings.push({ kind: 'parity', testId: t, detail: `${s} ${vx} (web) vs ${vy} (${sb})` });
    }
  }
  return { findings, unjoined };
}

/** Whether a read with no findings means anything (D8): complete, unspanned,
 * no elements or coverage metadata dropped, and every expected testId present
 * and joined self or owner. Shortening a long field at 200 characters does not
 * make single-host coverage incomplete (`axParity` still refuses it). */
export function axClean(reply, expected = []) {
  const ax = reply.ax;
  if (!ax || ax.unavailable || reply.spanned || axCoverageTruncated(ax) || !ax.coverage?.complete || axCoverageGaps(ax, reply.spanned).length) return false;
  return expected.every(t => ax.elements.some(e => e.testId === t && (e.via === 'self' || e.via === 'owner')));
}

/** The transcript form (D9): one line per element, then the findings. */
export function renderAx(r) {
  const q = JSON.stringify, ax = r.ax;
  if (!ax || ax.unavailable) return `ax       unavailable: ${ax?.reason ?? 'no reply'}`;
  const tr = ax.truncated ? ` · truncated ${ax.truncated.elements} elements, ${ax.truncated.fields} fields` : '';
  const cov = ax.coverage?.excluded?.length ? ` · coverage excludes ${ax.coverage.excluded.map(x => `${x.frame ?? x.root}: ${x.reason}`).join('; ')}` : ax.coverage?.complete === false ? ' · coverage: incomplete' : '';
  const modal = ax.modal?.present ? ` · modal ${ax.modal.id != null ? '#' + ax.modal.id : '(no view)'} by ${ax.modal.by}` : '';
  const lines = [`ax       ${ax.source}${ax.platform ? ' · ' + ax.platform : ''} · order ${ax.order} · epoch ${r.epoch} · incarnation ${r.incarnation} · clock ${r.clock} ms · ${ax.elements.length} elements${modal}${r.spanned ? ' · spanned' : ''}${tr}${cov}`];
  const depth = new Map();
  const byIndex = new Map(ax.elements.map(e => [e.i, e]));
  for (const e of ax.elements) {
    const d = e.parent != null && depth.has(e.parent) ? depth.get(e.parent) + 1 : 0;
    depth.set(e.i, d);
    // Display only: a text child repeating its parent's name rides on the parent's line.
    const p = byIndex.get(e.parent);
    if (e.role === 'StaticText' && p && p.name === e.name) { depth.set(e.i, d - 1); continue; }
    const st = Object.entries(e.states ?? {}).filter(([, v]) => v !== false).map(([k, v]) => v === true ? k : `${k}=${v}`);
    const join = e.id == null ? ` (${e.native?.class ?? 'platform'})` : ` #${e.id}${e.via === 'owner' ? '^' : e.via === 'ancestor' ? '~' : ''}${e.testId != null ? ` [${e.testId}]` : ''}`;
    const f = e.frame ? ` ${e.frame.x},${e.frame.y} ${e.frame.w}×${e.frame.h}` : '';
    lines.push(`${'  '.repeat(Math.max(0, d))}${e.role} ${q(e.name ?? '')}${e.value != null ? ` value=${q(e.value)}` : ''}${e.description ? ` description=${q(e.description)}` : ''}${st.length ? ` [${st.join(' ')}]` : ''}${join}${f}${e.excluded?.length ? ` (excluded: ${e.excluded.join(', ')})` : ''}`);
  }
  const findings = ax.findings ?? [];
  if (findings.length) {
    lines.push('findings');
    for (const x of findings) lines.push(`  ! ${x.kind === 'unnamed' ? `unnamed ${x.detail}` : x.kind === 'exposed-hidden' ? 'exposed while hidden:' + ' ' + x.detail : x.kind === 'outside-modal' ? `outside modal: ${x.detail} (${x.basis})` : x.detail} #${x.id ?? '?'}${x.testId != null ? ` [${x.testId}]` : ''}`);
  } else if (!axClean(r)) lines.push('(no findings — coverage incomplete)');
  return lines.join('\n');
}

/** `targetOf(resolved)`, when given, is the view id a native reader is sent as `target`: Android's scopes only its
 * hosted-view exclusions to it, Apple's its elements. */
async function readAx(s, { limit, excluded, targetOf, surface }, resolve = () => null) {
  if (s.carrier.host === 'web') {
    let resolved = null;
    const { reply, plain } = await webAx(s.carrier, { limit }, async () => {
      const tree = await s.op({ op: 'tree' });
      resolved = await resolve(tree);
      return tree;
    });
    if (reply.error) throw new Error(`tree: ${reply.error}`);
    return { reply, plain, resolved: !reply.spanned && plain && (!resolved?.roots || sameStamp(resolved, plain)) ? resolved : null };
  }
  let surfaceRetried = false;
  for (let retries = 2; ; retries--) {
    const plain = await s.op({ op: 'tree' });
    const resolved = await resolve(plain);
    const readState = () => s.op({ op: 'state' }).catch(() => ({ error: 'state failed' }));
    // Presenter-local dialogs/popovers can open or dismiss without bumping runner stamps; bracket the walk.
    const preState = surface && s.carrier.host === 'android' ? await readState() : null;
    const target = targetOf?.(resolved);
    const request = { op: 'tree', ax: true,
      ...(limit != null ? { limit } : {}), ...(excluded ? { excluded: true } : {}), ...(target != null ? { target } : {}) };
    let refusal;
    const reply = await s.op(request).catch(error => {
      if (target == null || !error.reply?.error) throw error;
      // A replacement can retire the selected ID between reads.
      refusal = error;
      return error.reply;
    });
    if (!refusal && (!reply.ax || reply.ax.unavailable)) return { reply, plain, resolved };
    const needState = Boolean(surface && !refusal && reply.ax?.source === 'android');
    const state = needState ? await readState() : null;
    const after = await s.op({ op: 'tags' });
    const targetOk = !resolved?.roots || sameStamp(resolved, plain);
    const preSheet = preState ? stateSheet(preState) : undefined;
    const postSheet = state ? stateSheet(state) : undefined;
    const sameSheet = !preState || preSheet === postSheet;
    const gotState = !needState ? null
      : preState?.error || state.error ? { unavailable: true }
      : !((!preState || sameStamp(preState, plain)) && sameStamp(state, plain)) ? undefined
      : preState?.surface?.unavailable || state.surface?.unavailable ? { unavailable: true }
      : (!preState || sameSurface(preState.surface ?? null, state.surface ?? null)) && sameSheet ? (state.surface ?? null) : undefined;
    // A host's own `spanned`: its tree is older than its stamp (Android's reader holding a stream back), so the views
    // and state read at that stamp are not its tree's.
    const behind = !refusal && Boolean(reply.spanned);
    const joinable = !refusal && !behind && sameStamp(reply, plain);
    const keepSurface = needState && joinable && gotState !== undefined && !gotState?.unavailable;
    const keepSheet = keepSurface ? postSheet : undefined;
    const drifted = !sameStamp(after, plain) || (!refusal && (!sameStamp(reply, plain) || behind)) || !targetOk || gotState === undefined;
    const surfaceMismatch = keepSurface && Boolean(androidSurfaceMismatch(reply.ax, gotState));
    if (drifted || surfaceMismatch) {
      if (!surfaceRetried && retries > 0) {
        if (surfaceMismatch) surfaceRetried = true;
        continue;
      }
      return { reply: drifted ? { ...reply, spanned: true } : reply, plain: joinable ? plain : null,
        resolved: joinable && targetOk ? resolved : null, surface: keepSurface ? gotState : undefined, sheet: keepSheet };
    }
    if (refusal) throw refusal;
    return { reply, plain, resolved, surface: needState ? gotState : undefined, sheet: keepSheet };
  }
}

/** Scope after the whole-session read so findings still see the whole tree. */
export async function axTree(s, target, { limit, excluded, shallow } = {}) {
  if (shallow) throw new Error('tree --ax: shallow is refused with ax');
  axLimit(limit);
  if (excluded != null && typeof excluded !== 'boolean') throw new Error('tree --ax: excluded is a boolean');
  const wanted = target == null ? null : typeof target === 'number' || /^\d+$/.test(String(target)) ? Number(target) : target;
  const resolve = async () => wanted == null ? null : s.op({ op: 'tree', target: wanted, shallow: true });
  // Android's reader walks the whole tree whatever it is sent: the target scopes only its exclusions, before their cap.
  const targetOf = s.carrier.host === 'android' ? r => r?.roots?.[0] : null;
  const { reply, plain, resolved, surface, sheet } = await readAx(s, { limit, excluded, targetOf, surface: true }, resolve);
  // The reader's refusal of a target that the retries did not outlast: the view was replaced during the read.
  if (reply.error) throw new Error(`tree --ax: target ${wanted} changed during the read`);
  if (!reply.ax || reply.ax.unavailable) return reply;
  const id = wanted == null ? null : resolved?.roots?.[0] ?? null;
  if (wanted != null && (!plain || id == null)) throw new Error(`tree --ax: ${reply.spanned ? `target ${wanted} changed during the read` : `no view matches ${wanted}`}`);
  return axFinish(reply, plain, id, { surface, sheet });
}

/** Coverage gaps in `ax` that could change the accessibility answer for `node`.
 * Returns null when no gap affects `node`, else a reason string (possibly empty). */
function targetCoverageGap(ax, node, plain) {
  if (ax.coverage?.complete === true) return null;
  const excluded = ax.coverage?.excluded;
  if (!Array.isArray(excluded) || !excluded.length) return '';
  const { parent, facts } = plain ? axIntent(plain) : { parent: new Map(), facts: new Map() };
  const has = c => c != null && facts.has(c);
  const rawAnc = has(node?.id) ? chainOf(node.id, has, c => parent.get(c)) : [];
  const nodeAnc = rawAnc.length && parent.get(rawAnc.at(-1)) == null ? new Set(rawAnc) : null;
  const reachesNode = memoWalk(c => parent.get(c), c => (c === node?.id ? true : null), has,
    (end, path, cyclic) => cyclic || !path.length || end != null);
  const affecting = excluded.filter(x => (x.id == null ? x.frame == null
    : x.id === node?.id || !nodeAnc || nodeAnc.has(x.id) || reachesNode(x.id)));
  if (affecting.length) return affecting.map(x => `${x.root ?? x.frame ?? 'unknown'}: ${x.reason}`).join(', ');
  const extra = ax.coverage?.excludedMore > 0 && (excluded.at(-1)?.frame == null
    || (ax.source === 'android' && (!nodeAnc || (plain.nodes ?? []).some(n => n.type === 'WebView' && reachesNode(n.id)))));
  if (extra) return `${ax.coverage.excludedMore} more excluded views`;
  return null;
}

export async function nameExpectation(s, { target, value }, selectTarget) {
  const targetOf = ['ios', 'host-ios', 'macos', 'host', 'android'].includes(s.carrier.host) ? n => n?.id : null;
  const { reply, plain, resolved: node } = await readAx(s, { limit: 2000, targetOf },
    plain => selectTarget(plain.nodes, target));
  const { ax } = reply;
  const subject = `accessible name of ${JSON.stringify(target)}`;
  if (reply.spanned) return `${subject} is unavailable (the view changed during the accessibility read)`;
  if (!ax || ax.unavailable) return `${subject} is unavailable (${ax?.reason ?? 'the host reports no accessibility tree'})`;
  if (!node) return `${subject} is absent (no view carries that testId)`;
  if (node.unshown) return `${subject} is unavailable (${node.unshown})`;
  if (axCoverageTruncated(ax)) return `${subject} is unavailable (the accessibility read was truncated)`;
  const gap = targetCoverageGap(ax, node, plain);
  if (gap !== null) return `${subject} is unavailable (incomplete coverage${gap ? `: ${gap}` : ''})`;
  const matches = ax.elements.filter(e => e.id === node.id && !e.excluded?.length);
  const direct = matches.filter(e => e.via === 'self');
  const preferred = direct.length ? direct : matches.filter(e => e.via === 'owner');
  if (preferred.length > 1) return `${subject} is ambiguous (${preferred.length} ${direct.length ? 'direct' : 'owned'} accessibility elements)`;
  if (!preferred.length) return `${subject} is unavailable (the host's accessibility tree has no element for this view)`;
  const { name, nameTruncated } = preferred[0];
  if (!name?.trim()) return `${subject} is empty (the host exposes the element with no name), expected ${JSON.stringify(value)}`;
  if (nameTruncated) return `${subject} is unavailable (the accessibility name was truncated)`;
  return name === value ? null : `${subject} is ${JSON.stringify(name)}, expected ${JSON.stringify(value)}`;
}
