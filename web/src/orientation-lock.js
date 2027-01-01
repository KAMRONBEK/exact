{
// A browser turns only a page in full screen, so the page asks when it enters and lets go when it leaves.
const KINDS=['portrait-primary','portrait-secondary','landscape-primary','landscape-secondary'];
const FAMILIES={portrait:3,landscape:12,any:15};
// Where each request for the current orientation began.
const began=new Map();
// The part of `root` that full screen shows.
let stage;
let asked='',conflict=false;
function shownPart(){
  const full=root.getRootNode().fullscreenElement??document.fullscreenElement;
  if(root.contains(full))return full;
  for(let node=root;full&&node;node=node.parentNode??node.host)if(node===full)return root;
}
function natural({type,angle}){
  return type.startsWith('portrait')===(angle%180===0)?'portrait-primary':'landscape-primary';
}
// The orientations that every shown request allows, one bit for each of `KINDS`.
function allowed(){
  let mask=15;
  for(const node of began.keys())if(!root.contains(node))began.delete(node);
  for(const node of root.querySelectorAll('[data-exact-orientationlock]')){
    let word=node.dataset.exactOrientationlock;
    /*split{*/// A child can override the visibility it inherits from its pane.
    const pane=node.closest('[data-route-top=false]');
    /*}else{*//*}split*/// A sheet of a route is a page, also when a `dialog` draws it.
    const shown=(stage.contains(node)||node.closest('dialog:modal'))
      &&node.checkVisibility({visibilityProperty:true})
      /*split{*/&&(!pane||getComputedStyle(pane).visibility!=='hidden')
      /*}else{*//*}split*/&&!node.closest('dialog:not([data-route-modal]),[popover],/*covered*/');
    if(word!=='current'||!shown)began.delete(node);
    if(word==='none'||!shown)continue;
    if(word==='current'&&!began.has(node))began.set(node,screen.orientation?.type);
    if(word==='current')word=began.get(node);
    if(word==='natural')word=screen.orientation&&natural(screen.orientation);
    mask&=FAMILIES[word]??(KINDS.includes(word)?1<<KINDS.indexOf(word):15);
  }
  return mask;
}
function ask(word){
  if(word===asked)return;
  asked=word;
  const {orientation}=screen;
  if(!word)orientation?.unlock?.();
  else if(!orientation?.lock)console.warn('orientationlock: this browser cannot turn the screen. Lay the page out for both orientations.');
  else orientation.lock(word).catch(error=>{
    // A later request or the end of full screen took the place of this one.
    if(error?.name!=='AbortError')console.warn(`orientationlock: the browser did not turn the screen to ${word}.`,error);
  });
}
function settle(){
  const mask=allowed();
  if(!mask&&!conflict)console.warn('orientationlock: no orientation satisfies every request on this page, so none applies.');
  conflict=!mask;
  ask(mask===3?'portrait':mask===12?'landscape':mask===15?'':KINDS[Math.log2(mask)]??'');
}
const changes=new MutationObserver(settle);
function turn(){
  changes.disconnect();
  removeEventListener('resize',settle);
  stage=shownPart();
  if(!stage){
    began.clear();
    conflict=false;
    return ask('');
  }
  changes.observe(root,{subtree:true,childList:true,attributeFilter:['data-exact-orientationlock','class','style','hidden','inert','open','data-route-pane','data-route-top']});
  addEventListener('resize',settle);
  settle();
}
document.addEventListener('fullscreenchange',turn);
/*added*/
turn();
}
