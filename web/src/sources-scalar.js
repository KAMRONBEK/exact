function pageFinite(value){
  if(Array.isArray(value))return value.every(pageFinite);
  return typeof value!=='number'||Number.isFinite(value);
}
function pageArgument(value){
  if(!pageFinite(value))throw Error('source argument is not finite');
  return value;
}
function pageScalarGate(row,index,force,enabled=row.gate(),args=enabled?row.inputs():null){
  /*reread{*/pageArgument(args);
  const previous=row.identity,owed=row.reread;
  if(owed&&!row.active)force=true;
  /*}else{*//*}reread*/if(row.enabled===enabled&&(!enabled||!force&&equal(args,row.identity)))return false;
  const refresh=force||row.enabled===false;
  /*reread{*/row.reread=false;
  /*}else{*//*}reread*/row.enabled=enabled;
  row.identity=enabled?args:null;
  row.pending=enabled;
  row.failed=false;
  row.failure=null;
  if(!enabled){row.active=null;return true;}
  const request=row.request(args);
  if(request.refusal){
    row.active=null;
    row.pending=false;
    row.failed=true;
    row.failure=['error',row.source+': '+request.refusal,''];
  }else if(refresh||!row.active||JSON.stringify(request)!==JSON.stringify(row.active.request)){
    row.active={resource:index,request,forced:refresh};
  }/*reread{*/else if(row.context&&row.active.capability){
    row.reread=owed||!equal(previous.slice(-row.context),args.slice(-row.context));
  }/*}else{*//*}reread*/
  return true;
}
