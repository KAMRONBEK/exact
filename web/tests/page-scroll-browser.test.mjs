import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {modalLiveRows} from './support/modal-live-rows.mjs';
import {press, publishedPages, text} from './support/published-pages.mjs';

const {newPage, publish, published} = publishedPages();
modalLiveRows({publish, published, test});
const frames = page => page.evaluate(() => new Promise(done =>
  requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done)))));

const shell = `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

style Hidden:
  display="none"

keyframes grow:
  from scale=0.5
  to scale=1

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    view navigationKey=\`\${top(nav).id}\` navigate=follow:
      view width="100%" position="relative" outline="none" -webkit-font-smoothing="antialiased" timeline-scope="--drawer":
        row role="tablist" class=Hidden testId="tabs"
        if top(nav).name == "home":
          scroll document width="100%" height="100dvh" testId="page":
            link "Detail" href="/detail" position="sticky" top=0 testId="pin"
            scroll width=100 height=100 scroll-timeline-name="--drawer" testId="drawer":
              view height=400
            view height=2800
          view position="fixed" bottom=0 width=100 height=10 animation="grow 1s linear both" animation-timeline="--drawer" testId="bar"
        else:
          scroll document width="100%" height="100dvh":
            text "Detail page"
`;

for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`document scrolling preserves a scoped timeline and a sticky link in ${engine}`,
    'page-shell', shell, '/', async page => {
      expect(await page.getByTestId('tabs').evaluate(node => node.getClientRects().length)).toBe(0);
      // Only the scope on the outer box connects the drawer to the bar beside the page.
      for (const [y, width] of [[0, 50], [150, 75], [300, 100]]) {
        await page.getByTestId('drawer').evaluate((node, y) => { node.scrollTop = y; }, y);
        await frames(page);
        expect((await page.getByTestId('bar').boundingBox()).width).toBeCloseTo(width, 1);
      }
      const atHome = async () => {
        await page.waitForFunction(() => scrollY === 900);
        expect(await page.getByTestId('page').evaluate(node => node.scrollTop)).toBe(0);
        expect((await page.getByTestId('pin').boundingBox()).y).toBe(0);
      };
      await page.evaluate(() => scrollTo(0, 900));
      await atHome();
      await page.getByTestId('pin').click();
      await page.getByText('Detail page').waitFor();
      await page.waitForFunction(() => scrollY === 0);
      await page.goBack();
      await atHome();
    }, [], {}, engine);
}

// The rows that the page shows, the ones it holds, and what the window shows by its own numbers.
const reading = page => page.evaluate(() => {
  const root = document.querySelector('#host')?.shadowRoot ?? document;
  const list = [...root.querySelectorAll('[data-testid=rows]')].find(node => !node.closest('[inert]'));
  const rows = [...list.querySelectorAll('[data-testid=row]')].map(node => [Number(node.textContent), node.getBoundingClientRect()]);
  const shown = rows.filter(([, box]) => box.bottom > 1 && box.top < innerHeight - 1).map(([i]) => i);
  const top = list.getBoundingClientRect().top, end = Math.min(4000, Math.ceil((innerHeight - 1 - top) / 50));
  const first = Math.max(0, Math.floor((1 - top) / 50));
  return {shown, mounted: rows.length, awaited: Array.from({length: end - first}, (_, i) => first + i)};
});
const agrees = async page => {
  await frames(page);
  await frames(page);
  const {shown, mounted, awaited} = await reading(page);
  expect(shown).toEqual(awaited);
  expect(shown.length).toBeGreaterThan(0);
  expect(mounted).toBeLessThan(80);
};
const rows = (pad, height = 'estimated-item-height=30') => `list virtualized=true display="block" max-height="none" ${height} testId="rows":
  for i in range(4000) key=i:
    text \`\${i}\` height=50 testId="row"`.replaceAll('\n', '\n' + pad);

published('a list in the page keeps only the rows near the window', 'page-list', `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
component App:
  state count = 0
  action follow(url: string):
    nav = go(nav, url)
  action add:
    count = count + 1
  view:
    column height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            header height=40:
              link "Other" href="/other"
            scroll document flex=1 min-height=0:
              ${rows('              ')}
        if e.name == "other":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            scroll document flex=1 min-height=0:
              button "Add" press=add
              text \`\${count}\` testId="count"
              text "Tall" height=3000 min-height=3000
`, '/', async page => {
  await agrees(page);
  for (const y of [700, 60000, 199000, 1e9, 100000]) {
    await page.evaluate(y => scrollTo(0, y), y);
    await agrees(page);
  }
  const {shown: [row]} = await reading(page);
  await page.getByRole('link', {name: 'Other'}).click();
  await page.getByRole('button', {name: 'Add'}).waitFor();
  await frames(page);
  // The list behind is not the page now, so it neither follows the window nor moves it.
  const behind = () => page.evaluate(() => [...document.querySelectorAll('[inert] [data-testid=row]')].map(node => node.textContent));
  const held = await behind();
  for (const y of [900, 1800]) {
    await page.evaluate(y => scrollTo(0, y), y);
    await page.getByRole('button', {name: 'Add'}).evaluate(node => node.click());
    await frames(page);
    expect(await page.evaluate(() => scrollY)).toBe(y);
  }
  expect(await behind()).toEqual(held);
  await page.goBack();
  await page.waitForFunction(() => scrollY > 90000);
  await agrees(page);
  expect((await reading(page)).shown[0]).toBe(row);
});

for (const [what, name, display] of [
  ['a block box', 'page-block', '"block"'],
  ['a box whose display changes', 'page-display', '(n % 2 == 0 ? "block" : "flex")'],
]) published(`a short page in ${what} fills the window`, name, `component App:
  state n = 0
  action next:
    n = n + 1
  view:
    column height="100%" display=${display}:
      header height=40:
        button "Next" press=next
      scroll document flex=1 min-height=0 testId="page":
        text "Short"
`, '/', async page => {
  const ends = () => page.getByTestId('page').evaluate(node =>
    [node.getBoundingClientRect().bottom - innerHeight, document.documentElement.scrollHeight - innerHeight]);
  for (const height of [700, 900, 500]) {
    await page.setViewportSize({width: 600, height});
    await press(page, 'Next');
    await frames(page);
    expect(await ends()).toEqual([0, 0]);
  }
});

test('an embedded page scrolls the window from the place where the app is mounted', async () => {
  const {site} = publish('page-embed', `routes nav:
  home "/"
  other "/other"
  start "/start"
  list "/list"
component App:
  state place = 300
  state heard = ""
  state read = ""
  action hear(x: number, y: number, e: ScrollEvent):
    heard = \`\${y}\`
  action further:
    place = 700
  action last:
    place = 1000000
  action by:
    scrollBy(0, 100)
  action measure:
    read = (match scrollMetrics("page") { case some(m) => \`\${m.scrollTop} \${m.scrollTop + m.clientHeight == m.scrollHeight}\`, case none => "none" })
  action compare:
    read = (match scrollMetrics("rows") { case some(m) => \`\${m.scrollTop} \${m.scrollTop + m.clientHeight == m.scrollHeight}\`, case none => "none" })
  view:
    column height="100%":
      header height=120:
        button "Compare" press=compare
        button "Further" press=further
        button "Last" press=last
        button "By" press=by
        button "Measure" press=measure
        text \`\${heard} \${read}\` testId="said" height=20
      if top(nav).name == "home":
        scroll document id="page" scrollTop=place flex=1 min-height=0 scroll=hear:
          ${rows('          ', '')}
      if top(nav).name == "other":
        scroll document flex=1 min-height=0 testId="other":
          text "Other"
      if top(nav).name == "start":
        scroll document scrollTop=0 flex=1 min-height=0 testId="start":
          text "Start"
      if top(nav).name == "list":
        scroll document flex=1 min-height=0 testId="list":
          list id="rows" virtualized=true display="block" max-height="none" estimated-item-height=50:
            for i in range(400) key=i:
              text \`Row \${i}\` height=50
`, '--embed', '--history', 'document');
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request =>
    new URL(request.url).pathname === '/index.js' ? new Response(Bun.file(join(site, 'index.js')))
      : new Response('<!doctype html><body style="margin:0"><h1 style="margin:0;height:500px">Around</h1><div id="host"></div><footer style="height:200px">After</footer>',
        {headers: {'content-type': 'text/html'}})});
  try {
    for (const shadow of [true, false]) {
      const page = await newPage();
      await page.goto(server.url.href);
      await page.evaluate(async shadow => {
        const {mount} = await import('/index.js');
        window.view = mount(document.getElementById('host'), {shadow});
      }, shadow);
      const at = y => page.waitForFunction(y => Math.abs(scrollY - y) < 1, y, {timeout: 5000});
      const said = async words => {
        await frames(page);
        await frames(page);
        expect(await text(page, 'said')).toMatch(words);
      };
      await at(800);
      await agrees(page);
      await press(page, 'Further');
      await at(1200);
      await agrees(page);
      await press(page, 'By');
      await at(1300);
      await said(/^800 $/);
      await press(page, 'Measure');
      await said(/^800 800 false$/);
      expect(await page.locator('header').evaluate(node => node.getBoundingClientRect().top)).toBe(0);
      await page.evaluate(() => scrollTo(0, 1e9));
      await agrees(page);
      await press(page, 'Measure');
      expect(await text(page, 'said')).toMatch(/^(\d+) \1 true$/);
      // An offset past the end stops there, although the page around the app goes on.
      await press(page, 'Last');
      await frames(page);
      expect(await page.locator('#host').evaluate(node => Math.round(node.getBoundingClientRect().bottom - innerHeight))).toBe(0);
      // Above the app the page is at its start.
      await page.evaluate(() => scrollTo(0, 0));
      await said(/^0 /);
      // Another page starts with the app's top in view and leaves the heading where it is, also when
      // it says that it starts at 0.
      for (const name of ['start', 'other']) {
        await page.evaluate(name => { scrollTo(0, 200); view.navigate('/' + name); }, name);
        await page.getByTestId(name).waitFor();
        await frames(page);
        expect(await page.evaluate(() => scrollY)).toBe(200);
      }
      expect(await page.getByTestId('other').evaluate(node => node.offsetHeight + 120 - innerHeight)).toBe(0);
      await page.goBack();
      await page.evaluate(() => { scrollTo(0, 9000); view.navigate('/other'); });
      await at(500);
      // A list that follows the window has the page's offsets.
      await page.evaluate(() => view.navigate('/list'));
      await page.getByTestId('list').waitFor();
      // The route places the window in the next frame.
      await frames(page);
      await page.evaluate(() => scrollTo(0, 1500));
      await frames(page);
      await press(page, 'Compare');
      expect(await text(page, 'said')).toMatch(/1000 false$/);
      await page.evaluate(() => scrollTo(0, 1e9));
      await frames(page);
      await press(page, 'Compare');
      expect(await text(page, 'said')).toMatch(/ true$/);
      await page.close();
    }
  } finally {
    server.stop(true);
  }
}, 60000);

const said = page => page.getByTestId('said').textContent();
// Scrolls the window and waits for the frame after the one in which the scroll ends.
const settle = (page, y) => page.evaluate(y => new Promise(done => {
  addEventListener('scrollend', () => requestAnimationFrame(() => requestAnimationFrame(done)), {once: true});
  scrollTo(0, y);
}), y);

published('a list that grows with the page reports the window', 'page-list-scroll', `component App:
  state log = ""
  action hear(x: number, y: number):
    log = \`\${log} \${y}\`
  action rest:
    log = \`\${log} \${match scrollMetrics("rows") { case some(m) => "rests at " + m.scrollTop.toString(), case none => "none" }}\`
  view:
    column:
      text log testId="said" position="fixed" top=0
      list id="rows" virtualized=true display="block" max-height="none" estimated-item-height=50 scroll=hear scrollend=rest:
        for i in range(400) key=i:
          text \`\${i}\` height=50
`, '/', async page => {
  await settle(page, 40);
  expect(await said(page)).toBe(' 40 rests at 40');
  await settle(page, 1500);
  await frames(page);
  expect(await said(page)).toBe(' 40 rests at 40 1500 rests at 1500');
});

published('a page that an overlay covers reports what an action can read', 'page-inert', `component App:
  state covered = false
  state log = ""
  action read(what: string):
    log = \`\${log} \${what} \${match scrollMetrics("page") { case some(m) => m.scrollTop.toString(), case none => "none" }}\`
  action hear(x: number, y: number):
    read(\`hears \${y} reads\`)
  action rest:
    read("rests")
  action cover:
    covered = !covered
  action by:
    scrollBy("page", 0, 100)
  view:
    column height="100%":
      view position="fixed" top=0 z-index=2:
        button "Cover" press=cover
        button "By" press=by
        text log testId="said"
      column height="100%" inert=covered:
        scroll document id="page" flex=1 min-height=0 scroll=hear scrollend=rest:
          text "Tall" height=3000 min-height=3000
`, '/', async page => {
  await press(page, 'Cover');
  await settle(page, 100);
  expect(await said(page)).toBe(' hears 100 reads 100 rests 100');
  // A command still cannot move it.
  await press(page, 'By');
  await frames(page);
  expect(await page.evaluate(() => scrollY)).toBe(100);
  await press(page, 'Cover');
  await press(page, 'By');
  await page.waitForFunction(() => scrollY === 200);
});

published('native drag callbacks leave document and element scroll handlers intact', 'page-drag', `component App:
  state log = ""
  action grab:
    log = "drag"
  action release(e: ScrollDragEvent):
    log = e.settling ? "glide" : "rest"
  action hear(id: string, x: number, y: number):
    log = \`\${log} \${id}=\${y}\`
  view:
    column height="100%":
      scroll document flex=1 min-height=0 scrolldragstart=grab scroll=hear("page") scrolldragend=release:
        text log testId="said" position="fixed" top=0
        scroll height=100 min-height=100 scroll=hear("box") testId="box":
          text "Inside" min-height=500
        text "Below" min-height=3000
`, '/', async page => {
  await settle(page, 100);
  expect(await said(page)).toBe(' page=100');
  await page.getByTestId('box').evaluate(box => { box.scrollTop = 60; });
  await frames(page);
  expect(await said(page)).toBe(' page=100 box=60');
});

published('a move that a scroll handler makes ends too', 'page-moves', `component App:
  state log = ""
  action hear(x: number, y: number):
    log = \`\${log} \${y}\`
    if y == 100:
      scrollBy(0, 200)
  action rest:
    log = \`\${log} rests\`
  view:
    column height="100%":
      scroll document flex=1 min-height=0 scroll=hear scrollend=rest:
        text log testId="said" position="fixed" top=0
        text "Tall" height=3000 min-height=3000
`, '/', async page => {
  await settle(page, 100);
  await page.waitForFunction(() => scrollY === 300);
  await frames(page);
  await frames(page);
  expect(await said(page)).toBe(' 100 rests 300 rests');
  await frames(page);
  expect(await said(page)).toBe(' 100 rests 300 rests');
});

published('a resize keeps the last scroll of the page it removes', 'page-resize', `type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  state log = ""
  action hear(x: number, y: number):
    log = \`\${log} \${y}\`
  action rest:
    log = \`\${log} rests\`
  view:
    column height="100%":
      text log testId="said" position="fixed" top=0
      if viewport.width >= 640:
        scroll document flex=1 min-height=0 testId="page" scroll=hear scrollend=rest:
          text "Tall" height=3000 min-height=3000
`, '/', async page => {
  await page.setViewportSize({width: 800, height: 600});
  await page.getByTestId('page').waitFor();
  await frames(page);
  await page.evaluate(() => addEventListener('resize', () => scrollTo(0, 75), {once: true}));
  await page.setViewportSize({width: 480, height: 600});
  await page.getByTestId('page').waitFor({state: 'detached'});
  expect(await said(page)).toBe(' 75 rests');
});

// One component draws both lists, so the page has one node for them.
const feeds = (view, rows) => `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
component App:
  state n = 0
  action more:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        column:
          link "Other" href="/other"
          button "More" press=more
          Feed(id="a", n=n)
${view}
      if top(nav).name == "other":
        text "Second" testId="second"
component Feed(id: string, n: number):
  view:
    list testId=id height=120:
      for i in range(${rows}) key=i:
        text \`\${n} \${i}\` height=30
`;
// A press that the session does not take for a gesture on a box.
const click = (page, role, name) => page.getByRole(role, {name, exact: true}).evaluate(node => node.click());
const scrollTo = (page, id, y) => page.getByTestId(id).evaluate((node, y) => { node.scrollTop = y; }, y);
const place = (page, id) => page.getByTestId(id).evaluate(node => node.scrollTop);
const leave = async page => {
  await frames(page);
  await click(page, 'link', 'Other');
  await page.getByTestId('second').waitFor();
};
const back = async page => {
  await page.goBack();
  await page.getByTestId('a').waitFor();
  await frames(page);
};

published('a wheel on one list of a component leaves the other to its restore', 'shared-restore',
  feeds('          Feed(id="b", n=n)', '3 + n * 60'), '/', async page => {
    await click(page, 'button', 'More');
    await scrollTo(page, 'a', 600);
    await scrollTo(page, 'b', 900);
    await leave(page);
    await page.reload();
    await page.getByTestId('second').waitFor();
    await back(page);
    // The lists are too short for their places until the rows come.
    await page.getByTestId('a').evaluate(node =>
      node.dispatchEvent(new WheelEvent('wheel', {bubbles: true, composed: true, deltaY: 30})));
    await click(page, 'button', 'More');
    await page.waitForFunction(() => document.querySelector('[data-testid=b]').scrollTop === 900);
    expect(await place(page, 'a')).toBe(0);
  });

published('the list of a closed dialog that is gone holds up no other list', 'shared-dialog',
  feeds(`          if n > 0:
            dialog id="d" aria-label="D":
              Feed(id="b", n=n)`, '60'), '/', async page => {
    await click(page, 'button', 'More');
    await scrollTo(page, 'a', 600);
    await leave(page);
    await page.reload();
    await page.getByTestId('second').waitFor();
    await back(page);
    expect(await place(page, 'a')).toBe(600);
    await scrollTo(page, 'a', 330);
    await leave(page);
    await back(page);
    expect(await place(page, 'a')).toBe(330);
  });

published('a wheel on one copy of the children of a component leaves the other to its restore', 'shared-children',
  feeds(`          Twice():
            Feed(id="b", n=n)
          Twice():
            text "plain"`, '3 + n * 60').replace('Feed(id="a", n=n)', 'text "Lists" testId="a"') + `component Twice:
  slot
  view:
    column:
      for i in range(2) key=i:
        children
`, '/', async page => {
    const lists = page.getByTestId('b');
    await click(page, 'button', 'More');
    await lists.evaluateAll(nodes => nodes.forEach((node, i) => { node.scrollTop = 600 + 300 * i; }));
    await leave(page);
    await page.reload();
    await page.getByTestId('second').waitFor();
    await back(page);
    await lists.first().evaluate(node =>
      node.dispatchEvent(new WheelEvent('wheel', {bubbles: true, composed: true, deltaY: 30})));
    await click(page, 'button', 'More');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid=b]')[1].scrollTop === 900);
    expect(await lists.first().evaluate(node => node.scrollTop)).toBe(0);
  });

// Four lists that hold the `children` of their calls. `apart` gives each call a component of its
// own, which no other call shares.
const windows = apart => {
  const ids = ['a', 'b', 'c', 'd'], name = id => `Window${apart ? id.toUpperCase() : ''}`;
  const body = id => `component ${name(id)}:
  props:
    id: string
    fromEnd: bool
    loadMore: action
  slot
  action seen(e: IntersectionObserverEntry):
    if e.isIntersecting:
      loadMore()
  view:
    if fromEnd:
      list id=id height=120 testId=id:
        view height=1 flex-shrink=0 intersect=seen
        children
    else:
      list id=id height=120 testId=id:
        children
        view height=1 flex-shrink=0 intersect=seen
`;
  return `component App:
  state end = false
  state rows = 20
  state log = ""
  action flip:
    end = !end
  action add:
    rows = rows + 5
  action more(id: string):
    log = \`\${log}\${id}\`
  action pick(id: string, row: number):
    log = \`\${log} \${id}\${row} \`
  view:
    column:
      text log testId="log"
      button "Flip" press=flip
      button "Add" press=add
${ids.map(id => `      ${name(id)}(id="${id}", fromEnd=${{a: 'end', d: '!end'}[id] ?? 'false'}, loadMore=more("${id}")):
        for i in range(rows) key=i:
          button \`\${i}\` press=pick("${id}", i) height=40 testId=\`${id}\${i}\`
`).join('')}${(apart ? ids : ['a']).map(body).join('')}`;
};

// What a reader of the page finds after each step. Both forms of the page fill one record a mode.
const found = {};
for (const apart of [false, true]) published(
  `lists of ${apart ? 'components of their own' : 'one shared component'} keep their children, scroll and focus`,
  apart ? 'children-apart' : 'children-shared', windows(apart), '/', async (page, mode) => {
    const steps = [];
    const read = async () => {
      await frames(page);
      steps.push(await page.evaluate(() => ({
        lists: ['a', 'b', 'c', 'd'].map(id => {
          const list = document.querySelector(`[data-testid=${id}]`), top = list.getBoundingClientRect().top;
          return [list.scrollTop, list.scrollHeight, [...list.children].map(node =>
            [node.textContent, node.getBoundingClientRect().top - top, node.getBoundingClientRect().height])];
        }),
        focus: document.activeElement.dataset.testid ?? '',
        log: document.querySelector('[data-testid=log]').textContent,
      })));
      return steps.at(-1);
    };
    const first = await read();
    expect(first.lists[0][2].length).toBe(21);
    expect(first.log).toBe('d');
    await scrollTo(page, 'a', 200);
    await scrollTo(page, 'b', 90);
    await page.getByTestId('b3').focus();
    const moved = await read();
    expect(moved.lists.map(([top]) => top)).toEqual([200, 90, 0, 0]);
    await page.getByRole('button', {name: 'Add', exact: true}).evaluate(node => node.click());
    const added = await read();
    expect([added.lists[0][0], added.lists[1][0], added.focus]).toEqual([200, 90, 'b3']);
    expect(added.lists[1][2].length).toBe(26);
    await page.keyboard.press('Enter');
    expect((await read()).log).toBe('d b3 ');
    await scrollTo(page, 'b', 1e9);
    await page.waitForFunction(() => document.querySelector('[data-testid=log]').textContent.endsWith('b3 b'));
    await page.getByRole('button', {name: 'Flip', exact: true}).evaluate(node => node.click());
    // `b` keeps its arm, so its scroll position and focus stay.
    const flipped = await read();
    expect([flipped.focus, flipped.lists[1][0] > 800]).toEqual(['b3', true]);
    await page.getByTestId('c2').click();
    expect((await read()).log).toContain(' c2 ');
    found[mode] ??= steps;
    expect(steps).toEqual(found[mode]);
  });

// Four feeds that draw their own rows. The first two fill the space that a header and a composer
// leave in a column, and the others take their height from the call. The page scrolls around them.
const sizedFeeds = apart => {
  const ids = ['a', 'b', 'c', 'd'], name = id => `Feed${apart ? id.toUpperCase() : ''}`;
  const rows = pad => `for i in range(300) key=i:
${pad}  button \`\${id}\${i} \${picked}\` press=pick(i) height=44 appearance="none" testId=\`\${id}\${i}\``;
  const body = id => `component ${name(id)}(id: string, h: string):
  state picked = -1
  action pick(i: number):
    picked = i
  view:
    if h == "":
      list id=id testId=id virtualized=true listStyle="none" flex=1 min-height=0 estimated-item-height=30:
        ${rows('        ')}
    else:
      list id=id testId=id virtualized=true listStyle="none" height=h estimated-item-height=30:
        ${rows('        ')}
`;
  const feed = (id, h) => `${name(id)}(id="${id}", h="${h}")`;
  return `component App:
  state header = 400
  state composer = 0
  action open:
    header = 40
    composer = 60
  action grow:
    composer = 160
  action close:
    header = 400
  action reveal:
    scrollIntoView("a", 200, block="start", behavior="instant")
    scrollIntoView("c", 250, block="end", behavior="instant")
  view:
    column:
      row:
        button "Open" press=open
        button "Grow" press=grow
        button "Close" press=close
        button "Reveal" press=reveal
      row height=400:
        column width=200 height=400:
          view height=header flex-shrink=0
          ${feed('a', '')}
          view height=composer flex-shrink=0
        column width=200 height="50vh":
          view height=20 flex-shrink=0
          ${feed('b', '')}
          view height=composer flex-shrink=0
      column height=200:
        ${feed('c', '132px')}
      column height=200:
        ${feed('d', '50%')}
      view height=1500
${(apart ? ids : ['a']).map(body).join('')}`;
};
const windowed = {};
for (const apart of [false, true]) published(
  `windows of ${apart ? 'components of their own' : 'one shared component'} follow the height that each call gives them`,
  apart ? 'feeds-apart' : 'feeds-shared', sizedFeeds(apart), '/', async (page, mode) => {
    const steps = [];
    const read = async () => {
      await frames(page);
      await frames(page);
      steps.push(await page.evaluate(() => ({
        lists: ['a', 'b', 'c', 'd'].map(id => {
          const list = document.querySelector(`[data-testid=${id}]`), box = list.getBoundingClientRect();
          const rows = [...list.querySelectorAll('button')].map(node => {
            const at = node.getBoundingClientRect();
            return [node.textContent, at.top - box.top, at.height];
          });
          return {box: [box.x, box.y, box.width, box.height], top: list.scrollTop, end: list.scrollHeight, rows};
        }),
        focus: document.activeElement.dataset.testid ?? '',
        page: [scrollY, document.documentElement.scrollHeight],
      })));
      return steps.at(-1);
    };
    const click = name => page.getByRole('button', {name, exact: true}).evaluate(node => node.click());
    const heights = seen => seen.lists.map(({box}) => box[3]);
    // Every row that the window of a list shows is mounted, and most of the others are not.
    const whole = seen => seen.lists.forEach(({box, rows}) => {
      expect(rows.length).toBeLessThan(80);
      if (box[3] === 0) return;
      const shown = rows.filter(([, top, height]) => top + height > 0 && top < box[3]);
      expect(shown.length).toBeGreaterThanOrEqual(Math.floor(box[3] / 44));
      expect(Math.min(...shown.map(([, top]) => top))).toBeLessThanOrEqual(0);
    });
    await page.setViewportSize({width: 800, height: 720});
    expect(heights(await read())).toEqual([0, 340, 132, 100]);
    await click('Open');
    const opened = await read();
    expect(heights(opened)).toEqual([300, 280, 132, 100]);
    whole(opened);
    await scrollTo(page, 'a', 900);
    await scrollTo(page, 'b', 3000);
    await scrollTo(page, 'd', 5000);
    await page.getByTestId('b70').focus();
    const moved = await read();
    expect(moved.lists.map(({top}) => top)).toEqual([900, 3000, 0, 5000]);
    whole(moved);
    await page.keyboard.press('Enter');
    await click('Grow');
    const grown = await read();
    expect(heights(grown)).toEqual([200, 180, 132, 100]);
    expect(grown.focus).toBe('b70');
    whole(grown);
    await page.setViewportSize({width: 800, height: 900});
    const taller = await read();
    expect(heights(taller)).toEqual([200, 270, 132, 100]);
    whole(taller);
    await click('Close');
    expect(heights(await read())[0]).toBe(0);
    await click('Open');
    whole(await read());
    await click('Reveal');
    const revealed = await read();
    expect([revealed.lists[0].top, revealed.lists[2].top]).toEqual([200 * 44, 251 * 44 - 132]);
    whole(revealed);
    await page.evaluate(() => scrollTo(0, 500));
    expect((await read()).page[0]).toBe(500);
    windowed[mode] ??= steps;
    expect(steps).toEqual(windowed[mode]);
  });

published('a saved router captures focus and scroll before deferred commands', 'saved-router', `routes nav:
  tab home "/" render=build
  tab about "/about" render=build
component App:
  state saved = nav
  state note = "first"
  state title = ""
  action preview:
    saved = select(nav, "about")
  action visit(leave: bool):
    if leave:
      nav = saved
      focus("field")
      scrollBy("box", 0, 90)
      title = note
  view:
    column:
      button "Preview" press=preview
      button "Visit" press=visit(true)
      input id="field" aria-label="Note" bind=note
      text title testId="title"
      scroll id="box" height=100:
        column height=1200:
          text "List"
`, '/', async page => {
  await frames(page);
  const result = await page.evaluate(() => {
    const box = document.getElementById('box');
    const [preview, visit] = document.querySelectorAll('button');
    const entry = navigation.currentEntry;
    box.scrollTop = 314;
    let searches = 0;
    for (const method of ['querySelector', 'querySelectorAll']) {
      const query = document.body[method].bind(document.body);
      document.body[method] = selector => {
        const found = query(selector);
        if (found === box || Array.from(found ?? []).includes(box)) searches++;
        return found;
      };
    }
    preview.focus();
    preview.click();
    const previewSearches = searches;
    visit.focus();
    visit.click();
    const {focus, scroll} = entry.getState();
    return {previewSearches, searches, opener: focus?.at(-1), key: visit.dataset.k,
      offset: scroll?.nodes[0]?.[2], active: document.activeElement.id, top: box.scrollTop, path: location.pathname};
  });
  expect(result.previewSearches).toBe(0);
  expect(result.searches).toBeGreaterThan(0);
  expect(result.key).toBeTruthy();
  expect(result.opener).toBe(result.key);
  expect(result.offset).toBe(314);
  expect(result.active).toBe('field');
  expect(result.top).toBe(90);
  expect(result.path).toBe('/about');
  expect(await text(page, 'title')).toBe('first');
});

const shelf = readFileSync(new URL('./routes/split-widths.contract', import.meta.url), 'utf8');
const positions = (page, ...values) => page.locator('[data-testid$="-scroll"]:visible').evaluateAll((nodes, offsets) =>
  nodes.map((node, i) => {
    if (offsets.length) node.scrollTop = offsets[i];
    return node.scrollTop;
  }), values);

async function openBook(page, home, shelf) {
  await page.setViewportSize({width: 1024, height: 760});
  await frames(page);
  expect(await positions(page, home, shelf)).toEqual([home, shelf]);
  await press(page, 'Open');
  await frames(page);
}

for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`opening a third column keeps both lists in place in ${engine}`, 'split-push', shelf, '/shelf', async page => {
    await openBook(page, 80, 160);
    expect(await positions(page)).toEqual([80, 160, 0]);
  }, [], {}, engine);
}

published('the first link records a visible inert box before the route script loads', 'cold-inert', `routes nav:
  home "/" render=build
  book "/book/:id" render=request
component App:
  state locked = true
  action unlock:
    locked = false
  view:
    column:
      scroll height=160 inert=locked testId="list":
        text "List" height=900 min-height=900
      if top(nav).name == "home":
        link "Open" href=path("book", "one")
        button "Unlock" press=unlock
      else:
        text "Book" testId="book"
`, '/', async page => {
  const list = page.getByTestId('list');
  await frames(page);
  expect(await list.evaluate(node => (node.scrollTop = 220, node.scrollTop))).toBe(220);
  await page.getByRole('link', {name: 'Open'}).click();
  await page.getByTestId('book').waitFor();
  await list.evaluate(node => { node.scrollTop = 0; });
  await page.goBack();
  const unlock = page.getByRole('button', {name: 'Unlock'});
  await unlock.waitFor();
  await frames(page);
  expect(await list.evaluate(node => node.scrollTop)).toBe(0);
  await unlock.evaluate(button => button.click());
  await frames(page);
  expect(await list.evaluate(node => node.scrollTop)).toBe(220);
});

const backShelf = shelf
  .replace('component App:', 'component App:\n  action close:\n    nav = back(nav)')
  .replace('    column:', '    column:\n      button "Back" press=close');

function readingList(split) {
  const panel = 'ListPanel(show=top(nav).name != "book")';
  return `routes nav:
  home "/" ${split ? 'split Home width=200 minWidth=350' : 'Home'} render=build:
    shelf "/shelf" Shelf render=build:
      book "/book" Book render=build
component App:
  view:
    main position="relative" height=400:
      ${split ? '' : panel}
      outlet
component Home:
  view:
    ${split ? panel : 'text "Home"'}
component Shelf:
  action open:
    nav = push(nav, "/book")
  view:
    column:
      button "Open" press=open
      text "Shelf"
component ListPanel(show: bool):
  state locked = false
  action toggle:
    locked = !locked
  view:
    column:
      button "Toggle" press=toggle
      if show:
        column inert=locked:
          scroll height=180 overflow="auto" testId="list":
            text "List" height=900 min-height=900
component Book:
  view:
    text "Book" testId="book"
`;
}

for (const engine of ['chromium', 'firefox', 'webkit']) {
  for (const direct of [true, false]) {
    const mode = direct ? 'direct link' : 'without Navigation API';
    published(`app Back keeps the live lists in ${engine} (${mode})`, 'app-back', backShelf, direct ? '/book' : '/shelf', async page => {
      if (!direct) {
        await page.addInitScript(() => Object.defineProperty(window, 'navigation', {value: undefined}));
        await page.reload();
        expect(await page.evaluate(() => !!window.navigation)).toBe(false);
        await openBook(page, 50, 100);
      } else await frames(page);
      expect(await positions(page, 120, 220, 320)).toEqual([120, 220, 320]);
      await press(page, 'Back');
      await frames(page);
      expect(await positions(page)).toEqual([120, 220]);
    }, [], {}, engine);
  }

  for (const split of [true, false]) {
    published(`Back restores a visible inert list in ${engine} (split=${split})`, 'locked-' + split, readingList(split), '/shelf', async page => {
      const list = page.getByTestId('list');
      await frames(page);
      expect(await list.evaluate(node => (node.scrollTop = 220, node.scrollTop))).toBe(220);
      await press(page, 'Toggle');
      expect(await list.evaluate(node => [node.checkVisibility(), node.parentElement.inert,
        !!node.closest('[data-route-top=false]')])).toEqual([true, true, split]);
      await press(page, 'Open');
      await page.getByTestId('book').waitFor();
      expect(await list.count()).toBe(0);
      await page.goBack();
      await list.waitFor();
      await frames(page);
      expect(await list.evaluate(node => [node.parentElement.inert, node.scrollTop])).toEqual([true, 0]);
      // Release the panel without a pointer or key taking over the pending restore.
      await page.getByRole('button', {name: 'Toggle'}).evaluate(button => button.click());
      await frames(page);
      expect(await list.evaluate(node => node.scrollTop)).toBe(220);
    }, [], {}, engine);
  }

  test(`hash history restores the detail beside both live columns in ${engine}`, async () => {
    const {site} = publish('split-hash', shelf, '--embed', '--history', 'hash');
    const browser = await suiteBrowser(engine);
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      const url = 'https://site.example/';
      await page.route(url + '**', route => route.request().url().endsWith('index.js')
        ? route.fulfill({path: join(site, 'index.js')})
        : route.fulfill({contentType: 'text/html', body: '<!doctype html><a href="/shelf">Outside</a><div id="host"></div>'}));
      await page.goto(url + '#/shelf');
      await page.evaluate(async () => { (await import('/index.js')).mount(document.querySelector('#host')); });
      await openBook(page, 50, 100);
      expect(await positions(page, 120, 220, 320)).toEqual([120, 220, 320]);
      await page.goBack();
      await page.getByTestId('book-scroll').waitFor({state: 'hidden'});
      await frames(page);
      expect(await positions(page)).toEqual([120, 220]);
      await positions(page, 140, 240);
      await page.goForward();
      await page.getByTestId('book-scroll').waitFor();
      await frames(page);
      expect(await positions(page)).toEqual([140, 240, 320]);
      await page.getByRole('link', {name: 'Outside'}).click();
      expect(page.url()).toBe(url + 'shelf');
      expect(errors).toEqual([]);
    } finally { await browser.close(); }
  });
}

for (const action of ['history', 'waiting', 'replaced', 'hidden', 'fallback', 'fallback-hidden']) {
  const engines = action === 'history' ? ['chromium', 'firefox', 'webkit'] : ['chromium'];
  for (const engine of engines) published(`Back keeps live columns in ${engine} (${action})`, 'split-back', shelf, '/shelf', async page => {
    if (action.startsWith('fallback')) {
      await page.addInitScript(() => Object.defineProperty(window, 'navigation', {value: undefined}));
      await page.reload();
      expect(await page.evaluate(() => !!window.navigation)).toBe(false);
    }
    await openBook(page, 50, 100);
    expect(await positions(page, 120, 220, 320)).toEqual([120, 220, 320]);
    const list = page.getByTestId('shelf-scroll');
    const hidden = action.endsWith('hidden');
    if (hidden) await list.evaluate(node => { node.parentElement.style.visibility = 'hidden'; });
    if (action === 'replaced') await list.evaluate(node => {
      navigation.addEventListener('currententrychange', () => node.replaceWith(node.cloneNode(true)), {once: true});
    });
    await page.goBack();
    await frames(page);
    if (hidden) {
      await list.evaluate(node => { node.parentElement.style.visibility = ''; });
      await frames(page);
    }
    const restored = hidden || action === 'replaced';
    expect(await positions(page)).toEqual([120, restored ? 100 : 220]);
    if (restored || action === 'fallback') return;
    await positions(page, 140, 240);
    if (action === 'waiting') await page.addStyleTag({content: '[data-testid=book-scroll] > * { display: none !important }'});
    await page.goForward();
    await frames(page);
    expect(await positions(page)).toEqual([140, 240, action === 'waiting' ? 0 : 320]);
    if (action === 'waiting') {
      expect(await positions(page, 160, 260, 0)).toEqual([160, 260, 0]);
      await page.goBack();
      await frames(page);
      expect(await positions(page)).toEqual([160, 260]);
    }
  }, [], {}, engine);
}
