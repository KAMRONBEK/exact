// Match the previous view before any sibling can move a departing box.
let exitView;
const exitMotion=matchMedia('(prefers-reduced-motion: reduce)'),exitCopies=new Set();
function patch(parent,rows,...rest){
  if(parent!==r)return patchContent(parent,rows,...rest);
  const leaving=[];
  /*slide{*/if(published?.stack.at(-1)?.[0]!==routeTop()[0]){
    clearExits();
    exitView=null;
  }/*}else{*//*}slide*/
  if(exitView&&!exitMotion.matches){
    function visit(parent,before,after,removed){
      if(before===after||!Array.isArray(before))return;
      const next=new Map(after?.map(row=>[row.key,row]));
      for(const entry of exitCopies){
        if(entry.owner===parent&&next.has(entry.key))retireExit(entry);
      }
      let nodes;
      /*windows{*/
      // Slots keep their positions until the next frame. The key index
      // already reflects every intervening change to the collection.
      const list=windowLists.get(parent);
      if(list){
        nodes=new Map();
        const mounted=[];
        for(const slot of list.slots.values()){
          const key=slot.dataset.k.slice(2);
          const item=before[list.keys.get(key)];
          if(!item||!slot.firstElementChild)continue;
          nodes.set(key,slot.firstElementChild);
          mounted.push(item._r||item);
          const kept=next.get(key);
          if(kept?._w)next.set(key,kept._r||windowResolve(slot,kept));
        }
        before=mounted;
      }
      /*}else{*//*}windows*/
      for(const row of before){
        const kept=next.get(row.key);
        if(row===kept||kept&&kept.children===row.children)continue;
        const lost=removed||(!kept&&{owner:parent,key:row.key});
        /*groups{*/if(row.group){
          visit(parent,row.children,kept?.children,lost);
          continue;
        }/*}else{*//*}groups*/
        nodes??=new Map(Array.from(parent.children,n=>[n._k??n.dataset.k,n]));
        const node=nodes.get(row.key);
        if(!node)continue;
        if(lost&&row.exit)captureExit(node,row.exit,lost,leaving);
        else visit(node,row.children,kept?.children,lost);
      }
    }
    visit(r,exitView,rows);
  }
  // The keyed writer owns only live children, even in a scroll port.
  for(const {host,copy,layer} of exitCopies){
    /*scroll{*/if(layer){
      if(layer.isConnected){
        layer.previous=layer.getBoundingClientRect();
        layer.remove();
      }
      continue;
    }/*}else{*//*}scroll*/
    if(host!==document.documentElement)copy.remove();
  }
  patchContent(parent,rows,...rest);
  exitView=rows;
  for(const entry of exitCopies){
    if(!entry.owner.isConnected)retireExit(entry);
    else if(!entry.copy.isConnected)placeExit(entry);
  }
  for(const entry of leaving)playExit(entry);
}

function captureExit(node,effects,lost,leaving){
  let {left,top,width,height}=node.getBoundingClientRect();
  if(!width||!height)return;
  const copy=node.cloneNode(true),css=getComputedStyle(node);
  if(typeof effects==='function')effects=effects(css);
  let host=r===document.body?document.documentElement:r,position='fixed';
  /*scroll{*/
  for(let box=lost.owner;box&&box!==r;box=box.parentElement){
    if(getComputedStyle(box).overflow==='visible')continue;
    host=box;
    position='absolute';
    break;
  }
  /*}else{*//*}scroll*/
  /*fields{*/
  // Cloning a field keeps its edited value. Restore its viewport after layout.
  const offsets=exitFields(node).map(field=>[field.scrollLeft,field.scrollTop]);
  /*}else{*//*}fields*/
  copy.inert=true;
  copy.setAttribute('aria-hidden','true');
  for(const element of [copy,...copy.querySelectorAll('*')]){
    for(const attr of element.getAttributeNames()){
      if(/^data-(destructive|exact-(layout|control|mode|ink|material|blur|own-ink))$/.test(attr))continue;
      if(attr.startsWith('data-')||['id','name','form','autofocus'].includes(attr))element.removeAttribute(attr);
    }
  }
  /*modes{*/
  for(const name of css)if(name.startsWith('--exact-mode-'))copy.style.setProperty(name,css.getPropertyValue(name));
  /*}else{*//*}modes*/
  for(const name of ['font','lineHeight','color','colorScheme','direction','textAlign',
                     'letterSpacing','wordSpacing','whiteSpace'])copy.style[name]=css[name];
  Object.assign(copy.style,{
    position,margin:0,inset:'auto',left:left+'px',top:top+'px',
    boxSizing:'border-box',width:width+'px',height:height+'px',
    pointerEvents:'none',transition:'none',animation:'none'
  });
  leaving.push({...lost,copy,host,effects,/*fields{*/offsets/*}else{*//*}fields*/});
}
/*scroll{*/
function shiftExit(copy,x,y){
  copy.style.left=(parseFloat(copy.style.left)+x)+'px';
  copy.style.top=(parseFloat(copy.style.top)+y)+'px';
}
/*}else{*//*}scroll*/
function placeExit(entry){
  let {host,copy}=entry;
  /*scroll{*/
  // Absolutely positioned children would otherwise extend the scroll range.
  if(host!==r&&host!==document.documentElement){
    const layer=entry.layer=host._exitLayer??=document.createElement('div');
    if(!layer.isConnected){
      /*windows{*/
      // Commit the shorter rail before measuring the scroll range.
      const state=windowLists.get(host);
      if(state?.shorter)windowBand(host,state);
      /*}else{*//*}windows*/
      layer.style.cssText='position:absolute;left:0;top:0;pointer-events:none;overflow:clip;width:'+host.scrollWidth+'px;height:'+host.scrollHeight+'px';
      host.append(layer);
      // Removing the last rows can clamp the scroll offset. Measure the
      // new origin once for all copies, after the browser has clamped it.
      const {left,top}=layer.origin=layer.getBoundingClientRect();
      for(const child of layer.children)shiftExit(child,layer.previous.left-left,layer.previous.top-top);
    }
    if(copy.parentNode===layer)return;
    shiftExit(copy,-layer.origin.left,-layer.origin.top);
    host=layer;
  }
  /*}else{*//*}scroll*/
  host.append(copy);
  /*fields{*/exitFields(copy).forEach((field,i)=>field.scroll(...entry.offsets[i]));/*}else{*//*}fields*/
}
function playExit(entry){
  const {copy,effects}=entry;
  placeExit(entry);
  entry.animations=effects.map(([frames,timing])=>copy.animate(frames,timing));
  exitCopies.add(entry);
  Promise.allSettled(entry.animations.map(a=>a.finished)).then(()=>retireExit(entry));
}
/*fields{*/
function exitFields(node){
  return node.matches('input,textarea')?[node]:Array.from(node.querySelectorAll('input,textarea'));
}
/*}else{*//*}fields*/
function retireExit(entry){
  if(!exitCopies.delete(entry))return;
  entry.copy.remove();
  /*scroll{*/if(entry.layer&&!entry.layer.childElementCount)entry.layer.remove();/*}else{*//*}scroll*/
  for(const a of entry.animations)a.cancel();
}
function clearExits(){
  for(const entry of exitCopies)retireExit(entry);
}
exitMotion.addEventListener('change',clearExits/*embed{*/,{signal:routeEmbedAc.signal}/*}else{*//*}embed*/);
addEventListener('pagehide',clearExits);
/*embed{*/routeEmbedAc.signal.addEventListener('abort',clearExits);/*}else{*//*}embed*/
