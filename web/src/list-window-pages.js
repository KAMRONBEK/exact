const windowPageKeys=new WeakMap();
function windowPageRows(view,keyFn,emit,site,nodeKey,regionId/*row-content{*/,inputs/*}else{*//*}row-content*/){
  const {chain,length,version,previous}=view,parentKey=site[0]||'';
  let regions=windowPageKeys.get(chain);
  if(!regions)windowPageKeys.set(chain,regions=new Map());
  let table=regions.get(regionId);
  if(!table||table.keyFn!==keyFn||table.version!==version&&table.version!==previous){
    table={keyFn,entries:[],counts:new Map(),bytes:0};
  }
  const {entries,counts}=table,start=entries.length;
  let bytes=table.bytes;
  const src=[],raw=[],delta=new Map(),chunk={start,src,raw};
  for(let i=start;i<length;i++){
    const item=/*indexed{*/[view.at(i),i]/*}else{*/view.at(i)/*}indexed*/,key=keyFn(item,site);
    bytes+=24+(typeof key==='string'?pageSize(key,null).bytes:0);
    if(bytes>/*list.key-budget*/)throw Error('ValueTooLarge');
    const id=JSON.stringify(key);
    const ordinal=delta.get(id)??counts.get(id)??0;
    delta.set(id,ordinal+1);
    raw.push(id+':'+ordinal);
    src.push(item);
  }
  // A refused draft leaves both the key ordinals and their byte count unchanged.
  /*qualified{*/const pre=parentKey&&parentKey!=='[]'?parentKey.slice(0,-1)+',['+regionId+',':'[['+regionId+',';/*}else{*/const pre='r'+regionId+':';/*}qualified*/
  const rows=windowStubs(length,i=>{
    const page=i<start?entries[i]:chunk,j=i-page.start,rk=page.raw[j];
    return {key:nodeKey+pre+/*qualified{*/JSON.stringify(rk)+']]'/*}else{*/rk/*}qualified*/,_i:j,_w:{src:page.src,raw:page.raw,emit,site/*row-content{*/,inputs/*}else{*//*}row-content*/}};
  });
  /*section-roles{*/rows.projectSection=project=>{
    const original=emit;
    emit=(...args)=>original(...args).map(project);
  };/*}else{*//*}section-roles*/
  rows._page=table;
  rows._parent=parentKey;
  rows._publish=before=>{
    if(table.version!==version&&entries.length===start){
      for(const [id,count]of delta)counts.set(id,count);
      for(let i=start;i<length;i++)entries.push(chunk);
      table.bytes=bytes;
      table.version=version;
      regions.set(regionId,table);
    }
    return before._page===table&&before._parent===parentKey?before.length:0;
  };
  return rows;
}
