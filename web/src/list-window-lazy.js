const windowKeyCache=new WeakMap();
function windowEach(src,keyFn,emitFn,site,nodeKey,regionId,itemOnly){
  /*pages{*/if(src.chain)return windowPageRows(src,keyFn,emitFn,site,nodeKey,regionId);/*}else{*//*}pages*/const parentKey=site[0]||'';
  let entry=itemOnly&&windowKeyCache.get(src);
  let raw,full;
  if(entry&&entry.parentKey===parentKey&&entry.keyFn===keyFn&&entry.regionId===regionId&&entry.nodeKey===nodeKey){
    raw=entry.raw;full=entry.full;
  }else{
    const n=src.length,counts=new Map();
    raw=new Array(n);full=new Array(n);
    /*qualified{*/const pre=parentKey&&parentKey!=='[]'?parentKey.slice(0,-1)+',['+regionId+',':'[['+regionId+',';/*}else{*/const pre='r'+regionId+':';/*}qualified*/
    for(let i=0;i<n;i++){
      const id=JSON.stringify(keyFn(src[i],site)),ord=counts.get(id)||0;
      counts.set(id,ord+1);
      const rk=id+':'+ord;
      raw[i]=rk;
      full[i]=nodeKey+pre+/*qualified{*/JSON.stringify(rk)+']]'/*}else{*/rk/*}qualified*/;
    }
    entry={parentKey,keyFn,regionId,nodeKey,raw,full};
    if(itemOnly)windowKeyCache.set(src,entry);
  }
  const owner={src,raw,emit:emitFn,site};
  const n=src.length,out=new Array(n);
  for(let i=0;i<n;i++)out[i]={key:full[i],_i:i,_w:owner};
  /*section-roles{*/out.projectSection=project=>{owner.emit=(...args)=>emitFn(...args).map(project);};/*}else{*//*}section-roles*/
  if(itemOnly)out._same=entry;
  return out;
}
function windowResolve(slot,row){
  if(!row?._w)return row;
  if(!row._r){
    const w=row._w,i=row._i,rk=w.raw[i];
    /*scoped{*/const prev=routeSeen,scope=scopeNew();routeSeen=scope;/*}else{*//*}scoped*//*scoped-ids{*/$ids.push(rk);/*}else{*//*}scoped-ids*/
    try{row._r=w.emit(w.src[i],rk,w.site)[0];}
    finally{/*scoped-ids{*/$ids.pop();/*}else{*//*}scoped-ids*//*scoped{*/routeSeen=prev;row._scope=scope;/*}else{*//*}scoped*/}
  }
  /*scoped{*/if(slot&&slot._windowScope!==row._scope){scopeRetire(slot._windowScope,row._scope);slot._windowScope=row._scope;}/*}else{*//*}scoped*/
  return row._r;
}
function windowClearStub(row){
  if(row?._w){row._r=null;/*scoped{*/row._scope=null;/*}else{*//*}scoped*/}
}
