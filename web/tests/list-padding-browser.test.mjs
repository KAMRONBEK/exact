// A keyed `scrollIntoView` keeps the `scroll-padding` of a vertical virtualized list clear.
import {expect} from 'bun:test';
import {publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

// The place of a row of 40 px in a port of 200 px that keeps 30 px clear above and 10 px below.
const cases = [['start', 30], ['end', 150], ['center', 90], ['nearest', 150]];
const page = (row, behavior) => `component App:
${cases.map(([block], i) => `  action to${block}:
    scrollIntoView("rows", ${300 + i * 150}, block="${block}", behavior="${behavior}")
`).join('')}  action offset:
    scrollIntoView("rows", 100, block="start", offset=7)
  view:
    column width=300:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 scroll-padding-top=30 scroll-padding-bottom=10 ${row}:
        for n in range(1000) key=n:
          text \`Row \${n}\` testId=\`row-\${n}\` height=40
${[...cases.map(([block]) => 'to' + block), 'offset'].map(name => `      button "${name}" press=${name}\n`).join('')}`;

const place = (page, row) => page.evaluate(row => {
  const box = id => document.querySelector(`[data-testid="${id}"]`)?.getBoundingClientRect().top;
  return box(`row-${row}`) - box('rows');
}, row);

for (const [kind, row, behavior] of [['fixed rows', 'estimated-item-height=40', 'instant'],
  ['measured rows', 'estimated-item-height=25', 'instant'], ['a smooth scroll', 'estimated-item-height=40', 'smooth']])
  published(`a keyed reveal keeps scroll-padding clear: ${kind}`, `padding-${kind.replaceAll(' ', '-')}`, page(row, behavior), '/', async page => {
    for (const [i, [block, top]] of cases.entries()) {
      await page.getByRole('button', {name: `to${block}`}).click();
      let at, last;
      // A smooth scroll passes near the place before it rests there.
      for (let tries = 0; tries < 60 && !(at === last && Math.abs(at - top) < 1); tries++) {
        await page.waitForTimeout(50);
        last = at;
        at = await place(page, 300 + i * 150);
      }
      expect(Math.round(at), block).toBe(top);
    }
    // An offset counts from the row itself.
    await page.getByRole('button', {name: 'offset'}).click();
    await page.waitForTimeout(100);
    expect(Math.round(await place(page, 100))).toBe(-7);
  });

const checkRow = async (page, id, top) => {
  const actual = await page.evaluate(async ([id, top]) => {
    const y = key => document.querySelector(`[data-testid="${key}"]`)?.getBoundingClientRect().top;
    // Let resize and the measured reveal run before accepting the initial window.
    let stable = 0, offset;
    const end = performance.now() + 5000;
    do {
      await new Promise(requestAnimationFrame);
      offset = y(id) - y('rows');
      stable = offset === top ? stable + 1 : 0;
    } while (stable < 5 && performance.now() < end);
    return offset;
  }, [id, top]);
  expect(actual, id).toBe(top);
};

published('a remounted list restores a measured row or its surviving neighbor', 'restore-row',
  `use RestoringList, RestoringRow from "exact:lists"
component App:
  state keys: string[2000] = range(1999).map(i => i == 303 ? "|" : \`item-\${i}\`)
  state shown = true
  state short = false
  state query = ""
  action seek:
    scrollIntoView("rows", "item-301", block="start", offset=45, behavior="instant")
  action leave:
    shown = false
  action back(edit: string):
    if edit == "insert":
      keys = ["new"].concat(keys)
    elif edit == "shorten":
      short = true
    elif edit == "remove":
      keys = keys.filter(k => k != "item-301")
    elif edit == "tail":
      keys = keys.slice(0, 302).concat(["x|item-304|z", "%7C", "z"])
    elif edit == "replace":
      keys = range(2000).map(i => \`fresh-\${i}\`)
    elif edit == "reset":
      query = "other"
    shown = true
  view:
    column:
      RestoringList(name="rows", keys=keys, shown=shown, height=200, estimate=80, reset=query):
        for k in keys key=k:
          RestoringRow(item=k):
            view testId=k height=(short && k == "item-301" ? 30 : 80)
      if shown:
        button "Seek" press=seek
        button "Leave" press=leave
      else:
        for edit in ["insert", "shorten", "remove", "tail", "replace", "reset"] key=edit:
          button edit press=back(edit)
`, '/', async page => {
    const click = name => page.getByRole('button', {name, exact: true}).click();
    await click('Seek');
    await checkRow(page, 'item-301', -45);
    for (const [edit, key, top] of [['insert', 'item-301', -45], ['shorten', 'item-301', 0],
      ['remove', 'item-302', 0], ['tail', 'item-300', 0], ['reset', 'new', 0]]) {
      await click('Leave');
      await click(edit);
      await checkRow(page, key, top);
    }
    await page.getByTestId('rows').evaluate(e => { e.scrollTop = 160; });
    await checkRow(page, 'item-1', 0);
    await click('Leave');
    await click('replace');
    await checkRow(page, 'fresh-0', 0);
  });

published('restoration follows visible edits and forgets an empty return', 'restore-edits',
  `use RestoringList, RestoringRow from "exact:lists"
component App:
  state keys: string[2000] = ["a", "b", "c", "d", "e", "f", "g"]
  state shown = false
  state query = ""
  action edit(op: string):
    if op == "seek":
      scrollIntoView("rows", "b", block="start", offset=15, behavior="instant")
    elif op == "query":
      query = query == "" ? "other" : ""
    elif op == "swap":
      keys = ["a", "b", "d", "c", "e", "f", "g"]
    elif op == "drop":
      keys = keys.filter(k => k != "b")
    elif op == "empty":
      keys = []
    elif op == "fill":
      keys = ["a", "b", "c", "d", "e", "f", "g"]
    elif op == "insert":
      keys = ["new"].concat(keys)
    else:
      shown = !shown
  view:
    column:
      RestoringList(name="rows", keys=keys, shown=shown, height=200, estimate=80, reset=query):
        for k in keys key=k:
          RestoringRow(item=k):
            view testId=k height=80
      for op in ["toggle", "seek", "query", "swap", "drop", "empty", "fill", "insert"] key=op:
        button op press=edit(op)
`, '/', async page => {
    const run = async (...ops) => {
      for (const name of ops) await page.getByRole('button', {name, exact: true}).click();
    };
    await run('toggle', 'seek');
    await checkRow(page, 'b', -15);
    await run('query', 'query', 'toggle', 'toggle');
    await checkRow(page, 'a', 0);

    await run('seek');
    await checkRow(page, 'b', -15);
    await run('toggle', 'empty', 'toggle', 'fill');
    await checkRow(page, 'a', 0);

    await run('seek');
    await checkRow(page, 'b', -15);
    await run('swap', 'toggle', 'drop', 'toggle');
    await checkRow(page, 'd', 0);

    await run('query', 'toggle', 'toggle');
    await checkRow(page, 'a', 0);
    // Move the first row below the viewport edge to report a negative clip.
    await page.getByTestId('a').evaluate(e => {
      e.parentElement.style.transform = 'translateY(20px)';
      document.querySelector('[data-testid="rows"]').scrollTop = 1;
    });
    await checkRow(page, 'a', 19);
    await run('toggle', 'insert', 'toggle');
    await checkRow(page, 'a', 0);
  });
