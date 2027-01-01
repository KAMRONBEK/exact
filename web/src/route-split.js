let routeSplitPane, routeSplitShown=false, routeSplitProject;
/*split-decl{*//*split-asks{*/const routeSplitAsks=new Map();let routeSplitAsked=false;
function routeSplitAsk(visit,value){
  const n=routeWidth(value),ask=value==='collapsed'?0:n?Math.max(1,Math.round(n)):undefined;
  if(routeSplitAsks.has(visit)&&routeSplitAsks.get(visit)!==ask)routeSplitAsked=true;
  routeSplitAsks.set(visit,ask);
}
function routeSplitSpec(visit/*field-panes{*/,panes/*}else{*//*}field-panes*/){
  /*field-panes{*/const closed=panes?panes.get(visit[0])?.ask==='collapsed':routeSplitAsks.get(visit[0])===0;
  return closed/*}else{*/return routeSplitAsks.get(visit[0])===0/*}field-panes*/?undefined:routeSplits[visit[1]];
}
/*}else{*//*}split-asks*/const routeSplitNodes=new Map(),routeSplitPanes=[];
let /*split-compact{*/routeSplitSmall,/*}else{*//*}split-compact*/routeSplitCandidate,routeSplitHostEl=null,routeSplitMeasuredW=null,routeSplitRo=null;
/*compact-embed{*/function routeCompact(){return routeSplitWidth()<600;}
function routeCompactChanged(){
  if(nav.stack.some(([,name])=>routeRows.some(r=>r.name===name&&r.presentation==='modalOnCompact')))turn(()=>{});
}
/*}else{*//*}compact-embed*/function routeSplitObserve(host){
  if(host===routeSplitHostEl)return;
  routeSplitRo?.disconnect();
  routeSplitHostEl=host;
  routeSplitMeasuredW=null;
  if(!host||typeof ResizeObserver!=='function')return;
  routeSplitRo??=new ResizeObserver(entries=>{
    const w=entries.at(-1)?.contentBoxSize?.[0]?.inlineSize??routeSplitHostEl.clientWidth;
    if(w!==routeSplitMeasuredW){routeSplitMeasuredW=w;/*split-watch{*/routeSplitChanged();/*}else{*/routeSplitDeclCommit();/*}split-watch*/}
  });
  routeSplitRo.observe(host);
}
function routeSplitWidth(){
  return routeSplitMeasuredW??((routeSplitHostEl??r).clientWidth||0);
}
/*split-watch{*//*split-reader{*//*split-asks{*/let routeSplitRevision=0;/*}else{*//*}split-asks*/function routeSplitStart(){
  const stack=/*split-tabs{*/(published&&routeTab(published.tabs,nav.tab)?.[1])??/*}else{*//*}split-tabs*/nav.stack;
  for(const [id]of stack){
    const pane=r.querySelector('[data-exact-visit="'+id+'"]');
    if(pane)return routeSplitObserve(pane.parentElement);
  }
  const top=r.querySelector('[data-exact-visit][data-route-top=true]');
  routeSplitObserve(top?.parentElement??r.querySelector('[data-exact-visit]')?.parentElement??r);
}
function routeSplitOpen(spec,w=routeSplitWidth(),fold=routeSplitFold()){return !!spec&&(fold||w>=spec[1]);}
function routeSplitChanged(){
  if(!platformSample()&&!hidden)routeSplitDeclCommit();
}
/*}else{*/let routeSplitRevision=0;
function routeSplitVisible(visit){
  /*split-under{*/if(routeSplitUnder(visit))return true;
  /*}else{*//*}split-under*/if(!routeSplits[visit[1]]||!nav.stack.includes(visit))return false;
  return published!==nav||routeSplitPanes.includes(routeSplitNodes.get(visit[0]));
}
function routeSplitChanged(){
  const previous=routeSplitPanes.slice();
  routeSplitDeclCommit();
  if(routeSplitPanes.some(node=>!previous.includes(node))){
    routeSplitRevision++;
    turn(()=>{});
  }
}
/*}split-reader*//*}else{*//*}split-watch*/
function routeSplitCleanup(){
  /*split-watch{*//*split-fold{*/routeFoldMedia.removeEventListener('change',routeSplitChanged);/*}else{*//*}split-fold*//*}else{*//*}split-watch*/
  routeSplitObserve(null);
}
const splitStyle=node=>/*split-form{*/node instanceof HTMLFormElement?Reflect.get(HTMLElement.prototype,'style',node):/*}else{*//*}split-form*/node.style;
function routeSplitSize(node,offset,width){
  const style=splitStyle(node);
  if(!style)return;
  /*split-resize{*/const prior=routeSplitKept.get(node),before=node.getAttribute('style');
  const source=before===prior?.result?prior.source:before;/*}else{*//*}split-resize*/
  const list=width!==undefined;
  style.setProperty('--exact-col-offset',list?offset+'px':'');
  style.setProperty('--exact-col-width',list?width+'px':'');
  style.setProperty('--exact-detail-offset',list?'':offset+'px');
  /*split-resize{*/routeSplitKept.set(node,{source,offset,width,result:node.getAttribute('style')});/*}else{*//*}split-resize*/
}
/*split-resize{*/const routeSplitUserW=new Map(),routeSplitKept=new WeakMap();let routeSplitRail=null;
function routeSplitStorageKey(name){return routeSplitKeyPrefix+(typeof routeEmbedStorageKey==='string'&&routeEmbedStorageKey?routeEmbedStorageKey+':':'')+name;}
function routeSplitLoadW(name,defW){
  if(routeSplitUserW.has(name))return routeSplitUserW.get(name);
  let v=defW;
  try{const raw=localStorage.getItem(routeSplitStorageKey(name));if(raw!==null){const n=Number(raw);if(Number.isFinite(n)&&n>0)v=n;}}catch{}
  routeSplitUserW.set(name,v);
  return v;
}
function routeSplitSaveW(name,w){
  const changed=routeSplitUserW.get(name)!==w;
  routeSplitUserW.set(name,w);
  try{localStorage.setItem(routeSplitStorageKey(name),String(Math.round(w)));}catch{}
  if(changed||routeSplitMeasuredW===null)routeSplitDeclCommit();
}
function routeSplitRestore(node,style){
  const kept=routeSplitKept.get(node);
  if(!kept||node.getAttribute('style')===kept.result)return;
  routeSplitSize(node,kept.offset,kept.width);
  routeSplitKept.get(node).source=style;
}
function routeSplitClamp(pref,spec,w,otherSum){
  const lo=spec[2],hi=Math.max(lo,Math.min(spec[3],w-otherSum-240));
  return Math.max(lo,Math.min(hi,pref));
}
function routeSplitSyncRail(host,activeCols,w,fold){
  if(fold||!activeCols.length){
    routeSplitRail?.remove();
    return;
  }
  if(routeSplitRail?.parentElement!==host){
    routeSplitRail?.remove();
    routeSplitRail=document.createElement('div');
    routeSplitRail.dataset.routeSplitRail='';
    host.appendChild(routeSplitRail);
  }
  const stale=new Set(routeSplitRail.children);
  for(const col of activeCols){
    let sep=[...stale].find(n=>n._visit===col.visit)??[...stale].find(n=>n.dataset.routeSplitSep===col.name&&!activeCols.some(c=>c.visit===n._visit));
    stale.delete(sep);
    if(!sep){
      sep=document.createElement('div');
      sep.dataset.routeSplitSep=col.name;
      sep.setAttribute('role','separator');
      sep.setAttribute('aria-orientation','vertical');
      sep.tabIndex=0;
      const direction=()=>getComputedStyle(host).direction==='rtl'?-1:1;
      const resize=width=>routeSplitSaveW(col.name,routeSplitClamp(width,col.spec,routeSplitWidth(),sep._otherSum));
      sep.addEventListener('pointerdown',e=>{
        if(e.button!==0)return;
        e.preventDefault();
        sep.setPointerCapture?.(e.pointerId);
        const startX=e.clientX,startW=sep._curW,sign=direction();
        const drag=new AbortController();
        const follow=ev=>{
          if(ev.pointerId!==e.pointerId)return;
          if(ev.type==='pointermove')resize(startW+sign*(ev.clientX-startX));
          else drag.abort();
        };
        for(const type of ['pointermove','pointerup','pointercancel','lostpointercapture']){
          sep.addEventListener(type,follow,{signal:drag.signal});
        }
      });
      sep.addEventListener('keydown',e=>{
        if(e.defaultPrevented||e.ctrlKey||e.altKey||e.metaKey||e.isComposing||e.keyCode===229)return;
        let next;
        if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
          const step=(e.shiftKey?64:16)*direction();
          next=sep._curW+(e.key==='ArrowLeft'?-step:step);
        }else if(e.shiftKey)return;
        else if(e.key==='Home')next=col.spec[2];
        else if(e.key==='End')next=col.spec[3];
        else if(e.key==='Enter')next=col.spec[0];
        else return;
        e.preventDefault();
        resize(next);
      });
      sep.addEventListener('dblclick',()=>resize(col.spec[0]));
      routeSplitRail.insertBefore(sep,[...stale][0]??null);
    }
    const label=col.endOffset===col.curW?'Sidebar width':'Second column width';
    if(sep.ariaLabel!==label)sep.ariaLabel=label;
    sep._visit=col.visit;
    sep._curW=col.curW;
    sep._otherSum=col.otherSum;
    sep.setAttribute('aria-valuemin',String(col.spec[2]));
    sep.setAttribute('aria-valuemax',String(routeSplitClamp(Infinity,col.spec,w,col.otherSum)));
    sep.setAttribute('aria-valuenow',String(Math.round(col.curW)));
    sep.style.insetInlineStart=col.endOffset+'px';
  }
  for(const sep of stale)sep.remove();
}/*}else{*//*}split-resize*/
/*}else{*//*}split-decl*/
/*split-modal{*/const routeSplitModals=new Map();let routeSplitBlocked=false/*split-over{*/,routeSplitOver=false/*}else{*//*}split-over*/;
const routeSplitOverlays=['modal','sheet','fullscreen'];
function routeSplitAskedModes(){
  const asked=new Map();
  for(const [node,[visit,mode]]of routeSplitModals){
    if(!node.isConnected/*leaving{*/||isLeaving(node)/*}else{*//*}leaving*/)routeSplitModals.delete(node);
    else asked.set(String(visit),mode);
  }
  return asked;
}
function routeSplitKind([id,name],asked/*field-modal{*/,panes/*}else{*//*}field-modal*/){
  const mode=/*field-modal{*/panes?.get(id)?.attrs.navigationpresentation??/*}else{*//*}field-modal*/asked.get(String(id));
  if(mode==='push')return;
  if(routeSplitOverlays.includes(mode))return mode;
  const pr=routeRows.find(r=>r.name===name)?.presentation;
  return pr!=='modalOnCompact'||/*split-decl{*/routeSplitWidth()<600/*}else{*/typeof matchMedia==='function'&&matchMedia('(width<600px)').matches/*}split-decl*/?pr:undefined;
}
/*split-under{*/function routeSplitUnder(visit){
  const stack=nav.stack,at=stack.findIndex(entry=>entry[0]===visit[0]);
  if(at<0||at===stack.length-1)return false;
  /*split-late{*/if(at===stack.length-2&&$asksOnTop)return true;
  /*}else{*//*}split-late*/const asked=routeSplitAskedModes();
  for(let i=at+1;i<stack.length;i++){
    const mode=routeSplitKind(stack[i],asked);
    if(mode==='fullscreen'||i===at+1&&!mode)return false;
  }
  return true;
}
/*}else{*//*}split-under*/function routeSplitModal(/*field-modal{*/panes/*}else{*//*}field-modal*/){
  const asked=routeSplitAskedModes();
  return Math.max(0,nav.stack.findIndex((visit,i)=>i&&routeSplitKind(visit,asked/*field-modal{*/,panes/*}else{*//*}field-modal*/)));
}
/*}else{*//*}split-modal*/
/*split-reading{*/let routeSplitMeasuring=false;/*}else{*//*}split-reading*/
/*split-position{*/let routeSplitActive,routeSplitRetained;
function routeSplitKeep(pane){
  routeSplitRetained=pane===routeSplitActive?pane:undefined;
  routeSplitActive=pane;
}
/*split-decl{*/let routeListsLeft;
const splitOwner=node=>Element.prototype.closest.call(node,'[data-exact-visit],dialog,[popover]');
function routeSplitCapture(nodes){
  routeListsLeft=new WeakMap();
  for(const node of nodes){
    const pane=splitOwner(node),id=pane?.dataset.exactVisit;
    if(id&&routeShown(node))routeListsLeft.set(node,[pane,id,routeSplitPanes.includes(pane)]);
  }
  return nodes;
}
function routeSplitLive(node){
  const prior=routeListsLeft?.get(node);
  if(!prior)return false;
  const [pane,id,list]=prior;
  return (list||routeSplitPanes.includes(pane))&&
    pane.dataset.exactVisit===id&&splitOwner(node)===pane;
}
/*}else{*//*}split-decl*//*}else{*//*}split-position*/
/*split-width{*/function routeWidth(value){
  const n=/[box]/i.test(value)?0:Number(value);
  return n>0&&Number.isFinite(n)?n:0;
}
/*}else{*//*}split-width*/function routeSplitRemember(node,row){
  /*split-modal{*/const mode=row.attrs.navigationpresentation;
  if(mode!==undefined)routeSplitModals.set(node,[row.attrs['data-route-modal']??row.attrs['data-exact-visit'],mode]);
  else routeSplitModals.delete(node);/*}else{*//*}split-modal*/
  /*split-decl{*/const visit=row.attrs['data-exact-visit'];
  if(visit!==undefined)/*split-asks{*/{routeSplitNodes.set(Number(visit),node);routeSplitAsk(Number(visit),row.ask);}/*}else{*/routeSplitNodes.set(Number(visit),node);/*}split-asks*//*}else{*//*}split-decl*/
  /*split-reading{*/if(routeSplitMeasuring)$work.splitRows=($work.splitRows||0)+1;/*}else{*//*}split-reading*/
  /*split-inert{*/if(row.inert!==undefined/*empty-inert{*/||row.attrs['data-route-split-empty']===''/*}else{*//*}empty-inert*/)node._authoredInert=row.attrs.inert==='';/*}else{*//*}split-inert*/
  if(row.split){
    routeSplitPane=node;
    routeSplitProject=row.splitProject;
  }else if(routeSplitPane===node){
    routeSplitPane=undefined;
  }
}
function routeSplitInert(pane,next){
  /*split-inert{*/next=next||pane._authoredInert===true;/*}else{*//*}split-inert*/
  if(pane.inert===next)return;
  if(next){
    const active=/*split-embed{*/r.getRootNode()/*}else{*/document/*}split-embed*/.activeElement;
    if(active&&pane.contains(active))/*split-control{*/{
      if(active.type==='range'&&active._offer)controlEnd(active);
      active.blur?.();
    }/*}else{*/active.blur?.();/*}split-control*/
  }
  pane.inert=next;
  routeSettleInput(pane);
  /*split-control{*/if(next)controlInside(pane,controlEnd);/*}else{*//*}split-control*/
}
function routeSplitCommit(){
  /*split-decl{*//*split-watch{*//*split-asks{*/const previous=routeSplitAsked&&routeSplitPanes.slice();
  routeSplitAsked=false;/*}else{*//*}split-asks*//*}else{*//*}split-watch*/
  routeSplitDeclCommit();
  /*split-watch{*//*split-asks{*/if(previous&&routeSplitPanes.some(node=>!previous.includes(node))){
    routeSplitRevision++;
    queueMicrotask(()=>turn(()=>{}));
  }/*}else{*//*}split-asks*//*}else{*//*}split-watch*//*}else{*//*}split-decl*/
  const pane=routeSplitPane;
  /*split-modal{*/const modal=routeSplitModal();/*}else{*//*}split-modal*/
  if(!pane?.isConnected/*leaving{*/||isLeaving(pane)/*}else{*//*}leaving*/){
    routeSplitPane=routeSplitProject=undefined;
    /*split-decl{*/routeSplitShown=routeSplitPanes.length>0;/*}else{*/routeSplitShown=false;/*}split-decl*/
    /*split-position{*/routeSplitKeep(undefined);/*}else{*//*}split-position*/
    return;
  }
  const top=pane.dataset.routeTop==='true';
  /*split-bound{*/const width=pane.dataset.routeWidth;
  if(width&&pane.parentElement.style.getPropertyValue('--route-width')!==width+'px')
    pane.parentElement.style.setProperty('--route-width',width+'px');
  /*}else{*//*}split-bound*//*split-over{*/const asked=routeSplitAskedModes();
  routeSplitOver=!top&&!!modal&&nav.stack.slice(modal).some(visit=>routeSplitKind(visit,asked)&&!['modal','sheet'].includes(asked.get(String(visit[0]))));
  pane.toggleAttribute('data-route-over',routeSplitOver);
  /*}else{*//*}split-over*/routeSplitShown=top||/*split-over{*/!routeSplitOver&&(/*}else{*//*}split-over*//*split-bound{*/!!width||/*}else{*//*}split-bound*/routeSplitMedia.matches/*split-over{*/)/*}else{*//*}split-over*/;
  /*split-position{*/routeSplitKeep(routeSplitShown?pane:undefined);/*}else{*//*}split-position*/
  /*split-modal{*/routeSplitBlocked=!top&&!!modal;/*}else{*//*}split-modal*/
  routeSplitInert(pane,!routeSplitShown/*split-modal{*/||routeSplitBlocked/*}else{*//*}split-modal*/);
}
function routeSplitView(key,shown,read){
  /*split-scopes{*/const id='split|'+key,owner=routeSeen;
  let current=scopeCapture(id,()=>read(shown));
  return {children:current.value,splitProject:()=>{
    const previous=routeSeen;
    routeSeen=scopeNew();
    let next;
    try{next=scopeCapture(id,()=>read(true));}finally{routeSeen=previous;}
    scopeRetire(current.scope,next.scope);
    owner.children.set(id,next.scope);
    current=next;
    return next.value;
  }};/*}else{*/return {children:read(shown),splitProject:()=>read(true)};/*}split-scopes*/
}
routeSplitMedia.addEventListener('change',({matches})=>{
  const pane=routeSplitPane;
  if(!pane?.isConnected||pane.dataset.routeTop==='true'||/*split-over{*/routeSplitOver||/*}else{*//*}split-over*//*split-bound{*/pane.dataset.routeWidth||/*}else{*//*}split-bound*/matches===routeSplitShown)return;
  /*split-position{*/routeScrollResize(()=>{/*}else{*//*}split-position*/
  if(matches&&routeSplitProject){
    /*split-reading{*/$work.splitRegions=($work.splitRegions||0)+1;
    routeSplitMeasuring=true;
    try{/*}else{*//*}split-reading*/
    patch(pane,routeSplitProject());
    /*split-reading{*/}finally{routeSplitMeasuring=false;}/*}else{*//*}split-reading*/
  }
  routeSplitShown=matches;
  /*split-position{*/routeSplitKeep(matches?pane:undefined);if(!matches)routeScrollFinishList(pane);/*}else{*//*}split-position*/
  routeSplitInert(pane,!matches/*split-modal{*/||routeSplitBlocked/*}else{*//*}split-modal*/);
  /*split-position{*/});/*}else{*//*}split-position*/
});
/*split-decl{*/function routeSplitPair([,below],[,above]){
  let row=routeRows.find(r=>r.name===above);
  for(let n=routeRows.length;n--&&row?.up!=null;){
    row=routeRows[row.up];
    if(row.name===below)return true;
  }
  return false;
}
/*split-editor{*/function routeSplitTransfer(source,visit){
  const below=source?.inert&&nav.stack.at(-2);
  if(!below||!routeSplits[below[1]]||routeSplitNodes.get(below[0])!==source||!routeSplitPair(below,visit))return false;
  const detail=routeSplitNodes.get(visit[0]);
  if(!detail?.matches('[data-route-col][data-route-top=true]'))return false;
  for(const node of detail.querySelectorAll('[autofocus]:not(:disabled)')){
    if(routeVisible(node))return true;
  }
  return false;
}
/*}else{*//*}split-editor*/function routeSplitDeclCommit(){
  routeSplitPanes.length=0;
  routeSplitCandidate=undefined;
  const stack=nav.stack;
  for(const [id,node]of routeSplitNodes)if(!node.isConnected/*leaving{*/||isLeaving(node)/*}else{*//*}leaving*/)/*split-asks{*/{routeSplitNodes.delete(id);routeSplitAsks.delete(id);}/*}else{*/routeSplitNodes.delete(id);/*}split-asks*/
  const root=routeSplitNodes.get(stack.find(([id])=>routeSplitNodes.has(id))?.[0]),host=root?.parentElement??r;
  /*split-tabs{*/const current=new Set(stack.map(([id])=>id));
  for(const [id,node]of routeSplitNodes)if(node.dataset.routeTop==='false'&&!current.has(id)){
    /*split-overlay{*/delete node.dataset.routeBase;/*}else{*//*}split-overlay*/
    delete node.dataset.routeList;
    delete node.dataset.routeMin;
    routeSplitInert(node,true);
  }/*}else{*//*}split-tabs*/
  routeSplitObserve(host);
  const w=routeSplitWidth(),fold=/*split-fold{*/routeFoldMedia.matches/*}else{*/false/*}split-fold*/;
  /*split-compact{*/if(routeSplitSmall===!(routeSplitSmall=w<600))queueMicrotask(routeCompactChanged);
  /*}else{*//*}split-compact*//*split-columns{*/routeSplitPlace(root,host,stack,w,fold);
  /*split-covered{*/coverCheck();/*}else{*//*}split-covered*/
}
function routeSplitFold(){return /*split-fold{*/routeFoldMedia.matches/*}else{*/false/*}split-fold*/;}
function routeSplitColumns(stack,w,fold/*field-panes{*/,panes/*}else{*//*}field-panes*/){
  /*}else{*//*}split-columns*/const modal=typeof routeSplitModal==='function'&&routeSplitModal(/*field-modal{*/panes/*}else{*//*}field-modal*/);
  const cols=new Array(modal||stack.length).fill(0);
  for(let i=1,col=0;i<cols.length;i++){
    const spec=/*split-asks{*/routeSplitSpec(stack[i-1]/*field-panes{*/,panes/*}else{*//*}field-panes*/)/*}else{*/routeSplits[stack[i-1][1]]/*}split-asks*/;
    if(col<2&&spec&&/*split-reader{*/routeSplitOpen(spec,w,fold)/*}else{*/(fold||w>=spec[1])/*}split-reader*/){
      if(routeSplitPair(stack[i-1],stack[i]))col++;
    }
    cols[i]=col;
  }
  /*split-columns{*/return {cols,modal};
}
/*split-field{*/function routeSplitKeepsField(field){
  const stack=nav.stack,old=published.stack;
  if(stack.length<old.length||!old.every((v,i)=>v===stack[i]||i===stack.length-1))return false;
  /*field-ranges{*/function findRow(rows,key){
    if(rows)for(const child of rows){
      const match=child.group?findRow(child.children,key):child.key===key?child:null;
      if(match)return match;
    }
  }
  /*}else{*//*}field-ranges*/let row={children:prepared};
  for(const key of routePath(field)){
    /*field-windows{*/if(key==='window-rail'||key.startsWith('w:'))continue;
    /*}else{*//*}field-windows*/row=/*field-ranges{*/findRow(row.children,key)/*}else{*/row.children?.find(child=>child.key===key)/*}field-ranges*/;
    /*field-lazy{*/if(!row)return false;/*list.preview*//*}else{*//*}field-lazy*/
    if(!row||row.attrs&&(row.attrs.disabled!=null||routeSplitExcluded(row.attrs)))return false;
  }
  if(row.attrs?.autofocus==null||row.attrs.readonly!=null)return false;
  /*field-panes{*/const panes=new Map();
  function collect(rows){
    for(const row of rows){
      const id=row.attrs?.['data-exact-visit'];
      if(id!=null)panes.set(Number(id),row);
      else if(row.children)collect(row.children);
    }
  }
  collect(prepared);
  /*}else{*//*}field-panes*/const fold=routeSplitFold(),{cols,modal}=routeSplitColumns(stack,routeSplitWidth(),fold/*field-panes{*/,panes/*}else{*//*}field-panes*/);
  return !modal&&old.some(([id],i)=>cols[i]<cols[i+1]&&
    !(fold&&cols.at(-1)>=2&&cols[i]===0)&&routeSplitNodes.get(id)?.contains(field));
}
/*}else{*//*}split-field*//*split-reader{*/function routeSplitVisible(visit){
  /*split-under{*/if(routeSplitUnder(visit))return true;
  /*}else{*//*}split-under*/if(!routeSplitOpen(/*split-asks{*/routeSplitSpec(visit)/*}else{*/routeSplits[visit[1]]/*}split-asks*/))return false;
  const stack=nav.stack,i=stack.findIndex(v=>v[0]===visit[0]);
  if(i<0)return false;
  const {cols}=routeSplitColumns(stack,routeSplitWidth(),routeSplitFold());
  return cols[i]<cols[i+1];
}
/*}else{*//*}split-reader*/function routeSplitPlace(root,host,stack,w,fold){
  const {cols,modal}=routeSplitColumns(stack,w,fold);
  /*}else{*//*}split-columns*/const hasEmpty=cols.at(-1)<2&&/*leaving{*/[...host.children].some(n=>n.matches('[data-route-split-empty]')&&!isLeaving(n))/*}else{*/root?.matches(':has(~[data-route-split-empty])')/*}leaving*/;
  const widths=new Map();
  for(let i=0;i<cols.length;i++){
    const spec=/*split-asks{*/routeSplitSpec(stack[i])/*}else{*/routeSplits[stack[i][1]]/*}split-asks*/;
    if(spec&&/*split-reader{*/routeSplitOpen(spec,w,fold)/*}else{*/(fold||w>=spec[1])/*}split-reader*/&&(i===cols.length-1?hasEmpty:cols[i]<cols[i+1]))
      widths.set(i,/*split-resize{*/spec[2]||/*}else{*//*}split-resize*//*split-asks{*/(routeSplitAsks.get(stack[i][0])??spec[0])/*}else{*/spec[0]/*}split-asks*/);
  }
  /*split-resize{*/
  const others=new Map();
  let total=0,detailMin=0;
  for(const min of widths.values())total+=min;
  for(const [i,min]of widths){
    const name=stack[i][1],spec=routeSplits[name];
    detailMin=Math.max(detailMin,spec[1]);
    if(!spec[3])continue;
    others.set(i,total-min);
    const width=routeSplitClamp(/*split-asks{*/routeSplitAsks.get(stack[i][0])??/*}else{*//*}split-asks*/routeSplitLoadW(name,spec[0]),spec,w,total-min);
    widths.set(i,width);
    total+=width-min;
  }
  /*}else{*//*}split-resize*/
  /*split-fit{*/let room=w-widths.size;
  for(const [i,width]of widths){
    const fit=Math.max(0,Math.min(width,room));
    widths.set(i,fit);
    room+=1-fit;
  }/*}else{*//*}split-fit*/
  let offset=0;
  /*split-resize{*/const activeCols=[];/*}else{*//*}split-resize*/
  for(let i=0;i<stack.length;i++){
    const node=routeSplitNodes.get(stack[i][0]);
    if(!node)continue;
    const isTop=i===cols.length-1,c=cols[i],name=stack[i][1],spec=routeSplits[name];
    /*split-overlay{*//*split-fullscreen{*/if(modal&&isTop){
      const asked=routeSplitAskedModes();
      node.dataset.routeBase=stack.some((v,j)=>j>=modal&&routeSplitKind(v,asked)==='fullscreen')?'fullscreen':'';
    }else delete node.dataset.routeBase;/*}else{*/node.toggleAttribute('data-route-base',!!modal&&isTop);/*}split-fullscreen*/
    if(i>=cols.length){
      routeSplitInert(node,i!==stack.length-1);
      continue;
    }/*}else{*//*}split-overlay*/
    if(isTop&&spec&&(fold||w>=spec[1]))routeSplitCandidate=node;
    node.dataset.routeCol=String(c);
    const colW=widths.get(i),list=colW!==undefined;
    if(list||!modal&&isTop&&hasEmpty&&/*split-asks{*/routeSplitSpec(stack[i])/*}else{*/spec/*}split-asks*/){
      node.dataset.routeList=String(spec[0]);
      node.dataset.routeMin=String(spec[1]);
    }else{
      delete node.dataset.routeList;
      delete node.dataset.routeMin;
    }
    const folded=list&&fold&&cols.at(-1)+widths.has(cols.length-1)>=2&&c===0;
    if(folded)node.dataset.routeSplitFoldHide='';
    else delete node.dataset.routeSplitFoldHide;
    /*split-resize{*/if(isTop&&!list&&offset&&!fold)node.dataset.routeSplitDetail=String(detailMin);
    else if(isTop||list)delete node.dataset.routeSplitDetail;
    /*}else{*//*}split-resize*/
    if(list){
      routeSplitSize(node,offset,colW);
      offset+=colW;
      /*split-resize{*/if(!modal&&spec[3]/*split-asks{*/&&routeSplitAsks.get(stack[i][0])===undefined/*}else{*//*}split-asks*/)activeCols.push({visit:stack[i][0],name,spec,curW:colW,otherSum:others.get(i),endOffset:offset});/*}else{*//*}split-resize*/
      if(!folded)routeSplitPanes.push(node);
    }else if(isTop)routeSplitSize(node,offset);
    routeSplitInert(node,!!modal||folded||!list&&!isTop);
  }
  /*split-overlay{*/if(hasEmpty){
    for(const node of host.children){
      if(node.matches('[data-route-split-empty]'))routeSplitInert(node,!!modal);
    }
  }/*}else{*//*}split-overlay*/
  if(hasEmpty)routeSplitSize(host,offset);
  routeSplitShown=routeSplitPanes.length>0;
  /*split-resize{*/routeSplitSyncRail(host,activeCols,w,fold);/*}else{*//*}split-resize*/
}
/*split-listen-fold{*/routeFoldMedia.addEventListener('change',/*split-watch{*/routeSplitChanged/*}else{*/routeSplitDeclCommit/*}split-watch*/);/*}else{*//*}split-listen-fold*//*}else{*//*}split-decl*/
