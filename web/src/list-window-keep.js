function windowKeep(state,rows,keys){
  const signature=JSON.stringify(keys);
  if(state.next===rows&&state.authoredKeys===signature)return;
  state.authoredKeys=signature;
  const pins=[];
  /*lazy{*/const index=rows._same?.index;
  if(index){
    for(const key of new Set(keys)){
      const i=index.findItem(key);
      if(i!==undefined)pins.push(i);
    }
    pins.sort((a,b)=>a-b);
  }else{
  /*}else{*//*}lazy*/  const requested=new Set(keys.filter(k=>k!=null).map(k=>JSON.stringify(k)+':0'));
    if(requested.size)for(let i=0;i<rows.length;i++){
      const row=rows[i],key=row._w?.raw[row._i]??windowItemKey(row.key);
      if(requested.delete(key))pins.push(i);
      if(!requested.size)break;
    }
  /*lazy{*/}
  /*}else{*//*}lazy*/state.requestPins=pins.some(i=>!state.slots.has(i)||state.rows?.[i]?.key!==rows[i].key);
  const changed=state.authoredPins?.join()!==pins.join();
  state.authoredPins=pins;
  if(changed&&state.next===rows)windowBand(state.node,state);
}
