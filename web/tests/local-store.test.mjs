import {expect, test} from 'bun:test';
import {chromium, firefox, webkit} from 'playwright-core';
import {readFileSync} from 'node:fs';

const store=readFileSync(new URL('../src/local-store.js',import.meta.url),'utf8');
const fixture=`${store}
const w={name:"notes",key:"id",order:"stamp",desc:true,fields:[["id",["s"]],["stamp",["n"]]]};
const db=localOpen("trial");
async function transact(points=[],install=false){
  return (await localTransaction(await db,[w],points,install))[0].values;
}
function put([id,stamp]){
  return {w,row:{id,stamp},op:stamp===null?'Remove':'Put'};
}`;

// The native order test runs the same edit stream against the collection engine.
function schedule(){
  let seed=1218;
  const draws=()=>seed=(Math.imul(seed,1664525)+1013904223)>>>0;
  const tabs=[[],[]],model=new Map();
  for(let i=0;i<500;i++){
    const tab=draws()>>>31;
    const id=String(2*(draws()%48)+tab).padStart(5,'0');
    const stamp=draws()%19;
    tabs[tab].push([id,stamp||null]);
    if(stamp)model.set(id,stamp);
    else model.delete(id);
  }
  return {tabs,rows:[...model].sort(([a,x],[b,y])=>y-x||Number(a)-Number(b))};
}

for(const engine of [chromium,firefox,webkit])test(engine.name()+' ordered transactions',async()=>{
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response('<!doctype html>',{headers:{'Content-Type':'text/html'}})});
  const browser=await engine.launch();
  try{
    const context=await browser.newContext();
    const pages=await Promise.all([context.newPage(),context.newPage()]);
    for(const page of pages){
      await page.goto(server.url.href);
      await page.addScriptTag({content:fixture});
      await page.evaluate(()=>transact([],true));
    }
    const {tabs,rows}=schedule();
    await Promise.all(pages.map((page,i)=>page.evaluate(async steps=>{
      for(const step of steps)await transact([put(step)]);
    },tabs[i])));
    for(const page of pages)expect(await page.evaluate(()=>transact())).toEqual(rows);
    const first=pages[0];
    expect(await first.evaluate(async()=>{
      try{await transact([put(['00000',42]),{w,op:'Set',row:{id:'missing',stamp:1}}]);}
      catch{return transact();}
    })).toEqual(rows);
    // Match the native engine's byte order across prefixes, zero bytes and UTF-16 boundaries.
    expect(await first.evaluate(async()=>{
      const text={...w,name:'titles',fields:[['id',['s']],['stamp',['s']]]};
      const values=['a','a\0z','a','\u{10000}','\ue000',''];
      const points=values.map((stamp,id)=>({w:text,op:'Put',row:{id:String(id),stamp}}));
      const run=async install=>(await localTransaction(await db,[text],points,install))[0].values;
      const desc=await run(true);
      text.name='ascending';
      text.desc=false;
      return [desc,await run(true)].map(rows=>rows.map(([id])=>id).join(''));
    })).toEqual(['341025','502143']);
    const timings=await first.evaluate(async()=>{
      const tx=(await db).transaction(['catalog','rows'],'readwrite');
      const table=tx.objectStore('rows');
      const catalog=tx.objectStore('catalog');
      const state=await new Promise(resolve=>{const read=catalog.get('collections');read.onsuccess=()=>resolve(read.result);});
      state.notes.count=10000;
      catalog.put(state,'collections');
      table.clear();
      for(let i=0;i<10000;i++)table.put(localPosition(w,{id:String(i),stamp:i}));
      await new Promise((resolve,reject)=>{tx.oncomplete=resolve;tx.onabort=reject;});
      const t=performance.now(),run=await transact(),edit=performance.now();
      const after=await transact([put(['0',10000])]),end=performance.now();
      w.seek=9872;
      return {read:edit-t,edit:end-edit,count:run.length,first:run[0],changed:after[0],last:(await transact()).at(-1)};
    });
    console.log(engine.name(),timings);
    expect(timings).toMatchObject({count:128,first:['9999',9999],changed:['0',10000],last:['1',1]});
  }finally{await browser.close();server.stop(true);}
},180000);

test('reject damaged counts and field descriptors without changing the store',async()=>{
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response('test')});
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage();
    await page.goto(server.url.href);
    await page.addScriptTag({content:fixture});
    const messages=await page.evaluate(async()=>{
      await transact([],true);
      const errors=[];
      const attempt=async points=>{
        try{await transact(points,true);errors.push('accepted');}
        catch(e){errors.push(e.message);}
      };
      await attempt([put(['bad',Infinity])]);
      w.seek=150;
      for(const count of [0,1,129]){
        const tx=(await db).transaction(['catalog','rows'],'readwrite');
        const meta=tx.objectStore('catalog'),rows=tx.objectStore('rows');
        const catalog=await localRequest(meta.get('collections'));
        catalog.notes.count=300;
        meta.put(catalog,'collections');
        for(let i=0;i<count;i++)rows.put(localPosition(w,{id:String(i),stamp:i}));
        await attempt([]);
        w.seek=0;
        await attempt([put(['extra',10])]);
        const table=(await db).transaction('rows').objectStore('rows');
        if(await localRequest(table.count())!==count)errors.push('changed');
        w.seek=150;
      }
      for(const fields of [null,[null],[],[['id',['s']],['stamp',['n']]]]){
        const meta=(await db).transaction('catalog','readwrite').objectStore('catalog');
        const catalog=await localRequest(meta.get('collections'));
        catalog.notes.shape.fields=fields;
        catalog.notes.count=fields?.length===2?1:129;
        meta.put(catalog,'collections');
        await attempt([]);
      }
      return errors;
    });
    expect(messages[0]).toContain('invalid');
    expect(messages.slice(1).map(m=>m.includes('damaged'))).toEqual(Array(10).fill(true));
  }finally{await browser.close();server.stop(true);}
},30000);
