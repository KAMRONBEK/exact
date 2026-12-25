// LLP 1212 D2: a route's request reads the state of its own visit.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const fixtures = join(import.meta.dir, 'fixtures/visit-inputs');
const modes = ['release', 'development'];
const servers = {};
let browser, root;

beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-visit-inputs-'));
  // A password field keeps the state of every visit out of the browser's history.
  const app = join(root, 'private');
  const source = join(app, 'app.contract');
  cpSync(join(fixtures, 'search'), app, {recursive: true});
  const page = 'component Home:\n  view:\n';
  writeFileSync(source, readFileSync(source, 'utf8').replace(page, `component Home:
  state secret = ""
  view:
    input type="password" bind=secret aria-label="Password"
`));
  const folders = {private: app};
  for (const app of ['search', 'refresh', 'outlet', 'results', 'child']) folders[app] = join(fixtures, app);
  for (const [app, folder] of Object.entries(folders)) {
    for (const mode of modes) servers[`${app}/${mode}`] = publish(folder, app, mode);
  }
  browser = await suiteBrowser();
}, 120000);

afterAll(async () => {
  await browser?.close();
  for (const server of Object.values(servers)) server.stop(true);
  if (root) rmSync(root, {recursive: true, force: true});
});

function publish(folder, app, mode) {
  const out = join(root, 'dist', app, mode);
  const flags = mode === 'development' ? ['--dev'] : [];
  const built = Bun.spawnSync([
    webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', folder,
    ...flags, '--out', out, '--json',
  ]);
  expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
  writeFileSync(`${out}.json`, built.stdout);
  const serve = staticPublication(out);
  return Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
    const {pathname} = new URL(request.url);
    const {found} = await serve(pathname);
    const type = pathname.endsWith('.js') ? 'text/javascript' : 'text/html; charset=utf-8';
    return new Response(found.body, {headers: {'Content-Type': type}});
  }});
}

/** Opens `path`. Each request waits until the test answers it. */
async function open(server, path, body) {
  const page = await browser.newPage();
  const errors = [];
  const asked = [];
  let answered = 0;
  page.setDefaultTimeout(5000);
  page.on('pageerror', error => errors.push(error.message));
  await page.route('https://requests.example/**', route => {
    asked.push({term: new URL(route.request().url()).searchParams.get('q'), route});
  });
  const shown = id => page.getByTestId(id);
  const app = {
    page,
    terms: () => asked.map(request => request.term),
    /** All the requests since the page opened. */
    async asks(...terms) {
      await until(() => asked.length >= terms.length);
      await settle(page);
      expect(app.terms()).toEqual(terms);
    },
    async answer(index, text) {
      const {route} = asked[index];
      await route.fulfill({
        headers: {'Access-Control-Allow-Origin': '*'},
        contentType: 'application/json',
        body: JSON.stringify(text),
      });
      // The answer has arrived, or the page has ended its request.
      const response = await route.request().response();
      if (response) await response.finished();
      else expect(route.request().failure()).not.toBeNull();
      await settle(page);
    },
    async answerNext(term, text) {
      const index = answered++;
      await until(() => asked.length > index);
      expect(asked[index]?.term).toBe(term);
      await app.answer(index, text);
    },
    async text(id, want) {
      await until(async () => await shown(id).textContent() === want);
      expect(await shown(id).textContent(), id).toBe(want);
    },
    click: id => shown(id).click(),
    fill: (id, text) => shown(id).fill(text),
  };
  try {
    await page.goto(new URL(path, server.url).href, {waitUntil: 'load'});
    await body(app);
    expect(errors).toEqual([]);
  } finally {
    await page.close();
  }
}

// The answer's stream, its decoding and the turn run in later tasks of the page.
async function settle(page) {
  for (let i = 0; i < 3; i++) {
    await page.evaluate(() => new Promise(done => {
      const {port1, port2} = new MessageChannel();
      port1.onmessage = done;
      port2.postMessage(0);
    }));
  }
  await Bun.sleep(20);
}

async function until(holds) {
  for (let i = 0; i < 400 && !await holds(); i++) await Bun.sleep(5);
}

const each = (app, path, name, body) => {
  for (const mode of modes) test(`${name} (${mode})`, () => open(servers[`${app}/${mode}`], path, body), 30000);
};

const typeAndGoBack = async app => {
  await app.asks();
  await app.fill('input-1', 'old');
  await app.asks('old');
  await app.fill('input-1', 'first');
  await app.asks('old', 'first');
  await app.answer(1, 'Notes');
  await app.text('hits-1', 'Notes');
  await app.answer(0, 'Older');
  await app.text('hits-1', 'Notes');
  await app.click('push-1');
  await app.asks('old', 'first', 'second');
  await app.click('toggle-2');
  await app.answer(2, 'Gated');
  await app.fill('input-2', 'last');
  await app.asks('old', 'first', 'second');
  await app.text('hits-2', '');
  await app.click('toggle-2');
  await app.asks('old', 'first', 'second', 'last');
  await app.page.goBack();
  await app.text('draft-1', 'first');
  await app.text('hits-1', 'Notes');
  await app.answer(3, 'Retired');
  await app.text('hits-1', 'Notes');
  await app.asks('old', 'first', 'second', 'last');
};
each('search', '/search', 'typing asks again for this visit only, and Back keeps its answer', typeAndGoBack);
each('private', '/search', 'Back keeps a draft that history does not record', typeAndGoBack);

each('search', '/search?q=plans', 'the first request reads the initial draft', async app => {
  await app.asks('plans');
  await app.answer(0, 'Plans');
  await app.text('hits-1', 'Plans');
});

each('search', '/search?q=plans', 'a reload asks for the kept draft once', async app => {
  await app.asks('plans');
  await app.fill('input-1', 'kept');
  await app.asks('plans', 'kept');
  await app.page.reload();
  await app.asks('plans', 'kept', 'kept');
  await app.answer(2, 'Kept');
  await app.text('hits-1', 'Kept');
});

each('private', '/search?q=plans', 'a reload without a kept draft asks for the initial one', async app => {
  await app.fill('input-1', 'edited');
  await app.asks('plans', 'edited');
  await app.page.reload();
  await app.text('draft-1', 'plans');
  await app.asks('plans', 'edited', 'plans');
});

each('search', '/', 'a link opens a visit with its own empty draft', async app => {
  await app.click('open');
  await app.text('draft-1', '');
  await app.fill('input-1', 'new');
  await app.asks('new');
  await app.answer(0, 'New');
  await app.text('hits-1', 'New');
});

each('results', '/results?q=sea', 'a screen without handlers asks with its initial state', async app => {
  await app.asks('sea');
  await app.answer(0, 'Sea');
  await app.text('hits-1', 'Sea');
  await app.text('draft-1', 'sea');
  await app.page.goto(new URL('/', app.page.url()).href);
  await app.click('open');
  await app.asks('sea', 'all');
});

each('child', '/', 'a child of the screen asks with the state of the screen', async app => {
  await app.asks('all');
  await app.fill('input-0', 'notes ');
  await app.asks('all', 'notes');
  await app.answer(1, 'Notes');
  await app.answer(0, 'All');
  await app.text('hits-0', 'Notes');
  await app.click('push-0');
  await app.asks('all', 'notes', 'second');
  await app.page.goBack();
  await app.text('hits-0', 'Notes');
  await app.asks('all', 'notes', 'second');
});

each('refresh', '/', 'a refresh outside the page closes the gate of its request', async app => {
  await app.asks('config');
  await app.answer(0, 'Ready');
  await app.asks('config', '');
  await app.click('panel');
  await app.asks('config', '', 'config');
  await app.answer(1, 'Old');
  await app.answer(2, 'Again');
  await app.asks('config', '', 'config', '');
});

each('refresh', '/', 'an edit with a refresh asks both visits again after it', async app => {
  await app.answerNext('config', 'Ready');
  await app.answerNext('', 'First');
  await app.click('push-0');
  await app.answerNext('second', 'Second');
  await app.click('edit-1');
  await app.asks('config', '', 'second', 'config');
  await app.answer(3, 'Again');
  await until(() => app.terms().length >= 6);
  expect(app.terms().slice(4).sort()).toEqual(['', 'edited']);
});

// A visit keeps its draft on the web while the outlet is away.
each('outlet', '/', 'a delayed outlet searches with the draft at its mount', async app => {
  await app.asks('v1');
  await app.click('show');
  await app.text('draft-0', 'v2');
  await app.asks('v1', 'v2');
  await app.answer(1, 'Current');
  await app.answer(0, 'Old');
  await app.click('show');
  await app.text('hits-0', 'Current');
  await app.text('draft-0', 'v2');
  await app.fill('input-0', 'edited');
  await app.asks('v1', 'v2', 'edited');
  await app.answer(2, 'Edited');
  await app.click('outlet');
  await app.click('outlet');
  await app.text('draft-0', 'edited');
  await app.text('hits-0', 'Edited');
  await app.asks('v1', 'v2', 'edited');
});
