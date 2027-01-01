// `exact dev` splits the views of a client shell as a release does (LLP 1243.001 D6). The first
// page leaves out the views that have files of their own. A save that changes only views that the
// open page has not asked for leaves the page as it is, with its state, and the next visit draws
// the saved view. A save that changes anything that the page runs reloads it, so a page never mixes
// two builds.
import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {spawn} from 'node:child_process';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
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

// Serves an app of `pages` pages and returns its origin and a function that saves its contract.
async function serve(pages) {
  const app = join(work, `app-${pages}`);
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    app: {id: 'test.dev.views', name: 'Views'}, web_routes: {client_shell: true},
    // This page has a document of its own, in a folder.
    web_entries: ['/nested/first'],
  }));
  const file = join(app, 'app.contract');
  let saved = source(pages);
  writeFileSync(file, saved);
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
  return {origin, save, stop: () => new Promise(done => { dev.on('exit', done); dev.kill('SIGTERM'); })};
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
async function open(engine, {origin}, path, check) {
  const browser = await suiteBrowser(engine);
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    const seen = {scripts: [], loads: 0, errors: []};
    page.on('pageerror', error => seen.errors.push(error.message));
    page.on('request', request => {
      if (request.isNavigationRequest()) seen.loads++;
      const {pathname} = new URL(request.url());
      if (pathname.endsWith('.js')) seen.scripts.push(pathname);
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

for (const engine of ['chromium', 'firefox', 'webkit']) {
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
