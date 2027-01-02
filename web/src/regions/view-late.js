// Each view that the page draws empty since a change of login: the visit that shows it, and whether a
// fetch is under way. Any other visit waits for the view as always.
const regionLate=new Map();
// A row drawn without its view keeps its inputs when the view arrives.
function regionRedraw(){
  if(typeof bindingCache!=='undefined')for(const row of bindingCache.values())row.inputs=[Symbol()];
  if(typeof regionCache!=='undefined')for(const row of regionCache.values())row.inputs=[Symbol()];
}
function regionFills(name){
  return turn.bare||regionLate.get(name)?.visit===routeTop()[0];
}
function regionFill(name){
  const row=regionLate.get(name)??{};
  regionLate.set(name,row);
  row.visit=routeTop()[0];
  if(row.asked)return;
  row.asked=true;
  const shown=()=>row.visit===routeTop()[0];
  const draw=()=>{
    row.asked=false;
    if(shown()){regionRedraw();turn(()=>{});}
    if(!row.asked)regionLate.delete(name);
  };
  regionModule(name).then(draw,error=>{
    regionFailed(error,'',false,shown);
    setTimeout(draw,1000);
  });
}
