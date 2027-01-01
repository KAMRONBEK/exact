// Opt-in Web motion & composable gesture runtime for `exact-static-web` (`LLP 1241` D4, `LLP 1215.001`–`1215.004`).
// Loaded dynamically only on documents that declare `gesture="..."`, gesture events, or reorder handles (`0 B` otherwise).

const PROPS = ['translate', 'scale', 'rotate', 'opacity', 'height'];
const GP_KINDS = ['began', 'changed', 'ended', 'cancelled'];
const GP_HAPTICS = ['selection', 'impact-light', 'impact-medium', 'commit'];
const GP_PHASES = ['pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'lostpointercapture'];
const GP_SAMPLES = GP_PHASES.slice(1);

/*tap{*/
// Translations and scroll move the displayed centre. Undo the linear part of
// each transform around that point, including transforms on ancestors.
function tapPosition(el, e) {
  /*embedded{*/const window = el.ownerDocument?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/const box = el.getBoundingClientRect();
  const linear = new DOMMatrix();
  const style = getComputedStyle(el);
  for (let n = el; n; n = n.parentElement) {
    const {rotate, scale, transform} = n === el ? style : getComputedStyle(n);
    const m = new DOMMatrix();
    if (rotate !== 'none') {
      // Computed angles are degrees, optionally preceded by an axis or a vector.
      const parts = rotate.split(' '), degrees = parseFloat(parts.pop());
      const axis = parts.length === 3 ? parts.map(Number)
        : parts[0] === 'x' ? [1,0,0] : parts[0] === 'y' ? [0,1,0] : [0,0,1];
      m.rotateAxisAngleSelf(...axis, degrees);
    }
    if (scale !== 'none') m.scaleSelf(...scale.split(' ').map(Number));
    if (transform !== 'none') m.multiplySelf(new DOMMatrix(transform));
    // Each flat box projects its local plane onto its parent's plane.
    linear.preMultiplySelf(new DOMMatrix([m.a,m.b,m.c,m.d,0,0]));
  }
  const v = new DOMPoint(e.clientX-box.left-box.width/2, e.clientY-box.top-box.height/2, 0, 0)
    .matrixTransform(linear.inverse());
  const extra = side => style.boxSizing === 'border-box' ? 0 :
    parseFloat(style['padding'+side]) + parseFloat(style['border'+side+'Width']);
  const width = parseFloat(style.width) + extra('Left') + extra('Right');
  const height = parseFloat(style.height) + extra('Top') + extra('Bottom');
  return [v.x + width/2 - parseFloat(style.borderLeftWidth),
    v.y + height/2 - parseFloat(style.borderTopWidth)];
}
/*}else{*//*}tap*/

function touchActionCss(mask) {
  const m = mask & 0x3f;
  if (m === 0x3f) return 'auto';
  if (m === 0x1f) return 'manipulation';
  const horizontal = ['', 'pan-left', 'pan-right', 'pan-x'][m & 3];
  const vertical = ['', 'pan-up', 'pan-down', 'pan-y'][(m >> 2) & 3];
  return [horizontal, vertical, m & 0x10 && 'pinch-zoom'].filter(Boolean).join(' ') || 'none';
}

function defaultInertAncestor(el) {
  return !!(el.closest && el.closest('[inert]'));
}

function transformValues({style}) {
  return [style?.translate || '0px 0px', parseFloat(style?.scale) || 1, parseFloat(style?.rotate) || 0,
    parseFloat(style?.opacity) || 1, style?.transition || null, null];
}

function translationAxis(px, percent) {
  if (!percent) return `${px}px`;
  if (!px) return `${percent}%`;
  return `calc(${px}px ${percent < 0 ? '-' : '+'} ${Math.abs(percent)}%)`;
}

function defaultController(views) {
  const active = new Map();
  function cancel(key) {
    try { active.get(key)?.cancel(); } catch {}
    active.delete(key);
  }
  return {
    animate(op) {
      const el = views.get(op.id);
      if (!el || typeof el.animate !== 'function') return;
      const key = `${op.id}:${op.property}`;
      cancel(key);
      if (!op.values?.length || !(op.duration > 0)) return;
      const frames = op.values.map((v) => {
        if (op.property === 'translate') {
          const [x, y, xPercent, yPercent] = Array.isArray(v) ? v : [v, 0];
          return { translate: `${translationAxis(x, xPercent)} ${translationAxis(y, yPercent)}` };
        }
        if (op.property === 'rotate') return { rotate: `${v}deg` };
        if (op.property === 'height') return { height: `${v}px` };
        return { [op.property]: String(v) };
      });
      const anim = el.animate(frames, { duration: op.duration, delay: op.delay || 0, fill: 'backwards' });
      active.set(key, anim);
      /*drag{*/if (op.property === 'translate') el.$followed?.(anim);
      /*}else{*//*}drag*/    },
    retire(id, property) { cancel(`${id}:${property}`); },
    destroy(id) {
      const prefix = `${id}:`;
      for (const key of active.keys()) if (key.startsWith(prefix)) cancel(key);
    },
  };
}

async function fetchMotionWasm(wasmUrl) {
  const url = new URL(wasmUrl, typeof document === 'object' ? document.baseURI : 'http://localhost/');
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.arrayBuffer();
      if (res.status < 500 || attempt === 2) throw Error(`motion: wasm fetch HTTP ${res.status}`);
    } catch (err) {
      if (attempt === 2 || /^motion: wasm fetch HTTP 4/.test(err?.message)) throw err;
    }
    await new Promise((r) => setTimeout(r, 10 * (attempt + 1)));
  }
}

/** Instantiate the `exact-web-motion` WASM runtime (`motion.wasm`) over a session's view registry. */
export async function engine({
  /*embedded{*/window = globalThis,
  /*}else{*//*}embedded*/clock = { agent: false, now: 0 },
  wall = () => (typeof performance === 'object' ? performance.now() : Date.now()),
  views = new Map(),
  viewId = () => null,
  hooks = {},
  say = () => {},
  controller = null,
  inertAncestor = defaultInertAncestor,
  wasmUrl = new URL('motion.wasm', import.meta.url),
} = {}) {
  const bytes = globalThis.__files ? globalThis.__files('motion.wasm') : await fetchMotionWasm(wasmUrl);
  const made = await WebAssembly.instantiate(bytes, {});
  const w = (made.instance ?? made).exports;
  const enc = new TextEncoder();
  const put = (text) => {
    const b = enc.encode(text);
    const p = w.m_in(b.length);
    if (!p && b.length > 0) throw Error('motion: failed to allocate input buffer');
    if (b.length > 0) new Uint8Array(w.memory.buffer, p, b.length).set(b);
    return b.length;
  };
  const putF64 = (arr, allocate = w.m_in_f64) => {
    if (!allocate) return 0;
    const p = allocate(arr.length);
    if (!p && arr.length > 0) return 0;
    if (arr.length > 0) new Float64Array(w.memory.buffer, p, arr.length).set(arr);
    return arr.length;
  };
  const now = () => (clock.agent ? clock.now : Math.max(clock.now, wall()));
  const api = controller ?? defaultController(views);
  const nodes = new Map(), heights = new Map(), observedEls = new Map(), gpDetachers = new Map(), gpHeightNodes = new Set();

  const visObserver = typeof IntersectionObserver === 'function' && w.m_set_visible
    ? new IntersectionObserver((entries) => {
        for (const e of entries) {
          const id = observedEls.get(e.target);
          if (id != null) w.m_set_visible(id, e.isIntersecting ? 1 : 0);
        }
      })
    : null;
  const watchVis = (id) => {
    if (!visObserver) return;
    const el = views.get(id);
    if (!el || observedEls.has(el)) return;
    observedEls.set(el, id);
    visObserver.observe(el);
  };
  const unwatchVis = (id) => {
    const el = views.get(id);
    if (el && observedEls.delete(el)) visObserver.unobserve(el);
    else for (const [k, v] of observedEls) if (v === id) { observedEls.delete(k); visObserver.unobserve(k); }
  };

  const lower = () => {
    const n = w.m_lower(now() / 1000), f = new Float64Array(w.memory.buffer, w.m_out(), n), out = [];
    for (let i = 0; i < n;) {
      const [kind, id, p] = [f[i], f[i + 1], PROPS[f[i + 2]]];
      if (kind === 2) { out.push({ op: 'animate', id, property: p, delay: 0, duration: 0, values: [] }); i += 3; continue; }
      const k = f[i + 6], values = [];
      for (let j = 0, at = i + 7; j < k; j++, at += 4) {
        values.push(p === 'translate' ? (f[at + 2] || f[at + 3] ? [f[at], f[at + 1], f[at + 2], f[at + 3]] : [f[at], f[at + 1]]) : f[at]);
      }
      out.push({ op: 'animate', id, property: p, at: f[i + 3] * 1000, delay: f[i + 4] * 1000, duration: f[i + 5] * 1000, values });
      i += 7 + 4 * k;
    }
    return out;
  };

  const applyBatch = (list) => {
    for (const op of list ?? []) {
      if (op.op === 'animate') api.animate?.(op);
      else if (op.op === 'retire-motion') api.retire?.(op.id, op.property, op.token, op.runtime);
    }
  };

  const setStill = (still) => {
    if (!w.m_set_still) return;
    w.m_set_still(still ? 1 : 0);
    if (still) applyBatch(lower());
  };
  const preference = w.m_set_still && globalThis.matchMedia?.('(prefers-reduced-motion: reduce)');
  const motionChanged = () => setStill(preference.matches);
  if (preference?.addEventListener) preference.addEventListener('change', motionChanged);
  else preference?.addListener?.(motionChanged);
  if (preference?.matches) w.m_set_still(1);

  const num = (v, d) => {
    const n = typeof v === 'number' ? v : parseFloat(v);
    return Number.isFinite(n) ? n : d;
  };

  const observe = (id, [tr, scale, rotate, opacity, transition, velocity], cause) => {
    let n = nodes.get(id);
    if (!n) { nodes.set(id, n = {}); watchVis(id); }
    const parts = typeof tr === 'string' ? tr.trim().split(/\s+/) : [];
    const axis = (p) => (p?.endsWith('%') ? [0, num(p.slice(0, -1), 0)] : [num(p, 0), 0]);
    const [[x, px], [y, py]] = [axis(parts[0] ?? '0'), axis(parts[1] ?? '0')];
    if (n.transition !== transition) {
      n.transition = transition;
      if (!w.m_transitions(id, put(transition ?? '')) && transition) say(`motion: transition ${JSON.stringify(transition)} refused`);
    }
    const speed = typeof velocity === 'string' ? velocity.split(/[ \t\r\n\f]+/).filter(Boolean)
      .map(v => /^[+-]?(?:\d*\.)?\d+(?:e[+-]?\d+)?$/i.test(v) ? Math.fround(Number(v)) : NaN) : [];
    const supplied = speed.length === 2 && speed.every(Number.isFinite);
    n.velocity = velocity;
    // A spring returning from a percentage still needs its untransformed box.
    const relative = px !== 0 || py !== 0;
    if ((relative || n.relative) && /-exact-spring\(/i.test(transition)) {
      const el = views.get(id);
      w.m_translate_box(id, el?.offsetWidth ?? NaN, el?.offsetHeight ?? NaN);
    }
    n.relative = relative;
    const ok = cause === 'environment' && w.m_observe_cause
      ? w.m_observe_cause(id, x, y, px, py, num(scale, 1), num(rotate, 0), num(opacity, 1), supplied ? 1 : 0, supplied ? speed[0] : 0, supplied ? speed[1] : 0, 1, now() / 1000)
      : w.m_observe(id, x, y, px, py, num(scale, 1), num(rotate, 0), num(opacity, 1), supplied ? 1 : 0, supplied ? speed[0] : 0, supplied ? speed[1] : 0, now() / 1000);
    if (!ok) say(`motion: targets for #${id} refused`);
  };

  const observeHeight = (id, [h, transition] = []) => {
    if (!gpHeightNodes.has(id) || typeof h !== 'number') return;
    let n = nodes.get(id);
    if (!n) nodes.set(id, n = {});
    if (n.transition !== transition) { n.transition = transition; w.m_transitions(id, put(transition ?? '')); }
    w.m_height(id, h, now() / 1000);
  };

  /*surface{*/// The page plays its own height transition. The engine takes the new height and ends a return to the old one.
  const placeHeight = (id, el) => {
    el.$height = el.style.height;
    const height = parseFloat(el.$height);
    if (!Number.isFinite(height)) return;
    heights.set(id, [height, el.style.transition || null]);
    observeHeight(id, heights.get(id));
    api.animate?.({op: 'animate', id, property: 'height', delay: 0, duration: 0, values: []});
    applyBatch(lower().filter(op => op.id !== id || op.property !== 'height'));
  };
  /*}else{*//*}surface*/const readGpEvents = () => {
    const n = w.m_gp_events?.() ?? 0;
    if (!n || !w.m_gp_events_out) return [];
    const f = new Float64Array(w.memory.buffer, w.m_gp_events_out(), n), out = [];
    for (let i = 0; i < n;) {
      const tag = f[i];
      if (tag === 1 && i + 10 <= n) {
        out.push({
          type: 'lifecycle',
          programId: f[i + 1],
          node: f[i + 2],
          property: PROPS[f[i + 3]] ?? 'translate',
          kind: GP_KINDS[f[i + 4]] ?? 'cancelled',
          committedTarget: f[i + 5] ? [f[i + 6], f[i + 7]] : null,
          velocity: [f[i + 8], f[i + 9]],
        });
        i += 10;
      } else if (tag === 2 || tag === 5) {
        const end = i + (tag === 5 ? 8 : 6);
        if (end > n) break;
        out.push({
          type: 'present',
          programId: f[i + 1],
          node: f[i + 2],
          property: PROPS[f[i + 3]] ?? 'translate',
          value: tag === 5 ? [f[i + 4], f[i + 5], f[i + 6], f[i + 7]] : [f[i + 4], f[i + 5]],
        });
        i = end;
      } else if (tag === 3 && i + 3 <= n) {
        out.push({ type: 'haptic', node: f[i + 1], kind: GP_HAPTICS[f[i + 2]] ?? 'selection' });
        i += 3;
      } else if (tag === 4 && i + 9 <= n) {
        out.push({
          type: 'commit',
          node: f[i + 1],
          wireKind: f[i + 2],
          values: [f[i + 3], f[i + 4], f[i + 5], f[i + 6], f[i + 7], f[i + 8]],
        });
        i += 9;
      } else {
        break;
      }
    }
    return out;
  };

  const applyLiveProp = (el, prop, val) => {
    if (!el?.style) return;
    if (prop === 'translate') {
      el.style.translate = `${translationAxis(val[0], val[2])} ${translationAxis(val[1], val[3])}`;
      /*surface{*/el.$translate = el.style.translate;/*}else{*//*}surface*/
    } else if (prop === 'scale') el.style.scale = `${val[0]}`;
    else if (prop === 'rotate') el.style.rotate = `${val[0]}deg`;
    else if (prop === 'opacity') el.style.opacity = `${val[0]}`;
    else if (prop === 'height') {
      el.style.height = `${val[0]}px`;
      /*surface{*/el.$height = el.style.height;/*}else{*//*}surface*/
    }
  };
  /*surface{*/// The finger places the element. A transition of the page would show it behind the finger.
  const stopTransition = (el, prop) => {
    for (const animation of el.getAnimations()) if (animation.transitionProperty === prop) animation.cancel();
  };
  /*}else{*//*}surface*/

  const gpResult = (status = 0) => ({ status, events: status & 2 ? readGpEvents() : [] });

  /*surface{*/
  // A mouse sends a click when it lets go of a drag or a hold. The next press ends the wait for it.
  // A click after a drag is on `el`. A hold can end elsewhere and names no element.
  let taken;
  const endTaken = (event) => {
    // A click from the keyboard has no detail. It can come before the one that is awaited.
    if (!event.isTrusted || event.type === 'click' && !event.detail) return;
    const {el, pointer} = taken;
    event.currentTarget.removeEventListener('click', endTaken, true);
    event.currentTarget.removeEventListener('pointerdown', endTaken, true);
    if (event.type !== 'click' || (event.pointerId ?? pointer) !== pointer ||
        el && !event.composedPath().includes(el)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  // Another contact can deliver a hold, so each surface keeps its own press.
  const takeClick = (surface, el) => {
    if (!surface.$press) return;
    const scope = surface.ownerDocument.defaultView;
    taken = {el, pointer: surface.$press.pointer};
    surface.$press = null;
    scope.addEventListener('click', endTaken, true);
    scope.addEventListener('pointerdown', endTaken, true);
  };
  /*}else{*//*}surface*/
  const canAct = el => el?.isConnected && !inertAncestor(el) && !el.closest?.(':is([disabled],:disabled):not(fieldset)');
  /*pinch{*/const pinchDeltaOf = dsl => {
    const clause = dsl.match(/\bpinch\b\s*(\([^)]*)?/);
    return clause ? +(clause[1]?.match(/\bmin-delta\s*=\s*([^\s,)]+)/)?.[1] ?? 0.05) : undefined;
  };
  // The module recognizes two fingers. A trackpad sends no pointers, so its pinch is measured here.
  const hearPinches = (el, delta, fingers) => {
    const listeners = new AbortController(), active = {passive: false, signal: listeners.signal};
    // `owner` is what the app hears: 'touch', 'wheel' or 'safari'. `began` is whose gesture Safari reports.
    let owner = null, last, frame = 0, scale = 1, rest, began;
    const finish = (values = last) => {
      owner = null;
      cancelAnimationFrame(frame);
      frame = 0;
      el.$pinchrelease?.(...values);
    };
    const move = (by, values) => {
      if (owner && owner !== by) finish();
      owner = by;
      last = values;
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        if (canAct(el)) el.$pinch?.(...last);
      });
    };
    el.$pinched = (values, ended) => {
      if (!ended) {
        began = 'touch';
        move('touch', values);
      } else if (owner === 'touch') finish(values);
    };
    // The page can change the declaration from an action or a patch, so the release waits for it.
    el.$interrupt = () => {
      if (!owner) return;
      const [, x, y] = last, key = el.getAttribute('data-k');
      owner = null;
      queueMicrotask(() => {
        if (el.isConnected && el.getAttribute('data-k') === key) el.$pinchrelease?.(1, x, y);
      });
    };
    const heard = () => (el.$pinch || el.$pinchrelease) && canAct(el);
    // A browser that scrolls with both fingers would cancel their pointers.
    el.addEventListener('touchmove', e => {
      if (e.touches?.length > 1) began ??= 'touch';
      if (fingers() > 1 && e.cancelable && (owner === 'touch' || heard())) e.preventDefault();
    }, active);
    const zoom = (by, next, e) => {
      scale = next;
      if (owner === by || Math.abs(scale - 1) >= delta) move(by, [scale, e.clientX, e.clientY]);
    };
    // Browsers send a trackpad's pinch as a wheel with Control and do not say when it ends.
    el.addEventListener('wheel', e => {
      if (!e.ctrlKey || e.defaultPrevented || !heard()) return;
      e.preventDefault();
      if (owner && owner !== 'wheel') return;
      clearTimeout(rest);
      rest = setTimeout(() => {
        scale = 1;
        if (owner === 'wheel') finish();
      }, 250);
      const by = e.deltaY * (e.deltaMode === 1 ? 16 : 1);
      zoom('wheel', scale * Math.exp(-Math.min(25, Math.max(-25, by)) / 100), e);
    }, active);
    // Safari sends events of its own, also for two fingers on the screen. Their end can follow the last pointer.
    for (const type of ['gesturestart', 'gesturechange', 'gestureend']) el.addEventListener(type, e => {
      const ends = type === 'gestureend';
      if (type === 'gesturestart') began = null;
      if (fingers()) began ??= 'touch';
      if (e.defaultPrevented || !(heard() || ends && owner)) return;
      e.preventDefault();
      if (!ends) began ??= 'safari';
      if (began !== 'safari' || owner === 'touch') return;
      zoom('safari', e.scale, e);
      if (!ends) return;
      began = null;
      scale = 1;
      if (owner === 'safari') finish();
    }, active);
    return () => {
      listeners.abort();
      el.$pinched = el.$interrupt = null;
      clearTimeout(rest);
      cancelAnimationFrame(frame);
    };
  };
  /*}else{*//*}pinch*//*percent{*/// The module takes a knee as a number. The default one stands until a press measures the element.
  const withKnee = (dsl, width) => dsl.replace(/(\bknee\s*=)([^,)%]*)%/g, (text, name, percent) =>
    percent > 0 && percent <= 100 ? name + (percent * width / 100 || 64) : text);
  /*}else{*//*}percent*//*rules{*/// The module does not know `cancel-press` or `haptic`. Each node keeps the rules of its swipes, by program.
  /*knee{*/const CANCEL = /,\s*cancel-press\s*=\s*knee\b|\bcancel-press\s*=\s*knee\b\s*,?/g;
  /*}else{*//*}knee*//*haptic{*/const HAPTIC = /,\s*haptic\s*=\s*(outward|both|none)\b|\bhaptic\s*=\s*(outward|both|none)\b\s*,?/g;
  // The module still refuses the option in every other clause.
  const withoutCues = dsl => dsl.replace(/\bswipe\s*\([^)]*/g, swipe => swipe.replace(HAPTIC, ''));
  /*}else{*//*}haptic*/const rules = new Map();
  const rulesOf = (dsl, first) => {
    const swipes = new Map();
    // Clauses take programs in order. A combinator takes none.
    const clauses = dsl.split(/[;,](?![^(]*\))/).filter(c => !/^\s*(simultaneous|exclusive|sequence|require-failure)\b/.test(c));
    for (const [i, clause] of clauses.entries()) {
      if (!/^\s*swipe\b/.test(clause)) continue;
      const side = clause.match(/\(\s*(\w+)\s*[,)]/)?.[1];
      swipes.set(first + i, {
        sides: /^(both|either)$/.test(side) ? [1, -1] : /^(left|negative)$/.test(side) ? [-1] : [1],
        knee: +(clause.match(/\bknee\s*=\s*([^\s,)]+)/)?.[1] ?? w.m_gesture(0)),
        /*knee{*/takesPress: clause.search(CANCEL) >= 0,
        /*}else{*//*}knee*//*haptic{*/haptic: clause.match(/.*\bhaptic\s*=\s*(\w+)/s)?.[1],
        /*}else{*//*}haptic*/
      });
    }
    return swipes;
  };
  /*haptic{*/// How often a swipe that now stands at `x` crossed its knee, as `Paired` in the motion crate counts it.
  const crossings = (rule, x) => {
    rule.position = x;
    const past = rule.sides.map(side => side * x - rule.knee);
    // 2 is past the knee and -2 short of it. 1 and -1 are the same for a drag that crossed
    // and has not gone `slack` on. A drag that began that near is at 0.
    const slack = Math.min(4, rule.knee / 2);
    const zone = (d, was) => d > slack ? 2 : d < -slack ? -2 : was === -2 && d >= 0 ? 1 : was === 2 && d <= 0 ? -1 : was;
    const before = rule.zones ?? past.map(d => zone(d, 0));
    rule.zones = past.map((d, i) => zone(d, before[i]));
    return rule.zones.filter((now, i) => now * before[i] < 0).length;
  };
  const vibrate = kind => globalThis.navigator?.vibrate?.(kind === 'commit' ? [12, 60, 12] : 12);
  /*}else{*//*}haptic*//*}else{*//*}rules*/const programText = dsl => /*haptic{*/withoutCues(/*}else{*//*}haptic*/dsl/*knee{*/?.replace(CANCEL, '')/*}else{*//*}knee*/ ?? ''/*haptic{*/)/*}else{*//*}haptic*/;
  const gestureProgram = {
    registerDsl(node, dsl) {
      return w.m_gp_register_dsl?.(node, put(programText(dsl))) ?? 0;
    },
    registerSwipe(node, direction = 0, knee = 64, resistance = 0.2, committedTarget = null) {
      return w.m_gp_register_swipe?.(node, direction, knee, resistance, committedTarget != null ? 1 : 0, committedTarget ?? 0) ?? 0;
    },
    registerDetents(node, property = 'translate', detents = [], resistance = 0.2) {
      const propIdx = typeof property === 'number' ? property : PROPS.indexOf(property);
      if (propIdx < 0 || !detents.length || !w.m_gp_register_detents) return 0;
      const n = putF64(detents);
      return n ? w.m_gp_register_detents(node, propIdx, n, resistance) : 0;
    },
    registerPhotoTransform(node, cx = 0, cy = 0, minScale = 1, maxScale = 4) {
      return w.m_gp_register_photo_transform?.(node, cx, cy, minScale, maxScale) ?? 0;
    },
    /*center{*/center(node, at) { w.m_gp_center(node, ...at); },
    /*}else{*//*}center*//*photo{*/registerPhotoDrag(node) { return w.m_gp_register_photo_drag(node); },
    cancelPointer(id) { w.m_gp_cancel_pointer(id); },/*}else{*//*}photo*/
    remove(programId) {
      return gpResult(w.m_gp_remove?.(programId));
    },
    touchAction(node) {
      return touchActionCss(w.m_gp_touch_action?.(node) ?? 0x3f);
    },
    pointer(pointerId, phase, x, y, timeS, hitChain = [], edgeLeading = Infinity, edgeTrailing = Infinity) {
      if (!w.m_gp_pointer) return gpResult();
      const hitLen = phase === 0 ? putF64(hitChain) : /*tap{*/phase === 2 && hitChain.length ? putF64(hitChain, w.m_gp_tap_positions) : /*}else{*//*}tap*/0;
      return gpResult(w.m_gp_pointer(pointerId, phase, x, y, timeS, edgeLeading, edgeTrailing, hitLen));
    },
    advance(timeS) {
      return gpResult(w.m_gp_advance?.(timeS));
    },
    nextDeadline() {
      const d = w.m_gp_next_deadline?.() ?? -1;
      return d < 0 ? null : d;
    },
    cancelNode(node) {
      /*rules{*/rules.delete(node);
      /*}else{*//*}rules*/return gpResult(w.m_gp_cancel_node?.(node));
    },
    attachProgram(el, programId, { onEvent, onPresent, onHaptic, onCommit, ancestorScrollAxes, cancelNodeOnDetach, handleBinding/*pinch{*/, pinchDelta/*}else{*//*}pinch*/ } = {}) {
      const id = handleBinding?.node ?? viewId(el);
      if (id == null) return () => {};
      const prevTouchAction = el.style?.touchAction ?? '';
      if (!handleBinding && el.style) {
        /*surface{*/const source = el.getAttribute?.('style');
        /*}else{*//*}surface*/el.style.touchAction = gestureProgram.touchAction(id);
        /*surface{*/
        // Keep the browser's own spelling, or what it kept of a value that it refuses.
        el.$touchAction = el.style.touchAction;
        if (source) el.$touchStyle = [source, el.getAttribute('style')];
        /*}else{*//*}surface*/
      }

      const hitChainOf = (start) => {
        const chain = [];
        for (let cur = start; cur; cur = cur.parentElement) {
          const cid = cur === el ? id : viewId(cur);
          if (cid != null) chain.push(cid);
        }
        return chain.length ? chain : [id];
      };
      const edgeDistances = (e) => {
        const rtl = (typeof getComputedStyle === 'function' ? getComputedStyle(el)?.direction : el.dir) === 'rtl';
        const vw = typeof globalThis.innerWidth === 'number' && globalThis.innerWidth > 0 ? globalThis.innerWidth : 0;
        const left = Number.isFinite(e.clientX) ? Math.max(0, e.clientX) : Infinity;
        const right = vw > 0 && Number.isFinite(e.clientX) ? Math.max(0, vw - e.clientX) : Infinity;
        return rtl ? [right, left] : [left, right];
      };
      let deadlineTimer = null;
      const dispatchBatch = ({ status, events }, move/*knee{*/, sample/*}else{*//*}knee*/) => {
        for (const ev of events) {
          const targetEl = views.get(ev.node) ?? (ev.node === id ? el : null);
          if (ev.type === 'lifecycle') {
            if (ev.kind === 'began') {
              /*surface{*/
              // The surface inside another one can be the first to hear of the other's drag.
              // That one can hold the pointer, and taking it would cancel its gesture.
              const surface = ev.node === id ? el : targetEl;
              el.$captures ||= surface === el && !!move;
              if (surface) {
                /*knee{*/// The knee takes the press.
                if (!rules.get(ev.node)?.get(ev.programId)?.takesPress) /*}else{*//*}knee*/surface.$began = true;
                surface.$eases = globalThis.getComputedStyle?.(surface).transitionDuration?.split(',').some(parseFloat);
              }
              /*}else{*//*}surface*/
              api.animate?.({ op: 'animate', id: ev.node, property: ev.property, delay: 0, duration: 0, values: [] });
            } else if (targetEl && (ev.kind === 'ended' || ev.kind === 'cancelled')) {
              /*surface{*/for (const p in targetEl.$live) if (targetEl.$live[p][0] === ev.programId) delete targetEl.$live[p];
              // The release action can write the style again. With reduced motion the final value takes effect at once.
              if (targetEl.$eases && preference?.matches) queueMicrotask(() => stopTransition(targetEl, ev.property));
              /*}else{*//*}surface*/
              if (ev.property === 'translate' && w.m_gp_translate_target(ev.node)) {
                applyLiveProp(targetEl, ev.property, [0, 1, 2, 3].map(i => w.m_scratch(i)));
              } else if (ev.committedTarget) {
                applyLiveProp(targetEl, ev.property, ev.committedTarget);
              }
            }
            /*rules{*/const rule = rules.get(ev.node)?.get(ev.programId);
            /*kneeRange{*/if (rule && ev.kind === 'ended') {
              const open = ev.committedTarget && events.some(e => e.node === ev.node && (e.wireKind === 9 || e.wireKind === 10));
              rule.offset = open ? ev.committedTarget[0] - rule.origin : 0;
            }
            /*}else{*//*}kneeRange*/
            // A swipe begins with the authored place that its knee counts from.
            if (rule && ev.kind === 'began') {
              rule.origin = ev.committedTarget[0];
              /*kneeRange{*/if (targetEl) targetEl.$range = rule;/*}else{*//*}kneeRange*/
              /*haptic{*/rule.zones = null;
              /*}else{*//*}haptic*/
            }
            /*}else{*//*}rules*/onEvent?.(ev, { ancestorScrollAxes });
          } else if (ev.type === 'present') {
            if (targetEl) applyLiveProp(targetEl, ev.property, ev.value);
            /*surface{*/if (targetEl?.$eases) stopTransition(targetEl, ev.property);
            if (targetEl) (targetEl.$live ??= {})[ev.property] = [ev.programId, targetEl.style[ev.property]];/*}else{*//*}surface*/
            /*rules{*/const rule = rules.get(ev.node)?.get(ev.programId);
            /*knee{*/// The release can be the first sample past the knee. Its click can land outside the element.
            if (sample?.isTrusted && targetEl && rule?.takesPress && rule.sides.some(side => side * (ev.value[0] - rule.origin) >= rule.knee)) {
              if (move && ev.node === id) el.setPointerCapture(move.pointerId);
              if (targetEl.$press?.pointer === sample.pointerId) takeClick(targetEl);
            }
            /*}else{*//*}knee*//*haptic{*/// A silent swipe still keeps its place, for a choice that changes under the finger.
            for (let n = rule ? crossings(rule, ev.value[0] - rule.origin) : 0; n && rule.haptic === 'both'; n--) {
              vibrate('impact-light');
              onHaptic?.({ type: 'haptic', node: ev.node, kind: 'impact-light' });
            }
            /*}else{*//*}haptic*//*}else{*//*}rules*/onPresent?.(ev);
          } else if (ev.type === 'haptic') {
            /*haptic{*/// The module plays each swipe outward. The next event that names a program names the one that plays.
            const {programId} = events.slice(events.indexOf(ev)).find(next => next.programId) ?? {};
            const choice = rules.get(ev.node)?.get(programId)?.haptic;
            if (choice === 'outward') vibrate(ev.kind);
            else if (choice) continue;
            /*}else{*//*}haptic*/onHaptic?.(ev);
          } else if (ev.type === 'commit') {
            if (canAct(targetEl)/*pinch{*/ || ev.wireKind === 78 && targetEl?.isConnected/*}else{*//*}pinch*/) {
              const v = ev.values;
              /*retune{*//*knee{*/// A smaller knee can commit on release without another move.
              if ((ev.wireKind === 9 || ev.wireKind === 10) && sample?.isTrusted && targetEl.$press?.pointer === sample.pointerId) takeClick(targetEl);
              /*}else{*//*}knee*//*}else{*//*}retune*/if (ev.wireKind === 9) targetEl.$swipe?.();
              else if (ev.wireKind === 10) targetEl.$swipeleft?.();
              else if (ev.wireKind === 11 && Number.isFinite(v[0]) && Number.isFinite(v[1])) targetEl.$detentrelease?.(v[0], v[1]);
              else if (ev.wireKind === 12 && Number.isFinite(v[0]) && Number.isFinite(v[1])) targetEl.$heightrelease?.(v[0], v[1]);
              else if (ev.wireKind === 13 && v.every(Number.isFinite) && v[2] > 0) {
                const receiver = ev.node === id && handleBinding ? handleBinding.receiver() : targetEl;
                receiver?.$trelease?.(...v);
              }
              else if (ev.wireKind === 14 && targetEl.$dblclick) {
                targetEl.$dblclick(/*tap{*/v[0],v[1]/*}else{*//*}tap*/);
                if (targetEl.isConnected && views.get(ev.node) === targetEl) {
                  observe(ev.node, transformValues(targetEl));
                }
              }
              else if (ev.wireKind === 15) /*surface{*/takeClick(targetEl), /*}else{*//*}surface*/targetEl.$longpress?.();
              /*pinch{*/else if (ev.wireKind === 77 || ev.wireKind === 78) targetEl.$pinched?.(v.slice(0, 3), ev.wireKind === 78);
              /*}else{*//*}pinch*/else if (ev.wireKind === 16 && v.every(Number.isFinite)) targetEl.$panrelease?.(...v);
              onCommit?.(ev);
            }
          }
        }
        if (status & 4) applyBatch(lower());
      };
      const scheduleDeadline = (curS) => {
        if (deadlineTimer != null) { clearTimeout(deadlineTimer); deadlineTimer = null; }
        const d = gestureProgram.nextDeadline();
        if (d == null || typeof setTimeout !== 'function') return;
        const delayMs = Math.max(1, Math.ceil((d - curS) * 1000));
        deadlineTimer = setTimeout(() => {
          deadlineTimer = null;
          if (detached) return;
          dispatchBatch(gestureProgram.advance(d));
          scheduleDeadline(d);
        }, delayMs);
      };
      // Track the contact beyond the hit box without taking the child's click.
      const scope = el.ownerDocument?.defaultView ?? el;
      let contacts, units;
      /*nested{*/// For each contact that an element inside this one also follows, whether that one still does.
      const inner = new Map();
      /*}else{*//*}nested*//*percent{*/el.$held = () => contacts;
      /*}else{*//*}percent*/// A native drag, of a link or of selected text, would cancel the pointer of a gesture that moves.
      const keepPointer = (e) => { if (handleBinding || !/^(auto|manipulation)$/.test(el.style?.touchAction)/*pinch{*/ && el.style.touchAction !== 'pan-x pan-y'/*}else{*//*}pinch*/) e.preventDefault(); };
      const stopTracking = () => {
        scope.removeEventListener('dragstart', keepPointer, true);
        for (const type of GP_SAMPLES) scope.removeEventListener(type, onPointer, true);
        for (const pointer of contacts) {
          if (el.hasPointerCapture?.(pointer)) el.releasePointerCapture(pointer);
        }
        contacts = null;
      };
      const onPointer = (e) => {
        if (e.type === 'lostpointercapture' && e.target && e.target !== el) return;
        const phase = GP_PHASES.indexOf(e.type);
        const pointer = e.pointerId ?? 1;
        if (phase !== 0 && !contacts?.has(pointer)) return;
        const point = handleBinding ? handleBinding.sample(e, phase) : e;
        if (!point) return;
        const chain = phase === 0 ? hitChainOf(el) : [];
        if (phase === 0) {
          // A tap or long press inside a draggable view submits the contact on its behalf.
          const owner = /*nested{*/chain.map(key => views.get(key)).find(box =>
            /\b(photo-transform|swipe|detents|pan|pinch)\b/.test(box?.$gestureDsl)) ?? /*}else{*//*}nested*/el;
          /*pinch{*/// Pinch actions report the viewport midpoint and span, just like trackpad pinches.
          /*}else{*//*}pinch*/if (!contacts) units = handleBinding/*pinch{*/ || owner.$pinched/*}else{*//*}pinch*/ ? [1, 1] : parentScale(owner);
          /*percent{*/for (const key of chain) {
            const box = views.get(key), dsl = box?.$gestureDsl;
            if (!dsl || box.$held()) continue;
            /*retune{*/box.$swipeWidth = box.offsetWidth;
            /*}else{*//*}retune*/if (!dsl.includes('%')) continue;
            const sized = withKnee(dsl, box.$swipeWidth ?? box.offsetWidth);
            if (sized === box.$sized) continue;
            gestureProgram.cancelNode(key);
            /*rules{*/const first = /*}else{*//*}rules*/gestureProgram.registerDsl(key, box.$sized = sized);/*rules{*/
            rules.set(key, rulesOf(sized, first));/*}else{*//*}rules*/
          }
          /*}else{*//*}percent*//*center{*/for (const key of chain) {
            const box = views.get(key);
            if (box?.$gestureDsl?.includes('photo-transform')) gestureProgram.center(key, centerOf(box, box === owner ? units : parentScale(box)));
          }
          /*}else{*//*}center*//*surface{*/if (e.isPrimary) {
            el.$press = e.isTrusted && {pointer, x: e.clientX, y: e.clientY};
            el.$began = el.$captures = false;
          }
          /*}else{*//*}surface*/if (!contacts) {
            contacts = new Set();
            scope.addEventListener('dragstart', keepPointer, true);
            for (const type of GP_SAMPLES) scope.addEventListener(type, onPointer, true);
          }
          contacts.add(pointer);
          if (e.isTrusted && (handleBinding || e.target === el)) el.setPointerCapture(pointer);
        } else if (phase >= 2) {
          contacts.delete(pointer);
          if (!contacts.size) stopTracking();
        }
        const timeS = (typeof e.timeStamp === 'number' && Number.isFinite(e.timeStamp) && e.timeStamp >= 0 ? e.timeStamp : now()) / 1000;
        const [lead, trail] = phase === 0 ? edgeDistances(e) : [Infinity, Infinity];
        /*tap{*/
        if (phase === 2 && !handleBinding) {
          for (const key of hitChainOf(el)) {
            const box = views.get(key);
            if (box?.dataset?.exactTap !== undefined) {
              chain.push(key, ...tapPosition(box, e));
            }
          }
        }
        /*}else{*//*}tap*/
        /*nested{*/// One element gives each sample. The innermost knows its own tap position and captures its pointer.
        let given = false;
        if (!handleBinding) {
          if (phase === 0) {
            const within = e.$follows;
            inner.set(pointer, within);
            e.$follows = () => contacts?.has(pointer) || within?.();
          }
          given = e.$given || inner.get(pointer)?.();
          e.$given ||= !given;
          if (phase >= 2) inner.delete(pointer);
        }
        /*}else{*//*}nested*/const batch = /*nested{*/given ? gpResult() : /*}else{*//*}nested*/gestureProgram.pointer(pointer, phase, (point.clientX ?? 0) / units[0], (point.clientY ?? 0) / units[1], timeS, chain, lead, trail);
        dispatchBatch(batch, phase === 1 ? e : null/*knee{*/, e/*}else{*//*}knee*/);
        /*surface{*/
        // An unsteady press moves a little. Until the drag takes it, its click belongs to the button inside.
        // A captured pointer sends the click here. One that is let go in this event can click outside `el`.
        if (e.isTrusted && el.$began && pointer === el.$press?.pointer &&
            Math.hypot(e.clientX - el.$press.x, e.clientY - el.$press.y) >= 10) {
          if (phase === 1 && el.$captures) el.setPointerCapture(pointer);
          takeClick(el, phase === 1 && el);
        }
        /*}else{*//*}surface*/
        handleBinding?.afterSample(e, phase);
        scheduleDeadline(timeS);
      };
      el.addEventListener('pointerdown', onPointer);
      /*pinch{*/const endPinches = pinchDelta === undefined ? null : hearPinches(el, pinchDelta, () => contacts?.size);
      /*}else{*//*}pinch*/let detached = false;
      const detach = () => {
        if (detached) return;
        detached = true;
        if (deadlineTimer != null) { clearTimeout(deadlineTimer); deadlineTimer = null; }
        el.removeEventListener('pointerdown', onPointer);
        /*pinch{*/endPinches?.();
        /*}else{*//*}pinch*/if (contacts) stopTracking();
        /*surface{*/if (!handleBinding) el.$touchAction = el.$touchStyle = el.$live = undefined;
        /*}else{*//*}surface*/if (!handleBinding && el.style) el.style.touchAction = prevTouchAction;
        if (cancelNodeOnDetach) {
          const batch = gestureProgram.cancelNode(id);
          /*retune{*/if (batch.status & 4) dispatchBatch(batch);/*}else{*//*}retune*/
        }
        else if (programId) gestureProgram.remove(programId);
        const set = gpDetachers.get(id);
        if (set) { set.delete(detach); if (!set.size) gpDetachers.delete(id); }
      };
      let set = gpDetachers.get(id);
      if (!set) gpDetachers.set(id, set = new Set());
      set.add(detach);
      return detach;
    },
  };

  hooks.observe = observe;

  return {
    api,
    now,
    observe,
    gestureProgram,
    /*order{*/order(root/*embedded{*/, own/*}else{*//*}embedded*/) { return bindReorder(w, root/*embedded{*/, own/*}else{*//*}embedded*/); },/*}else{*//*}order*/
    setVisible(id, visible) { w.m_set_visible?.(id, visible ? 1 : 0); },
    setStill,
    flush() { applyBatch(lower()); },
    /*surface{*/
    // The page writes the whole style of a gesture's element, and with it removes the runtime's
    // values. The engine takes the new place, and a finger keeps the element until it lets go.
    restyle(el) {
      const {style, $touchAction: own, $live: live} = el;
      if (own === undefined) return;
      // The browser spells the attribute as `cssText` after each write of one property. The page's text
      // has no spaces, so it differs even when the page writes the very place where the finger is.
      const source = el.getAttribute('style'), written = source !== style.cssText;
      if (style.touchAction !== own) {
        style.touchAction = own;
        if (written && !live) el.$touchStyle = [source, el.getAttribute('style')];
      }
      // During a drag the last authored height can differ from the one under the finger.
      const id = viewId(el);
      if (gpHeightNodes.has(id) && (live?.height
          ? written && parseFloat(style.height) !== heights.get(id)?.[0]
          : style.height !== el.$height)) placeHeight(id, el);
      if (style.translate === el.$translate && !(written && Object.keys(live ?? {}).length)) return;
      /*kneeRange{*/if (!live?.translate) el.$range = null;
      /*}else{*//*}kneeRange*/// The page plays its own transitions. The engine only ends a return to the old place.
      observe(id, transformValues(el), 'environment');
      for (const prop in live) style[prop] = live[prop][1];
      el.$translate = style.translate;
      el.$height = style.height;
      applyBatch(lower());
    },
    /*}else{*//*}surface*/
    height(id, v) { heights.set(id, v); observeHeight(id, v); },
    gone(id) {
      unwatchVis(id);
      gpHeightNodes.delete(id);
      const ds = gpDetachers.get(id);
      if (ds) for (const d of [...ds]) d();
      heights.delete(id);
      nodes.delete(id);
      w.m_remove?.(id);
      api.destroy?.(id);
    },
    gesture(el, dsl, opts) {
      if (!w.m_gp_register_dsl) return null;
      if (el.$gestureDsl === dsl && el.$gestureDetach) return el.$gestureDetach;
      /*pinch{*/el.$interrupt?.();
      /*}else{*//*}pinch*/if (el.$gestureDetach) { el.$gestureDetach(); el.$gestureDetach = null; el.$gestureDsl = null; }
      if (!dsl) return null;
      const id = viewId(el);
      if (id == null) return null;
      const pid = gestureProgram.registerDsl(id, /*percent{*/(el.$sized = withKnee(dsl, 0)) || /*}else{*//*}percent*/dsl);
      if (!pid) return null;
      /*rules{*/rules.set(id, rulesOf(el.$sized ?? dsl, pid));
      /*}else{*//*}rules*/const bindsHeight = /\b(?:height-drag|detents\s*\(\s*height\b)/.test(dsl);
      if (bindsHeight) {
        gpHeightNodes.add(id);
        if (heights.has(id)) observeHeight(id, heights.get(id));
      }
      const rawDetach = gestureProgram.attachProgram(el, pid, { ...opts, cancelNodeOnDetach: true/*pinch{*/, pinchDelta: pinchDeltaOf(dsl)/*}else{*//*}pinch*/ });
      const detach = () => {
        if (el.$gestureDetach === detach) { el.$gestureDetach = null; el.$gestureDsl = null; }
        if (bindsHeight) gpHeightNodes.delete(id);
        rawDetach();
      };
      el.$gestureDsl = dsl;
      el.$gestureDetach = detach;
      return detach;
    },
    /*retune{*/retune(el, dsl) {
      if (!dsl || !el.$gestureDsl) return false;
      const id = viewId(el);
      const old = el.$sized ?? el.$gestureDsl;
      const next = /*liveKnee{*/withKnee(dsl, el.$swipeWidth) || /*}else{*//*}liveKnee*/dsl;
      if (!w.m_gp_retune(id, put(programText(old) + '\0' + programText(next)))) return false;
      /*rules{*/const updated = rulesOf(next, 0).values();
      for (const [pid, rule] of rules.get(id)) {
        const value = updated.next().value;
        /*knee{*/if (el.$live?.translate?.[0] === pid) el.$began = !value.takesPress;
        /*}else{*//*}knee*//*haptic{*/if (rule.knee !== value.knee || rule.haptic !== value.haptic || String(rule.sides) !== String(value.sides)) {
          rule.zones = null;
          if (rule.position != null) crossings(value, rule.position);
        }
        /*}else{*//*}haptic*/Object.assign(rule, value);
      }
      /*}else{*//*}rules*//*liveKnee{*/el.$sized = next;
      /*}else{*//*}liveKnee*/el.$gestureDsl = dsl;
      return true;
    },
    /*}else{*//*}retune*/swipe(el) {
      if (el.$swiping) return;
      el.$swiping = true;
      const id = viewId(el);
      if (w.m_gp_register_swipe && id != null) {
        const dir = el.$swipe && el.$swipeleft ? 2 : el.$swipeleft ? 1 : 0;
        const pid = gestureProgram.registerSwipe(id, dir, w.m_gesture(0) || 64, w.m_gesture(1) || 0.2, null);
        if (pid) gestureProgram.attachProgram(el, pid);
      }
    },
    close() {
      if (preference?.removeEventListener) preference.removeEventListener('change', motionChanged);
      else preference?.removeListener?.(motionChanged);
      for (const id of [...gpDetachers.keys()]) {
        for (const d of [...(gpDetachers.get(id) ?? [])]) d();
      }
      gpDetachers.clear();
      for (const [el] of [...observedEls]) visObserver?.unobserve(el);
      observedEls.clear();
    },
  };
}

// A gesture writes distances in the parent’s layout units. Keep the same units until the last lift.
function parentScale(el) {
  /*embedded{*/const window = el.ownerDocument?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/let x = 1, y = 1;
  for (let n = el.parentElement; n; n = n.parentElement) {
    const [sx, sy = sx] = getComputedStyle(n).scale.split(' ');
    x *= Number(sx) || 1;
    y *= Number(sy) || 1;
  }
  return [x, y];
}

/*center{*/
// The centre of an element without its translation in pixels, in the same units as the contacts. The module holds that
// part of the translation. A scale and a rotation keep the centre.
function centerOf(el, units) {
  /*embedded{*/const window = el.ownerDocument?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/const rect = el.getBoundingClientRect(), shift = getComputedStyle(el).translate.match(/calc\([^)]*\)|\S+/g);
  const pixels = axis => { const at = /(-?) ?([\d.]+(?:e-\d+)?)px/.exec(shift?.[axis]); return at ? +(at[1] + at[2]) : 0; };
  return [(rect.left + rect.width / 2) / units[0] - pixels(0), (rect.top + rect.height / 2) / units[1] - pixels(1)];
}
/*}else{*//*}center*/

/*photo{*/
// The photo's border box and the clip's padding box are both measured before transforms.
function observePhotoGeometry(handle, target, clip, changed) {
  /*embedded{*/const window = handle.ownerDocument?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/let last, port, image;
  function send() {
    if (!port || !image || !handle.isConnected || !handle.$tgeometry) return;
    const size = [...port, ...image];
    if (last?.every((n, i) => n === size[i])) return;
    if (last) changed();
    last = size;
    handle.$tgeometry(...size);
  }
  if (typeof ResizeObserver !== 'function') {
    port = [clip.clientWidth, clip.clientHeight];
    image = [target.offsetWidth, target.offsetHeight];
    let live = true;
    queueMicrotask(() => { if (live) send(); });
    return () => { live = false; };
  }
  function measure(entries) {
    for (const entry of entries) {
      const style = getComputedStyle(entry.target);
      if (entry.target === clip) {
        port = [entry.contentRect.width + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight),
          entry.contentRect.height + parseFloat(style.paddingTop) + parseFloat(style.paddingBottom)];
      } else {
        const box = entry.borderBoxSize[0];
        image = style.writingMode.startsWith('horizontal') ? [box.inlineSize, box.blockSize] : [box.blockSize, box.inlineSize];
      }
    }
    send();
  }
  // The clip's padding box can change through its content or its outer border.
  const borders = new ResizeObserver(measure), content = new ResizeObserver(measure);
  borders.observe(target, {box: 'border-box'});
  borders.observe(clip, {box: 'border-box'});
  content.observe(clip);
  return () => { borders.disconnect(); content.disconnect(); };
}

function bindPhotoHandle(motion, node, handle, target, clip, owners, isCurrent) {
  /*embedded{*/const window = handle.ownerDocument?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/const gestures = motion.gestureProgram;
  const pointers = new Set(), saved = new Map(), painted = new Map();
  let detach, center, units;
  function restore() {
    for (const [prop, value] of painted) {
      if (target.style.getPropertyValue(prop) !== value) continue;
      const [authored, priority] = saved.get(prop);
      target.style.setProperty(prop, authored, priority);
    }
    painted.clear();
  }
  function stop() {
    if (!detach) return;
    for (const id of pointers) {
      gestures.cancelPointer(id);
      if (handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
    }
    pointers.clear();
    restore();
    saved.clear();
    owners.delete(target);
    detach();
    detach = null;
  }
  const disconnect = observePhotoGeometry(handle, target, clip, stop);
  function current() {
    return isCurrent() && handle.isConnected && target.parentElement === clip && !handle.closest('[inert],:is([disabled],:disabled):not(fieldset),[hidden]');
  }
  function takes(event) {
    return event.button === 0 && event.target.closest('[data-transformdragfor]') === handle &&
      !event.target.closest('button,a,input,textarea,select,[contenteditable],[role="button"],[data-exact-gesture]');
  }
  function sample(event, phase) {
    if (!current() || [...painted].some(([key, value]) => target.style.getPropertyValue(key) !== value)) { stop(); return; }
    if (phase === 0) {
      if (pointers.size >= 2 || !takes(event)) return;
      pointers.add(event.pointerId);
    } else if (!pointers.has(event.pointerId)) return;
    return {clientX: event.clientX / units[0] - center[0], clientY: event.clientY / units[1] - center[1]};
  }
  function start(event) {
    if (detach || owners.has(target) || !event.isPrimary || !current() || !takes(event)) return;
    const program = gestures.registerPhotoDrag(node);
    if (!program) throw Error('photo gesture registration refused');
    const style = getComputedStyle(target), rect = target.getBoundingClientRect();
    const scale = parseFloat(style.scale) || 1;
    units = parentScale(target);
    const shift = style.translate.split(/\s+/);
    const offset = (value, length) => (parseFloat(value) || 0) * (value?.endsWith('%') ? length / scale / 100 : 1);
    center = [(rect.left + rect.width / 2) / units[0] - offset(shift[0], rect.width / Math.abs(units[0])),
      (rect.top + rect.height / 2) / units[1] - offset(shift[1], rect.height / Math.abs(units[1]))];
    for (const prop of ['translate', 'scale']) saved.set(prop, [target.style.getPropertyValue(prop), target.style.getPropertyPriority(prop)]);
    motion.observe(node, [style.translate, style.scale, 0, 1, null, null]);
    motion.flush();
    owners.set(target, handle);
    detach = gestures.attachProgram(handle, program, {
      handleBinding: {
        node, sample,
        receiver() { restore(); return current() ? handle : null; },
        afterSample(e, phase) {
          if (phase >= 2) pointers.delete(e.pointerId);
          if (phase >= 3 || !pointers.size) stop();
        },
      },
      onPresent(e) {
        if (e.node === node && saved.has(e.property)) painted.set(e.property, target.style.getPropertyValue(e.property));
      },
    });
  }
  handle.addEventListener('pointerdown', start, true);
  return () => { disconnect(); handle.removeEventListener('pointerdown', start, true); stop(); };
}
/*}else{*//*}photo*/

/** Keep gesture programs attached to their mounted DOM elements. */
export async function mountMotion(root, options = {}) {
  /*embedded{*/const document = root.ownerDocument, window = document?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/const selector = '[data-exact-gesture]' /*order{*/ + ',[data-reorderfor]' /*}else{*//*}order*/ /*photo{*/ + ',[data-transformdragfor]' /*}else{*//*}photo*/ /*drag{*/ + ',[data-exact-scope]' /*}else{*//*}drag*/;
  const views = new Map(), records = new Map();
  const mo = await engine({/*embedded{*/window, /*}else{*//*}embedded*/views, viewId: el => records.get(el)?.id, ...options});
  /*photo{*/const owners = new WeakMap();/*}else{*//*}photo*/
  /*order{*/const order = root?.nodeType ? mo.order(root/*embedded{*/, options.own/*}else{*//*}embedded*/) : null;/*}else{*//*}order*/
  let nextId = 1, closed = false;
  function retire(el) {
    const record = records.get(el);
    if (!record) return;
    /*photo{*/record.disconnect?.();/*}else{*//*}photo*/
    /*pinch{*/if (!closed && root.contains(el) && el.getAttribute('data-k') === record.key) el.$interrupt?.();
    /*}else{*//*}pinch*/el.$gestureDetach?.();
    mo.gone(record.id);
    records.delete(el);
    views.delete(record.id);
  }
  function register(el, target, dsl, key) {
    const record = {id:nextId++, dsl, key};
    records.set(el, record);
    views.set(record.id, target);
    return record;
  }
  /*photo{*/function updatePhoto(el, name, key, previous) {
    let target = el.parentElement;
    while (target && target !== root && target.id !== name) target = target.parentElement;
    const clip = target && target !== root && target.parentElement;
    const targetKey = clip && target.getAttribute('data-k'), clipKey = clip && clip.getAttribute('data-k');
    if (previous && previous.target === target && previous.clip === clip && previous.key === key &&
        previous.targetKey === targetKey && previous.clipKey === clipKey) return;
    if (previous) retire(el);
    if (!clip) return;
    const record = register(el, target, null, key);
    Object.assign(record, {target, clip, targetKey, clipKey});
    record.disconnect = bindPhotoHandle(mo, record.id, el, target, clip, owners, () =>
      records.get(el) === record && el.getAttribute('data-k') === key && el.getAttribute('data-transformdragfor') === target.id &&
      target.contains(el) && target.getAttribute('data-k') === targetKey && clip.getAttribute('data-k') === clipKey);
  }/*}else{*//*}photo*/
  /*release{*/function photoActions(el, record) {
    const current = () => records.get(el) === record && root.contains(el) &&
      el.getAttribute('data-k') === record.key && el.getAttribute('data-exact-gesture') === record.dsl;
    let pose;
    return {
      onEvent({node, kind, property}) {
        if (node !== record.id) return;
        if (kind === 'began' && property === 'translate') {
          const {translate, scale, rotate} = el.style;
          pose = {translate, scale, rotate};
        } else if (pose && (kind === 'cancelled' || (kind === 'ended' && property === 'scale'))) {
          // A release action that keeps the same values can skip the style write.
          if (current()) Object.assign(el.style, pose);
          pose = null;
        }
      },
      onCommit({node, wireKind}) {
        if (node !== record.id || wireKind !== 13 || !current()) return;
        mo.observe(node, transformValues(el));
      },
    };
  }/*}else{*//*}release*/
  function update(el) {
    /*order{*/if (el.getAttribute('data-reorderfor')) {
      if (!el.hasAttribute('role')) el.setAttribute('role','button');
      if (!el.hasAttribute('tabindex')) el.tabIndex = 0;
    }/*}else{*//*}order*/
    const dsl = el.getAttribute('data-exact-gesture'), key = el.getAttribute('data-k');
    let record = records.get(el);
    /*photo{*/const name = el.getAttribute('data-transformdragfor');
    if (name) { updatePhoto(el, name, key, record); return; }
    /*}else{*//*}photo*/
    /*retune{*/if (record && dsl !== record.dsl && key === record.key && mo.retune(el, dsl)) record.dsl = dsl;
    /*}else{*//*}retune*/if (record && (!dsl || key !== record.key /*photo{*/ || record.target /*}else{*//*}photo*/)) {
      retire(el);
      record = undefined;
    }
    if (!dsl) return;
    const known = record;
    if (!record) record = register(el, el, dsl, key);
    else record.dsl = dsl;
    const h = parseFloat(el.style?.height);
    if (Number.isFinite(h)) mo.height(record.id, [h, el.style?.transition || null]);
    /*surface{*/if (known) mo.restyle(el);
    else /*}else{*//*}surface*/mo.observe(record.id, transformValues(el));
    mo.gesture(el, dsl /*release{*/, el.$trelease ? photoActions(el, record) : undefined/*}else{*//*}release*/);
  }
  /*drag{*/const scopes = new Map(), drags = new Map(), moving = new Set(), springs = new WeakMap();
  let frame = 0;
  const read = (el, name) => getComputedStyle(el).getPropertyValue(name).trim();
  // The nearest scope of a name exports its drag. Two drags there, or none, leave the name without one.
  function resolveDrags() {
    scopes.clear();
    drags.clear();
    for (const el of root.querySelectorAll('[data-exact-scope]')) {
      const text = read(el, '--exact-scope');
      scopes.set(el, {text, sources:new Map(text.split(' ').filter(Boolean).map(name => [name, []]))});
    }
    for (const el of records.keys()) {
      const text = read(el, '--exact-drag'), [name, axis] = text.split(' ');
      const drag = {text, axis, targets:[el]};
      drags.set(el, drag);
      el.$followed = null;
      if (!name.startsWith('--')) continue;
      drag.at = '--exact-at' + name;
      /*kneeRange{*/drag.knee = '--exact-knee' + name;/*}else{*//*}kneeRange*/
      // The compositor could show a spring ahead of its followers, so a frame callback seeks it.
      el.$followed = spring => {
        spring.pause();
        springs.set(spring, document.timeline.currentTime);
        follow(el);
      };
      for (let up = el.parentElement; up; up = up.parentElement) {
        const sources = scopes.get(up)?.sources.get(name);
        if (sources) { sources.push(el); break; }
      }
    }
    for (const [el, {sources}] of scopes) for (const [name, from] of sources) {
      if (from.length === 1) drags.get(from[0]).targets.push(el);
      else {
        el.style.setProperty('--exact-at' + name, 'initial');
        /*kneeRange{*/el.style.setProperty('--exact-knee' + name, 'initial');/*}else{*//*}kneeRange*/
      }
    }
    for (const el of drags.keys()) follow(el);
  }
  function follow(el) {
    moving.delete(el);
    const drag = drags.get(el);
    if (!drag?.at) return;
    let moves = false;
    /*kneeRange{*/let returning = false;/*}else{*//*}kneeRange*/
    for (const a of el.getAnimations()) {
      const time = document.timeline.currentTime - springs.get(a);
      if (time >= a.effect.getComputedTiming().endTime) a.finish();
      else {
        if (time >= 0) a.currentTime = time;
        /*kneeRange{*/returning ||= time >= 0;/*}else{*//*}kneeRange*/
        moves ||= time >= 0 || a.playState === 'running' && a.effect.getKeyframes().some(k => 'translate' in k);
      }
    }
    const x = drag.axis === 'x';
    const part = getComputedStyle(el).translate.match(/calc\([^)]*\)|\S+/g)?.[x ? 0 : 1] ?? '';
    let at = 0;
    for (const [, sign, n, unit] of part.matchAll(/([+-]?)\s*([\d.]+(?:e[+-]?\d+)?)(px|%)/g)) {
      at += Number(sign + n) * (unit === '%' ? (x ? el.offsetWidth : el.offsetHeight) / 100 : 1);
    }
    /*kneeRange{*/// Once the card settles, only a swipe that left it open has a displacement.
    const tracking = el.$live?.translate || returning;
    if (!tracking && !el.$range?.offset) el.$range = null;
    const rule = el.$range;
    const percent = rule ? (tracking ? at - rule.origin : rule.offset) * 100 / rule.knee : 0;
    /*}else{*//*}kneeRange*/for (const {style} of drag.targets) {
      /*kneeRange{*/if (style.getPropertyValue(drag.knee) !== String(percent)) style.setProperty(drag.knee, percent);/*}else{*//*}kneeRange*/
      if (style.getPropertyValue(drag.at) !== String(at)) style.setProperty(drag.at, at);
    }
    // Only a spring or a transition moves the element without a write to its style.
    if (moves) {
      moving.add(el);
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        for (const el of [...moving]) follow(el);
      });
    }
  }
  // A view update can write the whole style, and with it remove the distance or change a name.
  function styled(el) {
    const scope = scopes.get(el), drag = drags.get(el);
    if (drag && read(el, '--exact-drag') !== drag.text || scope && (read(el, '--exact-scope') !== scope.text ||
        [...scope.sources.keys()].some(name => !el.style.getPropertyValue('--exact-at' + name)))) resolveDrags();
    else if (drag) follow(el);
  }
  /*}else{*//*}drag*/function sync() {
    if (closed || !root?.querySelectorAll) return;
    const current = new Set(root.querySelectorAll(selector));
    for (const el of records.keys()) if (!current.has(el)) retire(el);
    for (const el of current) update(el);
    mo.flush();
    /*drag{*/resolveDrags();
    /*}else{*//*}drag*/  }
  function changed(mutations) {
    if (closed) return;
    const removed = new Set(), touched = new Set();
    for (const mutation of mutations) {
      /*surface{*/if (mutation.attributeName === 'style') {
        mo.restyle(mutation.target);
        /*drag{*/styled(mutation.target);
        /*}else{*//*}drag*/continue;
      }
      /*}else{*//*}surface*/if (mutation.type === 'attributes') {
        if (records.has(mutation.target) || mutation.target.matches(selector)) touched.add(mutation.target);
        /*photo{*/if (mutation.attributeName === 'id' || mutation.attributeName === 'data-k') {
          for (const el of mutation.target.querySelectorAll('[data-transformdragfor]')) touched.add(el);
        }/*}else{*//*}photo*/
      } else {
        for (const node of mutation.removedNodes) if (node.nodeType === 1) removed.add(node);
        for (const node of mutation.addedNodes) {
          if (node.nodeType !== 1) continue;
          if (node.matches(selector)) touched.add(node);
          for (const el of node.querySelectorAll(selector)) touched.add(el);
        }
      }
    }
    // A registered element can lose its gesture attribute in the same batch that removes its parent.
    if (removed.size) for (const el of records.keys()) if (!root.contains(el)) retire(el);
    for (const el of touched) if (root.contains(el)) update(el);
    if (touched.size) mo.flush();
    /*drag{*/function moved(el) {
      for (; el; el = el.parentElement) if (removed.has(el)) return true;
      return false;
    }
    if (touched.size || removed.size && [...drags.keys(), ...scopes.keys()].some(moved)) resolveDrags();
    /*}else{*//*}drag*/}
  const observer = typeof MutationObserver === 'function' && root?.nodeType ? new MutationObserver(changed) : null;
  observer?.observe(root, {subtree:true, childList:true, attributes:true, attributeFilter:[/*surface{*/'style',/*}else{*//*}surface*//*order{*/'data-reorderfor',/*}else{*//*}order*/'data-exact-gesture','data-k' /*photo{*/, 'data-transformdragfor', 'id' /*}else{*//*}photo*/]});
  sync();
  return {engine:mo, sync, close() {
    if (closed) return;
    closed = true;
    observer?.disconnect();
    /*drag{*/cancelAnimationFrame(frame);
    /*}else{*//*}drag*/    /*order{*/order?.();/*}else{*//*}order*/
    for (const el of records.keys()) retire(el);
    mo.close();
  }};
}

import {bindReorder} from './motion-reorder.js';
