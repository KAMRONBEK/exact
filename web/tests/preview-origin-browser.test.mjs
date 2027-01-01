import {expect, test} from 'bun:test';
import {copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {networkInterfaces, tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {staticPublication, webContentType} from '../serve/serve.mjs';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {checkResponsePolicy, policyOf, refusesToListen, withPublicationHost} from './route-loading/publication-host.mjs';
import {publishedPage, scriptIn, webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const editor = 'https://editor.invalid';
const paths = 'https://frames.invalid';
const stranger = 'https://other.invalid';
// The proxy can supply a private Host that the computer does not own.
const lan = [192, 168, 1, 20].join('.');
const addresses = Object.values(networkInterfaces()).flat().filter(({family, address}) => {
  const [a, b] = address.split('.').map(Number);
  return family === 'IPv4' && (a === 10 || a === 172 && b >= 16 && b <= 31
    || a === 192 && b === 168 || a === 169 && b === 254);
}).map(row => row.address);
const lanHosts = [...new Set(addresses)].sort();
const localEditors = (port, hosts = []) =>
  ['localhost', '127.0.0.1', ...hosts].map(host => `http://${host}:${port}`).join(' ');

const gallery = `font "Extra" = "assets/fonts/Extra-Regular.ttf"

routes nav:
  gallery "/" ?theme: string = "light" & locale: string = "en" Gallery
  story "/story" ?theme: string = "light" & locale: string = "en" Story

component App:
  view:
    main:
      outlet

component Gallery(theme: string, locale: string):
  action dark:
    nav = replace(nav, path("gallery", theme="dark", locale=locale))
  action german:
    nav = replace(nav, path("gallery", theme=theme, locale="de"))
  view:
    column:
      button "Dark" press=dark
      button "Deutsch" press=german
      for width in [360, 745] key=width:
        iframe src=path("story", theme=theme, locale=locale) title=\`Preview \${width}\` sandbox="allow-scripts allow-same-origin" width=width height=300

component Story(theme: string, locale: string):
  state n = 0
  action add:
    n = n + 1
  action speak:
    setLocale(locale)
  task language key=locale:
    after(1, speak)
  view:
    column background-color=(theme == "dark" ? "#000000" : "#ffffff"):
      text(t("hello"), testId="hello", font-family="Extra, system-ui")
      text "First edition" testId="edition"
      button \`count \${n}\` testId="count" press=add
`;

function writeGallery(app, paths) {
  mkdirSync(join(app, 'assets/fonts'), {recursive:true});
  mkdirSync(join(app, 'strings'));
  copyFileSync(join(root, 'fonts/extra/Extra-Regular.ttf'), join(app, 'assets/fonts/Extra-Regular.ttf'));
  writeFileSync(join(app, 'strings/en.json'), '{"hello":"Hello"}');
  writeFileSync(join(app, 'strings/de.json'), '{"hello":"Hallo"}');
  writeFileSync(join(app, 'app.contract'), gallery);
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    name:'Gallery', app:{id:'dev.exact.gallery', name:'Gallery'}, web_previews:{paths},
  }));
}

/** The frames of both widths, once each shows a story that \`ready\` accepts. */
async function stories(page, ready) {
  const deadline = Date.now() + 20_000;
  for (;;) {
    const frames = page.frames().filter(frame => frame !== page.mainFrame());
    const shown = await Promise.all(frames.map(frame => frame.evaluate(() => ({
      width: innerWidth,
      origin,
      hello: document.querySelector('[data-testid=hello]')?.textContent,
      edition: document.querySelector('[data-testid=edition]')?.textContent,
      ground: getComputedStyle(document.querySelector('[data-testid=hello]').parentElement).backgroundColor,
      font: [...document.fonts].some(face => face.family.includes('Extra') && face.status === 'loaded'),
      parent: (() => { try { return parent.document.title; } catch (error) { return error.name; } })(),
    })).catch(() => null)));
    if (shown.length === 2 && shown.every(story => story && ready(story))) return {frames, shown};
    if (Date.now() > deadline) throw new Error('stories: ' + JSON.stringify(shown));
    await Bun.sleep(50);
  }
}

/** `exact dev` for `app`, and a wait for a line in its log. */
function serve(app, args, env = {}) {
  const dev = Bun.spawn([webPublisher(process.env.EXACT_BIN), 'dev', ...args, '--port', '0', '--no-interactive'],
    {cwd:app, stdin:'ignore', stdout:'ignore', stderr:'pipe', env:{...process.env, ...env}});
  let log = '';
  (async () => { for await (const chunk of dev.stderr) log += new TextDecoder().decode(chunk); })();
  const read = async pattern => {
    for (const end = Date.now() + 20_000; !pattern.test(log); await Bun.sleep(20)) {
      if (Date.now() > end || dev.exitCode !== null) throw new Error(log);
    }
    return pattern.exec(log)[1];
  };
  return {dev, read};
}

function proxyTo(host, getPort) {
  return Bun.serve({hostname:'127.0.0.1', port:0, fetch(request) {
    const url = new URL(request.url);
    const headers = new Headers(request.headers);
    const port = getPort();
    headers.set('Host', host + ':' + port);
    if (headers.get('Origin') === url.origin) headers.set('Origin', 'http://' + headers.get('Host'));
    url.host = '127.0.0.1:' + port;
    return fetch(url, {headers, signal:request.signal});
  }});
}

test('exact dev serves previews on loopback and the configured LAN address', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-gallery-'));
  let dev, browser, proxy, main;
  try {
    writeGallery(app, 'dev');
    // Give the LAN editor a known address before exact dev picks its ports.
    proxy = proxyTo(lan, () => main);
    let read;
    ({dev, read} = serve(app, ['--lan'], {
      EXACT_DEV_PUBLIC_URL:`http://${lan}:${proxy.port}`, EXACT_DEV_PREVIEW_URL:'',
    }));
    const previews = await read(/serving previews on port (\d+)/);
    main = await read(/editor origins: http:\/\/localhost:(\d+)/);
    browser = await suiteBrowser('chromium', {args:[`--host-resolver-rules=MAP ${lan} 127.0.0.1`]});
    for (const host of ['127.0.0.1', 'localhost', lan]) {
      const page = await browser.newPage();
      await page.goto(`http://${host}:${host === lan ? proxy.port : main}/`);
      const origin = `http://${host}:${previews}`;
      const {frames, shown} = await stories(page, story => story.font && story.hello === 'Hello');
      expect(shown.map(story => story.width)).toEqual([360, 745]);
      for (const story of shown) {
        expect(story).toMatchObject({origin, ground:'rgb(255, 255, 255)', parent:'SecurityError'});
      }
      expect(await page.locator('meta[http-equiv="Content-Security-Policy"]').getAttribute('content'))
        .toBe('frame-src ' + origin);
      await frames[0].locator('[data-testid=count]').click();
      await frames[0].getByText('count 1').waitFor({timeout:5000});
      await page.close();
    }

    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${main}/`);
    await page.getByText('Dark').click();
    await page.getByText('Deutsch').click();
    const chosen = story => story.hello === 'Hallo' && story.ground === 'rgb(0, 0, 0)';
    await stories(page, story => chosen(story) && story.edition === 'First edition');
    writeFileSync(join(app, 'app.contract'), gallery.replace('First edition', 'Second edition'));
    await stories(page, story => chosen(story) && story.edition === 'Second edition');

    await page.goto(`http://127.0.0.1:${main}/story?theme=dark`);
    await page.getByText('Second edition').waitFor({timeout:5000});
  } finally {
    await browser?.close();
    proxy?.stop(true);
    dev?.kill();
    await dev?.exited;
    rmSync(app, {recursive:true, force:true});
  }
}, 90_000);

for (const [which, pageURL, frameURL] of [
  ['previews', '', paths],
  ['editor', editor + '/gallery/', ''],
  ['both', editor + '/gallery/', paths],
]) test(`exact dev behind a proxy for ${which}`, async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-gallery-proxy-'));
  let dev;
  try {
    writeGallery(app, 'dev');
    let read;
    ({dev, read} = serve(app, ['--lan'], {
      EXACT_DEV_PUBLIC_URL:pageURL, EXACT_DEV_PREVIEW_URL:frameURL,
    }));
    const preview = await read(/serving previews on port (\d+)/);
    const main = await read(/editor origins: http:\/\/localhost:(\d+)/);
    const origin = `http://127.0.0.1:${preview}`;
    const frames = frameURL || origin;
    const html = await (await fetch(`http://127.0.0.1:${main}/`)).text();
    expect(html).toContain(`content="frame-src ${frames}"`);
    expect(html).toContain(`data-preview-paths="${frames}"`);
    const allowed = localEditors(main, lanHosts) + (pageURL ? ' ' + editor : '');
    expect(await read(/editor origins: (.+)\n/)).toBe(allowed);
    const story = host => fetch(origin + '/story', {headers:{Host:`${host}:${preview}`}});
    expect((await story('other.invalid')).status).toBe(403);
    for (const host of ['127.0.0.1', lan]) {
      const reply = await story(host);
      expect(reply.headers.get('content-security-policy')).toEndWith('frame-ancestors ' + allowed);
      const target = frameURL || `http://${host}:${preview}`;
      expect(await reply.text()).toContain(`data-preview-paths="${target}"`);
    }
  } finally {
    dev?.kill();
    await dev?.exited;
    rmSync(app, {recursive:true, force:true});
  }
}, 30_000);

for (const variable of ['EXACT_DEV_PUBLIC_URL', 'EXACT_DEV_PREVIEW_URL']) {
  const env = {EXACT_DEV_PUBLIC_URL:'', EXACT_DEV_PREVIEW_URL:'', [variable]:'http://my_app.example/'};

  test(`exact dev checks ${variable} before building a gallery on startup and restart`, async () => {
    const app = mkdtempSync(join(tmpdir(), 'exact-gallery-start-'));
    let dev;
    try {
      writeReader(app, {paths:'dev'});
      const plan = join(app, '.exact-plan');
      const refuse = () => {
        const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), 'dev', '--port', '0', '--json'],
          {cwd:app, env:{...process.env, ...env, EXACT_EMIT_PLAN:plan}, timeout:20_000});
        expect(existsSync(plan)).toBe(false);
        expect(run.exitCode, run.stderr.toString()).toBe(3);
        const {findings} = JSON.parse(run.stdout);
        expect(findings).toHaveLength(1);
        const {message} = findings[0];
        expect(message).toContain(variable);
        expect(message).toContain('my_app.example');
        expect(message).toContain('Content Security Policy');
        return message;
      };
      const cache = join(app, '.exact/dev-web');
      const cold = refuse();
      expect(existsSync(cache)).toBe(false);
      const good = serve(app, [], {EXACT_DEV_PUBLIC_URL:'', EXACT_DEV_PREVIEW_URL:''});
      dev = good.dev;
      await good.read(/built \(/);
      dev.kill();
      await dev.exited;
      dev = undefined;
      const runs = readdirSync(cache);
      expect(runs).toHaveLength(1);
      expect(refuse()).toBe(cold);
      expect(readdirSync(cache)).toEqual(runs);
    } finally {
      dev?.kill();
      await dev?.exited;
      rmSync(app, {recursive:true, force:true});
    }
  }, 65_000);

  test(`exact dev ignores ${variable} for an unused preview origin and keeps the site on a refused edit`, async () => {
    const app = mkdtempSync(join(tmpdir(), 'exact-gallery-edit-'));
    let dev;
    try {
      writeReader(app, {paths:'dev'});
      const file = join(app, 'app.contract');
      const frames = readFileSync(file, 'utf8');
      const plain = frames.replace(/iframe .+/, 'text "Home"');
      writeFileSync(file, plain);
      const first = serve(app, [], env);
      dev = first.dev;
      await first.read(/built \(/);
      dev.kill();
      await dev.exited;

      const warm = serve(app, [], env);
      dev = warm.dev;
      await warm.read(/from the last run/);
      const revision = await warm.read(/built \(([^)]+)\)/);
      writeFileSync(file, frames);
      const failure = await warm.read(/(build failed \([^)]+\)\n[^\n]+)\n/);
      expect(failure).toContain(`build failed (${revision})`);
      expect(failure).toContain(variable);
      expect(failure).toContain('my_app.example');
      if (variable === 'EXACT_DEV_PREVIEW_URL') {
        const url = await warm.read(/serving (http:\/\/127\.0\.0\.1:\d+)/);
        const page = await fetch(url);
        expect(page.status).toBe(200);
        const html = await page.text();
        expect(html).toContain('Home');
        expect(html).not.toContain('exact-dev-preview.invalid');
      }
      writeFileSync(file, plain.replace('Home', 'Repaired'));
      await warm.read(/build failed[\s\S]*built \(/);
    } finally {
      dev?.kill();
      await dev?.exited;
      rmSync(app, {recursive:true, force:true});
    }
  }, 60_000);
}

test('a bound path stays out of a frame without an origin of its own', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-gallery-opaque-'));
  let browser;
  try {
    const other = 'https://other.example';
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      name:'Gallery', app:{id:'dev.exact.gallery', name:'Gallery'},
      web_previews:{paths:'https://stories.example', origin:other},
    }));
    writeFileSync(join(app, 'app.contract'), `component App:
  state path = "/story"
  state other = "${other}/card"
  view:
    column:
      iframe src=path sandbox="allow-scripts" title="Opaque path"
      iframe src=path sandbox="allow-scripts allow-same-origin" title="Isolated path"
      iframe src=other sandbox="allow-scripts" title="Opaque address"
`);
    browser = await suiteBrowser('chromium');
    const page = await publishedPage(app, join(app, 'site'), browser);
    // The three mount in one pass, in document order.
    await page.waitForFunction(() => [...document.querySelectorAll('exact-preview')].at(-1)?.shadowRoot?.querySelector('iframe'));
    const mounted = await page.evaluate(() => [...document.querySelectorAll('exact-preview')]
      .map(host => host.shadowRoot?.querySelector('iframe')?.src ?? null));
    expect(mounted).toEqual([null, 'https://stories.example/story', other + '/card']);
  } finally {
    await browser?.close();
    rmSync(app, {recursive:true, force:true});
  }
}, 30_000);

test('a publication loads preview paths only from the origin that app.json names', () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-gallery-policy-'));
  try {
    const stories = 'https://stories.example';
    const isolated = 'sandbox="allow-scripts allow-same-origin"';
    const cases = [
      [`src=url ${isolated}`, {paths:stories}, null],
      [`src=url ${isolated}`, {paths:stories, editor}, null],
      [`src="/story" ${isolated}`, {paths:stories}, null],
      [`src="/story" ${isolated}`, {paths:stories, origin:'https://other.example'}, null],
      ['src="https://other.example/" sandbox=""', {paths:'dev', origin:'https://other.example'}, null, false],
      ['src="https://other.example/" sandbox=""', {paths:stories, origin:'https://other.example'}, null, false, stories],
      [`src="/story" ${isolated}`, {paths:stories}, 'different from app.origin', true, stories],
      [`src=url ${isolated}`, {paths:'dev'}, 'no origin for its previews'],
      ['src=url sandbox="allow-scripts"', {paths:stories}, 'Add allow-same-origin'],
      ['src="/story" sandbox=""', {paths:stories}, 'Add allow-same-origin'],
      [`src=url ${isolated}`, {paths:stories, origin:"'self'"}, 'Remove one of them'],
      ...['*', 'https:', 'https://*.example', 'http://localhost', stories, editor + '/', editor + '/v1',
        editor + '?a', editor + '#x', editor + ' ' + stranger, 'https://user@editor.invalid'].map(editor =>
        [`src=url ${isolated}`, {paths:stories, editor}, 'web_previews.editor']),
      [`src=url ${isolated}`, {paths:'*'}, 'canonical HTTPS'],
      [`src=url ${isolated}`, {paths:`http://${lan}:8766`}, 'canonical HTTPS'],
      [`src=url ${isolated}`, {paths:stories + '/v1'}, 'canonical HTTPS'],
    ];
    const run = (...args) => {
      const result = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), ...args], {cwd:app});
      return {passed:result.exitCode === 0, text:result.stdout.toString()};
    };
    for (const [index, [attributes, web_previews, refusal, separate = true, origin]] of cases.entries()) {
      const site = join(app, 'out-' + index);
      writeFileSync(join(app, 'app.json'),
        JSON.stringify({name:'Gallery', app:{id:'dev.exact.gallery', name:'Gallery', origin}, web_previews}));
      writeFileSync(join(app, 'app.contract'),
        `component App:\n  state url = "/story"\n  view:\n    iframe ${attributes} title="Story"\n`);
      const {passed, text} = run('--static-web', 'build', app, '--out', site, '--json');
      expect(passed, text).toBe(!refusal);
      if (refusal) {
        expect(JSON.parse(text).findings[0].message).toContain(refusal);
        // A check cannot know where a site will be served, so it leaves that fault to the build.
        if (web_previews.paths === 'dev') expect(run('check', 'web').passed).toBe(true);
        continue;
      }
      const {result} = JSON.parse(text);
      if (web_previews.editor) {
        expect(result.preview_policies['index.html']).toBe(result.head_policies['index.html']
          .replace("frame-ancestors 'self'", 'frame-ancestors ' + editor));
      } else expect(result.preview_policies).toBeUndefined();
      const html = readFileSync(join(site, 'index.html'), 'utf8');
      expect(html.includes('data-preview-paths')).toBe(separate);
      if (!separate) continue;
      expect(html).toContain(`data-preview-paths="${stories}"`);
      expect(/frame-src ([^"]*)"/.exec(html)[1].split(' ')).toContain(stories);
      expect(html).toContain('<exact-preview');
      expect(scriptIn(site, 'exact-preview.*.mjs')).toBeTruthy();
    }
  } finally {
    rmSync(app, {recursive:true, force:true});
  }
});

function writeReader(app, web_previews, worker = true, settings = {}) {
  mkdirSync(join(app, 'modules/web'), {recursive:true});
  writeFileSync(join(app, 'modules/web/index.mjs'), 'export function implementation(){return {label:()=>"Child"}}');
  writeFileSync(join(app, 'modules/web/work.mjs'), 'postMessage("ok")');
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    app:{id:'org.example.preview', name:'Preview'}, web_previews,
    web_routes:{client_shell:true}, ...settings,
    ...(worker ? {modules:['app-sources'], web_source_worker:'work.mjs'} : {web_live_markdown:true}),
  }));
  writeFileSync(join(app, 'app.contract'), `routes nav:
  gallery "/" Gallery render=client
  story "/story" Story render=client

component App:
  view:
    main:
      outlet

component Gallery:
  view:
    iframe src=path("story") title="Preview" sandbox="allow-scripts allow-same-origin" width=360 height=600

component Story:
  ${worker ? 'resource message = label() as shape string' : 'state message = "**Child**"'}
  view:
    ${worker ? 'text message testId="child"' : `column:
      input bind=message aria-label="Story"
      text message markup="markdown"`}
`);
}

function publishReader(app, name, release = false) {
  const site = join(app, name);
  const command = release ? ['build', 'web', '--release'] : ['--static-web', 'build', app];
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), ...command, '--out', site, '--json'], {cwd:app});
  expect(built.exitCode, built.stdout.toString().slice(0,1000)).toBe(0);
  writeFileSync(site + '.json', built.stdout);
  return site;
}

test('a reader with its own not-found page records every policy without an empty head list', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-missing-'));
  try {
    writeReader(app, {paths, editor}, false, {
      web_routes:{}, host:{web:{csp:{'img-src':['https://images.example']}}},
    });
    const source = join(app, 'app.contract');
    writeFileSync(source, readFileSync(source, 'utf8').replaceAll('render=client', 'render=build')
      .replace('story "/story" Story render=build', '$&\n  notfound Missing render=build')
      + '\ncomponent Missing:\n  view:\n    text "No story"\n');
    const site = publishReader(app, 'site');
    const {result} = JSON.parse(readFileSync(site + '.json'));
    expect(result.head_policies).toBeUndefined();
    const policy = result.reader_policies['404.html'];
    expect(policy).toContain("img-src 'self' data: https://images.example");
    expect((await staticPublication(site)('/missing')).found.policy).toBe(policy);
    const frames = staticPublication(site, {previewOrigin:paths});
    expect((await frames('/missing')).found.policy).toBe(policy.replace("frame-ancestors 'self'", 'frame-ancestors ' + editor));
  } finally {
    rmSync(app, {recursive:true, force:true});
  }
});

test('a literal frame on another server leaves the preview origin unused', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-literal-'));
  try {
    for (const [index, policy] of [{paths:'dev'}, {paths}, {paths, editor}].entries()) {
      writeReader(app, {...policy, origin:stranger}, policy.paths === 'dev');
      const source = join(app, 'app.contract');
      writeFileSync(source, readFileSync(source, 'utf8').replace('path("story")', `"${stranger}/"`));
      const site = publishReader(app, 'site-' + index);
      const {result} = JSON.parse(readFileSync(site + '.json'));
      const normal = result.reader_policies['index.html'];
      expect(normal).toContain("frame-ancestors 'self'");
      expect(result.web_previews).toBeUndefined();
      expect(result.preview_policies).toBeUndefined();
      if (policy.editor) {
        await refusesToListen(site, /preview origin must match/, {mode:['--preview-origin', paths, '--publication']});
        await withPublicationHost(site, url => checkResponsePolicy(url, normal));
      }
    }
  } finally {
    rmSync(app, {recursive:true, force:true});
  }
});

test('a published reader with preview paths requires a separate HTTPS editor', () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-refusal-'));
  try {
    writeReader(app, {paths});
    const refused = reason => {
      const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', join(app, 'site'), '--json']);
      expect(run.exitCode).not.toBe(0);
      expect(JSON.parse(run.stdout).findings[0].message).toContain(reason);
    };
    refused('web_previews.editor');
    writeReader(app, {paths, editor});
    const manifest = JSON.parse(readFileSync(join(app, 'app.json')));
    manifest.app.origin = paths + '/';
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    refused('app.origin');
    writeReader(app, {paths, editor});
    const source = join(app, 'app.contract');
    writeFileSync(source, readFileSync(source, 'utf8').replace('    text message', `    column:
      remote-surface testId="surface":
        text "Slot"
      text message`));
    refused("frame-src 'none'");
  } finally {
    rmSync(app, {recursive:true, force:true});
  }
});

test('a preview listener answers opening requests from the frame origin', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-data-'));
  const key = join(app, 'key'), cert = join(app, 'cert');
  let data;
  try {
    const made = Bun.spawnSync(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=127.0.0.1',
      '-addext', 'subjectAltName=IP:127.0.0.1', '-keyout', key, '-out', cert]);
    expect(made.exitCode, made.stderr.toString()).toBe(0);
    const asked = [];
    data = Bun.serve({hostname:'127.0.0.1', port:0, tls:{key:Bun.file(key), cert:Bun.file(cert)}, fetch(request) {
      // Without a CORS header only a page of this origin can read the reply.
      asked.push([new URL(request.url).pathname, request.headers.get('referer')]);
      return Response.json({value:'From the frame origin'});
    }});
    const {origin} = data.url;
    writeGallery(app, origin);
    const manifest = JSON.parse(readFileSync(join(app, 'app.json')));
    manifest.web_previews.editor = editor;
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    writeFileSync(join(app, 'app.contract'), `routes nav:
  gallery "/":
    story "/story"

type Reply = {
  value: string,
}

source title() -> Reply:
  url "${origin}/title"

component App:
  resource reply = title() as shape Reply else empty()
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      text reply.value
      iframe src="/story" title="Story" sandbox="allow-scripts allow-same-origin"
`);
    const site = publishReader(app, 'site');
    const mode = page => ['--preview-origin', origin, '--page-data', page, '--publication'];
    await refusesToListen(site, /--page-data.*--preview-origin/, {mode:mode(editor)});
    await withPublicationHost(site, async url => {
      const reply = await fetch(url + 'story');
      const html = await reply.text();
      expect(html).toContain('<!--exact-answer 0 ');
      expect(html).toContain('From the frame origin');
      expect(asked).toEqual([['/title', origin + '/story']]);
      const policy = reply.headers.get('content-security-policy');
      expect(policy).toBe(policyOf(html).replace("frame-ancestors 'self'", 'frame-ancestors ' + editor));
    }, {mode:mode(origin), settings:{NODE_EXTRA_CA_CERTS:cert}});
  } finally {
    data?.stop(true);
    rmSync(app, {recursive:true, force:true});
  }
});

test('a new editor replaces the framing policy of a story stored offline', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-offline-'));
  let server, browser;
  try {
    const build = (name, editor) => {
      writeReader(app, {paths, editor}, true, {host:{web:{offline:true}}});
      return staticPublication(publishReader(app, name), {previewOrigin:paths});
    };
    let serve = build('first', editor);
    server = Bun.serve({hostname:'127.0.0.1', port:0, async fetch(request) {
      const {found, status} = await serve(new URL(request.url).pathname);
      const headers = {'Content-Type':webContentType(found.route)};
      if (found.policy) headers['Content-Security-Policy'] = found.policy;
      return new Response(found.body, {status, headers});
    }});
    browser = await suiteBrowser('chromium');
    const context = await browser.newContext();
    const page = await context.newPage();
    const url = new URL('/story', server.url).href;
    await page.goto(url);
    await page.waitForFunction(() => !!navigator.serviceWorker.controller);
    const stored = await page.reload();
    expect(stored.fromServiceWorker()).toBe(true);
    expect(stored.headers()['content-security-policy']).toContain('frame-ancestors ' + editor);
    serve = build('second', stranger);
    await page.evaluate(async () => {
      const site = await navigator.serviceWorker.ready;
      await site.update();
      const next = site.installing;
      if (next) await new Promise(done => next.addEventListener('statechange', () => {
        if (['installed', 'redundant'].includes(next.state)) done();
      }));
    });
    await page.close();
    // The next worker takes over some time after the last page of the old one has closed.
    let reopened;
    for (const end = Date.now() + 10_000; ;) {
      const next = await context.newPage();
      reopened = await next.goto(url);
      expect(reopened.fromServiceWorker()).toBe(true);
      if (reopened.headers()['content-security-policy'].includes(stranger) || Date.now() > end) break;
      await next.close();
    }
    expect(reopened.headers()['content-security-policy']).toContain('frame-ancestors ' + stranger);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(app, {recursive:true, force:true});
  }
}, 30_000);

async function checkFrames(engine, main, frames, module) {
  const browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(8000);
    await page.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin === stranger) {
        const target = url.pathname === '/site' ? editor : paths;
        return route.fulfill({contentType:'text/html', body:`<iframe src="${target}/story"></iframe>`});
      }
      const serve = url.origin === paths ? frames : main;
      const {found, status} = await serve(url.pathname);
      if (!found) return route.fulfill({status});
      return route.fulfill({status, body:found.body, contentType:webContentType(found.route),
        headers:found.policy ? {'Content-Security-Policy':found.policy} : {}});
    });
    await page.goto(editor + '/');
    const child = page.frameLocator('iframe').getByText('Child', {exact:true});
    await child.waitFor();
    const runWorker = url => child.evaluate((_, src) => new Promise(resolve => {
      const blob = new Blob(['postMessage("ran")'], {type:'text/javascript'});
      try {
        const job = new Worker(src || URL.createObjectURL(blob));
        job.onmessage = event => resolve(event.data);
        job.onerror = () => resolve('blocked');
      } catch (error) { resolve(error.name); }
    }), url);
    if (module) expect(await runWorker(module), engine).toBe('ok');
    expect(['blocked', 'SecurityError']).toContain(await runWorker(null));
    for (const target of ['/site', '/frames']) {
      const refused = page.waitForEvent('console', message => message.text().includes('frame-ancestors'));
      await Promise.all([refused, page.goto(stranger + target)]);
    }
  } finally {
    await browser.close();
  }
}

test('only the editor can frame the published reader, with its original scripts and worker limits', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-preview-reader-'));
  try {
    for (const worker of [true, false]) {
      writeReader(app, {paths, editor}, worker);
      const site = publishReader(app, 'site-' + worker, !worker);
      const record = JSON.parse(readFileSync(site + '.json'));
      const normal = record.result.reader_policies['index.html'];
      expect(normal).toContain("frame-ancestors 'self'");
      expect(normal).toContain(worker ? "worker-src 'self';" : "worker-src 'none';");
      if (worker) expect(normal).toContain("'sha256-");
      expect(normal.includes("'wasm-unsafe-eval'")).toBe(!worker);
      const preview = normal.replace("frame-ancestors 'self'", 'frame-ancestors ' + editor);
      expect(record.result.preview_policies['index.html']).toBe(preview);
      const main = staticPublication(site);
      const frames = staticPublication(site, {previewOrigin:paths});
      expect((await main('/story')).found.policy).toBe(normal);
      expect((await frames('/story')).found.policy).toBe(preview);
      const missing = (await main('/missing')).found.policy;
      expect(missing).toContain("frame-ancestors 'self'");
      expect((await frames('/missing')).found.policy).toBe(missing.replace("frame-ancestors 'self'", 'frame-ancestors ' + editor));
      expect(() => staticPublication(site, {previewOrigin:editor})).toThrow();
      await withPublicationHost(site, origin => checkResponsePolicy(origin + 'story', preview),
        {mode:['--preview-origin', paths, '--publication']});
      const module = worker && '/' + record.result.files.find(row => row.file.endsWith('/work.mjs')).file;
      for (const engine of ['chromium', 'firefox', 'webkit']) {
        await checkFrames(engine, main, frames, module);
      }
      for (const changed of [undefined, preview + ' ' + stranger, preview.replace(/worker-src [^;]+/, 'worker-src *'),
        preview.replace("script-src 'self'", "script-src 'self' 'unsafe-inline'")]) {
        record.result.preview_policies['index.html'] = changed;
        writeFileSync(site + '.json', JSON.stringify(record));
        expect(() => staticPublication(site, {previewOrigin:paths})).toThrow('Invalid recorded preview');
      }
    }
  } finally {
    rmSync(app, {recursive:true, force:true});
  }
}, 90_000);

for (const [description, host, proxied] of [
  ['directly', 'localhost', false],
  ['on the LAN without a proxy', lanHosts[0], false],
  ['through a proxy that rewrites Host', '127.0.0.1', true],
]) test.skipIf(!host)(`exact dev frames the reader ${description}`, async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-dev-reader-'));
  let dev, browser, proxy, frames;
  try {
    writeReader(app, {paths:'dev'});
    if (proxied) proxy = proxyTo('localhost', () => frames);
    let read;
    const directLan = lanHosts.includes(host);
    ({dev, read} = serve(app, directLan ? ['--lan'] : [], {
      EXACT_DEV_PUBLIC_URL:'', EXACT_DEV_PREVIEW_URL:proxy ? `http://${host}:${proxy.port}` : '',
    }));
    frames = await read(/serving previews on port (\d+)/);
    const main = await read(/serving http:\/\/127\.0\.0\.1:(\d+)/);
    const origin = `http://${host}:${main}`;
    const header = async url => (await fetch(url, {method:'HEAD'})).headers.get('content-security-policy');
    const normal = await header(origin + '/');
    expect(normal).toContain("frame-ancestors 'self'");
    expect(normal).toContain("worker-src 'self'");
    browser = await suiteBrowser();
    const page = await browser.newPage();
    await page.goto(origin + '/');
    const child = page.frameLocator('iframe').getByText('Child', {exact:true});
    await child.waitFor({timeout:8000});
    expect(await child.evaluate(() => location.origin)).toBe(`http://${host}:${proxy?.port ?? frames}`);
    const editors = localEditors(main, directLan ? lanHosts : []);
    expect(await read(/editor origins: (.+)\n/)).toBe(editors);
    expect(await header(`http://${host}:${frames}/story`))
      .toBe(normal.replace("frame-ancestors 'self'", 'frame-ancestors ' + editors));
  } finally {
    await browser?.close();
    proxy?.stop(true);
    dev?.kill();
    await dev?.exited;
    rmSync(app, {recursive:true, force:true});
  }
}, 30_000);
