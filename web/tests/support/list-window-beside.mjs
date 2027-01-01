import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// The folders take a column of their own while a letter is open on a wide window.
const source = `routes nav:
  folders "/" split width=200 minWidth=700:
    letters "/f" split width=360 minWidth=700:
      letter "/f/:id"

type Port = { width: number }

component App:
  resource port = exactViewport() as shape Port
  derive roomy = port.width >= 1000
  action open(id: string):
    nav = push(nav, path("letter", id))
  action close:
    nav = back(nav)
  view:
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" position="relative" width="100%" height=600:
      for visit in stack(nav) key=visit.id:
        if visit.name == "folders":
          column navigationKey=\`\${visit.id}\` navigationSplit=(roomy ? "none" : "collapsed") position="absolute" inset=0:
            text "Folders" testId="folders"
        elif visit.name == "letters":
          column navigationKey=\`\${visit.id}\` position="absolute" inset=0:
            list virtualized=true flex=1 min-height=0 testId="letters":
              for i in range(3000) key=i:
                button press=open(\`\${i}\`) width="100%" text-align="left" testId="letter":
                  column width="100%":
                    text \`\${i}. \${range(1 + i - floor(i / 4) * 4).map(n => "When does the office open and who should I ask about this?").join(" ")}\`
        else:
          column navigationKey=\`\${visit.id}\` position="absolute" inset=0:
            text visit.params.id testId="open"
            button "Close" press=close testId="close"
`;

export function registerListsBesidePages({ cli, root, frames, browser }) {
  test('a measured list keeps its first row while panes join it and leave', async () => {
    const app = mkdtempSync(join(tmpdir(), 'list-window-beside-')), out = join(app, 'site');
    const page = await browser().newPage({ viewport: { width: 900, height: 700 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      writeFileSync(join(app, 'app.json'), JSON.stringify({ app: { id: 'com.example.beside', name: 'Beside' } }));
      writeFileSync(join(app, 'app.contract'), source);
      const built = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json'], { cwd: root });
      expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
      const html = readFileSync(join(out, 'index.html'), 'utf8');
      await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: html }));
      await page.goto('https://window.example/f');
      const list = page.getByTestId('letters');
      const place = async () => {
        await frames(page);
        await frames(page);
        return list.evaluate(port => {
          const edge = port.getBoundingClientRect().top;
          const row = [...port.querySelectorAll('[data-testid=letter]')].find(row => row.getBoundingClientRect().bottom > edge);
          const { top, height } = row.getBoundingClientRect();
          return { width: port.clientWidth, row: parseInt(row.textContent), inset: Math.round(edge - top), height };
        });
      };
      const resize = (width, height = 700) => page.setViewportSize({ width, height });
      const open = () => list.evaluate(port => {
        const edge = port.getBoundingClientRect().top;
        [...port.querySelectorAll('[data-testid=letter]')].find(row => row.getBoundingClientRect().top > edge).click();
      });
      await list.evaluate(port => { port.scrollTop = 20000; });
      const { row, inset } = await place(), widths = new Set();
      expect(row).toBeGreaterThan(200);
      for (const [step, act] of [
        ['a letter opens', open],
        ['the folders join', () => resize(1200)],
        ['the folders leave', () => resize(900)],
        ['one pane is left', () => resize(500)],
        ['the letter returns', () => resize(900)],
        ['the letter closes', () => page.getByTestId('close').click()],
        ['the window narrows', () => resize(600, 900)],
        ['the window widens', () => resize(900)],
        ['the letter opens again', () => page.goForward()],
        ['the letter covers the list', () => resize(500)],
        ['Back uncovers the list', () => page.goBack()],
        ['the uncovered list widens', () => resize(690)],
        ['the uncovered list narrows', () => resize(500)],
      ]) {
        await act();
        const now = await place();
        widths.add(now.width);
        expect({ row: now.row, inset: now.inset }, step).toEqual({ row, inset });
      }
      expect(widths.size, 'the panes change the width of the list').toBeGreaterThan(2);
      // A new document places the list by its recorded offset, before it has measured the rows above.
      await page.reload();
      const reloaded = await place();
      expect(reloaded.row).toBeGreaterThan(200);
      let within = reloaded.inset;
      for (const width of [690, 500]) {
        await resize(width);
        const { height, ...now } = await place();
        // A shorter row keeps its last pixel visible when the old inset no longer fits.
        within = Math.min(within, height - 1);
        expect(now, `the reloaded list is ${width} wide`).toEqual({ width, row: reloaded.row, inset: within });
      }
      expect(errors).toEqual([]);
    } finally {
      await page.close();
      rmSync(app, { recursive: true, force: true });
    }
  }, 60000);
}
