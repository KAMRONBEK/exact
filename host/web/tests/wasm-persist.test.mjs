// Persisted state on the wasm web target (LLP 1018 D2, LLP 1116 D5): an untouched slot stays absent from localStorage
// and sessionStorage, a choice (a return to the initial value included) survives a reload and beats a new release's
// initializer, a value stored before is kept, `forget` removes the key and shows the initial value captured at boot in
// the same commit, `state b = a persist` never recomputes, and an open tab follows another tab's choice and `forget`.
// Tabs and frames follow the store as it stands: a tab that loads its plan while another forgets boots without the
// forgotten value, a write the store refused stays on screen while another tab changes another setting, a refused write
// is let go once another tab writes its key, two releases whose types differ never write back over each other, and the
// frames of one tab share `persist window`. Each navigation is a launch: the lane's wasm Caltrain dist boots the
// fixture's plan, named as the dev loop names its first generation, right after it reads the page's storage.
import { expect } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { extname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { assertWebDistApp } from '../../../scripts/agent.mjs';
import { chromium, refuseStale, suiteBrowser, webChanges } from '../../../scripts/agent-launch.mjs';
import { resolveApp } from '../../../scripts/app.mjs';
import { need } from '../../../scripts/coverage.mjs';
import { jsTargetBuild } from '../serve.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../..', import.meta.url)));
const wasmDist = resolve(process.env.EXACT_WEB_DIST ?? resolve(ROOT, 'host/web/dist'));
const compiler = resolve(process.env.CARGO_TARGET_DIR ?? resolve(ROOT, 'target'), 'debug', process.platform === 'win32' ? 'contract.exe' : 'contract');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm' };
const BUILD = 'bun host/web/build.mjs caltrain-web --wasm';
const FIXTURE = readFileSync(resolve(ROOT, 'scripts/fixtures/persist-forget.contract'), 'utf8');
// The dev loop's first generation (host/web/navigation/assets.js `devFirst`): the page boots this plan, not its own.
const FIRST = '<meta name="exact-dev-generation" content="fixture"><script>globalThis.exactDevFirst = { provide: () => '
  + 'fetch("/__plan").then((r) => r.arrayBuffer()).then((b) => ({ plan: new Uint8Array(b), assets: [] })) };</script>';

async function prerequisite() {
  const { unavailable } = chromium();
  if (unavailable) return ['chrome', unavailable];
  try {
    const app = resolveApp('caltrain');
    await assertWebDistApp(wasmDist, app);
    if (jsTargetBuild(wasmDist)) return ['fixture', `${wasmDist} is a JS-target build; this test reads the wasm target (${BUILD})`];
    refuseStale('web', resolve(wasmDist, '.exact-build.json'), webChanges(wasmDist, app).all, BUILD);
  } catch (error) { return ['fixture', error.message]; }
  return null;
}
const check = need(...((await prerequisite()) ?? ['chrome', null]));

function compileIn(tmp) {
  return (name, source) => {
    const contract = resolve(tmp, `${name}.contract`), plan = resolve(tmp, `${name}.plan`);
    writeFileSync(contract, source);
    const c = spawnSync(compiler, ['build', contract, '-o', plan], { cwd: ROOT, encoding: 'utf8' });
    expect(c.status, c.stderr).toBe(0);
    return plan;
  };
}

// Each launch boots `plan.active`. While `plan.held` is a promise, a request for the plan resolves `plan.asked` and
// waits for it. `/frames.html` holds two frames of the app, which share the tab's sessionStorage.
function serve(plan) {
  return Bun.serve({ port: 0, hostname: '127.0.0.1', async fetch(req) {
    let path = new URL(req.url).pathname;
    if (path === '/__plan') {
      plan.asked?.();
      await plan.held;
      return new Response(Bun.file(plan.active), { headers: { 'cache-control': 'no-store' } });
    }
    if (path === '/frames.html') {
      const frame = (id) => `<iframe id="${id}" src="/" style="width:400px;height:600px"></iframe>`;
      return new Response(frame('one') + frame('two'), { headers: { 'content-type': 'text/html', 'cache-control': 'no-store' } });
    }
    if (path.endsWith('/')) path += 'index.html';
    const file = Bun.file(resolve(wasmDist, '.' + path));
    if (!(await file.exists())) return new Response('', { status: 404 });
    const headers = { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream', 'cache-control': 'no-store' };
    if (path !== '/index.html') return new Response(file, { headers });
    const html = await file.text(), charset = '<meta charset="utf-8">';
    if (!html.includes(charset)) return new Response(`${wasmDist}/index.html has no ${charset}`, { status: 500 });
    return new Response(html.replace(charset, charset + FIRST), { headers });
  } });
}

// A page or frame of the app.
const booted = (at) => at.waitForFunction(() => document.getElementById('exact-root')?.dataset.bootMs != null, null, { timeout: 30000 });
const summaryOf = (at) => at.evaluate(() => document.querySelector('[data-testid="summary"]')?.textContent ?? '');
const shows = (at, text) => at.waitForFunction((t) => document.querySelector('[data-testid="summary"]')?.textContent === t, text, { timeout: 5000 });
const tapIn = async (at, id) => {
  await at.locator(`[data-testid="${id}"]`).click();
  await at.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
};
const storeIn = (at, area) => at.evaluate((a) => ({ ...globalThis[a] }), area);

check('wasm persist keeps untouched slots absent, persists choices, and supports forget', async () => {
  const tmp = mkdtempSync(resolve(tmpdir(), 'exact-wasm-persist-'));
  const compile = compileIn(tmp);
  let browser, server;
  try {
    const v1 = compile('v1', FIXTURE);
    const v2 = compile('v2', FIXTURE.replace('state theme = "light" persist', 'state theme = "system" persist'));
    const plan = { active: v1 };
    server = serve(plan);

    browser = await suiteBrowser('chromium');
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    const open = async (active) => {
      plan.active = active;
      await page.goto(server.url.href);
      await booted(page);
    };
    const summary = () => summaryOf(page);
    const tap = (id) => tapIn(page, id);
    const storeOf = (area) => storeIn(page, area);

    // A fresh launch, an unrelated commit and a change to `a`: nothing stored, and `b` rests at 1.
    await open(v1);
    expect(await summary()).toBe('light:blank:1:1:0');
    await tap('bump');
    await tap('bump-a');
    expect(await summary()).toBe('light:blank:2:1:1');
    expect(await storeOf('localStorage')).toEqual({});
    expect(await storeOf('sessionStorage')).toEqual({});

    // A choice survives a reload; a return to the initial value is a choice v2's initializer does not override.
    await tap('dark');
    expect(await storeOf('localStorage')).toEqual({ 'exact.state.theme': '"dark"' });
    await open(v1);
    expect(await summary()).toBe('dark:blank:1:1:0');
    await tap('light');
    expect(await storeOf('localStorage')).toEqual({ 'exact.state.theme': '"light"' });
    await open(v2);
    expect(await summary()).toBe('light:blank:1:1:0');

    // `persist window` is stored in sessionStorage once changed, and `forget` removes it in the same commit.
    await tap('edit-draft');
    expect(await storeOf('sessionStorage')).toEqual({ 'exact.state.#window.draft': '"notes"' });
    await tap('reset-draft');
    expect(await summary()).toBe('light:blank:1:1:0');
    expect(await storeOf('sessionStorage')).toEqual({});

    // `forget theme` removes the key and shows v2's initial value.
    await tap('reset-theme');
    expect(await summary()).toBe('system:blank:1:1:0');
    expect(await storeOf('localStorage')).toEqual({});

    // `state b = a persist`: after `a` is 2 and `b` 9, `forget b` restores the 1 captured at boot.
    await tap('bump-a');
    await tap('set-b');
    expect(await storeOf('localStorage')).toEqual({ 'exact.state.b': '9' });
    await tap('reset-b');
    expect(await summary()).toBe('system:blank:2:1:0');
    expect(await storeOf('localStorage')).toEqual({});

    // A value stored before, equal to v1's initializer, is read and kept by both releases.
    await page.evaluate(() => localStorage.setItem('exact.state.theme', '"light"'));
    await open(v1);
    expect(await storeOf('localStorage')).toEqual({ 'exact.state.theme': '"light"' });
    await open(v2);
    expect(await summary()).toBe('light:blank:1:1:0');
    expect(await storeOf('localStorage')).toEqual({ 'exact.state.theme': '"light"' });

    // Two open tabs, the second on v2: a `forget` in one shows each tab its own initial value and stores nothing,
    // and a choice in one reaches the other.
    await page.evaluate(() => localStorage.setItem('exact.state.theme', '"dark"'));
    await open(v1);
    const peer = await page.context().newPage();
    peer.on('pageerror', (e) => errors.push(String(e)));
    const peerShows = (text) => shows(peer, text);
    plan.active = v2;
    await peer.goto(server.url.href);
    await booted(peer);
    await peerShows('dark:blank:1:1:0');
    await tap('reset-theme');
    expect(await summary()).toBe('light:blank:1:1:0');
    await peerShows('system:blank:1:1:0');
    expect(await storeOf('localStorage')).toEqual({});
    await tap('dark');
    await peerShows('dark:blank:1:1:0');
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(tmp, { recursive: true, force: true });
  }
}, 120000);

check('wasm persist: tabs and frames follow the store as it stands', async () => {
  const tmp = mkdtempSync(resolve(tmpdir(), 'exact-wasm-persist-'));
  const compile = compileIn(tmp);
  let browser, server;
  try {
    const v1 = compile('v1', FIXTURE);
    // A release whose `theme` is a number.
    const numbered = compile('numbered', FIXTURE.replace('state theme = "light" persist', 'state theme = 0 persist')
      .replace('theme = "dark"', 'theme = 2').replace('theme = "light"', 'theme = 1'));
    const plan = { active: v1 };
    server = serve(plan);
    browser = await suiteBrowser('chromium');
    const context = await browser.newContext();
    // Each page counts its own writes of the theme.
    await context.addInitScript(() => {
      const set = Storage.prototype.setItem;
      globalThis.themeWrites = 0;
      Storage.prototype.setItem = function (key, value) {
        if (key === 'exact.state.theme') globalThis.themeWrites++;
        return set.call(this, key, value);
      };
    });
    const errors = [];
    const tab = async () => {
      const page = await context.newPage();
      page.on('pageerror', (e) => errors.push(String(e)));
      return page;
    };
    const open = async (active) => {
      const page = await tab();
      plan.active = active;
      await page.goto(server.url.href);
      await booted(page);
      return page;
    };

    // A tab that loads its plan while another forgets boots on the store as it stands.
    const a = await open(v1);
    await tapIn(a, 'dark');
    let release;
    plan.held = new Promise((r) => { release = r; });
    const asked = new Promise((r) => { plan.asked = r; });
    const b = await tab();
    const loading = b.goto(server.url.href);
    await asked;
    await tapIn(a, 'reset-theme');
    plan.asked = plan.held = undefined;
    release();
    await loading;
    await booted(b);
    expect(await summaryOf(b)).toBe('light:blank:1:1:0');
    expect(await storeIn(a, 'localStorage')).toEqual({});

    // A choice the store refuses stays on screen while another tab changes another setting, and lands once the
    // store takes it.
    await a.evaluate(() => {
      const set = Storage.prototype.setItem;
      globalThis.refuseTheme = () => {
        Storage.prototype.setItem = function (key, value) {
          if (key === 'exact.state.theme') throw new DOMException('refused', 'QuotaExceededError');
          return set.call(this, key, value);
        };
      };
      globalThis.storeTakes = () => { Storage.prototype.setItem = set; };
      globalThis.refuseTheme();
    });
    await tapIn(a, 'dark');
    expect(await storeIn(a, 'localStorage')).toEqual({});
    await tapIn(b, 'set-b');
    await shows(a, 'dark:blank:1:9:0');
    await a.evaluate(() => globalThis.storeTakes());
    await tapIn(a, 'bump');
    await shows(b, 'dark:blank:1:9:0');

    // Another tab's write to that key lets the refused one go, even when the area holds the value seen at the failure
    // again by the time this tab reads it (another tab wrote "red", then "light"), so no retry writes the refused choice
    // over it. Chromium updates the area as each event arrives, so the test dispatches that one event itself.
    await tapIn(b, 'light');
    await shows(a, 'light:blank:1:9:1');
    await a.evaluate(() => globalThis.refuseTheme());
    await tapIn(a, 'dark');
    await shows(a, 'dark:blank:1:9:1');
    await a.evaluate(() => dispatchEvent(new StorageEvent('storage', {
      key: 'exact.state.theme', oldValue: '"red"', newValue: '"light"', storageArea: localStorage,
    })));
    await shows(a, 'light:blank:1:9:1');
    await a.evaluate(() => globalThis.storeTakes());
    await tapIn(a, 'bump');
    expect(await storeIn(a, 'localStorage')).toEqual({ 'exact.state.theme': '"light"', 'exact.state.b': '9' });

    // A release that cannot read the theme another stored keeps its own and writes nothing back, nor does the other.
    await tapIn(a, 'reset-theme');
    const c = await open(numbered);
    expect(await summaryOf(c)).toBe('0:blank:1:9:0');
    const written = await a.evaluate(() => globalThis.themeWrites);
    await tapIn(a, 'dark');
    await tapIn(a, 'reset-b');
    // Each tab hears the other's writes in order, so these two waits follow every write either made in answer.
    await shows(c, '0:blank:1:1:0');
    await tapIn(c, 'set-b');
    await shows(a, 'dark:blank:1:9:2');
    expect(await c.evaluate(() => globalThis.themeWrites)).toBe(0);
    expect(await a.evaluate(() => globalThis.themeWrites)).toBe(written + 1);
    expect(await storeIn(a, 'localStorage')).toEqual({ 'exact.state.theme': '"dark"', 'exact.state.b': '9' });

    // The frames of one tab share its sessionStorage: one frame's `persist window` choice and `forget` reach the other.
    const framed = await tab();
    plan.active = v1;
    await framed.goto(new URL('/frames.html', server.url).href);
    const [one, two] = await Promise.all(['#one', '#two'].map(async (id) => (await framed.$(id)).contentFrame()));
    await Promise.all([booted(one), booted(two)]);
    await tapIn(one, 'edit-draft');
    await shows(two, 'dark:notes:1:9:0');
    await tapIn(one, 'reset-draft');
    await shows(two, 'dark:blank:1:9:0');
    expect(await storeIn(two, 'sessionStorage')).toEqual({});
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(tmp, { recursive: true, force: true });
  }
}, 120000);
