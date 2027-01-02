import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {readFileSync, mkdtempSync, rmSync} from 'node:fs';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {decode} from '../src/kept.js';

const root = resolve(import.meta.dir, '../..');
const machine = readFileSync(join(root, 'web/src/kept.js'), 'utf8');
const adapter = readFileSync(join(root, 'web/src/kept-adapter.js'), 'utf8');
const cases = new Map();
// These transitions need a browser that delivers system lifecycle events through CDP.
const systemLifecycle = process.env.EXACT_KEPT_SYSTEM_LIFECYCLE === '1' ? test : test.skip;
let server, origin, browser, work, generatedKind;
const once = (text, from, to) => {
  assert.equal(text.split(from).length, 2, from);
  return text.replace(from, to);
};
const seeds = {
  heardRetry: text => once(text, 'if (!k.readFailed) {', 'if (true) {'),
  stickyRead: text => once(text, 'this.readFailed = false;', 'void 0;'),
  unboundedTransaction: text => once(text, 'return bounded((done, fail) => {', 'return ((run) => new Promise((resolve,reject)=>run(resolve,reject)))((done, fail) => {'),
  staleForget: text => once(text, 'this.machine.ops.some(o => o.record.since >= input.at && !input.ids.includes(o.record.id))', 'false'),
  releaseOnFailure: text => once(text, 'this.stop(this.held);', 'this.stop();'),
  unboundedLaunch: text => once(text, 'const {records, fence} = await bounded(', 'const {records, fence} = await ((run) => new Promise((resolve,reject)=>run(resolve,reject,()=>false)))('),
  launchFirst: text => once(text, 'if (first) step(first);', 'if(first){this.run(this.machine.step({...first,now:Date.now()},Math.random()));}'),
  hiddenSteal: text => once(text, "const visible = document.visibilityState === 'visible';", 'const visible = true;'),
  retiredAbort: text => once(text, 'retire() {', 'retire() {for(const controller of this.calls.values())controller.abort();'),
  noFence: text => once(text, 'number.result !== this.fence', 'false'),
  ownerless: text => once(text, "this.page.name + ':' + this.key", "this.page.name + ':' + this.page.mutation"),
  hiddenTell: text => once(text, "this.paused || this.closed || document.visibilityState !== 'visible'", 'this.paused || this.closed'),
  absentRemove: text => once(text, 'return () => {\n        this.inputs', "queueMicrotask(()=>tx.dispatchEvent(new Event('complete')));return () => {\n        this.inputs"),
  closingTimeout: text => once(text, 'timer = setTimeout(() => controller.abort(), request.timeout ?? 60000);', "if(effect.call !== 'Closing')timer = setTimeout(() => controller.abort(), request.timeout ?? 60000);"),
  early: text => once(text, 'return () => {\n        this.inputs', "queueMicrotask(()=>tx.dispatchEvent(new Event('complete')));return () => {\n        this.inputs"),
  rebuilt: text => once(text, 'const request = JSON.parse(effect.request);', "const request = {...JSON.parse(effect.request),url:JSON.parse(effect.request).url.replace('/buy/old/', '/buy/'+window.currentSource+'/')};"),
};

function document(app, seed, version) {
  return `<!doctype html><button id="send">Buy</button><pre id="state"></pre><script type="module">
import {KeptAdapter,operationId} from '/kept-adapter.js?seed=${seed}';
import {decode} from '/kept.js';
window.decode=decode;
window.currentSource=${JSON.stringify(version)};
window.operations=[];window.events=[];window.starts=[];window.durabilities=[];
let currentOwner='',shown='';
const app=${JSON.stringify(app)};
window.adapter=new KeptAdapter({app,names:['bought'],owner:currentOwner,
  changed(ops){window.snapshot=true;window.operations=ops;document.querySelector('#state').textContent=JSON.stringify(ops);},
  tell(record,outcome){window.events.push({record,outcome});},
  validate(record,value){if(typeof value?.id!=='string')throw Error('shape');},
  failure(request,response,body){return {code:'purchase-refused',message:body,reason:''};},
  fetch(request,controller){window.starts.push({request,before:window.inTransaction>0});return fetch(request.url,{method:request.method,headers:request.headers,body:request.body,signal:controller.signal});}
});
window.send=({queue=false,keep=300000,closing=true}={})=>{
  const now=Date.now(),id=operationId(now),request={method:'POST',url:location.origin+'/buy/'+window.currentSource+'/'+id+'?app='+app,headers:[['Idempotency-Key',id]],body:'{"item":"ticket"}'};
  window.adapter.submit({type:'Send',queue,record:{id,mutation:'bought',owner:currentOwner,place:0,since:now,send_until:now+keep,close_until:now+2592000000,request:JSON.stringify(request),closing:closing?JSON.stringify({...request,url:location.origin+'/close/'+id+'?app='+app}):null,phase:'Send',may_have:false,attempts:0,refusal:null,answer:null,seen:false}});
  return id;
};
window.forget=()=>window.adapter.submit({type:'Forget',mutation:'bought'});
window.setOwner=value=>{currentOwner=value;window.adapter.setOwner(value);};
document.querySelector('#send').onclick=()=>window.send();
window.ready=true;
</script>`;
}

beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'exact-kept-browser-'));
  server = createServer(async (req, res) => {
    const url = new URL(req.url, 'http://site'), app = url.searchParams.get('app') ?? 'generated';
    if(url.pathname==='/oauth/authorize') {
      const back=new URL(url.searchParams.get('redirect_uri'));back.searchParams.set('state',url.searchParams.get('state'));back.searchParams.set('iss',origin);back.searchParams.set('code',cases.get('generated').nextOwner??'one');
      return void res.writeHead(302,{Location:back.href}).end();
    }
    if(url.pathname==='/oauth/token'){const chunks=[];for await(const c of req)chunks.push(c);const body=new URLSearchParams(Buffer.concat(chunks).toString());return void res.end(JSON.stringify({access_token:'test-token-'+body.get('code'),token_type:'Bearer',expires_in:3600}));}
    if(url.pathname==='/oauth/userinfo')return void res.end(JSON.stringify({sub:req.headers.authorization?.slice('Bearer test-token-'.length)}));
    if(url.pathname.startsWith('/exact-oauth'))return void res.writeHead(200,{'content-type':url.pathname.endsWith('.js')?'text/javascript':'text/html'}).end(readFileSync(join(work,generatedKind,url.pathname)));
    if (url.pathname.startsWith('/auth/')) {
      const state=cases.get('generated');
      if(!state)return void res.writeHead(410).end();
      const login=state.owner?'x'.repeat(29)+state.owner:'none';
      res.setHeader('Exact-Login',req.headers['exact-login']??login);
      res.setHeader('Cache-Control','no-store');
      if(url.pathname==='/auth/session')return void res.end(JSON.stringify({state:state.owner?'signed-in':'signed-out',subject:state.owner??'',error:''}));
      state.owner=url.pathname==='/auth/sign-out'?'':state.nextOwner??'one';
      return void res.end('{"ok":true,"code":"","message":"","retryable":false}');
    }
    if(url.pathname==='/stock/available') {
      const state=cases.get('generated');if(!state)return void res.writeHead(410).end();state.stockReads=(state.stockReads??0)+1;
      res.setHeader('Exact-Login',req.headers['exact-login']??'none');
      return void res.end(JSON.stringify({left:state.stock??7}));
    }
    if (url.pathname === '/kept.js') return void res.writeHead(200, {'content-type':'text/javascript'}).end(machine);
    if (url.pathname === '/kept-adapter.js') {
      const seed = url.searchParams.get('seed');
      return void res.writeHead(200, {'content-type':'text/javascript'}).end(seeds[seed] ? seeds[seed](adapter) : adapter);
    }
    if (url.pathname.startsWith('/buy/') || url.pathname.startsWith('/close/') || url.pathname.startsWith('/orders')) {
      const state = cases.get(app), chunks = [];
      if(!state)return void res.writeHead(410).end();
      for await (const chunk of req) chunks.push(chunk);
      const id = req.headers['idempotency-key'] ?? url.pathname.split('/')[2];
      const call = {path: url.pathname, id, authorization:req.headers.authorization, body: Buffer.concat(chunks).toString()};
      state.requests.push(call);state.arrived?.(call);
      res.setHeader('Exact-Login',req.headers['exact-login']??'none');
      const closing = url.pathname.startsWith('/close/') || url.pathname.endsWith('/close');
      if (closing) {if(state.holdClosing)return void state.held.push(res);const value=state.closeValue?{id:'receipt'}:null;return void res.writeHead(200).end(JSON.stringify(state.wrapped?{reply:value}:value));}
      if (state.mode === 'hold') return void state.held.push(res);
      if (state.mode === 'lost') return req.socket.destroy();
      if (state.mode === 'refuse') return void res.writeHead(422).end('Sold out');
      if (state.mode === 'status') return void res.writeHead(state.status).end('offline');
      if (state.mode === 'bad') return void res.writeHead(200).end('{"wrong":true}');
      state.stock=6;
      res.writeHead(200, {'content-type':'application/json'}).end(JSON.stringify(state.wrapped?{reply:{id:'receipt'}}:{id:'receipt'}));
      return;
    }
    if (url.pathname.startsWith('/generated/')) {
      const file = join(work, url.pathname.slice('/generated/'.length));
      try { return void res.writeHead(200, {'content-type':file.endsWith('.js')?'text/javascript':'text/html'}).end(readFileSync(file)); }
      catch { return void res.writeHead(404).end(); }
    }
    if (url.searchParams.has('generated')) generatedKind=url.searchParams.get('generated');
    if (url.searchParams.has('generated') || url.pathname.startsWith('/regions/') || cases.has('generated')&&(url.pathname==='/'||url.pathname.startsWith('/other/'))) {
      const file=join(work,generatedKind,url.pathname==='/'?'index.html':url.pathname.startsWith('/other/')?'routes/1.html':url.pathname);
      let text=readFileSync(file,'utf8');
      if(cases.get('generated')?.seed==='ownerFirst') {
        const inputs='for (const input of steps) keptMutationAdapters[keptMutationIndex[input.record?.mutation ?? input.mutation]].submit(input);';
        const owners='for (const [index, adapter] of Object.entries(keptMutationAdapters)) adapter.setOwner(keptMutationOwner(index));';
        if(text.includes(inputs+owners))text=once(text,inputs+owners,owners+inputs);
      }
      if(cases.get('generated')?.seed==='largeTell'&&text.includes('op?.record ?? this.inputs.find(i => i.record?.id === id)?.record'))text=once(text,'op?.record ?? this.inputs.find(i => i.record?.id === id)?.record','op?.record');
      if(cases.get('generated')?.seed==='captureSteps'&&text.includes('const steps = keptMutationSteps;'))text=once(text,'const steps = keptMutationSteps;','const steps = keptMutationSteps;if(steps.length)window.turnSteps=structuredClone(steps);');
      if(cases.get('generated')?.seed==='sendBeforeForget'&&text.includes('const steps = keptMutationSteps;'))text=once(text,'const steps = keptMutationSteps;',"const steps = keptMutationSteps.toSorted((a,b)=>(a.type==='Send'?0:1)-(b.type==='Send'?0:1));");
      if(cases.get('generated')?.seed==='crossPending'){
        const from='const all = keptMutationView.filter(o => o.record.mutation === row.name && o.record.owner === owner);';
        if(text.includes(from))text=once(text,from,'const all = keptMutationView;');
      }
      return void res.writeHead(200,{'content-type':file.endsWith('.js')?'text/javascript':'text/html'}).end(text);
    }
    res.writeHead(200, {'content-type':'text/html'}).end(document(app, url.searchParams.get('seed') ?? '',url.searchParams.get('version')??'old'));
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  origin = 'http://127.0.0.1:' + server.address().port;
  const build = Bun.spawnSync(['cargo', 'test', '--locked', '-p', 'exact-static-web', '--test', 'all', 'kept_mutations::'], {
    cwd: root, env: {...process.env, EXACT_KEPT_OUT:work, EXACT_KEPT_ORIGIN:origin}, stdout:'pipe', stderr:'pipe'
  });
  assert.equal(build.exitCode, 0, build.stdout.toString() + build.stderr.toString());
  browser = await suiteBrowser('chromium', {ignoreDefaultArgs:['--disable-back-forward-cache']});
}, 600000);
afterAll(() => { server?.close(); if (work) rmSync(work, {recursive:true, force:true}); });

const ready = page => page.waitForFunction(() => window.ready);
const tells = (page, type, n = 1) => page.waitForFunction(([type,n]) => window.events.filter(e=>e.outcome.type===type).length >= n, [type,n], {timeout:7000}).catch(async error=>{error.message+=' '+JSON.stringify(await page.evaluate(()=>({ready:window.adapter?.keeper?.ready,failed:window.adapter?.keeper?.readFailed,owner:window.adapter?.owner,fence:window.adapter?.keeper?.fence,operations:window.operations,events:window.events,sends:window.adapter?.keeper?.inputs?.map(i=>i.record?.id),calls:window.adapter?.keeper?.calls?.size})));throw error;});
const wait = (page, condition) => page.waitForFunction(condition, null, {timeout:7000});
async function visit(run, {seed='', init, initArg, mode='success', loading=false, clock=false} = {}) {
  const app = crypto.randomUUID(), state = {mode, requests:[], held:[]};
  cases.set(app, state);
  const context = await browser.newContext();
  context.setDefaultTimeout(5000);
  try {
    if (init) await context.addInitScript(init,initArg);
    let opened=0;
    const open = async () => {
      const page = await context.newPage();
      if(initArg==='hidden'&&opened++)await page.addInitScript(()=>Object.defineProperty(document,'visibilityState',{get:()=> 'hidden',configurable:true}));
      if(clock)await page.clock.install();
      await page.goto(origin+'/?app='+app+'&seed='+seed);
      await ready(page);
      if(!loading)await wait(page,()=>window.snapshot||window.adapter.keeper.ready||window.adapter.keeper.readFailed||window.adapter.unavailable||!navigator.locks||!window.adapter.channel);
      return page;
    };
    await run(await open(), state, open);
  } finally {
    state.held.forEach(res=>res.destroy());
    await context.close();
    cases.delete(app);
  }
}

test('a successful request leaves after strict storage and its answer survives reload', () => visit(async (page,state) => {
  const id = await page.evaluate(()=>window.send());
  await tells(page,'Done');
  await wait(page,()=>window.operations[0]?.record.seen);
  assert.equal(state.requests.length,1);
  assert.equal(state.requests[0].id,id);
  assert.match(id,/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-/);
  await page.reload(); await ready(page);
  await wait(page,()=>window.operations[0]?.state==='Done');
  assert.equal(JSON.parse(JSON.parse(await page.evaluate(()=>window.operations[0].record.answer)).body).id,'receipt');
  assert.equal(state.requests.length,1);
  assert.deepEqual(await page.evaluate(()=>window.events),[]);
}), 15000);


async function savedRequest(page,state) {
  const id = await page.evaluate(()=>window.send());
  await wait(page,()=>window.operations[0]?.state==='Checking'&&window.adapter.keeper.calls.size===0);
  state.mode='success';
  await page.goto(page.url()+'&version=new');await ready(page);
  await tells(page,'Done');
  assert.ok(state.requests.length>=2);
  assert.ok(state.requests.every(r=>r.id===id&&r.path.includes('/buy/old/')),'the saved request survives a source update');
}
test('a lost reply repeats the same id and saved request after a source update',()=>visit(savedRequest,{mode:'lost'}),15000);

for (const mode of ['lost','hold']) test('reload takes the records again while '+mode,()=>visit(async(page,state)=>{
  const id=await page.evaluate(()=>window.send());
  await wait(page,()=>window.starts.length===1);
  if(mode==='lost')await wait(page,()=>window.operations[0]?.state==='Checking');
  state.mode='success';
  await page.reload();await ready(page);await tells(page,'Done');
  assert.ok(state.requests.length>=2);
  assert.ok(state.requests.every(r=>r.id===id));
},{mode}),15000);

test('reload while waiting preserves the unsent record',()=>visit(async(page,state)=>{
  await page.evaluate(()=>Object.defineProperty(navigator,'onLine',{value:false,configurable:true}));
  const id=await page.evaluate(()=>window.send());
  await wait(page,()=>window.operations[0]?.record.attempts===1&&window.operations[0]?.state==='Waiting');
  assert.equal(state.requests.length,0);
  await page.reload();await ready(page);await tells(page,'Done');
  assert.deepEqual(state.requests.map(r=>r.id),[id]);
}),15000);

async function twoTabs(page,state,open) {
  const other=await open();
  const ids=await Promise.all([page.evaluate(()=>window.send()),other.evaluate(()=>window.send())]);
  await Promise.all([wait(page,()=>window.operations.length>0&&window.adapter.keeper.inputs.filter(i=>i.type==='Send').length===0),wait(other,()=>window.operations.length>0&&window.adapter.keeper.inputs.filter(i=>i.type==='Send').length===0)]);
  state.mode='success';state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
  await Promise.all([wait(page,()=>window.operations.at(-1)?.state==='Done'),wait(other,()=>window.operations.at(-1)?.state==='Done')]);
  const sent=new Set(state.requests.map(r=>r.id));assert.ok(sent.size>=1&&sent.size<=2);
  assert.ok([...sent].every(id=>ids.includes(id)));
  assert.equal(await page.evaluate(()=>window.operations.at(-1).record.id),await other.evaluate(()=>window.operations.at(-1).record.id));
}
test('two simultaneous presses settle under D4 without an orphaned send',()=>visit(twoTabs,{mode:'hold'}),15000);

test('closing the holder lets a waiting tab resume the same operation',()=>visit(async(page,state,open)=>{
  const other=await open();await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  const id=state.requests[0].id;state.mode='success';await page.close();
  await tells(other,'Done');assert.ok(state.requests.length>=2);assert.ok(state.requests.every(r=>r.id===id));
},{mode:'hold'}),15000);

for(const storage of ['indexedDB','locks','legacy','rejected-lock','durability'])test('refused '+storage+' sends nothing',()=>visit(async(page,state)=>{
  await page.evaluate(()=>window.send());await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');
  assert.equal(state.requests.length,0);
},{initArg:storage,init:storage=>{
  if(storage==='indexedDB')Object.defineProperty(window,'indexedDB',{value:undefined});
  else if(storage==='locks')Object.defineProperty(navigator,'locks',{value:undefined});
  else if(storage==='legacy'){Object.defineProperty(navigator,'locks',{value:undefined});Object.defineProperty(window,'BroadcastChannel',{value:undefined});}
  else if(storage==='rejected-lock')Object.defineProperty(navigator,'locks',{value:{request:()=>Promise.reject(Error('lock refused'))}});
  else {const original=IDBDatabase.prototype.transaction;IDBDatabase.prototype.transaction=function(name,mode){return original.call(this,name,mode,{durability:'default'});};}
}}),15000);

for(const value of [false,true])test('closes returns '+(value?'a result':'none'),()=>visit(async(page,state)=>{
  await page.clock.install();state.closeValue=value;
  await page.evaluate(()=>window.send({keep:100}));
  await wait(page,()=>window.operations[0]?.state==='Checking');
  await page.clock.fastForward(1100);await tells(page,value?'Done':'Failed');
  assert.ok(state.requests.some(r=>r.path.startsWith('/close/')));
},{mode:'lost'}),15000);

test('another owner sees and sends nothing; the returning owner sees the answer',()=>visit(async(page,state)=>{
  await page.evaluate(()=>{window.setOwner('one');window.send();});
  await wait(page,()=>window.starts.length===1);
  await page.evaluate(()=>window.setOwner('two'));
  await wait(page,()=>window.operations.length===0);
  state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
  await wait(page,()=>window.adapter.keeper.calls.size===0&&window.adapter.keeper.transactions.size===0);
  assert.equal(await page.evaluate(()=>window.events.length),0);
  await page.evaluate(()=>window.setOwner(''));
  assert.equal(await page.evaluate(()=>window.operations.length),0);
  state.mode='success';await page.evaluate(()=>window.setOwner('one'));await tells(page,'Done');
  assert.equal(state.requests.length,1);
},{mode:'hold'}),15000);

test('none during an attempt closes it before another send',()=>visit(async(page,state)=>{
  const first=await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  await page.evaluate(()=>{window.forget();window.send();});
  await wait(page,()=>window.operations[0]?.state==='Closing');
  state.mode='lost';state.held.splice(0).forEach(res=>res.destroy());await tells(page,'Failed');
  state.mode='success';await page.evaluate(()=>window.send());await tells(page,'Done');
  assert.equal(new Set(state.requests.filter(r=>r.path.startsWith('/buy/')).map(r=>r.id)).size,2);
  assert.equal(state.requests[0].id,first);
},{mode:'hold'}),15000);

function transactions() {
  window.inTransaction=0;window.pumps=0;window.holdWrites=false;window.holdRemoves=false;window.aborts=0;window.acknowledged=0;
  const transaction=IDBDatabase.prototype.transaction,put=IDBObjectStore.prototype.put,del=IDBObjectStore.prototype.delete;
  IDBDatabase.prototype.transaction=function(...args){
    const tx=transaction.apply(this,args);if(args[1]!=='readwrite')return tx;
    window.inTransaction++;window.durabilities?.push(tx.durability);
    const end=()=>window.inTransaction--;
    tx.addEventListener('complete',end);tx.addEventListener('abort',end);
    if(window.holdWrites){const pump=()=>{window.pumps++;if(window.holdWrites)tx.objectStore('records').get('_held').onsuccess=pump;};pump();}
    return tx;
  };
  IDBObjectStore.prototype.put=function(value,...args){
    const result=put.call(this,value,...args);
    if(window.decode?.(value)?.seen){
      this.transaction.addEventListener('complete',()=>window.acknowledged++);
      const store=this,pump=()=>{window.pumps++;if(window.holdAcknowledgement)store.get('_held').onsuccess=pump;};
      if(window.holdAcknowledgement)pump();
    }
    if(window.abortFailure&&window.decode?.(value)?.phase==='Failed'){window.aborts++;this.transaction.abort();}
    return result;
  };
  IDBObjectStore.prototype.delete=function(...args){
    const result=del.apply(this,args);
    if(window.holdRemoves){const store=this,pump=()=>{window.pumps++;if(window.holdRemoves)store.get('_held').onsuccess=pump;};pump();}
    return result;
  };
}
async function durable(page,state) {
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{window.holdWrites=true;window.send();});
  await wait(page,()=>window.pumps>20);
  assert.equal(await page.evaluate(()=>window.starts.length),0,'no fetch before transaction completion');
  await page.evaluate(()=>window.holdWrites=false);await tells(page,'Done');
  assert.ok((await page.evaluate(()=>window.durabilities)).every(d=>d==='strict'));
  assert.equal(state.requests.length,1);
}
test('fetch waits for a strict transaction to complete',()=>visit(durable,{init:transactions}),15000);
test('an aborted refused purchase is not told until its open record is removed',()=>visit(async(page,state)=>{
  await page.evaluate(()=>{window.abortFailure=true;window.holdRemoves=true;window.send();});
  await wait(page,()=>window.aborts>0&&window.pumps>20);
  assert.equal(await page.evaluate(()=>window.events.length),0);
  await page.evaluate(()=>window.holdRemoves=false);await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'purchase-refused');
  assert.equal(state.requests.length,1);
},{mode:'refuse',init:transactions}),15000);

systemLifecycle('a frozen page resumes through the lock and saved record',()=>visit(async(page,state,open)=>{
  const other=await open(),id=await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  const cdp=await page.context().newCDPSession(page);
  await cdp.send('Emulation.setFocusEmulationEnabled',{enabled:false});
  await page.evaluate(()=>{
    window.lifecycle=[];
    for(const type of ['freeze','resume','visibilitychange'])document.addEventListener(type,e=>window.lifecycle.push([e.type,document.visibilityState]));
  });
  state.mode='success';await other.bringToFront();
  await cdp.send('Page.setWebLifecycleState',{state:'frozen'});
  try{await tells(other,'Done');}finally{await cdp.send('Page.setWebLifecycleState',{state:'active'});}
  await page.bringToFront();await wait(page,()=>window.operations[0]?.state==='Done');
  assert.ok(state.requests.every(r=>r.id===id));
  assert.ok(await page.evaluate(()=>window.lifecycle.some(([type])=>type==='freeze')),'the browser delivers a system freeze event');
},{mode:'hold'}),15000);

systemLifecycle('a page restored from history takes the lock and records again',()=>visit(async(page,state)=>{
  const cdp=await page.context().newCDPSession(page),missed=[];
  cdp.on('Page.backForwardCacheNotUsed',e=>missed.push(e));
  await cdp.send('Page.enable');
  await cdp.send('Emulation.setFocusEmulationEnabled',{enabled:false});
  await page.evaluate(()=>addEventListener('pageshow',e=>window.restored=e.persisted));
  const id=await page.evaluate(()=>window.send());await tells(page,'Done');await wait(page,()=>window.operations[0]?.record.seen);
  await page.goto(origin+'/away');await page.goBack({waitUntil:'commit'});await ready(page);await wait(page,()=>window.adapter.keeper.ready&&window.operations[0]?.state==='Done');
  assert.equal(await page.evaluate(()=>window.restored),true,'the browser restores the cached document: '+JSON.stringify(missed));
  assert.ok(state.requests.every(r=>r.id===id));
}),15000);

for(const type of ['freeze','pagehide'])test(type+' releases the lock and restoration reads storage',()=>visit(async(page,state,open)=>{
  const other=await open();const id=await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  state.mode='success';
  await page.evaluate(type=>{
    if(type==='freeze')document.dispatchEvent(new Event('freeze'));
    else dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  },type);
  await tells(other,'Done');
  await page.evaluate(type=>{
    if(type==='freeze')document.dispatchEvent(new Event('resume'));
    else dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}));
  },type);
  await wait(page,()=>window.operations[0]?.state==='Done');
  assert.ok(state.requests.every(r=>r.id===id));
},{mode:'hold'}),15000);

test('a source without a timeout ends its attempt after sixty seconds',()=>visit(async(page)=>{
  await page.clock.install();await page.evaluate(()=>window.send());await wait(page,()=>window.adapter.keeper.calls.size===1);
  await page.clock.fastForward(60001);await wait(page,()=>window.adapter.keeper.calls.size===0);
  assert.equal(await page.evaluate(()=>window.operations[0].state),'Checking');
  assert.equal(await page.evaluate(()=>window.events.length),0);
},{mode:'hold'}),15000);

test('a successful body of the wrong type is lost',()=>visit(async(page)=>{
  await page.evaluate(()=>window.send());await wait(page,()=>window.operations[0]?.state==='Checking'&&window.adapter.keeper.calls.size===0);
  assert.equal(await page.evaluate(()=>window.events.length),0);
},{mode:'bad'}),15000);

test('the status table classifies the end independently of its failure code',async()=>{
  for(const status of [301,302,307,401,403,422,408,409,425,429,500,504])await visit(async(page,state)=>{
    state.status=status;await page.evaluate(()=>window.send());
    if([401,403,422].includes(status)){
      await tells(page,'Failed');assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'purchase-refused');
    }else{
      await wait(page,()=>window.operations[0]?.state==='Checking'&&window.adapter.keeper.calls.size===0);
      assert.equal(await page.evaluate(()=>window.events.length),0);
    }
  },{mode:'status'});
},15000);

for(const [seed,run,options,pattern]of [
  ['early',durable,{init:transactions},/no fetch before transaction/],
  ['rebuilt',savedRequest,{mode:'lost'},/saved request survives/],
])test('the seeded '+seed+' fault is caught',()=>visit(async(...args)=>{
  await assert.rejects(run(...args),pattern);
},{...options,seed}),20000);

for(const base of ['release-page','release-routed','dev-page','dev-routed'])for(const suffix of ['','-auth','-queue']) {
const kind=base+suffix;
test('generated '+kind+' uses ordinary mutation paths',async()=>{
  const state={mode:'success',requests:[],held:[],owner:'one'};cases.set('generated',state);
  const context=await browser.newContext();
  context.setDefaultTimeout(5000);
  try{
    const page=await context.newPage(),errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.goto(origin+'/?generated='+kind);
    if(suffix==='-auth')await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
    await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
    await page.getByTestId('buy').click();
    await page.getByTestId('message').filter({hasText:'done'}).waitFor();
    assert.equal(await page.getByTestId('answer').textContent(),'receipt');
    assert.equal(await page.getByTestId('pending').textContent(),'idle');
    assert.equal(await page.getByTestId('id').textContent(),'');
    assert.equal(await page.getByTestId('phase').textContent(),'');
    await page.getByTestId('stock').filter({hasText:'6'}).waitFor();
    assert.equal(state.stockReads,2,'success refreshes its resource');
    assert.equal(state.requests.length,1);assert.deepEqual(errors,[]);
  }finally{await context.close();cases.delete('generated');}
},15000);
}

test('an authenticated page saves an attempt across sign-out and the same person returning',async()=>{
  const state={mode:'hold',requests:[],held:[],owner:'one'};cases.set('generated',state);
  const context=await browser.newContext();
  context.setDefaultTimeout(5000);
  try{
    const page=await context.newPage();await page.goto(origin+'/?generated=release-routed-auth');
    await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
    await page.getByTestId('buy').click();await page.getByTestId('phase').filter({hasText:'sending'}).waitFor();
    await page.getByTestId('sign-out').click();
    await page.waitForFunction(()=>document.querySelector('[data-testid=subject]')?.textContent==='');
    assert.equal(await page.getByTestId('id').textContent(),'');
    state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
    state.nextOwner='two';
    await page.getByTestId('sign-in').click();
    await page.getByTestId('subject').filter({hasText:'two'}).waitFor();
    assert.equal(await page.getByTestId('id').textContent(),'');
    assert.equal(await page.getByTestId('answer').textContent(),'');
    assert.equal(state.requests.length,1);
    await page.getByTestId('sign-out').click();
    await page.waitForFunction(()=>document.querySelector('[data-testid=subject]').textContent==='');
    state.mode='success';state.nextOwner='one';await page.getByTestId('sign-in').click();
    await page.getByTestId('message').filter({hasText:'done'}).waitFor();
    assert.equal(await page.getByTestId('answer').textContent(),'receipt');
    assert.equal(state.requests.length,1);
  }finally{state.held.forEach(res=>res.destroy());await context.close();cases.delete('generated');}
},15000);

async function generated(kind, state, run, init) {
  cases.set('generated',{requests:[],held:[],owner:'one',...state});
  const context=await browser.newContext();context.setDefaultTimeout(5000);
  try{
    if(init)await context.addInitScript(init);
    const page=await context.newPage(),errors=[];page.on('pageerror',error=>errors.push(error.message));
    await page.goto(origin+'/?generated='+kind);assert.deepEqual(errors,[],'the page executes');
    await run(page,cases.get('generated'));
    assert.deepEqual(errors,[]);
  }finally{
    cases.get('generated').held.forEach(res=>res.destroy());await context.close();cases.delete('generated');
  }
}

test('an authenticated app keeps an anonymous operation after confirming sign-out',()=>generated('release-page-auth',{mode:'success',owner:''},async(page,state)=>{
  await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
  await page.getByTestId('buy').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  assert.equal(await page.getByTestId('subject').textContent(),'');
  assert.equal(await page.getByTestId('answer').textContent(),'receipt');
  assert.equal(state.requests.length,1);
}),15000);

for(const kind of ['release-routed-visit','dev-routed-visit'])test(kind+' keeps mutations beside retained visit state',()=>generated(kind,{mode:'success'},async(page)=>{
  await page.getByTestId('draft').fill('remembered');await page.getByTestId('buy').click();
  await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  await page.reload({waitUntil:'domcontentloaded'});
  await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  assert.equal(await page.getByTestId('draft').inputValue(),'remembered');
}),15000);

test('sign-out hides a send whose first transaction is still open',()=>generated('release-page-auth',{mode:'success'},async(page,state)=>{
  await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
  await page.evaluate(()=>window.holdWrites=true);await page.getByTestId('buy').click();
  await wait(page,()=>window.pumps>20);
  await page.getByTestId('sign-out').click();
  await page.waitForFunction(()=>document.querySelector('[data-testid=subject]').textContent==='');
  assert.equal(await page.getByTestId('pending').textContent(),'idle');
  assert.equal(await page.getByTestId('id').textContent(),'');assert.equal(state.requests.length,0);
  await page.evaluate(()=>window.holdWrites=false);
  await page.getByTestId('sign-in').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  assert.equal(state.requests.length,1);
},transactions),15000);

test('account freeze yields its lease and resume confirms the account',()=>generated('release-page-auth',{mode:'success'},async(page)=>{
  await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
  const other=await page.context().newPage();await other.goto(origin+'/?generated=release-page-auth');
  await other.getByTestId('subject').filter({hasText:'one'}).waitFor();
  await page.evaluate(()=>{window.holdAuthMessages=true;document.dispatchEvent(new Event('freeze'));});
  const signedOut=other.waitForResponse(origin+'/auth/sign-out');
  await other.getByTestId('sign-out').click();await signedOut;
  const confirmed=page.waitForResponse(origin+'/auth/session');
  await page.evaluate(()=>{window.holdAuthMessages=false;document.dispatchEvent(new Event('resume'));});
  await confirmed;await page.waitForFunction(()=>document.querySelector('[data-testid=subject]').textContent==='');
},()=>{
  const Base=BroadcastChannel;
  window.BroadcastChannel=class extends Base {
    set onmessage(callback){
      this.listener=callback;
      super.onmessage=event=>{if(!this.name.startsWith('exact-auth:')||!window.holdAuthMessages)callback?.call(this,event);};
    }
    get onmessage(){return this.listener;}
  };
}),15000);

test('Lost runs no handler but reads the resources again, and none forgets it',()=>generated('release-page-lost',{mode:'lost'},async(page,state)=>{
  await page.clock.install();await page.getByTestId('buy').click();
  await page.getByTestId('phase').filter({hasText:'checking'}).waitFor();
  state.stock=6;
  await page.clock.fastForward(1100);await page.getByTestId('phase').filter({hasText:'lost'}).waitFor();
  await page.getByTestId('stock').filter({hasText:'6'}).waitFor({timeout:5000});
  assert.equal(await page.getByTestId('message').textContent(),'');
  assert.equal(await page.getByTestId('pending').textContent(),'idle');
  assert.equal(await page.getByTestId('answer').textContent(),'');
  await page.getByTestId('forget').click();
  await page.waitForFunction(()=>document.querySelector('[data-testid=id]').textContent==='');
}),15000);

for(const closeValue of [false,true])test('closing selects '+(closeValue?'a result':'none')+' through its saved pointer',()=>generated('release-page-pointer',{mode:'lost',wrapped:true,closeValue},async(page)=>{
  await page.clock.install();await page.getByTestId('buy').click();
  await page.getByTestId('phase').filter({hasText:'checking'}).waitFor();
  await page.clock.fastForward(1100);
  await page.getByTestId('message').filter({hasText:closeValue?'done':'closed'}).waitFor();
}),15000);

test('a source update keeps the saved reply pointer',()=>generated('release-page-pointer',{mode:'lost',wrapped:true},async(page,state)=>{
  await page.getByTestId('buy').click();await page.getByTestId('phase').filter({hasText:'checking'}).waitFor();
  const [record]=await records(page);state.mode='success';
  await page.goto(origin+'/?generated=release-page');
  await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  assert.equal(await page.getByTestId('id').textContent(),'');
}),15000);

for(const refused of ['storage','purchase'])test('the ordinary on failed path handles '+refused,()=>generated('dev-page',{mode:refused==='purchase'?'refuse':'success'},async(page,state)=>{
  await page.getByTestId('buy').click();
  await page.getByTestId('message').filter({hasText:refused==='storage'?'storage':'error'}).waitFor();
  assert.equal(await page.getByTestId('pending').textContent(),'idle');
  assert.equal(state.requests.length,refused==='storage'?0:1);
},refused==='storage'?()=>Object.defineProperty(window,'indexedDB',{value:undefined}):undefined),15000);

test('a queue shows its first open operation and then its last answer',()=>generated('release-page-queue',{mode:'hold'},async(page,state)=>{
  await page.getByTestId('buy').click();await page.getByTestId('phase').filter({hasText:'sending'}).waitFor();
  const first=await page.getByTestId('id').textContent();await page.getByTestId('buy').click();
  const keys=await page.evaluate(()=>new Promise((resolve,reject)=>{
    const open=indexedDB.open('exact-kept:test.kept');
    open.onsuccess=()=>{const db=open.result,tx=db.transaction('records'),keys=tx.objectStore('records').getAllKeys();tx.oncomplete=()=>{db.close();resolve(keys.result);};tx.onabort=()=>reject(tx.error);};
  }));
  assert.equal(keys.length,2);const second=keys.find(id=>id!==first);
  assert.equal(await page.getByTestId('id').textContent(),first);assert.equal(state.requests.length,1);
  state.held.splice(0).forEach(res=>res.end('{"id":"first"}'));
  await page.waitForFunction(id=>document.querySelector('[data-testid=id]').textContent===id,second);
  await page.getByTestId('phase').filter({hasText:'sending'}).waitFor();
  assert.equal(await page.getByTestId('pending').textContent(),'pending');
  state.held.splice(0).forEach(res=>res.end('{"id":"second"}'));
  await page.getByTestId('answer').filter({hasText:'second'}).waitFor();
  assert.equal(await page.getByTestId('id').textContent(),'');
  assert.equal(await page.getByTestId('pending').textContent(),'idle');
}),15000);

const records=page=>page.evaluate(()=>new Promise((resolve,reject)=>{
  const open=indexedDB.open('exact-kept:test.kept');
  open.onsuccess=()=>{const db=open.result,tx=db.transaction('records'),all=tx.objectStore('records').getAll();tx.oncomplete=()=>{db.close();resolve(all.result);};tx.onabort=()=>reject(tx.error);};
})).then(all=>all.map(decode));

test('restoration replays an answer whose turn acknowledgement did not commit',()=>generated('dev-page',{mode:'success'},async(page)=>{
  await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
  await page.evaluate(async()=>{window.decode=(await import('/kept.js')).decode;window.holdAcknowledgement=true;});
  await page.getByTestId('buy').click();await page.getByTestId('stock').filter({hasText:'6'}).waitFor();
  await wait(page,()=>window.pumps>20);
  const before=await page.evaluate(()=>document.body.exact.deliveries.length);
  await page.evaluate(()=>{
    dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
    window.holdAcknowledgement=false;
    dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}));
  });
  await wait(page,()=>window.acknowledged===1);
  assert.ok(await page.evaluate(()=>document.body.exact.deliveries.length)>before,'the restored machine tells the answer again');
},transactions),15000);
for(const kind of ['release-page-bare','release-routed-auth','dev-page-bare'])for(const phase of ['waiting','sending','done'])test(kind+' reloads while '+phase,()=>generated(kind,{mode:phase==='sending'?'hold':'success'},async(page,state)=>{
  if(kind.includes('auth'))await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
  if(phase==='waiting')await page.evaluate(()=>Object.defineProperty(navigator,'onLine',{value:false,configurable:true}));
  await page.getByTestId('buy').click();
  if(phase==='done')await wait(page,()=>document.querySelector('[data-testid=answer]')?.textContent==='receipt'&&document.querySelector('[data-testid=pending]')?.textContent==='idle');
  else await page.getByTestId('phase').filter({hasText:phase}).waitFor();
  const [stored]=await records(page),id=stored.id;
  if(phase==='done')assert.equal(stored.seen,true);
  state.mode='success';await page.reload({waitUntil:'domcontentloaded'});
  await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  assert.equal(await page.getByTestId('id').textContent(),'');
  assert.ok(state.requests.every(r=>r.id===id));
  if(phase==='done')assert.equal(state.requests.length,1);
}),15000);


test('every explicit record transaction is strict, including the launch barrier',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  assert.ok((await page.evaluate(()=>window.storeTransactions)).length>0);
  assert.ok((await page.evaluate(()=>window.storeTransactions)).every(t=>t.durability==='strict'));
},{init:()=>{
  window.storeTransactions=[];const base=IDBDatabase.prototype.transaction;
  IDBDatabase.prototype.transaction=function(...args){const tx=base.apply(this,args);window.storeTransactions.push({mode:args[1],durability:tx.durability});return tx;};
}}),15000);

test('an unreadable store blocks launch and sends, then retries the whole read',()=>visit(async(page,state)=>{
  await page.evaluate(()=>window.send());await tells(page,'Done');
  await wait(page,()=>window.operations[0]?.record.seen&&window.adapter.keeper.transactions.size===0);
  await page.evaluate(()=>{window.adapter.suspend();window.blockReads=true;window.adapter.resume();});
  await wait(page,()=>window.readAborts>0);
  assert.equal(await page.evaluate(()=>window.adapter.keeper.ready),false,'a failed read is not an empty store');
  await page.evaluate(()=>window.send());await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events.at(-1).outcome.failure.code),'storage');
  assert.equal(state.requests.length,1);
  await page.evaluate(()=>window.blockReads=false);
  await wait(page,()=>window.adapter.keeper.ready&&window.operations[0]?.state==='Done');
  assert.equal(state.requests.length,1);
},{init:()=>{
  window.readAborts=0;const base=IDBObjectStore.prototype.getAll;
  IDBObjectStore.prototype.getAll=function(...args){const request=base.apply(this,args);if(window.blockReads){window.readAborts++;this.transaction.abort();}return request;};
}}),15000);

test('an aborted first save can remove without a store and tells storage',()=>visit(async(page,state)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{window.failFirstSave=true;window.send();});await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');
  assert.equal(state.requests.length,0);
},{init:()=>{
  const base=IDBObjectStore.prototype.put,transaction=IDBDatabase.prototype.transaction;
  IDBObjectStore.prototype.put=function(...args){const request=base.apply(this,args);if(window.failFirstSave){window.failFirstSave=false;window.noStore=true;this.transaction.abort();}return request;};
  IDBDatabase.prototype.transaction=function(...args){if(window.noStore)throw Error('storage refused');return transaction.apply(this,args);};
}}),15000);

test('Told contains only the id after the app turn inputs and before its owner',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{
    const adapter=window.adapter,step=adapter.keeper.machine.step.bind(adapter.keeper.machine);window.inputs=[];
    adapter.keeper.machine.step=(input,random)=>{window.inputs.push(input);if(input.type==='Told')window.ownerAtTold=adapter.owner;return step(input,random);};
    adapter.config.tell=(record,outcome)=>{
      window.events.push({record,outcome});window.turnStarted=window.inputs.length;window.send({queue:true});window.forget();window.setOwner('two');
    };
    window.send();
  });
  await wait(page,()=>window.inputs.some(i=>i.type==='Told'));
  const inputs=await page.evaluate(()=>window.inputs),told=inputs.findIndex(i=>i.type==='Told');
  assert.deepEqual(Object.keys(inputs[told]).sort(),['id','now','type']);
  assert.deepEqual(inputs.slice(await page.evaluate(()=>window.turnStarted),told).filter(i=>['Send','Forget'].includes(i.type)).map(i=>i.type),['Send','Forget']);
  assert.equal(await page.evaluate(()=>window.ownerAtTold),'');
  await wait(page,()=>window.adapter.keeper.ready&&window.adapter.owner==='two');
}),15000);

test('an owner change before the Tell turn skips it and leaves it untold',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{
    const adapter=window.adapter,changed=adapter.config.changed;
    adapter.config.changed=ops=>{changed(ops);if(ops[0]?.state==='Done'&&!window.switched){window.switched=true;window.setOwner('two');}};
    window.send();
  });
  await wait(page,()=>window.switched&&window.adapter.keeper.transactions.size===0);
  assert.equal(await page.evaluate(()=>window.events.length),0,'the absent owner has no turn');
  await page.evaluate(()=>window.setOwner(''));await tells(page,'Done');
}),15000);

test('a nonqueued send while Tell awaits its turn still does nothing',()=>visit(async(page,state)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{
    const adapter=window.adapter,changed=adapter.config.changed;
    adapter.config.changed=ops=>{changed(ops);if(ops[0]?.state==='Done'&&!window.pressed){window.pressed=true;window.send();}};
    window.send();
  });
  await tells(page,'Done');await wait(page,()=>window.adapter.keeper.transactions.size===0&&window.adapter.keeper.calls.size===0);
  assert.equal(state.requests.length,1);assert.equal(await page.evaluate(()=>window.operations.length),1);
}),15000);

test('a Start checks the current credentials before the request leaves',()=>visit(async(page,state)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{
    const adapter=window.adapter,changed=adapter.config.changed;
    window.credentials='';adapter.config.currentOwner=()=>window.credentials;
    adapter.config.changed=ops=>{changed(ops);if(ops[0]?.record.attempts===1)window.credentials='two';};
    window.send();
  });
  await wait(page,()=>window.credentials==='two'&&window.adapter.keeper.ready&&window.adapter.keeper.calls.size===0&&window.adapter.keeper.transactions.size===0);
  assert.equal(state.requests.length,0,'old records never use new credentials');
  assert.equal(await page.evaluate(()=>window.adapter.keeper.machine.owner),'two');
}),15000);

async function closingTimeout(page,state) {
  await page.clock.install();state.holdClosing=true;
  await page.evaluate(()=>window.send({keep:1000}));
  await wait(page,()=>window.operations[0]?.state==='Checking'&&window.adapter.keeper.calls.size===0);
  await page.clock.fastForward(1100);
  await wait(page,()=>window.starts.some(s=>s.request.url.includes('/close/')));
  await page.clock.fastForward(60001);await wait(page,()=>window.adapter.keeper.calls.size===0);
  assert.equal(await page.evaluate(()=>window.operations[0].state),'Closing');
}
test('a closing call has its own default time limit',()=>visit(closingTimeout,{mode:'lost'}),15000);
test('the seeded missing closing timeout is caught',()=>visit(async(...args)=>{
  await assert.rejects(closingTimeout(...args),/Timeout/);
},{mode:'lost',seed:'closingTimeout'}),15000);

test('Wake counts elapsed time for at most a day and resume gives Time',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);await page.clock.install();
  await page.evaluate(()=>{
    const adapter=window.adapter;window.times=[];window.timerDelays=[];
    const timeout=window.setTimeout;window.setTimeout=(fn,ms,...args)=>{window.timerDelays.push(ms);return timeout(fn,ms,...args);};
    adapter.keeper.machine.step=input=>{window.times.push(input.type);return window.times.length===1?[{type:'Wake',at:Date.now()+3*86400000}]:[];};
    adapter.keeper.step({type:'Time'});
  });
  assert.equal(await page.evaluate(()=>window.timerDelays.at(-1)),86400000);
  await page.clock.setSystemTime(new Date('2020-01-01'));await page.clock.fastForward(86400001);
  await page.evaluate(()=>document.dispatchEvent(new Event('resume')));
  assert.deepEqual(await page.evaluate(()=>window.times),['Time','Time','Time']);
}),15000);

test('a refused status does not depend on reading its body',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{window.adapter.config.fetch=async()=>({status:401,text:async()=>{throw Error('cut body');}});window.send();});
  await tells(page,'Failed');assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'purchase-refused');
}),15000);

for(const fault of ['cut','large'])test('a 2xx '+fault+' body is Lost',()=>visit(async(page)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(fault=>{
    window.adapter.config.fetch=async()=>({status:200,text:async()=>fault==='cut'?Promise.reject(Error('cut')):'{"id":"receipt"}',body:{getReader:()=>({read:async()=>fault==='cut'?Promise.reject(Error('cut')):{done:false,value:{length:67108865}},cancel:async()=>{}})}});
    window.send();
  },fault);
  await wait(page,()=>window.adapter.keeper.calls.size===0&&window.operations[0]?.state==='Checking');
  assert.equal(await page.evaluate(()=>window.events.length),0);
}),15000);

test('an unreadable reply awaiting delivery refreshes stock without a handler',()=>generated('release-page',{mode:'success'},async(page,state)=>{
  await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
  await page.evaluate(async()=>{window.decode=(await import('/kept.js')).decode;window.holdAcknowledgement=true;});
  await page.getByTestId('buy').click();
  await wait(page,()=>window.pumps>0);
  await page.evaluate(()=>dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true})));
  const [saved]=await records(page);
  assert.equal(saved.seen,false);
  assert.equal(saved.phase,'Done');
  // Let the first read finish before the new release takes the lock and delivers the reply.
  await page.addInitScript(()=>{
    const request=navigator.locks.request.bind(navigator.locks);
    navigator.locks.request=(...args)=>new Promise(resolve=>{window.takeLock=()=>resolve(request(...args));});
  });
  await page.goto(origin+'/?generated=release-page-type');
  await page.getByTestId('stock').filter({hasText:'6'}).waitFor();
  await wait(page,()=>!!window.takeLock);
  state.stock=5;
  await page.evaluate(()=>{window.takeLock();});
  await page.getByTestId('phase').filter({hasText:'lost'}).waitFor();
  await page.getByTestId('stock').filter({hasText:'5'}).waitFor();
  assert.equal(await page.getByTestId('message').textContent(),'');
  assert.equal(state.requests.length,1);
},transactions),15000);

for(const kind of ['release-page','release-routed'])test(kind+' keeps an unreadable saved answer as lost across an update',()=>generated(kind,{mode:'success'},async(page,state)=>{
  await page.getByTestId('buy').click();await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  const [before]=await records(page);
  await page.goto(origin+'/?generated='+kind+'-type');
  await page.getByTestId('phase').filter({hasText:'lost'}).waitFor();
  assert.equal(await page.getByTestId('id').textContent(),before.id);
  const [after]=await records(page);assert.equal(after.answer,before.answer);assert.equal(state.requests.length,1);
  await page.goto(origin+'/?generated='+kind);await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
}),15000);


async function absentRemove(page) {
  await page.evaluate(()=>window.send());await tells(page,'Done');
  await wait(page,()=>window.operations[0]?.record.seen&&window.adapter.keeper.transactions.size===0);
  await page.evaluate(()=>new Promise((resolve,reject)=>{
    const tx=window.adapter.keeper.db.transaction('records','readwrite',{durability:'strict'});
    tx.objectStore('records').delete(window.operations[0].record.id);tx.oncomplete=resolve;tx.onabort=()=>reject(tx.error);
  }));
  await page.evaluate(()=>{
    const drive=window.adapter.keeper.step.bind(window.adapter.keeper);window.removed=0;
    window.adapter.keeper.step=input=>{if(input.type==='Stored'&&input.succeeded)window.removed++;drive(input);};
    window.holdRemoves=true;window.forget();
  });
  await wait(page,()=>window.pumps>20);assert.equal(await page.evaluate(()=>window.removed),0,'no removal before strict completion');
  await page.evaluate(()=>window.holdRemoves=false);await wait(page,()=>window.removed===1);
}
test('removing an already absent record still waits for strict completion',()=>visit(absentRemove,{init:transactions}),15000);
test('the seeded early removal acknowledgement is caught',()=>visit(async(...args)=>{
  await assert.rejects(absentRemove(...args),/no removal before strict completion/);
},{init:transactions,seed:'absentRemove'}),15000);

test('a source timeout applies to Closing while its machine deadline waits',()=>visit(async(page,state)=>{
  await page.clock.install();state.holdClosing=true;
  await page.evaluate(()=>{
    const submit=window.adapter.submit.bind(window.adapter);
    window.adapter.submit=input=>{
      if(input.type==='Send')input.record.closing=JSON.stringify({...JSON.parse(input.record.closing),timeout:10000});
      submit(input);
    };
    window.send({keep:1000});
  });
  await wait(page,()=>window.operations[0]?.state==='Checking'&&window.adapter.keeper.calls.size===0);
  await page.clock.fastForward(1100);await wait(page,()=>window.starts.some(s=>s.request.url.includes('/close/')));
  await page.evaluate(()=>{window.adapter.keeper.machine.ops[0].record.close_until=Date.now()+1;});
  await page.clock.fastForward(100);await page.evaluate(()=>window.adapter.keeper.step({type:'Time'}));
  assert.equal(await page.evaluate(()=>window.operations[0].state),'Closing');assert.equal(await page.evaluate(()=>window.adapter.keeper.calls.size),1);
  await page.clock.fastForward(10000);await wait(page,()=>window.adapter.keeper.calls.size===0);await tells(page,'Lost');
},{mode:'lost'}),15000);

test('a nonqueued send made by the Tell turn reaches the machine before Told',()=>visit(async(page,state)=>{
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{
    window.adapter.config.tell=(record,outcome)=>{window.events.push({record,outcome});if(window.events.length===1)window.send();};
    window.send();
  });
  await tells(page,'Done',2);assert.equal(state.requests.length,2);
}),15000);


async function pkcePair(run) {
  return generated('release-page-pkce',{mode:'hold'},async(page,state)=>{
    await page.getByTestId('stock').filter({hasText:'7'}).waitFor();
    state.nextOwner='one';await page.getByTestId('sign-in').click();await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
    const other=await page.context().newPage();await other.goto(origin+'/?generated=release-page-pkce');
    await other.getByTestId('stock').filter({hasText:'7'}).waitFor();state.nextOwner='two';
    await other.getByTestId('sign-in').click();await other.getByTestId('subject').filter({hasText:'two'}).waitFor();
    await run(page,other,state);
  });
}
test('review 1: PKCE tabs save and send for their own people',()=>pkcePair(async(page,other,state)=>{
  const request=new Promise(resolve=>state.arrived=resolve);
  await other.getByTestId('buy').click();await other.getByTestId('phase').filter({hasText:'sending'}).waitFor();await request;
  assert.ok(state.requests.some(r=>r.authorization==='Bearer test-token-two'));
}),20000);
test('review 2: another PKCE owner cannot forget the holder order',()=>pkcePair(async(page,other,state)=>{
  const request=new Promise(resolve=>state.arrived=resolve);
  await page.getByTestId('buy').click();await page.getByTestId('phase').filter({hasText:'sending'}).waitFor();await request;
  await other.getByTestId('forget').click();await page.reload();
  await page.getByTestId('sign-in').click();await page.getByTestId('subject').filter({hasText:'two'}).waitFor();
  const all=await records(other);assert.ok(all.some(r=>r.owner==='one'&&r.phase==='Send'),'the first owner order remains open: '+JSON.stringify({all,requests:state.requests,mode:state.mode}));
}),20000);
test('review 3: an older holder never executes a newer mutation',()=>visit(async(page,state,open)=>{
  await page.evaluate(()=>{window.adapter.config.names=[];window.adapter.config.validate=()=>{throw Error('old type');};});
  const other=await open();await other.evaluate(()=>window.send());await tells(other,'Done');
  assert.equal(await page.evaluate(()=>window.starts.length),0,'the acting release sends its own request');
}),15000);
for(const event of ['close','versionchange'])test('review '+(event==='close'?'4':'8')+': '+event+' reopens the visible keeper',()=>visit(async(page)=>{
  await page.evaluate(event=>{
    const db=window.adapter.keeper.db;
    if(event==='close'){db.close();db.dispatchEvent(new Event('close'));return;}
    return new Promise((resolve,reject)=>{const open=indexedDB.open(db.name,db.version+1);open.onsuccess=()=>{open.result.close();resolve();};open.onerror=()=>reject(open.error);});
  },event);
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>window.send());await tells(page,'Done');
}),15000);
test('review 5: a hidden holder leaves the refusal for the visible acting tab',()=>visit(async(page,state,open)=>{
  const other=await open();await page.evaluate(()=>Object.defineProperty(document,'visibilityState',{get:()=> 'hidden',configurable:true}));
  state.mode='refuse';await other.evaluate(()=>window.send());await tells(other,'Failed');
  assert.equal(await page.evaluate(()=>window.events.length),0,'no app turn in the background');
}),15000);
test('review 6: an unresponsive holder cannot hold a press hostage',()=>visit(async(page,state,open)=>{
  const other=await open(),dialog=page.waitForEvent('dialog');await page.evaluate(()=>setTimeout(()=>alert('held'),0));const alert=await dialog;
  try{await other.evaluate(()=>window.send());await tells(other,'Done');}finally{await alert.dismiss();}
}),15000);
test('review 7: each kept row uses its own owner',()=>generated('release-page-owners',{mode:'success'},async(page,state)=>{
  await page.getByTestId('second').click();await page.getByTestId('second-answer').filter({hasText:'receipt'}).waitFor();assert.equal(state.requests.length,1);
}),15000);

async function fence(page,state,open) {
  await page.evaluate(()=>{window.adapter.keeper.recover=()=>{};window.send();});await wait(page,()=>window.starts.length===1);
  const before=await page.evaluate(()=>window.operations[0].record),other=await open();
  await wait(other,()=>window.adapter.keeper.ready);
  const result=await page.evaluate(record=>window.adapter.keeper.store({type:'Save',record:{...record,request:'stale writer'}}),before);
  assert.equal(result,false,'a stale fence refuses the write');
  const saved=await other.evaluate(id=>new Promise(resolve=>{
    const tx=window.adapter.keeper.db.transaction('records','readonly',{durability:'strict'}),read=tx.objectStore('records').get(id);tx.oncomplete=()=>resolve(read.result);
  }),before.id);
  assert.equal(decode(saved).request,before.request);
}
test('a former holder that wakes cannot write through the fence',()=>visit(fence,{mode:'hold'}),15000);
async function ownerLocks(page,state,open) {
  const other=await open();await page.evaluate(()=>{window.setOwner('one');window.send();});await wait(page,()=>window.starts.length===1);
  await other.evaluate(()=>{window.setOwner('two');window.send();});await wait(other,()=>window.starts.length===1);
  const count=await page.evaluate(async()=> (await navigator.locks.query()).held.filter(l=>l.name.startsWith('exact-kept:')).length);
  assert.equal(count,2,'both owners have their own lock');
}
test('owners keep independent locks',()=>visit(ownerLocks,{mode:'hold'}),15000);
async function hiddenTell(page,state) {
  await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  await page.evaluate(()=>Object.defineProperty(document,'visibilityState',{get:()=> 'hidden',configurable:true}));
  state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
  await wait(page,()=>window.adapter.keeper.calls.size===0&&window.adapter.keeper.transactions.size===0&&window.operations[0]?.record.phase==='Done');
  assert.equal(await page.evaluate(()=>window.events.length),0,'the hidden page has no turn');
  await page.evaluate(()=>{Object.defineProperty(document,'visibilityState',{get:()=> 'visible',configurable:true});document.dispatchEvent(new Event('visibilitychange'));});await tells(page,'Done');
}
test('Tell waits for the page to become visible',()=>visit(hiddenTell,{mode:'hold'}),15000);
for(const [seed,run]of [['noFence',fence],['ownerless',ownerLocks],['hiddenTell',hiddenTell]])test('the seeded '+seed+' fault is caught',()=>visit(async(...args)=>{
  await assert.rejects(run(...args),/stale fence|own lock|hidden page/);
},{mode:'hold',seed}),15000);

test('a stolen first save retries the same local Send',()=>visit(async(page,state,open)=>{
  const other=await open();const first=await page.evaluate(()=>{window.holdWrites=true;return window.send();});
  await wait(page,()=>window.pumps>20);await other.evaluate(()=>window.send());await tells(other,'Done');
  await page.evaluate(()=>window.holdWrites=false);await tells(page,'Done');
  assert.ok(state.requests.some(r=>r.id===first),'the original id reaches the server');
  assert.equal(await page.evaluate(()=>window.adapter.keeper.inputs.filter(i=>i.type==='Send').length),0);
},{init:transactions}),20000);

test('a stolen keeper cannot acknowledge the old Tell turn',()=>visit(async(page,state,open)=>{
  const other=await open();await page.evaluate(()=>{
    const drive=window.adapter.keeper.step.bind(window.adapter.keeper);window.told=0;
    window.adapter.keeper.step=input=>{if(input.type==='Told')window.told++;drive(input);};
    window.adapter.config.tell=(record,outcome)=>{window.events.push({record,outcome});return new Promise(resolve=>window.finish=resolve);};window.send();
  });
  await tells(page,'Done');await other.evaluate(()=>window.adapter.keeper.acquire(true));await tells(other,'Done');
  await page.evaluate(()=>window.finish());await wait(page,()=>!window.adapter.keeper.ready);
  assert.equal(await page.evaluate(()=>window.told),0);
}),15000);


test('the fenced schema preserves version one records and excludes unfenced readers',()=>visit(async(page)=>{
  assert.equal(await page.evaluate(()=>window.adapter.keeper.db.version),2);
  assert.equal(await page.evaluate(()=>window.adapter.keeper.db.objectStoreNames.contains('fences')),true);
  assert.equal(await page.evaluate(()=>new Promise(resolve=>{const tx=window.adapter.keeper.db.transaction('records','readonly',{durability:'strict'}),read=tx.objectStore('records').get('old');tx.oncomplete=()=>resolve(read.result);})), 'unreadable old text');
  const error=await page.evaluate(()=>new Promise(resolve=>{
    const open=indexedDB.open(window.adapter.name,1);open.onerror=()=>{open.error&&resolve(open.error.name);};open.onsuccess=()=>{open.result.close();resolve('opened');};
  }));assert.equal(error,'VersionError');
},{init:()=>{
  const name='exact-kept:'+new URL(location.href).searchParams.get('app'),open=indexedDB.open(name,1);
  open.onupgradeneeded=()=>open.result.createObjectStore('records').put('unreadable old text','old');open.onsuccess=()=>open.result.close();
}}),15000);

test('a local storage refusal waits across suspension for a visible turn',()=>visit(async(page)=>{
  await page.evaluate(()=>{
    Object.defineProperty(document,'visibilityState',{get:()=> 'hidden',configurable:true});
    window.send();document.dispatchEvent(new Event('freeze'));
  });
  assert.equal(await page.evaluate(()=>window.events.length),0);
  await page.evaluate(()=>{Object.defineProperty(document,'visibilityState',{get:()=> 'visible',configurable:true});document.dispatchEvent(new Event('resume'));});
  await tells(page,'Failed');assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');
},{init:()=>Object.defineProperty(window,'indexedDB',{value:undefined})}),15000);

test('an unsaved storage refusal waits for its owner to return',()=>visit(async(page)=>{
  await page.evaluate(()=>{window.send();window.setOwner('other');});
  assert.equal(await page.evaluate(()=>window.events.length),0);
  await page.evaluate(()=>window.setOwner(''));await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');
},{init:()=>Object.defineProperty(window,'indexedDB',{value:undefined})}),15000);

// The page submits a send whose server argument is invalid with its failure and no request.
const refuse=page=>page.evaluate(()=>window.adapter.submit({type:'Send',queue:true,failure:{code:'error',message:'no server',reason:''},
  record:{id:crypto.randomUUID(),mutation:'bought',owner:''}}));
const ends=page=>page.evaluate(()=>window.events.map(e=>e.outcome.failure?.code??e.outcome.type));
const answer=state=>{state.mode='success';state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));};
const started=async page=>{await page.evaluate(()=>window.send({queue:true}));await wait(page,()=>window.starts.length===1);};
test('a refused send is told between the sends around it',()=>visit(async(page,state)=>{
  await started(page);await refuse(page);await page.evaluate(()=>window.send({queue:true}));
  assert.deepEqual(await ends(page),[]);
  answer(state);await tells(page,'Done',2);
  assert.deepEqual(await ends(page),['Done','error','Done']);
},{mode:'hold'}),15000);
test('forgetting the queue drops a refused send that waits',()=>visit(async(page,state)=>{
  await started(page);await refuse(page);await page.evaluate(()=>window.forget());
  answer(state);await page.evaluate(()=>window.send({queue:true}));await tells(page,'Done',2);
  assert.deepEqual(await ends(page),['Done','Done']);
},{mode:'hold'}),15000);
for(const clear of ['keep','forget here','forget in another tab'])test('a reply switches owner with a queued refusal, then '+clear,()=>visit(async(page,state,open)=>{
  await started(page);await refuse(page);
  await page.evaluate(()=>{
    const adapter=window.adapter, tell=adapter.config.tell;
    window.firstKeeper=adapter.keeper;
    adapter.config.tell=(record,outcome)=>{
      tell(record,outcome);
      if(outcome.type==='Done')window.setOwner('other');
      else window.readyAtFailure=adapter.keeper.ready;
    };
  });
  answer(state);
  await wait(page,()=>window.adapter.owner==='other'&&!window.firstKeeper.ready);
  assert.deepEqual(await ends(page),['Done']);
  if(clear==='forget in another tab'){
    const other=await open();
    await wait(other,()=>window.adapter.keeper.ready&&window.operations[0]?.record.seen);
    await other.evaluate(()=>window.forget());
    await wait(other,()=>!window.adapter.keeper.disk.size);
    await other.close();
  }
  await page.evaluate(forget=>{window.setOwner('');if(forget)window.forget();},clear==='forget here');
  await wait(page,()=>window.adapter.keeper.ready&&!window.adapter.keeper.inputs.length);
  if(clear==='keep'){
    await tells(page,'Failed');
    assert.ok(await page.evaluate(()=>window.readyAtFailure),'the returning owner read the queue first');
    assert.deepEqual(await ends(page),['Done','error']);
  }else assert.deepEqual(await ends(page),['Done']);
  assert.equal(state.requests.length,1);
},{mode:'hold'}),15000);
test('a refused send releases the lock while its owner is away and is told in its turn',()=>visit(async(page,state)=>{
  await started(page);await refuse(page);await page.evaluate(()=>window.setOwner('other'));
  answer(state);
  await wait(page,()=>window.adapter.keeper.ready);
  const held=()=>page.evaluate(async()=>(await navigator.locks.query()).held.map(l=>l.name.split(':').at(-1)));
  const end=Date.now()+5000;while((await held()).includes('["bought",""]')&&Date.now()<end)await page.waitForTimeout(20);
  assert.deepEqual(await held(),['["bought","other"]']);
  assert.deepEqual(await ends(page),[]);
  const idle=await page.evaluate(()=>{
    const retired=[...window.adapter.keepers].find(k=>k.retired);
    const epoch=retired.epoch;
    dispatchEvent(new Event('resume'));
    return retired.epoch===epoch;
  });
  assert.ok(idle,'resume left the waiting owner asleep');
  await page.evaluate(()=>window.setOwner(''));await tells(page,'Failed');
  assert.deepEqual(await ends(page),['Done','error']);
},{mode:'hold'}),15000);
test('a refused send keeps its turn when the store fails under the send before it',()=>visit(async(page,state)=>{
  await started(page);await refuse(page);
  await page.evaluate(()=>{const open=IDBDatabase.prototype.transaction;
    IDBDatabase.prototype.transaction=function(){IDBDatabase.prototype.transaction=open;throw new DOMException('closing','InvalidStateError');};});
  answer(state);await wait(page,()=>window.adapter.keeper.readFailed);await refuse(page);
  await tells(page,'Failed',2);
  assert.deepEqual(await ends(page),['Done','error','error']);
},{mode:'hold'}),15000);

test('local queued actions keep their order while taking the lock',()=>visit(async(page,state,open)=>{
  const other=await open();const last=await other.evaluate(()=>{window.send({queue:true});window.forget();return window.send({queue:true});});
  await tells(other,'Done');await wait(other,()=>window.adapter.keeper.calls.size===0&&window.adapter.keeper.inputs.filter(i=>i.type==='Send').length===0);
  assert.ok(state.requests.length>0);assert.ok(state.requests.every(r=>r.id===last),'only the send after Forget leaves');
}),15000);

test('a new local queue send keeps the earlier unsaved Send after theft',()=>visit(async(page,state,open)=>{
  const other=await open();const first=await page.evaluate(()=>{window.holdWrites=true;return window.send({queue:true});});
  await wait(page,()=>window.pumps>20);await other.evaluate(()=>window.send());await tells(other,'Done');
  const next=await page.evaluate(()=>{window.holdWrites=false;return window.send({queue:true});});
  await tells(page,'Done',2);assert.ok(state.requests.some(r=>r.id===first));assert.ok(state.requests.some(r=>r.id===next));
},{init:transactions}),20000);

test('showing a waiting tab takes an open operation from a hidden holder',()=>visit(async(page,state,open)=>{
  const other=await open();const id=await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  await page.evaluate(()=>Object.defineProperty(document,'visibilityState',{get:()=> 'hidden',configurable:true}));
  state.mode='success';await other.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')));await tells(other,'Done');
  assert.ok(state.requests.every(r=>r.id===id));
},{mode:'hold'}),15000);


async function hiddenStartup(page,state,open,start='open'){
  await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  const other=await open();
  if(start==='owner')await other.evaluate(()=>{window.setOwner('other');window.setOwner('');});
  await wait(other,()=>window.adapter.keeper.ready||!!window.adapter.keeper.lock&&!(window.adapter.keeper.held&&window.adapter.keeper.loading)&&!window.adapter.keeper.taking);
  if(await other.evaluate(()=>window.adapter.keeper.ready))await wait(page,()=>!window.adapter.keeper.ready);
  assert.equal(await page.evaluate(()=>window.adapter.keeper.ready),true,'the acting holder stays active');
}
for(const start of ['open','owner'])test('second review 1: hidden '+start+' does not steal',()=>visit((...args)=>hiddenStartup(...args,start),{mode:'hold',initArg:'hidden'}),15000);

async function cancelAtLaunch(page,state,open){
  await wait(page,()=>window.adapter.keeper.ready);
  const other=await open();await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  const arrived=new Promise(resolve=>state.arrived=resolve);
  await other.evaluate(()=>window.forget());await arrived;
  assert.equal(state.requests.filter(r=>r.path.startsWith('/buy/')).length,1,'no request repeats after cancel');
  await tells(other,'Failed');
}
test('second review 2: cancellation precedes the effects of Launch',()=>visit(cancelAtLaunch,{mode:'hold'}),15000);

async function ownerTurn(page,state){
  await page.getByTestId('buy').click();await page.getByTestId('who').filter({hasText:'two'}).waitFor();
  await wait(page,()=>new Promise(resolve=>{const open=indexedDB.open('exact-kept:test.kept');open.onsuccess=()=>{const db=open.result,tx=db.transaction('records','readonly',{durability:'strict'}),all=tx.objectStore('records').getAll();tx.oncomplete=()=>{db.close();resolve(all.result.length>0);};};}));
  const saved=await records(page);assert.ok(saved.some(r=>r.owner==='one'),'the input keeps its old owner');
  await page.getByTestId('return').click();await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
}
test('second review 3: a turn submits its old owner Send before switching',()=>generated('release-page-ownerturn',{mode:'success'},ownerTurn),15000);

async function retireAttempt(page,state){
  await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  await page.evaluate(()=>window.setOwner('other'));
  state.mode='success';state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
  await page.evaluate(()=>window.setOwner(''));await tells(page,'Done');
  assert.equal(state.requests.length,1,'retirement keeps the original call');
}
test('second review 4: an old owner attempt runs to its saved end',()=>visit(retireAttempt,{mode:'hold'}),15000);

test('second review 5: a readable order survives a failed launch write',()=>visit(async(page,state)=>{
  await page.evaluate(()=>{Object.defineProperty(navigator,'onLine',{value:false,configurable:true});window.send();});
  await wait(page,()=>window.operations[0]?.state==='Waiting');const id=await page.evaluate(()=>window.operations[0].record.id);
  await page.evaluate(()=>{window.refuseWrites=true;window.adapter.suspend();window.adapter.resume();});await wait(page,()=>window.quota>0);
  assert.ok((await page.evaluate(()=>window.operations)).some(o=>o.record.id===id),'a readable order is not none');
  assert.equal(state.requests.length,0);
  await page.evaluate(()=>{window.refuseWrites=false;Object.defineProperty(navigator,'onLine',{value:true,configurable:true});});await tells(page,'Done');
},{init:quota}),15000);

test('second review 6: an IndexedDB open that never answers fails within ten seconds',()=>visit(async(page,state)=>{
  await page.evaluate(()=>window.send());await wait(page,()=>(window.adapter.keeper.held&&window.adapter.keeper.loading));
  await page.clock.fastForward(10001);await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');assert.equal(state.requests.length,0);
},{clock:true,loading:true,init:()=>{indexedDB.open=()=>({});}}),15000);

for(const end of ['finish','reload'])test('second review 7: Told waits for the deferred route turn before '+end,()=>generated('release-routed-deferred',{mode:'success'},async(page)=>{
  let unblock,blocked;const gate=new Promise(resolve=>unblock=resolve),arrived=new Promise(resolve=>blocked=resolve);
  await page.route('**/*.js',async route=>{blocked();await gate;await route.continue().catch(()=>{});});
  try{
    await page.getByTestId('buy').click();await arrived;
    const all=await records(page);assert.equal(all[0].seen,false,'the deferred turn is still untold');
    if(end==='reload'){const context=page.context();await page.close();page=await context.newPage();await page.goto(origin+'/?generated=release-routed-deferred');}
    unblock();await page.getByTestId('detail').waitFor();await wait(page,()=>document.querySelector('[data-testid=message]')?.textContent==='done');
  }finally{unblock();}
}),15000);

test('second review 8: an unconfirmed kept press refuses the cart turn',()=>generated('release-page-unconfirmed',{mode:'success'},async(page,state)=>{
  await page.getByTestId('buy').click();assert.equal(await page.getByTestId('cart').textContent(),'full','the cart turn is refused');assert.equal(state.requests.length,0);
},()=>{const fetch=window.fetch;window.fetch=(request,...args)=>String(request).includes('/auth/session')?new Promise(()=>{}):fetch(request,...args);}),15000);

async function transactionLimit(page,state,open,phase='save') {
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(phase=>{window.holdWrites=true;if(phase==='launch'){window.adapter.suspend();window.adapter.resume();}},phase);
  if(phase==='launch')await wait(page,()=>window.pumps>20);
  await page.evaluate(()=>window.send());await wait(page,()=>window.pumps>20);
  await page.clock.fastForward(10001);await tells(page,'Failed');
  assert.equal(await page.evaluate(()=>window.events[0].outcome.failure.code),'storage');assert.equal(state.requests.length,0);
}
for(const phase of ['launch','save'])test('second review 6: a hung '+phase+' transaction has a ten second limit',()=>visit((...args)=>transactionLimit(...args,phase),{clock:true,init:transactions}),15000);
test('the seeded missing transaction bound is caught',()=>visit(async(...args)=>{
  await assert.rejects(transactionLimit(...args),/Timeout/);
},{clock:true,init:transactions,seed:'unboundedTransaction'}),15000);
for(const [seed,run]of [['launchFirst',cancelAtLaunch],['retiredAbort',retireAttempt]])test('the seeded '+seed+' fault is caught',()=>visit(async(...args)=>{
  await assert.rejects(run(...args),/no request repeats|retirement keeps/);
},{mode:'hold',seed}),15000);
test('the seeded hidden startup steal is caught',()=>visit(async(...args)=>{
  await args[0].evaluate(()=>{
    const hear=window.adapter.hear.bind(window.adapter);
    window.adapter.hear=data=>hear({...data,hidden:false});
    window.adapter.keeper.recover=()=>window.adapter.keeper.stop();
  });
  await assert.rejects(hiddenStartup(...args),/acting holder stays active/);
},{mode:'hold',seed:'hiddenSteal',initArg:'hidden'}),15000);
test('the seeded owner before inputs is caught',()=>generated('release-page-ownerturn',{mode:'success',seed:'ownerFirst'},async(...args)=>{
  await assert.rejects(ownerTurn(...args),/input keeps its old owner|Timeout/);
}),15000);

test('a PKCE attempt saves its answer after sign-out',()=>generated('release-page-pkce',{mode:'hold'},async(page,state)=>{
  await page.getByTestId('stock').filter({hasText:'7'}).waitFor();state.nextOwner='one';
  await page.getByTestId('sign-in').click();await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
  const request=new Promise(resolve=>state.arrived=resolve);await page.getByTestId('buy').click();await request;
  await page.getByTestId('sign-out').click();await wait(page,()=>document.querySelector('[data-testid=subject]')?.textContent==='');
  state.held.splice(0).forEach(res=>res.end('{"id":"receipt"}'));
  await wait(page,()=>new Promise(resolve=>{const open=indexedDB.open('exact-kept:test.kept');open.onsuccess=()=>{const db=open.result,tx=db.transaction('records','readonly',{durability:'strict'}),all=tx.objectStore('records').getAll();tx.oncomplete=()=>{db.close();resolve(all.result.some(text=>text.includes('Done')));};};}));
  assert.equal((await records(page))[0].phase,'Done');
  state.mode='success';await page.getByTestId('sign-in').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  assert.equal(state.requests.length,1);
}),20000);

async function launchLimit(page,state) {
  await wait(page,()=>window.adapter.keeper.ready);
  await page.evaluate(()=>{window.delayOpen=true;window.holdWrites=true;window.adapter.keeper.acquire(true);window.send();});
  await wait(page,()=>window.openDelayed);
  await page.clock.fastForward(6001);await wait(page,()=>window.pumps>20);
  await page.clock.fastForward(4000);
  assert.equal(await page.evaluate(()=>window.events[0]?.outcome.failure.code),'storage','the launch ends within ten seconds');
  assert.equal(state.requests.length,0);
}
function slowOpen() {
  const open=indexedDB.open;
  indexedDB.open=function(...args){
    const request=open.apply(this,args);
    return new Proxy(request,{
      get(target,key){return Reflect.get(target,key,target);},
      set(target,key,value){
        if(key==='onsuccess'&&window.delayOpen)target[key]=event=>{window.openDelayed=true;setTimeout(()=>value(event),6000);};
        else target[key]=value;
        return true;
      }
    });
  };
}
test('the whole launch has one ten second bound',()=>visit(launchLimit,{clock:true,init:new Function('('+transactions.toString()+')();('+slowOpen.toString()+')();')}),15000);
test('the seeded missing whole-launch bound is caught',()=>visit(async(...args)=>{
  await assert.rejects(launchLimit(...args),/launch ends within ten seconds/);
},{clock:true,init:new Function('('+transactions.toString()+')();('+slowOpen.toString()+')();'),seed:'unboundedLaunch'}),15000);

test('a cancel survives a launch write refusal',()=>visit(async(page,state,open)=>{
  const other=await open();await page.evaluate(()=>window.send());await wait(page,()=>window.starts.length===1);
  await other.evaluate(()=>{window.refuseWrites=true;window.forget();});await wait(other,()=>window.quota>0);
  assert.equal(state.requests.filter(r=>r.path.startsWith('/buy/')).length,1);
  await other.evaluate(()=>window.refuseWrites=false);await tells(other,'Failed');
  assert.equal(state.requests.filter(r=>r.path.startsWith('/buy/')).length,1);
},{mode:'hold',init:quota}),15000);

async function unwritableLock(page) {
  await page.evaluate(()=>{Object.defineProperty(navigator,'onLine',{value:false,configurable:true});window.send();});
  await wait(page,()=>window.operations[0]?.state==='Waiting');
  await page.evaluate(()=>{window.refuseWrites=true;window.adapter.suspend();window.adapter.resume();});
  await wait(page,()=>window.adapter.keeper.readFailed);
  const held=await page.evaluate(async()=> (await navigator.locks.query()).held.filter(l=>l.name.startsWith('exact-kept:')).length);
  assert.equal(held,1,'the unwritable keeper holds the lock');
}
function quota() {
  window.quota=0;const put=IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put=function(...args){if(window.refuseWrites){window.quota++;throw new DOMException('full','QuotaExceededError');}return put.apply(this,args);};
}
test('a readable but unwritable launch holds its lock',()=>visit(unwritableLock,{clock:true,init:quota}),15000);
test('the seeded release during a failed launch is caught',()=>visit(async(...args)=>{
  await assert.rejects(unwritableLock(...args),/unwritable keeper holds the lock/);
},{clock:true,init:quota,seed:'releaseOnFailure'}),15000);

async function newerAfterRemoval(page,state,open) {
  const other=await open();await page.evaluate(()=>window.send());await tells(page,'Done');
  await wait(page,()=>window.operations[0].record.seen&&window.adapter.keeper.transactions.size===0);
  await page.evaluate(()=>{
    const keeper=window.adapter.keeper,store=keeper.store.bind(keeper);
    keeper.recover=()=>keeper.stop();
    keeper.store=async effect=>{
      const result=await store(effect);
      if(effect.type==='Remove'&&!window.absent){window.absent=true;return new Promise(resolve=>window.finishRemoval=()=>resolve(result));}
      return result;
    };
    window.forget();
  });
  await wait(page,()=>window.absent);
  const next=await other.evaluate(()=>window.send());await tells(other,'Done');
  await wait(other,()=>window.operations[0]?.record.seen&&window.adapter.keeper.transactions.size===0);
  await page.evaluate(()=>window.adapter.keeper.acquire(true));
  await wait(page,()=>window.adapter.keeper.ready&&window.adapter.keeper.inputs.length===0&&window.adapter.keeper.transactions.size===0);
  assert.equal(await page.evaluate(()=>window.operations[0]?.record.id),next,'a replayed cancel preserves the newer id');
  await page.evaluate(()=>window.finishRemoval());
}
test('a replayed cancel preserves a newer operation after the old record is gone',()=>visit(newerAfterRemoval),15000);
test('the seeded stale cancel is caught',()=>visit(async(...args)=>{
  await assert.rejects(newerAfterRemoval(...args),/replayed cancel preserves/);
},{seed:'staleForget'}),15000);

async function rowPending(page,state) {
  const arrived=new Promise(resolve=>state.arrived=resolve);
  await page.getByTestId('second').click();await arrived;
  await page.addInitScript(()=>window.refuseWrites=true);await page.reload();
  await page.getByTestId('second-pending').filter({hasText:'pending'}).waitFor();
  assert.equal(await page.getByTestId('pending').textContent(),'idle','each pending uses its own row');
  await page.getByTestId('buy').click();await page.getByTestId('message').filter({hasText:'storage'}).waitFor();
  assert.equal(state.requests.length,1);
}
test('a failed launch keeps pending scoped to its own row',()=>generated('release-page-owners',{mode:'hold'},rowPending,quota),15000);
test('the seeded shared pending across rows is caught',()=>generated('release-page-owners',{mode:'hold',seed:'crossPending'},async(...args)=>{
  await assert.rejects(rowPending(...args),/pending uses its own row/);
},quota),15000);

async function sourceOrder(page,state){
  await page.getByTestId('buy').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  const reply=page.waitForResponse(r=>r.url().includes('/orders')&&r.request().method()==='POST');
  await page.getByTestId('replace').click();await reply;
  await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  assert.equal(state.requests.length,2);
  await page.getByTestId('discard').click();await wait(page,()=>document.querySelector('[data-testid=phase]')?.textContent==='');
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();assert.equal(state.requests.length,2);
}
for(const mode of ['order','orderqueue'])test('source statements order cancel and send in '+mode,()=>generated('release-page-'+mode,{mode:'success'},sourceOrder),15000);
test('the seeded source order reversal is caught',()=>generated('release-page-orderqueue',{mode:'success',seed:'sendBeforeForget'},async(...args)=>{await assert.rejects(sourceOrder(...args),/Timeout/);}),15000);

for(const mode of ['success','refuse'])test('page review 1: operation match after '+mode,()=>generated('release-page-states',{mode},async(page)=>{
  await page.getByTestId('buy').click();
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
  await page.getByTestId('matched').filter({hasText:'none'}).waitFor();
  if(mode==='success')assert.equal(await page.getByTestId('answer').textContent(),'receipt');
}),15000);

test('page review 3: cached component paths run an order',()=>generated('release-page-cache',{mode:'success'},async(page)=>{
  assert.ok((await page.evaluate(()=>fetch(location.href).then(r=>r.text()))).includes('const p=paths;'),'the paths cache is selected');
  await page.getByRole('button',{name:'Badge 0'}).first().click();
  await page.getByRole('button',{name:'Badge 1'}).waitFor();
  await page.getByRole('button',{name:'Local 0'}).first().click();
  await page.getByRole('button',{name:'Local 1'}).waitFor();
  await page.getByTestId('buy').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
}),15000);

for(const [variant,mode]of [['thenonly','refuse'],['failedonly','success']])test('page review 2: sign-in settles '+variant,()=>generated('release-page-'+variant,{mode,owner:'one'},async(page)=>{
  await page.getByTestId('subject').filter({hasText:'one'}).waitFor();
  await page.getByTestId('buy').click();
  if(mode==='success')await page.getByTestId('answer').filter({hasText:'receipt'}).waitFor();
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
  assert.equal(await page.getByTestId('message').textContent(),'');
  if(mode==='success')assert.equal((await records(page))[0].seen,true);
  else assert.equal((await records(page)).length,0);
}),15000);

for(const end of ['elsewhere','back','error'])test('page review 5: deferred then ends on '+end,()=>generated('release-routed-deferred',{mode:'success'},async(page)=>{
  if(end==='back'){
    await page.getByTestId('elsewhere').click();await page.waitForURL('**/away');
    await page.getByTestId('home').click();await page.waitForURL(url=>url.pathname==='/');
  }
  let unblock,arrived;const gate=new Promise(resolve=>unblock=resolve),blocked=new Promise(resolve=>arrived=resolve);
  await page.route('**/*.js',async route=>{arrived();await gate;if(end==='error')await route.abort();else await route.continue().catch(()=>{});});
  try{
    await page.getByTestId('buy').click();await blocked;
    assert.equal((await records(page))[0].seen,false);
    if(end==='error')unblock();
    else if(end==='back')await page.goBack({waitUntil:'commit'});
    else await page.getByTestId('elsewhere').click();
    await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
    const [record]=await records(page);assert.equal(record.seen,true);assert.ok(record.answer.includes('receipt'));
    assert.equal(await page.getByTestId('message').textContent(),'');
  }finally{unblock();}
}),15000);

for(const variant of ['reject','badthen'])test('page review 6: '+variant+' keeps the successful answer',()=>generated('release-page-'+variant,{mode:'success'},async(page,state)=>{
  const logs=[];page.on('console',m=>{if(m.type()==='error')logs.push(m.text());});
  await page.getByTestId('buy').click();
  await page.evaluate(async()=>{window.decode=(await import('/kept.js')).decode;});
  await wait(page,()=>{
    if(window.seenRecord||document.querySelector('[data-testid=message]')?.textContent==='error')return true;
    if(!window.readingRecord){
      window.readingRecord=true;const open=indexedDB.open('exact-kept:test.kept');
      open.onsuccess=()=>{const db=open.result,tx=db.transaction('records'),all=tx.objectStore('records').getAll();tx.oncomplete=()=>{db.close();window.seenRecord=all.result.some(t=>window.decode(t)?.seen);window.readingRecord=false;};};
    }
    return false;
  });
  const [record]=await records(page);
  assert.equal(await page.getByTestId('message').textContent(),'','on failed does not run for a placed order');
  assert.equal(record.seen,true,'a refused turn counts as told');
  assert.ok(record.answer.includes('receipt'));assert.ok(logs.length>0,'the refused turn is logged');
  assert.equal(state.requests.length,1);
}),15000);

for(const variant of ['order','orderqueue'])test('page review 7: '+variant+' captures the cancel time at its statement',()=>generated('release-page-'+variant,{mode:'success',seed:'captureSteps'},async(page,state)=>{
  await page.getByTestId('buy').click();await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  await page.evaluate(()=>{let now=Date.now();Date.now=()=>++now;});
  const reply=page.waitForResponse(r=>r.url().includes('/orders')&&r.request().method()==='POST');
  await page.getByTestId('replace').click();await reply;
  const [forget,send]=await page.evaluate(()=>window.turnSteps);
  assert.equal(forget.type,'Forget');assert.equal(send.type,'Send');
  assert.ok(Number.isSafeInteger(forget.at),'the cancel has its statement time');
  assert.ok(forget.at<send.record.since,'the cancel precedes the new order');
  assert.equal(state.requests.length,2);
}),15000);

async function largeRequest(page,state){
  await page.getByTestId('buy').click();
  await page.getByTestId('message').filter({hasText:'storage'}).waitFor();
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
  assert.equal(state.requests.length,0);
}
test('page review 8: a large request runs on failed',()=>generated('release-page-large',{mode:'success'},largeRequest),15000);
function firstRead(){
  window.blockReads=true;window.readAborts=0;window.heard=0;
  const Channel=BroadcastChannel;window.BroadcastChannel=class extends Channel{constructor(name){super(name);this.addEventListener('message',e=>{if(e.data.type==='State')window.heard++;});}};
  const get=IDBObjectStore.prototype.getAll;
  IDBObjectStore.prototype.getAll=function(...args){const request=get.apply(this,args);if(window.blockReads){window.readAborts++;this.transaction.abort();}return request;};
}
async function readRecovers(page,state,open){
  await wait(page,()=>window.readAborts>0);await page.evaluate(()=>window.blockReads=false);
  await wait(page,()=>window.adapter.keeper.ready);
  const other=await open();await wait(other,()=>window.adapter.keeper.readFailed);
  // The holder speaks after the failed read, and the other tab still reads again at once.
  await page.evaluate(()=>window.adapter.keeper.publish());
  await wait(other,()=>window.heard>0);await other.evaluate(()=>window.blockReads=false);
  await wait(other,()=>window.adapter.keeper.lock&&!window.adapter.keeper.held&&!window.adapter.keeper.loading);
  await other.evaluate(()=>window.send());await tells(other,'Done');
  assert.equal(state.requests.length,1);
}
test('page review 8: a successful read permits the next order',()=>visit(readRecovers,{init:firstRead}),15000);

test('page review 8: the missing large-request Tell is caught',()=>generated('release-page-large',{mode:'success',seed:'largeTell'},async(...args)=>{await assert.rejects(largeRequest(...args),/Timeout/);}),15000);
test('the seeded retry put off by another tab is caught',()=>visit(async(...args)=>{await assert.rejects(readRecovers(...args),/Timeout/);},{init:firstRead,seed:'heardRetry'}),15000);
test('page review 8: the stale read failure is caught',()=>visit(async(...args)=>{await assert.rejects(readRecovers(...args),/Timeout/);},{init:firstRead,seed:'stickyRead'}),15000);

for(const variant of ['viewport','redirect'])test('kept template markers with '+variant,()=>generated('release-'+(variant==='redirect'?'routed':'page')+'-'+variant,{mode:'success'},async(page)=>{
  if(variant==='viewport')assert.ok(Number(await page.getByTestId('width').textContent())>0);
  else {
    await page.getByTestId('other').click();
    await page.getByTestId('url').filter({hasText:/^\/other\/one$/}).waitFor();
    await page.getByTestId('redirect-home').click();
    await page.getByTestId('url').filter({hasText:/^\/$/}).waitFor();
  }
  await page.getByTestId('buy').click();
  await page.getByTestId('message').filter({hasText:'done'}).waitFor();
  await page.getByTestId('pending').filter({hasText:'idle'}).waitFor();
  assert.equal(await page.getByTestId('answer').textContent(),'receipt');
}),15000);
