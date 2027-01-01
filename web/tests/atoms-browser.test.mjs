import {expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {site} from './adoption/sites.mjs';
import {webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);
const face=(source,label)=>`AtomFace(source="${source}", label="${label}", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")`;
const mention=face('@ada','Ada'),mentionFaces=`[${mention}]`;
const recipients=`
  state draft = "Hi @ada now"
  state faces: AtomFace[] = ${mentionFaces}`;

// Hold the activation script so the browser can edit the original textarea.
async function atomPage(source,run,{kind='mention prefix="@"',routes='',onEdit='',cold=false,reload=false,fault}={}){
  const app=mkdtempSync(join(tmpdir(),'exact-atom-start-')),out=join(app,'site');
  let browser,server;
  try{
    writeFileSync(join(app,'app.json'),JSON.stringify({name:'Tokens',app:{name:'Tokens',id:'dev.exact.tokens'}}));
    writeFileSync(join(app,'app.contract'),`${routes}atom ${kind}
component Tokens:
  action edit(v: string):
    draft = v${onEdit}
${source}`);
    const built=Bun.spawnSync([cli,'--static-web','build',app,'--out',out,'--json',...(cold?['--dev']:[])]);
    expect(built.exitCode,built.stdout.toString().slice(0,1200)).toBe(0);
    server=site(out,reload?'back':'script',fault);
    browser=await suiteBrowser();
    const page=await browser.newPage(),errors=[];
    page.setDefaultTimeout(4000);
    page.on('pageerror',error=>errors.push(error.message));
    if(cold)await page.addInitScript(()=>{
      globalThis.exactSessionCold=true;
      WebAssembly.instantiate=()=>new Promise(()=>{});
    });
    if(reload){
      await page.goto(server.url);
      await page.reload({waitUntil:'commit'});
    }else await page.goto(server.url,{waitUntil:'commit'});
    await server.requested;
    await run(page,page.getByLabel('Draft'),async()=>{
      server.release();
      await page.waitForLoadState('load');
    },app);
    expect(errors).toEqual([]);
  }finally{
    server?.close();
    await browser?.close();
    rmSync(app,{recursive:true,force:true});
  }
}

for(const markdown of [false,true])test('atom faces preserve the source selection, markdown='+markdown,async()=>{
  const source=markdown?'**hi @ada there** tail':'🐈 *word* for @ada there\n# not a heading';
  await atomPage(`
  state draft = ${JSON.stringify(source)}
  state faces: AtomFace[] = []
  state selected = ""
  state formats = ""
  action pick(s: MarkdownSelection):
    selected = s.atom
    formats = s.formats
  action clear:
    faces = []
  view:
    column:
      textarea aria-label="Draft" value=draft input=edit${markdown?' markup="markdown"':''} atoms="mention" atomFaces=faces select=pick
      text draft testId="out"
      text selected testId="selected"
      text formats testId="formats"
      button "Clear" press=clear
      button "Show" press=edit(draft)
`,async(page,field,activate,app)=>{
    const selection=/handlers\.event\.select/;
    const refusals={
      ios:selection,macos:selection,android:selection,
      linux:/remove `atoms`/i,
    };
    for(const [host,refusal] of Object.entries(refusals)){
      const checked=Bun.spawnSync([cli,'check',host,'--json'],{cwd:app});
      expect(checked.exitCode).toBe(1);
      expect(checked.stdout.toString()).toMatch(refusal);
    }
    const path=join(app,'app.contract'),code=readFileSync(path,'utf8');
    writeFileSync(path,code.replace(' select=pick',''));
    expect(Bun.spawnSync([cli,'check','android','--json'],{cwd:app}).exitCode).toBe(0);
    if(!markdown){
      writeFileSync(path,code.replace(' atoms=', ' markup="none" atoms='));
      expect(Bun.spawnSync([cli,'check','web','--json'],{cwd:app}).exitCode).toBe(0);
    }
    await activate();
    const pill=field.locator('[data-exact-atom]');
    await field.focus();
    await field.evaluate(n=>getSelection().collapse(n,n.childNodes.length));
    await page.keyboard.insertText('x');
    await pill.waitFor({timeout:4000});
    expect(await pill.textContent()).toBe('Ada');
    expect(await field.evaluate(n=>n.selectionStart)).toBe(source.length+1);
    await page.keyboard.insertText('y');
    const text=source+'xy';
    expect(await page.getByTestId('out').textContent()).toBe(text);
    expect(await field.textContent()).toBe(text.replace('@ada','Ada').replaceAll('**',''));
    const at=text.indexOf('@ada');
    if(!markdown){
      expect(await field.getByRole('button').count()).toBe(0);
      await pill.click();
      expect(await field.evaluate(n=>[n.selectionStart,n.selectionEnd])).toEqual([at,at+4]);
      await page.getByTestId('selected').filter({hasText:'@ada'}).waitFor();
      expect(await field.evaluate(n=>{
        const copy=new ClipboardEvent('copy',{cancelable:true,clipboardData:new DataTransfer()});
        n.dispatchEvent(copy);
        return copy.clipboardData.getData('text/plain');
      })).toBe('Ada');
      await field.press('Backspace');
      expect(await field.evaluate(n=>n.value)).toBe(text.replace('@ada',''));
      await field.press('ControlOrMeta+z');
      expect(await field.evaluate(n=>n.value)).toBe(text);
      await field.evaluate(n=>n.setSelectionRange(n.value.length,n.value.length));
      await field.press('Enter');
      expect(await field.evaluate(n=>n.value)).toBe(text+'\n');
    }
    await field.evaluate((n,at)=>n.setSelectionRange(at+5,at+10,'backward'),at);
    await page.getByText('Clear').evaluate(n=>n.click());
    expect(await pill.count()).toBe(0);
    expect(await field.evaluate(n=>[n.selectionStart,n.selectionEnd,n.selectionDirection,getSelection().toString()]))
      .toEqual([at+5,at+10,'backward','there']);
    await field.evaluate((n,at)=>n.setSelectionRange(at+2,at+10,'backward'),at);
    await page.getByText('Show').evaluate(n=>n.click());
    expect(await field.evaluate(n=>[n.selectionStart,n.selectionEnd,n.selectionDirection,getSelection().toString()]))
      .toEqual([at,at+10,'backward','Ada there']);
    if(markdown){
      await pill.click();
      await page.getByTestId('selected').filter({hasText:'@ada'}).waitFor();
      expect([await pill.evaluate(n=>getComputedStyle(n).fontWeight),await page.getByTestId('formats').textContent()])
        .toEqual(['700','bold']);
    }
  },{kind:'mention prefix="@"'+(markdown?'':' role="none"'),onEdit:`\n    faces = ${mentionFaces}`});
},30000);

test('a link atom keeps only the formats common to its label',()=>atomPage(`
  state draft = "*word* [**file** name](path) [**bold**](path) **@ada** \\n# @ada now"
  state files: AtomFace[] = [${face('[**file** name](path)','PDF')}, ${face('[**bold**](path)','Bold')}, ${mention}]
  state facts = ""
  action pick(s: MarkdownSelection):
    facts = s.formats + "/" + s.link + "/" + s.mixed.toString()
  view:
    column:
      textarea aria-label="Draft" markup="markdown" atoms="mention file" atomFaces=files input=edit value=draft select=pick
      text facts testId="facts"
`,async(page,field,activate)=>{
  await activate();
  const pill=field.getByRole('link',{name:'PDF'});
  await pill.click();
  const facts=page.getByTestId('facts');
  await facts.filter({hasText:'path'}).waitFor();
  expect(await facts.textContent()).toBe('link/path/false');
  expect(await field.locator('[data-exact-atom]').evaluateAll(nodes=>nodes.map(n=>{
    const style=getComputedStyle(n);
    return [n.textContent,style.fontStyle,style.fontWeight];
  }))).toEqual([['PDF','normal','400'],['Bold','normal','700'],['Ada','normal','700']]);
  expect(await field.textContent()).toBe('word PDF Bold @ada \nAda now');
},{kind:'file link="relative" role="link"\natom mention prefix="@"'}),15000);

for(const [markdown,seeded] of [[false],[true],[true,true]])test('a press on a pill runs its action and moves nothing, markdown='+markdown+(seeded?', seeded':''),async()=>{
  let faults=0;
  const fault=code=>code.replace("if(e.type==='mousedown')return e.preventDefault()",()=>{faults++;return '';});
  const sam=markdown?'[Sam](who:1)':'@sam',tag=markdown?'[new](tag:n)':'#new';
  const draft=`Ask ${sam} about ${tag} now`,at=draft.indexOf(sam);
  await atomPage(`
  state draft = ${JSON.stringify(draft)}
  state quiet = ${JSON.stringify(draft)}
  state faces: AtomFace[] = [${face(sam,'Sam Lee')}, ${face(tag,'new')}]
  state said = ""
  state presses = 0
  action pressed(e: AtomEvent):
    said = [e.kind, e.source, e.href, e.start.toString(), e.end.toString(), e.shiftKey ? "shift" : "bare", e.altKey ? "alt" : "bare"].join(" ")
    presses = presses + 1
  view:
    column:
      textarea aria-label="Draft"${markdown?' markup="markdown"':''} atoms="who tag" atomFaces=faces input=edit value=draft atompress=pressed
      textarea aria-label="Quiet"${markdown?' markup="markdown"':''} atoms="who tag" atomFaces=faces bind=quiet
      input aria-label="Other" value="here"
      text said testId="said"
      text presses testId="presses"
`,async(page,field,activate)=>{
    await activate();
    const said=words=>page.getByTestId('said').filter({hasText:words}).waitFor();
    const live=()=>field.evaluate(n=>[n.selectionStart,n.selectionEnd,document.activeElement===n]);
    const pill=field.getByRole('button',{name:'Sam Lee'}),href=markdown?'who:1':'';
    await pill.waitFor();
    await field.evaluate(n=>{
      globalThis.around=0;
      n.parentElement.addEventListener('click',()=>around++);
    });
    await page.getByLabel('Other').focus();
    await pill.click();
    await said(`who ${sam} ${href} ${at} ${at+sam.length} bare bare`);
    expect(await page.evaluate(()=>document.activeElement.ariaLabel)).toBe(seeded?'Draft':'Other');
    if(seeded)return;
    await field.focus();
    await field.evaluate(n=>n.setSelectionRange(1,3));
    await pill.click({modifiers:['Shift']});
    await said(`${at+sam.length} shift bare`);
    expect(await live()).toEqual([1,3,true]);
    // The place follows an edit in front of the pill.
    await field.evaluate(n=>n.setSelectionRange(0,0));
    await page.keyboard.insertText('Oh ');
    await pill.click();
    await said(`${at+3} ${at+3+sam.length} bare bare`);
    expect(await live()).toEqual([3,3,true]);
    // An arrow key passes a pill, and a pill without a role only takes the selection.
    await field.evaluate((n,at)=>n.setSelectionRange(at,at),at+3);
    await field.press('Shift+ArrowRight');
    expect(await field.evaluate(n=>n.selectionEnd)).toBe(at+3+sam.length);
    await field.locator('[data-exact-atom=tag]').click();
    const from=draft.indexOf(tag)+3;
    expect(await live()).toEqual([from,from+tag.length,true]);
    // A field without the action selects its pill as before.
    const quiet=page.getByLabel('Quiet');
    await quiet.getByRole('button',{name:'Sam Lee'}).click();
    expect(await quiet.evaluate(n=>[n.selectionStart,n.selectionEnd])).toEqual([at,at+sam.length]);
    expect(await page.getByTestId('presses').textContent()).toBe('3');
    // No pill hears a press while text in front of it is composed.
    await field.focus();
    await field.evaluate(n=>n.setSelectionRange(0,0));
    const cdp=await page.context().newCDPSession(page);
    await cdp.send('Input.imeSetComposition',{text:'に',selectionStart:1,selectionEnd:1});
    const ended=field.evaluate(n=>new Promise(end=>n.addEventListener('compositionend',e=>end(e.data),{once:true})));
    await pill.click();
    await pill.evaluate(n=>n.click());
    await cdp.send('Input.insertText',{text:'日本'});
    // The composition went on through the press.
    expect(await ended).toBe('日本');
    await cdp.detach();
    expect(await page.getByTestId('presses').textContent()).toBe('3');
    await pill.click();
    await said(`${at+5} ${at+5+sam.length} bare bare`);
    // The column heard only the pill without a role and the field without the action.
    expect(await page.evaluate(()=>around)).toBe(2);
    // A disabled field hears none either, and a read-only one does.
    const mark=(name,on)=>field.evaluate((n,[name,on])=>n.toggleAttribute(name,on),[name,on]);
    await mark('disabled',true);
    await pill.click({force:true});
    expect(await page.getByTestId('presses').textContent()).toBe('4');
    await mark('disabled',false);
    await mark('readonly',true);
    await pill.click({modifiers:['Alt']});
    await said('bare alt');
  },{fault:seeded&&fault,
    kind:markdown?'who link="who:"\natom tag link="tag:" role="none"':'who prefix="@"\natom tag prefix="#" role="none"'});
  expect(faults).toBe(Number(!!seeded));
},30000);

for(const early of [false,true])test('an atom label appears before focus, early edit='+early,()=>atomPage(`${recipients}
  view:
    column:
      textarea aria-label="Draft" atoms="mention" atomFaces=faces input=edit value=draft
      text draft testId="draft"
${'      text "Item"\n'.repeat(50)}`,async(page,field,activate)=>{
  if(early)await field.evaluate(n=>{n.value+='!';n.dispatchEvent(new InputEvent('input',{bubbles:true}))});
  await activate();
  await field.locator('[data-exact-atom]').waitFor();
  const draft='Hi @ada now'+(early?'!':'');
  expect(await page.getByTestId('draft').textContent()).toBe(draft);
  expect(await field.evaluate(n=>[n.value,n.textContent])).toEqual([draft,draft.replace('@ada','Ada')]);
}),15000);

for(const list of [false,true])test('inspect the atom field and its sibling before the parser loads, list='+list,()=>atomPage(`${recipients}
${list?'  resource time = exactTime()':''}
  view:
    column:
      textarea aria-label="Draft" testId="field" atoms="mention" atomFaces=faces input=edit value=draft
      text draft testId="out"
${list?'      for key in ["a","b"] key=key:\n        text `${key} ${time.utcOffset}`':''}
`,async(page,field,activate,app)=>{
  await activate();
  expect(await field.evaluate(n=>n.localName)).toBe('div');
  const source=readFileSync(join(app,'app.contract'),'utf8');
  expect(await page.evaluate(()=>['field','out'].map(id=>document.body.sessionHost.inspect(id).site.source.start)))
    .toEqual([source.indexOf('textarea '),source.indexOf('text draft')]);
},{cold:true}),15000);

test('typing in a persisted atom field during reload delivers the edit once',()=>atomPage(`
  state draft = "Hi @ada now" persist
  state calls = 0
  view:
    column:
      textarea aria-label="Draft" atoms="mention" atomFaces=${mentionFaces} input=edit value=draft
      text draft testId="out"
      text calls.toString() testId="calls"
`,async(page,field,activate)=>{
  await field.evaluate(n=>{n.focus();n.setSelectionRange(n.value.length,n.value.length)});
  await page.keyboard.insertText('!');
  await activate();
  await field.locator('[data-exact-atom]').waitFor();
  expect(await field.evaluate(n=>n.value)).toBe('Hi @ada now!');
  expect(await page.getByTestId('out').textContent()).toBe('Hi @ada now!');
  expect(await page.getByTestId('calls').textContent()).toBe('1');
},{reload:true,onEdit:'\n    calls = calls + 1'}),15000);

test('an unbound atom field keeps its labels across a turn',()=>atomPage(`${recipients}
  view:
    column:
      textarea aria-label="Draft" atoms="mention" atomFaces=faces
      button "Send" press=edit("Sent")
      text draft testId="draft"
`,async(page,field,activate)=>{
  await activate();
  await field.focus();
  await page.keyboard.insertText('Hi @ada now');
  await page.getByText('Send').click();
  expect(await page.getByTestId('draft').textContent()).toBe('Sent');
  await field.locator('[data-exact-atom]').waitFor();
}),15000);

test('a Markdown block moves with its atom, and a plain atom field keeps its text',()=>atomPage(`
  state draft = "Hi @ada now\\n\\nlast"
  state note = "Hi @ada now\\n\\nlast"
  state faces: AtomFace[] = ${mentionFaces}
  action down(id: string):
    format(id, "moveBlockDown")
  view:
    column:
      textarea id="draft" aria-label="Draft" markup="markdown" atoms="mention" atomFaces=faces input=edit value=draft
      textarea id="note" aria-label="Note" atoms="mention" atomFaces=faces value=note
      button "Down" press=down("draft") tabindex=-1
      button "Note down" press=down("note") tabindex=-1
`,async(page,field,activate)=>{
  await activate();
  const note=page.getByLabel('Note',{exact:true});
  for(const [editor,button,text] of [[field,'Down','last\n\nHi @ada now'],[note,'Note down','Hi @ada now\n\nlast']]){
    await editor.locator('[data-exact-atom]').waitFor();
    await editor.evaluate(n=>{n.focus();n.setSelectionRange(0,0)});
    await page.getByRole('button',{name:button,exact:true}).evaluate(n=>n.click());
    expect(await editor.evaluate(n=>n.value)).toBe(text);
    expect(await editor.locator('[data-exact-atom]').textContent()).toBe('Ada');
  }
}),15000);

const saveDraft=`  state sent = ""
  action save:
    sent = draft`;

test('an early save reads the atom field between edits',()=>atomPage(`
  state draft = "A"
${saveDraft}
  view:
    column:
      textarea aria-label="Draft" atoms="mention" input=edit value=draft
      button "Save" press=save
      text draft testId="draft"
      text sent testId="sent"
`,async(page,field,activate)=>{
  const append=async text=>{
    await field.evaluate(n=>{n.focus();n.setSelectionRange(n.value.length,n.value.length)});
    await page.keyboard.insertText(text);
  };
  await append('B');
  await page.getByRole('button',{name:'Save'}).press('Enter');
  await append('C');
  await activate();
  expect(await page.getByTestId('draft').textContent()).toBe('ABC');
  expect(await page.getByTestId('sent').textContent()).toBe('AB');
}),15000);

for(const late of [false,true])test('plain atoms next to a Markdown editor, late mount='+late,()=>atomPage(`
  state draft = "*word* for @ada there"
  state other = "**Hi @ada there**"
  state faces: AtomFace[] = ${mentionFaces}
  state editing = ${!late}
  action open:
    editing = true
  action write(v: string):
    other = v
  view:
    column:
      textarea aria-label="Other" markup="markdown" atoms="mention" atomFaces=faces value=other input=write
${late?'      button "New" press=open':''}
      if editing:
        textarea aria-label="Draft" atoms="mention" atomFaces=faces input=edit value=draft
      text draft testId="draft"
`,async(page,field,activate)=>{
  if(!late)await field.evaluate(n=>{n.focus();n.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}))});
  await activate();
  await page.getByLabel('Other').locator('[data-exact-atom]').waitFor();
  if(late){
    await page.getByText('New').click();
    await field.evaluate(n=>{n.focus();n.setSelectionRange(1,5)});
    await field.press('Backspace');
    expect(await page.getByTestId('draft').textContent()).toBe('** for @ada there');
  }else{
    await field.evaluate(n=>{
      n.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true}));
      n.blur();n.focus();n.setSelectionRange(7,10);
    });
    await field.press('Control+b');
    expect(await field.inputValue()).toBe('*word* for @ada there');
  }
}),15000);

test('a reply carries the caret and keeps the atom edit undoable',()=>atomPage(`
  state draft = "Hi @ada now"
  action reply:
    draft = "Hi\\u000d\\n\\u000d@ada xnow"
  view:
    column:
      textarea aria-label="Draft" atoms="mention" atomFaces=${mentionFaces} input=edit value=draft
      button "Reply" press=reply
      button "Clear" press=edit("")
`,async(page,field,activate)=>{
  await activate();
  await field.locator('[data-exact-atom]').waitFor();
  await field.evaluate(n=>{
    n.focus();n.setSelectionRange(8,8);
    n.draws=0;
    new MutationObserver(list=>n.draws+=list.length).observe(n,{childList:true});
  });
  await page.keyboard.insertText('x');
  expect(await field.evaluate(n=>n.draws)).toBe(1);
  await page.getByText('Reply').evaluate(n=>n.click());
  const read=()=>field.evaluate(n=>[n.value,n.selectionStart,n.selectionEnd]);
  expect(await read()).toEqual(['Hi\n\n@ada xnow',10,10]);
  await field.press('ControlOrMeta+z');
  expect(await read()).toEqual(['Hi @ada now',8,8]);
  await field.press('ControlOrMeta+Shift+z');
  expect(await read()).toEqual(['Hi\n\n@ada xnow',10,10]);
  await field.evaluate(n=>n.setSelectionRange(9,13,'backward'));
  await page.getByText('Clear').evaluate(n=>n.click());
  expect(await read()).toEqual(['',0,0]);
  expect(await field.evaluate(n=>n.selectionDirection)).toBe('forward');
  await page.getByText('Reply').evaluate(n=>n.click());
  expect(await read()).toEqual(['Hi\n\n@ada xnow',0,0]);
}),15000);

const routes=`routes nav:
  tab home "/" render=build:
    detail "/detail" render=build
  notfound render=build

`;
for(const action of ['Open','Close'])test('a covered or removed pane releases its atom field on '+action,()=>atomPage(`${recipients}
  state showing = true
  action open:
    nav = push(nav, path("detail"))
  action close:
    showing = false
  view:
    main navigationKey=\`\${top(nav).id}\` navigationBack="back":
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\`:
          if visit.name == "home":
            button "Open" press=open
            button "Close" press=close
            if showing:
              column:
                textarea aria-label="Draft" atoms="mention" atomFaces=faces input=edit change=edit value=draft
          if visit.name == "detail":
            text "Details"
`,async(page,field,activate)=>{
  await activate();
  await field.locator('[data-exact-atom]').waitFor();
  const original=await field.elementHandle();
  await original.evaluate(n=>{n.value+='!';n.dispatchEvent(new InputEvent('input',{bubbles:true}))});
  expect(await original.evaluate(n=>n._offer?.value)).toBe('Hi @ada now!');
  await page.getByText(action).evaluate(n=>n.click());
  if(action==='Open')await page.getByText('Details').waitFor();
  expect(await original.evaluate(n=>[!!n.closest('[inert]'),!!n._retired,!!n._offer]))
    .toEqual([action==='Open',action==='Close',false]);
},{routes}),15000);

test('a routed atom field reports silent edits on departure and return',()=>atomPage(`${recipients}
${saveDraft}
  state other = ""
  action write(v: string):
    other = v
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      link "Compose" href=path("detail")
      input aria-label="Other" value=other input=write
      button "Save" press=save
      text draft testId="draft"
      if top(nav).name == "detail":
        textarea aria-label="Draft" atoms="mention" atomFaces=faces input=edit value=draft
`,async(page,field,activate)=>{
  await activate();
  const root=await page.locator('main').elementHandle();
  await page.getByText('Compose').click();
  await field.locator('[data-exact-atom]').waitFor();
  expect(await root.evaluate(n=>n.isConnected)).toBe(true);
  for(const type of ['pageshow','pagehide']){
    await field.evaluate((n,type)=>{
      n.value=type+' @ada now';
      if(type==='pageshow')Object.defineProperty(performance,'getEntriesByType',{value:()=>[{type:'back_forward'}]});
      window.dispatchEvent(new PageTransitionEvent(type));
    },type);
    expect(await page.getByTestId('draft').textContent()).toBe(type+' @ada now');
  }
},{routes}),15000);

const look=(source,{icon='',label='',title='',color='',backgroundColor='',ariaLabel=''}={})=>
  `AtomFace(source="${source}", label="${label}", icon="${icon}", title="${title}", color="${color}", backgroundColor="${backgroundColor}", direction="", ariaLabel="${ariaLabel}")`;
const ATOMS='atom person link="ref:"\natom page link="page:" role="link"\natom mention prefix="@" role="none"\n';
const PRESSED=`  state open = ""
  action show(e: AtomEvent):
    open = [e.kind, e.source, e.href, e.start.toString(), e.end.toString(), e.shiftKey.toString()].join("|")
`;

async function textPage(source,run,{app={},dev=false,head='',path='',touch=false,engine='chromium',art}={}){
  const dir=mkdtempSync(join(tmpdir(),'exact-atom-text-')),out=join(dir,'site');
  let browser,server;
  try{
    if(art){
      mkdirSync(join(dir,'assets'));
      for(const name of ['face.svg','badge.svg'])
        writeFileSync(join(dir,'assets',name),'<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><circle cx="6" cy="6" r="5" fill="red"/></svg>');
    }
    writeFileSync(join(dir,'app.json'),JSON.stringify({name:'Chat',app:{name:'Chat',id:'dev.exact.chat'},...app}));
    writeFileSync(join(dir,'app.contract'),`${head}${ATOMS}component Chat:\n${PRESSED}${source}`);
    const built=Bun.spawnSync([cli,'--static-web','build',dir,'--out',out,'--json',...dev?['--dev']:[]]);
    expect(built.exitCode,built.stdout.toString().slice(0,1500)).toBe(0);
    writeFileSync(out+'.json',built.stdout);
    const serve=staticPublication(out);
    server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:async req=>{
      if(art&&new URL(req.url).pathname.startsWith('/assets/')){
        await art.promise;
        return new Response(Bun.file(join(out,decodeURIComponent(new URL(req.url).pathname))));
      }
      const {found}=await serve(new URL(req.url).pathname);
      return found?new Response(found.body,{headers:{'Content-Type':'text/html; charset=utf-8','Content-Security-Policy':found.policy}}):
        new Response(null,{status:404});
    }});
    browser=await suiteBrowser(engine);
    const page=await browser.newPage({hasTouch:touch}),errors=[];
    page.setDefaultTimeout(4000);
    page.on('pageerror',error=>errors.push(error.message));
    page.on('console',said=>{if(said.type()==='warning')errors.push(said.text())});
    await page.goto(server.url.href+path,{waitUntil:art?'domcontentloaded':'load'});
    await run(page,async text=>page.getByTestId('open').filter({hasText:text}).waitFor());
    expect(errors).toEqual([]);
  }finally{
    art?.resolve();
    server?.stop(true);
    await browser?.close();
    rmSync(dir,{recursive:true,force:true});
  }
}

const prefixCases=JSON.parse(readFileSync(join(import.meta.dir,'../../engine/core-engine/tests/fixtures/prefix-atoms.json'),'utf8'));
for(const icon of ['','symbol:person'])test('prefix atoms in published and live text, icon='+icon,()=>textPage(`
  state loaded = false
  action load:
    loaded = true
  view:
    column:
      button "Load" press=load
${['fixed','live'].flatMap(mode=>prefixCases.map(([source],i)=>{
  const literal=JSON.stringify(source);
  const text=mode==='fixed'?literal:`(loaded ? ${literal} : "")`;
  return `      text ${text} markup="markdown" atoms="mention" atomFaces=[${look('@ada',{label:'Ada',icon})}] testId="${mode}${i}"`;
})).join('\n')}
`,async page=>{
  const html=await (await page.request.get(page.url())).text();
  await page.getByRole('button',{name:'Load'}).click();
  await page.getByTestId(/^live/).locator('[data-exact-atom]').first().waitFor();
  const lines=await page.evaluate(html=>{
    const read=(root,mode)=>Array.from(root.querySelectorAll(`[data-testid^="${mode}"]`),line=>[
      line.textContent,Array.from(line.querySelectorAll('[data-exact-atom="mention"]'),pill=>[pill.textContent,pill.dataset.exactIcon??'']),
    ]);
    return [read(new DOMParser().parseFromString(html,'text/html'),'fixed'),read(document,'live')];
  },html);
  const expected=prefixCases.map(([,shown])=>[shown,[['Ada',icon]]]);
  expect(lines).toEqual([expected,expected]);
},{app:{web_live_markdown:true}}),15000);

for(const markdown of [false,true])test('a full-width mark ends a token while a person types in a field, markdown='+markdown,()=>textPage(`
  state said = "请找 @cy，谢谢"
  view:
    textarea bind=said${markdown?' markup="markdown"':''} atoms="mention" atomFaces=[${look('@cy',{label:'Cy'})}] aria-label="To"
`,async page=>{
  const field=page.getByLabel('To'),pill=field.locator('[data-exact-atom]');
  const read=()=>field.evaluate(n=>[n.value,n.selectionStart,n.textContent]);
  await pill.waitFor();
  await field.focus();
  await field.evaluate(n=>n.setSelectionRange(6,6));
  // A letter typed after the token makes another word.
  await page.keyboard.insertText('n');
  await pill.waitFor({state:'detached'});
  expect(await read()).toEqual(['请找 @cyn，谢谢',7,'请找 @cyn，谢谢']);
  await page.keyboard.press('Backspace');
  await pill.waitFor();
  expect(await read()).toEqual(['请找 @cy，谢谢',6,'请找 Cy，谢谢']);
}),15000);

// Labels in text that is known at build time and in text that changes in the page. A page with an
// editor uses another reader module.
const said='Ask [Ann](ref:1) about\\n\\n- [the plan](page:2)\\n- **[Bo](ref:3)** @cy now\\n\\n> by [Di](ref:4)';
const faces=[look('[Ann](ref:1)',{label:'Ann Lee',title:'Colleague',color:'rgb(1, 2, 3)',backgroundColor:'rgb(4, 5, 6)'}),
  look('[Bo](ref:3)',{ariaLabel:'Bo Berg',color:'light-dark(currentColor, red)',backgroundColor:'inherit'}),
  look('@cy',{label:'Cy',color:'ocean',backgroundColor:'light-dark(rgb(7, 8, 9), black)'})].join(', ');
const theme='theme:\n  ocean="#123456"\n\n';
for(const [name,{live=false,editor=false,dev=false}] of Object.entries({
  fixed:{},'fixed, development':{dev:true},live:{live:true},'live beside an editor':{live:true,editor:true}
}))test('read text draws its atoms and sends their presses, '+name,()=>textPage(`
  state said = "${live?'':said}"
  state faces: AtomFace[] = [${faces}]
  action load:
    ${live?`said = "${said}"`:'open = ""'}
  view:
    column:
      column testId="row":
        text said markup="markdown" atoms="person page mention" atomFaces=faces atompress=show user-select="text" testId="said"
      text open testId="open"
      button "Load" press=load
${editor?'      textarea aria-label="Draft" markup="markdown" value="x"':''}
`,async(page,opened)=>{
  // Only an editor and a preview column read where a piece of the text comes from.
  const served=await page.request.get(page.url());
  expect((await served.text()).includes('function leaves(')).toBe(editor);
  if(live)await page.getByText('Load').click();
  const text=page.getByTestId('said'),ann=text.getByRole('button',{name:'Ann Lee',exact:true});
  await ann.waitFor();
  await page.getByTestId('row').evaluate(n=>{
    globalThis.rows=[];
    for(const type of ['click','keydown'])n.addEventListener(type,e=>rows.push(e.key??type));
  });
  expect(await text.locator('[data-exact-atom]').allTextContents()).toEqual(['Ann Lee','the plan','Bo','Cy','Di']);
  expect(await ann.evaluate(n=>[n.title,getComputedStyle(n).color,getComputedStyle(n).backgroundColor]))
    .toEqual(['Colleague','rgb(1, 2, 3)','rgb(4, 5, 6)']);
  expect(await text.getByRole('button',{name:'Bo Berg'}).evaluate(n=>getComputedStyle(n).fontWeight)).toBe('700');
  // A face can name a theme colour. One that depends on the label's place is left out.
  expect(await text.getByText('Cy',{exact:true}).evaluate(n=>[getComputedStyle(n).color,getComputedStyle(n).backgroundColor]))
    .toEqual(['rgb(18, 52, 86)','rgb(7, 8, 9)']);
  expect(await text.getByRole('button',{name:'Bo Berg'}).evaluate(n=>[n.style.color,n.style.backgroundColor])).toEqual(['','']);
  expect(await text.getByRole('listitem').count()).toBe(2);
  // The words of a quotation are dimmed. A label in it is not, as a link is not.
  const quotation=text.locator('blockquote');
  expect(await Promise.all([quotation.getByText('by'),quotation.getByRole('button',{name:'Di'})]
    .map(part=>part.evaluate(n=>getComputedStyle(n).opacity)))).toEqual(['0.62','1']);

  await ann.click({modifiers:['Shift']});
  await opened('person|[Ann](ref:1)|ref:1|4|16|true');
  const plan=text.getByRole('link',{name:'the plan'}),source=said.replaceAll('\\n','\n');
  const at=source.indexOf('[the');
  await ann.focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  await opened(`page|[the plan](page:2)|page:2|${at}|${at+18}|false`);
  expect(await plan.evaluate(n=>n===document.activeElement)).toBe(true);
  // Space presses a button and leaves a link alone.
  await page.keyboard.press('Space');
  expect(await page.getByTestId('open').textContent()).toContain('page|');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Space');
  await opened('person|[Bo](ref:3)|ref:3|');
  // The presses stayed in the text. A click between the labels reaches the row.
  expect(await page.evaluate(()=>rows)).toEqual(['Tab',' ','Tab']);
  await text.getByText('about').click();
  expect(await page.evaluate(()=>rows)).toEqual(['Tab',' ','Tab','click']);
  // One selection runs from words before a label to words after it.
  expect(await text.evaluate(n=>{
    const words=[],walk=document.createTreeWalker(n,NodeFilter.SHOW_TEXT);
    while(walk.nextNode())if(walk.currentNode.data.trim())words.push(walk.currentNode);
    getSelection().setBaseAndExtent(words[0],0,words[2],3);
    return getSelection().toString();
  })).toBe('Ask Ann Lee ab');
},{dev,head:theme,app:live?{web_live_markdown:true}:{}}),30000);

for(const markdown of [false,true])test('a field and a text draw the same face in both colour schemes, markdown='+markdown,()=>textPage(`
  state said = "Ask @ada and @cy now"
  state faces: AtomFace[] = [${look('@ada',{color:'ocean',backgroundColor:'rgb(1, 2, 3)'})}, ${look('@cy',{color:'rgb(4, 5, 6)',backgroundColor:' ocean '})}]
  view:
    column:
      text said markup="markdown" atoms="mention" atomFaces=faces testId="read"
      textarea bind=said${markdown?' markup="markdown"':''} atoms="mention" atomFaces=faces aria-label="Draft" testId="field"
      text open testId="open"
`,async page=>{
  for(const [colorScheme,ocean] of [['light','rgb(18, 52, 86)'],['dark','rgb(171, 205, 239)']]){
    await page.emulateMedia({colorScheme});
    for(const id of ['read','field']){
      const labels=page.getByTestId(id).locator('[data-exact-atom]');
      await labels.nth(1).waitFor();
      expect(await labels.evaluateAll(all=>all.map(n=>[getComputedStyle(n).color,getComputedStyle(n).backgroundColor])),id+' '+colorScheme)
        .toEqual([[ocean,'rgb(1, 2, 3)'],['rgb(4, 5, 6)',ocean]]);
    }
  }
},{head:'theme:\n  ocean="light-dark(#123456, #abcdef)"\n\n',app:{web_live_markdown:true,userInterfaceStyle:'automatic'}}),30000);

test('a field on a page with theme colours draws an atom without a face',()=>textPage(`
  state said = "Ask [Ann](ref:1) and [Bo](ref:2) now"
  state faces: AtomFace[] = [${look('[Bo](ref:2)',{color:'ocean'})}]
  view:
    column:
      textarea bind=said markup="markdown" atoms="person" atomFaces=faces aria-label="Draft" testId="field"
      text open testId="open"
`,async page=>{
  const labels=page.getByTestId('field').locator('[data-exact-atom]');
  await labels.nth(1).waitFor();
  expect(await labels.evaluateAll(all=>all.map(n=>[n.textContent,n.style.color]))).toEqual([['Ann',''],['Bo','rgb(18, 52, 86)']]);
},{head:'theme:\n  ocean="#123456"\n\n'}),30000);

test('each route of an app draws its atoms and sends their presses',()=>textPage(`
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      link "Detail" href=path("detail")
      if top(nav).name == "home":
        text "Ask [Ann](ref:1) now" markup="markdown" atoms="person" atompress=show testId="home"
      if top(nav).name == "detail":
        text "Ask [Bo](ref:2) now" markup="markdown" atoms="person" atomFaces=[${look('[Bo](ref:2)',{label:'Bo Berg'})}] atompress=show testId="detail"
      text open testId="open"
`,async(page,opened)=>{
  await page.getByRole('button',{name:'Ann'}).click();
  await opened('person|[Ann](ref:1)|ref:1|4|16|false');
  await page.getByRole('link',{name:'Detail'}).click();
  const bo=page.getByRole('button',{name:'Bo Berg'});
  await bo.click();
  await opened('person|[Bo](ref:2)|ref:2|4|15|false');
  // The document of the address has the label too.
  await page.reload();
  await bo.focus();
  await page.keyboard.press('Enter');
  await opened('person|[Bo](ref:2)|ref:2|4|15|false');
},{head:'routes nav:\n  tab home "/" render=build:\n    detail "/detail" render=build\n  notfound render=build\n\n'}),30000);

const quiet='Hi @cy and [](ref:9)[Ann](ref:1)';
for(const live of [false,true])test('a press on a label with no role goes to what is around it, live='+live,()=>textPage(`
  state said = "${live?'':quiet}"
  state rows = 0
  action load:
    said = "${quiet}"
  action row:
    rows = rows + 1
  view:
    column:
      box role="button" aria-label="Message" press=row:
        text ${live?'said':`"${quiet}"`} markup="markdown" atoms="person mention" atomFaces=[${look('@cy',{label:'Cy'})}] atompress=show testId="said"
      text open testId="open"
      text rows testId="rows"
      button "Load" press=load
`,async(page,opened)=>{
  if(live)await page.getByText('Load').click();
  const label=page.getByTestId('said').locator('[data-exact-atom=mention]'),rows=page.getByTestId('rows');
  await label.click();
  await rows.filter({hasText:'1'}).waitFor();
  // An atom without a label keeps its place in the text.
  expect(await page.getByTestId('said').locator('[data-exact-atom]').allTextContents()).toEqual(['Cy','','Ann']);
  await label.tap();
  await rows.filter({hasText:'2'}).waitFor();
  expect(await page.getByTestId('open').textContent()).toBe('');
  // The other label takes its press.
  await page.getByRole('button',{name:'Ann',exact:true}).tap();
  await opened('person|[Ann](ref:1)');
  expect(await rows.textContent()).toBe('2');
},{touch:true,app:live?{web_live_markdown:true}:{}}),15000);

test('labels without atompress are words of the text',()=>textPage(`
  view:
    text "Ask [Ann](ref:1), [Bo](ref:2) or @cy now." markup="markdown" atoms="person mention" atomFaces=[${look('[Bo](ref:2)',{ariaLabel:'Bo Berg'})}, ${look('@cy',{label:'Cy',ariaLabel:'Cy Day'})}] testId="said"
`,async page=>{
  const text=page.getByTestId('said');
  expect(await text.textContent()).toBe('Ask Ann, Bo or Cy now.');
  expect(await text.locator('[tabindex],button,[role=button]').count()).toBe(0);
  expect(await text.getByRole('img',{name:'Bo Berg'}).count()).toBe(1);
  // `role="none"` reads the label as a part of the text.
  expect(await text.getByText('Cy',{exact:true}).evaluate(n=>[n.getAttribute('role'),n.getAttribute('aria-label')])).toEqual([null,null]);
}),15000);

test('a keyed transcript follows its faces and leaves out what a face cannot say',()=>textPage(`
  state said = ["Hi [Ann](ref:1) and @cy now", "Nobody"]
  state faces: AtomFace[] = []
  action name:
    faces = [${look('[Ann](ref:1)',{label:'Ann Lee',title:'Colleague',icon:'symbol:person',color:'red;position:fixed'})}, ${look('@cy',{label:'Cy'})}]
  action clear:
    faces = []
  action more:
    said = ["Then [Bo](ref:2)"].concat(said)
  view:
    column:
      for line in said key=line:
        text line markup="markdown" atoms="person mention" atomFaces=faces atompress=show testId=line
      text open testId="open"
      button "Name" press=name
      button "Clear" press=clear
      button "More" press=more
`,async(page,opened)=>{
  const first=page.getByTestId('Hi [Ann](ref:1) and @cy now'),pills=first.locator('[data-exact-atom]');
  await pills.first().waitFor();
  expect(await first.textContent()).toBe('Hi Ann and @cy now');
  await page.getByText('Name').click();
  await first.getByText('Ann Lee').waitFor();
  expect(await first.textContent()).toBe('Hi Ann Lee and Cy now');
  const named=first.getByRole('button',{name:'Ann Lee',exact:true});
  expect(await named.evaluate(n=>getComputedStyle(n,'::before').maskImage)).toContain('svg');
  expect(await pills.first().evaluate(n=>[n.title,getComputedStyle(n).position])).toEqual(['Colleague','static']);
  await page.getByText('Clear').click();
  await first.getByText('Ann',{exact:true}).waitFor();
  expect(await pills.first().evaluate(n=>n.hasAttribute('title'))).toBe(false);
  await page.getByText('More').click();
  await page.getByRole('button',{name:'Bo'}).click();
  await opened('person|[Bo](ref:2)|ref:2|5|16|false');
},{app:{web_live_markdown:true}}),15000);

test('a table cell reports the place of its atom in the whole message',()=>textPage(`
  state said = ""
  action load:
    said = "Who:\\n\\n| Name |\\n| --- |\\n| [Ann](ref:1) |\\n\\n[site](https://example.org)"
  view:
    column:
      text said markup="markdown" atoms="person" atomFaces=[] atompress=show data-markdown-tables="true" data-markdown-links="true" testId="said"
      textarea aria-label="Draft" markup="markdown" value="x"
      button "Load" press=load
      text open testId="open"
`,async(page,opened)=>{
  await page.getByText('Load').click();
  await page.getByRole('cell').getByRole('button',{name:'Ann'}).click();
  const at='Who:\n\n| Name |\n| --- |\n| '.length;
  await opened(`person|[Ann](ref:1)|ref:1|${at}|${at+12}|false`);
  expect(await page.getByRole('link',{name:'site'}).getAttribute('href')).toBe('https://example.org/');
},{app:{web_live_markdown:true,data:['markdown-tables','markdown-links']}}),15000);

test('a click on a label has a place in the source only at its ends',()=>textPage(`
  state said = ""
  state places = ""
  action load:
    said = "Hi [Al](ref:1) now"
  action pick(s: Selection):
    places = places + s.start.toString() + " "
  view:
    column:
      text said markup="markdown" atoms="person" atomFaces=[] selectionchange=pick data-markdown-source-selection="true" testId="said"
      textarea aria-label="Draft" markup="markdown" value="x"
      button "Load" press=load
      text places testId="places"
`,async page=>{
  await page.getByText('Load').click();
  const label=page.getByTestId('said').getByText('Al',{exact:true});
  const [left,middle,right,y]=await label.evaluate(n=>{
    const range=document.createRange(),all=n.getBoundingClientRect();
    range.setStart(n.firstChild,0);range.setEnd(n.firstChild,1);
    return [all.left,range.getBoundingClientRect().right,all.right,all.top+all.height/2];
  });
  for(const x of [left+1,middle,right-1])await page.mouse.click(x,y);
  await page.getByTestId('places').filter({hasText:'14'}).waitFor();
  expect(await page.getByTestId('places').textContent()).toBe('3 14 ');
},{app:{web_live_markdown:true,data:['markdown-source-selection']}}),15000);

for(const engine of ['chromium','firefox','webkit'])test('copy, cut and drag pills in '+engine,()=>textPage(`
  state draft = "🐾 hi @ada and [Sam](ref:1) there"
  state other = " now"
  state faces = [${look('@ada',{label:'A & B',ariaLabel:'Team'})}]
  view:
    column:
      textarea bind=draft markup="markdown" atoms="mention person" atomFaces=faces aria-label="Draft"
      textarea bind=other markup="markdown" atoms="mention person" atomFaces=faces aria-label="Second"
`,async page=>{
  const field=page.getByLabel('Draft'),second=page.getByLabel('Second');
  await field.locator('[data-exact-atom]').first().waitFor();
  const original=await field.evaluate(n=>n.value),source='@ada and [Sam](ref:1)';
  for(const type of ['copy','dragstart','cut']){
    const result=await field.evaluate((n,[type,source])=>{
      const start=n.value.indexOf(source);
      n.focus();n.setSelectionRange(start,start+source.length);
      const event=type==='dragstart'?new DragEvent(type,{dataTransfer:new DataTransfer()}):
        new ClipboardEvent(type,{clipboardData:new DataTransfer(),cancelable:true});
      n.dispatchEvent(event);
      const dataTransfer=window.transfer=event.clipboardData??event.dataTransfer;
      const html=new DOMParser().parseFromString(dataTransfer.getData('text/html'),'text/html');
      return [dataTransfer.getData('text/plain'),html.body.textContent,n.value];
    },[type,source]);
    expect(result).toEqual(['A & B and Sam','A & B and Sam',type==='cut'?'🐾 hi  there':original]);
    if(type==='cut'){
      await field.press('ControlOrMeta+z');
      expect(await field.evaluate(n=>n.value)).toBe(original);
    }
    await second.evaluate((n,drag)=>{
      n.focus();n.setSelectionRange(0,0);
      if(drag){
        n.dispatchEvent(new DragEvent('drop',{dataTransfer:window.transfer}));
        n.dispatchEvent(new InputEvent('beforeinput',{inputType:'insertFromDrop',cancelable:true,dataTransfer:window.transfer}));
      }else{
        const paste=new ClipboardEvent('paste',{cancelable:true});
        Object.defineProperty(paste,'clipboardData',{value:window.transfer});
        n.dispatchEvent(paste);
      }
    },type==='dragstart');
    expect(await second.evaluate(n=>n.value)).toBe(source+' now');
    expect(await second.locator('[data-exact-atom]').count()).toBe(2);
    await second.press('ControlOrMeta+z');
    expect(await second.evaluate(n=>n.value)).toBe(' now');
  }
  const unfocused=await field.evaluate(n=>{
    n.focus();n.setSelectionRange(0,2);
    const copy=new ClipboardEvent('copy',{clipboardData:new DataTransfer(),cancelable:true});
    n.dispatchEvent(copy);
    n.select();n.blur();getSelection().removeAllRanges();
    const dataTransfer=new DataTransfer();
    dataTransfer.setData('text/plain','other');
    n.dispatchEvent(new DragEvent('dragstart',{dataTransfer}));
    return [[...copy.clipboardData.types],dataTransfer.getData('text/plain'),[...dataTransfer.types]];
  });
  expect(unfocused).toEqual([['text/plain'],'other',['text/plain']]);
  const dropped=await second.evaluate(n=>{
    n.focus();n.setSelectionRange(0,0);
    const dataTransfer=new DataTransfer();
    let edited;
    n.addEventListener('input',e=>edited=e.data,{once:true});
    dataTransfer.setData('application/x-exact-atom-source','@ada \r\nthen\r[Sam](ref:1)');
    n.dispatchEvent(new DragEvent('drop',{dataTransfer}));
    n.dispatchEvent(new InputEvent('beforeinput',{inputType:'insertFromDrop',cancelable:true,dataTransfer}));
    return [edited,n.value];
  });
  const normalized='@ada \nthen\n[Sam](ref:1)';
  expect(dropped).toEqual([normalized,normalized+' now']);
},{engine}),15000);

for(const engine of ['chromium','firefox','webkit'])test('a pill icon stays with its label in '+engine,()=>textPage(`
  state said = "hi @ada there"
  state faces = [${look('@ada',{label:'Ada',icon:'symbol:person'})}]
  action hide:
    faces = [${look('@ada',{label:'Ada'})}]
  view:
    column:
      text "hi @ada" markup="markdown" atoms="mention" atomFaces=[${look('@ada',{label:'Ada',icon:'symbol:person'})}] testId="fixed"
      text said markup="markdown" atoms="mention" atomFaces=faces testId="read"
      textarea bind=said atoms="mention" atomFaces=faces aria-label="Draft" testId="field"
      button "Hide" press=hide
`,async page=>{
  const field=page.getByLabel('Draft'),pill=field.locator('[data-exact-atom]');
  await pill.waitFor();
  const labels=page.locator('[data-exact-atom]');
  await labels.nth(2).waitFor();
  expect(await page.getByTestId('read').ariaSnapshot()).toContain('hi Ada there');
  for(const colorScheme of ['light','dark']){
    await page.emulateMedia({colorScheme});
    for(const size of [12,16,24])for(const dir of ['ltr','rtl']){
      const actual=await labels.evaluateAll((nodes,[size,dir])=>nodes.map(n=>{
        const line=n.parentElement,prior=line.style.cssText;
        Object.assign(line.style,{display:'block',fontSize:size+'px',width:'3.5em',direction:dir});
        const icon=getComputedStyle(n,'::before'),box=n.getBoundingClientRect();
        const range=document.createRange();
        range.selectNodeContents(n.firstChild);
        const label=range.getBoundingClientRect();
        const inset=dir==='ltr'?label.left-box.left:box.right-label.right;
        range.selectNodeContents(n.previousSibling);
        const result={
          label:n.textContent, symbol:icon.maskImage.includes('svg'),
          tinted:icon.backgroundColor===getComputedStyle(n).color,
          leading:parseFloat(icon.width)>size*.6&&inset>size,
          wrapped:box.top>range.getBoundingClientRect().top+size/2&&n.getClientRects().length===1,
        };
        line.style.cssText=prior;
        return result;
      }),[size,dir]);
      expect(actual).toEqual(Array(3).fill({label:'Ada',symbol:true,tinted:true,leading:true,wrapped:true}));
    }
  }
  await field.evaluate(n=>{n.focus();n.setSelectionRange(3,3)});
  await field.press('ArrowRight');
  expect(await field.evaluate(n=>n.selectionStart)).toBe(7);
  await field.press('ArrowLeft');
  expect(await field.evaluate(n=>n.selectionStart)).toBe(3);
  await pill.click();
  expect(await field.evaluate(n=>[n.selectionStart,n.selectionEnd])).toEqual([3,7]);
  expect(await field.evaluate(n=>{
    const copy=new ClipboardEvent('copy',{cancelable:true,clipboardData:new DataTransfer()});
    n.dispatchEvent(copy);
    return copy.clipboardData.getData('text/plain');
  })).toBe('Ada');
  await field.press('Backspace');
  expect(await field.evaluate(n=>n.value)).toBe('hi  there');
  await field.press('ControlOrMeta+z');
  await page.getByText('Hide').click();
  expect(await labels.evaluateAll(ns=>ns.map(n=>getComputedStyle(n,'::before').maskImage!=='none'))).toEqual([true,false,false]);
  await field.evaluate(n=>{n.focus();n.setSelectionRange(7,n.value.length)});
  await field.press('Backspace');
  const value=()=>field.evaluate(n=>[n.value,n.textContent,n.selectionStart]);
  expect(await value()).toEqual(['hi @ada','hi Ada',7]);
  await page.keyboard.insertText('m');
  expect(await value()).toEqual(['hi @adam','hi @adam',8]);
},{engine,app:{web_live_markdown:true,userInterfaceStyle:'automatic'}}),30000);

for(const engine of ['chromium','firefox','webkit'])test('pill pictures reserve space before loading in '+engine,async()=>{
  const art=Promise.withResolvers();
  await textPage(`
  state draft = "Hi @ada there"
  view:
    column:
      text "Hi @sam there" markup="markdown" atoms="mention" atomFaces=[${look('@sam',{label:'Sam',icon:'assets/badge'})}]
      textarea bind=draft atoms="mention" atomFaces=[${look('@ada',{label:'Ada',icon:'assets/face.svg'})}] aria-label="Draft"
`,async page=>{
    const picture=page.getByText('Ada',{exact:true});
    const measure=()=>picture.evaluate(n=>{
      const icon=getComputedStyle(n,'::before');
      return [n.getBoundingClientRect().width,parseFloat(icon.width),icon.backgroundImage,icon.maskImage];
    });
    const before=await measure();
    expect(before[1]).toBeGreaterThan(0);
    expect(before[2]).toContain('/assets/face.');
    expect(before[3]).toBe('none');
    expect(await page.getByText('Sam',{exact:true}).evaluate(n=>getComputedStyle(n,'::before').maskImage)).toContain('badge.');
    const loaded=page.waitForResponse(r=>r.url().includes('/assets/face.'));
    art.resolve();
    expect((await loaded).status()).toBe(200);
    await page.waitForLoadState('load');
    expect(await measure()).toEqual(before);
  },{engine,art,app:{web_image_templates:{'assets/badge':'assets/badge.svg'}}});
},15000);
