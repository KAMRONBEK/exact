// The store of `host.web.pictureCache` (LLP 1162.003 D4). `caches` exists only in a secure context.
// Without it, or when it refuses, each picture comes from the server.
const PICTURE_COUNT=4096,PICTURE_BYTES=134217728,PICTURE_SAVES=64;
let pictureAccount,pictureLogin=0,pictureCleared,pictureSaving;
// The pictures that are not saved yet, by key. A row can come back before the browser has saved one.
const pictureWaiting=new Map();
// Before a turn sends its requests. A page also starts here, so an empty account clears the store
// that another visit left. A reply for the account before it is not saved.
function observeAccount(){
  const account=read()[/*account*/];
  if(account===pictureAccount)return;
  pictureAccount=account;pictureLogin++;pictureWaiting.clear();
  if(!account)pictureCleared=(async()=>{await pictureCleared;await caches.delete(PICTURE_STORE);})().catch(()=>{});
}
/*refresh{*/// Gates consume the refresh set. Mark each new request before a field's blur can run another
// turn. An entry's `forced` also holds for a resource that just reopened.
function pictureGates(run){
  if(!forced.size)return run();
  const fresh=[...forced];
  run();
  for(const i of fresh)for(const j of resources[i].members??[i]){
    const entry=resources[j].active;
    if(entry?.request?.kept)entry.fresh=true;
  }
}
/*}else{*//*}refresh*/// Lets the transport ask the store before it sends the request of `entry`.
function askStore({request,fresh}){
  const {url,kept}=request,account=pictureAccount,login=pictureLogin;
  if(account)request.ask=async options=>{
    const {signal}=options;
    let keep;
    try{
      await pictureCleared;
      signal.throwIfAborted();
      // Clearing the store orphans this handle, so what is still written to it is never read.
      const store=await caches.open(PICTURE_STORE);
      signal.throwIfAborted();
      const key=location.origin+'/?'+encodeURIComponent(JSON.stringify([account,kept,url]));
      if(fresh){
        pictureWaiting.delete(key);
        // A write already in progress must finish before we discard the picture.
        const discard=()=>store.delete(key);
        await (navigator.locks?navigator.locks.request(PICTURE_STORE,{signal},discard):discard());
      }else{
        const waiting=pictureWaiting.get(key);
        const hit=waiting?new Response(waiting.picture):await store.match(key);
        signal.throwIfAborted();
        if(hit&&login===pictureLogin)return hit;
      }
      if(navigator.locks)keep=picture=>!signal.aborted&&login===pictureLogin&&savePicture(store,key,picture);
    }catch{}
    signal.throwIfAborted();
    const response=await fetch(url,options);
    if(keep&&permitsKeeping(response))response.keep=()=>keep(response.picture);
    return response;
  };
}
// The store belongs to one origin, so `Origin` tells no two replies apart.
function permitsKeeping({status,headers}){
  const every=(name,allows)=>(headers.get(name)||'').split(',').every(part=>allows(part.trim().toLowerCase()));
  return status===200&&every('vary',name=>!name||name==='origin'||name==='accept-encoding')
    &&every('cache-control',part=>!/^(?:no-store|no-cache)(?:\s*=|$)|^max-age\s*=\s*"?0+"?$/.test(part));
}
function savePicture(store,key,picture){
  pictureWaiting.set(key,{store,picture});
  pictureSaving??=Promise.resolve().then(savePictures);
}
// Count once per batch while no other tab can spend the same room.
async function savePictures(){
  try{
    while(pictureWaiting.size)await navigator.locks.request(PICTURE_STORE,saveBatch);
  }catch(error){
    pictureWaiting.clear();
    console.warn('Cannot save pictures. '+error);
  }finally{pictureSaving=null;}
}
async function saveBatch(){
  const login=pictureLogin;
  let room;
  for(let n=0;n<PICTURE_SAVES&&pictureWaiting.size&&login===pictureLogin;n++){
    const [key,entry]=pictureWaiting.entries().next().value;
    const {store,picture}=entry,{size}=picture;
    try{
      if(!room||!room.count||room.bytes<size)room=await makeRoom(store,size);
      if(pictureWaiting.get(key)!==entry)continue;
      room.count--;room.bytes-=size;
      // The size is on the key, because `keys` reads no picture.
      await store.put(new Request(key,{headers:{'exact-size':size}}),new Response(picture));
    }catch(error){console.warn('Cannot save a picture. '+error);}
    finally{if(pictureWaiting.get(key)===entry)pictureWaiting.delete(key);}
  }
}
// `keys` gives the oldest first. A full store loses a sixteenth, so that not every save counts.
async function makeRoom(store,size){
  const keys=await store.keys(),sizes=keys.map(key=>+key.headers.get('exact-size'));
  let count=keys.length,bytes=sizes.reduce((sum,size)=>sum+size,0);
  if(count>=PICTURE_COUNT||bytes+size>PICTURE_BYTES)
    for(let i=0;i<keys.length&&(count>PICTURE_COUNT*15/16||bytes+size>PICTURE_BYTES*15/16);i++){
      await store.delete(keys[i]);count--;bytes-=sizes[i];
    }
  return {count:PICTURE_COUNT-count,bytes:PICTURE_BYTES-bytes};
}
