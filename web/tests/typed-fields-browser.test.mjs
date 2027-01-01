import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';

let sites;
beforeAll(async () => {
  sites = mkdtempSync(join(tmpdir(), 'exact-typed-fields-'));
  const built = Bun.spawn(['cargo', 'test', '-q', '--locked', '-p', 'exact-static-web', '--test', 'all', 'typed_fields::'], {
    cwd: resolve(import.meta.dir, '../..'), env: {...process.env, EXACT_TYPED_FIELDS: sites}, stdout: 'inherit', stderr: 'inherit'
  });
  expect(await built.exited).toBe(0);
}, 900000);
afterAll(() => rmSync(sites, {recursive: true, force: true}));

const day = ['0', '1', '1', '5', '2', '0', '2', '7'], hour = ['0', '1', '0', '0', 'A', 'M'];
const fields = {
  Time: ['time', '18:00', hour, '01:00'],
  Date: ['date', '2026-12-24', day, '2027-01-15'],
  Local: ['datetime-local', '2026-12-24T18:00', [...day, 'Tab', ...hour], '2027-01-15T01:00'],
  Late: ['date', '2026-12-24', day, '2027-01-15'],
  End: ['time', '18:00', hour, '01:00'],
  Count: ['number', '7', ['-', '1', '.', '0', '5'], '-1.05'],
};

for (const engine of ['chromium', 'webkit', 'firefox']) {
  let browser;
  beforeAll(async () => { browser = await suiteBrowser(engine); }, 60000);
  afterAll(() => browser?.close());

  const open = async (name, check, seed = html => html) => {
    const page = await browser.newPage({locale: 'en-US'}), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const html = name && seed(readFileSync(join(sites, name + '.html'), 'utf8'));
    await page.route('**/*', route => route.fulfill({contentType: 'text/html', body: html || '<!doctype html><p>Plain'}));
    await page.goto('http://typed.example/');
    try { await check(page); } finally { await page.close(); }
    expect(errors).toEqual([]);
  };
  // Focuses the first part of the field, or selects a number, then types one key at a time.
  const type = async (page, field, keys) => {
    await field.click({position: {x: 12, y: 10}});
    if (await field.getAttribute('type') === 'number') await field.selectText();
    for (const key of keys) await page.keyboard.press(key);
    return field.inputValue();
  };

  for (const mode of ['release', 'development']) for (const name of ['fields', 'routed', 'number', 'shared']) {
    test(`${engine} ${name} ${mode} keeps what is typed into a date, time or number field`, async () => {
      const plain = {};
      const onlyNumber = name === 'number' || name === 'shared';
      const typed = onlyNumber ? ['Count'] : Object.keys(fields);
      await open(null, async page => {
        for (const label of typed) {
          const [kind, value, keys] = fields[label];
          await page.setContent(`<input type="${kind}" value="${value}">`);
          plain[label] = await type(page, page.locator('input'), keys);
        }
      });
      // The other engines' headless builds divide a time into other parts.
      if (engine === 'chromium') for (const label of typed) expect(plain[label], label).toBe(fields[label][3]);
      await open(`${name}-${mode}`, async page => {
        const status = page.getByRole('status');
        if (name === 'shared') {
          const types = await page.locator('input').evaluateAll(nodes => nodes.map(n => n.type));
          expect(types).toEqual(['email', 'tel', 'url', 'number', 'text']);
          await page.getByLabel('Email').fill('field@example.org');
          await page.getByLabel('Phone').fill('123');
          await page.getByLabel('Site').fill('https://example.org/');
          await page.getByLabel('Name').fill('Home');
          expect(await status.innerText()).toBe('field@example.org 123 https://example.org/ Home 7');
        }
        for (const label of typed) {
          const field = page.getByLabel(label, {exact: true});
          expect(await type(page, field, fields[label][2]), label).toBe(plain[label]);
        }
        const count = page.getByLabel('Count');
        expect(await status.innerText()).toEndWith(plain.Count);
        // The app's own value returns when the person is done.
        await type(page, count, ['-']);
        expect(await count.inputValue()).toBe('');
        await page.keyboard.press('Enter');
        expect(await count.inputValue()).toBe('7');
        await type(page, count, ['-']);
        await count.blur();
        expect(await count.inputValue()).toBe('7');
        if (onlyNumber) return;
        const end = page.getByLabel('End');
        expect(await end.inputValue()).toBe('14:00');
        expect(await status.innerText()).toContain(' 14:00 ');
        // A value from outside the field replaces a part being typed.
        await end.click({position: {x: 12, y: 10}});
        await page.keyboard.press('1');
        await page.evaluate(() => document.querySelector('button').click());
        expect(await end.inputValue()).toBe('20:00');
      });
    }, 60000);
  }
  if (engine === 'chromium') test('a repair that ignores typing is refused', async () => {
    const seed = html => {
      const guard = 'function controlTyping(n){';
      expect(html.split(guard).length).toBe(2);
      return html.replace(guard, guard + 'return false;');
    };
    await open('fields-release', async page => {
      const value = label => type(page, page.getByLabel(label, {exact: true}), fields[label][2]);
      expect(await value('Time')).toBe('22:00');
      expect(await value('Date')).toBe('2027-11-05');
      expect(await value('Count')).toBe('715');
    }, seed);
  }, 60000);
}
