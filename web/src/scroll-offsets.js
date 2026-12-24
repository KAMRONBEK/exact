function scrollOffsets(node,attrs/*page{*/,adopting=node.isConnected&&!node._offsets/*}else{*//*}page*/){/*page{*/
  const place=(axis,value)=>{
    const page=node.hasAttribute('data-exact-scroll-document')&&!node.closest('[data-route-modal]'),port=page?document.scrollingElement:node;
    if(page&&(adopting&&(location.hash||performance.getEntriesByType('navigation')[0]?.type!=='navigate')||node.closest('[inert]')||!node.getClientRects().length))return;
    if(port[axis]!==value)port[axis]=value;
  };/*}else{*//*}page*/
  for(const axis of ['scrollLeft','scrollTop']){
    const value=attrs[axis];
    if(value===undefined||node._offsets?.[axis]===value)continue;
    (node._offsets??={})[axis]=value;
    if(node.isConnected){
      /*page{*/place(axis,value);/*}else{*/if(node[axis]!==value)node[axis]=value;/*}page*/
    }else queueMicrotask(()=>{if(node.isConnected&&node._offsets[axis]===value)/*page{*/place(axis,value)/*}else{*/node[axis]=value/*}page*/;});
  }
}
