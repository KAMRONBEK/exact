// The pointer, keyboard, clipboard, file and drag steps of `exact test web`, sent as the browser's own input.

const bits={Alt:1,Control:2,Meta:4,Shift:8};
const codes={Backspace:8,Tab:9,Enter:13,Shift:16,Control:17,Alt:18,Escape:27,PageUp:33,PageDown:34,End:35,Home:36,
  ArrowLeft:37,ArrowUp:38,ArrowRight:39,ArrowDown:40,Insert:45,Delete:46,Meta:91,ContextMenu:93};
const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
// The physical key of a US keyboard for a DOM key name, or `undefined`.
function physical(key){
  const fn=/^F([1-9]|1[0-2])$/.exec(key),named=codes[key]??(fn?111+Number(fn[1]):undefined);
  if(named)return {key,code:key in bits?key+'Left':key,windowsVirtualKeyCode:named,text:key==='Enter'?'\r':undefined};
  if([...key].length!==1)return;
  const upper=key.toUpperCase(),plain=/^[A-Z0-9 ]$/.test(upper);
  return {key,text:key,windowsVirtualKeyCode:plain?upper.charCodeAt(0):0,
    code:key===' '?'Space':/^[A-Z]$/.test(upper)?'Key'+upper:/^\d$/.test(key)?'Digit'+key:''};
}

// These functions run in the page. `exactGesture` ends the watch and says what the input did.
function watch(type,received,settled=()=>false){
  const listening=new AbortController(),{refusals}=__exactTest,before=refusals.length;
  let arrived=false;
  addEventListener(type,event=>{if(event.isTrusted&&received(event.target))arrived=true;},{capture:true,signal:listening.signal});
  self.exactGesture=()=>{
    listening.abort();
    return {received:arrived||settled(),refusal:refusals[before]};
  };
}
// Scrolls until the node is in view, as a person can: a box with `overflow: hidden` keeps its place.
// Returns whether the node moved, and the reason if such a box still hides its middle, or all of it
// for `nearest`.
function show(node,align){
  const page=document.documentElement,kept=[],before=node.getBoundingClientRect(),keeps=value=>/hidden|clip/.test(value);
  for(let n=node.parentElement;n;n=n.parentElement){
    // The page scrolls by the `overflow` of its `body` unless it has its own.
    const {overflowX,overflowY}=getComputedStyle(n===page&&getComputedStyle(n).overflow==='visible'?document.body:n);
    kept.push([n,keeps(overflowX)?n.scrollLeft:undefined,keeps(overflowY)?n.scrollTop:undefined]);
  }
  node.scrollIntoView({block:align,inline:align,behavior:'instant'});
  for(const [n,left,top] of kept)n.scrollTo({left,top,behavior:'instant'});
  const at=node.getBoundingClientRect(),[across,down]=align==='center'?[at.width/2,at.height/2]:[0,0];
  const [box]=kept.find(([n,left,top])=>{
    const r=n===page?new DOMRect(0,0,innerWidth,innerHeight):n.getBoundingClientRect();
    return left!==undefined&&(at.right-across<r.left||at.left+across>r.right)||
      top!==undefined&&(at.bottom-down<r.top||at.top+down>r.bottom);
  })??[];
  const name=box===page?'the page':box?.dataset.testid?JSON.stringify(box.dataset.testid):box&&'<'+box.localName+'>';
  return {moved:at.x!==before.x||at.y!==before.y,
    hidden:box&&name+' hides it, and a person cannot scroll there because of `overflow: hidden`'};
}
// Scrolls towards a control that a press at its middle would miss.
function approach(host,watch,target){
  const node=host.node(target);
  if(!node?.checkVisibility({checkOpacity:true,checkVisibilityCSS:true})||node.matches(':disabled')||
    node.closest('[inert],[aria-disabled="true"]'))return {};
  const {x,y,width,height}=node.getBoundingClientRect();
  return node.contains(document.elementFromPoint(x+width/2,y+height/2))?{}:show(node,'center');
}
// Finds the point that the input goes to and watches for `type` there.
function begin(host,watch,{form,target,at,keyboard},type){
  const node=host.node(target);
  if(!node)return {reason:'use a mounted test id',missing:true};
  if(!node.checkVisibility({checkOpacity:true,checkVisibilityCSS:true}))return {reason:'reveal the element first'};
  if(node.closest('[inert]'))return {disabled:'the element is inert'};
  if(!['hover','wheel','dragenter','drop'].includes(form)&&(node.matches(':disabled')||node.closest('[aria-disabled="true"]')))
    return {disabled:'the control is disabled'};
  if(['type','paste'].includes(form)&&node.readOnly)return {disabled:'the field is read-only'};
  if(keyboard){
    const field=document.activeElement;
    const types=field.isContentEditable||field.matches('textarea,input:not([type=checkbox],[type=radio],[type=range],[type=color],[type=file],[type=button],[type=submit],[type=reset],[type=image])');
    if(!types||field.readOnly)return {reason:'`into keyboard` needs the focus in a text field. Press the field first'};
  }
  const box=node.getBoundingClientRect();
  const x=box.x+(at?at[0]:box.width/2),y=box.y+(at?at[1]:box.height/2),hit=document.elementFromPoint(x,y);
  if(!hit)return {reason:'the point is outside the viewport. Bring it into view with `scroll`'};
  if(!node.contains(hit)){
    let named=hit;
    while(named&&!named.dataset?.testid)named=named.parentElement;
    const name=named&&!named.contains(node)?JSON.stringify(named.dataset.testid):'<'+hit.localName+(hit.id&&'#'+hit.id)+'>';
    return {reason:getComputedStyle(node).pointerEvents==='none'?'the element has `pointer-events: none`, so '+name+' takes the pointer':
      name+' is in front and takes the pointer'};
  }
  // A pointer that was already there sends no event.
  watch(type,at=>node.contains(at),()=>form==='hover'&&node.matches(':hover'));
  // A `focus` handler can replace the control with one that has the same test ID.
  exactGesture.node=node;
  return {x,y};
}
// Where a drag ends. Its own element often covers the place, so the place need only be in view.
function place(host,watch,{to,at,keyboard}){
  const node=host.node(to);
  if(!node)return {reason:'the drag ends on '+JSON.stringify(to)+', which is not mounted'};
  const box=node.getBoundingClientRect();
  const x=box.x+(at?at[0]:box.width/2),y=box.y+(at?at[1]:box.height/2);
  if(x<0||y<0||x>=innerWidth||y>=innerHeight&&!keyboard)return {reason:'the drag ends outside the viewport'};
  return {x,y};
}
// The line and the distances from its middle on which two fingers pinch, as far apart as the visible
// part of the element lets them be.
function spread(host,watch,{target,scale},{x,y}){
  const node=host.node(target),box=node.getBoundingClientRect();
  const across=Math.min(x-Math.max(box.left,0),Math.min(box.right,innerWidth)-x)-1;
  const down=Math.min(y-Math.max(box.top,0),Math.min(box.bottom,innerHeight)-y)-1;
  const along=across>=down?[1,0]:[0,1],far=Math.max(across,down);
  const [from,to]=scale>1?[far/scale,far]:[far,far*scale];
  if(Math.min(from,to)<2)return {reason:'the element has no room for this pinch'};
  if(![-from,from].every(by=>node.contains(document.elementFromPoint(x+along[0]*by,y+along[1]*by))))
    return {reason:'another element takes one of the two fingers'};
  return {along,from,to};
}
// Keys go to the element with the focus. Without one, the page's `main` hears them.
// A step that asks for a menu focuses the element itself, as Tab would.
function focused(host,watch,{form,target,phase}){
  const node=host.node(target),menu=form==='contextmenu';
  if(!node)return {reason:'use a mounted test id',missing:true};
  if(menu&&getComputedStyle(node).visibility!=='visible')return {reason:'reveal the element first'};
  if(menu&&(node.matches(':disabled')||node.closest('[aria-disabled="true"]')))return {reason:'the control is disabled'};
  if(menu&&!node.contains(document.activeElement))node.focus({focusVisible:true});
  const at=document.activeElement;
  if(menu&&!node.contains(at))return {reason:'the element cannot have the focus. Name a control, or give it `tabindex=0`'};
  if(phase!=='up'&&!node.contains(at)&&!(at===document.body&&node.localName==='main'))
    return {reason:'the element does not have the focus. Press it first'};
  watch(menu?form:phase==='up'?'keyup':'keydown',()=>true);
  return {};
}
function select(host,watch,target){
  const node=host.node(target);
  if(!node.select)return getSelection().selectAllChildren(node);
  node.focus();
  node.select();
}
// Why the control takes no edit once its `focus` handler has run.
function barred(host,watch,{target}){
  const {node}=exactGesture;
  if(document.activeElement!==node||host.node(target)!==node)return 'the target did not receive focus';
  if(node.readOnly)return 'the field is read-only';
}
// The browser draws the list of a `select` and the picker of a date outside the page, so the choice
// is made in the page.
function focusChoice(){
  const {node}=exactGesture;
  if(node.localName!=='select'&&!/^(date|time|datetime-local|range)$/.test(node.type))return false;
  node.focus();
  return true;
}
function choose(host,watch,{text}){
  const {node}=exactGesture;
  const send=()=>['input','change'].forEach(type=>node.dispatchEvent(new Event(type,{bubbles:true})));
  if(node.localName!=='select'){
    const before=node.value;
    node.value=text;
    if(node.value!==text||node.validity.rangeUnderflow||node.validity.rangeOverflow){
      node.value=before;
      return 'a `'+node.type+'` input takes a value that it offers, written as `expect text` reads it';
    }
    if(before!==text)send();
    return;
  }
  const at=[...node.options].findIndex(option=>option.value===text&&!option.matches(':disabled'));
  if(at<0)return 'a `select` takes the value of an enabled `option`';
  if(node.selectedIndex!==at){
    node.selectedIndex=at;
    send();
  }
}
// `true` once the row is mounted and in view.
function reveal(host,watch,{target,key}){
  const node=host.node(target);
  if(!node)return 'use a mounted test id';
  if(!node.checkVisibility({checkOpacity:true,checkVisibilityCSS:true}))return 'reveal the element first';
  if(key!==undefined)return host.revealRow(node,key);
  return show(node,'nearest').hidden??true;
}

/** The input of one page: a function that runs one step, `reach`, which scrolls to a control, and
 * `withdraw`, which ends a drag from outside. */
export function gestures({cdp,call,evaluate,surface,observe,traverse,inputBox,requireFocus,typeText,InputRefusal}){
  let modifiers=0;
  // The pointer that is down: its point, whether it is a mouse, and the data of a drag that the
  // browser took over, as it does for a link or a picture.
  let held;
  // The offer that another app's drag holds over the page.
  let offered;
  const page=(run,...args)=>evaluate(`(()=>{${show};return (${run})(${[surface,watch,...args.map(arg=>JSON.stringify(arg))].join()})})()`);
  // Rows can mount and take their real size as they come near, so the control can move again.
  async function reach(verb,target){
    for(let n=0;n<20;n++){
      const {moved,hidden}=await page(approach,target);
      if(!moved&&hidden)throw new InputRefusal(verb,target,hidden);
      if(!moved)return;
      await observe('gesture');
    }
  }
  const mouse=(type,point,more)=>call('Input.dispatchMouseEvent',{type,...point,modifiers,...more});
  const keyboard=(type,more)=>call('Input.dispatchKeyEvent',{type,modifiers,...more});
  async function send(key,down){
    const {text,...event}=physical(key);
    modifiers=down?modifiers|bits[key]:modifiers&~bits[key];
    // A shortcut types nothing.
    const typed=text&&!(modifiers&~bits.Shift);
    await keyboard(down?typed?'keyDown':'rawKeyDown':'keyUp',{...event,...down&&typed&&{text}});
  }
  // An editing command runs the same way on every platform.
  async function edit(key,command){
    const {text,...event}=physical(key),held=process.platform==='darwin'?bits.Meta:bits.Control;
    await keyboard('rawKeyDown',{...event,modifiers:held,commands:[command]});
    await keyboard('keyUp',event);
  }
  async function enter(target,command){
    await requireFocus('type',target);
    await edit(command==='selectAll'?'a':'End',command);
  }
  async function click(point,button='left',clickCount=1){
    for(const type of ['mousePressed','mouseReleased'])await mouse(type,point,{button,clickCount});
  }
  const drag=(type,point,data)=>call('Input.dispatchDragEvent',{type,x:point.x,y:point.y,data,modifiers});
  const touch=(type,point)=>call('Input.dispatchTouchEvent',{type,modifiers,touchPoints:point?[{x:point.x,y:point.y}]:[]});
  const intercept=({method,params})=>{if(held&&method==='Input.dragIntercepted')held.data=params.data;};
  async function down(point,mouses){
    held={...point,mouse:mouses};
    if(!mouses)return touch('touchStart',point);
    cdp.listeners.push(intercept);
    await call('Input.setInterceptDrags',{enabled:true});
    await mouse('mousePressed',point,{button:'left',buttons:1,clickCount:1});
  }
  // A person's pointer passes the points between. The page's clock, now at `time`, moves with it until
  // the test has a reply to give.
  async function move(to,ms,time,fail){
    const from={x:held.x,y:held.y},start=performance.now(),count=Math.max(4,Math.ceil(ms/16));
    let clock={done:true,fired:0};
    for(let n=1;n<=count;n++){
      const point={x:from.x+(to.x-from.x)*n/count,y:from.y+(to.y-from.y)*n/count};
      await sleep(start+ms*n/count-performance.now());
      if(clock.done){
        clock=await evaluate(`exactCase.advance({until:${time+ms*n/count},fired:${clock.fired}})`);
        if(clock.refused)fail('the app refused a timer: '+clock.refused);
      }
      if(held.data)await drag('dragOver',point,held.data);
      else if(held.mouse){
        await mouse('mouseMoved',point,{button:'left',buttons:1});
        if(held.data)await drag('dragEnter',point,held.data);
      }else await touch('touchMove',point);
      Object.assign(held,point);
    }
    return clock;
  }
  async function up(){
    const {mouse:mouses,data,x,y}=held;
    held=undefined;
    if(!mouses)return touch('touchEnd');
    if(data)await drag('drop',{x,y},data);
    else await mouse('mouseReleased',{x,y},{button:'left',clickCount:1});
    cdp.listeners.splice(cdp.listeners.indexOf(intercept),1);
    await call('Input.setInterceptDrags',{enabled:false});
  }
  // Hold the offer over the point. The same offer moves there. Another one is a new drag.
  async function over(point,offer){
    const key=JSON.stringify(offer);
    if(offered!==key){
      await withdraw();
      await drag('dragEnter',point,offer);
    }
    offered=key;
    await drag('dragOver',point,offer);
  }
  async function withdraw(){
    if(!offered)return;
    const outside={x:-1,y:-1},offer=JSON.parse(offered);
    offered=undefined;
    await drag('dragOver',outside,offer);
    await drag('dragCancel',outside,offer);
  }
  // The event that shows the input arrived, and how to send it.
  const forms={
    press:['click',async(point,{held=[]})=>{
      for(const key of held)await send(key,true);
      await click(point);
      for(const key of held)await send(key,false);
    }],
    hover:['pointermove',()=>{}],
    dblclick:['dblclick',async point=>{await click(point);await click(point,'left',2);}],
    contextmenu:['contextmenu',point=>click(point,'right')],
    wheel:['wheel',(point,{by:[deltaX,deltaY]})=>mouse('mouseWheel',point,{deltaX,deltaY})],
    pinch:['pointerdown',async(point,step)=>{
      const {along,from,to,reason}=await page(spread,step,point);
      if(reason)step.fail(reason);
      const fingers=by=>[-by,by].map((by,id)=>({id,x:point.x+along[0]*by,y:point.y+along[1]*by}));
      const send=(type,touchPoints)=>call('Input.dispatchTouchEvent',{type,modifiers,touchPoints});
      // The second finger lands after the first.
      await send('touchStart',fingers(from).slice(0,1));
      await send('touchStart',fingers(from));
      // A page can measure from the first move, so that one is short.
      for(const part of [.01,.2,.4,.6,.8,1])await send('touchMove',fingers(from+(to-from)*part));
      await send('touchEnd',[]);
    }],
    down:['pointerdown',(point,{mouse})=>down(point,mouse)],
    dragenter:['dragenter',(point,{offer})=>over(point,offer)],
    drop:['drop',async(point,{offer})=>{
      await over(point,offer);
      await drag('drop',point,offer);
      offered=undefined;
    }],
    // A field can cancel the browser's edit and make its own, so its `input` is no proof.
    type:['beforeinput',async(point,{target,text,append,refused})=>{
      await enter(target,append?'moveToEndOfDocument':'selectAll');
      const before=append?await evaluate(`${surface}.node(${JSON.stringify(target)}).value`):'';
      await typeText(text);
      if(refused)await evaluate(surface+'.delivery?.finish()');
      else await observe('type',{test_id:target,text:before+text});
    }],
    copy:['copy',async(point,{target})=>{await page(select,target);await edit('c','copy');}],
    cut:['cut',async(point,{target})=>{await page(select,target);await edit('x','cut');}],
    paste:['paste',async(point,{target,text})=>{
      await enter(target,'moveToEndOfDocument');
      await evaluate(surface+'.delivery?.finish()');
      const {exceptionDetails}=await call('Runtime.evaluate',{expression:`navigator.clipboard.writeText(${JSON.stringify(text)})`,awaitPromise:true,userGesture:true});
      if(exceptionDetails)throw Error('Could not fill the clipboard: '+exceptionDetails.exception?.description);
      await edit('v','paste');
    }],
    pick:['click',async(point,{files,fail})=>{
      let opened;
      const chooser=new Promise(resolve=>{opened=({method,params})=>{if(method==='Page.fileChooserOpened')resolve(params);};});
      cdp.listeners.push(opened);
      await call('Page.setInterceptFileChooserDialog',{enabled:true,cancel:!files.length});
      try{
        await click(point);
        const {mode,backendNodeId}=await Promise.race([chooser,sleep(2000)])??fail('the press opened no file picker');
        if(files.length>1&&mode!=='selectMultiple')fail('picking several files needs `multiple=true`');
        if(files.length)await call('DOM.setFileInputFiles',{files,backendNodeId});
      }finally{
        cdp.listeners.splice(cdp.listeners.indexOf(opened),1);
        await call('Page.setInterceptFileChooserDialog',{enabled:false});
      }
    }],
  };
  const run=async step=>{
    const {form,target,refused}=step,fail=(reason,missing=false)=>{throw new InputRefusal(form,target,reason,missing);};
    if(form==='wait')return sleep(step.ms);
    if(form==='move'){
      const to=step.to===undefined?{x:held.x+step.by[0],y:held.y+step.by[1]}:await page(place,step);
      if(to.reason)fail(to.reason);
      const clock=await move(to,step.ms,step.from,fail);
      await observe('gesture');
      return clock;
    }
    if(form==='up'){
      await evaluate(`(${watch})('pointerup',()=>true)`);
      await up();
      await observe('gesture');
      const {refusal}=await evaluate('exactGesture()');
      if(refusal)fail('the app refused the input: '+refusal);
      return;
    }
    if(form!=='dragenter'&&form!=='drop')await withdraw();
    const menu=form==='contextmenu'&&step.key;
    if(form==='key'||menu){
      if(menu&&process.platform==='darwin')fail('a browser on a Mac opens no context menu from the keyboard. Use `exact test`, or Linux or Windows');
      if(menu)await reach(form,target);
      if(!physical(step.key))fail('use a DOM key name, such as "Escape", "ArrowLeft" or "j"');
      const {reason,missing}=await page(focused,step);
      if(reason&&refused&&!missing)return;
      if(reason)fail(reason,missing);
      if(step.phase!=='up')await send(step.key,true);
      if(step.phase!=='down')await send(step.key,false);
      await observe('gesture');
      const {received,refusal}=await evaluate('exactGesture()');
      if(!received)fail('the browser sent no '+(menu?'`contextmenu`':'key event'));
      if(refused&&!refusal)fail('the app accepted the input');
      if(refusal&&!refused)fail('the app refused the input: '+refusal);
      return;
    }
    if(form==='history'){
      if(!await traverse(step.by))fail('the browser history has no such entry');
      return;
    }
    if(form==='scroll'||form==='into'){
      // A row outside the rendered window mounts after the first scroll, and can move as rows are measured.
      for(let n=0;n<20;n++){
        const shown=await page(reveal,step);
        if(typeof shown==='string')fail(shown);
        await observe('gesture');
        if(shown)return;
      }
      fail('the row did not come into view');
    }
    // The other forms are about a place, so the test brings it into view.
    if(!step.at&&['press','hover','dblclick','contextmenu','type','copy','cut','paste','pick'].includes(form))await reach(form,target);
    const [type,perform]=forms[form],point=await page(begin,step,type);
    if(point.disabled&&refused){
      await withdraw();
      return;
    }
    if(!('x' in point))fail(point.disabled??point.reason,point.missing);
    if(!step.offer&&step.mouse!==false&&form!=='pinch')await mouse('mouseMoved',point);
    const choice=form==='type'&&await page(focusChoice,step);
    if(form==='type'||form==='paste'){
      if(!choice)await inputBox('type',target);
      // Read the value, limits and options from the revision presented after focus.
      await observe('gesture');
      const reason=await page(barred,step)??(choice?await page(choose,step):undefined);
      if(reason){
        await evaluate(surface+'.delivery?.finish()');
        const {refusal}=await evaluate('exactGesture()');
        if(refused)return;
        fail(refusal?'the app refused the input: '+refusal:reason);
      }
    }
    if(!choice)await perform(point,{...step,fail});
    await observe('gesture');
    const {received,refusal}=await evaluate('exactGesture()');
    if(form==='drop'&&refused){
      if(received)fail('the element took the offer');
      return;
    }
    if(!received&&!choice)fail(form==='drop'?'the element does not take this offer':'the browser sent no `'+type+'` to the element');
    if(refused&&!refusal)fail('the app accepted the input');
    if(refusal&&!refused)fail('the app refused the input: '+refusal);
  };
  return Object.assign(run,{withdraw,reach});
}
