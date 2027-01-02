// Resources that ask one `latest-value` stream the same question read one call of it, and the last
// one to leave aborts it. `engine/core-engine/src/data/subscriptions.rs` has the same rule.
const moduleStreams=new Map();
// The resources that the last turn refreshed, by their index in the plan.
let moduleRefreshed=new Set();
const moduleReads=entry=>resources[entry.resource]?.active===entry;
// Commit one value for all `readers` in one turn. If that turn is refused, each takes it alone, as it
// takes a failure.
// Return those that cannot, each with its error.
function moduleTake(readers,v){
  if(readers.length>1&&/*fails{*/!(v instanceof Error)&&/*}else{*//*}fails*/turn(()=>{
    for(const {resource}of readers){
      const row=resources[resource];
      row.value=row.decode(v);row.pending=false;row.failed=false;row.failure=null;
    }
  })==='Accepted')return [];
  return readers.flatMap(entry=>{
    // The turn of one reader can close the next.
    if(moduleReads(entry))try{moduleSample(entry,v);}catch(error){return [[entry,error]];}
    return [];
  });
}
function moduleShare(entry,open){
  const {module,args}=entry.request,key=JSON.stringify([module,args]);
  let stream=moduleStreams.get(key);
  // A refresh of a reader opens a new call for every reader. One that left and returns only joins.
  const opens=!stream||moduleRefreshed.has(resources[entry.resource].family??entry.resource)&&
    [...stream.readers].some(e=>e.resource===entry.resource);
  if(!stream)moduleStreams.set(key,stream={readers:new Set(),joined:[]});
  const {readers}=stream,live=()=>[...readers].filter(moduleReads);
  const leave=()=>{
    if(live().length)return;
    stream.call.abort();
    if(moduleStreams.get(key)===stream)moduleStreams.delete(key);
  };
  const drop=([reader,error])=>{readers.delete(reader);moduleRefuse(reader,error);leave();};
  readers.add(entry);
  entry.controller.signal.addEventListener('abort',()=>{
    // The turn that cancels a request can also refresh it. Know the reader until then.
    queueMicrotask(()=>readers.delete(entry));
    leave();
  });
  if(!opens){
    // Resources that join together take the latest value together.
    if(stream.joined.push(entry)===1)queueMicrotask(()=>{
      /*slide{*/slideFlush();/*}else{*//*}slide*/const joined=stream.joined.splice(0).filter(moduleReads);
      if('latest' in stream)moduleTake(joined,stream.latest).forEach(drop);
    });
    return;
  }
  stream.call?.abort();
  stream.joined=[];
  delete stream.latest;
  const call=stream.call=new AbortController();
  const end=settle=>{
    if(call.signal.aborted)return;
    moduleStreams.delete(key);
    stream.joined=[];
    for(const reader of live())if(moduleReads(reader))settle(reader);
  };
  open(call.signal,v=>{
    /*slide{*/slideFlush();/*}else{*//*}slide*/const taking=live();
    if(call.signal.aborted||!taking.length)return;
    const refused=moduleTake(taking,v);
    if(refused.length===taking.length)throw refused[0][1];
    stream.latest=v;
    // The turn of one reader can open the gate of another, which then still waits for the value.
    stream.joined=stream.joined.filter(reader=>!taking.includes(reader));
    refused.forEach(drop);
  }).then(
    v=>end(reader=>complete(reader.capability,{status:200,body:JSON.stringify(v??null)})),
    error=>end(reader=>moduleRefuse(reader,error)));
}
