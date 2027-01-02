import assert from 'node:assert/strict';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {brotliCompressSync, constants} from 'node:zlib';
import {siteFor} from '../routes-browser.mjs';
import {serveStatic} from '../../serve/serve.mjs';
import {fixtureReady} from '../support/browser.mjs';
import {once} from '../support/differential.mjs';
import {headerDrag, segmentDrags, widgetKeys, keyedWidgets, wrappedGroups, dialogRecovery} from './widget-keys.mjs';

const node = id => `document.querySelector('[data-testid="${id}"]')`;
const active = p => p.evaluate('document.activeElement.dataset.testid');
const focus = (p, id) => p.evaluate(`${node(id)}.focus()`);
const settle = p => p.evaluate('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
const click = (p, id) => p.evaluate(`${node(id)}.focus({preventScroll:true});${node(id)}.click()`);
const index = (p, id) => p.evaluate(`${node(id)}.getAttribute('tabindex')`);
const selectionWithin = (p,id) => p.evaluate(`Array.from(${node(id)}.closest('[role=tablist]').querySelectorAll('[role=tab]'),
  tab=>[tab.dataset.testid,tab.getAttribute('aria-selected')])`);
const selected = p => p.evaluate("document.querySelector('[role=tab][aria-selected=true]')?.dataset.testid");
const codes = {Tab:9, Enter:13, ArrowLeft:37, ArrowUp:38, ArrowRight:39, ArrowDown:40, Home:36, End:35, PageUp:33, PageDown:34, KeyA:65};

async function key(p, name, expected, modifiers = 0) {
  for (const type of ['keyDown', 'keyUp']) {
    await p.call('Input.dispatchKeyEvent', {
      ...(name==='Enter' && type==='keyDown' ? {text:'\r'} : {}),
      type, key:name === 'KeyA' ? 'a' : name, code:name, modifiers, windowsVirtualKeyCode:codes[name]
    });
  }
  if (expected !== undefined) {
    assert.equal(await active(p), expected, `focus after ${name} (${modifiers})`);
  }
}

async function mouseClick(p, id, end=id) {
  const center=id=>p.evaluate(`(()=>{
    const {x,y,width,height}=${node(id)}.getBoundingClientRect();
    return {x:x+width/2,y:y+height/2};
  })()`);
  const start=await center(id), finish=end===id?start:await center(end);
  const types=end===id?['mousePressed','mouseReleased']:['mousePressed','mouseMoved','mouseReleased'];
  for(const type of types){
    const point=type==='mousePressed'?start:finish;
    await p.call('Input.dispatchMouseEvent',{
      type,...point,button:'left',buttons:type==='mouseReleased'?0:1,clickCount:1
    });
  }
}

async function walk(p, ...ids) {
  await focus(p, ids[0]);
  assert.equal(await active(p), ids[0], 'start of Tab walk');
  for (const id of ids.slice(1)) await key(p, 'Tab', id);
  for (const id of ids.slice(0,-1).reverse()) await key(p, 'Tab', id, 8);
}

async function stop(p, role, expected) {
  assert.deepEqual(await p.evaluate(`[...document.querySelectorAll('[role=${role}] button:enabled')]
    .filter(n=>n.tabIndex===0).map(n=>n.dataset.testid)`), [expected], role+' entry');
}

const recovery = {
  async 'toolbar loses its last button'(p) {
    await keyFrom(p,'before','Tab','Bold');
    await key(p,'End','Code');
    await key(p,'Enter','Underline');
    await stop(p,'toolbar','Underline');
    await key(p,'Tab','one');
    await key(p,'Tab','Underline',8);
  },
  async 'toolbar loses its middle button'(p) {
    await keyFrom(p,'Bold','ArrowRight','Italic');
    await key(p,'Enter','Underline');
    await stop(p,'toolbar','Underline');
  },
  async 'tab removed then neighbour disabled'(p) {
    await p.evaluate(`document.querySelectorAll('[role=tab]').forEach(n=>n.setAttribute('aria-controls','shared'))`);
    await keyFrom(p,'one','ArrowRight','two');
    await key(p,'Enter','three');
    assert.equal(await p.evaluate(node('two')),null);
    await stop(p,'tablist','three');
    assert.equal(await selected(p),'one');
    await key(p,'Enter','one');
    await stop(p,'tablist','one');
    await key(p,'Tab','red');
    await key(p,'Tab','one',8);
  },
  async 'disable the last tab'(p) {
    await focus(p,'one');
    assert.equal(await canceled(p,'End','one'),false);
    await key(p,'ArrowLeft','three');
    await key(p,'Enter','two');
    assert.equal(await p.evaluate(`${node('three')}.disabled`),true);
    await stop(p,'tablist','two');
    await key(p,'ArrowLeft','one');
    await stop(p,'tablist','one');
  },
  async 'replacement keeps focus for the next arrow'(p) {
    await focus(p,'one');
    await p.evaluate(`${node('replace')}.click()`);
    assert.equal(await active(p),'new-one');
    await stop(p,'tablist','new-one');
    await key(p,'ArrowRight','two');
    assert.equal(await selected(p),'new-one');
  },
  async 'replacement keeps the Tab stop while focus is elsewhere'(p) {
    await focus(p,'after');
    await stop(p,'tablist','one');
    await p.evaluate(`${node('replace')}.click()`);
    await stop(p,'tablist','new-one');
    assert.equal(await active(p),'after');
  },
  async 'a panel must identify one tab before and after replacement'(p) {
    const one=node('one'), two=node('two');
    const share=id=>`${one}.setAttribute('aria-controls','${id}')`;
    await p.evaluate(`${two}.setAttribute('aria-controls','details')`);
    for(const [from,to] of [['details','other'],['other','details'],['other details','other']]){
      await p.evaluate(share(from));
      await focus(p,'two');
      await p.evaluate(`${share(to)};${two}.replaceWith(${two}.cloneNode(true))`);
      assert.equal(await active(p),'three',`sibling controls "${from}" then "${to}"`);
    }
  },
  async 'a declared reference names one panel before it mounts'(p) {
    const two=node('two');
    const reference=id=>`${two}.dataset.exactRefAriaControls='${id}'`;
    for(const [from,to,expected] of [[' details ','details','two'],[' ',' ','three'],['a b','a b','three']]){
      await focus(p,'two');
      await p.evaluate(reference(from));
      await p.evaluate(`${two}.replaceWith(${two}.cloneNode(true));${reference(to)}`);
      assert.equal(await active(p),expected,`declared "${from}" then "${to}"`);
    }
  },
  async 'late list uses its previous order and leaves other groups alone'(p) {
    const buttons=['a','b','c','d'].map(id=>
      `<button role="tab" data-testid="${id}" data-exact-ref-aria-controls="panel-${id}">${id}</button>`);
    const list=`<div role="tablist">${buttons.join('')}</div>`;
    await p.evaluate(`document.body.insertAdjacentHTML('beforeend',${JSON.stringify(list)})`);
    await focus(p,'b');
    await p.evaluate(`${node('b')}.replaceWith(${node('b')}.cloneNode(true))`);
    assert.equal(await active(p),'b');
    assert.equal(await index(p,'b'),'0');
    await p.evaluate(`${node('a')}.remove();${node('b')}.remove();${node('c')}.ariaDisabled='true'`);
    assert.equal(await active(p),'d');
    assert.equal(await p.evaluate(`${node('d')}.tabIndex`),0);
    await focus(p,'after');
    await p.evaluate(`${node('c')}.ariaDisabled='false';${node('d')}.remove()`);
    assert.equal(await active(p),'after');
    assert.equal(await p.evaluate(`${node('c')}.tabIndex`),0);
  },
  async 'explicit focus wins and an empty group can refill'(p) {
    await focus(p,'two');
    await p.evaluate(`${node('two')}.click();${node('after')}.focus()`);
    assert.equal(await active(p),'after');
    await p.evaluate(`${node('one')}.disabled=${node('three')}.disabled=true`);
    await p.evaluate(`${node('one')}.disabled=${node('three')}.disabled=false`);
    assert.equal(await active(p),'after');
    await stop(p,'tablist','one');
  },
  async 'Tab leaves a menu popover in both directions'(p) {
    const menu="document.querySelector('[role=menu]')";
    await p.evaluate(`${node('before')}.popoverTargetElement=${menu}`);
    for(const [modifiers,destination] of [[0,'Bold'],[8,'before']]) {
      await click(p,'before');
      await keyFrom(p,'open','ArrowDown','save');
      await p.evaluate("window.addEventListener('keydown',e=>e.preventDefault(),{once:true})");
      await key(p,'Tab','save',modifiers);
      await settle(p);
      assert.equal(await p.evaluate(`${menu}.matches(':popover-open')`),true);
      await key(p,'Tab',destination,modifiers);
      await settle(p);
      assert.equal(await active(p),destination);
      assert.equal(await p.evaluate(`${menu}.matches(':popover-open')`),false);
    }
  },
  async 'a menu takes focus from its button or the page when it opens'(p) {
    const menu="document.querySelector('[role=menu]')";
    await p.evaluate(`${node('before')}.popoverTargetElement=${menu}`);
    for(const [name,item] of [['Enter','open'],['ArrowDown','open'],['ArrowUp','save'],['Enter','open']]) {
      await menuKey(p,'before',name,item);
      await stop(p,'menu',item);
      await p.evaluate(`${menu}.hidePopover()`);
      assert.equal(await active(p),'before');
    }
    await p.evaluate(`${node('before')}.blur();${menu}.showPopover();${node('before')}.focus()`);
    await settle(p);
    assert.equal(await active(p),'before','a button focused after opening keeps focus even if it was focused earlier');
    await p.evaluate(`${menu}.hidePopover();document.activeElement.blur();${menu}.showPopover()`);
    await settle(p);
    assert.equal(await active(p),'open');
    await p.evaluate(`${menu}.hidePopover();${node('after')}.focus();${menu}.showPopover()`);
    await settle(p);
    assert.equal(await active(p),'after');
    await stop(p,'menu','open');
    await p.evaluate(`${menu}.hidePopover();${node('one')}.popoverTargetElement=${menu}`);
    for(const [item,why] of [['open','a tab list leaves Down to its button'],['one','a list with its own keys keeps Down']]) {
      await menuKey(p,'one','ArrowDown',item,why);
      await p.evaluate(`${menu}.hidePopover();${node('one')}.closest('[role=tablist]').dataset.exactKey=''`);
    }
    await p.evaluate(`${node('save')}.autofocus=true;${node('save')}.popoverTargetElement=${menu}`);
    await menuKey(p,'before','ArrowDown','save','autofocus keeps its item');
    await p.evaluate(`${node('save')}.autofocus=false;${node('before')}.popoverTargetElement=null;${node('before')}.commandForElement=${menu}`);
    for(const command of ['toggle-popover','show-popover']) {
      await p.evaluate(`${menu}.hidePopover();${node('before')}.command='${command}'`);
      await menuKey(p,'before','ArrowUp','save',command);
    }
  },
  async 'Up opens the menu that the press chooses on its last item'(p) {
    await p.evaluate(`(()=>{
      const other=document.body.appendChild(document.createElement('div'));
      other.role='menu';
      other.popover='auto';
      for(const name of ['first','last']){
        const item=other.appendChild(document.createElement('button'));
        item.textContent=item.dataset.testid=name;
      }
      const button=${node('before')};
      button.popoverTargetElement=document.querySelector('[role=menu]');
      button.addEventListener('click',()=>{button.popoverTargetElement=other},{once:true});
    })()`);
    await menuKey(p,'before','ArrowUp','last');
  },
  async 'a menu command accepts the original letter case'(p) {
    // Expose the authored spelling even in browsers that lowercase the reflected command.
    await p.evaluate(`(()=>{
      const b=${node('before')};
      b.commandForElement=document.querySelector('[role=menu]');
      b.command='Toggle-Popover';
      Object.defineProperty(b,'command',{get(){return this.getAttribute('command')}});
    })()`);
    await menuKey(p,'before','ArrowUp','save');
  },
  async 'Up opens on the last eligible item while another popover closes'(p) {
    await p.evaluate(`(()=>{
      const other=document.body.appendChild(document.createElement('div'));
      other.popover='auto';
      other.showPopover();
      const menu=document.querySelector('[role=menu]');
      menu.appendChild(document.createElement('button')).disabled=true;
      ${node('before')}.popoverTargetElement=menu;
    })()`);
    await menuKey(p,'before','ArrowUp','save');
  },
  async 'a canceled Up keeps its place only when its press opens the menu'(p) {
    const menu="document.querySelector('[role=menu]')",button=node('before');
    await p.evaluate(`${button}.popoverTargetElement=${menu}`);
    for(const [cancel,mouse] of [['click',true],['click',false],['beforetoggle',false]]) {
      await focus(p,'before');
      await p.evaluate(`${cancel==='click'?button:menu}.addEventListener('${cancel}',e=>e.preventDefault(),{once:true})`);
      await key(p,'ArrowUp','before');
      assert.equal(await p.evaluate(`${menu}.matches(':popover-open')`),false);
      if(mouse)await mouseClick(p,'before');
      else await p.evaluate(`${menu}.showPopover()`);
      await settle(p);
      assert.equal(await active(p),'open',cancel);
      await p.evaluate(`${menu}.hidePopover()`);
    }
    await focus(p,'before');
    await p.evaluate(`${button}.addEventListener('click',e=>{e.preventDefault();${menu}.showPopover()},{once:true})`);
    await key(p,'ArrowUp');
    await settle(p);
    assert.equal(await active(p),'save','a press that opens the menu itself');
  },
  async 'a menu takes focus when its first item can have it'(p) {
    const menu="document.querySelector('[role=menu]')";
    const items=disabled=>`for(const item of [${node('open')},${node('save')}])item.disabled=${disabled}`;
    await p.evaluate(`${menu}.popover='auto';${node('before')}.popoverTargetElement=${menu}`);
    const opens=async(name,first)=>{
      await p.evaluate(`${menu}.hidePopover()`);
      await settle(p);
      await p.evaluate(first);
      await keyFrom(p,'before',name);
      await settle(p);
    };
    for(const [name,item] of [['ArrowDown','open'],['ArrowUp','save']]) {
      await opens(name,`${items(true)};${menu}.ontoggle=()=>{${items(false)}}`);
      assert.equal(await active(p),item,`${name}, items of the toggle action`);
      await opens(name,`${node(item)}.disabled=true;${menu}.ontoggle=()=>{${items(false)}}`);
      assert.equal(await active(p),item,`${name}, toggle changes the first or last eligible item`);
      await opens(name,`${items(true)};${menu}.ontoggle=null`);
      assert.equal(await canceled(p,name,'before'),true,'a held key repeats while the menu waits');
      await key(p,'KeyA','before');
      await p.evaluate(items(false));
      assert.equal(await active(p),item,`${name}, items that come later`);
      await keyFrom(p,'before',name,item);
    }
    await opens('ArrowDown',items(true));
    await p.evaluate(`${node('after')}.focus();${items(false)}`);
    assert.equal(await active(p),'after','the focus went on before the items came');
    await opens('ArrowUp',items(true));
    await p.evaluate(`${node('before')}.blur();${node('before')}.focus();${items(false)}`);
    assert.equal(await active(p),'save','a return to the window keeps the menu waiting');
    await opens('ArrowUp',items(true));
    await p.evaluate(`${node('Bold')}.popoverTargetElement=${menu}`);
    await key(p,'Tab','Bold');
    await p.evaluate(items(false));
    assert.equal(await active(p),'Bold','a late menu leaves focus on a second opener');
    await stop(p,'menu','open');
    for(const [event,target] of [['click',node('before')],['toggle',menu]]) {
      await opens('ArrowUp',`
        ${node('before')}.addEventListener('click',e=>{e.preventDefault();${menu}.showPopover()},{once:true});
        ${target}.addEventListener('${event}',()=>${node('Bold')}.focus(),{once:true})`);
      assert.equal(await active(p),'Bold',`the ${event} action focused a second opener`);
      await p.evaluate(`${menu}.hidePopover();${menu}.showPopover()`);
      await settle(p);
      assert.equal(await active(p),'open',`reopening after ${event} ignores the canceled Up`);
    }
    await p.evaluate(`${menu}.hidePopover();${node('after')}.focus();
      ${node('before')}.addEventListener('focus',()=>${menu}.showPopover(),{once:true});
      ${node('before')}.focus()`);
    await settle(p);
    assert.equal(await active(p),'open','a button whose focus action opens the menu');
    for(const leave of ['',`${node('before')}.blur();`]) {
      await opens('ArrowUp',items(true));
      await p.evaluate(`(()=>{
        const other=document.body.appendChild(document.createElement('div'));
        other.role='menu';
        other.popover='auto';
        other.addEventListener('beforetoggle',e=>e.preventDefault());
        ${leave}
        other.showPopover();
        other.remove();
        if(${!!leave})${node('before')}.focus();
        ${items(false)};
      })()`);
      assert.equal(await active(p),'save',`another menu that does not open leaves this one waiting${leave&&' for the window'}`);
    }
    const adds=(id,where)=>`${menu}.ontoggle=()=>{
      ${menu}.ontoggle=null;
      const item=document.createElement('button');
      item.textContent=item.dataset.testid='${id}';
      ${menu}.${where}(item);
    }`;
    for(const [name,id,where] of [['ArrowDown','first','prepend'],['ArrowUp','last','append']]) {
      await opens(name,adds(id,where));
      assert.equal(await active(p),id,`${name}, an item that the toggle action adds at that end`);
    }
  },
  async 'a group is entered at its checked or selected member'(p) {
    await keyFrom(p,'blue','Tab','after');
    await stop(p,'radiogroup','red');
    await key(p,'Tab','red',8);
    await focus(p,'after');
    await p.evaluate(`self.measured=new Set();
      for(const n of document.querySelectorAll('[role=radio],[role=tab]')){
        const rects=n.getClientRects.bind(n);
        n.getClientRects=()=>{measured.add(n.dataset.testid);return rects()};
      }
      ${node('red')}.ariaChecked='false';${node('blue')}.ariaChecked='true';
      ${node('one')}.ariaSelected='false';${node('two')}.ariaSelected='true'`);
    assert.deepEqual(await p.evaluate('[...measured].sort()'),['blue','two']);
    await stop(p,'radiogroup','blue');
    await stop(p,'tablist','two');
    await walk(p,'Bold','two','blue','after');
    await focus(p,'one');
    await p.evaluate(`${node('two')}.ariaSelected='false';${node('three')}.ariaSelected='true'`);
    await stop(p,'tablist','one');
    await focus(p,'after');
    await stop(p,'tablist','three');
    await keyFrom(p,'Bold','Tab','three');
  },
  'radio drag and repeat click each press the destination once': segmentDrags({node, mouseClick}),
  async 'radio arrows press and menu arrows only focus'(p) {
    await focus(p,'red');
    assert.equal(await canceled(p,'ArrowRight','blue'),true);
    assert.equal(await p.evaluate(`${node('blue')}.ariaChecked`),'true');
    await stop(p,'radiogroup','blue');
    await key(p,'ArrowUp','red');
    for(const key of ['End','PageUp','PageDown'])assert.equal(await canceled(p,key,'red'),false);
    assert.equal(await canceled(p,'ArrowRight','red',8),false);
    await p.evaluate("document.querySelector('[role=menu]').removeAttribute('popover')");
    await focus(p,'open');
    await p.evaluate(`${node('save')}.onclick=()=>self.saved=true`);
    for(const [first,last] of [['Home','End'],['PageUp','PageDown']]){
      assert.equal(await canceled(p,last,'open',8),false);
      assert.equal(await canceled(p,last,'save'),true);
      const menu=`${node('save')}.closest('[role=menu]')`;
      await p.evaluate(`${menu}.style.cssText='display:grid;grid-auto-rows:max-content;overflow:auto';
          ${menu}.style.height=${node('save')}.offsetHeight+'px';
          ${menu}.scrollTop=0`);
      assert.equal(await canceled(p,last,'save'),true);
      assert.ok(await p.evaluate(`${menu}.scrollTop>0`));
      assert.equal(await canceled(p,first,'open'),true);
    }
    assert.equal(await canceled(p,'ArrowDown','save'),true);
    assert.equal(await canceled(p,'ArrowRight','save'),false);
    assert.equal(await p.evaluate('!!self.saved'),false);
    await key(p,'ArrowDown','open');
    await p.evaluate(`${node('open')}.disabled=true`);
    assert.equal(await active(p),'save');
    for(const key of ['Home','PageUp'])assert.equal(await canceled(p,key,'save'),true);
    assert.equal(await p.evaluate('!!self.saved'),false);
    await p.evaluate(`${node('save')}.ariaDisabled='true'`);
    for(const key of ['Home','PageDown'])assert.equal(await canceled(p,key,'save'),false,'no item can take focus');
  }
};

const embeddedFocus = {
  async 'nested fragment rejected focus'(p) {
    await p.evaluate(`(()=>{
      const [a,b]=embeddedTabs.querySelectorAll('[role=tab]');
      self.focusTrace=[];
      b.addEventListener('focus',()=>{focusTrace.push(b.dataset.testid);a.focus()});
      a.focus();
    })()`);
    await p.evaluate("addEventListener('keydown',e=>self.consumed=e.defaultPrevented,{once:true})");
    await key(p,'ArrowRight');
    assert.equal(await p.evaluate("document.activeElement===embeddedTabs.querySelector('[role=tab]')"),true);
    assert.deepEqual(await p.evaluate('focusTrace'),['two'],'one focus attempt after the tab returns focus');
    assert.equal(await p.evaluate('consumed'),false,'a rejected move leaves the default to the host');
  },
  async 'direct shadow-root mount'(p) {
    await p.evaluate("embeddedTabs.querySelector('[data-testid=one]').focus()");
    assert.equal(await p.evaluate('embeddedTabs.activeElement.dataset.testid'),'one');
    await p.evaluate("addEventListener('keydown',e=>self.consumed=e.defaultPrevented,{once:true})");
    await key(p,'ArrowRight');
    assert.equal(await p.evaluate('embeddedTabs.activeElement.dataset.testid'),'two','arrow focus within the direct shadow-root mount');
    assert.equal(await p.evaluate('consumed'),true,'a successful move cancels scrolling');
    const {nodes}=await p.call('Accessibility.getFullAXTree');
    const focused=nodes.filter(n=>!n.ignored&&n.role?.value!=='RootWebArea'&&n.properties?.some(p=>p.name==='focused'&&p.value.value));
    assert.deepEqual(focused.map(n=>[n.role.value,n.name.value]),[['tab','Two']]);
  },
};

async function mountFragment(p, html, shadow) {
  await p.evaluate(`(()=>{
    const mount=document.createElement('div');
    mount.id='mount';
    document.body.append(mount);
    const root=${shadow} ? mount.attachShadow({mode:'open'}) : mount;
    self.embeddedTabs=root;
    const template=document.createElement('template');
    template.innerHTML=${JSON.stringify(html)};
    const scripts=[...template.content.querySelectorAll('script')];
    for(const script of scripts)script.remove();
    root.append(template.content);
    for(const source of scripts){
      const script=document.createElement('script');
      script.text=source.text;
      root.append(script);
    }
  })()`);
  await settle(p);
}

async function canceled(p, name, id, modifiers = 0) {
  await p.evaluate(`self.keyCanceled=new Promise(done=>addEventListener('keydown',
    e=>setTimeout(()=>done(e.defaultPrevented),0),{once:true,capture:true}));void 0`);
  await key(p, name, id, modifiers);
  return p.evaluate('keyCanceled');
}

const first = {
  async 'cold link with scripting disabled'(p, origin) {
    await p.call('Emulation.setScriptExecutionDisabled', {value:true});
    await p.navigate(origin+'/');
    await p.call('Emulation.setScriptExecutionDisabled', {value:false});
    await walk(p, 'before','one','two','after');
    await keyFrom(p,'two', 'Enter');
    await p.evaluate(`new Promise((done,fail)=>{
      const deadline=performance.now()+2000;
      function check(){if(location.pathname==='/two')done(true);
        else if(performance.now()>deadline)fail(Error('Enter did not open the link'));
        else requestAnimationFrame(check)}
      check();
    })`);
  },

  async 'authored ancestor receives arrow and leaves next tab reachable'(p) {
    await p.evaluate(`${node('tabs')}.addEventListener('keydown',e=>{
      if(e.key==='ArrowRight'){self.authoredKey=e.key;e.stopPropagation()}
    },true)`);
    await keyFrom(p,'one', 'ArrowRight', 'one');
    assert.equal(await p.evaluate('authoredKey'), 'ArrowRight');
    await walk(p, 'before','one','two','inner-0');
  },

  async 'closed dialog opens and a hidden selected tab leaves its peer reachable'(p) {
    await p.evaluate(`${node('dialog')}.showModal()`);
    await walk(p, 'close','late-one','late-two');
    await p.evaluate(`${node('dialog')}.close()`);
    await walk(p, 'after','covered-two','inert-two');
  },

  async 'native field selection and select movement'(p) {
    await p.evaluate(`(()=>{
      const field=Object.assign(document.createElement('input'),{value:'abc'});
      field.dataset.testid='field';${node('one')}.append(field);
      field.focus();field.setSelectionRange(0,0);
    })()`);
    assert.equal(await canceled(p,'ArrowRight','field',8),false);
    assert.equal(await p.evaluate(`${node('field')}.selectionEnd`),1);
    assert.equal(await canceled(p,'ArrowRight','field'),false);
    assert.equal(await p.evaluate(`${node('field')}.selectionStart`),1);
    await p.evaluate(`(()=>{
      const field=document.createElement('select');field.dataset.testid='select';field.size=2;
      field.add(new Option('One'));field.add(new Option('Two'));field.selectedIndex=0;
      ${node('one')}.append(field);${node('tabs')}.ariaOrientation='vertical';field.focus();
    })()`);
    assert.equal(await canceled(p,'ArrowDown','select'),false);
    assert.equal(await p.evaluate(`${node('select')}.selectedIndex`),1);
    await walk(p, 'one','field','select','two');
  },

  async 'moved wrapper and newly authored negative index'(p) {
    await p.evaluate(`(()=>{
      ${node('after')}.before(${node('wrapper')});
      const foreign=document.createElement('button');
      foreign.dataset.testid='foreign';foreign.role='tab';foreign.tabIndex=-1;foreign.ariaSelected='true';
      ${node('tabs')}.prepend(foreign);
    })()`);
    assert.equal(await index(p,'foreign'),'-1');
    assert.equal(await index(p,'two'),null);
    await walk(p, 'inner-7','two','after');
  },

  async 'canceled Tab exposes the native indices inside the event'(p) {
    await p.evaluate(`document.addEventListener('keydown',e=>{
      if(e.key==='Tab'){
        self.entryIndices=[${node('one')}.getAttribute('tabindex'),${node('two')}.getAttribute('tabindex')];
        e.preventDefault();
      }
    },{once:true})`);
    await keyFrom(p,'two','Tab','two');
    assert.deepEqual(await p.evaluate('entryIndices'),[null,null]);
    await walk(p, 'before','one','two','inner-0');
  },

  async 'one candidate preserves native overflow scrolling'(p) {
    await overflow(p, false);
    await focus(p,'one');
    for (const name of ['Home','End']) assert.equal(await canceled(p,name,'one'),false);
    assert.equal(await canceled(p,'ArrowRight','one'),false);
    await scrolled(p);
    await walk(p,'before','one','after');
  },

  async 'nested tab order stays independent of arrow lookup'(p) {
    const count = await p.evaluate(`${node('inner')}.children.length`);
    assert.ok(count===8 || count===64, 'nested member count');
    await walk(p, 'one','two', ...Array.from({length:count},(_,i)=>`inner-${i}`), 'after');
    await arrow(p, 'one', 'ArrowRight', 'two');
  }
};

const second = {
  async 'selection removed, hidden, disabled or made inert and a new tab added'(p) {
    await p.evaluate(`${node('one')}.style.display='none'`);
    await walk(p, 'before','two','inner-0');
    await p.evaluate(`${node('one')}.style.removeProperty('display')`);
    for (const property of ['disabled','inert']) {
      await p.evaluate(`${node('one')}.${property}=true`);
      await walk(p, 'before','two','inner-0');
      await p.evaluate(`${node('one')}.${property}=false`);
    }
    await p.evaluate(`(()=>{
      ${node('one')}.remove();
      const added=document.createElement('button');added.role='tab';added.dataset.testid='added';
      ${node('wrapper')}.prepend(added);
    })()`);
    await walk(p, 'before','added','two','inner-0');
  },

  async 'inert tab and effectively disabled fieldset leave the peer reachable'(p) {
    await walk(p,'covered-two','inert-two');
    await p.evaluate(`(()=>{
      const fieldset=document.createElement('fieldset');fieldset.disabled=true;
      const first=${node('one')};first.replaceWith(fieldset);fieldset.append(first)
    })()`);
    await walk(p, 'before','two','inner-0');
  },

  async 'reparented link, changed role, and later author index'(p) {
    await p.evaluate(`${node('one')}.after(${node('two')});${node('two')}.role='link'`);
    await walk(p, 'before','one','two','inner-0');
    await p.evaluate(`${node('after')}.after(${node('two')});${node('two')}.role='tab';${node('two')}.tabIndex=-3`);
    await walk(p, 'inner-7','after','covered-two');
    assert.equal(await index(p,'two'),'-3');
    await p.evaluate(`${node('two')}.removeAttribute('tabindex')`);
    await walk(p, 'inner-7','after','two','covered-two');
  },

  async 'window or target consumes arrow but Tab still reaches both tabs'(p) {
    for (const handler of ["addEventListener('keydown',e=>e.stopImmediatePropagation(),{capture:true,once:true})",
      `${node('one')}.addEventListener('keydown',e=>e.preventDefault(),{once:true})`]) {
      await p.evaluate(handler);
      await keyFrom(p,'one','ArrowRight','one');
      await walk(p, 'before','one','two','inner-0');
    }
  },

  async 'ARIA disabled link stays in Tab order and retains native activation'(p) {
    await p.evaluate(`${node('two')}.ariaDisabled='true'`);
    await walk(p, 'before','one','two','inner-0');
    await focus(p,'one');
    assert.equal(await canceled(p,'ArrowRight','one'),false);
    await p.evaluate(`${node('two')}.addEventListener('click',e=>{self.linkReached=true;e.preventDefault()})`);
    await keyFrom(p,'two','Enter','two');
    assert.equal(await p.evaluate('linkReached'),true);
  },

  async 'overflow with a second tab keeps both native Tab stops'(p) {
    await overflow(p, true);
    await p.evaluate(`${node('one')}.addEventListener('keydown',e=>e.stopPropagation(),{once:true})`);
    await focus(p,'one');
    assert.equal(await canceled(p,'ArrowRight','one'),false);
    await scrolled(p);
    await walk(p, 'before','one','two','after');
    await arrow(p,'one','ArrowRight','two');
  },

  async 'generic wrapper does not gain a stop before its link'(p) {
    await p.evaluate(`${node('two')}.removeAttribute('role');${node('wrapper')}.role='tab'`);
    await walk(p, 'before','one','two','inner-0');
    await focus(p,'one');
    assert.equal(await canceled(p,'ArrowRight','one'),false);
    assert.equal(await index(p,'wrapper'),null);
  },

  async 'typing and Tab from a deeply wrapped tab preserve native order'(p) {
    await p.evaluate(`(()=>{
      let parent=${node('wrapper')};
      const link=parent.firstElementChild;
      for(let depth=0;depth<64;depth++)parent=parent.appendChild(document.createElement('div'));
      parent.append(link);
    })()`);
    await focus(p,'one');
    assert.equal(await canceled(p,'KeyA','one'),false);
    await walk(p, 'before','one','two','inner-0');
  }
};

// Tab enters an open menu from its button. The browser picks the destination of each Tab, and
// then every menu that lost the focus closes.
async function menus(p) {
  await focus(p, 'one');
  assert.equal(await canceled(p, 'ArrowRight', 'one'), false, 'a shared tab that hears its keys keeps its arrows');
  const open = () => p.evaluate("[...document.querySelectorAll(':popover-open')].map(n=>n.id)");
  // The opened menu gets its Tab stop in the toggle event, which the browser queues.
  const show = id => p.evaluate(`new Promise(done=>{
    const opened=e=>{if(e.newState==='open'){removeEventListener('toggle',opened,true);done()}};
    addEventListener('toggle',opened,true);
    ${node(id)}.focus({preventScroll:true});${node(id)}.click();
  })`);
  for (const [buttons, from, modifiers, to, left] of [
    [['menu-button'], 'menu-button', 0, 'cut', ['menu']],
    [['single-button'], 'single-button', 0, 'only', ['single']],
    [['menu-button'], 'cut', 0, 'single-button', []],
    [['menu-button'], 'cut', 8, 'menu-button', []],
    [['menu-button','more-button'], 'paste', 0, 'single-button', []],
    [['menu-button','more-button'], 'paste', 8, 'more-button', ['menu']],
    [['menu-button','find-button'], 'find-button', 0, 'next', ['menu','find']],
    [['menu-button','find-button'], 'next', 0, 'single-button', []],
    [['single-button'], 'only', 0, 'pinned-button', []],
    [['menu-button','note-button'], 'note-button', 0, 'write', ['menu','note']],
    [['menu-button','note-button'], 'write', 0, 'single-button', ['note']],
    [['pinned-button'], 'kept', 0, 'own-button', ['pinned']],
    [['own-button'], 'held', 0, 'after', []],
  ]) {
    await p.evaluate("document.querySelectorAll(':popover-open').forEach(n=>n.hidePopover())");
    for (const id of buttons) await show(id);
    await focus(p, from);
    await key(p, 'Tab', to, modifiers);
    assert.deepEqual(await open(), left, `open popovers after Tab from ${from} (${modifiers})`);
  }
  await show('menu-button');
  await focus(p, 'cut');
  await p.evaluate("window.addEventListener('keydown',e=>e.preventDefault(),{once:true})");
  await key(p, 'Tab', 'cut');
  await focus(p, 'after');
  assert.deepEqual(await open(), ['menu'], 'a canceled Tab closes nothing');
  await focus(p, 'cut');
  await p.evaluate(`window.addEventListener('keydown',e=>{${node('after')}.focus();e.preventDefault()},{once:true})`);
  await key(p, 'Tab', 'after');
  assert.deepEqual(await open(), ['menu'], 'an action that moves the focus closes nothing');
  await focus(p, 'cut');
  await p.evaluate(`for(const type of ['keydown','keyup'])${node('cut')}.dispatchEvent(new KeyboardEvent(type,{key:'Tab',bubbles:true}));${node('after')}.focus()`);
  assert.deepEqual(await open(), ['menu'], 'a Tab that moved nothing is forgotten');
  // Alt+Tab switches windows, but moves the focus to a button in Safari.
  for (const [init, target, left] of [
    ['altKey:true', null, ['menu']],
    ['isComposing:true', 'after', ['menu']],
    ['altKey:true', 'after', []],
  ]) {
    await focus(p, 'cut');
    await p.evaluate(`${node('cut')}.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',bubbles:true,${init}}));
      ${target ? node(target)+'.focus()' : node('cut')+'.blur()'}`);
    assert.deepEqual(await open(), left, `${init}, then focus on ${target}`);
  }
  await show('own-button');
  await focus(p, 'held');
  await p.evaluate(`${node('after')}.tabIndex=-1`);
  await key(p, 'Tab');
  assert.deepEqual(await open(), [], 'Tab off the page closes the menu');
}

// The routes share one script, whichever of them loaded first.
async function menuKeys(p) {
  const visitRadiosFromMenu = async () => {
    await keyFrom(p,'menu-button','Enter');
    await focus(p, 'cut');
    for (const name of ['End', 'ArrowDown']) {
      await key(p, name, 'cut');
      assert.equal(await p.evaluate(`${node('seen')}.textContent`), name, 'the app handles the key');
    }
    await key(p, 'Tab', 'copy');
    await key(p, 'Tab', 'after');
    assert.equal(await p.evaluate("document.querySelector(':popover-open')"), null, 'Tab closes the menu');
    await visit('other-link', 'small');
  };
  const visit = async (link, shown) => {
    await click(p, link);
    await fixtureReady(p, shown, `!!${node(shown)}`);
  };
  await p.evaluate('self.firstDocument = true');
  if (await p.evaluate("location.pathname==='/'")) await visitRadiosFromMenu();
  await keyFrom(p,'small','ArrowRight','large');
  await visit('home-link', 'cut');
  await visitRadiosFromMenu();
  await keyFrom(p,'small','ArrowRight','large');
  assert.equal(await p.evaluate('self.firstDocument'), true, 'every visit stays in one document');
}

async function overflow(p, two) {
  await p.evaluate(`Object.assign(${node('tabs')}.style,{width:'120px',overflow:'auto',display:'block'});
    Object.assign(${node('one')}.style,{width:'900px'});
    ${node('inner')}.hidden=true;${node('inner')}.style.display='none';
    ${node('wrapper')}.style.display=${two ? "''" : "'none'"};`);
}
async function scrolled(p) {
  assert.ok(await p.evaluate(`new Promise(done=>setTimeout(()=>done(${node('tabs')}.scrollLeft>0),240))`),
    'the overflowing list scrolled');
}

async function arrow(p, from, name, to) {
  await focus(p,from);
  const selection = await selectionWithin(p,from);
  assert.equal(await canceled(p,name,to),true,'arrow cancels the default after moving focus');
  assert.deepEqual(await selectionWithin(p,from),selection,'arrow preserves every tab selection');
  assert.equal(await index(p,to),null,'arrow leaves the destination in native Tab order');
}

async function listeners(p,target) {
  const {result}=await p.call('Runtime.evaluate',{expression:target});
  const {listeners}=await p.call('DOMDebugger.getEventListeners',{objectId:result.objectId});
  return listeners.filter(({type})=>type==='keydown'||type==='focusin')
    .map(({type,useCapture})=>[type,useCapture]);
}
async function oneListener(p) {
  assert.deepEqual(await listeners(p,'document'),[['keydown',false]],'one bubble arrow listener');
}

async function directions(p) {
  await arrow(p,'one','ArrowRight','two');
  await arrow(p,'one','ArrowLeft','two');
  await p.evaluate(`${node('tabs')}.style.direction='rtl';${node('tabs')}.append(${node('inner')});`);
  // A third outer member distinguishes previous from next.
  await p.evaluate(`(()=>{
    const third=document.createElement('button');third.role='tab';third.dataset.testid='third';
    ${node('tabs')}.append(third);
  })()`);
  await arrow(p,'one','ArrowRight','third');
  await arrow(p,'one','ArrowLeft','two');
  await p.evaluate(`${node('tabs')}.ariaOrientation='vertical'`);
  await arrow(p,'one','ArrowDown','two');
  await arrow(p,'one','ArrowUp','third');
  await focus(p,'one');
  for (const modifiers of [1,2,4,8]) assert.equal(await canceled(p,'ArrowDown','one',modifiers),false);
  assert.equal(await canceled(p,'ArrowRight','one'),false);
  assert.equal(await p.evaluate("document.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowLeft',bubbles:true,cancelable:true}))"),true);
  await oneListener(p);
}

async function liveMembers(p) {
  await p.evaluate(`(()=>{
    const list=${node('tabs')};
    for (const [id, tag, disabled] of [
      ['aria-disabled','button',true], ['native-disabled','button'], ['hidden','button'],
      ['inert','button'], ['unpainted','button'], ['unlinked','a'], ['generic','div'], ['last','button'],
    ]) {
      const tab=document.createElement(tag);
      tab.role='tab';tab.dataset.testid=id;tab.textContent=id;
      if(disabled)tab.ariaDisabled='true';
      if(id==='native-disabled')tab.disabled=true;
      if(id==='hidden')tab.style.visibility='hidden';
      if(id==='inert')tab.inert=true;
      if(id==='generic')tab.tabIndex=0;
      if(id==='unpainted'){
        const group=list.appendChild(document.createElement('div'));
        group.append(tab);
        tab.getBoundingClientRect();
        group.style.contentVisibility='hidden';
      }else list.append(tab);
    }
  })()`);
  await keyFrom(p,'two','Tab','inner-0');
  await arrow(p,'two','ArrowRight','last');
  await arrow(p,'aria-disabled','ArrowLeft','two');
  await arrow(p,'aria-disabled','ArrowRight','last');
  await keyFrom(p,'inner-7','Tab','aria-disabled');
  await p.evaluate(`(()=>{
    const last=${node('last')}, replacement=last.cloneNode(true);
    replacement.dataset.testid='replacement';last.replaceWith(replacement);
  })()`);
  assert.equal(await canceled(p,'ArrowRight','replacement'),true,'the second press reads the changed list');
  await arrow(p,'replacement','ArrowRight','one');
  await p.evaluate(`(()=>{
    const editor=document.createElement('span');
    editor.contentEditable='true';editor.dataset.testid='editor';editor.textContent='abc';
    ${node('one')}.append(editor);
    editor.focus();
    getSelection().collapse(editor.firstChild,0);
  })()`);
  assert.equal(await canceled(p,'ArrowRight','editor'),false);
  assert.equal(await p.evaluate('getSelection().focusOffset'),1,'the native editor moves its caret');
}

// The menu moves focus when the browser delivers toggle.
async function menuKey(p,from,name,expected,why=name) {
  await keyFrom(p,from,name);
  await settle(p);
  assert.equal(await active(p),expected,why);
}

async function keyFrom(p,from,name,to) {
  await focus(p,from);
  await key(p,name,to);
}

// A press can query only its list, test at most N-1 other members and focus once.
async function arrowWork(p, count, kind, mode) {
  if(kind==='local-late')await click(p,'show');
  // The first key hydrates the cold page. Measure the inserted tabs after that turn.
  if(kind==='routed-history')await arrow(p,'role-tab-home','ArrowRight','role-tab-search');
  await p.evaluate(`(()=>{
    const list=document.querySelector('${kind==='local-fragment'?'#mount ':''}[role=tablist]');
    const makeTab=(i)=>Object.assign(document.createElement('button'),{role:'tab',textContent:'Tab '+i});
    const tabs=Array.from({length:${count}},(_,i)=>{
      const x=makeTab(i);x.dataset.testid='work-'+i;
      if(i>0&&i<${count}-1)x.ariaDisabled='true';
      return x;
    });
    const nested=document.createElement('div');nested.role='tablist';
    const closed=document.createElement('dialog');
    for(const tree of [nested,closed])for(let i=0;i<512;i++)tree.append(makeTab(i));
    list.replaceChildren(...tabs);
    tabs[0].after(nested,closed);
    self.arrowList=list;
    self.arrowWork=Array(7).fill(0);
    const record=(object,name,index,applies=()=>true)=>{
      const original=object[name];
      object[name]=function(...args){
        if(applies(this,args))arrowWork[index]++;
        return original.apply(this,args);
      };
    };
    for(const name of ['querySelector','querySelectorAll','getElementById','getElementsByTagName','getElementsByClassName','getElementsByName'])
      record(Document.prototype,name,0);
    record(Element.prototype,'querySelectorAll',1);
    record(window,'getComputedStyle',2,(_,args)=>args[0]===list);
    for(const name of ['closest','matches'])record(Element.prototype,name,3,n=>n.getAttribute('role')==='tab');
    record(Element.prototype,'checkVisibility',4);
    record(HTMLElement.prototype,'focus',5);
    const boxes=Element.prototype.getClientRects;
    Element.prototype.getClientRects=function(){
      const rects=boxes.call(this);
      arrowWork[4]++;arrowWork[6]+=rects.length;
      return rects;
    };
    addEventListener('keydown',()=>{self.arrowBegin=performance.now()},true);
    addEventListener('keydown',()=>{self.arrowMs=performance.now()-arrowBegin});
  })()`);
  async function check() {
    await focus(p,'work-0');
    await p.evaluate('arrowWork.fill(0)');
    assert.equal(await canceled(p,'ArrowRight',`work-${count-1}`),true);
    const [documentQueries,listQueries,direction,eligible,rendering,attempts,rects]=await p.evaluate('arrowWork');
    assert.equal(documentQueries,0,'arrow does no document query');
    assert.equal(listQueries,1,'one list query per arrow');
    assert.ok(direction<=1 && eligible<=count+(kind==='local-fragment'?2:1) && rendering<=2*(count-1),
      'only members of this list reach eligibility and rendering checks');
    assert.ok(rects<=count-1,'the single-box fixture examines at most one box per candidate');
    assert.equal(attempts,1,'one focus attempt on the rendered destination');
    return await p.evaluate('arrowMs');
  }
  const ms=await check();
  console.info(`TAB_ARROW_WORK ${mode}/${kind}/${count}: ${await p.evaluate('arrowWork')} ${ms.toFixed(2)} ms`);
  await focus(p,'work-0');
  await p.evaluate('arrowWork.fill(0)');
  assert.equal(await canceled(p,'ArrowRight','work-0',8),false);
  assert.deepEqual(await p.evaluate('arrowWork'),Array(7).fill(0),'a modified arrow does no list work');
  await p.evaluate(`(()=>{
    const query=Element.prototype.querySelectorAll;
    Element.prototype.querySelectorAll=function(...args){
      if(this===arrowList)document.querySelectorAll('[role=tab]');
      return query.apply(this,args);
    };
  })()`);
  await assert.rejects(check,{code:'ERR_ASSERTION',actual:1,expected:0,message:/no document query/});
}

async function history(p) {
  const home='role-tab-home', search='role-tab-search';
  async function state(id) {
    assert.equal(await selected(p),id,JSON.stringify(await p.evaluate(
      '({url:location.pathname,entries:navigation.entries().map(e=>e.url)})')));
    assert.equal(await index(p,home),null);
    assert.equal(await index(p,search),null);
    await walk(p,home,search,'load');
    await arrow(p,home,'ArrowRight',search);
  }
  await state(home);
  await click(p,'refuse');
  await settle(p);
  await state(home);
  await click(p,search);
  await settle(p);
  await state(search);
  for (const [verb,id] of [['back',home],['forward',search]]) {
    await p.evaluate(`history.${verb}()`);
    await settle(p);
    await state(id);
  }
  await p.reload();
  await settle(p);
  await state(search);
}

export function tabStopTests({test,tab,afterAll}) {
  let output, built;
  afterAll(()=>{if(output&&!process.env.EXACT_TAB_STOP_PUBLICATIONS)rmSync(output,{recursive:true,force:true});});
  async function fixtures() {
    if(process.env.EXACT_TAB_STOP_PUBLICATIONS){output=process.env.EXACT_TAB_STOP_PUBLICATIONS;return;}
    output=mkdtempSync(join(tmpdir(),'exact-tab-stops-'));
    const child=Bun.spawn(['cargo','test','-q','-p','exact-web-routes-check','--release','tab_stop_publications','--','--ignored','--nocapture'],
      {env:{...process.env,CARGO_INCREMENTAL:'0',EXACT_TAB_STOPS:output},stdout:'inherit',stderr:'inherit'});
    assert.equal(await child.exited,0,'tab list fixture publication');
  }
  async function serve(kind,mode,run,navigate=true,seed,errors=[]) {
    await (built??=fixtures());
    const site=join(output,kind,mode);
    const handler=(req,res)=>{
      if(kind.startsWith('routed'))return serveStatic(site,req,res);
      res.setHeader('Content-Type','text/html');
      const html=readFileSync(join(site,'index.html'),'utf8');
      if(kind!=='local-fragment'){res.end(html);return;}
      res.end(`<!doctype html><div role="tablist"><button role="tab" data-testid="host-one">Host one</button>
        <button role="tab" data-testid="host-two">Host two</button></div>
        <div id="mount">${html}</div>
        <div id="second">${readFileSync(join(output,'local-fragment-second',mode,'index.html'))}</div>`);


    };
    await siteFor(handler,async origin=>{
      const p=await tab();
      try {
        if(seed)await p.call('Page.addScriptToEvaluateOnNewDocument',{source:`(()=>{
          const add=document.addEventListener;
          document.addEventListener=function(type,listener,options) {
            if(type!=='keydown')return add.call(this,type,listener,options);
            if(${JSON.stringify(seed)}==='capture')return add.call(this,type,listener,true);
            if(${JSON.stringify(seed)}==='noop')return add.call(this,type,()=>{},options);
          };
        })()`});
        if (navigate) {await p.navigate(origin+'/');await settle(p);}
        if (kind.startsWith('local-static')) await p.evaluate(`(()=>{
          const button=${node('two')};
          const link=document.createElement('a');
          link.href='/';link.role='tab';link.dataset.testid='two';link.textContent=button.textContent;
          button.replaceWith(link);
        })()`);
        await run(p,origin);
        assert.deepEqual(p.errors().map(({exceptionDetails:d})=>d.exception?.description?.split('\n',1)[0]??d.text),errors);
      } finally {await p.close();}
    });
  }
  for(const kind of ['local-header','local-component']){
    test(`tab lists drag in a header/${kind}`,()=>serve(kind,'release',headerDrag({node,mouseClick})),300000);
  }

  test('tab lists a script can open a dialog on the first press',()=>serve('inline-dialog','release',async p=>{
    await p.evaluate(`${node('sort')}.click()`);
    assert.equal(await p.evaluate(`${node('presses')}.textContent`),'1');
    assert.equal(await p.evaluate("document.querySelector('dialog').matches(':modal')"),true);
  }),300000);
  test('tab lists a scripted first press resolves mounted targets once',async()=>{
    for(const [id,attr,open] of [['sort','commandfor',':modal'],['info','popovertarget',':popover-open']]){
      await serve('inline-mounted','release',async p=>{
        const button=node(id);
        assert.equal(await p.evaluate(`${button}.hasAttribute('data-exact-ref-${attr}')`),true);
        await p.evaluate("self.openings=0;document.addEventListener('beforetoggle',e=>{if(e.newState==='open')openings++},true)");
        await p.evaluate(`${button}.click()`);
        assert.equal(await p.evaluate(`${node('presses')}.textContent`),'1',attr);
        assert.equal(await p.evaluate('openings'),1,attr);
        assert.equal(await p.evaluate(`!!document.querySelector('${open}')`),true,attr);
      });
    }
  },300000);
  for(const [kind,name,item] of [
    ['routed-menu','Enter','name'],['routed-menu','ArrowUp','date'],
    ['routed-menu','intercepted Up then Enter','name'],
    ['routed-menu','ArrowDown ArrowDown','name'],
    ['routed-split','ArrowUp','date'],['routed-split','ArrowDown ArrowDown','name'],
    ['routed-split','ArrowDown ArrowUp','date'],['routed-split','Enter ArrowUp','date'],
    ['routed-dialog','Enter','dialog-field'],
    ['routed-command','Enter','name'],['routed-mouse','mouse','name'],['routed-wake','mouse','sort']
  ]){
    test(`tab lists press before the script loads/${kind}/${name}`,async()=>{
      await (built??=fixtures());
      const wake=kind==='routed-wake',initial=wake?'':'0';
      const site=join(output,kind,'release'),held=Promise.withResolvers();
      await siteFor(async(req,res)=>{
        if(req.url.startsWith('/regions/'))await held.promise;
        return serveStatic(site,req,res);
      },async origin=>{
        const p=await tab();
        try {
          if(wake)await p.navigate(origin+'/');
          else{
            // Only split pages always load a module on Home. Hold the other scripts on Search.
            const path=kind==='routed-split'?'/':'/search';
            await p.call('Page.navigate',{url:origin+path});
            await fixtureReady(p,'button',`document.readyState!=='loading'&&!!${node('sort')}`);
          }
          await p.evaluate("self.openings=0;document.addEventListener('beforetoggle',e=>{if(e.newState==='open')openings++},true)");
          if(name==='mouse')await mouseClick(p,'sort');
          else{
            await focus(p,'sort');
            if(name==='intercepted Up then Enter'){
              await p.evaluate("document.addEventListener('click',e=>{e.preventDefault();e.stopPropagation()},{capture:true,once:true})");
              await key(p,'ArrowUp','sort');
              await key(p,'Enter','sort');
            }else for(const press of name.split(' '))await key(p,press,'sort');
            await key(p,'KeyA','sort');
            // The stopped Down must not run ahead of the button action that loads next.
            if(kind==='routed-split'&&name==='ArrowUp'){
              await p.evaluate(`${node('sort')}.parentNode.addEventListener('keydown',e=>e.stopPropagation(),{capture:true,once:true})`);
              await key(p,'ArrowDown','sort');
            }
          }
          const presses=`${node('presses')}.textContent`;
          assert.equal(await p.evaluate(presses),initial);
          const opened=kind==='routed-dialog'?':modal':':popover-open';
          assert.equal(await p.evaluate(`!!document.querySelector('${opened}')`),false);
          held.resolve();
          await fixtureReady(p,'press',`${presses}!==${JSON.stringify(initial)}`);
          await settle(p);
          assert.equal(await p.evaluate(presses),'1');
          assert.equal(await p.evaluate('openings'),1);
          const target=kind==='routed-command'||kind==='routed-dialog'?'commandForElement':'popoverTargetElement';
          assert.equal(await p.evaluate(`${node('sort')}.${target}.matches('${opened}')`),true);
          assert.equal(await active(p),item);
          if(kind==='routed-split'&&name==='ArrowUp'){
            await p.evaluate(`${node('sort')}.popoverTargetElement.hidePopover()`);
            await menuKey(p,'sort','ArrowUp','sort','the loaded action cancels the next Up');
          }
          assert.deepEqual(p.errors(),[]);
        } finally {held.resolve();await p.close();}
      });
    },300000);
  }
  test('tab lists release focus bytes stay under the ceiling',async()=>{
    await (built??=fixtures());
    const plain=readFileSync(join(output,'local-fragment-recovery','release','index.html'),'utf8');
    assert.ok(!plain.includes('aria-controls'),'a list without panels omits panel recovery');
    const {tab_focus:{brotli:ceiling}}=Bun.TOML.parse(
      readFileSync(new URL('../../ratchets/tab_focus.toml',import.meta.url),'utf8'));
    const brotli=body=>brotliCompressSync(body,{params:{
      [constants.BROTLI_PARAM_QUALITY]:11,[constants.BROTLI_PARAM_LGWIN]:22,
    }}).length;
    const roving=readFileSync(join(output,'routed-roving','release','index.html'),'utf8');
    assert.match(roving,/new MutationObserver/);
    assert.doesNotMatch(roving,/popoverTargetElement|:popover-open|hidePopover/);
    for(const kind of ['routed-history','local-static','local-live']){
      const file=kind==='routed-history'?'search/index.html':'index.html';
      const page=readFileSync(join(output,kind,'release',file),'utf8');
      const scripts=[...page.matchAll(/<script(?: data-exact-tabs)?>document\.addEventListener\((?:'keydown'|"keydown"),[\s\S]*?<\/script>/g)];
      assert.equal(scripts.length,1,`${kind} emits one arrow helper`);
      const [script]=scripts[0];
      const baseline=once(page,script,'');
      // A module's name is a hash of its text. The growth of one helper differs by over 50 bytes from name to name, so take the median over fixed names.
      const names=[...new Set([...page.matchAll(/regions\/([\w-]{43})\.js/g)].map(match=>match[1]))];
      assert.equal(names.length,kind==='routed-history'?1:0,`${kind} names its modules`);
      // The padded spelling of an integrity goes first: a path can be the same text without the padding.
      const named=(body,i)=>names.reduce((text,name,n)=>['base64','base64url'].reduce((text,form)=>
        text.replaceAll(Buffer.from(name,'base64url').toString(form),createHash('sha256').update(`${n}/${i}`).digest(form)),text),body);
      const growth=body=>Array.from({length:names.length?31:1},(_,i)=>brotli(named(body,i))-brotli(named(baseline,i)))
        .sort((a,b)=>a-b).at(names.length?15:0);
      const check=body=>{
        const bytes=growth(body);
        assert.ok(bytes<=ceiling,`${kind} helper Brotli growth ${bytes} > ${ceiling}`);
        return bytes;
      };
      const bytes=check(page);
      const extra=Array.from({length:64},(_,i)=>Bun.hash(i.toString()).toString(16)).join('');
      const seeded=once(page,script,once(script,'</script>',`/*${extra}*/</script>`));
      assert.throws(()=>check(seeded),
        {code:'ERR_ASSERTION',message:/helper Brotli growth/});
      console.info(`TAB_ARROW_BYTES ${kind}: ${Buffer.byteLength(page)}/${brotli(page)} (+${Buffer.byteLength(script)}/${bytes})`);
    }
  },300000);
  for (const mode of ['release','dev']) {
    test(`tab lists guard exactly the buttons that open the menu/${mode}`,()=>serve('routed-toolbar',mode,async p=>{
      for(const [id,opens] of [
        ['tool',true],['hide',false],['show',true],['toggle',true],
        ['dismiss',false],['modal',false],['none',false],['info',false]
      ]){
        // Remove the toolbar guard to test the same button's default arrow behavior.
        const marked=await p.evaluate(`${node(id)}.hasAttribute('data-exact-keyup')`);
        await p.evaluate(`${node(id)}.removeAttribute('data-exact-keyup')`);
        await focus(p,id);
        assert.equal(await canceled(p,'ArrowUp'),opens,id);
        await settle(p);
        assert.deepEqual([marked,await active(p)],[opens,opens?'name':id],id);
        await p.evaluate("document.querySelector('[role=menu]').hidePopover()");
      }
    }),300000);
    test(`tab lists a toolbar keeps keyup when a command target disappears/${mode}`,()=>serve('routed-mounted-toolbar',mode,async p=>{
      await p.evaluate("document.getElementById('info').remove()");
      await focus(p,'info');
      assert.equal(await p.evaluate(`${node('info')}.commandForElement`),null);
      assert.equal(await p.evaluate(`${node('info')}.popoverTargetElement.id`),'sort');
      assert.equal(await canceled(p,'ArrowDown'),false);
      await settle(p);
      assert.equal(await active(p),'info');
      assert.equal(await p.evaluate(`${node('key')}.textContent`),'ArrowDown');
    }),300000);
    test(`tab lists single menu item and authored toolbar keys/${mode}`,()=>serve('routed-toolbar',mode,async p=>{
      for(const name of ['Enter','ArrowDown','ArrowUp']){
        await menuKey(p,'sort',name,'name');
        await key(p,'Enter','sort');
      }
      for(const [id,key] of [['nested','ArrowUp'],['tool','ArrowDown']]){
        await focus(p,id);
        for(const type of ['keyDown','keyUp']){
          await p.call('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode:codes[key]});
          if(type==='keyDown')await settle(p);
        }
        assert.equal(await active(p),id);
        assert.equal(await p.evaluate(`${node('key')}.textContent`),key);
      }
      await menuKey(p,'options','ArrowUp','options');
      assert.equal(await p.evaluate(`${node('key')}.textContent`),'ArrowUp');
      await key(p,'ArrowDown');
      await settle(p);
      assert.equal(await active(p),'name');
    }),300000);
    test(`tab lists leave focus set by the press action/${mode}`,()=>serve('routed-toolbar',mode,async p=>{
      await menuKey(p,'search','ArrowDown','field');
      assert.equal(await p.evaluate(`${node('search')}.popoverTargetElement.matches(':popover-open')`),true);
    }),300000);
    test(`tab lists skip control snapshots on horizontal arrows/${mode}`,()=>serve('routed-toolbar',mode,async p=>{
      await focus(p,'nested');
      await p.evaluate(`(()=>{
        const value=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');
        self.reads=0;
        Object.defineProperty(${node('field')},'value',{...value,get(){reads++;return value.get.call(this)}});
      })()`);
      await key(p,'ArrowLeft','more');
      assert.equal(await p.evaluate('reads'),0);
      await key(p,'KeyA');
      assert.ok(await p.evaluate('reads')>0,'a regular key samples the field');
    }),300000);
    test(`tab lists enter at the selected route after traversal/${mode}`,()=>serve('routed-roving',mode,async p=>{
      await click(p,'two');
      for(const [verb,id] of [[null,'two'],['back','one'],['forward','two']]){
        if(verb)await p.evaluate(`history.${verb}()`);
        await fixtureReady(p,'selected route',`${node(id)}.ariaSelected==='true'`);
        await walk(p,'before',id,'after');
      }
    }),300000);
    test(`tab lists only share a stop for panel references/${mode}`,()=>serve('local-panels',mode,async p=>{
      await walk(p,'before','two','choose','three','four','five','six');
      await key(p,'Tab','two');
      await key(p,'ArrowLeft','one');
      await key(p,'Tab','choose');
    }),300000);
    test(`tab lists outside selection moves the resting stop/${mode}`,()=>serve('local-panels',mode,async p=>{
      await key(p,'Tab','before');
      await key(p,'Tab','two');
      await key(p,'Tab','choose');
      await key(p,'Enter','choose');
      await key(p,'Tab','one',8);
    }),300000);
    test(`tab lists panel mounts and changes role/${mode}`,()=>serve('local-mounted-panels',mode,async p=>{
      await walk(p,'change','one','two','after');
      await click(p,'toggle');
      await walk(p,'change','two','after');
      await click(p,'change');
      await walk(p,'change','one','two','after');
      await click(p,'change');
      await walk(p,'change','two','after');
      await click(p,'toggle');
      await walk(p,'change','one','two','after');
    }),300000);
    test(`tab lists panel links can disappear and return/${mode}`,()=>serve('local-panels',mode,async p=>{
      await p.evaluate(`${node('one')}.removeAttribute('aria-controls');${node('two')}.setAttribute('aria-controls','hint')`);
      await walk(p,'before','one','two','choose');
      await p.evaluate(`${node('two')}.setAttribute('aria-controls','two')`);
      await walk(p,'before','two','choose');
      await p.evaluate("document.getElementById('two').id='other'");
      await walk(p,'before','one','two','choose');
      await p.evaluate("document.getElementById('other').id='two'");
      await walk(p,'before','two','choose');
      await p.evaluate("self.panel=document.getElementById('two');panel.remove()");
      await walk(p,'before','one','two','choose');
      await p.evaluate("document.body.append(panel)");
      await walk(p,'before','two','choose');
    }),300000);
    test(`tab lists panel entry after focus moves to a nested list/${mode}`,()=>serve('local-panels',mode,async p=>{
      await p.evaluate(`${node('one')}.parentNode.append(${node('three')}.parentNode)`);
      await keyFrom(p,'one','Tab','three');
      await key(p,'Tab','two',8);
    }),300000);
    for(const [name,run] of Object.entries(recovery)){
      test(`tab lists recovery ${name}/${mode}`,()=>serve('local-recovery',mode,run),300000);
    }
    const dialogs=dialogRecovery({node,active,key,keyFrom,mouseClick,stop,settle});
    for(const [name,run] of Object.entries(dialogs)){
      test(`tab lists dialog ${name}/${mode}`,()=>serve('local-confirm',mode,run),300000);
    }
    const tools={node,focus,key,canceled,settle,walk};
    for(const [name,run] of Object.entries(widgetKeys(tools))){
      test(`tab lists widget keys ${name}/${mode}`,()=>serve('local-widgets',mode,run),300000);
    }
    test(`tab lists widget keys an app's own keys stay/${mode}`,()=>serve('local-keyed-widgets',mode,keyedWidgets(tools)),300000);
    for(const kind of ['tabs','groups']){
      test(`tab lists widget keys inside an action, ${kind}/${mode}`,()=>serve(`local-wrapped-${kind}`,mode,
        wrappedGroups(tools,kind==='groups')),300000);
    }
    test(`tab lists widget keys inside an action in a shadow root/${mode}`,()=>serve('local-static',mode,async p=>{
      await mountFragment(p,readFileSync(join(output,'local-fragment-wrapped',mode,'index.html'),'utf8'),true);
      await p.evaluate(`embeddedTabs.querySelector('[data-testid=tab-one]').focus()`);
      for(const id of ['tab-two','tab-three','tab-one']){
        await key(p,'ArrowRight');
        assert.equal(await p.evaluate('embeddedTabs.activeElement?.dataset.testid'),id);
      }
    }),300000);
    test(`tab lists widget keys in a shadow root/${mode}`,()=>serve('local-static',mode,async p=>{
      await mountFragment(p,readFileSync(join(output,'local-fragment-widgets',mode,'index.html'),'utf8'),true);
      const inside=()=>p.evaluate('embeddedTabs.activeElement?.dataset.testid');
      for(const [from,to] of [['own-one','own-two'],['own-a','own-b'],['open','save']]){
        await p.evaluate(`embeddedTabs.querySelector('[data-testid=${from}]').focus()`);
        const menu=from==='open';
        await key(p,menu?'ArrowDown':'ArrowRight');
        assert.equal(await inside(),to);
        for(const [key,id] of [['PageUp',menu?from:to],['PageDown',to]]){
          assert.equal(await canceled(p,key),menu,key);
          assert.equal(await inside(),id);
        }
      }
    }),300000);
    for(const shadow of [true,false]){
      const fragment=()=>readFileSync(join(output,'local-fragment-recovery',mode,'index.html'),'utf8');
      const first="embeddedTabs.querySelector('[data-testid=first]')";
      test(`tab lists explicit focus outside a fragment shadow=${shadow}/${mode}`,()=>serve('local-static',mode,async p=>{
        await mountFragment(p,fragment(),shadow);
        await p.evaluate(`${first}.focus();${first}.click();${node('after')}.focus()`);
        await settle(p);
        assert.equal(await active(p),'after');
      }),300000);
      test(`tab lists recovery fragment shadow=${shadow}/${mode}`,()=>serve('local-static',mode,async p=>{
        await mountFragment(p,fragment(),shadow);
        await p.evaluate(`${first}.focus()`);
        await key(p,'Enter');
        const inside='embeddedTabs.getRootNode().activeElement?.dataset.testid';
        assert.equal(await p.evaluate(inside),'last');
        await walk(p,'before','one','two','inner-0');
        const menu="embeddedTabs.querySelector('[role=menu]')";
        await p.evaluate(`document.activeElement.blur();${menu}.showPopover()`);
        await settle(p);
        assert.equal(await p.evaluate(inside),'open','a menu takes the focus from the page');
        await p.evaluate(`${menu}.hidePopover();${node('before')}.focus();${menu}.showPopover()`);
        await settle(p);
        assert.equal(await active(p),'before','a menu leaves a control outside its fragment');
      }),300000);
    }
    for(const [name,run] of Object.entries(embeddedFocus)){
      test(`tab lists ${name}/${mode}`,()=>serve(name==='direct shadow-root mount'?'local-plain':'local-static',mode,async p=>{
        const html=readFileSync(join(output,'local-fragment',mode,'index.html'),'utf8');
        await mountFragment(p,html,name==='direct shadow-root mount');
        await run(p);
      }),300000);
    }
    test(`tab lists live shadow-root mount/${mode}`,()=>serve('local-plain',mode,async p=>{
      await mountFragment(p,readFileSync(join(output,'local-fragment-live',mode,'index.html'),'utf8'),true);
      await p.evaluate(`embeddedTabs.querySelector('[data-testid=before]').click();
        embeddedTabs.querySelector('[data-testid=two]').focus()`);
      assert.equal(await p.evaluate("embeddedTabs.querySelector('[data-testid=one]').checkVisibility()"),false);
      await key(p,'ArrowLeft');
      assert.equal(await p.evaluate('embeddedTabs.activeElement.dataset.testid'),'key-tab');
    }),300000);
    for (const [name, run] of Object.entries(first)) {
      const cold = run===first['cold link with scripting disabled'];
      test(`tab lists first reading ${name}/${mode}`,
        ()=>serve(cold?'routed':'local-static',mode,run,!cold),300000);
    }
    for (const [name, run] of Object.entries(second)) {
      test(`tab lists second reading ${name}/${mode}`,()=>serve('local-static',mode,run),300000);
    }
    test(`tab lists awaits one Tab stop/${mode}`,()=>serve('local-static',mode,async p=>{
      await focus(p,'one');
      await assert.rejects(()=>key(p,'Tab','inner-0'),
        {code:'ERR_ASSERTION',actual:'two',expected:'inner-0'});
      await key(p,'Tab','inner-0');
    }),300000);
    test(`tab lists arrow focus in each direction/${mode}`,()=>serve('local-static',mode,directions),300000);
    test(`tab lists arrow focus uses live eligible members/${mode}`,()=>serve('local-static',mode,liveMembers),300000);
    test(`tab lists rejects missing and capturing arrow listeners/${mode}`,async()=>{
      await assert.rejects(()=>serve('local-static',mode,oneListener,true,'missing'),
        {code:'ERR_ASSERTION',actual:[],expected:[['keydown',false]],message:/one bubble arrow listener/});
      await assert.rejects(()=>serve('local-static',mode,async p=>{
        await oneListener(p);
        await directions(p);
      },true,'noop'),{code:'ERR_ASSERTION',actual:'one',expected:'two',message:/focus after ArrowRight/});
      await assert.rejects(()=>serve('local-static',mode,
        first['authored ancestor receives arrow and leaves next tab reachable'],true,'capture'),
        {code:'ERR_ASSERTION',actual:'two',expected:'one',message:/focus after ArrowRight/});
      await serve('local-static',mode,async p=>{
        await p.evaluate(`addEventListener('keydown',()=>{${node('two')}.ariaSelected='true'},{once:true})`);
        await assert.rejects(()=>arrow(p,'one','ArrowRight','two'),
          {code:'ERR_ASSERTION',message:/arrow preserves every tab selection/});
      });
    },300000);
    test(`tab lists nested members 64/${mode}`,()=>serve('local-static-large',mode,first['nested tab order stays independent of arrow lookup']),300000);
    for(const count of [8,64]) {
      for(const kind of [count===8?'local-static':'local-static-large','local-live','local-late','routed','routed-history','local-fragment']) {
        test(`tab lists arrow work/${kind}/${count}`,()=>serve(kind,mode,p=>arrowWork(p,count,kind,mode)),300000);
      }
    }
    test(`tab lists shared menu buttons respect group keys and keydown wrappers/${mode}`,()=>serve('local-menus',mode,async p=>{
      let heard=0;
      for(const [id,keyName,to] of [
        ['inside','ArrowDown','inside'],['grid','ArrowDown','grid'],['vertical','ArrowUp','vertical'],
        ['outside','ArrowDown','First'],['opener','ArrowDown','First'],['opener','ArrowRight','opener'],
        ['outside','ArrowUp','Last'],
      ]){
        await p.evaluate("document.getElementById('shared').hidePopover()");
        await menuKey(p,id,keyName,to,id+' '+keyName);
        assert.equal(await p.evaluate(`${node('keys')}.textContent`),String(++heard),id);
      }
      await key(p,'ArrowDown','First');
    }),300000);
    test(`tab lists a group with authored keys keeps Up and Down/${mode}`,()=>serve('local-kept-arrows',mode,async p=>{
      const kept=['grid-keyup','grid-capture','row-capture','row-shared','row-inside','vertical-capture','pair-inside','toolbar-keyup'];
      const opening=['row-free','own-capture','row-toolbar','alone','pair-alone','pair-beside','toolbar-capture','panel-button','panel-shared','dialog-button'];
      await p.evaluate(`${node('panel')}.showPopover();${node('dialog')}.show()`);
      for(const [name,item] of [['ArrowDown','name'],['ArrowUp','date']]){
        const seen={};
        for(const id of [...kept,...opening]){
          await keyFrom(p,id,name);
          await settle(p);
          seen[id]=[await active(p),await p.evaluate(`${node('heard')}.textContent`)];
          await p.evaluate("document.getElementById('sort').hidePopover()");
        }
        assert.deepEqual(seen,Object.fromEntries([...kept.map(id=>[id,[id,name]]),...opening.map(id=>[id,[item,name]])]));
      }
      await menuKey(p,'grid-keyup','Enter','name','Enter still opens the menu');
    }),300000);
    test(`tab lists a menu leaves its arrows to a shared item that hears them/${mode}`,()=>serve('local-menus',mode,async p=>{
      await keyFrom(p,'custom-button','ArrowDown','custom-button');
      await settle(p);
      assert.equal(await p.evaluate("!!document.querySelector(':popover-open')"),false);
      await click(p,'custom-button');
      await settle(p);
      await keyFrom(p,'A','ArrowDown','A');
      assert.equal(await p.evaluate(`${node('keys')}.textContent`),'1');
    }),300000);
    test(`tab lists menu popovers close behind Tab/${mode}`,()=>serve('local-menus',mode,menus),300000);
    test(`tab lists history and reload/${mode}`,()=>serve('routed-history',mode,history),300000);
    test(`tab lists authored key and live hiding/${mode}`,()=>serve('local-live',mode,async p=>{
      await keyFrom(p,'key-tab','ArrowRight','key-tab');
      assert.equal(await p.evaluate(`${node('last-key')}.textContent`),'ArrowRight');
      await key(p,'Tab','one');
      await arrow(p,'one','ArrowRight','two');
      await walk(p,'one','two','after');
      await click(p,'before');
      await walk(p,'before','key-tab','two','after');
    }),300000);
    test(`tab lists mounted by live state/${mode}`,()=>serve('local-late',mode,async p=>{
      assert.equal(await p.evaluate("document.querySelector('[role=tablist]')===null"),true);
      await click(p,'show');
      await arrow(p,'one','ArrowRight','two');
      await walk(p,'show','one','two');
    }),300000);
    for (const path of ['/','/other']) {
      test(`tab lists leave authored menu keys alone from ${path}/${mode}`,
        ()=>serve('routed-menu-keys',mode,async(p,origin)=>{
          await p.navigate(origin+path);
          await settle(p);
          await menuKeys(p);
        },false),300000);
    }
    for (const kind of ['local-dead','local-dead-live','local-fixed-roles','routed-tab-elsewhere-deferred']) {
      test(`tab lists repair excludes ${kind}/${mode}`,()=>serve(kind,mode,async p=>{
        assert.equal(await p.evaluate("document.querySelector('[role=tablist]')"),null);
        assert.deepEqual(await listeners(p,'document'),[],
          'a document without a possible list ships no helper');
      }),300000);
    }
    test(`tab lists repair reaches tabs in the full session/${mode}`,()=>serve('routed-tab-elsewhere',mode,async p=>{
      await p.evaluate('self.fullTabSession = true');
      await click(p,'elsewhere-link');
      await fixtureReady(p,'routed tab list',"location.pathname==='/other'&&!!document.querySelector('[role=tablist]')");
      assert.equal(await p.evaluate('self.fullTabSession'),true);
      assert.deepEqual(await listeners(p,'document'),[['keydown',false]]);
      await arrow(p,'one','ArrowRight','two');
    }),300000);
    for(const kind of ['local-authored','local-mixed-keys']){
      test(`tab lists repair authored keys ${kind}/${mode}`,()=>serve(kind,mode,async p=>{
        for(const [id,seen] of [['one','ArrowRight'],['list-one','List ArrowRight']]){
          await focus(p,id);
          assert.equal(await canceled(p,'ArrowRight',id),false);
          assert.equal(await p.evaluate(`${node('seen')}.textContent`),seen);
        }
        if(kind==='local-authored')assert.deepEqual(await listeners(p,'document'),[]);
        else {
          await p.evaluate(`addEventListener('keydown',e=>{
            self.afterArrow=[e.defaultPrevented,${node('seen')}.textContent];
          },{once:true})`);
          await arrow(p,'free-one','ArrowRight','free-two');
          assert.deepEqual(await p.evaluate('afterArrow'),[true,'Focused']);
        }
      }),300000);
    }
    test(`tab lists repair fragment ownership/${mode}`,()=>serve('local-fragment',mode,async p=>{
      await focus(p,'host-one');
      assert.equal(await canceled(p,'ArrowRight','host-one'),false,'the host owns its arrows');
      assert.deepEqual(await listeners(p,"document.getElementById('mount')"),[['keydown',false]]);
      assert.deepEqual(await listeners(p,"document.getElementById('second')"),[['keydown',false]]);
      await p.evaluate(`(()=>{
        const root=document.getElementById('mount');
        const helper=root.querySelector('script:last-child');
        const duplicate=document.createElement('script');duplicate.text=helper.text;root.append(duplicate);
      })()`);
      assert.deepEqual(await listeners(p,"document.getElementById('mount')"),[['keydown',false]]);
      await arrow(p,'one','ArrowRight','two');
      await p.evaluate("document.getElementById('mount').remove()");
      await arrow(p,'one','ArrowRight','two');
      await focus(p,'host-one');
      assert.equal(await canceled(p,'ArrowRight','host-one'),false);
      assert.deepEqual(await listeners(p,'document'),[]);
    }),300000);
    test(`tab lists repair one focus attempt/${mode}`,()=>serve('local-static',mode,async p=>{
      await p.evaluate(`(()=>{
        const a=${node('one')}, b=${node('two')};
        const c=document.createElement('button');c.role='tab';c.dataset.testid='third';
        ${node('tabs')}.append(c);
        self.focusTrace=[];
        a.addEventListener('blur',()=>focusTrace.push('blur'));
        b.addEventListener('focus',()=>{focusTrace.push('focus');a.focus()});
        c.addEventListener('focus',()=>focusTrace.push('third'));
      })()`);
      await focus(p,'one');
      assert.equal(await canceled(p,'ArrowRight','one'),false);
      assert.deepEqual(await p.evaluate('focusTrace'),['blur','focus']);
    }),300000);
    test(`tab lists repair IME/${mode}`,()=>serve('local-static',mode,async p=>{
      await focus(p,'one');
      const press=(options)=>p.evaluate(`${node('one')}.dispatchEvent(new KeyboardEvent('keydown',
        {bubbles:true,cancelable:true,key:'ArrowRight',${options}}))`);
      for(const options of ['keyCode:229','isComposing:true']){
        assert.equal(await press(options),true,'composition keeps the arrow');
        assert.equal(await active(p),'one');
      }
    }),300000);
    for(const disabled of ['group','box']){
      test(`tab lists repair disabled ${disabled}/${mode}`,()=>serve('local-static',mode,async p=>{
        await p.evaluate(`(()=>{
          const b=${node('two')},candidate=document.createElement('button');
          candidate.role='tab';candidate.dataset.testid='candidate';
          if(${JSON.stringify(disabled)}==='group'){
            const group=document.createElement('div');group.ariaDisabled='true';group.append(candidate);
            b.before(group);
          }else{
            Object.assign(candidate.style,{width:'0',height:'0',padding:'0',border:'0'});b.before(candidate);
          }
        })()`);
        await arrow(p,'one','ArrowRight','two');
        if(disabled==='box'){
          await p.evaluate(`Object.assign(${node('candidate')}.style,{width:'0.25px',height:'0.25px'})`);
          await arrow(p,'one','ArrowRight','candidate');
        }
      }),300000);
    }
    test(`tab lists native order seed/${mode}`,()=>serve('local-static',mode,async p=>{
      await walk(p,'before','one','two','inner-0');
      await p.evaluate(`${node('two')}.tabIndex=-1`);
      await assert.rejects(()=>walk(p,'before','one','two','inner-0'),
        {code:'ERR_ASSERTION',actual:'inner-0',expected:'two'});
    }),300000);
    test(`tab lists without a tablist/${mode}`,()=>serve('local-plain',mode,async(p)=>{
      assert.equal(await p.evaluate('document.querySelector("button").textContent'),
        '[role=tablist] [role=tab] ArrowRight tabindex');
      assert.deepEqual(await listeners(p,'document'),[]);
    }),300000);
  }
}
