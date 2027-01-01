let caretResize;
function watchCaret(n){
  if(typeof ResizeObserver!=='function')return;
  // A callback made here would keep the first field for as long as the observer lives.
  caretResize??=new ResizeObserver(keepCarets);
  const start=()=>{n._caret=caretView(n);caretResize.observe(n);};
  n.addEventListener('focus',start);
  n.addEventListener('blur',()=>{caretResize.unobserve(n);n._caret=null;});
  // The browser can scroll while rewrapping. Only trust a scroll at the same size.
  n.addEventListener('scroll',()=>{
    const seen=n._caret;
    if(seen&&seen.width===n.clientWidth&&seen.height===n.clientHeight)n._caret=caretView(n);
  });
  if(n===n.getRootNode().activeElement)start();
}
function caretView(n){
  const mirror=document.createElement('div'),s=getComputedStyle(n),{clientWidth:width,clientHeight:height}=n;
  for(const name of ['fontFamily','fontSize','fontStyle','fontWeight','lineHeight','letterSpacing','wordSpacing','tabSize','direction','textAlign','textIndent','textTransform','whiteSpace','wordBreak','overflowWrap','padding'])mirror.style[name]=s[name];
  // The padding box keeps the fraction that can wrap a whole row. Only the scrollbar is rounded.
  const px=parseFloat,inner=px(s.width)+(s.boxSizing==='border-box'?
    -px(s.borderLeftWidth)-px(s.borderRightWidth):px(s.paddingLeft)+px(s.paddingRight));
  Object.assign(mirror.style,{position:'fixed',visibility:'hidden',display:'block',border:0,margin:0,left:0,top:0,
    boxSizing:'border-box',width:inner-Math.round(inner-width)+'px'});
  return {mirror,width,height,top:n.scrollTop,extent:n.scrollHeight,value:n.value};
}
function caretLine(n,{mirror,height,extent,value}){
  const at=n.selectionDirection==='backward'?n.selectionStart:n.selectionEnd,rest=document.createElement('span');
  // A whole word can wrap. Keep the rest of this paragraph even after the caret.
  // Measure the last paragraph from the bottom unless the first line would get an indent.
  const tail=n.value.slice(at).split('\n',1)[0],end=extent>height&&at+tail.length===value.length&&value===n.value&&(!tail||mirror.style.textIndent==='0px');
  rest.textContent=tail+(end?'':'\n')+'\u200b';
  mirror.replaceChildren(n.value.slice(end?tail?value.lastIndexOf('\n')+1:at:0,at),rest);
  r.append(mirror);
  const line=rest.getClientRects()[0],box=mirror.getBoundingClientRect(),scale=box.height/mirror.offsetHeight;
  mirror.remove();
  return line&&[end?extent+(line.top-box.bottom)/scale:(line.top-box.top)/scale,line.height/scale];
}
function keepCarets(entries){
  for(const {target:n} of entries){
    if(!n.isConnected){caretResize.unobserve(n);n._caret=null;}
    if(!n.clientHeight)continue;
    const seen=n._caret,view=caretView(n);
    if(seen&&!n.readOnly&&(seen.mirror.style.cssText!==view.mirror.style.cssText||seen.height!==view.height)&&view.extent>view.height){
      const old=caretLine(n,seen),middle=old&&old[0]+old[1]/2-seen.top,line=middle>=0&&middle<seen.height&&caretLine(n,view);
      if(line)n.scrollTo({top:Math.min(line[0],Math.max(n.scrollTop,line[0]+line[1]-view.height)),behavior:'instant'});
    }
    view.top=n.scrollTop;
    n._caret=view;
  }
}
