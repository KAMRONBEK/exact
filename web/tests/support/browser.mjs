import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {cdpBrowser, suiteBrowser} from '../../../tools/browser/launch.mjs';
import {tool} from '../../../tools/browser/paths.mjs';

const root = fileURLToPath(new URL('../../../', import.meta.url));

// Turn cases start with a fresh target. A lost pipe fails the active case, and
// the next case needs a context on the replacement browser.
export async function turnBrowser(options, receive) {
  async function connect() {
    const browser = await cdpBrowser(options);
    if (receive) browser.cdp.listeners.push(receive);
    return browser;
  }
  let current = await connect();
  function detach() {
    if (!receive) return;
    const listeners = current.cdp.listeners;
    const index = listeners.indexOf(receive);
    if (index >= 0) listeners.splice(index, 1);
  }
  return {
    get cdp() { return current.cdp; },
    get browserContextId() { return current.browserContextId; },
    async page() {
      if (current.cdp.closed) {
        console.error(current.cdp.closed, ...current.lines.slice(-3));
        detach();
        current = await connect();
      }
      return current.page();
    },
    close() {
      detach();
      return current.close();
    },
  };
}

let publisher;
/** The publisher of this checkout. Cargo looks for changes only once, because that takes seconds. */
export function webPublisher(configured) {
  return configured ?? (publisher ??= tool(root, 'exact', ['--locked', '-p', 'exact-cli', '--bin', 'exact']));
}

/** The published file that `pattern` names, where `*` stands for the digest of its contents. */
export function scriptIn(site, pattern) {
  const [file] = new Bun.Glob(pattern).scanSync(site);
  return file && join(site, file);
}

/** Publishes `app` to `site` and opens it in a new page, which answers every address from those files. */
export async function publishedPage(app, site, browser, {env = process.env, flags = [], init} = {}) {
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, ...flags], {env});
  if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  await page.route('https://app.test/**', route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({ path: join(site, path === '/' ? 'index.html' : path) });
  });
  if (init) await page.addInitScript(init);
  await page.goto('https://app.test/');
  return page;
}

/** Gives the check a temporary app directory and a browser to run it in. */
export async function withBrowserApp(name, check, options) {
  const app = mkdtempSync(join(tmpdir(), 'exact-' + name + '-'));
  try {
    const browser = await suiteBrowser('chromium', options);
    try { await check(app, browser); }
    finally { await browser.close(); }
  } finally {
    rmSync(app, {recursive: true, force: true});
  }
}

/** Publishes a fresh app with one Web module for the duration of the check. `options` go to `publishedPage`. */
export function withWebModule(name, implementation, contract, check, options) {
  return withBrowserApp(name.toLowerCase(), async (app, browser) => {
    const manifest = {app: {id: 'dev.example.' + name.toLowerCase(), name}, modules: ['app-sources']};
    mkdirSync(join(app, 'modules/web'), {recursive: true});
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    writeFileSync(join(app, 'modules/web/index.mjs'), implementation);
    writeFileSync(join(app, 'app.contract'), contract);
    await check(await publishedPage(app, join(app, 'site'), browser, options), app);
  });
}

/** Lets the test choose exactly when the provider loads. */
export function withDelayedWebModule(name, implementation, contract, check) {
  const wait = 'await new Promise(resolve => window.loadProvider = resolve);\n';
  return withWebModule(name, wait + implementation, contract, check);
}

/** Waits up to four seconds until `predicate` holds. */
export async function until(predicate,description){
  for(let i=0;i<400;i++){
    if(await predicate())return;
    await Bun.sleep(10);
  }
  throw Error('No '+description);
}

export function publishGestures(app = 'apps/apple-gestures') {
  const publisher = webPublisher(process.env.EXACT_WEB_PUBLISHER);
  const dir = mkdtempSync(join(tmpdir(), 'exact-gestures-'));
  const out = join(dir, 'dist');
  try {
    const build = Bun.spawnSync(
      [publisher, '--static-web', 'build', app, '--out', out, '--json'],
      {cwd: root, stdout: 'pipe', stderr: 'pipe'},
    );
    if (build.exitCode !== 0 || JSON.parse(build.stdout.toString()).verdict !== 'pass') {
      throw new Error(build.stdout.toString() + build.stderr.toString());
    }
    return {
      wasmBytes: readFileSync(scriptIn(out, 'motion.*.wasm')),
      moduleText: readFileSync(scriptIn(out, 'exact-motion.*.mjs'), 'utf8'),
      html: readFileSync(join(out, 'index.html'), 'utf8'),
    };
  } finally {
    rmSync(dir, {recursive: true, force: true});
  }
}

export const fixtureDeadlineMs = 20000;

// The pinned Chromium can evict a page as soon as it freezes under critical
// memory pressure. Reserve one entry and verify persisted pageshow in the test.
export const frozenDocument = {
  needs: ['bfcache'],
  args: ['--enable-features=BFCachePerformanceManagerPolicy:foreground_cache_size_on_critical_pressure/1/background_cache_size_on_critical_pressure/1'],
};

// Observe the fixture's own signal under one host deadline. Navigation may
// destroy an execution context; no promise is held inside a departing page.
export async function fixtureReady(page, fixture, signal) {
  let timer, active = true;
  const waiting = (async () => {
    while (active) {
      try { if (await page.evaluate(signal)) return; }
      catch (error) {
        if (!/Execution context was destroyed|Cannot find context|Inspected target navigated or closed/.test(error.message)) throw error;
      }
      await new Promise(resolve => setTimeout(resolve, 10));
    }
  })();
  try {
    await Promise.race([waiting, new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error(`${fixture} did not become ready within ${fixtureDeadlineMs} ms`)), fixtureDeadlineMs);
    })]);
  } finally { active = false; clearTimeout(timer); }
}

// Type-ahead uses Chromium's native input and change path on either desktop theme.
// Sample the offered choice before an Exact listener can repair it.
export async function selectByTyping(evaluate, send, letter, value, label, selector = 'select') {
  await evaluate(`{
    const select = document.querySelector(${JSON.stringify(selector)});
    globalThis.selectInput = null;
    const capture = event => {
      if (event.target !== select) return;
      document.removeEventListener('input', capture, true);
      selectInput = [event.isTrusted, select.value, select.selectedOptions[0]?.text];
    };
    document.addEventListener('input', capture, true);
    select.focus();
  }`);
  const upper = letter.toUpperCase();
  const params = {key: letter, code: 'Key' + upper, windowsVirtualKeyCode: upper.charCodeAt(0)};
  await send('Input.dispatchKeyEvent', {type: 'keyDown', ...params, text: letter});
  await send('Input.dispatchKeyEvent', {type: 'keyUp', ...params});
  const offered = await evaluate('selectInput');
  if (!offered?.[0] || offered[1] !== value || (label !== undefined && offered[2] !== label)) {
    throw Error(`Typing ${letter} should offer ${label ?? value} in a trusted select input; observed ${JSON.stringify(offered)}`);
  }
}

export function stableScroll(node) {
  const offset = () => node ? node.scrollTop : scrollY;
  return new Promise(done => {
    let previous = offset(), stable = 0;
    function sample() {
      const next = offset();
      stable = next === previous ? stable + 1 : 0;
      previous = next;
      if (stable >= 5) done(); else requestAnimationFrame(sample);
    }
    requestAnimationFrame(sample);
  });
}
