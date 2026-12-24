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
