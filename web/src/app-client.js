// The instance of app.ts that the sources of `dataActor` share, from their first call until
// navigation is reset (LLP 1192 D1). It has the host of js/ts-build/src/exact-actor.mjs, so it can
// do nothing after its end.
const $clientSources=new Set(/*sources*/),$clientSockets=/*sockets*/;
let $client=null;
// The actor can end between a call and the first read of its result.
class $clientReader{
  constructor(iterator,signal){
    this.iterator=iterator;
    this.signal=signal;
  }
  getReader(i){
    this.abort=()=>{
      $readers.delete(i);
      this.cancel().catch(()=>{});
    };
    this.signal.addEventListener('abort',this.abort);
    return this;
  }
  read(){return this.iterator.next();}
  releaseLock(){if(this.abort)this.signal.removeEventListener('abort',this.abort);}
  async cancel(){
    this.releaseLock();
    // Unsubscribe before a pending next() can finish, even on a quiet socket.
    await this.iterator.return?.();
  }
}
// A mutation or a page of results ends in a later task than the values that were ready before it. A
// hidden tab delays timers, but not messages.
const $clientTask=()=>new Promise(done=>{
  const {port1,port2}=new MessageChannel();
  port1.onmessage=()=>{port1.close();done();};
  port2.postMessage(0);
});
function $clientOpen(){
  const end=new AbortController(),{signal}=end,calls=new Set(),timers=new Map(),sockets=new Map(),limit=1<<20;
  let last=0,run;
  const still=()=>{if(signal.aborted)throw Error('[js:retired]');};
  // The length in UTF-8, or at least the number of characters when the data fits into `room` anyway.
  const bytes=(data,room)=>data.byteLength??(data.length*3>room?new Blob([data]).size:data.length);
  const timer=(delay,repeats)=>{
    const id=++last,due=()=>{if(!repeats)timers.delete(id);run(id);};
    timers.set(id,(repeats?setInterval:setTimeout)(due,delay));
    return id;
  };
  const host=(name,...args)=>{
    still();
    const id=args[0],row=sockets.get(id);
    switch(name){
      case '@actor.set':
        run=args[2];
        if(timers.size>=256)throw RangeError('dataActor has 256 timers waiting. Clear one before setting another');
        return timer(id,args[1]);
      // The turn of a socket without a grant, which fails also when no timer is left.
      case '@actor.fail':return timer(0);
      case '@actor.clear':clearTimeout(timers.get(id));timers.delete(id);return 0;
      case '@actor.open':run=args[2];return open(id,args[1]);
      case '@actor.buffered':return row?.socket.bufferedAmount??0;
      case '@actor.close':row?.socket.close(args[1],args[2]);return 0;
      case '@actor.send':{
        const room=16*limit-(row?.socket.bufferedAmount??0),size=bytes(args[1],Math.min(limit,room));
        if(size>limit)throw RangeError('A WebSocket message takes at most 1 MiB');
        if(size>room)throw RangeError('16 MiB wait to leave this WebSocket. Read bufferedAmount before you send');
        row?.socket.send(args[1]);
        return 0;
      }
    }
  };
  function open(url,protocols){
    const {protocol,host}=new URL(url),at=protocol+'//';
    // As host_strictly_under in grants/src/subsumes.rs: no label of the name is empty.
    if(/^\.|\.\./.test(host)||!$clientSockets.some(g=>g===protocol||g===at+host||g.startsWith(at+'*.')&&host.endsWith(g.slice(at.length+1))))return false;
    if(sockets.size===8)throw RangeError('dataActor has 8 sockets open. Close one before opening another');
    const id=++last,socket=new WebSocket(url,protocols?protocols.split(','):[]);
    // A connection that ended without a closing handshake has the code 1006 (RFC 6455, 7.1.5).
    const lose=why=>{drop(socket);try{run(id,why,'error');}finally{sockets.delete(id);if(!signal.aborted)run(id,'','close',1006);}};
    sockets.set(id,{socket,lose});
    socket.binaryType='arraybuffer';
    socket.onopen=()=>run(id,socket.protocol,'open');
    socket.onmessage=({data})=>bytes(data,limit)>limit?lose('A WebSocket message exceeds 1 MiB'):run(id,data,'message');
    socket.onclose=({code,reason})=>{
      if(code===1006)return lose('The WebSocket connection failed');
      sockets.delete(id);
      run(id,reason,'close',code);
    };
    return id;
  }
  function drop(socket){
    socket.onopen=socket.onmessage=socket.onclose=null;
    socket.close(1000);
  }
  // The browser keeps no page with an open socket for a return, or closes the socket itself.
  const hide=()=>{for(const {socket} of sockets.values())drop(socket);};
  // Each loss is a turn of its own, because the first one can end the client.
  const show=()=>{for(const {socket,lose} of sockets.values())if(!socket.onclose)queueMicrotask(()=>signal.aborted||lose('The page was suspended'));};
  addEventListener('pagehide',hide,{signal});
  addEventListener('pageshow',show,{signal});
  const ready=$clientCode().then(app=>{still();return app.create({signal,host});});
  const client={
    call:(name,args,reading)=>new Promise((resolve,reject)=>{
      calls.add(reject);
      ready.then(app=>{
        still();
        const result=app[name](...args);
        if(reading&&typeof result?.next==='function'){
          // Hand off the iterator before a reset can reject this call.
          resolve(new $clientReader(result,signal));
          return;
        }
        return result;
      }).finally(()=>reading===true||$clientTask()).then(resolve,reject).finally(()=>calls.delete(reject));
    }),
    end(){
      end.abort(Error('[js:retired]'));
      for(const id of timers.values())clearTimeout(id);
      hide();
      for(const reject of calls)reject(Error('[js:retired]'));
    },
  };
  // A later call can load the module again.
  ready.catch(()=>{if($client===client)$clientEnd();});
  return client;
}
function $clientEnd(){$client?.end();$client=null;/*trusted{*/$page=null;/*}else{*//*}trusted*/$appModP?.then(m=>m['exact:close']?.(),()=>{});}
/*restart{*/// Invalidate the whole family if one member still depends on the client.
function $clientRestart(readers=$readers){
  for(const [i,row]of resources.entries()){
    if(row.family!=null||!$clientSources.has(row.source)||row.pageLimit)continue;
    const rows=row.members??[i],open=rows.some(j=>readers.has(j));
    if(!open&&!rows.some(j=>resources[j].pending))continue;
    for(const j of rows){
      const read=resources[j];
      read.lastKey=read.signature=read.previousArgs=null;
      // The gate of another resource can read `current` before this one asks again.
      read.pending=read.enabled;
      // The values can belong to the person who signed out.
      if(open){
        read.value=read.initial();
        row.answered=null;
      }
    }
  }
}
/*}else{*//*}restart*//*guards{*/// The other tab has signed out even if this one cannot change its history entry.
function $clientFence(move){
  /*restart{*/if(!$client)return turn(move);
  const readers=new Set($readers.keys());
  $clientEnd();
  const leave=refused=>turn(()=>{$clientRestart(readers);move(refused);});
  if(leave(false)==='CommitRefused')leave(true);
  /*}else{*/$clientEnd();
  turn(move);
  /*}restart*/
}
/*}else{*//*}guards*//*reset{*/// Before the committed turn sends, so that its own calls reach the next client.
function $clientTurn(){if($client&&$ended())$clientEnd();}
/*}else{*//*}reset*/addEventListener('pagehide',({persisted})=>{if(!persisted)$clientEnd();});
r.addEventListener('exact-retire',$clientEnd);
const $clientCode=()=>$appModP??=/*load*/.catch(e=>{$appModP=null;throw e;});
// The other sources. They have no timers and no sockets.
/*trusted{*/let $page;
function $pageSources(){return $page??=$clientCode().then(app=>app.create({signal:new AbortController().signal}))/*bind*/.catch(e=>{$page=null;throw e;});}
/*}else{*/const $pageSources=()=>$clientCode().then(app=>app.create({}))/*bind*/;
/*}trusted*/async function /*loader*/(name,reading){
  return $clientSources.has(name)?{[name]:(...args)=>($client??=$clientOpen()).call(name,args,reading)}:$pageSources();
}
