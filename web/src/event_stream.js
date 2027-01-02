/*family{*/// The callback runs before the gates, so the resource it reads takes the state of its member.
function streamFamily(row){
  const family=resources[row.family];
  family.value=row.value;
  familyRows(family);
}
/*}else{*//*}family*/
// A development page keeps the last status for its tests, without the request or its reader.
function retire(entry){
  /*development{*/book.set(entry.capability,{status:entry.status});/*}else{*/book.delete(entry.capability);/*}development*/
}
/*reconnect{*/
// The request stays pending while it waits. A gate, a refresh or changed arguments retire it.
// Return false if the page refuses to show that it waits.
function reopen(entry,spec,lasted){
  if(lasted>=30000)entry.tries=0;
  const waiting=entry.controller=new AbortController(),
    timer=setTimeout(()=>{entry.controller=null;startEvents(entry,spec);},Math.min(30000,1000*2**(entry.tries??=0)));
  entry.tries++;
  waiting.signal.onabort=()=>{clearTimeout(timer);retire(entry);};
  const row=resources[entry.resource];
  if(row.pending||turn(()=>{row.pending=true;/*family{*/streamFamily(row);/*}else{*//*}family*/})!=='CommitRefused')return true;
  waiting.abort();
  return false;
}
/*}else{*//*}reconnect*/// The request book owns the reader. A callback can retire it even in the
// middle of a network read, so recheck ownership before consuming each line.
async function startEvents(entry,spec){
  const {resource,request}=entry, controller=entry.controller??=new AbortController();
  const current=()=>!hidden&&entry.status==='Pending'&&resources[resource].active===entry;
  let timeout,expired=false,reader,failure=null;
/*reconnect{*/  entry.opened=Infinity;
  // Set while only the connection can fail. Another one cannot repair what the server sent.
  entry.dropped=false;
/*}else{*//*}reconnect*/  function arm(){
    clearTimeout(timeout);
    timeout=setTimeout(()=>{expired=true;controller.abort();},spec.idle);
  }
  function publish(body){
    /*slide{*/slideFlush();/*}else{*//*}slide*/if(current()&&turn(body)!=='Accepted')throw Error('Stream turn refused');
  }
  try {
    arm();
    /*socket{*/if(spec.socket){
      await readSocket(entry,spec,controller.signal,current,publish,arm);
      return;
    }
    /*}else{*//*}socket*//*sse{*/const headers=new Headers(request.headers);
    headers.set('Accept',/*ndjson{*/spec.media/*}else{*/'text/event-stream'/*}ndjson*/);/*reconnect{*/
    entry.dropped=true;/*}else{*//*}reconnect*/
    const response=await fetch(request.url,{method:'GET',headers,signal:controller.signal,
      cache:'no-store',credentials:'omit',redirect:'error'/*development{*/,// `exact test web` answers the stream of this resource.
      eventStream:resources[resource].family??resource/*}else{*//*}development*/});
    clearTimeout(timeout);
    if(!current())return;
    controller.signal.throwIfAborted();/*reconnect{*/
    entry.dropped=response.status>=500||response.status===429;/*}else{*//*}reconnect*/
    if(response.status!==200||!response.body||
        response.headers.get('content-type')?.split(';')[0].trim().toLowerCase()!==/*ndjson{*/spec.media/*}else{*/'text/event-stream'/*}ndjson*/){
      throw Error(/*ndjson{*/'Expected HTTP 200 '+spec.media/*}else{*/'Expected HTTP 200 text/event-stream'/*}ndjson*/);
    }
    reader=response.body.getReader();/*reconnect{*/
    entry.opened=/*development{*/globalThis.exactClock?.now()??/*}else{*//*}development*/performance.now();/*}else{*//*}reconnect*/
    if(spec.open)publish(spec.open);
    const line=new Uint8Array(65536),decoder=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true});
    let data=[],size=0,total=0,skipLF=false,first=true,events=0,bytes=0;
    arm();
    while(current()){
      /*reconnect{*/entry.dropped=true;
      /*}else{*//*}reconnect*/const chunk=await reader.read();
      if(!current())return;
      controller.signal.throwIfAborted();/*reconnect{*/
      entry.dropped=chunk.done;/*}else{*//*}reconnect*/
      if(chunk.done)/*ndjson{*/{
        if(spec.ndjson&&size)throw Error('The last line is not complete');
        break;
      }/*}else{*/break;/*}ndjson*/
      if(!chunk.value.length)continue;
      clearTimeout(timeout);
      for(const byte of chunk.value){
        if(events>=32||bytes>=65536){
          events=bytes=0;
          await new Promise(resolve=>setTimeout(resolve,0));
          if(!current())return;
        }
        bytes++;
        if(skipLF){
          skipLF=false;
          if(byte===10){if(total&&++total>line.length)throw Error('Event exceeds 64 KiB');continue;}
        }
        if(++total>line.length)throw Error('Event exceeds 64 KiB');
        if(byte!==10&&/*ndjson{*/(spec.ndjson||byte!==13)/*}else{*/byte!==13/*}ndjson*/){line[size++]=byte;continue;}
        skipLF=byte===13;
        let text=decoder.decode(line.subarray(0,size));
        size=0;
        if(first){first=false;if(text.charCodeAt(0)===65279)text=text.slice(1);}/*ndjson{*/
        if(spec.ndjson){if(text.trim())data.push(text);text='';}/*}else{*//*}ndjson*/
        if(text===''){
          total=0;
          if(!data.length)continue;
          const value=resources[resource].decode(JSON.parse(data.join('\n')));
          data=[];
          publish(()=>{
            const row=resources[resource];
            row.value=value;
            row.pending=false;/*current{*/
            row.empty=false;/*}else{*//*}current*//*family{*/
            streamFamily(row);/*}else{*//*}family*/
            spec.event();
          });/*reconnect{*/
          entry.tries=0;/*}else{*//*}reconnect*/
          if(!current())return;
          events++;
        }else if(text==='data')data.push('');
        else if(text.startsWith('data:'))data.push(text.slice(text[5]===' '?6:5));
      }
      arm();
    }
/*}else{*//*}sse*/  }catch(error){
    failure=expired?['timeout','Stream idle','']:['error',error.message,''];
  }finally{
    clearTimeout(timeout);
    controller.abort();
    reader?.releaseLock();
    /*slide{*/slideFlush();/*}else{*//*}slide*//*reconnect{*/
    if(spec.reconnect&&entry.dropped&&current()){
      if(reopen(entry,spec,(/*development{*/globalThis.exactClock?.now()??/*}else{*//*}development*/performance.now())-entry.opened))return;
      failure=['error','Stream turn refused',''];
    }/*}else{*//*}reconnect*/
    const ended=current();
    if(ended)entry.status='Consumed';
    retire(entry);
    if(ended){
      const finish=why=>{
        const row=resources[resource];
        row.active=null;/*current{*/
        row.empty=row.pending;/*}else{*//*}current*/
        row.pending=false;
        row.failed=!!why;
        row.failure=why;/*family{*/
        streamFamily(row);/*}else{*//*}family*/
      };
      if(turn(()=>{finish(failure);spec.end?.();})==='CommitRefused'){
        turn(()=>finish(['error','Stream end action refused','']));
      }
    }
  }
}
