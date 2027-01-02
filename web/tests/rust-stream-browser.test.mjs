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
  return {app, page, errors, shows, press, script: scriptIn(site, 'assets/app.*.mjs').slice(site.length)};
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
  await follows({...site, page: {close() {}}}, 'local/feed.rows: no such row');
  const seen = await page.evaluate(async script => {
    const m = await import(script + '?session');
    const call = (op, ...args) => m['local/feed.' + op](...args);
    const read = async (op, ...args) => {
      const reader = (await call(op, ...args)).getReader();
      const next = async () => (await reader.read()).value;
      return {next, stop: () => reader.cancel()};
    };
    const rows = await read('rows', {first: 0});
    const recent = await read('recent', {first: 0});
    const total = await read('total');
    const first = await total.next();
    await call('add', {count: 5});
    const values = [];
    for (let i = 0; i < 5; i++) values.push(await rows.next());
    const samples = [await recent.next(), await recent.next()];
    const second = await read('rows', {first: 4});
    const two = await call('readers');
    const tail = await second.next();
    await second.stop();
    const one = await call('readers');
    for await (const row of await call('rows', {first: 4})) break;
    const left = await call('readers');
    await call('finish', {how: 'end'});
    const end = await rows.next();
    const refused = await call('rows', {first: -1}).then(r => r.getReader().read()).catch(e => e.message);
    const latest = await total.next();
    await recent.stop();
    await total.stop();
    m['exact:close']();
    return {first, values, samples: samples.map(s => [...s].map(c => c.charCodeAt(0))),
      two, tail, one, left, end, refused, latest};
  }, script);
  expect(seen.values.map(row => row.id)).toEqual([0,1,2,3,4]);
  expect(seen.values[2].note).toBe('é"');
  expect(seen.samples).toEqual([[3,255],[4,255]]);
  expect([seen.first, seen.two, seen.tail.id, seen.one, seen.left, seen.end, seen.refused, seen.latest])
    .toEqual([0,2,4,1,1,undefined,'no such row',5]);
  await page.close();
}, 120_000);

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
  resource broken = ended(42, "infinite") when step == 5 as shape string else empty()
  resource refused = ended(-1, "end") when step == 1 as shape string else empty()
  resource row = latest(40) when step == 2 as shape number else empty()
  resource normal = ended(39, "end") when step == 4 as shape string else empty()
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
  // An invalid wire value ends the opening. Exercise it after the stateful calls.
  await press('Next');
  await shows('ended', "42 -1, the library's work was refused: non-finite number");
  expect([closed.length, errors]).toEqual([1, []]);
  await page.close();
}, 60_000);
