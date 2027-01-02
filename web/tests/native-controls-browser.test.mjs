import {rejectionMessage} from './support/differential.mjs';
import {beforeAll,afterAll,test as browserTest,expect} from 'bun:test';
import {readFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {turnBrowser,fixtureReady,selectByTyping} from './support/browser.mjs';
let browser,server,temp,html,site,publicationMode;
const seedFailures=[];
function test(name,check,limit){for(const mode of ['release','development'])browserTest(`${mode} ${name}`,async()=>{publicationMode=mode;await check()},limit)}
function once(s,a,b){const count=s.split(a).length-1;if(count!==1){seedFailures.push({anchor:a,count});throw Error('seed needs one anchor: '+a)}return s.replace(a,b)}
beforeAll(async()=>{
 temp=process.env.EXACT_NATIVE_CONTROLS ?? mkdtempSync(resolve(tmpdir(),'exact-native-controls-'));
 if(!process.env.EXACT_NATIVE_CONTROLS){
  const child=Bun.spawn(['cargo','test','-q','-p','exact-static-web','--test','all','native_controls::'],{env:{...process.env,EXACT_NATIVE_CONTROLS:temp},stdout:'inherit',stderr:'inherit'});
  expect(await child.exited).toBe(0);
 }
 server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{const path=new URL(request.url).pathname;if(path==='/leave')return new Response('<!doctype html><title>Away</title><p>Away</p>',{headers:{'content-type':'text/html'}});if(site&&path.endsWith('.js')){return new Response(Bun.file(resolve(site,'.'+path)),{headers:{'content-type':'text/javascript'}});}return new Response(html,{headers:{'content-type':'text/html'}})}});
 browser=await turnBrowser({needs:['bfcache']});
},120000);
afterAll(async()=>{await browser?.close();server?.stop(true);if(temp&&!process.env.EXACT_NATIVE_CONTROLS)rmSync(temp,{recursive:true,force:true});expect(seedFailures).toEqual([])});
async function page(name,check,mutate=s=>s,ready=`document.readyState==='complete'`){
 let result;for(const mode of [publicationMode]){
 html=mutate(readFileSync(resolve(temp,name+'-'+mode+'.html'),'utf8'));
 site=resolve(temp,name+'-'+mode+'.site');
 const {targetId,sessionId}=await browser.page(),send=(m,p={})=>browser.cdp.send(m,p,sessionId);
 const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value};
 try{await send('Page.enable');await send('Accessibility.enable');await send('Page.addScriptToEvaluateOnNewDocument',{source:"globalThis.pageErrors=[];globalThis.pageShows=[];addEventListener('pageshow',e=>pageShows.push(e.persisted));addEventListener('error',e=>pageErrors.push(e.message));"});await send('Page.navigate',{url:server.url.href});await fixtureReady({evaluate},name,ready);await evaluate(`globalThis.publicationMode=${JSON.stringify(mode)}`);result=await check(evaluate,send);expect(await evaluate('pageErrors')).toEqual([]);}finally{const errors=await evaluate('pageErrors');if(errors?.length)seedFailures.push({name,mode,errors});await browser.cdp.send('Target.closeTarget',{targetId})}}return result;
}
async function ax(send,selector){
 const result=await send('Runtime.evaluate',{expression:`document.querySelector(${JSON.stringify(selector)})`});
 const {node}=await send('DOM.describeNode',{objectId:result.result.objectId});
 const {nodes}=await send('Accessibility.getPartialAXTree',{backendNodeId:node.backendNodeId,fetchRelatives:false});
 return nodes.map(n=>({role:n.role?.value,name:n.name?.value,value:n.value?.value,states:Object.fromEntries((n.properties||[]).filter(p=>['disabled','checked','required','multiline','readonly','valuemin','valuemax','selected'].includes(p.name)).map(p=>[p.name,p.value.value]))}));
}
test('a native select recovers its implicit role after a menu', async () => {
  await page('select-roles', async (e, send) => {
    const roles = () => e(`[...document.querySelectorAll('select,input')].map(n => n.getAttribute('role'))`);
    expect(await roles()).toEqual([null, null, 'combobox']);
    await selectByTyping(e, send, 'i', 'image');
    expect(await roles()).toEqual(['menu', null, 'combobox']);
    await e("document.querySelector('select').blur()");
    await selectByTyping(e, send, 't', 'text');
    expect(await roles()).toEqual([null, null, 'combobox']);
    expect((await ax(send, 'select[aria-label="Format"]'))[0].role).toBe('combobox');
  });
});
async function disclosure(e, send) {
  const label = '#label', space = [' ', 'Space', 32], enter = ['Enter', 'Enter', 13];
  const see = () => e(`(() => {
    const note = document.querySelector('#note'), rows = [note, document.querySelector('#shut')];
    return {open: rows.map(n => n.open), turns: document.querySelector('#turns').textContent,
      draft: note.querySelector('textarea').value, focus: document.activeElement.id};
  })()`);
  // The browser tells of an opened or closed disclosure in a later task.
  const settle = () => e('new Promise(done => requestAnimationFrame(() => setTimeout(() => requestAnimationFrame(done))))');
  const expanded = async () => (await send('Accessibility.queryAXTree', {
    objectId: (await send('Runtime.evaluate', {expression: 'document.body'})).result.objectId, role: 'DisclosureTriangle',
  })).nodes.map(n => n.properties.find(p => p.name === 'expanded')?.value.value);
  const after = async (act, state) => { await act(); await settle(); expect(await see()).toEqual(state); };
  const tap = selector => () => pointer(e, send, selector), press = keys => () => key(send, ...keys);
  // Each label is one line that stands beside the browser's marker.
  const beside = () => e(`(n => [...document.querySelectorAll('summary')].every(s => s.offsetHeight === n))(
    document.querySelector('#label > *').offsetHeight)`);
  const draft = 'Milk, eggs, flour, butter and a loaf of bread\nTea';
  expect(await beside()).toBe(true);
  await after(tap(label), {open: [true, false], turns: '1', draft: '', focus: 'label'});
  expect(await expanded()).toEqual([true, false]);
  await tap('textarea')();
  await send('Input.insertText', {text: draft});
  await after(tap(label), {open: [false, false], turns: '2', draft, focus: 'label'});
  expect(await beside()).toBe(true);
  await after(press(space), {open: [true, false], turns: '3', draft, focus: 'label'});
  await after(press(enter), {open: [false, false], turns: '4', draft, focus: 'label'});
  // Another action changes the state, which runs no `toggle`.
  await after(tap('#flip'), {open: [true, false], turns: '4', draft, focus: 'flip'});
  await after(tap('#flip'), {open: [false, false], turns: '4', draft, focus: 'flip'});
  // The browser opens a closed disclosure for a fragment, and the action hears of it.
  await after(tap('#to-deep'), {open: [true, false], turns: '5', draft, focus: ''});
  // An action that leaves the state alone keeps the disclosure closed.
  await after(tap('#shut summary'), {open: [true, false], turns: '15', draft, focus: ''});
  await after(tap('#to-never'), {open: [true, false], turns: '25', draft, focus: ''});
}
test('state opens and closes a disclosure, one action for each activation', async () => {
  for (const name of ['disclosure', 'disclosure-large', 'disclosure-routed']) await page(name, disclosure);
});
async function smallDisclosure(e, send) {
  const see = () => e(`[document.querySelector('details').open, document.querySelector('input').checked]`);
  for (const [selector, state] of [
    ['#label > *', [true, false]], ['#agree > *', [true, true]], ['#agree input', [true, false]], ['#label > *', [false, false]],
  ]) {
    await pointer(e, send, selector);
    expect(await see()).toEqual(state);
  }
}
test('a page without turns opens its disclosure, and a control in the summary keeps its press', () => page('disclosure-small', smallDisclosure));
test('a disclosure that takes the press of a control in its summary is refused', async () => {
  for (const [from, to] of [['button,label,', 'button,'], ['e => e.stopPropagation(), {once', '() => {}, {once']])
    await expect(page('disclosure-small', smallDisclosure, s => once(s, from, to))).rejects.toThrow(/toEqual/);
});
async function groupedDisclosure(e, send) {
  const see = () => e(`(() => {
    const [row, note, cell, field] = ['#row', '#note', '#cell', 'textarea'].map(s => document.querySelector(s));
    const at = n => n.getBoundingClientRect(), style = getComputedStyle, inset = at(field).left - at(row).left;
    return {cell: [at(cell).width - at(row).width, at(cell).height - at(row).height], marker: style(cell).display,
      row: at(note).height - at(row).height, content: [inset, at(row).right - at(field).right, at(note).bottom - at(field).bottom], line: style(note).backgroundPosition.split(',')[0]};
  })()`);
  const line = 'calc(0% + 16px) 100%', marker = 'list-item', cell = [0, 0];
  expect(await see()).toMatchObject({cell, marker, row: 0, line});
  await pointer(e, send, '#cell');
  expect(await see()).toMatchObject({cell, marker, content: [16, 16, 15], line});
}
test('a disclosure in a grouped list is one row, and its content stands at the inset', () => page('disclosure-grouped', groupedDisclosure));
test('a grouped disclosure with its line at the edge is refused', () =>
  expect(page('disclosure-grouped', groupedDisclosure, s => once(s, 'details[data-exact-grouped-row]', 'gone'))).rejects.toThrow(/toMatchObject/));
test('a disclosure that the browser toggles, opens in silence, keeps open or draws on two lines is refused', async () => {
  const seeds = ['event.preventDefault();', 'summary.click();', 'target.open = open();',
    '[data-exact-layout=s]{display:inline}', 'display:-webkit-inline-box!important;'];
  for (const seed of seeds) await expect(page('disclosure', disclosure, s => once(s, seed, seed.endsWith(');') ? ';' : '')))
    .rejects.toThrow(/toEqual|toBe/);
});
async function select(e,send){
 const read=async()=>({dom:await e(`(()=>{const n=document.querySelector('select');return [n.value,n.selectedIndex,[...n.options].filter(o=>!o.hasAttribute('data-control-blank')).map(o=>[o.text,o.disabled,getComputedStyle(o).display]),document.querySelector('[data-testid=accepted]').textContent,pageErrors]})()`),ax:await ax(send,'select')});
 const rows=[await read()];
 await selectByTyping(e,send,'a','a');
 rows.push(await read());
 // Blur starts the next type-ahead gesture with an empty prefix.
 await e("document.querySelector('select').blur()");
 await selectByTyping(e,send,'g','c');
 rows.push(await read());
 return rows;
}
function selectFailures(rows){return rows.flatMap((r,i)=>{const v=['b','b','a'][i],label=['Beta','Beta','Alpha'][i];return r.dom[0]!==v||r.dom[1]!==[2,2,1][i]||r.dom[3]!==v||r.dom[4].length||r.dom[2].some(o=>o[2]==='none')||r.ax[0]?.role!=='combobox'||r.ax[0]?.name!=='Choice'||r.ax[0]?.value!==label?[r]:[]})}
for(const name of ['select','select-dev',...['input','multiple'].flatMap(event=>[false,true].map(dev=>`select-${event}-${dev}`))])test(name+' keeps accepted native choices across a complete gesture',async()=>{const rows=await page(name,select);expect(selectFailures(rows),JSON.stringify(rows)).toEqual([]);expect(rows.map(r=>({role:r.ax[0].role,name:r.ax[0].name,value:r.ax[0].value,model:r.dom[0],disabled:r.ax[0].states.disabled??false}))).toEqual(JSON.parse(readFileSync(resolve(temp,'select-runner.json'),'utf8')))});
test('missing select repair is refused by the real choice outcome',async()=>{const rows=await page('select',select,s=>{s=once(s,'function controlRepair(n,write=false){','function controlRepair(n,write=false){return;');return s.includes('function repair(node){')?once(s,'function repair(node){','function repair(node){return;'):s});expect(selectFailures(rows).length).toBeGreaterThan(0)});
test('static select has published options and native keyboard behavior without a label element',async()=>{await page('select-static',async(e,send)=>{expect(await e(`document.querySelector('select').value`)).toBe('b');expect(await e(`document.querySelectorAll('label').length`)).toBe(0);await selectByTyping(e,send,'a','a');expect(await e(`document.querySelector('select').value`)).toBe('a')})});
test('disabled selects expose the native disabled state',async()=>{await page('select',async(e,send)=>{await pointer(e,send,'button');expect((await ax(send,'select'))[0].states.disabled).toBe(true);expect(await e(`document.querySelector('select').disabled`)).toBe(true)})});
test('cold selection mutation is refused in both published documents',async()=>{await page('select-static',async e=>{expect(await e(`document.querySelector('select').value`)).not.toBe('b')},s=>once(s,' selected','').replace(/<script\b[^>]*>[\s\S]*?<\/script>/g,''))});
async function checkbox(e,send){const rows=[];async function read(){const tree=(await ax(send,'input'))[0];rows.push({role:tree.role,name:tree.name,checked:tree.states.checked,dom:await e(`document.querySelector('input').checked`),errors:await e('pageErrors')})}await read();for(let i=0;i<2;i++){await checkGesture(e,send);await read()}return rows}
for(const kind of ['checkbox','switch'])for(const event of ['input','change','multiple'])for(const accepted of [false,true])for(const dev of [false,true])test(`${kind} ${event} ${accepted} ${dev} carries a native boolean gesture`,async()=>{const rows=await page(`${kind}-${event}-${accepted}-${dev}`,checkbox);expect(rows.map(({role,name,checked})=>({role,name,checked}))).toEqual(JSON.parse(readFileSync(resolve(temp,`${kind}-runner-${accepted}.json`),'utf8')));expect(rows.map(r=>String(r.dom))).toEqual(rows.map(r=>r.checked));expect(rows.flatMap(r=>r.errors)).toEqual([])});
for(const kind of ['checkbox','switch'])test('static '+kind+' exposes the published checked state and native activation',async()=>{await page(kind+'-static',async(e,send)=>{expect(await e(`document.querySelector('input').checked`)).toBe(true);expect(await e(`document.querySelectorAll('label').length`)).toBe(0);await checkGesture(e,send);expect(await e(`document.querySelector('input').checked`)).toBe(false);expect((await ax(send,'input'))[0].states.checked).toBe('false')})});
/** Opens a page of `switch-look` and gives `check` the page and a reader of the colours at parts of a
 * control: each is a share of the width on the middle line, or a pair of shares of width and height. */
async function switches(engine,check,{seed=s=>s,launch,...options}={}){
 const shared=await suiteBrowser(engine,launch);
 const context=await shared.newContext({viewport:{width:320,height:400},...options});
 try{
  const view=await context.newPage();
  await view.setContent(seed(readFileSync(resolve(temp,`switch-look-${publicationMode==='development'}.html`),'utf8')));
  const colours=async(id,...parts)=>{
   const shot=await view.locator(`[data-testid=${id}]`).screenshot({animations:'disabled'});
   return view.evaluate(async([data,parts])=>{
    const image=await createImageBitmap(await(await fetch(`data:image/png;base64,${data}`)).blob());
    const ink=new OffscreenCanvas(image.width,image.height).getContext('2d');
    ink.drawImage(image,0,0);
    return parts.map(part=>{const [x,y=.5]=[part].flat();return[...ink.getImageData(Math.floor(image.width*x),Math.floor(image.height*y),1,1).data.slice(0,3)]});
   },[shot.toString('base64'),parts]);
  };
  await check(view,colours);
 }finally{await context.close()}
}
const white=[255,255,255],black=[0,0,0],grey=[134,134,139];
// Opening Firefox on a loaded machine can take longer than the default limit.
const hang=30000;
const luminance=rgb=>rgb.map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4).reduce((sum,v,i)=>sum+v*[.2126,.7152,.0722][i],0);
const contrast=(a,b)=>{const [low,high]=[luminance(a),luminance(b)].sort((a,b)=>a-b);return(high+.05)/(low+.05)};
async function switchLook(view,colours){
 const box=id=>view.locator(`[data-testid=${id}]`).boundingBox();
 const size=async id=>{const {width,height}=await box(id);return [width,height]};
 expect(await size('plain')).toEqual([38,22]);
 // The thumb of an off switch is at the start of a grey track.
 expect(await colours('plain',.25,.75)).toEqual([white,grey]);
 await view.locator('[data-testid=plain]').focus();
 await view.keyboard.press('Space');
 expect(await view.getByRole('switch',{name:'Plain'}).isChecked()).toBe(true);
 const [filled,thumb]=await colours('plain',.25,.75);
 expect(thumb).toEqual(white);
 expect(filled).not.toEqual(grey);
 expect(await view.locator('[data-testid=plain]').evaluate(n=>getComputedStyle(n).outlineStyle)).not.toBe('none');
 expect(await colours('own',.25,.75)).toEqual([[204,68,17],white]);
 // A light accent takes a dark thumb.
 expect(await colours('light',.25,.75)).toEqual([[255,221,0],black]);
 expect(await colours('rtl',.25)).toEqual([white]);
 expect(await view.locator('[data-testid=disabled]').evaluate(n=>getComputedStyle(n).opacity)).toBe('0.5');
 // The author's size and colours win, and the thumb follows the size.
 expect(await size('author')).toEqual([60,30]);
 expect(await colours('author',.25,.6,.9)).toEqual([[0,128,0],white,white]);
 expect(await colours('shown',.75)).toEqual([white]);
 expect(await size('auto')).toEqual([38,22]);
 expect(await colours('auto',.25,.75,.95)).toEqual([filled,white,filled]);
 await view.locator('[data-testid=add]').click();
 expect(await size('added')).toEqual([38,22]);
 expect(await colours('added',.75)).toEqual([white]);
}
for(const engine of ['chromium','firefox']){
 test(`${engine} draws a switch as a track with a thumb`,()=>switches(engine,switchLook),hang);
 for(const [from,to] of [['1fr auto 0fr','0fr auto 1fr'],['margin-inline-start:auto;',''],["switch:''","'data-none':''"]])test(`${engine} refuses a switch without ${from}`,async()=>{
  const seed=s=>{const seeded=s.replaceAll(from,to);expect(seeded).not.toBe(s);return seeded};
  expect(await rejectionMessage(switches(engine,switchLook,{seed}))).toContain('toEqual');
 },hang);
 // The corner of the box is outside the rounded track.
 for(const [colorScheme,ground] of [['light',white],['dark',[28,28,30]]])test(`${engine} keeps an off switch visible in a ${colorScheme} page`,()=>switches(engine,async(view,colours)=>{
  const [corner,thumb,track]=await colours('plain',[0,0],.25,.75);
  expect(corner).toEqual(ground);
  for(const beside of [corner,thumb])expect(contrast(track,beside)).toBeGreaterThan(3);
 },{colorScheme}),hang);
 test(`${engine} leaves a switch without an appearance to its author`,()=>switches(engine,async(view,colours)=>{
  const green=[0,128,0];
  for(const id of ['drawn','turned'])expect(await colours(id,[0,0],.25,.75)).toEqual([green,green,green]);
  expect(await view.getByRole('switch',{name:'Drawn'}).isChecked()).toBe(true);
 }),hang);
 test(`${engine} fills a switch that is on without knowing the accent of the system`,()=>switches(engine,async(view,colours)=>{
  expect(await colours('rtl',.75,.25)).toEqual([[11,102,214],white]);
 },{seed:s=>s.replaceAll(/\bAccentColor(Text)?\b/g,'UnknownColor')}),hang);
 test(`${engine} draws a switch in forced colours`,()=>switches(engine,async(view,colours)=>{
  const [thumb,track]=await colours('plain',.25,.75);
  expect(contrast(thumb,track)).toBeGreaterThan(4.5);
  // The person's own palette fills a switch that is on.
  const [fill,ink]=await colours('own',.25,.75);
  for(const other of [ink,track,[204,68,17]])expect(fill).not.toEqual(other);
  // So it does where the author gave the track a colour.
  expect(await colours('author',.25,.8)).toEqual([fill,ink]);
 },{forcedColors:'active'}),hang);
 test(`${engine} moves the thumb at once with reduced motion, and a finger has a target of 44 pixels`,async()=>{
  const lasts=view=>view.locator('[data-testid=plain]').evaluate(n=>getComputedStyle(n).transitionDuration);
  await switches(engine,async view=>expect(await lasts(view)).toBe('0.15s'));
  await switches(engine,async view=>{
   expect(await lasts(view)).toBe('0s');
   const place=id=>view.locator(`[data-testid=${id}]`).boundingBox();
   const {x,y}=await place('plain');
   await view.touchscreen.tap(x+19,y-8);
   expect(await view.getByRole('switch',{name:'Plain'}).isChecked()).toBe(true);
   // Chromium gives a tap beside a control to the nearest one, so a hit test reads the edges.
   const hits=async(id,dx,dy)=>{
    const {x,y}=await place(id);
    return view.evaluate(([id,x,y])=>document.elementFromPoint(x,y).dataset.testid===id,[id,x+dx,y+dy]);
   };
   expect([await hits('plain',-2,11),await hits('plain',-4,11),await hits('plain',19,-12)]).toEqual([true,false,false]);
   // A switch 30 pixels high needs 7 more on each side.
   expect([await hits('author',30,-6),await hits('author',30,-9)]).toEqual([true,false]);
  },{reducedMotion:'reduce',hasTouch:true});
 },hang);
}
test('firefox draws a switch with a dark thumb on a light accent of the desktop',async()=>{
 const firefoxUserPrefs={'ui.use_standins_for_native_colors':false,'ui.accentcolor':'#ffdd00','ui.accentcolortext':'#000000'};
 await switches('firefox',async(view,colours)=>{
  await view.locator('[data-testid=plain]').click();
  expect(await colours('plain',.25,.75)).toEqual([[255,221,0],black]);
 },{launch:{firefoxUserPrefs}});
},hang);
test('missing checked repair is refused by the native boolean comparison',async()=>{const rows=await page('checkbox-input-false-true',checkbox,s=>once(s,'n.checked=n.model;',''));expect(rows.map(r=>String(r.dom))).not.toEqual(JSON.parse(readFileSync(resolve(temp,'checkbox-runner-false.json'),'utf8')).map(r=>r.checked))});
test('a text payload is refused by the native boolean comparison',async()=>{const rows=await page('checkbox-input-true-true',checkbox,s=>once(s,'const p0=e.target.checked;','const p0=e.target.value;'));expect(rows.map(({role,name,checked})=>({role,name,checked}))).not.toEqual(JSON.parse(readFileSync(resolve(temp,'checkbox-runner-true.json'),'utf8')))});
async function rangeControl(e,send){const rows=[];async function read(){const tree=(await ax(send,'input'))[0];rows.push({role:tree.role,name:tree.name,value:tree.value,min:tree.states.valuemin,max:tree.states.valuemax,dom:await e(`document.querySelector('input').value`),errors:await e('pageErrors')})}await read();for(const fraction of [.3,.8,1,0,.25]){await pointer(e,send,'input',fraction);await read()}return rows}
for(const event of ['input','change','multiple'])for(const dev of [false,true])test(`range ${event} ${dev} carries numbers through real pointer gestures`,async()=>{const rows=await page(`range-${event}-${dev}`,rangeControl);expect(rows.map(({role,name,value,min,max})=>({role,name,value,min,max}))).toEqual(JSON.parse(readFileSync(resolve(temp,'range-runner.json'),'utf8')));expect(rows.map(r=>r.dom)).toEqual(rows.map(r=>String(r.value)));expect(rows.flatMap(r=>r.errors)).toEqual([])});
test('native range static defaults and step cases need no script',async()=>{for(const [name,value] of [['step',2.5],['any',3.25],['default',50],['reversed',10],['invalid',50]])await page(`range-static-${name}`,async(e)=>{expect(await e(`Number(document.querySelector('input').value)`)).toBe(value);if(await e(`publicationMode==='release'`))expect(await e(`document.scripts.length`)).toBe(0)})});
test('native range ArrowRight and disabled state follow the platform',async()=>{await page('range-keyboard',async(e,send)=>{await e(`document.querySelector('input').focus()`);await key(send,'ArrowRight','ArrowRight',39);expect(await e(`document.querySelector('input').value`)).toBe('2.5');await pointer(e,send,'[data-testid=disable]');expect((await ax(send,'input'))[0].states.disabled).toBe(true)})});
test('a wrong numeric payload is refused by the pointer outcome',async()=>{const rows=await page('range-input-true',rangeControl,s=>once(s,readFileSync(resolve(import.meta.dir,'../src/range-number.js'),'utf8'),'function controlNumber(value,step,min,max){return value}'));expect(rows.map(r=>r.value)).not.toEqual(JSON.parse(readFileSync(resolve(temp,'range-runner.json'),'utf8')).map(r=>r.value))});
test('native separators expose published browser semantics without script',async()=>{await page('elements',async(e,send)=>{expect(await e(`document.querySelectorAll('hr').length`)).toBe(1);if(await e(`publicationMode==='release'`))expect(await e(`document.scripts.length`)).toBe(0);expect((await ax(send,'hr'))[0].role).toBe('separator')})});
test('a live separator keeps defaults and authored CSS through a native submit',async()=>{await page('elements-live',async(e,send)=>{expect(await e(`getComputedStyle(document.querySelector('hr')).borderTopWidth`)).toBe('1px');await e(`document.querySelector('input').focus()`);await key(send,'Enter','Enter',13);expect(await e(`getComputedStyle(document.querySelector('hr')).borderTopWidth`)).toBe('3px')})});
for(const dev of [false,true])test(`readonly ${dev} changes real editing permission`,async()=>{await page('readonly-'+dev,async(e,send)=>{await e(`document.querySelector('input').focus()`);await send('Input.insertText',{text:'abc'});expect(await e(`document.querySelector('input').value`)).toBe('abc');await pointer(e,send,'button');await e(`document.querySelector('input').focus()`);expect((await ax(send,'input'))[0].states.readonly).toBe(true);await send('Input.insertText',{text:'x'});expect(await e(`document.querySelector('input').value`)).toBe('abc');await pointer(e,send,'button');await e(`document.querySelector('input').focus()`);await send('Input.insertText',{text:'z'});expect(await e(`document.querySelector('input').value`)).toBe('abcz')})});
test('an in-place readonly turn equals rebuild',async()=>{const read=e=>e(`({readonly:document.querySelector('input').readOnly,value:document.querySelector('input').value,tag:document.querySelector('input').localName})`);const edited=await page('readonly-true',async(e,send)=>{await pointer(e,send,'button');return read(e)});expect(edited).toEqual(await page('readonly-rebuilt',read))});
test('an inverted editability mutation fails native readonly',async()=>{expect(await page('readonly-true',async(e,send)=>{await pointer(e,send,'button');return e(`document.querySelector('input').readOnly`)},s=>once(s,'?null:""','?"":null'))).toBe(false)});
test('the menu hint retains a working published button',async()=>{await page('menu-hint',async(e,send)=>{await pointer(e,send,'button');expect(await e(`document.querySelector('[data-testid=count]').textContent`)).toBe('1');expect(await e(`[...document.querySelector('button').attributes].some(a=>a.name.includes('menu'))`)).toBe(false)})});
async function optionChoices(e,send,selector='select'){const dom=await e(`[...document.querySelectorAll('${selector} option:not([data-control-blank])')].map(n=>({value:n.value,selected:n.selected}))`),rows=[];for(let i=0;i<dom.length;i++){const tree=(await ax(send,`${selector} option:nth-child(${i+2})`))[0];rows.push({role:tree.role,name:tree.name,value:dom[i].value,disabled:tree.states.disabled??false,selected:dom[i].selected,axSelected:tree.states.selected})}return rows}
test('published option accessibility matches the copied choices',async()=>{await page('select-options',async(e,send)=>{const rows=await optionChoices(e,send);expect(rows.length).toBe(3);expect(rows.map(({axSelected,...semantic})=>semantic)).toEqual(JSON.parse(readFileSync(resolve(temp,'select-options-runner.json'),'utf8')));expect(await e(`document.querySelector('select').autocomplete`)).toBe('off')})});
test('dropping an option disabled state fails that semantic comparison',async()=>{const rows=await page('select-options',optionChoices,s=>{const matches=s.match(/<option[^>]* disabled[^>]*>Beta<\/option>/g)||[];expect(matches.length).toBe(1);return once(s,matches[0],once(matches[0],' disabled','')).replace(/<script\b[^>]*>[\s\S]*?<\/script>/g,'')});expect(rows.map(({axSelected,...semantic})=>semantic)).not.toEqual(JSON.parse(readFileSync(resolve(temp,'select-options-runner.json'),'utf8')))});
async function choiceGroups(e, send) {
  const read = () => e(`(() => {
    const menu = document.querySelector('select');
    return {
      groups: [...menu.querySelectorAll('optgroup')].map(group => [group.label, group.disabled, [...group.children].map(option => option.value)]),
      value: menu.value, blank: menu.selectedIndex === 0, accepted: document.querySelector('[data-testid=accepted]').textContent,
    };
  })()`);
  const rows = [await read()];
  for (const press of ['listen', 'rename', 'install', 'disconnect', 'propose', 'hide']) {
    await pointer(e, send, `[data-testid=${press}]`);
    rows.push(await read());
  }
  await e("document.querySelector('select').blur()");
  await selectByTyping(e, send, 'c', 'cloze');
  rows.push(await read());
  return rows;
}
const installed = ['basic', 'cloze'];
const groupRows = [
  {groups: [['Installed', false, installed], ['Suggested', false, ['listening']]], value: 'basic', blank: false, accepted: 'basic'},
  {groups: [['Installed', false, installed], ['Suggested', false, ['listening']]], value: 'listening', blank: false, accepted: 'listening'},
  {groups: [['Installed', false, installed], ['For you', false, ['listening', 'writing']]], value: 'listening', blank: false, accepted: 'listening'},
  {groups: [['Installed', false, [...installed, 'listening']], ['For you', false, ['writing']]], value: 'listening', blank: false, accepted: 'listening'},
  {groups: [['Installed', false, [...installed, 'listening']], ['For you', true, ['writing']]], value: 'listening', blank: false, accepted: 'listening'},
  {groups: [['Installed', false, [...installed, 'listening']], ['For you', true, ['writing']]], value: 'writing', blank: false, accepted: 'writing'},
  {groups: [['Installed', false, [...installed, 'listening']]], value: '', blank: true, accepted: 'writing'},
  {groups: [['Installed', false, [...installed, 'listening']]], value: 'cloze', blank: false, accepted: 'cloze'},
];
test('a choice moves between groups whose headings and options change', async () => {
  expect(await page('select-groups', choiceGroups)).toEqual(groupRows);
});
test('a group that leaves after the choice is written fails that check', async () => {
  const late = s => once(s, "||node.localName==='optgroup'", '');
  expect(await page('select-groups', choiceGroups, late)).not.toEqual(groupRows);
});
test('an option in a disabled group is no default choice', async () => {
  await page('select-group-default', async (e, send) => {
    const value = () => e("document.querySelector('select').value");
    const toggle = async () => { await pointer(e, send, '[data-testid=toggle]'); return value(); };
    expect(await value()).toBe('basic');
    expect(await toggle()).toBe('listening');
    expect(await toggle()).toBe('basic');
  });
});
async function unboundChoices(e, send) {
  const read = () => e(`['flat','grouped','silent','controlled','seen'].map(id => (n => n.value ?? n.textContent)(document.querySelector('[data-testid=' + id + ']')))`);
  const choose = async (id, prefix, value) => {
    await e(`document.querySelector('[data-testid=${id}]').blur()`);
    await selectByTyping(e, send, prefix, value, undefined, `[data-testid=${id}]`);
    return read();
  };
  const press = async id => { await pointer(e, send, `[data-testid=${id}]`); return read(); };
  return [
    await read(), await choose('flat', 'g', 'good'), await choose('grouped', 'c', 'cloze'), await choose('silent', 'h', 'hard'), await choose('controlled', 'c', 'cloze'),
    await press('turn'), await press('close'), await press('close'), await press('drop'),
    await press('add'), await press('restore'), await press('close'),
  ];
}
const unboundRows = [
  ['again', 'basic', 'again', 'basic', ''],
  ['good', 'basic', 'again', 'basic', 'good '],
  ['good', 'cloze', 'again', 'basic', 'good cloze '],
  // The third select has no action, and its choice is kept all the same.
  ['good', 'cloze', 'hard', 'basic', 'good cloze '],
  // The fourth has a value, which its action leaves alone.
  ...Array(4).fill(['good', 'cloze', 'hard', 'basic', 'good cloze cloze ']),
  // The choice left with its option and does not come back with it. A disabled select shows no default.
  ...['hard', 'easy', 'again', ''].map(value => [value, 'cloze', 'hard', 'basic', 'good cloze cloze ']),
];
test('a select without a value keeps a choice until its option leaves', async () => {
  expect(await page('select-unbound', unboundChoices)).toEqual(unboundRows);
});
for (const [fault, from, to] of [
  ['forgets the choice', 'n._picked=n.value', '0'],
  ['keeps a choice whose option left', 'else n._picked=undefined', ''],
]) test(`a select that ${fault} fails that check`, async () => {
  expect(await page('select-unbound', unboundChoices, s => once(s, from, to))).not.toEqual(unboundRows);
});
test('a button renames and enables a group on a page with no other control', async () => {
  await page('select-group-heading', async (e, send) => {
    const group = () => e("(({label, disabled, ariaLabel}) => [label, disabled, ariaLabel])(document.querySelector('optgroup'))");
    expect(await group()).toEqual(['Suggested', true, null]);
    expect(await e("document.querySelector('select').value")).toBe('basic');
    await pointer(e, send, '[data-testid=rename]');
    expect(await group()).toEqual(['For you', false, null]);
  });
});
const optionLines = e => e(`(() => {
  const menu = document.querySelector('select');
  const options = [...menu.options].filter(option => !option.hasAttribute('data-control-blank'));
  return {
    texts: options.map(option => option.text), value: menu.value,
    attributes: options.flatMap(option => ['label', 'rows'].filter(name => option.hasAttribute(name))),
  };
})()`);
const twoLines = {
  texts: ['Listening Audio on front, transcript on back', 'Listening Transcript on front'],
  value: 'listening', attributes: [],
};
test('an option with a line under its title keeps one text, with a space between them', async () => {
  await page('select-lines', async (e, send) => {
    expect(await optionLines(e)).toEqual(twoLines);
    await pointer(e, send, '[data-testid=revise]');
    expect((await optionLines(e)).texts[0]).toBe('Listening Audio on front, picture on back');
    await e("document.querySelector('select').blur()");
    await selectByTyping(e, send, 'l', 'reading');
    expect(await e("document.querySelector('[data-testid=accepted]').textContent")).toBe('reading');
  });
});
test('two texts without a space between them fail that check', async () => {
  // The page prints the text, and its script writes it again.
  const joined = s => once(s, 'text:text.slice(0,line)', 'text:text.slice(0,line-2)').replaceAll('\t\n</span>', '</span>');
  const {texts} = await page('select-lines', optionLines, joined);
  expect(texts).toEqual(twoLines.texts.map(text => text.replace('Listening ', 'Listening')));
});
async function key(send,key,code,number){await send('Input.dispatchKeyEvent',{type:'keyDown',key,code,windowsVirtualKeyCode:number,...(key==='Enter'?{text:'\r'}:{})});await send('Input.dispatchKeyEvent',{type:'keyUp',key,code,windowsVirtualKeyCode:number})}
async function pointer(e,send,selector,fraction=0.5){const [x,y]=await e(`(()=>{const b=document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();return [b.x+8+(b.width-16)*${fraction},b.y+b.height/2]})()`);await send('Input.dispatchMouseEvent',{type:'mousePressed',x,y,button:'left',clickCount:1});await send('Input.dispatchMouseEvent',{type:'mouseReleased',x,y,button:'left',clickCount:1})}
test('activation shares a rejected boolean with the change listener',async()=>{await page('checkbox-activation',async(e,send)=>{await e(`document.querySelector('input').focus()`);await key(send,' ','Space',32);expect(await e(`document.querySelector('[data-testid=seen]').textContent`)).toBe('true');expect(await e(`document.querySelector('input').checked`)).toBe(false)})});
async function chosenIdentity(e){expect(await e(`document.querySelector('select').selectedIndex`)).toBe(1)}
test('cold duplicate choices project only the runner chosen identity',async()=>{await page('select-duplicate',chosenIdentity)});
test('a wrong duplicate option identity is refused by the cold check',async()=>{await expect(page('select-duplicate',chosenIdentity,s=>once(once(s,' selected',''),'>Second',' selected>Second'))).rejects.toThrow()});
test('an equal-value live select repairs to the runner first identity',async()=>{await page('select-duplicate-live',async(e,send)=>{await selectByTyping(e,send,'s','x','Second');await chosenIdentity(e)})});
for(const mode of ['text','value'])test(`select declares its option ${mode} leaf as an input`,async()=>{const read=e=>e(`(()=>{const n=document.querySelector('select');return [n.value,n.selectedIndex,[...n.options].map(o=>[o.value,o.text,o.selected])]})()`);const edited=await page('select-leaf-'+mode,async(e,send)=>{expect(await e(`document.querySelector('select').selectedIndex`)).toBe(2);await pointer(e,send,'button');return read(e)});expect(edited).toEqual(await page('select-leaf-'+mode+'-rebuilt',read))});
test('skipping select leaf publication is refused by its chosen-identity check',async()=>{await expect(page('select-leaf-value',async(e,send)=>{await pointer(e,send,'button');await chosenIdentity(e)},s=>once(s,'if(r.contains(node))patch({children:[node],firstElementChild:node},[row]);',"if(r.contains(node)&&row.tag!=='select')patch({children:[node],firstElementChild:node},[row]);"))).rejects.toThrow()});
test('a button beside a constant select selects no repair helper',async()=>{const markup=readFileSync(resolve(temp,'constant-select-button.html'),'utf8');expect(markup.includes('function controlRepair')).toBe(false);expect(markup.includes('function controlAdopt')).toBe(false);await page('constant-select-button',async(e,send)=>{await pointer(e,send,'button');expect(await e(`document.querySelector('[data-testid=count]').textContent`)).toBe('1')})});
async function timerChecked(e,send){await e(`document.querySelector('input').focus()`);await key(send,' ','Space',32);await key(send,' ','Space',32);expect(await e(`document.querySelector('input').checked`)).toBe(true);await fixtureReady({evaluate:e},'timer checkbox',`document.querySelector('[data-testid=accepted]').textContent==='false'`);expect(await e(`document.querySelector('input').checked`)).toBe(false)}
test('a live checkbox without UI handlers projects timer writes to its property',async()=>{await page('checkbox-timer',timerChecked)});
test('an attribute-only checked writer is refused without UI handlers',async()=>{await expect(page('checkbox-timer',timerChecked,s=>once(s,"n.checked=n.model;","n.toggleAttribute('checked',n.model);"))).rejects.toThrow()});
test('a repair helper injected into a control-free publication fails the unused-byte check',async()=>{const markup=readFileSync(resolve(temp,'controls-absent.html'),'utf8');const unused=s=>{expect(s.includes('function controlRepair')).toBe(false);expect(s.includes('function controlAdopt')).toBe(false)};unused(markup);expect(()=>unused(markup+'<script>function controlRepair(n,write=false){return n}</script>')).toThrow();await page('controls-absent',async(e,send)=>{await pointer(e,send,'button');expect(await e(`document.querySelector('[data-testid=count]').textContent`)).toBe('1')})});
test('a constant select mounted by a live membership keeps its chosen identity',async()=>{await page('select-mounted',async(e,send)=>{await pointer(e,send,'button');expect(await e(`document.querySelector('select').value`)).toBe('b')})});
test('a constant false checkbox with an input reader still repairs its property',async()=>{await page('checkbox-constant-reader',async(e,send)=>{await checkGesture(e,send);expect(await e(`document.querySelector('input').checked`)).toBe(false)})});

async function checkGesture(e,send){await e(`document.querySelector('input').focus()`);await key(send,' ','Space',32)}

test('a cold select keeps its native input reader',async()=>{await page('cold-select',async(e,send)=>{await pointer(e,send,'[data-testid=wake]');await fixtureReady({evaluate:e},'cold select',`!!document.querySelector('select').oninput`);await selectByTyping(e,send,'a','a');expect(await e(`document.querySelector('select').value`)).toBe('b');expect(await e(`document.querySelector('[data-testid=accepted]').textContent`)).toBe('b')})});
function readonlyProbe(s,excess=false){s=once(s,'<script>(()=>{',"<script>(()=>{const readonlyWork=globalThis.readonlyWork={rows:0,turns:0};");s=once(s,'function turn(body){','function turn(body){readonlyWork.turns++;');s=once(s,'for(const row of rows){let node','for(const row of rows){readonlyWork.rows++;let node');if(excess)s=once(s,"node.setAttribute(name,value);","{for(let i=0;i<16;i++)node.setAttribute(name,value);}");return s}
// The first cold turn also removes its script. Count changes inside the mounted column.
async function readonlyCost(n,seed=false){return page('readonly-'+n,async(e,send)=>{await e(`(()=>{readonlyWork.rows=readonlyWork.turns=0;globalThis.readonlyMutations=0;globalThis.readonlyObserver=new MutationObserver(records=>readonlyMutations+=records.length);globalThis.draft=document.querySelector("input");readonlyObserver.observe(draft.parentElement,{subtree:true,attributes:true,characterData:true,childList:true});globalThis.readonlyStarted=performance.now()})()`);await pointer(e,send,'button');return e(`(()=>{readonlyMutations+=readonlyObserver.takeRecords().length;readonlyObserver.disconnect();return {...readonlyWork,locked:draft.isConnected&&draft.readOnly,mutations:readonlyMutations,retained:document.querySelectorAll('[data-testid=retained]').length,ms:performance.now()-readonlyStarted}})()`)},s=>readonlyProbe(s,seed))}
function readonlyFailures(r){expect(r.locked).toBe(true);return r.rows>6||r.turns!==1||r.mutations!==1}
test('readonly work stays at one changed attribute beside retained rows',async()=>{const rows=[];for(const n of [8,64]){const r=await readonlyCost(n);expect(r.retained).toBe(n);expect(readonlyFailures(r),JSON.stringify(r)).toBe(false);rows.push(r)}console.info('READONLY_WORK_'+publicationMode+'='+JSON.stringify(rows))});
test('excess readonly writes fail the same property law',async()=>{for(const n of [8,64])expect(readonlyFailures(await readonlyCost(n,true))).toBe(true)});
test('static input readonly is a native property',async()=>{await page('readonly-static-input',async(e,send)=>{expect(await e(`document.querySelector('input').readOnly`)).toBe(true);expect((await ax(send,'input'))[0].states.readonly).toBe(true);if(publicationMode==='release')expect(await e(`document.scripts.length`)).toBe(0)})});

import './native-control-repairs-browser.test.mjs';

test('native focus outlines follow keyboard modality and preserve native input', async () => {
  await page('focus-outlines', async (evaluate, send) => {
    const paint = selector => evaluate(`(() => {
      const node = document.querySelector(${JSON.stringify(selector)});
      const style = getComputedStyle(node);
      return [node === document.activeElement, node.matches(':focus-visible'),
        style.outlineWidth, style.outlineStyle, style.outlineOffset, style.outlineColor];
    })()`);
    const ring = [true, true, '2px', 'solid', '1px', 'rgb(51, 119, 255)'];
    const checkbox = '#preview', range = 'input[type=range]';
    await key(send, 'Tab', 'Tab', 9);
    expect(await paint(checkbox)).toEqual(ring);
    await key(send, ' ', 'Space', 32);
    expect(await evaluate("document.querySelector('#preview').checked")).toBe(true);
    await key(send, 'Tab', 'Tab', 9);
    expect(await paint(range)).toEqual(ring);
    expect((await paint(checkbox))[3]).not.toBe('solid');
    const before = await evaluate("document.querySelector('input[type=range]').valueAsNumber");
    await key(send, 'ArrowRight', 'ArrowRight', 39);
    expect(await evaluate("document.querySelector('input[type=range]').valueAsNumber")).toBe(before + 1);
    await key(send, 'Tab', 'Tab', 9);
    expect(await paint('select')).toEqual(ring);
    await selectByTyping(evaluate, send, 'b', 'b');
    await key(send, 'Tab', 'Tab', 9);
    const native = await paint('input[aria-label=Default]');
    expect(native.slice(0, 2)).toEqual([true, true]);
    expect(native.slice(2)).not.toEqual(ring.slice(2));
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', {type, key:'Tab', code:'Tab', windowsVirtualKeyCode:9, modifiers:8});
    }
    expect(await paint('select')).toEqual(ring);
    await send('Emulation.setEmulatedMedia', {features:[{name:'forced-colors',value:'active'}]});
    expect(await evaluate("matchMedia('(forced-colors:active)').matches")).toBe(true);
    expect((await paint('select')).slice(0, 5)).toEqual(ring.slice(0, 5));
    await evaluate(`{
      const label = document.createElement('label');
      label.htmlFor = 'preview';
      label.textContent = 'Preview';
      document.body.append(label);
    }`);
    await pointer(evaluate, send, 'label');
    expect(await evaluate("document.querySelector('#preview').checked")).toBe(false);
    const clicked = await paint(checkbox);
    expect(clicked[3] === 'solid').toBe(clicked[1]);
  });
});

test('press feedback is delivered on the primary down before the action', async () => {
  await page('press-haptic', async (evaluate, send) => {
    await evaluate(`{
      window.cues=[];
      navigator.vibrate=ms=>{cues.push(ms);return true};
      const button=document.querySelector('[data-testid=choose]');
      const label=button.appendChild(document.createElement('span'));
      label.textContent=' here';
    }`);
    const {x,y}=await evaluate(`(()=>{const b=document.querySelector('[data-testid=choose] span').getBoundingClientRect();return {x:b.left+b.width/2,y:b.top+b.height/2}})()`);
    const mouse=type=>send('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1});
    const state=()=>evaluate("[cues.slice(),document.querySelector('[data-testid=count]').textContent]");
    if (publicationMode === 'development') {
      const values=await evaluate(`(()=>{const host=[...document.querySelectorAll('*')].find(n=>n.sessionHost).sessionHost;return ['choose','quiet'].map(id=>host.style(id,'press_haptic'))})()`);
      expect(values).toEqual(['selection','none']);
    }
    await mouse('mousePressed');
    expect(await state()).toEqual([[5],'0']);
    await mouse('mouseReleased');
    expect(await state()).toEqual([[5],'1']);
    await evaluate(`{
      const down=(id,options={})=>document.querySelector('[data-testid='+id+']').dispatchEvent(
        new PointerEvent('pointerdown',{bubbles:true,isPrimary:true,button:0,...options}));
      down('choose',{button:2});down('choose',{isPrimary:false});down('off');down('quiet');
      down('choose');down('again');
      document.querySelector('[data-testid=again]').inert=true;down('again');
    }`);
    expect(await state()).toEqual([[5,12,12],'1']);
    await evaluate("navigator.vibrate=undefined");
    await pointer(evaluate,send,'[data-testid=choose]');
    expect(await state()).toEqual([[5,12,12],'2']);
  });
});
test('haptic commands request vibration in order after the action commits', async () => {
  await page('haptic-command', async (evaluate, send) => {
    await evaluate(`
      window.cues = [];
      window.readCount = () => document.querySelector('[data-testid=count]').textContent;
      navigator.vibrate = pattern => {
        cues.push([pattern, readCount()]);
        return true;
      };
    `);
    const press = async (id, count, patterns) => {
      await pointer(evaluate, send, `[data-testid=${id}]`);
      expect(await evaluate("readCount()")).toBe(count);
      expect(await evaluate("cues.splice(0)")).toEqual(patterns.map(pattern => [pattern, count]));
    };
    await press('refuse', '0', []);
    await press('preview', '0', [5, 12, 12, [12, 60, 12]]);
    await press('save', '1', [[12, 60, 12]]);
    await press('save', '2', [[12, 60, 12, 60, 12]]);
    await evaluate("navigator.vibrate = undefined");
    await press('save', '3', []);
  });
});
test('time uses local dates and updates an inline age at its next minute',async()=>{
  await page('time',async(e,send)=>{
    await e(`globalThis.epochNow=59980;Date.now=()=>epochNow;
      globalThis.times=[...document.querySelectorAll('time')];
      document.dispatchEvent(new Event('visibilitychange'))`);
    expect(await e('times[0].dateTime')).toBe('1970-01-01T00:00:00.000Z');
    expect(await e('times[0].textContent')).toBe(await e("new Intl.DateTimeFormat(undefined,{dateStyle:'medium'}).format(0)"));
    expect(await e('times[1].style.minInlineSize')).toBe('');
    expect(await e('times[1].textContent')).toBe(await e("new Intl.RelativeTimeFormat(undefined,{numeric:'auto'}).format(0,'second')"));
    await e(`new Promise(resolve=>{
      const observer=new MutationObserver(()=>{observer.disconnect();resolve()});
      observer.observe(times[1],{subtree:true,characterData:true,childList:true});
      epochNow=60000;
    })`);
    expect(await e('times[1].textContent')).toBe(await e("new Intl.RelativeTimeFormat(undefined,{style:'short'}).format(-1,'minute')"));
    expect(await e('times.slice(2).map(t=>t.textContent)')).toEqual(['00:00','01:00']);
    await pointer(e,send,'button');
    expect(await e('times.map(t=>Date.parse(t.dateTime))')).toEqual([120000,120000,120000,120000]);
    expect(await e('times[2].textContent')).toBe('01:00');
    expect(await e('times[0].textContent')).not.toContain('No date');
    await pointer(e,send,'button');
    expect(await e('times[0].textContent')).toBe('No date');
    expect(await e('times[0].dateTime')).toBe('');
  });
});

test('calendar inputs preserve wall times, labels and accepted model changes', () => page('calendar', async (e,send) => {
  for (const [type,name] of [['date','Day'],['time','Meal']]) {
    expect((await ax(send,'input[type='+type+']')).some(node=>node.name===name)).toBe(true);
  }
  const values = () => e(`[...document.querySelectorAll('input')].map(n=>[n.type,n.value,n.min,n.max])`);
  expect(await values()).toEqual([
    ['date','2024-02-29','2020-01-01','2030-12-31'],['time','12:30','00:00','23:59']
  ]);
  await e(`const [day,meal]=document.querySelectorAll('input');
    day.value='2024-03-10';day.dispatchEvent(new Event('input',{bubbles:true}));
    meal.value='23:59';meal.dispatchEvent(new Event('input',{bubbles:true}));
    meal.dispatchEvent(new Event('change',{bubbles:true}));`);
  expect(await e("document.querySelector('[data-testid=report]').textContent")).toBe('2024-03-10 23:59 23:59');
  await e("document.querySelector('button').click()");
  expect((await values()).map(row=>row[1])).toEqual(['2025-01-01','00:00']);
  await e("meal.focus()");
  await key(send,'ArrowUp','ArrowUp',38);
  expect(await e("meal.value!=='00:00' && document.querySelector('[data-testid=report]').textContent.includes(' '+meal.value+' ')")).toBe(true);
}));

for (const other of ['menu','text','local']) {
  test('calendar inputs share a page with a '+other+' control', () => page('calendar-'+other, async (e,send) => {
    await e("const meal=document.querySelector('input[type=time]');meal.focus()");
    await key(send,'ArrowUp','ArrowUp',38);
    expect(await e("meal.value!=='12:30' && document.querySelector('[data-testid=report]').textContent.includes(' '+meal.value+' ')")).toBe(true);
    await e("document.querySelector('button').click()");
    expect(await e("meal.value")).toBe('00:00');
    if(other==='menu')expect(await e("document.querySelector('select').value")).toBe('00:00');
    if(other==='local'){
      await e(`const start=document.querySelector('input[type=datetime-local]');
        start.value='2025-01-01T23:15';start.dispatchEvent(new Event('input',{bubbles:true}));`);
      expect(await e("document.querySelector('[data-testid=report]').textContent")).toEndWith('2025-01-01T23:15');
    }
  }));
}
for (const engine of ['chromium', 'webkit', 'firefox']) {
  browserTest(`${engine} keeps a button at the width of the longest title it names`, async () => {
    const host = await suiteBrowser(engine);
    try {
      const open = async (fixture, options) => {
        const page = await host.newPage(options);
        await page.setContent(readFileSync(resolve(temp, fixture + '.html'), 'utf8'));
        const button = page.getByTestId('middle'), next = page.getByTestId('next');
        const read = async () => ({
          title: await button.innerText(),
          width: (await button.boundingBox()).width,
          height: (await button.boundingBox()).height,
          next: (await next.boundingBox()).x,
        });
        return { page, button, next, read };
      };
      const visit = async (fixture, options) => {
        const { page, button, next, read } = await open(fixture, options);
        const rows = [await read()];
        for (const target of [button, next, button]) {
          await target.click();
          rows.push(await read());
        }
        expect(rows.map((row) => row.title.replace(/ +/g, ' '))).toEqual(['Reveal character', 'Hide', 'Ausblenden', 'Zeichen anzeigen']);
        return { page, height: rows[0].height, places: rows.map(({ width, next }) => [width, next].map(Math.round)) };
      };
      const { page, height, places: [reveal, hide, ausblenden, zeichen] } = await visit('sizing-titles-release');
      expect(hide).toEqual(reveal);
      expect(ausblenden).toEqual(zeichen);
      expect(await page.locator('body').ariaSnapshot()).toBe('- button "Zeichen anzeigen"\n- button "Next"');
      const [copied, ...found] = await page.evaluate(() => {
        getSelection().selectAllChildren(document.body);
        const text = String(getSelection());
        getSelection().removeAllRanges();
        return [text, window.find('Ausblenden'), window.find('Next')];
      });
      expect(copied).not.toContain('Ausblenden');
      expect(found).toEqual([false, true]);
      const styled = (await visit('sizing-titles-styled')).places;
      expect([styled[1], styled[2]]).toEqual([styled[0], styled[3]]);
      expect(styled[0][0]).toBeGreaterThan(reveal[0] * 1.5);
      // A caption that may not wrap keeps its width where there is no room for it.
      const narrow = await visit('sizing-titles-styled', { viewport: { width: 120, height: 600 } });
      expect(narrow.places.map(([width]) => width)).toEqual(styled.map(([width]) => width));
      const { height: ordinary, places: plain } = await visit('no-sizing-titles');
      expect(height).toBe(ordinary);
      expect(plain[1][0]).toBeLessThan(plain[0][0]);
      expect([plain[0], plain[3]]).toEqual([reveal, zeichen]);
      // A symbol beside the titles and its gap count once.
      const marked = (await visit('sizing-titles-symbol')).places;
      const unnamed = (await visit('no-sizing-titles-symbol')).places;
      expect(marked).toEqual([unnamed[0], unnamed[0], unnamed[3], unnamed[3]]);
      expect(unnamed[0][0]).toBeGreaterThan(reveal[0] + 20);
      // The first paint has the final width before any script runs.
      const painted = await (await open('sizing-titles-hidden', { javaScriptEnabled: false })).read();
      expect([painted.title, Math.round(painted.width)]).toEqual(['Hide', reveal[0]]);
    } finally { await host.close(); }
  }, 60000);
}
/** The filters that a page shows as chosen, and what its action has received. */
const filters = page => page.evaluate(() => [
  [...document.querySelector('select').selectedOptions].map(o => o.value).join(),
  document.querySelector('[data-testid=got]').textContent,
]);
/** Clicks the option with this value as a person adds to or takes from a selection. */
const toggleFilter = async (page, value) => {
  // WebKit draws an option without a box that a locator could click.
  const [x, y] = await page.locator(`option[value="${value}"]`).evaluate(option => {
    const box = option.getBoundingClientRect();
    return [box.x + 10, box.y + box.height / 2];
  });
  await page.keyboard.down('ControlOrMeta');
  await page.mouse.click(x, y);
  await page.keyboard.up('ControlOrMeta');
};
for (const engine of ['chromium', 'firefox', 'webkit']) for (const mode of ['release', 'development']) {
  browserTest(`${engine} ${mode} keeps a multiple select on the state of its options`, async () => {
    const host = await suiteBrowser(engine);
    const page = await host.newPage({viewport: {width: 400, height: 500}});
    const press = id => page.locator(`[data-testid=${id}]`).click();
    try {
      await page.setContent(readFileSync(resolve(temp, `several-${mode}.html`), 'utf8'));
      expect(await filters(page)).toEqual(['deck-1,deck-2', '']);
      expect(await page.locator('select').ariaSnapshot()).toContain('listbox "Filters"');
      // One of two filters with the same label goes, then a third comes, in the options' order.
      await toggleFilter(page, 'deck-1');
      await toggleFilter(page, 'verbs');
      let got = '[deck-2][deck-2,verbs]';
      expect(await filters(page)).toEqual(['deck-2,verbs', got]);
      // A state that refuses the choice sets the browser's selection back.
      await press('lock');
      await toggleFilter(page, 'deck-2');
      got += '[verbs]';
      expect(await filters(page)).toEqual(['deck-2,verbs', got]);
      await press('lock');
      await press('turn');
      await toggleFilter(page, 'deck-1');
      got += '[deck-2,verbs,deck-1]';
      expect(await filters(page)).toEqual(['deck-2,verbs,deck-1', got]);
      await press('reset');
      expect(await filters(page)).toEqual(['deck-2', got]);
    } finally { await page.close(); }
  }, 30000);
}
for (const name of ['several', 'several-large']) browserTest(`${name}: a choice made before the script runs reaches the action before the next press`, async () => {
  const host = await suiteBrowser();
  const page = await host.newPage();
  try {
    const html = readFileSync(resolve(temp, `${name}-release.html`), 'utf8');
    // The page adopts its own elements by position, so this script leaves none behind.
    const early = `<script>document.querySelector("option[value=deck-1]").selected=false;document.currentScript.remove()</script>`;
    const at = html.indexOf('<script', html.indexOf('</select>'));
    expect(at).toBeGreaterThan(0);
    await page.setContent(html.slice(0, at) + early + html.slice(at));
    await page.locator('[data-testid=lock]').click();
    await page.waitForFunction(() => document.querySelector('[data-testid=got]').textContent);
    expect(await filters(page)).toEqual(['deck-2', '[deck-2]']);
  } finally { await page.close(); }
});
for (const [name, shown, heard] of [
  ['several', 'deck-1,deck-2,verbs', '[deck-1,deck-2,verbs]'],
  // Nobody can choose here until the page lets go of the select again.
  ['several-inert', 'deck-1,deck-2', ''],
]) browserTest(`${name}: a choice that the browser restores reaches the action, or goes`, async () => {
  const host = await suiteBrowser();
  const page = await host.newPage();
  try {
    html = readFileSync(resolve(temp, `${name}-release.html`), 'utf8');
    await page.goto(server.url.href);
    if (name !== 'several') await page.locator('[data-testid=lock]').click();
    await toggleFilter(page, 'verbs');
    expect(await filters(page)).toEqual(['deck-1,deck-2,verbs', '[deck-1,deck-2,verbs]']);
    await page.goto(new URL('/leave', server.url).href);
    // The page's own `pageshow` listener runs before the event that ends this wait.
    await page.goBack({waitUntil: 'load'});
    await page.evaluate(() => new Promise(done => setTimeout(done)));
    expect(await filters(page)).toEqual([shown, heard]);
  } finally { await page.close(); }
});
for (const [name, kept, mutate] of [
  ['a select without a value keeps the choice that the browser restores', true, s => s],
  ['a select that only tells its action of a restored choice fails that check', false, s => once(s, 'n._picked=p.value', '0')],
]) browserTest(name, async () => {
  const host = await suiteBrowser();
  const page = await host.newPage();
  try {
    html = mutate(readFileSync(resolve(temp, 'select-unbound-release.html'), 'utf8'));
    await page.goto(server.url.href);
    await page.getByTestId('flat').selectOption('hard');
    await page.goto(new URL('/leave', server.url).href);
    await page.goBack({waitUntil: 'load'});
    await page.waitForFunction(() => document.querySelector('[data-testid=seen]').textContent);
    await page.getByTestId('turn').click();
    expect(await page.getByTestId('seen').textContent()).toBe('hard ');
    expect(await page.getByTestId('flat').inputValue() === 'hard').toBe(kept);
  } finally { await page.close(); }
});
async function suggestions(e, send) {
  const chosen = () => e(`document.querySelector('[data-testid=chosen]').textContent`);
  const offered = id => e(`[...document.querySelector('[data-testid=${id}]').list.options].map(o => o.value)`);
  const slider = `document.querySelector('[data-testid=goal]')`;
  // The browser marks each suggestion, so the slider without its list is another picture.
  const picture = async () => {
    const clip = await e(`(r => ({x: r.x, y: r.y - 8, width: r.width, height: r.height + 16, scale: 1}))(${slider}.getBoundingClientRect())`);
    return (await send('Page.captureScreenshot', {clip})).data;
  };
  const marked = await picture();
  await e(`${slider}.removeAttribute('list')`);
  expect(await picture()).not.toBe(marked);
  await e(`${slider}.setAttribute('list', document.querySelector('datalist').id)`);
  expect(await picture()).toBe(marked);
  expect(await e(`[...document.querySelectorAll('datalist')].map(n => n.getClientRects().length)`)).toEqual([0, 0, 0, 0, 0, 0]);
  expect(await offered('goal')).toEqual(['5', '10', '15', '20', '25']);
  // A mark moves nothing: each key moves by the step, and the ends hold.
  await e(`${slider}.focus()`);
  for (const [name, code, values] of [['ArrowRight', 39, [20, 25, 25]], ['ArrowLeft', 37, [20, 15, 10, 5, 5]]])
    for (const value of values) {
      await key(send, name, name, code);
      expect(await chosen()).toBe(`${value} minutes, `);
    }
  // A field offers its suggestions, follows the state and takes any other text.
  expect(await offered('fruit')).toEqual(['Apple', 'Pear']);
  await pointer(e, send, '[data-testid=ripen]');
  expect(await offered('fruit')).toEqual(['Apple', 'Pear', 'Plum']);
  expect((await ax(send, '[data-testid=fruit]'))[0]).toMatchObject({role: 'combobox', name: 'Fruit'});
  await e(`document.querySelector('[data-testid=fruit]').focus()`);
  await send('Input.insertText', {text: 'Quince'});
  expect(await chosen()).toBe('5 minutes, Quince');
  // The browser's own picker offers the values. Its choice reaches the app as a typed one does.
  for (const [id, type, values] of [
    ['day', 'date', ['2026-12-24', '2026-12-31']], ['start', 'datetime-local', ['2026-12-24T09:00', '2026-12-31T18:30']], ['time', 'time', ['09:00', '18:30']], ['ink', 'color', ['#112233', '#abcdef']],
  ]) {
    const field = `document.querySelector('[data-testid=${id}]')`;
    expect(await e(`[${field}.type, ${field}.list.id]`)).toEqual([type, id + 's']);
    expect(await offered(id)).toEqual(values);
    await e(`(n => { n.value = n.list.options[1].value; for (const type of ['input', 'change']) n.dispatchEvent(new Event(type, {bubbles: true})); })(${field})`);
    expect(await e(`document.querySelector('[data-testid=${id}s]').textContent`)).toBe(values[1]);
  }
}
test('a slider and a text field offer the suggestions of their datalists', () => page('suggestions', suggestions));
test('a field that lost its list is refused', () =>
  expect(page('suggestions', suggestions, s => once(once(s, ' list="fruits"', ''), 'list:"fruits",', ''))).rejects.toThrow(/null/));
/** What each field offers, as the browser reads it: the text, the value and whether it can be chosen.
 * Firefox leaves a disabled option out of `list.options`. */
const offers = page => page.locator('input').evaluateAll(fields =>
  fields.map(n => [...n.list.querySelectorAll('option')].map(o => [o.label, o.value, !o.disabled])));
async function offeredValues(page) {
  const berlin = ['Berlin', '10', false], bergen = ['Bergen', '20', true], bern = ['Bern', '30', true];
  // Each instance of a component has its own list, although both write one id.
  const drinks = [[['Best Tea', 'Tea-1', true]], [['Best Milk', 'Milk-1', true]]];
  expect(await offers(page)).toEqual([[berlin, bergen, bern], ...drinks]);
  const city = page.getByTestId('city');
  await city.click();
  for (const [key, text, cities] of [
    ['B', 'B', [berlin, bergen, bern]], ['e', 'Be', [berlin, bern]], ['r', 'Ber', [berlin, bergen, bern]],
  ]) {
    await page.keyboard.press(key);
    expect(await offers(page)).toEqual([cities, ...drinks]);
    expect(await city.evaluate(n => [n === document.activeElement, n.value, n.selectionStart])).toEqual([true, text, text.length]);
  }
}
/** Types into the city field and takes the first suggestion. Only Firefox opens its suggestions without a window. */
async function firstChoice(page, typed) {
  const city = page.getByTestId('city');
  // Nothing tells a page that the suggestions are open, and keys that come before have no effect.
  for (let wait = 100; wait < 10000; wait *= 2) {
    await city.fill('');
    await city.pressSequentially(typed);
    await page.waitForTimeout(wait);
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await page.waitForTimeout(100);
    if (await city.inputValue() !== typed) break;
  }
  return [await city.inputValue(), await page.getByTestId('code').textContent()];
}
async function chosenValues(page) {
  expect(await firstChoice(page, 'B')).toEqual(['20', '20']);
  expect(await firstChoice(page, 'Be')).toEqual(['30', '30']);
}
async function suggestionValues(engine, mode, check, mutate = s => s) {
  const host = await suiteBrowser(engine);
  const page = await host.newPage();
  try {
    await page.setContent(mutate(readFileSync(resolve(temp, `suggestion-values-${mode}.html`), 'utf8')));
    await check(page);
  } finally { await page.close(); }
}
const suggestionSeeds = [
  ['holds its text in place of its value', s => once(once(s, ' value="20"', ''), '{value:"20"}', '{}')],
  ['can be chosen although it is disabled', s => once(once(s, ' disabled ', ' '), ',disabled:""', '')],
  ['stays after the state took it away', s => once(s, '...(s1?', '...(true?')],
];
const sharedList = ['comes from the list of another instance', s => s.replaceAll('kinds@2.0', 'kinds@1.0')];
for (const [engine, check, seeds] of [
  ['chromium', offeredValues, [...suggestionSeeds, sharedList]], ['webkit', offeredValues, []],
  ['firefox', offeredValues, []], ['firefox', chosenValues, suggestionSeeds],
]) {
  const does = check === chosenValues ? 'puts the value of a chosen suggestion into its field' : 'reads the suggestions of the state';
  for (const mode of ['release', 'development'])
    browserTest(`${engine} ${mode} ${does}`, () => suggestionValues(engine, mode, check), 60000);
  for (const [fault, seed] of seeds) browserTest(`${engine} ${does}: a suggestion that ${fault} is refused`, async () =>
    expect(await rejectionMessage(suggestionValues(engine, 'release', check, seed))).toMatch(/toEqual/), 60000);
}
