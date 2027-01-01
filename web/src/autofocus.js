{
// The browser itself focuses at most one `autofocus` element, and none while a control has the
// focus. A later one takes it from the page or from the control that the person used last. A field
// that takes text keeps it, as on iOS and Android.
const root=/*root*/null,asks='[autofocus]';
const text='textarea,[contenteditable],input:not([type=checkbox],[type=radio],[type=range],[type=file])';
let used/*dialog{*/,clicked,outside/*}else{*//*}dialog*//*late-field{*/,acting/*}else{*//*}late-field*/;
const settle=(fresh,used/*dialog{*/,box,openers/*}else{*//*}dialog*/)=>{
  const focused=()=>root.getRootNode().activeElement??document.activeElement,held=focused();
  if(held&&held!==document.body?held.closest('[inert]')||(held.contains(used)/*dialog{*/||box&&!box.open&&openers.some(node=>held.contains(node))/*}else{*//*}dialog*/)&&!held.matches(text):/*late-field{*/used/*}else{*/true/*}late-field*/)for(const next of fresh){
    if(!next.closest('[aria-hidden=true]'))next.focus({preventScroll:true});
    if(focused()!==held)return;
  }
  /*dialog{*/
  // The rest of the page is inert until the dialog has closed, which a button does after its press.
  // A closed dialog gives the focus back to the control that the person used before.
  if(box?.open)setTimeout(()=>{
    const retry=()=>settle(fresh.filter(node=>node.isConnected),used,box,openers);
    if(!box.open)retry();
    else if(box.hasAttribute('data-exact-closing'))box.addEventListener('close',retry,{once:true});
  });
  /*}else{*//*}dialog*/
};
const mounts=new MutationObserver(records=>{
  // What a node did first tells a mount from a move. A virtualized list mounts its rows as they
  // scroll into view, so such a row does not ask.
  const first=new Map();
  for(const {/*window{*/target,/*}else{*//*}window*/addedNodes,removedNodes} of records){
    for(const node of removedNodes)first.has(node)||first.set(node,'moved');
    for(const node of addedNodes)first.has(node)||first.set(node,/*window{*/target._windowRail?'row':/*}else{*//*}window*/'mounted');
  }
  if(![...first].some(([node,change])=>change==='mounted'&&(node.matches?.(asks)||node.querySelector?.(asks))))return;
  const fresh=[...root.querySelectorAll(asks)].filter(node=>{
    let change;
    for(;node!==root;node=node.parentNode){
      const at=first.get(node);
      /*window{*/if(at==='row')return false;
      /*}else{*//*}window*/change??=at;
    }
    return change==='mounted';
  });
  /*arrival{*/if(root._arriving)return;
  /*}else{*//*}arrival*/if(fresh.length)settle(fresh,/*late-field{*/acting?used:null/*}else{*/used/*}late-field*//*dialog{*/,used?.closest('dialog'),[clicked,outside]/*}else{*//*}dialog*/);
});
mounts.observe(root,{childList:true,subtree:true});
for(const type of ['click','keydown'])root.addEventListener(type,event=>{
  if(!event.isTrusted)return;
  used=event.target;
  /*dialog{*/if(type==='click'){
    if(used.closest('dialog')!==clicked?.closest('dialog'))outside=clicked;
    clicked=used;
  }
  /*}else{*//*}dialog*//*late-field{*/acting=true;
  addEventListener(type,()=>acting=false,{once:true});/*}else{*//*}late-field*/
},/*embed{*/{capture:true,signal:routeEmbedAc.signal}/*}else{*/true/*}embed*/);
/*embed{*/routeEmbedAc.signal.addEventListener('abort',()=>mounts.disconnect(),{once:true});/*}else{*//*}embed*/
}
