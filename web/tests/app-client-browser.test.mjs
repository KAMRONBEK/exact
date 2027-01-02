// The instance of app.ts that `dataActor` keeps on a page: its state, its timers, its sockets and
// what ends them.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { build, CONTRACT, published, source } from './support/app-client.mjs';
import { withPublicationHost } from './route-loading/publication-host.mjs';
import { suiteBrowser } from '../../tools/browser/launch.mjs';

const root = mkdtempSync(join(tmpdir(), 'exact-client-'));
let browser, server, site;
const sockets = [];

function app(name, manifest = {}, files = {}) {
  const dir = join(root, name);
  mkdirSync(dir, { recursive: true });
  const written = {
    'app.contract': CONTRACT,
    'app.ts': source(server.port),
    'app.json': JSON.stringify({
      app: { id: 'org.example.client', name: 'Client' },
      dataActor: { scope: 'session-reset', sources: ['add', 'list', 'hold'] },
      ...manifest,
    }),
    ...files,
  };
  for (const [file, text] of Object.entries(written)) writeFileSync(join(dir, file), text);
  return dir;
}

beforeAll(async () => {
  server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request, server) {
      const path = new URL(request.url).pathname;
      if (path === '/feed') return server.upgrade(request, { headers: { 'Sec-WebSocket-Protocol': 'v1' } }) ? undefined : new Response(null, { status: 400 });
      if (path === '/away') return new Response('<title>Away</title>', { headers: { 'content-type': 'text/html' } });
      const file = Bun.file(join(site, path));
      return new Response(await file.exists() ? file : Bun.file(join(site, 'index.html')));
    },
    websocket: {
      open(socket) { sockets.push(socket); socket.data = { heard: [], code: null }; },
      message(socket, data) { 
        socket.data.heard.push(data);
        // The longest message that a client takes, and a longer one.
        socket.send(data === 'exact' ? 'a'.repeat(1 << 20) : data === 'long' ? 'a'.repeat((1 << 20) + 1) : 'from server');
      },
      close(socket, code) { socket.data.code = code; },
    },
  });
  browser = await suiteBrowser();
});
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
  rmSync(root, { recursive: true, force: true });
});

const live = () => sockets.filter(socket => socket.data.code === null).length;
async function until(what, check) {
  for (const end = Date.now() + 5000; ;) {
    if (await check()) return;
    if (Date.now() > end) throw Error('Timed out: ' + what);
    await Bun.sleep(10);
  }
}

async function open(run, from = browser) {
  sockets.length = 0;
  const context = await from.newContext(), page = await context.newPage();
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const press = name => page.getByRole('button', { name, exact: true }).click();
  const items = () => page.getByTestId('items').textContent();
  // The screen shows what the client holds when a source next returns it.
  const shows = (what, check) => until(what, async () => { await press('Save'); return check(await items()); });
  try {
    await page.goto(server.url.href);
    await run({ page, press, items, shows, errors });
  } finally { await context.close(); }
}

for (const trusted of [false, true]) for (const development of [false, true]) {
  const kind = `${trusted ? 'trusted ' : ''}${development ? 'development' : 'release'}`;
  test(`a ${kind} page keeps one client until navigation is reset`, async () => {
    site = published(app(kind.replace(' ', '-'), trusted ? { modules: ['app-sources'] } : {}), ...(development ? ['--dev'] : []));
    await open(async ({ page, press, items, shows, errors }) => {
      await press('Save');
      await press('Save');
      await until('both rows', async () => await items() === 'milk,milk');
      // A source that `dataActor` does not name has neither this state nor the timers.
      expect(await page.getByTestId('other').textContent()).toBe('0 1 ReferenceError');
      // With app-sources those share one instance. Without it each call has its own.
      await press('Ask');
      await page.getByTestId('other').getByText(`1 ${trusted ? 2 : 1} ReferenceError`).waitFor();

      await page.getByRole('link', { name: 'Open' }).click();
      await page.getByTestId('detail').waitFor();
      await press('Save');
      await until('the rows after a push', async () => await items() === 'milk,milk,milk');
      await page.goBack();

      await press('Refuse');
      await press('Save');
      await until('the rows after a refused reset', async () => (await items()).startsWith('milk,milk,milk,milk'));

      await press('Connect');
      await until('a connection', () => sockets[0]?.data.heard.length === 1);
      expect(sockets[0].data.heard).toEqual(['hello 0']);
      await shows('the message', text => text.includes('from server'));
      sockets[0].close(4001, 'drop');
      await until('a second connection', () => sockets[1]?.data.heard[0] === 'hello 1');
      await shows('the close', text => text.includes('closed 4001'));

      await press('Wait');
      const seen = errors.length;
      await press('Later');
      await press('Leave');
      await until('the new client', async () => await items() === 'after');
      await page.getByTestId('held').getByText('[js:retired]').waitFor();
      await until('the end of the old connection', () => sockets[1].data.code === 1000);
      // The timer of the old client was due after 300 ms.
      await Bun.sleep(400);
      await press('Save');
      await until('no row of the old client', async () => await items() === 'after,milk');
      expect(sockets.length).toBe(2);
      expect(errors.slice(seen)).toEqual([]);

      await press('Every');
      await shows('an interval', text => text.includes('tick,tick') || text.split('tick').length > 3);
      await press('Leave');
      await until('the client without the interval', async () => await items() === 'after');
    });
  }, 30000);
}

const GUARDED = `routes nav:
  notes "/" Notes:
    when signedIn else redirect login
  login "/login" Login

component App:
  state me = "ada" persist
  derive signedIn = me != ""
  mutation saved as shape string
  action connect:
    send saved = add("connect")
  action leave:
    me = ""
    nav = reset(nav, path("login"))
  view:
    main:
      button "Connect" press=connect
      button "Leave" press=leave
      outlet

component Notes:
  view:
    text "Notes"

component Login:
  view:
    text "Sign in"
`;

test('each tab has its own client, and a sign-out ends both', async () => {
  site = published(app('tabs', { dataActor: { scope: 'session-reset', sources: ['add'] } }, { 'app.contract': GUARDED }));
  await open(async ({ page, press }) => {
    const other = await page.context().newPage();
    await other.goto(server.url.href);
    await press('Connect');
    await other.getByRole('button', { name: 'Connect' }).click();
    await until('a connection for each tab', () => live() === 2);
    await press('Leave');
    await other.getByText('Sign in').waitFor();
    await until('no connection', () => live() === 0);
    expect(sockets.map(socket => socket.data.code)).toEqual([1000, 1000]);
  });
}, 15000);

test('an origin without a grant fails inside the client', async () => {
  site = published(app('refused'));
  await open(async ({ press, shows }) => {
    await press('Elsewhere');
    await shows('the reason', text => text.includes(`Add \`net.websocket ws://localhost:${server.port}\` to the grants of app.ts`) && text.includes('closed 1006'));
    expect(sockets.length).toBe(0);
  });
}, 15000);

test('a page that the browser kept has one live connection after the return', async () => {
  site = published(app('kept'));
  const caching = await suiteBrowser('chromium', { needs: ['bfcache'], ignoreDefaultArgs: ['--disable-back-forward-cache'] });
  await open(async ({ page, press, items, shows }) => {
    await press('Save');
    await press('Connect');
    await until('a connection', () => sockets.length === 1);
    await page.evaluate(() => { globalThis.kept = true; });
    await page.goto(server.url.href + 'away');
    await until('no connection while away', () => live() === 0);
    // A page from the cache has no `load` event.
    await page.goBack({ waitUntil: 'commit' });
    expect(await page.evaluate(() => globalThis.kept)).toBe(true);
    await shows('the lost connection', text => text.includes('closed 1006'));
    await until('one connection', () => live() === 1);
    expect(sockets.length).toBe(2);
    expect(await items()).toStartWith('milk');
  }, caching).finally(() => caching.close());
}, 15000);

test('a page that lists its connections admits the granted sockets', async () => {
  const origin = 'https://api.example.com', grant = `net.websocket ws://127.0.0.1:${server.port}`;
  const text = source(server.port).replace(`"${grant}"`, () => `\`${grant}\nnet.websocket wss://*.example.com\nnet.websocket wss:\``);
  site = join(app('policy', { host: { web: { csp: { 'connect-src': [origin] } } } }, { 'app.ts': text }), 'site');
  const built = build(join(root, 'policy'), '--json');
  expect(built.ok, built.text).toBe(true);
  writeFileSync(site + '.json', built.text);
  await withPublicationHost(site, async url => {
    await open(async ({ page, press }) => {
      const answer = await page.goto(url);
      expect(answer.headers()['content-security-policy']).toContain(`connect-src 'self' ${origin} ws://127.0.0.1:${server.port} wss://*.example.com wss:`);
      await press('Connect');
      await until('a connection under the policy', () => sockets[0]?.data.heard.length === 1);
    });
  });
}, 15000);

test('a client stays within the limits of timers, sockets and messages', async () => {
  const address = `ws://127.0.0.1:${server.port}/feed`;
  site = published(app('limits', { dataActor: { scope: 'session-reset', sources: ['tried'] } }, {
    'app.contract': `component App:
  mutation got as shape string
  action ask(what: string):
    send got = tried(what)
  view:
    column:
      text (match got { case some(s) => s, case none => "" }) testId="got"
      button "Timers" press=ask("timers")
      button "Refused" press=ask("refused")
      button "Sockets" press=ask("sockets")
      button "Sends" press=ask("sends")
      button "Wide" press=ask("wide")
      button "Buffer" press=ask("buffer")
      button "Full" press=ask("full")
      button "Receives" press=ask("receives")
`,
    'app.ts': `export const grants = "net.websocket ws://127.0.0.1:${server.port}"
const MIB = 1024 * 1024
// How often \`call\` ran before it threw, and why it did.
function count(call: () => void): string {
  let ran = 0
  try { while (ran < 300) { call(); ran++ } } catch (error) { return ran + " " + (error as Error).message }
  return ran + " without an error"
}
export async function tried(what: string): Promise<string> { return what + ": " + await attempt(what) }
function attempt(what: string): Promise<string> {
  if (what === "timers" || what === "refused") {
    const ids: ReturnType<typeof setTimeout>[] = [], set = () => { ids.push(setTimeout(() => {}, 60000)) }
    let answer = count(set)
    // Its failure takes a turn when no timer is left.
    if (what === "refused") { new WebSocket("ws://localhost:1/"); answer = count(set) }
    ids.forEach((id) => clearTimeout(id))
    return Promise.resolve(answer)
  }
  if (what === "sockets") {
    const open: WebSocket[] = []
    const answer = count(() => { open.push(new WebSocket("${address}", "v1")) })
    open.forEach((socket) => socket.close())
    return Promise.resolve(answer)
  }
  return new Promise((resolve) => {
    const socket = new WebSocket("${address}", "v1"), heard: string[] = []
    const done = (answer: string) => { resolve(answer); socket.close() }
    socket.onerror = (event) => { heard.push((event as unknown as { message: string }).message) }
    socket.onclose = ({ code }) => { resolve(heard.join() + " " + code) }
    socket.onmessage = ({ data }) => { heard.push(String(String(data).length)); if (what === "receives") socket.send("long") }
    socket.onopen = () => {
      if (what === "sends") done(count(() => { socket.send("a".repeat(MIB)); socket.send("a".repeat(MIB + 1)) }))
      else if (what === "wide") done(count(() => { socket.send("\u20ac".repeat(MIB / 2)) }))
      else if (what === "full") {
        for (let i = 0; i < 31; i++) socket.send(new Uint8Array(MIB / 2))
        done(count(() => { socket.send("\u20ac".repeat(MIB / 3)) }))
      }
      else if (what === "buffer") done(count(() => { socket.send(new Uint8Array(MIB)) }))
      else socket.send("exact")
    }
  })
}
`,
  }));
  await open(async ({ page, press }) => {
    for (const [name, answer] of [
      ['Timers', '256 dataActor has 256 timers waiting'],
      ['Refused', '0 dataActor has 256 timers waiting'],
      ['Sockets', '8 dataActor has 8 sockets open'],
      ['Sends', '0 A WebSocket message takes at most 1 MiB'],
      ['Wide', '0 A WebSocket message takes at most 1 MiB'],
      ['Buffer', '16 16 MiB wait to leave this WebSocket'],
      ['Full', '0 16 MiB wait to leave this WebSocket'],
      ['Receives', '1048576,A WebSocket message exceeds 1 MiB 1006'],
    ]) {
      await press(name);
      await page.getByTestId('got').getByText(`${name.toLowerCase()}: ${answer}`).waitFor();
    }
  });
}, 30000);

test('a grant for subdomains or for a scheme admits those addresses alone', async () => {
  const { port } = server, dial = `component App:
  mutation got as shape string
  action ask(url: string):
    send got = dial(url)
  view:
    column:
      text (match got { case some(s) => s, case none => "" }) testId="got"
      button "Below" press=ask("ws://a.b.localhost:${port}/feed")
      button "Itself" press=ask("ws://b.localhost:${port}/feed")
      button "Suffix" press=ask("ws://ab.localhost:${port}/feed")
      button "Unnamed" press=ask("ws://.b.localhost:${port}/feed")
      button "Unnamed twice" press=ask("ws://..b.localhost:${port}/feed")
      button "Gap" press=ask("ws://a..b.localhost:${port}/feed")
      button "Port" press=ask("ws://a.b.localhost:1/feed")
      button "Scheme" press=ask("wss://a.b.localhost:${port}/feed")
`;
  const answers = grant => ({
    'app.contract': dial,
    'app.ts': `export const grants = "net.websocket ${grant}"
export function dial(url: string): Promise<string> {
  return new Promise((resolve) => {
    const socket = new WebSocket(url, "v1")
    socket.onopen = () => { resolve("open " + url); socket.close() }
    socket.onerror = (event) => { resolve((event as unknown as { message: string }).message + " " + url) }
  })
}
`,
  });
  const actor = { dataActor: { scope: 'session-reset', sources: ['dial'] } };
  for (const [name, grant, admitted, refused] of [
    ['below', `ws://*.b.localhost:${port}`, ['Below'], ['Itself', 'Suffix', 'Unnamed', 'Unnamed twice', 'Gap', 'Port', 'Scheme']],
    ['scheme', 'ws:', ['Below', 'Itself', 'Suffix'], ['Unnamed', 'Unnamed twice', 'Gap', 'Scheme']],
  ]) {
    site = published(app('grant-' + name, actor, answers(grant)));
    await open(async ({ page, press }) => {
      for (const [names, answer] of [[admitted, 'open '], [refused, 'Add `net.websocket ']]) for (const name of names) {
        await press(name);
        const url = dial.split(`"${name}" press=ask("`)[1].split('"')[0];
        await until(name, async () => {
          const text = await page.getByTestId('got').textContent();
          return text.startsWith(answer) && text.endsWith(' ' + url);
        });
      }
      expect(sockets.length).toBe(admitted.length);
    });
  }
}, 30000);

const LEAVING = `routes nav:
  home "/" Home

component App:
  state report = ""
  mutation got as shape string
  action start:
    send got = dial()
  action receive(files: Picked[]):
    match first(files)
      case some(file)
        report = file.path
      case none
  action send:
    share(title="Report", files=[report])
  action leave:
    nav = reset(nav, path("home"))
  action save:
    saveFile("report", report, "Tea.pdf")
  view:
    main:
      button "Start" press=start
      button "Leave" press=leave
      input aria-label="Files" type="file" change=receive
      text report testId="report"
      button "Share" press=send
      button "Download" press=save
      outlet

component Home:
  view:
    text "Home"
`;

test('app-sources keeps files beside a client, and an error that ends the client is its last event', async () => {
  const text = `// ${'A longer app.ts than a page without app-sources takes. '.repeat(6000)}
export const grants = "net.websocket ws://127.0.0.1:${server.port}"
const held = new Map<string, File>()
export function dial(): string {
  const heard: string[] = []
  Object.assign(window, { heard })
  for (let i = 0; i < 2; i++) {
    const socket = new WebSocket("ws://127.0.0.1:${server.port}/feed", "v1")
    socket.onopen = () => { heard.push("open") }
    socket.onerror = () => {
      heard.push("error")
      Array.from(document.querySelectorAll("button")).find((button) => button.textContent === "Leave")?.click()
    }
    socket.onclose = () => { heard.push("close") }
  }
  return "dialled"
}
export function pickFiles(files: File[]) {
  return files.map((file) => {
    const path = "app:/data/" + (held.size + 1)
    held.set(path, file)
    return { path, name: file.name, type: file.type, size: file.size }
  })
}
export function shareFiles(paths: string[]) { return paths.map((path) => held.get(path)) }
export function saveFile(path: string, name: string) { Object.assign(window, { saved: [held.get(path)?.size, name] }) }
`;
  site = published(app('saves', { modules: ['app-sources'], dataActor: { scope: 'session-reset', sources: ['dial'] } }, { 'app.contract': LEAVING, 'app.ts': text }));
  await open(async ({ page, press }) => {
    // No headless browser has a share sheet.
    await page.evaluate(() => {
      navigator.canShare = () => true;
      navigator.share = async ({ files }) => { window.shared = files.map(file => file.name); };
    });
    await page.getByLabel('Files').setInputFiles({ name: 'Report.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-') });
    await page.getByTestId('report').getByText('app:/data/1').waitFor();
    await press('Share');
    await page.waitForFunction(() => window.shared);
    expect(await page.evaluate(() => window.shared)).toEqual(['Report.pdf']);
    await press('Download');
    await page.waitForFunction(() => window.saved);
    expect(await page.evaluate(() => window.saved)).toEqual([5, 'Tea.pdf']);

    const opened = () => page.waitForFunction(() => window.heard?.length === 2);
    await press('Start');
    await opened();
    sockets[0].terminate();
    await page.waitForFunction(() => window.heard.includes('error'));
    // The close event follows the error in the same task.
    expect(await page.evaluate(() => window.heard)).toEqual(['open', 'open', 'error']);

    await page.evaluate(() => { window.heard = null; });
    await press('Start');
    await opened();
    await page.evaluate(() => {
      for (const type of ['pagehide', 'pageshow']) dispatchEvent(new PageTransitionEvent(type, { persisted: true }));
    });
    // The first loss ends the client, so the other socket reports nothing.
    expect(await page.evaluate(() => window.heard)).toEqual(['open', 'open', 'error']);
  });
}, 15000);

test('a client that a reset has ended sends no further request', async () => {
  const contract = `routes nav:
  home "/"
component App:
  mutation got as shape string
  action start:
    send got = dial()
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Start" press=start
      button "Leave" press=leave
`;
  const text = `export async function dial(): Promise<string> {
  try { await fetch("/first"); await fetch("/second") } catch (error) { Object.assign(window, { ended: String(error) }) }
  return "done"
}
`;
  site = published(app('fetches', { modules: ['app-sources'], dataActor: { scope: 'session-reset', sources: ['dial'] } }, { 'app.contract': contract, 'app.ts': text }));
  await open(async ({ page, press }) => {
    const first = Promise.withResolvers();
    await page.route('**/first', route => first.resolve(route));
    await press('Start');
    const held = await first.promise;
    await press('Leave');
    await held.fulfill({ body: '' });
    await page.waitForFunction(() => window.ended);
    expect(await page.evaluate(() => window.ended)).toContain('retired');
  });
}, 15000);

test('the build names a source that the web module lacks', () => {
  const trusted = { modules: ['app-sources'], dataActor: undefined }, file = 'modules/web/index.mjs';
  const body = (name, text) => {
    mkdirSync(join(root, name, 'modules/web'), { recursive: true });
    return build(app(name, trusted, { [file]: text }));
  };
  const out = body('lacking', 'export function implementation() { return { add: t => t, list: () => "" }; }');
  expect(out.ok).toBe(false);
  expect(out.text).toContain('App source hold is missing from the object that implementation() returns');
  // Another object may hold the rest.
  expect(body('spread', 'const rest = {}; export const implementation = () => ({ ...rest });').ok).toBe(true);
}, 15000);

test('the build refuses what a client on the web cannot do', () => {
  const words = "export const grants = 'net.websocket local-network'\nexport function add(t: string) { return t }\nexport function list() { return '' }\nexport function hold() { return '' }\nexport function plain() { return '' }";
  const refused = (name, reason, manifest, files) => {
    const out = build(app(name, manifest, files));
    expect(out.ok).toBe(false);
    expect(out.text).toContain(reason);
  };
  const crate = { rust: { module: { package: 'client-logic' } } }, trusted = { modules: ['app-sources'] };
  refused('account', 'or remove auth', { auth: {} });
  refused('crate', 'or remove rust', crate);
  refused('crate-in-page', 'or remove rust', { ...crate, ...trusted });
  mkdirSync(join(root, 'module/modules/web'), { recursive: true });
  refused('module', 'modules/web/index.mjs takes precedence', trusted, { 'modules/web/index.mjs': 'export const implementation = () => ({})' });
  mkdirSync(join(root, 'module-js/modules/web'), { recursive: true });
  refused('module-js', 'modules/web/index.js takes precedence', trusted, { 'modules/web/index.js': 'export const implementation = () => ({})' });
  refused('baked', 'Route `notfound` reaches session source `add`', {}, { 'app.contract': CONTRACT.replace('"/detail/:id" Detail', '"/detail/:id" Detail\n  notfound render=build') });
  refused('network', 'local network', {}, { 'app.ts': words });
  refused('empty-label', 'empty DNS label', {}, { 'app.ts': words.replace('local-network', 'wss://*..a.example') });
  refused('undeclared', 'WebSocket', { dataActor: undefined }, { 'app.ts': words.replace('net.websocket local-network', 'clock').replace("return ''", "return new WebSocket('wss://a.example').url") });
}, 15000);

const watching = `let update: (s: string) => void = () => {}
let stopped = ""
export function list(key: number): AsyncIterableIterator<string> {
  let first = true
  return {
    [Symbol.asyncIterator]() { return this },
    async next(): Promise<IteratorResult<string>> {
      if (first) {
        first = false
        return { done: false, value: "first " + key }
      }
      const value = await new Promise<string>(resolve => { update = resolve })
      return { done: false, value }
    },
    async return() {
      stopped += key
      console.log("unsubscribe " + key)
      update("late")
      return { done: true, value: undefined }
    }
  }
}
export function add(text: string) {
  update(text)
  return "stopped " + stopped
}
`;
const reads = `routes nav:
  home "/" Home
  detail "/detail" Detail

component App:
  state key = 0
  resource items = list(key) when top(nav).name == "home" as shape string else empty()
  mutation saved as shape string
  action save(text: string):
    send saved = add(text)
  action change:
    key = key + 1
  action follow(url: string):
    nav = go(nav, url)
  action leave:
    nav = reset(nav, path("home"))
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      match failure(items):
        some(f):
          text f.message testId="error"
        none:
          text "ok"
      text items testId="items"
      text (match saved { case some(s) => s, case none => "" }) testId="saved"
      button "Send" press=save("second")
      button "Again" press=save("third")
      button "Change" press=change
      button "Leave" press=leave
      outlet

component Home:
  view:
    link "Open" href=path("detail")

component Detail:
  view:
    text "Away"
`;

for (const trusted of [false, true]) {
  test(`an actor iterator follows its resource (app-sources ${trusted})`, async () => {
    const manifest = { dataActor: { scope: 'session-reset', sources: ['list', 'add'] } };
    if (trusted) manifest.modules = ['app-sources'];
    site = published(app('iterator-' + trusted, manifest, { 'app.contract': reads, 'app.ts': watching }));
    const scripts = ['index.html', ...new Bun.Glob('regions/*.js').scanSync(site)]
      .map(file => readFileSync(join(site, file), 'utf8')).join('');
    expect(scripts.includes('$clientReader')).toBe(true);
    expect(scripts.includes('$sourceCall')).toBe(trusted);
    await open(async ({ page, press, items, errors }) => {
      const stops = [];
      page.on('console', line => {
        if (line.text().startsWith('unsubscribe ')) stops.push(line.text());
      });
      const shows = text => until(text, async () => await items() === text);
      await shows('first 0');
      await press('Send');
      await shows('second');
      await press('Again');
      await shows('third');
      await press('Change');
      await shows('first 1');
      await press('Send');
      await shows('second');
      await page.getByText('stopped 0', { exact: true }).waitFor();
      await page.getByRole('link', { name: 'Open' }).click();
      await page.getByText('Away').waitFor();
      await press('Again');
      await page.getByText('stopped 01', { exact: true }).waitFor();
      await page.goBack();
      await shows('first 1');
      await press('Leave');
      expect(await items()).not.toBe('late');
      await press('Send');
      await page.getByText('stopped', { exact: true }).waitFor();
      expect(stops).toEqual(['unsubscribe 0', 'unsubscribe 1', 'unsubscribe 1']);
      expect(await page.getByTestId('error').allTextContents()).toEqual([]);
      await shows('second');
      expect(errors).toEqual([]);
    });
  });
}

test('a paginated actor resource keeps the last yield of each page', async () => {
  site = published(app('iterator-pages', {
    dataActor: { scope: 'session-reset', sources: ['batch'] },
  }, {
    'app.contract': `type Page = { label: string, token: string? }
component App:
  resource feed = batch(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page
  action advance:
    more feed
  view:
    column:
      text feed.map(p => p.label).join(",") testId="items"
      button "More" press=advance
`,
    'app.ts': `export function batch(cursor: string | null) { return loadPage(cursor); }
async function* loadPage(cursor: string | null) {
  yield { label: "loading", token: null };
  yield { label: cursor ?? "first", token: cursor ? null : "second" };
}`,
  }));
  await open(async ({page, press, errors}) => {
    await page.getByText('first', {exact: true}).waitFor();
    await press('More');
    await page.getByText('first,second', {exact: true}).waitFor();
    expect(errors).toEqual([]);
  });
});

for (const [form, source] of [
  ['function', 'export function batch(cursor: string | null) { return { token: null } }'],
  ['next', 'export function batch(cursor: string | null) { return { next: null } }'],
  ['arrow', 'export const batch = (cursor: string | null) => ({ token: null })'],
  ['block', 'export const batch = (cursor: string | null) => { return { token: null } }'],
  ['branches', 'export function batch(cursor: string | null) { if (cursor) return {token:null}; return {token:"b"} }'],
  ['helper', 'function loadPage(cursor: string | null) { return {token:cursor} } export function batch(cursor: string | null) { return loadPage(cursor) }'],
  ['typed', 'type Page = { token: string | null }; export function batch(cursor: string | null): Page { const page = {token:cursor}; return page }'],
]) test('an ordinary actor page omits the page reader, ' + form, () => {
  const site = published(app('pages-reset-' + form, { dataActor: { scope: 'session-reset', sources: ['batch'] } }, {
    'app.contract': `type Page = { token: string? }
routes nav:
  home "/"
  detail "/detail"

component App:
  resource feed = batch(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      text \`\${feed.length} \${top(nav).url}\`
      button "Leave" press=leave
`.replaceAll('token', form === 'next' ? 'next' : 'token'),
    'app.ts': source,
  }));
  const scripts = readdirSync(site, { recursive: true }).filter(name => /\.(html|js)$/.test(name))
    .map(name => readFileSync(join(site, name), 'utf8')).join('\n');
  expect(scripts).toContain('$clientOpen');
  expect(/\$client(Restart|Gates)|pageAgain|pageCursor|pageRead\(|row\.reads/.test(scripts)).toBe(false);
});

test('each screen and each item of a list follows its own iterator', async () => {
  site = published(app('iterator-screen', {
    dataActor: { scope: 'session-reset', sources: ['list', 'add'] },
  }, {
    'app.contract': `routes nav:
  home "/" Home
  chat "/chat/:room" Chat

component App:
  state rooms = ["x"]
  state user = ""
  resource feeds = list(room + user) for room in rooms key=room as shape string
  mutation saved as shape string
  action save(text: string):
    send saved = add(text)
  action more:
    rooms = ["y", "x", "quiet"]
  action open(room: string):
    nav = push(nav, path("chat", room))
  action follow(url: string):
    nav = go(nav, url)
  action leave:
    nav = reset(nav, path("chat", "c"))
  action switch:
    user = "z"
    nav = reset(nav, path("chat", "c"))
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      text feeds.join(" ") testId="items"
      text (match saved { case some(s) => s, case none => "" }) testId="saved"
      button "Open" press=open("a")
      button "Next" press=open("b")
      button "Send" press=save("two")
      button "Again" press=save("three")
      button "More" press=more
      button "Leave" press=leave
      button "Switch" press=switch
      outlet

component Home:
  view:
    text "Home"

component Chat:
  props:
    room: string
  resource feed = list(room) as shape string else empty()
  view:
    text feed testId="feed"
`,
    'app.ts': `const open = new Map<string, (text: string) => void>()
let starts = 0
export function list(room: string): AsyncIterator<string> {
  const id = room + ++starts, ready = room.startsWith("quiet") ? [] : [id]
  let wake = () => {}
  open.set(id, text => { ready.push(id + text); wake() })
  return {
    async next(): Promise<IteratorResult<string>> {
      while (!ready.length) await new Promise<void>(resolve => { wake = resolve })
      return { done: false, value: ready.shift()! }
    },
    async return() {
      open.delete(id)
      console.log("unsubscribe " + id)
      return { done: true, value: undefined }
    }
  }
}
export function add(text: string) {
  for (const push of open.values()) push(text)
  return [...open.keys()].join(",") + " " + text
}
`,
  }));
  await open(async ({ page, press, items, errors }) => {
    const stops = [];
    page.on('console', line => {
      if (line.text().startsWith('unsubscribe ')) stops.push(line.text().slice(12));
    });
    const feed = page.getByTestId('feed').filter({ visible: true });
    const shows = text => feed.getByText(text, { exact: true }).waitFor();
    const lists = text => until(text, async () => await items() === text);
    await lists('x1');
    await press('Open');
    await shows('a2');
    await press('Send');
    await shows('a2two');
    await press('Next');
    await shows('b3');
    await press('Again');
    await shows('b3three');
    await lists('x1three');
    expect(stops).toEqual([]);
    // The covered screen has taken the value too.
    await page.goBack();
    await shows('a2three');
    await until('one unsubscribe', () => stops.length === 1);
    await press('More');
    await lists('y4 x1three ');
    await press('Send');
    await shows('a2two');
    await lists('y4two x1two quiet5two');
    await page.getByText('x1,a2,y4,quiet5 two', { exact: true }).waitFor();
    await page.goBack();
    await page.getByText('Home', { exact: true }).waitFor();
    await until('two unsubscribes', () => stops.length === 2);
    expect(stops).toEqual(['b3', 'a2']);
    await press('Leave');
    // The new client has no value for the last item yet, and the page shows none of the old one.
    await until('a new client', async () => /^y\d x\d $/.test(await items()));
    await press('Send');
    await until('live again', async () => /^y\dtwo x\dtwo quiet\dtwo$/.test(await items()));
    await feed.getByText(/^c\dtwo$/).waitFor();
    // The new client has these four subscriptions alone.
    await page.getByTestId('saved').getByText(/^\w+\d,\w+\d,\w+\d,\w+\d two$/).waitFor();
    expect(stops.length).toBe(5);
    // New arguments in the action of the reset do not keep the old values either.
    await press('Switch');
    await until('another user', async () => /^yz\d+ xz\d+ $/.test(await items()));
    expect(errors).toEqual([]);
  });
}, 15000);

test('a list does not start from the open iterator of another', async () => {
  site = published(app('iterator-peer', {
    dataActor: { scope: 'session-reset', sources: ['list'] },
  }, {
    'app.contract': `component App:
  state rooms: string[] = []
  resource first = list(room) for room in ["x"] key=room as shape string
  resource second = list(room) for room in rooms key=room as shape string
  action more:
    rooms = ["x"]
  view:
    column:
      text \`\${first.join(" ")}, \${second.join(" ")} \${pending(second)}\` testId="items"
      button "More" press=more
`,
    // Only the first call has an answer.
    'app.ts': `let starts = 0
export async function* list(room: string) {
  if (starts++) await new Promise<void>(() => {})
  yield room + starts
  await new Promise<void>(() => {})
}
`,
  }));
  await open(async ({ press, items, errors }) => {
    await until('the first list', async () => await items() === 'x1,  false');
    await press('More');
    await until('the second list', async () => (await items()).endsWith('true'));
    expect(await items()).toBe('x1,  true');
    expect(errors).toEqual([]);
  });
});

test('an iterator must answer an actor resource with its declared shape', () => {
  for (const [name, sources, script, source] of [
    ['outside', ['add'], watching, 'list'],
    ['mutation', ['add', 'list'], watching.replace('return "stopped " + stopped', 'return list(0)'), 'add'],
    ['number', ['list'], 'export async function* list(key: number) { yield key }\nexport function add(text: string) { return text }', 'list'],
  ]) {
    const out = build(app('iterator-' + name, {
      dataActor: { scope: 'session-reset', sources },
    }, { 'app.contract': reads, 'app.ts': script }));
    expect(out.ok).toBe(false);
    expect(out.text).toContain('Check `' + source + '`');
  }
});

test('a rejected read ends its subscription and a completed one keeps the last value', async () => {
  const script = watching.replace('if (first)', `
      if (key === 3) return { done: true, value: undefined }
      if (key === 4) return { done: false, value: 1 as unknown as string }
      if (first)`).replace('return { done: false, value }', `
    if (key === 0) throw Error("lost connection")
    return { done: true, value: undefined }`).replace('return "stopped "', 'return text + " stopped "');
  const manifest = { dataActor: { scope: 'session-reset', sources: ['list', 'add'] } };
  site = published(app('iterator-end', manifest, { 'app.contract': reads, 'app.ts': script }));
  await open(async ({ page, press, items, errors }) => {
    await until('first reply', async () => await items() === 'first 0');
    await press('Send');
    await page.getByTestId('error').getByText(/lost connection/).waitFor();
    await press('Change');
    await until('new subscription', async () => await items() === 'first 1');
    await press('Send');
    await page.getByText('second stopped 0', { exact: true }).waitFor();
    await press('Change');
    await until('after completion', async () => await items() === 'first 2');
    await press('Again');
    await page.getByText('third stopped 0', { exact: true }).waitFor();
    expect(await items()).toBe('first 2');
    await press('Change');
    await page.getByTestId('error').filter({ hasText: 'Stream ended without a reply' }).waitFor();
    await press('Change');
    await page.getByTestId('error').filter({ hasNotText: 'Stream ended without a reply' }).waitFor();
    await press('Send');
    await page.getByText('second stopped 04', { exact: true }).waitFor();
    expect(errors).toEqual([]);
  });
});

test('a mutation ends after the values that were ready before it', async () => {
  site = published(app('iterator-order', { dataActor: { scope: 'session-reset', sources: ['list', 'add'] } }, {
    'app.contract': `component App:
  state saw = ""
  resource items = list() as shape string else empty()
  mutation saved as shape string then look
  action save(kind: string):
    send saved = add(kind)
  action look:
    saw = saw + items + ";"
  view:
    column:
      text items testId="items"
      text saw testId="saw"
      button "Now" press=save("now")
      button "Soon" press=save("soon")
`,
    'app.ts': `const ready: string[] = []
let wake = () => {}, count = 0
export async function* list(): AsyncGenerator<string> {
  for (;;) {
    while (!ready.length) await new Promise<void>(resolve => { wake = resolve })
    yield ready.shift()!
  }
}
function put() { for (let i = 0; i < 3; i++) ready.push("row" + ++count); wake() }
export function add(kind: string): string | Promise<string> {
  if (kind === "now") { put(); return kind }
  return new Promise(resolve => setTimeout(() => { resolve(kind); put() }, 10))
}
`,
  }));
  await open(async ({ page, press }) => {
    const saw = page.getByTestId('saw');
    await press('Now');
    await saw.filter({ hasText: ';' }).waitFor();
    await press('Soon');
    await saw.filter({ hasText: /;.*;/ }).waitFor();
    expect(await saw.textContent()).toBe('row3;row6;');
  });
}, 15000);

// Each client answers once somebody signs in to it. The end of an iterator lets its client's calls
// answer late.
const mailbox = `let person = ""
let waiting: ((name: string) => void)[] = []
function answer(name: string) { for (const go of waiting.splice(0)) go(name) }
export function signIn(name: string) {
  person = name
  answer(name)
  return name
}
function signedIn(but: string): Promise<string> {
  if (person !== but) return Promise.resolve(person)
  return new Promise(resolve => { waiting.push(resolve) })
}
export function profile() { return signedIn("") }
export function mail(folder: number): AsyncIterator<string> {
  let shown = ""
  return {
    async next(): Promise<IteratorResult<string>> {
      shown = await signedIn(shown)
      return { done: false, value: shown + " " + folder }
    },
    async return() {
      answer("late")
      return { done: true, value: undefined }
    }
  }
}
`;
const accounts = `routes nav:
  notes "/" Notes:
    when signedIn else redirect login
  login "/login" Login

component App:
  state me = "ada" persist
  state folder = 1
  state ratio = 0
  derive signedIn = me != ""
  resource inbox = mail(folder) as shape string else empty()
  resource who = profile() as shape string else empty()
  mutation entered as shape string
  action enter(name: string):
    me = name
    send entered = signIn(name)
  action leave:
    me = ""
    nav = reset(nav, path("login"))
  action switch:
    folder = folder + 1
    nav = reset(nav, path("notes"))
  action refuse:
    nav = reset(nav, path("login"))
    ratio = 1 / 0
  view:
    main:
      text \`\${inbox}/\${pending(inbox)}/\${failed(inbox)}\` testId="items"
      text (current(inbox) ? "ready" : "waiting") testId="current"
      text \`\${who}/\${pending(who)}/\${failed(who)}\` testId="who"
      button "Ada" press=enter("ada")
      button "Kit" press=enter("kit")
      button "Leave" press=leave
      button "Switch" press=switch
      button "Refuse" press=refuse
      outlet

component Notes:
  view:
    text "Notes"

component Login:
  view:
    text "Sign in"
`;
const mailing = { dataActor: { scope: 'session-reset', sources: ['signIn', 'profile', 'mail'] } };

for (const engine of ['chromium', 'firefox', 'webkit']) {
  test(`a reset clears what the last person saw and asks the next client (${engine})`, async () => {
    site = published(app('accounts-' + engine, mailing, { 'app.contract': accounts, 'app.ts': mailbox }));
    const other = engine === 'chromium' ? browser : await suiteBrowser(engine);
    await open(async ({ page, press, items, errors }) => {
      const who = () => page.getByTestId('who').textContent();
      const shows = (mail, name) => until(`${mail} and ${name}`, async () => await items() === mail && await who() === name);
      // What the page shows as soon as the action has run.
      const after = name => page.getByRole('button', { name, exact: true }).evaluate(button => {
        button.click();
        return ['items', 'who'].map(id => document.querySelector(`[data-testid=${id}]`).textContent);
      });

      // Both reads wait for a client that has not loaded, and then for one that has.
      let load;
      const loads = new Promise(resolve => { load = resolve; });
      await page.route('**/assets/app.*.mjs', async route => { await loads; await route.continue(); });
      await page.reload();
      await shows('/true/false', '/true/false');
      expect(await after('Switch')).toEqual(['/true/false', '/true/false']);
      load();
      await press('Ada');
      await shows('ada 2/false/false', 'ada/false/false');
      await page.reload();
      await shows('/true/false', '/true/false');
      await press('Switch');
      await press('Kit');
      await shows('kit 2/false/false', 'kit/false/false');

      // A refused turn keeps the client and what it answered.
      expect(await after('Refuse')).toEqual(['kit 2/false/false', 'kit/false/false']);
      await press('Ada');
      await shows('ada 2/false/false', 'kit/false/false');

      // A completed answer is the last person's too.
      const current = () => page.getByTestId('current').textContent();
      expect(await current()).toBe('ready');
      expect(await after('Leave')).toEqual(['/true/false', '/true/false']);
      expect(await current()).toBe('waiting');
      await page.getByText('Sign in', { exact: true }).waitFor();
      await press('Kit');
      await shows('kit 2/false/false', 'kit/false/false');
      // New arguments in the same action do not keep the old value.
      expect(await after('Switch')).toEqual(['/true/false', '/true/false']);
      await press('Ada');
      await shows('ada 3/false/false', 'ada/false/false');

      const second = await page.context().newPage();
      await second.goto(server.url.href);
      await second.getByRole('button', { name: 'Kit' }).click();
      await second.getByTestId('items').getByText('kit 1/false/false').waitFor();
      await press('Leave');
      await second.getByText('Sign in', { exact: true }).waitFor();
      expect(await second.getByTestId('items').textContent()).toBe('/true/false');
      expect(await second.getByTestId('current').textContent()).toBe('waiting');
      expect(errors).toEqual([]);
    }, other).finally(() => other === browser || other.close());
  }, 30000);
}

// An account page that only another tab can sign out.
const fenced = accounts.replace(/  action (leave|switch|refuse):\n(    .*\n)+/g, '').replace(/.*press=(leave|switch|refuse)\n/g, '');
// What the browser sends when another tab clears the storage of the site, on a page whose history
// entry refuses the first change.
const refusedSignOut = page => page.evaluate(() => {
  const update = navigation.updateCurrentEntry;
  let refused = false;
  navigation.updateCurrentEntry = () => {
    navigation.updateCurrentEntry = update;
    refused = true;
    throw new DOMException('Refused', 'SecurityError');
  };
  dispatchEvent(new StorageEvent('storage', { key: null }));
  return [refused, ...['items', 'who'].map(id => document.querySelector(`[data-testid=${id}]`).textContent)];
});

test('a sign-out in another tab clears a page that has no reset of its own', async () => {
  site = published(app('accounts-fence', mailing, { 'app.contract': fenced, 'app.ts': mailbox }));
  await open(async ({ page, press, items }) => {
    await press('Ada');
    await until('the mail', async () => await items() === 'ada 1/false/false');
    // What the browser sends when another tab clears the storage of the site.
    await page.evaluate(() => { dispatchEvent(new StorageEvent('storage', { key: null })); });
    expect(await items()).toBe('/true/false');
    await press('Kit');
    await until('the mail of the next person', async () => await items() === 'kit 1/false/false');
    // A failed history write cannot undo another tab's sign-out.
    expect((await refusedSignOut(page)).slice(0, 2)).toEqual([true, '/true/false']);
    await press('Ada');
    await until('the new subscription', async () => await items() === 'ada 1/false/false');
  });
}, 15000);

test('a refused sign-out from another tab gives a waiting resource no old answer of another', async () => {
  site = published(app('accounts-shared', { dataActor: { scope: 'session-reset', sources: ['signIn', 'mail'] } }, {
    'app.contract': fenced
      .replace('who = profile()', 'who = mail(1) when more')
      .replace('  state ratio', '  state more = false\n  state ratio')
      .replace('  view:', '  action open:\n    more = true\n  view:')
      .replace('      outlet', '      button "More" press=open\n      outlet'),
    // A list that opens after a sign-in waits for the next person.
    'app.ts': mailbox.replace('let shown = ""', 'let shown = person'),
  }));
  await open(async ({ page, press, items }) => {
    const both = async () => [await items(), await page.getByTestId('who').textContent()].join(' ');
    await press('Ada');
    await until('the mail', async () => await items() === 'ada 1/false/false');
    await press('More');
    await until('the second list', async () => await both() === 'ada 1/false/false /true/false');
    expect(await refusedSignOut(page)).toEqual([true, '/true/false', '/true/false']);
    await press('Kit');
    await until('the mail of the next person', async () => await both() === 'kit 1/false/false kit 1/false/false');
  });
}, 15000);

test('a field that takes back a reset keeps the subscription and its value', async () => {
  site = published(app('cancel-reset', { dataActor: { scope: 'session-reset', sources: ['mail', 'signIn', 'batch'] } }, {
    'app.contract': `type Page = { token: string?, name: string }
routes nav:
  home "/"
  detail "/detail"

component App:
  state saved = nav
  state canceled = false
  resource inbox = mail(1) as shape string else empty()
  resource feed = batch(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page
  mutation entered as shape string
  action enter(name: string):
    send entered = signIn(name)
  action visit:
    nav = push(nav, "/detail")
  action leave:
    saved = nav
    nav = reset(nav, "/")
  action cancel:
    canceled = true
    nav = saved
  view:
    column:
      text inbox testId="items"
      text feed.map(page => page.name).join("/") testId="pages"
      text (canceled ? "kept" : top(nav).url) testId="route"
      input blur=cancel aria-label="Draft"
      button "Visit" press=visit
      button "Ada" press=enter("ada")
      button "Kit" press=enter("kit")
      button "Leave" press=leave
`,
    'app.ts': mailbox.replace('answer("late")', 'console.log("unsubscribe")') + `export function batch(cursor: string | null) { return { token: null, name: "page" } }
`,
  }));
  await open(async ({ page, press, items }) => {
    const stops = [];
    page.on('console', line => { if (line.text() === 'unsubscribe') stops.push(line.text()); });
    await press('Ada');
    await until('the mail', async () => await items() === 'ada 1');
    await press('Visit');
    await page.getByLabel('Draft').focus();
    // A keyboard command can leave the field focused until the router commits.
    const shown = await page.getByRole('button', { name: 'Leave' }).evaluate(button => {
      button.click();
      return document.querySelector('[data-testid=items]').textContent;
    });
    expect(await page.getByTestId('route').textContent()).toBe('kept');
    expect(new URL(page.url()).pathname).toBe('/detail');
    expect(shown).toBe('ada 1');
    expect(await page.getByTestId('pages').textContent()).toBe('page');
    await press('Kit');
    await until('the next value', async () => await items() === 'kit 1');
    expect(stops).toEqual([]);
  });
}, 15000);

for (const [what, manifest] of [['on an instance', { dataActor: { scope: 'session-reset', sources: ['session'] } }], ['alone', { dataActor: undefined }]]) {
  test(`a reset asks the source of a guard that app.ts runs ${what}`, async () => {
    site = published(app('guard-source-' + what.split(' ')[0], manifest, {
      'app.contract': `type Session = { name: string }
routes nav:
  tab home "/"
  tab notes "/notes"
    when who.name != "" else redirect home
component App:
  resource who = session() as shape Session else empty()
  resource plain = session() as shape Session else empty()
  action leave:
    nav = reset(nav, "/")
  action open:
    nav = go(nav, "/notes")
  view:
    column navigationKey=\`\${top(nav).id}\`:
      text \`\${who.name}/\${pending(who)}/\${plain.name}\` testId="items"
      button "Leave" press=leave
      button "Notes" press=open
`,
      'app.ts': 'export async function session() { return { name: "ada" } }\n',
    }));
    await open(async ({ page, press, items, errors }) => {
      await until('the answers', async () => await items() === 'ada/false/ada');
      await press('Leave');
      await until('the new answers', async () => await items() === 'ada/false/ada');
      await press('Notes');
      await page.waitForURL('**/notes');
      expect(errors).toEqual([]);
    });
  }, 15000);
}

// Changes the script of a published page to report what it does.
function instrument(site, code, reporting) {
  let found = 0;
  for (const file of readdirSync(site, { recursive: true }).filter(name => /\.(html|m?js)$/.test(name))) {
    const text = readFileSync(join(site, file), 'utf8').replaceAll('integrity', 'unchecked');
    const seen = text.replace(code, () => reporting);
    if (seen !== text) found++;
    writeFileSync(join(site, file), seen);
  }
  expect(found).toBeGreaterThan(0);
}

test('a field that saves a draft during a reset asks each resource once', async () => {
  site = published(app('draft-reset', mailing, {
    'app.contract': `routes nav:
  home "/"
  detail "/detail"

component App:
  state draft = ""
  resource inbox = mail(1) as shape string else empty()
  resource who = profile() as shape string else empty()
  mutation entered as shape string
  action enter(name: string):
    send entered = signIn(name)
  action leave:
    nav = reset(nav, "/")
  action keep:
    draft = "saved"
  view:
    column:
      text inbox testId="items"
      text (draft + top(nav).url) testId="draft"
      text \`\${who}/\${pending(who)}\` testId="who"
      input blur=keep aria-label="Draft"
      button "Ada" press=enter("ada")
      button "Kit" press=enter("kit")
      button "Leave" press=leave
`,
    'app.ts': mailbox,
  }));
  // The page skips a job that a later one replaced, so read the jobs where it starts them.
  instrument(site, 'const jobs=$appPending;', 'const jobs=$appPending;(globalThis.asked??=[]).push(...jobs.map(job=>job[2]));');
  await open(async ({ page, press, items }) => {
    await press('Ada');
    await until('the mail', async () => await items() === 'ada 1');
    await page.getByLabel('Draft').focus();
    const asked = await page.getByRole('button', { name: 'Leave' }).evaluate(button => {
      globalThis.asked = [];
      button.click();
      return globalThis.asked;
    });
    expect(await page.getByTestId('draft').textContent()).toBe('saved/');
    expect(asked).toEqual(['mail', 'profile']);
    expect(await items()).toBe('');
    await press('Kit');
    await until('the next mail', async () => await items() === 'kit 1');
  });
}, 15000);

test('a reset closes a gated iterator and reissues every item if one still waits', async () => {
  site = published(app('reset-family', mailing, {
    'app.contract': `routes nav:
  home "/"

component App:
  state show = true
  state rooms = ["one", "two"]
  resource inbox = mail(1) when show as shape string else empty()
  resource names = profile(room) for room in rooms key=room as shape string
  mutation entered as shape string
  action enter(name: string):
    send entered = signIn(name)
  action leave:
    show = false
    nav = reset(nav, "/")
  action reopen:
    show = true
  view:
    column:
      text inbox testId="items"
      text names.join("/") testId="names"
      button "Reopen" press=reopen
      button "Ada" press=enter("ada")
      button "Kit" press=enter("kit")
      button "Leave" press=leave
`,
    'app.ts': mailbox.replace('function profile() { return signedIn("") }', `async function profile(room: string) {
  const name = await signedIn("")
  return room === "two" && name === "ada" ? signedIn(name) : name
}`),
  }));
  await open(async ({ page, press, items }) => {
    const names = () => page.getByTestId('names').textContent();
    await press('Ada');
    await until('one answer and one waiting', async () => await items() === 'ada 1' && await names() === 'ada/');
    await press('Leave');
    expect(await items()).toBe('');
    await press('Reopen');
    expect(await items()).toBe('');
    await press('Kit');
    await until('both new answers', async () => await names() === 'kit/kit' && await items() === 'kit 1');
  });
}, 15000);

test('a request that needs the live answer waits for the next client after a reset', async () => {
  site = published(app('reset-gate', mailing, {
    'app.contract': `routes nav:
  home "/"

source sender(folder: number) -> string:
  url "http://127.0.0.1:${server.port}/sender/{folder}"

component App:
  state rooms = ["one"]
  resource inbox = mail(1) as shape string else empty()
  resource from = sender(1) when current(inbox) else empty()
  resource names = profile(room) for room in rooms key=room as shape string
  mutation entered as shape string
  action enter(name: string):
    send entered = signIn(name)
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      text (current(inbox) ? inbox + from : "waiting") testId="items"
      text names.join("/") testId="names"
      button "Ada" press=enter("ada")
      button "Kit" press=enter("kit")
      button "Leave" press=leave
`,
    'app.ts': mailbox.replace('function profile()', 'function profile(room: string)'),
  }));
  await open(async ({ page, press, items, errors }) => {
    let asked = 0;
    await page.route('**/sender/1', route => route.fulfill({ json: ` from ${++asked}` }));
    await press('Ada');
    await until('the mail and its sender', async () => await items() === 'ada 1 from 1');
    const shown = await page.getByRole('button', { name: 'Leave' }).evaluate(button => {
      button.click();
      return document.querySelector('[data-testid=items]').textContent;
    });
    expect(shown).toBe('waiting');
    // A request from the reset would arrive before the answer to this one.
    await page.evaluate(() => fetch('/sender/1'));
    expect(asked).toBe(2);
    await press('Kit');
    await until('the next mail and its sender', async () => await items() === 'kit 1 from 3');
    expect(asked).toBe(3);
    expect(errors).toEqual([]);
  });
}, 15000);

test('a reset asks for each item of a list once', async () => {
  const folders = Array.from({ length: 50 }, (_, i) => i + 1);
  site = published(app('reset-many', { dataActor: { scope: 'session-reset', sources: ['mail', 'signIn', 'batch'] } }, {
    'app.contract': `type Page = { token: string?, name: string }
routes nav:
  home "/"

component App:
  state folders = [${folders.join(', ')}]
  resource inboxes = mail(folder) for folder in folders key=folder as shape string
  resource feed = batch(cursor)
    pages cursor: string
    next result => result.token
    limit 1
    as shape Page
  mutation entered as shape string
  action enter(name: string):
    send entered = signIn(name)
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      text inboxes.join("/") testId="items"
      text feed.map(page => page.name).join("/") testId="pages"
      button "Ada" press=enter("ada")
      button "Leave" press=leave
`,
    'app.ts': mailbox + `export function batch(cursor: string | null) { return { token: null, name: "page" } }
`,
  }));
  instrument(site, 'const jobs=$appPending;', 'const jobs=$appPending;(globalThis.asked??=[]).push(...jobs.map(job=>job[2]));');
  await open(async ({ page, press, items }) => {
    await press('Ada');
    await until('every inbox', async () => await items() === folders.map(folder => `ada ${folder}`).join('/'));
    const [asked, pages] = await page.getByRole('button', { name: 'Leave' }).evaluate(button => {
      globalThis.asked = [];
      button.click();
      return [globalThis.asked, document.querySelector('[data-testid=pages]').textContent];
    });
    expect(await items()).toBe('/'.repeat(49));
    expect(asked.filter(source => source === 'mail').length).toBe(50);
    expect(pages).toBe('');
    await until('the page of the next client', async () => await page.getByTestId('pages').textContent() === 'page');
  });
}, 15000);

for (const modules of [[], ['app-sources']]) {
  test(`a prerendered landing page leaves the session actor to the feed (${modules[0] ?? 'ESM'})`, async () => {
    const manifest = { modules, dataActor: { scope: 'session-reset', sources: ['loadFeed'] } };
    const result = build(app('static-landing-' + modules.length, manifest, {
      'app.ts': 'let calls = 0; export async function loadFeed(n: number): Promise<string> { calls++; return "actor reply " + calls + "/" + n }',
      'app.contract': `routes nav:
  tab home "/" render=build Landing
  tab feed "/feed" render=client Feed

component App():
  action pick(name: string):
    nav = select(nav, name)
  view:
    main:
      button "Home" press=pick("home")
      button "Feed" press=pick("feed")
      outlet

component Landing():
  view:
    text "Static landing"

component Feed():
  resource feed = loadFeed(1 + 1) with 1 as shape string
  view:
    text (pending(feed) ? "loading" : current(feed) ? feed : "waiting")
`,
    }), '--json');
    expect(result.ok, result.text).toBe(true);
    writeFileSync(result.site + '.json', result.text);
    await withPublicationHost(result.site, async url => {
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      const requests = [];
      page.on('request', request => requests.push(request.url()));
      try {
        const home = await page.goto(url, { waitUntil: 'networkidle' });
        expect(await home.text()).toContain('Static landing');
        const actorRequests = () => requests.filter(path => path.startsWith(url + 'exact-app-modules/') || path.startsWith(url + 'assets/app.'));
        expect(errors).toEqual([]);
        expect(actorRequests()).toEqual([]);
        const select = name => page.getByRole('button', { name }).dispatchEvent('click', {}, { timeout: 5000 });
        await select('Feed');
        await page.getByText('actor reply 1/2', { exact: true }).waitFor({ timeout: 5000 });
        expect(actorRequests().length).toBeGreaterThan(0);
        await select('Home');
        await page.getByText('Static landing').waitFor({ timeout: 5000 });
        await select('Feed');
        await page.getByText('actor reply 1/2', { exact: true }).waitFor({ timeout: 5000 });
      } finally {
        await page.close();
      }
    });
  }, 15000);
}
