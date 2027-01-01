// `exact dev` splits the views of a client shell as a release does (LLP 1243.001 D6). The first
// page leaves out the views that have files of their own. A save that changes only views that the
// open page has not asked for leaves the page as it is, with its state, and the next visit draws
// the saved view. A save that changes anything that the page runs reloads it, so a page never mixes
// two builds.
import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {spawn} from 'node:child_process';
import {cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const exact = webPublisher(process.env.EXACT_BIN);
const panels = [1, 2, 3];

// Pages that each count their own filtered rows, and a page with a page of its own inside.
function source(pages) {
  const names = Array.from({length: pages}, (_, i) => i + 1);
  const counts = names.flatMap(page => panels.map(panel => {
    const id = `r${page}p${panel}`;
    return `  state items_${id} = [2, 5, 9]
  derive count_${id} = items_${id}.filter(e => e >= min).length
`;
  }));
  const views = names.map(page => `      if page == "page${page}":
        column:
${panels.map(panel => `          text \`Page ${page} panel ${panel}: \${count_r${page}p${panel}} matching\`
          row padding=${panel}:
            text "Detail ${page}.${panel}" testId="detail-${page}-${panel}" color="#336699"
`).join('')}`);
  return `routes nav:
  home "/" render=client
  first "/nested/first" render=client
  second "/nested/second" render=client
${names.map(page => `  page${page} "/page${page}" render=client\n`).join('')}
component App:
  state min = 0
  derive page = top(nav).name
${counts.join('')}  action more:
    min = min + 3
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      button \`Min \${min}\` press=more
      button "Home" press=visit("/")
      button "First" press=visit("/nested/first")
      button "Second" press=visit("/nested/second")
${names.slice(0, 7).map(page => `      button "Page ${page}" press=visit("/page${page}")\n`).join('')}      if page == "home":
        text "Welcome"
      if page == "first" || page == "second":
        column:
${panels.map(panel => `          text \`Around ${panel} \${min}\` padding=${panel}\n`).join('')}          if page == "first":
            column:
${panels.map(panel => `              text \`First ${panel} \${min}\` padding=${panel}\n              row:\n                text "First detail ${panel}"\n`).join('')}          if page == "second":
            column:
${panels.map(panel => `              text \`Second ${panel} \${min}\` padding=${panel}\n              row:\n                text "Second detail ${panel}"\n`).join('')}${views.join('')}`;
}

const swap = (text, from, to) => {
  assert.equal(text.split(from).length, 2, from);
  return text.replace(from, () => to);
};
const servers = new Map();
let work;

// A shell also publishes the nested page as a document in its own folder.
async function serve(pages, initial = source(pages), tables = {}, routes = {
  web_routes: {client_shell: true},
  web_entries: ['/nested/first'],
}) {
  const app = join(work, `app-${pages}`);
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    app: {id: 'test.dev.views', name: 'Views'}, ...routes,
  }));
  writeFileSync(join(app, 'app.contract'), initial);
  for (const [tag, table] of Object.entries(tables)) {
    mkdirSync(join(app, 'strings'), {recursive: true});
    writeFileSync(join(app, 'strings', tag + '.json'), JSON.stringify(table));
  }
  return start(app);
}

async function start(app) {
  const file = join(app, 'app.contract');
  let saved = readFileSync(file, 'utf8');
  const dev = spawn(exact, ['dev', 'web', '--port', '0', '--no-interactive'], {cwd: app, stdio: ['ignore', 'pipe', 'pipe']});
  let log = '';
  const origin = await new Promise((done, failed) => {
    const read = chunk => {
      log += chunk;
      const url = log.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0];
      if (url) done(url);
    };
    dev.stdout.on('data', read);
    dev.stderr.on('data', read);
    dev.on('exit', () => failed(Error(log)));
  });
  const version = async () => (await fetch(origin + '/__exact_dev/version')).text();
  // Returns once the server has published the saved text.
  const save = async text => {
    if (text === saved) return;
    const before = await version();
    writeFileSync(file, saved = text);
    while (await version() === before) await Bun.sleep(10);
  };
  return {app, origin, save, stop: () => new Promise(done => { dev.on('exit', done); dev.kill('SIGTERM'); })};
}

beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'exact-dev-views-'));
  for (const pages of [7, 128]) servers.set(pages, await serve(pages));
}, 60_000);

afterAll(async () => {
  await Promise.all([...servers.values()].map(server => server.stop()));
  rmSync(work, {recursive: true, force: true});
});

// Opens `path` and runs `check` with the page, the files that it asked for and its page loads.
async function open(engine, {origin}, path, check, locale) {
  const browser = await suiteBrowser(engine);
  const context = await browser.newContext({locale});
  try {
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    const seen = {scripts: [], tables: [], loads: 0, errors: []};
    page.on('pageerror', error => seen.errors.push(error.message));
    page.on('request', request => {
      if (request.isNavigationRequest()) seen.loads++;
      const {pathname} = new URL(request.url());
      if (pathname.endsWith('.js')) seen.scripts.push(pathname);
      if (pathname.startsWith('/exact-texts/')) seen.tables.push(pathname);
    });
    await page.goto(origin + path);
    await check(page, seen);
    assert.deepEqual(seen.errors, []);
  } finally {
    await context.close();
  }
}

const press = (page, name) => page.getByRole('button', {name, exact: true}).click();
const shows = (page, text) => page.getByText(text, {exact: true}).waitFor();
const address = (page, view) => page.evaluate(name => document.body.exactViews.paths[name], view);
// The page has taken the view's new address.
const taken = (page, view, before) => page.waitForFunction(
  ([name, old]) => document.body.exactViews.paths[name] !== old, [view, before]);

const duplicate = '/?q=blue&q=red';
async function checkRefusal(page) {
  const message = page.getByText(/"reason":"Duplicate"/);
  await message.waitFor({state: 'attached'});
  assert.ok(await message.isVisible(), 'a duplicate parameter shows the refusal');
}

async function inspectCold(page, label) {
  await page.addInitScript(() => {
    globalThis.exactSessionCold = true;
    globalThis.reads = [];
    globalThis.fetch = url => {
      if (String(url).includes('/exact-texts/')) reads.push(url);
      return new Promise(() => {});
    };
  });
  await page.reload();
  assert.deepEqual(await page.evaluate(() => reads), []);
  assert.ok(await page.getByText(label, {exact: true}).isVisible());
}

for (const engine of ['chromium', 'firefox', 'webkit']) {
  for (const mode of ['inline', 'shared']) {
    test(`${engine} keeps the opening request while loading the base language (${mode})`, async () => {
      // A query needs a separate launch script. With ten documents the activation also has a retry.
      const shared = mode === 'shared';
      const routes = Array.from({length: shared ? 9 : 1}, (_, i) => `  page${i} "/page${i}" render=client`);
      const app = `routes nav:
  home "/" ?q: string = "" render=client
${routes.join('\n')}
type Reply = { value: string }
source item(id: string) -> Reply:
  url "https://requests.example/api/item/{id}"
component App:
  resource answer = item(${shared ? 'searchParam(top(nav), "q")' : '"blue"'}) as shape Reply else empty()
  view:
    main:
      text t("title")
      text answer.value
      link "Other" href="/page0"
`;
      const server = await serve(`request-${mode}-${engine}`, app, {en: {title: 'Item'}, de: {title: 'Artikel'}}, {});
      try {
        await open(engine, server, duplicate, async page => {
          await checkRefusal(page);
          const gate = Promise.withResolvers();
          await page.route('**/exact-texts/en.json', async route => {
            await gate.promise;
            await route.continue();
          });
          let requests = 0;
          await page.route('https://requests.example/api/item/blue', route => {
            requests++;
            return route.fulfill({json: {value: 'Ready'}, headers: {'Access-Control-Allow-Origin': '*'}});
          });
          const response = await page.goto(server.origin + '/?q=blue');
          gate.resolve();
          if (shared) assert.match(await response.text(), /data-exact-retry/);
          await shows(page, 'Ready');
          assert.equal(requests, 1);
          const work = await page.evaluate(() => document.body.routeRequestWork);
          assert.equal(work.promoted, 1);
          assert.equal(work.retired, 0);
        });
      } finally {
        await server.stop();
      }
    }, 60_000);
  }

  test(`${engine} shows published text without a table request during cold inspection`, async () => {
    const tables = {en: {title: 'Published'}, de: {title: 'Veröffentlicht'}};
    const inline = 'component App:\n  view:\n    text t("title")\n';
    const split = source(7).replace('text "Welcome"', 'text t("title")');
    for (const [name, app, options] of [['inline', inline, {}], ['split', split, undefined]]) {
      const server = await serve(`cold-${name}-${engine}`, app, tables, options);
      try {
        await open(engine, server, '/', async (page, seen) => {
          await shows(page, 'Published');
          assert.deepEqual(seen.tables, ['/exact-texts/en.json']);
          await inspectCold(page, 'Published');
        });
        await open(engine, server, '/', async (page, seen) => {
          await shows(page, 'Veröffentlicht');
          const german = '/exact-texts/de.json';
          assert.deepEqual(seen.tables, [german]);
          writeFileSync(join(server.app, 'strings/de.json'), JSON.stringify({title: 'Gespeichert'}));
          await shows(page, 'Gespeichert');
          assert.deepEqual(seen.tables, [german, german]);
          assert.equal(seen.loads, 1);
        }, 'de-DE');
      } finally {
        await server.stop();
      }
    }
  }, 60_000);

  test(`${engine} updates base texts in an open view without losing a draft`, async () => {
    const text = source(7)
      .replace('home "/"', 'home "/" ?q: string = ""')
      .replace('  state min', '  state draft = ""\n  action edit(s: string):\n    draft = s\n  state min')
      .replace('      button "Home"', '      input value=draft input=edit aria-label="Draft"\n      button "Home"')
      .replaceAll('        column:\n          text `Page', '        column:\n          text t("title", n=min)\n          text t("rows", n=min)\n          text `Page');
    const en = {title: 'Minimum {n}', rows: '.input {$n :number} .match $n one {{One row}} * {{{n} rows}}'};
    const server = await serve('texts-' + engine, text, {en, de: {title: 'Ab {n}'}});
    try {
      await open(engine, server, '/', async (page, seen) => {
        await press(page, 'Page 1');
        await shows(page, 'Minimum 0');
        await press(page, 'Min 0');
        await shows(page, '3 rows');
        const field = page.getByRole('textbox');
        await field.fill('keep me');
        const save = () => writeFileSync(join(server.app, 'strings/en.json'), JSON.stringify(en));
        const scripts = [...seen.scripts];
        const base = '/exact-texts/en.json';
        assert.deepEqual(seen.tables, [base]);
        en.title = 'Threshold {n}';
        save();
        await page.getByText(/^Threshold /).waitFor();
        assert.equal(seen.loads, 1);
        assert.equal(await field.inputValue(), 'keep me');
        await shows(page, 'Threshold 3');
        // German supplies the title and borrows the plural from English.
        await page.evaluate(() => {
          Object.defineProperty(navigator, 'languages', {value: ['de']});
          dispatchEvent(new Event('languagechange'));
        });
        await shows(page, 'Ab 3');
        // This base edit leaves the German file unchanged.
        await page.evaluate(() => {
          window.notice = new Promise(done => addEventListener('exact-texts', () => done(), {once: true}));
        });
        en.title = 'Limit {n}';
        save();
        await page.evaluate(() => window.notice);
        en.rows = en.rows.replace('rows', 'results');
        save();
        await shows(page, '3 results');
        assert.equal(await field.inputValue(), 'keep me');
        assert.deepEqual(seen.tables, [base, base, '/exact-texts/de.json', '/exact-texts/de.json']);
        assert.deepEqual(seen.scripts, scripts);
        await press(page, 'Page 2');
        await shows(page, 'Detail 2.1');
        await shows(page, 'Ab 3');
        await shows(page, '3 results');
        assert.equal(seen.loads, 1);
        await page.goto(server.origin + duplicate);
        await checkRefusal(page);
      });
    } finally {
      await server.stop();
    }
  }, 60_000);

  test(`${engine} updates a shared base label on a page without separate views`, async () => {
    const app = join(work, 'texts-' + engine);
    const example = join(import.meta.dir, '../../apps/web-fixture/texts');
    cpSync(example, app, {recursive: true, filter: file => !file.endsWith('/.exact')});
    const server = await start(app);
    try {
      await open(engine, server, '/', async (page, seen) => {
        await press(page, 'Add');
        await shows(page, '2 items');
        writeFileSync(join(app, 'strings/en.json'), JSON.stringify({count: '{n} results', add: 'Add'}));
        await shows(page, '2 results');
        assert.equal(seen.loads, 1);
        // A new visit must not flash the label from the last full build.
        const gate = Promise.withResolvers();
        await page.route('**/exact-texts/en.json', async route => {
          await gate.promise;
          await route.continue();
        });
        await page.reload({waitUntil: 'domcontentloaded'});
        assert.equal(await page.getByText('1 items').isVisible(), false);
        gate.resolve();
        await shows(page, '1 results');
      });
    } finally {
      await server.stop();
    }
  }, 60_000);

  test(`${engine} keeps a page without separate views when a provided binding moves to another file`, async () => {
    const app = join(work, 'provide-' + engine);
    mkdirSync(app);
    const members = `members App:
  state count = 0
  action add:
    count = count + 1
  provide:
    add
`;
    const text = `component App:
  members "./counter.contract"
  view:
    Counter()

component Counter:
  inject:
    count: number
    add: action
  view:
    button \`Count \${count}\` press=add testId="count"
`;
    writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.dev.provide', name: 'Provide'}}));
    writeFileSync(join(app, 'app.contract'), text);
    writeFileSync(join(app, 'counter.contract'), members + '    count\n');
    writeFileSync(join(app, 'bare.contract'), members);
    // One save moves the binding: the root names the file without it and provides it itself.
    const moved = swap(text, '"./counter.contract"\n', '"./bare.contract"\n  provide:\n    count\n');
    const server = await start(app);
    try {
      await open(engine, server, '/', async (page, seen) => {
        const position = () => page.evaluate(() => document.body.sessionHost.inspect('count').site.source.start);
        await press(page, 'Count 0');
        await shows(page, 'Count 1');
        assert.equal(await position(), text.indexOf('button'));
        const before = await address(page, '$sites');
        await server.save(moved);
        await taken(page, '$sites', before);
        assert.equal(await position(), moved.indexOf('button'));
        await press(page, 'Count 1');
        await shows(page, 'Count 2');
        assert.equal(seen.loads, 1);
        await server.save(swap(moved, '    count\n  view', '    count = count + 3\n  view'));
        await shows(page, 'Count 3');
        assert.equal(seen.loads, 2);
      });
    } finally {
      await server.stop();
    }
  }, 60_000);

  for (const pages of [7, 128]) {
    test(`${engine} keeps the open page of ${pages} when another view is saved`, async () => {
      const server = servers.get(pages);
      const text = source(pages);
      await server.save(text);
      await open(engine, server, '/', async (page, seen) => {
        await shows(page, 'Welcome');
        const files = await Promise.all(seen.scripts.map(async path => (await fetch(server.origin + path)).text()));
        const first = (await (await fetch(server.origin)).text()) + files.join('');
        assert.ok(first.includes('Welcome'));
        for (const other of ['Detail 1.1', 'Detail 3.1', 'First detail', 'Second detail']) {
          assert.ok(!first.includes(other), `the first page brings ${other}`);
        }
        await press(page, 'Min 0');
        await shows(page, 'Min 3');
        await press(page, 'Page 1');
        await shows(page, 'Page 1 panel 1: 2 matching');

        // Text, one more element and a style, each on top of the last.
        const asked = seen.scripts.length;
        const last = `Page ${pages} panel 1: \${`;
        let edited = text;
        for (const [from, to] of [
          [last, `Page ${pages} saved: \${`],
          [`          text \`Page ${pages} panel 2:`, `          text "One more"\n          text \`Page ${pages} panel 2:`],
          [`testId="detail-${pages}-3" color="#336699"`, `testId="detail-${pages}-3" color="#112233"`],
        ]) {
          const before = await address(page, `page${pages}`);
          edited = swap(edited, from, to);
          await server.save(edited);
          await taken(page, `page${pages}`, before);
        }
        assert.equal(seen.loads, 1);
        assert.equal(seen.scripts.length, asked);
        await shows(page, 'Min 3');
        await shows(page, 'Page 1 panel 1: 2 matching');

        if (pages === 7) {
          await press(page, 'Page 7');
          await shows(page, 'Page 7 saved: 2 matching');
          await shows(page, 'One more');
          const detail = page.getByText('Detail 7.3', {exact: true});
          assert.equal(await detail.evaluate(node => getComputedStyle(node).color), 'rgb(17, 34, 51)');
          // The development hooks read the positions of the build that the page shows now.
          assert.equal(await page.evaluate(() => document.body.sessionHost.inspect('detail-7-3').site.source.start),
            edited.indexOf('text "Detail 7.3"'));
          assert.equal(seen.loads, 1);
        }

        // The page has drawn page 1 and keeps its view, so a save of that view reloads.
        await server.save(swap(edited, 'Page 1 panel 1: ${', 'Page 1 saved: ${'));
        await shows(page, 'Min 0');
        await press(page, 'Page 1');
        await shows(page, 'Page 1 saved: 3 matching');
        assert.equal(seen.loads, 2);
      });
    }, 60_000);
  }

  test(`${engine} keeps a page with a later view open when a view before it gets elements`, async () => {
    const server = servers.get(7);
    let edited = source(7);
    await server.save(edited);
    await open(engine, server, '/', async (page, seen) => {
      await press(page, 'Min 0');
      for (const name of ['Page 2', 'Page 7']) {
        await press(page, name);
        await shows(page, `${name} panel 1: 2 matching`);
      }
      // One element, then a condition with an element inside, each in a view that the page lacks.
      for (const [view, added] of [
        [3, '          text `Added ${min}` padding=4\n'],
        [5, '          if min > 0:\n            text "Above zero"\n'],
      ]) {
        const before = await address(page, `page${view}`);
        const first = `          text \`Page ${view} panel 1:`;
        edited = swap(edited, first, added + first);
        await server.save(edited);
        await taken(page, `page${view}`, before);
      }
      await shows(page, 'Page 7 panel 1: 2 matching');
      await press(page, 'Page 3');
      await shows(page, 'Added 3');
      await press(page, 'Page 5');
      await shows(page, 'Above zero');
      await press(page, 'Min 3');
      await shows(page, 'Page 5 panel 1: 1 matching');
      await press(page, 'Page 7');
      await shows(page, 'Page 7 panel 1: 1 matching');
      assert.equal(seen.loads, 1);
    });
  }, 60_000);

  test(`${engine} keeps a later view open through edits around a nested route flag`, async () => {
    const server = servers.get(7);
    // First also has its own opening document. A sixteenth detail would
    // outgrow a separate set of rows for the flag.
    const details = Array.from({length: 15}, (_, i) => `                text "Extra ${i}"\n`).join('');
    const flag = '              if flag:\n' + details;
    const panel = '              text `First 2';
    const text = swap(source(7), panel, flag + panel)
      .replace('  state min', '  derive flag = page == "first"\n  state min');
    await server.save(text);
    await open(engine, server, '/', async (page, seen) => {
      await press(page, 'Min 0');
      await press(page, 'Page 7');
      await shows(page, 'Page 7 panel 1: 2 matching');
      await press(page, 'Second');
      await shows(page, 'Second 1 3');
      const added = '              text "More"\n';
      for (const change of [added + flag, flag + '  ' + added, flag + added]) {
        for (const saved of [swap(text, flag, change), text]) {
          const before = await address(page, 'first');
          await server.save(saved);
          await taken(page, 'first', before);
          assert.equal(seen.loads, 1);
          await shows(page, 'Second 1 3');
        }
      }
      await press(page, 'Page 7');
      await shows(page, 'Page 7 panel 1: 2 matching');
      await press(page, 'First');
      await shows(page, 'Extra 14');
      assert.equal(await page.getByText('More', {exact: true}).count(), 0);
    });
  }, 60_000);

  test(`${engine} splits a page inside a page and reloads for what every page draws`, async () => {
    const server = servers.get(7);
    const text = source(7);
    await server.save(text);
    await open(engine, server, '/nested/first', async (page, seen) => {
      await shows(page, 'First 1 0');
      await press(page, 'Min 0');
      await shows(page, 'First 1 3');
      const before = await address(page, 'second');
      let edited = swap(text, 'Second 1 ${', 'Second saved ${');
      await server.save(edited);
      await taken(page, 'second', before);
      await press(page, 'Second');
      await shows(page, 'Second saved 3');
      await shows(page, 'Around 1 3');
      assert.equal(seen.loads, 1);
      edited = swap(edited, '`Min ${min}`', '`Least ${min}`');
      await server.save(edited);
      await shows(page, 'Least 0');
      await shows(page, 'Second saved 0');
      assert.equal(seen.loads, 2);
    });
  }, 60_000);
}
