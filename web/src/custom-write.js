function $customWrite(node,attrs){
  const base=attrs.style;
  const before=node._customAttrs;
  /*control.adopt*/
  node._customAttrs=attrs;
  if(base!==undefined&&base!==before?.style){/*control.style*/}
  const css=attrs.$css;
  for(const name in before?.$css){
    if(!(name in css))node.style.removeProperty(name);
  }
  for(const name in css){
    const value=css[name];
    if(before?before.$css[name]===value:node.style.getPropertyValue(name)===(value??''))continue;
    if(value===null)node.style.removeProperty(name);
    else node.style.setProperty(name,value);
  }
}
// Compare authored declarations so an unrelated script edit survives the update.
function $customStyle(node,value,base){
  const next=document.createElement('div').style;
  /*control.parse*/
  const old=node._customStyle;
  if(old)for(const k of old)if(!next.getPropertyValue(k))node.style.removeProperty(k);
  for(const k of next){
    const text=next.getPropertyValue(k),priority=next.getPropertyPriority(k);
    if(!old||old.getPropertyValue(k)!==text||old.getPropertyPriority(k)!==priority)
      node.style.setProperty(k,text,priority);
  }
  node._customStyle=next;
}
