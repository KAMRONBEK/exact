const $asked={/*asked*/};
function $current(id,ended){
  const row=resources[id],read=resources[row.members?.[0]]??row,key=/*key*/($asked[id]());
  if(ended||row.appEsm&&row.lastKey===/*key*/(row.args()))row.asked=key;
  if(!read.enabled/*calls{*/||(read.pending||read.failed)&&/*calls*/[].includes(+id)/*}else{*//*}calls*/)row.answered=null;
  else if(/*shared{*/(!read.pending||/*dependent{*/ended&&read.answer/*}else{*/read.answer!=null/*}dependent*/&&read.answer===$answerKey(read,id))/*}else{*/!read.pending/*}shared*/&&!read.failed/*stream{*/&&!read.empty/*}else{*//*}stream*/)row.answered=row.asked;
  return /*valid*/row.answered===key;
}
function $settled(){for(const id in $asked)$current(id,true);}
