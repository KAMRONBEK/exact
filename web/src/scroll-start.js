{
// A box opens at its end when its content comes to outgrow it. Later content leaves the reader in
// place. Native hosts do the same.
const watched=new WeakSet(),opened=new WeakSet(),sizes=new ResizeObserver(open);
function open(){
  for(const box of root.querySelectorAll('[data-exact-scroll-start]')){
    if(!box.clientWidth)continue;
    if(box.scrollWidth<=box.clientWidth)opened.delete(box);
    else if(!opened.has(box)){
      opened.add(box);
      // Where a line runs from right to left, the offsets are negative.
      for(const left of [1e9,-1e9])if(!box.scrollLeft)box.scrollTo({left,behavior:'instant'});
      // A route places its boxes for each visit.
      box._offsets={scrollLeft:box.scrollLeft<0?-1e9:1e9};
    }
  }
}
function find(){
  let added;
  for(const target of root.querySelectorAll('[data-exact-scroll-start],[data-exact-scroll-start]>*'))if(!watched.has(target)){
    watched.add(added=target);
    sizes.observe(target);
  }
  if(added)open();
}
/*added*/
find();
}
