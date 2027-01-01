// Escape on a modal page that still waits for its script, for its session or for the page below.
import {afterAll, beforeAll, expect, setDefaultTimeout, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

setDefaultTimeout(30_000);

const times = (count, line) => Array.from({length: count}, (_, i) => line(i)).join('');
const counters = count => times(count, i => `  state v${i} = 0
  action a${i}:
    v${i} = v${i} + ${i + 1}
`);
const buttons = (count, indent) =>
  times(count, i => `${indent}button \`Count ${i} is \${v${i}}\` press=a${i}\n`);

const cancel = (back, indent) => (back ? `${indent}dialog id="panel" aria-label="Panel":
${indent}  text "Dialog"
${indent}column popover="auto":
${indent}  text "Menu"
` : '') + `${indent}button "Cancel" id="shut" press=ask`;

// Enough buttons that the page waits for the first input before it starts its script.
const sleeping = ({back = '', presentation = ' navigationPresentation="modal"', pages = 0, count = 70} = {}) => `routes nav:
  home "/" render=build:
    note "/note" render=build
${times(pages, i => `    page${i} "/page${i}" render=build\n`)}component App:
  state asked = 0
${counters(count)}  action open:
    nav = push(nav, "/note")
  action ask:
    asked = asked + 1
  view:
    main navigationKey=\`\${top(nav).id}\`${back}:
      if top(nav).name == "home":
        button "Open" press=open testId="home"
      else:
        column navigationKey=\`\${top(nav).id}\`${presentation}:
${cancel(back, '          ')}
          text asked testId="asked"
${buttons(count, '          ')}`;

// A direct visit to /note runs a small script of its own and loads the routes with the first link.
const regions = `routes nav:
  home "/" render=build:
    note "/note" render=request
    last "/last" render=request
component App:
  state asked = 0
  action follow(url: string):
    nav = go(nav, url)
  action ask:
    asked = asked + 1
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        link "Open" href="/note" testId="home"
      else:
        column navigationKey=\`\${top(nav).id}\` navigationPresentation=(asked >= 0 ? "modal" : ""):
          button "Ask" press=ask testId="ask"
          link "Next" href="/last" testId="next"
          text top(nav).name testId="page"
          text asked testId="asked"
`;

// Each page has a file of its own. With many buttons, the script of /note is a file too.
const split = (count, back = '') => `routes nav:
  home "/" render=build:
    note "/note" render=build
  last "/last" render=build
  notfound render=build
component App:
  state asked = 0
${counters(count)}  action follow(url: string):
    nav = go(nav, url)
  action ask:
    asked = asked + 1
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow${back}:
      if top(nav).name == "home":
        column:
          link "Open" href="/note" testId="home"
${times(30, i => `          text "Paragraph ${i} of the first page, long enough that the app loads its pages apart"\n`)}
      if top(nav).name == "note":
        column navigationKey=\`\${top(nav).id}\` navigationPresentation="modal":
          column:
${cancel(back, '            ')}
            link "Next" href="/last" testId="next"
            text asked testId="asked"
${buttons(count, '            ')}
      if top(nav).name == "last":
        column:
          text "Last" testId="last"
${times(30, i => `          text "Paragraph ${i} of the last page, long enough that the app loads its pages apart"\n`)}
      if top(nav).name == "notfound":
        text "404"
`;

const shut = ' navigationBack="shut"';
const named = regions.replace(' navigate=follow', shut + ' navigate=follow')
  .replace('button "Ask"', 'button "Cancel" id="shut"')
  .replace('(asked >= 0 ? "modal" : "")', '"modal"');
const apps = {
  asleep: sleeping(),
  'asleep-named': sleeping({back: shut}),
  'asleep-plain': sleeping({presentation: ''}),
  'asleep-shared': sleeping({back: shut, pages: 5, count: 200}),
  regions,
  named,
  disabled: sleeping({back: shut}).replace('press=ask', 'press=ask disabled=true'),
  'named-disabled': named.replace('press=ask', 'press=ask disabled=true'),
  external: sleeping({back: shut}).replace('          text asked',
    '          link "Outside" href="/outside" testId="outside"\n          text asked'),
  // The counter alone fits literal regions. Interpolating button labels selects the link split.
  literal: split(0),
  split: split(3),
  'split-asleep': split(90),
  'split-asleep-named': split(90, shut),
};
const asleep = /function _boot|mp,api/;

let dir;
const browsers = {};
const html = name => readFileSync(join(dir, name, 'site/note/index.html'), 'utf8');
beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-escape-first-'));
  for (const [name, source] of Object.entries(apps)) {
    const at = join(dir, name), id = 'com.example.escape';
    mkdirSync(at);
    writeFileSync(join(at, 'app.contract'), source);
    const web_routes = name === 'external' ? {external_paths: ['/outside']} : undefined;
    writeFileSync(join(at, 'app.json'), JSON.stringify({name, id, app: {id, name}, web_routes}));
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', at, '--out', join(at, 'site')]);
    if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
  }
  for (const engine of ['chromium', 'firefox', 'webkit']) browsers[engine] = await suiteBrowser(engine);
}, 120_000);
afterAll(async () => {
  for (const browser of Object.values(browsers)) await browser.close();
  if (dir) rmSync(dir, {recursive: true, force: true});
});

// The first module installs the link handler. Delay the next imports only after that handler is ready.
function watchNavigation() {
  const add = navigation.addEventListener;
  window.captures = [];
  window.recoveries = 0;
  navigation.addEventListener = function(type, listener, options) {
    if (type === 'navigateerror') window.recoveries++;
    if (type === 'navigate') {
      if (options?.capture) window.captures.push(options.signal);
      else window.ready = true;
    }
    return add.apply(this, arguments);
  };
}

/** Opens /note. While `held`, a request for a script waits; `failed` refuses it. */
async function open(engine, name, {held = false, init} = {}) {
  const site = join(dir, name, 'site'), page = await browsers[engine].newPage();
  page.setDefaultTimeout(5000);
  const watch = !init && ['regions', 'literal', 'named-disabled'].includes(name);
  if (watch || init) await page.addInitScript(init ?? watchNavigation);
  const waiting = [], scripts = {failed: false};
  await page.route('https://app.test/**', async route => {
    const file = new URL(route.request().url()).pathname, script = file.startsWith('/regions/');
    if (script && held) await new Promise(go => waiting.push(go));
    if (script && scripts.failed) return route.abort();
    return route.fulfill({path: join(site, /\.\w+$/.test(file) ? file : join(file, 'index.html'))});
  });
  await page.goto('https://app.test/note', {waitUntil: held ? 'commit' : 'load'});
  const node = id => page.locator(`[data-testid=${id}]`);
  await node('asked').waitFor();
  if (watch && !held) await page.waitForFunction(() => window.ready);
  await page.evaluate(() => { window.opened = true; });
  return {
    page,
    node,
    scripts,
    hold: () => { held = true; },
    release: () => { held = false; waiting.splice(0).forEach(go => go()); },
    escape: () => page.keyboard.press('Escape'),
    /** The page below shows in the same document, at its own address. */
    async home() {
      await node('home').waitFor();
      expect(await page.evaluate(() => [location.pathname, window.opened])).toEqual(['/', true]);
    },
  };
}

test('the literal fixture loads its views from literal regions', () => {
  const region = join(dir, 'literal/site/regions');
  expect(readdirSync(region).some(file => readFileSync(join(region, file), 'utf8').includes('function regionPrepareView('))).toBe(true);
});

test('only a page that shows a modal wakes for Escape', () => {
  for (const name of ['asleep', 'asleep-named', 'split-asleep', 'split-asleep-named']) {
    expect(html(name)).toMatch(asleep);
    expect(html(name)).toMatch(/e.key==='Escape'/);
  }
  expect(html('asleep-shared')).toContain('q.push([2,r,e])');
  expect(html('asleep-plain')).toMatch(asleep);
  expect(html('asleep-plain')).not.toMatch(/e.key==='Escape'/);
});

for (const engine of ['chromium', 'firefox', 'webkit']) {
  for (const name of ['asleep', 'split', 'split-asleep', 'regions', 'literal']) {
    test.concurrent(`${engine}: the first Escape goes back, ${name}`, async () => {
      const at = await open(engine, name);
      await at.escape();
      await at.home();
      await at.page.close();
    });
  }

  for (const name of ['asleep-named', 'split-asleep-named']) {
    test.concurrent(`${engine}: the first Escape presses the control, ${name}`, async () => {
      const at = await open(engine, name);
      await at.escape();
      await at.page.waitForFunction(() => document.querySelector('[data-testid=asked]').textContent === '1');
      expect(new URL(at.page.url()).pathname).toBe('/note');
      await at.page.close();
    });
  }

  for (const name of ['asleep-named', 'asleep-shared', 'split-asleep-named']) {
    test.concurrent(`${engine}: a sleeping page leaves Escape to the active layer, ${name}`, async () => {
      const at = await open(engine, name, {held: true});
      const {page} = at;
      try {
        await page.locator('dialog').evaluate(dialog => dialog.showModal());
        await at.escape();
        await page.waitForFunction(() => !document.querySelector('dialog:modal'));
        await page.locator('[popover]').evaluate(menu => menu.showPopover());
        await at.escape();
        await page.waitForFunction(() => !document.querySelector(':popover-open'));
        await page.evaluate(() => {
          window.keys = 0;
          addEventListener('keydown', () => window.keys++);
          addEventListener('keydown', e => e.preventDefault(), {capture: true, once: true});
        });
        await at.escape();
        await page.locator('[id^=shut]').evaluate(button => {
          button.focus();
          button.addEventListener('keydown', e => e.preventDefault(), {once: true});
        });
        await at.escape();
        await page.evaluate(() => { document.querySelector('[data-route-modal]').inert = true; });
        await at.escape();
        expect(await page.evaluate(() => window.keys)).toBe(3);
        // Starting the session stamps the current entry with its router.
        expect(await page.evaluate(() => navigation.currentEntry.getState()?.router)).toBeUndefined();
        await page.evaluate(() => { document.querySelector('[data-route-modal]').inert = false; });
      } finally {
        at.release();
      }
      await page.waitForLoadState('load');
      expect(await page.evaluate(() => navigation.currentEntry.getState()?.router)).toBeUndefined();
      await page.evaluate(() => {
        const form = document.createElement('form'), button = document.createElement('button');
        form.method = 'post';
        button.textContent = 'Sign out';
        form.append(button);
        document.querySelector('[data-route-modal]').append(form);
        button.focus();
      });
      await at.escape();
      await page.waitForFunction(() => document.querySelector('[data-testid=asked]').textContent !== '0');
      expect(await at.node('asked').textContent()).toBe('1');
      await page.close();
    });
  }

  test.concurrent(`${engine}: a region leaves Escape alone without the Navigation API`, async () => {
    const at = await open(engine, 'regions', {
      init: () => {
        Object.defineProperty(window, 'navigation', {value: undefined});
        addEventListener('keydown', e => { window.key = e; }, true);
      },
    });
    await at.escape();
    expect(await at.page.evaluate(() => window.key.defaultPrevented)).toBe(false);
    await at.page.close();
  });

  for (const [name, count] of [['asleep-shared', 1], ['asleep-shared', 2], ['split-asleep-named', 2]]) {
    test.concurrent(`${engine}: ${count === 1 ? 'One Escape' : 'Repeated Escape'} while loading presses Cancel once, ${name}`, async () => {
      const at = await open(engine, name, {held: true});
      for (let i = 0; i < count; i++) await at.escape();
      at.release();
      await at.page.waitForFunction(() => document.querySelector('[data-testid=asked]').textContent !== '0');
      expect(await at.node('asked').textContent()).toBe('1');
      await at.page.close();
    });
  }

  test.concurrent(`${engine}: Escape on an external link wakes the modal`, async () => {
    const at = await open(engine, 'external');
    await at.node('outside').focus();
    await at.escape();
    expect(await at.node('asked').textContent()).toBe('1');
    await at.page.close();
  });

  for (const legacy of [true, false]) {
    test.concurrent(`${engine}: a scalar request presses Cancel locally, Navigation API ${!legacy}`, async () => {
      const init = legacy ? () => Object.defineProperty(window, 'navigation', {value: undefined}) : undefined;
      const at = await open(engine, 'named', {held: true, init});
      try {
        await at.page.waitForLoadState('domcontentloaded');
        await at.escape();
        expect(await at.node('asked').textContent()).toBe('1');
      } finally {
        at.release();
        await at.page.close();
      }
    });
  }

  for (const name of ['disabled', 'named-disabled']) {
    test.concurrent(`${engine}: a disabled Cancel holds Escape, ${name}`, async () => {
      const at = await open(engine, name);
      await at.page.evaluate(() => addEventListener('keydown', e => { window.key = e; }, true));
      await at.escape();
      expect(await at.page.evaluate(() => [window.key.defaultPrevented, location.pathname])).toEqual([true, '/note']);
      expect(await at.node('asked').textContent()).toBe('0');
      if (name === 'named-disabled') expect(await at.page.evaluate(() => window.captures.length)).toBe(0);
      await at.page.close();
    });
  }

  test.concurrent(`${engine}: a region keeps an Escape until its routes load`, async () => {
    const at = await open(engine, 'regions', {held: true});
    await at.page.waitForLoadState('domcontentloaded');
    await at.node('ask').click();
    // A second Escape for the same page does not go back twice.
    await at.escape();
    await at.escape();
    expect(await at.node('asked').textContent()).toBe('1');
    at.release();
    await at.home();
    expect(await at.page.evaluate(() => window.captures.filter(signal => !signal.aborted).length)).toBe(0);
    await at.page.close();
  });

  test.concurrent(`${engine}: a failed load keeps the page open and the next Escape goes back`, async () => {
    const at = await open(engine, 'regions');
    await at.node('ask').click();
    at.scripts.failed = true;
    const failed = at.page.waitForEvent('requestfailed');
    await at.escape();
    await failed;
    await at.page.waitForFunction(() => window.captures.some(signal => signal.aborted));
    expect(await at.node('asked').textContent()).toBe('1');
    expect(await at.page.evaluate(() => window.recoveries)).toBe(0);
    at.scripts.failed = false;
    await at.escape();
    await at.home();
    await at.page.close();
  });

  for (const name of ['regions', 'literal', 'split', 'split-asleep']) {
    test.concurrent(`${engine}: Escape after Back opens the page below, ${name}`, async () => {
      const at = await open(engine, name);
      await at.node('next').click();
      await at.page.waitForFunction(() => navigation.currentEntry.getState()?.router?.stack.at(-1)[1] === 'last');
      await at.page.goBack();
      await at.page.waitForFunction(() => navigation.currentEntry.getState()?.router?.stack.at(-1)[1] === 'note');
      await at.node('asked').waitFor();
      await at.escape();
      await at.home();
      await at.page.close();
    });

    test.concurrent(`${engine}: a link goes before an Escape that still loads, ${name}`, async () => {
      const at = await open(engine, name);
      if (name === 'regions') await at.node('ask').click();
      at.hold();
      const load = at.page.waitForRequest('**/regions/**');
      await at.escape();
      await load;
      await at.node('next').click({noWaitAfter: true});
      at.release();
      await at.page.waitForURL('https://app.test/last');
      await at.page.waitForFunction(() => document.querySelector('[data-testid=last],[data-testid=page]')?.textContent.toLowerCase() === 'last');
      expect(await at.page.evaluate(() => window.opened)).toBe(true);
      if (name === 'regions') expect(await at.node('asked').textContent()).toBe('1');
      await at.page.close();
    });
  }
}
