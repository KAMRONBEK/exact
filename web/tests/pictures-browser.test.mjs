// LLP 1162.003: a source that answers an `Image`. The app of `pictures/` shows twelve of a long
// list of pictures at a time, and a large one above them.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture=join(import.meta.dir,'pictures');
const png=readFileSync(join(fixture,'assets/thumb.png'));
const cors={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'Authorization'};
const picture={headers:{...cors,'Content-Type':'image/png'},body:png};
let browser,root,url;
const servers=[];

/** Publish the app in `dir`, serve it, and give its address, page and recorded policy. */
function site(name,dir){
  const out=join(root,name);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',dir,'--out',out,'--json']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const policy=JSON.parse(built.stdout).result.head_policies?.['index.html'];
  const serve=staticPublication(out);
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname}=new URL(request.url),{found}=await serve(pathname);
    const type=pathname.endsWith('.js')?'text/javascript':'text/html; charset=utf-8';
    const headers={'Content-Type':type,...(found.policy&&{'Content-Security-Policy':found.policy})};
    return new Response(found.body,{headers});
  }});
  servers.push(server);
  return {url:server.url.href,html:readFileSync(join(out,'index.html'),'utf8'),policy};
}

beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-pictures-'));
  // The first publication can compile the publisher.
  ({url}=site('site',fixture));
  browser=await suiteBrowser(process.env.EXACT_WINDOW_BROWSER||'chromium');
},600000);
afterAll(async()=>{
  await browser?.close();
  for(const server of servers)server.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

/** Publish a copy of the fixture that `edit` changes. */
function variant(name,edit){
  const dir=join(root,name+'-app');
  cpSync(fixture,dir,{recursive:true});
  for(const [file,change] of Object.entries(edit))writeFileSync(join(dir,file),change(readFileSync(join(dir,file),'utf8')));
  return site(name,dir);
}

/** Run `body` on a page whose photo server replies what `reply(id, token)` gives. */
async function visit(reply,body,address=url,window=browser){
  const page=await window.newPage(),errors=[],asked=[];
  page.on('pageerror',error=>errors.push(error.message));
  await page.addInitScript(()=>{
    globalThis.live=new Set();
    globalThis.made=0;
    const {createObjectURL,revokeObjectURL}=URL;
    URL.createObjectURL=blob=>{const src=createObjectURL.call(URL,blob);made++;live.add(src);return src;};
    URL.revokeObjectURL=src=>{live.delete(src);revokeObjectURL.call(URL,src);};
    // While `holding`, a picture that has loaded waits in `held` for the test.
    globalThis.held=[];
    const {Image}=globalThis;
    globalThis.Image=function(){
      const image=new Image;
      if(globalThis.holding)Object.defineProperty(image,'onload',{set:done=>image.addEventListener('load',()=>held.push(done))});
      return image;
    };
  });
  await page.route(/photos\.example/,route=>{
    const request=route.request();
    if(request.method()==='OPTIONS')return route.fulfill({status:204,headers:cors});
    const id=Number(request.url().split('/').at(-2)),token=request.headers().authorization;
    asked.push([id,token]);
    return route.fulfill(reply(id,token));
  });
  try{
    await page.goto(address,{waitUntil:'domcontentloaded'});
    await body(page,asked);
    expect(errors).toEqual([]);
  }finally{await page.close();}
}
const live=page=>page.evaluate(()=>live.size);
const shown=(page,id)=>page.waitForFunction(id=>{
  const image=document.querySelector(`[data-testid="${id}"]`),img=image?.matches('img')?image:image?.querySelector('img');
  return img?.src.startsWith('blob:')&&img.naturalWidth===16;
},id,{timeout:10000});
const reads=(page,id,text)=>page.waitForFunction(([id,text])=>document.querySelector(`[data-testid="${id}"]`)?.textContent===text,[id,text],{timeout:10000});

test('the request has the header and the page shows the picture',()=>visit(()=>picture,async(page,asked)=>{
  await shown(page,'large');
  for(let i=0;i<12;i++)await shown(page,`picture-${i}`);
  await reads(page,'size-11','11: 16');
  expect(asked.length).toBe(13);
  expect(asked.every(([,token])=>token==='Bearer one')).toBe(true);
  expect(await live(page)).toBe(13);
  await page.getByTestId('close').click();
  await page.waitForFunction(()=>live.size===12);
}),60000);

test('a picture that loads after its item has left is let go at once',()=>visit(()=>picture,async page=>{
  await shown(page,'picture-11');
  await shown(page,'large');
  await page.evaluate(()=>{globalThis.holding=true;});
  await page.getByTestId('next').click();
  await page.waitForFunction(()=>held.length===4);
  await page.getByTestId('leave').click();
  await page.waitForFunction(()=>live.size===4);
  await page.evaluate(()=>{for(const done of held)done();});
  await page.waitForFunction(()=>live.size===0,null,{timeout:5000});
}),60000);

test('200 pictures passed by leave the addresses of 12',()=>visit(()=>picture,async(page,asked)=>{
  for(let top=0;top<=188;top+=4){
    if(top)await page.getByTestId('next').click();
    await reads(page,'size-11',`${top+11}: 16`);
    expect(await live(page)).toBeLessThanOrEqual(13);
  }
  await shown(page,'picture-11');
  expect(asked.length).toBe(201);
  expect(new Set(asked.map(([id])=>id)).size).toBe(201);
  expect(await page.evaluate(()=>made)).toBe(201);
  expect(await live(page)).toBe(13);
}),120000);

test('a refused token fails, a new token shows the pictures, and leaving removes them',()=>visit(
  (id,token)=>token==='Bearer two'?picture:{status:401,headers:cors,body:'{}'},
  async(page,asked)=>{
    await page.waitForFunction(()=>document.querySelector('[data-testid="failure"]').textContent.includes('401'));
    expect(await live(page)).toBe(0);
    await page.getByTestId('renew').click();
    await shown(page,'large');
    await shown(page,'picture-11');
    await reads(page,'failure','');
    expect(asked.length).toBe(26);
    await page.getByTestId('leave').click();
    await page.waitForFunction(()=>live.size===0);
    expect(await page.getByTestId('large').count()+await page.getByTestId('picture-0').count()).toBe(0);
  }),60000);

for(const [name,reply,failure] of [
  ['HTML',{headers:{...cors,'Content-Type':'text/html'},body:'<html>Sign in</html>'},'error: the reply is no picture'],
  ['HTML that says it is a PNG',{headers:picture.headers,body:'<html>Sign in</html>'},'error: the reply is no picture'],
  ['SVG, which can run a script',{headers:{...cors,'Content-Type':'image/svg+xml'},body:'<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"/>'},'error: the reply is no picture'],
  ['more than 16 MiB',{headers:picture.headers,body:Buffer.concat([png,Buffer.alloc(16777217-png.length)])},'refused: the picture is larger than 16 MiB'],
])test(`a reply of ${name} fails the resource`,()=>visit(id=>id===1000?reply:picture,async page=>{
  await reads(page,'failure',failure);
  await shown(page,'picture-11');
  expect(await page.getByTestId('large').count()).toBe(0);
  expect(await live(page)).toBe(12);
}),60000);

test('a page of a route asks once for each picture',async()=>{
  // The launch script of a view this large has the transport of every request, and asks for `about`.
  const routed=variant('routed',{'app.contract':text=>`routes nav
  tab home "/"
  tab other "/other"

type Album = { name: string }

source album(id: number) -> Album
  url "http://photos.example/api/{id}/album"

`+text.replace('  view\n    column\n',`  resource about = album(2000)
  view
    column
      text about.name testId="about"
`)+'      text "row"\n'.repeat(1200)});
  expect(routed.html).toContain('data-exact-route-requests');
  const album={headers:{...cors,'Content-Type':'application/json'},body:'{"name":"Lakes"}'};
  await visit(id=>id===2000?album:picture,async(page,asked)=>{
    await shown(page,'large');
    for(let i=0;i<12;i++)await shown(page,`picture-${i}`);
    await reads(page,'about','Lakes');
    expect(asked.length).toBe(14);
    expect(await live(page)).toBe(13);
  },routed.url);
},60000);

test('an embedded app that ends lets go of its pictures, also of one that loads',async()=>{
  const out=join(root,'embedded');
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',fixture,'--out',out,'--embed']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:({url})=>{
    if(url.endsWith('/index.js'))return new Response(Bun.file(join(out,'index.js')));
    return new Response('<main></main>',{headers:{'Content-Type':'text/html'}});
  }});
  servers.push(server);
  await visit(()=>picture,async page=>{
    const mount=()=>page.evaluate(async()=>{
      globalThis.app=(await import('/index.js')).mount(document.querySelector('main'));
    });
    await mount();
    await page.waitForFunction(()=>live.size===13);
    await page.evaluate(()=>app.destroy());
    await page.waitForFunction(()=>live.size===0,null,{timeout:5000});
    await page.evaluate(()=>{globalThis.holding=true;});
    await mount();
    await page.waitForFunction(()=>held.length===13);
    await page.evaluate(()=>{app.destroy();for(const done of held)done();});
    await page.waitForFunction(()=>live.size===0,null,{timeout:5000});
  },server.url.href);
},60000);

test('a policy that names image origins takes `blob:` only for a source that answers an `Image`',async()=>{
  const named=text=>JSON.stringify({...JSON.parse(text),host:{web:{csp:{'img-src':['https://images.example']}}}});
  const pictures=variant('policy',{'app.json':named});
  expect(pictures.policy).toEndWith("; img-src 'self' data: https://images.example blob:");
  await visit(()=>picture,page=>shown(page,'picture-11'),pictures.url);
  // An app's own type of that name is JSON.
  const own=text=>'type Image = { src: string, width: number, height: number }\n'+text;
  const {html,policy}=variant('json',{'app.json':named,'app.contract':own});
  expect(policy).toEndWith("; img-src 'self' data: https://images.example");
  expect(html).not.toContain('blob:');
  expect(html).not.toContain('createObjectURL');
},60000);

// `host.web.pictureCache`: 500 items, an account in `userId`, and a way back up the list.
const kept={
  'app.json':text=>JSON.stringify({...JSON.parse(text),host:{web:{pictureCache:{account:'userId',sources:['thumb']}}}}),
  'app.contract':text=>text
    .replace('  state token = "one"\n','  state token = "one" persist\n  state userId = "ada" persist\n')
    .replace('  action leave()\n','  action back()\n    top = top - 4\n  action again()\n    refresh large\n  action other()\n    userId = "bo"\n    token = "two"\n  action first()\n    userId = "ada"\n    token = "one"\n  action leave()\n    userId = ""\n')
    .replace('  action close()\n    cover = false\n','  action close()\n    cover = !cover\n')
    .replace('      button "Next"',['Back','Again','Other','First'].map(name=>`      button "${name}" press=${name.toLowerCase()} testId="${name.toLowerCase()}"\n`).join('')+'      button "Next"'),
};
let keptUrl;
/** Like `visit`, for the page that keeps pictures. A private window of WebKit empties the store when
 * its page goes, so there the visits need a profile. */
async function keeping(reply,body){
  keptUrl??=variant('kept',kept).url;
  if(process.env.EXACT_WINDOW_BROWSER!=='webkit')return visit(reply,body,keptUrl);
  const {webkit}=await import('playwright-core');
  const profile=await webkit.launchPersistentContext(mkdtempSync(join(root,'profile-')));
  try{await visit(reply,body,keptUrl,profile);}finally{await profile.close();}
}
const keptPictures=page=>page.evaluate(async()=>{
  let count=0;
  for(const name of await caches.keys())count+=(await (await caches.open(name)).keys()).length;
  return count;
});
const keptCount=async(page,count)=>{
  for(let at=0;at<100&&await keptPictures(page)!==count;at++)await Bun.sleep(50);
  expect(await keptPictures(page)).toBe(count);
};
const press=(page,id)=>page.getByTestId(id).click();
const settled=async(page,top)=>{
  for(let i=0;i<12;i++)await reads(page,`size-${i}`,`${top+i}: 16`);
};

test('a page that keeps pictures asks once for each of 500, across rows, visits and tokens',async()=>{
  await keeping(()=>picture,async(page,asked)=>{
    await settled(page,0);
    for(let top=4;top<=488;top+=4){
      await press(page,'next');
      await settled(page,top);
      expect(await live(page)).toBeLessThanOrEqual(13);
    }
    for(let top=484;top>=0;top-=4){
      await press(page,'back');
      await settled(page,top);
      expect(await live(page)).toBeLessThanOrEqual(13);
    }
    // 500 rows and the large picture.
    expect(asked.length).toBe(501);
    expect(new Set(asked.map(([id])=>id)).size).toBe(501);
    await keptCount(page,501);
    await press(page,'renew');
    await settled(page,0);
    expect(asked.length).toBe(501);
    await page.reload();
    await settled(page,0);
    await shown(page,'large');
    expect(asked.length).toBe(501);
    // A resource that opens again is no `refresh`.
    await press(page,'close');
    await page.waitForFunction(()=>!document.querySelector('[data-testid="large"]'));
    await press(page,'close');
    await shown(page,'large');
    expect(asked.length).toBe(501);
    await press(page,'again');
    for(let at=0;at<100&&asked.length<502;at++)await Bun.sleep(50);
    expect(asked.at(-1)).toEqual([1000,'Bearer two']);
    await keptCount(page,501);
  });
},240000);

test('kept pictures belong to their account, and signing out removes them',async()=>{
  await keeping(()=>picture,async(page,asked)=>{
    await settled(page,0);
    await keptCount(page,13);
    await press(page,'other');
    await keptCount(page,26);
    expect(asked.length).toBe(26);
    await press(page,'first');
    await settled(page,0);
    await press(page,'next');
    await settled(page,4);
    expect(asked.length).toBe(30);
    await keptCount(page,30);
    await press(page,'leave');
    await keptCount(page,0);
    // What another visit left goes when a page starts signed out.
    await page.evaluate(async()=>{await (await caches.open('exact:pictures:v1:dev.exact.pictures')).put('/left',new Response('x'));});
    await page.reload();
    await keptCount(page,0);
    await press(page,'first');
    await settled(page,0);
    expect(asked.length).toBe(43);
  });
},120000);

test('a row that comes back before its picture is saved needs no request',()=>keeping(()=>picture,async(page,asked)=>{
  await settled(page,0);
  await keptCount(page,13);
  await page.evaluate(()=>{
    const {put}=Cache.prototype,open=new Promise(done=>globalThis.release=done);
    Cache.prototype.put=async function(...args){await open;return put.apply(this,args);};
  });
  let before=0;
  for(const top of [4,8,12,16,20,24,20,16,12]){
    await press(page,top>before?'next':'back');
    before=top;
    await settled(page,top);
  }
  // 36 rows and the large picture.
  expect(asked.length).toBe(37);
  await page.evaluate(()=>release());
  await keptCount(page,37);
}),60000);

test('a page keeps no late reply, no failure and nothing that its server forbids to keep',async()=>{
  const forbids={
    0:{'Cache-Control':'no-store'},1:{'Cache-Control':'private, no-cache'},2:{'Cache-Control':'max-age=0'},
    3:{Vary:'Authorization','Access-Control-Expose-Headers':'Vary'},
    4:{'Cache-Control':'private, max-age=60',Vary:'Origin','Access-Control-Expose-Headers':'Vary'},
  };
  await keeping(id=>({
    status:id===5?203:200,headers:{...picture.headers,...forbids[id]},body:id===6?'no':png,
  }),async page=>{
    await shown(page,'picture-11');
    await shown(page,'large');
    await reads(page,'size-6','6: 0');
    // 4, 7 to 11 and the large one.
    await keptCount(page,7);
    await page.evaluate(()=>{globalThis.holding=true;});
    await press(page,'next');
    await page.waitForFunction(()=>held.length===4);
    await press(page,'leave');
    await keptCount(page,0);
    await page.evaluate(()=>{for(const done of held)done();});
    await page.waitForFunction(()=>live.size===0);
    await page.evaluate(()=>navigator.locks.request('exact:pictures:v1:dev.exact.pictures',()=>{}));
    expect(await keptPictures(page)).toBe(0);
  });
},60000);

test('a row that leaves while its picture decodes cannot save it',()=>keeping(()=>picture,async(page,asked)=>{
  await settled(page,0);
  await keptCount(page,13);
  await page.evaluate(()=>{globalThis.holding=true;});
  await press(page,'next');
  await page.waitForFunction(()=>held.length===4);
  await page.evaluate(()=>{globalThis.holding=false;});
  await press(page,'back');
  await page.evaluate(()=>{for(const done of held)done();});
  await settled(page,0);
  await page.waitForFunction(()=>live.size===13);
  await press(page,'next');
  await settled(page,4);
  expect(asked.length).toBe(21);
}),60000);

const storeScript=readFileSync(join(import.meta.dir,'../src/kept-pictures.js'),'utf8').replace('/*account*/','0');

test('a full store loses its oldest pictures, by number and by size',async()=>{
  const limited=(count,bytes)=>storeScript.replace('=4096','='+count).replace('=134217728','='+bytes);
  await keeping(()=>picture,async page=>{
    const fill=(script,name,writers=1)=>page.evaluate(async([script,name,writers])=>{
      const writer=new Function('PICTURE_STORE',script+';return async(...args)=>{savePicture(...args);await pictureSaving;};');
      const saves=Array.from({length:writers},()=>writer(name));
      const store=await caches.open(name),most=[0,0];
      let keys;
      for(let i=0;i<100;i+=writers){
        await Promise.all(saves.map((save,j)=>save(store,location.origin+'/?'+(i+j),new Blob(['0123456789']))));
        keys=await store.keys();
        most[0]=Math.max(most[0],keys.length);
        most[1]=Math.max(most[1],keys.reduce((sum,key)=>sum+Number(key.headers.get('exact-size')),0));
      }
      return {most,left:keys.map(key=>Number(new URL(key.url).search.slice(1)))};
    },[script,name,writers]);
    const newest=left=>expect(left).toEqual(left.map((_,i)=>100-left.length+i));
    const count=await fill(limited(32,1e6),'count');
    expect(count.most).toEqual([32,320]);
    expect(count.left.length).toBeGreaterThanOrEqual(30);
    newest(count.left);
    const bytes=await fill(limited(4096,200),'bytes');
    expect(bytes.most).toEqual([20,200]);
    expect(bytes.left.length).toBeGreaterThanOrEqual(18);
    newest(bytes.left);
    const shared=await fill(limited(4096,128),'shared',2);
    expect(shared.most).toEqual([12,120]);
  });
},60000);

test('a cancelled request cannot read, discard or replace a saved picture',async()=>{
  const run=new Function('caches','fetch','location','PICTURE_STORE',storeScript+`
    return (signal,fresh)=>{
      pictureAccount='one';
      const request={url:'https://photos.example/a',kept:'thumb'};
      askStore({request,fresh});
      return request.ask({signal});
    };
  `);
  const calls=[];
  for(const fresh of [false,true]){
    const controller=new AbortController();
    const store={
      match(){controller.abort();return new Response('photo');},
      delete(){calls.push('discard');},
    };
    const caches={open(){if(fresh)controller.abort();return store;}};
    const ask=run(caches,()=>calls.push('fetch'),{origin:'https://app.example'},'test');
    await ask(controller.signal,fresh).then(()=>calls.push('hit'),error=>calls.push(error.name));
  }
  expect(calls).toEqual(['AbortError','AbortError']);
});

test('cache directives match by name and a zero age can be quoted',()=>{
  const allows=new Function(storeScript+';return permitsKeeping;')();
  const permitted=value=>allows(new Response(null,{headers:{'Cache-Control':value}}));
  for(const value of ['no-cache="Set-Cookie"','max-age="0"','Max-Age = 00','No-Store'])expect(permitted(value)).toBe(false);
  for(const value of ['no-cache-foo','no-storehouse, max-age=60'])expect(permitted(value)).toBe(true);
});

test('a routed picture with token context needs no refresh action',async()=>{
  const routed=variant('context',{
    'app.json':kept['app.json'],
    'app.contract':text=>`routes nav
  tab home "/"
  tab other "/other"

`+text.split('component App')[0]+`component App
  state userId = "one"
  state token = "demo"
  resource large = thumb(1000) with token
  action renew()
    token = "two"
  view
    column
      button "Renew" press=renew testId="renew"
      image large.src alt="Large" testId="large"
`,
  });
  await visit(()=>picture,async(page,asked)=>{
    await shown(page,'large');
    await keptCount(page,1);
    expect(asked).toEqual([[1000,'Bearer demo']]);
  },routed.url);
},60000);

test('a refresh survives the blur of a field on the route being left',async()=>{
  const routed=variant('refresh-blur',{
    'app.json':kept['app.json'],
    'app.contract':text=>`routes nav
  tab home "/"
  tab other "/other"

`+text.split('component App')[0]+`component App
  state userId = "one"
  state message = "editing"
  resource large = thumb(1000, "demo")
  action leave()
    message = "blurred"
  action next()
    refresh large
    nav = select(nav, "other")
  view
    column
      input value=message blur=leave aria-label="Field" testId="field"
      button "Other" press=next retainFocus=true testId="next"
      text message testId="message"
      image large.src alt="Large" testId="large"
`,
  });
  await visit(()=>picture,async(page,asked)=>{
    await shown(page,'large');
    await keptCount(page,1);
    await page.getByTestId('field').focus();
    await press(page,'next');
    await reads(page,'message','blurred');
    await page.waitForFunction(()=>made===2&&live.size===1);
    expect(asked.length).toBe(2);
  },routed.url);
},60000);

test('a refresh discards a picture even while the store is saving it',async()=>{
  let keep=true;
  await keeping(()=>keep?picture:{body:png,headers:{...picture.headers,'Cache-Control':'no-store'}},async page=>{
    await keptCount(page,13);
    await page.evaluate(()=>{
      const {put}=Cache.prototype,open=new Promise(done=>globalThis.release=done);
      Cache.prototype.put=async function(...args){
        globalThis.saving=true;
        await open;
        return put.apply(this,args);
      };
    });
    await press(page,'again');
    await page.waitForFunction(()=>globalThis.saving);
    keep=false;
    await press(page,'again');
    // The refresh either queued behind the write or has already shown the new picture.
    await page.waitForFunction(async()=>made===15||(await navigator.locks.query()).pending.length>0);
    await page.evaluate(()=>release());
    await page.waitForFunction(()=>made===15&&live.size===13);
    await page.evaluate(()=>navigator.locks.request('exact:pictures:v1:dev.exact.pictures',()=>{}));
    expect(await keptPictures(page)).toBe(12);
  });
},60000);

test('a refused view still refreshes the picture named by the write',async()=>{
  const app=variant('refresh-recovery',{
    'app.json':kept['app.json'],
    'app.contract':text=>text.split('component App')[0]+`source save() -> number
  url "http://photos.example/api/900/save"
  method "POST"

component App
  state userId = "one"
  resource large = thumb(1000, "demo")
  mutation answer as shape number refreshes large
  action submit()
    send answer = save()
  view
    column
      button "Save" press=submit testId="save"
      text "Result" width=(100 / (1 - (answer ?? 0)))
      text (failed(answer) ? "failed" : "ok") testId="status"
      image large.src alt="Large" testId="large"
`,
  });
  await visit(id=>id===900?{body:'1',headers:cors}:picture,async(page,asked)=>{
    await keptCount(page,1);
    await press(page,'save');
    await reads(page,'status','failed');
    await page.waitForFunction(()=>made===2&&live.size===1);
    expect(asked.map(([id])=>id)).toEqual([1000,900,1000]);
  },app.url);
},60000);
