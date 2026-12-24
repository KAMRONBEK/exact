import {afterAll, beforeAll, expect} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {cdpBrowser} from '../../../tools/browser/launch.mjs';
import {fixtureReady, webPublisher} from '../support/browser.mjs';

export const full = process.env.EXACT_WORKLOADS_FULL === '1';

// Register all browser workloads in one file so a later case never inherits a closing pipe.
export let suite;
beforeAll(async () => { suite = await start(); }, 240000);
afterAll(async () => { await suite?.close(); });

async function start() {
  const exact = webPublisher(process.env.EXACT_WORKLOADS_PUBLISHER);
  const browser = await cdpBrowser({needs: ['perf']});
  // Keep one target open between visits, including the cold restart cases.
  await browser.page();
  const root = mkdtempSync(join(tmpdir(), 'exact-workloads-'));
  async function publish(name, dev, origin, rowCount, transform) {
    const app = mkdtempSync(join(root, name + '-'));
    const out = join(app, 'out');
    let source = readFileSync(join(import.meta.dir, name + '.contract'), 'utf8');
    if (rowCount !== undefined && name === 'editor') {
      const choices = '["東京", "京都", "大阪"]';
      expect(source).toContain(choices);
      source = source.replace(choices, JSON.stringify(Array(rowCount).fill('東京')));
    } else if (rowCount !== undefined) {
      expect(name).toBe('dashboard');
      expect(source).toContain('range(8)');
      source = source.replace('range(8)', 'range(' + rowCount + ')');
    }
    if (transform) source = transform(source);
    writeFileSync(join(app, 'app.contract'), source.replaceAll('https://workload.example', origin));
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      name, app: {id: 'dev.exact.workloads.' + name, name},
    }));
    const run = Bun.spawn([exact, '--static-web', 'build', app, '--out', out, ...(dev ? ['--dev'] : [])]);
    const [stdout, code] = await Promise.all([new Response(run.stdout).text(), run.exited]);
    if (code !== 0) throw Error(stdout);
    return out;
  }

  return {
    async close() {
      await browser.close();
      rmSync(root, {recursive: true, force: true});
    },
    async run(name, test, {dev = false, api, mobile = false, twins = false, idle = false, rowCount, transform, entry = '/', refusal = false} = {}) {
      let out;
      const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
        const path = new URL(request.url).pathname;
        if (path === '/') return new Response(Bun.file(join(out, 'index.html')));
        if (/^\/regions\/[\w-]+\.js$/.test(path)) {
          const script = Bun.file(join(out, path));
          if (await script.exists()) return new Response(script);
        }
        if (path === '/twins') return new Response('<iframe src="/"></iframe><iframe src="/"></iframe>',
          {headers: {'content-type': 'text/html'}});
        if (path === '/note' && api) return api(request);
        return new Response('', {status: 404});
      }});
      let activeTarget;
      const visits = [];
      async function open() {
        const {targetId, sessionId} = await browser.page();
        activeTarget = targetId;
        const call = (method, params = {}) => browser.cdp.send(method, params, sessionId);
        const evaluate = async expression => {
          const res = await call('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true});
          if (res.exceptionDetails) throw Error(res.exceptionDetails.exception?.description ?? res.exceptionDetails.text);
          return res.result.value;
        };
        const wait = check => fixtureReady({evaluate}, name + ' ' + check, check);
        const size = (width, height) => call('Emulation.setDeviceMetricsOverride',
          {width, height, deviceScaleFactor: 1, mobile});
        await call('Page.enable');
        await call('Performance.enable');
        await size(800, 720);
        if (mobile) await call('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 2});
        await call('Page.addScriptToEvaluateOnNewDocument', {source: '(' + observe.toString() + ')(' + summarize.toString() + ')'});
        if (idle) await call('Page.addScriptToEvaluateOnNewDocument', {source: '(' + countCallbacks.toString() + ')()'});
        await call('Page.navigate', {url: new URL(twins ? '/twins' : entry, server.url).href});
        await wait(twins ? "document.readyState === 'complete' && frames.length === 2" :
          refusal ? "document.readyState === 'complete' && document.body.innerText.startsWith('{')" :
          "document.readyState === 'complete' && !!document.querySelector('[data-testid]')");
        const metrics = async () => {
          const {metrics} = await call('Performance.getMetrics');
          return Object.fromEntries(metrics.map(({name, value}) => [name, value]));
        };
        await evaluate('afterPaint()');
        expect(await evaluate('errors')).toEqual([]);
        const before = await metrics();
        const batches = [];
        return {
          recordTimings: batch => batches.push(batch),
          call, evaluate, wait, size, metrics,
          async close(discard = false) {
            // A discarded document may have stopped receiving frame callbacks.
            if (!discard) await evaluate('afterPaint()');
            expect(await evaluate('errors')).toEqual([]);
            const after = await metrics();
            const reading = batches.length
              ? summarize(...batches, await evaluate('takeTimings()'))
              : await evaluate('report()');
            visits.push({...reading,
              rendererTaskMs: (after.TaskDuration - before.TaskDuration) * 1000,
              scriptMs: (after.ScriptDuration - before.ScriptDuration) * 1000,
              layoutMs: (after.LayoutDuration - before.LayoutDuration) * 1000,
              heapDeltaBytes: after.JSHeapUsedSize - before.JSHeapUsedSize});
            await browser.cdp.send('Target.closeTarget', {targetId});
            activeTarget = undefined;
          },
          async click(id) {
            const point = await evaluate(`(() => {
              const rect = node(${JSON.stringify(id)}).getBoundingClientRect();
              return {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
            })()`);
            for (const type of ['mousePressed', 'mouseReleased']) {
              await call('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
            }
          },
          frame: () => evaluate('afterPaint()'),
        };
      }
      try {
        const build = async edit => {
          const start = performance.now();
          out = await publish(name, dev, server.url.origin, rowCount, edit);
          return performance.now() - start;
        };
        const buildMs = await build(transform);
        let page = await open();
        const restart = async () => {
          await page.close(true);
          page = await open();
          return page;
        };
        const extra = await test(page, restart, {build, buildMs});
        await page.close();
        const scenario = refusal ? name + '-refusal' : twins ? 'two-copies' : idle ? 'idle' : rowCount ? name + '-order' : name;
        console.info('WORKLOAD ' + JSON.stringify({name: scenario, full, visits, ...extra}));
        return visits;
      } finally {
        if (activeTarget) await browser.cdp.send('Target.closeTarget', {targetId: activeTarget});
        server.stop(true);
      }
    },
  };
}

// Use the same percentiles for a single page reading and the batches from a long visit.
export function summarize(...batches) {
  const delays = batches.flatMap(batch => batch.delays).sort((a, b) => a - b);
  const longFrames = batches.flatMap(batch => batch.longFrames);
  const percentile = p => delays[Math.ceil(p * delays.length) - 1] ?? null;
  return {inputs: delays.length, inputToSecondFrameMs: [percentile(.5), percentile(.95), percentile(.99)],
    longFrames: longFrames.length, worstLongFrameMs: longFrames.reduce((max, ms) => Math.max(max, ms), 0)};
}

// Browser-side observations only. Never keep a frame loop alive on an idle page.
function observe(summarize) {
  let delays = [], longFrames = [];
  globalThis.errors = [];
  addEventListener('error', e => errors.push(e.message));
  addEventListener('unhandledrejection', e => errors.push(String(e.reason)));
  globalThis.node = id => document.querySelector('[data-testid="' + id + '"]');
  globalThis.text = id => node(id)?.textContent;
  globalThis.afterPaint = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))));
  for (const event of ['input', 'click', 'pointerup']) {
    addEventListener(event, e => {
      if (e.isTrusted && (event !== 'pointerup' || e.pointerType === 'touch')) {
        afterPaint().then(() => delays.push(performance.now() - e.timeStamp));
      }
    }, true);
  }
  new PerformanceObserver(records => {
    for (const entry of records.getEntries()) longFrames.push(entry.duration);
  }).observe({type: 'long-animation-frame'});
  globalThis.takeTimings = () => {
    const batch = {delays, longFrames};
    delays = [];
    longFrames = [];
    return batch;
  };
  globalThis.report = reset => summarize(reset ? takeTimings() : {delays, longFrames});
}

// Install before the fixture so a repeating timer that began during startup is counted.
function countCallbacks() {
  globalThis.wakes = 0;
  for (const name of ['setTimeout', 'setInterval', 'requestAnimationFrame', 'requestIdleCallback']) {
    const schedule = window[name].bind(window);
    window[name] = (fn, ...args) => schedule((...values) => {
      wakes++;
      return fn.apply(window, values);
    }, ...args);
  }
}
