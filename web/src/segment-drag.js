(root=>{
    let start;
    const button=node=>node?.closest?.('[role=radiogroup]>button[role=radio],header [role=tablist]>button[role=tab]');
    root.addEventListener('pointerdown',e=>{
        start=e.button===0&&e.isPrimary&&button(e.target);
    },true);
    root.addEventListener('pointercancel',()=>start=null,true);
    root.addEventListener('click',e=>{
        const from=start;
        start=null;
        if(!from||!e.isTrusted||!e.detail||e.defaultPrevented||!from.isConnected)return;
        if(e.target!==from.parentNode&&(e.pointerType==='mouse'||!from.contains(e.target)))return;
        const to=button(from.getRootNode().elementFromPoint(e.clientX,e.clientY));
        if(!to||to===from||to.parentNode!==from.parentNode)return;
        const a=from.getBoundingClientRect(),b=to.getBoundingClientRect();
        if(a.bottom<=b.top||b.bottom<=a.top)return;
        e.preventDefault();
        e.stopImmediatePropagation();
        if(![from,to].some(b=>b.matches(':disabled')||b.closest('[inert],[aria-disabled=true]'))){
            to.focus();
            to.click();
        }
    },true);
})
