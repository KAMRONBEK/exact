import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {publishedPage, scriptIn, webPublisher} from './support/browser.mjs';

const fixture = join(import.meta.dir, 'fixtures/rust-module');
let root, site, browser, script, first;

beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-rust-module-'));
  copyFileSync('rust-toolchain.toml', join(root, 'rust-toolchain.toml'));
  site = join(root, 'site');
  // Cargo's folder in the app is not part of the fixture.
  cpSync(fixture, join(root, 'app'), {recursive: true, filter: path => !path.endsWith('/target')});
  browser = await suiteBrowser();
  first = await publishedPage(join(root, 'app'), site, browser);
  script = scriptIn(site, 'assets/app.*.mjs').slice(site.length);
}, 180_000);
afterAll(async () => {
  await browser?.close();
  rmSync(root, {recursive: true, force: true});
});

/** Opens the page, and one provider of its own beside the page's. `ask` answers with a value or an error. */
async function opened() {
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  page.logs = [];
  page.on('console', message => page.logs.push(message.text()));
  await page.route('https://app.test/**', route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({path: join(site, path === '/' ? 'index.html' : path)});
  });
  await page.goto('https://app.test/');
  await page.evaluate(async script => {
    let number = 0;
    window.open = () => {
      const ready = import(script + '?session=' + number++);
      const ask = async (name, args, signal) => {
        const library = await ready;
        return library['exact:with'](signal, () => library['local/index.' + name](args))
          .catch(error => error.message);
      };
      return {ask, destroy: async () => (await ready)['exact:close']()};
    };
    window.one = window.open();
  }, script);
  return page;
}

test('Contract shows what a module in Rust answers', async () => {
  const shows = text => first.getByTestId('found').and(first.getByText(text, {exact: true})).waitFor();
  await shows('banana');
  await first.getByRole('button', {name: 'Cherry'}).click();
  await shows('cherry');
}, 20_000);

test('a session keeps its own state, and values keep their types', async () => {
  const page = await opened();
  expect(await page.evaluate(async () => {
    const two = window.open();
    const added = [await one.ask('add', {words: ['date', 'elder'], limit: 1}), await one.ask('add', {words: ['é😀"\\\n'], limit: null})];
    const {words, photo, order, total} = await one.ask('summary', {pixels: btoa('\0\x01\xff')});
    const bytes = text => [...atob(text)].map(c => c.charCodeAt(0));
    return [added, words, bytes(photo.pixels), bytes(photo.mask), order, total, await two.ask('add', {words: [], limit: null}),
      await one.ask('fail', {how: 'refused'}), await one.ask('add', {words: [], limit: null})];
  })).toEqual([[1, 2], ['date', 'é😀"\\\n'], [0, 1, 255], [255, 254, 0], 'as-given', null, 0, 'refused', 2]);
}, 20_000);

test('a trap rejects the call and leaves a different session usable', async () => {
  for (const how of ['panic', 'clock', 'memory']) {
    const page = await opened();
    const answers = await page.evaluate(async how => {
      const first = await one.ask('fail', {how});
      return [first, await window.open().ask('find', {query: 'a'})];
    }, how);
    expect(answers).toEqual([expect.stringMatching(/unreachable|memory|trap|failed/i), 'apple']);
    await page.close();
  }
}, 60_000);

test('invalid arguments fail only their own call', async () => {
  const page = await opened();
  expect(await page.evaluate(async () => {
    await one.ask('find', {query: 'a'});
    const calls = [{words: Promise.resolve()}, {words: [1n]}, {words: ['date'], limit: null}].map(args => one.ask('add', args));
    return Promise.all(calls);
  })).toEqual([expect.any(String), expect.any(String), 4]);
  expect(page.logs).toEqual([]);
}, 20_000);

test('a call that never returns holds its module and not the page', async () => {
  const page = await opened();
  expect(await page.evaluate(async () => {
    await one.ask('find', {query: 'a'});
    let frames = 0, answered = false;
    const count = () => { frames++; requestAnimationFrame(count); };
    const looping = one.ask('fail', {how: 'loop'}), held = one.ask('find', {query: 'a'}).then(value => { answered = true; return value; });
    count();
    await new Promise(done => setTimeout(done, 400));
    const drew = frames > 5 && !answered, other = await window.open().ask('find', {query: 'a'});
    one.destroy();
    return [drew, other, await looping, await held];
  })).toEqual([true, 'apple', expect.any(String), expect.any(String)]);
}, 20_000);

test('a call that runs for a minute ends its module, and a hidden page does not count', async () => {
  const page = await opened();
  expect(await page.evaluate(async () => {
    const every = setInterval;
    window.setInterval = (tick, wait) => every(tick, wait / 100);
    Object.defineProperty(document, 'hidden', {configurable: true, value: true});
    let ended = false;
    const calls = [one.ask('fail', {how: 'loop'}), one.ask('find', {query: 'a'})];
    calls[0].then(() => { ended = true; });
    await new Promise(done => setTimeout(done, 1500));
    const hidden = ended;
    delete document.hidden;
    return [hidden, ...await Promise.all(calls)];
  })).toEqual([false, expect.stringContaining('60 seconds'), expect.stringContaining('60 seconds')]);
}, 20_000);

test('a cancelled call that waits never starts', async () => {
  const page = await opened();
  expect(await page.evaluate(async () => {
    const abort = new AbortController(), {signal} = new AbortController();
    await one.ask('add', {words: [], limit: null});
    const calls = [one.ask('add', {words: ['a'], limit: null}, signal), one.ask('add', {words: ['b'], limit: null}, abort.signal)];
    // Both calls now stand in the queue. The answer to the first is a task, which cannot run yet.
    for (let turn = 0; turn < 20; turn++) await null;
    abort.abort();
    return [...await Promise.all(calls), (await one.ask('summary', {pixels: ''})).words];
  })).toEqual([1, expect.stringMatching(/abort|drop|cancel/i), ['a']]);
}, 20_000);

test('the recorded policy starts the worker and the module needs that policy', async () => {
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', join(root, 'app'), '--out', site, '--json']);
  expect(built.exitCode, built.stderr.toString()).toBe(0);
  writeFileSync(site + '.json', built.stdout);
  const {found: {policy}} = await staticPublication(site)('/');
  expect(policy).toContain("worker-src 'self'");
  for (const allow of [true, false]) {
    const page = await browser.newPage();
    await page.route('https://app.test/**', route => {
      const path = new URL(route.request().url()).pathname;
      const file = path === '/' ? 'index.html' : path.slice(1);
      const headers = {};
      if (file === 'index.html') {
        headers['Content-Security-Policy'] = allow ? policy : policy.replace(" 'wasm-unsafe-eval'", '');
      }
      return route.fulfill({path: join(site, file), headers});
    });
    await page.goto('https://app.test/');
    const result = await page.evaluate(async script => {
      const library = await import(script);
      return library['local/index.find']({query:'a'}).catch(e => e.message);
    }, script);
    expect(result).toMatch(allow ? /^apple$/ : /Content Security Policy|unsafe-eval/i);
    await page.close();
  }
}, 120_000);

test('a changed module does not run, and a page that has gone offline still calls', async () => {
  const module = scriptIn(site, 'assets/app.*.wasm'), bytes = readFileSync(module);
  const offline = await opened();
  await offline.evaluate(() => one.ask('add', {words: [], limit: null}));
  await offline.route('**/*', route => route.abort());
  expect(await offline.evaluate(() => one.ask('find', {query: 'a'}))).toBe('apple');
  try {
    writeFileSync(module, Buffer.concat([bytes, Buffer.from([0, 1, 0])]));
    const page = await opened();
    expect(await page.evaluate(() => one.ask('find', {query: 'a'}))).toContain('fetch');
  } finally {
    writeFileSync(module, bytes);
  }
}, 20_000);
