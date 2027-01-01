/*late-field{*/r.addEventListener('focusout',({target})=>queueMicrotask(()=>{
  if(target===r._routeLanded?.node&&target.isConnected&&r.getRootNode().activeElement!==target)r._routeLanded=null;
}));
/*}else{*//*}late-field*/
function routeArrive(visit/*split-editor{*/,field/*}else{*//*}split-editor*/){
  /*native-pop{*/entry/*}else{*/const entry/*}native-pop*/=historyEntry();
  /*mount-arrival{*/for(const node of r.querySelectorAll('[data-exact-af]')){
    delete node.dataset.exactAf;
    node.autofocus=true;
  }
  /*}else{*//*}mount-arrival*//*late-field{*/const retry=r._routeLanded;
  if(retry)retry.fields=retry.pane.querySelectorAll('[autofocus]:not(:disabled)');
  /*}else{*//*}late-field*//*split-editor{*/const source=field?.closest('[data-exact-visit]');
  const editor=source?.hasAttribute('data-route-list')&&routeVisible(field);
  const transfer=editor||routeSplitTransfer(source,visit);
  (transfer?queueMicrotask:/*}else{*//*}split-editor*/requestAnimationFrame/*split-editor{*/)/*}else{*//*}split-editor*/(()=>{
    /*late-field{*/if(r._routeLanded!==retry)return;
    r._routeLanded=null;
    /*}else{*//*}late-field*//*arrival-autofocus{*/function claimed(){
    /*}else{*//*}arrival-autofocus*/const active=/*embed{*/r.getRootNode()/*}else{*/document/*}embed*/.activeElement;
    if(routeTop()!==visit||historyEntry()!==/*native-pop{*/entry/*}else{*/entry/*}native-pop*/||active?.isConnected&&!active.matches('body,[inert],[inert] */*arrival.cover*/')/*arrival.overlay*/)return/*arrival-autofocus{*/ true;
    }
    if(claimed())return/*}else{*//*}arrival-autofocus*/;
    const pane=/*arrival.pane*/;
    /*late-field{*/if(retry&&retry.pane!==pane)return;
    /*}else{*//*}late-field*//*arrival-autofocus{*//*editor-only{*/if(transfer)/*}else{*//*}editor-only*/for(const el of [.../*late-field{*/retry?.fields??/*}else{*//*}late-field*/pane?.querySelectorAll('[autofocus]:not(:disabled)')??[]/*split-editor{*/,...editor?[field]:[]/*}else{*//*}split-editor*/]){
      if(/*late-field{*/retry&&(!pane.contains(el)||!el.autofocus)||/*}else{*//*}late-field*//*split-editor{*/!el.autofocus||source&&el===field&&(el.readOnly||!source.contains(el)||!r.contains(el))||/*}else{*//*}split-editor*/!routeVisible(el))continue;
      el.focus({preventScroll:true});
      if(el.matches(':focus')||claimed())return;
    }
    /*}else{*//*}arrival-autofocus*//*headings{*/const heading=pane?.querySelector('/*arrival-header{*/:scope>header /*}else{*//*}arrival-header*/:is(h1,h2,h3,h4,h5,h6,[role=heading])');
    /*}else{*//*}headings*/const node=/*headings{*/routeVisible(heading)?heading:/*}else{*//*}headings*/pane;
    if(/*late-field{*/!retry&&/*}else{*//*}late-field*/routeVisible(node)){
      if(!node.hasAttribute('tabindex'))node.tabIndex=-1;
      node.focus({preventScroll:true});
      /*late-field{*/if(node===heading&&r.getRootNode().activeElement===node)r._routeLanded={node,pane};/*}else{*//*}late-field*/
    }
  });
}
/*stack-hash{*//* A deep link can arrive before its target. Check after accepted turns until
the target mounts. User input and Back take priority over a pending jump. */
let routeAnchor,anchorFrame,anchorNode/*page-parts{*/,anchorKept=['reload','back_forward'].includes(performance.getEntriesByType('navigation')[0]?.type)/*}else{*//*}page-parts*/;
for(const type of ['pointerdown','keydown','wheel'])
  r.addEventListener(type,()=>routeAnchor=anchorNode=null,{capture:true,passive:true});
function routeJump(changed,hash){
  if(changed){
    routeAnchor=anchorNode=null;
    /*page-parts{*/if(published)anchorKept=false;/*}else{*//*}page-parts*/
    if(hash)try{routeAnchor=decodeURIComponent(hash)}catch{routeAnchor=hash}/*mount-anchor{*/
    routeAnchor=instPrefix(routeAnchor);/*}else{*//*}mount-anchor*/
  }
  if(!routeAnchor||anchorFrame||anchorNode?.isConnected)return;
  anchorFrame=requestAnimationFrame(()=>{
    anchorFrame=0;
    if(!routeAnchor||!r.isConnected)return;
    /*page-parts{*//* In a page of an outlet, a fixed `id` has its site and visit after it. The open page comes last. *//*}else{*//*}page-parts*/
    const node=/*page-parts{*/[...r.querySelectorAll('[id]')].findLast(n=>n.id.split('@')[0]===routeAnchor&&routeVisible(n))/*}else{*/r.getRootNode().getElementById(routeAnchor)/*}page-parts*/;
    /*page-parts{*/if(anchorKept){anchorKept=false;if(node){routeAnchor=null;return}}/* A document that the browser opens again keeps the reader's place. *//*}else{*//*}page-parts*/
    if(!r.contains(node)||!routeVisible(node)||node.closest('[aria-busy=true]'))return;
    /* Follow remounts only while no other control has claimed focus. */
    if(anchorNode&&document.activeElement!==document.body){routeAnchor=anchorNode=null;return}
    anchorNode=node;
    /* A found anchor now owns scroll, even if a saved scroller is still missing. */
    /*route-scroll{*//*scroll-task{*/scrollCancel();/*}else{*/routeScrollCancel();/*}scroll-task*//*}else{*//*}route-scroll*/
    if(node.tabIndex<0&&!node.hasAttribute('tabindex'))node.tabIndex=-1;
    node.focus({preventScroll:true});
    node.scrollIntoView();
  });
}
/*}else{*//*}stack-hash*/
/*shell-travel{*//* A refreshed row can disappear for one or more turns. Keep its focus only
while the visit, public ID and row key still match and no user has moved on. */
let routeControl;
r.addEventListener('focusin',({target})=>{
  const key=target.dataset?.k;
  routeControl=target.id&&target.tabIndex>=0&&key?.includes('[')?
    {id:target.id,key,node:target}:null;
},true);
r.addEventListener('focusout',({target})=>{
  if(routeControl?.node===target)queueMicrotask(()=>{
    if(routeControl?.node===target&&target.isConnected&&document.activeElement!==target)routeControl=null;
  });
},true);
for(const type of ['pointerdown','keydown','wheel'])
  r.addEventListener(type,()=>{if(!routeControl?.node?.isConnected)routeControl=null},{capture:true,passive:true});
function routeKeepControl(moved){
  if(moved){routeControl=null;return}
  const saved=routeControl;
  if(!saved||saved.node?.isConnected||saved.waiting)return;
  saved.node=null;
  saved.waiting=true;
  requestAnimationFrame(()=>{
    saved.waiting=false;
    if(routeControl!==saved||!r.isConnected||document.activeElement!==document.body)return;
    const node=r.getRootNode().getElementById(saved.id);
    if(node?.dataset.k===saved.key&&r.contains(node)&&routeVisible(node))node.focus({preventScroll:true});
  });
}
/*}else{*//*}shell-travel*/
