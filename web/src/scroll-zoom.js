{
// The browser scrolls the box. This script scales the box's child from its top left corner, so the
// browser gives the box the extent of what it shows, and answers the pinch, Control with the wheel
// and the double tap.
const zooms=new Map(),sizes=new ResizeObserver(rows=>{
  for(const row of rows){
    const box=zooms.has(row.target)?row.target:row.target.parentElement;
    if(zooms.has(box))draw(box,zooms.get(box));
  }
});
// Tells `find` of a style that the page writes. A page that never changes has no need of it.
let watch=()=>{};
const CONTROL='a[href],button,input,select,textarea,summary,video,audio,[contenteditable],[role=button],[role=link],[role=checkbox],[role=switch],[role=slider],[role=tab]';
const most=box=>Math.max(1,+box.dataset.exactMaxZoom||1);
const inside=(value,most)=>Math.min(Math.max(value,1),most);
// The child's layout frame in the box's content, and the port. A transform around the box divides out.
function measure(box,state){
  const outer=box.getBoundingClientRect(),inner=state.child.getBoundingClientRect(),around=outer.width/box.offsetWidth||1;
  const at=(edge,from,scroll,moved)=>(edge-from)/around+scroll-moved;
  const port=[box.clientWidth,box.clientHeight],size=[inner.width/around/state.z,inner.height/around/state.z];
  const start=[
    at(inner.left,outer.left,box.scrollLeft-box.clientLeft,state.moved[0]),
    at(inner.top,outer.top,box.scrollTop-box.clientTop,state.moved[1])
  ];
  return {port,size,start};
}
// Where the child starts in the box's content at zoom `z`: in the middle while it is smaller than the port.
function place(m,z,rtl){
  return [0,1].map(i=>{
    const size=m.size[i]*z,room=m.port[i]-size;
    if(room>=0)return room/2;
    // A line from right to left grows to the left.
    const back=i===0&&rtl,lead=back?m.port[i]-m.start[i]-m.size[i]:m.start[i],kept=m.size[i]>m.port[i]?lead:0;
    return back?room-kept:kept;
  });
}
function dress(box,{child,look,block,touch}){
  child.style.transformOrigin='0 0';
  child.style.transform=look;
  // An inline image has a line around it, and while it loads it takes no transform.
  if(block)child.style.display='block';
  if(touch)box.style.touchAction=touch;
}
// A resize needs the actual scroll before the browser clamps it. A wheel
// tick can also use the fraction we rounded away, until that axis moves.
function position(box,prior){
  return [box.scrollLeft,box.scrollTop].map((actual,i)=>
    actual===prior?.[i].actual?prior[i]:{actual,precise:actual});
}
function fitted(child,size){
  const w=child.naturalWidth,h=child.naturalHeight;
  if(!w||!h)return size;
  const fit=getComputedStyle(child).objectFit;
  if(fit!=='contain'&&fit!=='cover')return size;
  const scale=(fit==='contain'?Math.min:Math.max)(size[0]/w,size[1]/h);
  return [w*scale,h*scale];
}
function draw(box,state,z=state.z){
  z=inside(z,most(box));
  const m=measure(box,state);
  if(!m.port[0]||!m.port[1]||!m.size[0]||!m.size[1])return null;
  const to=place(m,z,state.rtl),moved=to.map((value,i)=>value-m.start[i]);
  const still=z===1&&moved.every(value=>Math.abs(value)<.5);
  const old=state.layout;
  state.layout={...m,to};
  const resized=old&&z>1&&state.z===z&&[0,1].some(i=>
    old.port[i]!==m.port[i]||Math.abs(old.size[i]-m.size[i])>.01);
  state.z=z;
  state.moved=still?[0,0]:moved;
  state.look=still?'':`translate(${moved[0]}px,${moved[1]}px) scale(${z})`;
  dress(box,state);
  if(resized){
    stop(state);
    const before=fitted(state.child,old.size),after=fitted(state.child,m.size);
    const [left,top]=state.offset.map(({actual},i)=>{
      const distance=actual+old.port[i]/2-old.to[i]-old.size[i]*z/2;
      return to[i]+m.size[i]*z/2+distance*after[i]/before[i]-m.port[i]/2;
    });
    box.scrollTo({left,top,behavior:'instant'});
  }
  state.offset=position(box);
  return {to,size:m.size};
}
// The point of the child, from 0 to 1 on each axis, under `at` in the port.
function under(box,state,at){
  const m=measure(box,state),from=place(m,state.z,state.rtl);
  return position(box,state.offset).map(({precise},i)=>(precise+at[i]-from[i])/(m.size[i]*state.z));
}
// Zooms to `z` with the child's `point` under `at`, as near as the extent allows.
function zoom(box,state,z,point,at){
  const shown=draw(box,state,z);
  if(!shown)return;
  const extent=[box.scrollWidth-box.clientWidth,box.scrollHeight-box.clientHeight];
  const rounded=extent.map((limit,i)=>{
    const offset=shown.to[i]+point[i]*shown.size[i]*state.z-at[i];
    const low=i===0&&state.rtl?-limit:0;
    const precise=Math.max(low,Math.min(low+limit,offset));
    return {actual:Math.round(precise),precise};
  });
  box.scrollTo({left:rounded[0].actual,top:rounded[1].actual,behavior:'instant'});
  state.offset=position(box,rounded);
}
function glide(box,state,z,at){
  const point=under(box,state,at),from=state.z,start=performance.now();
  stop(state);
  if(matchMedia('(prefers-reduced-motion:reduce)').matches)return zoom(box,state,z,point,at);
  const step=now=>{
    const t=Math.min(1,Math.max(0,now-start)/300);
    zoom(box,state,from*(z/from)**(1-(1-t)**3),point,at);
    state.frame=t<1?requestAnimationFrame(step):0;
  };
  state.frame=requestAnimationFrame(step);
}
function stop(state){
  cancelAnimationFrame(state.frame);
  state.frame=0;
}
function listen(box,state,signal){
  const active={passive:false,signal};
  box.addEventListener('scroll',()=>{
    const m=state.layout;
    if(state.z<=1||!m)return;
    const {port,size}=measure(box,state);
    if([0,1].every(i=>port[i]===m.port[i]&&Math.abs(size[i]-m.size[i])<=1))state.offset=position(box,state.offset);
  },{signal});
  const spot=e=>{
    const outer=box.getBoundingClientRect(),around=outer.width/box.offsetWidth||1;
    return [(e.clientX-outer.left)/around-box.clientLeft,(e.clientY-outer.top)/around-box.clientTop];
  };
  box.addEventListener('wheel',e=>{
    if(!e.ctrlKey)return;
    e.preventDefault();
    stop(state);
    const turn=e.deltaY*(e.deltaMode===1?16:1),at=spot(e);
    zoom(box,state,state.z*Math.exp(-Math.min(25,Math.max(-25,turn))/100),under(box,state,at),at);
  },active);
  let pinch=null,fingers=0;
  const pair=({touches:[a,b]})=>({
    apart:Math.max(1,Math.hypot(a.clientX-b.clientX,a.clientY-b.clientY)),
    at:spot({clientX:(a.clientX+b.clientX)/2,clientY:(a.clientY+b.clientY)/2})
  });
  const count=e=>{
    fingers=e.touches.length;
    if(fingers!==2)pinch=null;
    if(fingers>1)last=null;
  };
  for(const name of ['touchstart','touchend','touchcancel'])box.addEventListener(name,count,{passive:true,signal});
  box.addEventListener('touchmove',e=>{
    if(e.touches.length!==2||!pinch&&!e.cancelable)return;
    e.preventDefault();
    const now=pair(e);
    if(!pinch){
      stop(state);
      pinch={apart:now.apart,z:state.z,point:under(box,state,now.at)};
    }
    zoom(box,state,pinch.z*now.apart/pinch.apart,pinch.point,now.at);
  },active);
  // Safari reports the pinch of a trackpad, and that of two fingers a second time.
  let from=1;
  box.addEventListener('gesturestart',e=>{
    e.preventDefault();
    stop(state);
    from=state.z;
  },active);
  box.addEventListener('gesturechange',e=>{
    e.preventDefault();
    if(fingers)return;
    const at=spot(e);
    zoom(box,state,from*e.scale,under(box,state,at),at);
  },active);
  let last=null,down=null;
  box.addEventListener('pointerdown',e=>{
    stop(state);
    down=e.isPrimary?e:null;
  },{signal});
  box.addEventListener('pointerup',e=>{
    const near=other=>other&&Math.hypot(e.clientX-other.clientX,e.clientY-other.clientY)<30;
    const tap=state.taps&&e.pointerType==='touch'&&near(down)&&!e.target.closest(CONTROL);
    const second=tap&&near(last)&&e.timeStamp-last.timeStamp<300;
    last=tap&&!second?e:null;
    if(second)glide(box,state,state.z>1?1:Math.min(2,most(box)),spot(e));
  },{signal});
}
// Follows the page: new boxes and children, sources and maxima.
function find(records){
  for(const {type,target,attributeName} of records??[]){
    if(type!=='attributes')continue;
    const box=zooms.has(target)?target:target.parentElement,state=zooms.get(box);
    if(!state?.child)continue;
    // The page writes a whole style, without what this script needs.
    const kept=state.child.style.transformOrigin&&(!state.touch||box.style.touchAction===state.touch);
    if(!kept)dress(box,state);
    else if(attributeName==='style')continue;
    if(attributeName!=='style')stop(state);
    draw(box,state,attributeName==='src'?1:state.z);
  }
  for(const [box,state] of zooms)if(!root.contains(box)){
    state.end.abort();
    sizes.unobserve(box);
    zooms.delete(box);
  }
  for(const box of root.querySelectorAll('[data-exact-max-zoom]')){
    const child=[...box.children].find(node=>node.tagName!=='SCRIPT');
    let state=zooms.get(box);
    if(!state){
      const {touchAction,direction}=getComputedStyle(box);
      state={z:1,moved:[0,0],frame:0,rtl:direction==='rtl',taps:touchAction==='auto',end:new AbortController()};
      zooms.set(box,state);
      sizes.observe(box);
      if(/auto|manipulation|pinch-zoom/.test(touchAction)){
        // The browser keeps the pans and leaves the pinch to the script.
        state.touch=/pan/.test(touchAction)?touchAction.replace('pinch-zoom','').trim():touchAction==='pinch-zoom'?'none':'pan-x pan-y';
        listen(box,state,state.end.signal);
      }
    }
    if(state.child===child)continue;
    if(state.child)sizes.unobserve(state.child);
    stop(state);
    Object.assign(state,{child,z:1,layout:null,offset:null,moved:[0,0],look:''});
    if(!child)continue;
    state.block=getComputedStyle(child).display==='inline';
    dress(box,state);
    watch(box);
    watch(child);
    sizes.observe(child);
    draw(box,state);
  }
}
/*added*/
find();
}
