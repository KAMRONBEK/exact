import { deepStrictEqual } from 'node:assert/strict';
import { expect, test } from 'bun:test';
import { readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { decodePng } from '../../tools/browser/png.mjs';
import { publishedPage, withBrowserApp } from './support/browser.mjs';

const owner = '[data-exact-uniform-fill]';
const ready = `${owner}[data-exact-uniform-ready]`;
const color = [0x12, 0x64, 0xba, 255];

async function presentsFill(box) {
  const { data, width, height } = decodePng(await box.screenshot());
  const center = 4 * (Math.floor(height / 2) * width + Math.floor(width / 2));
  deepStrictEqual(Array.from(data.subarray(center, center + 4)), color, 'presented fill');
}

test('Uniform presents an opaque box and leaves text and input with the browser', async () => {
  await withBrowserApp('uniform-fill', async (app, browser) => {
    const manifest = { app: { id: 'dev.example.uniform-fill', name: 'Uniform fill' } };
    const writeManifest = value => writeFileSync(join(app, 'app.json'), JSON.stringify(value));
    writeFileSync(join(app, 'app.contract'), `component App:
  view:
    column:
      box width=96 height=64 background-color="#1264ba" testId="fill"
      text "Selectable text" user-select="text"
      input type="text" value="Draft value" aria-label="Draft"
`);

    writeManifest(manifest);
    const platformSite = join(app, 'platform');
    const platform = await publishedPage(app, platformSite, browser);
    try {
      const files = readdirSync(platformSite, { recursive: true });
      expect(files.filter(file => /uniform|\.(?:m?js|wasm)$/.test(file))).toEqual([]);
      expect(await platform.locator(`${owner}, [data-exact-uniform-ready], canvas, script`).count()).toBe(0);
      await presentsFill(platform.getByTestId('fill'));
    } finally {
      await platform.close();
    }

    writeManifest({ ...manifest, renderer: 'uniform' });
    const uniform = await publishedPage(app, join(app, 'uniform'), browser, {
      init: () => {
        if (location.search === '?deny-context') {
          const getContext = HTMLCanvasElement.prototype.getContext;
          HTMLCanvasElement.prototype.getContext = function (type, ...options) {
            if (type !== '2d') return getContext.call(this, type, ...options);
            window.contextDenied = true;
            return null;
          };
        }
        if (location.search === '?wrong-pixel') {
          const fillRect = CanvasRenderingContext2D.prototype.fillRect;
          CanvasRenderingContext2D.prototype.fillRect = function (...rect) {
            this.fillStyle = '#8b1c43';
            return fillRect.apply(this, rect);
          };
        }
      },
    });
    try {
      const box = uniform.getByTestId('fill');
      const drawn = uniform.locator(ready);
      await drawn.waitFor();
      expect(await drawn.getAttribute('data-testid')).toBe('fill');
      const canvas = drawn.locator(':scope > canvas[aria-hidden="true"]');
      expect(await canvas.evaluate(node => [node.width, node.height])).toEqual([1, 1]);
      expect(await box.evaluate(node => getComputedStyle(node).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
      await presentsFill(box);

      const text = uniform.getByText('Selectable text', { exact: true });
      const selected = await text.evaluate(node => {
        const selection = getSelection();
        selection.selectAllChildren(node);
        return selection.toString();
      });
      expect(selected).toBe('Selectable text');

      const field = uniform.getByRole('textbox', { name: 'Draft' });
      await uniform.keyboard.press('Tab');
      expect(await field.evaluate(node => node instanceof HTMLInputElement && node === document.activeElement)).toBe(true);
      await field.selectText();
      await uniform.keyboard.insertText('Edited');
      await field.press('Shift+ArrowLeft');
      expect(await field.evaluate(node => [node.value, node.selectionStart, node.selectionEnd])).toEqual(['Edited', 5, 6]);

      await canvas.dispatchEvent('contextlost');
      expect(await box.getAttribute('data-exact-uniform-fallback')).toBe('context-lost');
      expect(await drawn.count()).toBe(0);
      await presentsFill(box);
      await box.locator('canvas').dispatchEvent('contextrestored');
      await drawn.waitFor();
      expect(await box.getAttribute('data-exact-uniform-fallback')).toBeNull();
      await presentsFill(box);

      await uniform.goto('https://app.test/?wrong-pixel');
      await drawn.waitFor();
      await expect(presentsFill(box)).rejects.toThrow('presented fill');

      await uniform.goto('https://app.test/?deny-context');
      await uniform.waitForFunction(() => window.contextDenied === true);
      expect(await drawn.count()).toBe(0);
      expect(await box.locator('canvas').count()).toBe(0);
      expect(await box.getAttribute('data-exact-uniform-fallback')).toBe('context-unavailable');
      await presentsFill(box);
    } finally {
      await uniform.close();
    }
  });
});
