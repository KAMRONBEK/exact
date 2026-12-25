import {expect} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';
import {webPublisher} from './browser.mjs';

export const edits = {name:'Edits', app:{id:'dev.exact.edits', name:'Edits'}};

/** Publish one Contract source with each list of build flags, and run the check in a new page. */
export async function exerciseSource(source, builds, run, manifest = edits) {
  const dir = mkdtempSync(join(tmpdir(), 'exact-routed-edit-'));
  let browser;
  try {
    const app = join(dir, 'app');
    mkdirSync(app);
    writeFileSync(join(app, 'app.contract'), source);
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    browser = await suiteBrowser();
    for (const flags of builds) {
      const out = join(dir, flags.length ? 'development' : 'release');
      const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, ...flags, '--out', out, '--json']);
      expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
      const page = await browser.newPage();
      try {
        page.setDefaultTimeout(5000);
        const serve = route => {
          const path = new URL(route.request().url()).pathname;
          const shell = manifest.web_routes?.client_shell && route.request().isNavigationRequest();
          return route.fulfill({path:join(out, shell || path === '/' ? 'index.html' : path)});
        };
        await page.route('https://app.test/**', serve);
        const errors = [];
        page.on('pageerror', error => errors.push(error.message));
        await run(page, {
          serve,
          file: pathToFileURL(join(out, 'index.html')).href,
          click: name => page.getByRole('button', {name, exact:true}).click(),
          show: text => page.getByText(text, {exact:true}).waitFor(),
          edit: name => page.getByRole('textbox', {name, exact:true}),
        });
        expect(errors).toEqual([]);
      } finally {
        await page.close();
      }
    }
  } finally {
    await browser?.close();
    rmSync(dir, {recursive:true, force:true});
  }
}
