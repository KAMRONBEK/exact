// The cases that the Linux and the Windows host take from a browser.
import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {press, publishedPages, text} from './support/published-pages.mjs';

const {published} = publishedPages();
const read = name => readFileSync(new URL(`../../host/linux/tests/popover-buttons/${name}`, import.meta.url), 'utf8');
const cases = read('cases.tsv').split('\n').filter(line => line && !line.startsWith('#'))
  .map(line => line.split('\t').map(part => part.split(' ')));

for (const kind of ['auto', 'manual', 'menu']) {
  const source = read('app.contract').replace('popover="auto"',
    kind === 'menu' ? 'popover="auto" role="menu"' : `popover="${kind}"`);
  published(`a button toggles a popover that another opened: ${kind}`, `popover-buttons-${kind}`, source, '/',
    async page => {
      const run = cases.filter(([kinds]) => kinds.includes(kind));
      expect(run.length).toBeGreaterThan(0);
      for (const [, presses, heard] of run) {
        await page.reload();
        let told = 'Said';
        for (const [i, name] of presses.entries()) {
          await (name === 'Inner' ? page.getByTestId(name).click() : press(page, name));
          // The browser queues `toggle` as a task.
          await page.evaluate(() => new Promise(done => setTimeout(done)));
          if (heard[i] !== '-') told += ` ${heard[i]}`;
          expect(await text(page, 'said'), `${presses}, ${name}`).toBe(told);
          const open = await page.locator('#card').evaluate(card => card.matches(':popover-open'));
          expect(open, `${presses}, ${name}`).toBe(told.endsWith(' open'));
          if (heard[i] === 'closed' && name !== 'Inner') {
            expect(await page.evaluate(() => document.activeElement.textContent)).toBe(name);
          }
        }
      }
    });
}
