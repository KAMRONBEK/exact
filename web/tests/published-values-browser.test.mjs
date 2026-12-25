import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {importMap, policyOf} from './route-loading/publication-host.mjs';
import {
  doubled, heading, press, publishedPages, requested, rows, sections, tabbed, text,
} from './support/published-pages.mjs';

const {publish, published} = publishedPages();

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
