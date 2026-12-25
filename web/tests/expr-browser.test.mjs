// Compare the expression, math and day-label pages with the hostless engine on the
// same rows. EXACT_EXPR_RECORD=1 records only the original expression page's
// hash and texts in web/tests/expr-chrome.json.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';

import {fixtureReady} from './support/browser.mjs';
import {compare} from './support/math.mjs';
const root = resolve(import.meta.dir, '../..');
let browser, session, server, temp, data, version;

const send = (method, params = {}) => browser.cdp.send(method, params, session);
const evaluate = async expression => {
  const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
  return result.result.value;
};

const texts = `Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e=>[e.dataset.testid,e.textContent]))`;

async function show(html, ids = data.ids) {
  server?.stop(true);
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: request => new URL(request.url).pathname === '/rows'
    ? new Response(data.rows, { headers: { 'content-type': 'application/json' } })
    : new Response(html.replaceAll('https://expr.example', `http://127.0.0.1:${server.port}`), { headers: { 'content-type': 'text/html' } }) });
  const url = `http://127.0.0.1:${server.port}/`;
  await send('Page.navigate', { url });
  await fixtureReady({evaluate}, 'expressions', `location.href === ${JSON.stringify(url)} && Object.keys(${texts}).length>=${ids.length}`);
  return evaluate(texts);
}

beforeAll(async () => {
  temp = mkdtempSync(resolve(tmpdir(), 'exact-expr-'));
  const out = resolve(temp, 'cases.json');
  const cargo = Bun.spawnSync(['cargo', 'test', '-q', '-p', 'exact-static-web', '--lib', 'expr_cases_for_the_browser', '--', '--ignored'],
    { cwd: root, env: { ...process.env, EXACT_EXPR_CASES: out }, stdout: 'inherit', stderr: 'inherit' });
  if (cargo.exitCode !== 0) throw new Error('the expression cases did not build');
  data = JSON.parse(readFileSync(out, 'utf8'));
  if (!process.env.CHROME && process.platform === 'darwin') process.env.CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
  const { cdpBrowser } = await import('../../tools/browser/launch.mjs');
  browser = await cdpBrowser();
  ({ sessionId: session } = await browser.page('about:blank'));
  version = (await browser.cdp.send('Browser.getVersion')).product;
  await send('Page.enable');
}, 180000);

afterAll(async () => {
  server?.stop(true);
  await browser?.close();
  if (temp) rmSync(temp, { recursive: true, force: true });
});

const differences = found => data.ids.filter(id => found[id] !== data.engine[id])
  .map(id => `${id}: Chrome shows ${JSON.stringify(found[id] ?? 'missing')}, the runner ${JSON.stringify(data.engine[id])}`);

test('every lowered expression row presents in Chrome what the runner presents', async () => {
  const found = await show(data.html);
  const failures = differences(found);
  console.info(`expressions: ${data.ids.length} ids, ${failures.length} differ; ${version}`);
  if (process.env.EXACT_EXPR_RECORD === '1') {
    const record = { chrome: version, script: data.script, texts: Object.fromEntries(data.ids.map(id => [id, found[id] ?? 'missing'])) };
    writeFileSync(resolve(root, 'web/tests/expr-chrome.json'), JSON.stringify(record, null, 1) + '\n');
  }
  expect(failures, failures.join('\n')).toEqual([]);
}, 60000);

test('math calls match the runner over resource rows', async () => {
  const {math} = data;
  expect(await show(math.html, math.ids)).toEqual(math.engine);
}, 60000);

test('live math keeps the published digits and refuses non-finite writes', async () => {
  const {html, initial, flipped} = data.live;
  expect(await show(html, ['value'])).toEqual({value: initial});
  const press = index => evaluate(`document.querySelectorAll('button')[${index}].click();(${texts}).value`);
  for (const invalid of [1, 2, 3, 4, 5, 6]) {
    expect(await press(invalid)).toBe(initial);
    expect(await press(0)).toBe(flipped);
    expect(await press(0)).toBe(initial);
  }
}, 60000);

test('published math matches the runner across the binary64 range', async () => {
  const html = data.live.html.replace('function $sin(', 'window.math=[$sin,$cos,Math.sqrt,$cbrt,$atan2,$exp,$log,$pow];function $sin(');
  await show(html, ['value']);
  const rows = readFileSync(resolve(temp, 'cases.bin'));
  const batch = 80 * 16384;
  const differences = [0, 0, 0];
  for (let i = 0; i < rows.length; i += batch) {
    const encoded = rows.subarray(i, i + batch).toString('base64');
    const batchDiff = await evaluate(`(${compare})(new Float64Array(Uint8Array.fromBase64('${encoded}').buffer), window.math)`);
    batchDiff.forEach((n, j) => differences[j] += n);
  }
  expect(differences[0]).toBeGreaterThan(0);
  console.info(version, rows.length / 80, 'pairs matched, Math.sin, Math.cos and Math.cbrt differences', differences);
}, 60000);

test('typing each CSS colour name produces the runner’s OKLCH digits', async () => {
  const {html, expected} = data.colors;
  await show(html, ['field', 'value']);
  expect(Object.keys(expected)).toHaveLength(148);
  for (const [name, digits] of Object.entries(expected)) {
    await evaluate("document.querySelector('input').select()");
    await send('Input.insertText', {text: name});
    expect(await evaluate(`(${texts}).value`), name).toBe(digits);
  }
}, 60000);

test('functions a page shares keep the runner’s values', async () => {
  const failures = [];
  for (const {html, engine} of data.fns.generated) {
    const ids = Object.keys(engine);
    const found = await show(html, ids);
    for (const id of ids) if (found[id] !== engine[id]) failures.push(`${id}: ${JSON.stringify(found[id])}, the runner ${JSON.stringify(engine[id])}\n${html}`);
  }
  console.info(`shared functions: ${data.fns.generated.length} programs, ${failures.length} values differ; ${version}`);
  expect(data.fns.generated).toHaveLength(200);
  expect(failures.slice(0, 1)).toEqual([]);
}, 120000);

test('a colour module with shared functions follows its input', async () => {
  const type = async (html, typed) => {
    await show(html, ['field', 'shown']);
    const found = [];
    for (const [text] of typed) {
      await evaluate("document.querySelector('input').select()");
      await send('Input.insertText', {text});
      found.push([text, await evaluate(`(${texts}).shown`)]);
    }
    return found;
  };
  for (const {html, typed} of data.fns.colors) expect(await type(html, typed)).toEqual(typed);
  const {typed} = data.fns.colors[0];
  expect(await type(data.fns.seeded, typed), 'swapped parameters are refused').not.toEqual(typed);
}, 60000);

test('the four day label styles match the runner on their own page', async () => {
  const {days} = data;
  expect(await show(days.html, days.ids)).toEqual(days.engine);
}, 60000);

test('seeded wrong lowerings differ in Chrome', async () => {
  for (const s of data.seeds) {
    expect(data.html, `${s.seed} applies`).toContain(s.from);
    const found = await show(data.html.replace(s.from, s.to));
    expect(differences(found).some(d => d.startsWith(s.id)), `${s.seed} is refused`).toBe(true);
  }
}, 120000);

for (const part of ['branches', 'names']) {
  test(`offset ${part} agree with the runner on both sides of a press`, async () => {
    for (const {html, labels} of data.offsets[part]) {
      const {value} = await show(html, ['value']);
      const flip = () => evaluate(`document.querySelector('button').click(); ${texts}.value`);
      expect([value, await flip(), await flip()]).toEqual([...labels, labels[0]]);
    }
  });
}

test('a hint keeps whole characters through edits and presses', async () => {
  const {html, ids, turns} = data.graphemes;
  await show(html, ids);
  for (const hints of turns) {
    for (const [word, expected] of hints) {
      const shown = await evaluate(`(() => {
        const field = document.querySelector('input');
        field.value = ${JSON.stringify(word)};
        field.dispatchEvent(new Event('input', {bubbles:true}));
        const shown = ${texts};
        return Object.fromEntries(${JSON.stringify(ids)}.map(id => [id, shown[id]]));
      })()`);
      expect(shown, JSON.stringify(word)).toEqual(expected);
    }
    await evaluate("document.querySelector('button').click()");
  }
});

test('Save follows the scalar limit and keeps the spelling of each edit', async () => {
  expect(data.html).not.toContain('$scalars');
  const {html, edits} = data.scalars;
  const edge = 'a'.repeat(499) + '𠮷';
  await show(html, ['draft', 'count', 'units', 'save', 'saved']);
  for (const [draft, expected] of edits) {
    const count = Array.from(draft).length;
    expect(expected).toEqual([String(count), String(draft.length), count > 500, count > 500 ? edge : draft]);
    const shown = await evaluate(`(() => {
      const field = document.querySelector('input'), save = document.querySelector('button');
      field.value = ${JSON.stringify(draft)};
      field.dispatchEvent(new Event('input', {bubbles:true}));
      save.click();
      const {count, units, saved} = ${texts};
      return [count, units, save.disabled, saved];
    })()`);
    expect(shown).toEqual(expected);
  }
});
