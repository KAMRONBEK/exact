import {expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage, until, webPublisher} from './support/browser.mjs';

const source=(tag,{routed=false}={})=>`${routed?'routes nav:\n  tab start "/"\n\n':''}decoration base color="#227799" background-color="#ffee88"
decoration mention color="light-dark(#d52052, #ff85ad)"
decoration tag background-color="currentcolor" color="#0000ff" text-decoration-line="underline"
decoration strike text-decoration-line="underline line-through"
component App:
  state note = "hi @sam 🌊"
  state shown = true
  state all = false
  derive at = note.indexOf("@")
  derive start = at < 0 ? note.length : at
  derive space = note.slice(start).indexOf(" ")
  derive end = space < 0 ? note.length : start + space
  derive mention = TextDecorationSpan(name="mention", start=start, end=end)
  derive layered = [TextDecorationSpan(name="base", start=0, end=6), mention, TextDecorationSpan(name="tag", start=5, end=99), TextDecorationSpan(name="strike", start=1, end=2), TextDecorationSpan(name="unknown", start=0, end=9)]
  action typed(value: string):
    note = value.replaceAll("!", "")
  action layer:
    all = true
  action show(value: bool):
    shown = value
  view:
    column:
      if shown:
        ${tag} value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=all ? layered : [mention])
      text note testId="out"
      button "Layer" press=layer
      button "Hide" press=show(false)
      button "Show" press=show(true)
`;

/** Build `contract`, open it, and pass the page and its field to \`run\`. */
async function open(contract,run,{app,engine,...options}={}){
  const browser=await suiteBrowser(engine);
  const dir=mkdtempSync(join(tmpdir(),'exact-decorations-'));
  try{
    writeFileSync(join(dir,'app.json'),JSON.stringify({name:'Note',app:{name:'Note',id:'dev.exact.note'},...app}));
    writeFileSync(join(dir,'app.contract'),contract);
    const errors=[];
    const page=await publishedPage(dir,join(dir,'site'),browser,options);
    page.on('pageerror',error=>errors.push(error.message));
    await run(page,page.getByLabel('Note'));
    expect(errors).toEqual([]);
  }finally{
    await browser.close();
    rmSync(dir,{recursive:true,force:true});
  }
}

/** Each painted run of the field: its text, and the declarations of the highlights over it. */
const painted=field=>field.evaluate(n=>{
  const rules={};
  for(const sheet of document.styleSheets)for(const rule of sheet.cssRules){
    const name=/^::highlight\((.*)\)$/.exec(rule.selectorText)?.[1];
    if(name)rules[name]=rule.style.cssText;
  }
  const runs=[];
  for(const [name,marks] of CSS.highlights)for(const mark of marks)
    if(mark.field===n)runs.push([mark.startOffset,mark.endOffset,rules[name],mark]);
  return runs.sort((a,b)=>a[0]-b[0]||a[1]-b[1]||(a[2]<b[2]?-1:1))
    .map(([from,to,css,mark])=>[n._styled?String(mark):n.value.slice(from,to),css]);
});
const PINK='color: light-dark(rgb(213, 32, 82), rgb(255, 133, 173));';
const caret=field=>field.evaluate(n=>[n.selectionStart,n.selectionEnd]);

for(const [tag,options] of [['input'],['textarea'],['textarea',{routed:true}],['input',{dev:true}]].map(([tag,o={}])=>[tag,o])){
  test(`a ${tag} paints its ranges ${JSON.stringify(options)}`,()=>open(source(tag,options),async(page,field)=>{
    await until(async()=>(await painted(field)).length,'paint before the first gesture');
    expect(await painted(field)).toEqual([['@sam',PINK]]);
    await field.focus();
    await field.evaluate(n=>n.setSelectionRange(7,7));
    await page.keyboard.type('uel');
    expect(await field.inputValue()).toBe('hi @samuel 🌊');
    expect(await painted(field)).toEqual([['@samuel',PINK]]);
    expect(await caret(field)).toEqual([10,10]);

    // The app refuses this edit, so its state and its record stay as they were.
    await page.keyboard.type('!');
    expect(await field.inputValue()).toBe('hi @samuel 🌊');
    expect(await painted(field)).toEqual([['@samuel',PINK]]);
    expect(await caret(field)).toEqual([10,10]);

    await field.press('Home');
    await page.keyboard.type('o ');
    expect(await painted(field)).toEqual([['@samuel',PINK]]);
    await field.press('ControlOrMeta+z');
    expect(await field.inputValue()).toBe('hi @samuel 🌊');
    expect(await painted(field)).toEqual([['@samuel',PINK]]);
    expect(await page.getByTestId('out').textContent()).toBe('hi @samuel 🌊');
  },{flags:options.dev?['--dev']:[]}),30000);
}

test('a later span wins each colour, and lines add up',()=>open(source('input'),async(page,field)=>{
  await page.getByRole('button',{name:'Layer'}).click();
  const blue='rgb(0, 0, 255);';
  const expected=[
    ['hi ','color: rgb(34, 119, 153);'],
    ['hi @s','background-color: rgb(255, 238, 136);'],
    ['i','text-decoration-line: line-through;'],
    ['i','text-decoration-line: underline;'],
    ['@s',PINK],
    ['am 🌊','background-color: '+blue],
    ['am 🌊','color: '+blue],
    ['am 🌊','text-decoration-line: underline;'],
  ];
  expect(await painted(field)).toEqual(expected);
}),30000);

test('the ranges of a removed field go when another is painted',()=>open(source('input'),async(page,field)=>{
  const marks=()=>page.evaluate(()=>[...CSS.highlights.values()].reduce((n,marks)=>n+marks.size,0));
  await until(marks,'paint');
  for(const name of ['Hide','Show'])await page.getByRole('button',{name}).click();
  await field.waitFor();
  expect(await painted(field)).toEqual([['@sam',PINK]]);
  expect(await marks()).toBe(1);
}),30000);

test('a field on a page that a link opens is painted',()=>open(`routes nav:
  tab start "/"
  tab write "/write"

decoration mention color="#d52052"
component App:
  state note = "hi @sam"
  action typed(value: string):
    note = value
  view:
    column:
      link "Write" href="/write"
      if top(nav).name == "start":
        text "Start" testId="start"
      if top(nav).name == "write":
        textarea value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name="mention", start=3, end=7)])
`,async(page,field)=>{
  await page.getByRole('link',{name:'Write'}).click();
  await field.waitFor();
  await until(async()=>(await painted(field)).length,'paint');
  expect(await painted(field)).toEqual([['@sam','color: rgb(213, 32, 82);']]);
  await field.press('End');
  await page.keyboard.type('!');
  expect(await painted(field)).toEqual([['@sam','color: rgb(213, 32, 82);']]);
}),30000);

test('each row of a list paints its own field',()=>open(`decoration mention color="#d52052"
type Line = {id: number, text: string}
component App:
  state lines: Line[] = [Line(id=1, text="a @b"), Line(id=2, text="@cd"), Line(id=3, text="none")]
  action typed(id: number, value: string):
    lines = lines.map((line) => line.id == id ? Line(id=id, text=value) : line)
  action drop:
    lines = lines.slice(1)
  view:
    column:
      for line in lines key=line.id:
        input value=line.text input=typed(line.id) aria-label=\`Line \${line.id}\` decorations=TextDecorations(value=line.text, spans=[TextDecorationSpan(name="mention", start=line.text.indexOf("@") < 0 ? 99 : line.text.indexOf("@"), end=line.text.length)])
      button "Drop" press=drop
`,async page=>{
  const texts=async id=>(await painted(page.getByLabel('Line '+id))).map(([run])=>run);
  await until(async()=>(await texts(1)).length,'paint');
  expect(await Promise.all([1,2,3].map(texts))).toEqual([['@b'],['@cd'],[]]);
  await page.getByLabel('Line 3').press('End');
  await page.keyboard.type(' @x');
  await page.getByRole('button',{name:'Drop'}).click();
  expect(await Promise.all([2,3].map(texts))).toEqual([['@cd'],['@x']]);
}),30000);

test('a check names what a host cannot paint',()=>{
  const dir=mkdtempSync(join(tmpdir(),'exact-decorations-'));
  const check=(host,contract)=>{
    writeFileSync(join(dir,'app.contract'),contract);
    const {exitCode,stdout}=Bun.spawnSync([webPublisher(process.env.EXACT_BIN),'check',host,'--json'],{cwd:dir});
    return exitCode===0?'':stdout.toString();
  };
  try{
    writeFileSync(join(dir,'app.json'),JSON.stringify({name:'Note',app:{name:'Note',id:'dev.exact.note'}}));
    const [input,area]=['input','textarea'].map(tag=>source(tag));
    const hosts=['web','android','ios','macos','linux','windows'];
    for(const host of hosts)for(const field of [input,area])expect(check(host,field)).toBe('');
    for(const host of ['web','android'])for(const [from,to,why] of [
      [' input=typed','',/`value` and an `input` handler/],
      ['color="#227799"','text-shadow="1px 1px #fff"',/text-shadow/],
      ['background-color="currentcolor" color="#0000ff"','background-color="currentcolor"',/explicit `color`/],
    ])expect(check(host,input.replace(from,to))).toMatch(why);
    expect(check('web',input.replace(' aria-label',' type="password" aria-label'))).toMatch(/`text`, `search`/);
    const chip=(field,radius)=>field.replace('decoration base',`decoration base border-radius=${radius}`);
    for(const host of ['ios','macos']){
      for(const radius of ['6','"2.5px"','0','" 0 "'])expect(check(host,chip(area,radius))).toBe('');
      for(const radius of ['-1','"20%"','"1em"','"2px 4px"','"1e39px"'])
        expect(check(host,chip(area,radius))).toMatch(/border-radius/);
      expect(check(host,chip(input,'6'))).toMatch(/textarea/);
    }
    for(const host of ['web','android','linux','windows'])
      expect(check(host,chip(area,'6'))).toMatch(/Remove `border-radius`/);
    const italic=area.replace('decoration mention','decoration comment font-style="italic"')
      .replace('name="mention"','name="comment"');
    for(const host of hosts)expect(check(host,italic)).toBe('');
    expect(check('web',italic.replace('textarea value','input value'))).toMatch(/An `input` has one font/);
    const label=area.replace('textarea value=note input=typed aria-label="Note"','text note');
    for(const host of ['web','ios','macos'])expect(check(host,label)).toBe('');
    for(const host of ['android','linux','windows'])expect(check(host,label)).toMatch(/`decorations`/);
    expect(check('web',label.replace('decoration mention','decoration mention font-weight=700')))
      .toMatch(/Remove `font-weight`/);
    expect(check('ios',label.replace('text note decorations=', 'text:\n          text note decorations=')))
      .toMatch(/outside an inline run/);
    const unset=code(SOURCE,{style:'font-style="unset"'});
    for(const [host,contract] of [['web',unset.replace('textarea id','input id')],['ios',unset]])
      expect(check(host,contract)).toBe('');
  }finally{rmSync(dir,{recursive:true,force:true});}
},30000);

const small=({declares='decoration mention color="#d52052"',before='',record='value=note',spans='[TextDecorationSpan(name="mention", start=3, end=7)]'}={})=>`${declares}
component App:
  state note = "hi @sam"
  action typed(value: string):
    note = value
  action replace:
    note = "oh, @kim"
  view:
    column:
${before}
      input value=note input=typed aria-label="Note" decorations=TextDecorations(${record}, spans=${spans})
      button "Replace" press=replace
`;

test('a decoration takes the colours of the theme and of a profile',()=>open(small({declares:`theme:
  ink="light-dark(#112233, #ddeeff)"
color-profile --press src="assets/press.icc"
decoration mention color="ink" background-color="color(--press 1 0 0)"`}),async(page,field)=>{
  await until(async()=>(await painted(field)).length,'paint');
  expect((await painted(field)).at(-1)).toEqual(['@sam','color: light-dark(rgb(17, 34, 51), rgb(221, 238, 255));']);
  // Chromium does not draw profile colours, so read the rule itself.
  expect(await page.content()).toContain('{background-color:color(--press 1 0 0)}');
}),30000);

test('a page whose only colour pair is in a decoration follows the dark scheme',()=>open(small({declares:'decoration mention color="light-dark(#d52052, #ff85ad)"'}),async page=>{
  expect(await page.evaluate(()=>getComputedStyle(document.documentElement).colorScheme)).toBe('light dark');
}),30000);

test('a long page paints its field as it opens',()=>open(small({before:Array.from({length:80},(_,i)=>`      text "Line ${i}"`).join('\n')}),async(page,field)=>{
  await until(async()=>(await painted(field)).length,'paint before the first gesture');
  expect(await painted(field)).toEqual([['@sam','color: rgb(213, 32, 82);']]);
}),30000);

test('the ranges of a text that the app replaces are the ones it computed',()=>open(small({spans:'[TextDecorationSpan(name="mention", start=note.indexOf("@"), end=note.length)]'}),async(page,field)=>{
  await until(async()=>(await painted(field)).length,'paint');
  await page.getByRole('button',{name:'Replace'}).click();
  expect(await field.inputValue()).toBe('oh, @kim');
  expect((await painted(field)).map(([run])=>run)).toEqual(['@kim']);
}),30000);

test('a range keeps whole characters when a neighbour shares half of one',()=>open(small({record:'value="😎😀 hi"',spans:'[TextDecorationSpan(name="mention", start=2, end=4)]'}),async(page,field)=>{
  // Text at the start of a range joins it.
  for(const [text,run] of [['😎😀 hi','😀'],['😀 hi','😀'],['😎😎😀 hi','😎😀'],['x😎😀 hi','😀']]){
    await field.fill(text);
    expect((await painted(field)).map(([run])=>run)).toEqual([run]);
  }
}),30000);

// A plain field beside the decorated one gets the same keys.
const code=(draft,{style='font-style="italic"',field='',name='comment',extra=''}={})=>`decoration comment color="#15803d" ${style}
component App:
  state draft = ${JSON.stringify(draft)}
  state plain = ${JSON.stringify(draft)}
  derive at = draft.indexOf("//")
  derive start = at < 0 ? draft.length : at
  derive line = draft.slice(start).indexOf("\\n")
  derive end = line < 0 ? draft.length : start + line
  action edit(value: string):
    draft = value
  action other(value: string):
    plain = value
  action insert:
    setRangeText("note", "/* new */")
  state size = 4
  state grows = false
  action resize(rows: number):
    size = rows
  action grow:
    grows = true
  view:
    column:
      ${extra}
      textarea id="note" value=draft input=edit decorations=TextDecorations(value=draft, spans=[TextDecorationSpan(name="${name}", start=start, end=end)]) aria-label="Note" ${field}
      textarea value=plain input=other aria-label="Plain" ${field}
      text draft testId="out"
      button "Insert" press=insert
      button "More" press=resize(6)
      button "None" press=resize(0)
      button "Grow" press=grow
`;
const SOURCE='let x = 1;\n// note\n\nreturn x;';
/** The value of a field, and its selection. */
const state=field=>field.evaluate(n=>[n.value,n.selectionStart,n.selectionEnd]);
/** The text of each run that a font changes. */
const slanted=field=>field.evaluate(n=>[...n.querySelectorAll('span')]
  .filter(span=>getComputedStyle(span).fontStyle==='italic').map(span=>span.textContent));

test('a highlight finds both ends without copying later runs',()=>open(code('a // 🌊\nb'),async(page,field)=>{
  expect(await field.evaluate(n=>{
    const slice=Array.prototype.slice;
    let copied=0;
    Array.prototype.slice=function(...args){
      const part=slice.apply(this,args);
      copied+=part.length;
      return part;
    };
    try{return [String(n.createValueRange(2,7)),copied];}
    finally{Array.prototype.slice=slice;}
  })).toEqual(['// 🌊',0]);
}),30000);

// Send the same keys to the plain and styled fields and compare the value and selection after each.
function compareEdits(page,field){
  const plain=page.getByLabel('Plain');
  return async(at,steps)=>{
    const seen=[];
    for(const n of [plain,field]){
      const states=[];
      await n.focus();
      await n.evaluate((n,[from,to])=>n.setSelectionRange(from,to),[at,at].flat().slice(0,2));
      for(const step of steps){
        if(step.startsWith('+'))await page.keyboard.type(step.slice(1));
        else await n.press(step);
        states.push([step,...await state(n)]);
      }
      seen.push(states);
    }
    expect(seen[1]).toEqual(seen[0]);
    expect(await page.getByTestId('out').textContent()).toBe(await field.evaluate(n=>n.value));
  };
}

const undo='ControlOrMeta+z',redo='ControlOrMeta+Shift+z',slash=SOURCE.indexOf('//'),end=slash+7;
if(process.platform==='darwin'){
  test.each(['chromium','firefox','webkit'])('%s: deletion across lines and Undo agree with the plain field',engine=>
    open(code(SOURCE),async(page,field)=>{
      const both=compareEdits(page,field);
      expect(await slanted(field)).toEqual(['// note']);
      await both(slash,['Alt+Backspace',undo]);
      await both(slash-1,['Alt+Delete',undo]);
      await both(end,['Alt+Delete',undo]);
      await both(end+2,['Alt+Backspace',undo]);
      await both(slash,['Meta+Backspace',undo]);
    },{engine}),30000);
}

test('italic ranges edit as the plain field does',()=>open(code(SOURCE,{field:'font-family="monospace"'}),async(page,field)=>{
  const both=compareEdits(page,field);
  const box=async name=>{const {width,height}=await page.getByLabel(name).boundingBox();return [width,height];};
  expect(await box('Note')).toEqual(await box('Plain'));
  expect(await slanted(field)).toEqual(['// note']);
  expect(await painted(field)).toEqual([['// note','color: rgb(21, 128, 61);']]);
  // Inside the comment, before it and after it.
  await both(slash+4,['+ab',undo]);
  await both(slash+3,['+a ','Shift+ArrowRight','+qu',undo,redo,undo,undo]);
  await both(slash,['+ab',undo]);
  await both(end,['+ab']);
  expect(await slanted(field)).toEqual(['// noteab']);
  await both(end+2,[undo,redo,undo]);
  expect(await slanted(field)).toEqual(['// note']);
  await both(slash+2,['Enter',undo,'+x',undo]);
  await both(slash+4,['Backspace',undo,'Delete',undo]);
  await both(slash,['Backspace',undo,'Delete',undo]);
  await both(end,['Delete',undo]);
  await both(end+1,['ArrowUp','Home','ArrowLeft','Shift+ArrowRight','Shift+ArrowRight','ArrowDown','End','ArrowRight','ArrowRight']);
  await both([slash-3,slash+3],['+y',undo]);
  await both(SOURCE.length,['Enter','Enter','+z','Backspace','Backspace']);
  await both(0,['ControlOrMeta+a','Backspace']);
  expect(await slanted(field)).toEqual([]);
  await both(0,['+a // b','Enter','+c']);
  expect(await slanted(field)).toEqual(['// b']);
}),60000);

test('two fields keep their colour when a highlight loses its field',()=>open(
  code('// red',{extra:`if !grows:
        textarea value=plain input=other aria-label="Other" decorations=TextDecorations(value=plain, spans=[TextDecorationSpan(name="comment", start=3, end=6)])`}),async(page,field)=>{
    const runs=()=>page.evaluate(()=>[...CSS.highlights.values()].flatMap(h=>[...h].map(String)).sort());
    await field.focus();
    expect(await runs()).toEqual(['// red','red']);
    await field.evaluate(n=>{
      n.setSelectionRange(6,6);
      // WebKit can return a fresh wrapper for the same Range after collection.
      for(const h of CSS.highlights.values())for(const r of h)delete r.field;
    });
    await page.keyboard.type('!');
    expect(await page.getByTestId('out').textContent()).toBe('// red!');
    expect(await runs()).toEqual(['// red!','red']);
    await page.getByRole('button',{name:'Grow'}).click();
    await field.press('x');
    expect(await runs()).toEqual(['// red!x']);
  }),30000);

test('a field with italic ranges has the size of the plain field',async()=>{
  for(const [field,buttons] of [
    ['rows=size',['More','None']],
    ['field-sizing="fixed" rows=3 width="200px"',[]],
    ['field-sizing=(grows ? "content" : "fixed")',['Grow']],
    ['rows=size height=(grows ? "70px" : "auto")',['More','Grow']],
  ])await open(code(SOURCE+'\n1\n2\n3',{field}),async(page,note)=>{
    const plain=page.getByLabel('Plain'),seen=[];
    const size=async field=>{const {width,height}=await field.boundingBox();return [width,height];};
    const same=async()=>{seen.push((await size(plain))[1]);expect(await size(note)).toEqual(await size(plain));};
    await same();
    for(const name of buttons){
      await page.getByRole('button',{name}).click();
      await until(async()=>(await size(plain))[1]!==seen.at(-1),'new size');
      await same();
    }
  });
},60000);

test('an edit leaves the style of the field alone',()=>open(
  code(SOURCE,{field:'rows=size width=(grows ? "300px" : "200px")'}),async(page,field)=>{
    await field.evaluate(n=>{
      window.writes=0;
      new MutationObserver(records=>{writes+=records.length;}).observe(n,{attributeFilter:['style']});
    });
    await field.focus();
    await page.keyboard.type('abc');
    expect(await page.getByTestId('out').textContent()).toContain('abc');
    expect(await page.evaluate(()=>writes)).toBe(0);
  }),30000);

test('an edit keeps the elements of the other lines',()=>open(code(SOURCE),async(page,field)=>{
  const lines=()=>field.evaluate(n=>[...n.children].map(line=>line===window.lines?.[0]||line===window.lines?.at(-1)));
  await field.evaluate(n=>{window.lines=[...n.children];n.focus();n.setSelectionRange(14,14);});
  await page.keyboard.press('Enter');
  expect(await lines()).toEqual([true,false,false,false,true]);
}),30000);

test('a page with live Markdown draws italic ranges too',()=>open(
  code(SOURCE,{extra:'text draft markup="markdown" testId="doc"'}),async(page,field)=>{
    expect(await slanted(field)).toEqual(['// note']);
    await field.fill('**b** // c');
    await page.getByTestId('doc').getByText('b',{exact:true}).waitFor();
    expect(await slanted(field)).toEqual(['// c']);
  },{app:{web_live_markdown:true}}),30000);

test('an action writes past `maxlength`, as in the plain field',()=>open(code(SOURCE,{field:'maxlength=30'}),async(page,field)=>{
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(0,0));
  await page.getByRole('button',{name:'Insert'}).evaluate(n=>n.click());
  await page.getByTestId('out').filter({hasText:'new'}).waitFor();
  expect(await field.evaluate(n=>n.value)).toBe('/* new */'+SOURCE);
  // The limit still holds for the person.
  await page.keyboard.type('x');
  expect(await field.evaluate(n=>n.value)).toBe('/* new */'+SOURCE);
}),30000);

test('an action writes into a field with italic ranges',()=>open(code(SOURCE),async(page,field)=>{
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(0,3));
  await page.getByRole('button',{name:'Insert'}).evaluate(n=>n.click());
  const text='/* new */'+SOURCE.slice(3);
  await page.getByTestId('out').filter({hasText:'new'}).waitFor();
  expect(await field.evaluate(n=>n.value)).toBe(text);
  expect(await page.getByTestId('out').textContent()).toBe(text);
  expect(await slanted(field)).toEqual(['// note']);
  // The app's text is one step.
  await field.press('ControlOrMeta+z');
  expect(await state(field)).toEqual([SOURCE,0,3]);
  await field.press('ControlOrMeta+Shift+z');
  expect(await field.evaluate(n=>n.value)).toBe(text);
  expect(await page.getByTestId('out').textContent()).toBe(text);
}),30000);

test('a composition crosses the start of an italic range',()=>open(code(SOURCE),async(page,field)=>{
  const input=await page.context().newCDPSession(page),slash=SOURCE.indexOf('//'),seen=[];
  const compose=text=>input.send('Input.imeSetComposition',{text,selectionStart:text.length,selectionEnd:text.length});
  for(const n of [page.getByLabel('Plain'),field]){
    const states=[];
    for(const [from,to] of [[slash-2,slash+3],[slash,slash]]){
      await n.focus();
      await n.evaluate((n,[from,to])=>n.setSelectionRange(from,to),[from,to]);
      for(const text of ['に','にほ','にほん']){
        await compose(text);
        states.push(await state(n));
      }
      await input.send('Input.insertText',{text:'日本'});
      states.push(await state(n));
      await n.press('ControlOrMeta+z');
      const [value,...selection]=await state(n);
      states.push(value);
      // Chromium leaves another selection in a `textarea`.
      if(n===field)expect(selection).toEqual([from,to]);
    }
    seen.push(states);
  }
  expect(seen[1]).toEqual(seen[0]);
  expect(await page.getByTestId('out').textContent()).toBe(SOURCE);
  expect(await slanted(field)).toEqual(['// note']);
  expect((await painted(field)).map(([run])=>run)).toEqual(['// note']);
}),30000);

test('copy and cut give the plain source of italic ranges',()=>open(code(SOURCE),async(page,field)=>{
  await field.focus();
  for(const type of ['copy','cut']){
    await field.evaluate(n=>n.setSelectionRange(4,n.value.length-2));
    expect(await field.evaluate((n,type)=>{
      const event=new ClipboardEvent(type,{bubbles:true,cancelable:true,clipboardData:new DataTransfer()});
      n.dispatchEvent(event);
      return [event.defaultPrevented,event.clipboardData.types.join(),event.clipboardData.getData('text/plain')];
    },type)).toEqual([true,'text/plain',SOURCE.slice(4,-2)]);
  }
  expect(await page.getByTestId('out').textContent()).toBe('let x;');
}),30000);

const LONG='Words // '+'ill '.repeat(120);
test('the caret stands at the letters of a line that a bold range wraps',()=>open(
  code(LONG,{style:'font-weight=700',field:'width="250px" font-size="16px" field-sizing="content"'}),async(page,field)=>{
    const lines=n=>n.scrollHeight;
    expect(await field.evaluate(lines)).toBeGreaterThan(await page.getByLabel('Plain').evaluate(lines));
    const last=LONG.length-2;
    // A press on the left of a letter puts the caret there.
    for(const at of [8,last-3,last]){
      const [x,y]=await field.evaluate((n,at)=>{
        const {left,top,bottom}=n.createValueRange(at,at+1).getBoundingClientRect();
        return [left+1,(top+bottom)/2];
      },at);
      await page.mouse.click(x,y);
      expect((await state(field)).slice(1)).toEqual([at,at]);
    }
    const drawn=await field.evaluate(n=>{
      const caret=getSelection().getRangeAt(0).getBoundingClientRect(),first=n.createValueRange(0,1).getBoundingClientRect();
      return caret.top>first.top;
    });
    expect(drawn).toBe(true);
  }),30000);

test('a field with italic ranges scrolls to the caret as a person types',()=>open(code(SOURCE),async(page,field)=>{
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(n.value.length,n.value.length));
  for(let i=0;i<12;i++)await page.keyboard.press('Enter');
  await page.keyboard.type('end');
  const seen=()=>field.evaluate(n=>{
    const box=n.getBoundingClientRect(),caret=getSelection().getRangeAt(0).getBoundingClientRect();
    return caret.top>=box.top&&caret.bottom<=box.bottom;
  });
  expect(await seen()).toBe(true);
  await field.press('ControlOrMeta+Home');
  await page.keyboard.type('x');
  expect(await seen()).toBe(true);
}),30000);

for(const style of ['text-decoration-line="underline"','font-style="unset" font-weight="unset"'])
  test('only a field whose decorations change its letters leaves the `textarea`: '+style,()=>open(
    code(SOURCE,{style}),async(page,field)=>{
      expect(await field.evaluate(n=>n.localName)).toBe('textarea');
      expect(await page.content()).not.toContain('styledEditor');
    }),30000);

test('a browser without a plain text editor keeps the `textarea`',()=>open(code(SOURCE),async(page,field)=>{
  expect(await field.evaluate(n=>n.localName)).toBe('textarea');
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(n.value.length,n.value.length));
  await page.keyboard.type('!');
  expect(await page.getByTestId('out').textContent()).toBe(SOURCE+'!');
},{init:()=>Object.defineProperty(HTMLElement.prototype,'contentEditable',{get:()=>'inherit'})}),30000);

// The cases of `kernel/schema/src/decorations.rs`.
test('ranges of an earlier text follow the change to the current one',()=>open(`decoration mention color="#d52052"
component App:
  state note = "😀@usera end"
  action typed(value: string):
    note = value
  view:
    input value=note input=typed aria-label="Note" decorations=TextDecorations(value="😀@usera end", spans=[TextDecorationSpan(name="mention", start=2, end=8)])
`,async(page,field)=>{
  for(const [text,run] of [['x😀@usera end','@usera'],['😀@usera end!','@usera'],['😀@usXera end','@usXera'],['😀@u end','@u'],['😀 end'],['']]){
    await field.fill(text);
    expect((await painted(field)).map(([run])=>run)).toEqual(run?[run]:[]);
  }
}),30000);

test('a composition keeps its text, its caret and the paint',()=>open(source('textarea'),async(page,field)=>{
  await until(async()=>(await painted(field)).length,'paint');
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(0,0));
  const input=await page.context().newCDPSession(page);
  const compose=text=>input.send('Input.imeSetComposition',{text,selectionStart:text.length,selectionEnd:text.length});
  await compose('に');
  await compose('にほ');
  expect(await field.inputValue()).toBe('にほhi @sam 🌊');
  expect(await painted(field)).toEqual([['@sam',PINK]]);
  expect(await caret(field)).toEqual([2,2]);
  await input.send('Input.insertText',{text:'日本'});
  expect(await field.inputValue()).toBe('日本hi @sam 🌊');
  expect(await page.getByTestId('out').textContent()).toBe('日本hi @sam 🌊');
  expect(await painted(field)).toEqual([['@sam',PINK]]);
}),30000);

test('a browser without ranges in fields shows an ordinary field',()=>open(source('input'),async(page,field)=>{
  await field.focus();
  await field.press('End');
  await page.keyboard.type('ok');
  expect(await page.getByTestId('out').textContent()).toBe('hi @sam 🌊ok');
  expect(await page.evaluate(()=>CSS.highlights.size)).toBe(0);
},{init:()=>{for(const kind of [HTMLInputElement,HTMLTextAreaElement])delete kind.prototype.createValueRange;}}),30000);

test('text highlights cross Markdown runs and clear without replacing the selection',()=>open(`decoration found background-color="#ffe08a"
component App:
  state showing = true
  derive line = "🌊 The quick brown fox"
  derive mark = TextDecorationSpan(name="found", start=7, end=12)
  derive paint = TextDecorations(value=line, spans=showing ? [mark] : [])
  action clear:
    showing = false
  view:
    column:
      text line text-transform="uppercase" decorations=paint
      text "🌊 The **qui**ck brown fox" user-select="text" markup="markdown" decorations=paint
      button "Clear" press=clear
`,async page=>{
  const marks=()=>page.evaluate(()=>[...CSS.highlights.values()].flatMap(set=>[...set].map(String)));
  expect(await marks()).toEqual(['quick','quick']);
  await page.evaluate(()=>{
    const ranges=[...CSS.highlights.values()].flatMap(set=>[...set]);
    const selection=getSelection();
    selection.removeAllRanges();
    selection.addRange(ranges.find(r=>r.startContainer!==r.endContainer).cloneRange());
    document.querySelector('button').click();
  });
  await until(async()=>!(await marks()).length,'clear both highlights');
  expect(await page.evaluate(()=>getSelection().toString())).toBe('quick');
}));

const matchLine='text "The quick brown fox" decorations=TextDecorations(value="The quick brown fox", spans=[TextDecorationSpan(name="found", start=4, end=9)])';
async function checkFirstPaint(page){
  expect(await page.evaluate(()=>[...CSS.highlights.values()].flatMap(h=>[...h].map(String)))).toEqual(['quick']);
}

test('text highlights appear before input on a large page',()=>open(`decoration found background-color="#ffe08a"
component App:
  view:
    column:
      ${matchLine}
${'      text "Row"\n'.repeat(48)}`,checkFirstPaint));

test('text highlights appear before input on a split route',()=>open(`routes nav:
  home "/"
  more "/more"
  notfound render=build
decoration found background-color="#ffe08a"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        ${matchLine}
        link "More" href="/more"
      if top(nav).name == "more":
        link "Home" href="/"
        text "${'more '.repeat(250)}"
`,checkFirstPaint));

test('a page with labels keeps other highlights when a field range loses its owner',()=>open(
  source('input').replace('text note testId="out"',`text note decorations=TextDecorations(value=note, spans=[mention])
      textarea value=note input=typed aria-label="Other" decorations=TextDecorations(value=note, spans=[mention])`),async page=>{
    const counts=await page.evaluate(()=>{
      const marks=()=>[...CSS.highlights.values()].flatMap(h=>[...h]);
      const before=marks();
      for(const r of before)delete r.field;
      document.querySelector('textarea').dispatchEvent(new Event('focusout'));
      const after=marks();
      return [before.length,after.length,after.filter(r=>before.includes(r)).length];
    });
    expect(counts).toEqual([3,3,2]);
  }));
