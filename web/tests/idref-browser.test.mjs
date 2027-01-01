import {afterAll, beforeAll, expect, setDefaultTimeout, test} from 'bun:test';
import {existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {brotliCompressSync, constants} from 'node:zlib';
import {basename, join, resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady, webPublisher} from './support/browser.mjs';
import attributes from './fixtures/idref-attributes.json';

// Every test publishes an app, and one that times out leaves the shared page to the next.
setDefaultTimeout(60000);
const root = resolve(import.meta.dir, '../..');
const modes = ['release', 'development'];
const delays = new Map();
let temp, browser, server, send, publisher, publication = 0;

async function publish(mode, source, style, data, design, fragment, options) {
  const name = String(++publication);
  const app = join(temp, name);
  const out = join(temp, name+'-'+mode);
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    name:'ID references', app:{id:'idref.fixture', name:'ID references'}, userInterfaceStyle:style, data, ...options,
  }));
  writeFileSync(join(app, 'app.contract'), source);
  if (design) writeFileSync(join(app, 'app.forma'), design);
  const args = [publisher,'--static-web','build',app,'--out',out,'--json'];
  if (mode === 'development') args.push('--dev');
  if (fragment) args.push('--fragment', fragment);
  const run = Bun.spawn(args, {cwd:root, stdout:'pipe', stderr:'inherit'});
  const report = await new Response(run.stdout).json();
  return {report, code:await run.exited, out};
}

function accepted(product) {
  expect(product.code, JSON.stringify(product.report.findings)).toBe(0);
  return product.out;
}

beforeAll(async () => {
  temp = mkdtempSync(join(tmpdir(), 'exact-idref-'));
  publisher = webPublisher(process.env.EXACT_IDREF_PUBLISHER);
  server = Bun.serve({
    hostname:'127.0.0.1',
    port:0,
    async fetch(request) {
      const url = new URL(request.url);
      if (url.pathname === '/answer') return Response.json('Ready');
      // Route links use the publisher's canonical paths. Associate each direct
      // entry with its publication through the host, without rewriting HTML.
      const name = url.hostname.split('.')[0];
      const path = join(temp, name, url.pathname);
      const region = url.pathname.startsWith('/regions/');
      const hold = delays.get(name);
      if (url.pathname === '/' && hold?.activation) {
        const html = readFileSync(join(path, 'index.html'), 'utf8');
        const at = html.lastIndexOf('<script>');
        return new Response(new ReadableStream({
          async start(controller) {
            const encoder = new TextEncoder();
            controller.enqueue(encoder.encode(html.slice(0, at)));
            await hold.release.promise;
            controller.enqueue(encoder.encode(html.slice(at)));
            controller.close();
          },
        }), {headers:{'content-type':'text/html'}});
      }
      if (region && hold) {
        hold.requested.resolve();
        await hold.release.promise;
      }
      const file = region ? path : join(path, 'index.html');
      if (!existsSync(file)) return new Response(null, {status:404});
      const headers = {'cache-control':'no-store'};
      if (url.searchParams.has('cold')) headers['content-security-policy'] = "script-src 'none'";
      return new Response(Bun.file(file), {headers});
    },
  });
  browser = await cdpBrowser({args:['--host-resolver-rules=MAP *.localhost 127.0.0.1']});
  const {sessionId} = await browser.page('about:blank');
  send = (method, params = {}) => browser.cdp.send(method, params, sessionId);
}, 120000);

afterAll(async () => {
  await browser?.close();
  server?.stop();
  if (temp) rmSync(temp, {recursive:true, force:true});
});

async function evaluate(expression) {
  const value = await send('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
  if (value.exceptionDetails) throw Error(value.exceptionDetails.exception?.description ?? value.exceptionDetails.text);
  return value.result.value;
}

async function open(out, {path = '/', cold = false, ready = 'true', state = 'complete'} = {}) {
  const address = `http://${basename(out)}.localhost:${server.port}${path}${cold ? '?cold' : ''}`;
  await send('Page.navigate', {url:address});
  await fixtureReady({evaluate}, address,
    `location.href===${JSON.stringify(address)}&&document.readyState==='${state}'&&(${ready})`);
}

const query = id => `document.querySelector('[data-testid="${id}"]')`;
const click = id => evaluate(`${query(id)}.click(); true`);
const active = id => `typeof ${query(id)}?.onclick === 'function'`;
const sizes = bytes => [bytes.length, brotliCompressSync(bytes, {params:{
  [constants.BROTLI_PARAM_QUALITY]:11, [constants.BROTLI_PARAM_LGWIN]:22,
}}).length];

test('reused routed components bind their own keyed values and indices', async () => {
  const source = `routes nav:
  tab today "/":
    other "/other"
  tab diary "/diary"
component App:
  state flipped = false
  action flip:
    flipped = !flipped
  view:
    column:
      button "Flip" press=flip testId="flip"
      Chart(bars=(flipped ? [3, 2, 1] : [1, 2, 3]))
      Chart(bars=[4, 5, 6])

component Chart(bars: number[]):
  view:
    column:
      for v, i in bars key=i:
        column:
          text \`\${i}=\${v}\` testId="chart-row"
          for multiplier, j in [1, 2] key=j:
            text \`\${i}.\${j}=\${v * multiplier}\` testId="nested-row"
`;
  for (const mode of modes) {
    const out = accepted(await publish(mode, source));
    await open(out, {ready: `!!${query('flip')}`});
    const selector = `document.querySelectorAll('[data-testid="chart-row"]')`;
    const values = () => evaluate(`Array.from(${selector}, node => node.textContent)`);
    expect(await values()).toEqual(['0=1', '1=2', '2=3', '0=4', '1=5', '2=6']);
    await evaluate(`window.chartRows = Array.from(${selector}); true`);
    await click('flip');
    expect(await values()).toEqual(['0=3', '1=2', '2=1', '0=4', '1=5', '2=6']);
    expect(await evaluate(`Array.from(document.querySelectorAll('[data-testid="nested-row"]'), node => node.textContent)`)).toEqual([
      '0.0=3', '0.1=6', '1.0=2', '1.1=4', '2.0=1', '2.1=2',
      '0.0=4', '0.1=8', '1.0=5', '1.1=10', '2.0=6', '2.1=12',
    ]);
    expect(await evaluate(`Array.from(${selector}).every((node, index) => node === chartRows[index])`)).toBe(true);
  }
});

async function pressAt(point) {
  for (const type of ['mousePressed','mouseReleased']) {
    await send('Input.dispatchMouseEvent', {type, ...point, button:'left', clickCount:1});
  }
}

test('press uses the transformed padding edge even over a child', async () => {
  const out = accepted(await publish('release', `component App:
  state point = ""
  action pick(e: MouseEvent):
    point = \`\${e.offsetX},\${e.offsetY},\${e.detail}\`
  view:
    column:
      row width=320 height=240 overflow-x="scroll" testId="strip":
        box width=360 flex-shrink=0
        button testId="chart" press=pick width=200 height=100 box-sizing="border-box" border="6px solid red" scale=1.25 rotate="30deg" flex-shrink=0 aria-label="Chart":
          text "Chart" testId="bar"
        box width=200 flex-shrink=0
      text point testId="point"
`));
  await open(out);
  const position = await evaluate(`(() => {
    const strip = ${query('strip')}, chart = ${query('chart')}, child = ${query('bar')};
    strip.scrollLeft = 300;
    chart.style.marginTop = '60px';
    child.style.cssText = 'position:absolute;left:104px;top:24px;width:60px;height:40px';
    const r = child.getBoundingClientRect();
    const x = r.x+r.width/2, y = r.y+r.height/2;
    if (strip.scrollLeft !== 300 || document.elementFromPoint(x,y) !== child) throw Error('child missed');
    return {x,y};
  })()`);
  await pressAt(position);
  const read = () => evaluate(`${query('point')}.textContent.split(',').map(Number)`);
  const [x,y,count] = await read();
  expect(count).toBe(1);
  expect(Math.abs(x-134)).toBeLessThanOrEqual(1);
  expect(Math.abs(y-44)).toBeLessThanOrEqual(1);
  await evaluate(`${query('chart')}.focus()`);
  for (const type of ['keyDown','keyUp']) {
    await send('Input.dispatchKeyEvent', {type, key:'Enter', code:'Enter', windowsVirtualKeyCode:13, text:type==='keyDown'?'\r':''});
  }
  expect(await read()).toEqual([0,0,0]);
});

for (const held of [true, false]) {
  test(`a press before activation uses the ${held ? 'held' : 'event'} point`, async () => {
    const source = readFileSync(join(import.meta.dir, 'adoption/request.contract'), 'utf8')
      .replaceAll(' render=request', '').replace('action revise:', 'action revise(e: MouseEvent):')
      .replace('pressed = "b"', 'pressed = e.offsetX > 0 && e.offsetY > 0 ? "inside" : "outside"');
    const out = accepted(await publish('release', source));
    const release = Promise.withResolvers();
    delays.set(basename(out), {activation:true, release});
    try {
      await open(out, {state:'loading', ready:`!!${query('revise')}`});
      const point = await evaluate(`(() => {
        const {x,y,width,height} = ${query('revise')}.getBoundingClientRect();
        return {x:x+width/2,y:y+height/2};
      })()`);
      // Exercise a replay with no saved point after the browser clears currentTarget.
      if (!held) await evaluate(`${query('revise')}.removeAttribute('data-exact-point')`);
      await pressAt(point);
      if (held) await evaluate(`${query('revise')}.style.translate = '200px 0'`);
      expect(await evaluate(`${query('presses')}.textContent`)).toBe('0');
    } finally {
      delays.delete(basename(out));
      release.resolve();
    }
    await fixtureReady({evaluate}, 'activation', "document.readyState==='complete'");
    expect(await evaluate(`${query('pressed')}.textContent`)).toBe('inside');
  });
}

for (const held of [false, true]) {
  test(`a ${held ? 'held' : 'live'} press keeps the handler point while its route loads`, async () => {
    const source = readFileSync(join(import.meta.dir, 'fixtures/turn-blur.contract'), 'utf8')
      .split('      for t in nav.tabs')[0]
      .replace('action pushDetail:', 'action pushDetail(e: MouseEvent):\n    blurred = e.offsetX')
      .replace('button press=pushDetail', 'button press=pushDetail width=210 height=60')
      .replace('text "Detail"', 'text "Detail" role="status" testId="child"')
      + '      if top(nav).name == "detail":\n'
      + Array.from({length:64}, (_, i) => `        text \`Item ${i} \${blurred}\` testId="item-${i}"\n`).join('');
    const out = accepted(await publish('release', source));
    const requested = Promise.withResolvers(), release = Promise.withResolvers();
    if (held) delays.set(basename(out), {requested, release});
    try {
      await open(out, {ready:held ? 'true' : active('push')});
      if (!held) delays.set(basename(out), {requested, release});
      const point = await evaluate(`(() => {
        const b = ${query('push')}, child = ${query('child')};
        b.style.position = 'relative';
        child.style.cssText = 'position:absolute;left:70px;top:5px;width:60px;height:40px';
        const {x,y} = child.getBoundingClientRect();
        if (document.elementFromPoint(x+30,y+20) !== child) throw Error('missed label');
        return {x:x+30,y:y+20};
      })()`);
      await pressAt(point);
      await requested.promise;
      await evaluate(`${query('push')}.style.translate = '200px 0'`);
    } finally {
      delays.delete(basename(out));
      release.resolve();
    }
    await fixtureReady({evaluate}, 'detail module', "window.__exactLoaded?.has('detail')");
    expect(await evaluate(`[${query('route')}.textContent, ${query('blurred')}.textContent]`)).toEqual(['/detail','100']);
  }, 30000);
}

const clickRecord = '`${e.detail} trusted=${e.isTrusted} positiveOffsets=${e.offsetX > 0 && e.offsetY > 0}`';

async function firstPressPage(target, {shared = false, record, svg = false, nested = false} = {}) {
  // Four routes with the same large view share a deferred script. A menu needs
  // the inline keyboard helper. The other pages fetch their script on demand.
  const each = line => Array.from({length:shared ? 140 : 70}, (_, i) => line(i)).join('\n');
  const command = target === 'dialog' ? 'commandfor="box" command="show-modal"' : 'popovertarget="box"';
  const box = target === 'dialog' ? 'dialog id="box" aria-label="Sort"'
    : 'column id="box" popover="auto"' + (target === 'menu' ? ' role="menu"' : '');
  const star = 'svg role="button" aria-label="Star" width=44 height=44 testId="star"';
  // Only the mark of a pressed widget lets the page hold a press on a link role.
  const drawing = svg === 'nested' ? `column role="button" aria-label="Card" press=hear:
        ${star}:
          circle cx=22 cy=22 r=20` : `${star.replace('button', 'link')} press=hear:
        circle cx=22 cy=22 r=20`;
  const card = `column role="button" aria-label="Card" press=hear padding=40 testId="card":
        ${nested === 'button' ? 'button "Day" press=hear border="3px solid red"' : 'text "Day"'} width=100 height=48 testId="day"`;
  const controls = `      ${nested ? card : svg ? drawing : ''}
      button "Sort" ${command} press=hear testId="open"
      ${box}:
        button "Name"
        button "Date"
      text \`\${heard}\` testId="heard"
${record ? '      text detail testId="detail"' : ''}
${each(i => `      button "Add" press=add${i}\n      text \`Item ${i}: \${n${i}}\``)}`;
  return accepted(await publish('release', `routes nav:
  home "/" render=build
  about "/about" render=build
${shared ? '  next "/next" render=build\n  last "/last" render=build' : ''}
component App:
  state heard = 0
${each(i => `  state n${i} = ${i}`)}
${record ? `  state detail = ""
  action hear(e: MouseEvent):
    detail = ${record}` : '  action hear:'}
    heard = heard + 1
  action follow(url: string):
    nav = go(nav, url)
${each(i => `  action add${i}:\n    n${i} = n${i} + 1`)}
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${shared ? controls : `      if top(nav).name == "home":
${controls.replace(/^/gm, '  ')}
      if top(nav).name == "about":
${each(i => `        text "Line ${i} of this page"`)}`}
`));
}

const opened = target => `document.getElementById('box').matches('${target === 'dialog' ? ':modal' : ':popover-open'}')`;
const heard = `${query('heard')}.textContent`;

for (const target of ['popover', 'dialog', 'menu']) {
  test(`the first press opens the ${target} and runs the action once`, async () => {
    await open(await firstPressPage(target));
    expect(await evaluate(active('open')), 'the page has not started').toBe(false);
    const synchronous = await evaluate(`${query('open')}.click(); ${active('open')}`);
    expect(synchronous).toBe(target === 'menu');
    await fixtureReady({evaluate}, target, active('open'));
    expect(await evaluate(heard)).toBe('1');
    expect(await evaluate(opened(target))).toBe(true);
  }, 30000);
}

for (const shared of [false, true]) {
  const script = shared ? 'shared script' : 'script fetched on demand';
  for (const svg of [false, 'direct', 'nested']) {
    const input = svg ? `a ${svg} SVG press and the next button press` : 'a button press with its click count';
    test(`the ${script} replays ${input}`, async () => {
      const target = svg ? 'popover' : 'dialog';
      const out = await firstPressPage(target, {shared, svg, record:!svg && clickRecord});
      const requested = Promise.withResolvers(), release = Promise.withResolvers();
      delays.set(basename(out), {requested, release});
      try {
        await open(out, {state:shared ? 'interactive' : 'complete'});
        expect(await evaluate(`!!document.querySelector('script[defer][src^="/regions/"]')`)).toBe(shared);
        const point = await evaluate(`(() => {
          const b = ${query(svg ? 'star' : 'open')}.getBoundingClientRect();
          return {x:b.x+b.width/2, y:b.y+b.height/2, button:'left', clickCount:1};
        })()`);
        await send('Input.dispatchMouseEvent', {type:'mousePressed', ...point});
        await requested.promise;
        await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...point});
        if (svg) await click('open');
        else await evaluate(`${query('open')}.style.translate = '1000px 0'`);
        expect(await evaluate(`[${heard}, ${opened(target)}, ${active('open')}]`)).toEqual(['0',false,false]);
      } finally {
        delays.delete(basename(out));
        release.resolve();
      }
      await fixtureReady({evaluate}, script, active('open'));
      expect(await evaluate(heard)).toBe(svg ? '2' : '1');
      expect(await evaluate(opened(target))).toBe(true);
      if (!svg) expect(await evaluate(`${query('detail')}.textContent`)).toBe('1 trusted=true positiveOffsets=true');
    }, 30000);
  }
}

for (const nested of ['text', 'button']) {
  test(`a held press on nested ${nested} uses the nearest handler`, async () => {
    const out = await firstPressPage('popover', {record:'round(e.offsetX).toString()', nested});
    const requested = Promise.withResolvers(), release = Promise.withResolvers();
    delays.set(basename(out), {requested, release});
    try {
      await open(out);
      const point = await evaluate(`(() => {
        const {x,y} = ${query('day')}.getBoundingClientRect();
        return {x:x+16,y:y+20};
      })()`);
      await pressAt(point);
      await requested.promise;
      await evaluate(`${query('card')}.style.translate = '200px 0'`);
    } finally {
      delays.delete(basename(out));
      release.resolve();
    }
    await fixtureReady({evaluate}, 'card activation', active('card'));
    expect(await evaluate(heard)).toBe('1');
    expect(await evaluate(`${query('detail')}.textContent`)).toBe(nested === 'button' ? '13' : '56');
  }, 30000);
}

test('a held tap is still a tap when the page replays it', async () => {
  const out = await firstPressPage('popover', {record:'e.pointerType', nested:'text'});
  const requested = Promise.withResolvers(), release = Promise.withResolvers();
  delays.set(basename(out), {requested, release});
  try {
    await open(out);
    const point = await evaluate(`(() => {
      const {x,y} = ${query('day')}.getBoundingClientRect();
      return {x:x+16,y:y+20};
    })()`);
    await send('Input.dispatchTouchEvent', {type:'touchStart', touchPoints:[point]});
    await send('Input.dispatchTouchEvent', {type:'touchEnd', touchPoints:[]});
    await requested.promise;
    expect(await evaluate(heard)).toBe('0');
  } finally {
    delays.delete(basename(out));
    release.resolve();
  }
  await fixtureReady({evaluate}, 'card activation', active('card'));
  expect(await evaluate(heard)).toBe('1');
  expect(await evaluate(`${query('detail')}.textContent`)).toBe('touch');
}, 30000);

test('inline startup keeps the point and cancels unavailable buttons', async () => {
  const out = await firstPressPage('menu', {record:clickRecord});
  const move = "button.style.translate = '200px 0'";
  for (const change of [move, 'button.remove()', 'button.disabled=true', 'button.parentElement.inert=true']) {
    await open(out, {ready:`!!${query('open')} && !${query('open')}.onclick`});
    // Change the button as startup retires the early click recorder.
    const result = await evaluate(`(() => {
      const button = ${query('open')};
      let click, reached = false;
      document.addEventListener('click', e => click = e, {capture:true,once:true});
      button.addEventListener('click', () => reached = true);
      Object.defineProperty(document.body, 'onclick', {configurable:true, set(fn) {
        delete this.onclick;
        this.onclick = fn;
        ${change};
      }});
      if (${change === move}) {
        const {x,y} = button.getBoundingClientRect();
        button.dispatchEvent(new MouseEvent('click', {bubbles:true, detail:1, clientX:x+12, clientY:y+12}));
        return ${query('detail')}.textContent;
      }
      button.click();
      return [click.defaultPrevented, reached, ${heard}, ${opened('menu')}];
    })()`);
    expect(result, change).toEqual(change === move ? '1 trusted=false positiveOffsets=true' : [true,false,'0',false]);
  }
}, 30000);

const panes = ['one', 'two', 'three', 'four'];
function paneApp({route = true, alert = true, prefixes = panes, reference = '\`${prefix}-confirmation\`'} = {}) {
  const view = prefixes.map(name => `      Pane(prefix=("" + "${name}"))`).join('\n');
  return `${route ? `routes nav:
  tab home "/"
  tab other "/other"
` : ''}component App:
${route ? `  action pick(tab: string):
    nav = select(nav, tab)
` : ''}  view:
    main:
${route ? `      button "Other" press=pick("other") testId="other"
      text nav.tab testId="route"
` : ''}${view}
component Pane:
  props:
    prefix: string
  state draft = ""
  state divisor = 0
  action write(value: string):
    draft = value
  action reveal:
    showModal(\`${'${prefix}'}-confirmation\`)
  action refuse:
    showModal(\`${'${prefix}'}-confirmation\`)
    draft = "refused"
    divisor = 1 / divisor
  action clear:
    draft = ""
  view:
    column:
      input value=draft input=write aria-label=prefix testId=\`${'${prefix}'}-draft\`
      text draft testId=\`${'${prefix}'}-echo\`
      button "Open" press=reveal testId=\`${'${prefix}'}-open\`
      button "Refuse" press=refuse testId=\`${'${prefix}'}-refuse\`
      dialog role="${alert ? 'alertdialog' : 'dialog'}"${alert ? '' : ' aria-label="Clear draft?"'} id=\`${'${prefix}'}-confirmation\` testId=\`${'${prefix}'}-dialog\`:
        text "Clear draft?" id=\`${'${prefix}'}-title\` testId=\`${'${prefix}'}-title\`
        button "Keep draft" command="close" commandfor=${reference} testId=\`${'${prefix}'}-keep\`
        button "Clear" press=clear command="close" commandfor=${reference} testId=\`${'${prefix}'}-clear\`
`;
}

async function relations() {
  return evaluate(`[...document.querySelectorAll('dialog')].map(dialog => [
    dialog.id, ...[...dialog.querySelectorAll('button')].map(e => e.getAttribute('commandfor')),
  ])`);
}

async function edit(id, text) {
  await evaluate(`${query(id)}.focus(); true`);
  await send('Input.insertText', {text});
}

test('each routed pane opens and closes its own dialog and clears its own draft', async () => {
  const expected = panes.map(name => Array(3).fill(name+'-confirmation'));
  for (const mode of modes) {
    const out = accepted(await publish(mode, paneApp({alert:false})));
    await open(out, {cold:true, path:'/other'});
    expect(await relations()).toEqual(expected);
    await open(out, {ready: `!!${query('other')}`});
    await click('other');
    await fixtureReady({evaluate}, 'other route',
      `location.pathname==='/other'&&${query('route')}?.textContent==='other'`);
    expect(await relations()).toEqual(expected);
    for (const name of panes) await edit(name+'-draft', name);
    const drafts = () => evaluate(`[...document.querySelectorAll('input')].map(e=>e.value)`);
    const dialogs = () => evaluate(`[...document.querySelectorAll('dialog[open]')].map(e=>e.id)`);
    expect(await drafts()).toEqual(panes);
    for (const [index, name] of panes.entries()) {
      await click(name+'-refuse');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i < index ? '' : pane));
      await click(name+'-open');
      expect(await dialogs()).toEqual([name+'-confirmation']);
      await click(name+'-keep');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i < index ? '' : pane));
      await click(name+'-open');
      await click(name+'-clear');
      expect(await dialogs()).toEqual([]);
      expect(await drafts()).toEqual(panes.map((pane, i) => i <= index ? '' : pane));
    }
  }
}, 90000);

const alerts = `component App:
  view:
    column:
      button "Open one" command="show-modal" commandfor="one-dialog" testId="one-open"
      button "Open two" command="show-modal" commandfor="two-dialog" testId="two-open"
      Alert(target="one-dialog", prefix=("" + "one"))
      Alert(target="two-dialog", prefix=("" + "two"))
component Alert:
  props:
    target: string
    prefix: string
  view:
    dialog id=target role="alertdialog":
      text "Clear draft?" id=\`${'${prefix}'}-title\` testId=\`${'${prefix}'}-title\`
      button "Keep draft" command="close" commandfor=target testId=\`${'${prefix}'}-keep\`
`;

test('both alert dialogs take their accessible name from their own constant title', async () => {
  for (const mode of modes) {
    const out = accepted(await publish(mode, alerts));
    const titles = () => evaluate(`[...document.querySelectorAll('dialog')].map(e=>[
      e.getAttribute('aria-labelledby'), e.querySelector('[data-testid$=-title]').id,
    ])`);
    const expected = [['one-title', 'one-title'], ['two-title', 'two-title']];
    await open(out, {cold:true});
    expect(await titles()).toEqual(expected);
    await open(out);
    expect(await titles()).toEqual(expected);
    for (const name of panes.slice(0,2)) {
      await click(name+'-open');
      const {nodes} = await send('Accessibility.getFullAXTree');
      const announced = nodes.filter(node => !node.ignored && node.role?.value === 'alertdialog')
        .map(node => [node.name?.value, node.name?.sources?.find(source => source.attribute === 'aria-labelledby')
          ?.attributeValue?.relatedNodes?.map(related => related.idref)]);
      expect(announced).toEqual([['Clear draft?', [name+'-title']]]);
      await click(name+'-keep');
    }
  }
}, 90000);

function referenceApp(attribute, {row = false, live = false, count = 8, target = true, marker = true, retained = 0, changesId = false} = {}) {
  const name = row ? 'row.key' : '"one"';
  const targetMarker = marker ? ` testId=\`target-${'${'+name+'}'}\`` : '';
  const targetTag = ['commandfor', 'popovertarget'].includes(attribute)
    ? 'column popover="manual" width=20 height=20 background-color="Canvas"' : 'text "Label" role="option"';
  const ref = `button "Reference" ${attribute}="target" testId=\`ref-${'${'+name+'}'}\``;
  const elements = [ref, ...(target ? [`${targetTag} id="target"${targetMarker}`] : [])];
  const content = row
    ? [`for row in [${Array.from({length:count}, (_, i) => `Item(key=${i})`).join(', ')}] key=row.key:`,
       '  column:', ...elements.map(line => '    '+line)]
    : [...elements, ...Array.from({length:retained}, (_,i) => `text "Held" testId="held-${i}"`)];
  return `${row ? 'type Item = { key: number }\n' : ''}component App:
${live ? `  state tick = 0
  state divisor = 0
  action advance:
    tick = tick + 1
  action quiet:
    setScheme("system")
    tick = tick
  action refuse:
    tick = tick + 1
    divisor = 1 / divisor
` : ''}  view:
    column:
${live ? `      button "Advance" press=advance testId="advance"
      button "Quiet" press=quiet testId="quiet"
      button "Refuse" press=refuse testId="refuse"
      text tick.toString() testId="tick"${changesId ? ' id=(tick == 0 ? "old" : "new")' : ''}
` : ''}      text "function each(" testId="authored-marker"
${content.map(line => '      '+line).join('\n')}
`;
}

async function reading(attribute, property) {
  return evaluate(`(() => {
    const ref = [...document.querySelectorAll('[data-testid^=ref-]')];
    return ref.map(e => {
      const target = document.getElementById(e.getAttribute(${JSON.stringify(attribute)}));
      const reflected = e[${JSON.stringify(property)}];
      const native = Array.isArray(reflected) ? (reflected[0] ?? null) : (reflected ?? null);
      return [e.dataset.testid, !!target, target?.dataset.testid ?? null, !!native, native?.dataset.testid ?? null];
    });
  })()`);
}

async function referenceWrites() {
  return evaluate(`(() => {
    const observer = new MutationObserver(()=>{});
    observer.observe(document.body,{subtree:true,attributes:true,attributeFilter:['aria-controls','id']});
    const started = performance.now();
    const writes = ['quiet','advance','refuse'].map(name=>{
      document.querySelector('[data-testid='+name+']').click();
      return observer.takeRecords().length;
    });
    observer.disconnect();
    return {writes, ms:performance.now()-started, tick:document.querySelector('[data-testid=tick]').textContent};
  })()`);
}

function unchangedReferences(result) {
  expect(result.writes).toEqual([0,0,0]);
}

test('native references retain row locality through accepted and refused turns', async () => {
  let admitted = 0;
  for (const mode of modes) {
    for (const [attribute,, property] of attributes) {
      const out = accepted(await publish(mode, referenceApp(attribute, {row:true, live:true, count:2})));
      const expected = ['0','1'].map(i => ['ref-'+i, true, 'target-'+i, true, 'target-'+i]);
      await open(out, {cold:true});
      expect(await reading(attribute, property)).toEqual(expected);
      await open(out, {ready:active('advance')});
      await click('advance');
      expect(await evaluate(`${query('authored-marker')}.textContent`)).toBe('function each(');
      expect(await reading(attribute, property)).toEqual(expected);
      admitted++;
    }
    for (const row of [false, true]) {
      for (const count of [8,64]) {
        const out = accepted(await publish(mode, referenceApp('aria-controls', {row, live:true, count, retained:row ? 0 : count})));
        await open(out, {ready:active('advance')});
        const before = await reading('aria-controls', 'ariaControlsElements');
        expect(before).toHaveLength(row ? count : 1);
        expect(before.every(([,found,target,native,reflected])=>found && native && target===reflected)).toBe(true);
        expect(await evaluate(`document.querySelectorAll('[data-testid^=held-]').length`)).toBe(row ? 0 : count);
        const result = await referenceWrites();
        unchangedReferences(result);
        expect(result.tick).toBe('1');
        expect(await reading('aria-controls', 'ariaControlsElements')).toEqual(before);
        console.log(mode, row ? 'keyed' : 'unconditional', count, result);
      }
    }
    const seed = accepted(await publish(mode, referenceApp('aria-controls', {live:true, changesId:true})));
    await open(seed, {ready:active('advance')});
    const extra = await referenceWrites();
    expect(extra.writes).toEqual([0,1,0]);
    expect(() => unchangedReferences(extra)).toThrow();
  }
  expect(admitted).toBe(12);
}, 120000);

const formFields = (id, fields) => `component App:
  state draft = ""
  state typed = ""
  state saved = "none"
  state shown = true
  state chosen = "nextElementSibling"
  action keep(value: string):
    draft = value
  action type(value: string):
    typed = value
  action save:
    saved = draft
  action more:
    if saved != "all":
      saved = typed
  action flip:
    shown = !shown
  action enter:
    focus("${id}")
  action leave:
    blur("${id}")
  view:
    column:
${fields}
      if shown:
        text "Shown"
      button "Save" press=save testId="save"
      button "Flip" press=flip testId="flip"
      button "Enter" press=enter testId="enter" aria-controls="${id}"
      button "Leave" press=leave testId="leave"
      text saved testId="saved"

component Field(id: string, value: string, set: action(value: string), save: action):
  view:
    column:
      input id=id aria-label="Field" value=value input=set submit=save
`;

test('a field may have the name of any property that the scripts use on its form', async () => {
  const field = 'aria-label="Field" value=typed input=type submit=more';
  const source = formFields('children', `      input id="children" testId="children" aria-label="Children" value=draft input=keep submit=save
      if shown:
        input id="remove" ${field}
      input id=(shown ? "matches" : "dataset") ${field}
      input id=chosen ${field}
      Field(id="querySelector", value=typed, set=type, save=more)
      Field(id="title", value=typed, set=type, save=more)`);
  for (const mode of modes) {
    await open(accepted(await publish(mode, source)));
    const ids = () => evaluate(`Array.from(document.querySelectorAll('input'), node => node.id)`);
    const kept = ['nextElementSibling@field', 'querySelector@field', 'title'];
    expect(await ids()).toEqual(['children@field', 'remove@field', 'matches@field', ...kept]);
    await fixtureReady({evaluate}, 'fields named after properties', active('flip'));
    await evaluate(`window.fields = Array.from(document.querySelectorAll('input')); true`);
    expect(await evaluate(`${query('enter')}.getAttribute('aria-controls')`)).toBe('children@field');
    await click('enter');
    expect(await evaluate(`document.activeElement === ${query('children')}`)).toBe(true);
    await send('Input.insertText', {text:'two'});
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', {type, key:'Enter', code:'Enter', windowsVirtualKeyCode:13, ...(type === 'keyDown' && {text:'\r'})});
    }
    expect(await evaluate(`${query('saved')}.textContent`)).toBe('two');
    await click('leave');
    expect(await evaluate('document.activeElement === document.body')).toBe(true);
    await click('flip');
    expect(await ids()).toEqual(['children@field', 'dataset@field', ...kept]);
    await click('flip');
    expect(await ids()).toEqual(['children@field', 'remove@field', 'matches@field', ...kept]);
    expect(await evaluate(`Array.from(document.querySelectorAll('input')).every((node, index) => index === 1 || node === fields[index])`)).toBe(true);
    expect(await evaluate(`document.querySelectorAll('form').length`)).toBe(6);
  }
}, 30000);

test('the app gets the authored id of a field that has another id in the page', async () => {
  const field = 'testId="item" aria-label="Field" value=draft input=keep submit=keep("")';
  const source = `component App:
  state draft = ""
  state heard = ""
  state found = ""
  action keep(value: string):
    draft = value
  action entered(e: FocusEvent):
    heard = \`${'$'}{e.target},${'$'}{e.relatedTarget ?? "-"}\`
  action find:
    found = querySelectorAll("[data-testid~=\\"item\\"]").join(",")
  action style:
    focus("style")
  action mail:
    focus("ship-style@field")
  action leave:
    blur("ship-style@field")
  view:
    column focusin=entered:
      input id="style" ${field}
      input id="ship-style@field" ${field}
      button "Find" press=find testId="find"
      button "Style" press=style testId="to-style"
      button "Mail" press=mail testId="to-mail"
      button "Leave" press=leave testId="leave"
      text found testId="found"
      text heard testId="heard"
`;
  for (const mode of modes) {
    await open(accepted(await publish(mode, source)), {ready:active('find')});
    expect(await evaluate(`Array.from(document.querySelectorAll('input'), node => node.id)`)).toEqual(['style@field', 'ship-style@field']);
    await click('find');
    expect(await evaluate(`${query('found')}.textContent`)).toBe('style,ship-style@field');
    await click('to-style');
    await click('to-mail');
    expect(await evaluate('document.activeElement.id')).toBe('ship-style@field');
    expect(await evaluate(heard)).toBe('ship-style@field,style');
    await click('to-style');
    expect(await evaluate('document.activeElement.id')).toBe('style@field');
    expect(await evaluate(heard)).toBe('style,ship-style@field');
    await click('to-mail');
    await click('leave');
    expect(await evaluate('document.activeElement === document.body')).toBe(true);
  }
}, 30000);

test('a single row gets public field ids that hide no property of the form', async () => {
  const field = 'aria-label="Field" value=draft input=keep submit=less';
  const source = `component App:
  state draft = ""
  state rows = [1, 2]
  action keep(value: string):
    draft = value
  action less:
    rows = [1]
  action enter:
    focus("style")
  action leave:
    blur("style")
  view:
    column:
      for row in rows key=row:
        input id="style" ${field}
        input id="title" ${field}
      button "Less" press=less testId="less"
      button "Enter" press=enter testId="enter" aria-controls="style"
      button "Leave" press=leave testId="leave"
`;
  for (const mode of modes) {
    const page = await publish(mode, source, undefined, undefined, undefined, undefined, {web_mounted_references:true});
    await open(accepted(page), {ready:active('less')});
    await click('less');
    expect(await evaluate(`Array.from(document.querySelectorAll('input'), node => node.id)`)).toEqual(['style@field', 'title']);
    expect(await evaluate(`${query('enter')}.getAttribute('aria-controls')`)).toBe('style@field');
    await click('enter');
    expect(await evaluate('document.activeElement.id')).toBe('style@field');
    await click('leave');
    expect(await evaluate('document.activeElement === document.body')).toBe(true);
  }
}, 30000);

test('the publisher renames a field for every property that the scripts read on a form', async () => {
  const source = formFields('first', `      input id="first" aria-label="First" value=draft input=keep submit=save
      if shown:
        input testId="other" aria-label="Other" value=typed input=type submit=more opacity=(typed == "" ? 0.5 : 1)
      for name in (shown ? ["a", "b"] : ["b"]) key=name:
        input aria-label=name value=typed input=type submit=more`);
  await send('Page.enable');
  const {identifier} = await send('Page.addScriptToEvaluateOnNewDocument', {source:`{
    const names = window.formNames = new Set(), text = Object.prototype.toString;
    const note = (node, name) => { if (text.call(node) === '[object HTMLFormElement]') names.add(name); };
    for (let type = HTMLFormElement.prototype; type !== Object.prototype; type = Object.getPrototypeOf(type)) {
      for (const [name, own] of Object.entries(Object.getOwnPropertyDescriptors(type))) {
        if (name === 'constructor' || !own.configurable) continue;
        const read = own.get ?? function() { return own.value; };
        const write = own.set ?? function(value) { Object.defineProperty(this, name, {...own, value}); };
        Object.defineProperty(type, name, {configurable:true, enumerable:own.enumerable,
          get() { note(this, name); return read.call(this); },
          set(value) { note(this, name); write.call(this, value); }});
      }
    }
  }`});
  const names = new Set();
  try {
    for (const mode of modes) {
      await open(accepted(await publish(mode, source)), {ready:active('flip')});
      for (const id of ['enter', 'leave', 'flip', 'save', 'flip']) await click(id);
      await evaluate(`document.querySelector('form').requestSubmit(); true`);
      for (const name of await evaluate('Array.from(formNames)')) names.add(name);
    }
  } finally {
    await send('Page.removeScriptToEvaluateOnNewDocument', {identifier});
  }
  names.delete('requestSubmit');
  expect([...names]).toEqual(expect.arrayContaining(['children', 'dataset', 'firstElementChild', 'nextElementSibling', 'remove']));
  const fields = [...names].map(name => `      input id="${name}" aria-label="Field" value=typed input=type submit=more`);
  const out = accepted(await publish('release', formFields('children', fields.join('\n'))));
  await open(out, {cold:true});
  expect(await evaluate(`Array.from(document.querySelectorAll('input'), node => node.id)`)).toEqual([...names].map(name => name + '@field'));
}, 60000);

test('aria-actions names the buttons that are mounted', async () => {
  const source = `component App:
  state step = 0
  action next:
    step = step + 1
  action play:
    step = 0
  view:
    column:
      text "Sentence" aria-actions="listen share" aria-describedby="note" testId="sentence"
      text "Read by a person" id="note"
      if step != 1:
        button "Listen" id="listen" press=play
      if step < 2:
        button "Share" id="share" press=play
      button "Next" press=next testId="next"
`;
  const named = () => evaluate(`(() => {
    const node = ${query('sentence')};
    const names = node.getAttribute('aria-actions');
    return [names, node.getAttribute('aria-describedby'),
      (names ?? '').split(' ').filter(id => !document.getElementById(id)).join()];
  })()`);
  const fixed = source.replace(/if step.*/g, 'column:');
  for (const mode of modes) {
    await open(accepted(await publish(mode, fixed)), {cold:true});
    expect(await named(), mode).toEqual(['listen share', 'note', '']);
    const out = accepted(await publish(mode, source, undefined, undefined, undefined, undefined,
      {web_mounted_references:true}));
    await open(out, {ready:active('next')});
    for (const names of ['listen share', 'share', 'listen', 'listen']) {
      expect(await named(), mode).toEqual([names, 'note', '']);
      await click('next');
    }
  }
});

test('aria-details leads to a list that a reader can reach', async () => {
  const source = `component App:
  state seen = 12
  action forget:
    seen = 0
  view:
    column:
      column role="group" a11y-merge=true aria-details="history" testId="card":
        text "Cat" speak-as="spell-out"
        if seen > 0:
          dl id="history" testId="history":
            dt:
              text "Seen"
            dd:
              text \`\${seen} times\`
      button "Forget" press=forget testId="forget"
`;
  const card = () => evaluate(`(() => {
    const node = ${query('card')}, list = ${query('history')};
    return [node.getAttribute('aria-details'), node.getAttribute('aria-label'),
      list && !list.closest('[aria-hidden]') && !list.querySelector('[aria-hidden]')];
  })()`);
  for (const mode of modes) {
    const out = accepted(await publish(mode, source, undefined, undefined, undefined, undefined,
      {web_mounted_references:true}));
    expect(readFileSync(join(out,'index.html'),'utf8')).toContain('{speak-as:spell-out}');
    await open(out, {ready:active('forget')});
    expect(await card(), mode).toEqual(['history', 'Cat', true]);
    await click('forget');
    expect(await card(), mode).toEqual([null, 'Cat', null]);
  }
});

test('a field named nodeType cannot hide references in an inserted form', async () => {
  const source = referenceApp('aria-controls', {live:true});
  const out = accepted(await publish('release', source, undefined, undefined, undefined, undefined, {web_mounted_references:true}));
  await open(out, {ready:active('advance')});
  expect(await evaluate(`(async () => {
    const form = document.createElement('form');
    form.innerHTML = '<input name="nodeType"><span id="inside"></span>' +
      '<button data-exact-ref-aria-controls="target"></button>' +
      '<button data-exact-ref-aria-controls="inside"></button>';
    document.getElementById('target').after(form);
    await new Promise(requestAnimationFrame);
    return [...form.querySelectorAll('button')].map(b => b.ariaControlsElements?.[0]?.id);
  })()`)).toEqual(['target', 'inside']);
});

test('the reference observer distinguishes a missing target from an unmarked target', async () => {
  for (const mode of modes) {
    const unmarked = accepted(await publish(mode, referenceApp('aria-controls', {marker:false})));
    const missing = accepted(await publish(mode, referenceApp('aria-controls', {marker:false})));
    const path = join(missing,'index.html');
    const html = readFileSync(path,'utf8');
    const anchor = ' id="target"';
    expect(html.split(anchor)).toHaveLength(2);
    writeFileSync(path, html.replace(anchor, ' id="other"'));

    await open(unmarked, {cold:true});
    const present = await reading('aria-controls', 'ariaControlsElements');
    expect(present).toEqual([['ref-one', true, null, true, null]]);
    await open(missing, {cold:true});
    const absent = await reading('aria-controls', 'ariaControlsElements');
    expect(absent).toEqual([['ref-one', false, null, false, null]]);
    expect(() => expect(absent).toEqual(present)).toThrow();
  }
}, 90000);

function inkApp(live, destructive) {
  return `component App:
${live ? `  state tick = 0
  action advance:
    tick = tick + 1
` : ''}  view:
    column:
      button "Clear"${destructive ? ' destructive=true' : ''} testId="ink"${live ? ' press=advance' : ''}
      button "Remove" color="#102030" destructive=${live === 'branch' ? '(tick == 1)' : 'true'} testId="custom"
      text ${live ? 'tick.toString()' : '"Static"'}
${live === 'branch' ? `      if tick == 1:
        list listStyle="grouped":
          section:
            button "Delete" destructive=true testId="grouped"
` : ''}`;
}

test('destructive ink follows dark, light and system schemes without changing document scheme', async () => {
  const schema = await Bun.file(join(root, 'kernel/tables/schema.json')).json();
  const [, , , , , , light, dark] = schema.colors.find(row => row[0] === 'system-red');
  const ink = id => evaluate(`[${query(id)}.getAttribute('data-destructive'),getComputedStyle(${query(id)}).color]`);
  const palette = {light, dark};
  for (const mode of modes) {
    for (const live of [false, 'counter', 'branch']) {
      const branch = live === 'branch';
      for (const manifest of ['light','dark',undefined]) {
        const control = accepted(await publish(mode, inkApp(live, false), manifest));
        const out = accepted(await publish(mode, inkApp(live, true), manifest));
        const ready = live ? active('ink') : 'true';
        for (const preference of ['light','dark']) {
          await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:preference}]});
          await open(control, {ready});
          const scheme = await evaluate('getComputedStyle(document.documentElement).colorScheme');
          if (branch) await click('ink');
          const groupedColor = branch && await evaluate(`getComputedStyle(${query('grouped')}).color`);
          await open(out, {ready});
          expect(await ink('custom')).toEqual([branch ? 'false' : 'true','rgb(16, 32, 48)']);
          if (live) {
            await click('ink');
            expect(await ink('custom')).toEqual(['true','rgb(16, 32, 48)']);
          }
          if (branch) {
            expect(await ink('grouped')).toEqual(['true',groupedColor]);
            await click('ink');
            expect(await ink('custom')).toEqual(['false','rgb(16, 32, 48)']);
          }
          const [r,g,b] = palette[manifest ?? preference].slice(1).match(/../g).map(byte=>parseInt(byte,16));
          expect(await evaluate(`[getComputedStyle(document.documentElement).colorScheme,getComputedStyle(${query('ink')}).color]`),
            `${mode} live=${live} manifest=${manifest} prefers=${preference}`).toEqual([scheme,`rgb(${r}, ${g}, ${b})`]);
        }
        const controlHtml = readFileSync(join(control,'index.html'));
        const html = readFileSync(join(out,'index.html'));
        expect(controlHtml.toString()).not.toContain('button[data-destructive=true]:enabled');
        const rule = html.toString().match(/button\[data-destructive=true\]:enabled[^{]*\{[^}]+\}/g);
        expect(rule).toHaveLength(1);
        console.log('ink bytes', mode, live, manifest ?? 'system',
          sizes(controlHtml), sizes(html), 'rule', sizes(Buffer.from(rule[0])));
      }
    }
  }
}, 120000);

test('an otherwise static page publishes a native reference without script', async () => {
  for (const mode of modes) {
    for (const live of [false,true]) {
      const source = referenceApp('aria-controls', {live});
      const [control, page] = await Promise.all([source.replace('aria-controls="target" ', ''), source]
        .map(async input => readFileSync(join(accepted(await publish(mode,input)),'index.html'))));
      if (!live && mode === 'release') expect(page.toString()).not.toContain('<script');
      expect(page.toString()).toContain('aria-controls="target"');
      console.log('reference bytes', mode, live, sizes(control), sizes(page));
    }
  }
}, 90000);

test('aria-controls resolves an ID computed from a constant string', async () => {
  const source = `component StaticRefs:
  view:
    column:
      button aria-controls="details":
        text "Details"
      text "Info" id=("de,tails".split(",").join(""))
`;
  for (const mode of modes) {
    await open(accepted(await publish(mode, source)));
    expect(await evaluate(`(() => {
      const button = document.querySelector('button');
      const target = button.nextElementSibling;
      return [target.id, target.textContent, button.getAttribute('aria-controls'),
        button.ariaControlsElements.length, button.ariaControlsElements[0] === target];
    })()`), mode).toEqual(['details', 'Info', 'details', 1, true]);
  }
});

test('a pane reference refuses conditional, repeated, open and duplicate targets by name', async () => {
  const one = {route:false, alert:false, prefixes:['one']};
  const standard = paneApp(one);
  const conditionalTarget = `component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      button "Close" command="close" commandfor="target"
      if shown:
        dialog id="target" aria-label="Confirmation"
`;
  const cases = [
    ['target is conditional', conditionalTarget],
    ['target repeats with the same id', paneApp({...one, prefixes:['one','one']})],
    ['id reference is not constant', paneApp({...one, reference:'draft'})],
    ['constant id is declared more than once', standard.replace('      Pane(prefix=("" + "one"))',
      '      Pane(prefix=("" + "one"))\n      text "Duplicate" id="one-confirmation"')],
    ['non-constant id could take the same value', standard.replace('      text draft',
      '      text draft id=draft')],
  ];
  expect(new Set(cases.map(([,source]) => source)).size).toBe(cases.length);
  for (const mode of modes) {
    for (const [reason, source] of cases) {
      const result = await publish(mode, source);
      expect(result.code, mode+' '+reason).toBe(1);
      const messages = result.report.findings.filter(row => row.message.includes(reason));
      expect(messages.length, JSON.stringify(result.report.findings)).toBeGreaterThan(0);
      expect(messages.every(row => row.id === 'web.static-required' && row.message.includes('; '))).toBe(true);
      expect(existsSync(result.out)).toBe(false);
    }
  }
}, 90000);

test('only a document that can mount the button carries its destructive ink', async () => {
  const app = (destructive, reachable = true) => `routes nav:
  home "/" render=build:
    other "/other" render=build
component App:
  view:
    main:
      if ${reachable ? 'top(nav).name == "home"' : 'false'}:
        button "Clear"${destructive ? ' destructive=true' : ''} testId="ink"
      else:
        text "Other"
`;
  const rule = 'button[data-destructive=true]:enabled{';
  await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:'dark'}]});
  const read = (dir, file) => readFileSync(join(dir,file),'utf8');
  const sheets = html => [...html.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map(m=>m[1]);
  for (const mode of modes) {
    const out = accepted(await publish(mode, app(true)));
    const control = accepted(await publish(mode, app(false)));
    expect(read(out,'index.html')).toContain(rule);
    if (mode === 'release') {
      expect(read(out,'other/index.html')).toBe(read(control,'other/index.html'));
    } else {
      // The development route door can mount the other view in this document.
      await open(out, {path:'/other'});
      expect(await evaluate(`!!${query('ink')}`)).toBe(false);
      await evaluate(`[...document.querySelectorAll('body, body *')].find(e=>e.routeCheck).routeCheck.open('/'); true`);
      expect(await evaluate(`${query('ink')}?.getAttribute('data-destructive')`)).toBe('true');
      expect(await evaluate('getComputedStyle('+query('ink')+').color')).toBe('rgb(254, 115, 103)');
    }

    const unreachable = accepted(await publish(mode, app(true, false)));
    const without = accepted(await publish(mode, app(false, false)));
    const untouched = read(unreachable,'other/index.html');
    expect(untouched).not.toContain('data-destructive');
    expect(sheets(untouched)).toEqual(sheets(read(without,'other/index.html')));
  }
}, 90000);

test('a fixed manifest sets the document scheme before any script runs', async () => {
  const plain = 'component App:\n  view:\n    text "Hi"\n';
  const hover = `style B:
  color="#ffffff"
  :hover:
    color="#ff0000"

component App:
  view:
    view style=B:
      text "Hi"
`;
  for (const mode of modes) {
    for (const [scheme, opposite] of [['dark','light'],['light','dark']]) {
      await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:opposite}]});
      const controls = `component App:
  view:
    column color="light-dark(#000000, #ffffff)":
      input aria-label="Name" testId="field"
      text "Override" color-scheme="${opposite}" testId="override"
`;
      for (const source of [plain, hover, controls]) {
        const out = accepted(await publish(mode, source, scheme));
        expect(readFileSync(join(out, 'index.html'), 'utf8')).toContain(`html{color-scheme:${scheme}}`);
        await open(out);
        expect(await evaluate('getComputedStyle(document.documentElement).colorScheme')).toBe(scheme);
        if (source === controls) {
          expect(await evaluate(`getComputedStyle(${query('field')}).colorScheme`)).toBe(scheme);
          expect(await evaluate(`getComputedStyle(${query('override')}).colorScheme`)).toBe(opposite);
        }
      }
    }
    await open(accepted(await publish(mode, plain)));
    expect(await evaluate('getComputedStyle(document.documentElement).colorScheme')).toBe('normal');
  }
}, 60000);

test('a link without a colour is readable in both schemes, whatever the accent around it', async () => {
  const link = (id, style = '') => `link href="https://example.org" testId="${id}"${style}:\n          text "Link"`;
  const source = `component App:
  view:
    column:
      column:
        ${link('plain')}
      column accent-color="#654321":
        ${link('inside')}
        ${link('own', ' accent-color="#224466"')}
        text "Accent" color="AccentColor" testId="accent"
`;
  const colour = id => evaluate(`getComputedStyle(${query(id)}).color`);
  for (const mode of modes) {
    for (const [scheme, pair] of [['light','rgb(11, 102, 214)'],['dark','rgb(104, 165, 254)']]) {
      await open(accepted(await publish(mode, source, scheme)));
      for (const id of ['plain','inside','own']) expect(await colour(id), `${mode} ${scheme} ${id}`).toBe(pair);
      // A text in the role takes the accent around it.
      expect(await colour('accent')).toBe('rgb(101, 67, 33)');
      await evaluate(`document.documentElement.style.setProperty('--exact-accent', '#010203'); true`);
      expect(await colour('plain')).toBe('rgb(1, 2, 3)');
      await evaluate(`document.documentElement.style.setProperty('--exact-linktext', '#040506'); true`);
      expect(await colour('plain')).toBe('rgb(4, 5, 6)');
    }
  }
}, 60000);

test('a live width choice wraps at fit-content and expands at max-content', async () => {
  const source = `component App:
  state wrap = true
  action flip:
    wrap = !wrap
  view:
    column width=120:
      view width=(wrap ? "fit-content" : "max-content") testId="label":
        text "A name that wraps across several words"
      button "Toggle" press=flip testId="flip"
`;
  const out = accepted(await publish('release', source));
  await open(out, {ready:active('flip')});
  const width = () => evaluate(`${query('label')}.getBoundingClientRect().width`);
  expect(await width()).toBe(120);
  await click('flip');
  expect(await width()).toBeGreaterThan(120);
  await click('flip');
  expect(await width()).toBe(120);
});

test("a design's accent colours the controls, links and fills in its scheme and mode", async () => {
  const design = `forma accent
axes
  brand = brown | green
theme
  AccentColor = light-dark(#654321, #cba987)
  brand.tint = #000080  scheme=fixed
    when brand=green: #006400
  brand.ink = #ffdd00
    when brand=green: AccentColorText
`;
  const parts = id => `
        input type="checkbox" checked=on change=setOn aria-label="Check" testId="${id}-check"
        text "Fill" background-color="AccentColor" color="AccentColorText" testId="${id}-fill"
        link href="https://example.org" testId="${id}-link":
          text "Link"`;
  // The accent is the only pair of either page, so they follow the scheme because of it.
  const source = `component App:
  state on = true
  action setOn(v: bool):
    on = v
  view:
    column accent-color="#ffdd00" background-color="AccentColor" testId="root":
      column accent-color="auto":${parts('auto')}
      column accent-color="#00000080":${parts('clear')}
      column -exact-mode=(on ? "brand=green" : "brand=brown") accent-color="brand.tint":${parts('green')}
      column:${parts('root')}
`;
  const plain = `component App:
  state on = true
  action setOn(v: bool):
    on = v
  view:
    column:
      column:${parts('page')}
      column color-scheme="dark":${parts('dark')}
      column accent-color="AccentColorText" color-scheme="dark":${parts('role')}
      column color-scheme="dark" accent-color=(on ? "inherit" : "#ffdd00"):${parts('again')}
      column -exact-mode=(on ? "brand=green" : "brand=brown") accent-color="brand.ink":${parts('ink')}
`;
  const [white, black] = ['rgb(255, 255, 255)','rgb(0, 0, 0)'];
  const brown = {light:'rgb(101, 67, 33)', dark:'rgb(203, 169, 135)'};
  const [green, yellow] = ['rgb(0, 100, 0)','rgb(255, 221, 0)'];
  const read = id => evaluate(`(() => {
    const style = part => getComputedStyle(document.querySelector('[data-testid=${id}-' + part + ']'));
    // A canvas turns every colour space into the pixel that the page shows.
    const shown = color => {
      const paint = document.createElement('canvas').getContext('2d');
      paint.fillStyle = color;
      paint.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = paint.getImageData(0, 0, 1, 1).data;
      return a === 255 ? 'rgb(' + [r, g, b].join(', ') + ')' : 'translucent';
    };
    const check = style('check').accentColor;
    return [check === 'auto' ? check : shown(check), style('fill').backgroundColor, shown(style('fill').color), style('link').color];
  })()`);
  for (const mode of modes) for (const scheme of ['light','dark']) {
    await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:scheme}]});
    const ink = scheme === 'light' ? white : black;
    const out = accepted(await publish(mode, plain, 'automatic', undefined, design));
    if (mode === 'release') {
      await open(out, {cold:true});
      expect(await read('role')).toEqual([black, brown.dark, black, brown.dark]);
    }
    await open(out);
    expect(await read('page'), `${mode} ${scheme}`).toEqual([brown[scheme], brown[scheme], ink, brown[scheme]]);
    expect(await read('dark')).toEqual([brown.dark, brown.dark, black, brown.dark]);
    expect(await read('again')).toEqual([brown.dark, brown.dark, black, brown.dark]);
    // A variable cannot be defined by its own ink: the fill keeps the accent around it.
    expect(await read('ink')).toEqual([ink, brown[scheme], ink, brown[scheme]]);
    await click('page-check');
    expect(await read('again')).toEqual([yellow, yellow, black, brown.dark]);
    expect(await read('ink')).toEqual([yellow, yellow, black, brown[scheme]]);
    expect(await read('role')).toEqual([black, brown.dark, black, brown.dark]);
    await open(accepted(await publish(mode, source, 'automatic', undefined, design)));
    expect((await read('auto'))[0]).toBe('auto');
    expect(await read('clear')).toEqual(['translucent','rgba(0, 0, 0, 0.5)', white, brown[scheme]]);
    expect(await read('green')).toEqual([green, green, white, brown[scheme]]);
    expect(await read('root')).toEqual([yellow, yellow, black, brown[scheme]]);
    // The canvas behind a short page shows the root's accent and not the design's.
    expect(await evaluate('getComputedStyle(document.body).backgroundColor')).toBe(yellow);
  }
  await send('Emulation.setEmulatedMedia', {features:[]});
}, 60000);

test.each([
  ['background', 'accent-color="#ffdd00" background-color=(on ? "AccentColor" : "#000080")', 'on = !on'],
  ['pinned mode', 'accent-color="brand.tint" background-color="AccentColor" -exact-mode=(on ? "brand=yellow" : "brand=blue")', 'on = !on'],
  ['window mode', 'accent-color="brand.tint" background-color="AccentColor"', 'setMode("brand", "yellow")'],
])('the canvas follows the root accent after a change of %s', async (_, style, action) => {
  const design = `forma accent
axes
  brand = blue | yellow
theme
  AccentColor = #654321  scheme=fixed
  brand.tint = #000080  scheme=fixed
    when brand=yellow: #ffdd00
`;
  const blue = 'rgb(0, 0, 128)', yellow = 'rgb(255, 221, 0)';
  const source = `component App:
  state on = false
  action flip:
    ${action}
  view:
    column ${style} testId="root":
      button "Flip" press=flip testId="flip"
`;
  for (const mode of modes) {
    await open(accepted(await publish(mode, source, 'automatic', undefined, design)));
    const colors = () => evaluate(`[document.body,${query('root')}].map(e=>getComputedStyle(e).backgroundColor)`);
    expect(await colors(), mode).toEqual([blue, blue]);
    await click('flip');
    expect(await colors(), mode).toEqual([yellow, yellow]);
  }
});

const loadAnswer = `source load() -> string:
  origin serving
  url "/answer"
`;

test.each([
  ['a condition', `component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      button "Show" press=show testId="go"
      if shown:
        text "Ready" testId="result"
`],
  ['repeated rows', `component App:
  state rows = ["First"]
  action add:
    rows = ["Ready", "First"]
  view:
    column:
      button "Add" press=add testId="go"
      for row in rows key=row:
        text row testId="result"
`],
  ['a resource', loadAnswer + `component App:
  state shown = false
  resource answer = load() when shown as shape string else empty()
  action show:
    shown = true
  view:
    column:
      button "Load" press=show testId="go"
      text answer testId="result"
`],
  ['a resource and a mutation', loadAnswer + `source save() -> string:
  origin serving
  url "/answer"
  method "POST"
component App:
  resource answer = load() as shape string
  mutation saved as shape string
  action submit:
    send saved = save()
  view:
    column:
      button "Save" press=submit testId="go"
      text answer
      text (saved ?? "") testId="result"
`],
])('a release fragment keeps its scoped font across a press with %s', async (_, source) => {
  const out = accepted(await publish('release', source, undefined, undefined, undefined, 'mount'));
  const file = join(out, 'index.html');
  writeFileSync(file, `<!doctype html><body style="font-family:monospace"><main id="mount">${readFileSync(file, 'utf8')}</main>`);
  await open(out, {ready:active('go')});
  const font = () => evaluate("getComputedStyle(document.getElementById('mount')).fontFamily");
  const before = await font();
  await click('go');
  await fixtureReady({evaluate}, 'press result', `${query('result')}?.textContent==='Ready'`);
  expect(await font()).toBe(before);
  expect(before).toBe('system-ui, sans-serif');
});

// A script inserted with createContextualFragment runs after the whole insertion, so it sees the host's style.
test('a fragment inserted with a later host style keeps its own sheet', async () => {
  const out = accepted(await publish('release', `component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      button "Show" press=show testId="go"
      if shown:
        text "Ready" testId="result"
`, undefined, undefined, undefined, 'mount'));
  const file = join(out, 'index.html');
  const inserted = readFileSync(file, 'utf8') + '<style>#other { color: red }</style>';
  writeFileSync(file, '<!doctype html><body style="font-family:monospace"><main id="mount"></main>');
  await open(out);
  await evaluate(`{
    const mount = document.getElementById('mount'), range = document.createRange();
    range.selectNodeContents(mount);
    mount.append(range.createContextualFragment(${JSON.stringify(inserted)}));
  }`);
  const font = () => evaluate("getComputedStyle(document.getElementById('mount')).fontFamily");
  expect(await font()).toBe('system-ui, sans-serif');
  await click('go');
  await fixtureReady({evaluate}, 'press result', `${query('result')}?.textContent==='Ready'`);
  expect(await font()).toBe('system-ui, sans-serif');
});

test('a fragment keeps its accent when a resource fills the first row', async () => {
  const source = loadAnswer + `component App:
  resource answer = load() as shape string
  view:
    text answer background-color="AccentColor" testId="answer"
`;
  const design = 'forma accent\ntheme\n  AccentColor = #654321  scheme=fixed\n';
  for (const mode of modes) {
    const out = accepted(await publish(mode, source, 'automatic', undefined, design, 'host'));
    const file = join(out, 'index.html');
    writeFileSync(file, `<!doctype html><section id="host">${readFileSync(file, 'utf8')}</section>`);
    await open(out, {ready:`${query('answer')}?.textContent==='Ready'`});
    expect(await evaluate(`getComputedStyle(${query('answer')}).backgroundColor`)).toBe('rgb(101, 67, 33)');
  }
});

test('Tab returns to the first popover control only while the author opts in', async () => {
  const source = `component App:
  state keep = true
  action reveal:
    showPopover("panel", source="trigger")
  action release:
    keep = false
  view:
    column:
      button "Open" id="trigger" testId="open" press=reveal
      column id="panel" popover="auto" data-ui-focus-cycle=(keep ? some("true") : none):
        button "Hidden" display="none"
        input aria-label="Filter" testId="first" autofocus=true
        button "Release" testId="last" press=release
        button "Disabled" disabled=true
      button "Outside" testId="outside"
`;
  const tab = async (modifiers = 0) => {
    for (const type of ['keyDown', 'keyUp'])
      await send('Input.dispatchKeyEvent', {type, key:'Tab', code:'Tab', windowsVirtualKeyCode:9, modifiers});
    return evaluate('document.activeElement.dataset.testid');
  };
  for (const mode of modes) {
    const ordinary = source.replace('data-ui-focus-cycle=(keep ? some("true") : none)', '');
    const plain = accepted(await publish(mode, ordinary));
    expect(readFileSync(join(plain, 'index.html'), 'utf8')).not.toContain('.uiFocusCycle');
    const out = accepted(await publish(mode, source, undefined, ['ui-focus-cycle']));
    await open(out, {ready:active('open')});
    await click('open');
    expect(await tab(8)).toBe('first');
    expect(await tab()).toBe('last');
    expect(await tab()).toBe('first');
    expect(await tab()).toBe('last');
    await click('last');
    expect(await tab()).toBe('outside');
  }
});

test('a panel ID made from an alias of the row key gives the tab list one stop', async () => {
  const source = `component App:
  view:
    column:
      row role="tablist" aria-label="Views":
        button "One" role="tab" aria-selected=true aria-controls="panel-a"
        button "Two" role="tab" aria-selected=false aria-controls="panel-b"
      for item in ["a", "b"] key=item:
        let local = item
        column role="tabpanel" id=("panel-" + local):
          text item
`;
  for (const mode of modes) {
    const out = accepted(await publish(mode, source, undefined, undefined, undefined, undefined,
      {web_mounted_references:true}));
    await open(out, {ready:'document.querySelectorAll("[role=tab][aria-controls]").length===2'});
    expect(await evaluate('[...document.querySelectorAll("[role=tab]")].map(t=>t.tabIndex)'), mode).toEqual([0,-1]);
  }
});
