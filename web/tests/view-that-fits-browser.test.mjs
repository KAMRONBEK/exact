/** `-exact-view-that-fits` shows the first version that fits, as each browser lays it out. */
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { publishedPage, webPublisher } from './support/browser.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
// A box of 200 px stands in for the glyphs, whose widths differ between hosts.
const widths = [120, 190, 199, 200, 220];
const issue = `component App:
  state wide = 200
  state label = 200
  state size = 16
  state presses = 0
${widths.map(w => `  action to${w}:\n    wide = ${w}\n`).join('')}  action shorter:
    label = 150
  action longer:
    label = 201
  action more:
    presses = presses + 1
  view:
    column:
      row:
${widths.map(w => `        button "${w}" press=to${w} testId="to-${w}"\n`).join('')}        button "shorter" press=shorter testId="to-shorter"
        button "longer" press=longer testId="to-longer"
      text \`\${presses}\` testId="presses"
      view width=wide testId="parent":
        view -exact-view-that-fits="horizontal" testId="box":
          view width=label testId="full" role="group" aria-label="The label":
            text "Label" white-space="nowrap"
          row testId="short":
            view flex=1 min-width=0 role="group" aria-label="The label" testId="cut":
              text "Label" white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
            button "More" press=more testId="more" width=44 height=20
`;
let work, browser;
beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'view-that-fits-'));
  browser = await suiteBrowser(engine);
}, 120000);
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

/** Counts the layouts in which both versions, or neither, are in a painted frame. */
const watch = () => {
  window.errors = [];
  window.wrong = [];
  window.changes = 0;
  addEventListener('error', e => errors.push(e.message));
  const shown = id => document.querySelector(`[data-testid="${id}"]`)?.getClientRects().length > 0;
  let last;
  const frame = () => {
    if (document.querySelector('[data-testid="full"]')) {
      const now = [shown('full'), shown('short')].join();
      if (now === 'true,true' || now === 'false,false') wrong.push(now);
      if (last !== undefined && now !== last) changes++;
      last = now;
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
};
async function open(name, source, flags, run, manifest = {}) {
  const app = join(work, name);
  mkdirSync(app);
  writeFileSync(join(app, 'app.contract'), source);
  writeFileSync(join(app, 'app.json'), JSON.stringify({ app: { name: 'Fits', id: 'org.example.fits' }, ...manifest }));
  const page = await publishedPage(app, join(app, 'out'), browser, { flags, init: watch });
  try {
    await run(page);
    expect(await page.evaluate(() => window.errors)).toEqual([]);
  } finally {
    await page.context().close();
  }
}
const frames = page => page.evaluate(() => new Promise(done => {
  let n = 4;
  const step = () => n-- ? requestAnimationFrame(step) : done();
  step();
}));
const press = async (page, id) => {
  await page.getByTestId(`to-${id}`).click();
  await frames(page);
};
const shown = async (page, ...ids) => {
  const visible = await Promise.all(ids.map(id => page.getByTestId(id).isVisible()));
  return ids.filter((_, i) => visible[i]);
};
const width = (page, id) => page.getByTestId(id).evaluate(node => node.getBoundingClientRect().width);

for (const [mode, flags] of [['release', []], ['development', ['--dev']]]) {
  test(`the button is there only while the label does not fit (${mode})`, () => open(mode, issue, flags, async page => {
    await frames(page);
    let changes = 0, last = 'full';
    expect(await shown(page, 'full', 'short', 'more')).toEqual(['full']);
    for (const [to, version] of [
      [199, 'short'], [200, 'full'], [120, 'short'], [200, 'full'], [190, 'short'], [220, 'full'], [199, 'short'],
      ['shorter', 'full'], ['longer', 'short'], [220, 'full'], [200, 'short'],
    ]) {
      await press(page, to);
      if (version !== last) changes++;
      last = version;
      expect(await shown(page, 'full', 'short', 'more'), `${to}`).toEqual(version === 'full' ? ['full'] : ['short', 'more']);
      expect(await width(page, 'box'), `${to}`).toBeCloseTo(await width(page, 'parent'), 1);
      // A screen reader hears one label, and the button only when it is there.
      expect(await page.getByRole('group', { name: 'The label' }).count(), `${to}`).toBe(1);
      expect(await page.getByRole('button', { name: 'More' }).count(), `${to}`).toBe(version === 'full' ? 0 : 1);
    }
    await page.getByTestId('more').click();
    await frames(page);
    expect(await page.getByTestId('presses').textContent()).toBe('1');
    // Each frame had one version, and each change of the width at most one change.
    expect(await page.evaluate(() => [window.wrong, window.changes])).toEqual([[], changes]);
  }), 60000);
}

const still = `component App:
  view:
    column:
      view width="50%" testId="parent":
        view -exact-view-that-fits="horizontal" testId="box" padding-left=10 padding-right=10 box-sizing="border-box":
          view width=280 height=10 margin-left=6 margin-right=4 testId="full"
          view testId="short":
            row:
              view width=40 height=10 flex-shrink=0
              view -exact-view-that-fits="horizontal" testId="inner":
                view width=200 height=10 testId="wide"
                view height=10 testId="narrow"
          view height=10 testId="last"
      row:
        view -exact-view-that-fits="horizontal" testId="natural":
          view width=100 height=10
          view width=20 height=10
        view width=30 height=10 testId="beside"
`;
test('a page without a session follows its window, with one box in another', () => open('still', still, [], async page => {
  const ids = ['full', 'wide', 'narrow', 'last'];
  // The box holds half the window less 20 px. The versions ask for 290 and 240.
  for (const [window, version] of [[620, 'full'], [618, 'wide'], [520, 'wide'], [518, 'last'], [700, 'full'], [520, 'wide']]) {
    await page.setViewportSize({ width: window, height: 400 });
    await frames(page);
    expect(await shown(page, ...ids), `${window}`).toEqual([version]);
  }
  // A box in a row is as wide as its first version.
  expect(await width(page, 'natural')).toBe(100);
}), 60000);

const kept = `component App:
  state wide = 300
  state typed = "a"
  action narrow:
    wide = 100
  action broad:
    wide = 300
  view:
    column:
      button "narrow" press=narrow testId="to-narrow"
      button "broad" press=broad testId="to-broad"
      view width=wide:
        view -exact-view-that-fits="horizontal":
          view width=200 height=50 overflow-y="auto" testId="full":
            view height=500
          text "short" testId="short"
`;
test('a version keeps its scroll offset while the box is measured', () => open('kept', kept, [], async page => {
  await frames(page);
  await page.getByTestId('full').evaluate(node => node.scrollTop = 120);
  await page.getByTestId('full').evaluate(node => node.parentElement.append(document.createComment('')));
  await frames(page);
  expect(await page.getByTestId('full').evaluate(node => node.scrollTop)).toBe(120);
  await press(page, 'narrow');
  expect(await shown(page, 'full', 'short')).toEqual(['short']);
  await press(page, 'broad');
  expect(await shown(page, 'full', 'short')).toEqual(['full']);
}), 60000);
test('a stylesheet that narrows the box in the frame of another change counts in that frame', () => open('same-frame', kept, [], async page => {
  await frames(page);
  const painted = await page.evaluate(() => new Promise(done => {
    const full = document.querySelector('[data-testid="full"]'), box = full.parentElement;
    const sheet = document.createElement('style');
    sheet.textContent = `#${box.parentElement.id = 'narrowed'}{width:100px!important}`;
    requestAnimationFrame(() => box.append(document.createComment('')));
    requestAnimationFrame(() => {
      document.head.append(sheet);
      // The task after this frame reads what the frame painted.
      const after = new MessageChannel();
      after.port1.onmessage = () => done(['full', 'short'].filter(id => document.querySelector(`[data-testid="${id}"]`).getClientRects().length));
      after.port2.postMessage(0);
    });
  }));
  expect(painted).toEqual(['short']);
}), 60000);

const nested = last => `component App:
  state wide = 200
  state first = 150
  state there = true
  action narrow:
    wide = 100
  action broad:
    wide = 200
  action shrink:
    first = 60
  action grow:
    first = 150
  action toggle:
    there = !there
  view:
    column:
${['narrow', 'broad', 'shrink', 'grow', 'toggle'].map(id => `      button "${id}" press=${id} testId="to-${id}"\n`).join('')}      view width=wide:
        view -exact-view-that-fits="horizontal" display=(there ? "block" : "none"):
          view width=180 height=10 testId="full"
          view -exact-view-that-fits="horizontal":
            view width=first height=10 testId="wide"
            view height=10 testId="narrow"
${last ? '          view height=10 testId="last"\n' : ''}`;
for (const [name, last, steps] of [
  ['between two others', true, [
    ['narrow', 'last'], ['shrink', 'wide'], ['grow', 'last'], ['shrink', 'wide'], ['broad', 'full'], ['grow', 'full'],
    ['narrow', 'last'], ['toggle', ''], ['shrink', ''], ['toggle', 'wide'],
  ]],
  ['at the end', false, [
    ['narrow', 'narrow'], ['broad', 'full'], ['shrink', 'full'], ['narrow', 'wide'], ['broad', 'full'], ['grow', 'full'],
    ['narrow', 'narrow'], ['toggle', ''], ['shrink', ''], ['toggle', 'wide'],
  ]],
]) test(`a box in a version that is not on screen is measured and has chosen when it appears, ${name}`, () => open(`nested-${last}`, nested(last), [], async page => {
  const ids = ['full', 'wide', 'narrow', ...last ? ['last'] : []];
  // Each different set of versions that was in a painted frame.
  await page.evaluate(ids => {
    window.seen = [];
    const frame = () => {
      const now = ids.filter(id => document.querySelector(`[data-testid="${id}"]`).getClientRects().length).join();
      if (now !== seen.at(-1)) seen.push(now);
      requestAnimationFrame(frame);
    };
    frame();
  }, ids);
  await frames(page);
  const versions = ['full'];
  for (const [to, version] of steps) {
    await press(page, to);
    expect((await shown(page, ...ids)).join(), to).toBe(version);
    if (version !== versions.at(-1)) versions.push(version);
  }
  expect(await page.evaluate(() => seen)).toEqual(versions);
}), 60000);

// The boxes of the shared engine's tests (engine/core-engine/tests/contract/view_that_fits.rs).
const percentages = ['width="100%"', 'margin-left="100%"', 'padding-left="100%"', 'min-width="150%"', 'max-width="50%"'];
test('a percentage does not count for the width of a version', () => open('percentages', `component App:
  view:
    column:
${percentages.map((style, i) => `      row width=5000:
        view -exact-view-that-fits="horizontal" testId="box${i}":
          view ${style} testId="first${i}":
            view width=100 height=10
          view width=20 height=10 testId="second${i}"
`).join('')}      row width=60:
        view -exact-view-that-fits="horizontal" testId="one":
          view width=100 height=10
`, [], async page => {
  await frames(page);
  for (const [i, style] of percentages.entries()) {
    expect(await width(page, `box${i}`), style).toBe(100);
    expect(await page.getByTestId(`second${i}`).isVisible(), style).toBe(false);
  }
  // One version is contained too.
  expect(await width(page, 'one')).toBe(60);
}), 60000);

const chain = [...Array.from({ length: 29 }, (_, i) => [1190 - 20 * i, 20 * i + 20]), [100, 600], [100, 10]];
test('a box that does not settle shows its last version', () => open('chain', `component App:
  state wide = 2000
  action narrow:
    wide = 1200
  view:
    column:
      button "n" press=narrow testId="to-narrow"
      view display="grid" grid-template-columns="auto 1fr" width=wide:
        view aspect-ratio=1
        view -exact-view-that-fits="horizontal":
${chain.map(([w, h], i) => `          view width=${w} height=${h} testId="v${i}"\n`).join('')}`, [], async page => {
  await frames(page);
  expect(await shown(page, 'v0', 'v29', 'v30')).toEqual(['v0']);
  await press(page, 'narrow');
  expect(await shown(page, 'v0', 'v29', 'v30')).toEqual(['v30']);
}), 60000);

test('a turn that writes the style of a box leaves its choice and its width', () => open('turn', `component App:
  state thick = false
  state there = true
  action pad:
    thick = !thick
  action toggle:
    there = !there
  view:
    column:
      button "pad" press=pad testId="to-pad"
      button "toggle" press=toggle testId="to-toggle"
      row width=90:
        view -exact-view-that-fits="horizontal" testId="box" padding-top=(thick ? 2 : 1) display=(there ? "block" : "none"):
          view width=100 height=10 testId="full"
          view width=20 height=10 testId="short"
      row:
        view -exact-view-that-fits="horizontal" testId="natural" padding-top=(thick ? 2 : 1) display=(there ? "block" : "none"):
          view width=100 height=10
          view width=20 height=10
`, [], async page => {
  await frames(page);
  // The turn runs in the click. What the page has before anything else runs is what the turn left.
  const click = id => page.evaluate(id => {
    const at = id => document.querySelector(`[data-testid="${id}"]`);
    at(id).click();
    const shown = ['full', 'short'].filter(id => at(id).getClientRects().length);
    return [getComputedStyle(at('box')).paddingTop, shown.join(), at('natural').getBoundingClientRect().width];
  }, id);
  expect(await click('to-pad')).toEqual(['2px', 'short', 100]);
  await frames(page);
  await click('to-toggle');
  await frames(page);
  expect((await click('to-pad'))[1]).toBe('');
  await frames(page);
  expect(await click('to-toggle')).toEqual(['1px', 'short', 100]);
}), 60000);

test('a windowed row can be given to an item with a box and to one without', () => open('window', `component App:
  view:
    list virtualized=true height=200 estimated-item-height=20 testId="list":
      for i in range(400) key=i:
        column height=20 width=90:
          if i % 40 < 20:
            view -exact-view-that-fits="horizontal":
              view width=100 height=20
              text \`fits \${i}\`
          else:
            view:
              view width=10 height=10
              text \`plain \${i}\`
`, [], async page => {
  const wrong = () => page.getByTestId('list').evaluate(list => {
    const words = [...list.querySelectorAll('*')].filter(node => !node.childElementCount && /^(fits|plain) \d+$/.test(node.textContent));
    return words.flatMap(word => {
      const row = word.parentElement, [first, second] = [...row.children].map(node => node.getClientRects().length);
      const fits = word.textContent.startsWith('fits');
      return first === (fits ? 0 : 1) && second === 1 && getComputedStyle(row).display === 'block' ? [] : [word.textContent];
    }).concat(words.length ? [] : ['no rows']);
  });
  await frames(page);
  expect(await wrong()).toEqual([]);
  for (const top of [400, 800, 600, 1300, 0, 2100, 500]) {
    await page.getByTestId('list').evaluate((list, top) => list.scrollTop = top, top);
    await frames(page);
    await frames(page);
    expect(await wrong(), `${top}`).toEqual([]);
  }
}), 60000);

test('an embedded module that has ended leaves no listener', async () => {
  const app = join(work, 'embed'), site = join(app, 'out');
  mkdirSync(app);
  writeFileSync(join(app, 'app.contract'), kept);
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Fits","id":"org.example.fits"}}');
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--embed', '--history', 'memory']);
  expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
  const page = await browser.newPage();
  try {
    await page.route('https://app.test/**', route => {
      const path = new URL(route.request().url()).pathname;
      return path === '/'
        ? route.fulfill({ contentType: 'text/html', body: '<!doctype html><div></div>' })
        : route.fulfill({ path: join(site, path) });
    });
    await page.goto('https://app.test/');
    const [mounted, ended] = await page.evaluate(async () => {
      const root = document.querySelector('div'), loads = new Set();
      const proto = EventTarget.prototype, { addEventListener, removeEventListener } = proto;
      proto.addEventListener = function (type, run, options) {
        if (type === 'load' && options === true) loads.add(run);
        addEventListener.call(this, type, run, options);
      };
      proto.removeEventListener = function (type, run, options) {
        loads.delete(run);
        removeEventListener.call(this, type, run, options);
      };
      const app = await (await import('/index.js')).mount(root);
      const before = loads.size;
      app.destroy();
      return [before, loads.size];
    });
    expect([mounted > 0, ended]).toEqual([true, 0]);
  } finally {
    await page.context().close();
  }
}, 60000);

test('vertical fits the wrapped message above the focused button', () => open('vertical', `component App:
  state large = false
  state message = "We need your permission to continue. Check the settings on this device."
  action resize:
    large = !large
  view:
    column height="100dvh":
      view -exact-view-that-fits="vertical" flex=1 min-height=0 testId="box" padding=5 box-sizing="border-box":
        column gap=8 testId="full":
          view width=64 height=64
          text message font-size=(large ? 32 : 16) testId="label"
        scroll testId="short":
          text message font-size=(large ? 32 : 16)
      button "Continue" height=40 press=resize testId="next"
`, [], async page => {
  const button = page.getByTestId('next');
  await button.focus();
  const check = async (width, height, version) => {
    await page.setViewportSize({ width, height });
    await frames(page);
    expect(await shown(page, 'full', 'short'), `${width} × ${height}`).toEqual([version]);
    expect(await button.evaluate(node => node === document.activeElement)).toBe(true);
  };
  await check(280, 500, 'full');
  const natural = await page.getByTestId('full').evaluate(node => Math.ceil(node.getBoundingClientRect().height));
  const fits = natural + 10 + 40;
  await check(280, fits, 'full');
  await check(280, fits - 1, 'short');
  await check(160, fits, 'short');
  await check(280, fits, 'full');
  await button.press('Enter');
  await check(280, fits, 'short');
  await check(280, 90, 'short');
  const port = await page.getByTestId('short').evaluate(node => {
    node.scrollTop = 10;
    return [node.clientHeight, node.scrollTop];
  });
  expect(port).toEqual([40, 10]);
  await button.press('Enter');
  await check(280, fits, 'full');
  expect(await page.evaluate(() => [window.wrong, window.changes])).toEqual([[], 4]);
}), 60000);

test('vertical versions use the panel height for scrolling and nested choices', () => open('vertical-nested', `component App:
  state tall = 60
  state first = 80
  action grow:
    tall = 80
  action change:
    first = 81
  view:
    column:
      view -exact-view-that-fits="vertical" height=tall:
        view height=100 testId="art"
        scroll testId="port":
          view height=500
        view height=10 testId="last"
      view -exact-view-that-fits="vertical" height=tall:
        view -exact-view-that-fits="vertical" height="100%":
          view height=first testId="full"
          view height=20 testId="short"
        view height=20 testId="outer"
      button "Grow" press=grow testId="to-grow"
      button "Change" press=change testId="to-change"
`, [], async page => {
  const ids = ['art', 'port', 'last', 'full', 'short', 'outer'];
  await frames(page);
  expect(await shown(page, ...ids)).toEqual(['port', 'short']);
  await press(page, 'grow');
  expect(await shown(page, ...ids)).toEqual(['port', 'full']);
  await press(page, 'change');
  expect(await shown(page, ...ids)).toEqual(['port', 'short']);
  expect(await page.getByTestId('port').evaluate(node => [node.clientHeight, node.scrollHeight])).toEqual([80, 500]);
}), 60000);

test('vertical compares the margin box to the content height', () => open('vertical-margins', `component App:
  state tall = 50
  action less:
    tall = tall - 1
  view:
    column:
      view -exact-view-that-fits="vertical" height=tall padding=5 box-sizing="content-box":
        view height=45 margin-top=2 margin-bottom=3 testId="first"
        view height=49 testId="second"
        view height=80 testId="last"
      view -exact-view-that-fits="vertical" height=tall testId="plain":
        view height=45 margin-top=2 margin-bottom=3 testId="full"
        view height=10 testId="short"
      button "Less" press=less testId="to-less"
`, [], async page => {
  const ids = ['first', 'second', 'last', 'full', 'short'];
  await frames(page);
  expect(await shown(page, ...ids)).toEqual(['first', 'full']);
  expect(await page.getByTestId('plain').evaluate(node => node.firstElementChild.getBoundingClientRect().top - node.getBoundingClientRect().top)).toBe(2);
  await press(page, 'less');
  expect(await shown(page, ...ids)).toEqual(['second', 'short']);
  await press(page, 'less');
  expect(await shown(page, ...ids)).toEqual(['last', 'short']);
}), 60000);

test('a resized inner box changes the vertical choice around it', () => open('vertical-ancestor', `component App:
  view:
    view -exact-view-that-fits="vertical" height=60:
      view -exact-view-that-fits="vertical" height=50 testId="full":
        view height=45
        view height=10
      view height=20 testId="short"
`, [], async page => {
  await frames(page);
  expect(await shown(page, 'full', 'short')).toEqual(['full']);
  await page.addStyleTag({ content: '[data-testid=full]{height:70px!important}' });
  await frames(page);
  expect(await shown(page, 'full', 'short')).toEqual(['short']);
}), 60000);

test('vertical maximum height keeps margins inside and lets percentages follow content', () => open('vertical-limit', `component App:
  state limit = 100
  action resize:
    limit = (limit == 100 ? 99 : 100)
  view:
    view:
      view -exact-view-that-fits="vertical" max-height=limit testId="box":
        view height=80 margin-top=10 margin-bottom=10 testId="full"
        view height=20 testId="short"
      view -exact-view-that-fits="vertical" max-height=limit:
        view height="100%" testId="percent":
          view height=50
        view height=60
        view height=20
      button "Resize" press=resize testId="to-resize"
`, [], async page => {
  await frames(page);
  const height = id => page.getByTestId(id).evaluate(n => n.clientHeight);
  const sizes = () => Promise.all([height('box'), height('full'), height('short'), height('percent')]);
  const initial = await sizes();
  await press(page, 'resize');
  const smaller = await sizes();
  await press(page, 'resize');
  expect([initial, smaller, await sizes()]).toEqual([[100, 80, 0, 50], [20, 0, 20, 50], [100, 80, 0, 50]]);
}), 60000);

test('sibling buttons keep focus and shortcuts when only the first label runs out of room', () => open('actions', `component App:
  state presses = 0
  action add:
    presses = presses + 1
  view:
    column:
      row gap=8 testId="pair" width=232:
        button appearance="none" flex=1 min-width=0 padding=4 press=add aria-label="First" aria-keyshortcuts="F3":
          view -exact-view-that-fits="horizontal-group":
            row gap=8 testId="one":
              text "+" width=16
              text "First" width=80
            row gap=2 testId="a":
              text "+" width=16
              text "A"
        button appearance="none" flex=1 min-width=0 padding=4 press=add aria-label="Second" aria-keyshortcuts="F2" testId="second":
          view -exact-view-that-fits="horizontal-group":
            row gap=8 testId="two":
              text "+" width=16
              text "Next" width=42
            row gap=2 testId="b":
              text "+" width=16
              text "B"
      text \`\${presses}\` testId="count"
`, [], async page => {
  await page.getByTestId('second').evaluate(button => {
    button.focus();
    button.onblur = () => window.errors.push('lost focus');
  });
  let count = 0;
  for (const w of [232, 230, 232]) {
    await page.getByTestId('pair').evaluate((pair, w) => pair.style.width = w + 'px', w);
    await frames(page);
    expect(await width(page, 'second')).toBe((w - 8) / 2);
    expect(await shown(page, 'one', 'two', 'a', 'b')).toEqual(w === 232 ? ['one', 'two'] : ['a', 'b']);
    expect(await page.getByRole('button').count()).toBe(2);
    expect(await page.getByTestId('second').evaluate(b => b === document.activeElement)).toBe(true);
    for (const key of ['F2', 'F3']) {
      expect(await page.locator(`button[aria-keyshortcuts="${key}"]`).count()).toBe(1);
      await page.keyboard.press(key);
      await frames(page);
      expect(await page.getByTestId('count').textContent()).toBe(String(++count));
    }
  }
  // Editing one full label must update its peer, even when neither box resizes.
  for (const size of [81, 80]) {
    await page.getByTestId('one').evaluate((row, n) => row.lastElementChild.style.width = n + 'px', size);
    await frames(page);
    expect(await shown(page, 'one', 'two', 'a', 'b')).toEqual(size === 80 ? ['one', 'two'] : ['a', 'b']);
  }
}, { web_shortcuts: {} }));

test('a group follows participating controls without measuring unrelated choices', () => open('group', `component App:
  state extra = false
  action toggle:
    extra = !extra
  view:
    column:
      row:
        view width=100 testId="left":
          view -exact-view-that-fits="horizontal-group" testId="choice":
            view width=101 height=10 testId="one"
            view width=90 height=10 testId="two"
            view width=80 height=10 testId="three"
        view width=100:
          view -exact-view-that-fits="horizontal-group":
            view width=90 height=10 testId="first"
            view width=80 height=10 testId="last"
        if extra:
          view width=100:
            view -exact-view-that-fits="horizontal-group":
              view width=90 height=10 testId="start"
              view width=101 height=10 testId="middle"
              view width=80 height=10 testId="end"
        view width=100:
          view -exact-view-that-fits="horizontal-group"
        view width=100:
          view -exact-view-that-fits="horizontal" testId="other":
            view width=90 height=10 testId="alone"
            view width=80 height=10
      button "Toggle" press=toggle testId="to-toggle"
`, [], async page => {
  const ids = ['one', 'two', 'three', 'first', 'last', 'start', 'middle', 'end', 'alone'];
  await frames(page);
  expect(await shown(page, ...ids)).toEqual(['two', 'last', 'alone']);
  await page.getByTestId('other').evaluate(other => {
    window.measures = 0;
    new MutationObserver(rows => window.measures += rows.length)
      .observe(other, { attributeFilter: ['data-exact-fit-measure'] });
  });
  await press(page, 'toggle');
  expect(await shown(page, ...ids)).toEqual(['three', 'last', 'end', 'alone']);
  await press(page, 'toggle');
  expect(await shown(page, ...ids)).toEqual(['two', 'last', 'alone']);
  for (const display of ['none', 'block']) {
    await page.getByTestId('left').evaluate((node, value) => node.style.display = value, display);
    await frames(page);
    expect(await shown(page, ...ids)).toEqual(display === 'none' ? ['first', 'alone'] : ['two', 'last', 'alone']);
  }
  // A recycled view can stop sharing its choice without changing size.
  for (const axis of ['', 'horizontal-group']) {
    await page.getByTestId('choice').evaluate((node, axis) => node.setAttribute('data-exact-view-that-fits', axis), axis);
    await frames(page);
    expect(await shown(page, ...ids)).toEqual(['two', axis ? 'last' : 'first', 'alone']);
  }
  await page.getByTestId('one').evaluate(node => node.style.width = '100px');
  await frames(page);
  expect(await shown(page, ...ids)).toEqual(['one', 'first', 'alone']);
  expect(await page.evaluate(() => window.measures)).toBe(0);
}), 60000);

test('views without a grandparent choose alone', () => open('standalone', `component App:
  view:
    column:
      view -exact-view-that-fits="horizontal-group" width=100:
        view width=101 height=10 testId="one"
        view width=80 height=10 testId="a"
      view -exact-view-that-fits="horizontal-group" width=100:
        view width=90 height=10 testId="two"
        view width=80 height=10 testId="b"
`, [], async page => {
  await frames(page);
  expect(await shown(page, 'one', 'two', 'a', 'b')).toEqual(['two', 'a']);
}), 60000);
