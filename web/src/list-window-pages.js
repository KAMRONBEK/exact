const windowPageKeys=new WeakMap();
function windowPageRows(view,keyFn,emit,site,nodeKey,regionId){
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
  const rows=Object.create(Array.prototype);
  /*section-roles{*/rows.projectSection=project=>{
    const original=emit;
    emit=(...args)=>original(...args).map(project);
  };/*}else{*//*}section-roles*/
  rows.length=length;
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
  // Old windows keep their length and captured site. Only accessed positions need stubs.
  /*qualified{*/const pre=parentKey&&parentKey!=='[]'?parentKey.slice(0,-1)+',['+regionId+',':'[['+regionId+',';/*}else{*/const pre='r'+regionId+':';/*}qualified*/
  return new Proxy(rows,{get(out,k){
    if(k in out||typeof k!=='string')return out[k];
    const i=Number(k);
    if(!Number.isInteger(i)||i<0||i>=length)return;
    const page=i<start?entries[i]:chunk,j=i-page.start,rk=page.raw[j];
    return out[i]={key:nodeKey+pre+/*qualified{*/JSON.stringify(rk)+']]'/*}else{*/rk/*}qualified*/,_i:j,_w:{src:page.src,raw:page.raw,emit,site}};
  }});
}
