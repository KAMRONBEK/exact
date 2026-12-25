import { expect, test } from 'bun:test';
import { join } from 'node:path';

export function windowModeTests(publish, inBrowsers, fixtures) {
  test('window mode turns change only affected attributes and match the engine', async () => {
    await publish('window_modes_publish_engine_readings');
    const { directory, server } = fixtures();
    await inBrowsers(async (browser, name) => {
      const failures = [];
      for (const placement of ["plain", "scroll", "route", "tabs", "viewport"]) for (const size of [8, 512]) for (const pins of [false, true]) for (const development of [false, true]) {
        const fixture = `window-${placement}-${size}-${pins}`;
        const routed = placement === 'route' || placement === 'tabs';
        const publication = fixture + '-' + development;
        const page = await browser.newPage(routed ? { extraHTTPHeaders: { 'x-mode-fixture': publication } } : {});

        try {
          const errors = [];
          page.on('pageerror', error => errors.push(error.message));
          const expected = await Bun.file(join(directory, fixture + '.json')).json();
          if (pins) {
            const anchor = 'row.mode!==node._row?.mode';
            await seededPublication(page, anchor, `(${anchor}||node.dataset.testid===globalThis.seedFixedPin)`);
          }
          await page.goto(new URL(routed ? '/' : publication + '/', server.url).href);
          const results = await page.evaluate(({ ids, development, size, pins, fixedSeeds }) => {
            const root = document.body;
            const retained = root.querySelector('[data-testid=retained]');
            if (retained.querySelectorAll('*').length + 1 !== size) throw Error('wrong retained size');
            const lookup = id => root.querySelector('[data-testid="' + id + '"]');
            const [flip, idle] = ['flip', 'idle'].map(lookup);
            const pin = lookup('same');
            const isPin = node => node instanceof Element && node !== root && node.hasAttribute('data-exact-mode');
            const read = () => Object.fromEntries(ids.map(id => {
              const node = lookup(id);
              return [id, {
                value: getComputedStyle(node).rowGap,
                selection: development ? root.sessionHost.styleTrace(id, 'row_gap')[0].selection : null,
              }];
            }));
            const isRetained = row => row?.attrs?.['data-testid']?.startsWith?.('retained-');
            const children = Object.getOwnPropertyDescriptor(Element.prototype, 'children');
            const set = Element.prototype.setAttribute;
            const readAttribute = Element.prototype.getAttribute;
            const query = Element.prototype.querySelectorAll;
            const get = Map.prototype.get, put = Map.prototype.set, stringify = JSON.stringify;
            const indexOf = Array.prototype.indexOf;
            let count, modeWords;
            Array.prototype.indexOf = function (word, ...args) {
              if (typeof word === 'string' && word.startsWith('density=') && this[0]?.startsWith?.('density=')) {
                modeWords = this;
                if (count) count.pinLookups++;
              }
              return indexOf.call(this, word, ...args);
            };
            Object.defineProperty(Element.prototype, 'children', { ...children, get() {
              if (count && retained.contains(this)) count.scans++;
              return children.get.call(this);
            } });
            Element.prototype.getAttribute = function (key) {
              if (count && retained.contains(this)) count.scans++;
              if (count && this !== root && key === 'data-exact-mode') count.pinPaints++;
              return readAttribute.call(this, key);
            };
            Element.prototype.querySelectorAll = function (selector) {
              if (count && retained.contains(this)) count.scans++;
              return query.call(this, selector);
            };
            Element.prototype.setAttribute = function (key, value) {
              if (count && key === 'data-exact-mode') count.writes.push(this === root ? 'root' : this.dataset.testid);
              else if (count && retained.contains(this)) count.other++;
              return set.call(this, key, value);
            };
            Map.prototype.get = function (key) {
              const entry = get.call(this, key);
              if (count && isRetained(entry?.value)) count.prepared++;
              if (count && isPin(key) && (Array.isArray(entry) || typeof entry === 'string')) count.pinLookups++;
              return entry;
            };
            Map.prototype.set = function (key, entry) {
              if (count && isRetained(entry?.value)) count.prepared++;
              if (count && isPin(key) && (Array.isArray(entry) || typeof entry === 'string')) count.pinWrites++;
              return put.call(this, key, entry);
            };
            JSON.stringify = function (value, replacer, space) {
              if (!count || Array.isArray(replacer)) return stringify(value, replacer, space);
              return stringify(value, function (key, item) {
                if (isRetained(item)) count.serialized++;
                return replacer ? replacer.call(this, key, item) : item;
              }, space);
            };
            function press(button, seed) {
              count = { writes: [], scans: 0, prepared: 0, serialized: 0, other: 0, pinLookups: 0, pinWrites: 0, pinPaints: 0 };
              const start = performance.now();
              if (seed === 'scan') button.addEventListener('click', () => retained.children.length, { once: true });
              if (seed === 'lookup') button.addEventListener('click', () => modeWords.indexOf(root.dataset.exactMode), { once: true });
              button.click();
              const reading = { ...count, ms: performance.now() - start };
              count = null;
              return reading;
            }
            const initial = read(), beforeLabel = pin?.getAttribute('aria-label');
            const runs = [flip, idle, flip, flip].map((button, i) => ({
              work: press(button, i === 3 ? 'scan' : null), rows: read(),
              label: pin?.getAttribute('aria-label'),
              fixedLabels: ['fixed-First', 'fixed-Second', 'watch-all'].map(id => lookup(id)?.getAttribute('aria-label') ?? null),
            }));
            const idleSeed = pins ? press(idle, 'lookup') : null;
            const fixed = fixedSeeds.map(id => {
              globalThis.seedFixedPin = id;
              const reading = press(idle);
              delete globalThis.seedFixedPin;
              return reading;
            });
            return { initial, beforeLabel, runs, idleSeed, fixed };
          }, { ids: Object.keys(expected[0]), development, size, pins,
            fixedSeeds: pins && placement === 'plain' ? ['fixed-Second', 'watch-all'] : [] });
          const checkWork = (reading, writes) => {
            const { ms, pinLookups, pinWrites, pinPaints, ...counts } = reading;
            expect({ ...counts, writes: counts.writes.sort() }).toEqual({
              writes: [...writes].sort(), scans: 0, prepared: 0, serialized: 0, other: 0,
            });
            // Each following pin has one map read and one paint comparison; a
            // changed window also selects its tuple once, independent of retained rows.
            const pinsVisited = writes.length && pins ? 6 : 0;
            expect({ pinLookups, pinWrites, pinPaints }).toEqual({
              pinLookups: pinsVisited ? pinsVisited + 1 : 0, pinWrites: 0, pinPaints: pinsVisited,
            });
          };
          const writes = pins ? ['root', 'other'] : ['root'];
          const values = rows => Object.fromEntries(Object.entries(rows).map(([id, row]) => [id, {
            ...row, selection: development ? row.selection : null,
          }]));
          expect(results.initial).toEqual(values(expected[0]));
          console.log(name, fixture, development, JSON.stringify(results.runs.map(run => run.work)), 'one lookup seed', JSON.stringify(results.idleSeed));
          if (pins) {
            expect(results.beforeLabel).toBe('/*mode.accept*/');
            expect(results.runs[1].label).toBe('Changed label');
            expect(results.runs[0].fixedLabels).toEqual(['First', 'Second', 'Fourth']);
            expect(results.runs[1].fixedLabels).toEqual(['First', 'Changed second', 'Changed fourth']);
            for (const [i, reading] of results.fixed.entries()) {
              expect(reading).toMatchObject({ writes: [], pinWrites: 1, pinPaints: 1 });
              expect(() => checkWork(reading, [])).toThrow('pinLookups');
              console.log(name, fixture, development, 'fixed label seed', ['fixed-Second', 'watch-all'][i], JSON.stringify(reading));
            }
          }
          for (const [i, run] of results.runs.entries()) {
            if (i === 3) {
              expect(run.work.scans).toBe(1);
              expect(() => checkWork(run.work, writes)).toThrow();
            } else checkWork(run.work, i === 1 ? [] : writes);
            expect(run.rows).toEqual(values(expected[i === 2 ? 2 : 1]));
          }
          if (pins) {
            expect(results.idleSeed).toMatchObject({ pinLookups: 1, pinWrites: 0, pinPaints: 0 });
            expect(() => checkWork(results.idleSeed, [])).toThrow('pinLookups');
          }
          expect(await page.getByTestId('retained-0').textContent()).toBe('if(old.get(node.dataset.k)===0)old.set(node.dataset.k,node);else node.remove();');
          expect(errors).toEqual([]);
        } catch (error) {
          failures.push([fixture, development, error.stack].join(' '));
        } finally {
          await page.close();
        }
      }
      expect(failures).toEqual([]);
    });
  }, 120000);

  test('late branches, keyed rows and routes inherit the committed window mode', async () => {
    await publish('window_lifecycle_publications');
    const { server } = fixtures();
    await inBrowsers(async (browser, name) => {
      for (const dev of [false, true]) for (const route of [false, true]) {
        const publication = (route ? 'window-route-' : 'window-late-') + dev;
        const page = await browser.newPage({ extraHTTPHeaders: { 'x-mode-fixture': publication } });
        try {
          const errors = [];
          page.on('pageerror', error => errors.push(error.message));
          await page.goto(server.url.href, { timeout: 6000 });
          const result = await page.evaluate(route => {
            const root = document.body, attr = 'data-exact-mode';
            const node = id => root.querySelector('[data-testid="' + id + '"]');
            const ids = route ? ['late-route'] : ['late-branch', 'late-row'];
            const read = () => ids.map(id => getComputedStyle(node(id)).rowGap);
            if (ids.some(node)) throw Error('fixture mounted before the window changed');
            node('change').click();
            const records = new MutationObserver(() => {});
            records.observe(root, { attributes: true, attributeFilter: [attr], subtree: true });
            node(route ? 'next' : 'mount').click();
            const values = read(), writes = records.takeRecords().length;
            records.disconnect();
            const tuple = root.getAttribute(attr);
            root.removeAttribute(attr);
            return { tuple, values, writes, seed: read() };
          }, route);
          const want = Array(route ? 1 : 2).fill('8px');
          expect(result).toMatchObject({ tuple: 'density=roomy', values: want, writes: 0 });
          expect(result.seed).toEqual(want.map(() => 'normal'));
          expect(errors).toEqual([]);
          expect(() => expect(result.seed).toEqual(want)).toThrow();
          console.log(name, dev, route ? 'late route' : 'late branch and row', JSON.stringify(result));
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('two setters and a setter with a pin flip each publish one final tuple', async () => {
    await publish('window_batch_publications');
    const { server } = fixtures();
    await inBrowsers(async (browser, name) => {
      for (const dev of [false, true]) {
        const page = await browser.newPage();
        try {
          await page.goto(new URL('window-batch-' + dev + '/', server.url).href);
          const result = await page.evaluate(() => {
            const root = document.body, attr = 'data-exact-mode';
            const node = id => root.querySelector('[data-testid="' + id + '"]');
            const pins = [node('boundary'), node('child')];
            const records = new MutationObserver(() => {});
            records.observe(root, { attributes: true, attributeFilter: [attr], subtree: true });
            const press = id => {
              node(id).click();
              return {
                tuples: [root, ...pins].map(node => node.getAttribute(attr)),
                gaps: [node('reader'), ...pins].map(node => getComputedStyle(node).rowGap),
                writes: records.takeRecords().map(record => record.target === root ? 'root' : record.target.dataset.testid).sort(),
              };
            };
            const normal = ['twice', 'both', 'unchanged'].map(press);
            const set = root.setAttribute;
            root.setAttribute = function (name, value) {
              if (name === attr) set.call(this, name, value);
              set.call(this, name, value);
            };
            const seed = press('twice');
            delete root.setAttribute;
            records.disconnect();
            return { normal, seed };
          });
          const want = [
            { tuples: ['density=roomy tone=strong', 'density=compact tone=strong', 'density=compact tone=strong'], gaps: ['8px', '4px', '4px'], writes: ['boundary', 'child', 'root'] },
            { tuples: ['density=compact tone=strong', 'density=roomy tone=strong', 'density=compact tone=strong'], gaps: ['4px', '8px', '4px'], writes: ['boundary', 'root'] },
            { tuples: ['density=compact tone=strong', 'density=roomy tone=strong', 'density=compact tone=strong'], gaps: ['4px', '8px', '4px'], writes: [] },
          ];
          expect(result.normal).toEqual(want);
          const final = { tuples: ['density=roomy tone=strong', 'density=roomy tone=strong', 'density=compact tone=strong'], gaps: ['8px', '8px', '4px'], writes: ['root'] };
          expect(result.seed).toEqual({ ...final, writes: ['root', 'root'] });
          expect(() => expect(result.seed).toEqual(final)).toThrow();
          console.log(name, dev, 'coalesced window writes', JSON.stringify(result));
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('window refusal restores state and detached boundaries retire with their mount', async () => {
    await publish('window_refusal_publications');
    const { directory, server } = fixtures();
    const invalid = await Bun.file(join(directory, 'window-invalid-expected.json')).json();
    await inBrowsers(async (browser, name) => {
      const failures = [];
      for (const dev of [false, true]) {
        const page = await browser.newPage();
        try {
          const warnings = [];
          page.on('console', message => {
            if (message.type() === 'warning' && message.text().includes('setMode')) warnings.push(message.text());
          });
          await page.goto(new URL('window-refusal-' + dev + '/', server.url).href);
          const result = await page.evaluate(dev => {
            const root = document.body, attr = 'data-exact-mode';
            const node = id => root.querySelector('[data-testid="' + id + '"]');
            const retired = node('removable'), retiredWrites = new MutationObserver(() => {});
            retiredWrites.observe(retired, { attributes: true, attributeFilter: [attr] });
            const records = new MutationObserver(() => {});
            records.observe(root, { attributes: true, attributeFilter: [attr], subtree: true });
            const read = () => ({
              tuple: root.getAttribute(attr),
              gap: getComputedStyle(node('reader')).rowGap,
              count: node('count').textContent,
            });
            const press = id => {
              node(id).click();
              return { ...read(), writes: records.takeRecords().length,
                verdict: dev ? root.sessionHost.frame().verdict : null };
            };
            const accepted = press('accept');
            const badAxis = press('bad-axis');
            press('accept');
            const badValue = press('bad-value');
            press('accept');
            const badFirst = press('bad-first');
            press('accept');
            const refused = press('refuse');
            retiredWrites.takeRecords();
            press('remove');
            const reset = press('reset'), retiredCount = retiredWrites.takeRecords().length;
            root.setAttribute(attr, 'density=roomy tone=soft');
            return { accepted, badAxis, badValue, badFirst, refused, reset, retiredCount, seed: read() };
          }, dev);
          const roomy = { tuple: 'density=roomy tone=soft', gap: '8px', count: '0' };
          const compact = invalid[2];
          console.log(name, dev, 'invalid setter parity', JSON.stringify({ engine: invalid, web: [result.badAxis, result.badValue, result.badFirst], warnings }));
          expect(result.accepted).toEqual({ ...roomy, writes: 2, verdict: dev ? 'Accepted' : null });
          expect([result.badAxis, result.badValue, result.badFirst]).toEqual(invalid.map(want => ({ ...want, writes: 2, verdict: dev ? 'Accepted' : null })));
          expect(warnings).toEqual(dev ? [
            expect.stringContaining('unknown compact'), expect.stringContaining('density unknown'), expect.stringContaining('unknown roomy')
          ] : []);
          expect(result.refused).toEqual({ ...roomy, count: compact.count, writes: 0, verdict: dev ? 'CommitRefused' : null });
          expect(result.reset).toEqual({ ...compact, writes: 1, verdict: dev ? 'Accepted' : null });
          expect(result.retiredCount).toBe(0);
          expect(result.seed).toEqual({ ...roomy, count: compact.count });
          expect(() => expect(result.seed).toEqual(compact)).toThrow();
          console.log(name, dev, 'refusal and retirement', JSON.stringify(result));
          await page.evaluate(() => {
            const root = document.body, button = id => root.querySelector('[data-testid="' + id + '"]');
            button('accept').click();
            addEventListener('unload', () => {});
            addEventListener('pagehide', event => {
              const before = root.getAttribute('data-exact-mode');
              button('reset').click();
              const after = root.getAttribute('data-exact-mode');
              sessionStorage.setItem('aborted-window', JSON.stringify({
                before, after, persisted: event.persisted, verdict: root.sessionHost?.frame().verdict ?? null,
              }));
            }, { once: true });
          });
          await page.goto(new URL('window-refusal-' + dev + '/', server.url).href, { timeout: 6000 });
          const aborted = await page.evaluate(() => JSON.parse(sessionStorage.getItem('aborted-window')));
          expect(aborted).toEqual({
            before: roomy.tuple, after: roomy.tuple, persisted: false, verdict: dev ? 'OwnerGone' : null,
          });
          console.log(name, dev, 'window page retirement', JSON.stringify(aborted));


          const fragments = await Promise.all(['window-a', 'window-b'].map(id =>
            Bun.file(join(directory, 'window-fragment-' + id + '-' + dev, 'index.html')).text()));
          await page.setContent('<main id="window-a"></main><main id="window-b"></main>');
          const mounts = await page.evaluate(fragments => {
            const roots = ['window-a', 'window-b'].map(id => document.getElementById(id));
            const mount = (root, fragment) => {
              const template = document.createElement('template');
              template.innerHTML = fragment;
              for (const source of template.content.querySelectorAll('script')) {
                const script = document.createElement('script');
                script.textContent = source.textContent;
                source.replaceWith(script);
              }
              root.replaceChildren(template.content);
            };
            const node = (root, id) => root.querySelector('[data-testid="' + id + '"]');
            const read = () => roots.map(root => [
              root.getAttribute('data-exact-mode'), getComputedStyle(node(root, 'reader')).rowGap,
            ]);
            roots.forEach((root, i) => mount(root, fragments[i]));
            const cold = read();
            const stale = node(roots[0], 'reset');
            node(roots[0], 'accept').click();
            const live = read();
            roots[0].replaceChildren();
            stale.click();
            mount(roots[0], fragments[0]);
            const remounted = read();
            node(roots[1], 'accept').click();
            node(roots[0], 'reset').click();
            const crossed = read();
            const prior = roots[1].getAttribute('data-exact-mode');
            roots[1].setAttribute('data-exact-mode', roots[0].getAttribute('data-exact-mode'));
            const seed = read();
            roots[1].setAttribute('data-exact-mode', prior);
            return { cold, live, remounted, crossed, seed };
          }, fragments);
          const start = [compact.tuple, compact.gap], changed = [roomy.tuple, roomy.gap];
          expect(mounts.cold).toEqual([start, start]);
          expect(mounts.live).toEqual([changed, start]);
          expect(mounts.remounted).toEqual(mounts.live);
          expect(mounts.crossed).toEqual([start, changed]);
          expect(mounts.seed).toEqual([start, start]);
          expect(() => expect(mounts.seed).toEqual(mounts.crossed)).toThrow();
          console.log(name, dev, 'mount isolation', JSON.stringify(mounts));
        } catch (error) {
          failures.push(String(error.stack));
        } finally {
          await page.close();
        }
      }
      expect(failures).toEqual([]);
    });
  }, 120000);

  test('cold window defaults paint like the engine and agree with the activated page', async () => {
    await publish('window_cold_publications');
    const { server } = fixtures();
    await inBrowsers(async (browser, name) => {
      for (const dev of [false, true]) {
        const cold = await browser.newPage({ javaScriptEnabled: false });
        const live = await browser.newPage();
        try {
          const url = (initial, setter) => new URL('window-cold-' + initial + '-' + setter + '-' + dev + '/', server.url).href;
          const read = page => page.evaluate(() => ({
            tuple: document.body.getAttribute('data-exact-mode'),
            gap: getComputedStyle(document.querySelector('[data-testid="reader"]')).rowGap,
          }));
          for (const [initial, gap] of [['compact', '4px'], ['roomy', '8px']]) {
            await cold.goto(url(initial, false));
            expect((await read(cold)).gap).toBe(gap);
            await cold.goto(url(initial, true));
            await live.goto(url(initial, true));
            const expected = { tuple: 'density=' + initial, gap };
            expect(await read(cold)).toEqual(expected);
            expect(await read(live)).toEqual(expected);
          }
          const rebuilt = await read(cold);
          await live.goto(url('compact', true));
          const writes = await live.evaluate(() => {
            const observer = new MutationObserver(() => {});
            observer.observe(document.body, { attributes: true, attributeFilter: ['data-exact-mode'] });
            const button = document.querySelector('[data-testid=flip]');
            dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
            return [button, button].map(node => { node.click(); return observer.takeRecords().length; });
          });
          expect(writes).toEqual([1, 0]);
          expect(await read(live)).toEqual(rebuilt);
          await cold.route('**/', async route => {
            const response = await route.fetch(), body = await response.text();
            const expected = ' data-exact-mode="density=roomy"';
            if (body.split(expected).length !== 2) throw Error('one cold mount attribute expected');
            await route.fulfill({ response, body: body.replace(expected, '') });
          });
          await cold.goto(url('roomy', true));
          const seed = await read(cold);
          expect(seed.tuple).toBeNull();
          expect(() => expect(seed).toEqual(rebuilt)).toThrow();
          console.log(name, dev, 'cold window', JSON.stringify(rebuilt));
        } finally {
          await cold.close();
          await live.close();
        }
      }
    });
  }, 120000);

  test.todo('a label-only edit does zero tuple lookups on a rebuilt expression pin table');
  test.todo('a typed session/web preference input sets the preferred window axis from prefers-color-scheme at boot and on a change');
}

export function windowRepairTests(publish, inBrowsers, fixtures) {
  for (const scenario of ['dialog', 'nested', 'scheme', 'retirement', 'caret']) {
    const awaitingCaret = scenario === 'caret';
    test('window repair: ' + scenario + (awaitingCaret ? ' (awaited by the inherited-colour lane)' : ''), async () => {
      await publish('window_repair_publications');
      const { directory, server } = fixtures();
      const expected = await Bun.file(join(directory, 'window-repair-' + scenario + '.json')).json();
      await inBrowsers(async (browser, name) => {
        const failures = [];
        for (const dev of [false, true]) {
          const fixture = 'window-repair-' + scenario + '-' + dev;
          const page = await browser.newPage({ extraHTTPHeaders: { 'x-mode-fixture': fixture } });
          try {
            const errors = [];
            page.on('pageerror', error => errors.push(error.message));
            await page.goto(server.url.href);
            const result = await page.evaluate(scenario => {
              const root = document.body, node = id => root.querySelector('[data-testid="' + id + '"]');
              const read = () => {
                const style = getComputedStyle(node('reader'));
                const color = scenario === 'caret' ? style.caretColor : style.color;
                return {
                  tuple: root.dataset.exactMode,
                  value: ['caret', 'scheme'].includes(scenario) ? '#' + color.match(/\d+/g)?.slice(0, 3).map(n => Number(n).toString(16).padStart(2, '0')).join('') : style.rowGap,
                  verdict: root.sessionHost?.frame().verdict ?? null,
                };
              };
              const details = {};
              if (scenario === 'retirement') {
                addEventListener('unload', () => {});
                addEventListener('pagehide', event => {
                  node('flip').click();
                  sessionStorage.setItem('retired-literal', JSON.stringify({ ...read(), persisted: event.persisted }));
                }, { once: true });
                return null;
              }
              if (scenario === 'dialog') {
                node('popover').click();
                details.popover = node('dialog').matches(':popover-open');
                details.pinBefore = node('pin').dataset.exactMode;
                details.revision = root.sessionHost?.frame().at.applied ?? null;
                details.writes = new MutationObserver(() => {});
                details.writes.observe(root, { attributes: true, attributeFilter: ['data-exact-mode'], subtree: true });
                try { node('dialog').showModal(); } catch(error) { details.nativeRefusal = error.name; }
              }
              if (scenario === 'nested') {
                const field = node('field');
                details.blurs = 0;
                field.addEventListener('blur', () => {
                  details.blurs++;
                  details.innerVerdict = root.sessionHost?.frame().verdict ?? null;
                });
                field.focus();
                details.focused = document.activeElement === field;
              }
              if (scenario === 'caret') details.absent = !node('reader');
              node('flip').click();
              if (scenario === 'caret') {
                details.parent = getComputedStyle(node('parent')).caretColor;
                node('mount').click();
              }
              if (scenario === 'dialog') {
                details.pinAfter = node('pin').dataset.exactMode;
                details.pinGap = getComputedStyle(node('pin')).rowGap;
                details.revisionDelta = root.sessionHost ? root.sessionHost.frame().at.applied - details.revision : null;
                const writes = details.writes;
                details.writes = writes.takeRecords().length;
                writes.disconnect();
              }
              if (scenario === 'nested') details.path = location.pathname;
              if (scenario === 'scheme') {
                const reader = node('reader'), owner = reader.parentElement.parentElement;
                details.wrapper = !reader.parentElement.style.color && !!owner.style.color;
                details.resolved = read().value;
                reader.style.removeProperty('color');
                details.seed = read().value;
              }
              return { ...read(), ...details, ...(scenario === 'scheme' ? { value: details.resolved } : {}) };
            }, scenario);
            let actual = result;
            if (scenario === 'retirement') {
              await page.goto(new URL('/away', server.url).href);
              actual = await page.evaluate(() => JSON.parse(sessionStorage.getItem('retired-literal')));
            }
            console.log(name, dev, scenario, 'engine', expected, 'web', JSON.stringify(actual), 'errors', errors);
            expect(errors).toEqual([]);
            if (scenario === 'dialog') expect(actual).toMatchObject({
              popover: true, nativeRefusal: 'InvalidStateError', pinBefore: 'density=compact tone=strong',
              pinAfter: 'density=compact tone=strong', pinGap: expected, revisionDelta: dev ? 0 : null,
              writes: 4, tuple: 'density=compact tone=soft', verdict: dev ? 'CommitRefused' : null,
            });
            if (scenario === 'nested') expect(actual).toMatchObject({ focused: true, blurs: 1, path: '/detail', tuple: 'density=roomy', innerVerdict: dev ? 'CommitRefused' : null, verdict: dev ? 'Accepted' : null });
            if (scenario === 'retirement') expect(actual).toMatchObject({ persisted: false, tuple: 'density=compact', verdict: dev ? 'OwnerGone' : null });
            if (awaitingCaret) {
              expect(expected).toBe('#112233');
              expect(actual).toMatchObject({ absent: true, tuple: 'density=roomy', parent: 'rgb(170, 187, 204)', value: '#aabbcc' });
              expect(() => expect(actual.value).toBe(expected)).toThrow();
            } else expect(actual.value).toBe(expected);
            if (scenario === 'scheme') {
              expect(actual.wrapper).toBe(true);
              expect(actual.seed).toBe('#aaaaaa');
              expect(() => expect(actual.seed).toBe(expected)).toThrow();
            }
          } catch (error) {
            failures.push(String(error.stack));
          } finally {
            await page.close();
          }
        }
        expect(failures).toEqual([]);
      });
    }, 120000);
  }

  test('window publication writes back when clock or delivery release refuses', async () => {
    await publish('window_effect_publications');
    const { server } = fixtures();
    await inBrowsers(async (browser, engine) => {
      const failures = [];
      for (const effect of ['clock', 'delivery']) for (const dev of [false, true]) for (const seeded of [false, true]) {
        const page = await browser.newPage(), errors = [];
        try {
          page.on('pageerror', error => errors.push(error.message));
          let requests = 0;
          if (effect === 'delivery') await page.route('https://mode.example/read', route => {
            requests++;
            return route.fulfill({ json: { title: 'Delivered' }, headers: { 'access-control-allow-origin': '*' } });
          });
          if (seeded) await page.addInitScript(effect => {
            window.modeFaults = 0;
            const refuse = () => { window.modeFaults++; throw Error('release seed: ' + effect); };
            if (effect === 'clock') window.exactClock = { now: () => performance.now(), set: refuse, clear() {} };
            else window.fetch = refuse;
          }, effect);
          await page.goto(new URL('window-effect-' + effect + '-' + dev + '/', server.url).href);
          const result = await page.evaluate(() => {
            const root = document.body;
            const changes = new MutationObserver(() => {});
            changes.observe(root, { attributes: true, attributeFilter: ['data-exact-mode'] });
            const before = root.sessionHost?.frame().at.applied;
            root.querySelector('[data-testid=flip]').click();
            const frame = root.sessionHost?.frame();
            const writes = changes.takeRecords().length;
            changes.disconnect();
            return {
              tuple: root.dataset.exactMode, writes, faults: window.modeFaults ?? 0,
              gap: getComputedStyle(root.querySelector('[data-testid=reader]')).rowGap,
              verdict: frame?.verdict ?? null, revision: frame ? frame.at.applied - before : null,
            };
          });
          console.log(engine, effect, dev, seeded, JSON.stringify(result));
          expect(result).toEqual(seeded
            ? { tuple: 'density=compact', writes: 2, faults: 1, gap: '4px', verdict: dev ? 'CommitRefused' : null, revision: dev ? 0 : null }
            : { tuple: 'density=roomy', writes: 1, faults: 0, gap: '8px', verdict: dev ? 'Accepted' : null, revision: dev ? 1 : null });
          if (!seeded) {
            await page.waitForFunction(want => document.querySelector('[data-testid=effect]').textContent === want,
              effect === 'clock' ? '1' : 'Delivered', { timeout: 4000 });
          }
          expect(requests).toBe(effect === 'delivery' && !seeded ? 1 : 0);
          expect(errors).toEqual([]);
        } catch (error) {
          failures.push([effect, dev, seeded, error.stack].join(' '));
        } finally {
          await page.close();
        }
      }
      expect(failures).toEqual([]);
    });
  }, 120000);
}

export function windowOrderTests(publish, inBrowsers, fixtures) {
  for (const scenario of ['focus-paint', 'registry', 'focusout', 'nested-axes', 'authored-focus', 'literal-listener']) {
    test('window order: ' + scenario, async () => {
      const literal = scenario === 'literal-listener';
      await publish(literal ? 'window_cold_publications' : 'window_order_publications');
      const { server } = fixtures();
      await inBrowsers(async (browser, name) => {
        const failures = [];
        for (const dev of [false, true]) {
          const page = await browser.newPage();
          try {
            const errors = [];
            page.on('pageerror', error => errors.push(error.message));
            const fixture = literal ? 'window-cold-compact-true' :
              'window-order-' + (['focus-paint', 'nested-axes'].includes(scenario) ? 'modal' :
                scenario === 'authored-focus' ? 'modal-authored' : scenario);
            if (scenario === 'registry') {
              await page.route('**/', async route => {
                const response = await route.fetch();
                const html = await response.text(), anchor = 'const modePins=new Map();';
                expect(html.split(anchor)).toHaveLength(2);
                await route.fulfill({ response, body: html.replace(anchor, anchor + 'globalThis.checkedPins=modePins;') });
              });
            }
            await page.goto(new URL(fixture + '-' + dev + '/', server.url).href);
            const result = await page.evaluate(scenario => {
              const root = document.body, node = id => root.querySelector('[data-testid="' + id + '"]');
              const tuple = () => root.dataset.exactMode;
              const gap = () => getComputedStyle(node('reader')).rowGap;
              if (['focus-paint', 'nested-axes', 'authored-focus'].includes(scenario)) {
                let during, focused = false;
                node('focus').addEventListener('focus', () => {
                  focused = true;
                  during = gap();
                  if (scenario === 'nested-axes') node('tone').click();
                });
                node('flip').click();
                return { focused, during, tuple: tuple(), gap: gap(), count: node('count').textContent };
              }
              if (scenario === 'focusout') {
                let events = 0;
                node('field').addEventListener('focusout', () => events++);
                node('field').focus();
                node('flip').click();
                return { events, removed: !node('field'), tuple: tuple(), gap: gap() };
              }
              if (scenario === 'registry') {
                const registry = globalThis.checkedPins;
                if (!(registry instanceof Map)) throw Error('pin registry was not captured');
                const read = () => ({
                  attached: Array.from(registry.keys(), pin => root.contains(pin)),
                  mounted: Array.from(root.querySelectorAll('[data-testid=pin]'), pin => ({
                    painted: pin.dataset.exactMode ?? null, registered: registry.has(pin),
                  })),
                });
                const initial = read(), dialog = node('dialog');
                dialog.showPopover();
                node('flip').click();
                const refused = read();
                dialog.hidePopover();
                node('flip').click();
                return { initial, refused, accepted: read(), tuple: tuple() };
              }
              let clicks = 0;
              node('flip').onclick = () => clicks++;
              node('flip').click();
              return { clicks, tuple: tuple(), gap: gap() };
            }, scenario);
            console.log(name, dev ? 'development' : 'release', scenario, JSON.stringify(result), 'errors', errors);
            expect(errors).toEqual([]);
            if (scenario === 'focus-paint') expect(result).toEqual({
              focused: true, during: '8px', tuple: 'density=roomy tone=soft', gap: '8px', count: '0',
            });
            if (['nested-axes', 'authored-focus'].includes(scenario)) expect(result).toEqual({
              focused: true, during: '8px', tuple: 'density=roomy tone=strong', gap: '8px', count: '1',
            });
            if (scenario === 'focusout') {
              expect(result).toMatchObject({ removed: true, tuple: 'density=roomy', gap: '8px' });
            }
            if (scenario === 'registry') {
              const initial = { attached: [true], mounted: [{ painted: 'density=compact tone=strong', registered: true }] };
              expect(result).toEqual({ initial, refused: initial,
                accepted: { attached: [], mounted: [] }, tuple: 'density=roomy tone=soft' });
            }
            if (literal) expect(result).toEqual({ clicks: 1, tuple: 'density=roomy', gap: '8px' });
          } catch (error) {
            failures.push(String(error.stack));
          } finally {
            await page.close();
          }
        }
        expect(failures).toEqual([]);
      });
    }, 120000);
  }
}

function seededPublication(page, anchor, replacement) {
  return page.route('**/', async route => {
    const response = await route.fetch();
    const html = await response.text();
    expect(html.split(anchor)).toHaveLength(2);
    await route.fulfill({ response, body: html.replace(anchor, replacement) });
  });
}

export function windowWriteBackTests(publish, inBrowsers, fixtures) {
  test('an invalid first setter keeps the state write and the following setter', async () => {
    await publish('window_refusal_publications');
    const { directory, server } = fixtures();
    const engine = (await Bun.file(join(directory, 'window-invalid-expected.json')).json())[2];
    const singlePress = { ...engine, count: '1' };
    await inBrowsers(async (browser, name) => {
      for (const dev of [false, true]) for (const seed of [false, true]) {
        const page = await browser.newPage();
        try {
          const anchor = 'setMode(mode,s2,"roomy");';
          if (seed) await seededPublication(page, anchor, anchor + 'return;');
          await page.goto(new URL('window-refusal-' + dev + '/', server.url).href);
          const settled = await page.evaluate(() => {
            const node = id => document.querySelector('[data-testid="' + id + '"]');
            node('accept').click();
            node('bad-first').click();
            return { count: node('count').textContent, gap: getComputedStyle(node('reader')).rowGap, tuple: document.body.dataset.exactMode };
          });
          console.log(name, dev, 'invalid first', seed, JSON.stringify(settled));
          if (seed) {
            expect(settled).toEqual({ count: '0', gap: '8px', tuple: 'density=roomy tone=soft' });
            expect(() => expect(settled).toEqual(singlePress)).toThrow();
          } else expect(settled).toEqual(singlePress);
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('a persisted hide keeps one press listener and a later retirement disables it', async () => {
    await publish('window_cold_publications');
    await inBrowsers(async (browser, name) => {
      for (const dev of [false, true]) for (const seed of dev ? [false] : [false, true]) {
        const page = await browser.newPage();
        try {
          const anchor = 'addEventListener("pagehide",e=>m||=!e.persisted)';
          if (seed) await seededPublication(page, anchor, 'addEventListener("pagehide",e=>m||=!e.persisted,{once:true})');
          await page.addInitScript(() => {
            const add = EventTarget.prototype.addEventListener;
            window.pressAttachments = 0;
            EventTarget.prototype.addEventListener = function (kind, handler, options) {
              if (kind === 'click' && this instanceof HTMLButtonElement && this.dataset.testid === 'flip') window.pressAttachments++;
              return add.call(this, kind, handler, options);
            };
          });
          const url = new URL('window-cold-compact-true-' + dev + '/', fixtures().server.url).href;
          const restore = () => page.evaluate(() => {
            dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
            dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
          });
          await page.goto(url);
          await restore();
          await page.evaluate(() => {
            const root = document.body;
            window.modeWrites = 0;
            new MutationObserver(records => window.modeWrites += records.length)
              .observe(root, { attributes: true, attributeFilter: ['data-exact-mode'] });
          });
          await page.getByTestId('flip').press('Enter');
          const live = await page.evaluate(() => [document.body.dataset.exactMode, window.modeWrites, window.pressAttachments]);
          expect(live).toEqual(['density=roomy', 1, 1]);
          await page.goto(url);
          await restore();
          const retired = await page.evaluate(() => {
            const button = document.querySelector('[data-testid=flip]');
            dispatchEvent(new PageTransitionEvent('pagehide', { persisted: false }));
            button.click();
            return [document.body.dataset.exactMode, window.pressAttachments];
          });
          console.log(name, dev, 'persisted then retired', seed, JSON.stringify({ live, retired }));
          if (seed) {
            expect(retired).toEqual(['density=roomy', 1]);
            expect(() => expect(retired).toEqual(['density=compact', 1])).toThrow();
          } else expect(retired).toEqual(['density=compact', 1]);
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('a late refusal restores a one-axis pin before the next frame', async () => {
    await publish('window_order_publications');
    await inBrowsers(async (browser, engine) => {
      const failures = [];
      for (const dev of [false, true]) for (const seed of [false, true]) {
        const page = await browser.newPage();
        try {
          if (seed) await seededPublication(page, 'if(!nodes)return;', "if(!nodes||word==='density=compact')return;");
          await page.goto(new URL('window-order-one-axis-' + dev + '/', fixtures().server.url).href);
          const result = await page.evaluate(async () => {
            const root = document.body, node = id => root.querySelector('[data-testid="' + id + '"]');
            const pin = node('pin'), attr = 'data-exact-mode';
            const errors = [];
            addEventListener('error', event => errors.push(event.message));
            const observe = new MutationObserver(() => {});
            observe.observe(root, { subtree: true, attributes: true, attributeFilter: [attr], attributeOldValue: true });
            const read = () => [root.dataset.exactMode, pin.dataset.exactMode, getComputedStyle(pin).rowGap];
            const frame = () => root.sessionHost?.frame();
            const revision = frame()?.at.applied ?? null;
            const press = id => {
              node(id).click();
              return {
                state: read(),
                before: observe.takeRecords().map(record => [record.target === root ? 'root' : 'pin', record.oldValue]),
                verdict: frame()?.verdict ?? null,
                advance: frame() ? frame().at.applied - revision : null,
              };
            };
            const initial = read(), early = press('early');
            node('dialog').showPopover();
            const painted = new Promise(resolve => requestAnimationFrame(() => resolve(read())));
            const late = press('flip'), frameAfterRefusal = await painted;
            node('dialog').hidePopover();
            const accepted = press('flip');
            return { initial, early, late, frameAfterRefusal, accepted, errors };
          });
          const compact = ['density=compact', 'density=compact', '4px'];
          const roomy = ['density=roomy', 'density=roomy', '8px'];
          const before = [compact[0], roomy[0]];
          const writes = word => [['root', word], ['pin', word]];
          const refused = { state: compact, verdict: dev ? 'CommitRefused' : null, advance: dev ? 0 : null };
          const assertLate = () => expect(result.late).toEqual({ ...refused, before: before.flatMap(writes) });
          console.log(engine, dev, 'one-axis refusal', seed, JSON.stringify(result));
          expect(result.errors).toEqual([]);
          expect(result.initial).toEqual(compact);
          expect(result.early).toEqual({ ...refused, before: [] });
          if (seed) {
            expect(result.late.state).toEqual([compact[0], roomy[1], '8px']);
            expect(assertLate).toThrow();
          } else {
            assertLate();
            expect(result.frameAfterRefusal).toEqual(compact);
            expect(result.accepted).toEqual({ state: roomy, before: writes(compact[0]), verdict: dev ? 'Accepted' : null, advance: dev ? 1 : null });
          }
        } catch (error) {
          failures.push([dev, seed, error.stack].join(' '));
        } finally {
          await page.close();
        }
      }
      expect(failures).toEqual([]);
    });
  }, 120000);

  test('a local one-axis setter restores a changed pin when the root writer throws', async () => {
    await publish('window_order_publications');
    await inBrowsers(async (browser, engine) => {
      for (const dev of [false, true]) {
        const page = await browser.newPage();
        try {
          await page.goto(new URL('window-order-local-pin-' + dev + '/', fixtures().server.url).href);
          const reading = await page.evaluate(() => {
            const root = document.body, pin = document.querySelector('[data-testid=pin]');
            const button = document.querySelector('[data-testid=flip]');
            const read = () => [root.dataset.exactMode, pin.dataset.exactMode];
            const initial = read(), set = root.setAttribute;
            let faults = 0;
            root.setAttribute = function (name, value) {
              set.call(this, name, value);
              if (name === 'data-exact-mode' && faults++ === 0) throw Error('refused after the root write');
            };
            button.click();
            const refused = read();
            button.click();
            return { initial, refused, accepted: read(), faults };
          });
          console.log(engine, dev, 'local root refusal', JSON.stringify(reading));
          expect(reading).toEqual({ initial: Array(2).fill('density=compact'), refused: Array(2).fill('density=compact'),
            accepted: Array(2).fill('density=roomy'), faults: 3 });
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('a throw part-way through window publication writes back the boundaries that changed', async () => {
    await publish('window_batch_publications');
    await inBrowsers(async (browser, engine) => {
      for (const dev of [false, true]) {
        const page = await browser.newPage();
        try {
          await page.goto(new URL('window-batch-' + dev + '/', fixtures().server.url).href);
          const result = await page.evaluate(() => {
            const root = document.body, node = id => root.querySelector('[data-testid="' + id + '"]');
            const nodes = [root, node('boundary'), node('child')], attr = 'data-exact-mode';
            const read = () => nodes.map(node => node.dataset.exactMode);
            const painted = read(), revision = root.sessionHost?.frame().at.applied;
            let during, faults = 0;
            const original = nodes[2].setAttribute;
            nodes[2].setAttribute = function (name, value) {
              if (name === attr && !faults++) {
                during = read();
                throw Error('window pin paint refused');
              }
              original.call(this, name, value);
            };
            const observer = new MutationObserver(() => {});
            observer.observe(root, { attributes: true, subtree: true, attributeFilter: [attr] });
            const writes = () => observer.takeRecords().map(record => nodes.indexOf(record.target));
            node('twice').click();
            const frame = root.sessionHost?.frame();
            const refused = { tuple: read(), writes: writes(), advance: frame ? frame.at.applied - revision : null, verdict: frame?.verdict ?? null };
            node('twice').click();
            const accepted = { tuple: read(), writes: writes() };
            return { painted, during, faults, refused, accepted };
          });
          const initial = Array(3).fill('density=compact tone=soft');
          const accepted = ['density=roomy tone=strong', 'density=compact tone=strong', 'density=compact tone=strong'];
          console.log(engine, dev, 'partial publication', JSON.stringify(result));
          expect(result.painted).toEqual(initial);
          expect(result.during).toEqual([accepted[0], accepted[1], initial[2]]);
          expect(result.refused).toEqual({ tuple: initial, writes: [0, 1, 0, 1], advance: dev ? 0 : null, verdict: dev ? 'CommitRefused' : null });
          expect(result.accepted).toEqual({ tuple: accepted, writes: [0, 1, 2] });
        } finally {
          await page.close();
        }
      }
    });
  }, 120000);

  test('two levels of focus turns preserve accepted axes and slot writes through an outer refusal', async () => {
    await publish('window_order_publications');
    await inBrowsers(async (browser, engine) => {
      const failures = [];
      for (const dev of [false, true]) for (const seed of [false, true]) {
        const page = await browser.newPage();
        try {
          if (seed) await seededPublication(page, "modeTurn=mode.parent;if(mode.undo!==undefined", "modeTurn=undefined;if(mode.undo!==undefined");
          await page.goto(new URL('window-order-depth-' + dev + '/', fixtures().server.url).href);
          const result = await page.evaluate(() => {
            const root = document.body, node = id => root.querySelector('[data-testid="' + id + '"]');
            const frame = () => root.sessionHost?.frame();
            const revision = frame()?.at.applied ?? null;
            const trace = [];
            node('focus').addEventListener('focus', () => {
              trace.push(root.dataset.exactMode);
              node('middle').click();
            });
            node('middle-focus').addEventListener('focus', () => {
              trace.push(root.dataset.exactMode);
              node('refuse').click();
              trace.push(root.dataset.exactMode);
              node('sibling').click();
              trace.push(root.dataset.exactMode);
            });
            node('fail').showPopover();
            node('flip').click();
            const read = () => ({
              tuple: root.dataset.exactMode, count: node('count').textContent,
              outside: node('outside').textContent,
              verdict: frame()?.verdict ?? null, advance: frame() ? frame().at.applied - revision : null,
            });
            const settled = read();
            node('sibling').click();
            return { trace, settled, retry: read() };
          });
          const tuple = 'density=compact tone=strong emphasis=high';
          const assertSettled = () => expect(result.settled).toEqual({
            tuple, count: '2', outside: '0', verdict: dev ? 'CommitRefused' : null, advance: dev ? 2 : null,
          });
          console.log(engine, dev, 'nested refusal', seed, JSON.stringify(result));
          if (seed) {
            expect(result.settled.tuple).toBe('density=compact tone=strong emphasis=low');
            expect(assertSettled).toThrow();
          } else {
            expect(result.trace).toEqual([
              'density=roomy tone=soft emphasis=low', 'density=roomy tone=strong emphasis=low',
              'density=roomy tone=strong emphasis=low', 'density=roomy tone=strong emphasis=high',
            ]);
            assertSettled();
            expect(result.retry).toEqual({ tuple, count: '3', outside: '0', verdict: dev ? 'Accepted' : null, advance: dev ? 3 : null });
          }
        } catch (error) {
          failures.push([dev, seed, error.stack].join(' '));
        } finally {
          await page.close();
        }
      }
      expect(failures).toEqual([]);
    });
  }, 120000);
}
