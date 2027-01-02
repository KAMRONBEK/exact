import { expect, test } from 'bun:test';
import { join } from 'node:path';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { publishedPage, until, withBrowserApp } from './support/browser.mjs';

const support = name => readFileSync(new URL('./support/' + name + '.contract', import.meta.url), 'utf8');

async function openReadingRoom(app, browser, source, measured, settings = {}) {
  const manifest = {
    ...settings,
    app: {id: 'dev.example.placements', name: 'Reading desk'},
    modules: ['app-sources'],
    web_routes: {client_shell: true, ...(measured ? {report_visible_visits: true} : {})},
  };
  const seat = {id: "front-desk", interactive: true, width: 17};
  const provider = measured ? '' : `
    const seat = ${JSON.stringify(seat)};
    globalThis.exact.surfaceRecord("exact.navigation", JSON.stringify({entries: [seat]}));`;
  mkdirSync(join(app, 'modules/web'), {recursive: true});
  writeFileSync(join(app, 'modules/web/index.mjs'), 'export function implementation() {' + provider + 'return {}}');
  writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
  writeFileSync(join(app, 'app.contract'), source);
  const page = await publishedPage(app, join(app, 'site'), browser);
  const check = (panes, supplied = 'front-desk:true:17') => until(() => page.evaluate(({panes, measured, supplied}) => {
    const get = id => document.querySelector('[data-testid="' + id + '"]');
    const entries = [];
    for (const [name, interactive] of Object.entries(panes)) {
      const id = get(name + '-visit')?.textContent, width = get(name + '-pane')?.getBoundingClientRect().width;
      if (!id || !width) return false;
      entries.push([id, interactive, width].join(':'));
    }
    return get('allocations')?.textContent === (measured ? entries.join(',') : supplied);
  }, {panes, measured, supplied}), (measured ? 'pane measurements' : 'host-supplied seat') + ' at ' + JSON.stringify(panes));
  return {page, check, seat};
}

for (const measured of [false, true]) {
  const title = measured ? 'the navigation record lists visible visits at their current widths' :
    'a host keeps its navigation record when browser measurements are off';
  test(title, () => withBrowserApp('placements', async (app, browser) => {
    const {page, check, seat} = await openReadingRoom(app, browser, support('route-allocations'), measured);
    const resize = width => page.setViewportSize({width, height: 700});
    await resize(393);
    await check({home: true});
    const supply = json => page.evaluate(json => globalThis.exact.surfaceRecord('exact.navigation', json), json);
    await supply(null);
    await check({home: true}, '');
    await supply(JSON.stringify({entries: [seat]}));
    await check({home: true});
    const root = page.getByTestId('reading-pane');
    for (const pixels of [1, 0, -1, 0, 1]) {
      const height = await root.evaluate((root, pixels) => new Promise(resolve => {
        const pane = root.querySelector('[data-testid="home-pane"]');
        root.scrollTop = pane.offsetHeight - pixels;
        const sample = new IntersectionObserver(([entry]) => {
          sample.disconnect();
          resolve(entry.intersectionRect.height);
        });
        sample.observe(pane);
      }), pixels);
      expect(height).toBe(Math.max(0, pixels));
      await check(pixels > 0 ? {home: true} : {});
    }
    await root.evaluate(root => { root.scrollTop = 0; });
    await page.getByTestId('open-detail').click();
    await check({detail: true});
    await resize(1220);
    const ask = async (button, panes) => {
      await page.getByTestId(button).click();
      const dialog = page.getByRole('dialog', {name: 'Remove this bookmark?'});
      await dialog.waitFor({state: 'visible'});
      await check(panes);
      await dialog.getByRole('button', {name: 'Keep bookmark'}).click();
      await dialog.waitFor({state: 'hidden'});
    };
    await check({home: true, detail: true});
    await ask('ask-in-detail', {home: false, detail: false});
    await check({home: true, detail: true});
    await resize(393);
    await check({detail: true});
    await page.getByTestId('open-sheet').click();
    await check({detail: false, sheet: true});
    await ask('ask-in-sheet', {detail: false, sheet: false});
    await check({detail: false, sheet: true});
    await page.getByTestId('open-reader').click();
    await check({reader: true});
    await page.getByTestId('close-reader').click();
    await check({detail: false, sheet: true});
    await page.getByRole('button', {name: 'Close'}).click();
    await check({detail: true});
    await page.getByTestId('go-back').click();
    await check({home: true});
  }), 30000);
}

const followed = verb => `routes nav:
  home "/" HomePage
    item "/item" ItemPage
component App:
  action follow(url: string):
    nav = ${verb}(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      text stack(nav).length.toString() testId="depth"
      outlet
component HomePage:
  state draft = ""
  view:
    column:
      input bind=draft aria-label="Draft" testId="draft"
      link "Item" href="/item" testId="item"
component ItemPage:
  state note = ""
  view:
    column:
      input bind=note aria-label="Note" testId="note"
      link "Home" href="/" testId="home"
`;
for (const verb of ['push', 'open']) {
  test(`Back and Forward keep the pages of links that ${verb}`, () => withBrowserApp(verb, async (app, browser) => {
    const manifest = {app: {id: 'dev.example.followed', name: 'Followed'}, web_routes: {client_shell: true}};
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    writeFileSync(join(app, 'app.contract'), followed(verb));
    const page = await publishedPage(app, join(app, 'site'), browser);
    const depth = async count => expect(await page.getByTestId('depth').textContent()).toBe(count);
    await page.getByTestId('draft').fill('kept');
    await page.getByTestId('item').click();
    await page.getByTestId('note').fill('kept too');
    await page.goBack();
    await depth('1');
    expect(await page.getByTestId('draft').inputValue()).toBe('kept');
    await page.goForward();
    await depth('2');
    expect(await page.getByTestId('note').inputValue()).toBe('kept too');
    if (verb === 'open') return;
    // A link opens a new visit, also to an address that is already open.
    await page.getByTestId('home').click();
    await depth('3');
    expect(await page.locator('[data-testid=draft]:not([inert] *)').inputValue()).toBe('');
  }), 30000);
}

const reset = `routes nav:
  tab home "/"
  tab cart "/cart"
    pay "/cart/pay"
  tab orders "/orders"
    order "/orders/order"
component App:
  action cart:
    nav = select(nav, "cart")
  action pay:
    nav = push(nav, "/cart/pay")
  action finish:
    nav = reset(nav, "/orders/order")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      text top(nav).name testId="name"
      button "Cart" press=cart testId="cart"
      button "Pay" press=pay testId="pay"
      button "Finish" press=finish testId="finish"
`;
test('Back skips the page that a reset to another tab ended', () => withBrowserApp('reset', async (app, browser) => {
  writeFileSync(join(app, 'app.json'), '{"app": {"id": "dev.example.reset", "name": "Reset"}}');
  writeFileSync(join(app, 'app.contract'), reset);
  const page = await publishedPage(app, join(app, 'site'), browser);
  for (const id of ['cart', 'pay', 'finish']) await page.getByTestId(id).click();
  const at = async name => until(() => page.evaluate(() => document.querySelector('[data-testid=name]').textContent).then(text => text === name), name);
  await at('order');
  expect(await page.evaluate(() => location.pathname)).toBe('/orders/order');
  await page.goBack();
  await at('cart');
}), 30000);

test('a chapter keeps its visit ID and its settings dialog can take a click', () =>
  withBrowserApp('chapter-settings', async (app, browser) => {
    const {page, check} = await openReadingRoom(app, browser, support('chapter-settings'), true);
    await check({home: true});
    await page.getByRole('button', {name: 'Settings'}).click();
    await check({home: false, sheet: true});

    // The native modal can receive clicks even though an ancestor is inert.
    const [x, y, hit] = await page.getByTestId('close-sheet').evaluate(button => {
      const rect = button.getBoundingClientRect(), x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
      return [x, y, button.contains(document.elementFromPoint(x, y))];
    });
    expect(hit).toBe(true);
    await page.mouse.click(x, y);
    await page.getByTestId('sheet-pane').waitFor({state: 'hidden'});
    await check({home: true});
  }), 30000);

test('a pane reports its visit whatever its key is, and a hidden or removed pane is left out', () =>
  withBrowserApp('pane-keys', async (app, browser) => {
    const {page, check} = await openReadingRoom(app, browser, support('pane-keys'), true,
      {web_mounted_references: true});
    await check({home: true});
    await page.evaluate(() => {
      globalThis.detachedPanes = 0;
      const observe = IntersectionObserver.prototype.observe;
      IntersectionObserver.prototype.observe = function (node) {
        if (!node.isConnected) globalThis.detachedPanes++;
        observe.call(this, node);
      };
    });
    const turns = async (visibility, panes) => {
      await until(() => page.getByTestId('home-pane').evaluate(
        (pane, visibility) => getComputedStyle(pane).visibility === visibility, visibility), visibility + ' pane');
      await check(panes);
    };
    await page.getByTestId('fold').click();
    await turns('hidden', {});
    await page.getByTestId('fold').click();
    await turns('visible', {home: true});
    await page.setViewportSize({width: 480, height: 700});
    await turns('hidden', {});
    await page.setViewportSize({width: 1000, height: 700});
    await turns('visible', {home: true});
    await page.getByTestId('tab-library').click();
    await check({library: true});
    await page.getByTestId('tab-home').click();
    await check({home: true});
    await page.getByTestId('open-detail').click();
    await check({detail: true});
    await page.getByTestId('open-sheet').click();
    await check({detail: false, sheet: true});
    expect(await page.evaluate(() => globalThis.detachedPanes)).toBe(0);
  }), 30000);

for (const split of [false, true]) {
  test('pages in an outlet report their visits ' + (split ? 'beside each other in a split' : 'without a split'), () =>
    withBrowserApp('outlet-panes', async (app, browser) => {
      const source = support('outlet-panes');
      const {page} = await openReadingRoom(app, browser,
        split ? source : source.replace(/ split Home .*:/, ' Home:'), true);
      const reports = panes => until(async () =>
        await page.getByTestId('allocations').textContent() === panes, panes);
      await page.setViewportSize({width: 1000, height: 700});
      await reports(split ? '0:true:240' : '0:true:1000');
      await page.getByTestId('open-detail').click();
      await reports(split ? '0:true:240,1:true:760' : '1:true:1000');
      await page.setViewportSize({width: 500, height: 700});
      await reports('1:true:500');
    }), 30000);
}

// The view uses no action, timer or guard. The second root names its page by the URL.
for (const root of ['main', 'main navigationKey=top(nav).url']) {
  test('a page that a link opens covers the page below it (' + root + ')', () =>
    withBrowserApp('linked-panes', async (app, browser) => {
      const {page} = await openReadingRoom(app, browser, `type Placement = { id: string, interactive: bool, width: number }
type Allocation = { entries: Placement[] }
routes nav:
  home "/" Home:
    detail "/detail" Detail
component App:
  resource allocation = exactSurface("exact.navigation") as shape Allocation
  view:
    ${root}:
      text allocation.entries.map(e => \`\${e.id}:\${e.interactive}:\${e.width}\`).join(",") testId="allocations"
      outlet
component Home:
  view:
    column testId="home-pane":
      link "Detail" href=path("detail") testId="open-detail"
component Detail:
  state draft = ""
  action save:
    draft = ""
  view:
    column testId="detail-pane":
      text "Detail"
`, true);
      const shown = name => page.getByTestId(name + '-pane').evaluateAll(panes => panes.map(pane =>
        [getComputedStyle(pane).visibility, !!pane.closest('[inert]')].join()).join(';'));
      const reports = panes => until(async () =>
        await page.getByTestId('allocations').textContent() === panes, panes);
      await page.setViewportSize({width: 1000, height: 700});
      await reports('0:true:1000');
      expect(await shown('home')).toBe('visible,false');
      await page.getByTestId('open-detail').click();
      await page.getByTestId('detail-pane').waitFor({state: 'attached'});
      expect([await shown('home'), await shown('detail')]).toEqual(['hidden,true', 'visible,false']);
      await reports('1:true:1000');
      await page.goBack();
      await reports('0:true:1000');
      expect([await shown('home'), await shown('detail')]).toEqual(['visible,false', '']);
    }), 30000);
}

for (const placed of ['the root', 'a route screen']) {
  test(`a second source stands in on ${placed} when the first one fails`, () =>
    withBrowserApp('second-source', async (app, browser) => {
      const owner = `
  resource x = first() as shape string else second()
  action again:
    refresh x
  view:
    column:
      text x testId="value"
      text (failed(x) ? "failed" : pending(x) ? "loading" : "ready") testId="status"
      text (failure(x)?.message ?? "") testId="why"
      button "Again" press=again
`;
      const routes = `routes nav:
  home "/" Home
  other "/other" Other

component App:
  view:
    main:
      outlet
component Other:
  view:
    text "Other"
component Home:`;
      writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'dev.example.second', name: 'Second source'}}));
      writeFileSync(join(app, 'app.contract'), `source first() -> string:
  url "https://notes.example/first"
source second() -> string:
  url "https://notes.example/second"
${placed === 'the root' ? 'component App:' : routes}${owner}`);
      let failFirst, status = 500;
      const asked = [], held = new Promise(resolve => { failFirst = resolve; });
      const page = await publishedPage(app, join(app, 'site'), {
        async newPage() {
          const page = await browser.newPage();
          await page.route('https://notes.example/**', async route => {
            const name = new URL(route.request().url()).pathname.slice(1);
            asked.push(name);
            if (name === 'first') await held;
            await route.fulfill({
              status: name === 'first' ? status : 200,
              headers: {'access-control-allow-origin': '*', 'content-type': 'application/json'},
              body: JSON.stringify(name === 'first' ? 'Fresh' : 'Cached'),
            });
          });
          return page;
        },
      });
      const shown = (value, state) => until(() => page.evaluate(([value, state]) => {
        const text = id => document.querySelector(`[data-testid="${id}"]`)?.textContent;
        return text('value') === value && text('status') === state;
      }, [value, state]), value + ', ' + state);
      await shown('Cached', 'loading');
      failFirst();
      await shown('Cached', 'failed');
      expect(await page.getByTestId('why').textContent()).toBe('first: HTTP 500 from https://notes.example');
      status = 200;
      await page.getByRole('button', {name: 'Again'}).click();
      await shown('Fresh', 'ready');
      expect(asked.sort()).toEqual(['first', 'first', 'second']);
    }), 30000);
}

test('resource status follows the input and row key', () =>
  withBrowserApp('resource-status', async (app, browser) => {
    const fixture = new URL('../../engine/core-engine/tests/declarative_scene_1209/resource-status.contract', import.meta.url);
    writeFileSync(join(app, 'app.contract'), readFileSync(fixture));
    writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'dev.example.status', name: 'Orders'}}));
    const requests = new Map();
    const asked = [];
    const page = await publishedPage(app, join(app, 'site'), {
      async newPage() {
        const page = await browser.newPage();
        await page.route('https://notes.example/**', route => {
          const id = new URL(route.request().url()).pathname.slice(1);
          asked.push(id);
          requests.set(id, route);
        });
        return page;
      },
    });
    const ids = ['a', 'b', 'docs', 'order'];
    const expected = ids.map(() => 'true|false||false|');
    const check = () => until(() => page.evaluate(({ids, expected}) =>
      ids.every((id, i) => document.querySelector(`[data-testid="${id}"]`)?.textContent === expected[i]),
    {ids, expected}), expected.join(', '));
    await until(() => requests.size === ids.length, 'all four reads');
    await check();
    await page.getByTestId('idle-c').click();
    for (const id of ['b', 'order', 'docs', 'a']) {
      if (id === 'order') {
        await page.getByTestId('swap').click();
        await until(() => page.evaluate(() =>
          document.querySelector('[data-testid="b"]').compareDocumentPosition(
            document.querySelector('[data-testid="a"]')) & Node.DOCUMENT_POSITION_FOLLOWING),
        'row b before row a');
        await check();
      }
      await requests.get(id).fulfill({
        status: 500,
        headers: {'access-control-allow-origin': '*', 'content-type': 'application/json'},
        body: JSON.stringify({reason: id}),
      });
      expected[ids.indexOf(id)] = `false|true|${id}|false|`;
      await check();
    }
    requests.delete('order');
    await page.getByTestId('retry').click();
    await until(() => requests.has('order'), 'the owner asks for the order again');
    await requests.get('order').fulfill({
      headers: {'access-control-allow-origin': '*', 'content-type': 'application/json'},
      body: JSON.stringify('Ready'),
    });
    expected[ids.indexOf('order')] = 'false|false||true|Ready';
    await check();

    expect(await page.getByTestId('again-b').textContent()).toBe('b');
    requests.delete('b');
    await page.getByTestId('again-b').click();
    await until(() => requests.has('b'), 'the reordered row asks again');
    await page.getByTestId('waiting-b').waitFor();
    await requests.get('b').fulfill({
      headers: {'access-control-allow-origin': '*', 'content-type': 'application/json'},
      body: JSON.stringify('Second'),
    });
    expected[ids.indexOf('b')] = 'false|false||true|Second';
    await check();
    expect(await page.getByTestId('answer-b').textContent()).toBe('Second');
    expect(await page.getByTestId('again-a').textContent()).toBe('a');
    expect(asked.sort()).toEqual(['a', 'b', 'b', 'docs', 'order', 'order']);

    requests.delete('a');
    await page.getByTestId('again-a').click();
    await until(() => requests.has('a'), 'row a retries');
    const retry = requests.get('a').request();
    const cancelled = page.waitForEvent('requestfailed', request => request === retry);
    await page.getByTestId('remove').click();
    await cancelled;
    expect(await page.getByTestId('a').count()).toBe(0);
    expect(await page.getByTestId('answer-b').textContent()).toBe('Second');
  }), 30000);
