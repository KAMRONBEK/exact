function scrollMetrics(id,key){
  return focusById(id,key,node=>{
    const style=getComputedStyle(node);
    if(!node.getClientRects().length||style.visibility!=='visible')return;
    const list=typeof windowLists==='undefined'?null:windowLists.get(node);
    if(list)node=list.port;else/*page{*/ if(node.matches('$page'))node=document.scrollingElement;else/*}else{*//*}page*/ if(!/auto|scroll|hidden/.test(style.overflow))return;
    return [node.scrollLeft,node.scrollTop,node.scrollWidth,node.scrollHeight,node.clientWidth,node.clientHeight];
  },true)??null;
}
