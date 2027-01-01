import {suiteBrowser} from '../../../../tools/browser/launch.mjs';
import {publications,site} from '../sites.mjs';
import {source} from './publication.mjs';

// The first publication can itself run inside the native pageshow dispatch.
async function choicePublication(browser){
  const read=name=>Bun.file(new URL('../../../src/control/'+name,import.meta.url)).text();
  const start=await read('quiet-start.js'),publish=await read('quiet-publish.js');
  const page=await browser.newPage();
  try{
    await page.goto('data:text/html,'+encodeURIComponent('<main><input type="checkbox"><input type="checkbox"></main><script>'+
      'const r=document.querySelector("main"),[before,during]=r.children,controlRestored=new Map([[before,0],[during,0]]);'+
      'window.writes=[];const prop=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"checked");'+
      'for(const n of r.children)Object.defineProperty(n,"checked",{get:prop.get,set(v){writes.push([n===before?"before":"during",event?.type,v]);prop.set.call(n,v)}});'+
      'function controlRepair(n,force){if(force||n.checked!==n.model)n.checked=n.model;}'+start+
      'function publish(n,value){n.model=value;'+publish+'}publish(before,false);'+
      'addEventListener("pageshow",()=>{publish(before,false);publish(during,false);},{once:true});</script>'));
    await page.waitForFunction(()=>window.writes?.length>=2);
    const writes=await page.evaluate(()=>{
      dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}));return window.writes;
    });
    if(JSON.stringify(writes)!=='[["before","pageshow",false],["during","pageshow",false]]')
      throw Error('Choice publication '+JSON.stringify(writes));
  }finally{await page.close();}
}
// The hourly run measures 1, 10 and 100 controls. `bun work.mjs COUNT [READABLE]` measures
// another size alone: a page of 1,000 controls takes minutes to publish.
export async function workLaw(counts=[1,10,100],readable){
  const browser=await suiteBrowser(),results=[];
  try{
    for(const count of counts)for(const reached of new Set(readable??[0,1,count])){
      const controls=Array.from({length:count},()=>['text',true]);
      const reads=Array.from({length:reached},(_,i)=>i);
      let contract=source({controls,actions:['save','submit'],reads});
      if(reached<count){
        contract=contract.replace('  action follow','  action inspect\n    calls = v'+(count-1)+'\n  action follow')
          .replace('input=edit0','input=edit0 blur=inspect');
      }
      const pub=publications({work:contract});
      // The document, or a script file that it names, holds the function.
      let measured=false;
      const server=site(pub.dirs.get('work/release'),null,text=>{
        const signature='function controlSnapshot(e,nodes){';
        if(!text.includes(signature))return text;
        measured=true;
        return text.replace(signature,
          signature+'if(!window.measure)return scan(e,nodes);const row=[];measure.push(row);window.sampleRead=row;try{return scan(e,nodes)}finally{window.sampleRead=null}}function scan(e,nodes){')
          .replace('function controlRead(n){','function controlRead(n){window.sampleRead?.push(n.dataset.testid);');
      });
      const page=await browser.newPage(),errors=[];
      page.on('pageerror',error=>errors.push(error.message));
      try{
        await page.goto(server.url);
        if(!measured)throw Error('Missing snapshot measure');
        const field=page.getByTestId('f0');await field.focus();
        await field.evaluate(n=>{
          n.dispatchEvent(new Event('keydown',{bubbles:true}));
          window.dispatchEvent(new Event('keydown'));
          window.dispatchEvent(new Event('input'));
          window.measure=[];window.keyReads=[];window.keyQueries=0;
          // A keystroke queries no part of the document.
          for(const owner of [Element.prototype,Document.prototype])for(const name of ['querySelectorAll','querySelector']){
            const query=owner[name];
            owner[name]=function(...args){if(['keydown','input'].includes(window.event?.type))window.keyQueries++;return query.apply(this,args);};
          }
          const prop=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');
          Object.defineProperty(HTMLInputElement.prototype,'value',{...prop,get(){
            if(window.event?.type==='keydown')window.keyReads.push(this.dataset.testid);
            return prop.get.call(this);
          }});
        });
        await page.keyboard.press('x');
        const rows=await page.evaluate(()=>window.measure);
        if(errors.length||rows.length!==1||JSON.stringify(rows[0])!==JSON.stringify(reads.map(i=>'f'+i)))
          throw Error(JSON.stringify({count,reached,rows,errors}));
        const ordinary=await page.evaluate(()=>window.keyReads.splice(0));
        await page.keyboard.press('Enter');
        const enter=await page.evaluate(()=>window.keyReads);
        const expected=JSON.stringify(reads.map(i=>'f'+i));
        if([ordinary,enter].some(got=>JSON.stringify(got)!==expected))throw Error('Keystroke property reads '+JSON.stringify({count,reached,ordinary,enter}));
        const queries=await page.evaluate(()=>window.keyQueries);
        if(queries)throw Error('Keystroke document queries '+JSON.stringify({count,reached,queries}));
        results.push({controls:count,readable:reached,samples:rows.length,reads:ordinary.length,enter:enter.length,queries});
      }finally{await page.close();server.close();pub.close();}
    }
    const radio=source({controls:[['checkbox',false]],actions:['save'],press:0}).replace('type="checkbox"','type="radio"');
    let refused=false;
    try{const p=publications({radio});p.close();}catch(e){if(!String(e).includes('controlled group selection'))throw e;refused=true;}
    if(!refused)throw Error('Radio publication needs a drawn control class');
    const page=await browser.newPage();
    try{
      await page.setContent('<input type="radio" name="choice"><input type="radio" name="choice" checked>');
      await page.evaluate(()=>addEventListener('click',e=>window.radioClick=[e.target.checked,document.querySelectorAll('input')[1].checked],true));
      await page.locator('input').first().click();
      if(JSON.stringify(await page.evaluate(()=>window.radioClick))!=='[true,false]')throw Error('Radio click missed its post-toggle value');
    }finally{await page.close();}
    await choicePublication(browser);
    return {keystroke:results,radio:{publication:'controlled group selection refused',atClick:[true,false]},
      pageshow:{before:1,during:1,retained:0}};
  }finally{await browser.close();}
}
if(import.meta.main){
  const [count,reached]=process.argv.slice(2).map(Number);
  console.log(JSON.stringify(await workLaw(count?[count]:undefined,reached===undefined?undefined:[reached])));
  process.exit(0);
}
