function seek([id,item,block,inline,behavior,,offset],key){
  focusById(id,key,node=>{
    const expected=JSON.stringify(item);
    const match=key=>{
      const raw=windowItemKey(key??'');
      return raw&&raw.slice(0,raw.lastIndexOf(':'))===expected;
    };
    const state=/*windows{*/windowLists.get(node)/*}else{*/null/*}windows*/;
    if(!state){
      const row=node.dataset.exactList==='true'&&[...node.children].find(child=>match(child.dataset.k));
      if(!row)return/*development{*/ console.warn(`scrollIntoView: ${id} has no row ${expected}. Pass the id of a virtualized list and the key of one of its rows.`)/*}else{*//*}development*/;/*results{*/
      beginReveal(()=>revealAims(row,block??'start',inline??'nearest',offset));/*}else{*//*}results*/
      row.scrollIntoView({block:block??'start',inline:inline??'nearest',behavior:offset?'instant':behavior??'auto'});
      if(offset)node.scrollBy({top:offset,behavior:'instant'});
      return;
    }
    const i=state.next.findIndex(row=>match(row.key));
    if(i<0)return/*development{*/ console.warn(`scrollIntoView: the list ${id} has no row ${expected}.`)/*}else{*//*}development*/;
    // Build the item before the jump, even when its wrapper has a known size.
    const goal=state.goal=state.next[i].key;
    /*across{*/
    const asked={block:block??'start',inline:inline??'nearest',behavior:offset?'instant':behavior??'auto'};
    if(state.across){block=asked.inline;behavior=asked.behavior;}
    /*}else{*//*}across*/windowBand(node,state);
    const {port,rail,offsetAt}=state;
    const px=value=>/*percent{*/value.includes('%')?revealPercent(value,port.clientHeight):/*}else{*//*}percent*/parseFloat(value)||0;
    // An offset counts from the row itself. Any other reveal keeps the scroll padding clear.
    /*results{*/// A large scroll margin can leave the item outside the band even on arrival.
    let before=0,after=0;
    /*}else{*//*}results*/const edges=at=>{
      if(offset!=null)return [offsetAt(at),offsetAt(at+1)-port.clientHeight];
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
/*across{*/    const built=()=>state.across&&state.slots.get(state.keys.get(goal))?.firstElementChild;
    const sides=at=>{
      const shown=built();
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
    };/*results{*/
    beginReveal(()=>{
      const at=state.keys.get(goal)??-1;
      if(at<0||!revealShown(node))return null;/*across{*/
      if(state.across){
        const shown=built(),aims=shown?revealAims(shown,asked.block,asked.inline,offset):[[port,offsetAt(at),0]];
        if(aims)aims.glides=!!state.glide;
        return aims;
      }/*}else{*//*}across*/
      if(offset)return [[port,null,null]];
      const [start,end]=edges(at),y=here();
      const top=block==='end'?end:block==='center'?(start+end)/2:block==='nearest'?Math.max(Math.min(start,end),Math.min(y,Math.max(start,end))):start;
      const aims=[[port,port.scrollLeft,Math.max(0,Math.min(port.scrollHeight-port.clientHeight,port.scrollTop+top-y))]];
      aims.glides=!!state.glide;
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
      const span=()=>/*across{*/sides(at)/*}else{*/edges(at)/*}across*/;
      const aim=()=>{
        const [start,end]=span();
        const top=(block==='end'?end:block==='center'?(start+end)/2:start)+(offset??0);
        return Math.max(0,Math.min(port.scrollHeight-port.clientHeight,port.scrollTop+top-here()));
      };
      const go=(behavior='smooth'/*across{*/,shown/*}else{*//*}across*/)=>{
        to=aim();
        way=Math.sign(to-port.scrollTop);
        /*across{*/if(shown)shown.scrollIntoView(asked);else /*}else{*//*}across*/port.scrollTo({top:to,behavior});
      };
      nearest(...span(),here());
      if(block!=='nearest'){
        state.glide=()=>{
          at=state.keys.get(key)??-1;
          const y=port.scrollTop,left=Math.abs(y-to);
          /*across{*/
          // The scrollers around a strip can move first.
          const top=state.across&&built()?.getBoundingClientRect().top;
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
        go(/*across{*/undefined,built()/*}else{*//*}across*/);
        /*holds-end{*/if(state.hold)windowReveal(state,to);/*}else{*//*}holds-end*/
        state.queue();
        return;
      }
    }
    /*}else{*//*}glides*/function place(){
      const [start,end]=/*across{*/sides(i)/*}else{*/edges(i)/*}across*/;
      const y=here();
      nearest(start,end,y);
      const top=(block==='end'?end:block==='center'?(start+end)/2:block==='nearest'?y:start)+(offset??0)/*padded{*/+(port===node?state.inset:0)/*}else{*//*}padded*/;
      (port===node?node:window).scrollTo({top:port===node?top:scrollY+top-y,behavior:behavior??'auto'});
      /*holds-end{*/if(state.hold)windowReveal(state,top);/*}else{*//*}holds-end*/
      windowBand(node,state);
    }
    place();
    // Measure the rows that the jump mounts now, so that the next focus command finds the row in its
    // place. Rows shorter than their estimate make room for more, and each pass measures those.
    if(state.resize&&behavior!=='smooth'&&!(offset&&block==='nearest')){
      let rows=[...state.slots.values()];
      for(let passes=50;passes--&&rows.length&&state.slots.has(i);){
        if(!state.resize(rows.map(target=>({target,contentRect:{/*across{*/[state.size]:parseFloat(getComputedStyle(target)[state.size])/*}else{*/height:parseFloat(getComputedStyle(target).height)/*}across*/}}))))break;
        windowBand(node,state);
        place();
        rows=[...state.slots.values()].filter(slot=>!state.measured(slot.firstElementChild?.dataset.k));
      }
    }/*across{*/
    if(state.across){
      const x=port.scrollLeft;
      built()?.scrollIntoView(asked);
      if(offset)port.scrollTo({left:x,behavior:'instant'});
    }/*}else{*//*}across*/
    state.goal=undefined;
    windowBand(node,state);
  });
}
