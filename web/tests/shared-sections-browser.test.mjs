// A component with a grouped list around its `children` or its own sections, against a copy of it
// for each call.
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {press, publishedPages} from './support/published-pages.mjs';

const {newPage, publish} = publishedPages(process.env.EXACT_SECTIONS_BROWSER ?? 'chromium');

const meals = (id, days) => `            Feed(id="${id}"):
              for day in range(${days}) key=day:
                section:
                  header:
                    text \`${id} day \${day}\`
                  for meal in meals key=meal:
                    row:
                      text meal
                      text \`\${day}\` color="-exact-secondary-label"
                  button press=pick(\`${id} \${day}\`):
                    text \`Pick ${id} \${day}\`
                  footer:
                    text "Every day"
`;
const optional = (id, days) => `            Feed(id="${id}"):
              for day in range(${days}) key=day:
                section:
                  header:
                    if open:
                      text \`${id} day \${day}\`
                  link "Calendar" href="https://example.com/"
                  text \`Last \${day}\` color="red"
`;
const component = (id, days) => `            Feed(id="${id}"):
              for day in range(${days}) key=day:
                Day(name="${id}", day=day, meals=meals)
`;
// A shared component that supplies the sections.
const groups = ['first', 'second'].map(id => `            Group(id="${id}")\n`).join('');
// It stands only in a page that calls it, as the web compares the sections of every call in an app.
const group = `component Group(id: string):
  state turns = 0
  action turn:
    turns = turns + 1
  view:
    column:
      button \`Turn \${id}\` press=turn
      Feed(id=id):
        for day in range(2) key=day:
          section:
            header:
              text \`\${id} \${day} \${turns}\`
            row:
              text id
              text \`\${turns}\`
`;
const page = (style, calls, size = '') => `component App:
  state meals = ["Breakfast", "Lunch", "Dinner"]
  state open = true
  state picked = ""
  action flip:
    open = !open
  action drop:
    meals = meals.slice(1)
  action pick(id: string):
    picked = id
  view:
    column width=400:
      text \`Picked \${picked}\` testId="picked"
      row:
        button "Flip" press=flip
        button "Drop" press=drop
      column gap=8:
${calls.replaceAll(/^    /gm, '')}component Feed(id: string):
  slot
  state opened = 0
  action tap:
    opened = opened + 1
  view:
    column:
      button \`Open \${id} \${opened}\` press=tap
      list testId=id height=300 listStyle="${style}" ${size}:
        children
component Day(name: string, day: number, meals: string[]):
  state seen = 0
  action look:
    seen = seen + 1
  view:
    section:
      header:
        text \`\${name} \${day}\`
      for meal in meals key=meal:
        text meal
      button press=look:
        text \`Seen \${name} \${day} \${seen}\`
      footer:
        text "Every day"
${calls.includes('Group(') ? group : ''}`;
// The list stands in a route, which takes its background from it.
const form = style => `routes nav:
  home "/"
component App:
  state picked = ""
  state items = ["Alpha", "Beta", "Gamma"]
  action pick(name: string):
    picked = name
    items = items.slice(1)
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow width=400:
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\` height=1200:
          text \`Picked \${picked}\` testId="picked"
          Feed(name="one", items=items, pick=pick)
          Feed(name="", items=items, pick=pick)
          Feed(name=picked, items=items, pick=pick)
component Feed(name: string, items: string[], pick: action(string)):
  state open = false
  action flip:
    open = !open
  view:
    list height=330 listStyle="${style}":
      section:
        header:
          text name
        button press=flip:
          text \`More \${name}\`
        row:
          text "Name"
          text name color="-exact-secondary-label"
        if open:
          row:
            text "Open" color="red"
            text \`\${items.length}\`
        link "Calendar" href="https://example.com/"
        footer:
          text \`About \${name}\`
      section:
        for item in items key=item:
          column:
            text item
            text name font-size=13
        button press=pick(name):
          text \`Pick \${name}\`
component Day(name: string):
  view:
    text name
`;
const formSteps = [
  ['the first sections', () => {}],
  ['a row that opens', page => press(page, 'More one')],
  ['a focused row', page => page.keyboard.press('Tab')],
  ['a pressed row', page => press(page, 'Pick one')],
  ['a computed name', page => press(page, 'Pick')],
  ['the row closes', page => press(page, 'More one')],
];
const apart = source => {
  const [page, rest] = source.split('component Feed('), [feed, day] = rest.split('component Day(');
  let calls = 0;
  const own = text => text.replace(/Feed\(/g, () => `Feed${calls++}(`), other = `component Day(${own(day)}`;
  return own(page) + Array.from({length: calls}, (_, i) => `component Feed${i}(${feed}`).join('') + other;
};

// Every element of the lists with its role, name, box and paint, separators included.
const reading = page => page.evaluate(() => [
  document.querySelector('[data-testid=picked]').textContent,
  document.activeElement === document.body ? null : document.activeElement?.textContent,
  [...document.querySelectorAll('body, main, [data-nav], body > *')].map(node => getComputedStyle(node).backgroundColor).join(),
  ...[...document.querySelectorAll('[data-exact-list-style], [data-testid^=plain]')].map(list => {
    const paint = (node, part) => {
      const style = getComputedStyle(node, part);
      return ['content', 'color', 'backgroundColor', 'borderTopWidth', 'borderBottomWidth', 'borderRadius', 'boxShadow',
        'insetInlineStart', 'insetInlineEnd', 'height', 'position', 'visibility', 'fontSize', 'fontWeight', 'cursor'].map(name => style[name]).join();
    };
    const named = node => (node.getAttribute('aria-labelledby') ?? '').split(' ').filter(Boolean)
      .map(id => [document.querySelectorAll(`[id="${id}"]`).length, document.getElementById(id)?.textContent]);
    return [list.dataset.testid, list.scrollTop, list.scrollHeight, [list, ...list.querySelectorAll('*')].map(node => {
      const {left, top, width, height} = node.getBoundingClientRect(), own = list.getBoundingClientRect();
      return [node.tagName, node.getAttribute('role'), node.getAttribute('aria-posinset'), node.getAttribute('aria-setsize'), named(node),
        node.children.length ? '' : node.textContent, [left, top - own.top, width, height].map(n => Math.round(n * 10) / 10),
        paint(node), paint(node, '::before'), paint(node, '::after')];
    })];
  }),
]);
const settle = page => page.evaluate(async () => {
  for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
});
const scroll = (id, top) => page => page.evaluate(([id, top]) => {
  document.querySelector(`[data-testid=${id}]`).scrollTo({top, behavior: 'instant'});
}, [id, top]);
const steps = [
  ['the first sections', () => {}],
  ['a row', page => press(page, 'Pick meals 1')],
  ['a focused row', page => page.keyboard.press('Tab')],
  ['a hidden header', page => press(page, 'Flip')],
  ['fewer rows', page => press(page, 'Drop')],
  ['the header again', page => press(page, 'Flip')],
  ['the body\'s own state', page => press(page, 'Open meals 0')],
  ['the middle', scroll('meals', 900)],
  ['the middle of the others', scroll('more', 700)],
];
steps.push(['a shared caller', page => press(page, 'Turn second')]);
const windowSteps = [...steps.slice(0, -1),
  ['a stateful section', page => press(page, 'Seen days 0 0')],
  ['its last', scroll('days', 1e6)],
  ['its first', scroll('days', 0)],
];

async function compare(name, source, actions, shares = true) {
  for (const mode of [[], ['--dev']]) {
    const sites = [['shared', source], ['copied', apart(source)]]
      .map(([form, source]) => publish(`sections-${form}-${name}`, source, ...mode).site);
    const seen = [];
    for (const [i, site] of sites.entries()) {
      const html = readFileSync(join(site, 'index.html'), 'utf8');
      if (!mode.length && !i) expect(/function _c\d/.test(html)).toBe(shares);
      const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request => {
        const {pathname} = new URL(request.url);
        return new Response(Bun.file(join(site, /\.\w+$/.test(pathname) ? pathname : 'index.html')));
      }});
      const page = await newPage({viewport: {width: 500, height: 2600}}), errors = [];
      page.setDefaultTimeout(5000);
      page.on('pageerror', error => errors.push(error.message));
      try {
        await page.goto(server.url.href);
        const readings = [];
        for (const [name, step] of actions) {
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
    const [shared, copied] = seen;
    for (const [i, [name, shown]] of shared.entries()) {
      // One difference at a time, as a whole list is too long to read.
      for (const [j, list] of shown.entries()) if (Array.isArray(list)) {
        const own = copied[i][1][j];
        for (const [k, node] of list[3].entries()) expect(node, `${name}, ${list[0]}`).toEqual(own[3][k]);
      }
      expect(shown, name).toEqual(copied[i][1]);
    }
    for (const [name, [, , , ...lists]] of shared) for (const list of lists) for (const [tag, , , , named] of list[3])
      for (const [count] of named) expect(count, `${name}, ${tag} of ${list[0]}`).toBe(1);
    // A list of sections is read as such.
    if (!name.startsWith('none')) expect(shared[0][1][3][3].filter(node => node[1] === 'listitem').length).toBeGreaterThan(5);
  }
}

for (const style of ['inset-grouped', 'grouped', 'plain']) {
  test(`fixed sections of a ${style} list act as their copies`, () =>
    compare(style, page(style, meals('meals', 6) + optional('more', 8) + groups), steps), 120000);
}
for (const style of ['inset-grouped', 'plain', 'none']) {
  test(`windowed sections of a ${style} list act as their copies`, () =>
    compare(`${style}-window`, page(style, meals('meals', 30) + meals('more', 30) + component('days', 30), 'virtualized=true estimated-item-height=160'),
      windowSteps), 120000);
}
// Only one call chooses its headers. A shared window would measure both calls by the rule of one.
test('chosen headers beside fixed ones act as their copies', () =>
  compare('chosen', page('inset-grouped', meals('meals', 30) + optional('more', 30), 'virtualized=true estimated-item-height=160'),
    [...steps.slice(0, 6), ['a row with the header', page => press(page, 'Pick meals 1')], ...steps.slice(6, -1)], false), 120000);

for (const style of ['inset-grouped', 'grouped', 'plain']) {
  test(`a ${style} list with sections of its own in a route acts as its copies`, () =>
    compare(`${style}-own`, form(style), formSteps), 120000);
}

test('both windows that draw the same sections keep their group role', () => {
  const calls = meals('meals', 8) + meals('more', 8);
  const source = page('inset-grouped', calls, 'virtualized=true estimated-item-height=160')
    .replace(/      (list testId=id .*):\n        children/, `      if opened == 0:
        $1 scrollFollowEnd=true:
          children
      else:
        $1:
          children`);
  return compare('switch', source, [
    ['the first window', () => {}],
    ['the other window', page => press(page, 'Open meals 0')],
    ['a row in it', page => press(page, 'Pick meals 1')],
  ]);
}, 120000);

const redBlue = `      Feed():
        section:
          header:
            text "Red"
          text "Row"
      Feed():
        section:
          header:
            text "Blue"
          text "Row"
`;
const repeated = `      for name in ["Red", "Blue"] key=name:
        Feed():
          section:
            header:
              text name
            text "Row"
      Feed():
        section:
          header:
            text "Green"
          text "Row"
`;
const list = `      list height=200 listStyle="inset-grouped":
        children
`;
const stateless = `      Group(id="Red")
      Group(id="Blue")
component Group(id: string):
  view:
    column:
      Feed():
        for day in range(2) key=day:
          section:
            header:
              text \`\${id} \${day}\`
            text id
`;

// Each list of rows must name its own header, in the document and after the script mounts it.
async function labels(name, calls, copies, expected, route = false) {
  const button = `  state n = 0
  action inc:
    n = n + 1
  view:
    column:
      button \`Add \${n}\` press=inc
`;
  const stack = `routes nav:
  home "/"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigate=follow navigationKey=\`\${top(nav).id}\`:
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\` height=740:
`;
  for (const start of route ? [stack] : ['  view:\n    column:\n', button]) {
    const app = route ? stack + calls.replace(/^      Group/gm, '          Group') : 'component App:\n' + start + calls;
    const feed = '  slot\n  view:\n    column:\n' + list.repeat(copies);
    const shared = app + 'component Feed:\n' + feed;
    const separate = app.includes('component Group(')
      ? app.replace('Group(id="Blue")', 'Second(id="Blue")') + 'component Second(' + app.split('component Group(')[1]
      : app;
    const copied = separate.replace('Feed()', 'Other()') + 'component Feed:\n' + feed + 'component Other:\n' + feed;
    for (const source of [shared, copied]) {
      const site = publish(name, source).site;
      const html = readFileSync(join(site, 'index.html'), 'utf8');
      const page = await newPage(), errors = [];
      page.on('pageerror', error => errors.push(error.message));
      try {
        const read = markup => page.evaluate(html => {
          const doc = html ? new DOMParser().parseFromString(html, 'text/html') : document;
          return [...doc.querySelectorAll('[aria-labelledby]')].map(node => {
            const id = node.getAttribute('aria-labelledby');
            return [doc.querySelectorAll(`[id="${id}"]`).length, doc.getElementById(id)?.textContent];
          });
        }, markup);
        const names = expected.map(label => [1, label]);
        expect(await read(html)).toEqual(names);
        await page.route('https://app.test/**', request => {
          const path = new URL(request.request().url()).pathname;
          return request.fulfill({path: join(site, path === '/' ? 'index.html' : path)});
        });
        await page.goto('https://app.test/');
        if (start === button) {
          await press(page, 'Add 0');
          await page.getByRole('button', {name: 'Add 1', exact: true}).waitFor();
        }
        expect(await read()).toEqual(names);
        expect(errors).toEqual([]);
      } finally {
        await page.close();
      }
    }
  }
}
test('a repeated call names its own headers', async () => {
  for (const calls of [repeated, repeated.replace('header:', 'header id="title":')])
    await labels('repeated', calls, 1, ['Red', 'Blue', 'Green']);
}, 30000);
test('both lists that draw a fill name their own headers', () =>
  labels('twice', redBlue, 2, ['Red', 'Red', 'Blue', 'Blue']), 30000);
test('stateless callers keep distinct names for the same loop keys', async () => {
  for (const route of [false, true])
    await labels('stateless', stateless, 1, ['Red 0', 'Red 1', 'Blue 0', 'Blue 1'], route);
}, 30000);
