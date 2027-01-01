// A component that draws its `children` in a virtualized list, against a copy of it for each call.
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {documentFor} from './routes-publication.mjs';
import {press, prose, publishedPages, text} from './support/published-pages.mjs';

const {newPage, publish, published, holdScripts} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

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
            text \`Picked \${picked}\` testId="picked"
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
  [...document.querySelectorAll('button, p, [data-testid=picked]')]
    .filter(node => !node.closest('[data-testid]') || node.dataset.testid === 'picked').map(node => node.textContent),
  document.activeElement === document.body ? null : document.activeElement?.textContent,
  ...['labels', 'sections', 'notes', 'more'].map(id => {
    const list = document.querySelector(`[data-testid=${id}]`), {top} = list.getBoundingClientRect();
    const place = node => Math.round((node.getBoundingClientRect().top - top) * 10) / 10;
    const box = node => {
      const {left, width, height} = node.getBoundingClientRect(), style = getComputedStyle(node);
      return [left, place(node), width, height, style.color, style.backgroundColor];
    };
    return {
      // Separate intersection observers can report in either order in the same frame.
      events: document.querySelector('[data-testid=seen]')?.textContent.split(' ').filter(event => event === id).length,
      marks: [...list.querySelectorAll('[data-testid=mark]')].map(box),
      id, scroll: [list.scrollTop, list.scrollHeight, list.clientHeight], role: list.getAttribute('role'),
      rows: [...list.querySelectorAll('[aria-posinset]')].map(row => [
        row.getAttribute('aria-posinset'), row.getAttribute('aria-setsize'), box(row),
        [...row.querySelectorAll('*')].filter(node => !node.children.length).map(node => [node.textContent, box(node)])]),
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

async function compare(shared, mode, suffix, actions) {
  const marked = shared.includes('intersect=enter');
  const sites = [['shared', shared], ['copied', apart(shared)]].map(([name, source]) =>
    publish(`window-${name}-${suffix}`, source, ...(mode === 'development' ? ['--dev'] : [])).site);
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
  for (const [i, [name, shown]] of seen[0].entries()) {
    expect(shown, name).toEqual(seen[1][i][1]);
    if (marked && name === 'the first rows') {
      expect(shown[2].marks.length).toBe(actions === steps ? 2 : 1);
      expect(shown[2].events).toBe(1);
    }
    if (marked && name === 'one end')
      expect(shown[5].events).toBe(1);
    if (name === 'a label') expect(shown[0]).toContain('Picked 1');
    if (name === 'row state') expect(shown[1]).toBe('Count 30 1');
    if (name === 'append' || name === 'append again') {
      const atEnd = ({scroll: [top, height, port]}) => top + port === height;
      expect(atEnd(shown[5])).toBe(name === 'append again');
      if (name === 'append') expect(atEnd(shown[2])).toBe(true);
    }
    // Every list holds the rows near its port only.
    for (const list of shown.slice(2)) {
      expect(list.rows.length, `${name} ${list.id}`).toBeGreaterThan(2);
      expect(list.rows.length, `${name} ${list.id}`).toBeLessThan(40);
    }
  }
}

for (const [height, size] of [['its own height', 'height=150'], ['the height its parent leaves', 'flex=1 min-height=0']])
for (const mode of ['release', 'development']) test(`${mode}: calls of one windowed list with ${height} act as their copies`,
  () => compare(page(size), mode, size.length, steps), 120000);

const arms = page('height=150')
  .replace('  state count', '  state tail = false\n  action turn:\n    tail = !tail\n  state count')
  .replace('button "Add"', 'button "Turn" press=turn\n            button "Add"')
  .replaceAll(/Feed\(id="(\w+)"\)/g, (_, id) => `Feed(id="${id}", end=${id === 'more' ? 'tail' : '!tail'})`)
  .replace('Feed(id: string)', 'Feed(id: string, end: bool)')
  .replace(/      (list testId=id .*):\n        children/, `      if end:
        $1 scrollFollowEnd=true:
          children
      else:
        $1:
          children`);

// Switch without taking focus from the half-visible row.
const turn = page => page.getByRole('button', {name: 'Turn'}).evaluate(node => node.click());
const switchSteps = [
  ['the first rows', () => {}],
  ['a measured row', page => press(page, 'Note 1 0')],
  ['one end', scroll('more', 1e6)],
  ['the other end', scroll('labels', 1e6)],
  ['append', page => press(page, 'Add')],
  ['half a row', scroll('more', 915)],
  ['focus', focus('Count 30 0')],
  ['row state', page => page.keyboard.press('Enter')],
  ['change ends', turn],
  ['the new end', scroll('more', 1e6)],
  ['append again', page => press(page, 'Add')],
  ['the same row', scroll('more', 915)],
  ['focus again', focus('Count 30 0')],
  ['change back', turn],
  ['first arm again', scroll('more', 915)],
];
for (const mode of ['release', 'development']) test(`${mode}: switching the list around a supplied loop matches copies`,
  () => compare(arms, mode, 'arms', switchSteps), 120000);

const withMarks = source => source
  .replace('  state picked', `  state seen = ""
  action load(id: string):
    seen = \`\${seen} \${id}\`
  state picked`)
  .replace('            text `Picked', '            text seen testId="seen"\n            text `Picked')
  .replace(/Feed\(id="(\w+)"/g, 'Feed(id="$1", loadMore=load("$1")')
  .replace('Feed(id: string', 'Feed(loadMore: action, id: string')
  .replace('  state opened', `  action enter(e: IntersectionObserverEntry):
    if e.isIntersecting:
      loadMore()
  state opened`)
  .replace(/^( +)children$/gm, (line, pad, index, body) => {
    const mark = pad + 'view height=1 testId="mark" background-color="#446688" intersect=enter';
    if (!source.includes('if end:')) return [mark, line, mark].join('\n');
    return index === body.indexOf(line) ? [mark, line].join('\n') : [line, mark].join('\n');
  });

for (const [name, source, actions] of [['one arm', page('height=150'), steps], ['two arms', arms, switchSteps]])
  test(`fixed views in ${name} match copies`, () =>
    compare(withMarks(source), 'release', 'marks-' + actions.length, actions), 120000);

// The second route supplies fixed and measured rows with state of their own. Each call says
// whether rows load at the start or at the end, as a literal or by a state that can change.
const feeds = ['Counter', 'Tall'].flatMap((row, j) => ['true', 'false', 'tail', '!tail'].map((end, i) =>
  `          Feed(id="f${4 * j + i}", end=${end}, more=load("${4 * j + i}")):
            for n in range(100) key=n:
              ${row}(name=\`f${4 * j + i} row \${n}\`)`)).join('\n');
const counter = (name, size) => `component ${name}(name: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button \`\${name} \${taps}\` press=tap ${size} appearance="none"
`;
const edges = `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
component App:
  state tail = false
  state loads = ""
  action flip:
    tail = !tail
  action load(id: string):
    loads = \`\${loads}\${id}\`
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      link "Other" href="/other"
      if top(nav).name == "home":
        button "Flip" press=flip
${prose}
      if top(nav).name == "other":
        column:
          text loads testId="loads"
          button "Flip" press=flip
${feeds}
${prose}
      if top(nav).name == "notfound":
        text "404"
${counter('Counter', 'height=30')}${counter('Tall', 'min-height=36')}component Feed(id: string, end: bool, more: action):
  slot
  view:
    if end:
      list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30 reachstart=more scrollFollowEnd=true:
        children
    else:
      list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30 reachend=more:
        children
`;
published('only the mounted list reports its edge', 'window-edges', edges, '/', async page => {
  await page.getByRole('link', {name: 'Other'}).click();
  await page.getByTestId('f0').waitFor();
  let seen = '';
  const reports = async expected => {
    await settle(page);
    const loaded = await text(page, 'loads');
    expect([...loaded.slice(seen.length)].sort().join('')).toBe(expected);
    seen = loaded;
  };
  for (const [starts, ends] of [['0347', '1256'], ['26', '37']]) {
    if (seen) await press(page, 'Flip');
    await reports(starts);
    await press(page, `f${ends[0]} row 0 0`);
    await page.evaluate(() => {
      for (const list of document.querySelectorAll('[data-testid^=f]')) list.scrollTop = 1e6;
    });
    await reports(ends);
    // The edge actions of the other lists do not interrupt the jump to a measured last row.
    expect(await page.evaluate(() => [...document.querySelectorAll('[data-testid^=f]')]
      .filter(list => list.scrollHeight - list.clientHeight - list.scrollTop > 1).map(list => list.dataset.testid))).toEqual([]);
  }
  // The literal call kept its list and the state of its row.
  await page.getByTestId('f1').evaluate(list => { list.scrollTop = 0; });
  await page.getByRole('button', {name: 'f1 row 0 1', exact: true}).waitFor();
});

const marked = size => `component App:
  state count = 100
  state starts = 0
  state ends = 0
  action start:
    starts = starts + 1
  action end:
    ends = ends + 1
  action clear:
    count = 0
  action jump:
    scrollIntoView("rows", 50, block="start", behavior="instant")
  action add:
    count = count + 1
  view:
    column:
      button "Jump" press=jump
      button "Clear" press=clear
      button "Add" press=add
      text \`\${starts} / \${ends}\` testId="events"
      list id="rows" testId="rows" virtualized=true listStyle="none" height=90 estimated-item-height=30 reach-margin="0px" reachstart=start reachend=end scroll-start="end" scrollFollowEnd=true:
        view height=120 testId="head"
        for i in range(count) key=i:
          text \`Row \${i}\` ${size}=30
        view height=110 testId="foot"
`;
const checkEnds = async page => {
  const list = page.getByTestId('rows');
  const at = async (top, events) => {
    await settle(page);
    expect(await list.evaluate(n => n.scrollTop)).toBe(top);
    expect(await text(page, 'events')).toBe(events);
  };
  await at(3140, '0 / 1');
  await press(page, 'Add');
  await at(3170, '0 / 2');
  await press(page, 'Jump');
  await at(1620, '0 / 2');
  expect(await page.getByText('Row 50', {exact: true}).evaluate(n =>
    n.getBoundingClientRect().top - document.getElementById('rows').getBoundingClientRect().top)).toBe(0);
  await scroll('rows', 120)(page);
  await at(120, '0 / 2');
  await scroll('rows', 0)(page);
  await at(0, '1 / 2');
  expect(await list.evaluate(n => [...n.querySelectorAll('[data-testid]')].map(v =>
    [v.dataset.testid, v.closest('[role=listitem]') === null, v.getBoundingClientRect().top - n.getBoundingClientRect().top])))
    .toEqual([['head', true, 0], ['foot', true, 3150]]);
  expect(await list.locator('[role=listitem]').first().getAttribute('aria-setsize')).toBe('101');
  await press(page, 'Clear');
  await settle(page);
  expect(await list.locator('[role=listitem]').count()).toBe(0);
  expect(await list.evaluate(n => n.scrollHeight)).toBe(230);
};
for (const size of ['height', 'min-height'])
  published(`fixed views at both ends scroll outside rows with ${size}`, 'fixed-ends-' + size, marked(size), '/', checkEnds);

published('an empty list adopts its rail before any rows arrive', 'empty-rail', `component App:
  state count = 0
  action load:
    count = 3
  view:
    column:
      button "Load" press=load
      list testId="rows" virtualized=true listStyle="none" height=90 estimated-item-height=30:
        view height=1
        for i in range(count) key=i:
          text i.toString() height=30
`, '/', async (page, mode) => {
  const rail = page.getByTestId('rows').locator('[data-k="window-rail"]');
  expect(await rail.count()).toBe(1);
  if (mode === 'development') {
    await page.addInitScript(() => { globalThis.exactSessionCold = true; });
    await page.reload();
    expect(await page.evaluate(() => !!document.body.sessionHost.inspect('rows').site)).toBe(true);
    await page.evaluate(() => document.body.sessionHost.open('/'));
  }
  await press(page, 'Load');
  await page.waitForFunction(() => document.querySelectorAll('[role=listitem]').length === 3);
  expect(await rail.getByRole('listitem').allTextContents()).toEqual(['0', '1', '2']);
});

for (const [height, count, foot, size] of [[60, 100, 0, 'height'], [120, 100, 0, 'min-height'],
  [60, 3, 0, 'height'], [10, 2, 30, 'min-height']])
  published(`reachstart anchors ${count} rows between views of ${height} and ${foot} points`, `prepend-${height}-${count}`, `component App:
  state added = 0
  action load:
    added = 4
  view:
    list testId="rows" virtualized=true listStyle="none" height=90 estimated-item-height=30 reach-margin="0px" reachstart=load scroll-start="end":
      view height=${height}
      for i in range(${count} + added) key=(i - added):
        text \`Row \${i - added}\` ${size}=30
${foot ? `      view height=${foot}` : ''}
`, '/', async page => {
    await settle(page);
    await scroll('rows', 0)(page);
    await page.waitForFunction(n => document.querySelector(`[aria-setsize="${n}"]`), count + 4);
    await settle(page);
    expect(await page.getByTestId('rows').evaluate(list => list.scrollTop)).toBe(120);
  });

published('one-sided lists skip style reads on empty wrappers', 'one-sided', `component App:
  state count = 100
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      list testId="before" virtualized=true listStyle="none" height=90 estimated-item-height=30:
        view height=1
        for i in range(count) key=i:
          text i.toString() min-height=30
      list testId="after" virtualized=true listStyle="none" height=90 estimated-item-height=30:
        for i in range(count) key=i:
          text i.toString() min-height=30
        view height=1
`, '/', async page => {
  await settle(page);
  await page.evaluate(() => {
    const style = window.getComputedStyle;
    const empty = [document.querySelector('[data-testid=before]').lastElementChild,
      document.querySelector('[data-testid=after]').firstElementChild];
    window.reads = [0, 0];
    window.getComputedStyle = (node, ...args) => {
      const i = empty.indexOf(node);
      if (i >= 0) reads[i]++;
      return style(node, ...args);
    };
  });
  for (const id of ['before', 'after']) await scroll(id, 1e6)(page);
  await settle(page);
  await press(page, 'Add');
  await page.waitForFunction(() => ['before', 'after'].every(id => {
    const list = document.querySelector(`[data-testid=${id}]`);
    return list.scrollTop > 0 && list.querySelector('[aria-setsize="101"]');
  }));
  expect(await page.evaluate(() => reads)).toEqual([0, 0]);
});

// The HTML holds the views of a list on the page, and of a shared body with and without rows.
const adopted = `type Port = { visibleKeys: number[] }
type Seen = { scroll: Port? }
component App:
  state count = 100
  resource seen = exactGeometry("rows") as shape Seen
  action clear:
    count = 0
  view:
    column:
      button "Clear" press=clear
      text (match seen.scroll { case some(p) => p.visibleKeys.join(","), case none => "none" }) testId="seen"
      list id="rows" virtualized=true listStyle="none" height=90 estimated-item-height=30:
        view height=120 testId="mark"
        for i in range(count) key=i:
          text \`Row \${i}\` height=30
        view height=10 testId="mark"
      Feed():
        for i in range(count) key=i:
          button \`First \${i}\` min-height=30
      Feed():
        for i in range(0) key=i:
          button \`Second \${i}\` min-height=30
component Feed():
  slot
  view:
    list virtualized=true listStyle="none" height=90 estimated-item-height=30:
      view height=1 testId="mark"
      children
      view height=1 testId="mark"
`;
published('the script keeps the fixed views of the HTML, whose keys are not visible keys', 'window-adopted', adopted, '/', async page => {
  const start = holdScripts();
  try {
    await page.reload({waitUntil: 'commit'});
    await page.waitForFunction(() => document.querySelectorAll('[data-testid=mark]').length === 6);
    await page.evaluate(() => { window.served = [...document.querySelectorAll('[data-testid=mark]')]; });
  } finally {
    start();
  }
  await page.waitForFunction(() => document.querySelector('[data-testid=seen]').textContent !== 'none');
  await settle(page);
  const kept = () => page.evaluate(() => served.map(node => node.isConnected));
  expect(await kept()).toEqual(Array(6).fill(true));
  await page.evaluate(() => document.getElementById('rows').scrollTo({top: 180, behavior: 'instant'}));
  await page.waitForFunction(() => document.querySelector('[data-testid=seen]').textContent === '2,3,4');
  await press(page, 'Clear');
  await settle(page);
  expect(await kept()).toEqual(Array(6).fill(true));
});

// In each pair, one list has stateful rows and the other has plain text.
// Both alternate between 36 and 40 px.
// The first list's edge action appends only to the second pair.
const single = follow => `component App:
  state count = 100
  state loads = ""
  action load(id: string):
    if id == "0":
      count = 110
    loads = \`\${loads}\${id}\`
  view:
    column:
      text loads testId="loads"
${[0, 1, 2, 3].map(i => `      Feed(id="f${i}", more=load("${i}")):
        for n in range(${i < 2 ? 100 : 'count'}) key=n:
          column padding-bottom=(n % 2 * 4):
            ${i % 2 ? 'text n.toString() min-height=36' : 'Tall(name=n.toString())'}`).join('\n')}
${counter('Tall', 'min-height=36')}component Feed(id: string, more: action):
  slot
  view:
    list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30 reachend=more scrollFollowEnd=${follow}:
      children
`;
const landings = page => page.evaluate(() => [...document.querySelectorAll('[data-testid^=f]')].map(list => {
  const bottom = list.getBoundingClientRect().bottom;
  const row = [...list.querySelectorAll('[aria-posinset]')].find(row => row.getBoundingClientRect().bottom === bottom);
  return [row?.ariaPosInSet, row?.ariaSetSize, list.scrollTop + list.clientHeight === list.scrollHeight];
}));
for (const follow of [false, true]) {
  const source = single(follow), destination = follow ? '110' : '100';
  const unchanged = ['100', '100', true], appended = [destination, '110', follow];
  published(`a neighbour appends during a jump with scrollFollowEnd=${follow}`, `window-single-${follow}`, source, '/', async page => {
    await settle(page);
    await page.evaluate(async () => {
      await new Promise(requestAnimationFrame);
      for (const list of document.querySelectorAll('[data-testid^=f]')) list.scrollTop = list.scrollHeight;
    });
    await page.waitForFunction(() => document.querySelector('[data-testid=loads]').textContent.includes('0'));
    await settle(page);
    expect(await landings(page)).toEqual([unchanged, unchanged, appended, appended]);
  });

  published(`a neighbour appends during End with scrollFollowEnd=${follow}`, `window-key-${follow}`, source, '/', async page => {
    await settle(page);
    const target = page.getByTestId('f2');
    await target.locator('button').first().click();
    await page.evaluate(() => addEventListener('keydown', () => {
      const list = document.querySelector('[data-testid=f0]');
      list.scrollTop = list.scrollHeight;
    }, {once: true}));
    await page.keyboard.press('End');
    await target.locator(`[aria-posinset="${destination}"][aria-setsize="110"]`).waitFor();
    await settle(page);
    expect((await landings(page))[2]).toEqual(appended);
  });
}

// The rows of the first list need no measurement, so its edge action runs before the browser
// measures the last rows of the others.
const list = (id, rest, rows) => `      list testId="${id}" height=90 listStyle="none" virtualized=true ${rest}:
        for n in range(${id === 'kept' ? 100 : 'count'}) key=n:
          ${rows}`;
const uneven = `column padding-bottom=(n % 2 * 4):
            text n.toString() min-height=36`;
const early = `component App:
  state count = 100
  action add:
    count = count + 10
  view:
    column:
      button "Add" press=add
${list('fixed', 'reachend=add', 'text n.toString() height=30')}
${list('taller', 'estimated-item-height=30', uneven)}
${list('shorter', 'estimated-item-height=60', 'text n.toString() min-height=24')}
${list('kept', 'estimated-item-height=30 keep-mounted=[99]', uneven)}
`;
const landing = (page, id) => page.getByTestId(id).evaluate(list => {
  const last = [...list.querySelectorAll('[aria-posinset]')]
    .find(row => row.getBoundingClientRect().bottom === list.getBoundingClientRect().bottom);
  return [last?.ariaPosInSet, last?.ariaSetSize];
});
published('a jump ends at its row when rows arrive first, are shorter or are mounted', 'window-early', early, '/', async page => {
  await settle(page);
  await page.evaluate(async () => {
    await new Promise(requestAnimationFrame);
    for (const list of document.querySelectorAll('[data-testid]')) list.scrollTop = list.scrollHeight;
  });
  await page.locator('[data-testid=taller] [aria-setsize="110"]').first().waitFor();
  await settle(page);
  expect(await Promise.all(['taller', 'shorter', 'kept'].map(id => landing(page, id))))
    .toEqual([['100', '110'], ['100', '110'], ['100', '100']]);
});

published('End goes to the last row before the list has drawn its rows', 'window-early', early, '/', async page => {
  const End = async () => {
    await page.getByTestId('taller').evaluate(list => {
      list.tabIndex = 0;
      list.focus();
    });
    await page.keyboard.press('End');
  };
  await page.addInitScript(() => {
    const frame = requestAnimationFrame, held = [];
    window.requestAnimationFrame = run => held.push(run);
    window.draw = () => {
      window.requestAnimationFrame = frame;
      held.forEach(run => frame(run));
    };
    // This listener runs before those of the page.
    addEventListener('keydown', () => window.beforeKey?.(), {capture: true});
  });
  await page.reload();
  await End();
  await page.waitForFunction(() => document.querySelector('[data-testid=taller]').scrollTop > 0, null, {polling: 20});
  await page.evaluate(() => draw());
  await page.locator('[data-testid=taller] [aria-posinset="100"]').waitFor();
  await settle(page);
  expect(await landing(page, 'taller')).toEqual(['100', '100']);

  // Rows that arrive with the key are in the list before its next frame.
  await page.getByTestId('taller').evaluate(list => { list.scrollTop = 0; });
  await settle(page);
  await page.evaluate(() => { window.beforeKey = () => document.querySelector('button').click(); });
  await End();
  await page.locator('[data-testid=taller] [aria-posinset="110"]').waitFor();
  await settle(page);
  expect(await landing(page, 'taller')).toEqual(['110', '110']);
});

const tail = (attributes, rows) => `component App:
  state count = 100
  view:
    column:
${list('tail', attributes, rows)}
`;
const pressEnd = async page => {
  await page.getByTestId('tail').evaluate(list => {
    list.tabIndex = 0;
    list.focus();
    window.ended = new Promise(resolve => list.addEventListener('scrollend', () => resolve(), {once: true}));
  });
  await page.keyboard.press('End');
  await page.evaluate(() => window.ended);
  await settle(page);
};

const loading = tail('estimated-item-height=60', `column:
            if n == 99:
              image "/row.svg" width=60 alt=""
            else:
              text n.toString() height=60`);
published('End follows the last image when the preceding row shrinks', 'window-image-end', loading, '/', async page => {
  await page.route('**/row.svg', () => {});
  await settle(page);
  await pressEnd(page);
  await page.getByTestId('tail').evaluate(list => {
    // Give the image its size in the same frame that the browser clamps the scroll offset.
    const height = list.scrollHeight;
    new MutationObserver((_, observer) => {
      if (list.scrollHeight >= height) return;
      observer.disconnect();
      list.querySelector('img').style.height = '144px';
    }).observe(list, {attributes: true, attributeFilter: ['style'], subtree: true});
    list.querySelector('[aria-posinset="99"]').firstElementChild.style.height = '24px';
  });
  await page.locator('img').waitFor();
  await settle(page);
  expect(await landing(page, 'tail')).toEqual(['100', '100']);
});

const snapping = tail('estimated-item-height=30 scroll-snap-type="y mandatory" padding-bottom=20',
  `column scroll-snap-align="start" padding-bottom=(n % 2 * 4):
            text n.toString() min-height=120`);
published('End accepts the snap point of a measured last row', 'window-snap-end', snapping, '/', async page => {
  const list = page.getByTestId('tail');
  await settle(page);
  await list.evaluate(list => { list.scrollTop = list.scrollHeight; });
  await list.locator('[aria-posinset="100"]').waitFor();
  await settle(page);
  await scroll('tail', 0)(page);
  await settle(page);
  await list.evaluate(list => {
    const move = list.scrollTo.bind(list);
    window.ends = [];
    list.scrollTo = options => {
      if (options.behavior === 'instant' && options.top === list.scrollHeight - list.clientHeight) {
        window.ends.push(options.top);
      }
      move(options);
    };
  });
  await pressEnd(page);
  await list.locator('[aria-posinset="100"]').waitFor();
  await settle(page);
  const ends = await page.evaluate(() => window.ends);
  expect(ends.length).toBeGreaterThan(0);
  expect(ends.length).toBe(new Set(ends).size);
});

const following = `component App:
  state count = 100
  action trim:
    count = 90
  view:
    column:
      button "Trim" press=trim
${list('tail', 'estimated-item-height=30 scrollFollowEnd=true', uneven)}
`;
published('Home keeps its destination when the tail changes after scrollend', 'window-home', following, '/', async page => {
  const list = page.getByTestId('tail');
  await settle(page);
  await scroll('tail', 1234)(page);
  await settle(page);
  await list.evaluate(list => {
    list.tabIndex = 0;
    list.focus();
    const frame = requestAnimationFrame, held = [];
    let hold = false;
    window.requestAnimationFrame = run => frame(time => hold ? held.push(run) : run(time));
    list.addEventListener('scrollend', async () => {
      // Leave one pixel for Home to correct. Deliver the resize before the frame that corrects it.
      hold = true;
      list.scrollTop = 1;
      list.querySelector('[aria-posinset="1"]').firstElementChild.style.height = '75px';
      await new Promise(frame);
      await new Promise(frame);
      document.querySelector('button').click();
      window.requestAnimationFrame = frame;
      held.forEach(run => frame(run));
    }, {once: true});
  });
  await page.keyboard.press('Home');
  await list.locator('[aria-setsize="90"]').first().waitFor();
  await settle(page);
  expect(await list.evaluate(list => list.scrollTop)).toBe(0);
});

// The first ten rows add 240 px to the estimate of 30. Once they scroll away,
// only the window's index can account for that distance.
const measuredRows = count => `        for i in range(${count}) key=i:
          column padding-bottom=(i < 10 ? 20 + i % 2 * 8 : 0):
            text \`Row \${i}\` height=30`;
const editableRows = measuredRows(36) + `
            if i == 0 && extra:
              view height=12`;
const measuredFeed = (estimate, short, other = '') => `component App:
  state extra = false
  action edit:
    extra = !extra
  view:
    column width=300:
      button "Edit" press=edit
${other}      Feed(id="short"):
${short}
      Feed(id="long"):
${measuredRows(4096)}
component Feed(id: string):
  slot
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button \`Add \${id} \${count}\` press=add
      list testId=id height=110 listStyle="none" virtualized=true estimated-item-height=${estimate}:
        children
`;
const measuredPosition = list => list.evaluate(node => {
  const top = node.getBoundingClientRect().top;
  const first = [...node.querySelectorAll('[aria-posinset]')].find(row => row.getBoundingClientRect().bottom > top);
  return [node.scrollHeight, node.scrollTop, first.textContent, first.getBoundingClientRect().top - top];
});
published('a shared list applies a new estimate only to unmeasured rows', 'window-estimate',
  measuredFeed('(count == 1 ? 31 : 30)', editableRows), '/', async page => {
    const list = page.getByTestId('short');
    await settle(page);
    for (const y of [100, 200, 300, 400, 500, 600, 700, 800, 850]) {
      await scroll('short', y)(page);
      await settle(page);
    }
    const at = [1320, 850, 'Row 20', -10];
    expect(await measuredPosition(list)).toEqual(at);
    await press(page, 'Add short 0');
    await settle(page);
    const [height, ...position] = await measuredPosition(list);
    expect(height).toBeGreaterThan(at[0]);
    // All 24 rows up to the visible bottom have been measured, including rows of exactly 30 px.
    expect(height).toBeLessThanOrEqual(at[0] + 12);
    expect(position).toEqual(at.slice(1));
    await press(page, 'Add short 1');
    await settle(page);
    expect(await measuredPosition(list)).toEqual(at);
    await scroll('short', 1e6)(page);
    await settle(page);
    expect(await measuredPosition(list)).toEqual([1320, 1210, 'Row 32', -10]);

    // A changed row loses its measurement until its old content returns.
    await press(page, 'Edit');
    await settle(page);
    expect(await measuredPosition(list)).toEqual([1300, 1190, 'Row 32', -10]);
    await press(page, 'Edit');
    await settle(page);
    expect(await measuredPosition(list)).toEqual([1320, 1210, 'Row 32', -10]);
    await list.evaluate(node => { node.style.width = '220px'; });
    await settle(page);
    expect(await measuredPosition(list)).toEqual([1080, 970, 'Row 32', -10]);
  });

// Both an eager array and a lazy one keep their identity. The third list owns its loop
// and reads the app's state in an attribute.
const eagerRows = `        for i in range(36) key=i:
          text \`Row \${i}\` height=(i < 10 ? 50 + i % 2 * 8 : 30)`;
const ownList = `      list testId="own" aria-label=(extra ? "Later" : "Now") height=110 listStyle="none" virtualized=true estimated-item-height=30:
${eagerRows}
`;
published('a counter above a shared list visits no row keys', 'window-counter',
  measuredFeed(30, eagerRows, ownList), '/', async (page, mode) => {
    await settle(page);
    const work = () => page.evaluate(() => [...document.querySelectorAll('[data-testid]')].map(node => {
      const counts = node.windowRowWork;
      return [node.scrollHeight, counts?.discovered, counts?.patches, counts?.signatures];
    }));
    const before = await work();
    if (mode === 'development') expect(before.map(row => row[1])).toEqual([36, 36, 4096]);
    await press(page, 'Add short 0');
    await page.getByText('Add short 1').waitFor();
    await settle(page);
    expect(await work()).toEqual(before);
    await press(page, 'Edit');
    await settle(page);
    expect(await page.getByTestId('own').getAttribute('aria-label')).toBe('Later');
    expect(await work()).toEqual(before);
  });
