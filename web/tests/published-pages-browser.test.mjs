import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {doubled, heading, publishedPages, requested, rows, sections, tabbed} from './support/published-pages.mjs';

const {newPage, publish, published, holdScripts} = publishedPages();

const depth = '      text `Depth ${depth(nav)}`';
const repeated = `        for i in range(3) key=i:
          text \`\${count}\` testId="row"`;
const boxed = `        column:\n${repeated.replaceAll(/^/gm, '  ')}`;
const mark = `component Mark(words: string):
  view:
    text words testId="row"
`;
for (const [what, name, source, before, after] of [
  ['a loop', 'request-loop', requested + sections(depth, boxed), ['0', '0', '0'], ['1', '1', '1']],
  ['tabs', 'request-tabs', doubled(tabbed(requested) + sections(depth, '        text `${double}` testId="row"')),
    ['0'], ['2']],
  ['a component', 'request-component', requested + sections(depth,
    '        Mark(words="still")\n        Mark(words=`${count}`)') + mark, ['still', '0'], ['still', '1']],
]) published(`a link shows its page on a site with a request-rendered route, a depth and ${what}`,
  name, source, '/',
  async page => {
    await page.getByRole('link', {name: 'Second'}).click();
    await heading(page, 'Second');
    expect(await rows(page)).toEqual(before);
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(after);
    await page.getByRole('link', {name: 'Home'}).click();
    await heading(page, 'Home');
    expect(new URL(page.url()).pathname).toBe('/');
  });

published('typed text stays in its component when the one before it goes',
  'typed-components', tabbed(requested).replace(' render=request', '') + sections('', `${boxed}
        if count == 0:
          Entry()
        Entry()`) + `component Entry():
  view:
    column:
      input aria-label="Entry"
`, '/second',
  async page => {
    const fields = page.getByRole('textbox');
    await fields.nth(0).fill('first');
    await fields.nth(1).fill('second');
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(['1', '1', '1']);
    expect(await fields.evaluateAll(nodes => nodes.map(node => node.value))).toEqual(['second']);
  });

// The compiler inlines a component with one use.
const still = `component Still():
  view:
    text "beside" testId="row"
`;
published('a loop over fixed values keeps the components beside its text',
  'tab-loop', tabbed(requested).replace(' render=request', '') + sections(`      column:
        for i in range(3) key=i:
          text \`\${count}\` testId="row"
          Still()
          Still()`, '') + still, '/',
  async page => {
    await page.getByRole('button', {name: 'Next'}).click();
    await page.getByTestId('count').filter({hasText: '1'}).waitFor();
    expect(await rows(page)).toEqual(Array(3).fill(['1', 'beside', 'beside']).flat());
  });

published('loops on a site with tabs keep one selected row and the components after them',
  'tab-selection', tabbed(requested).replace(' render=request', '') + sections(`      column:
        for i in range(size) key=i:
          text (count == i ? "Selected" : "Other") testId="choice"
      column:
        for i in range(size) key=i:
          text (count == i ? "Selected" : "Other")
        Still()
        Still()`, '').replace('  action next', '  state size = 5\n  action next') + still, '/',
  async page => {
    const selected = async () => (await page.getByTestId('choice').allTextContents())
      .flatMap((text, i) => text === 'Selected' ? [i] : []);
    expect(await rows(page)).toEqual(['beside', 'beside']);
    for (const [i, name] of ['Second', 'Home', null].entries()) {
      await page.getByRole('button', {name: 'Next'}).click();
      expect(await selected()).toEqual([i + 1]);
      if (!name) break;
      await page.getByRole('link', {name}).click();
      await heading(page, name);
    }
  });

published('a press stays on the page that a link from a request-rendered route opened',
  'request-return', requested + sections('', repeated), '/second',
  async page => {
    await page.getByRole('link', {name: 'Home'}).click();
    await heading(page, 'Home');
    const entries = await page.evaluate(() => history.length);
    await page.getByRole('button', {name: 'Next'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=count]')?.textContent === '1');
    expect(new URL(page.url()).pathname).toBe('/');
    expect(await page.evaluate(() => history.length)).toBe(entries);
  });

published('scroll document lets the window scroll the page under its header',
  'page-scroll', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  box "/box" render=build
  notfound render=build

component App:
  state place = 300
  action follow(url: string):
    nav = go(nav, url)
  action further:
    place = 700
  action nudge:
    scrollBy("home", 0, 50)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            header appearance="none" height=60 testId="bar":
              link "Detail" href="/detail"
              link "Box" href="/box"
            scroll document id="home" flex=1 min-height=0:
              button "Nudge" press=nudge
              for i in range(100) key=i:
                text \`Home \${i}\` height=20
        if e.name == "detail":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            scroll document scrollTop=place flex=1 min-height=0 testId="detail":
              button "Further" press=further
              for i in range(100) key=i:
                text \`Detail \${i}\` height=20
        if e.name == "box":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            scroll flex=1 min-height=0 testId="box":
              for i in range(100) key=i:
                text \`Box \${i}\` height=20
`, '/',
  async page => {
    const at = y => page.waitForFunction(y => Math.abs(scrollY - y) < 1, y);
    const bar = () => page.getByTestId('bar').evaluate(node => node.getBoundingClientRect().top);
    const open = name => page.getByRole('link', {name}).click();
    // The key scrolls in steps, which would go on after the next move.
    const still = page.evaluate(() =>
      new Promise(done => addEventListener('scrollend', () => done(scrollY), {once: true})));
    await page.keyboard.press('PageDown');
    expect(await still).toBeGreaterThan(300);
    expect(await bar()).toBe(0);
    await page.getByRole('button', {name: 'Nudge'}).evaluate(node => node.scrollIntoView());
    await at(0);
    await page.getByRole('button', {name: 'Nudge'}).click();
    await at(50);
    await page.evaluate(() => scrollTo(0, 500));
    await page.getByRole('link', {name: 'Box'}).evaluate(node => node.focus());
    await page.evaluate(() => new Promise(requestAnimationFrame));
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await open('Detail');
    await at(300);
    // The page behind takes no space in the document.
    expect(await page.getByTestId('detail').evaluate(node => node.getBoundingClientRect().top)).toBe(-300);
    // The session places a new visit in the next frame.
    await page.evaluate(() => new Promise(requestAnimationFrame));
    await page.getByRole('button', {name: 'Further'}).evaluate(node => node.click());
    await at(700);
    await page.evaluate(() => scrollTo(0, 900));
    await page.goBack();
    await at(500);
    await page.goForward();
    await at(900);
    await page.goBack();
    await open('Box');
    await at(0);
    expect(await page.evaluate(() => document.documentElement.scrollHeight - innerHeight)).toBe(0);
    expect(await page.getByTestId('box').evaluate(node => node.scrollHeight > node.clientHeight)).toBe(true);
  });

// The lines are written out, since a page with enough of them starts another way in release.
const lines = pad => Array.from({length: 60}, (_, i) => `${pad}text "Line ${i}" height=20`).join('\n');
published('scroll document opens at its offset and measures a header that comes later',
  'page-offset', `component App:
  state shown = false
  action show:
    shown = true
  view:
    column height="100%":
      if shown:
        header appearance="none" height=60 testId="bar":
          text "Bar"
      scroll document scrollTop=300 flex=1 min-height=0 position="relative" z-index=2 background-color="#ffffff":
        if !shown:
          row height=60:
            text "Bar"
        button "Show" press=show
        column role="tabpanel" height=1200 overflow="hidden" testId="details":
          text "Details"
${lines('        ')}
`, '/',
  async page => {
    await page.waitForFunction(() => scrollY === 300);
    expect(await page.getByTestId('details').evaluate(node => node.offsetHeight)).toBe(1200);
    // The page keeps its height when the bar moves out of the scroller.
    await page.getByRole('button', {name: 'Show'}).evaluate(node => node.click());
    await page.waitForFunction(() =>
      getComputedStyle(document.documentElement).scrollPaddingTop === '60px');
    expect(await page.getByTestId('bar').evaluate(node =>
      node.contains(document.elementFromPoint(9, 9)))).toBe(true);
  });

published('scroll document measures its header when it replaces a box of its own size',
  'page-switch', `component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      header appearance="none" height=60:
        button "Show" press=show
      if shown:
        scroll document height=400:
          column height=2000:
            text "Page"
      else:
        column height=2000:
          text "Box"
`, '/',
  async page => {
    await page.getByRole('button', {name: 'Show'}).click();
    await page.waitForFunction(() =>
      getComputedStyle(document.documentElement).scrollPaddingTop === '60px');
  });

published('scroll document in a hidden tab leaves the shown page alone',
  'page-tabs', `component App:
  state tab = "one"
  state place = 0
  action other:
    tab = tab == "one" ? "two" : "one"
  action move:
    place = place + 200
  action nudge:
    scrollBy("one", 0, 50)
  view:
    column height="100%":
      for name in ["one", "two"] key=name:
        column role="tabpanel" flex=1 min-height=0 display=(tab == name ? "flex" : "none"):
          header appearance="none" height=(name == "one" ? 40 : 80):
            button "Other" press=other
            button "Nudge" press=nudge
          scroll document id=name flex=1 min-height=0 scrollTop=(name == "one" ? place : 0):
            button "Move" press=move
            for i in range(100) key=i:
              text \`Line \${i}\` height=20
`, '/',
  async page => {
    const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
    const bar = height => page.waitForFunction(height =>
      getComputedStyle(document.documentElement).scrollPaddingTop === height, height);
    await bar('40px');
    await press('Move');
    await page.waitForFunction(() => scrollY === 200);
    await press('Other');
    await bar('80px');
    await page.evaluate(() => scrollTo(0, 500));
    await press('Move');
    await press('Nudge');
    await page.evaluate(() => new Promise(requestAnimationFrame));
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await press('Other');
    await press('Nudge');
    await page.waitForFunction(() => scrollY === 550);
  });

published('scroll document stands still under a dialog and leaves a reload and a part to the browser',
  'page-dialog', `component App:
  state answers = 0
  action ask:
    showModal("ask")
  action answer:
    close("ask")
    answers = answers + 1
  view:
    column height="100%":
      header appearance="none" height=60:
        button "Ask" press=ask
        text \`\${answers}\` testId="answers"
      scroll document scrollTop=300 flex=1 min-height=0:
        column height=2000:
          text "Page"
        text "Part" id="part" height=20
        column height=1000:
          text "More"
      dialog id="ask" aria-label="Sure?" position="absolute" inset=0 margin="auto" width=300 height=200:
        button "Yes" press=answer
`, '/',
  async page => {
    const home = page.url();
    await page.waitForFunction(() => scrollY === 300);
    await page.evaluate(() => scrollTo(0, 500));
    await page.addInitScript(() => {
      const {get, set} = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop');
      Object.defineProperty(Element.prototype, 'scrollTop',
        {get, set(value) { window.wrote = value; set.call(this, value); }});
    });
    await page.reload();
    await page.waitForFunction(() => scrollY === 500);
    expect(await page.evaluate(() => window.wrote)).toBeUndefined();
    await page.goto('about:blank');
    await page.goto(`${home}#part`);
    await page.waitForFunction(() => document.getElementById('part').getBoundingClientRect().top === 60);
    expect(await page.evaluate(() => window.wrote)).toBeUndefined();
    await page.evaluate(() => scrollTo(0, 500));
    await page.getByRole('button', {name: 'Ask'}).click();
    await page.getByRole('button', {name: 'Yes'}).waitFor();
    await page.mouse.move(400, 500);
    await page.mouse.wheel(0, 300);
    await page.keyboard.press('PageDown');
    // A scroll that starts shows within two frames.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await page.getByRole('button', {name: 'Yes'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=answers]').textContent === '1');
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await page.mouse.wheel(0, 100);
    await page.waitForFunction(() => scrollY > 500);
  });

for (const [place, before, top] of [
  ['at the root', '', 0],
  ['in a plain box', `    view height="100%":
      header height=40:
        text "Top"
`, 40],
]) {
  const indent = before && '  ';
  published(`a short page that the window scrolls fills it ${place}`, `page-short-${top}`, `component App:
  view:
${before}${indent}    scroll document height="100%" display="flex" flex-direction="column" justify-content="center":
${indent}      text "Empty" testId="empty" height=20
`, '/',
  async page => {
    const middle = await page.evaluate(() => document.querySelector('[data-testid=empty]').getBoundingClientRect().top + 10);
    expect(middle).toBe(await page.evaluate(top => (innerHeight + top) / 2, top));
    expect(await page.evaluate(() => document.documentElement.scrollHeight - innerHeight)).toBe(0);
  });
}

published('scroll document in a modal visit is a box that the app can still move',
  'page-modal', `routes nav:
  home "/" render=build
  sheet "/sheet" render=build
  notfound render=build

component App:
  state place = 0
  state shown = false
  action follow(url: string):
    nav = go(nav, url)
  action leave:
    nav = back(nav)
  action show:
    shown = true
  action further:
    place = 300
  action nudge:
    scrollBy("sheet", 0, 50)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            if shown:
              header appearance="none" height=60:
                text "Bar"
            scroll document flex=1 min-height=0:
              button "Show" press=show
              link "Sheet" href="/sheet"
${lines('              ')}
        if e.name == "sheet":
          column navigationKey=\`\${e.id}\` navigationPresentation="modal" position="absolute" inset=0:
            scroll document id="sheet" testId="sheet" scrollTop=place flex=1 min-height=0:
              button "Nudge" press=nudge
              button "Further" press=further
              button "Leave" press=leave
${lines('              ')}
`, '/',
  async page => {
    const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
    const sheet = y => page.waitForFunction(y =>
      document.querySelector('[data-testid=sheet]').scrollTop === y, y);
    await press('Show');
    await page.waitForFunction(() =>
      getComputedStyle(document.documentElement).scrollPaddingTop === '60px');
    await page.evaluate(() => scrollTo(0, 400));
    await page.getByRole('link', {name: 'Sheet'}).evaluate(node => node.click());
    await sheet(0);
    // The session places a new visit in the next frame.
    await page.evaluate(() => new Promise(requestAnimationFrame));
    await press('Nudge');
    await sheet(50);
    await press('Further');
    await sheet(300);
    await press('Leave');
    await page.waitForFunction(() => scrollY === 400);
  });

// The second address is known only when the link is followed.
for (const [name, address] of [['', 'url'], [' of a chosen address', 'n > 0 ? "/about" : url']]) published(
  `a page under an overlay${name} keeps its place`, `page-overlay${name.length}`, `routes nav:
  feed "/" render=build
  photo "/photo/:id" render=request
  about "/about" render=build
  notfound render=build

component App:
  state n = 0
  state tab = "all"
  action follow(url: string):
    nav = go(nav, ${address})
  action count:
    n = n + 1
  action other:
    tab = tab == "all" ? "mine" : "all"
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "about":
        scroll document flex=1 min-height=0 inert=true:
          for i in range(100) key=i:
            text \`About \${i}\` height=20
      else:
        for name in ["all", "mine"] key=name:
          column role="tabpanel" display=(tab == name ? "flex" : "none"):
            scroll document height="100%" inert=(top(nav).name == "photo"):
              button \`Count \${n}\` press=count
              button "Other" press=other
              link "Photo" href="/photo/1"
              link "About" href="/about"
              for i in range(100) key=i:
                text \`Feed \${i}\` height=20
`, '/',
  async page => {
    const follow = name => page.getByRole('link', {name}).evaluate(node => node.click());
    const settle = (path, shown) => page.waitForFunction(([path, shown]) => location.pathname === path &&
      [...document.querySelectorAll(shown)].some(node => node.getClientRects().length), [path, shown])
      .then(() => page.evaluate(() => new Promise(done => requestAnimationFrame(() =>
        requestAnimationFrame(() => done(scrollY))))));
    const photo = () => settle('/photo/1', '[inert] button'), feed = () => settle('/', ':not([inert]) > button');
    await page.evaluate(() => scrollTo(0, 500));
    // About is inert too, but it is another page.
    await follow('About');
    expect(await settle('/about', '[inert]:not(:has(button))')).toBe(0);
    await page.goBack();
    expect(await feed()).toBe(500);
    await follow('Photo');
    expect(await photo()).toBe(500);
    await page.goBack();
    expect(await feed()).toBe(500);
    // The app shows its other feed without a move of the session.
    await page.getByRole('button', {name: 'Other'}).evaluate(node => node.click());
    await page.mouse.move(300, 300);
    await page.mouse.wheel(0, 200);
    await page.waitForFunction(() => scrollY === 700);
    await follow('Photo');
    expect(await photo()).toBe(700);
    // The first move of a document installs the session.
    await page.goto(new URL('/', page.url()).href);
    await page.evaluate(() => scrollTo(0, 300));
    await follow('Photo');
    expect(await photo()).toBe(300);
  });

published('a page whose code for links loads later keeps its place under an overlay', 'page-later', `routes nav:
  feed "/" render=build
  photo "/photo" render=build
  about "/about" render=build
  notfound render=build

component App:
  state filter = ""
  action edit(value: string):
    filter = value
  action follow(url: string):
    nav = go(nav, url)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "feed" || top(nav).name == "photo":
        scroll document height="100%" inert=(top(nav).name == "photo"):
          link "Photo" href="/photo"
          link "About" href="/about"
          input aria-label="Filter" value=filter input=edit
          for i in range(100) key=i:
            text \`Feed \${i}\` height=20
      elif top(nav).name == "about":
        scroll document height="100%":
          text "${'A page of this size gets a file of its own. '.repeat(30)}"
          for i in range(100) key=i:
            text \`About \${i}\` height=20
      else:
        text "Nothing here"
`, '/',
  async page => {
    await page.evaluate(() => scrollTo(0, 500));
    await page.getByRole('link', {name: 'Photo'}).evaluate(node => node.click());
    await page.waitForFunction(() => location.pathname === '/photo' && document.querySelector('[inert]'));
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await page.goBack();
    await page.waitForFunction(() => location.pathname === '/' && !document.querySelector('[inert]'));
    await page.getByRole('link', {name: 'About'}).evaluate(node => node.click());
    await page.getByText('About 0', {exact: true}).waitFor();
    await page.waitForFunction(() => scrollY === 0);
    await page.goBack();
    await page.getByRole('link', {name: 'About'}).waitFor();
    await page.waitForFunction(() => scrollY === 500);
  });

published('a photo that is open in another tab shows the top of the page under it', 'page-shared', `routes nav:
  tab home "/" render=build:
    photo "/photo" render=build
  tab news "/news" render=build
  notfound render=build

component App:
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = go(nav, url)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      row position="fixed" bottom=0 left=0 z-index=2:
        button "Home" press=pick("home")
        button "News" press=pick("news")
      scroll document height="100%" inert=(top(nav).name == "photo"):
        link "Photo" href="/photo"
        for i in range(100) key=i:
          text \`\${nav.tab == "news" ? "News" : "Feed"} \${i}\` height=20
`, '/',
  async page => {
    const photo = async from => {
      await page.mouse.move(300, 300);
      await page.mouse.wheel(0, from);
      await page.waitForFunction(top => scrollY === top, from);
      await page.getByRole('link', {name: 'Photo'}).evaluate(node => node.click());
      await page.waitForFunction(() => location.pathname === '/photo' && document.querySelector('[inert]'));
      return page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(scrollY)))));
    };
    expect(await photo(500)).toBe(500);
    await page.getByRole('button', {name: 'News'}).click();
    await page.getByText('News 0', {exact: true}).waitFor();
    await page.waitForFunction(() => scrollY === 0);
    expect(await photo(800)).toBe(0);
    expect(await page.getByText('Feed 0', {exact: true}).count()).toBe(1);
    // A photo that is not open yet opens over the page in view.
    await page.goto(new URL('/news', page.url()).href);
    expect(await photo(800)).toBe(800);
    expect(await page.getByText('News 0', {exact: true}).count()).toBe(1);
  });

published('keyed rows that read the address appear once',
  'address-rows', `routes nav:
  home "/" render=build
  item "/item/:id" render=build pages=["p1", "p2"]
component App:
  view:
    column:
      for i in [1, 2, 3] key=i:
        text top(nav).url testId="row" opacity=(top(nav).fragment == "dim" ? 0.5 : 1)
        Mark(words=top(nav).fragment)
        Mark(words="still")
      box overflow="hidden" height=20 scrollTop=10:
        text "A box that opens scrolled" height=80
component Mark(words: string):
  view:
    text words testId="mark"
`, '/item/p1',
  async (page, mode) => {
    const opacity = () => page.getByTestId('row')
      .evaluateAll(nodes => nodes.map(node => getComputedStyle(node).opacity));
    expect(await rows(page)).toEqual(['/item/p1', '/item/p1', '/item/p1']);
    if (mode === 'development') return; // Its session does not follow a new fragment.
    await page.evaluate(() => new Promise(done => {
      addEventListener('hashchange', done, {once: true});
      location.hash = 'dim';
    }));
    expect(await opacity()).toEqual(['0.5', '0.5', '0.5']);
    expect(await rows(page)).toEqual(['/item/p1', '/item/p1', '/item/p1']);
    expect(await page.getByTestId('mark').allTextContents())
      .toEqual(['dim', 'still', 'dim', 'still', 'dim', 'still']);
  });

published('components keep their place beside and inside a pointer condition',
  'pointer-places', `type Device = { pointer: string }
component App:
  resource device = exactViewport() as shape Device
  state count = 0
  action next:
    count = count + 1
  view:
    column:
      button "Next" press=next
      text "one" testId="row"
      text "two" testId="row"
      Mark(words="three")
      if device.pointer == "coarse":
        text "Tap"
      else:
        column:
          Mark(words="four")
          text "five" testId="row"
      Mark(words=\`six \${count}\`)
      Frame():
        text "ten" testId="row"
      Frame():
        text "eleven" testId="row"
component Frame:
  slot
  resource device = exactViewport() as shape Device
  view:
    column:
      if device.pointer == "coarse":
        text "Tap"
      else:
        column:
          text "seven" testId="row"
          text "eight" testId="row"
          text "nine" testId="row"
          children
` + mark, '/',
  async page => {
    const shown = count => ['one', 'two', 'three', 'four', 'five', `six ${count}`,
      'seven', 'eight', 'nine', 'ten', 'seven', 'eight', 'nine', 'eleven'];
    expect(await rows(page)).toEqual(shown(0));
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(shown(1));
  });

// The guard reads a list, which the page keeps in a cache of its script.
const guarded = field => `routes nav:
  home "/"
  private "/private"
    when drafts == [saved] else redirect home
  denied "/denied"
    when drafts == ["b"] else redirect home
component App:
  state draft = "a"
  state saved = "a"
  derive drafts = [draft]
  action keep:
    draft = saved
  view:
    column:
${field}      text drafts.join(",")
      if top(nav).name == "home":
        h1 "Home"
      if top(nav).name == "private":
        h1 "Private"
      if top(nav).name == "denied":
        h1 "Denied"
component Counter():
  state count = 0
  action add:
    count = count + 1
  view:
    button \`\${count}\` press=add
`;
for (const [what, name, field] of [
  ['a page whose components have state', 'guard-state', '      Counter()\n      Counter()\n'],
  ['a page with a field', 'guard-field', '      input blur=keep aria-label="Draft"\n'],
]) published(`a guard over a derived list opens and refuses ${what}`, name, guarded(field), '/private',
  async page => {
    await heading(page, 'Private');
    await page.goto(new URL('/denied', page.url()).href);
    await heading(page, 'Home');
  });

const follow = `  action follow(url: string):
    nav = go(nav, url)
`;
for (const [kind, name, {read = '', next = '', pages = '', plain}] of [
  ['', '', {}],
  [' that reads the router', '-router', {read: '        text nav.tab\n', next: ' ?next: string = ""'}],
  [' in an app without a navigate handler', '-plain', {plain: true, pages: '  article "/a/:slug" render=build pages=["intro"]\n'}],
]) published(`a guard decides every visit to a page${kind}`, `guard-visits${name}`, `routes nav:
  home "/" render=request
  private "/private" render=request
    when allowed else redirect login
  item "/item/:id"
    when allowed else redirect login
${pages}  login "/login"${next} render=request
component App:
  state allowed = false
  state count = 0
  action allow:
    allowed = true
  action leave:
    allowed = false
  action add:
    count = count + 1
${plain ? '' : follow}  view:
    column${plain ? '' : ' navigationKey=`${top(nav).id}` navigate=follow'}:
      if top(nav).name == "home":
        h1 "Home"
        button \`Add \${count}\` press=add
        button "Allow" press=allow
      if top(nav).name == "private":
        h1 "Private"
${read}      if top(nav).name == "item":
        h1 "Item"
        button "Leave" press=leave
${read}      if top(nav).name == "login":
        h1 "Login"
        button "Allow" press=allow
      text \`Count \${count}\`
      link "Open" href="/private"
      link "Show" href="/item/7"
`, '/',
  async page => {
    const origin = page.url();
    const button = name => page.getByRole('button', {name}).click();
    const link = name => page.getByRole('link', {name}).click();
    const refused = async () => {
      await heading(page, 'Login');
      expect(await page.getByRole('heading').allTextContents()).toEqual(['Login']);
      expect(new URL(page.url()).pathname).toBe('/login');
    };
    const home = async () => {
      await page.goto(new URL('/', page.url()).href);
      // The page follows links itself once this module is there.
      if (await page.evaluate("typeof regionPress === 'string'")) await page.evaluate('import(regionPress).then(() => {})');
      await button('Add 0');
    };
    for (const path of ['/private', '/item/7', '/private#part']) {
      // A document is loaded each time, also where only the fragment differs.
      await page.goto('about:blank');
      await page.goto(new URL(path, origin).href);
      await refused();
    }
    if (next) expect(page.url()).toEndWith('/login?next=%2Fprivate%23part');
    await home();
    await link('Open');
    await refused();
    await page.goBack();
    await heading(page, 'Home');
    await link('Show');
    await refused();
    await button('Allow');
    await link('Open');
    await heading(page, 'Private');
    await page.getByText('Count 1', {exact: true}).waitFor();
    await link('Show');
    await heading(page, 'Item');
    await page.goBack();
    await heading(page, 'Private');
    await page.goForward();
    await heading(page, 'Item');
    await button('Leave');
    await refused();
    await page.goBack();
    expect(await page.getByRole('heading', {name: /Private|Item/}).count()).toBe(0);
    await page.evaluate(() => {
      const home = navigation.entries().find(entry => new URL(entry.url).pathname === '/');
      return navigation.traverseTo(home.key).finished.then(() => {});
    });
    await heading(page, 'Home');
    await page.getByText('Count 1', {exact: true}).waitFor();
    // The guard turns before the page that it names was ever shown.
    await home();
    await button('Allow');
    await link('Show');
    await heading(page, 'Item');
    await button('Leave');
    await refused();
    await page.getByText('Count 1', {exact: true}).waitFor();
  });

published('a measured list is the only box, and the app places it', 'manual-list', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state seen = 0
  action follow(url: string):
    nav = go(nav, url)
  action see:
    seen = seen + 1
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        h1 "Home"
        link "Detail" href="/detail"
        button \`Seen \${seen}\` press=see
        list virtualized=true height=200 estimated-item-height=30 scroll-restoration="manual" testId="own":
          for i in range(500) key=i:
            text \`Card \${i}\`
      if top(nav).name == "detail":
        h1 "Detail"
`, '/',
  async page => {
    const place = () => page.getByTestId('own').evaluate(node => node.scrollTop);
    await page.getByTestId('own').evaluate(node => { node.scrollTop = 3000; });
    await page.getByText('Card 0', {exact: true}).waitFor({state: 'detached'});
    await page.getByRole('link', {name: 'Detail'}).click();
    await heading(page, 'Detail');
    await page.goBack();
    await page.getByText('Card 0', {exact: true}).waitFor();
    expect(await place()).toBe(0);
  });

published('a wheel on a box that the app places leaves a waiting feed its place', 'manual-late', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state ready = false
  action follow(url: string):
    nav = go(nav, url)
  action fill:
    ready = true
  view:
    column height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        row overflow-x="auto" width=300 height=60 flex-shrink=0 scroll-restoration="manual" testId="own":
          for i in range(30) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
        button "Fill" press=fill
        scroll flex=1 min-height=0 testId="feed":
          if ready:
            for i in range(100) key=i:
              text \`Line \${i}\` height=20
      if top(nav).name == "detail":
        link "Home" href="/"
`, '/',
  async page => {
    const own = page.getByTestId('own'), feed = page.getByTestId('feed');
    const fill = () => page.getByRole('button', {name: 'Fill'}).evaluate(node => node.click());
    await fill();
    await page.getByText('Line 99', {exact: true}).waitFor({state: 'attached'});
    await feed.evaluate(node => { node.scrollTop = 400; });
    await page.reload();
    await own.hover();
    await page.mouse.wheel(150, 0);
    await page.waitForFunction(() => document.querySelector('[data-testid=own]').scrollLeft === 150);
    await fill();
    await page.waitForFunction(() => document.querySelector('[data-testid=feed]').scrollTop === 400);
    expect(await own.evaluate(node => node.scrollLeft)).toBe(150);
  });

// Three windows of one app. A window whose guard refuses a tab resets itself and tells the others
// with a message; a window that hears of it sends none, or they would go on for ever.
for (const [what, name, types, declarations, signOut] of [
  ['with a tab that is always refused', 'reset-refused', '', '  derive allowed = "no" == "yes"\n', ''],
  ['with a session on a server', 'reset-session', `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/now"
source endSession() -> Session:
  method "POST"
  url "https://session.invalid/out"
`, `  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
    refreshes session
  derive allowed = session.signedIn
`, '    send ended = endSession()\n'],
]) published(`a sign-out in one window of an app ${what} ends in the others`, name, `${types}routes nav:
  tab home "/" render=request
  tab account "/account" render=request
    when allowed else redirect login
  login "/login" render=request
component App:
${declarations}  action follow(url: string):
    nav = go(nav, url)
  action out:
${signOut}    nav = reset(nav, "/login")
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      text \`Allowed \${allowed}\`
      button "Sign out" press=out
`, '/', async page => {
  const context = page.context(), url = new URL('/', page.url()).href;
  let signedIn = true;
  await context.route('https://session.invalid/**', route => {
    signedIn &&= !route.request().url().endsWith('/out');
    return route.fulfill({json: {signedIn}, headers: {'access-control-allow-origin': '*'}});
  });
  await context.addInitScript(() => {
    const {postMessage} = BroadcastChannel.prototype;
    window.sent = window.heard = 0;
    window.rounds = new BroadcastChannel('rounds');
    window.rounds.onmessage = () => { window.heard++; };
    BroadcastChannel.prototype.postMessage = function (...message) {
      if (this !== window.rounds) window.sent++;
      return postMessage.apply(this, message);
    };
  });
  const windows = [], opens = types ? 'home' : 'login';
  // What each window has sent since the last reading. A window hears a round after everything that
  // was sent before it, so the answers to that are out before the next round.
  const sent = async () => {
    for (let round = 0; round < 3; round++) {
      for (const window of windows) await window.evaluate(() => { window.rounds.postMessage(0); });
      for (const window of windows) await window.waitForFunction(count => window.heard >= count, windows.length - 1);
      for (const window of windows) await window.evaluate(() => { window.heard = 0; });
    }
    return Promise.all(windows.map(window => window.evaluate(() => {
      const count = window.sent;
      window.sent = 0;
      return count;
    })));
  };
  for (let i = 0; i < 3; i++) {
    const window = i ? await context.newPage() : page;
    windows.push(window);
    await window.goto(url);
    await heading(window, opens);
    await window.getByText(`Allowed ${!!types}`, {exact: true}).waitFor();
    expect((await sent()).slice(0, i)).toEqual(Array(i).fill(0));
  }
  await page.getByRole('button', {name: 'Sign out'}).click();
  await page.getByText('Allowed false', {exact: true}).waitFor();
  for (const window of windows) await heading(window, 'login');
  const [first, ...others] = await sent();
  expect(first).toBeGreaterThan(0);
  expect(others).toEqual([0, 0]);
});

published('Back puts a box where it was, unless the app places it',
  'manual-place', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state place = 100
  action follow(url: string):
    nav = go(nav, url)
  action first:
    place = 0
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        h1 "Home"
        link "Detail" href="/detail"
        button "First card" press=first
        row overflow-x="auto" width=300 testId="kept":
          for i in range(20) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
        row overflow-x="auto" width=300 scrollLeft=place scroll-restoration="manual" testId="own":
          for i in range(20) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
      if top(nav).name == "detail":
        h1 "Detail"
        link "Home" href="/"
`, '/',
  async page => {
    const boxes = ['kept', 'own'].map(id => page.getByTestId(id));
    const places = () => Promise.all(boxes.map(box => box.evaluate(node => node.scrollLeft)));
    for (const box of boxes) await box.evaluate(node => { node.scrollLeft = 500; });
    await page.getByRole('link', {name: 'Detail'}).click();
    await heading(page, 'Detail');
    await page.goBack();
    await heading(page, 'Home');
    await page.waitForFunction(() =>
      document.querySelector('[data-testid=kept]').scrollLeft === 500);
    expect(await places()).toEqual([500, 100]);
    await page.getByRole('button', {name: 'First card'}).click();
    await page.waitForFunction(() =>
      document.querySelector('[data-testid=own]').scrollLeft === 0);
  });

// A release page of this size takes its published elements as they are in the first patch.
const trusted = (state, view) => `
routes nav:
  home "/" render=build:
    item "/item" render=build
  other "/other" render=build
  thing "/things/:id"
  notfound render=build

component App:
${state}
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      link "Item" href="/item"
      link "Other" href="/other"
${view}
${Array.from({length: 45}, (_, i) => `      text "Paragraph ${i}"`).join('\n')}
`;

published('a reloaded page shows the stack of its history entry', 'reloaded-stack', trusted(
  '  derive deep = nav.tabs.some(tab => tab.stack.length > 2)',
  `      button "Back" press=follow("/") disabled=(!deep)
      column aria-label=(deep ? "Deep" : "Shallow"):
        for tab in nav.tabs key=tab.name:
          for visit in tab.stack key=visit.id:
            text visit.name testId="page"
      row overflow-x="auto" width=300 testId="box":
        text "Wide" width=900 flex-shrink=0`), '/', async page => {
  await page.getByRole('link', {name: 'Item'}).click();
  await page.waitForURL('**/item');
  await page.getByRole('link', {name: 'Other'}).click();
  await page.waitForURL('**/other');
  const shown = async () => ({
    back: await page.getByRole('button', {name: 'Back'}).isEnabled(),
    label: await page.locator('[aria-label=Deep]').count(),
    pages: await page.getByTestId('page').allTextContents(),
    scrolled: await page.getByTestId('box').evaluate(node => node.scrollLeft),
  });
  // The arrival first puts the box of the new page at its start.
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  const deep = {back: true, label: 1, pages: ['home', 'item', 'other'], scrolled: 200};
  await page.getByTestId('box').evaluate(node => { node.scrollLeft = 200; });
  expect(await shown()).toEqual(deep);
  // The page keeps its published elements: a person can already have focused one.
  await page.addInitScript(() => document.addEventListener('readystatechange', () => {
    document.querySelector('a').published = true;
    document.querySelector('[data-testid=page]').published = true;
  }, {once: true}));
  await page.reload();
  await page.waitForFunction(() => document.querySelector('[data-testid=box]').scrollLeft);
  expect(await shown()).toEqual(deep);
  expect(await page.evaluate(() => [document.querySelector('a').published,
    document.querySelector('[data-testid=page]').published])).toEqual([true, true]);
});

published('a reloaded page keeps what was typed before it started', 'reloaded-draft', trusted(
  `  state draft = ""
  action edit(value: string):
    draft = value`,
  `      input value=draft input=edit aria-label="Draft" placeholder="Draft"
      text draft testId="draft"
      text top(nav).name testId="page"`), '/', async page => {
  await page.getByRole('link', {name: 'Item'}).click();
  await page.waitForURL('**/item');
  const start = holdScripts();
  try {
    await page.reload({waitUntil: 'commit'});
    await page.getByLabel('Draft').pressSequentially('typed');
  } finally {
    start();
  }
  await page.waitForLoadState();
  await page.getByLabel('Draft').pressSequentially('!');
  await page.waitForFunction(() => document.querySelector('[data-testid=draft]').textContent === 'typed!');
  expect(await page.getByTestId('page').textContent()).toBe('item');
});

published('a page opens with what its view reads of the address', 'opened-address', trusted(
  '  state first = top(nav).url',
  `      text \`\${first} \${searchParam(top(nav), "q")} \${top(nav).fragment}\` testId="address"
      if top(nav).name == "thing":
        text top(nav).params.id testId="part"`), '/other', async (page, mode) => {
  const shown = async path => {
    await page.goto(new URL(path, page.url()).href);
    return [await page.getByTestId('address').textContent(), ...await page.getByTestId('part').allTextContents()];
  };
  for (const [path, ...text] of [['/other', '/other  '], ['/item#part', '/item  part'],
    ['/other?q=blue', '/other?q=blue blue '], ['/things/42', '/things/42  ', '42'],
    ['/no/such/page', '/no/such/page  ']]) {
    expect(await shown(path), mode).toEqual(text);
  }
});

// A document is published with its route's own view. The page that a guard names adopts none of it.
const many = Array.from({length: 60}, (_, i) => i);
// A page of this length that reads from a server starts in steps.
const longest = Array.from({length: 1200}, (_, i) => `      text "Row ${i}"\n`).join('');
for (const [what, name, render, view, read = '', types = ''] of [
  ['with many buttons', 'refused-buttons', 'client',
    '      h1 top(nav).name\n' + many.map(i => `      button "Row ${i}" press=open\n`).join('')],
  ['with many equal rows', 'refused-rows', 'request',
    '      h1 top(nav).name\n      button "Go" press=open\n' + many.map(i => `      text "Row ${i}"\n`).join('')],
  ['with other elements in the same places', 'refused-places', 'request', `      input aria-label="Note" value=note input=edit
      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        link "login" href="/"
`],
  ['with a server read and very many rows', 'refused-read', 'client', `      h1 top(nav).name
      for item in items key=item:
        text \`Item \${item}\`
${longest}`, '  resource items = loadItems() as shape number[] else empty()\n'],
  ...['', '      text page.navigationType\n'].map(reading => [
    `with a file for the view of the named page${reading && ' and a reading of the browser'}`,
    reading ? 'refused-file-reading' : 'refused-file', 'client', `${reading}      if top(nav).name == "home":
        h1 "home"
      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        h1 "login"
${many.slice(20).map(i => `        button "Field ${i} of the login page" press=save\n`).join('')}${many.map(i => `      text "Row ${i}"\n`).join('')}`,
    `${reading && '  resource page = exactPage() as shape Page\n'}  mutation saved as shape number[]
  action save:
    send saved = loadItems()
`, reading && 'type Page = { navigationType: string }\n']),
  // The state starts from the first reading of the browser, not from the empty one before it.
  ['with a component that keeps its first reading', 'refused-state', 'request', `      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        Reading(ready=page.navigationType != "")
component Reading(ready: bool):
  state initial = ready
  view:
    h1 (initial ? "login" : "early")
`, '  resource page = exactPage() as shape Page\n', 'type Page = { navigationType: string }\n'],
]) published(`a refused page ${what} leaves nothing behind`, name, `${types}${read.includes('loadItems') ? `source loadItems() -> number[]:
  url "https://items.invalid/items"
` : ''}routes nav:
  home "/" render=${render}
  private "/private" render=${render}
    when allowed else redirect login
  login "/login" render=${render}
component App:
  state allowed = false
  state note = ""
${read}  action edit(value: string):
    note = value
  action open:
    nav = go(nav, "/private")
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${view}`, '/private', async (page, mode) => {
  const main = page.locator('h1, a');
  const onlyLogin = async () => {
    await main.filter({hasText: 'login'}).waitFor();
    expect(await main.allTextContents()).toEqual(['login']);
    expect(new URL(page.url()).pathname).toBe('/login');
  };
  await onlyLogin();
  if (mode === 'development' || !name.startsWith('refused-file')) return;
  // The same visit while the login page's file fails to load once, and while the fragment changes
  // before that file arrives.
  for (const trouble of ['lost', 'moved']) {
    let met = false;
    await page.route('**/*.js', async route => {
      const response = await route.fetch();
      if (!met && (await response.text()).includes('Field 20 of the login page')) {
        met = true;
        if (trouble === 'lost') return route.abort();
        await page.evaluate(() => { location.hash = 'part'; });
      }
      return route.fulfill({response});
    });
    await page.goto(new URL('/private', page.url()).href);
    await onlyLogin();
    expect(met).toBe(true);
    await page.unroute('**/*.js');
  }
});

published('a guard reads the fragment of a link on a page with a small script', 'guard-link-part', `routes nav:
  home "/" render=request
  invite "/invite" render=request
    when fragment(top(nav)) != "" else redirect home
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      h1 top(nav).name
      if top(nav).name == "home":
        button \`Count \${count}\` press=more
        link "Invite" href="/invite#ticket"
      if top(nav).name == "invite":
        text fragment(top(nav))
        text nav.tab
`, '/', async (page, mode) => {
  // A development page has its whole script at once. Its guard is asked before the visit has a fragment.
  if (mode === 'development') return;
  await page.getByRole('button', {name: 'Count 0'}).click();
  await page.getByRole('button', {name: 'Count 1'}).waitFor();
  await page.getByRole('link', {name: 'Invite'}).click();
  await heading(page, 'invite');
  await page.getByText('ticket', {exact: true}).waitFor();
  expect(page.url()).toEndWith('/invite#ticket');
});

published('a page beside a guarded one knows its depth and fragment', 'guard-depth', `routes nav:
  constructor "/" render=request
  item "/item/:id" render=request
  private "/private" render=request
    when "no" == "yes" else redirect constructor
component App:
  view:
    text \`Depth \${depth(nav)} at \${fragment(top(nav))}\`
`, '/item/7#one', async page => {
  await page.getByText('Depth 2 at one', {exact: true}).waitFor();
  await page.evaluate(() => { location.hash = 'two'; });
  await page.getByText('Depth 2 at two', {exact: true}).waitFor();
  await page.goto(new URL('/private', page.url()).href);
  await page.getByText(/^Depth 1 at/).waitFor();
});

for (const [what, name, home, article] of [
  ['in a branch of their own', 'guard-documents', 'if top(nav).name == "home"', 'elif top(nav).name == "article"'],
  ['in the other branch of the live pages', 'guard-documents-else', 'if top(nav).name != "article"', 'else'],
]) published(`a guarded page beside documents with Markdown ${what}`, name, `routes nav:
  home "/" render=build
  article "/a/:slug" render=build pages=["first", "second"]
  recipe "/r/:slug" render=build pages=["one"]
  private "/private" render=client
    when allowed else redirect home
component App:
  state allowed = true
  state count = 0
  action leave:
    allowed = false
  action more:
    count = count + 1
  view:
    column:
      ${home}:
        h1 top(nav).name
        if top(nav).name == "recipe":
          button \`Count \${count}\` press=more
        if top(nav).name == "private":
          button "Leave" press=leave
      ${article}:
        text(top(nav).params.slug, markup="markdown")
${article === 'else' ? '' : `      else:
        h1 top(nav).name
        if top(nav).name == "recipe":
          button \`Count \${count}\` press=more
        if top(nav).name == "private":
          button "Leave" press=leave
`}`, '/private', async page => {
  await heading(page, 'private');
  await page.getByRole('button', {name: 'Leave'}).click();
  await heading(page, 'home');
  await page.goto(new URL('/r/one', page.url()).href);
  await page.getByRole('button', {name: 'Count 0'}).click();
  await page.getByRole('button', {name: 'Count 1'}).waitFor();
});

published('a guard that reads the fragment decides with it', 'guard-fragment', `routes nav:
  home "/" render=request
  invite "/invite" render=request
    when fragment(top(nav)) != "" else redirect home
component App:
  view:
    h1 top(nav).name
`, '/invite#ticket', async page => {
  await heading(page, 'invite');
  await page.goto(new URL('/invite', page.url()).href);
  await heading(page, 'home');
});

for (const [what, name, routes, path] of [
  ['the first page also decides the pages that open above it', 'guard-first', `  home "/" render=request
    when "no" == "yes" else redirect login
  detail "/detail" render=request`, '/detail'],
  ['the first page also decides a fixed page above it', 'guard-first-fixed', `  home "/" render=request
    when "no" == "yes" else redirect login
  detail "/detail" render=build`, '/detail'],
  ['the first page also decides the page for unknown addresses', 'guard-missing', `  home "/" render=request
    when "no" == "yes" else redirect login
  notfound render=build`, '/404.html'],
  ['the first page of a tab also decides the other tabs', 'guard-tab', `  tab detail "/" render=request
  tab account "/account" render=request
    when "no" == "yes" else redirect login`, '/'],
  ['a page above a tab that stands on another page decides', 'guard-nested-tab', `  section "/section" render=build
    tab home "/" render=request
      detail "/detail" render=client
        when "no" == "yes" else redirect login`, '/detail'],
]) published(`a guard on ${what}`, name, `routes nav:
${routes}
  login "/login" render=request
component App:
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "First" href="/"
`, path, async page => {
  await heading(page, 'login');
  expect(new URL(page.url()).pathname).toBe('/login');
});

for (const [what, history, guard, initial, from, shown, to] of [
  ['leaves the address around it alone', 'memory', '"no" == "yes"', '/private', '/around#part', 'login', '/around#part'],
  ['does not take the fragment around it for its own', 'memory', 'fragment(top(nav)) != ""', '/private', '/around#part', 'login', '/around#part'],
  ['reads the fragment of the address it was given', 'memory', 'fragment(top(nav)) != ""', '/private#part', '/around', 'private', '/around'],
  ['reads the fragment of its address in the hash', 'hash', 'fragment(top(nav)) != ""', '/', '/around#/private#part', 'private', '/around#/private#part'],
  ['changes the address it owns', 'document', '"no" == "yes"', '/private', '/private#part', 'login', '/login?next=%2Fprivate%23part'],
]) test(`a guard of an embedded app ${what}`, async () => {
  const {site} = publish('guard-embed', `routes nav:
  home "/"
  private "/private"
    when ${guard} else redirect login
  login "/login"
    ?next: string = ""
component App:
  view:
    column:
      h1 top(nav).name
`, '--embed', '--history', history);
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request => {
    const {pathname} = new URL(request.url);
    return pathname.endsWith('.js') ? new Response(Bun.file(join(site, pathname))) :
      new Response(`<div id="host"></div><script type="module">import {mount} from '/index.js';
mount(document.getElementById('host'), {initialUrl: '${initial}'});</script>`, {headers: {'content-type': 'text/html'}});
  }});
  const page = await newPage();
  try {
    await page.goto(new URL(from, server.url).href);
    await heading(page, shown);
    expect(page.url()).toBe(new URL(to, server.url).href);
  } finally {
    await page.close();
    server.stop(true);
  }
}, 120000);

// A release gives each of these routes a file of its own, so a reloaded page has one of them.
published('Back after a reload loads the route of the visit it goes to', 'split-back', `
routes nav:
  tab home "/" render=build:
    detail "/items/:id" render=request
  tab other "/other"
  notfound

component App:
  state count = 0
  action add:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      button "Add" press=add
      text \`\${count}\` testId="count"
      text top(nav).id testId="visit"
      link "Other" href="/other"
      link "Item" href="/items/3"
      link "Next" href="/items/4"
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=\`\${visit.id}\`:
            if visit.name == "home":
              h1 "Home pane"
            if visit.name == "detail":
              h1 \`Item \${visit.params.id}\`
            if visit.name == "other":
              h1 "Other pane"
`, '/', async (page, mode) => {
  if (mode === 'release') expect(await page.locator('script[type=importmap]').count()).toBe(1);
  const read = id => page.getByTestId(id).textContent();
  const back = () => page.evaluate(() => { history.back(); });
  const forward = () => page.evaluate(() => { history.forward(); });
  const follow = async (name, title) => {
    await page.getByRole('link', {name}).click();
    await heading(page, title);
  };
  await follow('Item', 'Item 3');
  const visit = await read('visit');
  await follow('Next', 'Item 4');
  await page.reload();
  await page.getByRole('button', {name: 'Add'}).click();
  await back();
  await heading(page, 'Item 3');
  // The recorded visit comes back. A link to the same address would open another one.
  expect([await read('visit'), await read('count')]).toEqual([visit, '1']);
  await forward();
  await heading(page, 'Item 4');
  // A link starts the whole runtime, which has not loaded the first visit either.
  await page.reload();
  await follow('Other', 'Other pane');
  await back();
  await heading(page, 'Item 4');
  await back();
  await heading(page, 'Item 3');
  await back();
  await heading(page, 'Home pane');
  // The script that watches the history comes after the page.
  await page.reload({waitUntil: 'commit'});
  await forward();
  await heading(page, 'Item 3');
  await page.reload({waitUntil: 'commit'});
  await back();
  await heading(page, 'Home pane');
  await forward();
  await heading(page, 'Item 3');
  await page.reload();
  await page.route('**/regions/**', route => route.abort());
  await back();
  await heading(page, 'Home pane');
});
