import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import media from '../../modules/registry/declarations/media.json' with {type: 'json'};
import photos from '../../modules/registry/declarations/photos.json' with {type: 'json'};
import vision from '../../modules/registry/declarations/vision.json' with {type: 'json'};
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { staticPublication } from '../serve/static-publication.mjs';
import { publishedPage, webPublisher, withBrowserApp } from './support/browser.mjs';

/** Opens a page without a sign-in on `html`, with the file store and `exact:http` as modules. */
async function uploadPage(browser, origins, html = '') {
  const page = await browser.newPage();
  const source = name => readFileSync('js/ts-build/src/web-' + name + '.mjs', 'utf8').replace(/\/\*(login|temporary)\*\/[^]*?\/\*\1\*\//g, '');
  const modules = {
    '/__exact_storage.mjs': source('storage').replace('__EXACT_DATABASE_NAME__', '"test"'),
    '/__exact_http.mjs': source('http').replace('__EXACT_UPLOAD_GRANTS__',
      JSON.stringify({origins, prefixes: ['app:/data']})),
  };
  await page.route('https://app.test/**', route => {
    const body = modules[new URL(route.request().url()).pathname];
    return route.fulfill(body ? {body, contentType: 'text/javascript'} : {body: html, contentType: 'text/html'});
  });
  await page.goto('https://app.test/');
  return page;
}

test('upload progress survives a stopped request and gives the total of a file for the page itself', async () => {
  await withBrowserApp('upload-stop', async (_, browser) => {
    const page = await uploadPage(browser, ['self', 'https://files.test']);
    // The server never answers.
    await page.route('https://files.test/**', () => {});
    const sent = page.waitForRequest('https://files.test/a');
    await page.evaluate(async () => {
      const {fs} = (await import('/__exact_storage.mjs'))['import.meta.storage'];
      const {fetch, uploadProgress} = await import('/__exact_http.mjs');
      await fs.writeFile('app:/data/clip', new Blob(['abc']));
      globalThis.outcome = fetch('https://files.test/a', {method: 'POST', exactBodyFrom: 'app:/data/clip'})
        .then(() => 'sent', error => `${error} ${uploadProgress()}`);
    });
    await sent;
    const outcome = await page.evaluate(() => {
      window.stop();
      return Promise.race([outcome, new Promise(done => setTimeout(done, 2000, 'still pending'))]);
    });
    expect(outcome).toBe('TypeError: Failed to send to https://files.test undefined');

    const own = await page.evaluate(async () => {
      const {fetch, uploadProgress} = await import('/__exact_http.mjs');
      let answer;
      const asked = new Promise(resolve => {
        globalThis.fetch = () => { resolve(); return new Promise(done => { answer = done; }); };
      });
      const reply = fetch('/', {method: 'POST', exactBodyFrom: 'app:/data/clip'});
      await asked;
      const pending = uploadProgress();
      answer({url: location.href});
      await reply;
      return [pending, uploadProgress() ?? 'none'];
    });
    expect(own).toEqual([{loaded: 0, total: 3}, 'none']);
  });
});

test('signing out fences pending file reads and upload responses', async () => {
  await withBrowserApp('upload-login', async (_, browser) => {
    const page = await browser.newPage();
    const source = name => readFileSync('js/ts-build/src/web-' + name + '.mjs', 'utf8');
    const modules = {
      '/host.mjs': readFileSync('web/src/modules.js', 'utf8'),
      '/vision.mjs': readFileSync('modules/packages/vision/web/vision.mjs', 'utf8'),
      '/__exact_storage.mjs': source('storage').replace('__EXACT_DATABASE_NAME__', '"test"'),
      '/__exact_http.mjs': source('http').replace('__EXACT_UPLOAD_GRANTS__',
        JSON.stringify({origins: ['self'], prefixes: ['app:/data']})),
      '/rust.mjs': source('rust').replace('__EXACT_RUST_SOURCES__', '{"read": [[], 0]}')
        .replace('__EXACT_RUST_INTEGRITY__', '""').replace('__EXACT_RUST_WORKER__', '""'),
    };
    await page.route('https://app.test/**', route => {
      const body = modules[new URL(route.request().url()).pathname];
      return route.fulfill(body ? {body, contentType: 'text/javascript'} : {body: '', contentType: 'text/html'});
    });
    await page.goto('https://app.test/');
    const expired = await page.evaluate(async bytes => {
      const {modules} = await import('/host.mjs');
      let login = new AbortController();
      const host = modules({}, {
        vision: () => import('/vision.mjs'),
        photos: () => ({implementation() {
          let file;
          return {
            pickMedia() { file = new Blob([new Uint8Array(bytes)]); },
            photo: id => id === 'picked' && file,
            destroy() { file = null; },
          };
        }}),
      }, {}, {}, {login: () => login});
      const crop = image => host.call('vision', 'cropImage', [{image, crop: {x: 0, y: 0, width: 2, height: 2}}]);
      await host.call('photos', 'pickMedia');
      const path = await crop('picked');
      login.abort();
      login = new AbortController();
      const outcomes = await Promise.all(['picked', path].map(id => crop(id).catch(e => e.code)));
      host.destroy();
      return outcomes;
    }, [...readFileSync('modules/packages/vision/tests/corners.png')]);
    expect(expired).toEqual(['NotFoundError', 'NotFoundError']);

    const results = await page.evaluate(async () => {
      const {fs} = (await import('/__exact_storage.mjs'))['import.meta.storage'];
      const {fetch: upload} = await import('/__exact_http.mjs');
      const path = 'app:/data/clip';
      const options = {method: 'PUT', exactBodyFrom: path};
      const outcome = promise => promise.then(() => 'resolved', error => String(error));
      const login = () => {
        const controller = new AbortController();
        globalThis.__exactLogin = {signal: controller.signal, files: () => 'test'};
        return () => controller.abort('signed out');
      };
      const signOut = login();
      await fs.writeFile(path, new Blob(['abc']));
      const read = Blob.prototype.arrayBuffer;
      Blob.prototype.arrayBuffer = function () {
        const pending = read.call(this);
        signOut();
        return pending;
      };
      const bytes = await outcome(fs.readFile(path));
      Blob.prototype.arrayBuffer = read;
      const leave = login();
      const reversed = await outcome(upload('/', {method: 'PUT',
        exactBodyFrom: {path: 'app:/data/missing', start: 5, end: 2}}));
      const omitted = await outcome(upload('/'));
      let sends = 0;
      globalThis.fetch = async () => {
        sends++;
        return {url: 'https://other.test/sink'};
      };
      const first = await outcome(upload('https://other.test/', options));
      const redirected = await outcome(upload('/', options));
      globalThis.fetch = () => {
        const pending = Promise.resolve({url: location.href});
        leave();
        return pending;
      };
      const response = await outcome(upload('/', options));
      return {bytes, response, reversed, omitted, first, redirected, sends};
    });
    expect(results).toEqual({
      bytes: 'signed out', response: 'signed out',
      reversed: 'RangeError: exactBodyFrom: start 5 is after end 2',
      omitted: 'TypeError: GET cannot send exactBodyFrom',
      first: 'TypeError: Grant net.fetch for https://other.test',
      redirected: 'TypeError: Grant net.fetch for https://other.test', sends: 1,
    });

    const rust = await page.evaluate(async () => {
      const login = new AbortController();
      globalThis.__exactLogin = {signal: login.signal};
      let loads = 0;
      globalThis.fetch = async () => {
        loads++;
        return {ok: true, async arrayBuffer() { login.abort('signed out'); }};
      };
      const {run} = await import('/rust.mjs');
      const read = () => run('read', []).catch(String);
      return [...await Promise.all([read(), read()]), await read(), loads];
    });
    expect(rust).toEqual(['signed out', 'signed out', 'signed out', 1]);
  });
});

// A context of the test browser is a private window, where Safari's engine refuses to store a Blob.
test('a private window of WebKit keeps a picked file for an upload', async () => {
  const browser = await suiteBrowser('webkit');
  try {
    const page = await uploadPage(browser, ['self'], '<input type=file>');
    await page.locator('input').setInputFiles({name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('abc')});
    const results = await page.evaluate(async () => {
      const {fs} = (await import('/__exact_storage.mjs'))['import.meta.storage'];
      const {fetch: upload} = await import('/__exact_http.mjs');
      const path = 'app:/data/clip', [file] = document.querySelector('input').files;
      const read = async () => new TextDecoder().decode(await fs.readFile(path));
      await fs.writeFile(path, file);
      const picked = await read();
      await fs.appendFile(path, new TextEncoder().encode('def'));
      await fs.appendFile(path, new Blob(['ghi']));
      await fs.appendFile('app:/data/log', file);
      let sent;
      globalThis.fetch = async (_, {body}) => { sent = await body.text(); return {url: location.href}; };
      await upload('/', {method: 'PUT', exactBodyFrom: {path, start: 2, end: 7}});
      // A write that fails for another reason still tells the app.
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = IDBObjectStore.prototype.add;
      const taken = await fs.writeFile(path, file).then(() => 'resolved', error => error.name);
      IDBObjectStore.prototype.put = put;
      return {picked, all: await read(), sent, taken, names: await fs.readdir('app:/data')};
    });
    expect(results).toEqual({picked: 'abc', all: 'abcdefghi', sent: 'cdefg', taken: 'ConstraintError', names: ['clip', 'log']});
  } finally {
    await browser.close();
  }
});

// The store holds a Blob in Chromium and its parts in a private window of WebKit.
test.each(['chromium', 'webkit'])('a picked picture that app.ts keeps reaches the action and the page in %s', async engine => {
  const app = mkdtempSync(join(tmpdir(), 'exact-kept-picture-')), browser = await suiteBrowser(engine);
  try {
    writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'org.exact.fixture.kept', name: 'Kept'}, modules: ['app-sources']}));
    writeFileSync(join(app, 'app.ts'), `export const grants = "fs.read app:/data";
export async function pickFiles(files: File[]) {
  const [file] = files, {fs} = import.meta.storage, path = "app:/data/clip";
  await fs.writeFile(path, file);
  const {byteLength} = await fs.readFile(path);
  return [{path, name: file.name, type: file.type, size: byteLength}];
}`);
    writeFileSync(join(app, 'app.contract'), `component App:
  state photo = ""
  state result = ""
  action receive(files: Picked[]):
    match first(files)
      case some(file)
        photo = file.path
        result = \`\${file.name} \${file.size}\`
      case none
  view:
    column:
      input type="file" aria-label="Files" change=receive
      text result testId="result"
      if photo != "":
        image photo alt="Photo"
`);
    const page = await publishedPage(app, join(app, 'site'), browser);
    // A browser draws an SVG only if the address has its type.
    const picture = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>');
    await page.getByLabel('Files').setInputFiles({name: 'one.svg', mimeType: 'image/svg+xml', buffer: picture});
    await page.getByText(`one.svg ${picture.length}`, {exact: true}).waitFor();
    await page.waitForFunction(() => document.images[0]?.naturalWidth === 20);
  } finally {
    await browser.close();
    rmSync(app, {recursive: true, force: true});
  }
}, 30000);

test('a resized photo is upright, private and within its limits', async () => {
  await withBrowserApp('resize', async (_, browser) => {
    const page = await browser.newPage();
    await page.route('https://app.test/**', route => {
      const script = new URL(route.request().url()).pathname === '/vision.mjs';
      return route.fulfill(script
        ? {path: 'modules/packages/vision/web/vision.mjs', contentType: 'text/javascript'}
        : {body: '', contentType: 'text/html'});
    });
    await page.goto('https://app.test/');
    const results = await page.evaluate(async bytes => {
      const blank = side => {
        const canvas = new OffscreenCanvas(side, side);
        canvas.getContext('2d');
        return canvas.convertToBlob();
      };
      const photos = {
        sideways: new Blob([new Uint8Array(bytes)]), clear: await blank(8), huge: await blank(8192),
        text: new Blob(['no']),
      };
      const temporary = new Map();
      const vision = (await import('/vision.mjs')).implementation({
        photo: id => photos[id], crops: temporary, config: {folders: []},
      });
      const resize = async (image, options = {}) => {
        try {
          const copy = await vision.resizeImage({image, ...options});
          const file = temporary.get(copy.path);
          const bitmap = await createImageBitmap(file, {imageOrientation: 'none'});
          const {width: w, height: h} = bitmap;
          const page = new OffscreenCanvas(w, h).getContext('2d');
          page.drawImage(bitmap, 0, 0);
          // JPEG changes flat colors slightly.
          const color = (x, y) => [...page.getImageData(x, y, 1, 1).data].slice(0, 3).map(c => c > 127 ? 1 : 0).join('');
          const text = new TextDecoder('latin1').decode(await file.arrayBuffer());
          return {
            type: file.type, honest: copy.size === file.size && copy.width === w && copy.height === h,
            size: file.size, w, h, private: !/Exif|Test camera|ns\.adobe\.com/.test(text),
            corners: [color(3, 3), color(w - 4, 3), color(3, h - 4), color(w - 4, h - 4)],
          };
        } catch (e) {
          return e.code;
        }
      };
      const crop = {x: 120, y: 0, width: 120, height: 160};
      const address = URL.createObjectURL(photos.sideways);
      const addressed = await resize(address);
      URL.revokeObjectURL(address);
      return {
        addressed,
        whole: await resize('sideways'),
        small: await resize('sideways', {maxSide: 160, maxBytes: 2500}),
        part: await resize('sideways', {crop}),
        clear: await resize('clear'),
        failures: [
          await resize('sideways', {maxBytes: 1}), await resize('sideways', {maxSide: 4097}),
          await resize('sideways', {quality: 1.1}), await resize('sideways', {maxBytes: 0}),
          await resize('sideways', {crop: {...crop, x: 121}}),
          await resize('huge'), await resize('text'), await resize('absent'), await resize(address),
        ],
        files: temporary.size,
      };
    }, [...readFileSync('modules/packages/vision/tests/sideways.jpg')]);
    const {whole, addressed, small, part, clear} = results;
    expect(addressed).toEqual(whole);
    for (const copy of [whole, small, part, clear]) {
      expect(copy).toMatchObject({type: 'image/jpeg', honest: true, private: true});
    }
    const corners = ['100', '010', '001', '110'];
    expect(whole).toMatchObject({w: 240, h: 320, corners});
    expect(small.corners).toEqual(corners);
    expect(small.size).toBeLessThanOrEqual(2500);
    // Lower quality alone does not fit 120 × 160 in the limit.
    expect(small.w).toBeLessThan(120);
    expect(Math.abs(small.w * 4 - small.h * 3)).toBeLessThanOrEqual(4);
    expect(part).toMatchObject({w: 120, h: 160, corners: ['010', '010', '010', '010']});
    expect(clear).toMatchObject({w: 8, h: 8, corners: ['111', '111', '111', '111']});
    expect(results.failures).toEqual([
      'OperationError', 'invalidArgument', 'invalidArgument', 'invalidArgument', 'invalidArgument',
      'InvalidStateError', 'InvalidStateError', 'NotFoundError', 'NotFoundError',
    ]);
    expect(results.files).toBe(5);
  });
}, 30000);

test('a page that lists its connections and pictures resizes a photo that it does not show', async () => {
  await withBrowserApp('resize', async (app, browser) => {
    const site = join(app, 'site'), listed = ['https://api.example'];
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'org.exact.fixture.resize', name: 'Resize'},
      packages: [media.name, vision.name], grants: ['media.camera'],
      host: {web: {csp: {'connect-src': listed, 'img-src': listed}}},
    }));
    writeFileSync(join(app, 'app.contract'), `use takePhoto from "${media.name}"
use resizeImage, ResizedImage from "${vision.name}"

component App:
  mutation shot as shape string then reduce
  mutation small as shape ResizedImage
  action snap:
    send shot = takePhoto()
  action reduce:
    send small = resizeImage(image=(shot ?? ""), maxSide=160)
  view:
    column:
      button "Take photo" press=snap
      text \`\${small?.width ?? 0}x\${small?.height ?? 0}\${failure(small)?.code ?? ""}\` testId="size"
`);
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--json']);
    expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
    writeFileSync(site + '.json', build.stdout);
    const {found: {policy}} = await staticPublication(site)('/');
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    await page.route('https://app.test/**', route => {
      const path = new URL(route.request().url()).pathname;
      return route.fulfill({
        path: join(site, path === '/' ? 'index.html' : path), headers: {'content-security-policy': policy},
      });
    });
    await page.addInitScript(() => {
      delete globalThis.ImageCapture;
      MediaDevices.prototype.getUserMedia = async () => {
        const canvas = document.createElement('canvas');
        canvas.width = 640;
        canvas.height = 480;
        const context = canvas.getContext('2d');
        setInterval(() => context.fillRect(0, 0, 640, 480), 40);
        return canvas.captureStream(25);
      };
    });
    await page.goto('https://app.test/');
    await page.getByText('Take photo').click();
    const size = page.getByTestId('size').filter({hasNotText: /^0x0$/});
    expect(await size.textContent()).toBe('160x120');
  });
}, 30000);

test.each(['picker', 'saved', 'address'])('the visitor upload sends only the selected upright pixels from %s', async source => {
  await withBrowserApp('crop', async (app, browser) => {
    const site = join(app, 'site');
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'org.exact.fixture.crop', name: 'Crop'}, modules: ['app-sources'],
      packages: [photos.name, vision.name],
      grants: ['fs.read app:/data/photo'],
      dataActor: source === 'saved' ? {scope: 'session-reset', sources: ['sendPhoto']} : undefined,
      // A page that limits its connections still reads the files that a person picks.
      host: source === 'address' ? {web: {csp: {'connect-src': ['https://api.example']}}} : undefined,
    }));
    writeFileSync(join(app, 'app.contract'), `use pickMedia, PhotoAsset from "${photos.name}"
use cropImage, VisionBox from "${vision.name}"

component App:
  state photo = ""
  mutation picked as shape PhotoAsset[] then prepare
  mutation invalid as shape string on failed(e):
    send cropped = cropImage(image=photo, crop=VisionBox(x=2.4, y=1.2, width=4.5, height=3.6))
  mutation cropped as shape string then upload
  mutation status as shape number

  action choose:
    send picked = pickMedia()
  action prepare:
    let id = (picked ?? []).at(0)?.id ?? ""
    photo = id
    send invalid = cropImage(image=id, crop=VisionBox(x=2, y=1, width=8, height=4))
  action receive(files: Picked[]):
    photo = files.at(0)?.path ?? ""
    send invalid = cropImage(image="app:/data/photo2", crop=VisionBox(x=2, y=1, width=5, height=4))
  action upload:
    send status = sendPhoto(cropped ?? "")
  view:
    column:
      button "Choose" press=choose
      input type="file" aria-label="Save" change=receive
      text \`\${status ?? 0}\`
`);
    writeFileSync(join(app, 'app.ts'), `import { fetch } from "exact:http"
export const grants = "net.fetch self\\nfs.read app:/tmp/picked"
export async function pickFiles(files: File[]) {
  const [file] = files
  const path = "app:/data/photo"
  await import.meta.storage.fs.writeFile(path, file)
  await import.meta.storage.fs.writeFile(path + "2", file)
  return [{path: ${source === 'address' ? 'URL.createObjectURL(file)' : 'path'}, name: file.name, type: file.type, size: file.size}]
}
export async function sendPhoto(path: string) {
  const response = await fetch("/visitor", {
    method: "PUT", headers: {"Content-Type": "image/png"}, exactBodyFrom: path
  })
  return response.status
}`);
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--json']);
    expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
    writeFileSync(site + '.json', build.stdout);
    const scripts = [...new Bun.Glob('**/*.{js,mjs}').scanSync(site)].map(name => readFileSync(join(site, name), 'utf8')).join('');
    expect([scripts.includes('cropImage'), scripts.includes('fits in maxBytes')]).toEqual([true, false]);
    const received = [], {found: {policy}} = await staticPublication(site)('/');
    const headers = policy ? {'content-security-policy': policy} : {};
    const server = Bun.serve({
      hostname: '127.0.0.1', port: 0,
      async fetch(request) {
        const path = new URL(request.url).pathname;
        if (request.method === 'GET') return new Response(Bun.file(join(site, path === '/' ? 'index.html' : path)), {headers});
        received.push([request.method, path, request.headers.get('content-type'), await request.bytes()]);
        return new Response(null, {status: 201});
      },
    });
    try {
      const page = await browser.newPage();
      page.setDefaultTimeout(5000);
      await page.goto(server.url.href);
      const photo = 'modules/packages/vision/tests/corners.png';
      if (source !== 'picker') {
        await page.getByLabel('Save').setInputFiles(photo);
      } else {
        const chooser = page.waitForEvent('filechooser');
        await page.getByText('Choose').click();
        await (await chooser).setFiles(photo);
      }
      await page.getByText('201').waitFor();
      expect(received).toHaveLength(1);
      expect(received[0].slice(0, 3)).toEqual(['PUT', '/visitor', 'image/png']);
      const pixels = await page.evaluate(async bytes => {
        const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
        const {width, height} = bitmap;
        const ctx = new OffscreenCanvas(width, height).getContext('2d');
        ctx.drawImage(bitmap, 0, 0);
        const rgb = (x, y) => [...ctx.getImageData(x, y, 1, 1).data].slice(0, 3);
        return [width, height, rgb(0, 0), rgb(4, 0), rgb(0, 3), rgb(4, 3)];
      }, [...received[0][3]]);
      expect(pixels).toEqual([5, 4, [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]]);
    } finally {
      server.stop(true);
    }
  });
}, 30000);
