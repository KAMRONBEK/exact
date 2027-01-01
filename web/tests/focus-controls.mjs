import {afterAll, beforeAll, expect} from 'bun:test';
import {copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {basename, resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady, webPublisher} from './support/browser.mjs';

const modes = ['release', 'development'];
const kinds = ['input', 'textarea', 'button', 'row', 'mounted', 'absent', 'disabled', 'hidden', 'aria-hidden'];
const fieldKinds = ['input', 'textarea'];
const activations = ['mouse', 'touch', 'Enter', 'Space'];
const app = 'component App:\n';
const column = '  view:\n    column:\n';
const readLog = '      text events testId="events"\n';
const focused = [
  '  state events = ""',
  '  action enter:',
  '    events = events + "focus;"',
  '  action leave:',
  '    events = events + "blur;"',
].join('\n') + '\n';
const focusEvents = 'focus=enter blur=leave';

function focusSource(kind, {mounted = false, events = '', siblings = 8} = {}) {
  const target = (tag, id, extra = '') =>
    `${tag} id=${id} aria-label="Target" ${focusEvents} ${extra}`;
  const view = {
    input: target('input', '"entry"'),
    textarea: target('textarea', '"entry"', 'value="abcdef"'),
    button: target('button "Target"', '"entry"'),
    row: 'for item in rows key=item:\n        ' + target('input', '`entry${item}`'),
    mounted: 'if mounted:\n        ' + target('input', '"entry"'),
    absent: 'if !mounted:\n        text "Not mounted"',
    disabled: target('input', '"entry"', 'disabled=true'),
    hidden: target('input', '"entry"', 'display="none"'),
    'aria-hidden': target('input', '"entry"', 'aria-hidden=true'),
  }[kind];
  return app + withEvents(events) +
    `  state mounted = ${mounted}\n  state rows = ${JSON.stringify(Array.from({length:siblings}, (_, i) => String(i)))}\n` +
    `  action move:\n    mounted = true\n    focus("${kind === 'row' ? 'entry0' : 'entry'}")\n` +
    column + '      button "Move" testId="move" press=move\n' +
    `      ${view}\n` + readLog +
    (kind === 'row' ? '' : '      for item in rows key=item:\n        text "Row" testId="retained"\n');
}

function withEvents(events) {
  return focused.replace('state events = ""', `state events = ${JSON.stringify(events)}`);
}

function blurSource(events = '') {
  return app + withEvents(events) + '  action drop:\n    blur()\n  action escape(k: string):\n    if k == "Escape":\n      blur()\n' + column +
    `      input id="entry" aria-label="Draft" keydown=escape ${focusEvents}\n` +
    '      button "Drop" testId="drop" press=drop retainFocus=true\n' + readLog;
}

function editorSource(kind, hold, {text = 'abcdef', replacement = 'abcXYZdef', events = '', siblings = 8, parent = column} = {}) {
  return app + withEvents(events) +
    `  state draft = ${JSON.stringify(text)}\n  state rows = ${JSON.stringify(Array.from({length:siblings}, (_, i) => String(i)))}\n` +
    '  action write(v: string):\n    draft = v\n    events = events + "input;"\n' +
    '  action press:\n    events = events + "press;"\n' +
    `  action rewrite:\n    draft = ${JSON.stringify(replacement)}\n    events = events + "rewrite;"\n` +
    parent + `      ${kind} id="entry" aria-label="Draft" value=draft input=write ${focusEvents}\n` +
    `      button "Toolbar" testId="toolbar" press=press${hold ? ' retainFocus=true' : ''}\n` +
    `      button "Rewrite" testId="rewrite" press=rewrite${hold ? ' retainFocus=true' : ''}\n` + readLog +
    '      text draft testId="draft"\n      for item in rows key=item:\n        text "Row" testId="retained"\n';
}

let publisher, temp, browser;
const built = new Map();

beforeAll(async () => {
  temp = mkdtempSync(resolve(tmpdir(), 'exact-focus-controls-'));
  publisher = webPublisher(process.env.EXACT_FOCUS_BIN);
  // Both the retirement and draft tests require the browser to discard the old document.
  browser = await cdpBrowser({args:['--disable-back-forward-cache']});
}, 120000);

afterAll(async () => {
  await browser?.close();
  if (temp) rmSync(temp, {recursive: true, force: true});
});

async function publish(mode, source, exact = publisher, {fragment, embed, refused, inspect, mountedRefs, shortcuts} = {}) {
  const key = JSON.stringify([exact, mode, source, fragment, embed, mountedRefs, shortcuts]);
  if (built.has(key)) return built.get(key);
  const dir = mkdtempSync(resolve(temp, "page-"));
  const output = resolve(dir, 'site');
  copyFileSync('apps/hello/app.json', resolve(dir, 'app.json'));
  if (mountedRefs || shortcuts) writeFileSync(resolve(dir, 'app.json'), JSON.stringify({
    app: { id: 'dev.example.menu', name: 'Menu' }, web_mounted_references: mountedRefs, web_shortcuts: shortcuts,
  }));
  writeFileSync(resolve(dir, 'app.contract'), source);
  const args = ['--static-web', 'build', dir, '--out', output, '--json'];
  if (mode === 'development') args.push('--dev');
  if (fragment) args.push('--fragment', fragment);
  if (embed) args.push('--embed');
  const command = Bun.spawn([exact, ...args], {stderr: 'inherit'});
  const result = await new Response(command.stdout).json();
  const status = await command.exited;
  const messages = result.findings.map(finding => finding.message).join("\n");
  if (inspect) return {status, result, outputExists: existsSync(output), file: basename(dir) + '/app.contract'};
  if (refused) {
    expect(status, 'ambiguous focus target must refuse publication').not.toBe(0);
    expect(messages).toMatch(refused);
    return;
  }
  expect(status, messages).toBe(0);
  const product = {output, html: embed ? '' : readFileSync(resolve(output, 'index.html'), 'utf8')};
  built.set(key, product);
  return product;
}

async function page(mode, source, run, {seed = html => html, cold = false, path = '/', file: published, onRequest, exact} = {}) {
  const product = typeof source === 'string' ? await publish(mode, source, exact) : source;
  const server = Bun.serve({hostname:'127.0.0.1',port:0, fetch(request) {
    const path = new URL(request.url).pathname;
    const response = onRequest?.(path, request);
    if (response) return response;
    if (path === '/favicon.ico') return new Response(null, {status:204});
    if (!path.endsWith('.js') && !path.endsWith('.json')) {
      const file = path === '/' ? product.html : readFileSync(resolve(product.output, published ?? `.${path}/index.html`), 'utf8');
      const html = cold ? file.replace(/<script\b[^>]*>[\s\S]*?<\/script>/g, '') : seed(file);
      return new Response(html, {headers:{'content-type':'text/html'}});
    }
    return new Response(Bun.file(resolve(product.output, '.' + path)));
  }});
  const {targetId, sessionId} = await browser.page();
  const send = (method, params = {}) => browser.cdp.send(method, params, sessionId);
  const evaluate = async expression => {
    const result = await send('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
    if (result.exceptionDetails) throw Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  try {
    await send('Page.enable');
    await send('Page.addScriptToEvaluateOnNewDocument', {source: `
      globalThis.pageErrors = [];
      globalThis.shows = [];
      globalThis.historyDraft = null;
      addEventListener('pageshow', e => {
        shows.push(e.persisted);
        if (performance.getEntriesByType('navigation')[0]?.type === 'back_forward') {
          historyDraft = document.getElementById('entry')?.value;
        }
      });
      globalThis.focusCalls = [];
      globalThis.focusWarnings = [];
      console.warn = (...message)=>focusWarnings.push(message.join(' '));
      globalThis.editorWork = {reads:0,writes:0,rows:0};
      addEventListener('error', e => pageErrors.push(e.message));
      for (const name of ['focus', 'blur']) {
        const native = HTMLElement.prototype[name];
        HTMLElement.prototype[name] = function(...args) {
          focusCalls.push([name, this.id, this.isConnected]);
          return native.apply(this, args);
        };
      }
    `});
    await send('Page.navigate', {url: new URL(path, server.url).href});
    await fixtureReady({evaluate}, path, "document.readyState==='complete'");
    const result = await run({evaluate, send});
    expect(await evaluate('pageErrors')).toEqual([]);
    return result;
  } finally {
    await browser.cdp.send('Target.closeTarget', {targetId});
    server.stop(true);
  }
}

async function pointerAt({evaluate}, selector) {
  return evaluate(`(() => {
    const {left, top, width, height} = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
    return {x: left + width / 2, y: top + height / 2};
  })()`);
}

async function pointer({send}, {x, y}, method) {
  if (method === 'touch') {
    await send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 1});
    await send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x, y}]});
    await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  } else {
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', {type, x, y, button:'left', clickCount:1});
    }
  }
}

async function press(p, selector, method = 'mouse') {
  await pointer(p, await pointerAt(p, selector), method);
}

async function key({send}, name, code, number, modifiers = 0) {
  for (const type of ['keyDown', 'keyUp']) {
    const text = type === 'keyDown' && (code === 'Enter' ? '\r' : name.length === 1 ? name : '');
    await send('Input.dispatchKeyEvent', {
      type, key:name, code, windowsVirtualKeyCode:number, modifiers,
      ...(text ? {text, unmodifiedText:text} : {}),
    });
  }
}

async function selectText(p) {
  await press(p, '#entry');
  await key(p, 'Home', 'Home', 36);
  await key(p, 'ArrowRight', 'ArrowRight', 39);
  await key(p, 'ArrowRight', 'ArrowRight', 39, 8);
}

const frameExpression = `(() => {
  const active = document.activeElement;
  const entry = document.getElementById('entry') || document.getElementById('entry0');
  return {
    active: active.id || active.dataset.testid || active.localName,
    ring: active.matches(':focus-visible'),
    selection: entry && [entry.selectionStart, entry.selectionEnd, entry.selectionDirection],
    value: entry?.value ?? null,
    tag: entry?.localName ?? null,
    events: document.querySelector('[data-testid=events]').textContent,
    draft: document.querySelector('[data-testid=draft]')?.textContent,
    focusCalls: structuredClone(focusCalls),
    warnings: structuredClone(focusWarnings),
  };
})()`;
const read = ({evaluate}) => evaluate(frameExpression);

// Browser-owned text may outlive the initial textarea child text. Compare the
// current value and every rendered element, retaining authored attributes.
const project = ({evaluate}, acceptedEditor = false) => evaluate(`(() => {
  const internal = new Set(['data-k', 'data-x', 'data-site', 'value']);
  const node = n => {
    if (n.nodeType === Node.TEXT_NODE) return n.data;
    const editor = n.matches('input,textarea');
    const attrs = Array.from(n.attributes, a=>[a.name,a.value])
      .filter(([name,value])=>(!internal.has(name)||name==='value'&&!editor)&&
        name!=='style'&&!(name==='role'&&n.localName==='button'&&value==='button'));
    if(n.style?.length)attrs.push(['style',Array.from(n.style,name=>
      [name,n.style.getPropertyValue(name),n.style.getPropertyPriority(name)]).sort()]);
    attrs.sort();
    return [n.localName, attrs, editor ? (${acceptedEditor} ? n.model ?? n.value : n.value) : children(n)];
  };
  const children = n => Array.from(n.childNodes).filter(c=>
    c.nodeType===Node.TEXT_NODE ? c.data.trim() : c.nodeType===Node.ELEMENT_NODE&&!c.matches('script')
  ).map(node);
  return children(document.body);
})()`);

async function agreesWithCold(mode, source, actual, options) {
  expect(actual).toEqual(await page(mode, source, project, {cold:true, ...options}));
}

function focusFailures(frame, kind, mode) {
  const blocked = ['absent', 'disabled', 'hidden', 'aria-hidden'].includes(kind);
  const id = kind === 'row' ? 'entry0' : 'entry';
  const failures = [];
  if (frame.active !== (blocked ? 'move' : id)) failures.push('active element');
  if (frame.events !== (blocked ? '' : 'focus;')) failures.push('focus delivery');
  const native = !['absent', 'aria-hidden'].includes(kind);
  if (JSON.stringify(frame.focusCalls) !== JSON.stringify(native ? [['focus', id, true]] : [])) {
    failures.push('native focus attempts');
  }
  if (kind === 'textarea' && frame.value !== 'abcdef') failures.push('textarea value');
  if (['input', 'textarea', 'row', 'mounted'].includes(kind) &&
    JSON.stringify(frame.selection?.slice(0, 2)) !== '[0,0]') failures.push('initial selection');
  if (kind === 'aria-hidden' && frame.warnings.some(message=>/entry.*aria-hidden/.test(message)) !== (mode === 'development')) {
    failures.push('named aria-hidden refusal');
  }
  return failures;
}

async function move(p) {
  await p.evaluate(`document.querySelector('[data-testid=move]').addEventListener('click', () => {
    globalThis.clickFrame = ${frameExpression};
  }, {once:true})`);
  await press(p, '[data-testid=move]');
  return p.evaluate('clickFrame');
}

function replaceOnce(source, anchor, change) {
  const parts = source.split(anchor);
  expect(parts.length, `seed anchor ${anchor}`).toBe(2);
  return parts.join(change);
}

function patch(anchor, change) {
  return source => replaceOnce(source, anchor, change);
}

async function drop(p) {
  await press(p, '#entry');
  await key(p, 'Escape', 'Escape', 27);
  return read(p);
}

function blurFailures(frame) {
  const failures = [];
  if (frame.active !== 'body') failures.push('active element');
  if (frame.events !== 'focus;blur;') failures.push('blur delivery');
  if (JSON.stringify(frame.focusCalls) !== JSON.stringify([['blur', 'entry', true]])) failures.push('native blur attempts');
  return failures;
}

async function activateToolbar(p, act) {
  if (act === 'Enter' || act === 'Space') {
    await key(p, 'Tab', 'Tab', 9);
    await key(p, act === 'Enter' ? 'Enter' : ' ', act, act === 'Enter' ? 13 : 32);
  } else await press(p, '[data-testid=toolbar]', act);
  return read(p);
}

function toolbarFailures(frame, keepsFocus) {
  const failures = [];
  if (frame.active !== (keepsFocus ? 'entry' : 'toolbar')) failures.push('active element');
  if (frame.events !== (keepsFocus ? 'focus;press;' : 'focus;blur;press;')) failures.push('event order');
  if (JSON.stringify(frame.selection) !== '[1,2,"forward"]') failures.push('selection');
  if (frame.value !== 'abcdef') failures.push('value');
  return failures;
}

async function rewrite(p) {
  await selectText(p);
  await key(p, 'ArrowRight', 'ArrowRight', 39);
  expect((await read(p)).selection.slice(0, 2)).toEqual([2, 2]);
  await press(p, '[data-testid=rewrite]');
  return read(p);
}

function rewriteFailures(frame) {
  const failures = [];
  if (frame.active !== 'entry') failures.push('active element');
  if (JSON.stringify(frame.selection?.slice(0, 2)) !== '[2,2]') failures.push('caret');
  if (frame.value !== 'abcXYZdef') failures.push('value');
  if (frame.events !== 'focus;rewrite;') failures.push('event order');
  return failures;
}

async function compose(p) {
  await selectText(p);
  await p.send('Input.imeSetComposition', {text:'日', selectionStart:1, selectionEnd:1});
  return read(p);
}

function compositionFailures(before, frame) {
  const failures = [];
  if (frame.active !== 'entry') failures.push('active element');
  if (frame.value !== before.value) failures.push('marked text');
  if (JSON.stringify(frame.selection) !== JSON.stringify(before.selection)) failures.push('selection');
  if (frame.events !== before.events + 'rewrite;') failures.push('event order');
  return failures;
}

async function commandWork(siblings, selection, seed = html => html) {
  const command = selection === 'blur' ? 'blur' : 'focus';
  const selector = {
    keyed: '[data-testid=move0]', nested:'[data-testid=move-a]',
  }[selection] ?? '[data-testid=move]';
  let source;
  if (['blur','keyed','nested'].includes(selection)) {
    const base = selection === 'blur'
      ? blurSource().replace(`input id="entry" aria-label="Draft" keydown=escape ${focusEvents}`, 'input id="entry" aria-label="Draft" keydown=escape')
      : selection === 'nested' ? nestedRowSource() : literalRowSource({inside:true});
    source = base + `      for i in range(${siblings}) key=i\n        text "Row" testId="retained"\n`;
  } else {
    source = focusSource(selection === 'mounted' ? 'mounted' : 'input', {siblings}).replace(` ${focusEvents}`, '');
  }
  if (selection === 'dialog') {
    source = source.replace(column, '  action open\n    showModal("confirm")\n' + column)
      + '      button "Open" press=open\n      dialog id="confirm" aria-label="Confirm"\n        text "Confirm"\n';
  }
  const fragment = selection === 'embedded' ? 'mount' : undefined;
  const product = await publish('development', source, undefined, {fragment});
  const document = fragment ? {...product, html:`<!doctype html><input id="entry"><main id="mount">${product.html}</main>`} : product;
  const root = fragment ? '#mount' : 'body';
  return page('development', document, async p => {
    if (command === 'blur') await press(p, '#entry');
    const point = command === 'focus' && await pointerAt(p, selector);
    await p.evaluate(`(() => {
      const mount=document.querySelector('${root}');
      globalThis.retained=document.querySelectorAll('[data-testid=retained]').length;
      const lookedUp = document.getElementById.bind(document);
      globalThis.lookups=0;
      globalThis.queries=0;
      const mapGet=Map.prototype.get;
      Map.prototype.get=function(key){if(key==='entry')lookups++;return mapGet.call(this,key)};
      document.getElementById=id=>{lookups++;return lookedUp(id)};
      for(const root of [document,mount])for(const name of ['querySelector','querySelectorAll']){
        const query=root[name].bind(root);
        root[name]=selector=>{queries++;return query(selector)};
      }
      globalThis.focusWork={parents:0,attributes:0,refreshes:0,rowLookups:0,closest:0,matches:0,getClientRects:0,getBoundingClientRect:0,getComputedStyle:0};
      for (const name of ['closest','matches','getClientRects','getBoundingClientRect']) {
        const native=Element.prototype[name];
        Element.prototype[name]=function(...args){
          focusWork[name]++;
          return native.apply(this,args);
        };
      }
      const style=globalThis.getComputedStyle;
      globalThis.getComputedStyle=(...args)=>{focusWork.getComputedStyle++;return style(...args)};
      const parent=Object.getOwnPropertyDescriptor(Node.prototype,'parentElement');
      Object.defineProperty(Node.prototype,'parentElement',{...parent,get(){
        focusWork.parents++;
        return parent.get.call(this);
      }});
      const has=Element.prototype.hasAttribute, get=Element.prototype.getAttribute;
      Element.prototype.hasAttribute=function(name){
        if(name==='inert'||name==='aria-hidden')focusWork.attributes++;
        return has.call(this,name);
      };
      Element.prototype.getAttribute=function(name){
        if(name==='inert'||name==='aria-hidden')focusWork.attributes++;
        return get.call(this,name);
      };
      mount.turnWork.turns=0;
      window.commandMount=mount;
      window.started=performance.now();
    })()`);
    if (command === 'blur') await key(p, 'Escape', 'Escape', 27);
    else await pointer(p, point, 'mouse');
    return p.evaluate(`({
      initialVisits:globalThis.initialVisits,
      turns:commandMount.turnWork.turns, lookups, queries, native:focusCalls.length, ...focusWork,
      retained, ms:performance.now()-started
    })`);
  }, {seed:html => {
    if (command === 'focus') {
      const refresh = 'function refreshFocusTarget(node){';
      html = replaceOnce(html, refresh, refresh +
        'if(globalThis.focusWork)focusWork.refreshes++;else globalThis.initialVisits=(globalThis.initialVisits||0)+1;');
      for (const lookup of ['const row=rows.get(key);', 'const parent=rows.get(JSON.stringify(path));']) {
        html = replaceOnce(html, lookup, 'focusWork.rowLookups++;' + lookup);
      }
    }
    return seed(html);
  }});
}

function commandFailures(result, selection) {
  const parents = selection === 'blur' ? 0 : ['keyed','nested'].includes(selection) ? 3 : 2;
  const changes = Number(selection === 'mounted');
  const reads = selection === 'blur' ? 0 : 2 * (parents + 1);
  const limits = {lookups:selection === 'blur' ? 0 : 1 + changes, parents, attributes:reads,
    rowLookups:selection === 'nested' ? 2 : Number(selection === 'keyed'), refreshes:changes};
  // The down, up and click of a press in a row each find its button.
  const buttons = ['keyed','nested'].includes(selection) ? 3 : 0;
  const exact = {turns:1, queries:0, native:1, closest:buttons, matches:0, getClientRects:0, getBoundingClientRect:0, getComputedStyle:0};
  return [
    ...Object.entries(exact).filter(([key, expected]) => result[key] !== expected).map(([key]) => key),
    ...Object.entries(limits).filter(([key, limit]) => result[key] > limit).map(([key]) => key),
  ];
}

const rowLoop = 'let cursor=parent.firstElementChild;for(const row of rows){';
const rowWork = patch(rowLoop, rowLoop + 'editorWork.rows++;');
async function editorWork(kind, siblings, seed = rowWork, exact) {
  return page('development', editorSource(kind, false, {siblings}), async p => {
    await selectText(p);
    await p.evaluate(`(() => {
      const n=document.getElementById('entry'),property=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(n),'value');
      const counts=globalThis.editorWork={reads:0,writes:0,rows:0};
      Object.defineProperty(n,'value',{get(){counts.reads++;return property.get.call(this)},set(v){counts.writes++;property.set.call(this,v)}});
      document.body.turnWork.turns=0;
      window.started=performance.now();
    })()`);
    await key(p, 'z', 'KeyZ', 90);
    const result = await p.evaluate(`({
      ...editorWork, turns:document.body.turnWork.turns,
      retained:document.querySelectorAll('[data-testid=retained]').length,
      ms:performance.now()-started
    })`);
    expect(await read(p)).toMatchObject({value:'azcdef', selection:[2,2,'forward'], events:'focus;input;'});
    return result;
  }, {seed, exact});
}

function editorExcess(result, siblings) {
  const failures = [];
  if (result.reads > 3) failures.push('reads');
  if (result.writes > 0) failures.push('writes');
  if (result.rows > siblings + 6) failures.push('rows');
  if (result.turns !== 1) failures.push('turns');
  return failures;
}

function literalRowSource({inside = false, copies = 1, dynamic = false} = {}) {
  const rows = JSON.stringify(Array.from({length:copies}, (_, i) => String(i)));
  const changes = dynamic ? `  state rows = ${rows}
  action grow
    rows = ["0","1"]
  action shrink
    rows = ["0"]
` : '';
  const buttons = dynamic ? `      button "Grow" testId="grow" press=grow
      button "Shrink" testId="shrink" press=shrink
` : '';
  return app + changes + '  action move\n    focus("entry")\n' + column + buttons +
    (inside ? '' : '      button "Move" testId="move" press=move\n') +
    `      for item in ${dynamic ? 'rows' : rows} key=item
        row
` + (inside ? '          button "Move" testId=`move${item}` press=move\n' : '') +
    '          input id="entry" testId=`field${item}` aria-label="Entry"\n';
}

function nestedRowSource() {
  return app + '  action move\n    focus("entry")\n' + column +
    '      for shelf in ["a","b"] key=shelf\n        row\n' +
    '          input id="entry" testId=`entry-${shelf}` aria-label="Entry"\n' +
    '          for item in ["shared"] key=item\n' +
    '            button "Move" testId=`move-${shelf}` press=move\n';
}

async function activeTestId(p) {
  return p.evaluate('document.activeElement.dataset.testid');
}

export {
  modes, kinds, fieldKinds, activations, app, column, readLog, focusSource, withEvents, blurSource,
  editorSource, publisher, temp, publish, page, pointerAt, pointer, press, key, selectText, read, project,
  agreesWithCold, focusFailures, move, replaceOnce, patch, drop, blurFailures, activateToolbar,
  toolbarFailures, rewrite, rewriteFailures, compose, compositionFailures, commandWork, commandFailures,
  rowLoop, rowWork, editorWork, editorExcess, literalRowSource, nestedRowSource, activeTestId,
};

import choiceKeys from '../../engine/core-engine/tests/contract/choice-keys.json';

export const choices = `component App:
  state selected = "Bold"
  state opened = false
  resource items = formats(selected) as shape string[]
  action pick(name: string):
    selected = name
  action toggle:
    opened = !opened
  view:
    column:
      input aria-label="Before"
      column role="listbox" aria-label="Formatting":
        for name in items key=name:
          text name role="option" aria-selected=(selected == name) aria-disabled=(name == "Italic") press=pick(name)
      column role="tree" aria-label="Files":
        text "Folder" role="treeitem" aria-expanded=opened press=toggle
        if opened:
          column role="group":
            text "Notes" role="treeitem"
        text "Readme" role="treeitem"
      text selected testId="selection"
`;
export const formats = `export function formats(selected: string) {
  return selected === "Code" ? ["Bold", "Italic", "Color", "Underline"] : ["Bold", "Italic", "Code", "Color"];
}`;
export {choiceKeys};
