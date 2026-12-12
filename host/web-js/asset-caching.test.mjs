// Author asset content-hashing in web-js builds (LLP 1153.004) and ETag revalidation in dev servers (#2329).
import { afterEach, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createNetServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng } from '../../scripts/png.mjs';
import { resolveApp } from '../../scripts/app.mjs';
import { canonicalBytes, webRelease } from '../../scripts/deploy.mjs';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { open } from '../../scripts/agent.mjs';
import { spawnOwned, stopAll } from '../../scripts/test-children.mjs';
import { compressionCache, isDevAsset, sendDevBody } from '../web/compression.mjs';
import { sendStaticBody, serveBuildTree } from '../web/serve.mjs';
import { servedAssetNames } from './dev-gallery.mjs';
import { filesystemRead } from '../../scripts/filesystem.mjs';
import {
  builtFile, collectMediaAssetHashes, contentName, createAssetHasher,
  rewriteCssAssets, rewriteHtmlHrefAssets, rewriteManifestAssets, rewriteSoundTable,
} from './content-names.mjs';
import { webCompiler } from './module.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

const pngBytes = (w = 32, h = 32, r = 200) => {
  const data = new Uint8Array(w * h * 4);
  for (let i = 0; i < data.length; i += 4) { data[i] = r; data[i + 1] = 40; data[i + 2] = 60; data[i + 3] = 255; }
  return encodePng({ width: w, height: h, data });
};

const wavBytes = (samples = 882, rate = 44100) => {
  const dataSize = samples * 2, buf = Buffer.alloc(44 + dataSize);
  buf.write('RIFF', 0); buf.writeUInt32LE(36 + dataSize, 4); buf.write('WAVE', 8);
  buf.write('fmt ', 12); buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20);
  buf.writeUInt16LE(1, 22); buf.writeUInt32LE(rate, 24); buf.writeUInt32LE(rate * 2, 28);
  buf.writeUInt16LE(2, 32); buf.writeUInt16LE(16, 34);
  buf.write('data', 36); buf.writeUInt32LE(dataSize, 40);
  return buf;
};

const freePort = () => new Promise(ok => {
  const s = createNetServer();
  s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)); });
});

afterEach(() => stopAll());

test('contentName handles extensionless names, dotted directories, and leading-dot basenames', () => {
  const bytes = Buffer.from('hello');
  expect(contentName('assets/hero.png', bytes)).toMatch(/^assets\/hero-[A-Za-z0-9_-]{8}\.png$/);
  expect(contentName('assets/v1.0/logo.png', bytes)).toMatch(/^assets\/v1\.0\/logo-[A-Za-z0-9_-]{8}\.png$/);
  expect(contentName('assets/v1.0/README', bytes)).toMatch(/^assets\/v1\.0\/README-[A-Za-z0-9_-]{8}$/);
  expect(contentName('README', bytes)).toMatch(/^README-[A-Za-z0-9_-]{8}$/);
  expect(contentName('assets/.hidden', bytes)).toMatch(/^assets\/\.hidden-[A-Za-z0-9_-]{8}$/);
});

test('asset hasher and rewriters preserve prefixes/queries, skip unsafe or HTML paths, and handle collisions', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-asset-hasher-'));
  try {
    mkdirSync(join(dir, 'assets/v1.0'), { recursive: true });
    writeFileSync(join(dir, 'secret.txt'), 'nope');
    writeFileSync(join(dir, 'assets/hero.png'), 'hero-bytes');
    writeFileSync(join(dir, 'assets/my pic.png'), 'space-bytes');
    writeFileSync(join(dir, 'assets/v1.0/README'), 'no-ext');
    writeFileSync(join(dir, 'assets/frame.html'), '<p>hi</p>');
    writeFileSync(join(dir, 'assets/.hidden.png'), 'hidden');
    symlinkSync(join(dir, 'secret.txt'), join(dir, 'assets/escape.txt'));
    const collisionBytes = Buffer.from('collide');
    writeFileSync(join(dir, 'assets/collide.png'), collisionBytes);
    writeFileSync(join(dir, contentName('assets/collide.png', collisionBytes)), 'other-content');

    const files = {};
    const assets = createAssetHasher(dir, files);

    const hero = assets.rewrite('./assets/hero.png?v=1#top');
    expect(hero).toMatch(/^\.\/assets\/hero-[A-Za-z0-9_-]{8}\.png\?v=1#top$/);
    expect(existsSync(join(dir, 'assets/hero.png'))).toBe(true);
    expect(existsSync(join(dir, files['assets/hero.png']))).toBe(true);

    expect(assets.rewrite('/assets/hero.png')).toBe('/' + files['assets/hero.png']);
    expect(assets.rewrite('assets/my%20pic.png?q=2')).toMatch(/^assets\/my%20pic-[A-Za-z0-9_-]{8}\.png\?q=2$/);
    expect(assets.rewrite('assets/v1.0/README')).toMatch(/^assets\/v1\.0\/README-[A-Za-z0-9_-]{8}$/);

    // Unsafe, missing, HTML, hidden, symlink-escape, external, and colliding paths stay untouched.
    for (const unchanged of [
      'assets/missing.png', 'assets/../secret.txt', 'assets/%2e%2e/secret.txt', 'assets/frame.html',
      'assets/.hidden.png', 'assets/escape.txt', 'assets/collide.png', 'https://example.com/assets/hero.png',
    ]) {
      expect(assets.rewrite(unchanged)).toBe(unchanged);
    }

    // CSS scanner rewrites url(...) only, leaving comments and other strings alone.
    const css = '/* url("assets/hero.png") */ .a{content:"url(assets/hero.png)";background:url("./assets/hero.png?x=1")} @font-face{src:url(assets/v1.0/README)}';
    const nextCss = rewriteCssAssets(css, assets);
    expect(nextCss).toContain('/* url("assets/hero.png") */');
    expect(nextCss).toContain('content:"url(assets/hero.png)"');
    expect(nextCss).toContain(`background:url("./${files['assets/hero.png']}?x=1")`);
    expect(nextCss).toContain(`src:url(${files['assets/v1.0/README']})`);

    // HTML link hrefs, manifest icons (including subpath mount), and sound tables.
    expect(rewriteHtmlHrefAssets('<link rel="preload" href="./assets/hero.png?a=1&amp;b=2" as="image">', assets))
      .toBe(`<link rel="preload" href="./${files['assets/hero.png']}?a=1&amp;b=2" as="image">`);
    const manifest = rewriteManifestAssets({
      icons: [{ src: '/sub/assets/hero.png' }],
      shortcuts: [{ name: 'Go', url: '/sub/go', icons: [{ src: '/sub/assets/missing.png' }] }],
    }, assets, '/sub/');
    expect(manifest.icons[0].src).toBe(`/sub/${files['assets/hero.png']}`);
    expect(manifest.shortcuts[0].icons[0].src).toBe('/sub/assets/missing.png');

    const sounds = JSON.parse(rewriteSoundTable(JSON.stringify([['assets/hero.png', 100, 44100], ['assets/missing.wav', 100, 44100]]), assets));
    expect(sounds).toEqual([['assets/hero.png', 100, 44100, files['assets/hero.png']], ['assets/missing.wav', 100, 44100]]);

    // Plan AST collector tracks direct h(), mount template params, and dynamic P(), while skipping iframe/href/hd().
    const plan = `
      function M0(p, a0) { return h(p, "img", 1, { src: a0 }, 0); }
      export default function app() {
        M0(root, "assets/hero.png");
        const f = h(root, "iframe", 0, { src: "assets/frame.html" }, 0);
        P(f, "src", () => "assets/frame.html");
        hd("t", { image: "assets/my pic.png" });
      }
    `;
    const hashes = collectMediaAssetHashes(plan, assets);
    expect(Object.keys(hashes)).toEqual(['assets/hero.png']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('sendDevBody serves /assets/* and /deck/* with ETag + no-cache + 304 + Range, keeping other routes no-store', async () => {
  expect(isDevAsset('/assets/hero.png')).toBe(true);
  expect(isDevAsset('/deck/slide.jpg')).toBe(true);
  expect(isDevAsset('/assets/frame.html')).toBe(false);
  expect(isDevAsset('/assets/frame.HTM')).toBe(false);
  expect(isDevAsset('/index.html')).toBe(false);
  expect(isDevAsset('/exact.json')).toBe(false);

  const routes = {
    '/assets/clip.bin': { body: Buffer.from('0123456789abcdef'), type: 'application/octet-stream' },
    '/deck/card.png': { body: Buffer.from('deck-bytes'), type: 'image/png' },
    '/assets/frame.html': { body: Buffer.from('<!doctype html><p>hi</p>'), type: 'text/html' },
    '/index.html': { body: Buffer.from('<!doctype html><p>app</p>'), type: 'text/html' },
    '/exact.json': { body: Buffer.from('{}'), type: 'application/vnd.exact.envelope+json' },
  };
  const server = createServer((req, res) => {
    const path = new URL(req.url, 'http://127.0.0.1').pathname;
    const hit = routes[path];
    if (!hit) { sendDevBody(req, res, path, 'missing', { 'content-type': 'text/plain' }, sendStaticBody, 404); return; }
    sendDevBody(req, res, path, hit.body, { 'content-type': hit.type }, sendStaticBody);
  });
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  const origin = `http://127.0.0.1:${server.address().port}`;
  try {
    // Asset GET: 200 + ETag + Cache-Control: no-cache
    const first = await fetch(`${origin}/assets/clip.bin`);
    expect(first.status).toBe(200);
    expect(first.headers.get('cache-control')).toBe('no-cache');
    const etag = first.headers.get('etag');
    expect(etag).toMatch(/^"[A-Za-z0-9_-]+"$/);
    expect(await first.text()).toBe('0123456789abcdef');

    // Asset conditional GET: 304 Not Modified with empty body + matching ETag + no-cache
    const notMod = await fetch(`${origin}/assets/clip.bin`, { headers: { 'if-none-match': etag } });
    expect(notMod.status).toBe(304);
    expect(notMod.headers.get('cache-control')).toBe('no-cache');
    expect(notMod.headers.get('etag')).toBe(etag);
    expect(await notMod.text()).toBe('');

    // Asset HEAD: 200 + no body + ETag + no-cache
    const head = await fetch(`${origin}/assets/clip.bin`, { method: 'HEAD' });
    expect(head.status).toBe(200);
    expect(head.headers.get('cache-control')).toBe('no-cache');
    expect(head.headers.get('etag')).toBe(etag);
    expect(await head.text()).toBe('');

    // Asset Range: 206 Partial Content + no-cache + ETag + exact slice
    const partial = await fetch(`${origin}/assets/clip.bin`, { headers: { range: 'bytes=2-5' } });
    expect(partial.status).toBe(206);
    expect(partial.headers.get('cache-control')).toBe('no-cache');
    expect(partial.headers.get('etag')).toBe(etag);
    expect(partial.headers.get('content-range')).toBe('bytes 2-5/16');
    expect(await partial.text()).toBe('2345');

    // /deck/* also gets ETag + no-cache + 304
    const deck = await fetch(`${origin}/deck/card.png`);
    expect(deck.headers.get('cache-control')).toBe('no-cache');
    expect((await fetch(`${origin}/deck/card.png`, { headers: { 'if-none-match': deck.headers.get('etag') } })).status).toBe(304);

    // Non-assets and HTML documents stay no-store without ETag
    for (const path of ['/assets/frame.html', '/index.html', '/exact.json']) {
      const res = await fetch(`${origin}${path}`);
      expect(res.status).toBe(200);
      expect(res.headers.get('cache-control')).toBe('no-store');
      expect(res.headers.get('etag')).toBeNull();
    }
    const miss = await fetch(`${origin}/assets/missing.png`);
    expect(miss.status).toBe(404);
    expect(miss.headers.get('cache-control')).toBe('no-store');
  } finally {
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
  }
});

test('web-js build hashes static assets, serves immutable hashed + no-cache fixed copies, preserves agent imageSource and sounds', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  mkdirSync(resolve(ROOT, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(ROOT, 'target/web-js-asset-cache-'));
  const outs = mkdtempSync(join(tmpdir(), 'exact-asset-cache-out-'));
  let browser, server, session;
  try {
    mkdirSync(join(dir, 'assets'), { recursive: true });
    writeFileSync(join(dir, 'assets/hero.png'), pngBytes(32, 32, 220));
    writeFileSync(join(dir, 'assets/badge.svg'), '<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="blue"/></svg>');
    writeFileSync(join(dir, 'assets/dyn.png'), pngBytes(16, 16, 40));
    writeFileSync(join(dir, 'assets/poster.png'), pngBytes(16, 16, 80));
    writeFileSync(join(dir, 'assets/icon.png'), pngBytes(192, 192, 120));
    writeFileSync(join(dir, 'assets/click.wav'), wavBytes());
    cpSync(resolve(ROOT, 'host/apple/tests/fonts/InterVariable.ttf'), join(dir, 'assets/InterVariable.ttf'));
    writeFileSync(join(dir, 'assets/frame.html'), '<!doctype html><p>frame</p>');
    writeFileSync(join(dir, 'assets/unused.txt'), 'not referenced');

    writeFileSync(join(dir, 'app.json'), JSON.stringify({
      name: 'AssetCache',
      app: { id: 'test.assetcache', name: 'AssetCache' },
      icons: [{ src: 'assets/icon.png' }],
      host: { web: {} },
    }));
    writeFileSync(join(dir, 'app.contract'), [
      'font "Brand"',
      '  400 = "assets/InterVariable.ttf"',
      'sound "assets/click.wav"',
      'component App',
      '  state pic = "assets/dyn.png"',
      '  action ring',
      '    playSound("assets/click.wav")',
      '  view',
      '    column',
      '      text "Hello" font-family="Brand"',
      '      image "assets/hero.png" testId="hero"',
      '      image "./assets/badge.svg?v=1#top" testId="badge"',
      '      image pic testId="dyn"',
      '      video poster="assets/poster.png" testId="vid"',
      '      iframe src="assets/frame.html" testId="frame"',
      '      button "Ring" press=ring testId="ring"',
      '',
    ].join('\n'));

    const buildOut = (name, extra) => {
      const out = join(outs, name);
      const r = spawnSync(process.execPath, ['host/web-js/build.mjs', 'asset-cache', '--out', out, '--render', 'none', ...extra], {
        cwd: ROOT, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8',
      });
      expect(r.status, r.stdout + r.stderr).toBe(0);
      return out;
    };

    const prod = buildOut('prod', ['--production']);
    const routes = JSON.parse(readFileSync(join(prod, 'routes.json'), 'utf8'));
    const referenced = [
      'assets/hero.png', 'assets/badge.svg', 'assets/dyn.png', 'assets/poster.png',
      'assets/icon.png', 'assets/click.wav', 'assets/InterVariable.ttf',
    ];
    for (const rel of referenced) {
      const hashed = routes.files[rel];
      expect(hashed, rel).toMatch(/^assets\/.+-[A-Za-z0-9_-]{8}\.[a-z0-9]+$/i);
      expect(existsSync(join(prod, rel)), `fixed copy ${rel}`).toBe(true);
      expect(existsSync(join(prod, hashed)), `hashed copy ${hashed}`).toBe(true);
      expect(readFileSync(join(prod, hashed)).equals(readFileSync(join(prod, rel)))).toBe(true);
    }
    expect(routes.files['assets/frame.html']).toBeUndefined();
    expect(routes.files['assets/unused.txt']).toBeUndefined();
    for (const rel of ['assets/hero.png', 'assets/badge.svg', 'assets/dyn.png', 'assets/poster.png']) {
      expect(routes.mediaAssets?.[rel], rel).toMatch(/^[A-Za-z0-9_-]{8}$/);
      expect(routes.files[rel]).toContain(`-${routes.mediaAssets[rel]}.`);
    }
    expect(routes.mediaAssets?.['assets/frame.html']).toBeUndefined();
    expect(existsSync(join(prod, 'assets/frame.html'))).toBe(true);
    expect(existsSync(join(prod, 'assets/unused.txt'))).toBe(true);

    // index.html has hashed font face + matching preload + hashed favicon; manifest.json has hashed icon.
    const html = readFileSync(join(prod, 'index.html'), 'utf8');
    const fontHashed = builtFile(prod, 'assets/InterVariable.ttf');
    const iconHashed = builtFile(prod, 'assets/icon.png');
    expect(html).toContain(`url("${fontHashed}")`);
    expect(html).toContain(`href="${fontHashed}" as="font"`);
    expect(html).toContain(`href="./${iconHashed}"`);
    const manifest = JSON.parse(readFileSync(join(prod, 'manifest.json'), 'utf8'));
    expect(manifest.icons[0].src).toBe(iconHashed);

    // serveBuildTree serves hashed copies with immutable and fixed-name copies with no-cache.
    const fetchedPaths = [], compression = compressionCache();
    server = createServer((req, res) => {
      fetchedPaths.push(new URL(req.url, 'http://127.0.0.1').pathname);
      serveBuildTree(prod, req, res, { compression });
    });
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const origin = `http://127.0.0.1:${server.address().port}`;

    const hashedHero = builtFile(prod, 'assets/hero.png');
    const imm = await fetch(`${origin}/${hashedHero}`);
    expect(imm.status).toBe(200);
    expect(imm.headers.get('cache-control')).toBe('public, max-age=31536000, immutable');
    const immTag = imm.headers.get('etag');
    expect((await fetch(`${origin}/${hashedHero}`, { headers: { 'if-none-match': immTag } })).status).toBe(304);

    const fixed = await fetch(`${origin}/assets/hero.png`);
    expect(fixed.status).toBe(200);
    expect(fixed.headers.get('cache-control')).toBe('no-cache');
    expect((await fetch(`${origin}/assets/hero.png`, { headers: { 'if-none-match': fixed.headers.get('etag') } })).status).toBe(304);

    // Real browser without ?agent: images use hashed URLs, iframe stays unhashed, sound-glue fetches hashed .wav.
    browser = await suiteBrowser();
    const page = await browser.newPage();
    fetchedPaths.length = 0;
    await page.goto(origin + '/');
    await page.waitForSelector('[data-testid="hero"]');
    const dom = await page.evaluate(() => ({
      hero: document.querySelector('[data-testid="hero"]').getAttribute('src'),
      badge: document.querySelector('[data-testid="badge"]').getAttribute('src'),
      dyn: document.querySelector('[data-testid="dyn"]').getAttribute('src'),
      poster: document.querySelector('[data-testid="vid"]').getAttribute('poster'),
      frame: document.querySelector('[data-testid="frame"]').getAttribute('src'),
    }));
    expect(dom).toEqual({
      hero: hashedHero,
      badge: `./${builtFile(prod, 'assets/badge.svg')}?v=1#top`,
      dyn: builtFile(prod, 'assets/dyn.png'),
      poster: builtFile(prod, 'assets/poster.png'),
      frame: 'assets/frame.html',
    });
    const hashedWav = '/' + builtFile(prod, 'assets/click.wav');
    const deadline = Date.now() + 10_000;
    while (!fetchedPaths.includes(hashedWav) && Date.now() < deadline) await Bun.sleep(50);
    expect(fetchedPaths).toContain(hashedWav);
    expect(fetchedPaths).not.toContain('/assets/click.wav');
    await page.close();

    // Development build under agent driver: agent tree still reports authored imageSource and sounds match authored name.
    const devOut = join(outs, 'dev');
    const devBuild = spawnSync(process.execPath, ['host/web/build.mjs', dir, '--render', 'none'], {
      cwd: ROOT, env: { ...process.env, EXACT_WEB_DIST: devOut }, encoding: 'utf8',
    });
    expect(devBuild.status, devBuild.stdout + devBuild.stderr).toBe(0);
    session = await open({ host: 'web', browser: 'chrome', app: dir, webDist: devOut, env: { XDG_CACHE_HOME: join(outs, 'cache') } });
    const tree = await session.tree();
    const nodes = tree.nodes ?? tree;
    const byId = id => nodes.find(n => n?.props?.testId === id);
    expect(byId('hero')?.props.imageSource).toBe('assets/hero.png');
    expect(byId('badge')?.props.imageSource).toBe('./assets/badge.svg?v=1#top');
    expect(byId('dyn')?.props.imageSource).toBe('assets/dyn.png');

    await session.tap('ring');
    const state = await session.state();
    expect(state.sounds?.voices?.at(-1)?.src).toBe('assets/click.wav');
  } finally {
    await session?.close();
    await browser?.close();
    server?.closeAllConnections();
    if (server) await new Promise(ok => server.close(ok));
    rmSync(dir, { recursive: true, force: true });
    rmSync(outs, { recursive: true, force: true });
  }
}, 120_000);

test('JS dev server (host/web-js/dev.mjs) returns ETag + no-cache + 304 + Range for /assets/* and /deck/*, no-store for HTML/JS', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const dir = mkdtempSync(join(tmpdir(), 'exact-dev-js-assets-'));
  const dist = join(mkdtempSync(join(tmpdir(), 'exact-dev-js-dist-')), 'dist');
  const port = await freePort();
  mkdirSync(join(dir, 'assets'), { recursive: true });
  mkdirSync(join(dir, 'deck'), { recursive: true });
  const pic = pngBytes(8, 8, 90);
  writeFileSync(join(dir, 'assets/pic.png'), pic);
  writeFileSync(join(dir, 'assets/frame.html'), '<!doctype html><p>frame</p>');
  writeFileSync(join(dir, 'deck/slide.png'), pic);
  writeFileSync(join(dir, 'app.json'), JSON.stringify({ name: 'DevAsset', app: { id: 'test.devasset', name: 'DevAsset' }, host: { web: {} } }));
  writeFileSync(join(dir, 'app.contract'), 'component App\n  view\n    image "assets/pic.png"\n');

  const dev = spawnOwned(process.execPath, [resolve(ROOT, 'host/web/dev.mjs'), '--app', dir, '--port', String(port)], {
    cwd: ROOT, env: { ...process.env, EXACT_WEB_DIST: dist }, stdio: ['ignore', 'pipe', 'pipe'],
  });
  let said = '';
  for (const s of [dev.stdout, dev.stderr]) s.on('data', d => { said += d; });
  try {
    const end = Date.now() + 60_000;
    while (!said.includes(`127.0.0.1:${port}/`)) {
      if (Date.now() > end || dev.exitCode !== null) throw new Error(`dev loop did not start: ${said}`);
      await Bun.sleep(100);
    }
    const base = `http://127.0.0.1:${port}`;

    // Static asset under /assets/ -> ETag + no-cache + 304 + HEAD + Range
    const asset = await fetch(`${base}/assets/pic.png`);
    expect(asset.status).toBe(200);
    expect(asset.headers.get('cache-control')).toBe('no-cache');
    const etag = asset.headers.get('etag');
    expect(etag).toBeTruthy();
    expect(Buffer.from(await asset.arrayBuffer()).equals(pic)).toBe(true);

    const reval = await fetch(`${base}/assets/pic.png`, { headers: { 'if-none-match': etag } });
    expect(reval.status).toBe(304);
    expect(reval.headers.get('cache-control')).toBe('no-cache');
    expect(reval.headers.get('etag')).toBe(etag);
    expect(await reval.text()).toBe('');

    const head = await fetch(`${base}/assets/pic.png`, { method: 'HEAD' });
    expect(head.status).toBe(200);
    expect(head.headers.get('cache-control')).toBe('no-cache');
    expect(await head.text()).toBe('');

    const ranged = await fetch(`${base}/assets/pic.png`, { headers: { range: 'bytes=0-3' } });
    expect(ranged.status).toBe(206);
    expect(ranged.headers.get('cache-control')).toBe('no-cache');
    expect(Buffer.from(await ranged.arrayBuffer()).equals(pic.subarray(0, 4))).toBe(true);

    // /deck/* gets ETag + no-cache + 304
    const deck = await fetch(`${base}/deck/slide.png`);
    expect(deck.status).toBe(200);
    expect(deck.headers.get('cache-control')).toBe('no-cache');
    expect((await fetch(`${base}/deck/slide.png`, { headers: { 'if-none-match': deck.headers.get('etag') } })).status).toBe(304);

    // Injected HTML documents and JS entry stay no-store
    const page = await fetch(`${base}/`);
    expect(page.status).toBe(200);
    expect(page.headers.get('cache-control')).toBe('no-store');
    const html = await page.text();
    const entry = /src="\.\/(app-[^"]+\.js)"/.exec(html)?.[1];
    expect(entry).toBeTruthy();
    const js = await fetch(`${base}/${entry}`);
    expect(js.status).toBe(200);
    expect(js.headers.get('cache-control')).toBe('no-store');

    const frame = await fetch(`${base}/assets/frame.html`);
    expect(frame.status).toBe(200);
    expect(frame.headers.get('cache-control')).toBe('no-store');
  } finally {
    await dev.stop(15_000);
    rmSync(dir, { recursive: true, force: true });
    rmSync(dirname(dist), { recursive: true, force: true });
  }
}, 90_000);

test('wasm dev server (host/web/dev.mjs) serves /assets/* and generation assets with ETag + no-cache + 304 + Range, keeping envelopes/dev.js no-store', async () => {
  const dist = join(mkdtempSync(join(tmpdir(), 'exact-dev-wasm-dist-')), 'dist');
  const app = resolveApp('metronome');
  const genCache = resolve(ROOT, 'target/dev-generations', createHash('sha256').update(canonicalBytes({ app: app.id, path: app.dir, dist })).digest('hex'));
  const port = await freePort();
  const wav = readFileSync(resolve(ROOT, 'apps/metronome/assets/click-high.wav'));

  const dev = spawnOwned(process.execPath, [resolve(ROOT, 'host/web/dev.mjs'), '--app', 'metronome', '--wasm', '--port', String(port), '--serve-as', String(port)], {
    cwd: ROOT, env: { ...process.env, EXACT_WEB_DIST: dist }, stdio: ['ignore', 'pipe', 'pipe'],
  });
  let said = '';
  for (const s of [dev.stdout, dev.stderr]) s.on('data', d => { said += d; });
  try {
    const end = Date.now() + 240_000;
    while (!(/^(?:plan ready|module generation ready|Rust generation \w+ ready)/m.test(said) && said.includes(`127.0.0.1:${port}/`))) {
      if (Date.now() > end || dev.exitCode !== null) throw new Error(`wasm dev loop did not start: ${said.slice(-4000)}`);
      await Bun.sleep(100);
    }
    const base = `http://127.0.0.1:${port}`;

    // Static asset under /assets/ -> ETag + no-cache + 304 + HEAD + Range
    const asset = await fetch(`${base}/assets/click-high.wav`);
    expect(asset.status).toBe(200);
    expect(asset.headers.get('cache-control')).toBe('no-cache');
    const etag = asset.headers.get('etag');
    expect(etag).toBeTruthy();
    expect((await fetch(`${base}/assets/click-high.wav`, { headers: { 'if-none-match': etag } })).status).toBe(304);
    const head = await fetch(`${base}/assets/click-high.wav`, { method: 'HEAD' });
    expect(head.status).toBe(200);
    expect(await head.text()).toBe('');
    const ranged = await fetch(`${base}/assets/click-high.wav`, { headers: { range: 'bytes=0-3' } });
    expect(ranged.status).toBe(206);
    expect(ranged.headers.get('cache-control')).toBe('no-cache');
    expect(Buffer.from(await ranged.arrayBuffer()).equals(wav.subarray(0, 4))).toBe(true);

    // Envelope and /dev.js stay no-store
    const envRes = await fetch(`${base}/exact.json`);
    expect(envRes.status).toBe(200);
    expect(envRes.headers.get('cache-control')).toBe('no-store');
    const envelope = await envRes.json();
    expect((await fetch(`${base}/dev.js`)).headers.get('cache-control')).toBe('no-store');

    // /__dev/generation/<epoch>/<seq>/assets/* gets ETag + no-cache + 304 + Range, while generation exact.json stays no-store
    const genPrefix = `/__dev/generation/${envelope.dev.epoch}/${envelope.dev.seq}`;
    const genAsset = await fetch(`${base}${genPrefix}/assets/click-high.wav`);
    expect(genAsset.status).toBe(200);
    expect(genAsset.headers.get('cache-control')).toBe('no-cache');
    const genTag = genAsset.headers.get('etag');
    expect(genTag).toBeTruthy();
    expect((await fetch(`${base}${genPrefix}/assets/click-high.wav`, { headers: { 'if-none-match': genTag } })).status).toBe(304);
    const genRange = await fetch(`${base}${genPrefix}/assets/click-high.wav`, { headers: { range: 'bytes=0-3' } });
    expect(genRange.status).toBe(206);
    expect(genRange.headers.get('cache-control')).toBe('no-cache');
    expect((await fetch(`${base}${genPrefix}/exact.json`)).headers.get('cache-control')).toBe('no-store');
  } finally {
    await dev.stop(15_000);
    rmSync(dirname(dist), { recursive: true, force: true });
    rmSync(genCache, { recursive: true, force: true });
  }
}, 300_000);

test('package context.asset answers hashed literal assets, unhashed runtime-only assets and mounted bases, and nothing for a missing file or a directory', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  mkdirSync(resolve(ROOT, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(ROOT, 'target/web-js-pkg-asset-'));
  const outs = mkdtempSync(join(tmpdir(), 'exact-pkg-asset-out-'));
  let browser, server;
  try {
    const litBytes = pngBytes(8, 8, 210);
    const rtBytes = pngBytes(8, 8, 60);
    mkdirSync(join(dir, 'assets/sub'), { recursive: true });
    writeFileSync(join(dir, 'assets/literal.png'), litBytes);
    writeFileSync(join(dir, 'assets/runtime-only.png'), rtBytes);
    writeFileSync(join(dir, 'assets/sub/child.png'), pngBytes(4, 4, 90));
    // A colon past the first segment is a file name, which the web serves (RFC 3986 §4.2).
    const colonPinBytes = pngBytes(4, 4, 150);
    mkdirSync(join(dir, 'assets/pins'), { recursive: true });
    writeFileSync(join(dir, 'assets/pins/store:night.png'), colonPinBytes);

    const pkg = join(dir, 'node_modules/@fixture/asset-probe');
    mkdirSync(join(pkg, 'web'), { recursive: true });
    writeFileSync(join(pkg, 'package.json'), JSON.stringify({
      name: '@fixture/asset-probe', version: '1.0.0',
      exports: { '.': './exact.json', './web': './web/exact.json' },
    }));
    writeFileSync(join(pkg, 'exact.json'), JSON.stringify({
      kind: 'interface', name: '@fixture/asset-probe', version: '1.0.0',
      substitute: 'implementation',
      shapes: { ProbeAnswer: { url: 'string' } },
      names: [{ source: 'probeAsset', options: { path: 'string' }, answers: 'ProbeAnswer' }],
    }));
    writeFileSync(join(pkg, 'web/exact.json'), JSON.stringify({
      kind: 'implementation', implements: '@fixture/asset-probe@^1.0',
      platform: 'web', targets: ['web'], sources: { javascript: ['index.js'] },
    }));
    writeFileSync(join(pkg, 'web/index.js'), `export function implementation(context) {
      globalThis.__probeAsset = p => context.asset(p);
      return { probeAsset: ({ path }) => ({ url: context.asset(path) ?? '' }) };
    }\n`);
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ dependencies: { '@fixture/asset-probe': '1.0.0' } }));
    writeFileSync(join(dir, 'app.ts'), `export const grants = '';\nexport const answer = async (source: string) => source === 'pin' ? { path: 'assets/runtime-only.png' } : (() => { throw new Error('unknown'); })();\n`);
    writeFileSync(join(dir, 'app.contract'), [
      'use probeAsset, ProbeAnswer from "@fixture/asset-probe"',
      'shape Pin',
      '  path: string',
      'component App',
      '  resource pin = pin() as shape Pin else empty()',
      '  resource probed = probeAsset(path="assets/literal.png") as shape ProbeAnswer else empty()',
      '  view',
      '    column',
      '      image "assets/literal.png" testId="lit"',
      '      text probed.url testId="probed"',
      '      text pin.path testId="rt"',
      '',
    ].join('\n'));

    const buildWith = (name, base) => {
      writeFileSync(join(dir, 'app.json'), JSON.stringify({
        name: 'PkgAsset',
        app: { id: 'test.pkgasset', name: 'PkgAsset' },
        host: { web: base ? { base } : {} },
      }));
      const out = join(outs, name);
      const r = spawnSync(process.execPath, ['host/web-js/build.mjs', 'pkg-asset', '--production', '--out', out, '--render', 'none'], {
        cwd: ROOT, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8',
      });
      expect(r.status, r.stdout + r.stderr).toBe(0);
      return out;
    };

    const prod = buildWith('prod', null);
    const routes = JSON.parse(readFileSync(join(prod, 'routes.json'), 'utf8'));
    const hashedLit = routes.files['assets/literal.png'];
    expect(hashedLit).toMatch(/^assets\/literal-[A-Za-z0-9_-]{8}\.png$/);
    expect(routes.files['assets/runtime-only.png']).toBeUndefined();
    expect(routes.mediaAssets?.['assets/runtime-only.png']).toBeUndefined();
    const release = webRelease(prod);
    expect(release.files.map(f => f.name)).toContain('assets/runtime-only.png');
    expect(release.files.map(f => f.name)).toContain(hashedLit);

    const compression = compressionCache();
    server = createServer((req, res) => serveBuildTree(prod, req, res, { compression }));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const origin = `http://127.0.0.1:${server.address().port}`;

    browser = await suiteBrowser();
    const page = await browser.newPage();
    await page.goto(origin + '/');
    await page.waitForFunction(() => typeof globalThis.__probeAsset === 'function');
    const seen = await page.evaluate(async () => {
      const p = globalThis.__probeAsset;
      const load = async url => {
        const res = await fetch(url);
        return { status: res.status, cache: res.headers.get('cache-control'), bytes: Array.from(new Uint8Array(await res.arrayBuffer())) };
      };
      const litUrl = p('assets/literal.png');
      const rtUrl = p('assets/runtime-only.png');
      return {
        litBare: p('literal.png'),
        litPrefixed: litUrl,
        rtBare: p('runtime-only.png'),
        rtPrefixed: rtUrl,
        child: p('sub/child.png'),
        colon: p('pins/store:night.png'),
        nothing: ['assets/missing.png', 'assets/sub', '../secret', 'assets/../x', '/assets/literal.png', 'https://example.com/x.png',
          'data:image/png;base64,AA==', 'assets/sub/'].map(x => [x, p(x)]),
        litFetch: await load(litUrl),
        rtFetch: await load(rtUrl),
        colonFetch: await load(p('pins/store:night.png')),
      };
    });
    await page.close();
    expect(seen.litBare).toBe('/' + hashedLit);
    expect(seen.litPrefixed).toBe('/' + hashedLit);
    expect(seen.rtBare).toBe('/assets/runtime-only.png');
    expect(seen.rtPrefixed).toBe('/assets/runtime-only.png');
    expect(seen.child).toBe('/assets/sub/child.png');
    expect(seen.colon).toBe('/assets/pins/store%3Anight.png');
    expect(seen.colonFetch.status).toBe(200);
    expect(Buffer.from(seen.colonFetch.bytes).equals(colonPinBytes)).toBe(true);
    for (const [bad, val] of seen.nothing) expect(val, bad).toBeNull();
    expect(seen.litFetch.status).toBe(200);
    expect(seen.litFetch.cache).toBe('public, max-age=31536000, immutable');
    expect(Buffer.from(seen.litFetch.bytes).equals(litBytes)).toBe(true);
    expect(seen.rtFetch.status).toBe(200);
    expect(seen.rtFetch.cache).toBe('no-cache');
    expect(Buffer.from(seen.rtFetch.bytes).equals(rtBytes)).toBe(true);

    // Mounted build (`host.web.base: "/sub/"`) re-exports `siteAsset as releaseAsset` from `elements.js`.
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
    const mounted = buildWith('mounted', '/sub/');
    const mountedRoutes = JSON.parse(readFileSync(join(mounted, 'routes.json'), 'utf8'));
    server = createServer((req, res) => serveBuildTree(mounted, req, res, { base: '/sub/', compression }));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const mountedOrigin = `http://127.0.0.1:${server.address().port}`;
    const mountedPage = await browser.newPage();
    await mountedPage.goto(mountedOrigin + '/sub/');
    await mountedPage.waitForFunction(() => typeof globalThis.__probeAsset === 'function');
    const mountedSeen = await mountedPage.evaluate(async () => {
      const p = globalThis.__probeAsset;
      const lit = p('assets/literal.png'), rt = p('runtime-only.png');
      return { lit, rt, missing: p('missing.png'), litStatus: (await fetch(lit)).status, rtStatus: (await fetch(rt)).status };
    });
    await mountedPage.close();
    expect(mountedSeen).toEqual({
      lit: './' + mountedRoutes.files['assets/literal.png'],
      rt: './assets/runtime-only.png',
      missing: null,
      litStatus: 200,
      rtStatus: 200,
    });

    // Dot-prefixed files under `assets/` are never served on the web (`treeFile`/`staticFile`/`publishedFile`/`host/render`),
    // so a development build omits them from `APP_ASSETS` and never returns a URL that 404s.
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
    mkdirSync(join(dir, 'assets/.pins'), { recursive: true });
    writeFileSync(join(dir, 'assets/.pins/shop.png'), pngBytes(4, 4, 30));
    writeFileSync(join(dir, 'assets/.hidden.png'), pngBytes(4, 4, 40));
    writeFileSync(join(dir, 'app.json'), JSON.stringify({
      name: 'PkgAsset', app: { id: 'test.pkgasset', name: 'PkgAsset' }, host: { web: {} },
    }));
    const devOut = join(outs, 'dev');
    const devBuild = spawnSync(process.execPath, ['host/web-js/build.mjs', 'pkg-asset', '--dev', '--out', devOut, '--render', 'none'], {
      cwd: ROOT, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8',
    });
    expect(devBuild.status, devBuild.stdout + devBuild.stderr).toBe(0);
    server = createServer((req, res) => serveBuildTree(devOut, req, res));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const devOrigin = `http://127.0.0.1:${server.address().port}`;
    const devPage = await browser.newPage();
    await devPage.goto(devOrigin + '/');
    await devPage.waitForFunction(() => typeof globalThis.__probeAsset === 'function');
    const devSeen = await devPage.evaluate(async () => {
      const p = globalThis.__probeAsset;
      const rt = p('runtime-only.png');
      return {
        rt,
        rtStatus: rt ? (await fetch(rt)).status : null,
        dotDir: p('.pins/shop.png'),
        dotDirPrefixed: p('assets/.pins/shop.png'),
        dotFile: p('.hidden.png'),
        dotHttpStatus: (await fetch('/assets/.pins/shop.png')).status,
      };
    });
    await devPage.close();
    expect(devSeen).toEqual({
      rt: '/assets/runtime-only.png',
      rtStatus: 200,
      dotDir: null,
      dotDirPrefixed: null,
      dotFile: null,
      dotHttpStatus: 404,
    });

    // `--serve-frame` serves app assets directly from `appDir` through `frameLoops` without copying `assets/` into `out`:
    // the frame handler and inventory share one filename rule (`webPublicSegment`: no dot-prefixed segment and no `:`),
    // content-only edits keep the reload path without rebuilding, and adding or deleting an asset refreshes `APP_ASSETS`.
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
    const { frameLoops } = await import('./dev-gallery.mjs');
    const { listAssets } = await import('../web/serve.mjs');
    const colonBytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x05]);
    writeFileSync(join(dir, 'assets/data:,pin'), colonBytes);
    mkdirSync(join(dir, 'assets/app:/data'), { recursive: true });
    writeFileSync(join(dir, 'assets/app:/data/pin.png'), colonBytes);
    mkdirSync(join(dir, 'frames'), { recursive: true });
    writeFileSync(join(dir, 'frames/card.contract'), [
      'use probeAsset, ProbeAnswer from "@fixture/asset-probe"',
      'shape Pin',
      '  path: string',
      'component Frame',
      '  resource pin = pin() as shape Pin else empty()',
      '  resource probed = probeAsset(path="assets/runtime-only.png") as shape ProbeAnswer else empty()',
      '  view',
      '    column',
      '      image "assets/literal.png" testId="lit"',
      '      text probed.url testId="probed"',
      '      text pin.path testId="rt"',
      '',
    ].join('\n'));
    const reloads = [];
    let frameBuilds = 0, waitReload = null;
    const nextReload = (want) => {
      if (reloads.includes(want)) return Promise.resolve();
      return new Promise((ok, fail) => {
        const timer = setTimeout(() => fail(new Error(`timed out waiting for frame reload ${want} (got ${JSON.stringify(reloads)})`)), 30_000);
        waitReload = { want, ok: () => { clearTimeout(timer); ok(); }, fail: e => { clearTimeout(timer); fail(e); } };
      });
    };
    const loops = frameLoops({
      app: { dir, id: 'com.fixture.asset-probe' },
      root: ROOT,
      appDist: devOut,
      files: listAssets(dir),
      client: () => '',
      log: line => { if (line.includes(': built in ')) frameBuilds++; },
      env: { ...process.env, EXACT_APP_DIR: dir },
    });
    const streamRes = {
      writeHead() {},
      write(chunk) {
        for (const line of String(chunk).split('\n')) {
          if (!line.startsWith('data: ')) continue;
          const msg = JSON.parse(line.slice(6));
          if (msg.error && waitReload) { const w = waitReload; waitReload = null; w.fail(new Error(msg.error)); }
          if (typeof msg.reload === 'number' && msg.reload > 0) {
            reloads.push(msg.reload);
            if (waitReload && msg.reload >= waitReload.want) { const w = waitReload; waitReload = null; w.ok(); }
          }
        }
      },
      end() {},
      on() {},
    };
    try {
      const frameBase = '/__dev/frames/card/';
      const builtOnce = nextReload(1);
      await loops.handle({ method: 'GET', headers: {}, on() {} }, streamRes, new URL('http://127.0.0.1/__dev/frames/card/__dev/stream'));
      await builtOnce;
      server = createServer((req, res) => {
        const url = new URL(req.url, 'http://127.0.0.1');
        void loops.handle(req, res, url).then(handled => { if (!handled) { res.writeHead(404); res.end(); } });
      });
      await new Promise(ok => server.listen(0, '127.0.0.1', ok));
      const frameOrigin = `http://127.0.0.1:${server.address().port}`;
      const inspectFrame = async () => {
        const page = await browser.newPage();
        try {
          await page.goto(frameOrigin + frameBase);
          await page.waitForFunction(() => typeof globalThis.__probeAsset === 'function');
          return await page.evaluate(async () => {
            const p = globalThis.__probeAsset;
            const fetchAsset = async (url) => {
              if (!url) return null;
              const r = await fetch(url);
              return { status: r.status, bytes: Array.from(new Uint8Array(await r.arrayBuffer())) };
            };
            const rt = p('runtime-only.png'), added = p('added.png');
            return {
              rt,
              lit: p('assets/literal.png'),
              dataUrl: p('data:,pin'),
              appUrl: p('app:/data/pin.png'),
              added,
              dotDir: p('.pins/shop.png'),
              dotHttpStatus: (await fetch('./assets/.pins/shop.png')).status,
              colonHttpStatus: (await fetch('./assets/data%3A%2Cpin')).status,
              missing: p('missing.png'),
              rtRes: await fetchAsset(rt),
              addedRes: await fetchAsset(added),
            };
          });
        } finally { await page.close(); }
      };
      const frameSeen = await inspectFrame();
      expect(frameSeen.rt).toBe('./assets/runtime-only.png');
      expect(frameSeen.lit).toBe('./assets/literal.png');
      expect(frameSeen.dataUrl).toBeNull();
      expect(frameSeen.appUrl).toBeNull();
      expect(frameSeen.dotDir).toBeNull();
      expect(frameSeen.dotHttpStatus).toBe(404);
      expect(frameSeen.colonHttpStatus).toBe(404);
      expect(frameSeen.missing).toBeNull();
      expect(frameSeen.rtRes.status).toBe(200);
      expect(Buffer.from(frameSeen.rtRes.bytes).equals(rtBytes)).toBe(true);

      // Content-only edit reloads without rebuilding the frame.
      expect(frameBuilds).toBe(1);
      const rtUpdated = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x99]);
      writeFileSync(join(dir, 'assets/runtime-only.png'), rtUpdated);
      const onEdit = nextReload(2);
      loops.changed([join(dir, 'assets/runtime-only.png')]);
      await onEdit;
      expect(frameBuilds).toBe(1);
      const afterEdit = await inspectFrame();
      expect(afterEdit.rt).toBe('./assets/runtime-only.png');
      expect(afterEdit.rtRes.status).toBe(200);
      expect(Buffer.from(afterEdit.rtRes.bytes).equals(rtUpdated)).toBe(true);

      // Deleting a runtime-only asset rebuilds the frame so `APP_ASSETS` drops it instead of returning a 404 URL.
      rmSync(join(dir, 'assets/runtime-only.png'));
      const onDelete = nextReload(3);
      loops.changed([join(dir, 'assets/runtime-only.png')]);
      await onDelete;
      expect(frameBuilds).toBe(2);
      const afterDelete = await inspectFrame();
      expect(afterDelete.rt).toBeNull();

      // Adding a new runtime-only asset rebuilds the frame so `APP_ASSETS` includes it.
      const addedBytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x77]);
      writeFileSync(join(dir, 'assets/added.png'), addedBytes);
      const onAdd = nextReload(4);
      loops.changed([join(dir, 'assets/added.png')]);
      await onAdd;
      expect(frameBuilds).toBe(3);
      const afterAdd = await inspectFrame();
      expect(afterAdd.added).toBe('./assets/added.png');
      expect(afterAdd.addedRes.status).toBe(200);
      expect(Buffer.from(afterAdd.addedRes.bytes).equals(addedBytes)).toBe(true);

      // Moving `assets/` away rebuilds the frame without its files. Making it again, then writing a file it held before,
      // rebuilds the frame with that file.
      renameSync(join(dir, 'assets'), join(dir, 'assets-away'));
      const onAway = nextReload(5);
      loops.changed([join(dir, 'assets')]);
      await onAway;
      expect((await inspectFrame()).added).toBeNull();
      mkdirSync(join(dir, 'assets'));
      cpSync(join(dir, 'assets-away/added.png'), join(dir, 'assets/added.png'));
      const onReturn = nextReload(6);
      loops.changed([join(dir, 'assets/added.png')]);
      await onReturn;
      expect(frameBuilds).toBe(5);
      expect((await inspectFrame()).added).toBe('./assets/added.png');
      rmSync(join(dir, 'assets'), { recursive: true });
      renameSync(join(dir, 'assets-away'), join(dir, 'assets'));
      const onRestore = nextReload(7);
      loops.changed([join(dir, 'assets')]);
      await onRestore;

      // An asset replaced by a symbolic link, which the frame's server does not read, rebuilds the frame, whose build
      // names the link, rather than keep answering a URL that 404s. A link to itself is no file either.
      rmSync(join(dir, 'assets/added.png'));
      symlinkSync(join(dir, 'assets/literal.png'), join(dir, 'assets/added.png'));
      symlinkSync('loop.png', join(dir, 'assets/loop.png'));
      const onLink = nextReload(8);
      loops.changed([join(dir, 'assets/added.png'), join(dir, 'assets/loop.png')]);
      await expect(onLink).rejects.toThrow(/source links are not captured: .*assets\/(added|loop)\.png/);
    } finally {
      await loops.stop();
    }
  } finally {
    await browser?.close();
    server?.closeAllConnections();
    if (server) await new Promise(ok => server.close(ok));
    rmSync(dir, { recursive: true, force: true });
    rmSync(outs, { recursive: true, force: true });
  }
}, 120_000);

test("a frame's asset inventory is what its server reads: through no symbolic link, the assets/ root included", async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-asset-names-'));
  try {
    mkdirSync(join(dir, 'elsewhere/pins'), { recursive: true });
    writeFileSync(join(dir, 'elsewhere/pins/a.png'), 'pin');
    symlinkSync(join(dir, 'elsewhere'), join(dir, 'assets'), 'dir');
    // The frame's file server (dev-gallery.mjs `sharedFile`) reads through the helper, which follows no link.
    await expect(filesystemRead({ op: 'get', root: dir, path: 'assets/pins/a.png' })).rejects.toThrow();
    expect(() => servedAssetNames(dir)).toThrow(/assets: static app files cannot be symlinks/);
    rmSync(join(dir, 'assets'));
    mkdirSync(join(dir, 'assets/.hidden'), { recursive: true });
    writeFileSync(join(dir, 'assets/.hidden/b.png'), 'hidden');
    writeFileSync(join(dir, 'assets/store:night.png'), 'scheme');
    symlinkSync(join(dir, 'elsewhere/pins'), join(dir, 'assets/pins'), 'dir');
    expect(() => servedAssetNames(dir)).toThrow(/assets: static app files cannot be symlinks/);
    rmSync(join(dir, 'assets/pins'));
    renameSync(join(dir, 'elsewhere/pins'), join(dir, 'assets/pins'));
    expect(servedAssetNames(dir)).toEqual(['assets/pins/a.png']);
    expect(Buffer.from(await filesystemRead({ op: 'get', root: dir, path: 'assets/pins/a.png' }), 'base64').toString()).toBe('pin');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
