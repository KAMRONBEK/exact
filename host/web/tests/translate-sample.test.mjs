// A hold adopts the `translate` the page shows (motion-glue.js `sample`), in px: an axis
// that is a length, a percentage, or the `calc()` of both that the glue's own spring
// writes from a px offset to a % rest. A percentage is of the untransformed reference
// box (CSS Transforms 2 §5, `transform-box`), not the element's transformed bounds.
import { beforeAll, afterAll, expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium, suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { need } from '../../../scripts/coverage.mjs';
import { withLook } from '../look.mjs';

const WEB = resolve(import.meta.dir, '..');
const ROOT = resolve(WEB, '../..');
const prodStyle = withLook(readFileSync(resolve(WEB, 'index.html'), 'utf8')).match(/<style>[\s\S]*?<\/style>/)[0];
const { unavailable } = chromium();
const check = need('chrome', unavailable);
let server, browser;
const fixture = `<!doctype html>
<style>body{margin:0}</style>
<div id="box" style="position:absolute;left:300px;top:20px;width:180px;height:80px;padding:10px;border:0 solid"></div>
<div id="scaled" style="position:absolute;left:300px;top:200px;scale:0.5"><div id="inner" style="width:200px;height:100px"></div></div>
<div id="row" style="position:absolute;left:300px;top:400px;width:200px;height:44px;touch-action:pan-y"></div>
<div id="sized" style="position:absolute;left:600px;top:20px;width:200px;height:100px;padding:10px 20px;border:5px solid;box-sizing:border-box"></div>
<svg id="art" viewBox="0 0 400 200" style="position:absolute;left:0;top:500px;width:200px;height:100px">
  <rect id="rect" x="10" y="10" width="40" height="20" stroke="black" stroke-width="4"/>
</svg>
<script type="module">
  import { motionController } from './motion-glue.js';
  const byId = id => document.getElementById(id);
  const views = new Map([[1, byId('box')], [2, byId('inner')], [3, byId('row')], [4, byId('rect')], [5, byId('sized')]]);
  window.calls = [];
  let serial = 0;
  window.motion = motionController({ views, now: () => performance.now(), generation: () => 1,
    inert: () => false, applyBatch() {}, request(r) {
      if (r.op === 'gesture') return { slop: 4, knee: 64, resistance: 0.2 };
      calls.push(r);
      if (r.op === 'begin') return { token: String(++serial), value: [r.x, r.y] };
      return { accepted: true };
    } });
  byId('row').exactHandlers = ['swiperight', 'swipeleft'];
  motion.attachSwipe(byId('row'), 3, (type, fn) => byId('row').addEventListener(type, fn));
  // The value a hold on view \`id\` begins at, with \`style\` set on it first.
  window.caught = (id, style) => {
    const el = views.get(id);
    el.style.cssText += style;
    calls.length = 0;
    const h = motion.begin(id, 'translate');
    if (h) motion.end(h, [0, 0], true);
    el.style.removeProperty('translate'); el.style.removeProperty('scale'); el.style.removeProperty('rotate');
    el.style.removeProperty('transform-box');
    const begin = calls.find(c => c.op === 'begin');
    return begin ? [begin.x, begin.y].map(v => Math.round(v * 1000) / 1000) : null;
  };
</script>`;

const viewportFixture = `<!doctype html>${prodStyle}<div id="exact-root"></div>
<script type="module">
  import { createInputHandlers } from './input-glue.js';
  createInputHandlers({ root: document.getElementById('exact-root'), views: new Map(), retiredViews: new Set(), agentMode: true, ready: () => true, inertAncestor: () => false, dispatch() {} });
  window.ready = true;
</script>`;

beforeAll(async () => {
  if (unavailable) return;
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
    const path = new URL(req.url).pathname;
    if (path === '/') return new Response(fixture, { headers: { 'content-type': 'text/html' } });
    if (path === '/viewport') return new Response(viewportFixture, { headers: { 'content-type': 'text/html' } });
    if (path === '/favicon.ico') return new Response(null, { status: 404 });
    return new Response(Bun.file(new URL('..' + path, import.meta.url)));
  } });
  browser = await suiteBrowser();
});
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
});

async function open() {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(`http://127.0.0.1:${server.port}/`);
  await page.waitForFunction(() => window.caught);
  return { page, errors };
}

check('a hold begins at a translate of px, %, or calc() of both', async () => {
  const { page, errors } = await open();
  try {
    // #box: a 200×100 border box (180×80 content and 10px padding).
    const cases = [
      ['translate: 30px', [30, 0]],
      ['translate: 50%', [100, 0]],
      ['translate: calc(50% + 10px)', [110, 0]],
      ['translate: calc(10px + -50%) calc(25% - 5px)', [-90, 20]],
      ['translate: calc(-50% - 60px)', [-160, 0]],
      ['translate: 1.5e1px 0.5e1%', [15, 5]],
    ];
    for (const [style, want] of cases) expect([style, await page.evaluate(([id, s]) => caught(id, s), [1, style])]).toEqual([style, want]);
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
});

check('a percentage is of the untransformed box, under its own and its ancestors\' transforms', async () => {
  const { page, errors } = await open();
  try {
    for (const style of ['translate: 50%', 'translate: 50%; scale: 2', 'translate: 50%; rotate: 90deg'])
      expect([style, await page.evaluate(s => caught(1, s), style)]).toEqual([style, [100, 0]]);
    // A box's `transform-box` (CSS Transforms 1 §5): content-box and fill-box are its content box; border-box,
    // stroke-box and view-box its border box. #box sizes its content (180×80, 10px padding); #sized its border box
    // (200×100, 10px and 20px padding, 5px border: a 150×70 content box).
    for (const [box, wants] of [['content-box', [[90, 40], [75, 35]]], ['fill-box', [[90, 40], [75, 35]]], ['border-box', [[100, 50], [100, 50]]],
      ['stroke-box', [[100, 50], [100, 50]]], ['view-box', [[100, 50], [100, 50]]]]) {
      const style = `translate: 50% 50%; transform-box: ${box}`;
      expect([style, await page.evaluate(s => [caught(1, s), caught(5, s)], style)]).toEqual([style, wants]);
    }
    // #inner is 200×100 inside an ancestor drawn at half size.
    expect(await page.evaluate(() => caught(2, 'translate: 50% 50%'))).toEqual([100, 50]);
    // An SVG element's box is its `transform-box`: the view box by default, else its bounding box (CSS Transforms 1 §4).
    expect(await page.evaluate(() => caught(4, 'translate: 50% 50%'))).toEqual([200, 100]);
    expect(await page.evaluate(() => caught(4, 'translate: 50% 50%; transform-box: fill-box'))).toEqual([20, 10]);
    expect(await page.evaluate(() => caught(4, 'translate: 50% 50%; transform-box: stroke-box'))).toEqual([22, 12]);
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
});

check('the glue\'s own spring from a px offset to a % rest is caught where it shows', async () => {
  const { page, errors } = await open();
  try {
    const shown = await page.evaluate(() => {
      // Keyframes as the engine lowers them: [x, y, x%, y%].
      motion.animate({ id: 1, property: 'translate', delay: 0, duration: 1000,
        values: [[-120, 0, 0, 0], [-60, 0, -50, 0], [0, 0, -100, 0]] });
      const [animation] = document.getElementById('box').getAnimations();
      animation.pause(); animation.currentTime = 500;
      return getComputedStyle(document.getElementById('box')).translate;
    });
    expect(shown).toMatch(/^calc\(/);
    expect(await page.evaluate(() => caught(1, ''))).toEqual([-160, 0]);
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
});

check('a swipe claims a row whose translate is calc() of px and %', async () => {
  const { page, errors } = await open();
  try {
    // A 200px row shown at -50% - 60px (x 140 to 340): a swipe right moves it back toward rest.
    await page.evaluate(() => { document.getElementById('row').style.translate = 'calc(-50% - 60px)'; calls.length = 0; });
    await page.mouse.move(200, 422);
    await page.mouse.down();
    await page.mouse.move(210, 422);
    await page.mouse.move(250, 422);
    const begin = await page.evaluate(() => calls.find(c => c.op === 'begin'));
    expect(begin && [begin.x, begin.y]).toEqual([-160, 0]);
    expect(await page.evaluate(() => calls.map(c => c.op))).not.toContain('cancel');
    await page.mouse.up();
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
});

// Presence's own transform (presence-glue.js `own`) reads the same computed translate.
check('presence measures a translate of calc() in its reference box', async () => {
  const { page, errors } = await open();
  try {
    const moved = await page.evaluate(async () => {
      const { own } = await import('./presence-glue.js');
      const el = document.getElementById('sized'), at = [];
      for (const style of ['translate: calc(50% + 10px) calc(-25% - 5px)', 'translate: 50% 50%; transform-box: content-box']) {
        el.style.cssText += style;
        const m = own(el, getComputedStyle(el));
        at.push([m.e, m.f].map(v => Math.round(v * 1000) / 1000));
        el.style.removeProperty('translate'); el.style.removeProperty('transform-box');
      }
      return at;
    });
    expect(moved).toEqual([[110, -30], [75, 35]]);
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
});

async function emittedViewportTranslate() {
  const build = Bun.spawn(
    ['cargo', 'test', '-p', 'exact-web-js', '--bin', 'exact-web-js', '--no-run', '--message-format=json-render-diagnostics'],
    { cwd: ROOT, stdout: 'pipe', stderr: 'pipe', timeout: 360_000 },
  );
  const [out, err, status] = await Promise.all([build.stdout.text(), build.stderr.text(), build.exited]);
  expect(status, err).toBe(0);
  const manifest = realpathSync(resolve(ROOT, 'host/web-js/Cargo.toml'));
  const artifact = out.trim().split('\n').filter(Boolean).map(line => JSON.parse(line)).find(row =>
    row.reason === 'compiler-artifact' && row.profile?.test && row.executable
    && realpathSync(row.manifest_path) === manifest);
  expect(artifact, 'Cargo should report the exact-web-js unit-test executable').toBeDefined();
  const run = spawnSync(
    artifact.executable,
    ['--exact', 'emit::rows::tests::retained_viewport_translate_emits_web_wasm_and_js_targets', '--nocapture'],
    { cwd: ROOT, encoding: 'utf8', timeout: 60_000 },
  );
  expect([run.status, run.stderr], run.stdout + run.stderr).toEqual([0, '']);
  const match = run.stdout.match(/(?:^|\s)VIEWPORT_TRANSLATE_EMISSION (\{[^\r\n]+\})/);
  expect(match, run.stdout).not.toBeNull();
  return JSON.parse(match[1]);
}

// Authored viewport translate emitted from the same retained kernel value on both web
// targets (wasm `css_text` and web-JS `parts_with` + `presence_decls`) matches the
// browser oracle across CSSTransition resizes and `index.html`'s production press rule.
check('authored viewport translate follows resizes and press composition in Chromium', async () => {
  const emitted = await emittedViewportTranslate();
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.setViewportSize({ width: 400, height: 200 });
    await page.goto(`http://127.0.0.1:${server.port}/viewport`);
    await page.waitForFunction(() => window.ready);

    // CSSTransition resize oracle vs wasm and JS emitters from the same retained 0 50vh value:
    // 100px at height 200, 200px halfway to 300px at height 600, and a replacement transition
    // starting from 200px when resized again to height 1000.
    const startY = await page.evaluate(emitted => {
      const root = document.getElementById('exact-root');
      const sheet = document.createElement('style');
      sheet.textContent = `#exact-root#exact-root{.c1{${emitted.js.transition.classCss}}.c2{${emitted.js.press.classCss}}}`;
      document.head.append(sheet);
      window.__make = (id, cls, css, pressable = false) => {
        const el = document.createElement('div');
        el.id = id;
        if (cls) el.className = cls;
        if (pressable) el.setAttribute('data-exact-on', 'press');
        if (css) el.style.cssText = css;
        root.append(el);
        return el;
      };
      window.__translateXY = el => {
        const raw = getComputedStyle(el).translate.trim();
        if (!raw || raw === 'none') return [0, 0];
        const parts = raw.split(/\s+/);
        return [parseFloat(parts[0]) || 0, parseFloat(parts[1] ?? '0') || 0];
      };
      const targets = {
        oracle: window.__make('tr-oracle', '', 'width:200px;height:100px;position:absolute;top:0px;left:0px;translate:0px 50vh;transition:translate 1s linear;'),
        wasm: window.__make('tr-wasm', '', emitted.wasm.transition),
        js: window.__make('tr-js', 'c1', emitted.js.transition.inlineStyle),
      };
      window.__translateTargets = targets;
      window.__firstTransitions = {};
      return Object.fromEntries(Object.entries(targets).map(([k, el]) => [k, window.__translateXY(el)[1]]));
    }, emitted);
    expect(startY).toEqual({ oracle: 100, wasm: 100, js: 100 });

    // Freeze Chromium's animation clock before resizing so the 1s transitions cannot advance
    // or finish on wall time before getAnimations() runs; seek each transition explicitly.
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Animation.enable');
    await cdp.send('Animation.setPlaybackRate', { playbackRate: 0 });
    await page.setViewportSize({ width: 400, height: 600 });
    const mid = await page.evaluate(() => Object.fromEntries(Object.entries(window.__translateTargets).map(([k, el]) => {
      void getComputedStyle(el).translate;
      const tr = el.getAnimations().find(a => a instanceof CSSTransition && a.transitionProperty === 'translate');
      if (!tr) return [k, null];
      tr.pause();
      tr.currentTime = 500;
      window.__firstTransitions[k] = tr;
      return [k, window.__translateXY(el)[1]];
    })));
    expect(mid).toEqual({ oracle: 200, wasm: 200, js: 200 });

    await page.setViewportSize({ width: 400, height: 1000 });
    const retargeted = await page.evaluate(() => Object.fromEntries(Object.entries(window.__translateTargets).map(([k, el]) => {
      void getComputedStyle(el).translate;
      const tr = el.getAnimations().find(a => a instanceof CSSTransition && a.transitionProperty === 'translate');
      if (!tr) return [k, null];
      tr.pause();
      tr.currentTime = 0;
      const atStart = window.__translateXY(el)[1];
      tr.currentTime = 1000;
      const atEnd = window.__translateXY(el)[1];
      return [k, { replaced: tr !== window.__firstTransitions[k], atStart, atEnd }];
    })));
    const wantRetarget = { replaced: true, atStart: 200, atEnd: 500 };
    expect(retargeted).toEqual({ oracle: wantRetarget, wasm: wantRetarget, js: wantRetarget });

    await cdp.send('Animation.setPlaybackRate', { playbackRate: 1 });
    await cdp.send('Animation.disable');
    await cdp.detach();

    // Press-composed authored viewport units through index.html's production press rule and input-glue.js.
    await page.setViewportSize({ width: 400, height: 200 });
    const composed = await page.evaluate(emitted => {
      const oracle = window.__make('press-oracle', '', 'width:200px;height:100px;position:absolute;top:0px;left:0px;translate:10% 50vh 20px;');
      const wasm = window.__make('press-wasm', '', emitted.wasm.press, true);
      const js = window.__make('press-js', 'c2', emitted.js.press.inlineStyle, true);
      window.__pressTargets = { oracle, wasm, js };
      const read = el => {
        const r = el.getBoundingClientRect();
        return {
          css: getComputedStyle(el).translate,
          xy: [Math.round(r.left * 1000) / 1000, Math.round(r.top * 1000) / 1000],
        };
      };
      window.__readPress = read;
      const unpressed = { oracle: read(oracle), wasm: read(wasm), js: read(js) };
      oracle.style.translate = 'calc(10% + 5vw) calc(50vh + 10dvh + 25%) 20px';
      exact.hold(wasm, 'active');
      const pressedWasm = read(wasm);
      exact.hold(js, 'active');
      const pressedJs = read(js);
      return { unpressed, pressed: { oracle: read(oracle), wasm: pressedWasm, js: pressedJs } };
    }, emitted);
    // 200x100 box in 400x200 viewport: 10% = 20px, 50vh = 100px; + 5vw = 20px, 10dvh + 25% = 20px + 25px = 45px.
    for (const target of ['oracle', 'wasm', 'js']) {
      expect([target, composed.unpressed[target].xy]).toEqual([target, [20, 100]]);
      expect(composed.unpressed[target].css).toMatch(/ 20px$/);
      expect([target, composed.pressed[target].xy]).toEqual([target, [40, 145]]);
      expect(composed.pressed[target].css).toMatch(/ 20px$/);
    }

    await page.setViewportSize({ width: 400, height: 600 });
    const afterResize = await page.evaluate(() => {
      const { oracle, wasm, js } = window.__pressTargets, read = window.__readPress;
      const pressedOracle = read(oracle);
      const pressedJs = read(js); // held across the resize
      exact.hold(wasm, 'active');
      const pressedWasm = read(wasm);
      exact.hold(null);
      oracle.style.translate = '10% 50vh 20px';
      return {
        pressed: { oracle: pressedOracle, wasm: pressedWasm, js: pressedJs },
        released: { oracle: read(oracle), wasm: read(wasm), js: read(js) },
      };
    });
    // At height 600: 50vh = 300px, 10dvh + 25% = 60px + 25px = 85px => y = 385px pressed, 300px released.
    for (const target of ['oracle', 'wasm', 'js']) {
      expect([target, afterResize.pressed[target].xy]).toEqual([target, [40, 385]]);
      expect(afterResize.pressed[target].css).toMatch(/ 20px$/);
      expect([target, afterResize.released[target].xy]).toEqual([target, [20, 300]]);
      expect(afterResize.released[target].css).toMatch(/ 20px$/);
    }

    // Every non-container viewport unit emitted by both targets resolves to the expected px at 400x200.
    await page.setViewportSize({ width: 400, height: 200 });
    const unitResults = await page.evaluate(units => {
      const el = window.__make('vp-unit', '', '');
      const read = css => { el.style.cssText = css; return window.__translateXY(el); };
      const out = units.map(({ unit, wasm, js }) => ({ unit, wasm: read(wasm), js: read(js) }));
      el.remove();
      return out;
    }, emitted.units);
    for (const { unit, wasm, js } of unitResults) {
      const want = /w$|max$/.test(unit) ? [50, -200] : [25, -100];
      expect([unit, wasm, js]).toEqual([unit, want, want]);
    }
    expect(errors).toEqual([]);
  } finally { await page.context().close(); }
}, 180_000);
