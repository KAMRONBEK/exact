let tab;
const parents=new WeakMap();
function path(node){
    const panel=node?.closest?.(':popover-open');
    return panel?[...(parents.get(panel)??[]),panel]:[];
}
root.addEventListener('beforetoggle',({target,source,newState})=>{
    if(newState==='open')parents.set(target,path(source?.closest(':popover-open')??target.parentElement));
    else parents.delete(target);
},true);
root.addEventListener('keydown',e=>{tab=e.key==='Tab'&&!e.ctrlKey&&!e.metaKey&&!e.isComposing&&e;},true);
root.addEventListener('keyup',()=>{tab=null;},true);
root.addEventListener('focusout',e=>{
    const pressed=tab&&tab.target===e.target&&!tab.eventPhase&&!tab.defaultPrevented&&(!tab.altKey||e.relatedTarget);
    tab=null;
    if(!pressed)return;
    const keep=path(e.relatedTarget);
    path(e.target).find(p=>p.popover==='auto'&&p.role==='menu'&&!keep.includes(p)&&p.matches(':popover-open'))?.hidePopover();
},true);
