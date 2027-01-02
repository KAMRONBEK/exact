import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
// Every kind of control, with a name for its place.
const controls = (place, indent) => [
  `input value=words input=word testId="${place}-text" aria-label="Text"`,
  `textarea value=notes input=note testId="${place}-area" aria-label="Notes"`,
  `input type="checkbox" checked=agreed change=agree testId="${place}-check" aria-label="Agree"`,
  `input type="checkbox" role="switch" checked=on change=turn testId="${place}-switch" aria-label="On"`,
  `input type="range" min=0 max=10 value=level input=slide testId="${place}-range" aria-label="Level"`,
  `select value=size change=pick testId="${place}-select" aria-label="Size":`,
  '  option "Small" value="s"',
  '  option "Large" value="l"',
  'for n in [1, 2] key=n:',
  `  button \`Row \${n}\` press=count(n) testId=\`${place}-row-\${n}\``,
].map(line => ' '.repeat(indent) + line).join('\n');
const state = `  state words = "a"
  state notes = "b"
  state agreed = false
  state on = false
  state level = 5
  state size = "s"
  state presses = 0
  action word(value: string):
    words = value
  action note(value: string):
    notes = value
  action agree(value: bool):
    agreed = value
  action turn(value: bool):
    on = value
  action slide(value: number):
    level = value
  action pick(value: string):
    size = value
  action count(n: number):
    presses = presses + n
`;
const page = `component App:
${state}  state locked = true
  state shut = false
  action open:
    showModal("panel")
  action shutDialog:
    shut = true
  action aim:
    focus("live")
  action aimOff:
    focus("off")
  view:
    column:
      button "Open" testId="open" press=open
      text \`\${words} \${notes} \${agreed} \${on} \${level} \${size} \${presses}\` testId="read"
      column inert=locked:
        text "Page"
        dialog id="panel" testId="panel" aria-label="Panel" inert=shut:
          column:
${controls('live', 12)}
            input id="live" value=words input=word aria-label="Live"
            button "Key" press=count(10) aria-keyshortcuts="F2"
            button "Aim" press=aim testId="aim"
            button "Aim off" press=aimOff testId="aim-off"
            button "Shut" testId="shut" press=shutDialog
            row role="radiogroup" aria-label="Side":
              button "A" role="radio" aria-checked=(size == "s") press=pick("s") testId="side-a"
              button "B" role="radio" aria-checked=(size == "l") press=pick("l") testId="side-b"
            column inert=true:
              input id="off" value=words input=word aria-label="Off"
              button "Off key" press=count(100) aria-keyshortcuts="F4"
${controls('off', 14)}
`;
// Buttons of one shape share one function, which also asks whether the button is inert.
const shaped = `component App:
  state title = "First"
  state label = "Other"
  state version = 1
  derive summary = version + 1
  action choose(value: string):
    title = value
  action rename(value: string):
    label = value
  action open:
    showModal("panel")
  view:
    column:
      input value=label input=rename change=rename aria-label="Label"
      text \`\${summary} \${label} \${title}\` testId="read"
      for item in [1] key=item:
        text title
        text label
      button "Open" press=open testId="open"
      column inert=true:
        dialog id="panel" aria-label="Panel":
          column:
            button press=choose("North") testId="north":
              text title
          column:
            button press=choose("South") testId="south":
              text label
`;
// A page that another page covers takes no input, also in a dialog that it left open.
const routed = `routes nav:
  home "/"
  away "/away"
component App:
  state words = "a"
  action word(value: string):
    words = value
  action open:
    showModal("panel")
  action leave:
    nav = go(nav, "/away")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      text words testId="read"
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\`:
          text visit.name testId=\`at-\${visit.name}\`
          if visit.name == "home":
            button "Open" testId="open" press=open
            column inert=true:
              dialog id="panel" aria-label="Panel":
                input value=words input=word aria-label="Words" testId="field"
                button "Leave" press=leave testId="leave"
`;
// A dialog that waits on a covered page must leave the new page usable, and come back with its own.
const covered = `routes nav:
  home "/" Home
  away "/away" Away
component App:
  state presses = 0
  state closes = 0
  provide:
    count = count
    closed = closed
  action count:
    presses = presses + 1
  action closed:
    closes = closes + 1
  view:
    main navigationKey=\`\${top(nav).id}\`:
      text \`\${presses} \${closes}\` testId="read"
      outlet
component Home:
  inject:
    closed: action()
  action open:
    showModal("panel")
  action leave:
    nav = push(nav, "/away")
  action played:
    close("panel")
  view:
    column:
      button "Open" testId="open" press=open
      dialog id="panel" aria-label="Panel" close=closed:
        audio src="https://tone.invalid/tone.wav" preload="none" ended=played testId="tone"
        button "Leave" press=leave testId="leave"
        button "Finish" press=leave commandfor="panel" command="close" testId="finish"
component Away:
  inject:
    count: action()
  view:
    column:
      h1 "Away" testId="at-away"
      button "Count" press=count testId="count"
`;
// Give short pages enough visible text for WebKit to paint while the script is held.
// https://bugs.webkit.org/show_bug.cgi?id=252413
const instructions = `      text "${'Open the panel to add to the total. '.repeat(10)}"\n`;
// The browser opens this dialog itself, so a person can act in it before the script arrives. The page
// records presses alone in one way and presses with edits in another.
const early = (field = '') => `component App:
  state total = 0
  state words = "a"
  action add(n: number):
    total = total + n
  action word(value: string):
    words = value
  action ask:
    showModal("panel")
  view:
    column:
      button "Open" testId="open" commandfor="panel" command="show-modal"
      button "Ask" press=ask
      text \`\${total} \${words}\` testId="read"
      column inert=true:
        dialog id="panel" aria-label="Panel":
          button "Add" press=add(1) testId="add"
          button "More" press=add(10) testId="more"
${field}${instructions}`;
const field = '          input value=words input=word aria-label="Words" testId="field"\n';
// The host element around this page is inert, and the page does not see that.
const embedded = `component App:
  state locked = false
  action aim:
    scrollIntoView("tail")
  action open:
    showModal("panel")
  view:
    column:
      button "Aim" press=aim testId="aim"
      button "Open" press=open
      column inert=locked:
        dialog id="panel" aria-label="Panel":
          text "Panel"
      column height=3000:
        text "Space"
      text "Tail" id="tail"
`;
// An app that makes nothing inert, as a fragment of a page that does.
const guest = `component App:
  state total = 0
  state words = "a"
  action add(n: number):
    total = total + n
  action word(value: string):
    words = value
  view:
    column:
      button "Open" testId="open" commandfor="panel" command="show-modal"
      text \`\${total} \${words}\` testId="read"
      input value=words input=word aria-label="Behind" testId="behind"
      dialog id="panel" aria-label="Panel":
        button "Add" press=add(1) testId="add"
        input value=words input=word aria-label="Words" testId="field"
`;
// Pages whose script comes in files: one with two routes of much text fetches them at the first input,
// and one whose route reads data fetches them at once.
const waiting = (head, view, body = '', declared = '') => `${declared}component App:
${head}  state total = 0
  action add(n: number):
    total = total + n
  action ask:
    showModal("panel")
  view:
    column${view}:
      button "Open" testId="open" commandfor="panel" command="show-modal"
      button "Ask" press=ask
      button "Mark" press=add(100) testId="mark"
      text total testId="read"
      column inert=true:
        dialog id="panel" aria-label="Panel":
          button "Add" press=add(1) testId="add"
${body}`;
const lines = (count, indent, text) => Array.from({length: count}, (_, i) => `${' '.repeat(indent)}text "${text} ${i}"\n`).join('');
const routes = `routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build
`;
const follow = `  action follow(url: string):
    nav = go(nav, url)
`;
const branches = body => ['home', 'about'].map(name => `      if top(nav).name == "${name}":\n${body(name)}`).join('');
const sites = {
  split: waiting(follow, ' navigationKey=`${top(nav).id}` navigate=follow',
    branches(name => lines(45, 8, `A paragraph of ${name}, long enough for a route to get a file of its own,`)), routes),
  // The field changes what a person types, so no part of the page records a press before its boot.
  data: waiting(`  resource item = read(top(nav).name) when top(nav).name == "about" as shape Item else empty()
  state words = ""
  action word(value: string):
    words = value.trim()
`, '', instructions + '      input value=words input=word aria-label="Words"\n'
    + branches(name => `        text ${name === 'about' ? 'item.title' : '"Home"'}\n`),
    `${routes}type Item = {\n  title: string,\n}\nsource read(id: string) -> Item:\n  url "https://routes.example/items/{id}"\n`),
};
// Every other thing a person can do, on the page and in its dialog. A person's drags reach a list, a
// box and a target for files, and the app plays media and mounts views of its own.
const zone = (place, indent) => `column gesture="swipe(right)" swiperight=note("swipe") testId="${place}-swipe" height=30 width=200:
  text "Swipe"
column pan=move panrelease=panned testId="${place}-pan" height=30 width=200:
  text "Pan"
column id="${place}-sheet" width=200 height=tall box-sizing="border-box":
  column heightDragFor="${place}-sheet" heightrelease=sized testId="${place}-height" height=30 width=200:
    text "Height"
list id="${place}-items" width=200 display="flex" flex-direction="row" flex-wrap="wrap" reorderdrop=order:
  for item in ["a", "b"] key=item:
    column width=100 height=30:
      button "Move" reorderFor="${place}-items" touch-action="none" testId=\`${place}-\${item}\` aria-label=item
button "Buzz" press=note("press") -exact-press-haptic="selection" testId="${place}-buzz"
column dragenter=note("enter") drop=note("drop") testId="${place}-drop" height=30 width=200:
  text "Drop"
video "assets/tone.wav" muted=true loop=true paused=false testId="${place}-media" width=20 height=20
demo-view message=told width=60 height=20 testId="${place}-view"`.replace(/^/gm, ' '.repeat(indent));
const acts = `component App:
  state log = ""
  state shut = false
  state tall = 60
  action note(word: string):
    log = log + word + " "
  action move(dx: number, dy: number):
    log = log
  action panned(vx: number, vy: number):
    log = log + "pan "
  action sized(h: number, v: number):
    log = log + "height "
  action order(item: string, before: string?):
    log = log + "order "
  action told(data: string):
    log = log + "view "
  action open:
    showModal("panel")
  action lock:
    shut = true
  view:
    column:
      button "Open" testId="open" press=open
      button "Show" testId="show" commandfor="panel" command="show-modal"
      text log testId="read"
      column inert=true dragenter=note("behind-enter") drop=note("behind"):
${zone('behind', 8)}
        dialog id="panel" testId="panel" aria-label="Panel":
          button "Lock" press=lock testId="lock"
          column inert=shut:
${zone('live', 12)}
`;
const demo = `export const abi = 1;
export const roster = {'demo-view': {}};
export function create(tag, element, props, emit) {
  element.textContent = 'View';
  element.onclick = () => emit(8, 'pressed');
  return {};
}
export function setProps() {}
export function destroy() {}
`;
// One second of silence.
function tone() {
  const wave = Buffer.alloc(16044);
  wave.write('RIFF');
  wave.writeUInt32LE(16036, 4);
  wave.write('WAVEfmt ', 8);
  [16, 0x10001, 8000, 16000, 0x100002].forEach((word, i) => wave.writeUInt32LE(word, 16 + 4 * i));
  wave.write('data', 36);
  wave.writeUInt32LE(16000, 40);
  return wave;
}
// Tabs of an open dialog that stands in a tab list, and a popover that keeps Tab, with a dialog in it.
// WebKit on macOS skips buttons without an explicit tab stop by default.
const nested = `component App:
  action open:
    showModal("panel")
  action reveal:
    showPopover("menu", source="reveal")
  action ask:
    showModal("inner")
  view:
    column:
      row role="tablist" aria-label="Pages":
        button "One" role="tab" aria-selected=true testId="one" press=open
        button "Two" role="tab" aria-selected=false testId="two"
        dialog id="panel" aria-label="Panel":
          button "Three" role="tab" aria-selected=true testId="three"
          button "Four" role="tab" aria-selected=false testId="four"
      column inert=true:
        dialog id="outer" aria-label="Outer":
          button "Reveal" id="reveal" testId="reveal" press=reveal
          column id="menu" popover="auto" data-ui-focus-cycle="true":
            input aria-label="First" testId="first"
            button "Last" testId="last" tabindex=0 press=ask
            dialog id="inner" aria-label="Inner":
              input aria-label="Only" testId="only"
              button "Done" testId="done" tabindex=0
      button "Outer" testId="open-outer" commandfor="outer" command="show-modal"
`;
// A part of the script that waits, in each of these pages.
const doors = {split: 'async function verifiedRegion(', data: 'd.held=[]'};
const sources = {page, shaped, routed, covered, embedded, nested, guest, presses: early(), edits: early(field)};

const app = mkdtempSync(resolve(tmpdir(), 'exact-inert-dialog-'));
const modes = ['release', 'development'];
const engines = (process.env.EXACT_INERT_ENGINES ?? 'chromium,firefox').split(',');
const html = {};
beforeAll(() => {
  writeFileSync(resolve(app, 'app.json'), '{"app":{"id":"dev.exact.test.inert-dialog","name":"InertDialog"},"web_shortcuts":{},"data":["ui-focus-cycle"],"host":{"web":{}}}');
  const cli = webPublisher(process.env.EXACT_BIN);
  const parts = resolve(app, 'parts');
  for (const dir of ['assets', 'modules/web']) mkdirSync(resolve(parts, dir), {recursive: true});
  writeFileSync(resolve(parts, 'app.json'), '{"app":{"id":"dev.exact.test.inert-parts","name":"InertParts"},"modules":["demo-view"]}');
  writeFileSync(resolve(parts, 'assets/tone.wav'), tone());
  writeFileSync(resolve(parts, 'modules/web/index.js'), demo);
  for (const [name, source] of Object.entries({...sources, ...sites, acts})) {
    const from = name === 'acts' ? parts : app;
    writeFileSync(resolve(from, 'app.contract'), source);
    for (const mode of name in sites ? ['release'] : modes) {
      const out = resolve(app, name, mode);
      const result = Bun.spawnSync([cli, '--static-web', 'build', from, '--out', out, ...(mode === 'release' ? [] : ['--dev']),
        ...(name === 'guest' ? ['--fragment', 'guest'] : [])], {cwd: root});
      expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
      html[`${name} ${mode}`] = readFileSync(resolve(out, 'index.html'), 'utf8');
    }
  }
}, 60000);
afterAll(() => rmSync(app, {recursive: true, force: true}));

// Opens `text` and runs `check`. With `stall`, the bytes from that text on wait for `arrive`. The
// scripts of `site` wait for `load`, and the files of `parts` do not.
async function visit(engine, text, check, stall, site, parts) {
  const rest = Promise.withResolvers(), scripts = Promise.withResolvers();
  const at = stall ? text.lastIndexOf(stall) : text.length;
  expect(at).toBeGreaterThan(0);
  if (!stall) rest.resolve();
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, async fetch(request) {
    const {pathname} = new URL(request.url);
    if (site && pathname.endsWith('.js')) {
      await scripts.promise;
      return new Response(Bun.file(resolve(site, pathname.slice(1))));
    }
    const part = parts && pathname !== '/' && Bun.file(resolve(parts, pathname.slice(1)));
    if (part && await part.exists()) return new Response(part);
    return new Response(pathname === '/favicon.ico' ? null : new ReadableStream({async start(body) {
      body.enqueue(new TextEncoder().encode(text.slice(0, at)));
      await rest.promise;
      body.enqueue(new TextEncoder().encode(text.slice(at)));
      body.close();
    }}), {headers: {'content-type': 'text/html; charset=utf-8'}});
  }});
  const browser = await suiteBrowser(engine), page = await browser.newPage(), errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.goto(server.url.href, {waitUntil: stall ? 'commit' : 'load'});
    const node = id => page.getByTestId(id);
    // Firefox holds the load event for the scripts of a site.
    const arrive = async () => { rest.resolve(); await page.waitForLoadState(site ? 'domcontentloaded' : 'load'); };
    const result = await check(page, node, () => node('read').textContent(), arrive, scripts.resolve);
    expect(errors).toEqual([]);
    return result;
  } finally {
    rest.resolve();
    scripts.resolve();
    await page.close();
    server.stop(true);
  }
}
const seeded = (text, from, to) => {
  if (!text.includes(from)) throw Error('The seed needs ' + from);
  return text.replaceAll(from, to);
};
// The rule before dialogs escaped, and one under which nothing is inert.
const ancestors = text => seeded(text, "'[inert],dialog:modal'", "'[inert]'");
const nothing = text => seeded(text, "?.matches('[inert]')", '&&false');

// Playwright's own actions wait for ever on a control below `inert`, so a person's input goes to the page.
const press = async (page, node) => {
  const box = await node.boundingBox();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
};
const keys = (...names) => async (page, node) => {
  await node.evaluate(n => n.focus());
  for (const name of names) await page.keyboard.press(name);
};
// `End` does not move the caret in Firefox on a Mac.
const append = key => async (page, node) => {
  await node.evaluate(n => { n.focus(); n.setSelectionRange(n.value.length, n.value.length); });
  await page.keyboard.press(key);
};
const operate = {
  text: append('x'), area: append('y'), check: press, switch: press,
  range: keys('ArrowRight'), select: keys('l'), 'row-2': press,
};
const changed = ['ax b false false 5 s 0', 'ax by false false 5 s 0', 'ax by true false 5 s 0', 'ax by true true 5 s 0',
  'ax by true true 6 s 0', 'ax by true true 6 l 0', 'ax by true true 6 l 2'];
const operated = async (page, node, read) => {
  await node('open').click();
  const seen = [];
  for (const [kind, act] of Object.entries(operate)) {
    await act(page, node(`live-${kind}`));
    seen.push(await read());
  }
  return seen;
};
// The browser sends an inert control no input, so the events come from a script.
const forced = (node, place) => Promise.all(['text', 'area', 'check', 'switch', 'range', 'select'].map(kind =>
  node(`${place}-${kind}`).evaluate(n => {
    if (n.type === 'checkbox') n.checked = !n.checked;
    else n.value = n.type === 'range' ? '9' : n.localName === 'select' ? 'l' : 'forced';
    for (const type of ['input', 'change']) n.dispatchEvent(new Event(type, {bubbles: true}));
  })));
const start = 'a b false false 5 s 0';
const focused = page => page.evaluate(() => document.activeElement.id || document.activeElement.dataset.testid);

for (const engine of engines) for (const mode of modes) {
  test(`${engine} ${mode}: the controls of a modal dialog in an inert part take input`, async () => {
    const text = html[`page ${mode}`];
    expect(await visit(engine, text, operated)).toEqual(changed);
    // Only the buttons still worked: they are not of one shape, so the browser alone decides.
    expect(await visit(engine, ancestors(text), operated)).toEqual([...Array(6).fill(start), 'a b false false 5 s 2']);
  }, 60000);

  test(`${engine} ${mode}: an inert part of the dialog and an inert dialog stay inert`, async () => {
    const text = html[`page ${mode}`];
    const inner = async (page, node, read) => {
      await node('open').click();
      await forced(node, 'off');
      return read();
    };
    const whole = async (page, node, read) => {
      await node('open').click();
      await press(page, node('shut'));
      await forced(node, 'live');
      return read();
    };
    for (const check of [inner, whole]) {
      expect(await visit(engine, text, check)).toBe(start);
      expect(await visit(engine, nothing(text), check)).not.toBe(start);
    }
  }, 60000);

  test(`${engine} ${mode}: focus, shortcuts and arrow keys reach the dialog and not its inert part`, async () => {
    const check = async (page, node, read) => {
      await node('open').click();
      await press(page, node('aim'));
      const live = await focused(page);
      await press(page, node('aim-off'));
      const off = await focused(page);
      await page.keyboard.press('F2');
      await page.keyboard.press('F4');
      await keys('ArrowRight')(page, node('side-a'));
      return [live, off, await focused(page), ...(await read()).split(' ').slice(-2)];
    };
    const text = html[`page ${mode}`];
    // In Safari on macOS a mouse press leaves focus on the dialog unless the action moves it.
    // https://bugs.webkit.org/show_bug.cgi?id=260480#c4
    const pressed = id => engine === 'webkit' && process.platform === 'darwin' ? 'panel' : id;
    expect(await visit(engine, text, check)).toEqual(['live', pressed('aim-off'), 'side-b', 'l', '10']);
    expect(await visit(engine, ancestors(text), check)).toEqual([pressed('aim'), pressed('aim-off'), 'side-a', 's', '0']);
    expect(await visit(engine, nothing(text), check)).toEqual(['live', pressed('aim-off'), 'side-b', 'l', '110']);
  }, 60000);

  test(`${engine} ${mode}: buttons of one shape act in the dialog`, async () => {
    const check = async (page, node, read) => {
      await node('open').click();
      await press(page, node('south'));
      return read();
    };
    const text = html[`shaped ${mode}`];
    expect(text.includes('function shapeDoor(')).toBe(true);
    expect(await visit(engine, text, check)).toBe('2 Other South');
    expect(await visit(engine, ancestors(text), check)).toBe('2 Other First');
  }, 60000);

  test(`${engine} ${mode}: a covered page blocks the dialog it left open`, async () => {
    const check = async (page, node, read) => {
      await node('open').click();
      await append('x')(page, node('field'));
      const open = await read();
      // The dialog closes in the next frame.
      await node('field').evaluate(n => {
        document.querySelector('[data-testid=leave]').click();
        n.value = 'late';
        n.dispatchEvent(new Event('input', {bubbles: true}));
      });
      await node('at-away').waitFor();
      return [open, await read()];
    };
    const text = html[`routed ${mode}`];
    expect(await visit(engine, text, check)).toEqual(['ax', 'ax']);
    const uncovered = seeded(text, `||n.closest('[data-route-pane=""][inert]')`, '');
    expect(await visit(engine, uncovered, check)).toEqual(['ax', 'late']);
  }, 60000);

  test(`${engine} ${mode}: a dialog left open waits for its page to return`, async () => {
    const check = async (page, node, read) => {
      const modal = () => page.evaluate(() => !!document.querySelector('dialog:modal'));
      const away = async button => {
        await node(button).click();
        await page.waitForFunction(() => document.activeElement.matches('[data-route-pane]:has([data-testid=at-away])'));
      };
      const back = async open => {
        await page.goBack();
        await page.waitForFunction(open => !!document.querySelector('dialog:modal') === open
          && !document.querySelector('[data-testid=at-away]'), open);
      };
      await node('open').click();
      await away('leave');
      await node('count').click();
      const seen = [await modal(), await read()];
      await back(true);
      // The press that leaves the page can also close the dialog, which then stays closed.
      await away('finish');
      await back(false);
      seen.push(await read());
      // So does one that an action of its page closes meanwhile.
      await node('open').click();
      await away('leave');
      await node('tone').evaluate(n => n.dispatchEvent(new Event('ended')));
      await back(false);
      // Chromium sends `close` with a later frame.
      await page.waitForFunction(() => document.querySelector('[data-testid=read]').textContent === '1 2');
      return seen;
    };
    expect(await visit(engine, html[`covered ${mode}`], check)).toEqual([false, '1 0', '1 1']);
  }, 60000);
}

for (const engine of engines) for (const mode of modes) {
  test(`${engine} ${mode}: a command does not ask whether the element around the page is inert`, async () => {
    const check = async page => {
      await page.evaluate(() => {
        document.documentElement.inert = true;
        document.querySelector('[data-testid=aim]').click();
      });
      return page.evaluate(() => scrollY > 0);
    };
    const text = html[`embedded ${mode}`];
    expect(await visit(engine, text, check)).toBe(true);
  }, 60000);
}

for (const engine of engines) for (const [name, door] of Object.entries(doors)) {
  test(`${engine}: a press in the dialog of a ${name} page whose script waits acts once`, async () => {
    const check = async (page, node, read, arrive, load) => {
      await node('open').click();
      await arrive();
      await press(page, node('add'));
      // This press comes from a script, so nothing refuses it. It runs last.
      await node('mark').evaluate(n => n.click());
      expect(await read()).toBe('0');
      load();
      await page.waitForFunction(() => +document.querySelector('[data-testid=read]').textContent >= 100);
      return read();
    };
    const text = html[`${name} release`], site = resolve(app, name, 'release');
    expect(text).toContain(door);
    expect(await visit(engine, text, check, '<script>', site)).toBe('101');
    expect(await visit(engine, ancestors(text), check, '<script>', site)).toBe('100');
  }, 60000);
}

for (const engine of engines) test(`${engine}: input in the dialog before the script arrives still counts`, async () => {
  const check = (...acts) => async (page, node, read, arrive) => {
    await node('open').click();
    for (const [act, id] of acts) await act(page, node(id));
    expect(await page.evaluate(() => document.readyState)).toBe('loading');
    await arrive();
    return read();
  };
  const type = [append('x'), 'field'], add = [press, 'add'], more = [press, 'more'];
  for (const [name, acts, kept, lost] of [
    ['presses', [add, more], '11 a', '0 a'],
    ['edits', [add, type, more], '11 ax', '0 a'],
  ]) {
    const text = html[`${name} release`];
    expect(await visit(engine, text, check(...acts), '<script>(()=>{'), name).toBe(kept);
    expect(await visit(engine, ancestors(text), check(...acts), '<script>(()=>{'), name).toBe(lost);
  }
}, 60000);

// What the page hears of each act in one place, whether its media plays and how often it vibrated.
const act = async (page, node, read, place) => {
  const heard = [];
  let before = await read();
  const drag = async (id, dx = 0, dy = 0) => {
    const box = await node(`${place}-${id}`).boundingBox(), x = box.x + 20, y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    if (dx || dy) await page.mouse.move(x + dx, y + dy, {steps: 10});
    await page.mouse.up();
  };
  const drop = () => node(`${place}-drop`).evaluate(target => {
    for (const type of ['dragenter', 'dragover', 'drop']) {
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File(['a'], 'a.txt'));
      target.dispatchEvent(new DragEvent(type, {bubbles: true, cancelable: true, composed: true, dataTransfer}));
    }
  });
  for (const step of [() => drag('swipe', 160), () => drag('pan', 60), () => drag('height', 0, -20),
    () => drag('a', 130), () => drag('buzz'), drop, () => drag('view')]) {
    await step();
    // An act that nothing hears leaves nothing to wait for.
    await page.waitForTimeout(60);
    const now = await read();
    heard.push(now.slice(before.length).trim());
    before = now;
  }
  return heard.join();
};
const plays = node => node.evaluate(media => !media.paused);
for (const engine of engines) for (const mode of modes) {
  test(`${engine} ${mode}: drags, media, views and cues work in the dialog alone`, async () => {
    const site = resolve(app, 'acts', mode), all = 'swipe,pan,height,order,press,enter drop,view';
    const check = async (page, node, read) => {
      await page.evaluate(() => { window.cues = 0; navigator.vibrate = () => { cues++; return true; }; });
      await page.waitForFunction(() => document.querySelector('[data-testid=live-swipe]').$gestureDetach);
      // The browser opens and closes the dialog without a turn of the app.
      const media = paused => page.waitForFunction(paused => document.querySelector('[data-testid=live-media]').paused === paused, paused);
      await node('show').click();
      await media(false);
      await page.keyboard.press('Escape');
      await media(true);
      await node('open').click();
      await media(false);
      expect(await plays(node('behind-media'))).toBe(false);
      expect(await act(page, node, read, 'live')).toBe(all);
      expect(await page.evaluate(() => cues)).toBe(1);
      // The dialog covers the page, so the pointer finds the dialog there. Only the drop comes from a script.
      expect(await act(page, node, read, 'behind')).toBe(',,,,,,');
      await press(page, node('lock'));
      await media(true);
      expect(await act(page, node, read, 'live')).toBe(',,,,,,');
      expect(await page.evaluate(() => cues)).toBe(1);
    };
    await visit(engine, html[`acts ${mode}`], check, undefined, undefined, site);
  }, 60000);

  test(`${engine} ${mode}: arrows and Tab stay in the topmost dialog or popover`, async () => {
    const check = async (page, node) => {
      const at = () => page.evaluate(() => document.activeElement.dataset.testid);
      const go = async (...names) => {
        const path = [];
        for (const name of names) { await page.keyboard.press(name); path.push(await at()); }
        return path.join(' ');
      };
      await node('one').focus();
      expect(await go('ArrowRight', 'ArrowLeft')).toBe('two one');
      await node('one').click();
      await node('three').focus();
      // The dialog has no tab list of its own.
      expect(await go('ArrowRight', 'ArrowLeft')).toBe('three three');
      await page.keyboard.press('Escape');
      await node('open-outer').click();
      await press(page, node('reveal'));
      await node('first').evaluate(n => n.focus());
      expect(await go('Tab', 'Tab', 'Tab')).toBe('last first last');
      await press(page, node('last'));
      await node('only').evaluate(n => n.focus());
      expect(await go('Tab', 'Shift+Tab')).toBe('done only');
      // The browser decides what follows the last control of a modal dialog.
      await node('done').evaluate(n => n.focus());
      expect(await node('done').evaluate(n => {
        const tab = new KeyboardEvent('keydown', {key: 'Tab', bubbles: true, cancelable: true});
        n.dispatchEvent(tab);
        return tab.defaultPrevented;
      })).toBe(false);
    };
    await visit(engine, html[`nested ${mode}`], check);
  }, 60000);
}

for (const engine of engines) for (const mode of modes) {
  test(`${engine} ${mode}: a fragment works in its dialog while the page around it is inert`, async () => {
    const check = async (page, node, read) => {
      await node('open').click();
      await page.evaluate(() => { host.inert = true; });
      await press(page, node('add'));
      await append('x')(page, node('field'));
      const inside = await read();
      await node('behind').evaluate(n => { n.value = 'late'; n.dispatchEvent(new Event('input', {bubbles: true})); });
      return [inside, await read()];
    };
    const text = `<!doctype html><div id="host"><div id="guest">${html[`guest ${mode}`]}</div></div>`;
    expect(await visit(engine, text, check)).toEqual(['1 ax', '1 ax']);
  }, 60000);
}
