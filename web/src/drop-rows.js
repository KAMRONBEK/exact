// Every gate closes once, so a resource ends its request, its pages and its stream as it always
// does then. It shows its first value, and asks again if its gate is open at the end of the turn.
const $first={/*first*/};
function $dropRows(){
  const rows=[...resources.entries()].filter(([index,row])=>(row.family??index)in $first),open=rows.map(([,row])=>row.gate);
  for(const [,row]of rows)row.gate=()=>false;
  /*refresh{*/// The gates at the end of the turn ask for what the turn refreshes, such as a guard's source.
  const asks=[...forced];
  forced.clear();
  /*}else{*//*}refresh*//*gates*/
  /*refresh{*/for(const index of asks)forced.add(index);
  /*}else{*//*}refresh*/for(const [i,[index,row]]of rows.entries()){
    row.gate=open[i];
    row.answered=null;
    if(!row.pageLimit&&!row.members)row.value=$first[row.family??index];
  }
  /*drops{*/$dropAnswers();/*}else{*//*}drops*/
}
