// A smooth reveal of a row crosses rows whose heights the page does not know yet.
import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { once, rejectionMessage } from './differential.mjs';

const blocks = ['start', 'center', 'end', 'nearest'];
const ports = {
  element: 'height=480 overflow-y="auto"',
  padded: 'height=480 overflow-y="auto" padding=16',
  document: 'display="block" max-height="none"',
};
const reveal = (row, block, behavior) =>
  `scrollIntoView("rows", ${row}, block="${block}", behavior="${behavior}")`;
// Rows at the end of the list, where its height limits the scroll.
const ends = [[159, 'end'], [157, 'end'], [157, 'start']];
const actions = [
  ...blocks.flatMap(block => [
    [`down-${block}`, reveal(50, block, 'smooth')],
    [`up-${block}`, reveal(60, block, 'smooth')],
  ]),
  ...blocks.slice(0, 3).map(block => [`at-${block}`, reveal(50, block, 'instant')]),
  ...ends.map(([row, block]) => [`last-${row}-${block}`, reveal(row, block, 'smooth')]),
  ['far', reveal(110, 'start', 'instant')],
  ['grow', 'before = 3'],
  ['append', 'after = 3'],
];
const name = id => id.replaceAll('-', '');
const source = (port, { heights = [40, 90, 150], estimate = 60, list = '' } = {}) => `component App
  state before = 0
  state after = 0
  state draft = ""
${actions.map(([id, body]) => `  action ${name(id)}\n    ${body}\n`).join('')}  view
    column
      row flex-wrap="wrap"
${actions.map(([id]) => `        button "${id}" press=${name(id)} testId="${id}"\n`).join('')}      input testId="field" aria-label="Draft" value=draft position="fixed" top=0 left=0
      list id="rows" testId="rows" listStyle="none" virtualized=true estimated-item-height=${estimate} ${ports[port]} ${list}
        for n in range(before + 160 + after) key=(n - before)
          row height=(n % 3 == 0 ? ${heights[0]} : (n % 3 == 1 ? ${heights[1]} : ${heights[2]})) flex-shrink=0 testId=\`row-\${n - before}\`
            text \`\${n - before}\`
`;

// A list with a fixed row height, a box and the page. No jump goes to an end, which would hide a miss.
const jumps = {
  list: ['scrollIntoView("rows", 180, block="start", behavior="smooth")', 'scrollIntoView("rows", 40, block="start")'],
  box: ['scrollIntoView("cell-180", block="nearest", behavior="smooth")', 'scrollIntoView("cell-100", block="nearest")'],
  'box by': ['scrollIntoView("cell-180", block="nearest", behavior="smooth")', 'scrollBy("box", 0, 900)'],
  'box offset': ['scrollIntoView("cell-180", block="nearest", behavior="smooth")', 'offset = 7000'],
  page: ['scrollIntoView("block-180", block="start", behavior="smooth")', 'scrollIntoView("block-20", block="start")'],
  'page by': ['scrollIntoView("block-180", block="start", behavior="smooth")', 'scrollBy(0, 900)'],
  'page focus': ['scrollIntoView("block-180", block="start", behavior="smooth")', 'focus("after")'],
  'page twice': ['scrollIntoView("block-180", block="start", behavior="smooth")',
    'scrollIntoView("block-20", block="start")\n    scrollIntoView("block-120", block="start", behavior="smooth")'],
};
const jumpSource = `component App
  state offset = 0
${Object.values(jumps).map((pair, i) => pair.map((body, j) => `  action ${'gj'[j]}${i}\n    ${body}\n`).join('')).join('')}  view
    column
      row position="fixed" top=0 left=0 flex-wrap="wrap"
${Object.keys(jumps).map((_, i) => ['g', 'j'].map(j => `        button "${j}${i}" press=${j}${i} testId="${j}${i}"\n`).join('')).join('')}      list id="rows" testId="rows" listStyle="none" virtualized=true estimated-item-height=40 height=200 overflow-y="auto"
        for n in range(200) key=n
          row height=40 testId=\`row-\${n}\`
            text \`\${n}\`
      scroll id="box" testId="box" height=200 scrollTop=offset
        for n in range(200) key=n
          row id=\`cell-\${n}\` height=40 flex-shrink=0
            text \`\${n}\`
      for n in range(200) key=n
        row id=\`block-\${n}\` testId=\`block-\${n}\` height=40
          text \`\${n}\`
      button "after" id="after"
      column height=2000
`;

const press = (page, id) => page.getByTestId(id).evaluate(button => button.click());

/** Resolves at the first of 30 frames that leave the scroller where it is. */
const rest = page => page.getByTestId('rows').evaluate((list, bound) => new Promise((done, fail) => {
  const port = list.scrollHeight > list.clientHeight + 1 ? list : document.scrollingElement;
  const from = performance.now();
  let last, still = 0;
  const frame = () => {
    still = port.scrollTop === last ? still + 1 : 0;
    last = port.scrollTop;
    if (still === 30) done(last);
    else if (performance.now() - from > bound) fail(Error('the scroll never rests'));
    else requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}), 20_000);

/** The distance of the row from where `block` puts it. */
const miss = (page, row, block) => page.evaluate(([row, block]) => {
  const node = document.querySelector(`[data-testid=row-${row}]`);
  if (!node) return `row ${row} is not mounted`;
  const list = document.querySelector('[data-testid=rows]');
  const own = list.scrollHeight > list.clientHeight + 1;
  const top = own ? list.getBoundingClientRect().top : 0;
  const height = own ? list.clientHeight : innerHeight;
  const box = node.getBoundingClientRect();
  const free = height - box.height;
  return Math.round(box.top - top - { start: 0, center: free / 2, end: free }[block]);
}, [row, block]);

export function registerGlides({ cli, engine }) {
  async function visit(port, mode, run, { change = html => html, rows, app = source(port, rows), ...options } = {}) {
    const work = mkdtempSync(join(tmpdir(), 'list-window-glides-'));
    writeFileSync(join(work, 'app.json'), '{"name":"Glides","app":{"id":"dev.exact.glides","name":"Glides"}}');
    writeFileSync(join(work, 'app.contract'), app);
    const out = join(work, 'out');
    const args = [cli, '--static-web', 'build', work, '--out', out, '--json'];
    if (mode === 'development') args.push('--dev');
    const result = Bun.spawnSync(args);
    expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
    const html = change(readFileSync(join(out, 'index.html'), 'utf8'));
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === '/') return new Response(html, {headers: {'content-type': 'text/html'}});
      const file = Bun.file(join(out, path));
      return await file.exists() ? new Response(file) : new Response(null, {status: 404});
    } });
    const browser = await suiteBrowser(engine);
    const context = await browser.newContext({ viewport: { width: 420, height: 700 }, ...options });
    try {
      const open = async run => {
        const page = await context.newPage(), errors = [];
        page.on('pageerror', error => errors.push(error.message));
        await page.goto(server.url.href);
        await page.locator('[data-testid^=row-]').first().waitFor();
        await run(page);
        expect(errors).toEqual([]);
        await page.close();
      };
      await run(open);
    } finally {
      await context.close();
      server.stop(true);
      rmSync(work, { recursive: true, force: true });
    }
  }

  const lands = (port, mode, options) => visit(port, mode, async open => {
    const missed = {};
    for (const direction of ['down', 'up']) for (const block of blocks) await open(async page => {
      if (direction === 'up') {
        await press(page, 'far');
        await rest(page);
      }
      await press(page, `${direction}-${block}`);
      await rest(page);
      const edge = block !== 'nearest' ? block : direction === 'down' ? 'end' : 'start';
      const distance = await miss(page, direction === 'down' ? 50 : 60, edge);
      if (!(Math.abs(distance) <= 1)) missed[`${direction}-${block}`] = distance;
    });
    expect(missed).toEqual({});
  }, options);

  for (const [port, mode] of [['element', 'release'], ['padded', 'release'], ['document', 'development']])
    test(`${port} ${mode} a smooth reveal rests on its row across unmeasured rows`, () => lands(port, mode));
  for (const port of ['element', 'document'])
    test(`${port} a late first scroll frame still reaches the measured row`, () =>
      visit(port, 'release', open => open(async page => {
        await page.getByTestId('rows').evaluate(list => {
          const port = list.scrollHeight > list.clientHeight + 1 ? list : document.scrollingElement;
          const scroll = port.scrollTo.bind(port);
          // A newer request supersedes the one still waiting for its first frame.
          let pending;
          port.scrollTo = options => {
            if (pending || options.behavior !== 'smooth') {
              cancelAnimationFrame(pending);
              port.scrollTo = scroll;
              return scroll(options);
            }
            let frames = 12;
            const start = () => {
              if (--frames) pending = requestAnimationFrame(start);
              else {
                port.scrollTo = scroll;
                scroll(options);
              }
            };
            pending = requestAnimationFrame(start);
          };
        });
        await press(page, 'down-start');
        await rest(page);
        expect(await miss(page, 50, 'start')).toBeWithin(-1, 2);
      })));

  for (const fraction of [0, 0.5])
    test(`a shorter rail clamps the reveal within ${fraction}px of its end`, () =>
      visit('element', 'release', open => open(async page => {
        await page.getByTestId('rows').evaluate((port, fraction) => {
          const scroll = port.scrollTo.bind(port);
          const {get} = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop');
          Object.defineProperty(port, 'scrollTop', {get() {
            const y = get.call(this);
            return y === this.scrollHeight - this.clientHeight ? y - fraction : y;
          }});
          // Reach the estimate before the new rows measure. Lose the correction
          // as the rail shrinks, then let the browser honor the retry.
          port.scrollTo = options => {
            if (options.behavior !== 'smooth') return scroll(options);
            let pending;
            port.scrollTo = correction => {
              if (correction.behavior !== 'smooth') return scroll(correction);
              if (pending === correction.top) {
                port.scrollTo = scroll;
                scroll(correction);
              }
              pending = correction.top;
            };
            scroll({...options, behavior:'instant'});
          };
        }, fraction);
        await press(page, 'last-157-end');
        await rest(page);
        expect(await miss(page, 157, 'end')).toBeWithin(-1, 2);
      }), { rows: { heights: [40, 40, 40], estimate: 120 } }));

  test('a smooth reveal rests on its row with reduced motion', () =>
    lands('element', 'release', { reducedMotion: 'reduce' }));

  const midway = page => page.waitForFunction(() => {
    const list = document.querySelector('[data-testid=rows]');
    return Math.max(list.scrollTop, scrollY) > 300;
  }, undefined, { polling: 'raf' });

  test('a smooth reveal follows its row when rows arrive above it', () =>
    visit('element', 'release', open => open(async page => {
      await press(page, 'down-start');
      await midway(page);
      await press(page, 'grow');
      await rest(page);
      expect(await miss(page, 50, 'start')).toBeWithin(-1, 2);
    })));

  test('the last reveal wins', () => visit('element', 'release', open => open(async page => {
    await press(page, 'down-end');
    await midway(page);
    await press(page, 'far');
    await rest(page);
    expect(await miss(page, 110, 'start')).toBeWithin(-1, 2);
  })));

  /** Resolves with where the three scrollers are right after the jump and at rest. */
  const interrupt = async (name, change) => {
    let places;
    await visit('element', 'release', open => open(async page => {
      places = await page.evaluate(async i => {
        const button = id => document.querySelector(`[data-testid=${id}]`);
        const nodes = [button('rows'), button('box'), document.scrollingElement];
        const read = () => nodes.map(node => Math.round(node.scrollTop));
        const frame = () => new Promise(requestAnimationFrame);
        button('g' + i).click();
        while (Math.max(...read()) < 300) await frame();
        // A person's press arrives between two frames.
        await new Promise(done => setTimeout(done, 5));
        const before = read();
        button('j' + i).click();
        const landed = read();
        let rests = landed;
        for (let still = 0; still < 30;) {
          await frame();
          const now = read();
          still = now.join() === rests.join() ? still + 1 : 0;
          rests = now;
        }
        const block = Math.round(document.querySelector('[data-testid=block-120]').getBoundingClientRect().top);
        return { before, landed, rests, block };
      }, Object.keys(jumps).indexOf(name));
    }), { app: jumpSource, change });
    return places;
  };
  const exact = async (name, change) => {
    const { before, landed, rests } = await interrupt(name, change);
    expect(landed, 'the jump moves at once').not.toEqual(before);
    expect(rests, 'the jump rests where it landed').toEqual(landed);
  };
  const singles = Object.keys(jumps).filter(name => name !== 'page twice');
  // WebKit scrolls to a focused control after the turn. Firefox adds `scrollBy` to the place where the
  // smooth scroll was going, on a plain page too.
  const others = { webkit: ['page focus'], firefox: ['box by', 'page by'] }[engine] ?? [];
  for (const name of singles.filter(name => !others.includes(name)))
    test(`a jump that interrupts a smooth scroll is exact: ${name}`, () => exact(name));
  test('a smooth scroll after a jump in the same turn runs on', async () =>
    expect((await interrupt('page twice')).block).toBeWithin(-1, 2));
  if (engine === 'chromium') {
    test('seed leaves the frame that Chromium adds to a jump', async () => {
      const change = html => once(html, "requestAnimationFrame(()=>node.scrollTo({left,top,behavior:'instant'}))", '0');
      expect(await rejectionMessage(exact('page', change))).toMatch('the jump rests where it landed');
    });
    test('seed ends a smooth scroll that follows a jump', async () => {
      const change = html => once(html, "!commands.some(([,args])=>args?.includes?.('smooth'))", 'true');
      expect((await interrupt('page twice', change)).block).not.toBeWithin(-1, 2);
    });
  }

  for (const port of Object.keys(ports))
    test(`${port} an instant reveal rests on its row`, () => visit(port, 'release', async open => {
      for (const block of blocks.slice(0, 3)) await open(async page => {
        await press(page, `at-${block}`);
        await rest(page);
        expect(await miss(page, 50, block), block).toBeWithin(-1, 2);
      });
    }));

  const shorter = () => visit('element', 'release', async open => {
    for (const [row, block] of ends) await open(async page => {
      const past = page.getByTestId('rows').evaluate(async list => {
        let most = 0, last = 0, still = 0;
        while (still < 30) {
          await new Promise(requestAnimationFrame);
          still = last > 0 && list.scrollTop === last ? still + 1 : 0;
          most = Math.max(most, last = list.scrollTop);
        }
        return most - last;
      });
      await press(page, `last-${row}-${block}`);
      // One frame of a fast scroll can cross a few viewports.
      expect(await past, 'the scroll flies past the end').toBeLessThan(4 * 480);
      // The end of the list stops the scroll before row 157 reaches the top.
      const last = block === 'start' ? 159 : row;
      expect(await miss(page, last, 'end'), `${row} ${block}`).toBeWithin(-1, 2);
    });
  }, { rows: { heights: [40, 40, 40], estimate: 120 } });
  test('a smooth reveal near the end rests on its row when rows are shorter than the estimate', () => shorter());
  // Put the first frame just short of the estimate. Measuring shorter rows moves the
  // destination behind that frame. Use an interior row so the rail cannot clamp the overshoot.
  const crossed = change => visit('element', 'release', open => open(async page => {
    await page.getByTestId('rows').evaluate(port => {
      const scroll = port.scrollTo.bind(port);
      port.scrollTo = options => {
        if (options.behavior !== 'smooth') return scroll(options);
        port.scrollTo = next => {
          if (next.top < port.scrollTop) {
            window.correction = next.behavior;
            port.scrollTo = scroll;
          }
          return scroll(next);
        };
        scroll({top: options.top - 100, behavior: 'instant'});
      };
    });
    await press(page, 'down-start');
    await rest(page);
    const correction = await page.evaluate(() => window.correction);
    expect(correction).toBeDefined();
    expect(correction, 'the scroll reverses smoothly').toBe('instant');
    expect(await miss(page, 50, 'start')).toBeWithin(-1, 2);
  }), { change, rows: { heights: [40, 40, 40], estimate: 120 } });
  test('a smooth reveal stops as soon as it crosses its revised destination', () => crossed());
  test('seed keeps a smooth reveal on its way to the first estimate', async () => {
    const change = html => once(once(html, 'ahead<=-1', 'false'), 'Math.min(left,ahead)', 'left');
    expect(await rejectionMessage(crossed(change))).toMatch('the scroll reverses smoothly');
  });

  const landings = blocks.map(block => [block, block === 'nearest' ? 'end' : block]);
  // A row's own button takes the focus once the row rests.
  const landing = port => `component App
${landings.map(([block]) => `  action ${block}\n    ${reveal(157, block, 'instant')}\n`).join('')}  action enter
    ${reveal(157, 'end', 'instant')}
    focus("field-157")
  view
    column
      row position="fixed" top=0 left=0 z-index=1
${[...blocks, 'enter'].map(id => `        button "${id}" press=${id} testId="${id}"\n`).join('')}      list id="rows" testId="rows" listStyle="none" virtualized=true estimated-item-height=120 ${ports[port]}
        for n in range(200) key=n
          row height=(n < 0 ? 41 : 40) flex-shrink=0 testId=\`row-\${n}\`
            button \`\${n}\` id=\`field-\${n}\` height=20
`;
  const settles = (port, change) => visit(port, 'release', async open => {
    for (const [id, edge] of [...landings, ['enter', 'end']]) await open(async page => {
      await press(page, id);
      expect(await miss(page, 157, edge), `${id} in the same turn`).toBeWithin(-1, 2);
      await rest(page);
      expect(await miss(page, 157, edge), `${id} after layout`).toBeWithin(-1, 2);
      if (id === 'enter') expect(await page.evaluate(() => document.activeElement.id)).toBe('field-157');
    });
  }, { change, app: landing(port) });
  for (const port of Object.keys(ports))
    test(`${port} an instant reveal rests on its row when rows are shorter than the estimate`, () => settles(port));
  test('seed measures only the first rows that an instant reveal mounts', async () => {
    expect(await rejectionMessage(settles('element', html => once(html, 'passes=50', 'passes=1'))))
      .toMatch(/in the same turn|after layout/);
  });

  test('a smooth reveal leaves the end that a list keeps, and a list keeps the end it reveals', () =>
    visit('element', 'release', open => open(async page => {
      await rest(page);
      expect(await miss(page, 159, 'end')).toBeWithin(-1, 2);
      await press(page, 'down-start');
      await rest(page);
      expect(await miss(page, 50, 'start')).toBeWithin(-1, 2);
      await press(page, 'last-159-end');
      await rest(page);
      expect(await miss(page, 159, 'end')).toBeWithin(-1, 2);
      await press(page, 'append');
      await rest(page);
      expect(await miss(page, 162, 'end')).toBeWithin(-1, 2);
    }), { rows: { list: 'scroll-start="end" scrollFollowEnd=true' } }));

  /**
   * Resolves with the distance of row 50 from the top after an input during its reveal. An input that
   * the page hears after the row arrived says nothing, so the reveal runs again.
   */
  const during = async (port, input, { focus, ...options } = {}) => {
    let distance, late = true;
    const event = { wheel: 'wheel', press: 'pointerdown', tap: 'pointerdown' }[input] ?? 'keydown';
    const reveal = async page => {
      const box = await page.getByTestId('rows').boundingBox();
      const point = [box.x + 100, Math.min(box.y + 100, 600)];
      await page.mouse.move(...point);
      if (focus ?? port === 'element') await page.getByTestId(focus ?? 'rows').evaluate(node => {
        if (node.tabIndex < 0) node.tabIndex = 0;
        node.focus({ preventScroll: true });
      });
      await press(page, 'down-start');
      await page.evaluate(event => addEventListener(event, () => {
        const list = document.querySelector('[data-testid=rows]');
        const top = list.scrollHeight > list.clientHeight + 1 ? list.getBoundingClientRect().top : 0;
        const row = document.querySelector('[data-testid=row-50]');
        window.late = !!row && Math.abs(row.getBoundingClientRect().top - top) <= 1;
      }, { capture: true, once: true }), event);
      await midway(page);
      if (input === 'wheel') await page.mouse.wheel(0, -40);
      else if (input === 'press') await page.mouse.click(...point);
      else if (input === 'tap') await page.touchscreen.tap(...point);
      else await page.keyboard.press(input);
      await rest(page);
      distance = await miss(page, 50, 'start');
      late = await page.evaluate(() => window.late);
    };
    await visit(port, 'release', async open => {
      for (let tries = 0; late && tries < 5; tries++) await open(reveal);
    }, options);
    expect(late, 'the input arrives during the reveal').toBe(false);
    return distance;
  };
  const stops = async (port, input, options) => {
    const distance = await during(port, input, options);
    if (typeof distance === 'number') expect(Math.abs(distance), 'the reader keeps their place').toBeGreaterThan(1);
  };
  const touch = { hasTouch: true };
  for (const port of ['element', 'document'])
    for (const [input, options] of [['wheel'], ['press'], ['tap', touch], ['ArrowUp']])
      test(`${port} a ${input} during a smooth reveal leaves the reader where they are`, () =>
        stops(port, input, options));

  for (const [port, input, focus] of [
    // Each engine scrolls at some modified arrows, and then the reader wins. These scroll nowhere.
    // WebKit on macOS scrolls a page at both Control and Option.
    ...(engine === 'webkit' ? [] : [['element', engine === 'firefox' ? 'Alt+ArrowUp' : 'Control+ArrowUp']]),
    ['element', 'ArrowLeft'],
    ['document', 'ArrowUp', 'field'],
    ['document', 'Space', 'grow'],
  ]) test(`${port} ${input}${focus ? ` in the ${focus} control` : ''} does not end a smooth reveal`, async () =>
    expect(await during(port, input, { focus })).toBeWithin(-1, 2));

  test('a reader who moves the list back in another way keeps their place', () =>
    visit('element', 'release', open => open(async page => {
      await press(page, 'down-start');
      await midway(page);
      await page.getByTestId('rows').evaluate(list => list.scrollTo({ top: 200, behavior: 'instant' }));
      expect(await rest(page)).toBeLessThan(400);
    })));

  for (const [input, options] of [['wheel'], ['press'], ['tap', touch]])
    test(`seed ignores a ${input} during a smooth reveal`, async () => {
      const change = html => once(html, "['wheel','pointerdown']", '[]');
      expect(await rejectionMessage(stops('element', input, { ...options, change })))
        .toMatch('the reader keeps their place');
    });
  test('seed ends a smooth reveal at a key that a field takes', async () => {
    const change = html => once(html, 'input:not([type=checkbox]),', '');
    expect(await during('document', 'ArrowUp', { focus: 'field', change })).not.toBeWithin(-1, 2);
  });
  test('seed ignores the padding of the list', async () => {
    const change = html => once(html, 'const here=()=>port===node?port.scrollTop-state.inset', 'const here=()=>port===node?port.scrollTop');
    expect(await rejectionMessage(lands('padded', 'release', { change }))).toMatch('down-start');
  });
}
