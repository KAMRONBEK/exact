// A small app that lists a route in `web_routes.separate` (LLP 1177.022.000). The home page
// holds none of the listed view. The listed page is a top-level page, so it opens above the home
// page. Following the link fetches it once and keeps the counter, a press while it loads still
// counts, and a failed fetch opens the route as a document. Each document runs under the policy its
// build records.
import assert from 'node:assert/strict';
import {beforeAll, test} from 'bun:test';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {withPublicationHost} from './publication-host.mjs';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';

const rows = name => Array.from({length: 14}, (_, i) => `        text "${name} paragraph ${i}"`).join('\n');
const source = `routes nav:
  home "/" render=build
  admin "/admin" render=build
component App:
  state n = 0
  action inc:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey="main" navigate=follow:
      link href=path("admin") testId="open":
        text "Admin"
      button press=inc testId="count":
        text \`count \${n}\`
      text \`\${depth(nav)} of \${nav.tabs.length}\` testId="depth"
      if top(nav).name == "home":
${rows('HOME-VIEW')}
      if top(nav).name == "admin":
        text "Admin view" testId="admin"
${rows('ADMIN-VIEW')}
`;
// The module that holds the listed view, by its bytes.
const admin = async response => (await response.text()).includes('ADMIN-VIEW');

// `publish` writes the app at a directory beside `work()` and returns where and its regions.
export function listedRouteTests(engines, work, publish) {
  let out, policies;
  beforeAll(() => {
    const app = join(work(), 'listed-app');
    mkdirSync(app);
    writeFileSync(join(app, 'app.contract'), source);
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'test.route.listed', name: 'Listed'}, web_routes: {separate: ['admin']},
    }));
    const site = publish('listed', app);
    out = site.out;
    policies = site.regions.policies;
    assert.ok(!readFileSync(join(out, 'index.html'), 'utf8').includes('ADMIN-VIEW'));
  });

  for (const engine of Object.keys(engines)) {
    const visit = async check => {
      const browser = await suiteBrowser(engine, engines[engine]);
      const context = await browser.newContext();
      try {
        await withPublicationHost(out, async origin => {
          const page = await context.newPage();
          for (const [path, file] of [['', 'index.html'], ['admin', 'admin/index.html']]) {
            await page.route(origin + path, async route => {
              const response = await route.fetch();
              const headers = {...response.headers(), 'content-security-policy': policies[file]};
              await route.fulfill({response, headers});
            });
          }
          await page.goto(origin);
          await page.evaluate(() => { window.sameDocument = true; });
          await page.getByTestId('count').click();
          await page.waitForFunction(() => document.querySelector('[data-testid=count]').textContent === 'count 1');
          await check(page, origin);
        }, {mode: []});
      } finally {
        await context.close();
      }
    };
    const state = page => page.evaluate(() => [location.pathname, window.sameDocument === true,
      document.querySelector('[data-testid=count]').textContent,
      document.querySelector('[data-testid=depth]').textContent]);

    test(`${engine} a listed route is fetched once, and a press while it loads counts`, async () => {
      await visit(async (page, origin) => {
        const views = [], held = Promise.withResolvers(), asked = Promise.withResolvers();
        await page.route('**/regions/*.js', async route => {
          const response = await route.fetch();
          if (await admin(response)) {
            views.push(route.request().url());
            asked.resolve();
            await held.promise;
          }
          await route.fulfill({response});
        });
        await page.getByTestId('open').click();
        await asked.promise;
        await page.getByTestId('count').click();
        held.resolve();
        await page.getByTestId('admin').waitFor();
        assert.deepEqual(await state(page), ['/admin', true, 'count 2', '2 of 1']);
        await page.goBack();
        await page.waitForURL(origin);
        assert.deepEqual(await state(page), ['/', true, 'count 2', '1 of 1']);
        await page.getByTestId('open').click();
        await page.getByTestId('admin').waitFor();
        assert.equal(views.length, 1, views.join(' '));
        assert.deepEqual(await state(page), ['/admin', true, 'count 2', '2 of 1']);
      });
    }, 60000);

    test(`${engine} a listed route that fails to load opens as a document`, async () => {
      await visit(async page => {
        await page.route('**/regions/*.js', async route => {
          const response = await route.fetch();
          await (await admin(response) ? route.abort() : route.fulfill({response}));
        });
        await page.getByTestId('open').click();
        await page.waitForFunction(() => location.pathname === '/admin' && window.sameDocument === undefined);
        await page.getByTestId('admin').waitFor();
        assert.deepEqual(await state(page), ['/admin', false, 'count 0', '2 of 1']);
      });
    }, 60000);
  }
}
