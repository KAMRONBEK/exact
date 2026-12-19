// The host's marks.js loads Observe after startup. It sends journal events
// as OTLP/JSON with expo-observe's retry rules.
// On page hide it flushes with fetch(keepalive), limiting each signal's JSON length
// to 60 * 1024 UTF-16 code units. The browser's shared byte limit may still reject
// a request; those rows stay queued for retry.

const SCHEMA_URL = 'https://opentelemetry.io/schemas/1.27.0';
const NAMES = {
  'appStartup/timeToInteractive': 'expo.app_startup.tti', 'appStartup/timeToFirstRender': 'expo.app_startup.ttr',
  'appStartup/coldLaunchTime': 'expo.app_startup.cold_launch_time', 'appStartup/warmLaunchTime': 'expo.app_startup.warm_launch_time',
  'updates/updateDownloadTime': 'expo.updates.download_time',
  'navigation/cold_ttr': 'expo.navigation.cold_ttr', 'navigation/warm_ttr': 'expo.navigation.warm_ttr', 'navigation/tti': 'expo.navigation.tti',
};
const SEVERITY = { trace: 1, debug: 5, info: 9, warn: 13, error: 17, fatal: 21 };
const KEEPALIVE_BUDGET = 60 * 1024, CHUNK = 200, MAX_ROWS = 2000;

const uuid = () => crypto.randomUUID();
const stringAttr = (key, v) => ({ key, value: { stringValue: v } });

/** Same as expo's `EASClientID.deterministicUniformValue`: a stable value in [0, 1) per install. */
export function uniform(id) {
  const hex = id.replace(/-/g, '');
  let z = BigInt('0x' + hex.slice(0, 16)) ^ BigInt('0x' + hex.slice(16, 32));
  const m = (1n << 64n) - 1n;
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & m;
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & m;
  z = z ^ (z >> 31n);
  return Number(z >> 11n) / 2 ** 53;
}

function anyValue(v) {
  if (typeof v === 'boolean') return { boolValue: v };
  if (typeof v === 'number') return Number.isFinite(v) ? (Number.isInteger(v) ? { intValue: v } : { doubleValue: v }) : null;
  if (typeof v === 'string') return { stringValue: v };
  if (Array.isArray(v)) { const a = v.map(anyValue); return a.every(Boolean) ? { arrayValue: { values: a } } : null; }
  if (v && typeof v === 'object') {
    const values = [];
    for (const k of Object.keys(v).sort()) { const m = anyValue(v[k]); if (!m) return null; values.push({ key: k, value: m }); }
    return { kvlistValue: { values } };
  }
  return null;
}

/** Observe's custom-event validation, copied from expo-app-metrics (`LogEvents`). */
function rulesName(raw) { const n = String(raw ?? '').trim(); return n && !n.startsWith('expo.') && n.length <= 256 ? n : null; }
const truncate = (s, max) => (s.length <= max ? s : s.slice(0, max - 1) + '…');
/** Observe's feedback checks, from expo-observe's `reportFeedback.ts`. */
function rulesFeedback(e) {
  const id = typeof e.id === 'string' ? e.id : '';
  const message = typeof e.message === 'string' && e.message.trim() ? e.message : undefined;
  let rating;
  if (typeof e.rating === 'number') {
    const value = e.rating, min = e.min ?? 0, max = e.max ?? 10;
    if (![value, min, max].every(Number.isSafeInteger) || min < 0 || min >= max || max > 10 || value < min || value > max) {
      console.warn('observe: dropped feedback with a rating outside its scale');
      return null;
    }
    rating = { value, min, max };
  }
  if (!id.trim() || (message === undefined && !rating)) {
    console.warn('observe: dropped feedback with no id, or with neither message nor rating');
    return null;
  }
  return { id, message, rating };
}
function rulesAttributes(raw) {
  const kept = {}; let dropped = 0;
  for (const key of Object.keys(raw ?? {}).sort()) {
    const k = key.trim();
    if (!k || (k.startsWith('expo.') && k.length > 5) || k === 'session.id' || k === 'event.name' || Object.keys(kept).length >= 128) { dropped++; continue; }
    kept[k] = raw[key];
  }
  return { kept, dropped };
}

/** `stored` without one row equal to each of `sent`, matched from the front. */
function without(stored, sent) {
  const left = new Map();
  for (const row of sent) { const k = JSON.stringify(row); left.set(k, (left.get(k) ?? 0) + 1); }
  return stored.filter(row => {
    const k = JSON.stringify(row), n = left.get(k);
    if (!n) return true;
    left.set(k, n - 1);
    return false;
  });
}

// A waiting renderer can still see stale localStorage when it gets the send lock.
// Commit the removal in IndexedDB before releasing the lock. No transaction
// spans a fetch, so other tabs can append while the request is in flight.
function queueStore(key) {
  const local = () => {
    const empty = { sessions: {}, metrics: [], logs: [] };
    try { return JSON.parse(localStorage.getItem(key)) ?? empty; } catch { return empty; }
  };
  const fallback = async change => {
    if (!change) return local();
    const edit = () => {
      const q = local();
      change(q);
      localStorage.setItem(key, JSON.stringify(q));
      return q;
    };
    return navigator.locks ? navigator.locks.request(`${key}:edit`, edit) : edit();
  };
  if (typeof indexedDB === 'undefined') return fallback;
  const opening = new Promise((resolve, reject) => {
    const request = indexedDB.open('exact-observe', 1);
    request.onupgradeneeded = () => request.result.createObjectStore('queues');
    request.onsuccess = () => {
      const db = request.result;
      db.onversionchange = () => db.close();
      resolve(db);
    };
    request.onerror = () => reject(request.error);
  }).catch(() => null);
  return async change => {
    const db = await opening;
    if (!db) return fallback(change);
    return new Promise((resolve, reject) => {
      const tx = db.transaction('queues', change ? 'readwrite' : 'readonly');
      const store = tx.objectStore('queues'), read = store.get(key);
      let q;
      read.onsuccess = () => {
        q = read.result === undefined ? local() : JSON.parse(read.result);
        if (change) {
          change(q);
          store.put(JSON.stringify(q), key);
        }
      };
      tx.onabort = () => reject(tx.error);
      tx.oncomplete = () => {
        // The first commit takes over any rows left by an earlier release.
        resolve(q);
        if (change && read.result === undefined) localStorage.removeItem(key);
      };
    });
  };
}

export function start(config, { boot = 0 } = {}) {
  const key = `exact-observe:${config['app.CFBundleIdentifier'] ?? location.host}`;
  const clientId = localStorage.getItem('expo.eas-client-id') ?? uuid();
  localStorage.setItem('expo.eas-client-id', clientId);
  const session = uuid();
  const meta = {
    osName: navigator.userAgentData?.platform ?? navigator.platform, language: navigator.language, clientVersion: '0.1.0',
    appIdentifier: config['app.CFBundleIdentifier'], appName: config['app.CFBundleName'], appVersion: config['app.CFBundleShortVersionString'],
    environment: config.environment ?? (config['fact.development'] ? 'development' : 'production'),
  };
  const queue = queueStore(key);
  // Another tab can prune this session's metadata while it has no queued rows.
  const update = change => queue(q => {
    q.sessions[session] = meta;
    change(q);
    q.metrics = q.metrics.slice(-MAX_ROWS); q.logs = q.logs.slice(-MAX_ROWS);
    const live = new Set([session, ...q.metrics.map(r => r.session), ...q.logs.map(r => r.session)]);
    for (const id of Object.keys(q.sessions)) {
      if (!live.has(id)) { delete q.sessions[id]; }
    }
  });
  const storageError = () => console.warn('observe: could not save the event queue');
  update(() => {}).catch(storageError);
  let globals = {}, gate = { after: 0, failures: 0 }, sending = false, timer = null, launchRoute = null, navigated = false;
  const params = extra => ({ ...globals, ...extra });
  const redact = config.redact === true;
  function enqueue(signal, row) {
    if (redact) row.redaction = 1;
    update(q => q[signal].push(row)).catch(storageError);
    schedule();
  }
  function metric(category, name, value, wall, route, p) {
    if (redact && (!NAMES[`${category}/${name}`] || !Number.isFinite(value))) return;
    enqueue('metrics', { session, time: wall / 1000, category, name, value, route, params: JSON.stringify(p) });
  }
  function log(severity, name, body, attributes, dropped, wall) {
    enqueue('logs', { session, time: wall / 1000, severity, name, body: redact ? undefined : body, attributes, dropped });
  }
  function navigation(e, launch) {
    const route = redact && (e.notfound || !e.route) ? '(not found)' : e.route;
    const p = params({ isAppLaunch: launch, routeParams: redact ? {} : e.routeParams ?? {}, url: redact ? undefined : e.url });
    if (launch) p['exact.nav.anchor'] = 'activation';
    else if (redact) {
      if (['input', 'program'].includes(e['exact.nav.cause'])) p['exact.nav.cause'] = e['exact.nav.cause'];
      if (e['exact.present.method'] === 'raf') p['exact.present.method'] = 'raf';
    } else for (const k of Object.keys(e)) if (k.startsWith('exact.')) p[k] = e[k];
    return { route, p };
  }

  // When a startup metric ended, in ms: the event's wall less the time from its end mark to
  // `reported`, the mark at which the host recorded the event (service.rs `startup_time`).
  const STARTUP_END = { coldLaunchTime: 'didFinishLaunching', warmLaunchTime: 'didFinishLaunching', timeToFirstRender: 'present', timeToInteractive: 'interactive' };
  const startupTime = (m, name, wall) => m[STARTUP_END[name]] !== undefined && m.reported !== undefined ? wall - Math.max(0, m.reported - m[STARTUP_END[name]]) : wall;
  function startup(e) {
    const m = e.marks ?? {}, from = m.activation ?? 0;
    const method = e.presentMethod ?? 'raf';
    const common = { 'exact.present.method': !redact || ['raf', 'raf_served', 'paint', 'served_fcp', 'element'].includes(method) ? method : undefined, 'exact.since_process_start.ttr': m.present !== undefined ? (m.present - from) / 1000 : undefined };
    for (const [name, value] of Object.entries(e.metrics ?? {})) {
      const p = params(common);
      if (name === 'timeToInteractive') {
        if (!redact || ['settled', 'declared', 'failed'].includes(e.tti)) p['exact.tti.reason'] = e.tti;
        if (!redact && e.trace?.length) p['exact.tti.trace'] = e.trace.join(' → ');
        Object.assign(p, device());
      }
      metric('appStartup', name, value, startupTime(m, name, e.wall), undefined, p);
    }
    if (launchRoute && m.present !== undefined) {
      const { route, p } = navigation(launchRoute, true);
      metric('navigation', 'cold_ttr', (m.present - from) / 1000, e.wall, route, p);
      if (m.interactive !== undefined && e.metrics?.timeToInteractive !== undefined && !navigated) metric('navigation', 'tti', (m.interactive - from) / 1000, e.wall, route, p);
    }
  }
  function device() {
    const c = navigator.connection;
    const d = { 'expo.network.connected': navigator.onLine, 'expo.network.type': !navigator.onLine ? 'none' : c?.type && c.type !== 'unknown' ? c.type : 'unknown' };
    if (c?.effectiveType) d['exact.network.effectiveType'] = c.effectiveType;
    return d;
  }

  const resource = meta => {
    const a = [['os.type', 'browser'], ['os.name', meta.osName], ['browser.language', meta.language], ['telemetry.sdk.name', 'exact-observe'],
      ['telemetry.sdk.version', meta.clientVersion], ['telemetry.sdk.language', 'javascript'], ['expo.eas_client.id', clientId],
      ['service.name', meta.appIdentifier], ['service.version', meta.appVersion], ['expo.app.name', meta.appName], ['expo.environment', meta.environment]];
    return { attributes: a.filter(([, v]) => v != null).map(([k, v]) => stringAttr(k, String(v))) };
  };
  /** `{outer: [{resource, inner: [{scope, list: items}], schemaUrl}]}`, one resource per session. */
  const envelope = (sessions, by, outer, inner, list) => ({ [outer]: Object.keys(by).filter(s => sessions[s]).map(s => ({
    resource: resource(sessions[s]), [inner]: [{ scope: { name: 'expo-observe', version: sessions[s].clientVersion ?? '0' }, [list]: by[s] }], schemaUrl: SCHEMA_URL })) });
  // A JSON number, as expo-observe sends it.
  const nanos = s => Math.round(s * 1000) * 1e6;
  function metricsBody(rows, sessions) {
    const by = {};
    for (const r of rows) {
      const attrs = [stringAttr('session.id', r.session)];
      if (r.route) attrs.push(stringAttr('expo.route_name', r.route));
      if (r.params && r.params !== '{}') attrs.push(stringAttr('expo.custom_params', r.params));
      (by[r.session] ??= []).push({ unit: 's', name: NAMES[`${r.category}/${r.name}`] ?? `expo.unknown.${r.name}`, gauge: { dataPoints: [{ timeUnixNano: nanos(r.time), asDouble: r.value, attributes: attrs }] } });
    }
    return envelope(sessions, by, 'resourceMetrics', 'scopeMetrics', 'metrics');
  }
  function logsBody(rows, sessions) {
    const by = {};
    for (const r of rows) {
      const attrs = [stringAttr('session.id', r.session), stringAttr('event.name', r.name)];
      let dropped = r.dropped ?? 0;
      for (const k of Object.keys(r.attributes ?? {}).sort()) { const v = anyValue(r.attributes[k]); if (v) attrs.push({ key: k, value: v }); else dropped++; }
      const rec = { timeUnixNano: nanos(r.time), observedTimeUnixNano: nanos(r.time), severityNumber: SEVERITY[r.severity] ?? 9, severityText: r.severity.toUpperCase(), body: r.redaction === 1 ? undefined : { stringValue: r.body ?? '' }, attributes: attrs };
      if (dropped) rec.droppedAttributesCount = dropped;
      (by[r.session] ??= []).push(rec);
    }
    return envelope(sessions, by, 'resourceLogs', 'scopeLogs', 'logRecords');
  }

  function error(e) {
    let type = e.type ?? 'Error', source = e.source ?? 'reportedByUser';
    if (redact) {
      if (!['TypeError', 'RangeError', 'ReferenceError', 'SyntaxError', 'URIError', 'EvalError', 'AggregateError',
        'UnhandledRejection', 'ContractError', 'AbortError'].includes(type)) type = 'Error';
      if (source !== 'global') source = 'reportedByUser';
    }
    log('error', 'js.exception', undefined, { 'expo.error.source': source, 'expo.error.is_fatal': false,
      'exception.type': type, 'exception.message': redact ? type : e.message ?? '',
      ...(!redact && e.stack ? { 'exception.stacktrace': e.stack } : {}) }, 0, e.wall);
  }

  const inSample = () => uniform(clientId) < Math.min(Math.max(config.sampleRate ?? 1, 0), 1);
  const mayDispatch = () => (config.dispatchingEnabled ?? true) && (!config['fact.development'] || config.dispatchInDebug === true);
  const backoff = n => Math.min(60 * 2 ** (n - 1), 900) * Math.random();
  const retryAfter = h => { if (!h) return null; const s = Number(h); const clamp = x => Math.min(Math.max(x, 60), 900); if (Number.isFinite(s)) return clamp(s); const d = Date.parse(h); return Number.isNaN(d) ? null : clamp((d - Date.now()) / 1000); };

  /** Sends one signal's rows chunk by chunk, as expo-observe's `DispatchLoop.swift` does.
   * With `keepalive`, it also stops at the per-signal JSON-length budget. */
  async function send(q, signal, url, keepalive, only) {
    if (Date.now() < gate.after) return q;
    let limit = CHUNK, budget = KEEPALIVE_BUDGET;
    for (;;) {
      // With `only`, just the rows of that name: another tab may add others during a fetch.
      const rows = (only ? q[signal].filter(r => r.name === only) : q[signal]).slice(0, limit);
      if (!rows.length) return q;
      // Earlier writers mixed automatic fields with custom attributes. Their origin is lost.
      const out = redact ? rows.filter(r => r.redaction === 1) : rows;
      if (!out.length) {
        q = await update(stored => { stored[signal] = without(stored[signal], rows); });
        continue;
      }
      const body = JSON.stringify(signal === 'metrics' ? metricsBody(out, q.sessions) : logsBody(out, q.sessions));
      if (keepalive && body.length > budget) {
        if (rows.length > 1) { limit = rows.length >> 1; continue; }
        return q; // Keep a row over the JSON-length budget for a normal fetch
      }
      let status = null, retry = null;
      try {
        // Even a tab with default settings can drain a protected tab's rows.
        const privacy = redact || out.some(r => r.redaction === 1) ? { referrerPolicy: 'no-referrer', credentials: 'omit' } : {};
        const r = await fetch(url, { method: 'POST', body, keepalive, ...privacy, headers: { 'Content-Type': 'application/json', 'Expo-AppMetrics-Skip': '1' } });
        status = r.status; retry = r.headers.get('Retry-After');
      } catch {}
      if (keepalive) budget -= body.length;
      if (globalThis.EXACT_OBSERVE_LOG) console.log(`observe: ${signal} ${rows.length} rows → ${status ?? 'transport error'}`);
      if (status === 413 && rows.length > 1) { gate.failures = 0; limit = rows.length >> 1; continue; }
      if (status !== null && ![429, 502, 503, 504].includes(status)) {
        gate.failures = 0;
        // Remove only this request's rows: this tab or another may have added rows, and
        // the capacity trim dropped old ones, during the fetch.
        q = await update(stored => { stored[signal] = without(stored[signal], rows); });
        limit = CHUNK;
        continue;
      }
      gate.failures++; gate.after = Date.now() + 1000 * (retryAfter(retry) ?? backoff(gate.failures));
      return q;
    }
  }
  async function drain(keepalive) {
    let q = await queue();
    if (!q.metrics.length && !q.logs.length) return;
    if (!mayDispatch() || !config.projectId) { await update(q => { q.metrics = []; q.logs = []; }); return; }
    // Out of the sample only feedback is sent, as expo-observe sends it.
    const only = inSample() ? undefined : 'expo.feedback';
    if (only) q = await update(q => { q.metrics = []; q.logs = q.logs.filter(r => r.name === only); });
    const base = String(config.endpoint ?? 'https://o.expo.dev').replace(/\/+$/, '');
    q = await send(q, 'metrics', `${base}/${config.projectId}/v1/metrics`, keepalive, only);
    q = await send(q, 'logs', `${base}/${config.projectId}/v1/logs`, keepalive, only);
    return q.metrics.length > 0 || q.logs.length > 0;
  }
  // Without Web Locks (a page that is not a secure context) each tab sends alone, and a
  // row two tabs read before either removes it is sent twice.
  const exclusive = work => navigator.locks ? navigator.locks.request(key, work) : work();
  async function dispatch(keepalive = false) {
    if (sending) return;
    if (Date.now() < gate.after) { schedule(gate.after - Date.now()); return; }
    sending = true;
    try {
      const pending = await exclusive(() => drain(keepalive));
      if (pending) schedule(Math.max(0, gate.after - Date.now()));
    } catch {
      console.warn('observe: could not flush the event queue');
      schedule();
    } finally {
      sending = false;
    }
  }
  function schedule(delay = 5000) { if (timer === null) timer = setTimeout(() => { timer = null; return dispatch(); }, delay); }
  schedule();

  return {
    event(e) {
      switch (e.kind) {
        case 'startup': startup(e); break;
        case 'navigation.launch': launchRoute = e; break;
        case 'navigation': {
          navigated = true;
          const { route, p } = navigation(e, false);
          metric('navigation', e.name, e.value, e.wall, route, p);
          break;
        }
        case 'app.attributes': globals = rulesAttributes(e.attributes).kept; break;
        case 'app.event': {
          const name = rulesName(e.name); if (!name) break;
          const a = rulesAttributes(e.attributes);
          const attrs = { ...globals, ...a.kept };
          if (!redact && e.displayName?.trim()) attrs['expo.log.display_name'] = truncate(e.displayName.trim(), 128);
          log(SEVERITY[e.severity] ? e.severity : 'info', name, e.body == null ? undefined : truncate(String(e.body), 4096), attrs, a.dropped, e.wall);
          break;
        }
        case 'app.feedback': {
          const f = rulesFeedback(e); if (!f || (redact && !f.rating)) break;
          const a = rulesAttributes(e.attributes);
          const attrs = { ...globals, ...a.kept, 'expo.feedback.id': f.id };
          if (f.rating) Object.assign(attrs, { 'expo.feedback.rating': f.rating.value, 'expo.feedback.scale.min': f.rating.min, 'expo.feedback.scale.max': f.rating.max });
          log('info', 'expo.feedback', f.message === undefined ? undefined : truncate(f.message, 4096), attrs, a.dropped, e.wall);
          break;
        }
        case 'app.error': error(e); break;
      }
    },
    background() { return dispatch(true); },
  };
}
