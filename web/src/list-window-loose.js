// The items on the way are measured while the list scrolls. A write to the offset would end that
// scroll at the nearest item, so the content moves instead, and the offset follows at rest.
function windowSlip(state,offset,actual,placing){
  const {node,port,rail,slip=0}=state;
  let by=0;
  if(Math.abs(port.scrollTop-state.asked)>1)state.asked=undefined;
  if(state.scrolling&&'onscrollend' in node&&!state.stays)by=actual-offset;
  else if(slip&&!placing&&!state.glide){
    if(state.calm-->0)state.queue();else by=-slip;
  }
  if(!by)return actual;
  state.slip=slip+by;
  state.inset+=by;
  rail.style.top=state.slip+'px';
  return actual-by;
}
// The browser chose the end of the scroll before it knew the lengths on the way. It stops there,
// which can be between two items by now, and then has to be asked for the nearest one.
function windowSettle(state){
  const {port}=state,y=port.scrollTop;
  // Firefox ends this request with an event of its own, also when the list stays where it is.
  if(state.pressed||state.glide||Math.abs(y-state.asked)<=1)return;
  state.asked=y;
  // A scroll starts within these frames, or the list is at an item.
  state.calm=3;
  // WebKit ignores a request for the current offset. Stay within half a device
  // pixel so a browser that rounds to the nearest pixel can keep the same one.
  port.scrollTo({top:y-.25/devicePixelRatio,behavior:'smooth'});
}
// Rows taller than their estimate move the end that the End key goes to. The rows that come into
// view there are measured before the key is done.
function windowTail(state,y,end){
  const {rows,slots}=state;
  if(end>y)state.jump=Math.ceil(end);
  return end>y||[...slots.keys()].some(i=>!state.measured(rows[i]?.key));
}
