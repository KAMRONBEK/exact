/** Pictures in a format that only a module of the app reads. */
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {scriptIn, until, webPublisher} from './support/browser.mjs';

// `DOT`, a colour, the decoded size and the original size. A file that ends early is damaged.
const dot = (rgb, size = [2, 1], natural = size) => Buffer.from([...Buffer.from('DOT'), ...rgb, ...size, ...natural]);
const BLUE = [0, 0, 255], GREEN = [0, 128, 0];
const decoder = `import address from './noop.wasm';
let ready;
export async function decode(file) {
  if (String.fromCharCode(...file.subarray(0, 3)) !== 'DOT') return null;
  await (ready ??= WebAssembly.instantiateStreaming(fetch(new URL(address, import.meta.url))));
  if (file.length < 10) throw new Error('the dot ends early');
  const [r, g, b, width, height, across, down] = file.subarray(3);
  const data = new Uint8Array(width * height * 4).map((_, i) => [r, g, b, 255][i % 4]);
  const natural = {width: across, height: down};
  // A green picture comes as an ImageBitmap.
  if (g) return Object.assign(await createImageBitmap(new ImageData(new Uint8ClampedArray(data), width, height)), {natural});
  return {width, height, data, natural};
}`;
const contract = `use name from "local/dots"
component App:
  resource label = name() as shape string else empty()
  state source = "/photos/blue.dot"
  state log = ""
  action loaded(e: ImageLoadEvent):
    log = \`\${log}\${e.naturalWidth}x\${e.naturalHeight} \`
  action failed(reason: string):
    log = \`\${log}\${reason} \`
  action change(to: string):
    source = to
  action receive(files: Picked[]):
    match first(files)
      case some(file)
        source = file.path
      case none
  view:
    column align-items="start":
      image source alt="Blue dot" width=100 height=100 object-fit="contain" load=loaded error=failed testId="photo"
      image "assets/green.dot" alt="Packaged" testId="packaged"
      input id="files" aria-label="Files" type="file" change=receive
      button "Blue" press=change("/photos/blue.dot")
      button "Damaged" press=change("/photos/damaged.dot")
      button "Unknown" press=change("/photos/unknown.dot")
      button "Missing" press=change("/photos/missing.dot")
      button "Large" press=change("/photos/large.dot")
      button "Reduced" press=change("/photos/reduced.dot")
      button "Empty" press=change("/photos/empty.dot")
      button "Plain" press=change("/photos/plain.svg")
      text log testId="log"
      text label
`;
const single = contract.replace(/.*green\.dot.*\n/, '');
const readable = single.replace('/photos/blue.dot', '/photos/plain.svg');
const standIn = source => source.replace(/(image source.*) testId/, '$1 placeholder="/photos/plain.svg" fadeDuration=100 testId');
const files = {
  'app.json': JSON.stringify({app: {name: 'Dots', id: 'org.example.dots'}, modules: ['app-sources'], packages: ['local/dots'],
    host: {web: {csp: {'connect-src': ['https://api.example'], 'img-src': ['https://photos.example']}}}}),
  'app.contract': contract,
  'app.ts': `export const pickFiles = (files: File[]) => files.map(f => ({path: URL.createObjectURL(f), name: f.name, type: f.type, size: f.size}));`,
  'assets/green.dot': dot(GREEN, [2, 2], [40, 40]),
  'modules/dots/module.contract': 'module:\n  read name() -> string\n',
  'modules/dots/web/index.mjs': `export const name = () => 'Dots';`,
  'modules/dots/web/image-decoder.mjs': decoder,
  'modules/dots/web/noop.wasm': Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]),
};
const photos = {
  blue: dot(BLUE), damaged: Buffer.from('DOT'), panic: dot(BLUE, [255, 1]), unknown: Buffer.from('????'), reduced: dot(BLUE, [2, 1], [80, 40]),
  large: Buffer.alloc((8 << 20) + 1, 'DOT'),
  one: dot(BLUE, [2, 2]), two: dot(BLUE, [2, 2]), three: dot(BLUE, [2, 2]), vast: dot(BLUE, [3, 3]),
  album: Buffer.from('{"name":"Lakes"}'),
  plain: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><path fill="red" d="M0 0h8v4H0z"/></svg>'),
};
const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
let root, browser;
beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-image-decoder-'));
  copyFileSync('rust-toolchain.toml', join(root, 'rust-toolchain.toml'));
  browser = await suiteBrowser(engine);
}, 120_000);
afterAll(async () => {
  await browser?.close();
  if (root) rmSync(root, {recursive: true, force: true});
});

function publish(name, changes = {}, ...flags) {
  const app = join(root, name), site = join(root, name + '-site' + flags.join(''));
  for (const [file, bytes] of Object.entries({...files, ...changes})) {
    if (bytes == null) continue;
    mkdirSync(dirname(join(app, file)), {recursive: true});
    writeFileSync(join(app, file), bytes);
  }
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--json', ...flags]);
  if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
  writeFileSync(site + '.json', build.stdout);
  return site;
}

/** Serves the site under its own policy, and the photos beside it. */
async function open(site, setup, options) {
  const serve = staticPublication(site), asked = [], {found: {policy}} = await serve('/');
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
    const {pathname} = new URL(request.url);
    asked.push(pathname);
    const [, photo] = /^\/photos\/(\w+)\./.exec(pathname) ?? [];
    if (!photo) {
      const {found} = await serve(pathname);
      if (!found) return new Response(null, {status: 404});
      const headers = {'content-type': pathname === '/' ? 'text/html; charset=utf-8' : Bun.file(pathname).type};
      if (found.policy) headers['content-security-policy'] = found.policy;
      return new Response(found.body, {headers});
    }
    if (photo === 'empty') return new Response(null, {status: 204});
    const type = photo === 'plain' ? 'image/svg+xml' : 'application/octet-stream';
    return new Response(photos[photo], {status: photos[photo] ? 200 : 404, headers: {'content-type': type}});
  }});
  const page = await browser.newPage(options), logs = [];
  page.setDefaultTimeout(10_000);
  page.on('console', message => logs.push(message.text()));
  page.on('pageerror', error => logs.push('pageerror ' + error.message));
  await setup?.(page);
  await page.goto(server.url.href);
  const log = async wanted => {
    let seen;
    await until(async () => (seen = await page.getByTestId('log').textContent()).trim() === wanted, 'log').catch(() => {});
    // An event that came twice adds to the text by the next frames.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    seen = await page.getByTestId('log').textContent();
    expect(seen.trim()).toBe(wanted);
  };
  /** The colours at these points of the photo's box. */
  const colours = async (id, points) => {
    const source = (await page.getByTestId(id).screenshot()).toString('base64');
    return page.evaluate(async ({source, points}) => {
      const shot = new Image();
      shot.src = 'data:image/png;base64,' + source;
      await shot.decode();
      const canvas = document.createElement('canvas');
      [canvas.width, canvas.height] = [shot.width, shot.height];
      const pen = canvas.getContext('2d');
      pen.drawImage(shot, 0, 0);
      return points.map(([x, y]) => [...pen.getImageData(x, y, 1, 1).data].slice(0, 3));
    }, {source, points});
  };
  const press = name => page.getByRole('button', {name}).click();
  return {page, policy, logs, asked, log, colours, press, async close() { await page.context().close(); server.stop(true); }};
}

test.each([['release'], ['development', '--dev']])('a module decodes the pictures that the browser cannot read, in %s', async (name, ...flags) => {
  const site = publish(name, {}, ...flags);
  const {page, policy, logs, asked, log, colours, press, close} = await open(site);
  try {
    expect(policy).toContain("worker-src 'self'");
    expect(policy).not.toContain("'wasm-unsafe-eval'");
    expect(policy).toContain("connect-src 'self' https://api.example https://photos.example blob:");
    expect(policy.split('; ')).toContain("img-src 'self' data: https://photos.example blob:");
    await log('2x1');
    // `contain` leaves the box above and below a picture of two by one white.
    expect(await colours('photo', [[50, 50], [2, 50], [50, 10]])).toEqual([BLUE, BLUE, [255, 255, 255]]);
    await page.getByRole('img', {name: 'Blue dot'}).waitFor();
    // The packaged one has the size of its original.
    await until(async () => page.getByTestId('packaged').evaluate(image => image.srcset && image.complete), 'packaged picture');
    expect(await page.getByTestId('packaged').evaluate(image => [image.naturalWidth, image.naturalHeight, image.clientWidth, image.clientHeight])).toEqual([40, 40, 40, 40]);
    expect(await colours('packaged', [[20, 20]])).toEqual([GREEN]);

    await press('Reduced');
    await log('2x1 80x40');
    // The old picture leaves with its address, and a picture that the browser reads needs no decoder.
    await press('Plain');
    await log('2x1 80x40 8x4');
    expect(await colours('photo', [[50, 50]])).toEqual([[255, 0, 0]]);

    await page.getByLabel('Files').setInputFiles({name: 'mine.dot', mimeType: '', buffer: dot(BLUE, [4, 4])});
    await log('2x1 80x40 8x4 4x4');
    expect(await colours('photo', [[50, 10]])).toEqual([BLUE]);
    expect(asked.filter(path => path.startsWith('/exact-pkg/image-decoder/') && path.endsWith('.mjs'))).toHaveLength(1);

    let told = '2x1 80x40 8x4 4x4';
    for (const [button, reason] of [['Damaged', 'the dot ends early'], ['Unknown', 'no decoder of the app reads this format'],
      ['Missing', 'HTTP 404'], ['Empty', 'the file is empty'], ['Large', 'the file is larger than 8 MiB']]) {
      await press(button);
      await log(told += ' error');
      expect(logs.filter(line => line.startsWith('exact: ')).at(-1)).toEndWith(reason);
    }
    // A failure does not stop the decoder.
    await press('Reduced');
    await log(told + ' 80x40');
    expect(logs.filter(line => line.startsWith('pageerror') || /security policy/i.test(line))).toEqual([]);
  } finally {
    await close();
  }
}, 60_000);

test('a stand-in waits for the decoder and fades to its picture', async () => {
  const source = standIn(single);
  const {page, log, colours, asked, press, close} = await open(publish('stand-in', {'app.contract': source}));
  try {
    await log('2x1');
    await page.waitForFunction(() => !document.querySelector('[data-testid=photo]').getAnimations().length);
    expect(await colours('photo', [[50, 50], [50, 10]])).toEqual([BLUE, [255, 255, 255]]);
    const photo = page.getByTestId('photo');
    await photo.evaluate(image => image.removeAttribute('src'));
    expect(await photo.evaluate(i => [i.complete, i.srcset, i.sizes, i.getAnimations().length])).toEqual([true, '', '', 0]);
    await press('Plain');
    await log('2x1 8x4');
    expect(asked).not.toContain('/1x');
  } finally {
    await close();
  }
}, 60_000);

/** Starts the wait of the photo again between the browser's refusal and the decoder, and makes every picture late enough to fade. */
function gap() {
  window.gaps = 0;
  let late = 0;
  const now = performance.now.bind(performance);
  performance.now = () => now() + late;
  document.addEventListener('load', () => { late += 50; }, true);
  // The window hears the event before the decoder. The mutation starts the wait again before the next listener.
  addEventListener('error', ({target, isTrusted}) => {
    if (!isTrusted || target.dataset?.testid !== 'photo' || !target.complete || target.naturalWidth) return;
    gaps++;
    target.dataset.exactImageFade = target.dataset.exactImageFade;
  }, true);
}

test.each([
  ['gives way to the picture', 'Reduced', '80x40', BLUE],
  ['stays when no decoder reads the picture', 'Damaged', 'error', [255, 0, 0]],
])('a stand-in that starts between the refusal and its event %s', async (name, button, told, wanted) => {
  const site = publish('gap-' + button, {'app.contract': standIn(single)});
  const {page, log, colours, press, close} = await open(site, page => page.addInitScript(gap));
  const left = () => page.getByTestId('photo').evaluate(image => image.getAnimations().length);
  try {
    await log('2x1');
    await until(async () => !await left(), 'picture');
    expect(await colours('photo', [[50, 50], [50, 10]])).toEqual([BLUE, [255, 255, 255]]);
    await press(button);
    await log('2x1 ' + told);
    expect(await page.evaluate(() => gaps)).toBeGreaterThan(0);
    await until(async () => (await colours('photo', [[50, 50]]))[0].join() === wanted.join(), 'last picture');
    if (told !== 'error') await until(async () => !await left(), 'end of the fade');
  } finally {
    await close();
  }
}, 60_000);

test('a picture that a decoder reads late fades in at its own size', async () => {
  // Without a declared size the box is the picture's, and the stand-in is 8 by 4.
  const source = standIn(readable).replace('width=100 height=100 ', '').replace('fadeDuration=100', 'fadeDuration=100000');
  const {page, log, colours, press, close} = await open(publish('late-size', {'app.contract': source}), page => page.addInitScript(gap));
  const photo = page.getByTestId('photo');
  const fade = act => until(() => photo.evaluate((image, act) => {
    const fade = image.getAnimations().find(animation => animation.effect.getTiming().duration === 100000);
    if (!fade) return false;
    if (act === 'finish') fade.finish();
    else {
      fade.pause();
      fade.currentTime = 50000;
    }
    return true;
  }, act), act);
  const size = () => photo.evaluate(image => [image.clientWidth, image.clientHeight]);
  try {
    await log('8x4');
    await press('Reduced');
    await log('8x4 80x40');
    expect(await page.evaluate(() => gaps)).toBe(1);
    // Firefox does not blend two pictures.
    if (engine !== 'firefox') {
      await fade('pause');
      expect(await size()).toEqual([80, 40]);
      // Half of the red stand-in and half of the blue picture.
      expect(await colours('photo', [[40, 20]])).toEqual([[128, 0, 128]]);
      await fade('finish');
    }
    await until(() => photo.evaluate(image => !image.getAnimations().length), 'end of the fade');
    expect(await size()).toEqual([80, 40]);
    expect(await colours('photo', [[40, 20]])).toEqual([BLUE]);
  } finally {
    await close();
  }
}, 60_000);

test('only a page with a picture that needs the decoder loads it', async () => {
  const withDecoder = publish('readable', {'app.contract': readable});
  const {asked, log, close} = await open(withDecoder);
  try {
    await log('8x4');
    expect(asked.filter(path => path.includes('image-decoder') || path.endsWith('.wasm'))).toEqual([]);
  } finally {
    await close();
  }
  // Without the decoder, and without an image, a page keeps its bytes.
  const html = site => readFileSync(join(site, 'index.html'), 'utf8');
  expect(html(withDecoder)).toContain('device-pixel-content-box');
  const without = publish('without', {'app.contract': readable, 'modules/dots/web/image-decoder.mjs': null});
  expect(html(without)).not.toContain('device-pixel-content-box');
  const refused = await open(publish('refused', {'modules/dots/web/image-decoder.mjs': null}));
  try {
    await refused.log('error');
    expect(refused.policy).toContain("worker-src 'none'");
  } finally {
    await refused.close();
  }
  const fixed = readable.replace(/  action loaded[^]*?\n  action failed/, '  action failed');
  const bare = publish('bare', {'app.contract': fixed.replace(/.*image source.*\n/, '')});
  expect(html(bare)).not.toContain('device-pixel-content-box');
  expect(scriptIn(bare, 'exact-pkg/image-decoder/**')).toBeUndefined();
  const template = publish('template', {
    'app.json': JSON.stringify({...JSON.parse(files['app.json']), web_image_templates: {stamp: 'assets/stamp.svg'}}),
    'app.contract': fixed.replace(/image source.*/, 'image "stamp" alt="Stamp" width=32 height=16'),
    'assets/stamp.svg': photos.plain,
  });
  expect(html(template)).toContain('<svg');
  expect(html(template)).not.toContain('<img ');
  expect(scriptIn(template, 'exact-pkg/image-decoder/**')).toBeUndefined();
  expect((await staticPublication(template)('/')).found.policy).toContain("worker-src 'none'");
}, 60_000);

const stuck = decoder.replace("throw new Error('the dot ends early')", "return fetch('/reading').then(() => new Promise(() => {}))");

test.each(['embed', 'fragment'])('the decoder loads in a shadow root with --%s', async kind => {
  const embed = kind === 'embed', errors = [];
  const changes = {'app.contract': single, 'modules/dots/web/image-decoder.mjs': stuck};
  const flags = embed ? ['--embed'] : ['--fragment', 'part'];
  const site = publish(kind, changes, ...flags), asked = [];
  const host = embed ? '<main></main>' : `<div id="part"><template shadowrootmode="open">${readFileSync(join(site, 'index.html'))}</template></div>`;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
    const {pathname} = new URL(request.url);
    asked.push(pathname);
    if (pathname === '/embed/') return new Response('<!doctype html>' + host, {headers: {'content-type': 'text/html'}});
    if (pathname.startsWith('/photos/')) return new Response(pathname.endsWith('damaged.dot') ? photos.damaged : photos.blue);
    if (!pathname.startsWith('/embed/')) return new Response(null, {status: 404});
    return new Response(Bun.file(join(site, pathname.slice('/embed'.length))));
  }});
  const page = await browser.newPage();
  page.setDefaultTimeout(10_000);
  try {
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(server.url.href + 'embed/');
    if (embed) await page.evaluate(async () => { window.app = (await import('./index.js')).mount(document.querySelector('main')); });
    await page.getByTestId('log').filter({hasText: '2x1'}).waitFor();
    expect(asked.some(path => path.startsWith('/embed/exact-pkg/image-decoder/'))).toBe(true);
    if (embed) {
      await page.getByRole('button', {name: 'Damaged'}).click();
      await until(() => asked.includes('/reading'), 'decoder started');
      const photo = await page.getByTestId('photo').elementHandle();
      await page.evaluate(() => window.app.destroy());
      await photo.waitForElementState('hidden');
      expect(await photo.evaluate(i => Object.hasOwn(i, 'complete'))).toBe(false);
    }
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60_000);

/** Serves files below a folder to pages of every origin, as a store of versions does. */
const store = folders => Bun.serve({hostname: '127.0.0.1', port: 0, fetch(request) {
  const {pathname} = new URL(request.url);
  const folder = Object.keys(folders).find(folder => pathname.startsWith(folder));
  const file = folder && Bun.file(join(folders[folder], pathname.slice(folder.length)));
  if (pathname.startsWith('/photos/')) return new Response(photos.blue);
  if (pathname === '/shop/item') return new Response('<!doctype html><main></main><main></main>', {headers: {'content-type': 'text/html'}});
  return folder ? new Response(file, {headers: {'access-control-allow-origin': '*'}}) : new Response(null, {status: 404});
}});

test.each(['its own origin', 'another origin'])('apps embedded from versioned folders of %s find their own modules', async place => {
  const lazy = `import {moduleURL} from 'exact:modules';
    export const name = async () => (await import('./title.mjs')).title + ' ' + await (await fetch(moduleURL('edition.txt'))).text();`;
  const folders = {
    '/apps/dots/v1/': publish('version-1', {}, '--embed'),
    '/apps/dots/v2/': publish('version-2', {'app.contract': single, 'modules/dots/web/index.mjs': lazy,
      'modules/dots/web/title.mjs': `export const title = 'More dots';`, 'modules/web/edition.txt': 'two'}, '--embed'),
  };
  const host = store(folders), other = store(folders), page = await browser.newPage(), errors = [];
  const base = (place === 'another origin' ? other : host).url.href;
  page.setDefaultTimeout(10_000);
  page.on('console', message => message.type() === 'error' && errors.push(message.text()));
  page.on('pageerror', error => errors.push(error.message));
  await page.addInitScript(() => {
    const {createObjectURL, revokeObjectURL} = URL;
    window.addresses = new Set();
    URL.createObjectURL = blob => { const url = createObjectURL(blob); addresses.add(url); return url; };
    URL.revokeObjectURL = url => { revokeObjectURL(url); addresses.delete(url); };
  });
  try {
    // While a route stands, WebKit reads a worker's address only after the constructor has returned.
    await page.route('https://elsewhere.example/**', route => route.abort());
    await page.goto(host.url.href + 'shop/item');
    await page.evaluate(async base => {
      const hosts = document.querySelectorAll('main');
      window.apps = [];
      for (const i of [0, 1]) apps.push((await import(`${base}apps/dots/v${i + 1}/index.js`)).mount(hosts[i]));
    }, base);
    for (const [i, label] of ['Dots', 'More dots two'].entries()) {
      const app = page.locator('main').nth(i);
      await app.getByText(label, {exact: true}).waitFor();
      await app.getByTestId('log').filter({hasText: '2x1'}).waitFor();
    }
    const packaged = page.locator('main').first().getByTestId('packaged');
    await until(() => packaged.evaluate(image => image.complete && image.naturalWidth === 40), 'packaged picture');
    // An app that ends frees the addresses of its pictures and workers.
    expect(await page.evaluate(() => addresses.size)).toBeGreaterThan(0);
    await page.evaluate(() => apps.forEach(app => app.destroy()));
    await until(() => page.evaluate(() => !addresses.size), 'freed addresses');
    expect(errors.filter(text => !text.includes('/photos/'))).toEqual([]);
  } finally {
    await page.context().close();
    host.stop(true);
    other.stop(true);
  }
}, 60_000);

// Fills the box that the page names with a blue picture of 400 by 301, half of it transparent.
const fitting = `export async function decode(file, box) {
  await fetch('/asked/' + box.width + 'x' + box.height);
  if (box.width > 300) throw new Error('too large');
  const scale = Math.min(1, box.width / 400, box.height / 301);
  const width = Math.round(400 * scale), height = Math.round(301 * scale);
  const data = new Uint8Array(width * height * 4).map((_, i) => [0, 0, 255, i < width * height * 2 ? 255 : 0][i % 4]);
  return {width, height, data, natural: {width: 400, height: 301}};
}`;

const resizing = single.replace('  view:', '  state side = 40\n  action size(to: number):\n    side = to\n  view:');

test('images share a picture of the size that the largest one shows', async () => {
  const source = resizing.replace(/image source.*/, `image source alt="Small" width=40 height=40 load=loaded error=failed object-fit="contain" testId="small"
      image source alt="Photo" width=side height=side load=loaded error=failed object-fit="contain" testId="photo"
      button "Larger" press=size(100)
      button "Largest" press=size(200)`);
  const site = publish('shared', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': fitting});
  const {page, asked, log, logs, colours, press, close} = await open(site, null, {deviceScaleFactor: 2});
  const sizes = () => asked.filter(path => path.startsWith('/asked/')).map(path => path.slice(7));
  const shown = () => page.evaluate(() => ['small', 'photo'].map(id => {
    const {srcset, naturalWidth, naturalHeight} = document.querySelector(`[data-testid=${id}]`);
    return [srcset, naturalWidth, naturalHeight];
  }));
  try {
    await log('400x301 400x301');
    expect(sizes()).toEqual(['80x80']);
    const [small, photo] = await shown();
    expect(photo).toEqual([small[0], 400, 301]);
    expect(small[0]).toEndWith(' 80w');
    // The pixels go to the browser as they are.
    expect(await page.evaluate(async url => (await (await fetch(url)).text()).slice(0, 2), small[0].split(' ')[0])).toBe('BM');
    // The box has the picture in its middle, and the lower half is transparent.
    expect(await colours('photo', [[40, 20], [40, 60]])).toEqual([BLUE, [255, 255, 255]]);

    await press('Larger');
    await until(async () => (await shown()).every(([srcset]) => srcset.endsWith(' 200w')), 'larger picture');
    expect(sizes()).toEqual(['80x80', '200x200']);
    expect((await shown())[1]).toEqual((await shown())[0]);
    expect((await shown())[0].slice(1)).toEqual([400, 301]);

    // A larger picture that cannot be read leaves the one that is there.
    await press('Largest');
    await until(() => logs.some(line => line.endsWith('too large')), 'failure');
    expect((await shown())[1][0]).toEndWith(' 200w');
    expect(sizes()).toEqual(['80x80', '200x200', '400x400']);
    expect(asked.filter(path => path === '/photos/blue.dot').length).toBeLessThanOrEqual(3);
    await log('400x301 400x301');
  } finally {
    await close();
  }
}, 60_000);

test('an image that joins while the picture grows gets its one `load`', async () => {
  const source = resizing.replace('state source = "/photos/blue.dot"', 'state source = "/photos/plain.svg"')
    .replace('text log', `image "/photos/blue.dot" alt="Small" width=side height=side object-fit="contain" testId="small"
      button "Blue" press=change("/photos/blue.dot")
      button "Larger" press=size(100)
      text log`);
  const site = publish('joining', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': fitting});
  const {page, log, press, close} = await open(site, page => page.addInitScript(() => {
    const {decode} = HTMLImageElement.prototype, {port1, port2} = new MessageChannel();
    const task = () => new Promise(done => { port1.onmessage = done; port2.postMessage(0); });
    // Lets the larger picture take over once the photo has the small one and before its `load`.
    HTMLImageElement.prototype.decode = async function () {
      await decode.call(this);
      if (this.isConnected) return;
      const photo = document.querySelector('[data-testid=photo]');
      [...document.querySelectorAll('button')].find(button => button.textContent === 'Blue').click();
      while (!photo.srcset || !photo.complete) await task();
      window.joined = photo.srcset;
    };
  }));
  const shown = id => page.getByTestId(id).evaluate(image => image.srcset.split(' ')[1]);
  try {
    await log('8x4');
    await until(async () => await shown('small') === '40w', 'small picture');
    await press('Larger');
    await until(async () => await shown('photo') === '100w', 'larger picture');
    expect(await page.evaluate(() => window.joined)).toEndWith(' 40w');
    await log('8x4 400x301');
  } finally {
    await close();
  }
}, 60_000);

test('a picture that is reduced on one side only still grows', async () => {
  const strip = `export async function decode(file, box) {
    await fetch('/asked/' + box.width + 'x' + box.height);
    const height = Math.min(1000, box.height);
    return {width: 1, height, data: new Uint8Array(height * 4).fill(255), natural: {width: 1, height: 1000}};
  }`;
  const source = resizing.replace('width=100 height=100', 'width=side height=side')
    .replace('text log', 'button "Larger" press=size(200)\n      text log');
  const {asked, log, press, close} = await open(publish('strip', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': strip}));
  try {
    await log('1x1000');
    await press('Larger');
    await until(() => asked.includes('/asked/200x200'), 'larger picture');
    await log('1x1000');
  } finally {
    await close();
  }
}, 60_000);

test('a picture with all its pixels no longer follows its box', async () => {
  const source = resizing.replace('width=100 height=100', 'width=side height=side')
    .replace('text log', 'button "Larger" press=size(400)\n      text log');
  const site = publish('whole', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': fitting.replace('> 300', '> 400')});
  const {page, log, press, close} = await open(site, page => page.addInitScript(() => {
    const {observe, unobserve} = ResizeObserver.prototype;
    window.watched = new Set();
    ResizeObserver.prototype.observe = function (node, ...rest) { observe.call(this, node, ...rest); watched.add(node); };
    ResizeObserver.prototype.unobserve = function (node) { unobserve.call(this, node); watched.delete(node); };
  }));
  const watched = () => page.getByTestId('photo').evaluate(image => [image.srcset.split(' ')[1], window.watched.has(image)]);
  try {
    await log('400x301');
    expect(await watched()).toEqual(['40w', true]);
    await press('Larger');
    await until(async () => (await watched())[0] === '400w', 'whole picture');
    expect(await watched()).toEqual(['400w', false]);
  } finally {
    await close();
  }
}, 60_000);

test('a box over 8192 pixels asks for its picture once', async () => {
  const huge = `export async function decode(file, box) {
    await fetch('/asked/' + box.width + 'x' + box.height);
    return {width: 2, height: 1, data: new Uint8Array(8).fill(255), natural: {width: 20000, height: 10000}};
  }`;
  const source = single.replace('width=100 height=100', 'width=9000 height=4500');
  const {asked, log, press, close} = await open(publish('huge', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': huge}));
  try {
    await log('20000x10000');
    // The decoder reads one picture at a time, so a second request for the first would come before this one.
    await press('Reduced');
    await log('20000x10000 20000x10000');
    expect(asked.filter(path => path.startsWith('/asked/'))).toEqual(['/asked/8192x4500', '/asked/8192x4500']);
  } finally {
    await close();
  }
}, 60_000);

// The worker first reads a small bitmap. These replacements read it as other browsers could.
const reading = change => `const read = createImageBitmap;
globalThis.createImageBitmap = async file => {
  const image = await read(file), pen = new OffscreenCanvas(image.width, image.height).getContext('2d');
  pen.drawImage(image, 0, 0);
  const pixels = pen.getImageData(0, 0, image.width, image.height);
  for (let i = 0; i < pixels.data.length; i += 4) {
    const pixel = pixels.data.subarray(i, i + 4), alpha = pixel[3];
    ${change}
  }
  return read(pixels);
};`;
test.each([
  ['straight alpha', '', 128, 'BM'],
  ['premultiplied alpha', 'if (alpha) for (const c of [0, 1, 2]) pixel[c] = pixel[c] * 255 / alpha;', 128, 'PNG'],
  ['one bit of alpha', 'pixel[3] = alpha && 255;', 128, 'PNG'],
  ['no bitmap', 'throw new Error();', 128, 'PNG'],
  ['no visible pixel', '', 0, 'PNG'],
])('a translucent picture keeps its alpha with %s', async (name, change, alpha, format) => {
  const translucent = `${change && reading(change)}
    export const decode = () => ({width: 2, height: 2, data: new Uint8Array(16).map((_, i) => [0, 0, 255, ${alpha}][i % 4])});`;
  const site = publish(name.replaceAll(' ', '-'), {'app.contract': single, 'modules/dots/web/image-decoder.mjs': translucent});
  const {page, log, colours, close} = await open(site);
  try {
    await log('2x2');
    const start = await page.getByTestId('photo').evaluate(async image => (await (await fetch(image.srcset.split(' ')[0])).text()).slice(0, 4));
    expect(start).toContain(format);
    const [[red, green, blue]] = await colours('photo', [[50, 50]]);
    expect(blue).toBe(255);
    for (const side of [red, green]) expect(Math.abs(side - (255 - alpha))).toBeLessThanOrEqual(1);
  } finally {
    await close();
  }
}, 60_000);

test.each([['width=100 height=80', '100x80'], ['width=100', '100x2048']])('an inline image with %s asks for %s pixels', async (size, asked) => {
  const source = single.replace('column align-items="start"', 'main').replace('width=100 height=100', size);
  const site = publish('inline-' + asked, {'app.contract': source, 'modules/dots/web/image-decoder.mjs': fitting});
  const {asked: requests, log, close} = await open(site);
  try {
    await log('400x301');
    expect(requests.filter(path => path.startsWith('/asked/'))).toEqual(['/asked/' + asked]);
  } finally {
    await close();
  }
}, 60_000);

// The same picture, by the decoder of the module's Rust. The page never calls `name` there, so it can
// name a folder that the web does not have.
const inRust = {
  'modules/dots/web/image-decoder.mjs': `export { decode } from 'exact:rust';`,
  'modules/dots/rust/lib.rs': `use super::api::{picture::{ImageDecoder, Srgb}, Context, NameArgs, Operations};
#[derive(Default)]
pub struct Provider;
impl Operations for Provider {
    fn name(&mut self, context: &Context, _: NameArgs) -> Result<String, String> {
        Ok(context.data_dir()?.display().to_string())
    }
    #[cfg(any(target_os = "linux", windows, target_family = "wasm"))]
    const IMAGE_DECODER: Option<ImageDecoder> = Some(|file, (width, height)| {
        let dot = file.strip_prefix(b"DOT")?;
        if dot.len() < 7 {
            return Some(Err("the dot ends early".into()));
        }
        assert!(dot[3] != 255, "a dot of 255 pixels");
        let scale = (width as f64 / 400.0).min(height as f64 / 300.0).min(1.0);
        let [width, height] = [400.0, 300.0].map(|side: f64| (side * scale).ceil() as u32);
        let rgba = [dot[0], dot[1], dot[2], 255].repeat((width * height) as usize);
        Some(Ok(Srgb { natural: (400, 300), width, height, rgba }))
    });
}
`,
};
const inScript = {'modules/dots/web/image-decoder.mjs': `export async function decode(file, box) {
  if (String.fromCharCode(...file.subarray(0, 3)) !== 'DOT') return null;
  if (file.length < 10) throw new Error('the dot ends early');
  if (file[6] === 255) throw new Error('a dot of 255 pixels');
  const scale = Math.min(1, box.width / 400, box.height / 300), width = Math.ceil(400 * scale), height = Math.ceil(300 * scale);
  const data = new Uint8Array(width * height * 4).map((_, i) => [...file.subarray(3, 6), 255][i % 4]);
  return {width, height, data, natural: {width: 400, height: 300}};
}`};
const answered = `use name from "local/dots"
source photo(id: string, token: string) -> Image:
  origin serving
  url "/photos/{id}.dot?key={token}"
  header "Authorization" "Bearer {token}"

component App:
  resource label = name() as shape string else empty()
  state id = "blue"
  state side = 100
  state token = "one"
  resource shot = photo(id, token) when token != ""
  state loads = 0
  action loaded:
    loads = loads + 1
  action change(to: string):
    id = to
  action size(to: number):
    side = to
  action leave:
    token = ""
  view:
    column align-items="start":
      text (match failure(shot) { case some(x) => \`\${x.code}: \${x.message}\`, case none => \`\${shot.width}x\${shot.height} \${loads}\` }) testId="log"
      if shot.src != "":
        image shot.src alt="Dot" width=side height=side object-fit="contain" load=loaded testId="photo"
      button "Small" press=size(100)
      button "Large" press=size(200)
      button "Damaged" press=change("damaged")
      button "Panic" press=change("panic")
      button "Unknown" press=change("unknown")
      button "Blue" press=change("blue")
      button "Leave" press=leave
      text label
`;
/** Notes the boxes that the page asks its decoders for, and the addresses that live. */
const watched = page => page.addInitScript(() => {
  const {postMessage} = Worker.prototype, {createObjectURL, revokeObjectURL} = URL;
  window.boxes = [];
  window.addresses = new Set();
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message[1]?.width) boxes.push(message[1].width + 'x' + message[1].height);
    return postMessage.call(this, message, ...rest);
  };
  URL.createObjectURL = blob => { const url = createObjectURL(blob); addresses.add(url); return url; };
  URL.revokeObjectURL = url => { revokeObjectURL(url); addresses.delete(url); };
});

test.each([['TypeScript', inScript], ['Rust', inRust]])('a picture that a source answers goes through a decoder in %s', async (language, changes) => {
  const site = publish('answered-' + language, {...changes, 'app.contract': answered});
  const {page, asked, logs, log, colours, press, close} = await open(site, watched);
  const boxes = () => page.evaluate(() => boxes);
  try {
    await log('400x300 1');
    // The resource needs the size of the original, and the image the pixels of its box.
    expect(await boxes()).toEqual(['1x1', '100x100']);
    expect(await colours('photo', [[50, 50], [50, 5]])).toEqual([BLUE, [255, 255, 255]]);
    await press('Large');
    await until(async () => (await boxes()).length === 3, 'larger picture');
    await until(() => page.getByTestId('photo').evaluate(image => image.srcset.endsWith(' 200w')), 'larger picture');
    expect(await boxes()).toEqual(['1x1', '100x100', '200x200']);
    await log('400x300 1');

    for (const [button, reason] of [['Damaged', 'the dot ends early'], ['Panic', 'a dot of 255 pixels'],
      ['Unknown', 'no decoder of the app reads this format']]) {
      await press(button);
      const told = page.getByTestId('log').filter({hasText: 'error: '});
      await told.filter({hasText: reason}).waitFor();
      const line = logs.filter(line => line.startsWith('exact: ')).at(-1);
      expect(line).toContain(`/photos/${button.toLowerCase()}.dot: `);
      expect(line).toContain(reason);
      expect(line).not.toContain('key=');
    }
    // A failure does not stop the decoder, and a resource that ends leaves no address.
    await press('Blue');
    await log('400x300 2');
    expect(asked.filter(path => path.startsWith('/photos/'))).toHaveLength(5);
    await press('Leave');
    await log('0x0 2');
    await until(() => page.evaluate(() => !addresses.size), 'freed addresses');
    expect(logs.filter(line => line.startsWith('pageerror') || /security policy/i.test(line))).toEqual([]);
  } finally {
    await close();
  }
}, 300_000);

test('a page keeps the picture that its decoder can read', async () => {
  const kept = answered.replace('?key={token}', '').replace('  state id = "blue"', '  state userId = "ada"\n  state id = "blue"');
  const manifest = {...JSON.parse(files['app.json']), host: {web: {pictureCache: {account: 'userId', sources: ['photo']}}}};
  const site = publish('answered-kept', {...inScript, 'app.contract': kept, 'app.json': JSON.stringify(manifest)});
  const {page, asked, log, press, close} = await open(site, watched);
  try {
    await log('400x300 1');
    for (const loads of [2, 3]) {
      await press('Damaged');
      await page.getByTestId('log').filter({hasText: 'error: the dot ends early'}).waitFor();
      await press('Blue');
      await log(`400x300 ${loads}`);
    }
    expect(asked.filter(path => path.startsWith('/photos/'))).toEqual(['blue', 'damaged', 'damaged'].map(id => `/photos/${id}.dot`));
  } finally {
    await close();
  }
}, 60_000);

test('a route whose launch script has the transport reads an answered picture', async () => {
  const routed = answered.replace('component App:', 'type Album = {name: string}\nsource album() -> Album:\n  origin serving\n  url "/photos/album.json"\nroutes nav\n  tab home "/"\n  tab other "/other"\ncomponent App:\n  resource about = album()')
    .replace('      text label\n', '      text label\n      text about.name\n' + '      text "row"\n'.repeat(1200));
  const site = publish('routed', {...inScript, 'app.contract': routed});
  expect(readFileSync(join(site, 'index.html'), 'utf8')).toContain('data-exact-route-requests');
  const {page, log, logs, press, close} = await open(site, watched);
  try {
    await log('400x300 1');
    await press('Damaged');
    await page.getByTestId('log').filter({hasText: 'error: the dot ends early'}).waitFor();
    expect(logs.filter(line => line.startsWith('pageerror'))).toEqual([]);
  } finally {
    await close();
  }
}, 60_000);

test('an embedded app reads an answered picture, and frees it when it ends', async () => {
  const site = publish('answered-embed', {...inRust, 'app.contract': answered}, '--embed');
  const host = store({'/apps/dots/v1/': site}), page = await browser.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await watched(page);
    await page.goto(host.url.href + 'shop/item');
    await page.evaluate(async () => { window.app = (await import('/apps/dots/v1/index.js')).mount(document.querySelector('main')); });
    await page.getByTestId('log').filter({hasText: '400x300 1'}).waitFor();
    expect(await page.evaluate(() => boxes)).toEqual(['1x1', '100x100']);
    await page.evaluate(() => app.destroy());
    await until(() => page.evaluate(() => !addresses.size), 'freed addresses');
  } finally {
    await page.context().close();
    host.stop(true);
  }
}, 300_000);

test('an image from the network goes through a decoder in Rust, which a page without such a picture does not load', async () => {
  const site = publish('in-rust', {...inRust, 'app.contract': single});
  const {asked, log, colours, press, close} = await open(site);
  try {
    await log('400x300');
    expect(await colours('photo', [[50, 50]])).toEqual([BLUE]);
    await press('Damaged');
    await log('400x300 error');
    expect(asked.filter(path => path.endsWith('.wasm'))).toHaveLength(1);
  } finally {
    await close();
  }
  const other = await open(publish('in-rust', {...inRust, 'app.contract': readable}));
  try {
    await other.log('8x4');
    expect(other.asked.filter(path => path.includes('image-decoder') || path.endsWith('.wasm'))).toEqual([]);
  } finally {
    await other.close();
  }
}, 300_000);

test('a picture that comes back needs no second decode', async () => {
  const site = publish('back', {...inScript, 'app.contract': single});
  const {page, log, colours, press, close} = await open(site, watched);
  try {
    await log('400x300');
    await press('Plain');
    await log('400x300 8x4');
    await press('Blue');
    await log('400x300 8x4 400x300');
    expect(await colours('photo', [[50, 50]])).toEqual([BLUE]);
    expect(await page.evaluate(() => boxes)).toEqual(['100x100']);
  } finally {
    await close();
  }
}, 60_000);

test('a page keeps 32 MiB of pictures that no image shows, or the newest one alone', async () => {
  // A picture of 2000 by 2000 pixels has 16 MB, and one of 3000 by 3000 has 36 MB.
  const large = `export function decode(file) {
    const side = file[6] * 1000;
    return {width: side, height: side, data: new Uint8Array(side * side * 4).fill(255)};
  }`;
  const button = name => `      button "${name}" press=change("/photos/${name.toLowerCase()}.dot")\n`;
  const source = readable.replace('      button "Blue"', ['One', 'Two', 'Three', 'Vast'].map(button).join('') + '      button "Blue"');
  const {page, log, press, close} = await open(publish('kept', {'app.contract': source, 'modules/dots/web/image-decoder.mjs': large}), watched);
  let told = '8x4';
  const show = async (name, size, decodes) => {
    await press(name);
    await log(told += ` ${size}`);
    expect([name, await page.evaluate(() => boxes.length)]).toEqual([name, decodes]);
  };
  try {
    await log(told);
    await show('One', '2000x2000', 1);
    await show('Two', '2000x2000', 2);
    await show('Three', '2000x2000', 3);
    await show('Plain', '8x4', 3);
    // The oldest of the three went.
    await show('Two', '2000x2000', 3);
    await show('Three', '2000x2000', 3);
    await show('One', '2000x2000', 4);
    await show('Vast', '3000x3000', 5);
    await show('Plain', '8x4', 5);
    await show('Vast', '3000x3000', 5);
    await show('One', '2000x2000', 6);
  } finally {
    await close();
  }
}, 60_000);

test('a decoder that gives every pixel reads an answered picture once', async () => {
  const whole = {'modules/dots/web/image-decoder.mjs': decoder};
  const site = publish('once', {...whole, 'app.contract': answered});
  const {page, log, press, close} = await open(site, watched);
  try {
    await log('2x1 1');
    await press('Large');
    await log('2x1 1');
    expect(await page.evaluate(() => boxes)).toEqual(['1x1']);
  } finally {
    await close();
  }
}, 60_000);

test('a decoder in Rust that is not there stops the build', () => {
  expect(() => publish('no-rust', {...inRust, 'modules/dots/rust/lib.rs': null})).toThrow(/needs modules\/dots\/rust\/lib\.rs/);
  const native = inRust['modules/dots/rust/lib.rs'].replace(', target_family = "wasm"', '');
  expect(() => publish('native-rust', {...inRust, 'modules/dots/rust/lib.rs': native})).toThrow(/sets no IMAGE_DECODER for the web.*target_family/);
}, 300_000);

test('a module with a stream decodes in Rust, with the sources of the other hosts', async () => {
  const lib = inRust['modules/dots/rust/lib.rs'].replace('NameArgs, Operations}', 'NameArgs, Operations, Sender, TicksArgs}')
    .replace('    fn name(', `    fn ticks(&mut self, _: &Context, _: TicksArgs, sender: Sender<f64>) -> Result<(), String> {
        std::thread::spawn(move || sender.send(1.0));
        Ok(())
    }
    fn name(`);
  const site = publish('streams', {...inRust, 'app.contract': single, 'modules/dots/rust/lib.rs': lib,
    'modules/dots/module.contract': files['modules/dots/module.contract'] + '  stream ticks: number lossless(2)\n',
    'modules/dots/web/index.mjs': files['modules/dots/web/index.mjs'] + '\nexport async function* ticks() { yield 1; }\n'});
  const {log, close} = await open(site);
  try {
    await log('400x300');
  } finally {
    await close();
  }
}, 120_000);

test('only a script that imports `exact:rust` gets the Rust, whatever its name and folder', () => {
  const modules = site => [...new Bun.Glob('exact-pkg/*/**/*.wasm').scanSync(site)].map(path => path.split('/')[1]);
  const comment = publish('comment', {'modules/dots/web/image-decoder.mjs': `// Not from exact:rust.\n${decoder.replace(/^import.*\n/, '').replace(/.*instantiateStreaming.*\n/, '')}`});
  expect(modules(comment)).toEqual([]);
  // The provider's own Rust would not compile here, because it names the folder of the app's data.
  const helper = publish('helper', {...inRust, 'modules/dots/web/image-decoder.mjs': `export { decode } from './codec.mjs';`,
    'modules/dots/web/codec.mjs': inRust['modules/dots/web/image-decoder.mjs']});
  expect(modules(helper)).toEqual(['image-decoder']);
  const nested = publish('nested', {'modules/dots/web/image-decoder.mjs': null,
    'modules/dots/web/index.mjs': `export * from './of/image-decoder.mjs';`,
    'modules/dots/web/of/image-decoder.mjs': `export * from 'exact:rust';`,
    'modules/dots/rust/lib.rs': inRust['modules/dots/rust/lib.rs'].replace('context: &Context', '_: &Context').replace('context.data_dir()?.display().to_string()', '"Dots".into()')});
  expect(modules(nested)).toEqual(['local']);
}, 300_000);

test('an ambiguous decoder or one without `decode` stops the build', () => {
  expect(() => publish('duplicate', {'modules/dots/web/image-decoder.js': decoder})).toThrow(/Keep one of .*image-decoder\.mjs and .*image-decoder\.js/);
  expect(() => publish('unnamed', {'modules/dots/web/image-decoder.mjs': 'export const read = 1;'})).toThrow(/image-decoder\.mjs.*No matching export.*decode/);
});

test('a replacement does not wait for a decoder that never answers', async () => {
  const site = publish('replace', {'app.contract': standIn(single), 'modules/dots/web/image-decoder.mjs': stuck});
  const {asked, log, press, close} = await open(site);
  try {
    await log('2x1');
    await press('Damaged');
    await until(() => asked.includes('/reading'), 'decoder started');
    await press('Reduced');
    await log('2x1 80x40');
  } finally {
    await close();
  }
});

test('a worker reply that cannot be read frees the next photo', async () => {
  const site = publish('message', {'app.contract': single});
  const fake = page => page.addInitScript(() => {
    let first = true;
    window.Worker = class extends Worker {
      postMessage(...args) {
        if (!first) return super.postMessage(...args);
        first = false;
        this.dispatchEvent(new Event('messageerror'));
      }
    };
  });
  const {log, press, close} = await open(site, fake);
  try {
    await log('error');
    await press('Reduced');
    await log('error 80x40');
  } finally {
    await close();
  }
});

test('a decoder must keep the aspect ratio and fit both pixel limits', async () => {
  const sizes = `export function decode(file) {
    if (file[0] === 1) return {width: 8193, height: 1};
    if (file[0] === 2) return {width: 4096, height: 4097};
    return {width: 2, height: 1, data: new Uint8Array(8), natural: {width: 80, height: 130}};
  }`;
  const site = publish('limits', {'app.contract': readable, 'modules/dots/web/image-decoder.mjs': sizes});
  const {page, log, logs, close} = await open(site);
  try {
    let told = '8x4';
    await log(told);
    for (const [byte, reason] of [[1, '8192 pixels on a side'], [2, '16 megapixels'], [3, 'aspect ratio']]) {
      await page.getByLabel('Files').setInputFiles({name: byte + '.dot', mimeType: '', buffer: Buffer.from([byte])});
      await log(told += ' error');
      expect(logs.filter(line => line.startsWith('exact: ')).at(-1)).toContain(reason);
    }
  } finally {
    await close();
  }
});

test('damaged browser formats never start the decoder', async () => {
  const {page, log, logs, asked, close} = await open(publish('damage', {'app.contract': readable}));
  try {
    let told = '8x4';
    await log(told);
    for (const header of ['\xff\xd8', '\x89PNG', 'GIF89a', 'RIFF0000WEBP', '<svg']) {
      await page.getByLabel('Files').setInputFiles({name: 'bad.dot', mimeType: '', buffer: Buffer.from(header, 'latin1')});
      await log(told += ' error');
      expect(logs.filter(line => line.startsWith('exact: ')).at(-1)).toContain('file is damaged');
    }
    expect(asked.some(path => path.includes('image-decoder'))).toBe(false);
  } finally {
    await close();
  }
});

test('after a cross-origin retry, the first decoder can leave a photo for the next', async () => {
  const site = publish('order', {
    'app.json': files['app.json'].replace('"local/dots"', '"local/dots","local/album"'),
    'app.contract': single.replace('component App:', 'use title from "local/album"\ncomponent App:\n  resource heading = title() as shape string else empty()')
      .replace('text label', 'text label\n      text heading').replace('/photos/blue.dot', 'https://photos.example/blue.dot'),
    'modules/dots/web/image-decoder.mjs': null,
    'modules/dots/web/image-decoder.js': decoder,
    'modules/album/module.contract': 'module:\n  read title() -> string\n',
    'modules/album/web/index.mjs': 'export const title = () => "Album";',
    'modules/album/web/image-decoder.ts': 'export function decode(file: Uint8Array) { return null; }',
  });
  let reads = 0;
  const setup = page => page.route('https://photos.example/**', route => {
    if (route.request().resourceType() !== 'image' && ++reads === 1) return route.abort();
    return route.fulfill({body: photos.blue, headers: {'access-control-allow-origin': '*'}});
  });
  const {log, asked, close} = await open(site, setup);
  try {
    await log('2x1');
    expect(reads).toBe(2);
    expect(asked.filter(path => path.includes('image-decoder') && path.endsWith('.mjs')).map(path => path.split('/').at(-1))).toEqual(['album.mjs', 'dots.mjs']);
  } finally {
    await close();
  }
});

function guideExamples() {
  const text = readFileSync(new URL('../../modules/AUTHORING.md', import.meta.url), 'utf8');
  const section = text.split('### Decode pictures on the web')[1];
  return {
    decoder: section.split('```js\n')[1].split('```')[0],
    page: section.split('```contract\n')[2].split('```')[0],
  };
}

test('a source with a header fails when the guide decoder rejects the reply', async () => {
  const example = guideExamples();
  const site = publish('damaged-header', {'app.contract': example.page, 'modules/dots/web/image-decoder.mjs': example.decoder});
  const {page, close} = await open(site, page => page.route('https://api.example/**', route =>
    route.fulfill({body: photos.damaged, headers: {'access-control-allow-origin': '*'}})));
  try {
    await page.getByText('the dot ends early', {exact: true}).waitFor();
  } finally {
    await close();
  }
}, 60_000);

test('a source with a header gives the guide decoder its reply and shares the displayed picture', async () => {
  const {decoder: example} = guideExamples();
  const source = `use name from "local/dots"
source photo(token: string) -> Image:
  url "https://api.example/blue.dot"
  header "Authorization" "Bearer {token}"
component App:
  resource label = name() as shape string else empty()
  state open = true
  resource shot = photo("demo") when open
  state count = 2
  action hide:
    count = count - 1
  action leave:
    open = false
  view:
    column align-items="start":
      text label
      button "Hide" press=hide
      button "Leave" press=leave
      if failed(shot):
        text "Failed" testId="result"
      elif !pending(shot):
        text \`\${shot.width}x\${shot.height}\` testId="result"
        if count > 0:
          image shot.src alt="First" width=40 height=30 testId="photo"
        if count > 1:
          image shot.src alt="Second" width=40 height=30 testId="second"
`;
  const site = publish('header', {'app.contract': source, 'modules/dots/web/image-decoder.mjs':
    example.replace('decode(file, box) {', "decode(file, box) { await fetch('/asked/' + box.width + 'x' + box.height);")});
  const headers = [];
  const {page, asked, press, colours, close} = await open(site, page => page.route('https://api.example/**', route => {
    headers.push(route.request().headers().authorization);
    return route.fulfill({body: photos.blue, headers: {'access-control-allow-origin': '*'}});
  }), {deviceScaleFactor: 2});
  try {
    const result = page.getByTestId('result');
    await result.waitFor();
    expect(headers).toEqual(['Bearer demo']);
    expect(await result.textContent()).toBe('4000x3000');
    await page.locator('[data-testid=second][srcset]').waitFor();
    const url = await page.getByTestId('second').evaluate(async image => {
      await image.decode();
      return image.currentSrc;
    });
    expect(await colours('photo', [[20, 20]])).toEqual([BLUE]);
    expect(asked.filter(path => path.startsWith('/asked/'))).toEqual(['/asked/1x1', '/asked/80x60']);
    // Keep both nodes alive so disposal cannot depend on garbage collection.
    await page.evaluate(() => { window.retained = [...document.images]; });
    const alive = () => page.evaluate(url => fetch(url).then(() => true, () => false), url);
    await press('Hide');
    await page.getByTestId('second').waitFor({state: 'detached'});
    expect(await alive()).toBe(true);
    await press('Hide');
    await page.getByTestId('photo').waitFor({state: 'detached'});
    expect(await alive()).toBe(true);
    await press('Leave');
    await until(async () => !await alive(), 'released pixels');
  } finally {
    await close();
  }
}, 60_000);

test('removing a decoded image does not request its original again', async () => {
  const {page, asked, log, close} = await open(publish('detach', {'app.contract': single}));
  try {
    await log('2x1');
    const reads = () => asked.filter(path => path === '/photos/blue.dot').length;
    const before = reads();
    await page.getByTestId('photo').evaluate(async image => {
      window.retained = image;
      image.remove();
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
      await image.decode().catch(() => {});
    });
    expect(reads()).toBe(before);
  } finally {
    await close();
  }
}, 60_000);

for (const [name, body, expected] of [
  ['route', photos.blue, '4000x3000'],
  ['dimensions', photos.blue, '4000x3000'],
  ['timeout', photos.damaged, 'timeout'],
  ['limit', photos.large, 'refused'],
]) test('picture reply on ' + name, async () => {
  const example = guideExamples();
  let source = example.page.replace('?.message', '?.code').replace('?? "Failed")', '?? "Failed") testId="result"')
    .replace('height}`', 'height}` testId="result"');
  if (name === 'route') source = source.replace('component App:', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build
component App:`).replace('        image shot', '        if top(nav).name == "detail":\n          image shot');
  if (name === 'dimensions') source = source.replace(/.*image shot.*/, '');
  if (name === 'timeout') source = source.replace('  header', '  timeout 1500\n  header');
  const site = publish(name, {'app.contract': source, 'modules/dots/web/image-decoder.mjs': name === 'timeout' ? stuck : example.decoder});
  const {page, asked, close} = await open(site, page => page.route('https://api.example/**', route =>
    route.fulfill({body, headers: {'access-control-allow-origin': '*'}})));
  try {
    const result = await page.getByTestId('result').textContent();
    if (name === 'timeout') expect(asked).toContain('/reading');
    expect(result).toBe(expected);
  } finally {
    await close();
  }
}, 60_000);

test('page scripts keep their helpers off window', async () => {
  const source = `use name from "local/dots"
keyframes fade:
  from opacity=1
  to opacity=0
component App:
  resource label = name() as shape string else empty()
  state count = 0
  action add:
    count = count + 1
  view:
    column height="100%" orientationlock="portrait" wakelock="screen":
      header height=40:
        button "Help" interestfor="tip" aria-keyshortcuts="Control+K" press=add
        text "Tip" id="tip" role="tooltip" popover="hint"
      scroll document flex=1 min-height=0:
        text label
        text count.toString() font-size=28 text-fit="shrink 25%"
        view -exact-view-that-fits="horizontal":
          text "Details"
          text "More"
        scroll overflow-x="scroll" overflow-y="hidden" scroll-start="end" width=200 height=80:
          box width=600 height=40 animation="fade 2s linear" -exact-animation-start-time=0
        scroll height=100 -exact-max-zoom=3:
          image "/photos/blue.dot" width=100 height=100 alt="Photo" fadeDuration=100
        scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"]):
          button "Word" id="word" press=add
          button "Archive" id="archive" press=add
        dialog id="panel" aria-label="Panel" -exact-exit-animation="fade 400ms linear":
          text "Panel"
`;
  const site = publish('globals', {
    'app.json': JSON.stringify({...JSON.parse(files['app.json']), web_shortcuts: {}}),
    'app.contract': source, 'app.ts': null,
  });
  const app = await open(site, page => page.addInitScript(() => {
    // Save data properties without invoking browser getters on the empty page.
    const before = Object.getOwnPropertyDescriptors(window);
    document.changedNames = () => Object.getOwnPropertyNames(window).filter(key =>
      !Object.hasOwn(before, key) || !Object.is(before[key].value, Object.getOwnPropertyDescriptor(window, key).value));
  }));
  try {
    expect(await app.page.evaluate(() => document.changedNames())).toEqual([]);
    expect(app.logs.filter(line => line.startsWith('pageerror'))).toEqual([]);
  } finally {
    await app.close();
  }
});
