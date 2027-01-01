{
// The browser scrolls a row to its actions and rests it open or closed. This script closes an open row for
// a tap, a choice, a focus elsewhere or the drag of another row, and tells a row where it came to rest.
const open=new Map(),boxes=new MutationObserver(moved),end=new AbortController();
const on=(type,run,at=root)=>at.addEventListener(type,run,{capture:true,passive:true,signal:end.signal});
const swipe=node=>node?.closest?.('[data-exact-swipe]');
const key=node=>node._k??node.dataset.k;
const shown=node=>Math.abs(node.scrollLeft)>=1;
// `hears` is the row's action. An open row keeps the one that it opened with, for when it has left.
function rest(node,now,hears=node._swiped?.()){
  if(now===open.has(node))return;
  if(now){
    open.set(node,{key:key(node),hears});
    boxes.observe(root,{childList:true,subtree:true,attributeFilter:['data-k']});
  }else{
    open.delete(node);
    if(!open.size)boxes.disconnect();
  }
  const [oldState,newState]=now?['closed','open']:['open','closed'];
  hears?.({target:node,oldState,newState,stopPropagation(){}});
}
function close(node){
  const row=open.get(node);
  if(row.closing!=null)return;
  if(!shown(node))return rest(node,false);
  row.closing=Math.abs(node.scrollLeft);
  const still=matchMedia('(prefers-reduced-motion:reduce)').matches;
  node.scrollTo({left:0,behavior:still?'instant':'smooth'});
}
function dismiss(except){
  for(const node of open.keys())if(node!==except)close(node);
}
// A row that leaves is closed. So is one that moves, which puts it back at its start, and the
// element of a windowed row that now shows another one.
function moved(){
  for(const [node,was] of [...open]){
    const other=key(node)!==was.key;
    if(other)node.scrollTo({left:0,behavior:'instant'});
    if(other||!root.contains(node))rest(node,false,was.hears);
    else if(!shown(node))rest(node,false);
  }
}
on('scroll',({target})=>{
  if(target!==swipe(target))return;
  const row=open.get(target);
  // A smooth close only moves toward zero. A reversal takes the row back before scrollend.
  if(row?.closing!=null){
    const left=Math.abs(target.scrollLeft);
    // An instant close can reach zero without a scrollend.
    if(!left)return rest(target,false);
    if(left<=row.closing){row.closing=left;return}
    row.closing=undefined;
  }
  dismiss(target);
});
on('scrollend',({target})=>{
  if(target!==swipe(target))return;
  const row=open.get(target);
  if(row)row.closing=undefined;
  rest(target,shown(target));
});
// A tap can land outside the app. Scrolling the page cancels the pointer.
let down,tap;
on('pointerdown',e=>{down=open.size&&e.isPrimary&&e.button===0?e:null},root.ownerDocument);
on('pointercancel',()=>{down=null},root.ownerDocument);
on('pointerup',e=>{
  tap=down?.pointerId===e.pointerId&&Math.hypot(e.clientX-down.clientX,e.clientY-down.clientY)<10;
  down=null;
  // A tap elsewhere can hit a disabled control, which sends no click.
  if(tap)dismiss(swipe(e.composedPath()[0]));
},root.ownerDocument);
// On touch the browser picks the button after pointerup. Leave it in place until then.
on('click',e=>{if(!e.detail||tap)dismiss();tap=false},root.ownerDocument);
on('focusout',e=>{
  const node=swipe(e.target);
  if(open.has(node)&&!node.contains(e.relatedTarget))close(node);
});
/*added*/
}
