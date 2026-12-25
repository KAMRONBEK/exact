let routeSplitPane, routeSplitShown=false, routeSplitProject/*split-inert{*/, routeSplitAuthored=false/*}else{*//*}split-inert*/;
/*split-decl{*/const routeSplitNodes=new Map(),routeSplitPanes=[];let routeSplitHostEl=null,routeSplitMeasuredW=null,routeSplitRo=null;
function routeSplitObserve(host){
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
/*split-watch{*//*split-reader{*/function routeSplitStart(){
  const stack=/*split-tabs{*/(published&&routeTab(published.tabs,nav.tab)?.[1])??/*}else{*//*}split-tabs*/nav.stack;
  for(const [id]of stack){
    const pane=r.querySelector('[data-exact-visit="'+id+'"]');
    if(pane)return routeSplitObserve(pane.parentElement);
  }
  const top=r.querySelector('[data-exact-visit][data-route-top=true]');
  routeSplitObserve(top?.parentElement??r.querySelector('[data-exact-visit]')?.parentElement??r);
}
function routeSplitFold(){return /*split-fold{*/routeFoldMedia.matches/*}else{*/false/*}split-fold*/;}
function routeSplitOpen(spec,w=routeSplitWidth(),fold=routeSplitFold()){return !!spec&&(fold||w>=spec[1]);}
function routeSplitChanged(){
  if(!platformSample()&&!hidden)routeSplitDeclCommit();
}
/*}else{*/let routeSplitRevision=0;
function routeSplitVisible(visit){
  if(!routeSplits[visit[1]]||!nav.stack.includes(visit))return false;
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
  routeSplitUserW.set(name,w);
  try{localStorage.setItem(routeSplitStorageKey(name),String(Math.round(w)));}catch{}
  routeSplitDeclCommit();
}
function routeSplitRestore(node){
  const kept=routeSplitKept.get(node);
  if(kept)for(const [name,value]of kept)splitStyle(node).setProperty(name,value);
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
    let sep=Array.from(routeSplitRail.children).find(n=>n.dataset.routeSplitSep===col.name);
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
        const onMove=ev=>resize(startW+sign*(ev.clientX-startX));
        const onUp=ev=>{
          sep.releasePointerCapture?.(ev.pointerId);
          sep.removeEventListener('pointermove',onMove);
          sep.removeEventListener('pointerup',onUp);
          sep.removeEventListener('pointercancel',onUp);
        };
        sep.addEventListener('pointermove',onMove);
        sep.addEventListener('pointerup',onUp);
        sep.addEventListener('pointercancel',onUp);
      });
      sep.addEventListener('keydown',e=>{
        const step=(e.shiftKey?64:16)*direction();
        let next;
        if(e.key==='ArrowLeft')next=sep._curW-step;
        else if(e.key==='ArrowRight')next=sep._curW+step;
        else if(e.key==='Home')next=col.spec[2];
        else if(e.key==='End')next=col.spec[3];
        else if(e.key==='Enter')next=col.spec[0];
        else return;
        e.preventDefault();
        resize(next);
      });
      sep.addEventListener('dblclick',()=>resize(col.spec[0]));
      routeSplitRail.appendChild(sep);
    }
    sep._curW=col.curW;
    sep._otherSum=col.otherSum;
    sep.setAttribute('aria-valuemin',String(col.spec[2]));
    sep.setAttribute('aria-valuemax',String(Math.max(col.spec[2],Math.min(col.spec[3],w-col.otherSum-240))));
    sep.setAttribute('aria-valuenow',String(Math.round(col.curW)));
    sep.style.insetInlineStart=col.endOffset+'px';
  }
  for(const sep of stale)sep.remove();
}/*}else{*//*}split-resize*/
/*}else{*//*}split-decl*/
/*split-modal{*/const routeSplitModals=new Map();let routeSplitBlocked=false;
function routeSplitModal(){
  const selected=new Set(nav.stack.slice(1).map(visit=>String(visit[0])));
  let blocked=false;
  for(const [node,visit]of routeSplitModals){
    if(!node.isConnected)routeSplitModals.delete(node);
    else if(selected.has(visit))blocked=true;
  }
  if(!blocked){
    for(let i=1;i<nav.stack.length;i++){
      const pr=routeRows.find(r=>r.name===nav.stack[i][1])?.presentation;
      if(pr==='sheet'||pr==='fullscreen'||(pr==='modalOnCompact'&&/*split-decl{*/routeSplitWidth()<600/*}else{*/typeof matchMedia==='function'&&matchMedia('(max-width:599px)').matches/*}split-decl*/)){blocked=true;break;}
    }
  }
  return blocked;
}
/*}else{*//*}split-modal*/
/*split-reading{*/let routeSplitMeasuring=false;/*}else{*//*}split-reading*/
/*split-position{*/let routeSplitActive,routeSplitRetained;
function routeSplitKeep(pane){
  routeSplitRetained=pane===routeSplitActive?pane:undefined;
  routeSplitActive=pane;
}
/*}else{*//*}split-position*/
/*split-bound{*/function routeWidth(value){
  const n=Number(value);
  return n>0&&Number.isFinite(n)?n:0;
}
/*}else{*//*}split-bound*/function routeSplitRemember(node,row){
  /*split-modal{*/const modal=row.attrs['data-route-modal'];
  if(modal!==undefined)routeSplitModals.set(node,modal);/*}else{*//*}split-modal*/
  /*split-decl{*/const visit=row.attrs['data-exact-visit'];
  if(visit!==undefined)routeSplitNodes.set(Number(visit),node);/*}else{*//*}split-decl*/
  /*split-reading{*/if(routeSplitMeasuring)$work.splitRows=($work.splitRows||0)+1;/*}else{*//*}split-reading*/
  if(row.split){
    routeSplitPane=node;
    routeSplitProject=row.splitProject;
    /*split-inert{*/routeSplitAuthored=row.attrs.inert==='';/*}else{*//*}split-inert*/
  }else if(routeSplitPane===node){
    routeSplitPane=undefined;
    /*split-inert{*/routeSplitAuthored=false;/*}else{*//*}split-inert*/
  }
}
function routeSplitInert(pane,next){
  /*split-inert{*/next=next||routeSplitAuthored;/*}else{*//*}split-inert*/
  if(pane.inert===next)return;
  if(next){
    const active=/*split-embed{*/r.getRootNode()/*}else{*/document/*}split-embed*/.activeElement;
    if(active&&pane.contains(active))active.blur?.();
  }
  pane.inert=next;
  routeSettleInput(pane);
  /*split-control{*/if(next)controlInside(pane,controlEnd);/*}else{*//*}split-control*/
}
function routeSplitCommit(){
  /*split-decl{*/routeSplitDeclCommit();/*}else{*//*}split-decl*/
  const pane=routeSplitPane;
  /*split-modal{*/const modal=routeSplitModal();/*}else{*//*}split-modal*/
  if(!pane?.isConnected){
    routeSplitPane=routeSplitProject=undefined;
    /*split-decl{*/routeSplitShown=routeSplitPanes.length>0;/*}else{*/routeSplitShown=false;/*}split-decl*/
    /*split-position{*/routeSplitKeep(undefined);/*}else{*//*}split-position*/
    return;
  }
  const top=pane.dataset.routeTop==='true';
  /*split-bound{*/const width=pane.dataset.routeWidth;
  if(width&&pane.parentElement.style.getPropertyValue('--route-width')!==width+'px')
    pane.parentElement.style.setProperty('--route-width',width+'px');
  /*}else{*//*}split-bound*/routeSplitShown=top||/*split-bound{*/!!width||/*}else{*//*}split-bound*/routeSplitMedia.matches;
  /*split-position{*/routeSplitKeep(routeSplitShown?pane:undefined);/*}else{*//*}split-position*/
  /*split-modal{*/routeSplitBlocked=!top&&modal;/*}else{*//*}split-modal*/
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
  if(!pane?.isConnected||pane.dataset.routeTop==='true'||/*split-bound{*/pane.dataset.routeWidth||/*}else{*//*}split-bound*/matches===routeSplitShown)return;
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
/*split-decl{*/function routeSplitDeclCommit(){
  routeSplitPanes.length=0;
  const stack=nav.stack;
  for(const [id,node]of routeSplitNodes)if(!node.isConnected)routeSplitNodes.delete(id);
  const root=routeSplitNodes.get(stack.find(([id])=>routeSplitNodes.has(id))?.[0]),host=root?.parentElement??r;
  /*split-tabs{*/const current=new Set(stack.map(([id])=>id));
  for(const [id,node]of routeSplitNodes)if(node.dataset.routeTop==='false'&&!current.has(id)){
    delete node.dataset.routeList;
    delete node.dataset.routeMin;
    routeSplitInert(node,true);
  }/*}else{*//*}split-tabs*/
  routeSplitObserve(host);
  const w=routeSplitWidth(),fold=/*split-fold{*/routeFoldMedia.matches/*}else{*/false/*}split-fold*/;
  /*split-reader{*/routeSplitPlace(root,host,stack,w,fold);
}
function routeSplitColumns(stack,w,fold){
  /*}else{*//*}split-reader*/const modal=typeof routeSplitModal==='function'&&routeSplitModal();
  const cols=new Array(stack.length).fill(0);
  if(!modal){
    let col=0,prevBase=-1;
    const colOwner=[-1,-1,-1];
    for(let i=0;i<stack.length;i++){
      const rIdx=routeRows.findIndex(x=>x.name===stack[i][1]);
      if(i>0&&rIdx>=0&&prevBase>=0&&col<2){
        const rRow=routeRows[rIdx],prevSpec=routeSplits[routeRows[prevBase]?.name];
        const isDesc=Array.isArray(rRow.anc)&&rRow.anc.includes(prevBase);
        if(prevSpec&&isDesc&&/*split-reader{*/routeSplitOpen(prevSpec,w,fold)/*}else{*/(fold||w>=prevSpec[1])/*}split-reader*/&&colOwner[col]===prevBase)col++;
      }
      cols[i]=col;
      if(colOwner[col]<0)colOwner[col]=rIdx;
      prevBase=rIdx;
    }
  }
  /*split-reader{*/return {cols,modal};
}
function routeSplitVisible(visit){
  if(!routeSplitOpen(routeSplits[visit[1]]))return false;
  const stack=nav.stack,i=stack.findIndex(v=>v[0]===visit[0]);
  if(i<0)return false;
  const {cols}=routeSplitColumns(stack,routeSplitWidth(),routeSplitFold());
  return cols[i]<cols[i+1];
}
function routeSplitPlace(root,host,stack,w,fold){
  const {cols,modal}=routeSplitColumns(stack,w,fold);
  /*}else{*//*}split-reader*/const hasEmpty=!!root?.matches(':has(~[data-route-split-empty])');
  const widths=new Map();
  for(let i=0;i<stack.length;i++){
    const spec=routeSplits[stack[i][1]];
    if(spec&&!modal&&/*split-reader{*/routeSplitOpen(spec,w,fold)/*}else{*/(fold||w>=spec[1])/*}split-reader*/&&(i===stack.length-1?hasEmpty:cols[i]<cols[i+1]))
      widths.set(i,/*split-resize{*/spec[2]||/*}else{*//*}split-resize*/spec[0]);
  }
  /*split-resize{*/
  let total=0,detailMin=0;
  for(const min of widths.values())total+=min;
  for(const [i,min]of widths){
    const name=stack[i][1],spec=routeSplits[name];
    detailMin=Math.max(detailMin,spec[1]);
    if(!spec[3])continue;
    const width=routeSplitClamp(routeSplitLoadW(name,spec[0]),spec,w,total-min);
    widths.set(i,width);
    total+=width-min;
  }
  /*}else{*//*}split-resize*/
  let offset=0;
  /*split-resize{*/const activeCols=[];/*}else{*//*}split-resize*/
  for(let i=0;i<stack.length;i++){
    const node=routeSplitNodes.get(stack[i][0]);
    if(!node)continue;
    const isTop=i===stack.length-1,c=cols[i],name=stack[i][1],spec=routeSplits[name];
    node.dataset.routeCol=String(c);
    const colW=widths.get(i),list=colW!==undefined;
    if(list||isTop&&spec){
      node.dataset.routeList=String(spec[0]);
      node.dataset.routeMin=String(spec[1]);
    }else{
      delete node.dataset.routeList;
      delete node.dataset.routeMin;
    }
    const folded=list&&fold&&cols.at(-1)>=2&&c===0;
    if(folded)node.dataset.routeSplitFoldHide='';
    else delete node.dataset.routeSplitFoldHide;
    /*split-resize{*/if(isTop&&!list&&offset&&!fold)node.dataset.routeSplitDetail=String(detailMin);
    else if(isTop||list)delete node.dataset.routeSplitDetail;
    /*}else{*//*}split-resize*/const style=splitStyle(node);
    if(list){
      style.setProperty('--exact-col-offset',offset+'px');
      style.setProperty('--exact-col-width',colW+'px');
      offset+=colW;
      /*split-resize{*/if(spec[3])activeCols.push({name,spec,curW:colW,otherSum:total-colW,endOffset:offset});/*}else{*//*}split-resize*/
      if(!folded)routeSplitPanes.push(node);
    }else if(isTop)style.setProperty('--exact-detail-offset',offset+'px');
    routeSplitInert(node,folded||!list&&!isTop);
  }
  splitStyle(host)?.setProperty('--exact-detail-offset',offset+'px');
  routeSplitShown=routeSplitPanes.length>0;
  /*split-resize{*/for(const node of [host,...routeSplitNodes.values()]){
    const style=splitStyle(node);
    if(style)routeSplitKept.set(node,['--exact-col-offset','--exact-col-width','--exact-detail-offset'].map(name=>[name,style.getPropertyValue(name)]));
  }
  routeSplitSyncRail(host,activeCols,w,fold);/*}else{*//*}split-resize*/
}
/*split-listen-fold{*/routeFoldMedia.addEventListener('change',/*split-watch{*/routeSplitChanged/*}else{*/routeSplitDeclCommit/*}split-watch*/);/*}else{*//*}split-listen-fold*//*}else{*//*}split-decl*/
