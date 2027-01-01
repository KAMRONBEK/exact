// A browser stops a snapping scroll only where an element with a snap position is. Empty elements
// hold the positions of the items near the offset, near the place a script scrolls to, and at both
// ends. They keep their keys, so an item can be built or removed without a move.
function windowMarks(state,offset){
  const {node,port,next:rows,pitch,offsetAt,rowAt,snap,marks,to}=state,count=rows.length,inset=state.inset??0;
  // The browser chooses where a fling ends when it starts. The fastest one on Android runs about 7,200 pixels.
  const reach=8000,block=Math.floor(Math.max(0,offset)/reach),index=y=>rowAt(Math.max(0,y));
  const spans=[[index((block-1)*reach),index((block+2)*reach)+1],[0,1],[count-1,count]];
  if(to!==undefined)spans.push([index(to-port.clientHeight)-1,index(to+2*port.clientHeight)+1]);
  /*goals{*/// A strip can call scrollIntoView on a mounted item outside all three bands.
  const goal=state.keys.get(state.goal);
  if(goal!==undefined)spans.push([goal,goal+1]);
  /*}else{*//*}goals*/const drawn=[pitch/*across{*/,state.gap/*}else{*//*}across*/,inset,...spans].join();
  if(state.marked===rows&&state.drawn===drawn)return;
  state.marked=rows;
  state.drawn=drawn;
  if(!marks.isConnected){
    // In WebKit, inserting a slot during a wheel step can snap the port twice.
    // A measured rail still needs to move its end when the last items grow.
    if(state.exact)state.rail.style.contain='size layout';
    marks.ariaHidden='true';
    node.append(marks);
  }
  marks.style.cssText='position:absolute;overflow-anchor:none;pointer-events:none;'+
    (/*across{*/state.across?'inset-block:0;width:0;left:':/*}else{*//*}across*/'inset-inline:0;height:0;top:')+inset+'px';
  const old=state.held,held=state.held=new Map();
  for(const [first,end]of spans)for(let i=Math.max(0,first);i<Math.min(end,count);i++){
    const {key}=rows[i];
    if(held.has(key))continue;
    let mark=old?.get(key);
    if(!mark){
      mark=document.createElement('div');
      mark._k=key;
      mark._card=()=>state.slots.get(state.keys.get(key))?.firstElementChild;
      marks.append(mark);
    }
    held.set(key,mark);
    const at=offsetAt(i),size=offsetAt(i+1)-at/*across{*/-(i+1<count?state.gap:0)/*}else{*//*}across*/;
    // An item that is not displayed has no gap after it, and no snap position.
    const style='position:absolute;'+(/*across{*/state.across?'inset-block:0;left:'+at+'px;width:':/*}else{*//*}across*/
      'inset-inline:0;top:'+at+'px;height:')+size+'px;'+(size<0?'display:none':snap);
    if(mark.getAttribute('style')!==style)mark.setAttribute('style',style);
  }
  if(old)for(const [key,mark]of old)if(!held.has(key))mark.remove();
}
