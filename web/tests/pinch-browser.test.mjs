import {expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';
import {publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages();

// The rows hear a tap of their own, so both elements follow each finger.
const grid = `component App:
  state heard = ""
  state ends = ""
  state at = ""
  state on = true
  state taps = 0
  action zooming(name: string, scale: number, x: number, y: number):
    heard = \`\${heard}\${scale > 1 ? "+" : "-"}\`
    at = \`\${round(x)},\${round(y)}\`
  action settled(name: string, scale: number, x: number, y: number):
    ends = \`\${ends}\${name}:\${round(scale * 100) / 100}@\${round(x)},\${round(y)} \`
  action tapped:
    taps = taps + 1
  action clear:
    heard = ""
    ends = ""
    at = ""
  action off:
    on = false
  view:
    column:
      button "Clear" press=clear
      button "Off" press=off
      text heard testId="heard"
      text ends testId="ends"
      text at testId="at"
      text \`\${taps}\` testId="taps"
      list testId="grid" width=400 height=300 position="fixed" top=200 left=0 gesture=(on ? "pinch(min-delta=0.05)" : "tap(taps=2)") pinch=zooming("grid") pinchrelease=settled("grid"):
        for n in range(40) key=n:
          row height=60 gesture="tap(taps=2)" dblclick=tapped:
            text \`Row \${n}\`
      box testId="released" width=200 height=200 position="fixed" top=200 left=450 gesture="pinch(min-delta=0)" pinchrelease=settled("released")
`;

published('a pinch reaches its action, and the page keeps its own zoom', 'pinch', grid, '/', async page => {
  const cdp = await page.context().newCDPSession(page);
  const touch = (type, ...points) => cdp.send('Input.dispatchTouchEvent', {type,
    touchPoints: points.map(([x, y], id) => ({x, y, id}))});
  const text = id => page.getByTestId(id).textContent();
  const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
  const frames = () => page.evaluate(() => new Promise(done =>
    requestAnimationFrame(() => requestAnimationFrame(done))));
  const ends = async want => {
    await page.waitForFunction(() => document.querySelector('[data-testid=ends]').textContent);
    expect(await text('ends')).toBe(want);
    await press('Clear');
  };
  const zoom = () => page.evaluate(() => [visualViewport.scale, devicePixelRatio, innerWidth]);
  const scrolled = () => page.getByTestId('grid').evaluate(node => node.scrollTop);
  await page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
  // The number of fingers of each move, by whether the page keeps the browser from scrolling with it.
  await page.evaluate(() => {
    window.moves = {true: new Set(), false: new Set()};
    addEventListener('touchmove', e => moves[e.defaultPrevented].add(e.touches.length));
  });
  const natural = await zoom();
  expect(natural[0]).toBe(1);

  // Chromium keeps a move of less than about 15 to itself, so the fingers start 340 apart.
  await touch('touchStart', [20, 300], [360, 300]);
  await touch('touchMove', [20, 300], [376, 300]);
  await frames();
  expect(await text('heard'), '4.7 % is less than min-delta').toBe('');
  await touch('touchMove', [20, 300], [380, 300]);
  await frames();
  expect(await text('heard')).toBe('+');
  // The page hears at most one value for each frame, however many the browser reports.
  await touch('touchMove', [100, 320], [270, 320]);
  await frames();
  expect(await text('at')).toBe('185,320');
  await touch('touchMove', [115, 320], [285, 320]);
  await touch('touchEnd');
  await ends('grid:0.5@200,320 ');
  expect(await scrolled()).toBe(0);

  await touch('touchStart', [50, 300], [250, 300]);
  await touch('touchMove', [100, 300], [200, 300]);
  await touch('touchCancel');
  await ends('grid:1@150,300 ');

  await touch('touchStart', [470, 300], [630, 300]);
  await touch('touchMove', [510, 300], [590, 300]);
  await touch('touchEnd');
  await ends('released:0.5@550,300 ');

  // The pinch reports viewport distances and positions even under unequal scales.
  const stretch = scale => page.getByTestId('grid').evaluate((node, scale) => {
    node.parentElement.style.transformOrigin = scale ? '0 0' : '';
    node.parentElement.style.scale = scale;
  }, scale);
  await stretch('0.5 1');
  await touch('touchStart', [50, 300], [150, 300]);
  await touch('touchMove', [100, 250], [100, 400]);
  await frames();
  expect(await text('at')).toBe('100,325');
  await touch('touchEnd');
  await ends('grid:1.5@100,325 ');
  await stretch('');

  // One finger scrolls.
  await page.getByTestId('grid').evaluate(node =>
    node.addEventListener('scrollend', () => { node.dataset.rested = ''; }, {once: true}));
  await touch('touchStart', [150, 450]);
  for (const y of [430, 400, 370, 340]) await touch('touchMove', [150, y]);
  await touch('touchEnd');
  await page.waitForSelector('[data-testid=grid][data-rested]');
  expect(await scrolled()).toBeGreaterThan(40);
  expect(await page.evaluate(() => [[...moves.true], [...moves.false]])).toEqual([[2], [1]]);
  expect(await text('ends')).toBe('');
  const resting = await scrolled();

  // Two fingers that also move along the list do not scroll it.
  await touch('touchStart', [40, 440], [360, 440]);
  for (const y of [420, 380, 340, 300]) {
    await touch('touchMove', [440 - y, y], [y - 40, y]);
    await frames();
  }
  await touch('touchEnd');
  await ends('grid:0.38@200,300 ');
  expect(await scrolled()).toBe(resting);

  // A trackpad's pinch is a wheel with Control.
  const wheel = (x, y, deltaY) => cdp.send('Input.dispatchMouseEvent',
    {type: 'mouseWheel', x, y, deltaX: 0, deltaY, modifiers: 2});
  await wheel(120, 310, -2);
  await frames();
  expect(await text('heard'), '2 % is less than min-delta').toBe('');
  await wheel(120, 310, -8);
  await frames();
  expect(await text('heard')).toBe('+');
  await wheel(120, 310, -10);
  await ends('grid:1.22@120,310 ');
  await wheel(500, 310, 20);
  await ends('released:0.82@500,310 ');
  expect(await zoom()).toEqual(natural);
  expect(await scrolled()).toBe(resting);

  // Safari's own events for a trackpad.
  await page.getByTestId('grid').evaluate(node => {
    for (const [type, scale] of [['gesturestart', 1], ['gesturechange', 1.5], ['gestureend', 1.6]]) {
      const event = new MouseEvent(type, {bubbles: true, cancelable: true, clientX: 60, clientY: 330});
      event.scale = scale;
      if (node.dispatchEvent(event)) throw new Error(`${type} zooms the page`);
    }
  });
  await ends('grid:1.6@60,330 ');

  // Covering the grid can stop further moves, but the app still needs the release.
  const cover = (attr, on) => page.getByTestId('grid').evaluate((el, [attr, on]) =>
    (attr === 'inert' ? el.parentElement : el).toggleAttribute(attr, on), [attr, on]);
  for (const [attr, end, scale] of [['inert', 'touchCancel', 1], ['disabled', 'touchEnd', 2]]) {
    await touch('touchStart', [100, 300], [200, 300]);
    await touch('touchMove', [100, 300], [300, 300]);
    await frames();
    expect(await text('heard')).toBe('+');
    await cover(attr, true);
    await touch(end);
    await cover(attr, false);
    await ends(`grid:${scale}@200,300 `);
  }

  // The declaration can change while the fingers are down.
  await touch('touchStart', [100, 300], [200, 300]);
  await touch('touchMove', [50, 300], [250, 300]);
  await press('Off');
  await ends('grid:1@150,300 ');
  await touch('touchMove', [20, 300], [280, 300]);
  await touch('touchEnd');
  await frames();
  expect(await text('ends') + await text('heard')).toBe('');
  expect(await text('taps')).toBe('0');
});

published('an app without a pinch action ships no pinch', 'no-pinch',
  grid.replaceAll(/ pinch(release)?=\w+\("\w+"\)/g, ''), '/', async page => {
    await page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
    const sources = await page.evaluate(async () => {
      const modules = performance.getEntriesByType('resource').map(entry => entry.name);
      const names = modules.filter(name => /exact-motion|motion\.\w+\.wasm/.test(name));
      return Promise.all(names.map(async name => [name, new TextDecoder('latin1').decode(await (await fetch(name)).arrayBuffer())]));
    });
    expect(sources.length).toBe(2);
    for (const [name, source] of sources) expect(/m_gp_pinch|gesturechange|\$pinch/.test(source), name).toBe(false);
  });

published('a covered grid finishes a trackpad pinch but accepts no new one', 'pinch-trackpad', grid, '/', async page => {
  await page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
  const taken = await page.getByTestId('grid').evaluate(el => {
    const send = type => {
      const event = new WheelEvent(type, {ctrlKey: true, deltaY: -20, bubbles: true, cancelable: true});
      event.scale = 1.5;
      return !el.dispatchEvent(event);
    };
    const taken = [];
    for (const attr of ['disabled', 'inert']) {
      el.setAttribute(attr, '');
      for (const type of ['wheel', 'gesturestart', 'gesturechange', 'gestureend']) {
        if (send(type)) taken.push([attr, type]);
      }
      el.removeAttribute(attr);
    }
    send('gesturestart');
    send('gesturechange');
    el.setAttribute('disabled', '');
    send('gestureend');
    return taken;
  });
  expect(taken).toEqual([]);
  expect(await page.getByTestId('ends').textContent()).toBe('grid:1.5@0,0 ');
});

published('clearing a gesture ends a pinch once', 'pinch-clear',
  grid.replace(': "tap(taps=2)"', ': ""'), '/', async page => {
    await page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
    const node = page.getByTestId('grid');
    await node.evaluate(el => {
      const event = new MouseEvent('gesturechange', {clientX: 100, clientY: 300, cancelable: true});
      event.scale = 1.5;
      el.dispatchEvent(event);
    });
    await page.waitForFunction(() => document.querySelector('[data-testid=heard]').textContent);
    await page.getByRole('button', {name: 'Off'}).evaluate(el => el.click());
    await page.waitForFunction(() => !document.querySelector('[data-testid=grid]').style.touchAction);
    expect(await page.getByTestId('ends').textContent()).toBe('grid:1@100,300 ');
  });

published('two synchronous changes end the original pinch once', 'pinch-twice', grid, '/', async page => {
  await page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
  const ends = await page.evaluate(async () => {
    const url = performance.getEntriesByType('resource').find(e => e.name.includes('/exact-motion.')).name;
    const {mountMotion} = await import(url);
    const root = document.body.appendChild(document.createElement('div'));
    const el = root.appendChild(document.createElement('div'));
    const ends = [];
    el.dataset.exactGesture = 'pinch';
    el.$pinchrelease = scale => ends.push(scale);
    const mounted = await mountMotion(root);
    el.dispatchEvent(new WheelEvent('wheel', {ctrlKey: true, deltaY: -20, cancelable: true}));
    for (const dsl of ['tap(taps=2)', 'swipe(right)']) {
      el.dataset.exactGesture = dsl;
      mounted.sync();
    }
    await Promise.resolve();
    mounted.close();
    root.remove();
    return ends;
  });
  expect(ends).toEqual([1]);
});

// Synthetic events also show the order that only Safari sends, in every browser.
const synthetic = page => page.evaluate(() => {
  window.finger = (el, type, id, x, y = 300) => el.dispatchEvent(new PointerEvent(`pointer${type}`, {
    pointerId: id, pointerType: 'touch', isPrimary: id === 11, clientX: x, clientY: y, bubbles: true, cancelable: true}));
  window.zoom = (el, type, scale) => el.dispatchEvent(Object.assign(new MouseEvent(type, {
    clientX: 60, clientY: 330, bubbles: true, cancelable: true}), {scale}));
  window.spread = el => {
    finger(el, 'down', 11, 100);
    finger(el, 'down', 12, 200);
    zoom(el, 'gesturestart', 1);
    finger(el, 'move', 12, 300);
    zoom(el, 'gesturechange', 2);
  };
});
const ready = page => page.waitForFunction(() => document.querySelector('[data-testid=grid]').style.touchAction);
const frames = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));

const released = async (page, want) => {
  await frames(page);
  expect(await page.getByTestId('ends').textContent()).toBe(want);
};

for (const [end, want] of [['up', 'grid:2@200,300 '], ['cancel', 'grid:1@200,300 ']]) {
  published(`Safari's own end adds no release after pointer${end}`, `pinch-${end}`, grid, '/', async page => {
    await ready(page);
    await synthetic(page);
    await page.getByTestId('grid').evaluate((el, end) => {
      spread(el);
      finger(el, end, 11, 100);
      finger(el, end, 12, 300);
      zoom(el, 'gesturechange', 1.4);
      zoom(el, 'gestureend', 1.4);
    }, end);
    await released(page, want);
  });
}

published('a gesture that began on a disabled grid gives no release', 'pinch-unstarted', grid, '/', async page => {
  await ready(page);
  await synthetic(page);
  await page.getByTestId('grid').evaluate(el => {
    zoom(el, 'gestureend', 1.4);
    el.setAttribute('disabled', '');
    zoom(el, 'gesturestart', 1);
    el.removeAttribute('disabled');
    zoom(el, 'gestureend', 1.4);
  });
  await released(page, '');
});

published('the rest of a wheel does not end the pinch of the fingers after it', 'pinch-wheel', grid, '/', async page => {
  await ready(page);
  await synthetic(page);
  await page.getByTestId('grid').evaluate(async el => {
    el.dispatchEvent(new WheelEvent('wheel', {ctrlKey: true, deltaY: -20, clientX: 60, clientY: 330, cancelable: true}));
    spread(el);
    await new Promise(done => setTimeout(done, 300));
    finger(el, 'up', 12, 300);
    finger(el, 'up', 11, 100);
  });
  await released(page, 'grid:1.22@60,330 grid:2@200,300 ');
});

published('two fingers on a disabled grid stay with the page', 'pinch-disabled', grid, '/', async page => {
  await ready(page);
  await synthetic(page);
  const kept = await page.getByTestId('grid').evaluate(el => {
    const moved = () => !el.dispatchEvent(new Event('touchmove', {cancelable: true}));
    const kept = [];
    for (const [before, during] of [[false, false], [true, true], [false, true]]) {
      el.toggleAttribute('disabled', before);
      spread(el);
      el.toggleAttribute('disabled', during);
      kept.push(moved());
      finger(el, 'up', 12, 300);
      finger(el, 'up', 11, 100);
    }
    return kept;
  });
  expect(kept, 'enabled, disabled, and disabled during the pinch').toEqual([true, false, true]);
});

const nested = `component App:
  state heard = ""
  action tapped(e: TapEvent):
    heard = \`\${heard}\${round(e.offsetX)},\${round(e.offsetY)} \`
  action settled(scale: number, x: number, y: number):
    heard = \`\${heard}pinch \`
  view:
    column:
      text heard testId="ends"
      box testId="grid" width=400 height=300 position="fixed" top=200 left=0 gesture="pinch(min-delta=0.05)" pinchrelease=settled:
        box testId="inner" width=100 height=100 position="absolute" top=0 left=250 gesture="swipe(right), tap(taps=2)" dblclick=tapped
`;

published('an element inside a pinch area keeps its own gestures', 'pinch-nested', nested, '/', async page => {
  await ready(page);
  await synthetic(page);
  await page.getByTestId('inner').evaluate(el => {
    const outer = el.parentElement;
    finger(outer, 'down', 11, 50);
    for (const type of ['down', 'up', 'down', 'up']) finger(el, type, 12, 280, 240);
    finger(outer, 'up', 11, 50);
  });
  await released(page, '30,40 ');

  // A drag at a right angle to the line between the fingers hardly changes their distance.
  const captured = await page.getByTestId('inner').evaluate(el => {
    finger(el.parentElement, 'down', 11, 295, 480);
    finger(el, 'down', 12, 280, 240);
    finger(el, 'move', 12, 310, 240);
    const captured = el.$captures;
    finger(el, 'up', 12, 310, 240);
    finger(el.parentElement, 'up', 11, 295, 480);
    return captured;
  });
  expect(captured).toBe(true);
});

test('a page with gestures and a policy is served with leave to compile WebAssembly', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-pinch-policy-'));
  try {
    writeFileSync(join(app, 'app.contract'), grid);
    writeFileSync(join(app, 'app.json'), JSON.stringify({name: 'Pinch', app: {id: 'dev.exact.pinch', name: 'Pinch'},
      host: {web: {csp: {'connect-src': ['https://api.example']}}}}));
    const out = join(app, 'site');
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    expect((await staticPublication(out)('/')).found.policy).toContain(" 'wasm-unsafe-eval'; worker-src 'none';");
  } finally {
    rmSync(app, {recursive: true, force: true});
  }
});
