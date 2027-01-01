/** Screen requests on visible routes, with stand-ins for the display and its orientation. */
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { publishedPage, until, webPublisher } from './support/browser.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const source = `routes nav:
  home "/" Home
  detail "/detail" Detail
  sheet "/sheet" modal Sheet
  notfound Missing
component App:
  state lock = "landscape"
  state other = "none"
  state shown = true
  state wide = false
  action widen:
    wide = true
  action enter:
    requestFullscreen()
  action leave:
    exitFullscreen()
  action set(word: string):
    lock = word
  action also(word: string):
    other = word
  action toggle:
    shown = !shown
  action open(url: string):
    nav = push(nav, url)
  action close:
    nav = back(nav)
  provide:
    lock = lock
    other = other
    shown = shown
    close = close
    open = open
  view:
    column:
      button "enter" press=enter
      button "leave" press=leave
      for word in ["portrait", "landscape-secondary", "natural", "current", "any", "none"] key=word:
        button word press=set(word)
        button \`also \${word}\` press=also(word)
      button "toggle" press=toggle
      button "detail" press=open("/detail")
      button "sheet" press=open("/sheet")
      button "back" press=close
      button "widen" press=widen
      main position="relative" height=300 width=(wide ? 800 : 400):
        outlet
component Home:
  inject:
    lock: string
    other: string
    shown: bool
    open: action(string)
  action watch:
    requestFullscreen("player")
  view:
    column:
      column id="player" display=(shown ? "flex" : "none"):
        text "Clip" orientationlock=lock
        button "watch" press=watch
        button "rate" press=open("/sheet")
      text "Caption" orientationlock=other
component Detail:
  view:
    text "Detail page"
component Sheet:
  inject:
    close: action
  view:
    column orientationlock="portrait-primary":
      button "done" press=close
component Missing:
  props:
    url: string
  view:
    text url
`;
let work, browser, site = 0;
beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'orientation-lock-'));
  const split = source.replace('home "/" Home\n  detail', 'home "/" split Home width=280 minWidth=600:\n    detail');
  const fluid = split.replace('width=(wide ? 800 : 400)', 'width="100%" wakelock="screen"');
  const wake = source.replaceAll('orientationlock=', 'wakelock=')
    .replace('"landscape"', '"screen"').replace('"portrait"', '"screen"').replace('"portrait-primary"', '"none"');
  const splitWake = wake.replace('home "/" Home\n  detail', 'home "/" split Home width=280 minWidth=600:\n    detail')
    .replace('text "Clip"', 'text "Clip" visibility="visible"');
  const toggle = `component App:
  state on = false
  derive request = on ? "screen" : "none"
  action flip:
    on = !on
  view:
    column:
      button "Toggle" press=flip
      text "Clip" wakelock=request
`;
  const stacked = wake.replace('modal Sheet', 'modal Sheet:\n    next "/sheet/next" modal Detail')
    .replace('    close: action', '    close: action\n    open: action(string)')
    .replace('      button "done"', '      button "next" press=open("/sheet/next")\n      button "done"');
  for (const [name, contract] of [['splitWake', splitWake], ['toggle', toggle], ['stacked', stacked], ['wake', wake], ['app', source], ['split', split], ['fluid', fluid]]) {
    mkdirSync(join(work, name));
    writeFileSync(join(work, name, 'app.contract'), contract);
    writeFileSync(join(work, name, 'app.json'), '{"app":{"name":"Turn","id":"org.example.turn"}}');
  }
  browser = await suiteBrowser(engine);
}, 120000);
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

/** A phone held upright. It logs each request, and `refuse` names the error that a lock ends with. */
function phone() {
  const log = window.log = [];
  const screenOrientation = window.held = {
    type: 'portrait-primary', angle: 0,
    async lock(word) {
      log.push(word);
      if (window.refuse) throw new DOMException('no', window.refuse);
    },
    unlock() { log.push('unlock'); },
  };
  Object.defineProperty(Screen.prototype, 'orientation', { configurable: true, get: () => screenOrientation });
}

async function open(run, init = phone, app = 'app') {
  const page = await publishedPage(join(work, app), join(work, `site${site++}`), browser, { init });
  const errors = (await page.pageErrors()).map(error => error.message), warnings = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => message.text().startsWith('orientationlock') && warnings.push(message.text()));
  const press = name => page.getByRole('button', { name, exact: true }).click();
  const full = async name => {
    await page.evaluate(() => {
      window.changed = new Promise(done => document.addEventListener('fullscreenchange', () => done(), { once: true }));
    });
    await press(name);
    await page.evaluate(() => window.changed);
  };
  const log = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => done(window.log.splice(0)))));
  try {
    await run({
      page, press, log, warnings,
      enter: () => full('enter'),
      leave: () => full('leave'),
      watch: () => full('watch'),
    });
    expect(errors).toEqual([]);
  } finally {
    await page.close();
  }
}

// A browser gives full screen to one page at a time.
test.serial('a lock begins with full screen, follows the page and ends with full screen', () => open(async ({ page, press, log, warnings, enter, leave }) => {
  await press('portrait');
  expect(await log()).toEqual([]);
  await enter();
  expect(await log()).toEqual(['portrait']);
  for (const [name, asked] of [
    ['landscape-secondary', ['landscape-secondary']], ['also none', []], ['toggle', ['unlock']], ['toggle', ['landscape-secondary']],
    ['natural', ['portrait-primary']], ['any', ['unlock']], ['also portrait', ['portrait']], ['also none', ['unlock']],
  ]) {
    await press(name);
    expect(await log(), name).toEqual(asked);
  }
  // The direction at the start stays when the screen turns.
  await press('current');
  expect(await log()).toEqual(['portrait-primary']);
  await page.evaluate(() => { Object.assign(held, { type: 'landscape-primary', angle: 90 }); dispatchEvent(new Event('resize')); });
  expect(await log()).toEqual([]);
  await press('natural');
  expect(await log()).toEqual([]);
  await press('current');
  expect(await log()).toEqual(['landscape-primary']);
  await leave();
  expect(await log()).toEqual(['unlock']);
  await press('landscape-secondary');
  expect(await log()).toEqual([]);
  await enter();
  expect(await log()).toEqual(['landscape-secondary']);
  expect(warnings).toEqual([]);
}), 60000);

test.serial('a covered page lets go, a sheet and the page under it both count, and a conflict asks for nothing', () => open(async ({ press, log, warnings, enter, leave }) => {
  await press('portrait');
  await enter();
  expect(await log()).toEqual(['portrait']);
  await press('sheet');
  expect(await log()).toEqual(['portrait-primary']);
  await press('done');
  expect(await log()).toEqual(['portrait']);
  await press('detail');
  expect(await log()).toEqual(['unlock']);
  await press('back');
  expect(await log()).toEqual(['portrait']);
  await press('also landscape-secondary');
  expect(await log()).toEqual(['unlock']);
  const conflict = 'orientationlock: no orientation satisfies every request on this page, so none applies.';
  expect(warnings).toEqual([conflict]);
  await leave();
  await enter();
  expect(await log()).toEqual([]);
  expect(warnings).toEqual([conflict, conflict]);
  await press('also any');
  expect(await log()).toEqual(['portrait']);
}), 60000);

test.serial('a split list asks only while visible beside the detail', () => open(async ({ page, press, log, enter }) => {
  await enter();
  expect(await log()).toEqual(['landscape']);
  await press('detail');
  await page.getByText('Detail page').waitFor();
  await page.getByText('Clip').waitFor({ state: 'hidden' });
  expect(await log()).toEqual(['unlock']);
  await press('widen');
  await page.getByText('Clip').waitFor();
  expect(await log()).toEqual(['landscape']);
}, phone, 'split'), 60000);

test.serial('an element in full screen hides the requests around it, and a sheet above it counts', () => open(async ({ press, log, warnings, watch }) => {
  await press('portrait');
  await press('also landscape-secondary');
  await watch();
  expect(await log()).toEqual(['portrait']);
  await press('rate');
  expect(await log()).toEqual(['portrait-primary']);
  await press('done');
  expect(await log()).toEqual(['portrait']);
  expect(warnings).toEqual([]);
}), 60000);

test.serial('an embedded app asks only while the element in full screen shows it, at the width it has', async () => {
  const site = join(work, 'embed');
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', join(work, 'fluid'), '--out', site, '--embed', '--history', 'memory']);
  expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
  const page = await browser.newPage();
  try {
    await page.route('https://app.test/**', route => {
      const path = new URL(route.request().url()).pathname;
      return path === '/'
        ? route.fulfill({ contentType: 'text/html', body: '<!doctype html><video></video><section><details open><dialog open><article style="width:800px"><div></div></article></dialog></details></section><button>show</button>' })
        : route.fulfill({ path: join(site, path) });
    });
    await page.addInitScript(phone);
    await page.goto('https://app.test/');
    await page.evaluate(display);
    await page.evaluate(async () => {
      window.app = (await import('/index.js')).mount(document.querySelector('div'));
    });
    const log = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(window.log.splice(0))))));
    const show = async (name) => {
      await page.evaluate(name => {
        document.querySelector('button').onclick = () => document.querySelector(name).requestFullscreen();
      }, name);
      await page.getByRole('button', { name: 'show', exact: true }).click();
      await page.waitForFunction(name => document.fullscreenElement?.localName === name, name);
    };
    const leave = () => page.evaluate(() => document.exitFullscreen());
    for (const tag of ['details', 'dialog']) {
      const host = page.locator(tag);
      await host.evaluate(node => { node.open = false; });
      await log();
      expect(await page.evaluate(() => wakes.at(-1))).toStartWith('release');
      await host.evaluate(node => { node.open = true; });
      await log();
      expect(await page.evaluate(() => wakes.at(-1))).toStartWith('screen');
    }
    await page.evaluate(() => { document.querySelector('section').hidden = true; });
    await log();
    expect(await page.evaluate(() => wakes.splice(0))).toEqual([
      'screen1', 'release1', 'screen2', 'release2', 'screen3', 'release3',
    ]);
    await page.evaluate(() => { document.querySelector('section').hidden = false; });
    await log();
    await show('video');
    expect(await log()).toEqual([]);
    expect(await page.evaluate(() => wakes)).toEqual(['screen4', 'release4']);
    await leave();
    await show('section');
    expect(await log()).toEqual(['landscape']);
    await page.getByRole('button', { name: 'detail', exact: true }).click();
    await page.getByText('Detail page').waitFor();
    expect(await log()).toEqual([]);
    await page.evaluate(() => { document.querySelector('article').style.width = '400px'; });
    await page.getByText('Clip').waitFor({ state: 'hidden' });
    expect(await log()).toEqual(['unlock']);
    await leave();
    await page.evaluate(() => app.destroy());
    expect(await page.evaluate(() => wakes)).toEqual(['screen4', 'release4', 'screen5', 'release5']);
  } finally {
    await page.close();
  }
}, 60000);

test.serial('a refused or missing lock says so once, and a replaced one says nothing', async () => {
  await open(async ({ page, press, log, warnings, enter }) => {
    await page.evaluate(() => { refuse = 'NotSupportedError'; });
    await press('portrait');
    await enter();
    expect(await log()).toEqual(['portrait']);
    await until(() => warnings.length, 'warning');
    await press('also portrait');
    expect(await log()).toEqual([]);
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toStartWith('orientationlock: the browser did not turn the screen to portrait.');
    await page.evaluate(() => { refuse = 'AbortError'; });
    await press('also none');
    await press('natural');
    expect(await log()).toEqual(['portrait-primary']);
    expect(warnings).toHaveLength(1);
    await page.evaluate(() => { held.lock = () => Promise.reject(); });
    await press('portrait');
    await until(() => warnings.length === 2, 'warning for a rejection without a reason');
  });
  await open(async ({ page, warnings, enter, leave }) => {
    await enter();
    await until(() => warnings.length, 'warning');
    await leave();
    expect(warnings).toEqual(['orientationlock: this browser cannot turn the screen. Lay the page out for both orientations.']);
    expect(await page.evaluate(() => typeof screen.orientation)).toBe('undefined');
  }, () => Object.defineProperty(Screen.prototype, 'orientation', { configurable: true, value: undefined }));
}, 60000);

function display() {
  const log = window.wakes = [];
  window.log ??= log;
  Object.defineProperty(document, 'visibilityState', {get: () => window.visibility ?? 'visible'});
  window.show = state => {
    window.visibility = state;
    document.dispatchEvent(new Event('visibilitychange'));
  };
  let next = 0;
  Object.defineProperty(navigator, 'wakeLock', {value: {
    async request(type) {
      const id = ++next;
      log.push(type + id);
      if (window.deny) throw new DOMException('no', 'NotAllowedError');
      if (window.wait) await new Promise(resolve => { window.grant = resolve; });
      const lock = window.lock = new EventTarget();
      lock.release = async () => {
        log.push('release' + id);
        lock.dispatchEvent(new Event('release'));
      };
      return lock;
    },
  }});
}

test('visible holders share a screen wake lock across routes and visibility changes', () => open(async ({ page, press, log }) => {
  expect(await log()).toEqual(['screen1']);
  await press('also screen');
  await press('toggle');
  expect(await log()).toEqual([]);
  await press('also none');
  expect(await log()).toEqual(['release1']);
  await press('toggle');
  expect(await log()).toEqual(['screen2']);
  await press('sheet');
  expect(await log()).toEqual([]);
  await press('done');
  await press('detail');
  expect(await log()).toEqual(['release2']);
  await press('back');
  expect(await log()).toEqual(['screen3']);
  await page.evaluate(() => show('hidden'));
  expect(await log()).toEqual(['release3']);
  await page.evaluate(() => show('visible'));
  expect(await log()).toEqual(['screen4']);
}, display, 'wake'));

test('a visible child cannot keep a covered split pane awake', () => open(async ({ page, press, log }) => {
  await press('detail');
  await page.getByText('Detail page').waitFor();
  expect(await log()).toEqual(['screen1', 'release1']);
  await press('widen');
  await page.getByText('Caption').waitFor();
  expect(await log()).toEqual(['screen2']);
}, display, 'splitWake'));

test('a late wake grant cannot outlive its request or release the next one', () => open(async ({ page, press, log }) => {
  await press('none');
  await page.evaluate(() => { window.wait = true; });
  await press('screen');
  await page.evaluate(() => { show('hidden'); window.wait = false; show('visible'); grant(); });
  expect(await log()).toEqual(['screen1', 'release1', 'screen2', 'screen3', 'release2']);
  await press('none');
  expect(await log()).toEqual(['release3']);
  await page.evaluate(() => { window.deny = true; });
  await press('screen');
  expect(await log()).toEqual(['screen4']);
  await page.evaluate(() => { window.deny = false; });
  await press('also screen');
  expect(await log()).toEqual(['screen5']);
}, display, 'wake'));

test('a page without the wake API still handles presses', () => open(async ({ page, press }) => {
  await press('toggle');
  expect(await page.getByText('Clip').isVisible()).toBe(false);
  await press('toggle');
  expect(await page.getByText('Clip').isVisible()).toBe(true);
}, () => Object.defineProperty(navigator, 'wakeLock', {value: undefined}), 'wake'));

test('a later interaction can replace a wake lock released by the browser', () => open(async ({ page, press, log }) => {
  await page.evaluate(() => lock.release());
  await page.getByText('Clip').click();
  expect(await log()).toEqual(['screen1', 'release1', 'screen2']);
  await press('none');
  expect(await log()).toEqual(['release2']);
}, display, 'wake'));

test('a sibling modal can cover and reveal the only wake holder', () => open(async ({ page, press, log }) => {
  await press('sheet');
  expect(await log()).toEqual(['screen1']);
  const sheet = page.locator('[data-route-modal]');
  await sheet.evaluate(node => node.setAttribute('navigationpresentation', 'fullscreen'));
  expect(await log()).toEqual(['release1']);
  await sheet.evaluate(node => node.setAttribute('navigationpresentation', 'modal'));
  expect(await log()).toEqual(['screen2']);
  await sheet.evaluate(node => { node.inert = true; });
  expect(await log()).toEqual(['release2']);
  await sheet.evaluate(node => { node.inert = false; });
  expect(await log()).toEqual(['screen3']);
}, display, 'wake'));

test('a second sheet leaves the visible presenter awake', () => open(async ({ page, press, log }) => {
  await press('sheet');
  await press('next');
  expect(await page.locator('dialog[data-route-sheet]:modal').count()).toBe(2);
  expect(await page.getByText('Clip').isVisible()).toBe(true);
  await page.evaluate(() => dispatchEvent(new Event('resize')));
  expect(await log()).toEqual(['screen1']);
}, display, 'stacked'));

test('a live holder drops the wake attribute when it asks for none', () => open(async ({ page, press }) => {
  const attr = () => page.getByText('Clip').getAttribute('data-exact-wakelock');
  expect(await attr()).toBeNull();
  await press('Toggle');
  expect(await attr()).toBe('screen');
  await press('Toggle');
  expect(await attr()).toBeNull();
}, display, 'toggle'));
