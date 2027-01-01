import {afterAll, beforeAll, expect, test} from 'bun:test';
import {createHash} from 'node:crypto';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {gzipSync} from 'node:zlib';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {tool} from '../../tools/browser/paths.mjs';

const root = resolve(import.meta.dir, '../..');
const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];
// What a new connection sends before it waits for the browser.
const flight = 14600;

const buttons = `component App:
  state added = 0
  state total = 0
  state done = false
  state here = true
  state draft = ""
  state saved = "none"
  state at = "none"
  action add:
    added = added + 1
  action once:
    done = true
    total = total + 10
  action leave:
    here = false
    total = total + 100
  action calm:
    total = total + 1000
  action edit(value: string):
    draft = value
  action save:
    saved = "saved " + draft
  action place(e: MouseEvent):
    at = e.offsetX.toString()
  action ask:
    showModal("question")
  view:
    column:
      dialog id="question" aria-label="Question":
        text "Sure?"
      button "Ask" press=ask testId="ask"
      button "Show" press=add testId="show" commandfor="question" command="show-modal"
      button press=add testId="add" commandfor="tip" command="toggle-popover":
        text \`Added \${added}\`
      button press=add aria-label="Outer" testId="outer":
        text "Outer"
        row role=(done ? "link" : "button") press=leave aria-label="Inner" testId="inner" width=40 height=20
      button "Tip" commandfor="tip" command="toggle-popover" testId="command"
      button "Once" press=once disabled=done testId="once"
      row inert=done:
        button "Calm" press=calm testId="calm"
      input value=draft input=edit testId="draft" aria-label="Draft"
      button "Save" press=save testId="save"
      text \`\${added} \${total} \${saved}\` testId="state"
      button press=place padding-left=40:
        text "Place" testId="place"
      text at testId="at"
      column id="tip" popover="manual" testId="tip":
        text "Tip"
      if here:
        button "Leave" press=leave testId="leave"
`;
// A page whose script addresses its nodes by their site, not by a key.
const sites = `component App:
  state draft = "kept"
  state total = 0
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action add:
    total = total + 1
  view:
    column:
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear testId="clear"
      button "Add" press=add testId="add"
      text draft testId="draft"
      text total testId="total"
`;
// The page is published without a query. With `other`, One and Two stand one place lower.
const asked = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state draft = ""
  state total = 0
  derive other = searchParam(top(nav), "other") == "yes"
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action one:
    total = total + 1
  action two:
    total = total + 10
  view:
    column:
      if other:
        button "First" press=one
      button "One" press=one testId="one"
      button "Two" press=two testId="two"
      if !other:
        button "Last" press=one
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear
      text total testId="count"
`;
// Each choice adds a line to the log. With `lock` ticked, nothing below it can act.
const choices = `component App:
  state log = ""
  state kind = "a"
  state ready = false
  state size = 3
  state day = "2026-01-02"
  state draft = ""
  state locked = false
  state under = "a"
  state seen = "none"
  state n = 0
  action pick(value: string):
    kind = value
    log = log + "kind " + value + ","
  action tick(value: bool):
    ready = value
    log = log + "ready,"
  action grow(value: number):
    size = value
    log = log + \`size \${value},\`
  action plan(value: string):
    day = value
    log = log + "day " + value + ","
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  action lock(value: bool):
    locked = value
  action hide(value: string):
    under = value
    log = log + "under " + value + ","
  action apply:
    seen = kind
  action add:
    n = n + 1
  view:
    column:
      select value=kind change=pick aria-label="Kind" testId="kind":
        option "Option A" value="a"
        option "Option B" value="b"
        option "Option C" value="c"
      input type="checkbox" checked=ready change=tick aria-label="Ready" testId="ready"
      input type="range" value=size min=0 max=9 step=1 change=grow aria-label="Size" testId="size"
      input type="date" value=day change=plan aria-label="Day" testId="day"
      input value=draft input=edit aria-label="Draft" testId="draft"
      input type="checkbox" checked=locked change=lock aria-label="Lock" testId="lock"
      column inert=locked:
        select value=under change=hide aria-label="Under" testId="under":
          option "Option A" value="a"
          option "Option B" value="b"
      button "Apply" press=apply testId="apply"
      button "Add" press=add testId="more"
      text \`\${seen} \${n}\` testId="state"
      text log testId="log"
`;
const rangeOnly = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state size = 3
  state log = ""
  action grow(value: number):
    size = value
    log = log + "changed"
  view:
    column:
      input type="range" value=size min=0 max=9 step=1 change=grow aria-label="Size" testId="size"
      text log testId="log"
`;

// `Both` hears each choice twice, and its first action replaces the value. No action reads `Plain`.
const kinds = `component App:
  state log = ""
  state n = 0
  state both = "a"
  state plain = "a"
  state size = 3
  state at = "2026-01-02T03:04"
  state on = false
  state draft = ""
  action see(value: string):
    log = log + "input " + value + ","
    both = "c"
  action done(value: string):
    log = log + "change " + value + ","
    both = value
  action grow(value: number):
    size = value
    log = log + \`size \${value},\`
  action plan(value: string):
    at = value
    log = log + "at " + value + ","
  action flip(value: bool):
    on = value
    log = log + "flip,"
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  action add:
    n = n + 1
  view:
    column:
      select value=both input=see change=done aria-label="Both" testId="both":
        option "Option A" value="a"
        option "Option B" value="b"
        option "Option C" value="c"
      select value=plain aria-label="Plain" testId="plain":
        option "Option A" value="a"
        option "Option B" value="b"
      input type="range" value=size min=0 max=9 step=1 change=grow aria-label="Size" testId="size"
      input type="datetime-local" value=at change=plan aria-label="At" testId="at"
      input type="checkbox" switch checked=on change=flip aria-label="On" testId="on"
      input value=draft input=edit aria-label="Draft" testId="draft"
      button "Add" press=add testId="more"
      text n testId="state"
      text log testId="log"
`;
// The script puts a styled field in the place of this one.
const styled = `atom mention prefix="@"

component App:
  state log = ""
  state kind = "a"
  state draft = ""
  action pick(value: string):
    kind = value
    log = log + "kind " + value + ","
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  view:
    column:
      textarea value=draft input=edit atoms="mention" atomFaces=[AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")] aria-label="Draft" testId="draft"
      select value=kind change=pick aria-label="Kind" testId="kind":
        option "Option A" value="a"
        option "Option B" value="b"
      text log testId="log"
`;
// The page is published without a query. With `other`, the lower select gets the place of the upper.
const moved = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state one = "a"
  state two = "a"
  derive other = searchParam(top(nav), "other") == "yes"
  action first(value: string):
    one = value
  action second(value: string):
    two = value
  view:
    column:
      if other:
        select value=one change=first aria-label="New" testId="new":
          option "Option A" value="a"
          option "Option B" value="b"
      select value=two change=second aria-label="Two" testId="two":
        option "Option A" value="a"
        option "Option B" value="b"
      if !other:
        select value=one change=first aria-label="Last" testId="last":
          option "Option A" value="a"
          option "Option B" value="b"
      text \`\${one} \${two}\` testId="log"
`;
// Save empties the field. The labels stand around a control, and each has an action.
const form = `component App:
  state n = 0
  state draft = ""
  state saved = "none"
  state on = false
  state log = ""
  action add:
    n = n + 1
    log = log + "add,"
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  action save:
    saved = "saved " + draft
    log = log + "save " + draft + ","
    draft = ""
  action flip(value: bool):
    on = value
    log = log + "flip,"
  view:
    column:
      input value=draft input=edit testId="draft" aria-label="Draft"
      button "Save" press=save testId="save"
      button \`Add \${n}\` press=add testId="add"
      label role="button" press=add:
        text "Tick" testId="tick"
        input type="checkbox" checked=on change=flip testId="box"
      label role="button" press=add:
        text "Closed" testId="closed"
        input type="checkbox" disabled=true aria-label="Closed box"
      label role="button" press=add:
        text "Idle" testId="idle"
        input type="checkbox" inert=true aria-label="Idle box"
      text saved testId="saved"
      text log testId="log"
`;
const commits = form.slice(0, form.indexOf('  view:')) + `  action commit(value: string):
    draft = value
    log = log + "commit " + value + ","
  view:
    column:
      input value=draft change=commit testId="draft" aria-label="Draft"
      input type="checkbox" checked=on aria-label="Unread" testId="unread"
      button "Save" press=save testId="save"
      button "Add" press=add testId="add"
      text log testId="log"
`;
const tabs = ' render=client';
const shell = form.replace('component App:', `routes nav:
  tab home "/"${tabs}
  tab other "/other"${tabs}
  notfound${tabs}

component App:`).replace('  view:\n    column:\n', `  action go:
    nav = push(nav, "/other")
  view:
    column:
      button "Go" press=go
      text top(nav).name
`);
const live = source => source.replace('text saved testId', 'text saved markup="markdown" testId');
const nodes = count => Array.from({length: count}, (_, i) =>
  `      text "${createHash('sha256').update(`node ${i}`).digest('base64url').slice(0, 12)}"\n`).join('');
// The request at the start and the many nodes of this page plan its first turn for a later task.
const asking = source => source.replace('component App:', `source load() -> string:
  url "https://feed.example/note"

component App:
  resource note = load() as shape string else empty()`) + nodes(1250);
// The request belongs to the route, so the pages share modules.
const split = asking(shell.replaceAll(tabs, ' render=build')).replace('load() as', 'load() when top(nav).name == "home" as');
// With `?bad=yes` the width is no finite number, which refuses the first turn.
const refusing = shell.replaceAll(tabs, ' render=build')
  .replace('  state n = 0\n', '  state n = 0\n  derive bad = searchParam(top(nav), "bad") == "yes"\n')
  .replace('      text top(nav).name\n', `      column width=(10 / (bad ? 0 : 1)) height=4
      link "Other" href="/other" testId="other"
`) + nodes(1250);
// A press moves to another visit. The image, whose action scrolls, and the menu, whose action opens
// a dialog, run no command before the presses.
const trips = `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build

component App:
  state n = 0
  state draft = ""
  derive from = searchParam(top(nav), "from")
  action add:
    n = n + 1
  action go:
    nav = push(nav, "/other")
  action home:
    nav = push(nav, "/")
  action look:
    n = n + 10
    focus("field")
  action mark:
    n = n + 10
    selectText("words")
  action edit(value: string):
    draft = value
  action seen:
    scrollIntoView("field")
  action ask:
    showModal("question")
  view:
    column:
      dialog id="question" aria-label="Question":
        text "Sure?"
      image "/none.png" alt="" load=seen width=10 height=10
      button "Add" press=add contextmenu=ask testId="menu"
      button "Add" press=add testId="add"
      button "Look" press=look testId="look"
      button "Next" press=look retainFocus=true testId="next"
      button "Mark" press=mark testId="mark"
      button "Go" press=go testId="go"
      button "Home" press=home testId="home"
      if top(nav).name == "home":
        button "Open" press=go testId="open"
      input id="field" value=draft input=edit testId="draft" aria-label="Draft"
      input aria-label="Free" testId="free"
      input id="words" value="some words" aria-label="Words" testId="words"
      text \`\${top(nav).name}\${from} \${n}\` testId="at"
`;
// Lock closes the first page from the next visit on.
const guarded = trips.replaceAll(' render=build', '').replace('  home "/"\n', '  home "/"\n    when open else redirect other\n')
  .replace('  state n = 0\n', '  state n = 0\n  state open = true persist\n  action lock:\n    open = false\n')
  .replace('      button "Go" press=go', '      button "Lock" press=lock testId="lock"\n      button "Go" press=go');
// The commands of the moves of the focus, the edits and the image change the look and the language
// of the page and close no button.
const quiet = `component App:
  state n = 0
  state draft = ""
  state log = ""
  action add:
    n = n + 1
    log = log + "add,"
  action german:
    setLocale("de")
  action night:
    setScheme("dark")
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
    setRootFontSize(18)
  view:
    column focusin=german:
      image "/none.png" alt="" load=night width=10 height=10
      button \`Add \${n}\` press=add testId="add"
      input value=draft input=edit testId="draft" aria-label="Draft"
      text t("hello") testId="hello"
      text log testId="log"
`;
// Only a finger on the live page can open this dialog.
const swiped = `component App:
  state n = 0
  state draft = ""
  state log = ""
  action add:
    n = n + 1
    log = log + "add,"
  action ask:
    showModal("question")
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  view:
    column:
      dialog id="question" aria-label="Question":
        text "Sure?"
      column width=300 height=64 gesture="swipe(both, knee=64, commit=110)" swipeleft=ask swiperight=ask testId="card":
        text "Card"
      button \`Add \${n}\` press=add testId="add"
      input value=draft input=edit testId="draft" aria-label="Draft"
      text log testId="log"
`;
// Each move of these pages slides. The first page draws every visit, and the second only the top one.
const moves = `routes nav:
  home "/":
    detail "/detail"

component App:
  state n = 0
  action add:
    n = n + 1
  action open(url: string):
    nav = push(nav, url)
  action back:
    nav = back(nav)
  view:
`;
const slides = moves + `    main:
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=entry.id.toString():
            button "Open" press=open("/detail") testId="open"
        if entry.name == "detail":
          column navigationKey=entry.id.toString():
            button "Return" press=back testId="back"
      text top(nav).name testId="at"
`;
const slide = moves.replace('  state n = 0\n', `  state n = 0
  state draft = ""
  action edit(value: string):
    draft = value
    n = n + 5
`) + `    column:
      input value=draft input=edit disabled=(top(nav).name == "detail") testId="draft" aria-label="Draft"
      button "Add" press=add testId="add"
      button "Open" press=open("/detail") testId="open"
      button "Another" press=open("/") testId="another"
      button "Return" press=back testId="back"
      text \`\${top(nav).name} \${n}\` testId="at"
`;
// Four pages share this script, which stands in one file.
const shared = `routes nav:
  tab home "/" render=build
  tab a "/a" render=build
  tab b "/b" render=build
  tab c "/c" render=build
  notfound render=build

component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button \`Add \${n}\` press=add testId="add"
      text n testId="n"
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          link \`At \${visit.name}\` href="/b"
${nodes(1250)}`;
// Text that compression cannot shorten to less than half.
const filler = Array.from({length: 24}, (_, i) => Array.from({length: 32}, (_, j) =>
  createHash('sha256').update(`${i}/${j}`).digest('base64url')).join(' '))
  .map(line => `      text "${line}"\n`).join('');

// The question stands in an inert part, which its dialog escapes while it is open.
const question = '      dialog id="question" aria-label="Question":\n        text "Sure?"\n';
const escaped = buttons.replace(question, `      row inert=true:
        dialog id="question" aria-label="Question":
          button "Sure" press=add testId="sure"
          row inert=true:
            button "Unsure" press=calm testId="unsure"
`) + filler;

// The script of this page stays in the document and waits for the first input.
const rows = '      for row in range(60) key=row:\n        button `Row ${row}` press=add testId="row"\n' + filler;
const deferred = buttons + rows;
const windowFocus = `component App:
  state count = 0
  action ask:
    count = count + 1
    focus()
  view:
    column:
      button \`Focus \${count}\` press=ask testId="ask"
`;

let work;
const pages = {}, browsers = {}, scripts = {
  shell: [shell, {web_routes: {client_shell: true}}],
  'large shell': [shell + filler, {web_routes: {client_shell: true}}],
  'live shell': [live(shell) + filler, {web_live_markdown: true, web_routes: {client_shell: true}}],
  'asking shell': [asking(shell), {web_routes: {client_shell: true}}],
  slide: [slide, {web_routes: {client_shell: true, transition: 'slide'}}],
  slides: [slides, {web_routes: {client_shell: true, transition: 'slide'}}],
  'asking live shell': [asking(live(shell)), {web_live_markdown: true, web_routes: {client_shell: true}}],
};
beforeAll(async () => {
  const exact = tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  work = mkdtempSync(join(tmpdir(), 'large-presses-'));
  const publish = (name, app) => {
    const built = Bun.spawnSync([exact, '--static-web', 'build', app, '--out', join(work, name)]);
    if (built.exitCode) throw Error(`${name}: ${built.stdout}${built.stderr}`);
    pages[name] = readFileSync(join(work, name, 'index.html'), 'utf8');
  };
  for (const [name, source, manifest] of [...Object.entries(scripts).map(([name, app]) => [name, ...app]), ...Object.entries({
    windowFocus: windowFocus + filler,
    small: buttons, large: buttons + filler, sites: sites + filler, asked: asked + filler,
    deferred, escaped, choices: choices + filler, chosen: choices + rows, moved: moved + filler,
    range: rangeOnly + filler, kinds: kinds + filler, asleep: kinds + rows, styled: styled + filler,
    form: form + filler, 'routed form': shell.replaceAll(tabs, ' render=build') + filler,
    'long form': shell.replaceAll(tabs, ' render=build') + nodes(1250), refusing, shared,
    asking: asking(form) + filler, trips: trips + filler, guarded: guarded + filler, quiet: quiet + filler, swiped: swiped + filler,
    split, commits: commits + filler, both: commits.replace('change=commit', 'input=edit change=commit') + filler,
  })]) {
    const app = join(work, 'app-' + name);
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), JSON.stringify({name: 'Presses', app: {name: 'Presses', id: 'dev.exact.presses'}, ...manifest}));
    writeFileSync(join(app, 'app.contract'), source);
    if (name === 'quiet') {
      mkdirSync(join(app, 'strings'));
      for (const [tag, hello] of [['en', 'Hello'], ['de', 'Hallo']]) writeFileSync(join(app, `strings/${tag}.json`), JSON.stringify({hello}));
    }
    publish(name, app);
  }
  publish('turn', join(root, 'apps/web-fixture/turn'));
  for (const engine of engines) browsers[engine] = await suiteBrowser(engine);
}, 300000);
afterAll(async () => {
  for (const browser of Object.values(browsers)) await browser.close();
  if (work) rmSync(work, {recursive: true});
});

// Opens a page on a connection that stalls after its first flight and presses `early` in that
// time. Then the rest arrives and `late` is pressed. With `before`, an earlier visit presses
// those, and this one is its reload, or with `back` the return to it. With `site`, the script files
// of that page wait too, and with `whole` only they do. With `at`, the page stalls at that place.
async function visit(engine, html, early, late, read, {refused = [], before, chosen, back, stops, query = '', site, whole, reply, at} = {}) {
  const rest = Promise.withResolvers();
  const [bytes, sent] = at === undefined ? [gzipSync(html), flight] : [Buffer.from(html), Buffer.byteLength(html.slice(0, at))];
  let stalls = !before;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, async fetch(request) {
    const {pathname} = new URL(request.url);
    if (site && /^\/(assets|regions)\/[\w.-]+\.js$/.test(pathname)) {
      if (stalls) await rest.promise;
      return new Response(readFileSync(join(work, site, pathname)), {headers: {'content-type': 'text/javascript'}});
    }
    if (site && /^\/assets\/reader\.\w+\.wasm$/.test(pathname)) return new Response(readFileSync(join(work, site, pathname)), {headers: {'content-type': 'application/wasm'}});
    if (pathname !== '/') return new Response('Elsewhere', {status: 404});
    return new Response(new ReadableStream({async start(body) {
      body.enqueue(bytes.subarray(0, sent));
      if (stalls && !whole) await rest.promise;
      body.enqueue(bytes.subarray(sent));
      body.close();
    }}), {headers: {'content-type': 'text/html', ...at === undefined && {'content-encoding': 'gzip'},
      // A return makes the document again.
      ...back && {'cache-control': 'no-store'}}});
  }});
  const page = await browsers[engine].newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('https://feed.example/**', async route => await reply?.promise !== 'closed' && route.fulfill({json: 'note', headers: {'access-control-allow-origin': '*'}}));
  try {
    if (before) {
      await page.goto(server.url.href);
      for (const id of before) await (typeof id === 'function' ? id(page) : page.getByTestId(id).click());
      if (chosen) await page.getByTestId(chosen).selectOption({index: 2});
      stalls = true;
      if (back) {
        await page.goto(server.url.href + 'elsewhere');
        await page.goBack({waitUntil: 'commit'});
      } else await page.reload({waitUntil: 'commit'});
    } else await page.goto(server.url.href + query, {waitUntil: 'commit'});
    for (const id of early) {
      if (typeof id === 'function') await id(page);
      else if (id === 'type') await page.getByTestId('draft').pressSequentially('words');
      else if (id.keys) {
        await page.getByTestId(id.on).focus();
        for (const key of id.keys) await page.keyboard.press(key);
      }
      // With the shell script blocked, WebKit can lay out the button without
      // giving the locator the animation frames it waits for before a click.
      else if (id.press || whole || at !== undefined) for (const name of id.press ?? [id]) {
        const box = await page.getByTestId(name).boundingBox();
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      }
      else await page.getByTestId(id).first().click();
    }
    // A deferred script runs once the page has been parsed, and a module can come after the load.
    expect(whole ? ['loading', 'interactive', ...site === 'split' ? ['complete'] : []] : ['loading'], 'the script is still missing').toContain(await page.evaluate(() => document.readyState));
    if (stops) await page.evaluate(() => stop());
    rest.resolve();
    // A visit that is stopped gets no load event.
    if (!stops) await page.waitForLoadState('load');
    const settled = async () => (await page.waitForFunction(read)).jsonValue();
    const states = [await settled()];
    for (const id of late) await (typeof id === 'function' ? id(page) : page.getByTestId(id).click());
    states.push(await settled());
    expect(errors).toEqual(refused);
    return states;
  } finally {
    rest.resolve();
    reply?.resolve('closed');
    await page.close();
    server.stop(true);
  }
}

// The length that the list of the turn page shows, and its counter. A list with entries gets its
// rail first and its rows in a later frame.
const shown = () => {
  const rows = document.querySelector('[data-testid=rows]');
  const card = rows.querySelector('[aria-posinset]')?.firstElementChild;
  return (card || !rows.firstElementChild?.offsetHeight) &&
    [card?.children[1].textContent, document.querySelector('[data-testid=count]').textContent];
};
const presses = ['load-64', 'more', 'increment', 'increment'];
const kept = [['65', '2'], ['66', '2']];
const count = () => document.readyState === 'complete' && document.querySelector('[data-testid=count]').textContent;
const ended = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=state]').textContent,
  document.body._log ?? null, (document.body.onclick ?? document.body.oninput) && 'a recorder'];
const values = () => ['draft', 'total'].map(id =>
  document.querySelector(`[data-testid=${id}]`).textContent);
const state = () => [document.querySelector('[data-testid=state]').textContent,
  document.querySelector('[data-testid=tip]').matches(':popover-open')];

function once(html, from, to) {
  if (html.split(from).length !== 2) throw Error('The seed needs one place: ' + from);
  return html.replace(from, found => to.replace('$&', () => found));
}
const seeds = {
  'no queue': html => once(html, "matches('button'))q.push(", "matches('nav'))q.push("),
  'only the last press': html => once(html, "matches('button'))q.push(", "matches('button'))q.splice(0,9,"),
  'reversed order': html => once(html, 'of log){', 'of log.reverse()){'),
  'delivered twice': html => once(html, 'n.onclick(e);', '{n.onclick(e);n.onclick(e);}'),
};

for (const engine of engines) {
  // WebKit does not paint the few words of this page before the rest arrives.
  if (engine !== 'webkit') test(`${engine}: a stalled page runs its early presses in order`, async () => {
    expect(await visit(engine, pages.turn, presses, ['more'], shown)).toEqual(kept);
    for (const [name, seed] of Object.entries(seeds)) {
      expect(await visit(engine, seed(pages.turn), presses, ['more'], shown), name).not.toEqual(kept);
    }
    // The start restores the visit from history.
    const before = ['search', 'home'];
    expect(await visit(engine, pages.turn, ['increment'], ['increment'], count, {before})).toEqual(['0', '1']);
    const fresh = once(pages.turn, '?.router)r.onclick=null', '?.router)0');
    expect(await visit(engine, fresh, ['increment'], ['increment'], count, {before}), 'a restored visit')
      .toEqual(['1', '2']);
  }, 120000);

  test(`${engine}: an early press runs only what its button can still do`, async () => {
    // Once closes itself. Leave stands in a condition, so it counts only as the first press. The
    // browser opens the popover when Add is pressed.
    const early = ['leave', 'leave', 'once', 'once', 'save', 'add'];
    expect(await visit(engine, pages.large, early, ['save'], state))
      .toEqual([['1 110 saved ', true], ['1 110 saved ', true]]);
    // A script that ends before it delivers the presses drops them and leaves no recorder.
    const stopped = once(pages.large, 'function drain(refused){', 'throw Error("no start");$&');
    const none = ['0 0 none', null, null];
    expect((await visit(engine, stopped, ['add'], [], ended, {refused: ['no start']}))[0]).toEqual(none);
    const left = once(stopped, "addEventListener('readystatechange'", "addEventListener('never'");
    expect((await visit(engine, left, ['add'], [], ended, {refused: ['no start']}))[0], 'a recorder that stays').not.toEqual(none);
    // A visit that is stopped never gets the script. WebKit reports no end of such a document.
    if (engine !== 'webkit') {
      expect((await visit(engine, pages.large, ['add'], [], ended, {stops: true}))[0]).toEqual(none);
      const parsed = once(pages.large, "addEventListener('readystatechange'", "addEventListener('never'");
      expect((await visit(engine, parsed, ['add'], [], ended, {stops: true}))[0], 'a recorder after a stop').not.toEqual(none);
    }
    // Ask runs a command, so it waits and opens no dialog. The browser opens Show's dialog, and
    // the presses before it still count.
    expect((await visit(engine, pages.large, ['ask', 'add', 'show'], [], state))[0][0]).toBe('2 0 none');
    // Once makes the row around Calm inert.
    expect((await visit(engine, pages.large, ['calm', 'once', 'calm'], [], state))[0][0]).toBe('0 1010 none');
    const awake = once(pages.large, ':not([inert],[inert] *)', '');
    expect((await visit(engine, awake, ['calm', 'once', 'calm'], [], state))[0][0], 'an inert button').toBe('0 2010 none');
    // The press goes to the page, because Playwright waits for a control below `inert`.
    const inDialog = {press: ['sure', 'unsure']};
    expect((await visit(engine, pages.escaped, ['show', inDialog], [], state))[0][0], 'a dialog in an inert part').toBe('2 0 none');
    const ancestors = pages.escaped.replaceAll("'[inert],dialog:modal'", "'[inert]'");
    expect((await visit(engine, ancestors, ['show', inDialog], [], state))[0][0], 'the inert part around the dialog').toBe('1 0 none');
    // A press on a control inside a button is not the button's.
    expect((await visit(engine, pages.large, ['inner', 'outer'], [], state))[0][0]).toBe('1 0 none');
    expect(pages.deferred).toContain('function _boot(');
    expect(await visit(engine, pages.deferred, early, ['add'], state))
      .toEqual([['1 110 saved ', true], ['2 110 saved ', false]]);
    expect(await visit(engine, pages.deferred, [], ['add', 'add'], state))
      .toEqual([['0 0 none', false], ['2 0 none', false]]);
    expect((await visit(engine, pages.deferred, [], [], ended))[0]).toEqual(none);
    // With this query Two stands one place lower. It keeps its element, so its press counts.
    const query = '?other=yes';
    for (const search of ['', query]) {
      expect((await visit(engine, pages.asked, ['two'], [], count, {query: search}))[0]).toBe('10');
    }
    // A start that gives the element of Two to One drops the press.
    const moved = once(pages.asked, 'adoptSite(node.dataset.k)!==adoptSite(row.key)', 'false');
    expect((await visit(engine, moved, ['two'], [], count, {query}))[0], 'a moved element').toBe('0');
    const reused = once(moved, '&&at===site(k)', '');
    expect((await visit(engine, reused, ['two'], [], count, {query}))[0], 'another button').toBe('1');
    // Tip has no action, so the press on the row is the first that runs. After it, a row can
    // stand for another item.
    expect((await visit(engine, pages.deferred, ['command', 'row'], [], state))[0][0]).toBe('1 0 none');
    expect((await visit(engine, pages.deferred, ['row', 'row', 'add'], [], state))[0][0]).toBe('2 0 none');
    expect((await visit(engine, once(pages.deferred, 'ran=1;', ''), ['row', 'row', 'add'], [], state))[0][0], 'a row after a press')
      .toBe('3 0 none');
    // Clear changes the text that a field shows.
    expect(await visit(engine, pages.sites, ['clear', 'add', 'add'], ['clear'], values))
      .toEqual([['', '2'], ['', '2']]);
    // An action reads where its button was pressed, although the text in the button took the press.
    const at = () => document.querySelector('[data-testid=at]').textContent;
    const [, place] = await visit(engine, pages.large, [], ['place'], at);
    expect((await visit(engine, pages.large, ['place'], [], at))[0]).toBe(place);
    expect((await visit(engine, once(pages.large, "'[inert]'))return;if(e.detail)", "'[inert]'))return;if(false)"), ['place'], [], at))[0], 'a late position')
      .not.toBe(place);
    const again = html => once(html, 'n.onclick(e);', 'n.click();');
    expect((await visit(engine, again(pages.large), ['add'], [], state))[0], 'a second click')
      .not.toEqual(['1 0 none', true]);
  }, 60000);
}

const place = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=at]').textContent, navigation.currentEntry.getState().router.stack.length,
  document.activeElement.dataset.testid ?? null, window.focused ?? 0];
for (const engine of engines) test(`${engine}: an early press can focus the window without an element lookup`, async () => {
  const watch = page => page.evaluate(() => {
    window.calls = 0;
    window.focus = () => { calls++; };
  });
  const read = () => document.readyState === 'complete' && [window.calls];
  const html = pages.windowFocus;
  expect(await visit(engine, html, [watch, 'ask'], ['ask'], read)).toEqual([[1], [2]]);
  expect(html.includes('focusById')).toBe(false);
}, 60000);

// Counts how often the field takes the focus.
const watch = page => page.evaluate(() => {
  window.focused = 0;
  document.querySelector('[data-testid=draft]').addEventListener('focus', () => { focused++; });
});
for (const engine of engines) test(`${engine}: an early press moves to another page or to a field`, async () => {
  const run = async (html, early, options) => (await visit(engine, html, early, [], place, options))[0];
  const {trips} = pages;
  // A click focuses no button in WebKit on a Mac.
  expect(await run(trips, ['add', 'go'])).toEqual(['other 1', 2, engine === 'webkit' ? null : 'go', 0]);
  expect((await run(trips, ['open'])).slice(0, 2)).toEqual(['other 0', 2]);
  // A press on the button in the condition counts only as the first one.
  expect((await run(trips, ['go', 'open'])).slice(0, 2)).toEqual(['other 0', 2]);
  // The visit of a reload is the one that the document shows, unless visits were made before it.
  expect((await run(trips, ['add', 'go'], {before: ['add']})).slice(0, 2)).toEqual(['other 1', 2]);
  const deep = {before: ['go', 'home']};
  expect((await run(trips, ['add', 'go'], deep)).slice(0, 2)).toEqual(['home 1', 3]);
  const stale = once(trips, '(here||', '(1||');
  expect((await run(stale, ['add', 'go'], deep)).slice(0, 2), 'a stale move').toEqual(['other 1', 4]);
  // The address names another visit than the document.
  for (const [query, name] of [['?from=mail', 'homemail 0'], ['#field', 'home 0']]) {
    expect((await run(trips, ['go'], {query})).slice(0, 2), query).toEqual([name, 1]);
    expect((await run(stale, ['go'], {query})).slice(0, 2), query).toEqual(['other 0', 2]);
  }
  expect(await run(trips, [watch, 'look'])).toEqual(['home 10', 1, 'draft', 1]);
  expect(await run(trips, [watch, 'look', 'look'])).toEqual(['home 20', 1, 'draft', 1]);
  // A person who has moved on keeps the focus, and the rest of the action still runs.
  const on = [watch, 'look', page => page.getByTestId('free').click()];
  expect(await run(trips, on)).toEqual(['home 10', 1, 'free', 0]);
  // Next leaves the focus in the field where the person types, and its action can still move it.
  const typing = page => page.getByTestId('free').pressSequentially('a');
  expect(await run(trips, [watch, typing, 'next'])).toEqual(['home 10', 1, 'draft', 1]);
  expect(await run(trips, [watch, 'next', typing])).toEqual(['home 10', 1, 'free', 0]);
  // The guard names another page, so the presses on the first one are dropped.
  const closed = {before: ['lock', page => page.evaluate(() => history.replaceState(null, '', '/'))]};
  expect((await run(pages.guarded, [{press: ['add', 'go']}])).slice(0, 2)).toEqual(['other 1', 2]);
  expect((await run(pages.guarded, [{press: ['add', 'go']}], closed)).slice(0, 2)).toEqual(['other 0', 2]);
  const marked = () => document.readyState === 'complete' && [document.activeElement.dataset.testid, getSelection().toString()];
  const mark = async early => (await visit(engine, trips, early, [], marked))[0];
  expect(await mark(['mark'])).toEqual(['words', 'some words']);
  expect(await mark(['mark', page => page.getByTestId('free').click()])).toEqual(['free', '']);
  const taken = once(trips, 'own===e.focused||own===document.body||n.contains(own)?aim:()=>{}', 'aim');
  expect(await run(taken, on), 'a focus that is taken').toEqual(['home 10', 1, 'draft', 1]);
}, 120000);

for (const engine of engines) test(`${engine}: a slide ends before the next early action`, async () => {
  const run = async (name, early, options, change = html => html) => {
    // The script of this page stands in a file.
    const [path] = /assets\/session\.[\w-]+\.js/.exec(pages[name]), file = join(work, name, path);
    const script = readFileSync(file, 'utf8');
    writeFileSync(file, change(script));
    try {
      const arrived = () => !document.activeViewTransition && document.querySelector('button').onclick && [
        document.querySelector('[data-testid=at]').textContent, navigation.currentEntry.getState().router.stack.length];
      // The file differs from its hash when a seed changes it.
      const html = pages[name].replace(/ integrity="[^"]*"/g, '');
      return (await visit(engine, html, early, [], arrived, {site: name, whole: true, ...options}))[0];
    } finally { writeFileSync(file, script); }
  };
  expect(await run('slide', ['add', 'open'])).toEqual(['detail 1', 2]);
  expect(await run('slide', ['open', 'add'])).toEqual(['detail 1', 2]);
  expect(await run('slide', ['open', 'another'])).toEqual(['home 0', 3]);
  expect(await run('slide', ['open', 'back'])).toEqual(['home 0', 1]);
  const pending = script => once(script, 'of log){slideFlush();', 'of log){');
  expect(await run('slide', ['open', 'another'], {}, pending), 'a slide that is dropped').toEqual(['home 0', 1]);
  // The opened page closes the field, so the edit after the press is dropped.
  expect(await run('slide', ['type', 'open'])).toEqual(['detail 5', 2]);
  expect(await run('slide', ['open', 'type'])).toEqual(['detail 0', 2]);
  const unsettled = script => once(script, 'if(rest.size)slideFlush();', '');
  expect(await run('slide', ['open', 'type'], {}, unsettled), 'an edit during a slide').toEqual(['detail 5', 2]);
  // The loop draws the first visit until the slide begins, so its button counts once.
  expect(await run('slides', ['open'])).toEqual(['detail', 2]);
  expect(await run('slides', ['open', 'open'])).toEqual(['detail', 2]);
  // The history restores more visits than the document shows.
  const ended = count => page => page.waitForFunction(count => !document.activeViewTransition &&
    navigation.currentEntry.getState()?.router?.stack.length === count, count);
  const before = ['open', ended(2), 'another', ended(3)];
  expect(await run('slide', ['open'], {before})).toEqual(['home 0', 3]);
}, 60000);

for (const engine of engines) test(`${engine}: early presses run while the opening request waits`, async () => {
  const html = pages.asking, reply = Promise.withResolvers();
  // The script starts before the reply, and the presses do not wait for it.
  const answer = async page => {
    const received = page.waitForResponse('https://feed.example/note');
    reply.resolve();
    await received;
  };
  expect(await visit(engine, html, [type('one'), 'save', 'add'], [answer, 'add'], written, {reply}))
    .toEqual([['draft one,save one,add,', ''], ['draft one,save one,add,add,', '']]);
  const stopped = once(html, 'function drain(refused){', 'throw Error("no start");$&');
  const [log] = (await visit(engine, stopped, ['add', 'add'], [], written, {refused: ['no start']}))[0];
  expect(log).toBe('');
}, 60000);

// What a person does with the keyboard, and what the page shows of it.
const keys = (on, ...keys) => ({on, keys});
// The options share their first letter, which moves to the next one. On a Mac an arrow opens the menu.
const down = on => keys(on, 'o'), space = on => keys(on, 'Space');
const right = on => keys(on, 'ArrowRight');
const left = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=log]').textContent,
  document.querySelector('[data-testid=state]')?.textContent,
  ...[...document.querySelectorAll('select,input')].map(n => n.type === 'checkbox' ? n.checked : n.value)];
const rest = [false, '3', '2026-01-02', '', false, 'a'];
const choiceSeeds = {
  'no record': html => once(html, 'if(!e.isTrusted)return;', 'return;'),
  'the order of the first choice': html => once(html, 'picks.delete(n);', ''),
  'delivered twice': html => once(html, "['input','change'])if(p[type]", "['input','change','change'])if(p[type]"),
};

for (const engine of engines) test(`${engine}: a stalled page delivers each early choice once, in order`, async () => {
  expect(pages.chosen).toContain('function _boot(');
  expect(pages.choices).not.toContain('function _boot(');
  const early = [down('kind'), space('ready'), 'type', right('size'), down('kind')];
  const kept = ['ready,draft words,size 4,kind c,', 'none 0', 'c', true, '4', '2026-01-02', 'words', false, 'a'];
  for (const name of ['choices', 'chosen']) {
    const html = pages[name];
    // The choices arrive before the next press, whose action reads them.
    expect(await visit(engine, html, early, ['apply'], left), name).toEqual([kept, kept.with(1, 'c 0')]);
    for (const [seed, change] of Object.entries(choiceSeeds)) {
      expect((await visit(engine, change(html), early, [], left))[0], `${name}, ${seed}`).not.toEqual(kept);
    }
    // The browser reports no change for a date until its new value is whole, and WebKit not before
    // the field loses the focus.
    const [day] = await visit(engine, html, [keys('day', 'ArrowUp'), keys('draft')], [], left);
    expect(day[0]).toBe(`day ${day[5]},`);
    expect(day[5]).not.toBe('2026-01-02');
    // A press reads the choice that was made before it.
    expect((await visit(engine, html, ['more', down('kind'), 'apply', down('kind')], [], left))[0])
      .toEqual(['kind b,kind c,', 'b 1', 'c', ...rest]);
    // The first choice closes the select of the second.
    expect((await visit(engine, html, [down('under'), space('lock')], [], left))[0][0]).toBe('under b,');
    expect((await visit(engine, html, [space('lock'), down('under')], [], left))[0])
      .toEqual(['', 'none 0', 'a', ...rest.with(4, true)]);
    // The field still has the focus.
    expect((await visit(engine, html, [down('kind'), 'type'], [], left))[0][0]).toBe('kind b,draft words,');
    // The browser can restore the choice of the visit before, which nobody made on this one.
    for (const back of name === 'chosen' ? [false, true] : [false]) {
      const [shown, after] = await visit(engine, html, [], ['apply'], left, {before: ['apply'], chosen: 'kind', back});
      expect([shown[0], after[0], after[1]], `back ${back}`).toEqual(['', '', 'a 0']);
      // Chromium restores it on a return and Firefox on a reload, and the page still sleeps.
      if (name === 'chosen' && engine === (back ? 'chromium' : 'firefox')) expect(shown[2]).toBe('b');
    }
  }
  const asleep = once(pages.chosen, 'if(r._picks?.wake)wake();', '');
  expect((await visit(engine, asleep, [down('kind')], [], left))[0][0], 'a page that sleeps').toBe('');
  // With the query, the start gives the place of a select to another one.
  const text = () => document.readyState === 'complete' && document.querySelector('[data-testid=log]').textContent;
  expect((await visit(engine, pages.moved, [down('two')], [], text))[0]).toBe('a b');
  const other = {query: '?other=yes'};
  expect((await visit(engine, pages.moved, [down('two')], [], text, other))[0]).toBe('a b');
  const given = once(pages.moved, 'adoptSite(node.dataset.k)!==adoptSite(row.key)', 'false');
  expect((await visit(engine, given, [down('two')], [], text, other))[0], 'a moved element').toBe('a a');
  const reused = once(given, '&&p.at===p.site(n._k??n.dataset.k??n.dataset.x)', '');
  expect((await visit(engine, reused, [down('two')], [], text, other))[0], 'another select').toBe('b a');
}, 120000);

// Drags the thumb of the range to a third value, and lets it go.
const drag = async page => {
  const box = await page.getByTestId('size').boundingBox();
  await page.mouse.move(box.x + box.width * 0.4, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.7, box.y + box.height / 2, {steps: 3});
};
const drop = page => page.mouse.up();
const recorder = () => document.readyState === 'complete' && [document.body._picks ?? null];

for (const engine of engines) test(`${engine}: an early choice runs what its control hears`, async () => {
  const see = async (html, early, late = [], options) => visit(engine, html, early, late, left, options);
  const thumb = () => document.readyState === 'complete' && [
    document.querySelector('[data-testid=log]').textContent, document.querySelector('input').value];
  expect(await visit(engine, pages.range, [drag], [drop], thumb)).toEqual([['', '6'], ['changed', '6']]);
  const otherSite = once(pages.range, '{at,site:picks.site}', "{at:'other',site:picks.site}");
  expect((await visit(engine, otherSite, [drag], [drop], thumb))[0]).toEqual(['', '3']);
  for (const name of ['kinds', 'asleep']) {
    const html = pages[name], asleep = name === 'asleep';
    expect(html.includes('function _boot(')).toBe(asleep);
    // The first action replaces the value, and the second still gets the choice.
    const both = async html => (await see(html, [down('both')]))[0].slice(0, 3);
    expect(await both(html), name).toEqual(['input b,change b,', '0', 'b']);
    expect(await both(once(html, "['input','change'])if(p[type]", "['change','input'])if(p[type]")), 'the other order')
      .not.toEqual(['input b,change b,', '0', 'b']);
    // The first turn sets a control that no action reads back to its state.
    const plain = async html => (await see(html, [down('plain')], ['more'])).map(shown => shown[3]);
    expect(await plain(html), name).toEqual([asleep ? 'b' : 'a', 'a']);
    const every = once(once(html, 'at=picks.site(n.dataset.k??n.dataset.x)', "at='0'"), "&&n['on'+type]", '');
    expect(await plain(every), 'a control without an action').toEqual(['b', 'b']);
    // The browser still reports the end of a drag that began before the script.
    const dragged = ['size 6,', '0', 'a', 'a', '6'], held = dragged.with(0, '');
    const range = async (html, early) => (await see(html, early, [drop])).map(shown => shown.slice(0, 5));
    expect(await range(html, [drag]), name).toEqual([held, dragged]);
    expect((await range(html, [drag, drop, drag]))[0], name).toEqual(dragged);
    expect(await range(once(html, "p[type]=picks.wake=1", "picks.wake=1"), [drag]), 'a drag that is dropped')
      .not.toEqual([held, dragged]);
    const [other] = await see(html, [space('on'), keys('at', 'ArrowUp'), keys('draft')]);
    expect(other[5]).not.toBe('2026-01-02T03:04');
    expect(other).toEqual([`flip,at ${other[5]},`, '0', 'a', 'a', '3', other[5], true, '']);
    // The listeners go away with the load, if the script never comes or stops before it delivers.
    expect((await visit(engine, html, [], [], recorder))[0], name).toEqual([null]);
    const never = html => once(html, "addEventListener('readystatechange'", "addEventListener('never'");
    // WebKit reports no end of a stopped document.
    if (engine !== 'webkit') {
      expect((await visit(engine, html, [down('both')], [], recorder, {stops: true}))[0], name).toEqual([null]);
      expect((await visit(engine, never(html), [down('both')], [], recorder, {stops: true}))[0], 'a recorder after a stop')
        .not.toEqual([null]);
    }
    if (asleep) continue;
    // The verdict on the first turn says nothing on what a person entered.
    const verdict = once(html, "const refused=verdict!=='Accepted'", 'const refused=true');
    expect((await see(verdict, [down('both'), 'type']))[0][0]).toBe('input b,change b,draft words,');
    const thrown = once(html, 'function deliverPicks(', 'throw Error("no start");$&');
    const refused = ['no start'];
    expect((await visit(engine, thrown, [down('both')], [], recorder, {refused}))[0]).toEqual([null]);
    expect((await visit(engine, never(thrown), [down('both')], [], recorder, {refused}))[0], 'a recorder that stays')
      .not.toEqual([null]);
  }
  // Text alone starts no waiting script. The first press delivers it.
  const typed = async html => (await see(html, ['type'], ['more'])).map(shown => shown[0]);
  expect(await typed(pages.asleep)).toEqual(['', 'draft words,']);
  expect(await typed(once(pages.asleep, 'picks.set(key,p);', 'picks.set(key,p);picks.wake=1;')), 'text that starts the script')
    .toEqual(['draft words,', 'draft words,']);
  // The styled field takes the turn of the field that it replaces.
  const styled = async html => (await see(html, [down('kind'), 'type']))[0][0];
  expect(await styled(pages.styled)).toBe('kind b,draft words,');
  expect(await styled(once(pages.styled, 'if(t)held.set(n,t);', '')), 'a field that loses its turn')
    .toBe('draft words,kind b,');
  // The history restores the route that the document shows.
  const restored = async html => (await visit(engine, html, [down('two')], [],
    () => document.readyState === 'complete' && document.querySelector('[data-testid=log]').textContent, {before: []}))[0];
  expect(await restored(pages.moved)).toBe('a b');
}, 120000);

const texts = (...ids) => `document.readyState === 'complete' && ${JSON.stringify(ids)}.map(id =>
  (n => n.value ?? n.textContent)(document.querySelector('[data-testid=' + id + ']')))`;
const type = words => async page => {
  const field = page.getByTestId('draft');
  await field.evaluate(n => { n.focus(); n.setSelectionRange(n.value.length, n.value.length); });
  await field.pressSequentially(words);
};
const written = texts('log', 'draft');

for (const engine of engines) test(`${engine}: early edits and presses run in the order they were made`, async () => {
  const early = ['add', type('one'), 'save', type(' two'), 'save', type('!')];
  const kept = ['add,draft one,save one,draft one two,save one two,draft one two!,', 'one two!'];
  for (const name of ['form', 'routed form']) {
    const html = pages[name], run = async (html, early, options) => (await visit(engine, html, early, [], written, options))[0];
    expect(await run(html, early), name).toEqual(kept);
    // A visit from history gives the presses of its own document the same order.
    expect(await run(html, early, {before: []}), `${name}, a reload`).toEqual(kept);
    const [log, draft] = await run(html, [type('new'), 'save'], {before: [type('old')], back: true});
    // The browser can put the old text back before the new one is typed.
    expect(['draft new,save new,', 'draft oldnew,save oldnew,'], `${name}, a return`).toContain(log);
    expect(draft).toBe('');
    expect(await run(html, [type('one'), 'save'])).toEqual(['draft one,save one,', '']);
    // Save empties the field that the person went back to, and the next text starts there.
    const back = html => visit(engine, html, [type('one'), 'save', page => page.getByTestId('draft').focus()], [type('x')], written);
    const emptied = [['draft one,save one,', ''], ['draft one,save one,draft x,', 'x']];
    expect(await back(html), `${name}, the field again`).toEqual(emptied);
    expect(await back(once(html, 'if(rest.sent){', 'if(0){')), 'a field that stays held').not.toEqual(emptied);
    expect(await run(once(html, ',seal()]', ']'), early), 'presses that hold no edit').not.toEqual(kept);
    expect(await run(once(html, 'p.value=n.value', 'p.value=n'), early), 'the text of the last moment').not.toEqual(kept);
  }
  // The browser puts the text of the visit before back into a field that nobody uses: Chromium on a
  // return and Firefox on a reload. The first turn of the long form patches twice.
  const back = engine === 'chromium';
  if (engine !== 'webkit') for (const name of ['routed form', 'long form']) {
    const [put] = await visit(engine, pages[name], [], [], written, {before: [type('old'), 'add'], back});
    expect(put, `${name}, a text put back`).toEqual(['draft old,', 'old']);
  }
  // Enter presses the button, and the field has no focus then either.
  expect((await visit(engine, pages.form, [type('one'), keys('save', 'Enter')], [], written))[0]).toEqual(['draft one,save one,', '']);
}, 60000);

for (const engine of engines) test(`${engine}: commands that open nothing before the presses hold none back`, async () => {
  const early = ['add', type('one'), 'add'], kept = ['add,draft one,add,', 'one'];
  for (const name of ['quiet', 'swiped']) {
    expect(await visit(engine, pages[name], early, ['add'], written), name)
      .toEqual([kept, ['add,draft one,add,add,', 'one']]);
  }
}, 60000);

for (const engine of engines) test(`${engine}: a page in modules runs early presses once its planned start has come`, async () => {
  const html = pages.split;
  expect(html.includes('<script type="importmap">')).toBe(true);
  const started = `document.querySelector('[data-testid=add]').onclick && ${written}`;
  const run = (early, options) => visit(engine, html, early, ['add'], started, {site: 'split', whole: true, ...options});
  expect(await run(['add', 'add'])).toEqual([['add,add,', ''], ['add,add,add,', '']]);
  const form = [['draft one,save one,', ''], ['draft one,save one,add,', '']];
  expect(await run([type('one'), 'save'])).toEqual(form);
  expect(await run([type('one'), 'save'], {before: ['add'], back: true}), 'a return').toEqual(form);
}, 60000);

for (const engine of engines) test(`${engine}: a page whose first turn was refused acts again after a link`, async () => {
  const html = pages.refusing;
  expect(html.includes('reopened=')).toBe(true);
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: () => new Response(html, {headers: {'content-type': 'text/html'}})});
  const page = await browsers[engine].newPage();
  try {
    await page.goto(server.url.href + '?bad=yes');
    expect(await page.evaluate(() => !document.querySelector('[data-testid=add]').onclick), 'a refused turn').toBe(true);
    await page.getByTestId('other').click();
    await page.waitForURL('**/other');
    await page.getByTestId('add').click();
    await page.getByTestId('draft').pressSequentially('x');
    await page.getByTestId('save').click();
    expect(await (await page.waitForFunction(written)).jsonValue()).toEqual(['add,draft x,save x,', '']);
  } finally {
    await page.close();
    server.stop(true);
  }
}, 60000);

for (const engine of engines) test(`${engine}: a new draft leaves an earlier change in place`, async () => {
  const blur = page => page.getByTestId('add').focus();
  const early = [type('a'), blur, type('b')];
  for (const name of ['commits', 'both']) {
    const first = name === 'both' ? 'draft a,commit a,draft ab,' : 'commit a,';
    const log = first + 'commit ab,';
    expect(await visit(engine, pages[name], ['add', ...early], [blur], written), name)
      .toEqual([['add,' + first, 'ab'], ['add,' + log, 'ab']]);
    expect((await visit(engine, pages[name], [...early, 'save'], [], written))[0], name)
      .toEqual([log + 'save ab,', '']);
    const again = [type('a'), blur, 'save', page => page.getByTestId('draft').focus()];
    expect((await visit(engine, pages[name], again, [], written))[0], `${name}, the field again`)
      .toEqual([(name === 'both' ? 'draft a,' : '') + 'commit a,save a,', '']);
  }
}, 60000);

for (const engine of engines) test(`${engine}: a checkbox without a reader never holds a draft`, async () => {
  const held = async page => expect(await page.evaluate(() =>
    [...document.body._picks.held.keys()].map(n => n.dataset.testid))).toEqual(['draft']);
  await visit(engine, pages.commits, [type('a'), 'unread', held, 'save', held], [], written);
}, 60000);

for (const engine of engines) test(`${engine}: a press on a label runs its action once`, async () => {
  const read = `document.readyState === 'complete' && [document.querySelector('[data-testid=log]').textContent,
    document.querySelector('[data-testid=box]').checked]`;
  for (const name of ['form', 'routed form']) {
    const run = async (html, early, late = []) => (await visit(engine, html, early, late, read)).at(-1);
    for (const id of ['tick', 'box']) {
      // The browser answers the click on the text with one on the checkbox.
      expect(await run(pages[name], [], [id]), `${name}, ${id}`).toEqual(['add,flip,', true]);
      expect(await run(pages[name], [id]), `${name}, an early ${id}`).toEqual(['add,flip,', true]);
    }
    expect(await run(pages[name], ['tick', 'tick'])).toEqual(['add,flip,add,flip,', false]);
    // A disabled control gets no click, so the one on the text counts.
    expect(await run(pages[name], ['closed'], ['closed'])).toEqual(['add,add,', false]);
    // The browser sends the click on to an inert control, and that one counts.
    expect(await run(pages[name], ['idle'], ['idle']), `${name}, an inert control`).toEqual(['add,add,', false]);
    const twice = once(pages[name], "else if(n===l&&!c.matches(':disabled'))return;", '').replaceAll("&&!c.onclick&&!c.matches(':disabled'))return;", '&&0)return;');
    expect(await run(twice, ['tick']), 'both clicks').not.toEqual(['add,flip,', true]);
  }
}, 60000);

for (const engine of engines) test(`${engine}: a page whose script is in a file keeps early presses`, async () => {
  for (const name of Object.keys(scripts).filter(name => name.includes('shell'))) {
    expect(pages[name]).toContain('<script src="/assets/session.');
    const run = async (html, early, options) => (await visit(engine, html, early, ['add'], written, {site: name, whole: true, ...options}));
    expect(await run(pages[name], ['add', 'add']), name).toEqual([['add,add,', ''], ['add,add,add,', '']]);
    const form = [['draft one,save one,', ''], ['draft one,save one,add,', '']];
    expect(await run(pages[name], [type('one'), 'save']), name).toEqual(form);
    expect(await run(pages[name], [type('one'), 'save'], {before: ['add'], back: true}), `${name}, a return`).toEqual(form);
    expect((await run(once(pages[name], "'))q.push(", "')&&0)q.push("), ['add', 'add']))[0], 'no queue').toEqual(['', '']);
  }
  // The start of these pages can come after the end of the parse, and the queue waits for it.
  const slow = once(pages['asking shell'], '<head>', '<head><script>const later = setTimeout; setTimeout = (run, time = 0) => later(run, time + 300);</script>');
  const started = `document.querySelector('[data-testid=add]').onclick && ${written}`;
  const start = async html => (await visit(engine, html, [type('one'), 'add', 'add'], [], started, {site: 'asking shell', whole: true}))[0];
  expect(await start(slow)).toEqual(['draft one,add,add,', 'one']);
  expect(await start(once(slow, 'if(!r._late)', '')), 'a queue that ends with the parse').not.toEqual(['draft one,add,add,', 'one']);
  // The page stalls behind its button, or its script does.
  const html = pages.shared, count = texts('n');
  expect(html).toContain('<script defer src="/regions/');
  for (const whole of [false, true]) {
    expect(await visit(engine, html, ['add', 'add'], ['add'], count, {site: 'shared', whole}), `whole ${whole}`).toEqual([['2'], ['3']]);
  }
  const door = /<script>\(\(\)=>\{const s=document\.currentScript.*?<\/script>/.exec(html)[0];
  const last = once(html, door, '').replace('<script defer', found => door + found);
  expect((await visit(engine, last, ['add', 'add'], [], count, {site: 'shared'}))[0], 'a door behind the page').toEqual(['0']);
}, 90000);

for (const engine of engines) test(`${engine}: a short page keeps early presses when it stalls before its script`, async () => {
  const {small} = pages;
  expect(gzipSync(small).length).toBeLessThan(flight);
  expect(pages.sites).toContain('data-x=');
  const script = html => html.indexOf('<script>(()=>{');
  expect(script(small)).toBeGreaterThan(0);
  expect(small.slice(0, script(small))).toContain('data-testid="add"');
  const run = async html => (await visit(engine, html, ['add'], ['add'], state, {at: script(html)})).map(([text]) => text);
  expect(await run(small)).toEqual(['1 0 none', '2 0 none']);
  expect(await run(seeds['no queue'](small)), 'no queue').toEqual(['0 0 none', '1 0 none']);
}, 60000);
