/*stacked{*//*compact{*/const sheetAsked=new WeakMap();
/*}else{*//*}compact*//*}else{*/const sheetShown=new Set();
/*}stacked*//*stacked{*/function sheetPresenters(url){
  const visits=nav.tabs?.flatMap(tab=>tab[1])??nav.stack;
  const ids=visits.map(e=>e[0]).filter(id=>sheetShown.has(id));
  /*sheet-scroll{*/if(traversing)sheetPlaces.delete(routeTop()[0]);
  if(url&&published){
    const live=new Set(ids);
    for(const id of sheetPlaces.keys())if(!live.has(id))sheetPlaces.delete(id);
    const saved=!traversing&&current().scroll;
    if(saved&&live.has(saved.visit)&&saved.visit===published.stack.at(-1)[0])sheetPlaces.set(saved.visit,saved);
  }
  /*}else{*//*}sheet-scroll*/return ids;
}
function restoreSheets(ids){
  // A cold address can have the same ancestors without ever having shown them.
  for(const id of ids)sheetShown.add(id);
  /*sheet-scroll{*/const here=historyEntry().index;
  for(const entry of navigation.entries()){
    if(entry.index>=here)break;
    const state=entry.getState(),saved=state?.scroll;
    if(state?.scope===routeScope&&saved&&sheetShown.has(saved.visit))sheetPlaces.set(saved.visit,saved);
  }
  /*}else{*//*}sheet-scroll*/
}
/*sheet-scroll{*/function restorePresenters(place){
  let waiting=false,first=true;
  for(const [id] of nav.stack){
    const saved=sheetPlaces.get(id);
    if(!saved||!routeSheetBelow(id))continue;
    if(first){
      first=false;
      const [left,top]=saved.window;
      place(window,left,top);
      if(Math.abs(scrollX-left)>=1||Math.abs(scrollY-top)>=1)waiting=true;
    }
    // A presenter's path still names its own visit. Rebasing it would scroll the top sheet.
    for(const [path,left,top] of saved.nodes){
      const box=routeNode(path);
      if(!box&&!left&&!top)continue;
      if(box&&!box.closest('[inert]'))continue;
      if(box)place(box,left,top);
      if(!box||Math.abs(box.scrollLeft-left)>=1||Math.abs(box.scrollTop-top)>=1)waiting=true;
    }
  }
  return waiting;
}
/*}else{*//*}sheet-scroll*/function routeSheetBelow(id){
  const stack=nav.stack;
  for(let i=stack.length-1;i>0;i--){
    if(!routeSheetAt(stack[i],stack[i-1]/*compact{*/,sheetAsked.get(stack[i])??($asksAt)/*}else{*//*}compact*/))break;
    if(stack[i-1][0]===id)return true;
  }
  return false;
}
/*}else{*//*}stacked*/function routeSheetSpec(visit/*compact{*/,asked/*}else{*//*}compact*/){
  const stack=[nav.stack,...(nav.tabs||[]).map(tab=>tab[1])].find(stack=>stack.some(e=>e[0]===visit?.[0]));
  const under=stack?.[stack.findIndex(e=>e[0]===visit[0])-1];
  /*stacked{*/return routeSheetAt(visit,under/*compact{*/,asked/*}else{*//*}compact*/);
}
function routeSheetAt(visit,under/*compact{*/,asked/*}else{*//*}compact*/){
  /*}else{*//*}stacked*/const spec=under&&sheetShown.has(under[0])&&routeSheets['$'+visit[1]];
  return /*compact{*/spec&&spec[3]&&!asked&&!routeCompact()?undefined:/*}else{*//*}compact*/spec;
}
/*under{*/function routeUnder(visit){
  /*stacked{*/if(routeSheetBelow(visit[0]))return true;
  /*}else{*//*}stacked*/return nav.stack.at(-2)?.[0]===visit[0]&&!!routeSheetSpec(routeTop()/*asks{*/,$asksOnTop/*}else{*//*}asks*/);
}
/*}else{*//*}under*//*compact{*//*compact-split{*/function routeCompact(){return routeSplitWidth()<600;}
/*}else{*/const routeCompactMedia=matchMedia('(width < 600px)');
function routeCompact(){return routeCompactMedia.matches;}
routeCompactMedia.addEventListener('change',routeCompactChanged);
/*}compact-split*/function routeCompactChanged(){
  if(nav.stack.some(visit=>routeSheets['$'+visit[1]]?.[3]))turn(()=>{});
}
/*}else{*//*}compact*/function routeSheetWas(node,row){
  return node&&node.localName!==row.tag&&(row.sheet||node.dataset.routeSheet)?node:null;
}
function routeSheetMove(was,node,cursor){
  // If the patch throws later, the next one must not skip the rows above as unchanged.
  for(let n=was.parentNode;n;n=n.parentNode)n._row=n._rows=null;
  const move=(to,child,at)=>to.moveBefore?to.moveBefore(child,at):to.insertBefore(child,at);
  let page=node,contents=[...was.childNodes];
  /*submit{*/// A page that is one field is a form, which its dialog holds.
  const form=contents.find(n=>n.localName==='form');
  if(was.localName==='form'){
    contents=[was];
    for(const name in {...was.dataset})if(name!=='k')delete was.dataset[name];
  }else if(form&&node.localName==='form'){
    page=form;
    contents=[];
    move(was.parentNode,form,was);
  }
  /*}else{*//*}submit*/if(page===node)was.before(node);
  if(cursor===was)cursor=page;
  for(const child of contents)move(node,child,null);
  if(!contents.includes(was))was.remove();
  /*compact{*/page._held=true;
  /*}else{*//*}compact*/return [page,cursor];
}
function routeSheet(visit,row/*limit{*/,limit/*}else{*//*}limit*/){
  /*stacked{*//*compact{*/if(visit)sheetAsked.set(visit,row.attrs.navigationpresentation==='modal');
  /*}else{*//*}compact*//*}else{*//*}stacked*/const spec=routeSheetSpec(visit/*compact{*/,row.attrs.navigationpresentation==='modal'/*}else{*//*}compact*/);
  if(!spec)return row;
  const [stops,width]=spec;
  /*submit{*/if(row.tag==='form'){
    const attrs={style:''};
    for(const name in row.attrs)if(name.startsWith('data-')){
      attrs[name]=row.attrs[name];
      delete row.attrs[name];
    }
    row={key:row.key,attrs,inert:row.inert??row.children[0].inert,children:[row]};
  }
  /*}else{*//*}submit*/const attrs=row.attrs;
  if(stops.length)delete attrs.navigationdetent;
  attrs['data-route-sheet']=visit[0];
  attrs['data-route-modal']=visit[0];
  attrs.navigationpresentation='modal';
  attrs.role='dialog';
  attrs['aria-modal']='true';
  attrs['aria-label']??=visit[1];
  /*placement{*/if(spec[2])attrs['data-sheet-placement']=spec[2];
  /*}else{*//*}placement*/  if(width)attrs['data-sheet-width']=width;
  /*resize{*/if(stops.length>1){
    if(row.text!==undefined){
      row.children=[{tag:'span',key:'text',attrs:{},text:row.text}];
      delete row.text;
    }
    row.children=[{
      tag:'button',key:'resize',attrs:{type:'button','aria-label':'Resize','data-sheet-resize':''},children:[]
    },...row.children];
  }
  /*}else{*//*}resize*/row.tag='dialog';
  row.sheet=stops;
  /*limit{*/if(stops.length)attrs['data-sheet-fit']=stops[0]==='fit-content';
  const words=limit?.split(/\s+/)||stops,left=stops.filter(stop=>words.includes(stop));
  row.left=left.length?left:stops;
  /*}else{*//*}limit*/return row;
}
function routeSheetMount(node,{sheet:stops,attrs/*limit{*/,left/*}else{*//*}limit*/}){
  /*limit{*/if(stops.length&&node.open)routeLimit(node,stops,left);/*}else{*/if(stops.length&&!node.hasAttribute('navigationdetent'))node.setAttribute('navigationdetent',stops[0]);/*}limit*/
  /*stacked{*/const below=node.inert&&routeSheetBelow(attrs['data-route-sheet']);
  /*}else{*//*}stacked*/if(node.inert/*stacked{*/&&!below/*}else{*//*}stacked*/){
    if(node.open)node.close();
    return;
  }
  const heading=node.querySelector('h1,h2,h3,h4,h5,h6,[role=heading]');
  if(heading){
    heading.id||='exact-sheet-'+node.dataset.routeSheet;
    node.setAttribute('aria-labelledby',heading.id);
  }else if(!attrs['aria-labelledby'])node.removeAttribute('aria-labelledby');
  if(node.open)return;
  queueMicrotask(()=>{
    /*stacked{*/if(below){
      if(node.isConnected&&!node.open&&routeSheetBelow(attrs['data-route-sheet'])){
        /*limit{*/if(stops.length)routeLimit(node,stops,left);
        /*}else{*//*}limit*//*compact{*/// A width change can insert a dialog below one already in the top layer.
        const focus=node.getRootNode().activeElement;
        /*}else{*//*}compact*/node.showModal();
        /*compact{*/for(let next=node.nextElementSibling;next;next=next.nextElementSibling){
          if(!next.matches('dialog[data-route-sheet]:modal'))continue;
          next.close();
          next.showModal();
          if(next.contains(focus))focus.focus({preventScroll:true});
        }
        /*}else{*//*}compact*/
      }
      return;
    }
    /*}else{*//*}stacked*//*limit{*/// Contents have a height only once the page is in the document.
    if(stops.length&&node.isConnected&&!node.inert)routeLimit(node,stops,left);
    /*}else{*//*}limit*//*focus-claim{*/if(!node.isConnected||node.inert||node.open)return;
    const held=(/*compact{*/node._held||/*}else{*//*}compact*/r._claim)&&r.getRootNode().activeElement;
    node.showModal();
    if(held&&node.contains(held))held.focus({preventScroll:true});/*}else{*/if(node.isConnected&&!node.inert&&!node.open)node.showModal();/*}focus-claim*/
  });
  if(node._sheet)return;
  node._sheet=true;
  const back=()=>{
    if(node.inert||!node.isConnected)return;
    /*back{*/if(routeBackPress(node))return;
    /*}else{*//*}back*/routeBack(()=>/*page-fade{*/routeSlide(()=>/*}else{*//*}page-fade*/turn(()=>{nav=routeMove('back',nav);})/*page-fade{*/)/*}else{*//*}page-fade*/);
  };
  node.addEventListener('cancel',e=>{
    if(e.defaultPrevented)return;
    e.preventDefault();
    back();
  });
  node.addEventListener('click',e=>{
    if(e.target!==node||e.defaultPrevented)return;
    const box=node.getBoundingClientRect();
    if(e.clientY<box.top||e.clientY>=box.bottom||e.clientX<box.left||e.clientX>=box.right)back();
  });
  /*resize{*/if(stops.length>1)routeResize(node,stops);/*}else{*//*}resize*/
}
/*limit{*/// A sheet whose stop is gone moves to the next taller one, or to the tallest that is left.
function routeLimit(node,stops,left){
  if(node._left?.join()===left.join())return;
  node._left=left;
  const name='navigationdetent',at=node.getAttribute(name)||stops[0];
  const height=stop=>{
    if(stop==='large')return innerHeight;
    if(stop==='medium')return innerHeight/2;
    if(stop.endsWith('%'))return parseFloat(stop)*innerHeight/100;
    if(stop!=='fit-content')return Math.min(stop,innerHeight);
    // A closed dialog has no box to measure, and a drag or a wide card has a height of its own.
    const {open,style}=node,held=style.height;
    node.setAttribute(name,stop);
    node.open=true;
    style.setProperty('height',stop,'important');
    const {height}=node.getBoundingClientRect();
    style.height=held;
    node.open=open;
    return height;
  };
  let next=at;
  if(!left.includes(at)){
    const from=height(at),by=left.map(stop=>[height(stop),stop]).sort((a,b)=>a[0]-b[0]);
    next=(by.find(row=>row[0]>=from)||by.at(-1))[1];
  }
  node.setAttribute(name,next);
  node._offer?.();
}
/*}else{*//*}limit*//*resize{*/function routeResize(node,stops){
  const button=node.querySelector('[data-sheet-resize]');
  let selected=0,drag,dragged;
  const set=i=>node.setAttribute('navigationdetent',stops[i]);
  /*limit{*/node._offer=()=>{
    stops=node._left;
    selected=stops.indexOf(node.getAttribute('navigationdetent'));
    button.hidden=stops.length<2;
    if(drag)node.style.removeProperty('height');
    drag=null;
  };
  /*}else{*//*}limit*/button.addEventListener('click',e=>{
    if(!dragged||!e.detail)set(selected=(selected+1)%stops.length);
  });
  button.onpointerdown=e=>{
    if(!e.isPrimary||e.button!==0)return;
    dragged=false;
    const heights=stops.map((_,i)=>{
      set(i);
      return node.getBoundingClientRect().height;
    });
    set(selected);
    drag={id:e.pointerId,y:e.clientY,heights,height:heights[selected]};
    button.setPointerCapture(e.pointerId);
  };
  button.onpointermove=e=>{
    if(e.pointerId!==drag?.id)return;
    const dy=drag.y-e.clientY;
    if(!dragged&&Math.abs(dy)<4)return;
    dragged=true;
    const h=drag.heights;
    drag.height=Math.max(Math.min(...h),Math.min(Math.max(...h),h[selected]+dy));
    node.style.setProperty('height',drag.height+'px','important');
  };
  button.onpointerup=button.onlostpointercapture=e=>{
    if(e.pointerId!==drag?.id)return;
    if(dragged){
      if(e.type==='pointerup'){
        const distance=i=>Math.abs(drag.heights[i]-drag.height);
        for(let i=0;i<stops.length;i++)if(distance(i)<distance(selected))selected=i;
      }
      node.style.removeProperty('height');
      set(selected);
    }
    drag=null;
  };
}/*}else{*//*}resize*/
