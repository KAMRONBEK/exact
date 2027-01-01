const windowKeyCache=new WeakMap();
// Each view captures its own site. Only rows read from that view need a stub.
function windowStubs(length,make){
  const rows=Object.create(Array.prototype);
  rows.length=length;
  return new Proxy(rows,{get(out,k){
    if(k in out||typeof k!=='string')return out[k];
    const i=Number(k);
    if(!Number.isInteger(i)||i<0||i>=length)return;
    return out[i]=make(i);
  }});
}
function windowEach(src,keyFn,emitFn,site,nodeKey,regionId,itemOnly/*row-content{*/,inputs/*}else{*//*}row-content*//*section-gaps{*/,labelled/*}else{*//*}section-gaps*/){
  /*pages{*/if(src.chain)return /*section-gaps{*/Object.assign(/*}else{*//*}section-gaps*/windowPageRows(src,keyFn,emitFn,site,nodeKey,regionId/*row-content{*/,inputs/*}else{*//*}row-content*/)/*section-gaps{*/,{labelled})/*}else{*//*}section-gaps*/;/*}else{*//*}pages*/const parentKey=site[0]||'';
  let entry=itemOnly&&windowKeyCache.get(src);
  const n=src.length;
  const hit=entry&&entry.parentKey===parentKey&&entry.keyFn===keyFn&&entry.regionId===regionId&&entry.nodeKey===nodeKey;
  if(!hit){
    const raw=new Array(n),ids=new Array(n)/*indexed{*/,pairs=new Array(n)/*}else{*//*}indexed*/;
    /*qualified{*/const pre=parentKey&&parentKey!=='[]'?parentKey.slice(0,-1)+',['+regionId+',':'[['+regionId+',';/*}else{*/const pre='r'+regionId+':';/*}qualified*/
    let positions=itemOnly&&new Map();
    for(let i=0;i<n;i++){
      /*indexed{*/pairs[i]=[src[i],i];
      /*}else{*//*}indexed*/const id=ids[i]=keyFn(/*indexed{*/pairs/*}else{*/src/*}indexed*/[i],site);
      if(positions){
        if(Number.isSafeInteger(id)&&!positions.has(id))positions.set(id,i);
        else positions=null;
      }
    }
    let index,full;
    if(positions){
      // Integers have one decimal spelling. Check the entire key to reject another site or ordinal.
      const head=nodeKey+pre/*qualified{*/+'"'/*}else{*//*}qualified*/,tail=':0'/*qualified{*/+'"]]'/*}else{*//*}qualified*/;
      full=i=>{
        raw[i]=ids[i]+':0';
        return head+ids[i]+tail;
      };
      const get=key=>{
        if(typeof key!=='string')return;
        const id=Number(key.slice(head.length,-tail.length));
        if(head+id+tail===key)return positions.get(id);
      };
      index={get,has:key=>get(key)!==undefined,size:n,head,ids};
    }else{
      const counts=new Map();
      for(let i=0;i<n;i++){
        const id=JSON.stringify(ids[i]),ord=counts.get(id)||0;
        counts.set(id,ord+1);
        const rk=id+':'+ord;
        raw[i]=rk;
        ids[i]=nodeKey+pre+/*qualified{*/JSON.stringify(rk)+']]'/*}else{*/rk/*}qualified*/;
      }
      full=i=>ids[i];
    }
    entry={parentKey,keyFn,regionId,nodeKey,raw,full,index/*indexed{*/,pairs/*}else{*//*}indexed*/};
    if(itemOnly)windowKeyCache.set(src,entry);
  }
  const {raw,full,index}=entry;
  const owner={src/*indexed{*/:entry.pairs/*}else{*//*}indexed*/,raw,emit:emitFn,site/*row-content{*/,inputs/*}else{*//*}row-content*/};
  const stub=i=>({key:full(i),_i:i,_w:owner});
  const out=hit||index?windowStubs(n,stub):new Array(n);
  if(!hit&&!index)for(let i=0;i<n;i++)out[i]=stub(i);
  /*section-roles{*/out.projectSection=project=>{owner.emit=(...args)=>emitFn(...args).map(project);};/*}else{*//*}section-roles*/
  /*section-gaps{*/out.labelled=labelled;/*}else{*//*}section-gaps*/if(itemOnly)out._same=entry;
  return out;
}
/*row-content{*/
// Read derives with the same key and temporary scope as a preview of the row.
function windowInputs({_w,_i}){
  if(!_w.inputs)return;
  let row={_w,_i,read:_w.inputs};
  /*list.preview*/
  return row;
}
/*}else{*//*}row-content*/function windowResolve(slot,row){
  if(!row?._w)return row;
  if(!row._r){
    const w=row._w,i=row._i,rk=w.raw[i];
    /*scoped{*/const prev=routeSeen,scope=scopeNew();routeSeen=scope;/*}else{*//*}scoped*//*scoped-ids{*//*suffix{*/const outer=$ids.suffix;$ids.suffix=null;/*}else{*//*}suffix*/$ids.push(rk);/*}else{*//*}scoped-ids*/
    try{row._r=/*row-content{*/row.read?row.read(w.src[i],rk,w.site):/*}else{*//*}row-content*/w.emit(w.src[i],rk,w.site)[0];}
    finally{/*scoped-ids{*/$ids.pop();/*suffix{*/$ids.suffix=outer;/*}else{*//*}suffix*//*}else{*//*}scoped-ids*//*scoped{*/routeSeen=prev;row._scope=scope;/*}else{*//*}scoped*/}
  }
  /*scoped{*/if(slot&&slot._windowScope!==row._scope){scopeRetire(slot._windowScope,row._scope);slot._windowScope=row._scope;}/*}else{*//*}scoped*/
  return row._r;
}
function windowClearStub(row){
  if(row?._w){row._r=null;/*scoped{*/row._scope=null;/*}else{*//*}scoped*/}
}
