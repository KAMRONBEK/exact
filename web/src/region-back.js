// Back can open a page whose view this document has not loaded. A link that loads then goes first.
function routeBack(go){
  const below=nav.stack.at(-2)?.[1];
  if(!below||navigation.transition)return;
  /*tx{*/const seq=regionNavSeq,latest=()=>seq===regionNavSeq,back=()=>{regionNavSeq++;go();};
  /*}else{*/const from=nav,moves=regionMoves,back=go,
    latest=()=>nav===from&&moves===regionMoves&&!navigation.transition;
  /*}tx*/if(/*tx{*//*router{*/navMod&&/*}else{*//*}router*//*}else{*//*}tx*/regionViews.has(below))back();
  else Promise.all([regionLoad(below)/*tx{*//*router{*/,loadNav()/*}else{*//*}router*//*}else{*//*}tx*/]).then((/*tx{*//*}else{*//*literal{*/[view]/*}else{*//*}literal*//*}tx*/)=>{
    /*tx{*//*}else{*//*literal{*/regionViews.set(below,view);/*}else{*//*}literal*//*}tx*/
    if(latest())back();
  }).catch(error=>console.error(error));
}
