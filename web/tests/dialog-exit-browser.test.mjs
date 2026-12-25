import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const EXIT = '-exact-exit-animation="panel-out 400ms linear"';
const keyframes = 'keyframes panel-out:\n  from opacity=1\n  to opacity=0\n';
// The live page counts what the app hears. The declared page has no actions, so it needs no runtime.
const live = `${keyframes}component App:
  state closes = 0
  state cancels = 0
  state saves = 0
  state plays = true
  state holds = false
  action open:
    showModal("panel")
  action dismiss:
    close("panel")
  action again:
    close("panel")
    showModal("panel")
  action closed:
    closes = closes + 1
  action canceled:
    cancels = cancels + 1
    if holds:
      preventDefault()
  action save:
    saves = saves + 1
    close("panel")
  action plain:
    plays = false
  action hold:
    holds = true
  view:
    column gap=12 padding=20:
      button "Open" testId="open" press=open
      button "Plain" testId="plain" press=plain
      button "Hold" testId="hold" press=hold
      text \`\${closes} \${cancels} \${saves}\` testId="counts"
      dialog id="panel" testId="panel" aria-label="Overlay" closedby="any" close=closed cancel=canceled animation="panel-out 400ms linear reverse" -exact-exit-animation=(plays ? "panel-out 400ms linear" : "none"):
        column padding=20 gap=8:
          button "Done" testId="done" press=dismiss
          button "Save" testId="save" press=save
          button "Again" testId="again" press=again
          button "Command" testId="command" commandfor="panel" command="close"
`;
const declared = `${keyframes}component App:
  view:
    column gap=12 padding=20:
      button "Open" testId="open" commandfor="panel" command="show-modal"
      button "Menu" testId="menu" popovertarget="tip"
      dialog id="panel" testId="panel" aria-label="Overlay" ${EXIT}:
        button "Command" testId="command" commandfor="panel" command="close"
      row id="tip" testId="tip" popover="auto" position-area="bottom" ${EXIT}:
        button "Item" testId="item" popovertarget="tip"
      button "Help" testId="help" aria-describedby="hint"
      text "Opens the menu" id="hint" testId="hint" role="tooltip" popover="manual" padding=6 ${EXIT}
`;

const choice = `${keyframes}component App:
  state plays = true
  action flip:
    plays = !plays
  view:
    column gap=12 padding=20:
      button "Flip" testId="flip" press=flip
      button "Open" testId="open" commandfor="panel" command="show-modal"
      dialog id="panel" testId="panel" aria-label="Overlay" -exact-exit-animation=(plays ? "panel-out 400ms linear" : "none"):
        button "Command" testId="command" commandfor="panel" command="close"
`;

const app = mkdtempSync(resolve(tmpdir(), 'exact-dialog-exit-'));
let server;
beforeAll(() => {
  writeFileSync(resolve(app, 'app.json'), '{"app":{"id":"dev.exact.test.dialog-exit","name":"DialogExit"},"host":{"web":{}}}');
  const cli = webPublisher(process.env.EXACT_BIN);
  for (const [name, source] of Object.entries({live, declared, choice})) {
    writeFileSync(resolve(app, 'app.contract'), source);
    for (const mode of [[], ['--dev'], ['--embed']]) {
      const site = resolve(app, name + (mode[0] ?? ''));
      const result = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', site, ...mode], {cwd: root});
      expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
      expect(result.stdout.toString()).not.toContain('web.motion-ignored');
    }
  }
  server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
    const [, site, ...path] = new URL(request.url).pathname.split('/');
    if (path[0] === 'mount') return new Response('<!doctype html><div id="app"></div>', {headers: {'Content-Type': 'text/html'}});
    const file = Bun.file(resolve(app, site, path.join('/') || 'index.html'));
    return file.exists().then(found => found ? new Response(file) : new Response(null, {status: 404}));
  }});
}, 60000);
afterAll(() => {
  server?.stop(true);
  rmSync(app, {recursive: true, force: true});
});

const engines = (process.env.EXACT_DIALOG_ENGINES ?? 'chromium,firefox').split(',');

// Records every frame from the close until the dialog or popover is gone.
const watch = (page, id) => page.getByTestId(id).evaluate(node => {
  const frames = window.frames_ = [];
  const shown = () => node.localName === 'dialog' ? node.open : getComputedStyle(node).display !== 'none';
  const sample = () => {
    if (!node.isConnected || !shown()) return frames.push(null);
    const {left, top, width, height} = node.getBoundingClientRect();
    frames.push([Number(getComputedStyle(node).opacity), node.localName !== 'dialog' || node.matches(':modal'), node.inert,
      [left, top, width, height].map(Math.round).join(), Number(getComputedStyle(node, '::backdrop').opacity)]);
    requestAnimationFrame(sample);
  };
  node.addEventListener('close', () => window.closes_ = (window.closes_ ?? 0) + 1);
  sample();
});
const exited = page => page.waitForFunction(() => window.frames_.at(-1) === null).then(() => page.evaluate(() => window.frames_));
const counts = page => page.getByTestId('counts').textContent();
const open = async (page, id = 'open') => {
  // WebKit does not focus a button that the mouse presses.
  await page.getByTestId(id).press('Enter');
  await page.waitForFunction(() => {
    const running = document.getAnimations().filter(a => a.playState === 'running');
    return !running.length;
  });
};

for (const engine of engines) {
  for (const dev of ['', '--dev']) test(`${engine}: a closing dialog plays its exit and stays modal ${dev}`, async () => {
    const browser = await suiteBrowser(engine);
    const url = `${server.url}live${dev}/`;
    const run = async (body, context = {}) => {
      const page = await browser.newPage(context), errors = [];
      page.on('pageerror', error => errors.push(error.message));
      try {
        await page.goto(url);
        await body(page);
        expect(errors).toEqual([]);
      } finally { await page.close(); }
    };
    const ways = {
      action: page => page.getByTestId('done').click(),
      command: page => page.getByTestId('command').click(),
      escape: page => page.keyboard.press('Escape'),
      outside: page => page.mouse.click(5, 5),
    };
    for (const [way, close] of Object.entries(ways)) await run(async page => {
      await open(page);
      await watch(page, 'panel');
      await close(page);
      const frames = (await exited(page)).filter(Boolean);
      const played = frames.map(f => f[0]).filter(o => o < 1);
      expect(played.length, way).toBeGreaterThan(3);
      expect(played, way).toEqual(played.toSorted((a, b) => b - a));
      expect(frames.every(f => f[1]), way).toBe(true);
      expect(frames.filter(f => f[0] < 1).every(f => f[2]), way).toBe(true);
      // The backdrop leaves with the dialog.
      const dim = frames.map(f => f[4]);
      expect(dim, way).toEqual(dim.toSorted((a, b) => b - a));
      expect(dim.at(-1), way).toBeLessThan(0.3);
      const canceled = way === 'escape' || way === 'outside' ? 1 : 0;
      await page.waitForFunction(text => document.querySelector('[data-testid=counts]').textContent === text, `1 ${canceled} 0`);
      expect(await page.evaluate(() => [window.closes_, document.activeElement.dataset.testid])).toEqual([1, 'open']);
    });
    // A second press lands on an inert dialog.
    await run(async page => {
      await open(page);
      await watch(page, 'panel');
      const box = await page.getByTestId('save').boundingBox();
      for (let i = 0; i < 3; i++) await page.mouse.click(box.x + 5, box.y + 5);
      await exited(page);
      await page.waitForFunction(() => document.querySelector('[data-testid=counts]').textContent.startsWith('1'));
      expect(await counts(page)).toBe('1 0 1');
    });
    // Shown again while it leaves: it stays, and the app hears no close.
    await run(async page => {
      await open(page);
      await page.getByTestId('again').press('Enter');
      await page.waitForFunction(() => !document.querySelector('dialog').inert);
      await page.waitForTimeout(600);
      expect(await page.evaluate(() => {
        const dialog = document.querySelector('dialog');
        return [dialog.matches(':modal'), getComputedStyle(dialog).opacity, document.activeElement.dataset.testid];
      })).toEqual([true, '1', 'again']);
      expect(await counts(page)).toBe('0 0 0');
      await page.getByTestId('done').click();
      await page.waitForFunction(() => !document.querySelector('dialog').open);
    });
    // The app keeps the dialog.
    await run(async page => {
      await page.getByTestId('hold').click();
      await open(page);
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => document.querySelector('[data-testid=counts]').textContent === '0 1 0');
      expect(await page.evaluate(() => [document.querySelector('dialog').open, document.querySelector('dialog').inert])).toEqual([true, false]);
    });
    // Without motion, and with an exit that state turned off, it closes at once.
    const immediate = async page => {
      await open(page);
      await page.getByTestId('done').click();
      expect(await page.evaluate(() => document.querySelector('dialog').open)).toBe(false);
    };
    await run(immediate, {reducedMotion: 'reduce'});
    const hide = page => page.evaluate(() => {
      Object.defineProperty(document, 'hidden', {configurable: true, get: () => true});
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await run(async page => {
      await hide(page);
      await immediate(page);
    });
    // A page that is hidden during the exit does not wait for frames.
    await run(async page => {
      await open(page);
      await page.getByTestId('done').click();
      expect(await page.evaluate(() => document.querySelector('dialog').open)).toBe(true);
      const started = await page.evaluate(() => performance.now());
      await hide(page);
      await page.waitForFunction(() => !document.querySelector('dialog').open);
      expect(await page.evaluate(() => performance.now()) - started).toBeLessThan(300);
    });
    await run(async page => {
      await page.getByTestId('plain').click();
      await immediate(page);
    });
  }, 60000);

  test(`${engine}: an exit that state turns off and on again`, async () => {
    const browser = await suiteBrowser(engine);
    const page = await browser.newPage();
    try {
      await page.goto(`${server.url}choice/`);
      for (const plays of [true, false, true]) {
        await open(page);
        await page.getByTestId('command').click();
        expect(await page.evaluate(() => document.querySelector('dialog').open)).toBe(plays);
        await page.waitForFunction(() => !document.querySelector('dialog').open);
        await page.getByTestId('flip').click();
      }
    } finally { await page.close(); }
  }, 30000);

  test(`${engine}: an embedded dialog and popover play their exits`, async () => {
    const browser = await suiteBrowser(engine);
    for (const [site, ...cases] of [['live', ['open', 'panel', 'done']], ['declared', ['menu', 'tip', 'item'], ['open', 'panel', 'command']]]) {
      const page = await browser.newPage();
      try {
        await page.goto(`${server.url}${site}--embed/mount`);
        await page.evaluate(async site => (await import(`/${site}--embed/index.js`)).mount(document.querySelector('#app')), site);
        for (const [opener, id, closer] of cases) {
          await page.getByTestId(opener).press('Enter');
          await page.waitForTimeout(600);
          await watch(page, id);
          await page.getByTestId(closer).click();
          const frames = (await exited(page)).filter(Boolean);
          expect(frames.filter(f => f[0] < 1).length, `${site} ${id}`).toBeGreaterThan(3);
          expect(frames.every(f => f[1]), `${site} ${id}`).toBe(true);
          expect(frames.map(f => f[3]), `${site} ${id}`).toEqual(frames.map(() => frames[0][3]));
        }
      } finally { await page.close(); }
    }
  }, 30000);

  test(`${engine}: declared buttons play the exits of a dialog and a popover`, async () => {
    const browser = await suiteBrowser(engine);
    const page = await browser.newPage();
    try {
      await page.goto(`${server.url}declared/`);
      for (const [opener, id, closer] of [['open', 'panel', 'command'], ['menu', 'tip', 'item']]) {
        await open(page, opener);
        await watch(page, id);
        await page.getByTestId(closer).click();
        const frames = (await exited(page)).filter(Boolean);
        const played = frames.map(f => f[0]).filter(o => o < 1);
        expect(played.length, id).toBeGreaterThan(3);
        expect(played, id).toEqual(played.toSorted((a, b) => b - a));
        expect(frames.map(f => f[3]), id).toEqual(frames.map(() => frames[0][3]));
        await page.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).inert, id);
      }
      // A tooltip has a size of its own while it is open.
      await page.getByTestId('help').hover();
      await page.waitForFunction(() => document.querySelector('[role=tooltip]').matches(':popover-open'));
      await watch(page, 'hint');
      await page.mouse.move(5, 5);
      const hint = (await exited(page)).filter(Boolean);
      expect(hint.filter(f => f[0] < 1).length).toBeGreaterThan(3);
      expect(hint.map(f => f[3])).toEqual(hint.map(() => hint[0][3]));
      // A popover shown again while it leaves stays.
      await open(page, 'menu');
      await page.getByTestId('item').click();
      await page.evaluate(async () => {
        const tip = document.querySelector('[popover]');
        const frames = async n => { while (n--) await new Promise(requestAnimationFrame); };
        await frames(3);
        for (const change of ['showPopover', 'hidePopover', 'showPopover']) {
          tip[change]();
          if (change === 'hidePopover') await frames(3);
        }
      });
      await page.waitForTimeout(600);
      expect(await page.getByTestId('tip').evaluate(tip => [tip.matches(':popover-open'), tip.inert, getComputedStyle(tip).opacity])).toEqual([true, false, '1']);
    } finally { await page.close(); }
  }, 30000);
}
