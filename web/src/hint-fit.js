{
const key='data-exact-placeholder-choices',selector='input['+key+']';
const widths=new Map(),measure=document.createElement('canvas').getContext('2d');
function fit(field){
  const width=widths.get(field);
  if(width===undefined)return;
  const hints=field.getAttribute(key).split('\n').filter(Boolean);
  const style=getComputedStyle(field,'::placeholder');
  measure.font=style.font||[style.fontStyle,style.fontWeight,style.fontSize,style.fontFamily].join(' ');
  measure.letterSpacing=style.letterSpacing==='normal'?'0px':style.letterSpacing;
  measure.wordSpacing=style.wordSpacing==='normal'?'0px':style.wordSpacing;
  measure.direction=style.direction;
  measure.fontKerning=style.fontKerning;
  const fallback=hints.pop()??'';
  const hint=hints.find(text=>measure.measureText(text).width<=width)??fallback;
  if(field.placeholder!==hint)field.placeholder=hint;
}
const sizes=new ResizeObserver(rows=>{
  for(const {target,contentRect} of rows)if(widths.has(target)){
    widths.set(target,contentRect.width);
    fit(target);
  }
});
function watch(field){
  if(widths.has(field))return;
  widths.set(field,undefined);
  sizes.observe(field);
}
function change(rows){
  const dirty=new Set();
  let removed=false;
  for(const {type,target,addedNodes,removedNodes,attributeName} of rows){
    if(type==='attributes'){
      if(attributeName===key){
        if(target.matches(selector))watch(target);
        else removed=true;
        dirty.add(target);
      }else for(const field of widths.keys()){
        if(target===document.documentElement||target.contains(field))dirty.add(field);
      }
      continue;
    }
    if(removedNodes.length)removed=true;
    for(const node of addedNodes)if(node.nodeType===1){
      if(node.matches(selector))watch(node);
      node.querySelectorAll(selector).forEach(watch);
    }
  }
  if(removed)for(const field of widths.keys())if(!root.contains(field)||!field.hasAttribute(key)){
    widths.delete(field);
    sizes.unobserve(field);
  }
  dirty.forEach(fit);
}
const changes=new MutationObserver(change);
const styles=['style','class','dir','lang','data-exact-mode'];
changes.observe(root,{subtree:true,childList:true,attributeFilter:[key,'data-exact-placeholder-size',...styles]});
changes.observe(document.documentElement,{attributeFilter:styles});
// WebKit can resolve ready without sending loadingdone.
const loading=()=>document.fonts.ready.then(()=>widths.forEach((_,field)=>fit(field)));
document.fonts.addEventListener('loading',loading);
if(document.fonts.status==='loading')loading();
/*added*/
root.querySelectorAll(selector).forEach(watch);
}
