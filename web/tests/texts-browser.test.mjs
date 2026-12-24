import { afterAll, beforeAll, expect, test } from 'bun:test';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { staticPublication } from '../serve/static-publication.mjs';
import { webContentType } from '../serve/serve.mjs';
import { webPublisher } from './support/browser.mjs';

const fixture = join(import.meta.dir, '../../apps/web-fixture/texts');
const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
let browser, work;

beforeAll(async () => {
  browser = await suiteBrowser();
  work = mkdtempSync(join(tmpdir(), 'exact-texts-'));
});
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

function publish(app, name, flags = []) {
  const out = join(work, name);
  const build = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json', ...flags]);
  expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
  writeFileSync(out + '.json', build.stdout);
  const serve = staticPublication(out);
  return Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
    const { found, status } = await serve(new URL(request.url).pathname);
    if (!found) return new Response(null, { status });
    const headers = { 'content-type': webContentType(found.route) };
    if (found.policy) headers['content-security-policy'] = found.policy;
    return new Response(found.body, { status, headers });
  } });
}

const texts = page => page.locator('[data-testid]').allTextContents();

test('only the selected table loads and both labels survive a press', async () => {
  const server = publish(fixture, 'site');
  try {
    for (const [locale, noun, button, table] of [
      ['en-US', 'items', 'Add'],
      ['de-DE', 'Dinge', 'Mehr', 'de'],
      ['de-AT', 'Sachen', 'Add', 'de-AT'],
    ]) {
      const page = await browser.newPage({ locale });
      const requests = [];
      page.on('request', request => {
        if (request.resourceType() === 'fetch') requests.push(new URL(request.url()).pathname);
      });
      try {
        await page.goto(server.url.href);
        await page.getByText('1 ' + noun, { exact: true }).waitFor();
        expect(await texts(page), locale).toEqual(['1 ' + noun, button]);
        await page.getByTestId('run').click();
        expect(await texts(page), locale).toEqual(['2 ' + noun, button]);
        expect(requests, locale).toEqual(table ? ['/exact-texts/' + table + '.json'] : []);
      } finally {
        await page.context().close();
      }
    }
  } finally {
    server.stop(true);
  }
}, 60000);

test('a pending translation leaves the clock and text in the same locale', async () => {
  const app = join(work, 'clock');
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), `component App:
  resource clock = exactTime()
  view:
    column:
      text clock.resolvedLocale testId="locale"
      text t("count", n="2") testId="count"
      text t("__proto__") testId="base"
      text t("constructor") testId="fallback"
`);
  const en = join(app, 'strings/en.json');
  writeFileSync(en, JSON.stringify({
    ...JSON.parse(readFileSync(en)),
    ['__proto__']: 'Label </script>',
    constructor: 'Build',
    count: '{ $n } items \\{n\\}',
  }));
  const server = publish(app, 'clock-site', ['--dev']);
  const page = await browser.newPage({ locale: 'de-DE' });
  const pending = Promise.withResolvers();
  const requests = [];
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/exact-texts/*', async route => {
    const path = new URL(route.request().url()).pathname;
    requests.push(path);
    if (path.endsWith('/de.json')) await pending.promise;
    await route.continue();
  });
  const change = tag => page.evaluate(language => {
    Object.defineProperty(navigator, 'language', { value: language, configurable: true });
    dispatchEvent(new Event('languagechange'));
  }, tag);
  const shown = async (locale, count) => {
    await page.getByText(locale, { exact: true }).waitFor();
    expect(await texts(page)).toEqual([locale, count, 'Label </script>', 'Build']);
  };
  try {
    const started = page.waitForRequest('**/exact-texts/de.json');
    await page.goto(server.url.href);
    await started;
    await shown('en', '2 items {n}');
    await change('de-CH');
    await change('de-AT');
    await shown('de-AT', '2 Sachen');
    pending.resolve();
    await change('DE-de');
    await shown('de', '2 Dinge');
    await change('fr');
    await shown('en', '2 items {n}');
    await change('de-AT');
    await shown('de-AT', '2 Sachen');
    expect(requests).toEqual(['/exact-texts/de.json', '/exact-texts/de-AT.json']);
    expect(errors).toEqual([]);
  } finally {
    pending.resolve();
    await page.context().close();
    server.stop(true);
  }
}, 60000);

test('a literal route activates only when it reads the locale', async () => {
  const app = join(work, 'routes');
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), `routes nav:
  home "/" render=build
  about "/about" render=build

component App:
  view:
    column:
      if top(nav).name == "about":
        text t("add")
      else:
        link href=path("about"):
          text "About"
`);
  const server = publish(app, 'routed');
  const page = await browser.newPage({ locale: 'de-DE' });
  try {
    await page.goto(server.url.href);
    expect(await page.locator('script').count()).toBe(0);
    const { result } = JSON.parse(readFileSync(join(work, 'routed.json')));
    expect(result.static_route_reasons['about/index.html'].slot).toBe('#locale');
    await page.getByText('About').click();
    await page.getByText('Mehr').waitFor();
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

const preference = () => localStorage.getItem('exact:locale:dev.exact.web.texts');

// Wait for the first frame after the response has been parsed, even on a refused turn.
function observeTable(page) {
  return page.evaluate(() => {
    const parse = Response.prototype.json;
    window.settled = new Promise(resolve => {
      Response.prototype.json = async function() {
        const table = await parse.call(this);
        requestAnimationFrame(() => resolve());
        return table;
      };
    });
  });
}

async function picker(name, source, check) {
  const app = join(work, name);
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), source);
  const manifest = join(app, 'app.json');
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest)), lang: 'fr' }));
  const server = publish(app, name + '-site');
  const page = await browser.newPage({ locale: 'en-US' });
  const errors = [], requests = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', request => {
    if (request.resourceType() === 'fetch') requests.push(new URL(request.url()).pathname);
  });
  try {
    await check(page, server.url, requests);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}

test('setLocale commits a choice once, ignores late tables after reset and survives reload', async () => {
  await picker('picker', `component App:
  resource clock = exactTime()
  state invalid = "bad_tag"
  action german:
    setLocale("de-AT")
    setLocale("de-DE")
  action system:
    setLocale("")
  action refused:
    setLocale("de-AT")
    setLocale(invalid)
  view:
    column:
      text t("count", n="1") testId="label"
      button press=german testId="german":
        text t("add")
      text clock.resolvedLocale testId="resolved"
      button "System" press=system
      button "Refused" press=refused
`, async (page, url, requests) => {
    const press = name => page.getByRole('button', { name, exact: true }).click();
    const german = () => page.getByTestId('german').click();
    const shown = async (label, button, locale) => {
      await page.getByText(label, { exact: true }).waitFor();
      expect(await texts(page)).toEqual([label, button, locale]);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe(locale);
    };
    const pending = Promise.withResolvers();
    await page.route('**/exact-texts/de.json', async route => {
      await pending.promise;
      await route.continue();
    });
    try {
      await page.goto(url.href);
      await shown('1 items', 'Add', 'en');
      await page.evaluate(() => {
        window.writes = [];
        const set = Storage.prototype.setItem;
        Storage.prototype.setItem = function(key, value) {
          window.writes.push(value);
          return set.call(this, key, value);
        };
      });
      await observeTable(page);
      await press('Refused');
      expect(await page.evaluate(preference)).toBeNull();
      const started = page.waitForRequest('**/exact-texts/de.json');
      await german();
      await started;
      await german();
      expect(await page.evaluate(() => window.writes)).toEqual(['de-DE']);
      await press('System');
      expect(await page.evaluate(preference)).toBeNull();
      pending.resolve();
      await page.evaluate(() => window.settled);
      await shown('1 items', 'Add', 'en');
      await german();
      await shown('1 Dinge', 'Mehr', 'de');
      expect(requests).toEqual(['/exact-texts/de.json']);
      expect(await page.evaluate(preference)).toBe('de-DE');
      await page.reload();
      await shown('1 Dinge', 'Mehr', 'de');
      await page.evaluate(() => {
        Object.defineProperty(navigator, 'language', { value: 'de-AT' });
        dispatchEvent(new Event('languagechange'));
      });
      await shown('1 Dinge', 'Mehr', 'de');
      await press('System');
      await shown('1 Sachen', 'Add', 'de-AT');
      expect(await page.evaluate(preference)).toBeNull();
      await page.reload();
      await shown('1 items', 'Add', 'en');
    } finally {
      pending.resolve();
    }
  });
}, 60000);

test('a long page without translated labels restores its choice before input', async () => {
  await picker('switch-only', `routes nav:
  home "/" render=build
component App:
  state count = 1
  action change:
    setLocale("de")
  view:
    column:
      button "Switch" press=change
${Array.from({ length: 320 }, (_, i) => `      if count > ${i}:\n        text \`Row ${i} of a long page, now \${count}\``).join('\n')}
`, async (page, url, requests) => {
    await page.addInitScript(() => localStorage.setItem('exact:locale:dev.exact.web.texts', 'de-AT-1901'));
    await page.goto(url.href);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de-AT');
    await page.getByText('Switch').click();
    expect(await page.evaluate(preference)).toBe('de');
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(requests).toEqual([]);
  });
}, 60000);

test('a clock without translated labels follows a valid choice without loading a table', async () => {
  await picker('picker-clock', `component App:
  resource clock = exactTime()
  action change:
    setLocale("DE-ch")
  view:
    column:
      text clock.resolvedLocale
      button "Switch" press=change
`, async (page, url, requests) => {
    await page.addInitScript(() => {
      localStorage.setItem('exact:locale:dev.exact.web.texts', 'de--AT');
    });
    const response = await page.goto(url.href);
    expect((await response.text()).match(/<html lang="([^"]+)"/)?.[1]).toBe('en');
    await page.getByText('en', { exact: true }).waitFor();
    await page.getByText('Switch').click();
    await page.getByText('de', { exact: true }).waitFor();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(requests).toEqual([]);
  });
}, 60000);

test('a picker on the settings route changes the language on the home route', async () => {
  await picker('settings', `routes nav:
  home "/" render=build
  settings "/settings" render=build
component App:
  action change:
    setLocale("de")
  view:
    column:
      text t("add")
      if top(nav).name == "settings":
        button "Switch" press=change
`, async (page, url) => {
    const settings = new URL('/settings', url).href;
    await page.goto(settings);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
    await page.getByText('Switch').click();
    await page.getByText('Mehr').waitFor();
    await page.goto(url.href);
    await page.getByText('Mehr').waitFor();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(await page.getByText('Switch').count()).toBe(0);
    await page.addInitScript(() => {
      Object.defineProperty(window, 'localStorage', { get() { throw new DOMException('Disabled', 'SecurityError'); } });
    });
    await page.goto(settings);
    await page.getByText('Add').waitFor();
    await page.getByText('Switch').click();
    await page.getByText('Mehr').waitFor();
  });
}, 60000);

for (const clock of [true, false]) {
  test(`a failed fetch and refused render retry ${clock ? 'with' : 'without'} a clock`, async () => {
    await picker('retry-' + clock, `component App:
  ${clock ? 'resource clock = exactTime()' : ''}
  state allowed = false
  derive value = 10 / ((${clock ? 'clock.resolvedLocale == "de"' : 't("add") == "Mehr"'} && !allowed) ? 0 : 1)
  action change:
    setLocale("de")
  action allow:
    allowed = true
  view:
    column:
      ${clock ? 'text clock.resolvedLocale testId="locale"' : ''}
      text t("add") testId="label"
      text value.toString()
      button "Switch" press=change
      button "Allow" press=allow
`, async (page, url, requests) => {
      await page.route('**/exact-texts/de.json', route => route.fulfill({ status: 503 }), { times: 1 });
      await page.goto(url.href);
      const failed = page.waitForEvent('console', message => message.text().includes('did not load'));
      const press = () => page.getByText('Switch').click();
      await press();
      await failed;
      expect(await page.evaluate(preference)).toBe('de');
      await observeTable(page);
      await press();
      await page.evaluate(() => window.settled);
      expect(await texts(page)).toEqual(clock ? ['en', 'Add'] : ['Add']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
      await page.getByText('Allow').click();
      expect(await texts(page)).toEqual(clock ? ['de', 'Mehr'] : ['Mehr']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
      expect(requests).toEqual(['/exact-texts/de.json', '/exact-texts/de.json']);
    });
  }, 60000);
}

test('a gated clock publishes a ready language when it opens', async () => {
  await picker('gated', `component App:
  state enabled = false
  resource clock = exactTime() when enabled
  action change:
    setLocale("de")
  action open:
    enabled = true
  view:
    column:
      text clock.resolvedLocale testId="locale"
      text t("add") testId="label"
      button "Switch" press=change
      button "Enable" press=open
`, async (page, url) => {
    await page.goto(url.href);
    await observeTable(page);
    await page.getByText('Switch').click();
    await page.evaluate(() => window.settled);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
    expect(await texts(page)).toEqual(['', 'Add']);
    await page.getByText('Enable').click();
    expect(await texts(page)).toEqual(['de', 'Mehr']);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
  });
}, 60000);

for (const clock of [true, false]) {
  test(`a route guard sees the new language on replay ${clock ? 'with' : 'without'} a clock`, async () => {
    // The mutation selects a shared session. The detail view loads in its own module.
    await picker('redirect-' + clock, `routes nav:
  home "/":
    when allowed else redirect settings
  settings "/settings"
  notfound
type Reply = { ok: bool }
component App:
  ${clock ? 'resource clock = exactTime()' : ''}
  derive allowed = t("add") == "Add"
  mutation saved as shape Reply
  action change:
    setLocale("de")
  view:
    column:
      ${clock ? 'text clock.resolvedLocale testId="locale"' : ''}
      text t("add") testId="label"
      button "Switch" press=change
      if top(nav).name == "settings":
        column:
          text "Detail"
          text "${'x'.repeat(1300)}"
`, async (page, url) => {
      await page.goto(url.href);
      const view = page.waitForRequest('**/regions/*.js');
      await page.getByText('Switch').click();
      await view;
      await page.getByText('Detail').waitFor();
      expect(await texts(page)).toEqual(clock ? ['de', 'Mehr'] : ['Mehr']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    });
  }, 60000);
}

test('a scriptless route keeps the manifest language beside a live picker', async () => {
  await picker('static', `routes nav:
  home "/" render=build
  settings "/settings" render=build
component App:
  action change:
    setLocale("de")
  view:
    column:
      if top(nav).name == "settings":
        button "Switch" press=change
      else:
        text "Accueil"
`, async (page, url) => {
    await page.goto(new URL('/settings', url).href);
    await page.getByText('Switch').click();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    await page.goto(url.href);
    expect(await page.locator('script').count()).toBe(0);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('fr');
  });
}, 60000);

test('a choice made on a request route reaches home during a pending fetch', async () => {
  await picker('request', `routes nav:
  home "/" render=build
  settings "/settings" render=request
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  action change:
    setLocale("de")
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      link href="/":
        text "Home"
      link href="/settings":
        text "Settings"
      if top(nav).name == "home":
        text t("add") testId="label"
      if top(nav).name == "settings":
        button "Switch" press=change
`, async (page, url, requests) => {
    const pending = Promise.withResolvers();
    await page.route('**/exact-texts/de.json', async route => {
      await pending.promise;
      await route.continue();
    });
    try {
      await page.goto(url.href);
      await page.getByText('Settings').click();
      const started = page.waitForRequest('**/exact-texts/de.json');
      await page.getByText('Switch').click();
      await started;
      expect(await page.evaluate(preference)).toBe('de');
      await page.getByText('Home').click();
      await page.getByText('Add', { exact: true }).waitFor();
      pending.resolve();
      await page.getByText('Mehr', { exact: true }).waitFor();
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
      expect(requests).toEqual(['/exact-texts/de.json']);
      await page.reload();
      await page.getByText('Mehr', { exact: true }).waitFor();
    } finally {
      pending.resolve();
    }
  });
}, 60000);
