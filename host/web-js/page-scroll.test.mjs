// LLP 1048.003 D4 in a real browser at a phone's size: the scroller of a route the window shows alone is the page's
// (navigation/page-scroll.js, document-scroll.js `markDocument`), so the browser's own scroll bar runs at the window's edge.
// Its bar and a box between the bar and the scroller stay under the window's top as the page scrolls, fixed to the
// window (page-scroll.js `hold`), and the content starts below them, or under a clear bar, at the route's top; a push
// hands the route beneath its place, which Back gives the page again; a sheet leaves the page where it was, pinned to
// the window itself; a scroll handler hears the page's scrolls. A route with a box below its scroller, one whose
// scroller says `document=false`, and one with a box between a clear bar and its scroller keep their inner scroller.
import { test, expect } from 'bun:test';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { need } from '../../scripts/coverage.mjs';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { renderedPages } from './rendered-pages.mjs';

const chromeTest = need('chrome', chromium().unavailable);

const SOURCE = `routes nav
  home "/"
    detail "/detail"
    chat "/chat"
    log "/log"
    kept "/kept"
    sheet "/sheet"
    clear "/clear"
    gap "/gap"
    strip "/strip"

component Pages
  state heard = 0
  state opaque = false
  action openDetail
    nav = push(nav, path("detail"))
  action openChat
    nav = push(nav, path("chat"))
  action openLog
    nav = push(nav, path("log"))
  action openKept
    nav = push(nav, path("kept"))
  action openSheet
    nav = push(nav, path("sheet"))
  action openClear
    nav = push(nav, path("clear"))
  action openGap
    nav = push(nav, path("gap"))
  action openStrip
    nav = push(nav, path("strip"))
  action toggleBar
    opaque = not opaque
  action back
    nav = back(nav)
  action follow(url: string)
    nav = go(nav, url)
  action moved(left: number, top: number)
    heard = top
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "sheet"
          column navigationKey=\`\${e.id}\` navigationPresentation="modal" testId="route-sheet"
            header
              text "Sheet" role="heading" aria-level=1
            text "A sheet" height=200
        else
          column navigationKey=\`\${e.id}\` navigationBar=((e.name == "clear" or e.name == "strip") and not opaque or e.name == "gap" ? "transparent" : "auto") position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
            header backgroundMaterial=(e.name == "detail" ? "thin" : "none") margin-bottom=(e.name == "gap" ? 16 : none)
              text e.name role="heading" aria-level=1
              if e.name == "log"
                text \`heard \${heard}\` testId="heard"
            if e.name == "detail" or e.name == "strip"
              row height=40 testId="filters"
                text "Filters"
            if e.name == "log"
              scroll flex=1 min-height=0 scroll=moved testId="scroll-log"
                column height=1500
            else if e.name == "kept"
              scroll document=false flex=1 min-height=0 testId="scroll-kept"
                column height=1500
            else
              scroll flex=1 min-height=0 testId=\`scroll-\${e.name}\`
                column height=700
                if e.name == "home"
                  button "Detail" press=openDetail testId="open-detail"
                  button "Chat" press=openChat testId="open-chat"
                  button "Log" press=openLog testId="open-log"
                  button "Kept" press=openKept testId="open-kept"
                  button "Sheet" press=openSheet testId="open-sheet"
                  button "Clear" press=openClear testId="open-clear"
                  button "Gap" press=openGap testId="open-gap"
                  button "Strip" press=openStrip testId="open-strip"
                if e.name == "clear" or e.name == "strip"
                  button "Bar" press=toggleBar testId="toggle-bar"
                column height=900
            if e.name == "chat"
              row height=44 testId="composer"
                text "Composer"
`;

chromeTest('a route the window shows alone scrolls the page, and each route keeps its place', async () => {
  await renderedPages(SOURCE, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      const id = (testId) => `[data-testid="${testId}"]`;
      // The page's scroller, the page's offset and its height, and each route's own offset and position
      const state = () => page.evaluate(() => ({
        page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
        mode: document.documentElement.getAttribute('data-scrolldocument'),
        root: getComputedStyle(document.getElementById('exact-root')).display,
        y: Math.round(scrollY),
        own: Object.fromEntries([...document.querySelectorAll('[data-testid^="scroll-"]')].map((e) => [e.getAttribute('data-testid'), Math.round(e.scrollTop)])),
        position: Object.fromEntries([...document.querySelectorAll('[data-testid^="route-"]')].map((e) => [e.getAttribute('data-testid'), getComputedStyle(e).position])),
      }));
      const top = (testId) => page.evaluate((s) => Math.round(document.querySelector(s).getBoundingClientRect().top), id(testId));
      const bottom = (testId) => page.evaluate((s) => Math.round(document.querySelector(s).getBoundingClientRect().bottom), id(testId));
      const settle = (path) => page.waitForFunction((path) => location.pathname === path && !!globalThis.exact?.ready, path, { timeout: 5000 });
      await page.goto(server.url.href);
      await settle('/');
      expect(await state()).toMatchObject({ page: 'scroll-home', mode: 'route' });
      // The page scrolls under the bar, which stays at the window's top
      await page.evaluate(() => scrollTo(0, 500));
      expect([await state(), await top('route-home')]).toMatchObject([{ y: 500 }, -500]);
      expect(await page.evaluate(() => Math.round(document.querySelector('[data-testid="route-home"] > header').getBoundingClientRect().top))).toBe(0);
      // A push: the detail's scroller is the page's from its top, under its frosted bar; home, pinned to the window,
      // keeps its place itself
      await page.click(id('open-detail'));
      await settle('/detail');
      expect(await state()).toMatchObject({ page: 'scroll-detail', y: 0, own: { 'scroll-home': 500 }, position: { 'route-home': 'fixed', 'route-detail': 'relative' } });
      // The box between the bar and the scroller stays under the bar, fixed to the window, and the content starts below it
      const under = await top('filters');
      expect([await top('scroll-detail'), await page.evaluate(() => getComputedStyle(document.querySelector('[data-testid="filters"]')).position)]).toEqual([await bottom('filters'), 'fixed']);
      await page.evaluate(() => scrollTo(0, 300));
      expect([await state(), await top('filters')]).toMatchObject([{ y: 300 }, under]);
      // Back gives the page home's place again
      await page.evaluate(() => history.back());
      await settle('/');
      await page.waitForFunction(() => scrollY === 500, null, { timeout: 5000 }).catch(() => {});
      expect(await state()).toMatchObject({ page: 'scroll-home', y: 500 });
      // A sheet leaves the page where it was, and shows on the window
      await page.click(id('open-sheet'));
      await settle('/sheet');
      // Once it has slid up
      await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running'), null, { timeout: 5000 });
      expect([await state(), await top('route-sheet') >= 0, await bottom('route-sheet') <= 600]).toMatchObject([{ page: 'scroll-home', y: 500, position: { 'route-sheet': 'fixed' } }, true, true]);
      await page.evaluate(() => history.back());
      await settle('/');
      // A scroller whose app hears its scroll is the page's too, and hears the page's scrolls
      await page.click(id('open-log'));
      await settle('/log');
      expect(await state()).toMatchObject({ page: 'scroll-log', y: 0 });
      await page.evaluate(() => scrollTo(0, 400));
      await page.waitForFunction(() => document.querySelector('[data-testid="heard"]')?.textContent === 'heard 400', null, { timeout: 5000 }).catch(() => {});
      expect(await page.textContent(id('heard'))).toBe('heard 400');
      await page.evaluate(() => history.back());
      await settle('/');
      // A clear bar lies over the page's top: the content starts at the route's top, under the bar, whose ground
      // comes as the page scrolls under it
      const bar = (name) => `[data-testid="route-${name}"] > header`;
      const clear = (name, mark) => page.waitForFunction(([bar, mark]) => document.querySelector(bar).getAttribute('data-exact-clear') === mark, [bar(name), mark], { timeout: 5000 });
      const barBottom = (name) => page.evaluate((bar) => Math.round(document.querySelector(bar).getBoundingClientRect().bottom), bar(name));
      const ground = () => page.evaluate((bar) => { const style = getComputedStyle(document.querySelector(bar)); return [style.position, style.backgroundColor]; }, bar('clear'));
      await page.click(id('open-clear'));
      await settle('/clear');
      await clear('clear', '');
      expect([await state(), await top('scroll-clear'), await ground()]).toMatchObject([{ page: 'scroll-clear', y: 0 }, 0, ['fixed', 'rgba(0, 0, 0, 0)']]);
      await page.evaluate(() => scrollTo(0, 300));
      await clear('clear', 'scrolled');
      expect([await top('scroll-clear'), (await ground())[1]]).toEqual([-300, await page.evaluate(() => getComputedStyle(document.querySelector('[data-testid="route-home"] > header')).backgroundColor)]);
      // The route makes its bar opaque while it scrolls the page, and the content starts below the bar; clear again,
      // under it
      await page.evaluate(() => scrollTo(0, 0));
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('clear', null);
      expect([await state(), await top('scroll-clear')]).toMatchObject([{ page: 'scroll-clear', y: 0 }, await barBottom('clear')]);
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('clear', '');
      expect(await top('scroll-clear')).toBe(0);
      await page.evaluate(() => history.back());
      await settle('/');
      // A clear bar whose author gives it a bottom margin keeps what follows below it, as its inner scroller would be
      await page.click(id('open-gap'));
      await settle('/gap');
      await clear('gap', '');
      expect([await state(), await top('scroll-gap')]).toMatchObject([{ page: 'scroll-gap', y: 0 }, await barBottom('gap') + 16]);
      await page.evaluate(() => history.back());
      await settle('/');
      // A box between a clear bar and the scroller, which held would lie over the bar, keeps the route's own scroller,
      // through the bar turning opaque, when the route scrolls the page with the box held under the bar, and clear again
      await page.click(id('open-strip'));
      await settle('/strip');
      await clear('strip', '');
      const inner = await state();
      expect(inner).toMatchObject({ page: null, mode: null });
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('strip', null);
      // The root keeps its `display` as the page turns to the route's scroller: a change of it builds every box again
      expect([await state(), await top('filters'), await top('scroll-strip')]).toMatchObject([{ page: 'scroll-strip', mode: 'route', root: inner.root }, await barBottom('strip'), await bottom('filters')]);
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('strip', '');
      expect(await state()).toMatchObject({ page: null, mode: null });
      await page.evaluate(() => history.back());
      await settle('/');
      // A composer below the scroller, and a scroller marked `document=false`, keep the route's own scroller
      for (const name of ['chat', 'kept']) {
        await page.click(id(`open-${name}`));
        await settle(`/${name}`);
        expect([name, await state()]).toMatchObject([name, { page: null, mode: null, y: 0 }]);
        await page.evaluate(() => history.back());
        await settle('/');
      }
    } finally { await browser.close(); server.stop(true); }
  });
}, 240000);

const SPLIT = `routes nav
  home "/"
    alpha "/a"

component Split
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\` navigationSplit="split" position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
          header
            text e.name role="heading" aria-level=1
          scroll flex=1 min-height=0 testId=\`scroll-\${e.name}\`
            if e.name == "home"
              list
                link href="/a" testId="row-alpha"
                  text "Alpha"
            column height=2000
`;

// A split's detail scrolls the page beside its list, which stays where it is as the page scrolls; a resize into the split
// and out of it keeps the page's place, since the same scroller is the page's in both: its content stays where it was in
// the window as the bar's height changes. The bar is fixed to the window (page-scroll.js `hold`), and in the split it
// reaches under the list to the window's start, so Safari colors its toolbar from it, while its title stays in the
// detail and the list takes a tap at its own top.
chromeTest('a split\'s detail scrolls the page beside its list, through a resize', async () => {
  await splitPage(async (page, server) => {
    const state = () => page.evaluate(() => {
      const box = (id, inside = '') => { const b = document.querySelector(`[data-testid="${id}"]${inside}`).getBoundingClientRect(); return [b.left, b.top, b.width, b.height].map(Math.round); };
      return {
        page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
        y: Math.round(scrollY),
        split: document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split'),
        list: box('route-home'),
        detailLeft: box('route-alpha')[0],
        bar: box('route-alpha', ' > header[data-exact-page-held]'),
        title: box('route-alpha', ' > header [role="heading"]')[0],
        listTop: document.elementFromPoint(100, 10)?.closest('[data-testid^="route-"]')?.getAttribute('data-testid'),
        content: box('scroll-alpha')[1],
        wide: document.documentElement.scrollWidth > document.documentElement.clientWidth,
      };
    });
    await page.goto(new URL('/a', server.url).href);
    await page.waitForFunction(() => !!globalThis.exact?.ready && !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    const { content } = await state();
    await page.evaluate(() => scrollTo(0, 700));
    const phone = await state();
    expect(phone).toMatchObject({ page: 'scroll-alpha', y: 700, split: null, bar: [0, 0, 390, expect.any(Number)], content: content - 700 });
    await page.setViewportSize({ width: 1100, height: 600 });
    await page.waitForFunction(() => document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split') === 'detail', null, { timeout: 5000 });
    const split = await state();
    expect(split).toMatchObject({ page: 'scroll-alpha', split: 'detail', list: [0, 0, 320, 600], detailLeft: 320, bar: [0, 0, 1100, expect.any(Number)], title: 320 + phone.title, listTop: 'route-home', content: phone.content, wide: false });
    await page.evaluate(() => scrollTo(0, 300));
    expect(await state()).toMatchObject({ page: 'scroll-alpha', y: 300, list: [0, 0, 320, 600], detailLeft: 320, bar: [0, 0, 1100, split.bar[3]], listTop: 'route-home', content: phone.content + split.y - 300 });
    // A wheel over the list scrolls it to its end, and one more there goes no further: the detail keeps its place
    await page.mouse.move(160, 300);
    await page.mouse.wheel(0, 5000);
    await page.waitForFunction(() => { const list = document.querySelector('[data-testid="scroll-home"]'); return list.scrollTop + list.clientHeight >= list.scrollHeight - 1; }, null, { timeout: 5000 });
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(500);
    expect(await state()).toMatchObject({ y: 300 });
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForFunction(() => !document.querySelector('[data-testid="route-alpha"]').hasAttribute('data-exact-split'), null, { timeout: 5000 });
    expect(await state()).toMatchObject({ page: 'scroll-alpha', split: null, detailLeft: 0, bar: phone.bar, content: phone.content + split.y - 300, wide: false });
  });
}, 240000);

// The list alone scrolls the page on a phone, in flow while it does; widened, it splits again, as the route its author
// placed, and narrowed, it scrolls the page again
chromeTest('a list that scrolled the page alone splits again as the window widens', async () => {
  await splitPage(async (page, server) => {
    const state = () => page.evaluate(() => ({
      page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
      split: document.querySelector('[data-testid="route-home"]').getAttribute('data-exact-split'),
    }));
    await page.goto(new URL('/', server.url).href);
    await page.waitForFunction(() => !!globalThis.exact?.ready && !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: 'scroll-home', split: null });
    await page.setViewportSize({ width: 1100, height: 600 });
    await page.waitForFunction(() => document.querySelector('[data-testid="route-home"]').hasAttribute('data-exact-split'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: null, split: 'list' });
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForFunction(() => !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: 'scroll-home', split: null });
  });
}, 240000);

/** `run(page, server)` with the split fixture served and a page 390 by 600. */
async function splitPage(run) {
  await renderedPages(SPLIT, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      await run(await browser.newPage({ viewport: { width: 390, height: 600 } }), server);
    } finally { await browser.close(); server.stop(true); }
  });
}
