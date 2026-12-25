import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';
import {documentFor} from '../routes-publication.mjs';
import {webPublisher} from './browser.mjs';

const root = resolve(import.meta.dir, '../../..');

function late(html, wait) {
  const at = html.lastIndexOf('<script'), text = new TextEncoder();
  return new ReadableStream({async start(body) {
    body.enqueue(text.encode(html.slice(0, at) + `<!--${' '.repeat(4096)}-->`));
    await wait;
    body.enqueue(text.encode(html.slice(at)));
    body.close();
  }});
}

// Bun keeps this module between files, so each file registers its own hooks here.
export function publishedPages() {
  let browser, dir;
  // While this is a promise, a page gets its last script only after it resolves.
  let scripts = null;
  beforeAll(async () => {
    dir = mkdtempSync(join(tmpdir(), 'exact-published-pages-'));
    browser = await suiteBrowser();
  });
  afterAll(async () => {
    await browser?.close();
    if (dir) rmSync(dir, {recursive: true, force: true});
  });

  function publish(name, source, ...flags) {
    const app = join(dir, name), out = join(app, flags.join('') || 'release');
    mkdirSync(app, {recursive: true});
    copyFileSync(join(root, 'apps/hello/app.json'), join(app, 'app.json'));
    writeFileSync(join(app, 'app.contract'), source);
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app,
      '--out', out, '--json', ...flags], {cwd: root});
    expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
    return {site: out, regions: JSON.parse(build.stdout.toString()).result.regions};
  }

  // Publishes `source` in both modes and runs `check` on the page at `path`. A page may not report
  // an error. A null path lets the check mount the published HTML itself. `files` stand beside it.
  function published(title, name, source, path, check, flags = [], files = {}) {
    test(title, async () => {
      mkdirSync(join(dir, name), {recursive: true});
      for (const [file, text] of Object.entries(files)) writeFileSync(join(dir, name, file), text);
      for (const dev of [false, true]) {
        const {site} = publish(name, source, ...(dev ? ['--dev'] : []), ...flags);
        const routes = Bun.file(join(site, 'routes.json'));
        const table = await routes.exists() ? await routes.json() : [{pattern: '/', document: 'index.html'}];
        const server = path && Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
          const {pathname, search} = new URL(request.url);
          const file = Bun.file(join(site, /\.\w+$/.test(pathname) ? pathname
            : documentFor(table, pathname + search).document));
          if (scripts && file.type.startsWith('text/html')) return new Response(late(await file.text(), scripts), {
            headers: {'content-type': file.type}});
          return await file.exists() ? new Response(file) : new Response(null, {status: 404});
        }});
        const context = await browser.newContext(), page = await context.newPage(), errors = [];
        page.setDefaultTimeout(5000);
        page.on('pageerror', error => errors.push(error.message));
        try {
          if (path) await page.goto(new URL(path, server.url).href);
          await check(page, dev ? 'development' : 'release',
            path ? undefined : await Bun.file(join(site, 'index.html')).text());
          expect(errors).toEqual([]);
        } finally {
          await context.close();
          server?.stop(true);
        }
      }
    }, 120000);
  }
  // Returns the function that lets the scripts through.
  function holdScripts() {
    let start;
    scripts = new Promise(done => { start = done; });
    return () => {
      scripts = null;
      start();
    };
  }
  return {publish, published, holdScripts, newPage: options => browser.newPage(options)};
}

export const text = (page, id) => page.getByTestId(id).textContent();
export const press = (page, name) => page.getByRole('button', {name, exact: true}).click();
export const heading = (page, name) => page.getByRole('heading', {name, exact: true}).waitFor();
export const rows = page => page.getByTestId('row').allTextContents();

// A release gives a route its own file only when that saves enough.
export const prose = Array.from({length: 45}, (_, i) =>
  `        text "Paragraph ${i}, long enough for a route to get a file of its own."`).join('\n');
export const sections = (shared, second) => `
component App:
  state count = 0
  action next:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${shared}
      if top(nav).name == "home":
        h1 "Home"
        link "Second" href="/second"
        button "Next" press=next
        text \`\${count}\` testId="count"
${prose}
      if top(nav).name == "second":
        h1 "Second"
        link "Home" href="/"
        button "Next" press=next
${second}
${prose}
`;
export const requested = `routes nav:
  home "/"
  second "/second" render=request
  notfound render=build
`;
export const tabbed = routes => routes.replace('home', 'tab home').replace('second', 'tab second');
export const doubled = source => source.replace('  action next', '  derive double = count * 2\n  action next');
