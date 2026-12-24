import {expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture = join(import.meta.dir, 'fixtures/local-read');

for (const dev of [false, true]) test('a routed local read keeps its guard and latest answer, dev=' + dev, async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-local-read-'));
  const out = join(root, 'site');
  let browser, server;
  try {
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build',
      fixture, ...dev ? ['--dev'] : [], '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    const serve = staticPublication(out);
    server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
      const {pathname} = new URL(request.url);
      const {found} = await serve(pathname);
      const type = /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8';
      return new Response(found.body, {headers: {'Content-Type': type}});
    }});
    browser = await suiteBrowser();
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    const shows = (id, text) => page.getByTestId(id).and(page.getByText(text, {exact: true})).waitFor();
    const asks = names => page.waitForFunction(
      names => JSON.stringify(window.replies?.map(([name]) => name)) === names, JSON.stringify(names));
    const answer = (index, value) => page.evaluate(async ([index, value]) => {
      window.replies[index][1](value);
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    }, [index, value]);

    await page.goto(new URL('/cards', server.url).href);
    await asks(['signedIn', 'red']);
    await shows('screen', 'Waiting');
    await answer(0, true);
    await shows('screen', 'Cards');

    await page.getByText('Blue', {exact: true}).click();
    await page.getByText('Green', {exact: true}).click();
    await asks(['signedIn', 'red', 'blue', 'green']);
    await answer(3, 'green card');
    await shows('page', 'green card');
    await answer(2, 'blue card');
    await answer(1, 'red card');
    await shows('page', 'green card');

    await page.getByText('Refresh', {exact: true}).click();
    await asks(['signedIn', 'red', 'blue', 'green', 'green']);
    await answer(4, 'new green card');
    await shows('page', 'new green card');
    await shows('screen', 'Cards');
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 30000);
