// The answers that this page starts from can be from before a `reset` during its load.
let $reset=routeAfRead()?.g,$started=false;
if($reset>performance.timeOrigin)$reset=null;
function $hearReset(/*saves{*/generation/*}else{*//*}saves*/){
  /*saves{*/// The router is already in the turn that takes the other tab's saved values.
  if(generation){$reset=generation;return $dropRows();}
  /*}else{*//*}saves*/
  const now=routeAfRead()?.g;
  if(!$started||!now||now===$reset)return;
  $reset=now;
  /*saves{*/// The event of a saved state can come later, or never to a page from the back/forward cache.
  turn(()=>{persistHear();$dropRows();});
  /*}else{*/turn($dropRows);/*}saves*/
  /*saves{*/$forgetAsked();
}
function $forgetAsked(){
  /*}else{*//*}saves*/if(typeof keptAsked==='object')for(const row of resources)keptAsked.delete(row.active?.request);
}
addEventListener('storage',({key})=>{if(key===routeAfKey)$hearReset();});
addEventListener('pageshow',({persisted})=>{if(persisted)$hearReset();});
