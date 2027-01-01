/*owned{*/function $sourceCall(fn,args,receiver){
  const pure=fn.pure===true, value=Reflect.apply(fn,receiver,args);
  if(!pure)return value;
  if(value instanceof ReadableStream)value.cancel().catch(()=>{});
  else if(typeof value?.then==='function')Promise.resolve(value).catch(()=>{});
  else return value;
  throw TypeError('A pure source must return a synchronous value');
}
/*}else{*//*}owned*/// Readers belong to committed requests. Retire after commit so rollback leaves
// the previous reader live. A late module may return a stream after retirement.
const $readers=new Map();
function $retireSources(all=false){/*script{*/
  if(all){
    hidden=true;
    $retireScopes();
  }/*}else{*//*}script*/
  for (const [i,{seq,reader}] of $readers) {
    if (all||/*paged{*/(i.live?!i.live():resources[i]?.seq!==seq)/*}else{*/resources[i]?.seq!==seq/*}paged*/) {
      $readers.delete(i);
      reader.cancel().catch(()=>{});
    }
  }
}
addEventListener('pagehide',e=>{if(!e.persisted)$retireSources(true)});
r.addEventListener('exact-retire',()=>{hidden=true;$retireSources(true)});
async function $sourceResult(i, seq, value, settle){
  /*script{*/const iterator=typeof value?.next==='function';
  if(!iterator/*wasm{*/&&!(value instanceof ReadableStream)/*}else{*//*}wasm*/)return settle(true,value);
  const source=/*wasm{*/iterator?value:value.getReader()/*}else{*/value/*}wasm*/;
  let cancel=false;
  value=/*wasm{*/!iterator?source:/*}else{*//*}wasm*/{read:()=>source.next(),async cancel(){await source.return?.();}};
  /*}else{*//*client{*/const iterator=value instanceof $clientReader;
  if(!iterator&&!(value instanceof ReadableStream))return settle(true,value);
  /*}else{*/if (!(value instanceof ReadableStream)) return settle(true,value);/*}client*//*}script*/
  if (hidden || /*paged{*/(i.live?!i.live():resources[i]?.seq!==seq)/*}else{*/resources[i]?.seq!==seq/*}paged*/) return value.cancel().catch(()=>{});
  let reader;
  try {
    reader=/*script{*/value/*}else{*//*client{*/iterator?value.getReader(i):/*}else{*//*}client*/value.getReader()/*}script*/;
    $readers.set(i,{seq,reader});/*client{*/
    if(iterator&&reader.signal.aborted)return reader.abort();/*}else{*//*}client*/
    for (;;) {
      const {done,value}=await reader.read();
      if ($readers.get(i)?.reader!==reader) break;
      if (done) {
        if (/*paged{*/i.live?resources[i.resource].active===i:/*}else{*//*}paged*/resources[i]?.pending) settle(false,Error("Stream ended without a reply"));
        break;
      }
      settle(true,value);/*iterator{*/
      if($readers.get(i)?.reader!==reader)break;
      if(/*paged{*/i.live?!i.live():/*}else{*//*}paged*/iterator&&resources[i]?.failed){
        /*script{*/cancel=true;/*}else{*/reader.cancel().catch(()=>{});/*}script*/
        break;
      }/*}else{*//*}iterator*//*script{*/
      // An always-ready generator must let the browser paint and handle input.
      await (globalThis.scheduler?.yield?.()??new Promise(resolve=>setTimeout(resolve,0)));
      if($readers.get(i)?.reader!==reader)break;/*}else{*//*}script*/
    }
  } catch (e) {
    /*iterator{*/if(iterator){
      if($readers.get(i)?.reader!==reader)return;
      /*script{*/cancel=true;/*}else{*/reader.cancel().catch(()=>{});/*}script*/
    }
    /*}else{*//*}iterator*/settle(false,e);
  } finally {
    /*script{*/if ($readers.get(i)?.reader===reader) {
      $readers.delete(i);
      $retireScopes();
      if(cancel)reader.cancel().catch(()=>{});
    }/*}else{*/reader?.releaseLock();
    if ($readers.get(i)?.reader===reader) $readers.delete(i);/*}script*/
  }
}
