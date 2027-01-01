if(navigator.wakeLock){
  const root=/*root*/null,holder='[data-exact-wakelock="screen"]';
  let request;
  async function take(){
    const attempt=request={};
    // A late refusal or release belongs only to this attempt.
    function lost(){
      if(request!==attempt)return;
      request=null;
      root.addEventListener('click',settle,{once:true,capture:true});
    }
    try{
      const lock=await navigator.wakeLock.request('screen');
      if(request!==attempt)await lock.release();
      else if(lock.released)lost();
      else{
        attempt.lock=lock;
        lock.addEventListener('release',lost,{once:true});
      }
    }catch{lost();}
  }
  function release(){
    root.removeEventListener('click',settle,true);
    const lock=request?.lock;
    request=null;
    lock?.release().catch(()=>{});
  }
  // An embedded app can sit in a shadow tree below the element in full screen.
  function inside(stage,node){
    for(let part=node;part;part=part.getRootNode().host)if(stage.contains(part))return true;
    return false;
  }
  function settle(){
    if(document.visibilityState==='visible'){
      const full=root.getRootNode().fullscreenElement??document.fullscreenElement;
      for(const node of root.querySelectorAll(holder)){
        if(full&&!inside(full,node)&&!node.closest('dialog:modal'))continue;
        if(node.closest('/*covered*/'))continue;
        /*split{*/
        // A list below the top route can still be visible beside its detail.
        const pane=node.closest('[data-route-top=false]');
        if(pane&&getComputedStyle(pane).visibility==='hidden')continue;
        /*}else{*//*}split*/
        if(node.checkVisibility?.({visibilityProperty:true})??(node.getClientRects().length&&getComputedStyle(node).visibility==='visible')){
          if(!request)take();
          return;
        }
      }
    }
    release();
  }
  // A sibling modal changes which inert panes are visible, even if it has no holder.
  const relevant=holder+',[data-route-pane],[data-route-modal]';
  const contains=node=>node.nodeType===1&&(node.matches(relevant)||node.querySelector(relevant));
  const changes=new MutationObserver(records=>{
    for(const m of records){
      if(m.attributeName){
        if(m.attributeName.startsWith('data-')||!root.contains(m.target)||contains(m.target))return settle();
      }else if([...m.addedNodes,...m.removedNodes].some(contains))return settle();
    }
  });
  changes.observe(root,{subtree:true,childList:true,attributeFilter:['data-exact-wakelock','class','style','hidden','inert','open','data-route-pane','data-route-top','data-route-modal','data-route-sheet','navigationpresentation']});
  // A host can hide its mount from outside the app, across a shadow boundary.
  for(let n=root;n=n.parentElement??n.getRootNode().host;){
    changes.observe(n,{attributeFilter:['hidden','style','class','open']});
  }
  document.addEventListener('visibilitychange',settle);
  document.addEventListener('fullscreenchange',settle);
  root.addEventListener('toggle',settle,true);
  window.addEventListener('resize',settle);
  /*added*/
  settle();
}
