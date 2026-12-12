// Both web targets' timer-wait cover prepends ahead of `<head>` so `head + body` and `<body>:last-child` both hold
// without invalidating `<body>`, still reports viewport intersection through `IntersectionObserver`, and creates no
// cover when `IntersectionObserver` is absent (LLP 1147, #2652).
import { expect } from 'bun:test';
import { resolve } from 'node:path';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { need } from '../../scripts/coverage.mjs';

const chromeTest = need('chrome', chromium().unavailable);
const WEB_JS = import.meta.dir;
const WEB = resolve(WEB_JS, '../web');
const FILES = new Map([
  ['/js/timer-waits.js', resolve(WEB_JS, 'timer-waits.js')],
  ['/js/beat.js', resolve(WEB_JS, 'beat.js')],
  ['/js/timer-observations.js', resolve(WEB_JS, 'timer-observations.js')],
  ['/web/timer-waits-glue.js', resolve(WEB, 'timer-waits-glue.js')],
  ['/web/timer-observations.js', resolve(WEB, 'timer-observations.js')],
]);

function moduleServer() {
  const count = 200;
  const items = Array.from({ length: count }, (_, i) => `<div class="row" data-i="${i}">item ${i}</div>`).join('');
  const childHtml = `<!doctype html><html><head><style>
    html > :last-child > main { color: rgb(1, 2, 3); }
    head + body { color: rgb(4, 5, 6); }
    [data-testid="list"] > :last-child > * { --item-last: 1; }
  </style></head><body><main data-testid="list">${items}</main></body></html>`;
  const hostHtml = `<!doctype html><html><body style="margin:0"><iframe id="frame" src="/child" style="display:block;width:300px;height:200px;border:0"></iframe></body></html>`;
  return Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === '/child') return new Response(childHtml, { headers: { 'content-type': 'text/html' } });
      if (path === '/host') return new Response(hostHtml, { headers: { 'content-type': 'text/html' } });
      if (path === '/js/rt-link.js') return new Response('export const rt = (globalThis.__rt ??= {});', { headers: { 'content-type': 'text/javascript' } });
      const file = FILES.get(path);
      if (file) return new Response(Bun.file(file), { headers: { 'content-type': 'text/javascript' } });
      return new Response('not found', { status: 404 });
    },
  });
}

async function traceEvents(cdp, action) {
  const events = [];
  const onData = ({ value }) => events.push(...value);
  const done = new Promise(resolve => cdp.once('Tracing.tracingComplete', resolve));
  cdp.on('Tracing.dataCollected', onData);
  await cdp.send('Tracing.start', {
    categories: 'devtools.timeline,disabled-by-default-devtools.timeline.invalidationTracking',
    transferMode: 'ReportEvents',
  });
  try {
    const result = await action();
    await cdp.send('Tracing.end');
    await done;
    return { result, events };
  } finally {
    cdp.off('Tracing.dataCollected', onData);
  }
}

for (const target of ['js', 'wasm']) {
  chromeTest(`${target}: timerWaits keeps head + body and body :last-child without invalidating body and still observes viewport intersection`, async () => {
    const server = moduleServer();
    const browser = await suiteBrowser('chromium');
    try {
      // 1. Verify :last-child preservation and zero whole-document style invalidation on boot.
      const page = await browser.newPage({ viewport: { width: 400, height: 300 } });
      await page.goto(new URL('/child', server.url).href);
      // Pre-import modules and settle initial style before tracing the cover insertion itself.
      await page.evaluate(async target => {
        if (target === 'js') {
          const { rt } = await import('/js/rt-link.js');
          const { timerWaits } = await import('/js/timer-waits.js');
          Object.assign(rt, {
            clock: { now: 0, agent: false, timers: [] },
            wall: () => performance.now(),
            nextMutation: () => Infinity,
            busy: () => false,
            advance: () => false,
            drive() {},
            fireTimer() {},
          });
          globalThis.__install = () => timerWaits();
        } else {
          const { createWaitObserver } = await import('/web/timer-waits-glue.js');
          globalThis.__install = () => {
            globalThis.__observer = createWaitObserver({
              now: () => performance.now(),
              read: () => [-1, -1, -1, -1],
              release: () => ({ waitContinue: false }),
              demand: () => false,
              next: () => Infinity,
              requestFrame() {},
            });
          };
        }
        getComputedStyle(document.documentElement).color;
        getComputedStyle(document.querySelector('main')).color;
      }, target);

      const before = await page.evaluate(() => ({
        lastChild: document.body.matches(':last-child'),
        adjacent: document.body.matches('head + body'),
        bodyColor: getComputedStyle(document.body).color,
        mainColor: getComputedStyle(document.querySelector('main')).color,
      }));
      expect(before).toEqual({ lastChild: true, adjacent: true, bodyColor: 'rgb(4, 5, 6)', mainColor: 'rgb(1, 2, 3)' });

      const cdp = await page.context().newCDPSession(page);
      const { result: after, events } = await traceEvents(cdp, () => page.evaluate(() => {
        globalThis.__install();
        // Force style read on <html>, as syncThemeColor() does after mount().
        const rootColor = getComputedStyle(document.documentElement).color;
        const bodyColor = getComputedStyle(document.body).color;
        const mainColor = getComputedStyle(document.querySelector('main')).color;
        const cover = [...document.documentElement.children].find(el => el.localName === 'div' && el.getAttribute('aria-hidden') === 'true');
        const rect = cover?.getBoundingClientRect();
        return {
          rootColor,
          lastChild: document.body.matches(':last-child'),
          adjacent: document.body.matches('head + body'),
          bodyColor,
          mainColor,
          beforeHead: cover === document.documentElement.firstElementChild && cover?.nextElementSibling === document.head,
          css: cover ? [cover.style.position, cover.style.pointerEvents] : null,
          rect: rect ? [rect.left, rect.top, rect.width, rect.height] : null,
        };
      }));
      await cdp.detach();

      expect(after.lastChild).toBe(true);
      expect(after.adjacent).toBe(true);
      expect(after.bodyColor).toBe('rgb(4, 5, 6)');
      expect(after.mainColor).toBe('rgb(1, 2, 3)');
      expect(after.beforeHead).toBe(true);
      expect(after.css).toEqual(['fixed', 'none']);
      expect(after.rect).toEqual([0, 0, 400, 300]);

      const recalcs = events.filter(e => e.name === 'UpdateLayoutTree');
      const totalElements = recalcs.reduce((sum, e) => sum + (e.args?.elementCount ?? 0), 0);
      const bodySubtreeOrLastChildInvalidations = events.filter(e =>
        e.name === 'StyleRecalcInvalidationTracking'
        && ((e.args?.data?.nodeName === 'BODY' && e.args?.data?.subtree === true)
          || /last-child/i.test(JSON.stringify(e.args ?? {}))),
      );
      expect(bodySubtreeOrLastChildInvalidations).toEqual([]);
      expect(totalElements).toBeLessThan(10);

      if (target === 'wasm') {
        expect(await page.evaluate(() => {
          globalThis.__observer.dispose();
          return [...document.documentElement.children].filter(el => el.localName === 'div' && el.getAttribute('aria-hidden') === 'true').length;
        })).toBe(0);
      }
      await page.close();

      // 2. Verify viewport intersection fires on cover when an iframe scrolls out of the viewport.
      const hostPage = await browser.newPage({ viewport: { width: 400, height: 300 } });
      await hostPage.goto(new URL('/host', server.url).href);
      const frame = hostPage.frames().find(f => f.url().endsWith('/child'));
      expect(frame).toBeDefined();
      await frame.evaluate(async target => {
        const seen = globalThis.__seen = [];
        const RealIO = globalThis.IntersectionObserver;
        globalThis.IntersectionObserver = class extends RealIO {
          constructor(cb, opts) {
            super((entries, obs) => {
              for (const entry of entries) seen.push(entry.isIntersecting);
              cb(entries, obs);
            }, opts);
          }
        };
        if (target === 'js') {
          const { rt } = await import('/js/rt-link.js');
          const { timerWaits } = await import('/js/timer-waits.js');
          globalThis.__fired = [];
          Object.assign(rt, {
            clock: { now: 0, agent: false, timers: [] },
            wall: () => 10,
            nextMutation: () => Infinity,
            busy: () => false,
            advance: () => false,
            drive() {},
            fireTimer(t) { globalThis.__fired.push(t.name); },
          });
          timerWaits();
          // Start scroll activity and hold a scrollend timer; offscreen intersection must admit it.
          const scroller = document.querySelector('main');
          document.dispatchEvent(new Event('scroll', { bubbles: false }));
          rt.clock.timers.push({ name: 'scroll-task', i: 0, due: 10, ms: 10, once: true, wait: 3 });
          rt.clock.now = 10;
          rt.timerWait.check();
        } else {
          const { createWaitObserver } = await import('/web/timer-waits-glue.js');
          globalThis.__released = [];
          let held = true;
          const observer = createWaitObserver({
            now: () => 10,
            read: () => held ? [-1, -1, -2, -1] : [-1, -1, -1, -1],
            release(kinds) {
              if (kinds & 8) { held = false; globalThis.__released.push(kinds); }
              return { waitContinue: false };
            },
            demand: () => false,
            next: () => Infinity,
            requestFrame() {},
          });
          document.dispatchEvent(new Event('scroll', { bubbles: false }));
          observer.check();
        }
      }, target);
      await frame.waitForFunction(() => globalThis.__seen.includes(true), null, { timeout: 5000 });
      expect(await frame.evaluate(t => t === 'js' ? globalThis.__fired : globalThis.__released, target)).toEqual([]);
      // Push the iframe out of the viewport: cover stops intersecting and releases the held scrollend wait.
      await hostPage.evaluate(() => { document.getElementById('frame').style.marginTop = '2000px'; });
      await frame.waitForFunction(() => globalThis.__seen.at(-1) === false, null, { timeout: 5000 });
      expect(await frame.evaluate(t => t === 'js' ? globalThis.__fired.length : globalThis.__released.length, target)).toBe(1);
      await hostPage.close();

      // 3. Verify no cover element is inserted when IntersectionObserver is absent.
      const noIoPage = await browser.newPage({ viewport: { width: 400, height: 300 } });
      await noIoPage.goto(new URL('/child', server.url).href);
      const noIo = await noIoPage.evaluate(async target => {
        delete globalThis.IntersectionObserver;
        const beforeCount = document.documentElement.children.length;
        if (target === 'js') {
          const { rt } = await import('/js/rt-link.js');
          const { timerWaits } = await import('/js/timer-waits.js');
          Object.assign(rt, {
            clock: { now: 0, agent: false, timers: [] },
            wall: () => 0, nextMutation: () => Infinity, busy: () => false,
            advance: () => false, drive() {}, fireTimer() {},
          });
          timerWaits();
        } else {
          const { createWaitObserver } = await import('/web/timer-waits-glue.js');
          const observer = createWaitObserver({
            now: () => 0, read: () => [-1, -1, -1, -1], release: () => ({ waitContinue: false }),
            demand: () => false, next: () => Infinity, requestFrame() {},
          });
          observer.dispose();
        }
        return {
          added: document.documentElement.children.length - beforeCount,
          lastChild: document.body.matches(':last-child'),
          adjacent: document.body.matches('head + body'),
        };
      }, target);
      expect(noIo).toEqual({ added: 0, lastChild: true, adjacent: true });
      await noIoPage.close();
    } finally {
      await browser.close();
      server.stop(true);
    }
  }, 60000);
}
