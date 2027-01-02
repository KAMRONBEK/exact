import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';
import {press, publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages();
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

const calendar = `${keyframes}component App:
  state rows = [1,2,3,4,5,6,7,8,9,10]
  view:
    column:
      for i in rows key=i:
        column:
          row anchor-name="--field" width=360 height=40 justify-content="flex-end":
            button "Choose" popovertarget=\`calendar-\${i}\`
          column id=\`calendar-\${i}\` testId=\`panel-\${i}\` popover="auto" position-anchor="--field" position-area="block-end span-inline-end" width=170 height=60 margin=0 ${EXIT}:
            text i
`;

// The row that holds a field may have none, and a field may stand outside the rows.
const fields = `${keyframes}component App:
  view:
    column height=3000:
      row anchor-name="--shared" width=360 height=40
      for i in [1, 2] key=i:
        column align-items="flex-start":
          button "Shared" testId=\`shared-open-\${i}\` popovertarget=\`shared-\${i}\`
          column id=\`shared-\${i}\` testId=\`shared-\${i}\` popover="auto" position-anchor="--shared" position-area="block-end span-inline-end" width=90 height=30 margin=0
      row anchor-name="--inset" width=360 height=40 justify-content="flex-end":
        button "Inset" testId="inset-open" popovertarget="inset"
      column id="inset" testId="inset" popover="auto" position-anchor="--inset" position-area="block-end span-inline-end" width=90 height=30 margin-top=8 margin-left=12 ${EXIT}
      for i in [1, 2] key=i:
        if i > 1:
          row anchor-name="--maybe" width=360 height=40
        row height=30 justify-content="flex-end":
          button "Maybe" testId=\`maybe-open-\${i}\` popovertarget=\`maybe-\${i}\`
        column id=\`maybe-\${i}\` testId=\`maybe-\${i}\` popover="auto" position-anchor="--maybe" position-area="block-end span-inline-start" width=90 height=30 margin=0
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
  for (const [name, source] of Object.entries({live, declared, choice, calendar, fields})) {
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

const withoutAnchors = page => page.addInitScript(() => {
  const supports = CSS.supports.bind(CSS);
  CSS.supports = (...args) => !args[0].includes('anchor') && supports(...args);
});

for (const engine of engines) {
  test(`${engine}: a named anchor keeps margins, scrolling and the button it falls back to`, async () => {
    const browser = await suiteBrowser(engine);
    for (const fallback of [false, true]) {
      const page = await browser.newPage();
      const panel = id => page.getByTestId(id).boundingBox();
      const show = async id => {
        await page.getByTestId(id.replace(/(?=-|$)/, '-open')).press('Enter');
        // The fallback places the panel in the next frame.
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      };
      try {
        if (fallback) await withoutAnchors(page);
        // WebKit forgets the button before it reports the close. Every engine does so here.
        await page.addInitScript(() => addEventListener('beforetoggle', ({target, newState}) => {
          if (newState === 'closed' && target.style.positionAnchor === 'auto') target.style.positionAnchor = '--forgotten';
        }, true));
        await page.goto(`${server.url}fields/`);
        const inset = page.locator('[data-exact-anchor="--inset"]');
        const field = await inset.boundingBox();
        for (let i = 0; i < 2; i++) {
          await show('inset');
          expect(await panel('inset')).toMatchObject({x: field.x + 12, y: field.y + field.height + 8});
          await page.getByTestId('inset').evaluate(node => node.hidePopover());
        }
        // A row without a field uses its own button, not another row's field.
        await show('maybe-1');
        const button = await panel('maybe-open-1');
        expect((await panel('maybe-1')).y).toBe(button.y + button.height);
        await page.getByTestId('maybe-1').evaluate(node => node.hidePopover());
        // Without its field, the exit stays at the button.
        await inset.evaluate(node => node.style.visibility = 'hidden');
        await page.getByTestId('inset-open').evaluate(node => node.style.visibility = 'visible');
        await show('inset');
        const opener = await panel('inset-open');
        const open = await panel('inset');
        expect(open.y).toBe(opener.y + opener.height + 8);
        await watch(page, 'inset');
        await page.getByTestId('inset').evaluate(node => node.hidePopover());
        const frames = (await exited(page)).filter(Boolean);
        expect(frames.length).toBeGreaterThan(2);
        expect(frames.map(frame => frame[3])).toEqual(frames.map(() => frames[0][3]));
        expect(frames[0][3].split(',').slice(0, 2).map(Number)).toEqual([open.x, open.y].map(Math.round));
        if (fallback) continue;
        await show('shared-2');
        const shared = page.locator('[data-exact-anchor="--shared"]');
        const before = await panel('shared-2'), top = (await shared.boundingBox()).y;
        expect(before.y).toBe(top + 40);
        await page.evaluate(() => scrollBy(0, 20));
        await page.waitForFunction(() => scrollY === 20);
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        expect((await shared.boundingBox()).y).toBe(top - 20);
        expect((await panel('shared-2')).y).toBe(before.y - 20);
      } finally { await page.close(); }
    }
  }, 30000);

  test(`${engine}: a calendar stays on its own field through exit`, async () => {
    const browser = await suiteBrowser(engine);
    for (const fallback of [false, true]) {
      const page = await browser.newPage();
      try {
        if (fallback) await withoutAnchors(page);
        const warnings = [];
        page.on('console', message => {
          if (message.type() === 'warning' && message.text().includes('--field')) warnings.push(message.text());
        });
        await page.goto(`${server.url}calendar${fallback ? '--dev' : ''}/`);
        const button = page.locator('button').nth(6);
        const field = await button.locator('..').boundingBox();
        expect((await button.boundingBox()).x).toBeGreaterThan(field.x);
        await button.click();
        const panel = page.getByTestId('panel-7');
        if (fallback) await page.waitForFunction(() => document.getElementById('calendar-7').style.position === 'fixed');
        expect(await panel.boundingBox()).toMatchObject({x: field.x, y: field.y + field.height});
        await watch(page, 'panel-7');
        await panel.evaluate(node => node.hidePopover());
        const frames = (await exited(page)).filter(Boolean);
        expect(frames.length).toBeGreaterThan(2);
        expect(frames.every(frame => frame[3] === frames[0][3])).toBe(true);
        await button.locator('..').evaluate(field => field.style.display = 'contents');
        await button.click();
        if (fallback) await page.waitForFunction(() => document.getElementById('calendar-7').style.position === 'fixed');
        const invoker = await button.boundingBox();
        expect(await panel.boundingBox()).toMatchObject({x: invoker.x, y: invoker.y + invoker.height});
        expect(warnings).toHaveLength(fallback ? 1 : 0);
      } finally { await page.close(); }
    }
  }, 30000);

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

// Two cards of one component. A row in each runs the card's own action.
const cards = `keyframes out:
  to opacity=0

component App:
  state both = true
  action toggle:
    both = !both
  view:
    column:
      text "You can ask again" id="hint"
      button "Toggle" press=toggle
      Card(name="B")
      if both:
        Card(name="A")
component Row:
  props:
    label: string
    ask: action(string)
  view:
    button label press=ask(label)
component Card:
  props:
    name: string
  state pending: string? = none
  state log = ""
  derive target = match pending { case some(id) => id, case none => "-" }
  action ask(id: string):
    pending = some(id)
  action stop:
    close("remove")
  action finish:
    log = log + target
    pending = none
  view:
    column:
      Row(label=\`Ask \${name}\`, ask=ask)
      text \`\${target} \${log}\` testId=\`read-\${name}\`
      dialog id="remove" bind=pending close=finish aria-label=\`Remove \${name}\` testId=\`dialog-\${name}\` -exact-exit-animation="out 40ms linear both":
        button \`Cancel \${name}\` commandfor="remove" command="close" aria-describedby="hint"
        button \`Stop \${name}\` press=stop
        Footer(name=name, stop=stop)
component Footer:
  props:
    name: string
    stop: action
  view:
    row:
      button \`Back \${name}\` commandfor="remove" command="close"
      button \`Done \${name}\` press=stop
`;
const mounted = {name: 'Cards', app: {id: 'dev.exact.cards', name: 'Cards'}, web_mounted_references: true};

for (const engine of engines) {
  published(`each copy of a component opens and closes its own dialog (${engine})`,
    `copies-${engine}`, cards, '/', async page => {
      const read = card => page.getByTestId(`read-${card}`).textContent();
      const shows = (card, open, value) => page.waitForFunction(([card, open, value]) => {
        const part = name => document.querySelector(`[data-testid="${name}-${card}"]`);
        return part('dialog').matches(':modal') === open && part('read').textContent === value;
      }, [card, open, value]);
      const ways = {
        back: card => press(page, `Back ${card}`),
        done: card => press(page, `Done ${card}`),
        cancel: async card => {
          const button = page.getByRole('button', {name: `Cancel ${card}`});
          expect(await button.getAttribute('aria-describedby')).toBe('hint');
          await button.click();
        },
        escape: () => page.keyboard.press('Escape'),
        stop: card => press(page, `Stop ${card}`),
      };
      const log = {A: '', B: ''};
      for (const [card, other] of [['A', 'B'], ['B', 'A']]) for (const close of Object.values(ways)) {
        await press(page, `Ask ${card}`);
        await shows(card, true, `Ask ${card} ${log[card]}`);
        await shows(other, false, `- ${log[other]}`);
        await close(card);
        log[card] += `Ask ${card}`;
        await shows(card, false, `- ${log[card]}`);
        expect(await read(other)).toBe(`- ${log[other]}`);
      }
      await press(page, 'Toggle');
      await page.getByTestId('read-A').waitFor({state: 'detached'});
      await press(page, 'Ask B');
      await shows('B', true, `Ask B ${log.B}`);
      await press(page, 'Cancel B');
      await shows('B', false, `- ${log.B}Ask B`);
    }, [], {'app.json': JSON.stringify(mounted)}, engine);
}

published('a bound dialog at the root opens even when a child uses its ID', 'root-dialog', `component App:
  state pending: string? = none
  action ask:
    pending = some("root")
  action stop:
    close("remove")
  task start mount:
    after(1,ask)
  view:
    dialog id="remove" bind=pending aria-label="Root" testId="root":
      button "Finish" press=stop
      Child()
component Child:
  state pending: string? = none
  action ask:
    pending = some("child")
  view:
    column:
      button "Ask" press=ask
      dialog id="remove" bind=pending aria-label="Child" testId="child":
        button "Cancel" commandfor="remove" command="close"
`, '/', async page => {
  await page.getByTestId('root').waitFor();
  expect(await page.getByTestId('child').isVisible()).toBe(false);
  await press(page, 'Ask');
  await press(page, 'Cancel');
  await press(page, 'Finish');
  await page.getByTestId('root').waitFor({state: 'hidden'});
}, [], {'app.json': JSON.stringify(mounted)});

// Each dialog of these components has the ID of another one. The button that runs a close action is
// not always in the component that wrote it.
published('a close command means the dialog of the component that wrote it', 'written-close', `component App:
  state pending: string? = none
  action ask:
    pending = some("outer")
  action stop:
    close("remove")
  view:
    column:
      button "Ask outer" press=ask
      dialog id="remove" bind=pending aria-label="Outer" testId="outer":
        Child(stop=stop)
      Late()
component Child:
  props:
    stop: action
  state pending: string? = none
  action ask:
    pending = some("inner")
  action both:
    stop()
  action own:
    close("remove")
  view:
    column:
      button "Ask inner" press=ask
      dialog id="remove" bind=pending aria-label="Inner" testId="inner":
        button "Stop" press=stop
        button "Both" press=both
        button "Own" press=own
component Late:
  state pending: string? = none
  state due = false
  action ask:
    pending = some("late")
    due = true
  action stop:
    close("remove")
  task end when due:
    after(1, stop)
  view:
    column:
      button "Ask late" press=ask
      dialog id="remove" bind=pending aria-label="Late" testId="late":
        text "Late"
      text (due ? "asked" : "idle") testId="due"
`, '/', async page => {
  const opens = names => page.waitForFunction(names =>
    [...document.querySelectorAll('dialog[open]')].map(n => n.dataset.testid).join() === names, names);
  for (const [button, left] of [['Stop', 'inner'], ['Both', 'inner'], ['Own', 'outer']]) {
    await press(page, 'Ask outer');
    await press(page, 'Ask inner');
    await opens('outer,inner');
    await press(page, button);
    await opens(left);
    await page.keyboard.press('Escape');
    await opens('');
  }
  await press(page, 'Ask late');
  await page.waitForFunction(() => document.querySelector('[data-testid=due]').textContent === 'asked');
  await opens('');
}, [], {'app.json': JSON.stringify(mounted)});

published('a button that changes the dialog it names opens each one', 'changed-invoker', `component App:
  view:
    column:
      Card(name="A")
      Card(name="B")
      dialog id="other" aria-label="Other" testId="other":
        text "Other"
component Card:
  props:
    name: string
  state pending: string? = none
  state target = "remove"
  action swap:
    target = target == "remove" ? "other" : "remove"
  action ask:
    pending = some("x")
  view:
    column:
      button \`Swap \${name}\` press=swap
      button \`Ask \${name}\` press=ask
      button \`Go \${name}\` commandfor=target command="show-modal"
      dialog id="remove" bind=pending aria-label=\`Remove \${name}\` testId=\`dialog-\${name}\`:
        text "Remove"
`, '/', async page => {
  for (const id of ['dialog-A', 'other', 'dialog-A']) {
    await press(page, 'Go A');
    await page.getByTestId(id).waitFor();
    expect(await page.locator('dialog[open]').count()).toBe(1);
    await page.keyboard.press('Escape');
    await page.getByTestId(id).waitFor({state: 'hidden'});
    await press(page, 'Swap A');
  }
}, [], {'app.json': JSON.stringify(mounted)});

// The setting `web_mounted_references` is off here. A dialog with `bind` stands outside repeated rows.
for (const bound of [false, true])
  published(`the rows of a list open the ${bound ? 'bound ' : ''}dialog beside it`, `row-dialog-${bound}`, `component App:
  state shown = true
  action flip:
    shown = !shown
  view:
    column:
      button "Flip" press=flip
      if shown:
        ${bound ? 'Team(team="Blue")' : `for team in ["Red", "Blue"] key=team:
          Team(team=team)`}
component Team(team: string):
  state people = ["Ada", "Bo"]
  state who${bound ? ': string? = none' : ' = ""'}
  derive name = ${bound ? 'match who { case some(p) => p, case none => "" }' : 'who'}
  action ask(person: string):
    ${bound ? 'who = some(person)' : 'who = person\n    showModal("remove")'}
  action remove:
    people = people.filter(p => p != name)
    close("remove")
  view:
    column:
      for p in people key=p:
        Person(label=\`\${team} \${p}\`, person=p, ask=ask)
      dialog id="remove"${bound ? ' bind=who' : ''} aria-label=\`Remove \${name}?\` testId=team:
        text \`\${team} \${name}\` testId=\`\${team}-who\`
        button \`Remove from \${team}\` press=remove
component Person(label: string, person: string, ask: action(string)):
  view:
    button label press=ask(person)
`, '/', async page => {
    const opens = names => page.waitForFunction(names =>
      [...document.querySelectorAll('dialog[open]')].map(n => n.dataset.testid).join() === names, names);
    for (const flips of [0, 2]) {
      for (let i = 0; i < flips; i++) await press(page, 'Flip');
      for (const team of bound ? ['Blue'] : ['Blue', 'Red']) {
        await press(page, `${team} Bo`);
        await opens(team);
        expect(await page.getByTestId(`${team}-who`).textContent()).toBe(`${team} Bo`);
        await press(page, `Remove from ${team}`);
        await opens('');
        expect(await page.locator('button', {hasText: `${team} Bo`}).count()).toBe(0);
        expect(await page.locator('button', {hasText: `${team} Ada`}).count()).toBe(1);
      }
    }
  });

published('an invoker dialog gives its choice once', 'invoker-choice', `component App:
  state log = ""
  action finish(choice: string):
    log = log + choice + ";"
  view:
    column:
      text log testId="log"
      button "Ask" commandfor="d" command="show-modal"
      dialog id="d" close=finish closedby="any" aria-label="Confirm" width=260 height=180:
        button "Archive" commandfor="d" command="close" value="archive"
        button "Cancel" commandfor="d" command="close"
`, '/', async page => {
  let log = '';
  for (const end of ['Archive', 'Escape', 'Archive', 'Cancel', 'Archive', 'outside']) {
    await press(page, 'Ask');
    if (end === 'Escape') await page.keyboard.press(end);
    else if (end === 'outside') await page.mouse.click(4, 4);
    else await press(page, end);
    log += end === 'Archive' ? 'archive;' : ';';
    await page.waitForFunction(value => document.querySelector('[data-testid="log"]').textContent === value, log);
  }
});
