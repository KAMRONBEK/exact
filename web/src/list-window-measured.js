// The index holds measured deviations from the estimate.
function measuredWindowExtent(state,observer,/*direct-width{*//*}else{*/widthTarget,/*}direct-width*/signal,scrollTarget){
  /*resize-pitch{*/let/*}else{*/const/*}resize-pitch*/ {rail,pitch,queue,port,node}=state;
  let rows=[],width,invalid=false,anchor;
  /*height-field{*/
  // Only inspect materialized data. A new key index means a new immutable input.
  let source,tops;
  function offsets(next){
    if(!next._same||!next.length||next.length>65536)return;
    const data=next[0]._w.src,starts=new Float64Array(next.length+1);
    for(let i=0;i<next.length;i++){
      const h=data[i]/*indexed{*/[0]/*}else{*//*}indexed*/?.[state.heightField];
      if(!Number.isSafeInteger(h)||h<=0)return;
      const y=starts[i]+h;
      if(!Number.isSafeInteger(y))return;
      starts[i+1]=y;
    }
    return starts;
  }
  const estimate=i=>tops?tops[i+1]-tops[i]:pitch;
  /*}else{*//*}height-field*/
  /*window-kept{*/let visit,heights;
  /*presented{*/// The page below a modal is not the top visit.
  const owner=()=>(node.closest('[data-route-presenter]')?.inert&&nav.stack.at(-2)||routeTop())[0];
  /*}else{*//*}presented*/function useVisit(){
    visit=/*presented{*/owner()/*}else{*/routeTop()[0]/*}presented*/;
    const key=JSON.stringify([visit,node.dataset.k]);
    state.heights=heights=windowHeights.get(key)??new Map();
    windowHeights.delete(key);
    if(windowHeights.size===32)windowHeights.delete(windowHeights.keys().next().value);
    windowHeights.set(key,heights);
  }
  useVisit();state.reuse=heights.size;
  /*}else{*/const heights=new Map();/*}window-kept*/
  const tree=new Map(),pending=new Map(),dirty=new Set();/*fresh{*/const fresh=new Set();/*}else{*//*}fresh*/
  state.markKeys=positions=>{/*section-gaps{*/rerendered=true;/*}else{*//*}section-gaps*//*measured-end{*/if(positions.length){state.a=null;state.y=port.scrollTop;}/*}else{*//*}measured-end*/for(const i of positions)dirty.add(i);};
  const reset=()=>{invalid=true;/*window-kept{*/state.savedPixel=undefined;/*}else{*//*}window-kept*/pending.clear();/*measured-end{*/state.a=null;/*}else{*//*}measured-end*/queue();};
  state.resize=entries=>{/*shares{*/
    let reflow=false;/*}else{*//*}shares*/
    for(const {target:slot,contentRect:{width:next,height}} of entries){
      if(slot===/*direct-width{*//*document-port{*/rail/*}else{*/port/*}document-port*//*}else{*/widthTarget/*}direct-width*/){
        /*window-kept{*/if((heights.width??next)!==next)reset();
        if(!invalid)heights.width=next;
        /*}else{*/if(width!==undefined&&width!==next)reset();/*}window-kept*/
        width=next;/*shares{*/
        // Lay the pages out again in the frame that has the new width.
        if(state.share){
          if(state.wide!==undefined&&state.wide!==height){reset();reflow=true;}
          state.wide=height;
        }/*}else{*//*}shares*/
      }else if(slot.parentElement===rail/*exact{*/&&!state.exact/*}else{*//*}exact*/){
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
        pending.set(key,height/*sections{*/-(state.sectionInset&&slot.dataset.sectionPos==='1'?state.sectionInset:0)/*}else{*//*}sections*//*section-gaps{*/+closing(key,slot,height)/*}else{*//*}section-gaps*/);
      }
    }
    return /*shares{*/reflow||/*}else{*//*}shares*/!invalid&&pending.size>0;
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
  /*section-gaps{*/
  // Cache the height a section has before another, so that any key can become the last one. The
  // last section has only the bottom margin that its footer chose. `lacks` holds the difference,
  // and what a section with a footer loses together with it.
  const space=bottom=>Math.max(state.sectionGap,bottom);
  /*section-headers{*/
  // Store the height at an ordinary position and the extra space at the opening separately.
  let opening=0;
  function heading(key,slot,height){
    const header=slot.firstElementChild.firstElementChild,inset=state.sectionBare-state.sectionHeader;
    const lack=[0];
    if(height&&header.localName==='header'){
      const top=node=>node.getBoundingClientRect().top;
      lack[1]=(top(header.nextElementSibling)-top(header))*height/slot.getBoundingClientRect().height-state.sectionHeader;
    }else if(height)lack[0]=inset;
    (heights.lacks??=new Map()).set(key,lack);
    return slot.dataset.sectionPos==='1'?-lack[0]:0;
  }
  /*}else{*//*}section-headers*/
  function closing(key,slot,height){
    /*section-headers{*/if(state.sectionHeader>=0)return heading(key,slot,height);/*}else{*//*}section-headers*/
    if(!(state.sectionGap>=0))return 0;
    const lack=[0];
    if(height){
      const section=slot.firstElementChild,footer=section.lastElementChild;
      const bottom=parseFloat(getComputedStyle(section).marginBottom);
      lack[0]=space(bottom)-bottom;
      if(footer.localName==='footer'){
        const end=node=>node.getBoundingClientRect().bottom;
        // The ratio takes out a transform around the list.
        const ratio=height/slot.getBoundingClientRect().height;
        lack[1]=(end(footer)-end(footer.previousElementSibling))*ratio+space(bottom)-space(state.sectionBare);
      }
    }
    (heights.lacks??=new Map()).set(key,lack);
    return slot.hasAttribute('data-section-end')?lack[0]:0;
  }
  const lacking=key=>heights.has(key)&&heights.lacks?.get(key)?.[0]||0;
  function edge(i){
    /*section-headers{*/if(state.sectionHeader>=0)return i?opening:0;/*}else{*//*}section-headers*/
    return i===rows.length?-lacking(rows.at(-1)?.key):0;
  }
  const label=/*section-headers{*/state.sectionHeader>=0?'header':/*}else{*//*}section-headers*/'footer';
  const labelled=({_w:w,_i:i,children},rows)=>w?rows.labelled(w.src[i],w.site):children.some(child=>child.tag===label);
  let rerendered=false;
  /*}else{*//*}section-gaps*//*row-content{*/
  /*section-gaps{*/
  // Each label goes together with the margin that it chose.
  const unlabelled=({attrs,children,...row})=>({...row,attrs:{...attrs,style:attrs.style?.replace(/*section-headers{*/label==='header'?/margin-top:[^;]*/:/*}else{*//*}section-headers*//margin-bottom:[^;]*/,'')},
    children:children?.filter(child=>child.tag!==label)});
  /*}else{*//*}section-gaps*/
  // A height holds only for the content it was measured with, so `heights.seen` keeps both.
  let recheck=new Set();
  function signature(row){
    /*work{*/node.windowRowWork.signatures=(node.windowRowWork.signatures??0)+1;/*}else{*//*}work*/
    // Ignore keys, links, ARIA attributes, test IDs and paint rules such as color. An empty style can disappear.
    const text=JSON.stringify(row,(name,value)=>/^(key|href|aria-.*|data-testid)$/.test(name)?undefined:
      name==='style'&&typeof value==='string'?
        value.split(';').filter(rule=>rule&&!/^(?!--|text-transform)[^:]*(color|opacity|shadow|transform)/.test(rule)).join(';')||undefined:
      value?.windowPitch===undefined?value:{...value,children:value.children.length});
    let hash=text.length;
    for(let i=0;i<text.length;i++)hash=Math.imul(hash,31)+text.charCodeAt(i)|0;
    return hash;
  }
  // The same inputs draw the same content. A row the view already drew is its own input.
  function contentOf(row,known){
    const w=row._w,inputs=/*lazy{*/w?windowInputs(row):/*}else{*//*}lazy*/row;
    if(inputs&&known?.inputs&&(w?cacheEqual(inputs,known.inputs):inputs===known.inputs))return known;
    /*list.preview*/
    return {inputs,signature:signature(row)/*section-gaps{*/,bare:signature(unlabelled(row))/*}else{*//*}section-gaps*/};
  }
  function verify(key,next,rendered){
    const i=state.keys.get(key),known=heights.seen.get(key);
    if(!known||i===undefined){
      heights.seen.delete(key);
      recheck.delete(key);
      return false;
    }
    const content=contentOf(next[i],known),valid=content.signature===known.signature;
    if(valid)known.inputs=content.inputs;
    const slot=state.slots.get(i);
    if(!valid&&slot?.dataset.k==='w:'+key){
      // The row can leave the window before its new height arrives, so check it again until then.
      if(rendered)measure(slot);
      return false;
    }
    recheck.delete(key);
    const height=valid?known.height:undefined,moved=adjust(i,heights.get(key),height);
    if(valid)heights.set(key,height);else{heights.delete(key);/*fresh{*/fresh.delete(key);/*}else{*//*}fresh*/}
    return moved;
  }
  /*}else{*//*}row-content*//*sections{*/
  // Cache the height without the inset so a key can move through the first position.
  /*}else{*//*}sections*//*across{*/
  // The gap follows every item but one that is not displayed, whose size is null.
  /*}else{*//*}across*//*sized{*/const size=(i,h)=>h===undefined?/*height-field{*/estimate(i)/*}else{*/pitch/*}height-field*/:/*across{*/h===null?0:state.gap+(/*}else{*//*}across*//*sections{*/i===0?h+state.sectionInset:/*}else{*//*}sections*/h/*across{*/)/*}else{*//*}across*/;
  /*}else{*//*}sized*//*variable-estimate{*/
  // A changing estimate needs two prefix sums, the measured heights and their count.
  // A row measured at the old estimate counts too.
  const counts=new Map();
  /*}else{*//*}variable-estimate*/function adjust(i,from,to){
    const delta=/*sized{*/size(i,to)-size(i,from)/*}else{*/(to??pitch)-(from??pitch)/*}sized*/;
    /*variable-estimate{*/const count=(to!==undefined)-(from!==undefined);
    if(!delta&&!count)return false;/*}else{*/if(!delta)return false;/*}variable-estimate*/
    for(i++;i<=state.next.length;i+=i&-i){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      /*variable-estimate{*/if(count)counts.set(i,(counts.get(i)||0)+count);
      /*}else{*//*}variable-estimate*/tree.set(i,(tree.get(i)||0)+delta/*variable-estimate{*/+count*pitch/*}else{*//*}variable-estimate*/);
    }
    return !!delta;
  }
  function prefix(tree,i){
    let y=0;
    for(;i>0;i-=i&-i){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      y+=tree.get(i)||0;
    }
    return y;
  }
  function resize(tree,before,after){
    for(let i=after+1;i<=before;i++)tree.delete(i);
    let inherited;
    for(let i=before+1;i<=after;i++){
      const left=i-(i&-i);
      if(left>=before)continue;
      inherited??=prefix(tree,before);
      const value=inherited-prefix(tree,left);
      if(value)tree.set(i,value);
    }
  }
  state.offsetAt=i=>/*height-field{*/(tops?.[i]??i*pitch)/*}else{*/i*pitch/*}height-field*/+prefix(tree,Math.min(i,rows.length))/*variable-estimate{*/-prefix(counts,Math.min(i,rows.length))*pitch/*}else{*//*}variable-estimate*//*section-gaps{*/+edge(i)/*}else{*//*}section-gaps*/;
  state.rowAt=y=>{
    /*section-headers{*/if(state.sectionHeader>=0)y-=opening;/*}else{*//*}section-headers*/
    let i=0;
    for(let step=2**Math.floor(Math.log2(rows.length||1));step>=1;step/=2){
      /*work{*/node.windowRowWork.prefix++;/*}else{*//*}work*/
      const j=i+step,cost=(tree.get(j)||0)+/*height-field{*/(tops?tops[j]-tops[i]-step*pitch:0)+/*}else{*//*}height-field*//*variable-estimate{*/(step-(counts.get(j)||0))/*}else{*/step/*}variable-estimate*/*pitch;
      if(j<=rows.length&&cost<=y){y-=cost;i=j;}
    }
    return i;
  };
  state.revise=(next,key,d,actual)=>{
    /*resize-pitch{*//*across{*/const gap=state.across?parseFloat(getComputedStyle(node).columnGap)||0:0;
    const spaced=!invalid&&gap!==state.gap/*variable-estimate{*/&&!state.exact/*}else{*/&&pitch===state.nextPitch+state.gap/*}variable-estimate*/;
    if(gap!==state.gap){state.gap=gap;invalid=true;}
    /*}else{*//*}across*/const nextPitch=state.nextPitch/*across{*/+gap/*}else{*//*}across*/;
    const resized=nextPitch&&pitch!==nextPitch;
    if(resized){
      pitch=state.pitch=nextPitch;
      /*variable-estimate{*//*exact{*/if(state.exact)invalid=true;/*}else{*//*}exact*//*}else{*/invalid=true;/*}variable-estimate*/
    }
    /*}else{*//*}resize-pitch*//*row-content{*/
    const rendered=rows!==next;/*}else{*//*}row-content*//*window-kept{*/
    let reuse;
    if(rows!==next&&visit!==/*presented{*/owner()/*}else{*/routeTop()[0]/*}presented*/){
      useVisit();reuse=!invalid&&heights.width===width;
      rows=next;pending.clear();dirty.clear();invalid=true;
    }/*}else{*//*}window-kept*/
    /*window-element{*/
    /*end-keys{*//*glides{*/if(state.glide)travel=null;/*}else{*//*}glides*/if(travel){
      if(moved()||invalid||anchor||state.pressed||travel.event.defaultPrevented||performance.now()>travel.late)travel=null;
      else if(node.scrollTop!==travel.from)travel.late=1/0;
    }
    /*}else{*//*}end-keys*/
    // Measuring the tail of a list at its estimated end shows a jump. Rows can arrive before that
    // measurement, so compare with the rail of the rows before this band.
    if(/*end-keys{*/!travel&&/*}else{*//*}end-keys*/!state.jump&&actual>0&&(pending.size||rows!==next)){
      const last=rows.at(-1)?.key,total=rows===next?state.total:state.offsetAt(rows.length);
      // A last row that stays mounted keeps its measurement, so its neighbours show the jump.
      if((state.measured(last)?[...pending.keys()].some(key=>!state.measured(key)):rows!==next||pending.has(last))&&
        Math.abs(total+foot()-state.height-actual)<1){
        aim(rows,rows.length-1);
        state.jump=actual;
      }
    }
    // A browser that snaps has moved to an item by the time the tail is measured.
    if(state.jump&&(/*end-keys{*/travel||/*}else{*//*}end-keys*/port!==node||invalid||anchor||state.pressed||moved()||
      Math.abs(state.jump-actual)>=1/*loose{*/&&!state.marks/*}else{*//*}loose*/))state.jump=0;
    /*}else{*//*}window-element*/
    /*height-field{*/if(state.heightField!==undefined&&source!==next._same){
      source=next._same;
      const starts=offsets(next);
      if(tops||starts)invalid=true;
      tops=starts;
    }
    /*}else{*//*}height-field*/const y=(anchor||invalid)&&port.scrollTop;
    if(anchor&&(anchor.k!==key||anchor.y!==y||!state.keys.has(key)))anchor=undefined;
    let changed=invalid/*variable-estimate{*/||resized/*}else{*//*}variable-estimate*/;
    if(invalid){
      if(/*exact{*/!state.exact&&/*}else{*//*}exact*/actual>=0&&y>0&&state.keys.has(key))anchor??={k:key,d,y};
      invalid=false;
      tree.clear();/*variable-estimate{*/counts.clear();/*}else{*//*}variable-estimate*//*fresh{*/fresh.clear();/*}else{*//*}fresh*//*across{*/
      heights.gap=state.gap;/*}else{*//*}across*//*window-kept{*/
      heights.width=width;/*}else{*//*}window-kept*//*reuses{*/
      // Equal row keys can have different heights in another visit of the same list.
      if(/*across{*/spaced/*window-kept{*/||reuse/*}else{*//*}window-kept*//*}else{*/reuse/*}across*/)for(const [k,h] of heights){
        const i=state.keys.get(k);
        if(i!==undefined)adjust(i,undefined,h);/*across{*/
        else if(spaced)heights.delete(k);/*}else{*//*}across*/
      }else /*}else{*//*}reuses*//*row-content{*/{/*section-gaps{*/heights.lacks?.clear();/*}else{*//*}section-gaps*/heights.seen?.clear();/*}else{*//*}row-content*/heights.clear();/*row-content{*/}/*}else{*//*}row-content*//*measured-end{*/const n=/*height-field{*/tops?.[next.length]??/*}else{*//*}height-field*/next.length*pitch;if(node._edgeQueue&&actual+state.height<=n)state.publish(n,true);/*}else{*//*}measured-end*/
      state.slots.forEach(measure);/*across{*/
      // The tree now holds the new rows.
      if(spaced){rows=next;dirty.clear();}/*}else{*//*}across*/
    }
    const before=rows.length,after=next.length;
    if(before!==after){
      resize(tree,before,after);/*variable-estimate{*/
      resize(counts,before,after);/*}else{*//*}variable-estimate*/
    }
    for(const i of dirty){
      /*work{*/node.windowRowWork.reindexed++;/*}else{*//*}work*/
      const oldKey=rows[i]?.key,newKey=next[i]?.key;
      if(oldKey===newKey)continue;
      adjust(i,heights.get(oldKey),heights.get(newKey));
      if(!state.keys.has(oldKey))/*fresh{*/{/*}else{*//*}fresh*/heights.delete(oldKey)/*section-gaps{*/,heights.lacks?.delete(oldKey)/*}else{*//*}section-gaps*/;/*fresh{*/fresh.delete(oldKey);}/*}else{*//*}fresh*/
    }
    /*window-kept{*/state.indexed=/*}else{*//*}window-kept*/rows=next;
    dirty.clear();/*section-gaps{*/
    // A section out of view is not measured again when a render takes its label away.
    if(rerendered)for(const [key,[,shed]] of heights.lacks??[]){
      const i=state.keys.get(key),height=pending.get(key)??heights.get(key);
      if(shed==null||i===undefined||height===undefined||labelled(next[i],next))continue;
      // The rest is known only while the label alone has changed.
      const known=heights.seen?.get(key);
      if(contentOf(next[i],known).bare!==known?.bare)continue;
      pending.set(key,height-shed);
      heights.lacks.set(key,[/*section-headers{*/state.sectionHeader>=0?state.sectionBare-state.sectionHeader:/*}else{*//*}section-headers*/space(state.sectionBare)-state.sectionBare]);
    }
    rerendered=false;/*}else{*//*}section-gaps*/
    /*row-content{*/if(rendered/*either-items{*/&&(state.patchItems/*section-gaps{*/||state.sectionGap>=0/*}else{*//*}section-gaps*/)/*}else{*//*}either-items*/)recheck=new Set((heights.seen??=new Map()).keys());
    /*}else{*//*}row-content*/for(const [key,height] of pending){
      const i=state.keys.get(key);
      if(i===undefined)continue;
      /*work{*/node.windowRowWork.measurements++;/*}else{*//*}work*/
      changed=adjust(i,heights.get(key),height)||changed;
      heights.set(key,height);/*fresh{*/fresh.add(key);/*}else{*//*}fresh*//*row-content{*/
      heights.seen?.set(key,{...contentOf(next[i],heights.seen.get(key)),height});
      recheck.delete(key);/*}else{*//*}row-content*/
    }
    pending.clear();/*row-content{*/
    for(const key of recheck)changed=verify(key,next,rendered)||changed;/*}else{*//*}row-content*//*exact{*/
    // The rail makes room before the offset is restored.
    if((state.exact/*loose{*/||state.marks/*}else{*//*}loose*/)&&changed)state.publish(state.offsetAt(rows.length),true);/*}else{*//*}exact*//*loose{*/
    if(changed)state.drawn=0;/*}else{*//*}loose*/
    /*section-headers{*/if(state.sectionHeader>=0){
      // Commit the opening inset with the index. It can change even when the ordinary height is unchanged.
      const inset=lacking(rows[0]?.key);
      changed||=inset!==opening;
      opening=inset;
    }/*}else{*//*}section-headers*/
    return changed;
  };
  /*window-element{*/let target,chosen;
  const aim=(rows,i)=>{target=i;chosen=rows[i]?.key;};
  const moved=()=>state.keys.get(chosen)!==target;
  const bottom=()=>Math.max(0,Math.ceil(state.offsetAt(target+1)+foot()-state.height));
  /*}else{*//*}window-element*/state.restore=(offset,d,placing/*window-element{*/,actual/*}else{*//*}window-element*/)=>{
    /*work{*/node.windowRowWork.resetChecks=(node.windowRowWork.resetChecks??0)+1;/*}else{*//*}work*/
    /*holds-end{*//*end-keys{*/if(travel?.done&&travel.event.key==='End'&&state.hold&2)aim(rows,rows.length-1);
    /*}else{*//*}end-keys*//*}else{*//*}holds-end*//*window-element{*/
    /*end-keys{*/if(travel){
      // A correction during the browser's animation can stop it mid-list.
      if(placing||!travel.done)return actual;
      const end=travel.event.key==='End';
      travel=null;
      if(!end)return /*padded{*/-(state.inset??0)/*}else{*/0/*}padded*/;
      // Rows on screen can still wait for their measurement.
      queue();
      return state.jump=bottom();
    }
    /*}else{*//*}end-keys*/
    if(state.jump){
      // Only the frame can extend the rail.
      if(placing)return actual;
      const y=bottom();
      // The rail can shrink before a late image extends it again. Track both changes.
      if(y!==state.jump)return state.jump=y;
      if([...state.slots.keys()].every(i=>state.measured(rows[i]?.key)))state.jump=0;
      /*loose{*/// A shift of the content still has to reach the scroller. Otherwise keep its snap position.
      if(state.slip)return y;
      /*}else{*//*}loose*/return actual;
    }
    /*}else{*//*}window-element*/
    if(!anchor)return offset;
    const h=heights.get(anchor.k);/*sized{*/
    const extent=size(state.keys.get(anchor.k),h);/*}else{*//*}sized*/
    // Delivery can place slots before the rail can accommodate the restored offset.
    const depth=placing?Math.min(anchor.d,d):anchor.d;
    if(h!==undefined&&!placing)anchor=undefined;
    return offset+Math.min(depth,Math.max(0,/*sized{*/extent/*}else{*/(h??pitch)/*}sized*/-1))-d;
  };
  state.move=offset=>{
    /*work{*/node.windowRowWork.corrections=(node.windowRowWork.corrections??0)+1;/*}else{*//*}work*/
    /*list.scroll-to*/
    // Use the accepted position because the browser can clamp or round the write.
    /*measured-end{*/state.y=port.scrollTop;/*}else{*//*}measured-end*/if(anchor)anchor.y=/*measured-end{*/state.y/*}else{*/port.scrollTop/*}measured-end*/;
  };
  state.measured=key=>/*exact{*/state.exact||/*}else{*//*}exact*//*fresh{*/fresh/*}else{*/heights/*}fresh*/.has(key);
  // Empty rows touching either edge stay mounted so a new image can give them height.
  state.empty=i=>/*across{*/{const h=heights.get(rows[i].key);return h===null||h===0&&!state.gap;}/*}else{*/heights.get(rows[i].key)===0/*}across*/;
  /*measured-end{*/state.near=(h,m,c)=>{/*work{*/const work=node.windowRowWork,key=c?'endChecks':'endPins';work[key]=(work[key]??0)+1;/*}else{*//*}work*/const a=state.a;return a?.h===h&&a.n>a.o+h+m&&a.n<=a.x+h+m&&a.n;};/*}else{*//*}measured-end*/state.observer=observer;
  const options={passive:true,signal};
  /*scroll-keys{*/// A key that would scroll the list does something else in these.
  const fields='input:not([type=checkbox]),select,textarea,audio,video,[contenteditable]:not([contenteditable=false])';
  /*}else{*//*}scroll-keys*//*window-element{*/
  const foot=()=>/*marks{*/(state.after?parseFloat(getComputedStyle(state.after).height)||0:0)+(/*}else{*//*}marks*/parseFloat(getComputedStyle(node).paddingBottom)||0/*marks{*/)/*}else{*//*}marks*/;
  /*}else{*//*}window-element*//*end-keys{*/
  let travel,pressed=[];
  if(port===node&&'onscrollend' in node){
    const cancel=()=>{travel=null;state.jump=0;};
    const early={...options,capture:true};
    // After a press in a row that takes no focus, the key goes to the page, and the browser still
    // moves this list.
    addEventListener('pointerdown',event=>{pressed=event.composedPath();cancel();},early);
    addEventListener('keydown',event=>{
      if(!event.isTrusted)return;
      cancel();
      let path=event.composedPath();
      const {key}=event,from=node.scrollTop;
      if(event.metaKey||event.ctrlKey||event.altKey||event.shiftKey)return;
      if(path[0]===document.body)path=pressed;
      const at=path.indexOf(node);
      // A scroller in the row takes the key.
      if(at<0||path.slice(0,at).some(e=>e.scrollHeight>e.clientHeight&&/auto|scroll/.test(getComputedStyle(e).overflowY)))return;
      // A list that has not moved by then does not have the key, and its next scroll has another cause.
      if(key==='End'?from+node.clientHeight+1<node.scrollHeight:key==='Home'&&from>0){
        aim(state.next,key==='End'?state.next.length-1:0);
        // A field can keep the key or let the browser scroll the list. In the former
        // case a later, unrelated scroll must not finish the trip.
        const limit=path[0]?.closest?.(fields)?(key==='End'?node.scrollHeight-node.clientHeight:0):null;
        travel={event,from,late:event.timeStamp+500,limit};
      }
    },early);
    for(const name of ['blur','wheel','touchstart'])node.addEventListener(name,cancel,options);
  }
  /*}else{*//*}end-keys*/
  scrollTarget.addEventListener('scrollend',()=>{
    /*end-keys{*/// The end of an earlier scroll can come after the key.
    if(travel&&node.scrollTop!==travel.from){
      if(travel.limit!==null&&Math.abs(node.scrollTop-travel.limit)>1)travel=null;
      else travel.done=true;
    }/*}else{*//*}end-keys*/
    state.scrolling=false;/*loose{*/
    if(state.marks&&!state.exact)windowSettle(state);/*}else{*//*}loose*/
    queue();
  },options);
  /*glides{*/
  // A browser can carry a smooth scroll on after the reader's own.
  const stop=()=>{
    if(!state.glide)return;
    state.glide=null;
    port.scrollTo({top:port.scrollTop,behavior:'instant'});
  };
  for(const name of ['wheel','pointerdown'])scrollTarget.addEventListener(name,stop,{...options,capture:true});
  // Only a key that would scroll the list counts. The window hears it after every handler that can take it.
  addEventListener('keydown',event=>{
    const {key,target}=event;
    if(event.defaultPrevented||event.metaKey||event.ctrlKey||event.altKey||
      !/^(ArrowUp|ArrowDown|PageUp|PageDown|Home|End| )$/.test(key)||port===node&&!node.contains(target)||
      target.closest(fields+(key===' '?',input,button,summary':'')))return;
    stop();
  },options);
  /*}else{*//*}glides*/scrollTarget.addEventListener('pointerdown',()=>{anchor=undefined;state.pressed=true;},options);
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
