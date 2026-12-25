// Parameter shells that share one URL module: authentication, retries, timers and held requests.
import assert from 'node:assert/strict';
import {test} from 'bun:test';
import {createHash} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {importMap, policyOf, refusesToListen, refusesUnopenedContinuation, refusesUnrecordedBoot,
  withPublicationHost} from './publication-host.mjs';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';
import {countDoors} from './literal-browser.mjs';
import {contract} from './loader-law.mjs';

export function registerSharedUrls(engines, publishSite, follow) {
  test('parameter shells share an authenticated URL module and retain edits through handoff', async () => {
    const anchor = '  about "/about" render=build';
    assert.equal(contract.split(anchor).length, 2);
    const routes = Array.from({length: 8}, (_, i) => `  extra${i} "/extra${i}/:value${i}" render=request`);
    const marker = 'text "Item" testId="item"';
    assert.equal(contract.split(marker).length, 2);
    const source = contract.replace(anchor, [anchor, ...routes].join('\n'))
      .replace(marker, 'text "Item /*region.data*/ /*integrity{*/" testId="item"')
      .replace('text "About" testId="about"', `text "About" testId="about"
        dialog id="panel" popover="manual" aria-label="Options" display="grid"
          text "Options"
        button "Help" aria-describedby="hint"
        text "Details" id="hint" role="tooltip" popover="manual"`);
    const {out, regions} = publishSite('shared-url', source, true);
    const shell = n => readFileSync(join(out, `routes/${n}.html`), 'utf8');
    const opening = shell(1);
    const map = importMap(opening);
    const module = map.imports['regions/url'];
    const artifact = join(out, module);
    const bytes = readFileSync(artifact);
    const digest = createHash('sha256').update(bytes).digest('base64url');
    assert.equal(module, `/regions/${digest}.js`);
    assert.equal(map.integrity[module], `sha256-${digest}`);
    assert.match(bytes.toString(), /extra7/);
    for (const n of [1, 3, 10]) {
      assert.ok(shell(n).includes(`verifiedRegion("${module.slice(1)}",`));
      assert.doesNotMatch(shell(n), /function routeURL\(/);
      const {imports, integrity} = importMap(shell(n));
      assert.equal(imports['regions/url'], module);
      assert.equal(integrity[module], `sha256-${digest}`);
      assert.ok(Object.keys(integrity).length <= 4);
      assert.ok(integrity[regions.continuation]);
      assert.ok(integrity[regions.templates[n === 1 ? 'item' : `extra${n - 3}`]]);
      assert.equal(integrity[regions.templates.about], undefined);
    }
    assert.equal(regions.policies['routes/1.html'], policyOf(opening, true));
    const record = out + '.json', original = readFileSync(record, 'utf8');
    const envelope = JSON.parse(original);
    envelope.result.regions.policies['routes/1.html'] = policyOf(opening);
    try {
      writeFileSync(record, JSON.stringify(envelope));
      await refusesToListen(out, /policy for routes\/1\.html.*blob:/);
    } finally {
      writeFileSync(record, original);
    }
    const file = 'routes/1.html', document = join(out, file);
    const checkRecord = async (changed, update, reason) => {
      assert.notEqual(changed, opening);
      const seeded = JSON.parse(original);
      const artifact = seeded.artifacts.find(artifact => artifact.path.endsWith('/' + file));
      artifact.revision = createHash('sha256').update(changed).digest('hex');
      update(seeded.result.regions, changed);
      try {
        writeFileSync(document, changed);
        writeFileSync(record, JSON.stringify(seeded));
        await refusesToListen(out, reason);
      } finally {
        writeFileSync(document, opening);
        writeFileSync(record, original);
      }
    };
    const mapTag = /<script type="importmap">([\s\S]*?)<\/script>/;
    assert.equal(opening.match(new RegExp(mapTag.source, 'g')).length, 1);
    await refusesUnrecordedBoot(out, file, false);
    await refusesUnrecordedBoot(out, 'index.html', true);
    const updateMap = async (change, reason) => {
      const changed = opening.replace(mapTag, (_, body) => {
        const map = JSON.parse(body);
        change(map);
        return '<script type="importmap">' + JSON.stringify(map) + '</script>';
      });
      await checkRecord(changed, (regions, html) => {
        regions.policies[file] = policyOf(html, true);
      }, reason);
    };
    assert.notEqual(regions.templates.item, regions.templates.about);
    await updateMap(({imports, integrity}) => {
      imports[regions.templates.item.slice(1)] = regions.templates.about;
      integrity[regions.templates.about] = 'sha256-' + regions.templates.about.slice(9, -3);
    }, /import map for routes\/1\.html.*unsupported entries/);
    await updateMap(({integrity}) => {
      integrity[regions.templates.about] = 'sha256-' + regions.templates.about.slice(9, -3);
    }, /import map for routes\/1\.html.*unexpected integrity/);
    // Another route's template, with a matching map and entry, is not this shell's dependency.
    assert.equal(regions.entries[file].route, 'item');
    assert.equal(regions.entries[file].template, regions.templates.item);
    const aboutShell = opening.replace(mapTag, (_, body) => {
      const map = JSON.parse(body);
      assert.ok(map.integrity[regions.templates.item]);
      delete map.integrity[regions.templates.item];
      map.integrity[regions.templates.about] = 'sha256-' + regions.templates.about.slice(9, -3);
      return '<script type="importmap">' + JSON.stringify(map) + '</script>';
    });
    for (const [route, reason] of [
      [null, /import map for routes\/1\.html names a template other than its route's/],
      ['about', /route table serves routes\/1\.html for a route other than about/],
    ]) {
      await checkRecord(aboutShell, (regions, html) => {
        regions.policies[file] = policyOf(html, true);
        regions.entries[file].template = regions.templates.about;
        if (route) regions.entries[file].route = route;
      }, reason);
    }
    // The content-addressed continuation, not the envelope, names each route's template: a record
    // that gives item about's template in its table, entry and map still disagrees with it.
    assert.ok(readFileSync(join(out, regions.continuation), 'utf8').startsWith('const regionPaths={'));
    await checkRecord(aboutShell, (regions, html) => {
      regions.policies[file] = policyOf(html, true);
      regions.templates.item = regions.entries[file].template = regions.templates.about;
    }, /continuation opens item with another template than the envelope records/);
    const browser = await suiteBrowser('chromium', engines.chromium);
    try {
      await withPublicationHost(out, async origin => {
        const page = await browser.newPage();
        await page.addInitScript(countDoors);
        const errors = [];
        page.on('pageerror', error => errors.push(error.message));
        const requested = Promise.withResolvers();
        const delivery = Promise.withResolvers();
        await page.route(`**${module}`, async route => {
          requested.resolve();
          await delivery.promise;
          await route.continue();
        });
        const loaded = page.goto(new URL('/items/open', origin).href, {waitUntil: 'domcontentloaded'});
        try {
          await requested.promise;
          assert.equal(await page.getByTestId('item').textContent(), 'Item /*region.data*/ /*integrity{*/');
          assert.equal(await page.getByTestId('count').textContent(), '0');
        } finally {
          delivery.resolve();
        }
        await loaded;
        await page.waitForFunction(() => self.doors > 0);
        await page.getByTestId('increment').click();
        assert.equal(await page.getByTestId('count').textContent(), '1');
        await page.getByTestId('about-link').click();
        await page.getByTestId('about').waitFor();
        assert.equal(await page.getByTestId('count').textContent(), '1');
        assert.deepEqual(await page.locator('#panel').evaluate(panel => {
          const states = [getComputedStyle(panel).display];
          for (const action of ['showPopover', 'hidePopover', 'showModal', 'close']) {
            panel[action]();
            states.push(getComputedStyle(panel).display);
          }
          return states;
        }), ['none', 'grid', 'none', 'grid', 'none']);
        await page.getByTestId('about').hover();
        await page.getByRole('button', {name: 'Help'}).hover();
        await page.locator('#hint:popover-open').waitFor({timeout: 5000});
        await page.goto(new URL('/extra7/fresh', origin).href);
        await page.waitForFunction(() => self.doors > 0);
        await page.getByTestId('increment').click();
        assert.equal(await page.getByTestId('count').textContent(), '1');
        assert.deepEqual(errors, []);
        const refused = await browser.newPage();
        const withoutIntegrity = opening.replace(/(<script type="importmap">).*?(<\/script>)/s,
          (_, open, close) => open + JSON.stringify({imports: map.imports}) + close);
        assert.notEqual(withoutIntegrity, opening);
        const incoming = new URL('/items/open', origin).href;
        await refused.route(incoming, route => route.fulfill({
          contentType: 'text/html',
          headers: {'content-security-policy': policyOf(withoutIntegrity, true)},
          body: withoutIntegrity,
        }));
        await refused.route(`**${module}`, route => route.fulfill({
          contentType: 'text/javascript',
          body: `export const routeRows=[],paramNames=[],routePathname=()=>{},routeURL=()=>{},urlEncode=()=>{},regionLoader=()=>()=>{},open=()=>{};
          document.body.dataset.unverified = "ran";`,
        }));
        const failed = refused.waitForEvent('console', message => message.text().includes('Region integrity check failed'));
        await refused.goto(incoming);
        assert.equal(await refused.locator('body').getAttribute('data-unverified'), null);
        await failed;
        assert.equal(await refused.locator('body').getAttribute('data-unverified'), null);
        assert.equal(await refused.getByTestId('count').textContent(), '0');
        assert.equal(await refused.getByTestId('item').textContent(), 'Item /*region.data*/ /*integrity{*/');
        assert.equal(await refused.getByTestId('item').isVisible(), true);
        await refused.getByTestId('about-link').click();
        await refused.waitForURL(new URL('/about', origin).href);
        await refused.getByTestId('about').waitFor();

        const compatible = await browser.newPage();
        await compatible.addInitScript(countDoors);
        await compatible.route(incoming, route => route.fulfill({
          contentType: 'text/html',
          headers: {'content-security-policy': policyOf(withoutIntegrity, true)},
          body: withoutIntegrity,
        }));
        await compatible.goto(incoming);
        await compatible.waitForFunction(() => self.doors > 0);
        await compatible.getByTestId('increment').click();
        await compatible.waitForFunction(() => document.querySelector('[data-testid=count]').textContent === '1');

      });
    } finally {
      await browser.close();
    }
  }, 60000);

  test('a shell the split keeps whole opens other routes and runs their handlers', async () => {
    const anchor = '  about "/about" render=build', marker = '        text "Item" testId="item"\n';
    assert.equal(contract.split(anchor).length, 2);
    assert.equal(contract.split(marker).length, 2);
    const routes = Array.from({length: 8}, (_, i) => `  extra${i} "/extra${i}/:value${i}" render=request`);
    // Reading the stack needs the router, so the item shell keeps its full activation.
    const source = contract.replace(anchor, [anchor, ...routes].join('\n'))
      .replace(marker, marker + '        text `${stack(nav).length}` testId="depth"\n');
    const {out, regions} = publishSite('kept-shell', source, true);
    assert.ok(regions.shared_url);
    assert.equal(regions.policies['routes/1.html'], undefined);
    assert.ok(regions.policies['routes/3.html']);
    const browser = await suiteBrowser('chromium', engines.chromium);
    try {
      await withPublicationHost(out, async origin => {
        const page = await browser.newPage(), errors = [];
        page.on('pageerror', error => errors.push(error.message));
        const count = n => page.waitForFunction(n => document.querySelector('[data-testid=count]')?.textContent === n, String(n));
        await page.goto(new URL('/items/one', origin).href);
        await page.getByTestId('depth').waitFor();
        await page.getByTestId('increment').click();
        await count(1);
        await follow(page, 'about-link', 'about');
        await page.getByTestId('increment').click();
        await count(2);
        await follow(page, 'item-link', 'item');
        assert.deepEqual(errors, []);
      });
    } finally {
      await browser.close();
    }
  }, 120000);

  test('a local timer fires while the shared URL request is held', async () => {
    const source = contract
      .replace('  about "/about" render=build', Array.from({length: 8},
        (_, i) => `  more${i} "/more${i}/:id" render=request`).concat('  about "/about" render=build').join('\n'))
      .replace('  view\n', '  task timer when true\n    after(300, increment)\n  view\n')
      .replace('        text "Item" testId="item"', '        text top(nav).params.id testId="item"');
    const {out} = publishSite('timer-with-shared-url', source, true);
    const shell = readFileSync(join(out, 'routes/1.html'), 'utf8');
    const module = importMap(shell).imports['regions/url'];
    assert.ok(module, 'the timer entry belongs to a publication with a shared URL module');
    await refusesUnrecordedBoot(out, 'routes/1.html', true);
    const browser = await suiteBrowser('chromium', engines.chromium);
    try {
      await withPublicationHost(out, async origin => {
        const page = await browser.newPage();
        const held = Promise.withResolvers(), release = Promise.withResolvers();
        await page.route(`**${module}`, async request => {
          held.resolve();
          await release.promise;
          await request.continue();
        });
        const loaded = page.goto(new URL('/items/one', origin).href);
        try {
          await held.promise;
          await page.waitForFunction(() => document.querySelector('[data-testid=count]').textContent === '1',
            null, {timeout: 2000});
          assert.equal(await page.getByTestId('item').textContent(), 'one');
        } finally {
          release.resolve();
          await loaded;
        }
      });
    } finally {
      await browser.close();
    }
  }, 60000);

  test('a timer shell whose links resolve at run time keeps every route row', async () => {
    const link = '        link href=path("about") testId="about-link"\n          text "About"';
    assert.equal(contract.split(link).length, 2);
    const source = contract
      .replace('  about "/about" render=build', Array.from({length: 8},
        (_, i) => `  more${i} "/more${i}/:id" render=request`).concat('  about "/about" render=build').join('\n'))
      .replace('  view\n', '  derive target = "/about"\n  task timer when true\n    after(300, increment)\n  view\n')
      .replace(link, ['        link href=target testId="about-link"', '          text "About"',
        '        for listed in ["/about"] key=listed', '          link href=listed testId="listed-link"',
        '            text "Listed"'].join('\n'));
    const {out} = publishSite('timer-runtime-hrefs', source, true);
    const shell = readFileSync(join(out, 'routes/1.html'), 'utf8');
    assert.ok(importMap(shell).imports['regions/url'], 'the timer shell belongs to a shared publication');
    assert.match(shell, /<script data-exact-region-boot>/);
    // A runtime href is resolved against the whole table, not the one local route row.
    assert.doesNotMatch(shell, /coldParams/);
    const browser = await suiteBrowser('chromium', engines.chromium);
    try {
      await withPublicationHost(out, async origin => {
        const page = await browser.newPage();
        const errors = [];
        page.on('pageerror', error => errors.push(error.message));
        await page.goto(new URL('/items/one', origin).href);
        await page.waitForFunction(() => document.querySelector('[data-testid=count]').textContent === '1');
        assert.equal(await page.getByTestId('about-link').getAttribute('href'), '/about');
        assert.equal(await page.getByTestId('listed-link').getAttribute('href'), '/about');
        assert.doesNotMatch(await page.locator('body').textContent(), /UnknownRoute/);
        await page.getByTestId('listed-link').click();
        await page.getByTestId('about').waitFor();
        assert.deepEqual(errors, []);
      });
    } finally {
      await browser.close();
    }
  }, 60000);

  for (const engine of Object.keys(engines)) {
    test(engine + ' refuses an unverified template preload and retries the same route', async () => {
      const routes = Array.from({length: 8}, (_, i) => `  defer${i} "/defer${i}/:id" render=request`);
      const source = contract.replace('component App', routes.join('\n') + '\n\ncomponent App');
      const {out, regions} = publishSite('preloaded-' + engine, source, true);
      const template = regions.templates.about;
      const valid = readFileSync(join(out, template), 'utf8');
      const browser = await suiteBrowser(engine, engines[engine]);
      try {
        await withPublicationHost(out, async origin => {
          const page = await browser.newPage();
          await page.addInitScript(countDoors);
          await page.addInitScript(() => {
            self.failures = [];
            self.violations = [];
            navigation.addEventListener('navigateerror', event => self.failures.push(event.message));
            addEventListener('securitypolicyviolation', event => self.violations.push(event.violatedDirective));
          });
          let requests = 0, restored = false;
          await page.route('**' + template, route => {
            requests++;
            return route.fulfill({
              headers: {'content-type': 'text/javascript', 'cache-control': 'no-store'},
              body: restored ? valid : valid + '\n// Changed template bytes',
            });
          });
          const opening = new URL('/items/open', origin).href;
          await page.goto(opening);
          await page.waitForFunction(() => self.doors > 0);
          const preload = await page.evaluate(path => new Promise(resolve => {
            const link = document.createElement('link');
            link.rel = 'modulepreload';
            link.href = path;
            link.onload = () => resolve('loaded');
            link.onerror = () => resolve('refused');
            document.head.append(link);
          }), template);
          assert.equal(preload, 'loaded');
          assert.equal(requests, 1, 'the document preloaded the changed module before navigation');
          await page.getByTestId('increment').click();
          const follow = () => page.getByTestId('about-link').evaluate(link => link.click());
          await follow();
          await page.waitForFunction(url => self.failures.length === 1 && location.href === url, opening);
          assert.match((await page.evaluate(() => self.failures))[0], /Region integrity check failed/);
          assert.equal(requests, 2, 'authentication made a separate request');
          assert.equal(await page.getByTestId('about').count(), 0);
          assert.equal(await page.getByTestId('count').textContent(), '1');

          restored = true;
          await follow();
          await page.waitForFunction(() => self.failures.length > 1 || document.querySelector('[data-testid="about"]'));
          assert.equal(requests, 3, 'a rejected template is requested again');
          assert.equal(await page.getByTestId('about').count(), 1);
          assert.equal(new URL(page.url()).pathname, '/about');
          assert.equal(await page.getByTestId('count').textContent(), '1', 'the original document activated the route');
          assert.deepEqual(await page.evaluate(() => self.violations), []);
        });
      } finally {
        await browser.close();
      }
    }, 60000);
  }

  test('a shared parameter link waits for its own URL while the module is held', async () => {
    const declaration = '  about "/about" render=build';
    const link = 'link href=path("about") testId="about-link"';
    assert.equal(contract.split(declaration).length, 2);
    assert.equal(contract.split(link).length, 2);
    const routes = Array.from({length: 8}, (_, i) => `  more${i} "/more${i}/:id" render=request`);
    const source = contract.replace(declaration, [declaration, '  detail "/detail/:id" render=request', ...routes].join('\n'))
      .replace(link, 'link href=path("detail", top(nav).params.id) testId="about-link"')
      .replace('      if top(nav).name == "about"', `        for item, i in ["books"] key=item
          link href=path("detail", item) testId="constant-item"
            text "Books"
          link href=path("detail", i.toString()) testId="constant-index"
            text "First"
        for item, i in [top(nav).params.id] key=item
          link href=path("detail", item) testId="url-item"
            text "Current item"
          link href=path("detail", i.toString()) testId="url-index"
            text "Current position"
      if top(nav).name == "about"`)
      .replace('      button press=increment', '      if top(nav).name == "detail"\n        text top(nav).params.id testId="detail"\n      button press=increment');
    const routed = source.replace('  view\n    column', '  action follow(url: string)\n    nav = go(nav, url)\n  view\n    column navigationKey=top(nav).id.toString() navigate=follow');
    assert.notEqual(source, routed);
    const {out} = publishSite('pending-link', routed, true, false, null);
    const opening = readFileSync(join(out, 'routes/1.html'), 'utf8');
    const module = importMap(opening).imports['regions/url'];
    const browser = await suiteBrowser('chromium', engines.chromium);
    try {
      await withPublicationHost(out, async origin => {
        const page = await browser.newPage();
        const requested = Promise.withResolvers(), delivery = Promise.withResolvers();
        await page.route(`**${module}`, async request => {
          requested.resolve();
          await delivery.promise;
          await request.continue();
        });
        const incoming = new URL('/items/blue', origin).href;
        const loaded = page.goto(incoming);
        try {
          await requested.promise;
          const anchor = page.getByTestId('about-link');
          assert.equal(await anchor.getAttribute('href'), null);
          assert.equal(await page.getByTestId('constant-item').getAttribute('href'), '/detail/books');
          assert.equal(await page.getByTestId('constant-index').getAttribute('href'), '/detail/0');
          assert.equal(await page.getByTestId('url-item').getAttribute('href'), null);
          assert.equal(await page.getByTestId('url-index').getAttribute('href'), null);
          await anchor.click({force: true, noWaitAfter: true});
          assert.equal(page.url(), incoming);
        } finally {
          delivery.resolve();
        }
        await loaded;
        await page.waitForFunction(() => document.querySelector('[data-testid=about-link]').getAttribute('href') === '/detail/blue');
        const anchor = page.getByTestId('about-link');
        assert.equal(await anchor.getAttribute('href'), '/detail/blue');
        assert.equal(await page.getByTestId('constant-item').getAttribute('href'), '/detail/books');
        assert.equal(await page.getByTestId('constant-index').getAttribute('href'), '/detail/0');
        assert.equal(await page.getByTestId('url-item').getAttribute('href'), '/detail/blue');
        assert.equal(await page.getByTestId('url-index').getAttribute('href'), '/detail/0');
        await anchor.click();
        await page.getByTestId('detail').waitFor();
        assert.equal(await page.getByTestId('detail').textContent(), 'blue');
        assert.equal(new URL(page.url()).pathname, '/detail/blue');
      });
    } finally {
      await browser.close();
    }
  }, 60000);

  test('press-only shared URL modules omit the no-press door and manifest', async () => {
    const declaration = '  about "/about" render=build';
    const view = '      button press=increment testId="increment"';
    assert.equal(contract.split(declaration).length, 2);
    assert.equal(contract.split(view).length, 2);
    const routes = Array.from({length: 8}, (_, i) => `  press${i} "/press${i}/:id" render=request`);
    const source = contract.replace(declaration, [declaration, ...routes].join('\n'))
      .replace(view, '      link href=path("home")\n        text "Home"\n' + view);
    const {out, regions} = publishSite('press-only', source, true);
    const opening = readFileSync(join(out, 'routes/1.html'), 'utf8');
    const module = importMap(opening).imports['regions/url'];
    assert.ok(opening.includes(`verifiedRegion("${module.slice(1)}",`));
    assert.doesNotMatch(opening, /regionModules\.open/);
    const code = readFileSync(join(out, module), 'utf8');
    assert.match(code, /export function regionLoader/);
    assert.doesNotMatch(code, /export function open|const regionPaths=|const regionTarget=/);
    assert.equal(Object.keys(regions.policies).length, 11);
    assert.equal(await refusesUnopenedContinuation(out), 3, 'the press loader, its boot and the shared URL module');
  }, 60000);
}
