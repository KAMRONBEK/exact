{
// The browser scrolls a row to its actions and rests it open or closed. This script closes an open row for
// a tap, a choice, a focus elsewhere or the drag of another row, and tells a row where it came to rest.
const open=new Map(),boxes=new MutationObserver(moved),end=new AbortController();
const on=(type,run,at=root)=>at.addEventListener(type,run,{capture:true,passive:true,signal:end.signal});
const swipe=node=>node?.closest?.('[data-exact-swipe]');
const key=node=>node._k??node.dataset.k;
/*leading{*/// How far the row is from its rest, where its content starts at its own start edge.
function away(node){
  const content=node.children[node.dataset.exactSwipe].getBoundingClientRect(),start=node.getBoundingClientRect().left+node.clientLeft;
  return getComputedStyle(node).direction==='rtl'?content.right-start-node.clientWidth:content.left-start;
}
const reset=(node,behavior)=>node.scrollTo({left:node.scrollLeft+away(node),behavior});
// The browser scrolls a new row with leading actions to its content. A page of many rows gets this scroll
// from each, so it reads no layout for them. Input in a row ends the wait, because the scroll can come
// before this script.
const placed=new WeakSet();
const places=node=>node.dataset.exactSwipe!=='0'&&!placed.has(node);
for(const type of ['pointerdown','wheel','keydown','focusin'])on(type,({target})=>{
  const node=swipe(target);
  if(node)placed.add(node);
});
/*}else{*/const away=node=>node.scrollLeft;
const reset=(node,behavior)=>node.scrollTo({left:0,behavior});
/*}leading*/const shown=node=>Math.abs(away(node))>=1;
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
  row.closing=Math.abs(away(node));
  const still=matchMedia('(prefers-reduced-motion:reduce)').matches;
  reset(node,still?'instant':'smooth');
}
function dismiss(except){
  for(const node of open.keys())if(node!==except)close(node);
}
// A row that leaves is closed. So is one that moves, which puts it back at its content, and the
// element of a windowed row that now shows another one.
function moved(){
  for(const [node,was] of [...open]){
    const other=key(node)!==was.key;
    if(other)reset(node,'instant');
    if(other||!root.contains(node))rest(node,false,was.hears);
    else if(!shown(node))rest(node,false);
  }
}
on('scroll',({target})=>{
  if(target!==swipe(target)/*leading{*/||places(target)/*}else{*//*}leading*/)return;
  const row=open.get(target);
  // A smooth close only moves toward the content. A reversal takes the row back before scrollend.
  if(row?.closing!=null){
    const left=Math.abs(away(target));
    // An instant close can reach the content without a scrollend.
    if(left<1)return rest(target,false);
    if(left<=row.closing){row.closing=left;return}
    row.closing=undefined;
  }
  dismiss(target);
});
on('scrollend',({target})=>{
  if(target!==swipe(target))return;
  /*leading{*/if(places(target)){placed.add(target);return}/*}else{*//*}leading*/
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
// The browser can leave the content out of place when the focus comes to it from an action.
on('focusout',({target,relatedTarget:to})=>{
  const node=swipe(target);
  if(open.has(node)&&(!node.contains(to)||node.children[node.dataset.exactSwipe].contains(to)))close(node);
});
/*added*/
}
