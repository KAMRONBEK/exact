function pageFinite(value){
  if(Array.isArray(value))return value.every(pageFinite);
  if(value&&typeof value==='object')return Object.values(value).every(pageFinite);
  return typeof value!=='number'||Number.isFinite(value);
}
function pageSame(a,b){
  return a===b||Object.is(a,b)||Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&a.every((v,i)=>pageSame(v,b[i]));
}
// Evaluate the arguments in the turn. Only preparing the request can fail this read alone.
function pageRequest(args,build){
  if(!pageFinite(args))return {refusal:'source argument is not finite'};
  try{return build(args);}
  catch(error){return {refusal:error.message};}
}
function readFailure(row,reason='source argument is not finite'){
  const message=row.source+': '+reason;
  console.error('exact: '+message);
  return ['error',message,''];
}
function pageScalarGate(row,index,force,enabled=row.gate(),args=enabled?row.inputs():null){
  /*reread{*/const previous=row.identity,owed=row.reread;
  if(owed&&!row.active)force=true;
  /*}else{*//*}reread*/if(row.enabled===enabled&&(!enabled||!force&&pageSame(args,row.identity)))return false;
  const refresh=force||row.enabled===false;
  /*reread{*/row.reread=false;
  /*}else{*//*}reread*/row.enabled=enabled;
  row.identity=enabled?args:null;
  row.pending=enabled;
  row.failed=false;
  row.failure=null;
  if(!enabled){row.active=null;return true;}
  const request=pageRequest(args,row.request);
  if(request.refusal){
    row.active=null;
    row.pending=false;
    row.failed=true;
    row.failure=readFailure(row,request.refusal);
  }else if(refresh||!row.active||JSON.stringify(request)!==JSON.stringify(row.active.request)){
    row.active={resource:index,request,forced:refresh};
  }/*reread{*/else if(row.context&&row.active.capability){
    row.reread=owed||!pageSame(previous.slice(-row.context),args.slice(-row.context));
  }/*}else{*//*}reread*/
  return true;
}
