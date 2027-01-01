/*tabs{*/function routeShape(value){return Object.defineProperties(value,{stack:{get(){return routeTab(this.tabs,this.tab)?.[1]||[];},set(v){routeTab(this.tabs,this.tab)[1]=v;},enumerable:true},0:{get(){return this.tab;}},1:{get(){return this.tabs;}},2:{get(){return this.next;}}});}
const routeTabIndex=Object.create(null);for(let i=0,n=0;i<routeRows.length;i++)if(!routeRows[i].notfound&&routeRows[i].parent===null)routeTabIndex[routeRows[i].name]=n++;
const routeTab=(t,k)=>{const i=routeTabIndex[k];return i!==undefined&&t[i]?.[0]===k?t[i]:t.find(x=>x[0]===k);};
/*}else{*//*}tabs*/
/*shell-travel{*/const routeSources=new WeakMap();
r.addEventListener('beforetoggle',({target,source,newState})=>{
  if(newState==='open'&&target.popover&&source&&r.contains(source))routeSources.set(target,source);
  else {
    /* Native focus return covers the outer popover. Follow its nested trigger too. */
    const opener=routeSources.get(target);
    routeSources.delete(target);
    if(newState==='closed'&&target.contains(document.activeElement)&&opener?.closest(':popover-open'))
      requestAnimationFrame(()=>{
        if(opener.isConnected&&opener.closest(':popover-open')&&!target.matches(':popover-open')&&
          (document.activeElement===document.body||target.contains(document.activeElement)))opener.focus({preventScroll:true});
      });
  }
},true);
function routeOpener(node,event){
  if(event?.navigationType==='traverse'&&event.destination.index>historyEntry().index)return null;
  const seen=new Set();
  for(let source;source=routeSources.get(node?.closest('[popover]'));){
    if(!source.isConnected||seen.has(source))break;
    seen.add(source);node=source;
  }
  return node;
}
/*}else{*//*}shell-travel*//*opened{*/const routeOpened=new WeakSet();/*}else{*//*}opened*/const routeTop=()=>nav.stack.at(-1);/*split-push{*/let routeSplitPush=false;/*}else{*//*}split-push*//*id-queries{*/const routeQ=(u,k)=>{const q=u.indexOf('?');if(q<0)return null;for(const p of u.slice(q+1).split('&')){const i=p.indexOf('=');if(i>=0&&decodeURIComponent(p.slice(0,i))===k)return decodeURIComponent(p.slice(i+1));}return null;};/*}else{*//*}id-queries*/
function routeMove(op,live,raw,d,arrival){
  /*project-router{*/return routeNext(op,live,raw,d,arrival,true);
}
/*router-store{*/function routeStore(next){
  if(next!==nav)routeCapture();
  return next;
}/*}else{*//*}router-store*/
function routeNext(op,live,raw,d,arrival,capture){
  /*}else{*//*}project-router*/
/*cover{*/  let cover;
  if(op==='replaceCovered'){
    [cover,raw]=raw;op='replace';
    if(!live.stack.slice(0,-1).some(e=>e[0]===cover)){routeURL(raw);return live;}
  }
  /* The screen on top stays, so nothing leaves it. */
  if(cover===undefined){
/*}else{*//*}cover*/  /*guard-reset{*/if(op!=='preview'){/*}else{*//*}guard-reset*/
  /*sheets{*/if(published)sheetShown.add(published.stack.at(-1)[0]);
  /*}else{*//*}sheets*//*document-scroll{*/routePageLeave();
  /*}else{*//*}document-scroll*//*split-push{*/routeSplitPush=false;/*}else{*//*}split-push*//*continuation{*//*}else{*//*route-scroll{*/d||(fresh=0);/*}else{*//*}route-scroll*//*}continuation*//*project-router{*/if(capture)/*}else{*//*}project-router*/routeCapture();
  /*guard-reset{*/}/*}else{*//*}guard-reset*//*cover{*/}/*}else{*//*}cover*/
  const out=/*tabs{*/routeShape({tabs:live.tabs.map(t=>[...t]),tab:live.tab,next:live.next})/*}else{*/{...live},routeRoot=/*fallback.root*//*}tabs*/;
  /*cover{*/out.was=op==='reset'?void 0:live.was;/*}else{*//*}cover*//*saved-router{*/out.next=Math.max(live.next,nav.next);/*}else{*//*}saved-router*/
  const mint=(row,url/*visit-params{*/,params/*}else{*//*}visit-params*//*tabs{*/,tab=out.tab/*}else{*//*}tabs*/,frag/*mint-id{*/,id=out.next++/*}else{*//*}mint-id*/)=>[/*mint-id{*/id/*}else{*/out.next++/*}mint-id*/,row.name,url,/*tabs{*/tab/*}else{*/routeRoot.name/*}tabs*/,/*path-params{*/paramNames.map(n=>params?.[n]||'')/*}else{*/[]/*}path-params*/,frag];
  /*redo{*/if(arrival){
    /*other-tabs{*/const tab=routeTab(out.tabs,arrival.tab);if(tab)out.tab=tab[0];/*}else{*//*}other-tabs*/
    const saved=arrival.stack,stack=out.stack,top=saved.at(-1),id=top?.[0],index=stack.findLastIndex(e=>e[0]===id/*cover{*/||routeTook(live,top,e)/*}else{*//*}cover*/);
    if(index>=0&&/*cover{*/(routeTook(live,top,stack[index])||/*}else{*//*}cover*/stack[index][2]===raw/*cover{*/)/*}else{*//*}cover*/){out.stack=stack.slice(0,index+1);return out;}
    if(id!=null&&index<0&&saved.length===stack.length+1&&current().scope===routeScope&&top[2]===raw
      &&stack.every((e,i)=>{const v=saved[i];return v?.[0]===e[0]&&v?.[2]===e[2];})
      /*other-tabs{*/&&!out.tabs.some(([,rows])=>rows.some(visit=>visit[0]===id))/*}else{*//*}other-tabs*/)
      {d??=routeURL(raw);out.stack=[...stack,mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,d.fragment||'',id)];out.next=Math.max(out.next,id+1);/*owner-kept{*/keptLoad(id);/*}else{*//*}owner-kept*/return out;}
    /*split-push{*/if(id!=null&&index<0&&saved.length===stack.length&&stack.length>1&&current().scope===routeScope&&top[2]===raw
      &&stack.slice(0,-1).every((e,i)=>{const v=saved[i];return v?.[0]===e[0]&&v?.[2]===e[2];})
      /*other-tabs{*/&&!out.tabs.some(([,rows])=>rows.some(visit=>visit[0]===id))/*}else{*//*}other-tabs*/)
      {d??=routeURL(raw);out.stack=[...stack.slice(0,-1),mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,d.fragment||'',id)];out.next=Math.max(out.next,id+1);/*owner-kept{*/keptLoad(id);/*}else{*//*}owner-kept*/return out;}/*}else{*//*}split-push*/
  }
  /*}else{*/if(arrival){
    const id=arrival.stack.at(-1)?.[0],index=out.stack.findLastIndex(e=>e[0]===id&&e[2]===raw/*cover{*/||routeTook(live,arrival.stack.at(-1),e)/*}else{*//*}cover*/);
    if(index>=0){out.stack=out.stack.slice(0,index+1);return out;}
    /*split-push{*/const saved=arrival.stack,stack=out.stack;if(id!=null&&saved.length===stack.length&&stack.length>1&&saved.at(-1)?.[2]===raw&&stack.slice(0,-1).every((e,i)=>saved[i]?.[0]===e[0]&&saved[i]?.[2]===e[2])){d??=routeURL(raw);out.stack=[...stack.slice(0,-1),mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,d.fragment||'')];return out;}/*}else{*//*}split-push*/
  }/*}redo*/
  /*tabs{*/
  /*select{*/if(op==='select'){const tab=routeTab(out.tabs,raw);if(!tab)throw Error('select needs a declared tab');if(out.tab===raw)tab[1]=tab[1].slice(0,1);out.tab=raw;return out;}/*}else{*//*}select*/
  /*}else{*//*}tabs*//*back{*/if(op==='back'){out.stack=out.stack.slice(0,Math.max(1,out.stack.length-1));return out;}/*}else{*//*}back*/
  /*modal{*/if(op==='dismiss'){let cut=Math.max(1,out.stack.length-1);for(let i=out.stack.length-1;i>0;i--){const pr=routeRows.find(r=>r.name===out.stack[i][1])?.presentation;if(pr==='sheet'||pr==='fullscreen'||(pr==='modalOnCompact'&&(typeof routeSplitWidth==='function'?routeSplitWidth():(typeof r!=='undefined'&&r.clientWidth>0?r.clientWidth:(typeof matchMedia==='function'&&matchMedia('(max-width:599px)').matches?0:1024)))<600)){cut=i;break;}}out.stack=out.stack.slice(0,cut);return out;}/*}else{*//*}modal*/d??=routeURL(raw);
  /*tabs{*//*reset{*/if(op==='reset'){out.tabs=[];/*reset-rows{*/$didReset=true;/*}else{*//*}reset-rows*//*local-fence{*/routeFenceBump();/*}else{*//*}local-fence*//*answers{*/$dropAnswers();/*}else{*//*}answers*/}/*}else{*//*}reset*//*}else{*//*reset{*/if(op==='reset'){out.stack=[];/*reset-rows{*/$didReset=true;/*}else{*//*}reset-rows*//*local-fence{*/routeFenceBump();/*}else{*//*}local-fence*//*answers{*/$dropAnswers();/*}else{*//*}answers*/}/*}else{*//*}reset*//*}tabs*/
  /*guard-reset{*/if(op==='preview'){out.tabs=[];op='reset';}/*}else{*//*}guard-reset*/
  /*tabs{*/if(!out.tabs.length)for(const row of routeRows.filter(r=>!r.notfound&&r.parent===null)){/*visit-params{*/const selected=d.row===row;/*}else{*/const url=d.row===row?d.url:routePathname(row);/*}visit-params*/out.tabs.push([row.name,[mint(row,/*visit-params{*/selected?d.url:routePathname(row),selected?d.params:null/*}else{*/url/*}visit-params*/,row.name,d.row===row?d.fragment||'':'')]]);}/*}else{*//*}tabs*/
  /*other-tabs{*/let/*}else{*/const/*}other-tabs*/ stack=out.stack,found=op==='go'?stack.findLastIndex(e=>e[2]===d.url):-1;
  /*other-tabs{*/if(op==='go'&&found<0){const tab=out.tabs.find(t=>t[1].at(-1)?.[2]===d.url);if(tab){out.tab=tab[0];if(!d.fragment)return out;stack=tab[1];found=stack.length-1;}}/*}else{*//*}other-tabs*/
  if(op==='open'/*empty-stack{*/||!stack.length/*}else{*//*}empty-stack*//*reset{*/||op==='reset'/*}else{*//*}reset*/){
    const chain=/*tab-contexts{*/d.ctx?[d,d.ctx]:/*}else{*//*}tab-contexts*/[d];
    /*tab-contexts{*/if(!d.ctx)/*}else{*//*}tab-contexts*/for(let row=/*fallback{*/d.row.notfound?/*}else{*//*}fallback*/
      /*tabs{*//*fallback{*//*fallback.root*/:/*}else{*//*}fallback*/
      /*}else{*//*fallback{*/routeRoot:/*}else{*//*}fallback*//*}tabs*/routeRows[d.row.parent];row;row=routeRows[row.parent])
      /*ancestor{*/{const anc=routeAncestor(row,d.params);if(anc)chain.push(anc);}/*}else{*/chain.push({row,/*visit-params{*/params:Object.create(null),/*}else{*//*}visit-params*/url:routePathname(row)});/*}ancestor*/
    /*tabs{*/chain.reverse();if(op==='open'/*reset{*/||op==='reset'/*}else{*//*}reset*/)out.tab=chain[0].row.name;/*peers{*/if(!d.ctx&&chain[1]?.row.peer)chain.shift();/*}else{*//*}peers*/const previous=out.stack;/*}else{*//*}tabs*/
    out.stack=chain/*tabs{*//*}else{*/.reverse()/*}tabs*/.map(({row,/*visit-params{*/params,/*}else{*//*}visit-params*/url,fragment},i)=>
      /*tabs{*/previous/*}else{*/stack/*}tabs*/[i]?.[2]===url?/*tabs{*/previous/*}else{*/stack/*}tabs*/[i]:mint(row,url/*visit-params{*/,params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,fragment||''));
    /*opened{*/if(op==='open')routeOpened.add(out.stack);/*}else{*//*}opened*//*split-push{*/if(op==='open'&&out.stack.length>1&&out.stack.length===/*tabs{*/previous/*}else{*/stack/*}tabs*/.length&&/*tabs{*/previous/*}else{*/stack/*}tabs*/.at(-1)?.[0]!==out.stack.at(-1)?.[0])routeSplitPush=true;/*}else{*//*}split-push*/
  }
  /*replace{*/else if(op==='replace'){
    const last=/*cover{*/cover!==undefined?stack.slice(0,-1).findIndex(e=>e[0]===cover):/*}else{*//*}cover*/stack.length-1,old=stack[last];
    /*peers{*/const belongs=row=>row.name===out.tab||row.peer&&routeRows[row.parent].name===out.tab;
    /*}else{*//*}peers*/if(last===0&&old[1]!==d.row.name/*peers{*/&&!(belongs(d.row)&&belongs(routeRows.find(row=>row.name===old[1])))/*}else{*//*}peers*/)throw Error('replace cannot change the root route');
    const next=mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,old[3]/*}else{*//*}tabs*/,d.fragment||'',old[0]);
    if(old[1]!==next[1]/*path-params{*/||next[4].some((v,i)=>v!==old[4][i])/*}else{*//*}path-params*//*id-queries{*/||d.row.idQ?.some(([k,def])=>(routeQ(old[2],k)??def)!==(routeQ(d.url,k)??def))/*}else{*//*}id-queries*/)next[0]=out.next++;
/*cover{*/    if(cover!==undefined&&next[2]===old[2]&&next[5]===old[5])return live;
/*}else{*//*}cover*/    out.stack=stack.slice();out.stack[last]=next;
/*cover{*/    if(cover!==undefined){
      const was=(out.was||[]).filter(w=>w[0]!==old[0]||w[1]!==old[2]).map(([id,url,to])=>[id,url,to===old[0]?next[0]:to]);
      out.was=[...was,[old[0],old[2],next[0]]].filter(w=>routeVisits(out).some(e=>e[0]===w[2]));
    }
/*}else{*//*}cover*/  }/*}else{*//*}replace*/
  else if(found>=0){out.stack=stack.slice(0,found+1);const f=d.fragment||'';if((found===stack.length-1||f)&&out.stack[found][5]!==f)out.stack[found]=[...out.stack[found].slice(0,5),f];}
  else if(stack.at(-1)[2]!==d.url)/*owner-kept{*/{
    const visit=mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,d.fragment||''),saved=arrival?.stack.at(-1);
    if(saved?.[2]===raw&&current().scope===routeScope)keptLoad(visit[0],saved[0]);
    out.stack=[...stack,visit];
  }/*}else{*/out.stack=[...stack,mint(d.row,d.url/*visit-params{*/,d.params/*}else{*//*}visit-params*//*tabs{*/,out.tab/*}else{*//*}tabs*/,d.fragment||'')];/*}owner-kept*/
  /*stack-hash{*/if(op==='open'||op==='push'){
    const leaf=out.stack.at(-1),fragment=d.fragment||'';
    if(leaf[5]!==fragment){
      if(out.stack===stack)out.stack=stack.slice();
      out.stack[out.stack.length-1]=[...leaf.slice(0,5),fragment];
    }
  }/*}else{*//*}stack-hash*/
  return out;}
/*ancestor{*//*route.ancestor*//*}else{*//*}ancestor*/
/*stacked{*/const sheetShown=new Set();
/*route-scroll{*/const sheetPlaces=new Map();
/*}else{*//*}route-scroll*//*}else{*//*}stacked*//*development{*/let routeEntry;/*}else{*//*}development*/
/*tabs{*/let nav=routeShape({tabs:[],tab:'',next:0});/*}else{*/let nav={stack:[],next:0};/*}tabs*/
let published,traversing,publishing=0/*timed-commit{*/,routeRevision=0/*}else{*//*}timed-commit*//*native-pop{*/,entry,pending;const requests=new Map(),opener=Symbol()/*}else{*//*}native-pop*/;
let record,writing/*route-scroll{*/,foreign/*}else{*//*}route-scroll*//*continuation{*//*}else{*//*route-scroll{*/,fresh={}/*}else{*//*}route-scroll*//*}continuation*/;
const navigation=/*embed{*/routeNavApi/*}else{*/globalThis.navigation||{currentEntry:{key:'0',index:0,getState:()=>history.state},entries(){return[this.currentEntry]},updateCurrentEntry(o){history.replaceState(o.state,'')},addEventListener(t,f){t=='currententrychange'&&addEventListener('popstate',()=>f({navigationType:'traverse'}))},removeEventListener(){}}/*}embed*/;const historyEntry=()=>navigation.currentEntry,current=()=>record??=readRecord();
function readRecord(){
  const state=/*continuation{*/!published&&regionState.depart?regionState.depart.record:historyEntry().getState()/*}else{*/historyEntry().getState()/*}continuation*/;
  if(!state)return /*continuation{*/{}/*}else{*//*route-scroll{*/state===void 0&&fresh||{}/*}else{*/{}/*}route-scroll*//*}continuation*/;
  if(typeof state.scope==='string'&&state.scope.startsWith(scopeKey))return state;
  /*route-scroll{*/if(!published&&!location.hash)foreign=true;/*}else{*//*}route-scroll*/
  const {scope,router,visitState,focus,focusVisit,focusFrame,scroll,kept,...host}=state;
  return host;
}
/*auth-fence{*/const routeAfKey='exact:af:/*app.key*/'/*guards{*/,routeTabNonce=Math.random().toString(36).slice(2)/*}else{*//*}guards*/;
const routeAfNum=s=>{const n=Number(s);return Number.isSafeInteger(n)&&n>=0?n:-1;};
function routeAfRead(){let raw=null;try{raw=localStorage.getItem(routeAfKey);}catch{}if(!raw)try{raw=sessionStorage.getItem(routeAfKey);}catch{}if(!raw)return null;try{const p=JSON.parse(raw);if(p&&routeAfNum(p.g)>=0)return p;}catch{}const n=routeAfNum(raw);return n>=0?{g:String(n),n:'',u:'/'}:null;}
let routeAuthGen=routeAfRead()?.g||'0'/*guards{*/,routeFenceBusy=false/*}else{*//*}guards*//*local-fence{*/,routeFenceNext/*}else{*//*}local-fence*/;/*fresh{*/const routeAfTab=()=>{try{sessionStorage.setItem('exact:tab:/*app.key*/',routeAuthGen);}catch{}};routeAfTab();/*}else{*//*}fresh*/
/*restored{*/let routeRestart=false;function routeEndRestored(){routeRestart=true;
/*app.restored*/
}
/*}else{*//*}restored*//*guards{*/function routeAfOpenBc(){try{const c=new BroadcastChannel(routeAfKey);c.unref?.();c.onmessage=e=>{const d=e.data;if(d&&d.n!==routeTabNonce)/*asks{*/if(d.done)routeFenceDone(d.w||d.done!==routeAuthGen);else/*}else{*//*}asks*/ routeFenceSync(d.g,d.u,false/*asks{*/,d.w/*}else{*//*}asks*/);};return c;}catch{return null;}}
let routeAfBc/*asked{*//*}else{*/=routeAfOpenBc()/*}asked*/,routeCleared;/*}else{*//*}guards*/
/*asks{*/let routeWaiting=0;
function routeFenceWait(on){
  clearTimeout(routeWaiting);
  routeWaiting=on?setTimeout(()=>{routeWaiting=setTimeout(routeFenceDone,55000);routeFenceAsk();},5000):0;
}
function routeFenceDone(wait){if(routeFenceAsk()!=='CommitRefused'&&!wait)routeFenceWait(false);}
function routeFenceAsk(){routeAsk='now';if(published&&!routeFenceBusy)return turn(()=>{/*refusable-tabs{*/routeRefused=true;/*}else{*//*}refusable-tabs*/});}
{const last=routeAfRead();if(last){if(last.w&&last.g>Date.now()-60000)routeFenceWait(true);if(last.g>performance.timeOrigin)routeAsk='now';}}
/*}else{*//*}asks*//*fence-calls{*/let routeCalls=[],routeReset;
const routeRuns=()=>mutations.flatMap(m=>[...m.active,...m.waiting]);
function routeFenceTell(w){try{routeAfBc?.postMessage({n:routeTabNonce,done:routeReset,w});}catch{}}
function routeFenceEnd(){
  const w=routeCalls.length>0;
  if(!w&&routeReset===routeAuthGen){const last=routeAfRead();routeFenceWait(false);if(last?.g===routeReset)routeAfStore({...last,w});}
  routeFenceTell(w);
}
/*}else{*//*}fence-calls*//*local-fence{*/function routeAfStore(payload){/*fresh{*/routeAfTab();/*}else{*//*}fresh*/const raw=JSON.stringify(payload);try{localStorage.setItem(routeAfKey,raw);}catch{try{localStorage.removeItem(routeAfKey);}catch{}try{sessionStorage.setItem(routeAfKey,raw);}catch{}}}
function routeFenceBump(){
  /*guards{*/if(routeFenceBusy)return;/*}else{*//*}guards*/
  const cur=Math.max(routeAfNum(routeFenceNext||routeAuthGen),routeAfNum(routeAfRead()?.g));
  routeFenceNext=String(Math.max(cur+1,Date.now()));
}
function routeFenceCommit(){
  const payload={g:routeFenceNext/*guards{*/,n:routeTabNonce,u:routeTop()[2]/*}else{*//*}guards*/};
  /*fence-calls{*/routeCalls=routeRuns();routeReset=payload.g;if(routeCalls.length)payload.w=true;/*}else{*//*}fence-calls*/
  /*asks{*/routeFenceWait(payload.w);/*}else{*//*}asks*/
  routeFenceNext=null;
  routeAuthGen=payload.g;
  routeAfStore(payload);
  /*guards{*/try{routeAfBc?.postMessage(payload);}catch{}/*}else{*//*}guards*/
}
/*}else{*//*}local-fence*//*guards{*/function routeFenceSync(gen,url,cleared/*asks{*/,wait/*}else{*//*}asks*/){const cur=Math.max(0,routeAfNum(routeAuthGen)),ng=cleared?Math.max(cur+1,Date.now()):routeAfNum(gen);if(ng<0||(!cleared&&ng<=cur))return;/*restored{*/routeEndRestored();/*}else{*//*}restored*/routeAuthGen=String(ng);/*fresh{*/routeAfTab();/*}else{*//*}fresh*/if(cleared)routeCleared=routeAuthGen;
  /*asks{*/routeSettled=new Set();routeAsk=wait?'later':'now';routeFenceWait(wait);/*}else{*//*}asks*/
  if(!published||routeFenceBusy)return;
  /*split-blur{*/if(turn.waits){
    const arrived=turn.waits.arrival;
    turn.waits=null;
    if(arrived)turn.receive({navigationType:'traverse'});
  }/*}else{*//*}split-blur*/
  let safeUrl='/';if(typeof url==='string'&&url){try{safeUrl=routeURL(url,true).url;}catch{safeUrl='/';}}const top=routeTop();
  /*stays{*/let stays=false;/*}else{*//*}stays*/
  if(typeof routeAdmit==='function'&&top&&!cleared){try{
    if([nav.stack,...(nav.tabs??[]).map(t=>t[1])].every(stack=>stack.every(e=>{
      const {redirected,held}=routeAdmit(routeURL(e[2],true));
      return !redirected&&!held;
    })))/*stays{*/stays=true;/*}else{*/return;/*}stays*/
  }catch{}}
  routeFenceBusy=true;try{/*client{*/$clientFence/*}else{*/turn/*}client*/((/*client{*/refused/*}else{*//*}client*/)=>{/*answers{*/$dropAnswers();/*}else{*//*}answers*/
    /*refusable-tabs{*/routeRefused=true;/*}else{*//*}refusable-tabs*/
    /*stays{*/if(stays)return;/*}else{*//*}stays*/
    /*client{*/if(refused)return;/*}else{*//*}client*/
    nav=routeMove('open',typeof routeShape==='function'?routeShape({tabs:[],tab:'',next:nav.next}):{stack:[],next:nav.next},safeUrl);
  });/*restored{*/if(stays)writeRecord({});/*}else{*//*}restored*/}catch{}finally{routeFenceBusy=false;}}
function routeFencePoll(){
  const rec=routeAfRead();
  if(!rec){if(routeAuthGen!=='0'&&routeAuthGen!==routeCleared)routeFenceSync(null,'/',true);}
  else if(rec.n!==routeTabNonce&&routeAfNum(rec.g)>routeAfNum(routeAuthGen))routeFenceSync(rec.g,rec.u,false/*asks{*/,rec.w/*}else{*//*}asks*/);
  /*asks{*/if(routeWaiting)routeFenceAsk();/*}else{*//*}asks*/
}
if(typeof addEventListener==='function'){addEventListener('pagehide',()=>{/*fence-calls{*/if(routeCalls.length)routeFenceTell(true);/*}else{*//*}fence-calls*/try{routeAfBc?.close();}catch{}routeAfBc=null;});addEventListener('pageshow',e=>{if(e.persisted){if(!routeAfBc)routeAfBc=routeAfOpenBc();routeFencePoll();}});addEventListener('storage',e=>{if(e.key===null){routeFenceSync(null,'/',true);return;}if(e.key===routeAfKey){if(e.newValue===null)routeFenceSync(null,'/',true);else try{const d=JSON.parse(e.newValue);if(d&&d.n!==routeTabNonce)routeFenceSync(d.g,d.u,false/*asks{*/,d.w/*}else{*//*}asks*/);}catch{routeFenceSync(null,'/',true);}}});if(typeof document!=='undefined')document.addEventListener?.('visibilitychange',()=>{if(!document.hidden)routeFencePoll();});}/*}else{*//*}guards*//*}else{*//*}auth-fence*/
function writeRecord(fields/*retry-stamp{*/,arrived/*}else{*//*}retry-stamp*//*commit-blur{*/,arrival/*}else{*//*}commit-blur*/){
  const old=published?record=readRecord():current(),state={/*startup{*/scope:routeScope,router:published,/*}else{*//*cold-continuation{*/scope:routeScope,/*}else{*//*}cold-continuation*//*}startup*//*commit-blur{*/...arrival,/*}else{*//*}commit-blur*/...old,...fields/*auth-fence{*/,authGen:/*local-fence{*/fields.router&&routeFenceNext||/*}else{*//*}local-fence*/routeAuthGen/*}else{*//*}auth-fence*/};
  /*owner-kept{*//*startup{*/state.kept??=keptCopy();/*}else{*//*}startup*//*}else{*//*}owner-kept*/
  /*owner-kept{*//*}else{*/delete state.kept;/*}owner-kept*/delete state.visitState;
  /*owner-kept{*//*}else{*//*focus-only{*/if(fields.focus&&old.router&&old.scope===routeScope&&!('kept' in old||'visitState' in old)&&old.focusVisit===fields.focusVisit&&old.focusFrame===fields.focusFrame
    &&Array.isArray(old.focus)&&fields.focus.length===old.focus.length&&fields.focus.every((key,i)=>key===old.focus[i]))return;/*}else{*//*}focus-only*//*}owner-kept*/
  /*retry-stamp{*/for(let attempt=0;attempt<2;attempt++){
    /*}else{*//*}retry-stamp*/writing=true;
    try{navigation.updateCurrentEntry({state});if(record===old)record=state;/*retry-stamp{*/return;}
    catch(error){if(!arrived)throw error;console.error(error);/*}else{*//*}retry-stamp*/}finally{writing=false;}
  /*retry-stamp{*/}/*}else{*//*}retry-stamp*/
}
/*startup{*/let routeScope;const routeAddress=/*embed{*/routeEmbedAddress/*}else{*/()=>location.pathname+location.search/*}embed*/;/*}else{*/const start=current(),routeScope=start.scope||scopeKey+Math.random(),routeAddress=/*embed{*/routeEmbedAddress/*}else{*/()=>location.pathname+location.search/*}embed*/;/*}startup*/
/*stack-hash{*/function routeReadHash(){/*own-hash*/
  const entry=routeTop();
  /*cover{*/if(entry[2]!==routeAddress())return;
  /*}else{*//*}cover*/if(entry[5]!==location.hash.slice(1))nav=routeMove('go',nav,entry[2]+location.hash);
}
/*}else{*//*}stack-hash*//*cover{*//* The browser cannot change a history entry under the current one. `was` holds the ID and address
of each visit that `replaceCovered` changed, and the ID of the visit in its place. */
const routeVisits=router=>router.tabs?router.tabs.flatMap(t=>t[1]):router.stack;
const routeTook=(router,old,e)=>router.was?.some(w=>w[0]===old?.[0]&&w[1]===old[2]&&w[2]===e[0]);
const routeEntryVisit=()=>current().router?.stack?.at(-1);
const routeHeir=()=>nav.was&&routeVisits(nav).find(e=>routeTook(nav,routeEntryVisit(),e));
/* Whether the page on top is a new visit in place of the one that the history entry records. */
const routeAnew=()=>{const heir=routeHeir();return heir===routeTop()&&heir[0]!==routeEntryVisit()[0];};
let routeStart;
/*}else{*//*}cover*/function stamp(url,push/*retry-receipt{*/,received/*}else{*//*}retry-receipt*/){
/*cover{*/  const anew=!push&&routeAnew();
  if(anew)[routeStart,,url]=routeTop();
/*}else{*//*}cover*//*cover-place{*/  /* A visit that only changed its address keeps the place and focus that its entry recorded. */
  const stays=url&&!push&&!anew&&routeHeir()===routeTop(),
    {focus,focusVisit,focusFrame,scroll}=stays?/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/():{};
/*}else{*//*}cover-place*//*private-rows{*//*cover{*/  if(anew)captures.delete(historyEntry().key);
/*}else{*//*}cover*//*}else{*//*}private-rows*/  /*commit-blur{*/const arrival=/*cover{*/!anew&&/*}else{*//*}cover*/url&&(traversing===true||traversing==='link')?readRecord():null;/*}else{*//*keep-arrival{*/const arrival=/*cover{*/!anew&&/*}else{*//*}cover*/traversing===true&&url?current():null;/*}else{*//*}keep-arrival*//*}commit-blur*//*commit-blur{*//*private-rows{*/
  const key=arrival&&historyEntry().key,paths=arrival&&captures.get(key);/*}else{*//*}private-rows*//*}else{*//*}commit-blur*/
  /*stacked{*/const presenters=sheetPresenters(url);
  /*}else{*//*}stacked*/if(url){/*embed{*/routeEmbedStamp(url,push);/*}else{*//*authored-link{*/try{/*}else{*//*}authored-link*/history[push?'pushState':'replaceState'](/*commit-blur{*/arrival&&globalThis.navigation?history.state:null/*}else{*/null/*}commit-blur*/,'',/*stack-hash{*/url+(routeTop()[5]?'#'+routeTop()[5]:'')/*}else{*//*continuation{*/url+(traversing===true/*commit-blur{*/&&!routeBlur.arrival?.redirected/*}else{*//*}commit-blur*/?location.hash:'')/*}else{*/published?url:url+location.hash/*}continuation*//*}stack-hash*/);/*authored-link{*/}
    catch(error){
      if(traversing==='link'/*commit-blur{*/&&!routeBlur.arrival?.redirected/*}else{*//*}commit-blur*/)traversing='refused';
      throw error;
    }/*}else{*//*}authored-link*//*}embed*/record=null;}
  else if(/*split-blur{*/turn.waits?.arrival||/*}else{*//*}split-blur*/routeTop()[2]!==routeAddress())return;/*commit-blur{*//*private-rows{*/
  if(paths)captures.set(key,paths);/*}else{*//*}private-rows*//*}else{*//*}commit-blur*/
  /*stamp-skip{*/if(!url&&published&&record?.router===nav/*local-fence{*/&&!routeFenceNext/*}else{*//*}local-fence*//*owner-kept{*/&&!keptVersion/*}else{*//*}owner-kept*/)return;
  /*}else{*//*}stamp-skip*//*owner-kept{*/const router=nav,version=keptVersion,kept=keptCopy();/*}else{*//*}owner-kept*/
  writeRecord({/*commit-blur{*//*}else{*//*keep-arrival{*/...arrival,/*}else{*//*}keep-arrival*//*}commit-blur*//*cover{*/...anew&&{focus:void 0,scroll:void 0},/*}else{*//*}cover*/scope:routeScope,router:nav/*stacked{*/,presenters/*}else{*//*}stacked*//*owner-kept{*/,kept/*}else{*//*}owner-kept*/}/*retry-stamp{*/,published&&(url||traversing/*retry-receipt{*/||received/*}else{*//*}retry-receipt*/)/*}else{*//*}retry-stamp*//*commit-blur{*/,arrival/*}else{*//*}commit-blur*/);
  /*cover-place{*/if(stays)/*private-rows{*/savePaths/*}else{*/writeRecord/*}private-rows*/({focus,focusVisit,focusFrame,scroll});
  /*}else{*//*}cover-place*//*local-fence{*/if(routeFenceNext)routeFenceCommit();/*}else{*//*}local-fence*/
  /*owner-kept{*/if(keptVersion===version){
    keptVersion=0;
    if(nav===router)for(const id in keptRows){
      /*kept-prune{*/$work.keptExamined=($work.keptExamined||0)+1;/*}else{*//*}kept-prune*/
      if(!(id in kept))delete keptRows[id];
    }
  }/*}else{*//*}owner-kept*/
  /*development{*/routeRetire(nav);
  /*}else{*//*}development*/}
/*startup{*/function routeOpen(){const start=current();routeScope=start.scope||scopeKey+Math.random();/*}else{*//*}startup*/try{
  /*continuation{*/const captured=start===regionState.depart?.record;
  if(captured)start.router={...start.router};
  /*}else{*//*}continuation*/const d=routeURL(/*continuation{*/regionState.entry||location.pathname+location.search/*}else{*/routeAddress().replace(/^([^?]+)\/(?=\?|$)/,'$1')/*}continuation*/,true),router=start.router;
  /*development{*/routeEntry={status:d.row.notfound?404:200,url:d.url};/*}else{*//*}development*/
  const I=Number.isSafeInteger,Q=new Set();
  if(/*continuation{*/(captured?router.stack.at(-1)[2]===d.url:/*}else{*//*}continuation*//*route.valid*//*continuation{*/)/*}else{*//*}continuation*//*auth-fence{*/&&typeof start.authGen==='string'&&start.authGen===routeAuthGen/*}else{*//*}auth-fence*/)nav=/*tabs{*/routeShape(router)/*}else{*/router/*}tabs*/;
  /*stacked{*/if(nav===router&&Array.isArray(start.presenters))restoreSheets(start.presenters);
  /*}else{*//*}stacked*//*redo{*/if(start.scope){
    const at=historyEntry().index;
    for(const entry of navigation.entries()){
      const state=entry.index===at?start:entry.getState();
      /*fixed-root{*/const next=state?.router?.next;if(state?.scope===routeScope&&next>nav.next)nav.next=next;
      /*}else{*/if(state?.scope===routeScope&&state.router?.next>nav.next)nav.next=state.router.next;/*}fixed-root*/
    }
  }
  /*}else{*//*}redo*/if(!nav.stack.length)nav=routeMove('open',nav,d.url,d);/*stack-hash{*/routeReadHash();/*}else{*//*}stack-hash*/
}catch(refusal){
  /*development{*/r.routeCheck={entry:{status:refusal.reason==='UnknownRoute'?404:400,refusal}};/*}else{*//*}development*/
  /*continuation{*/throw refusal;/*}else{*/r.textContent=JSON.stringify(refusal);return/*startup{*/ true/*}else{*//*}startup*/;/*}continuation*/
}
/*development{*//*startup{*/r.routeCheck.entry=routeEntry;/*}else{*//*}startup*//*}else{*//*}development*/
/*owner-kept{*//*startup{*/keptOpen(start);/*}else{*//*}startup*//*}else{*//*}owner-kept*/
/*startup{*/}/*}else{*//*}startup*/
/*commit-blur{*/function routeReceive(args){
  const arrival=routeBlur.arrival={};
  routeBlur.restore=historyEntry().key;
  try{
    const result=turn(...args);
    if(result!=='CommitRefused'||!arrival.redirected||routeBlur.arrival!==arrival)return result;
    routeBlur.arrival={retry:true};
    console.error(turn.error);
    return turn(...args);
  }finally{routeBlur.arrival=null}
}
/*}else{*//*}commit-blur*//*blur-handler{*/function routeFocus(){/*field-blur{*//*commit-blur{*/
  const arrival=routeBlur.arrival,before=nav;
  if(arrival?.retry)return;/*}else{*//*}commit-blur*/
  /*embed{*/const a=doc.activeElement;if(!a||!r.contains(a))return;/*}else{*/const a=document.activeElement;/*}embed*/
  /*split-ime{*/if(a?.composing&&a.autofocus&&!traversing/*split-blur{*/&&!routeBlur.retry/*}else{*//*}split-blur*/&&routeSplitKeepsField(a))return;
  /*}else{*//*}split-ime*//*split-editor{*/const field=a?.matches('input[autofocus],textarea[autofocus]')?a:null;
  /*}else{*//*}split-editor*/routeBlur.field=a;
  try{/*split-blur{*/
    const retry=routeBlur.retry;
    routeBlur.retry=null;
    routeBlur.steps=[];
    for(const again of retry||[])routeFieldEvent({target:a},again);
    if(!routeBlur.pending)/*}else{*//*}split-blur*/a?.blur()/*split-blur{*/;
    if(routeBlur.pending)throw routeBlur.pending;/*}else{*//*}split-blur*/
  }finally{routeBlur.field=/*split-blur{*/routeBlur.steps=routeBlur.pending=/*}else{*//*}split-blur*/null}/*commit-blur{*/
  if(arrival)arrival.redirected=nav!==before;/*}else{*//*}commit-blur*/
  /*split-editor{*/return field;/*}else{*//*}split-editor*/
/*}else{*//*embed{*/const a=doc.activeElement;if(a&&r.contains(a))a.blur();/*}else{*/document.activeElement?.blur();/*}embed*//*}field-blur*/}/*}else{*//*}blur-handler*/
/*route.path*/
function routeNode(path/*frame-record{*/,visit,frame/*}else{*//*}frame-record*//*split-scroll-reader{*/,skipHidden/*}else{*//*}split-scroll-reader*//*scroll-index{*/,index/*}else{*//*}scroll-index*/){if(!path?.length)return;let node=r;for(let key of path){/*visit-frame{*/if(frame!=null&&visit!==routeTop()[0]&&typeof key==='string'){
  const pair=id=>JSON.stringify([frame,id+':0']);
  key=key.replace(pair(visit),pair(routeTop()[0]));
  /*text-visit{*/key=key.replace(pair('"'+visit+'"'),pair('"'+routeTop()[0]+'"'));/*}else{*//*}text-visit*/
}/*}else{*//*}visit-frame*//*scroll-index{*/if(node&&index){
  let row=index.get(node);
  if(!row)index.set(node,row={next:node.firstElementChild,keys:new Map()});
  while(row.next&&!row.keys.has(key)){
    const n=row.next,k=n.dataset.k;
    if(!row.keys.has(k))row.keys.set(k,n);
    row.next=n.nextElementSibling;
  }
  node=row.keys.get(key);
}else /*}else{*//*}scroll-index*/{/*wide-lookup{*/const parent=node;let steps=0;
node=parent?.firstElementChild;
while(node&&node.dataset.k!==key){
  if(++steps===8&&typeof key==='string'){
    const found=parent.querySelector(':scope>[data-k="'+CSS.escape(key)+'"]');
    if(found?.dataset.k===key){node=found;break;}
  }
  node=node.nextElementSibling;
}
/*}else{*/node=node?.firstElementChild;while(node&&node.dataset.k!==key)node=node.nextElementSibling;/*}wide-lookup*/}/*split-scroll-reader{*/if(skipHidden&&node&&(node===skipHidden||(!routeSplitShown||node!==routeSplitPane/*split-decl{*/&&!routeSplitPanes.includes(node)/*}else{*//*}split-decl*/)&&node.dataset.routeTop==='false'))return false;/*}else{*//*}split-scroll-reader*/}return node;}
/*frame-walk{*//*one-frame{*//*inline-owner{*//*}else{*/const routeOwner=node=>/*frame-of*/;/*}inline-owner*//*}else{*/function routeOwner(node){for(;node&&node!==r;node=node.parentElement){const frame=/*pane-frame{*/node.matches('[data-route-pane]')&&node.dataset.k.match(/\[.*/)?.[0]/*}else{*/node.getAttribute('data-route-frame')/*}pane-frame*/;if(frame)return JSON.parse(frame).at(-1)?.[0]??null;}return null;}/*}one-frame*//*}else{*//*frame-record{*/const routeOwner=()=>/*visit-loop*/;/*}else{*//*}frame-record*//*}frame-walk*/
const /*route-scroll{*/routeShown=node=>node&&!node.closest('[inert],[hidden]')/*}else{*/routeVisible=node=>node&&!node.disabled&&!node.closest('[inert],[hidden],[aria-hidden=true]')/*}route-scroll*/&&node.checkVisibility({visibilityProperty:true})/*route-scroll{*/,routeVisible=node=>routeShown(node)&&!node.disabled&&!node.closest('[aria-hidden=true]')/*}else{*//*}route-scroll*/;
