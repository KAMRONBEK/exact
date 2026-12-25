import {test, expect} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';

const root=resolve(import.meta.dir,'../..');
test('root percentages match the kernel and native document scrolling',async()=>{
  const dir=mkdtempSync(resolve(tmpdir(),'exact-root-height-'));
  let browser,server,html,files={};
  let comparisons=0;
  try {
    const path=resolve(dir,'cases.json');
    const activePath=resolve(dir,'active.json');
    const fixedPath=resolve(dir,'fixed.json');
    const containers=resolve(dir,'containers.json');
    const child=Bun.spawn(['cargo','test','-q','-p','exact-static-web','--test','root_height'],{cwd:root,env:{...process.env,EXACT_ROOT_HEIGHT_CASES:path,EXACT_ROOT_HEIGHT_ACTIVE:activePath,EXACT_FIXED_CASE:fixedPath,EXACT_FIXED_CONTAINERS:containers},stdout:'pipe',stderr:'pipe'});
    const [stdout,stderr]=await Promise.all([new Response(child.stdout).text(),new Response(child.stderr).text()]);
    expect(await child.exited,stdout+stderr).toBe(0);
    const data=JSON.parse(readFileSync(path,'utf8'));
    expect(data.length).toBe(26);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:request=>{
      const path=new URL(request.url).pathname.slice(1);
      return new Response(path?files[path]||'':html,{headers:{'content-type':path.endsWith('.js')?'text/javascript':'text/html'}});
    }});
    // Native hosts use overlay scrollbars; retain scrolling without a layout gutter.
    browser=await cdpBrowser({args:['--hide-scrollbars']});
    const {sessionId}=await browser.page();
    const send=(method,params={})=>browser.cdp.send(method,params,sessionId);
    const evaluate=async expression=>{
      const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
      if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));
      return r.result.value;
    };
    await send('Page.enable');
    const settle=()=>evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
    const metrics=(width,height)=>send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    async function load(content){
      html=content;
      const url=server.url.href+'?'+Math.random();
      await send('Page.navigate',{url});
      for(let i=0;i<100;i++){
        if(await evaluate(`location.href===${JSON.stringify(url)}&&document.readyState==='complete'&&!!document.querySelector('[data-testid=root]')`))break;
        await new Promise(r=>setTimeout(r,10));
      }
      await settle();
    }
    function assertBoxes(actual,expected,label){
      for(const [id,frame] of Object.entries(expected)){
        expect(actual[id]?.length,label+' '+id).toBe(4);
        frame.forEach((n,i)=>expect(Math.abs(actual[id][i]-n),`${label} ${id}[${i}]: ${actual[id]} != ${frame}`).toBeLessThan(.1));
        comparisons++;
      }
    }
    async function readBoxes(embedded=false){
      return evaluate(`Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e=>{const r=e.getBoundingClientRect(),m=${embedded?"document.getElementById('mount').getBoundingClientRect()":"{x:0,y:0}"};return[e.dataset.testid,[r.x-m.x,r.y-m.y,r.width,r.height]]}))`);
    }
    for(const c of data){
      await send('Emulation.setSafeAreaInsetsOverride',{insets:{bottom:c.name==='safe-area'?24:0,top:0,left:0,right:0}});
      for(const f of c.frames){
        await metrics(f.width,f.height);
        await load(c.html);
        expect(await evaluate('document.scripts.length'),c.name+' ships zero script').toBe(0);
        assertBoxes(await readBoxes(),f.boxes,`${c.name} tall=${c.tall} ${f.width}x${f.height}`);
        if(c.tall&&c.name==='height'){
          expect(await evaluate('document.scrollingElement===document.documentElement')).toBe(true);
          await evaluate('window.scrollTo(0,100)'); await settle();
          expect(await evaluate('window.scrollY')).toBe(100);
          expect(await evaluate('document.querySelector("[data-testid=root]").scrollTop')).toBe(0);
        }
        if(c.tall&&c.name==='scroller'){
          await evaluate('document.querySelector("[data-testid=root]").scrollTop=100');await settle();
          expect(await evaluate('window.scrollY')).toBe(0);
          expect(await evaluate('document.querySelector("[data-testid=root]").scrollTop')).toBe(100);
        }
        await metrics(f.width+80,f.height+120);
        await load(`<!doctype html><style>body{margin:0}#mount{width:${f.width}px;height:${f.height}px;margin-top:17px}</style><div id="mount">${c.fragment}</div>`);
        assertBoxes(await readBoxes(true),f.boxes,`embedded ${c.name}`);
        expect(await evaluate('getComputedStyle(document.documentElement).height')).not.toBe(f.height+'px');
      }
    }
    const fixed=JSON.parse(readFileSync(fixedPath,'utf8'));
    await metrics(800,600);
    await load(fixed.html);
    const {badge,inside,...pinned}=fixed.boxes;
    // Engine layout precedes transforms. Compare the badge in the card's coordinates.
    function checkBadge({card,badge:[x,y,w,h]}){
      assertBoxes({badge:[x-card[0],y-card[1],w,h]},{badge},'translated badge');
    }
    function checkFixed(boxes,scroll){
      assertBoxes(boxes,pinned,'viewport');
      assertBoxes(boxes,{card:[17,23-scroll,200,120]},'translated card');
      const [x,y,w,h]=inside;
      assertBoxes(boxes,{inside:[x,y-scroll,w,h]},'transition at rest');
      checkBadge(boxes);
    }
    expect(await evaluate('document.scripts.length')).toBe(0);
    expect(await evaluate('document.documentElement.scrollHeight')).toBe(3000);
    checkFixed(await readBoxes(),0);
    await evaluate('window.scrollTo(0,1200)');
    await settle();
    expect(await evaluate('window.scrollY')).toBe(1200);
    const scrolled=await readBoxes();
    checkFixed(scrolled,1200);
    console.info('FIXED_SCROLL',JSON.stringify(scrolled));
    await evaluate('document.querySelector("[data-testid=add]").style.position="absolute"');
    const absolute=await readBoxes();
    expect(()=>checkFixed(absolute,1200),'absolute seed').toThrow();
    await evaluate(`document.querySelector('[data-testid=card]').style.translate='none'`);
    const viewport=await readBoxes();
    expect(viewport.badge).toEqual([755,573,40,20]);
    expect(()=>checkBadge(viewport),'viewport-only seed').toThrow();
    await evaluate(`document.querySelector('[data-testid=panel]').style.willChange='auto'`);
    expect((await readBoxes()).inside).toEqual([10,10,780,580]);
    for(const {html,boxes} of JSON.parse(readFileSync(containers,'utf8'))){
      await load(html);
      await evaluate(`document.querySelector('dialog[data-testid=surface]')?.showModal();
        document.querySelector('[popover]')?.showPopover();void 0`);
      const measured=await readBoxes();
      // The browser centres top-layer surfaces. The engine reports their local frames.
      if(measured.surface){
        measured.badge[0]-=measured.surface[0];
        measured.badge[1]-=measured.surface[1];
      }
      assertBoxes(measured,boxes,'fixed containing block');
      expect(await evaluate(`[...document.querySelectorAll('[data-testid=unrelated],[data-testid=other]')]
        .every(e=>getComputedStyle(e).willChange==='auto')`)).toBe(true);
    }
    const baseline=data.find(c=>c.name==='height'&&!c.tall);
    const embed=fragment=>`<!doctype html><style>body{margin:0}#mount{width:320px;height:480px}</style><div id="mount">${fragment}</div>`;
    await metrics(800,600);await load(embed(baseline.fragment));
    assertBoxes(await readBoxes(true),baseline.frames[0].boxes,'host size independent of viewport');
    expect(baseline.fragment.split('height:100%;').length).toBe(2);
    await load(embed(baseline.fragment.replace('height:100%;','height:100dvh;')));
    const wrongMount=await readBoxes(true);
    expect(()=>assertBoxes(wrongMount,baseline.frames[0].boxes,'viewport-sized embedded seed')).toThrow();
    console.info('root height seed refused: embedded root reads viewport instead of mount');
    await metrics(800,600);await load(baseline.html);
    // A browser without dynamic units takes the definite CSS 2 root chain.
    await load(baseline.html.replace('height:100dvh',''));
    assertBoxes(await readBoxes(),baseline.frames[1].boxes,'fallback');
    await load(baseline.html);
    await send('Emulation.setPageScaleFactor',{pageScaleFactor:2});await settle();
    expect(await evaluate('visualViewport.height')).toBeLessThan(600);
    assertBoxes(await readBoxes(),baseline.frames[1].boxes,'visual viewport only');
    await send('Emulation.setPageScaleFactor',{pageScaleFactor:1});
    await metrics(800,360);await settle();
    expect(await evaluate('document.querySelector("[data-testid=root]").getBoundingClientRect().height')).toBe(360);
    for(const [name,from,to]of [
      ['missing root chain','html{height:100%;height:100dvh}body{height:100%}',''],
      ['indefinite body','body{height:100%}','body{min-height:100%}'],
      ['wrong dynamic height','height:100dvh','height:50dvh'],
    ]){
      expect(baseline.html.split(from).length,name+' anchor').toBe(2);
      await metrics(800,600);await load(baseline.html.replace(from,to));
      const actual=await readBoxes();
      expect(()=>assertBoxes(actual,baseline.frames[1].boxes,name),name+' refused').toThrow();
      console.info('root height seed refused: '+name);
    }
    // Work law: N retained elements and V resizes cause zero Exact callbacks or DOM writes.
    for(const n of [8,64]){
      await metrics(800,600);await load(baseline.html);
      await evaluate(`{const root=document.querySelector('[data-testid=root]');for(let i=1;i<${n};i++)root.append(root.firstElementChild.cloneNode(true));window.effects=0;window.observer=new MutationObserver(rs=>effects+=rs.length);observer.observe(root,{attributes:true,subtree:true,childList:true});true}`);
      const measure=async()=>{
        const start=performance.now();
        for(const h of [480,900,600]){await metrics(800,h);await settle();}
        return {effects:await evaluate('effects'),ms:performance.now()-start};
      };
      const assertCost=reading=>expect(reading.effects).toBe(0);
      const reading=await measure();assertCost(reading);
      await evaluate("window.addEventListener('resize',()=>{effects++;document.querySelector('[data-testid=root]').style.height=innerHeight+'px'})");
      const excess=await measure();
      expect(()=>assertCost(excess),'excess-work seed refused').toThrow();
      console.info(`ROOT_COST N=${n} V=3 Exact effects=${reading.effects} wall_ms=${reading.ms.toFixed(1)}`);
    }
    const active=JSON.parse(readFileSync(activePath,'utf8'));
    files=active.files;
    await metrics(800,600);await load(files['index.html']);
    for(let i=0;i<100;i++){
      if(await evaluate("!!document.querySelector('[data-testid=toggle]')?.onclick"))break;
      await new Promise(r=>setTimeout(r,10));
    }
    await evaluate("window.keptRoot=document.querySelector('[data-testid=root]')");
    assertBoxes(await readBoxes(),active.states[0],'inactive percentage arm');
    await evaluate("document.querySelector('[data-testid=toggle]').click()");await settle();
    const edited=await readBoxes();
    assertBoxes(edited,active.states[1],'percentage arm after a kept turn');
    expect(await evaluate("keptRoot===document.querySelector('[data-testid=root]')")).toBe(true);
    files=active.fresh;await load(files['index.html']);
    assertBoxes(await readBoxes(),active.states[1],'rebuilt active percentage');
    expect(await readBoxes()).toEqual(edited);
    console.info(`ROOT_PARITY cases=${data.length} viewports=3 mounts=2 box_comparisons=${comparisons}; keyboard UI unavailable, visual-only and layout resizing exercised`);
  }finally{await browser?.close();server?.stop(true);rmSync(dir,{recursive:true,force:true});}
},120000);
