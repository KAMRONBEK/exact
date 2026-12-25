function remainingRows(parent,node,rows=[]){
  const keys=new Set(rows.map(row=>row.key)),old=new Map();
  for(let placed=node;keys.size&&(placed=placed.previousElementSibling);)keys.delete(placed.getAttribute('data-k'));
  const end=node.parentNode===parent?null:parent.firstElementChild.nextElementSibling;
  for(let next;node!==end;node=next){
    next=node.nextElementSibling;
    const key=keys.size?node.getAttribute('data-k'):null;
    if(keys.delete(key))old.set(key,node);
    else /*rows.remove*/
  }
  return old;
}
