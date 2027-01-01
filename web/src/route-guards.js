/*settles{*/var routeSettled=new Set(),routeAsk;
let routeHolding=false/*part{*/,routePart=[]/*}else{*//*}part*/;
function routeSetHold(v){routeHolding=!!v;/*part{*/if(!v)routePart=[];/*}else{*//*}part*//*hold.slot*/}/*}else{*//*}settles*/
const routeGuards=new Map([/*guard.rows*/]);
/*signals{*/let routeRefused=false;/*}else{*//*}signals*/
/*refusals{*/var routeClean,routeCleanStored;
function routeAtReset(adm){
  const reset=routeMove('preview',nav,adm.url,adm);
  return nav.tab===reset.tab&&nav.tabs.length===reset.tabs.length&&nav.tabs.every(([name,stack],i)=>{
    const [tab,entries]=reset.tabs[i];
    return name===tab&&stack.length===entries.length&&stack.every((e,j)=>
      e[1]===entries[j][1]&&e[2]===entries[j][2]&&e[5]===entries[j][5]);
  });
}
function routeCleans(from){
  routeClean=Object.fromEntries(nav.tabs.map(([n,{0:e,length}])=>[n,from??routeClean[n],e,length]).filter(([n,id,e,length])=>
    e[0]>=id&&length<2&&e[1]===n&&!e[5]&&!e[2].includes('?')&&(a=>a.held||a.redirected)(routeAdmit(routeURL(e[2],true)))));
}
function routeCleanOpen(){
  const saved=JSON.parse(sessionStorage.getItem(routeAfKey+':clean'));
  if(historyEntry().getState()==null)return Object.fromEntries(nav.tabs.filter(([n])=>saved?saved[1][n]>=0:!navigation.entries().some(e=>e.getState()?.scope)).map(([n])=>[n,0]));
  return saved?.[0]===routeScope?saved[1]:{};
}
function routeCleanStore(){
  const next=JSON.stringify([routeScope,routeClean]);
  if(routeCleanStored!==next)try{
    sessionStorage.removeItem(routeAfKey+':clean');
    sessionStorage.setItem(routeAfKey+':clean',next);
    routeCleanStored=next;
  }catch{}
}
/*}else{*//*}refusals*/var routeAdmit=/*next{*/(d,top=[0,d.row.name,d.url,0,0,d.fragment])/*}else{*/d/*}next*/=>{
  let cur=d,hop=0,red=false;
  while(hop++<routeRows.length){
    const gs=routeGuards.get(cur.row.name);
    if(!gs)break;
    let moved=false;
    for(const g of gs){
      /*settles{*/if(!g[3].every(r=>/*fences{*/!routeFenceNext&&/*}else{*//*}fences*/routeSettled.has(r)/*reads{*/||resources[r].platform?.sequence/*}else{*//*}reads*/))return {...cur,held:true};/*}else{*//*}settles*/
      let ok=false;
      try{ok=g[0]()===true;}catch{ok=false;}
      if(!ok){
        let t=g[1];
        /*next{*/if(routeURL(t,true).row.name!==top[1]&&g[2]&&!t.includes('next='))t+=(t.includes('?')?'&':'?')+'next='+urlEncode(top[2]+(top[5]?'#'+top[5]:/*part{*/routePart[0]===top&&routePart[1]?'#'+routePart[1]:/*}else{*//*}part*/''));/*}else{*//*}next*/
        cur=routeURL(t,true);/*tabs{*/cur.tab=g[4];/*}else{*//*}tabs*/
        red=true;moved=true;break;
      }
    }
    if(!moved)break;
  }
  if(red){cur.redirected=true;cur.status=302;}
  return cur;
};
function routeGuardEnforce(hop=0,asked){
  const stack=nav.stack,top=stack.at(-1);
  if(!top)return;
  asked??=top;
  /*refusals{*/if(!routeClean)try{routeClean=routeCleanOpen();}catch{routeClean={};}
  routeCleans(/*signals{*/routeFenceNext?published?.next:/*}else{*//*}signals*/undefined);/*}else{*//*}refusals*/
  for(const e of stack){
    const d=routeURL(e[2]+(e[5]?'#'+e[5]:''),true),adm=routeAdmit(d/*next{*/,asked/*}else{*//*}next*/);
    if(adm.held){/*settles{*/routeSetHold(true);/*}else{*//*}settles*/return;}
    if(adm.redirected&&(stack.length!==2||adm.row.name!==top[1])){
      /*settles{*/routeSetHold(false);/*}else{*//*}settles*/
      const back=e===top&&stack.length>1/*expanded{*/&&(!adm.tab||adm.tab===nav.tab)/*}else{*//*}expanded*/;
      nav=routeMove(back?'go':'open',back?routeMove('back',nav,''):nav,adm.url+(adm.fragment?'#'+adm.fragment:''),adm);
      /*sheets{*/if(!(routeTop()[0]<published?.next))sheetShown.delete(e[0]);/*}else{*//*}sheets*/
      if(hop<routeRows.length)return routeGuardEnforce(hop+1,asked);
      break;
    }
  }
  if(nav.tabs){
    let tabs=nav.tabs,cloned=false;/*refusals{*/let refused=false;/*}else{*//*}refusals*/
    for(let ti=0;ti<tabs.length;ti++){
      const t=tabs[ti];
      if(t[0]===nav.tab)continue;
      for(let i=0;i<t[1].length;i++){
        const e=t[1][i],d=routeURL(e[2]+(e[5]?'#'+e[5]:''),true),adm=routeAdmit(d/*next{*/,asked/*}else{*//*}next*/);
        if(adm.held){/*settles{*/routeSetHold(true);/*}else{*//*}settles*/return;}
        if(adm.redirected){
          if(i>0){
            if(!cloned){tabs=tabs.map(x=>[...x]);cloned=true;}
            tabs[ti][1]=t[1].slice(0,i);
          }else{/*refusals{*/
            if(routeClean[t[0]]>=0)break;
            if(refused||=asked===top&&top[1]===adm.row.name&&routeAtReset(adm)){
              /*signals{*/routeRefused||routeFenceNext||routeFenceBump();/*}else{*//*}signals*/
              break;
            }
            /*signals{*/const told=routeRefused||routeFenceNext,sent=routeFenceNext;/*}else{*//*}signals*/
            /*settles{*/routeSetHold(false);/*}else{*//*}settles*/
            const from=nav.next;nav=routeMove('reset',nav,adm.url+(adm.fragment?'#'+adm.fragment:''),adm);
            /*signals{*/const fence=told?sent:routeFenceNext;routeFenceNext=null;/*}else{*//*}signals*/
            routeCleans(from);
            /*signals{*/routeFenceNext=fence;/*}else{*//*}signals*/
            return;
          /*}else{*//*}refusals*/}
          break;
        }
      }
    }
    if(cloned)nav=routeShape({tabs,tab:nav.tab,next:nav.next/*cover{*/,was:nav.was/*}else{*//*}cover*/});
    /*signals{*/routeRefused=refused;/*}else{*//*}signals*/
  }
  /*settles{*/routeSetHold(false);/*}else{*//*}settles*/
}
