import { expect, test } from 'bun:test';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { staticPublication } from '../serve/static-publication.mjs';
import { webContentType } from '../serve/serve.mjs';
import { login, session } from './auth-cookie/login.mjs';
import { webPublisher, withBrowserApp } from './support/browser.mjs';

test('a stateless package starts fresh and only its reader fetches it', async () => {
  await withBrowserApp('stateless', async (app, chromium) => {
    const write = (name, text) => writeFileSync(join(app, name), text);
    write('app.json', '{"app":{"id":"example.words","name":"Words"}}');
    const contract = `component App:
  state key = "first"
  resource label = plain() as shape string
  resource answer = lookup(key) when key != "first" as shape string else empty()
  action choose(value: string):
    key = value
  view:
    column:
      text label
      text answer
      text (match failure(answer) { case some(f) => f.code + " " + f.message, case none => "" })
      button "Two" press=choose("second")
      button "Three" press=choose("third")
      button "Missing" press=choose("missing")
      button "Slow" press=choose("slow")
      button "Overrides" press=choose("overrides")
`;
    write('app.contract', contract);
    write('helper.ts', `import {read as lookup} from 'words'
export function read(key: string) { return lookup(key) }`);
    write('app.ts', `import {read} from './helper'
export function plain() { return "first" }
export function lookup(key: string) { return read(key) }`);
    mkdirSync(join(app, 'node_modules/words'), {recursive: true});
    write('node_modules/words/package.json', '{"browser":{"./optional.ts":false}}');
    write('node_modules/words/optional.ts', 'export default {node: true}');
    write('node_modules/words/index.ts', `import optional from './optional.ts'
let calls = 0
class Details extends Error {
  constructor(name: string) { super(); this.name = name }
}
export function read(key: string) {
  if (optional.node) return "wrong entry"
  if (typeof fetch !== "undefined" || typeof WebSocket !== "undefined"
    || typeof indexedDB !== "undefined") return "ambient"
  if (!Object.isFrozen(Object.prototype) || !Object.isFrozen(Error.prototype)
    || !Object.isFrozen(Array.prototype) || !Object.isFrozen(Object.getPrototypeOf(read))) return "mutable"
  if (key === "missing") throw Object.assign(new Error("Absent"), {code: "E_MISSING"})
  if (key === "overrides") {
    const arr: string[] = []
    const fn = () => "call"
    arr.toString = () => "array"
    fn.toString = () => "function"
    return String(arr) + " " + String(fn)
  }
  const words: Record<string, string> = {second: "Two", third: "Three"}
  const label = {}
  label.toString = () => new Details(words[key]).name
  return String(label) + ++calls
}`);
    for (const mode of ['release', 'dev', 'account']) {
      const account = mode === 'account';
      if (account) {
        copyFileSync('web/tests/auth-cookie/app.json', join(app, 'app.json'));
        write('app.contract', 'type Who = { subject: string }\n' + contract
          .replace('  state key', '  resource user = exactAccount() as shape Who\n  state key')
          .replace('      text label', '      text user.subject\n      text label'));
      }
      const out = join(app, mode);
      const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app,
        '--out', out, '--json', mode === 'dev' ? '--dev' : '--map']);
      expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
      if (mode === 'release') {
        const maps = JSON.parse(build.stdout).result.app_source_maps;
        const sources = prefix => Object.entries(maps)
          .filter(([path]) => path.startsWith('assets/' + prefix + '.'))
          .flatMap(([, {map}]) => map.sources);
        expect(sources('call')).toContain('app.ts');
        expect(sources('call')).toContain('helper.ts');
        expect(sources('npm')).toContain('node_modules/words/index.ts');
      }
      write(mode + '.json', build.stdout);
      const site = await staticPublication(out);
      const reader = login('reader');
      const requests = [];
      let delayPackage;
      const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
        const path = new URL(request.url).pathname;
        requests.push(path);
        if (path === '/auth/session') return session(reader);
        if (path.startsWith('/assets/npm.')) await delayPackage?.();
        const {found, status} = await site(path);
        if (!found) return new Response(null, {status});
        const headers = {'Content-Type': webContentType(found.route), 'Cache-Control': 'no-store'};
        if (found.policy) headers['Content-Security-Policy'] = found.policy;
        return new Response(found.body, {headers, status});
      }});
      async function verify(browser) {
        requests.length = 0;
        const page = await browser.newPage();
        page.setDefaultTimeout(5000);
        try {
          await page.clock.install({time: new Date(0)});
          await page.addInitScript(() => {
            window.starts = window.stops = 0;
            window.Worker = class extends Worker {
              constructor(...args) { super(...args); window.starts++; }
              terminate() { window.stops++; super.terminate(); }
            };
          });
          const response = await page.goto(server.url.href);
          const policy = await response.headerValue('Content-Security-Policy');
          expect(policy).toContain("worker-src 'self' blob:");
          expect(policy).not.toContain('unsafe-eval');
          await page.getByText('first').waitFor();
          const fetched = () => requests.some(path => path.startsWith('/assets/npm.'));
          expect(fetched()).toBe(false);
          if (account) await page.getByText('reader').waitFor();
          const initial = account ? 1 : 0;
          expect(await page.evaluate(() => window.starts)).toBe(initial);
          const choose = name => page.getByRole('button', {name, exact: true}).click();
          // Stop wall time so a download can finish one millisecond before the deadline.
          await page.clock.pauseAt(new Date(60000));
          delayPackage = () => page.clock.fastForward(29999);
          await choose('Two');
          await page.getByText('Two1').waitFor();
          delayPackage = undefined;
          expect(fetched()).toBe(true);
          await choose('Three');
          await page.getByText('Three1').waitFor();
          expect(await page.evaluate(() => window.starts)).toBe(initial + 2);
          delayPackage = () => page.clock.fastForward(30000);
          await choose('Slow');
          await page.getByText('Source timed out').waitFor();
          delayPackage = undefined;
          expect(await page.evaluate(() => window.stops)).toBe(initial + 3);
          await page.clock.resume();
          await choose('Missing');
          await page.getByText('Absent').waitFor();
          expect(await page.getByText('Absent').innerText()).toContain('E_MISSING');
          await choose('Overrides');
          await page.getByText('array function').waitFor();
        } finally {
          await page.context().close();
        }
      }
      try {
        await verify(chromium);
        for (const engine of ['firefox', 'webkit']) {
          const browser = await suiteBrowser(engine);
          try { await verify(browser); }
          finally { await browser.close(); }
        }
      } finally {
        server.stop(true);
      }
    }
  });
}, 60000);
