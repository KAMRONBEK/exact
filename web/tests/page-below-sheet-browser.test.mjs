// What a browser shows below a modal, and which columns a split keeps under one.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {decodePng} from '../../tools/browser/png.mjs';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const app = (rows, {home = '', note = ''} = {}) => `routes nav:
${rows}
    next "/next" Next

component App:
  state count = 0
  state mode = ""
  provide:
    count = count
    mode = mode
    more = more
    ask = ask
    both = both
    next = next
    leave = leave
  action more:
    count = count + 1
  action ask(value: string):
    mode = value
    count = count + 1
  action both:
    count = count + 1
    nav = push(nav, "/note")
  action next:
    nav = push(nav, "/next")
  action leave:
    nav = back(nav)
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      outlet

component Home:
  inject:
    count: number
    both: action
  view:
    column${home} position="absolute" inset=0 testId="home":
      text \`Home \${count}\` testId="below"
      button "Both" press=both testId="both"

component Note:
  inject:
    count: number
    mode: string
    more: action
    ask: action(string)
    next: action
    leave: action
  state draft = ""
  action edit(value: string):
    draft = value
  view:
    column${note} position="absolute" inset=0 testId="note":
      text \`Note \${count} \${mode}\` testId="above"
      input value=draft input=edit aria-label="Draft" testId="draft"
      button "More" press=more testId="more"
      button "Ask" press=ask("modal") testId="ask"
      button "Next" press=next testId="next"
      button "Close" press=leave testId="leave"

component Next:
  inject:
    leave: action
    more: action
  view:
    column position="absolute" inset=0 testId="next-page":
      text "Next"
      button "Again" press=more testId="again"
      button "Done" press=leave testId="done"
`;

let dir, browser;
beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-below-sheet-'));
  browser = await suiteBrowser();
});
afterAll(async () => {
  await browser?.close();
  if (dir) rmSync(dir, {recursive: true, force: true});
});

async function open(name, source, {width = 900, flags = [], path = '/', init} = {}) {
  const at = join(dir, name), site = join(at, 'site');
  mkdirSync(at);
  writeFileSync(join(at, 'app.contract'), source);
  const id = 'com.example.below';
  writeFileSync(join(at, 'app.json'), JSON.stringify({name, id, app: {id, name}}));
  const build = Bun.spawn([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', at, '--out', site, ...flags], {stderr: 'pipe'});
  const said = await Promise.all([new Response(build.stdout).text(), new Response(build.stderr).text()]);
  if (await build.exited !== 0) throw new Error(said.join(''));
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  if (init) await page.addInitScript(init);
  await page.setViewportSize({width, height: 700});
  await page.route('https://app.test/**', route => {
    const file = new URL(route.request().url()).pathname;
    return route.fulfill({path: join(site, /\.\w+$/.test(file) ? file : join(file, 'index.html'))});
  });
  const response = await page.goto('https://app.test' + path);
  const node = id => page.locator(`[data-testid=${id}]`);
  return {
    page,
    html: () => response.text(),
    node,
    press: id => node(id).click(),
    text: id => node(id).textContent(),
    /** Two frames, in which the page has heard of a new width. */
    settled: () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done))))),
    /** The element that draws a page, its horizontal edges, and whether it shows and takes input. */
    drawn: id => node(id).evaluate(node => {
      const {left, right} = node.getBoundingClientRect();
      const shows = node.checkVisibility({visibilityProperty: true}) && getComputedStyle(node).clipPath === 'none';
      return [node.localName, left, right, shows ? 'shown' : 'hidden', node.closest('[inert]') ? 'inert' : 'live'].join(' ');
    }),
    async close() {
      expect(errors).toEqual([]);
      await page.close();
    },
  };
}

test('a fullscreen page paints over the default detail and Back reveals it', async () => {
  const at = await open('default-detail', `routes nav:
  root "/" split Sidebar width=280 minPane=240 maxPane=360 default=detail render=build:
    detail "/detail" Detail render=request
    focus "/focus" fullscreen Focus render=request
component App:
  action follow(url: string):
    nav = go(nav, url)
  provide:
    show = follow
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow width="100%" height="100%" position="relative":
      outlet
component Sidebar:
  view:
    text "Sidebar"
component Detail:
  inject:
    show: action(string)
  view:
    column height="100%" background-color="red" testId="detail":
      button "Open" testId="open" press=show("/focus")
component Focus(entry: Entry):
  view:
    column navigationKey=\`\${entry.id}\` position="absolute" inset=0 background-color="green":
      text "Focus" testId="focus"
`, {width: 1180});
  const pixel = async () => {
    await at.page.waitForFunction(() => !document.activeViewTransition && !document.getAnimations().length);
    const shot = await at.page.screenshot({clip: {x: 700, y: 350, width: 1, height: 1}});
    return [...decodePng(shot).data];
  };
  await at.press('open');
  await at.node('focus').waitFor();
  expect(await at.drawn('detail')).toBe('div 280 1180 shown inert');
  expect(await at.page.evaluate(() => getComputedStyle(document.elementFromPoint(700, 350)).backgroundColor)).toBe('rgb(0, 128, 0)');
  expect(await pixel()).toEqual([0, 128, 0, 255]);
  await at.page.goBack();
  await at.node('open').waitFor();
  expect(await pixel()).toEqual([255, 0, 0, 255]);
  // A direct load must paint the same frame before the session starts.
  await at.page.route('**/focus', route => route.fulfill({
    path: join(dir, 'default-detail/site/focus/index.html'),
    headers: {'Content-Security-Policy': "script-src 'none'"},
  }));
  await at.page.goto('https://app.test/focus');
  await at.node('focus').waitFor();
  expect(await pixel()).toEqual([0, 128, 0, 255]);
  await at.close();
}, 60000);

const home = '  home "/" Home:\n';
const split = '  home "/" split Home width=320:\n';
const list = {home: ' navigationSplit=320'};
const computed = {home: ' navigationSplit=(count > 99 ? "0" : "320")'};

// A release writes a style that several pages share as a class if no page is in the flow and no
// document draws a page under another, as behind a login.
const looks = `routes nav:
  home "/" Home:
    plain "/plain" modal Plain
    sheet "/sheet" modal Sheet
    stops "/stops" modal detents="medium large" Stops
    asked "/asked" Asked
    full "/full" fullscreen Full

style Page:
  background-color="light-dark(#ffd54a, #0b1418)" color="light-dark(#102030, #e0f0ff)"
  padding=24 border-radius=5 position="absolute" inset=0

component App:
  state signedIn = false
  action enter:
    signedIn = true
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      if signedIn:
        outlet
      else:
        button "Sign in" press=enter testId="enter"

component Home:
  view:
    column position="absolute" inset=0:
${['plain', 'sheet', 'stops', 'asked', 'full'].map(name => `      link "${name}" href="/${name}" testId="${name}"\n`).join('')}
${['Plain position="absolute" inset=0', 'Sheet class=Page', 'Stops class=Page', 'Asked class=Page navigationPresentation="modal"', 'Full class=Page'].map(page => `
component ${page.split(' ')[0]}:
  view:
    column testId="page"${page.replace(/^\w+/, '')}:
      text "Page"
`).join('')}`;

for (const flags of [[], ['--dev']]) {
  const form = flags.length ? 'development' : 'release';
  const asks = value => ({note: ` navigationPresentation=${value}`});

  for (const [name, rows, pages, width] of [
    ['a sheet', `${home}    note "/note" modal Note`],
    ['a page that asks for a modal', `${home}    note "/note" Note`, asks('"modal"')],
    ['a page that computes a modal', `${home}    note "/note" Note`, asks('(count > 0 ? "modal" : "")')],
    ['a sheet in a split', `${split}    note "/note" modal Note`],
    ['a page that asks for a modal in a split', `${split}    note "/note" Note`, asks('"modal"')],
    ['a sheet over a list with a width', `${home}    note "/note" modal Note`, list, 1000],
    ['a sheet over a list in a narrow window', `${home}    note "/note" modal Note`, list, 700],
  ]) test.concurrent(`the page below ${name} stays up to date, ${form}`, async () => {
    const at = await open(`${name}-${form}`, app(rows, pages), {flags, width});
    // The turn that opens the modal changes the page below it too.
    await at.press('both');
    expect(await at.text('below')).toBe('Home 1');
    await at.press('more');
    expect(await at.text('above')).toBe('Note 2 ');
    expect(await at.text('below')).toBe('Home 2');
    expect(await at.drawn('home')).toEndWith(' shown inert');
    await at.close();
  }, 60000);

  test.concurrent(`the page below shows its state when an open page becomes a modal, ${form}`, async () => {
    const at = await open(`becomes-${form}`, app(`${home}    note "/note" Note`, asks('mode')), {flags});
    await at.press('both');
    expect(await at.drawn('home')).toEndWith(' hidden inert');
    await at.press('ask');
    expect(await at.drawn('home')).toEndWith(' shown inert');
    expect(await at.text('below')).toBe('Home 2');
    await at.close();
  }, 60000);

  for (const [name, rows, wide] of [
    ['a stack', `${home}    note "/note" modal-on-compact Note`, ['div 0 700 shown live', 'div 0 700 hidden inert']],
    ['a split', `${split}    note "/note" modal-on-compact Note`, ['div 320 700 shown live', 'div 0 320 shown live']],
  ]) test.concurrent(`a compact modal in ${name} is a sheet below 600 pixels, ${form}`, async () => {
    const at = await open(`compact-${name}-${form}`, app(rows), {flags, width: 599});
    await at.press('both');
    const read = async () => [await at.drawn('note'), await at.drawn('home')];
    const sheet = ['dialog 0 599 shown live', 'div 0 599 shown inert'];
    expect(await read()).toEqual(sheet);
    expect(await at.page.getByRole('dialog').count()).toBe(1);
    await at.press('more');
    expect(await at.text('below')).toBe('Home 2');
    await at.node('draft').fill('kept');
    await at.node('draft').evaluate(node => { globalThis.draft = node; });
    // The page changes with the width, and keeps its state.
    for (const [width, expected] of [[700, wide], [599, sheet]]) {
      await at.page.setViewportSize({width, height: 700});
      await at.settled();
      expect(await read()).toEqual(expected);
      expect(await at.node('draft').inputValue()).toBe('kept');
      expect(await at.node('draft').evaluate(node => [node === draft, node === document.activeElement])).toEqual([true, true]);
    }
    await at.page.keyboard.press('Escape');
    await at.settled();
    expect(await at.node('note').count()).toBe(0);
    expect(await at.drawn('home')).toBe('div 0 599 shown live');
    await at.close();
  }, 60000);

  for (const [name, rows, wide] of [['a stack', home, [0, 700]], ['a split', split, [320, 700]]])
    test.concurrent(`a compact modal in ${name} that is one field keeps it when the width changes, ${form}`, async () => {
      const source = app(`${rows}    note "/note" modal-on-compact Note`);
      const at = await open(`field-${name}-${form}`, source.replace(/(    )column position="absolute" inset=0 testId="note":\n[^]*?\n\n/,
        '$1input value=draft input=edit submit=more aria-label="Draft" testId="draft"\n\n'), {flags, width: 599});
      await at.press('both');
      await at.node('draft').fill('kept');
      await at.node('draft').evaluate(node => { globalThis.draft = node; });
      for (const width of [700, 599, 700, 599]) {
        await at.page.setViewportSize({width, height: 700});
        await at.settled();
        expect(await at.node('draft').evaluate(node => ({
          kept: node === draft, focused: node === document.activeElement, value: node.value,
          sheet: !!node.closest('dialog:modal'), forms: document.forms.length,
        }))).toEqual({kept: true, focused: true, value: 'kept', sheet: width < 600, forms: 1});
      }
      await at.node('draft').press('Enter');
      expect(await at.text('below')).toBe('Home 2');
      await at.close();
    }, 60000);

  for (const [name, value] of [['asks', '"push"'], ['computes', '(count >= 0 ? "push" : "")']])
    for (const [shape, rows, pages] of [['split', split, {}], ['list', home, list]])
      test.concurrent(`a modal route whose page ${name} push takes the detail column of a ${shape}, ${form}`, async () => {
        const source = app(`${rows}    note "/note" modal Note`, {...pages, ...asks(value)});
        const at = await open(`push-${name}-${shape}-${form}`, source, {flags, width: 1000});
        await at.press('both');
        expect(await at.drawn('note')).toBe('div 320 1000 shown live');
        expect(await at.drawn('home')).toBe('div 0 320 shown live');
        await at.press('more');
        expect(await at.text('below')).toBe('Home 2');
        await at.close();
      }, 60000);

  for (const [name, pages] of [['a route', list], ['a computed list', computed], ['a page', {...list, ...asks('"fullscreen"')}]])
    test.concurrent(`a full screen that ${name} opens covers the list, ${form}`, async () => {
      const rows = `${home}    note "/note" ${name === 'a page' ? '' : 'fullscreen '}Note`;
      const at = await open(`full-${name}-${form}`, app(rows, pages), {flags, width: 1000});
      await at.press('both');
      expect(await at.drawn('note')).toBe('div 0 1000 shown live');
      expect(await at.drawn('home')).toEndWith(' hidden inert');
      // What it opens stays over the list too.
      await at.press('next');
      expect(await at.drawn('next-page')).toBe('div 0 1000 shown live');
      await at.press('done');
      await at.press('leave');
      expect(await at.text('below')).toBe('Home 1');
      expect(await at.drawn('home')).toEndWith(' shown live');
      await at.close();
    }, 60000);

  for (const [name, shape] of [['a width', list], ['a computed width', computed]])
    test.concurrent(`a sheet over a full screen leaves the list with ${name} covered, ${form}`, async () => {
      const rows = `  home "/" Home render=build:
    note "/note" fullscreen Note render=build:
      next "/note/next" modal Next render=build`;
      const source = app(rows, shape).replace('    next "/next" Next\n', '').replace('"/next"', '"/note/next"');
      const at = await open(`stacked-${name}-${form}`, source, {flags, width: 1000});
      await at.press('both');
      await at.press('next');
      expect(await at.drawn('next-page')).toStartWith('dialog ');
      expect(await at.drawn('note')).toBe('div 0 1000 shown inert');
      expect(await at.drawn('home')).toEndWith(' hidden inert');
      await at.press('done');
      await at.press('leave');
      expect(await at.drawn('home')).toEndWith(' shown live');
      await at.close();
      const cold = await open(`stacked-cold-${name}-${form}`, source, {flags, width: 1000, path: '/note/next'});
      expect(await cold.drawn('home')).toEndWith(' hidden inert');
      await cold.close();
    }, 60000);

  test.concurrent(`a sheet over a sheet leaves the list in view, ${form}`, async () => {
    const at = await open(`sheets-${form}`, app(`${home}    note "/note" modal Note`, list).replace('"/next" Next', '"/next" modal Next'),
      {flags, width: 1000});
    await at.press('both');
    await at.press('next');
    expect(await at.drawn('next-page')).toStartWith('dialog ');
    expect(await at.drawn('home')).toBe('div 0 320 shown inert');
    await at.close();
  }, 60000);

  test.concurrent(`a page that a sheet pushes leaves the list in view, ${form}`, async () => {
    const at = await open(`sheet-push-${form}`, app(`${home}    note "/note" modal Note`, list), {flags, width: 1000});
    await at.press('both');
    await at.press('next');
    expect(await at.drawn('next-page')).toBe('div 320 1000 shown live');
    expect(await at.drawn('home')).toBe('div 0 320 shown inert');
    await at.close();
  }, 60000);

  for (const [name, rows] of [['a stack', home], ['a split', `${split}    other "/other" Next\n`]])
    test.concurrent(`a sheet below another sheet in ${name} stays up to date, ${form}`, async () => {
      const source = app(`${rows}    note "/note" modal Note`).replace('"/next" Next', '"/next" modal Next');
      const at = await open(`two-${name}-${form}`, source, {flags, width: 1000});
      await at.press('both');
      await at.press('next');
      await at.press('again');
      expect(await at.drawn('note')).toEndWith(' shown inert');
      expect(await at.text('above')).toBe('Note 2 ');
      await at.close();
    }, 60000);

  // Only the first draw of a page that computes what it asks for tells that it covers the one below.
  for (const [name, rows, pages, width] of [
    ['a full screen in a split', `${split}    other "/other" Next\n    note "/note" fullscreen Note`, {}, 1000],
    ['a page that computes no modal', `${home}    note "/note" Note`, asks('mode'), 1000],
    ['a page that computes no modal in a narrow split', `${split}    note "/note" Note`, asks('mode'), 500],
  ]) test.concurrent(`the page below ${name} does no work, ${form}`, async () => {
    const at = await open(`idle-${name}-${form}`, app(rows, pages), {flags, width});
    await at.press('both');
    await at.press('more');
    expect(await at.text('above')).toBe('Note 2 ');
    expect(await at.text('below')).toBe('Home 1');
    await at.close();
  }, 60000);

  test.concurrent(`a compact modal in a zoomed window below 600 pixels covers the list at its own address, ${form}`, async () => {
    const source = app(`${home}    note "/note" modal-on-compact Note`, computed);
    const at = await open(`zoomed-${form}`, source, {flags, path: '/note'});
    // Zoom can give a window a width between two whole pixels.
    await at.page.setContent('<iframe src="https://app.test/note" style="border:0;zoom:1.25;width:599.2px;height:500px"></iframe>');
    const frame = at.page.frameLocator('iframe');
    await frame.locator('[data-testid=more]').evaluate(node => node.click());
    expect(await frame.locator('[data-testid=above]').textContent()).toBe('Note 1 ');
    expect(await frame.locator('[data-testid=home]').evaluate(node => node.checkVisibility({visibilityProperty: true}))).toBe(false);
    await at.close();
  }, 60000);

  test.concurrent(`a page that opens in a split at its own address draws once, ${form}`, async () => {
    const at = await open(`once-${form}`, app(`${split}    note "/note" modal-on-compact Note`), {flags, width: 599, path: '/note', init: () => {
      const {queueMicrotask} = globalThis;
      globalThis.queued = [];
      globalThis.queueMicrotask = run => { queued.push(run.name); return queueMicrotask(run); };
    }});
    await at.settled();
    expect(await at.page.evaluate(() => queued)).not.toContain('routeCompactChanged');
    await at.page.setViewportSize({width: 700, height: 700});
    await at.settled();
    expect(await at.page.evaluate(() => queued)).toContain('routeCompactChanged');
    await at.close();
  }, 60000);

  test.concurrent(`a patch that throws as the width changes leaves a page that later widths correct, ${form}`, async () => {
    const at = await open(`refused-${form}`, app(`${home}    note "/note" modal-on-compact Note`), {flags, width: 700});
    await at.press('both');
    await at.node('draft').fill('kept');
    await at.page.evaluate(() => {
      const {setAttribute} = Element.prototype;
      Element.prototype.setAttribute = function(name, value) {
        if (name === 'aria-modal') {
          Element.prototype.setAttribute = setAttribute;
          globalThis.refused = true;
          throw Error('refused');
        }
        return setAttribute.call(this, name, value);
      };
    });
    for (const [width, expected] of [[599], [700, 'div 0 700 shown live'], [599, 'dialog 0 599 shown live']]) {
      await at.page.setViewportSize({width, height: 700});
      await at.settled();
      if (expected) expect(await at.drawn('note')).toBe(expected);
      expect(await at.node('draft').inputValue()).toBe('kept');
    }
    expect(await at.page.evaluate(() => globalThis.refused)).toBe(true);
    await at.close();
  }, 60000);

  test.concurrent(`the page below a wide compact modal does no work for another route's modal, ${form}`, async () => {
    const source = app(`${home}    note "/note" modal-on-compact Note`)
      .replace('testId="next-page"', 'navigationPresentation="modal" testId="next-page"');
    const at = await open(`mixed-${form}`, source, {flags});
    await at.press('both');
    await at.press('more');
    expect(await at.text('above')).toBe('Note 2 ');
    expect(await at.text('below')).toBe('Home 0');
    await at.close();
  }, 60000);

  test.concurrent(`a full screen covers the list before and after its scripts run, ${form}`, async () => {
    const source = app(`${home}    note "/note" fullscreen Note render=build`, list);
    const at = await open(`full-cold-${form}`, source.replace('Home:\n', 'Home render=build:\n'), {flags, width: 1000, path: '/note'});
    expect(await at.drawn('note')).toBe('div 0 1000 shown live');
    expect(await at.drawn('home')).toEndWith(' hidden inert');
    await at.close();
  }, 60000);

  test.concurrent(`a sheet has the look that its page declares, ${form}`, async () => {
    const at = await open(`look-${form}`, looks, {flags});
    const look = async name => {
      await at.page.goto('https://app.test/');
      await at.node('enter').click();
      await at.node(name).click();
      return at.node('page').evaluate(node => {
        const {backgroundColor, color, paddingTop, borderTopLeftRadius} = getComputedStyle(node);
        return [backgroundColor, color, paddingTop, borderTopLeftRadius].join(' ');
      });
    };
    expect(await look('sheet')).toContain('24px');
    expect(await at.node('page').evaluate(node => node.className !== '')).toBe(!flags.length);
    for (const [colorScheme, page, declared] of [
      ['light', 'rgb(255, 255, 255) rgb(0, 0, 0)', 'rgb(255, 213, 74) rgb(16, 32, 48) 24px 5px'],
      ['dark', 'rgb(18, 18, 18) rgb(255, 255, 255)', 'rgb(11, 20, 24) rgb(224, 240, 255) 24px 5px'],
    ]) {
      await at.page.emulateMedia({colorScheme});
      for (const [width, corner] of [[500, '12px'], [900, '32px']]) {
        await at.page.setViewportSize({width, height: 700});
        expect(await look('plain')).toBe(`${page} 0px ${corner}`);
        for (const name of ['sheet', 'stops', 'asked', 'full']) expect([name, await look(name)]).toEqual([name, declared]);
      }
    }
    await at.close();
  }, 60000);
}

for (const name of ['stack', 'split', 'tabs', 'flow', 'wide', 'late', 'window', 'resize', 'split-late']) {
  test.concurrent(`three sheets over a page (${name})`, async () => {
    const ids = ['home', 'note', 'next', 'last'];
    const tabs = name === 'tabs', wide = name === 'wide', split = name === 'split', bound = name === 'split-late';
    const windowOnly = name === 'window', flow = name === 'flow' || windowOnly;
    const boxes = windowOnly ? '' : 'position="absolute" inset=0 overflow="auto"';
    const outlet = tabs ? `column height="100%" position="relative":
        outlet
      row role="tablist":
        button "Home" role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home") testId="return"
        button "Other" role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other")` : 'outlet';
    const source = `routes nav:
  ${tabs ? 'tab ' : ''}home "/" ${split ? 'split Home width=320' : 'Home'} render=build:
    detail "/detail" Detail
    note "/note" ${name === 'resize' ? 'modal-on-compact' : 'modal'} detents="${split ? 'medium large' : 'large'}" Note render=build:
      next "/note/next" ${wide ? 'modal-on-compact' : 'modal'} detents="medium" Next render=build:
        last "/note/next/last" modal detents="180" Last render=build
${tabs ? '  tab other "/other" Detail render=build' : ''}

component App:
  action open(path: string):
    nav = push(nav, path)
  action leave:
    nav = back(nav)
${tabs ? '  action pick(name: string):\n    nav = select(nav, name)' : ''}
  provide:
    open = open
    leave = leave
${tabs ? '    pick = pick' : ''}
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      ${outlet}

component Detail:
  view:
    column:
      text "Detail"
` + ['Home', 'Note', 'Next', 'Last'].map((component, i) => {
      const layout = flow && !i ? 'min-height=1500' : boxes;
      const attrs = bound && !i ? 'navigationSplit=320' : split && i === 1 ? 'navigationDetent="large"' : wide && i === 2 ? 'navigationPresentation="modal"' : '';
      const switchTab = tabs && i === 2;
      return `
component ${component}:
  inject:
    open: action(string)
    leave: action
${switchTab ? '    pick: action(string)' : ''}
  view:
    column ${layout} ${attrs} testId="${ids[i]}":
${switchTab ? '      button "Other" press=pick("other") testId="other"' : ''}
      button "Close" press=leave testId="close-${i}"
      button "Open" press=open("/${ids.slice(1, i + 2).join('/')}") testId="open-${i}"
      text "End" min-height=1500
`;
    }).join('');
    const at = await open(name, source, {width: split || bound || wide || name === 'resize' ? 1000 : 520});
    const check = async depth => {
      for (const [i, id] of ids.slice(0, depth + 1).entries()) {
        expect(await at.drawn(id)).toEndWith(i === depth ? ' shown live' : ' shown inert');
        if (i) expect(await at.node(id).evaluate(n => n.matches('dialog:modal'))).toBe(true);
        if (i < depth && (!i || !windowOnly)) {
          const offset = await at.node(id).evaluate((n, win) => win ? scrollY : n.scrollTop, !i && flow);
          expect(offset).toBe(12 + i);
        }
      }
    };
    await at.settled();
    if (name === 'stack') {
      await at.node('home').evaluate(n => n.scrollTop = 8);
      await at.press('open-0');
      await at.page.goBack();
      await at.settled();
      await at.node('home').evaluate(n => n.scrollTop = 12);
      await at.page.goForward();
      await at.settled();
      await check(1);
      await at.page.goBack();
      await at.settled();
    }
    if (name === 'resize') {
      await at.press('open-0');
      await at.press('open-1');
      await at.page.setViewportSize({width: 520, height: 700});
      await at.settled();
      expect(await at.page.locator('dialog:modal').count()).toBe(2);
      expect(await at.node('next').evaluate(n => n.contains(document.elementFromPoint(260, 600)))).toBe(true);
      await at.close();
      return;
    }
    for (let i = 0; i < 3; i++) {
      if (!i && flow) await at.page.evaluate(() => scrollTo(0, 12));
      else if (!windowOnly) await at.node(ids[i]).evaluate((n, y) => n.scrollTop = y, 12 + i);
      await at.press(`open-${i}`);
      await at.settled();
      await check(i + 1);
    }
    await at.press('close-3');
    await check(2);
    expect(await at.node('open-2').evaluate(n => n === document.activeElement)).toBe(true);
    if (tabs) {
      await at.press('other');
      expect(await at.page.locator('dialog:modal').count()).toBe(0);
    }
    const delayed = bound ? 'note' : 'home';
    if (name.endsWith('late')) await at.page.addInitScript(id => {
      document.addEventListener('readystatechange', () => {
        if (document.readyState !== 'interactive') return;
        const style = document.createElement('style');
        style.textContent = `[data-testid=${id}] > * {min-height:0!important;height:0!important}`;
        document.head.append(style);
        window.delay = style;
      });
    }, delayed);
    await at.page.reload();
    await at.settled();
    if (name.endsWith('late')) {
      expect(await at.node(delayed).evaluate(n => n.scrollTop)).toBe(0);
      if (bound) {
        await at.page.setViewportSize({width: 520, height: 700});
        await at.settled();
      }
      await at.page.evaluate(() => window.delay.remove());
      await at.settled();
    }
    if (tabs) {
      await at.page.evaluate(() => {
        document.querySelector('[data-testid=return]').click();
        document.querySelector('[data-testid=other]').click();
      });
      await at.settled();
      expect(await at.page.locator('dialog:modal').count()).toBe(0);
      await at.press('return');
      await at.settled();
    }
    if (split) expect(await at.node('note').getAttribute('navigationdetent')).toBe('large');
    await check(2);
    await at.press('close-2');
    await check(1);
    expect(await at.node('open-1').evaluate(n => n === document.activeElement)).toBe(true);
    await at.close();
  }, 60000);
}

test('a large route publishes its first link to a sheet', async () => {
  const at = await open('links', `routes nav:
  home "/" render=build:
    note "/note" modal render=build:
      next "/note/next" modal render=build

component App:
  derive page = top(nav).name
  state n = 0
  action increment:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow height="100%":
      button "Increment" press=increment
      text n
      if page == "home":
        link "Note" href="/note" testId="open"
${'        text "Row"\n'.repeat(90)}
      if page == "note":
        link "Next" href="/note/next" testId="more"
${'        text "Row"\n'.repeat(90)}
      if page == "next":
        text "Next"
`);
  expect(await at.html()).not.toContain('data-sheet-back');
  await at.settled();
  await at.press('open');
  await at.node('more').waitFor();
  expect(await at.page.evaluate(() => navigation.currentEntry.getState().router.stack.at(-1)[1])).toBe('note');
  await at.close();
}, 15000);

const escapePage = `routes nav:
  home "/" render=build:
    note "/note" render=build
component App:
  state asked = 0
  state modal = true
  state named = true
  action open:
    nav = push(nav, "/note")
  action ask:
    asked = asked + 1
  action drop:
    named = false
  view:
    main navigationKey=\`\${top(nav).id}\` navigationBack="shut" width="100%" height="100%":
      if top(nav).name == "home":
        button "Open" press=open testId="open"
      else:
        column navigationKey=\`\${top(nav).id}\` navigationPresentation=(modal ? "modal" : ""):
          if named:
            button "Cancel" id="shut" press=ask disabled=(asked == 1)
          button "Drop" press=drop testId="drop"
          text \`asked \${asked}\` testId="asked"
${'          text "Row"\n'.repeat(48)}`;

for (const path of ['/', '/note']) {
  test(`Escape over a computed modal presses the control that navigationBack names, starting at ${path}`, async () => {
    const at = await open(path === '/' ? 'escape-home' : 'escape-note', escapePage, {path});
    const html = await at.html();
    expect(html).toContain('coldPatch=true');
    expect(html).toMatch(/<main [^>]*data-sheet-back="shut"/);
    expect(html).not.toContain('// Presses');
    if (path === '/') await at.press('open');
    await at.node('asked').waitFor();
    await at.page.keyboard.press('Escape');
    expect(await at.text('asked')).toBe('asked 1');
    // A disabled Cancel holds the page. Removing it restores the router's Back.
    await at.page.keyboard.press('Escape');
    expect(await at.text('asked')).toBe('asked 1');
    expect(new URL(at.page.url()).pathname).toBe('/note');
    await at.press('drop');
    await at.page.keyboard.press('Escape');
    await at.node('open').waitFor();
    await at.close();
  }, 15000);
}

test('a declared sheet reads navigationBack from the published root', async () => {
  const source = escapePage.replace('"/note" render', '"/note" modal render')
    .replace(' navigationPresentation=(modal ? "modal" : "")', '');
  const at = await open('escape-sheet', source);
  expect(await at.html()).toMatch(/<main [^>]*data-sheet-back="shut"/);
  await at.press('open');
  await at.page.locator('dialog:modal').waitFor();
  await at.page.keyboard.press('Escape');
  expect(await at.text('asked')).toBe('asked 1');
  await at.close();
}, 15000);

test('Escape presses Cancel on a request page before and after the route continuation loads', async () => {
  const at = await open('escape-request', `routes nav:
  home "/" render=build:
    note "/note" render=request
    last "/last" render=request
    edit "/edit" modal render=build
component App:
  state asked = 0
  state named = true
  action follow(url: string):
    nav = go(nav, url)
  action ask:
    asked = asked + 1
  action drop:
    named = false
  view:
    main navigationKey=\`\${top(nav).id}\` navigationBack="shut" navigate=follow:
      if top(nav).name == "home":
        link "Open" href="/note"
      else:
        column navigationKey=\`\${top(nav).id}\` navigationPresentation=(asked >= 0 ? "modal" : ""):
          if named:
            button "Cancel" id="shut" press=ask
          button "Drop" press=drop testId="drop"
          link "Next" href="/last" testId="next"
          text top(nav).name testId="page"
          text asked testId="asked"
`, {path: '/note'});
  expect(await at.html()).toContain('regionState');
  await at.page.keyboard.press('Escape');
  expect(await at.text('asked')).toBe('1');
  await at.press('next');
  await at.page.waitForFunction(() => document.querySelector('[data-testid=page]').textContent === 'last');
  await at.page.keyboard.press('Escape');
  expect(await at.text('asked')).toBe('2');
  await at.press('drop');
  await at.page.keyboard.press('Escape');
  await at.page.waitForFunction(() => document.querySelector('[data-testid=page]').textContent === 'note');
  await at.close();
}, 15000);

test('a link-only page needs the named Escape control only when modal', async () => {
  const source = `routes nav:
  home "/" render=build:
    note "/note" render=build
    done "/done" render=build
component App:
  view:
    main navigationKey=\`\${top(nav).id}\` navigationBack="shut":
      if top(nav).name == "home":
        link "Open" href="/note"
      else:
        column navigationKey=\`\${top(nav).id}\` navigationPresentation="modal":
          link "Close" id="shut" href="/done"
`;
  const at = await open('escape-static', source, {path: '/note'});
  const html = await at.html();
  expect(html).toContain('data-route-modal');
  expect(html).toContain('data-sheet-back="shut"');
  await at.page.keyboard.press('Escape');
  await at.page.waitForURL('https://app.test/done');
  await at.close();

  const plain = await open('plain-static', source.replace(' navigationPresentation="modal"', ''), {path: '/note'});
  const page = await plain.html();
  expect(page).not.toContain('<script');
  expect(page).not.toContain('data-sheet-back');
  await plain.close();
}, 15000);
