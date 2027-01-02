// Wrappers that draw stateful children in both arms of an `if`, against the same page written out.
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {press, publishedPages} from './support/published-pages.mjs';

const {publish, published, newPage} = publishedPages('chromium');

const DEPTH = 4;
const indent = (text, by) => text.split('\n').map(line => ' '.repeat(by) + line).join('\n');
const leaf = name => `Tally(name="${name}"):
  text \`root \${count}\``;
const rows = `for x in names key=x:
  Tally(name=x)`;
// Every other wrapper draws its children twice in one arm.
const arms = (i, children) => `if mode${i % 2} == 0:
  column padding=4 --gap="2px" font-size=14:
${indent(children, 4)}
else:
  column padding=${5 + i} --gap="${3 + i}px" font-size=18:
${i % 2 ? indent(`row:\n${indent(children, 2)}`, 4) + '\n' : ''}${indent(children, 4)}`;
const wrapped = (i, shared) => {
  if (i === DEPTH) return `${leaf('deep')}\n${rows}`;
  const inner = wrapped(i + 1, shared) + (i === 2 ? `\n${leaf('middle')}` : '');
  return shared ? `Wrap${i}(mode${i % 2}=mode${i % 2}):\n${indent(inner, 2)}` : arms(i, inner);
};
const tally = `component Tally(name: string):
  slot
  state n = 1
  action up:
    n = n * 2
  view:
    column:
      button \`\${name} \${n}\` press=up
      Pick(n=n)
      children
component Pick(n: number):
  view:
    if n == 1:
      Leaf(n=n)
    else:
      Leaf(n=n + 1)
component Leaf(n: number):
  view:
    text \`leaf \${n}\` width="6em"`;
const source = shared => `component App:
  state mode0 = 0
  state mode1 = 0
  state count = 0
  state names = ["x", "y"]
  action first:
    mode0 = 1 - mode0
  action second:
    mode1 = 1 - mode1
  action add:
    count = count + 1
  action turn:
    names = names.length == 2 ? ["y", "z", "x"] : ["x", "y"]
  view:
    column:
      button "First" press=first
      button "Second" press=second
      button "Add" press=add
      button "Turn" press=turn
${indent(wrapped(0, shared), 6)}
${shared ? Array.from({length: DEPTH}, (_, i) => `component Wrap${i}(mode${i % 2}: number):
  slot
  view:
${indent(arms(i, 'children'), 4)}
`).join('') : ''}${tally}
`;

// What a reader can tell about the page, which elements are new since the last reading, and in
// development the keys of the rows around each button.
const reading = page => page.evaluate(async () => {
  for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
  const nodes = [...document.querySelectorAll('button, p')].map(node => {
    const {x, y, width, height} = node.getBoundingClientRect(), old = node.seen;
    node.seen = true;
    return [node.textContent, x, y, width, height, old === true];
  });
  const sites = new Set(Array.from(document.querySelectorAll('button[data-site]'), node => +node.dataset.site));
  const rows = document.body.sessionHost?.mounted([...sites]).map(node => node.keys);
  return [document.activeElement?.textContent, nodes, rows];
});
const nth = (name, at) => page => page.getByRole('button', {name}).nth(at).click();
const steps = [
  ['opening', () => {}],
  ['a deep tally', nth(/^deep/, 0)],
  ['the same again', nth(/^deep/, 0)],
  ['a row', nth(/^y/, 0)],
  ['the middle', nth(/^middle/, 0)],
  ['the root state', page => press(page, 'Add')],
  ['rows in another order', page => press(page, 'Turn')],
  ['a focused tally', page => page.getByRole('button', {name: /^deep/}).first().focus()],
  ['the other arm under focus', page => page.getByRole('button', {name: 'First'}).evaluate(node => node.click())],
  ['a tally there', nth(/^deep/, 0)],
  ['two places', page => press(page, 'Second')],
  ['the first place', nth(/^deep/, 0)],
  ['the last place', nth(/^deep/, -1)],
  ['the last row', nth(/^x/, -1)],
  ['the first rows', page => press(page, 'Turn')],
  ['one place', page => press(page, 'Second')],
  ['the first arm', page => press(page, 'First')],
  ['the root state again', page => press(page, 'Add')],
];

// Publishes the page with wrappers and the page written out, and compares them after each step.
async function compared(name, source, steps, mode) {
  const sites = [true, false].map(shared =>
    publish(name + (shared ? '-shared' : '-copied'), source(shared), ...(mode === 'development' ? ['--dev'] : [])).site);
  const seen = [];
  for (const site of sites) {
    const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
      const {pathname} = new URL(request.url);
      return new Response(Bun.file(join(site, pathname === '/' ? 'index.html' : pathname)));
    }});
    const page = await newPage({viewport: {width: 900, height: 1200}}), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    try {
      await page.goto(server.url.href);
      const readings = [];
      for (const [name, step] of steps) {
        await step(page);
        readings.push([name, await reading(page)]);
      }
      expect(errors).toEqual([]);
      seen.push(readings);
    } finally {
      await page.close();
      server.stop(true);
    }
  }
  for (const [i, [step, shown]] of seen[0].entries()) expect(shown, step).toEqual(seen[1][i][1]);
  return {last: seen[0].at(-1)[1][1], bytes: sites.map(site => readFileSync(join(site, 'index.html')).length)};
}

// Places in a loop, and places that one wrapper reaches itself and through another.
const around = children => `column:
  for i in [1, 2] key=i:
    row:
${indent(children, 6)}
  if mode == 1:
${indent(children, 4)}`;
const twice = children => `column:
  row:
${indent(children, 4)}
  column:
${indent(children, 4)}`;
const call = (name, children) => `${name}(mode=mode):\n${indent(children, 2)}`;
const wrapper = (name, body) => `component ${name}(mode: number):
  slot
  view:
${indent(body('children', true), 4)}
`;
const through = (children, shared) => `column:
${indent(shared ? call('Twice', children) : twice(children), 2)}
  if mode == 1:
${indent(children, 4)}`;
// With this child the release page needs no binding cache.
const small = `component Count:
  state n = 0
  action up:
    n = n + 1
  view:
    button \`c \${n}\` press=up`;
const counts = `Tally(name="c")
for x in ["x", "y"] key=x:
  Tally(name=x)`;
const places = (name, body, children = counts, child = tally, helper = '') => shared => `component App:
  state mode = 0
  action turn:
    mode = 1 - mode
  view:
    column:
      button "Turn" press=turn
${indent(shared ? call(name, children) : body(children, false), 6)}
${shared ? wrapper(name, body) + helper : ''}${child}
`;
const shapes = {
  loop: places('Around', around),
  forwarded: places('Through', through, counts, tally, wrapper('Twice', twice)),
  small: places('Twice', twice, 'Count()', small),
};
const counted = [
  ['opening', () => {}],
  ['the first place', nth(/^c/, 0)],
  ['the last place', nth(/^c/, -1)],
  ['the other mode', page => press(page, 'Turn')],
  ['the second place', nth(/^c/, 1)],
  ['the last place there', nth(/^c/, -1)],
  ['the first mode', page => press(page, 'Turn')],
  ['the other mode again', page => press(page, 'Turn')],
];
const inRows = [['a row', nth(/^y/, 0)], ['the last row', nth(/^y/, -1)]];

for (const mode of ['release', 'development']) {
  test(`${mode}: stateful children in both arms act as their copies`, async () => {
    const {last, bytes} = await compared('arms', source, steps, mode);
    if (mode === 'release') expect(bytes[0]).toBeLessThan(bytes[1] / 2);
    // The arm that comes back starts again.
    expect(last.filter(([text]) => /^deep/.test(text))[0][0]).toBe('deep 1');
  }, 120000);
  for (const [name, source] of Object.entries(shapes)) test(`${mode}: each place keeps its own state, ${name}`, () =>
    compared(name, source, name === 'small' ? counted : [...counted, ...inRows], mode), 120000);
}

// A snap event reports the row of the outlet, even when the row contains only the fill.
published('a snapped child reports the row where the wrapper drew it', 'snap-fill', `component App:
  state heard = ""
  action settled(e: SnapEvent):
    heard = e.snapTargetInline?.key ?? "none"
  view:
    column:
      text heard testId="heard"
      scroll testId="shelf" width=240 height=80 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=settled:
        column:
          Shelf(mode=heard):
            column width=144 height=60 flex-shrink=0 scroll-snap-align="center":
              Tally(name="c")
component Shelf(mode: string):
  slot
  view:
    row gap=12:
      for name in ["A", "B", "C"] key=name:
        children
      if mode == "extra":
        children
${tally}
`, '/', async page => {
  await nth(/^c/, 0)(page);
  await page.getByTestId('shelf').evaluate(node => node.scrollTo(100, 0));
  await page.getByText('B', {exact: true}).waitFor();
});
