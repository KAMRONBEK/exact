import {expect} from 'bun:test';

const windowedChoices = (row, list = 'height=96 ') => `component App:
  state picked = 1
  action pick(i: number):
    picked = i
  view:
    column:
      input aria-label="Before"
      list virtualized=true role="listbox" aria-label="Options" ${list}estimated-item-height=24:
        for i in range(200) key=i:
          ${row}
      input aria-label="After"
`;
const windowedLabel = '(i == 150 ? "Zoom" : i.toString())';
const windowedCases = {
  fixed: [windowedChoices(`text ${windowedLabel} height=24 role="option" aria-selected=(i == picked) aria-disabled=(i == 198) press=pick(i)`),
    [['Tab', '1'], ['End', '199'], ['ArrowUp', '197'], ['Home', '0'], ['z', 'Zoom'], ['ArrowDown', '151']]],
  // The heights are unknown until a row is mounted, and an empty label leaves the text as the name.
  measured: [windowedChoices(`text ${windowedLabel} padding-block=\`\${(i % 5) * 8}px\` role="option" aria-label="" press=pick(i)`),
    [['Tab', '0'], ['z', 'Zoom'], ['End', '199'], ['ArrowUp', '198'], ['5', '5'], ['Home', '0']]],
  'on the page': [windowedChoices(`text ${windowedLabel} padding-block=\`\${(i % 5) * 8}px\` role="option" press=pick(i)`, 'display="block" max-height="none" '),
    [['Tab', '0'], ['z', 'Zoom'], ['Home', '0'], ['End', '199']]],
  // No enabled option starts with z, so the list stays where it is.
  buttons: [windowedChoices(`button ${windowedLabel} height=24 role="option" disabled=(i == 150 || i == 199) press=pick(i)`),
    [['Tab', '0'], ['z', '0'], ['End', '198']]],
};

export function registerWindowedListbox(published) {
  for (const engine of ['chromium', 'firefox', 'webkit']) for (const [name, [source, steps]] of Object.entries(windowedCases)) {
    published(`${engine} virtual listbox keys, ${name}`, `windowed-${name}-${engine}`.replaceAll(' ', '-'), source, '/', async page => {
      // Two frames let the new rows be measured. The list then shows the option and has a row under its middle.
      const shown = () => page.evaluate(async () => {
        for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
        const list = document.querySelector('[role=listbox]').getBoundingClientRect();
        const item = document.activeElement.getBoundingClientRect();
        const top = Math.max(list.top, 0), bottom = Math.min(list.bottom, innerHeight);
        return [document.querySelector('[role=option]:focus')?.textContent,
          item.top >= top - 1 && item.bottom <= bottom + 1,
          !!document.elementFromPoint(list.left + 4, (top + bottom) / 2)?.closest('[role=option]')];
      });
      await page.locator('input').first().focus();
      for (const [key, value] of steps) {
        await page.keyboard.press(key);
        expect(await shown(), key).toEqual([value, true, true]);
      }
      expect(await page.locator('[role=option]').count()).toBeLessThan(100);
      await page.keyboard.press('Tab');
      expect(await page.locator(':focus').getAttribute('aria-label')).toBe('After');
    }, [], {}, engine);
  }
  // Only the page can tell that no option shows, so the list mounts its rows to find one. It looks
  // once, and the next Tab leaves it.
  for (const engine of ['chromium', 'firefox', 'webkit']) {
    const row = `text ${windowedLabel} height=24 role="option" visibility="hidden" press=pick(i)`;
    published(`${engine} virtual listbox without an option to show`, 'windowed-none-' + engine, windowedChoices(row), '/', async page => {
      await page.locator('input').first().focus();
      await page.keyboard.press('Tab');
      expect(await page.locator(':focus').getAttribute('aria-label')).toBe('Options');
      await page.keyboard.press('Tab');
      expect(await page.locator(':focus').getAttribute('aria-label')).toBe('After');
    }, [], {}, engine);
  }
}
