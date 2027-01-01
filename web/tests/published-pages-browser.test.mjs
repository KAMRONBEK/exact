import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {modalPresenter} from './support/modal-presenter.mjs';
import {foreignForms} from './support/foreign-forms.mjs';
import {doubled, heading, press, prose, publishedPages, requested, rows, sections, tabbed} from './support/published-pages.mjs';

const {publish, published, holdScripts, newPage} = publishedPages(process.env.EXACT_WINDOW_BROWSER);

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
  state heard = 0
  state ends = 0
  state all = ""
  action follow(url: string):
    nav = go(nav, url)
  action further:
    place = 700
  action hear(x: number, y: number):
    heard = y
  action rest:
    ends = ends + 1
  action read:
    all = (match scrollMetrics("home") { case some(m) => \`\${m.scrollTop} \${m.scrollHeight > m.clientHeight}\`, case none => "none" })
  action nudge:
    scrollBy("home", 0, 50)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0:
            header appearance="none" height=140 testId="bar":
              link "Detail" href="/detail"
              link "Box" href="/box"
              button "Read" press=read
              text \`\${heard} \${ends}\` testId="heard"
              text all testId="all"
            scroll document id="home" flex=1 min-height=0 scroll=hear scrollend=rest:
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
    await page.waitForFunction(() => document.querySelector('[data-testid=heard]').textContent === `${scrollY} 1`);
    await page.getByRole('button', {name: 'Nudge'}).evaluate(node => node.scrollIntoView());
    await at(0);
    await page.getByRole('button', {name: 'Nudge'}).click();
    await at(50);
    await page.getByRole('button', {name: 'Read'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=all]').textContent === '50 true');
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

for (const [name, place, height, before, top] of [
  ['root', 'at the root', '100%', '', 0],
  ['root-dvh', 'at the root with a height of its own', '100dvh', '', 0],
  ['box', 'in a plain box', '100%', `    view height="100%":
      header height=40:
        text "Top"
`, 40],
]) {
  const indent = before && '  ';
  published(`a short page that the window scrolls fills it ${place}`, `page-short-${name}`, `component App:
  view:
${before}${indent}    scroll document height="${height}" display="flex" flex-direction="column" justify-content="center":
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

modalPresenter(published);

// The second address is known only when the link is followed.
for (const [name, address] of [['', 'url'], [' of a chosen address', 'n > 1 ? "/about" : url']]) published(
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
            header:
              button "Other" press=other
            scroll document height="100%" inert=(top(nav).name == "photo"):
              text "Top" height=600 min-height=600
              scroll height=300 overflow-x="auto":
                text "Side" height=300 width=3000 min-width=3000
              button \`Count \${n}\` press=count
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
    // Back will wait for the feed that was visible when the photo opened.
    await page.getByRole('button', {name: 'Other'}).click();
    await page.goBack();
    expect(await feed()).toBe(500);
    // A vertical wheel over the horizontal strip moves the document too.
    await page.mouse.move(300, name ? 150 : 500);
    await page.evaluate(() => {
      self.scrolled = new Promise(done => addEventListener('scroll', () => done(scrollY), {once: true}));
    });
    await page.mouse.wheel(0, 200);
    expect(await page.evaluate(() => self.scrolled)).toBe(700);
    // A change to the feed can retry a restore that is waiting for the hidden panel.
    await page.getByRole('button', {name: 'Count 0'}).evaluate(node => node.click());
    expect(await feed()).toBe(700);
    await follow('Photo');
    expect(await photo()).toBe(700);
    await page.goBack();
    expect(await feed()).toBe(700);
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
  state drawer = false
  action open:
    drawer = true
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = go(nav, url)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      row position="fixed" bottom=0 left=0 z-index=2:
        button "Home" press=pick("home")
        button "News" press=pick("news")
        button "Drawer" press=open
      scroll document height="100%" inert=(top(nav).name == "photo" || drawer && nav.tab == "home"):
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
    // A tab that left its own drawer open starts at the top too.
    await page.goto(new URL('/', page.url()).href);
    await page.getByRole('button', {name: 'Drawer'}).click();
    await page.getByRole('button', {name: 'News'}).click();
    await page.getByText('News 0', {exact: true}).waitFor();
    await page.mouse.wheel(0, 800);
    await page.waitForFunction(() => scrollY === 800);
    await page.getByRole('button', {name: 'Home'}).click();
    await page.getByText('Feed 0', {exact: true}).waitFor({state: 'attached'});
    expect(await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(scrollY)))))).toBe(0);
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

// A release gives each of these routes a file of its own, so a reloaded page has one of them.
published('a tab under a page has pages of its own', 'nested-tabs', `routes nav:
  section "/section" render=build Section:
    tab home "/" render=build Home:
      tab account "/account" render=build Account:
        detail "/detail" render=build Detail
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    column:
      text \`\${top(nav).name}, \${depth(nav)} in \${nav.tab}, \${nav.tabs.length} tabs\` testId="nav"
      button "Home tab" press=pick("home")
      button "Account tab" press=pick("account")
      outlet
component Section:
  view:
    text "Section"
component Home:
  view:
    text "Home"
component Account:
  view:
    text "Account"
component Detail:
  view:
    text "Detail"
`, '/', async page => {
  const shows = async (path, what) => {
    await page.waitForURL('**' + path);
    await page.getByText(what, {exact: true}).waitFor();
  };
  for (const [path, what] of [
    ['/section', 'section, 2 in home, 2 tabs'],
    ['/account', 'account, 1 in account, 2 tabs'],
    ['/detail', 'detail, 2 in account, 2 tabs'],
  ]) {
    await page.goto(new URL(path, page.url()).href);
    await shows(path, what);
  }
  // The pages of the outlet lie over the buttons.
  const press = name => page.getByRole('button', {name}).evaluate(button => button.click());
  await press('Home tab');
  await shows('/', 'home, 1 in home, 2 tabs');
  await press('Account tab');
  await shows('/detail', 'detail, 2 in account, 2 tabs');
});

const storefront = readFileSync(join(import.meta.dir, 'fixtures/storefront/app.contract'), 'utf8');
for (const path of ['/', '/order']) {
  published(`a press posts a form of another script before the first action on ${path}`, 'post-foreign-form',
    storefront, path, async page => {
      const address = page.url();
      for (const {press, markup} of foreignForms) {
        await page.goto(address);
        const posts = [], posted = page.waitForRequest(request => request.method() === 'POST');
        page.on('request', request => request.method() === 'POST' && posts.push(request.postData()));
        await page.evaluate(markup => document.body.insertAdjacentHTML('beforeend', markup), markup);
        await page.getByText(press, {exact: press === 'Send'}).click({position: {x: 2, y: 2}});
        await posted;
        await page.waitForLoadState();
        expect(posts, markup).toEqual(['order=one']);
        page.removeAllListeners('request');
      }
    });
  published(`a form that names the GET method opens its address before the first action on ${path}`, 'get-form',
    storefront, path, async page => {
      await page.evaluate(() => document.body.insertAdjacentHTML('beforeend',
        '<form action="/catering" method="get"><button>Send</button></form>'));
      await page.getByRole('button', {name: 'Send', exact: true}).click({noWaitAfter: true});
      await page.getByText('Catering Packages', {exact: true}).waitFor();
      expect(new URL(page.url()).pathname).toBe('/catering');
    });
  published(`Enter in a field can post through a button before the first action on ${path}`, 'post-field-form',
    storefront, path, async page => {
      const requests = [], posted = page.waitForRequest(request => request.method() === 'POST');
      page.on('request', request => requests.push(request.method()));
      await page.evaluate(() => {
        const form = document.createElement('form');
        form.action = '/catering';
        form.innerHTML = '<input aria-label="Order"><button formmethod="post">Send</button>';
        form.firstChild.name = 'order';
        document.body.append(form);
      });
      const field = page.getByRole('textbox', {name: 'Order', exact: true});
      await field.click();
      await field.pressSequentially('one');
      await field.press('Enter', {noWaitAfter: true});
      expect((await posted).postData()).toBe('order=one');
      expect(requests[0], 'typing loads no script that replaces the form').toBe('POST');
    });
  published(`a form with a field named form can post before the first action on ${path}`, 'post-named-form',
    storefront, path, async page => {
      const posted = page.waitForRequest(request => request.method() === 'POST');
      await page.evaluate(() => {
        const form = document.createElement('form');
        form.method = 'post';
        form.innerHTML = '<input name="form" value="order">';
        document.body.append(form);
        setTimeout(() => form.requestSubmit());
      });
      expect((await posted).postData()).toBe('form=order');
    });
}

published('a form can post after an action loads the session', 'post-awake-form', storefront, '/order', async page => {
  const cards = page.getByTestId('menu-card'), all = await cards.count();
  await page.getByTestId('cat-starters').click();
  await page.waitForFunction(all => document.querySelectorAll('[data-testid="menu-card"]').length < all, all);
  const posted = page.waitForRequest(request => request.method() === 'POST');
  await page.evaluate(() => {
    const form = document.createElement('form');
    form.action = '/catering';
    form.innerHTML = '<button formmethod="post" name="order" value="one">Send</button>';
    document.body.append(form);
    form.firstChild.click();
  });
  expect((await posted).postData()).toBe('order=one');
});

const column = '    column navigationKey="main" navigate=goTo:\n';
if (storefront.split(column).length !== 2) throw new Error('the storefront has another root');
published('a link in an app that loads the router later keeps the pages below', 'later-router',
  storefront.replace(column, column + '      text `${depth(nav)} in ${nav.tab}, ${nav.tabs.length} tabs`\n'),
  '/order', async page => {
    await page.getByText('2 in home, 1 tabs', {exact: true}).waitFor();
    await page.getByRole('link', {name: 'Catering', exact: true}).first().click();
    await page.waitForURL('**/catering');
    await page.getByText('3 in home, 1 tabs', {exact: true}).waitFor();
    await page.goBack();
    await page.waitForURL('**/order');
    await page.getByText('2 in home, 1 tabs', {exact: true}).waitFor();
  });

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

// Each page has a request of its own, so a release gives it a file with its view.
const pages = (routes, names) => `
routes nav:
${routes.map(route => `  ${route}`).join('\n')}

source lookup(name: string) -> string:
  url "https://requests.invalid/{name}"

component App:
  view:
    main:
      outlet
${names.map(name => `
component ${name}:
  state note = ""
  resource answer = lookup("${name}") as shape string
  view:
    column:
      h1 "${name}"
      link "To Search" href="/search"
      link "To About" href="/about"
      input bind=note aria-label="${name} note"
      text \`${name}: \${note}\`
      text answer`).join('\n')}
`;
const starts = async (page, name) => {
  await page.getByRole('textbox').fill('typed');
  await page.getByText(`${name}: typed`).waitFor();
};

// The first route stands under each route that names no parent.
for (const [path, name] of [['/search', 'Search'], ['/about', 'About']]) {
  published(`${path} starts above the first route`, `above-first-${name.toLowerCase()}`, pages([
    'home "/" Home', 'search "/search" Search:', '  about "/about" About',
  ], ['Home', 'Search', 'About']), path, async (page, mode) => {
    await starts(page, name);
    const files = await page.evaluate(() => performance.getEntriesByType('resource')
      .filter(entry => entry.name.includes('/regions/')).length);
    if (mode === 'release') expect(files).toBeGreaterThan(1);
  });
}

published('A page starts over the tab that its address names, and again after a reload',
  'above-tab', pages(['tab home "/" Home', 'tab search "/search" Search', 'about "/about" About'],
    ['Home', 'Search', 'About']), '/about?_context=%2Fsearch', async page => {
    await starts(page, 'About');
    await page.goto(new URL('/', page.url()).href);
    for (const name of ['About', 'Search']) {
      await page.getByRole('link', {name: `To ${name}`}).click();
      await heading(page, name);
    }
    await page.reload();
    await starts(page, 'Search');
    await page.evaluate(() => { history.back(); });
    await heading(page, 'About');
    await page.reload();
    await starts(page, 'About');
  });

published('A page that draws every tab keeps what is typed before it starts', 'above-every-tab', `
routes nav:
  tab home "/"
  tab search "/search"
  about "/about"

source lookup(name: string) -> string:
  url "https://requests.invalid/{name}"

component App:
${['home', 'search', 'about'].map(name => `  state note_${name} = ""`).join('\n')}
  resource answer = lookup(top(nav).name) as shape string
  view:
    main:
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
${['home', 'search', 'about'].map(name => `
          if visit.name == "${name}":
            column:
              h1 "${name}"
              input bind=note_${name} aria-label="${name} note"
              text \`${name}: \${note_${name}}\`
              text answer
${Array.from({length: 12}, (_, line) => `              text "Line ${line} of ${name}, so that its view repays a file of its own."`).join('\n')}`).join('\n')}
`, '/about', async page => {
    let open;
    const held = new Promise(done => { open = done; });
    await page.route('**/regions/**', async route => { await held; await route.continue(); });
    await page.reload({waitUntil: 'commit'});
    const note = page.getByRole('textbox', {name: 'about note'});
    await note.fill('early');
    open();
    await page.getByText('about: early').waitFor();
    expect(await note.inputValue()).toBe('early');
  });

// A page with little to run keeps its view asleep until a press, so its markup carries no keys.
// The first page and its continuation must give the same key to each copy of a link.
const docs = 'for slug in ["intro", "guide", "api"] key=slug:';
const anchor = 'link slug href=path("docs", slug)';
for (const [what, name, render, buttons, links = `${docs}
            column:
              ${anchor}`, extra = ''] of [
  ['a sleeping page', 'back-link-asleep', 'build pages=["intro", "guide", "api"]', 40],
  ['a page beside a request-rendered route', 'back-link-rows', 'request', 1],
  ['two loops under one parent', 'back-link-nested', 'request', 1, `for group in ["a", "b"] key=group:
            ${docs}
              ${anchor}`],
  ['a repeated slot', 'back-link-slot', 'request', 1, `${docs}
            Twice():
              ${anchor}`, `component Twice():
  slot
  view:
    column:
      children
      children`],
]) published(`every Back returns the focus to the link on ${what}`, name, `routes nav:
  home "/"
  docs "/docs/:slug" render=${render}
  notfound render=build
component App:
  state count = 0
  action add:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        h1 "Home"
${prose}
      if top(nav).name == "docs":
        h1 top(nav).params.slug
${Array.from({length: buttons}, (_, i) => `        button "Add ${i}" press=add`).join('\n')}
        text \`\${count}\`
        column:
          ${links}
${prose}
${extra}
`, '/docs/api',
  async page => {
    const link = name => page.getByRole('link', {name, exact: true}).last();
    for (let round = 0; round < 2; round++) {
      for (const name of ['intro', 'guide']) {
        await link(name).focus();
        await page.keyboard.press('Enter');
        await heading(page, name);
      }
      for (const name of ['guide', 'intro']) {
        await page.goBack();
        await page.waitForURL(url => url.pathname === (name === 'guide' ? '/docs/intro' : '/docs/api'));
        await link(name).and(page.locator(':focus')).waitFor();
      }
    }
  });

const articleBox = '        scroll height=300 overflow-y="auto" testId="box":';
const guide = (box, extra = '') => `routes nav:
  home "/"
  guide "/guide"
  notfound render=build
component App:
  state count = 0
  action add:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      button "Add" press=add
      text \`\${count}\`
      if top(nav).name == "home":
        h1 "Home"
        link "Install" href="/guide#install"
        link "Unavailable" href="/guide#closed"
      if top(nav).name == "guide":
        h1 "Guide"
${box}
          text "Before" height=1500 min-height=1500
${extra}
          h2 "Install" id="install"
          text "After" height=1500 min-height=1500
          column inert=true:
            h2 "Unavailable" id="closed"
`;

test('a fragment on a new document reaches the guide in its shadow root', async () => {
  const {site} = publish('shadow-guide', guide(articleBox), '--embed', '--element', 'guide-app', '--history', 'document');
  const page = await newPage();
  try {
    await page.route('http://127.0.0.1/guide', route => route.fulfill({contentType:'text/html',
      body:'<guide-app></guide-app><script type="module" src="/index.js"></script>'}));
    await page.route('http://127.0.0.1/index.js', route => route.fulfill({path:site + '/index.js'}));
    await page.goto('http://127.0.0.1/guide#install');
    await page.locator('#install').waitFor();
    await page.waitForFunction(() => {
      const part = document.querySelector('guide-app').shadowRoot.getElementById('install');
      const top = part.getBoundingClientRect().top;
      return top >= 0 && top < innerHeight;
    }, null, {timeout: 5000});
  } finally { await page.close(); }
}, 15000);

for (const [what, name, box] of [
  ['the box that holds it', 'part-in-box', articleBox],
  ['a box on a page with a deferred router', 'part-deferred', articleBox],
  ['the window beside a box', 'part-beside-box',
    '        scroll height=100 overflow-y="auto" testId="box":\n          text "Side" height=600 min-height=600\n        column:'],
]) published(`a link to a part of a page scrolls ${what}`, name,
  guide(box, name === 'part-deferred' ? prose.replaceAll(/^/gm, '  ') : ''), '/guide#install',
  async (page, profile) => {
    const frames = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    const shown = async () => {
      await frames();
      await page.waitForFunction(() => {
        const part = document.getElementById('install'), box = part?.closest('[data-testid=box]');
        const {top, bottom} = box?.getBoundingClientRect() ?? {top: 0, bottom: innerHeight};
        const at = part?.getBoundingClientRect().top;
        return at >= top - 1 && at < Math.min(bottom, innerHeight);
      });
    };
    await shown();
    await page.reload();
    await shown();
    await page.goto(new URL('/', page.url()).href);
    await page.getByRole('link', {name: 'Unavailable'}).click();
    await heading(page, 'Guide');
    await frames();
    expect(await page.evaluate(() => [scrollY, document.querySelector('[data-testid=box]').scrollTop])).toEqual([0, 0]);
    await page.goBack();
    await page.getByRole('link', {name: 'Install'}).click();
    await heading(page, 'Guide');
    await shown();
    if (box === articleBox) {
      await page.getByTestId('box').evaluate(node => node.scrollTop = 370);
      await page.goBack();
      await heading(page, 'Home');
      await page.goForward();
      await heading(page, 'Guide');
      const restored = () => page.waitForFunction(() => document.querySelector('[data-testid=box]').scrollTop === 370);
      await restored();
      await page.reload();
      await restored();
    }
    if (name === 'part-deferred' && profile === 'release') {
      // The reader scrolls before the router arrives on a second reload.
      await page.addInitScript(() => {
        const listen = navigation.addEventListener.bind(navigation);
        let listeners = 0;
        navigation.addEventListener = (name, ...args) => {
          if (name === 'navigate') window.routerLoaded = ++listeners === 2;
          listen(name, ...args);
        };
      });
      await page.route('**/regions/**', async route => {
        await page.getByTestId('box').evaluate(node => {
          node.dispatchEvent(new WheelEvent('wheel', {bubbles:true}));
          node.scrollTop = 200;
        });
        await route.continue();
      }, {times: 1});
      await page.reload();
      await page.waitForFunction(() => window.routerLoaded);
      await frames();
      expect(await page.getByTestId('box').evaluate(node => node.scrollTop)).toBe(200);
    }
  });

for (const [what, name, key, declared] of [
  ['a loop with a text key', 'again-text', '`${visit.id}`', ''],
  ['a loop with a number key', 'again-number', 'visit.id', ''],
  ['a declared pane', 'again-pane', '`${visit.id}`', ' navigationKey=`${visit.id}`'],
]) published(`Forward over two pages puts the box of a page in ${what} where it was`, name, `routes nav:
  home "/"
  second "/second"
  third "/third"
  notfound render=build
component App:
  action follow(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      link "Second" href="/second"
      link "Third" href="/third"
      for visit in stack(nav) key=${key}:
        column${declared} display=(visit.id == top(nav).id ? "flex" : "none"):
          h1 visit.name
          scroll height=200 overflow-y="auto" testId=visit.name:
            text "Tall" height=2000 min-height=2000
`, '/',
  async page => {
    for (const name of ['Second', 'Third']) {
      await page.getByRole('link', {name}).evaluate(link => link.click());
      await heading(page, name.toLowerCase());
    }
    // The page places its boxes in the frame after it opens. A scroll by script does not stop that.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    await page.getByTestId('third').evaluate(box => box.scrollTo({top: 400, behavior: 'instant'}));
    for (const [step, name] of [[-1, 'second'], [-1, 'home'], [2, 'third']]) {
      await page.evaluate(step => history.go(step), step);
      await heading(page, name);
    }
    await page.waitForFunction(() => document.querySelector('[data-testid=third]').scrollTop === 400);
  });

// The request that the document starts shares its URL reader with the page.
published('windows with different queries stay apart on a page that starts its request early', 'query-windows', `routes nav:
  home "/"
  item "/item" ?rev: string = "" identity window=reuse
  notfound render=build
source read(id: string) -> string:
  url "https://127.0.0.1:9/items/{id}"
component App:
  resource item = read("a") as shape string else empty()
  action show(rev: string):
    openWindow(path("item", rev=rev))
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "One" press=show("one")
      button "Two" press=show("two")
      text \`\${pending(item)}\`
`, '/',
  async page => {
    for (const rev of ['One', 'Two']) {
      const opened = page.context().waitForEvent('page');
      await press(page, rev);
      await (await opened).waitForURL(url => url.searchParams.get('rev') === rev.toLowerCase());
    }
  });

published('a password field shows its text and keeps its value and selection',
  'show-password', `component App:
  state shown = false
  state secret = ""
  state signedIn = false
  action signIn:
    signedIn = true
  action toggle:
    shown = !shown
  action edit(value: string):
    secret = value
  view:
    column:
      input autocomplete="username" aria-label="User"
      input type=(shown ? "text" : "password") autocomplete="current-password" value=secret input=edit submit=signIn aria-label="Password"
      if signedIn:
        text "Signed in"
      button (shown ? "Hide" : "Show") press=toggle
`, '/',
  async page => {
    const field = page.getByLabel('Password');
    const read = () => field.evaluate(node => [node.type, node.value, node.selectionStart, node.selectionEnd]);
    const paired = () => field.evaluate(node => !!node.form && node.form === document.querySelector('[autocomplete=username]').form);
    const original = await field.elementHandle();
    expect(await paired()).toBe(true);
    await field.pressSequentially('hunter2');
    await field.evaluate(node => node.setSelectionRange(2, 4));
    for (const [name, type] of [['Show', 'text'], ['Hide', 'password']]) {
      await page.getByRole('button', {name}).click();
      expect(await read()).toEqual([type, 'hunter2', 2, 4]);
      expect(await paired()).toBe(true);
    }
    expect(await field.evaluate((node, first) => node === first, original)).toBe(true);
    await field.press('Enter');
    await page.getByText('Signed in').waitFor();
  });

published('each call of a component draws its own shapes and redraws them alone', 'shared-drawing', `component App:
  view:
    column:
      Dial(name="First", size=4)
      Dial(name="Second", size=8)
component Dial(name: string, size: number):
  state n = 0
  action more:
    n = n + 1
  view:
    row:
      button name press=more
      svg width=20 height=20 viewBox="0 0 20 20" aria-hidden=true:
        circle cx=10 cy=10 r=size + n
        if n > 0:
          rect x=0 y=0 width=size height=2
`, '/', async page => {
  const shapes = () => page.evaluate(() => [...document.querySelectorAll('svg')].map(drawing =>
    [...drawing.children].map(shape => [shape.localName, shape.getBoundingClientRect().width])));
  expect(await shapes()).toEqual([[['circle', 8]], [['circle', 16]]]);
  await press(page, 'Second');
  expect(await shapes()).toEqual([[['circle', 8]], [['circle', 18], ['rect', 8]]]);
  await press(page, 'First');
  expect(await shapes()).toEqual([[['circle', 10], ['rect', 4]], [['circle', 18], ['rect', 8]]]);
});
