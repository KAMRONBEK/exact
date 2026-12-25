import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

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
      ['scroll', scroll], ['view', view], ['fields', fields], ['paint', paint]]) {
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
          } else if (name === 'batch') {
            await checkBatch(page);
          } else if (['fade','routed','rows','list','embed','retained'].includes(name)) {
            await checkFade(page, ['rows','list','retained'].includes(name));
          } else if (name === 'fields' || name === 'paint') {
            await checkCopy(page, name === 'fields');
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
}, 30000);
