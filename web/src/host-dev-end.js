  // `wait web --state`: each root state path's committed value in the persisted text form
  // (records positional, `none` as null); the session evaluates the expression.
  stateSchema:hostStateSchema,
  state:({paths,schema})=>{
    if(schema!==hostStateSchema)return {Err:'state schema mismatch. Close and open the app on the current source.'};
    const held=read(),out=[];
    for(const path of paths){
      const i=hostSlots.indexOf(path);
      if(i<0)return {Err:'state `'+path+'` is not held by this page; wait on the text it shows'};
      out.push(JSON.stringify(held[i],(k,v)=>v===undefined?null:typeof v==='number'&&!Number.isFinite(v)?String(v):v)??'null');
    }
    return {Ok:out};
  },
  open:hostOpen,
  frame:()=>({at:{applied:hostApplied,presented:hostPresented},url:hostURL(),verdict,
    input:hostInput,requests:work.flatMap(w=>{const e=book.get(capabilities.find(c=>c.ticket===w.ticket));return e.status==='Pending'?[{...w,target:e.resource===undefined?hostTargets[1][/*instances{*/mutations[e.mutation].base??/*}else{*//*}instances*/e.mutation]:hostTargets[0][e.resource]}]:[];}),
    capabilities,cancelled:cancelled.slice()}),
  cancelled:()=>cancelled.splice(0),
  reply:/*reply.host*/
};
