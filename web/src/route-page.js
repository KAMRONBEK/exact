const r=document.currentScript.parentElement;/*prelude*/
/*tabs{*/const roots=routeRows.filter(r=>!r.notfound&&r.parent===null);/*}else{*//*}tabs*/let nav;const routeTop=()=>nav;
/*own{*/try{const d=routeURL(location.pathname+location.search,true);/*}else{*//*embed.open*//*}own*/let depth=0,row=d.row;
/*tab-contexts{*/if(d.ctx){row=d.ctx.row;depth=1;}
/*}else{*//*}tab-contexts*//*peers{*/let peer=false;for(let p=row;p;p=routeRows[p.parent])if(p.peer)peer=true;/*}else{*//*}peers*//*reserved{*//*route.ancestor*/while(row.parent!==null){row=routeRows[row.parent];if(routeAncestor(row,d.params))depth++;}
/*}else{*/while(row.parent!==null){depth++;row=routeRows[row.parent];}/*}reserved*/
nav=[/*tabs{*/d.row.notfound?roots.length:depth?roots.length+depth-1/*context-query{*/+!!d.ctx?.url.includes('?')/*}else{*//*}context-query*/:roots.findIndex(r=>r.name===row.name)/*}else{*/d.row.notfound?1:depth/*}tabs*/,
d.row.name,d.url,/*tabs{*/(row.notfound?roots[0]:row).name/*}else{*/routeRows.find(r=>!r.notfound&&r.parent===null).name/*}tabs*/,
paramNames.map(n=>d.params[n]||''),/*own{*/location.hash.slice(1)/*}else{*//*embed.fragment*//*}own*/];
/*depth{*//*own{*/var /*}else{*//*}own*/visitCount=d.row.notfound?2:depth+1/*peers{*/-Number(peer)/*}else{*//*}peers*/;/*}else{*//*}depth*/
/*own{*/if(location.pathname+location.search!==d.url)history.replaceState(history.state,'',d.url+location.hash);/*}else{*//*embed.stamp*//*}own*/
}catch(refusal){r.textContent=JSON.stringify(refusal);return;}const k='';
