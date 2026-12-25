import {execFileSync,spawnSync} from 'node:child_process';
import {copyFileSync,mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {basename,join} from 'node:path';
import {admissionCases} from './admission.mjs';

// Each row drops one clause of the definition from the publisher's classifier: the class
// whose pages it then admits, what it opens, and the replacements in
// `web/src/control/admission.rs` that drop it. The altered publisher is built in a separate
// clean checkout of this revision. A seed passes only when a page drawn just outside that
// clause, published by the altered publisher and judged as an admitted page, breaks L1, L2
// or L3, and the real publisher passes every admission draw: it leaves the same page
// outside admission, byte for byte the reference publication. The reference publisher is
// built in the same checkout.
const drop=name=>[['facts.insert("'+name+'");','']];
const apart=[
  ['let handed = wrapper.facts.early_input.set(Rc::clone(verdict(document)));','let handed: Result<(), ()> = Ok(());let _ = (document, wrapper);'],
  ['plan.nodes.iter().enumerate() {','plan.nodes.iter().enumerate().filter(|(_, node)| crate::regions::included(plan, node.parent, node.arm)) {'],
];
const seeds=[
  ['indirect-binding','a binding that does not load its slot directly',drop('indirect')],
  ['repeated-control','a repeated control',drop('repeated')],
  ['shared-slot','a second control on one slot',drop('shared')],
  ['shared-slot','a cold region classified apart from its document',apart],
  ['foreign-writer','a writer other than the reader',drop('foreign')],
  ['reader-form','a reader that does not only store its argument',drop('reader')],
  ['change-only-text','a text field read only by change',drop('change-only')],
  ['dependent-attribute','an attribute that reads state a replay changes',drop('dependent-attribute')],
  ['dependent-children','an option that reads state a replay changes',drop('dependent-children')],
  ['dependent-presence','a region that reads state a replay changes',drop('dependent-presence')],
  ['dependent-ancestor','an element around that reads state a replay changes',drop('dependent-ancestor')],
  ['gesture-target','any press target',drop('other-target')],
  ['gesture-derive','a derived read',drop('derived')],
  ['unrecorded-choice','a discrete reader with nothing recorded beside it',drop('unrecorded')],
];
// Three more rows leave the classifier whole and let the admitted writer into what a page
// outside admission carries: the path that finishes adoption on such a page, the script
// every stateful page carries, and an arm a place takes only for an admitted document, here
// the hook that hands a cold row to the admitted writer. The files law must refuse each:
// with the publisher and the reference publisher both built from the altered checkout, a
// page outside admission is no longer the reference publisher's.
const leaks=[
  ['outside-page','the admitted writer finishes adoption on a page outside admission','web/src/control.rs',
    [['            return;\n        }\n        if self.activates_early() && !self.presses {','        }\n        if self.activates_early() && !self.presses {']]],
  ['shared-runtime','the script every stateful page carries links the admitted writer\'s drain','web/src/mutation.rs',
    [['js.push_str(&page.cold.replay(plan));','js.push_str(&crate::control::ColdControls { press: true, ..page.cold }.activation());']]],
  ['adopt-site','a cold row of a page outside admission is handed to the admitted writer','web/src/mutation.rs',
    [['if !controls.ordinary && controls.activates_early() {','if controls.activates_early() {']]],
];
// One more row alters what both publishers compile, where the files cannot see it: the
// reference writer's choice of what a document adopts. With both publishers built from the
// altered checkout the files of every admission draw still agree, so the row passes only
// when the page the seeds drive outside admission (`seeds.mjs`) loses, in a browser, the
// text typed before its script: its clean rows break L2 by their counted failures, and
// the seeds' run fails for it.
const unseen=[
  ['adoption-lost','the reference writer links no adoption in a document that mounts a control','web/src/control.rs',
    [['self.selected && self.text && !self.fresh_only','self.selected && self.text && !self.fresh_only && !self.ordinary']]],
];
const dir=import.meta.dir,file='web/src/control/admission.rs';
const args=process.argv.slice(2),tree=args[args.indexOf('--tree')+1];
if(!args.includes('--tree')||!tree)throw Error('Supply a separate clean checkout with --tree');
const only=args.includes('--only')?args[args.indexOf('--only')+1].split(','):null;
const git=(...a)=>execFileSync('git',a,{cwd:tree,encoding:'utf8'}).trim();
const original=readFileSync(join(tree,file),'utf8');
if(git('status','--porcelain','--untracked-files=no')||original!==readFileSync(join(dir,'../../../..',file),'utf8'))
  throw Error('The checkout needs this revision of the classifier, unchanged');
function publisher(env={}){
  const built=spawnSync('cargo',['build','--offline','-p','exact-cli','--bin','exact','--message-format=json'],
    {cwd:tree,encoding:'utf8',maxBuffer:64<<20,env:{...process.env,...env}});
  if(built.status)throw Error('The altered publisher does not build: '+built.stderr.slice(-2000));
  return built.stdout.trim().split('\n').map(s=>JSON.parse(s)).findLast(a=>a.executable&&a.target.name==='exact').executable;
}
// The checkout's reference publisher, copied aside before its own publisher is built.
const aside=mkdtempSync(join(tmpdir(),'web-reference-'));
function referencePublisher(){
  const built=publisher({EXACT_CONTROL_WRITER_ABSENT:'1'}),copy=join(aside,basename(built));
  copyFileSync(built,copy);
  return copy;
}
function replay(binary,reference,...options){
  const run=spawnSync('bun',[join(dir,'replay.mjs'),...options],{encoding:'utf8',maxBuffer:64<<20,
    env:{...process.env,EXACT_TEST_TOOLS:JSON.stringify({CARGO_BIN_EXE_exact:binary}),...(reference?{EXACT_CONTROL_REFERENCE:reference}:{})}});
  let summary={};
  try{summary=JSON.parse(run.stdout.trim().split('\n').at(-1));}catch{}
  return {status:run.status,summary,stderr:run.stderr.slice(-600)};
}
const rows=[],leaked=[],driven=[];
try{
  // The real publisher: every admission draw passes, the pages outside each clause included.
  const reference=referencePublisher();
  const real=replay(publisher(),reference,'--admission');
  if(real.status)throw Error('The unaltered classifier fails its admission draws: '+JSON.stringify(real.summary)+real.stderr);
  for(const [clause,opened,replacements] of seeds){
    if(only&&!only.includes(clause))continue;
    let altered=original;
    for(const [from,to] of replacements){
      if(!altered.includes(from))throw Error('The classifier has no '+from);
      altered=altered.replaceAll(from,()=>to);
    }
    writeFileSync(join(tree,file),altered);
    const {summary,stderr}=replay(publisher(),null,'--clauses',clause);
    const readings=Object.entries(summary.lawBreaks??{});
    const broken=readings.filter(([,laws])=>laws.some(law=>['L1','L2','L3'].includes(law)));
    // The reading a draw states for the altered publisher; any other reading is an error.
    const asserted=admissionCases().filter(c=>c.classification===clause&&c.breaks).map(c=>[c.id,c.breaks]);
    rows.push({clause,opened,breaks:Object.fromEntries(broken),...(asserted.length?{asserted:Object.fromEntries(asserted)}:{}),clean:readings.filter(([,laws])=>!laws.length).map(([id])=>id),
      other:Object.fromEntries(readings.filter(([,laws])=>laws.length&&!broken.some(([id])=>laws===summary.lawBreaks[id]))),
      ...(readings.length?{}:{stderr})});
  }
  writeFileSync(join(tree,file),original);
  for(const [leak,opened,path,replacements] of leaks){
    if(only&&!only.includes(leak))continue;
    const whole=readFileSync(join(tree,path),'utf8');
    let altered=whole;
    for(const [from,to] of replacements){
      if(!altered.includes(from))throw Error(path+' has no '+from);
      altered=altered.replaceAll(from,()=>to);
    }
    try{
      writeFileSync(join(tree,path),altered);
      const altereds=referencePublisher();
      const {summary,stderr}=replay(publisher(),altereds,'--admission','--files');
      const {sequences,broken,errors,outsidePages,outsidePagesMoved}=summary;
      leaked.push({leak,opened,sequences,broken,errors,outsidePages,outsidePagesMoved,...(sequences?{}:{stderr})});
    }finally{writeFileSync(join(tree,path),whole);}
  }
  for(const [seed,opened,path,replacements] of unseen){
    if(only&&!only.includes(seed))continue;
    const whole=readFileSync(join(tree,path),'utf8');
    let altered=whole;
    for(const [from,to] of replacements){
      if(!altered.includes(from))throw Error(path+' has no '+from);
      altered=altered.replaceAll(from,()=>to);
    }
    try{
      writeFileSync(join(tree,path),altered);
      const altereds=referencePublisher(),binary=publisher(),results=join(aside,seed+'.jsonl');
      const files=replay(binary,altereds,'--admission','--files').summary;
      const {status,summary}=replay(binary,null,'--seeds','--results',results);
      const clean=readFileSync(results,'utf8').trim().split('\n').map(s=>JSON.parse(s)).filter(row=>/^adoptionLost\/.*\/clean$/.test(row.id));
      driven.push({seed,opened,filesMoved:files.outsidePagesMoved,filesBroken:files.broken,status,broken:summary.broken,
        readings:Object.fromEntries(clean.map(row=>[row.id,row.error?['error: '+row.error]:[...new Set(row.failures.map(f=>f.law))]]))});
    }finally{writeFileSync(join(tree,path),whole);}
  }
}finally{
  writeFileSync(join(tree,file),original);
  rmSync(aside,{recursive:true,force:true});
}
const escaped=rows.filter(row=>!Object.keys(row.breaks).length);
const kept=leaked.filter(row=>!row.broken||row.errors);
// Both modes' clean rows break L2, each is counted broken, and the run fails.
const lost=row=>{
  const readings=Object.values(row.readings);
  return row.status>0&&row.broken===readings.length&&readings.length===2&&readings.every(laws=>laws.includes('L2'));
};
const undriven=driven.filter(row=>!lost(row));
console.log(JSON.stringify({seeds:rows.length,lawBreaking:rows.length-escaped.length,real:'every admission draw passes',rows,
  leaks:leaked.length,leaksRefused:leaked.length-kept.length,leaked,driven:driven.length,drivenRefused:driven.length-undriven.length,drivenRows:driven}));
if(escaped.length)throw Error('No law broke with the clause dropped: '+escaped.map(row=>row.clause+' admitting '+row.opened).join('; '));
if(kept.length)throw Error('The files law did not refuse: '+kept.map(row=>row.opened).join('; '));
if(undriven.length)throw Error('The driven page did not refuse: '+undriven.map(row=>row.opened).join('; '));
