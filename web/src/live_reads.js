// Reads over live sources (LLP 1016.004). A quiet ask never becomes the row's active
// request, so the page does not show it as pending. This state is outside the turn's
// snapshot: a refused turn does not undo an ask.
const feeds=new Map();
// By server, whether it has answered a held ask. False once only a plain ask got an answer.
const feedHolds=new Map();
/*writes{*/let feedWrites=[];/*}else{*//*}writes*/
/*servers{*/// The origin that a request goes to. An argument can name the server of a source.
const feedServer=request=>request?.url&&new URL(request.url,location).origin;/*}else{*//*}servers*/
function feedWait(f,ms){
  clearTimeout(f.timer);
  f.timer=/*deadline*/(()=>{if(feedStart(f))release();},ms);
}
// A set timer marks a feed that is due. On a hidden page it stays due until the page returns.
function feedStart(f){
  const row=resources[f.index];
  f.entry=null;
  f.timer||=-1;
  if(hidden||document.hidden||!r.isConnected)return false;
  clearTimeout(f.timer);
  f.timer=0;
  let request=/*request*/;
  /*servers{*/f.server=feedServer(request);/*}else{*//*}servers*/
  // A browser's own limit is far above the wait. A source's `timeout` may not be.
  // After a write the answer is likely new, and a held ask to another origin can cost one
  // more round trip, for its preflight.
  f.held=!f.plain&&f.tag&&!f.lost&&feedHolds.get(/*servers{*/f.server/*}else{*/row.origin/*}servers*/)!==false/*limit{*/&&!(request.timeout<10000)/*}else{*//*}limit*/&&feedRoom(f,new URL(request.url,location).origin+'/');
  if(f.held)request={...request,headers:[...request.headers,['If-None-Match',f.tag],['Prefer','wait=7']]};
  f.asked=performance.now();
  f.entry={resource:f.index,request,forced:true};
  /*writes{*/f.stale=false;/*}else{*//*}writes*/
  return true;
}
// Whether the server may hold one more ask. HTTP/1.1 gives a host six connections in all
// windows together, so there a page has one ask held. HTTP/2 and 3 share a connection. The
// protocol of another origin shows only if its server sends `Timing-Allow-Origin`.
function feedRoom(f,origin){
  return [...feeds.values()].every(o=>o===f||!o.entry||!o.held||/*servers{*/o.server!==f.server/*}else{*/resources[o.index].origin!==resources[f.index].origin/*}servers*/)
    ||performance.getEntriesByType('resource').some(e=>e.name.startsWith(origin)&&/^h[23]/.test(e.nextHopProtocol));
}
// The quiet asks that belong in the request book after a turn.
function feedAsks(){
  // Only a declared source, which a number names, can change what a server answers.
  /*writes{*/const declared=e=>e.source>=0,writes=mutations.flatMap(m=>m.active).filter(declared),
    sent=writes.some(e=>!feedWrites.includes(e)),
    settled=!sent&&feedWrites.some(e=>!writes.includes(e)),
    // The next queued write leaves in this task, and the read follows that one.
    queued=mutations.some(m=>!m.active.length&&m.stalled===null&&m.waiting.some(declared));
  feedWrites=writes;
  /*}else{*//*}writes*/resources.forEach((row,index)=>{
    const f=feeds.get(index);
    if(row.entries||/*invalid*/!row.enabled||![/*live*/].includes(row.family??index)){
      clearTimeout(f?.timer);
      feeds.delete(index);
      return;
    }
    if(row.active){
      if(f?.open===row.active)return/*writes{*/ f.stale||=settled/*}else{*//*}writes*/;
      clearTimeout(f?.timer);
      feeds.set(index,{index,open:row.active,/*servers{*/server:feedServer(row.active.request),/*}else{*//*}servers*/failures:0});
    }else if(!f){
      // The page was built with this answer.
      const built={index,failures:0};
      feeds.set(index,built);
      feedStart(built);
    }/*writes{*/else if(f.entry){
      // The server may hold an ask that the write does not concern for all of the wait.
      if(settled&&!f.stale&&f.held){
        f.plain=true;
        feedWait(f,Math.max(0,f.asked+1000-performance.now()));
      }
      f.stale||=settled;
    }else if(f.timer&&!f.failures){
      // An ask made now would likely be out when the write settles.
      if(sent)feedWait(f,1000);
      else if(settled&&!queued)f.plain=true,feedStart(f);
    }/*}else{*//*}writes*/
  });
  return [...feeds.values()].flatMap(f=>f.entry||[]);
}
function feedRetry(f){
  f.tag=null;
  feedWait(f,Math.min(1000*2**f.failures++,30000));
}
// The page could not show an answer. The next one may be no different, so back off.
function feedRefused(entry){
  const f=/*writes{*/entry.mutation===undefined&&/*}else{*//*}writes*/feeds.get(entry.resource);
  if(!f?.timer)return;
  f.failures=f.before;
  feedRetry(f);
}
// Decode a reply and schedule the next ask. Undefined when the page already shows the
// answer, when a write made it old, or when the failure is the first in a row and an answer
// is on screen.
function feedAnswer(entry,reply){
  const f=/*writes{*/entry.mutation===undefined&&/*}else{*//*}writes*/feeds.get(entry.resource),
    row=resources[entry.resource],quiet=f?.entry===entry,{kind,status}=reply,ok=!kind&&status>=200&&status<300,
    /*servers{*/server=f?f.server:row&&feedServer(entry.request),/*}else{*//*}servers*/passing=kind?kind!=='Refused':ok||status>=500||status===408||status===429;
  // Reads that wait two seconds or more for this server ask now. An ask that follows an
  // answer comes every second and says nothing new about them.
  if(ok&&(!quiet||f.failures))for(const other of feeds.values()){
    if(!other.timer||other.failures<2||/*servers{*/other.server!==server/*}else{*/resources[other.index].origin!==row?.origin/*}servers*/)continue;
    other.failures=0;
    feedWait(other,0);
  }
  if(!f)return decodeReply(entry,reply);
  f.entry=null;
  // The server holds the ask that follows a plain one at once.
  const plain=f.plain&&reply.etag;
  f.plain=false;
  // The answer on screen still holds. One with the same tag may have another body. RFC 9110
  // 13.1.2 gives a POST 412 for a GET's 304.
  const held=quiet&&f.held,same=held&&(status===304||status===412)||quiet&&ok&&f.tag&&reply.etag===f.tag,out=held?performance.now()-f.asked:0;
  // A server can show its tag and refuse the headers of a held ask, in the preflight or by a
  // status. The plain ask that follows tells that from a lost connection.
  if(ok||same){
    if(held)feedHolds.set(/*servers{*/server/*}else{*/row.origin/*}servers*/,true);
    else if(f.lost&&!feedHolds.has(/*servers{*/server/*}else{*/row.origin/*}servers*/))feedHolds.set(/*servers{*/server/*}else{*/row.origin/*}servers*/,false);
  }
  f.lost=held&&!ok&&!same;
  // An answer older than a settled write is dropped. A failure that may pass still counts.
  /*writes{*/const stale=f.stale;
  f.stale=false;
  if(stale&&(ok||!passing)){
    f.failures=0;
    if(quiet)f.plain=true,feedStart(f);
    else f.open=row.active={...entry,capability:null,forced:true};
    return void release();
  }
  /*}else{*//*}writes*/f.before=f.failures;
  if(same)return void feedWait(f,out<3500&&!plain?1000:0);
  if(f.lost&&!passing)return void feedWait(f,0);
  const answer=decodeReply(entry,reply);
  if(!answer.failure){
    const changed=JSON.stringify(answer.value)!==JSON.stringify(row.value);
    f.failures=0;
    f.tag=reply.etag;
    // An answer that took this long was held, so the next ask leaves at once.
    const [wait,long]=quiet&&changed?[250,250]:[1000,3500];
    feedWait(f,out<long&&!plain?wait:0);
    return !quiet||changed||row.failed?answer:undefined;
  }
  if(passing){
    feedRetry(f);
    if(quiet&&f.failures===1)return;
  }
  return answer;
}
// The page or its connection is back, so earlier failures say nothing about the next ask. A
// hidden page has the server hold nothing.
function feedWake(){
  if([...feeds.values()].filter(f=>document.hidden?f.entry&&f.held&&!feedStart(f):
    (f.timer||f.entry)&&(f.failures=0,feedStart(f))).length)release();
}
document.addEventListener('visibilitychange',feedWake);
addEventListener('online',feedWake);
