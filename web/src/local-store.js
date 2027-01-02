function localRequest(request){
  return new Promise((resolve,reject)=>{
    request.onsuccess=()=>resolve(request.result);
    request.onerror=()=>reject(request.error);
  });
}
async function localOpen(name){
  const request=indexedDB.open(name,1);
  request.onupgradeneeded=()=>{
    const db=request.result;
    db.createObjectStore('catalog').add({},'collections');
    db.createObjectStore('rows',{keyPath:['name','id']}).createIndex('order',['name','rank','tie'],{unique:true});
  };
  return localRequest(request);
}
function localCheck(condition){
  if(!condition)throw Object.assign(Error('The saved collection is damaged. Restore a backup before editing.'),{damaged:true});
}
function localPosition(w,row){
  const encode=text=>new TextEncoder().encode(text);
  const tie=encode(row[w.key]),value=row[w.order];
  let rank;
  if(typeof value==='number')rank=w.desc?-value:value;
  else if(!w.desc)rank=encode(value);
  else{
    // The terminator sorts after every complemented UTF-8 byte, including zero's complement.
    const bytes=encode(value);
    rank=new Uint8Array(bytes.length*2+1);
    bytes.forEach((b,i)=>{rank[2*i+1]=255-b;});
    rank[bytes.length*2]=1;
  }
  return {name:w.name,id:row[w.key],rank,tie,row};
}
function localValues(w,row,writing){
  const valid=(v,[kind,arg])=>kind==='?'?v===null||valid(v,arg):
    kind==='n'?Number.isFinite(v):typeof v===(kind==='b'?'boolean':'string');
  return w.fields.map(([field,type])=>{
    if(!Object.hasOwn(row,field)||!valid(row[field],type)){
      if(writing)throw Error('The write has an invalid value for '+field+'. Correct it and try again.');
      localCheck(false);
    }
    return row[field];
  });
}
function localRead(w,entry){
  localCheck(entry?.row&&entry.rank!=null&&entry.tie instanceof Uint8Array);
  const values=localValues(w,entry.row);
  const pos=localPosition(w,entry.row);
  localCheck(typeof pos.rank==='number'?Number.isFinite(entry.rank):entry.rank instanceof Uint8Array);
  localCheck(entry.name===w.name&&entry.id===pos.id&&!indexedDB.cmp(pos.rank,entry.rank)&&!indexedDB.cmp(pos.tie,entry.tie));
  return values;
}
function localRange(w){
  return IDBKeyRange.bound([w.name],[w.name,[]]);
}
async function localSchema(w,rows,catalog,install){
  const shape={key:w.key,order:w.order,desc:w.desc,fields:w.fields.map(([name,type])=>[name,type])};
  const saved=Object.hasOwn(catalog,w.name)?catalog[w.name]:undefined;
  if(Object.hasOwn(catalog,w.name))localCheck(saved?.shape&&Number.isSafeInteger(saved.count));
  const range=localRange(w),count=saved?.count??0;
  localCheck(await localRequest(rows.count(range))===count&&
    (!count||await localRequest(rows.index('order').count(range))===count));
  const old=saved?.shape;
  const same=(a,b)=>{
    try{return JSON.stringify(a)===JSON.stringify(b);}catch{localCheck(false);}
  };
  if(same(old,shape))return false;
  const incompatible=()=>{throw Error('Open the publication that matches the saved collection before editing.');};
  if(old){
    const type=t=>Array.isArray(t)&&(t.length===1&&['s','n','b'].includes(t[0])||
      t.length===2&&t[0]==='?'&&type(t[1]));
    localCheck(Array.isArray(old.fields)&&old.fields.every(f=>Array.isArray(f)&&
      f.length===2&&typeof f[0]==='string'&&type(f[1])));
    const fields=new Map(old.fields);
    localCheck(fields.size===old.fields.length&&fields.get(old.key)?.[0]==='s'&&
      fields.has(old.order)&&typeof old.desc==='boolean');
  }
  if(!install)incompatible();
  if(old){
    if(old.key!==w.key||old.order!==w.order||old.desc!==w.desc)incompatible();
    const added=new Map(w.fields.map(f=>[f[0],f]));
    for(const [name,type] of old.fields){
      if(!same(added.get(name)?.[1],type))incompatible();
      added.delete(name);
    }
    for(const field of added.values())if(field.length!==3)incompatible();
    if(added.size){
      const request=rows.openCursor(localRange(w));
      for(let cursor=await localRequest(request);cursor;cursor=await localRequest(request)){
        const entry=cursor.value;
        for(const [key,,value] of added.values()){
          localCheck(entry.row&&!Object.hasOwn(entry.row,key));
          Object.defineProperty(entry.row,key,{value,enumerable:true,writable:true,configurable:true});
        }
        localRead(w,entry);
        await localRequest(cursor.update(entry));
        cursor.continue();
      }
    }
  }
  Object.defineProperty(catalog,w.name,{value:{shape,count:saved?.count??0},enumerable:true,configurable:true});
  return true;
}
async function localApply(rows,p,catalog){
  const {w,op,row}=p,id=row[w.key],key=[w.name,id];
  const old=await localRequest(rows.get(key));
  if(old!==undefined)localRead(w,old);
  const state=catalog[w.name];
  if(op==='Remove'){
    if(old)state.count--;
    return localRequest(rows.delete(key));
  }
  if(op==='Set'&&!old)throw Error('This row no longer exists. Select another row.');
  const next=op==='Set'?{...old.row,...row}:row;
  localValues(w,next,true);
  if(!old)state.count++;
  const entry=localPosition(w,next);
  await localRequest(op==='Add'?rows.add(entry):rows.put(entry));
}
async function localWindow(rows,w,total){
  const order=rows.index('order'),range=localRange(w);
  localCheck(Number.isSafeInteger(total)&&total>=0);
  const start=Math.max(0,Math.min(w.seek||0,total-128));
  let from=range;
  if(start){
    const request=order.openKeyCursor(range);
    const cursor=await localRequest(request);
    localCheck(cursor);
    cursor.advance(start);
    const at=await localRequest(request);
    localCheck(at);
    from=IDBKeyRange.bound(at.key,range.upper);
  }
  const entries=await localRequest(order.getAll(from,128));
  localCheck(entries.length===Math.min(total,128));
  return {w,total,start,values:entries.map(e=>localRead(w,e))};
}
const localActive=new Map();
async function localTransaction(db,windows,points,install,receipt){
  const edit=install||points.length;
  const tx=db.transaction(['catalog','rows'],edit?'readwrite':'readonly',{durability:edit?'strict':'default'});
  if(points.length&&!receipt)localActive.set(points,tx);
  const done=new Promise((resolve,reject)=>{
    tx.oncomplete=resolve;
    tx.onabort=()=>reject(tx.error||Error('Storage interrupted. Reopen the page.'));
  });
  try{
    const rows=tx.objectStore('rows'),meta=tx.objectStore('catalog');
    localCheck(rows.indexNames.contains('order'));
    const catalog=await localRequest(meta.get('collections'));
    localCheck(catalog&&Object.getPrototypeOf(catalog)===Object.prototype);
    if(receipt){
      const [key,index]=receipt;
      if(localStorage.getItem(key)===null||await localRequest(meta.get(key))>=index)return done;
      await localRequest(meta.put(index,key));
    }
    let changed=false;
    for(const w of windows)if(await localSchema(w,rows,catalog,install))changed=true;
    for(const p of points){
      await localApply(rows,p,catalog);
    }
    if(changed||points.length)await localRequest(meta.put(catalog,'collections'));
    const result=[];
    for(const w of windows)result.push(await localWindow(rows,w,catalog[w.name].count));
    tx.commit();
    localActive.delete(points);
    await done;
    return result;
  }catch(error){
    localActive.delete(points);
    try{tx.abort();}catch{}
    await done.catch(()=>{});
    throw error;
  }
}
