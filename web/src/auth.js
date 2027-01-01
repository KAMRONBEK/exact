const accountApp=/*account.app*/'',accountIssuer=/*account.issuer*/'',accountSession=/*account.session*/'',accountRows=/*account.rows*/[],accountScoped=/*account.scoped*/[],accountSignIn=/*account.sign-in*/-1,accountSignOut=/*account.sign-out*/-1;
const accountOrigin=new URL(accountSession,location.href).origin;
const accountBlank=resources.map(row=>row.value),accountUnsent=mutations.map(m=>m.value);
const accountTab=Math.random();
// `accountLogin` is the session's generation (LLP 1172.009 E5, E15): 'none' signed out, null
// until confirmed. It stays in this closure: never in storage, a URL, a message or a log.
const initial=read(),loginHeader='Exact-Login',locks=navigator.locks;
let accountGen=0,accountLogin=null,accountRejected=null,accountWait=null,accountHold=true,accountPart=null;
let accountOpening=Promise.resolve(null),accountStage=0,accountAsked=0,accountSeenNow=null,accountTell='arrival';
let accountLease=null,accountPaused=false,accountRefusals=0,accountRetryTimer=null,accountCheck=null,accountVerify=false,accountSubject='';
const accountPendingLeaves=new Map();
function accountClearLeaves(){for(const id of accountPendingLeaves.values())clearTimeout(id);accountPendingLeaves.clear();}
const accountChannel=new BroadcastChannel('exact-auth:'+accountApp+':'+accountIssuer/*public{*/+':'+accountTab/*}else{*//*}public*/);
accountChannel.onmessage=e=>accountHeard(e.data);

// A tab holds a shared lock while it uses a login. An account POST queues an exclusive lock
// before it asks the others to yield, so a tab that missed the notice still reads after it.
function accountRelease(){
  if(!accountLease)return;
  accountLease.logout=null;
  accountLease.end?.();
  accountLease=null;
}
function accountAcquire(logout){
  if(accountLease)return;
  const reader=accountLease={logout};
  (locks?locks.request(accountChannel.name,{mode:'shared'},()=>{
    if(reader!==accountLease)return;
    return new Promise(end=>{
      reader.end=end;
      // Only the latest session read issued by this turn may continue the POST.
      accountAsk();
      reader.ask=accountAsked;
    });
  }):Promise.reject(Error('auth.web needs Web Locks: open this page over HTTPS'))).catch(error=>{
    if(reader!==accountLease)return;
    accountRelease();
    accountFenceTurn(error.message);
  });
}
// A frozen document can miss a login change: it keeps no private answer and asks again.
addEventListener('pagehide',e=>{
  accountPaused=true;
  clearTimeout(accountRetryTimer);
  accountRelease();
  accountClearLeaves();
  if(!e.persisted)accountChannel.close();
  else accountFenceTurn();
});
addEventListener('pageshow',e=>{if(e.persisted){accountPaused=false;accountAsk();}});

function accountGate(indices,blocked){
  for(const i of indices){
    const gate=resources[i].gate;
    resources[i].gate=function(...args){return !blocked()&&gate.apply(this,args);};
  }
}
accountGate(accountScoped,()=>accountHold);
accountGate(accountRows,()=>!accountLease?.end||accountPendingLeaves.size||accountLeaving());
// The outstanding account POST, restricted to the current turn when fresh.
function accountLeaving(fresh=false){
  for(const m of mutations)for(const entry of m.active){
    if(entry.request?.change&&(!fresh||!entry.capability))return entry.request;
  }
}
// An account POST fences before it leaves: its answer's headers can already change the cookie.
// A refused turn takes the POST back and leaves the fence, so the tab fences again and asks.
function accountSend(request,change=false){
  if(accountHold)throw Error('login changed');
  request.login=accountLogin;
  if(change){
    accountFence();
    request.change=change;
    accountTell=true;
    queueMicrotask(()=>{
      if(mutations.some(m=>m.active.some(e=>e.request===request)))return;
      accountHold=accountTell=false;
      accountFenceTurn();
      accountAsk();
    });
  }
  return request;
}
// Checks an answer from the account origin before its body is read. The header goes on a
// copy, so the development request trace never holds it.
async function accountFetch(request,options){
  const url=new URL(request.url,location.href);
  /*public{*/
  if(!publicOrigins.has(url.origin)){options.credentials='omit';return fetch(url.href,options);}
  const send=()=>publicSend(request,options);
  if(request.check)request.ask=++accountAsked;
  /*}else{*/
  if(url.origin!==accountOrigin){options.credentials='omit';return fetch(url.href,options);}
  const send=()=>fetch(url.href,options);
  if(accountOrigin!==location.origin)options.credentials='include';
  if(request.check)request.ask=++accountAsked;
  else options.headers=[...options.headers,[loginHeader,request.login]];
  /*}public*/
  const gen=accountGen;
  let response;
  if(request.change){
    accountRelease();
    const result=locks.request(accountChannel.name,{signal:options.signal},send);
    accountChannel.postMessage({tab:accountTab,subject:'',sure:false});
    response=await result;
  }else response=await send();
  const value=response.headers.get(loginHeader);
  if(request.check){
    if(!value||!/(^|,)\s*no-store\s*(,|$)/i.test(response.headers.get('Cache-Control')))
      throw Error('the session answer needs an Exact-Login header and Cache-Control: no-store');
    request.login=value;/*settings{*/
    // Derive the partition before the confirmation turn reads any stored arguments.
    if(response.ok){
      const {subject}=await response.clone().json();
      if(subject)request.partition=await accountName(accountKeyOf(subject));
    }/*}else{*//*}settings*/
  }else if(value!==request.login){
    if(gen===accountGen&&!options.signal.aborted){
      accountRejected=request.login;
      accountTell=false;
      accountFenceTurn();
      accountChannel.postMessage({tab:accountTab,changed:true});
      accountAsk();
    }
    throw Error('the answer did not confirm Exact-Login');
  }
  return response;
}
function accountValid(raw){
  if(!raw||!['state','subject','error'].every(k=>typeof raw[k]==='string')||(raw.state==='signed-in')!==!!raw.subject)
    throw Error('expected the account record {state, subject, error}');
}
function accountKeyOf(subject){return subject?JSON.stringify([accountIssuer,subject]):'';}
function accountReaders(raw){
  for(const i of accountRows){
    const row=resources[i],failure=raw.error?['error',raw.error,'']:null;
    const state={value:row.decode(raw),pending:false,failed:!!failure,failure,active:null};
    Object.assign(row,state);
    for(const j of row.members||[])Object.assign(resources[j],state);
  }
}
/*views{*/
// A change of login draws the page without waiting for a view. What waits for one belongs to the old
// login: a press is dropped, and a link or a traversal opens its address again, as Back does.
// The first answer of a document changes no login.
function accountViews(){
  turn.bare=true;
  if(!accountGen||!turn.waits)return;
  const arrived=turn.waits.arrival;
  turn.waits=null;
  if(arrived)queueMicrotask(()=>turn.receive({navigationType:'traverse'}));
}
// A row drawn without its view keeps its inputs when the view arrives.
function accountRedraw(){
  if(typeof bindingCache!=='undefined')for(const row of bindingCache.values())row.inputs=[Symbol()];
  if(typeof regionCache!=='undefined')for(const row of regionCache.values())row.inputs=[Symbol()];
}/*}else{*//*}views*/
// A draft can copy any answer, so a fence resets state, visit locals and cached bindings with
// the answers. A queued or outstanding send fails as login-changed and is never sent again.
function accountFence(error=''){
  if(!accountHold){
    restore(initial);
    if(typeof routeLocals!=='undefined')/*observers{*/{
      // Keep the mutation indices until the view retires the arms that closed.
      for(const [key,local] of routeLocals)if(local.mutation===undefined)routeLocals.delete(key);
    }/*}else{*/routeLocals.clear();/*}observers*/
    if(typeof $bv!=='undefined')$bv=$bv.map(v=>v+1);
  }
  accountGen++;/*shown{*/
  r._picked?.forEach(url=>URL.revokeObjectURL(url));
  r._picked=null;/*}else{*//*}shown*//*views{*/
  accountViews();/*}else{*//*}views*//*esm{*/
  /*library{*/$appModP?.then(m=>m['exact:close']?.(),()=>{});/*}else{*//*}library*/
  $appMod=$appModP=null;/*}else{*//*}esm*/
  accountAsked++;
  if(accountLease)accountLease.logout=null;
  accountCheck?.abort();
  accountPart=null;/*settings{*/
  if(typeof persistOpen==='function')persistOpen(null);/*}else{*//*}settings*/
  accountOpening=Promise.resolve(null);
  accountHold=true;
  accountLogin=null;/*module-login{*/
  accountSources?.abort();
  accountSources=/*source-host{*/accountPartition=/*}else{*//*}source-host*/null;/*}else{*//*}module-login*/
  accountReaders({state:error?'error':'signed-out',subject:'',error});
  for(const i of accountScoped){
    const row=resources[i],blank={value:accountBlank[i],pending:false,failed:false,failure:null,active:null/*current{*/,asked:null,answered:null/*}else{*//*}current*/};/*esm{*/
    if(row.appEsm||row.appMember){
      Object.assign(blank,{seq:null,lastKey:null,signature:null});
    }/*}else{*//*}esm*/
    Object.assign(row,blank);
    for(const j of row.members||[])Object.assign(resources[j],blank,{value:row.initial()});
  }/*answers{*/
  $dropAnswers();/*}else{*//*}answers*/
  mutations.forEach((m,i)=>{
    const cancelled=/*observers{*/mutationPending(m)/*}else{*/m.waiting?.length||m.active.length/*}observers*/||m.failure?.[0]==='login-changed';
    const failure=cancelled?['login-changed','login changed','']:null;
    m.value=accountUnsent[/*instances{*/m.base??/*}else{*//*}instances*/i];/*handlers{*/
    if(m.completed)m.completed=[];/*}else{*//*}handlers*/
    Object.assign(m,{pending:false,failure,active:[],waiting:[],due:Infinity,next:Infinity,stalled:null});
  });
}
// A fence holds even when its turn cannot commit: the state is fenced without a view, every
// request of the login is retired and the account reports an error. The document keeps its
// last frame until a turn commits.
function accountFenceTurn(error=''){
  const result=turn(()=>accountFence(error));
  if(result!=='CommitRefused')return result;
  accountHold=false;
  accountFence(error||'the page could not show a login change');
  release();
  console.error('auth.web: a fence could not commit: '+turn.error?.message);
  return turn(()=>{});
}
function accountAsk(logout){
  if(accountPaused||accountPendingLeaves.size||accountLeaving())return;
  if(!accountLease?.end)return accountAcquire(logout);
  if(accountRows.length){turn(()=>{for(const i of accountRows)forced.add(i);});return;}
  accountCheck?.abort();
  accountCheck=new AbortController();
  const request={url:accountSession,check:true};
  accountFetch(request,{headers:{Accept:'application/json'},credentials:'same-origin',cache:'no-store',redirect:'error',signal:accountCheck.signal})
    .then(response=>response.ok?response.json():null)
    .then(raw=>accountConfirm(request,raw),error=>accountConfirm(request,null,error.message));
}
function accountConfirm(request,raw,error){
  if(request.ask!==accountAsked)return;
  const login=request.login;
  try{
    if(error)throw Error(error);
    accountValid(raw);
    if(raw.subject?login.length%4===1||!/^[A-Za-z0-9_-]{22,}$/.test(login):login!=='none')
      throw Error('Exact-Login is "none" signed out and at least 22 base64url characters signed in');
    if(login===accountRejected)throw Error('the session still answers the Exact-Login a source rejected');
    if(accountWait!==null&&raw.subject!==accountWait)throw Error('the session contradicts a login change that was just confirmed');
  }catch(e){
    console.error('auth.web: '+e.message);
    return accountFenceTurn(e.message);
  }
  const logout=raw.state==='signed-out'&&raw.subject===''&&raw.error===''&&
    request.ask===accountLease?.ask&&accountLease.logout;
  if(accountLease)accountLease.logout=null;
  const result=accountCommit(turn(()=>accountSeen(raw,login/*settings{*/,request.partition/*}else{*//*}settings*/)),logout);
  if(result==='Accepted')land();
  return result;
}
function accountSeen(raw,login/*settings{*/,partition/*}else{*//*}settings*/){
  const moved=accountLogin!==login;/*views{*/
  if(moved)accountViews();/*}else{*//*}views*/
  if(moved&&!accountHold){accountFence();accountTell=!accountVerify;}
  accountReaders(raw);
  accountLogin=login;
  accountSubject=raw.subject;
  accountVerify=false;
  accountRejected=accountWait=null;
  accountSeenNow={subject:raw.subject,moved/*settings{*/,partition/*}else{*//*}settings*/};/*settings{*/
  if(moved&&typeof persistOpen==='function')persistOpen(partition);/*}else{*//*}settings*/
  if(accountHold){accountHold=false;for(const i of accountScoped)forced.add(i);}
}
// A new document or a changed login is told to the other tabs only once its turn committed.
function accountCommit(result,logout){
  const seen=accountSeenNow;
  accountSeenNow=null;
  clearTimeout(accountRetryTimer);
  if(result==='CommitRefused'){
    accountFenceTurn();
    if(accountRefusals<3)accountRetryTimer=setTimeout(accountAsk,250*2**accountRefusals++);
    return result;
  }
  if(result!=='Accepted')return result;
  accountRefusals=0;
  if(seen.moved&&seen.subject){
    /*partition{*/const gen=accountGen;
    const name=/*settings{*/Promise.resolve(seen.partition)/*}else{*/accountName(accountKeyOf(seen.subject))/*}settings*/;/*source-host{*/
    accountPartition=name;/*}else{*//*}source-host*/
    accountOpening=name.then(key=>accountOpen(gen,key));/*}else{*/accountOpening=accountOpen(accountGen,accountKeyOf(seen.subject));/*}partition*/
    accountOpening.catch(()=>{});
  }
  if(accountTell)accountChannel.postMessage({tab:accountTab,subject:seen.subject,sure:true,arrival:accountTell==='arrival'});
  if(accountTell===true&&logout){
    const link=document.createElement('a');
    Object.assign(link,{href:logout,target:'_self',rel:'noreferrer',exactSignOut:true});
    link.click();
  }
  accountTell=false;
  return result;
}
/*partition{*/async function accountName(key){
    let name;/*}else{*/async function accountOpen(gen,key){
  let name,dir;
  try{/*}partition*/
    const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(accountApp+'\n'+key)));
    name='account-'+Array.from(digest.subarray(0,16),b=>b.toString(16).padStart(2,'0')).join('');
    /*partition{*/return name;
}
async function accountOpen(gen,name){
  let dir;
  try{
    /*}else{*//*}partition*/dir=await(await navigator.storage.getDirectory()).getDirectoryHandle(name,{create:true});
  }catch(error){throw Error('account storage is unavailable: '+(error?.message||error),{cause:error});}
  return gen===accountGen?accountPart={gen,name,dir}:null;
}
// Another tab's notice, never repeated: only a tab that changed the login itself still owes
// its confirmation. `sure:false` precedes that tab's account POST.
function accountHeard(data){
  if(!data||data.tab===accountTab||accountPaused)return;
  const post=accountLeaving();
  if(post){
    // The lock ends at the headers. Discard the destination but still confirm the POST.
    post.superseded=true;
    return;
  }
  if(accountTell!==true)accountTell=false;
  if(data.sure===false){
    clearTimeout(accountPendingLeaves.get(data.tab));
    const id=setTimeout(()=>{if(accountPendingLeaves.delete(data.tab))accountAsk();},15000);
    accountPendingLeaves.set(data.tab,id);
    accountFenceTurn();
    accountRelease();
    return;
  }
  // A new document's first confirmation ends every wait: a provider returns in another
  // document. Under this tab's subject it may be only a tab opening, so a ready tab keeps
  // its work and reads the session, which fences it if the generation differs.
  if(data.arrival){
    accountClearLeaves();
    if(!accountHold&&data.subject===accountSubject){accountVerify=true;return accountAsk();}
  }else if(accountPendingLeaves.size){
    clearTimeout(accountPendingLeaves.get(data.tab));
    if(!accountPendingLeaves.delete(data.tab)||accountPendingLeaves.size)return;
  }
  accountWait=data.changed?null:data.subject;
  accountFenceTurn();
  accountAsk();
}
function accountReceive(entry,reply,apply){
  const answer=decodeReply(entry,reply),request=entry.request;
  if(request.check)return accountConfirm(request,answer.raw,answer.failure?.[1]);
  const result=/*kept.reply-open*/apply(answer)/*kept.reply-close*/;
  if(request.change){
    if(entry.source===accountSignIn&&!answer.failure){
      const next=accountContinue(answer.raw);
      if(next){
        /*routed{*/publishing++;
        try{location.assign(next);}finally{publishing--;}/*}else{*/location.assign(next);/*}routed*/
        return result;
      }
    }
    let logout;
    if(entry.source===accountSignOut&&answer.raw?.ok===true){
      accountWait='';
      if(result==='Accepted'&&!request.superseded)logout=accountContinue(answer.raw,true);
    }
    accountAsk(logout);
  }
  return result;
}
// Check the scheme separately since a blob URL can share the account origin.
function accountContinue(raw,logout=false){
  if(raw?.ok!==true||raw.location===undefined)return;
  let next;
  if(typeof raw.location==='string'&&(!logout||raw.location.trim())){
    try{next=new URL(raw.location,!logout&&accountOrigin===location.origin?location.href:accountOrigin);}catch{}
  }
  const web=next&&(next.protocol==='https:'||next.protocol==='http:'&&['127.0.0.1','localhost','[::1]'].includes(next.hostname));
  if(web&&!next.username&&!next.password&&(next.origin===accountOrigin||!logout&&next.origin===new URL(accountIssuer).origin))return next.href;
  /*development{*/if(logout){
    const reason=!next?'Expected a URL.':!web?'Use HTTPS or loopback HTTP.':
      next.username||next.password?'Remove URL credentials.':'Use the account origin.';
    console.warn('auth.web: rejected sign-out location. '+reason);
  }/*}else{*//*}development*/
}
function accountStill(gen){if(gen!==accountGen)throw Error('signed out');}
// The confirmed login's partition. One that cannot open rejects with why (LLP 1172.009 E11).
async function accountFile(name){
  if(name!==undefined&&(typeof name!=='string'||!name||name.startsWith('.')||/[/\\\0]/.test(name)))throw TypeError('a note name is a file name not beginning with "."');
  const gen=accountGen,part=await accountOpening;
  if(!part||part.gen!==gen)throw Error('signed out');
  accountStill(gen);
  return {gen,part};
}
/*module-login{*/let accountSources;/*source-host{*/
let accountPartition;/*}else{*//*}source-host*/
function accountSource(){
  if(accountHold)throw Error('login changed');
  const {signal}=accountSources??=new AbortController();/*source-host{*/
  const partition=accountPartition;
  return {signal,files:()=>{
    signal.throwIfAborted();
    if(!partition)throw Error('signed out');
    return partition;
  }};/*}else{*/return {signal};/*}source-host*/
}
/*}else{*//*}module-login*/r.exactAccount=Object.freeze({
  partition:()=>accountPart&&accountPart.gen===accountGen?accountPart.name:null,
  async list(){
    const {gen,part}=await accountFile(),names=[];
    for await(const name of part.dir.keys())if(!name.startsWith('.'))names.push(name);
    accountStill(gen);
    return names.sort();
  },
  async read(name){
    const {gen,part}=await accountFile(name);
    let text=null;
    try{text=await(await(await part.dir.getFileHandle(name)).getFile()).text();}
    catch(error){if(error.name!=='NotFoundError'){accountStill(gen);throw error;}}
    accountStill(gen);
    return text;
  },
  // A write is staged under a hidden name, moved into place only while the login it began
  // under holds, and checked again once in place. A refused write removes its stage, and the
  // name too once it was placed or created, so the name it would have written never appears.
  async write(name,text){
    const {gen,part}=await accountFile(name),stage='.stage-'+accountTab+'-'+ ++accountStage;
    const put=async handle=>{
      const out=await handle.createWritable();
      try{await out.write(text);accountStill(gen);await out.close();}
      catch(error){await out.abort().catch(()=>{});throw error;}
    };
    let prior=null;
    try{prior=await(await(await part.dir.getFileHandle(name)).getFile()).arrayBuffer();}
    catch(error){if(error.name!=='NotFoundError'){accountStill(gen);throw error;}}
    accountStill(gen);
    const file=await part.dir.getFileHandle(stage,{create:true});
    let placed=false;
    try{
      await put(file);
      accountStill(gen);
      if(typeof file.move==='function'){await file.move(part.dir,name);placed=true;}
      else{
        placed=prior===null;
        await put(await part.dir.getFileHandle(name,{create:true}));
        placed=true;
        await part.dir.removeEntry(stage);
      }
      accountStill(gen);
    }catch(error){
      await part.dir.removeEntry(stage).catch(()=>{});
      if(placed){
        if(prior===null)await part.dir.removeEntry(name).catch(()=>{});
        else{
          try{
            const out=await(await part.dir.getFileHandle(name,{create:true})).createWritable();
            await out.write(prior);await out.close();
          }catch{}
        }
      }
      throw error;
    }
  },
});
accountAsk();
