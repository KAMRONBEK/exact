{
// A text that wraps takes the largest size that fits its box, in steps of 1/64 px, down to its limit.
// The rule is that of `leaf/fit.rs` in the layout engine.
const known=new Map(),own=new WeakMap(),sizes=new ResizeObserver(rows=>{
  const changed=new Set(rows.map(row=>row.target));
  refit([...known.keys()].filter(text=>(changed.has(text)||changed.has(holder(text)))&&moved(text)));
});
// Forgets the changes that this script makes. A page that never changes has no need of it.
let settle=()=>{};
// A text at the top of a shadow tree has no parent element.
const holder=text=>text.parentElement??text;
// An absolute copy can have a different containing block. The shorthand can still
// hold percentages, so take the used lengths from the four sides.
const paddingOf=s=>[s.paddingTop,s.paddingRight,s.paddingBottom,s.paddingLeft].join(' ');
// What the size depends on: the box, and what the text inherits.
function room(text){
  if(!text.getClientRects().length)return '';
  const style=getComputedStyle(text),around=getComputedStyle(holder(text));
  return [style.width,style.height,style.minHeight,paddingOf(style),around.width,around.height,around.fontFamily,around.fontSize,around.fontWeight,
    around.fontStyle,around.lineHeight,around.letterSpacing,around.whiteSpace,around.overflowWrap,limit(around)].join();
}
const limit=style=>style.getPropertyValue('--exact-text-fit');
const moved=text=>text.isConnected&&room(text)!==known.get(text);
// Page declarations have normal priority. Mark our overrides so a new page declaration wins
// even when it has exactly the value we measured.
function write(node,name,value){
  const page=own.get(node)??{},style=node.style;
  if(value===undefined){
    if(name in page&&style.getPropertyPriority(name))style.setProperty(name,page[name]);
    delete page[name];
  }else{
    page[name]??=style.getPropertyValue(name);
    style.setProperty(name,value,'important');
    own.set(node,page);
  }
}
function fit(text){
  if(!text.getClientRects().length)return;
  const parts=[text,...text.querySelectorAll('*')];
  for(const part of parts)write(part,'font-size');
  write(text,'text-fit');
  const style=getComputedStyle(text),{width}=style,padding=paddingOf(style),share=parseFloat(limit(style));
  if(!(share<100&&parseFloat(width)>=0)||style.whiteSpace==='nowrap')return;
  // The browser would shrink a word that is too wide below the limit.
  write(text,'text-fit','none');
  const points=parts.map(part=>parseFloat(getComputedStyle(part).fontSize));
  const pixels=size=>Math.min(points[0],size/64);
  // Three copies out of the flow, so that measuring moves nothing: the lines that a `line-clamp`
  // leaves, all the lines, and the longest word.
  const unclamped={display:'block',webkitLineClamp:'none'};
  // WebKit can lose an inline clamp when it clones a style that the page has changed.
  const copies=[{webkitLineClamp:style.webkitLineClamp},unclamped,{...unclamped,width:'min-content'}].map(more=>{
    const copy=text.cloneNode(true);
    copy.removeAttribute('id');
    Object.assign(copy.style,{position:'absolute',inset:'auto',visibility:'hidden',transition:'none',
      animation:'none',padding,width,aspectRatio:'auto',height:'auto',minWidth:0,maxWidth:'none',minHeight:0,maxHeight:'none'},more);
    return copy;
  });
  // A minimum in lh depends on the lines themselves. The word copy needs only
  // its width, so use a zero line height there to detect that dependency.
  copies[2].style.minHeight=text.style.minHeight;
  // A hidden copy reports the cascaded height before layout turns auto into pixels.
  copies[2].style.height=text.style.height;
  copies[2].style.display='none';
  copies[2].style.lineHeight=0;
  text.after(...copies);
  const copied=copies.map(copy=>[copy,...copy.querySelectorAll('*')]);
  const [shown,all,word]=copies.map(copy=>getComputedStyle(copy));
  const automatic=word.height==='auto';
  copies[2].style.display='block';
  copies[2].style.height='auto';
  const over=(length,room)=>parseFloat(length)>parseFloat(room)+.02;
  const fits=(size,height)=>{
    for(const nodes of copied)nodes.forEach((node,i)=>node.style.fontSize=points[i]*pixels(size)/points[0]+'px');
    return !(style.overflowWrap==='normal'&&over(word.width,width)||over(all.height,shown.height)||over(all.height,height));
  };
  const step=points=>Math.ceil(points*64-.01),least=step(points[0]*share/100),most=step(points[0]);
  const largest=(size,height)=>{
    if(least>=size||fits(size,height))return size;
    let best=least;
    if(fits(best,height))while(size-best>1){
      const middle=(size+best)>>1;
      if(fits(middle,height))best=middle;else size=middle;
    }
    return best;
  };
  const draw=size=>{
    if(size<most)parts.forEach((part,i)=>write(part,'font-size',points[i]*pixels(size)/points[0]+'px'));
    return size;
  };
  // Size an automatic box from the lines that fit its minimum. A fixed or stretched
  // box can have more room once the parent has laid it out.
  const target=automatic&&style.minHeight.endsWith('px')&&word.minHeight===style.minHeight&&parseFloat(style.minHeight);
  const wide=largest(most,'Infinity');
  const initial=draw(target?largest(wide,target):wide);
  const height=style.height;
  // At the limit the lines themselves can account for all the extra height.
  if(!target||over(height,target)&&(initial!==least||over(height,shown.height))){
    const final=largest(wide,height);
    if(final===most&&initial<most)for(const part of parts)write(part,'font-size');
    else draw(final);
  }
  for(const copy of copies)copy.remove();
}
function refit(texts){
  if(!texts.length)return;
  // Sizes that this changes are observed again in the next frame, after the browser has delivered these.
  sizes.disconnect();
  for(const text of texts)if(text.isConnected)fit(text);
  for(const text of texts)if(text.isConnected)known.set(text,room(text));
  settle();
  requestAnimationFrame(observe);
}
function observe(){
  for(const text of known.keys())if(text.isConnected){
    sizes.observe(text);
    sizes.observe(holder(text));
  }else known.delete(text);
}
// A function declaration in a classic script would replace window.find.
const find=()=>{
  const added=[...root.querySelectorAll('[data-exact-text-fit]')].filter(text=>!known.has(text));
  for(const text of added)known.set(text,'');
  refit(added);
};
function change(rows){
  const texts=new Set();
  for(const {type,target} of rows){
    if(target===document.documentElement){
      for(const text of known.keys())texts.add(text);
      continue;
    }
    const text=(target.closest?target:target.parentElement)?.closest('[data-exact-text-fit]');
    if(known.has(text))texts.add(text);
    else if(type==='attributes')for(const text of known.keys())if(target.contains(text)&&moved(text))texts.add(text);
  }
  refit([...texts]);
  if(rows.some(row=>row.type==='childList'))find();
}
// WebKit can resolve ready without sending loadingdone.
const loading=()=>document.fonts.ready.then(()=>refit([...known.keys()]));
document.fonts.addEventListener('loading',loading);
if(document.fonts.status==='loading')loading();
/*added*/
find();
}
