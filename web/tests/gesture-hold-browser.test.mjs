import {expect, setDefaultTimeout, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage} from './support/browser.mjs';

setDefaultTimeout(60_000);
const app = `component App:
  state said = ""
  state mode = 0
  state tall = 60
  state shade = 1
  action choose(n: number):
    mode = n
  action note(word: string):
    said = said + word
  action grow:
    tall = 80
  action fade:
    shade = 0.5
  action settle(height: number, velocity: number):
    said = said + "h"
  action drop(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    said = said + "t"
  view:
    column width=400:
      text said testId="said" height=20
      button "Grow" testId="grow" press=grow
      button "Fade" testId="fade" press=fade
      box testId="plain" width=300 height=60 gesture="swipe(right, knee=64)" swiperight=note("s") transition="translate 300ms linear":
        button "Plain" press=note("p") width=300 height=60
      box testId="knee" width=300 height=60 gesture="swipe(right, knee=64, cancel-press=knee)" swiperight=note("s"):
        button "Knee" press=note("p") width=300 height=60
      box testId="pan" width=300 height=60 gesture="pan(x)":
        button "Pan" press=note("p") width=300 height=60
      box testId="offset" width=180 height=60 translate="40px 0px" gesture="swipe(both, commit=110)"
      box testId="sheet" width=300 height=tall opacity=shade gesture="detents(height, 60, 80, 200)" heightrelease=settle
      box testId="eased" width=300 height=tall gesture="detents(height, 60, 80, 200)" heightrelease=settle transition="height 200ms linear"
      box testId="retune" width=200 height=60 swiperight=note("R") swipeleft=note("L"):
        gesture=(mode == 0 ? "swipe(both, knee=64, cancel-press=knee)" : mode == 1 ? "swipe(both, knee=40, cancel-press=knee)" : mode == 2 ? "swipe(left, knee=40)" : "swipe(both, knee=20%)")
        button "Inside" width=200 height=60 press=note("p")
      button "Shorter" testId="short" press=choose(1)
      button "Percentage" testId="percent" press=choose(3)
      button "Left only" testId="left" press=choose(2)
      button "Reset" testId="reset" press=choose(0)
      box testId="photo" width=200 height=120 opacity=shade scale=1 translate="0px 0px" transition="scale 2s linear, translate 2s linear, opacity 2s linear" gesture="photo-transform" transformrelease=drop
      box testId="mail" width=300 height=60 gesture="swipe(left)" swipeleft=note("l"):
        button "Mail" gesture="long-press" longpress=note("h") press=note("p") width=300 height=60
      button testId="outer" gesture="long-press" longpress=note("h") press=note("p") width=300 height=60:
        box width=300 height=60 gesture="swipe(left)" swipeleft=note("l"):
          text "Outer"
`;

async function withPage(run, engine, contract = app) {
  const folder = mkdtempSync(join(tmpdir(), 'exact-gesture-hold-'));
  let browser;
  try {
    const source = join(folder, 'app');
    mkdirSync(source);
    copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(source, 'app.json'));
    writeFileSync(join(source, 'app.contract'), contract);
    browser = await suiteBrowser(engine);
    const page = await publishedPage(source, join(folder, 'site'), browser);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.waitForFunction(() => [...document.querySelectorAll('[data-exact-gesture]')].every(el => el.$gestureDetach));
    await run(page);
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    rmSync(folder, {recursive: true, force: true});
  }
}
const said = page => page.getByTestId('said').textContent();
const height = (page, id) => page.getByTestId(id).evaluate(el => parseFloat(getComputedStyle(el).height));
// The browser's transitions of one element, by property.
const transitions = locator => locator.evaluate(el => el.getAnimations().map(a => a.transitionProperty).filter(Boolean).sort());

test('an unrelated update keeps the touch action of an idle sheet', () => withPage(async page => {
  const sheet = page.getByTestId('sheet');
  const press = () => page.getByRole('button', {name: 'Plain'}).click();
  const look = () => sheet.evaluate(el => [getComputedStyle(el).opacity, el.style.touchAction]);
  const touch = (await look())[1];
  expect(touch).toBeTruthy();
  await sheet.evaluate(el => {
    window.writes = 0;
    new MutationObserver(records => window.writes += records.length).observe(el, {attributeFilter: ['style']});
  });
  await press();
  expect(await said(page)).toBe('p');
  expect(await page.evaluate(() => window.writes)).toBe(0);
  await page.getByTestId('fade').click();
  expect(await look()).toEqual(['0.5', touch]);
  await page.evaluate(() => window.writes = 0);
  await press();
  expect(await page.evaluate(() => window.writes)).toBe(0);
  await sheet.evaluate(el => el.style.opacity = '0.25');
  await press();
  expect(await look()).toEqual(['0.5', touch]);
}));

for (const engine of ['chromium', 'firefox', 'webkit']) test(engine + ': a hold and a swipe inside each other both run', () => withPage(async page => {
  let before = '';
  for (const id of ['mail', 'outer']) {
    await page.getByTestId(id).scrollIntoViewIfNeeded();
    const box = await page.getByTestId(id).boundingBox(), x = box.x + 200, y = box.y + 30;
    const says = text => page.waitForFunction(text => document.querySelector('[data-testid=said]').textContent === text, before + text);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await says('h');
    await page.mouse.up();
    await page.mouse.down();
    await page.mouse.up();
    await says('hp');
    await page.mouse.down();
    for (const dx of [8, 60, 150]) await page.mouse.move(x - dx, y);
    await page.mouse.up();
    await says('hpl');
    before += 'hpl';
  }
}, engine));

for (const engine of ['chromium', 'firefox']) test(engine + ': a short move keeps the press of a button in a swipe or pan', () => withPage(async page => {
  let expected = '';
  // The third number lifts where the drag began. Only a card with `cancel-press=knee` keeps that press.
  for (const [id, dx, back, runs] of [
    ['plain', 0, 0, 'p'], ['plain', 8, 8, 'p'], ['plain', 12, 12, ''], ['plain', 12, 0, ''], ['plain', 110, 110, 's'],
    ['pan', 8, 8, 'p'], ['pan', 10, 0, ''], ['pan', 12, 12, ''],
    ['knee', 8, 8, 'p'], ['knee', 12, 12, 'p'], ['knee', 40, 40, 'p'], ['knee', 90, 0, ''], ['knee', 110, 110, 's'],
  ]) {
    const box = await page.getByTestId(id).boundingBox(), x = box.x + 40, y = box.y + 30;
    await page.mouse.move(x, y);
    await page.mouse.down();
    if (dx) await page.mouse.move(x + Math.min(dx, 8), y);
    for (const at of [dx, back]) await page.mouse.move(x + at, y);
    await page.mouse.up();
    // A second press shows that the drag's own click does not come late.
    await page.getByTestId('fade').click();
    expected += runs;
    expect(await said(page), `${id} ${dx} ${back}`).toBe(expected);
    await page.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).getAnimations().length, id);
  }
}, engine));

for (const engine of ['chromium', 'firefox']) test(engine + ': a height drag starts from the height that an action has set', () => withPage(async page => {
  await page.getByTestId('grow').click();
  for (const id of ['sheet', 'eased']) {
    await page.waitForFunction(id => getComputedStyle(document.querySelector(`[data-testid=${id}]`)).height === '80px', id);
    // The page's own transition is the only one that plays.
    await page.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).getAnimations().length, id);
    const box = await page.getByTestId(id).boundingBox(), x = box.x + 40, y = box.y + 30;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + 6);
    expect(await height(page, id)).toBe(80);
    await page.mouse.move(x, y - 4);
    expect(await height(page, id)).toBe(70);
    if (id === 'sheet') {
      // An update of another style writes the whole attribute. The finger keeps the height.
      await page.getByTestId('fade').evaluate(button => button.click());
      expect(await height(page, id)).toBe(70);
      await page.mouse.move(x, y - 5);
      expect(await height(page, id)).toBe(69);
    }
    await page.mouse.up();
    await page.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).getAnimations().length, id);
  }
}, engine));

test('reduced motion returns a swipe and a sheet to rest without a CSS transition', () => withPage(async page => {
  await page.emulateMedia({reducedMotion: 'reduce'});
  for (const [id, dx, dy] of [['plain', 1, 0], ['eased', 0, 1]]) {
    const element = page.getByTestId(id), box = await element.boundingBox();
    const x = box.x + 40, y = box.y + 30;
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (const delta of [6, 56]) await page.mouse.move(x + dx * delta, y + dy * delta);
    const held = await element.boundingBox();
    expect(id === 'plain' ? held.x - box.x : held.height - box.height).toBe(50);
    await page.mouse.up();
    expect(await element.boundingBox()).toEqual(box);
    expect(await element.evaluate(el => el.getAnimations().length)).toBe(0);
  }
}));

test('a hold stops the transitions of what it moves and a release restores them', () => withPage(async page => {
  // The gesture's own spring takes the card back, and no transition moves it again afterwards.
  const card = page.getByTestId('plain'), at = await card.boundingBox();
  await page.mouse.move(at.x + 40, at.y + 30);
  await page.mouse.down();
  for (const dx of [6, 30, 56]) await page.mouse.move(at.x + 40 + dx, at.y + 30);
  expect(await card.evaluate(el => parseFloat(getComputedStyle(el).translate))).toBe(50);
  await page.mouse.up();
  expect(await transitions(card)).toEqual([]);
  expect(await card.evaluate(el => el.getAnimations().length)).toBe(1);

  const photo = page.getByTestId('photo'), box = await photo.boundingBox();
  const cdp = await page.context().newCDPSession(page);
  const y = Math.round(box.y) + 60, x = Math.round(box.x);
  const touch = (type, ...xs) => cdp.send('Input.dispatchTouchEvent', {type, touchPoints: xs.map((at, id) => ({id, x: x + at, y}))});
  await touch('touchStart', 70, 130);
  await page.getByTestId('fade').evaluate(button => button.click());
  for (const apart of [10, 20, 30]) {
    await touch('touchMove', 70 - apart, 130 + apart);
    expect(await transitions(photo)).toEqual(['opacity']);
    const [wanted, shown] = await photo.evaluate(el => [el.style.scale, getComputedStyle(el).scale].map(Number));
    expect(shown).toBeCloseTo(wanted, 4);
    expect(shown).toBeGreaterThan(1);
  }
  await touch('touchEnd');
  await page.waitForFunction(() => document.querySelector('[data-testid=said]').textContent === 't');
  await photo.evaluate(el => { el.style.scale = '3'; });
  expect(await transitions(photo)).toContain('scale');
}));

test('a new swipe on the same card keeps its authored place', () => withPage(async page => {
  await page.emulateMedia({reducedMotion: 'reduce'});
  const card = page.getByTestId('offset');
  const offset = () => card.evaluate(el => parseFloat(getComputedStyle(el).translate));
  async function drag(dx) {
    const {x, y} = await card.boundingBox();
    await page.mouse.move(x + 40, y + 30);
    await page.mouse.down();
    for (const d of [6, 6 + dx]) await page.mouse.move(x + 40 + d, y + 30);
    await page.mouse.up();
  }
  expect(await offset()).toBe(40);
  await drag(100);
  expect(await offset()).toBe(150);
  await card.evaluate(el => el.setAttribute('data-exact-gesture', 'swipe(both, commit=120)'));
  expect(await offset()).toBe(150);
  await drag(-90);
  expect(await offset()).toBe(40);
  await drag(100);
  expect(await offset()).toBe(160);
}));

test('a held swipe takes a new knee and returns when it loses its direction', () => withPage(async page => {
  const card = page.getByTestId('retune');
  const box = await card.boundingBox(), x = box.x + 100, y = box.y + 30;
  const distance = async () => (await card.boundingBox()).x - box.x;
  const change = async (name, clause) => {
    await page.getByTestId(name).evaluate(button => button.click());
    await page.waitForFunction(text => document.querySelector('[data-testid=retune]').$gestureDsl?.includes(text), clause);
  };
  const hold = async () => {
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (const dx of [6, 54]) await page.mouse.move(x + dx, y);
    expect(await distance()).toBe(48);
  };
  const rest = () => page.waitForFunction(home => document.querySelector('[data-testid=retune]').getBoundingClientRect().x === home, box.x);
  await hold();
  await change('short', 'knee=40');
  expect(await distance()).toBe(48);
  await page.mouse.up();
  await rest();
  expect(await said(page)).toBe('R');
  await change('reset', 'knee=64');
  await hold();
  await change('percent', 'knee=20%');
  expect(await distance()).toBe(48);
  await page.mouse.move(x + 64, y);
  expect(await distance()).toBeCloseTo(50);
  await change('left', 'swipe(left');
  expect(await card.evaluate(el => el.getAnimations().length)).toBe(1);
  await rest();
  await page.mouse.move(x - 90, y);
  await page.mouse.up();
  expect(await distance()).toBe(0);
  expect(await said(page)).toBe('R');
}));

test('a pinch keeps the point between the fingers, and cx and cy move it from the centre', async () => {
  const photo = (id, gesture, place) => `box testId="${id}" width=300 height=120 ${place} background-color="#334455" gesture="${gesture}" transformrelease=drop`;
  await withPage(async page => {
    const cdp = await page.context().newCDPSession(page);
    const pinch = async (id, [dx, dy]) => {
      const element = page.getByTestId(id);
      await element.scrollIntoViewIfNeeded();
      const look = () => element.evaluate(async el => {
        for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
        const {left, top, width, height} = el.getBoundingClientRect();
        return [left + width / 2, top + height / 2, width / el.offsetWidth];
      });
      const [x, y, scale] = await look();
      const touch = (type, apart) => cdp.send('Input.dispatchTouchEvent', {type,
        touchPoints: apart === undefined ? [] : [-apart, apart].map((by, id) => ({id, x: x + dx + by, y: y + dy}))});
      await touch('touchStart', 20);
      // Chromium delivers the two moves separately. Keep the first below pan slop even at half scale.
      for (const apart of [22, 25, 30, 40]) await touch('touchMove', apart);
      const [left, top, held] = await look();
      await touch('touchEnd');
      await page.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).getAnimations().length, id);
      expect(held / scale).toBeCloseTo(2, 2);
      return [left - x, top - y];
    };
    const near = ([x, y], [wantedX, wantedY]) => {
      expect(x).toBeCloseTo(wantedX, 1);
      expect(y).toBeCloseTo(wantedY, 1);
    };
    // At twice the size, the centre moves away from the fingers by as much as it was from them.
    near(await pinch('middle', [0, 0]), [0, 0]);
    near(await pinch('middle', [-40, -20]), [40, 20]);
    near(await pinch('moved', [-40, -20]), [40, 20]);
    // The computed value is 3.5e-07px.
    near(await pinch('hair', [-40, -20]), [40, 20]);
    near(await pinch('origin', [-40, -20]), [140, 50]);
    for (const id of ['small', 'large']) {
      near(await pinch(id, [-20, -10]), [20, 10]);
      near(await pinch(id, [10, 5]), [-10, -5]);
    }
  }, 'chromium', `component App:
  state said = ""
  action drop(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    said = "dropped"
  view:
    column width=400 padding=40 gap=20:
      text said
      ${photo('middle', 'photo-transform', '')}
      ${photo('moved', 'photo-transform', 'translate="10% 12px"')}
      ${photo('hair', 'photo-transform', 'translate="0.00000035px 12px"')}
      ${photo('origin', 'photo-transform(cx=100, cy=30)', '')}
      column width=300 scale=0.5:
        ${photo('small', 'photo-transform', 'translate="12px 8px"')}
      column width=300 scale=2:
        ${photo('large', 'photo-transform', 'translate="12px 8px"')}
`);
});

test('a drag follows both axes through a scaled parent, a nested press and a photo handle', () =>
  withPage(async page => {
    for (const id of ['axes', 'nested', 'handle']) {
      const photo = page.getByTestId(id);
      await photo.scrollIntoViewIfNeeded();
      await photo.hover();
      const {x, y, width, height} = await photo.boundingBox();
      await page.mouse.down();
      const move = d => page.mouse.move(x + width / 2 + d, y + height / 2 + d);
      await move(24);
      const start = await photo.boundingBox();
      await move(44);
      const end = await photo.boundingBox();
      await page.mouse.up();
      expect([end.x - start.x, end.y - start.y], id).toEqual([20, 20]);
    }
  }, 'chromium', `component App:
  state said = ""
  action note:
    said = "held"
  action measure(w: number, h: number, pw: number, ph: number):
    said = "ready"
  action drop(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    said = "dropped"
  view:
    column width=400 padding=80 gap=100:
      text said
      column scale="0.5 1":
        box width=200 height=100 gesture="photo-transform" transformrelease=drop testId="axes"
      column scale=2 width=200 height=100 gesture="photo-transform" transformrelease=drop testId="nested":
        box width=200 height=100 gesture="long-press" longpress=note
      column scale=0.5 width=200 height=100 overflow="hidden":
        column id="picture" width=200 height=100 translate="10% 0px" scale=1 testId="handle":
          box width=200 height=100 transformDragFor="picture" transformgeometry=measure transformrelease=drop
`));
