((root,signal)=>{
    function press(e){
        if(e.defaultPrevented||e.ctrlKey||e.altKey||e.metaKey||e.isComposing||e.keyCode===229||
            e.key!=="Enter"&&e.key!==" ")return;
        const n=e.target,kind=n.getAttribute?.("data-exact-press");
        if(kind==null||n!==n.getRootNode().activeElement||e.key===" "&&kind==="link")return;
        e.preventDefault();
        if(!e.repeat)n.click();
    }
    root._exactPress=press;
    root.addEventListener("keydown",press,{signal});
})
