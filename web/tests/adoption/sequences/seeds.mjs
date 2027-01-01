// Each replacement changes the bytes the page executes. Its clean twin runs
// first under the same schedule and both traces go to the ordinary judge.
const textEdit='q.push([n,v]);';
const root='const s=document.currentScript,r=s.parentNode;';
const field="r.querySelector('[data-testid=f0]')";
const mutations={
  quietWrite:[root,root+"addEventListener('DOMContentLoaded',()=>{"+field+'.value='+field+".value;},{once:true});",'L4 adoption'],
  quietRead:[root,root+"addEventListener('DOMContentLoaded',()=>{"+field+".value;},{once:true});",'L4 unclassified reads f0/value'],
  // A publisher that finds `checked` set may leave out its write, but not read `value` as well.
  publishRead:['function controlPublish(n,value,shape){','function controlPublish(n,value,shape){if(n.checked===value){n.value;n.model=value;return;}','L4 publish reads'],
  restoredFirst:[textEdit,'q.unshift([n,v]);','L1'],
  dropSecond:[textEdit,"if(!q.some(([prior,e])=>prior===n&&typeof e==='string'))q.push([n,v]);",'L2'],
  // A reader only stores its argument, so the invented delivery carries a mark the
  // rendered slot shows.
  inventDefault:['if(v===(seen.get(n)??n.defaultValue))return;',
    "if(seen.has(n)&&v===seen.get(n))return;if(!seen.has(n)&&v===n.defaultValue){seen.set(n,v);q.push([n,v+'!']);return;}",'L2'],
  // A page outside admission whose markup mounts its field adopts it. With the list of
  // adopted controls absent, as in a document that mounts none, the first turn writes over
  // the text typed before the script and no reader receives it.
  adoptionLost:['let controlEarly=[];','let controlEarly=null;','L2'],
};

export function seeded(name){
  const [before,after]=mutations[name];
  return html=>{
    if(html.split(before).length!==2)throw Error('Missing or repeated mutation site '+name);
    return html.replace(before,after);
  };
}

export function seeds(){
  const common={engine:'chromium',mode:'release',shape:36,back:'load',acts:[],arrive:0,
    split:0,image:true,tail:true,restore:'dom',wake:'parsed'};
  const rows={
    quietWrite:{...common,image:false,tail:false,restore:'native',wake:'show'},
    quietRead:{...common,image:false,tail:false,restore:'native',wake:'show'},
    publishRead:{...common,shape:98,image:false,tail:false,restore:'native',wake:'show'},
    restoredFirst:{...common,back:'recreated',acts:[['save']],arrive:1},
    dropSecond:{...common,acts:[['type',0,'x'],['type',0,'y'],['save']],arrive:3},
    inventDefault:{...common,acts:[['save']],arrive:1},
  };
  // The files of a page outside admission cannot say whether it adopts what its markup
  // mounts: the reference publisher makes the same choice from the same fact. So one such
  // page is driven and judged by the laws on the schedule adoption exists for: its text
  // field, bound through an expression, is typed in before the script arrives, and a press
  // follows. The clean row keeps every law; the seeded row must break L2. Both are counted
  // as every seed is: a law the clean row breaks fails the run, and so does a seeded row
  // that keeps L2.
  const outside={...common,shape:62,image:false,tail:false,restore:'native',wake:'show',
    acts:[['type',0,'z'],['save']],arrive:1};
  return [...Object.entries(rows).flatMap(([name,r])=>[
    {id:name+'/clean',r},
    {id:name,r,mutation:name,required:mutations[name][2]},
  ]),...['release','development'].flatMap(mode=>[
    {id:'adoptionLost/'+mode+'/clean',r:{...outside,mode},outside:true},
    {id:'adoptionLost/'+mode,r:{...outside,mode},outside:true,mutation:'adoptionLost',required:'L2'},
  ])];
}

// Two histories have the same browser notifications and final property, even
// though one has another value inside a single uninterrupted task.
export function limits(){
  const shape={controls:[['text',true]],actions:['save'],large:false};
  const base={engine:'chromium',mode:'release',shape:0,back:'load',arrive:0,
    split:0,image:false,tail:false,restore:'native',wake:'show'};
  return ['chromium','firefox'].flatMap(engine=>[
    {id:engine+'/two-silent',shape,world:engine+'/one',r:{...base,engine,acts:[['assign',0,['x','y']],['save']]},hiddenValue:true},
    {id:engine+'/one-silent',shape,world:engine+'/one',r:{...base,engine,acts:[['assign',0,['y']],['save']]}},
    {id:engine+'/silent-return',shape,world:engine+'/return',r:{...base,engine,acts:[['assign',0,['x','a']],['save']]},hiddenValue:true},
    {id:engine+'/same-value',shape,world:engine+'/return',r:{...base,engine,acts:[['save']]}},
    ...[false,true].map(reverse=>{
      const changes=[[0,'x'],[1,'y']];
      return {id:engine+'/different-fields/'+reverse,world:engine+'/fields',
        shape:{...shape,controls:[['text',true],['text',true]]},
        r:{...base,engine,acts:[['assign',0,reverse?changes.reverse():changes],['save']]}};
    }),
    {id:engine+'/last-silent',shape,r:{...base,engine,acts:[['assign',0,['y']]]}},
  ]);
}
