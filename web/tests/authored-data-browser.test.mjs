import { afterAll, afterEach, beforeAll, expect, test } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { cdpBrowser } from '../../tools/browser/launch.mjs';
import { fixtureReady } from './support/browser.mjs';

let root, browser, server;
const resourceReplies = new Map();
const routeServers = [];
const openTabs = new Set();
const modes = [false, true];
const sizes = [8, 64];

beforeAll(async () => {
  root = await mkdtemp(join(tmpdir(), 'authored-data-'));
  server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request) {
      const url = new URL(request.url);
      const fixture = url.pathname.slice(1);
      if (fixture === 'departed') return new Response('<p>Departed</p>', { headers: {'content-type': 'text/html'} });
      const reply = fixture.match(/^reply\/([a-f0-9-]+)\/(answer|pause|resume)$/);
      if (reply) {
        const [, requestId, name] = reply;
        const answer = resourceReplies.get(requestId)?.[name].shift();
        expect(answer, 'a request has a declared reply').toBeDefined();
        return Response.json(await answer.promise);
      }
      if (!/^((false|true)-(8|64)-(0|1)-false|(resource|property|refused-recovery)-(false|true)|cache-(false|true)-(1|2)|(snapshot-constant|snapshot-constant-seeded|input|plain-input|aggregate|aggregate-single|aggregate-many|projected-record|projected-record-cold|window-input|plain-window-input)-(false|true))$/.test(fixture)) {
        return new Response('', { status: 404 });
      }
      let html = await Bun.file(join(root, fixture, 'site/index.html')).text();
      const resourceCase = url.searchParams.get('resource');
      if (resourceCase) {
        const mode = fixture.endsWith('-true');
        for (const name of ['answer', 'pause', 'resume']) {
          html = replaceOnce(html, server.url.origin + '/' + name + '/' + mode,
            server.url.origin + '/reply/' + resourceCase + '/' + name);
        }
      }
      const seed = url.searchParams.get('seed');
      if (['measure aggregate', 'rescan aggregate', 'reread surrogate'].includes(seed)) {
        html = countDatasetSize(html, seed, url.searchParams.get('limit'));
      } else if (seed === 'omit JSON framing') {
        html = replaceOnce(html, 'bytes+=comma+keyBytes+5+text.length;', 'bytes+=keyBytes+text.length;');
      } else if (seed === 'accept refused recovery') {
        html = replaceOnce(html, "}return verdict=result;",
          "}return verdict=result==='CommitRefused'?'Accepted':result;");
      } else if (seed === 'skip aggregate limit') {
        const check = "if(bytes>$dataLimit)throw Error('Authored data attributes exceed the aggregate byte limit');";
        expect(html.split(check)).toHaveLength(2);
        html = html.replace(check, '');
      } else if (seed === 'keep refused resource') {
        const restore = 'resources.forEach((r,i)=>Object.assign(r,rows[i]));';
        expect(html.split(restore)).toHaveLength(2);
        html = html.replace(restore, '');
      } else if (seed) {
        const guard = 'node.getAttribute(name)!==String(value)';
        const check = seed === 'skip change'
          ? "!(name==='data-row-tone'&&value==='changed')&&"
          : "name==='data-row-stable'||";
        expect(html.split(guard)).toHaveLength(2);
        html = html.replace(guard, check + guard);
      }
      return new Response(html, {
        headers: { 'content-type': 'text/html; charset=utf-8' },
      });
    },
  });
  const cargo = Bun.spawn(['cargo', 'test', '-q', '-p', 'exact-static-web', '--test',
    'authored_data', 'publish_browser_fixtures', '--', '--ignored'], {
    env: { ...process.env, CARGO_INCREMENTAL: '0', EXACT_AUTHORED_DATA_OUT: root,
      EXACT_AUTHORED_DATA_ORIGIN: server.url.origin },
    stdout: 'inherit', stderr: 'inherit',
  });
  expect(await cargo.exited).toBe(0);
  browser = await cdpBrowser({ needs: ['perf'], args: ['--disable-back-forward-cache'] });
}, 120000);

afterAll(async () => {
  await browser?.close();
  server?.stop();
  if (root) await rm(root, { recursive: true, force: true });
});

afterEach(async () => {
  await Promise.all([...openTabs].map(close => close()));
  for (const routes of routeServers.splice(0)) routes.stop();
});

async function tab() {
  const { targetId, sessionId } = await browser.page('about:blank');
  const send = (method, params = {}) => browser.cdp.send(method, params, sessionId);
  const evaluate = async (expression) => {
    const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  const close = async () => {
    if (openTabs.delete(close)) await browser.cdp.send('Target.closeTarget', {targetId});
  };
  openTabs.add(close);
  return { send, evaluate, close };
}

function replaceOnce(text, before, after) {
  expect(text.split(before)).toHaveLength(2);
  return text.replace(before, after);
}

function countDatasetSize(html, seed, limit) {
  const prefix = [
    'globalThis.dataSize={fields:0,nul:0,units:0};',
    "function dataNul(text){const at=text.indexOf('\\0');dataSize.nul+=at<0?text.length:at+1;return at>=0;}",
    'function dataUnit(text,i){if(i<text.length)dataSize.units++;return text.charCodeAt(i);}',
  ].join('');
  html = replaceOnce(html, "v.includes('\\0')", 'dataNul(v)');
  html = replaceOnce(html, 'const pairs=Object.entries(attrs);',
    'const pairs=Object.entries(attrs);dataSize.fields=pairs.length;');
  if (seed === 'reread surrogate') {
    html = replaceOnce(html, 'if(low>=0xdc00&&low<0xe000)i++;',
      'if(low>=0xdc00&&text.charCodeAt(i+1)<0xe000)i++;');
  }
  const reads = /text\.charCodeAt\((i(?:\+1)?)\)/g;
  expect([...html.matchAll(reads)].length).toBeGreaterThanOrEqual(2);
  html = html.replace(reads, 'dataUnit(text,$1)');
  html = replaceOnce(html, 'function $dataValue(', prefix + 'function $dataValue(');
  if (limit !== null) {
    expect(/^\d+$/.test(limit)).toBe(true);
    const [declaration] = html.match(/const \$dataLimit=\d+;/g);
    html = replaceOnce(html, declaration, 'const $dataLimit=' + limit + ';');
  }
  return seed === 'rescan aggregate' ? replaceOnce(html, 'if(bytes+extra<=$dataLimit)return attrs;',
    'if(bytes+extra<=$dataLimit){for(const [,text] of pairs)if(text!==null)for(let i=0;i<text.length;i++)dataUnit(text,i);return attrs;}') : html;
}

async function dataPage(fixture, development, selector, seed = '', limit) {
  const page = await tab();
  await page.send('Page.enable');
  const url = new URL(`/${fixture}-${development}`, server.url);
  if (seed) url.searchParams.set('seed', seed);
  if (limit !== undefined) url.searchParams.set('limit', limit);
  await page.send('Page.navigate', {url:url.href});
  await fixtureReady(page, fixture, `document.readyState==='complete' && !!document.querySelector(${JSON.stringify(selector)})`);
  return page;
}

async function open(development, size, phase, seed = '', cold = false, routed = false, readAll = true) {
  const { send, evaluate } = await tab();
  if (cold) await send('Emulation.setScriptExecutionDisabled', { value: true });
  const fixture = `${development}-${size}-${phase}-${routed}`;
  let url = new URL(`/${fixture}?seed=${encodeURIComponent(seed)}`, server.url);
  if (routed) {
    const routes = Bun.serve({
      hostname: '127.0.0.1', port: 0,
      fetch(request) {
        const path = new URL(request.url).pathname;
        const file = { '/': 'index.html', '/away': 'away/index.html', '/routes.json': 'routes.json' }[path];
        if (!file) return new Response('', { status: 404 });
        return new Response(Bun.file(join(root, fixture, 'site', file)));
      },
    });
    routeServers.push(routes);
    url = routes.url;
  }
  await send('Page.navigate', { url: url.href });
  await fixtureReady({ evaluate }, 'authored attributes', cold
    ? 'document.readyState === "complete"'
    : '!!document.querySelector(\'[data-testid="quiet"]\')?.onclick');
  if (!cold) {
    // Keep mutations across browser microtask checkpoints.
    const { data: words } = await Bun.file(join(root, fixture, 'app/app.json')).json();
    const names = readAll ? words.map(word => 'data-' + word) : ['data-row-tone', 'data-toggle'];
    await evaluate(`{
      const writes = [];
      const observer = new MutationObserver(rows => writes.push(...rows));
      observer.observe(document.querySelector('main'), {
        subtree:true, attributes:true, attributeFilter:${JSON.stringify(names)}
      });
      window.readDataWrites = () => writes.splice(0).concat(observer.takeRecords()).map(r => [r.target.dataset.testid, r.attributeName]);
    }`);
  }
  return { send, evaluate };
}

function reading(evaluate, words) {
  return evaluate(`(() => {
    const pane = document.querySelector('[data-testid="pane"]');
    return {
      tag: pane.localName, title: pane.title, child: pane.textContent,
      data: Object.fromEntries(${JSON.stringify(words)}.map(word => [word, pane.getAttribute('data-' + word)])),
      rows: Array.from(document.querySelectorAll('[data-row-tone]'), row => row.dataset.rowTone),
    };
  })()`);
}

async function resourcePage(development, pending, seed = '', fixture = 'resource') {
  const requestId = crypto.randomUUID();
  resourceReplies.set(requestId, pending);
  const page = await tab();
  const url = new URL('/' + fixture + '-' + development, server.url);
  url.searchParams.set('seed', seed);
  url.searchParams.set('resource', requestId);
  await page.send('Page.navigate', {url:url.href});
  const { evaluate } = page;
  const settled = (field, count) => fixtureReady(page, 'resource ' + field,
    `[...document.querySelectorAll('*')].some(node => node.exact?.${field}.length >= ${count})`);
  await settled('work', 3);
  return {
    ink: () => evaluate("getComputedStyle(document.querySelector('[data-testid=pane]')).getPropertyValue('--ink')"),
    delivered: count => settled('deliveries', count),
    verdict: () => evaluate("[...document.querySelectorAll('*')].find(node=>node.exact?.deliveries).exact.deliveries.at(-1).verdict"),
    pending: () => evaluate('document.querySelector(\'[data-testid="pending"]\').textContent'),
    reading: () => evaluate(`(() => {
      const node = id => document.querySelector('[data-testid="'+id+'"]');
      return [node('status').textContent, node('state').textContent, node('pane').getAttribute('data-tone')];
    })()`),
    paused: () => evaluate(`document.querySelector('[data-testid="pause"]').textContent`),
  };
}

async function turn(evaluate, id) {
  return evaluate(`(() => {
    const start = performance.now();
    document.querySelector('[data-testid="${id}"]').click();
    return { ms: performance.now() - start, writes: readDataWrites(),
      visible: document.querySelector('[data-testid="visible"]').textContent };
  })()`);
}

async function laws(development, size, seed = '', routed = false, readAll = true) {
  const expected = phase => Bun.file(join(root, `${development}-${size}-${phase}-${routed}`, 'app/expected-data.json')).json();
  const initial = await expected(0);
  const words = Object.keys(initial);
  const read = evaluate => reading(evaluate, words);
  const coldBefore = await read((await open(development, size, 0, '', true, routed)).evaluate);
  const coldAfter = await read((await open(development, size, 1, '', true, routed)).evaluate);
  const { evaluate } = await open(development, size, 0, seed, false, routed, readAll);
  expect(await read(evaluate)).toEqual(coldBefore);
  expect(coldBefore).toEqual({
    tag: 'section', title: 'Authored title', child: 'Literal data- and hatch= stay text.',
    data: initial,
    rows: Array.from({ length: size }, () => 'same'),
  });
  expect(coldAfter.data).toEqual(await expected(1));
  const refused = await turn(evaluate, 'refuse');
  expect(refused).toMatchObject({ writes: [], visible: '1' });
  expect(await read(evaluate)).toEqual(coldBefore);
  const quiet = await turn(evaluate, 'quiet');
  const changed = await turn(evaluate, 'change');
  const actual = await read(evaluate);
  const same = await turn(evaluate, 'change');
  if (!seed) console.info('DATA_WRITES', JSON.stringify({ development, size, routed, quiet, changed, same, refused }));
  const failures = [];
  // A retained attribute contributes one write exactly when its presented value changes.
  if (quiet.visible !== '2' || quiet.writes.length) failures.push('unchanged turn writes data');
  if (actual.rows[0] !== 'changed' || actual.data.toggle !== null) failures.push('changed value did not reach the DOM');
  if (changed.writes.length !== 2 || same.writes.length) failures.push('data writes differ from changed values');
  if (JSON.stringify(actual) !== JSON.stringify(coldAfter)) failures.push('live differs from cold');
  return failures;
}

for (const development of modes) {
  test(`an oversize dataset refuses before state or DOM writes (development=${development})`, async () => {
    const read = (page, char, size) => page.evaluate(`(() => {
      const input = document.querySelector('[data-testid="field"]');
      const pane = document.querySelector('[data-testid="pane"]');
      const observer = new MutationObserver(() => {});
      observer.observe(pane, {attributes:true, attributeFilter:['data-first', 'data-second']});
      input.value=${JSON.stringify(char)}.repeat(${size});
      const inputLength = input.value.length;
      const start=performance.now();
      input.dispatchEvent(new InputEvent('input', {bubbles:true}));
      return {ms:performance.now()-start, values:[inputLength, pane.textContent.length,
        pane.dataset.first.length, pane.dataset.second.length, observer.takeRecords().length]};
    })()`);
    const small = 4096;
    const large = 34 * 1024 * 1024;
    for (const fixture of ['aggregate']) {
      const page = await dataPage(fixture, development, '[data-testid="pane"]');
      const readings = [];
      readings.push(await read(page, 'x', small));
      expect(readings.at(-1).values).toEqual([small, small, small, small, 2]);
      readings.push(await read(page, 'x', large));
      expect(readings.at(-1).values, 'the combined dataset exceeds the runner limit')
        .toEqual([large, small, small, small, 0]);
      readings.push(await read(page, 'é', large / 2));
      expect(readings.at(-1).values, 'the aggregate limit counts UTF-8 bytes')
        .toEqual([large / 2, small, small, small, 0]);
      console.info('DATA_SIZE', JSON.stringify({development, fixture, readings}));
    }
    const seeded = await dataPage('aggregate', development, '[data-testid="pane"]', 'skip aggregate limit');
    expect((await read(seeded, 'x', large)).values).toEqual([large, large, large, large, 2]);
  }, 30000);

  test(`dataset JSON matches the runner at the byte boundary (development=${development})`, async () => {
    const budgets = await Bun.file(join(root, 'dataset-budgets.json')).json();
    const read = async (fixture, delta, seed = '') => {
      const page = await dataPage(fixture, development, '[data-testid="pane"]', seed);
      try {
        const byteLength = budgets.limit - budgets[fixture] + delta;
        return await page.evaluate(`(() => {
          const input = document.querySelector('[data-testid="field"]');
          const pane = document.querySelector('[data-testid="pane"]');
          const ascii = ${byteLength} % 4;
          input.value = '😀'.repeat((${byteLength} - ascii) / 4) + 'x'.repeat(ascii);
          const expected = input.value.length;
          const observer = new MutationObserver(() => {});
          observer.observe(pane, {attributes:true, attributeFilter:['data-value']});
          const start = performance.now();
          input.dispatchEvent(new InputEvent('input', {bubbles:true}));
          return {ms:performance.now()-start, actual:pane.dataset.value.length,
            expected, text:pane.textContent, writes:observer.takeRecords().length};
        })()`);
      } finally {
        await page.close();
      }
    };
    const accepted = reading => reading.actual === reading.expected &&
      reading.text === 'edited' && reading.writes === 1;
    for (const fixture of ['aggregate-single', 'aggregate-many']) {
      const readings = [];
      for (const delta of [-1, 0, 1]) {
        const reading = await read(fixture, delta);
        if (delta <= 0) expect(accepted(reading)).toBe(true);
        else expect(reading).toMatchObject({actual:5, text:'initial', writes:0});
        readings.push({delta, ...reading});
      }
      console.info('DATA_JSON_BOUNDARY', JSON.stringify({development, fixture, readings}));
    }
    expect(accepted(await read('aggregate-many', 1, 'omit JSON framing'))).toBe(true);
  }, 60000);

  if (development) {
    test('dataset preparation bounds all string reads', async () => {
      const read = async (seed, char, length, limit) => {
        const page = await dataPage('aggregate', true, '[data-testid="pane"]', seed, limit);
        try {
          return await page.evaluate(`(() => {
            const field=document.querySelector('[data-testid="field"]');
            field.value=${JSON.stringify(char)}.repeat(${length});
            Object.assign(globalThis.dataSize,{fields:0,nul:0,units:0});
            const start=performance.now();
            field.dispatchEvent(new InputEvent('input', {bubbles:true}));
            return {...globalThis.dataSize, ms:performance.now()-start};
          })()`);
        } finally {
          await page.close();
        }
      };
      const bound = ({fields, nul, units}, maxNul, maxUnits) =>
        fields === 2 && nul <= maxNul && units <= maxUnits;
      for (const length of [4096, 32768]) {
        const good = await read('measure aggregate', 'x', length);
        const seeded = await read('rescan aggregate', 'x', length);
        const limit = 8 * length + 40;
        const exact = await read('measure aggregate', '😀', length, limit);
        const reread = await read('reread surrogate', '😀', length, limit);
        console.info('DATA_SIZE_WORK', JSON.stringify({length, good, seeded, exact, reread}));
        expect(good).toMatchObject({fields:2, nul:2 * length, units:0});
        expect(bound(seeded, 2 * length, 0)).toBe(false);
        expect(seeded.units).toBe(2 * length);
        expect(exact, 'one read for each measured UTF-16 unit').toMatchObject({
          fields:2, nul:4 * length, units:4 * length,
        });
        expect(bound(reread, 4 * length, 4 * length)).toBe(false);
        expect(reread).toMatchObject({fields:2, nul:4 * length, units:6 * length});
      }
    }, 30000);
  }

  test(`a constructed record publishes and updates its selected field (development=${development})`, async () => {
    const read = page => page.evaluate('document.querySelector(\'[data-testid="pane"]\').dataset.name');
    const page = await dataPage('projected-record', development, '[data-testid="pane"]');
    expect(await read(page)).toBe('displayed');
    await page.evaluate('document.querySelector(\'[data-testid="change"]\').click()');
    const cold = await dataPage('projected-record-cold', development, '[data-testid="pane"]');
    expect(await read(cold)).toBe('updated');
    expect(await read(page)).toBe(await read(cold));
  });

  test(`a constant snapshot attribute preserves the runner's two writes (development=${development})`, async () => {
    const press = async fixture => {
      const page = await dataPage(fixture, development, '[data-testid="pane"]');
      return page.evaluate(`(() => {
        const pane = document.querySelector('[data-testid="pane"]');
        const read = () => [pane.textContent, pane.dataset.fixed];
        const before = read();
        document.querySelector('[data-testid="change"]').click();
        const first = read();
        document.querySelector('[data-testid="change"]').click();
        return [before, first, read()];
      })()`);
    };
    const expected = await Bun.file(join(root, 'snapshot-presses.json')).json();
    expect(await press('snapshot-constant')).toEqual(expected);
    expect(await press('snapshot-constant-seeded')).toEqual([['a','baked'], ['!','baked'], ['!','baked']]);
  });

  test(`live data preserves the default text input value (development=${development})`, async () => {
    for (const fixture of ['plain-input', 'input']) {
      const page = await dataPage(fixture, development, '[data-testid="field"]');
      const actual = await page.evaluate(`(() => {
        const input = document.querySelector('[data-testid="field"]');
        input.value='edited';
        input.dispatchEvent(new InputEvent('input', {bubbles:true}));
        const beforeReset = [input.value, document.querySelector('[data-testid="visible"]').textContent];
        input.form.reset();
        return [beforeReset, input.value, input.defaultValue, input.closest('[data-count]')?.dataset.count ?? null];
      })()`);
      expect(actual, fixture + ' reset takes the published default').toEqual([
        ['edited', '1'], 'initial', 'initial', fixture === 'input' ? '1' : null,
      ]);
    }
  });

  test(`live data preserves a windowed input's default value (development=${development})`, async () => {
    for (const fixture of ['plain-window-input', 'window-input']) {
      const page = await dataPage(fixture, development, '[data-testid="field-1"]');
      const actual = await page.evaluate(`(() => {
        const field = () => document.querySelector('[data-testid="field-1"]');
        const edited = field();
        edited.value='draft in browser';
        edited.dispatchEvent(new InputEvent('input', {bubbles:true}));
        document.querySelector('[data-testid="change"]').click();
        const input = field();
        const form = document.createElement('form');
        form.id='reset-draft';
        document.body.append(form);
        input.setAttribute('form', form.id);
        const before=[input.value, input.defaultValue];
        if(input.form!==form)throw Error('reset form must own the windowed input');
        form.reset();
        return [before, input.value, input.closest('main').dataset.count ?? null];
      })()`);
      expect(actual, fixture + ' reset takes the published default').toEqual([
        ['after', 'initial'], 'initial', fixture === 'window-input' ? '1' : null,
      ]);
    }
  });

  test(`a bound length and data attribute update once in the same turn (development=${development})`, async () => {
    for (const size of sizes) {
      for (const routed of [false, true]) {
        const { evaluate } = await open(development, size, 0, '', false, routed);
        const after = await evaluate(`(() => {
          const pane = document.querySelector('[data-testid="pane"]');
          const read = () => [pane.style.width, pane.getAttribute('data-toggle')];
          const before = read();
          const observer = new MutationObserver(() => {});
          observer.observe(pane, {attributes:true, attributeFilter:['style', 'data-toggle']});
          document.querySelector('[data-testid="change"]').click();
          return [before, read(), observer.takeRecords().map(r => r.attributeName).sort()];
        })()`);
        expect(after).toEqual([['80px', 'on'], ['120px', null], ['data-toggle', 'style']]);
      }
    }
  });

  test(`published data attributes settle and write only changed values (development=${development})`, async () => {
    for (const size of sizes) {
      for (const routed of [false, true]) expect(await laws(development, size, '', routed)).toEqual([]);
    }
  }, 45000);

  test(`data write laws reject missed changes and redundant writes (development=${development})`, async () => {
    for (const size of sizes) {
      const missed = await laws(development, size, 'skip change');
      expect(missed).toContain('changed value did not reach the DOM');
      const redundant = await laws(development, size, 'rewrite quiet');
      expect(redundant).toContain('data writes differ from changed values');
      expect(await laws(development, size, 'rewrite quiet', false, false)).toEqual([]);
      console.info('DATA_SEED_REFUSED', JSON.stringify({ development, size, missed, redundant }));
    }
  }, 45000);

  test(`a retired document aborts a late turn (development=${development})`, async () => {
    const { send, evaluate } = await open(development, 8, 0);
    await evaluate(`addEventListener('pagehide', event => {
      document.querySelector('[data-testid="change"]').click();
      const reading = {
        persisted: event.persisted,
        option: document.querySelector('[data-testid="pane"]').dataset.toggle,
        changed: document.querySelector('[data-testid="first"]').dataset.rowTone,
        writes: readDataWrites(),
      };
      sessionStorage.setItem('data-abort', JSON.stringify(reading));
    }, { once:true })`);
    await send('Page.navigate', { url: new URL('/departed', server.url).href });
    await fixtureReady({ evaluate }, 'retired data publication', 'location.pathname === "/departed"');
    expect(await evaluate('JSON.parse(sessionStorage.getItem("data-abort"))')).toEqual({
      persisted: false, option: 'on', changed: 'same', writes: [],
    });
  });

  test(`cached data follows a press and matches cold publication (development=${development})`, async () => {
    const read = page => page.evaluate(`(() => {
      const pane=document.querySelector('[data-testid="pane"]');
      return [pane.textContent, pane.dataset.tone];
    })()`);
    async function load(count, cold) {
      const page = await tab();
      if (cold) await page.send('Emulation.setScriptExecutionDisabled', { value: true });
      await page.send('Page.navigate', {url:new URL(`/cache-${development}-${count}`, server.url).href});
      await fixtureReady(page, 'count document',
        'document.readyState === "complete" && !!document.querySelector(\'[data-testid="pane"]\')');
      return page;
    }
    const live = await load(1, false);
    expect(await read(live)).toEqual(await read(await load(1, true)));
    const coldAfter = await read(await load(2, true));
    expect(coldAfter).toEqual(['2', '2']);
    await live.evaluate(`document.querySelector('[data-testid="change"]').click()`);
    expect(await read(live)).toEqual(coldAfter);
  });

  test(`an invalid custom property leaves the resource available (development=${development})`, async () => {
    const [answer, pause, resume] = Array.from({ length: 3 }, () => Promise.withResolvers());
    const page = await resourcePage(development, { answer: [answer], pause: [pause], resume: [resume] }, '', 'property');
    answer.resolve('red\0blue');
    await page.delivered(1);
    expect(await page.reading()).toEqual(['ready', 'present', null]);
    expect(await page.ink()).toBe('');
  });

  test(`a refused resource value stays out and a fresh reply sets the attribute (development=${development})`, async () => {
    const [refused, accepted, pause, resume] = Array.from({ length: 4 }, () => Promise.withResolvers());
    const page = await resourcePage(development, { answer: [refused, accepted], pause: [pause], resume: [resume] });
    const { delivered, reading } = page;
    expect(await reading()).toEqual(['ready', 'empty', null]);
    refused.resolve('rejected\0value');
    await delivered(1);
    const observed = await reading();
    if (JSON.stringify(observed) !== JSON.stringify(['refused', 'empty', null])) {
      throw Error(`refused reply left state and data at ${JSON.stringify(observed)}`);
    }
    expect(await page.verdict()).toBe('CommitRefused');
    pause.resolve(true);
    await delivered(2);
    expect(await page.paused()).toBe('paused');
    resume.resolve(true);
    accepted.resolve('warmer');
    await delivered(4);
    expect(await reading()).toEqual(['ready', 'present', 'warmer']);
    expect(await page.ink()).toBe('warmer');
  });

  test(`a refused resource recovery records the refusal (development=${development})`, async () => {
    const check = async (seed = '') => {
      const [answer, pause, resume] = Array.from({ length: 3 }, () => Promise.withResolvers());
      const page = await resourcePage(development, {
        answer: [answer], pause: [pause], resume: [resume],
      }, seed, 'refused-recovery');
      const before = [await page.reading(), await page.pending()];
      expect(before).toEqual([['ready', 'empty', null], 'true']);
      answer.resolve('rejected\0value');
      await page.delivered(1);
      expect([await page.reading(), await page.pending()]).toEqual(before);
      return page.verdict();
    };
    expect(await check()).toBe('CommitRefused');
    if (!development) expect(await check('accept refused recovery')).toBe('Accepted');
  });

  test(`an aborted resource reply leaves data and value unchanged (development=${development})`, async () => {
    const [aborted, accepted, pause, resume] = Array.from({ length: 4 }, () => Promise.withResolvers());
    const page = await resourcePage(development, { answer: [aborted, accepted], pause: [pause], resume: [resume] });
    pause.resolve(true);
    await page.delivered(2);
    expect(await page.paused()).toBe('paused');
    aborted.resolve('late');
    expect(await page.reading()).toEqual(['ready', 'empty', null]);
    resume.resolve(true);
    accepted.resolve('fresh');
    await page.delivered(4);
    expect(await page.reading()).toEqual(['ready', 'present', 'fresh']);
  });
}

test('the resource check detects a refused value kept by the release turn', async () => {
  const [answer, pause, resume] = Array.from({ length: 3 }, () => Promise.withResolvers());
  const page = await resourcePage(false, { answer: [answer], pause: [pause], resume: [resume] }, 'keep refused resource');
  answer.resolve('rejected\0value');
  await page.delivered(1);
  expect(await page.reading()).toEqual(['ready', 'empty', null]);
  pause.resolve(true);
  resume.resolve(true);
});

for (const development of modes) test(`custom properties reach a linked stylesheet, development=${development}`, async () => {
  const site = join(root, `slider-${development}`, 'site');
  const html = await Bun.file(join(site, 'index.html')).text();
  const server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    fetch(request) {
      const {pathname, search} = new URL(request.url);
      if (pathname !== '/') return new Response(Bun.file(join(site, pathname)));
      const document = search ? html.replace('--slider-progress:42%', '--slider-progress:42%;--ink:red;position:fixed') : html;
      return new Response(document, {headers: {'content-type': 'text/html'}});
    },
  });
  routeServers.push(server);
  const open = async (cold, seed = '') => {
    const page = await tab();
    if (cold) await page.send('Emulation.setScriptExecutionDisabled', {value: true});
    await page.send('Page.navigate', {url: server.url.href + seed});
    await fixtureReady(page, 'slider', "document.readyState==='complete' && !!document.querySelector('[data-testid=slider]')");
    return page.evaluate;
  };
  const read = evaluate => evaluate(`(() => {
    const el = document.querySelector('[data-testid=slider]'), style = getComputedStyle(el);
    return [style.getPropertyValue('--slider-progress'), el.firstElementChild.offsetWidth,
      style.getPropertyValue('--ink'), el.style.position, style.getPropertyValue('--ratio'), el.dataset.tone];
  })()`);
  const start = ['42%', 84, '', '', '1.25', '42'];
  expect(await read(await open(true))).toEqual(start);
  expect((await read(await open(true, '?unchecked')))[3]).toBe('fixed');
  const evaluate = await open(false);
  expect(await read(evaluate)).toEqual(start);
  await evaluate(`{
    const style = document.querySelector('[data-testid=slider]').style;
    style.setProperty('--external','keep');
    style.setProperty('--ratio','2');
  }`);
  await evaluate("document.querySelector('button').click()");
  expect(await read(evaluate)).toEqual(['75%', 180, 'blue', '', '2', '75']);
  await evaluate("document.querySelectorAll('button')[1].click()");
  expect(await read(evaluate)).toEqual(['', 20, '', '', '2', '0']);
  expect(await evaluate("document.querySelector('[data-testid=slider]').style.getPropertyValue('--external')")).toBe('keep');
  if (development) {
    await evaluate("document.querySelector('button').click()");
    expect(await evaluate(`(() => {
      const node = document.querySelector('[data-testid=slider]');
      document.body.sessionHost.setTokens({[node.dataset.site]:'height:16px;'}, document.body.exactInspector?.sites ?? []);
      return [node.offsetHeight, getComputedStyle(node).getPropertyValue('--slider-progress')];
    })()`)).toEqual([16, '75%']);
  }
});

async function propertyPage(name, selector, {path = '/', cold = false, init} = {}) {
  const site = join(root, name, 'site');
  const headers = name.startsWith('surface') ? {
    'Content-Security-Policy': (await Bun.file(join(site, 'sdui-csp.json')).json()).policies['index.html'],
  } : {};
  const shell = name === 'shell' && (await Bun.file(join(site, 'routes.json')).json())
    .find(row => row.pattern === '/items/:id').document;
  const server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    fetch(request) {
      const {pathname} = new URL(request.url);
      const file = pathname === path ? shell || 'index.html' : pathname === '/order' ? 'order/index.html' : pathname;
      return new Response(Bun.file(join(site, file)), {headers: pathname === path ? headers : {}});
    },
  });
  routeServers.push(server);
  const page = await tab();
  if (init) {
    await page.send('Page.enable');
    await page.send('Page.addScriptToEvaluateOnNewDocument', {source: init});
  }
  if (cold) await page.send('Emulation.setScriptExecutionDisabled', {value: true});
  await page.send('Page.navigate', {url: new URL(path, server.url).href});
  await fixtureReady(page, name, `document.readyState==='complete' && !!document.querySelector('${selector}')`);
  return page;
}

test('a custom property alone selects the host inset', async () => {
  const {evaluate} = await propertyPage('inset', '[data-testid=pane]', {cold: true});
  const read = selector => `getComputedStyle(document.querySelector('${selector}')).getPropertyValue('--window-top').trim()`;
  expect(await evaluate(read('[data-testid=pane]'))).toBe('0px');
  for (const fixture of ['fixed-edge', 'live-inset', 'named-edge']) {
    const live = await propertyPage(fixture, 'button');
    expect(await live.evaluate(read('button'))).toBe('23px');
    await live.evaluate("document.querySelector('button').click()");
    expect(await live.evaluate(read('button'))).toBe('0px');
  }
});

async function checkGradient({evaluate}) {
  expect(await evaluate(`(() => {
    const input = document.querySelector('input');
    // Resolve the native track's background on the input with the same variables.
    const track = [...document.styleSheets].flatMap(sheet => [...sheet.cssRules])
      .flatMap(rule => [...rule.cssRules ?? []]).find(rule => rule.selectorText?.includes('::-webkit-slider-runnable-track'));
    input.style.background = track.style.background;
    const style = getComputedStyle(input);
    return [style.getPropertyValue('--progress'), style.backgroundImage.includes('linear-gradient')];
  })()`)).toEqual(['42', true]);
}

test('an authored progress value leaves the range gradient intact', async () => {
  await checkGradient(await propertyPage('range', 'input'));
});

for (const name of ['large', 'surface-repeated']) test(`${name} removes a conditional style on the first action`, async () => {
  const read = page => page.evaluate(`[...document.querySelectorAll('main>div')].flatMap(node=>{
    const style=getComputedStyle(node), n=style.getPropertyValue('--n');
    return n ? [[node.offsetWidth,style.opacity,n]] : [];
  })`);
  const initial = Array(50).fill([32, '0.5', '1']);
  expect(await read(await propertyPage(name, 'button', {cold: true}))).toEqual(initial);
  const page = await propertyPage(name, 'button');
  expect(await read(page)).toEqual(initial);
  await page.evaluate(`{
    document.querySelector('main>div').style.setProperty('--n','9');
    document.querySelector('button').click();
  }`);
  expect(await read(page)).toEqual([[32, '1', '9'], ...Array(49).fill([32, '1', '1'])]);
  if (name === 'surface-repeated') {
    expect(await page.evaluate("document.querySelector('main>div').className")).toBe('');
  }
});

test('the URL shell publishes its actual path parameter', async () => {
  const page = await propertyPage('shell', '[data-testid=pane]', {path: '/items/rose'});
  expect(await page.evaluate("getComputedStyle(document.querySelector('[data-testid=pane]')).getPropertyValue('--item')")).toBe('rose');
});

test('one custom property rule applies in HTML and on every live write', async () => {
  const expected = [...Array(11).fill(''), 'green', "'ok!;'", 'fn(!)', 'a\\!'];
  for (const cold of [true, false]) {
    const {evaluate} = await propertyPage('values', 'button', {cold});
    const read = () => evaluate(`[...document.querySelectorAll('main>div')].map(n=>
      n.style.position || n.style.getPropertyValue('--ink'))`);
    expect(await read()).toEqual(expected);
    if (cold) {
      // Inspect the source attribute too. CSSOM alone can hide a refused declaration.
      expect(await evaluate("[...document.querySelectorAll('main>div')].map(n=>n.getAttribute('style'))"))
        .toEqual(expected.map(value => value ? `--ink:${value};` : null));
      continue;
    }
    const toggle = () => evaluate("document.querySelector('button').click()");
    await toggle();
    expect(await read()).toEqual(expected.map(() => 'blue'));
    await toggle();
    expect(await read()).toEqual(expected);
  }
});

test('a viewport list adopts unchanged properties without a first write', async () => {
  const {evaluate} = await propertyPage('viewport', 'button', {init: `
    window.writes = 0;
    const set = CSSStyleDeclaration.prototype.setProperty;
    CSSStyleDeclaration.prototype.setProperty = function(name, ...args) {
      if (name === '--n') writes++;
      return set.call(this, name, ...args);
    };
  `});
  expect(await evaluate("[...document.querySelectorAll('div')].map(n => n.style.getPropertyValue('--n')).filter(Boolean)"))
    .toEqual(Array.from({length: 10}, (_, i) => String(i)));
  expect(await evaluate('writes')).toBe(0);
});

test('a sibling route keeps the range gradient and updates its own properties', async () => {
  const page = await propertyPage('split', 'input');
  await page.evaluate("window.start=document;document.querySelector('a').click()");
  await fixtureReady(page, 'order', "!!document.querySelector('[data-testid=pane] input')");
  await checkGradient(page);
  expect(await page.evaluate(`(() => {
    const pane=document.querySelector('[data-testid=pane]'), read=()=>getComputedStyle(pane).getPropertyValue('--qty');
    const initial=read();
    pane.querySelector('button').click();
    return [window.start===document,initial,read()];
  })()`)).toEqual([true, '1', '2']);
});

for (const name of ['surface', 'surface-dev']) test(`${name} preserves static and live styles with custom properties`, async () => {
  const {evaluate} = await propertyPage(name, 'button');
  const read = () => evaluate(`(() => {
    const pane = document.querySelector('[data-testid=pane]');
    return [pane.offsetWidth, pane.offsetHeight, getComputedStyle(pane).getPropertyValue('--ink')];
  })()`);
  const clip = () => evaluate("getComputedStyle(document.querySelector('[data-testid=clip]')).clipPath");
  const path = await clip();
  expect(path.length).toBeGreaterThan(256);
  expect(await read()).toEqual([100, 40, 'green']);
  const editing = name === 'surface-dev';
  if (editing) {
    await evaluate(`{
      const pane = document.querySelector('[data-testid=pane]');
      document.body.sessionHost.setTokens({[pane.dataset.site]:'height:60px;'}, document.body.exactInspector?.sites ?? []);
    }`);
    expect(await read()).toEqual([100, 60, 'green']);
  }
  await evaluate("document.querySelector('button').click()");
  expect(await read()).toEqual([200, editing ? 60 : 40, '']);
  expect(await clip()).toBe(path);
});

test('a remote surface keeps a long compiled style before the first custom property', async () => {
  const clip = "getComputedStyle(document.querySelector('[data-testid=plain]')).clipPath";
  const cold = await propertyPage('surface', 'button', {cold: true});
  const path = await cold.evaluate(clip);
  expect(path.length).toBeGreaterThan(256);
  const page = await propertyPage('surface', 'button');
  expect(await page.evaluate(clip)).toBe(path);
  await page.evaluate("document.querySelector('button').click()");
  expect(await page.evaluate(clip)).toBe(path);
});

for (const name of ['surface-dev', 'surface-none', 'surface-baked']) test(`${name} releases the initial conditional style`, async () => {
  const {evaluate} = await propertyPage(name, 'button');
  const opacity = "getComputedStyle(document.querySelector('[data-testid=plain]')).opacity";
  expect(await evaluate(opacity)).toBe('0.5');
  await evaluate("document.querySelector('button').click()");
  expect(await evaluate(opacity)).toBe('1');
  expect(await evaluate("document.querySelector('[data-testid=plain]').hasAttribute('data-exact-style')")).toBe(false);
});

for (const name of ['recycle', 'surface-recycle', 'surface-plain']) test(`${name} drops custom properties owned by the previous row`, async () => {
  const page = await propertyPage(name, '[data-testid=list]');
  // The list installs its first window in an animation frame. Only later scrolls reuse rows.
  await page.evaluate('new Promise(requestAnimationFrame)');
  await page.evaluate(`{
    const list=document.querySelector('[data-testid=list]');
    window.firstRows=new Set([...list.querySelectorAll('*')].filter(n=>n.style.getPropertyValue('--a')));
    list.scrollTop=4300;
  }`);
  await fixtureReady(page, 'recycled rows', "[...firstRows].some(n=>n.isConnected && Number(n.textContent.slice(5)) >= 60)");
  const next = name === 'surface-plain'
    ? "n.style.height==='32px' && getComputedStyle(n).clipPath.length>256"
    : "n.style.getPropertyValue('--b')===n.textContent.slice(5)";
  expect(await page.evaluate(`[...firstRows].filter(n=>n.isConnected).every(n=>
    !n.style.getPropertyValue('--a') && ${next})`)).toBe(true);
});

test('scoped style reads match CSS through slots, shadowed loop names and removal', async () => {
  const engine = await Bun.file(join(root, 'engine.json')).json();
  const {evaluate} = await propertyPage('scoped', '[data-testid=slot]');
  for (const active of [true, false]) {
    const {css, rows, counts} = await evaluate(`(() => {
      const work = document.body.turnWork;
      if (!${active}) {
        work.derives = {};
        document.querySelector('[data-testid=toggle]').click();
      }
      const root = document.createElement('div');
      root.style = 'position:absolute;top:0;left:0;--size:14px;--ink:#446688';
      const box = w => '<div style="width:'+w+';height:4px;background:var(--ink)"></div>';
      root.innerHTML = '<div style="${active ? '--size:22px' : ''}"><div style="--ink:#ff8800">' +
        box('var(--size)') + '</div>' + box('var(--size)').repeat(2) + '</div>' +
        [16,24].map(x => '<div style="--local:'+x+'">'+box('calc(var(--local) * 1px + 2px)')+'</div>').join('') +
        box('var(--local, 10px)') + box('${active ? "20px" : "var(--size)"}') + box('var(--size)');
      document.body.append(root);
      const read = els => [...els].map(el => {
        const {x,y,width,height} = el.getBoundingClientRect();
        return [x,y,width,height,...getComputedStyle(el).backgroundColor.match(/\\d+/g).map(Number)];
      });
      const css = read(root.querySelectorAll('div:empty'));
      root.remove();
      const rows = read(document.querySelectorAll('[data-testid]:not([data-testid=toggle])'));
      return {css, rows, counts:work.derives};
    })()`);
    expect(engine[active ? 0 : 1]).toEqual(css);
    expect(rows).toEqual(css);
    if (!active) expect(counts[0]).toBe(1);
  }
});

test('scoped reads of child state change per instance and leave displayed references alone', async () => {
  const {evaluate} = await propertyPage('scoped-child', '[data-testid=badge]');
  const widths = `[...document.querySelectorAll('[data-testid=row]')].map(n => n.getBoundingClientRect().width)`;
  expect(await evaluate(widths)).toEqual([3, 3, 3, 3]);
  await evaluate(`document.querySelectorAll('[data-testid=toggle]')[1].click()`);
  expect(await evaluate(widths)).toEqual([3, 3, 1, 1]);
  expect(await evaluate(`[document.querySelector('[data-testid=hint]').textContent,
    getComputedStyle(document.querySelector('[data-testid=badge]')).getPropertyValue('--badge')]`))
    .toEqual(['var(--ink)', '#334455']);
});
