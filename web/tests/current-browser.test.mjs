import {expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);

const view=`    column:
      text \`\${current(item) ? "current" : "old"} \${pending(item) ? "asking" : "settled"} \${item.name}\` testId="item"
      button "B" press=pick("b")
      button "A" press=pick("a")
      button "Token" press=sign
      button "Again" press=again
      button "Off" press=toggle
`;
const app=`type Row = { name: string }
source row(id: string, token: string) -> Row:
  url "https://rows.example/{id}"
  header "Authorization" "Bearer {token}"
source mark(id: string) -> Row:
  url "https://rows.example/note/{id}"
`;
const state=`  state id = "a"
  state token = "one"
  state on = true
  resource item = row(id) with token when on
  resource note = mark(id) when current(item)
  action pick(next: string):
    id = next
  action sign:
    token = "two"
  action again:
    refresh item
  action toggle:
    on = !on
  view:
`;
const apps={
  standalone:`${app}component App:\n${state}${view}`,
  routed:`${app}routes nav:\n  home "/"\n  other "/other"\ncomponent App:\n${state}    column navigationKey=\`\${top(nav).id}\`:\n${view.replace(/^/gm,'  ').trimEnd()}\n`,
};

for(const [name,source] of Object.entries(apps))test(`current follows the arguments of an answer: ${name}`,async()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-current-')),out=join(root,'site');
  let browser,server;
  const asked=[],noted=[],errors=[];
  try{
    mkdirSync(join(root,'app'));
    writeFileSync(join(root,'app/app.contract'),source);
    writeFileSync(join(root,'app/app.json'),'{"name":"Rows","app":{"id":"dev.exact.rows","name":"Rows"}}');
    const built=Bun.spawnSync([cli,'--static-web','build',join(root,'app'),'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
    writeFileSync(out+'.json',built.stdout);
    const serve=staticPublication(out);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async req=>{
      const {found}=await serve(new URL(req.url).pathname);
      return found?new Response(found.body,{headers:{'Content-Type':found.type??'text/html; charset=utf-8'}}):new Response('',{status:404});
    }});
    browser=await suiteBrowser();
    const page=await browser.newPage();
    page.on('pageerror',error=>errors.push(error.message));
    page.setDefaultTimeout(4000);
    await page.route('https://rows.example/**',route=>{asked.push(route);});
    const cors={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'};
    await page.route('https://rows.example/note/**',route=>{
      noted.push(new URL(route.request().url()).pathname.at(-1));
      return route.fulfill({headers:cors,contentType:'application/json',body:'{"name":"note"}'});
    });
    const item=text=>page.waitForFunction(text=>document.querySelector('[data-testid=item]')?.textContent===text,text)
      .catch(async()=>expect(await page.getByTestId('item').textContent()).toBe(text));
    const click=label=>page.getByRole('button',{name:label,exact:true}).click();
    let answered=0;
    const answer=async(status,name)=>{
      for(;;){
        while(asked.length<=answered)await page.waitForTimeout(5);
        const route=asked[answered++];
        if(route.request().method()!=='OPTIONS')
          return route.fulfill({status,headers:cors,contentType:'application/json',body:JSON.stringify({name})});
        await route.fulfill({status:204,headers:cors});
      }
    };
    await page.goto(server.url.href,{waitUntil:'domcontentloaded'});
    await item('old asking ');
    await answer(200,'Ann');
    await item('current settled Ann');
    // The value of the arguments before stays while the new answer is on its way.
    await click('B');
    await item('old asking Ann');
    await answer(200,'Bob');
    await item('current settled Bob');
    // A second ask for the same thing leaves the answer current, and so does a new token.
    await click('Again');
    await item('current asking Bob');
    await answer(500,'');
    await item('current settled Bob');
    await click('Token');
    await item('current asking Bob');
    await answer(200,'Bea');
    await item('current settled Bea');
    await click('A');
    await item('old asking Bea');
    await answer(500,'');
    await item('old settled Bea');
    await click('Again');
    await answer(200,'Ada');
    await item('current settled Ada');
    await click('Off');
    await item('old settled Ada');
    await click('Off');
    await item('old asking Ada');
    // A resource gated on `current(item)` asks in the turn that makes it true.
    expect(noted).toEqual(['a','b','a']);
    expect(errors).toEqual([]);
  }finally{
    await browser?.close();
    server?.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
},30000);

const filler=(name,n)=>Array.from({length:48},(_,i)=>`${' '.repeat(n)}text "${name} row ${i} holds some words"\n`).join('');
const gated=(routes,view)=>`type Dish = { id: number, name: string }
api server:
  url "https://rows.example"
  source list(token: string) -> Dish[]:
    get "/dishes"
    header "Authorization" "Bearer {token}"
    live
  source dish(id: number) -> Dish:
    get "/dish/{id}"
  source add(name: string) -> Dish:
    post "/add"
    body json
${routes}component App:
  state token = "" persist
  state draft = ""
  resource dishes = server.list(token) when token != ""
  resource each = server.dish(id) for id in dishes.slice(0, 2).map(d => d.id)
  mutation added as shape Dish refreshes dishes
  action typed(text: string):
    draft = text
  action add:
    send added = server.add(draft)
  action sign:
    token = "one"
  action leave:
    token = ""
  view:
${view}`;
const dishes=n=>`column:
  input value=draft input=typed aria-label="Dish"
  button "Add" press=add
  button "Sign in" press=sign
  button "Sign out" press=leave
  text (current(dishes) ? "current" : "old") testId="dishes"
  for dish in each key=dish.id:
    text dish.name
${filler('Dish',2)}`.trimEnd().replace(/^/gm,' '.repeat(n))+'\n';
const routed=render=>gated(`routes nav:\n  home "/"${render}\n  list "/list"${render}\n`,`    column navigationKey=\`\${top(nav).id}\`:
      if top(nav).name == "home":
        column:
          link "Dishes" href="/list"
${filler('Home',10)}      if top(nav).name == "list":
${dishes(8)}`);
const kinds={
  whole:[gated('',dishes(4)),{}],
  split:[routed(''),{}],
  shell:[routed(' render=client'),{web_routes:{client_shell:true}}],
};

for(const [kind,[source,config]] of Object.entries(kinds))test(`an unanswered resource with a closed gate is not current: ${kind}`,async()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-current-gate-')),out=join(root,'site'),errors=[];
  let browser,server;
  try{
    mkdirSync(join(root,'app'));
    writeFileSync(join(root,'app/app.contract'),source);
    writeFileSync(join(root,'app/app.json'),JSON.stringify({name:'Rows',app:{id:'dev.exact.rows',name:'Rows'},...config}));
    const built=Bun.spawnSync([cli,'--static-web','build',join(root,'app'),'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
    const {regions}=JSON.parse(built.stdout).result;
    expect([!!regions,!!regions?.client_shell]).toEqual([kind!=='whole',kind==='shell']);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:req=>{
      const {pathname}=new URL(req.url);
      return new Response(Bun.file(join(out,pathname.endsWith('.js')?pathname:kind==='split'?pathname+'/index.html':'index.html')));
    }});
    browser=await suiteBrowser();
    const page=await browser.newPage();
    page.on('pageerror',error=>errors.push(error.message));
    page.setDefaultTimeout(4000);
    await page.route('https://rows.example/**',route=>route.fulfill({
      headers:{'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'},contentType:'application/json',
      body:route.request().url().endsWith('/dishes')?'[{"id":1,"name":"Soup"}]':'{"id":1,"name":"Soup"}',
    }));
    await page.goto(new URL(kind==='split'?'/list':'/',server.url).href);
    // The shell loads this view when the link first opens it.
    if(kind==='shell')await page.getByRole('link').click();
    const shows=text=>page.waitForFunction(text=>document.querySelector('[data-testid=dishes]')?.textContent===text,text)
      .catch(()=>expect(errors).toEqual(['no error, but the text is not '+text]));
    await shows('old');
    await page.getByRole('button',{name:'Sign in'}).click();
    await shows('current');
    await page.getByRole('button',{name:'Sign out'}).click();
    await shows('old');
    expect(errors).toEqual([]);
  }finally{
    await browser?.close();
    server?.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
},30000);
