import { afterAll, beforeAll, expect, setDefaultTimeout, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { tool } from '../../tools/browser/paths.mjs';

// macOS takes seconds over the first launch of a newly linked CLI, which the first test pays for.
setDefaultTimeout(60_000);

const root = resolve(import.meta.dir, '../..');
const cli = process.env.EXACT_LIST_MAXIMUM_CLI ?? tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
const units = ['px', '%', 'em', 'rem', 'vw', 'vh', 'vmin', 'vmax', 'svw', 'svh', 'lvw', 'lvh', 'dvw', 'dvh'];

let browser, work;
beforeAll(async () => {
  browser = await suiteBrowser('chromium');
  work = mkdtempSync(join(tmpdir(), 'exact-numeric-units-'));
});
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

function source() {
  const boxes = units.map((unit, i) => `      view width=\`\${size}${unit}\` height=4 font-size=8 testId="slot-${i}"\n` +
    `      view width=(size == 25 ? "25${unit}" : "10${unit}") height=4 font-size=8 testId="literal-${i}"`).join('\n');
  return `component App:
  state size = 10
  action grow:
    size = 25
  action invalid:
    size = -1
  action overflow:
    size = size / 0
  view:
    column width=400:
      button "Grow" press=grow
      button "Invalid" press=invalid
      button "Overflow" press=overflow
${boxes}
`;
}

async function visit(name, sourceCode, dev, check) {
  const app = join(work, `${name}-${dev}`), out = join(app, 'out');
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), '{"name":"Units","app":{"id":"dev.exact.units","name":"Units"}}');
  writeFileSync(join(app, 'app.contract'), sourceCode);
  const result = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json', ...(dev ? ['--dev'] : [])], { cwd: root });
  expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
  const html = readFileSync(join(out, 'index.html'), 'utf8');
  const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: () => new Response(html, { headers: { 'content-type': 'text/html' } }) });
  let page;
  try {
    page = await browser.newPage({ viewport: { width: 800, height: 600 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://rows.example/**', route => route.fulfill({ json: [1, 2], headers: { 'access-control-allow-origin': '*' } }));
    await page.goto(server.url.href);
    await check(page);
    expect(errors).toEqual([]);
  } finally {
    server.stop(true);
    await page?.context().close();
  }
}

// The value that each length has when `points` is 12, 20 and 16.
const lengths = [
  ['number', 'points >= 16 ? points : 4', ['4px', '20px', '16px']],
  ['unit', 'points >= 16 ? "1rem" : "50%"', ['50%', '1rem', '1rem']],
  ['number-unit', 'points >= 16 ? "1rem" : points', ['12px', '1rem', '1rem']],
  ['percent', 'points >= 16 ? "1rem" : `${points}%`', ['12%', '1rem', '1rem']],
  ['pixels', 'points >= 16 ? "50%" : `${points}px`', ['12px', '50%', '50%']],
  ['rem', 'points >= 16 ? `${points}rem` : "4px"', ['4px', '20rem', '16rem']],
  ['templates', 'points >= 16 ? `${points}%` : `${points}px`', ['12px', '20%', '16%']],
];

function sample(uses) {
  const texts = lengths.map(([id, value]) => `      text "Sample" padding-left=(${value}) testId="${id}"`).join('\n');
  return `component App:
  state size = 12
  action grow:
    size = 20
  view:
    column width=400:
      button "Grow" press=grow
${uses.map(points => `      Sample(points=${points})`).join('\n')}

component Sample(points: number):
  view:
    column:
${texts}
`;
}

// `#` stands for the number: a prop of a shared body, or written out.
const styles = [
  ['perspective', '#'],
  ['border-top-width', '#', 'border-top-style="solid"'],
  ['letter-spacing', '`#px`'],
  ['z-index', '#', 'position="relative"'],
  ['line-height', '`#ch`'],
  ['line-height', '`#%`'],
  ['padding-top', '`calc(#rem + 1px)`'],
  ['padding-top', '`calc(#vw + 1px)`'],
  ['padding-top', '`calc(#ch + 1px)`'],
];

function numbers() {
  const texts = (kind, number) => styles.map(([name, value, rest = '']) => {
    const written = value.startsWith('`') ? value.replace('#', `\${${number}}`) : number;
    return `      text "Sample" ${name}=${written} ${rest} testId="${kind}"`;
  }).join('\n');
  return `component App:
  state points = 12
  action zero:
    points = 0
  action invalid:
    points = -0.5
  view:
    column width=400:
      button "Zero" press=zero
      button "Invalid" press=invalid
      Sample(points=points, kind="live")
      Sample(points=12, kind="other")
${texts('twelve', '12')}
${texts('zero', '0')}

component Sample(points: number, kind: string):
  view:
    column:
${texts('live', 'points').replaceAll('testId="live"', 'testId=kind')}
`;
}

// The attribute, the property that it sets, what else the text needs, and the numbers that follow 1:
// a valid one, one that the literal refuses, and a later valid one.
const changing = [
  ['opacity', 'opacity', '', '0.5', '1 / 0', '0.25'],
  ['letter-spacing', 'letterSpacing', '', '-2', '1 / 0', '3'],
  ['border-top-width', 'borderTopWidth', 'border-top-style="solid"', '4', '-1', '6'],
  ['z-index', 'zIndex', 'position="relative"', '-4', '2.5', '7'],
  ['font-weight', 'fontWeight', '', '700', '0', '300'],
  ['padding-top', 'paddingTop', '', '5', '-1', '9'],
  ['margin-left', 'marginLeft', '', '-5', '1 / 0', '8'],
  ['scroll-margin-top', 'scrollMarginTop', '', '-5', '1 / 0', '8'],
  ['column-count', 'columnCount', '', '3', '0', '2'],
  ['line-clamp', 'webkitLineClamp', '', '3', '-1', '2'],
  ['-webkit-text-stroke-width', 'webkitTextStrokeWidth', '', '4', '-1', '6'],
  ['height', 'height', '', '40', '-1', '60'],
  ['scale', 'scale', '', '0.5', '1 / 0', '2'],
];

// Where the same line stands: in the view, in a part that opens later, or in a component.
const places = {
  page: { text: (i, line) => `        ${line(`n${i}`)}` },
  closed: { open: false, text: (i, line) => `        ${line(`n${i}`)}` },
  reply: {
    open: false,
    source: 'source load() -> number[]:\n  url "https://rows.example/"\n\n',
    state: '  resource rows = load() as shape number[] else empty()\n',
    text: (i, line) => `        ${line(`n${i}`)}`,
  },
  // Beside a list, a page of this size shares its repeated literals.
  rows: {
    text: (i, line) => `        ${line(`n${i}`)}
        ${line(`n${i}`).replace('style-', 'copy-')}
        for row in [1, 2] key=row:
          ${line(`n${i}`)}`,
  },
  // A page with a gesture writes some styles through the helper of its motion.
  gesture: {
    state: '  state far = 0\n  action moved(dx: number, dy: number):\n    far = far + dx\n',
    text: (i, line) => `        column pan=moved:\n          ${line(`n${i}`)}`,
  },
  once: { uses: ['n'] },
  shared: { uses: ['n', '1'] },
};

function changes({ open = true, source = '', state = '', text, uses = [] }) {
  const line = i => number => `text "Sample" ${changing[i][0]}=${number} ${changing[i][2]} testId="style-${i}"`;
  const each = print => changing.map(print).join('\n');
  return `${source}component App:
  state open = ${open}
${state}${each((_, i) => `  state n${i} = 1`)}
  action show:
    open = true
${each(([, , , valid, invalid, later], i) => [['Valid', valid], ['Invalid', invalid], ['Later', later]]
    .map(([name, n]) => `  action set${name}${i}:\n    n${i} = ${n}`).join('\n'))}
  view:
    column:
      button "Show" press=show
${source && '      text `${rows.length} rows`\n'}${each((_, i) => ['Valid', 'Invalid', 'Later']
    .map(name => `      button "${name} ${i}" press=set${name}${i}`).join('\n'))}
      if open:
${each((_, i) => `        text \`\${n${i}}\` testId="number-${i}"\n` +
    (text?.(i, line(i)) ?? uses.map(use => `        Sample${i}(points=${use === 'n' ? use + i : use})`).join('\n')))}
${uses.length ? each((_, i) => `\ncomponent Sample${i}(points: number):\n  view:\n    ${line(i)('points')}`) : ''}
`;
}

for (const dev of [false, true]) {
  test(`a style takes a changing number wherever the line stands (dev=${dev})`, async () => {
    await Promise.all(Object.entries(places).map(([place, options]) =>
      visit(`changes-${place}`, changes(options), dev, async page => {
        if (options.open === false) await page.getByRole('button', { name: 'Show', exact: true }).click();
        const seen = await page.evaluate(properties => properties.map((property, i) => {
          const read = () => [
            document.querySelector(`[data-testid="number-${i}"]`).textContent,
            getComputedStyle(document.querySelector(`[data-testid="style-${i}"]`))[property],
          ];
          const buttons = [...document.querySelectorAll('button')];
          return [read(), ...['Valid', 'Invalid', 'Later'].map(name => {
            buttons.find(button => button.textContent === `${name} ${i}`).click();
            return read();
          })];
        }), changing.map(([, property]) => property));
        expect(seen, place).toEqual(changing.map(([style, , , valid, , later]) => {
          const unit = /opacity|index|weight|count|clamp|scale/.test(style) ? '' : 'px';
          return ['1', valid, valid, later].map(n => [n, n + unit]);
        }));
      })));
  });

  test(`a pressed button takes a changing opacity and scale (dev=${dev})`, async () => {
    const key = (name, fade, grow) => `button "${name}" appearance="none" width=80 height=40 transition="none" press=next:
        :active:
          opacity=${fade}
          scale=${grow}`;
    const source = `component App:
  state n = 2
  state shown = false
  action next:
    n = n + 2
  state size = 0.9
  action shrink:
    size = size - 0.9
  action show:
    shown = true
  view:
    column:
      button "Shrink" press=shrink
      ${key('Small', '(1 / n)', 'size')}
      ${key('View', '(1 / n)', '(1 + n / 10)')}
      button "Show" press=show
      if shown:
        ${key('Late', '(1 / n)', '(1 + n / 10)').replaceAll('\n', '\n  ')}
      Once(fade=(1 / n), grow=(1 + n / 10))
      Twice(name="First", fade=(1 / n), grow=(1 + n / 10))
      Twice(name="Second", fade=(2 / n), grow=(1 + n / 5))
      for row in [1, 2] key=row:
        ${key('Row', '(row / n)', '(1 + row * n / 10)').replace('"Row"', '`Row ${row}`').replaceAll('\n', '\n  ')}
      ${key('Choice', '(n > 2 ? 0.25 : 0.5)', '(n > 2 ? 1.5 : 1 + n / 10)')}

component Once(fade: number, grow: number):
  state taps = 0
  action next:
    taps = taps + 1
  view:
    column:
      ${key('Once', 'fade', 'grow')}

component Twice(name: string, fade: number, grow: number):
  state taps = 0
  action next:
    taps = taps + 1
  view:
    column:
      ${key('Twice', 'fade', 'grow').replace('"Twice"', 'name')}
`;
    await visit('pressed', source, dev, async page => {
      const look = button => button.evaluate(el => {
        const { opacity, scale } = getComputedStyle(el);
        return [opacity, scale].map(value => value === 'none' ? 1 : Number(value));
      });
      const press = async (name, n, [opacity, scale]) => {
        const button = page.getByRole('button', { name, exact: true });
        expect(await look(button), `${name} at rest`).toEqual([1, 1]);
        const box = await button.boundingBox();
        await page.mouse.move(box.x + 20, box.y + 20);
        await page.mouse.down();
        const held = await look(button);
        // A lift elsewhere is no click, so the number stays.
        await page.mouse.move(700, 500);
        await page.mouse.up();
        expect(held[0], `${name}, n=${n}`).toBeCloseTo(opacity, 4);
        expect(held[1], `${name}, n=${n}`).toBeCloseTo(scale, 4);
      };
      // The first markup already has the number.
      await press('View', 2, [0.5, 1.2]);
      await page.getByRole('button', { name: 'Show' }).click();
      for (const n of [2, 4]) {
        for (const name of ['View', 'Late', 'Once', 'First', 'Row 1']) await press(name, n, [1 / n, 1 + n / 10]);
        for (const name of ['Second', 'Row 2']) await press(name, n, [2 / n, 1 + n / 5]);
        await press('Choice', n, n > 2 ? [0.25, 1.5] : [0.5, 1.2]);
        await page.getByRole('button', { name: 'View', exact: true }).click();
      }
      // A literal scale of 0 or less is refused, so such a number changes nothing.
      for (let i = 0; i < 2; i++) {
        await press('Small', `size ${i}`, [1 / 6, 0.9]);
        await page.getByRole('button', { name: 'Shrink' }).click();
      }
      await press('Small', 'size below 0', [1 / 6, 0.9]);
    });
  });

  test(`a shared body gives each number the style of its literal in Chrome (dev=${dev})`, async () => {
    await visit('numbers', numbers(), dev, async page => {
      const read = kind => page.evaluate(([kind, names]) => [...document.querySelectorAll(`[data-testid="${kind}"]`)]
        .map((node, i) => getComputedStyle(node).getPropertyValue(names[i])), [kind, styles.map(([name]) => name)]);
      expect(await read('live')).toHaveLength(styles.length);
      expect(await read('live')).toEqual(await read('twelve'));
      await page.getByText('Zero').click();
      const zero = await read('live');
      expect(zero).toEqual(await read('zero'));
      expect(zero[0]).toBe('none');
      await page.getByText('Invalid').click();
      expect(await read('live')).toEqual(zero);
      expect(await read('other')).toEqual(await read('twelve'));
    });
  });

  test(`a component used twice keeps the lengths it has when used once (dev=${dev})`, async () => {
    for (const uses of [['size'], ['size', 16]]) {
      await visit(`sample-${uses.length}`, sample(uses), dev, async page => {
        const check = async state => {
          const actual = await page.evaluate(ids => ids.map(id =>
            [...document.querySelectorAll(`[data-testid="${id}"]`)]
              .map(node => [node.style.paddingLeft, getComputedStyle(node).paddingLeft])
          ), lengths.map(([id]) => id));
          const computed = value => parseFloat(value) * (value.endsWith('%') ? 4 : value.endsWith('rem') ? 16 : 1) + 'px';
          const points = [state, 2].slice(0, uses.length);
          expect(actual, `${uses.length} uses`).toEqual(lengths.map(([, , values]) => points.map(i => [values[i], computed(values[i])])));
        };
        await check(0);
        await page.getByText('Grow').click();
        await check(1);
      });
    }
  }, 60000);

  test(`a numeric slot in each length unit matches its literal in Chrome (dev=${dev})`, async () => {
    await visit('units', source(), dev, async page => {
      const widths = kind => page.locator(`[data-testid^="${kind}-"]`).evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().width));
      const initial = await widths('literal');
      expect(initial).toHaveLength(units.length);
      expect(await widths('slot')).toEqual(initial);
      await page.getByText('Grow').click();
      const grown = await widths('literal');
      expect(grown).toHaveLength(units.length);
      expect(grown.every((width, i) => width > initial[i])).toBe(true);
      expect(await widths('slot')).toEqual(grown);
      for (const action of ['Invalid', 'Overflow']) {
        await page.getByText(action).click();
        expect(await widths('slot'), action).toEqual(grown);
      }
      console.info(JSON.stringify({ dev, units, initial, grown }));
    });
  });

  test(`numeric styles bind line height, aspect ratio, transform origin and SVG geometry (dev=${dev})`, async () => {
    const rows = readFileSync(join(import.meta.dir, 'numeric-rows.contract.in'), 'utf8');
    await visit('rows', rows, dev, async page => {
      const check = async n => {
        const actual = await page.evaluate(() => {
          const node = id => document.querySelector('[data-testid=' + id + ']');
          const css = id => getComputedStyle(node(id));
          return {
            lines: [css('unitless').lineHeight, css('pixels').lineHeight],
            heights: ['single', 'mixed', 'ratio'].map(id => node(id).getBoundingClientRect().height),
            origins: ['mixed', 'origin'].map(id => css(id).transformOrigin),
            edges: ['paddingInlineStart', 'paddingInlineEnd', 'marginInlineStart', 'marginInlineEnd',
              'insetInlineStart'].map(p => css('edges')[p]),
            trailing: css('trailing').insetInlineEnd,
            circle: ['cx', 'cy', 'r'].map(p => css('circle')[p]),
            rect: ['x', 'y', 'rx', 'ry'].map(p => css('rect')[p]),
          };
        });
        const px = v => v + 'px';
        expect(actual).toEqual({
          lines: [px(n * 10), px(n)],
          heights: [60 / n, 60 / n, 60 * (n + 1) / n],
          origins: [px(n) + ' 1px', px(-n) + ' ' + px(n)],
          edges: [n + 1, n + 1, -n, -n, -n].map(px),
          trailing: px(-n),
          circle: [-n, 1 - n, n].map(px),
          rect: [-n, 1 - n, n, n + 1].map(px),
        });
      };
      const press = name => page.getByRole('button', { name, exact: true }).click();
      await check(2);
      await press('More');
      await check(3);
      for (const name of ['Overflow', 'Line', 'Pixels', 'Width', 'Height', 'Radius', 'Horizontal', 'Vertical']) {
        await press(name);
        await check(3);
      }
      await press('More');
      await check(4);
      if (dev) {
        const insets = await page.evaluate(() => {
          const host = [...document.querySelectorAll('*')].find(node => node.sessionHost).sessionHost;
          return ['padding_inline_start', 'padding_inline_end', 'margin_inline_start', 'margin_inline_end']
            .map(property => host.style('edges', property));
        });
        expect(insets).toEqual(['5px', '5px', '-4px', '-4px']);
      }
      const inverse = page.getByTestId('inverse');
      const height = () => inverse.evaluate(node => node.getBoundingClientRect().height);
      expect(await height()).toBe(48);
      await press('Zero');
      expect(await height()).toBe(0);
    });
  });
}
