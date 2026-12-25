import {test,expect} from 'bun:test';
import {readFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady} from './support/browser.mjs';
import {seed as replaceOnce} from './sources-seeds.mjs';
import {exerciseSource} from './support/exercise-source.mjs';

test('finite style leaves follow state and keyed rows in Chrome, with a swapped-leaf seed',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-finite-'));
 let browser,server;
 try{
  const output=resolve(temp,'page.html');
  const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','finite_values','--','--include-ignored'],{env:{...process.env,EXACT_FINITE_PAGE:output},stdout:'inherit',stderr:'inherit'});
  expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');
  let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){if(new URL(request.url).pathname==='/rows')return Response.json([{id:1,active:true},{id:2,active:false}]);return new Response(html.replaceAll('https://finite.example',`http://127.0.0.1:${server.port}`),{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');
  const send=(method,params={})=>browser.cdp.send(method,params,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  const observed=[];
  for(const seed of [false,true]){
   html=seed?original.replaceAll('color:#ff0000','color:#0000ff'):original;
   if(seed)expect(html).not.toBe(original);
   await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/?seed=${seed}`});
   await fixtureReady({evaluate},'finite rows',`!!document.querySelector('[data-testid="row-2"]')`);
   const read=`['state','row-1','row-2'].map(id=>{const s=getComputedStyle(document.querySelector('[data-testid="'+id+'"]'));return [s.color,s.fontWeight]})`;
   const before=await evaluate(read);await evaluate(`document.querySelector('[data-testid="flip"]').click()`);const after=await evaluate(read);
   const wanted=[[['rgb(0, 0, 255)','400'],['rgb(255, 0, 0)','400'],['rgb(0, 0, 255)','400']],[['rgb(255, 0, 0)','700'],['rgb(255, 0, 0)','400'],['rgb(0, 0, 255)','400']]];
   if(seed)expect([before,after]).not.toEqual(wanted);else expect([before,after]).toEqual(wanted);
   observed.push([before,after]);
  }
  console.info('finite alternatives: Chrome state and two accepted rows; swapped-leaf seed refused; helper bytes raw=0 Brotli=0');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('finite and keyed aria-controls resolve to their elements, with an unresolved-target seed',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-controls-'));let browser,server;
 try{
  const output=resolve(temp,'page.html');
  const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','dynamic_controls','--','--include-ignored'],{env:{...process.env,EXACT_CONTROLS_PAGE:output},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){if(new URL(request.url).pathname==='/rows')return Response.json([{id:1},{id:2}]);return new Response(html.replaceAll('https://controls.example',`http://127.0.0.1:${server.port}`),{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  for(const seed of [false,true]){
   html=original;await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/?seed=${seed}`});
   await fixtureReady({evaluate},'dynamic references',`!!document.querySelector('[data-testid="detail-2"]')`);
   if(seed)await evaluate(`document.querySelector('[data-testid="control-2"]').setAttribute('aria-controls','missing')`);
   const read=`['choose','north','control-1','control-2'].map(id=>{const e=document.querySelector('[data-testid="'+id+'"]');const target=document.getElementById(e.getAttribute('aria-controls'));return target?.dataset.testid??'missing'})`;
   const before=await evaluate(read);await evaluate(`document.querySelector('[data-testid="choose"]').click()`);const after=await evaluate(read);
   const wanted=[['pane-north','pane-north','detail-1','detail-2'],['pane-south','pane-north','detail-1','detail-2']];
   if(seed)expect([before,after]).not.toEqual(wanted);else expect([before,after]).toEqual(wanted);
  }
  console.info('dynamic control references: two finite alternatives and two accepted keyed rows; unresolved-target seed refused; helper bytes raw=0 Brotli=0');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('activation inputs match the runner through refresh and retirement over native fetch',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-initializers-'));let browser,server;
 try{
  const output=resolve(temp,'page.html'),expectedPath=resolve(temp,'expected.json');
  for(const [target,filter]of [['state_inputs',null],['source_state','initializer_activation']]){
   const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test',target,...(filter?[filter]:[]),'--','--include-ignored'],{env:{...process.env,EXACT_INITIALIZERS_PAGE:output,EXACT_INITIALIZERS_EXPECTED:expectedPath},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  }
  const html=readFileSync(output,'utf8'),expected=JSON.parse(readFileSync(expectedPath,'utf8'));let requests=0;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){if(new URL(request.url).pathname==='/rows'){requests++;return Response.json([{id:1,title:requests===1?'A':'C'},{id:2,title:'B'}]);}return new Response(html.replaceAll('https://initializers.example',`http://127.0.0.1:${server.port}`),{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/`});await fixtureReady({evaluate},'initializer first rows',`document.querySelector('[data-testid="value-2"]')?.textContent==='B'`);
  const read=`Object.fromEntries(['summary','copied','value-1','copied-1','value-2','copied-2'].map(id=>[id,document.querySelector('[data-testid="'+id+'"]')?.textContent??'missing']))`;
  const frames=[await evaluate(read)];
  await evaluate(`document.querySelector('[data-testid="edit-1"]').click()`);frames.push(await evaluate(read));
  await evaluate(`document.querySelector('[data-testid="reload"]').click()`);await fixtureReady({evaluate},'initializer refresh',`document.querySelector('[data-testid="value-1"]')?.textContent==='A+'`);
  await new Promise(resolve=>setTimeout(resolve,50));frames.push(await evaluate(read));
  await evaluate(`document.querySelector('[data-testid="toggle"]').click()`);frames.push(await evaluate(read));
  await evaluate(`document.querySelector('[data-testid="toggle"]').click()`);frames.push(await evaluate(read));
  expect(frames).toEqual([expected[1],expected[2],expected[4],expected[5],expected[6]]);expect(requests).toBe(2);
  console.info('activation initializers: earlier state, late source and two row inputs match the runner; retained refresh and retired reactivation pass over native fetch');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('font markers and percentage offsets match literal browser CSS, with value seeds',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-projections-'));let browser,server;
 try{
  const output=resolve(temp,'page.html');const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','value_projections'],{env:{...process.env,EXACT_PROJECTIONS_PAGE:output},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(){return new Response(html,{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  for(const seed of ['none','font','offset']){
   html=seed==='font'?original.replace('font-size:1rem','font-size:2rem'):seed==='offset'?original.replace('50%','40%'):original;
   if(seed!=='none')expect(html).not.toBe(original);
   await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/?seed=${seed}`});await fixtureReady({evaluate},'constant CSS values',`!!document.querySelector('[data-testid="offset"]')`);
   const actual=await evaluate(`(()=>{const f=document.querySelector('[data-testid="font"]'),e=document.querySelector('[data-testid="offset"]');return [getComputedStyle(f).fontSize,e.getBoundingClientRect().left,document.scripts.length]})()`);
   if(seed==='none')expect(actual).toEqual(['16px',106,0]);else expect(actual).not.toEqual(['16px',106,0]);
  }
  console.info('font and calc projections: native CSS values match; both value seeds refused; helper bytes raw=0 Brotli=0');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('dialog effects use the native method after acceptance and the native close command',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-commands-'));let browser,server;
 try{
  const output=resolve(temp,'page.html');const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','dialog_commands','--','--include-ignored'],{env:{...process.env,EXACT_COMMANDS_PAGE:output},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(){return new Response(html,{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  for(const seed of [false,true]){
   html=seed?original.replaceAll('dialogCommands.push("confirm");',`r.querySelectorAll('[id]')[0].showModal();`):original;if(seed)expect(html).not.toBe(original);
   await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/?seed=${seed}`});await fixtureReady({evaluate},'dialog commands',`!!document.querySelector('[data-testid="refuse"]')`);
   await evaluate(`self.effects=0;const dialog=document.querySelector('dialog'),native=dialog.showModal.bind(dialog);dialog.showModal=()=>{effects++;native()};true`);
   const read=`[document.querySelector('[data-testid="count"]').textContent,document.querySelector('dialog').open,effects]`;
   await evaluate(`document.querySelector('[data-testid="refuse"]').click()`);const refused=await evaluate(read);
   if(seed){expect(refused).not.toEqual(['0',false,0]);continue;}
   expect(refused).toEqual(['0',false,0]);await evaluate(`document.querySelector('[data-testid="reveal"]').click()`);expect(await evaluate(read)).toEqual(['1',true,1]);
   await evaluate(`document.querySelector('[data-testid="close"]').click()`);expect(await evaluate(read)).toEqual(['1',false,1]);
   await evaluate(`document.querySelector('[data-testid="refuse"]').click()`);expect(await evaluate(read)).toEqual(['1',false,1]);
  }
  console.info('dialog command: real HTMLDialogElement receives one accepted effect, no refused effects, and closes through its command attribute; early-effect seed refused');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('routed item resources reconcile their arguments once before requests',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-routed-items-'));let browser,server;
 try{
  const output=resolve(temp,'page.html'),releaseOutput=resolve(temp,'release.html');
  const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','routed_items','--','--include-ignored'],{env:{...process.env,EXACT_ROUTED_ITEMS_PAGE:output,EXACT_ROUTED_ITEMS_RELEASE_PAGE:releaseOutput},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8'),release=readFileSync(releaseOutput,'utf8');let html,requests=[],replies=[];
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){const url=new URL(request.url);if(url.pathname==='/info'){requests.push(url.pathname);return new Promise(resolve=>replies.push(()=>resolve(Response.json({value:'Info'}))));}if(url.pathname.startsWith('/read/')){requests.push(url.pathname);const value=url.pathname.endsWith('/a')?'A':requests.length>3?'B2':'B';return new Promise(resolve=>replies.push(()=>resolve(Response.json({value}))));}return new Response(html.replaceAll('https://routed-items.example',`http://127.0.0.1:${server.port}`),{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();let targetId,sessionId;
  const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  const open=`document.body.sessionHost.open('/')`;
  const nodeText=id=>`document.querySelector('[data-testid="${id}"]')?.textContent`;
  async function load(seed, document=original, development=true){
   if(targetId)await browser.cdp.send('Target.closeTarget',{targetId});
   html=document;requests=[];replies=[];
   ({targetId,sessionId}=await browser.page('about:blank'));
   await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/`});
   const ready=development?'!!document.body?.sessionHost':`!!document.querySelector('[data-testid="remove"]')?.onclick`;
   await fixtureReady({evaluate},seed,ready);
  }
  async function reply(count){
   await fixtureReady({evaluate:()=>replies.length>=count},`${count} HTTP requests`);
   expect(replies).toHaveLength(count);
   for(const respond of replies.splice(0))respond();
  }
  const targets=`document.body.sessionHost.frame().requests.map(r=>r.target)`;
  const snapshots=`[${nodeText('snapshot-0')},${nodeText('snapshot-1')}]`;
  for(const [mode,document] of [['release',release],['development',original]]){
   const development=mode==='development';
   await load(mode,document,development);
   if(development){
    expect(await evaluate(open)).toEqual({Ok:'/'});
    expect(await evaluate(targets)).toEqual(['header','answers','answers']);
   }
   await reply(3);
   await fixtureReady({evaluate},'routed item replies',`${nodeText('answers')}==='A,B'`);
   expect(requests).toEqual(['/info','/read/a','/read/b']);
   expect(await evaluate(snapshots)).toEqual(['A','B']);
   expect(await evaluate(nodeText('bound-0'))).toBe('A!:0');
   expect(await evaluate(nodeText('direct-0'))).toBe('A');
   await evaluate(`document.querySelector('[data-testid="remove"]').click();document.querySelector('[data-testid="reload"]').click()`);
   if(development)expect(await evaluate(targets)).toEqual(['answers']);
   await reply(1);
   await fixtureReady({evaluate},'routed item refresh',`${nodeText('answers')}==='B2'`);
   expect(requests).toEqual(['/info','/read/a','/read/b','/read/b']);

   const bound='items[1][0]';expect(document.split(bound).length-1).toBe(1);
   await load(mode+' wrong-binding',document.replace(bound,'items[0][0]'),development);
   if(development)expect(await evaluate(open)).toEqual({Ok:'/'});
   await reply(3);
   await fixtureReady({evaluate},'seeded bound row',`${nodeText('direct-0')}!==undefined`);
   expect(await evaluate(nodeText('direct-0'))).toBe('x');
   const identity="const k=JSON.stringify([...JSON.parse(parentKey||'[]'),[1,key]]);";expect(document.split(identity).length-1).toBe(1);
   await load(mode+' wrong-identity',document.replace(identity,"const k=parentKey||'[]';"),development);
   if(development)expect(await evaluate(open)).toEqual({Ok:'/'});
   await reply(3);
   await fixtureReady({evaluate},'seeded snapshot row',`${nodeText('answers')}==='A,B'`);
   expect(await evaluate(snapshots)).toEqual(['A','A']);
  }
  const familyTarget='hostTargets[0][resources[e.resource].family??e.resource]';expect(original.split(familyTarget).length-1).toBe(1);
  await load('wrong-target',original.replace(familyTarget,'hostTargets[0][e.resource]'));
  expect(await evaluate(open)).toEqual({Ok:'/'});
  expect(await evaluate(targets)).not.toEqual(['header','answers','answers']);
  await reply(3);
  const prepare=';gates();';
  expect(original.split(prepare).length-1).toBe(1);
  const openFailure=`(()=>{try{${open};return null;}catch(error){return error.message;}})()`;
  await load('wrong-gates',original.replace(prepare,';routeGates();'));
  expect(await evaluate(openFailure)).toContain('undefined');
  const derive='const v=items[0];return derived(1,k,';expect(original.split(derive).length-1).toBe(1);
  await load('derive-frame',original.replace(derive,'return derived(1,k,'));
  expect(await evaluate(openFailure)).toBe('v is not defined');
  console.info('routed item sources: two initial effects and one remaining-member refresh, with real arguments');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);


test('navigation-only shells pass native input to the selected visit',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-shell-'));let browser,server;
 try{
  const output=resolve(temp,'page.html');const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','routed_items','navigation_only_shell','--','--include-ignored'],{env:{...process.env,EXACT_SHELL_PAGE:output},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(){return new Response(html,{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();
  async function press(name,page,{plain=false}={}){
   html=page;
   const {sessionId}=await browser.page(`http://127.0.0.1:${server.port}/?seed=${name}`);
   const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
   const evaluate=async expression=>{
    const r=await send('Runtime.evaluate',{expression,returnByValue:true});
    if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));
    return r.result.value;
   };
   await fixtureReady({evaluate},name,`!!document.body?.sessionHost && !!document.querySelector('[data-testid="press-first"]')`);
   // Tab panel CSS also lets clicks through. Plain containers rely on the shell's inert state alone.
   if(plain)await evaluate(`document.querySelectorAll('[role=tabpanel]').forEach(panel=>panel.removeAttribute('role'))`);
   const box=await evaluate(`(()=>{
    document.addEventListener('click',event=>{
     window.hit=event.target.closest('[data-testid]')?.dataset.testid || event.target.id;
    },{capture:true,once:true});
    const b=document.querySelector('[data-testid="press-first"]').getBoundingClientRect();
    return {x:b.x+b.width/2,y:b.y+b.height/2};
   })()`);
   for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,...box,button:'left',clickCount:1});
   return evaluate(`({hit:window.hit,counts:Array.from(document.querySelectorAll('[data-testid="press-first"]'),button=>button.textContent)})`);
  }
  const accepted={hit:'press-first',counts:['1']};
  expect(await press('original',original)).toEqual(accepted);
  expect(await press('plain',original,{plain:true})).toEqual(accepted);
  const covered=replaceOnce(original,'children.every(row=>row.inert===true)','false');
  expect(await press('covered',covered,{plain:true})).toEqual({hit:'panel-second',counts:['0']});

  // Retain the shared launch and activation script so adoption fails. Without the removal, the published button stays on top of the new one.
  const retained=replaceOnce(original,'launchScript.remove();','');
  const unadopted=replaceOnce(retained,'document.currentScript.remove();','');
  const stale=replaceOnce(unadopted,'old.set(node.dataset.k,node);else node.remove();','old.set(node.dataset.k,node);');
  expect(await press('adoption',stale)).toEqual({hit:'press-first',counts:['0','0']});
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('a list defaults to native vertical overflow and scrolls through the platform',async()=>{
 const temp=mkdtempSync(resolve(tmpdir(),'exact-list-'));let browser,server;
 try{
  const output=resolve(temp,'page.html');const run=Bun.spawnSync(['cargo','test','-q','-p','exact-static-web','--test','routed_items','list_default','--','--include-ignored'],{env:{...process.env,EXACT_LIST_PAGE:output},stdout:'inherit',stderr:'inherit'});expect(run.exitCode).toBe(0);
  const original=readFileSync(output,'utf8');let html=original;
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){if(new URL(request.url).pathname==='/rows')return Response.json(Array.from({length:8},(_,i)=>({id:String(i)})));return new Response(html.replaceAll('https://list-default.example',`http://127.0.0.1:${server.port}`),{headers:{'Content-Type':'text/html'}});}});
  browser=await cdpBrowser();const {sessionId}=await browser.page('about:blank');const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
  for(const seed of [false,true]){
   html=seed?original.replaceAll('overflow-y:auto;','overflow-y:visible;'):original;if(seed)expect(html).not.toBe(original);
   await send('Page.navigate',{url:`http://127.0.0.1:${server.port}/?seed=${seed}`});await fixtureReady({evaluate},'default list extent and first row',`['list','scroll'].every(id=>{
    const port=document.querySelector('[data-testid="'+id+'"]');
    return port?.scrollHeight===320 && port.textContent.startsWith('0');
   })`);
   const actual=[];
   for(const id of ['list','scroll']){
    const box=await evaluate(`(()=>{const b=document.querySelector('[data-testid="'+${JSON.stringify(id)}+'"]').getBoundingClientRect();return {x:b.x+20,y:b.y+20};})()`);
    await send('Input.dispatchMouseEvent',{type:'mouseWheel',...box,deltaX:0,deltaY:180});await new Promise(resolve=>setTimeout(resolve,100));
    actual.push(await evaluate(`(()=>{const e=document.querySelector('[data-testid="'+${JSON.stringify(id)}+'"]');return [getComputedStyle(e).overflowY,e.scrollTop>0];})()`));
   }
   if(seed)expect(actual).not.toEqual([['auto',true],['auto',true]]);else expect(actual).toEqual([['auto',true],['auto',true]]);
  }
  console.info('A native wheel moves the list and scroll port. The overflow seed is refused.');
 }finally{await browser?.close();server?.stop();rmSync(temp,{recursive:true,force:true});}
},120000);

test('a split route refuses non-finite arithmetic after a reply and in a timer', async () => {
  // `Settled` marks the end of each refused turn.
  const source = `routes nav:
  home "/" render=build
  profile "/profile" render=build
source save(title: string) -> bool:
  url "https://save.example/write"
  header "X-Title" "{title}"
component App:
  state total = 4
  state count = 0
  state average = 1
  state started = false
  state settled = 0
  mutation saved as shape bool then divide
  mutation marker as shape bool then settle
  action divide:
    average = total / count
  action settle:
    settled = settled + 1
  action submit:
    send saved = save("title")
    send marker = save("title")
  action start:
    started = true
  task later when started:
    after(1, divide)
  task after when started:
    after(2, settle)
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      link "Profile" href="/profile"
      if top(nav).name == "home":
        button "Save" press=submit
        button "Start" press=start
        text average.toString() testId="average"
        text \`Settled \${settled}\`
      if top(nav).name == "profile":
        text "${'x'.repeat(1250)}"
`;
  await exerciseSource(source, [[]], async (page, {click, show}) => {
    const headers = {'Access-Control-Allow-Origin':'*', 'Access-Control-Allow-Headers':'*'};
    await page.route('https://save.example/**', route => route.fulfill({json:true, headers}));
    await page.goto('https://app.test/');
    for (const [i, button] of ['Save', 'Start'].entries()) {
      await click(button);
      await show(`Settled ${i + 1}`);
      expect(await page.getByTestId('average').textContent(), button).toBe('1');
    }
  });
}, 30000);

const routes = 'routes nav:\n  home "/" render=build\n  notfound render=build\n';

test('an action that joins lists refuses work past the step limit', async () => {
  const component = `component App:
  state samples: number[] = []
  state n = 10000
  action add:
    samples = samples.concat(range(n).map(i => i * 2).filter(i => i >= 0))
  view:
    column:
      button "Add" press=add
      text \`\${samples.length}\` testId="count"
`;
  for (const [source, flags] of [component, routes + component].flatMap(s => [[s, []], [s, ['--dev']]])) {
    await exerciseSource(source, [flags], async (page, {click}) => {
      const errors = [];
      page.on('console', message => errors.push(message.text()));
      await page.goto('https://app.test/');
      const counts = [];
      for (let i = 0; i < 5; i++) {
        await click('Add');
        counts.push(await page.getByTestId('count').textContent());
      }
      // A press costs 10,000 steps for each call besides concat, which costs both its lengths.
      expect(counts).toEqual(['10000', '20000', '30000', '30000', '30000']);
      // Only a development page reports a refused turn.
      const refusals = errors.filter(text => text.includes('IterationLimit'));
      expect(refusals.length).toBe(flags.length ? 2 : 0);
    });
  }
}, 60000);

test('an action that joins lists counts the steps to match selected rows', async () => {
  const source = `component App:
  state samples: number[] = []
  state selected = [0, 1]
  state count = 0
  state n = 10000
  action add:
    count = samples.filter(x => selected.includes(x)).length
    samples = samples.concat(range(n))
  view:
    column:
      button "Add" press=add
      text \`\${samples.length} \${count}\` testId="result"
`;
  await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
    await page.goto('https://app.test/');
    // The third press costs 60,002 steps, including one scan of both selected rows.
    for (const result of ['10000 0', '20000 2', '30000 4', '30000 4']) {
      await click('Add');
      expect(await page.getByTestId('result').textContent()).toBe(result);
    }
  });
}, 30000);

test('a cold route refuses a derive that lengthens text past the limit', async () => {
  const source = `routes nav:
  home "/" render=build
  other "/other" render=request
  notfound render=build
component App:
  state text = "a"
  derive wide = text.replaceAll("a", text)
  action grow:
    text = "${'a'.repeat(8200)}"
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      link "Other" href="/other"
      if top(nav).name == "home":
        button "Grow" press=grow
        text \`\${text.length} \${wide.length}\` testId="lengths"
      if top(nav).name == "other":
        text "Other"
`;
  await exerciseSource(source, [[]], async (page, {click}) => {
    await page.goto('https://app.test/');
    await click('Grow');
    expect(await page.getByTestId('lengths').textContent()).toBe('1 1');
  });
}, 30000);

test('a derive refuses text that a call lengthens past the limit', async () => {
  const component = `component App:
  state text = "${'a'.repeat(4096)}"
  derive wide = text.replaceAll("a", text)
  action grow:
    text = text + text
  view:
    column:
      button "Grow" press=grow
      text \`\${text.length} \${wide.length}\` testId="lengths"
`;
  for (const source of [component, routes + component]) {
    await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
      await page.goto('https://app.test/');
      for (let i = 0; i < 2; i++) {
        await click('Grow');
        // The second press would make 256 MiB, past the limit of 64 MiB.
        expect(await page.getByTestId('lengths').textContent()).toBe('8192 67108864');
      }
    });
  }
}, 60000);

test('a page refuses an infinite sum and an infinite number inside a derived record', async () => {
  const page = (declaration, value) => `type Share = { part: number, label: string }
component App:
  state total = 1
  state parts = [1]
${declaration}
  action change:
    total = 0
    parts = [1${'0'.repeat(308)}, 1${'0'.repeat(308)}]
  view:
    column:
      button "Change" press=change
      text \`\${total} \${${value}}\` testId="value"
`;
  for (const component of [
    page('  derive all = sum(parts)', 'all'),
    page('  derive share = Share(part=1 / total, label="x")', 'share.part'),
    page('  derive shares = [Share(part=1 / total, label="x")]', 'shares.map(s => s.part.toString()).join("")'),
  ]) {
    for (const source of [component, routes + component]) {
      await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
        await page.goto('https://app.test/');
        await click('Change');
        expect(await page.getByTestId('value').textContent()).toBe('1 1');
      });
    }
  }
}, 60000);

test('a child checks a derived record when it stores it', async () => {
  const source = `type Share = { part: number, label: string }
component App:
  state total = 1
  action zero:
    total = 0
  view:
    column:
      button "Zero" press=zero
      text total.toString() testId="total"
      Child(total=total)
component Child(total: number):
  state kept = Share(part=5, label="y")
  derive share = Share(part=1 / total, label="x")
  action keep:
    kept = share
  view:
    column:
      text share.label
      text kept.part.toString() testId="kept"
      button "Keep" press=keep
`;
  await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
    await page.goto('https://app.test/');
    await click('Keep');
    expect(await page.getByTestId('kept').textContent()).toBe('1');
    await click('Zero');
    expect(await page.getByTestId('total').textContent()).toBe('0');
    await click('Keep');
    expect(await page.getByTestId('kept').textContent()).toBe('1');
  });
}, 30000);
