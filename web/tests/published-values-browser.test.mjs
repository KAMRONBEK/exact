import {expect, test} from 'bun:test';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage, until, withBrowserApp} from './support/browser.mjs';
import {importMap, policyOf} from './route-loading/publication-host.mjs';
import {
  doubled, heading, press, publishedPages, requested, rows, sections, tabbed, text,
} from './support/published-pages.mjs';

const {publish, published, newPage} = publishedPages();

const counter = `component Counter:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      text \`\${count}\` testId="count"
`;
test('two permanent counters ship without the binding graph', async () => {
  const {site} = publish('permanent', `component App:
  view:
    column:
      Counter()
      Counter()

${counter}`);
  const html = await Bun.file(join(site, 'index.html')).text();
  expect(html).toContain('function patch(parent,rows)');
  // The graph keeps the rows of its last patch on their parent.
  expect(html).not.toContain('_rows');
});

published('the browser frees the fields and players that a condition removes', 'removed-controls', `component App:
  state shown = false
  state value = ""
  action toggle:
    shown = !shown
  action edit(next: string):
    value = next
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        column testId="group":
          input aria-label="Title" value=value input=edit
          textarea aria-label="Notes" value=value input=edit
        column testId="group":
          video src="assets/none.mp4" width=64 height=64
`, '/',
  async page => {
    const session = await page.context().newCDPSession(page);
    await page.evaluate(() => { globalThis.removed = []; });
    for (let round = 0; round < 2; round++) {
      await press(page, 'Toggle');
      if (round) await page.getByLabel('Notes').focus();
      await page.evaluate(() => {
        for (const group of document.querySelectorAll('[data-testid=group]')) removed.push(new WeakRef(group));
      });
      await press(page, 'Toggle');
      await page.getByTestId('group').first().waitFor({state: 'detached'});
    }
    // The browser can hold the last player for a moment while it drops its file.
    await until(async () => {
      await session.send('HeapProfiler.collectGarbage');
      return page.evaluate(() => removed.length === 4 && removed.every(group => !group.deref()));
    }, 'release of the removed fields and players');
  }, [], {'assets/none.mp4': 'no film'});

published('a component that a condition removes starts afresh when it returns',
  'fresh-component', `component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        Counter()

${counter}`, '/',
  async (page, mode) => {
    await press(page, 'Add');
    expect(await text(page, 'count')).toBe('1');
    await press(page, 'Add');
    expect(await text(page, 'count')).toBe('2');
    await press(page, 'Toggle');
    await page.getByTestId('count').waitFor({state: 'detached'});
    await press(page, 'Toggle');
    expect(await text(page, 'count')).toBe('0');
    if (mode === 'release') {
      expect(await page.evaluate(() => '_rows' in document.body)).toBe(false);
    }
  });

published('a removed child restarts when a wrapper shows its count twice',
  'fresh-repeated-children', `component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        Counter()

component Counter:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      Twice():
        text \`\${count}\` testId="first"
      Twice():
        text \`\${count}\` testId="second"

component Twice:
  slot
  view:
    column:
      children
      children
`, '/',
  async page => {
    const counts = async () => [
      ...await page.getByTestId('first').allTextContents(),
      ...await page.getByTestId('second').allTextContents(),
    ];
    await press(page, 'Add');
    await press(page, 'Add');
    expect(await counts()).toEqual(['2', '2', '2', '2']);
    await press(page, 'Toggle');
    expect(await counts()).toEqual([]);
    await press(page, 'Toggle');
    expect(await counts()).toEqual(['0', '0', '0', '0']);
  });

const meters = 300;
published('a large action adds to each counter of its own instance',
  'large-action', `component App:
  view:
    column:
      for id in ["a", "b"] key=id:
        Meter(id=id)

component Meter(id: string):
${Array.from({length: meters}, (_, i) => `  state n${i} = ${i}`).join('\n')}
  action add:
${Array.from({length: meters}, (_, i) => `    n${i} = n${i} + 1`).join('\n')}
  view:
    column:
      button \`Add \${id}\` press=add
      text \`${Array.from({length: meters}, (_, i) => `\${n${i}}`).join(' ')}\` testId=id
`, '/',
  async page => {
    const counts = async id => (await text(page, id)).split(' ').map(Number);
    const after = presses => Array.from({length: meters}, (_, i) => i + presses);
    for (const [name, a, b] of [['a', 1, 0], ['a', 2, 0], ['b', 2, 1], ['a', 3, 1], ['b', 3, 2]]) {
      await press(page, `Add ${name}`);
      expect(await counts('a')).toEqual(after(a));
      expect(await counts('b')).toEqual(after(b));
    }
  });

published('a text in a grouped list with a changing role follows its state',
  'grouped-text', `component App:
  state word = "a"
  state on = false
  action next:
    word = word + "b"
  action turn:
    on = !on
  view:
    column:
      for w in ["p", "q"] key=w:
        text word
      list listStyle="plain" role=(on ? "list" : "group"):
        section:
          text word testId="grouped"
          text "Other"
      button "Next" press=next
      button "Turn" press=turn
`, '/',
  async page => {
    await press(page, 'Next');
    expect(await text(page, 'grouped')).toBe('ab');
    await press(page, 'Turn');
    await press(page, 'Next');
    expect(await text(page, 'grouped')).toBe('abb');
  });

const hints = page => page.locator('input,textarea').evaluateAll(nodes =>
  nodes.map(node => getComputedStyle(node, '::placeholder').color));
const hintField = (name, color) => `      input placeholder="Example" aria-label=${name}:
        ::placeholder:
          color=${color}
`;
published('the colour of a hint follows the state from the first paint', 'hint-colour', `theme:
  danger="light-dark(#BC002D, #FF8097)"
  quiet="light-dark(#385169, #9CB4CC)"

component App:
  state invalid = false
  state tone = "#385169"
  state blue = "2D"
  action check:
    tone = invalid ? "#385169" : "#BC00" + blue
    invalid = !invalid
  view:
    column:
${hintField('"Literals"', '(invalid ? "#BC002D" : "#385169")')
+ hintField('"Tokens"', '(invalid ? "danger" : "quiet")')
+ hintField('"None"', '(invalid ? "#BC002D" : none)')
+ hintField('"Any text"', 'tone')}      for n in [1, 2] key=n:
        textarea placeholder="Example" aria-label=\`Row \${n}\`:
          ::placeholder:
            color=(invalid && n == 2 ? "#BC002D" : "#385169")
      input placeholder="Example" aria-label="Plain"
      button "Check" press=check
`, '/',
  async page => {
    const red = 'rgb(188, 0, 45)', grey = 'rgb(56, 81, 105)';
    const [plain] = (await hints(page)).slice(-1);
    const calm = [grey, grey, plain, grey, grey, grey, plain];
    const still = await newPage({javaScriptEnabled: false});
    try {
      await still.goto(page.url());
      expect(await hints(still)).toEqual(calm);
    } finally {
      await still.context().close();
    }
    expect(await hints(page)).toEqual(calm);
    await press(page, 'Check');
    expect(await hints(page)).toEqual([red, red, red, red, grey, red, plain]);
    await page.emulateMedia({colorScheme: 'dark'});
    expect((await hints(page))[1]).toBe('rgb(255, 128, 151)');
    await press(page, 'Check');
    expect((await hints(page))[1]).toBe('rgb(156, 180, 204)');
    await page.emulateMedia({colorScheme: 'light'});
    expect(await hints(page)).toEqual(calm);
  });

// The height cap lets a row paint beyond its box. The list styles every row in place.
published('text updates in a virtualized list that shows all its rows', 'styled-rows',
  `component App:
  state word = "a"
  action next:
    word = word + "b"
  view:
    column:
      list virtualized=true height=200:
        for k in ["p", "q"] key=k:
          text word max-height=64 testId="row"
      button "Next" press=next
`, '/', async page => {
    await press(page, 'Next');
    expect(await rows(page)).toEqual(['ab', 'ab']);
  });

function fragment(title, name, source, check, before) {
  published(title, name, source, null, async (page, mode, html) => {
    if (before) {
      const at = html.lastIndexOf('<script');
      expect(at).toBeGreaterThan(0);
      // Keep the activation script inert while the browser uses the published controls.
      html = html.slice(0, at) + '<template>' + html.slice(at) + '</template>';
    }
    const url = 'https://site.example/';
    await page.route(url + '**', route => {
      if (route.request().url().endsWith('/names')) return route.fulfill({json: ['One']});
      const content = route.request().url().endsWith('/shadow')
        ? `<template shadowrootmode="open">${html}</template>` : html;
      return route.fulfill({contentType: 'text/html',
        body: `<!doctype html><div id="mount">${content}</div>`});
    });
    for (const path of ['shadow', '']) {
      await page.goto(url + path);
      if (before) {
        await before(page);
        await page.locator('template').evaluate(t => t.replaceWith(t.content));
      }
      await check(page);
    }
  }, ['--fragment', 'mount']);
}

fragment('a fragment activates adjacent button columns beside a conditional counter',
  'columns', `component App:
  state shown = true
  state title = "Ready"
  action toggle:
    shown = !shown
  action choose(value: string):
    title = value
  view:
    column:
      column:
        button press=choose("North") testId="north":
          text title
      column:
        button press=choose("South") testId="south":
          text title
      button "Toggle" press=toggle
      if shown:
        Counter()

${counter}`, async page => {
    await page.getByTestId('north').click();
    expect(await text(page, 'south')).toBe('North');
    await page.getByTestId('south').click();
    expect(await text(page, 'north')).toBe('South');
  });

const splitFragment = `routes nav:
  tab home "/" split width=280 minWidth=600:
    detail "/detail"
  tab other "/other" render=request
component App:
  state picked = "none"
  action show:
    nav = push(nav, "/detail")
  action pick:
    picked = "one"
  action leave:
    nav = back(nav)
  view:
    main navigationKey=\`\${top(nav).id}\`:
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=\`\${visit.id}\`:
            if visit.name == "home":
              scroll height=100 testId="list":
                text "Above" height=60
                button "Show" press=show
                text picked testId="picked"
                text "Below" height=900
            elif visit.name == "detail":
              h1 "Detail"
              button "Pick" press=pick
              button "Leave" press=leave
`;

for (const mode of ['release', 'development']) {
  test(`a fragment opens the detail of a declared split (${mode})`, async () => {
    const flags = mode === 'release' ? [] : ['--dev'];
    const {site} = publish('split-fragment', splitFragment, '--fragment', 'mount', ...flags);
    const html = await Bun.file(join(site, 'index.html')).text();
    for (const engine of ['chromium', 'firefox', 'webkit']) {
      const browser = await suiteBrowser(engine);
      try {
        const page = await browser.newPage(), errors = [];
        page.on('pageerror', error => errors.push(error.message));
        const url = 'https://site.example/';
        await page.route(url + '**', route => route.fulfill({contentType: 'text/html',
          body: `<!doctype html><div id="mount">${html}</div>`}));
        await page.goto(url);
        const list = page.getByTestId('list');
        await list.evaluate(node => { node.scrollTop = 50; });
        const open = async () => {
          await press(page, 'Show');
          await page.waitForFunction(() => document.activeElement.matches('h1'), null, {timeout: 5000});
          expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Detail');
        };
        await open();
        await press(page, 'Pick');
        await press(page, 'Leave');
        await page.waitForFunction(() => location.pathname === '/');
        expect(await text(page, 'picked')).toBe('one');
        expect(await list.evaluate(node => node.scrollTop)).toBe(50);
        await open();
        expect(errors).toEqual([]);
      } finally { await browser.close(); }
    }
    expect(html).not.toContain('routeScrollConfirm');
  }, 120000);
}

for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`a key goes after new text that extends the letter before it (${engine})`, 'extended-letter', `component App:
  state draft = "cafe menu"
  action edit(value: string):
    draft = value
  action rewrite:
    draft = "cafe\u0301s menu"
  view:
    column:
      input value=draft input=edit aria-label="Line"
      textarea value=draft input=edit aria-label="Text"
      button "Rewrite" press=rewrite
`, '/', async page => {
    for (const name of ['Line', 'Text']) {
      const field = page.getByLabel(name);
      await field.fill('cafe menu');
      await field.evaluate(node => node.setSelectionRange(3, 4));
      await page.getByRole('button', {name: 'Rewrite'}).evaluate(node => node.click());
      await page.keyboard.type('x');
      expect(await field.inputValue(), name).toBe('cafe\u0301sx menu');
    }
  }, [], {}, engine);
}

for (const [kind, field, target] of [
  ['input', 'input aria-label=name', 'input'],
  ['Markdown link', 'text "[Guide](https://example.com/)" markup="markdown"', 'a'],
]) {
  fragment(`a moved row keeps the focus on its ${kind} in a fragment`, 'moved-' + target,
    `component App:
  state flipped = false
  action swap(key: string):
    flipped = !flipped
  view:
    column:
      for name in (flipped ? ["b", "a", "c"] : ["a", "b", "c"]) key=name:
        ${field} testId=name keydown=swap
`, async page => {
      const row = page.getByTestId('b');
      const control = await (target === 'a' ? row.getByRole('link') : row).elementHandle();
      await control.focus();
      await page.keyboard.press('x');
      expect(await row.evaluate(node => node === node.parentElement.firstElementChild)).toBe(true);
      expect(await control.evaluate(node => node.getRootNode().activeElement === node)).toBe(true);
    });
}

fragment('a fragment records edits, presses and submits before activation in its own tree', 'record',
  `component App:
  state first = ""
  state second = ""
  state saved = ""
  action write(value: string):
    first = value
  action change(value: string):
    second = value
  action save:
    saved = saved + "save(" + first + second + ")"
  action send:
    saved = saved + "send(" + first + second + ")"
  view:
    column:
      input value=first input=write submit=send aria-label="One"
      input value=second input=change aria-label="Two"
      button "Save" press=save
      text saved testId="saved"
`, async page => {
    expect(await text(page, 'saved')).toBe('save(ab)send(cb)');
    await press(page, 'Save');
    expect(await text(page, 'saved')).toBe('save(ab)send(cb)save(cb)');
  }, async page => {
    const one = page.getByRole('textbox', {name: 'One'});
    await page.getByRole('textbox', {name: 'Two'}).fill('b');
    await one.fill('a');
    await press(page, 'Save');
    await one.fill('c');
    await one.press('Enter');
    expect(await text(page, 'saved')).toBe('');
  });

fragment('a fragment mounts the rows of a resource in its own tree', 'resource-rows',
  `source names() -> string[]:
  url "https://site.example/names"
component App:
  resource rows = names() as shape string[] else empty()
  view:
    column:
      for name in rows key=name:
        input aria-label=name
`, async page => {
    await page.getByRole('textbox', {name: 'One'}).waitFor();
  });

for (const [kind, routes] of [['tab', tabbed(requested)], ['page', requested]]) {
  published(`a ${kind} that opened the site keeps the label of its button`,
    'returning-' + kind, doubled(routes.replace(' render=request', '')
      + sections('', '        text `${double}` testId="row"')), '/',
    async page => {
      await page.getByRole('link', {name: 'Second'}).click();
      await heading(page, 'Second');
      await page.getByRole('link', {name: 'Home'}).click();
      await heading(page, 'Home');
      await page.getByRole('button', {name: 'Next', exact: true}).click();
      await page.getByRole('link', {name: 'Second'}).click();
      await heading(page, 'Second');
      expect(await rows(page)).toEqual(['2']);
    });
}

for (const [kind, panes] of [
  ['stack', `      for t in nav.tabs key=t.name:
        for entry in t.stack key=entry.id:
          column navigationKey=\`\${entry.id}\`:
            input aria-label=entry.name testId=entry.name`],
  ['fixed', `      column navigationKey="0":
        text \`Home \${count}\`
        input aria-label="Home" testId="home"`],
]) {
  published(`a covered tab keeps its field when the other tab loads with a ${kind} pane`,
    'covered-' + kind, doubled(tabbed(requested).replace(' render=request', '')
      + sections(panes, '        text `${double}` testId="row"')), '/',
    async page => {
      const field = page.getByTestId('home');
      await field.fill('typed draft');
      await page.getByRole('link', {name: 'Second'}).click();
      await heading(page, 'Second');
      await page.getByRole('link', {name: 'Home'}).click();
      await heading(page, 'Home');
      expect(await field.inputValue()).toBe('typed draft');
    });
}

const sharedEntry = input => requested.replace(' render=request', '') + sections(`      text top(nav).${input}
      Entry(label="One")
      Entry(label="Two")`, '') + `component Entry(label: string):
  view:
    column:
      text label
      input aria-label=label
`;
const keepDrafts = names => async page => {
  const fields = page.getByRole('textbox');
  await fields.nth(0).fill('first');
  await fields.nth(1).fill('second');
  for (const name of names) {
    await page.getByRole('link', {name}).click();
    await heading(page, name);
    expect(await fields.evaluateAll(nodes => nodes.map(node => node.value)))
      .toEqual(['first', 'second']);
  }
};
published('typed text in a component that two pages share stays after a link when a page shows its fragment',
  'shared-entry', sharedEntry('fragment'), '/', keepDrafts(['Second', 'Home']));
published('typed text in a component shared with a path parameter page stays after a link',
  'shared-path', sharedEntry('params.id').replace('"/second"', '"/second/:id"')
    .replace('href="/second"', 'href="/second/7"'),
  '/second/7', keepDrafts(['Home', 'Second']));

for (const data of [false, true]) {
  const routes = data ? `source names(id: string) -> string[]:
  url "https://site.example/names/{id}"
` + requested.replace(' render=request', '') : requested;
  test(`an automatic menu keeps the script policy of ${data ? 'data' : 'request'} regions`, async () => {
    const {site, regions} = publish('region-menu-' + data, routes + `component App:
${data ? '  resource items = names(top(nav).name)' : ''}
  state count = 0
  action next:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      button "Open" popovertarget="menu"
      column id="menu" role="menu" popover="auto" aria-label="Menu":
        button "Next" role="menuitem" press=next
      text count.toString()
      if top(nav).name == "home":
        link "Second" href="/second"
${data ? '      for item in items key=item:\n        text item' : ''}
`);
    expect(regions.data === true).toBe(data);
    expect(regions.policies['index.html']).toBeDefined();
    for (const [file, policy] of Object.entries(regions.policies)) {
      const html = await Bun.file(join(site, file)).text();
      expect(Object.keys(importMap(html).integrity).length).toBeGreaterThan(0);
      expect(policy).toBe(policyOf(html));
    }
  });
}

const opened = (page, id) => page.getByTestId(id)
  .evaluate(node => node.matches(':popover-open'));

const singleItem = item => `component App:
  view:
    column:
      button "Open" popovertarget="menu"
      column id="menu" testId="menu" popover="auto" role="menu":
        ${item}
      button "After"
`;

async function leaveMenu(page, selector) {
  await press(page, 'Open');
  await page.getByTestId('menu').locator(selector).focus();
  expect(await opened(page, 'menu')).toBe(true);
  await page.keyboard.press('Tab');
  expect(await page.locator(':focus').textContent()).toBe('After');
  expect(await opened(page, 'menu')).toBe(false);
}

published('Tab leaves a menu with only a tabindex', 'tab-index',
  singleItem('view tabindex=0'), '/', page => leaveMenu(page, '[tabindex]'));
published('Tab leaves a menu with only a Markdown link', 'tab-markdown',
  singleItem('text "[Guide](https://example.com/)" markup="markdown"'), '/', page => leaveMenu(page, 'a'));
published('Tab leaves a menu already open when a nested fragment starts', 'tab-fragment',
  singleItem('button "Item"'), null, async (page, mode, html) => {
    await page.setContent('<main data-exact-tabs><div id="mount"></div></main>');
    const mount = page.locator('#mount');
    // A host can insert the fragment and use its HTML before running its scripts.
    await mount.evaluate((node, source) => { node.innerHTML = source; }, html);
    await press(page, 'Open');
    await mount.evaluate(node => {
      for (const script of node.querySelectorAll('script'))
        script.replaceWith(Object.assign(document.createElement('script'), {text:script.text}));
    });
    await page.getByRole('button', {name:'Item'}).focus();
    await page.keyboard.press('Tab');
    expect(await page.locator(':focus').textContent()).toBe('After');
    expect(await opened(page, 'menu')).toBe(false);
  }, ['--fragment', 'mount']);

published('Tab keeps only the menu that opened a manual popover', 'tab-manual', `component App:
  view:
    column:
      button "Open" popovertarget="menu"
      column id="menu" testId="menu" popover="auto" role="menu":
        button "Item" popovertarget="panel"
      column id="panel" popover="manual" testId="panel":
        button "Write"
      button "After"
`, '/', async page => {
  for (const related of [true, false]) {
    await press(page, 'Open');
    const item = page.getByRole('button', {name:'Item'});
    if (related) await item.click();
    else await page.getByTestId('panel').evaluate(node => node.showPopover());
    await item.focus();
    await page.keyboard.press('Tab');
    expect(await page.locator(':focus').textContent()).toBe('Write');
    expect(await opened(page, 'panel')).toBe(true);
    expect(await opened(page, 'menu')).toBe(related);
    await page.keyboard.press('Tab');
    expect(await page.locator(':focus').textContent()).toBe('After');
    expect(await opened(page, 'menu')).toBe(false);
    await page.getByTestId('panel').evaluate(node => node.hidePopover());
  }
});

published('a static entry keeps the other route’s menu keys', 'entry-keys', `routes nav:
  home "/" render=build
  other "/other" render=build
component App:
  state seen = ""
  action remember(key: string):
    seen = key
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      if top(nav).name == "home":
        link "Other" href="/other"
        button "Menu" popovertarget="menu"
        column id="menu" role="menu" popover="auto" testId="menu" keydown=remember:
          button "Cut"
          button "Copy"
        button "After"
        text seen testId="seen"
      else:
        link "Home" href="/"
        row role="radiogroup" aria-label="Size":
          button "Small" role="radio" aria-checked=true
          button "Large" role="radio" aria-checked=false
`, '/other', async (page, mode) => {
  await page.evaluate(() => { window.entry = true; });
  await page.getByRole('link', {name:'Home'}).click();
  await page.getByRole('link', {name:'Other'}).click();
  await page.getByRole('link', {name:'Home'}).waitFor();
  await page.goBack();
  if (mode === 'development') expect(await page.evaluate(() => window.entry)).toBe(true);
  await press(page, 'Menu');
  await page.getByRole('button', {name:'Cut'}).focus();
  await page.keyboard.press('ArrowDown');
  expect(await text(page, 'seen')).toBe('ArrowDown');
  expect(await page.locator(':focus').textContent()).toBe('Cut');
  await page.keyboard.press('Tab');
  expect(await page.locator(':focus').textContent()).toBe('Copy');
  await page.keyboard.press('Tab');
  expect(await page.locator(':focus').textContent()).toBe('After');
  expect(await opened(page, 'menu')).toBe(false);
});

for (const [kind, opener, action] of [
  ['popovertarget', 'popovertarget="more"', ''],
  ['showPopover', 'id="opener" press=reveal', '  action reveal:\n    showPopover("more", source="opener")'],
]) {
  published(`Tab leaves a menu opened during parsing with ${kind}`, 'early-' + kind,
    `component App:
  state count = 0
${action}
  action pick:
    count = count + 1
  view:
    column:
      button "Menu" popovertarget="menu"
      column id="more" popover="auto" role="menu" aria-label="More" testId="more":
        button "Three" role="menuitem" press=pick
      column id="menu" popover="auto" role="menu" aria-label="Menu" testId="menu":
        button "One" role="menuitem" press=pick
        button "More" role="menuitem" ${opener}
      button "After" press=pick
`, null,
    async (page, mode, html) => {
      const url = 'https://site.example/';
      await page.route(url, route => route.fulfill({contentType: 'text/html', body: ''}));
      await page.goto(url);
      const at = html.lastIndexOf('<script');
      expect(at).toBeGreaterThan(0);
      // Pause after activation, before the script that sets the menu tab stops.
      await page.evaluate(start => { document.open(); document.write(start); }, html.slice(0, at));
      await press(page, 'Menu');
      await page.getByRole('menuitem', {name: 'More'}).click();
      await page.evaluate(end => { document.write(end); document.close(); }, html.slice(at));
      // The inner menu precedes its opener in the document.
      await page.waitForFunction(() =>
        document.querySelector('[data-testid=more] [role=menuitem]').tabIndex === 0);
      await page.getByRole('menuitem', {name: 'More'}).focus();
      await page.keyboard.press('Tab');
      expect(await page.getByTestId('more').evaluate(n => n.contains(document.activeElement))).toBe(true);
      expect([await opened(page, 'menu'), await opened(page, 'more')]).toEqual([true, true]);
      await page.getByRole('menuitem', {name: 'One'}).focus();
      await page.keyboard.press('Shift+Tab');
      expect(await opened(page, 'menu')).toBe(false);
    });
}

for (const [what, name, view, value] of [
  ['text', 'text', 'text fragment(top(nav)) testId="part"', ''],
  ['a link', 'link', 'link "Same part" href=`/other/7#${fragment(top(nav))}` testId="part"', '/other/7#'],
]) published(`${what} of a request page follows the fragment of its address`, `fragment-${name}`, `routes nav:
  home "/" render=request
  item "/item/:id" render=request
  other "/other/:id" render=request
component App:
  view:
    column:
      h1 top(nav).name
      ${view}
      link "Second" href="/item/7#second"
`, '/item/7#first', async page => {
  const shows = part => page.waitForFunction(value => {
    const node = document.querySelector('[data-testid="part"]');
    return (node.getAttribute('href') ?? node.textContent) === value;
  }, value + part);
  await shows('first');
  await page.getByRole('link', {name: 'Second'}).click();
  await shows('second');
  await page.goBack();
  await shows('first');
});

published('a task starts on a page that opens with the fragment it waits for', 'fragment-task', `routes nav:
  home "/" render=request
  about "/about" render=request
component App:
  state shown = false
  action show:
    shown = true
  task reveal when !shown && fragment(top(nav)) == "show":
    after(10, show)
  view:
    column:
      text \`Shown \${shown}\`
      link "About" href="/about"
`, '/#show', page => page.getByText('Shown true', {exact: true}).waitFor());

published('a page without other actions follows its fragment', 'fragment-move', `routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  action open:
    nav = push(nav, "/about")
  task leave when fragment(top(nav)) == "about":
    after(10, open)
  view:
    h1 top(nav).name
`, '/#about', page => heading(page, 'about'));

published('a link of a small page opens a page with its fragment', 'fragment-opened', `routes nav:
  home "/" render=request
  item "/item/:id" render=request
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      text \`Count \${count}\`
      if top(nav).name == "home":
        link "First" href="/item/7#first"
      if top(nav).name == "item":
        text fragment(top(nav)) testId="part"
`, '/', async page => {
  await press(page, 'Add');
  await page.getByText('Count 1', {exact: true}).waitFor();
  await page.getByRole('link', {name: 'First'}).click();
  await page.getByText('first', {exact: true}).waitFor();
  // The page opened the link itself. A new document would start the counter again.
  await page.getByText('Count 1', {exact: true}).waitFor();
});

for (const [what, name, state, shown, query = ''] of [
  ['text', 'text', '', 'text fragment(top(nav)) testId="part"'],
  ['a derive', 'derive', '  derive part = fragment(top(nav))\n', 'text part testId="part"'],
  ['the address of a link beside a button', 'link', '  state count = 0\n  action add:\n    count = count + 1\n',
    'button `Add ${count}` press=add\n        link "Same part" href=`/articles/intro#${fragment(top(nav))}` testId="part"'],
  ['text of a page with a query parameter', 'query', '', 'text fragment(top(nav)) testId="part"', ' ?q: string = ""'],
]) published(`a page beside static documents follows its fragment in ${what}`, 'fragment-documents-' + name, `routes nav:
  home "/"${query} render=request
  article "/articles/:slug" render=build pages=["intro"]
component App:
${state}  view:
    column:
      link "Second part" href="/#second"
      link "Intro" href="/articles/intro"
      if top(nav).name == "home":
        ${shown}
`, '/#first', async page => {
  const shows = part => page.waitForFunction(part => {
    const node = document.querySelector('[data-testid="part"]');
    return (node?.getAttribute('href')?.split('#')[1] ?? node?.textContent) === part;
  }, part);
  await shows('first');
  await page.getByRole('link', {name: 'Second part'}).click();
  await shows('second');
  await page.goBack();
  await shows('first');
  await page.goForward();
  await shows('second');
  // The page after the link has the script with the router.
  await page.getByRole('link', {name: 'Intro'}).click();
  await page.getByTestId('part').waitFor({state: 'detached'});
  await page.goBack();
  await shows('second');
});

for (const [what, name, routes] of [
  ['', 'markdown-link', ''],
  [', beside a guarded page', 'markdown-link-guard', `  account "/account" render=client
    when "no" == "yes" else redirect home
`],
]) {
  published(`a link opens a page whose Markdown the live page beside it cannot draw${what}`, name, `type Article = {
  slug: string,
  body: string,
}
data articles: Article[] = [
  Article(slug="intro", body="Hello **world**"),
  Article(slug="guide", body="Read *more*"),
]
routes nav:
  home "/" render=build
  article "/articles/:slug" render=build pages=["intro", "guide"]
  counter "/counter" render=build
  total "/total" render=build
${routes}component App:
  state count = 0
  state draft = ""
  action add:
    count = count + 1
  action edit(value: string):
    draft = value
  derive open = articles.find(a => a.slug == top(nav).params.slug)
  view:
    column:
      if top(nav).name == "home":
        h1 "home"
      elif top(nav).name == "article":
        match open:
          some(a):
            h1 a.slug
            text a.body markup="markdown"
          none:
            h1 "Missing"
      else:
        h1 top(nav).name
        text \`\${count}\` testId="count"
        button "Add" press=add
        textarea aria-label="Draft" value=draft markup="markdown" input=edit
        link "Total" href="/total"
        link "Home" href="/"
        link "Guide" href="/articles/guide"
`, '/counter', async page => {
    for (const [link, to] of [['Home', 'home'], ['Guide', 'guide']]) {
      await press(page, 'Add');
      // The two pages with actions have one view, so the second one opens in place.
      await page.getByRole('link', {name: 'Total'}).click();
      await heading(page, 'total');
      expect(await text(page, 'count')).toBe('1');
      await page.getByRole('link', {name: link}).click();
      await heading(page, to);
      await page.goto(new URL('/counter', page.url()).href);
    }
  });
}

published('listed pages navigate beside overlapping profile routes', 'listed-profiles', `routes nav:
  home "/" render=build
  docsPage "/en/docs/:slug" render=build pages=["auctions", "payments-fees"]
  studio "/studio/:id" render=cached
  profile "/:username" render=cached
  profileArt "/:username/art" render=cached
component App:
  view:
    column:
      if top(nav).name == "docsPage":
        h1 top(nav).params.slug
        link "Fees" href=path("docsPage", "payments-fees")
      else:
        h1 top(nav).name
`, '/en/docs/auctions', async page => {
  await heading(page, 'auctions');
  await page.getByRole('link', {name: 'Fees'}).click();
  await heading(page, 'payments-fees');
  expect(new URL(page.url()).pathname).toBe('/en/docs/payments-fees');
  const built = await page.request.get(page.url());
  expect(await built.text()).toContain('payments-fees</h1>');
  await page.reload();
  await heading(page, 'payments-fees');
  for (const [path, owner] of [['/studio/art', 'studio'], ['/someone/art', 'profileArt']]) {
    await page.goto(new URL(path, page.url()).href);
    await heading(page, owner);
  }
});

// The link opens the help page in the document of the first page.
const home = 'home "/" render', help = 'help "/help" render';
for (const [what, name, routes, parts, path = '/'] of [
  ['request-rendered', 'reload-request', `${home}=request\n  ${help}=request`, ['state', 'follow']],
  ['build-rendered', 'reload-build', `${home}=build\n  ${help}=build`, ['state', 'follow']],
  ['nested, in an app without an action for links', 'reload-nested',
    `${home}=request:\n    ${help}=request`, ['state']],
  ['beside a page that only a query gives a script', 'reload-query',
    `${home}=request\n  ${help}=request`, ['follow', 'query'], '/?q=x'],
]) {
  const has = (part, source) => parts.includes(part) ? source : '';
  published(`Back after a reload leaves a page without a script: ${what}`, name, `routes nav:
  ${routes}
component App:
${has('state', `  state count = 0
  action add:
    count = count + 1
`)}${has('follow', `  action follow(url: string):
    nav = go(nav, url)
`)}  view:
    column navigationKey=\`\${top(nav).id}\`${has('follow', ' navigate=follow')}:
      h1 top(nav).name
      if top(nav).name == "home":
${has('state', `        button "Add" press=add
        text \`Count \${count}\`
`)}${has('query', `        text searchParam(top(nav), "q")
`)}        link "Help" href="/help"
      if top(nav).name == "help":
        text "No script"
`, path, async page => {
    await page.evaluate(() => { window.same = true; });
    await page.getByRole('link', {name: 'Help'}).click();
    await heading(page, 'help');
    expect(await page.evaluate(() => window.same)).toBe(true);
    await page.reload();
    // A part of the page that is open is no other page.
    await page.evaluate(() => {
      window.same = true;
      location.hash = 'part';
    });
    await page.goBack();
    expect(new URL(page.url()).pathname + new URL(page.url()).hash).toBe('/help');
    await page.goForward();
    await page.goBack();
    expect(await page.evaluate(() => window.same)).toBe(true);
    await page.goBack();
    await heading(page, 'home');
  });
}

for (const [what, name, indented, before, after] of [
  ['a page', 'changing-symbol', view => view, '', ''],
  ['a route', 'changing-symbol-route', view => view.replaceAll('\n', '\n  '), `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
`, `
      else:
        text "Other"`],
]) published(`a press changes a symbol and its name on ${what}`, name, `${before}component App:
  state on = false
  action toggle:
    on = !on
  view:
    column:${after && '\n      if top(nav).name == "home":'}${indented(`
      button "Toggle" press=toggle
      image (on ? "symbol:more" : "symbol:add") alt=(on ? "More" : "Add") testId="symbol"`)}${after}
`, '/',
  async page => {
    const drawn = () => page.getByTestId('symbol').innerHTML();
    const first = await drawn();
    await press(page, 'Toggle');
    await page.getByRole('img', {name: 'More', exact: true}).waitFor();
    expect(await drawn()).not.toBe(first);
    await press(page, 'Toggle');
    await page.getByRole('img', {name: 'Add', exact: true}).waitFor();
    expect(await drawn()).toBe(first);
  });

published('an image takes its symbol or picture from a record and from a state', 'symbol-from-data', `type Item = { id: string, icon: string }
fn items() -> Item[] = [
  Item(id="a", icon="symbol:chart"), Item(id="b", icon="data:image/gif;base64,R0lGODlhAQABAAAAACw="),
  Item(id="c", icon="symbol:sf/unknown")]
component App:
  state on = false
  state chosen = ""
  action toggle:
    on = !on
  action choose(icon: string):
    chosen = icon
  view:
    column:
      button "Toggle" press=toggle
      if on:
        for t in items() key=t.id:
          image t.icon alt="" width=22 height=22 testId="icon"
          button t.id press=choose(t.icon)
      image chosen alt="Chosen" width=22 height=22 testId="chosen"
`, '/',
  async page => {
    await press(page, 'Toggle');
    const drawn = node => `${node.localName}:${node.querySelectorAll('path').length > 0}`;
    const icons = page.getByTestId('icon');
    await icons.first().waitFor();
    // A name without a drawing leaves its square empty.
    expect(await icons.evaluateAll((nodes, drawn) => nodes.map(eval(drawn)), `(${drawn})`))
      .toEqual(['svg:true', 'img:false', 'svg:false']);
    const chosen = () => page.getByTestId('chosen').evaluate((node, drawn) => eval(drawn)(node), `(${drawn})`);
    expect(await chosen()).toBe('img:false');
    await press(page, 'a');
    expect(await chosen()).toBe('svg:true');
    await press(page, 'b');
    expect(await chosen()).toBe('img:false');
  });

published('a symbol that no text in the app names is a missing picture', 'symbol-from-outside', `component App:
  state icon = ""
  action take(value: string):
    icon = value
  view:
    column:
      input value=icon input=take aria-label="Icon"
      image icon alt="Chart" testId="icon"
      text \`Took \${icon}\` testId="took"
`, '/',
  async page => {
    await page.getByLabel('Icon').fill('symbol:chart');
    expect(await text(page, 'took')).toBe('Took symbol:chart');
    expect(await page.getByRole('img', {name: 'Chart'}).evaluate(node => [node.localName, node.naturalWidth]))
      .toEqual(['img', 0]);
  });

published('a loop over fixed values takes a press in each row', 'fixed-loop', `component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      for name in ["First", "Second"] key=name:
        row:
          button name press=add
          text \`\${count}\` testId="row"
`, '/',
  async page => {
    await press(page, 'Second');
    expect(await rows(page)).toEqual(['1', '1']);
    await press(page, 'First');
    expect(await rows(page)).toEqual(['2', '2']);
  });

const iconList = (indent, extra) => `
list virtualized=true height=360 estimated-item-height=36 testId="list":
  for i in range(200) key=i:
    row height=36:
      text \`\${i}\` testId="number"${extra}
      image "symbol:add" alt="" testId="icon"`.replaceAll('\n', `\n${' '.repeat(indent)}`);
// Row 105 appears in an element that showed another row.
const scrolled = async page => {
  // A route shows its heading before its list has rows.
  await page.getByTestId('number').first().waitFor();
  await page.getByTestId('list').evaluate(node => { node.scrollTop = 3600; });
  await page.getByTestId('number').filter({hasText: /^105$/}).waitFor();
  const empty = nodes => nodes.filter(node => !node.childElementCount).length;
  expect(await page.getByTestId('icon').count()).toBeGreaterThan(5);
  expect(await page.getByTestId('icon').evaluateAll(empty)).toBe(0);
};
published('a virtualized list shows a text that its rows share, and keeps their icons',
  'shared-row-text', `component App:
  state word = "a"
  action next:
    word = word + "b"
  view:
    column:${iconList(6, '\n      text word testId="word"')}
      button "Next" press=next
`, '/',
  async page => {
    const words = async () => [...new Set(await page.getByTestId('word').allTextContents())];
    expect(await words()).toEqual(['a']);
    await press(page, 'Next');
    expect(await words()).toEqual(['ab']);
    await scrolled(page);
    expect(await words()).toEqual(['ab']);
    await press(page, 'Next');
    expect(await words()).toEqual(['abb']);
  });

// The first page has a list too, but only the second page has symbols.
published('a list keeps its icons on a route that a link opens', 'later-icons', `${requested.replace(' render=request', '')}${sections('', iconList(8, ''))
    .replace('        h1 "Home"', `        h1 "Home"${iconList(8, '').replace(/\n[^\n]*image[^\n]*/, '').replaceAll(/testId="\w+"/g, '')}`)}`, '/',
  async page => {
    await page.getByRole('link', {name: 'Second'}).click();
    await heading(page, 'Second');
    await scrolled(page);
  });

/** Each row's symbol and title edges from its leading side, by the line boxes of the title. */
const labels = (page, id) => page.evaluate(id => {
  const box = document.querySelector(`[data-testid="${id}"]`);
  const [outer, rtl] = [box.getBoundingClientRect(), getComputedStyle(box).direction === 'rtl'];
  const lead = r => rtl ? outer.right - r.right : r.left - outer.left;
  return [...box.firstElementChild.children].map(row => {
    const range = document.createRange();
    range.selectNodeContents(row.lastElementChild);
    const symbol = row.querySelector('[aria-hidden=true]').getBoundingClientRect();
    return {icon: lead(symbol), width: symbol.width, lines: [...range.getClientRects()].map(lead)};
  });
}, id);
const parts = '../../contract/reference/docs/patterns/dashboard/parts.contract';
published("the dashboard pattern's labels line up, and the link in its group takes the focus",
  'label-parts', `use IconLabel, IconLabels, GroupBox from "./parts.contract"

component App:
  derive stats = [IconLabel(symbol="symbol:chart", title="Due"), IconLabel(symbol="symbol:ellipsis", title="Learned"), IconLabel(symbol="symbol:book", title="Time spent on every lesson this month")]
  view:
    column width=200:
      column testId="ltr":
        IconLabels(items=stats)
      column testId="rtl" direction="rtl":
        IconLabels(items=stats)
      column testId="set":
        IconLabels(items=stats, iconWidth=28, gap=0)
      GroupBox(title="Lessons completed over the last week"):
        svg viewBox="0 0 40 20" width=40 height=20 role="img" aria-label="Lessons a day":
          rect x=0 y=10 width=10 height=10 fill="currentColor"
          rect x=20 y=0 width=10 height=20 fill="currentColor"
        text "12 lessons completed"
        link "Details" href="#details"
`, '/',
  async (page, mode) => {
    if (mode === 'release') expect(await page.locator('script').count()).toBe(0);
    for (const [id, width, gap] of [['ltr', 22.64, 8.36], ['rtl', 22.64, 8.36], ['set', 28, 0]]) {
      const read = await labels(page, id);
      expect(read.map(r => r.lines.length > 1)).toEqual([false, false, true]);
      for (const row of read) {
        expect(row.icon).toBeCloseTo(0, 1);
        expect(row.width).toBeCloseTo(width, 1);
        for (const line of row.lines) expect(Math.abs(line - width - gap)).toBeLessThan(0.1);
      }
    }
    const group = page.getByRole('group', {name: 'Lessons completed over the last week'});
    const title = await group.getByRole('heading', {level: 3}).evaluate(n =>
      ({height: n.offsetHeight, size: parseFloat(getComputedStyle(n).fontSize)}));
    expect(title.height).toBeGreaterThan(2 * title.size);
    expect(await group.getByRole('img', {name: 'Lessons a day'}).count()).toBe(1);
    expect(await group.evaluate(n => getComputedStyle(n).backgroundColor)).not.toBe('rgba(0, 0, 0, 0)');
    await page.keyboard.press('Tab');
    expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Details');
    await page.keyboard.press('Enter');
    expect(new URL(page.url()).hash).toBe('#details');
    expect(await page.locator('[role=list], [role=listitem]').count()).toBe(0);
  }, [], {'parts.contract': await Bun.file(resolve(import.meta.dir, parts)).text()});

test('the dashboard keeps the week columns and their names when captions change', async () => {
  const chart = resolve(import.meta.dir, parts, '../chart');
  await withBrowserApp('chart', async (dir, browser) => {
    const page = await publishedPage(chart, join(dir, 'site'), browser);
    await page.setViewportSize({width: 1032, height: 600});
    const columns = page.getByRole('group');
    const captions = columns.locator('[aria-hidden=true]');
    await captions.evaluateAll(nodes => nodes.forEach(node => node.style.font = '17px Arial'));
    const check = async (name, value) => {
      const column = page.getByRole('group', {name, exact: true});
      expect((await column.boundingBox()).width).toBe(48);
      const caption = column.locator('[aria-hidden=true]');
      await page.waitForFunction(([node, text]) => node.innerText.trim() === text,
        [await caption.elementHandle(), value]);
      return (await caption.boundingBox()).height;
    };
    const english = 'Week 24, 12 lessons';
    const height = await check(english, 'Week\n24');
    expect(await check('Woche 24, 12 Lektionen', '24')).toBe(height);
    await captions.first().evaluate(node => node.style.fontSize = '26px');
    const large = await check(english, '24');
    expect(large).toBeGreaterThan(height);
    await captions.first().evaluate(node => node.style.width = '80px');
    expect(await check(english, 'Week\n24')).toBe(large);
    await captions.first().evaluate(node => node.style.width = '8px');
    expect(await check(english, '24')).toBe(large);
    const clipped = await captions.first().evaluate(node => {
      const box = node.firstElementChild;
      const visible = [...box.children].find(child => getComputedStyle(child).visibility === 'visible');
      return [box.clientWidth, getComputedStyle(box).overflow, visible.offsetWidth > box.clientWidth];
    });
    expect(clipped).toEqual([8, 'hidden', true]);
  });
}, 20000);

for (const [name, attrs] of [['block', ''], ['column', ' display="flex" flex-direction="column"']])
  published(`a list without a style draws its rows as written, ${name}`,
    `plain-list-${name}`, `component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" press=toggle
      list height=200${attrs} testId="list":
        for i in range(200) key=i:
          column flex-shrink=0 testId="row":
            text \`Row \${i}\` height=20
            if open:
              text "More" height=20 testId="more"
`, '/',
    async page => {
      const list = page.getByTestId('list');
      const shown = id => list.evaluate((port, id) => {
        const {top, bottom} = port.getBoundingClientRect();
        return [...port.querySelectorAll(`[data-testid=${id}]`)].filter(node => {
          const box = node.getBoundingClientRect();
          return box.bottom > top && box.top < bottom;
        }).length;
      }, id);
      expect(await list.getAttribute('role')).toBe('list');
      expect([await shown('row'), await shown('more')]).toEqual([10, 0]);
      expect(await page.getByTestId('row').first().evaluate(node => getComputedStyle(node).paddingLeft)).toBe('0px');
      await page.getByRole('button', {name: 'Toggle'}).click();
      expect([await shown('row'), await shown('more')]).toEqual([5, 5]);
      await list.evaluate(port => { port.scrollTop = 4000; });
      expect([await shown('row'), await shown('more')]).toEqual([5, 5]);
      expect(await page.getByTestId('row').count()).toBe(200);
    });

for (const [direction, sign, order] of [['ltr', 1, 'order=0'], ['rtl', -1, '']])
  published(`a strip that keeps every item gives a row it has not shown the estimated width, ${direction}`,
    `row-list-${direction}`, `component App:
  state count = 200
  state guess = 120
  action more:
    count = count + 50
    guess = 84
  view:
    column width=390 direction="${direction}":
      list height=100 virtualized=true display="flex" flex-direction="row" align-items="flex-start" gap=8 scroll-snap-type="x proximity" estimated-item-width=guess testId="list":
        for i in range(count) key=i:
          column testId="row" ${order} scroll-snap-align="center":
            button \`Card \${i}\` width=(i == 1 ? 300 : 80) press=more
`, '/',
    async page => {
      const list = page.getByTestId('list'), card = i => page.getByRole('button', {name: `Card ${i}`, exact: true});
      const center = i => page.getByTestId('row').nth(i).evaluate(node => {
        const {x, width} = node.getBoundingClientRect();
        return x + width / 2;
      });
      const settled = expected => page.waitForFunction(expected => {
        const rows = document.querySelectorAll('[data-testid=row]');
        return Object.entries(expected).every(([i, width]) => rows[i]?.getBoundingClientRect().width === width);
      }, expected);
      await settled({0: 80, 1: 300, 150: 120, 199: 120});
      expect(await center(1) - await center(0)).toBe(sign * (40 + 8 + 150));
      expect(await list.evaluate(node => node.scrollHeight - node.clientHeight)).toBe(0);
      await card(0).focus();
      await page.keyboard.press('Enter');
      await settled({0: 80, 1: 300, 150: 84, 249: 84});
      await card(150).focus();
      // Chromium also measures rows beside the view. After that the focused row stays where it is.
      await settled({0: 80, 1: 300, 145: 80, 150: 80, 155: 80, 249: 84});
      expect(await list.evaluate(node => {
        const seen = node.getBoundingClientRect(), box = document.activeElement.getBoundingClientRect();
        return document.activeElement.textContent === 'Card 150' && box.left >= seen.left && box.right <= seen.right;
      })).toBe(true);
    });

for (const engine of ['chromium', 'webkit', 'firefox']) {
  published(`${engine} switches hint sizes without changing the editor`, `hint-choice-${engine}`, `theme:
  compact="13px"
  roomy="0.75rem"

style Compact:
  ::placeholder:
    font-size="compact"

component App:
  state small = true
  state count = 2
  action toggle:
    small = !small
    count = count + 1
  view:
    column:
      input placeholder="Search by title or author" aria-label="Search" font="-exact-body":
        ::placeholder:
          font-size=(small ? "compact" : "roomy")
      textarea placeholder="Notes" aria-label="Notes" font-size=18:
        ::placeholder:
          font-size=(small ? (count / 2 > 1 ? 14 : 12) : "16px")
      input placeholder="Filter" aria-label="Filter" font-size=19 class=(small ? Compact : none)
      button "Toggle" press=toggle
`, '/', async page => {
    const sizes = () => page.locator('input,textarea').evaluateAll(fields => fields.map(el => [
      getComputedStyle(el, '::placeholder').fontSize, getComputedStyle(el).fontSize,
    ]));
    for (const root of [20, 24]) {
      await page.evaluate(size => document.documentElement.style.fontSize = size + 'px', root);
      const compact = size => [['13px', root + 'px'], [size, '18px'], ['13px', '19px']];
      expect(await sizes()).toEqual(compact(root === 20 ? '12px' : '14px'));
      await press(page, 'Toggle');
      expect(await sizes()).toEqual([[root * 0.75 + 'px', root + 'px'], ['16px', '18px'], ['19px', '19px']]);
      await press(page, 'Toggle');
      expect(await sizes()).toEqual(compact('14px'));
    }
  }, [], {}, engine);

  published(`${engine} keeps the hint size separate from the editor`, `hint-size-${engine}`, `style Hint:
  ::placeholder:
    font-size="0.75rem"

component App:
  state query = ""
  action change(value: string):
    query = value
  view:
    column:
      input value=query input=change placeholder="Search by title or author" aria-label="Search" font="-exact-body":
        ::placeholder:
          font-size=16
          color="#777777"
      textarea class=Hint placeholder="Notes" aria-label="Notes" font="-exact-body"
      input placeholder="Title" aria-label="Title" font-size=14:
        ::placeholder:
          font-size="-exact-body"
      input placeholder="Author" aria-label="Author" font-size=14:
        ::placeholder:
          font-size="calc(50% + 1rem)"
      input placeholder="Zero" aria-label="Zero" font-size=14:
        ::placeholder:
          font-size="0"
`, '/', async page => {
    for (const root of [20, 24]) {
      await page.evaluate(size => document.documentElement.style.fontSize = size + 'px', root);
      for (const [label, hint, body] of [
        ['Search', 16, root], ['Notes', root * 0.75, root], ['Title', root, 14],
        ['Author', root + 7, 14], ['Zero', 0, 14],
      ]) {
        const field = page.getByLabel(label, {exact: true});
        const read = () => field.evaluate(el => [
          getComputedStyle(el, '::placeholder').fontSize, getComputedStyle(el).fontSize,
          el.getBoundingClientRect().height, el.matches(':placeholder-shown'), el.selectionStart,
        ]);
        await field.focus();
        const empty = await read();
        expect(empty.slice(0, 2)).toEqual([hint + 'px', body + 'px']);
        expect(empty.slice(3)).toEqual([true, 0]);
        await field.press('x');
        expect(await read()).toEqual([...empty.slice(0, 3), false, 1]);
        await field.press('Backspace');
        expect(await read()).toEqual(empty);
      }
    }
  }, [], {}, engine);
}

test('WebKit updates the hint size inside a shadow root with a fixed editor size', async () => {
  const {site} = publish('hint-embed', `component App:
  view:
    input placeholder="Author" aria-label="Author" font-size=14:
      ::placeholder:
        font-size="calc(50% + 1rem)"
`, '--embed');
  const browser = await suiteBrowser('webkit'), page = await browser.newPage();
  try {
    await page.route('https://site.example/**', route => route.request().url().endsWith('.js')
      ? route.fulfill({path: join(site, 'index.js')})
      : route.fulfill({contentType: 'text/html', body: '<!doctype html><div id="mount"></div>'}));
    await page.goto('https://site.example/');
    await page.evaluate(async () => { (await import('/index.js')).mount(document.querySelector('#mount')); });
    const field = page.getByLabel('Author');
    for (const root of [20, 24]) {
      await page.evaluate(size => document.documentElement.style.fontSize = size + 'px', root);
      expect(await field.evaluate(el => [getComputedStyle(el).fontSize, getComputedStyle(el, '::placeholder').fontSize]))
        .toEqual(['14px', root + 7 + 'px']);
    }
  } finally {
    await browser.close();
  }
}, 120000);
