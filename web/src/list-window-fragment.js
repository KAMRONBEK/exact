/*fragment-children{*/function windowFragmentRow(row,id/*work{*/,work/*}else{*//*}work*/){/*work{*/work.fragmentNodes++;/*}else{*//*}work*//*list.preview*/return row.attrs.id===id||row.children?.some(child=>windowFragmentRow(child,id/*work{*/,work/*}else{*//*}work*/));}
/*}else{*//*}fragment-children*/const windowFragmentLists=new Set();
let windowFragmentFrame=0,windowFragmentLanded='';
function windowRevealFragment(hash,repeat=false){
  let id=hash.slice(1);
  try{id=decodeURIComponent(id);}catch{}
  const mounted=document.getElementById(id);
  if(mounted){
    windowFragmentLanded=hash;
    if(!repeat||![...windowFragmentLists].some(state=>state.node.contains(mounted)))return false;
    mounted.scrollIntoView({block:'start'});
    return true;
  }
  for(const state of windowFragmentLists){
    if(!state.node.isConnected||state.node.closest('[hidden],[inert]')||
      !state.node.getClientRects().length)continue;
    const index=state.next.findIndex(row=>{
      /*work{*/state.node.windowRowWork.fragments++;/*}else{*//*}work*//*fragment-children{*/return windowFragmentRow(row,id/*work{*/,state.node.windowRowWork/*}else{*//*}work*/)/*}else{*//*list.preview*/return row.attrs.id===id/*}fragment-children*/;
    });
    if(index<0)continue;
    windowBand(state.node,state,index);
    const target=/*fragment-children{*/document.getElementById(id)/*}else{*/state.slots.get(index)?.firstElementChild/*}fragment-children*/;
    if(target?.id===id){
      target.scrollIntoView({block:'start'});
      windowFragmentLanded=hash;
      return true;
    }
  }
  return false;
}
function windowQueueFragment(){
  const hash=location.hash;
  if(!hash||hash===windowFragmentLanded||windowFragmentFrame)return;
  windowFragmentFrame=requestAnimationFrame(()=>{
    windowFragmentFrame=0;
    if(hash!==location.hash){windowQueueFragment();return;}
    windowRevealFragment(hash);
  });
}
addEventListener('hashchange',()=>{
  windowFragmentLanded='';
  windowQueueFragment();
});
function windowRepeatFragment(url){
  return location.hash&&url===location.href&&windowRevealFragment(location.hash,true);
}
/*route-links{*/if(!window.navigation)/*}else{*//*}route-links*/r.addEventListener('click',event=>{
  if(event.defaultPrevented||event.button||event.metaKey||event.ctrlKey||event.shiftKey||event.altKey)return;
  const link=event.target.closest('a[href]');
  if(!(link instanceof HTMLAnchorElement)||link.matches('/*list.native-link*/'))return;
  if(windowRepeatFragment(link.href))event.preventDefault();
});
