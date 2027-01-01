/*region.data*/
const targetNode=()=>({l:new Map,p:null,r:-1}),targetRoot=targetNode();for(let i=0;i<rows.length;i++){const parts=rows[i][0];if(!parts)continue;let n=targetRoot;for(const s of parts)n=s===null?n.p??=targetNode():n.l.get(s)??n.l.set(s,targetNode()).get(s);if(n.r<0)n.r=i;}
const targetFind=p=>{let best=-1;const walk=(n,i)=>{if(i===p.length){if(n.r>=0&&(best<0||n.r<best))best=n.r;return;}if(n.p)walk(n.p,i+1);const c=n.l.size&&n.l.get(decodeURIComponent(p[i]));if(c)walk(c,i+1);};try{walk(targetRoot,0);}catch{return rows.find(([parts])=>parts?.length===p.length&&parts.every((s,i)=>s===null||s===decodeURIComponent(p[i])));}return rows[best];};
const target=/*aliases{*/path=>{const p=path.split('/');const m=/*}else{*//*fallback{*/path=>{const p=path.split('/');return /*}else{*/(path,p=path.split('/'))=>/*}fallback*//*}aliases*/targetFind(p)/*fallback{*/||rows.at(-1)/*}else{*//*}fallback*//*aliases{*/;return rows[m?.[1]]||m}/*}else{*//*fallback{*/}/*}else{*//*}fallback*//*}aliases*/;
/*integrity{*//*}else{*/let retries;
async function loadRegion(path){
  const attempt=retries?.get(path)||0;
  try{
    if(!attempt)return await import(path);
    const script=document.createElement('script');
    if(!('integrity' in script)||!/^regions\/[\w-]{43}\.js$/.test(path))throw Error('Unknown region '+path);
    const url='/'+path+'#'+attempt;
    script.type='module';script.integrity='sha256-'+path.slice(8,-3);script.src=url;
    await new Promise((ok,no)=>{script.onload=ok;script.onerror=()=>no(Error('Region fetch failed: '+path));document.head.append(script);}).finally(()=>script.remove());
    return await import(url);
  }catch(error){(retries??=new Map()).set(path,attempt+1);throw error;}
}
/*}integrity*/const held=new Set,read=(path,warmed,s)=>warmed?warmed.catch(()=>(s.throwIfAborted(),loadRegion(path))):loadRegion(path);
const nativeLink='/*region.native*/',
      door=e=>{
  const travel=e.navigationType==='traverse',away=regionState.depart,again=travel&&away?.pending===navigation.currentEntry;
  if(regionState.native||!r.isConnected||!e.canIntercept||e.formData||e.sourceElement?.formMethod==='post'||e.downloadRequest!==null||e.navigationType==='reload'||travel&&e.destination.key===away?.key||!again&&regionFragment(e))return;
  const a=e.sourceElement?.closest('a'),url=new URL(e.destination.url);
  if(a?.matches(nativeLink))return;/*external*/
  const name=target(url.pathname),need=name&&/*redirect{*/[name[1],rows[/*region.source*/][1],/*region.kernel*/]/*}else{*/[[,/*region.kernel*/],name/*single{*//*}else{*/,rows[/*region.source*/]/*}single*/]/*}redirect*/;
  if(!name||!travel&&need.some(/*redirect{*/p=>held.has(p)/*}else{*/([,p])=>held.has(p)/*}redirect*/))return;
  if(!again&&!regionCapture(e))return;
  e.intercept({focusReset:'manual',scroll:travel||url.hash?undefined:'manual',async handler(){
    const depart=regionState.depart;
    depart.pending=navigation.currentEntry;
    let loaded=false;
    try{
    const hold=(path,load)=>/*escape{*/e.navigationType==='escape'?load:/*}else{*//*}escape*/(held.add(path),load.finally(()=>held.delete(path)));
    /*redirect{*/const get=path=>hold(path,read(path,rows[path],e.signal)),[clickPath,sourcePath]=need;
    const clicked=get(clickPath),current=sourcePath===clickPath?clicked:get(sourcePath);
    const continuation=get(need[2]);
    /*}else{*/const get=([,path,warmed])=>hold(path,read(path,warmed,e.signal));
    /*}redirect*/
    /*redirect{*//*region.redirects*//*}else{*//*}redirect*/
    const /*single{*/[kernel,text]/*}else{*/[kernel,...initial]/*}single*/=await Promise.all(/*redirect{*/[continuation,clicked,current]/*}else{*/need.map(get)/*}redirect*/);
    /*single{*/const initial=[text,text];/*}else{*//*}single*/
/*region.resume*/
  }});};
const warm=e=>{if(!e.isTrusted||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey||e.key!='Enter'&&e.button!=0||navigator.connection?.saveData)return;try{const a=e.target.closest('a');if(a?.origin!==location.origin||a.matches(nativeLink)||a.closest('[hidden]')||!a.checkVisibility())return;/*external*/const name=target(a.pathname);/*redirect{*/const path=name?.[1];if(!path)return;const w=rows[path]=read(path);w.catch(()=>rows[path]=0)/*}else{*/if(!name)return;const w=name[2]=read(name[1]);w.catch(()=>name[2]=0)/*}redirect*/}catch{}};
const press=m=>{if(typeof navigation!=='undefined')navigation[m]('navigate',door);r[m]('keydown',warm);r[m]('pointerdown',warm)};press('addEventListener');
const first=globalThis.navigation?.activation?.entry;if(first?.index>=0&&first.index!==navigation.currentEntry.index&&first.url?.split('#')[0]!==location.href.split('#')[0])location.reload();
/*escape{*/regionState.door=door;regionState.held?.();/*}else{*//*}escape*/
