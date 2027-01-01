import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';

const source = (height, item, box = false, size = 400) => `routes nav:
  feed "/" Feed
  viewer "/viewer" Viewer
  second "/second" Second
  full "/full" Full

component App:
  state price = 0
  state size = ${size}
  state gone = -1
  derive items = range(size).filter(i => i != gone)
  action open(url: string):
    nav = push(nav, url)
  action close:
    nav = back(nav)
  action reprice:
    price = price + 1
  action sell:
    gone = 103
  action restock:
    gone = -1
  action shorten:
    size = 3
  action arrive:
    size = size + 1
  provide:
    price = price
    items = items
    open
    close
    reprice
    sell
    restock
    shorten
    arrive
  view:
    view navigationKey=\`\${top(nav).id}\` navigate=open position="relative" width="100%" min-height="100dvh":
      outlet

component Feed:
  inject:
    price: number
    items: number[]
    shorten: action
    open: action(string)
  view:
    view width="100%" min-height="100dvh" testId="feed":
      ${box ? 'view' : 'scroll document'} id="page" width="100%" height="100dvh":
        button "Open Viewer" press=open("/viewer") position="fixed" top=0
        button "Open Full" press=open("/full") position="fixed" top=40
        button "Shorten" press=shorten position="fixed" top=80
        ${item ? `list virtualized=true display="block" ${box ? 'height="100dvh" overflow-y="auto"' : 'max-height="none"'}${height} testId="rows":
          for i in items key=i:
            ${item}` : 'text "Body" height=20000'}

component Viewer:
  inject:
    open: action(string)
    close: action
    reprice: action
    sell: action
    arrive: action
  view:
    view navigationPresentation="modal" background-color="transparent" position="fixed" inset=0 testId="viewer":
      button "Reprice" press=reprice
      button "Sell" press=sell
      button "Arrive" press=arrive
      button "Open Second" press=open("/second")
      button "Close Viewer" press=close

component Second:
  inject:
    close: action
    reprice: action
    restock: action
  view:
    view navigationPresentation="modal" position="fixed" inset=0 testId="second":
      button "Reprice Below" press=reprice
      button "Restock Below" press=restock
      button "Close Second" press=close

component Full:
  inject:
    close: action
    reprice: action
  view:
    view navigationPresentation="fullscreen" position="fixed" inset=0 testId="full":
      button "Reprice Hidden" press=reprice
      button "Close Full" press=close
`;
const ROW = 50;
// Rows of a known height, and rows that the list measures. It keeps the measured heights for each visit.
const measured = box => source(' estimated-item-height=40', `row testId="row":
              row height=${ROW}:
                text \`\${i}: \${price}\``, box);
const engines = ['chromium', 'firefox', 'webkit'];
const lists = {
  fixed: source('', `text \`\${i}: \${price}\` height=${ROW} testId="row"`),
  measured: measured(false),
};

// What stands in the window, whichever page covers it.
const reading = page => page.evaluate(() => {
  const root = document.querySelector('#host')?.shadowRoot ?? document;
  const list = root.querySelector('[data-testid=rows]');
  const made = [...list.querySelectorAll('[data-testid=row]')];
  const rows = made.map(row => [row.textContent, row.getBoundingClientRect()])
    .filter(([, box]) => box.bottom > 1 && box.top < innerHeight - 1);
  return {
    scroll: scrollY, prices: [...new Set(rows.map(([text]) => text.split(': ')[1]))],
    first: parseInt(rows[0]?.[0]), count: rows.length, whole: rows.every(([, box], i) => !i || Math.abs(box.top - rows[i - 1][1].bottom) < 1),
    sold: !rows.some(([text]) => text.startsWith('103:')), top: rows[0]?.[1].top, bottom: rows.at(-1)?.[1].bottom, height: innerHeight,
    inert: !!list.closest('[inert]'), mounted: made.map(row => parseInt(row.textContent)),
  };
});
const settle = page => page.evaluate(() => new Promise(done => {
  let left = 4;
  const next = () => left-- ? requestAnimationFrame(next) : done();
  next();
}));
const press = async (page, name) => {
  await page.getByRole('button', {name, exact: true}).evaluate(node => node.click());
  await settle(page);
};
// Measures every row on the way.
const walk = async (page, from, to, box = false) => {
  const move = y => box ? page.getByTestId('rows').evaluate((list, y) => list.scrollTo(0, y), y)
    : page.evaluate(y => scrollTo(0, y), y);
  for (let y = from; y !== to; y += Math.sign(to - y) * Math.min(400, Math.abs(to - y))) {
    await move(y);
    await settle(page);
  }
  await move(to);
  await settle(page);
};
const filled = ({top, bottom, height}) => {
  expect(top).toBeLessThanOrEqual(1);
  expect(bottom).toBeGreaterThanOrEqual(height - 1);
};

/** A windowed list stays up to date while a modal stands over its page, and rests while its page is hidden. */
export function modalLiveRows({publish, published, test}) {
  for (const engine of engines) {
    published(`a measured list in its own box keeps its row under a modal in ${engine}`, `modal-box-${engine}`, measured(true), '/', async page => {
      await walk(page, 0, 5020, true);
      const place = async (inert, size) => {
        expect(await reading(page)).toMatchObject({first: 100, top: -20, whole: true, inert});
        const state = await page.getByTestId('rows').evaluate(list =>
          [list.scrollTop, list.querySelector('[aria-setsize]')?.ariaSetSize]);
        expect(state).toEqual([5020, String(size)]);
      };
      await place(false, 400);
      await press(page, 'Open Viewer');
      await press(page, 'Arrive');
      await place(true, 401);
      await press(page, 'Close Viewer');
      await place(false, 401);
    }, [], {}, engine);
  }

  for (const engine of engines) for (const port of ['document', 'box']) {
    const pictures = source('', `column height=200 testId="row":
              image \`/row.svg?i=\${i}\` width=10 height=10 alt=""
              text \`\${i}: \${price}\``, port === 'box', 10);
    published(`a ${port} list fetches the next picture under a modal in ${engine}`, `modal-images-${port}-${engine}`, pictures, '/', async page => {
      await page.setViewportSize({width: 420, height: 400});
      await press(page, 'Open Viewer');
      // The new row fits in the next 2,500px but has no image element yet.
      await Promise.all([page.waitForRequest('**/row.svg?i=10'), press(page, 'Arrive')]);
      const {mounted, inert} = await reading(page);
      expect(mounted).not.toContain(10);
      expect(inert).toBe(true);
    }, [], {}, engine);
  }
  const embedded = (title, engine, kind, app, check, path = '/', {history = 'document', viewport} = {}) => {
    test(`${title} in ${engine}`, async () => {
      const {site} = publish(`modal-embed-${kind}-${engine}`, app, '--embed', '--history', history);
      const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request =>
        new URL(request.url).pathname === '/index.js' ? new Response(Bun.file(join(site, 'index.js')))
          : new Response('<!doctype html><body style="margin:0"><h1 style="margin:0;height:500px">Around</h1><div id="host"></div>',
            {headers: {'content-type': 'text/html'}})});
      const browser = await suiteBrowser(engine);
      try {
        for (const shadow of [true, false]) {
          const page = await browser.newPage({viewport});
          const errors = [];
          page.on('pageerror', error => errors.push(error.message));
          await page.goto(new URL(path, server.url).href);
          const mount = () => page.evaluate(async shadow => {
            const {mount} = await import('/index.js');
            mount(document.getElementById('host'), {shadow});
          }, shadow);
          await mount();
          await check(page, shadow, mount);
          expect(errors).toEqual([]);
          await page.close();
        }
      } finally {
        server.stop(true);
        await browser.close();
      }
    }, 60000);
  };

  const guide = readFileSync(join(import.meta.dir, '../../../docs/site/pages/navigation.md'), 'utf8');
  const [, inbox] = guide.match(/```contract\n(routes nav:\n  inbox "\/":\n    compose .*?\n)```/s);
  const split = inbox.replace('  inbox "/":\n    compose', `  folders "/" split width=240 minWidth=700:
    inbox "/inbox":
      compose`).replace('        if e.name == "inbox":', `        if e.name == "folders":
          column navigationKey=\`\${e.id}\`:
            scroll height=180 aria-label="Folders":
              text "Folders" height=900 min-height=900
        if e.name == "inbox":`);
  const nested = source('', null).replace('Feed\n  viewer', 'Feed:\n    viewer');
  const peers = nested.replace('text "Body"', `scroll height=40:
          text "Panel" height=100
        text "Body" testId="body"`);
  const moveBehind = async page => {
    await settle(page);
    expect(await page.getByTestId('feed').evaluate(node => node.inert)).toBe(true);
    await page.evaluate(() => scrollTo(0, 12020));
    await settle(page);
    expect(await page.evaluate(() => scrollY)).toBe(12020);
  };
  const uncovered = async page => {
    expect(await page.getByTestId('feed').evaluate(node => node.inert)).toBe(false);
    expect(await page.evaluate(() => scrollY)).toBe(12020);
  };
  const openViewer = async page => {
    await settle(page);
    await page.evaluate(() => scrollTo(0, 5020));
    await press(page, 'Open Viewer');
    expect(await page.evaluate(() => scrollY)).toBe(5020);
    await moveBehind(page);
  };
  // Hold the app's frame while the browser restores history and handles input.
  const holdPlacement = page => page.evaluate(() => {
    const frame = requestAnimationFrame, pending = [];
    window.requestAnimationFrame = f => pending.push(f);
    window.painted = () => new Promise(resolve => frame(() => frame(resolve)));
    window.release = () => {
      window.requestAnimationFrame = frame;
      for (const f of pending) frame(f);
    };
  });
  const sheets = nested.replace('scroll document id="page"', 'scroll testId="bottom"')
    .replace('"/viewer" Viewer', '"/viewer" modal Viewer')
    .replace('"/second" Second', '"/second" modal Second')
    .replaceAll('navigationPresentation="modal" ', '')
    .replace('      button "Reprice"', `      scroll height=120 testId="box":
        text "End" height=2000
      button "Reprice"`);
  const closeOverHost = async page => {
    await page.evaluate(() => {
      document.body.style.minHeight = '20000px';
      scrollTo(0, 11920);
    });
    await settle(page);
    await page.mouse.move(300, 300);
    await page.mouse.wheel(0, 100);
    await page.waitForFunction(() => scrollY === 12020, undefined, {timeout: 5000});
    await press(page, 'Close');
    expect(await page.evaluate(() => scrollY)).toBe(12020);
  };
  const closeSplit = async page => {
    await settle(page);
    const messages = page.locator('[aria-label=Messages]');
    const position = () => messages.evaluate(node => [
      node.getBoundingClientRect().left, !!node.closest('[inert]'), node.scrollTop,
      node.getRootNode().querySelector('[aria-label=Folders]').scrollTop,
    ]);
    await messages.evaluate(node => node.scrollTop = 320);
    await page.locator('[aria-label=Folders]').evaluate(node => node.scrollTop = 120);
    await settle(page);
    expect(await position()).toEqual([240, true, 320, 120]);
    await press(page, 'Close');
    expect(await position()).toEqual([240, false, 320, 120]);
  };
  const declared = mode => split.replace('compose "/compose"', `compose "/compose" ${mode}`)
    .replace(' navigationPresentation="modal"', '').replace('minWidth=700', 'minWidth=500');
  const compact = declared('modal-on-compact');
  const narrow = async page => {
    await settle(page);
    const messages = page.locator('[aria-label=Messages]');
    expect(page.viewportSize().width).toBe(1280);
    expect(await messages.isVisible()).toBe(false);
    await page.setViewportSize({width: 560, height: 720});
    await settle(page);
    expect(await messages.getByText('Message 0', {exact: true}).isVisible()).toBe(true);
    expect(await messages.evaluate(node => [
      node.getBoundingClientRect().left, !!node.closest('[data-route-base][inert]'),
    ])).toEqual([240, true]);
    await closeSplit(page);
  };
  const marked = split.replace('text "Folders" height=900 min-height=900', `link "Jump" href="/#mark"
              text "Folders" height=900 min-height=900
              text "End" id="mark" testId="target"`);
  const reached = async page => {
    await settle(page);
    const target = page.getByTestId('target');
    expect(await target.evaluate(node => [
      node.getRootNode().activeElement === node, node.closest('[aria-label=Folders]').scrollTop > 0,
    ]), await target.getAttribute('id')).toEqual([true, true]);
  };
  for (const engine of engines) {
    embedded('narrowing an embed mounts the compact presenter', engine, 'narrow', compact, narrow, '/compose');
    published(`narrowing a page mounts the compact presenter in ${engine}`,
      `narrow-${engine}`, compact, '/compose', narrow, [], {}, engine);
    const viewport = {width: 2700, height: 720};
    embedded('a direct link reaches a repeated pane', engine, 'mark', marked, reached, '/#mark', {viewport});
    for (const fragment of [false, true]) {
      const kind = fragment ? 'fragment' : 'page';
      published(`a direct link reaches a repeated pane in a ${kind} in ${engine}`,
        `mark-${kind}-${engine}`, marked, fragment ? null : '/inbox', async (page, mode, html) => {
          await page.setViewportSize(viewport);
          if (fragment) await page.route('https://site.example/**', route => route.fulfill({contentType: 'text/html',
            body: `<!doctype html><div id="mount">${html}</div>`}));
          await page.goto(new URL('/#mark', fragment ? 'https://site.example' : page.url()).href);
          await reached(page);
        }, fragment ? ['--fragment', 'mount'] : [], {}, engine);
    }
    published(`closing a modal at its own address keeps the split detail in place in ${engine}`,
      `modal-split-${engine}`, split, '/compose', closeSplit, [], {}, engine);
    embedded('closing a modal keeps the split detail in place', engine, 'split', split, closeSplit, '/compose');
    for (const mode of ['modal', 'modal-on-compact']) {
      const viewport = mode === 'modal-on-compact' ? {width: 560, height: 720} : undefined;
      embedded(`closing a route-declared ${mode} keeps the split detail in place`, engine, `split-${mode}`,
        declared(mode), closeSplit, '/compose', {viewport});
    }

    embedded('closing a modal leaves the surrounding page in place', engine, 'host', inbox, closeOverHost, '/compose');
    published(`closing a modal in a fragment leaves the surrounding page in place in ${engine}`,
      `modal-fragment-${engine}`, inbox, null, async (page, mode, html) => {
        await page.route('https://site.example/**', route => route.fulfill({contentType: 'text/html',
          body: `<!doctype html><div id="mount">${html}</div>`}));
        await page.goto('https://site.example/compose');
        await closeOverHost(page);
      }, ['--fragment', 'mount'], {}, engine);

    for (const history of ['document', 'hash']) {
      embedded(`a modal without scroll boxes leaves the surrounding page in place (${history})`, engine,
        `no-box-${history}`, nested.replace('scroll document', 'view'), async page => {
          await moveBehind(page);
          await press(page, 'Close Viewer');
          await uncovered(page);
        }, history === 'hash' ? '/#/viewer' : '/viewer', {history});
    }

    embedded('a measured list that grows with the surrounding page leaves its window in place', engine, 'growing',
      inbox.replace('height=400 estimated-item-height=40 overflow-y="auto"',
        'display="block" max-height="none" estimated-item-height=50'), async page => {
        await settle(page);
        await page.evaluate(() => {
          history.scrollRestoration = 'manual';
          scrollTo(0, 5020);
        });
        await settle(page);
        expect(await page.locator('[aria-setsize="400"]').count()).toBeGreaterThan(0);
        await press(page, 'Compose');
        expect(await page.evaluate(() => scrollY)).toBe(5020);
        await page.evaluate(() => scrollTo(0, 12020));
        await page.goBack();
        await settle(page);
        expect(await page.evaluate(() => scrollY)).toBe(12020);
      });

    embedded('Back restores the embedded box and leaves the surrounding page to its host', engine, 'host-back',
      inbox, async page => {
        await settle(page);
        const messages = page.locator('[aria-label=Messages]');
        await messages.evaluate(node => {
          document.body.style.minHeight = '20000px';
          history.scrollRestoration = 'manual';
          scrollTo(0, 5020);
          node.scrollTop = 320;
        });
        await settle(page);
        await press(page, 'Compose');
        const opened = await page.evaluate(() => scrollY);
        await messages.evaluate(node => {
          scrollTo(0, 12020);
          node.scrollTop = 0;
        });
        await page.goBack();
        await settle(page);
        expect(await messages.evaluate(node => [!!node.closest('[inert]'), node.scrollTop])).toEqual([false, 320]);
        expect([opened, await page.evaluate(() => scrollY)]).toEqual([5020, 12020]);
        expect(await page.evaluate(() => navigation.currentEntry.getState().scroll)).not.toHaveProperty('window');
      });

    published(`closing the top sheet without traverseTo keeps the first sheet in place in ${engine}`,
      `modal-sheets-${engine}`, sheets, '/', async page => {
        await page.evaluate(() => Object.defineProperty(navigation, 'traverseTo', {value: undefined}));
        const bottom = page.getByTestId('bottom');
        await bottom.evaluate(node => node.scrollTop = 240);
        await press(page, 'Open Viewer');
        const box = page.getByTestId('box');
        const position = () => box.evaluate(node => [node.closest('dialog:modal')?.inert, node.scrollTop]);
        await box.evaluate(node => node.scrollTop = 320);
        await press(page, 'Open Second');
        expect(await page.locator('dialog:modal').count()).toBe(2);
        expect(await position()).toEqual([true, 320]);
        // The page below both sheets still belongs at its saved position.
        await bottom.evaluate(node => node.scrollTop = 640);
        expect(await bottom.evaluate(node => node.scrollTop)).toBe(640);
        await press(page, 'Close Second');
        expect(await bottom.evaluate(node => node.scrollTop)).toBe(240);
        expect(await position()).toEqual([false, 320]);
      }, [], {}, engine);

    embedded('a new host entry owns the window before the placement frame', engine, 'entry',
      nested.replace(' navigate=open', ''), async page => {
        await openViewer(page);
        await holdPlacement(page);
        // The host takes over the entry before the scroll event or the placement frame.
        await page.evaluate(() => {
          addEventListener('popstate', () => {
            history.pushState({host: true}, '');
            window.positions = [];
            addEventListener('scroll', () => positions.push(scrollY));
          }, {once: true});
        });
        await page.goBack();
        await page.evaluate(async () => {
          await painted();
          scrollTo(0, 5020);
          release();
        });
        await settle(page);
        expect(await page.evaluate(() => positions)).not.toContain(12020);
        expect(await page.evaluate(() => [history.state?.host, scrollY])).toEqual([true, 5020]);
      });

    for (const direct of [true, false]) {
      const how = direct ? 'from its own address' : 'without traverseTo';
      embedded(`closing a modal ${how} keeps the window in place`, engine, direct ? 'cold' : 'fallback', nested, async page => {
        if (!direct) {
          await page.evaluate(() => Object.defineProperty(navigation, 'traverseTo', {value: undefined}));
          await press(page, 'Open Viewer');
        }
        await moveBehind(page);
        await press(page, 'Close Viewer');
        await uncovered(page);
      }, direct ? '/viewer' : '/');
    }

    embedded('a wheel event during Back keeps the window in place', engine, 'wheel', nested, async page => {
      await openViewer(page);
      await page.evaluate(() => {
        addEventListener('popstate', () => {
          document.body.dispatchEvent(new WheelEvent('wheel', {deltaY: 100, bubbles: true}));
        }, {once: true});
      });
      await page.goBack();
      await settle(page);
      await uncovered(page);
    });

    embedded('a wheel over the page during Close keeps its place alongside another box', engine, 'peers', peers, async page => {
      await openViewer(page);
      await page.getByTestId('body').evaluate(node => {
        addEventListener('popstate', () => {
          node.dispatchEvent(new WheelEvent('wheel', {deltaY: 100, bubbles: true, composed: true}));
        }, {once: true});
      });
      await press(page, 'Close Viewer');
      await uncovered(page);
    });

    embedded('a wheel step after Back moves the window from the last visible position', engine, 'step', nested, async page => {
      await openViewer(page);
      await page.mouse.move(300, 300);
      await holdPlacement(page);
      // A host can notify scroll listeners before the browser restores the opening position.
      await page.evaluate(() => addEventListener('popstate', () => window.dispatchEvent(new Event('scroll')), {once: true}));
      await page.goBack();
      await page.evaluate(() => painted());
      expect(await page.evaluate(() => scrollY)).toBe(12020);
      await page.mouse.wheel(0, 100);
      await page.waitForFunction(() => scrollY > 12020, undefined, {polling: 50, timeout: 5000});
      await page.evaluate(() => release());
      await settle(page);
      expect(await page.evaluate(() => scrollY)).toBe(12120);
    });

    published(`closing a modal at its own address keeps the visible box in place in ${engine}`, `modal-direct-box-${engine}`,
      nested.replace('scroll document', 'scroll').replace('id="page"', 'testId="box"'), '/viewer', async page => {
        await settle(page);
        const box = page.getByTestId('box');
        const position = () => box.evaluate(node => [!!node.closest('[inert]'), node.scrollTop]);
        await box.evaluate(node => node.scrollTo(0, 12020));
        await settle(page);
        expect(await position()).toEqual([true, 12020]);
        await press(page, 'Close Viewer');
        expect(await position()).toEqual([false, 12020]);
      }, [], {}, engine);

    published(`the inbox keeps its place under Compose in ${engine}`, `inbox-${engine}`, inbox, '/compose', async page => {
      await settle(page);
      const messages = page.locator('[aria-label=Messages]');
      const position = () => messages.evaluate(node => [!!node.closest('[inert]'), node.scrollTop]);
      await messages.evaluate(node => node.scrollTo(0, 12020));
      await settle(page);
      const before = await position();
      expect(before[0]).toBe(true);
      expect(before[1]).toBeGreaterThan(11000);
      await press(page, 'Close');
      expect(await position()).toEqual([false, before[1]]);
    }, [], {}, engine);

    embedded('an embedded page without a list keeps the host scroll position after Back and reload',
      engine, 'plain', source('', null), async (page, _shadow, mount) => {
        await openViewer(page);
        await page.goBack();
        await settle(page);
        await uncovered(page);
        expect(await page.evaluate(() => navigation.currentEntry.getState().scroll.window)).toEqual([0, 12020]);
        await page.reload();
        await mount();
        await settle(page);
        expect(await page.evaluate(() => scrollY)).toBe(12020);
      });
  }

  for (const engine of engines) for (const [kind, app] of Object.entries(lists)) {
    published(`${kind} rows under a modal stay up to date in ${engine}`, `modal-rows-${kind}-${engine}`, app, '/', async page => {
      await walk(page, 0, 5020);
      const before = await reading(page);
      filled(before);
      const shows = async (price, sold, inert) => {
        let seen = await reading(page);
        // A page that shows again gets its place and its rows back over a few frames.
        for (let tries = 20; tries-- && (seen.first !== 100 || seen.prices.join() !== `${price}`);) {
          await settle(page);
          seen = await reading(page);
        }
        const {prices, mounted, scroll, ...now} = seen;
        expect(now).toEqual({...start, sold, inert});
        // When every row changes, a measured list drops its heights and holds the first row, not the offset.
        if (kind === 'fixed' || !price) expect(scroll).toBe(5020);
        expect(prices).toEqual([`${price}`]);
      };
      const {prices, mounted, scroll, ...start} = before;
      expect(start).toMatchObject({first: 100, whole: true, sold: false, inert: false});
      await press(page, 'Open Viewer');
      // A wheel over the modal does not move the page below it.
      await page.mouse.move(300, 300);
      await page.mouse.wheel(0, 300);
      await settle(page);
      await shows(0, false, true);
      // The rows below a row that leaves move up, and the last one is new in the window.
      await press(page, 'Sell');
      await shows(0, true, true);
      // A second modal hides the list, which catches up when it shows again under the first.
      const {mounted: held} = await reading(page);
      await press(page, 'Open Second');
      await press(page, 'Reprice Below');
      await press(page, 'Restock Below');
      expect((await reading(page)).mounted).toEqual(held);
      await press(page, 'Close Second');
      await shows(1, false, true);
      await press(page, 'Reprice');
      await shows(2, false, true);
      await press(page, 'Close Viewer');
      await shows(2, false, false);
      await press(page, 'Open Full');
      await press(page, 'Reprice Hidden');
      await press(page, 'Close Full');
      await shows(3, false, false);
      // A row that arrives in a short list stands in the window at once.
      await press(page, 'Shorten');
      await press(page, 'Open Viewer');
      expect((await reading(page)).count).toBe(3);
      await press(page, 'Arrive');
      expect(await reading(page)).toMatchObject({first: 0, count: 4, whole: true, inert: true});
    }, [], {}, engine);

    embedded(`${kind} rows of an embedded app under a modal follow the window`, engine, kind, app, async (page, shadow) => {
      await walk(page, 0, 12020);
      await walk(page, 12020, 5020);
      await press(page, 'Open Viewer');
      const opened = await reading(page);
      expect([opened.scroll, opened.inert]).toEqual([5020, true]);
      filled(opened);
      await press(page, 'Sell');
      const {mounted, ...sold} = await reading(page);
      expect({...opened, sold: true}).toMatchObject(sold);
      await page.evaluate(() => scrollTo(0, 12020));
      await settle(page);
      const scrolled = await reading(page);
      expect(scrolled.first).toBe(opened.first + 7000 / ROW + 1);
      expect(scrolled.inert).toBe(true);
      filled(scrolled);
      await press(page, 'Reprice');
      const repriced = await reading(page);
      expect(repriced.prices).toEqual(['1']);
      filled(repriced);
      if (shadow) await press(page, 'Close Viewer');
      else {
        // What stands in the window after each paint that follows Back.
        await page.evaluate(() => {
          window.painted = [];
          addEventListener('popstate', () => {
            const list = document.querySelector('[data-testid=rows]');
            const look = () => requestAnimationFrame(() => setTimeout(() => {
              painted.push([...list.querySelectorAll('[data-testid=row]')].some(row => {
                const box = row.getBoundingClientRect();
                return box.bottom > 1 && box.top < innerHeight - 1;
              }));
              if (painted.length < 4) look();
            }));
            look();
          }, {once: true});
        });
        await page.goBack();
        await page.waitForFunction(() => painted.length === 4);
        expect(await page.evaluate(() => painted)).toEqual([true, true, true, true]);
      }
      const closed = await reading(page);
      filled(closed);
      expect(closed.inert).toBe(false);
      expect([closed.first, closed.top, closed.scroll]).toEqual([repriced.first, repriced.top, repriced.scroll]);
    });
  }
}
