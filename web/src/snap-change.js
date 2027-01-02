// The `id` of an element and the key of the innermost loop row around it. A row's path ends with its
// key as JSON and the number of its repetition, `"B":0`. A component or an outlet adds a step, `["u",0]`
// or `:u0`. An outlet can hold more steps. Only row keys contain a colon.
// An adopted node can have only its site in `data-k`, so the climb goes on until a row is found.
// A fixed `id` in a loop has the element's site and row after it on the page, as `card@7:%5B...%5D`.
function snapTarget(n){
  if(!n)return null;
  const id=/*marks{*/(n._card?n._card()?.id??'':n.id)/*}else{*/n.id/*}marks*//*embedded{*/.replace(__own,'')/*}else{*//*}embedded*/.replace(/@\d+:%5B\S*%5D$/,'');
  for(let e=n;e&&e!==r;e=e.parentElement){
    let path=(e._k??e.dataset?.k)?.match(/^n\d+(.+)$/)?.[1];
    if(path?.[0]==='[')path=JSON.parse(path).flat(Infinity).findLast(part=>typeof part==='string'&&part.includes(':'));
    const key=path?.match(/("(?:[^"\\]|\\.)*"|[^":]+):\d+(?::[us]\d+)*$/)?.[1];
    if(key)return [id,String(JSON.parse(key))];
  }
  return [id,null];
}
// The element whose snap position is nearest to the offset at rest, on the block and the inline axis.
// The first one in the document wins a tie, as in Chromium.
function snapTargets(n){
  const css=getComputedStyle(n),[axis,strict]=css.scrollSnapType.split(' '),box=n.getBoundingClientRect();
  const rtl=css.direction==='rtl',px=(value,length)=>(parseFloat(value)||0)*(value.endsWith('%')?length/100:1);
  const ports=[
    ['y','block','Top','Bottom',box.top+n.clientTop,n.clientHeight,n.scrollTop,0,n.scrollHeight-n.clientHeight],
    ['x','inline','Left','Right',box.left+n.clientLeft,n.clientWidth,n.scrollLeft,rtl?n.clientWidth-n.scrollWidth:0,rtl?0:n.scrollWidth-n.clientWidth]
  ].map(([x,logical,near,far,edge,length,offset,low,high])=>{
    if(![x,logical,'both'].includes(axis))return null;
    const from=edge+px(css['scrollPadding'+near],length),to=edge+length-px(css['scrollPadding'+far],length);
    return {x,near,far,from,to,low:low-offset,high:high-offset,best:strict==='mandatory'?Infinity:(to-from)/3+.5,node:null};
  });
  for(const node of n.querySelectorAll('*')){
    const style=getComputedStyle(node);
    if(style.scrollSnapAlign==='none'||!node.getClientRects().length)continue;
    let owner=node.parentElement;
    while(owner!==n&&!/auto|scroll|hidden/.test(getComputedStyle(owner).overflow))owner=owner.parentElement;
    if(owner!==n)continue;
    const [block,inline=block]=style.scrollSnapAlign.split(' '),rect=node.getBoundingClientRect();
    ports.forEach((port,i)=>{
      const align=i?inline:block;
      if(!port||align==='none')return;
      const start=rect[port.near.toLowerCase()]-px(style['scrollMargin'+port.near],0)-port.from;
      const end=rect[port.far.toLowerCase()]+px(style['scrollMargin'+port.far],0)-port.to;
      // An element larger than the scroller may rest at any offset where it fills it.
      const by=end>start?Math.min(Math.max(0,start),end)
        :align==='center'?(start+end)/2:(align==='start')===(i&&rtl)?end:start;
      const distance=Math.abs(Math.min(Math.max(by,port.low),port.high));
      if(distance+.5<port.best){port.best=distance;port.node=node;}
    });
  }
  return ports.map(port=>port?.node??null);
}
function attachSnap(n,run){
  // A frame later, as `scroll` and `scrollend` are, so that the three keep their order.
  /*marks{*/
  // The item is built by then. It and its mark are one target, with the key of its slot.
  let last;
  const item=nodes=>nodes.map(node=>node?._card?node._k:node?.parentElement?.dataset.k?.match(/^w:(.*)/s)?.[1]??node);
  const send=nodes=>requestAnimationFrame(()=>{
    const now=item(nodes);
    if(now.every((target,i)=>target===last?.[i]))return;
    last=now;
    run({target:n,snapped:nodes.map(snapTarget),stopPropagation(){}});
  });
  /*}else{*/const send=nodes=>{
    const snapped=nodes.map(snapTarget);
    requestAnimationFrame(()=>run({target:n,snapped,stopPropagation(){}}));
  };/*}marks*/
  let was;
  if('onscrollsnapchange' in n){
    // Chromium also sends the event for the first layout and for the first rows, which change nothing.
    let scrolled=false;
    requestAnimationFrame(()=>requestAnimationFrame(()=>{
      was=snapTargets(n);/*marks{*/last=item(was);/*}else{*//*}marks*/
      n.addEventListener('scroll',()=>{scrolled=true},{passive:true,once:true});
    }));
    n.addEventListener('scrollsnapchange',e=>{
      if(e.target!==n)return;
      const now=[e.snapTargetBlock,e.snapTargetInline];
      if(scrolled||was?.some((node,i)=>node&&node!==now[i]))send(now);
      if(was)was=now;
    });
    return;
  }
  requestAnimationFrame(()=>{was??=snapTargets(n)/*marks{*/;last??=item(was)/*}else{*//*}marks*/});
  // The capture phase comes before the listener of `scrollend`.
  n.addEventListener('scrollend',e=>{
    if(e.target!==n)return;
    const now=snapTargets(n);
    if(was&&now.some((node,i)=>node!==was[i]))send(now);
    was=now;
  },true);
}
