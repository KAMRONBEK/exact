import {appendFileSync,readdirSync,readFileSync,writeFileSync,existsSync,mkdirSync,cpSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../../../tools/browser/launch.mjs';
import {publications} from '../sites.mjs';
import {published,referencePublisher,untouched} from './reference.mjs';
import {admissionCases,checkCoverage} from './admission.mjs';
import {source} from './publication.mjs';
import {beforeRecorder} from './observe.mjs';
import {drive} from './drive.mjs';
import {judge,strictEvidence} from './law.mjs';
import {quietFailures} from './quiet.mjs';
import {workLaw} from './work.mjs';
import {seeded,seeds,limits} from './seeds.mjs';

const start=performance.now();
const dir=import.meta.dir;
const pages=JSON.parse(readFileSync(join(dir,'pages.json')));
const all=readdirSync(dir).filter(n=>/^draws-\d+\.jsonl$/.test(n)).sort((a,b)=>parseInt(a.slice(6))-parseInt(b.slice(6)))
  .flatMap(file=>readFileSync(join(dir,file),'utf8').trim().split('\n').map(s=>JSON.parse(s)));
const args=process.argv.slice(2);
const option=(name,fallback)=>args.includes(name)?args[args.indexOf(name)+1]:fallback;
const results=option('--results',null), reference=option('--reference',join(dir,'idle.json'));
const capture=args.includes('--capture-idle'),old=args.includes('--old-law');
const cacheDir=option('--publications',null);
const baseline=capture?{}:JSON.parse(readFileSync(reference));
const recorded=capture&&existsSync(reference)?JSON.parse(readFileSync(reference)):{};
const key=r=>[r.engine,r.mode,r.shape,...(r.quietDeparture?['recreated']:r.back==='retained'?['retained']:[])].join('/');
let jobs=all.map((r,id)=>({r,id,kind:'draw'}));
if(capture||args.includes('--idle')){
  const unique=new Map();
  for(const {r} of jobs)for(const back of ['load','retained','recreated']){
    const idle={...r,back,quietDeparture:back==='recreated',restore:'native',acts:[],arrive:0,split:0,resume:undefined,wake:'show',image:false,tail:false};
    unique.set(key(idle),{r:idle,id:key(idle)});
  }
  jobs=[...unique.values()];
}
if(args.includes('--ids')){
  const ids=new Set(option('--ids','').split(',').map(Number));
  jobs=jobs.filter(j=>ids.has(j.id));
}
if(args.includes('--limit'))jobs=jobs.slice(0,Number(option('--limit')));
const cases=option('--cases',null);
if(cases)jobs=JSON.parse(readFileSync(cases));
if(args.includes('--witnesses'))jobs=readFileSync(join(dir,'witnesses.jsonl'),'utf8').trim().split('\n')
  .map((s,i)=>({...JSON.parse(s),id:'w'+i}));
if(args.includes('--seeds'))jobs=seeds();
if(args.includes('--limits'))jobs=limits();
if(args.includes('--hourly')){
  const witnesses=readFileSync(join(dir,'witnesses.jsonl'),'utf8').trim().split('\n').map((s,i)=>({...JSON.parse(s),id:'w'+i,kind:'witness'}));
  jobs.push(...witnesses,...seeds().map(job=>({...job,kind:'seed'})),...limits().map(job=>({...job,kind:'limit'})));
}
if(args.includes('--admission'))jobs=admissionCases();
// The clause seeds judge each page drawn outside admission by the laws, as a publisher
// that admitted it would be judged.
const clauses=args.includes('--clauses');
if(clauses)jobs=admissionCases().filter(job=>job.awaited&&job.classification===option('--clauses')).map(job=>({...job,lawful:true}));
// Whether the publisher leaves a row's page outside admission, by its draw.
function outsidePage(job){
  if(job.classification)return job.awaited;
  const shape=job.shape??pages[job.r.shape];
  if(shape.classification)return shape.awaited;
  // A drawn page is outside admission when a control has no reader, or when an action
  // clears the slot of a text reader.
  return shape.controls.some(([,read])=>!read)||
    shape.actions.includes('clear')&&shape.controls.some(([k,read])=>read&&['text','password'].includes(k));
}
// Whether a row is held by its page's files. A clause seed (`lawful`) and a row that drives
// a page outside admission (`outside`) are judged by the laws instead. Only a clause seed
// is outside the count: every other row can fail the run.
function awaitsRow(job){
  return !job.lawful&&!job.outside&&outsidePage(job);
}
// `--files` holds the files of every page outside admission, the admission draws'
// included, and drives nothing. With `--admission` it holds the admission draws' alone.
const filesOnly=args.includes('--files');
if(filesOnly)jobs=(args.includes('--admission')?jobs:[...jobs,...admissionCases()]).filter(awaitsRow);
checkCoverage();
const covered=new Set(admissionCases().map(c=>c.classification));
const closers=[];
// Each page of `list`, published once: its directory, or under `alone` the publisher's
// refusal of that page. `publisher` undefined is the tree's own.
function publish(list,publisher,cached,alone){
  const dirs=new Map(),pending=new Map();
  for(const {r,shape=pages[r.shape]} of list){
    const id=JSON.stringify(shape);
    if(dirs.has(id)||pending.has(id))continue;
    const contract=source(shape),slug=Bun.hash(contract).toString(16);
    const existing=cached && join(cached,slug);
    if(existing && existsSync(join(existing,'development/index.html')))dirs.set(id,existing);
    else pending.set(id,{contract,slug,existing});
  }
  for(const group of alone?[...pending].map(entry=>[entry]):pending.size?[[...pending]]:[]){
    let pub;
    try{pub=publications(Object.fromEntries(group.map(([,{slug,contract}])=>[slug,contract])),publisher);}
    catch(error){
      if(!alone)throw error;
      dirs.set(group[0][0],{refused:error.message.slice(0,400)});
      continue;
    }
    for(const [id,{slug,existing}] of group){
      const base=pub.dirs.get(slug+'/release').slice(0,-8);
      if(existing){
        mkdirSync(existing,{recursive:true});
        for(const mode of ['release','development'])cpSync(join(base,mode),join(existing,mode),{recursive:true});
      }
      dirs.set(id,existing||base);
    }
    if(cached)pub.close();else closers.push(pub);
  }
  return dirs;
}
// The quiet record is captured from the reference publisher's pages. Every other run
// publishes each page outside admission with it as well, to hold that page's files.
const held=capture||old||args.includes('--idle')?[]:jobs.filter(awaitsRow);
const publisher=capture||held.length?referencePublisher():undefined;
const docs=publish(jobs,capture?publisher.publisher:undefined,cacheDir&&capture?join(cacheDir,'reference'):cacheDir);
const ordinary=publish(held,publisher?.publisher,cacheDir&&join(cacheDir,'reference'),true);
if(results)writeFileSync(results,'');
const engines=new Map();
async function browser(r){
  const retained=r.back==='retained',id=r.engine+retained;
  if(!engines.has(id))engines.set(id,suiteBrowser(r.engine, r.engine==='chromium'?
    (retained?{needs:['bfcache'],ignoreDefaultArgs:['--disable-back-forward-cache']}:{}):
    {firefoxUserPrefs:{'browser.sessionhistory.max_total_viewers':retained?32:0,'fission.bfcacheInParent':retained}}));
  return engines.get(id);
}
const worlds=new Map(),restorations={};
let n=0,faults=0,broken=0,strictDisagreements=0,refusedSeeds=0;
const captured={replaced:[],loosened:[],unsettled:0};
const lawBreaks={},kinds={},moved=new Set();
const modes=['release','development'];
// A page outside admission is held by the bytes of its published files, in both modes, and
// by nothing else: they are the files the reference publisher writes for it, so its
// behaviour is that publisher's. Only a quiet one is also driven, for L4.
const quiet=r=>(r.back!=='recreated'||r.quietDeparture)&&!r.acts.length;
const driven=job=>!filesOnly&&(old||!awaitsRow(job)||quiet(job.r));
const tally=job=>{
  const kind=(job.kind??'case')+', '+(job.outside?'outside, driven':!awaitsRow(job)?'admitted, driven':driven(job)?'outside, files and L4':'outside, files');
  kinds[kind]=(kinds[kind]??0)+1;
};
const driving=performance.now();
async function worker() {
  const tabs=new Map();
  try{
    while(n<jobs.length){
      const job=jobs[n++];
      const {r,id,shape=pages[r.shape],mutation,required,hiddenValue,world,classification}=job;
      const name=r.engine+(r.back==='retained');
      let record;
      try{
        const at=docs.get(JSON.stringify(shape)),from=ordinary.get(JSON.stringify(shape));
        tally(job);
        const hashed=dir=>Object.fromEntries(modes.map(mode=>[mode,published(join(dir,mode))]));
        const files=hashed(at);
        const receipt=JSON.parse(readFileSync(join(at,r.mode,'early-control.json')));
        if(!capture&&!old&&!job.lawful){
          if(!receipt||!covered.has(receipt.class)||(classification??shape.classification)&&receipt.class!==(classification??shape.classification)||!!receipt.awaited!==outsidePage(job))
            throw Error('Admission draw '+id+' disagrees with '+JSON.stringify(receipt));
        }
        // A row that judges a page outside admission by the laws says so, and its draw and
        // the receipt agree.
        if(job.outside&&!(outsidePage(job)&&receipt.awaited))throw Error('Row '+id+' needs a page outside admission');
        const expected=!from||!awaitsRow(job)?files:from.refused?from:hashed(from);
        const bytes=JSON.stringify(files)===JSON.stringify(expected)?[]:[{law:'awaited',expected,actual:files}];
        if(bytes.length)moved.add(JSON.stringify(shape));
        let frame,strict=[],failures=bytes;
        // A seed whose site has left the page is this row's fault, named before it is driven.
        if(mutation)seeded(mutation)(readFileSync(join(at,r.mode,'index.html'),'utf8'));
        if(driven(job)){
          const open=async()=>{
            const page=await (await browser(r)).newPage();
            page.setDefaultTimeout(15000);
            page.errors=[];
            page.on('pageerror',e=>page.errors.push(e.message));
            await page.addInitScript(beforeRecorder);
            return page;
          };
          const once=async()=>{
            for(let attempt=0;;attempt++){
              if(!tabs.has(name))tabs.set(name,await open());
              const page=tabs.get(name);page.errors=[];
              try{
                const frame=await drive(page,join(at,r.mode),shape,r,mutation&&seeded(mutation),awaitsRow(job));
                frame.errors=page.errors;
                return frame;
              }catch(e){
                if(!['Traversal did not retain the entry','Missing retained pageshow'].includes(e.message)||attempt===2)throw e;
              }finally{
                if(r.back==='retained'){
                  await page.context().close();tabs.delete(name);
                }
              }
            }
          };
          frame=await once();
          if(r.back==='recreated'&&!r.quietDeparture&&r.restore==='native'){
            const count=restorations[r.engine]??={restored:0,unchanged:0};
            count[frame.restorations.length?'restored':'unchanged']++;
          }
          if(capture){
            // A recorded row stands while a reading satisfies it by the quiet law. One
            // reading that breaks it replaces nothing: a recreated entry of a large page
            // reads its adoption in the opening task or at pageshow by the schedule alone,
            // and the law allows the second of a page whose record holds the first, not the
            // reverse, so a capture that took every such reading could only loosen the
            // record. A row is replaced when a second capture of the page agrees with the
            // first, and the replacement says on its line whether the old reading satisfies
            // the new row, which is then a looser row.
            const kept=recorded[key(r)],fresh=untouched(frame);
            const breaks=(row,reference)=>quietFailures({...row,quietReads:row.reads,shape,back:r.back},reference).length>0;
            baseline[key(r)]=kept??fresh;
            if(kept&&breaks(fresh,kept)){
              const again=untouched(await once());
              if(JSON.stringify(again)===JSON.stringify(fresh)){
                const loosens=!breaks(kept,fresh);
                baseline[key(r)]=fresh;captured.replaced.push(id);if(loosens)captured.loosened.push(id);
                console.error(JSON.stringify({id,replaced:'two captures agree',loosens}));
              }else if(!breaks(again,kept)){
                captured.unsettled++;
                console.error(JSON.stringify({id,kept:'two captures disagree and the second satisfies the recorded row'}));
              }else throw Error('Two captures of '+id+' disagree and neither satisfies the recorded row');
            }
          }
          const reading={...frame,shape,back:r.back,idle:quiet(r),reference:baseline[key(r)]};
          strict=capture?[]:judge(reading);
          failures=capture?[]:!old&&awaitsRow(job)?[...strict.filter(f=>f.law.startsWith('L4')),...bytes]:
            args.includes('--strict')?strict:judge(reading,true);
          // A large page outside admission still keeps early presses, in a recorder of their own.
          if(!capture&&!old&&awaitsRow(job)&&!receipt.presses&&frame.recorder)failures.push({law:'awaited recorder',expected:false,actual:true});
        }
        record={id,r,shape,failures,strict,frame,...(awaitsRow(job)?{files}:{})};
        if(job.lawful){
          // A clause seed reports the laws its page breaks; breaking one is its result. A
          // draw that states its reading must give that reading and no other.
          if(job.breaks&&JSON.stringify(failures)!==JSON.stringify(job.breaks))
            throw Error('The seeded page reads '+JSON.stringify(failures)+', not '+JSON.stringify(job.breaks));
          lawBreaks[id]=[...new Set(failures.map(f=>f.law.slice(0,2)))].sort();
          record.failures=[];
        }
        if(!awaitsRow(job)&&!old&&strict.length&&!failures.length&&!required&&!job.lawful){
          record.observationLimit=strictEvidence(frame,strict);
          strictDisagreements++;
        }
        if(world&&frame){
          const observed=JSON.stringify([frame.actions,frame.deliveries,frame.shown,frame.model]);
          if(worlds.has(world)&&worlds.get(world)!==observed)throw Error('Different results for indistinguishable histories '+world);
          worlds.set(world,observed);
        }
        if(hiddenValue&&!strict.some(f=>f.law==='L2'))throw Error('Two separate writes inside the same task were not observed by the fixture');
        if(required){
          record.refused=failures.some(f=>f.law===required);
          if(!record.refused)throw Error('Mutation escaped '+required);
          refusedSeeds++;
        }else if(failures.length&&!job.lawful)broken++;
      }catch(e){
        record={id,r,shape,error:e.message,pageErrors:tabs.get(name)?.errors};
        // A page a loosened classifier admits may not run at all: that is its reading.
        if(job.lawful)lawBreaks[id]=['error: '+e.message.slice(0,120),...(record.pageErrors??[])];else faults++;
      }
      if(results)appendFileSync(results,JSON.stringify(record)+'\n');
      else if(record.error||record.failures.length&&!record.refused)console.error(JSON.stringify({id,error:record.error,failures:record.failures}));
    }
  }finally{await Promise.all([...tabs.values()].map(p=>p.close()));}
}
try{
  await Promise.all(Array.from({length:Number(option('--workers',8))},worker));
  const ordered=record=>Object.fromEntries(Object.keys(record).sort().map(key=>[key,record[key]]));
  if(capture&&!faults)writeFileSync(reference,JSON.stringify(ordered(baseline))+'\n');
  const work=args.includes('--hourly')?await workLaw():undefined;
  const sum=test=>Object.entries(kinds).reduce((n,[kind,count])=>n+(test(kind)?count:0),0);
  console.log(JSON.stringify({work,...(clauses?{lawBreaks}:{}),...(capture?{captured}:{}),sequences:jobs.length,driven:sum(kind=>!kind.endsWith('outside, files')),
    outsideFiles:sum(kind=>kind.includes('outside, files')),outsidePages:ordinary.size,outsidePagesMoved:moved.size,kinds,broken,errors:faults,strictDisagreements,refusedSeeds,restorations,seconds:(performance.now()-start)/1000,browserSeconds:(performance.now()-driving)/1000}));
}finally{
  for(const b of engines.values())await (await b).browser.close();
  for(const p of closers)p.close();
  publisher?.close();
}
process.exitCode=faults||broken?1:0;
