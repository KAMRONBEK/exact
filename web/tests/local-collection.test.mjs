import {afterAll,beforeAll,expect,test} from 'bun:test';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {chromium,firefox,webkit} from 'playwright-core';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const exact = webPublisher(process.env.EXACT_WEB_PUBLISHER);
const fixture=join(root,'apps/notes/fixtures/local');
const source = readFileSync(join(fixture, 'app.contract'), 'utf8');
const manifest=JSON.parse(readFileSync(join(fixture,'app.json')));
const tmp=mkdtempSync(join(tmpdir(),'exact-notes-'));
function publish(text,name,settings=manifest) {
  writeFileSync(join(tmp,'app.contract'),text);
  writeFileSync(join(tmp,'app.json'),JSON.stringify(settings));
  const checked=JSON.parse(execFileSync(exact,['check','web','app.contract','--json'],{cwd:tmp}).toString());
  expect(checked.result.ok).toBe(true);
  execFileSync(exact,['--static-web','build','.', '--out',join(tmp,name)],{cwd:tmp});
  return join(tmp,name);
}
let first,second;
beforeAll(()=>{
  first=publish(source,'first');
  const next=source.replace('title: string,','title: string, color: string = "blue", label: string?,')
    .replaceAll('Note(', 'Note(label=none, ')
    .replace('text n.title','text n.title testId=`color-${n.color}`');
  second=publish(next,'second');
},180000);
afterAll(()=>rmSync(tmp,{recursive:true,force:true}));

function serve(site=first){
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(req){
    const file=new URL(req.url).pathname.slice(1)||'index.html';
    return new Response(Bun.file(join(site,file)),{headers:{'Cache-Control':'no-store'}});
  }});
  return {server,upgrade(){site=second;}};
}
async function add(page,title){
  await page.getByTestId('draft').fill(title);
  await page.getByTestId('add').click();
  await page.getByTestId('open-'+title).waitFor();
}
async function rows(page){
  return page.locator('[data-testid^="row-"]').evaluateAll(nodes=>nodes.map(n=>[n.dataset.testid,n.innerText.trim()]));
}
for(const engine of [chromium,firefox,webkit])test(engine.name()+' signed-out Notes',async()=>{
  const {server,upgrade}=serve();
  const browser=await engine.launch();
  try{
    const context=await browser.newContext();
    const page=await context.newPage();
    page.setDefaultTimeout(20000);
    page.on('pageerror',e=>console.error(e));
    await page.goto(server.url.href);
    await add(page,'first');
    await add(page,'second');
    const before=await rows(page);
    expect(before.map(r=>r[1])).toEqual(['second','first']);
    for(const [key] of before)expect(key).toMatch(/^row-[a-f0-9]{32}$/);
    await page.getByTestId('open-first').click();
    await page.getByTestId('title').fill('edited');
    await page.getByTestId('save').click();
    await page.getByTestId('open-edited').waitFor();
    await page.getByTestId('done').click();
    const expected=[[before[1][0],'edited'],before[0]];
    expect(await rows(page)).toEqual(expected);
    await page.reload();
    await page.getByTestId('open-edited').waitFor();
    expect(await rows(page)).toEqual(expected);
    upgrade();
    const a=await context.newPage(),b=await context.newPage();
    await Promise.all([a,b].map(async tab=>{
      await tab.goto(server.url.href);
      await tab.getByTestId('open-edited').waitFor();
      expect(await rows(tab)).toEqual(expected);
      expect(await tab.getByTestId('color-blue').count()).toBe(2);
    }));
    // The old publisher still has an open connection. It cannot erase the new fields.
    await page.getByTestId('draft').fill('stale');
    await page.getByTestId('add').click();
    await page.getByTestId('add-failed').waitFor();
    expect(await page.getByTestId('draft').inputValue()).toBe('stale');
    await page.close();
    await context.setOffline(true);
    await Promise.all([add(a,'left'),add(b,'right')]);
    await a.getByTestId('open-right').waitFor();
    await b.getByTestId('open-left').waitFor();
    for(const tab of [b,a]){
      await tab.bringToFront();
      await tab.waitForFunction(()=>document.querySelectorAll('[data-testid^="row-"]').length===4);
    }
    expect(await rows(a)).toEqual(await rows(b));
    expect((await rows(a)).length).toBe(4);
    await a.evaluate(()=>{
      const add=IDBObjectStore.prototype.add;
      IDBObjectStore.prototype.add=()=>{
        IDBObjectStore.prototype.add=add;
        throw new DOMException('full','QuotaExceededError');
      };
    });
    await a.getByTestId('draft').fill('keep');
    await a.getByTestId('add').click();
    await a.getByTestId('add-failed').waitFor();
    expect(await a.getByTestId('unavailable').isVisible()).toBe(false);
    expect(await a.getByTestId('draft').inputValue()).toBe('keep');
    expect(await a.getByTestId('add-failed').innerText()).toContain('full');
    expect(await rows(a)).toEqual(await rows(b));
    await a.getByTestId('add').click();
    await a.getByTestId('open-keep').waitFor();
    expect(await a.getByTestId('add-failed').count()).toBe(0);
    expect(await a.getByTestId('unavailable').count()).toBe(0);
  }finally{await browser.close();server.stop(true);}
},180000);

test('reopen after the browser closes during an edit',async()=>{
  const {server}=serve();
  const launch=()=>chromium.launchPersistentContext(join(tmp,'profile'));
  let context=await launch();
  try{
    const page=await context.newPage();
    await page.goto(server.url.href);
    await add(page,'saved');
    const saved=await rows(page);
    // Keep the transaction alive after the insert, before its commit.
    await page.evaluate(()=>{
      const insert=IDBObjectStore.prototype.add;
      IDBObjectStore.prototype.add=function(...args){
        const request=insert.apply(this,args);
        request.addEventListener('success',event=>{
          // Hold the writer before it can request an explicit commit.
          event.stopImmediatePropagation();
          const hold=()=>{this.get(request.result).onsuccess=hold;};
          hold();
          window.inserted=true;
        });
        return request;
      };
    });
    await page.getByTestId('draft').fill('interrupted');
    await page.getByTestId('add').click();
    await page.waitForFunction(()=>window.inserted);
    await context.close();
    context=await launch();
    const opened=await context.newPage();
    await opened.goto(server.url.href);
    await opened.getByTestId('open-saved').waitFor();
    expect(await rows(opened)).toEqual(saved);
  }finally{await context.close();server.stop(true);}
},120000);

test('two lists share an atomic edit, a made key and an offline publication',async()=>{
  const two=source.replace('type Clock','collection copies: Note key id origin:\n  order (title desc)\n\ntype Clock')
    .replace('  action open',`    write copies.put(Note(id=added.id,title=draft,updatedAt=0))
  action rename(k: string):
    write copies.set(k, title=draft)
  action erase(k: string):
    write copies.remove(k)
  action open`)+`      list virtualized=true height=192 estimated-item-height=48 testId="copies":
        for n in copies:
          row height=48 testId=\`copy-\${n.id}\`:
            button "Rename" press=rename(n.id) testId=\`rename-\${n.title}\`
            button "Erase" press=erase(n.id) testId=\`erase-\${n.title}\`
`;
  const site=publish(two,'offline',{...manifest,host:{web:{offline:true}}});
  const {server}=serve(site);
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href);
    await page.evaluate(()=>navigator.serviceWorker.ready.then(()=>true));
    await add(page,'A');
    const id=(await rows(page))[0][0].slice(4);
    await page.getByTestId('copy-'+id).waitFor();
    await page.context().setOffline(true);
    await page.reload();
    await page.getByTestId('copy-'+id).waitFor();
    await page.getByTestId('draft').fill('Z');
    await page.getByTestId('rename-A').click();
    await page.getByTestId('erase-Z').click();
    await page.getByTestId('copy-'+id).waitFor({state:'detached'});
    expect(await rows(page)).toEqual([['row-'+id,'A']]);
  }finally{await browser.close();server.stop(true);}
},120000);

test('blocked, full, damaged and newer stores leave the draft available',async()=>{
  const {server}=serve();
  const browser=await chromium.launch();
  try{
    for(const reason of ['blocked','full','damaged','newer']){
      const page=await browser.newPage();
      if(reason==='full'){
        const cdp=await page.context().newCDPSession(page);
        await cdp.send('Storage.overrideQuotaForOrigin',{origin:server.url.origin,quotaSize:1});
      }else if(reason==='blocked'){
        await page.addInitScript(()=>{
          IDBFactory.prototype.open=()=>{throw new DOMException('blocked','SecurityError');};
        });
      }else{
        await page.goto(server.url.href);
        await add(page,'original');
        await page.goto('about:blank');
        await page.route('**/empty',route=>route.fulfill({contentType:'text/html',body:'<!doctype html>'}));
        await page.goto(server.url.href+'empty');
        await page.evaluate(async reason=>{
          const [{name}]=await indexedDB.databases();
          await new Promise((resolve,reject)=>{
            const open=indexedDB.open(name,reason==='newer'?2:1);
            open.onerror=()=>reject(open.error);
            open.onsuccess=()=>{
              const db=open.result;
              if(reason==='damaged'){
                const tx=db.transaction('catalog','readwrite');
                tx.objectStore('catalog').clear();
                tx.oncomplete=()=>resolve();
              }else resolve();
              db.close();
            };
          });
        },reason);
      }
      await page.goto(server.url.href);
      await page.getByTestId('unavailable').waitFor();
      await page.getByTestId('draft').fill('keep');
      await page.getByTestId('add').click();
      await page.getByTestId('add-failed').waitFor();
      expect(await page.getByTestId('draft').inputValue()).toBe('keep');
      expect(await rows(page)).toEqual([]);
      await page.close();
    }
  }finally{await browser.close();server.stop(true);}
},180000);

test('two publications under separate directories keep separate rows',async()=>{
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response(Bun.file(join(first,'index.html')))});
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href+'one/');
    await add(page,'one');
    await page.goto(server.url.href+'two/');
    await add(page,'two');
    expect((await rows(page)).map(r=>r[1])).toEqual(['two']);
    await page.goto(server.url.href+'one/');
    await page.getByTestId('open-one').waitFor();
    expect((await rows(page)).map(r=>r[1])).toEqual(['one']);
  }finally{await browser.close();server.stop(true);}
},120000);

test('a mixed app identifies the account collection at its declaration',()=>{
  const mixed=source.replace('type Clock',`collection shared: Note key id origin:
  order (updatedAt desc)
  partition account keep-sealed

type Clock`);
  writeFileSync(join(tmp,'app.contract'),mixed);
  const check=Bun.spawnSync([exact,'check','web','app.contract','--json'],{cwd:tmp});
  expect(check.exitCode).toBe(1);
  const finding=JSON.parse(check.stdout.toString()).findings[0];
  expect(finding.message).toContain('shared');
  expect(finding.message).toContain('without a partition');
  expect(finding.range.line).toBe(mixed.split('\n').findIndex(s=>s.startsWith('collection shared'))+1);
},30000);

test('two presses before navigation both reach storage',async()=>{
  const {server}=serve();
  const browser=await chromium.launch();
  try{
    const context=await browser.newContext();
    let page=await context.newPage();
    await context.addInitScript(()=>{
      const start=IDBDatabase.prototype.transaction;
      IDBDatabase.prototype.transaction=function(...args){
        window.connection=this;
        return start.apply(this,args);
      };
    });
    let seed=1218;
    for(let i=0;i<200;i++){
      await page.goto(server.url.href);
      await page.getByTestId('draft').fill(String(i));
      seed=(Math.imul(seed,1664525)+1013904223)>>>0;
      await page.evaluate(([delay,reopening])=>{
        setTimeout(()=>{
          if(reopening){
            IDBFactory.prototype.open=()=>({});
            connection.dispatchEvent(new Event('versionchange'));
          }
          const press=()=>document.querySelector('[data-testid=add]').click();
          press();
          press();
          location.href='about:blank';
        },delay);
      },[seed%7,i%8===0]);
      await page.waitForURL('about:blank');
      if(i%10===0){
        await page.close();
        page=await context.newPage();
      }
      await page.goto(server.url.href);
      await page.getByTestId('draft').waitFor();
      const count=await page.evaluate(async()=>{
        const [{name}]=await indexedDB.databases();
        const open=indexedDB.open(name);
        return new Promise(resolve=>{open.onsuccess=()=>{
          const db=open.result;
          db.transaction('rows').objectStore('rows').count().onsuccess=e=>resolve(e.target.result);
          db.close();
        };});
      });
      expect(count).toBe(2*(i+1));
    }
  }finally{await browser.close();server.stop(true);}
},240000);

test('failed installation retries on focus and a version change reopens',async()=>{
  const {server}=serve();
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.addInitScript(()=>{
      const open=IDBFactory.prototype.open;
      IDBFactory.prototype.open=()=>{throw new DOMException('blocked','SecurityError');};
      window.resume=()=>IDBFactory.prototype.open=open;
    });
    await page.goto(server.url.href);
    await page.getByTestId('unavailable').waitFor();
    await page.evaluate(()=>{resume();dispatchEvent(new Event('focus'));});
    await page.getByTestId('unavailable').waitFor({state:'detached',timeout:3000});
    await add(page,'one');
    await page.evaluate(async()=>{
      const [{name}]=await indexedDB.databases();
      await new Promise(resolve=>indexedDB.deleteDatabase(name).onsuccess=resolve);
    });
    await page.getByTestId('open-one').waitFor({state:'detached',timeout:3000});
    await add(page,'two');
  }finally{await browser.close();server.stop(true);}
},30000);

test('nested turns, a thrown action and ties leave the authored values intact',async()=>{
  const html=readFileSync(join(first,'index.html'),'utf8').replace('const localAll=',`
    window.probe=()=>{
      const put=id=>localPoint(localAll[0],'Put',[id,id,7],['id','title','updatedAt']);
      turn(()=>{put('discard');throw Error('stop');});
      turn(()=>{put('a');turn(()=>{});put('b');});
    };
    const localAll=`);
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response(html,{headers:{'Content-Type':'text/html'}})});
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href);
    await page.getByTestId('draft').waitFor();
    await page.evaluate(()=>probe());
    await page.getByTestId('open-b').waitFor();
    expect(await rows(page)).toEqual([['row-a','a'],['row-b','b']]);
    await page.evaluate(async()=>{
      const [{name}]=await indexedDB.databases();
      await new Promise(resolve=>indexedDB.open(name,2).onsuccess=resolve);
    });
    await page.getByTestId('unavailable').waitFor();
    await page.getByTestId('add').click();
    await page.getByTestId('add-failed').waitFor();
    expect(await page.getByTestId('add-failed').innerText()).toContain('newer publication');
  }finally{await browser.close();server.stop(true);}
},60000);

async function visitForm(name,site,engine){
  const {server}=serve(site);
  const browser=await engine.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href);
    await page.getByTestId('draft').waitFor();
    if(name==="unequal")await page.addStyleTag({content:'[data-testid^=row-]{height:84px!important}[data-testid^=row-][data-testid$="1"]{height:65px!important}'});
    let seed=1218;
    const order=Array.from({length:400},(_,i)=>i);
    for(let i=399;i>0;i--){
      seed=(Math.imul(seed,1664525)+1013904223)>>>0;
      const j=seed%(i+1);
      [order[i],order[j]]=[order[j],order[i]];
    }
    await page.evaluate(async order=>{
      const [{name}]=await indexedDB.databases();
      const open=indexedDB.open(name);
      await new Promise(resolve=>open.onsuccess=resolve);
      const db=open.result,tx=db.transaction(['catalog','rows'],'readwrite');
      const meta=tx.objectStore('catalog');
      meta.get('collections').onsuccess=event=>{
        const state=event.target.result;
        state.notes.count=400;
        meta.put(state,'collections');
        for(const i of order){
          const id=String(i);
          tx.objectStore('rows').put({name:'notes',id,rank:-i,tie:new TextEncoder().encode(id),row:{id,title:id,updatedAt:i}});
        }
      };
      await new Promise(resolve=>tx.oncomplete=resolve);
      db.close();
      dispatchEvent(new Event('focus'));
    },order);
    await page.getByTestId('row-399').waitFor({timeout:5000});
    if(name==='fixed'){
      await page.getByTestId('notes').evaluate(node=>{
        const rail=node.firstElementChild;
        window.blank=false;
        const read=IDBIndex.prototype.getAll;
        IDBIndex.prototype.getAll=function(...args){
          const result=read.apply(this,args);
          result.addEventListener('success',()=>{
            window.overlap=node.querySelector('[data-testid=row-314]');
            result.transaction.addEventListener('complete',()=>window.shifted=true);
          });
          return result;
        };
        new MutationObserver(()=>{if(!rail.children.length)window.blank=true;}).observe(rail,{childList:true});
        node.scrollTop=85*48;
      });
      await page.getByTestId('row-314').waitFor();
      await page.waitForFunction(()=>window.shifted,null,{timeout:3000});
      expect(await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>{
        resolve(!window.blank&&window.overlap?.isConnected);
      })))).toBe(true);
    }
    for(const id of [399,0,399]){
      await page.getByTestId('notes').evaluate((node,id)=>node.scrollTop=id?0:node.scrollHeight,id);
      await page.waitForFunction(id=>{
        const port=document.querySelector('[data-testid=notes]');
        if(!id)port.scrollTop=port.scrollHeight;
        const row=document.querySelector('[data-testid=row-'+id+']');
        if(!row)return false;
        const box=row.getBoundingClientRect(),view=port.getBoundingClientRect();
        return box.bottom>view.top&&box.top<view.bottom;
      },id,{timeout:10000});
      const mounted=await rows(page);
      const ids=mounted.map(([key])=>Number(key.slice(4)));
      expect(ids).toEqual(ids.map((_,i)=>ids[0]-i));
      await page.waitForFunction(()=>{
        const items=[...document.querySelectorAll('[data-testid^=row-]')].map(n=>n.getBoundingClientRect()).sort((a,b)=>a.top-b.top);
        return items.length>1&&items.every((item,i)=>!i||item.top>=items[i-1].bottom-1);
      },null,{timeout:3000});
    }
  }finally{await browser.close();server.stop(true);}
}

test('a published route tree shares one store across direct and linked visits',async()=>{
  const routes=`routes nav:
  home "/book" render=build
  detail "/book/note/7" render=build
  entry "/book/entry/:id" render=request
  notfound render=build

`;
  const site=publish(routes+source.replace('      if failed(notes):',`      link href=path("detail"):
        text "Detail"
      if failed(notes):`),'routes');
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(req){
    const path=new URL(req.url).pathname;
    const file=path==='/book/entry/7'?process.env.EXACT_LOCAL_REQUEST||join(site,'routes/2.html'):
      join(site,path.endsWith('index.html')?path:path+'/index.html');
    return new Response(Bun.file(file),{headers:{'Content-Type':'text/html'}});
  }});
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    page.setDefaultTimeout(6000);
    await page.goto(server.url.origin+'/book');
    await add(page,'linked');
    await page.getByText('Detail',{exact:true}).click();
    await page.waitForURL('**/book/note/7');
    await page.getByTestId('open-linked').waitFor();
    const saved=await rows(page);
    for(const path of ['/book/note/7/','/book/note/7/index.html','/book/index.html','/book/entry/7']){
      await page.goto(server.url.origin+path);
      await page.getByTestId('open-linked').waitFor();
      expect(await rows(page)).toEqual(saved);
      if(path.endsWith('entry/7')&&process.env.EXACT_LOCAL_REQUEST){
        await page.getByText('On this device',{exact:true}).waitFor();
      }
    }
  }finally{await browser.close();server.stop(true);}
},90000);

test('a queued mutation can publish beside a collection',async()=>{
  const site=publish(source.replace('component Notebook:',`source rename(title: string) -> Note:
  url "https://feed.example/notes"
  method "POST"
  body json

component Notebook:
  mutation remote as shape Note queue
  action sendNote:
    send remote = rename(draft)`).replace('      if failed(notes):',`      button "Send" press=sendNote
      if failed(notes):`),'queued');
  const {server}=serve(site);
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href);
    await add(page,'local');
    expect((await rows(page)).length).toBe(1);
  }finally{await browser.close();server.stop(true);}
},60000);

test('two surviving tabs finish an interrupted multi-row action once',async()=>{
  const site=publish(source.replace('  action open(n: Note):',`    write notes.add(Note(title="pair",updatedAt=0))
  action open(n: Note):`),'pair');
  const {server}=serve(site);
  const browser=await chromium.launch();
  try{
    const context=await browser.newContext();
    const [sender,...peers]=await Promise.all([0,1,2].map(async()=>{
      const page=await context.newPage();
      await page.goto(server.url.href);
      await page.getByTestId('draft').waitFor();
      return page;
    }));
    await sender.getByTestId('draft').fill('one');
    await sender.evaluate(()=>{
      document.querySelector('[data-testid=add]').click();
      location.href='about:blank';
    });
    await sender.waitForURL('about:blank');
    await Promise.all(peers.map(async page=>{
      await page.getByTestId('open-pair').waitFor({timeout:10000});
      expect((await rows(page)).map(row=>row[1])).toEqual(['one','pair']);
      expect(await page.getByTestId('unavailable').count()).toBe(0);
    }));
    expect(await rows(peers[0])).toEqual(await rows(peers[1]));
  }finally{await browser.close();server.stop(true);}
},60000);

test('an incompatible collection does not block its sibling',async()=>{
  const site=publish(source.replace('type Clock',`collection copies: Note key id origin:
  order (title desc)

type Clock`).replace('  action open(n: Note):',`  action copy:
    write copies.add(Note(title=draft,updatedAt=0))
  action open(n: Note):`).replace('      if failed(notes):',`      button "Copy" press=copy testId="copy"
      if failed(notes):`)+`      list virtualized=true height=192 estimated-item-height=48 testId="copies":
        for n in copies:
          row height=48:
            text n.title testId="copied"
`,'sibling');
  let current=first;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response(Bun.file(join(current,'index.html')))});
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    page.setDefaultTimeout(6000);
    await page.goto(server.url.href);
    await add(page,'original');
    await page.evaluate(async()=>{
      const [{name}]=await indexedDB.databases();
      const open=indexedDB.open(name);
      await new Promise(resolve=>open.onsuccess=resolve);
      const db=open.result,tx=db.transaction('catalog','readwrite');
      const meta=tx.objectStore('catalog');
      meta.get('collections').onsuccess=event=>{
        const catalog=event.target.result;
        catalog.notes.shape.desc=false;
        meta.put(catalog,'collections');
      };
      await new Promise(resolve=>tx.oncomplete=resolve);
      db.close();
    });
    current=site;
    await page.reload();
    await page.getByTestId('unavailable').waitFor();
    await page.getByTestId('draft').fill('separate');
    await page.getByTestId('copy').click();
    await page.getByTestId('copied').waitFor();
    await page.reload();
    expect(await page.getByTestId('copied').innerText()).toBe('separate');
  }finally{await browser.close();server.stop(true);}
},60000);

const forms={
  capped:source.replace('row height=48','row max-height=48'),
  horizontal:source.replace('height=384','height=384 display="flex" flex-direction="row" width=384 estimated-item-width=48').replace('row height=48','row width=48 height=48'),
  gap:source.replace('height=384','height=384 gap=8'),
  overflow:source.replace('height=384','height=384 overflow="hidden"'),
  component:source.split('          row height')[0]+'          NoteRow(n=n)\n\ncomponent NoteRow(n: Note):\n  view:\n    row height=48 testId=`row-${n.id}`:\n      text n.title\n',
  header:source.replace('        for n','        text "Header"\n        for n'),
  footer:source+'        text "Footer"\n',
  document:source.replace('height=384 ',''),
  unequal:source.replace('row height=48','row padding=4'),
  fixed:source,
};
for(const [name,text] of Object.entries(forms))test('window form '+name,async()=>{
  writeFileSync(join(tmp,'app.contract'),text);
  const checked=Bun.spawnSync([exact,'check','web','app.contract','--json'],{cwd:tmp});
  const refusal={gap:'lower-collection-flow',overflow:'lower-collection-flow',horizontal:'lower-collection-estimate',
    header:'lower-collection-template',footer:'lower-collection-template',document:'type-collection-window',capped:'local collection'};
  if(refusal[name]){
    expect(checked.exitCode).toBe(1);
    expect(checked.stdout.toString()).toContain(refusal[name]);
    return;
  }
  const site=publish(text,name);
  expect(readFileSync(join(site,'index.html'),'utf8').includes('collection:localWindows[')).toBe(true);
  for(const engine of [chromium,firefox,webkit])await visitForm(name,site,engine);
},90000);
test('a shared route prefix may contain a semicolon',()=>{
  publish('routes nav:\n  home "/book;one" render=build\n  detail "/book;one/detail" render=build\n  notfound render=build\n\n'+source,'delimiter');
});
test('eight points per turn across two collections',()=>{
  const two=source.replace('type Clock','collection copies: Note key id origin:\n  order (title desc)\n\ntype Clock')
    .replace('  action open',Array.from({length:9},(_,i)=>'    write '+(i%2?'notes':'copies')+'.put(Note(id="'+i+'",title=draft,updatedAt=0))\n').join('')+'  action open')+
    '      list virtualized=true height=192 estimated-item-height=48:\n        for n in copies:\n          row height=48:\n            text n.title\n';
  writeFileSync(join(tmp,'app.contract'),two);
  const checked=Bun.spawnSync([exact,'check','web','app.contract','--json'],{cwd:tmp});
  expect(checked.stdout.toString()).toContain('eight points');
});
