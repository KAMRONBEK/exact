function scopeCovered(identity,old,version,members/*flat{*/,site,key/*}else{*//*}flat*/){if(!old)return old;const inputs=version(/*flat{*/site,key/*narrow{*/,true/*}else{*//*}narrow*//*}else{*//*narrow{*/true/*}else{*//*}narrow*//*}flat*/);if(/*flat{*/shapeSameInputs(inputs,old.memberInputs/*narrow{*/.slice(old.memberInputs.length-inputs.length)/*}else{*//*}narrow*/)/*}else{*//*narrow{*/inputs.every((v,i)=>cacheEqual(v,old.memberInputs[old.memberInputs.length-inputs.length+i]))/*}else{*/inputs.length===old.memberInputs.length&&inputs.every((v,i)=>cacheEqual(v,old.memberInputs[i]))/*}narrow*//*}flat*/)/*narrow{*/{cacheMembership(old,inputs);return old;}/*}else{*/return old;/*}narrow*/const next=members(/*flat{*/site,key/*}else{*//*}flat*/),live=new Set(next),removed=old.members.filter(key=>!live.has(key));const entry={...old,memberInputs:inputs,members:next,invalid:old.invalid||removed.length>0,scope:removed.length&&old.scope?scopePrune(old.scope,removed):old.scope};regionCache.set(identity,entry);return entry;}
function scopePrune(scope,removed){/*locals{*/const paths=new Set(),locals=new Set(),owner=k=>k.slice(k.indexOf(',')+1,-1),path=k=>k.slice(k.indexOf('|')+1);for(const k of removed)(k[0]==='p'?paths:locals).add(k.slice(2));const cache=new Set(paths);for(const k of locals)cache.add(owner(k));/*}else{*/
const paths=new Set(),path=k=>k.slice(k.indexOf('|')+1);
for(const k of removed)paths.add(path(k));
/*}locals*/function within(k,set){while(!set.has(k)){const i=k.lastIndexOf('],');if(i<0)return;k=k.slice(0,i+1)+']';}return true;}
function prune(a){
const b=scopeNew();
let changed=false;
/*locals{*/if(a.locals)for(const k of a.locals)if(locals.has(k)||within(owner(k),paths))changed=true;else(b.locals??=new Set()).add(k);
/*}else{*//*}locals*/if(a.entries)for(const k of a.entries)if(within(/*locals{*/path(path(k)),cache/*}else{*/path(k.slice(2)),paths/*}locals*/))changed=true;else(b.entries??=new Set()).add(k);
if(a.children)for(const [id,child]of a.children){
if(within(path(id),paths)){changed=true;continue;}
const kept=prune(child);
(b.children??=new Map()).set(id,kept);
if(kept!==child){changed=true;/*viewport-members{*/const entry=regionCache.get(id);if(entry)regionCache.set(id,{...entry,scope:kept,invalid:true});else{b.entries?.delete('b|'+id);if(viewportRegions.has(id)){bindingCache.delete(id);viewportForget(id);}}/*}else{*/if(id.startsWith('n'))b.entries?.delete('b|'+id);else{const entry=regionCache.get(id);if(entry)regionCache.set(id,{...entry,scope:kept,invalid:true});}/*}viewport-members*/}
}
return changed?b:a;
}
return prune(scope);}
/*narrow{*/function cacheMembership(entry,inputs){const previous=entry.memberInputs;if(previous.length===inputs.length&&inputs.every((v,i)=>v===previous[i]))return;cacheUndo?.push([Object.assign,entry,{memberInputs:previous}]);entry.memberInputs=inputs;}/*}else{*//*}narrow*/