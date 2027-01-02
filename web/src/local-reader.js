const localAll=Object.values(localWindows);
const localName='exact:'+JSON.stringify([localBase,localApp]),localPrefix=localName+':interrupted:';
let localEdit=[],localDB,localChannel,localClosed=false;
let localOpening;
const localLatest=new Map();
function localMadeKey(){
  return localEdit.key;
}
function localPoint(w,op,value,names,pending,failure){
  const row=op==='Remove'?{[w.key]:value}:Object.fromEntries(names.map((name,i)=>[name,value[i]]));
  if(op==='Add')localEdit.key=row[w.key]=Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,'0')).join('');
  localEdit.push({w,op,row,pending,failure});
}
function localCommit(){
  if(!localEdit.length)return;
  const edit=localEdit;
  localActive.set(edit,null);
  for(const p of edit)if(p.pending!==undefined)localLatest.set(p.pending,edit);
  localRun([...new Set(edit.map(p=>p.w))],edit);
  queueMicrotask(()=>turn(()=>{
    for(const p of edit)if(localLatest.get(p.pending)===edit){
      write(p.pending,true);
      write(p.failure,null);
    }
  }));
}
async function localConnect(){
  try{
    const db=await localOpen(localName);
    try{await localResume(db);}catch(e){db.close();throw e;}
    localDB=db;
    db.onversionchange=db.onclose=()=>{
      db.close();
      if(localDB===db){
        localDB=null;
        for(const w of localAll)w.ready=false;
        localReload();
      }
    };
    return db;
  }finally{localOpening=null;}
}
async function localRun(windows,points=[]){
  let result=[],failure=null,damaged;
  try{
    const db=localDB||await(localOpening??=localConnect());
    if(localClosed&&!localActive.has(points))return;
    result=await localTransaction(db,windows,points,windows.some(w=>!w.ready));
    for(const w of windows)w.ready=true;
    if(points.length&&!localClosed)localChannel?.postMessage(1);
  }catch(e){
    localActive.delete(points);
    damaged=e.damaged;
    failure=['storage',e.name==='QuotaExceededError'?'Storage is full. Free space and try again.':
      e.name==='VersionError'?'Open the newer publication to use these rows.':
      e instanceof DOMException?'Allow site storage and try again.':e.message,String(e.name)];
  }
  if(localClosed)return;
  turn(()=>{
    for(const w of windows)if(!failure||!points.length||!w.ready||damaged){
      write(w.pending,false);
      write(w.current,!failure);
      write(w.failure,failure);
    }
    for(const {w,total,start,values} of result){
      w.start=start;
      w.total=total;
      write(w.slot,values);
    }
    for(const p of points)if(localLatest.get(p.pending)===points){
      localLatest.delete(p.pending);
      write(p.pending,false);
      write(p.failure,failure);
    }
  });
}
function localReload(){
  if(!localClosed)for(const w of localAll)localRun([w]);
}
function localScroll(w,state){
  const y=state.port===state.node?state.port.scrollTop:-state.rail.getBoundingClientRect().top;
  const start=w.start||0,pitch=state.pitch,top=start*pitch,end=state.offsetAt(128);
  const at=y<top?Math.floor(y/pitch):y>=end?start+128+Math.floor((y-end)/pitch):start+state.rowAt(y);
  const seek=Math.min(Math.max(0,at-48),Math.max(0,w.total-128));
  if(seek!==(w.seek||0)&&(at<start+24||at>=start+80)){
    w.seek=seek;
    localRun([w]);
  }
}
function localRestore(event){
  if(event.persisted)localReload();
}
// A discarded document cannot run IndexedDB callbacks. Hand off only
// transactions still waiting for those callbacks, each with its original IDs.
function localSave(){
  const id=Array.from(crypto.getRandomValues(new Uint32Array(4))).join('.');
  localStorage.setItem(localPrefix+id,JSON.stringify([...localActive.keys()]));
  for(const tx of localActive.values())tx?.abort();
  localActive.clear();
}
async function localResume(db){
  let keys;
  try{keys=Object.keys(localStorage);}catch{return;}
  keys=keys.filter(key=>key.startsWith(localPrefix));
  if(!keys.length)return;
  await localTransaction(db,localAll,[],true);
  for(const key of keys){
    const raw=localStorage.getItem(key);
    if(raw===null)continue;
    try{
      for(const [i,points] of JSON.parse(raw).entries()){
        try{
          if(!points.length||points.length>8)throw Error('Invalid interrupted action');
          const windows=new Set();
          for(const p of points){
            const w=localAll.find(w=>w.name===p.w.name);
            if(!w||w.key!==p.w.key||w.order!==p.w.order||w.desc!==p.w.desc||
              JSON.stringify(w.fields)!==JSON.stringify(p.w.fields)||
              !['Add','Put','Set','Remove'].includes(p.op)||typeof p.row[w.key]!=='string')
              throw Error('Interrupted action does not match this publication');
            p.w=w;
            windows.add(w);
          }
          await localTransaction(db,[...windows],points,false,[key,i]);
        }catch(e){
          if(e instanceof DOMException&&e.name!=='ConstraintError'||e.damaged)throw e;
          console.error(e);
        }
      }
    }catch(e){
      if(e instanceof DOMException||e.damaged)throw e;
      console.error(e);
    }
    localStorage.removeItem(key);
    await localRequest(db.transaction('catalog','readwrite').objectStore('catalog').delete(key));
    localChannel?.postMessage(1);
  }
}
function localHandoff(event){
  if(event.newValue&&event.key?.startsWith(localPrefix)){
    localDB?.close();
    localDB=null;
    localReload();
  }
}
function localClose(event){
  if(event.persisted)return;
  if(event.type==='pagehide'&&localActive.size){
    try{localSave();}catch(e){console.error(e);}
  }
  localClosed=true;
  if(localOpening)localOpening.then(db=>db.close(),()=>{});
  else localDB?.close();
  localChannel?.close();
  removeEventListener('storage',localHandoff);
  removeEventListener('pageshow',localRestore);
  removeEventListener('focus',localReload);
  removeEventListener('pagehide',localClose);
}
addEventListener('storage',localHandoff);
addEventListener('pagehide',localClose);
addEventListener('pageshow',localRestore);
addEventListener('focus',localReload);
r.addEventListener('exact-retire',localClose,{once:true});
try{
  localChannel=new BroadcastChannel(localName);
  localChannel.onmessage=localReload;
}catch{}
localReload();
