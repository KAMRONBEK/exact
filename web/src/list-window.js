const windowLists=/*continued{*//*reach{*/regionState.windows||/*}else{*//*}reach*//*}else{*//*}continued*/new WeakMap();/*window-kept{*/const windowHeights=new Map();/*}else{*//*}window-kept*/
function windowRows(node,row){
  const rows=row.children,pitch=row.windowPitch;
  /*restores{*//*patch-items{*/if(restoringWindow){for(const [i,slot]of node._bakedSlots??[])windowPatchItem(slot,/*widgets{*/windowPlaced(rows,i,row.windowWidget)/*}else{*/rows[i]/*}widgets*/);return;}/*}else{*/if(restoringWindow)return;/*}patch-items*//*}else{*//*}restores*/let state=windowLists.get(node);
  if(!state){
    const rail=/*baked{*/node.firstElementChild||/*}else{*//*}baked*/node.appendChild(document.createElement('div'));
    /*baked{*/if(!rail.style.position)/*}else{*//*}baked*/rail.style.cssText='position:relative;overflow-anchor:none;flex:none';
    rail.dataset.k='window-rail';
    rail._windowRail=true;
    /*sections{*/if(row.sectionTop!=null)rail.style.setProperty('--exact-section-top',row.sectionTop+'px');/*}else{*//*}sections*/
    const abort=new AbortController(),signal=abort.signal;
    const port=/*either-port{*/row.windowDocument?document.scrollingElement:node/*}else{*//*document-port{*/document.scrollingElement/*}else{*/node/*}document-port*//*}either-port*/;
    const scrollTarget=/*either-port{*/port===node?node:document/*}else{*//*document-port{*/document/*}else{*/node/*}document-port*//*}either-port*/;
    const run=()=>{
      state.frame=0;
      /*window-kept{*/const i=state.indexed;/*}else{*//*}window-kept*/windowBand(node,state);/*window-kept{*/i!==state.indexed&&retryScroll();/*}else{*//*}window-kept*/
      /*end{*/node._edgeQueue?.();/*}else{*//*}end*//*start{*/node._startQueue?.();/*}else{*//*}start*//*scroll{*/if(state.scrollPending){state.scrollPending=false;state.reportScroll?.(windowScrollEvent(state));}/*}else{*//*}scroll*/
    };
    const queue=()=>{if(!state.frame)state.frame=requestAnimationFrame(run);};
    const onScroll=event=>{
      state.scrollTime=event.timeStamp;
      // Only a scroll can demand a new band before paint. Replacing slots
      // during ResizeObserver delivery can invalidate that same delivery.
      const y=port===node?port.scrollTop/*padded{*/-(state.inset??0)/*}else{*//*}padded*/:scrollY;
      const h=port.clientHeight||innerHeight;
      if(h&&state.rows&&Math.abs(y-state.offset)>h*0.35){
        if(state.frame){cancelAnimationFrame(state.frame);state.frame=0;}
        run();
        return;
      }
      queue();
    };
    state={rail,node,port,pitch,/*widgets{*/widget:row.windowWidget,/*}else{*//*}widgets*//*sections{*/sectionInset:row.sectionInset||0,/*}else{*//*}sections*/slots:/*staged{*/node._bakedSlots||/*}else{*//*}staged*/new Map(),keys:new Map(),first:0,end:0,offset:0,lead:1,queue,/*either-items{*/patchItems:row.windowPatch,/*}else{*//*}either-items*//*either-images{*/fetches:row.windowImages,/*}else{*//*}either-images*//*either-rows{*/imageRows:row.windowImageRows,/*}else{*//*}either-rows*//*recycle{*//*either-recycle{*/recycle:row.windowRecycle,/*}else{*//*}either-recycle*/pool:[],/*}else{*//*}recycle*//*padded{*/padded:row.windowPadded,/*}else{*//*}padded*/
      /*proven{*/offsetAt:i=>i*pitch,rowAt:y=>Math.max(0,Math.floor(y/pitch)),/*}else{*//*}proven*//*scroll{*/scrollRecord:row.windowScroll,/*}else{*//*}scroll*//*either-margin{*/edgeMargin:row.windowMargin,/*}else{*//*}either-margin*/
      close(){/*window-kept{*//*either-extent{*/if(state.heights)/*}else{*//*}either-extent*/for(const key of state.heights.keys())if(!state.keys.has(key))state.heights.delete(key);/*}else{*//*}window-kept*//*lazy-scopes{*/for(const s of state.slots.values())if(s._windowScope){scopeRetire(s._windowScope,null);s._windowScope=null;}/*}else{*//*}lazy-scopes*//*recycle{*/state.pool.length=0;/*}else{*//*}recycle*/abort.abort();observer.disconnect();cancelAnimationFrame(state.frame);/*fragments{*/windowFragmentLists.delete(state);/*}else{*//*}fragments*/}
    };
    const observer=new ResizeObserver(/*measured{*/entries=>{if(state.resize/*either-extent{*/?./*}else{*//*}either-extent*/(entries)&&state.rows===state.next)windowBand(node,state,/*fragments{*/undefined,/*}else{*//*}fragments*/true);queue();}/*}else{*/queue/*}measured*/);
    /*either-extent{*/if(row.windowEstimate)/*}else{*//*}either-extent*//*measured{*/measuredWindowExtent(state,observer,/*direct-width{*//*}else{*//*either-port{*/port===node?port:rail/*}else{*//*document-port{*/rail/*}else{*/port/*}document-port*//*}either-port*/,/*}direct-width*/signal,scrollTarget);/*}else{*//*}measured*/
    /*baked{*//*staged{*/if(node._bakedSlots)delete node._bakedSlots;else /*}else{*//*}staged*/windowAdopt(state,rows);/*}else{*//*}baked*/
    windowLists.set(node,state);/*fragments{*/if(row.windowFragment)windowFragmentLists.add(state);/*}else{*//*}fragments*/
    /*work{*/node.windowRowWork={/*}else{*//*}work*//*measured-end{*//*work{*/endMoves:0,/*}else{*//*}work*//*}else{*//*}measured-end*//*work{*/frames:0,reads:0,positions:0,mounted:0,removed:0,patches:0,prefix:0,measurements:0,discovered:0,reindexed:0};/*}else{*//*}work*//*fragments{*//*work{*/node.windowRowWork.fragments=0;/*}else{*//*}work*//*}else{*//*}fragments*//*fragment-children{*//*work{*/node.windowRowWork.fragmentNodes=0;/*}else{*//*}work*//*}else{*//*}fragment-children*/
    scrollTarget.addEventListener('scroll',/*scroll-events{*/event=>{/*either-extent{*/if(state.observer)/*}else{*//*}either-extent*//*measured-end{*//*either-extent{*/{/*}else{*//*}either-extent*/const s=state,y=port.scrollTop,d=y-(s.y||0);s.y=y;if(d&&s.total&&node._edgeQueue){/*work{*/node.windowRowWork.endMoves++;/*}else{*//*}work*/let a=s.scrolling&&s.a;if(!a){const x=/*either-port{*/(port===node?y:-rail.getBoundingClientRect().top)/*}else{*//*document-port{*/-rail.getBoundingClientRect().top/*}else{*/y/*}document-port*//*}either-port*//*padded{*/-(state.inset??0)/*}else{*//*}padded*/-d;a=s.a={n:s.total,o:x,x,h:port.clientHeight};}a.o=Math.min(a.o,a.x+=d);}s.scrolling=d<0?-1:1;/*either-extent{*/}/*}else{*//*}either-extent*//*}else{*//*measured{*/state.scrolling=true;/*}else{*//*}measured*//*}measured-end*//*scroll{*/if(row.windowScroll)state.scrollPending=true;/*}else{*//*}scroll*/onScroll(event);/*after-scroll{*/if(state.scrollPending)viewportAfterScroll();/*}else{*//*}after-scroll*/}/*}else{*/onScroll/*}scroll-events*/,{passive:true,signal});
    observer.observe(port);
    /*either-port{*/if(port!==node)observer.observe(rail);/*}else{*//*document-port{*/observer.observe(rail);/*}else{*//*}document-port*//*}either-port*/
    /*pins{*//*either-pins{*/if(row.windowPins){node._windowPins=true;/*}else{*//*}either-pins*/node.addEventListener('focusout',queue,{signal});document.addEventListener('selectionchange',queue,{signal});/*either-pins{*/}/*}else{*//*}either-pins*//*}else{*//*}pins*/
  }
  /*widgets{*/if(state.widget){
    state.rail._windowSize=rows.length;
    if(state.widget==='grid'&&!Object.hasOwn(row.attrs,'aria-rowcount')&&node.getAttribute('aria-rowcount')!==String(rows.length))
      node.setAttribute('aria-rowcount',rows.length);
  }
  /*}else{*//*}widgets*//*resize-pitch{*/state.nextPitch=pitch;if(state.next===rows&&pitch!==state.pitch)state.queue();/*}else{*//*}resize-pitch*//*keep{*/if(row.windowKeep)windowKeep(state,rows,row.windowKeep);/*}else{*//*}keep*/if(state.next===rows)return;
  const before=state.next||[],keys=state.keys,changed=[];
  /*discovers{*/if(!(rows._same&&before._same===rows._same)){/*}else{*//*}discovers*/for(let i=/*pages{*/rows._publish?.(before)??/*}else{*//*}pages*/0;i<rows.length;i++){
    /*work{*/node.windowRowWork.discovered++;/*}else{*//*}work*/
    if(keys.get(rows[i].key)!==i)changed.push(i);
  }
  for(let i=rows.length;i<before.length;i++)changed.push(i);
  for(const i of changed)if(i<before.length)keys.delete(before[i].key);
  for(const i of changed)if(i<rows.length)keys.set(rows[i].key,i);/*discovers{*/}/*}else{*//*}discovers*/
  state.next=rows;
  /*end{*/const len=rows.length;if(!len||keys.get(before.at(-1)?.key)<len-(len<=before.length))state.arm=true;/*}else{*//*}end*//*measured{*/state.markKeys/*either-extent{*/?./*}else{*//*}either-extent*/(changed);/*}else{*//*}measured*//*window-kept{*/if(state.reuse){state.reuse=0;state.revise(rows);}/*}else{*//*}window-kept*/
  state.shorter||=rows.length<before.length;
  /*either-items{*/if(state.patchItems){/*}else{*//*}either-items*//*patch-items{*//*staged{*/if((!state.rows||changed[0]<before.length)/*}else{*/if(changed[0]<before.length/*}staged*/&&state.slots.size)windowPatchBand(state,rows,keys);
  else for(const [i,slot]of state.slots){
    const next=/*widgets{*/windowPlaced(rows,keys.get(slot.dataset.k.slice(2)),state.widget)/*}else{*/rows[keys.get(slot.dataset.k.slice(2))]/*}widgets*/;
    if(next)windowPatchItem(slot,next);
    else windowRemoveSlot(state,i,slot);
  }/*}else{*//*}patch-items*//*either-items{*/}else /*}else{*//*}either-items*//*literal-items{*/if(changed[0]<before.length)for(const [i,slot]of state.slots)
    if(!keys.has(slot.dataset.k.slice(2)))windowRemoveSlot(state,i,slot);/*}else{*//*}literal-items*/
  if(rows.length>=before.length){
    /*either-extent{*/if(state.publish)/*}else{*//*}either-extent*//*measured{*/state.publish(state.offsetAt(rows.length));/*}else{*//*}measured*//*either-extent{*/else /*}else{*//*}either-extent*//*proven{*/state.rail.style.height=(rows.length*pitch)+'px';/*}else{*//*}proven*/
  }
  /*keep{*/if(state.requestPins)windowBand(node,state);/*}else{*//*}keep*/state.queue();/*fragments{*/if(row.windowFragment)windowQueueFragment();/*}else{*//*}fragments*/
}
function windowRemoveSlot(state,i,slot){
  if(!slot)return;
  /*work{*/const work=state.node.windowRowWork;work.positions++;work.removed++;/*}else{*//*}work*/
  /*lazy-scopes{*/if(slot._windowScope){scopeRetire(slot._windowScope,null);slot._windowScope=null;}/*}else{*//*}lazy-scopes*/patch(slot,[]);
  /*measured{*/state.observer?.unobserve(slot);/*}else{*//*}measured*/
  slot.remove();
  state.slots.delete(i);
  /*lazy{*/windowClearStub(state.rows?.[i]);/*}else{*//*}lazy*/
}
/*patch-items{*/function windowPatchBand(state,rows,keys){
  const {rail,slots,first,end,observer}=state;
  const last=Math.min(rows.length,state.rows?end:slots.size);
  const wanted=Array.from({length:Math.max(0,last-first)},(_,i)=>first+i);
  const pinned=/*keeps-baked{*/!state.rows||/*}else{*//*}keeps-baked*/state.pins?.length;
  for(const [i,slot]of slots){
    const index=keys.get(slot.dataset.k.slice(2));
    if(index===undefined)windowRemoveSlot(state,i,slot);
    else if(pinned&&(i<first||i>=end)&&(index<first||index>=last))wanted.push(index);
  }
  if(pinned)wanted.sort((a,b)=>a-b);
  const before=observer&&new Set(slots.values());
  patch(rail,wanted.map(i=>windowSlot(state,i)));
  slots.clear();
  wanted.forEach((i,j)=>{
    const slot=rail.children[j];
    slots.set(i,slot);
    if(before&&!before.delete(slot))observer.observe(slot);
  });
  if(before)for(const slot of before)observer.unobserve(slot);
}
function windowPatchItem(slot,row){
  /*lazy{*/row=windowResolve(slot,row);/*}else{*//*}lazy*/if(slot._windowItem===row)return;
  patch(slot,[row]);
  slot._windowItem=row;
}
/*}else{*//*}patch-items*/function windowOutside(first,end,keepFirst,keepEnd,visit){
  for(let i=end-1;i>=Math.max(first,keepEnd);i--)visit(i);
  for(let i=Math.min(end,keepFirst)-1;i>=first;i--)visit(i);
}
// The patcher compares style text. CSSOM writes reformat the whole attribute.
function windowSlotStyle(top,slot){
  const style='position:absolute;inset-inline:0;top:'+top+'px';
  if(slot&&slot.getAttribute('style')!==style)slot.setAttribute('style',style);
  return style;
}
/*widgets{*/function windowPlaced(rows,i,widget){
  const row=rows[i];
  if(!widget||!row)return row;
  // A retained key can move. Keep generated positions out of the cached item.
  const item=row._w?windowResolve(null,row):row;
  const attrs=widget==='grid'?{'aria-rowindex':i+1,...item.attrs}:
    {'aria-posinset':i+1,'aria-setsize':rows.length,...item.attrs};
  const placed={...item,attrs};
  return row._w?{...row,_r:placed}:placed;
}
/*}else{*//*}widgets*/function windowSlot(state,i){
  const row=/*widgets{*/windowPlaced(state.next,i,state.widget)/*}else{*/state.next[i]/*}widgets*/;
  return {tag:'div',key:'w:'+row.key,attrs:{/*widgets{*/
    ...(state.widget?{role:'none','data-window-pos':i+1}:{/*}else{*//*}widgets*//*sections{*/
    ...(state.node.hasAttribute('data-exact-list-style')?{'data-section-pos':i+1}:{/*}else{*//*}sections*/role:'listitem','aria-posinset':i+1,'aria-setsize':state.next.length/*sections{*/})/*}else{*//*}sections*//*widgets{*/})/*}else{*//*}widgets*/,
    style:windowSlotStyle(state.offsetAt(i))},/*either-items{*/...(state.patchItems?{/*}else{*//*}either-items*//*patch-items{*/windowItem:row/*}else{*//*}patch-items*//*either-items{*/}:{/*}else{*//*}either-items*//*literal-items{*/children:[/*lazy{*/windowResolve(null,row)/*}else{*/row/*}lazy*/]/*}else{*//*}literal-items*//*either-items{*/})/*}else{*//*}either-items*/};
}
function windowBand(node,state/*fragments{*/,landing/*}else{*//*}fragments*//*measured{*/,placing/*}else{*//*}measured*/){
  const {rail,port,slots,next:rows,rowAt,offsetAt}=state;
  if(!node.isConnected/*keep{*/&&!state.requestPins/*}else{*//*}keep*/)return;
  const height=/*saves-height{*/state.height=/*}else{*//*}saves-height*/port.clientHeight;/*either-port{*/const rect=port===node?null:rail.getBoundingClientRect();/*}else{*//*document-port{*/const rect=rail.getBoundingClientRect();/*}else{*//*}document-port*//*}either-port*//*padded{*/state.inset=state.padded?parseFloat(getComputedStyle(node).paddingTop)||0:0;/*}else{*//*}padded*/
  let actual=/*padded{*/(/*}else{*//*}padded*//*either-port{*/rect?-rect.top:port.scrollTop/*}else{*//*document-port{*/-rect.top/*}else{*/port.scrollTop/*}document-port*//*}either-port*//*padded{*/)-(state.inset??0)/*}else{*//*}padded*/;
  /*work{*/const windowWork=node.windowRowWork;windowWork.frames++;windowWork.reads+=2;/*}else{*//*}work*/
  if(!height/*keep{*/&&!state.requestPins/*}else{*//*}keep*//*either-port{*/||rect&&!rect.width&&!rect.height/*}else{*//*document-port{*/||!rect.width&&!rect.height/*}else{*//*}document-port*//*}either-port*/)return;
  /*measured-end{*/state.scrolling??(state.y=port.scrollTop);if(!placing/*fragments{*/&&landing===undefined/*}else{*//*}fragments*/&&state.a){/*work{*/windowWork.endObservations=(windowWork.endObservations??0)+1;/*}else{*//*}work*/if(state.a.h!==height)state.a=null;}/*}else{*//*}measured-end*/const previous=state.rows;
  let offset=actual,changed=previous!==rows;
  /*window-kept{*/if(state.savedPixel!==undefined&&(changed||state.savedPixel!==port.scrollTop))state.savedPixel=undefined;/*}else{*//*}window-kept*/
  const at=rowAt(actual),key=previous?.[at]?.key;
  const top=offsetAt(at);
  /*measured{*/changed=state.revise/*either-extent{*/?./*}else{*//*}either-extent*/(rows,key,actual-top,actual)||changed;/*}else{*//*}measured*/
  if(changed&&key!==undefined&&/*either-port{*/(port===node?actual>0:actual>=0&&port.scrollTop>0)/*}else{*//*document-port{*/actual>=0&&port.scrollTop>0/*}else{*/actual>0/*}document-port*//*}either-port*/){
    /*window-kept{*/if(state.savedPixel===undefined){offset=windowOffset(state,key,offset-top)??offset;}/*}else{*//*recorded{*/offset=windowOffset(state,key,offset-top,rows)??offset;/*}else{*/const i=state.keys.get(key)??-1;
if(i>=0)offset+=offsetAt(i)-top;/*}recorded*//*}window-kept*/
  }
  /*measured{*/offset=state.restore/*either-extent{*/?./*}else{*//*}either-extent*/(offset,actual-top,placing)/*either-extent{*/??offset/*}else{*//*}either-extent*/;if(placing){if(changed)for(const [i,slot]of slots){/*work{*/windowWork.positions++;/*}else{*//*}work*/windowSlotStyle(offsetAt(i),slot);}if(offset!==actual)/*either-extent{*/{if(state.move)/*}else{*//*}either-extent*/state.move(offset);/*either-extent{*/else /*list.scroll-to*/}/*}else{*//*}either-extent*/return;}/*}else{*//*}measured*/
  if(state.shorter){
    state.shorter=false;
    /*either-extent{*/if(state.publish)/*}else{*//*}either-extent*//*measured{*/state.publish(offsetAt(rows.length),true);/*}else{*//*}measured*//*either-extent{*/else /*}else{*//*}either-extent*//*proven{*/rail.style.height=offsetAt(rows.length)+'px';/*}else{*//*}proven*/
    if(!state.keys.has(key))offset=actual=/*padded{*/(/*}else{*//*}padded*//*either-port{*/port===node?port.scrollTop:-rail.getBoundingClientRect().top/*}else{*//*document-port{*/-rail.getBoundingClientRect().top/*}else{*/port.scrollTop/*}document-port*//*}either-port*//*padded{*/)-(state.inset??0)/*}else{*//*}padded*/;
  }
  /*fragments{*/if(landing!==undefined)offset=offsetAt(landing);/*}else{*//*}fragments*/const start=rowAt(offset),bottom=offset+height,last=rowAt(bottom);
  const delta=offset-state.offset;
  if(!start)state.lead=1;
  else if(start!==state.start&&delta)state.lead=Math.sign(delta);
  // Pitch-scaled velocity-adaptive leading overscan (`LLP 1250.003` D3): small dense rows
  // (e.g. 64 px crypto) expand up to 1.25x viewport during fast wheel bursts while tall rich
  // rows (200+ px) cap at <= 4 extra rows so rAF CPU stays tight.
  const pitch=Math.max(1,state.pitch);
  const absDelta=Math.abs(delta);
  // One jump needs only the new visible band. A second movement in
  // the same direction within three 60 Hz frames can need more rows.
  const moving=!changed&&state.scrollTime!==undefined&&absDelta>height*0.18&&absDelta<height*2.5;
  const fast=moving&&state.lastDelta*delta>0&&state.scrollTime-state.lastTime<=50;
  if(changed||delta){
    state.lastDelta=moving?delta:0;
    state.lastTime=state.scrollTime;
  }
  state.scrollTime=undefined;
  const maxExtra=pitch<100?Math.ceil((height*1.25)/pitch):Math.min(4,Math.ceil(height/pitch));
  const extra=fast?Math.min(maxExtra,Math.max(2,Math.ceil(absDelta*1.5/pitch))):1;
  let first=Math.min(rows.length,Math.max(0,start-1-(state.lead<0?extra:0)));
  let end=Math.min(rows.length,Math.max(first,last+(offsetAt(last)<bottom)+1+(state.lead>0?extra:0)));
  /*measured{*/while(first&&state.empty?.(first-1))first--;
  while(end<rows.length&&state.empty?.(end))end++;
  /*}else{*//*}measured*/state.offset=offset;
  state.start=start;
  /*window-kept{*/// The last band records the row before route placement can clamp the port.
  /*either-extent{*/if(state.heights)/*}else{*//*}either-extent*/state.leading=offset>0/*either-kept-port{*/&&(port===node||scrollY>0)/*}else{*//*document-kept-port{*/&&scrollY>0/*}else{*//*}document-kept-port*//*}either-kept-port*/&&rows[start]?[rows[start].key,offset-offsetAt(start),offset/*padded{*/+(state.inset??0)/*}else{*//*}padded*//*either-kept-port{*/,port===node?undefined:scrollY+offset-actual/*}else{*//*document-kept-port{*/,scrollY+offset-actual/*}else{*//*}document-kept-port*//*}either-kept-port*/]:null;
  /*}else{*//*}window-kept*//*pinned{*/const pins=[]/*pins{*/,/*}else{*/;/*}pins*//*}else{*//*}pinned*//*pins{*/selection=document.getSelection();/*either-pins{*/if(node._windowPins)/*}else{*//*}either-pins*/for(let target of [document.activeElement,selection?.isCollapsed?null:selection?.anchorNode,selection?.isCollapsed?null:selection?.focusNode]){while(target&&target.parentElement!==rail)target=target.parentElement;if(!target)continue;let i=Number(/*sections{*/target.dataset.sectionPos??/*}else{*//*}sections*//*widgets{*/target.dataset.windowPos??/*}else{*//*}widgets*/target.getAttribute('aria-posinset'))-1;const key=target.firstElementChild?.dataset.k;if(changed&&rows[i]?.key!==key)i=state.keys.get(key)??-1;if(i>=0&&(i<first||i>=end)&&!pins.includes(i))pins.push(i);}/*}else{*//*}pins*//*margin{*//*either-margin{*/if(state.edgeMargin)/*}else{*//*}either-margin*/windowEdgePins(state,first,end,offset,height,pins);/*}else{*//*}margin*//*keep{*/for(const i of state.authoredPins||[])if((i<first||i>=end)&&!pins.includes(i))pins.push(i);state.requestPins=false;/*}else{*//*}keep*/
  /*measured{*//*either-extent{*/if(state.revise)/*}else{*//*}either-extent*/state.publish(offsetAt(rows.length));/*}else{*//*}measured*/
  if(!changed&&first===state.first&&end===state.end/*pinned{*/&&pins.join()===state.pins?.join()/*}else{*//*}pinned*//*measured{*/&&/*fragments{*/(landing!==undefined||/*}else{*//*}fragments*/offset===actual/*fragments{*/)/*}else{*//*}fragments*//*}else{*//*}measured*/)return;
  const leave=i=>{
    /*pinned{*/if(pins.includes(i))return;/*}else{*//*}pinned*/
    /*recycle{*/const s=slots.get(i);if(s&&/*either-recycle{*/state.recycle&&/*}else{*//*}either-recycle*/s.firstElementChild){/*work{*/const work=state.node.windowRowWork;work.positions++;work.removed++;/*}else{*//*}work*//*lazy-scopes{*/if(s._windowScope){scopeRetire(s._windowScope,null);s._windowScope=null;}/*}else{*//*}lazy-scopes*//*measured{*/state.observer?.unobserve(s);/*}else{*//*}measured*/s.remove();slots.delete(i);s._windowItem=null;windowClearStub(state.rows?.[i]);state.pool.push(s);}else windowRemoveSlot(state,i,s);/*}else{*/windowRemoveSlot(state,i,slots.get(i));/*}recycle*/
  };
  if(changed){
    const wanted=Array.from({length:end-first},(_,i)=>first+i)/*pinned{*/.concat(pins).sort((a,b)=>a-b)/*}else{*//*}pinned*/;
    patch(rail,wanted.map(i=>windowSlot(state,i)));
    /*measured{*/for(const slot of slots.values())if(slot.parentElement!==rail)state.observer?.unobserve(slot);/*}else{*//*}measured*/
    slots.clear();
    wanted.forEach((i,j)=>{
      const slot=rail.children[j];
      slots.set(i,slot);
      /*measured{*/state.observer?.observe(slot);/*}else{*//*}measured*/
    });
    /*work{*/windowWork.positions+=wanted.length;windowWork.patches+=wanted.length;/*}else{*//*}work*/
    state.rows=rows;
  }else{
    windowOutside(state.first,state.end,first,end,leave);
    /*pinned{*/for(const i of state.pins||[])if(i<first||i>=end)leave(i);/*}else{*//*}pinned*/
    /*enters{*/const enter=/*}else{*/windowOutside(first,end,state.first,state.end,/*}enters*/i=>{
      /*pinned{*/if(slots.has(i))return;/*}else{*//*}pinned*/
      /*recycle{*/let slot;if(/*either-recycle{*/state.recycle&&/*}else{*//*}either-recycle*/state.pool.length)slot=windowTakePool(state.pool,state,i);else{/*}else{*//*}recycle*/const fragment=document.createDocumentFragment();patch(fragment,[windowSlot(state,i)]);/*recycle{*//*}else{*/const /*}recycle*/slot=fragment.firstElementChild;/*recycle{*/}/*}else{*//*}recycle*/let next=slots.get(i+1)||null;/*leads{*/if(i<first&&!next)next=slots.get(first)||null;/*}else{*//*}leads*/
      /*pinned{*/for(const pin of pins)if(pin>i&&(!next||pin<Number(/*sections{*/next.dataset.sectionPos??/*}else{*//*}sections*//*widgets{*/next.dataset.windowPos??/*}else{*//*}widgets*/next.getAttribute('aria-posinset'))-1))next=slots.get(pin);/*}else{*//*}pinned*/
      rail.insertBefore(slot,next);
      slots.set(i,slot);
      /*work{*/windowWork.positions++;windowWork.mounted++;windowWork.patches++;/*}else{*//*}work*/
      /*measured{*/state.observer?.observe(slot);/*}else{*//*}measured*/
    }/*enters{*/;windowOutside(first,end,state.first,state.end,enter);for(const i of pins)enter(i);/*}else{*/);/*}enters*//*recycle{*/while(state.pool.length>6)patch(state.pool.pop(),[]);/*}else{*//*}recycle*/
    /*retained{*/rail._slots=null;/*}else{*//*}retained*/
  }
  state.first=first;
  state.end=end;
  /*images{*//*either-images{*/if(state.fetches)/*}else{*//*}either-images*/windowImages(state);/*}else{*//*}images*//*pinned{*/state.pins=pins;/*}else{*//*}pinned*/
  if(/*fragments{*/landing===undefined&&/*}else{*//*}fragments*/offset!==actual)/*either-extent{*/{if(state.move)/*}else{*//*}either-extent*//*measured{*/state.move(offset);/*}else{*//*}measured*//*either-extent{*/else /*}else{*//*}either-extent*//*proven{*//*list.scroll-to*//*}else{*//*}proven*//*either-extent{*/}/*}else{*//*}either-extent*/
}
function windowDropTree(node){/*intersection{*//*cold{*/if(!hidden)/*}else{*//*}cold*/node._windowIntersection?.disconnect();/*}else{*//*}intersection*//*lazy-scopes{*/if(node._windowScope){scopeRetire(node._windowScope,null);node._windowScope=null;}/*}else{*//*}lazy-scopes*/
  const state=windowLists.get(node);
  if(state){state.close();windowLists.delete(node);}
  for(const child of node.children??node._slots?.values()??[])windowDropTree(child);
}
r.addEventListener('exact-retire',()=>windowDropTree(r));
