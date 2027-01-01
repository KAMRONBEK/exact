// A virtualized list that snaps, and a pager, hold the items near the screen (LLP 1070).
import {expect, test} from 'bun:test';
import {press, publishedPages, requested, text} from './support/published-pages.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const {newPage, publish, published} = publishedPages(engine);

const COUNT = 2000;
const app = (list, item) => `component App:
  state more = 0
  state said = ""
  state wide = 390
  state size = 120
  action settled(e: SnapEvent):
    said = \`\${said}\${e.snapTargetInline?.id ?? "-"}/\${e.snapTargetInline?.key ?? "-"} \`
  action far:
    scrollIntoView("strip", 1500, inline="start")
  action glide:
    scrollIntoView("strip", 900, inline="start", behavior="smooth")
  action by:
    scrollBy("strip", 100000, 0)
  action before:
    more = 5
  action both:
    more = 5
    scrollBy("strip", 12800, 0)
  action widen:
    wide = 500
  action turn:
    wide = 1000
  action back:
    wide = 390
  action grow:
    size = 150
  action flat:
    size = 0
  view:
    column width=wide:
      list virtualized=true id="strip" testId="strip" display="flex" listStyle="none" height=96 ${list}:
        for i in range(${COUNT} + more).map(n => n - more) key=i:
          view id=\`card-\${i}\` height="100%" ${item} testId=\`item-\${i}\`:
            input aria-label=\`Field \${i}\` width=60
      row:
        button "Far" press=far
        button "Glide" press=glide
        button "By" press=by
        button "Before" press=before
        button "Both" press=both
        button "Widen" press=widen
        button "Turn" press=turn
        button "Back" press=back
        button "Grow" press=grow
        button "Flat" press=flat
      text said testId="said"
`;
const cards = ['gap=8 scroll-snap-type="x mandatory" scrollsnapchange=settled', 'width=120 scroll-snap-align="start"'];
const pages = ['gap=8 scroll-snap-type="x mandatory" scrollsnapchange=settled', 'width="100%" scroll-snap-align="center" scroll-snap-stop="always"'];
const strips = [['cards', cards, 128], ['pages', pages, 398]];

/** Waits until the list has rested for several frames, and reads it along the axis that scrolls. */
const rest = (page, down = false, id = 'strip') => page.getByTestId(id).evaluate(async (node, down) => {
  const at = down ? 'scrollTop' : 'scrollLeft', from = down ? 'top' : 'left', to = down ? 'bottom' : 'right';
  for (let last, still = 0; still < 12;) {
    await new Promise(requestAnimationFrame);
    const now = node[at];
    still = now === last ? still + 1 : 0;
    last = now;
  }
  const port = node.getBoundingClientRect(), items = {};
  for (const item of node.querySelectorAll('[data-testid^=item-]')) {
    const box = item.getBoundingClientRect();
    items[item.dataset.testid.slice(5)] = [box[from] - port[from], box[to] - port[from]];
  }
  const end = down ? node.scrollHeight - node.clientHeight : node.scrollWidth - node.clientWidth;
  return {at: node[at], end, elements: node.querySelectorAll('*').length, items};
}, down);
const near = (a, b, why) => expect(Math.abs(a - b), `${why}: ${a}, not ${b}`).toBeLessThanOrEqual(1);
/** The strip rests with the item `key` at its start, has its neighbours, and few others. */
const rests = (seen, key, why) => {
  near(seen.items[key]?.[0], 0, why);
  expect(seen.items[key + 1], why).toBeDefined();
  expect(Object.keys(seen.items).length, why).toBeLessThan(20);
};
const scroll = (page, left, behavior = 'instant') =>
  page.getByTestId('strip').evaluate((node, to) => node.scrollTo(to), {left, behavior});

for (const [name, [list, item], pitch] of strips) {
  published(`${name}: a jump lands on its item, which stays there`, `snap-jump-${name}`, app(list, item), '/', async page => {
    let seen = await rest(page);
    rests(seen, 0, 'start');
    near(seen.end, COUNT * pitch - 8 - 390, 'extent');
    expect(seen.elements).toBeLessThan(400);
    await press(page, 'Far');
    rests(await rest(page), 1500, 'command');
    await press(page, 'Glide');
    rests(await rest(page), 900, 'smooth command');
    await scroll(page, 700 * pitch + 20);
    rests(await rest(page), 700, 'script');
    await scroll(page, 1e7);
    seen = await rest(page);
    near(seen.items[COUNT - 1][1], 390, 'end');
    await scroll(page, 0);
    rests(await rest(page), 0, 'back');
  }, [], {}, engine);

  published(`${name}: a resize and new items leave the resting item in its place`, `snap-rest-${name}`, app(list, item), '/', async page => {
    await rest(page);
    await press(page, 'Far');
    await rest(page);
    // Every frame of the resize shows the item at its place.
    const drift = await page.getByTestId('strip').evaluate(async node => {
      const item = node.querySelector('[data-testid=item-1500]');
      let most = 0;
      [...document.querySelectorAll('button')].find(button => button.textContent === 'Widen').click();
      for (let i = 0; i < 12; i++) {
        await new Promise(requestAnimationFrame);
        await new Promise(done => {
          const channel = new MessageChannel();
          channel.port1.onmessage = done;
          channel.port2.postMessage(0);
        });
        most = Math.max(most, Math.abs(item.getBoundingClientRect().left - node.getBoundingClientRect().left));
      }
      return most;
    });
    expect(drift).toBeLessThanOrEqual(1);
    let seen = await rest(page);
    rests(seen, 1500, 'resize');
    if (name === 'pages') near(seen.items[1500][1], 500, 'page');
    await press(page, 'Before');
    seen = await rest(page);
    rests(seen, 1500, 'insertion');
    near(seen.at, 1505 * (name === 'pages' ? 508 : pitch), 'offset');
  }, [], {}, engine);

  published(`${name}: a field keeps its focus out of view, and typing brings it back`, `snap-focus-${name}`, app(list, item), '/', async page => {
    await rest(page);
    await page.getByRole('textbox', {name: 'Field 1', exact: true}).focus();
    await rest(page);
    await scroll(page, 600 * pitch);
    const seen = await rest(page);
    rests(seen, 600, 'away');
    expect(Object.keys(seen.items)).toContain('1');
    await page.keyboard.type('a');
    const back = await rest(page);
    expect(back.items[1][0]).toBeGreaterThanOrEqual(-1);
    expect(back.items[1][1]).toBeLessThanOrEqual(391);
    expect(await page.evaluate(() => document.activeElement.value)).toBe('a');
  }, [], {}, engine);

  published(`${name}: each rest names its item once`, `snap-event-${name}`, app(list, item), '/', async page => {
    await rest(page);
    for (const i of [300, 301, 5]) {
      await scroll(page, i * pitch, 'smooth');
      await page.waitForFunction(id => document.querySelector('[data-testid=said]').textContent.includes(`card-${id}/${id} `), i);
      await rest(page);
    }
    expect(await text(page, 'said')).toBe('card-300/300 card-301/301 card-5/5 ');
  }, [], {}, engine);
}

published('a strip comes back at its item from another page', 'snap-back', `${requested}
component App:
  action follow(url: string):
    nav = go(nav, url)
  action far:
    scrollIntoView("strip", 1500, inline="start")
  view:
    column width=390 navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        list virtualized=true id="strip" testId="strip" display="flex" listStyle="none" height=96 ${pages[0].replace(' scrollsnapchange=settled', '')}:
          for i in range(${COUNT}) key=i:
            view height="100%" ${pages[1]} testId=\`item-\${i}\`:
              text \`\${i}\`
        button "Far" press=far
        link "Second" href="/second"
      if top(nav).name == "second":
        h1 "Second"
`, '/', async page => {
    await rest(page);
    await press(page, 'Far');
    rests(await rest(page), 1500, 'command');
    await page.getByRole('link', {name: 'Second'}).click();
    await page.getByRole('heading', {name: 'Second'}).waitFor();
    await page.goBack();
    await page.getByTestId('strip').waitFor();
    rests(await rest(page), 1500, 'back');
  }, [], {}, engine);

published('cards of a computed width follow it', 'snap-computed',
  app(cards[0] + ' estimated-item-width=size', 'width=size scroll-snap-align="start"'), '/', async page => {
    await rest(page);
    await press(page, 'Far');
    rests(await rest(page), 1500, 'command');
    await press(page, 'Grow');
    const seen = await rest(page);
    rests(seen, 1500, 'new width');
    near(seen.at, 1500 * 158, 'offset');
    await press(page, 'Flat');
    const {items} = await rest(page), [first, next] = Object.values(items);
    expect(next[0] - first[0]).toBeLessThan(10);
  }, [], {}, engine);

// Of two words, the second is for the axis of a strip, whatever the space between them.
for (const [name, align] of [['one word', 'end'], ['two words', 'start  end']])
  published(`cards that rest at the end stay there with a new width: ${name}`, `snap-end-${name.replace(' ', '-')}`,
    app(cards[0] + ' estimated-item-width=size', `width=size scroll-snap-align="${align}"`), '/', async page => {
      await rest(page);
      await scroll(page, 1500 * 128 + 120 - 390);
      near((await rest(page)).items[1500][1], 390, 'before');
      await press(page, 'Grow');
      near((await rest(page)).items[1500][1], 390, 'after');
    }, [], {}, engine);

for (const align of ['start', 'center', 'end'])
  published(`a page that rests at its ${align} stays in view at every width, and so does the last`, `snap-turn-${align}`,
    app(cards[0] + ' padding-left=20 padding-right=20', `width="100%" scroll-snap-align="${align}" scroll-margin-left=20 scroll-margin-right=20`), '/', async page => {
      await rest(page);
      for (const key of [1500, COUNT - 1]) {
        await scroll(page, key * 358);
        for (const [name, wide] of [['Turn', 1000], ['Back', 390], ['Widen', 500], ['Back', 390]]) {
          await press(page, name);
          const {items} = await rest(page);
          near(items[key]?.[0], 20, `${key} at ${wide}`);
          near(items[key][1], wide - 20, `${key} at ${wide}`);
        }
      }
    }, [], {}, engine);

for (const [name, [list, item]] of strips)
  published(`${name}: a step in the turn that adds items starts at the item in view`, `snap-both-${name}`, app(list, item), '/', async page => {
    await rest(page);
    await press(page, 'Far');
    await rest(page);
    await press(page, 'Both');
    // `scroll-snap-stop` ends the step at the next page.
    rests(await rest(page), name === 'pages' ? 1501 : 1600, 'step');
  }, [], {}, engine);

published('elements without a key or an id are targets of their own beside a strip', 'snap-unkeyed',
  app(...cards).replace('      row:\n', `      scroll testId="plain" display="flex" flex-direction="row" overflow-x="auto" scroll-snap-type="x mandatory" scrollsnapchange=settled height=50:
${'        view min-width=390 height=40 scroll-snap-align="start"\n'.repeat(3)}      row:
`), '/', async page => {
    await rest(page);
    for (const [i, heard] of [[1, '/- '], [2, '/- /- ']]) {
      await page.getByTestId('plain').evaluate((node, left) => node.scrollTo({left, behavior: 'smooth'}), i * 390);
      await page.waitForFunction(said => document.querySelector('[data-testid=said]').textContent === said, heard);
    }
  }, [], {}, engine);

published('a step far along lands on the item there', 'snap-step', app(...cards), '/', async page => {
  await rest(page);
  await press(page, 'By');
  // 100,000 pixels end a quarter of the way into this item.
  rests(await rest(page), 781, 'step');
}, [], {}, engine);

published('padding and borders of a border box are part of the width', 'snap-boxed',
  app(cards[0], cards[1] + ' padding=16 border-width=3 border-style="solid" box-sizing="border-box"'), '/', async page => {
    await rest(page);
    await press(page, 'Far');
    const seen = await rest(page);
    rests(seen, 1500, 'command');
    near(seen.items[1500][1], 120, 'card');
    near(seen.items[1501][0], 128, 'next card');
  }, [], {}, engine);

published('padding outside the width does not make the cards overlap', 'snap-padded',
  app(cards[0], cards[1] + ' padding=16').replace(`range(${COUNT} `, 'range(200 '), '/', async page => {
  const {items} = await rest(page);
  near(items[0][1], 152, 'card');
  near(items[1][0], 160, 'next card');
}, [], {}, engine);

published('a pager scrolls beside a strip that snaps', 'pager-beside', app('gap=8', 'width="100%"').replace('      row:\n', `      list virtualized=true display="flex" listStyle="none" height=96 ${cards[0]}:
        for i in range(${COUNT}) key=i:
          view height="100%" ${cards[1]}:
            text \`\${i}\`
      row:
`), '/', async page => {
  await rest(page);
  await press(page, 'Far');
  rests(await rest(page), 1500, 'command');
  await scroll(page, 700 * 398);
  rests(await rest(page), 700, 'script');
}, [], {}, engine);

published('a pager without snap positions holds the pages near the screen', 'pager',
  app('gap=8 padding-left=10 padding-right=20', 'width="100%"'), '/', async page => {
    rests({items: Object.fromEntries(Object.entries((await rest(page)).items).map(([key, [from, to]]) => [key, [from - 10, to]]))}, 0, 'start');
    await press(page, 'Far');
    const seen = await rest(page);
    rests(seen, 1500, 'command');
    near(seen.items[1500][1], 360, 'page');
  }, [], {}, engine);

for (const [name, [list, item], pitch] of strips)
  published(`${name}: a wheel comes to rest on an item far along`, `snap-wheel-${name}`, app(list, item), '/', async page => {
    await rest(page);
    await page.getByTestId('strip').hover({position: {x: 200, y: 80}});
    for (let i = 0; i < 12; i++) {
      await page.mouse.wheel(pitch * 1.5, 0);
      await rest(page);
    }
    const {at, items} = await rest(page), key = Math.round(at / pitch);
    expect(key).toBeGreaterThan(10);
    rests({items}, key, 'wheel');
  }, [], {}, engine);

// Only Chromium lets a test move a finger.
if (engine === 'chromium')
  for (const [name, [list, item]] of strips)
    published(`${name}: a drag moves to the next item, and a fling stops on one`, `snap-touch-${name}`, app(list, item), '/', async page => {
      await rest(page);
      const cdp = await page.context().newCDPSession(page);
      await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true});
      /** Moves a finger to the left in `steps` of `ms`, and lifts it after `hold`. */
      const swipe = async (distance, steps, ms, hold) => {
        let at = Date.now() / 1000;
        const send = (type, x) => cdp.send('Input.dispatchTouchEvent',
          {type, timestamp: at, touchPoints: x === undefined ? [] : [{x, y: 80}]});
        await send('touchStart', 350);
        for (let i = 1; i <= steps; i++) {
          at += ms / 1000;
          await send('touchMove', 350 - distance * i / steps);
        }
        at += hold / 1000;
        await send('touchEnd');
      };
      await swipe(name === 'pages' ? 300 : 100, 20, 30, 300);
      rests(await rest(page), 1, 'slow drag');
      const built = Math.max(...Object.keys((await rest(page)).items).map(Number));
      await (name === 'pages' ? swipe(200, 5, 8, 0) : swipe(330, 8, 2, 0));
      const seen = await rest(page), key = Number(Object.entries(seen.items).find(([, [left]]) => Math.abs(left) <= 1)?.[0]);
      rests(seen, key, 'fling');
      // `scroll-snap-stop` ends the fling at the next page. Chromium sometimes lets a simulated finger
      // pass it, also when every page is built.
      if (name === 'pages') expect([2, 3]).toContain(key);
      else expect(key).toBeGreaterThan(built);
    }, [], {}, engine);

/** Moves a finger over the strip from `from` to `to`, in `steps` of `ms`. */
async function flick(page, down, from, to, steps, ms) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true});
  const box = await page.getByTestId('strip').boundingBox();
  let at = Date.now() / 1000;
  const send = (type, along) => cdp.send('Input.dispatchTouchEvent', {type, timestamp: at, touchPoints:
    along === undefined ? [] : [down ? {x: box.x + 200, y: box.y + along} : {x: box.x + along, y: box.y + 48}]});
  await send('touchStart', from);
  for (let i = 1; i <= steps; i++) {
    at += ms / 1000;
    await send('touchMove', from + (to - from) * i / steps);
  }
  await send('touchEnd');
}

// Each form has 1,000 items: how the list and its items look, what the window needs to know, the
// part of an item that rests and where, and how many items the end of a scroll can be off. Null
// allows any: with a wrong estimate the browser chooses among positions that are still to move.
const varied = 'height=(200 + i * 37 % 5 * 40)';
const forms = [
  ['pages', true, 'height=400 scroll-snap-type="y mandatory"', 'height="100%" scroll-snap-align="start"', '', 0, 0, 0],
  ['posts', true, 'height=400 scroll-snap-type="y mandatory"', `${varied} scroll-snap-align="start"`, 'estimated-item-height=280', 0, 0, 1],
  ['posts of twice the estimate', true, 'height=400 scroll-snap-type="y mandatory"', `${varied} scroll-snap-align="start"`, 'estimated-item-height=140', 0, 0, null],
  ['centered posts', true, 'height=400 scroll-snap-type="y mandatory"', `${varied} scroll-snap-align="center"`, 'estimated-item-height=280', .5, 200, 1],
  ['spaced posts', true, 'height=400 padding-top=16 scroll-snap-type="y mandatory"', 'margin-bottom=12 scroll-margin-bottom=4 scroll-snap-align="end"', 'estimated-item-height=292', 1, 412, 1, varied],
  ['cards of several widths', false, 'height=96 display="flex" gap=8 scroll-snap-type="x mandatory"',
    'width=(90 + i * 37 % 5 * 30) flex-shrink=0 height="100%" scroll-snap-align="start"', 'estimated-item-width=150', 0, 0, 1],
];

// Bypass the list's methods so it cannot put marks at the destination before a fling.
// WebKit passes snap points on a smooth scrollBy even with every item present.
function glide(node, [down, by]) {
  const at = down ? 'scrollTop' : 'scrollLeft', from = node[at];
  const ended = new Promise(done => node.addEventListener('scrollend', () => done(node[at] - from), {once: true}));
  Element.prototype.scrollTo.call(node, {[down ? 'top' : 'left']: from + by, behavior: 'smooth'});
  return ended;
}

for (const [name, down, list, item, estimate, part, place, off, inner = ''] of forms) {
  const column = (id, asked, prefix) => `      list ${asked} testId="${id}" listStyle="none" ${list}:
        for i in range(1000) key=i:
          view ${item} testId=\`${prefix}-\${i}\`:
            view ${inner}:
              text \`\${i}\`
`;
  published(`${name}: a scroll ends at the item where it would with every item in the page`, `snap-same-${name.replaceAll(' ', '-')}`,
    `component App:
  view:
    column width=390:
${column('strip', `virtualized=true ${estimate}`, 'item')}${column('whole', 'virtualized=false', 'item')}`, '/', async page => {
      page.setDefaultTimeout(30000);
      await rest(page, down);
      for (const by of [300, 5200, 7000, -1300, -6500, 7900, -7000]) {
        await Promise.all(['strip', 'whole'].map(id => page.getByTestId(id).evaluate(glide, [down, by])));
        const [seen, whole] = [await rest(page, down), await rest(page, down, 'whole')];
        expect(Object.keys(seen.items).length, `${by}`).toBeLessThan(20);
        const resting = ({items}) => Number(Object.entries(items)
          .find(([, [from, to]]) => Math.abs(from + (to - from) * part - place) <= 1)?.[0]);
        expect(resting(seen), `${by}: at rest from ${seen.at}`).not.toBeNaN();
        if (off !== null) expect(Math.abs(resting(seen) - resting(whole)), `${by}`).toBeLessThanOrEqual(off);
        // The next scroll starts at the same item in both, so that differences do not add up.
        await page.getByTestId('whole').evaluate((node, [key, part, place, at, from, to]) => {
          const port = node.getBoundingClientRect(), box = node.querySelector(`[data-testid=item-${key}]`).getBoundingClientRect();
          node[at] += box[from] - port[from] + (box[to] - box[from]) * part - place;
        }, [resting(seen), part, place, ...(down ? ['scrollTop', 'top', 'bottom'] : ['scrollLeft', 'left', 'right'])]);
        await rest(page, down, 'whole');
      }
    }, [], {}, engine);
}

const feed = (item, estimate) => `component App:
  state more = 0
  state said = ""
  state tall = 400
  action settled(e: SnapEvent):
    said = \`\${said}\${e.snapTargetBlock?.id ?? "-"}/\${e.snapTargetBlock?.key ?? "-"} \`
  action far:
    scrollIntoView("strip", 700)
  action before:
    more = 5
  action taller:
    tall = 520
  view:
    column width=390:
      list virtualized=true id="strip" testId="strip" listStyle="none" height=tall scroll-snap-type="y mandatory" scrollsnapchange=settled ${estimate}:
        for i in range(1000 + more).map(n => n - more) key=i:
          view id=\`card-\${i}\` ${item} scroll-snap-align="start" testId=\`item-\${i}\`:
            input aria-label=\`Field \${i}\` width=60
      row:
        button "Far" press=far
        button "Before" press=before
        button "Taller" press=taller
      text said testId="said"
`;
for (const [name, item, estimate] of [['pages', 'height="100%"', ''], ['posts', varied.replaceAll('i ', '(i + 5) '), 'estimated-item-height=140']])
  published(`a feed of ${name} keeps its item through a jump, new items, a resize and keys`, `snap-feed-${name}`, feed(item, estimate), '/', async page => {
    rests(await rest(page, true), 0, 'start');
    await page.getByRole('textbox', {name: 'Field 1', exact: true}).focus({preventScroll: true});
    await press(page, 'Far');
    let seen = await rest(page, true);
    rests(seen, 700, 'jump');
    await page.waitForFunction(() => document.querySelector('[data-testid=said]').textContent.includes('card-700/700 '));
    await press(page, 'Before');
    rests(await rest(page, true), 700, 'insertion');
    await press(page, 'Taller');
    seen = await rest(page, true);
    rests(seen, 700, 'resize');
    if (name === 'pages') near(seen.items[700][1], 520, 'page');
    await page.getByRole('textbox', {name: 'Field 700', exact: true}).focus();
    await page.getByTestId('strip').evaluate(node => { node.tabIndex = 0; node.focus(); });
    await page.keyboard.press('ArrowDown');
    await page.waitForFunction(at => document.querySelector('[data-testid=strip]').scrollTop > at + 50, seen.at);
    seen = await rest(page, true);
    const [key] = Object.entries(seen.items).find(([, [top]]) => Math.abs(top) <= 1) ?? [];
    expect(Number(key), 'arrow').toBeGreaterThan(700);
    await page.keyboard.press('End');
    await page.waitForFunction(() => document.querySelector('[data-testid=item-999]'));
    seen = await rest(page, true);
    near(seen.items[999][1], 520, 'end');
    expect(Object.keys(seen.items).length).toBeLessThan(20);
  }, [], {}, engine);

const upright = 'height=400 scroll-snap-type="y mandatory"';
const across = 'height=96 display="flex" gap=8 scroll-snap-type="x mandatory"';
for (const [name, down, list, item] of [
  ['feed', true, upright, 'height="100%"'],
  ['strip', false, across, 'width="100%" height="100%"'],
])
  published(`one wheel step in a ${name} stops at the next page`, `snap-wheel-step-${name}`, `component App:
  view:
    column width=390:
      list virtualized=true testId="strip" listStyle="none" ${list}:
        for i in range(1000) key=i:
          view ${item} scroll-snap-align="start" testId=\`item-\${i}\`:
            text \`\${i}\`
`, '/', async page => {
    rests(await rest(page, down), 0, 'start');
    await page.getByTestId('strip').hover({position: {x: 200, y: 48}});
    await page.mouse.wheel(down ? 0 : 300, down ? 300 : 0);
    await page.waitForFunction(at => document.querySelector('[data-testid=strip]')[at] > 0, down ? 'scrollTop' : 'scrollLeft');
    rests(await rest(page, down), 1, 'wheel');
  }, [], {}, engine);

for (const [name, down, list, item, size] of [
  ['feed of pages', true, upright, 'height="100%"', 400],
  ['feed of posts', true, `estimated-item-height=140 ${upright}`, varied, 400],
  ['strip', false, across, 'width=120', 390],
  ['strip of pages', false, across, 'width="100%"', 390],
])
  published(`a ${name} opens at its end and stays there`, `snap-end-${name.replaceAll(' ', '-')}`, `component App:
  state count = 1000
  action add:
    count = count + 1
  view:
    column width=390:
      list virtualized=true testId="strip" listStyle="none" scroll-start="end" scrollFollowEnd=true ${list}:
        for i in range(count) key=i:
          view ${item} scroll-snap-align="end" testId=\`item-\${i}\`:
            text \`\${i}\`
      button "Add" press=add
`, '/', async page => {
    near((await rest(page, down)).items[999]?.[1], size, 'opening');
    await press(page, 'Add');
    const seen = await rest(page, down);
    near(seen.items[1000]?.[1], size, 'new item');
    expect(Object.keys(seen.items).length).toBeLessThan(20);
    // A reader who leaves the end scrolls as in any other list.
    const moved = await page.getByTestId('strip').evaluate(glide, [down, -5200]);
    expect(Math.abs(moved + 5200), `moved by ${moved}`).toBeLessThanOrEqual(size);
    const away = await rest(page, down);
    expect(Object.values(away.items).some(([, to]) => Math.abs(to - size) <= 1), 'at rest on an item').toBe(true);
    expect(away.items[1000]).toBeUndefined();
    await page.getByTestId('strip').evaluate((node, down) =>
      node.scrollTo({[down ? 'top' : 'left']: down ? node.scrollHeight : node.scrollWidth, behavior: 'instant'}), down);
    await rest(page, down);
    await press(page, 'Add');
    near((await rest(page, down)).items[1001]?.[1], size, 'new item after a return');
  }, [], {}, engine);

published('a list that rests inside an item longer than itself stays there', 'snap-long', `component App:
  view:
    list virtualized=true testId="strip" listStyle="none" width=390 height=400 estimated-item-height=1000 scroll-snap-type="y mandatory":
      for i in range(200) key=i:
        view height=(900 + i % 3 * 100) scroll-snap-align="start" testId=\`item-\${i}\`:
          text \`\${i}\`
`, '/', async page => {
  await rest(page, true);
  const [at, ends] = await page.getByTestId('strip').evaluate(async node => {
    let ends = 0;
    node.addEventListener('scrollend', () => ends++);
    Element.prototype.scrollBy.call(node, {top: 250, behavior: 'smooth'});
    for (let i = 0; i < 90; i++) await new Promise(requestAnimationFrame);
    return [node.scrollTop, ends];
  });
  near(at, 250, 'offset');
  expect(ends).toBeLessThanOrEqual(2);
}, [], {}, engine);

published('rows with a margin on both sides keep the space of a block layout', 'snap-margins', `component App:
  view:
    list virtualized=true testId="strip" listStyle="none" width=390 height=400 estimated-item-height=60 scroll-snap-type="y mandatory":
      for i in range(200) key=i:
        view height=48 margin-top=8 margin-bottom=12 scroll-snap-align="start" testId=\`item-\${i}\`:
          text \`\${i}\`
`, '/', async page => {
  const {items} = await rest(page, true);
  near(items[1][0] - items[0][1], 12, 'space between two rows');
}, [], {}, engine);

published('an item rests at its place with a margin inside it', 'snap-inner-margin', `component App:
  view:
    list virtualized=true testId="strip" listStyle="none" width=390 height=400 scroll-snap-type="y mandatory":
      for i in range(200) key=i:
        view height=200 scroll-snap-align="start" testId=\`item-\${i}\`:
          text \`\${i}\` margin-top=20 margin-bottom=10
`, '/', async page => {
  await rest(page, true);
  await page.getByTestId('strip').evaluate(node => node.scrollTo(0, 12000));
  const {items} = await rest(page, true);
  expect(Object.values(items).some(([start]) => Math.abs(start) <= 1), 'at rest on an item').toBe(true);
}, [], {}, engine);

for (const [name, down, list, item] of [
  ['feed', true, 'height=400 scroll-snap-type="y mandatory"', 'height="100%"'],
  ['strip', false, 'height=96 display="flex" scroll-snap-type="x mandatory"', 'width=400'],
])
  published(`a script that writes the offset of a ${name} lands on the item there`, `snap-write-${name}`, `component App:
  view:
    list virtualized=true testId="strip" listStyle="none" width=390 ${list}:
      for i in range(1000) key=i:
        view ${item} scroll-snap-align="start" testId=\`item-\${i}\`:
          text \`\${i}\`
`, '/', async page => {
    await rest(page, down);
    const act = write => page.getByTestId('strip').evaluate(write, down);
    await act((node, down) => { node[down ? 'scrollTop' : 'scrollLeft'] = 200000; });
    rests(await rest(page, down), 500, 'offset');
    await act((node, down) => node.scroll({[down ? 'top' : 'left']: 320000}));
    rests(await rest(page, down), 800, 'scroll');
    await act((node, down) => { node[down ? 'scrollTop' : 'scrollLeft'] -= 120000; });
    rests(await rest(page, down), 500, 'step');
  }, [], {}, engine);

test('a strip of mixed widths in an embedded app follows the direction of the page around it', async () => {
  const {site} = publish('snap-embed', `component App:
  view:
    column width=390:
      list virtualized=true testId="strip" listStyle="none" height=96 display="flex" gap=8 estimated-item-width=150 scroll-snap-type="x mandatory":
        for i in range(200) key=i:
          view width=(90 + i * 37 % 5 * 30) flex-shrink=0 height="100%" scroll-snap-align="start" testId=\`item-\${i}\`:
            text \`\${i}\`
`, '--embed', '--element', 'x-strip');
  const page = await newPage();
  try {
    await page.setContent('<div dir="rtl"><x-strip></x-strip></div>');
    await page.addScriptTag({type: 'module', path: `${site}/index.js`});
    near((await rest(page)).items[0][1], 390, 'the first card is at the right');
    await page.getByTestId('strip').evaluate(node => { node.scrollLeft = -3000; });
    const {items} = await rest(page);
    expect(Object.values(items).some(([, right]) => Math.abs(right - 390) <= 1), 'a card at the right').toBe(true);
  } finally {
    await page.close();
  }
}, 60000);

for (const [name, list, item] of [
  ['snapping cards', 'gap=8 scroll-snap-type="x mandatory"', 'width=120 scroll-snap-align="start"'],
  ['pages', 'gap=8 scroll-snap-type="x mandatory"', 'width="100%" scroll-snap-align="start"'],
  ['cards', 'gap=8 estimated-item-width=120', 'width=120 flex-shrink=0'],
])
  test(`a strip of ${name} in an embedded app fills its box from the right on a right-to-left page`, async () => {
    const {site} = publish(`snap-embed-${name.replace(' ', '-')}`, `component App:
  view:
    column width=390:
      list virtualized=true testId="strip" listStyle="none" height=96 display="flex" ${list}:
        for i in range(1000) key=i:
          view ${item} height="100%" testId=\`item-\${i}\`:
            text \`\${i}\`
`, '--embed', '--element', 'x-strip');
    const page = await newPage(), pitch = name === 'pages' ? 398 : 128;
    try {
      await page.setContent('<div dir="rtl"><x-strip></x-strip></div>');
      await page.addScriptTag({type: 'module', path: `${site}/index.js`});
      for (const key of [0, 400, 900, 20]) {
        await page.getByTestId('strip').evaluate((node, left) => { node.scrollLeft = left; }, -key * pitch);
        const {items} = await rest(page);
        expect(Object.keys(items).length).toBeLessThan(20);
        near(items[key]?.[1], 390, `the right edge of card ${key}`);
        expect(Math.min(...Object.values(items).map(([left]) => left)), `the cards from ${key} fill the box`).toBeLessThanOrEqual(8);
      }
    } finally {
      await page.close();
    }
  }, 60000);

if (engine === 'chromium')
  for (const [name, down, list, item, estimate] of forms.filter(([name]) => /^pages|twice|cards/.test(name)))
    published(`${name}: a fling stops on an item`, `snap-fling-${name.replaceAll(' ', '-')}`, `component App:
  view:
    list virtualized=true testId="strip" listStyle="none" width=390 ${estimate} ${list}:
      for i in range(1000) key=i:
        view ${item} testId=\`item-\${i}\`:
          text \`\${i}\`
`, '/', async page => {
      let last = await rest(page, down);
      for (const [from, to] of [[350, 20], [350, 20], [30, 330]]) {
        await flick(page, down, from, to, 8, 2);
        const seen = await rest(page, down);
        const [key] = Object.entries(seen.items).find(([, [start]]) => Math.abs(start) <= 1) ?? [];
        expect(key, `from ${last.at} to ${seen.at}`).toBeDefined();
        expect(Math.sign(seen.at - last.at)).toBe(Math.sign(from - to));
        expect(Object.keys(seen.items).length).toBeLessThan(20);
        last = seen;
      }
    }, [], {}, engine);
