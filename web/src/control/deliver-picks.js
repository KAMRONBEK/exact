function deliverPicks(batch=r._picks??[]){
  r._picks?.end();
  for(const [n,p] of batch){
    /*control.fields{*/p.t?.run?.(p);/*}else{*//*}control.fields*/
    /*control.choices{*/
    if(p.at/*control.valid*/)for(const type of ['input','change'])if(p[type]&&n['on'+type]&&r.contains(n)/*control.same*/){
      if(n[p.key]!==p.value)n[p.key]=p.value;
      n.dispatchEvent(new Event(type,{bubbles:true}));
    }
    /*}else{*//*}control.choices*/
  }
}
