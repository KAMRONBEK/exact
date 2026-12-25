// The index holds measured deviations from the estimate.
function measuredWindowExtent(state,observer,/*direct-width{*//*}else{*/widthTarget,/*}direct-width*/signal,scrollTarget){
  /*resize-pitch{*/let/*}else{*/const/*}resize-pitch*/ {rail,pitch,queue,port,node}=state;
  let rows=[],width,invalid=false,anchor;
  /*window-kept{*/let visit,heights;
  function useVisit(){
    visit=routeTop()[0];
    const key=JSON.stringify([visit,node.dataset.k]);
    state.heights=heights=windowHeights.get(key)??new Map();
    windowHeights.delete(key);
    if(windowHeights.size===32)windowHeights.delete(windowHeights.keys().next().value);
    windowHeights.set(key,heights);
  }
  useVisit();state.reuse=heights.size;
  /*}else{*/const heights=new Map();/*}window-kept*/
  const tree=new Map(),pending=new Map(),dirty=new Set();/*fresh{*/const fresh=new Set();/*}else{*//*}fresh*/
  state.markKeys=positions=>{/*measured-end{*/if(positions.length){state.a=null;state.y=port.scrollTop;}/*}else{*//*}measured-end*/for(const i of positions)dirty.add(i);};
  const reset=()=>{invalid=true;pending.clear();/*measured-end{*/state.a=null;/*}else{*//*}measured-end*/queue();};
  state.resize=entries=>{
    for(const {target:slot,contentRect:{width:next,height}} of entries){
      if(slot===/*direct-width{*//*document-port{*/rail/*}else{*/port/*}document-port*//*}else{*/widthTarget/*}direct-width*/){
        /*window-kept{*/if((heights.width??next)!==next)reset();
        if(!invalid)heights.width=next;
        /*}else{*/if(width!==undefined&&width!==next)reset();/*}window-kept*/
        width=next;
      }else if(slot.parentElement===rail){
        const key=slot.firstElementChild?.dataset.k;
        if(key===undefined||!(height>0||slot.getClientRects().length))continue;
        /*window-image{*/if(waiting){
          waiting.delete(slot);
          // A hidden lazy image may never load.
          if(!height&&[...slot.querySelectorAll('img')].some(img=>!img.complete&&img.getClientRects().length)){
            waiting.add(slot);
            pending.delete(key);
            continue;
          }
        }/*}else{*//*}window-image*/
        pending.set(key,height/*sections{*/-(state.sectionInset&&slot.dataset.sectionPos==='1'?state.sectionInset:0)/*}else{*//*}sections*/);
      }
    }
    return !invalid&&pending.size>0;
  };
  const measure=slot=>{observer.unobserve(slot);observer.observe(slot);};
  /*window-image{*/
  // A load or failure can leave the slot at zero without triggering a resize.
  const waiting=/*either-rows{*/state.imageRows&&/*}else{*//*}either-rows*/new WeakSet();
  if(waiting)for(const type of ['load','error'])rail.addEventListener(type,event=>{
    if(event.target.localName!=='img')return;
    const slot=event.composedPath().find(node=>node.parentElement===rail);
    if(waiting.delete(slot))measure(slot);
  },{capture:true,signal});
  /*}else{*//*}window-image*/
  const fonts=document.fonts;
  let ready;
  function settle(){
    const pending=fonts.ready;
    if(pending===ready)return;
    ready=pending;
    ready.then(()=>{if(!signal.aborted)reset();});
  }
  fonts.addEventListener('loading',settle,{signal});
  if(fonts.status==='loading')settle();
  /*sections{*/
  // Cache the height without the inset so a key can move through the first position.
  const size=(i,h)=>h===undefined?pitch:i===0?h+state.sectionInset:h;
  /*}else{*//*}sections*/function adjust(i,from,to){
    const delta=/*sections{*/size(i,to)-size(i,from)/*}else{*/(to??pitch)-(from??pitch)/*}sections*/;
    if(!delta)return false;
    for(i++;i<=state.next.length;i+=i&-i){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      tree.set(i,(tree.get(i)||0)+delta);
    }
    return true;
  }
  function deviationAt(i){
    let y=0;
    for(;i>0;i-=i&-i){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      y+=tree.get(i)||0;
    }
    return y;
  }
  state.offsetAt=i=>i*pitch+deviationAt(Math.min(i,rows.length));
  state.rowAt=y=>{
    let i=0;
    for(let step=2**Math.floor(Math.log2(rows.length||1));step>=1;step/=2){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      const j=i+step,cost=(tree.get(j)||0)+step*pitch;
      if(j<=rows.length&&cost<=y){y-=cost;i=j;}
    }
    return i;
  };
  state.revise=(next,key,d,actual)=>{
    /*resize-pitch{*/if(state.nextPitch&&pitch!==state.nextPitch){pitch=state.pitch=state.nextPitch;invalid=true;}/*}else{*//*}resize-pitch*//*window-kept{*/
    let reuse;
    if(rows!==next&&visit!==routeTop()[0]){
      useVisit();reuse=!invalid&&heights.width===width;
      rows=next;pending.clear();dirty.clear();invalid=true;
    }/*}else{*//*}window-kept*/
    /*window-element{*/
    if(travel){
      if(rows!==next||invalid||anchor||state.pressed||travel.event.defaultPrevented)travel=null;
      else travel.y=actual;
    }
    // Preserve a jump to the old end only for the tail's first measurement.
    // A change of rows, geometry or scroll position cancels the landing.
    if(state.jump||pending.size){
      const atEnd=actual>0&&Math.abs(state.total-actual-state.height)<1;
      if(travel||port!==node||rows!==next||invalid||anchor||state.pressed||!atEnd)state.jump=0;
      else{
        const last=rows.at(-1)?.key;
        if(pending.has(last)&&!state.measured(last))state.jump=actual;
      }
    }
    /*}else{*//*}window-element*/
    const y=(anchor||invalid)&&port.scrollTop;
    if(anchor&&(anchor.k!==key||anchor.y!==y||!state.keys.has(key)))anchor=undefined;
    let changed=invalid;
    if(invalid){
      if(actual>=0&&y>0&&state.keys.has(key))anchor??={k:key,d,y};
      invalid=false;
      tree.clear();/*fresh{*/fresh.clear();/*}else{*//*}fresh*//*window-kept{*/
      heights.width=width;
      // Equal row keys can have different heights in another visit of the same list.
      if(reuse)for(const [k,h] of heights){
        const i=state.keys.get(k);
        if(i!==undefined)adjust(i,undefined,h);
      }else /*}else{*//*}window-kept*/heights.clear();/*measured-end{*/const n=next.length*pitch;if(node._edgeQueue&&actual+state.height<=n)state.publish(n,true);/*}else{*//*}measured-end*/
      state.slots.forEach(measure);
    }
    const before=rows.length,after=next.length;
    for(let i=after+1;i<=before;i++)tree.delete(i);
    let inherited;
    for(let i=before+1;i<=after;i++){
      const left=i-(i&-i);
      if(left>=before)continue;
      inherited??=deviationAt(before);
      const value=inherited-deviationAt(left);
      if(value)tree.set(i,value);
    }
    for(const i of dirty){
      /*work{*/node.windowRowWork.reindexed++;/*}else{*//*}work*/
      const oldKey=rows[i]?.key,newKey=next[i]?.key;
      if(oldKey===newKey)continue;
      adjust(i,heights.get(oldKey),heights.get(newKey));
      if(!state.keys.has(oldKey))/*fresh{*/{/*}else{*//*}fresh*/heights.delete(oldKey);/*fresh{*/fresh.delete(oldKey);}/*}else{*//*}fresh*/
    }
    /*window-kept{*/state.indexed=/*}else{*//*}window-kept*/rows=next;
    dirty.clear();
    for(const [key,height] of pending){
      const i=state.keys.get(key);
      if(i===undefined)continue;
      /*work{*/node.windowRowWork.measurements++;/*}else{*//*}work*/
      changed=adjust(i,heights.get(key),height)||changed;
      heights.set(key,height);/*fresh{*/fresh.add(key);/*}else{*//*}fresh*/
    }
    pending.clear();
    return changed;
  };
  state.restore=(offset,d,placing)=>{
    /*work{*/node.windowRowWork.resetChecks=(node.windowRowWork.resetChecks??0)+1;/*}else{*//*}work*/
    /*window-element{*/
    if(travel){
      // A correction during the browser's animation can stop it mid-list.
      if(placing||!travel.done)return travel.y;
      const end=travel.event.key==='End';
      travel=null;
      return end?Math.max(0,Math.ceil(state.offsetAt(rows.length)-state.height)):0;
    }
    if(state.jump){
      // Placement moves the slots. Only the frame can extend the rail.
      const y=state.jump;
      if(!placing)state.jump=0;
      const end=state.offsetAt(rows.length)-state.height;
      // Round toward the end. The scroller clamps to its actual limit.
      if(end>y)return placing?y:Math.ceil(end);
    }
    /*}else{*//*}window-element*/
    if(!anchor)return offset;
    const h=heights.get(anchor.k);/*sections{*/
    const extent=size(state.keys.get(anchor.k),h);/*}else{*//*}sections*/
    // Delivery can place slots before the rail can accommodate the restored offset.
    const depth=placing?Math.min(anchor.d,d):anchor.d;
    if(h!==undefined&&!placing)anchor=undefined;
    return offset+Math.min(depth,Math.max(0,/*sections{*/extent/*}else{*/(h??pitch)/*}sections*/-1))-d;
  };
  state.move=offset=>{
    /*work{*/node.windowRowWork.corrections=(node.windowRowWork.corrections??0)+1;/*}else{*//*}work*/
    /*list.scroll-to*/
    // Use the accepted position because the browser can clamp or round the write.
    /*measured-end{*/state.y=port.scrollTop;/*}else{*//*}measured-end*/if(anchor)anchor.y=/*measured-end{*/state.y/*}else{*/port.scrollTop/*}measured-end*/;
  };
  state.measured=key=>/*fresh{*/fresh/*}else{*/heights/*}fresh*/.has(key);
  // Empty rows touching either edge stay mounted so a new image can give them height.
  state.empty=i=>heights.get(rows[i].key)===0;
  /*measured-end{*/state.near=(h,m,c)=>{/*work{*/const work=node.windowRowWork,key=c?'endChecks':'endPins';work[key]=(work[key]??0)+1;/*}else{*//*}work*/const a=state.a;return a?.h===h&&a.n>a.o+h+m&&a.n<=a.x+h+m&&a.n;};/*}else{*//*}measured-end*/state.observer=observer;
  const options={passive:true,signal};
  /*window-element{*/
  let travel;
  if(port===node&&'onscrollend' in node){
    const cancel=()=>{travel=null;};
    node.addEventListener('keydown',event=>{
      if(!event.isTrusted)return;
      cancel();
      if(event.target!==node||event.isComposing||event.defaultPrevented||
        event.metaKey||event.ctrlKey||event.altKey||event.shiftKey)return;
      const forward=event.key==='End'&&node.scrollTop+state.height+1<state.total;
      if(forward||(event.key==='Home'&&node.scrollTop>0))travel={event};
    },options);
    for(const name of ['blur','wheel','pointerdown','touchstart'])node.addEventListener(name,cancel,options);
  }
  /*}else{*//*}window-element*/
  scrollTarget.addEventListener('scrollend',()=>{
    /*window-element{*/if(travel)travel.done=true;/*}else{*//*}window-element*/
    state.scrolling=false;
    queue();
  },options);
  scrollTarget.addEventListener('pointerdown',()=>{anchor=undefined;state.pressed=true;},options);
  /*pins{*/node.addEventListener('focusin',()=>{anchor=undefined;},{signal});/*}else{*//*}pins*/
  for(const name of ['pointerup','pointercancel','dragend'])addEventListener(name,()=>{
    if(state.pressed){state.pressed=false;queue();}
  },options);
  state.publish=(total,force)=>{
    const before=state.total;
    if(!force&&total<before&&(state.scrolling||state.pressed))return;
    if(total!==before){
      state.total=total;
      rail.style.height=total+'px';
    }
  };
}
