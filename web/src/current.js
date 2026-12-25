const $asked={/*asked*/};
function $current(id,ended){
  const row=resources[id],read=resources[row.members?.[0]]??row,key=JSON.stringify($asked[id]());
  if(ended||row.appEsm&&row.lastKey===JSON.stringify(row.args()))row.asked=key;
  if(!read.enabled)row.answered=null;
  else if(!read.pending&&!read.failed/*stream{*/&&!read.empty/*}else{*//*}stream*/)row.answered=row.asked;
  return row.answered===key;
}
function $settled(){for(const id in $asked)$current(id,true);}
