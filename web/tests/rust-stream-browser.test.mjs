// A module that declares a stream and answers in Rust (LLP 1172.008.003 D3).
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, cpSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {scriptIn, webPublisher} from './support/browser.mjs';

const fixture = join(import.meta.dir, 'fixtures/rust-stream');
let root, browser;
const servers = [];

beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-rust-stream-'));
  copyFileSync('rust-toolchain.toml', join(root, 'rust-toolchain.toml'));
  browser = await suiteBrowser(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');
}, 120_000);
afterAll(async () => {
  await browser?.close();
  for (const server of servers) server.stop(true);
  if (root) rmSync(root, {recursive: true, force: true});
});

/** Publishes a copy of the fixture, with `files` in it, and opens it. */
async function opened(name, files = {}) {
  const app = join(root, name), site = app + '-site';
  // Cargo's folder in the app is not part of the fixture.
  cpSync(fixture, app, {recursive: true, filter: path => !path.endsWith('/target')});
  for (const [path, text] of Object.entries(files)) writeFileSync(join(app, path), text);
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site]);
  expect(built.exitCode, built.stdout.toString() + built.stderr).toBe(0);
  // A server and no route: WebKit reads a worker's `blob:` address too late while a route stands.
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch({url}) {
    const path = new URL(url).pathname;
    return new Response(Bun.file(join(site, path === '/' ? 'index.html' : path)));
  }});
  servers.push(server);
  const page = await browser.newPage(), errors = [];
  page.setDefaultTimeout(5000);
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(server.url.href);
  const shows = (id, text) => page.getByTestId(id).and(page.getByText(text, {exact: true})).waitFor();
  const press = name => page.getByRole('button', {name}).click();
  return {app, page, errors, shows, press, script: scriptIn(site, 'exact-pkg/local/feed/*.mjs').slice(site.length)};
}

/** Follows a stream and a call of Contract through an error, a cancel and a restart. */
async function follows({page, errors, shows, press}, refusal) {
  await press('Add');
  await shows('count', 'count 3');
  await shows('row', 'row 2');
  await press('Refuse');
  await shows('row', 'failed: ' + refusal);
  await press('Restart');
  await shows('row', 'row 2');
  await press('Toggle');
  await shows('row', 'no row');
  await press('Add');
  await shows('count', 'count 6');
  await press('Toggle');
  await shows('row', 'row 5');
  expect(errors).toEqual([]);
  await page.close();
}

test('Contract reads a stream of a module in Rust while its calls answer', async () => {
  const site = await opened('rust');
  const {page, script} = site;
  await follows({...site, page: {close() {}}}, 'no such row');
  const seen = await page.evaluate(async script => {
    const {implementation} = await import(script);
    const signal = () => new AbortController().signal;
    // What the console hears, and the clocks that run.
    const told = [], clocks = new Set(), {setInterval, clearInterval} = window;
    console.error = text => told.push(text);
    window.setInterval = (...given) => { const id = setInterval(...given); clocks.add(id); return id; };
    window.clearInterval = id => { clocks.delete(id); clearInterval(id); };
    const module = implementation(), call = (name, args = {}) => module[name](args, {signal: signal()});
    /** Reads into `values`, and `ended` tells why it stopped. */
    const read = (name, args) => {
      const abort = new AbortController(), values = [], context = {signal: abort.signal};
      const stream = args ? module[name](args, context) : module[name](context);
      const ended = (async () => { for await (const value of stream) values.push(value); })().then(() => 'end', error => error.message);
      return {values, ended, abort};
    };
    const settled = async read => { await call('readers'); await new Promise(done => setTimeout(done)); return read(); };
    const out = {};
    // One call can send more values than a policy keeps.
    const rows = read('rows', {first: 0}), recent = read('recent', {first: 0}), total = read('total');
    await call('add', {count: 5});
    out.sent = await settled(() => [rows.values.map(row => [row.id, row.note]), recent.values.map(bytes => [...bytes]), [...total.values]]);
    // A cancel runs the provider's hook, and the others go on.
    const second = read('rows', {first: 4});
    out.two = await settled(() => call('readers'));
    second.abort.abort();
    out.cancelled = (await second.ended).includes('abort');
    out.one = await settled(() => call('readers'));
    out.kept = [second.values.length, await call('add', {count: 1}), await settled(() => rows.values.length)];
    // A script that leaves the loop closes the stream too.
    for await (const row of module.rows({first: 5}, {signal: signal()})) { out.left = row.id; break; }
    out.after = await settled(() => call('readers'));
    await call('finish', {how: 'end'});
    out.ended = await rows.ended;
    const refused = read('rows', {first: -1});
    out.refused = await refused.ended;
    const infinite = read('rows', {first: 6});
    await settled(() => 0);
    await call('finish', {how: 'infinite'});
    out.infinite = await infinite.ended;
    // A panic ends the module and with it every stream.
    const last = read('rows', {first: 6});
    out.panic = await call('finish', {how: 'panic'}).catch(error => error.message);
    out.last = [await last.ended, await recent.ended, await read('total').ended];
    const other = implementation(), open = other.total({signal: signal()});
    out.fresh = (await open.next()).value;
    // The page keeps two values for a script that reads slowly.
    const slow = other.recent({first: 0}, {signal: signal()}), begun = slow.next();
    for (let i = 0; i < 5; i++) await other.add({count: 1}, {signal: signal()});
    await other.readers({}, {signal: signal()});
    out.slow = [await begun, await slow.next(), await slow.next()].map(({value}) => value[0]);
    await open.next();
    const waits = open.next().catch(error => error.message);
    other.destroy();
    out.destroyed = await waits;
    out.late = await other.total({signal: signal()}).next().catch(error => error.message);
    // A hook that ends the module without a panic leaves no text, and the last answer is not the reason.
    const third = implementation(), stops = third.recent({first: -1}, {signal: signal()}), left = stops.next();
    await third.add({count: 1}, {signal: signal()});
    await left;
    await stops.return();
    out.stopped = await third.readers({}, {signal: signal()}).catch(error => error.message);
    // Closing a refused stream can trap before the refusal reaches the page.
    const context = {signal: signal()}, message = error => error.message;
    out.open = await implementation().recent({first: -2}, context).next().catch(message);
    // A value that cannot be encoded closes its stream. A trap in that hook ends every reader.
    const broken = implementation(), totals = broken.total(context);
    await totals.next();
    const waiting = totals.next().catch(message);
    const invalid = broken.rows({first: -2}, context).next().catch(message);
    await broken.readers({}, context);
    out.drain = await broken.finish({how: 'infinite'}, context).then(
      () => 'answered',
      async error => [error.message, await invalid, await waiting],
    );
    out.told = told.map(text => /unreachable/i.test(text) ? 'unreachable' : text.split('\n').at(-1));
    // A reader of a module that has ended asks its worker for nothing.
    out.clocks = clocks.size;
    return out;
  }, script);
  expect(seen).toEqual({
    sent: [[[0, null], [1, null], [2, 'é"'], [3, null], [4, null]], [[3, 255], [4, 255]], [0, 5]],
    two: 2, cancelled: true, one: 1, kept: [1, 6, 6], left: 5, after: 1, ended: 'end',
    refused: 'no such row', infinite: 'invalid number in the result',
    panic: 'provider panicked', last: ['provider retired', 'provider retired', 'provider retired'],
    fresh: 0, slow: [0, 3, 4], destroyed: 'provider retired', late: 'provider retired',
    stopped: 'provider retired', open: 'provider panicked',
    drain: ['provider panicked', 'provider retired', 'provider retired'],
    told: ["a provider's bug", 'unreachable', 'unreachable', 'unreachable'], clocks: 0,
  });
  await page.close();
}, 120_000);

test('a script can send the stream while Rust answers the calls', async () => {
  await follows(await opened('script', {'modules/feed/web/index.ts': `import {implementation as rust} from "exact:rust";

export function implementation() {
  const module = rust();
  let count = 0, changed = new EventTarget();
  return {
    ...module,
    async add(args, context) {
      count = await module.add(args, context);
      changed.dispatchEvent(new Event("change"));
      return count;
    },
    async *rows({first}, {signal}) {
      if (first < 0) throw Error("the script has no such row");
      for (let id = first; ; ) {
        for (; id < count; id++) yield {id, note: null};
        await new Promise((done, fail) => {
          changed.addEventListener("change", done, {once: true, signal});
          signal.addEventListener("abort", () => fail(signal.reason), {once: true});
        });
      }
    },
  };
}
`}), 'the script has no such row');
}, 60_000);

test('app.ts reads a stream of a module in Rust', async () => {
  const {app, page, errors, shows, press} = await opened('typescript', {
    'app.ts': `import { add, finish, readers, rows } from "local/feed";

/** Holds each row during another call, and leaves the loop after 40 rows. */
export async function slow(): Promise<string> {
  await add({ count: 20 });
  const ids: number[] = [];
  for await (const { id } of rows({ first: 0 })) {
    if (id === 0) await add({ count: 20 });
    await readers();
    ids.push(id);
    if (ids.length === 40) break;
  }
  return ids.join(" ") + ", readers " + (await readers());
}

/** Reads one row, lets the provider end the stream and says how the loop ended. */
export async function ended(first: number, how: string): Promise<string> {
  const ids: number[] = [];
  try {
    for await (const { id } of rows({ first })) {
      ids.push(id);
      await finish({ how });
    }
  } catch (error) {
    ids.push(-1);
    return ids.join(" ") + ", " + (error as Error).message;
  }
  return ids.join(" ") + ", end";
}

/** Shows each row while the stream is open. */
export async function* latest(first: number) {
  try {
    for await (const { id } of rows({ first })) yield id;
  } finally {
    console.log("latest closed");
  }
}

export async function more(): Promise<number> {
  return add({ count: 3 });
}

export async function open(): Promise<number> {
  return readers();
}
`,
    'app.contract': `component App:
  state step = 0
  mutation total as shape number
  mutation reading as shape number
  resource kept = slow() as shape string else empty()
  resource broken = ended(39, "infinite") when step == 1 as shape string else empty()
  resource refused = ended(-1, "end") when step == 2 as shape string else empty()
  resource row = latest(40) when step == 3 as shape number else empty()
  resource normal = ended(39, "end") when step == 5 as shape string else empty()
  action next:
    step = step + 1
  action push:
    send total = more()
  action count:
    send reading = open()
  view:
    column:
      text \`\${kept}\` testId="kept"
      text \`\${normal}\${broken}\${refused}\` testId="ended"
      text (failed(row) ? "failed" : current(row) ? \`row \${row}\` : "no row") testId="row"
      text \`total \${total ?? 0}\` testId="total"
      text \`readers \${reading ?? -1}\` testId="readers"
      button "Next" press=next
      button "Push" press=push
      button "Count" press=count
`,
  });
  // Phones take the same source.
  for (const host of ['ios', 'android']) {
    const checked = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), 'check', host, app]);
    expect(checked.exitCode, checked.stdout.toString() + checked.stderr).toBe(0);
  }
  const closed = [];
  page.on('console', line => { if (line.text() === 'latest closed') closed.push(1); });
  // `lossless(2)` drops none of the 20 rows that each call sends.
  await shows('kept', Array.from({length: 40}, (_, id) => id).join(' ') + ', readers 0');
  await press('Next');
  await shows('ended', '39 -1, invalid number in the result');
  await press('Next');
  await shows('ended', '-1, no such row');
  await press('Next');
  await press('Count');
  await shows('readers', 'readers 1');
  await press('Push');
  await shows('row', 'row 42');
  // Leaving the resource at a pending read ends the provider's stream.
  await press('Next');
  await shows('row', 'no row');
  await press('Count');
  await shows('readers', 'readers 0');
  // Rows that wait when the provider ends the stream still arrive.
  await press('Next');
  await shows('ended', '39 40 41 42, end');
  expect([closed.length, errors]).toEqual([1, []]);
  await page.close();
}, 60_000);
