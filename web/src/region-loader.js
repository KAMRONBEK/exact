/*region.data*/
const regionNode=()=>({l:new Map,p:null,r:-1}),regionRoot=regionNode();let regionMissing;for(let i=0;i<regionRows.length;i++){const [name,pattern,missing]=regionRows[i];if(missing){regionMissing??=name;continue;}let n=regionRoot;for(const s of pattern)n=s===null?n.p??=regionNode():n.l.get(s)??n.l.set(s,regionNode()).get(s);if(n.r<0)n.r=i;}
const regionTarget=path=>{const p=path.split('/');let best=-1;const walk=(n,i)=>{if(i===p.length){if(n.r>=0&&(best<0||n.r<best))best=n.r;return;}if(n.p)walk(n.p,i+1);const c=n.l.size&&n.l.get(decodeURIComponent(p[i]));if(c)walk(c,i+1);};try{walk(regionRoot,0);}catch{return regionRows.find(([,pattern,missing])=>!missing&&pattern.length===p.length&&pattern.every((s,i)=>s===null||s===decodeURIComponent(p[i])))?.[0]||regionMissing;}return regionRows[best]?.[0]||regionMissing;};
const regionDoor=event=>{
  const resume=event.navigationType==='traverse'&&event.destination.key===regionState.depart?.pending?.key;
  if(regionState.native||document.readyState=='loading'||!r.isConnected||!event.canIntercept||event.downloadRequest!==null||!resume&&!['push','replace'].includes(event.navigationType)||regionFragment(event))return;
  const a=event.sourceElement?.closest('a'),url=new URL(event.destination.url);
  if(url.origin!==location.origin||a?.matches('/*region.native*/'))return;/*external*/
  const name=regionTarget(url.pathname);if(!name)return;
  if(!regionCapture(event))return;
  event.intercept({focusReset:'manual',scroll:url.hash?undefined:'manual',async handler(){
    const depart=regionState.depart;
    depart.pending=navigation.currentEntry;
    let loaded=false;
    try{
    /*redirect{*/const source=regionTarget(regionState.entry.split('?')[0]);
    const clickPath=regionPaths[name],sourcePath=regionPaths[source];
    const get=/*integrity{*/loadRegion/*}else{*/path=>import(path)/*}integrity*/;
    const clicked=get(clickPath),current=sourcePath===clickPath?clicked:get(sourcePath);
    const continuation=get(/*region.kernel*/);
    /*}else{*/const get=/*integrity{*/loadRegion/*}else{*/path=>import(path)/*}integrity*/;
    /*}redirect*/
    /*redirect{*//*region.redirects*//*}else{*//*}redirect*/
    const [kernel,...initial]=await Promise.all(/*redirect{*/[continuation,clicked,current]/*}else{*/[get(/*region.kernel*/),/*literal{*/get(regionPaths.get(name)),get(regionPaths.get(regionTarget(regionState.entry.split('?')[0])))/*}else{*/get(regionPaths[name]),get(regionPaths[regionTarget(regionState.entry.split('?')[0])])/*}literal*/]/*}redirect*/);
/*region.resume*/
  }});};
if(typeof navigation!=='undefined')navigation.addEventListener('navigate',regionDoor);
