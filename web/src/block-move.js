// Unbound fields also need composition tracking.
for(const type of ['compositionstart','compositionend','input','focusout']){
  r.addEventListener(type,e=>{
    const n=e.target;
    if(!n.hasAttribute('data-exact-editor'))return;
    if(type==='input'&&!e.isTrusted||type==='focusout'&&document.hidden)return;
    n._blockComposing=type==='compositionstart'||e.isComposing===true;
  },true);
}
const canMove=n=>n?.hasAttribute('data-exact-editor')&&/*atoms{*/!n._atoms?.plain&&/*}else{*//*}atoms*/!n.readOnly&&!n.disabled&&!n.composing&&!n._eventComposing&&!n._blockComposing;
function blockEdit(value,start,end,target){
  const source=new TextEncoder().encode(value),at=liveReader.prepare(source.length);
  if(!at)return;
  new Uint8Array(liveReader.memory.buffer,at,source.length).set(source);
  const result=liveReader.move_block(start,end,target);
  if(!result)return;
  const bytes=new DataView(liveReader.memory.buffer,result,liveReader.size());
  const first=bytes.getUint32(0,true),last=bytes.getUint32(4,true);
  const selection=[bytes.getUint32(8,true),bytes.getUint32(12,true)];
  const text=new TextDecoder('utf-8',{ignoreBOM:true}).decode(new Uint8Array(bytes.buffer,result+16,bytes.byteLength-16));
  return [value.slice(0,first)+text+value.slice(last),selection,first,last];
}
/*commands{*/
function queueBlockMove(id,key,down){
  const field=document.activeElement;
  if(!liveReader||!canMove(field))return;
  const {value,selectionStart:start,selectionEnd:end}=field;
  browserCommands.push([()=>focusById(id,key,node=>{
    if(node!==field||document.activeElement!==node||!canMove(node)||node.value!==value||
       node.selectionStart!==start||node.selectionEnd!==end)return;
    const edit=blockEdit(value,start,end,down);
    if(edit)replaceEditor(node,...edit);
  })]);
}
/*}else{*//*}commands*/
