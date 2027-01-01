// A virtualized list that starts at the right edge (LLP 1070 H5).
import {expect} from 'bun:test';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {press, publishedPages, text} from './support/published-pages.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const {published} = publishedPages(engine);

const app = (list, item, box = 'direction=(arabic ? "rtl" : "ltr")') => `component App:
  state arabic = true
  state from = 0
  state edges = ""
  state heard = ""
  action turn:
    arabic = !arabic
  action both:
    let by = arabic ? 5200 : -5200
    arabic = !arabic
    scrollBy("strip", by, 0)
  action over:
    arabic = !arabic
    scrollIntoView("strip", 200, inline="start")
  action early:
    edges = \`\${edges}start \`
  action late:
    edges = \`\${edges}end \`
  action moved(x: number, y: number, e: ScrollEvent):
    heard = \`\${x} \${e.firstVisibleKey ?? "-"} \${e.firstVisibleOffset}\`
  action before:
    from = from - 5
  action start:
    scrollIntoView("strip", 700, inline="start")
  action center:
    scrollIntoView("strip", 700, inline="center")
  action end:
    scrollIntoView("strip", 700, inline="end")
  action nearest:
    scrollIntoView("strip", 900)
  action glide:
    scrollIntoView("strip", 300, inline="start", behavior="smooth")
  action last:
    scrollIntoView("strip", 999, inline="end", behavior="smooth")
  view:
    column width=390 ${box}:
      list virtualized=true id="strip" testId="strip" display="flex" listStyle="none" height=96 gap=8 ${list}:
        for i in range(1000 - from).map(n => n + from) key=i:
          ${item} testId=\`item-\${i}\`:
            input aria-label=\`Field \${i}\` width=30
      row flex-wrap="wrap":
${['Turn', 'Both', 'Over', 'Before', 'Start', 'Center', 'End', 'Nearest', 'Glide', 'Last'].map(name => `        button "${name}" press=${name.toLowerCase()}\n`).join('')}      text edges testId="edges"
      text heard testId="heard"
`;
const square = 'view width=96 height=96', unequal = 'view width=(60 + (i * i * 37) % 160) height=96';
const snapped = 'view width=96 height=96 scroll-snap-align="start"';
const plain = 'estimated-item-width=96';

/** Waits until the strip rests, and reads it as distances from the edge where it starts. */
const rest = page => page.getByTestId('strip').evaluate(async node => {
  for (let last, still = 0; still < 8;) {
    await new Promise(requestAnimationFrame);
    still = node.scrollLeft === last ? still + 1 : 0;
    last = node.scrollLeft;
  }
  const port = node.getBoundingClientRect(), items = {}, leftward = getComputedStyle(node).direction === 'rtl';
  for (const item of node.querySelectorAll('[data-testid^=item-]')) {
    const box = item.getBoundingClientRect();
    items[item.dataset.testid.slice(5)] = leftward ? [port.right - box.right, port.right - box.left] : [box.left - port.left, box.right - port.left];
  }
  return {leftward, at: node.scrollLeft, end: node.scrollWidth - node.clientWidth, items};
});
const scroll = (page, left, behavior = 'instant') =>
  page.getByTestId('strip').evaluate((node, to) => node.scrollTo(to), {left, behavior});
const near = (a, b, why) => expect(Math.abs(a - b), `${why}: ${a}, not ${b}`).toBeLessThanOrEqual(1);
/** The mounted items are few, stand side by side and fill the port. */
const fills = ({items}, why) => {
  const all = Object.entries(items).map(([key, box]) => [Number(key), ...box]).sort((a, b) => a[0] - b[0]);
  expect(all.length, why).toBeLessThan(20);
  const shown = all.filter(([, from, to]) => to > 0 && from < 390);
  shown.slice(1).forEach(([key, from], i) => {
    expect(key, why).toBe(shown[i][0] + 1);
    near(from, shown[i][2] + 8, why);
  });
  expect(shown[0][1], why).toBeLessThanOrEqual(8);
  expect(shown.at(-1)[2], why).toBeGreaterThanOrEqual(382);
  return shown;
};

const strings = {'strings/en.json': '{"far":"Far"}', 'strings/ar.json': '{"far":"بعيد"}'};
published('an app in Arabic scrolls 1,000 items', 'leftward-arabic',
  app(plain, square, 'min-width=0').replace('"Start"', 't("far")'), '/', async page => {
    const context = await page.context().browser().newContext({locale: 'ar'});
    try {
      const own = await context.newPage();
      await own.goto(page.url());
      await own.getByRole('button', {name: 'بعيد', exact: true}).waitFor();
      let last = 0;
      for (let at = 0; at < 1000 * 104 - 8 - 390; at += 9000) {
        await scroll(own, -at);
        const seen = await rest(own);
        expect(seen.leftward).toBe(true);
        last = fills(seen, `at ${at}`).at(-1)[0];
      }
      await scroll(own, -1e6);
      expect(fills(await rest(own), 'end').at(-1)[0]).toBe(999);
      expect(last).toBeGreaterThan(900);
      await press(own, 'بعيد');
      near((await rest(own)).items[700][0], 0, 'key');
    } finally {
      await context.close();
    }
  }, [], strings, engine);

published('a strip from the right builds the items near the screen', 'leftward', app(`${plain} reachstart=early reachend=late`, square), '/', async page => {
  const end = 1000 * 104 - 8 - 390;
  for (const at of [0, 50_000, end, 300]) {
    await scroll(page, -at);
    const seen = await rest(page);
    expect([seen.leftward, seen.at, seen.end]).toEqual([true, at && -at, end]);
    fills(seen, `at ${at}`);
    for (const [key, [from]] of Object.entries(seen.items)) near(from, key * 104 - at, key);
    if (at === 50_000) expect(await text(page, 'edges')).not.toContain('end');
    if (at === end) expect(await text(page, 'edges')).toContain('end');
  }
}, [], {}, engine);

published('unequal items from the right stay under the finger, and a key brings one into view', 'leftward-unequal',
  app(`${plain} padding-inline-start=20 scroll=moved`, unequal), '/', async page => {
    await press(page, 'Start');
    let seen = await rest(page);
    near(seen.items[700][0], 0, 'start');
    for (let i = 0; i < 12; i++) {
      const [key, from] = fills(seen, 'way back')[0];
      await scroll(page, seen.at + 30);
      seen = await rest(page);
      near(seen.items[key][0], from + 30, `step ${i}`);
    }
    const [x, key, within] = (await text(page, 'heard')).split(' ');
    near(Number(x), seen.at, 'reported');
    near(-seen.items[key][0], Number(within), 'first visible offset');
    await press(page, 'Center');
    seen = await rest(page);
    near((seen.items[700][0] + seen.items[700][1]) / 2, 195, 'center');
    await press(page, 'End');
    near((await rest(page)).items[700][1], 390, 'end');
    await press(page, 'Nearest');
    near((await rest(page)).items[900][1], 390, 'nearest');
    await press(page, 'Glide');
    seen = await rest(page);
    near(seen.items[300][0], 0, 'smooth');
    fills(seen, 'smooth');
    // Key 999 is further than the estimates of the items in front of it say.
    await press(page, 'Last');
    seen = await rest(page);
    near(seen.items[999][1], 390, 'smooth to the end');
    near(-seen.at, seen.end, 'the end');
    await press(page, 'Glide');
    near((await rest(page)).items[300][0], 0, 'smooth again');
    await press(page, 'Before');
    near((await rest(page)).items[300][0], 0, 'insertion');
  }, [], {}, engine);

published('a wheel moves a strip from the right by its whole distance', 'leftward-wheel', app(plain, unequal), '/', async page => {
  await rest(page);
  await page.getByTestId('strip').hover();
  for (let i = 0; i < 10; i++) await page.mouse.wheel(-400, 0);
  let seen = await rest(page);
  near(seen.at, -4000, 'forward');
  fills(seen, 'forward');
  await press(page, 'Start');
  seen = await rest(page);
  const [key, from] = fills(seen, 'before')[0];
  await page.getByTestId('strip').hover();
  await page.mouse.wheel(200, 0);
  near((await rest(page)).items[key][0], from + 200, 'back');
}, [], {}, engine);

for (const [name, list, item] of [['plain', plain, unequal], ['padded', `${plain} padding-left=40`, unequal], ['snapping', 'scroll-snap-type="x mandatory"', snapped], ['snapping-padded', 'scroll-snap-type="x mandatory" padding-left=70', snapped]])
  published(`a change of direction keeps the first item of a ${name} strip`, `leftward-turn-${name}`, app(list, item), '/', async page => {
    await press(page, 'Start');
    near((await rest(page)).items[700][0], 0, 'start');
    for (const leftward of [false, true]) {
      // The first frame after the change already shows the item in its place.
      const first = await page.getByTestId('strip').evaluate(async node => {
        [...document.querySelectorAll('button')].find(button => button.textContent === 'Turn').click();
        await new Promise(requestAnimationFrame);
        await new Promise(done => {
          const channel = new MessageChannel();
          channel.port1.onmessage = done;
          channel.port2.postMessage(0);
        });
        const port = node.getBoundingClientRect(), box = node.querySelector('[data-testid=item-700]')?.getBoundingClientRect();
        return box && Math.min(Math.abs(box.left - port.left), Math.abs(box.right - port.right));
      });
      expect(first, 'first frame').toBeLessThanOrEqual(1);
      const seen = await rest(page);
      expect(seen.leftward).toBe(leftward);
      near(seen.items[700][0], 0, `leftward ${leftward}`);
      fills(seen, `leftward ${leftward}`);
    }
  }, [], {}, engine);

published('a strip that follows its end stays there when its direction changes', 'leftward-turn-end',
  app(`${plain} padding-left=40 scroll-start="end" scrollFollowEnd=true`, unequal).replace('range(1000 - from).map(n => n + from)', 'range(1000 - from)'), '/', async page => {
    for (const leftward of [true, false, true]) {
      const seen = await rest(page);
      expect(seen.leftward).toBe(leftward);
      near(Math.abs(seen.at), seen.end, `leftward ${leftward}`);
      // New items follow the last one, and the reader goes on to them.
      await press(page, 'Before');
      const next = await rest(page);
      near(Math.abs(next.at), next.end, `new items, leftward ${leftward}`);
      expect(next.end - seen.end).toBeGreaterThan(300);
      // A script that reads the layout lets the browser clamp the offset before the list hears of the turn.
      await page.getByTestId('strip').evaluate(async (node, wait) => {
        [...document.querySelectorAll('button')].find(button => button.textContent === 'Turn').click();
        await Promise.resolve();
        if (wait) node.scrollLeft;
      }, leftward);
    }
    // A reader who has left the end keeps the first item.
    await rest(page);
    await press(page, 'Start');
    await press(page, 'Turn');
    near((await rest(page)).items[700][0], 0, 'away from the end');
  }, [], {}, engine);

published('a change of direction during a smooth scroll leaves the items in place', 'leftward-turn-glide', app(plain, unequal), '/', async page => {
  for (const leftward of [false, true]) {
    await press(page, 'Start');
    await rest(page);
    // Turn in the scroll event. A second trip to the browser can miss the glide.
    const at = await page.getByTestId('strip').evaluate(async node => {
      const click = name => [...document.querySelectorAll('button')].find(button => button.textContent === name).click();
      const start = node.scrollLeft;
      click('Glide');
      do {
        await new Promise(done => node.addEventListener('scroll', done, {once: true}));
      } while (Math.abs(node.scrollLeft - start) < node.clientWidth);
      const at = node.scrollLeft;
      click('Turn');
      return at;
    });
    expect(Math.abs(at)).toBeGreaterThan(45_000);
    expect(Math.abs(at)).toBeLessThan(90_000);
    let seen = await rest(page);
    expect(seen.leftward).toBe(leftward);
    fills(seen, 'glide');
    await scroll(page, leftward ? -1e6 : 1e6);
    seen = await rest(page);
    near(Math.abs(seen.at), seen.end, 'the end');
    near(seen.items[999][1], 390, 'last');
  }
}, [], {}, engine);

published('a key keeps the scroll padding clear at both edges', 'leftward-clear',
  app(`${plain} scroll-padding-right=20 scroll-padding-left=6`, `${unequal} scroll-margin-right=5 scroll-margin-left=3`), '/', async page => {
    await press(page, 'Start');
    near((await rest(page)).items[700][0], 25, 'start');
    await press(page, 'End');
    near((await rest(page)).items[700][1], 381, 'end');
  }, [], {}, engine);

published('a snapping strip from the right rests on its items', 'leftward-snap',
  app('scroll-snap-type="x mandatory"', snapped), '/', async page => {
    for (const card of [400, 401, 0]) {
      await scroll(page, card && -card * 104 - 20);
      const seen = await rest(page);
      near(seen.items[card][0], 0, 'script');
      fills(seen, `card ${card}`);
    }
    await page.getByTestId('strip').evaluate(node => node.scrollBy({left: -5200, behavior: 'instant'}));
    near((await rest(page)).items[50][0], 0, 'scrollBy');
    await press(page, 'Glide');
    near((await rest(page)).items[300][0], 0, 'smooth');
  }, [], {}, engine);

published('a strip from the right opens at its end', 'leftward-end', app(`${plain} scroll-start="end"`, unequal), '/', async page => {
  const seen = await rest(page);
  near(seen.items[999][1], 390, 'last');
  fills(seen, 'end');
}, [], {}, engine);

for (const [name, list, item] of [['plain', `${plain} padding-left=40`, square], ['snapping', 'scroll-snap-type="x mandatory" padding-left=40', snapped]])
  published(`a change of direction and a scroll in one action reach the item of a ${name} strip`, `leftward-both-${name}`, app(list, item), '/', async page => {
    await press(page, 'Start');
    await rest(page);
    const there = async (item, leftward, why) => {
      const seen = await rest(page);
      expect(seen.leftward).toBe(leftward);
      near(seen.items[item]?.[0], 0, `${why}, leftward ${leftward}, at ${seen.at}`);
      fills(seen, why);
    };
    for (const [i, leftward] of [false, true].entries()) {
      await press(page, 'Both');
      await there(750 + 50 * i, leftward, 'scrollBy');
    }
    // A script of the page scrolls before the list hears of the turn.
    for (const leftward of [false, true]) {
      await page.getByTestId('strip').evaluate(async (node, leftward) => {
        [...document.querySelectorAll('button')].find(button => button.textContent === 'Turn').click();
        await Promise.resolve();
        const pad = parseFloat(getComputedStyle(node).paddingInlineStart);
        node.scrollTo({left: (leftward ? -1 : 1) * (300 * 104 + pad), behavior: 'instant'});
      }, leftward);
      await there(300, leftward, 'scrollTo');
    }
    for (const leftward of [false, true]) {
      await press(page, 'Over');
      await there(200, leftward, 'scrollIntoView');
      await press(page, 'Start');
      await rest(page);
    }
  }, [], {}, engine);

published('the arrow keys move a strip from the right by whole steps', 'leftward-keys', app(plain, unequal), '/', async page => {
  // Only this switch makes a headless Chromium animate a key's step.
  const smooth = await suiteBrowser(engine, engine === 'chromium' ? {args: ['--enable-smooth-scrolling']} : {});
  const context = await smooth.newContext();
  try {
    const own = await context.newPage();
    await own.goto(page.url());
    let {at} = await rest(own);
    const run = async times => {
      for (let i = 0; i < times; i++) {
        if (engine === 'webkit') await own.getByTestId('strip').evaluate(node => {
          node.step = new Promise(done => node.addEventListener('scrollend', () => done(node.scrollLeft), {once: true}));
        });
        await own.keyboard.down('ArrowLeft');
        // WebKit scrolls continuously until keyup. Release as soon as each step begins.
        if (engine === 'webkit') {
          await own.waitForFunction(x => document.querySelector('[data-testid=strip]').scrollLeft < x, at);
          await own.keyboard.up('ArrowLeft');
          at = await own.getByTestId('strip').evaluate(node => node.step);
        }
      }
      if (engine === 'webkit') return at;
      await own.keyboard.up('ArrowLeft');
      return (await rest(own)).at;
    };
    await own.getByTestId('strip').evaluate(node => { node.tabIndex = 0; node.focus(); });
    const step = await run(1);
    expect(step).toBeLessThan(0);
    near(await run(60), 61 * step, 'sixty more');
  } finally {
    await context.close();
  }
}, [], {}, engine);

published('a strip from the right reaches its end in a browser without scrollend', 'leftward-without-scrollend', app(plain, unequal), '/', async page => {
  await page.addInitScript(() => {
    delete HTMLElement.prototype.onscrollend;
    addEventListener('scrollend', event => event.stopImmediatePropagation(), true);
  });
  await page.reload();
  for (const at of [-3000, -50_000, -1e6]) {
    await rest(page);
    await scroll(page, at);
  }
  const seen = await rest(page);
  near(seen.items[999]?.[1], 390, 'last');
}, [], {}, engine);

// Physical distances from the left or top of a 300 point port, shared with the engine.
const cases = await Bun.file(new URL('../../engine/core-plan/src/state/list/reveal.csv', import.meta.url)).text();
for (const line of cases.trim().split('\n').slice(1)) {
  const [axis, dir, m, n, a, b, padding, ...expected] = line.split(',');
  const [flow, near, far, size, align] = axis === 'x'
    ? ['display="flex"', 'left', 'right', 'width', 'inline']
    : ['', 'top', 'bottom', 'height', 'block'];
  const edges = ['nearest', 'start', 'center', 'end'];
  const unit = padding.includes('%') ? 'percent' : 'points';
  published(`keyed reveals match the item border box ${axis} ${dir} ${unit}`, `box-${axis}-${dir}-${unit}`,
    `component App:
${edges.map(edge => `  action ${edge}:
    scrollIntoView("feed", 700, ${align}="${edge}", behavior="instant")`).join('\n')}
  view:
    column width=300:
      list id="feed" testId="feed" direction="${dir}" virtualized=true listStyle="none" ${flow} width=300 height=300 estimated-item-${size}=108 scroll-padding="${padding}":
        for i in range(1000) key=i:
          view width=100 height=100 margin-${near}=${m} margin-${far}=${n} scroll-margin-${near}=${a} scroll-margin-${far}=${b} testId=\`row-\${i}\`
${edges.map(edge => `      button "${edge}" press=${edge}`).join('\n')}
`, '/', async page => {
      expect(await page.getByTestId('row-700').count()).toBe(0);
      const seen = [], native = [];
      for (const edge of edges) {
        await press(page, edge);
        const [actual, oracle] = await page.getByTestId('row-700').evaluate((row, {near, align, edge}) => {
          const list = document.querySelector('[data-testid=feed]');
          const distance = () => row.getBoundingClientRect()[near] - list.getBoundingClientRect()[near];
          const actual = distance();
          if (edge === 'nearest') list.scrollTo(0, 0);
          row.scrollIntoView({[align]: edge, behavior: 'instant'});
          return [actual, distance()];
        }, {near, align, edge});
        seen.push(actual);
        native.push(oracle);
      }
      expect(native).toEqual(expected.map(Number));
      expect(seen).toEqual(native);
    });
}

published('a start reveal and a saved position on a strip that widens', 'saved-strip',
  await Bun.file(new URL('../../engine/core-plan/src/state/list/reveal.contract', import.meta.url)).text(), '/', async page => {
    const shelf = page.getByTestId('shelf');
    for (const pitch of [120, 170]) {
      if (pitch === 170) await press(page, 'Wider');
      for (const [key, at] of [['Jump', 6 - 25], ['Zero', 0], ['Within', 7]]) {
        await press(page, key);
        expect(await shelf.evaluate(node => -node.scrollLeft), key).toBe(40 * pitch + at);
      }
    }
  });

for (const [dir, edge, sign] of [['ltr', 'left', 1], ['rtl', 'right', -1]]) {
  published(`a saved position counts from the outer margin with all cards mounted (${dir})`, `saved-all-${dir}`,
    `component App:
  action restore(by: number):
    scrollIntoView("shelf", 40, inline="start", offset=by)
  view:
    column width=390:
      list id="shelf" testId="shelf" direction="${dir}" virtualized=true display="flex" height=100 gap=14 scroll-padding-${edge}=20 estimated-item-width=106:
        for i in range(80) key=i:
          view width=100 margin-${edge}=6 scroll-margin-${edge}=5 flex-shrink=0 flex-grow=0 testId=\`card-\${i}\`
      button "Zero" press=restore(0)
      button "Within" press=restore(7)
`, '/', async page => {
      expect(await page.getByTestId(/^card-/).count()).toBe(80);
      for (const [name, offset] of [['Zero', 0], ['Within', 7]]) {
        await press(page, name);
        expect(await page.getByTestId('shelf').evaluate(list => list.scrollLeft)).toBe(sign * (4800 + offset));
      }
    });
}
