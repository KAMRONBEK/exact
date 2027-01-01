// A component that draws its `children` in a virtualized list, against a copy of it for each call.
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {documentFor} from './routes-publication.mjs';
import {press, publishedPages} from './support/published-pages.mjs';

const {newPage, publish} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

const indent = (text, by) => text.replaceAll('\n', '\n' + ' '.repeat(by));
const labels = `for i in range(count) key=i:
  button \`Label \${i}\` press=pick(i) height=30 appearance="none"`;
const sections = `for group in groups key=group.id:
  column:
    text group.id position="sticky" top=0 height=24
    for line in range(group.lines) key=line:
      button \`\${group.id} line \${line}\` press=pick(line) height=20 appearance="none"`;
const notes = `for i in range(count) key=\`n\${i}\`:
  column min-height=40 padding-bottom=(i % 3 * 10):
    Note(name=\`Note \${i}\`)`;
const page = size => `type Group = { id: string, lines: number }
routes nav:
  home "/"
  other "/other"
component App:
  state count = 200
  state picked = -1
  state groups = range(40).map(i => Group(id=\`Group \${i}\`, lines=3 + i % 4))
  action pick(i: number):
    picked = i
  action add:
    count = count + 5
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\`:
            link "Other" href="/other"
            button "Add" press=add
            text \`Picked \${picked}\`
            Feed(id="labels"):
              ${indent(labels, 14)}
            Feed(id="sections"):
              ${indent(sections, 14)}
            Feed(id="notes"):
              ${indent(notes, 14)}
            Feed(id="more"):
              for i in range(count) key=i:
                Counter(name=\`Count \${i}\`)
        if e.name == "other":
          column navigationKey=\`\${e.id}\`:
            text "Other page"
component Note(name: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button \`\${name} \${taps}\` press=tap height=30 appearance="none"
component Counter(name: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button \`\${name} \${taps}\` press=tap height=30 appearance="none"
component Feed(id: string):
  slot
  state opened = 0
  action open:
    opened = opened + 1
  view:
    column height=180:
      button \`Open \${id} \${opened}\` press=open
      list testId=id ${size} listStyle="none" virtualized=true estimated-item-height=40:
        children
`;
const apart = source => {
  const [page, feed] = source.split('component Feed(');
  let calls = 0;
  return page.replace(/Feed\(/g, () => `Feed${calls++}(`)
    + Array.from({length: calls}, (_, i) => `component Feed${i}(${feed}`).join('');
};

// Everything that a reader can tell about the lists, with positions from the top of each list.
const reading = page => page.evaluate(() => [
  [...document.querySelectorAll('button, p')].filter(node => !node.closest('[data-testid]')).map(node => node.textContent),
  document.activeElement?.textContent,
  ...['labels', 'sections', 'notes', 'more'].map(id => {
    const list = document.querySelector(`[data-testid=${id}]`), {top} = list.getBoundingClientRect();
    const place = node => Math.round((node.getBoundingClientRect().top - top) * 10) / 10;
    return {
      id, scroll: [list.scrollTop, list.scrollHeight, list.clientHeight], role: list.getAttribute('role'),
      rows: [...list.querySelectorAll('[aria-posinset]')].map(row => [
        row.getAttribute('aria-posinset'), row.getAttribute('aria-setsize'), place(row),
        [...row.querySelectorAll('*')].filter(node => !node.children.length).map(node => [node.textContent, place(node)])]),
    };
  }),
]);
const settle = page => page.evaluate(async () => {
  for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
});
const scroll = (id, top) => page => page.evaluate(([id, top]) => {
  document.querySelector(`[data-testid=${id}]`).scrollTo({top, behavior: 'instant'});
}, [id, top]);
const focus = name => page => page.getByRole('button', {name, exact: true}).evaluate(node => node.focus({preventScroll: true}));
const steps = [
  ['the first rows', () => {}],
  ['a label', page => press(page, 'Label 1')],
  ['labels in the middle', scroll('labels', 3000)],
  ['a focused label', focus('Label 101')],
  ['Enter', page => page.keyboard.press('Enter')],
  ['the focused label out of view', scroll('labels', 5500)],
  ['a sticky head', scroll('sections', 130)],
  ['another sticky head', scroll('sections', 1700)],
  ['a note', page => page.getByTestId('notes').getByText('Note 1 0', {exact: true}).click()],
  ['notes in the middle', scroll('notes', 2500)],
  ['the first notes again', scroll('notes', 0)],
  ['a body\'s own state', page => press(page, 'Open notes 0')],
  ['more rows', page => press(page, 'Add')],
  ['a stateful row', page => press(page, 'Count 1 0')],
  ['the last rows', scroll('more', 1e6)],
  ['the counter again', scroll('more', 0)],
  ['a second press', page => press(page, 'Count 1 1')],
  ['another page', async page => {
    await page.getByRole('link', {name: 'Other'}).click();
    await page.getByText('Other page').waitFor();
    await page.goBack();
    await page.waitForFunction(() => document.querySelector('[data-testid=more] [aria-posinset]') && !document.querySelector('[inert]'));
  }],
];

for (const [height, size] of [['its own height', 'height=150'], ['the height its parent leaves', 'flex=1 min-height=0']])
for (const mode of ['release', 'development']) test(`${mode}: calls of one windowed list with ${height} act as their copies`, async () => {
  const shared = page(size);
  const sites = [['shared', shared], ['copied', apart(shared)]].map(([name, source]) =>
    publish(`window-${name}-${size.length}`, source, ...(mode === 'development' ? ['--dev'] : [])).site);
  const [one, own] = sites.map(site => readFileSync(join(site, 'index.html'), 'utf8'));
  if (mode === 'release') expect(one.length).toBeLessThan(own.length);
  const seen = [];
  for (const site of sites) {
    const table = JSON.parse(readFileSync(join(site, 'routes.json'), 'utf8'));
    const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
      const {pathname, search} = new URL(request.url);
      return new Response(Bun.file(join(site, /\.\w+$/.test(pathname) ? pathname : documentFor(table, pathname + search).document)));
    }});
    const page = await newPage({viewport: {width: 500, height: 900}}), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    try {
      await page.goto(server.url.href);
      const readings = [];
      for (const [name, step] of steps) {
        await step(page);
        await settle(page);
        readings.push([name, await reading(page)]);
      }
      expect(errors).toEqual([]);
      seen.push(readings);
    } finally {
      await page.close();
      server.stop(true);
    }
  }
  for (const [i, [name, shown]] of seen[0].entries()) {
    expect(shown, name).toEqual(seen[1][i][1]);
    // Every list holds the rows near its port only.
    for (const list of shown.slice(2)) {
      expect(list.rows.length, `${name} ${list.id}`).toBeGreaterThan(2);
      expect(list.rows.length, `${name} ${list.id}`).toBeLessThan(40);
    }
  }
}, 120000);
