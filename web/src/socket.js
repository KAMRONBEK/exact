function readSocket(entry,spec,signal,current,publish,arm){
  return new Promise((resolve,reject)=>{
    const {resource,request}=entry;
    const protocol=new Headers(request.headers).get('Sec-WebSocket-Protocol');
    const socket=new WebSocket(request.url,protocol?[protocol]:[]);
    /*send{*/entry.connection=socket;
    /*}else{*//*}send*/signal.addEventListener('abort',()=>{
      socket.onopen=socket.onmessage=socket.onerror=socket.onclose=null;
      socket.close(1000);
      reject(signal.reason);
    },{once:true});
    function receive(body){
      if(!current()||signal.aborted)return;
      try{
        body();
        if(current())arm();
      }catch(error){reject(error);}
    }
    socket.onopen=()=>receive(()=>{if(spec.open)publish(spec.open);});
    socket.onmessage=({data})=>receive(()=>{
      if(typeof data!=='string')throw Error('Binary WebSocket message');
      if(data.length>65536||new TextEncoder().encode(data).length>65536)throw Error('Event exceeds 64 KiB');
      const row=resources[resource],value=row.decode(JSON.parse(data));
      publish(()=>{
        row.value=value;
        row.pending=false;/*current{*/
        row.empty=false;/*}else{*//*}current*/
        spec.event();
      });
    });
    socket.onerror=()=>reject(Error('WebSocket connection failed'));
    socket.onclose=event=>event.wasClean&&event.code===1000?resolve():reject(Error('WebSocket closed: '+event.code));
  });
}
/*send{*/
// Bind before gates run. A queued send must never follow a refresh.
function bindSocket(head){
  const index=socketTargets[head.source];
  if(index===undefined)return;
  const socket=resources[index].active?.connection;
  head.socket=socket?.readyState===WebSocket.OPEN?socket:null;
}
function sendSocket(entry){
  const socket=entry.socket;
  entry.socket=null;
  let failure;
  if(!socket||socket.readyState!==WebSocket.OPEN)failure='InvalidStateError';
  else if(socket.bufferedAmount>1048576)failure='QuotaExceededError';
  else {
    try{socket.send(entry.request.body);}
    catch(error){failure=error.name;}
  }
  queueMicrotask(()=>complete(entry.capability,failure?
    {kind:'Error',message:failure}:{status:200,body:'true'}));
}
/*}else{*//*}send*/
