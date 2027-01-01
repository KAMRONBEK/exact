import {expect, test} from 'bun:test';
import {mkdirSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {publishedPage, withBrowserApp} from './support/browser.mjs';
import {bootstrapFor, makeRoot, makeRelease, NOW} from './delivery-harness.mjs';

function prepare(app, ext, actor) {
  const fixture = join(import.meta.dir, '../../app-library/fixtures/combined');
  const read = file => readFileSync(join(fixture, file), 'utf8');
  const write = (file, data) => writeFileSync(join(app, file), data);
  mkdirSync(app);
  write('app.' + ext, read('app.' + ext));
  if (actor) {
    for (const file of ['app.json', 'app.contract', 'app.ts']) write(file, read(file));
    return;
  }
  mkdirSync(join(app, 'modules/web'), {recursive: true});
  mkdirSync(join(app, 'assets'));
  const config = JSON.parse(read('app.json'));
  delete config.dataActor;
  config.modules = ['app-sources'];
  config.packages.push(read('shader.contract').match(/"(.+)"/)[1]);
  write('app.json', JSON.stringify(config));
  write('modules/web/index.mjs', 'export function implementation() { return { nextScore: step => step + 40 }; }');
  write('assets/score.wgsl', read('score.wgsl'));
  write('app.contract', read('shader.contract') +
    read('app.contract').replace('  view:', '  resource fx = exactSurface("score") as shape ShaderState\n  view:') +
    `      text (fx.ready ? "drawn" : fx.error) testId="canvas-state"
      canvas id="score" surface=shader(src="assets/score.wgsl", level=step, tint=[0, 0.5, 1]) height=80
`);
  const root = makeRoot({expiresAt: Math.floor(Date.now() / 1000) + 86400});
  write('delivery.json', JSON.stringify(bootstrapFor({root_text: root})));
}

async function checkDelivery(page, site) {
  const name = readdirSync(join(site, 'assets')).find(name => /^app\..*\.wasm$/.test(name));
  expect(name).toBeDefined();
  const wasm = 'assets/' + name;
  const code = readFileSync(join(site, wasm));
  const html = readFileSync(join(site, 'index.html'), 'utf8').replace('<body>', '<body><h1>Updated scores</h1>');
  const release = makeRelease({seq: 1, payloads: {'index.html': html, [wasm]: code}});
  const result = await page.evaluate(async ({release, wasm, now}) => {
    const {createDeliveryClient} = await import('/delivery.js');
    const bootstrap = await (await fetch('/delivery.json')).json();
    const client = createDeliveryClient({bootstrap, storage: localStorage, nowSec: () => now});
    const digest = JSON.parse(release.manifest).assets[wasm].sha256;
    const original = release.blobs[digest];
    // Change one byte of the Wasm magic number under the original signed digest.
    release.blobs[digest] = 'B' + original.slice(1);
    const error = await client.applySignedBundle(release).then(() => '', e => e.message);
    release.blobs[digest] = original;
    await client.applySignedBundle(release);
    await client.launch();
    const screen = new TextDecoder().decode(await client.openAsset('index.html'));
    const doc = new DOMParser().parseFromString(screen, 'text/html');
    document.body.prepend(doc.querySelector('h1'));
    return {error, bytes: (await client.openAsset(wasm)).length};
  }, {release, wasm, now: NOW});
  expect(result).toEqual({error: 'blob SHA-256 mismatch', bytes: code.length});
  await page.getByRole('heading', {name: 'Updated scores'}).waitFor();
}

async function drawnPixel(page) {
  await page.getByText('drawn', {exact: true}).waitFor({timeout: 30000});
  const canvas = page.locator('canvas');
  await canvas.waitFor({state: 'visible'});
  const image = await canvas.screenshot();
  return page.evaluate(async bytes => {
    const bitmap = await createImageBitmap(new Blob([bytes], {type: 'image/png'}));
    const ctx = new OffscreenCanvas(1, 1).getContext('2d');
    ctx.drawImage(bitmap, -Math.floor(bitmap.width / 2), -Math.floor(bitmap.height / 2));
    return [...ctx.getImageData(0, 0, 1, 1).data];
  }, new Uint8Array(image));
}

test('Swift and Kotlin run with a module, canvas, signed updates and a session actor in Chrome', () =>
  withBrowserApp('compiled-score', async (root, browser) => {
    for (const [lang, ext] of [['swift', 'swift'], ['kotlin', 'kt']]) {
      const found = ext === 'kt' ? process.env.EXACT_JAVA_HOME && process.env.EXACT_KOTLIN_HOME : process.env.EXACT_SWIFT_WASM_SDK;
      if (!found && process.env.EXACT_REQUIRE_ALL_LANGS !== '1') continue;
      const app = join(root, lang);
      const site = join(root, lang + '-site');
      prepare(app, ext, false);
      const page = await publishedPage(app, site, browser);
      await page.getByText(lang + ':web:1:41', {exact: true}).waitFor();
      const [red, green, blue] = await drawnPixel(page);
      expect(red).toBeLessThan(20);
      expect(green).toBeGreaterThan(100);
      expect(blue).toBeGreaterThan(230);
      await checkDelivery(page, site);
      await page.context().close();

      const actor = join(root, lang + '-actor');
      prepare(actor, ext, true);
      const session = await publishedPage(actor, actor + '-site', browser);
      await session.getByText(lang + ':web:1:10', {exact: true}).waitFor();
      await session.getByTestId('bump').click();
      await session.getByText(lang + ':web:2:30', {exact: true}).waitFor();
      await session.context().close();
    }
  }, {args: [
    '--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--use-angle=swiftshader',
    '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--disable-vulkan-surface',
  ]}), 600000);
