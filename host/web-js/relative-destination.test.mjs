import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, join, resolve } from 'node:path';
import { Readable } from 'node:stream';
import { createApp } from '../../game/new.mjs';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { engineTests } from '../../scripts/coverage.mjs';
import { spawnOwned, stopAll } from '../../scripts/test-children.mjs';
import { generationOf, withGenerationBase } from '../web/generations.mjs';
import { serveBuildTree, serveStatic } from '../web/serve.mjs';
import { cleanURL, leavesApp } from '../web/navigation/urls.js';
import { mountedHref } from './route-pattern.js';

const root = resolve(import.meta.dir, '../..');
const target = resolve(process.env.CARGO_TARGET_DIR ?? join(root, 'target'));
const renderBin = join(target, 'host-dev', process.platform === 'win32' ? 'caltrain-render.exe' : 'caltrain-render');
const engines = ['chromium', 'firefox', 'webkit'];
const engineTest = await engineTests(engines);
const wasmBuildTimeoutMs = 900_000;

// LLP 1038 §3 resolves dot segments from the app root.
const destinations = [
  ['about', 'about', '/about', 'about'],
  ['guide', 'guide/7', '/guide/7', 'guide'],
  ['dot', './about', '/about', 'about'],
  ['up', '../x', '/x', 'destination'],
];
const references = [
  ['fragment', '#help'], ['query', '?tab=b'], ['root', '/about'],
  ['https', 'https://example.invalid/guide'], ['mail', 'mailto:a@example.invalid'],
  ['tel', 'tel:+15550100'], ['network', '//example.invalid/guide'],
];
const schemeLinks = [
  ['https-frag', 'https:#help'],
  ['http-path', 'http:docs.example/help'],
  ['https-path', 'https:/docs.example/help'],
];
const refused = ['refused', 'javascript:alert(1)'];
const links = [...destinations, ...references, ...schemeLinks, refused];
const literal = JSON.stringify;

const fixture = `routes nav
  home "/" render=build activate=idle
    deep "/guide/3" render=build activate=idle
    guide "/guide/:id"
    about "/about" render=build activate=idle
    destination "/x" render=build activate=idle
  notfound

component App
${links.map(([key, href]) => `  state href_${key} = ${literal(href)}`).join('\n')}
  state markdown = ${literal([
    ...links.filter(([key]) => key !== 'refused').map(([key, href]) => `[md-${key}](${href})`),
    '[md-nbsp](<\u00a0#help>)',
    '[md-space-frag](< #help>)',
    '[md-nbsp-slashes](<\u00a0//guide/7>)',
  ].join(' '))}
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=\`\${top(nav).id}\` navigate=follow
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\`
          text e.url testId=\`page-\${e.name}\`
          if e.id == top(nav).id && (e.name == "deep" || e.name == "home")
${links.map(([key, href]) => `            link href=${literal(href)} testId="static-${key}"
              text "static-${key}"
            link href=href_${key} testId="bound-${key}"
              text "bound-${key}"`).join('\n')}
            text
${links.filter(([key]) => key !== 'refused').map(([key, href]) => `              text "run-${key}" href=${literal(href)} testId="run-${key}"
              text " "`).join('\n')}
            link href=" #help" testId="static-space-frag"
              text "static-space-frag"
            link href=${literal('\u00a0//guide/7')} testId="static-nbsp-slashes"
              text "static-nbsp-slashes"
            text markdown markup="markdown" testId="markdown"
            text "Help" id="help"
`;

test('relative destinations use the app root without turning a path into an authority', () => {
  for (const [base, prefix] of [['/', ''], ['/app/', '/app']]) {
    for (const [, href, expected] of destinations) expect(mountedHref(href, base)).toBe(prefix + expected);
    expect(mountedHref('./about?tab=b#help', base)).toBe(prefix + '/about?tab=b#help');
  }
  expect(mountedHref('a/..//other.invalid', '/')).toBe('/.//other.invalid');
  for (const href of [' /./about ', ' #help ', ' ?tab=b ', ' ht\ttps://example.invalid ', '/\\docs.example/guide', '\\\\example.invalid\\guide']) {
    expect(mountedHref(href, '/')).toBe(href);
  }
  expect(cleanURL(' \t\n#he\tlp\r ')).toBe('#help');
  expect(leavesApp(mountedHref('\u00a0//guide/7', '/'))).toBe(false);
  expect(leavesApp(mountedHref('\u00a0https://example.invalid/guide', '/'))).toBe(false);
  expect(leavesApp(' //example.invalid/guide')).toBe(true);
  expect(leavesApp('ht\ttps://example.invalid/guide')).toBe(true);
  for (const href of ['https:#help', 'HTTPS:#help', 'https:/about', 'https:guide/7', 'https:?tab=b']) {
    expect(leavesApp(href, 'https:'), href).toBe(false);
  }
  expect(leavesApp('HTTP:docs.example/help', 'https:')).toBe(true);
  expect(leavesApp('https:/docs.example/help', 'http:')).toBe(true);
  expect(leavesApp('https:#help', 'http:')).toBe(false);
  const padded = 'https://example.invalid/?' + ' '.repeat(32_768) + 'x';
  expect(cleanURL(' \x00' + padded + '\r\n ')).toBe(padded);
  expect(mountedHref(padded, '/')).toBe(padded);
  expect(leavesApp(padded)).toBe(true);
});

mkdirSync(join(root, 'target'), { recursive: true });
const workspace = mkdtempSync(join(root, 'target/relative-destination-'));
afterAll(async () => {
  await stopAll();
  rmSync(workspace, { recursive: true, force: true });
});

async function run(command, args, env = process.env, timeout = 600_000) {
  const child = spawnOwned(command, args, { cwd: root, env, stdio: ['ignore', 'pipe', 'pipe'], timeout });
  const exited = new Promise((ok, no) => {
    child.once('exit', ok);
    child.once('error', no);
  }).finally(() => child.stop(1_000));
  const [status, stdout, stderr] = await Promise.all([
    exited, new Response(Readable.toWeb(child.stdout)).text(), new Response(Readable.toWeb(child.stderr)).text(),
  ]);
  return { status, stdout, stderr };
}

async function build(dir, dist, args) {
  return run(process.execPath, ['host/web/build.mjs', dir, ...args], {
    ...process.env, CARGO_TARGET_DIR: target, EXACT_WEB_DIST: dist,
  }, args.includes('--wasm') ? wasmBuildTimeoutMs : undefined);
}

function writeFixture(dir, base) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'app.json'), literal({
    name: 'Relative destinations',
    app: { id: 'com.exact.caltrain', name: 'Relative destinations', origin: 'https://site.invalid' },
    host: { web: { base } },
  }));
  writeFileSync(join(dir, 'app.contract'), fixture);
}

function anchorAttrs(html) {
  return [...html.matchAll(/<a\b[^>]*>/g)].map(([a]) => [
    / href="([^"]*)"/.exec(a)?.[1] ?? null,
    / target="([^"]*)"/.exec(a)?.[1] ?? null,
    / rel="([^"]*)"/.exec(a)?.[1] ?? null,
  ]);
}

const rootDist = join(workspace, 'js-root'), mountDist = join(workspace, 'js-mount');
const wasmDist = join(workspace, 'wasm');
const builds = [
  { dist: rootDist, base: '/', route: '/guide/3', name: 'deep' },
  { dist: mountDist, base: '/app/', route: '/guide/3', name: 'deep' },
  { dist: rootDist, base: '/', route: '/', name: 'home', generation: true },
  { dist: rootDist, base: '/', route: '/guide/3', name: 'deep', generation: true },
];

async function withPage(engine, config, check) {
  const { dist, generation, wasm, https } = config;
  const dir = generation && !wasm ? dist : mkdtempSync(join(workspace, 'served-'));
  if (dir !== dist) {
    cpSync(dist, dir, { recursive: true });
    if (!generation) rmSync(join(dir, '.exact-build.json'));
  }
  const wasmPrefix = wasm && generation ? `/.exact/gen/${generationOf(dist)}/` : null;
  if (wasmPrefix) {
    const index = join(dir, 'index.html');
    writeFileSync(index, withGenerationBase(readFileSync(index, 'utf8'), generationOf(dist)));
  }
  const serve = wasm ? serveStatic : serveBuildTree;
  const server = createServer((req, res) => {
    if (wasmPrefix && req.url.startsWith(wasmPrefix)) req.url = req.url.slice(wasmPrefix.length - 1);
    serve(dir, req, res).catch(error => res.destroy(error));
  });
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  const localOrigin = `http://127.0.0.1:${server.address().port}`;
  const origin = https ? 'https://site.invalid' : localOrigin;
  const browser = await suiteBrowser(engine);
  const context = await browser.newContext();
  if (https) {
    await context.route('https://site.invalid/**', async route => {
      const request = route.request();
      const url = new URL(request.url());
      const reply = await fetch(localOrigin + url.pathname + url.search, {
        headers: { accept: request.headers().accept ?? '*/*' },
      });
      const headers = Object.fromEntries(reply.headers.entries());
      await route.fulfill({ status: reply.status, headers, body: Buffer.from(await reply.arrayBuffer()) });
    });
  }
  try {
    await check(context, origin);
  } finally {
    await context.close();
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
    if (dir !== dist) rmSync(dir, { recursive: true, force: true });
  }
}

async function verifyLinks(engine, config) {
  const { dist, base, route, name, generation } = config;
  const prefix = base.slice(0, -1), start = prefix + route;
  await withPage(engine, config, async (context, origin) => {
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(origin + start);
    await page.waitForFunction(() => !!globalThis.exact?.ready);
    await page.evaluate(() => exact.ready.then ? exact.ready.then(() => true) : true);
    await page.getByTestId(`page-${name}`).waitFor();
    expect(await page.evaluate(() => document.baseURI)).toBe(
      origin + base + (generation ? `.exact/gen/${generationOf(dist)}/` : ''),
    );
    const link = (group, key) => group === 'md'
      ? page.getByTestId('markdown').getByRole('link', { name: `md-${key}`, exact: true })
      : page.getByTestId(`${group}-${key}`);
    const exactHrefs = await page.locator('#exact-root a').evaluateAll(nodes =>
      nodes.map(a => [a.textContent, a.getAttribute('href'), a.href, a.getAttribute('target'), a.getAttribute('rel')]));
    const byName = new Map(exactHrefs.map(([name, attr, href, target, rel]) => [name, [attr, href, target, rel]]));
    const groups = ['static', 'bound', 'run', 'md'];
    for (const group of groups) {
      for (const [key, , destination] of destinations) {
        expect(byName.get(`${group}-${key}`), `${start} ${group}-${key}`).toEqual([prefix + destination, origin + prefix + destination, null, null]);
      }
      for (const [key, href] of references) {
        expect(byName.get(`${group}-${key}`)?.[0], `${start} ${group}-${key}`).toBe(key === 'root' ? prefix + href : href);
      }
      for (const key of ['https', 'network']) {
        expect(byName.get(`${group}-${key}`)?.slice(2), `${start} ${group}-${key} target/rel`).toEqual(['_blank', 'external noopener']);
      }
      expect(byName.get(`${group}-https-path`), `${start} ${group}-https-path`).toEqual(
        ['https:/docs.example/help', 'https://docs.example/help', '_blank', 'external noopener'],
      );
      expect(byName.get(`${group}-http-path`)?.slice(2), `${start} ${group}-http-path target/rel`).toEqual([null, null]);
    }
    expect(byName.get('md-nbsp'), `${start} md-nbsp`).toEqual([prefix + '/%C2%A0#help', origin + prefix + '/%C2%A0#help', null, null]);
    expect(byName.get('md-space-frag')?.[0], `${start} md-space-frag`).toBe(base === '/' ? ' #help' : '#help');
    expect(byName.get('md-space-frag')?.slice(2), `${start} md-space-frag target/rel`).toEqual([null, null]);
    for (const label of ['md-nbsp-slashes', 'static-nbsp-slashes']) {
      expect(byName.get(label), `${start} ${label}`).toEqual([prefix + '/%C2%A0//guide/7', origin + prefix + '/%C2%A0//guide/7', null, null]);
    }
    for (const group of ['static', 'bound']) expect(await link(group, 'refused').getAttribute('href')).toBeNull();

    await page.evaluate(() => { globalThis.testDocument = true; });
    const sameTabPopups = [];
    context.on('page', p => sameTabPopups.push(p));
    for (const anchor of [link('md', 'space-frag'), link('static', 'space-frag')]) {
      await anchor.click();
      await page.waitForURL(origin + start + '#help');
      expect(await page.evaluate(() => globalThis.testDocument)).toBe(true);
      expect(sameTabPopups).toEqual([]);
      await page.goBack();
      await page.waitForURL(origin + start);
      await page.getByTestId(`page-${name}`).waitFor();
    }
    for (const [i, [key, , path, routeName]] of destinations.entries()) {
      const anchor = link(groups[i], key), to = origin + prefix + path;
      const [popup] = await Promise.all([
        context.waitForEvent('page', { timeout: 10_000 }),
        anchor.click({ modifiers: ['ControlOrMeta'] }),
      ]);
      await popup.waitForURL(to, { timeout: 10_000 });
      await popup.getByTestId(`page-${routeName}`).waitFor({ timeout: 10_000 });
      await popup.close();
      sameTabPopups.length = 0;
      expect(page.url()).toBe(origin + start);

      await anchor.click();
      await page.waitForURL(to);
      const destination = page.getByTestId(`page-${routeName}`);
      await destination.waitFor();
      expect(await destination.textContent()).toBe(path);
      expect(await page.evaluate(() => globalThis.testDocument)).toBe(true);
      await page.goBack();
      await page.waitForURL(origin + start);
      await page.getByTestId(`page-${name}`).waitFor();
    }
    await link('md', 'nbsp-slashes').click();
    await page.waitForURL(origin + prefix + '/%C2%A0//guide/7');
    expect(sameTabPopups).toEqual([]);
    expect(errors).toEqual([]);
  });
}

async function verifySameSchemeFragment(engine, dist, { wasm = false } = {}) {
  await withPage(engine, { dist, https: true, wasm }, async (context, origin) => {
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    await page.goto(origin + '/');
    await page.waitForFunction(() => !!globalThis.exact?.ready);
    await page.evaluate(() => exact.ready.then ? exact.ready.then(() => true) : true);
    await page.evaluate(() => { globalThis.testDocument = true; });
    const link = (group, key) => group === 'md'
      ? page.getByRole('link', { name: `md-${key}`, exact: true })
      : page.getByTestId(`${group}-${key}`);
    const clickFragment = async group => {
      const fragment = link(group, 'https-frag');
      expect(await fragment.evaluate(a => [a.getAttribute('href'), a.href, a.target, a.rel])).toEqual(['https:#help', origin + '/#help', '', '']);
      await fragment.click();
      await page.waitForURL(origin + '/#help');
      expect(await page.evaluate(() => globalThis.testDocument)).toBe(true);
      expect(context.pages().length).toBe(1);
      await page.goBack();
      await page.waitForURL(origin + '/');
    };
    const outside = 'http://docs.example/help';
    await context.route(outside, request => request.fulfill({ contentType: 'text/html', body: '<p>External destination</p>' }));
    const crossScheme = async group => {
      const anchor = link(group, 'http-path');
      expect(await anchor.evaluate(a => [a.href, a.target, a.rel])).toEqual([outside, '_blank', 'external noopener']);
      const [popup] = await Promise.all([page.waitForEvent('popup'), anchor.click()]);
      try {
        await popup.getByText('External destination').waitFor();
        expect(popup.url()).toBe(outside);
        expect(page.url()).toBe(origin + '/');
      } finally { await popup.close(); }
    };
    for (const group of ['static', 'bound', 'run', 'md']) {
      expect(await link(group, 'https-path').evaluate(a => [a.href, a.target, a.rel])).toEqual([origin + '/docs.example/help', '', '']);
      await clickFragment(group);
      await crossScheme(group);
    }
    // Leaving the route unmounts the link, so returning exercises the live writer.
    await page.getByTestId('static-about').click();
    await page.waitForURL(origin + '/about');
    await link('md', 'https-frag').waitFor({ state: 'detached' });
    await page.goBack();
    await page.waitForURL(origin + '/');
    await clickFragment('md');
    await crossScheme('md');
  });
}

describe('JS target', () => {
  beforeAll(async () => {
    for (const [name, base, dist] of [['root', '/', rootDist], ['mount', '/app/', mountDist]]) {
      const dir = join(workspace, name);
      writeFixture(dir, base);
      const { status, stdout, stderr } = await build(dir, dist, ['--render', 'js']);
      expect(status, stdout + stderr).toBe(0);
    }
  }, 600_000);

  test('the JS and Rust renderers write identical anchor link attributes', async () => {
    expect(existsSync(renderBin), 'build the renderer with cargo build --profile host-dev -p caltrain-linux --bin caltrain-render').toBe(true);
    const { status, stdout, stderr } = await run(renderBin, [
      '--plan', join(rootDist, 'app.plan'), '--shell', join(rootDist, 'shell.html'), '--origin', 'https://site.invalid', '/guide/3',
    ]);
    expect(status, stderr).toBe(0);
    const { page } = JSON.parse(stdout);
    const js = anchorAttrs(readFileSync(join(rootDist, 'guide/3/index.html'), 'utf8'));
    expect(js).toContainEqual(['/guide/7', null, null]);
    expect(js).toContainEqual(['/%C2%A0#help', null, null]);
    expect(js).toContainEqual(['/%C2%A0//guide/7', null, null]);
    expect(js).toContainEqual(['https:#help', null, null]);
    expect(js).toContainEqual(['http:docs.example/help', '_blank', 'external noopener']);
    expect(js).toEqual(anchorAttrs(page));
  }, 600_000);

  for (const engine of engines) {
    for (const config of builds) {
      const base = config.generation ? 'generation' : config.base;
      engineTest[engine](`${engine} follows links from ${config.route} with base ${base}`,
        () => verifyLinks(engine, config), 120_000);
    }
    engineTest[engine](`${engine} follows an HTTPS fragment in the same tab`,
      () => verifySameSchemeFragment(engine, rootDist), 120_000);
  }

  engineTest.chromium('built app client-rendered anchors preserve non-relative hrefs (realworld)', async () => {
    const rwDist = join(workspace, 'realworld');
    const { status, stdout, stderr } = await build(join(root, 'apps/realworld'), rwDist, []);
    expect(status, stdout + stderr).toBe(0);
    await withPage('chromium', { dist: rwDist, base: '/', route: '/', name: 'home' }, async (context, origin) => {
      await context.route('https://api.realworld.show/api/**', route => {
        const path = new URL(route.request().url()).pathname;
        if (path === '/api/user') {
          return route.fulfill({ json: { user: { username: 'ada', email: 'ada@example.invalid', bio: '', image: '' } } });
        }
        if (path === '/api/tags') return route.fulfill({ json: { tags: ['exact'] } });
        if (path === '/api/articles' || path === '/api/articles/feed') {
          return route.fulfill({
            json: {
              articles: [{
                slug: 'hello-world', title: 'Hello', description: 'Desc', body: 'Body',
                tagList: ['exact'], createdAt: '2026-01-01T00:00:00Z', updatedAt: '2026-01-01T00:00:00Z',
                favorited: false, favoritesCount: 0, author: { username: 'ada', bio: '', image: '', following: false },
              }],
              articlesCount: 1,
            },
          });
        }
        return route.fulfill({ status: 404, json: {} });
      });
      const readAnchors = page => page.locator('#exact-root a[href]').evaluateAll(nodes =>
        nodes.map(a => [a.dataset.testid ?? '', a.getAttribute('href'), a.getAttribute('target'), a.getAttribute('rel')]));

      const anon = await context.newPage();
      await anon.goto(origin + '/');
      await anon.waitForFunction(() => !!globalThis.exact?.ready);
      await anon.getByTestId('nav-login').waitFor();
      const anonLinks = await readAnchors(anon);
      expect(anonLinks).toContainEqual(['brand', '/', null, null]);
      expect(anonLinks).toContainEqual(['nav-home', '/', null, null]);
      expect(anonLinks).toContainEqual(['nav-login', '/login', null, null]);
      expect(anonLinks).toContainEqual(['nav-register', '/register', null, null]);
      await anon.close();

      const signed = await context.newPage();
      await signed.addInitScript(() => {
        globalThis.__exactSeedStored = (_, secretPrefix) => localStorage.setItem(secretPrefix + 'realworld.jwt', 'fixture');
      });
      await signed.goto(origin + '/');
      await signed.waitForFunction(() => !!globalThis.exact?.ready);
      await signed.getByTestId('nav-editor').waitFor();
      await signed.locator('a[href="/article/hello-world"]').first().waitFor();
      await signed.locator('a[href="/tag/exact"]').first().waitFor();
      const signedLinks = await readAnchors(signed);
      expect(signedLinks).toContainEqual(['nav-editor', '/editor', null, null]);
      expect(signedLinks).toContainEqual(['nav-settings', '/settings', null, null]);
      expect(signedLinks).toContainEqual(['nav-profile', '/profile/ada', null, null]);
      expect(signedLinks.some(([, href, target, rel]) => href === '/?feed=following' && target === null && rel === null)).toBe(true);
      expect(signedLinks.some(([, href, target, rel]) => href === '/article/hello-world' && target === null && rel === null)).toBe(true);
      expect(signedLinks.some(([, href, target, rel]) => href === '/tag/exact' && target === null && rel === null)).toBe(true);
      await signed.close();
    });
  }, 120_000);
});

test('the Wasm build refuses a mount by name', async () => {
  const dir = join(workspace, 'wasm-mounted');
  writeFixture(dir, '/app/');
  const { status, stderr } = await build(dir, wasmDist, ['--wasm']);
  expect(status).not.toBe(0);
  expect(stderr).toContain('host.web.base: the wasm target and native update store require /');
});

describe.skipIf(process.env.EXACT_SLOW_TESTS !== '1')('Wasm target', () => {
  beforeAll(async () => {
    const dir = join(workspace, basename(workspace).toLowerCase());
    createApp(dir, { id: 'com.exact.caltrain' });
    writeFixture(dir, '/');
    writeFileSync(join(dir, 'app.ts'), "export const grants = '';\nexport function answer(): never { throw new Error('no sources'); }\n");
    const { status, stdout, stderr } = await build(dir, wasmDist, ['--wasm']);
    expect(status, stdout + stderr).toBe(0);
  }, wasmBuildTimeoutMs + 10_000);

  for (const engine of engines) {
    for (const config of builds.filter(({ base }) => base === '/')) {
      const base = config.generation ? 'generation' : config.base;
      engineTest[engine](`${engine} follows links from ${config.route} with base ${base}`,
        () => verifyLinks(engine, { ...config, dist: wasmDist, wasm: true }), 120_000);
    }
    engineTest[engine](`${engine} follows an HTTPS fragment in the same tab`,
      () => verifySameSchemeFragment(engine, wasmDist, { wasm: true }), 120_000);
  }
});
