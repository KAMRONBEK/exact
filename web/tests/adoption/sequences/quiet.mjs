// The recorded writes that a reading owes. A writer may read a field and leave out a write of the
// value that the field already holds. What the field then shows is compared on its own.
function owed(recorded,writes){
  let at=0;
  return recorded.filter(([,key,value,before])=>{
    const made=writes[at]?.[1]===key&&writes[at][2]===value;
    if(made)at++;
    return made||value!==before;
  });
}
// A start that waits for the first paint runs in its own script, not a later task, if the parser
// stalled until the page was painted. On a recreated entry, replaying a quiet history may also
// move ordinary adoption to pageshow. A property change or an extra setter is always observable.
export function quietFailures(frame,reference){
  if(!reference)return [{law:'L4 reference',expected:'a captured document'}];
  const failures=[];
  const compare=(law,left,right)=>{
    if(JSON.stringify(left)!==JSON.stringify(right))failures.push({law,expected:left,actual:right});
  };
  for(const name of ['actions','deliveries','shown','model','globals'])
    compare('L4 '+name,reference[name],frame[name]);
  const due=reference.writePhases.map((recorded,i)=>owed(recorded,frame.writePhases[i]));
  // Adoption makes the first writes of each field.
  const adopted=reference.adoption.writes.map((writes,i)=>
    owed(reference.writePhases[i].slice(0,writes.length),frame.writePhases[i]).map(([,key,value])=>[key,value]));
  compare('L4 adoption',{...reference.adoption,writes:adopted},frame.adoption);
  const back=frame.back==='recreated';
  for(const [i,writes] of frame.writePhases.entries()){
    const old=due[i], discrete=['checkbox','label','range','select'].includes(frame.shape.controls[i][0]);
    const phase=s=>['task','publication'].includes(s)||back&&s==='pageshow'?'opening':s;
    compare('L4 property writes',old.map(([at,...values])=>[phase(at),...values]),writes.map(([at,...values])=>[phase(at),...values]));
    for(const [j,[at,key,value,before]] of writes.entries()){
      if(at==='pageshow'&&old[j]?.[0]!=='pageshow'&&!(back&&discrete&&value===before))
        failures.push({law:'L4 pageshow write',actual:[i,key,value,before]});
    }
  }
  const tally=reads=>{
    const counts=new Map();
    for(const [phase,field,key,cause] of reads){
      const id=field+'/'+key;
      const row=counts.get(id)??{counts:{},other:[]};
      counts.set(id,row);
      row.counts[cause]=(row.counts[cause]??0)+1;
      if(cause==='other')row.other.push(phase);
    }
    return counts;
  };
  const expected=tally(reference.reads), actual=tally(frame.quietReads);
  for(const field of new Set([...expected.keys(),...actual.keys()])){
    const empty={counts:{},other:[]},a=actual.get(field)??empty,b=expected.get(field)??empty;
    compare('L4 unclassified reads '+field,b.other,a.other);
    for(const cause of new Set([...Object.keys(a.counts),...Object.keys(b.counts)])){
      const delta=(a.counts[cause]??0)-(b.counts[cause]??0);
      if(!delta)continue;
      // A property already captured on return can replace one read at adoption
      // or repair. The parser and pageshow each get one history observation.
      const least=back&&['adopt','repair','history repair'].includes(cause)?-1:0;
      let most=0;
      if(['DOMContentLoaded','load','pagehide'].includes(cause))most=1;
      if(back){
        if(['recorder handoff','restoration sample','capture before adoption','pageshow write guard'].includes(cause))most=1;
        if(['history wake','history repair','publish'].includes(cause))most=2;
      }
      // The read that finds such a value takes the place of its write to the same property.
      if(cause==='publish'){
        const [i,key]=field.slice(1).split('/');
        const made=writes=>writes.filter(write=>write[1]===key).length;
        most=Math.max(most,made(reference.writePhases[i])-made(due[i]));
      }
      if(delta<least||delta>most)failures.push({law:'L4 '+cause+' reads',field,expected:[least,most],actual:delta});
    }
  }
  return failures;
}
