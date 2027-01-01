{
// An observer runs before the page paints, so no frame shows an animation at another time.
const known=new WeakMap();
const now=()=>globalThis.exactClock?.now()??document.timeline.currentTime??performance.now();
function place(node){
  const start=node.getAttribute('data-exact-start');
  if(start===null){
    // Keep finished animations without a fill so the next start can replay them.
    const all=known.get(node);
    if(all)for(const animation of all.keys())all.set(animation,null);
    return;
  }
  if(document.prerendering)return;
  const at=root._exactClockOrigin+Number(start);
  if(!Number.isFinite(at))return;
  // The browser no longer lists an animation that ended without a fill. A later start plays it.
  const all=known.get(node)??new Map();
  for(const animation of node.getAnimations()){
    if(animation instanceof CSSAnimation&&animation.timeline===document.timeline&&!all.has(animation))all.set(animation,null);
  }
  for(const [animation,previous] of all){
    if(animation.playState==='idle'){all.delete(animation);continue;}
    // Setting startTime would resume a paused animation. Seek only on a new start.
    if(animation.playState==='paused'){
      if(previous!==at)animation.currentTime=now()-at;
    }else if(animation.startTime!==at)animation.startTime=at;
    all.set(animation,at);
  }
  known.set(node,all);
}
function find(records){
  for(const {type,target,addedNodes} of records){
    if(type==='attributes')place(target);
    for(const added of addedNodes)if(added.nodeType===1){
      place(added);
      added.querySelectorAll('[data-exact-start]').forEach(place);
    }
  }
}
/*added*/
function begin(){
  // A page with only literal starts can be the first reader of the session clock.
  root._exactClockOrigin??=now();
  root.querySelectorAll('[data-exact-start]').forEach(place);
}
if(document.prerendering)document.addEventListener('prerenderingchange',begin,{once:true});
else begin();
}
