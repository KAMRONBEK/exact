import {test,expect} from 'bun:test';

// A field that loses focus during a visit changes the window mode or its axes.
export function blurModeTests(page,once){
 function modeOnBlur(refuse){
  const state=()=>[document.body.dataset.exactMode,getComputedStyle(get('reader')).rowGap];
  const push=history.pushState;
  let atPush;
  history.pushState=function(...args){
   atPush=state();
   if(refuse)throw new DOMException('refused','SecurityError');
   return push.apply(this,args);
  };
  get('modal-blur').focus();
  click('push');
  const result=[location.pathname,atPush,state()];
  // A later turn reads the live counter even if rollback repaired the rendered text.
  if(refuse)click('list');
  return [...result,get('blurred').textContent,pageErrors];
 }
 for(const name of ['blur-mode','blur-mode-release']){
  test(name+' holds the window mode and slot edits until history accepts',async()=>{
   const run=(refuse,mutate)=>page(name,evaluate=>evaluate(`(${modeOnBlur})(${refuse})`),
    mutate,"!!navigation.currentEntry?.getState()?.router");
   const compact=['density=compact','4px'], roomy=['density=roomy','8px'];
   expect(await run(false)).toEqual(['/other',compact,roomy,'1',[]]);
   expect(await run(true)).toEqual(['/',compact,compact,'0',[]]);
   const early=await run(true,s=>once(s,'if(!routeBlur.field)publishMode(mode);','publishMode(mode);'));
   expect(early).toEqual(['/',roomy,roomy,'0',[]]);
   const saved=await run(true,s=>once(s,'if(routeBlur.field)joinMode(mode);else ',''));
   expect(saved).toEqual(['/',compact,compact,'1',[]]);
  });
 }

 function modeAxes(refuse){
  const read=()=>[document.body.dataset.exactMode,get('pin').dataset.exactMode];
  const revision=()=>document.body.sessionHost?.frame().at.applied??0;
  const initial=revision(),push=history.pushState;
  let atPush;
  history.pushState=function(...args){
   atPush=read();
   if(refuse)throw new DOMException('refused','SecurityError');
   return push.apply(this,args);
  };
  get('modal-blur').focus();
  click('push');
  const after=read(),applied=revision();
  click(refuse?'list':'other');
  return [atPush,after,applied-initial,revision()-applied,pageErrors];
 }
 for(const name of ['blur-mode-axes','blur-mode-axes-release']){
  test(name+' joins independent axis assignments and records the final view once',async()=>{
   const run=(refuse,mutate)=>page(name,evaluate=>evaluate(`(${modeAxes})(${refuse})`),
    mutate,"!!navigation.currentEntry?.getState()?.router");
   const before=['tone=soft density=compact','tone=soft density=roomy'];
   const final=['tone=strong density=roomy','tone=strong density=compact'];
   expect(await run(false)).toEqual([before,final,name.endsWith('-release')?0:1,0,[]]);
   expect(await run(true)).toEqual([before,before,0,0,[]]);
   const lost=await run(false,s=>once(s,'Object.assign(p.word??=[],mode.word)','p.word=mode.word'));
   expect(lost[1]).toEqual(['tone=soft density=roomy','tone=soft density=compact']);
   if(name==='blur-mode-axes'){
    const stale=await run(false,s=>once(s,'mode.present??=present','mode.present=present'));
    expect(stale[3]).toBe(1);
   }
  });
 }

 async function modeBack(once){
  click('push');
  const writes=[];
  const read=()=>[location.pathname,get('route').textContent,navigation.currentEntry.getState().router.stack.at(-1)[2],
   document.body.dataset.exactMode,get('pin').dataset.exactMode,get('blurred').textContent];
  const before=read();
  const replace=history.replaceState;
  history.replaceState=function(...args){
   writes.push(args[2]);
   if(!once||writes.length===1)throw new DOMException('refused','SecurityError');
   return replace.apply(this,args);
  };
  get('modal-blur').focus();
  await navigation.back().finished.catch(e=>{if(e.name!=='AbortError')throw e});
  const arrived=read();
  await navigation.forward().finished;
  return [before,arrived,read(),writes,pageErrors];
 }
 for(const name of ['blur-mode-axes','blur-mode-axes-release']){
  test(name+' restores pinned rows without writing history again on refused Back',async()=>{
   const run=(single,mutate)=>page(name,e=>e(`(${modeBack})(${single})`),
    mutate,"!!navigation.currentEntry?.getState()?.router");
   const view=path=>[path,path,path,'tone=strong density=compact','tone=strong density=roomy','0'];
   const detail=view('/detail'), home=view('/');
   for(const single of [false,true]){
    expect(await run(single)).toEqual([detail,home,detail,['/other'],[]]);
   }
   const repeated=await run(true,s=>once(s,'putBack(saved);','putBack(saved);if(mode.dirty){prepared=view();commitView();}'));
   expect(repeated).toEqual([detail,detail,detail,['/other','/detail'],[]]);
  });
 }
}
