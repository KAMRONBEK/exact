// The popover follows its field in tab order without becoming part of its text.
if(matchMedia('(any-hover:hover)').matches){
  const panel=document.createElement('div'),menu=document.createElement('div'),status=document.createElement('span');
  panel.popover='manual';
  panel.style.cssText='position:fixed;inset:auto;margin:0;padding:0;border:0;background:transparent;overflow:visible';
  const handle=document.createElement('button');
  handle.type='button';
  handle.textContent='⠿';
  handle.ariaLabel='Move block';
  handle.ariaHasPopup='menu';
  handle.style.cssText='cursor:grab;width:24px;height:24px;border:0;border-radius:4px;padding:0;font:18px system-ui';
  menu.role='menu';
  menu.ariaLabel='Move block';
  menu.style.cssText='position:fixed;padding:4px;background:Canvas;border:1px solid GrayText;border-radius:6px;box-shadow:0 2px 6px #0003';
  status.role='status';
  status.style.cssText='position:fixed;clip-path:inset(50%);width:1px;height:1px;overflow:hidden';
  panel.append(handle,menu);
  let field,source,blocks,index,touch,caret;
  const items=['Move block up','Move block down'].map((label,i)=>{
    const item=document.createElement('button');
    item.type='button';
    item.role='menuitem';
    item.tabIndex=-1;
    item.textContent=label;
    item.style.cssText='display:block;width:100%;text-align:start;border:0;padding:6px 12px;font:14px system-ui';
    item.onclick=()=>move(index+(i?2:-1));
    menu.append(item);
    return item;
  });
  function close(){
    menu.hidden=true;
    handle.ariaExpanded='false';
  }
  close();
  function dismiss(){
    close();
    if(panel.matches(':popover-open'))panel.hidePopover();
  }
  function hide(){
    field=null;
    cancel();
    dismiss();
    resize.disconnect();
    observe.disconnect();
    source=blocks=null;
  }
  const valid=()=>liveReader&&canMove(field)&&field.value===source&&r.contains(field)&&
    !field.closest('[inert]')&&field.getClientRects().length;
  function firstLine(i){
    const range=field.createValueRange(...blocks[i]);
    return Array.from(range.getClientRects()).find(box=>box.width)??range.getBoundingClientRect();
  }
  function place(){
    if(!valid())return hide();
    if(drag)return;
    const box=field.getBoundingClientRect(),line=firstLine(index),rtl=getComputedStyle(field).direction==='rtl';
    const y=line.top+line.height/2;
    if(y<box.top||y>box.bottom||y<0||y>innerHeight)return dismiss();
    panel.dir=rtl?'rtl':'ltr';
    panel.style.left=(rtl?box.right-26:box.left+2)+'px';
    panel.style.top=Math.max(0,y-12)+'px';
    if(!panel.isConnected)document.documentElement.append(panel,status);
    if(!panel.matches(':popover-open'))panel.showPopover({source:field});
    if(!menu.hidden){
      const h=handle.getBoundingClientRect();
      menu.style.left=Math.max(0,Math.min(innerWidth-menu.offsetWidth,rtl?h.left-menu.offsetWidth:h.right))+'px';
      menu.style.top=Math.max(0,Math.min(innerHeight-menu.offsetHeight,h.top))+'px';
    }
  }
  const resize=new ResizeObserver(place),observe=new MutationObserver(place);
  function show(n,y,selectionChange=false){
    if(drag)return;
    if(touch||!n?._styled||!n.hasAttribute('data-exact-block-handles')||!canMove(n)||!liveReader)return hide();
    const at=n.selectionDirection==='backward'?n.selectionStart:n.selectionEnd;
    if(field!==n||source!==n.value){
      hide();
      field=n;
      source=n.value;
      blocks=editorFacts(n,'blocks')??[];
      resize.observe(n);
      observe.observe(r,{childList:true,subtree:true,attributes:true,attributeFilter:['disabled','readonly','inert','dir']});
    }else if(selectionChange&&at===caret)return;
    caret=at;
    if(y===undefined){
      index=blocks.findIndex(([a,b])=>a<=caret&&caret<=b);
    }else{
      let lo=0,hi=blocks.length;
      while(lo<hi){
        const mid=(lo+hi)>>1;
        if(firstLine(mid).top<=y)lo=mid+1;else hi=mid;
      }
      index=Math.max(0,lo-1);
    }
    if(!blocks[index])return hide();
    place();
  }
  let drag,skipClick=false;
  const picture=document.createElement('div'),line=document.createElement('div');
  picture.ariaHidden=line.ariaHidden='true';
  picture.style.cssText='position:fixed;pointer-events:none;white-space:pre-wrap;overflow-wrap:anywhere;opacity:.85;background:Canvas;box-shadow:0 3px 12px #0004';
  line.style.cssText='position:fixed;pointer-events:none;background:Highlight;height:2px';
  function gapY(i){
    const first=i<blocks.length?firstLine(i).top:null;
    if(!i)return first;
    const last=field.createValueRange(...blocks[i-1]).getBoundingClientRect().bottom;
    return first===null?last:(first+last)/2;
  }
  function inside(x,y){
    const node=document.elementFromPoint(x,y);
    return node===handle||field.contains(node);
  }
  function preview(){
    if(!valid())return cancel();
    const {x,y}=drag,box=field.getBoundingClientRect();
    picture.style.left=(panel.dir==='rtl'?x-12-picture.offsetWidth:x+12)+'px';
    picture.style.top=y-12+'px';
    drag.gap=null;
    line.hidden=true;
    if(!inside(x,y))return;
    const step=Math.max(0,32-box.bottom+y)-Math.max(0,32+box.top-y);
    if(step){
      const before=field.scrollTop;
      field.scrollTop+=step/2;
      if(field.scrollTop!==before)drag.frame=requestAnimationFrame(preview);
    }
    let lo=0,hi=blocks.length;
    while(lo<hi){
      const mid=(lo+hi)>>1;
      if(y>(gapY(mid)+gapY(mid+1))/2)lo=mid+1;else hi=mid;
    }
    drag.gap=lo;
    line.style.left=box.left+'px';
    line.style.width=box.width+'px';
    line.style.top=Math.min(box.bottom-2,Math.max(box.top,gapY(lo)-1))+'px';
    line.hidden=false;
  }
  function cancel(){
    if(!drag)return;
    cancelAnimationFrame(drag.frame);
    if(handle.hasPointerCapture(drag.id))handle.releasePointerCapture(drag.id);
    drag=null;
    picture.remove();
    line.remove();
    window.removeEventListener('keydown',escape,true);
    window.removeEventListener('blur',cancel);
    if(field)place();
  }
  function escape(e){
    if(e.key==='Escape'){
      e.preventDefault();
      skipClick=true;
      cancel();
    }
  }
  handle.onpointerdown=e=>{
    if(e.pointerType==='touch')return hide();
    if(e.button||!e.isPrimary)return;
    skipClick=false;
    if(!menu.hidden||!valid())return;
    drag={id:e.pointerId,x:e.clientX,y:e.clientY};
    handle.setPointerCapture(e.pointerId);
    window.addEventListener('keydown',escape,true);
    window.addEventListener('blur',cancel);
  };
  handle.onpointermove=e=>{
    if(e.pointerId!==drag?.id)return;
    if(!skipClick){
      if(Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<4)return;
      skipClick=true;
      const style=getComputedStyle(field);
      picture.style.width=field.clientWidth-parseFloat(style.paddingLeft)-parseFloat(style.paddingRight)+'px';
      picture.style.font=style.font;
      picture.style.color=style.color;
      picture.style.backgroundColor=style.backgroundColor==='rgba(0, 0, 0, 0)'?'Canvas':style.backgroundColor;
      const range=field.createValueRange(...blocks[index]);
      const fragment=range.cloneContents();
      const parent=range.commonAncestorContainer.parentElement;
      if(range.commonAncestorContainer.nodeType===3){
        const span=parent.cloneNode(false);
        span.append(fragment);
        picture.replaceChildren(span);
      }else picture.replaceChildren(fragment);
      panel.append(picture,line);
    }
    drag.x=e.clientX;
    drag.y=e.clientY;
    cancelAnimationFrame(drag.frame);
    preview();
  };
  handle.onlostpointercapture=handle.onpointercancel=cancel;
  handle.onpointerup=e=>{
    if(e.pointerId!==drag?.id)return;
    const gap=drag.gap;
    if(gap!=null&&valid()&&inside(e.clientX,e.clientY))move(gap);
    cancel();
  };
  function move(gap){
    if(!valid())return;
    const n=field,value=source,[a,b]=blocks[index],down=gap>index;
    const edit=blockEdit(value,a,b,gap+2);
    if(!edit)return;
    const neighbor=blockLabel(down?gap-1:gap);
    if(menu.hidden)n.setSelectionRange(a,b);
    close();
    n.focus({preventScroll:true});
    if(field!==n||source!==value||!valid()||document.activeElement!==n||n.selectionStart!==a||n.selectionEnd!==b)return;
    replaceEditor(n,...edit);
    if(n.value===edit[0])status.textContent=(down?'Moved below ':'Moved above ')+neighbor;
  }
  function blockLabel(i){
    return field.createValueRange(...blocks[i]).toString().trim().split('\n')[0].slice(0,80);
  }
  handle.onclick=e=>{
    if(e.detail&&skipClick)return;
    if(!valid())return hide();
    if(!menu.hidden)return close();
    const n=field,value=source,[a,b]=blocks[index];
    n.setSelectionRange(a,b);
    n.focus({preventScroll:true});
    if(field!==n||source!==value||!valid()||document.activeElement!==n)return hide();
    for(const [i,item] of items.entries()){
      const edit=blockEdit(value,a,b,i);
      item.disabled=!edit||n.maxLength>=0&&edit[0].length>n.maxLength&&edit[0].length>=value.length;
    }
    handle.ariaExpanded='true';
    menu.hidden=false;
    place();
    (items.find(item=>!item.disabled)??handle).focus();
  };
  panel.onkeydown=e=>{
    if(e.key==='Escape'&&!menu.hidden){
      close();
      handle.focus();
    }else if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)){
      if(menu.hidden)handle.click();
      const last=e.key==='End'||e.key==='ArrowUp'&&e.target===handle;
      const i=last?1:e.key==='Home'||e.target===handle?0:Number(e.target===items[0]);
      items[i].focus();
    }else return;
    e.preventDefault();
  };
  panel.onfocusout=e=>{if(!panel.contains(e.relatedTarget))close()};
  r.addEventListener('pointermove',e=>{
    touch=e.pointerType==='touch';
    if(!menu.hidden||e.buttons)return;
    const n=e.target.closest('[data-exact-block-handles]');
    if(n)show(n,e.clientY);
    else if(field)show(document.activeElement);
  });
  r.addEventListener('pointerdown',e=>{
    touch=e.pointerType==='touch';
    if(touch)hide();
  },true);
  r.addEventListener('compositionstart',hide,true);
  // Tab follows the caret even before selectionchange or after hovering another block.
  r.addEventListener('keydown',e=>{
    if(e.key==='Tab'&&e.target.hasAttribute('data-exact-block-handles'))show(e.target);
  },true);
  for(const type of ['focusin','selectionchange','compositionend'])r.addEventListener(type,e=>{
    if(e.target===document.activeElement)show(e.target,undefined,type==='selectionchange');
  },true);
  const scroll=()=>{if(field)place()};
  window.addEventListener('scroll',scroll,true);
  r.addEventListener('exact-retire',()=>{
    hide();
    panel.remove();
    status.remove();
    window.removeEventListener('scroll',scroll,true);
  });
}
