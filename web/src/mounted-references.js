const refKinds=REFERENCE_RULES;
const refNames=Object.keys(refKinds);
const refAttrs=refNames.map(name=>'data-exact-ref-'+name);
const refSelector=refAttrs.map(name=>'['+name+']').join(',')||':not(*)';

function mountedTarget(id,key,command/*copies{*/,copy/*}else{*//*}copies*//*covered{*/,fallback/*}else{*//*}covered*/){
  const group=focusTargets.get(id);
  if(!group||!r.isConnected)return;
  /*copies{*/let/*}else{*/const/*}copies*/ targets=/*covered{*/command?commandTargets(group,key):/*}else{*//*}covered*/group.nodes.size===1?group.nodes:focusRowTargets(group.rows,key)??/*covered{*/fallback(group.nodes)/*}else{*/group.nodes/*}covered*/;
  /*copies{*/// Each copy of a component names its own dialog. The number is the dialog's place in the app.
  if(copy!=null)targets=new Set([...targets].filter(node=>/^n\d+/.exec(node.dataset.k)?.[0]==='n'+copy));
  /*}else{*//*}copies*/if(targets.size!==1)return;
  const node=targets.values().next().value;
  /*covered{*/if(command&&inCoveredPage(node))return;
  /*}else{*//*}covered*/if(r.getRootNode().getElementById(node.id)===node)return node;
}
function mountedDialog([command,id/*copies{*/,copy/*}else{*//*}copies*/],key){
  refreshFocusRecords(focusObserver.takeRecords());
  const node=mountedTarget(id,key,true/*copies{*/,copy/*}else{*//*}copies*/);
  if(!(node instanceof HTMLDialogElement)||node.matches(':popover-open'))return;
  /*exits{*//*bound-dialog{*/if(command==='showModal')endBoundExit(node);
  /*}else{*//*}bound-dialog*/if(command==='showModal')node.dispatchEvent(new Event('exact-open'));
  /*}else{*//*}exits*/if(command==='showModal'&&!node.open)node.showModal();
  else if(command==='close'&&node.open/*exits{*/&&node.dispatchEvent(new Event('exact-close',{cancelable:true}))/*}else{*//*}exits*/)node.close();
}

// Public IDs address unique mounts. Keep the row ID for when a second copy appears.
const scopedIds=new WeakMap();
function mountedIds(ids,coverage){
  const root=r.getRootNode();
  for(const [name,{nodes}] of focusTargets){
    // Coverage can change which copy of a repeated ID is public.
    if(coverage&&nodes.size>1)ids.add(name);
    const live=/*covered{*/liveTargets(nodes)/*}else{*/nodes/*}covered*/;
    const target=live.size===1?live.values().next().value:null;
    for(const node of nodes){
      // A duplicate DOM ID can hide a row addressed by its public name.
      if(ids?.has(node.id))ids.add(name);
      const scoped=scopedIds.get(node);
      if(scoped&&node!==target){node.id=scoped;scopedIds.delete(node);}
    }
    const id=/*form{*/target?.form?name.replace(/^(?:FIELD_NAMES)$/,'$&@field'):/*}else{*//*}form*/name;
    if(target&&focusRows.get(target)?.[0]/*drawings{*/&&!target.ownerSVGElement/*}else{*//*}drawings*/&&target.id!==id&&!root.getElementById(id)){
      scopedIds.set(target,target.id);
      target.id=id;
    }
  }
}

// A missing target can appear later. Keep its readers until their references change.
const refReaders=new Map(),referenceTree='[id],'+refSelector;
const referenceIds=raw=>raw?.match(/[^\t\n\f\r ]+/g)??[];
function unlinkReference(node,raw){
  for(const id of referenceIds(raw)){
    const set=refReaders.get(id);
    if(set?.delete(node)&&!set.size)refReaders.delete(id);
  }
}
let detachedReferences=false;
function referenceSources(records){
  let coverage=false;
  const ids=new Set(),sources=new Set();
  function markId(id){
    if(!id)return;
    // A light DOM embed removes its prefix here. Readers use the authored ID.
    const ownId=id;
    ids.add(id).add(ownId);
    /*form{*/if(ownId.endsWith('@field'))ids.add(ownId.replace(/@field$/,''));/*}else{*//*}form*/
  }
  function mark(node){
    markId(node.id);
    const alias=focusRows.get(node)?.[0];
    if(alias)ids.add(alias);
    if(node.matches(refSelector))sources.add(node);
  }
  for(const {target,attributeName,addedNodes,removedNodes,oldValue} of records){
    if(attributeName==='id'||attributeName==='data-k'){
      if(attributeName==='id')markId(oldValue);
      mark(target);
    }else if(attributeName){
      const i=refAttrs.indexOf(attributeName);
      if(i<0){coverage=true;continue;}
      unlinkReference(target,oldValue);
      if(!target.hasAttribute(attributeName))target.removeAttribute(refNames[i]);
      sources.add(target);
    }else{
      for(const node of [...addedNodes,...removedNodes]){
        if(!('tagName' in node))continue;
        mark(node);
        if(node.firstElementChild)for(const child of node.querySelectorAll(referenceTree))mark(child);
      }
    }
  }
  // A disconnected mount cannot resolve even a unique target. Check every reference once it is back.
  detachedReferences||=!r.isConnected;
  if(!records.length||detachedReferences&&r.isConnected){
    detachedReferences=!r.isConnected;
    refReaders.clear();
    mountedIds();
    return r.querySelectorAll(refSelector);
  }else if(ids.size||coverage){
    mountedIds(ids,coverage);
    for(const id of ids)for(const node of refReaders.get(id)??[])sources.add(node);
  }
  return sources;
}
function mountedReferences(records){
  refreshFocusRecords(focusObserver.takeRecords());
  /*covered{*/// A keyed match still takes precedence. Only the fallback is shared for this pass.
  let visible,changes;
  function fallback(nodes){
    // A custom element can change pane coverage while it reflects a reference.
    if(!visible){
      visible=new Map();
      changes=new MutationObserver(()=>{});
      changes.observe(r.getRootNode(),{subtree:true,childList:true,attributeFilter:['id','inert','data-route-pane','data-route-top']});
    }else if(changes.takeRecords().length)visible.clear();
    if(!visible.has(nodes))visible.set(nodes,liveTargets(nodes));
    return visible.get(nodes);
  }
  /*}else{*//*}covered*/for(const node of referenceSources(records)){
    if(!r.contains(node)){
      for(const attr of refAttrs)unlinkReference(node,node.getAttribute(attr));
      continue;
    }
    for(const [i,attr] of refAttrs.entries()){
      const raw=node.getAttribute(attr);
      if(raw===null)continue;
      const ids=referenceIds(raw);
      for(const id of ids){
        if(!refReaders.has(id))refReaders.set(id,new Set());
        refReaders.get(id).add(node);
      }
      const names=[]/*copies{*/,copies=refNames[i]==='commandfor'?JSON.parse(node.dataset.exactCopy??'[]'):[]/*}else{*//*}copies*/;
      const name=refNames[i],kind=refKinds[name];
      for(const id of ids){
        const target=mountedTarget(id,node.dataset.k?.replace(/^n[0-9]+/,''),false/*copies{*/,copies.find(([name])=>name===id)?.[1]/*}else{*//*}copies*//*covered{*/,fallback/*}else{*//*}covered*/);
        if(!target){if(kind!=='partial')break;continue;}
        names.push(target.id);
      }
      if(!names.length||kind!=='partial'&&names.length!==ids.length||kind==='single'&&ids.length>1)node.removeAttribute(name);
      else if(node.getAttribute(name)!==names.join(' '))node.setAttribute(name,names.join(' '));
    }
  }
  /*covered{*/changes?.disconnect();
  /*}else{*//*}covered*/
}
new MutationObserver(mountedReferences).observe(r,{subtree:true,childList:true,attributeOldValue:true,attributeFilter:['id','data-k','inert','data-route-top',/*covered{*/'data-route-pane',/*}else{*//*}covered*/...refAttrs]});
mountedReferences([]);
