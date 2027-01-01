// Routed data apps' documents share authenticated modules (LLP 1191 D2.3), run under the policy
// their build records in Chromium, Firefox and WebKit. A cold load fetches the shared runtime
// and its routes' modules at once and no other route's view; a navigation fetches a route's
// module when it first shows the route and never again. Nothing violates the policy before or
// after a reload. A tampered module never runs. The page keeps text typed during loading.
// A held press sends the field values at that press and keeps what it wrote into them.
// Each held checkbox click delivers one change. A held press on an icon reaches its button.
// A failed fetch refuses held presses and the next press fetches again and lands once
// (LLP 1177.022 I1, I2). The page also fetches again by itself, when the person types and when
// the browser is back online, and keeps the typed text.
// A navigation whose view cannot be fetched leaves the page and its address, and opens a new
// document if the server no longer has the file. A client shell drops a held press that comes too
// late for its command, and runs a gesture and a live reader under the policy it records.
// A navigation waiting for its route's module is dropped when Back or a new visit supersedes it.
// A cold entry reads its query as the monolithic publication does, and an app that only reads
// data splits and navigates the same way, drawing both branches of its item route and a home
// branch on a query that names a route. A stack view whose `notfound` screen the compiler wrote
// draws both branches of its item route from the item's module. The loader's manifest work is
// counted at 8, 64 and 512 units against LLP 1177.022 §4.3, and loaders that fetch twice or scan
// the manifest are refused.
// A press calls the app's own provider under the policy of its page, split or whole.
import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync} from 'node:fs';
import {join, relative, resolve} from 'node:path';
import {clientShellTests} from './client-shell.mjs';
import {
  sites, json, serveNotes, serveItems, openPage, titled, texted, sorted, noViolations, seedRuntime,
  seedDocument, replaceOnce, typedEarly, savedBetween, clickCounts, clearedEarly,
  replacedWhileOpening, backWhileOpening, heldPress, fetchedAgain, heldCopy, ranHeld, droppedHeld,
  heldInside, ranInside, actedMeanwhile, keptAct, failedView, failedAsStated, adoptedAgain,
  typedKept, savedInOrder, stayedCleared, stayedReplaced, stayedBack, landedOnce, readsWhileOpening, wentAway,
} from './data-split-acts.mjs';
import {derivedCountsTests} from './derived-counts.mjs';
import {listedBesideGuardTests} from './listed-beside-guard.mjs';
import {listedRouteTests} from './listed-route.mjs';
import {foreignForms} from '../support/foreign-forms.mjs';
import {refusesToListen, withPublicationHost} from './publication-host.mjs';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';

const root = resolve(import.meta.dir, '../../..');
const engines = {
  chromium: {},
  firefox: process.env.FIREFOX_BIN ? {executablePath: process.env.FIREFOX_BIN} : {},
  webkit: process.env.WEBKIT_BIN ? {executablePath: process.env.WEBKIT_BIN} : {},
};
let work, publisher;

// Publishes `app` into the work directory: split (`deferred` null) or whole (false).
function publish(name, app, deferred = null) {
  const out = join(work, name);
  const run = Bun.spawnSync([publisher, 'cold_entries::route_loading_publication', '--ignored', '--exact', '--nocapture'], {
    cwd: root, env: {...process.env, EXACT_ROUTE_LOADING_ENVELOPE: '1',
      EXACT_ROUTE_LOADING_BUILD: JSON.stringify([join(root, app), out, false, deferred])},
  });
  assert.equal(run.exitCode, 0, run.stdout.toString() + run.stderr.toString());
  const line = run.stdout.toString().split('\n').find(l => l.startsWith('ROUTE_LOADING_ENVELOPE='));
  const envelope = line.slice('ROUTE_LOADING_ENVELOPE='.length);
  writeFileSync(out + '.json', envelope);
  return {out, regions: JSON.parse(envelope).result.regions};
}

beforeAll(async () => {
  const build = Bun.spawn(['cargo', 'test', '-p', 'exact-static-web', '--test', 'all', '--no-run', '--message-format=json'], {
    cwd: root, env: {...process.env, CARGO_INCREMENTAL: '0'}, stdout: 'pipe', stderr: 'inherit',
  });
  const messages = (await new Response(build.stdout).text()).trim().split('\n').map(line => JSON.parse(line));
  assert.equal(await build.exited, 0);
  publisher = messages.find(m => m.target?.name === 'all' && m.executable)?.executable;
  work = realpathSync(mkdtempSync(join(root, 'target/data-split-')));
  for (const [name, app] of [['notes', 'apps/notes'], ['routes', 'apps/web-fixture/routes'],
    ['search', 'web/tests/route-loading/search'], ['read', 'web/tests/route-loading/read-routes'], ['stack', 'web/tests/route-loading/stack-routes'],
    ['icons', 'web/tests/route-loading/icon-routes']]) {
    sites[name] = publish(name, app);
    sites[name + 'Whole'] = publish(name + '-whole', app, false);
    assert.equal(sites[name].regions.data, true, name);
    assert.equal(sites[name + 'Whole'].regions, undefined, name);
  }
  const app = mkdtempSync(join(work, 'tools-'));
  writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.route.tools', name: 'Tools'}}));
  const tools = `routes nav:
  home "/" render=build
  research "/research" render=build
  appraisal "/appraisal" render=build
  solo "/solo" render=build
  catalog "/catalog" render=build
  extra "/extra" render=build
  list "/list" render=build
  help "/help" render=build
component App:
  state count = 0
  derive page = top(nav).name
  derive valuation = page == "research" || page == "appraisal"
  action visit(url: string):
    count = count + 1
    nav = push(nav, url)
  action edit:
    nav = replace(nav, "/?q=edit")
  action add:
    count = count + 100
  view:
    column:
      text count.toString() testId="count"
      text searchParam(top(nav), "q") testId="query"
      button "Edit" press=edit testId="edit"
      button "Next" press=visit("/solo") testId="next"
      button "Add" press=add testId="add"
      link href="/solo" testId="plain":
        text "Plain"
      link href="/solo" press=visit("/solo") testId="link":
        text "Visit"
      button "Research" press=visit("/research") testId="research"
      if top(nav).name == "solo":
        text "Solo" testId="solo"
${Array.from({length: 20}, (_, i) => '        text "Solo row ' + i + '"').join('\n')}
      if valuation:
        text page testId="value"
${Array.from({length: 330}, (_, i) => '        text "Valuation workspace entry number ' + i + '"').join('\n')}
`;
  for (const name of ['tools', 'form']) {
    const field = name === 'form' ? '      input blur=edit aria-label="Query"\n' : '';
    writeFileSync(join(app, 'app.contract'), tools.replace('      text count', field + '      text count'));
    sites[name] = publish(name, relative(root, app));
  }
  writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.route.press', name: 'Press'},
    grants: ['clipboard.write'], web_live_markdown: true, web_routes: {client_shell: true}}));
  const press = tools.replaceAll('render=build', 'render=client').replace('component App:', `type Note = { id: string, text: string }
type Feed = { entries: Note[] }
source feed(room: string) -> Feed:
  url "https://routes.example/feed/{room}"
component App:
  state pointed = false
  resource replies = feed(top(nav).name) as shape Feed else empty()`)
    .replace('  view:', `  action copy:
    copyText("copied")
  action over(on: bool):
    pointed = on
  action left:
    count = count + 10
  view:`)
    .replace('      text count', `      button "Copy" press=copy testId="copy"
      button "Watched" press=copy hover=over testId="watched"
      input type="checkbox" checked=pointed press=copy aria-label="Boxed" testId="boxed"
      row role="button" aria-label="Row" press=copy testId="row":
        button "Over" press=add hover=over testId="over"
        input type="checkbox" checked=pointed press=add aria-label="Inner" testId="inner"
      button "Part" press=visit("/solo#part") testId="part"
      text top(nav).fragment testId="fragment"
      column width=300 height=64 testId="card" gesture="swipe(both, knee=64, commit=110)" swipeleft=left
      for entry in replies.entries key=entry.id:
        text entry.text markup="markdown" testId="reply"
      text count`);
  writeFileSync(join(app, 'app.contract'), press);
  sites.press = publish('press', relative(root, app));
  writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.route.opening', name: 'Opening'}}));
  writeFileSync(join(app, 'app.contract'), `routes nav:
  home "/" Home
  about "/about" About
  item "/items/:id" Item
  other "/others/:id" Other
type Named = { name: string }
source named() -> Named:
  url "https://opening.example/names"
source item(id: string, turn: number) -> Named:
  url "https://opening.example/items/{id}"
source visit(id: string) -> Named:
  url "https://opening.example/visits/{id}"
  method "POST"
source rename(name: string) -> Named:
  url "https://opening.example/names/1"
  method "PATCH"
  body json
component App:
  state turn = 0
  resource names = named() as shape Named else empty()
  mutation saved as shape Named
  provide:
    turn = turn
  action open(to: string):
    nav = push(nav, path("item", to))
  action leave:
    nav = push(nav, path("about"))
  action again:
    turn = turn + 1
  action save:
    send saved = rename("New")
  view:
    column:
      text names.name testId="names"
      text saved?.name ?? "" testId="saved"
      button "One" press=open("1") testId="open-1"
      button "Two" press=open("2") testId="open-2"
      button "Leave" press=leave testId="leave"
      button "Again" press=again testId="again"
      button "Save" press=save testId="save"
      outlet
component Home:
  view:
    text "Home"
component About:
  view:
    text "About"
component Long:
  view:
    column:
${Array.from({length: 330}, (_, i) => '      text "A long view that two routes share, row ' + i + '"').join('\n')}
component Item(id: string):
  inject:
    turn: number
  resource detail = item(id) with turn as shape Named else empty()
  resource seen = visit(id) as shape Named else empty()
  view:
    column:
      text pending(detail).toString() testId="pending"
      text failed(detail) ? "Failed" : detail.name testId="item"
      text seen.name
${Array.from({length: 40}, (_, i) => '      text "Item row ' + i + '"').join('\n')}
      Long()
component Other(id: string):
  view:
    column:
      text id
      Long()
`);
  sites.opening = publish('opening', relative(root, app));
  const read = readFileSync(join(root, 'web/tests/route-loading/read-routes/app.contract'), 'utf8');
  const rows = Array.from({length: 32}, (_, i) => '        text "Home row ' + i + '"').join('\n');
  const shell = read.replace('      if entry.name == "about":', rows + '\n      if entry.name == "about":');
  const client = (name, source, options = {}) => {
    writeFileSync(join(app, 'app.contract'), source);
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'test.route.shell', name: 'Shell'}, web_routes: {client_shell: true, ...options},
    }));
    return publish(name, relative(root, app));
  };
  sites.shell = client('shell', shell);
  sites.shellRecord = client('shell-record', shell);
  sites.launch = client('launch', shell.replace('entry.params.id : ""', 'entry.params.id : "root"')
    .replace('text "Home" testId="heading"', 'text item.title testId="heading"'));
  sites.windows = client('windows', shell.replace('item "/items/:id"', 'item "/items/:id" ?rev: string = "" identity')
    .replace('      text entry.url', `      link "First" href="/items/a?rev=one" window="reuse"
      link "Second" href="/items/a?rev=two" window="reuse"
      text entry.url`));
  const stack = readFileSync(join(root, 'web/tests/route-loading/stack-routes/app.contract'), 'utf8');
  sites.stackShell = client('stack-shell', stack.replace('    item "/items/:id"', `    create "/items/new"
    item "/items/:id":
      edit "/items/:id/edit"`).replace('        if e.name == "item":', `        if e.name == "edit":
          text "Edit" testId="edit"
        if e.name == "item":`), {reserved_literals: true});
}, 300000);
afterAll(() => { if (work) rmSync(work, {force: true, recursive: true}); });

for (const tests of [listedRouteTests, listedBesideGuardTests, clientShellTests, derivedCountsTests])
  tests(engines, () => work, (name, app) => publish(name, relative(root, app)));

// Two pages share one activation, and more pages split by view.
const providers = {
  plain: `return {sound: 'rung'};`,
  Function: `return {sound: new Function("return 'rung'")()};`,
  // A module whose function a returns 42.
  Wasm: `const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,5,1,96,0,1,127,3,2,1,0,7,5,1,1,97,0,0,10,6,1,4,0,65,42,11]);
  const {instance} = await WebAssembly.instantiate(bytes);
  return {sound: instance.exports.a() === 42 ? 'rung' : 'wrong'};`,
};
for (const count of [2, 8]) for (const [kind, code] of Object.entries(providers)) for (const [engine, options] of Object.entries(engines))
  test(`${engine} a page of ${count} calls its provider under its policy (${kind})`, async () => {
    const names = ['home', 'other', ...Array.from({length: count - 2}, (_, i) => 'page' + i)];
    const app = mkdtempSync(join(work, 'bell-')), bell = join(app, 'modules/bell');
    mkdirSync(join(bell, 'web'), {recursive: true});
    writeFileSync(join(bell, 'module.contract'), 'type Bell = {\n  sound: string,\n}\n\nmodule:\n  async ring() -> Bell\n');
    writeFileSync(join(bell, 'web/index.mjs'), `export async function ring() {\n  ${code}\n}\n`);
    writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.bell', name: 'Bell'}, packages: ['local/bell']}));
    writeFileSync(join(app, 'app.contract'), `use ring, Bell from "local/bell"
routes nav:
${names.map(name => `  ${name} "/${name === 'home' ? '' : name}" render=build`).join('\n')}
component App:
  mutation bell as shape Bell
  action press:
    send bell = ring()
  view:
    column:
      button "Ring" press=press
      text bell?.sound ?? "" testId="sound"
      link "Other" href="/other"
${names.map(name => `      if top(nav).name == "${name}":\n        h1 "${name}"\n${Array.from({length: 48}, (_, row) => `        text "${name} row ${row}"`).join('\n')}`).join('\n')}
`);
    const {out, regions} = publish(app.split('/').at(-1) + '-out', relative(root, app));
    assert.equal(!!regions, kind === 'plain');
    const browser = await suiteBrowser(engine, options), context = await browser.newContext();
    try {
      await withPublicationHost(out, async origin => {
        const page = await context.newPage(), problems = [];
        page.on('pageerror', error => problems.push(error.message));
        page.on('console', message => { if (/Content.Security.Policy/i.test(message.text())) problems.push(message.text()); });
        for (const path of ['', 'other']) {
          await page.goto(origin + path);
          await page.getByRole('button', {name: 'Ring'}).click();
          await page.getByTestId('sound').filter({hasText: /^rung$/}).waitFor({timeout: 10000});
        }
        assert.deepEqual(problems, []);
      });
    } finally {
      await context.close();
    }
  }, 60000);

test('a shared client shell must name every served route and its opening module', async () => {
  const refuse = async (seed, reason, {out} = sites.shellRecord) => {
    const record = out + '.json', original = readFileSync(record, 'utf8');
    const changed = JSON.parse(original);
    seed(changed.result.regions);
    writeFileSync(record, JSON.stringify(changed));
    try {
      await refusesToListen(out, reason);
    } finally {
      writeFileSync(record, original);
    }
  };
  await refuse(r => { r.patterns.item = '/wrong'; }, /different client shell pattern/);
  await refuse(r => { r.continuation = r.templates.about; }, /Invalid shared client shell/);
  await refuse(r => { r.templates.item = r.templates.about; }, /opens item with another template/);
  // A split shell with a reader has one policy, under both names.
  const press = JSON.parse(readFileSync(sites.press.out + '.json', 'utf8'));
  assert.deepEqual(press.result.reader_policies, press.result.regions.policies);
  await refuse(r => { r.policies['index.html'] = r.policies['index.html'].replace("script-src 'self'", ''); },
    /Live Markdown requires a standalone publication/, sites.press);
});

// The boot holds a press on a control with a key, and leaves any other control to the browser.
test('every control in a split document has a key', () => {
  const keyless = html => [...html.matchAll(/<(?:button|input|label)\b[^>]*>/g)].map(([tag]) => tag)
    .filter(tag => !tag.includes(' data-k='));
  assert.equal(keyless('<label data-k="n1"></label><button type="button"></button>').length, 1);
  let documents = 0;
  for (const {out, regions} of Object.values(sites)) if (regions?.data)
    for (const file of new Bun.Glob('**/*.html').scanSync(out)) {
      documents++;
      assert.deepEqual(keyless(readFileSync(join(out, file), 'utf8').replace(/<script[^]*?<\/script>/g, '')), [], file);
    }
  assert.ok(documents > 6, `${documents} documents`);
});

for (const engine of Object.keys(engines)) {
  test(`${engine} a client shell shares its launch request URL reader on both entry paths`, async () => {
    const {out, regions: {continuation, templates}} = sites.launch;
    const html = readFileSync(join(out, 'index.html'), 'utf8');
    assert.match(html, /<script data-exact-route-requests>/);
    assert.equal(html.match(/function routeURL\(/g)?.length, 1);
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      for (const [path, id, view] of [['', 'root', templates.home], ['items/a?q=first', 'a', templates.item]]) {
        const {page, errors, modules} = await openPage(browser);
        const reads = [];
        await serveItems(page, reads);
        await page.goto(origin + path);
        await texted(page, 'heading', 'Item ' + id);
        if (path) await texted(page, 'query', 'first');
        assert.deepEqual(reads, [id]);
        assert.deepEqual(sorted(modules), sorted([continuation, view]));
        assert.deepEqual(errors, []);
        await page.close();
      }
    });
  }, 30000);

  test(`${engine} a client shell distinguishes window identities by query`, async () => {
    const {out, regions} = sites.windows;
    assert.ok(regions.client_shell);
    await withPublicationHost(out, async origin => {
      const {page, errors} = await openPage(await suiteBrowser(engine, engines[engine]));
      await page.addInitScript(() => {
        window.names = [];
        window.open = (_, name) => { window.names.push(name); return null; };
      });
      await page.goto(origin);
      await page.waitForFunction(() => !!document.querySelector('[data-testid=push]').onclick);
      for (const name of ['First', 'Second', 'First']) await page.getByRole('link', {name}).click();
      const names = await page.evaluate(() => window.names);
      assert.equal(names.length, 3);
      assert.notEqual(names[0], names[1]);
      assert.equal(names[0], names[2]);
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  test(`${engine} a client shell loads the linked view alongside the runtime and restores visits`, async () => {
    const {out, regions} = sites.shell;
    assert.ok(regions?.data);
    const {continuation, templates: {home, item}} = regions;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(browser);
      await serveItems(page);
      const held = Promise.withResolvers();
      await page.route('**' + continuation, async route => {
        await held.promise;
        await route.continue();
      });
      const opening = page.waitForRequest('**' + item);
      await page.goto(origin + 'items/a?q=first', {waitUntil: 'domcontentloaded'});
      await opening;
      held.resolve();
      await texted(page, 'heading', 'Item a');
      await texted(page, 'query', 'first');
      assert.deepEqual(sorted(modules), sorted([continuation, item]));
      await page.getByTestId('destination').fill('/');
      await page.getByTestId('push').click();
      await texted(page, 'heading', 'Home');
      assert.deepEqual(modules.slice(2), [home]);
      modules.length = 0;
      await page.reload();
      await page.waitForFunction(() => !!document.querySelector('[data-testid=push]').onclick);
      assert.deepEqual(sorted(modules), sorted([continuation, home, item]));
      await page.goBack();
      await texted(page, 'heading', 'Item a');
      await page.goForward();
      await texted(page, 'heading', 'Home');
      assert.deepEqual(sorted(modules), sorted([continuation, home, item]));
      await noViolations(page, 'client shell');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  test(`${engine} a client shell loads the ancestors a stack draws on a direct visit`, async () => {
    const {out, regions: {continuation, templates}} = sites.stackShell;
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(await suiteBrowser(engine, engines[engine]));
      await serveItems(page);
      await page.goto(origin + 'items/a');
      await texted(page, 'item-second-id', 'Second stack view of a');
      assert.deepEqual(sorted(modules), sorted([continuation, templates.home, templates.item]));
      await page.getByTestId('back').click();
      await page.waitForURL(origin);
      await texted(page, 'heading', 'Home');
      assert.equal(modules.length, 3);
      for (const id of ['new', 'a']) {
        modules.length = 0;
        await page.goto(origin + 'items/' + id + '/edit');
        await texted(page, 'edit', 'Edit');
        const expected = new Set([continuation, templates.home, templates.edit]);
        if (id === 'a') expected.add(templates.item);
        assert.deepEqual(sorted(modules), sorted(expected));
      }
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  test(`${engine} a client shell retries a failed import and delivers only the new press with its draft`, async () => {
    const {out, regions: {templates}} = sites.shell;
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(await suiteBrowser(engine, engines[engine]));
      const held = Promise.withResolvers();
      await page.route('**' + templates.home, async route => {
        await held.promise;
        await route.abort();
      }, {times: 1});
      const refused = page.waitForEvent('console', m => m.type() === 'error' && m.args().length > 0);
      await page.goto(origin, {waitUntil: 'domcontentloaded'});
      await page.getByTestId('clear').click();
      held.resolve();
      await refused;
      await page.getByTestId('destination').fill('/about');
      await page.getByTestId('push').click();
      await texted(page, 'heading', 'About');
      await texted(page, 'clicks', '');
      assert.equal(modules.filter(path => path === templates.home).length, 2);
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  test(`${engine} a client shell runs a held press only while its command can still work`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    // The press of a control with a second handler, or of a checkbox, is a listener.
    await Promise.all(['copy', 'watched', 'boxed'].map(async control => {
      ranHeld(await heldCopy(browser, true, null, control));
      droppedHeld(await heldCopy(browser, false, null, control));
    }));
    for (const control of ['over', 'inner']) ranInside(await heldInside(browser, control));
  }, 60000);

  test(`${engine} a client shell runs a gesture and a live reader under its policy`, async () => {
    await withPublicationHost(sites.press.out, async origin => {
      const {page, errors, modules} = await openPage(await suiteBrowser(engine, engines[engine]));
      await page.route('https://routes.example/feed/**', route => route.fulfill(json({entries: [{id: 'a', text: '**bold**'}]})));
      await page.goto(origin);
      await page.waitForFunction(() => document.querySelector('[data-testid=reply] span[style*="700"]')?.textContent === 'bold');
      const {x, y} = await page.getByTestId('card').boundingBox();
      await page.mouse.move(x + 280, y + 20);
      await page.mouse.down();
      for (let i = 1; i < 20; i++) await page.mouse.move(x + 280 - i * 13, y + 20);
      await page.mouse.up();
      await texted(page, 'count', '10');
      assert.ok(!modules.includes(sites.press.regions.templates.solo));
      await page.getByTestId('next').click();
      await page.getByTestId('solo').waitFor();
      await texted(page, 'count', '11');
      await noViolations(page, 'after a gesture and a navigation');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  // `press` is a client shell, and `form` has documents and a field whose blur can edit the visit.
  for (const name of ['press', 'form']) {
    test(`${engine} a view that cannot be fetched leaves the page, and a missing file opens a document (${name})`, async () => {
      const browser = await suiteBrowser(engine, engines[engine]);
      await Promise.all(['next', 'plain'].flatMap(control => [false, true].map(async gone =>
        failedAsStated(await failedView(browser, name, control, gone), control, gone))));
      // The new document keeps the fragment that the action named.
      if (name === 'press') failedAsStated(await failedView(browser, name, 'part', true), 'part', true);
      failedAsStated(await failedView(browser, name, 'next', 'page'), 'next', 'page');
      for (const control of ['next', 'plain']) keptAct(await actedMeanwhile(browser, name, control));
    }, 60000);
  }

  for (const action of ['next', 'link', 'plain', 'form']) {
    test(`${engine} deferred route turn from ${action}`, async () => {
      const site = action === 'form' ? sites.form : sites.tools;
      const {out, regions} = site;
      const browser = await suiteBrowser(engine, engines[engine]);
      await withPublicationHost(out, async origin => {
        const {page, errors} = await openPage(browser);
        const held = Promise.withResolvers(), asked = Promise.withResolvers();
        await seedRuntime(page, site, source => source.replace(/function routeRestore\([^{]*\)\{/, '$&window.restored=true;'));
        await page.route('**' + regions.templates.solo, async route => {
          asked.resolve();
          await held.promise;
          await route.fallback();
        });
        await page.goto(origin);
        await page.waitForFunction(() => !!document.querySelector('[data-testid=link]').onclick);
        const edit = action === 'next' || action === 'form';
        const button = page.getByTestId(edit ? 'next' : action);
        if (action === 'link') {
          const modified = await button.evaluate(n => {
            let prevented;
            n.addEventListener('click', e => {
              prevented = e.defaultPrevented;
              e.preventDefault();
            }, {once: true});
            n.dispatchEvent(new MouseEvent('click', {ctrlKey: true, bubbles: true, cancelable: true}));
            return prevented;
          });
          assert.equal(modified, false);
        }
        await button.evaluate(n => n.addEventListener('click', e => { window.prevented = e.defaultPrevented; }));
        await button.click();
        await asked.promise;
        if (edit) {
          await page.getByTestId('edit').click();
          await texted(page, 'query', 'edit');
        }
        held.resolve();
        await page.waitForFunction(() => window.__exactLoaded.has('solo'));
        const state = await page.evaluate(() => [location.pathname, window.prevented, !!window.restored,
          document.querySelector('[data-testid=count]').textContent, !!document.querySelector('[data-testid=solo]')]);
        assert.deepEqual(state, ['/solo', action === 'link', false, action === 'plain' ? '0' : '1', true]);
        await page.goBack();
        await page.waitForURL(origin + (edit ? '?q=edit' : ''));
        assert.equal(await page.evaluate(() => window.restored), true);
        assert.deepEqual(errors, []);
        await page.close();
      });
    }, 30000);
  }

  test(`${engine} a restored stack loads the shared view beneath the opening route`, async () => {
    const {out, regions} = sites.tools;
    const group = regions.templates['$group:appraisal+research'];
    assert.ok(group);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(await suiteBrowser(engine, engines[engine]));
      await page.goto(origin);
      await page.waitForFunction(() => !!document.querySelector('[data-testid=research]').onclick);
      assert.ok(!modules.includes(group));
      await page.getByTestId('research').click();
      await texted(page, 'value', 'research');
      await page.getByTestId('next').click();
      await texted(page, 'solo', 'Solo');
      assert.equal(modules.filter(path => path === group).length, 1);
      modules.length = 0;
      await page.reload();
      await page.waitForFunction(() => !!document.querySelector('[data-testid=research]').onclick);
      assert.equal(modules.filter(path => path === group).length, 1);
      await page.goBack();
      await texted(page, 'value', 'research');
      await noViolations(page, 'shared view');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 30000);

  test(`${engine} unchanged viewport results skip a second walk at activation`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(sites.searchWhole.out, async origin => {
      const {page, errors} = await openPage(browser);
      await page.addInitScript(() => {
        const children = Object.getOwnPropertyDescriptor(Element.prototype, 'children').get;
        window.walks = 0;
        Object.defineProperty(Element.prototype, 'children', {get() {
          if (this.dataset.testid === 'result') walks++;
          return children.call(this);
        }});
      });
      await page.goto(origin);
      await texted(page, 'width', String(page.viewportSize().width));
      assert.equal(await page.title(), 'Search rows');
      assert.equal(await page.locator('template[data-head]').count(), 1);
      const target = await page.getByTestId('pick').getAttribute('aria-controls');
      assert.ok(target);
      assert.equal(await page.getByTestId('log').getAttribute('id'), target);
      assert.equal(await page.getByTestId('result').count(), 64);
      assert.equal(await page.evaluate(() => walks), 0);
      await page.getByTestId('search').fill('row');
      await page.getByTestId('pick').click();
      await texted(page, 'log', 'row/');
      await page.goto(origin);
      await texted(page, 'log', 'row/');
      assert.ok(await page.evaluate(() => walks > 0));
      assert.deepEqual(errors, []);
      await page.close();
    });
  });
  test(`${engine} split viewport boot keeps edits and clicks in order across tasks`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(sites.search.out, async origin => {
      const context = await browser.newContext();
      const {page, errors} = await openPage(context);
      await page.setViewportSize({width: 390, height: 844});
      await page.addInitScript(() => {
        window.priorities = [];
        window.saved = new Promise(resolve => addEventListener('storage', () => resolve(), {once: true}));
        Object.defineProperty(window, 'scheduler', {value:{postTask(run, {priority}) {
          priorities.push(priority);
          return new Promise(resolve => { window.resume = () => { delete window.resume; resolve(run()); }; });
        }}});
      });
      await page.goto(origin, {waitUntil:'domcontentloaded'});
      for (const draft of ['a', 'ab']) {
        await page.waitForFunction(() => window.resume || document.querySelector('input')?._control);
        assert.equal(await page.evaluate(() => typeof window.resume), 'function');
        await page.getByTestId('search').fill(draft);
        await page.getByTestId('pick').click();
        if (draft === 'ab') {
          await page.getByTestId('search').fill('abc');
          const peer = await context.newPage();
          await peer.goto(origin);
          await peer.waitForFunction(() => document.querySelector('input')?._control);
          await peer.getByTestId('search').fill('peer');
          await peer.getByTestId('pick').click();
          await peer.close();
          await page.evaluate(() => window.saved);
          assert.equal(await page.getByTestId('log').textContent(), '');
          await page.setViewportSize({width: 640, height: 844});
          await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
          assert.equal(await page.getByTestId('width').textContent(), '390');
        }
        await page.evaluate(() => window.resume());
      }
      await texted(page, 'log', 'peer/a/ab/');
      assert.equal(await page.getByTestId('accepted').textContent(), 'abc');
      assert.equal(await page.getByTestId('search').inputValue(), 'abc');
      assert.equal(await page.getByTestId('width').textContent(), '640');
      assert.equal(await page.title(), 'Search rows');
      assert.deepEqual(await page.evaluate(() => priorities), ['background', 'background']);
      assert.deepEqual(errors, []);
      await noViolations(page, 'viewport boot');
      await context.close();
    });
  });
  test(`${engine} split viewport boot uses message tasks without a scheduler`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(sites.search.out, async origin => {
      const {page, errors} = await openPage(browser);
      await page.setViewportSize({width: 390, height: 844});
      await page.addInitScript(() => {
        Object.defineProperty(window, 'scheduler', {value: undefined});
        window.channels = 0;
        window.MessageChannel = class extends MessageChannel {
          constructor() { super(); channels++; }
        };
      });
      await page.goto(origin);
      await page.waitForFunction(() => document.querySelector('input')?._control);
      assert.equal(await page.evaluate(() => channels), 2);
      await page.getByTestId('search').fill('find');
      await page.getByTestId('pick').click();
      await texted(page, 'log', 'find/');
      await page.setViewportSize({width: 640, height: 844});
      await page.goto(origin);
      await texted(page, 'width', '640');
      assert.equal(await page.evaluate(() => channels), 0);
      assert.deepEqual(errors, []);
      await page.close();
    });
  });
  test(`${engine} split notes fetches a route's module when it first shows the route`, async () => {
    const {out, regions} = sites.notes;
    const {continuation: runtime, templates} = regions;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(browser);
      const saves = [];
      await serveNotes(page, saves);
      const response = await page.goto(origin);
      assert.equal(response.headers()['content-security-policy'], regions.policies['index.html']);
      for (const refused of ["'unsafe-eval'", "'unsafe-inline'", 'blob:']) assert.ok(!regions.policies['index.html'].includes(refused));
      await page.getByTestId('row-1').waitFor();
      assert.deepEqual(sorted(modules), sorted([runtime, templates.notes]), 'a cold load fetches the runtime and the list route');
      await page.getByTestId('row-1').click();
      await page.waitForURL(`${origin}notes/1`);
      await titled(page, 'Groceries');
      assert.deepEqual(modules.slice(2), [templates.note], 'the first detail fetches the detail route once');
      const opened = modules.length;
      await page.goBack();
      await page.waitForURL(origin);
      await page.getByTestId('row-2').click();
      await page.waitForURL(`${origin}notes/2`);
      await titled(page, 'Ideas');
      await page.goBack();
      await page.waitForURL(origin);
      await page.getByTestId('row-1').click();
      await titled(page, 'Groceries');
      await page.goBack();
      await page.goForward();
      await page.waitForURL(`${origin}notes/1`);
      await page.goBack();
      await page.getByTestId('row-2').click();
      await titled(page, 'Ideas');
      await page.getByTestId('title').fill('Ideas, kept');
      const saved = page.waitForResponse(r => r.request().method() === 'PATCH' && r.url().endsWith('/notes/2'));
      await page.getByTestId('save').click();
      assert.ok((await saved).ok());
      await titled(page, 'Ideas, kept');
      assert.deepEqual(saves.map(s => s.title), ['Ideas, kept']);
      assert.equal(modules.length, opened, 'later visits fetch nothing: ' + modules.join(' '));
      await noViolations(page, 'before the reload');
      await page.reload();
      await titled(page, 'Ideas, kept');
      assert.deepEqual(sorted(modules.slice(opened)), sorted([runtime, templates.note, templates.notes]), 'the reload opens the detail and the list under it');
      await noViolations(page, 'after the reload');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 120000);

  test(`${engine} held and live presses preserve click counts and each held checkbox click toggles once`, async () => {
    await clickCounts(await suiteBrowser(engine, engines[engine]));
  }, 120000);

  // Activation mounts the badge and the first press changes both image types.
  // The checkbox in the card and the button inside the drawing keep their own presses.
  test(`${engine} a press held on an icon or in a card reaches its own control and lets the next presses through`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(sites.icons.out, async origin => {
      const {page, errors} = await openPage(browser);
      const held = Promise.withResolvers();
      try {
        await page.route('**/photo.svg', route => route.fulfill({path: join(import.meta.dir, 'icon-routes/assets/icons/plus.svg')}));
        await page.route('**/regions/**', async route => { await held.promise; await route.fallback(); });
        await page.goto(origin, {waitUntil:'domcontentloaded'});
        const icon = id => page.getByTestId(id).locator('svg,img').click();
        for (const id of ['photo', 'photo', 'symbol', 'symbol', 'add', 'add']) await icon(id);
        for (const id of ['star', 'note', 'own', 'inner']) await page.getByTestId(id).click();
        await icon('card');
        await icon('later');
        await page.getByTestId('later').evaluate(button => button.inert = true);
        await icon('disabled');
        await page.getByTestId('disabled').evaluate(button => button.disabled = true);
        await icon('badge');
        for (const id of ['plain', 'swap', 'swap', 'extra', 'more']) await page.getByTestId(id).click();
        const presses = page.getByTestId('presses');
        assert.equal(await presses.textContent(), '', 'the presses wait for the modules');
        held.resolve();
        await page.waitForFunction(() => typeof document.querySelector('[data-testid=plain]').onclick === 'function');
        assert.equal(await presses.textContent(), 'ffyyaasnoicbpww', 'only inert, disabled and removed buttons lose their held presses');
        assert.deepEqual(errors, []);
      } finally {
        held.resolve();
        await page.close();
      }
    });
  }, 120000);

  test(`${engine} the browser sends a form of another script while the modules load`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    const get = {press: 'Send', method: 'GET',
      markup: '<form method="get"><button name="order" value="one">Send</button></form>'};
    await withPublicationHost(sites.icons.out, async origin => {
      const {page} = await openPage(browser);
      let sending = false;
      try {
        // An empty answer ends the navigation of a form, which would otherwise cancel the next page.
        await page.route(() => sending, route => {
          const request = route.request();
          return request.isNavigationRequest() ? route.fulfill({status: 204}) : route.fallback();
        });
        await page.route('**/regions/**', () => {});
        for (const {press, markup, method = 'POST'} of [...foreignForms, get]) {
          sending = false;
          await page.goto(origin, {waitUntil: 'domcontentloaded'});
          sending = true;
          await page.evaluate(markup => document.body.insertAdjacentHTML('afterbegin', markup), markup);
          const sent = page.waitForRequest(request => request.isNavigationRequest(), {timeout: 4000})
            .catch(() => assert.fail(`not sent: ${markup}`));
          await page.getByText(press, {exact: press === 'Send'}).click({position: {x: 2, y: 2}, noWaitAfter: true});
          const request = await sent;
          await request.response();
          assert.equal(request.method(), method, markup);
          assert.equal(request.postData() ?? new URL(request.url()).search.slice(1), 'order=one', markup);
        }
      } finally {
        await page.close();
      }
    });
  }, 120000);

  test(`${engine} text typed while the modules load is kept`, async () => {
    typedKept(await typedEarly(await suiteBrowser(engine, engines[engine])));
  }, 120000);

  test(`${engine} a press held while the modules load sends what its fields held then`, async () => {
    savedInOrder(await savedBetween(await suiteBrowser(engine, engines[engine])));
  }, 120000);

  test(`${engine} a press held while the modules load keeps what it wrote into its field`, async () => {
    stayedCleared(await clearedEarly(await suiteBrowser(engine, engines[engine])));
  }, 120000);

  test(`${engine} a press held after a clearing press leaves the cleared field empty`, async () => {
    stayedCleared(await clearedEarly(await suiteBrowser(engine, engines[engine]), undefined, true));
  }, 120000);

  test(`${engine} a replace that starts a visit supersedes a pending navigation`, async () => {
    stayedReplaced(await replacedWhileOpening(await suiteBrowser(engine, engines[engine])));
  }, 120000);

  test(`${engine} a stack view behind the written notfound draws both item branches from the item module`, async () => {
    const {out, regions} = sites.stack;
    const {continuation: runtime, templates} = regions;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(browser);
      await serveItems(page);
      await page.goto(origin);
      await texted(page, 'heading', 'Home');
      assert.deepEqual(sorted(modules), sorted([runtime, templates.home]), 'a cold home fetches no other route');
      assert.equal(await page.getByTestId('item-first').count(), 0);
      await page.getByTestId('open-item').click();
      await page.waitForURL(`${origin}items/a`);
      await texted(page, 'item-first', 'First stack item view');
      await texted(page, 'item-second-id', 'Second stack view of a');
      await page.waitForFunction(() => [...document.querySelectorAll('[data-testid=heading]')].some(n => n.textContent === 'Item a'));
      assert.deepEqual(modules.filter(path => path === templates.item), [templates.item], 'the item module is fetched once');
      await noViolations(page, 'the stack journey');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 120000);

  test(`${engine} a Back supersedes a navigation waiting for its route's module`, async () => {
    stayedBack(await backWhileOpening(await suiteBrowser(engine, engines[engine])));
  }, 120000);

  // LLP 1172.007.001: a read leaves with the script of its view, and one wait owns it.
  test(`${engine} a view's reads leave with its script and are taken once`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    const opened = {early: ['GET /items/1'], before: [], late: ['POST /visits/1'], shown: 'Old items 1', url: 'items/1', errors: []};
    assert.deepEqual(await readsWhileOpening(browser), opened);
    assert.deepEqual(await readsWhileOpening(browser, {fail: true}), {...opened, shown: 'Failed'});
  }, 120000);

  test(`${engine} a read whose turn went elsewhere is dropped`, async () => {
    const act = async page => {
      const dropped = page.waitForEvent('requestfailed');
      await page.getByTestId('open-2').click();
      await dropped;
    };
    const browser = await suiteBrowser(engine, engines[engine]);
    let gone;
    await readsWhileOpening(browser, {act: async (...at) => { gone = await wentAway(...at); }, hang: '1'});
    assert.deepEqual(gone, ['GET /items/1']);
    assert.deepEqual(await readsWhileOpening(browser, {act, hang: '1'}), {early: ['GET /items/1'], before: ['GET /items/1'], late: ['POST /visits/2'],
      shown: 'Old items 2', url: 'items/2', errors: []});
  }, 120000);

  test(`${engine} a write or a changed argument during the wait reads again`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    const save = async page => {
      await page.getByTestId('save').click();
      await texted(page, 'saved', 'New names 1');
    };
    // Request interception turns the browser's cache off, so read the mode that each fetch asks for.
    const modes = [];
    const seed = async page => {
      await page.exposeFunction('fetched', (url, cache) => url.endsWith('/items/1') && modes.push(cache));
      await page.addInitScript(() => {
        const send = window.fetch;
        window.fetch = (url, options) => { window.fetched(String(url), options?.cache); return send(url, options); };
      });
    };
    const {late, shown} = await readsWhileOpening(browser, {act: save, seed});
    assert.deepEqual([sorted(late), shown], [['GET /items/1', 'POST /visits/1'], 'New items 1']);
    assert.deepEqual(modes, ['default', 'reload']);
    const again = await readsWhileOpening(browser, {act: page => page.getByTestId('again').click()});
    assert.deepEqual(sorted(again.late), ['GET /items/1', 'POST /visits/1']);
  }, 120000);

  test(`${engine} a tampered module never runs`, async () => {
    const {out, regions} = sites.notes;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      for (const module of [regions.templates.notes, regions.continuation]) {
        const bytes = readFileSync(join(out, module.slice(1)), 'utf8');
        const {page} = await openPage(browser);
        await serveNotes(page);
        await page.route(`**${module}`, route => route.fulfill({body: 'window.tampered=1;' + bytes, contentType: 'text/javascript'}));
        await page.goto(origin);
        await page.waitForFunction(() => document.readyState === 'complete');
        await page.waitForTimeout(500);
        assert.equal(await page.evaluate(() => window.tampered), undefined, module);
        assert.equal(await page.getByTestId('row-1').count(), 0, 'the list stays unrendered without activation');
        await page.close();
      }
    });
  }, 120000);

  test(`${engine} a press held for a failed fetch is refused and the next press lands once`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    for (const module of [sites.read.regions.templates.item, sites.read.regions.continuation])
      landedOnce(await heldPress(browser, module));
  }, 120000);

  for (const act of ['wait', 'type', 'online'])
    test(`${engine} a failed fetch is tried again and keeps the typed text (${act})`, async () => {
      const browser = await suiteBrowser(engine, engines[engine]);
      for (const module of [sites.notes.regions.templates.note, sites.notes.regions.continuation])
        adoptedAgain(await fetchedAgain(browser, module, act));
    }, 120000);

  test(`${engine} an app that only reads data splits and navigates`, async () => {
    const {out, regions} = sites.read;
    const {continuation: runtime, templates} = regions;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(browser);
      await serveItems(page);
      await page.goto(origin);
      await page.getByTestId('destination').fill('/items/a');
      await page.getByTestId('push').click();
      await page.waitForURL(`${origin}items/a`);
      await texted(page, 'heading', 'Item a');
      await texted(page, 'item-first', 'First item view');
      await texted(page, 'item-second-id', 'Second view of a');
      assert.deepEqual(sorted(modules), sorted([runtime, templates.home, templates.item]), 'the item route is fetched when first shown');
      await page.getByTestId('increment').click();
      await texted(page, 'count', '1');
      await page.goBack();
      await page.waitForURL(origin);
      await page.getByTestId('destination').fill('/items/b');
      await page.getByTestId('push').click();
      await texted(page, 'heading', 'Item b');
      assert.equal(modules.length, 3, 'a second item fetches nothing: ' + modules.join(' '));
      await noViolations(page, 'the read-only journey');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 120000);

  test(`${engine} a home branch on a query that names a route draws on a cold entry`, async () => {
    const {out, regions} = sites.read;
    const browser = await suiteBrowser(engine, engines[engine]);
    await withPublicationHost(out, async origin => {
      const {page, errors, modules} = await openPage(browser);
      await serveItems(page);
      await page.goto(`${origin}?q=about`);
      await texted(page, 'query-about-title', 'Asked about: the query names a route');
      await texted(page, 'query', 'about');
      assert.deepEqual(sorted(modules), sorted([regions.continuation, regions.templates.home]), 'a cold entry fetches no other route');
      await noViolations(page, 'the cold query entry');
      assert.deepEqual(errors, []);
      await page.close();
    });
  }, 120000);

  test(`${engine} a cold entry reads its query as the monolithic publication does`, async () => {
    const browser = await suiteBrowser(engine, engines[engine]);
    const read = async site => {
      const readings = [];
      await withPublicationHost(sites[site].out, async origin => {
        for (const entry of ['?q=hi', '?q=a=b', '?utm=%ZZ']) {
          const {page, errors} = await openPage(browser);
          await serveItems(page);
          await page.goto(origin + entry);
          await page.getByTestId('destination').fill('/about');
          await page.getByTestId('push').click();
          await page.waitForURL(`${origin}about`);
          await texted(page, 'url', '/about');
          await page.goBack();
          await page.waitForURL(url => url.pathname !== '/about');
          await page.waitForFunction(() => document.querySelector('[data-testid=url]').textContent !== '/about');
          const text = id => page.getByTestId(id).textContent();
          readings.push({entry, url: await text('url'), query: await text('query'), sort: await text('sort'), back: page.url().slice(origin.length), errors});
          await page.close();
        }
      });
      return readings;
    };
    const split = await read('routes');
    assert.deepEqual(split, await read('routesWhole'));
    assert.equal(split[0].query, 'hi', 'the query is rendered');
  }, 120000);
}

// The manifest as the law reads it: padded to `units` with units no route names, ahead of the
// routes', and counting each lookup, membership test and enumeration of a key.
function countManifest() {
  self.manifestWork = 0;
  self.regionManifest = (paths, units) => {
    const padded = {};
    for (let unit = Object.keys(paths).length; unit < units; unit++) padded['unit' + unit] = 'regions/unit' + unit + '.js';
    Object.assign(padded, paths);
    const counted = trap => (...args) => { self.manifestWork++; return Reflect[trap](...args); };
    return new Proxy(padded, {get: counted('get'), has: counted('has'), ownKeys: counted('ownKeys'),
      getOwnPropertyDescriptor: counted('getOwnPropertyDescriptor')});
  };
}

// The runtime with its manifest read through the counter, then `seed` applied.
function counting(units, seed = text => text) {
  return text => {
    const head = 'const regionPaths=', end = text.indexOf('}') + 1;
    assert.ok(text.startsWith(head) && text[end] === ';', 'the runtime opens with its manifest');
    return seed(`${head}self.regionManifest(${text.slice(head.length, end)},${units})${text.slice(end)}`);
  };
}

// Each need of a cold load and a walk, with the manifest work and the fetches it made: the cold
// load names the list route over its edge to the runtime and fetches both; the first detail
// names its route and fetches it; a second detail names a present route.
async function lawReadings(browser, units, seed) {
  const site = sites.notes;
  const readings = [];
  await withPublicationHost(site.out, async origin => {
    const {page, modules, errors} = await openPage(browser);
    await serveNotes(page);
    await seedRuntime(page, site, counting(units, seed));
    await page.addInitScript(countManifest);
    const sample = async (need, r, e, m) => {
      const [work, fetched] = [await page.evaluate(() => self.manifestWork), modules.splice(0)];
      await page.evaluate(() => { self.manifestWork = 0; });
      readings.push({need, r, e, m, work, fetched});
    };
    await page.goto(origin);
    await page.getByTestId('row-1').waitFor();
    await sample('cold load', 1, 1, 2);
    await page.getByTestId('row-1').click();
    await titled(page, 'Groceries');
    await sample('first detail', 1, 0, 1);
    await page.goBack();
    await page.getByTestId('row-2').click();
    await titled(page, 'Ideas');
    await sample('second detail', 1, 0, 0);
    assert.deepEqual(errors, [], `${units} units: the page raised nothing`);
    await page.close();
  });
  return readings;
}

function law(readings, units) {
  for (const {need, r, e, m, work, fetched} of readings) {
    assert.equal(new Set(fetched).size, fetched.length, `${units} units, ${need}: one fetch per absent group (${fetched.join(' ')})`);
    assert.equal(fetched.length, m, `${units} units, ${need}: fetches ${fetched.join(' ')}`);
    const bound = m ? 2 * r + e + 2 * m : 2 * r;
    assert.ok(work <= bound, `${units} units, ${need}: the loader's manifest work ${work} exceeds ${m ? '2r + e + 2m' : '2r'} = ${bound}`);
  }
}

async function lawAtThreeSizes(seed) {
  const browser = await suiteBrowser('chromium', engines.chromium);
  const readings = {};
  for (const units of [8, 64, 512]) {
    readings[units] = await lawReadings(browser, units, seed);
    law(readings[units], units);
  }
  const work = units => readings[units].map(reading => reading.work);
  assert.deepEqual(work(512), work(8), 'the loader does the same manifest work at 8 and 512 units');
  assert.deepEqual(work(64), work(8), 'the loader does the same manifest work at 8 and 64 units');
  console.info('DATA_SPLIT_LOADER_LAW', JSON.stringify(readings));
}

const anchor = 'import(regionPaths[name])';
const once = text => { assert.equal(text.split(anchor).length, 2, 'the seed has exactly one anchor'); return text; };
test('the data split loader keeps the law at 8, 64 and 512 units', () => lawAtThreeSizes(), 180000);
test('the law refuses a loader that fetches a route module twice', () =>
  assert.rejects(() => lawAtThreeSizes(text => once(text).replace(anchor,
    "import(regionPaths[name]).then(m=>import(regionPaths[name]+'?again').then(()=>m))")), /one fetch per absent group/), 180000);
test('the law refuses a loader that scans its manifest', () =>
  assert.rejects(() => lawAtThreeSizes(text => once(text).replace(anchor,
    'import((()=>{for(const key in regionPaths)if(key===name)return regionPaths[key]})())')),
  /exceeds|the same manifest work/), 180000);

// The typing and held-press checks refuse pages that lose what they claim is kept.
// A seeded page ran, raised nothing, and lost the typed text from the field and the save.
const lostTyped = reading => {
  assert.deepEqual(reading.errors, [], 'the seeded page raised nothing');
  assert.equal(reading.seeded, true, 'the seed ran');
  assert.notEqual(reading.value, 'Typed early', 'the field lost the typed text');
  assert.ok(!reading.saved.includes('Typed early'), 'the save lost the typed text: ' + reading.saved);
  assert.throws(() => typedKept(reading));
};
test('the typing check refuses a boot that refuses typed text', async () => {
  lostTyped(await typedEarly(await suiteBrowser('chromium', engines.chromium), page => seedDocument(page, html =>
    replaceOnce(html, 'd.held=[];r.addEventListener', "d.held=[];self.regionSeeded=1;r.addEventListener('beforeinput',e=>e.preventDefault(),true);r.addEventListener"))));
}, 120000);
test('the typing check refuses an activation that cannot adopt the typed field', async () => {
  lostTyped(await typedEarly(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.notes, text =>
    replaceOnce(text, 'r.exactLaunchScript?.remove();',
      "r.exactLaunchScript?.remove();self.regionSeeded=1;r.querySelector('[data-testid=title]').remove();"))));
}, 120000);
test('click counts expose a replay that synthesizes a plain click', async () => {
  await clickCounts(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.read, text =>
    replaceOnce(text, "n.dispatchEvent(new MouseEvent('click',e))", "n.click()")));
}, 120000);
test('the order check refuses a runtime that delivers held presses after every edit', async () => {
  const reading = await savedBetween(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.notes, text =>
    replaceOnce(text, '{put(values,last);', '{')));
  assert.throws(() => savedInOrder(reading));
}, 120000);
test('the clearing check refuses a runtime that writes back every field after the presses', async () => {
  const reading = await clearedEarly(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.read, text =>
    replaceOnce(text, 'if(last)put(now,last);', 'put(now);')));
  assert.deepEqual(reading.errors, []);
  assert.equal(reading.value, 'A', 'the seed wrote the typed text back');
  assert.throws(() => stayedCleared(reading));
}, 120000);
test('the clearing check refuses a runtime that gives a later press every field its press held', async () => {
  const reading = await clearedEarly(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.read, text =>
    replaceOnce(text, 'put(values,last);', 'put(values);')), true);
  assert.deepEqual(reading.errors, []);
  assert.equal(reading.value, 'A', 'the seed wrote the typed text back');
  assert.throws(() => stayedCleared(reading));
}, 120000);
test('the replace check refuses a runtime that counts no visit for a loaded navigation', async () => {
  const reading = await replacedWhileOpening(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.read, text =>
    replaceOnce(text, 'if(routeTop()[0]!==o[0])regionVisit++;', '')));
  assert.deepEqual(reading.errors, []);
  assert.throws(() => stayedReplaced(reading));
}, 120000);
// Each seed breaks one rule of LLP 1172.007.001.
for (const [rule, anchor, by, act, hang] of [
  ['D1, reads that wait for the script', '&&!e.capability&&', '&&false&&'],
  ['D2, arguments a request does not carry', 'r?.identity??r?.signature,', '', page => page.getByTestId('again').click()],
  ['D3, a held read that outlives its visit', 'if(turn.reads?.visit!==regionVisit)turn.reads?.drop();', '', wentAway, '1'],
  ['D5, a reply older than a write', 'sent!==', 'null===', async page => {
    await page.getByTestId('save').click();
    await texted(page, 'saved', 'New names 1');
  }],
]) test(`the early-read checks refuse a runtime without ${rule}`, async () => {
  const seed = page => seedRuntime(page, sites.opening, text => replaceOnce(text, anchor, by));
  let gone;
  const {early, late, shown} = await readsWhileOpening(await suiteBrowser('chromium', engines.chromium),
    {act: async (...at) => { gone = await act?.(...at); }, hang, seed});
  const kept = {D1: early, D2: late.includes('GET /items/1'), D3: gone, D5: shown}[rule.slice(0, 2)];
  assert.deepEqual(kept, {D1: [], D2: false, D3: [], D5: 'Old items 1'}[rule.slice(0, 2)]);
}, 120000);
test('the Back check refuses a runtime that runs a superseded navigation', async () => {
  const reading = await backWhileOpening(await suiteBrowser('chromium', engines.chromium), page => seedRuntime(page, sites.read, text =>
    replaceOnce(text, 'if(t!==regionVisit||tr===true&&u!==location.href)return;', '')));
  assert.throws(() => stayedBack(reading));
}, 120000);
test('the held-press check refuses a boot that keeps the presses of a failed fetch', async () => {
  const {regions} = sites.read;
  const reading = await heldPress(await suiteBrowser('chromium', engines.chromium), regions.templates.item, page => seedDocument(page, html =>
    replaceOnce(html, 'd.held=[];console.error(e)', 'console.error(e)')));
  assert.throws(() => landedOnce(reading));
}, 120000);
test('the retry check refuses a boot that waits for a press', async () => {
  const reading = await fetchedAgain(await suiteBrowser('chromium', engines.chromium), sites.notes.regions.templates.note, 'type',
    page => seedDocument(page, html => replaceOnce(html, 'addEventListener(n,go,{once:1})', '0')));
  assert.equal(reading.activated, false);
  assert.throws(() => adoptedAgain(reading));
}, 120000);
test('the late-press check refuses a runtime that replays every held press', async () => {
  const reading = await heldCopy(await suiteBrowser('chromium', engines.chromium), false, page => seedRuntime(page, sites.press, text =>
    replaceOnce(text, '&&!late(n)', '')));
  assert.throws(() => droppedHeld(reading));
}, 120000);
test('the failed-view check refuses a runtime that only reports the failure', async () => {
  const browser = await suiteBrowser('chromium', engines.chromium);
  for (const gone of [false, true]) {
    const reading = await failedView(browser, 'press', 'plain', gone, page => seedRuntime(page, sites.press, text =>
      replaceOnce(text, "fetch('/'+error.path", "return;fetch('/'+error.path")));
    assert.throws(() => failedAsStated(reading, 'plain', gone));
  }
}, 120000);
test('the inner-press check refuses a runtime that asks only for onclick', async () => {
  const browser = await suiteBrowser('chromium', engines.chromium);
  for (const control of ['over', 'inner']) {
    const reading = await heldInside(browser, control, page => seedRuntime(page, sites.press, text =>
      text.replace(/\|\|form\|\|at\(e,'[\d|]+'\)/, '||form')));
    assert.throws(() => ranInside(reading), control);
  }
}, 120000);
test('the failed-view check refuses a runtime that forgets what the person did meanwhile', async () => {
  const browser = await suiteBrowser('chromium', engines.chromium);
  for (const name of ['press', 'form']) {
    const reading = await actedMeanwhile(browser, name, 'next', page => seedRuntime(page, sites[name], text =>
      replaceOnce(text, 'if(turns!==regionTurns)gone=false;', '')));
    assert.throws(() => keptAct(reading), name);
  }
}, 120000);
