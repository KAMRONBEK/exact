import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage, webPublisher, withBrowserApp} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const unused = 'keyframes unused:\n  to opacity=0\n';
const still = `keyframes fade:
  from opacity=0 scale=1
  to opacity=1 scale="0.4 0.55"
component App:
  view:
    box width=300 height=80 testId="mark" animation="fade 1s linear both paused"
`;

const banner = 'button "Banner" testId="banner" height=48 press=hide';
const fade = `keyframes fade:
  to opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      if shown:
        column:
          if shown:
            ${banner} -exact-exit-animation=(shown ? "fade 200ms linear both" : "none")
      button "Under" height=48 press=hide
`;
const tracks = fade.replace('  to opacity=0', `  from translate="0 0" rotate=0 scale=1 background-color="#000" opacity=1 border-top-color="#000" box-shadow="none" font-weight=400 font-stretch="100%" stroke-dashoffset=0 font-variation-settings="'wght' 400, 'wdth' 80"
  to translate="50% 20px" rotate=90 scale=0.5 background-color="#fff" opacity=0 border-top-color="#fff" box-shadow="4px 8px 6px #ff0000" font-weight=800 font-stretch="120%" stroke-dashoffset=20 font-variation-settings="'wght' 600, 'wdth' 120"`);
const routed = `routes nav:
  home "/":
    detail "/detail"
keyframes fade:
  to opacity=0
component App:
  action hide:
    nav = push(nav, "/detail")
  action backHome:
    nav = back(nav)
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      if stack(nav).length == 1:
        column -exact-exit-animation="fade 200ms linear both":
          ${banner} -exact-exit-animation="fade 1s linear both"
      button "Under" height=48 press=hide
      button "Back" press=backHome
`;
const rows = (parent, n = 1) => `keyframes fade:
  to opacity=0
component App:
  state n = ${n}
  action hide:
    n = 0
  action show:
    n = ${n}
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      button "Show" testId="show" press=show
      ${parent} testId="pane" height=120:
        for i in range(n) key=i:
          ${banner} -exact-exit-animation="fade 200ms linear both"
        button "Under" height=48 press=hide
        box height=400
`;

const retained = rows('scroll')
  .replace('component App:', 'type Media = { prefersReducedMotion: bool }\ncomponent App:\n  resource media = exactViewport() as shape Media')
  .replace('      button "Hide"', '      if media.prefersReducedMotion:\n        text "Reduce"\n      button "Hide"');
const shortList = (extra, n) => rows('list listStyle="none" ' + extra, n).split('        button "Under"')[0];
const split = `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build
keyframes fade:
  to opacity=0
component App:
  state shown = true
  action follow(url: string):
    nav = go(nav, url)
  action hide:
    shown = false
  derive current = top(nav)
  view:
    view navigationKey=\`\${current.id}\` navigate=follow:
      if current.name == "home":
        column:
          link "Open" href=path("detail")
          button "Reset" press=hide
      elif current.name == "detail":
        column:
          button "Hide" testId="hide" press=hide
          if shown:
            ${banner} -exact-exit-animation="fade 200ms linear both"
          button "Under" height=48 press=hide
          text "${'Detail '.repeat(400)}"
      else:
        text "Missing"
`;
const timing = `keyframes partial:
  50% opacity=0.5
  to opacity=0
keyframes single:
  from opacity=0 animation-timing-function="ease-out"
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column:
      button "Hide" testId="hide" press=hide
${['partial 1s ease-in', 'partial 1s', 'single 1s linear'].map(animation => `      box width=32 height=32 animation="${animation} both paused"
      if shown:
        box width=32 height=32 -exact-exit-animation="${animation} both"`).join('\n')}
`;

const factors = `component App:
  state x = 0
  state presses = 0
  action grow:
    x = 1
  action count:
    presses = presses + 1
  view:
    column width=300 height=300 position="relative":
      button "Grow" testId="grow" press=grow
      text \`\${presses}\` testId="presses"
      button "Flat" appearance="none" position="absolute" left=40 top=100 width=100 height=60 scale="1 0.5" press=count testId="flat"
      box position="absolute" left=40 top=200 width=100 height=60 scale=\`\${x} 1\` transition="scale 1s linear" testId="wide"
`;

// The button is 60 points high and drawn 30 high about its centre.
async function checkFactors(page) {
  const flat = await page.getByTestId('flat').boundingBox();
  for (const y of [14, -14, 16, -16]) await page.mouse.click(flat.x + 50, flat.y + flat.height / 2 + y);
  expect(await page.getByTestId('presses').textContent()).toBe('2');
  await page.getByTestId('grow').click();
  expect(await page.getByTestId('wide').evaluate(box => {
    const [change] = box.getAnimations();
    change.pause();
    change.currentTime = 500;
    return getComputedStyle(box).scale;
  })).toBe('0.5 1');
}

function sampleTiming(button) {
  button.click();
  const animations = document.getAnimations();
  const copies = animations.filter(a => a.effect.target.inert);
  const css = animations.filter(a => !a.effect.target.inert);
  const read = a => [100, 250, 750].map(ms => {
    a.pause();
    a.currentTime = ms;
    return Number(getComputedStyle(a.effect.target).opacity);
  });
  return [copies.map(read), css.map(read)];
}

const guarded = fade.replace('  state shown', `  state focused = false
  action mark:
    focused = true
  state shown`).replace('button "Under" height=48 press=hide',
    'button "Under" testId="under" focus=mark press=hide\n      if focused:\n        text "Focused"');

async function focusDuringExit(button) {
  const animate = Element.prototype.animate;
  Element.prototype.animate = function(...args) {
    document.querySelector('[data-testid=under]').focus();
    return animate.call(this, ...args);
  };
  try { button.click(); } finally { Element.prototype.animate = animate; }
  const marked = () => document.body.textContent.includes('Focused');
  const during = marked();
  await Promise.resolve();
  return [during, marked()];
}

const shifts = `keyframes fade:
  to opacity=0
component App:
  state first = 0
  action advance:
    first = first + 1
  view:
    column:
      button "Next" testId="hide" press=advance
      list virtualized=true estimated-item-height=48 listStyle="none" height=144:
        for i in range(20) key=i + first:
          box height=48 testId="banner" -exact-exit-animation="fade 200ms linear both"
`;

const lazy = shifts.replace('box height=48', 'column height=48')
  .replace('both"', 'both":\n            text i.toString()');

async function shiftedRows(button) {
  await new Promise(requestAnimationFrame);
  const top = node => node.getBoundingClientRect().top;
  const first = () => top(document.querySelector('[data-testid=banner]'));
  const before = [first()];
  window.unowned = 0;
  button.click();
  before.push(first());
  button.click();
  const copies = [...document.querySelectorAll('[inert]')].map(top);
  return [copies, before, window.unowned];
}

const request = split.replace('render=build', 'render=request')
  .replace('  notfound render', '  extra "/extra" render=build\n  notfound render')
  .replace('      else:', '      elif current.name == "extra":\n        text "Extra"\n      else:');

const loading = `type Row = { name: string }
source load() -> Row[]:
  url "https://rows.example/rows"
keyframes fade:
  to opacity=0
component App:
  resource rows = load() as shape Row[] else empty()
  view:
    column:
      if rows.length == 0:
        text "Loading" -exact-exit-animation="fade 200ms linear both"
      for row in rows key=row.name:
        text row.name
`;

// Each frame keeps its size, so the first frame of the exit must repaint the page as it was.
// Half turns keep the edges of the boxes on whole pixels.
const frames = `keyframes fade:
  to opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  action show:
    shown = true
  view:
    column width=400 position="relative":
      button "Hide" testId="hide" press=hide
      button "Show" testId="show" press=show
${[
  'overflow="hidden" border-radius=12',
  'overflow="hidden" border-radius=12 opacity=0.6',
  'clip-path="inset(4px)"',
  'filter="hue-rotate(90deg)"',
  'mask-image="linear-gradient(#000, transparent)"',
  'backgroundMaterial="regular"',
  'scale=0.5 rotate=90',
  'overflow="scroll"',
].map(style => `      row width=120 height=40 padding=8 background-color="#00f" ${style}:
        row:
          if shown:
            box width="100%" max-width="100%" min-width=90 height=48 padding="10%" background-color="#ff0" rotate=180 translate="4px 2px" testId="page" -exact-exit-animation="fade 200ms linear both":
              scroll height=20 testId="inner":
                box width=20 height=10 background-color="#f00"
                box width=20 height=60 background-color="#0f0"
`).join('')}`;

async function checkFrames(page) {
  const shot = async () => (await page.screenshot({clip:{x:0, y:40, width:140, height:460}})).toString('base64');
  // The largest difference in a color channel. An animating box has a layer of its own, which rounds differently.
  const difference = (...shots) => page.evaluate(async shots => {
    const [a, b] = await Promise.all(shots.map(async shot => {
      const image = await createImageBitmap(await (await fetch('data:image/png;base64,' + shot)).blob());
      const canvas = new OffscreenCanvas(image.width, image.height).getContext('2d');
      canvas.drawImage(image, 0, 0);
      return canvas.getImageData(0, 0, image.width, image.height).data;
    }));
    return a.reduce((most, value, i) => Math.max(most, Math.abs(value - b[i])), 0);
  }, shots);
  await page.evaluate(() => {
    for (const inner of document.querySelectorAll('[data-testid=inner]')) inner.scrollTop = 12;
  });
  const before = await shot();
  const count = await page.getByTestId('hide').evaluate(button => {
    button.click();
    const animations = document.getAnimations();
    for (const a of animations) { a.pause(); a.currentTime = 0; }
    return animations.length;
  });
  expect(count).toBe(8);
  expect(await page.getByTestId('page').count()).toBe(0);
  expect(await difference(before, await shot())).toBeLessThan(32);
  // A patch that keeps the exits puts the copies back where they were.
  await page.getByTestId('hide').evaluate(button => button.click());
  expect(await difference(before, await shot())).toBeLessThan(32);
  await page.evaluate(() => { for (const a of document.getAnimations()) a.currentTime = 199.99; });
  expect(await difference(before, await shot())).toBeGreaterThan(100);
  await page.getByTestId('show').evaluate(button => button.click());
  expect(await page.locator('[inert]').count()).toBe(0);
}

// The holder of a copy stands after the last row. The `max-height` leaves the list without a window.
// Only a scroll to the last row reports the end.
const edge = `keyframes fade:
  to opacity=0
component App:
  state shown = true
  state ends = 0
  action hide:
    shown = false
  action more:
    ends = ends + 1
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      text \`\${ends} ends\` testId="ends"
      list virtualized=true listStyle="none" height=144 reachend=more testId="pane":
        for i in range(shown ? 40 : 39) key=i:
          text i.toString() height=48 max-height=48 -exact-exit-animation="fade 200ms linear both"
`;

const grouped = `keyframes fade:
  to opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      list listStyle="inset-grouped":
        section:
          row testId="first" padding=8:
            text "First"
          row testId="last" padding=8:
            text "Last"
          if shown:
            row padding=8 -exact-exit-animation="fade 200ms linear both":
              text "Leaves"
        section:
          if shown:
            row testId="only" padding=8 -exact-exit-animation="fade 200ms linear both":
              text "Only"
`;

// A parent with no area leaves no place to put the copy, also when it grows again.
const collapsed = `keyframes fade:
  to opacity=0
component App:
  state shown = true
  state folded = false
  action hide:
    shown = false
    folded = true
  action unfold:
    folded = false
  view:
    column width=300:
      button "Hide" testId="hide" press=hide
      button "Unfold" testId="unfold" press=unfold
      box height=200 padding=60 scale=(folded ? 0 : 1):
        if shown:
          box width=40 height=40 background-color="#f00" -exact-exit-animation="fade 60s linear both"
`;

async function checkFade(page, scrolled) {
  const box = await page.getByTestId('banner').boundingBox();
  const hide = page.getByTestId('hide');
  const result = await hide.evaluate(button => {
    button.click();
    return button.getRootNode().getAnimations().map(a => {
      a.pause();
      a.currentTime = 100;
      const node = a.effect.target;
      return [getComputedStyle(node).opacity, node.getBoundingClientRect().top, node.inert];
    });
  });
  expect(result).toEqual([['0.5', box.y, true]]);
  const session = await page.context().newCDPSession(page);
  const {nodes} = await session.send('Accessibility.getFullAXTree');
  await session.detach();
  expect(nodes.some(node => node.name?.value === 'Banner')).toBe(false);
  expect(nodes.some(node => node.name?.value === 'Under')).toBe(true);
  expect((await page.getByRole('button', {name:'Under'}).boundingBox()).y).toBe(box.y);
  await page.evaluate(() => document.addEventListener('click', e => window.hit = e.composedPath()[0].textContent, {once:true, capture:true}));
  await page.mouse.click(box.x + 12, box.y + 12);
  expect(await page.evaluate(() => window.hit)).toBe('Under');
  const copy = page.locator('[inert]');
  if (scrolled) {
    await page.getByTestId('pane').evaluate(el => { el.scrollTop = 24; });
    expect((await copy.boundingBox()).y).toBe(box.y - 24);
    expect(await copy.evaluate(el => new Promise(resolve => {
      const observer = new IntersectionObserver(([entry]) => {
        observer.disconnect();
        resolve(entry.intersectionRect.height);
      });
      observer.observe(el);
    }))).toBe(24);
  }
  expect(await copy.count()).toBe(1);
  await copy.evaluate(async el => {
    const [exit] = el.getAnimations();
    exit.finish();
    await exit.finished;
  });
  expect(await copy.count()).toBe(0);
  if (scrolled) {
    const show = page.getByTestId('show');
    await show.click();
    await hide.evaluate(el => { el.click(); document.getAnimations()[0].pause(); });
    await show.click();
    expect(await copy.count()).toBe(0);
  }
}

async function checkBatch(page) {
  const result = await page.getByTestId('hide').evaluate(async button => {
    button.click();
    const animations = document.getAnimations();
    const pane = document.querySelector('[data-testid=pane]');
    const height = pane.scrollHeight, ends = new Set();
    await Promise.all(animations.map(a => a.finished.then(() => ends.add(document.timeline.currentTime))));
    return [animations.length, ends.size, document.querySelectorAll('[inert]').length, height === pane.scrollHeight];
  });
  expect(result).toEqual([200, 1, 0, true]);
}

const shrink = `keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0
`;
// The long list selects positional adoption on release pages.
const swap = shrink + `component App:
  state calling = false
  action toggle:
    calling = !calling
  view:
    column width=340 padding=12 gap=12:
      button "Call" testId="call" press=toggle
      if calling:
        button "In call" testId="pill" width=120 height=44 press=toggle
      else:
        row width=300 height=80 testId="composer" align-items="center" gap=8 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=toggle width=56 height=32
      for i in range(50) key=i:
        text \`Row \${i}\`
`;

// With a viewport subscription, a passive subtree can skip its first patch.
const passive = swap.replace('component App:', 'type Media = { prefersReducedMotion: bool }\ncomponent App:')
  .replace('  state calling', '  resource media = exactViewport() as shape Media\n  state calling')
  .replace('button "Send" press=toggle', 'text "Send"')
  .replace('      for i', '      if media.prefersReducedMotion:\n        text "Reduce"\n      for i');

const fields = shrink + `component App:
  state warm = true
  state shown = true
  action flip:
    warm = !warm
  action hide:
    shown = false
  view:
    column letter-spacing=3 text-align="right" -exact-mode=(warm ? "tone=warm" : "tone=cool"):
      button "Call" testId="call" press=hide
      if shown:
        row width=300 height=80 background-color="draft.ink" testId="composer" -exact-exit-animation="shrink 200ms linear both":
          textarea aria-label="Message" width=100 height=40
          input aria-label="Note" width=80 placeholder="Note":
            ::placeholder:
              color="#123456"
          button blur=flip press=hide appearance="none" width=56 height=32 padding=6:
            text "Send"
`;

const paint = shrink + `component App:
  state shown = true
  action hide:
    shown = false
  view:
    column color="draft.text" color-scheme="light":
      button "Call" testId="call" press=hide
      if shown:
        row backgroundMaterial="regular" testId="composer" -exact-exit-animation="shrink 200ms linear both":
          box backgroundMaterial="progressive-blur" progressiveBlurRadius=17 color-scheme="dark":
            text "Draft"
          button "Delete" destructive=true press=hide
          button "Discard" destructive=true color="#112233" press=hide
`;

async function checkCopy(page, hasFields) {
  if (hasFields) {
    await page.locator('textarea').fill('One\nTwo\nThree\nFour\nFive');
    await page.locator('input').fill('A long note that scrolls horizontally');
  }
  const [before, after] = await page.getByTestId('composer').evaluate((row, hasFields) => {
    const read = node => {
      if (!hasFields) {
        const [draft, remove, discard] = node.children;
        return [getComputedStyle(node).backdropFilter, getComputedStyle(draft, '::after').backdropFilter,
          getComputedStyle(draft).color, getComputedStyle(remove).color, getComputedStyle(discard).color];
      }
      const style = getComputedStyle(node), send = node.querySelector('button');
      const area = node.querySelector('textarea'), input = node.querySelector('input');
      return [area.scrollTop, input.scrollLeft, area.value, input.value, send.offsetWidth,
        send.offsetHeight, getComputedStyle(input, '::placeholder').color,
        style.letterSpacing, style.textAlign, style.backgroundColor];
    };
    if (hasFields) {
      row.querySelector('textarea').scrollTop = 500;
      row.querySelector('input').scrollLeft = 500;
    }
    const live = read(row);
    document.querySelector('[data-testid=call]').click();
    const [exit] = document.getAnimations();
    exit.pause();
    exit.currentTime = 0;
    return [live, read(exit.effect.target)];
  }, hasFields);
  if (hasFields) {
    expect(before[0]).toBeGreaterThan(0);
    expect(before[1]).toBeGreaterThan(0);
    expect(before.at(-1)).toBe('rgb(153, 51, 17)');
  } else {
    expect(before[0]).toContain('blur(');
    expect(before[1]).toBe('blur(17px)');
    expect(before[2]).toBe('rgb(238, 238, 238)');
    expect(before[3]).not.toBe(before[4]);
  }
  expect(after).toEqual(before);
}

async function checkSwap(page) {
  const call = page.getByTestId('call');
  const composer = page.getByTestId('composer');
  const before = await composer.boundingBox();
  const frames = await call.evaluate(button => {
    button.click();
    const [exit] = document.getAnimations();
    exit.pause();
    const copy = exit.effect.target;
    return [0, 100, 200].map(ms => {
      exit.currentTime = ms;
      const {x, y, width, height} = copy.getBoundingClientRect();
      const send = copy.lastElementChild.getBoundingClientRect();
      return [x + width / 2, y + height / 2, width, height, send.width, send.height,
        Number(getComputedStyle(copy).opacity), copy.textContent];
    });
  });
  const expected = [[300, 80, 56, 32, 1], [210, 62, 39.2, 24.8, 0.5], [120, 44, 22.4, 17.6, 0]];
  for (const [i, frame] of frames.entries()) {
    const values = [before.x + 150, before.y + 40, ...expected[i]];
    values.forEach((v, j) => expect(frame[j]).toBeCloseTo(v, 2));
    expect(frame.at(-1)).toBe('DraftSend');
  }
  expect(await composer.count()).toBe(0);
  expect(await page.getByRole('button', {name:'Send'}).count()).toBe(0);
  await page.evaluate(() => { document.getAnimations()[0].currentTime = 0; });
  await page.getByTestId('pill').click();
  expect(await composer.count()).toBe(1);
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
  expect(await page.getByText('Draft', {exact:true}).count()).toBe(1);
  for (const reason of ['cancel', 'pagehide']) {
    const retired = await call.evaluate(async (button, reason) => {
      button.click();
      const [exit] = document.getAnimations();
      exit.pause();
      const copy = exit.effect.target;
      if (reason === 'cancel') exit.cancel();
      else dispatchEvent(new PageTransitionEvent('pagehide', {persisted:true}));
      await new Promise(resolve => requestAnimationFrame(resolve));
      return !copy.isConnected;
    }, reason);
    expect(retired, reason).toBe(true);
    await page.getByTestId('pill').click();
  }
  await call.evaluate(button => {
    button.click();
    document.getAnimations()[0].pause();
  });
  const draft = page.getByText('Draft', {exact:true});
  await page.emulateMedia({reducedMotion:'reduce'});
  await draft.waitFor({state:'detached'});
  await page.getByTestId('pill').click();
  await call.click();
  expect(await page.getByText('Draft', {exact:true}).count()).toBe(0);
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
}

const scroll = `keyframes grow:
  from scale=0.5
  to scale=1

component App:
  state on = true
  action toggle:
    on = !on
  view:
    column timeline-scope="--feed":
      button press=toggle testId="toggle":
        text "Toggle"
      scroll height=100 width=100 scroll-timeline-name="--feed" testId="scroller":
        view height=400
      view animation-range="0% 50%" animation-timeline="--feed" animation="grow 1s linear both" width=100 height=10 testId="bar"
      view animation=(on ? "grow 1s linear both" : "none") animation-timeline="--feed" animation-range="0% 50%" width=100 height=10 testId="changing"
`;

const view = `keyframes grow:
  from scale=0.5
  to scale=1

component App:
  view:
    column timeline-scope="--card":
      scroll height=100 width=100 testId="scroller":
        view height=200
        view height=100 view-timeline-name="--card" view-timeline-inset="20px" testId="card"
        view height=200
      view animation="grow 1s linear both" animation-timeline="--card" width=100 height=10 testId="bar"
`;

function barWidths(page, ids) {
  return page.evaluate(async ids => {
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    return ids.map(id => document.querySelector(`[data-testid="${id}"]`).getBoundingClientRect().width);
  }, ids);
}

async function checkProgress(page, ids, samples) {
  const scroller = page.getByTestId('scroller');
  for (const [top, expected] of samples) {
    await scroller.evaluate((node, y) => { node.scrollTop = y; }, top);
    const widths = await barWidths(page, ids);
    for (const [i, id] of ids.entries()) {
      expect(widths[i], `${id} width at scrollTop ${top}`).toBeCloseTo(expected, 1);
    }
  }
}

async function checkScroll(page) {
  const ids = ['bar', 'changing'];
  // The scroller travels 300px. The range ends halfway, so both bars reach full size at 150px.
  await checkProgress(page, ids, [[0, 50], [75, 75], [150, 100], [300, 100], [30, 60]]);
  const toggle = page.getByTestId('toggle');
  await toggle.click();
  expect(await barWidths(page, ids)).toEqual([60, 100]);
  await toggle.click();
  expect(await barWidths(page, ids)).toEqual([60, 60]);
}

const awning = `keyframes awningSway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"
keyframes settle:
  from transform="translate(40px, 0) rotate(90deg) scale(2)"
  to transform="none"
component App:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column padding=60 gap=40 align-items="flex-start":
      box width=200 height=80 testId="awning" transform-origin="50% 0" animation="awningSway 1500ms ease-out both paused"
      button "Sheet" appearance="none" width=100 height=100 testId="sheet" press=tap transform="skewX(30deg) scaleY(1.2)"
      text taps.toString() testId="taps"
      box width=100 height=100 testId="moves" transform=(taps == 0 ? "none" : "skewX(45deg)") transition="transform 200ms linear"
      box width=100 height=100 testId="settles" animation="settle 1000ms linear both paused"
`;

async function checkTransform(page) {
  // The engine's own test samples the same rows (`motion/tests/it/transform.rs`).
  const rows = readFileSync(resolve(root, 'motion/tests/fixtures/transform-chrome.tsv'), 'utf8').trimEnd().split('\n')
    .map(row => row.split('\t')).map(([at, matrix, body]) => [Number(at), matrix.split(' ').map(Number), body]);
  const measured = await page.evaluate(rows => {
    const style = document.head.appendChild(document.createElement('style'));
    const box = document.body.appendChild(document.createElement('div'));
    const matrices = rows.map(([at,, body], i) => {
      style.textContent = `@keyframes sample${i}{${body}}`;
      box.style.animation = `sample${i} 1s ease-out both paused`;
      box.getAnimations()[0].currentTime = at * 1000;
      const {a, b, c, d, e, f} = new DOMMatrix(getComputedStyle(box).transform);
      return [a, b, c, d, e, f];
    });
    style.remove();
    box.remove();
    return matrices;
  }, rows);
  for (const [i, [,, body]] of rows.entries()) {
    rows[i][1].forEach((n, j) => expect(measured[i][j], `${body} ${j}`).toBeCloseTo(n, 3));
  }
  const rect = (width, height, [ox, oy], [a, b, c, d, e, f]) => {
    const corners = [[0, 0], [width, 0], [0, height], [width, height]].map(([x, y]) => [x - ox, y - oy])
      .map(([x, y]) => [a * x + c * y + e + ox, b * x + d * y + f + oy]);
    const [xs, ys] = [0, 1].map(i => corners.map(corner => corner[i]));
    return [Math.min(...xs), Math.min(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)];
  };
  const box = (id, ms) => page.getByTestId(id).evaluate((el, ms) => {
    if (ms !== undefined) el.getAnimations()[0].currentTime = ms;
    const {x, y, width, height} = el.getBoundingClientRect();
    const {left, top} = el.parentElement.getBoundingClientRect();
    return [x - left - 60, y - top - el.offsetTop, width, height];
  }, ms);
  const close = (actual, expected) => expected.forEach((n, i) => expect(actual[i]).toBeCloseTo(n, 1));
  const sway = rows.filter(row => row[2] === rows[0][2] && row[0] !== 0.75);
  expect(sway.map(row => row[0])).toEqual([0, 0.25, 0.5, 1]);
  for (const [at, matrix] of sway) close(await box('awning', at * 1500), rect(200, 80, [100, 0], matrix));
  // Such a list plays as the individual properties, to the same places.
  for (const [ms, x, angle, scale] of [[0, 40, 90, 2], [500, 20, 45, 1.5], [1000, 0, 0, 1]]) {
    const [cos, sin] = [Math.cos, Math.sin].map(f => scale * f(angle * Math.PI / 180));
    close(await box('settles', ms), rect(100, 100, [50, 50], [cos, sin, -sin, cos, x, 0]));
  }
  const tan = Math.tan(Math.PI / 6);
  close(await box('sheet'), rect(100, 100, [50, 50], [1, 0, 1.2 * tan, 1.2, 0, 0]));
  const sheet = await page.getByTestId('sheet').boundingBox();
  const taps = () => page.getByTestId('taps').textContent();
  // The shear moves the top edge to the left and the bottom edge to the right.
  await page.mouse.click(sheet.x + sheet.width - 5, sheet.y + 3);
  expect(await taps()).toBe('0');
  await page.mouse.click(sheet.x + 5, sheet.y + 3);
  expect(await taps()).toBe('1');
  const half = await page.getByTestId('moves').evaluate(el => {
    const [move] = el.getAnimations();
    move.pause();
    move.currentTime = 100;
    return [move.transitionProperty, new DOMMatrix(getComputedStyle(el).transform).c];
  });
  expect(half[0]).toBe('transform');
  // Halfway to 45 degrees the angle is 22.5 degrees; a matrix would be at half the slope.
  expect(half[1]).toBeCloseTo(Math.tan(Math.PI / 8), 3);
}

test('the browser runs the document’s selected keyframes and changes animations on a press', async () => {
  const app = mkdtempSync(resolve(tmpdir(), 'exact-keyframes-'));
  let browser, server, site;
  try {
    const config = readFileSync(resolve(root, 'apps/hello/app.json'), 'utf8');
    server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === '/favicon.ico') return new Response(null, {status:204});
      if (path === '/mount') return new Response('<div id="app"></div>', {headers:{'Content-Type':'text/html'}});
      return new Response(Bun.file(resolve(site, path === '/' ? 'index.html' : path.slice(1))));
    }});
    browser = await suiteBrowser();
    const live = readFileSync(resolve(root, 'contract/corpus/keyframes.contract'), 'utf8');
    const cli = webPublisher(process.env.EXACT_BIN);
    for (const [name, source] of [
      ['fade', fade], ['tracks', tracks], ['routed', routed], ['slide', routed], ['rows', rows('scroll')],
      ['list', rows('list listStyle="none"')], ['batch', rows('scroll', 200)], ['embed', fade],
      ['retained', retained], ['window', shortList('virtualized=true estimated-item-height=48', 200)],
      ['bottom', shortList('', 5).replace('n = 0', 'n = n - 1')], ['split', split], ['request', request],
      ['guarded', guarded], ['timing', timing], ['shifts', shifts], ['lazy', lazy],
      ['loading', loading], ['live', live], ['still', still], ['swap', swap], ['passive', passive],
      ['scroll', scroll], ['factors', factors], ['view', view], ['fields', fields], ['paint', paint],
      ['frames', frames], ['grouped', grouped], ['edge', edge], ['collapsed', collapsed], ['awning', awning]]) {
      const manifest = JSON.parse(config);
      if (name === 'routed') manifest.web_routes = {client_shell:true};
      if (name === 'slide') manifest.web_routes = {client_shell:true, transition:'slide'};
      writeFileSync(resolve(app, 'app.json'), JSON.stringify(manifest));
      if (name === 'fields' || name === 'paint') writeFileSync(resolve(app, 'app.forma'), `forma composer
axes
  tone = cool | warm
theme
  draft.text = light-dark(#111111, #eeeeee)
  draft.ink = #225577
    when tone=warm: #993311
`);
      writeFileSync(resolve(app, 'app.contract'), unused + source);
      for (const dev of [false, true]) {
        if (dev && ['split', 'request'].includes(name)) continue;
        site = resolve(app, name + (dev ? '-dev' : '-release'));
        const result = Bun.spawnSync([cli, '--static-web', 'build',
          app, '--out', site, ...(name === 'embed' ? ['--embed'] : []), ...(dev ? ['--dev'] : [])], {cwd: root});
        expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
        const page = await browser.newPage();
        try {
          if (name === 'lazy') {
            // Observe resolutions after adoption. A new row scope must belong to a slot.
            const html = readFileSync(resolve(site, 'index.html'), 'utf8');
            const resolveRow = 'function windowResolve(slot,row){';
            expect(html).toContain(resolveRow);
            await page.route(server.url.href, route => route.fulfill({contentType:'text/html',
              body:html.replace(resolveRow, resolveRow + 'if(row?._w&&!row._r&&!slot)window.unowned++;')}));
          }
          if (name === 'loading') {
            await page.route('https://rows.example/rows', r => r.fulfill({json:[{name:'Received'}]}));
            await page.addInitScript(() => {
              const animate = Element.prototype.animate;
              Element.prototype.animate = function(...args) {
                const a = animate.call(this, ...args);
                a.pause();
                a.currentTime = 100;
                return a;
              };
            });
          }
          if (name === 'embed') {
            await page.goto(server.url.href + 'mount');
            expect(await page.evaluate(async () => {
              const {mount} = await import('/index.js');
              const host = document.querySelector('#app');
              const guest = mount(host);
              host.shadowRoot.querySelector('[data-testid=hide]').click();
              const [exit] = host.shadowRoot.getAnimations();
              guest.destroy();
              mount(host);
              return [exit.playState, exit.effect.target.isConnected];
            })).toEqual(['idle', false]);
          } else await page.goto(server.url.href);
          const mark = page.getByTestId('mark');
          const names = await page.evaluate(() => Array.from(document.styleSheets)
            .flatMap(sheet => Array.from(sheet.cssRules))
            .filter(rule => rule instanceof CSSKeyframesRule).map(rule => rule.name));
          if (name === 'loading') {
            await page.getByText('Received').waitFor();
            expect(await page.locator('[inert]').evaluate(el => [el.textContent, getComputedStyle(el).opacity])).toEqual(['Loading','0.5']);
          } else if (name === 'guarded') {
            expect(await page.getByTestId('hide').evaluate(focusDuringExit)).toEqual([false, true]);
          } else if (name === 'timing') {
            const [copies, css] = await page.getByTestId('hide').evaluate(sampleTiming);
            expect(css).toHaveLength(3);
            expect(copies).toEqual(css);
          } else if (name === 'shifts' || name === 'lazy') {
            await page.getByTestId('banner').nth(1).waitFor();
            const [copies, before, unowned] = await page.getByTestId('hide').evaluate(shiftedRows);
            expect(copies).toEqual(before);
            expect(unowned).toBe(0);
          } else if (['split', 'request'].includes(name)) {
            await page.evaluate(() => { window.initial = true; });
            await page.getByText('Open').click();
            await page.getByTestId('banner').waitFor();
            expect(await page.evaluate(() => window.initial)).toBe(true);
            await checkFade(page, false);
          } else if (name === 'window' || name === 'bottom') {
            const pane = page.getByTestId('pane');
            await page.getByTestId('banner').first().waitFor();
            const bottom = name === 'bottom';
            expect(await pane.evaluate(async (el, bottom) => {
              await new Promise(requestAnimationFrame);
              if (bottom) el.scrollTop = el.scrollHeight;
              const row = [...el.querySelectorAll('[data-testid=banner]')].at(bottom ? -1 : 0);
              const y = row.getBoundingClientRect().y;
              const hide = document.querySelector('[data-testid=hide]');
              hide.click();
              const exit = document.getAnimations()[0];
              if (!exit) return [];
              exit.pause();
              exit.currentTime = 100;
              const copy = exit.effect.target;
              if (bottom) hide.click();
              const result = [getComputedStyle(copy).opacity, copy.getBoundingClientRect().y === y,
                el.scrollHeight, el.contains(copy), !row.isConnected];
              document.querySelector('[data-testid=show]').click();
              return [...result, el.querySelectorAll('[inert]').length];
            }, bottom)).toEqual(['0.5', true, bottom ? 144 : 120, true, true, 0]);
          } else if (name === 'slide') {
            await page.evaluate(() => {
              document.startViewTransition = update => (window.slide = {update, types:new Set(), ready:Promise.resolve(), finished:new Promise(()=>{})});
            });
            await page.getByTestId('hide').click();
            expect(await page.evaluate(() => {
              slide.update();
              return [slide.types.has('exact-push'), document.getAnimations().length, location.pathname];
            })).toEqual([true, 0, '/detail']);
          } else if (name === 'tracks') {
            expect(await page.getByTestId('hide').evaluate(button => {
              button.click();
              const [exit] = document.getAnimations();
              exit.pause();
              exit.currentTime = 100;
              const css = getComputedStyle(exit.effect.target);
              return [css.translate, css.rotate, css.scale, css.backgroundColor, css.opacity, css.borderTopColor,
                css.boxShadow, css.fontWeight, css.fontStretch, css.strokeDashoffset, css.fontVariationSettings];
            })).toEqual(['25% 10px', '45deg', '0.75', 'rgb(128, 128, 128)', '0.5', 'rgb(128, 128, 128)',
              'rgba(255, 0, 0, 0.5) 2px 4px 3px 0px', '600', '110%', '10px', '"wdth" 100, "wght" 500']);
          } else if (name === 'frames') {
            await checkFrames(page);
          } else if (name === 'edge') {
            const frames = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
            const ends = () => page.getByTestId('ends').textContent();
            await frames();
            const before = await ends();
            await page.getByTestId('hide').evaluate(button => { button.click(); document.getAnimations()[0]?.pause(); });
            await page.getByTestId('pane').evaluate(el => { el.scrollTop = 1; });
            await frames();
            expect(await ends()).toBe(before);
            await page.getByTestId('pane').evaluate(el => { el.scrollTop = el.scrollHeight; });
            await frames();
            expect(await ends()).not.toBe(before);
          } else if (name === 'grouped') {
            const line = id => page.getByTestId(id).evaluate(row => getComputedStyle(row).backgroundImage !== 'none');
            expect([await line('first'), await line('last')]).toEqual([true, true]);
            const card = await page.getByTestId('only').evaluateHandle(row => row.parentElement);
            const border = () => card.evaluate(el => getComputedStyle(el).borderTopStyle);
            expect(await border()).toBe('solid');
            await page.getByTestId('hide').evaluate(button => { button.click(); for (const a of document.getAnimations()) a.pause(); });
            expect(await page.locator('[inert]').count()).toBe(2);
            expect([await line('first'), await line('last')]).toEqual([true, false]);
            expect(await border()).toBe('none');
          } else if (name === 'collapsed') {
            for (const id of ['hide', 'unfold']) await page.getByTestId(id).evaluate(button => button.click());
            expect(await page.locator('[inert]').count()).toBe(0);
          } else if (name === 'batch') {
            await checkBatch(page);
          } else if (['fade','routed','rows','list','embed','retained'].includes(name)) {
            await checkFade(page, ['rows','list','retained'].includes(name));
          } else if (name === 'fields' || name === 'paint') {
            await checkCopy(page, name === 'fields');
          } else if (name === 'awning') {
            await checkTransform(page);
          } else if (name === 'factors') {
            await checkFactors(page);
          } else if (name === 'swap' || name === 'passive') {
            expect(names).toEqual([]);
            await checkSwap(page);
          } else if (name === 'view') {
            expect(names).toEqual(['grow']);
            if (!dev) expect(await page.locator('script').count()).toBe(0);
            // With a 20px inset, the card enters at 200 − 80 and leaves at 300 − 20.
            await checkProgress(page, ['bar'], [[0, 50], [120, 50], [200, 75], [280, 100], [400, 100], [160, 62.5]]);
          } else if (name === 'scroll') {
            expect(names).toEqual(['grow']);
            await checkScroll(page);
          } else if (name === 'still') {
            expect(names).toEqual(['fade']);
            if (!dev) expect(await page.locator('script').count()).toBe(0);
            const frame = await mark.evaluate(el => {
              const animation = el.getAnimations()[0];
              animation.currentTime = 500;
              const {width, height} = el.getBoundingClientRect();
              return [Number(getComputedStyle(el).opacity), width, height];
            });
            expect(frame).toEqual([0.5, 210, 62]);
          } else {
            expect(names.sort()).toEqual(['appear', 'breathe']);
            const animations = () => mark.evaluate(el => el.getAnimations().map(a => a.animationName));
            expect(await animations()).toEqual(['breathe']);
            await page.getByTestId('toggle').click();
            expect(await animations()).toEqual([]);
            await page.getByTestId('toggle').click();
            expect(await animations()).toEqual(['breathe']);
            expect(await page.getByTestId('added').evaluate(el => getComputedStyle(el).animationName)).toBe('appear');
          }
        } finally { await page.close(); }
      }
    }
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(app, {recursive: true, force: true});
  }
}, 120000);

// Each element leaves and returns under a button of its own name.
const returning = `keyframes leave:
  to opacity=0
keyframes slide:
  to opacity=0 translate="0 40px"
keyframes enter:
  from opacity=0 translate="0 80px"
  to opacity=1 translate="0 0"
keyframes appear:
  from opacity=0
  to opacity=1
keyframes darken:
  to background-color="#000000"
keyframes tint:
  to -exact-tint-color="#0000ff"
keyframes dye:
  from -exact-tint-color="#ff0000"
  to -exact-tint-color="#0000ff"
keyframes brighten:
  from opacity=0 -exact-tint-color="#00ff00"
  to opacity=1 -exact-tint-color="#ffffff"
keyframes move:
  to translate="0 40px"
keyframes dim:
  from opacity=0.5
  to opacity=0
keyframes arrive:
  from opacity=0 transform="translateX(24px)" background-color="#000000"
  to opacity=1 transform="translateX(0px)" background-color="#ffffff"
component App:
  state tip = true
  state many = true
  state ink = true
  state ease = true
  state loop = true
  state card = true
  state deep = true
  state rows = 3
  state long = 200
  action toggleTip:
    tip = !tip
  action toggleMany:
    many = !many
  action toggleInk:
    ink = !ink
  action toggleEase:
    ease = !ease
  action toggleLoop:
    loop = !loop
  action toggleCard:
    card = !card
  action toggleDeep:
    deep = !deep
  action toggleRow:
    rows = rows == 3 ? 2 : 3
  action toggleLong:
    long = long == 200 ? 1 : 200
  view:
    column width=300:
      button "Tip" testId="toggle-tip" press=toggleTip
      button "Many" testId="toggle-many" press=toggleMany
      button "Ink" testId="toggle-ink" press=toggleInk
      button "Ease" testId="toggle-ease" press=toggleEase
      button "Loop" testId="toggle-loop" press=toggleLoop
      button "Card" testId="toggle-card" press=toggleCard
      button "Deep" testId="toggle-deep" press=toggleDeep
      button "Row" testId="toggle-row" press=toggleRow
      button "Long" testId="toggle-long" press=toggleLong
      if tip:
        text "tip" -exact-exit-animation="leave 2s linear both"
      if many:
        text "pair" animation="appear 300ms linear both, appear 600ms linear both" -exact-exit-animation="leave 2s linear both"
        text "chain" animation="appear 300ms linear both, appear 300ms linear 400ms" -exact-exit-animation="leave 2s linear both"
        text "waiting" animation="appear 300ms linear 100ms, appear 300ms linear 400ms" -exact-exit-animation="leave 2s linear both"
        text "looped" animation="appear 300ms linear both, appear 400ms linear 2" -exact-exit-animation="leave 2s linear both"
        text "paused" animation="appear 300ms linear 100ms paused" -exact-exit-animation="leave 2s linear both"
        text "hint" background-color="#ffffff" animation="arrive 300ms linear 100ms" -exact-exit-animation="leave 2s linear both"
      if ink:
        text "ink" background-color="#ffffff" -exact-exit-animation="darken 2s linear both"
        text "plain" -exact-exit-animation="dye 2s linear both"
        text "bright" animation="brighten 400ms linear both" -exact-exit-animation="tint 2s linear both"
      if ease:
        text "ease" -exact-exit-animation="leave 2s ease-in both"
        text "combined" -exact-exit-animation="leave 2s linear both, move 400ms ease-in both"
        text "delayed" -exact-exit-animation="dim 2s linear 1s both"
      if loop:
        text "twice" animation="appear 400ms linear 2" -exact-exit-animation="leave 2s linear both"
        text "backwards" animation="appear 400ms linear reverse" -exact-exit-animation="leave 2s linear both"
      if card:
        text "card" animation="enter 400ms linear" -exact-exit-animation="slide 2s linear both"
      if deep:
        column:
          row:
            text "deep" -exact-exit-animation="leave 2s linear both"
      for i in range(rows) key=i:
        text \`row \${i}\` -exact-exit-animation="leave 2s linear both"
      list virtualized=true estimated-item-height=48 listStyle="none" height=120:
        for i in range(long) key=i:
          text \`long \${i}\` height=48 -exact-exit-animation="leave 2s linear both"
`;

const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];
for (const engine of engines) {
  test(`${engine}: an element that returns during its exit shows once and goes on from there`, async () => {
    await withBrowserApp('exit-return', async (app, chromium) => {
      const browser = engine === 'chromium' ? chromium : await suiteBrowser(engine);
      try {
        writeFileSync(resolve(app, 'app.json'), readFileSync(resolve(root, 'apps/hello/app.json')));
        writeFileSync(resolve(app, 'app.contract'), returning);
        for (const flags of [[], ['--dev']]) {
          const page = await publishedPage(app, resolve(app, 'site' + flags.length), browser, {
            flags,
            init: flags.length ? () => CSS.registerProperty({
              name: '--exact-tint', syntax: '<color>', inherits: false, initialValue: 'red',
            }) : undefined,
          });
          // Presses the button, and holds what then moves at `ms`.
          const press = (button, name, ms) => page.evaluate(async ([button, name, ms]) => {
            document.querySelector(`[data-testid="toggle-${button}"]`).click();
            // A long list places its rows in the next frame.
            if (button === 'long') await new Promise(requestAnimationFrame);
            return window.look(name, ms);
          }, [button, name, ms]);
          const look = (name, ms) => page.evaluate(([name, ms]) => window.look(name, ms), [name, ms]);
          await page.evaluate(() => {
            // The opacity, the shift and `inert` of each element with this text.
            window.look = (name, ms) => {
              for (const a of document.getAnimations()) { a.pause(); a.currentTime = ms; }
              return [...document.querySelectorAll('*')]
                .filter(el => el.textContent.trim() === name && !el.children.length)
                .map(el => {
                  const {opacity, translate} = getComputedStyle(el);
                  const shift = translate === 'none' ? 0 : parseFloat(translate.split(' ')[1] ?? 0);
                  return [Number(opacity), shift, !!el.closest('[inert]')].map(n => n.toFixed ? Number(n.toFixed(2)) : n);
                });
            };
          });
          for (const [button, name] of [['tip', 'tip'], ['deep', 'deep'], ['row', 'row 2'], ['long', 'long 1']]) {
            expect(await press(button, name, 500), name).toEqual([[0.75, 0, true]]);
            // It comes back in the time that it was leaving.
            expect(await press(button, name, 0), name).toEqual([[0.75, 0, false]]);
            expect(await look(name, 250), name).toEqual([[0.88, 0, false]]);
            // It leaves again from what it shows.
            expect(await press(button, name, 0), name).toEqual([[0.88, 0, true]]);
            // Back at once, it still has the other half of its way to go.
            expect(await press(button, name, 0), name).toEqual([[0.88, 0, false]]);
            expect(await look(name, 125), name).toEqual([[0.94, 0, false]]);
            expect(await look(name, 1e6), name).toEqual([[1, 0, false]]);
          }
          // So does any other value that the exit animates.
          const ink = () => page.evaluate(() => {
            const [el, ...more] = [...document.querySelectorAll('*')].filter(el => el.textContent.trim() === 'ink' && !el.children.length);
            return [Number(getComputedStyle(el).backgroundColor.match(/\d+/)[0]), more.length];
          });
          for (const [step, ms, shade] of [[press, 1000, 128], [press, 0, 128], [look, 500, 191], [press, 0, 191], [press, 0, 191], [look, 1e6, 255]]) {
            await (step === press ? press('ink', 'ink', ms) : look('ink', ms));
            const [red, others] = await ink();
            expect(Math.abs(red - shade), `${red} for ${shade}`).toBeLessThan(2);
            expect(others).toBe(0);
          }
          // Read the tint through a CSS consumer, with and without an entrance.
          await page.addStyleTag({content:'* {color:var(--exact-tint,red) !important}'});
          const tints = () => page.evaluate(() => [...document.querySelectorAll('*')]
            .filter(el => !el.children.length && ['plain', 'bright'].includes(el.textContent.trim()))
            .map(el => getComputedStyle(el).color));
          await press('ink', 'plain', 1500);
          const shades = flags.length ? ['rgb(64, 0, 191)', 'rgb(64, 64, 255)'] : ['rgb(0, 0, 255)', 'rgb(0, 0, 255)'];
          expect(await tints()).toEqual(shades);
          await press('ink', 'plain', 0);
          expect(await tints()).toEqual(shades);
          await press('ink', 'plain', 0);
          expect(await tints()).toEqual(['rgb(255, 0, 0)', shades[1]]);
          await press('ink', 'plain', 400);
          expect((await tints())[1]).toBe('rgb(255, 255, 255)');
          await look('plain', 1e6);
          expect(await tints()).toEqual(['rgb(255, 0, 0)', 'rgb(255, 255, 255)']);
          // The way back has the easing of the exit.
          const [[left]] = await press('ease', 'ease', 1000);
          expect(left).toBeCloseTo(1 - 0.315, 1);
          expect(await press('ease', 'ease', 0)).toEqual([[left, 0, false]]);
          const [[half]] = await look('ease', 500);
          // A linear way back would be at 0.84.
          expect(Math.abs(half - 0.78), `${half} half way`).toBeLessThan(0.02);
          await look('delayed', 1e6);
          expect(await press('ease', 'delayed', 500)).toEqual([[0.5, 0, true]]);
          expect(await press('ease', 'delayed', 0)).toEqual([[0.5, 0, false]]);
          expect(await look('delayed', 250)).toEqual([[0.75, 0, false]]);
          expect(await look('delayed', 500)).toEqual([[1, 0, false]]);
          // The slide finishes before the fade and keeps its own easing.
          await look('combined', 1e6);
          expect(await press('ease', 'combined', 1000)).toEqual([[0.5, 40, true]]);
          expect(await press('ease', 'combined', 0)).toEqual([[0.5, 40, false]]);
          const [[opacity, shift]] = await look('combined', 200);
          expect(opacity).toBe(0.6);
          expect(shift).toBeCloseTo(27.4, 1);
          expect(await look('combined', 400)).toEqual([[0.7, 0, false]]);
          // An entrance that repeats or plays backwards keeps its own frames under the way back.
          for (const name of ['twice', 'backwards']) {
            await look(name, 1e6);
            await press('loop', name, 1000);
            expect(await press('loop', name, 0), name).toEqual([[0.5, 0, false]]);
            expect(await page.evaluate(name => document.getAnimations()
              .filter(a => a.animationName && a.effect.target.textContent.trim() === name)
              .map(a => a.effect.getKeyframes().map(frame => frame.opacity)), name), name).toEqual([['0', '1']]);
          }
          // Of several entrances of one property, the last that shows at the turn goes on from there.
          for (const [name, ...steps] of [
            ['pair', [0, 0.5], [300, 0.75], [600, 1]],
            // The second waits without a fill, so the first shows until then.
            ['chain', [0, 0.5], [150, 0.75], [399, 1], [550, 0.5]],
            // Both wait, so the first to start does.
            ['waiting', [0, 0.5], [99, 0.5], [250, 0.75], [550, 0.5]],
            // The last one repeats, and the way back plays over it.
            ['looped', [0, 0.5], [200, 0.5], [1000, 1]],
            // One that is paused never gets there.
            ['paused', [0, 0.5], [500, 0.75], [1e6, 1]],
          ]) {
            await look(name, 1e6);
            expect(await press('many', name, 1000), name).toEqual([[0.5, 0, true]]);
            await press('many', name, 0);
            for (const [ms, opacity] of steps) expect(await look(name, ms), `${name} at ${ms}`).toEqual([[opacity, 0, false]]);
          }
          // An entrance without a fill holds only what the copy showed during its delay.
          await look('hint', 1e6);
          await press('many', 'hint', 1000);
          await press('many', 'hint', 0);
          for (const [ms, opacity, shade] of [[0, 0.5, 255], [99, 0.5, 255], [100, 0.5, 0], [250, 0.75, 128], [400, 1, 255]]) {
            expect(await look('hint', ms), `hint at ${ms}`).toEqual([[opacity, 0, false]]);
            const [red, x] = await page.evaluate(() => {
              const el = [...document.querySelectorAll('*')].find(el => el.textContent.trim() === 'hint' && !el.children.length);
              const {backgroundColor, translate, transform} = getComputedStyle(el);
              return [Number(backgroundColor.match(/\d+/)[0]), (parseFloat(translate) || 0) + new DOMMatrix(transform).e];
            });
            expect(Math.abs(red - shade), `${red} for ${shade} at ${ms}`).toBeLessThan(2);
            expect(x).toBe(ms === 100 ? 24 : ms === 250 ? 12 : 0);
          }
          expect(await look('card', 1e6)).toEqual([[1, 0, false]]);
          expect(await press('card', 'card', 1000)).toEqual([[0.5, 20, true]]);
          // Its entrance starts from there.
          expect(await press('card', 'card', 0)).toEqual([[0.5, 20, false]]);
          expect(await look('card', 200)).toEqual([[0.75, 10, false]]);
          expect(await look('card', 1e6)).toEqual([[1, 0, false]]);
          // The next entrance, after a whole exit, is the authored one.
          await press('card', 'card', 0);
          await page.evaluate(async () => {
            const exits = document.getAnimations();
            for (const a of exits) a.finish();
            await Promise.all(exits.map(a => a.finished));
          });
          expect(await press('card', 'card', 0)).toEqual([[0, 80, false]]);
          await page.close();
        }
      } finally { if (browser !== chromium) await browser.close(); }
    });
  }, 60000);
}

const tilt = `type Preferences = {
  prefersReducedMotion: bool,
}
component App:
  resource preferences = exactViewport() as shape Preferences
  state x = 0
  state taps = 0
  action move(dx: number, dy: number):
    x = x + dx
  action release(vx: number, vy: number):
    x = 0
  action cancel:
    x = 0
  action left:
    x = -80
  action right:
    x = 80
  action tap:
    taps = taps + 1
  view:
    column padding=100:
      row width="20rem" height=160 rotate=(preferences.prefersReducedMotion ? 0 : x / 80) translate=(x.toString() + "px") transform=(preferences.prefersReducedMotion ? "none" : (x > 0 ? "perspective(800px) rotateY(6deg)" : (x < 0 ? "perspective(800px) rotateY(-6deg)" : "none"))) pan=move panrelease=release pancancel=cancel touch-action="none":
        box width=10 height=160 testId="left"
        column flex=1:
          text "Example"
          button "Tap" width="4rem" testId="button" press=tap
          text taps.toString() testId="taps"
        box width=10 height=160 testId="right"
      button "Left" testId="minus" press=left
      button "Right" testId="plus" press=right
`;

for (const engine of engines) {
  test(`${engine} tilts a dragged box about Y and hits its nested button`, async () => {
    await withBrowserApp('tilt', async (app, chromium) => {
      const browser = engine === 'chromium' ? chromium : await suiteBrowser(engine);
      try {
        writeFileSync(resolve(app, 'app.json'), readFileSync(resolve(root, 'apps/hello/app.json')));
        writeFileSync(resolve(app, 'app.contract'), tilt);
        const page = await publishedPage(app, resolve(app, 'site'), browser);
        const edges = async (direction, reduced = false) => {
          await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
          const l = await page.getByTestId('left').boundingBox();
          const r = await page.getByTestId('right').boundingBox();
          expect(Math.abs(l.x - 100 - direction * 80)).toBeLessThan(5);
          for (const [edge, side] of [[l, direction], [r, -direction]]) {
            const height = reduced || !side ? 160 : side > 0 ? 163.5 : 157;
            expect(Math.abs(edge.height - height)).toBeLessThan(0.6);
          }
        };
        await edges(0);
        for (const reduced of [false, true]) {
          await page.emulateMedia({reducedMotion: reduced ? 'reduce' : 'no-preference'});
          await page.mouse.move(260, 220);
          await page.mouse.down();
          await page.mouse.move(340, 220, {steps: 5});
          await edges(1, reduced);
          await page.mouse.move(180, 220, {steps: 10});
          await edges(-1, reduced);
          await page.mouse.up();
          await edges(0);
        }
        await page.emulateMedia({reducedMotion: 'no-preference'});
        await page.mouse.move(260, 220);
        await page.mouse.down();
        await page.mouse.move(340, 220, {steps: 5});
        await edges(1);
        // Losing capture cancels a pan before the button comes up.
        await page.evaluate(() => document.addEventListener('pointermove', e => {
          e.target.releasePointerCapture(e.pointerId);
        }, {once: true}));
        await page.mouse.move(341, 220);
        await page.mouse.move(342, 220);
        await edges(0);
        await page.mouse.up();
        for (const direction of [1, -1]) {
          await page.getByTestId(direction > 0 ? 'plus' : 'minus').click();
          await edges(direction);
          const b = await page.getByTestId('button').boundingBox();
          await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
          expect(await page.getByTestId('taps').textContent()).toBe(direction > 0 ? '1' : '2');
        }
        await page.close();
      } finally {
        if (browser !== chromium) await browser.close();
      }
    });
  }, 60000);
}
