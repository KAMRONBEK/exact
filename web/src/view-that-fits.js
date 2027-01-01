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
function group(box){
  if(box.getAttribute(name)!=='horizontal-group')return null;
  const control=box.parentElement,parent=control?.parentElement;
  // The page or module root is outside the authored tree.
  return !parent||control===root||parent===root||control.matches(apart)?null:parent;
}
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
  known.set(box,{id,rule,around:'',group:null});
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
  const groups=new Map();
  for(const item of level){
    choose(item,0);
    const parent=known.get(item.box).group;
    if(!parent)continue;
    if(!groups.has(parent))groups.set(parent,[]);
    groups.get(parent).push(item);
  }
  for(const {box} of level)box.removeAttribute(measuring);
  // A choice can add or remove a scrollbar. A box then only goes on to a later version, so that
  // it cannot alternate between two. One that has not come to rest after eight layouts shows its
  // last version, as in the shared engine.
  for(let more=true,left=8;more;left--){
    for(const item of level)item.limit=room(item.box,item.vertical)+.02;
    for(const members of groups.values()){
      let at=members.reduce((held,item)=>Math.max(held,item.at),0);
      while(members.some(({versions,widths,limit})=>at<versions.length-1&&widths[at]>limit))at++;
      for(const item of members)item.shared=at;
    }
    const next=level.map(({widths,heights,versions,at,limit,shared})=>{
      const first=shared??(heights??widths).findIndex(natural=>natural<=limit);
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
  const changed=new Set(boxes),groups=new Set();
  for(const box of boxes)for(let p=box;p;p=p.parentElement){
    const state=known.get(p);
    if(!state)continue;
    if(vertical(p))changed.add(p);
    if(state.group)groups.add(state.group);
  }
  boxes=[...known.keys()].filter(box=>{
    if(!box.isConnected||!box.hasAttribute(name))return false;
    for(let p=box;p;p=p.parentElement)
      if(changed.has(p)||groups.size&&groups.has(known.get(p)?.group))return true;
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
function find(boxes=new Set()){
  for(const box of root.querySelectorAll(`[${name}]`))if(!known.has(box)){
    add(box);
    boxes.add(box);
  }
  // A removed or recycled control leaves its old peers with a different choice.
  const left=new Set();
  for(const [box,state] of known){
    const parent=box.isConnected?group(box):null;
    if(state.group===parent)continue;
    if(state.group)left.add(state.group);
    state.group=parent;
    boxes.add(box);
  }
  if(left.size)for(const [box,state] of known)if(left.has(state.group))boxes.add(box);
  refit([...boxes]);
}
function change(rows){
  const boxes=new Set();
  for(const {type,target} of rows)for(const box of known.keys()){
    if(box.contains(target)||type==='attributes'&&target.contains(box)&&moved(box))boxes.add(box);
  }
  if(rows.some(row=>row.type==='childList'||row.attributeName===name))find(boxes);
  else refit([...boxes]);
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
