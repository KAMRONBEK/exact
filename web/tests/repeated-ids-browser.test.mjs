import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {press, publishedPages, text} from './support/published-pages.mjs';

const {place, publish, published} = publishedPages();
const hello = JSON.parse(readFileSync(resolve(import.meta.dir, '../../apps/hello/app.json'), 'utf8'));
const files = {'app.json': JSON.stringify({...hello, data: ['kind'], web_shortcuts: {in_editors: [], when_hidden: ['chord']}})};

const app = (state, view) => `component App:
  state items = ["a", "b", "c"]
  state said = ""
${state}
  action drop(item: string, before: string?, e: ReorderEvent):
    said = \`\${item}/\${before ?? "end"}/\${e.from}/\${e.to}\`
  action focused(e: FocusEvent):
    said = \`focus \${e.target}\`
  action find:
    said = querySelectorAll("[data-kind~=\\"field\\"]").join(",")
  action leave:
    blur("field")
  action chord:
    said = "chord"
  view:
${view}
`;
const list = (indent, name) => `text said testId=${name('said')}
button "Find" press=find testId=${name('find')}
input id="field" aria-label="Field" value="" focusin=focused submit=leave data-kind="field" testId=${name('field')}
button id="chord" press=chord aria-keyshortcuts="F2" display="none":
  text "Chord"
list id="order" virtualized=true reorderdrop=drop height=160 testId=${name('order')}:
  for i in items key=i:
    row height=40:
      box reorderFor="order" width=40 height=40 touch-action="none" aria-label=i
      text i`.replaceAll(/^/gm, ' '.repeat(indent));

// Drives the parts whose test ids end with `of`.
async function drive(page, of) {
  const part = name => page.getByTestId(`${name}-${of}`);
  const said = value => part('said').filter({hasText: new RegExp(`^${value}$`)}).waitFor();
  const grip = name => part('order').getByLabel(name, {exact: true});
  await part('order').locator('[data-reorderfor][tabindex="0"]').first().waitFor();
  const to = await grip('a').boundingBox();
  await grip('c').hover();
  await page.mouse.down();
  await page.mouse.move(to.x + 4, to.y + 2, {steps: 12});
  await page.mouse.up();
  await said('c/a/order/order');
  await part('field').focus();
  await said('focus field');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.activeElement === document.body);
  await page.keyboard.press('F2');
  await said('chord');
}

const routed = 'routes nav:\n  home "/"\n    sort "/sort/:id"\n\n' + app(`  action open(to: string):
    nav = push(nav, to)`, `    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\`:
            button "One" press=open("/sort/1")
        if e.name == "sort":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0 background-color="white":
            button "Two" press=open("/sort/2")
${list(12, name => `\`${name}-\${e.params.id}\``)}`);
const looped = app('', `    column:
      for group in ["1", "2"] key=group:
        column:
${list(10, name => `\`${name}-\${group}\``)}`);

for (const engine of ['chromium', 'webkit', 'firefox']) {
  published(`each open visit reorders its own list and reads its own ids (${engine})`,
    `visits-${engine}`, routed, '/', async page => {
      await press(page, 'One');
      await drive(page, '1');
      await page.getByTestId('find-1').click();
      expect(await text(page, 'said-1')).toBe('field');
      await press(page, 'Two');
      await drive(page, '2');
      await page.goBack();
      await page.getByTestId('order-1').waitFor();
      await drive(page, '1');
    }, [], files, engine);
  published(`each row reorders its own list and reads its own ids (${engine})`,
    `rows-${engine}`, looped, '/', async page => {
      await drive(page, '1');
      await drive(page, '2');
      await page.getByTestId('find-2').click();
      expect(await text(page, 'said-2')).toBe('field,field');
    }, [], files, engine);
}

const referring = `component App:
  state said = ""
  action say(what: string):
    said = what
  action open:
    showModal("panel")
  view:
    column:
      text said testId="said"
      button "Open" press=open
      dialog id="panel" aria-labelledby="first-name":
        Title(name="first")
        Title(name="second")
        column id="menu" popover="auto":
          text "Menu"
        Item(label="Save", press=say("save"))
        Item(label="Apply", press=say("apply"))
        Item(label="More", menu="menu", press=say("more"))
component Title(name: string):
  view:
    column:
      text name id=\`\${name}-name\`
component Item(label: string, menu: string = "", press: action()):
  view:
    column:
      button press=press popovertarget=menu appearance="none":
        text label
`;
// The calls that name no menu share a body, and so do the titles, whose ids the dialog reads.
published('a dialog finds the ids in the bodies that its calls share', 'referring', referring, '/', async page => {
  await press(page, 'Open');
  await page.getByRole('dialog', {name: 'first', exact: true}).waitFor();
  const targets = () => page.locator('dialog button').evaluateAll(all => all.map(b => b.popoverTargetElement?.id));
  expect(await targets()).toEqual([undefined, undefined, 'menu']);
  for (const name of ['Save', 'Apply', 'More']) {
    await press(page, name);
    expect(await text(page, 'said')).toBe(name.toLowerCase());
    expect(await page.locator('[popover]:popover-open').count()).toBe(name === 'More' ? 1 : 0);
  }
}, [], {'app.json': JSON.stringify({...hello, web_mounted_references: true})});

const opens = (action, body) => `component App:
  action ${action}:
    showModal("panel")
  view:
    column:
${body}
`;
const selects = `component App:
  state said = ""
  state draft = "hello world"
  action edit(value: string):
    draft = value
  action chosen(e: InputEvent):
    said = \`\${e.selectionStart} \${e.selectionEnd}\`
  action read(e: Selection):
    said = e.text
  action leave:
    blur("field")
  view:
    column:
      text said testId="said"
      input id="field" value=draft input=edit selectionchange=chosen submit=leave aria-label="Field"
      textarea value=draft input=edit selectionchange=chosen aria-label="Area"
      text "Readable words" user-select="text" selectionchange=read
`;

// Opens a page whose `#a` and `#b` each hold the app, and gives the second one to `check`.
// With `alone` the app is the page.
async function mounted({site}, {shadow, fragment, alone, engine}, check) {
  const html = fragment || alone ? readFileSync(join(site, 'index.html'), 'utf8') : '';
  const body = alone ? html : fragment ? `<div id="a"></div><div id="b"><div id="part"><template shadowrootmode="open">${html}</template></div></div>`
    : `<div id="a"></div><div id="b"></div><script type="module">
      import {mount} from '/index.js';
      for (const host of [a, b]) mount(host, {shadow: ${shadow}});
    </script>`;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request => {
    const {pathname} = new URL(request.url);
    if (pathname === '/favicon.ico') return new Response(null, {status: 204});
    return pathname === '/' ? new Response('<!doctype html>' + body, {headers: {'content-type': 'text/html'}})
      : new Response(Bun.file(join(site, pathname)));
  }});
  const browser = await suiteBrowser(engine);
  const page = await browser.newPage(), errors = [];
  page.setDefaultTimeout(5000);
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.goto(server.url.href);
    await check(page.locator(alone ? 'body' : '#b'), page);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    server.stop(true);
  }
}

const row = opens('open(n: number)', `      for n in [1] key=n:
        column:
          button "Open" press=open(n)
          dialog id="panel" aria-label="Panel":
            text "Panel"`);
for (const [name, source, manifest] of [
  ['dialog', opens('open', `      button "Open" press=open
      dialog id="panel" aria-label="Panel":
        text "Panel"`)],
  // A repeated dialog has an id of its own in each row.
  ['row', row],
  // Here the only row takes the id that the app wrote.
  ['mounted reference', row, {web_mounted_references: true}],
]) test(`showModal opens the dialog of its own mount without a shadow root (${name})`, async () => {
  const app = 'modal-' + name.replace(' ', '-');
  place(app, {'app.json': JSON.stringify({...hello, ...manifest})});
  await mounted(publish(app, source, '--embed'), {shadow: false}, async (second, page) => {
    const modal = () => page.locator('dialog').evaluateAll(all => all.map(dialog => dialog.matches(':modal')));
    await press(second, 'Open');
    await second.getByRole('dialog').waitFor();
    expect(await modal()).toEqual([false, true]);
    await page.keyboard.press('Escape');
    await press(page.locator('#a'), 'Open');
    await page.locator('#a').getByRole('dialog').waitFor();
    expect(await modal()).toEqual([true, false]);
  });
}, 120000);

for (const [name, flags, mode] of [
  ['an embed in a shadow root', ['--embed'], {shadow: true}],
  ['an embed without one', ['--embed'], {shadow: false}],
  ['a fragment in a shadow root', ['--fragment', 'part'], {fragment: true}],
]) test(`selections and blur reach ${name}`, async () => {
  await mounted(publish('selects', selects, ...flags), mode, async (second, page) => {
    const said = value => second.getByTestId('said').getByText(value, {exact: true}).waitFor();
    for (const label of ['Field', 'Area']) {
      const field = second.getByLabel(label);
      await field.press('ControlOrMeta+a');
      await said('0 11');
      await field.press('Home');
      await said('0 0');
      await page.keyboard.press('Shift+ArrowRight');
      await said('0 1');
    }
    await second.getByText('Readable words').dblclick({position: {x: 20, y: 8}});
    await said('Readable');
    await second.getByLabel('Field').press('Enter');
    await page.waitForFunction(() => document.activeElement === document.body);
  });
}, 120000);

const reads = `component App:
  state said = ""
  state items = ["a", "b", "c"]
  action focused(e: FocusEvent):
    said = \`focus \${e.target} from \${e.relatedTarget ?? "none"}\`
  action typed(key: string, e: KeyboardEvent):
    said = \`key \${e.target}\`
  action pressed(e: MouseEvent):
    said = \`press \${e.target}\`
  action down(e: PointerEvent):
    said = \`down \${e.target}\`
  action find:
    said = \`found \${querySelectorAll("[data-kind~=\\"field\\"]").join(",")}\`
  action settled(e: SnapEvent):
    said = \`snap \${e.snapTargetInline?.id ?? "none"}\`
  action shaped(bw: number, bh: number, pw: number, ph: number):
    items = items
  action released(x: number, y: number, scale: number, vx: number, vy: number, vscale: number):
    said = \`photo \${x > 0 ? "moved" : "still"}\`
  action drop(item: string, before: string?, e: ReorderEvent):
    said = \`\${item} before \${before ?? "end"} in \${e.from} and \${e.to}\`
  view:
    column:
      text said testId="said"
      column focusin=focused:
        input id="field" aria-label="Field" value="" keydown=typed data-kind="field"
        input id="other" aria-label="Other" value=""
      button "Press" id="press" press=pressed
      box id="pad" aria-label="Pad" role="group" width=40 height=20 pointerdown=down
      button "Find" press=find
      for name in ["x", "y"] key=name:
        column:
          button name id="row" press=pressed
          box id="spot" aria-label=\`Spot \${name}\` role="group" width=40 height=20 pointerdown=down
      scroll testId="shelf" width=200 height=40 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=settled:
        row:
          box id="one" width=200 height=30 flex-shrink=0 scroll-snap-align="start"
          box id="two" width=200 height=30 flex-shrink=0 scroll-snap-align="start"
      column overflow="hidden" width=100 height=60:
        column id="photo" width="100%" height="100%" translate="0px 0px" scale=1:
          column transformDragFor="photo" transformgeometry=shaped transformrelease=released testId="handle" width="100%" height="100%":
            text "Photo"
      list id="order" virtualized=true reorderdrop=drop height=120:
        for i in items key=i:
          row height=40:
            box reorderFor="order" width=40 height=40 touch-action="none" aria-label=i
            text i
`;
for (const [name, flags, mode] of [
  ['an embed in a shadow root', ['--embed'], {shadow: true}],
  ['an embed without one', ['--embed'], {shadow: false}],
  ['a page of its own', [], {alone: true}],
]) test(`an app reads the ids that it wrote in ${name}`, async () => {
  place('reads', files);
  await mounted(publish('reads', reads, ...flags), mode, async (second, page) => {
    const said = second.getByTestId('said'), heard = [];
    // Keeps what the app says next.
    const hear = async act => {
      const before = await said.textContent();
      await act();
      await said.filter({hasNotText: before || /^$/}).waitFor();
      heard.push(await said.textContent());
    };
    await hear(() => second.getByLabel('Other').focus());
    await hear(() => second.getByLabel('Field').focus());
    await hear(() => page.keyboard.press('a'));
    await hear(() => second.getByRole('button', {name: 'Press'}).click());
    await hear(() => second.getByLabel('Pad').click());
    await hear(() => second.getByRole('button', {name: 'Find'}).click());
    await hear(() => second.getByRole('button', {name: 'y'}).click());
    await hear(() => second.getByLabel('Spot y').click());
    await hear(() => second.getByTestId('shelf').evaluate(node => node.scrollTo(200, 0)));
    await second.locator('[data-reorderfor][tabindex="0"]').first().waitFor();
    await second.getByTestId('handle').hover();
    const from = await second.getByTestId('handle').boundingBox();
    await page.mouse.down();
    await page.mouse.move(from.x + 80, from.y + 30, {steps: 6});
    await hear(() => page.mouse.up());
    await second.getByLabel('c', {exact: true}).hover();
    const to = await second.getByLabel('a', {exact: true}).boundingBox();
    await page.mouse.down();
    await page.mouse.move(to.x + 4, to.y + 2, {steps: 12});
    await hear(() => page.mouse.up());
    expect(heard).toEqual(['focus other from none', 'focus field from other', 'key field', 'press press',
      'down pad', 'found field', 'press row', 'down spot', 'snap two', 'photo moved', 'c before a in order and order']);
  });
}, 120000);

// A click in the reader gives a caret, and a drag gives a range. The preview reports each selection.
const sources = `component App:
  state said = ""
  state draft = "plain words"
  action pick(s: Selection):
    said = \`\${s.start}/\${s.end} \${s.text}\`
  action change:
    draft = "other source"
  view:
    column user-select="text":
      text said testId="said" height=20
      button "Change" press=change
      text "some words" testId="reader" align-self="flex-start" selectionchange=pick data-markdown-source-selection="true"
      column data-markdown-source=draft selectionchange=pick:
        text "plain words" testId="preview"
`;
for (const [name, flags, mode] of [
  ['an embed in a shadow root', ['--embed'], {shadow: true}],
  ['an embed without one', ['--embed'], {shadow: false}],
  ['a fragment in a shadow root', ['--fragment', 'part'], {fragment: true}],
]) test(`source selections work in ${name}`, async () => {
  place('sources', {'app.json': JSON.stringify({...hello, data: ['markdown-source', 'markdown-source-selection']})});
  await mounted(publish('sources', sources, ...flags), mode, async (second, page) => {
    const said = value => second.getByTestId('said').getByText(value, {exact: true}).waitFor();
    const box = await second.getByTestId('reader').boundingBox(), y = box.y + box.height / 2;
    await page.mouse.click(box.x + box.width - 1, y);
    await said('10/10');
    await page.mouse.move(box.x + 1, y);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width - 1, y, {steps: 5});
    await page.mouse.up();
    await said('0/10 some words');
    await second.getByTestId('preview').dblclick({position: {x: 5, y: 8}});
    await said('0/5 plain');
    // A new source ends the selection, also when the text on the page stays.
    await second.getByRole('button', {name: 'Change'}).evaluate(button => button.click());
    await said('0/0');
  });
}, 120000);

const drawingApp = `component App:
  state other = false
  action swap:
    other = !other
  view:
    column:
      button "Swap" press=swap
      svg width=40 height=40:
        defs:
          linearGradient id="ink":
            stop offset=0 stop-color="red"
          linearGradient id="wash":
            stop offset=0 stop-color="blue"
          path id="mark" d="M0 0h10v40h-10z"
          path id="bar" d="M0 0h20v40h-20z"
        rect width=40 height=40 fill=(other ? "url(#wash)" : "url(#ink)"):
          @media (min-width: 600px):
            stroke="url(#wash)"
        use href=(other ? "#bar" : "#mark")
        circle r=9 fill="url(#page)"
        use href="#page"
`;

// Styles that the publisher moves from the elements to the sheet of the app.
const sheetApp = `type Window = {pointer: string}

component App:
  resource viewport = exactViewport() as shape Window
  view:
    svg width=40 height=40:
      defs:
        linearGradient id="ink":
          stop offset=0 stop-color="red"
        linearGradient id="wash":
          stop offset=0 stop-color="blue"
        clipPath id="half":
          rect width=20 height=40
${'      rect width=40 height=40 fill="url(#ink)" stroke="url(#wash)" clip-path="url(#half)"\n'.repeat(4)}\
      circle r=9 fill=(viewport.pointer == "coarse" ? "url(#wash)" : "url(#ink)")
`;

for (const engine of ['chromium', 'firefox', 'webkit']) {
  test(`two light DOM mounts draw with their own SVG references in ${engine}`, async () => {
    const app = publish('drawing-' + engine, drawingApp, '--embed');
    await mounted(app, {shadow: false, engine}, async (second, page) => {
      const drawing = host => host.evaluate(root => {
        const svg = root.querySelector('svg'), style = getComputedStyle(svg.querySelector('rect'));
        const target = value => {
          const id = value.split('#')[1]?.split(/[")]/)[0], node = document.getElementById(id);
          return svg.contains(node) ? id.split('-').at(-1) : value;
        };
        const use = svg.querySelector('use');
        return [target(style.fill), target(style.stroke), target(use.getAttribute('href')), use.getBBox().width];
      });
      expect(await drawing(second)).toEqual(['ink', 'wash', 'mark', 10]);
      await second.getByRole('button').click();
      expect(await drawing(second)).toEqual(['wash', 'wash', 'bar', 20]);
      expect(await drawing(page.locator('#a'))).toEqual(['ink', 'wash', 'mark', 10]);
      // The drawing does not hold `page`, so its references mean an element of the page around it.
      expect(await second.evaluate(root => [getComputedStyle(root.querySelector('circle')).fill,
        root.querySelector('use:last-of-type').getAttribute('href')])).toEqual(['url("#page")', '#page']);
    });
  }, 30000);

  test(`a drawing whose styles are in the sheet of the app uses its own definitions in ${engine}`, async () => {
    const app = publish('sheet-' + engine, sheetApp, '--embed');
    for (const shadow of [false, true]) await mounted(app, {shadow, engine}, async (second, page) => {
      for (const host of [second, page.locator('#a')]) expect(await host.evaluate(host => {
        const svg = (host.shadowRoot ?? host).querySelector('svg');
        const target = value => {
          const id = value.split('#')[1]?.split(/[")]/)[0], node = svg.getRootNode().getElementById(id);
          return svg.contains(node) ? id.split('-').at(-1) : value;
        };
        const rect = getComputedStyle(svg.querySelector(':scope>rect')), circle = getComputedStyle(svg.querySelector('circle'));
        return [rect.fill, rect.stroke, rect.clipPath, circle.fill].map(target);
      })).toEqual(['ink', 'wash', 'half', 'ink']);
    });
  }, 30000);
}

// The sheet names the definitions of both badges, and the last shape can outlive its own. A row
// key and two names hold characters that end a URL.
const namesApp = `type Window = {pointer: string}

component App:
  resource viewport = exactViewport() as shape Window
  state held = true
  action drop:
    held = false
  view:
    column:
      button "Drop" press=drop
      Badge(ink="red")
      Badge(ink="blue")
      svg width=40 height=40:
        defs:
          linearGradient id="edge(ink)":
            stop offset=0 stop-color="red"
          linearGradient id="soft shade":
            stop offset=0 stop-color="blue"
        rect width=40 height=40 fill="url('#edge(ink)')" stroke=(held ? "url('#soft shade')" : "url('#edge(ink)')")
      for name in ["d')", "a b"] key=name:
        svg width=40 height=40:
          defs:
            linearGradient id="wash":
              stop offset=0 stop-color=(name == "a b" ? "red" : "blue")
          rect width=40 height=40 fill=(held ? "url(#wash)" : "none") stroke="url(#wash)"
      svg width=40 height=40:
        if held:
          linearGradient id="page":
            stop offset=0 stop-color="red"
        circle r=9 fill=(viewport.pointer == "coarse" ? "none" : "url(#page)") stroke="url(#page)"
component Badge(ink: string):
  resource viewport = exactViewport() as shape Window
  view:
    svg width=40 height=40:
      defs:
        linearGradient id="ink":
          stop offset=0 stop-color=ink
      rect width=40 height=40 fill=(viewport.pointer == "coarse" ? "none" : "url(#ink)"):
        @media (min-width: 600px):
          stroke="url(#ink)"
`;
for (const engine of ['chromium', 'firefox', 'webkit']) {
  test(`light DOM mounts tell apart every form of a reference in ${engine}`, async () => {
    const app = publish('names-' + engine, namesApp, '--embed');
    await mounted(app, {shadow: false, engine}, async (second, page) => {
      // For each shape, whether its fill and stroke name a gradient of its own drawing.
      const own = host => host.evaluate(root => [...root.querySelectorAll('svg')].map(svg => {
        const shape = svg.querySelector(':scope>rect,:scope>circle'), style = getComputedStyle(shape);
        return [style.fill, style.stroke].map(value => {
          if (!value.startsWith('url(')) return value;
          const id = /^url\((["']?)#(.*?)\1\)/.exec(value)[2].replace(/\\(.)/g, '$1');
          return svg.contains(document.getElementById(id)) || id;
        });
      }));
      const none = 'none';
      const before = [[true, true], [true, true], [true, true], [true, true], [true, true], [true, true]];
      for (const host of [second, page.locator('#a')]) expect(await own(host)).toEqual(before);
      await second.getByRole('button').click();
      expect(await own(second)).toEqual([[true, true], [true, true], [true, true], [none, true], [none, true], ['page', 'page']]);
      expect(await own(page.locator('#a'))).toEqual(before);
    });
  }, 30000);
}

// The type pass leaves a component with eight calls unexpanded.
const leaves = '      Leaf(label="leaf")\n'.repeat(8);
const buttonParts = `component Leaf(label: string):
  view:
    text label
component MyBtn(label: string, id: string = ""):
  slot
  state downs = 0
  action pressDown:
    downs = downs + 1
  view:
    button id=id appearance="none" pointerdown=pressDown testId=label:
      children
      text \`\${downs}\`
`;
const button = (label, id, indent = '      ') =>
  `${indent}MyBtn(label=${label}${id ? `, id=${id}` : ''}):\n${indent}  text ${label}\n`;

// The pressed button has neither a test id nor an id.
const pressed = async (page, name) => {
  await press(page, name);
  const focused = await page.waitForFunction(() => document.activeElement.dataset.testid || document.activeElement.id);
  return focused.jsonValue();
};

published('a command finds its element among buttons that share a body', 'shared-targets', `component App:
  state live = "live"
  action goOther:
    focus("other")
  action goFixed:
    focus("b")
  action goLive:
    live = "later"
    focus("later")
  view:
    column:
      button "Go other" press=goOther
      button "Go fixed" press=goFixed
      button "Go live" press=goLive
      button "Other" id="other"
${leaves}${button('"none"')}${button('"fixed"', '"b"')}${button('"computed"', 'live')}${buttonParts}`, '/',
async page => {
  expect(await pressed(page, 'Go other')).toBe('other');
  expect(await pressed(page, 'Go fixed')).toBe('fixed');
  expect(await pressed(page, 'Go live')).toBe('computed');
  await page.getByTestId('fixed').click();
  expect(await page.getByTestId('fixed').textContent()).toBe('fixed1');
  expect(await page.getByTestId('none').textContent()).toBe('none0');
});

published('a command finds the element of its own row when every row has the id', 'row-targets', `component App:
  action go:
    focus("b")
  view:
    column:
${leaves}      for row in ["one", "two"] key=row:
        column:
          button \`Go \${row}\` press=go
${button('`${row} a`', '"a"', '          ')}${button('`${row} b`', '"b"', '          ')}${buttonParts}`, '/',
async page => {
  expect(await pressed(page, 'Go two')).toBe('two b');
  expect(await pressed(page, 'Go one')).toBe('one b');
});

published('a command finds the element of its own page when two pages have the id', 'page-targets', `routes nav:
  home "/" render=build Home
  doc "/docs" render=build Doc
component App:
  view:
    main:
      outlet
component Home:
  action go:
    focus("a")
  view:
    column:
      button "Go home" press=go
      a "Docs" href="/docs"
${button('"home"', '"a"')}component Doc:
  action go:
    focus("a")
  view:
    column:
      button "Go docs" press=go
${button('"docs"', '"a"')}${buttonParts}`, '/', async page => {
  expect(await pressed(page, 'Go home')).toBe('home');
  await page.getByText('Docs', {exact: true}).click();
  expect(await pressed(page, 'Go docs')).toBe('docs');
  await page.goBack();
  expect(await pressed(page, 'Go home')).toBe('home');
});

published('a command finds the element of its own screen in an authored stack', 'stack-targets', `routes nav:
  home "/" render=build
  doc "/docs" render=build
  notfound render=build
component App:
  action go:
    focus("field-search")
  action open:
    nav = push(nav, "/docs")
  view:
    column:
${leaves}      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\`:
            button "Go home" press=go
            button "Docs" press=open
            Field(label="home", kind="search")
        if e.name == "doc":
          column navigationKey=\`\${e.id}\`:
            button "Go docs" press=go
${button('"docs"', '"field-search"', '            ')}component Field(label: string, kind: string):
  view:
    MyBtn(label=label, id=\`field-\${kind}\`):
      text label
${buttonParts}`, '/', async page => {
  expect(await pressed(page, 'Go home')).toBe('home');
  await press(page, 'Docs');
  expect(await pressed(page, 'Go docs')).toBe('docs');
});

published('a command finds the element of its own visit when a route is open twice', 'visit-targets', `routes nav:
  home "/"
    sort "/sort/:id"
component App:
  action go:
    focus("field-search")
  action open(to: string):
    nav = push(nav, to)
  view:
    column:
${leaves}      Field(label="p", kind="p")
      Field(label="q", kind="q")
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\`:
            button "One" press=open("/sort/1")
        if e.name == "sort":
          column navigationKey=\`\${e.id}\` position="absolute" inset=0 background-color="white":
            button "Two" press=open("/sort/2")
            button \`Go \${e.params.id}\` press=go
            Field(label=e.params.id, kind="search")
component Field(label: string, kind: string):
  derive target = \`field-\${kind}\`
  view:
    MyBtn(label=label, id=target):
      text label
${buttonParts}`, '/', async page => {
  await press(page, 'One');
  expect(await pressed(page, 'Go 1')).toBe('1');
  await press(page, 'Two');
  expect(await pressed(page, 'Go 2')).toBe('2');
  await page.goBack();
  expect(await pressed(page, 'Go 1')).toBe('1');
});

for (const [how, derive, id, target] of [
  ['a derive', '  derive target = kind\n', 'target', 'a'],
  ['a sum', '', '("x-" + kind)', 'x-a'],
  ['a condition', '', '(kind == "p" ? "other" : kind)', 'a'],
]) published(`a command finds the element of its own row when ${how} makes the id`, `row-${target}-${derive.length}-${id.length}`, `component App:
  action go:
    focus("${target}")
  view:
    column:
${leaves}${button('"s"')}${button('"t"')}      Field(label="p", kind="p")
      Field(label="q", kind="q")
      for row in ["1", "2"] key=row:
        column:
          button \`Go \${row}\` press=go
          Field(label=row, kind="a")
component Field(label: string, kind: string):
${derive}  state downs = 0
  action down:
    downs = downs + 1
  view:
    button id=${id} appearance="none" pointerdown=down testId=label:
      text \`\${downs}\`
${buttonParts}`, '/', async page => {
  expect(await pressed(page, 'Go 2')).toBe('2');
  expect(await pressed(page, 'Go 1')).toBe('1');
});
