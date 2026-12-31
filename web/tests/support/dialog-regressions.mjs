import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {fixtureReady} from './browser.mjs';
import {once} from './differential.mjs';

export const dialogCopySource = readFileSync('web/tests/fixtures/dialog-copy.contract', 'utf8');
export const frameOfDialogs = ({evaluate}) => evaluate(`Array.from(document.querySelectorAll('dialog'), d =>
  [d.dataset.testid, d.id, d.open, d.getAttribute('popover'), ...Array.from(d.querySelectorAll('[commandfor]'), b => b.getAttribute('commandfor'))])`);
export const dialogRelations = async p => (await frameOfDialogs(p)).map(([name,id,open,popover,...refs]) =>
  [name, open, popover, refs.length, refs.every(ref => ref === id)]);
export const openDialogs = async p => (await frameOfDialogs(p)).filter(([, , open]) => open).map(([, id]) => id);
export const byTestId = name => `[data-testid="${name}"]`;

const dialogIds = 'For alternate layouts, put the conditional inside one dialog. If the dialogs can appear together, give each a distinct id.';
export const duplicateDialog = id =>
  `browser Command showModal target "${id}" is declared by more than one dialog in this copy. ${dialogIds}`;
export const outsideDialog = (id, command = 'showModal') =>
  `browser Command ${command} target "${id}" is outside the handler's dialog copy. ` +
  "Write the action in the dialog's component. Put the button in the row and the conditional arm that hold the dialog. " +
  'You can pass the action down to the wrapper as a prop. ' +
  'To resolve references app-wide after the turn commits, set "web_mounted_references": true in app.json.';

export function registerDialogRegressions({modes, page, publish, publisher, press, pointerAt, replaceOnce}) {
  test('data selectors read mounted ids and dates use the declared offset', async () => {
    const source = String.raw`component App
  state answer = ""
  state invalid = "button, [id]"
  state epoch = -1
  action read
    let ids = querySelectorAll("[data-testid~=\"item\"]").join(",")
    let bad = querySelectorAll(invalid).join(",")
    answer = ids + bad + formatDate(epoch, 1, "iso") + formatDate(epoch, 0, "medium")
  view
    column
      button "Read" id="read" press=read
      text "First" id="one" testId="item"
      column popover="auto" id="popup"
        text "Second" id="two" testId="item"
      text answer id="answer"
`;
    await page('release', source, async p => {
      await press(p, '#read');
      expect(await p.evaluate('answer.textContent')).toBe('one1970-01-01Dec 31, 1969');
      await p.evaluate("document.getElementById('popup').showPopover();document.getElementById('read').click()");
      expect(await p.evaluate('answer.textContent')).toBe('one,two1970-01-01Dec 31, 1969');
    });
  });
  test('a context menu anchors after its handler and restores focus after selection', async () => {
    const source = `component App:
  state menu = "choices"
  state events = ""
  state show = "closed"
  state target = ""
  state invalid = 0
  action toggled(e: ToggleEvent):
    show = e.newState
  action focused(e: FocusEvent):
    target = e.target
  action aim:
    events = "aim"
  action reveal:
    showPopover(menu, source="trigger")
    focus("first")
  action refuse:
    showPopover(menu)
    invalid = 1 / 0
  action choose(e: MouseEvent):
    preventDefault()
    events = events + (e.altKey ? " alt" : " press")
    hidePopover(menu)
    focus("trigger")
  view:
    column focusin=focused:
      button "Open" id="trigger" menuOrder="fixed" press=reveal contextPopover=menu contextmenu=aim
      button "Refuse" id="refuse" press=refuse
      column id="choices" popover="auto" toggle=toggled role="menu" position-area="bottom span-right" position-try-fallbacks="flip-block":
        button "Choose" id="first" press=choose
      text events id="events"
      text show id="status"
      text target id="target"
      text invalid
`;
    await page('release', source, async p => {
      await press(p, '#refuse');
      expect(await p.evaluate("choices.matches(':popover-open')")).toBe(false);
      expect(await p.evaluate("choices.getClientRects().length")).toBe(0);
      await press(p, '#trigger');
      await fixtureReady(p, 'menu', "document.querySelector('#status').textContent==='open'");
      expect(await p.evaluate("document.querySelector('#target').textContent")).toBe('first');
      expect(await p.evaluate("getComputedStyle(choices).positionTryFallbacks")).toBe('flip-block');
      expect(await p.evaluate("choices.getBoundingClientRect().top >= trigger.getBoundingClientRect().bottom - 1")).toBe(true);
      await press(p, '#first');
      expect(await p.evaluate('document.activeElement.id')).toBe('trigger');
      const point = await pointerAt(p, '#trigger');
      for (const type of ['mousePressed','mouseReleased'])
        await p.send('Input.dispatchMouseEvent', {type, ...point, button:'right', clickCount:1});
      expect(await p.evaluate("choices.matches(':popover-open') && document.activeElement.id==='first'")).toBe(true);
      expect(await p.evaluate("first.dispatchEvent(new MouseEvent('click',{altKey:true,bubbles:true,cancelable:true}))")).toBe(false);
      await fixtureReady(p, 'menu', "document.querySelector('#status').textContent==='closed'");
      expect(await p.evaluate("document.querySelector('#events').textContent")).toBe('aim alt');
    });
  }, 30000);

  test('an open popover focuses its new field when the button that owned focus unmounts', async () => {
    const source = `component App:
  state edit = false
  action reveal:
    showPopover("menu", source="launch")
  action choose:
    edit = true
    showPopover("menu", source="launch")
  view:
    column:
      button "Open" id="launch" press=reveal
      column id="menu" popover="auto":
        if edit:
          input autofocus=true id="query" aria-label="Search"
        else:
          button "Edit" id="pick" autofocus=true press=choose
`;
    await page('release', source, async p => {
      await press(p, '#launch');
      await press(p, '#pick');
      expect(await p.evaluate("document.activeElement.id")).toBe('query');
    });
  });

  test('mounted references follow one dynamic target and decline missing or ambiguous IDs', async () => {
    const source = `component App:
  state group = 1
  action advance:
    group = group + 1
  view:
    column:
      button "Advance" id="next" press=advance
      button "More" id="more" popovertarget=("menu-" + group.toString()) aria-controls=("menu-" + group.toString())
      if group > 1:
        column id=("menu-" + group.toString()) popover="auto" role="menu":
          text group
`;
    const product = await publish('release', source, undefined, {mountedRefs:true});
    await page('release', product, async p => {
      expect(await p.evaluate("more.hasAttribute('popovertarget')")).toBe(false);
      await press(p, '#next');
      expect(await p.evaluate("more.getAttribute('aria-controls')")).toBe('menu-2');
      await p.evaluate(`{
        globalThis.reads = 0;
        more.getAttribute = function(name) {
          if (name === 'data-exact-ref-aria-controls') reads++;
          return Element.prototype.getAttribute.call(this, name);
        };
        more.after(Object.assign(document.createElement('span'), {id:'other'}));
      }`);
      expect(await p.evaluate('reads')).toBe(0);
      await p.evaluate("more.nextElementSibling.toggleAttribute('inert')");
      expect(await p.evaluate('reads')).toBe(0);
      await p.evaluate("more.popoverTargetElement.id = 'away'");
      expect(await p.evaluate("more.hasAttribute('aria-controls')")).toBe(false);
      await p.evaluate("document.getElementById('away').id = 'menu-2'");
      expect(await p.evaluate("more.ariaControlsElements[0].id")).toBe('menu-2');
      await press(p, '#more');
      expect(await p.evaluate("more.popoverTargetElement.matches(':popover-open')")).toBe(true);
      await p.evaluate("more.after(more.popoverTargetElement.cloneNode())");
      expect(await p.evaluate("more.hasAttribute('popovertarget')")).toBe(false);
      expect(await p.evaluate("more.hasAttribute('aria-controls')")).toBe(false);
    });
  });

  test('an embed updates references in the light DOM and after it joins the document', async () => {
    const source = `component App:
  state shown = true
  action flip:
    shown = !shown
  view:
    column:
      button "Flip" id="flip" press=flip
      button "Panel" testId="panel-ref" aria-controls="panel"
      button "Fixed" testId="fixed-ref" aria-controls="flip"
      if shown:
        text "Panel" id="panel"
`;
    const {output} = await publish('release', source, undefined, {mountedRefs:true, embed:true});
    const html = `<!doctype html><div id="light"></div><script type="module">
// The ids of the first mount then start with "ex1-".
Math.random = () => 0;
const {mount} = await import('./index.js');
mount(light, {shadow:false});
globalThis.late = document.createElement('div');
mount(late);
globalThis.refs = root => ['panel-ref','fixed-ref'].map(id => root.querySelector('[data-testid='+id+']').getAttribute('aria-controls'));
</script>`;
    await page('release', {output, html}, async p => {
      await fixtureReady(p, 'embeds', '!!globalThis.refs');
      // The buttons have no ID, so only the target's ID can lead to its reader.
      expect(await p.evaluate('refs(light)')).toEqual(['ex1-panel','ex1-flip']);
      await p.evaluate("document.getElementById('ex1-flip').click()");
      expect(await p.evaluate('refs(light)')).toEqual([null,'ex1-flip']);
      expect(await p.evaluate('refs(late.shadowRoot)')).toEqual([null,null]);
      await p.evaluate("document.body.append(late);late.shadowRoot.getElementById('flip').click()");
      expect(await p.evaluate('refs(late.shadowRoot)')).toEqual([null,'flip']);
      await p.evaluate("late.shadowRoot.getElementById('flip').click()");
      expect(await p.evaluate('refs(late.shadowRoot)')).toEqual(['panel','flip']);
    });
  });

  test('a unique mounted row keeps its authored ID across duplicate visits', async () => {
    const source = `component App:
  state multiple = false
  action changeCount:
    multiple = !multiple
  view:
    column:
      button "Switch" id="swap" press=changeCount aria-controls="value"
      for item in (multiple ? ["a","b"] : ["a"]) key=item:
        text item id="value"
`;
    const product = await publish('release', source, undefined, {mountedRefs:true});
    await page('release', product, async p => {
      const inspect = () => p.evaluate("[document.getElementById('value')?.textContent??null,swap.getAttribute('aria-controls'),new Set(Array.from(document.querySelectorAll('[id^=value]'),n=>n.id)).size]");
      expect(await inspect()).toEqual(['a','value',1]);
      await press(p, '#swap');
      expect(await inspect()).toEqual([null,null,2]);
      await press(p, '#swap');
      expect(await inspect()).toEqual(['a','value',1]);
    });
  });

  test('a covered page does not own an authored ID', async () => {
    const source = `routes nav:
  home "/" Home render=build
  far "/far" Far render=build
  notfound Far render=build
component App:
  action open:
    nav = push(nav, "/far")
  action leave:
    nav = back(nav)
  view:
    column:
      button "Open" id="open" press=open aria-controls="value"
      button "Leave" id="leave" press=leave aria-controls="open"
      outlet
component Home:
  view:
    text "home" id="value"
component Far:
  view:
    text "far" id="value"
`;
    const product = await publish('release', source, undefined, {mountedRefs:true});
    await page('release', product, async p => {
      const inspect = () => p.evaluate(`[document.getElementById('value')?.textContent,
        document.getElementById('open').getAttribute('aria-controls'), document.querySelectorAll('[id^=value]').length]`);
      expect(await inspect()).toEqual(['home','value',1]);
      await press(p, '#open');
      expect(await inspect()).toEqual(['far','value',2]);
      // Covering a copy that has no row changes no ID, but leaves one public target.
      const target = () => p.evaluate("document.getElementById('open').ariaControlsElements?.[0]?.textContent??null");
      await p.evaluate("document.getElementById('open').after(Object.assign(document.createElement('div'), {id:'value', className:'copy'}))");
      expect(await target()).toBe(null);
      await p.evaluate("Object.assign(document.querySelector('.copy'), {inert:true}).dataset.routePane = ''");
      expect(await target()).toBe('far');
      await p.evaluate("document.querySelector('.copy').remove()");
      expect(await inspect()).toEqual(['far','value',2]);
      // Out of the document even a unique ID has no target. The first change after the mount returns finds it again.
      await p.evaluate(`{
        const mount = document.body, page = mount.querySelector('[data-route-pane][inert]');
        globalThis.leave = document.getElementById('leave');
        globalThis.back = () => { document.documentElement.append(mount); page.inert = true; };
        mount.remove();
        page.inert = false;
        leave.setAttribute('data-exact-ref-aria-controls', 'open');
      }`);
      expect(await p.evaluate("leave.hasAttribute('aria-controls')")).toBe(false);
      await p.evaluate('back()');
      expect(await p.evaluate("leave.getAttribute('aria-controls')")).toBe('open');
      // The last reference must see the page uncovered by the preceding one,
      // even before the next observer delivery can repair the attributes.
      await p.evaluate(`{
        const target=document.getElementById('value');
        const covered=document.querySelector('[data-route-top="false"][inert],[data-route-pane][inert]');
        const seen=[];
        window.finishReferences=()=>{
          document.querySelectorAll('reference-probe').forEach(node=>node.remove());
          covered.inert=true;
          delete target.closest;
          return seen;
        };
        let scans=0;
        target.closest=function(selector){
          scans++;
          return Element.prototype.closest.call(this,selector);
        };
        customElements.define('reference-probe',class extends HTMLElement {
          static observedAttributes=['aria-controls'];
          attributeChangedCallback(name,old,value){
            if(!value)return;
            seen.push([value,scans]);
            if(seen.length===8)covered.inert=false;
          }
        });
        for(let i=0;i<9;i++){
          const probe=document.createElement('reference-probe');
          probe.setAttribute('data-exact-ref-aria-controls','value');
          document.getElementById('open').after(probe);
        }
      }`);
      const reads = await p.evaluate('window.finishReferences()');
      expect(reads.map(([id]) => id)).toEqual(Array(8).fill('value'));
      expect(reads[7][1]).toBe(reads[0][1]);
      await press(p, '#leave');
      expect(await inspect()).toEqual(['home','value',1]);
    });
  });

  test('a dialog command opens the dialog of the page on top', async () => {
    const screen = (name, dialog) => `component ${name}:
  inject:
    open: action
  view:
    column:
      button "Open" testId="open-${name}" press=open
${dialog ? `      dialog id="notice" aria-label="${name}":
        text "Notice"
` : ''}`;
    const unguarded = html => once(html, 'if(command&&inCoveredPage(node))return;', '');
    for (const [both, opened, seed] of [[true, ['Far']], [false, []], [false, ['Home'], unguarded]]) {
      const source = `routes nav:
  home "/" Home render=build
  far "/far" Far render=build
  notfound Far render=build
component App:
  provide:
    open = open
  action open:
    nav = push(nav, "/far")
    showModal("notice")
  view:
    column:
      outlet
${screen('Home', true)}${screen('Far', both)}`;
      const product = await publish('release', source, undefined, {mountedRefs:true});
      await page('release', product, async p => {
        await press(p, byTestId('open-Home'));
        expect(await p.evaluate("[location.pathname, Array.from(document.querySelectorAll('dialog[open]'),n=>n.getAttribute('aria-label'))]"))
          .toEqual(['/far', opened]);
      }, {seed});
    }
  });

  test('mounted dialog commands find a new dialog and skip a duplicate ID', async () => {
    const source = `component App:
  state shown = false
  action reveal:
    shown = true
    showModal("notice")
  action dismiss:
    close("notice")
  view:
    column:
      button "Open" id="launch" press=reveal
      if shown:
        dialog id="notice" aria-label="Notice":
          button "Close" id="done" press=dismiss
`;
    const product = await publish('release', source, undefined, {mountedRefs:true});
    await page('release', product, async p => {
      await press(p, '#launch');
      expect(await p.evaluate("notice.matches(':modal')")).toBe(true);
      await press(p, '#done');
      expect(await p.evaluate('notice.open')).toBe(false);
      // A turn removes a foreign node beside the dialog, but not one inside a text.
      await p.evaluate("launch.firstElementChild.append(notice.cloneNode())");
      await press(p, '#launch');
      expect(await p.evaluate("!!document.querySelector('dialog:modal')")).toBe(false);
    });
  });

  const opener = `  action open
    showModal("d1")
  view
    column
      button press=open
        text "Open"
`;
  const wrapper = 'component App\n' + opener + `      Shell(name="d1")
component Shell
  props
    name: string
  action dismiss
    close(name)
  view
    dialog id=name aria-label="Details"
      button press=dismiss
        text "Close"
`;
  const passed = `component App
  action open
    showModal("d1")
  view
    Shell(name="d1", open=open)
component Shell
  props
    name: string
    open: action
  action dismiss
    close(name)
  view
    column
      button press=open
        text "Open"
      dialog id=name aria-label="Details"
        button press=dismiss
          text "Close"
`;
  const layout = 'component App\n  state wide = false\n';
  const arms = `      if wide
        dialog id="d1" aria-label="Layout"
          text "Wide"
      else
        dialog id="d1" aria-label="Layout"
          text "Narrow"
`;
  const single = `      dialog id="d1" aria-label="Layout"
        if wide
          text "Wide"
        else
          text "Narrow"
`;
  const toggle = `  action toggle
    wide = !wide
  view
    column
      button "Toggle" press=toggle
`;
  const close = 'button "Close" command="close" commandfor=("d" + "1")';
  for (const mode of modes) {
    for (const [kind, source, message, fix] of [
      ['wrapper', wrapper, outsideDialog('d1'), passed],
      ['close', wrapper.replace('showModal', 'close'), outsideDialog('d1', 'close'), passed.replace('showModal', 'close')],
      ['layout arms', layout + opener + arms, duplicateDialog('d1'), layout + opener + single],
      ['native close', layout + toggle + arms.replace('text "Wide"', `${close}\n          text "Wide"`),
        `id reference "d1" constant id is declared more than once at sites [3, 7]. ${dialogIds}`,
        layout + toggle + single.replace('        if wide', `        ${close}\n        if wide`)],
    ]) {
      test(`${mode} the dialog diagnostic for ${kind} names a rewrite that builds`, async () => {
        const {status, result, outputExists} = await publish(mode, source, publisher, {inspect:true});
        expect(status).toBe(1);
        expect(outputExists).toBe(false);
        expect(result.findings.map(({id, message}) => ({id, message}))).toEqual([{id:'web.static-required', message}]);
        await publish(mode, fix);
      });
    }
  }

  const finiteDialog = readFileSync('web/tests/fixtures/dialog-finite-id.contract', 'utf8');

  for (const mode of modes) {
    test(`${mode} opening a dialog leaves a scrolled page where it is`, async () => {
      const blur = 'backgroundMaterial="progressive-blur"';
      const dialogs = {modal:'', choices:'popover="auto"', aside:'', blurred:blur, written:'position="absolute"'};
      const source = `component App
  view
    column
      box height=2000
${Object.entries(dialogs).map(([id, written]) => `      dialog id="${id}" aria-label="${id}" ${written}
        button "Ok"
`).join('')}      box height=2000
`;
      await page(mode, source, async ({evaluate}) => {
        const open = (id, call) => evaluate(`(() => {
          const dialog = document.getElementById('${id}');
          scrollTo(0, 1800);
          dialog.${call}();
          const {x, y, width, height} = dialog.getBoundingClientRect();
          const read = {position:getComputedStyle(dialog).position, scrolled:scrollY, box:[x, y, width, height]};
          dialog.${call === 'showPopover' ? 'hidePopover' : 'close'}();
          return read;
        })()`);
        for (const [id, call] of [['modal', 'showModal'], ['blurred', 'showModal'], ['choices', 'showPopover']])
          expect(await open(id, call), id).toMatchObject({position:'fixed', scrolled:1800});
        const written = await open('written', 'show');
        expect(written.position).toBe('absolute');
        for (const id of ['aside', 'blurred']) expect(await open(id, 'show'), id).toEqual(written);
      });
    });

    test(`${mode} nested modal and popover read viewport edges while open`, async () => {
      const edges = 'padding-top="var(--exact-safe-area-inset-top)" padding-right="var(--exact-safe-area-inset-right)" padding-bottom="var(--exact-safe-area-inset-bottom)" padding-left="var(--exact-safe-area-inset-left)"';
      const source = `component App
  view
    column
      dialog id="outer" aria-label="Page" --exact-safe-area-inset-top="0px" --exact-safe-area-inset-right="0px" --exact-safe-area-inset-bottom="0px" --exact-safe-area-inset-left="0px"
        box id="parentEdges" ${edges}
        dialog id="inner" aria-label="Details"
          box id="detailEdges" ${edges} margin-left="var(--exact-safe-area-inset-start)" margin-top="var(--exact-safe-area-corners-inset-top)"
        column id="choices" popover="auto" --exact-safe-area-inset-bottom="7px"
          box id="choiceEdges" ${edges}
`;
      await page(mode, source, async ({evaluate, send}) => {
        const read = () => evaluate(`['parentEdges','detailEdges','choiceEdges'].map(id =>
          getComputedStyle(document.getElementById(id)).padding)`);
        await send('Emulation.setSafeAreaInsetsOverride', {insets:{top:11, right:13, bottom:17, left:19}});
        await evaluate("document.getElementById('outer').showModal()");
        expect(await read()).toEqual(['0px', '0px', '0px 0px 7px']);
        await evaluate("document.getElementById('inner').show()");
        expect(await read()).toEqual(['0px', '0px', '0px 0px 7px']);
        await evaluate("document.getElementById('inner').close(); document.getElementById('inner').showModal()");
        expect(await read()).toEqual(['0px', '11px 13px 17px 19px', '0px 0px 7px']);
        await send('Emulation.setSafeAreaInsetsOverride', {insets:{top:17, right:19, bottom:11, left:13}});
        expect(await read()).toEqual(['0px', '17px 19px 11px 13px', '0px 0px 7px']);
        expect(await evaluate("getComputedStyle(document.getElementById('detailEdges')).margin")).toBe('17px 0px 0px 13px');
        await evaluate("document.getElementById('inner').close(); document.getElementById('choices').showPopover()");
        expect(await read()).toEqual(['0px', '0px', '17px 19px 7px 13px']);
        await evaluate("document.getElementById('choices').hidePopover()");
        expect(await read()).toEqual(['0px', '0px', '0px 0px 7px']);
      });
    });

    test(`${mode} a native dialog close reaches its owning action after dismissal or a successful save`, async () => {
      const source = readFileSync('web/tests/fixtures/dialog-closure.contract','utf8');
      await page(mode, source, async p => {
        const click = id => press(p, byTestId(id));
        const wait = (name, condition) => fixtureReady(p, name, condition);
        const observed = n => wait('close ' + n, `document.querySelector('[data-testid="notifications"]').textContent === "${n}"`);
        const escape = async () => {
          for (const type of ['keyDown','keyUp']) await p.send('Input.dispatchKeyEvent',{type,key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
        };
        await click('open');
        await click('guard');
        await escape();
        expect(await p.evaluate("first.open && document.querySelector('[data-testid=notifications]').textContent === '0'")).toBe(true);
        await escape(); await observed(1);
        expect(await p.evaluate('document.activeElement.dataset.testid')).toBe('open');
        await click('open'); await click('done'); await observed(2);
        await click('open');
        for (const type of ['mousePressed','mouseReleased']) await p.send('Input.dispatchMouseEvent',{type,x:2,y:2,button:'left',clickCount:1});
        await observed(3);
        await click('open');
        await p.evaluate(`globalThis.fetch = (url, opts) => new Promise(resolve => {
          globalThis.pendingSave = [String(url),opts.method,JSON.parse(opts.body)];
          globalThis.replyToSave = ok => resolve(Response.json({ok},{status:ok?200:503}));
        }); const field = first.querySelector('input'); field.value='edited'; field.dispatchEvent(new Event('input',{bubbles:true}));`);
        await click('save'); await wait('pending save','!!globalThis.replyToSave');
        expect(await p.evaluate('pendingSave')).toEqual(['https://draft.example/save','POST',{value:'edited'}]);
        expect(await p.evaluate('first.open')).toBe(true);
        await p.evaluate('replyToSave(false); globalThis.replyToSave=null');
        await wait('failed save',"document.querySelector('[data-testid=status]').textContent==='retry'");
        expect(await p.evaluate("first.open && first.querySelector('input').value==='edited'")).toBe(true);
        await click('save'); await wait('retry','!!globalThis.replyToSave');
        await p.evaluate('replyToSave(true)'); await observed(4);
        expect(await p.evaluate('first.open')).toBe(false);
        await click('open'); await click('next'); await observed(5);
        expect(await p.evaluate("!first.open && second.matches(':modal') && document.querySelector('[data-testid=selection]').textContent === 'second'")).toBe(true);
      });
    }, 60000);

    test(`${mode} an unconditional dialog can use a finite id expression`, async () => {
      const {status, result} = await publish(mode, finiteDialog, publisher, {inspect:true});
      expect(status, 'the unconditional finite-id dialog must publish').toBe(0);
      expect(result.findings).toEqual([]);
      const product = await publish(mode, finiteDialog);
      expect(product.html, 'one dialog needs no lookup by the ID of its copy')
        .not.toContain('r.getRootNode().getElementById(id)');
      await page(mode, product, async p => {
        await press(p, 'button:nth-of-type(2)');
        expect(await p.evaluate("document.querySelector('dialog').id")).toBe('other');
        await press(p, byTestId('reveal'));
        expect(await openDialogs(p)).toEqual([]);
        await press(p, 'button:nth-of-type(2)');
        await press(p, byTestId('reveal'));
        expect(await openDialogs(p)).toEqual(['confirm']);
      });
    });
  }

  function retiringDialog(kind) {
    const [initial, source, write] = kind === 'conditional arm'
      ? ['true', 'if present', 'false']
      : ['["first","second"]', 'for row in present key=row', '["second"]'];
    return `component App
  state current = ${initial}
  derive present = current
  action reveal
    current = ${write}
    showModal("confirm")
  view
    column
      ${source}
        column
          button "Reveal" press=reveal
          dialog id="confirm" aria-label="Confirmation"
            text "Confirmation"
`;
  }

  for (const mode of modes) {
    for (const kind of ['conditional arm', 'keyed row']) {
      test(`${mode} a dialog turn cannot remove its own ${kind}`, async () => {
        const source = retiringDialog(kind);
        const {status, result, outputExists, file} = await publish(mode, source, publisher, {inspect:true});
        expect(status, `the turn must refuse before a write can remove its own ${kind}`).toBe(1);
        expect(outputExists).toBe(false);
        const start = source.indexOf('showModal(');
        expect(result.findings.map(({id,message,range}) => ({id,message,range}))).toEqual([{
          id:'web.static-required',
          message:'browser Command showModal target "confirm" may be removed by this handler. Keep its arm and row unchanged while opening it.',
          range:{file, start, end:start + 'showModal'.length, line:6, column:5},
        }]);
      });
    }
  }

  const leavingDialogs = [
    ['conditional arm', 'true', 'if current', 'current = false'],
    ['keyed row', '["first","second"]', 'for row in current key=row', 'current = ["second"]'],
  ];
  for (const mode of modes) {
    for (const [kind, initial, source, write] of leavingDialogs) {
      test(`${mode} a dialog closes in the turn that removes its ${kind}`, async () => {
        const app = `component App
  state current = ${initial}
  action reveal
    showModal("confirm")
  action leave
    ${write}
    close("confirm")
  view
    column
      ${source}
        column
          button "Reveal" press=reveal testId="reveal"
          dialog id="confirm" aria-label="Confirmation"
            button "Leave" press=leave testId="leave"
`;
        await page(mode, app, async p => {
          const first = (await frameOfDialogs(p))[0][1];
          await press(p, byTestId('reveal'));
          expect(await openDialogs(p)).toEqual([first]);
          await press(p, 'dialog[open] ' + byTestId('leave'));
          const left = await frameOfDialogs(p);
          expect(left.map(([, id]) => id)).not.toContain(first);
          expect(await openDialogs(p)).toEqual([]);
        });
      });
    }
  }

  const routedDialogButtons = readFileSync('web/tests/fixtures/dialog-shared-button.contract', 'utf8');

  for (const mode of modes) {
    test(`${mode} sibling button shapes keep the opening visit's row keys`, async () => {
      const control = replaceOnce(routedDialogButtons, 'showModal("confirm")', 'label = "Opened"');
      const {html} = await publish(mode, control);
      expect(html, 'the control must select shared button actions').toContain('function shapeDoor(');
      await page(mode, routedDialogButtons, async p => {
        await press(p, byTestId('next'));
        await fixtureReady(p, 'both visits are mounted', "document.querySelectorAll('dialog').length===2");
        const ids = (await frameOfDialogs(p)).map(([,id]) => id);
        expect(new Set(ids).size).toBe(2);
        await press(p, byTestId('open-two') + ':not([inert] *)');
        expect(await openDialogs(p), 'the second visit opens the dialog with its captured row keys').toEqual([ids[1]]);
      });
    });
  }

  for (const mode of modes) {
    test(`${mode} focus resolves the modal's expanded id in the current visit`, async () => {
      const source = replaceOnce(dialogCopySource, '    showModal(`${prefix}-confirmation`)\n',
        '    showModal(`${prefix}-confirmation`)\n    focus("pushed-workspace-confirmation")\n');
      await page(mode, source, async p => {
        for (let visit = 1; visit <= 2; visit++) {
          await press(p, byTestId('push-visit'));
          await fixtureReady(p, 'the pushed visits are mounted',
            `document.querySelectorAll('${byTestId('pushed-workspace-dialog')}').length===${visit}`);
        }
        const copies = (await frameOfDialogs(p)).filter(([name]) => name === 'pushed-workspace-dialog');
        const id = copies[1][1];
        await press(p, byTestId('pushed-workspace-open') + ':not([inert] *)');
        expect(await openDialogs(p)).toEqual([id]);
        expect(await p.evaluate('focusCalls'), 'focus finds the expanded alias in the opening row')
          .toContainEqual(['focus', id, true]);
        expect(await p.evaluate('document.activeElement.id')).toBe(id);
      });
    });
  }

  const conditionalDialog = readFileSync('web/tests/fixtures/dialog-conditional-copy.contract', 'utf8');

  for (const mode of modes) {
    test(`${mode} conditional dialog copies cannot share a document id`, async () => {
      const {status, result, outputExists} = await publish(mode, conditionalDialog, publisher, {inspect:true});
      expect(status, 'two conditional dialog copies sharing one id must be refused').toBe(1);
      expect(outputExists).toBe(false);
      // The copies share the handler that opens them.
      expect(result.findings).toHaveLength(1);
      const [{message, range}] = result.findings;
      expect(message).toBe('browser Command showModal target "shared-confirmation" is shared by more than one dialog copy. Give each copy a distinct id.');
      expect(range.start).toBe(conditionalDialog.indexOf('showModal('));
    });

    test(`${mode} one conditional dialog copy retains its plain id`, async () => {
      const source = replaceOnce(conditionalDialog,
        '      if second:\n        Pane(prefix="shared", side="second")\n', '');
      const cold = await page(mode, source, p => p.evaluate("document.querySelector('dialog').id"), {cold:true});
      expect(cold).toBe('shared-confirmation');
      await page(mode, source, async p => {
        expect(await openDialogs(p)).toEqual([]);
        await press(p, byTestId('first'));
        expect(await openDialogs(p)).toEqual([cold]);
      });
    });
  }
}
