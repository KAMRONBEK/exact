import {test,expect} from 'bun:test';
import {mkdtempSync,mkdirSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady,webPublisher} from './support/browser.mjs';
const root=resolve(import.meta.dir,'../..');

// A virtual clock and frame queue: `advance(at)` runs each due callback in order, `wake(at)`
// runs only the callbacks already due when a late wake arrives, and `frame(at)` presents one frame.
const injected=`addEventListener('error', e => { self.clockError ??= e.error; });
let now=0,serial=0;const queue=new Map(),frames=new Map();globalThis.exactClock={now:()=>now,set:(f,delay)=>{const id=++serial;queue.set(id,{f,at:now+delay});return id;},clear:id=>queue.delete(id)};
globalThis.requestAnimationFrame=f=>{frames.set(++serial,f);return serial;};globalThis.cancelAnimationFrame=id=>frames.delete(id);
globalThis.advance=at=>{for(;;){const next=[...queue].filter(([,x])=>x.at<=at).sort((a,b)=>a[1].at-b[1].at||a[0]-b[0])[0];if(!next)break;now=next[1].at;queue.delete(next[0]);next[1].f();}now=at;};
globalThis.wake=at=>{now=at;for(const [id,x] of [...queue].filter(([,x])=>x.at<=at).sort((a,b)=>a[1].at-b[1].at||a[0]-b[0])){if(queue.delete(id))x.f();}};
globalThis.frame=at=>{advance(at);const due=[...frames.values()];frames.clear();for(const f of due)f(at);};`;

const app=JSON.stringify({name:'timers',id:'com.example.timers',app:{id:'com.example.timers',name:'timers'}});
const page=(def,uses)=>`component App\n  view\n    column\n${uses.map(l=>`      Use(label="${l}")\n`).join('')}\n${def}`;

const cases={
  // Two `every(100)` instances woken late at 450 ms keep the page clock's beat, as inline does.
  wake:[`component Use\n  props\n    label: string\n  state n = 0\n  action tick\n    n = n + 1\n  task beat mount\n    every(100, tick)\n  view\n    text \`\${label} \${n}\` testId=label\n`,
    ['wake(450)','advance(450)','read()','advance(500)','read()'],'["a 4","a 5"]'],
  // A new key re-arms `after(ms)` with the delay the turn wrote, and a delay above the maximum refuses the turn.
  rekey:[`component Use\n  props\n    label: string\n  state key = 0\n  state ms = 100\n  state rings = 0\n  action ring\n    rings = rings + 1\n  action later\n    key = 1\n    ms = 250\n  action never\n    key = 2\n    ms = 4294967296\n  task t key=key\n    after(ms, ring)\n  view\n    column\n      button "later" press=later testId=\`\${label}-later\`\n      button "never" press=never testId=\`\${label}-never\`\n      text \`\${label} \${key} \${rings}\` testId=label\n`,
    ['advance(30)','press("a-later")','advance(60)','press("a-never")','read()','advance(279)','read()','advance(280)','read()'],'["a 1 0","a 1 0","a 1 1"]'],
  // `every(frame)` follows presented frames, and a retired page stops every task.
  frames:[`component Use\n  props\n    label: string\n  state frames = 0\n  state beats = 0\n  action spin\n    frames = frames + 1\n  action beat\n    beats = beats + 1\n  task f mount\n    every(frame, spin)\n  task b mount\n    every(100, beat)\n  view\n    text \`\${label} \${frames} \${beats}\` testId=label\n`,
    ['frame(10)','advance(100)','read()','retire()','advance(500)','frame(510)','read()'],'["a 1 1","a 1 1"]'],
};

const helpers="const a=document.querySelector('[data-testid=a]');globalThis.read=()=>out.push(a.textContent);globalThis.press=id=>document.querySelector(`[data-testid=${id}]`).click();globalThis.retire=()=>{dispatchEvent(new PageTransitionEvent('pagehide'));document.body.remove();};";

async function withClock(check) {
  const dir=mkdtempSync(resolve(tmpdir(),'exact-component-timers-'));let browser,server,html='';
  try{
    const build=(name,source)=>{const at=resolve(dir,name);mkdirSync(at);writeFileSync(resolve(at,'app.json'),app);writeFileSync(resolve(at,'app.contract'),source);
      const out=Bun.spawnSync([webPublisher(process.env.EXACT_BIN),'--static-web','build',at,'--out',resolve(at,'site'),'--json'],{cwd:root,stdout:'pipe',stderr:'pipe'});
      expect(out.exitCode,out.stdout.toString()+out.stderr.toString()).toBe(0);return readFileSync(resolve(at,'site/index.html'),'utf8');};
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response(html,{headers:{'content-type':'text/html'}})});
    browser=await cdpBrowser();
    const run=async(page,steps,id="a")=>{html=page;const {targetId,sessionId}=await browser.page();const call=(m,p)=>browser.cdp.send(m,p,sessionId,100000);
      const evaluate=async expression=>{const r=await call('Runtime.evaluate',{expression:'if(self.clockError) throw self.clockError; '+expression,returnByValue:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
      try{await call('Page.enable');await call('Page.addScriptToEvaluateOnNewDocument',{source:injected});await call('Page.navigate',{url:server.url.href});
        await fixtureReady({evaluate},'component timers',`document.readyState==='complete'&&!!document.querySelector('[data-testid=${id}]')`);
        return await evaluate(`globalThis.out=[];${helpers}${steps.join(';')};JSON.stringify(out)`);
      }finally{await browser.cdp.send('Target.closeTarget',{targetId});}};
    await check(build,run);
  }finally{await browser?.close();server?.stop(true);rmSync(dir,{recursive:true,force:true});}
}

for(const [name,[def,steps,expected]] of Object.entries(cases))test(`shared component tasks match inline execution in Chrome: ${name}`,()=>withClock(async(build,run)=>{
    const shared=build(name+'-shared',page(def,['a','b'])),inline=build(name+'-inline',page(def,['a']));
    expect(shared,name+': two uses share the def').toContain('function _c0(');
    expect(inline,name+': one use inlines the def').not.toContain('function _c0(');
    const traces=[await run(shared,steps),await run(inline,steps)];
    expect(traces[0],name+': shared and inline differ').toBe(traces[1]);
    expect(traces[1],name).toBe(expected);
}),120000);

test('row deadlines follow their mounts in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/row_timers.contract'),'utf8');
  const html=build('rows',source);
  for(const [added,edit,first,both] of [[300,'swap','z','za'],[300,'drop','','a'],[0,'swap','za','za']]){
    const trace=await run(html,[
      "const log=()=>out.push(document.querySelector('[data-testid=log]').textContent)",
      `advance(${added})`,'press("add")','advance(500)',`press("${edit}")`,
      'advance(599)','log()','advance(600)','log()','advance(899)','log()','advance(900)','log()',
    ],'add');
    expect(JSON.parse(trace)).toEqual(['',first,first,both]);
  }
}),120000);

test('a change task runs in each row that stays in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/row_changes.contract'),'utf8');
  const steps=[
    "const read=()=>out.push(['log','a','b'].map(id=>document.querySelector(`[data-testid=${id}]`)?.textContent??'gone').join(' '))",
    'advance(0)','read()','press("swap")','advance(1)','read()','press("pick")','advance(2)','read()',
    'press("leave")','advance(3)','read()',
  ];
  expect(JSON.parse(await run(build('changes',source),steps,'a')))
    .toEqual(['ab stop -','ab stop -','abab - stop','ababb gone -']);
}),120000);

test('change tasks run from the root to the inner rows in Chrome',()=>withClock(async(build,run)=>{
  const source=`component App:
  state selected = 0
  state total = 1
  state ran = ""
  action pick:
    selected = selected + 1
  action clear:
    total = 0
  action first:
    ran = ran + "app "
  action log(name: string):
    ran = ran + name + " "
  task own key=selected:
    change(first)
  view:
    column:
      button "Pick" press=pick testId="pick"
      button "Clear" press=clear testId="clear"
      text ran testId="log"
      text total testId="total"
      for id in ["a", "b"] key=id:
        Outer(id=id, selected=selected, total=total, report=log)

component Outer(id: string, selected: number, total: number, report: action(string)):
  state runs = 0
  action sync:
    runs = runs + 1
    report(id)
  task follow key=selected:
    change(sync)
  view:
    column:
      Inner(id=id + "2", selected=selected / total, report=report)
      text runs testId=id

component Inner(id: string, selected: number, report: action(string)):
  state runs = 0
  action sync:
    runs = runs + 1
    report(id)
  task follow key=selected:
    change(sync)
  view:
    text runs testId=id
`;
  // Each reading of the clock is later than the one before, as in a browser.
  const steps=[
    'let drift=0;const at=exactClock.now;exactClock.now=()=>at()+(drift+=.001)',
    "const read=()=>out.push(document.querySelector('[data-testid=log]').textContent.trim())",
    'advance(1)','read()','press("pick")','advance(2)','read()','press("clear")','advance(3)','read()',
    "out.push(document.querySelector('[data-testid=total]').textContent)",
  ];
  const once='app a a2 b b2';
  expect(JSON.parse(await run(build('nested',source),steps,'a'))).toEqual([once,`${once} ${once}`,`${once} ${once}`,'1']);
}),120000);

test('one wake runs all 200 row turns in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/bells.contract'),'utf8');
  const html=build('bells',source);
  const trace=await run(html,[
    'wake(100)',
    'out.push([...document.querySelectorAll("[data-testid=bell]")].filter(b=>b.textContent==="yes").length)',
  ],'bell');
  expect(JSON.parse(trace)).toEqual([200]);
}),120000);

test('offscreen rows keep their timers with their state in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/bells.contract'),'utf8');
  const list=source.replace('column:', 'list virtualized=true height=144 estimated-item-height=48 testId="port":');
  const rows=[
    list.replace('testId="bell"', 'height=48 testId="bell"'),
    list.replace('        Bell()', '        column height=48:\n          Bell()\n          text "label"'),
  ];
  for(const [i,row] of rows.entries()){
    const html=build('window'+i,row);
    const trace=await run(html,[
      'const box=document.querySelector("[data-testid=port]")','frame(0)','frame(100)',
      'box.scrollTop=3000','box.dispatchEvent(new Event("scroll"))','frame(105)',
      'out.push(box.scrollTop,box.innerText.split("\\n")[0])',
    ],'port');
    expect(JSON.parse(trace)).toEqual([3000,'yes']);
  }
}),120000);

test('the fire limit names the component task and its mounts in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/bells.contract'),'utf8');
  const html=build('many',source
    .replace('      for id in range(200) key=id:\n        Bell()', `      for id in range(1) key=id:
        Bell()
      view id="tip" popover="manual":
        for id in range(5000) key=id:
          Bell()`)
    .replace('(rang ? "yes" : "no")', '"row"'));
  const trace=await run(html,['try { wake(100); } catch(e) { out.push(e.message); }'],'bell');
  expect(JSON.parse(trace)[0]).toMatch(/4096.*Bell\.bell.*5001 mounted instances/);
}),120000);

test('a keyed card owns its hint deadline in Chrome',()=>withClock(async(build,run)=>{
  const source=readFileSync(resolve(root,'contract/cli/tests/compiled_components/keyed_card.contract'),'utf8');
  const html=build('card',source);
  const trace=await run(html,[
    "const hint=()=>out.push(document.querySelector('[data-testid=hint]').textContent)",
    'advance(1000)','press("switch")',
    'advance(2000)','press("switch")',
    'advance(3000)','hint()','press("edit")','hint()',
    'advance(4000)','press("invalid")','hint()',
    'advance(4999)','hint()',
    'advance(5000)','hint()','press("switch")','hint()',
    'advance(8000)','hint()',
  ],'hint');
  expect(JSON.parse(trace)).toEqual([
    'first Hidden','second Hidden','second Hidden','second Hidden',
    'second A','second Hidden','second B',
  ]);
}),120000);

// The first script of a page rendered for each request keeps a row until one of its inputs changes.
// The inputs of a shared component's rows include the props, actions and children it receives.
const requested=`routes nav:
  home "/" render=build
  item "/item/:id" render=request
component App:
  state n = 0
  state got = ""
  action add:
    n = n + 1
  action pick(value: string):
    got = \`\${got}\${value};\`
  view:
    column:
      link "Home" href="/"
      button "Add" press=add testId="add"
      text got testId="got"
      if top(nav).name == "item":
        text top(nav).params.id
        Rows(value=\`\${n}\`, pick=pick)
        Rows(value="x", pick=pick)
        for value in [\`v\${n}\`] key=0:
          Choose(pick=pick(value))
        Choose(pick=pick("fixed"))
        for name in ["c", "d"] key=name:
          Framed():
            text \`\${name}\${n}\` testId="shown"
        Framed():
          text "e" testId="shown"
component Rows(value: string, pick: action(string)):
  view:
    column:
      for row in ["a", "b"] key=row:
        button \`\${row}\${value}\` press=pick(\`\${row}\${value}\`) testId="shown"
component Choose(pick: action):
  view:
    button "Choose" press=pick testId="choose"
component Framed:
  slot
  view:
    column:
      children
`;

for(const mode of ['release','development'])test(`shared components on a ${mode} page rendered for each request follow their caller`,async()=>{
  const dir=mkdtempSync(resolve(tmpdir(),'exact-component-request-')),site=resolve(dir,'site');let browser,server;
  try{
    writeFileSync(resolve(dir,'app.json'),app);writeFileSync(resolve(dir,'app.contract'),requested);
    const out=Bun.spawnSync([webPublisher(process.env.EXACT_BIN),'--static-web','build',dir,'--out',site,'--json',...(mode==='development'?['--dev']:[])],{cwd:root,stdout:'pipe',stderr:'pipe'});
    expect(out.exitCode,out.stdout.toString()+out.stderr.toString()).toBe(0);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:request=>{const {pathname}=new URL(request.url);
      return new Response(Bun.file(resolve(site,pathname==='/item/q'?'routes/1.html':pathname.slice(1))));}});
    browser=await cdpBrowser();
    const {sessionId}=await browser.page(),call=(m,p)=>browser.cdp.send(m,p,sessionId);
    const evaluate=async expression=>{const r=await call('Runtime.evaluate',{expression,returnByValue:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value;};
    const read=()=>evaluate(`['shown','got'].map(id=>[...document.querySelectorAll('[data-testid='+id+']')].map(node=>node.textContent).join(' '))`);
    const press=(id,index=0)=>evaluate(`document.querySelectorAll('[data-testid=${id}]')[${index}].click()`);
    await call('Page.enable');await call('Page.navigate',{url:new URL('/item/q',server.url).href});
    await fixtureReady({evaluate},'requested page',"document.readyState==='complete'&&!!document.querySelector('[data-testid=add]')");
    expect(await read()).toEqual(['a0 b0 ax bx c0 d0 e','']);
    await press('add');
    expect(await read()).toEqual(['a1 b1 ax bx c1 d1 e','']);
    await press('add');await press('shown',1);await press('shown',2);
    await press('choose');await press('choose',1);
    expect(await read()).toEqual(['a2 b2 ax bx c2 d2 e','b2;ax;v2;fixed;']);
  }finally{await browser?.close();server?.stop(true);rmSync(dir,{recursive:true,force:true});}
},120000);
