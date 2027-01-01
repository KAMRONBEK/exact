import {expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {until,webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);

const source=presentation=>`routes nav:
  home "/"
    about "/about"
component App:
  state draft = "**first**"
  state more = false
  state count = 0
  state mode = ""
  action edit(text: string):
    draft = text
  action toggle:
    more = !more
  action bump:
    count = count + 1
  action sheet:
    mode = "modal"
  action about:
    nav = push(nav, "/about")
  action leave:
    nav = back(nav)
  view:
    main navigationKey=\`\${top(nav).id}\`:
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\` navigationPresentation=(visit.name == "about" ? ${presentation} : ""):
          if visit.name == "home":
            input value=draft input=edit aria-label="Draft"
            text draft markup="markdown" testId="preview"
            button "More" press=toggle
            button "About" press=about
            if more:
              text draft markup="markdown" testId="more"
          if visit.name == "about":
            button "Count" press=bump
            text count testId="count"
            button "Sheet" press=sheet
            button "Leave" press=leave
`;

// Serves a routed app whose Markdown reader answers its n-th request if `answer(n)` is true.
async function readerSite(client_shell,answer,run,{presentation='""',runs=true,contract=source(presentation),engine}={}){
  const root=mkdtempSync(join(tmpdir(),'exact-reader-retry-')),app=join(root,'app'),out=join(root,'site');
  let browser,server;
  const errors=[],asked=[];
  try{
    mkdirSync(app);
    writeFileSync(join(app,'app.json'),JSON.stringify({
      app:{id:'dev.exact.retry',name:'Retry'},name:'Retry',web_live_markdown:true,web_routes:{client_shell}
    }));
    writeFileSync(join(app,'app.contract'),contract);
    const built=Bun.spawnSync([cli,'--static-web','build',app,'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
    writeFileSync(out+'.json',built.stdout);
    const serve=staticPublication(out);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async req=>{
      const {pathname}=new URL(req.url),{found}=await serve(pathname);
      if(!found)return new Response('',{status:404});
      const headers={'Content-Type':!pathname.includes('.')?'text/html; charset=utf-8':pathname.endsWith('.wasm')?'application/wasm':'text/javascript','Cache-Control':'no-store'};
      if(found.policy)headers['Content-Security-Policy']=runs?found.policy:found.policy.replaceAll("'wasm-unsafe-eval'",'');
      // A browser keeps this refusal, so only a request that passes its cache gets another answer.
      if(pathname.endsWith('.wasm')&&!answer(asked.push(pathname)))return new Response('missing',{status:404,headers:{...headers,'Cache-Control':'max-age=31536000'}});
      return new Response(found.body,{headers});
    }});
    browser=await suiteBrowser(engine);
    const page=await browser.newPage();
    page.on('pageerror',error=>errors.push(error.message));
    page.setDefaultTimeout(4000);
    // The reader asks again after a pause. Only the test moves this clock.
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    const refused=n=>until(()=>page.evaluate(n=>globalThis.refusals>=n,n),'refusal '+n);
    await page.addInitScript(()=>{
      globalThis.refusals=globalThis.requests=0;
      const ask=fetch;
      globalThis.fetch=(...args)=>{
        if(String(args[0]).endsWith('.wasm'))requests++;
        const reply=ask(...args);
        // A task later, the page has handled the refusal.
        reply.catch(()=>{const {port1,port2}=new MessageChannel();port1.onmessage=()=>refusals++;port2.postMessage(0);});
        return reply;
      };
    });
    // A request that the page has just made may not have reached the server.
    const quiet=async n=>{
      expect(await page.evaluate(()=>requests)).toBe(n);
      expect(asked.length).toBe(n);
    };
    await run({page,asked,refused,quiet,url:path=>new URL(path,server.url).href,
      reads:(id,text)=>until(async()=>await page.getByTestId(id).textContent()===text,id+'='+text)});
    expect(errors).toEqual([]);
  }finally{
    await browser?.close();
    server?.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
}

for(const shell of [false,true])test('the Markdown reader is asked for again after a failure, client shell='+shell,async()=>{
  let available=3;
  await readerSite(shell,n=>n>=available,async({page,asked,refused,quiet,url,reads})=>{
    const press=name=>page.getByRole('button',{name,exact:true}).click();
    // Another text that mounts asks, a second after the failure at the earliest. An edit of the first one does not.
    await page.goto(url('/'));
    await page.getByLabel('Draft').fill('*draft*');
    await refused(1);
    await reads('preview','*draft*');
    await press('More');
    await reads('more','*draft*');
    await page.clock.runFor(999);
    await quiet(1);
    await page.clock.runFor(1);
    await refused(2);
    await page.clock.runFor(1500);
    await page.getByLabel('Draft').fill('**draft**');
    await reads('preview','**draft**');
    await quiet(2);
    await press('More');
    await press('More');
    await page.clock.runFor(1);
    await reads('preview','draft');
    await reads('more','draft');
    await press('More');
    await press('More');
    await reads('more','draft');
    await page.evaluate(()=>dispatchEvent(new Event('online')));
    await page.clock.runFor(60000);
    await quiet(3);

    // A connection that is back asks at once.
    asked.length=0;
    available=2;
    await page.goto(url('/'));
    await page.getByLabel('Draft').fill('*draft*');
    await refused(1);
    await reads('preview','*draft*');
    await quiet(1);
    await page.evaluate(()=>dispatchEvent(new Event('online')));
    await reads('preview','draft');
    await quiet(2);

    // Each pause is twice as long as the one before, up to an hour. A connection that is back starts over.
    asked.length=0;
    available=17;
    await page.goto(url('/'));
    await page.getByLabel('Draft').fill('*draft*');
    const pauses=async(first,seconds)=>{
      for(const [i,pause] of seconds.entries()){
        await refused(first+i);
        await page.clock.fastForward(pause*1000-1);
        await quiet(first+i);
        await page.clock.fastForward(1);
        await until(()=>asked.length===first+i+1,'request '+(first+i+1));
      }
    };
    await pauses(1,[2,4,8,16,32,64,128,256,512,1024,2048,3600,3600]);
    await refused(14);
    await page.evaluate(()=>dispatchEvent(new Event('online')));
    await pauses(15,[2,4]);
    await reads('preview','draft');
    await page.clock.runFor(60000);
    await quiet(17);
  });
},30000);

for(const shell of [false,true])test('a covered page does not load the Markdown reader, client shell='+shell,async()=>{
  let available=1;
  await readerSite(shell,n=>n>=available,async({page,asked,refused,quiet,url,reads})=>{
    const press=name=>page.getByRole('button',{name,exact:true}).click();
    const online=()=>page.evaluate(()=>dispatchEvent(new Event('online')));
    await page.goto(url('/about'));
    await press('Count');
    await reads('count','1');
    await online();
    await page.clock.runFor(60000);
    await quiet(0);
    await press('Leave');
    await reads('preview','first');
    await quiet(1);

    // A page that asked in vain waits while another covers it.
    asked.length=0;
    available=2;
    await page.goto(url('/'));
    await page.getByLabel('Draft').fill('*draft*');
    await refused(1);
    await press('About');
    await press('Count');
    await online();
    await page.clock.runFor(60000);
    await quiet(1);
    await press('Leave');
    await reads('preview','draft');
    await quiet(2);
  });
},30000);

test('a page below an open sheet loads the Markdown reader',async()=>{
  for(const shell of [false,true])await readerSite(shell,()=>true,async({page,quiet,url,reads})=>{
    await page.goto(url('/about'));
    await page.getByRole('button',{name:'Count'}).click();
    await reads('preview','first');
    await quiet(1);
  },{presentation:'"modal"'});
},30000);

test('a page loads the Markdown reader when the page above it becomes a sheet',async()=>{
  for(const shell of [false,true])await readerSite(shell,()=>true,async({page,quiet,url,reads})=>{
    await page.goto(url('/about'));
    await page.getByRole('button',{name:'Count'}).click();
    await reads('count','1');
    await quiet(0);
    await page.getByRole('button',{name:'Sheet'}).click();
    await reads('preview','first');
    await quiet(1);
  },{presentation:'mode'});
},30000);

test('a Markdown reader that the browser refuses to run is not asked for again',async()=>{
  for(const shell of [false,true])await readerSite(shell,()=>true,async({page,quiet,url,reads})=>{
    const warned=page.waitForEvent('console',{predicate:message=>message.text().includes('could not load live Markdown')});
    await page.goto(url('/'));
    await page.getByLabel('Draft').fill('*draft*');
    await warned;
    await page.getByRole('button',{name:'More'}).click();
    await reads('more','*draft*');
    await page.evaluate(()=>dispatchEvent(new Event('online')));
    await page.clock.runFor(60000);
    await quiet(1);
  },{runs:false});
},30000);

const listReader=`routes nav:
  home "/" split Home width=320:
    about "/about" About:
      note "/about/note" modal Note
component App:
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      outlet
component Home:
  state draft = "**first**"
  action edit(text: string):
    draft = text
  view:
    column position="absolute" inset=0:
      input value=draft input=edit aria-label="Draft"
      text draft markup="markdown" testId="preview"
component About:
  view:
    column position="absolute" inset=0:
      text "About"
component Note:
  state count = 0
  action bump:
    count = count + 1
  view:
    column position="absolute" inset=0:
      button "Count" press=bump
      text count testId="count"
`;
test('a list loads the Markdown reader when a wider window shows it below a sheet',async()=>{
  for(const shell of [false,true])await readerSite(shell,()=>true,async({page,quiet,url,reads})=>{
    await page.setViewportSize({width:500,height:700});
    await page.goto(url('/about/note'));
    await page.getByRole('button',{name:'Count'}).click();
    await reads('count','1');
    await reads('preview','**first**');
    await quiet(0);
    await page.setViewportSize({width:1000,height:700});
    await reads('preview','first');
    await quiet(1);
  },{contract:listReader});
},30000);

// The list of a hand-written split below a page and a sheet. An even count takes its column away.
const below=split=>`routes nav:
  home "/"
    about "/about"
      note "/about/note"
component App:
  state draft = ""
  state count = 0
  action bump:
    draft = "**first**"
    count = count + 1
  view:
    main navigationKey=\`\${top(nav).id}\`:
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          column navigationKey=\`\${visit.id}\` navigationSplit=${split}:
            text draft markup="markdown" testId="preview"
        if visit.name == "about":
          column navigationKey=\`\${visit.id}\`:
            text "About"
        if visit.name == "note":
          column navigationKey=\`\${visit.id}\` navigationPresentation="modal":
            button "Count" press=bump
`;
// Two tabs whose pages are inert by their own attribute.
const tabs=(split='')=>`routes nav:
  tab home "/"${split}
  tab other "/other"
component App:
  state draft = ""
  state count = 0
  action bump:
    draft = "**first**"
    count = count + 1
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Count" press=bump
      button "Home" press=pick("home")
      button "Other" press=pick("other")
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=\`\${visit.id}\` inert=true:
            if visit.name == "home":
              text draft markup="markdown" testId="preview"
`;
const press=name=>page=>page.getByRole('button',{name,exact:true}).click();
const width=width=>page=>page.setViewportSize({width,height:700});
for(const [name,path,contract,cover,show] of [
  ['the window grows','/about/note',below(320),width(500),width(1000)],
  ['its list gets a width','/about/note',below('(count % 2 == 1 ? "320" : "0")'),press('Count'),press('Count')],
  ['its tab is selected','/',tabs(),press('Other'),press('Home')],
  ['its tab with a split is selected','/',tabs(' split width=280 minWidth=600:\n    detail "/detail"'),press('Other'),press('Home')],
])test('an inert page that could not ask while it was covered asks when '+name,async()=>{
  for(const shell of [false,true])await readerSite(shell,n=>n>1,async({page,refused,quiet,url,reads})=>{
    await width(1000)(page);
    await page.goto(url(path));
    await press('Count')(page);
    await refused(1);
    await cover(page);
    const preview=page.getByTestId('preview');
    await until(()=>preview.evaluate(node=>!node.checkVisibility({visibilityProperty:true})),'the covered page');
    await page.clock.runFor(60000);
    await quiet(1);
    await reads('preview','**first**');
    await show(page);
    await reads('preview','first');
    await quiet(2);
  },{contract});
},30000);

for(const engine of ['chromium','firefox','webkit']){
  test('a narrow split detail waits for its list before loading the reader in '+engine,async()=>{
    await readerSite(false,()=>true,async({page,quiet,url,reads})=>{
      await width(500)(page);
      await page.goto(url('/about'));
      await reads('preview','**first**');
      expect(await page.locator('link[rel=preload][href*="reader."]').count()).toBe(0);
      await quiet(0);
      await width(1000)(page);
      await reads('preview','first');
      await quiet(1);
    },{contract:listReader,engine});
  },30000);

  for(const [kind,button,panel] of [
    ['dialog','press=open','dialog id="preview" aria-label="Preview"'],
    ['popover','popovertarget="preview"','column id="preview" popover="auto"'],
  ])for(const inline of [false,true])test(`a closed ${kind} waits to start the ${inline?'inline':'shared'} reader in ${engine}`,async()=>{
    const routes=inline?'':'routes nav:\n  home "/"\n    about "/about"\n';
    const contract=`${routes}component App:
  state draft = "**first**"
  action edit(value: string):
    draft = value
  ${kind==='dialog'?'action open:\n    showModal("preview")':''}
  view:
    column:
      input value=draft input=edit aria-label="Draft"
      button "Preview" ${button}
      ${panel}:
        text draft markup="markdown" testId="preview"
`;
    await readerSite(false,()=>true,async({page,quiet,url,reads})=>{
      // An inline reader can start without making a request.
      await page.addInitScript(()=>{
        globalThis.starts=0;
        const start=WebAssembly.instantiate;
        WebAssembly.instantiate=(...args)=>{starts++;return start(...args);};
      });
      await page.goto(url('/'));
      await page.getByRole('textbox').fill('**second**');
      await quiet(0);
      expect(await page.evaluate(()=>starts)).toBe(0);
      expect(await page.locator('link[rel=preload][href*="reader."]').count()).toBe(0);
      await reads('preview','**second**');
      await press('Preview')(page);
      await reads('preview','second');
      await quiet(inline?0:1);
      expect(await page.evaluate(()=>starts)).toBe(1);
    },{contract,engine});
  },30000);
}
