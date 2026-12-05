// A development page's storage is its app's own (LLP 1116.004 D8): every app
// the dev server serves shares its origin, and bake-off contacts read an
// earlier round's contacts.json, written under the same default app id. A
// development build writes the app directory's digest into the host files
// that name a store (scripts/agent-launch.mjs `developmentStore`): its files,
// databases and kept keys (storage-environment.js `storageKey`), its persisted
// state (persist.js) and its durable store (rt.js `Store`). A release uses
// the resolved app ID for persisted state, scheme, and locale.
import { afterAll, test, expect } from 'bun:test';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { parseSync, Visitor } from 'rolldown/utils';
import { appDigest, developmentStore, suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { drivable } from '../../../scripts/coverage.mjs';
import { developmentStatePrefix, releaseStatePrefix } from '../../web-js/glue.mjs';
import { runtimeSource, standIns } from './stand-ins.mjs';
import { fileURLToPath } from 'node:url';

const web = fileURLToPath(new URL('../', import.meta.url));
const REAL = ['rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js', 'strings.js', 'held.js', 'font-family.js', 'observers.js', 'grid.js', 'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js', 'shape.js', 'persist.js', 'store.js'];
const root = mkdtempSync(resolve(tmpdir(), 'exact-js-storage-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
/** The development runtime for the app at `appDir`, or the unbound source when it is null. */
function runtime(name, appDir) {
  const dir = resolve(root, name), ship = code => appDir ? developmentStore(code, appDir) : code;
  mkdirSync(dir);
  for (const [file, source] of standIns(REAL)) writeFileSync(resolve(dir, file), source);
  for (const f of REAL) writeFileSync(resolve(dir, f), ship(runtimeSource(f)));
  writeFileSync(resolve(dir, 'storage-environment.js'), ship(readFileSync(resolve(web, 'storage-environment.js'), 'utf8')));
  return dir;
}
// One origin's `localStorage`, which every app the dev server serves shares.
const kept = new Map();
globalThis.localStorage = {
  get length() { return kept.size; }, key: i => [...kept.keys()][i] ?? null,
  getItem: k => kept.has(k) ? kept.get(k) : null, setItem: (k, v) => { kept.set(k, String(v)); }, removeItem: k => { kept.delete(k); },
};
const one = '/rounds/r5/apps/contacts', two = '/rounds/r6/apps/contacts';

test('a development build keys its files, databases and kept keys by its app directory; a release by the id alone', async () => {
  const dev = await import(resolve(runtime('key-one', one), 'storage-environment.js'));
  const other = await import(resolve(runtime('key-two', two), 'storage-environment.js'));
  const release = await import(resolve(runtime('key-release', null), 'storage-environment.js'));
  const id = 'com.example.contacts-exact2', d = appDigest(one);
  expect(dev.storageKey(id, 'http://127.0.0.1:8765/')).toBe(`${id}@${d}`);
  expect(dev.storageKey(id, 'http://127.0.0.1:1/?agent=1&storage=s1')).toBe(`${id}@${d}/agent/s1`);
  expect(dev.storageKey(id, 'http://127.0.0.1:1/?agent=1')).toBeNull();
  // Two apps of one id, in two directories, open two stores; a release opens the id's.
  expect(other.storageKey(id, 'http://127.0.0.1:8765/')).not.toBe(dev.storageKey(id, 'http://127.0.0.1:8765/'));
  expect(release.storageKey(id, 'http://127.0.0.1:8765/')).toBe(id);
  expect(release.storageKey(id, 'http://127.0.0.1:1/?agent=1&storage=s1')).toBe(`${id}/agent/s1`);
});

test('persisted state and the durable store are the app\'s own on a shared origin', async () => {
  kept.clear();
  const apps = [];
  for (const [name, dir] of [['one', one], ['two', two], ['unbound', null]]) {
    const at = runtime(name, dir);
    const rt = await import(resolve(at, 'rt.js')), persist = await import(resolve(at, 'persist.js'));
    await import(resolve(at, 'store.js'));
    apps.push({ rt, persist, prefix: dir ? `@${appDigest(dir)}/` : '' });
  }
  const [a, b, unbound] = apps;
  expect(a.rt.Kept('state')).toBe(`exact.state.@${appDigest(one)}/`);
  expect(unbound.rt.Kept('state')).toBe('exact.state.');
  // The first app keeps a goal of 2500 and a token (bake-off water-tracker: an earlier app's goal read as its own).
  const goal = { n: { v: a.persist.stored('goal', 2000, 'n') } };
  expect(goal.n.v).toBe(2000);
  a.persist.keep(goal, 'goal', 'n');
  for (const f of a.rt.After) f();
  expect(kept.has(`exact.state.${a.prefix}goal`)).toBe(false);
  goal.n.v = 2500;
  for (const f of a.rt.After) f();
  a.rt.Store.set('token', 'abc'); a.rt.Store.persist();
  expect(kept.get(`exact.state.${a.prefix}goal`)).toBe('2500');
  expect(kept.get(`exact.secret.${a.prefix}token`)).toBe('abc');
  // The second app, another directory on the same origin, reads neither; the first reads its own again.
  expect(b.persist.stored('goal', 2000, 'n')).toBe(2000);
  b.rt.Store.load();
  expect(b.rt.Store.get('token')).toBeUndefined();
  expect(a.persist.stored('goal', 2000, 'n')).toBe(2500);
  a.rt.Store.map.clear(); a.rt.Store.load();
  expect(a.rt.Store.get('token')).toBe('abc');
  // The differential driver's unbound runtime uses the runner's keys.
  kept.set('exact.state.goal', '1500');
  expect(unbound.persist.stored('goal', 2000, 'n')).toBe(1500);
});

test('every JS-target state key uses one naming function', () => {
  const webJs = resolve(web, '../web-js');
  const files = readdirSync(webJs)
    .filter(f => /\.(?:m?js)$/.test(f) && !f.includes('.test.') && f !== 'glue.mjs')
    .sort();
  const violations = [];
  const stateArg = node => node?.type === 'Literal' && node.value === 'state'
    || node?.type === 'TemplateLiteral' && node.expressions.length === 0 && node.quasis[0]?.value?.cooked === 'state';
  let rtStateCalls = 0;
  for (const file of files) {
    const code = readFileSync(resolve(webJs, file), 'utf8');
    const { program, errors } = parseSync(file, code);
    expect(errors, file).toEqual([]);
    const keptNames = new Set(['Kept']);
    new Visitor({
      ImportDeclaration(node) {
        if (node.source?.value !== './rt.js') return;
        for (const spec of node.specifiers ?? []) {
          if (spec.type === 'ImportSpecifier' && (spec.imported?.name ?? spec.imported?.value) === 'Kept') {
            keptNames.add(spec.local.name);
          }
        }
      },
      Literal(node) {
        if (typeof node.value !== 'string') return;
        if (/exact\.state\.|exact\.app\//.test(node.value)) violations.push(`${file}: literal ${JSON.stringify(node.value)}`);
        if (file === 'build.mjs' && /\bKept\(\s*['"`]state['"`]\s*\)/.test(node.value)) violations.push(`${file}: generated Kept('state')`);
      },
      TemplateElement(node) {
        const text = node.value?.raw ?? '';
        if (/exact\.state\.|exact\.app\//.test(text)) violations.push(`${file}: template ${JSON.stringify(text)}`);
        if (file === 'build.mjs' && /\bKept\(\s*['"`]state['"`]\s*\)/.test(text)) violations.push(`${file}: generated Kept('state')`);
      },
      CallExpression(node) {
        const name = node.callee?.type === 'Identifier' ? node.callee.name : null;
        if (!name || !keptNames.has(name) || !stateArg(node.arguments?.[0])) return;
        if (file === 'rt.js') rtStateCalls++;
        else violations.push(`${file}: ${name}('state')`);
      },
    }).visit(program);
  }
  expect(violations).toEqual([]);
  expect(rtStateCalls).toBe(1);
  expect(releaseStatePrefix('com.exact.alpha')).toBe('exact.app/com.exact.alpha/state.');
  expect(developmentStatePrefix('abc')).toBe('exact.state.@abc/');
  expect(() => releaseStatePrefix('')).toThrow();
  expect(() => developmentStatePrefix('')).toThrow();
});

test('release JS apps use the receipt ID to keep their own settings on one origin', async () => {
  const checkout = resolve(import.meta.dir, '../../..');
  const fixture = mkdtempSync(resolve(root, 'release-'));
  const apps = [
    ['alpha', 'com.exact.alpha', 'dark', 'de', 'Hallo'],
    ['alpha-web', 'com.exact.alpha-web', 'light', 'fr', 'Bonjour'],
  ];
  const site = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch({ url }) {
      const path = new URL(url).pathname;
      if (path === '/') return new Response('<!doctype html>', { headers: { 'Content-Type': 'text/html' } });
      if (apps.some(([name]) => path === `/${name}/dist/`)) {
        const html = await Bun.file(resolve(fixture, '.' + path, 'index.html')).text();
        // A manifestless build uses `/` as its asset base. Mount each build under its own path on this origin.
        return new Response(html.replace('<base href="/">', `<base href="${path}">`), {
          headers: { 'Content-Type': 'text/html', 'Content-Security-Policy': "script-src 'self'" }
        });
      }
      const file = Bun.file(resolve(fixture, '.' + path));
      return await file.exists() ? new Response(file) : new Response(null, { status: 404 });
    }
  });
  try {
    for (const [name, id, scheme, lang] of apps) {
      const dir = resolve(fixture, name), dist = resolve(dir, 'dist');
      mkdirSync(resolve(dir, 'strings'), { recursive: true });
      writeFileSync(resolve(dir, 'package.json'), JSON.stringify({ name: 'starter' }));
      writeFileSync(resolve(dir, 'strings/en.json'), '{"hello":"Hello"}');
      writeFileSync(resolve(dir, 'strings/de.json'), '{"hello":"Hallo"}');
      writeFileSync(resolve(dir, 'strings/fr.json'), '{"hello":"Bonjour"}');
      writeFileSync(resolve(dir, 'app.contract'), `component App
  state tone = "default" persist
  state draft = "blank" persist window
  state language = "system" persist
  action pick()
    tone = "${name}"
    draft = "${name} draft"
    language = "${lang}"
    setScheme("${scheme}")
    setLocale("${lang}")
  action resetLanguage()
    language = "system"
    setLocale("")
  view
    column
      text tone testId="tone"
      text draft testId="draft"
      text language testId="language"
      text t("hello") testId="hello"
      button "Pick" press=pick
      button "Reset language" press=resetLanguage
`);
      const build = Bun.spawn([process.execPath, 'host/web/build.mjs', dir, '--render', 'none', '--out', dist], {
        cwd: checkout, stdout: 'pipe', stderr: 'pipe'
      });
      const [code, out, err] = await Promise.all([
        build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()
      ]);
      expect(code, out + err).toBe(0);
      expect(JSON.parse(readFileSync(resolve(dist, '.exact-build.json'), 'utf8')).app.id).toBe(id);
    }
    for (const engine of await drivable(['chromium', 'firefox', 'webkit'])) {
      const browser = await suiteBrowser(engine);
      const context = await browser.newContext({ locale: 'en-US' });
      try {
        const page = await context.newPage();
        const visit = async name => {
          await page.goto(new URL(`${name}/dist/`, site.url).href);
          await page.waitForSelector('#exact-root[data-boot-ms]');
          return [await page.getByTestId('tone').textContent(), await page.getByTestId('draft').textContent(),
            await page.evaluate(() => document.documentElement.style.colorScheme),
            await page.getByTestId('language').textContent(), await page.getByTestId('hello').textContent()];
        };
        await page.goto(site.url.href);
        await page.evaluate(() => {
          localStorage.setItem('exact.state.tone', '"legacy tone"');
          sessionStorage.setItem('exact.state.#window.draft', '"legacy draft"');
          localStorage.setItem('exact.state.#scheme', '"light"');
          localStorage.setItem('exact.state.language', '"de"');
          localStorage.setItem('exact.state.#locale', '"de"');
        });
        for (const [name] of apps) {
          expect(await visit(name), engine).toEqual(['default', 'blank', '', 'system', 'Hello']);
          await page.getByRole('button', { name: 'Pick' }).click();
        }
        for (const [name, id, scheme, lang, hello] of apps) {
          expect(await visit(name), engine).toEqual([name, `${name} draft`, scheme, lang, hello]);
          const prefix = releaseStatePrefix(id);
          expect(await page.locator('meta[name="exact-scheme"]').getAttribute('content'), engine).toBe(prefix + '#scheme');
          expect(await page.evaluate(prefix => [localStorage.getItem(prefix + 'tone'),
            sessionStorage.getItem(prefix + '#window.draft'), localStorage.getItem(prefix + '#scheme'),
            localStorage.getItem(prefix + 'language'), localStorage.getItem(prefix + '#locale')], prefix), engine)
            .toEqual([JSON.stringify(name), JSON.stringify(`${name} draft`), JSON.stringify(scheme),
              JSON.stringify(lang), JSON.stringify(lang)]);
        }
        await visit('alpha');
        await page.getByRole('button', { name: 'Reset language' }).click();
        expect(await visit('alpha'), engine).toEqual(['alpha', 'alpha draft', 'dark', 'system', 'Hello']);
        expect(await page.evaluate(prefix => localStorage.getItem(prefix + '#locale'), releaseStatePrefix('com.exact.alpha')), engine).toBeNull();
        expect(await visit('alpha-web'), engine).toEqual(['alpha-web', 'alpha-web draft', 'light', 'fr', 'Bonjour']);
        expect(await page.evaluate(() => [localStorage.getItem('exact.state.tone'),
          sessionStorage.getItem('exact.state.#window.draft'), localStorage.getItem('exact.state.#scheme'),
          localStorage.getItem('exact.state.language'), localStorage.getItem('exact.state.#locale')]),
        engine).toEqual(['"legacy tone"', '"legacy draft"', '"light"', '"de"', '"de"']);
      } finally {
        await context.close();
      }
    }
  } finally {
    site.stop(true);
    rmSync(fixture, { recursive: true, force: true });
  }
}, 300000);

test("a window restores its own slot even when shared storage holds a value of the same name", async () => {
  const at = runtime("window", one);
  const rt = await import(resolve(at, "rt.js")), persist = await import(resolve(at, "persist.js"));
  const prefix = rt.Kept("state"), values = new Map();
  const original = Object.getOwnPropertyDescriptor(globalThis, "sessionStorage");
  Object.defineProperty(globalThis, "sessionStorage", { configurable: true, value: {
    getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value)
  } });
  try {
    kept.set(prefix + "thread", '"shared"');
    const thread = { n: { v: persist.stored("thread", "", "s", true) } };
    expect(thread.n.v).toBe("");
    persist.keep(thread, "thread", "s", true);
    for (const flush of rt.After) flush();
    expect(values.has(prefix + "#window.thread")).toBe(false);
    thread.n.v = "one";
    for (const flush of rt.After) flush();
    expect(persist.stored("thread", "", "s", true)).toBe("one");
    expect(kept.get(prefix + "thread")).toBe('"shared"');
    expect(kept.has(prefix + "#window.thread")).toBe(false);
    values.clear();
    expect(persist.stored("thread", "", "s", true)).toBe("");
  } finally {
    if (original) Object.defineProperty(globalThis, "sessionStorage", original);
    else delete globalThis.sessionStorage;
  }
});

// A write that failed after reading the value it replaces retries under the secret's lease
// (storage-environment.js `retrySecretWrite`), and only while that value is still there; one that could not read it is
// said and dropped, since a retry could overwrite another realm's later write.
test('committed store writes retry without new writes, coalesce by name, and exclude rollback', async () => {
  const at = runtime('retry', null), rt = await import(resolve(at, 'rt.js'));
  await import(resolve(at, 'store.js'));
  const storage = globalThis.localStorage, document = globalThis.document, navigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  globalThis.document = { querySelector: () => null, getElementById: () => ({}) };
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { locks: { request: async (_name, work) => work() } } });
  kept.clear();
  let blocked = true, unreadable = false;
  const refuse = () => { if (blocked) throw new Error('quota exceeded'); };
  globalThis.localStorage = {
    get length() { return storage.length; }, key: i => storage.key(i),
    getItem: k => { if (unreadable) throw new Error('disabled storage'); return storage.getItem(k); },
    setItem: (k, v) => { refuse(); storage.setItem(k, v); }, removeItem: k => { refuse(); storage.removeItem(k); },
  };
  const warnings = () => rt.journal.filter(l => l.includes('store token failed:'));
  // A commit persists; a retry it starts lands later, which awaiting `persist` again waits for.
  const commit = async f => { expect(rt.commit(f ?? (() => {}))).toBe(true); await rt.Store.persist(); };
  try {
    await commit(() => rt.Store.set('token', 'first')); await commit(); await commit();
    const firstWarnings = warnings();
    blocked = false; await commit();
    expect(kept.get('exact.secret.token')).toBe('first');
    expect(firstWarnings).toHaveLength(1);
    blocked = true; await commit(() => rt.Store.set('token', 'second')); await commit();
    expect(warnings()).toHaveLength(2);
    expect(rt.commit(() => { rt.Store.set('token', 'rollback'); rt.Store.set('uncommitted', 'never'); throw new rt.Refusal('test'); })).toBe(false);
    blocked = false; await commit();
    expect(kept.get('exact.secret.token')).toBe('second');
    expect(kept.has('exact.secret.uncommitted')).toBe(false);
    blocked = true; await commit(() => rt.Store.set('token', 'obsolete'));
    await commit(() => rt.Store.set('token', 'latest')); await commit();
    expect(warnings()).toHaveLength(4);
    blocked = false; await commit();
    expect(kept.get('exact.secret.token')).toBe('latest');
    blocked = true; await commit(() => rt.Store.set('token', 'obsolete'));
    await commit(() => rt.Store.set('token', null)); await commit();
    expect(warnings()).toHaveLength(6);
    blocked = false; await commit();
    expect(kept.has('exact.secret.token')).toBe(false);
    blocked = true; await commit(() => rt.Store.set('token', null));
    await commit(() => rt.Store.set('token', 'latest'));
    blocked = false; await commit();
    expect(kept.get('exact.secret.token')).toBe('latest');
    // Another realm's write while this one's retry waits keeps that realm's value.
    blocked = true; await commit(() => rt.Store.set('token', 'stale'));
    kept.set('exact.secret.token', 'another realm');
    blocked = false; await commit();
    expect(kept.get('exact.secret.token')).toBe('another realm');
    unreadable = true; await commit(() => rt.Store.set('token', 'unread'));
    unreadable = false; await commit();
    expect([kept.get('exact.secret.token'), warnings().length]).toEqual(['another realm', 10]);
  } finally {
    globalThis.localStorage = storage;
    if (navigator) Object.defineProperty(globalThis, 'navigator', navigator); else delete globalThis.navigator;
    if (document === undefined) delete globalThis.document; else globalThis.document = document;
  }
});

test('persisted state says each failed value once and retries on a later commit', async () => {
  const at = runtime('state-retry', null), rt = await import(resolve(at, 'rt.js')), persist = await import(resolve(at, 'persist.js'));
  const storage = globalThis.localStorage, s = { n: { v: 0 } };
  kept.clear(); persist.keep(s, 'count', 'n');
  let blocked = true;
  globalThis.localStorage = { setItem(...args) { if (blocked) throw new Error('unavailable'); storage.setItem(...args); } };
  const flush = () => { for (const f of rt.After) f(); };
  const warnings = () => rt.journal.filter(l => l.includes('persisted state count:') && l.includes('failed:'));
  try {
    flush(); expect(warnings()).toHaveLength(0);
    s.n.v = 1; flush(); flush(); expect(warnings()).toHaveLength(1);
    blocked = false; flush(); expect(kept.get('exact.state.count')).toBe('1');
    blocked = true; s.n.v = 2; flush(); flush(); expect(warnings()).toHaveLength(2);
    s.n.v = 3; flush(); flush(); expect(warnings()).toHaveLength(3);
    blocked = false; flush(); expect(kept.get('exact.state.count')).toBe('3');
  } finally { globalThis.localStorage = storage; }
});
