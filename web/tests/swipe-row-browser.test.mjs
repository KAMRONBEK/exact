import {expect, setDefaultTimeout, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage} from './support/browser.mjs';

setDefaultTimeout(60_000);
const app = `component App:
  state words = ["one", "two", "three"]
  state log = "log"
  action swiped(word: string, event: ToggleEvent):
    log = \`\${log} \${word}:\${event.newState}\`
  action note(word: string):
    log = \`\${log} \${word}\`
  action archive(word: string):
    log = \`\${log} archive-\${word}\`
    words = words.filter(w => w != word)
  action swap:
    words = ["two", "one", "three"]
  view:
    column width=320:
      text log testId="log" height=40
      button "Swap" testId="swap" press=swap
      for word in words key=word:
        scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"]) toggle=swiped(word) testId=word:
          button id="word" width="100%" height=52 flex-shrink=0 press=note(word):
            text word
          button id="archive" press=archive(word) width="5rem" flex-shrink=0:
            text "Archive"
`;

async function withPage(app, run, engine, init) {
  const folder = mkdtempSync(join(tmpdir(), 'exact-swipe-row-'));
  let browser;
  try {
    const source = join(folder, 'app');
    mkdirSync(source);
    copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(source, 'app.json'));
    writeFileSync(join(source, 'app.contract'), app);
    browser = await suiteBrowser(engine);
    const page = await publishedPage(source, join(folder, 'site'), browser, {init});
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.setViewportSize({width: 360, height: 640});
    await run(page);
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    rmSync(folder, {recursive: true, force: true});
  }
}

function shows(page, text) {
  return page.waitForFunction(text => document.querySelector('[data-testid=log]').textContent === text, text)
    .catch(async () => expect(await page.getByTestId('log').textContent()).toBe(text));
}

async function openFirst(page) {
  await page.getByTestId('one').hover();
  await page.mouse.wheel(80, 0);
  await shows(page, 'log one:open');
}

test('only a primary tap below the page closes a row, even without scrollend on an instant close', () => withPage(app, async page => {
  await openFirst(page);
  await page.emulateMedia({reducedMotion: 'reduce'});
  await page.mouse.click(180, 600, {button: 'right'});
  expect(await page.getByTestId('one').evaluate(el => el.scrollLeft)).toBe(80);
  await page.evaluate(() => window.addEventListener('scrollend', e => e.stopPropagation(), true));
  await page.mouse.click(180, 600);
  await shows(page, 'log one:open one:closed');
}));

const pair = app.replace('ids=["archive"]', 'ids=["archive", "pin"]')
  .replace('scroll swipeContent', 'scroll direction="rtl" swipeContent')
  .replace('          button id="archive"', `          button "Pin" id="pin" press=note("pin") width="5rem" flex-shrink=0 scroll-snap-align="end"
          button id="archive" scroll-snap-align=(word == "one" ? "start" : "end")`);

test('a right-to-left swipe opens both actions and a reduced-motion tap picks the one under the finger', () => withPage(pair, async page => {
  await page.emulateMedia({reducedMotion: 'reduce'});
  const row = page.getByTestId('one');
  await row.hover();
  await page.mouse.wheel(-110, 0);
  await shows(page, 'log one:open');
  expect(await row.evaluate(el => el.scrollLeft)).toBe(-160);
  const {x, y} = await row.getByText('Pin').boundingBox();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: x + 20, y: y + 10}]});
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  await shows(page, 'log one:open pin one:closed');
}, 'chromium'));

test('a row closes when focus leaves without a new target', () => withPage(app, async page => {
  const action = page.getByTestId('one').getByRole('button', {name: 'Archive'});
  await action.focus();
  await shows(page, 'log one:open');
  await action.blur();
  await shows(page, 'log one:open one:closed');
}));

test('Enter on a button outside the row presses it and closes the row', () => withPage(app, async page => {
  await page.getByRole('button', {name: 'two', exact: true}).focus();
  await openFirst(page);
  await page.keyboard.press('Enter');
  await shows(page, 'log one:open two one:closed');
}));

test('reversing a close keeps just the first row open', () => withPage(app, async page => {
  await openFirst(page);
  // Interrupt the smooth close at its first scroll, before the browser sends scrollend.
  await page.evaluate(() => {
    const [one, two] = document.querySelectorAll('[data-exact-swipe]');
    one.addEventListener('scroll', () => one.scrollTo({left: 80, behavior: 'instant'}), {once: true});
    two.scrollTo({left: 80, behavior: 'instant'});
  });
  await shows(page, 'log one:open two:open two:closed');
  expect(await page.locator('[data-exact-swipe]').evaluateAll(rows => rows.map(row => row.scrollLeft))).toEqual([80, 0, 0]);
}));

// The browser scrolls a row only for a finger, which this protocol gives.
test('a row opens and closes its trailing actions once for each rest', () => withPage(app + '      box height=2000\n', async page => {
  const cdp = await page.context().newCDPSession(page);
  // Lift a resting finger. A fling can open the row even after a short drag.
  let timestamp = Date.now() / 1000;
  const touch = (type, ...touchPoints) => {
    timestamp += type === 'touchEnd' ? 0.2 : 0.04;
    return cdp.send('Input.dispatchTouchEvent', {type, touchPoints, timestamp});
  };
  const drag = async (id, dx, dy = 0) => {
    const box = await page.getByTestId(id).boundingBox(), x = box.x + 200, y = box.y + 26;
    await touch('touchStart', {x, y});
    for (let step = 1; step <= 8; step++) {
      await touch('touchMove', {x: x + dx * step / 8, y: y + dy * step / 8});
      await page.evaluate(() => new Promise(requestAnimationFrame));
    }
    await touch('touchEnd');
  };
  const tap = async (x, y) => { await touch('touchStart', {x, y}); await touch('touchEnd'); };
  const left = id => page.getByTestId(id).evaluate(el => el.scrollLeft);
  let expected = 'log';
  // A later press of another control is in the log after everything that came before it.
  const says = async words => {
    expected += words;
    await shows(page, expected);
  };
  const rests = (id, at) => page.waitForFunction(([id, at]) => Math.abs(document.querySelector(`[data-testid=${id}]`).scrollLeft - at) < 1, [id, at]);

  // A short drag goes back, and a drag up scrolls the page.
  await page.getByTestId('one').evaluate(el => el.addEventListener('scrollend', () => { el.rested = true; }, {once: true}));
  await drag('one', -30);
  await page.waitForFunction(() => document.querySelector('[data-testid=one]').rested);
  expect(await left('one')).toBe(0);
  await drag('one', 0, -120);
  await page.waitForFunction(() => scrollY > 50);
  expect(await left('one')).toBe(0);
  await page.evaluate(() => scrollTo(0, 0));

  await drag('one', -120);
  await says(' one:open');
  expect(await left('one')).toBe(80);
  // Scrolling the page leaves the row open.
  await drag('two', 0, -60);
  await page.waitForFunction(() => scrollY > 20);
  expect(await left('one')).toBe(80);
  await page.evaluate(() => scrollTo(0, 0));
  await tap(180, 600);
  await says(' one:closed');
  await rests('one', 0);

  // Another row takes over.
  await drag('one', -120);
  await says(' one:open');
  await drag('two', -120);
  await rests('one', 0);
  await rests('two', 80);
  await page.waitForFunction(() => /two:open/.test(document.querySelector('[data-testid=log]').textContent));
  const both = (await page.getByTestId('log').textContent()).slice(expected.length).trim().split(' ').sort();
  expect(both).toEqual(['one:closed', 'two:open']);
  expected = await page.getByTestId('log').textContent();

  // The open row moves, so its element starts again at its content.
  await page.getByTestId('swap').evaluate(button => button.click());
  await page.waitForFunction(() => document.querySelector('[data-testid=two]').getBoundingClientRect().top < document.querySelector('[data-testid=one]').getBoundingClientRect().top);
  if (await left('two')) await tap(180, 600);
  await says(' two:closed');

  // A choice runs once. Its row has left, and says that it closed.
  await drag('one', -120);
  await says(' one:open');
  const button = await page.getByTestId('one').getByText('Archive').boundingBox();
  await tap(button.x + 20, button.y + 10);
  await says(' archive-one one:closed');

  // The keyboard reaches an action, and leaving the row closes it.
  await page.getByTestId('two').getByRole('button', {name: 'Archive'}).focus();
  await says(' two:open');
  await page.getByTestId('swap').focus();
  await says(' two:closed');
  // A tap on closed rows only presses.
  const box = await page.getByTestId('two').boundingBox();
  await tap(box.x + 100, box.y + 26);
  await says(' two');
}, 'chromium'));

const windowed = `component App:
  state log = "log"
  action swiped(n: number, event: ToggleEvent):
    log = \`\${log} \${n}:\${event.newState}\`
  action pin:
    log = "pinned"
  view:
    column width=320:
      text log testId="log" height=40
      list virtualized=true height=200 estimated-item-height=50 listStyle="none" testId="list":
        for n in range(200) key=n:
          column:
            scroll swipeContent="row" swipeTrailing=SwipeActions(ids=["pin"]) toggle=swiped(n) testId=\`row-\${n}\`:
              text \`Row \${n}\` id="row" width="100%" height=50 flex-shrink=0
              button "Pin" id="pin" press=pin width="5rem" flex-shrink=0
`;

for (const engine of ['chromium', 'firefox']) test(engine + ': a windowed row that leaves while open says that it closed', () => withPage(windowed, async page => {
  const log = page.getByTestId('log'), row = page.getByTestId('row-1');
  const says = text => shows(page, text);
  await row.hover();
  await page.mouse.wheel(80, 0);
  await says('log 1:open');
  await page.getByTestId('list').evaluate(list => { list.scrollTop = 5000; });
  await says('log 1:open 1:closed');
  // No row that shows now took over the scroll of the one that left.
  expect(await page.evaluate(() => [...document.querySelectorAll('[data-exact-swipe]')].filter(row => row.scrollLeft).length)).toBe(0);
  await page.getByTestId('list').evaluate(list => { list.scrollTop = 0; });
  await row.hover();
  await page.mouse.wheel(80, 0);
  await says('log 1:open 1:closed 1:open');
  await log.click();
  await says('log 1:open 1:closed 1:open 1:closed');
}, engine));

// Where each row rests: how far its content starts from its own start edge, in the order of the page.
const rests = page => page.locator('[data-exact-swipe]').evaluateAll(rows => rows.map(row => {
  const content = row.querySelector('[data-testid^=content]').getBoundingClientRect(), box = row.getBoundingClientRect();
  return Math.round(getComputedStyle(row).direction === 'rtl' ? box.right - content.right : content.left - box.left);
}));
const restAt = (page, ...at) => page.waitForFunction(at => at.every(([id, left]) => {
  const content = document.querySelector(`[data-testid=content-${id}]`), row = content.parentElement;
  return Math.abs(content.getBoundingClientRect().left - row.getBoundingClientRect().left - left) < 1;
}), at);

const edges = `component App:
  state log = "log"
  state more = false
  action act(name: string):
    log = \`\${log} \${name}\`
  action swiped(event: ToggleEvent):
    log = \`\${log} \${event.newState}\`
  action add:
    more = true
  view:
    column width=320:
      text log testId="log" height=40
      button "More" testId="more" press=add
      Row(name="ltr", turned="ltr", act=act, swiped=swiped)
      Row(name="rtl", turned="rtl", act=act, swiped=swiped)
      scroll swipeContent="word" swipeLeading=SwipeActions(ids=["pin"]):
        text "Alone" id="word" testId="content-alone" width="100%" height=52 flex-shrink=0
        button "Pin" id="pin" press=act("pin") width=80 flex-shrink=0
      if more:
        Row(name="later", turned="ltr", act=act, swiped=swiped)
component Row(name: string, turned: string, act: action(string), swiped: action(ToggleEvent)):
  view:
    scroll direction=turned swipeContent="word" swipeLeading=SwipeActions(ids=["pin", "read"]) swipeTrailing=SwipeActions(ids=["archive"]) toggle=swiped testId=name:
      button id="archive" press=act("archive") width=90 flex-shrink=0:
        text "Archive"
      button id="word" testId=\`content-\${name}\` width="100%" height=52 flex-shrink=0 press=act(name):
        text name
      button id="read" press=act("read") width=70 flex-shrink=0:
        text "Read"
      button id="pin" press=act("pin") width=80 flex-shrink=0:
        text "Pin"
`;

for (const engine of ['chromium', 'firefox']) test(engine + ': a row with leading actions rests at its content from its first frame', () => withPage(edges, async page => {
  expect(await page.evaluate(() => window.frames1)).toEqual([150, -150, 80]);
  expect(await rests(page)).toEqual([0, 0, 0]);
  await page.getByTestId('more').click();
  expect(await rests(page)).toEqual([0, 0, 0, 0]);
  // The content stays in place while the actions and the row change their widths.
  await page.evaluate(() => {
    for (const row of document.querySelectorAll('[data-exact-swipe]')) {
      row.firstElementChild.style.width = '130px';
      row.style.width = '280px';
    }
  });
  expect(await rests(page)).toEqual([0, 0, 0, 0]);
  // None of it opened a row.
  expect(await page.getByTestId('log').textContent()).toBe('log');
}, engine, () => addEventListener('DOMContentLoaded', () => requestAnimationFrame(() => {
  window.frames1 = [...document.querySelectorAll('[data-exact-swipe]')].map(row => row.scrollLeft);
}))));

test('the first swipe opens a row whose first snap came before the script', () => withPage(edges, async page => {
  await page.evaluate(() => { window.late = false; });
  await page.getByTestId('ltr').hover();
  await page.mouse.wheel(-150, 0);
  await shows(page, 'log open');
  await page.mouse.click(180, 600);
  await shows(page, 'log open closed');
}, 'chromium', () => {
  // The script hears nothing of the first snap, as when the page's end arrives after its rows are drawn.
  window.late = true;
  for (const type of ['scroll', 'scrollend']) addEventListener(type, event => {
    if (window.late) event.stopImmediatePropagation();
  }, true);
}));

const padded = edges.replace('scroll direction=turned', 'scroll direction=turned scroll-padding="0 10%"')
  .replace('press=act(name):', 'press=act(name) scroll-margin="0 12":');

test('scroll padding and margins leave the row at its content', () => withPage(padded, async page => {
  await page.emulateMedia({reducedMotion: 'reduce'});
  expect(await rests(page)).toEqual([0, 0, 0]);
  let log = 'log';
  for (const [id, toward] of [['ltr', 1], ['rtl', -1]]) {
    await page.getByTestId(id).hover();
    await page.mouse.wheel(-toward * 150, 0);
    await shows(page, log += ' open');
    await page.mouse.click(180, 600);
    await shows(page, log += ' closed');
    await restAt(page, [id, 0]);
  }
}));

test('a row with leading actions rests at its content without script', () => withPage(edges, async page => {
  const quiet = await page.context().browser().newContext({javaScriptEnabled: false});
  try {
    const still = await quiet.newPage();
    await still.setContent((await page.evaluate(async () => (await fetch(location.href)).text())));
    const at = await still.locator('[data-exact-swipe]').evaluateAll(rows => rows.map(row => row.scrollLeft));
    expect(at).toEqual([150, -150, 80]);
  } finally {
    await quiet.close();
  }
}));

for (const engine of ['chromium', 'firefox']) test(engine + ': both edges open, press and close in both directions', () => withPage(edges, async page => {
  await page.emulateMedia({reducedMotion: 'reduce'});
  let log = 'log';
  const says = async words => { log += words; await shows(page, log); };
  for (const [id, toward] of [['ltr', 1], ['rtl', -1]]) {
    const row = page.getByTestId(id);
    await row.hover();
    await page.mouse.wheel(-toward * 150, 0);
    await says(' open');
    await restAt(page, [id, toward * 150]);
    await row.getByText('Pin').click();
    await says(' pin closed');
    await restAt(page, [id, 0]);
    await row.hover();
    await page.mouse.wheel(toward * 90, 0);
    await says(' open');
    await restAt(page, [id, toward * -90]);
    await row.getByText('Archive').click();
    await says(' archive closed');
    await restAt(page, [id, 0]);
  }
  // The keyboard reaches a leading action. The next stop is the content, which closes the row.
  await page.getByTestId('ltr').getByRole('button', {name: 'Read'}).focus();
  await says(' open');
  await page.getByTestId('content-ltr').focus();
  await says(' closed');
  await restAt(page, ['ltr', 0]);
}, engine));

test('a finger opens one edge at a time', () => withPage(edges, async page => {
  const cdp = await page.context().newCDPSession(page);
  let timestamp = Date.now() / 1000;
  const touch = (type, ...touchPoints) => cdp.send('Input.dispatchTouchEvent', {type, touchPoints, timestamp: timestamp += 0.02});
  const drag = async dx => {
    const box = await page.getByTestId('ltr').boundingBox(), x = box.x + 160 - dx / 2, y = box.y + 26;
    await touch('touchStart', {x, y});
    for (let step = 1; step <= 8; step++) {
      await touch('touchMove', {x: x + dx * step / 8, y});
      await page.evaluate(() => new Promise(requestAnimationFrame));
    }
    await touch('touchEnd');
  };
  await drag(140);
  await shows(page, 'log open');
  await restAt(page, ['ltr', 150]);
  await drag(-110);
  await shows(page, 'log open closed');
  await restAt(page, ['ltr', 0]);
  await drag(-100);
  await shows(page, 'log open closed open');
  await restAt(page, ['ltr', -90]);
}, 'chromium'));

const both = windowed.replace('swipeTrailing=SwipeActions(ids=["pin"])', 'swipeLeading=SwipeActions(ids=["pin"])')
  .replace('id="row" width', 'id="row" testId=`content-${n}` width');

for (const engine of ['chromium', 'firefox']) test(engine + ': windowed rows with leading actions rest at their content as they come and go', () => withPage(both, async page => {
  const still = async () => {
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    const at = await rests(page);
    expect(at.length).toBeGreaterThan(3);
    expect(at.filter(Boolean)).toEqual([]);
  };
  await still();
  await page.getByTestId('row-1').hover();
  await page.mouse.wheel(-80, 0);
  await shows(page, 'log 1:open');
  for (const top of [300, 5000, 9000, 0]) {
    await page.getByTestId('list').evaluate((list, top) => { list.scrollTop = top; }, top);
    await page.waitForFunction(n => document.querySelector(`[data-testid=row-${n}]`), top / 50);
    await still();
  }
  await shows(page, 'log 1:open 1:closed');
}, engine));

const routed = `routes nav:
  home "/"
  words "/words"
  detail "/detail"
component App:
  state seen = ""
  action note:
    seen = "done"
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height=600:
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\` position="absolute" inset=0:
          if e.name == "words":
            scroll height=300 testId="page":
              text seen
              for word in ["one", "two", "three"] key=word:
                scroll swipeContent="word" swipeLeading=SwipeActions(ids=["pin"]) swipeTrailing=SwipeActions(ids=["archive"]):
                  link id="word" href="/detail" testId=\`content-\${word}\` width="100%" height=52 flex-shrink=0:
                    text word
                  button "Pin" id="pin" press=note width=80 flex-shrink=0
                  button "Archive" id="archive" press=note width=80 flex-shrink=0
              box height=900
          elif e.name == "detail":
            text "Detail" testId="detail"
          else:
            link "Words" href="/words" testId="words"
`;

for (const engine of ['chromium', 'firefox']) test(engine + ': rows rest at their content on a visit and after Back and Forward', () => withPage(routed, async page => {
  const still = async top => {
    await page.getByTestId('content-one').waitFor();
    // A route places its boxes in the next frame.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    // The tap that left the page can still be closing its row.
    await restAt(page, ['one', 0], ['two', 0], ['three', 0]);
    expect(await page.getByTestId('page').evaluate(box => box.scrollTop)).toBe(top);
  };
  await page.evaluate(() => { window.session = true; });
  await page.getByTestId('words').click();
  await still(0);
  await page.getByTestId('page').evaluate(box => { box.scrollTop = 20; });
  await page.getByTestId('content-two').hover();
  await page.mouse.wheel(-80, 0);
  await restAt(page, ['two', 80]);
  await page.getByTestId('content-three').click();
  await page.getByTestId('detail').waitFor();
  await page.evaluate(() => history.back());
  await page.getByTestId('detail').waitFor({state: 'detached'});
  await still(20);
  await page.evaluate(() => history.back());
  await page.getByTestId('page').waitFor({state: 'detached'});
  await page.evaluate(() => history.forward());
  await still(20);
  expect(await page.evaluate(() => window.session)).toBe(true);
}, engine));

test('a page of 500 rows reads no layout to rest them', () => withPage(`component App:
  state log = "log"
  action pin:
    log = "pinned"
  view:
    column width=320:
      text log testId="log"
      for n in range(500) key=n:
        scroll swipeContent="word" swipeLeading=SwipeActions(ids=["pin"]):
          text \`Row \${n}\` id="word" testId=\`content-\${n}\` width="100%" height=50 flex-shrink=0
          button "Pin" id="pin" press=pin width=80 flex-shrink=0
`, async page => {
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done)))));
  expect(await page.evaluate(() => window.reads)).toBe(0);
  const at = await rests(page);
  expect([at.length, at.filter(Boolean)]).toEqual([500, []]);
}, 'chromium', () => {
  window.reads = 0;
  const read = Element.prototype.getBoundingClientRect, left = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollLeft');
  Element.prototype.getBoundingClientRect = function () { window.reads++; return read.call(this); };
  Object.defineProperty(Element.prototype, 'scrollLeft', {...left, get() { window.reads++; return left.get.call(this); }});
}));
