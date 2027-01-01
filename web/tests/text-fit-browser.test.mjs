/** How the browser fits paragraphs and single-line input hints. */
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { publishedPage, webPublisher } from './support/browser.mjs';

const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const long = 'A long flashcard sentence that wraps across lines and should shrink to fit';
const live = `component App:
  state words = ${JSON.stringify(long)}
  state wide = 200
  state high = 60
  state fits = true
  action short:
    words = "Short"
  action long:
    words = ${JSON.stringify(long)}
  action wider:
    wide = 320
  action higher:
    high = 90
  action off:
    fits = false
  view:
    column gap=8:
      row gap=4:
        button "Short" press=short testId="to-short"
        button "Long" press=long testId="to-long"
        button "Wider" press=wider testId="to-wider"
        button "Higher" press=higher testId="to-higher"
        button "Off" press=off testId="to-off"
      column width=wide gap=8:
        text words testId="clamp" font-size=28 line-clamp=2 text-fit="shrink 25%"
        text words testId="height" font-size=28 height=60 overflow="hidden" text-fit="shrink 25%"
        column height=high text-fit=(fits ? "shrink 25%" : "none"):
          text words testId="parent" font-size=28 min-height=0 overflow="hidden"
        text testId="runs" font-size=28 line-clamp=2 text-fit="shrink 25%":
          text words
          text " loud" font-size=42 testId="loud"
        text "Donaudampfschifffahrtsgesellschaft" testId="word" font-size=28 text-fit="shrink 25%"
        text words testId="limit" font-size=28 line-clamp=2 text-fit="shrink 90%"
`;
const still = `component App:
  view:
    column width=200:
      text ${JSON.stringify(long)} testId="clamp" font-size=28 line-clamp=2 text-fit="shrink 25%"
`;
let work, browser;
beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'text-fit-'));
  browser = await suiteBrowser(engine);
}, 120000);
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

async function open(name, source, flags, run, on = browser) {
  const app = join(work, name);
  mkdirSync(app);
  writeFileSync(join(app, 'app.contract'), source);
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Fit","id":"org.example.fit"}}');
  // The window also hears of a ResizeObserver that changes what it observes.
  const init = () => { window.errors = []; addEventListener('error', e => errors.push(e.message)); };
  const page = await publishedPage(app, join(app, 'out'), on, { flags, init });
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
const size = (page, id) => page.getByTestId(id).evaluate(node => parseFloat(getComputedStyle(node).fontSize));
/** Whether the text overflows its box at its size, and at one half a pixel larger. */
const over = (page, id) => page.getByTestId(id).evaluate(node => {
  const own = node.style.fontSize, priority = node.style.getPropertyPriority('font-size');
  const overflows = () => node.scrollHeight > node.clientHeight || node.scrollWidth > node.clientWidth;
  const now = overflows();
  node.style.fontSize = parseFloat(getComputedStyle(node).fontSize) + 0.5 + 'px';
  const larger = overflows();
  node.style.setProperty('font-size', own, priority);
  return [now, larger];
});

for (const [mode, flags] of [['release', []], ['development', ['--dev']]]) {
  test(`a text takes the largest size that fits its lines, box and words (${mode})`, () => open(mode, live, flags, async page => {
    await frames(page);
    const sizes = {};
    for (const id of ['clamp', 'height', 'parent', 'word']) {
      sizes[id] = await size(page, id);
      expect(sizes[id], id).toBeGreaterThan(7);
      expect(sizes[id], id).toBeLessThan(28);
      expect(await over(page, id), id).toEqual([false, true]);
    }
    // Firefox rounds each computed size to 1/60 px.
    const loud = await size(page, 'loud'), runs = await size(page, 'runs');
    expect(Math.abs(loud - 1.5 * runs)).toBeLessThan(0.025);
    expect(await size(page, 'runs')).toBeLessThan(sizes.clamp);
    // At its limit a text is cut off.
    expect(await size(page, 'limit')).toBeCloseTo(25.2, 1);
    expect((await over(page, 'limit'))[0]).toBe(true);

    await press(page, 'higher');
    expect(await size(page, 'parent')).toBeGreaterThan(sizes.parent);
    expect(await over(page, 'parent')).toEqual([false, true]);

    await press(page, 'wider');
    for (const id of ['clamp', 'height']) {
      expect(await size(page, id), id).toBeGreaterThan(sizes[id]);
      expect(await over(page, id), id).toEqual([false, true]);
    }

    await press(page, 'short');
    for (const id of ['clamp', 'height', 'parent', 'limit']) expect(await size(page, id), id).toBe(28);
    await press(page, 'long');
    expect(await over(page, 'clamp')).toEqual([false, true]);

    await press(page, 'off');
    expect(await size(page, 'parent')).toBe(28);
  }), 60000);
}

test('a page without a session shrinks its text too, also in a browser without `text-fit`', async () => {
  // Only Chromium has the property, and a switch turns it off.
  const without = engine === 'chromium' ? await suiteBrowser(engine, { args: ['--disable-blink-features=CssTextFit'] }) : browser;
  for (const [name, on] of [['still', browser], ['without', without]]) await open(name, still, [], async page => {
    await frames(page);
    expect(await page.evaluate(() => 'textFit' in document.body.style)).toBe(name === 'still' && engine === 'chromium');
    expect(await over(page, 'clamp')).toEqual([false, true]);
  }, on);
}, 60000);

async function embedded(name, source, run) {
  const app = join(work, name), site = join(app, 'out');
  mkdirSync(app);
  writeFileSync(join(app, 'app.contract'), source);
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Fit","id":"org.example.fit"}}');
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
    await run(page);
  } finally {
    await page.context().close();
  }
}

test('an embedded module shrinks its text too', () => embedded('embed', live, async page => {
  await page.evaluate(async () => { (await import('/index.js')).mount(document.querySelector('div')); });
  await frames(page);
  const whole = await size(page, 'clamp');
  expect(await over(page, 'clamp')).toEqual([false, true]);
  await press(page, 'wider');
  expect(await size(page, 'clamp')).toBeGreaterThan(whole);
  expect(await over(page, 'clamp')).toEqual([false, true]);
}), 60000);

test('page styles can equal the last fitted size and the browser override', () => open('edits', `component App:
  state words = ${JSON.stringify(long)}
  state big = true
  action change:
    big = false
  action short:
    words = "Short"
  view:
    column width=200:
      button "Change" press=change testId="to-change"
      button "Short" press=short testId="to-short"
      text words testId="size" height=60 overflow="hidden" font-size=(big ? 40 : 20) text-fit="shrink 50%"
      text words testId="fit" height=60 overflow="hidden" font-size=28 text-fit=(big ? "shrink 25%" : "none")
`, [], async page => {
  await frames(page);
  expect(await size(page, 'size')).toBe(20);
  expect(await size(page, 'fit')).toBeLessThan(28);
  await press(page, 'change');
  expect(await size(page, 'fit')).toBe(28);
  const fit = await page.getByTestId('fit').evaluate(node => getComputedStyle(node).textFit);
  expect(fit ?? 'none').toBe('none');
  expect(await over(page, 'size')).toEqual([false, true]);
  await press(page, 'short');
  expect(await size(page, 'size')).toBe(20);
}));

test('revealing a fixed box, breaking a word and changing the root size refit the text', () => open('styles', `component App:
  state shown = false
  state breaks = false
  action show:
    shown = true
  action wrap:
    breaks = true
  action enlarge:
    setRootFontSize(24)
  view:
    column:
      button "Show" press=show testId="to-show"
      button "Wrap" press=wrap testId="to-wrap"
      button "Enlarge" press=enlarge testId="to-enlarge"
      column display=(shown ? "flex" : "none"):
        column width=200 height=60:
          text ${JSON.stringify(long)} testId="hidden" width=200 height=60 font-size=28 overflow="hidden" text-fit="shrink 25%"
      column width=200 height=100 overflow-wrap=(breaks ? "anywhere" : "normal"):
        text "Donaudampfschifffahrtsgesellschaft" testId="wrap" font-size=28 text-fit="shrink 25%"
      column width=200 height=100 font-size=16:
        text ${JSON.stringify(long)} testId="reader" font-size="1.5rem" line-clamp=2 text-fit="shrink 90%"
`, [], async page => {
  await frames(page);
  expect(await page.getByTestId('hidden').isVisible()).toBe(false);
  await press(page, 'show');
  expect(await over(page, 'hidden')).toEqual([false, true]);
  expect(await size(page, 'wrap')).toBeLessThan(28);
  await press(page, 'wrap');
  expect(await size(page, 'wrap')).toBe(28);
  expect(await size(page, 'reader')).toBeCloseTo(21.6, 1);
  await press(page, 'enlarge');
  expect(await size(page, 'reader')).toBeCloseTo(32.4, 1);
}));

test('a font that finishes loading changes the size in a fixed box', () => open('font', `component App:
  view:
    column width=200:
      text "iiiiiiiiiiiiiiiiiiiiiiii" testId="word" font-family="Card, monospace" font-size=28 height=60 text-fit="shrink 25%"
      input aria-label="Letters" placeholder=["iiiiiiiiiiiiiiii", "i"] width=180 font-family="Card, monospace" font-size=28
`, [], async page => {
  const hint = () => page.locator('input').getAttribute('placeholder');
  await frames(page);
  expect(await hint()).toBe('i');
  expect(await size(page, 'word')).toBeLessThan(20);
  await page.route('**/card.ttf', route => route.fulfill({ path: join(import.meta.dir, 'fixtures/InterVariable.ttf') }));
  await page.evaluate(async () => {
    const face = new FontFace('Card', 'url(/card.ttf)');
    document.fonts.add(face);
    await face.load();
    await document.fonts.ready;
  });
  await frames(page);
  expect(await hint()).toBe('iiiiiiiiiiiiiiii');
  expect(await size(page, 'word')).toBe(28);
}));

test('a fitted paragraph grows past the panel at its limit and refits on resize', () => open('panel', `component App:
  view:
    scroll testId="panel" height=96 width="100%":
      text ${JSON.stringify(long + '\nLast line')} testId="card" white-space="pre-wrap" user-select="text" font-size=24 min-height=96 flex-shrink=0 text-fit="shrink 75%"
`, [], async page => {
  await page.getByTestId('card').evaluate(node => getSelection().selectAllChildren(node));
  for (const width of [140, 1100, 140]) {
    await page.setViewportSize({ width, height: 400 });
    await frames(page);
    const narrow = width === 140;
    expect(await size(page, 'card')).toBe(narrow ? 18 : 24);
    expect(await page.evaluate(() => getSelection().toString())).toBe(long + '\nLast line');
    const panel = page.getByTestId('panel');
    expect(await panel.evaluate(node => {
      node.scrollTop = node.scrollHeight;
      return node.scrollTop > 0;
    })).toBe(narrow);
    expect(await page.getByTestId('card').evaluate(node => {
      const range = document.createRange();
      range.selectNodeContents(node);
      const panel = node.parentElement.getBoundingClientRect();
      return range.getBoundingClientRect().bottom <= panel.bottom + 1;
    })).toBe(true);
  }
  expect(await page.evaluate(() => {
    getSelection().removeAllRanges();
    return [window.find('Last line'), window.find('Last line')];
  })).toEqual([true, false]);
}));

test('a minimum leaves room for padding and yields to a taller box', () => open('minimum', `component App:
  state high = 96.1
  action grow:
    high = 160
  view:
    column width=200:
      button "Grow" testId="to-grow" press=grow
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="lines" min-height="2lh" font-size=24 text-fit="shrink 75%"
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="relative" min-height="3rem" font-size=24 text-fit="shrink 75%"
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="fixed" height=160 min-height=40 font-size=24 text-fit="shrink 75%"
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="exactly" height=96 min-height=48 line-height="24px" font-size=24 text-fit="shrink 75%"
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="automatic" min-height=48 line-height="24px" font-size=24 text-fit="shrink 75%"
      column height=160:
        text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="growing" flex-grow=1 min-height=40 font-size=24 text-fit="shrink 75%"
      text "a\\nb\\nc\\nd" white-space="pre-wrap" testId="padded" box-sizing="border-box" padding=16 min-height=high flex-shrink=0 font-size=24 text-fit="shrink 75%"
`, [], async page => {
  await frames(page);
  const cards = ['exactly', 'automatic', 'fixed', 'growing', 'padded', 'lines', 'relative'];
  expect(await Promise.all(cards.map(id => size(page, id)))).toEqual([24, 18, 24, 24, 18, 24, 18]);
  await press(page, 'grow');
  expect(await size(page, 'padded')).toBe(24);
}));

test('a ratio sizes the padded box while its lines shrink to the content height', () => open('ratio', `component App:
  view:
    view display="grid" testId="grid" width=240 grid-template-columns="100px 1fr":
      text "a\\nb\\nc\\nd" white-space="pre-wrap" line-height=1 testId="card" box-sizing="border-box" padding="10% 0" width=120 min-height=96 aspect-ratio="5 / 4" font-size=24 text-fit="shrink 75%"
`, [], async page => {
  // Only the grid area changes. The text and grid keep their border boxes.
  for (const [width, points] of [[100, 19], [120, 18], [80, 20]]) {
    await page.getByTestId('grid').evaluate((node, w) => node.style.gridTemplateColumns = w + 'px 1fr', width);
    await frames(page);
    const card = page.getByTestId('card');
    expect(await card.evaluate(node => node.getBoundingClientRect().height)).toBe(96);
    expect(await size(page, 'card')).toBeCloseTo(points, 1);
  }
}));

const search = `component App:
  state query = ""
  action german:
    setLocale("de")
  action english:
    setLocale("en")
  view:
    column:
      Search(name="Catalog", longHint=t("long"), shortHint=t("short"))
      input aria-label="Books" bind=query placeholder=[t("long"), t("short")] width=220 font-size=20
      button "Deutsch" press=german testId="de"
      button "English" press=english testId="en"

component Search(name: string, longHint: string, shortHint: string):
  view:
    input type="search" aria-label=name placeholder=[longHint, shortHint] width="100%" box-sizing="border-box" padding=16 border="2px solid black" font-family="monospace" font-size=20
`;

test('a translated placeholder fits the content width and leaves the editor in place', async () => {
  const app = join(work, 'search'), site = join(app, 'out');
  mkdirSync(join(app, 'strings'), { recursive: true });
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Fit","id":"org.example.fit"}}');
  writeFileSync(join(app, 'app.contract'), search);
  writeFileSync(join(app, 'strings/en.json'), JSON.stringify({ long: 'Find books', short: 'Find' }));
  writeFileSync(join(app, 'strings/de.json'), JSON.stringify({ long: 'Nach Titel\r\noder Autor im Katalog suchen', short: 'Suchen' }));
  const page = await publishedPage(app, site, browser);
  try {
    const html = readFileSync(join(site, 'index.html'), 'utf8');
    expect(html.match(/<input\b[^>]+>/g).map(tag => tag.match(/ placeholder="([^"]*)"/)?.[1])).toEqual(['Find', 'Find']);
    const field = page.locator('input[type=search]');
    for (const [width, hint] of [[220, 'Find books'], [140, 'Find'], [220, 'Find books']]) {
      await page.setViewportSize({ width, height: 400 });
      await frames(page);
      expect(await field.getAttribute('placeholder')).toBe(hint);
    }
    const change = async (language, hint) => {
      // A pointer press would move focus away from the composing field.
      await page.getByTestId(language).evaluate(el => el.click());
      await page.waitForFunction(h => {
        const fields = document.querySelectorAll('input');
        return fields.length === 2 && [...fields].every(el => el.placeholder === h);
      }, hint);
    };
    await change('de', 'Suchen');
    await change('en', 'Find books');
    await field.focus();
    if (engine === 'chromium') {
      await field.evaluate(el => {
        el.addEventListener('compositionstart', () => el.composing = true);
        el.addEventListener('compositionend', () => el.composing = false);
      });
      const cdp = await page.context().newCDPSession(page);
      await cdp.send('Input.imeSetComposition', { text: 'かな', selectionStart: 1, selectionEnd: 2 });
    } else {
      await field.fill('かな');
      await field.evaluate(el => el.setSelectionRange(1, 2));
    }
    const editor = await field.elementHandle();
    const state = () => editor.evaluate(el => [
      document.activeElement === el, el.value, el.selectionStart, el.selectionEnd, el.getAttribute('aria-label'),
      !!el.composing, el.offsetWidth,
    ]);
    const before = await state();
    expect(before.slice(0, 6)).toEqual([true, 'かな', 1, 2, 'Catalog', engine === 'chromium']);
    await change('de', 'Suchen');
    expect(await state()).toEqual(before);
    await field.fill('');
    expect(await field.evaluate(el => el.matches(':placeholder-shown') && el.placeholder)).toBe('Suchen');
  } finally {
    await page.context().close();
  }
}, 60000);

test('an embedded placeholder stops fitting when its own mount ends', () => embedded('hints', `component App:
  view:
    input aria-label="Catalog" width=300 font-size=20 placeholder=["Find books", "Find"]
`, async page => {
  await page.evaluate(async () => {
    const { mount } = await import('/index.js');
    window.fields = [true, false].map(shadow => {
      const host = document.body.appendChild(document.createElement('div'));
      const app = mount(host, { shadow });
      const root = (host.shadowRoot ?? host).querySelector('[data-exact-app]');
      return { app, root, field: root.querySelector('input') };
    });
  });
  const hints = () => page.evaluate(() => fields.map(({ field }) => field.placeholder));
  await frames(page);
  expect(await hints()).toEqual(['Find books', 'Find books']);
  await page.evaluate(() => {
    fields[0].app.destroy();
    document.body.appendChild(fields[0].root);
    for (const { field } of fields) field.style.width = '40px';
  });
  await frames(page);
  expect(await hints()).toEqual(['Find books', 'Find']);
  await page.evaluate(() => fields[1].app.destroy());
}), 60000);

test('a fixed input fits at the hint size and skips empty placeholders', () => open('hint-size', `component App:
  state large = false
  state first = "Find books"
  state last = "Find"
  action enlarge:
    large = true
  action change:
    first = "Go"
    last = ""
  action clear:
    first = ""
  view:
    column:
      input aria-label="Catalog" width=150 font-family="monospace" font-size=14 placeholder=[first, last]
        ::placeholder:
          font-size=(large ? 36 : 14)
      button "Large" testId="to-large" press=enlarge
      button "Change" testId="to-change" press=change
      button "Clear" testId="to-clear" press=clear
`, [], async page => {
  const hint = () => page.locator('input').getAttribute('placeholder');
  await frames(page);
  expect(await hint()).toBe('Find books');
  await press(page, 'large');
  expect(await hint()).toBe('Find');
  await press(page, 'change');
  expect(await hint()).toBe('Go');
  await press(page, 'clear');
  expect(await hint()).toBe('');
}));

test('a placeholder mounted later follows letter spacing at a fixed width', () => open('later', `component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      button "Show" testId="to-show" press=show
      if shown:
        input aria-label="Catalog" width=150 font-family="monospace" font-size=20 placeholder=["Find books", "Search", "Go"]
`, ['--dev'], async page => {
  await press(page, 'show');
  const field = page.locator('input');
  for (const [space, hint] of [[0, 'Find books'], [8, 'Search'], [20, 'Go']]) {
    await field.evaluate((el, px) => el.style.letterSpacing = px + 'px', space);
    await frames(page);
    expect(await field.getAttribute('placeholder')).toBe(hint);
  }
}));
