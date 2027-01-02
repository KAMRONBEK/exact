import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { documentFor } from './routes-publication.mjs';

let root, browser;
beforeAll(async () => {
  root = process.env.EXACT_ARRANGEMENT_OUT;
  if (!root) {
    root = await mkdtemp(join(tmpdir(), 'baked-guards-'));
    const cargo = Bun.spawn(['cargo', 'test', '--locked', '-p', 'exact-static-web',
      '--lib', 'app_data::tests::baked_guard_browser_publications', '--', '--ignored', '--exact'], {
      env: { ...process.env, CARGO_INCREMENTAL: '0', EXACT_ARRANGEMENT_OUT: root },
      stdout: 'inherit', stderr: 'inherit',
    });
    expect(await cargo.exited).toBe(0);
  }
  browser = await suiteBrowser();
}, 120_000);

afterAll(async () => {
  await browser?.close();
  if (root && !process.env.EXACT_ARRANGEMENT_OUT) {
    await rm(root, { recursive: true, force: true });
  }
});

async function serve(site) {
  const routes = Bun.file(join(site, 'routes.json'));
  const table = await routes.exists() ? await routes.json() : null;
  return Bun.serve({
    hostname: '127.0.0.1', port: 0,
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (path.startsWith('/regions/') || path.endsWith('.js')) {
        return new Response(Bun.file(join(site, path)));
      }
      const row = table ? documentFor(table, path) : { document: join(path, 'index.html') };
      return new Response(Bun.file(join(site, row.document)), {
        status: row.status ?? 200, headers: { 'Content-Type': 'text/html' },
      });
    },
  });
}

for (const mode of ['release', 'development']) {
  test(`${mode} keeps opposite baked guards across cold entry and navigation`, async () => {
    const server = await serve(join(root, 'guards', mode));
    const live = await browser.newPage();
    const cold = await browser.newPage({ javaScriptEnabled: false });
    const url = path => new URL(path, server.url).href;
    const check = async (page, title) => {
      expect(await page.getByTestId('unavailable').count()).toBe(0);
      const visible = page.locator('[data-testid="available"]:not([inert],[hidden],[inert] *,[hidden] *)');
      expect(await visible.count()).toBe(1);
      expect(await visible.getByTestId('route-title').textContent()).toBe(title);
    };
    try {
      for (const [path, title] of [['/', 'Home'], ['/detail', 'Detail']]) {
        await cold.goto(url(path));
        await check(cold, title);
      }
      await live.goto(url('/'));
      await check(live, 'Home');
      await live.evaluate(() => { window.guardDocument = true; });
      await live.getByTestId('next').click();
      await live.waitForURL(url('/detail'));
      expect(await live.evaluate(() => window.guardDocument)).toBe(true);
      await check(live, 'Detail');
      await live.goBack();
      await live.waitForURL(url('/'));
      expect(await live.evaluate(() => window.guardDocument)).toBe(true);
      await check(live, 'Home');
    } finally {
      await Promise.all([live.close(), cold.close()]);
      server.stop(true);
    }
  });
}

test('a mode token traces when the first authored site is omitted', async () => {
  for (const mode of ['release', 'development']) {
    const server = await serve(join(root, 'guards', mode));
    const page = await browser.newPage();
    const read = () => page.getByTestId('mode').evaluate((node, development) => ({
      gap: getComputedStyle(node).rowGap,
      trace: development ? document.body.sessionHost.styleTrace('mode', 'row_gap')[0] : null,
    }), mode === 'development');
    try {
      await page.goto(server.url.href);
      for (const [value, gap] of [['compact', '4px'], ['roomy', '8px']]) {
        const result = await read();
        expect(result.gap).toBe(gap);
        if (mode === 'development') {
          expect(result.trace.origin.name).toBe('space');
          expect(result.trace.selection.inputs).toEqual([{ kind: 'mode', axis: 'density', value }]);
        }
        if (value === 'compact') await page.getByTestId('roomy').click();
      }
    } finally {
      await page.close();
      server.stop(true);
    }
  }
});

for (const kind of ['routed', 'local']) {
  for (const mode of ['release', 'development']) {
    for (const links of [15, 30, 200]) {
      test(`a ${kind} ${mode} page shows both sides of a condition over ${links} derived values`, async () => {
        const server = await serve(join(root, 'conditions', kind, mode, `${links}`));
        const page = await browser.newPage();
        const shown = '[data-testid="text"]:not([inert] *,[hidden] *)';
        const check = async (width, rows, text, color) => {
          await page.locator(shown, { hasText: text }).waitFor();
          const visible = id => page.locator(`[data-testid="${id}"]:not([inert] *,[hidden] *)`);
          const widths = id => visible(id).evaluateAll(
            all => all.map(one => one.getBoundingClientRect().width));
          for (const id of ['width', 'fixed', 'compared', 'optional']) {
            expect(await widths(id), id).toEqual([width]);
          }
          expect(await widths('row')).toEqual(rows);
          expect(await visible('branch').count()).toBe(width === 120 ? 1 : 0);
          expect(await visible('text').evaluate(one => getComputedStyle(one).color)).toBe(color);
        };
        try {
          await page.goto(new URL('/', server.url).href);
          await check(80, [80, 80], 'no', 'rgb(0, 0, 255)');
          await page.getByTestId('go').click();
          await check(120, [120, 120], 'yes', 'rgb(255, 0, 0)');
        } finally {
          await page.close();
          server.stop(true);
        }
      });
    }
  }
}

for (const count of [4, 40, 400]) {
  test(`both shared tabs change colour with ${count} filter conditions`, async () => {
    const server = await serve(join(root, 'conditions', 'tabs', String(count)));
    const page = await browser.newPage();
    try {
      // Count evaluations of the tab list, including any skipped by the outer test.
      await page.addInitScript(size => {
        const filter = Array.prototype.filter;
        window.tabReads = 0;
        Array.prototype.filter = function (...args) {
          if (this.length === size && this[0] === 0 && this[size - 1] === size - 1) {
            window.tabReads++;
          }
          return filter.apply(this, args);
        };
      }, count);
      await page.goto(new URL('/shop', server.url).href);
      const colours = () => page.getByTestId('tab').evaluateAll(
        tabs => tabs.map(tab => getComputedStyle(tab).color));
      expect(await colours()).toEqual(['rgb(0, 0, 255)', 'rgb(0, 0, 255)']);
      expect(await page.evaluate(() => window.tabReads)).toBe(0);
      await page.getByText('Toggle', { exact: true }).click();
      expect(await colours()).toEqual(['rgb(255, 0, 0)', 'rgb(255, 0, 0)']);
      expect(await page.evaluate(() => window.tabReads)).toBeGreaterThan(0);
    } finally {
      await page.close();
      server.stop(true);
    }
  });
}

for (const mode of ['release', 'development']) {
  for (const links of [14, 30, 90]) {
    test(`two calls of a component each show ${links} derived values in ${mode}`, async () => {
      const server = await serve(join(root, 'conditions', 'component', mode, `${links}`));
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      const each = (id, read) => page.getByTestId(id).evaluateAll(all => all.map(
        one => [one.textContent, one.getBoundingClientRect().width, getComputedStyle(one).color],
      )).then(all => all.map(one => one[read]));
      const check = async (width, color, values) => {
        await page.getByTestId('text').filter({ hasText: values[1] }).first().waitFor();
        expect(await each('text', 0)).toEqual(values);
        expect(await each('text', 2)).toEqual([color, color]);
        expect(await each('width', 1)).toEqual([width, width]);
        expect(await each('optional', 0)).toEqual([`${width}`, `${width}`]);
        expect(await each('branch', 0)).toEqual(width === 120 ? ['open', 'open'] : []);
      };
      const last = 2 ** (links - 1);
      try {
        await page.goto(new URL('/', server.url).href);
        await check(80, 'rgb(0, 0, 255)', ['0', '0']);
        expect(await each('row', 1)).toEqual([80, 80, 80, 80]);
        await page.getByTestId('go').click();
        await check(120, 'rgb(255, 0, 0)', [`${last}`, `${3 * last}`]);
        expect(await each('row', 1)).toEqual([120, 120, 120, 120]);
        await page.getByTestId('keep').last().click();
        await page.getByTestId('kept').filter({ hasText: `${6 * last}` }).waitFor();
        expect(await each('kept', 0)).toEqual(['0', `${6 * last}`]);
        // The trap undoes its own turn, and the page takes the next press.
        await page.getByTestId('fail').last().click();
        await page.getByTestId('keep').first().click();
        await page.getByTestId('kept').filter({ hasText: `${2 * last}` }).first().waitFor();
        expect(await each('kept', 0)).toEqual([`${2 * last}`, `${6 * last}`]);
        expect(errors).toEqual([]);
      } finally {
        await page.close();
        server.stop(true);
      }
    });
  }
}

const dot = '[data-testid="dot"]:not([inert] *,[hidden] *)';
const colors = (page, selector, property) => page.locator(selector).evaluateAll(
  (all, property) => all.map(one => getComputedStyle(one)[property]), property);
const [red, blue, green] = ['rgb(255, 0, 0)', 'rgb(0, 0, 255)', 'rgb(0, 128, 0)'];

for (const mode of ['release', 'development']) {
  test(`a ${mode} page paints what a state in an arm starts with`, async () => {
    const smallest = await serve(join(root, 'starts', 'smallest', mode));
    const kinds = await serve(join(root, 'starts', 'kinds', mode));
    const page = await browser.newPage();
    try {
      await page.goto(smallest.url.href);
      expect(await colors(page, dot, 'fill')).toEqual([red]);
      for (const [path, ink] of [['/', red], ['/shop', blue]]) {
        await page.goto(new URL(path, kinds.url).href);
        const visible = id => `[data-testid="${id}"]:not([inert] *,[hidden] *)`;
        expect(await colors(page, visible('text'), 'color')).toEqual([ink]);
        expect(await colors(page, visible('image'), 'borderTopColor')).toEqual([ink]);
        expect(await colors(page, visible('box'), 'backgroundColor')).toEqual([ink]);
        expect(await colors(page, visible('row'), 'color')).toEqual([red, blue]);
      }
    } finally {
      await page.close();
      smallest.stop(true);
      kinds.stop(true);
    }
  });

  test(`a ${mode} state keeps its start value until its view mounts again`, async () => {
    const server = await serve(join(root, 'starts', 'local', mode));
    const page = await browser.newPage();
    try {
      await page.goto(server.url.href);
      expect(await colors(page, dot, 'color')).toEqual([red]);
      await page.getByTestId('less').click();
      await page.locator(dot, { hasText: '2' }).waitFor();
      expect(await colors(page, dot, 'color')).toEqual([red]);
      await page.getByTestId('leave').click();
      await page.locator(dot).waitFor({ state: 'detached' });
      await page.getByTestId('leave').click();
      await page.locator(dot).waitFor();
      expect(await colors(page, dot, 'color')).toEqual([blue]);
    } finally {
      await page.close();
      server.stop(true);
    }
  });

  test(`a ${mode} reload restores a start value only if the release still has it`, async () => {
    let release = 'routed';
    const sites = Object.fromEntries(await Promise.all(['routed', 'next-release'].map(
      async name => [name, await serve(join(root, 'starts', name, mode))])));
    const page = await browser.newPage();
    // Both releases answer at one origin, as on a host.
    await page.route('**/*', async route => {
      const { pathname } = new URL(route.request().url());
      const response = await fetch(new URL(pathname, sites[release].url));
      await route.fulfill({
        status: response.status,
        contentType: response.headers.get('Content-Type'),
        body: Buffer.from(await response.arrayBuffer()),
      });
    });
    try {
      await page.goto('http://release.test/');
      await page.getByTestId('less').click();
      await page.locator(dot, { hasText: '2' }).waitFor();
      expect(await colors(page, dot, 'color')).toEqual([red]);
      await page.reload();
      await page.locator(dot).waitFor();
      expect(await colors(page, dot, 'color')).toEqual([red]);
      release = 'next-release';
      await page.reload();
      await page.locator(dot).waitFor();
      expect(await colors(page, dot, 'color')).toEqual([green]);
    } finally {
      await page.close();
      for (const site of Object.values(sites)) site.stop(true);
    }
  });
}
