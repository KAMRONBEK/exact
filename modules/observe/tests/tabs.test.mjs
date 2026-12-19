// Observe's web service in two tabs of one Chromium profile.
// `bun test ./modules/observe/tests/tabs.test.mjs`; it skips when the pinned Chromium is missing.
import { afterAll, expect, test as always } from 'bun:test';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { browserMissing } from '../../../scripts/agent-playwright.mjs';
import { need } from '../../../scripts/coverage.mjs';

const service = readFileSync(join(import.meta.dir, '../web/service.js'), 'utf8');
const KEY = 'exact-observe:com.example.tabs';

function installReader(key) {
  // Wait for the writer's commit before inspecting the queue from either tab.
  const put = IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put = function (value, id) {
    if (id === key) this.transaction.addEventListener('complete', () => { window.committed = JSON.parse(value); });
    return put.apply(this, arguments);
  };
  const local = () => JSON.parse(localStorage.getItem(key));
  window.saved = () => window.committed ?? local();
  window.queue = () => new Promise((resolve, reject) => {
    const previous = !window.committed && local();
    if (previous) return resolve(previous);
    const open = indexedDB.open('exact-observe');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const db = open.result;
      const read = db.transaction('queues').objectStore('queues').get(key);
      read.onsuccess = () => resolve(read.result && JSON.parse(read.result));
      read.onerror = () => reject(read.error);
      db.close();
    };
  });
  window.queued = async () => (await queue()).logs.map(r => r.name);
  // Only explicit background flushes can send.
  const timer = window.setTimeout;
  window.setTimeout = (f, ms, ...args) => ms === 5000 ? 0 : timer(f, ms, ...args);
}

const page = `<!doctype html><meta charset="utf-8"><script type="module">
  import { start } from './service.js';
  window.observe = start({ projectId: 'p', endpoint: location.origin + '/collect', 'app.CFBundleIdentifier': 'com.example.tabs' });
</script>`;

const test = need('chrome', await browserMissing('chromium'));
let browser;
afterAll(() => browser?.close());

async function append(tab, name) {
  await tab.evaluate(name => observe.event({ kind: 'app.event', name, attributes: {}, wall: Date.now() }), name);
  await tab.waitForFunction(name => saved()?.logs.some(r => r.name === name), name);
}

test('two tabs add to one stored queue and send each row once', async () => {
  const posts = [];
  let hold;
  const server = createServer((req, res) => {
    if (req.method === 'POST') {
      let body = '';
      req.on('data', c => { body += c; });
      req.on('end', () => {
        if (req.url.endsWith('/v1/logs')) {
          const records = JSON.parse(body).resourceLogs.flatMap(r => r.scopeLogs.flatMap(s => s.logRecords));
          posts.push(records.map(l => l.attributes.find(a => a.key === 'event.name').value.stringValue).sort());
          if (hold) {
            hold(res);
            hold = null;
            return;
          }
        }
        res.writeHead(200).end();
      });
      return;
    }
    if (req.url === '/service.js') { res.writeHead(200, { 'content-type': 'text/javascript' }).end(service); return; }
    res.writeHead(200, { 'content-type': 'text/html' }).end(page);
  });
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  try {
    browser = await suiteBrowser('chromium');
    const context = await browser.newContext();
    await context.addInitScript(installReader, KEY);
    const open = async () => {
      const p = await context.newPage();
      await p.goto(`http://127.0.0.1:${server.address().port}/`);
      return p;
    };
    const one = await open();
    await append(one, 'first');
    const two = await open();
    await append(two, 'second');
    await append(one, 'third');
    expect(await two.evaluate(() => queued())).toEqual(['first', 'second', 'third']);

    const startSend = async () => {
      const received = new Promise(resolve => { hold = resolve; });
      await one.evaluate(() => { window.sent = observe.background(); });
      return received;
    };
    const startWaiter = async () => {
      const waiting = await two.evaluate(async key => {
        window.sent = observe.background();
        return (await navigator.locks.query()).pending.some(l => l.name === key);
      }, KEY);
      expect(waiting).toBe(true);
    };
    const first = await startSend();
    // Chrome can grant the send lock before the waiting renderer sees the removal.
    // Keep its old localStorage snapshot through the first decision to fetch.
    await two.evaluate(async key => {
      const snapshot = JSON.stringify(await queue());
      const get = Storage.prototype.getItem, send = window.fetch;
      Storage.prototype.getItem = function (k) { return k === key ? snapshot : get.call(this, k); };
      window.restore = () => { Storage.prototype.getItem = get; window.fetch = send; };
      window.fetch = (...args) => { restore(); return send(...args); };
    }, KEY);
    await startWaiter();
    first.writeHead(200).end();
    await Promise.all([one, two].map(p => p.evaluate(() => sent)));
    await two.evaluate(() => restore());
    expect(posts).toEqual([['first', 'second', 'third']]);
    for (const p of [one, two]) expect(await p.evaluate(() => queued())).toEqual([]);

    // The next sender closes with a request outstanding. Its waiter must recover
    // both the unacknowledged row and a row added during that request.
    await append(one, 'fourth');
    const interrupted = await startSend();
    await append(two, 'fifth');
    expect(await two.evaluate(() => queued())).toEqual(['fourth', 'fifth']);
    await startWaiter();
    await one.close();
    interrupted.writeHead(503).end();
    await two.evaluate(() => sent);
    expect(posts.slice(1)).toEqual([['fourth'], ['fifth', 'fourth']]);
    expect(await two.evaluate(() => queued())).toEqual([]);
  } finally {
    await browser?.close();
    server.close();
  }
}, 30_000);

test('two tabs keep pending rows from localStorage alongside concurrent appends', async () => {
  const origin = 'https://fixture.invalid';
  const value = JSON.stringify({
    sessions: { old: { appIdentifier: 'com.example.tabs' } }, metrics: [],
    logs: [{ session: 'old', time: 1, severity: 'info', name: 'pending' }],
  });
  browser = await suiteBrowser();
  const context = await browser.newContext({ storageState: {
    cookies: [], origins: [{ origin, localStorage: [{ name: KEY, value }] }],
  } });
  try {
    await context.addInitScript(installReader, KEY);
    await context.route('**/*', route => route.request().url().endsWith('/service.js')
      ? route.fulfill({ contentType: 'text/javascript', body: service })
      : route.fulfill({ contentType: 'text/html', body: page }));
    const tabs = await Promise.all(['first', 'second'].map(async name => {
      const tab = await context.newPage();
      await tab.goto(origin);
      await append(tab, name);
      return tab;
    }));
    const stored = await tabs[0].evaluate(() => queue());
    expect(stored.logs.map(r => r.name).sort()).toEqual(['first', 'pending', 'second']);
    expect(stored.sessions.old.appIdentifier).toBe('com.example.tabs');
    await tabs[0].waitForFunction(key => localStorage.getItem(key) === null, KEY);
  } finally {
    await context.close();
  }
}, 30_000);

// The localStorage fallback still serializes edits when IndexedDB is unavailable.
always('appends and removals take the edit lock without IndexedDB', async () => {
  const run = new Function('localStorage', 'navigator', 'fetch', 'setTimeout', 'indexedDB',
    `${service.replace(/^export /gm, '')}; return start;`);
  const shared = new Map(), copies = [], held = new Map(), posted = [];
  const sync = () => { for (const copy of copies) { copy.clear(); for (const [k, v] of shared) copy.set(k, v); } };
  const locks = {
    async request(name, work) {
      while (held.has(name)) await held.get(name);
      let release;
      held.set(name, new Promise(r => { release = r; }));
      sync();
      try { return await work(); } finally { held.delete(name); release(); }
    },
  };
  // The first request waits for `reply` and is accepted; a later one is refused, so its rows stay queued.
  const received = Promise.withResolvers();
  let reply = null;
  const fetch = async (_url, init) => {
    if (reply) return new Response(null, { status: 503 });
    for (const r of JSON.parse(init.body).resourceLogs) for (const s of r.scopeLogs) for (const l of s.logRecords) posted.push(l.body.stringValue);
    received.resolve();
    return new Promise(resolve => { reply = () => resolve(new Response(null, { status: 200 })); });
  };
  const tab = () => {
    const copy = new Map(shared);
    copies.push(copy);
    const storage = { getItem: k => copy.get(k) ?? null, setItem: (k, v) => { copy.set(k, String(v)); shared.set(k, String(v)); } };
    const service = run(storage, { platform: 'MacIntel', language: 'en-US', locks }, fetch, () => 0)(
      { projectId: 'p', endpoint: 'https://example.com', 'app.CFBundleIdentifier': 'com.example.tabs' });
    return { service, log: body => service.event({ kind: 'app.event', name: 'e', body, attributes: {}, wall: 0 }) };
  };
  const settle = () => locks.request(`${KEY}:edit`, () => {});
  const stored = () => JSON.parse(shared.get(KEY)).logs.map(r => r.body);
  const one = tab(), two = tab();
  await settle();
  // Appended in the same moment, before either tab's copy has the other's save.
  one.log('a');
  two.log('b');
  await settle();
  expect(stored()).toEqual(['a', 'b']);
  // One tab sends; the other appends as the send's removal is saved.
  const sending = one.service.background();
  await received.promise;
  reply();
  two.log('c');
  await sending;
  await settle();
  expect(stored()).toEqual(['c']);
  expect(posted).toEqual(['a', 'b']);
});

test('redaction protects the shared queue and requests whichever tab sends first', async () => {
  const fixture = await Bun.file(join(import.meta.dir, 'wire.json')).json();
  const scripts = {
    '/service.js': service,
    '/marks.js': readFileSync(join(import.meta.dir, '../../../host/web-js/marks.js'), 'utf8'),
    '/held.js': readFileSync(join(import.meta.dir, '../../../host/web-js/held.js'), 'utf8'),
    '/rt.js': `export const inflight = {n: 0}, Resources = [], clock = {timers: []}, After = [], Hosts = {}, Adopted = false;
      export const Routes = [{pattern: '/entry/:id'}, {notfound: true}];
      export const routeAt = url => url.includes('/old') ? 1 : 0, pageHistory = () => null, busy = () => [];`,
    '/writer.js': `import { start as create } from './service.js';
      export const start = config => window.writer = create(config);`,
  };
  browser = await suiteBrowser();
  for (const redact of [false, true]) {
    const context = await browser.newContext();
    await context.addInitScript(installReader, KEY);
    const requests = [];
    await context.addCookies([{ url: 'https://fixture.invalid', name: 'record', value: 'q-42' }]);
    await context.route('**/*', async route => {
      const req = route.request(), path = new URL(req.url()).pathname;
      if (req.method() === 'POST') {
        requests.push({ url: req.url(), headers: await req.allHeaders(), body: req.postDataJSON() });
        return route.fulfill({ status: 200, body: '' });
      }
      return scripts[path] ? route.fulfill({ contentType: 'text/javascript', body: scripts[path] })
        : route.fulfill({ contentType: 'text/html', body: '<div id="exact-root">Ready</div>' });
    });
    const open = async () => {
      const tab = await context.newPage();
      await tab.goto('https://fixture.invalid/entry/e-123/old?q=q-42');
      await tab.evaluate(() => {
        window.config = { projectId: 'p', endpoint: location.origin, 'app.CFBundleIdentifier': 'com.example.tabs' };
      });
      return tab;
    };
    const writer = await open(), other = await open();
    await other.evaluate(async () => { window.reader = (await import('/service.js')).start(config); });
    await writer.evaluate(async () => {
      (await import('/marks.js')).install([{ name: 'observe', url: '/writer.js', config: { ...config, redact: true } }]).mounted();
    });
    await writer.waitForFunction(() => window.writer && saved()?.metrics.length >= 4);
    await writer.evaluate(events => {
      for (const e of events) writer.event({ ...e, wall: Date.now() });
      Promise.reject(Object.assign(new Error('e-789'), { name: 'EXC_872', stack: 'raw-stack row-c15 row-i25 row-b72' }));
    }, fixture.redaction);
    await writer.waitForFunction(() => saved().logs.filter(r => r.name === 'js.exception').length === 3);
    const stored = await other.evaluate(() => queue());
    if (redact) {
      await other.evaluate(() => {
        reader.event({ kind: 'app.error', message: 'legacy', stack: 'raw-stack', wall: Date.now() });
        reader.event({ kind: 'navigation', name: 'tti', value: 1, route: '/legacy', wall: Date.now() });
      });
      await other.waitForFunction(() => saved()?.metrics.some(r => r.route === '/legacy'));
    }
    for (const tab of redact ? [writer, other] : [other, writer]) {
      await tab.evaluate(() => (window.writer ?? window.reader).background());
      const q = await (tab === writer ? other : writer).evaluate(() => queue());
      expect([q.metrics, q.logs]).toEqual([[], []]);
    }
    await context.close();
    expect(requests).toHaveLength(2);
    for (const data of [stored, ...requests]) {
      const text = JSON.stringify(data);
      expect(fixture.markers.filter(m => text.includes(m))).toEqual([]);
      expect(text).not.toMatch(/SIG31|messageOnly|legacy|raw-stack/);
    }
    for (const r of requests) expect(r.headers.referer).toBeUndefined();
    const records = requests[1].body.resourceLogs.flatMap(r => r.scopeLogs[0].logRecords);
    expect(records).toHaveLength(5);
    expect([...stored.logs, ...records].every(r => !('body' in r))).toBe(true);
    for (const text of [JSON.stringify(stored), JSON.stringify(requests)]) {
      for (const kept of ['/entry/:id', '(not found)', 'chosen', 'gold', 'rated', 'expo.feedback.rating']) expect(text).toContain(kept);
    }
  }
}, 30_000);
