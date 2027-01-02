function pageResource(row){
  return Object.defineProperty(row,'value',{get(){return pageView(this,-1).value;}});
}
function pageReset(row){
  row.chunks=[];
  row.count=0;
  row.size=null;
  row.views=new Map();
  row.version={};
  row.previous=null;
}
function pages(options){
  const row=pageResource({...options,identity:null,demandMore:false,demandRetry:false,generation:0,active:null,
    pending:false,failed:false,failure:null,committed:0,current:false,cursor:null,hasMore:false,capped:false,
    pendingMore:false,failedMore:false,failureMore:null});
  pageReset(row);
  return row;
}
function pageRestore(row){
  row.chunks.length=row.count;
  for(const view of row.views.values())if(view.items!==row.chunks)view.items.length=view.length;
}
function pageView(row,field){
  const {chunks:chain,count,version,previous,views}=row;
  const old=views.get(field);
  if(old?.version===version)return old;
  const items=field===-1?chain:old?.items??[];
  let length=field===-1?count:old?.length??0;
  if(field!==-1){
    for(let n=old?.count??0;n<count;n++){
      const chunk=chain[n][field];
      if(length+chunk.length+2*count>pageSteps)throw Error('IterationLimit');
      for(const item of chunk)items[length++]=item;
    }
  }
  const view={chain,count,version,previous,items,length,at(i){
    if(i<0)i+=length;
    return i>=0&&i<length?items[i]:undefined;
  }};
  Object.defineProperty(view,'value',{get(){return this.aggregate??=items.slice(0,length);}});
  views.set(field,view);
  return view;
}
function pageDemand(index,demand){
  const row=resources[index];
  if(demand==='more')row.demandMore=true;
  else row.demandRetry=true;
}
/*page.scalar*/function pageGate(row,index,enabled=row.gate()){
  if(typeof enabled!=='boolean')throw Error('invalid pagination gate');
  const key=enabled?row.query():null;
  if(enabled&&!Array.isArray(key))throw Error('invalid pagination query key');
  const reopen=row.enabled===false,reset=row.generation===0||!cacheEqual(key,row.identity);
  /*page-stream{*/if(row.queuedMore&&!row.active&&!row.follow){
    row.queuedMore=false;
    row.demandMore=true;
  }
  /*}else{*//*}page-stream*/const refresh=forced.delete(index),more=row.demandMore;
  const retry=row.demandRetry&&!reset&&(row.failed||row.failedMore);
  row.demandMore=row.demandRetry=false;
  row.enabled=enabled;
  if(reset){
    row.identity=key;
    row.active=null;
    pageReset(row);
    row.committed=0;
    row.cursor=row.failure=row.failureMore=null;
    row.current=row.pending=row.failed=row.pendingMore=row.failedMore=row.capped=row.hasMore=false;
  }
  /*page-stream{*/if(reset||refresh)row.reads=row.follow=row.queuedMore=null;
  else if(row.follow&&!row.active){
    pageAgain(row,index,row.follow.page,row.follow.cursor);
    row.follow=null;
    return true;
  }else if(retry&&row.reads){
    if(row.active)return false;
    const page=row.reads.findIndex(r=>r?.failure);
    const old=row.reads[page];
    row.reads=row.reads.slice();
    row.reads[page]={next:old.next};
    pageFailures(row);
    pageAgain(row,index,page,old.cursor);
    return true;
  }
  /*}else{*//*}page-stream*/const head=reset||refresh||retry&&row.failed;
  // The page asked for before or during a refresh follows the new first page.
  const waits=!reset&&enabled&&row.hasMore&&(head?row.pendingMore:row.pending&&more&&!row.pendingMore);
  if(head)row.generation++;
  if(!enabled)return reset;
  /*page-stream{*/if(!head&&waits&&row.reads)row.queuedMore=true;
  /*}else{*//*}page-stream*/if(!head&&waits)return row.pendingMore=true;
  if(!head&&(row.active||row.failed||!row.hasMore||!(row.failedMore?retry:more)))return false;
  const cursor=head?null:row.cursor;
  row.failed=row.failedMore=false;
  row.failure=row.failureMore=null;
  row.pending=head;
  row.pendingMore=!head||waits;
  const request=row.request(cursor);
  row.active={resource:index,request,forced:retry||refresh||reopen,
    generation:head?row.generation:row.committed,page:head?0:row.count,cursor};
  if(request?.refusal)pageAnswer(row,row.active,{failure:readFailure(row,request.refusal)});
  return true;
}
function pageAnswer(row,entry,answer){
  const tail=entry.page!==0;
  /*page-stream{*/const previous=row.reads?.[entry.page];
  // A refused replacement has no reader yet, but still belongs to the live chain.
  const tracked=$readers.has(entry)||row.reads;
  const replace=tracked&&(previous?.next!==undefined||tail&&entry.page<row.count);
  if(!replace){
  /*}else{*//*}page-stream*/if(row.active!==entry||entry.generation!==(tail?row.committed:row.generation))return;
  if(tail&&(entry.page!==row.count||!equal(entry.cursor,row.cursor)))return;
  /*page-stream{*/}
  /*}else{*//*}page-stream*/if(answer.value===pageOverflow)throw Error('ValueTooLarge');
  let failure=answer.failure;
  const size=failure?null:pageSize(answer.value,tail/*page-stream{*/&&!replace/*}else{*//*}page-stream*/?row.size:null);
  const next=failure?null:row.next(answer.value,entry.cursor);
  if(!pageFinite(next))throw Error('non-finite pagination cursor');
  if(tail&&!failure&&equal(next,entry.cursor))failure=['pagination','non-advancing pagination cursor',''];
  /*page-stream{*/if(tracked){
    row.reads=row.reads?.slice()??[];
    const {page,cursor}=entry;
    if(failure){
      row.queuedMore=false;
      if(row.active===entry){
        row.active=null;
        if(!tail)row.pending=false;
        row.pendingMore=false;
      }
      failure=[failure[0],`page ${page+1}: ${failure[1]}`,failure[2]];
      row.reads[page]={cursor,next:previous?.next,failure};
      pageFailures(row);
      return;
    }
    row.reads[page]={entry,next};
    if(replace){
      if(row.active===entry){
        row.active=null;
        row.pending=row.pendingMore=false;
      }
      // Never edit a retained chunk or view in place. A refused turn restores both.
      const chunks=row.chunks.slice();
      chunks[page]=answer.value;
      // Keep a slot for every requested page, even one still waiting for its first reply.
      const depth=Math.max(row.reads.length,(row.active?.page??0)+1);
      if(page+1<depth&&!equal(previous?.next,next)){
        row.reads.length=page+1;
        if(row.active?.page>page)row.active=null;
        row.follow=next===null?null:{page:page+1,cursor:next};
        row.pendingMore=!!(row.follow||row.active?.page);
        if(next===null)chunks.length=page+1;
        else row.reads.length=depth;
        pageFailures(row);
      }
      pageReset(row);
      row.chunks=chunks;
      row.count=chunks.length;
      for(const chunk of chunks)row.size=pageSize(chunk,row.size);
      row.check?.(row);
      if(page+1===row.count)pageCursor();
      return;
    }
  }
  /*}else{*//*}page-stream*/row.active=null;
  row.demandMore=!tail&&!failure&&row.pendingMore;
  row.pending=row.pendingMore=false;
  if(!failure){
    if(tail){
      row.previous=row.version;
      row.version={};
      row.views=new Map(row.views);
    }else{
      pageReset(row);
      row.current=true;
      row.committed=entry.generation;
    }
    row.size=size;
    row.chunks[row.count++]=answer.value;
    row.check?.(row);
    /*page-stream{*/return pageCursor();
  }
  function pageCursor(){
    /*}else{*//*}page-stream*/row.cursor=next;
    row.capped=next!==null&&row.count===row.pageLimit;
    row.hasMore=next!==null&&!row.capped;
    return;
  }
  if(tail){
    row.failedMore=true;
    row.failureMore=failure;
  }else{
    row.failed=true;
    row.failure=failure;
  }
}
/*page-stream{*/function pageFailures(row){
  row.failure=row.reads[0]?.failure??null;
  row.failureMore=row.reads.find((r,i)=>i>0&&r?.failure)?.failure??null;
  row.failed=!!row.failure;
  row.failedMore=!!row.failureMore;
}
function pageAgain(row,resource,page,cursor){
  const request=row.request(cursor);
  row.active={resource,page,cursor,request,generation:row.generation,forced:true};
  row.pending=page===0;
  row.pendingMore=page!==0;
  if(request?.refusal)pageAnswer(row,row.active,{failure:readFailure(row,request.refusal)});
}
/*}else{*//*}page-stream*/// Reserve children before expansion. An omitted optional field still
// occupies one position, as does each occurrence of a shared module value.
const pageOverflow=Symbol();
function pageDecoder(decode){
  return function(value/*page-stream{*/,entry/*}else{*//*}page-stream*/){
    const prefix=this?.active?.page/*page-stream{*/&&(!entry||entry.page===this.count)/*}else{*//*}page-stream*/?this.size:null;
    let nodes=prefix?.nodes??1,bytes=prefix?.bytes??0,overBytes=false;
    const charge=n=>{if((nodes+=n)>maxNodes)throw Error('ValueTooLarge');};
    const text=v=>{
      try{bytes=pageSize(v,{bytes,nodes:0}).bytes;return v;}
      catch(error){overBytes=true;throw error;}
    };
    try{charge(1);return decode(value,charge,text);}
    catch(error){
      // Decoding precedes the turn. Refuse an oversized aggregate
      // inside the turn, after the capability and cursor checks.
      if(overBytes||nodes>maxNodes)return pageOverflow;
      throw error;
    }
  };
}
// Module arrays can override iteration or grow as an index is read.
function pageList(input,decode,charge,maximum=Infinity,path){
  const length=input.length;
  if(!Number.isSafeInteger(length)||length<0)throw Error('ValueTooLarge');
  charge(length);
  if(length>maximum)throw Error(path+': list length '+length+' exceeds the declared maximum '+maximum);
  const items=new Array(length);
  for(let i=0;i<items.length;i++)items[i]=decode(input[i]);
  return items;
}
/*page-app{*/
function releasePageApp(entry){
  entry.started=true;
  const current=()=>/*page.login*/!hidden&&/*page-stream{*/(/*}else{*//*}page-stream*/resources[entry.resource].active===entry/*page-stream{*/||
    resources[entry.resource].reads?.[entry.page]?.entry===entry&&$readers.has(entry))/*}else{*//*}page-stream*/;
  /*page-stream{*/entry.live=current;
  /*}else{*//*}page-stream*/const source=resources[entry.resource].source;
  const settle=answer=>{
    /*page.slide*/if(!current())return;
    const apply=()=>pageAnswer(resources[entry.resource],entry,answer);
    if(turn(apply)==='CommitRefused'&&current()){
      // The answer is spent even if the view also refuses the failure.
      pageAnswer(resources[entry.resource],entry,{failure:['error',$appMessage(turn.error),'']});
      turn(()=>{});
    }
  };
  return /*page-stream{*/pageRead(entry,
    /*}else{*//*}page-stream*/$appLoad(source,current).then(mod=>current()?mod[source](...entry.request.pageArgs):null)/*page-stream{*/,
    /*}else{*/.then(/*}page-stream*/value=>{
    if(!current())return;
    const row=resources[entry.resource];
    let decoded;
    try{decoded=row.decode(value/*page-stream{*/,entry/*}else{*//*}page-stream*/);}
    catch(error){return settle({failure:['shape',source+': /*misfit*/'+$appMessage(error),'']});}
    settle({value:decoded});
  },error=>settle({failure:[$appCode(error),source+': '+$appMessage(error),'']}));
}
/*page-stream{*/function pageRead(entry,call,receive,fail){
  return call.then(v=>$sourceResult(entry,entry,v,(ok,value)=>ok?receive(value):fail(value)),fail);
}
/*}else{*//*}page-stream*//*}else{*//*}page-app*/
