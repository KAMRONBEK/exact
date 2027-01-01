// LLP 1016.004: a resource over a `live` source asks again on its own, unseen until an
// answer differs.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {createSecureServer} from 'node:http2';
import {tmpdir} from 'node:os';
import {basename, join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {login, session} from './auth-cookie/login.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture=join(import.meta.dir,'fixtures/live-reads');
let browser,root,shared,signedIn=login('alice'),checked=Promise.resolve();
beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-live-reads-'));
  shared=publish(fixture,'shared');
  browser=await suiteBrowser(process.env.EXACT_SOURCES_BROWSER);
},60000);
afterAll(async()=>{
  await browser?.close();
  shared?.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

function publish(app,name,...flags){
  const out=join(root,name);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',app,...flags,'--out',out,'--json']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const serve=staticPublication(out);
  return Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname}=new URL(request.url);
    if(pathname==='/auth/session'){
      await checked;
      return session(signedIn);
    }
    const {found}=await serve(pathname);
    const type=/\.m?js$/.test(pathname)?'text/javascript':'text/html; charset=utf-8';
    return new Response(found.body,{headers:{'Content-Type':type}});
  }});
}

// Every request waits for the test to answer it. The page's clock moves only with `wait`.
async function open(body,server=shared){
  const page=await browser.newPage(),errors=[],asked=[];
  page.setDefaultTimeout(4000);
  page.on('pageerror',error=>errors.push(error.message));
  await page.clock.install({time:0});
  await page.clock.pauseAt(1000);
  await page.route(/rooms\.example|\/api\//,route=>{
    const request=route.request();
    if(request.method()==='OPTIONS')return route.fulfill({status:204,headers:cors});
    asked.push({path:new URL(request.url()).pathname,body:request.postData(),token:request.headers().authorization,
      tag:request.headers()['if-none-match'],prefer:request.headers().prefer,route});
  });
  await page.route(/static\.example/,route=>route.fulfill({status:404,headers:cors}));
  const app={page,asked,
    async next(n){
      for(let i=0;i<400&&asked.length<=n;i++)await Bun.sleep(5);
      expect(asked.length,'requests').toBe(n+1);
      return asked[n];
    },
    answer:(n,title,status=200)=>app.reply(n,JSON.stringify({title}),status),
    tagged:(n,title,tag)=>app.reply(n,JSON.stringify({title}),200,{ETag:tag}),
    async reply(n,body,status=200,headers={}){
      for(let i=0;i<400&&asked.length<=n;i++)await Bun.sleep(5);
      const {route}=asked[n];
      const landed=Promise.any(['requestfinished','requestfailed'].map(event=>
        page.waitForEvent(event,request=>request===route.request())));
      await route.fulfill({status,headers:{...cors,...headers,'Exact-Login':signedIn.generation},contentType:'application/json',body});
      await landed;
      await settle(page);
    },
    // Answer a request the page has cancelled.
    async stale(n){
      const body='{"title":"stale"}';
      await asked[n].route.fulfill({headers:cors,contentType:'application/json',body}).catch(()=>{});
      await settle(page);
    },
    async cut(n){
      await (await app.next(n)).route.abort('connectionreset');
      await settle(page);
    },
    // The next ask leaves after `ms` and not sooner.
    async wait(ms){
      const before=asked.length;
      await page.clock.runFor(ms-1);
      await settle(page);
      expect(asked.length,'asked before '+ms+' ms').toBe(before);
      await page.clock.runFor(1);
      await app.next(before);
    },
    async quiet(ms){
      const before=asked.length;
      await page.clock.runFor(ms);
      await settle(page);
      expect(asked.length,'asked within '+ms+' ms').toBe(before);
    },
    async show(want){
      for(const [id,text] of Object.entries(want))expect(await page.getByTestId(id).textContent(),id).toBe(text);
    },
    click:name=>page.getByRole('button',{name,exact:true}).click(),
    hide:hidden=>hide(page,hidden),
  };
  try{
    await page.goto(server.url.href,{waitUntil:'domcontentloaded'});
    await body(app);
    expect(errors).toEqual([]);
  }finally{
    await page.close();
  }
}
const hide=(page,hidden)=>page.evaluate(hidden=>{
  Object.defineProperty(document,'hidden',{configurable:true,value:hidden});
  document.dispatchEvent(new Event('visibilitychange'));
},hidden);
const cors={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*','Access-Control-Expose-Headers':'ETag'};
// The reply's stream, its decode and the turn run in tasks the page's clock does not hold.
async function settle(page){
  for(let i=0;i<3;i++)await page.evaluate(()=>new Promise(done=>{
    const {port1,port2}=new MessageChannel();
    port1.onmessage=done;
    port2.postMessage(0);
  }));
  await Bun.sleep(20);
}
// Count what the page draws from here on. A turn that changes nothing still reads attributes.
const watch=page=>page.evaluate(()=>{
  window.drawn=window.read=0;
  const read=Element.prototype.getAttribute;
  Element.prototype.getAttribute=function(name){window.read++;return read.call(this,name);};
  new MutationObserver(rows=>window.drawn+=rows.length)
    .observe(document.body,{subtree:true,childList:true,attributes:true,characterData:true});
});

test('an unchanged answer draws nothing and a changed one appears without pending',()=>open(async app=>{
  await app.show({title:'loading',pending:'pending'});
  await app.answer(0,'one');
  await app.show({title:'one',pending:'still'});
  await watch(app.page);
  await app.wait(1000);
  expect(app.asked[1].body).toBe(app.asked[0].body);
  await app.show({title:'one',pending:'still'});
  await app.answer(1,'one');
  await app.wait(1000);
  await app.reply(2,'{ "title" : "one" }');
  expect(await app.page.evaluate(()=>[window.read,window.drawn])).toEqual([0,0]);
  await app.wait(1000);
  await app.answer(3,'two');
  await app.show({title:'two',pending:'still'});
  expect(await app.page.evaluate(()=>window.drawn)).toBe(1);
  await app.wait(250);
}),30000);

test('an answer older than a write never shows, and one ask is out at a time',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.click('Note');
  expect((await app.next(2)).path).toBe('/rename');
  await app.answer(2,'noted');
  await app.click('Note');
  expect((await app.next(3)).path).toBe('/rename');
  await app.answer(3,'noted');
  await app.quiet(500);
  await app.answer(1,'older');
  await app.show({title:'one'});
  expect((await app.next(4)).path).toBe('/room');
  await app.answer(4,'noted');
  await app.show({title:'noted',pending:'still'});
  // With no ask out, the read follows the write at once. None starts just before.
  await app.quiet(240);
  await app.click('Note');
  await app.next(5);
  await app.quiet(900);
  await app.answer(5,'again');
  await app.answer(6,'again');
  await app.show({title:'again',pending:'still'});
  // A write that names the read replaces the ask, which the screen waits for here.
  await app.click('Refresh');
  await app.next(7);
  await app.show({pending:'pending'});
  await app.click('Rename');
  await app.next(8);
  await app.answer(8,'mine');
  await app.next(9);
  await app.stale(7);
  await app.show({title:'again',pending:'pending'});
  await app.answer(9,'mine');
  await app.show({title:'mine',pending:'still'});
  await app.wait(1000);
}),30000);

// The module answers each call at once. The server needs four times as long.
test('a call to a local module asks no read again unless it names one',()=>open(async app=>{
  const calls=async n=>{
    for(let i=0;i<n;i++){
      await app.click('Measure');
      await app.page.clock.runFor(120);
      await settle(app.page);
    }
  };
  await calls(4);
  expect(app.asked.length).toBe(1);
  await app.answer(0,'one');
  await app.show({title:'one',level:'4'});
  await calls(8);
  expect(app.asked.length).toBe(1);
  await calls(4);
  expect(app.asked.length).toBe(2);
  await app.answer(1,'two');
  await app.show({title:'two',level:'16'});
  await app.click('Measure and refresh');
  await app.next(2);
  await app.show({pending:'pending'});
  await app.answer(2,'three');
  await app.show({title:'three',pending:'still'});
}),30000);

test('a write leaves the wait after a failure alone',()=>open(async app=>{
  const note=async n=>{
    await app.click('Note');
    expect((await app.next(n)).path).toBe('/rename');
    await app.answer(n,'noted');
  };
  await app.answer(0,'one');
  for(const [n,ms] of [1000,1000,2000].entries()){
    await app.wait(ms);
    await app.cut(n+1);
  }
  await note(4);
  await note(5);
  await app.quiet(3000);
  await app.wait(1000);
  // A failure counts whenever it was asked for, and an old refusal does not.
  await note(7);
  await app.answer(6,'',503);
  await app.wait(8000);
  await note(9);
  await app.answer(8,'',403);
  await app.answer(10,'noted');
  await app.show({title:'noted',failed:'fine'});
}),30000);

test('a write that names no read replaces the first load too',()=>open(async app=>{
  await app.next(0);
  await app.click('Note');
  await app.answer(1,'noted');
  await app.quiet(500);
  await app.answer(0,'older');
  await app.next(2);
  await app.show({title:'loading',pending:'pending'});
  await app.answer(2,'noted');
  await app.show({title:'noted',pending:'still'});
}),30000);

test('new arguments, a new token and leaving the page each end the old ask',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.click('Other room');
  expect(JSON.parse((await app.next(2)).body).id).toBe('two');
  await app.stale(1);
  await app.show({title:'one',pending:'pending'});
  await app.answer(2,'two');
  await app.wait(1000);
  await app.click('New token');
  expect((await app.next(4)).token).toBe('Bearer second');
  await app.stale(3);
  await app.show({title:'two'});
  await app.answer(4,'three');
  await app.show({title:'three'});
  await app.click('Toggle');
  expect((await app.next(5)).path).toBe('/peek');
  await app.answer(5,'glance');
  await app.show({peek:'glance'});
  await app.click('Toggle');
  await app.wait(1000);
  expect(app.asked[6].path).toBe('/room');
  await app.quiet(5000);
}),30000);

test('a failure that may pass backs off, shows at the second in a row and clears',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'',503);
  await app.show({title:'one',failed:'fine'});
  await app.wait(1000);
  await app.cut(2);
  await app.show({title:'one',failed:'failed',pending:'still'});
  await app.wait(2000);
  await app.answer(3,'',429);
  await app.wait(4000);
  await app.answer(4,'',408);
  await app.wait(8000);
  await app.reply(5,'{}');
  await app.wait(16000);
  await app.cut(6);
  await app.wait(30000);
  await app.answer(7,'one');
  await app.show({title:'one',failed:'fine'});
  await app.wait(1000);
  await app.cut(8);
  await app.show({failed:'fine'});
  await app.wait(1000);
}),30000);

test('a refusal stops the asks until something asks again',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'',403);
  await app.show({title:'one',failed:'failed'});
  await app.quiet(60000);
  await app.hide(true);
  await app.hide(false);
  await app.quiet(1000);
  await app.click('Refresh');
  await app.answer(2,'two');
  await app.show({title:'two',failed:'fine'});
  await app.wait(1000);
}),30000);

test('a hidden page stops asking and asks at once on its return',()=>open(async app=>{
  await app.answer(0,'one');
  await app.hide(true);
  await app.quiet(60000);
  await app.hide(false);
  await app.next(1);
  await app.hide(true);
  await app.hide(false);
  await app.next(2);
  await app.stale(1);
  await app.show({title:'one'});
  await app.answer(2,'two');
  await app.show({title:'two'});
}),30000);

for(const [name,wake] of Object.entries({
  'a connection that is back':app=>app.page.evaluate(()=>dispatchEvent(new Event('online'))),
  'a page that is back':async app=>{
    await app.hide(true);
    await app.hide(false);
  },
}))test(name+' asks at once and starts the backoff again',()=>open(async app=>{
  await app.answer(0,'one');
  for(const [n,ms] of [1000,1000,2000,4000,8000].entries()){
    await app.wait(ms);
    await app.cut(n+1);
  }
  await app.show({title:'one',failed:'failed'});
  await app.quiet(3000);
  await wake(app);
  await app.cut(6);
  await app.wait(1000);
  await app.answer(7,'two');
  await app.show({title:'two',failed:'fine'});
  await app.wait(250);
}),30000);

// A refused ask meets the same refusal on any connection.
test('a connection that is back wakes neither a hidden page nor a refused read',()=>open(async app=>{
  const online=()=>app.page.evaluate(()=>dispatchEvent(new Event('online')));
  await app.answer(0,'one');
  await app.hide(true);
  await online();
  await app.quiet(60000);
  await app.hide(false);
  await app.answer(1,'',403);
  await online();
  await app.quiet(60000);
}),30000);

// `peek` is live on the same server. Its first answer is news, and each later one is not.
test('an answer from the same server ends the wait after a failure',()=>open(async app=>{
  await app.answer(0,'one');
  for(const [n,ms] of [1000,1000,2000,4000].entries()){
    await app.wait(ms);
    await app.cut(n+1);
  }
  await app.click('Toggle');
  expect((await app.next(5)).path).toBe('/peek');
  await app.answer(5,'near');
  await app.page.clock.runFor(0);
  expect((await app.next(6)).path).toBe('/room');
  await app.answer(6,'',503);
  // The waits of `room` start again at one second, beside an ask of `peek` each second.
  const paths=[];
  for(let second=0;second<8;second++){
    await app.page.clock.runFor(1000);
    await settle(app.page);
    for(const ask of app.asked.slice(7+paths.length)){
      paths.push(ask.path);
      await app.answer(6+paths.length,'near',ask.path==='/room'?503:200);
    }
  }
  expect(paths.filter(path=>path==='/peek').length).toBe(8);
  expect(paths.filter(path=>path==='/room').length).toBe(3);
}),30000);

// The page keeps an ask that is out while it hides, and reads its answer as any other.
test('an answer that arrives on a hidden page counts',()=>open(async app=>{
  await app.answer(0,'one');
  await watch(app.page);
  await app.wait(1000);
  await app.hide(true);
  await app.answer(1,'one');
  expect(await app.page.evaluate(()=>[window.read,window.drawn])).toEqual([0,0]);
  await app.hide(false);
  await app.next(2);
  await app.hide(true);
  await app.answer(2,'',503);
  await app.show({title:'one',failed:'fine'});
  await app.hide(false);
  await app.next(3);
  await app.hide(true);
  await app.answer(3,'',403);
  await app.show({failed:'failed'});
  await app.hide(false);
  await app.quiet(60000);
}),30000);

test('a write that waits behind another cancels no ask of its own making',()=>open(async app=>{
  await app.answer(0,'one');
  await app.click('Queue');
  await app.click('Queue');
  await app.answer(1,'first');
  expect((await app.next(2)).path).toBe('/rename');
  await app.answer(2,'second');
  expect((await app.next(3)).path).toBe('/room');
}),30000);

test('an answer the page cannot show backs off',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'x'.repeat(40));
  await app.show({title:'one',failed:'failed'});
  await app.wait(1000);
  await app.answer(2,'x'.repeat(40));
  await app.wait(2000);
  await app.answer(3,'two');
  await app.show({title:'two',failed:'fine'});
}),30000);

// The server holds the ask that follows a tagged answer, for up to 7 s.
async function holding(app){
  await app.tagged(0,'one','"1"');
  await app.wait(1000);
  const {tag,prefer,token,body}=app.asked[1];
  expect([tag,prefer,token,body]).toEqual(['"1"','wait=7',app.asked[0].token,app.asked[0].body]);
}
const at=async(app,n)=>{
  await app.page.clock.runFor(0);
  return app.next(n);
};

test('a server may hold the ask that follows a tagged answer',()=>open(async app=>{
  await holding(app);
  await watch(app.page);
  await app.quiet(7000);
  await app.reply(1,'',304);
  expect((await at(app,2)).tag).toBe('"1"');
  await app.quiet(7000);
  // RFC 9110 13.1.2 gives a POST 412 where a GET gets 304.
  await app.reply(2,'{}',412);
  await at(app,3);
  // An answer with the tag asked with. A proxy that compresses weakens a tag.
  for(const [n,tag] of [[3,'"1"'],[4,'W/"1"']]){
    await app.quiet(7000);
    await app.reply(n,'{"kind":"Unchanged"}',200,{ETag:tag});
    expect((await at(app,n+1)).tag).toBe('"1"');
  }
  await app.show({title:'one',pending:'still',failed:'fine'});
  expect(await app.page.evaluate(()=>[window.read,window.drawn])).toEqual([0,0]);
  await app.quiet(3000);
  await app.tagged(5,'two','"2"');
  await app.show({title:'two',pending:'still'});
  expect((await at(app,6)).tag).toBe('"2"');
}),30000);

test('a server that holds nothing is polled as before',()=>open(async app=>{
  await holding(app);
  await app.reply(1,'',304);
  await app.wait(1000);
  await app.tagged(2,'two','"2"');
  await app.wait(250);
  await app.tagged(3,'two','"3"');
  await app.wait(1000);
  expect(app.asked[4].tag).toBe('"3"');
  await app.cut(4);
  await app.wait(1000);
  expect(app.asked[5].tag).toBeUndefined();
  await app.answer(5,'two');
  await app.wait(1000);
  expect(app.asked[6].prefer).toBeUndefined();
  await app.reply(6,'',304);
  await app.show({title:'two',failed:'failed'});
}),30000);

// A server that shows its tag can still refuse the two headers of a held ask.
for(const [name,refuse] of Object.entries({
  'in the preflight':app=>app.cut(1),
  'with 400':app=>app.reply(1,'{}',400),
}))test('a server that refuses a held ask '+name+' is polled for as long as the page lives',()=>open(async app=>{
  await holding(app);
  await refuse(app);
  if(name==='with 400')await at(app,2);
  else await app.wait(1000);
  for(const n of [2,3]){
    expect(app.asked[n].tag).toBeUndefined();
    await app.tagged(n,'one','"1"');
    await app.wait(1000);
  }
  await app.show({title:'one',failed:'fine'});
  // Nor does another read of that server try.
  await app.click('Toggle');
  await app.tagged(5,'near','"8"');
  await app.wait(1000);
  expect([app.asked[6].path,app.asked[6].tag]).toEqual(['/peek',undefined]);
}),30000);

test('a lost connection does not end the holds',()=>open(async app=>{
  await holding(app);
  await app.cut(1);
  await app.wait(1000);
  await app.cut(2);
  await app.wait(2000);
  await app.tagged(3,'one','"1"');
  await app.wait(1000);
  expect(app.asked[4].tag).toBe('"1"');
  await app.reply(4,'',304);
  await app.wait(1000);
  await app.cut(5);
  await app.wait(1000);
  await app.tagged(6,'one','"1"');
  await app.wait(1000);
  expect(app.asked[7].tag).toBe('"1"');
  // The question itself is refused.
  await app.reply(7,'',403);
  await at(app,8);
  await app.reply(8,'',403);
  await app.show({title:'one',failed:'failed'});
  await app.quiet(60000);
}),30000);

// Two reads of a real HTTP/2 server on another origin. Each engine enforces the preflight,
// reports the protocol and closes a request in its own way.
async function overHttp2(engine,allowed,body){
  const dir=mkdtempSync(join(root,'http2-')),app=join(dir,'app'),held=new Set(),api={asks:0,refused:0,title:'one',held};
  const made=Bun.spawnSync(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','2','-subj','/CN=127.0.0.1',
    '-keyout',join(dir,'key'),'-out',join(dir,'cert')]);
  expect(made.exitCode,made.stderr.toString()).toBe(0);
  const headers={...cors,'Access-Control-Allow-Headers':allowed,'Timing-Allow-Origin':'*'};
  const answer=response=>{
    held.delete(response);
    response.writeHead(200,{...headers,'Content-Type':'application/json',ETag:`"${api.title}"`});
    response.end(JSON.stringify({title:api.title}));
  };
  const server=createSecureServer({key:readFileSync(join(dir,'key')),cert:readFileSync(join(dir,'cert'))},(request,response)=>{
    if(request.method==='OPTIONS'){
      const conditional=/if-none-match/.test(request.headers['access-control-request-headers']);
      if(conditional&&!allowed.includes('if-none-match'))api.refused++;
      response.writeHead(204,headers);
      return response.end();
    }
    api.asks++;
    if(request.headers.prefer!=='wait=7'||request.headers['if-none-match']!==`"${api.title}"`)return answer(response);
    held.add(response);
    response.on('close',()=>held.delete(response));
  });
  // A browser may close a connection during its handshake and open another.
  server.on('connection',socket=>socket.on('error',()=>{}));
  server.on('tlsClientError',()=>{});
  await new Promise(done=>server.listen(0,'127.0.0.1',done));
  mkdirSync(app);
  writeFileSync(join(app,'app.contract'),['near','far'].map(name=>`source ${name}() -> string:
  url "https://127.0.0.1:${server.address().port}/${name}"
  header "Authorization" "Bearer x"
  pointer "/title"
  live
`).join('')+`component App:
  resource one = near() else empty()
  resource two = far() else empty()
  view:
    text \`\${one} \${two}\` testId="title"
`);
  writeFileSync(join(app,'app.json'),JSON.stringify({name:'Held',app:{id:'dev.exact.held',name:'Held'}}));
  const site=publish(app,basename(dir)+'-site'),opened=await suiteBrowser(engine),page=await opened.newPage({ignoreHTTPSErrors:true});
  api.change=title=>{
    api.title=title;
    [...held].forEach(answer);
    return page.getByText(title+' '+title,{exact:true}).waitFor({timeout:3000});
  };
  try{
    await page.goto(site.url.href);
    await page.getByText('one one',{exact:true}).waitFor({timeout:5000});
    await body(api,page);
  }finally{
    await opened.close();
    site.stop(true);
    server.close();
  }
}
const until=async(what,check)=>{
  for(let i=0;i<500&&!check();i++)await Bun.sleep(10);
  expect(check(),what).toBe(true);
};
for(const engine of ['chromium','firefox',...process.platform==='darwin'?['webkit']:[]]){
  test(engine+' has an HTTP/2 server hold each read, and none for a hidden page',()=>
    overHttp2(engine,'authorization, if-none-match, prefer',async(api,page)=>{
      await until('both asks held',()=>api.held.size===2);
      const asks=api.asks;
      await api.change('two');
      await until('both asks held again',()=>api.held.size===2);
      expect(api.asks).toBe(asks+2);
      await hide(page,true);
      await until('nothing held',()=>api.held.size===0);
      expect(api.asks).toBe(asks+2);
      await hide(page,false);
      await until('both asks held on the return',()=>api.held.size===2);
    }),30000);
  test(engine+' polls a server that allows no condition in its preflight',()=>
    overHttp2(engine,'authorization',async(api,page)=>{
      await until('each read asked again',()=>api.asks>=8);
      expect([api.held.size,api.refused]).toEqual([0,2]);
      await api.change('two');
      expect(api.refused).toBe(2);
    }),30000);
}

test('an ask that follows a dropped answer is plain',()=>open(async app=>{
  await holding(app);
  await app.click('Note');
  await app.answer(2,'noted');
  await app.tagged(1,'old','"2"');
  expect((await app.next(3)).tag).toBeUndefined();
  await app.show({title:'one'});
  await app.tagged(3,'noted','"3"');
  await app.show({title:'noted'});
  expect((await at(app,4)).tag).toBe('"3"');
}),30000);

test('a write that settles ends a hold within a second',()=>open(async app=>{
  await holding(app);
  await app.quiet(3000);
  await app.click('Note');
  await app.answer(2,'noted');
  // The ask that takes its place is plain, and the next one is held at once.
  const {path,tag}=await at(app,3);
  expect([path,tag]).toEqual(['/room',undefined]);
  await app.stale(1);
  await app.tagged(3,'noted','"2"');
  await app.show({title:'noted',pending:'still'});
  expect((await at(app,4)).tag).toBe('"2"');
  await app.quiet(400);
  await app.click('Note');
  await app.answer(5,'again');
  await app.quiet(500);
  await app.page.clock.runFor(100);
  expect((await app.next(6)).tag).toBeUndefined();
  await app.tagged(6,'noted','"2"');
  expect((await at(app,7)).tag).toBe('"2"');
}),30000);

test('a page out of sight holds nothing',()=>open(async app=>{
  await holding(app);
  const gone=app.page.waitForEvent('requestfailed');
  await app.hide(true);
  await gone;
  await app.quiet(60000);
  await app.hide(false);
  expect((await app.next(2)).tag).toBe('"1"');
}),30000);

// Two reads of one source, first on different servers and then on the same one.
const chosen=`source watch(server: string) -> string:
  url "{server}/watch"
  live
component App:
  state next = ""
  resource first = watch("https://rooms.example/a") else empty()
  resource second = watch(next) when next != "" else empty()
  action open:
    next = "https://rooms.example:8443"
  action move:
    next = "https://Rooms.example:443/b"
  view:
    column:
      text \`\${first} \${second}\` testId="title"
      button "Open" press=open
      button "Move" press=move
`;
test('each server that an argument names has waits and holds of its own',async()=>{
  const dir=join(root,'chosen');
  mkdirSync(dir);
  writeFileSync(join(dir,'app.contract'),chosen);
  writeFileSync(join(dir,'app.json'),'{"app":{"id":"dev.exact.chosen","name":"Chosen"}}');
  const server=publish(dir,'chosen-site');
  try{
    await open(async app=>{
      // The first server shows its tag and refuses a held ask, so it gets plain ones.
      await app.reply(0,'"one"',200,{ETag:'"1"'});
      await app.wait(1000);
      expect(app.asked[1].tag).toBe('"1"');
      await app.cut(1);
      await app.wait(1000);
      await app.reply(2,'"one"',200,{ETag:'"1"'});
      await app.wait(1000);
      expect(app.asked[3].tag).toBeUndefined();
      await app.cut(3);
      await app.wait(1000);
      await app.cut(4);
      await app.wait(2000);
      await app.cut(5);
      // Its next ask is four seconds away. An answer from the second server brings it no nearer.
      await app.click('Open');
      await app.next(6);
      expect(app.asked[6].path).toBe('/watch');
      await app.reply(6,'"two"',200,{ETag:'"2"'});
      await app.wait(1000);
      expect([app.asked[7].path,app.asked[7].tag]).toEqual(['/watch','"2"']);
      // The first answer on the original server ends its wait at once.
      await app.click('Move');
      expect((await app.next(8)).path).toBe('/b/watch');
      await app.reply(8,'"back"');
      await app.page.clock.runFor(0);
      expect((await app.next(9)).path).toBe('/a/watch');
    },server);
  }finally{
    server.stop(true);
  }
},60000);

// `peek` and `room` are on one server.
test('a server holds one read of a page, or each over HTTP/2',()=>open(async app=>{
  await holding(app);
  await app.click('Toggle');
  await app.tagged(2,'near','"8"');
  await app.wait(1000);
  expect([app.asked[3].path,app.asked[3].tag]).toEqual(['/peek',undefined]);
  await app.page.evaluate(()=>{performance.getEntriesByType=()=>[{name:'https://rooms.example/peek',nextHopProtocol:'h2'}];});
  // A polled answer with the tag of the one on screen changes nothing either.
  await app.tagged(3,'a new cursor','"8"');
  expect(await app.page.getByText('a new cursor').count()).toBe(0);
  await app.wait(1000);
  expect([app.asked[4].path,app.asked[4].tag]).toEqual(['/peek','"8"']);
}),30000);

// Each form of page has its own request runtime.
const scalar=`source peek() -> string:
  url "https://rooms.example/peek"
  pointer "/title"
  live
component App:
  resource feed = peek() else empty()
  view:
    text feed testId="title"
`;
const routed='routes nav:\n  home "/" render=build\n  other "/other" render=build\n'+
  scalar.replace('peek() else','peek() when top(nav).name == "home" else');
const account=`type Account = { state: string, subject: string, error: string }
source peek() -> string:
  origin serving
  url "/api/peek"
  pointer "/title"
  live
component App:
  resource account = exactAccount() as shape Account
  resource feed = peek() when account.state == "signed-in" else empty()
  view:
    column:
      text feed testId="title"
      text account.subject testId="subject"
`;
// A paged or repeated resource beside the live one changes how the page builds its request.
const beside=(rows,view)=>`type Feed = { title: string }
type Items = { rows: string[], next: string? }
source peek(id: string) -> Feed:
  url "https://rooms.example/peek/{id}"
  live
source items(after: string?) -> Items:
  url "https://static.example/items"
  method "POST"
  body json
source item(id: string) -> Feed:
  url "https://static.example/item/{id}"
component App:
  state id = "one"
  resource feed = peek(id) as shape Feed else empty(title="")
${rows}  view:
    column:
      text feed.title testId="title"
${view}`;
const pagesOf=`  resource list = items(cursor)
    pages cursor: string
    next page => page.next
    limit 4
`;
const paged=beside(pagesOf,'      text `${list.length}`\n');
const both=beside(pagesOf+'  resource one = item(u) for u in ["a", "b"] as shape Feed\n',
  '      text `${list.length} ${one.length}`\n');
// This read is asked for whoever is signed in, so the login check holds it.
const unguarded=account.replace(' when account.state == "signed-in" else',' else');
const {auth}=JSON.parse(readFileSync(join(import.meta.dir,'auth-cookie/app.json'),'utf8'));
for(const [name,source] of Object.entries({scalar,routed,account,unguarded,paged,both}))for(const dev of [false,true]){
  test(name+' page, dev='+dev,async()=>{
    const app=join(root,name+dev);
    mkdirSync(app);
    writeFileSync(join(app,'app.contract'),source);
    const manifest={name:'Peek',app:{id:'dev.exact.peek',name:'Peek'},...source.includes('exactAccount')?{auth}:{}};
    writeFileSync(join(app,'app.json'),JSON.stringify(manifest));
    const server=publish(app,name+dev+'-site',...dev?['--dev']:[]);
    try{
      await open(async app=>{
        await app.answer(0,'one');
        await app.show({title:'one'});
        await app.wait(1000);
        expect(app.asked[1].path).toBe(app.asked[0].path);
        await app.tagged(1,'two','"1"');
        await app.show({title:'two'});
        await app.wait(250);
        expect(app.asked[2].tag).toBe('"1"');
        await app.answer(2,'two');
        await app.wait(1000);
        if(!source.includes('exactAccount'))return;
        // The login changes while an ask is out, and the check of the new one takes a while.
        const held=Promise.withResolvers();
        checked=held.promise;
        signedIn=login('bob');
        await app.answer(3,'two',409);
        await app.hide(true);
        await app.hide(false);
        await app.quiet(3000);
        await app.show({title:'',subject:''});
        held.resolve();
        await app.next(4);
        await app.show({title:'',subject:'bob'});
        await app.answer(4,'three');
        await app.show({title:'three'});
        await app.wait(1000);
      },server);
    }finally{
      server.stop(true);
    }
  },30000);
}

test('a login change refuses a write before its server argument is checked',async()=>{
  const dir=join(root,'login');
  mkdirSync(dir);
  writeFileSync(join(dir,'app.json'),JSON.stringify({app:{id:'dev.exact.login',name:'Login'},auth}));
  writeFileSync(join(dir,'app.contract'),`type Account = { state: string, subject: string, error: string }
source save(server: string) -> string:
  url "{server}/api/save"
  method "POST"
component App:
  resource user = exactAccount() as shape Account
  mutation saved as shape string
  state count = 0
  action submit:
    count = count + 1
    send saved = save("nowhere")
  view:
    column:
      text user.subject testId="subject"
      text \`\${count}\` testId="count"
      text (failed(saved) ? "error" : "") testId="failed"
      button "Save" press=submit
`);
  const server=publish(dir,'login-site'),held=Promise.withResolvers();
  checked=held.promise;
  try{
    await open(async app=>{
      await app.click('Save');
      await app.show({count:'0',failed:''});
      held.resolve();
      await app.page.getByText(signedIn.subject,{exact:true}).waitFor();
      await app.click('Save');
      await app.show({count:'1',failed:'error'});
      expect(app.asked).toHaveLength(0);
    },server);
  }finally{
    held.resolve();
    server.stop(true);
  }
},30000);

const keyed=beside('  resource one = item(u) for u in ["a", "b"] as shape Feed\n',
  '      text `${one.length}`\n');
const route='routes nav:\n  home "/" render=build\n  other "/other" render=build\n'+
  beside('','').replace('peek(id) as','peek(id) when top(nav).name == "home" as');
for(const [name,source] of Object.entries({scalar:beside('',''),paged,keyed,routed:route})){
  test('a live server turns invalid and recovers on a '+name+' page',async()=>{
    const dir=join(root,'edit-'+name);
    mkdirSync(dir);
    writeFileSync(join(dir,'app.json'),'{"app":{"id":"dev.exact.edit","name":"Edit"}}');
    writeFileSync(join(dir,'app.contract'),source
      .replace('https://rooms.example/peek/{id}','{id}/peek')
      .replace('state id = "one"','state id = "https://rooms.example/one"\n  action edit(value: string):\n    id = value')
      .replace('      text feed.title',`      textarea value=id input=edit testId="server" aria-label="Server"
      text (match failure(feed) { case some(f) => f.code, case none => feed.title })`));
    const server=publish(dir,'edit-'+name+'-site');
    try{
      await open(async app=>{
        await app.answer(0,'one');
        await app.show({title:'one'});
        const field=app.page.getByTestId('server');
        await field.fill('https://');
        await app.show({title:'error'});
        await app.quiet(30000);
        expect(app.asked).toHaveLength(1);
        await field.fill('https://rooms.example/two');
        expect((await app.next(1)).path).toBe('/two/peek');
        await app.answer(1,'two');
        await app.show({title:'two'});
        await app.wait(1000);
      },server);
    }finally{
      server.stop(true);
    }
  },30000);
}
