const ears=new AbortController(),picks=r._picks=new Map(),held=picks.held=new Map();
picks.end=()=>{ears.abort();r._picks=null;};
const put=(n,p,key=n)=>{picks.delete(n);picks.set(key,p);};
/*control.fields{*/
const field=n=>/^n?(/*control.readers*/)(?!\d)/.test(n.dataset.k??n.dataset.x);
const text=(n,input,change)=>{
  const t=held.get(n)??{n},p=picks.get(n)??{t};
  if(input||n.value!==t.last?.value)p.input=1;
  p.change=change;
  p.value=n.value;
  t.last=p;
  held.set(n,t);
  put(n,p,change?p:n);
};
/*}else{*//*}control.fields*/
/*control.choices{*/
picks.site=k=>/^n?(/*control.sites*/)(?!\d)/.exec(k)?.[1];
/*}else{*//*}control.choices*/
for(const type of ['input','change'])r.addEventListener(type,e=>{
  if(!e.isTrusted)return;
  const n=e.target;
  /*control.fields{*/if(field(n))return text(n,type==='input',type==='change');/*}else{*//*}control.fields*/
  /*control.choices{*/
  const at=picks.site(n.dataset.k??n.dataset.x);
  if(!at)return;
  const p=picks.get(n)??{at,site:picks.site};
  /*control.conditional*/p[type]=picks.wake=1;
  p.value=n[p.key=n.type==='checkbox'?'checked':'value'];
  held.set(n,p);
  put(n,p);
  /*}else{*//*}control.choices*/
},{signal:ears.signal});
