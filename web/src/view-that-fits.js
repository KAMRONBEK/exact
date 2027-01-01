{
// A box shows the first of its children that fits, or else the last one. Its own natural
// width is that of the first child, so its width never depends on the choice.
const root=/*root*/null,name='data-exact-view-that-fits',shown='data-exact-fits',apart='dialog,[popover]',known=new Map(),
  // What a turn writes to a box, its attributes and its style, holds nothing of this script: the
  // script has attributes of its own, and each box has a rule for its natural width.
  settled='data-exact-fit',measuring='data-exact-fit-measure',intrinsic='contain-intrinsic-inline-size',
  sheet=new CSSStyleSheet(),
  sizes=new ResizeObserver(()=>refit([...known.keys()].filter(moved),requestAnimationFrame));
// Forgets the changes that this script makes. A page that never changes has no need of it.
let settle=()=>{};
const px=value=>parseFloat(value)||0;
const edges=s=>px(s.paddingTop)+px(s.paddingBottom)+px(s.borderTopWidth)+px(s.borderBottomWidth);
function outerHeight(version){
  const s=getComputedStyle(version);
  return px(s.height)+(s.boxSizing==='border-box'?0:edges(s))+px(s.marginTop)+px(s.marginBottom);
}
function room(box,vertical){
  const style=getComputedStyle(box);
  if(vertical)return px(style.height)-(style.boxSizing==='border-box'?edges(style):0);
  return px(style.width)-(style.boxSizing==='border-box'?
    px(style.paddingLeft)+px(style.paddingRight)+px(style.borderLeftWidth)+px(style.borderRightWidth):0);
}
// A vertical choice also depends on width, since it determines where text wraps.
const vertical=box=>box.getAttribute(name)==='vertical';
function around(box){
  if(!box.getClientRects().length)return '';
  const {fontFamily,fontSize,fontWeight,fontStyle,fontStretch,letterSpacing,wordSpacing}=getComputedStyle(box);
  return [room(box,false),vertical(box)&&room(box,true),innerWidth,innerHeight,fontFamily,fontSize,fontWeight,fontStyle,fontStretch,letterSpacing,wordSpacing].join();
}
const moved=box=>box.isConnected&&around(box)!==known.get(box).around;
const depth=box=>{let n=0;while(box=box.parentElement)n++;return n;};
function add(box){
  // Another module on the page has a script and boxes of its own.
  const id=Math.random();
  const rule=sheet.cssRules[sheet.insertRule(`[${settled}="${id}"]{}`,sheet.cssRules.length)];
  known.set(box,{id,rule,around:''});
}
function drop(box){
  sheet.deleteRule([...sheet.cssRules].indexOf(known.get(box).rule));
  known.delete(box);
}
function choose(box,at){
  box.versions.forEach((version,i)=>version.toggleAttribute(shown,i===at));
  box.at=at;
}
// Lays the boxes out no more often than they are nested, however many there are.
function fit(boxes){
  const levels=[];
  for(const box of boxes)(levels[depth(box)]??=[]).push({box,vertical:vertical(box)});
  // A box in a version that is not on screen gets its boxes when the box around it measures. One
  // that is hidden for another reason has none.
  const order=levels.filter(Boolean).map(level=>{
    level=level.filter(({box})=>box.getClientRects().length);
    for(const {box} of level){
      box.setAttribute(settled,known.get(box).id);
      box.setAttribute(measuring,'');
    }
    return level;
  }).reverse();
  // The width of a box inside a version counts for that version.
  for(const level of order){
    for(const item of level){
      item.versions=[...item.box.children].filter(version=>!version.matches(apart)&&getComputedStyle(version).display!=='none');
      item.widths=getComputedStyle(item.box).gridTemplateColumns.split(' ').map(px);
    }
    for(const {box,widths} of level)known.get(box).rule.style.setProperty(intrinsic,(widths[0]??0)+'px','important');
  }
  // In block flow a percentage height follows the panel only when its height is definite.
  // A nested choice can change a version's height, so read the inner boxes first.
  for(const level of order.reverse()){
    for(const item of level)if(item.vertical)item.box.setAttribute(measuring,'h');
    show(level.filter(item=>!item.vertical));
  }
  for(const level of order.reverse()){
    const rows=level.filter(item=>item.vertical);
    for(const item of rows)item.heights=item.versions.map(outerHeight);
    show(rows);
  }
}
function show(level){
  for(const item of level)choose(item,0);
  for(const {box} of level)box.removeAttribute(measuring);
  // A choice can add or remove a scrollbar. A box then only goes on to a later version, so that
  // it cannot alternate between two. One that has not come to rest after eight layouts shows its
  // last version, as in the shared engine.
  for(let more=true,left=8;more;left--){
    const next=level.map(({box,widths,heights,vertical,versions,at})=>{
      const limit=room(box,vertical)+.02,first=(heights??widths).findIndex(natural=>natural<=limit);
      return Math.max(at,Math.min(first<0?1e9:first,versions.length-1));
    });
    more=false;
    level.forEach((item,i)=>{
      if(next[i]>item.at){
        choose(item,left>1?next[i]:item.versions.length-1);
        more=true;
      }
    });
  }
}
function refit(boxes,observing=now=>now()){
  // A resized child can change which version fits a vertical ancestor. Every box that
  // ancestor might reveal has to choose in the same frame.
  const changed=new Set(boxes);
  for(const box of boxes)for(let p=box.parentElement;p;p=p.parentElement)
    if(known.has(p)&&vertical(p))changed.add(p);
  boxes=[...known.keys()].filter(box=>{
    if(!box.isConnected||!box.hasAttribute(name))return false;
    for(let p=box;p;p=p.parentElement)if(changed.has(p))return true;
    return false;
  });
  if(!boxes.length)return;
  const sheets=root.getRootNode().adoptedStyleSheets;
  if(!sheets.includes(sheet))sheets.push(sheet);
  // The browser reports an error for a size that changes while it delivers sizes, so those are observed
  // again in the next frame.
  sizes.disconnect();
  fit(boxes);
  for(const box of boxes)known.get(box).around=around(box);
  settle();
  observing(observe);
}
function observe(){
  // A row of a windowed list can be given to an item without a box.
  for(const box of known.keys())if(box.isConnected&&box.hasAttribute(name))sizes.observe(box);
  else drop(box);
  if(known.size)sizes.observe(document.documentElement);
}
function find(){
  const added=[...root.querySelectorAll(`[${name}]`)].filter(box=>!known.has(box));
  for(const box of added)add(box);
  refit(added);
}
function change(rows){
  const boxes=new Set();
  for(const {type,target} of rows)for(const box of known.keys()){
    if(box.contains(target)||type==='attributes'&&target.contains(box)&&moved(box))boxes.add(box);
  }
  refit([...boxes]);
  if(rows.some(row=>row.type==='childList'||row.attributeName===name))find();
}
const all=()=>refit([...known.keys()]);
// WebKit can resolve ready without sending loadingdone.
const loading=()=>document.fonts.ready.then(all);
document.fonts.addEventListener('loading',loading);
if(document.fonts.status==='loading')loading();
// The natural size of an image is known when it has loaded.
const loaded=({target})=>refit([...known.keys()].filter(box=>box.contains(target)));
root.addEventListener('load',loaded,true);
/*added*/
find();
}
