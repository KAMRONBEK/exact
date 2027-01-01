(()=>{
const root=document.documentElement,name='--exact-page-bar',sizes=new ResizeObserver(later);
let frame=0,seen=[];
function later(){frame||=requestAnimationFrame(inset);}
function inset(){
  frame=0;
  const pages=[...document.querySelectorAll('$page')],shown=nodes=>nodes.find(n=>n.getClientRects().length);
  const bars=n=>[...n.parentElement.querySelectorAll(':scope>header')],next=pages.flatMap(n=>[n,...bars(n)]);
  const page=shown(pages),bar=page&&shown(bars(page)),size=bar?bar.offsetHeight+'px':'';
  for(const n of seen)if(!next.includes(n))sizes.unobserve(n);
  for(const n of next)if(!seen.includes(n))sizes.observe(n,{box:'border-box'});
  seen=next;
  if(root.style.getPropertyValue(name)!==size)root.style.setProperty(name,size);
}
/*added*/
addEventListener('exact-page',inset);
inset();
})();
