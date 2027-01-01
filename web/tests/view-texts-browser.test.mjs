// Seven views, three languages and 400 messages, as a client shell, as pages that activate at once
// and as pages that share their scripts.
// The first script has no text of a view that is not open, each view arrives with its texts in the
// language of the page, and an open page survives a language switch, a publication and a failure.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { staticPublication } from '../serve/static-publication.mjs';
import { webContentType } from '../serve/serve.mjs';
import { webPublisher } from './support/browser.mjs';

const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
const views = [1, 2, 3, 4, 5, 6, 7], languages = ['en', 'de', 'ar'], forms = ['client', 'build', 'shared'];
const engines = (process.env.EXACT_TEST_ENGINES ?? 'chromium,firefox,webkit').split(',');
const lines = Array.from({ length: 56 }, (_, i) => i);
const word = (tag, name) => `${tag} ${name} ${{ en: 'a message', de: 'eine Nachricht', ar: 'رسالة' }[tag]}`;
const path = view => view === 1 ? '/' : '/v' + view;

function catalog(tag, edit = () => {}) {
  const table = {};
  for (let i = 0; i < 8; i++) table['menu_' + i] = word(tag, 'menu ' + i);
  for (const v of views) for (const i of lines) table[`v${v}_${i}`] = word(tag, `v${v} ${i}`) + (i ? '' : ' {count}');
  edit(table);
  return table;
}
const shown = (tag, view, count = 1) => lines.map(i => word(tag, `v${view} ${i}`) + (i ? '' : ' ' + count));

// Eight pages, one of which an action opens, share their scripts.
function source(form, renamed) {
  const render = form === 'client' ? 'client' : 'build', shared = form === 'shared';
  return `routes nav:
${views.map(v => `  v${v} "${path(v)}" render=${render}`).join('\n')}
${shared ? '  last "/last" render=build\n' : ''}
component App:
  state count = 1
  derive page = top(nav).name
  action more:
    count = count + 1
  action choose(tag: string):
    setLocale(tag)
  action visit(url: string):
    nav = push(nav, url)
${shared ? '  action finish:\n    nav = push(nav, "/last")\n' : ''}  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      row:
        button press=more testId="more":
          text t("menu_0")
        text formatDate("2026-12-24", 0, "month") testId="month"
${shared ? '        button "Finish" press=finish\n' : ''}${languages.map(tag => `        button "${tag}" press=choose("${tag}")\n`).join('')}${views.map(v =>
  `        link t("menu_${v}") href="${path(v)}" testId="to${v}"\n`).join('')}${views.map(v =>
  `      if page == "v${v}":\n        column testId="view":\n${lines.map(i =>
    `          text t("${renamed && v === 3 ? 'new_' : ''}v${v}_${i}"${i ? '' : ', count=count.toString()'})\n`).join('')}`).join('')}`;
}

/** A shell without a picker, whose clock names the language and whose guard reads a message. */
const live = source('client')
  .replace('  v3 "/v3" render=client\n', '  v3 "/v3" render=client:\n    when open else redirect v2\n')
  .replace('  action more:', '  derive open = t("menu_0") != "de menu 0 eine Nachricht"\n  resource clock = exactTime()\n$&')
  .replace(/  action choose[^]*?setLocale\(tag\)\n/, '').replace(/        button "..".*\n/g, '')
  .replace('      if page == "v1"', '      text `${clock.resolvedLocale} ${clock.direction}` testId="clock"\n$&');

let browsers, work;
const sites = {};

async function publish(name, form, { edit, renamed, contract = source(form, renamed) } = {}) {
  const app = join(work, name + '-app'), out = join(work, name);
  mkdirSync(join(app, 'strings'), { recursive: true });
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    name: 'Views', app: { id: 'dev.exact.web.views', name: 'Views' }, web_routes: { client_shell: form === 'client' || form === 'whole' },
  }));
  writeFileSync(join(app, 'app.contract'), contract);
  for (const tag of languages) writeFileSync(join(app, 'strings', tag + '.json'), JSON.stringify(catalog(tag, edit)));
  const build = Bun.spawn([cli, '--static-web', 'build', app, '--out', out, '--json']);
  const text = await new Response(build.stdout).text();
  expect(await build.exited, text).toBe(0);
  writeFileSync(out + '.json', text);
  if (form === 'whole') {
    const files = JSON.parse(text).result.files.map(row => row.file);
    expect(files.filter(name => name.endsWith('.js'))).toHaveLength(1);
  } else if (forms.includes(form)) expect(JSON.parse(text).result.route_loading.separate).toEqual(expect.arrayContaining(views.map(v => 'v' + v)));
  return staticPublication(out);
}

beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'exact-view-texts-'));
  const whole = source('client').replace('derive page = top(nav).name', 'state page = "v1"')
    .replace(/^  v[2-7] .*\n/gm, '').replace(/^        link .*\n/gm, '');
  const plain = `component App:
  state count = 1
  action more:
    count = count + 1
  view:
    column:
      button press=more aria-label=t("menu_1") testId="more":
        text t("menu_0")
${views.map(v => lines.map(i => `      text t("v${v}_${i}"${i ? '' : ', count=count.toString()'})\n`).join('')).join('')}`;
  const rename = table => {
    for (const i of lines) table['new_v3_' + i] = table['v3_' + i].replace('v3', 'new v3');
    for (const i of lines) delete table['v3_' + i];
  };
  const correct = table => { table.v3_1 += ' corrected'; };
  await Promise.all([
    Promise.all(engines.map(engine => suiteBrowser(engine))).then(all => { browsers = all; }),
    publish('plain-now', 'plain', { contract: plain }).then(site => { sites['plain now'] = site; }),
    publish('whole-now', 'whole', { contract: whole }).then(site => { sites['whole now'] = site; }),
    publish('live-now', 'client', { contract: live }).then(site => { sites['live now'] = site; }),
    ...forms.flatMap(form => [
      ['now', {}], ['corrected', { edit: correct }], ['renamed', { edit: rename, renamed: true }],
    ].map(async ([name, options]) => {
      sites[`${form} ${name}`] = await publish(`${form}-${name}`, form, options);
    })),
  ]);
}, 120000);
afterAll(async () => {
  await Promise.all((browsers ?? []).map(browser => browser.close()));
  if (work) rmSync(work, { recursive: true, force: true });
});

/** Runs `check` on a page of each browser at once, against a server whose publication it can replace.
 *  `handled` matches errors that a browser reports although the page has caught them. */
async function each(form, locale, check, { errors: expected = [], handled, ...options } = {}) {
  await Promise.all(browsers.map(async (browser, i) => {
    let site = sites[form + ' now'];
    const asked = [], held = new Map(), refused = new Set();
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
      const { pathname } = new URL(request.url);
      asked.push(pathname);
      await held.get(pathname)?.promise;
      if ([...refused].some(part => pathname.includes(part))) return new Response(null, { status: 503 });
      const { found, status } = await site(pathname);
      if (!found) return new Response(null, { status });
      const headers = { 'content-type': webContentType(found.route), 'cache-control': 'no-store' };
      if (found.policy) headers['content-security-policy'] = found.policy;
      return new Response(found.body, { status, headers });
    } });
    const context = await browser.newContext({ locale, ...options });
    try {
      const page = await context.newPage(), errors = [];
      page.setDefaultTimeout(15000);
      page.on('pageerror', error => { if (!handled?.test(error.message)) errors.push(error.message); });
      // Records every text that a view has shown, also for a moment.
      await page.addInitScript(() => {
        window.seen = [];
        window.opened = Math.random();
        new MutationObserver(() => {
          const text = document.querySelector('[data-testid=view]')?.children[1]?.textContent;
          if (text !== undefined && text !== window.seen.at(-1)) window.seen.push(text);
        }).observe(document, { childList: true, subtree: true, characterData: true });
      });
      const view = page.locator('[data-testid=view] > *');
      await check({
        page, asked, held, refused, origin: server.url.origin,
        publish: name => { site = sites[`${form} ${name}`]; },
        visit: v => page.getByTestId('to' + v).click(),
        choose: tag => page.getByRole('button', { name: tag, exact: true }).click(),
        shows: async (tag, v, count) => {
          await view.filter({ hasText: shown(tag, v, count)[0] }).waitFor();
          expect(await view.allTextContents()).toEqual(shown(tag, v, count));
        },
        seen: () => page.evaluate(() => window.seen),
        /** The files with the texts of `tag` that the page asked for. */
        tables: tag => asked.filter(file => file.startsWith(`/exact-texts/${tag}/`)),
      });
      expect(errors, engines[i]).toEqual(expected);
    } catch (error) {
      error.message = `${engines[i]}: ${error.message}`;
      throw error;
    } finally {
      for (const wait of held.values()) wait.resolve();
      await context.close();
      server.stop(true);
    }
  }));
}

/** The file that loads with view `v` in one language. A page that activates at once has another
 *  one for itself, which also has its formats. */
function fileOf(form, tag, v) {
  const out = join(work, form + '-now');
  if (tag === 'en') return fileOf(form, 'de', v).replace('/de/', '/en/');
  const files = [...new Bun.Glob(`exact-texts/${tag}/*.json`).scanSync(out)];
  const own = files.filter(file => {
    const keys = Object.keys(JSON.parse(readFileSync(join(out, file), 'utf8')));
    return keys.includes(`v${v}_9`) && !keys.some(key => key[0] === '\x1f');
  });
  expect(own.length).toBe(1);
  return '/' + own[0];
}

for (const form of forms) {
  test(`${form}: a page loads the texts of its open view, in the language of the reader alone`, async () => {
    const out = join(work, form + '-now');
    for (const tag of languages) await each(form, tag, async ({ page, asked, origin, tables, shows, visit, seen }) => {
      await page.goto(origin);
      await shows(tag, 1);
      const other = /(?:en|de|ar) v[2-7] \d/;
      for (const file of asked) {
        const found = [file.slice(1) || 'index.html'].filter(name => name.includes('.') && name !== 'favicon.ico');
        for (const name of found) expect(readFileSync(join(out, name), 'utf8'), name).not.toMatch(other);
      }
      for (const v of [2, 3, 4, 5, 6, 7, 1]) {
        await visit(v);
        await shows(tag, v);
      }
      await page.getByTestId('more').click();
      await shows(tag, 1, 2);
      // The markup of the first page is in the base language, which a reader of another one leaves.
      const texts = await seen();
      expect(texts.filter(text => !text.startsWith(tag + ' '))).toEqual(
        texts[0].startsWith(tag + ' ') ? [] : ['en v1 1 a message']);
      for (const name of languages) if (name !== tag) expect(tables(name)).toEqual([]);
      expect(new Set(tables(tag)).size).toBe(tables(tag).length);
      expect(await page.locator('html').getAttribute('lang')).toBe(tag);
      expect(await page.getByTestId('month').textContent()).toBe({ en: 'December', de: 'Dezember', ar: 'ديسمبر' }[tag]);
      expect(await page.locator('html').getAttribute('dir') ?? 'ltr').toBe(tag === 'ar' ? 'rtl' : 'ltr');
    });
  }, 120000);

  test(`${form}: a language chosen while a view loads reaches that view`, () => each(form, 'en', async ({
    page, asked, held, origin, shows, visit, choose, seen,
  }) => {
    await page.goto(origin);
    await shows('en', 1);
    const file = fileOf(form, 'en', 3), late = fileOf(form, 'de', 3), wait = Promise.withResolvers();
    held.set(file, wait);
    const asks = name => page.waitForRequest(request => request.url().endsWith(name));
    await Promise.all([asks(file), visit(3)]);
    await choose('de');
    await shows('de', 1);
    wait.resolve();
    await shows('de', 3);
    // The other order: the view arrives in the old language, and the switch waits for its texts.
    const arabic = Promise.withResolvers();
    held.set(late.replace('/de/', '/ar/'), arabic);
    await Promise.all([asks(late.replace('/de/', '/ar/')), choose('ar')]);
    await visit(4);
    await shows('de', 4);
    arabic.resolve();
    await shows('ar', 4);
    await visit(3);
    await shows('ar', 3);
    const texts = await seen();
    expect(texts.filter(text => text.startsWith('en v3') || !/^(en|de|ar) v/.test(text))).toEqual([]);
    expect(asked.filter(name => name === late).length).toBe(1);
  }), 60000);

  test(`${form}: an open page reads corrected texts, and opens a changed page as a document`, async () => {
    const opened = page => page.evaluate(() => window.opened);
    const line = (page, i) => page.locator('[data-testid=view] > *').nth(i);
    await each(form, 'en', async ({ page, origin, publish, visit, choose, shows }) => {
      await page.goto(origin);
      await shows('en', 1);
      const document = await opened(page);
      publish('corrected');
      await visit(3);
      await line(page, 1).filter({ hasText: 'en v3 1 a message corrected' }).waitFor();
      await choose('de');
      await line(page, 1).filter({ hasText: 'de v3 1 eine Nachricht corrected' }).waitFor();
      expect(await opened(page)).toBe(document);
      publish('renamed');
      await choose('ar');
      await line(page, 1).filter({ hasText: 'ar new v3 1' }).waitFor();
      expect(await opened(page)).not.toBe(document);
      expect(new URL(page.url()).pathname).toBe('/v3');
    });
    await each(form, 'en', async ({ page, origin, publish, visit, shows }) => {
      await page.goto(origin);
      await shows('en', 1);
      const document = await opened(page);
      publish('renamed');
      await visit(3);
      await line(page, 1).filter({ hasText: 'en new v3 1' }).waitFor();
      expect(await opened(page)).not.toBe(document);
      // The old region is gone. WebKit compares the 404 page with the hash of the region.
    }, { handled: /\/regions\/[\w-]{43}\.js due to access control checks\.$/ });
  }, 60000);

  test(`${form}: a file that does not arrive leaves the page usable`, () => each(form, 'de', async ({
    page, refused, origin, choose, visit, shows,
  }) => {
    refused.add('/exact-texts/de/');
    await page.goto(origin);
    await page.getByTestId('more').click();
    await shows('en', 1, 2);
    const view = fileOf(form, 'en', 3);
    refused.add(view);
    const failed = page.waitForResponse(response => response.url().endsWith(view));
    await visit(3);
    await failed;
    // A page that activates at once opens the address as a document. The others stay.
    const count = form === 'build' ? 1 : 2;
    if (form === 'build') await shows('en', 3);
    refused.clear();
    await choose('de');
    await shows('de', form === 'build' ? 3 : 1, count);
    await visit(3);
    await shows('de', 3, count);
  }), 60000);

  test(`${form}: the markup shows its texts without a script`, () => each(form, 'de', async ({
    page, origin, visit, shows,
  }) => {
    await page.goto(origin);
    await shows('en', 1);
    if (form === 'client') return;
    await visit(3);
    await shows('en', 3);
  }, { javaScriptEnabled: false }), 60000);
}

test('a clock, a guard and a language change of the browser use the texts that a page has loaded', async () => {
  const clock = (page, text) => page.getByTestId('clock').filter({ hasText: text }).waitFor();
  await each('live', 'en', async ({ page, origin, visit, shows, tables }) => {
    await page.goto(origin + '/v3');
    await shows('en', 3);
    await clock(page, 'en ltr');
    await visit(4);
    await shows('en', 4);
    const change = tag => page.evaluate(tag => {
      Object.defineProperty(navigator, 'languages', { value: [tag], configurable: true });
      dispatchEvent(new Event('languagechange'));
    }, tag);
    await change('ar');
    await clock(page, 'ar rtl');
    await shows('ar', 4);
    await visit(3);
    await shows('ar', 3);
    // The guard refuses the open page in German.
    await change('de');
    await clock(page, 'de ltr');
    await shows('de', 2);
    expect(new Set(tables('de')).size).toBe(tables('de').length);
  });
  await each('live', 'de', async ({ page, origin, shows, tables }) => {
    await page.goto(origin + '/v3');
    await shows('de', 2);
    await clock(page, 'de ltr');
    expect(tables('en')).toEqual([]);
  });
}, 60000);

test('a shell with one script draws only after its chosen language arrives', () =>
  each('whole', 'de', async ({page, origin, held, asked, shows, choose}) => {
    const table = '/exact-texts/de.json', wait = Promise.withResolvers();
    held.set(table, wait);
    const opening = page.waitForRequest('**' + table);
    await page.goto(origin);
    await opening;
    expect(await page.getByTestId('view').isVisible()).toBe(false);
    wait.resolve();
    await shows('de', 1);
    expect(await page.getByTestId('month').textContent()).toBe('Dezember');
    const files = () => asked.filter(path => path.startsWith('/exact-texts/'));
    expect(files()).toEqual([table]);
    await choose('ar');
    await shows('ar', 1);
    expect(await page.locator('html').getAttribute('dir')).toBe('rtl');
    await choose('de');
    await shows('de', 1);
    expect(files()).toEqual([table, '/exact-texts/ar.json']);
    await page.reload();
    await shows('de', 1);
    expect(files()).toEqual([table, '/exact-texts/ar.json', table]);
  }), 60000);

test('a shell keeps its published label when the opening file is gone', () =>
  each('whole', 'de', async ({page, origin, shows}) => {
    await page.route('**/exact-texts/de.json', route => route.fulfill({status: 404}));
    const failed = page.waitForEvent('console', message => message.text().includes('Exact texts did not load'));
    await page.goto(origin);
    await failed;
    expect(await page.getByTestId('view').isVisible()).toBe(true);
    await shows('en', 1);
  }), 60000);

test('a page without routes redraws the opening text in the browser language', () =>
  each('plain', 'de', async ({ page, origin, asked }) => {
    await page.goto(origin, { waitUntil: 'networkidle' });
    expect(asked).toContain('/exact-texts/de.json');
    expect(await page.locator('html').getAttribute('lang')).toBe('de');
    const button = page.getByTestId('more');
    expect(await button.innerText()).toBe(word('de', 'menu 0'));
    expect(await button.getAttribute('aria-label')).toBe(word('de', 'menu 1'));
  }), 30000);
