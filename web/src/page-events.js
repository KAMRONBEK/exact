function attachPage(n,type,run){
  // The document outlives the page, so its listener does not hold the element.
  const ref=new WeakRef(n),page=document.scrollingElement;
  let x=0,y=0,moved=false,pending=false;
  (n._pageRun??={})[type]=run;
  const shown=n=>n.matches('$page')&&n.checkVisibility({visibilityProperty:true});
  const hear=e=>{
    const n=ref.deref();
    if(!n?.isConnected){
      for(const name of ['scroll',type])document.removeEventListener(name,hear);
      return;
    }
    if(!shown(n))return;
    // A route change that opens the page at the place it was last heard is no scroll. A gesture
    // that comes back to that place still ends.
    moved||=page.scrollLeft!==x||page.scrollTop!==y;
    if(e.type!==type||!moved||pending)return;
    pending=true;
    requestAnimationFrame(()=>{
      pending=false;
      if(!shown(n))return;
      moved=false;
      x=page.scrollLeft;y=page.scrollTop;
      n._pageRun[type]({target:page,stopPropagation(){}});
    });
  };
  for(const name of ['scroll',type])document.addEventListener(name,hear,{passive:true});
}
