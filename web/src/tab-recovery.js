const doc=root.getRootNode();
const groups=Object.keys(rules).map(r=>'[role='+r+']').join(',');
const group=n=>/*dialogs{*/[n?.closest?.(groups+',dialog:modal')].find(p=>p?.matches(groups))/*}else{*/n?.closest?.(groups)/*}dialogs*/;
const mount=root.nodeType===1?root:null;
/*menus{*/const automatic=p=>p?.role==='menu'&&p.popover==='auto';
const opens=n=>n?.commandForElement?/^(show|toggle)-popover$/i.test(n.command)&&n.commandForElement:
    n?.popoverTargetAction!=='hide'&&n?.popoverTargetElement;
let pending,opened,last,left;
root.addEventListener('beforetoggle',({target:p,newState})=>{
    if(newState==='open'&&automatic(p)){
        const before=[pending,last,left];
        pending=p;
        last=null;
        left=doc.activeElement;
        p.addEventListener('beforetoggle',e=>{
            if(e.defaultPrevented&&p===pending)[pending,last,left]=before;
        },{once:true});
    }
},true);/*}else{*//*}menus*/
/*widgets{*/
const supplied=p=>p.hasAttribute('data-exact-arrows')/*popups{*/&&!(choice(p)&&p.id&&
    doc.querySelector(`[aria-controls~="${CSS.escape(p.id)}"],[data-exact-ref-aria-controls~="${CSS.escape(p.id)}"]`))/*}else{*//*}popups*/;
const widgets='button,a[href],summary,input[type=checkbox],[data-exact-press]:not([aria-hidden=true])';
const inside=(n,p)=>[...n.querySelectorAll(widgets)].filter(w=>w.closest('[popover],dialog,'+groups)===p);
/*}else{*//*}widgets*/
/*grid{*//*grid-keys*//*}else{*//*}grid*/
/*choices{*/
const choice=p=>p?.role==='listbox'||p?.role==='tree';
let prefix='',typedAt=0,typedOn;
function navigate(e,p,n,i){
    if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing||e.keyCode===229)return;
    if(e.key==='Enter'||e.key===' ')typedOn=null;
    if(e.defaultPrevented||/*local{*/e.cancelBubble||/*}else{*//*}local*/e.exactTabs||n!==doc.activeElement||n.isContentEditable)return;
    const letter=i<0&&e.key!==' '&&[...e.key].length===1;
    if(!letter&&(i<0||i>5||e.shiftKey))return;
    const items=p._options||members(p),at=items.indexOf(n);
    if(at<0||!eligible(n))return;
    /*claim{*/e.exactTabs=1;/*}else{*//*}claim*/
    const focus=item=>{
        if(!item||!eligible(item))return;
        if(p._options&&!item.hasAttribute('tabindex'))item.tabIndex=-1;
        e.preventDefault();
        item.focus();
        item.scrollIntoView({block:'nearest'});
        return true;
    };
    let step=1,start=at+1;
    if(letter){
        const key=e.key.toLocaleLowerCase();
        const more=typedOn===n&&e.timeStamp-typedAt<700&&prefix!==key;
        prefix=more?prefix+key:key;
        typedAt=e.timeStamp;
        typedOn=n;
        if(more)start=at;
    }else{
        typedOn=null;
        if(i>3){
            step=i===4?1:-1;
            start=i===4?0:items.length-1;
        }else /*tree{*/if(p.role==='tree'&&i%2){
            const open=(i===3)!==(getComputedStyle(p).direction==='rtl');
            const expanded=n.getAttribute('aria-expanded');
            if(expanded===String(!open)){
                e.preventDefault();
                if(!e.repeat)n.click();
                return;
            }
            const parent=k=>{
                const group=items[k].parentElement.closest('[role=group],[role=treeitem]');
                if(group?.role==='treeitem')return group;
                if(!group||!p.contains(group))return;
                do k--;while(k>=0&&!(items[k].compareDocumentPosition(group)&4));
                const up=items[k];
                return up&&(up.ariaExpanded==='true'||up===group.previousElementSibling)?up:
                    group.parentElement.closest('[role=treeitem]');
            };
            if(open&&expanded==='true')focus(items.find((item,k)=>k>at&&parent(k)===n&&eligible(item)));
            const up=parent(at);
            if(!open&&items.includes(up))focus(up);
            return;
        }else /*}else{*//*}tree*/{
            if((p.ariaOrientation==='horizontal')!==!!(i%2))return;
            if((i<2)!==!!(i%2&&getComputedStyle(p).direction==='rtl'))step=-1;
            start=at+step;
        }
    }
    for(let j=0;j<items.length;j++){
        const index=letter?(start+j)%items.length:start+j*step;
        if(index<0||index>=items.length)return;
        const item=p._options?items.item(index,letter&&prefix):items[index];
        if(letter&&!p._options&&!(item.ariaLabel||item.textContent).trim().toLocaleLowerCase().startsWith(prefix))continue;
        if(focus(item)){
            if(letter)typedOn=item;
            return;
        }
    }
}
/*}else{*//*}choices*/
function members(p){
    /*choices{*/if(choice(p))return [...p.querySelectorAll(rules[p.role].selector)].filter(n=>group(n)===p);/*}else{*//*}choices*/
    /*widgets{*/if(supplied(p))return inside(p,p);/*}else{*//*}widgets*/
    const {selector,direct}=rules[p.role];
    return [...p.querySelectorAll('button,a[href]')].filter(n=>
        (direct?n.parentNode:group(n))===p&&n.matches(selector));
}
const eligible=n=>!n.closest(':disabled:not(fieldset),[inert],[aria-disabled=true],dialog:not([open])')&&
    n.checkVisibility({visibilityProperty:1})&&[...n.getClientRects()].some(r=>r.width*r.height);
/*replace{*/
const controls=n=>(n.dataset.exactRefAriaControls??n.getAttribute('aria-controls'))?.match(/[^\t\n\f\r ]+/g);
function tabFor(all,id){
    let tab;
    for(const n of all){
        const ids=controls(n);
        if(!ids?.includes(id))continue;
        if(tab||ids.length>1)return;
        tab=n;
    }
    return tab;
}
function uniquePanel(all,stop){
    const id=controls(stop)?.[0];
    if(id&&tabFor(all,id))return id;
}
/*}else{*//*}replace*/
const state=new WeakMap();
let focused=doc.activeElement;
/*returns{*/
const openers=new WeakMap();
root.addEventListener('beforetoggle',({target:d,newState})=>{
    if(!d.matches('dialog'))return;
    if(newState==='closed'){
        const opener=openers.get(d);
        if(opener)opener.modal=d.matches(':modal');
        return;
    }
    const n=doc.activeElement,p=group(n);
    if(p&&/*choices{*/!choice(p)&&/*}else{*//*}choices*/supplied(p)&&state.get(p)?.stop===n)openers.set(d,{p,n});
    else openers.delete(d);
},true);
/*}else{*//*}returns*/
function update(p){
    /*popups{*/if(choice(p)&&state.has(p)&&!supplied(p)){
        for(const n of [p,...state.get(p).all])n.removeAttribute('tabindex');
        state.delete(p);
    }/*}else{*//*}popups*/
    if(!p?.isConnected||/*choices{*/choice(p)&&!supplied(p)||/*}else{*//*}choices*/!root.contains(p)||p.hasAttribute('data-exact-key')||/*grid{*/p.role==='grid'&&!supplied(p)||/*}else{*//*}grid*//*bound{*/p.role==='grid'||/*}else{*//*}bound*/
        p.closest('[data-exact-tabs]')!==mount)return;
    /*grid{*/const grid=p.role==='grid'&&rows(p);/*}else{*//*}grid*/
    const all=/*panels{*/p.role==='tablist'?members(p):[]/*}else{*//*grid{*/grid?grid.all:/*}else{*//*}grid*/members(p)/*}panels*/;
    const active=doc.activeElement;
    const prev=state.get(p),old=prev?.stop;
    /*panels{*/
    if(!all.some(n=>n.getAttribute('aria-controls')?.split(/\s+/)
        .some(id=>doc.getElementById(id)?.role==='tabpanel'))){
        if(prev){
            state.delete(p);
            for(const n of prev.all)n.removeAttribute('tabindex');
        }
        return;
    }
    /*}else{*//*}panels*/
    const live=n=>all.includes(n)&&eligible(n);
    const lost=old&&old===focused&&!live(old);
    const take=lost&&(active===old||/*fragment{*/document.activeElement===document.body/*}else{*/active===doc.body/*}fragment*/);
    const {entry}=rules[p.role];
    let stop=live(active)?active:null;
    /*toolbar{*/if(!stop&&p.role==='toolbar'/*widgets{*/&&(!old||!supplied(p))/*}else{*//*}widgets*/)stop=all.find(n=>n.tabIndex===0&&eligible(n));/*}else{*//*}toolbar*/
    const chosen=!stop&&entry&&all.find(n=>/*grid{*/{
        const item=p.role==='grid'?n.closest(`[${entry}]`):n;
        return p.contains(item)&&item.getAttribute(entry)==='true'&&eligible(n);
    }/*}else{*/n.getAttribute(entry)==='true'&&eligible(n)/*}grid*/);
    if(!take&&chosen)stop=chosen;
    /*replace{*/
    if(!stop&&prev?.id&&!old.isConnected){
        const replacement=tabFor(all,prev.id);
        if(live(replacement))stop=replacement;
    }
    /*}else{*//*}replace*/
    /*panels{*//*}else{*/if(!stop&&live(old))stop=old;/*}panels*/
    if(!stop&&/*panels{*/lost/*}else{*/old/*}panels*/){
        const i=prev.all.indexOf(old);
        const remaining=new Set(all),kept=n=>remaining.has(n)&&eligible(n);
        stop=/*grid{*/prev.grid&&beside(prev.grid,old,kept)||/*}else{*//*}grid*/prev.all.slice(i+1).find(kept)||
            prev.all.slice(0,i).findLast(kept);
    }
    stop??=chosen||all.find(eligible);
    /*menus{*/const opening=p===opened&&stop&&(last===p?all.findLast(eligible):all.find(eligible));/*}else{*//*}menus*/
    state.set(p,{all,stop
        /*grid{*/,grid/*}else{*//*}grid*/
        /*replace{*/,id:p.role==='tablist'&&stop&&uniquePanel(all,stop)/*}else{*//*}replace*/
    });
    for(const n of all){
        const index=n===stop?0:-1;
        if(/*widgets{*/n.getAttribute('tabindex')!=index/*}else{*/n.tabIndex!==index/*}widgets*/)n.tabIndex=index;
    }
    if(lost)focused=null;
    if(take)stop?.focus();
    /*choices{*//*rows{*/if(choice(p)){
        const index=!stop&&p._options&&eligible(p)?0:-1;
        if(p.getAttribute('tabindex')!=index)p.tabIndex=index;
    }/*}else{*/if(choice(p)&&p.getAttribute('tabindex')!=='-1')p.tabIndex=-1;/*}rows*//*}else{*//*}choices*/
    /*menus{*/if(p===opened){
        const enter=p.matches(':popover-open')&&!p.contains(active)&&
            (document.activeElement===document.body||opens(active)===p);
        if(enter&&!opening)return;
        opened=null;
        if(enter)opening.focus();
        if(p===last)last=null;
    }/*}else{*//*}menus*/
}
root.addEventListener('focusin',e=>/*menus{*/{
    if(e.target!==left)pending=opened=last=null;
    left=null;
    /*}else{*//*}menus*/
    /*grid{*/moved(group(focused=e.target),focused)||/*}else{*//*}grid*/update(group(focused=e.target))
/*menus{*/}/*}else{*//*}menus*/);
/*rows{*/root.addEventListener('focusin',({target:p})=>{
    const rows=p._options,held=state.get(p);
    if(!rows||!held||held.stop||p.tabIndex||!p.matches(':focus-visible'))return;
    for(let i=0;i<rows.length;i++){
        const item=rows.item(i);
        if(!item||!eligible(item))continue;
        item.tabIndex=-1;
        item.focus();
        item.scrollIntoView({block:'nearest'});
        return;
    }
});/*}else{*//*}rows*/
root.addEventListener('focusout',({target,relatedTarget})=>{
    if(relatedTarget)focused=null;
    /*menus{*/left=relatedTarget?null:target;/*}else{*//*}menus*/
    queueMicrotask(()=>{
        if(doc.activeElement===target)return;
        if(focused===target&&eligible(target))focused=null;
        const p=group(target);
        if(p&&rules[p.role].entry&&group(relatedTarget)!==p)update(p);
    });
});
function scan(node,add){
    if(node.matches?.(groups))add(node);
    node.querySelectorAll?.(groups).forEach(add);
}
const visibility=['role','disabled','aria-disabled','inert','open','hidden','style','class'];
new MutationObserver(records=>{
    const dirty=new Set(),add=p=>dirty.add(p);
    /*returns{*/let restore;/*}else{*//*}returns*/
    /*panels{*/
    const panel='[role=tabpanel]';
    if(records.some(({target,attributeName:a,addedNodes,removedNodes})=>a?
        a==='role'&&target.id||a==='id'&&target.role==='tabpanel':
        [...addedNodes,...removedNodes].some(n=>n.matches?.(panel)||n.querySelector?.(panel))))
        root.querySelectorAll('[role=tablist]').forEach(add);
    /*}else{*//*}panels*/
    /*popups{*/
    const field='[aria-controls],[data-exact-ref-aria-controls]';
    if(records.some(({attributeName:a,addedNodes,removedNodes})=>a?/^id$|controls$/.test(a):
        [...addedNodes,...removedNodes].some(n=>n.matches?.(field)||n.querySelector?.(field))))
        root.querySelectorAll('[role=listbox],[role=tree]').forEach(add);
    /*}else{*//*}popups*/
    for(const /*grid{*/record of records){
        const {target,addedNodes,attributeName}=record;/*}else{*/{target,addedNodes,attributeName} of records){/*}grid*/
        /*returns{*/
        if(attributeName==='open'&&!target.open&&openers.has(target)){
            const {p,n,modal}=openers.get(target);
            openers.delete(target);
            if(modal&&(target.contains(doc.activeElement)||document.activeElement===document.body)&&!eligible(n))
                restore=p;
        }
        /*}else{*//*}returns*/
        const p=group(target);
        /*grid{*/if(p?.role==='grid'&&settled(p,record))continue;/*}else{*//*}grid*/
        if(p)add(p);
        for(const n of addedNodes)scan(n,add);
        if(target.childElementCount&&visibility.includes(attributeName))scan(target,add);
    }
    dirty.forEach(update);
    /*returns{*/
    if(restore)state.get(restore)?.stop?.focus();
    /*}else{*//*}returns*/
}).observe(root,{subtree:true,childList:true,attributeFilter:[
    /*replace{*/'aria-controls','data-exact-ref-aria-controls',/*}else{*//*}replace*/
    /*popups{*/'id','aria-controls','data-exact-ref-aria-controls',/*}else{*//*}popups*/
    ...visibility,'aria-selected',/*panels{*/'aria-controls','id'/*}else{*/'aria-checked'/*}panels*/,'tabindex'/*grid{*/,'aria-colindex','colspan'/*}else{*//*}grid*/]});
root.addEventListener('toggle',({target:p,newState})=>{
    /*menus{*/if(p===opened)opened=null;
    if(newState==='open'&&automatic(p))return p.addEventListener('toggle',()=>{
        if(p===pending){
            pending=null;
            opened=p;
        }
        scan(p,update);
    },{once:true});
    if(p===last)last=null;/*}else{*//*}menus*/
    scan(p,update);
},true);
root.querySelectorAll(groups).forEach(update);
