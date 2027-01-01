import {afterAll, beforeAll, expect, setDefaultTimeout, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {fixtureDeadlineMs, publishedPage, until} from './support/browser.mjs';

setDefaultTimeout(fixtureDeadlineMs);
// The rows are taller than their estimate, so a glide learns the place of its row on the way.
const smooth = 'behavior="smooth"';
const reveals = {
  far: `"rows", "r60", ${smooth}`,
  near: `"rows", "r20", block="nearest", ${smooth}`,
  jump: '"rows", "r40"',
  offset: '"rows", "r10", offset=-7',
  nobody: '"rows", "absent"',
  mark: `"mark", ${smooth}`,
  center: '"mark", block="center"',
  nowhere: '"nowhere"',
  inner: '"mark", block="nearest", inline="nearest"',
};
const names = Object.keys(reveals);
const source = `component App:
  state log = ""
  state tries = 0
  state shown = true
  state marked = true
  state rows = range(80)
  action ended(name: string, outcome: string):
    log = \`\${log}\${name} \${outcome}, \`
  action retried(outcome: string):
    log = \`\${log}try \${tries} \${outcome}, \`
    tries = tries + 1
  action retry:
    scrollIntoView("rows", \`r\${tries * 10}\`, ${smooth}, then=retried)
  action start:
    tries = 1
  action both:
    scrollIntoView("rows", "r60", ${smooth}, then=ended("rows"))
    scrollIntoView("mark", ${smooth}, then=ended("mark"))
  action plain:
    scrollIntoView("rows", "r5", ${smooth})
  action empty:
    rows = range(10)
  action nudgeRows:
    scrollBy("rows", 0, -30)
  action nudgeBox:
    scrollBy("box", 0, -30)
  action hide:
    shown = false
  action unmark:
    marked = false
${names.map(name => `  action ${name}:\n    scrollIntoView(${reveals[name]}, then=ended("${name}"))\n`).join('')}
  task again when tries > 0 && tries < 4 key=tries:
    after(1, retry)
  view:
    column:
${['start', 'both', 'plain', 'nudgeRows', 'nudgeBox', 'empty', 'hide', 'unmark', ...names].map(name => `      button "${name}" press=${name} testId="${name}"\n`).join('')}      text log testId="log"
      list id="rows" testId="rows" virtualized=true estimated-item-height=40 height="200px":
        for i in rows key=\`r\${i}\`:
          box height=60 testId=\`r\${i}\`
            text i.toString()
      scroll id="box" testId="box" height=150 width=200 scroll-padding-top=10:
        box height=900 flex-shrink=0
        if marked:
          box id="mark" testId="target" height=40 width=50 flex-shrink=0 scroll-margin-top=5
        box height=900 flex-shrink=0
      if shown:
        Card(report=ended)
component Card(report: action(string, string)):
  state count = 0
  action ended(outcome: string):
    count = count + 1
    report("card", outcome)
  action go:
    scrollIntoView("inside", ${smooth}, then=ended)
  view:
    column:
      button "card" press=go testId="card"
      scroll testId="card-box" height=100:
        box height=900 flex-shrink=0
        box id="inside" height=40 flex-shrink=0
        box height=900 flex-shrink=0
`;

// The second page counts its answers in its own state.
const pages = `routes nav:
  home "/" Home render=build
  far "/far" Far render=build
  notfound Far render=build
component App:
  state log = ""
  provide:
    tell = tell
    open = open
    leave = leave
  action tell(what: string):
    log = \`\${log}\${what}, \`
  action open:
    nav = push(nav, path("far"))
  action leave:
    nav = back(nav)
  view:
    column:
      text log testId="log"
      outlet
component Home:
  inject:
    open: action
  view:
    button "Open" press=open testId="open"
component Far:
  inject:
    tell: action(string)
    leave: action
  state count = 0
  action ended(outcome: string):
    count = count + 1
    tell(outcome)
  action go:
    scrollIntoView("mark", behavior="smooth", then=ended)
  view:
    column:
      button "Leave" press=leave testId="leave"
      button "Go" press=go testId="go"
      text count.toString() testId="count"
      scroll testId="box" height=100:
        box height=900 flex-shrink=0
        box id="mark" height=40 flex-shrink=0
        box height=900 flex-shrink=0
`;

// The sheet stays modal while its exit plays.
const sheets = `keyframes leave:
  from opacity=1
  to opacity=0
component App:
  state log = ""
  action ended(name: string, outcome: string):
    log = \`\${log}\${name} \${outcome}, \`
  action row:
    scrollIntoView("rows", "r60", ${smooth}, then=ended("row"))
  action mark:
    scrollIntoView("mark", ${smooth}, then=ended("mark"))
  action inside:
    scrollIntoView("inside", ${smooth}, then=ended("inside"))
  action open:
    showModal("sheet")
  action closed:
    close("sheet")
    scrollIntoView("mark", ${smooth}, then=ended("closed"))
  view:
    column:
${['row', 'mark', 'inside', 'open', 'closed'].map(name => `      button "${name}" press=${name} testId="${name}"\n`).join('')}      text log testId="log"
      list id="rows" testId="rows" virtualized=true estimated-item-height=40 height="200px":
        for i in range(80) key=\`r\${i}\`:
          box height=60
            text i.toString()
      scroll testId="box" height=100:
        box height=900 flex-shrink=0
        box id="mark" height=40 flex-shrink=0
        box height=900 flex-shrink=0
      dialog id="sheet" testId="sheet" aria-label="Sheet" -exact-exit-animation="leave 400ms linear":
        scroll height=100 width=100:
          box height=900 flex-shrink=0
          box id="inside" height=40 flex-shrink=0
          box height=900 flex-shrink=0
`;

// The card's only state is its mutation, which belongs to the card because its view reads it.
const cards = use => `source publish(text: string) -> string:
  url "https://feed.example/publish"
  method "POST"
  body json
component App:
  state shown = ["a", "b"]
  action hide:
    shown = ["b"]
  view:
    column:
      button "Hide" press=hide testId="hide"
${use}
component Card(name: string):
  mutation saved as shape string
  action ended(outcome: string):
    send saved = publish(outcome)
  action go:
    scrollIntoView(name, then=ended)
  view:
    column id=name:
      button "Go" press=go testId=\`go-\${name}\`
      text (match saved { case some(said) => said, case none => "" })
`;

const dir = mkdtempSync(resolve(tmpdir(), 'exact-reveal-end-'));
beforeAll(() => {
  writeFileSync(resolve(dir, 'app.json'), '{"app":{"id":"dev.exact.test.reveal-end","name":"RevealEnd"},"host":{"web":{}}}');
});
afterAll(() => rmSync(dir, {recursive: true, force: true}));

let count = 0;
async function open(app = source) {
  writeFileSync(resolve(dir, 'app.contract'), app);
  const page = await publishedPage(dir, resolve(dir, `site-${count++}`), await suiteBrowser('chromium'));
  page.on('pageerror', error => { throw error; });
  return page;
}
// Presses the buttons in one task.
const press = (page, ...ids) => page.evaluate(ids => {
  for (const id of ids) document.querySelector(`[data-testid="${id}"]`).click();
}, ids);
const log = page => page.getByTestId('log').textContent();
/** Waits until the page has given `expected`, and then a while for an answer too many. */
async function answers(page, expected) {
  await until(async () => (await log(page)).length >= expected.length, expected);
  await page.waitForTimeout(400);
  expect(await log(page)).toBe(expected);
}
const top = (page, id, port) => page.evaluate(([id, port]) => {
  const at = id => document.querySelector(`[data-testid="${id}"]`).getBoundingClientRect().top;
  return Math.round(at(id) - at(port));
}, [id, port]);
const moving = (page, port) => page.waitForFunction(port => document.querySelector(`[data-testid="${port}"]`).scrollTop > 0, port);

for (const [target, cases] of [
  ['a row', [
    ['far', 'arrived'], ['far', 'unchanged'], ['near', 'arrived'], ['jump', 'arrived'], ['jump', 'unchanged'],
    ['offset', 'arrived'], ['nobody', 'removed'],
  ]],
  ['an element', [
    ['nowhere', 'removed'], ['mark', 'arrived'], ['mark', 'unchanged'], ['inner', 'unchanged'], ['center', 'arrived'],
  ]],
]) {
  test(`a reveal of ${target} says how it ended, once`, async () => {
    const page = await open();
    let said = '';
    for (const [name, outcome] of cases) {
      const during = await page.evaluate(name => {
        document.querySelector(`[data-testid="${name}"]`).click();
        return document.querySelector('[data-testid="log"]').textContent;
      }, name);
      expect(during).toBe(said);
      await answers(page, said += `${name} ${outcome}, `);
      if (name === 'far') expect(await top(page, 'r60', 'rows')).toBe(0);
      if (name === 'jump') expect(await top(page, 'r40', 'rows')).toBe(0);
      if (name === 'mark') expect(await top(page, 'target', 'box')).toBe(15);
    }
    await page.close();
  });
}

test('an answer can start the next reveal, and two scrollers answer for themselves', async () => {
  const page = await open();
  await press(page, 'start');
  await answers(page, 'try 1 arrived, try 2 arrived, try 3 arrived, ');
  await page.getByTestId('box').evaluate(box => { box.style.scrollPaddingTop = '10%'; });
  await press(page, 'both');
  await until(async () => /rows .*mark |mark .*rows /.test(await log(page)), 'both answers');
  expect((await log(page)).split(', ').slice(3).sort()).toEqual(['', 'mark arrived', 'rows arrived']);
  expect(await top(page, 'target', 'box')).toBe(20);
  await page.close();
});

for (const [name, port, nudge] of [['far', 'rows', 'nudgeRows'], ['mark', 'box', 'nudgeBox']]) {
  test(`another scroll interrupts the reveal of ${name}`, async () => {
    const page = await open();
    await press(page, name);
    await moving(page, port);
    await press(page, nudge);
    await answers(page, `${name} interrupted, `);
    await page.close();
  });
}

test('a later reveal of the same scroller supersedes the first one', async () => {
  const page = await open();
  await press(page, 'far');
  await moving(page, 'rows');
  await press(page, 'jump');
  await answers(page, 'far superseded, jump arrived, ');
  await press(page, 'far', 'plain');
  await answers(page, 'far superseded, jump arrived, far superseded, ');
  await page.close();
});

test('a target that leaves the page on the way is removed', async () => {
  const page = await open();
  await press(page, 'far');
  await moving(page, 'rows');
  await press(page, 'empty');
  await answers(page, 'far removed, ');
  await press(page, 'mark');
  await moving(page, 'box');
  await press(page, 'unmark');
  await answers(page, 'far removed, mark removed, ');
  await page.close();
});

test('a dialog that opens on the way removes the target behind it', async () => {
  const page = await open(sheets);
  let said = '';
  for (const [name, port] of [['row', 'rows'], ['mark', 'box']]) {
    await press(page, name);
    await moving(page, port);
    await press(page, 'open');
    await answers(page, said += `${name} removed, `);
    await press(page, name);
    await answers(page, said += `${name} removed, `);
    await press(page, 'inside');
    await answers(page, said += `inside ${name === 'row' ? 'arrived' : 'unchanged'}, `);
    // The dialog is still there while it leaves, but the page is back.
    await page.evaluate(() => { document.querySelector('[data-testid="box"]').scrollTop = 0; });
    await press(page, 'closed');
    expect(await page.evaluate(() => document.querySelector('dialog').matches(':modal'))).toBe(true);
    await answers(page, said += 'closed arrived, ');
    await until(() => page.evaluate(() => !document.querySelector('dialog').open), 'the end of the exit');
    await page.evaluate(() => { document.querySelector('[data-testid="box"]').scrollTop = 0; });
  }
  await page.close();
});

test('the action of a component that is gone does not run', async () => {
  const page = await open();
  await press(page, 'card');
  await answers(page, 'card arrived, ');
  await page.evaluate(() => { document.querySelector('[data-testid="card-box"]').scrollTop = 0; });
  await press(page, 'card');
  await page.waitForFunction(() => document.querySelector('[data-testid="card-box"]').scrollTop > 0);
  await press(page, 'hide');
  await answers(page, 'card arrived, ');
  await page.close();
});

for (const [card, use] of [
  ['one card', '      if shown.length == 2:\n        Card(name="a")'],
  ['a card of a loop', '      for name in shown key=name:\n        Card(name=name)'],
]) {
  test(`${card} that is gone sends nothing`, async () => {
    const page = await open(cards(use));
    const sent = [];
    await page.route('https://feed.example/publish', route => {
      if (route.request().method() === 'POST') sent.push(route.request().postDataJSON().text);
      return route.fulfill({json: 'saved', headers: {'access-control-allow-origin': '*', 'access-control-allow-headers': '*'}});
    });
    await press(page, 'go-a');
    await until(() => sent.length, 'the first answer');
    await press(page, 'go-a', 'hide');
    await page.waitForTimeout(400);
    expect(sent).toEqual(['unchanged']);
    await page.close();
  });
}

test('no answer reaches a page that is closed', async () => {
  const page = await open(pages);
  await press(page, 'open');
  await page.getByTestId('go').click();
  await answers(page, 'arrived, ');
  expect(await page.getByTestId('count').textContent()).toBe('1');
  await page.evaluate(() => { document.querySelector('[data-testid="box"]').scrollTop = 0; });
  await press(page, 'go');
  await moving(page, 'box');
  await press(page, 'leave');
  await answers(page, 'arrived, ');
  await page.close();
});
