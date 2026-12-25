// What the guide's "Keep what loaded when a request fails" promises on the web: an answer
// stays beside its failure, and a live source loads by itself when the network is back.
import {expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const shown=name=>`      if current(${name}):
        text ${name}
      elif pending(${name}):
        text "Loading"
      if failed(${name}):
        text "Failed"
`;
const app=`source article() -> string:
  url "https://docs.example/article"
source feed() -> string:
  url "https://docs.example/feed"
  live
component App:
  resource body = article()
  resource news = feed()
  action reload:
    refresh body
    refresh news
  view:
    column testId="page":
${shown('body')}${shown('news')}      button "Reload" press=reload
`;
const manifest={app:{id:'dev.exact.offline',name:'Offline'}};

test('an answer outlasts a lost connection, and a live source asks again after it',async()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-offline-')),out=join(root,'site');
  let browser,server;
  try{
    mkdirSync(join(root,'app'));
    writeFileSync(join(root,'app/app.contract'),app);
    writeFileSync(join(root,'app/app.json'),JSON.stringify(manifest));
    const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',join(root,'app'),'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
    writeFileSync(out+'.json',built.stdout);
    const serve=staticPublication(out);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async req=>{
      const {found}=await serve(new URL(req.url).pathname);
      return found?new Response(found.body,{headers:{'Content-Type':found.type??'text/html; charset=utf-8'}}):new Response('',{status:404});
    }});
    browser=await suiteBrowser();
    for(const opened of ['online','offline']){
      const context=await browser.newContext(),page=await context.newPage(),errors=[];
      page.on('pageerror',error=>errors.push(error.message));
      page.setDefaultTimeout(8000);
      let up=opened==='online';
      await page.route('https://docs.example/**',route=>up
        ?route.fulfill({headers:{'Access-Control-Allow-Origin':'*'},contentType:'application/json',body:JSON.stringify(new URL(route.request().url()).pathname)})
        :route.abort('internetdisconnected'));
      const read=()=>page.getByTestId('page').innerText().then(text=>text.split('\n').filter(Boolean).slice(0,-1));
      const show=async want=>{
        await page.waitForFunction(want=>document.querySelector('[data-testid=page]')?.innerText.split('\n').filter(Boolean).slice(0,-1).join()===want,want.join())
          .catch(async()=>expect(await read(),`opened ${opened}`).toEqual(want));
      };
      await page.goto(server.url.href);
      if(up){
        await show(['/article','/feed']);
        up=false;
        await context.setOffline(true);
        await page.getByRole('button',{name:'Reload'}).click();
        await show(['/article','Failed','/feed','Failed']);
      }else{
        await context.setOffline(true);
        await show(['Failed','Failed']);
      }
      up=true;
      await context.setOffline(false);
      // Only a live source asks again by itself.
      await show(opened==='online'?['/article','Failed','/feed']:['Failed','/feed']);
      await page.getByRole('button',{name:'Reload'}).click();
      await show(['/article','/feed']);
      expect(errors).toEqual([]);
      await context.close();
    }
  }finally{
    await browser?.close();
    server?.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
},60000);
