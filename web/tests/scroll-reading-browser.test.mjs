import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {press, publishedPages, text} from './support/published-pages.mjs';

const {newPage, publish, published} = publishedPages();

published('an action reads and moves what scrolls', 'scroll-reading', `component App:
  state heard = ""
  state read = ""
  state shut = false
  state whole = ""
  action hear(x: number, y: number):
    heard = \`\${x} \${y}\`
  action hearPage(x: number, y: number, e: ScrollEvent):
    heard = \`\${x} \${y}\`
    whole = \`\${e.scrollLeft} \${e.scrollTop} \${e.scrollWidth} \${e.scrollHeight} \${e.clientWidth} \${e.clientHeight}\`
  action look(id: string):
    read = (match scrollMetrics(id) { case some(m) => \`\${m.scrollLeft} \${m.scrollTop} \${m.scrollWidth} \${m.scrollHeight} \${m.clientWidth} \${m.clientHeight}\`, case none => "none" })
  action down:
    scrollBy(0, 200)
  action end:
    scrollBy(0, 99999)
  action shutBox:
    shut = !shut
  view:
    column height="100%":
      scroll document id="page" flex=1 min-height=0 scroll=hearPage:
        row position="sticky" top=0 background-color="Canvas":
          for id in ["page", "box", "rows", "title", "gone"] key=id:
            button \`Read \${id}\` press=look(id)
          button "Down" press=down
          button "End" press=end
          button "Shut" press=shutBox
          Picker(listId="rows", active=300)
          Picker(listId="title", active=1)
          Picker(listId="box", active=30)
        text heard testId="heard"
        text read testId="read" height=20
        text whole testId="whole" height=20
        text "A title" id="title"
        scroll id="box" height=100 scroll=hear display=(shut ? "none" : "block"):
          for i in range(40) key=i:
            text \`Line \${i}\` height=20
        list virtualized=true id="rows" height=200 estimated-item-height=20 scroll=hear:
          for i in range(4000) key=i:
            row height=20 testId="row":
              text \`Row \${i}\`
        for i in range(60) key=i:
          text \`Below \${i}\` height=20

component Picker(listId: string, active: number):
  action reveal:
    scrollIntoView(listId, active, block="nearest")
  view:
    button \`Reveal in \${listId}\` press=reveal
`, '/',
  async (page, mode) => {
    const text = id => page.getByTestId(id).textContent();
    const press = name => page.getByRole('button', {name, exact: true}).evaluate(node => node.click());
    const read = async id => { await press(`Read ${id}`); return await text('read'); };
    const rows = () => page.getByTestId('row').count();
    const scroll = async (id, top) => {
      await page.evaluate(([id, top]) => (id === 'page' ? window : document.getElementById(id)).scrollTo(0, top), [id, top]);
      await page.waitForFunction(top => document.querySelector('[data-testid=heard]').textContent === `0 ${top}`, top);
    };
    const sizes = id => page.evaluate(id => {
      const node = id === 'page' ? document.scrollingElement : document.getElementById(id);
      return ['scrollLeft', 'scrollTop', 'scrollWidth', 'scrollHeight', 'clientWidth', 'clientHeight'].map(name => node[name]).join(' ');
    }, id);
    for (const [id, top] of [['box', 110], ['rows', 120], ['page', 130]]) {
      await scroll(id, top);
      const mounted = await rows();
      expect(await read(id)).toBe(await sizes(id));
      expect(await text('read')).toStartWith(`0 ${top} `);
      expect(await rows()).toBe(mounted);
    }
    expect(await text('whole')).toBe(await sizes('page'));
    expect(Number((await read('rows')).split(' ')[3])).toBe(80000);
    expect(await read('title')).toBe('none');
    expect(await read('gone')).toBe('none');
    await press('Shut');
    expect(await read('box')).toBe('none');
    await press('Shut');

    const box = () => page.locator('#box').evaluate(node => node.scrollTop);
    const kept = await box();
    await press('Down');
    await page.waitForFunction(() => scrollY === 330);
    await press('End');
    await page.waitForFunction(() => Math.abs(scrollY + innerHeight - document.documentElement.scrollHeight) < 1);
    expect(await box()).toBe(kept);

    const warnings = [];
    page.on('console', message => message.type() === 'warning' && warnings.push(message.text()));
    await press('Reveal in rows');
    await page.getByText('Row 300', {exact: true}).waitFor();
    expect(warnings).toEqual([]);
    await press('Reveal in title');
    await press('Reveal in box');
    await page.evaluate(() => new Promise(done => requestAnimationFrame(done)));
    expect(warnings.map(text => text.split('.')[0])).toEqual(
      mode === 'development' ? ['scrollIntoView: title has no row 1', 'scrollIntoView: box has no row 30'] : []);
    expect(await box()).toBe(kept);
  });

// The rows are shorter than their estimate, so the end of the list moves up as they are measured.
published('focus on a kept last row ends with the row in the port', 'kept-end', `component App:
  state kept = ""
  action jump:
    kept = "row-1000"
    focus("row-1000")
  view:
    column:
      button "Jump" press=jump
      list id="rows" testId="rows" virtualized=true height=320 estimated-item-height=40 keep-mounted=[kept]:
        for n in range(1000) key=\`row-\${n + 1}\`:
          row id=\`row-\${n + 1}\` testId=\`row-\${n + 1}\` tabindex=-1 height=26:
            text \`Row \${n + 1}\`
`, '/', async page => {
  await press(page, 'Jump');
  await page.waitForFunction(() => {
    const list = document.querySelector('#rows'), row = document.querySelector('#row-1000');
    return row && document.activeElement === row && list.scrollTop > 0
      && Math.abs(list.scrollTop + list.clientHeight - list.scrollHeight) < 1
      && Math.abs(row.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom) < 1;
  });
});

for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`a pinned reveal keeps DOM and Tab order across a gap in ${engine}`, 'pin-order', `component App:
  action reveal:
    scrollIntoView("strip", 200, inline="start", behavior="smooth")
  view:
    column width=390:
      button "Reveal" press=reveal
      list virtualized=true id="strip" display="flex" listStyle="none" height=96 estimated-item-width=96 keep-mounted=[999]:
        for n in range(1000) key=n:
          view width=96 height=96:
            input id=\`field-\${n}\` aria-label=\`Field \${n}\`
      input id="after" aria-label="After"
`, '/', async page => {
    const order = await page.locator('#field-999').evaluate(async last => {
      last.focus({preventScroll:true});
      // Move the band and pin the reveal target before the browser delivers the scroll.
      document.getElementById('strip').scrollLeft = 9600;
      document.querySelector('button').click();
      await Promise.resolve();
      return [...document.querySelectorAll('#strip input')].map(node => node.id);
    });
    expect(await page.evaluate(() => document.activeElement.id)).toBe('field-999');
    await page.keyboard.press('Tab');
    expect([order.slice(-2), await page.evaluate(() => document.activeElement.id)])
      .toEqual([['field-200', 'field-999'], 'after']);
  }, [], {}, engine);
}

published('an app whose only command moves the page keeps the move beside a new page', 'scroll-by', `routes nav:
  feed "/" render=build
  about "/about" render=build
  notfound render=build

component App:
  state heard = ""
  action hear(x: number, y: number):
    heard = \`\${x} \${y}\`
  state ends = 0
  action end:
    ends = ends + 1
  action down:
    scrollBy(0, 200)
  action open:
    nav = go(nav, "/about")
  action jump:
    nav = go(nav, "/about")
    scrollBy(0, 200)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\`:
      if top(nav).name == "feed":
        scroll document height="100%":
          button "Down" press=down
          button "Open" press=open
          button "Jump" press=jump
          for i in range(100) key=i:
            text \`Feed \${i}\` height=20
      else:
        scroll document height="100%" scroll=hear scrollend=end:
          text \`Ended \${ends}\` height=20
          text heard testId="heard" height=20
          scroll height=100 testId="inner" scroll=hear:
            for i in range(100) key=i:
              text \`Inner \${i}\` height=20
          for i in range(100) key=i:
            text \`About \${i}\` height=20
`, '/',
  async page => {
    const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
    const heard = text => page.waitForFunction(text => document.querySelector('[data-testid=heard]')?.textContent === text, text);
    await press('Down');
    await page.waitForFunction(() => scrollY === 200);
    // A page that opens at its start reports nothing.
    const end = page.evaluate(() => new Promise(done => addEventListener('scrollend', () => scrollY || done())));
    await press('Open');
    await end;
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await page.getByTestId('heard').textContent()).toBe('');
    await page.getByText('Ended 0', {exact: true}).waitFor();
    await page.goBack();
    await page.waitForFunction(() => scrollY === 200);
    await press('Jump');
    await heard('0 200');
    expect(await page.evaluate(() => scrollY)).toBe(200);
    // A box inside the page reports its own offset only.
    await page.getByTestId('inner').evaluate(node => { node.scrollTop = 40; });
    await heard('0 40');
    // One gesture down and back up ends where it began: the end halfway does not reach the page.
    const scroll = (top, halfway) => page.evaluate(([top, halfway]) => new Promise(done => {
      addEventListener('scrollend', event => {
        if (halfway) event.stopPropagation();
        requestAnimationFrame(() => requestAnimationFrame(done));
      }, {capture: true, once: true});
      scrollTo(0, top);
    }), [top, halfway]);
    const ended = async () => Number((await page.getByText(/^Ended/).textContent()).slice(6));
    await scroll(0);
    const before = await ended();
    await scroll(100, true);
    expect(await ended()).toBe(before);
    await scroll(0);
    expect(await ended()).toBe(before + 1);
    // A page that is not visible hears nothing.
    await page.locator('[data-exact-scroll-document]').evaluate(node => { node.style.visibility = 'hidden'; });
    await scroll(100);
    expect(await ended()).toBe(before + 1);
  });

// The browser that stops furthest from the end: 0.33 pixels before it with these rows.
published('a scroller at its end has no more below', 'scroll-end', `component App:
  state more = false
  state looks = 0
  action look:
    more = (match scrollMetrics("feed") { case some(m) => m.scrollTop + m.clientHeight < m.scrollHeight, case none => false })
    looks = looks + 1
  view:
    column:
      scroll id="feed" height=300 scrollend=look:
        for i in range(41) key=i:
          text \`Row \${i}\` height=20.34
      text \`\${more ? "More below" : "The end"} \${looks}\` testId="read"
`, '/',
  async page => {
    const scroll = async (top, read) => {
      await page.locator('#feed').evaluate((feed, top) => { feed.scrollTop = top; }, top);
      await page.getByText(read, {exact: true}).waitFor();
    };
    await scroll(100, 'More below 1');
    await scroll(9999, 'The end 2');
    const short = await page.locator('#feed').evaluate(feed => feed.scrollHeight - feed.clientHeight - feed.scrollTop);
    expect(short).toBeGreaterThan(0);
    await scroll(530, 'More below 3');
  }, [], {}, 'firefox');

published('a list that the window scrolls answers with the window', 'scroll-window-list', `component App:
  state read = ""
  action look:
    read = (match scrollMetrics("rows") { case some(m) => \`\${m.scrollLeft} \${m.scrollTop} \${m.scrollWidth} \${m.scrollHeight} \${m.clientWidth} \${m.clientHeight}\`, case none => "none" })
  view:
    view:
      row position="fixed" top=0 left=0 z-index=2:
        button "Read" press=look
        text read testId="read"
      column aria-hidden=true:
        list virtualized=true id="rows" display="block" max-height="none" estimated-item-height=20:
          for i in range(4000) key=i:
            row height=20:
              text \`Row \${i}\`
`, '/',
  async page => {
    await page.evaluate(() => scrollTo(0, 1300));
    await page.getByText('Row 65', {exact: true}).waitFor();
    await page.getByRole('button', {name: 'Read'}).evaluate(node => node.click());
    expect(await page.getByTestId('read').textContent()).toBe(await page.evaluate(() => {
      const node = document.scrollingElement;
      return [node.scrollLeft, 1300, node.scrollWidth, node.scrollHeight, node.clientWidth, node.clientHeight].join(' ');
    }));
  });

published('an overlay that replaces another page shows the top of the page under it', 'page-replaced', `routes nav:
  home "/" render=build:
    search "/search" render=build
    photo "/photo/:id" render=build pages=["1", "2"]
  notfound render=build

component App:
  state drawer = false
  action open:
    drawer = true
  action follow(url: string):
    nav = go(nav, url)
  action swap(url: string):
    drawer = false
    nav = replace(nav, url)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      column position="fixed" top=0 right=0 z-index=2:
        button "Photo 1" press=swap("/photo/1")
        button "Photo 2" press=swap("/photo/2")
        button "Drawer" press=open
      scroll document height="100%" inert=(top(nav).name == "photo" || drawer):
        link "Search" href="/search"
        link "Photo" href="/photo/1"
        for i in range(100) key=i:
          text \`\${top(nav).name == "search" ? "Result" : "Feed"} \${i}\` height=20
`, '/',
  async page => {
    const press = name => page.getByRole('button', {name}).click();
    const link = name => page.getByRole('link', {name}).evaluate(node => node.click());
    const wheel = async (by, to) => {
      await page.mouse.move(300, 300);
      await page.mouse.wheel(0, by);
      await page.waitForFunction(top => scrollY === top, to);
    };
    const settled = async path => {
      await page.waitForFunction(path => location.pathname === path, path);
      return page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(scrollY)))));
    };
    // The results are covered by the photo, or already by their own drawer.
    for (const drawer of [false, true]) {
      await link('Search');
      await page.getByText('Result 0', {exact: true}).waitFor();
      await wheel(800, 800);
      if (drawer) {
        await press('Drawer');
        await page.waitForFunction(() => document.querySelector('[inert]'));
      }
      await press('Photo 1');
      expect(await settled('/photo/1')).toBe(0);
      await page.goBack();
      await page.waitForFunction(() => location.pathname === '/' && !document.querySelector('[inert]'));
    }
    // Another photo over the same feed leaves the feed where it is.
    await wheel(500, 500);
    await link('Photo');
    expect(await settled('/photo/1')).toBe(500);
    await press('Photo 2');
    expect(await settled('/photo/2')).toBe(500);
    // Also in a document that opened with the overlay.
    await page.goto(new URL('/photo/1', page.url()).href);
    await page.evaluate(() => scrollTo(0, 300));
    await press('Photo 2');
    expect(await settled('/photo/2')).toBe(300);
  });

// `windowLists` is also a name in the script of a page that windows a list.
const named = placed => `component App:
  state read = ""
  state shown = false
  action look:
    read = (match scrollMetrics("feed") { case some(m) => \`\${m.scrollTop} \${m.scrollHeight}\`, case none => "none" })
  action reveal:
    scrollIntoView("feed", 30, block="start", behavior="instant")
  action seen(e: IntersectionObserverEntry):
    shown = shown || e.isIntersecting
  view:
    column:
      text shown.toString() testId="shown"
      button "Reveal" press=reveal
      button "Look" press=look
      text read testId="read"
      text "Named" id="windowLists"
      list id="feed" virtualized=true height=120 estimated-item-height=40:
        for i in range(60) key=i:
          row height=40 ${placed}:
            text \`Row \${i}\` intersect=seen
`;
for (const [name, placed] of [['every-row', 'position="relative" top=0'], ['window', '']])
  published(`an element of the app named windowLists hides no list (${name})`, `named-${name}`, named(placed), '/',
    async (page, mode) => {
      expect(await page.locator('[data-k=window-rail]').count()).toBe(name === 'window' ? 1 : 0);
      await page.waitForFunction(() => document.querySelector('[data-testid=shown]').textContent === 'true');
      await press(page, 'Reveal');
      await press(page, 'Look');
      await page.waitForFunction(() => document.querySelector('[data-testid=read]').textContent === '1200 2400');
      if (mode === 'development') expect(await page.evaluate(() => {
        const host = document.body.sessionHost;
        return host.revealRow(document.querySelector('#feed'), '30');
      })).toEqual(name === 'window' ? true : expect.stringContaining('no virtualized list'));
    });

test('a command in a mount without a shadow root finds the elements of that mount', async () => {
  const source = `type Port = { visibleKeys: number[] }
type Seen = { scroll: Port? }
component App:
  state read = ""
  resource seen = exactGeometry("feed", threshold=0.5) as shape Seen
  action by:
    scrollBy("feed", 0, 200)
  action look:
    read = (match scrollMetrics("feed") { case some(m) => m.scrollTop.toString(), case none => "none" })
  action row:
    scrollIntoView("feed", 30, block="start", behavior="instant")
  action tail:
    scrollIntoView("tail", block="start")
  action enter:
    focus("tail")
  action ask:
    showModal("confirm")
  action dismiss:
    close("confirm")
  view:
    column:
      button "By" press=by
      button "Look" press=look
      button "Row" press=row
      button "Tail" press=tail
      button "Enter" press=enter
      text read testId="read"
      text (match seen.scroll { case some(p) => p.visibleKeys.join(","), case none => "none" }) testId="seen"
      list id="feed" testId="feed" virtualized=true height=120 estimated-item-height=40:
        for i in range(60) key=i:
          row height=40:
            text i.toString()
      scroll height=60 testId="box":
        column:
          view height=300
          button "End" id="tail"
      button "Ask" press=ask
      dialog id="confirm" testId="confirm" aria-label="Confirm":
        button "Dismiss" press=dismiss
`;
  for (const flags of [['--embed'], ['--embed', '--dev']]) {
    const {site} = publish('mounts', source, ...flags);
    const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request =>
      new URL(request.url).pathname === '/index.js' ? new Response(Bun.file(join(site, 'index.js')))
        : new Response(`<!doctype html><div id="ex1-feed"></div><div id="a"></div><div id="b"></div><script type="module">
          // The ids of the mounts then start with "ex1-" and "ex2-".
          Math.random = () => 0;
          const {mount} = await import('/index.js');
          for (const id of ['a', 'b']) mount(document.getElementById(id), {shadow: false});
        </script>`, {headers: {'content-type': 'text/html'}})});
    const page = await newPage(), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      await page.goto(server.url.href);
      const second = page.locator('#b');
      const shows = async (keys, top) => {
        await second.getByTestId('seen').getByText(keys, {exact: true}).waitFor();
        expect(await second.getByTestId('feed').evaluate(node => node.scrollTop)).toBe(top);
      };
      await shows('0,1,2', 0);
      await press(second, 'By');
      await shows('5,6,7', 200);
      await press(second, 'Look');
      expect(await text(second, 'read')).toBe('200');
      await press(second, 'Row');
      await shows('30,31,32', 1200);
      await press(second, 'Tail');
      expect(await second.getByTestId('box').evaluate(node => node.scrollTop)).toBeGreaterThan(200);
      await press(second, 'Enter');
      expect(await page.evaluate(() => document.querySelector('#b').contains(document.activeElement)
        && document.activeElement.textContent)).toBe('End');
      const open = () => page.getByTestId('confirm').evaluateAll(all => all.map(dialog => dialog.open));
      await press(second, 'Ask');
      expect(await open()).toEqual([false, true]);
      await press(second, 'Dismiss');
      expect(await open()).toEqual([false, false]);
      const first = page.locator('#a');
      expect(await text(first, 'seen')).toBe('0,1,2');
      for (const id of ['feed', 'box']) expect(await first.getByTestId(id).evaluate(node => node.scrollTop), id).toBe(0);
      expect(errors).toEqual([]);
    } finally {
      await page.context().close();
      server.stop(true);
    }
  }
}, 120000);

published('a geometry reading follows its condition', 'geometry-condition', `type Size = { width: number, height: number }
type Box = { size: Size? }
type Edges = { top: number }
type Controller = { insets: Edges? }
type Chain = { entries: Controller[]? }
type Port = { visibleKeys: number[] }
type Seen = { scroll: Port? }
component App:
  state open = false
  resource box = exactGeometry("card") as shape Box when open
  resource chain = exactNativeChain("card") as shape Chain when open
  resource seen = exactGeometry("rows", threshold=0.5) as shape Seen when open
  action toggle:
    open = !open
  view:
    column id="card":
      text \`\${current(box)} \${current(chain)} \${current(seen)}\` testId="current"
      button "Toggle" press=toggle
      list id="rows" virtualized=true height=80 estimated-item-height=40:
        for i in range(9) key=i:
          row height=40:
            text i.toString()
`, '/', async page => {
  const shows = text => page.getByTestId('current').getByText(text, {exact: true}).waitFor();
  await shows('false false false');
  for (const text of ['true true true', 'false false false', 'true true true']) {
    await press(page, 'Toggle');
    await shows(text);
  }
});
