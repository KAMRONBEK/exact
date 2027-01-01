// A Contract app loads uploads into a running world, converted before or by the page (LLP 1183.007 L6):
// the page, the game and both converters are the ones that ship.
import { afterAll, beforeAll, expect, setDefaultTimeout, test } from 'bun:test';
import { createServer } from 'node:http';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { decodePng } from '../../../tools/browser/png.mjs';
import { serveStatic, staticPublication } from '../../../web/serve/serve.mjs';
import { webPublisher } from '../../../web/tests/support/browser.mjs';
import { serve } from '../build.mjs';
import { assertMessagesRun, ownedCases } from './messages.mjs';

setDefaultTimeout(60_000);
const root = resolve(import.meta.dir, '../../..');
// The headless shell presents a WebGPU canvas only when Skia draws with Vulkan too.
const SOFTWARE = ['--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--use-angle=swiftshader', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--disable-vulkan-surface'];
// The page can lose the worker's device, for good with 'forever', and hears of each one it asks for and loses.
const LOSING = `{
const ask = GPUAdapter.prototype.requestDevice, devices = new BroadcastChannel('devices');
let forever = false;
GPUAdapter.prototype.requestDevice = async function(...args) {
  if (forever) throw Error('no device');
  const device = await ask.apply(this, args);
  new BroadcastChannel('lose').onmessage = ({ data }) => { forever = data === 'forever'; device.destroy(); };
  device.lost.then(() => devices.postMessage('lost'));
  devices.postMessage('devices');
  return device;
};
// The frames and replies in their order.
const order = new BroadcastChannel('order'), draws = GPUCanvasContext.prototype, texture = draws.getCurrentTexture, post = postMessage;
let ran = [];
order.onmessage = () => order.postMessage(ran);
draws.getCurrentTexture = function() {
  if (ran.at(-1) !== 'frame') ran.push('frame');
  return texture.call(this);
};
globalThis.postMessage = (data, ...rest) => { if (data.type === 'reply') ran.push('reply'); post(data, ...rest); };
}
`;
/** Counts the page's devices and the ones it lost, from before its worker starts. */
async function countDevices(page) {
  await page.route('**/worker.mjs', async route => {
    const response = await route.fetch();
    await route.fulfill({ response, body: LOSING + await response.text() });
  });
  await page.addInitScript(() => {
    window.devices = window.lost = 0;
    new BroadcastChannel('devices').onmessage = ({ data }) => { window[data]++; };
  });
}
const APP = `component App:
  mutation shown as shape bool
  mutation aside as shape bool
  state file = ""
  state mounted = true
  action load(url: string):
    send shown = loadModel("world", "stage", url)
  action other:
    send aside = loadModel("world", "stage", "/models/slow.model")
  action elsewhere:
    send shown = loadModel("world", "attic", "/models/red.model")
  action clear:
    send shown = unloadModel("world", "stage")
  action leave:
    mounted = false
  action name(value: string):
    file = value
  action chosen(files: Picked[]):
    match first(files)
      case some(picked):
        send shown = loadModel("world", "stage", picked.path)
      case none:
        file = ""
  view:
    column:
      if mounted:
        canvas surface=world(allowFallback=true) width=240 height=240
${['red', 'blue', 'green', 'large', 'missing', 'slow'].map(name => `      button "${name}" press=load("/models/${name}.model") testId="${name}"\n`).join('')}      input value=file input=name testId="file" aria-label="File"
      input type="file" accept=".glb" change=chosen testId="choose" aria-label="Model"
      button "Picked" press=load(file) testId="picked"
      button "Other" press=other testId="other"
      button "Elsewhere" press=elsewhere testId="elsewhere"
      button "Clear" press=clear testId="clear"
      button "Leave" press=leave testId="leave"
      text (failed(shown) ? "refused" : pending(shown) ? "loading" : (shown ?? false) ? "shown" : "empty") testId="answer"
      text match failure(shown) { case some(why) => why.message, case none => "" } testId="why"
      text match failure(aside) { case some(why) => why.message, case none => "" } testId="aside"
`;
// The app offers a model's animations and plays the chosen one, or the first of a new model.
const MOVING = `type Play = { name: string, duration: number }
component App:
  mutation model as shape LoadedModel then begin
  mutation plain as shape bool
  action begin(loaded: LoadedModel):
    match first(loaded.clips)
      case some(clip):
        play(clip)
      case none:
        postMessage("rest", "world")
  action play(clip: ModelClip):
    sendGameMessage("world", "play", Play(name=clip.name, duration=clip.duration))
  action load(url: string):
    send model = loadModel("world", "stage", url)
  action clear:
    send model = unloadModel("world", "stage")
  action simple:
    send plain = loadModel("world", "stage", "/models/still.model")
  view:
    column:
      canvas surface=world(allowFallback=true) width=240 height=240
${['moving', 'still', 'other', 'large'].map(name => `      button "${name}" press=load("/models/${name}.model") testId="${name}"\n`).join('')}      button "Clear" press=clear testId="clear"
      button "Simple" press=simple testId="simple"
      text (failed(model) ? "refused" : pending(model) ? "loading" : "ready") testId="state"
      text ((plain ?? false) ? "shown" : "") testId="plain"
      text match failure(model) { case some(why) => why.message, case none => "" } testId="why"
      match model
        case some(loaded):
          text (loaded.shown ? "shown" : "empty") testId="answer"
          for clip in loaded.clips key=clip.name:
            button \`\${clip.name} \${clip.duration} s\` press=play(clip) testId="clip"
        case none:
          text "nothing" testId="answer"
`;
// Each row has a mutation of its own.
const ROWS = `component App:
  view:
    column:
      canvas surface=world(allowFallback=true) width=240 height=240
      for file in ["moving", "other"] key=file:
        Row(file=file)
component Row(file: string):
  mutation model as shape LoadedModel
  action load:
    send model = loadModel("world", "stage", \`/models/\${file}.model\`)
  action clear:
    send model = unloadModel("world", "stage")
  view:
    row:
      button "Load" press=load testId=\`load-\${file}\`
      button "Clear" press=clear testId=\`clear-\${file}\`
      text match model { case some(loaded) => \`\${loaded.shown} \${loaded.clips.map(c => c.name).join(", ")}\`, case none => "" } testId=\`answer-\${file}\`
`;
const PICKER = `export const implementation = () => ({
  pickFiles: files => files.map(file => ({ path: URL.createObjectURL(file), name: file.name, type: file.type, size: file.size })),
});
`;

/** A `.glb` with one flat grid of `cells` by `cells`, two units wide, that faces the camera. */
function grid(cells, { colour = [1, 1, 1, 1], picture, moves, clips = moves ? { [moves]: [1, [0, 0, 0], [1, 0, 0]] } : {} } = {}) {
  const side = cells + 1, positions = [], normals = [], uvs = [], indices = [];
  for (let y = 0; y < side; y++) for (let x = 0; x < side; x++) {
    positions.push(x / cells * 2 - 1, y / cells * 2 - 1, 0);
    normals.push(0, 0, 1);
    uvs.push(x / cells, y / cells);
  }
  for (let y = 0; y < cells; y++) for (let x = 0; x < cells; x++) {
    const at = y * side + x;
    indices.push(at, at + 1, at + side, at + 1, at + side + 1, at + side);
  }
  const views = [], parts = [];
  let length = 0;
  const view = bytes => {
    const padded = Buffer.concat([bytes, Buffer.alloc(-bytes.length & 3)]);
    views.push({ buffer: 0, byteOffset: length, byteLength: bytes.length });
    parts.push(padded);
    length += padded.length;
    return views.length - 1;
  };
  const floats = values => view(Buffer.from(new Float32Array(values).buffer));
  const accessors = [
    { bufferView: floats(positions), componentType: 5126, count: side * side, type: 'VEC3', min: [-1, -1, 0], max: [1, 1, 0] },
    { bufferView: floats(normals), componentType: 5126, count: side * side, type: 'VEC3' },
    { bufferView: floats(uvs), componentType: 5126, count: side * side, type: 'VEC2' },
    { bufferView: view(Buffer.from(new Uint32Array(indices).buffer)), componentType: 5125, count: indices.length, type: 'SCALAR' },
  ];
  const pbrMetallicRoughness = { baseColorFactor: colour, metallicFactor: 0, roughnessFactor: 1 };
  const json = {
    asset: { version: '2.0' }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }], accessors, bufferViews: views,
    meshes: [{ primitives: [{ attributes: { POSITION: 0, NORMAL: 1, TEXCOORD_0: 2 }, indices: 3, material: 0 }] }],
    materials: [{ pbrMetallicRoughness }],
  };
  if (picture) {
    json.images = [{ bufferView: view(picture), mimeType: 'image/png' }];
    json.textures = [{ source: 0 }];
    pbrMetallicRoughness.baseColorTexture = { index: 0 };
  }
  // Each animation moves the grid from one place to another in a number of seconds.
  for (const [name, [seconds, from, to]] of Object.entries(clips)) {
    const input = accessors.push({ bufferView: floats([0, seconds]), componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [seconds] }) - 1;
    const output = accessors.push({ bufferView: floats([...from, ...to]), componentType: 5126, count: 2, type: 'VEC3' }) - 1;
    (json.animations ??= []).push({ name, samplers: [{ input, output }], channels: [{ sampler: 0, target: { node: 0, path: 'translation' } }] });
  }
  json.buffers = [{ byteLength: length }];
  const text = Buffer.from(JSON.stringify(json)), padded = Buffer.concat([text, Buffer.alloc(-text.length & 3, ' ')]);
  const words = (...values) => Buffer.from(new Uint32Array(values).buffer);
  return Buffer.concat([
    words(0x46546c67, 2, 28 + padded.length + length), words(padded.length, 0x4e4f534a), padded, words(length, 0x004e4942), ...parts,
  ]);
}
/** A square PNG of one colour. */
function png(side, colour) {
  const chunk = (kind, data) => {
    const body = Buffer.concat([Buffer.from(kind), data]), out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13), row = Buffer.concat([Buffer.alloc(1), ...Array(side).fill(Buffer.from(colour))]);
  head.writeUInt32BE(side);
  head.writeUInt32BE(side, 4);
  head.set([8, 2], 8);
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array(side).fill(row)))), chunk('IEND', Buffer.alloc(0))]);
}

let dir, browser, app, moving, rows;
function run(command, env = {}) {
  const ran = Bun.spawnSync(command, { cwd: root, env: { ...process.env, ...env }, stdout: 'pipe', stderr: 'pipe' });
  expect(ran.exitCode, `${command.join(' ')}\n${ran.stdout}${ran.stderr}`).toBe(0);
}
const convert = files => run(['cargo', 'run', '-q', '--manifest-path', 'game/Cargo.toml', '-p', 'exact-game-model-preview', '--example', 'convert', '--', ...files]);
function publish(name, manifest = {}, source = APP, flags = []) {
  const home = join(dir, 'app'), site = join(dir, name);
  writeFileSync(join(home, 'app.contract'), source);
  mkdirSync(join(home, 'modules/web'), { recursive: true });
  writeFileSync(join(home, 'modules/web/index.mjs'), PICKER);
  writeFileSync(join(home, 'app.json'), JSON.stringify({
    name: 'Previewer', modules: ['app-sources'], app: { id: 'dev.exact.previewer', name: 'Previewer' }, web_worlds: { world: { dir: 'preview' } }, ...manifest,
  }));
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', home, '--out', site, '--json', ...flags], { stdout: 'pipe', stderr: 'pipe' });
  writeFileSync(`${site}.json`, built.stdout);
  return { site, passed: built.exitCode === 0, text: `${built.stdout}${built.stderr}` };
}
beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-late-models-'));
  const models = join(dir, 'models');
  mkdirSync(models);
  const files = {
    red: grid(1, { colour: [1, 0, 0, 1] }), blue: grid(1, { colour: [0, 0, 1, 1] }),
    green: grid(1, { picture: png(256, [0, 255, 0]) }), large: grid(64),
    moving: grid(1, { colour: [1, 0, 0, 1], clips: { Left: [0.5, [-1.5, 0, 0], [-1.5, 0, 0]], 'Look up ↑': [1.25, [0, 1.5, 0], [0, 1.5, 0]], Right: [2, [1.5, 0, 0], [1.5, 0, 0]] } }),
    still: grid(1, { colour: [0, 1, 0, 1] }), other: grid(1, { colour: [0, 0, 1, 1], clips: { Down: [3, [0, -1.5, 0], [0, -1.5, 0]] } }),
  };
  for (const [name, bytes] of Object.entries(files)) writeFileSync(join(models, `${name}.glb`), bytes);
  convert(Object.keys(files).map(name => join(models, `${name}.glb`)));
  run([process.execPath, 'game/web/build.mjs', '--game', 'model-preview'], { GAME_WEB_DIST: join(dir, 'app/preview') });
  app = publish('site');
  expect(app.passed, app.text).toBe(true);
  run([process.execPath, 'game/web/build.mjs', '--game', 'animated-preview'], { GAME_WEB_DIST: join(dir, 'app/animated') });
  moving = publish('moving', { web_worlds: { world: { dir: 'animated' } } }, MOVING);
  expect(moving.passed, moving.text).toBe(true);
  rows = publish('rows', { web_worlds: { world: { dir: 'animated' } } }, ROWS);
  expect(rows.passed, rows.text).toBe(true);
  browser = await suiteBrowser('chromium', { args: SOFTWARE });
}, 600_000);
afterAll(async () => {
  await browser?.close();
  rmSync(dir, { recursive: true, force: true });
});

const policy = origin => `default-src 'none'; script-src 'nonce-page' ${origin} 'wasm-unsafe-eval'; style-src 'unsafe-inline'; connect-src ${origin} blob:; worker-src blob: ${origin}`;
/** Opens a published app whose server also has the converted uploads. An `embedded` app comes from another origin, to a page with the policy of web/REFERENCE.md. */
async function opened({ site, embedded }, check) {
  const publication = embedded ? null : staticPublication(site), slow = [], requests = [];
  const store = embedded && Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: request =>
    new Response(Bun.file(join(site, new URL(request.url).pathname)), { headers: { 'access-control-allow-origin': '*' } }) });
  const server = createServer((request, response) => {
    requests.push(`${request.method} ${request.url.split('/').at(-1)}`);
    const name = /^\/models\/(\w+\.model)$/.exec(request.url)?.[1];
    if (name === 'missing.model') return void response.writeHead(404).end();
    if (name === 'slow.model') {
      // The file starts to arrive and never ends.
      const row = { ended: false };
      slow.push(row);
      response.on('close', () => { row.ended = true; });
      return void response.write('exact');
    }
    if (name) return void response.end(readFileSync(join(dir, 'models', name)));
    if (embedded) return void response.writeHead(200, { 'content-type': 'text/html', 'content-security-policy': policy(store.url.origin) }).end(
      `<!doctype html><main></main><script type="module" nonce="page">import { mount } from '${store.url}index.js'; mount(document.querySelector('main'), { shadow: false });</script>`);
    return serveStatic(site, request, response, null, null, publication);
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  const context = await browser.newContext(), page = await context.newPage(), errors = [];
  page.setDefaultTimeout(20_000);
  page.on('pageerror', error => errors.push(error.message));
  await countDevices(page);
  try {
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    await page.waitForFunction(() => window.devices === 1 && !document.querySelector('canvas').closest('[inert]'));
    await check({
      page,
      slow,
      requests,
      choose: (name, buffer) => page.getByTestId('choose').setInputFiles({ name, mimeType: 'model/gltf-binary', buffer }),
      press: id => page.getByTestId(id).click(),
      async answers(answer, why = '') {
        await page.waitForFunction(answer => document.querySelector('[data-testid=answer]').textContent === answer, answer);
        expect(await page.getByTestId('why').textContent()).toBe(why);
      },
      /** Waits until the middle of the canvas has this colour, by the names of its bright channels. */
      async draws(colour) {
        let now;
        for (const end = Date.now() + 15_000; Date.now() < end && now !== colour; await Bun.sleep(50)) {
          const { width, height, data } = decodePng(await page.locator('canvas').screenshot());
          const at = (Math.floor(height / 2) * width + Math.floor(width / 2)) * 4;
          now = ['red', 'green', 'blue'].filter((_, i) => data[at + i] > 60).join(' ') || 'empty';
        }
        expect(now).toBe(colour);
      },
    });
    expect(errors).toEqual([]);
  } finally {
    await context.close();
    store?.stop(true);
    await new Promise(done => server.close(done));
  }
}

test('an app fills, replaces and empties a place, and hears each refusal in words', async () => {
  await opened(app, async ({ press, answers, draws }) => {
    await draws('empty');
    await press('red');
    await answers('shown');
    await draws('red');
    await press('large');
    await answers('refused', 'the model needs 4225 vertices, and its place has 4096; fix: load a smaller model, or reserve more in `LateModels`');
    await draws('red');
    await press('green');
    await answers('shown');
    await draws('green');
    await press('elsewhere');
    await answers('refused', 'the game reserves no place of this name; fix: add the name to `LateModels::places`, or use one that is there');
    await press('missing');
    await answers('refused', "the model's file answered 404");
    await draws('green');
    await press('clear');
    await answers('empty');
    await draws('empty');
  });
});

test('a load that a later request or a leaving canvas overtakes ends its download', async () => {
  await opened(app, async ({ page, slow, press, answers, draws }) => {
    const waits = async (count, ended) => {
      for (const end = Date.now() + 10_000; Date.now() < end; await Bun.sleep(20)) {
        if (slow.length === count && slow.at(-1).ended === ended) return;
      }
      throw Error(`download ${count} should ${ended ? 'end' : 'run'}: ${JSON.stringify(slow)}`);
    };
    await press('slow');
    await waits(1, false);
    await answers('loading');
    await press('red');
    await answers('shown');
    await waits(1, true);
    await draws('red');
    await press('slow');
    await waits(2, false);
    await press('clear');
    await answers('empty');
    await waits(2, true);
    await draws('empty');
    await press('slow');
    await waits(3, false);
    await press('leave');
    await answers('refused', 'the canvas left the page');
    await waits(3, true);
  });
});

test('a load that a later one overtakes says so in a browser that hides why its download ended', async () => {
  await opened(app, async ({ page, slow, press, answers }) => {
    // WebKit rejects both promises with an AbortError, whatever the reason of the abort.
    await page.evaluate(() => {
      const native = window.fetch;
      window.fetch = async (url, options) => {
        const hide = promise => promise.catch(why => { throw options?.signal?.aborted ? new DOMException('Fetch is aborted', 'AbortError') : why; });
        const response = await hide(native(url, options)), read = response.arrayBuffer.bind(response);
        response.arrayBuffer = () => hide(read());
        return response;
      };
    });
    await press('other');
    for (const end = Date.now() + 10_000; Date.now() < end && !slow.length;) await Bun.sleep(20);
    await press('red');
    await answers('shown');
    await page.waitForFunction(() => document.querySelector('[data-testid=aside]').textContent);
    expect(await page.getByTestId('aside').textContent()).toBe('another load or an unload took this place before the model was on the device');
  });
});

const CONVERTER = ['GET convert.mjs', 'GET convert-worker.mjs', 'GET convert.wasm'];

test('a chosen .glb shows without a server, and only then does the page fetch the converter', async () => {
  await opened(app, async ({ requests, press, choose, answers, draws }) => {
    await press('red');
    await answers('shown');
    expect(requests.filter(request => request.includes('convert'))).toEqual([]);
    const before = requests.length;
    // The page's limits make this picture smaller, to the side the game has a layer for.
    await choose('green.glb', grid(1, { picture: png(2048, [0, 255, 0]) }));
    await answers('shown');
    await draws('green');
    expect(requests.slice(before)).toEqual(CONVERTER);
    await press('clear');
    await answers('empty');
    await draws('empty');
  });
});

test('an app embedded from another origin converts a chosen .glb', async () => {
  const built = publish('embedded', {}, APP, ['--embed']);
  expect(built.passed, built.text).toBe(true);
  await opened({ ...built, embedded: true }, async ({ choose, answers, draws }) => {
    await choose('blue.glb', grid(1, { colour: [0, 0, 1, 1] }));
    await answers('shown');
    await draws('blue');
  });
});

test('a file that is no model is refused in words, and the page goes on', async () => {
  await opened(app, async ({ page, choose, press, answers, draws }) => {
    const blue = grid(1, { colour: [0, 0, 1, 1] }), heard = {};
    for (const [name, bytes] of Object.entries({
      cut: blue.subarray(0, blue.length - 40), empty: Buffer.alloc(0), notes: Buffer.from('not a model'), large: grid(64), moving: grid(1, { moves: 'Spin' }),
    })) {
      await press('red');
      await answers('shown');
      await choose(`${name}.glb`, bytes);
      await page.waitForFunction(() => document.querySelector('[data-testid=why]').textContent);
      heard[name] = await page.getByTestId('why').textContent();
      await draws('red');
    }
    const fix = '; fix: export glTF triangles with embedded geometry, then embed PNG, JPEG or KTX2 images or use relative PNG files';
    expect(heard).toEqual({
      cut: `GLB declared length differs from its bytes${fix}`,
      empty: `GLB length outside 20 bytes to 128 MiB${fix}`,
      notes: `GLB length outside 20 bytes to 128 MiB${fix}`,
      large: 'the model needs 4225 vertices, and its place has 4096; fix: load a smaller model, or reserve more in `LateModels`',
      moving: 'the model has joints, animations or morph targets, and its place draws still models; fix: load a still model, or reserve the place with `Solids::animated_models`',
    });
  });
});

test('a file that starts like a converted model keeps to the page limits', async () => {
  // The first file of its page, so nothing has fetched the converter.
  await opened(app, async ({ page, choose, answers }) => {
    await choose('essay.glb', Buffer.from('Every model has its own story.'));
    await answers('refused', 'expected binary glTF version 2; fix: export glTF triangles with embedded geometry, then embed PNG, JPEG or KTX2 images or use relative PNG files');
  });
  await opened(app, async ({ page, press, answers, draws }) => {
    const big = join(dir, 'big.glb');
    writeFileSync(big, 'E');
    truncateSync(big, 64 * 1024 * 1024 + 1);
    await page.getByTestId('choose').setInputFiles(big);
    await answers('refused', 'the file has 67108865 bytes, and this page takes 67108864; fix: choose a smaller file, or raise `file_bytes` under `glb` in page.mjs');
    await press('red');
    await answers('shown');
    await draws('red');
  });
});

test('a conversion ends when it takes too long, or when a later request takes its place', async () => {
  await opened(app, async ({ page, choose, press, answers, draws }) => {
    const model = grid(1, { colour: [0, 0, 1, 1] });
    let runs = 0;
    await page.route('**/convert-worker.mjs', route => {
      runs++;
      return route.fulfill({ contentType: 'text/javascript', body: 'postMessage({ ready: true }); for (;;);' });
    });
    const converts = async count => { for (const end = Date.now() + 10_000; Date.now() < end && runs < count;) await Bun.sleep(20); };
    await choose('blue.glb', model);
    await converts(1);
    await answers('loading');
    const converting = () => page.workers().filter(worker => worker.url().endsWith('/convert-worker.mjs')).length;
    expect(converting()).toBe(1);
    await press('red');
    await answers('shown');
    await draws('red');
    // The browser takes a moment to end a worker that never yields.
    for (const end = Date.now() + 10_000; Date.now() < end && converting();) await Bun.sleep(20);
    expect(converting()).toBe(0);
    await choose('blue.glb', model);
    await converts(2);
    await answers('loading');
    await press('clear');
    await answers('empty');
    for (const end = Date.now() + 10_000; Date.now() < end && converting();) await Bun.sleep(20);
    expect(converting()).toBe(0);
    await press('red');
    await answers('shown');
    await page.evaluate(() => {
      const wait = window.setTimeout;
      window.setTimeout = (run, ms, ...given) => wait(run, ms === 30_000 ? 200 : ms, ...given);
    });
    await choose('blue.glb', model);
    await answers('refused', 'the model took more than 30 s to convert; fix: export a smaller model, or raise `seconds` under `glb` in page.mjs');
    await page.unroute('**/convert-worker.mjs');
    // The time that the converter takes to arrive does not count.
    await page.route('**/convert-worker.mjs', route => route.fulfill({ contentType: 'text/javascript', body: "setTimeout(postMessage, 1000, { error: 'arrived late' });" }));
    await choose('blue.glb', model);
    await answers('refused', 'arrived late');
    await page.unroute('**/convert-worker.mjs');
    await page.route('**/convert.wasm', route => route.fulfill({ status: 404 }));
    await choose('blue.glb', model);
    await answers('refused', 'the model converter answered 404; fix: serve convert.wasm beside host.mjs');
    await page.unroute('**/convert.wasm');
    await draws('red');
    await choose('blue.glb', model);
    await answers('shown');
    await draws('blue');
  });
});

test('a conversion ends with the session of its canvas', async () => {
  await opened(app, async ({ page, choose, press, answers }) => {
    await page.route('**/convert-worker.mjs', route => route.fulfill({ contentType: 'text/javascript', body: 'postMessage({ ready: true }); for (;;);' }));
    // Well before the 30 s that a conversion may take.
    const converts = async count => {
      const converting = () => page.workers().filter(worker => worker.url().endsWith('/convert-worker.mjs')).length;
      for (const end = Date.now() + 10_000; Date.now() < end && converting() !== count;) await Bun.sleep(20);
      expect(converting()).toBe(count);
    };
    await choose('blue.glb', grid(1));
    await converts(1);
    await press('leave');
    await answers('refused', 'the canvas left the page');
    await converts(0);
  });
});

test('the build refuses a limit that no conversion has, and a game with no place for a model', () => {
  for (const [name, set, glb, why] of [
    ['fixtures/model-preview', "large_pictures: 'shrink'", 'triangle: 5', '`triangle` is no limit of a conversion; fix: name a field'],
    ['web/fixture', '\n  keys:', '\n  glb: true, keys:', 'takes GLB files and reserves no place for a model; fix: add exact_game_web::export_models!(places);'],
  ]) {
    const home = join(dir, `refused-${basename(name)}`), fixture = join(root, 'game', name), page = readFileSync(join(fixture, 'page.mjs'), 'utf8');
    expect(page).toContain(set);
    cpSync(fixture, home, { recursive: true, filter: file => !['dist', 'target'].includes(basename(file)) });
    writeFileSync(join(home, 'page.mjs'), page.replace(set, glb));
    const built = Bun.spawnSync([process.execPath, 'game/web/build.mjs', '--game', home], { cwd: root, env: { ...process.env, GAME_WEB_DIST: join(home, 'dist') }, stdout: 'pipe', stderr: 'pipe' });
    expect(built.exitCode).not.toBe(0);
    expect(`${built.stdout}${built.stderr}`).toContain(why);
  }
}, 600_000);

test('a lost device has its model again without the app', async () => {
  await opened(app, async ({ page, press, answers, draws }) => {
    await press('blue');
    await answers('shown');
    await draws('blue');
    await page.evaluate(() => new BroadcastChannel('lose').postMessage(1));
    await page.waitForFunction(() => window.devices === 2);
    await draws('blue');
    await answers('shown');
    await press('red');
    await answers('shown');
    await draws('red');
  });
});

test('a picked file loads by its blob: URL under a content policy', async () => {
  const built = publish('strict', { host: { web: { csp: { 'connect-src': ['https://api.example.com'] } } } });
  expect(built.passed, built.text).toBe(true);
  await opened(built, async ({ page, press, choose, answers, draws }) => {
    const bytes = readFileSync(join(dir, 'models/red.model')).toString('base64');
    const url = await page.evaluate(bytes => URL.createObjectURL(new Blob([Uint8Array.fromBase64?.(bytes) ?? Uint8Array.from(atob(bytes), c => c.charCodeAt(0))])), bytes);
    await page.getByTestId('file').fill(url);
    await press('picked');
    await answers('shown');
    await draws('red');
    await choose('blue.glb', grid(1, { colour: [0, 0, 1, 1] }));
    await answers('shown');
    await draws('blue');
  });
});

test('an app lists the animations of the model in its place and plays the one a person chooses', async () => {
  await opened(moving, async ({ page, press }) => {
    const text = id => page.getByTestId(id).allTextContents();
    const becomes = (state, answer) => page.waitForFunction(([state, answer]) => {
      const text = id => document.querySelector(`[data-testid=${id}]`)?.textContent;
      return text('state') === state && text('answer') === answer;
    }, [state, answer]).catch(async () => { throw Error(`${await text('state')} ${await text('answer')} ${await text('why')}`); });
    // A model at rest covers only the middle.
    const at = { left: [0.1, 0.5], up: [0.5, 0.1], right: [0.9, 0.5], down: [0.5, 0.9], middle: [0.5, 0.5] };
    /** Waits until each side of the canvas has the colour wanted there, and no other side has one. */
    const draws = async wanted => {
      let now;
      for (const end = Date.now() + 15_000; Date.now() < end && !Bun.deepEquals(now, wanted); await Bun.sleep(50)) {
        const { width, height, data } = decodePng(await page.locator('canvas').screenshot());
        now = Object.fromEntries(Object.entries(at).flatMap(([side, [x, y]]) => {
          const pixel = (Math.floor(height * y) * width + Math.floor(width * x)) * 4;
          const colour = ['red', 'green', 'blue'].filter((_, i) => data[pixel + i] > 60).join(' ');
          return colour ? [[side, colour]] : [];
        }));
      }
      expect(now).toEqual(wanted);
    };
    const three = ['Left 0.5 s', 'Look up ↑ 1.25 s', 'Right 2 s'];
    await press('moving');
    await becomes('ready', 'shown');
    expect(await text('clip')).toEqual(three);
    await draws({ left: 'red' });
    await page.getByTestId('clip').nth(1).click();
    await draws({ up: 'red' });
    await page.getByTestId('clip').nth(2).click();
    await draws({ right: 'red' });
    // A refused model leaves the old one, and the list stays its list.
    await press('large');
    await becomes('refused', 'shown');
    expect(await text('clip')).toEqual(three);
    await draws({ right: 'red' });
    await press('other');
    await becomes('ready', 'shown');
    expect(await text('clip')).toEqual(['Down 3 s']);
    await draws({ down: 'blue' });
    await press('still');
    await becomes('ready', 'shown');
    expect(await text('clip')).toEqual([]);
    await draws({ middle: 'green' });
    await press('moving');
    await becomes('ready', 'shown');
    expect(await text('clip')).toEqual(three);
    await press('clear');
    await becomes('ready', 'empty');
    expect(await text('clip')).toEqual([]);
    await draws({});
    // A mutation of a bool in the same app hears only that the model is shown.
    await press('simple');
    await page.waitForFunction(() => document.querySelector('[data-testid=plain]').textContent === 'shown');
  });
});

test('each row of a list hears the animations of the model it loads', async () => {
  await opened(rows, async ({ page, press }) => {
    const hears = (row, answer) => page.waitForFunction(([row, answer]) => document.querySelector(`[data-testid=answer-${row}]`).textContent === answer, [row, answer]);
    await press('load-moving');
    await hears('moving', 'true Left, Look up ↑, Right');
    await press('load-other');
    await hears('other', 'true Down');
    await hears('moving', 'true Left, Look up ↑, Right');
    await press('clear-moving');
    await hears('moving', 'false ');
  });
});

/** Opens the game's own page with its clock held. */
async function held(check) {
  const server = serve(0, join(dir, 'app/preview')), page = await browser.newPage();
  page.setDefaultTimeout(20_000);
  await countDevices(page);
  try {
    await page.goto(`http://127.0.0.1:${server.port}/index.html?held&allow-fallback`);
    await page.evaluate(async () => { await window.game; });
    await check(page, readFileSync(join(dir, 'models/green.model')));
  } finally {
    await page.close();
    server.stop(true);
  }
}
const lose = async (page, how = 'once') => {
  const before = await page.evaluate(how => {
    new BroadcastChannel('lose').postMessage(how);
    return window.lost;
  }, how);
  await page.waitForFunction(before => window.lost > before, before);
};
/** The end of a call on the game: its error, '' without one, or 'no answer'. */
const ends = (page, name, ...args) => page.evaluate(async ([name, args]) => {
  const game = await window.game, call = game[name](...args.map(arg => Array.isArray(arg) ? Uint8Array.from(arg) : arg));
  return Promise.race([call.then(() => '', String), new Promise(done => setTimeout(done, 15_000, 'no answer'))]);
}, [name, args]);

test('a page that takes no .glb ships nothing of the converter', async () => {
  const home = join(dir, 'converted-only'), fixture = join(root, 'game/fixtures/model-preview'), dist = join(home, 'dist');
  cpSync(fixture, home, { recursive: true, filter: file => !['dist', 'target'].includes(basename(file)) });
  const page = readFileSync(join(fixture, 'page.mjs'), 'utf8'), without = page.replace(/^  glb: .*\n/m, '');
  expect(without).not.toBe(page);
  writeFileSync(join(home, 'page.mjs'), without);
  run([process.execPath, 'game/web/build.mjs', '--game', home], { GAME_WEB_DIST: dist });
  const naming = folder => readdirSync(folder).filter(name => /^convert/.test(name) || (/\.(mjs|html)$/.test(name) && /convert\.mjs|EXASBND1|AbortController\(\)[^]*took this place/.test(readFileSync(join(folder, name), 'utf8'))));
  expect(naming(join(dir, 'app/preview'))).toContain('convert.wasm');
  expect(naming(join(dir, 'app/preview')).length).toBeGreaterThan(3);
  expect(naming(dist)).toEqual([]);
}, 600_000);

test("a page's own script loads into a held world", async () => {
  const messages = JSON.parse(readFileSync(join(root, 'game/web/messages.json')));
  await held(async (page, model) => {
    const ran = await ownedCases({ page, model }, messages, 'models');
    const owned = Object.fromEntries(Object.entries(messages).filter(([, message]) => message['@capability'] === 'models'));
    assertMessagesRun(owned, { models: Object.keys(ran) });
  });
});

test('requests for a place run in the order of their calls once a .glb was loaded', async () => {
  await held(async (page, green) => {
    const glb = [...grid(1)], overtaken = 'another load or an unload took this place before the model was on the device';
    expect(await ends(page, 'loadModel', 'stage', glb)).toBe('');
    const ran = await page.evaluate(async ([glb, model]) => {
      const game = await window.game, end = call => call.then(() => '', why => why.message.replace(/^Error: /, ''));
      const load = file => end(game.loadModel('stage', Uint8Array.from(file))), unload = () => end(game.unloadModel('stage'));
      return [
        await Promise.all([load(model), unload()]),
        await Promise.all([load(glb), unload()]),
        await Promise.all([load(glb), load(model)]),
      ];
    }, [glb, [...green]]);
    expect(ran).toEqual(Array(3).fill([overtaken, '']));
  });
});

test('an unload is answered after the frame without the model', async () => {
  await held(async (page, model) => {
    expect(await ends(page, 'loadModel', 'stage', [...model])).toBe('');
    // A suspended world draws no frame, so the unload has no answer when `state`, asked later, has one.
    const early = await page.evaluate(async () => {
      const game = await window.game;
      await game.suspend(true);
      let answered = false;
      const gone = game.unloadModel('stage').then(() => { answered = true; });
      await game.state();
      const early = answered;
      await game.suspend(false);
      await gone;
      return early;
    });
    expect(early).toBe(false);
  });
});

test('a load after an unload waits for the frame of the empty place', async () => {
  const red = readFileSync(join(dir, 'models/red.model'));
  await held(async page => {
    expect(await ends(page, 'loadModel', 'stage', [...red])).toBe('');
    // A suspended world draws no frame, so both requests wait together.
    const ran = await page.evaluate(async model => {
      const game = await window.game, order = new BroadcastChannel('order');
      await game.suspend(true);
      const both = [game.unloadModel('stage'), game.loadModel('stage', Uint8Array.from(model))];
      await game.suspend(false);
      await Promise.all(both);
      const ran = new Promise(done => { order.onmessage = ({ data }) => done(data); });
      order.postMessage('read');
      return ran;
    }, [...red]);
    expect(ran.slice(-4)).toEqual(['frame', 'reply', 'frame', 'reply']);
  });
});

test('a held world whose device is lost answers a load and an unload', async () => {
  await held(async (page, model) => {
    await lose(page);
    expect(await ends(page, 'loadModel', 'stage', [...model])).toBe('');
    await lose(page);
    expect(await ends(page, 'unloadModel', 'stage')).toBe('');
    expect(await page.evaluate(() => window.devices)).toBe(3);
  });
});

test('a world that failed refuses a load in words', async () => {
  await held(async (page, model) => {
    await lose(page, 'forever');
    expect(await ends(page, 'loadModel', 'stage', [...model])).toContain('the device was lost five times');
    expect(await ends(page, 'loadModel', 'stage', [...model])).toContain('session stopped or failed');
  });
});

test('the converter writes beside an upload of any name, never over it', () => {
  const upload = readFileSync(join(dir, 'models/red.glb')), folder = join(dir, 'a.glb');
  mkdirSync(folder);
  for (const name of ['Chair.GLB', 'upload']) writeFileSync(join(folder, name), upload);
  convert(['Chair.GLB', 'upload'].map(name => join(folder, name)));
  for (const name of ['Chair', 'upload']) expect(readFileSync(join(folder, `${name}.model`)).length).toBeGreaterThan(0);
  for (const name of ['Chair.GLB', 'upload']) expect(readFileSync(join(folder, name)).equals(upload)).toBe(true);
  const taken = join(folder, 'taken.model');
  writeFileSync(taken, upload);
  expect(() => convert([taken])).toThrow('has the name of its result');
  expect(readFileSync(taken).equals(upload)).toBe(true);
});

test('a game without a place refuses the call when the app is built', () => {
  const bridge = join(dir, 'app/preview/bridge.json'), { models, ...rest } = JSON.parse(readFileSync(bridge));
  expect(models).toBe(true);
  writeFileSync(bridge, JSON.stringify(rest));
  try {
    const built = publish('without');
    expect(built.passed).toBe(false);
    expect(built.text).toContain('The game `world` reserves no place for a model.');
  } finally {
    writeFileSync(bridge, JSON.stringify({ models, ...rest }));
  }
});
