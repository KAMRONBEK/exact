// `visitVisible()` in a browser: what a covered page, a hidden pane and an unselected tab pause.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

// `advance(ms)` runs each callback that comes due, in order.
const clock = `let now = 0, serial = 0;
const queue = new Map();
globalThis.exactClock = {
  now: () => now,
  set: (f, delay) => { queue.set(++serial, {f, at: now + delay}); return serial; },
  clear: id => queue.delete(id),
};
globalThis.armed = () => queue.size > 0;
globalThis.advance = ms => {
  const end = now + ms;
  for (;;) {
    const next = [...queue].filter(([, x]) => x.at <= end).sort((a, b) => a[1].at - b[1].at || a[0] - b[0])[0];
    if (!next) break;
    now = next[1].at;
    queue.delete(next[0]);
    next[1].f();
  }
  now = end;
};`;

const base = `routes nav:
  reader "/" Reader:
    note "/note" Note

component App:
  action follow(url: string):
    nav = push(nav, url)
  action back:
    nav = back(nav)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow width="100%" height="100%":
      outlet
      row position="absolute" top=0 right=0 z-index=9:
        button "Back" press=back testId="back"

component Reader:
  state seconds = 0
  action count:
    seconds = seconds + 1
  task clock when visitVisible():
    every(1000, count)
  view:
    column position="absolute" inset=0:
      text \`\${seconds}\` testId="screen"
      Timer(limit=9)
      link "Note" href="/note" testId="note"

component Timer(limit: number):
  state beats = 0
  state always = 0
  action beat:
    beats = beats + 1
  action on:
    always = always + 1
  task clock when beats < limit && visitVisible():
    every(1000, beat)
  task other mount:
    every(1000, on)
  view:
    text \`\${beats} \${always}\` testId="child"

component Note:
  view:
    column position="absolute" inset=0:
      text "Note"
`;

/** The app with each of `edits` made, which have to match. */
const edit = (...edits) => edits.reduce((source, [from, to]) => {
  if (!source.includes(from)) throw new Error('The app has no ' + from);
  return source.replace(from, to);
}, base);

let dir, browser;
beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-visit-visible-'));
  browser = await suiteBrowser();
});
afterAll(async () => {
  await browser?.close();
  if (dir) rmSync(dir, {recursive: true, force: true});
});

async function open(name, source, path, {width = 900, flags = [], items, timers = true, fold = false, embed = false} = {}) {
  const at = join(dir, name), site = join(at, 'site');
  mkdirSync(at);
  writeFileSync(join(at, 'app.contract'), source);
  const id = 'com.example.visible';
  writeFileSync(join(at, 'app.json'), JSON.stringify({name, id, app: {id, name}}));
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', at, '--out', site, ...flags, ...(embed ? ['--embed', '--history', 'memory'] : [])]);
  if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  await page.setViewportSize({width, height: 600});
  if (fold) {
    const session = await page.context().newCDPSession(page);
    await session.send('Emulation.setDeviceMetricsOverride', {
      width, height: 600, deviceScaleFactor: 1, mobile: true,
      displayFeature: {orientation: 'vertical', offset: width / 2 - 10, maskLength: 20},
    });
  }
  await page.addInitScript(clock);
  await page.route('https://notes.example/**', route => {
    items?.push(route.request().url());
    return route.fulfill({json: `item ${items?.length}`, headers: {'access-control-allow-origin': '*'}});
  });
  await page.route('https://app.test/**', route => {
    const file = new URL(route.request().url()).pathname;
    if (embed && file === '/') return route.fulfill({contentType: 'text/html', body: `<!doctype html><div style="height: 500px"></div>
      <script type="module">import {mount} from '/index.js'; mount(document.querySelector('div'));</script>`});
    return route.fulfill({path: join(site, /\.\w+$/.test(file) ? file : join(file, 'index.html'))});
  });
  await page.goto('https://app.test' + path);
  if (timers) await page.waitForFunction(() => armed());
  const read = async () => (await page.locator('[data-testid=screen]').first().textContent()) + ' ' +
    (await page.locator('[data-testid=child]').first().textContent());
  return {
    page,
    /** The reading after `ms`: the screen's timer, the component's, and one that never pauses. */
    async after(ms) {
      await page.evaluate(ms => new Promise(done => setTimeout(() => { advance(ms); done(); })), ms);
      return read();
    },
    /** Two frames, in which the page has heard of a new width. */
    settled: () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done))))),
    press: id => page.locator(`[data-testid=${id}]`).first().click(),
    async close() {
      expect(errors).toEqual([]);
      await page.close();
    },
  };
}

for (const flags of [[], ['--dev']]) {
  const form = flags.length ? 'development' : 'release';

  test(`a covered page pauses its timers and starts a new interval, ${form}`, async () => {
    const at = await open(`stack-${form}`, base, '/', {flags});
    expect(await at.after(2500)).toBe('2 2 2');
    await at.press('note');
    expect(await at.after(3000)).toBe('2 2 5');
    await at.press('back');
    expect(await at.after(999)).toBe('2 2 6');
    expect(await at.after(1)).toBe('3 3 6');
    await at.close();
  }, 60000);

  test(`a hidden pane pauses and a pane beside the page goes on, ${form}`, async () => {
    const source = edit(['"/" Reader:', '"/" split Reader empty=Note:']);
    const at = await open(`split-${form}`, source, '/', {flags});
    await at.press('note');
    expect(await at.after(2500)).toBe('2 2 2');
    await at.page.setViewportSize({width: 500, height: 600});
    await at.settled();
    expect(await at.after(3000)).toBe('2 2 5');
    await at.page.setViewportSize({width: 900, height: 600});
    await at.settled();
    expect(await at.after(999)).toBe('2 2 6');
    expect(await at.after(1)).toBe('3 3 6');
    await at.close();
  }, 60000);

  test(`a hinge hides the first of two lists beside an empty pane, ${form}`, async () => {
    const at = await open(`fold-${form}`, edit(
      ['"/" Reader:\n    note "/note" Note\n', '"/" split Reader empty=Note:\n    note "/note" split Note empty=Note:\n      deep "/note/deep" Note\n'],
    ), '/', {flags, fold: true});
    expect(await at.page.evaluate(() => matchMedia('(horizontal-viewport-segments:2)').matches)).toBe(true);
    expect(await at.after(1500)).toBe('1 1 1');
    await at.press('note');
    await at.settled();
    expect(await at.page.locator('[data-route-split-fold-hide] [data-testid=screen]').count()).toBe(1);
    expect(await at.after(3000)).toBe('1 1 4');
    await at.press('back');
    await at.settled();
    expect(await at.after(1000)).toBe('2 2 5');
    await at.close();
  }, 60000);

  test(`a page that hides its own column pauses, ${form}`, async () => {
    const at = await open(`asked-column-${form}`, edit(
      ['"/" Reader:', '"/" split Reader empty=Note:'],
      ['component App:\n', 'component App:\n  state shut = false\n  provide:\n    shut = shut\n  action fold:\n    shut = !shut\n'],
      ['testId="back"\n', 'testId="back"\n        button "Fold" press=fold testId="fold"\n'],
      ['component Reader:\n', 'component Reader:\n  inject:\n    shut: bool\n'],
      ['inset=0:\n      text `${seconds}`', 'inset=0 navigationSplit=(shut ? "collapsed" : "320"):\n      text `${seconds}`'],
    ), '/', {flags});
    await at.press('note');
    await at.settled();
    expect(await at.after(1500)).toBe('1 1 1');
    await at.press('fold');
    await at.settled();
    expect(await at.after(3000)).toBe('1 1 4');
    await at.press('fold');
    await at.settled();
    expect(await at.after(1000)).toBe('2 2 5');
    await at.close();
  }, 60000);

  for (const [name, width] of [['fixed', '320'], ['computed', '(seconds < 100 ? "320" : "0")']])
    test(`a list with a ${name} width goes on beside its detail, ${form}`, async () => {
      const at = await open(`list-${name}-${form}`, edit(
        ['inset=0:\n      text `${seconds}`', `inset=0 navigationSplit=${width}:\n      text \`\${seconds}\``],
      ), '/', {flags, width: 1000});
      expect(await at.after(1500)).toBe('1 1 1');
      await at.press('note');
      await at.settled();
      expect(await at.after(1500)).toBe('3 3 3');
      if (name === 'fixed') {
        await at.page.setViewportSize({width: 500, height: 600});
        await at.settled();
        expect(await at.after(3000)).toBe('3 3 6');
        await at.page.setViewportSize({width: 1000, height: 600});
        await at.settled();
        expect(await at.after(1000)).toBe('4 4 7');
      }
      await at.close();
    }, 60000);

  test(`a page that is a sheet only in a narrow window follows its width, ${form}`, async () => {
    // At 700 px the split has no room for two panes, and the page is not a sheet yet.
    const at = await open(`compact-resize-${form}`, edit(
      ['"/" Reader:', '"/" split Reader width=320 minWidth=800 empty=Note:'], ['"/note" Note', '"/note" modal-on-compact Note\n    other "/other" Note'],
    ), '/', {flags, width: 700});
    await at.press('note');
    await at.settled();
    expect(await at.after(1000)).toBe('0 0 1');
    for (const [width, reading] of [[500, '1 1 2'], [700, '1 1 3']]) {
      await at.page.setViewportSize({width, height: 600});
      await at.settled();
      expect(await at.after(1000)).toBe(reading);
    }
    await at.close();
  }, 60000);

  test(`an unselected tab pauses, ${form}`, async () => {
    const source = edit(
      ['  reader "/" Reader:', '  tab reader "/" Reader:'],
      ['    note "/note" Note\n', '    note "/note" Note\n  tab other "/other" Note\n'],
      ['  action back:', '  action tab(name: string):\n    nav = select(nav, name)\n  action back:'],
      ['width="100%" height="100%":\n      outlet\n', `width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      row role="tablist":
        button "Reader" role="tab" aria-controls="panel-reader" aria-selected=(nav.tab == "reader") press=tab("reader") testId="reader"
        button "Other" role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=tab("other") testId="other"
`],
    );
    const at = await open(`tabs-${form}`, source, '/', {flags});
    expect(await at.after(1500)).toBe('1 1 1');
    await at.press('other');
    expect(await at.after(3000)).toBe('1 1 4');
    await at.press('reader');
    expect(await at.after(999)).toBe('1 1 5');
    expect(await at.after(1)).toBe('2 2 5');
    await at.close();
  }, 60000);

  const computed = value => `inset=0 navigationPresentation=(big ? "modal" : "${value}"):\n      text "Note"`;
  const noteState = ['component Note:\n', 'component Note:\n  state big = false\n'];
  // A sheet leaves the page below it on screen, and a full-screen page covers it. A page that asks
  // for `push` in a split opens beside its list.
  for (const [name, change, shown, width, ...more] of [
    ['sheet', ['"/note" Note', '"/note" modal Note'], true],
    ['fullscreen', ['"/note" Note', '"/note" fullscreen Note'], false],
    ['compact-sheet', ['"/note" Note', '"/note" modal-on-compact Note'], true, 500],
    ['wide-push', ['"/note" Note', '"/note" modal-on-compact Note'], false, 900],
    ['asked-sheet', ['inset=0:\n      text "Note"', 'inset=0 navigationPresentation="sheet":\n      text "Note"'], true],
    ['asked-fullscreen', ['inset=0:\n      text "Note"', 'inset=0 navigationPresentation="fullscreen":\n      text "Note"'], false],
    ['computed-none', ['inset=0:\n      text "Note"', computed('none')], false, 900, noteState],
    ['computed-none-over-modal', ['inset=0:\n      text "Note"', computed('none')], false, 900, noteState, ['"/note" Note', '"/note" modal Note']],
    ['computed-empty-over-modal', ['inset=0:\n      text "Note"', computed('')], false, 900, noteState, ['"/note" Note', '"/note" modal Note']],
    ['asked-push', ['"/note" Note', '"/note" modal Note'], false, 900,
      ['inset=0:\n      text "Note"', 'inset=0 navigationPresentation="push":\n      text "Note"']],
    ['asked-push-in-split', ['"/" Reader:\n    note "/note" Note', '"/" split Reader empty=Blank:\n    note "/note" modal Note\n    other "/other" Blank'], true, 900,
      ['component Note:\n', 'component Blank:\n  view:\n    column:\n      text "Blank"\n\ncomponent Note:\n'],
      ['inset=0:\n      text "Note"', 'inset=0 navigationPresentation="push":\n      text "Note"']],
  ]) test(`a page below ${name} ${shown ? 'goes on' : 'pauses'}, ${form}`, async () => {
    const at = await open(`${name}-${form}`, edit(change, ...more), '/', {flags, width});
    expect(await at.after(1500)).toBe('1 1 1');
    await at.press('note');
    await at.settled();
    // The interval goes on where it was. It does not start again as the page opens.
    expect(await at.after(500)).toBe(shown ? '2 2 2' : '1 1 2');
    expect(await at.after(1000)).toBe(shown ? '3 3 3' : '1 1 3');
    await at.close();
  }, 60000);

  // An embedded app draws a sheet as a whole page, and a list by the width of its own box.
  for (const [name, ...change] of [
    ['sheet', ['"/note" Note', '"/note" modal Note']],
    ['detail', ['inset=0:\n      text `${seconds}`', 'inset=0 navigationSplit=320:\n      text `${seconds}`']],
  ]) test(`an embedded page below a ${name} pauses, ${form}`, async () => {
    const at = await open(`embed-${name}-${form}`, edit(...change), '/', {flags, width: 1000, embed: true});
    await at.press('note');
    await at.settled();
    expect(await at.page.locator('[data-testid=screen]').isVisible()).toBe(false);
    expect(await at.after(1000)).toBe('0 0 1');
    await at.close();
  }, 60000);

  test(`each visit counts for itself and leaving it ends its timers, ${form}`, async () => {
    const at = await open(`visits-${form}`, edit(
      ['  reader "/" Reader:\n    note "/note" Note\n', '  home "/" Home:\n    reader "/r/:id" Reader:\n      note "/r/:id/note" Note\n'],
      ['component Reader:\n', 'component Home:\n  view:\n    column position="absolute" inset=0:\n      link "Go" href="/r/a" testId="go"\n\ncomponent Reader(id: string):\n'],
      ['link "Note" href="/note" testId="note"', 'link "Next" href="/r/b" testId="next"'],
    ), '/', {flags, timers: false});
    await at.press('go');
    expect(await at.after(1500)).toBe('1 1 1');
    await at.press('next');
    // The first visit pauses, and its interval starts anew when it is back.
    expect(await at.after(1500)).toBe('1 1 3');
    expect(await at.page.locator('[data-testid=child]').allTextContents()).toEqual(['1 3', '1 1']);
    await at.press('back');
    expect(await at.after(1000)).toBe('2 2 4');
    await at.press('back');
    await at.settled();
    expect(await at.page.evaluate(() => armed())).toBe(false);
    await at.close();
  }, 60000);

  test(`a hidden browser tab pauses with exactPage(), ${form}`, async () => {
    const at = await open(`hidden-${form}`, 'type Page = { visibilityState: string }\n\n' + edit(
      ['component App:\n', 'component App:\n  resource page = exactPage() as shape Page\n  provide:\n    page = page\n'],
      ['component Timer(limit: number):\n', 'component Timer(limit: number):\n  inject:\n    page: Page\n'],
      ['beats < limit && visitVisible()', 'visitVisible() && page.visibilityState == "visible"'],
    ), '/', {flags});
    const show = async state => {
      await at.page.evaluate(state => {
        Object.defineProperty(document, 'visibilityState', {configurable: true, value: state});
        document.dispatchEvent(new Event('visibilitychange'));
      }, state);
      await at.settled();
    };
    expect(await at.after(1000)).toBe('1 1 1');
    await show('hidden');
    expect(await at.after(2000)).toBe('3 1 3');
    await show('visible');
    expect(await at.after(1000)).toBe('4 2 4');
    await at.press('note');
    expect(await at.after(1000)).toBe('4 2 5');
    await at.close();
  }, 60000);

  test(`a task of a covered page follows the state that it reads, ${form}`, async () => {
    const at = await open(`state-${form}`, edit(
      ['component App:\n', 'component App:\n  state running = true\n  provide:\n    running = running\n  action stop:\n    running = !running\n'],
      ['testId="back"\n', 'testId="back"\n        button "Stop" press=stop testId="stop"\n'],
      ['component Timer(limit: number):\n', 'component Timer(limit: number):\n  inject:\n    running: bool\n'],
      ['task other mount:', 'task other when running:'],
    ), '/', {flags});
    await at.press('note');
    expect(await at.after(1000)).toBe('0 0 1');
    await at.press('stop');
    expect(await at.after(2000)).toBe('0 0 1');
    await at.press('stop');
    expect(await at.after(1000)).toBe('0 0 2');
    await at.close();
  }, 60000);

  test(`a page's task reads the answer to its own visit, ${form}`, async () => {
    const items = [];
    const source = 'source loadItem(id: string) -> string:\n  url "https://notes.example/items/{id}"\n\n' + edit(
      ['"/note" Note', '"/note/:id" Note'],
      ['href="/note"', 'href="/note/a"'],
      ['component Note:\n', `component Note(id: string):
  resource item = loadItem(id) as shape string else empty()
  state copy = ""
  action fill:
    copy = \`\${id} \${item}\`
  task seed when copy == "" && item != "":
    after(1, fill)
`],
      ['text "Note"\n', 'text copy testId="copy"\n      link "Next" href="/note/b" testId="next"\n'],
    );
    const at = await open(`answer-${form}`, source, '/', {flags, items});
    const copied = text => at.page.waitForFunction(text => {
      advance(1);
      return [...document.querySelectorAll('[data-testid=copy]')].some(node => !node.closest('[inert]') && node.textContent === text);
    }, text);
    await at.press('note');
    await copied('a item 1');
    await at.page.locator('[data-testid=next]').last().click();
    await copied('b item 2');
    await at.press('back');
    await copied('a item 1');
    expect(items.map(url => url.at(-1))).toEqual(['a', 'b']);
    await at.close();
  }, 60000);

  for (const [name, ...split] of [
    ['a stack'],
    // Over a page that was never shown, the browser draws a sheet as a whole page.
    ['a sheet', ['"/note" Note', '"/note" modal Note']],
    // The window has room for both panes, and the box that holds them does not.
    ['a narrow split', ['"/" Reader:', '"/" split Reader empty=Note:'], ['width="100%"', 'width=400']],
  ]) test(`a page that ${name} covers as the app opens waits, ${form}`, async () => {
    const items = [];
    const source = 'source loadItem(id: string) -> string:\n  url "https://notes.example/items/{id}"\n\n' + edit(
      ['component Reader:\n', 'component Reader:\n  resource item = loadItem("a") when visitVisible() as shape string else empty()\n'],
      ['testId="screen"\n', 'testId="screen"\n      text item testId="item"\n'],
      ...split,
    );
    const at = await open(`opened-${split.length}-${form}`, source, '/note', {flags, items});
    expect(await at.after(2000)).toBe('0 0 2');
    expect(items).toEqual([]);
    await at.press('back');
    await at.page.locator('[data-testid=item]').getByText('item 1').waitFor();
    expect(await at.after(1000)).toBe('1 1 3');
    await at.press('note');
    if (name === 'a sheet') {
      expect(await at.after(1000)).toBe('2 2 4');
    } else {
      await at.press('back');
      await at.page.locator('[data-testid=item]').getByText('item 2').waitFor();
      expect(items.length).toBe(2);
    }
    await at.close();
  }, 60000);
}

for (const kind of ['direct', 'forwarded']) test(`a ${kind} frame alone on a page runs its timer until Back`, async () => {
  const source = base.slice(0, base.indexOf('component Reader:')) + `component Reader:
  view:
    link "Note" href="/note" testId="note"

component Note:
  view:
    Frame():
      text "Hello"

component Frame:
  slot
  state beats = 0
  action beat:
    beats = beats + 1
  task clock mount:
    every(1000, beat)
  view:
    column testId="frame":
      text \`\${beats}\` testId="beats"
      children
`;
  const forwarded = source.replace('    Frame():', '    Page():').replace('component Frame:', `component Page:
  slot
  view:
    let ink = "red"
    with style(color=ink):
      Frame():
        children

component Frame:`);
  const at = await open('only-frame-' + kind, kind === 'direct' ? source : forwarded, '/', {timers: false});
  await at.press('note');
  const frame = at.page.locator('[data-testid=frame]');
  await frame.waitFor();
  await at.page.evaluate(() => advance(2000));
  expect(await frame.textContent()).toBe('2Hello');
  expect(await frame.evaluate(el => el.parentElement.tagName)).toBe('MAIN');
  await at.press('back');
  await frame.waitFor({state: 'detached'});
  expect(await at.page.evaluate(() => armed())).toBe(false);
  await at.close();
}, 60000);
