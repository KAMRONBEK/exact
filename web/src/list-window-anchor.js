/*window-kept{*/function windowRestore(state,key,y){
  const a=state?.heights?.leading;
  if(state)state.savedPixel=y;
  if(a?.[0]===key&&/*either-kept-port{*/(a[4]??a[3])/*}else{*//*document-kept-port{*/a[4]/*}else{*/a[3]/*}document-kept-port*//*}either-kept-port*/===y){
    state.savedPixel=undefined;
    state.arm=false;
    if(state.indexed!==state.next)return;
    const next=windowOffset(state,a[1],a[2]);
    if(next!==undefined)return /*either-kept-port{*/y+(next/*padded{*/+(state.inset??0)/*}else{*//*}padded*/-a[3])/*}else{*//*document-kept-port{*/y+(next-a[3])/*}else{*/next/*padded{*/+(state.inset??0)/*}else{*//*}padded*//*}document-kept-port*//*}either-kept-port*/;
  }
  return y;
}
/*}else{*/function windowAnchor(node){
  const state=windowLists.get(node),rows=state?.rows;
  if(!rows?.length)return;
  const {port,rail,offsetAt,rowAt}=state,at=/*padded{*/(/*}else{*//*}padded*//*either-port{*/port===node?port.scrollTop:-rail.getBoundingClientRect().top/*}else{*//*document-port{*/-rail.getBoundingClientRect().top/*}else{*/port.scrollTop/*}document-port*//*}either-port*//*padded{*/)-(state.inset??0)/*}else{*//*}padded*/;
  const i=rowAt(at);
  if(at>=0&&rows[i])return [rows[i].key,at-offsetAt(i),i];
}/*}window-kept*/
function windowOffset({/*window-kept{*//*}else{*/next,/*}window-kept*/keys,offsetAt},key,within/*window-kept{*//*}else{*/,rows,i/*}window-kept*/){
/*window-kept{*/  const i=keys.get(key);
/*}else{*/  if(rows===next)i=keys.get(key);
  else if(rows?.[i]?.key!==key)i=rows?.findIndex(row=>row.key===key);
/*}window-kept*/  if(i>=0)return offsetAt(i)+within;
}
