// A virtualized list that runs from left to right (LLP 1070).
import {expect} from 'bun:test';
import {press, publishedPages, text} from './support/published-pages.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const {published} = publishedPages(engine);

const reveals = [[1500, 'start'], [700, 'center'], [900, 'end'], [903, 'nearest']];
const strip = (list, item, body = '') => `component App:
  state first = 0
  state count = 2000
  state gap = 8
  state guess = 120
  state hidden = -1
  state edges = ""
  action early:
    edges = \`\${edges}start \`
  action late:
    edges = \`\${edges}end \`
  action spread:
    gap = 20
  action refine:
    guess = 84
  action both(from: number, to: number):
    gap = 20
    first = from
    count = to
  action hide(i: number):
    hidden = i
  action append:
    count = count + 5
${reveals.map(([i, edge]) => `  action show${i}:
    scrollIntoView("strip", ${i}, inline="${edge}")
`).join('')}  view:
    column width=390:
      list virtualized=true id="strip" testId="strip" display="flex" listStyle="none" ${list}:
        for i in range(count) key=i:
          ${item} testId=\`item-\${i}\`:
            text \`\${i}\`
      row:
        button "Spread" press=spread
        button "Refine" press=refine
        button "Hide 1501" press=hide(1501)
        button "Append" press=append
        button "Spread and append" press=both(0, 8)
        button "Spread and drop" press=both(2, 9)
${reveals.map(([i]) => `        button "Show ${i}" press=show${i}\n`).join('')}      text edges testId="edges"
${body}`;
const fixed = 'height=96 gap=8 estimated-item-width=96', square = 'view width=96 height=96';
const unequal = 'view width=(40 + (i * 37) % 160) height="100%"';

const frames = page => page.evaluate(async () => {
  for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
});
const scroll = async (page, x) => {
  await page.getByTestId('strip').evaluate((node, x) => node.scrollTo({left: x, behavior: 'instant'}), x);
  await frames(page);
};
/** The strip's scroll range, and its mounted items with their edges in the port. */
const read = page => page.getByTestId('strip').evaluate(node => {
  const port = node.getBoundingClientRect(), items = {};
  for (const item of node.querySelectorAll('[data-testid^=item-]')) {
    const box = item.getBoundingClientRect();
    items[item.textContent] = {left: box.left - port.left, right: box.right - port.left, top: box.top - port.top, height: box.height};
  }
  return {at: node.scrollLeft, end: node.scrollWidth - node.clientWidth, down: node.scrollHeight - node.clientHeight, items};
});
const near = (a, b) => expect(Math.abs(a - b)).toBeLessThanOrEqual(0.5);

published('a strip builds the items near the screen', 'strip', strip(fixed, square), '/', async page => {
  await frames(page);
  const end = 2000 * 104 - 8 - 390;
  for (const x of [0, 100_000, end]) {
    await scroll(page, x);
    const seen = await read(page), items = Object.entries(seen.items);
    expect(items.length).toBeLessThan(20);
    expect([seen.at, seen.end, seen.down]).toEqual([x, end, 0]);
    for (const [i, box] of items) expect(box).toEqual({left: i * 104 - x, right: i * 104 - x + 96, top: 0, height: 96});
    expect(items[0][1].left).toBeLessThanOrEqual(0);
    expect(items.at(-1)[1].right).toBeGreaterThanOrEqual(390);
  }
}, [], {}, engine);

published('a tool scrolls a strip to an item by its key', 'strip-tool', strip(fixed, unequal), '/', async (page, mode) => {
  if (mode !== 'development') return;
  await frames(page);
  const reveal = () => page.evaluate(() => {
    const host = document.body.sessionHost;
    return host.revealRow(document.querySelector('#strip'), '1200');
  });
  expect(await reveal()).toBe(false);
  await frames(page);
  expect(await reveal()).toBe(true);
}, [], {}, engine);

published('unequal items stay under the finger on the way back', 'strip-unequal', strip(fixed, unequal), '/', async page => {
  await press(page, 'Show 1500');
  await frames(page);
  near((await read(page)).items[1500].left, 0);
  for (let i = 0; i < 13; i++) {
    const before = await read(page);
    const [key, box] = Object.entries(before.items).find(([, box]) => box.right > 0);
    await scroll(page, before.at - 30);
    near((await read(page)).items[key].left, box.left + 30);
  }
}, [], {}, engine);

for (const side of ['padding-left', 'padding-inline-start'])
  published(`a keyed reveal takes the edge along a strip with ${side}`, `strip-reveal-${side}`,
    strip(`height=96 gap=8 ${side}=20 estimated-item-width=96`, unequal), '/', async page => {
      const box = async (name, key) => {
        await press(page, name);
        await frames(page);
        return (await read(page)).items[key];
      };
      const middle = await box('Show 700', 700);
      near((middle.left + middle.right) / 2, 195);
      near((await box('Show 900', 900)).right, 390);
      near((await box('Show 903', 903)).right, 390);
      near((await box('Show 1500', 1500)).left, 0);
    }, [], {}, engine);

published('a gap can change and an item without width keeps its own', 'strip-gap',
  strip('height=(gap * 12) align-items="center" gap=gap estimated-item-width=(80 + 16)',
    'view width=(i == hidden ? 0 : 96) height=40'), '/', async page => {
    await press(page, 'Show 1500');
    await frames(page);
    await press(page, 'Spread');
    await frames(page);
    let {items, end} = await read(page);
    near(items[1500].left, 0);
    expect(items[1501].left - items[1500].left).toBe(116);
    expect([items[1500].top, items[1500].height, end]).toEqual([100, 40, 2000 * 116 - 20 - 390]);
    await press(page, 'Hide 1501');
    await frames(page);
    ({items} = await read(page));
    near(items[1500].left, 0);
    expect(items[1502].left - items[1500].left).toBe(136);
  }, [], {}, engine);

published('a new gap keeps the widths of the items passed', 'strip-gap-measured',
  strip('height=96 gap=gap estimated-item-width=96', unequal), '/', async page => {
    for (let x = 0; x <= 3000; x += 300) await scroll(page, x);
    const before = await read(page);
    const [key, box] = Object.entries(before.items).find(([, box]) => box.right > 0);
    await press(page, 'Spread');
    await frames(page);
    const after = await read(page);
    near(after.end - before.end, 1999 * 12);
    near(after.items[key].left, box.left);
    await scroll(page, 0);
    near((await read(page)).end, after.end);
  }, [], {}, engine);

for (const [name, first, end] of [['Spread and append', 0, 8], ['Spread and drop', 2, 9]])
  published(`${name} counts each width once`, `strip-${end}`,
    strip('height=96 gap=gap estimated-item-width=96', unequal).replace('count = 2000', 'count = 7').replace('range(count)', 'range(count).slice(first)'), '/', async page => {
      await frames(page);
      await scroll(page, 1e6);
      await press(page, name);
      await frames(page);
      await scroll(page, 1e6);
      const {at, items} = await read(page);
      let left = 0;
      for (let i = first; i < end; i++) {
        if (items[i]) near(items[i].left + at, left);
        left += 40 + (i * 37) % 160 + 20;
      }
      near(at, Math.max(0, left - 20 - 390));
    }, [], {}, engine);

published('a new gap follows an item without width out of view', 'strip-gap-empty',
  strip('height=96 gap=(gap - 8) estimated-item-width=96', 'view width=(i == 1 ? 0 : 96) height=96 '),
  '/', async page => {
    await frames(page);
    await scroll(page, 5000);
    await press(page, 'Spread');
    await frames(page);
    near((await read(page)).end, 1999 * 96 + 1999 * 12 - 390);
  }, [], {}, engine);

published('a new estimate keeps the item at the edge in its place', 'strip-estimate',
  strip('height=96 gap=8 estimated-item-width=guess', 'view width=(i == 1 ? 90 : 80) height=96'), '/', async page => {
    await press(page, 'Show 1500');
    await frames(page);
    const range = (seen, guess) => {
      const most = 2000 * (guess + 8) - 8 - 390;
      expect(seen.end).toBeLessThanOrEqual(most);
      // The items it has shown count with their own width.
      expect(seen.end).toBeGreaterThan(most - 40 * (guess - 80));
    };
    let seen = await read(page);
    range(seen, 120);
    near(seen.items[1500].left, 0);
    await scroll(page, seen.at + 30);
    await press(page, 'Refine');
    await frames(page);
    seen = await read(page);
    range(seen, 84);
    near(seen.items[1500].left, -30);
    expect(Object.keys(seen.items).length).toBeLessThan(20);
  }, [], {}, engine);

published('the ends of a strip report once each', 'strip-edges',
  strip(`${fixed} reachstart=early reachend=late reach-margin="100px" keep-mounted=[7]`, square), '/', async page => {
    await frames(page);
    expect(await text(page, 'edges')).toBe('start ');
    await scroll(page, 100_000);
    expect(await text(page, 'edges')).toBe('start ');
    expect(Object.keys((await read(page)).items)).toContain('7');
    await scroll(page, 1e6);
    expect(await text(page, 'edges')).toBe('start end ');
  }, [], {}, engine);

published('a strip opens at its end and stays there', 'strip-end',
  strip('height=96 gap=8 estimated-item-width=60 scroll-start="end" scrollFollowEnd=true', unequal), '/', async page => {
    await frames(page);
    let seen = await read(page);
    near(seen.at, seen.end);
    near(seen.items[1999].right, 390);
    await press(page, 'Append');
    await frames(page);
    seen = await read(page);
    near(seen.at, seen.end);
    near(seen.items[2004].right, 390);
  }, [], {}, engine);

published('a strip and a vertical list on one page keep their own axis', 'strip-mixed', strip(fixed, unequal, `
      list virtualized=true id="rows" testId="rows" height=200 estimated-item-height=30:
        for i in range(count) key=i:
          view height=(20 + (i * 7) % 30):
            text \`Row \${i}\` testId="row"
`), '/', async page => {
  await scroll(page, 50_000);
  await page.getByTestId('rows').evaluate(node => node.scrollTo({top: 30_000, behavior: 'instant'}));
  await frames(page);
  const rows = await page.getByTestId('rows').evaluate(node => {
    const port = node.getBoundingClientRect(), boxes = [...node.querySelectorAll('[data-testid=row]')].map(row => row.parentElement.getBoundingClientRect());
    return {count: boxes.length, top: Math.min(...boxes.map(b => b.top - port.top)), bottom: Math.max(...boxes.map(b => b.bottom - port.top)), width: boxes[0].width, port: port.width};
  });
  expect(rows.count).toBeLessThan(30);
  expect(rows.top).toBeLessThanOrEqual(0);
  expect(rows.bottom).toBeGreaterThanOrEqual(200);
  expect(rows.width).toBe(rows.port);
  const boxes = Object.values((await read(page)).items);
  expect(boxes[0].left).toBeLessThanOrEqual(0);
  expect(boxes.at(-1).right).toBeGreaterThanOrEqual(390);
  expect(boxes.every(box => box.top === 0 && box.height === 96)).toBe(true);
}, [], {}, engine);

// Where the item's own `scrollIntoView` puts it: its edges in the port, which keeps 24 px clear on the
// left and 39 on the right, less its scroll margins, and its top in a page 600 px high.
const starts = {left: 34}, ends = {right: 347}, middle = {center: 190.5};
const calls = [
  [1060, 'inline="start"', starts, 0], [20, 'inline="center"', middle, 0], [1090, 'inline="end"', ends, 0],
  [40, '', starts, 0], [1075, 'inline="nearest", block="center"', ends, 252],
  [12, 'inline="start", block="nearest"', starts, 504], [99, 'inline="start", behavior="smooth"', starts, 0],
  [1400, 'behavior="smooth", block="end"', ends, 504],
];
published('a reveal in a strip moves the scrollers around it and keeps its clearances', 'strip-clear', `component App:
  state said = ""
${calls.map(([item, call], i) => `  action show${i}:
    scrollIntoView("strip", ${item}${call && ', ' + call}, then=ended)
`).join('')}  action ended(outcome: string):
    said = \`\${said}\${outcome} \`
  view:
    column width=390:
      row flex-wrap="wrap":
${calls.map((_, i) => `        button "Show ${i}" press=show${i}\n`).join('')}      view height=1500
      list virtualized=true id="strip" testId="strip" display="flex" listStyle="none" height=96 gap=8 estimated-item-width=96 scroll-padding-left="calc(10% - 15px)" scroll-padding-right="10%":
        for i in range(2000) key=i:
          view width=(40 + (i * 37) % 160) height=96 margin-left=6 scroll-margin-left=10 scroll-margin-right=4 testId=\`item-\${i}\`:
            text \`\${i}\`
      text said testId="said"
      view height=1500
`, '/', async page => {
  await page.setViewportSize({width: 800, height: 600});
  await frames(page);
  for (const [i, [item, call, side, top]] of calls.entries()) {
    // A pointer would scroll the page to the button.
    await page.evaluate(i => {
      scrollTo(0, 0);
      [...document.querySelectorAll('button')].find(button => button.textContent === `Show ${i}`).click();
    }, i);
    await page.evaluate(async () => {
      const strip = document.querySelector('#strip');
      for (let last, still = 0; still < 20;) {
        await new Promise(requestAnimationFrame);
        const now = `${strip.scrollLeft} ${scrollY}`;
        still = now === last ? still + 1 : 0;
        last = now;
      }
    });
    const seen = await read(page), box = seen.items[item];
    const strip = await page.getByTestId('strip').evaluate(node => node.getBoundingClientRect().top);
    const place = {...box, center: box && (box.left + box.right) / 2, top: strip};
    for (const [key, value] of Object.entries({...side, top}))
      expect(Math.abs(place[key] - value), `${item} ${call}: ${key} ${place[key]}, not ${value}`).toBeLessThanOrEqual(1);
    expect(Object.keys(seen.items).length).toBeLessThan(20);
  }
  expect(await text(page, 'said')).toBe('arrived '.repeat(calls.length));
}, [], {}, engine);
