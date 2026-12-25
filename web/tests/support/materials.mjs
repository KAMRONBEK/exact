// How background materials and progressive blurs paint.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { decodePng } from '../../../tools/browser/png.mjs';

export function registerMaterials(build, visit, splitPage) {
  test('materials paint alike from a split link and from the address', async () => {
    const source = splitPage(`        column backgroundMaterial=(on ? "glass" : "none") backdrop-filter="blur(4px)" testId="glass":
          text (on ? "On" : "Off")
        column backgroundMaterial="sidebar" backdrop-filter="blur(4px)" testId="bar":
          button press=toggle backgroundMaterial=(on ? "none" : "regular") testId="toggle":
            text "Toggle"
          button press=toggle backgroundMaterial="regular" background-color="#123456" testId="color":
            text "Color"
        column backgroundMaterial=(fixed ? "thin" : "none"):
          text "Fixed"
        text (searchParam(top(nav), "q") == "shoes" ? "Shoes" : "Other")`).replace('component App:\n', `component App:
  state on = false
  state fixed = false
  action toggle:
    on = !on
`);
    const {result, out} = build('split-materials', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const [home, search] = ['index.html', 'search/index.html'].map(file => readFileSync(join(out, file), 'utf8'));
    expect(home).not.toContain('exact-material');
    expect(search).not.toContain('=thin]');
    const clear = ['rgba(0, 0, 0, 0)', 'none'];
    const sidebar = ['rgba(238, 238, 238, 0.7)', 'blur(30px) saturate(1.8)'];
    const regular = 'blur(30px) saturate(1)';
    const color = ['rgb(18, 52, 86)', regular];
    const off = [[clear[0], 'blur(4px)'], sidebar, ['rgba(255, 255, 255, 0.3)', regular], color];
    const on = [['rgba(255, 255, 255, 0.7)', 'blur(20px) saturate(1.5)'], sidebar, clear, color];
    for (const engine of ['chromium', 'firefox', 'webkit']) {
      const host = await suiteBrowser(engine);
      try {
        await visit(home, async (page, url) => {
          const paint = () => page.evaluate(() => ['glass', 'bar', 'toggle', 'color'].map(id => {
            const style = getComputedStyle(document.querySelector(`[data-testid=${id}]`));
            return [style.backgroundColor, style.backdropFilter.replace('saturate(100%)', 'saturate(1)')];
          }));
          for (const link of [false, true]) {
            await page.goto(new URL(link ? '/' : '/search', url).href);
            await page.evaluate(() => { window.openingDocument = document; });
            if (link) await page.getByRole('link', {name: 'Search'}).click();
            for (const [text, expected] of [['Off', off], ['On', on], ['Off', off]]) {
              await page.getByText(text, {exact: true}).waitFor();
              expect(await paint(), `${engine} link=${link} ${text}`).toEqual(expected);
              await page.getByTestId('toggle').click();
            }
            expect(await page.evaluate(() => window.openingDocument === document)).toBe(true);
          }
        }, path => {
          if (path === '/search') return new Response(search, {headers: {'content-type': 'text/html'}});
          if (path.startsWith('/regions/')) return new Response(Bun.file(join(out, path)));
        }, host);
      } finally {
        await host.close();
      }
    }
  });

  test('a progressive blur fades out downward behind sharp content', async () => {
    const stripes = Array.from({length: 40}, (_, i) => `        box width=8 height=200 background-color="${i % 2 ? '#ffffff' : '#000000'}"`).join('\n');
    const {result, out} = build('progressive-blur', `component App:
  state on = true
  action flip:
    on = !on
  view:
    column position="relative" width=320 height=200:
      row:
${stripes}
      row testId="bar" position="absolute" left=0 right=0 top=0 height=80 backgroundMaterial="progressive-blur" progressiveBlurRadius=(on ? 16 : 0):
        button press=flip testId="mark" width=40 height=24 background-color="#ff0000" aria-label="Flip"
        box testId="low" position="absolute" z-index=-2 left=4 top=40 width=24 height=24 background-color="#00ff00"
`, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const html = readFileSync(join(out, 'index.html'), 'utf8');
    for (const engine of ['chromium', 'firefox', 'webkit']) {
      const host = await suiteBrowser(engine);
      try {
        await visit(html, async (page, url) => {
          await page.goto(url.href);
          const bar = await page.getByTestId('bar').boundingBox();
          // How far black and white stripes differ along one row, right of the button.
          const contrast = async () => {
            const {data, width} = decodePng(await page.screenshot());
            const scale = width / page.viewportSize().width;
            return [4, 20, 40, 60, 76, 79, 90].map(y => {
              const row = Math.round((bar.y + y) * scale) * width;
              const reds = Array.from({length: 200}, (_, i) => data[(row + Math.round((bar.x + 80 + i) * scale)) * 4]);
              return Math.max(...reds) - Math.min(...reds);
            });
          };
          const layer = () => page.getByTestId('bar').evaluate(node => {
            const style = getComputedStyle(node, '::after');
            return [style.backdropFilter, style.maskImage !== 'none', style.zIndex];
          });
          expect(await layer(), engine).toEqual(['blur(16px)', true, '-2147483648']);
          // Firefox and WebKit leave backdrop filters out of their screenshots.
          const painted = engine === 'chromium';
          if (painted) {
            const shown = await contrast();
            expect(shown[0], `${shown}`).toBeLessThan(40);
            expect(shown.every((value, i) => i === 0 || value >= shown[i - 1]), `${shown}`).toBe(true);
            expect(shown[4], `${shown}`).toBeGreaterThan(200);
            expect(shown.slice(5)).toEqual([255, 255]);
          }
          const mark = decodePng(await page.getByTestId('mark').screenshot());
          expect([...mark.data.subarray(0, 3)], engine).toEqual([255, 0, 0]);
          const low = decodePng(await page.getByTestId('low').screenshot());
          expect([...low.data.subarray(0, 3)], engine).toEqual([0, 255, 0]);
          await page.getByTestId('mark').click();
          expect(await layer(), engine).toEqual(['blur(0px)', true, '-2147483648']);
          if (painted) expect(await contrast()).toEqual(Array(7).fill(255));
        }, undefined, host);
      } finally {
        await host.close();
      }
    }
  });
}
