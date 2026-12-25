// LLP 1162.002: `timeout` on a source. `engine/core-engine/src/timeout_tests.rs` runs the same
// cases on the engine.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture=join(import.meta.dir,'../../engine/core-engine/tests/timeouts');
const {cases}=await Bun.file(join(fixture,'cases.json')).json();
const cors={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'};
let browser,root,shared,routed;
const servers=[];

/** Publish the app in `dir` and serve it. */
function site(name,dir){
  const out=join(root,name);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',dir,'--out',out,'--json']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const serve=staticPublication(out);
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname}=new URL(request.url),{found}=await serve(pathname);
    const type=pathname.endsWith('.js')?'text/javascript':'text/html; charset=utf-8';
    return new Response(found.body,{headers:{'Content-Type':type}});
  }});
  servers.push(server);
  return {url:server.url.href,out};
}

beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-timeouts-'));
  // The first publication can compile the publisher.
  shared=site('shared',fixture);
  routed=publish('routed',readFileSync(join(fixture,'routed.contract'),'utf8'));
  browser=await suiteBrowser();
},600000);
afterAll(async()=>{
  await browser?.close();
  for(const server of servers)server.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

// A reply's stream, its decode and the turn run in tasks the page's clock does not hold.
async function settle(page){
  for(let i=0;i<3;i++)await page.evaluate(()=>new Promise(done=>{
    const {port1,port2}=new MessageChannel();
    port1.onmessage=done;
    port2.postMessage(0);
  }));
  await Bun.sleep(20);
}

async function keeps(app,steps){
  const page=await browser.newPage(),errors=[],asked=[];
  page.on('pageerror',error=>errors.push(error.message));
  await page.clock.install({time:0});
  await page.clock.pauseAt(1000);
  await page.route(/items\.example/,route=>{
    if(route.request().method()==='OPTIONS')return route.fulfill({status:204,headers:cors});
    const {pathname,search}=new URL(route.request().url());
    asked.push({url:pathname+search,route});
  });
  let heard=0;
  const reply=(index,body)=>asked[index].route.fulfill({headers:cors,contentType:'application/json',body:JSON.stringify(body)});
  const run={
    press:id=>page.getByTestId(id).click(),
    wait:ms=>page.clock.runFor(ms),
    wake:ms=>page.clock.fastForward(ms),
    async asks(...urls){
      for(let i=0;i<400&&asked.length<heard+urls.length;i++)await Bun.sleep(5);
      expect(asked.slice(heard).map(ask=>ask.url)).toEqual(urls);
      heard=asked.length;
    },
    async answer(index,body){
      const {route}=asked[index];
      const landed=page.waitForEvent('requestfinished',request=>request===route.request());
      await reply(index,body);
      await landed;
    },
    async offline(index){
      const {route}=asked[index];
      const lost=page.waitForEvent('requestfailed',request=>request===route.request());
      await route.abort('internetdisconnected');
      await lost;
    },
    async late(index,body){
      const before=await page.locator('body').innerText();
      await reply(index,body).catch(()=>{});
      await settle(page);
      expect(await page.locator('body').innerText()).toBe(before);
    },
    async sees(want){
      for(const [id,text] of Object.entries(want))expect(await page.getByTestId(id).textContent(),id).toBe(text);
    },
  };
  try{
    await page.goto(app.url,{waitUntil:'domcontentloaded'});
    for(const [at,[verb,...args]] of steps.entries()){
      try{await run[verb](...args);}
      catch(error){error.message=`step ${at}, ${verb} ${JSON.stringify(args)}: ${error.message}`;throw error;}
      await settle(page);
    }
    expect(errors).toEqual([]);
  }finally{
    await page.close();
  }
}
for(const [name,steps] of Object.entries(cases)){
  test(name,()=>keeps(shared,steps),60000);
  // This resource belongs to a visit of a page.
  if(name.includes('`with`'))test(name+', on a page of a route',()=>keeps(routed,steps),60000);
}

/** Publish `text` as an app of its own. */
function publish(name,text){
  const dir=join(root,name+'-app');
  mkdirSync(dir);
  writeFileSync(join(dir,'app.contract'),text);
  writeFileSync(join(dir,'app.json'),JSON.stringify({name,app:{id:'dev.exact.fixture.'+name,name}}));
  return site(name,dir);
}

test('a request that leaves as the page opens has the same limit',async()=>{
  // The app of the guide, "Limit how long a request may take".
  const text=readFileSync(join(import.meta.dir,'../../docs/site/pages/contract.md'),'utf8');
  const [example]=text.split('### Limit how long a request may take')[1].split('```contract\n')[1].split('```');
  const {url}=publish('guide',example),page=await browser.newPage(),asked=[];
  await page.clock.install({time:0});
  await page.route(/api\.example/,route=>{asked.push(route);});
  try{
    await page.goto(url,{waitUntil:'domcontentloaded'});
    await page.getByText('Loading…').waitFor();
    await page.clock.runFor(20000);
    await settle(page);
    await page.getByText('Could not load the items.').waitFor();
    expect(asked.length).toBe(1);
    await page.getByRole('button',{name:'Try again'}).click();
    await page.getByText('Loading…').waitFor();
    for(let i=0;i<400&&asked.length<2;i++)await Bun.sleep(5);
    await asked[1].fulfill({headers:cors,contentType:'application/json',body:'["one"]'});
    await page.getByText('one',{exact:true}).waitFor();
  }finally{
    await page.close();
  }
},60000);

test('a page without a timeout carries no timer for one',()=>{
  const scripts=({out})=>[...new Bun.Glob('**/*.{html,js}').scanSync(out)].map(file=>readFileSync(join(out,file),'utf8')).join('');
  const text=readFileSync(join(fixture,'app.contract'),'utf8'),timer=/the request took too long|\btimeout:|request\.timeout/;
  expect(scripts(publish('limited',text))).toMatch(timer);
  expect(scripts(publish('unlimited',text.replace(/^ *timeout .*\n/gm,'')))).not.toMatch(timer);
},60000);
