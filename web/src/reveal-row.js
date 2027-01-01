function seek([id,item,block,inline,behavior,,offset],key){
  focusById(id,key,node=>{
    const expected=JSON.stringify(item);
    const match=key=>{
      const raw=windowItemKey(key??'');
      return raw&&raw.slice(0,raw.lastIndexOf(':'))===expected;
    };
    const state=/*windows{*/windowLists.get(node)/*}else{*/null/*}windows*/;
    /*offset{*/if(offset)behavior='instant';/*}else{*//*}offset*/
    const asked={block:block??'start',inline:inline??'nearest',behavior:behavior??'auto'};
    if(!state){
      let target=node.dataset.exactList==='true'&&[...node.children].find(child=>match(child.dataset.k));
      if(!target)return/*development{*/ console.warn(`scrollIntoView: ${id} has no row ${expected}. Pass the id of a virtualized list and the key of one of its rows.`)/*}else{*//*}development*/;
      /*results{*//*offset{*/const row=target;/*}else{*//*}offset*//*}else{*//*}results*//*offset{*/
      let saved,page;
      if(offset!=null){
        const style=getComputedStyle(node);
        const across=style.display==='flex'&&style.flexDirection==='row',rtl=across&&style.direction==='rtl';
        // When the list grows with the page, the row's place belongs to the enclosing scrollport.
        let scroller=node;
        const scrolls=(box,style)=>box.scrollHeight>box.clientHeight&&/auto|scroll|hidden/.test(style.overflowY);
        if(!across&&!scrolls(node,style)){
          scroller=null;
          const parent=p=>p.assignedSlot??p.parentElement??p.getRootNode().host;
          let {position}=style;
          for(let p=parent(node);p&&position!=='fixed';p=parent(p)){
            const outer=getComputedStyle(p),root=p===document.scrollingElement;
            if(position==='absolute'&&outer.position==='static'&&!root)continue;
            position=outer.position;
            if(!root&&p===document.body&&getComputedStyle(document.documentElement).overflow==='visible')continue;
            if(root||scrolls(p,outer)){
              scroller=p;
              break;
            }
          }
        }
        const max=across?node.scrollWidth-node.clientWidth:scroller&&scroller.scrollHeight-scroller.clientHeight;
        if(max>0){
          // With every row mounted there is no index. Measure from the outer margin.
          const own=getComputedStyle(target),box=target.getBoundingClientRect();
          page=scroller!==node&&scroller===document.scrollingElement;
          const port=scroller.getBoundingClientRect();
          const from=across?node.scrollLeft+box.left-port.left-node.clientLeft:
            scroller.scrollTop+box.top-(page?0:port.top+scroller.clientTop);
          const margin=parseFloat(across?rtl?own.marginRight:own.marginLeft:own.marginTop)||0;
          const to=Math.max(0,Math.min(max,(rtl?node.clientWidth-from-box.width:from)-margin+offset));
          saved=across?{left:rtl?-to:to}:{top:to};
          target=scroller;
        }
      }
      /*}else{*//*}offset*//*results{*/
      beginReveal(()=>/*offset{*/saved&&!revealShown(row)?null:/*}else{*//*}offset*/revealAims(target,asked.block,asked.inline/*offset{*/,saved/*}else{*//*}offset*/));/*}else{*//*}results*/
      /*offset{*/if(!page)/*}else{*//*}offset*/target.scrollIntoView(asked);
      /*offset{*/if(saved)target.scrollTo({...saved,behavior:asked.behavior});/*}else{*//*}offset*/
      return;
    }
    /*lazy{*/const index=state.next._same?.index;
    /*}else{*//*}lazy*/const i=/*lazy{*/index?index.findItem(item)??-1:/*}else{*//*}lazy*/state.next.findIndex(row=>match(row.key));
    if(i<0)return/*development{*/ console.warn(`scrollIntoView: the list ${id} has no row ${expected}.`)/*}else{*//*}development*/;
    // Build the item before the jump, even when its wrapper has a known size.
    const goal=state.goal=state.next[i].key;
    /*across{*/
    if(state.across){block=asked.inline;behavior=asked.behavior;}
    /*}else{*//*}across*/
    /*offset{*/if(offset!=null)block='start';/*}else{*//*}offset*/
    windowBand(node,state);
    const {port,rail,offsetAt}=state;
    const px=value=>/*percent{*/value.includes('%')?revealPercent(value,port.clientHeight):/*}else{*//*}percent*/parseFloat(value)||0;
    /*results{*/// A large scroll margin can leave the item outside the band even on arrival.
    let before=0,after=0;
    /*}else{*//*}results*/const edges=at=>{
      const outer=getComputedStyle(port),row=state.slots.get(at)?.firstElementChild;
      let start=offsetAt(at),end=offsetAt(at+1);
      if(row){
        const box=row.getBoundingClientRect(),top=rail.getBoundingClientRect().top,own=getComputedStyle(row);
        const first=box.top-top-px(own.scrollMarginTop),last=box.bottom-top+px(own.scrollMarginBottom);
        /*results{*/before=first-start;
        after=last-end;/*}else{*//*}results*/
        start=first;
        end=last;
      }/*results{*/else{
        start+=before;
        end+=after;
      }/*}else{*//*}results*/
      return [start-px(outer.scrollPaddingTop),end+px(outer.scrollPaddingBottom)-port.clientHeight];
    };
/*across{*/    const target=()=>state.across&&(/*offset{*/offset!=null?node:/*}else{*//*}offset*/state.slots.get(state.keys.get(goal))?.firstElementChild);
    const sides=at=>{
      const shown=target();
      if(!shown)return state.across?[offsetAt(at),offsetAt(at+1)-port.clientHeight]:edges(at);
      const box=shown.getBoundingClientRect(),own=getComputedStyle(shown),outer=getComputedStyle(port);
      const x=port.scrollLeft-(state.inset??0)-port.getBoundingClientRect().left-port.clientLeft;
      return [x+box.left-px(own.scrollMarginLeft)-px(outer.scrollPaddingLeft),
        x+box.right+px(own.scrollMarginRight)+px(outer.scrollPaddingRight)-port.clientWidth];
    };
/*}else{*//*}across*/    const here=()=>port===node?port.scrollTop/*padded{*/-state.inset/*}else{*//*}padded*/:-rail.getBoundingClientRect().top;
    // A row out of view names its nearest edge once. Its estimate can put it back in view later.
    const nearest=(start,end,y)=>{
      const above=y<Math.min(start,end);
      if(block==='nearest'&&(above||y>Math.max(start,end)))block=above===start<end?'start':'end';
    };
    function destination(at,y){
      /*offset{*/if(offset!=null)return offsetAt(at)+offset;/*}else{*//*}offset*/
      const [start,end]=/*across{*/sides(at)/*}else{*/edges(at)/*}across*/;
      nearest(start,end,y);
      return block==='end'?end:block==='center'?(start+end)/2:block==='nearest'?y:start;
    }/*results{*/
    beginReveal(()=>{
      const at=state.keys.get(goal)??-1;
      if(at<0||!revealShown(node))return null;
      /*across{*/
      if(state.across/*offset{*/&&offset==null/*}else{*//*}offset*/){
        const shown=target(),aims=shown?revealAims(shown,asked.block,asked.inline):[[port,offsetAt(at),0]];
        if(aims)aims.glides=!!state.glide;
        return aims;
      }/*}else{*//*}across*/
      const y=here(),top=destination(at,y);
      const to=Math.max(0,Math.min(port.scrollHeight-port.clientHeight,port.scrollTop+top-y));
      const aims=/*across{*//*offset{*/state.across?revealAims(node,asked.block,asked.inline,{left:(state.turn??1)*to}):/*}else{*//*}offset*//*}else{*//*}across*/[[port,port.scrollLeft,to]];
      if(aims)aims.glides=!!state.glide;
      return aims;
    });/*}else{*//*}results*/
    /*glides{*/
    // The rows between can be unmeasured, so the first destination is an estimate, and any write to
    // the position ends a smooth scroll. Bands leave the position alone until this one rests. It
    // turns to the row's current place near its destination and once the row is measured: a turn in
    // every frame would hold it at its slow start.
    state.glide=null;
    if(state.resize&&(behavior&&behavior!=='auto'?behavior:getComputedStyle(port).scrollBehavior)==='smooth'){
      const {key}=state.next[i];
      let at=i,to,way,last=port.scrollTop,still=0,retry=true,retried=false/*across{*/,lastTop/*}else{*//*}across*/;
      const aim=()=>{
        const y=here(),top=destination(at,y);
        return Math.max(0,Math.min(port.scrollHeight-port.clientHeight,port.scrollTop+top-y));
      };
      const go=(behavior='smooth'/*across{*/,shown/*}else{*//*}across*/)=>{
        to=aim();
        way=Math.sign(to-port.scrollTop);
        /*across{*/if(shown)shown.scrollIntoView(asked);
        if(!shown/*offset{*/||offset!=null/*}else{*//*}offset*/)/*}else{*//*}across*/port.scrollTo({top:to,behavior});
      };
      if(block==='nearest')destination(at,here());
      if(block!=='nearest'){
        state.glide=()=>{
          at=state.keys.get(key)??-1;
          const y=port.scrollTop,left=Math.abs(y-to);
          /*across{*/
          // The scrollers around a strip can move first.
          const top=state.across&&target()?.getBoundingClientRect().top;
          still=y===last&&(!state.across||top===lastTop)?still+1:0;
          lastTop=top;
          /*}else{*/still=y===last?still+1:0;/*}across*/
          // The compositor can start late. A shrinking rail can also stop it at
          // the new limit. Retry once at either position, never after reader input.
          if(y!==last)retry=last>y&&y>=port.scrollHeight-port.clientHeight-1;
          last=y;
          if(at>=0&&still>9&&retry&&!retried&&left>=1){
            retried=true;
            still=0;
            go();
          }
          // A scroll that rests elsewhere was interrupted. Rows mounted on arrival need a frame to
          // be measured.
          if(at<0||still>(left<1?2:9)){
            state.glide=null;
            /*holds-end{*/if(state.hold){state.seenAt=NaN;state.queue();}/*}else{*//*}holds-end*/
            return;
          }
          const seen=at>=state.first&&at<state.end&&state.measured(key);
          // Rows shorter than their estimate can bring the place behind the scroll. It ends there, or
          // it would show the empty space after the list and come back.
          const ahead=(aim()-y)*way;
          if(ahead<=-1)go('instant');
          else if((seen||Math.min(left,ahead)<port.clientHeight)&&Math.abs(aim()-to)>=1)go();
          state.queue();
        };
        go(/*across{*/undefined,target()/*}else{*//*}across*/);
        /*holds-end{*/if(state.hold)windowReveal(state,to);/*}else{*//*}holds-end*/
        state.queue();
        return;
      }
    }
    /*}else{*//*}glides*/function place(){
      const y=here(),top=destination(i,y)/*padded{*/+(port===node?state.inset:0)/*}else{*//*}padded*/;
      (port===node?node:window).scrollTo({top:port===node?top:scrollY+top-y,behavior:behavior??'auto'});
      /*holds-end{*/if(state.hold)windowReveal(state,top);/*}else{*//*}holds-end*/
      windowBand(node,state);
    }
    place();
    // Measure the rows that the jump mounts now, so that the next focus command finds the row in its
    // place. Rows shorter than their estimate make room for more, and each pass measures those.
    if(state.resize&&behavior!=='smooth'){
      let rows=[...state.slots.values()];
      for(let passes=50;passes--&&rows.length&&state.slots.has(i);){
        if(!state.resize(rows.map(target=>({target,contentRect:{/*across{*/[state.size]:parseFloat(getComputedStyle(target)[state.size])/*}else{*/height:parseFloat(getComputedStyle(target).height)/*}across*/}}))))break;
        windowBand(node,state);
        place();
        rows=[...state.slots.values()].filter(slot=>!state.measured(slot.firstElementChild?.dataset.k));
      }
    }/*across{*/
    if(state.across)target()?.scrollIntoView(asked);/*}else{*//*}across*/
    state.goal=undefined;
    windowBand(node,state);
  });
}
