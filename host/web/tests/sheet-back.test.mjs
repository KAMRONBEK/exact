// A browser's Back one entry down is the innermost shown sheet's to take, as Escape is (LLP 1038 D7): a sheet that
// closes only by its own buttons, nested over another sheet or inside a pushed route's own stack, refuses it, and the
// outer route's Back control is not pressed. The web host's navigation module over a stand-in router, whose two visits
// are the history's entries; the nested stacks are the page's alone.
import { expect, afterAll } from 'bun:test';
import { suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { engineTests } from '../../../scripts/coverage.mjs';
import { hostFixtureFile } from './glue-fixture.mjs';

const engineTest = await engineTests(['chromium', 'webkit']);
const navigationModule = hostFixtureFile(new URL('../navigation.js', import.meta.url), 'utf8');

// `outer`: how the route over the root shows itself; a stack inside it ends in a sheet closed by none
const page = outer => `<div id="exact-root"><main id="nav" navigationKey="0" navigationBack="back">
  <div navigationKey="0" data-exact-visit="0"><header><h1>Home</h1></header></div>
</main></div>
<script type="module">
  import { navigation } from './navigation.js';
  const root = document.getElementById('exact-root'), nav = document.getElementById('nav'), calls = window.calls = [];
  const show = (top, url, visits) => {
    nav.setAttribute('navigationKey', String(top));
    navigation.project(root, line => calls.push('log ' + line));
    navigation.apply({ top, url, removed: [], visits, roots: [0], tab: 'home' });
  };
  navigation.connect(root, location => { calls.push('navigate ' + location); return true; }, line => calls.push('log ' + line),
    id => calls.push('host back ' + id), location => calls.push('host go ' + location));
  show(0, '/', [[0, '/']]);
  nav.insertAdjacentHTML('beforeend', '<div navigationKey="1" data-exact-visit="1" ${outer}><header><button id="back">Done</button><h2>Outer</h2></header>'
    + '<main id="inner" navigationKey="31" navigationBack="back"><div navigationKey="30"></div><div navigationKey="31" navigationPresentation="modal" closedby="none"><h2>Locked</h2></div></main></div>');
  document.querySelector('[navigationKey="1"] #back').addEventListener('click', () => calls.push('pressed 1'));
  show(1, '/outer', [[0, '/'], [1, '/outer']]);
  window.ready = true;
</script>`;

let server;
afterAll(() => server?.stop(true));
const serve = html => {
  server?.stop(true);
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(request) {
    const path = new URL(request.url).pathname;
    return path === '/navigation.js' ? new Response(navigationModule, { headers: { 'content-type': 'text/javascript' } })
      : new Response(html, { headers: { 'content-type': 'text/html' } });
  } });
  return server.url.href;
};

for (const engine of ['chromium', 'webkit']) {
  for (const [shape, outer] of [['over another sheet', 'navigationPresentation="modal"'], ['inside a pushed route\'s own stack', '']]) {
    engineTest[engine](`${engine}: a browser Back leaves a nested sheet closed by none open, ${shape}`, async () => {
      const browser = await suiteBrowser(engine), context = await browser.newContext({ viewport: { width: 390, height: 700 } });
      try {
        const p = await context.newPage();
        await p.goto(serve(page(outer)));
        await p.waitForFunction(() => window.ready && history.state?.exact === 1);
        await p.evaluate(() => calls.splice(0));
        await p.evaluate(() => history.back());
        await p.waitForFunction(() => calls.some(line => line.includes('Back refused')));
        await p.waitForFunction(() => history.state?.exact === 1);
        expect(await p.evaluate(() => [location.pathname, calls.filter(line => !line.startsWith('log project'))])).toEqual(['/outer', [
          'log history: Back refused: route 31 is closedby="none"; restoring the entry',
        ]]);
      } finally { await context.close(); }
    }, 60_000);
  }
}
