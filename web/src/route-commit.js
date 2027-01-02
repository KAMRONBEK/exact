/*route-scroll{*/addEventListener('pagehide',()=>historyEntry().getState()?.scope===routeScope&&routeCapture());/*}else{*//*}route-scroll*/
/*continuation{*//*}else{*//*embed-leave{*/routeOnLeave(routeCapture);/*}else{*/navigation.addEventListener('navigate',/*private-rows{*/e=>{if(e.navigationType!=='replace'||!e.destination.sameDocument)routeCapture(e);}/*}else{*/routeCapture/*}private-rows*/);/*}embed-leave*//*}continuation*/
/*native-pop{*//*cover{*/const routeStood=(old,id,path)=>old?.[0]===id&&old[2].split('?',1)[0]===path.split('?',1)[0]||routeTook(nav,old,[id]);
/*}else{*//*}cover*//*owner-kept{*//*}else{*//*recent-push{*/let recentPush;
/*}else{*//*}recent-push*//*}owner-kept*/function routeTarget([id,,path]){
  const at=historyEntry().index,url=location.origin+path;
/*owner-kept{*//*}else{*//*recent-push{*/  if(at>0&&recentPush?.visit===id&&recentPush.entry.index===at-1&&recentPush.entry.url?.split('#',1)[0]===url)
    return recentPush;
/*}else{*//*}recent-push*//*}owner-kept*/  let target;
  /*cold-opener{*/const first=left||current().left;
  /*}else{*//*}cold-opener*/navigation.entries().findLast(e=>{
    const state=e.index<at&&/*cover{*/(nav.was||/*}else{*//*}cover*//*shell-travel{*/e.url?.split(/[?#]/,1)[0]===url.split('?',1)[0]/*}else{*/e.url?.split('#',1)[0]===url/*}shell-travel*//*cover{*/)/*}else{*//*}cover*/&&(e.getState());
    /*cold-opener{*/if(state!==false&&!state?.router&&first?.key===e.key&&first.publication===scopeKey&&first.focusVisit===id)
      return target={key:e.key,state:first};
    /*}else{*//*}cold-opener*/return state?.scope===routeScope&&/*cover{*/routeStood(state.router?.stack.at(-1),id,path)/*}else{*/state.router?.stack.at(-1)[0]===id/*}cover*/&&(target={key:e.key,state/*cover{*/:state.router.stack.at(-1)[0]===id?state:{}/*}else{*//*}cover*/});
  });
  return target;
}/*}else{*//*}native-pop*/
function routeCommit(){publishing++;try{/*commit-blur{*//*}else{*/if(publishing>1)return;/*}commit-blur*/
  /*saved-router{*/if(published&&nav.next<published.next){const next=published.next;nav=/*tabs{*/routeShape({tabs:nav.tabs,tab:nav.tab,next/*cover{*/,was:nav.was/*}else{*//*}cover*/})/*}else{*/{...nav,next}/*}tabs*/;}/*}else{*//*}saved-router*/
  /*commit-blur{*/if(publishing>1)return;/*}else{*//*}commit-blur*/
  /*split-editor{*/let field;/*}else{*//*}split-editor*/
  /*split-return{*/const held=!traversing&&published&&nav.stack.length<published.stack.length/*tabs{*/&&nav.tab===published.tab/*}else{*//*}tabs*/&&r.getRootNode().activeElement;
  const stays=held&&held.closest('[data-route-top/*field-blur{*/=false/*}else{*//*}field-blur*/]');/*}else{*//*}split-return*/
  if(published&&/*field-blur{*/(/*}else{*//*}field-blur*/published.stack.at(-1)!==routeTop()&&(traversing===true||nav.stack.length<published.stack.length/*tabs{*/&&nav.tab===published.tab/*}else{*//*}tabs*/)/*route.blur*/
    /*field-blur{*/)/*}else{*//*}field-blur*//*split-return{*/&&!stays/*}else{*//*}split-return*//*page-overlay{*/&&!inPanel()/*}else{*//*}page-overlay*//*field-blur{*//*split-blur{*/||routeBlur.retry/*}else{*//*}split-blur*//*}else{*//*}field-blur*/)/*blur-handler{*//*split-editor{*/field=/*}else{*//*}split-editor*/routeFocus();/*}else{*/document.activeElement?.blur();/*}blur-handler*/
  /*field-blur{*/routePaint();/*}else{*//*}field-blur*/
  const old=published?.stack||[],now=nav.stack,top=now.at(-1),prev=old.at(-1),url=top[2]/*continuation{*//*}else{*//*route-scroll{*/,place=published||current()!==fresh/*}else{*//*}route-scroll*//*}continuation*/;
  const /*tabs{*/tabChanged=published?.tab!==nav.tab,/*}else{*//*}tabs*/moved=/*tabs{*/tabChanged||/*}else{*//*}tabs*/prev?.[0]!==top[0],changed=moved||prev[2]!==url/*stack-hash{*/||prev[5]!==top[5]/*}else{*//*}stack-hash*/;
  /*native-pop{*/const pop=now.length<old.length&&!traversing&&/*tabs{*/!tabChanged&&/*}else{*//*}tabs*/changed/*local-fence{*/&&!routeFenceNext/*}else{*//*}local-fence*/,
    target=pop&&navigation.traverseTo&&(pending||routeTarget(top));
  if(pop)queueMicrotask(()=>{
    if(top===routeTop()/*split-return{*/&&!(stays&&routeVisible(held))/*}else{*//*}split-return*/)
      /*private-rows{*/{
        const to=target&&!target.state?routeTarget(top):target;
        routeRefocus({...to?.state,.../*cover{*/to?.state&&!to.state.router?{}:/*}else{*//*}cover*/captures.get(to?.key)});
      }/*}else{*/routeRefocus(target?.state||target&&routeTarget(top)?.state);/*}private-rows*/
  });
  if(target||pending&&!traversing&&!changed&&prev===top){
    if(!pending)routePop(target);
  }else /*}else{*//*}native-pop*/{/*continuation{*/
    if(traversing==='install')traversing='stamp';
    /*}else{*//*}continuation*/stamp(
    (changed/*native-pop{*/||pending&&prev!==top/*}else{*//*}native-pop*//*continuation{*/||traversing===true/*}else{*//*}continuation*//*commit-blur{*/||routeBlur.arrival/*}else{*//*redirect-link{*/||traversing/*}else{*//*}redirect-link*//*}commit-blur*/)&&(published&&!traversing||routeAddress()!==url/*commit-blur{*//*stack-hash{*/||routeBlur.arrival?.redirected&&top[5]!==location.hash.slice(1)/*}else{*//*}stack-hash*//*}else{*//*}commit-blur*/)&&url,
    published&&!traversing&&/*opened{*/(routeOpened.has(now)||/*}else{*//*}opened*//*tabs{*/(tabChanged/*reset{*/&&!routeResets.has(now)/*}else{*//*}reset*/||/*}else{*//*}tabs*//*native-pop{*/(now.length>old.length&&old.every((e,i)=>e[0]===now[i][0]/*cover{*/||routeTook(nav,e,now[i])/*}else{*//*}cover*/)/*split-push{*/||routeSplitPush/*}else{*//*}split-push*/)/*}else{*/(old.length<now.length/*split-push{*/||routeSplitPush/*}else{*//*}split-push*/)/*}native-pop*//*tabs{*/)/*}else{*//*}tabs*//*opened{*/)/*}else{*//*}opened*/);/*split-push{*/routeSplitPush=false;/*}else{*//*}split-push*//*native-pop{*/
    if(pending?.opener&&now.at(-2)===prev)prev[opener]=pending.opener;
    pending=null;/*}else{*//*}native-pop*//*undrawn*/}
/*continuation{*/if(traversing==='stamp'){
  traversing='install';
  /*document-scroll{*/routePagesLeft=new WeakSet(routePages());
  /*}else{*//*}document-scroll*/patch(r,prepared);
}/*}else{*//*}continuation*/