// What a scroll command shows, and the offsets that stay with the reader.
import { expect, test } from 'bun:test';

export function registerReveals(publish, visit, settled) {
  test('a newly mounted list exposes a kept row to focus during the same turn', async () => {
    const html = publish('kept-reveal', `component App:
  state items = range(100)
  state show = false
  action jump:
    show = true
    scrollIntoView("choice-99", block="nearest")
    focus("choice-99")
  view:
    column:
      button "Jump" press=jump
      if show:
        column:
          list id="choices" virtualized=true height=160 keep-mounted=[some("99")]:
            for item in items key=item.toString():
              row height=32:
                button "Choice" id=\`choice-\${item}\`
`, false);
    await visit(html, async (page, url) => {
      await page.goto(url.href);
      await page.getByRole('button', {name:'Jump'}).click();
      expect(await page.evaluate(() => document.activeElement.id)).toBe('choice-99');
      expect(await page.locator('#choices').evaluate(node => node.scrollTop)).toBeGreaterThan(0);
    });
  });

  test('a capped list reveals a keyed row taller than its estimate', async () => {
    const html = publish('capped-reveal', `component App:
  state items = range(100)
  action jump:
    scrollIntoView("choices", "99", block="nearest", behavior="instant")
  view:
    column:
      button "Jump" press=jump
      list id="choices" virtualized=true min-height=0 max-height="min(10rem, 50vh)" estimated-item-height=32:
        for item in items key=item.toString():
          row height=(item >= 80 ? 51 : 32) id=\`choice-\${item}\`:
            text item.toString()
`, false);
    await visit(html, async (page, url) => {
      await page.goto(url.href);
      await page.locator('#choice-0').waitFor();
      const last = page.locator('#choice-99');
      expect(await last.count()).toBe(0);
      await page.getByRole('button').click();
      await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
      const port = await page.locator('#choices').boundingBox();
      const row = await last.boundingBox();
      expect(row.y).toBeGreaterThanOrEqual(port.y);
      expect(row.y + row.height).toBeLessThanOrEqual(port.y + port.height);
    });
  });

  test('scroll commands see newly mounted cards and leave visible cards in place', async () => {
    const html = publish('reveal', `component App:
  state count = 3
  action reveal:
    count = 6
    scrollIntoView("card-4", block="nearest")
  view:
    column:
      button "Reveal" press=reveal
      scroll height=80 testId="list":
        for item, i in range(count) key=i:
          view id=\`card-\${i}\` height=40 min-height=40:
            text "Card"
`, false);
    await visit(html, async (page, url) => {
      await page.goto(url.href);
      const button = page.getByRole('button');
      const list = page.getByTestId('list');
      await button.click();
      expect(await list.evaluate(n => n.scrollTop)).toBe(120);
      await list.evaluate(n => { n.scrollTop = 140; });
      await button.click();
      expect(await list.evaluate(n => [n.scrollTop, window.scrollY])).toEqual([140, 0]);
    });
  });

  test('scroll offsets apply after resizing and preserve user movement on unchanged axes', async () => {
    const html = publish('offsets', `component App:
  state x = 12
  state y = 21
  state wide = false
  state edits = 0
  state observed = 0
  action moved(left: number, top: number):
    observed = left
  action zoom:
    wide = true
    x = 300
  action edit:
    edits = edits + 1
  action reset:
    y = 0
  view:
    column:
      button "Zoom" press=zoom
      button "Edit" press=edit
      button "Reset" press=reset
      text edits.toString()
      text observed.toString() testId="observed"
      scroll width=100 height=80 scrollLeft=x scrollTop=y scroll=moved testId="track":
        view width=(wide ? 360 : 160) height=240 min-height=240
`, false);
    await visit(html, async (page, url) => {
      await page.goto(url.href);
      const track = page.getByTestId('track');
      const offsets = () => track.evaluate(n => [n.scrollLeft, n.scrollTop]);
      expect(await offsets()).toEqual([12, 21]);
      await track.evaluate(n => { n.scrollTop = 50; });
      await page.getByText('Zoom').click();
      expect(await offsets()).toEqual([260, 50]);
      await track.evaluate(n => { n.scrollLeft = 67; });
      await settled(page, 'observed', '67');
      await page.getByText('Edit').click();
      expect(await offsets()).toEqual([67, 50]);
      await page.getByText('Reset').click();
      expect(await offsets()).toEqual([67, 0]);
    });
  });
}
