import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';

let sites;
beforeAll(async () => {
  sites = mkdtempSync(join(tmpdir(), 'exact-disabled-buttons-'));
  const built = Bun.spawn(['cargo', 'test', '-q', '--locked', '-p', 'exact-static-web', '--test', 'disabled_buttons'], {
    cwd: resolve(import.meta.dir, '../..'), env: {...process.env, EXACT_DISABLED_BUTTONS: sites}, stdout: 'inherit', stderr: 'inherit'
  });
  expect(await built.exited).toBe(0);
}, 900000);
afterAll(() => rmSync(sites, {recursive: true, force: true}));

// A button dims while it is disabled unless its author gave it a look of its own for that. In the
// second app one rule dims them all.
const pages = {
  each: {Filled: '0.45', 'Own colour': '1', 'Own opacity': '0.8', Kept: '1', Native: '1', Grouped: '0.45', Never: '1'},
  alike: {Filled: '0.45', Grouped: '0.45', Kept: '1', Never: '1'}
};

for (const engine of ['chromium', 'webkit', 'firefox']) for (const mode of ['release', 'development']) {
  test(`${engine} ${mode} dims a disabled button that draws its own background`, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const [name, disabled] of Object.entries(pages)) {
        const enabled = Object.fromEntries(Object.keys(disabled).map(name => [name, '1']));
        const page = await browser.newPage();
        await page.setContent(readFileSync(join(sites, `${name}-${mode}.html`), 'utf8'));
        const looks = () => page.evaluate(names => Object.fromEntries(names.map(name => {
          const button = [...document.querySelectorAll('button')].find(n => n.textContent.trim() === name);
          return [name, getComputedStyle(button).opacity];
        })), Object.keys(disabled));
        expect(await looks()).toEqual(disabled);
        await page.getByLabel('Name').fill('A');
        expect(await looks()).toEqual(enabled);
        await page.getByLabel('Name').fill('');
        expect(await looks()).toEqual(disabled);
      }
    } finally { await browser.close(); }
  }, 60000);
}
