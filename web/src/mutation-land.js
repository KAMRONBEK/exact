if(hidden/*handlers{*/||!r.isConnected/*}else{*//*}handlers*/)return verdict='Accepted';
pumping=true;
/*handlers{*/let remaining=/*landing.limit*/0;/*}else{*//*}handlers*/
let result='Accepted';
while(result!=='CommitRefused'){
  let m/*queues{*/,q/*}else{*//*}queues*/;
  for(const n of mutations){
    let t=n.due;
    if(Number.isFinite(t)&&t<=sample()&&(!m||t<m.due))m=n;
    /*queues{*/
    t=n.next;
    if(Number.isFinite(t)&&t<=sample()&&(!q||t<q.next))q=n;
    /*}else{*//*}queues*/
  }
  if(!m/*queues{*/&&!q/*}else{*//*}queues*/)break;
  /*handlers{*/if(--remaining<0)return stopLanding();/*}else{*//*}handlers*/
  /*queues{*/if(m&&(!q||m.due<=q.next)){/*}else{*//*}queues*/
    m.due=Infinity;
    result=/*handlers{*/runReply(m)/*}else{*//*kept.handler*/m.then)/*}handlers*/;
  /*queues{*/}else{
    m=q;
    m.next=Infinity;
    result=turn(()=>{
      const head=m.waiting.shift();
      /*preparation{*/
      startSend(m,head);
      /*}else{*/
      m.failure=null;
      head.request=requestFor(head.source,head.args);
      m.active.push(head);
      /*}preparation*/
    });
    if(result==='CommitRefused'){
      m.next=Infinity;
      m.stalled=basis();
    }
  }/*}else{*//*}queues*/
}
pumping=false;
schedule();
return verdict=result;
