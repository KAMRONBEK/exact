import {expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {withStaticHandler} from './route-loading/publication-host.mjs';
import {publishedPage, webPublisher, withBrowserApp} from './support/browser.mjs';

const source = (gate, write, parts) => `${parts ? 'use getInfo, DeviceInfo from "local/hardware"\n' : ''}routes nav:
  home "/" render=client
  about "/about/:id" render=client
component App:
  state opened = false
  resource label = load() as shape string${gate}
${write ? '  mutation saved as shape string\n  action keep:\n    send saved = save()\n' : ''}${parts ? '  mutation info as shape DeviceInfo\n  action inspect:\n    send info = getInfo()\n' : ''}  action open:
    opened = true
  view:
    column navigationKey=\`\${top(nav).id}\`:
      if top(nav).name == "home":
        column:
          text "Home"
          text label testId="label"
          button "Open" press=open
${write ? '          button "Keep" press=keep\n' : ''}${parts ? '          button "Inspect" press=inspect\n          box width=300 height=60 gesture="swipe(right)" swiperight=open\n' : ''}          link "About" href=path("about", "us")
      if top(nav).name == "about":
        text "About"
`;
/** A file starts the first publication. An app that writes data starts through an import map. */
const kinds = {
  shell: [{web_routes: {client_shell: true}}, /\/assets\/session\.[^/]*\.js$/],
  split: [{}, /^\/regions\//, true],
};
const own = {script: {type: 'importmap', text: {imports: {site: '/site.mjs'}}}};
const mapped = {'shell with an import map': [{...kinds.shell[0], host: {web: {head: [own]}}}, kinds.shell[1]]};
/** The views of this shell load by themselves. */
const parted = {parts: [{...kinds.shell[0], packages: ['local/hardware']}, kinds.split[1], false, true]};
const hardware = {
  'module.contract': 'type DeviceInfo = {\n  os: string,\n}\n\nmodule:\n  async getInfo() -> DeviceInfo\n',
  'web/index.mjs': "export function implementation() { return {getInfo: async () => ({os: 'web'})}; }",
};

function installHardware(app) {
  mkdirSync(join(app, 'modules/hardware/web'), {recursive: true});
  for (const [name, text] of Object.entries(hardware)) writeFileSync(join(app, 'modules/hardware', name), text);
}

/** Publishes the app and opens it with its startup scripts held. */
async function held(kind, gate, check, address = '', edit = text => text) {
  const [config, startup, write, parts] = {...kinds, ...mapped, ...parted}[kind];
  const root = mkdtempSync(join(tmpdir(), 'exact-startup-modules-')), app = join(root, 'app'), site = join(root, 'site');
  const requests = [], waiting = [], release = Promise.withResolvers(), started = Promise.withResolvers();
  let browser, server;
  try {
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), JSON.stringify({name: 'Labels', app: {id: 'dev.exact.labels', name: 'Labels'}, ...config}));
    if (parts) installHardware(app);
    writeFileSync(join(app, 'label.ts'), 'export const label = "Written by the app";');
    writeFileSync(join(app, 'app.ts'), "import {label} from './label'; export function load() { return label; } export async function save() { return label; }");
    writeFileSync(join(app, 'app.contract'), edit(source(gate, write, parts)));
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site]);
    expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
    server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
      const {pathname} = new URL(request.url);
      requests.push(pathname);
      waiting.splice(0).forEach(resolve => resolve());
      if (startup.test(pathname)) {
        started.resolve();
        await release.promise;
      }
      const file = Bun.file(join(site, pathname === '/' || pathname.startsWith('/about/') ? 'index.html' : pathname));
      return await file.exists() ? new Response(file) : new Response(null, {status: 404});
    }});
    browser = await suiteBrowser();
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(server.url.href + address, {waitUntil: 'commit'});
    await started.promise;
    const modules = (names = /^\/assets\/app\..*\.mjs$/) => requests.filter(path => names.test(path)).sort();
    const arrival = () => new Promise(resolve => waiting.push(resolve));
    await check({page, modules, arrival, release: release.resolve});
    expect(errors).toEqual([]);
  } finally {
    release.resolve();
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}

for (const kind of Object.keys({...kinds, ...mapped})) {
  test(`the modules of app.ts are requested before the startup script arrives: ${kind}`, () =>
    held(kind, '', async ({page, modules, arrival, release}) => {
      while (modules().length < 2) await arrival();
      const early = modules();
      release();
      await page.getByTestId('label').filter({hasText: 'Written by the app'}).waitFor();
      expect(modules()).toEqual(early);
    }), 30000);

  test(`a module that waits for a press is not requested before it: ${kind}`, () =>
    held(kind, ' when opened', async ({page, modules, release}) => {
      await page.getByText('Home', {exact: true}).waitFor();
      release();
      await page.waitForLoadState('networkidle');
      expect(modules()).toEqual([]);
      await page.getByRole('button', {name: 'Open'}).click();
      await page.getByTestId('label').filter({hasText: 'Written by the app'}).waitFor();
      expect(modules()).toHaveLength(2);
    }), 30000);
}

test('the module host, the gesture runtime and its engine are requested before the startup script arrives', () =>
  held('parts', '', async ({page, modules, arrival, release}) => {
    const runtimes = /^\/(exact-(modules|motion)\..*\.mjs|motion\..*\.wasm)$/;
    while (modules(runtimes).length < 3) await arrival();
    const early = modules(runtimes);
    release();
    await page.getByTestId('label').filter({hasText: 'Written by the app'}).waitFor();
    await page.waitForLoadState('networkidle');
    expect(modules(runtimes)).toEqual(early);
  }), 30000);

test('a client shell does not request a module that only another address asks for', () =>
  held('shell', ' when top(nav).name == "home"', async ({page, modules, release}) => {
    release();
    await page.getByText('About', {exact: true}).waitFor();
    await page.waitForLoadState('networkidle');
    expect(modules()).toEqual([]);
  }, 'about/us'), 30000);

const windowed = text => text.replace('component App:', 'type Window = {\n  width: number,\n}\ncomponent App:\n  resource window = exactViewport() as shape Window');
for (const [input, gate, address, edit] of [
  ['the width of the window', ' when window.width < 600', '', windowed],
  ['a route parameter', ' when top(nav).name == "home" || top(nav).params.id != "us"', 'about/us'],
]) test(`a module is not requested when the gate is closed by ${input}`, () =>
  held('shell', gate, async ({page, modules, release}) => {
    release();
    await page.getByText('About', {exact: true}).waitFor();
    await page.waitForLoadState('networkidle');
    expect(modules()).toEqual([]);
  }, address, edit), 30000);

test('a module is not requested when the gate is closed by a stored state', () =>
  held('shell', ' when !opened', async ({page, modules, release}) => {
    release();
    await page.getByTestId('label').filter({hasText: 'Written by the app'}).waitFor();
    await page.getByRole('button', {name: 'Open'}).click();
    const before = modules();
    await page.reload({waitUntil: 'networkidle'});
    await page.getByText('Home', {exact: true}).waitFor();
    expect(modules()).toEqual(before);
  }, '', text => text.replace('state opened = false', 'state opened = false persist')), 30000);

for (const [kind, config] of [
  ['documents', {}],
  ['client shell', kinds.shell[0]],
  ['app-sources and a site import map', {...kinds.shell[0], modules: ['app-sources'], host: {web: {head: [own]}}}],
]) {
  test(`a split app reuses its scripts after editing app.ts (${kind})`, async () => {
    const root = mkdtempSync(join(tmpdir(), 'exact-split-edit-')), site = join(root, 'site');
    const browser = await suiteBrowser();
    try {
      const app = {id: 'dev.exact.labels', name: 'Labels'};
      writeFileSync(join(root, 'app.json'), JSON.stringify({app, ...config}));
      const rows = Array.from({length: 20}, (_, i) => `        text "About line ${i}"`).join('\n');
      writeFileSync(join(root, 'app.contract'), source('', true).replace('        text "About"', rows));
      const publish = label => {
        writeFileSync(join(root, 'app.ts'), `export function load() { return "${label}"; } export async function save() { return load(); }`);
        const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', root, '--out', site, '--json']);
        expect(run.exitCode, run.stdout.toString() + run.stderr.toString()).toBe(0);
        writeFileSync(site + '.json', run.stdout);
        const {regions} = JSON.parse(run.stdout).result;
        expect(regions.data).toBe(true);
        expect(!!regions.client_shell).toBe(!!config.web_routes?.client_shell);
        return [regions.continuation, regions.templates];
      };
      const before = publish('First');
      await withStaticHandler(site, async url => {
        const page = await browser.newPage();
        const open = async label => {
          await page.goto(url);
          await page.getByTestId('label').filter({hasText: label}).waitFor({timeout: 5000});
        };
        await open('First');
        expect(publish('Second')).toEqual(before);
        await open('Second');
      });
    } finally {
      await browser.close();
      rmSync(root, {recursive: true, force: true});
    }
  }, 30000);
}

// Chromium can leave a page without an idle callback until the timeout that it asked for.
const late = '(run, options) => options?.timeout ? setTimeout(run, options.timeout) : 1';
for (const [kind, idle] of [
  ['', 'window.requestIdleCallback'],
  [' without idle callbacks', 'undefined'],
  [' that is never idle', late],
  [' that saves data', 'window.requestIdleCallback'],
]) {
  const saves = kind === ' that saves data', timed = idle === 'undefined' || idle === late;
  test(`a page${kind} ${saves ? 'leaves' : 'downloads'} a lazy import of app.ts before its first use`, async () => {
    await withBrowserApp('lazy-preload', async (app, browser) => {
      writeFileSync(join(app, 'app.json'), JSON.stringify({
        app: { id: 'org.exact.fixture.lazy', name: 'Lazy' },
        modules: ['app-sources'], web_module_preload: ['./action.ts'],
      }));
      writeFileSync(join(app, 'word.ts'), 'export const word = "Done".padEnd(5, "!")');
      writeFileSync(join(app, 'action.ts'), `import { word } from './word'
Object.assign(globalThis, { ran: true })
export const act = () => word`);
      writeFileSync(join(app, 'other.ts'), "import { word } from './word'\nexport const other = () => word + word");
      writeFileSync(join(app, 'app.ts'), `export function load() { return 'Ready' }
export async function run(other: boolean) {
  return other ? (await import('./other')).other() : (await import('./action')).act()
}`);
      writeFileSync(join(app, 'app.contract'), `component App:
  resource label = load() as shape string
  mutation done as shape string
  action act:
    send done = run(false)
  action more:
    send done = run(true)
  view:
    column:
      text label testId="label"
      text match done { case some(x) => x, case none => "" } testId="done"
      button "Act" press=act
      button "More" press=more
`);
      const page = await publishedPage(app, join(app, 'site'), browser, {
        init: `Object.defineProperty(navigator, 'connection', {value: {saveData: ${saves}}});
window.requestIdleCallback = ${idle};`,
      });
      const chunks = () => page.evaluate(() => performance.getEntriesByType('resource')
        .filter(entry => entry.name.includes('/chunk-')).length);
      await page.getByTestId('label').filter({ hasText: 'Ready' }).waitFor();
      if (saves) {
        await page.evaluate(() => new Promise(done => requestIdleCallback(() => setTimeout(done, 100), { timeout: 2000 })));
        expect(await page.locator('link[rel=modulepreload][href*="/chunk-"]').count()).toBe(0);
      } else {
        const links = page.locator('link[rel=modulepreload][href*="/chunk-"]');
        await links.first().waitFor({ state: 'attached' });
        const asked = await links.count();
        expect(await links.evaluateAll(all => all.every(link => link.fetchPriority === 'low'))).toBe(true);
        await page.waitForFunction(count => performance.getEntriesByType('resource')
          .filter(entry => entry.name.includes('/chunk-')).length === count, asked);
        expect(await page.evaluate(() => 'ran' in globalThis)).toBe(false);
        // From the load event. A timer can fire slightly early by this clock.
        const wait = await page.evaluate(() => {
          const entries = type => performance.getEntriesByType(type);
          const chunk = entries('resource').find(entry => entry.name.includes('/chunk-'));
          return chunk.startTime - entries('navigation')[0].loadEventStart;
        });
        expect(wait).toBeGreaterThanOrEqual(timed ? 1900 : 0);
      }
      const before = await chunks();
      await page.getByRole('button', { name: 'Act' }).click();
      await page.getByTestId('done').filter({ hasText: /^Done!$/ }).waitFor();
      expect(await page.evaluate(() => globalThis.ran)).toBe(true);
      expect(await chunks() > before).toBe(saves);
      // The other lazy import stays on demand.
      const used = await chunks();
      await page.getByRole('button', { name: 'More' }).click();
      await page.getByTestId('done').filter({ hasText: 'Done!Done!' }).waitFor();
      expect(await chunks()).toBeGreaterThan(used);
    });
  }, 30000);
}

test('a busy page prepares local packages, sounds and list images and cancels pending work on exit', async () => {
  await withBrowserApp('busy', async (app, browser) => {
    installHardware(app);
    mkdirSync(join(app, 'assets'));
    await Bun.write(join(app, 'assets/tick.wav'), Bun.file(join(import.meta.dir, '../../semantics/corpus/actions/assets/tick.wav')));
    for (const width of [10, 20]) writeFileSync(join(app, `assets/row${width}.svg`),
      `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="10"/>`);
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'org.exact.busy', name: 'Busy'}, packages: ['local/hardware'],
    }));
    writeFileSync(join(app, 'app.contract'), `use getInfo, DeviceInfo from "local/hardware"
sound "assets/tick.wav"
component App:
  state listed = true
  mutation info as shape DeviceInfo
  action inspect:
    playSound("assets/tick.wav")
    send info = getInfo()
  action hide:
    listed = false
  view:
    column:
      button "Inspect" press=inspect
      button "Hide" press=hide
      if listed:
        list listStyle="none" virtualized=true estimated-item-height=200 height=400 overflow-y="auto":
          for n in range(60) key=n:
            column height=200:
              image (n < 8 ? "assets/row10.svg" : "assets/row20.svg") width=10 height=10 alt=""
              text \`\${n}\`
`);
    const site = join(app, 'site');
    const page = await publishedPage(app, site, browser, {
      init: () => {
        window.prepared = () => {
          const asked = file => performance.getEntriesByType('resource').some(entry => entry.name.includes(file));
          return asked('/exact-pkg/local/hardware/') && asked('/row20.') &&
            [...document._exactSounds.buffers.values()].some(buffer => buffer instanceof AudioBuffer);
        };
        if (location.search === '?timer') {
          window.requestIdleCallback = undefined;
          return;
        }
        // No idle periods. Only the deadlines can release these callbacks.
        const pending = window.pending = new Map();
        let next = 0;
        window.requestIdleCallback = (run, options) => {
          pending.set(++next, {run, timeout: options?.timeout});
          return next;
        };
        window.cancelIdleCallback = id => pending.delete(id);
        window.advanceTo = ms => {
          for (const [id, {run, timeout}] of pending) {
            if (timeout <= ms) {
              pending.delete(id);
              run({didTimeout: true, timeRemaining: () => 0});
            }
          }
          return pending.size;
        };
        // A press that comes before the first frame.
        if (location.search === '?early')
          addEventListener('DOMContentLoaded', () => document.dispatchEvent(new Event('keydown')));
      },
    });
    const ready = () => page.waitForFunction(() => pending.size === 3);
    await ready();
    expect(await page.evaluate(async () => {
      dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
      const kept = pending.size;
      // The last scroll can reach the list after the page has closed.
      document.querySelector('[data-k=window-rail]').parentElement.scrollTop = 1200;
      dispatchEvent(new PageTransitionEvent('pagehide'));
      await new Promise(requestAnimationFrame);
      return [kept, pending.size];
    })).toEqual([3, 0]);
    await page.reload();
    await ready();
    expect(await page.evaluate(() => [advanceTo(1999), advanceTo(2000)])).toEqual([3, 0]);
    await page.waitForFunction(() => prepared());
    await page.goto('https://app.test/?timer');
    await page.waitForFunction(() => prepared());

    // A press takes over from the sounds' request, and a list that goes takes its own away.
    await page.goto('https://app.test/');
    await ready();
    await page.getByRole('button', {name: 'Inspect'}).click();
    expect(await page.evaluate(() => pending.size)).toBe(2);
    await page.getByRole('button', {name: 'Hide'}).click();
    await page.waitForFunction(() => pending.size === 1);
    await page.goto('https://app.test/?early');
    await page.waitForFunction(() => pending.size >= 2);
    expect(await page.evaluate(async () => {
      for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
      return pending.size;
    })).toBe(2);

    // Leave during the import, before the session has a module host to destroy.
    await page.route('**/exact-modules.*.mjs', async route => {
      const file = join(site, new URL(route.request().url()).pathname);
      await route.fulfill({contentType: 'text/javascript', body: await Bun.file(file).text() + `
dispatchEvent(new PageTransitionEvent('pagehide'));
requestAnimationFrame(() => window.afterImport = pending.size);`});
    });
    await page.goto('https://app.test/');
    await page.waitForFunction(() => 'afterImport' in window);
    expect(await page.evaluate(() => afterImport)).toBe(0);
    await page.unroute('**/exact-modules.*.mjs');

    // A mount in a frame ends with the frame's page, while the importing page stays.
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', join(site, 'embed'), '--embed']);
    if (build.exitCode !== 0) throw Error(build.stdout.toString() + build.stderr.toString());
    writeFileSync(join(site, 'host.html'), '<!doctype html><iframe width="400" height="600"></iframe>');
    for (const end of ['frame', 'destroy']) {
      await page.goto('https://app.test/host.html');
      await page.evaluate(async () => {
        window.mounted = (await import('/embed/index.js')).mount(document.querySelector('iframe').contentDocument.body);
      });
      await ready();
      expect(await page.evaluate(end => {
        if (end === 'destroy') mounted.destroy();
        else frames[0].dispatchEvent(new PageTransitionEvent('pagehide'));
        return pending.size;
      }, end)).toBe(0);
    }
  });
}, 60000);
