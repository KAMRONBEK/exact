import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {publishedPage, webPublisher, withBrowserApp} from './browser.mjs';

const meter = {
  'app.json': '{"app":{"id":"test.pause","name":"Pause"},"packages":["local/meter"]}',
  'modules/meter/module.contract': 'module:\n  stream ticks: number lossless(8)\n',
  'modules/meter/web/index.mjs': `
export async function* ticks({signal}) {
  signal.addEventListener("abort", () => events.push("abort"));
  try {
    while (window.pulls < 33 && !signal.aborted) yield ++window.pulls;
  } finally { events.push("closed"); }
}
`,
};

export function registerScriptStreams(writeApp) {
  test('a paused app.ts reader survives persisted pagehide and aborts before return on exit', () =>
    withBrowserApp('pagehide', async (root, browser) => {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `routes nav:
  home "/" render=build
  total "/total" render=build
component App:
  resource count = read() as shape number else empty()
  resource sum = total() as shape number
  view:
    main:
      if top(nav).name == "home":
        text \`Count \${count}\` testId="value"
      else:
        text \`Total \${sum}\`
`,
        'app.ts': `import { ticks } from "local/meter";
export const total = async () => 7;
export function read(): AsyncIterator<number> {
  const start = ticks()[Symbol.asyncIterator];
  const it = start();
  return {
    next: () => it.next(),
    return() {
      console.log("return");
      return it.return!();
    }
  };
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.events = [];
        window.pulls = 0;
        console.log = line => window.events.push(line);
        Object.defineProperty(window, 'scheduler', {value: {
          yield: () => new Promise(resolve => window.resume = resolve).finally(() => window.resume = null),
        }});
      }});
      const hide = persisted => page.evaluate(persisted =>
        dispatchEvent(new PageTransitionEvent('pagehide', {persisted})), persisted);
      expect(readFileSync(join(root, 'site/total/index.html'), 'utf8')).not.toContain('$sourceResult');
      for (let i = 1; i <= 32; i++) {
        await page.waitForFunction(() => window.resume);
        if (i === 1) await hide(true);
        const state = await page.evaluate(async () => {
          await new Promise(requestAnimationFrame);
          return [window.pulls, document.querySelector('[data-testid="value"]').textContent, window.events];
        });
        expect(state).toEqual([i, 'Count ' + i, []]);
        if (i < 32) await page.evaluate(() => window.resume());
      }
      await hide(false);
      await page.evaluate(() => window.resume());
      await page.waitForFunction(() => window.events.includes('closed'));
      expect(await page.evaluate(() => window.events)).toEqual(['abort', 'return', 'closed']);
    }), 30000);

  test('a failed app.ts reader aborts before return and never pulls another value', () =>
    withBrowserApp('failed-read', async (root, browser) => {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `component App:
  state mode = "shape"
  resource count = read(mode) as shape number else empty()
  derive ratio = 1 / (count - 1)
  action change(value: string):
    mode = value
  view:
    column:
      text (match failure(count) { case some(f) => f.code, case none => "ok" }) testId="code"
      text ratio.toString()
      button "throw" press=change("throw")
      button "refuse" press=change("refuse")
`,
        'app.ts': `import { ticks } from "local/meter";
export function read(mode: string): AsyncIterator<number> {
  const start = ticks()[Symbol.asyncIterator];
  const it = start();
  return {
    async next() {
      const step = await it.next();
      if (mode === "throw") throw Error("read failed");
      if (mode === "shape" && step.value === 1) return {done:false, value:"bad" as unknown as number};
      return step;
    },
    return() {
      console.log("return");
      return it.return!();
    }
  };
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.events = [];
        window.pulls = 0;
        console.log = line => window.events.push(line);
      }});
      // In the last case the value has the right shape, but the derived ratio is infinite.
      const outcomes = [];
      for (const mode of ['shape', 'throw', 'refuse']) {
        if (mode !== 'shape') {
          await page.evaluate(() => { window.events = []; window.pulls = 0; });
          await page.getByRole('button', {name:mode}).click();
        }
        await page.waitForFunction(() => window.events.includes('closed'));
        outcomes.push(await page.evaluate(() =>
          [document.querySelector('[data-testid="code"]').textContent, window.pulls, window.events]));
      }
      expect(outcomes).toEqual(['shape', 'error', 'error'].map(code => [code, 1, ['abort', 'return', 'closed']]));
    }), 30000);

  test('streamed pages stop reading when both the value and the failure refuse to render', () =>
    withBrowserApp('page-refusal', async (root, browser) => {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `component App:
  resource feed = read(cursor)
    pages cursor: number
    next p => some(p)
    limit 2
    as shape number
  derive ratio = 1 / (feed.length == 0 && !failed(feed) ? 1 : 0)
  view:
    text ratio.toString()
`,
        'app.ts': `import { ticks } from "local/meter";
export async function* read(cursor: number | null) {
  try {
    for await (const tick of ticks()) yield tick;
  } finally { console.log("return"); }
}`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.events = [];
        window.pulls = 0;
        console.log = line => window.events.push(line);
      }});
      await page.waitForFunction(() => events.includes('return') || pulls > 1);
      expect(await page.evaluate(() => [pulls, events])).toEqual([1, ['abort', 'closed', 'return']]);
    }), 30000);

  const rooms = {
    'app.json': '{"app":{"id":"test.rooms","name":"Rooms"},"packages":["local/link"]}',
    'modules/link/module.contract': 'module:\n  stream counts(room: string): number lossless(8)\n',
    'modules/link/web/index.mjs': `
globalThis.feeds = [];
export async function* counts({room}, {signal}) {
  const feed = {room, stops: 0, values: [], wake() {}};
  feeds.push(feed);
  signal.addEventListener("abort", () => feed.wake());
  try {
    for (;;) {
      while (!feed.values.length && !signal.aborted) await new Promise(resolve => feed.wake = resolve);
      if (signal.aborted) return;
      yield feed.values.shift();
    }
  } finally { feed.stops++; }
}
`,
  };

  test('streamed pages keep the suffix until its replacement arrives', () =>
    withBrowserApp('streamed-pages', async (root, browser) => {
      const app = writeApp(root, {
        ...rooms,
        'app.contract': `type Page = { items: string[], token: string? }
component App:
  state enabled = true
  resource feed = batch(cursor)
    pages cursor: string
    next p => p.token
    limit 3
    when enabled
    as shape Page
  derive items = feed.map(p => p.items).flat()
  action advance:
    more feed
  action again:
    retry feed
  action stop:
    enabled = false
  view:
    column:
      text \`\${items.join("")} \${pendingMore(feed)} \${failed(feed)} \${failedMore(feed)}\` testId="state"
      button "More" press=advance
      text (match failureMore(feed) { case some(f) => f.message, case none => "" }) testId="error"
      button "Retry" press=again
      button "Stop" press=stop
`,
        'app.ts': `import { counts } from "local/link";
export async function* batch(cursor: string | null) {
  for await (const n of counts({ room: cursor ?? "first" })) {
    if (n < 0) throw Error("offline");
    yield { items: ["ABCXDEFGHIJ"[n]], token: ["b","c",null,"c","e","f",null,null,"f",null,"k"][n] };
  }
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser);
      const click = name => page.getByRole('button', {name}).click();
      const live = async (...expected) => {
        await page.waitForFunction(names => window.feeds &&
          JSON.stringify(feeds.filter(f => !f.stops).map(f => f.room)) === JSON.stringify(names), expected);
      };
      const send = (room, n) => page.evaluate(([room, n]) => {
        const feed = feeds.find(f => f.room === room && !f.stops);
        feed.values.push(n);
        feed.wake();
      }, [room, n]);
      const shows = (items, pending = false, failed = false) => page.waitForFunction(text =>
        document.querySelector('[data-testid="state"]').textContent === text,
        `${items} ${pending} false ${failed}`);
      await live('first');
      await send('first', 4);
      await shows('D');
      await click('More');
      await live('first', 'e');
      await send('e', 5);
      await shows('DE');
      await send('first', -1);
      await live('e');
      await click('Retry');
      await live('e', 'first');
      await click('More');
      await shows('DE', true);
      await send('first', 4);
      await live('e', 'first', 'f');
      await send('first', 0);
      await shows('AE', true);
      await live('first', 'b');
      await send('b', 1);
      await shows('AB', true);
      await live('first', 'b', 'c');
      await send('c', 2);
      await shows('ABC');
      await send('b', 3);
      await shows('AXC');
      await live('first', 'b', 'c');
      await send('first', 4);
      await shows('DXC', true);
      await live('first', 'e');
      await send('e', 5);
      await shows('DEC', true);
      await live('first', 'e', 'f');
      await send('f', 6);
      await shows('DEF');
      await send('e', -1);
      await shows('DEF', false, true);
      expect(await page.getByTestId('error').textContent()).toContain('page 2:');
      await live('first', 'f');
      await send('f', 7);
      await shows('DEG', false, true);
      await send('f', -1);
      await live('first');
      expect(await page.getByTestId('error').textContent()).toContain('page 2:');
      await click('Retry');
      await live('first', 'e');
      await send('e', 8);
      await shows('DHG', false, true);
      expect(await page.getByTestId('error').textContent()).toContain('page 3:');
      await click('Retry');
      await live('first', 'e', 'f');
      await send('f', 7);
      await shows('DHG');
      await send('first', -1);
      await page.getByText('DHG false true false', {exact: true}).waitFor();
      await click('Retry');
      await live('e', 'f', 'first');
      await send('e', 10);
      await shows('DJG', true);
      await live('e', 'first');
      await send('first', 4);
      await live('e', 'first', 'k');
      await send('first', 9);
      await shows('I');
      await live('first');
      await send('first', 0);
      await shows('A');
      await click('More');
      await live('first', 'b');
      await send('b', 1);
      await shows('AB');
      await send('b', 0);
      await shows('AB', false, true);
      expect(await page.getByTestId('error').textContent()).toBe('page 2: non-advancing pagination cursor');
      await live('first');
      await click('Stop');
      await live();
      expect(await page.evaluate(() => feeds.map(f => f.stops))).toEqual(Array(13).fill(1));
    }), 30000);

  test('each key and each screen follows its own app.ts reader', () =>
    withBrowserApp('keyed-reads', async (root, browser) => {
      const app = writeApp(root, {
        ...rooms,
        'app.contract': `routes nav:
  home "/" Home
  room "/room/:name" Room
  notfound Home
component App:
  state rooms = ["a", "b", "c"]
  resource last = heard(room) for room in rooms key=room as shape string
  action drop:
    rooms = ["c", "a"]
  action restore:
    rooms = ["c", "a", "b"]
  action open:
    nav = push(nav, path("room", "d"))
  action leave:
    nav = back(nav)
  action restart:
    nav = reset(nav, path("home"))
  view:
    column:
      text \`\${last.join(" ")} \${pending(last)} \${failed(last)}\` testId="last"
      button "Drop" press=drop
      button "Restore" press=restore
      button "Open" press=open
      button "Leave" press=leave
      button "Restart" press=restart
      outlet
component Home:
  view:
    text "Home"
component Room:
  props:
    name: string
  resource mine = heard(name) as shape string else empty()
  view:
    text \`\${mine} \${pending(mine)}\` testId="mine"
`,
        'app.ts': `import { counts } from "local/link";
export async function* heard(room: string) {
  try {
    for await (const count of counts({ room })) yield room + count;
  } finally { console.log("finished " + room); }
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.finished = [];
        const log = console.log;
        console.log = line => line.startsWith('finished ') ? window.finished.push(line.slice(9)) : log(line);
      }});
      const click = name => page.getByRole('button', {name, exact: true}).click();
      const opened = n => page.waitForFunction(n => window.feeds?.length === n, n);
      const send = (feed, value) => page.evaluate(([feed, value]) => {
        feeds[feed].values.push(value);
        feeds[feed].wake();
      }, [feed, value]);
      const shows = (id, text) => page.waitForFunction(([id, text]) =>
        document.querySelector(`[data-testid="${id}"]`)?.textContent === text, [id, text]);
      const finished = async rooms => {
        await page.waitForFunction(n => window.finished.length >= n, rooms.length);
        expect(await page.evaluate(() => window.finished)).toEqual(rooms);
      };
      await opened(3);
      expect(await page.evaluate(() => feeds.map(f => f.room))).toEqual(['a', 'b', 'c']);
      await send(2, 1);
      await shows('last', '  c1 true false');
      await send(0, 1);
      await send(1, 1);
      await shows('last', 'a1 b1 c1 false false');
      await send(1, 2);
      await shows('last', 'a1 b2 c1 false false');

      await click('Drop');
      await finished(['b']);
      await send(2, 2);
      await send(0, 2);
      await shows('last', 'c2 a2 false false');
      await click('Restore');
      await opened(4);
      await shows('last', 'c2 a2  true false');
      await send(3, 3);
      await shows('last', 'c2 a2 b3 false false');

      await click('Open');
      await opened(5);
      await shows('mine', ' true');
      await click('Leave');
      await finished(['b', 'd']);
      await click('Open');
      await opened(6);
      await send(5, 4);
      await shows('mine', 'd4 false');
      expect(await page.evaluate(() => window.finished)).toEqual(['b', 'd']);

      await click('Restart');
      await opened(9);
      await shows('last', '   true false');
      await page.waitForFunction(() => window.finished.length === 6);
      expect(await page.evaluate(() => feeds.slice(6).map(f => f.room))).toEqual(['c', 'a', 'b']);
      for (const [feed, value] of [[8, 5], [6, 6], [7, 7]]) await send(feed, value);
      await shows('last', 'c6 a7 b5 false false');
      await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide', {persisted: false})));
      await page.waitForFunction(() => window.finished.length === 9);
      expect(await page.evaluate(() => window.finished.toSorted().join(''))).toBe('aabbbccdd');
      expect(await page.evaluate(() => feeds.map(f => f.stops))).toEqual(Array(9).fill(1));
    }), 30000);

  for (const [name, resource, source] of [
    ['row', 'total(room) for room in ["x"] key=room as shape string',
      'export function total(room: string): string { return room; }'],
    ['pages', `total(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page`,
      'export function total(cursor: string | null) { return { token: null }; }'],
    ['scalar', 'total() as shape string', 'export function total(): string { return "x"; }'],
    ['quoted', 'total() as shape string', 'async function fn() { return "x"; } export { fn as "total" };'],
  ]) test('app.ts omits the reader for a single answer, ' + name, () => {
    const root = mkdtempSync(join(tmpdir(), 'exact-single-'));
    try {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `type Page = { token: string? }
component App:
  resource first = read() as shape number
  resource result = ${resource}
  view:
    column:
      text first.toString()
      text result.length.toString()
`,
        'app.ts': `import { ticks } from "local/meter";
export async function read() {
  for await (const tick of ticks()) return tick;
  return 0;
}
${source}`,
      });
      const out = join(root, 'site');
      const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', out]);
      expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
      expect(readFileSync(join(out, 'index.html'), 'utf8').includes('$sourceResult')).toBe(false);
    } finally {
      rmSync(root, {recursive:true, force:true});
    }
  }, 30000);
}
