/*order{*/
// The window slot owns the row's identity and position. ReorderSession owns
// activation, insertion gaps, keyboard stepping, displacement and edge scrolling.
function bindReorder(w, root/*embedded{*/, own/*}else{*//*}embedded*/) {
  // The page adds a list's site and its visit or row to a fixed `id`, as in `order@7:%5B...%5D`.
  const named = list => list.id/*embedded{*/.replace(own,'')/*}else{*//*}embedded*/.replace(/@\d+:%5B\S*%5D$/,'');
  /*embedded{*/const document = root.ownerDocument, window = document?.defaultView ?? globalThis;
  /*}else{*//*}embedded*/const abort = new AbortController();
  const on = (target, name, fn) => target.addEventListener(name, fn, {capture:true, signal:abort.signal});
  const ids = new Map(), values = [null], preview = new Map();
  const steps = ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'];
  let drag, frame = 0, dirty, last;
  // Rows can move under a held one without a scroll.
  const changes = new MutationObserver(()=>{dirty=true;});

  function intern(value) {
    if (!ids.has(value)) ids.set(value, values.push(value)-1);
    return ids.get(value);
  }
  function key(row) {
    const path = row.dataset.k;
    if (!path?.startsWith('w:') && !/^n[0-9]+\[\[/.test(path)) return;
    try {
      const raw = JSON.parse(path.slice(path.indexOf('['))).at(-1)?.[1];
      if (!raw?.endsWith(':0')) return;
      const value = JSON.parse(raw.slice(0,-2));
      if (typeof value === 'string') return value;
    } catch { /* A foreign or malformed key cannot participate in reorder. */ }
  }
  function clear() {
    for (const a of preview.values()) a.cancel();
    preview.clear();
  }
  function stop() {
    if (!drag) return;
    cancelAnimationFrame(frame);
    frame = 0;
    changes.disconnect();
    clear();
    if (drag.pressed !== undefined) {
      if (drag.pressed === null) drag.grip.removeAttribute('aria-pressed');
      else drag.grip.setAttribute('aria-pressed',drag.pressed);
    }
    if (drag.pointer != null && root.hasPointerCapture(drag.pointer)) root.releasePointerCapture(drag.pointer);
    drag = null;
    ids.clear();
    values.length = 1;
    w.m_order_reset(0);
  }
  /*tiles{*/
  // The list engine works in key order. One slot spans 100 units so its
  // spring gives the percentage travelled to the adjacent measured box.
  function tileGrid({row,from}, down) {
    const pitch = 100;
    const start = row.getBoundingClientRect();
    const zoom = row.currentCSSZoom || 1;
    // The copy of a departing tile is not one of the tiles.
    const tiles = [...from.children]/*exits{*/.filter(el=>!('exactLeaving' in el.dataset))/*}else{*//*}exits*/;
    const keys = tiles.map(key);
    const index = new Map(tiles.map((el,i)=>[el,i]));
    const source = index.get(row);
    const ranges = new Map();
    let current = source, boxes, moved;
    // A flex line can divide its spare pixel unevenly among equal tiles.
    const near = (a,b)=>Math.abs(a-b)<1;

    function measure(list, rows) {
      if (source===undefined || !list.clientWidth || !list.clientHeight || rows.length!==tiles.length) return false;
      boxes = rows.map(el=>el.getBoundingClientRect());
      // The preview can extend a scroller past its last resting tile.
      if (drag.pointer!=null) {
        for (let el=list; el; el=el.parentElement) {
          ranges.set(el,[el.scrollWidth-el.clientWidth,el.scrollHeight-el.clientHeight]);
          if (el===root && root!==document.body) break;
        }
      }
      moved = true;
      const extent = pitch*rows.length;
      w.m_order_list(intern(list), 0, rows.length, 0, 0, start.width, extent, 0, extent);
      for (const [i,el] of rows.entries()) {
        // A replaced key or a changed order invalidates the measured path.
        if (el!==tiles[i] || keys[i]===undefined || keys[i]!==key(el) ||
            !near(boxes[i].width,start.width) || !near(boxes[i].height,start.height)) return false;
        w.m_order_row(intern(el), i, intern(keys[i]), i*pitch, pitch, i===source);
      }
      return true;
    }

    // Choose the row first. A short last row owns the space past its last tile.
    function nearest(axis, value, top) {
      const size = axis==='y' ? start.height : start.width;
      const hysteresis = Math.min(5, .12*size);
      let best = current;
      let distance = Infinity;
      for (const [i,box] of boxes.entries()) {
        if (top!==undefined && !near(box.y,top)) continue;
        const prior = near(boxes[current][axis],box[axis]);
        const d = Math.abs(box[axis]-value) - (prior ? 2*hysteresis : 0);
        if (d<distance) {
          best = i;
          distance = d;
        }
      }
      return best;
    }

    function step(kind, now, e) {
      const send = (event,y=0) => w.m_order_sample(event,intern(row),0,y,now);
      if (kind>=5 && kind<=8) {
        const {x,y} = boxes[current];
        const sign = kind===5 || kind===7 ? -1 : 1;
        const candidates = boxes.filter(p=>kind<7 ? !near(p.y,y) && (p.y-y)*sign>0 :
          near(p.y,y) && (p.x-x)*sign>0);
        candidates.sort((a,b)=>near(a.y,b.y) ? Math.abs(a.x-x)-Math.abs(b.x-x) : (a.y-b.y)*sign);
        if (!candidates.length) return send(0);
        const next = boxes.indexOf(candidates[0]);
        const direction = Math.sign(next-current);
        let count;
        while (current!==next) {
          count = send(direction<0 ? 5 : 6);
          current += direction;
        }
        return count;
      }
      if (kind===2 || kind===3 || (kind===0 && moved && drag.pointer!=null)) {
        const dx = (e?.clientX ?? drag.x)-down.clientX;
        const dy = (e?.clientY ?? drag.y)-down.clientY;
        // Let the session test radial travel once, even if the first move
        // arrives with the release. Project the gap on the next frame or up.
        if (drag.pressed===undefined) {
          const count = send(2,Math.min(Math.hypot(dx,dy),pitch/4));
          if (kind===2) return count;
          if (count<=1) return 0;
        }
        const band = nearest('y',start.y+dy);
        current = nearest('x',start.x+dx,boxes[band].y);
        moved = false;
        return send(kind===3 ? 3 : 2,(current-source)*pitch);
      }
      return send(kind);
    }

    function draw(data) {
      const translate = (x,y)=>x/zoom+'px '+y/zoom+'px';
      const target = boxes[current], origin = boxes[source];
      const lift = drag.pointer==null ? translate(target.x-origin.x,target.y-origin.y) :
        translate(start.x+drag.x-down.clientX-origin.x,start.y+drag.y-down.clientY-origin.y);
      // Keep the lifted tile in flow so the grid never closes the gap itself.
      paint(row,{translate:lift,scale:String(data[4]),zIndex:'2147483647',boxShadow:'0 4px 20px #0003',pointerEvents:'none'});
      for (let i=6;i<data.length;i+=2) {
        const sibling = values[data[i]], pos = index.get(sibling);
        const progress = data[i+1]/pitch;
        const here = boxes[pos], there = boxes[pos+Math.sign(progress)] || here;
        paint(sibling,{translate:translate((there.x-here.x)*Math.abs(progress),(there.y-here.y)*Math.abs(progress))});
      }
    }
    return {measure,step,draw,ranges};
  }
  /*}else{*//*}tiles*/function measure() {
    clear();
    dirty = false;
    const {from, group, row:origin} = drag;
    const lists = group ? root.querySelectorAll('[data-reordergroup]') : [from];
    for (const n of lists) {
      if (!n.$reorderdrop || (n.dataset.reordergroup || '') !== group || !n.id || n.closest('[inert]')) continue;
      const rail = [...n.children].find(el=>el._windowRail);
      changes.observe(/*sections{*/drag.card || /*}else{*//*}sections*/rail || n, {childList:true});
      /*tiles{*/if (drag.grid) return drag.grid.measure(n, [...n.children]/*exits{*/.filter(el=>!('exactLeaving' in el.dataset))/*}else{*//*}exits*/);
      /*}else{*//*}tiles*/if (!n.getClientRects().length) continue;
      const box = n.getBoundingClientRect(), rows = /*sections{*/drag.card ? [...drag.card.children].filter(row=>row.firstElementChild?.dataset.reorderfor===named(n)) : /*}else{*//*}sections*/[...(rail || n).children];
      const top = box.y + n.clientTop;
      w.m_order_list(intern(n), group ? 1 : 0, rail ? /*widgets{*/rail._windowSize ?? /*}else{*//*}widgets*/rows[0]?.getAttribute('aria-setsize') ?? 0 : rows.length,
        /*sections{*/drag.card ? origin.getBoundingClientRect().left : /*}else{*//*}sections*/box.x+n.clientLeft, top, n.clientWidth, n.clientHeight, n.scrollTop, n.scrollHeight);
      for (const [index, row] of rows.entries()) {
        const item = key(row);
        if (item === undefined) return false;
        const rect = row.getBoundingClientRect();
        w.m_order_row(intern(row), rail ? /*widgets{*/(row.dataset.windowPos ?? /*}else{*//*}widgets*/row.getAttribute('aria-posinset')/*widgets{*/)/*}else{*//*}widgets*/-1 : index, intern(item),
          rect.top-top+n.scrollTop, rect.height, row===origin);
      }
    }
    return true;
  }
  function paint(el, style) {
    if (preview.has(el)) preview.get(el).effect.setKeyframes([style,style]);
    else {
      const animation = el.animate([style,style],{duration:1,fill:'both'});
      animation.pause();
      preview.set(el,animation);
    }
  }
  const scrolls = (el, overflow) => overflow==='auto' || overflow==='scroll' || el===document.scrollingElement && overflow==='visible';
  // A key can move the row past an edge. Scroll the innermost viewport
  // that hides it just far enough to show it.
  function follow(to) {
    const row=drag.row.getBoundingClientRect();
    const past=(start,end,size)=>Math.min(start,Math.max(0,end-size));
    for (let el=to; el; el=el.parentElement) {
      const box=el===document.scrollingElement ? {left:0,top:0} : el.getBoundingClientRect();
      const style=getComputedStyle(el), {scrollLeft,scrollTop}=el;
      const x=box.left+el.clientLeft, y=box.top+el.clientTop;
      el.scrollBy({left:scrolls(el,style.overflowX) ? past(row.left-x,row.right-x,el.clientWidth) : 0,
        top:scrolls(el,style.overflowY) ? past(row.top-y,row.bottom-y,el.clientHeight) : 0,behavior:'instant'});
      if (scrollLeft!==el.scrollLeft || scrollTop!==el.scrollTop) return drag.moved=dirty=true;
    }
  }
  // Scroll the innermost viewport with room in each direction. Moving
  // away from an edge stops it, even if the pointer stays in its band.
  function edgeScroll(to, dt) {
    let movedX=false, movedY=false;
    const limit=root===document.body ? document.scrollingElement : root;
    for (let el=to; el; el=el===limit ? null : el.parentElement) {
      const width=el.clientWidth, height=el.clientHeight;
      const scrollX=!movedX && width<el.scrollWidth, scrollY=!movedY && height<el.scrollHeight;
      if (!scrollX && !scrollY) continue;
      const page=el===document.scrollingElement, box=el.getBoundingClientRect();
      /*tiles{*/const zoom=page ? 1 : el.currentCSSZoom || 1;
      /*}else{*//*}tiles*/const x=/*tiles{*/zoom!==1 ? (drag.x-box.left)/zoom-el.clientLeft :
        /*}else{*//*}tiles*/drag.x-(page ? 0 : box.left+el.clientLeft);
      const y=/*tiles{*/zoom!==1 ? (drag.y-box.top)/zoom-el.clientTop :
        /*}else{*//*}tiles*/drag.y-(page ? 0 : box.top+el.clientTop);
      if (x<0 || x>width || y<0 || y>height) continue;
      const style=getComputedStyle(el);
      let dx=scrollX && scrolls(el,style.overflowX) ? w.m_order_scroll(x,width,dt) : 0;
      let dy=scrollY && scrolls(el,style.overflowY) ? w.m_order_scroll(y,height,dt) : 0;
      if (dx*drag.directionX<0) dx=0;
      if (dy*drag.directionY<0) dy=0;
      if (!dx && !dy) continue;
      /*tiles{*/if (drag.grid) {
        const [maxX,maxY] = drag.grid.ranges.get(el) || [0,0];
        const sign = style.direction==='rtl' ? -1 : 1;
        // The range is rounded to CSS pixels. Let the browser clamp the
        // last step against the untransformed content at its own precision.
        const room = (delta,offset,max) => delta>0 ? Math.round(offset)<max : delta<0 && offset>0;
        if (!room(sign*dx,sign*el.scrollLeft,maxX) && !room(dy,el.scrollTop,maxY)) continue;
        clear();
      }
      /*}else{*//*}tiles*/const {scrollLeft,scrollTop}=el;
      el.scrollBy({left:dx,top:dy,behavior:'instant'});
      movedX ||= scrollLeft!==el.scrollLeft;
      movedY ||= scrollTop!==el.scrollTop;
      if (movedX && movedY) break;
    }
    if (movedX || movedY) dirty=true;
  }
  function sample(kind, e) {
    const {row,grip,from,group,item} = drag;
    if (kind===1 || kind===2) {
      drag.directionX=Math.sign(e.clientX-drag.x)||drag.directionX||0;
      drag.directionY=Math.sign(e.clientY-drag.y)||drag.directionY||0;
      drag.x=e.clientX;
      drag.y=e.clientY;
    }
    /*sections{*/if (drag.card && (!grip.getClientRects().length || grip.parentElement!==row || row.parentElement!==drag.card ||
        drag.card.parentElement!==drag.section || drag.section.parentElement!==from)) return stop();
    /*}else{*//*}sections*/if (!root.contains(grip) || key(row)!==item || grip.dataset.reorderfor!==named(from) ||
        (from.dataset.reordergroup||'')!==group || grip.closest('[inert],:disabled:not(fieldset),[aria-disabled="true"]')) return stop();
    /*tiles{*/if (drag.grid && kind===0 && drag.pointer!=null) edgeScroll(from,performance.now()/1000-last);
    /*}else{*//*}tiles*/if ((dirty || kind>2) && !measure()) return stop();
    const now = performance.now()/1000;
    const count = /*tiles{*/drag.grid ? drag.grid.step(kind,now,e) : /*}else{*//*}tiles*/w.m_order_sample(kind,intern(row),e?.clientX??0,e?.clientY??0,now);
    if (count===0) return stop();
    if (count===1) return; // Armed, below slop.
    const data = new Float64Array(w.memory.buffer,w.m_out(),Math.abs(count));
    const [target,before,x,y,scale] = data;
    const to = values[target];
    if (count<0) {
      const neighbor = values[before];
      /*sections{*/if (drag.card && new TextEncoder().encode(JSON.stringify([item,neighbor,named(from),named(to)])).length > REORDER_DROP_MAX_PAYLOAD_BYTES) return stop();
      /*}else{*//*}sections*/stop();
      if (root.contains(to)) to.$reorderdrop(item,neighbor,{from:named(from),to:named(to)});
      return;
    }
    if (drag.pressed === undefined) {
      drag.pressed = grip.getAttribute('aria-pressed');
      grip.setAttribute('aria-pressed','true');
      // A windowed list keeps the row that has focus, also when it scrolls away.
      grip.focus({preventScroll:true});
    }
    /*tiles{*/if (drag.grid) drag.grid.draw(data);
    else {
    /*}else{*//*}tiles*/paint(row,{position:'fixed',left:x+'px',right:'auto',top:y+'px',width:drag.width+'px',
      scale:String(scale),zIndex:'2147483647',boxShadow:'0 4px 20px #0003',pointerEvents:'none'});
    for (let i=6;i<count;i+=2) {
      const sibling=values[data[i]];
      if (sibling!==row) paint(sibling,{translate:'0 '+data[i+1]+'px'});
    }
    /*tiles{*/}
    /*}else{*//*}tiles*/if (kind===0 && drag.pointer!=null) {
      /*tiles{*/if (!drag.grid) /*}else{*//*}tiles*/edgeScroll(to,now-last);
      last=now;
    }
    if (!frame) frame=requestAnimationFrame(()=>{
      frame=0;
      const next=!drag.moved && drag.keys.shift() || 0;
      drag.moved=false;
      sample(next);
    });
    // Viewports nest, and one that snaps might never settle.
    for (let i=0; kind>4 && i<4 && drag && follow(to); i++) sample(0);
  }
  // After a scroll a windowed list mounts its rows in the next frame. A key waits for them.
  function press(kind) {
    if (drag.moved || drag.keys.length) drag.keys.push(kind);
    else sample(kind);
  }
  function begin(e, kind) {
    const grip=e.target.closest('[data-reorderfor]');
    if (drag || !grip?.dataset.reorderfor || grip.closest('[inert],:disabled:not(fieldset),[aria-disabled="true"]')) return;
    let row=grip, from;
    while (row.parentElement && row!==root) {
      from=row.parentElement._windowRail ? row.parentElement.parentElement : row.parentElement;
      if (named(from)===grip.dataset.reorderfor) break;
      row=from;
    }
    if (row===root) return;
    /*sections{*/let section, card;
    if (row.localName==='section' && from?.dataset.exactListStyle) {
      section=row;
      row=grip.parentElement;
      card=row.parentElement;
      if (card?.parentElement!==section || from.dataset.reordergroup) return;
    }
    /*}else{*//*}sections*/if (!from?.$reorderdrop || grip.dataset.reorderfor!==named(from) || key(row)===undefined) return;
    e.stopPropagation();
    e.preventDefault();
    w.m_order_reset(matchMedia('(prefers-reduced-motion:reduce)').matches);
    drag={grip,row,from,/*sections{*/section,card,/*}else{*//*}sections*/item:key(row),group:from.dataset.reordergroup||'',width:row.getBoundingClientRect().width,pointer:e.pointerId,keys:[]};
    /*tiles{*/if (!drag.card && from.dataset.exactList!=='true') drag.grid = tileGrid(drag,e);
    /*}else{*//*}tiles*/last=performance.now()/1000;
    dirty=true;
    if (kind===1) root.setPointerCapture(e.pointerId);
    sample(kind,e);
  }
  on(root,'pointerdown',e=>{if (e.isPrimary && e.button===0) begin(e,1);});
  for (const [name,kind] of [['pointermove',2],['pointerup',3],['pointercancel',0],['lostpointercapture',0]]) {
    on(root,name,e=>{
      if (drag?.pointer!==e.pointerId) return;
      e.stopPropagation();
      if (kind) sample(kind,e);
      else stop();
    });
  }
  on(root,'keydown',e=>{
    if (e.defaultPrevented || e.isComposing || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    if (!drag) {
      if (!e.repeat && (e.key===' ' || e.key==='Enter')) begin(e,4);
      return;
    }
    if (e.key==='Tab') return stop();
    if (drag.pointer!=null && e.key!=='Escape') return;
    e.stopPropagation();
    e.preventDefault();
    if (e.key==='Escape') stop();
    else if (steps.includes(e.key)) press(5+steps.indexOf(e.key));
    else if (!e.repeat && (e.key===' ' || e.key==='Enter')) press(9);
  });
  on(root,'focusout',e=>{if (e.target===drag?.grip && drag.pointer==null) stop();});
  on(root,'scroll',()=>{dirty=true;});
  /*tiles{*/const view = root.ownerDocument?.defaultView;
  if (view && view!==root) on(view,'scroll',()=>{dirty=true;});
  /*}else{*//*}tiles*/on(window,'resize',stop);
  on(window,'blur',e=>{if (e.target===window) stop();});
  return ()=>{stop();abort.abort();};
}
/*}else{*//*}order*/

export {bindReorder};
