/** The files and names of apps that stand in a page, or in a frame of it, that is not theirs. */
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import clips from './fixtures/clear-clip.json';
import {until, webPublisher} from './support/browser.mjs';

const contract = `routes nav:
  home "/" Home:
    detail "/detail/:name" Detail
  notfound render=build

sound "assets/tick.wav"

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      outlet

component Home:
  resource said = label("app") as shape string else empty()
  state other = false
  action swap:
    other = !other
  action play:
    playSound("assets/tick.wav")
  action open:
    nav = push(nav, path("detail", "row"))
  view:
    column:
      image "assets/hero.svg" alt="Hero" width=40 height=40 testId="hero"
      image (other ? "assets/next.svg" : "assets/hero.svg") alt="Choice" width=40 height=40 testId="choice"
      image "badge" alt="Badge" width=40 height=40 -exact-tint-color="#ff00ff" testId="badge"
      image "symbol:icon.leaf" alt="Leaf" width=40 height=40 color="#00ffff" testId="leaf"
      image "https://photos.example/assets/hero.svg" alt="Full" width=40 height=40 testId="full"
      image "/photos/slow.svg" placeholder="assets/stand.svg" alt="Slow" width=40 height=40 testId="slow"
      for name in ["assets/row.svg", "assets/next.svg"] key=name:
        image name alt="Row" width=40 height=40 testId="row"
      video "assets/clip.webm" poster="assets/poster.svg" muted=true width=40 height=40 testId="clip"
      video muted=true width=40 height=40 testId="film":
        source "assets/film.webm" type="video/webm"
      text said
      button "Swap" press=swap
      button "Play" press=play
      button "Open" press=open

component Detail(name: string):
  action home:
    nav = back(nav)
  view:
    column:
      image (name == "row" ? "assets/detail.svg" : "assets/next.svg") alt="Detail" width=40 height=40 testId="detail"
      button "Back" press=home
`;
const square = fill => `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 40 40"><path fill="${fill}" d="M0 0h40v40H0z"/></svg>`;
const pictures = ['next', 'row', 'detail', 'stand', 'badge', 'poster', 'icons/leaf'];
const files = hero => ({
  'app.json': JSON.stringify({app: {name: 'Files', id: 'org.example.files'}, web_image_templates: {badge: 'assets/badge.svg'}}),
  'app.contract': contract,
  'app.ts': 'export async function label(name: string): Promise<string> { return name + " code"; }',
  'app.forma': 'forma files\n\nicons\n  icon.leaf = icon(sf "leaf.fill", svg "icons/leaf.svg")\n',
  'assets/hero.svg': square(hero),
  ...Object.fromEntries(pictures.map(name => [`assets/${name}.svg`, square('black')])),
  'assets/clip.webm': Buffer.from(clips.webm, 'base64'),
  'assets/film.webm': Buffer.from(clips.webm, 'base64'),
  'assets/tick.wav': readFileSync(join(import.meta.dir, '../../semantics/corpus/actions/assets/tick.wav')),
});
// Each "i" is as wide as its size in the first font, and 0.6 of it in the second.
const brand = (colour, font, more = '') => ({
  'app.json': JSON.stringify({app: {name: 'Brand', id: 'org.example.brand'}}),
  'app.contract': `font "Brand" = "assets/Brand.ttf"

style Body:
  font-family="Brand, sans-serif"  font-size=20
  :hover:
    color="${colour}"

component App:
  state own = false
  action swap:
    own = true
  view:
    column:
      text "iiii" class=Body testId="fixed"
      text "iiii" font-size=20 font-family="Installed, serif" testId="installed"
      text "iiii" font-size=20 font-family=(own ? "Brand, sans-serif" : "serif") testId="chosen"
      button "Swap" press=swap
${more}`,
  'assets/Brand.ttf': readFileSync(join(import.meta.dir, '../..', font)),
});
const FITTED = `      text "iiii" font-size=20 font-family="Brand, sans-serif" width=40 max-width="100%" text-fit="shrink 25%" testId="fitted"
`;
const PULLED = `      column timeline-scope="--pull":
        box gesture="swipe(right)" width=80 height=20 -exact-drag-timeline="--pull x"
        text "Pulled" animation="fade 1s linear both" animation-timeline="--pull" animation-range="0px 64px" testId="pulled"
`;
// Each app fades to an opacity of its own and has a menu under a button of its own.
// With `pulls`, a drag moves an animation, and that gives each animation of the app another form.
const named = (label, opacity, colour, pulls) => `type Device = { pointer: string }

keyframes fade
  from opacity=${opacity}
  to opacity=${opacity}

keyframes gone
  from opacity=${opacity}
  to opacity=${opacity}

style Row:
  :hover:
    color="${colour}"

decoration mention color="#ff00ff" background-color="#ff00ff"

component App:
  resource device = exactViewport() as shape Device
  state fades = false
  state said = "nothing"
  action start:
    fades = true
  action open:
    showModal("panel")
  action finish:
    close("panel")
    said = "closed"
  view:
    column:
      text "Fixed" class=Row animation="fade 100s linear both" testId="fixed"
      text "Chosen" animation=(fades ? "fade 100s linear both" : "none") testId="chosen"
      text "Pointed" animation=(device.pointer == "fine" ? "fade 100s linear both" : "none") testId="pointed"
${pulls ? PULLED : ''}      text "MMMMMM" font-size=30 width=120 testId="marked" decorations=TextDecorations(value="MMMMMM", spans=[TextDecorationSpan(name="mention", start=0, end=6)])
      text "${label}" id="name"
      input id="field" value="" aria-labelledby="name" testId="field"
      button "Start" press=start
      button "Open" press=open
      text said testId="said"
      button "Menu" popovertarget="menu" anchor-name="--menu" testId="anchor"
      column id="menu" popover="auto" position-anchor="--menu" position-area="bottom" testId="menu":
        text "Menu of ${label}"
      dialog id="panel" aria-label="Panel" testId="panel" -exact-exit-animation="gone 100s linear both":
        button "Close" press=finish
`;
const fits = `component App:
  view:
    view width=100 -exact-view-that-fits="horizontal":
      row width=200 height=20 testId="wide":
        text "Wide"
      row width=50 height=20 testId="narrow":
        text "Narrow"
`;
// Without state an app has no route session, and listens to its address itself.
const addressed = `routes nav:
  home "/":
    detail "/detail"

component App:
  view:
    column:
      text (top(nav).name == "detail" ? "Detail page" : "Home page")
`;
// The window's scroll offsets, keyboard height and reduced motion setting.
// The orientation request removes a resize listener as soon as the app mounts.
const windowed = `routes nav:
  home "/"

type Device = { keyboardHeight: number }

component App:
  resource device = exactViewport() as shape Device
  state place = 300
  state open = 0
  state log = "none"
  action further:
    place = 700
  action settle(target: number, velocity: number):
    open = target
    motion("card", then=said)
  action said:
    log = "ended"
  view:
    column height="100%" orientationlock="portrait":
      header height=120:
        button "Further" press=further
        text \`\${log} \${device.keyboardHeight}\` testId="said"
        box id="card" testId="card" width=100 height=40 translate=\`0px \${open}px\` gesture="detents(translate, 0, 40)" detentrelease=settle
      scroll document scrollTop=place flex=1 min-height=0:
        for i in range(100) key=i:
          text \`Row \${i}\` height=50
`;
// The name of each language, a game and marks without state. Each app is published into both folders.
const spoken = `component App:
  view:
    column:
      text t("hello") testId="hello"
      text t("only") testId="only"
`;
const played = `type Hud = {
  hits: number,
}
component App:
  resource hud = exactSurface("world") as shape Hud
  view:
    column:
      canvas surface=world() width=80 height=80 testId="canvas"
      text hud.hits.toString() testId="hits"
`;
// The worker draws, and answers each press of the page with another colour and a count.
const game = {
  'game/embed.mjs': `export function mount(canvas, {startWorker, keyTarget, onRecord, onMessage, onError, onRefused, ...options}) {
  const url = new URL('./worker.mjs', import.meta.url).href;
  const worker = startWorker?.(url) ?? new Worker(url, {type: 'module'});
  const ready = new Promise(done => {
    worker.onmessage = ({data}) => { onRecord({hits: data}, data + 1); done(true); };
  });
  worker.onerror = event => onError(event.message || 'the worker did not start');
  keyTarget.addEventListener('pointerdown', () => worker.postMessage('hit'));
  const offscreen = canvas.transferControlToOffscreen();
  worker.postMessage({canvas: offscreen, options}, [offscreen]);
  return {ready, close() { worker.terminate(); }};
}`,
  'game/worker.mjs': `import {colours} from './colours.mjs';
let canvas, context, hits = 0;
onmessage = ({data}) => {
  if (data === 'hit') hits++; else canvas = data.canvas;
  canvas.width = canvas.height = 80;
  // Firefox refuses to answer for a context that it has made.
  context ??= canvas.getContext('2d');
  context.fillStyle = colours[hits % 2];
  context.fillRect(0, 0, 80, 80);
  postMessage(hits);
};`,
  'game/colours.mjs': `export const colours = ['#ff0000', '#0000ff'];`,
};
// The page says what happens to the app between the two workers that this game starts.
const leaving = `export function mount(canvas, {startWorker}) {
  const start = () => startWorker(new URL('./worker.mjs', import.meta.url).href);
  const workers = [start()];
  amid();
  workers.push(start());
  return {ready: Promise.resolve(true), close() { for (const worker of workers) worker.terminate(); }};
}`;
const marked = `decoration mention color="#ff00ff" background-color="#ff00ff"

component App:
  view:
    text "MMMMMM" font-size=30 width=120 testId="marked" decorations=TextDecorations(value="MMMMMM", spans=[TextDecorationSpan(name="mention", start=0, end=6)])
`;
// The weight of these marks makes the field an editor, whose ranges stand in the page's own text.
const written = `decoration strong font-weight=700 color="#ff00ff" background-color="#ff00ff"

component App:
  state note = "MMMMMM"
  action typed(value: string):
    note = value
  view:
    column:
      textarea value=note input=typed aria-label="Note" font-size=30 width=200 height=50 testId="written" decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name="strong", start=0, end=6)])
`;
// The page has an anchor of this name too, and places a box by it.
const anchored = `component App:
  view:
    button "App" anchor-name="--menu" width=100 height=30 testId="own"
`;
const MONO = 'fonts/exchequer-mono/ExchequerMono-Regular.ttf';
// The second folder has every character that HTML or CSS could read as its own.
const FIRST = '/apps/files/v1/', SECOND = "/apps/it's (v2)&copy/";
const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
// Two versions of one app, and another app.
const versions = [['one', 'First', 0.2, 'red'], ['two', 'Second', 0.9, 'blue'], ['other', 'Third', 0.5, 'lime', true]];
let root, browser, sites, brands, names, parts;
beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-embed-files-'));
  browser = await suiteBrowser(engine);
  sites = {[FIRST]: publish('red', files('red')), [SECOND]: publish('blue', files('blue'))};
  brands = {
    [FIRST]: publish('square', brand('red', 'layout/corpus/data/flow-square.ttf')),
    [SECOND]: publish('mono', brand('blue', MONO, FITTED)),
  };
  const app = (name, id, contract, ...flags) => publish(name, {'app.json': JSON.stringify({app: {name, id: `org.example.${id}`}}), 'app.contract': contract}, flags);
  names = {'/fits/': app('fits', 'fits', fits)};
  names['/editor/'] = app('editor', 'editor', `component App:
  state editing = false
  action edit:
    editing = true
  view:
    column:
      button "Edit" press=edit
      if editing:
        input aria-label="Draft" autofocus=true
`);
  for (const history of ['hash', 'document']) names[`/${history}/`] = app(history, history, addressed, '--history', history);
  names['/drawing/'] = publish('drawing', {
    'app.json': JSON.stringify({app: {name: 'Drawing', id: 'org.example.drawing'}, modules: ['drawing-label'],
      web_drawers: {paint: {wasm: 'paint.wasm', memory_pages: 1}}}),
    'app.contract': `component App:
  view:
    column:
      drawing-label height=20
      canvas surface=paint() width=40 height=20
`,
    'modules/web/index.js': `export function implementation(context) { return context; }
export const roster = {'drawing-label': {view: class {
  constructor({element, implementation}) {
    element.textContent = implementation.foreground() ? 'Visible' : 'Hidden';
  }
}}};`,
    // An empty rectangle drawing.
    'paint.wasm': Buffer.from('AGFzbQEAAAABDAJgAAF/YAN/f38BfwMDAgABBQQBAQEBBgcBfwBBgAgLBzEEBm1lbW9yeQIAC19faGVhcF9iYXNlAwALZHJhd19sYXlvdXQAAAhkcmF3X3J1bgABCg8CCABB5tLg5gYLBABBAAsAKxNleGFjdC5kcmF3ZXIubGF5b3V0eyJ2ZXJzaW9uIjozLCJhcmdzIjpbXX0=', 'base64'),
  });
  names['/swipe/'] = app('swipe', 'swipe', `component App:
  state count = 0
  action swiped:
    count = count + 1
  view:
    box direction="rtl" height=60 gesture="swipe(left)" swipeleft=swiped testId="swipe":
      text count.toString()
`);
  names['/tap/'] = app('tap', 'tap', `component App:
  state across = 0
  action zoom(e: TapEvent):
    across = e.offsetX
  view:
    column:
      box width=200 height=80 gesture="tap(taps=2)" dblclick=zoom testId="tap"
      text across.toString() testId="across"
      box width=200 height=80 gesture="photo-transform" testId="photo"
`);
  names['/windowed/'] = app('windowed', 'windowed', windowed, '--history', 'document');
  for (const [name, ...parts] of versions) names[`/${name}/`] = app(name, name === 'other' ? 'other' : 'shop', named(...parts));
  const manifest = (name, more) => JSON.stringify({app: {name, id: `org.example.${name}`}, ...more});
  const bundle = more => ({'game/bridge.json': JSON.stringify({files: ['bridge.json', ...Object.keys(game).map(file => file.slice(5))]}),
    ...game, 'app.contract': played, 'app.json': manifest('played', {web_worlds: {world: {dir: 'game', ...more}}})});
  parts = {
    spoken: publish('spoken', {'app.json': manifest('spoken'), 'app.contract': spoken,
      'strings/en.json': '{"hello":"Hello","only":"Only English"}', 'strings/de.json': '{"hello":"Guten Tag"}'}),
    // The folder of `index.js` already says where the game is.
    played: publish('played', bundle({url_prefix: '/games/vfx'})),
    // A build from before `startWorker` sends its worker every option that it does not know.
    older: publish('older', {...bundle(), 'game/embed.mjs': game['game/embed.mjs'].replace('startWorker, ', '').replace('startWorker?.(url) ?? ', '')}),
    leaving: publish('leaving', {...bundle(), 'game/embed.mjs': leaving}),
    late: publish('late', {...bundle({wait_for_bundle: true}), 'game/colours.mjs': undefined}),
    marked: app('marked', 'marked', marked),
    written: app('written', 'written', written),
    anchored: app('anchored', 'anchored', anchored),
  };
  // The page opens with the first build, which waits for a file of the game that the second one has.
  cpSync(join(publish('ready', bundle({wait_for_bundle: true})), 'worlds'), join(parts.late, 'worlds'), {recursive: true});
}, 120_000);
/** Builds the embedded app `name` from its files, and returns the folder of its output. */
function publish(name, sources, flags = []) {
  const app = join(root, name), site = join(root, name + '-site');
  for (const [file, bytes] of Object.entries(sources)) {
    if (bytes === undefined) continue;
    mkdirSync(dirname(join(app, file)), {recursive: true});
    writeFileSync(join(app, file), bytes);
  }
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--embed', ...flags]);
  if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
  return site;
}
afterAll(async () => {
  await browser?.close();
  if (root) rmSync(root, {recursive: true, force: true});
});

/** Serves each site from its folder and records every address that a page asks for. */
function serve(folders, asked) {
  return Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, fetch(request) {
    const path = decodeURIComponent(new URL(request.url).pathname);
    if (path === '/shop/item') return new Response('<!doctype html><main></main><main></main>', {headers: {'content-type': 'text/html'}});
    if (path === '/favicon.ico') return new Response(null, {status: 404});
    // The stand-in stays, because this picture never comes.
    if (path === '/photos/slow.svg') return new Promise(() => {});
    asked.push(path);
    const folder = Object.keys(folders).find(folder => path.startsWith(folder));
    const headers = {'access-control-allow-origin': '*'};
    return folder ? new Response(Bun.file(join(folders[folder], path.slice(folder.length))), {headers}) : new Response(null, {status: 404});
  }});
}

/** The colour of `item` 20 pixels from its left and its top. */
async function pixel(page, item) {
  const shot = (await item.screenshot()).toString('base64');
  return page.evaluate(async shot => {
    const image = new Image();
    image.src = 'data:image/png;base64,' + shot;
    await image.decode();
    const canvas = new OffscreenCanvas(1, 1).getContext('2d');
    canvas.drawImage(image, -20, -20);
    return [...canvas.getImageData(0, 0, 1, 1).data].slice(0, 3).join();
  }, shot);
}

async function open(server, {photos, ...options} = {}) {
  const page = await browser.newPage(options), errors = [];
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(error.message));
  // In WebKit interception delays the drawing worker's request until after its blob address has been revoked.
  if (photos) await page.route('https://photos.example/**', route => route.fulfill({contentType: 'image/svg+xml', body: square('lime')}));
  await page.goto(server.url.href + 'shop/item');
  /** Waits until the middle of `item` has the colour. */
  const shows = async (item, wanted) => {
    let seen;
    await until(async () => (seen = await pixel(page, item)) === wanted, 'colour').catch(() => {});
    expect(seen).toBe(wanted);
  };
  return {page, errors, shows};
}

const width = item => item.evaluate(node => {
  const text = node.ownerDocument.createRange();
  text.selectNodeContents(node);
  return Math.round(text.getBoundingClientRect().width);
});
/** Waits until the text of `item` has the width. */
const draws = async (item, wanted) => {
  let seen;
  await until(async () => (seen = await width(item)) === wanted, 'width').catch(() => {});
  expect(seen).toBe(wanted);
};

test.each(['its own origin', 'another origin'])('two apps from folders of %s show their own files', async place => {
  const asked = [], stray = [];
  const store = serve(sites, asked), host = place === 'another origin' ? serve({}, stray) : store;
  const {page, errors, shows} = await open(host, {photos: true});
  try {
    await page.evaluate(async addresses => {
      const hosts = document.querySelectorAll('main');
      window.apps = [];
      for (const [i, address] of addresses.entries()) apps.push((await import(address)).mount(hosts[i], {shadow: i === 0}));
    }, [FIRST, SECOND].map(folder => new URL(encodeURI(folder) + 'index.js', store.url).href));
    for (const [i, [folder, hero]] of [[FIRST, '255,0,0'], [SECOND, '0,0,255']].entries()) {
      const app = page.locator('main').nth(i), at = id => app.getByTestId(id);
      const own = name => asked.some(path => path.startsWith(`${folder}assets/${name}.`));
      await app.getByText('app code', {exact: true}).waitFor();
      for (const id of ['hero', 'choice']) await shows(at(id), hero);
      await shows(at('badge'), '255,0,255');
      await shows(at('leaf'), '0,255,255');
      await shows(at('slow'), '0,0,0');
      for (const row of await at('row').all()) await shows(row, '0,0,0');
      await shows(at('full'), '0,255,0');
      expect(await at('full').getAttribute('src')).toBe('https://photos.example/assets/hero.svg');
      expect(await at('clip').getAttribute('poster')).toContain('/assets/poster.');
      await until(() => ['poster', 'clip', 'film'].every(own), 'poster and videos');

      await app.getByRole('button', {name: 'Swap'}).click();
      await shows(at('choice'), '0,0,0');
      await app.getByRole('button', {name: 'Play'}).click();
      await until(() => own('tick'), 'sound');
      await app.getByRole('button', {name: 'Open'}).click();
      await shows(at('detail'), '0,0,0');
      await app.getByRole('button', {name: 'Back'}).click();
      await shows(at('hero'), hero);
    }
    expect([...asked, ...stray].filter(path => ![FIRST, SECOND].some(folder => path.startsWith(folder)) && path !== '/favicon.ico')).toEqual([]);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
    host.stop(true);
  }
}, 60_000);

test('a shadow editor takes focus from its own host after a press', () => beside(async page => {
  await page.evaluate(async () => {
    const host = document.body.appendChild(document.createElement('section'));
    host.tabIndex = 0;
    (await import('/editor/index.js')).mount(host);
    host.focus();
    host.addEventListener('mousedown', event => event.preventDefault());
  });
  await page.getByRole('button', {name: 'Edit'}).click();
  expect(await page.getByLabel('Draft').evaluate(node => node.matches(':focus'))).toBe(true);
}), 60_000);

test('two versions of an app draw with their own font and sheet', async () => {
  const asked = [], stray = [], store = serve(brands, asked), host = serve({}, stray);
  const {page, errors} = await open(host);
  try {
    // The page has a family of that name too, which it draws with a system font. Its other font
    // stands for one that is installed on the machine.
    const none = await page.evaluate(async mono => {
      document.fonts.add(await new FontFace('Installed', `url(data:font/ttf;base64,${mono})`).load());
      const own = Object.assign(document.createElement('p'), {id: 'page', textContent: 'iiii'});
      own.style.font = '20px Brand,sans-serif';
      document.body.append(own);
      return document.fonts.size;
    }, readFileSync(join(import.meta.dir, '../..', MONO)).toString('base64'));
    const before = await width(page.locator('#page'));
    for (const shadow of [true, false]) {
      await page.evaluate(async ([addresses, shadow]) => {
        window.apps = [];
        // The first version stands on the page twice.
        for (const address of [addresses[0], ...addresses]) {
          const place = document.body.appendChild(document.createElement('section'));
          apps.push((await import(address)).mount(place, {shadow}));
        }
      }, [[FIRST, SECOND].map(folder => new URL(encodeURI(folder) + 'index.js', store.url).href), shadow]);
      const places = page.locator('section'), sizes = [80, 80, 48], colours = ['255, 0, 0', '255, 0, 0', '0, 0, 255'];
      for (const [i, size] of sizes.entries()) {
        const place = places.nth(i);
        await draws(place.getByTestId('fixed'), size);
        await draws(place.getByTestId('installed'), 48);
        await place.getByTestId('fixed').hover();
        expect(await place.getByTestId('fixed').evaluate(node => getComputedStyle(node).color)).toBe(`rgb(${colours[i]})`);
        await place.getByRole('button', {name: 'Swap'}).click();
        await draws(place.getByTestId('chosen'), size);
      }
      expect(await width(page.locator('#page'))).toBe(before);

      const faces = i => page.evaluate(i => { apps[i].destroy(); return document.fonts.size; }, i);
      const all = await page.evaluate(() => document.fonts.size);
      expect(await faces(0)).toBe(all);
      await draws(places.nth(1).getByTestId('fixed'), 80);
      const second = await faces(1);
      expect(second).toBeGreaterThan(none);
      expect(second).toBeLessThan(all);
      await draws(places.nth(2).getByTestId('fixed'), 48);
      expect(await faces(2)).toBe(none);
      await page.evaluate(() => document.querySelectorAll('section').forEach(place => place.remove()));
    }
    for (const folder of [FIRST, SECOND]) expect(asked.some(path => path.startsWith(`${folder}assets/Brand.`))).toBe(true);
    expect([...asked, ...stray].filter(path => path.includes('Brand') && ![FIRST, SECOND].some(folder => path.startsWith(folder)))).toEqual([]);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
    host.stop(true);
  }
}, 60_000);

test('a copy of an app draws with its font after another copy found none', async () => {
  const store = serve({[FIRST]: brands[FIRST], '/apps/copy/': brands[FIRST]}, []), {page, errors} = await open(store);
  try {
    await page.route('**/apps/copy/assets/**', route => route.fulfill({status: 404}));
    for (const shadow of [true, false]) {
      const start = folder => page.evaluate(async ([address, shadow]) => {
        const place = document.body.appendChild(document.createElement('section'));
        (window.apps ??= []).push((await import(address)).mount(place, {shadow}));
      }, [store.url.href + folder.slice(1) + 'index.js', shadow]);
      const places = page.locator('section');
      await start('/apps/copy/');
      await page.waitForFunction(() => [...document.fonts].some(face => face.status === 'error'));
      // WebKit keeps the system font for the name once it has drawn a frame without the file.
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      await start(FIRST);
      await draws(places.nth(1).getByTestId('fixed'), 80);
      await page.evaluate(() => apps[0].destroy());
      await draws(places.nth(1).getByTestId('fixed'), 80);
      await page.evaluate(() => {
        apps[1].destroy();
        apps = [];
        document.querySelectorAll('section').forEach(place => place.remove());
      });
    }
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
  }
}, 60_000);

test('an app in a frame draws with its font there', async () => {
  const store = serve(brands, []), {page, errors} = await open(store);
  try {
    const sheets = () => page.evaluate(() => [document, frame.contentDocument].map(doc => doc.head.querySelectorAll('style:not([data-exact-scope])').length));
    await page.evaluate(() => {
      window.frame = document.body.appendChild(document.createElement('iframe'));
      // A page observer can deliver changes from a frame too.
      const view = frame.contentWindow;
      window.observers = new Set();
      for (const name of ['ResizeObserver', 'MutationObserver']) {
        view[name] = class extends view[name] {
          observe(...args) { observers.add(name); super.observe(...args); }
        };
      }
    });
    for (const shadow of [true, false]) {
      await page.evaluate(async ([address, shadow]) => {
        const {mount} = await import(address);
        window.start = doc => mount(doc.body.appendChild(doc.createElement('section')), {shadow});
        observers.clear();
        window.apps = [null, start(frame.contentDocument)];
      }, [new URL(encodeURI(SECOND) + 'index.js', store.url).href, shadow]);
      const inside = page.frameLocator('iframe').getByTestId('fixed');
      await draws(inside, 48);
      // The system font fits at the full size, so this text shrinks after its own font has loaded.
      const fitted = page.frameLocator('iframe').getByTestId('fitted');
      await draws(fitted, 40);
      // Only the host changes size. No style or text in the app changes.
      await page.evaluate(() => { frame.contentDocument.querySelector('section').style.width = '32px'; });
      await draws(fitted, 32);
      expect(await page.evaluate(() => [...observers].sort())).toEqual(['MutationObserver', 'ResizeObserver']);
      await page.evaluate(() => { apps[0] = start(document); });
      await draws(page.locator('section').getByTestId('fixed'), 48);
      expect(await sheets()).toEqual([1, 1]);
      await page.evaluate(() => apps[0].destroy());
      expect(await sheets()).toEqual([0, 1]);
      await draws(inside, 48);
      await page.evaluate(() => apps[1].destroy());
      expect(await sheets()).toEqual([0, 0]);
      await page.evaluate(() => [document, frame.contentDocument].forEach(doc => doc.querySelector('section').remove()));
    }
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
  }
}, 60_000);

test('fonts need no head, and a mount that throws leaves none', async () => {
  const store = serve(brands, []), {page, errors} = await open(store);
  try {
    const threw = await page.evaluate(async address => {
      document.head.remove();
      const {mount} = await import(address), host = document.querySelector('main'), Observer = MutationObserver;
      window.MutationObserver = class { constructor() { throw Error('no observer'); } };
      try { mount(host, {shadow: false}); } catch (error) { return error.message; } finally {
        window.MutationObserver = Observer;
        host.replaceChildren();
        window.start = () => { window.app = mount(host); };
      }
    }, new URL(encodeURI(SECOND) + 'index.js', store.url).href);
    expect(threw).toBe('no observer');
    const faces = () => page.evaluate(() => document.fonts.size);
    expect(await faces()).toBe(0);
    await page.evaluate(() => start());
    await draws(page.getByTestId('fixed'), 48);
    await page.evaluate(() => app.destroy());
    expect(await faces()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
  }
}, 60_000);

test('an app from a script without an address keeps the root of the page', async () => {
  const asked = [], server = serve({'/': sites[FIRST]}, asked);
  const {page, errors, shows} = await open(server, {photos: true});
  try {
    await page.evaluate(async () => {
      const script = await (await fetch('/index.js')).blob();
      const address = URL.createObjectURL(new Blob([script], {type: 'text/javascript'}));
      (await import(address)).mount(document.querySelector('main'));
    });
    await shows(page.getByTestId('hero'), '255,0,0');
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60_000);

/** Runs `use` in a page beside the apps of `names`. */
async function beside(use) {
  const store = serve(names, []), opened = await open(store);
  // No app needs a scroll: WebKit would place a popover by the page as it was before one.
  await opened.page.setViewportSize({width: 1280, height: 1000});
  try {
    await use(opened.page);
    expect(opened.errors).toEqual([]);
  } finally {
    await opened.page.context().close();
    store.stop(true);
  }
}

const style = (item, name) => item.evaluate((node, name) => node.ownerDocument.defaultView.getComputedStyle(node)[name], name);
const box = item => item.evaluate(node => node.getBoundingClientRect().toJSON());

/** Uses each part of an app that the page finds by a name. */
async function works(place, [, label, opacity, colour, pulls]) {
  const at = id => place.getByTestId(id), faded = async id => Number(await style(at(id), 'opacity'));
  for (const id of ['fixed', 'pointed', ...(pulls ? ['pulled'] : [])]) expect([id, (await faded(id)).toFixed(2)]).toEqual([id, opacity.toFixed(2)]);
  await place.getByRole('button', {name: 'Start'}).click();
  await until(async () => await faded('chosen') < 1, 'the chosen animation');
  expect(await faded('chosen')).toBeCloseTo(opacity);
  // Firefox paints no highlight of an embedded app, in a frame or not.
  if (engine !== 'firefox') expect(await pixel(place.page(), at('marked'))).toBe('255,0,255');
  await at('fixed').hover();
  const inks = {red: 'rgb(255, 0, 0)', blue: 'rgb(0, 0, 255)', lime: 'rgb(0, 255, 0)'};
  expect(await style(at('fixed'), 'color')).toBe(inks[colour]);
  expect(await at('field').evaluate(node => {
    const tree = node.getRootNode(), found = tree.getElementById(node.getAttribute('aria-labelledby'));
    return [found.textContent, tree.querySelectorAll(`[id="${node.id}"]`).length];
  })).toEqual([label, 1]);
  await at('anchor').click();
  await at('menu').getByText(`Menu of ${label}`).waitFor();
  const [anchor, menu] = [await box(at('anchor')), await box(at('menu'))];
  expect(Math.abs(menu.top - anchor.bottom)).toBeLessThan(2);
  await at('anchor').click();
  await at('menu').waitFor({state: 'hidden'});
  await place.getByRole('button', {name: 'Open'}).click();
  await at('panel').getByRole('button', {name: 'Close'}).click();
  await at('said').getByText('closed').waitFor();
  // The dialog stays for its exit, which holds the opacity of this app.
  await until(async () => await faded('panel') < 1, 'the exit');
  expect(await faded('panel')).toBeCloseTo(opacity);
  await at('panel').evaluate(node => node.getAnimations().forEach(animation => animation.finish()));
  await at('panel').waitFor({state: 'hidden'});
}

test('two versions of an app and another app share a page without a shadow root', () => beside(async page => {
  await page.evaluate(async names => {
    for (const name of names) {
      // The page can join its host to the document later.
      const host = document.createElement('section');
      (await import(`/${name}/index.js`)).mount(host, {shadow: false});
      document.body.append(host);
    }
  }, versions.map(([name]) => name));
  const ids = await page.locator('[id]').evaluateAll(all => all.map(node => node.id));
  expect(new Set(ids).size).toBe(ids.length);
  expect(ids.length).toBe(4 * versions.length);
  for (const [i, version] of versions.entries()) await works(page.locator('section').nth(i), version);
}), 60_000);

// `inside` puts the host into a shadow root that the frame's page made.
const mounts = [true, false].flatMap(inside => [true, false].map(shadow => ({inside, shadow})));
test.each(mounts)('an app stands in a frame: %o', ({inside, shadow}) => beside(async page => {
  await page.evaluate(async ([name, inside, shadow]) => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    frame.width = frame.height = 400;
    const doc = frame.contentDocument;
    const start = async name => {
      const place = doc.body.appendChild(doc.createElement('section')), host = doc.createElement('div');
      (inside ? place.attachShadow({mode: 'open'}) : place).append(host);
      (await import(`/${name}/index.js`)).mount(host, {shadow});
      return host;
    };
    window.hosts = [await start(name), await start('fits')];
  }, [versions[0][0], inside, shadow]);
  const frame = page.frameLocator('iframe');
  await works(frame.locator('section').first(), versions[0]);
  const shown = id => frame.getByTestId(id).evaluate(node => node.getClientRects().length);
  expect([await shown('wide'), await shown('narrow')]).toEqual([0, 1]);
  // Without a shadow root of its own, the app's sheet stands in the tree that holds the host.
  if (!shadow) expect(await page.evaluate(() => hosts.map(host => {
    const tree = host.getRootNode();
    return [...(tree.head ?? tree).children].filter(node => node.matches('style[data-exact-scope]')).length;
  }))).toEqual(inside ? [1, 1] : [2, 2]);
}), 60_000);

// The address is that of the page, and so are its events.
test.each(['hash', 'document'])('an app in a frame follows the %s of its page', history => beside(async page => {
  if (history === 'document') await page.evaluate(() => window.history.replaceState(null, '', '/'));
  await page.evaluate(async name => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    frame.width = frame.height = 400;
    (await import(`/${name}/index.js`)).mount(frame.contentDocument.body).navigate('/detail');
  }, history);
  const frame = page.frameLocator('iframe');
  await frame.getByText('Detail page').waitFor();
  expect(page.url()).toEndWith(history === 'hash' ? '/shop/item#/detail' : '/detail');
  await page.evaluate(() => window.history.back());
  await frame.getByText('Home page').waitFor();
}), 60_000);

test('a drawing and its custom label use the frame’s scale and element registry', () => beside(async page => {
  await page.evaluate(async () => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    // Give the two documents different answers even on a screen of the same scale.
    Object.defineProperty(frame.contentWindow, 'devicePixelRatio', {value: 2});
    Object.defineProperty(frame.contentDocument, 'visibilityState', {value: 'hidden'});
    (await import('/drawing/index.js')).mount(frame.contentDocument.body);
  });
  const app = page.frameLocator('iframe'), canvas = app.locator('canvas');
  const label = app.locator('drawing-label');
  await app.getByText(/Visible|Hidden/).waitFor();
  await until(() => canvas.evaluate(node => node.hasAttribute('width')), 'first drawing');
  expect(await canvas.evaluate(node => node.width)).toBe(80);
  expect(await page.evaluate(() => [frames[0], window].map(win => !!win.customElements.get('drawing-label')))).toEqual([true, false]);
  expect(await label.textContent()).toBe('Hidden');
}), 60_000);

test('a right-to-left swipe yields at the leading edge of its frame', () => beside(async page => {
  await page.evaluate(async () => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    frame.style.cssText = 'width:320px;border:0';
    const {body} = frame.contentDocument;
    body.style.margin = 0;
    (await import('/swipe/index.js')).mount(body);
  });
  const card = page.frameLocator('iframe').getByTestId('swipe');
  await card.evaluate(async node => { while (!node.$gestureDetach) await new Promise(requestAnimationFrame); });
  for (const [inset, count] of [[20, '0'], [21, '1']]) {
    const {x, y, width} = await card.boundingBox();
    const start = x + width - inset;
    await page.mouse.move(start, y + 30);
    await page.mouse.down();
    for (const dx of [10, 80, 180]) await page.mouse.move(start - dx, y + 30);
    await page.mouse.up();
    expect(await card.textContent()).toBe(count);
  }
}), 60_000);

test('a photo drag and a tap on a scaled box read the styles and matrices of their frame', () => beside(async page => {
  await page.evaluate(async () => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    frame.height = 300;
    (await import('/tap/index.js')).mount(frame.contentDocument.body);
  });
  const app = page.frameLocator('iframe'), card = app.getByTestId('tap');
  await card.evaluate(async node => {
    node.style.cssText += ';transform-origin:0 0;transform:scale(.5)';
    while (!node.$gestureDetach) await new Promise(requestAnimationFrame);
  });
  // Both windows give the same numbers, so those of the importing page refuse to.
  await page.evaluate(() => {
    for (const name of ['getComputedStyle', 'DOMMatrix', 'DOMPoint']) window[name] = function () { throw new Error(`${name} of the importing page`); };
  });
  const {x, y} = await card.boundingBox();
  await page.mouse.dblclick(x + 50, y + 20);
  await until(async () => await app.getByTestId('across').textContent() !== '0', 'the tap');
  expect(Number(await app.getByTestId('across').textContent())).toBeCloseTo(100, 1);
  const photo = app.getByTestId('photo');
  await photo.hover();
  const start = await photo.boundingBox();
  await page.mouse.down();
  await page.mouse.move(start.x + 120, start.y + 40);
  await page.mouse.move(start.x + 140, start.y + 40);
  expect((await photo.boundingBox()).x - start.x).toBeCloseTo(20);
  await page.mouse.up();
}), 60_000);

test('an app in a frame uses the window of the frame', () => beside(async page => {
  await page.setViewportSize({width: 1280, height: 500});
  await page.evaluate(async () => {
    window.history.replaceState(null, '', '/');
    document.body.style.margin = 0;
    window.frame = document.body.appendChild(document.createElement('iframe'));
    // The frame is taller than the page's window, which no keyboard makes smaller.
    frame.style.cssText = 'width:400px;height:800px;border:0;display:block;margin-top:100px';
    document.body.append(Object.assign(document.createElement('div'), {style: 'height:5000px'}));
    scrollTo(0, 60);
    const {body} = frame.contentDocument;
    body.style.margin = 0;
    body.innerHTML = '<h1 style="margin:0;height:500px">Around</h1><div></div>';
    (await import('/windowed/index.js')).mount(body.lastChild);
  });
  const at = async wanted => {
    let seen;
    const look = () => page.evaluate(() => [frame.contentWindow.scrollY, scrollY]);
    await until(async () => (seen = await look()).join() === wanted.join(), 'offsets').catch(() => {});
    expect(seen).toEqual(wanted);
  };
  const app = page.frameLocator('iframe');
  // The app begins 500 pixels down.
  await at([800, 60]);
  await app.getByRole('button', {name: 'Further'}).click();
  await at([1200, 60]);
  await app.getByText('none 0', {exact: true}).waitFor();

  const card = app.getByTestId('card');
  await card.evaluate(async node => { while (!node.$gestureDetach) await new Promise(requestAnimationFrame); });
  const {x, y} = await card.boundingBox();
  await page.mouse.move(x + 60, y + 5);
  await page.mouse.down();
  for (const dy of [12, 24, 36]) await page.mouse.move(x + 60, y + 5 + dy);
  await page.mouse.up();
  expect(await card.evaluate(node => node.getAnimations().length)).toBe(1);
  // Reduce Motion lands the spring, and that is its end.
  await page.emulateMedia({reducedMotion: 'reduce'});
  await app.getByText('ended 0', {exact: true}).waitFor();
}), 60_000);

/** Mounts the app of `parts` twice, in the page or a `frame` of it, and runs `use` with both places. Its folder is on another origin or the page's `own`. */
async function elsewhere(name, shadow, use, {own, frame, before, ...options} = {}) {
  const asked = [], stray = [], store = serve({[SECOND]: parts[name]}, asked), host = own ? store : serve({}, stray);
  const opened = await open(host, options);
  try {
    if (before) await opened.page.evaluate(before);
    await opened.page.evaluate(async ([address, shadow, frame]) => {
      const {mount} = await import(address), places = document.querySelectorAll('main');
      if (frame) document.body.appendChild(document.createElement('iframe')).contentDocument.body.append(...places);
      window.apps = [...places].map(place => mount(place, {shadow}));
    }, [new URL(encodeURI(SECOND) + 'index.js', store.url).href, shadow, frame]);
    const tree = frame ? opened.page.frameLocator('iframe') : opened.page;
    await use({...opened, places: [0, 1].map(i => tree.locator('main').nth(i))});
    expect([...asked, ...stray].filter(path => !path.startsWith(SECOND) && path !== '/favicon.ico')).toEqual([]);
    expect(opened.errors).toEqual([]);
  } finally {
    await opened.page.context().close();
    store.stop(true);
    host.stop(true);
  }
}

test.each([true, false])('an app speaks the language of its reader from another origin, shadow root: %p', shadow =>
  elsewhere('spoken', shadow, async ({places}) => {
    for (const place of places) {
      await place.getByText('Guten Tag', {exact: true}).waitFor();
      expect(await place.getByTestId('only').textContent()).toBe('Only English');
      expect(await place.getByTestId('hello').evaluate(node => node.closest('[lang]').lang)).toBe('de');
    }
  }, {locale: 'de-AT'}), 60_000);

test.each([['played', false, false], ['played', false, true], ['late', false, false], ['played', true, false], ['older', true, false]])('a game draws and takes input: %s, on the origin of the page: %p, in a frame: %p', (name, own, frame) =>
  elsewhere(name, true, async ({page, places, shows}) => {
    for (const [i, place] of places.entries()) {
      await shows(place.getByTestId('canvas'), '255,0,0');
      await place.getByTestId('canvas').click();
      await place.getByText('1', {exact: true}).waitFor();
      await shows(place.getByTestId('canvas'), '0,0,255');
      await page.evaluate(i => apps[i].destroy(), i);
    }
  }, {own, frame}), 60_000);

test.each(['leaves the page', 'throws', 'ends later'])('a game from another origin keeps no address of a worker: its mount %s', how =>
  elsewhere('leaving', true, async ({page}) => {
    const addresses = () => page.evaluate(() => [made.length, made.filter(address => !gone.has(address)).length]);
    await page.waitForFunction(count => made.length === count, how === 'ends later' ? 4 : 2);
    if (how === 'ends later') await page.evaluate(() => apps.forEach(app => app.destroy()));
    // The app handles the end of `mount` in the same turn or the next ones.
    await until(async () => (await addresses())[1] === 0, 'addresses').catch(() => {});
    expect((await addresses())[1]).toBe(0);
  }, {before: `(() => {
    window.made = [];
    window.gone = new Set();
    const {createObjectURL, revokeObjectURL} = URL;
    URL.createObjectURL = part => { const address = createObjectURL.call(URL, part); made.push(address); return address; };
    URL.revokeObjectURL = address => { gone.add(address); revokeObjectURL.call(URL, address); };
    window.amid = ${{'leaves the page': '() => apps.forEach(app => app.destroy())', throws: "() => { throw Error('no game'); }", 'ends later': '() => {}'}[how]};
  })()`}), 60_000);

test.each([['marked', true], ['marked', false], ['written', true], ['written', false]])('the decorations of an app show, and leave with it: %s, shadow root: %p', (name, shadow) =>
  elsewhere(name, shadow, async ({page, places, shows}) => {
    for (const place of places) await shows(place.getByTestId(name), '255,0,255');
    // WebKit forgets what a script wrote on a range that only the registry holds.
    await page.requestGC();
    // The marks of one mount end with it, and the other mount keeps its own.
    const marks = () => page.evaluate(() => [...CSS.highlights].reduce((sum, [name, highlight]) => name === 'found' ? sum : sum + highlight.size, 0));
    // The page marks text of the app too, under a name of its own.
    await places[0].getByTestId(name).evaluate(node => {
      const range = document.createRange();
      range.selectNodeContents(node.parentNode);
      CSS.highlights.set('found', new Highlight(range));
    });
    const both = await marks();
    expect(both).toBeGreaterThan(0);
    await page.evaluate(() => apps[0].destroy());
    expect(await marks()).toBe(both / 2);
    await shows(places[1].getByTestId(name), '255,0,255');
    await page.evaluate(() => apps[1].destroy());
    expect(await marks()).toBe(0);
    expect(await page.evaluate(() => CSS.highlights.get('found').size)).toBe(1);
  }), 60_000);

test.each([true, false])('an app keeps the name of an anchor that it places nothing by, shadow root: %p', shadow =>
  elsewhere('anchored', shadow, async ({page, places}) => {
    await page.evaluate(() => {
      const button = Object.assign(document.createElement('button'), {textContent: 'Page', style: 'position:absolute;left:400px;top:300px;width:50px;height:20px;anchor-name:--menu'});
      const menu = Object.assign(document.createElement('div'), {id: 'menu', style: 'position:absolute;position-anchor:--menu;left:anchor(left);top:anchor(bottom);width:10px;height:10px'});
      document.body.prepend(button);
      document.body.append(menu);
    });
    await places[0].getByTestId('own').waitFor();
    const {left, top} = await box(page.locator('#menu'));
    expect([left, top]).toEqual([400, 320]);
  }), 60_000);
