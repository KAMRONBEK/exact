// A page rendered for a request, which the browser takes over with its answers (LLP 1153.004 §8).
import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';

const root = resolve(import.meta.dir, '../..'), same = html => html;
const TEXT = 'a</script><!--<script>\u2028b & "c" \\ d', LONG = 'long '.repeat(110000);
const paused = kind => ['shell-forms', 'controls', 'lazy-controls', 'shared-edits', 'stored', 'pending', 'disabled'].includes(kind);
let pause, stream, work, api, site, asked = [], left = 3, held = [], name = 'Lamp 7', kind = 'component', served = 'answered', edit = same;
const listen = async handler => {
  const server = createServer(handler);
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  return {server, origin: 'http://127.0.0.1:' + server.address().port};
};

beforeAll(async () => {
  work = realpathSync(mkdtempSync(join(tmpdir(), 'exact-request-adoption-')));
  api = await listen((request, response) => {
    if (request.method !== 'OPTIONS') asked.push(request.url);
    const [, , what, id, cursor] = request.url.split('/');
    // The server holds an ask for the stock until the stock is not what the page has.
    if (request.headers['if-none-match'] === `"${left}"` && request.headers.prefer) return void held.push([request, response]);
    const value = {product: {name: id > 2 ? name : id, price: 40}, stock: {left}, reviews: cursor === 'two' ? {items: [{text: 'Heavy'}], next: null} : {items: [], next: null}, access: {open: true}, cart: {count: 1}}[what];
    response.writeHead(200, {'content-type': 'application/json', 'access-control-allow-origin': '*', 'access-control-allow-headers': '*', 'access-control-expose-headers': '*', etag: `"${left}"`}).end(JSON.stringify(value));
  });
  const env = {...process.env, EXACT_REQUEST_ADOPTION_OUT: work, EXACT_REQUEST_ADOPTION_ORIGIN: api.origin};
  const build = Bun.spawnSync(['cargo', 'test', '--locked', '-q', '-p', 'exact-static-web', '--test', 'all', 'request_adoption::'], {cwd: root, env, stdout: 'pipe', stderr: 'pipe'});
  assert.equal(build.exitCode, 0, build.stdout.toString() + build.stderr.toString());
  site = await listen(({url}, response) => {
    const {pathname} = new URL(url, 'http://site');
    if (pathname.startsWith('/exact-texts/')) {
      if (kind.endsWith('words')) asked.push(pathname);
      const table = readFileSync(join(work, kind, pathname), 'utf8');
      const body = edit(table);
      if (body === null) return void response.writeHead(404).end();
      return void response.writeHead(200, {'content-type':'application/json'}).end(body);
    }
    if (pathname.endsWith('.wasm')) return void response.writeHead(200, {'content-type': 'application/wasm'}).end(readFileSync(join(work, kind, pathname)));
    if (pathname.endsWith('.wav')) return void response.writeHead(200, {'content-type': 'audio/wav'}).end(readFileSync(join(work, kind, pathname)));
    if (/^\/(regions|assets|drawers|exact-pkg|exact-app-modules)\/|^\/exact-modules\./.test(pathname)) return void response.writeHead(200, {'content-type': 'text/javascript'}).end(edit(readFileSync(join(work, kind, pathname), 'utf8')));
    const [file, published] = pathname === '/' ? [kind + '/index.html', 'index.html'] : /^\/(products|details)\//.test(pathname) ? [kind + '-' + served + '.html', kind.startsWith('shell') ? 'index.html' : 'routes/1.html'] : [];
    if (pathname === '/picture.svg') return void response.writeHead(200, {'content-type': 'image/svg+xml'}).end('<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
    if (!file) return void response.writeHead(404).end();
    const read = name => edit(readFileSync(join(work, name), 'utf8'));
    const policies = JSON.parse(readFileSync(join(work, kind + '-policies.json'), 'utf8'));
    const policy = policies[published];
    assert.ok(policy, kind + ' needs a recorded policy for ' + published);
    response.writeHead(200, {'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store', 'content-security-policy': policy});
    const html = read(served === 'fallback' ? join(kind, published) : file);
    if (!paused(kind)) return void response.end(html);
    const cut = served === 'fallback' ? html.indexOf('<script', html.indexOf('<main')) : html.indexOf('<script type="application/json" data-exact-answers');
    assert.ok(cut >= 0, 'expected a script after the controls');
    pause.then(() => response.end(html.slice(cut)));
    if (!stream) return void response.write(html.slice(0, cut));
    const start = html.lastIndexOf('<input', html.indexOf('aria-label="Later"'));
    assert.ok(start > 0 && start < cut);
    stream.then(() => response.write(html.slice(start, cut)));
    response.write(html.slice(0, start));
  });
}, 600000);
afterAll(() => {
  api?.server.close();
  site?.server.close();
  if (work) rmSync(work, {recursive: true, force: true});
});

async function visit(check, {scripts = true, session = 'component', page: document = 'answered', seed = same, chunk, address = '/products/7', setup} = {}) {
  const context = await (await suiteBrowser(process.env.EXACT_REQUEST_ADOPTION_BROWSER ?? 'chromium')).newContext({javaScriptEnabled: scripts});
  const {promise, resolve: resume} = Promise.withResolvers();
  pause = promise;
  stream = chunk?.promise;
  [kind, served, edit, asked, name] = [session, document, seed, [], 'Lamp 7'];
  try {
    await setup?.(context);
    const page = await context.newPage(), errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    if (session.endsWith('words')) await page.addInitScript(() => {
      window.labels = [];
      new MutationObserver(() => {
        const label = document.querySelector('[data-testid=label]');
        if (label && label.textContent !== window.labels.at(-1)) window.labels.push(label.textContent);
      }).observe(document, {childList: true, subtree: true, characterData: true});
    });
    await page.addInitScript(() => {
      window.blocked = [];
      document.addEventListener('securitypolicyviolation', event => window.blocked.push(event.effectiveDirective));
    });
    // The document clips horizontal overflow. Observe the requested position before clamping.
    if (session === 'public') await page.addInitScript(() => {
      const scroll = Element.prototype.scrollTo;
      Element.prototype.scrollTo = function (...args) {
        if (this === document.scrollingElement) window.openingLeft ??= args[0]?.left;
        return scroll.apply(this, args);
      };
    });
    // The parser has closed the heading, and no script of the page has run.
    await page.addInitScript(() => new MutationObserver((_, observer) => {
      const heading = document.querySelector('h1');
      if (heading?.nextSibling) { observer.disconnect(); window.first = {heading, text: heading.textContent, opacity: getComputedStyle(document.documentElement).opacity}; }
    }).observe(document, {childList: true, subtree: true}));
    const reads = (id, text) => page.waitForFunction(([id, text]) =>
      document.querySelector(`[data-testid="${id}"]`)?.textContent === text, [id, text], {timeout: 5000});
    await page.goto(site.origin + address, {waitUntil: paused(session) ? 'commit' : 'networkidle'});
    const checkPolicy = async () => {
      assert.deepEqual(await page.evaluate(() => window.blocked), [], 'the published policy blocked a resource');
    };
    if (!paused(session)) await checkPolicy();
    await check(page, reads, resume);
    if (paused(session)) await checkPolicy();
    assert.deepEqual(errors, []);
  } finally {
    chunk?.resolve();
    resume();
    await context.close();
  }
}

test('activation keeps edits and media events on elements added by an answer', () => visit(async (page, reads, resume) => {
  await page.getByLabel('Always').press('Space');
  await page.getByLabel('Ready').press('Space');
  await page.getByLabel('Choice').press('b');
  await page.locator('summary').press('Enter');
  await page.getByTestId('pane').evaluate(n => n.scrollTop = 42);
  const field = page.getByLabel('Search');
  await field.pressSequentially('ab');
  await field.press('ArrowLeft');
  await page.waitForFunction(() => document.images.length === 2 && [...document.images].every(n => n.complete), null, {polling: 20});
  const snapshot = () => field.evaluate(n => [
    n.value, n.selectionStart, n.selectionEnd, n === document.activeElement,
    document.querySelector('[aria-label="Ready"]').checked,
    document.querySelector('[aria-label="Always"]').checked,
    document.querySelector('[aria-label="Choice"]').value,
    document.querySelector('details').open, document.querySelector('[data-testid=pane]').scrollTop,
  ]);
  const before = await snapshot();
  assert.deepEqual(before, ['ab', 1, 1, true, true, true, 'b', true, 42]);
  resume();
  await page.waitForLoadState('load');
  assert.deepEqual(await snapshot(), before);
  await page.getByTestId('save').click();
  assert.equal(await page.getByTestId('save').textContent(), 'Saved');
  await reads('always', 'Always true');
  assert.equal(await page.getByTestId('result').textContent(), 'ab true b 1 1');
}, {session: 'controls'}));

test('a press keeps the choice recorded before it', () => visit(async (page, reads, resume) => {
  await page.getByLabel('Ready').press('Space');
  await page.getByRole('button', {name: 'Count'}).press('Enter');
  resume();
  await reads('count', 'Count 1');
  await reads('result', ' true a 1 1');
}, {session: 'controls'}));

test('a deferred script keeps an edit on a field added by the answer', () => visit(async (page, reads, resume) => {
  await page.getByLabel('Draft').fill('ab');
  resume();
  await reads('draft', 'ab/');
}, {session: 'lazy-controls'}));

test('a pending branch keeps an early edit in a sibling field', () => visit(async (page, reads, resume) => {
  const note = page.getByLabel('Note');
  await note.fill('written');
  resume();
  await reads('name', 'Lamp 7');
  assert.equal(await note.inputValue(), 'written');
  assert.equal(await page.getByTestId('note').textContent(), 'written');
}, {session: 'pending', page: 'fallback'}));

test('a press before the next field arrives reads its initial value', () => {
  const chunk = Promise.withResolvers();
  return visit(async (page, reads, resume) => {
    await page.getByRole('button', {name: 'Snapshot'}).press('Space');
    chunk.resolve();
    await page.getByLabel('Later').fill('edited');
    resume();
    await page.waitForLoadState('networkidle');
    assert.equal(await page.getByTestId('sent').textContent(), 'initial');
    assert.equal(await page.getByLabel('Later').inputValue(), 'edited');
  }, {session: 'shell-forms', chunk});
}, 30000);

test('early login submits each field once even when focus moves', () => visit(async (page, reads, resume) => {
  await page.locator('form>button[hidden][type=submit]').waitFor({state: 'attached'});
  await page.getByLabel('Name', {exact: true}).press('Enter');
  await page.getByLabel('Password').press('Enter');
  await page.getByLabel('Message').focus();
  resume();
  await page.waitForLoadState('networkidle');
  assert.equal(await page.getByTestId('sent').textContent(), 'NP');
}, {session: 'shell-forms'}), 30000);

test('early submit skips a field disabled by an earlier press', () => visit(async (page, reads, resume) => {
  await page.getByRole('button', {name: 'Lock'}).press('Space');
  const field = page.getByLabel('Message');
  await field.press('Enter');
  resume();
  await page.waitForLoadState('networkidle');
  assert.ok(await field.isDisabled());
  assert.equal(await page.getByTestId('sent').textContent(), '');
}, {session: 'shell-forms'}), 30000);

test('early submit warns when the command needs a more recent press', () => visit(async (page, reads, resume) => {
  const warnings = [];
  page.on('console', message => {
    if (message.type() === 'warning' && message.text().includes('needs a more recent press')) warnings.push(message.text());
  });
  const field = page.getByLabel('Copy');
  await field.press('Enter');
  await page.getByLabel('Mixed').press('Enter');
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'userActivation', {value: {isActive: false}});
    navigator.clipboard.writeText = async () => { window.copied = true; };
  });
  resume();
  await page.waitForLoadState('networkidle');
  assert.equal(await page.getByTestId('sent').textContent(), 'N');
  assert.equal(warnings.length, 1);
  assert.equal(await page.evaluate(() => !!window.copied), false);
}, {session: 'shell-forms'}), 30000);

test('a refused shell URL releases the early submit listener', () => visit(async (page, reads, resume) => {
  const field = await page.getByLabel('Message').elementHandle();
  resume();
  await page.waitForLoadState('networkidle');
  assert.equal(JSON.parse(await page.locator('body').textContent()).reason, 'Utf8');
  assert.ok(await field.evaluate(input => {
    const form = document.body.appendChild(input.parentElement);
    return form.dispatchEvent(new Event('submit', {bubbles: true, cancelable: true}));
  }));
}, {session: 'shell-forms', address: '/products/%FF'}), 30000);

for (const [session, when, gestures] of [
  ['shared-edits', 'before the shared boot', ['Keep', 'Enter']],
  ['pending', 'on a control added by an answer', ['Keep', 'Enter']],
  ['disabled', 'on a control enabled by an answer', ['Keep', 'Enter']]
]) for (const gesture of gestures) test(gesture + ' ' + when + ' keeps the draft without navigating', () => visit(async (page, reads, resume) => {
  const field = page.getByLabel('Draft');
  await field.fill('ab');
  // WebKit can defer animation frames until the parser resumes. Space activates the button now.
  if (gesture === 'Keep') await page.getByRole('button', {name: 'Keep'}).press('Space');
  else {
    await page.evaluate(() => window.addEventListener('submit', e => window.submission = e, {capture: true, once: true}));
    await field.press('Enter');
    assert.equal(await page.evaluate(() => window.submission?.defaultPrevented), true);
  }
  await field.fill('cd');
  resume();
  await page.waitForLoadState('networkidle');
  assert.equal(await page.getByTestId('draft').textContent(), 'cd/ab');
}, {session}), 30000);

test('the published fallback keeps a route choice but skips a resource choice', () => visit(async (page, reads, resume) => {
  await page.getByLabel('Here').press('Space');
  await page.getByLabel('Child').press('Space');
  await page.getByLabel('Available').press('Space');
  resume();
  await page.waitForLoadState('networkidle');
  assert.equal(await page.getByTestId('here').textContent(), 'Here true');
  assert.equal(await page.getByTestId('child').textContent(), 'Child true');
  assert.equal(await page.getByTestId('available').textContent(), 'Available false');
}, {session: 'controls', page: 'fallback'}), 30000);

test('a press waiting for a shared script reads the draft at the press', () => visit(async (page, reads, resume) => {
  const loading = Promise.withResolvers(), start = Promise.withResolvers();
  await page.route('**/regions/**', async route => {
    loading.resolve();
    await start.promise;
    await route.continue();
  });
  resume();
  try {
    await loading.promise;
    const field = page.getByLabel('Draft');
    await field.fill('ab');
    await page.getByText('Keep', {exact: true}).click();
    await field.fill('cd');
    await field.press('Enter');
    await field.fill('ef');
  } finally {
    start.resolve();
  }
  await page.waitForLoadState('networkidle');
  assert.equal(await page.getByTestId('draft').textContent(), 'ef/abcd');
}, {session: 'shared-edits'}), 30000);

test('a reload ignores text restored without an edit in an answer-added field', () => visit(async (page, reads, resume) => {
  resume();
  await page.waitForLoadState('load');
  const field = page.getByLabel('Draft');
  await field.fill('saved');
  await reads('draft', 'saved/');
  const reload = Promise.withResolvers();
  pause = reload.promise;
  try {
    await page.reload({waitUntil: 'commit'});
    // Browsers can restore text during parsing without sending an input event.
    await field.evaluate(n => n.value = 'restored');
  } finally {
    reload.resolve();
  }
  await page.waitForLoadState('load');
  assert.equal(await field.inputValue(), 'saved');
}, {session: 'stored'}));

async function opens(page, reads) {
  assert.deepEqual(asked, [], 'the browser asks for nothing it was sent');
  await reads('name', 'Lamp 7');
  await reads('left', '3 left');
  assert.equal(await page.evaluate(() => window.first.text), 'Lamp 7', 'the document shows the answer');
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')), 'the page keeps its nodes');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  assert.equal(await page.locator('[data-exact-answers]').count(), 0);
  assert.deepEqual(asked, []);
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')), 'the page keeps its nodes');
}

const again = ['/api/product/7', '/api/stock/7'];
for (const [session, asks] of Object.entries({component: again, root: again, lazy: again, shared: again, split: again, told: again, shell: again, 'shell-split': again, 'shell-guarded-split': again, 'shell-guarded': ['/api/product/1', '/api/product/2', ...again], guarded: ['/api/product/1', '/api/product/2', ...again]})) {
  test(session + ': a press works on the page that arrived, and a link leads away and back', () => visit(async (page, reads) => {
    await opens(page, reads);
    await page.locator('[data-testid="back"]').click();
    await page.waitForFunction(() => location.pathname === '/');
    name = 'Lamp 8';
    await page.locator('[data-testid="open"]').click();
    await reads('name', 'Lamp 8');
    await reads('left', '3 left');
    assert.deepEqual(asked.toSorted(), asks, 'a later visit asks for itself');
  }, {session}), 30000);
}

test('a request page observes its scroll box and reveals its last item', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Lamp 7');
  const box = page.locator('#items');
  await reads('size', '150');
  await reads('visible', 'outside');
  assert.equal(await box.evaluate(e => e.scrollTop), 0);
  await page.getByRole('button', {name: 'Nudge'}).click();
  await page.waitForFunction(() => document.querySelector('#items').scrollTop === 10);
  await page.getByRole('button', {name: 'Reveal'}).click();
  await reads('result', 'arrived');
  await reads('visible', 'inside');
  assert.ok(await box.evaluate(e => e.scrollTop > 10));
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')));
  assert.deepEqual(asked, []);
}, {session: 'scroll'}), 30000);

// Each button runs one command. Stand-ins record the calls that open a system surface.
const help = 'https://help.example/';
const outside = async context => {
  await context.route(help, route => route.fulfill({contentType: 'text/plain', body: 'Help'}));
  const clip = readFileSync(join(import.meta.dir, 'fixtures/video-part/assets/numbers.mp4'));
  // A browser seeks only in a file that it can read by range.
  await context.route(help + 'clip.mp4', route => {
    const start = Number(/\d+/.exec(route.request().headers().range)?.[0] ?? 0);
    const range = `bytes ${start}-${clip.length - 1}/${clip.length}`;
    return route.fulfill({status: 206, contentType: 'video/mp4', headers: {'accept-ranges': 'bytes', 'content-range': range}, body: clip.subarray(start)});
  });
};
test('a request page runs each browser command from a button', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Lamp 7');
  await page.evaluate(() => {
    window.calls = [];
    const record = (target, name, answer) => Object.defineProperty(target, name, {configurable: true, value(...args) {
      window.calls.push([name, this?.id || '', ...args]);
      return answer;
    }});
    record(Navigator.prototype, 'share', Promise.resolve());
    record(Navigator.prototype, 'vibrate', true);
    record(Clipboard.prototype, 'writeText', Promise.resolve());
    record(HTMLInputElement.prototype, 'showPicker');
    let picture = null;
    Object.defineProperty(Document.prototype, 'pictureInPictureEnabled', {value: true});
    Object.defineProperty(Document.prototype, 'pictureInPictureElement', {get: () => picture});
    HTMLVideoElement.prototype.requestPictureInPicture = async function () { picture = this; };
    Document.prototype.exitPictureInPicture = async () => { picture = null; };
    record(AudioBufferSourceNode.prototype, 'start');
  });
  const press = name => page.getByRole('button', {name, exact: true}).click();
  const calls = async (name, ...args) => {
    await page.waitForFunction(name => window.calls.some(call => call[0] === name), name);
    const seen = await page.evaluate(() => window.calls.splice(0));
    assert.deepEqual(seen, [[name, ...args]]);
  };
  const holds = (check, arg) => page.waitForFunction(check, arg, {timeout: 5000});
  const opens = async name => {
    const [tab] = await Promise.all([page.context().waitForEvent('page'), press(name)]);
    await tab.waitForLoadState();
    const shown = [new URL(tab.url()).href, await tab.evaluate(() => document.body.innerText)];
    await tab.close();
    return shown;
  };
  assert.deepEqual(await opens('openURL'), [help, 'Help']);
  assert.match((await opens('showFile')).join(' '), /^blob:.* Lamp 7$/);
  assert.equal((await opens('openWindow'))[0], site.origin + '/');
  await press('share');
  await calls('share', '', {title: 'Lamp', url: site.origin + '/products/7'});
  await press('copyText');
  await calls('writeText', '', 'Lamp 7');
  await press('haptic');
  await calls('vibrate', '', 5);
  await press('showPicker');
  await calls('showPicker', 'day');
  await press('saveFile');
  await holds(() => window.saved?.join() === 'app:/data/lamp.txt,Lamp.txt');
  await press('playSound');
  await holds(() => window.calls.some(([name]) => name === 'start'));

  await press('setScheme');
  await holds(() => getComputedStyle(document.documentElement).colorScheme === 'dark');
  await press('setLocale');
  await reads('greeting', 'Hallo');
  await press('setRootFontSize');
  await holds(() => getComputedStyle(document.documentElement).fontSize === '20px');

  const range = (...want) => holds(want => {
    const field = document.getElementById('line');
    return [field.value, field.selectionStart, field.selectionEnd].join() === want.join();
  }, want);
  await press('focus');
  await holds(() => document.activeElement.id === 'line');
  // A pointer would move the focus and the selection itself.
  const activate = name => page.getByRole('button', {name, exact: true}).evaluate(button => button.click());
  await activate('blur');
  await holds(() => document.activeElement === document.body);
  await page.evaluate(() => getSelection().selectAllChildren(document.querySelector('h1')));
  await activate('removeAllRanges');
  await holds(() => getSelection().rangeCount === 0);
  await press('selectText');
  await range('one two', 0, 7);
  await press('setSelectionRange');
  await range('one two', 1, 3);
  await press('setRangeText');
  await holds(() => document.getElementById('line').value === '1 two');
  await page.getByLabel('Note').selectText();
  await press('format');
  await holds(() => document.getElementById('note').value === '**one two**');

  const shown = (id, state, want) => holds(([id, state, want]) => document.getElementById(id).matches(state) === want, [id, state, want]);
  await press('showPopover');
  await shown('tip', ':popover-open', true);
  await press('hidePopover');
  await shown('tip', ':popover-open', false);
  await press('togglePopover');
  await shown('tip', ':popover-open', true);
  await press('togglePopover');
  await shown('tip', ':popover-open', false);
  await press('showModal');
  await shown('sheet', ':modal', true);
  await press('close');
  await shown('sheet', ':modal', false);

  await press('requestFullscreen');
  await holds(() => document.fullscreenElement?.id === 'panel');
  await activate('exitFullscreen');
  await holds(() => !document.fullscreenElement);

  await press('fastSeek');
  await holds(() => document.getElementById('clip').currentTime === 3);
  await press('requestPictureInPicture');
  await holds(() => document.pictureInPictureElement?.id === 'clip');
  await press('exitPictureInPicture');
  await holds(() => !document.pictureInPictureElement);

  await press('motion');
  await reads('presses', '1');
  await page.getByRole('button', {name: 'stopPropagation'}).click({button: 'right'});
  await page.getByRole('link', {name: 'preventDefault'}).click();
  await reads('presses', '1');
  assert.equal(new URL(page.url()).pathname, '/products/7');
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')));
  assert.deepEqual(asked, []);

  await press('openURL here');
  await page.waitForURL(help);
}, {session: 'commands', setup: outside}), 60000);

test('buttons of a request page without state share, open a link and refresh', () => visit(async (page, reads) => {
  await page.evaluate(() => {
    Navigator.prototype.share = async data => { window.shared = data; };
  });
  const press = name => page.getByRole('button', {name}).click();
  await press('Share');
  await page.waitForFunction(() => window.shared);
  assert.deepEqual(await page.evaluate(() => window.shared), {title: 'Lamp 7', url: site.origin + '/products/7'});
  const [tab] = await Promise.all([page.context().waitForEvent('page'), press('Help')]);
  await tab.waitForURL(help);
  await tab.close();
  assert.deepEqual(asked, []);
  name = 'Lamp 8';
  await press('Refresh');
  await reads('name', 'Lamp 8');
  assert.deepEqual(asked, ['/api/product/7']);
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')));
}, {session: 'stateless', setup: outside}), 30000);

test('scripts in files keep the rows that an answer added', () => visit(async (page, reads) => {
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  for (const id of ['more-1', 'more-2']) await reads(id, id.slice(-1));
  assert.ok(await page.evaluate(() => window.row.isConnected), 'the page keeps its rows');
  assert.equal(await page.locator('[data-testid^="more-"]').count(), 2);
  assert.deepEqual(asked, []);
}, {session: 'split-list', setup: context => context.addInitScript(() => new MutationObserver((_, observer) => {
  window.row = document.querySelector('[data-testid="more-1"]');
  if (window.row) observer.disconnect();
}).observe(document, {childList: true, subtree: true}))}), 30000);

test('a canvas draws the answer of the document and then the state of the page', () => visit(async (page, reads) => {
  const red = x => page.waitForFunction(x => {
    const canvas = document.querySelector('canvas canvas, [aria-label="Price"] canvas, canvas[aria-label="Price"]');
    const pixel = at => [...canvas.getContext('2d').getImageData(at * canvas.width / 120, canvas.height / 2, 1, 1).data].join();
    return canvas?.width && pixel(x - 5) === '255,0,0,255' && pixel(x + 5) === '0,0,0,0';
  }, x, {timeout: 5000});
  await red(40);
  assert.equal(await page.evaluate(() => window.first.text), 'Lamp 7');
  await page.locator('[data-testid="widen"]').click();
  await red(100);
  assert.ok(await page.evaluate(() => window.first.heading.isConnected), 'the page keeps its nodes');
  assert.deepEqual(asked, []);
}, {session: 'drawing'}), 30000);

test('a guard, a keyed family and `current` start from the answers', () => visit(async (page, reads) => {
  await opens(page, reads);
  await reads('more-2', '2');
  await reads('current', 'current');
}, {session: 'guarded'}), 30000);

for (const session of ['shared', 'split']) {
  test('a press sends a mutation from a page whose scripts are shared: ' + session, () => visit(async (page, reads) => {
    await opens(page, reads);
    await page.locator('[data-testid="buy"]').click();
    await reads('buy', 'Bag 1');
    assert.deepEqual(asked, ['/api/cart/7']);
    assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')), 'the page keeps its nodes');
  }, {session}), 30000);
}

test('a page starts with the window, the clock, kept state and a timer of its reader', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Lamp 7');
  for (const [id, text] of [['name', 'Lamp 7'], ['left', '3 left'], ['price', '40 EUR'], ['offer', 'offer EUR'], ['window', 'wide'], ['ticks', 'ticking'], ['near', 'near 3'], ['rest', 'rest 3'], ['small', 'not small'], ['sizes', '2 sizes'], ['clock', await page.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone)]]) await reads(id, text);
  assert.deepEqual(asked.toSorted(), ['/api/stock/1280', '/api/stock/large', '/api/stock/rest', '/api/stock/wide'], 'the browser asks for what depends on its window');
  assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')), 'the page keeps its nodes');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await page.locator('[data-testid="dollars"]').click();
  await reads('price', '40 USD');
  await reads('offer', 'offer USD');
  asked = [];
  await page.reload({waitUntil: 'networkidle'});
  for (const [id, text] of [['name', 'Lamp 7'], ['price', '40 USD'], ['offer', 'offer USD'], ['ticks', 'ticking']]) await reads(id, text);
  assert.deepEqual(asked.toSorted(), ['/api/stock/1280', '/api/stock/USD', '/api/stock/large', '/api/stock/rest', '/api/stock/wide'], 'the browser asks for the units that it stored');
}, {session: 'platform'}), 30000);

for (const session of ['paged', 'shell-paged']) test('a list opens with the first page of the document, and a press asks for the next one: ' + session, () => visit(async (page, reads) => {
  await opens(page, reads);
  await reads('count', '2 reviews');
  await reads('more', 'More');
  await page.locator('[data-testid="more"]').click();
  await reads('count', '3 reviews');
  await reads('more', 'End');
  await page.locator('[data-testid="more"]').click();
  await reads('count', '3 reviews');
  assert.deepEqual(asked, ['/api/reviews/7/two']);
}, {session}), 30000);

for (const session of ['live', 'shell-live']) test('a live read shows the answer of the document, and its next ask waits for another one: ' + session, () => visit(async (page, reads) => {
  try {
    await reads('left', '3 left');
    for (let i = 0; i < 100 && !held.length; i++) await Bun.sleep(50);
    assert.deepEqual(asked, ['/api/stock/7'], 'one ask, which the server holds');
    left = 2;
    for (const [, response] of held.splice(0)) response.writeHead(200, {'content-type': 'application/json', 'access-control-allow-origin': '*', 'access-control-expose-headers': '*', etag: '"2"'}).end('{"left":2}');
    await reads('left', '2 left');
    assert.ok(await page.evaluate(() => window.first.heading === document.querySelector('h1')), 'the page keeps its nodes');
  } finally {
    left = 3;
    held = [];
  }
}, {session}), 30000);

test('Markdown from the document is drawn without another request', () => visit(async (page, reads) => {
  await reads('name', '**Lamp** 7');
  await reads('marked', 'Lamp 7');
  assert.equal(await page.locator('[data-testid="marked"] *').first().evaluate(node => getComputedStyle(node).fontWeight), '700');
  assert.deepEqual(asked, []);
}, {session: 'markdown'}), 30000);

for (const scripts of [false, true]) test('only the images that the page shows are preloaded, with scripts: ' + scripts, () => visit(async page => {
  const links = page.locator('head link[rel="preload"][as="image"]');
  assert.deepEqual(await links.evaluateAll(all => all.map(link => new URL(link.href).pathname)), ['/sale.png', '/photo-40.png']);
  assert.deepEqual(asked.toSorted(), ['/photo-40.png', '/sale.png']);
}, {session: 'hero', scripts}), 30000);

const stored = page => page.evaluate(() => Object.keys(localStorage).filter(key => key.startsWith('exact:kept:')).length);
test('the next visit starts with an answer that the document gave', () => visit(async (page, reads) => {
  await opens(page, reads);
  assert.equal(await stored(page), 1);
  // The next document leaves the answer to the browser, which has no connection.
  served = 'long';
  await page.route(api.origin + '/**', route => route.abort());
  await page.goto(site.origin + '/products/7', {waitUntil: 'networkidle'});
  assert.equal(await page.evaluate(() => window.first.text), '');
  await reads('name', 'Lamp 7');
}, {session: 'kept'}), 30000);

test('the browser stores no answer that its header forbids', () => visit(async (page, reads) => {
  await opens(page, reads);
  assert.equal(await stored(page), 0);
}, {session: 'kept', page: 'private'}), 30000);

for (const session of ['guarded', 'shell-guarded', 'shell-guarded-split']) test('a guarded page of another address stays out of sight until its guard is asked: ' + session, () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.opacity), '0');
  await reads('name', 'Lamp 7');
  assert.ok(asked.includes('/api/product/8'), 'the browser asks for the page of its address');
  assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).opacity), '1');
}, {session, address: '/products/8'}), 30000);

for (const [document, address, session = 'guarded'] of [['answered', '/products/7'], ['bare', '/products/7?'], ['linked', '/products/7?utm_source=mail'], ['answered', '/products/7', 'shell-guarded'], ['answered', '/products/7', 'shell-guarded-split']]) {
  test('a guarded page shows at its own address before any script of it runs: ' + session + ' ' + address, () => visit(async (page, reads) => {
    assert.equal(await page.evaluate(() => window.first.opacity), '1');
    await opens(page, reads);
  }, {session, page: document, address}), 30000);
}

test('a guard has its answer at any length', () => visit(opens, {session: 'guarded', page: 'wide'}), 30000);

test('the title and the description are those of the settled page', () => visit(async (page, reads) => {
  const head = () => page.evaluate(() => [document.title, [...document.querySelectorAll('meta[name="description"]')].map(meta => meta.content)]);
  assert.deepEqual(await head(), ['Lamp 7', ['About Lamp 7']]);
  await opens(page, reads);
  assert.deepEqual(await head(), ['Lamp 7', ['About Lamp 7']]);
}, {session: 'told'}), 30000);

for (const [document, shown] of [['failed', 'Sold out:Sold out'], ['broken', 'error:']]) {
  test('the browser keeps the reason of a failure: ' + document, () => visit(async (page, reads) => {
    await reads('left', shown);
    await page.locator('[data-testid="save"]').click();
    await reads('save', 'Saved');
    await reads('left', shown);
    assert.deepEqual(asked, []);
  }, {session: 'told', page: document}), 30000);
}

test('a refresh asks once, for its own resource', () => visit(async (page, reads) => {
  name = 'Lamp 7b';
  await page.locator('[data-testid="again"]').click();
  await reads('name', 'Lamp 7b');
  assert.deepEqual(asked, ['/api/product/7']);
}), 30000);

test('an answer arrives unchanged', () => visit(async page => {
  assert.deepEqual(asked, []);
  assert.equal(await page.locator('h1').evaluate(node => node.textContent), TEXT);
}, {page: 'text'}), 30000);

for (const session of ['component', 'lazy', 'shared', 'split', 'shell', 'shell-split']) test('the browser asks for an answer that is too long to send twice: ' + session, () => {
  return visit(async (page, reads) => {
    await reads('left', '3 left');
    assert.deepEqual(asked, ['/api/product/7']);
    assert.equal(await page.evaluate(() => window.first.text), '');
    await reads('name', 'Lamp 7');
  }, {page: 'long', session});
}, 30000);

for (const document of ['failed', 'broken']) test('a failed answer stays failed until a refresh: ' + document, () => visit(async (page, reads) => {
  assert.deepEqual(asked, []);
  await reads('left', 'Ask in the shop');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('left', 'Ask in the shop');
  assert.deepEqual(asked, []);
}, {page: document}), 30000);

const details = {session: 'public', address: '/details/7'};
const kept = page => page.evaluate(() => window.first.heading === document.querySelector('h1'));
test('a page keeps the answer of its host, and only a refresh or another visit calls app.ts', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Host 7');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('title', 'Host 7');
  assert.ok(await kept(page), 'the page keeps its nodes');
  await page.locator('[data-testid="again"]').click();
  await reads('title', 'Browser 7');
  assert.ok(await kept(page), 'the page keeps its nodes');
  await page.locator('[data-testid="back"]').click();
  await page.locator('[data-testid="open"]').click();
  await reads('title', 'Browser 7');
}, details), 30000);

test('Back restores the reader’s place over the offset from the public answer', () => visit(async (page, reads) => {
  await reads('title', 'Host 7');
  assert.ok(await kept(page));
  assert.equal(await page.evaluate(() => scrollY), 120);
  assert.equal(await page.evaluate(() => window.openingLeft), 24);
  await page.evaluate(() => scrollTo(0, 640));
  await page.goto(site.origin + '/');
  await page.goBack();
  await reads('title', 'Host 7');
  await page.waitForFunction(() => scrollY === 640, null, {timeout: 5000});
  assert.ok(await kept(page));
}, details), 30000);

test('a wrong hash in the published policy blocks a script and fails the visit', async () => {
  const file = join(work, 'public-policies.json'), original = readFileSync(file, 'utf8');
  const policies = JSON.parse(original), route = 'routes/1.html';
  policies[route] = policies[route].replace(/'sha256-[^']+'/, "'sha256-" + 'A'.repeat(43) + "='");
  try {
    writeFileSync(file, JSON.stringify(policies));
    await assert.rejects(visit(() => {}, details), /the published policy blocked a resource/);
  } finally {
    writeFileSync(file, original);
  }
}, 30000);

test('a mixed page keeps the public answer and reads notification status on the list', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Host 7');
  await reads('title', 'Host 7');
  assert.ok(await kept(page));
  await page.locator('[data-testid="again"]').click();
  await reads('title', 'Browser 7');
  await page.locator('[data-testid="back"]').click();
  const permission = await page.evaluate(() => globalThis.Notification?.permission);
  await reads('permission', permission === 'default' ? 'prompt' : permission ?? 'denied');
}, {...details, session: 'public-mixed'}), 30000);

test('a failed read of the host stays failed until a refresh', () => visit(async (page, reads) => {
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('state', 'No answer');
  await page.locator('[data-testid="again"]').click();
  await reads('title', 'Browser 7');
  await reads('state', 'Answered');
}, {...details, page: 'failed'}), 30000);

for (const [session, costs] of [['public-keyed', '100 200'], ['public-part', '0.9999995 0.9999995']]) test('each item of a list has the answer of the host, or else of app.ts: ' + session, () => visit(async (page, reads) => {
  await reads('costs', costs);
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('costs', costs);
  await reads('title', 'Host 7');
  assert.ok(await kept(page), 'the page keeps its nodes');
}, {...details, session}), 30000);

for (const session of ['public-paged', 'public-stream', 'public-shared']) test('the browser asks app.ts for what no host can answer: ' + session, () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), '');
  await reads('title', 'Browser 7');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  assert.ok(await kept(page), 'the page keeps its nodes');
}, {...details, session}), 30000);

test('a list of the host opens with its first page, and app.ts answers the next one', () => visit(async (page, reads) => {
  assert.equal(await page.evaluate(() => window.first.text), 'Host 7');
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('title', 'Host 7');
  assert.ok(await kept(page), 'the page keeps its nodes');
  await page.locator('[data-testid="more"]').click();
  await reads('title', 'Host 7 Browser two');
  await reads('more', 'End');
}, {...details, session: 'public-pages'}), 30000);

test('a guard has the answer of its host, and app.ts is not called', () => visit(async (page, reads) => {
  assert.deepEqual(await page.evaluate(() => [window.first.text, window.first.opacity]), ['Host 7', '1']);
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('title', 'Host 7');
  assert.ok(await kept(page), 'the page keeps its nodes');
}, {...details, session: 'public-guarded'}), 30000);

for (const [session, id, text, options = {}] of [
  ['numbered', 'left', 'Ask in the shop'],
  ['numbered-with', 'left', 'Ask in the shop'],
  ['numbered-paged', 'left', 'Ask in the shop'],
  ['numbered-pages', 'count', 'No reviews'],
  ['public-numbered', 'cost', 'No price', details],
  ['public-numbered-members', 'cost', 'true 0 1', details],
  ['public-numbered-paged', 'cost', 'No price', details],
  ['public-numbered-pages', 'cost', 'No price', details],
]) test('the browser does not ask for a read that failed for its argument: ' + session, () => visit(async (page, reads) => {
  await reads(id, text);
  for (const saved of ['Saved', 'Save']) {
    await page.locator('[data-testid="save"]').click();
    await reads('save', saved);
  }
  await reads(id, text);
  assert.ok(await kept(page), 'the page keeps its nodes');
  assert.deepEqual(asked, []);
}, {...options, session}), 30000);

test('the answer to none is stale for a non-finite number', () => visit(async (page, reads) => {
  await reads('cost', '1 true false');
  await page.getByTestId('again').click();
  await reads('title', 'Browser 7');
  assert.equal(await page.getByTestId('cost').textContent(), '1 false true');
  await page.getByTestId('again').click();
  await reads('cost', '9 true false');
}, {...details, session: 'public-optional'}), 30000);

test('a press commits when its read fails for a number that is not finite', () => visit(async (page, reads) => {
  await Promise.all([
    page.waitForResponse(response => response.url().endsWith('/api/product/7')),
    page.getByTestId('again').click(),
  ]);
  await page.locator('[data-testid="save"]').click();
  await reads('save', 'Saved');
  await reads('left', 'Ask in the shop');
  assert.deepEqual(asked, ['/api/product/7']);
}, {session: 'numbered-later'}), 30000);

for (const session of ['public', 'public-numbered', 'public-numbered-members', 'public-numbered-pages'])
  test('a page at another address calls app.ts only with valid arguments: ' + session, () => visit(async (page, reads) => {
    await reads('title', 'Browser 8');
    if (session !== 'public') await reads('cost', session.endsWith('members') ? 'true 0 9' : 'No price');
    await page.getByTestId('save').click();
    await reads('save', 'Saved');
  }, {session, address: '/details/8'}), 30000);

const stale = html => html.replace(/ data-exact-plan="\w+"/, ' data-exact-plan="0"');
test('a rejected answer leaves only unconditional choices to replay', () => visit(async (page, reads, resume) => {
  await page.getByLabel('Always').press('Space');
  await page.getByLabel('Available').press('Space');
  resume();
  await page.waitForLoadState('networkidle');
  assert.deepEqual(asked.toSorted(), again);
  await reads('always', 'Always true');
  assert.equal(await page.getByTestId('available').textContent(), 'Available false');
}, {session: 'controls', seed: stale}));

for (const [what, seed, address, session] of [
  ['another plan', stale],
  ['another plan in a lazy script', stale, undefined, 'lazy'],
  ['another address', same, '/products/8'],
  ['another address in a lazy script', same, '/products/8', 'lazy'],
  ['another plan in a shared script', stale, undefined, 'shared'],
  ['another plan in a split script', stale, undefined, 'split'],
  ['another address in a shared script', same, '/products/8', 'shared'],
  ['another address in a split script', same, '/products/8', 'split'],
  ['another plan in a client shell', stale, undefined, 'shell'],
  ['another address in a client shell', same, '/products/8', 'shell'],
  ['another address in a split client shell', same, '/products/8', 'shell-split'],
]) {
  test('a page with the answers of ' + what + ' starts as a client page', () => visit(async (page, reads) => {
    name = 'Lamp 9';
    await page.reload({waitUntil: 'networkidle'});
    await reads('name', 'Lamp 9');
    assert.deepEqual(asked.length, 4);
    if (address && ['shared', 'split'].includes(session)) await reads('id', 'No. 8');
    await page.locator('[data-testid="save"]').click();
    await reads('save', 'Saved');
  }, {seed, address, session}), 30000);
}

test('the seed "the answers left out" is refused', () => visit(async (page, reads) => {
  await assert.rejects(opens(page, reads), /asks for nothing/);
  assert.equal(asked.length, 2);
}, {seed: html => html.replace(/<script type="application\/json" data-exact-answers[^]*?<\/script>/, '')}), 30000);

test('the seed "a view mounted anew" is refused', () => visit(async (page, reads) => {
  await page.locator('h1').evaluate(node => node.replaceWith(node.cloneNode(true)));
  await assert.rejects(opens(page, reads), /keeps its nodes/);
}), 30000);

test('the seed "a read that does not find its answer" calls app.ts', () => visit((_, reads) => reads('title', 'Browser 7'),
  {...details, seed: text => text.replace(String.raw`"[\"7\"]":`, String.raw`"[\"8\"]":`)}), 30000);

for (const session of ['words', 'shell-words', 'linked-words']) {
  test(session + ' keeps the request language until the reader chooses another', () => visit(async (page, reads) => {
    const languages = () => asked.filter(path => path.startsWith('/exact-texts/')).map(path => path.split('/')[2].split('.')[0]);
    assert.deepEqual(await page.evaluate(() => window.labels), ['Deutscher Text']);
    assert.ok(await page.getByTestId('label').isVisible());
    assert.equal(await page.locator('html').getAttribute('lang'), 'de');
    assert.deepEqual([...new Set(languages())], ['de']);
    assert.deepEqual(asked.filter(path => !path.startsWith('/exact-texts/')), []);
    const press = name => page.getByRole('button', {name}).click();
    await press('English');
    await reads('label', 'English label');
    const loaded = [...languages()];
    assert.deepEqual([...new Set(loaded)], ['de', 'en']);
    await press('Deutsch');
    await reads('label', 'Deutscher Text');
    assert.deepEqual(languages(), loaded);
  }, {session}), 30000);
}

test('an opening page keeps the answered text if the language file has changed', () => visit(async page => {
  assert.deepEqual(await page.evaluate(() => window.labels), ['Deutscher Text']);
  assert.equal(await page.getByTestId('label').isVisible(), true);
  assert.deepEqual(asked, ['/exact-texts/de.json']);
}, {session: 'words', seed: text => {
  if (!text.startsWith('{') || !text.includes('Deutscher Text')) return text;
  return JSON.stringify({label: 'Later edition'});
}}), 30000);

test('an older request page refuses a language file from another build', () => visit(async (page, reads) => {
  const failed = page.waitForEvent('console', message => message.text().includes('Exact texts did not load'));
  await page.getByRole('button', {name: 'English'}).click();
  await failed;
  await reads('label', 'Deutscher Text');
  assert.equal(await page.locator('html').getAttribute('lang'), 'de');
}, {session: 'words', seed: text => {
  if (!text.startsWith('{') || !text.includes('English label')) return text;
  return JSON.stringify({...JSON.parse(text), ['\x1fplan']: 'other'});
}}), 30000);

for (const session of ['words', 'shell-words', 'linked-words']) {
  test(session + ' shows the path-only answer when its language file is gone', () => visit(async page => {
    assert.deepEqual(await page.evaluate(() => window.labels), ['English label']);
    assert.ok(await page.getByTestId('label').isVisible());
    assert.equal(asked.length, 1);
    const retries = await page.evaluate(async () => {
      const urls = [];
      window.fetch = url => { urls.push(url); return new Promise(() => {}); };
      dispatchEvent(new Event('online'));
      await Promise.resolve();
      return urls;
    });
    assert.deepEqual(retries, []);
  }, {session, page: 'bare', seed: text => text.startsWith('{') ? null : text}), 30000);
}

test('a path-only answer stays visible on a language version mismatch', () => visit(async page => {
  assert.deepEqual(await page.evaluate(() => window.labels), ['English label']);
  assert.ok(await page.getByTestId('label').isVisible());
  assert.deepEqual(asked, ['/exact-texts/en.json']);
}, {session: 'words', page: 'bare', seed: text => text.startsWith('{') ? '{}' : text}), 30000);

for (const session of ['words', 'shell-words', 'linked-words']) {
  for (const tag of ['en', 'de']) {
    test(session + ' shows a path-only answer during a language fetch only if it matches ' + tag, () => visit(async page => {
      await page.waitForFunction(() => window.waiting);
      assert.equal(await page.getByTestId('label').isVisible(), tag === 'en');
    }, {session, page: 'bare', setup: context => context.addInitScript(tag => {
      Object.defineProperty(navigator, 'languages', {value: [tag]});
      const fetch = window.fetch;
      window.fetch = (...args) => {
        if (!String(args[0]).startsWith('/exact-texts/')) return fetch(...args);
        window.waiting = true;
        return new Promise(() => {});
      };
    }, tag)}), 30000);
  }
}

test('a linked home page adopts the browser language', () => visit(async page => {
  assert.equal(await page.locator('html').getAttribute('lang'), 'de');
  assert.equal(await page.getByTestId('label').innerText(), 'Deutscher Text');
}, {session: 'linked-words', address: '/', setup: context => context.addInitScript(() => {
  Object.defineProperty(navigator, 'languages', {value: ['de']});
})}), 30000);
