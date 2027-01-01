{
// The DOM writer marks new controls before insertion. Set autofocus once they are
// connected so native autofocus cannot take the next key from another editor.
const root=/*root*/null,asks='[data-exact-af]';
const text='textarea,[contenteditable],input:not([type=checkbox],[type=radio],[type=range],[type=file])';
let used/*dialog{*/,clicked,outside,turn=0/*}else{*//*}dialog*//*late-field{*/,acting/*}else{*//*}late-field*/;
const settle=(fresh,used/*dialog{*/,box,openers,request/*}else{*//*}dialog*/)=>{
  const focused=()=>root.getRootNode().activeElement??document.activeElement,held=focused();
  if(held&&held!==document.body?held.closest('[inert]')||(held.contains(used)/*dialog{*/||box&&!box.open&&(box.contains(held)||openers.some(node=>held.contains(node)))/*}else{*//*}dialog*/)&&!held.matches(text):/*late-field{*/used/*}else{*/true/*}late-field*/)for(const next of fresh){
    if(!next.closest('[aria-hidden=true]'))next.focus({preventScroll:true});
    if(focused()!==held)return;
  }
  /*dialog{*/
  // The rest of the page is inert until the dialog has closed, which a button does after its press.
  // A closed dialog gives the focus back to the control that the person used before.
  if(box?.open)setTimeout(()=>{
    const retry=()=>request===turn&&settle(fresh.filter(node=>node.isConnected),used,box,openers,request);
    if(!box.open)retry();
    else if(box.hasAttribute('data-exact-closing'))box.addEventListener('close',retry,{once:true});
  });
  /*}else{*//*}dialog*/
};
const mounts=new MutationObserver(records=>{
  if(!records.some(({addedNodes})=>[...addedNodes].some(node=>node.matches?.(asks)||node.querySelector?.(asks))))return;
  const fresh=[...root.querySelectorAll(asks)].filter(node=>{
    delete node.dataset.exactAf;
    node.autofocus=true;
    /*window{*/for(let parent=node;parent!==root;parent=parent.parentNode){
      if(parent._windowRail&&records.some(record=>record.target===parent))return false;
    }
    /*}else{*//*}window*/return true;
  });
  /*arrival{*/if(root._arriving)return;
  /*}else{*//*}arrival*/if(fresh.length)settle(fresh,/*late-field{*/acting?used:null/*}else{*/used/*}late-field*//*dialog{*/,used?.closest('dialog'),[clicked,outside],turn/*}else{*//*}dialog*/);
});
mounts.observe(root,{childList:true,subtree:true});
for(const type of ['click','keydown'/*dialog{*/,'cancel'/*}else{*//*}dialog*/])root.addEventListener(type,event=>{
  if(!event.isTrusted)return;
  used=event.target;
  /*dialog{*/turn++;
  if(type==='click'){
    if(used.closest('dialog')!==clicked?.closest('dialog'))outside=clicked;
    clicked=used;
  }
  /*}else{*//*}dialog*//*late-field{*/acting=true;
  // A dialog's cancel event does not bubble.
  /*dialog{*/if(type==='cancel')setTimeout(()=>acting=false);
  else /*}else{*//*}dialog*/addEventListener(type,()=>acting=false,{once:true});/*}else{*//*}late-field*/
},/*embed{*/{capture:true,signal:routeEmbedAc.signal}/*}else{*/true/*}embed*/);
/*embed{*/routeEmbedAc.signal.addEventListener('abort',()=>mounts.disconnect(),{once:true});/*}else{*//*}embed*/
}
