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
const folders = {};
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
  // A guard puts the page in a condition of its own.
  const guarded = join(root, 'guarded');
  cpSync(join(fixtures, 'search'), guarded, {recursive: true});
  const open = readFileSync(join(guarded, 'app.contract'), 'utf8');
  writeFileSync(join(guarded, 'app.contract'), open
    .replace(' Search\n', ' Search:\n    when signedIn else redirect home\n')
    .replace('component App:\n', 'component App:\n  state signedIn = true\n'));
  // Two routes open the page, and the visit that it pushes is of the other one.
  const shared = join(root, 'shared');
  cpSync(join(fixtures, 'search'), shared, {recursive: true});
  writeFileSync(join(shared, 'app.contract'), open
    .replace(' Search\n', ' Search\n  find "/find" ?q: string = "" Search\n')
    .replace('path("search", q=', 'path("find", q='));
  const live = join(root, 'live');
  cpSync(join(fixtures, 'search'), live, {recursive: true});
  writeFileSync(join(live, 'app.contract'), open.replace('?q={term}"\n', '?q={term}"\n  live\n'));
  const statusShared = join(root, 'status-shared');
  cpSync(join(fixtures, 'status'), statusShared, {recursive: true});
  const status = readFileSync(join(statusShared, 'app.contract'), 'utf8');
  writeFileSync(join(statusShared, 'app.contract'), status
    .replace(' Search\n', ' Search\n  find "/find" ?q: string = "" Search\n')
    .replace('path("search", q=', 'path("find", q='));
  const variant = (name, change) => {
    const folder = join(root, name);
    cpSync(join(fixtures, 'status'), folder, {recursive: true});
    writeFileSync(join(folder, 'app.contract'), change(status));
    return folder;
  };
  const explicit = variant('explicit', text => text
    .replace(' "/" Home', ' "/"')
    .replace(' Search\n', '\n  find "/find"\n')
    .replace(/  action another:\n    nav = .*\n/, '')
    .replace('button "Push" press=another', 'link "Push" href=path("find")')
    .replace('    main:\n      outlet', [
      '    main navigationKey=`${top(nav).id}`:',
      '      for e in stack(nav) key=e.id:',
      '        if e.name == "home":',
      '          column navigationKey=`${e.id}`:',
      '            Home()',
      '        elif e.name == "search" || e.name == "find":',
      '          column navigationKey=`${e.id}`:',
      '            Search(visitId=`${e.id}`, q=e.name == "find" ? "second" : "")',
    ].join('\n')));
  // A token repeats the request, and the answer stays the one for this term.
  const token = text => text
    .replace('lookup(term: string)', 'lookup(term: string, token: string)')
    .replace('q={term}"', 'q={term}&token={token}"')
    .replace('lookup(term) when', 'lookup(term) with token when')
    .replace('  action again:', '  state token = "one"\n  action sign:\n    token = "two"\n  action again:')
    .replace('      button "Again"', '      button "Sign" press=sign testId=`sign-${visitId}`\n      button "Again"');
  const pages = text => text
    .replace('component App:\n', `type Page = { items: string[20], next: string? }
source notes(after: string) -> Page:
  url "https://requests.example/notes?after={after}"

component App:
  state open = false
  resource log = notes(cursor ?? "")
    pages cursor: string
    next page => page.next
    limit 2
    when open
`)
    .replace('      outlet\n', '      outlet\n      text log.length.toString()\n');
  // Another request of the screen holds the answer that this one asks for next.
  const peers = text => text
    .replace('  derive label', '  resource ahead = lookup("second") when active as shape string\n  derive label')
    .replace('      button "Again"', '      text ahead testId=`ahead-${visitId}`\n      button "Again"');
  // A child above the rest of the screen asks once the request of the same visit has settled.
  const chained = text => text
    .replace('    column:\n', '    column:\n      Detail(waits=pending(hits), term=term)\n')
    + `
component Detail:
  props:
    waits: bool
    term: string
  resource detail = lookup(\`detail \${term}\`) when !waits && term != "" as shape string
  view:
    text detail
`;
  // The second request of the screen itself reads the status of the first one.
  const linked = text => text
    .replace('  derive label', `  derive settled = !pending(hits) && term != ""
  resource detail = lookup(\`detail \${term}\${failed(hits) ? " lost" : ""}\`) when settled as shape string
  derive label`)
    .replace('    if failed(hits):\n      refresh hits', '    refresh hits')
    .replace('    refresh all hits', '    refresh hits\n    refresh all hits')
    .replace('      button "Again"', `      text detail testId=\`detail-\${visitId}\`
      button "Retry" press=repeat testId=\`retry-\${visitId}\`
      button "Again"`)
    .replace('  action toggle:', '  action repeat:\n    retry hits\n  action toggle:');
  const seconded = text => linked(text)
    .replace('source lookup', 'source standby() -> string:\n  url "https://requests.example/hits?q=standby"\n\nsource lookup')
    .replace('lookup(term) when ready as shape string', 'lookup(term) when ready as shape string else standby()');
  // The same screen with a source in TypeScript, which never answers the second token.
  const script = variant('status-script', text => token(text)
    .replace(/source lookup[^]*?\n\n/, ''));
  writeFileSync(join(script, 'app.ts'), `export async function lookup(term: string, token: string): Promise<string> {
  if (token === 'two') await new Promise(() => {});
  return term;
}
`);
  const numbered = variant('numbered', text => text
    .replace(/source lookup[^]*?\n\n/, '')
    .replace('lookup(term) when', 'lookup("same") with (term == "bad" ? 0 / 0 : 1) when'));
  writeFileSync(join(numbered, 'app.ts'), 'export async function lookup(term: string, id: number) { return term; }');
  const message = text => text.replace('?.code ?? ""', '?.message ?? ""');
  // The page shows the status of its request and never the answer.
  const statusOnly = join(root, 'status-only');
  cpSync(join(fixtures, 'search'), statusOnly, {recursive: true});
  writeFileSync(join(statusOnly, 'app.contract'), `routes nav:
  home "/" render=build Home

source lookup(term: string) -> string:
  url "https://requests.example/hits?q={term}"

component App:
  view:
    main:
      outlet

component Home:
  resource hits = lookup("plans") as shape string
  view:
    text (pending(hits) ? "loading" : failed(hits) ? "failed" : "ready") testId="status"
`);
  Object.assign(folders, {
    numbered, private: app, guarded, shared, live, explicit, 'status-shared': statusShared, 'status-only': statusOnly,
    'status-context': variant('status-context', token), 'status-pages': variant('status-pages', pages),
    'status-pages-context': variant('status-pages-context', text => pages(token(text))),
    'status-peers': variant('status-peers', peers), 'status-chained': variant('status-chained', chained),
    'status-number': variant('status-number', text => text
      .replace('lookup(term: string)', 'lookup(term: string, id: number?)')
      .replace('q={term}"', 'q={term}"\n  method "POST"\n  body json')
      .replace('lookup(term) when', 'lookup("same", term == "bad" ? some(0 / 0) : none) when')),
    'status-linked': variant('status-linked', linked),
    'status-seconded': variant('status-seconded', seconded),
    'status-script': script, 'status-message': variant('status-message', message),
  });
  for (const app of ['search', 'status', 'refresh', 'outlet', 'results', 'child', 'desk', 'shop', 'timers']) folders[app] = join(fixtures, app);
  browser = await suiteBrowser();
}, 120000);

afterAll(async () => {
  await browser?.close();
  for (const server of Object.values(servers)) server.stop(true);
  if (root) rmSync(root, {recursive: true, force: true});
});

/** The server of an app, which the first test that opens it publishes. */
const site = (app, mode) => servers[`${app}/${mode}`] ??= publish(folders[app], app, mode);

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
    const type = /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8';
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
    async fail(index) {
      await asked[index].route.abort();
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
  for (const mode of modes) test(`${name} (${mode})`, () => open(site(app, mode), path, body), 30000);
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
each('guarded', '/search', 'a guarded page asks with its own draft', typeAndGoBack);
each('shared', '/search', 'two routes of one page keep their visits apart', typeAndGoBack);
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

each('search', '/search?q=plans', 'a request that is switched off drops its answer', async app => {
  await app.answerNext('plans', 'Plans');
  await app.text('hits-1', 'Plans');
  await app.click('push-1');
  await app.answerNext('second', 'Second');
  await app.click('toggle-2');
  await app.text('hits-2', '');
  await app.page.goBack();
  await app.text('hits-1', 'Plans');
});

// LLP 1016.004 D1: the native engine asks for a page's live read once.
each('live', '/search?q=plans', 'a live read of a page stays up to date', async app => {
  await app.answerNext('plans', 'Plans');
  await app.text('hits-1', 'Plans');
  await app.answerNext('plans', 'More');
  await app.text('hits-1', 'More');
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

// A covered page is not redrawn, so each step reads the page on top.
const ownStatus = async app => {
  const status = async (visit, label, matched, current) => {
    await app.text(`status-${visit}`, label);
    await app.text(`match-${visit}`, matched);
    await app.text(`current-${visit}`, current);
  };
  await status(1, 'idle', 'off', 'stale');
  await app.fill('input-1', 'first');
  await app.asks('first');
  await status(1, 'loading', 'wait', 'stale');
  await app.answer(0, 'Notes');
  await status(1, 'ready', 'ok Notes', 'current');

  await app.click('push-1');
  await app.asks('first', 'second');
  await status(2, 'loading', 'wait', 'stale');
  await app.fail(1);
  await status(2, 'failed offline', 'offline', 'stale');

  // `refresh` asks for the visit whose action runs it.
  await app.click('again-2');
  await app.asks('first', 'second', 'second');
  await status(2, 'loading', 'wait', 'stale');
  await app.fail(2);
  await status(2, 'failed offline', 'offline', 'stale');

  // `refresh all` asks for every visit, and each one waits for its own answer.
  await app.click('all-2');
  await app.asks('first', 'second', 'second', 'first', 'second');
  await status(2, 'loading', 'wait', 'stale');
  await app.answer(4, 'Second');
  await status(2, 'ready', 'ok Second', 'current');
  await app.fail(3);
  await status(2, 'ready', 'ok Second', 'current');

  await app.page.goBack();
  await status(1, 'failed offline', 'offline', 'current');
  await app.text('hits-1', 'Notes');
  await app.text('draft-1', 'first');
  await app.click('again-1');
  await app.asks('first', 'second', 'second', 'first', 'second', 'first');
  await status(1, 'loading', 'wait', 'current');
  await app.answer(5, 'Notes');
  await status(1, 'ready', 'ok Notes', 'current');

  await app.click('push-1');
  await app.asks('first', 'second', 'second', 'first', 'second', 'first', 'second');
  await status(3, 'loading', 'wait', 'stale');
  await app.page.goBack();
  await status(1, 'ready', 'ok Notes', 'current');
  await app.answer(6, 'Late');
  await status(1, 'ready', 'ok Notes', 'current');
  await app.text('hits-1', 'Notes');
};
each('status', '/search', 'a visit reads only the status of its own request', ownStatus);
each('explicit', '/search', 'an explicit stack gives each visit its own status', ownStatus);
each('status-shared', '/search', 'two routes of one page read their own status', ownStatus);

each('status-pages', '/search', 'a paginated resource leaves the status of a visit alone', ownStatus);
for (const app of ['status-context', 'status-pages-context']) {
  each(app, '/search', `a repeated request leaves the answer current: ${app}`, async app => {
    await app.fill('input-1', 'first');
    await app.text('current-1', 'stale');
    await app.answer(0, 'Notes');
    await app.text('current-1', 'current');
    await app.click('sign-1');
    await app.asks('first', 'first');
    await app.text('status-1', 'loading');
    await app.text('current-1', 'current');
    await app.answer(1, 'More');
    await app.text('hits-1', 'More');
    await app.fill('input-1', 'other');
    await app.asks('first', 'first', 'other');
    await app.text('current-1', 'stale');
    await app.fail(2);
    await app.text('status-1', 'failed offline');
    await app.text('current-1', 'stale');
  });
}
each('status-number', '/search?q=first', 'a visit distinguishes none from a non-finite number', async app => {
  await app.answerNext('same', 'First');
  await app.text('current-1', 'current');
  await app.fill('input-1', 'bad');
  await app.text('status-1', 'failed error');
  await app.text('current-1', 'stale');
  await app.asks('same');
});
each('numbered', '/search?q=first', 'a visit keeps its answer current for a non-finite context', async app => {
  await app.text('current-1', 'current');
  await app.fill('input-1', 'bad');
  await app.text('status-1', 'failed error');
  await app.text('current-1', 'current');
});
each('status-script', '/search?q=first', 'a repeated call leaves the answer current', async app => {
  await app.text('hits-1', 'first');
  await app.text('current-1', 'current');
  await app.click('sign-1');
  await app.text('status-1', 'loading');
  await app.text('current-1', 'current');
  await app.fill('input-1', 'other');
  await app.text('current-1', 'stale');
});
each('status-peers', '/search', 'an answer from another request of the screen is current', async app => {
  await app.asks('second');
  await app.answer(0, 'Second');
  await app.text('ahead-1', 'Second');
  await app.fill('input-1', 'second');
  await app.asks('second', 'second');
  await app.text('hits-1', 'Second');
  await app.text('status-1', 'loading');
  await app.text('current-1', 'current');
});
each('status-chained', '/search?q=one', 'a request waits for the one of its own visit', async app => {
  await app.asks('one');
  await app.click('push-1');
  await app.asks('one', 'second');
  // The placeholder is empty too, and the other visit still waits: only this visit's status changes.
  await app.answer(0, '');
  await app.asks('one', 'second', 'detail one');
  await app.answer(1, 'Second');
  await app.asks('one', 'second', 'detail one', 'detail second');
});
each('status-linked', '/search?q=one', 'a request reads the status of an earlier one of its own visit', async app => {
  await app.asks('one');
  await app.click('push-1');
  await app.asks('one', 'second');
  // The placeholder is empty too, and the other visit still waits: only this visit's status changes.
  await app.answer(1, '');
  await app.asks('one', 'second', 'detail second');
  await app.answer(2, 'More');
  await app.text('detail-2', 'More');
  await app.fail(0);
  await app.asks('one', 'second', 'detail second', 'detail one lost');

  // A new request for this visit closes the gate here only.
  await app.click('again-2');
  await app.asks('one', 'second', 'detail second', 'detail one lost', 'second');
  await app.text('detail-2', '');
  await app.answer(4, 'Second');
  await app.asks('one', 'second', 'detail second', 'detail one lost', 'second', 'detail second');
  await app.click('retry-2');
  await app.page.goBack();
  await app.click('retry-1');
  await app.asks('one', 'second', 'detail second', 'detail one lost', 'second', 'detail second', 'one');
  await app.answer(6, 'One');
  await app.asks('one', 'second', 'detail second', 'detail one lost', 'second', 'detail second', 'one', 'detail one');
  await app.click('push-1');
  await until(() => app.terms().length === 9);
  // One action that asks for its visit and for all of them asks once for each.
  await app.click('all-3');
  await until(() => app.terms().length >= 11);
  await settle(app.page);
  expect(app.terms().slice(8)).toEqual(['second', 'one', 'second']);
});
each('status-seconded', '/search?q=one', 'a request waits for the first source of its own visit', async app => {
  const asked = ['one', 'standby'];
  const asks = async (...terms) => {
    asked.push(...terms);
    await until(() => app.terms().length >= asked.length);
    await settle(app.page);
    expect(app.terms().toSorted()).toEqual(asked.toSorted());
  };
  const answer = (term, text) => app.answer(app.terms().lastIndexOf(term), text);
  await asks();
  await app.click('push-1');
  await asks('second', 'standby');
  // The second source's answer shows, and ends no wait.
  await answer('standby', 'Cached');
  await app.text('hits-2', 'Cached');
  await asks();
  await answer('second', 'B');
  await asks('detail second');
  await answer('detail second', 'More');
  await app.text('detail-2', 'More');
  await answer('one', 'A');
  await asks('detail one');
  await app.click('again-2');
  await asks('second');
  await answer('second', 'B');
  await asks('detail second');
  await app.click('all-2');
  await asks('one', 'second');
});
each('status-message', '/search?q=one', 'a page reads why its own request failed', async app => {
  await app.asks('one');
  await app.fail(0);
  await until(async () => (await app.page.getByTestId('status-1').textContent()).startsWith('failed'));
  // The browser words the reason.
  expect(await app.page.getByTestId('status-1').textContent()).toMatch(/^failed \S/);
});

each('status-only', '/', 'a page that shows only the status of its request asks', async app => {
  await app.asks('plans');
  await app.text('status', 'loading');
  await app.answer(0, 'Plans');
  await app.text('status', 'ready');
});
// LLP 1035.005.004 D3: a store lasts as long as the component that owns it.
for (const late of [false, true]) {
  const when = late ? 'after' : 'before';
  each('desk', '/', `a store keeps its draft and answer when another visit is answered ${when} it is left`, async app => {
    await app.asks('a');
    await app.answer(0, 'A');
    await app.text('order-a', 'ok A');
    await app.fill('input-a', 'mine');
    await app.click('open-a');
    await app.asks('a', 'b');
    await app.text('draft-b', '');
    await app.text('order-b', 'wait');
    await app.click('take-b');
    await app.text('draft-b', 'waiting');
    if (!late) {
      await app.answer(1, 'B');
      await app.text('order-b', 'ok B');
      await app.click('take-b');
      await app.text('draft-b', 'taken B');
    }
    await app.page.goBack();
    await app.text('draft-a', 'mine');
    if (late) await app.answer(1, 'B');
    await app.text('draft-a', 'mine');
    await app.text('order-a', 'ok A');
  });
}

each('shop', '/', 'two screens save through the store of the root, and each save refreshes once', async app => {
  const asked = ['cart'];
  await app.asks(...asked);
  await app.answer(0, 'empty');
  await app.text('total', 'empty');
  await app.fill('note', 'no salt');
  for (const [button, total] of [['add', 'soup'], ['more', 'soup, rice']]) {
    await app.click(button);
    asked.push('save');
    await app.asks(...asked);
    await app.answer(asked.length - 1, 'ok');
    asked.push('cart');
    await app.asks(...asked);
    await app.answer(asked.length - 1, total);
    await app.text('total', total);
  }
  await app.text('kept-note', 'no salt');
});

each('shop', '/', 'an edit does not touch what reads another member of the store', async app => {
  await app.asks('cart');
  await app.answer(0, 'empty');
  await app.text('total', 'empty');
  await app.page.evaluate(() => {
    window.changed = new Set();
    for (const id of ['name', 'total']) {
      new MutationObserver(() => window.changed.add(id)).observe(
        document.querySelector(`[data-testid="${id}"]`),
        {attributes: true, characterData: true, childList: true, subtree: true},
      );
    }
  });
  const changed = () => app.page.evaluate(() => [...window.changed]);
  await app.fill('note', 'no salt');
  await settle(app.page);
  expect(await changed()).toEqual([]);
  // The same observers see a member that does change.
  await app.click('add');
  await app.asks('cart', 'save');
  await app.answer(1, 'ok');
  await app.asks('cart', 'save', 'cart');
  await app.answer(2, 'soup');
  await app.text('total', 'soup');
  expect(await changed()).toEqual(['total']);
});

/** Waits until the timers beat again, and gives how often each of `ids` has run. */
const beats = async (app, ...ids) => {
  const read = async id => Number(await app.page.getByTestId(id).textContent());
  const from = await read('beats');
  await until(async () => await read('beats') > from);
  return Promise.all(ids.map(read));
};
/** No timer runs: each one beats every 50 ms. */
const rests = async app => {
  const shown = app.page.getByTestId('beats');
  await settle(app.page);
  const before = await shown.textContent();
  await Bun.sleep(250);
  expect(await shown.textContent()).toBe(before);
};

each('timers', '/', 'a timer of a store ends with its visit', async app => {
  await app.click('clear');
  await rests(app);
  await app.click('watch');
  const [seen] = await beats(app, 'seen');
  expect(seen).toBeGreaterThan(0);
  await app.page.goBack();
  await app.page.getByTestId('swap').waitFor();
  await rests(app);
});

each('timers', '/', 'a store of a row follows its key and ends with the row', async app => {
  const rows = () => app.page.locator('[data-testid^="row-"]')
    .evaluateAll(all => all.map(row => row.dataset.testid));
  await app.fill('note-soup', 'no salt');
  expect(await rows()).toEqual(['row-soup', 'row-rice']);
  const [before] = await beats(app, 'ticks-soup');
  await app.click('swap');
  await until(async () => (await rows())[0] === 'row-rice');
  expect(await rows()).toEqual(['row-rice', 'row-soup']);
  await app.text('kept-soup', 'no salt');
  await app.text('kept-rice', 'new rice');
  const [after] = await beats(app, 'ticks-soup');
  expect(after).toBeGreaterThanOrEqual(before);
  await app.click('serve');
  await until(async () => (await rows()).length === 1);
  await app.text('kept-rice', 'new rice');
  // Only the row that stays counts for the root.
  const count = () => app.page.evaluate(() => ['beats', 'ticks-rice']
    .map(id => Number(document.querySelector(`[data-testid="${id}"]`).textContent)));
  const [all, rice] = await count();
  await beats(app);
  await beats(app);
  const [allLater, riceLater] = await count();
  expect(allLater - all).toBe(riceLater - rice);
  await app.click('clear');
  await rests(app);
});

each('timers', '/', 'a store keeps its state when a parameter changes, and a key starts it anew', async app => {
  await app.text('cup-kept', 'tea: new tea');
  await app.click('choose');
  await app.text('cup-kept', 'juice: new tea');
  await app.text('cup-fresh', 'juice: new juice');
});

each('timers', '/', 'a store has its kept states after a reload', async app => {
  await app.fill('draft', 'no salt');
  await app.fill('place', 'window');
  await app.text('kept-place', 'window');
  await app.page.reload();
  await app.text('kept-draft', 'no salt');
  await app.text('kept-place', 'window');
});

test('a prerendered page starts as loading', () => {
  site('status-only', 'release');
  const html = readFileSync(join(root, 'dist/status-only/release/index.html'), 'utf8');
  expect(html).toMatch(/>loading</);
});
