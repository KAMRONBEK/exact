function readerSelection(node,local,source){
  const prefix=document.createRange();
  prefix.setStart(node,0);
  function offset(container,pos,end){
    prefix.setEnd(container,pos);
    let i=prefix.toString().length;
    if(node._ranges){
      let last=0;
      for(const [length,a,b] of node._ranges){
        if(i<length||(i===length&&end)){
          if(source&&(a==null||b-a!==length))return;
          return a==null?last:Math.min(a+i,b);
        }
        i-=length;
        if(b!=null)last=b;
      }
      return last;
    }
    return i;
  }
  const atEnd=source&&local.startContainer.nodeType===3&&local.startOffset===local.startContainer.length;
  const start=offset(local.startContainer,local.startOffset,atEnd);
  const end=local.collapsed?start:offset(local.endContainer,local.endOffset,true);
  if(start===undefined||end===undefined)return;
  const rects=local.collapsed?[]:Array.from(local.getClientRects(),b=>[b.x,b.y,b.width,b.height,false,false]);
  return [local.toString(),start,end,rects];
}
