// `scrollIntoView("card", then=finished)`. The action runs once the scrollers around the target
// have come to rest. A person or a later command can stop a scroll without a word, so the page
// reads them on each frame until then.
let carriedReveal=null;
const openReveals=[];
const revealPlaces=aims=>aims.flatMap(([port])=>[port.scrollLeft,port.scrollTop]).join();
// The scrollers that still have to move. A row with an offset is placed at once and has no aim.
const revealAhead=aims=>aims.filter(([port,x,y])=>x!=null&&(Math.abs(x-port.scrollLeft)>=1||Math.abs(y-port.scrollTop)>=1)).map(([port])=>port);
// Runs just before a reveal moves anything, which takes the scrollers over from the ones before.
// `look` tells where each scroller goes, or null once the target is not shown.
function beginReveal(look){
  const aims=look(),moves=aims?revealAhead(aims):[],takes=(aims??[]).filter(([,x])=>x==null).map(([port])=>port).concat(moves);
  for(const open of openReveals)if(!open.outcome&&open.moves.some(port=>takes.includes(port)))open.outcome='superseded';
  carriedReveal={look,moves,places:aims&&revealPlaces(aims),rest:0};
}
// Joins the reveal just before it.
function revealThen(after/*own{*/,owned/*}else{*//*}own*/){
  const call=browserCommands.at(-1),reveal=call[0];
  call[0]=(args,key)=>{
    carriedReveal=null;
    reveal(args,key);
    const open=carriedReveal??{moves:[],look:()=>null},aims=open.look(),places=aims&&revealPlaces(aims);
    open.after=after;
    /*own{*/open.owned=owned;/*}else{*//*}own*/
    if(!aims)open.outcome='removed';
    else if(!revealAhead(aims).length&&!aims.glides)open.outcome=open.moves.length||places!==open.places?'arrived':'unchanged';
    open.places=places;
    if(!openReveals.length)requestAnimationFrame(watchReveals);
    openReveals.push(open);
  };
}
function watchReveals(){
  for(const open of openReveals){
    if(open.outcome)continue;
    const aims=open.look(),places=aims&&revealPlaces(aims);
    if(!aims)open.outcome='removed';
    else if(aims.glides||places!==open.places){open.places=places;open.rest=0;}
    // A smooth scroll can start a few frames late, and its last steps are less than a pixel.
    else if(++open.rest>=2&&!revealAhead(aims).length)open.outcome='arrived';
    else if(open.rest>=15)open.outcome='interrupted';
  }
  const done=openReveals.filter(open=>open.outcome);
  for(const open of done)openReveals.splice(openReveals.indexOf(open),1);
  if(openReveals.length)requestAnimationFrame(watchReveals);
  for(const {after,outcome/*own{*/,owned/*}else{*//*}own*/} of done)/*own{*/if(owned?.()??true)/*}else{*//*}own*/turn(after(outcome));
}
/*own{*/
// A commit drops the state of a component that has left. Asking for it would make it again.
function ownsState(slot,key){
  if(typeof keptVisits==='function'&&routeOwn[slot]!==undefined){
    const visit=parseInt(JSON.parse(key)[routeDepth[slot]-1][1]);
    return keptVisits().some(([id])=>id===visit);
  }
  const {size}=routeLocals,seen=routeSeen;
  routeSeen=typeof scopeNew==='function'?scopeNew():new Set();
  try{routeLocal(slot,key);}finally{routeSeen=seen;}
  if(routeLocals.size===size)return true;
  routeLocals.delete([...routeLocals.keys()].at(-1));
  return false;
}
/*}else{*//*}own*/
// A modal dialog makes the rest of the page inert without an attribute. The one on top has the focus.
// A dialog that is inert itself is leaving, and covers nothing any more.
function revealShown(node){
  const open='dialog:modal:not([inert])',top=document.activeElement?.closest(open),dialogs=top?[top]:[...r.querySelectorAll(open)];
  return node.isConnected&&node.checkVisibility()&&!node.closest('[inert],dialog:modal')?.matches('[inert]')&&(!dialogs.length||dialogs.some(dialog=>dialog.contains(node)));
}
// Where the browser puts each scroller around an element (CSSOM View, "scroll a target into view").
function revealAims(target,block,inline,offset){
  if(!revealShown(target))return null;
  const aims=[],box=target.getBoundingClientRect(),own=getComputedStyle(target);
  // A script can set a percentage on an ancestor after the page loads.
  const px=(value,size)=>/*percent{*/value.includes('%')?revealPercent(value,size):parseFloat(value)||0/*}else{*/(parseFloat(value)||0)*(value.endsWith('%')?size/100:1)/*}percent*/;
  const aligned=(now,size,low,high,align)=>{
    if(align==='start')return low;
    if(align==='end')return high-size;
    if(align==='center')return (low+high-size)/2;
    const before=low<now,after=high>now+size;
    return before===after?now:before===high-low<=size?low:high-size;
  };
  let {position}=own;
  const parent=node=>node.assignedSlot??node.parentElement??node.getRootNode().host;
  for(let port=parent(target);port&&position!=='fixed';port=parent(port)){
    const style=getComputedStyle(port),page=port===document.scrollingElement;
    if(position==='absolute'&&style.position==='static'&&!page)continue;
    position=style.position;
    if(!page&&(port===document.body||!/auto|scroll|hidden/.test(style.overflow)))continue;
    if(offset){aims.push([port,null,null]);continue;}
    const edge=page?{left:0,top:0}:port.getBoundingClientRect(),rtl=style.direction==='rtl';
    const {clientWidth:width,clientHeight:height,scrollLeft:x,scrollTop:y}=port;
    const left=x-edge.left-port.clientLeft*!page,top=y-edge.top-port.clientTop*!page;
    const across=aligned(x,width,left+box.left-px(own.scrollMarginLeft)-px(style.scrollPaddingLeft,width),
      left+box.right+px(own.scrollMarginRight)+px(style.scrollPaddingRight,width),rtl&&{start:'end',end:'start'}[inline]||inline);
    const down=aligned(y,height,top+box.top-px(own.scrollMarginTop)-px(style.scrollPaddingTop,height),
      top+box.bottom+px(own.scrollMarginBottom)+px(style.scrollPaddingBottom,height),block);
    const spare=port.scrollWidth-width;
    aims.push([port,Math.max(rtl?-spare:0,Math.min(rtl?0:spare,across)),Math.max(0,Math.min(port.scrollHeight-height,down))]);
  }
  return aims;
}
