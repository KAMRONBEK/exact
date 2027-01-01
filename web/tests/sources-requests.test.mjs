// Native fetch and native event dispatch run the engine's recorded journey.
import {test,expect} from 'bun:test';
import {readFileSync,mkdtempSync,rmSync,existsSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {createServer} from 'node:http';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {documentFor} from './routes-publication.mjs';
import {publishedPage} from './support/browser.mjs';
const root=resolve(import.meta.dir,'../..');
async function until(read,want){for(let i=0;i<100;i++){if(await read()===want)return;await Bun.sleep(10)}expect(await read()).toBe(want)}
import {seeds,seed} from './sources-seeds.mjs';

test('requests match the engine over native fetch and refuse every retained seed',async()=>{
  const dir=mkdtempSync(resolve(tmpdir(),'exact-requests-'));
  let html,requests=[],pending=[],browser;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,async fetch(req){
    const path=new URL(req.url).pathname;
    if(path.startsWith('/read/')||path.startsWith('/write/')){
      requests.push({method:req.method,url:req.url,path,headers:Object.fromEntries(['accept','content-type','x-client','x-schema'].filter(n=>req.headers.has(n)).map(n=>[n,req.headers.get(n)])),body:await req.text()});
      return new Promise(resolve=>pending.push(resolve));
    }
    return new Response(html,{headers:{'content-type':'text/html'}});
  }});
  try {
  const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','all','sources_requests::requests_match_engine','--','--include-ignored'],{cwd:root,env:{...process.env,EXACT_REQUESTS_ORIGIN:server.url.origin,EXACT_REQUESTS_RECORD:resolve(dir,'oracle.json')},stdout:'inherit',stderr:'inherit'});
  expect(run.exitCode).toBe(0);
  const data=JSON.parse(readFileSync(resolve(dir,'oracle.json'),'utf8'));
  browser=await suiteBrowser();
  async function compare(document,label){
    console.info("native journey: "+label);
    html=document;requests=[];pending=[];const page=await browser.newPage(),errors=[];page.on('pageerror',e=>errors.push(e.message));
    page.setDefaultTimeout(3000);const frames=[];
    async function capture(index){const expected=data.engine.frames[index];
      await until(()=>page.locator('[data-testid=reading]').textContent(),expected.reading);
      // Let the native reply's microtasks and DOM publication finish.
      await page.waitForTimeout(15);
      frames.push(await page.locator('[data-testid]').evaluateAll(nodes=>Object.fromEntries(nodes.filter(n=>['draft','answer','reading','busy','broken','failure','saved'].includes(n.dataset.testid)).map(n=>[n.dataset.testid,n.textContent]))));
    }
    try{
      await page.goto(server.url.href,{waitUntil:'domcontentloaded'});await capture(0);
      for(const [i,step]of data.engine.steps.entries()){
        if(step.press)await page.locator(`[data-testid=${step.press}]`).click({noWaitAfter:true});
        else{await until(()=>pending.length,1);pending.shift()(Response.json({data:{answer:{title:step.reply}}},{status:step.status??200}));}
        await capture(i+1);
      }
      await until(()=>requests.length,7);
      expect(errors).toEqual([]);return JSON.stringify({requests,frames});
    }finally{for(const resolve of pending.splice(0))resolve(new Response('{}'));await page.close();}
  }
    const baseline=await compare(data.html,'baseline');
    const canonical=v=>JSON.stringify(v,(_,x)=>x&&typeof x==='object'&&!Array.isArray(x)?Object.fromEntries(Object.entries(x).sort(([a],[b])=>a.localeCompare(b))):x);
    const wanted=canonical({requests:data.engine.requests,frames:data.engine.frames});
    expect(canonical(JSON.parse(baseline))).toBe(wanted);
    for(const [name,from,to]of seeds){const seen=await compare(seed(data.html,from,to),name);expect(canonical(JSON.parse(seen)),name).not.toBe(wanted);console.info('request seed refused: '+name);}
    for(const [,from,to]of seeds)expect(()=>seed(data.html.replaceAll(from,''),from,to)).toThrow('exactly once');
    console.info('requests: 7 native requests, 11 text frames, 8 behavioral seeds, no injected transport');
  }finally{server.stop(true);await browser?.close();rmSync(dir,{recursive:true,force:true});}
},180000);

test('settled request reuse and invalidation through the routed publication', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-resource-reuse-'));
  let site, routes, browser, requests, active;
  const server = createServer((req, res) => {
    const url = new URL(req.url, origin);
    res.setHeader('Cache-Control', 'no-store');
    if (url.pathname.startsWith('/read/') || url.pathname.startsWith('/write/')) {
      const record = `${req.method} ${url.pathname}`;
      requests.push(record);
      active.set(res, record);
      req.resume();
      return;
    }
    const asset = resolve(site, `.${url.pathname}`);
    if (url.pathname.endsWith('.js') && existsSync(asset)) {
      res.setHeader('Content-Type', 'text/javascript');
      res.end(readFileSync(asset));
      return;
    }
    const entry = documentFor(routes, url.pathname);
    res.statusCode = entry.status === 404 ? 404 : 200;
    res.setHeader('Content-Type', 'text/html');
    res.end(readFileSync(resolve(site, entry.document)));
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;

  function reply(record, title, status = 200) {
    const matches = [...active].filter(([, name]) => name === record);
    if (matches.length !== 1) throw Error(`Expected one pending ${record}, got ${matches.length}`);
    const [res] = matches[0];
    active.delete(res);
    res.writeHead(status, {'Content-Type': 'application/json'});
    res.end(JSON.stringify({title}));
  }

  const findings = [];
  try {
    const build = Bun.spawnSync([
      'cargo', 'test', '-q', '-p', 'exact-static-web', '--test', 'all',
      'resource_reuse::publish_resource_reuse', '--', '--ignored'], {
      cwd: root,
      env: {...process.env, CARGO_INCREMENTAL: '0', EXACT_RESOURCE_REUSE_ORIGIN: origin,
        EXACT_RESOURCE_REUSE_DIR: dir},
      stdout: 'inherit', stderr: 'inherit',
    });
    expect(build.exitCode).toBe(0);
    browser = await suiteBrowser();

    for (const mode of ['release', 'development']) {
      async function run(name, exercise, expected, variant = 'ordinary') {
        site = resolve(dir, 'sites', variant, mode);
        routes = JSON.parse(readFileSync(resolve(site, 'routes.json'), 'utf8'));
        requests = []; active = new Map();
        const page = await browser.newPage(), errors = [], aborted = [];
        page.on('pageerror', error => errors.push(error.message));
        page.on('requestfailed', req => {
          if (req.failure()?.errorText === 'net::ERR_ABORTED') aborted.push(new URL(req.url()).pathname);
        });
        page.setDefaultTimeout(3000);
        const read = id => page.getByTestId(id).textContent();
        const show = (id, value) => until(() => read(id), value);
        const press = id => page.getByTestId(id).click();
        const type = async value => {
          await page.getByTestId('query').fill(value);
          await show('query-value', value);
        };
        const request = (record, count = 1) => until(() => requests.filter(r => r === record).length, count);
        const settle = async (key, title) => {
          await show('pending', 'true');
          const record = `GET /read/${key}`;
          await until(() => [...active.values()].filter(r => r === record).length, 1);
          reply(record, title);
          await show('pending', 'false');
          await show('answer', title);
        };
        try {
          await page.goto(origin);
          await press('increment');
          await show('count', '1');
          await show('pending', 'false');
          await exercise({page, show, press, type, request, settle, aborted});
          expect(errors, name).toEqual([]);
          expect(active.size, name).toBe(0);
          expect(requests, name).toEqual(expected);
          console.info(`${mode} ${name}: ${requests.join(', ')}`);
        } catch (error) {
          findings.push(`${mode} ${name}: ${error.message}`);
        } finally {
          for (const res of active.keys()) res.destroy();
          await page.close();
        }
      }

      const needle = 'GET /read/needle', detail = 'GET /read/one';
      async function returning(page, show, request, settle, key, record, leave, enter) {
        await enter();
        await settle(key, 'first');
        await leave();
        await show('pending', 'false');
        await enter();
        if (await page.getByTestId('pending').textContent() === 'true') {
          await request(record, 2);
          await settle(key, 'second');
        } else {
          await show('answer', 'first');
        }
      }
      // The desired count shows the current disagreement independently in both builds.
      // The default pins the copied runner's count until the resource policy changes.
      const requireReuse = process.env.EXACT_REQUIRE_RESOURCE_REUSE === '1';
      await run('query, clear, same query', async ({page, show, type, request, settle}) => {
        await returning(page, show, request, settle, 'needle', needle, () => type(''), () => type('needle'));
      }, requireReuse ? [needle] : [needle, needle]);
      await run('open, Back, reopen detail', async ({page, show, press, request, settle}) => {
        await page.evaluate(() => { window.reuseFixtureMount = true; });
        const open = async () => {
          await press('open-detail');
          await show('route', 'detail');
          expect(new URL(page.url()).pathname).toBe('/detail/one');
        };
        await returning(page, show, request, settle, 'one', detail, async () => {
          await page.goBack();
          await show('route', 'home');
          expect(new URL(page.url()).pathname).toBe('/');
        }, open);
        expect(await page.evaluate(() => window.reuseFixtureMount)).toBe(true);
      }, requireReuse ? [detail] : [detail, detail]);
      await run('changed arguments', async ({type, settle}) => {
        await type('needle'); await settle('needle', 'first');
        await type('other'); await settle('other', 'other');
      }, [needle, 'GET /read/other']);
      await run('write invalidates the read', async ({type, press, request, settle}) => {
        await type('needle'); await settle('needle', 'before');
        await press('save'); await request('POST /write/needle');
        reply('POST /write/needle', 'written');
        await settle('needle', 'after');
      }, [needle, 'POST /write/needle', needle]);
      await run('explicit refresh', async ({type, press, settle}) => {
        await type('needle'); await settle('needle', 'before');
        await press('refresh'); await settle('needle', 'after');
      }, [needle, needle]);
      await run('failed reply and explicit retry', async ({type, press, show, request, settle}) => {
        await type('needle'); await request(needle);
        reply(needle, 'refused', 503);
        await show('pending', 'false'); await show('failed', 'true');
        await press('increment'); await show('count', '2');
        await press('refresh'); await settle('needle', 'recovered');
        await show('failed', 'false');
      }, [needle, needle]);
      await run('transient answer after gate closes', async ({type, settle}) => {
        await type('needle'); await settle('needle', 'first');
        await type(''); await type('needle'); await settle('needle', 'second');
      }, [needle, needle], 'transient');
      await run('pending, clear, same query', async ({type, press, show, request, settle, aborted}) => {
        await type('needle'); await request(needle);
        await press('increment'); await show('count', '2');
        await show('pending', 'true');
        expect(requests).toEqual([needle]);
        await type(''); await show('pending', 'false');
        await until(() => aborted.length, 1);
        expect(aborted).toEqual(['/read/needle']);
        reply(needle, 'obsolete');
        await type('needle'); await request(needle, 2);
        await settle('needle', 'replacement');
      }, [needle, needle]);
    }
    expect(findings).toEqual([]);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
    rmSync(dir, {recursive: true, force: true});
  }
}, 180000);

// The fixture declares Int for the small whole alpha cases, Float otherwise.
// JSON.parse alone accepts 24.0 for either; an Int transport must reject that token.
function acceptsValueBody(body, integer) {
  try {
    const v=JSON.parse(body), p=v.payload;
    const token=body.match(/"alpha":([^,}]+)/)?.[1];
    return typeof v.alpha==='number' && Number.isFinite(v.alpha)
      && (!integer || /^-?(0|[1-9][0-9]*)$/.test(token))
      && (v.after===null || typeof v.after==='string') && typeof v.zeta==='string'
      && typeof p.zeta==='string' && p.absent===null && typeof p.present==='string'
      && Array.isArray(p.values) && p.values.every(n=>typeof n==='number'&&Number.isFinite(n));
  } catch { return false; }
}

test('numeric request bytes match the runner through a typed local server',async()=>{
  const dir=mkdtempSync(resolve(tmpdir(),'exact-request-values-'));
  let html, row, seen=[], browser;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,async fetch(req){
    if(new URL(req.url).pathname.startsWith('/read/')) {
      const body=await req.text(),integer=['24','-24','0'].includes(row.number);
      const accepted=acceptsValueBody(body,integer);
      seen.push({body,accepted,url:req.url,header:req.headers.get('x-schema')});
      return Response.json(accepted?{data:{answer:{title:'accepted'}}}:{errors:[{message:'invalid variable type'}]},{status:accepted?200:422});
    }
    return new Response(html,{headers:{'content-type':'text/html'}});
  }});
  try {
    const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','all','sources_requests::requests_numeric_wire_matches_runner','--','--include-ignored'],{cwd:root,env:{...process.env,EXACT_REQUESTS_ORIGIN:server.url.origin,EXACT_REQUEST_VALUES_RECORD:resolve(dir,'values.json')},stdout:'pipe',stderr:'pipe'});
    expect(existsSync(resolve(dir,'values.json')),new TextDecoder().decode(run.stdout)+new TextDecoder().decode(run.stderr)).toBe(true);
    const cases=JSON.parse(readFileSync(resolve(dir,'values.json'),'utf8'));
    expect(cases).toHaveLength(12);
    browser=await suiteBrowser();
    const failures=[];
    async function send(document) {
      html=document;seen=[];const page=await browser.newPage(),errors=[];
      page.on('pageerror',e=>errors.push(e.message));
      try {await page.goto(server.url.href);await until(()=>seen.length,1);await page.waitForTimeout(10);expect(errors).toEqual([]);
        return {...seen[0],numberWrites:await page.evaluate(()=>globalThis.numberWrites),surfaces:await page.evaluate(()=>{const input=document.querySelector('[data-testid=numeric-input]');return [document.querySelector('[data-testid=numeric-text]').textContent,input.value,input.getAttribute('aria-valuenow'),document.querySelector('[data-testid^="number-"]').dataset.testid]})};}
      finally {await page.close();}
    }
    for(row of cases) {
      const actual=await send(row.html);
      if(actual.body!==row.request.body || actual.body!==row.body || !actual.accepted)
        failures.push(`${row.literal}: accepted=${actual.accepted}; body=${actual.body}; expected=${row.body}`);
      expect(actual.header).toBe(row.number);
      expect(actual.surfaces).toEqual([row.number,row.number,row.number,'number-'+row.number]);
      expect(actual.url).toBe(row.request.url);
      if(row.history) {
        html=row.history;const page=await browser.newPage();
        try {
          await page.goto(server.url.href);
          // The scalar fixture shows the request's number and stores only route metadata.
          expect(await page.getByTestId('number').textContent()).toBe(row.number);
          const {record, historyState, stores} = await page.evaluate(() => ({
            record: navigation.currentEntry.getState(),
            historyState: history.state,
            stores: [sessionStorage.length, localStorage.length],
          }));
          expect(Object.keys(record).sort()).toEqual(['router', 'scope']);
          expect(record.router.stack.at(-1)[2]).toBe('/');
          expect(historyState).toBeNull();
          expect(stores).toEqual([0, 0]);
        } finally {await page.close();}
      }
    }
    expect(failures,'raw bytes and declared variable types').toEqual([]);
    expect(run.exitCode,new TextDecoder().decode(run.stdout)+new TextDecoder().decode(run.stderr)).toBe(0);
    row=cases[0];
    const counted=seed(row.html,'function $jsonNumber(n){','function $jsonNumber(n){globalThis.numberWrites=(globalThis.numberWrites||0)+1;');
    const real=await send(counted);expect(real.numberWrites).toBe(3);expect(real.body).toBe(row.request.body);
    // Retained seed: restore float spelling in the emitted numeric encoder.
    const seeded=seed(row.html,'return String(n)',"return Number.isInteger(n)?n+'.0':String(n)");
    const bad=await send(seeded);
    expect(bad.body).not.toBe(row.request.body);expect(bad.accepted).toBe(false);
    expect(()=>seed(row.html.replaceAll('return String(n)',''),'return String(n)','return 0')).toThrow('exactly once');
    for(const body of [row.body.replace('"alpha":24','"alpha":"24"'),row.body.replace('[24,24.5]','["24",24.5]')])expect(acceptsValueBody(body,true)).toBe(false);
    console.info('request values: 12 raw Chrome/runner bodies; typed server rejects float-spelled Int and wrong scalar/list types');
  } finally {server.stop(true);await browser?.close();rmSync(dir,{recursive:true,force:true});}
},180000);

const pending = { status: 'Pending', answer: '', pending: 'true', wrote: false };
const arrived = { status: 'Consumed', answer: 'Arrived', pending: 'false', wrote: true };

test.each(['release', 'development'])('a resource reply requires a live %s mount', async mode => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-resource-late-'));
  let html, request, reply, browser;
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(incoming) {
      if (new URL(incoming.url).pathname === '/rows') {
        request.resolve();
        return reply.promise;
      }
      return new Response(html, { headers: { 'Content-Type': 'text/html' } });
    },
  });
  try {
    const build = Bun.spawn([
      'cargo', 'test', '-q', '-p', 'exact-static-web', '--test', 'all',
      'resource_reuse::publish_late_resource', '--', '--ignored', '--exact'], {
      cwd: root,
      env: {...process.env, CARGO_INCREMENTAL: '0', EXACT_LATE_RESOURCE_ORIGIN: server.url.origin,
        EXACT_LATE_RESOURCE_DIR: dir},
      stdout: 'inherit', stderr: 'inherit',
    });
    expect(await build.exited).toBe(0);
    browser = await suiteBrowser();

    async function deliver(document, lifetime, retained = 0) {
      html = document;
      request = Promise.withResolvers();
      reply = Promise.withResolvers();
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      try {
        page.setDefaultTimeout(5000);
        await page.goto(server.url.href);
        await Promise.race([request.promise, page.waitForEvent('close', { timeout: 5000 })]);
        const before = await page.evaluate(({ lifetime, retained }) => {
          const answer = document.querySelector('[data-testid=answer]');
          let mount = answer;
          while (mount && !mount.exact?.deliveries) mount = mount.parentElement;
          if (!mount) throw Error('resource did not mount');
          if (mount.querySelector('[data-testid=mount-marker]').textContent !== '/*resource.mount*/') {
            throw Error('the authored mount marker changed');
          }
          const connected = Object.getOwnPropertyDescriptor(Node.prototype, 'isConnected').get;
          let reads = 0;
          if (retained) {
            mount.append(...Array.from({ length: retained }, () => document.createElement('i')));
            Object.defineProperty(mount, 'isConnected', {
              get() { reads++; return connected.call(this); },
            });
          }
          let wrote = false;
          const changes = new MutationObserver(() => { wrote = true; });
          changes.observe(mount, { attributes: true, childList: true, characterData: true, subtree: true });
          window.resourceMount = mount;
          window.mountWork = () => ({ reads, connected: connected.call(mount) });
          window.readResource = () => ({
            status: mount.exact.status(0),
            answer: mount.querySelector('[data-testid=answer]').textContent,
            pending: mount.querySelector('[data-testid=pending]').textContent,
            wrote: wrote || changes.takeRecords().length > 0,
          });
          if (lifetime === 'retired' || lifetime === 'persisted') {
            dispatchEvent(new PageTransitionEvent('pagehide', { persisted: lifetime === 'persisted' }));
          } else {
            const parent = mount.parentNode;
            mount.remove();
            if (lifetime === 'moved') parent.appendChild(mount);
          }
          return window.readResource();
        }, { lifetime, retained });
        const started = performance.now();
        reply.resolve(Response.json('Arrived'));
        await page.waitForFunction(() => window.resourceMount.exact.deliveries.length === 1);
        const after = await page.evaluate(() => ({
          connected: window.mountWork().connected,
          ...window.resourceMount.exact.deliveries[0],
          ...window.readResource(),
        }));
        if (retained) {
          const { reads } = await page.evaluate(() => window.mountWork());
          expect(reads, 'mount connectivity reads per reply').toBe(1);
          console.info('LATE_RESOURCE_WORK=' + JSON.stringify({
            mode, retained, reads, ms: performance.now() - started,
          }));
        }
        expect(errors).toEqual([]);
        return { before, after };
      } finally {
        await page.close();
      }
    }

    const document = readFileSync(resolve(dir, 'sites', 'late', mode, 'index.html'), 'utf8');
    const seen = {};
    for (const lifetime of ['detached', 'moved', 'persisted', 'retired']) {
      seen[lifetime] = await deliver(document, lifetime);
    }
    console.info('LATE_RESOURCE=' + JSON.stringify({ mode, ...seen }));
    const outcome = (before, connected, kind, verdict, state = before) => ({
      before, after: { connected, ticket: 1, kind, verdict, ...state },
    });
    const detached = outcome(pending, false, 'Response', 'OwnerGone');
    const moved = outcome(pending, true, 'Response', 'Accepted', arrived);
    const retired = mode === 'release'
      ? moved
      : outcome({ ...pending, status: 'OwnerGone' }, true, 'Refused', 'OwnerGone');
    expect(seen).toEqual({ detached, moved, persisted: moved, retired });
    for (const retained of [2, 32]) {
      expect(await deliver(document, 'detached', retained)).toEqual(detached);
    }

    const predicate = "if(!r.isConnected)return 'OwnerGone';";
    const removed = seed(document, predicate, '');
    const seeded = await deliver(removed, 'detached');
    expect(seeded).toEqual(outcome(pending, false, 'Response', 'Accepted', arrived));
    expect(() => expect(seeded).toEqual(detached)).toThrow('toEqual');
    console.info('LATE_RESOURCE_SEED=' + JSON.stringify({ mode, ...seeded }));
    console.info(`seed refused: if(!r.isConnected)return 'OwnerGone'; :: detached reply was Accepted instead of OwnerGone (${mode})`);
    const extraRead = seed(document, predicate, 'void r.isConnected;' + predicate);
    await expect(deliver(extraRead, 'detached', 32)).rejects.toThrow('mount connectivity reads per reply');
  } finally {
    reply?.resolve(new Response(null, { status: 503 }));
    await browser?.close();
    server.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 180000);

test('a bad read leaves the page interactive and a corrected argument starts one request', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-bad-reads-'));
  const record = resolve(dir, 'cases.json');
  let browser;
  try {
    const build = Bun.spawnSync(['cargo', 'test', '-q', '-p', 'exact-static-web', '--test', 'all',
      'sources_requests::bad_reads_fail_alone'], {
      cwd: root, env: {...process.env, EXACT_BAD_READS: record}, stdout: 'inherit', stderr: 'inherit',
    });
    expect(build.exitCode).toBe(0);
    browser = await suiteBrowser(process.env.EXACT_SOURCES_BROWSER);
    for (const {name, html, reason, url} of JSON.parse(readFileSync(record))) {
      const page = await browser.newPage(), sent = [], errors = [];
      page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()); });
      page.on('pageerror', error => errors.push(error.message));
      await page.route('https://requests.example/**', route => {
        if (route.request().isNavigationRequest()) return route.fulfill({contentType: 'text/html', body: html});
        sent.push(route.request().url());
        return route.fulfill({json: 'ok'});
      });
      await page.goto('https://requests.example/');
      const state = page.getByTestId('reading');
      expect(await state.textContent(), name).toBe(`0 false true error ${reason}`);
      await page.getByTestId('count').click();
      expect(await state.textContent(), name).toBe(`1 false true error ${reason}`);
      expect(errors, name).toEqual(['exact: ' + reason]);
      expect(sent, name).toEqual([]);
      await Promise.all([page.waitForResponse(url), page.getByTestId('correct').click()]);
      expect(sent, name).toEqual([url]);
      await page.close();
    }
  } finally {
    await browser?.close();
    rmSync(dir, {recursive: true, force: true});
  }
}, 120000);

test('a request goes to the server that its argument names, or nowhere', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-servers-'));
  let browser;
  try {
    writeFileSync(resolve(dir, 'app.json'), '{"app":{"id":"com.example.servers","name":"Servers"}}');
    writeFileSync(resolve(dir, 'app.contract'), `type Item = { id: string }
api account:
  url "{server}/v1"
  source read(server: string, id: string) -> Item:
    get "/items/{id}"
  source add(server: string, id: string) -> Item:
    post "/items"
    body json

component App:
  state server = ""
  state asked = ""
  resource item = account.read(asked, "a b") when asked != "" as shape Item else empty(id="none")
  mutation added as shape Item
  action edit(value: string):
    server = value
  action read:
    asked = server + ""
  action save:
    send added = account.add(server, "new")
  view:
    column:
      textarea value=server input=edit testId="server" aria-label="Server"
      button "Read" press=read testId="read"
      button "Save" press=save testId="save"
      text (match failure(item) { case some(f) => f.message, case none => item.id }) testId="item"
      text (match failure(added) { case some(f) => f.message, case none => match added { case some(i) => i.id, case none => "" } }) testId="added"
`);
    browser = await suiteBrowser(process.env.EXACT_SOURCES_BROWSER);
    const page = await publishedPage(dir, resolve(dir, 'site'), browser), sent = [];
    await page.route(url => url.host !== 'app.test', route => {
      const request = route.request(), headers = {'access-control-allow-origin': '*', 'access-control-allow-headers': '*'};
      if (request.method() === 'OPTIONS') return route.fulfill({headers});
      sent.push([request.method(), request.url(), request.postData()]);
      return route.fulfill({headers, json: {id: request.url()}});
    });
    const text = id => page.getByTestId(id).textContent();
    const {good, bad, invalidIdna} = JSON.parse(readFileSync(resolve(root, 'plan/tests/server_addresses.json')));
    const why = ': `server` is not the address of a server, such as https://example.com';
    for (const [address, server] of [...Object.entries(good), ...bad.concat(invalidIdna).map(address => [address])]) {
      sent.length = 0;
      await page.getByTestId('server').fill(address);
      await page.getByTestId('save').click();
      if (address) await page.getByTestId('read').click();
      if (server) {
        const at = new URL(server).href.replace(/\/$/, '') + '/v1/items';
        await until(() => text('item'), at + '/a%20b');
        await until(() => text('added'), at);
        expect(sent.toSorted()).toEqual([['GET', at + '/a%20b', null], ['POST', at, '{"id":"new"}']]);
      } else {
        if (address) await until(async () => (await text('item')).endsWith(why), true);
        await until(async () => (await text('added')).endsWith(why), true);
        expect(sent, address).toEqual([]);
      }
    }
  } finally {
    await browser?.close();
    rmSync(dir, {recursive: true, force: true});
  }
}, 120000);

// The long list selects the page's short form for writes without resources.
test('a write without resources or a failure handler reports a wrong server and keeps the turn', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-write-server-'));
  let browser;
  try {
    writeFileSync(resolve(dir, 'app.json'), '{"app":{"id":"com.example.write","name":"Write"}}');
    writeFileSync(resolve(dir, 'app.contract'), `source add(server: string) -> string:
  method "POST"
  url "{server}/items"
component App:
  state server = ""
  state saves = 0
  mutation added as shape string
  action edit(value: string):
    server = value
  action save:
    saves = saves + 1
    send added = add(server)
  view:
    column:
      textarea value=server input=edit testId="server" aria-label="Server"
      button "Save" press=save testId="save"
      text \`\${saves}\` testId="saves"
      text (match added { case some(v) => v, case none => "" }) testId="added"
      text (failed(added) ? "failed" : "") testId="failed"
      for n in range(48) key=n:
        text \`\${n}\`
`);
    browser = await suiteBrowser(process.env.EXACT_SOURCES_BROWSER);
    const page = await publishedPage(dir, resolve(dir, 'site'), browser), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://one.example/**', route => route.fulfill({headers: {'access-control-allow-origin': '*'}, json: 'kept'}));
    const text = id => page.getByTestId(id).textContent();
    for (const [n, [address, added, failed]] of [['nowhere', '', 'failed'], ['https://one.example', 'kept', ''], ['https://192.168.1.999', 'kept', 'failed']].entries()) {
      await page.getByTestId('server').fill(address);
      await page.getByTestId('save').click();
      await until(() => text('failed'), failed);
      await until(() => text('added'), added);
      expect(await text('saves')).toBe(String(n + 1));
    }
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    rmSync(dir, {recursive: true, force: true});
  }
}, 120000);

for (const mode of ['keep', 'queue keep', 'queue']) test('an invalid server fails only its write with ' + mode, async () => {
  const kept = mode.includes('keep'), queue = mode.includes('queue');
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-kept-server-'));
  let browser;
  try {
    writeFileSync(resolve(dir, 'app.json'), '{"app":{"id":"com.example.orders","name":"Orders"}}');
    writeFileSync(resolve(dir, 'app.contract'), `source buy(server: string) -> string:
  method "POST"
  url "{server}/orders${kept ? '/{operation}' : ''}"
component App:
  state note = ""
  state code = ""
  mutation bought as shape string${queue ? ' queue' : ''}${kept ? '\n    keep 5m' : ''}
    on failed(e):
      code = e.code
  action valid:
    code = ""
    send bought = buy("https://xn--mller-kva.example")
  action buyNow:
    note = "ordered"
    send bought = buy("nowhere")
  view:
    column:
      button "Buy" press=buyNow testId="buy"
      button "Valid" press=valid testId="valid"
      text (match bought { case some(v) => v, case none => "none" }) testId="value"
      text (failed(bought) ? "failed" : "ok") testId="failed"
      text note testId="note"
      text code testId="code"
      text pending(bought) ? "pending" : "idle" testId="status"
`);
    browser = await suiteBrowser(process.env.EXACT_SOURCES_BROWSER);
    const page = await publishedPage(dir, resolve(dir, 'site'), browser, {init: () => {
      window.saves = 0;
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function(...args) {
        if (this.name === 'records') window.saves++;
        return put.apply(this, args);
      };
    }});
    const requests = [], held = Promise.withResolvers();
    await page.route('**/*', async route => {
      const headers = {'access-control-allow-origin': '*', 'access-control-allow-headers': '*'};
      if (route.request().method() === 'OPTIONS') return route.fulfill({headers});
      requests.push(route.request().url());
      if (requests.length === 2) await held.promise;
      return route.fulfill({headers, json: requests.length === 1 ? 'first' : 'second'});
    });
    const click = id => page.getByTestId(id).click();
    const text = id => page.getByTestId(id).textContent();
    const displays = (id, value) => page.getByTestId(id).getByText(value, {exact: true}).waitFor();
    const saves = () => page.evaluate(() => window.saves);
    const invalid = async value => {
      const before = await saves();
      await click('buy');
      await displays('code', 'error');
      await displays('status', 'idle');
      expect(await text('note')).toBe('ordered');
      expect(await text('failed')).toBe('failed');
      expect(await text('value')).toBe(value);
      expect(await saves()).toBe(before);
    };
    await invalid('none');
    expect(await saves()).toBe(0);
    expect(requests).toHaveLength(0);
    await click('valid');
    await displays('value', 'first');
    await displays('status', 'idle');
    await invalid('first');
    expect(requests).toHaveLength(1);

    await Promise.all([
      page.waitForRequest(request => request.method() === 'POST'),
      click('valid')
    ]);
    try {
      await click('buy');
      expect(await text('status')).toBe('pending');
      expect(await text('failed')).toBe('ok');
      expect(await text('code')).toBe('');
    } finally {
      held.resolve();
    }
    await displays('value', 'second');
    if (queue) await displays('code', 'error');
    await displays('status', 'idle');
    expect(await text('failed')).toBe(queue ? 'failed' : 'ok');
    expect(requests).toHaveLength(2);
    for (const url of requests) expect(url).toStartWith('https://xn--mller-kva.example/orders');
  } finally {
    await browser?.close();
    rmSync(dir, {recursive: true, force: true});
  }
}, 30000);
