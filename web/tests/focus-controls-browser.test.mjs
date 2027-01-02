import {publishedPages} from './support/published-pages.mjs';
import {registerPublishedRows} from './support/published-rows.mjs';
import {registerSelectionRegressions} from './support/selection-regressions.mjs';
import {registerWindowedListbox} from './support/windowed-listbox.mjs';
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {brotliCompressSync, constants as compression} from 'node:zlib';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady} from './support/browser.mjs';
import {registerScrollCommands} from './support/scroll-commands.mjs';
import {
  byTestId, dialogCopySource, dialogRelations, duplicateDialog, frameOfDialogs, openDialogs, outsideDialog,
  registerDialogRegressions,
} from './support/dialog-regressions.mjs';
import {
  choices, formats, choiceKeys, modes, kinds, fieldKinds, activations, app, column, readLog, focusSource, withEvents, blurSource,
  editorSource, publisher, temp, publish, page, pointerAt, pointer, press, key, selectText, read, project,
  agreesWithCold, focusFailures, move, replaceOnce, patch, drop, blurFailures, activateToolbar,
  toolbarFailures, rewrite, rewriteFailures, compose, compositionFailures, commandWork, commandFailures,
  rowLoop, rowWork, editorWork, editorExcess, literalRowSource, nestedRowSource, activeTestId,
} from './focus-controls.mjs';

for (const mode of modes) {
  registerSelectionRegressions({mode, app, column, editorSource, page, publish, key, activeTestId, read, readLog, press, patch});
  registerPublishedRows({mode, page, press, publish});

  test(`${mode} focus commands read the committed DOM in the input task`, async () => {
    const accepted = [];
    for (const kind of kinds) {
      const {initial, frame, dom} = await page(mode, focusSource(kind), async p => {
        const initial = await project(p);
        const frame = await move(p);
        return {initial, frame, dom:await project(p)};
      });
      expect(focusFailures(frame, kind, mode), kind).toEqual([]);
      await agreesWithCold(mode, focusSource(kind), initial);
      await agreesWithCold(mode, focusSource(kind, {mounted:true, events:frame.events}), dom);
      accepted.push(kind);
    }
    expect(accepted.length).toBe(9);
  }, 120000);

  // Linux and Windows press the same page.
  test(`${mode} a control in a pressed box acts alone`, async () => {
    const source = readFileSync('engine/core-engine/tests/contract/nested_press.contract', 'utf8');
    await page(mode, source, async p => {
      for (const [id, log] of [['share', 'Log share'], ['terms', 'Log share terms'], ['song', 'Log share terms card']]) {
        await press(p, byTestId(id));
        expect(await p.evaluate(`document.querySelector('${byTestId('log')}').textContent`)).toBe(log);
      }
    });
  }, 30000);

  test(`${mode} blur has one native delivery and no work when nothing holds focus`, async () => {
    const frames = await page(mode, blurSource(), async p => {
      const frames = [];
      await press(p, '[data-testid=drop]');
      expect((await read(p)).focusCalls).toEqual([]);
      frames.push(['', await project(p)]);
      await press(p, '#entry');
      frames.push(['focus;', await project(p)]);
      await key(p, 'Escape', 'Escape', 27);
      expect(blurFailures(await read(p))).toEqual([]);
      await press(p, '[data-testid=drop]');
      expect((await read(p)).focusCalls).toEqual([['blur', 'entry', true]]);
      frames.push(['focus;blur;', await project(p)]);
      return frames;
    });
    for (const [events, dom] of frames) await agreesWithCold(mode, blurSource(events), dom);
  }, 30000);

  test(`${mode} removeAllRanges clears only the app's document selection`, async () => {
    await page(mode, `atom mention prefix="@"
component App:
  state clears = 0
  state styled = "Styled body"
  state faces: AtomFace[] = [AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")]
  action edit(value: string):
    styled = value
  action clear:
    removeAllRanges()
    clears = clears + 1
  view:
    column:
      text "Message body" id="message" user-select="text"
      input id="draft" value="Draft body" aria-label="Draft"
      text "Reply" id="reply" user-select="text"
      textarea id="styled" atoms="mention" value=styled input=edit aria-label="Styled"
      textarea id="locked" atoms="mention" atomFaces=faces value="Hi @ada there" readonly=true aria-label="Locked"
      button "Clear" id="clear" press=clear retainFocus=true
      text clears.toString() id="count"
`, async p => {
      const {evaluate} = p;
      await evaluate(`(() => {
        const outside = document.createElement('p');
        outside.id = 'outside';
        outside.textContent = 'Outside the app';
        document.documentElement.append(outside);
      })()`);
      const clear = async count => {
        await press(p, '#clear');
        expect(await evaluate('pageErrors')).toEqual([]);
        expect(await evaluate("document.getElementById('count').textContent")).toBe(String(count));
      };
      await evaluate("getSelection().selectAllChildren(document.getElementById('message'))");
      expect(await evaluate('String(getSelection())')).toBe('Message body');
      await clear(1);
      expect(await evaluate('getSelection().rangeCount')).toBe(0);
      await evaluate("getSelection().selectAllChildren(document.getElementById('outside'))");
      await clear(2);
      expect(await evaluate('String(getSelection())')).toBe('Outside the app');
      await evaluate("getSelection().setBaseAndExtent(document.getElementById('message'), 0, document.getElementById('outside'), 1)");
      await clear(3);
      expect(await evaluate('getSelection().rangeCount')).toBe(1);
      expect(await evaluate("document.getElementById('styled').isContentEditable")).toBe(true);
      let count = 3;
      for (const [id, start, end, typed] of [
        ['draft', 0, 5, '! body'], ['draft', 2, 2, '! !body'],
        ['styled', 0, 6, '! body'], ['styled', 2, 2, '! !body'],
      ]) {
        await evaluate(`document.getElementById('${id}').focus(); document.getElementById('${id}').setSelectionRange(${start}, ${end})`);
        await clear(++count);
        await key(p, '!', 'Digit1', 49, 8);
        expect(await evaluate(`document.getElementById('${id}').value`), id).toBe(typed);
      }
      // A triple click ends the selection at the start of the editor below the text.
      const {x, y} = await pointerAt(p, '#reply');
      for (const clickCount of [1, 2, 3]) for (const type of ['mousePressed', 'mouseReleased']) {
        await p.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount});
      }
      expect(await evaluate("document.getElementById('styled').contains(getSelection().focusNode)")).toBe(true);
      await clear(++count);
      expect(await evaluate('getSelection().rangeCount')).toBe(0);
      const kept = [];
      for (const target of ['#locked', '#locked [data-exact-atom]']) {
        await evaluate(`getSelection().selectAllChildren(document.querySelector('${target}'))`);
        await clear(++count);
        kept.push(await evaluate('String(getSelection())'));
      }
      expect(kept).toEqual(['Hi Ada there', 'Ada']);
    });
  }, 30000);

  test(`${mode} removeAllRanges clears a drag inside a shadow embed`, async () => {
    const {output} = await publish(mode, `component App:
  state clears = 0
  action clear:
    removeAllRanges()
    clears = clears + 1
  view:
    column:
      text "Message body" id="message" user-select="text"
      input id="draft" value="Draft body" aria-label="Draft"
      textarea id="note" value="Note body" aria-label="Note"
      button "Clear" id="clear" press=clear
      text clears.toString() id="count"
`, undefined, {embed: true});
    const html = `<!doctype html><p id="outside">Outside the app</p><div id="host"></div>
<script type="module">import {mount} from './index.js'; mount(host); globalThis.app = host.shadowRoot;</script>`;
    await page(mode, {output, html}, async p => {
      const {evaluate, send} = p;
      const box = id => evaluate(`(() => {
        const {left, top, width, height} = app.getElementById('${id}').getBoundingClientRect();
        return {left, x: left + width / 2, y: top + height / 2};
      })()`);
      const clear = async count => {
        await evaluate("app.getElementById('clear').click()");
        expect(await evaluate("app.getElementById('count').textContent")).toBe(String(count));
      };
      await fixtureReady(p, '/', "!!globalThis.app?.getElementById('clear')");
      const {left, x, y} = await box('message');
      const mouse = (type, x) => send('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons: 1, clickCount: 1});
      await mouse('mousePressed', left + 1);
      await mouse('mouseMoved', x);
      await mouse('mouseReleased', x);
      expect(await evaluate('String(getSelection())')).not.toBe('');
      await clear(1);
      expect(await evaluate('getSelection().rangeCount')).toBe(0);
      await evaluate("getSelection().selectAllChildren(document.getElementById('outside'))");
      await clear(2);
      expect(await evaluate('String(getSelection())')).toBe('Outside the app');
      // Chromium reports the focused field as a range around it.
      let count = 2;
      for (const id of ['draft', 'note']) for (const range of [[0, 5], [2, 2]]) {
        await evaluate(`app.getElementById('${id}').focus(); app.getElementById('${id}').setSelectionRange(${range})`);
        await clear(++count);
        expect(await evaluate(`[app.getElementById('${id}').selectionStart, app.getElementById('${id}').selectionEnd]`), id).toEqual(range);
      }
    });
  }, 30000);

  test(`${mode} removeAllRanges clears a selection of a whole fragment in a shadow tree`, async () => {
    const {html} = await publish(mode, `component App:
  action clear:
    removeAllRanges()
  view:
    column:
      text "Message body" user-select="text"
      button "Clear" id="clear" press=clear
`, undefined, {fragment: 'left'});
    const host = `<!doctype html><div id="left"><template shadowrootmode="open">${html}</template></div>`;
    await page(mode, {html: host}, async ({evaluate}) => {
      const selected = await evaluate(`(() => {
        const root = document.getElementById('left').shadowRoot;
        getSelection().selectAllChildren(root);
        const before = getSelection().rangeCount;
        root.getElementById('clear').click();
        return [before, getSelection().rangeCount];
      })()`);
      expect(await evaluate('pageErrors')).toEqual([]);
      expect(selected).toEqual([1, 0]);
    });
  }, 30000);

  test(`${mode} toolbar press keeps pointer focus and remains keyboard accessible`, async () => {
    let accepted = 0;
    for (const kind of fieldKinds) for (const scope of ['none', 'button', 'column']) for (const act of activations) {
      const parent = scope === 'column' ? '  view:\n    column retainFocus=true:\n' : column;
      const source = events => editorSource(kind, scope === 'button', {events, parent});
      const {before, frame, dom} = await page(mode, source(), async p => {
        await selectText(p);
        expect(await read(p)).toMatchObject({active:'entry', selection:[1, 2, 'forward'], events:'focus;'});
        const before = await project(p);
        if (act === 'mouse') await p.evaluate(`document.querySelector('[data-testid=toolbar]').addEventListener('pointerdown',e=>e.stopPropagation())`);
        const frame = await activateToolbar(p, act);
        expect(toolbarFailures(frame, scope !== 'none' && ['mouse', 'touch'].includes(act)), `${kind} ${scope} ${act}`).toEqual([]);
        return {before, frame, dom:await project(p)};
      });
      await agreesWithCold(mode, source('focus;'), before);
      await agreesWithCold(mode, source(frame.events), dom);
      accepted++;
    }
    expect(accepted).toBe(24);
  }, 120000);

  test(`${mode} input rewrites carry the caret past visible changes only`, async () => {
    const source = editorSource('input', true).replace('abcXYZdef', 'a\\u{d}\\nbcXYZdef');
    await page(mode, source, async p => {
      expect(rewriteFailures(await rewrite(p))).toEqual([]);
    });
  });

  test(`${mode} textarea rewrites preserve selection and defer writes during composition`, async () => {
    const rewritten = await page(mode, editorSource('textarea', true), async p => {
      expect(rewriteFailures(await rewrite(p))).toEqual([]);
      return project(p);
    });
    await agreesWithCold(mode, editorSource('textarea', true, {text:'abcXYZdef', events:'focus;rewrite;'}), rewritten);
    const frames = await page(mode, editorSource('textarea', true), async p => {
      const composing = await compose(p);
      expect(composing).toMatchObject({value:'a日cdef', events:'focus;input;'});
      const before = await project(p, true);
      await press(p, '[data-testid=rewrite]');
      const held = await read(p);
      expect(compositionFailures(composing, held)).toEqual([]);
      expect(held.draft).toBe('abcXYZdef');
      const during = await project(p, true);
      await p.send('Input.insertText', {text:'日'});
      const after = await read(p);
      expect(after).toMatchObject({active:'entry', value:'abcXYZdef', events:'focus;input;rewrite;'});
      return [[composing, before], [held, during], [after, await project(p)]];
    });
    for (const [{draft, events}, dom] of frames) {
      await agreesWithCold(mode, editorSource('textarea', true, {text:draft, events}), dom);
    }
  }, 30000);

  const seeds = [
    ['focus before writes', focusSource('mounted'), move,
      frame => focusFailures(frame, 'mounted'),
      patch('result=commitBrowserTurn(...args);',
        'result=commitBrowserTurn((...bodyArgs)=>{args[0](...bodyArgs);for(const [apply,id,key] of commands)apply(id,key);commands.length=0;},...args.slice(1));'),
      ['active element', 'focus delivery', 'native focus attempts']],
    ['focus deferred to a timer', focusSource('input'), move, frame => focusFailures(frame, 'input'),
      patch('node.focus?.();', 'setTimeout(()=>node.focus?.());'),
      ['active element', 'focus delivery', 'native focus attempts']],
    ['focus twice', focusSource('input'), move, frame => focusFailures(frame, 'input'),
      patch('node.focus?.();', '{node.focus?.();node.focus?.();}'), ['native focus attempts']],
    ['blur delivery twice', blurSource(), drop, blurFailures,
      patch('node.blur?.();', "{node.blur?.();node.dispatchEvent(new FocusEvent('blur'));}"), ['blur delivery']],
    ['toolbar gains touch focus', editorSource('input', true),
      async p => {await selectText(p); return activateToolbar(p, 'touch');},
      frame => toolbarFailures(frame, true),
      patch('if(scope&&r.contains(scope)', "if(event.pointerType!=='touch'&&scope&&r.contains(scope)"),
      ['active element', 'event order']],
    ['toolbar loses its Tab stop', editorSource('input', true),
      async p => {await selectText(p); return activateToolbar(p, 'Enter');},
      frame => toolbarFailures(frame, false),
      patch('data-testid="toolbar"', 'data-testid="toolbar" tabindex="-1"'), ['active element', 'event order', 'selection', 'value']],
    ['rewrite moves the caret to the end', editorSource('textarea', true), rewrite, rewriteFailures,
      patch('n.setSelectionRange(a,b,d)',
        'n.setSelectionRange(n.value.length,n.value.length)'), ['caret']],
    ['rewrite overwrites marked text', editorSource('textarea', true),
      async p => {
        const before = await compose(p);
        await press(p, '[data-testid=rewrite]');
        return [before, await read(p)];
      },
      ([before, after]) => compositionFailures(before, after),
      patch('if(n.composing||n._hold){if(write)n._owed=true;return}',
        'if(n.composing&&write)n.value=n.model;if(n.composing||n._hold){if(write)n._owed=true;return}'),
      ['marked text', 'selection']],
  ];
  for (const [name, source, run, failures, seed, reasons] of seeds) {
    test(`${mode} seed: ${name}`, async () => {
      expect(failures(await page(mode, source, run))).toEqual([]);
      expect(failures(await page(mode, source, run, {seed}))).toEqual(reasons);
      console.info(`${mode} seed ${name} refused for ${reasons.join(', ')}`);
      if (name === 'rewrite moves the caret to the end') console.info(`seed refused: rewrite moves the caret to the end :: ${reasons.join(', ')} (${mode})`);
    });
  }
}

for (const mode of modes) {
  test(`${mode} keeps the focused editor across the 48-node cold patch threshold`, async () => {
    for (const labels of [44, 45]) {
      const source = `component App:
  state draft = ""
  action edit(value: string):
    draft = value
  view:
    column:
      if draft != "":
        text draft testId="echo"
      input id="entry" value=draft input=edit aria-label="Name"
` + '      text "x"\n'.repeat(labels);
      const product = await publish(mode, source);
      expect(product.html.includes('let coldPatch=false')).toBe(mode === 'release' && labels === 45);
      await page(mode, product, async p => {
        await press(p, '#entry');
        for (const [name, code, number, value] of [
          ['a', 'KeyA', 65, 'a'], ['b', 'KeyB', 66, 'ab'],
          ['Backspace', 'Backspace', 8, 'a'], ['Backspace', 'Backspace', 8, ''],
        ]) {
          await key(p, name, code, number);
          expect(await p.evaluate(`(() => {
            const field = document.getElementById('entry');
            return [document.activeElement === field, field.value, field.selectionStart,
              field.selectionEnd, document.querySelector('[data-testid=echo]')?.textContent ?? null];
          })()`)).toEqual([true, value, value.length, value.length, value || null]);
        }
      });
    }
  }, 20000);

  test(`${mode} cold textarea is a native editor with its complete initial value`, async () => {
    const value = '\nfirst\n<&</textarea>\nlast';
    const source = app + column + `      textarea id="entry" aria-label="Draft" value=${JSON.stringify(value)}\n` +
      '      text "" testId="events"\n';
    const frame = await page(mode, source, read, {cold:true});
    expect(frame).toMatchObject({tag:'textarea', value});
  });
}

const routeSource = `routes nav:
  tab home "/":
    detail "/detail"
  tab other "/other"
  notfound
` + app + withEvents('') + `  action move:
    nav = push(nav, "/detail")
    focus("entry")
  view:
    column:
      if top(nav).name == "home":
        button "Open" testId="move" press=move
      else:
        input id="entry" aria-label="Destination" focus=enter blur=leave
` + readLog;

function refusedSource() {
  return focusSource('mounted')
    .replace('  action move:\n', '  state divisor = 0\n  state total = 1\n  action refuse:\n    focus("entry")\n    mounted = true\n    total = total / divisor\n  action move:\n')
    .replace('      button "Move"', '      button "Refuse" testId="refuse" press=refuse\n      text `${total}` testId="total"\n      button "Move"');
}

for (const mode of modes) {
  test(`${mode} focus and blur keep their source order across native event turns`, async () => {
    const source = blurSource().replace('  action drop:\n    blur()', '  action drop:\n    focus("entry")\n    blur()');
    await page(mode, source, async p => {
      await press(p, '[data-testid=drop]');
      expect(await read(p)).toMatchObject({
        active:'body', events:'focus;blur;',
        focusCalls:[['focus', 'entry', true], ['blur', 'entry', true]],
      });
    });
  });

  test(`${mode} command lands on the destination of a same-action navigation`, async () => {
    const result = await page(mode, routeSource, async p => {
      const frame = await move(p);
      expect(await p.evaluate('location.pathname')).toBe('/detail');
      expect(frame).toMatchObject({active:'entry', events:'focus;', focusCalls:[['focus', 'entry', true]]});
      return project(p);
    });
    await agreesWithCold(mode, routeSource.replace('state events = ""', 'state events = "focus;"'), result, {path:'/detail/'});
  });

  test(`${mode} a refused action discards its command and leaves the next turn usable`, async () => {
    await page(mode, refusedSource(), async p => {
      const before = await project(p);
      await press(p, '[data-testid=refuse]');
      expect(await project(p)).toEqual(before);
      const refused = await read(p);
      expect(refused).toMatchObject({active:'refuse', focusCalls:[], events:'', tag:null});
      if (mode === 'development') expect(await p.evaluate('document.body.exact.verdict')).toBe('CommitRefused');
      expect(focusFailures(await move(p), 'mounted')).toEqual([]);
    });
  });

  test(`${mode} document retirement aborts an already captured focus action`, async () => {
    await page(mode, focusSource('mounted'), async p => {
      await p.evaluate(`(() => {
        const door=document.querySelector('[data-testid=move]').onclick;
        addEventListener('pagehide',event=>{
          door({stopPropagation(){}});
          sessionStorage.setItem('retired',JSON.stringify({
            trusted:event.isTrusted,persisted:event.persisted,
            target:!!document.getElementById('entry'),
            events:document.querySelector('[data-testid=events]').textContent,
            focusCalls,verdict:document.body.exact?.verdict,
          }));
        });
      })()`);
      const next = await p.evaluate("new URL('/next',location.href).href");
      await p.send('Page.navigate', {url:next});
      await fixtureReady(p, 'retired document', "location.pathname==='/next'&&document.readyState==='complete'");
      const result = await p.evaluate("JSON.parse(sessionStorage.getItem('retired'))");
      expect(result).toMatchObject({trusted:true, persisted:false, target:false, events:'', focusCalls:[]});
      if (mode === 'development') expect(result.verdict).toBe('OwnerGone');
    }, {
      onRequest(path, request) {
        if (path === '/next') return new Response('<!doctype html><title>Next page</title><script>window.pageErrors=[]</script>', {headers:{'content-type':'text/html'}});
      },
    });
  }, 30000);

  test(`${mode} focus reaches a new field beside a field named nodeType`, async () => {
    await page(mode, focusSource('input'), async p => {
      await p.evaluate(`(() => {
        const form = document.createElement('form');
        form.innerHTML = '<input name="nodeType"><input id="entry">';
        document.getElementById('entry').replaceWith(form);
      })()`);
      expect((await move(p)).active).toBe('entry');
    });
  });

  test(`${mode} authored text can contain command code and legacy hook names`, async () => {
    const marker = '/*turn.effects*/ /*turn.command-begin*/ /*control.focus-missing*/ function focusById(id) { }';
    const source = focusSource('mounted')
      .replace('    focus("entry")', `    events = ${JSON.stringify(marker)}\n    focus("entry")`);
    await page(mode, source, async p => {
      const frame = await move(p);
      expect(frame).toMatchObject({active:'entry', events:marker + 'focus;', focusCalls:[['focus', 'entry', true]]});
    });
  });

  test(`${mode} native focus scrolls and keeps browser focus-ring heuristics`, async () => {
    for (const keyboard of [false, true]) {
      const source = focusSource('button').replace('id="entry"', 'id="entry" margin-top=1600');
      await page(mode, source, async p => {
        if (keyboard) {
          await key(p, 'Tab', 'Tab', 9);
          await key(p, 'Enter', 'Enter', 13);
        } else await move(p);
        const frame = await read(p);
        expect(focusFailures(frame, 'button')).toEqual([]);
        expect(frame.ring).toBe(keyboard);
        expect(await p.evaluate('window.scrollY')).toBeGreaterThan(700);
      });
    }
  });
}

test('development focus and blur have bounded mount work at both retained sizes', async () => {
  for (const selection of ['input','mounted','keyed','nested','embedded','dialog','blur']) for (const siblings of [8, 64]) {
    const result = await commandWork(siblings, selection);
    expect(result.retained).toBe(siblings);
    expect(commandFailures(result, selection), JSON.stringify(result)).toEqual([]);
    if (selection === 'input') expect(result.initialVisits).toBe(1);
    console.info('FOCUS_WORK=' + JSON.stringify({selection, ...result}));
  }
});

test('development extra lookups and a layout read fail the command work law', async () => {
  const lookup = 'const group=focusTargets.get(id);';
  const layout = 'node.focus?.();';
  for (const siblings of [8, 64]) {
    const extra = await commandWork(siblings, 'input', patch(lookup, lookup + 'focusTargets.get(id);'));
    expect(commandFailures(extra, 'input')).toEqual(['lookups']);
    const forced = await commandWork(siblings, 'input', patch(layout, 'node.getBoundingClientRect();' + layout));
    expect(commandFailures(forced, 'input')).toEqual(['getBoundingClientRect']);
  }
});

test('development a retaining pointer press has one turn and zero focus moves', async () => {
  for (const kind of fieldKinds) for (const siblings of [8, 64]) for (const method of ['mouse', 'touch']) {
    await page('development', editorSource(kind, true, {siblings}), async p => {
      await selectText(p);
      await p.evaluate(`(() => {
        window.focusMoves=0;
        addEventListener('focus',()=>focusMoves++,true);
        addEventListener('blur',()=>focusMoves++,true);
        document.body.turnWork.turns=0;
        window.started=performance.now();
      })()`);
      const frame = await activateToolbar(p, method);
      const work = await p.evaluate('({turns:document.body.turnWork.turns,focusMoves,ms:performance.now()-started})');
      expect(toolbarFailures(frame, true)).toEqual([]);
      expect(work).toMatchObject({turns:1, focusMoves:0});
      console.info('RETAIN_WORK=' + JSON.stringify({kind, siblings, method, ...work}));
    });
  }
});
test('development textarea input stays within the text-input work bound', async () => {
  for (const kind of fieldKinds) for (const siblings of [8, 64]) {
    const result = await editorWork(kind, siblings);
    expect(result.retained).toBe(siblings);
    expect(editorExcess(result, siblings), JSON.stringify(result)).toEqual([]);
    console.info('EDITOR_WORK=' + JSON.stringify({kind, ...result}));
  }
});

if (process.env.EXACT_FOCUS_BASELINE) {
  test('the main publisher supplies the text-input reference at both sizes', async () => {
    for (const siblings of [8, 64]) {
      const result = await editorWork('input', siblings, rowWork, process.env.EXACT_FOCUS_BASELINE);
      expect(editorExcess(result, siblings)).toEqual([]);
      expect(result.retained).toBe(siblings);
      console.info('MAIN_EDITOR_WORK=' + JSON.stringify(result));
    }
  });
}

test('development excess editor work fails the same law', async () => {
  for (const siblings of [8, 64]) {
    const result = await editorWork('textarea', siblings, patch(rowLoop, rowLoop + 'editorWork.rows+=2;'));
    expect(editorExcess(result, siblings)).toEqual(['rows']);
    console.info('EDITOR_EXCESS=' + JSON.stringify(result));
  }
});

// A piece of the script that each command or property selects.
const helpers = {
  focus: 'function focusById(',
  blur: 'function blurActive(',
  clearSelection: 'function clearSelection(',
  retainFocus: '[data-exact-retain-focus]',
  textarea: 'function writeTextarea(',
  scopedDialog: 'r.getRootNode().getElementById(id)',
};

test('removeAllRanges keeps a second range outside the app in Firefox', async () => {
  const {html} = await publish('release', `component App:
  action clear:
    removeAllRanges()
  view:
    column:
      text "First" id="first" user-select="text"
      text "Second" id="second" user-select="text"
      button "Clear" id="clear" press=clear
`);
  const host = await suiteBrowser('firefox');
  try {
    const p = await host.newPage();
    await p.setContent(html);
    const left = ids => p.evaluate(ids => {
      if (!document.getElementById('outside')) {
        document.documentElement.append(Object.assign(document.createElement('p'), {id: 'outside', textContent: 'Outside'}));
      }
      const selection = getSelection();
      selection.removeAllRanges();
      for (const id of ids) {
        const range = document.createRange();
        range.selectNodeContents(document.getElementById(id));
        selection.addRange(range);
      }
      const before = selection.rangeCount;
      document.getElementById('clear').click();
      return [before, selection.rangeCount];
    }, ids);
    expect(await left(['first', 'second'])).toEqual([2, 0]);
    expect(await left(['first', 'outside'])).toEqual([2, 2]);
  } finally {
    await host.close();
  }
}, 30000);

test('publication selects only the requested helpers and records their bytes', async () => {
  const params = {[compression.BROTLI_PARAM_QUALITY]:11, [compression.BROTLI_PARAM_LGWIN]:22};
  const size = text => ({raw:Buffer.byteLength(text), brotli:brotliCompressSync(text, {params}).length});
  const measure = html => {
    const script = Array.from(html.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/g), match=>match[1]).join('');
    return {script:size(script), document:size(html)};
  };
  const dialog = replaceOnce(dialogCopySource, '      Pane(prefix=`${prefix}-activity`)\n', '');
  const dialogControl = replaceOnce(dialog, '    showModal(`${prefix}-confirmation`)\n', '');
  const byteCount = {raw:expect.any(Number), brotli:expect.any(Number)};
  const scopedBytes = [];
  for (const mode of modes) {
    const focus = focusSource('input');
    const blur = blurSource().replace(' retainFocus=true', '');
    const retain = editorSource('input', true).replace('press=rewrite retainFocus=true','press=rewrite');
    const textarea = editorSource('textarea', false);
    for (const [name, yes, no] of [
      ['focus', focus, focus.replace('    focus("entry")\n', '')],
      ['blur', blur, blur.replaceAll('blur()', 'events = events')],
      ['clearSelection', blur.replaceAll('blur()', 'removeAllRanges()'), blur],
      ['retainFocus', retain, editorSource('input', false)],
      ['textarea', textarea, textarea.replace(' value=draft', '')],
      ['scopedDialog', dialog, dialogControl],
    ]) {
      const enabled = (await publish(mode, yes)).html;
      const disabled = (await publish(mode, no)).html;
      expect(enabled).toContain(helpers[name]);
      expect(disabled).not.toContain(helpers[name]);
      const withFeature = measure(enabled), without = measure(disabled);
      const reading = {mode, name, withFeature, without};
      if (name === 'scopedDialog') scopedBytes.push(reading);
      console.info('FOCUS_BYTES=' + JSON.stringify(reading));
    }
    const controlledInput = editorSource('input', false);
    expect((await publish(mode, controlledInput)).html).toContain('function writeTextarea(');
    expect((await publish(mode, controlledInput.replace(' value=draft', ''))).html).not.toContain('function writeTextarea(');
  }
  expect(scopedBytes, 'both modes record raw and Brotli bytes for the scoped dialog and its control')
    .toEqual(modes.map(mode => ({
      mode, name:'scopedDialog',
      withFeature:{script:byteCount, document:byteCount},
      without:{script:byteCount, document:byteCount},
    })));
});

test('an app without focus commands publishes no focus helper', async () => {
  for (const fixture of ['apps/hello', 'apps/web-fixture/dialog-command'])
    for (const mode of modes) {
      const {html} = await publish(mode, readFileSync(fixture + '/app.contract', 'utf8'));
      for (const helper of Object.values(helpers)) expect(html, `${fixture} ${mode}`).not.toContain(helper);
    }
});

for (const mode of modes) {
  test(`${mode} focus finds a literal id in its calling keyed row`, async () => {
    const source = literalRowSource({inside:true, copies:2});
    const lookup = 'const nodes=focusRowTargets(group.rows,key,group.nodes)||group.nodes;';
    for (const seeded of [false,true]) await page(mode, source, async p => {
      for (const item of [1, 0]) {
        await press(p, `[data-testid=move${item}]`);
        expect(await activeTestId(p), 'target in the same keyed row').toBe((seeded ? 'move' : 'field') + item);
      }
    }, {seed:seeded ? patch(lookup, 'const nodes=group.nodes;') : undefined});
  });

  test(`${mode} nested action finds the field in its enclosing keyed row`, async () => {
    const rows = replaceOnce(nestedRowSource(), '["a","b"]', '["a","a,b","b]","b"]');
    const source = replaceOnce(rows, '        row\n', '        row inert=(shelf=="a,b")\n');
    const unkeyed = patch('focusRowTargets(group.rows,key,group.nodes)||group.nodes', 'group.nodes');
    const eager = patch('depth>best&&!blocked(node)', '!blocked(node)&&depth>best');
    for (const seed of [undefined, unkeyed, eager]) await page(mode, source, async p => {
      await p.evaluate(`(() => {
        const closest=Element.prototype.closest;
        globalThis.ancestorChecks=0;
        HTMLInputElement.prototype.closest=function(selector){
          if(selector==='[inert]')ancestorChecks++;
          return closest.call(this,selector);
        };
      })()`);
      for (const shelf of ['b','a']) {
        await press(p, `[data-testid=move-${shelf}]`);
        expect(await activeTestId(p)).toBe((seed === unkeyed ? 'move-' : 'entry-') + shelf);
      }
      // For b, only a and b improve the match. For a, only a does.
      expect(await p.evaluate('ancestorChecks') <= 3).toBe(seed !== eager);
    }, {seed});
  });

  test(`${mode} a keyed action reaches the nested field with the longest common path`, async () => {
    const source = app + '  state seen = ""\n' +
      '  action look:\n    seen = langOf("entry")\n    focus("entry")\n' + column +
      '      for lang in ["de","fr"] key=lang:\n        column lang=lang:\n' +
      '          for part in ["a","b"] key=part:\n' +
      '            input id="entry" testId=`entry-${lang}-${part}` aria-label="Entry"\n' +
      '          button "Look" testId=`look-${lang}` press=look\n      text seen testId="seen"\n';
    await page(mode, source, async p => {
      await press(p, '[data-testid=look-fr]');
      expect(await activeTestId(p)).toBe('entry-fr-a');
      expect(await p.evaluate('document.querySelector("[data-testid=seen]").textContent')).toBe('fr');
    });
  });

  test(`${mode} a keyed action prefers an open field to its inert row copy`, async () => {
    const source = app + '  action look:\n    focus("entry")\n' + column +
      '      for tag in ["de","fr"] key=tag:\n        column:\n' +
      '          input id="entry" inert=true aria-label="Covered"\n' +
      '          button "Look" testId=`look-${tag}` press=look\n' +
      '      input id="entry" testId="open" aria-label="Open"\n';
    await page(mode, source, async p => {
      await press(p, '[data-testid=look-fr]');
      expect(await activeTestId(p)).toBe('open');
    });
  });

  test(`${mode} outside commands focus the only mounted copy of each field`, async () => {
    const source = literalRowSource()
      .replace('  action move\n    focus("entry")',
        '  action first\n    focus("keyboard-first")\n  action last\n    focus("keyboard-last")')
      .replace('      button "Move" testId="move" press=move',
        '      button "Focus first" testId="move-first" press=first\n      button "Focus last" testId="move-last" press=last')
      .replace('          input id="entry" testId=`field${item}` aria-label="Entry"',
        '          input id="keyboard-first" testId="first" aria-label="First field"\n          input id="keyboard-last" testId="last" aria-label="Last field"');
    for (const seeded of [false,true]) await page(mode, source, async p => {
      for (const field of ['first','last']) {
        await press(p, `[data-testid=move-${field}]`);
        expect(await activeTestId(p), `focus on the ${field} field`).toBe(seeded ? 'move-' + field : field);
      }
      expect(await p.evaluate('focusCalls.map(([,id])=>id.split("@")[0])'))
        .toEqual(seeded ? [] : ['keyboard-first','keyboard-last']);
    }, {seed:seeded ? patch('row?.[0]??domId', 'domId') : undefined});
  });

  test(`${mode} publication refuses a known ambiguous focus id`, async () => {
    const source = literalRowSource({copies:2});
    for (const rows of ['["0","1"]', 'range(2)']) {
      const contract = source.replace('["0","1"]', rows).replace('testId=`field${item}`', 'testId="field"');
      await publish(mode, contract, undefined, {refused:/focus.*"entry".*ambiguous/});
    }
  });

  test(`${mode} focus refuses a second live copy and recovers after it leaves`, async () => {
    const source = literalRowSource({dynamic:true});
    for (const seeded of [false,true]) await page(mode, source, async p => {
      await press(p, '[data-testid=grow]');
      expect(await p.evaluate('document.querySelectorAll(\'[data-testid^="field"]\').length')).toBe(2);
      await press(p, '[data-testid=move]');
      expect(await activeTestId(p), 'ambiguous target leaves the caller focused').toBe(seeded ? 'field0' : 'move');
      expect(await p.evaluate('focusWarnings')).toEqual(mode === 'development' && !seeded
        ? [expect.stringMatching(/entry.*ambiguous/)] : []);
      await press(p, '[data-testid=shrink]');
      await press(p, '[data-testid=move]');
      expect(await activeTestId(p)).toBe('field0');
    }, {seed:seeded ? patch('if(nodes.size!==1)', 'if(!nodes.size)') : undefined});
  });

  test(`${mode} two embedded apps focus only inside the owning mount`, async () => {
    const [left, right] = await Promise.all(['left', 'right'].map(fragment =>
      publish(mode, focusSource('input'), undefined, {fragment})));
    for (const seeded of [false,true]) {
      const lookup = 'const node=nodes.values().next().value;';
      const candidate = seeded
        ? replaceOnce(right.html, lookup, 'const node=r.ownerDocument.getElementById(id);if(!r.contains(node))return;')
        : right.html;
      const product = {html:`<!doctype html><div id="left">${left.html}</div><div id="right">${candidate}</div>`};
      await page(mode, product, async p => {
        for (const mount of ['right', 'left']) {
          const blocked = seeded && mount === 'right';
          await press(p, `#${mount} [data-testid=move]`);
          expect(await p.evaluate('document.activeElement.id'), 'embedded field receives focus').toBe(blocked ? '' : 'entry');
          expect(await p.evaluate('document.activeElement.closest("#left,#right").id')).toBe(mount);
        }
      });
    }
  });

  test(`${mode} a refused focus names its reason once in development`, async () => {
    for (const reason of ['missing','outside the mount','inert','aria-hidden']) {
      let source = focusSource(reason === 'inert' ? 'input' : reason === 'outside the mount' ? 'absent' : reason === 'missing' ? 'absent' : 'aria-hidden');
      if (reason === 'inert') source = source.replace('      input id="entry"', '      column id="guard"\n        input id="entry"');
      const fragment = reason === 'outside the mount' ? 'mount' : undefined;
      const product = await publish(mode, source, undefined, {fragment});
      const html = fragment ? `<!doctype html><input id="entry"><div id="mount">${product.html}</div>` : product.html;
      await page(mode, {...product, html}, async p => {
        if (reason === 'inert') await p.evaluate("document.getElementById('guard').inert=true");
        await press(p, '[data-testid=move]');
        expect(await activeTestId(p), reason).toBe('move');
        expect(await p.evaluate('focusWarnings'), reason).toEqual(mode === 'development'
          ? [expect.stringMatching(new RegExp(`entry.*${reason}`))] : []);
      });
    }
  });

  test(`${mode} dialog and blur effects follow the action's order`, async () => {
    for (const [blurFirst, seeded] of [[true,false],[false,false],[true,true]]) {
      const source = app + '  action open\n' +
        (blurFirst ? '    blur()\n    showModal("confirm")\n' : '    showModal("confirm")\n    blur()\n') +
        column + `      input id="origin" aria-label="Origin"
      button "Open" testId="open" press=open retainFocus=true
      dialog id="confirm" aria-label="Confirm"
        input id="answer" aria-label="Answer" autofocus=true
`;
      await page(mode, source, async p => {
        await press(p, '#origin');
        await press(p, '[data-testid=open]');
        expect(await p.evaluate('document.querySelector("dialog").open')).toBe(true);
        expect(await p.evaluate('document.activeElement.id'), blurFirst ? 'blur then showModal' : 'showModal then blur')
          .toBe(blurFirst && !seeded ? 'answer' : '');
      }, {seed:seeded ? patch('of commands)apply(target,key);', 'of commands.reverse())apply(target,key);') : undefined});
    }
  });

  test(`${mode} a removed dialog refuses before any queued blur or write`, async () => {
    const source = app + `  state count = 0
  action open
    count = count + 1
    blur()
    showModal("confirm")
` + column + `      input id="origin" aria-label="Origin"
      button "Open" testId="open" press=open retainFocus=true
      text \`\${count}\` testId="count"
      dialog id="confirm" aria-label="Confirm"
        text "Confirm"
`;
    await page(mode, source, async p => {
      await press(p, '#origin');
      await p.evaluate('document.getElementById("confirm").remove()');
      await press(p, '[data-testid=open]');
      expect(await p.evaluate('document.activeElement.id')).toBe('origin');
      expect(await p.evaluate('document.querySelector("[data-testid=count]").textContent')).toBe('0');
      expect(await p.evaluate('document.getElementById("confirm")')).toBeNull();
      expect(await p.evaluate('focusCalls')).toEqual([]);
    });
  });

  test(`${mode} a refused native focus listener preserves the inner verdict`, async () => {
    const source = replaceOnce(
      replaceOnce(
        focusSource('input'),
        '  action enter:\n    events = events + "focus;"',
        '  state zero = 0\n  state count = 1\n  action enter:\n    events = "changed"\n    count = count / zero',
      ),
      '      text events',
      '      text `${count}` testId="count"\n      text events',
    );
    for (const seeded of mode === 'development' ? [false,true] : [false]) await page(mode, source, async p => {
      const frame = await move(p);
      expect(frame).toMatchObject({active:'entry', events:''});
      expect(await p.evaluate('document.querySelector("[data-testid=count]").textContent')).toBe('1');
      if (mode === 'development') expect(await p.evaluate('document.body.exact.verdict'), 'refused focus listener verdict')
        .toBe(seeded ? 'Accepted' : 'CommitRefused');
    }, {seed:seeded ? patch('of commands)apply(target,key);','of commands)apply(target,key);verdict=result;') : undefined});
  });

  test(`${mode} Back restores a textarea draft into app state on a recreated document`, async () => {
    const source = editorSource('textarea', false);
    for (const seeded of [false,true]) await page(mode, source, async p => {
      await press(p, '#entry');
      await p.send('Input.insertText', {text:'B'});
      expect((await read(p)).draft).toContain('B');
      await p.evaluate("window.oldDocument=true");
      const history = await p.send('Page.getNavigationHistory');
      await p.send('Page.navigate', {url:await p.evaluate("new URL('/away',location.href).href")});
      await fixtureReady(p, 'away', "location.pathname==='/away'&&document.readyState==='complete'");
      await p.send('Page.navigateToHistoryEntry', {entryId:history.entries[history.currentIndex].id});
      await fixtureReady(p, 'recreated textarea document', "location.pathname==='/'&&shows.length");
      expect(await p.evaluate("[!!window.oldDocument,shows.at(-1),performance.getEntriesByType('navigation')[0].type]"))
        .toEqual([false,false,'back_forward']);
      const frame = await read(p);
      const native = await p.evaluate('historyDraft');
      expect(native).toContain('B');
      expect(frame.draft, 'app draft restored from the native textarea').toBe(seeded ? 'abcdef' : native);
      if (!seeded) {
        expect(frame.value).toBe(frame.draft);
        await press(p, '[data-testid=toolbar]');
        expect((await read(p)).value).toBe(frame.draft);
      }
    }, {
      seed:seeded ? patch("r.querySelectorAll('input,select,textarea')", "r.querySelectorAll('input,select')") : undefined,
      onRequest(path) {
      if (path === '/away') return new Response('<title>Away</title>', {headers:{'content-type':'text/html'}});
      },
    });
  });

  test(`${mode} a constant false arm ships no retaining pointer listener`, async () => {
    const plain = app + column + '      text "Visible"\n';
    const dead = plain + '      if false\n        button "Unreachable" retainFocus=true\n';
    const html = (await publish(mode, dead)).html;
    expect(html, 'unreachable retaining button must ship no listener').not.toContain('[data-exact-retain-focus]');
    if (mode === 'release') expect(html, 'unreachable retaining button must be byte-free')
      .toBe((await publish(mode, plain)).html);
  });
}
const recoverySource = `routes nav:
  tab home "/"
  tab other "/other"
  notfound

type Reading = { divisor: number }
source readRows() -> Reading[]:
  url "https://focus.example/rows"
source save() -> bool:
  url "https://focus.example/save"
  method "POST"
component App:
  resource readings = readRows() when top(nav).name == "home" as shape Reading[] else empty()
  mutation saved as shape bool refreshes readings
  action submitReading:
    send saved = save()
  derive result = 1 / (1 - readings.length)
  action choose:
    nav = select(nav, "other")
  action move:
    focus("entry")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Other" press=choose
      button "Save" press=submitReading
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=\`\${visit.id}\`:
            if visit.name == "home":
              button "Move" testId="move" press=move
              input id="entry" aria-label="Entry" testId="entry-field"
              text \`\${result}\` testId="result"
              match failure(readings):
                case some(f):
                  text f.code testId="failure"
                case none:
                  text "none" testId="failure"
`;

for (const mode of modes) {
  test(`${mode} a refused fetch delivery repairs its view without rescheduling`, async () => {
    const release = 'if(!retry){scan(true);schedule();';
    const product = await publish(mode, recoverySource);
    for (const seeded of [false,true]) {
      let requests = 0;
      await page(mode, product, async p => {
        await fixtureReady(p, 'refused delivery', `document.querySelector('[data-testid=failure]').textContent!=='none'`);
        expect(await p.evaluate("document.querySelector('[data-testid=failure]').textContent")).toBe('error');
        expect(await p.evaluate("document.querySelector('[data-testid=result]').textContent")).toBe('1');
        expect(requests).toBe(1);
        expect(await p.evaluate('recoveryScans'), 'recovery turn suppresses scheduling').toBe(seeded ? 2 : 1);
        await press(p, '[data-testid=move]');
        expect(await activeTestId(p)).toBe('entry-field');
      }, {onRequest(path, request) {
        if (path === '/rows') {
          requests++;
          return Response.json([{divisor:0}]);
        }
        let html = replaceOnce(product.html, release, release.replace('scan(true);', 'globalThis.recoveryScans++;scan(true);'));
        if (seeded) html = replaceOnce(html, 'result=commitBrowserTurn(...args);', 'result=commitBrowserTurn(args[0]);');
        html = html.replaceAll('https://focus.example', new URL(request.url).origin)
          .replace('<head>', '<head><script>globalThis.recoveryScans=0;</script>');
        return new Response(html, {headers:{'content-type':'text/html'}});
      }});
    }
  });
}

const workspace = 'panes-workspace';
const activeDialogOpener = `typeof document.querySelector('${byTestId(workspace + '-open')}')?.onclick==='function'`;
const dialogScene = async p => [
  await dialogRelations(p),
  await p.evaluate(`[...document.querySelectorAll('[data-testid$="-count"],[data-testid$="-draft"]')]
    .map(node => [node.dataset.testid, node.textContent])`),
];

async function pressDialogOpener(p) {
  await p.evaluate(`document.querySelector('${byTestId(workspace + '-open')}').focus()`);
  expect(await activeTestId(p)).toBe(workspace + '-open');
  await key(p, 'Enter', 'Enter', 13);
}

async function checkOwnDialog(p, prefix) {
  const dialog = (await frameOfDialogs(p)).find(([name]) => name === prefix + '-dialog');
  expect(dialog, 'both native close buttons name their own dialog').toEqual([
    prefix + '-dialog', expect.any(String), false, null, expect.any(String), expect.any(String),
  ]);
  expect(dialog.slice(4)).toEqual([dialog[1], dialog[1]]);
  await press(p, byTestId(prefix + '-open'));
  expect(await openDialogs(p), 'the press opens only its own dialog').toEqual([dialog[1]]);
}

const refusalCases = [
  ['another component copy', '"right-confirmation"', 'dialog', 'left', outsideDialog('right-confirmation')],
  ['another row', '"left-confirmation"', 'row', 'left', outsideDialog('left-confirmation')],
  ['another arm', '"left-confirmation"', 'arm', 'left', outsideDialog('left-confirmation')],
  ['two dialog declarations', '"left-confirmation"', 'duplicate', 'left', duplicateDialog('left-confirmation')],
  ['state argument', 'target', 'dialog', 'left',
    'browser Command showModal needs a constant target id. Pass a literal id or a component prop that expands to one.'],
  ['row argument', 'item', 'rowArgument', 'left',
    'browser Command showModal needs a constant target id. Pass a literal id or a component prop that expands to one.'],
  ['call argument', 'target.trim()', 'dialog', 'left',
    'browser Command showModal needs a constant target id. Pass a literal id or a component prop that expands to one.'],
  ['non-dialog target', '"left-confirmation"', 'column', 'left',
    'browser Command showModal target "left-confirmation" must name a dialog. Give that id to a dialog.'],
];

function dialogRefusalSource(argument, layout, left) {
  const dialog = 'dialog id=`${prefix}-confirmation` aria-label="Confirmation"';
  const button = layout === 'rowArgument' ? 'button "Open" press=confirm(item)' : 'button "Open" press=confirm';
  const view = {
    dialog: [button, dialog],
    row: [button, 'for item in rows key=item:', '  ' + dialog],
    arm: ['if visible:', '  ' + button, 'else:', '  ' + dialog],
    duplicate: [button, dialog, dialog],
    rowArgument: ['for item in rows key=item:', '  ' + button, '  ' + dialog],
    column: [button, dialog.replace('dialog', 'column')],
  }[layout];
  return `component App:
  view:
    column:
      Pane(prefix="${left}")
      Other()

component Pane:
  props:
    prefix: string
  state target = "left-confirmation"
  state rows = ["left-confirmation"]
  state visible = true
  action confirm${layout === 'rowArgument' ? '(item: string)' : ''}:
    showModal(${argument})
  view:
    column:
${view.map(line => '      ' + line).join('\n')}

component Other:
  view:
    dialog id="right-confirmation" aria-label="Right confirmation"
`;
}

registerDialogRegressions({modes, page, publish, publisher, press, pointerAt, replaceOnce});
registerScrollCommands({modes, page, publisher:() => publisher, temp:() => temp});

for (const mode of modes) {
  test(`${mode} a nested pane opens and closes only its own dialog`, async () => {
    const cold = await page(mode, dialogCopySource, dialogRelations, {cold:true});
    expect(cold).toEqual([
      ['panes-workspace-dialog', false, null, 2, true],
      ['panes-activity-dialog', false, null, 2, true],
    ]);
    const settled = await page(mode, dialogCopySource, async p => {
      await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
      expect(await dialogRelations(p), 'activation keeps the baked dialog relationships').toEqual(cold);
      expect(await p.evaluate("document.querySelector('[data-testid=authored-dialog-marker]').textContent")).toBe('/*scoped-dialog{*/');
      await checkOwnDialog(p, workspace);
      await key(p, 'Escape', 'Escape', 27);
      await fixtureReady(p, 'Escape closes the dialog', 'document.querySelectorAll("dialog[open]").length===0');
      await checkOwnDialog(p, workspace);
      await press(p, byTestId(workspace + '-cancel'));
      expect(await openDialogs(p), 'the cancel command closes its dialog').toEqual([]);
      await checkOwnDialog(p, workspace);
      await press(p, byTestId(workspace + '-clear'));
      expect(await openDialogs(p), 'the destructive command closes its dialog').toEqual([]);
      expect(await p.evaluate(`document.querySelector('${byTestId(workspace + '-draft')}').textContent`)).toBe('cleared');
      expect(await p.evaluate(`document.querySelector('${byTestId('panes-activity-draft')}').textContent`)).toBe('draft');
      return dialogScene(p);
    });
    const rebuilt = replaceOnce(replaceOnce(dialogCopySource, 'state cleared = false',
      'state cleared = prefix == "panes-workspace"'), 'state count = 0',
      'state count = prefix == "panes-workspace" ? 3 : 0');
    expect(await page(mode, rebuilt, dialogScene, {cold:true}), 'the settled dialog and draft agree with a rebuild')
      .toEqual(settled);
  });

  test(`${mode} the dialog assertion detects a lookup redirected to a sibling copy`, async () => {
    await page(mode, dialogCopySource, async p => {
      await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
      await p.evaluate(`(() => {
        const other = document.querySelector('[data-testid=panes-activity-dialog]');
        const lookup = Document.prototype.getElementById;
        Document.prototype.getElementById = function(id) {
          return id.startsWith('panes-workspace-confirmation') ? other : lookup.call(this, id);
        };
      })()`);
      await expect(checkOwnDialog(p, workspace)).rejects.toThrow('the press opens only its own dialog');
      expect(await openDialogs(p)).toHaveLength(1);
      expect(await p.evaluate("document.querySelector('[data-testid=panes-activity-dialog]').open")).toBe(true);
    });
  });

  test(`${mode} repeated visits open distinct dialogs`, async () => {
    await page(mode, dialogCopySource, async p => {
      await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
      const ids = [];
      for (let visit = 1; visit <= 2; visit++) {
        await press(p, byTestId('push-visit'));
        await fixtureReady(p, `pushed visit ${visit} is mounted`, `document.querySelectorAll('[data-testid=pushed-workspace-dialog]').length===${visit}`);
        const [id, point] = await p.evaluate(`(() => {
          const dialogs = document.querySelectorAll('[data-testid=pushed-workspace-dialog]');
          const buttons = [...document.querySelectorAll('[data-testid=pushed-workspace-open]')];
          const index = buttons.findLastIndex(b => b.checkVisibility() && !b.closest('[inert]'));
          if (index < 0) throw Error('No visible dialog opener');
          buttons[index].scrollIntoView();
          const {x, y, width, height} = buttons[index].getBoundingClientRect();
          return [dialogs[index]?.id, {x:x+width/2, y:y+height/2}];
        })()`);
        expect(id, 'the shown visit has a dialog').toEqual(expect.any(String));
        await pointer(p, point, 'mouse');
        expect(await openDialogs(p), 'the shown visit opens its keyed dialog').toEqual([id]);
        await key(p, 'Escape', 'Escape', 27);
        await fixtureReady(p, 'Escape closes the visit dialog', 'document.querySelectorAll("dialog[open]").length===0');
        ids.push(id);
      }
      expect(new Set(ids).size, 'two visits resolve to different DOM ids').toBe(2);
      expect((await frameOfDialogs(p)).filter(([name]) => name === 'pushed-workspace-dialog')
        .map(([, id, open]) => [id, open])).toEqual(ids.map(id => [id, false]));
      await p.evaluate("document.querySelector('[data-testid=pop-visit]').scrollIntoView({block:'nearest'})");
      await press(p, byTestId('pop-visit'));
      await fixtureReady(p, 'Back shows the retained visit', "document.querySelectorAll('[data-testid=pushed-workspace-open]').length===1");
      await checkOwnDialog(p, 'pushed-workspace');
      expect(await openDialogs(p)).toEqual([ids[0]]);
    });
  });

  for (const [kind, argument, layout, left, message] of refusalCases) {
    test(`${mode} a dialog command refuses ${kind} at the call`, async () => {
      const source = dialogRefusalSource(argument, layout, left);
      const {status, result, outputExists, file} = await publish(mode, source, publisher, {inspect:true});
      const start = source.indexOf('showModal(');
      expect(result.findings.map(({id, message, range}) => ({id, message, range})), 'the call names the fix at its own range').toEqual([
        {id:'web.static-required', message, range:{file, start, end:start + 'showModal'.length, line:14, column:5}},
      ]);
      expect(status).toBe(1);
      expect(outputExists).toBe(false);
    });
  }

  test(`${mode} open, popover and missing targets keep the prior turn`, async () => {
    const source = replaceOnce(dialogCopySource, '  action clear:\n', `  state divisor = 0
  action abort:
    count = count + 1
    showModal(\`${'${prefix}'}-confirmation\`)
    count = 1 / divisor
  action clear:
`);
    const withAbort = replaceOnce(source, '      button "Open"', `      button "Abort" press=abort testId=\`${'${prefix}'}-abort\`
      button "Open"`);
    await page(mode, withAbort, async p => {
      await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
      const opener = byTestId(workspace + '-open');
      const selector = byTestId(workspace + '-dialog');
      const count = () => p.evaluate(`document.querySelector('${byTestId(workspace + '-count')}').textContent`);
      const id = await p.evaluate(`document.querySelector('${selector}').id`);
      await press(p, byTestId(workspace + '-abort'));
      expect(await count(), 'an aborted body leaves its write and modal uncommitted').toBe('0');
      expect(await openDialogs(p)).toEqual([]);
      for (const state of ['open', 'popover', 'missing', 'wrong element']) {
        await p.evaluate(`(() => {
          const node = document.querySelector('${selector}');
          if ('${state}' === 'open') node.show();
          if ('${state}' === 'popover') { node.setAttribute('popover', 'manual'); node.showPopover(); }
          if (['missing', 'wrong element'].includes('${state}')) node.removeAttribute('id');
          if ('${state}' === 'wrong element') document.querySelector('${opener}').id = ${JSON.stringify(id)};
        })()`);
        const browserState = () => p.evaluate(`(() => {
          const node = document.querySelector('${selector}');
          return [node.id, node.open, node.matches(':popover-open')];
        })()`);
        const before = await browserState();
        await pressDialogOpener(p);
        expect(await count(), `${state} target leaves the state write uncommitted`).toBe('0');
        expect(await browserState()).toEqual(before);
        await p.evaluate(`(() => {
          const node = document.querySelector('${selector}');
          node.close();
          if (node.hasAttribute('popover')) { node.hidePopover(); node.removeAttribute('popover'); }
          document.querySelector('${opener}').removeAttribute('id');
          node.id = ${JSON.stringify(id)};
        })()`);
      }
      await checkOwnDialog(p, workspace);
      expect(await count(), 'a later accepted press commits once').toBe('1');
    });
  });

  test(`${mode} the refusal assertion detects skipping dialog validation`, async () => {
    await page(mode, dialogCopySource, async p => {
      await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
      await p.evaluate("document.querySelector('[data-testid=panes-workspace-dialog]').show()");
      await pressDialogOpener(p);
      const count = await p.evaluate("document.querySelector('[data-testid=panes-workspace-count]').textContent");
      const unchanged = () => expect(count, 'open target leaves the state write uncommitted').toBe('0');
      expect(unchanged).toThrow('open target leaves the state write uncommitted');
      expect(count).toBe('1');
    }, {seed:patch('prepareBrowserDialogs();',
      'for(const effect of browserCommands)effect[1]=r.getRootNode().getElementById(effect[1]);')});
  });

  test(`${mode} a dialog lookup does constant work across unrelated rows`, async () => {
    const cases = ['', 'blur()', 'focus("dialog-probe")'].flatMap(command =>
      [8,64].map(rows => [rows,command,false]));
    for (const [rows, command, seeded] of [...cases, [64,'',true]]) {
      const source = dialogCopySource.replace('[0, 1, 2, 3, 4, 5, 6, 7]', JSON.stringify(Array.from({length:rows}, (_, i) => i)));
      const selected = command
        ? replaceOnce(replaceOnce(source, '    count = count + 1\n', `    count = count + 1\n    ${command}\n`),
          '      button "Push visit"', '      input id="dialog-probe" aria-label="Focus probe"\n      button "Push visit"')
        : source;
      await page(mode, selected, async p => {
        await fixtureReady(p, 'the dialog opener is active', activeDialogOpener);
        expect(await p.evaluate('document.querySelectorAll("[data-testid=unrelated-row]").length')).toBe(rows);
        const target = (await frameOfDialogs(p)).find(([name]) => name === workspace + '-dialog')[1];
        const point = await pointerAt(p, byTestId(workspace + '-open'));
        await p.evaluate(`(() => {
          globalThis.dialogWork = {lookups:0, keys:0, scans:0, opens:0};
          const lookup = Document.prototype.getElementById;
          Document.prototype.getElementById = function(id) {
            dialogWork.lookups++;
            if (id.startsWith('panes-workspace-confirmation')) {
              dialogWork.keys += JSON.parse(decodeURIComponent(id.slice(id.indexOf(':') + 1))).length;
              if (${seeded}) document.querySelectorAll('dialog[data-testid]');
            }
            return lookup.call(this, id);
          };
          const methods = ['querySelector', 'querySelectorAll', 'getElementsByName',
            'getElementsByClassName', 'getElementsByTagName', 'getElementsByTagNameNS'];
          for (const proto of [Document.prototype, Element.prototype, DocumentFragment.prototype]) {
            for (const method of methods) {
              const query = proto[method];
              if (!query) continue;
              proto[method] = function(...args) {
                dialogWork.scans++;
                return query.apply(this, args);
              };
            }
          }
          const open = HTMLDialogElement.prototype.showModal;
          HTMLDialogElement.prototype.showModal = function() {
            dialogWork.opens++;
            return open.call(this);
          };
        })()`);
        const start = performance.now();
        await pointer(p, point, 'mouse');
        const ms = performance.now() - start;
        const counted = await p.evaluate('dialogWork');
        expect(await openDialogs(p), 'the measured press opens its own dialog').toEqual([target]);
        console.log(`${mode} ${rows} unrelated rows, command=${command || 'showModal'}, seeded=${seeded}, ${ms.toFixed(2)} ms, ${JSON.stringify(counted)}`);
        const bound = () => expect(counted, 'one id lookup, one native modal open, zero scans')
          .toEqual({lookups:1, keys:2, scans:0, opens:1});
        if (seeded) expect(bound).toThrow('one id lookup, one native modal open, zero scans');
        else bound();
      });
    }
  });
}

const {published, publish: publishPage} = publishedPages();
for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`${engine} Return activates each tab once and bare focus asks the window`, 'return-' + engine, `component App:
  state calls = 0
  action choose:
    calls = calls + 1
    focus()
  view:
    column -exact-return-presses="descendants":
      row role="tablist":
        button "Home" role="tab" rel="" press=choose
        button "Find" role="tab" rel="search action" press=choose
      text "Again" role="button" press=choose
      text calls.toString() id="calls"
`, '/', async page => {
    await page.evaluate(() => {
      const focus = window.focus.bind(window);
      window.asked = [];
      window.focus = () => {
        asked.push(document.querySelector('#calls').textContent);
        focus();
      };
    });
    for (const [role, name] of [['tab', 'Home'], ['tab', 'Find'], ['button', 'Again']]) {
      expect(await page.locator('button[rel],[returnpresses],[-exact-return-presses]').count()).toBe(0);
      await page.getByRole(role, {name, exact:true}).press('Enter');
    }
    expect(await page.evaluate(() => asked)).toEqual(['1', '2', '3']);
  }, [], {}, engine);

  published(`${engine} listbox and tree keys`, 'choices-' + engine, choices, '/', async page => {
    const move = async (key, label) => {
      await page.keyboard.press(key);
      if (key === 'Enter') await page.getByText('Underline', {exact: true}).waitFor();
      expect(await page.locator(':focus').textContent(), key).toBe(label);
    };
    await page.locator('[role=option]').first().waitFor();
    await page.locator('input').focus();
    await move('Tab', 'Bold');
    const walk = async steps => {
      for (const [key, target, press] of steps) {
        const before = await state();
        await move(key, target);
        expect((await state()) !== before, key).toBe(press);
      }
    };
    const state = () => page.evaluate(() => document.querySelector('[data-testid=selection]').textContent +
      document.querySelectorAll('[role=treeitem]').length);
    await walk(choiceKeys.listbox);
    expect(await page.locator('[data-testid=selection]').textContent()).toBe('Color');
    await move('b', 'Bold');
    await page.keyboard.press('Enter');
    await move('c', 'Code');
    await move('c', 'Color');
    // Enter that ends a composition does not press the item, so the label goes on.
    await page.locator(':focus').evaluate(n => n.dispatchEvent(new KeyboardEvent('keydown',
      {key: 'Enter', isComposing: true, bubbles: true, cancelable: true})));
    await move('o', 'Color');
    await move('d', 'Code');
    await move('Enter', 'Color');
    expect(await page.locator('[data-testid=selection]').textContent()).toBe('Code');
    await move('ArrowDown', 'Underline');
    await page.locator('[role=listbox]').evaluate(n => {
      n.setAttribute('aria-orientation', 'horizontal');
      n.dir = 'rtl';
    });
    await walk(choiceKeys.horizontalRTL);
    await move('Tab', 'Folder');
    await walk(choiceKeys.tree);
    await page.locator('[role=tree]').evaluate(n => n.dir = 'rtl');
    await walk(choiceKeys.treeRTL);
    await page.locator('[role=tree]').evaluate(n => {
      n.dir = 'ltr';
      n.querySelector('[role=treeitem]').removeAttribute('aria-expanded');
    });
    await walk(choiceKeys.treeAdjacent);
  }, [], {'app.ts': formats}, engine);
}

// The page and the keys of the Linux and Windows hosts.
const desktop = name => readFileSync(join(import.meta.dir, '../../host/linux/tests/desktop', name), 'utf8');
for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`${engine} group keys pass over the items that are off`, 'items-' + engine, desktop('items.contract'), '/', async page => {
    await page.getByRole('button', {name: 'Before'}).focus();
    for (const [keys, label, text] of JSON.parse(desktop('items.json'))) {
      const press = () => page.keyboard.press(keys.replace('shift', 'Shift'));
      await press();
      // A virtualized list whose options are all off keeps the focus itself, unless it is off too.
      for (const name of keys === 'Tab' ? ['Closed', 'Paths'] : ['Paths', 'Closed']) {
        if (await page.evaluate(name => document.activeElement.ariaLabel === name, name)) await press();
      }
      await page.waitForFunction(label => document.activeElement.textContent === label, label, {timeout: 5000})
        .catch(async () => { throw Error(`${keys}: not ${label} but ${await page.evaluate(() => document.activeElement.outerHTML.slice(0, 200))}`); });
      if (text) await page.getByText(text, {exact: true}).waitFor();
    }
  }, [], {}, engine);
}

const heldChoices = `component App:
  state heard = 0
  state opened = false
  state locked = "none"
  state fields = ["Fruit"]
  action hear(key: string):
    heard = heard + 1
  action lock(name: string):
    locked = name
  action toggle:
    opened = !opened
  view:
    column:
      input aria-label="Before"
      column keydown=hear:
        column role="listbox" aria-label="Formatting":
          for name in ["Bold", "Italic", "Code", "Color"] key=name:
            text name role="option" aria-disabled=(locked == name) press=lock(name)
        column role="tree" aria-label="Files":
          row role="treeitem" aria-label="Folder" aria-expanded=opened press=toggle:
            button "More" popovertarget="files-menu"
          text "Readme" role="treeitem" aria-disabled=(locked == "Readme") press=lock("Readme")
          text "Zebra" role="treeitem"
      column role="listbox" aria-label="Own keys" keydown=hear:
        button "Opener" role="option" tabindex=0 popovertarget="own-menu"
      column id="files-menu" popover="auto" role="menu":
        button "Rename"
      column id="own-menu" popover="auto" role="menu":
        button "Copy"
      for name in fields key=name:
        Combo(name=name, choose=lock)
      input aria-label="After"
component Combo(name: string, choose: action(string)):
  view:
    column:
      input aria-label=name aria-controls=\`options-\${name}\`
      column id=\`options-\${name}\` role="listbox" aria-label=\`Kinds of \${name}\`:
        text "Apple" role="option" press=choose("Apple")
`;
for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`${engine} listbox and tree keys beside other handlers`, 'held-' + engine, heldChoices, '/', async page => {
    const focused = label => page.waitForFunction(label =>
      (document.activeElement.ariaLabel || document.activeElement.textContent) === label, label);
    await page.getByLabel('Before').focus();
    // An enclosing action hears each key, and each key still moves once.
    for (const [key, label] of [['Tab', 'Bold'], ['ArrowDown', 'Italic'], ['c', 'Code'], ['o', 'Code'], ['l', 'Color'],
      ['Home', 'Bold'], ['Tab', 'Folder'], ['ArrowRight', 'Folder'], ['ArrowDown', 'Readme']]) {
      await page.keyboard.press(key);
      await focused(label);
    }
    expect(await page.locator('[aria-expanded=true]').count()).toBe(1);
    // An item that its own press disables hands the focus to the next one.
    await page.keyboard.press('Enter');
    await focused('Zebra');
    // Down still opens a menu from a button in a tree item, and from an option of a group with its own keys.
    for (const [name, item] of [['More', 'Rename'], ['Opener', 'Copy']]) {
      await page.locator('button', {hasText: name}).focus();
      await page.keyboard.press('ArrowDown');
      await focused(item);
      await page.keyboard.press('Escape');
    }
    // A field keeps the keys and the only Tab stop of a popup that it names with a computed id.
    await page.getByLabel('Fruit', {exact: true}).focus();
    await page.keyboard.press('Tab');
    await focused('After');
  }, [], {}, engine);
}

const changingChoices = `routes nav:
  home "/"
  second "/second"
component App:
  state open = false
  state fields = ["Fruit"]
  action follow(url: string):
    nav = go(nav, url)
  action flip:
    open = !open
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      input aria-label="Before"
      fieldset disabled=true:
        column role="listbox" aria-label="Fixed":
          text "Square" role="option"
          text "Round" role="option"
      column role="tree" aria-label="Files":
        text "Work" role="treeitem" aria-expanded=true
        text "In this folder" role="separator"
        column role="group":
          text "Notes" role="treeitem"
        row:
          text "Home" role="treeitem" aria-expanded=true
        column role="group":
          text "Bills" role="treeitem"
        text "Readme" role="treeitem"
      button "Flip" press=flip
      for name in fields key=name:
        Popup(name=name, open=open)
      link "Second" href="/second"
      if top(nav).name == "home":
        input aria-label="Color" aria-controls="colors"
        column id="colors" role="listbox":
          text "Red" role="option"
      if top(nav).name == "second":
        input aria-label="Style"
        column id="colors" role="listbox":
          text "Dark" role="option"
          text "Light" role="option"
component Popup(name: string, open: bool):
  view:
    column:
      input aria-label=name aria-controls=(open ? \`options-\${name}\` : "")
      column id=\`options-\${name}\` role="listbox" aria-label="Kinds":
        text "Apple" role="option"
        text "Pear" role="option"
`;
const mountedReferences = readFileSync(new URL('../../apps/hello/app.json', import.meta.url), 'utf8')
  .replace('{', '{"web_mounted_references": true,');
const pageList = `component App:
  view:
    column role="listbox":
      text "Bird" role="option"
      text "Cat" role="option"
      text "Xylophone" role="option"
`;
for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`${engine} listbox and tree keys where the page changes`, 'changing-' + engine, changingChoices, '/', async page => {
    const focused = label => page.waitForFunction(label =>
      (document.activeElement.ariaLabel || document.activeElement.textContent) === label, label);
    await page.getByLabel('Before').focus();
    // A disabled fieldset disables no text. A divider or a wrapper can stand between a branch and its group.
    for (const [key, label] of [['Tab', 'Square'], ['ArrowDown', 'Round'], ['Tab', 'Work'], ['ArrowRight', 'Notes'],
      ['ArrowLeft', 'Work'], ['h', 'Home'], ['ArrowRight', 'Bills'], ['ArrowLeft', 'Home']]) {
      await page.keyboard.press(key);
      await focused(label);
    }
    // A field takes the list as its popup, and gives it back.
    for (const stops of [1, 0, 1]) {
      await page.waitForFunction(stops =>
        document.querySelectorAll('[aria-label=Kinds] [tabindex="0"]').length === stops, stops);
      await page.getByRole('button', {name: 'Flip'}).click();
    }
    // The field that names a list of the same id is on the other route.
    expect(await page.locator('#colors [tabindex]').count()).toBe(0);
    await page.getByRole('link').click();
    await page.getByLabel('Style').focus();
    for (const [key, label] of [['Tab', 'Dark'], ['ArrowDown', 'Light']]) {
      await page.keyboard.press(key);
      await focused(label);
    }
  }, [], {'app.json': mountedReferences}, engine);

  published(`${engine} a listbox in a fragment on another page types once`, 'host-' + engine, pageList, null, async (page, mode, html) => {
    const {site} = publishPage('part-' + engine, pageList, '--fragment', 'part', ...(mode === 'development' ? ['--dev'] : []));
    const part = `<div id="part">${readFileSync(join(site, 'index.html'), 'utf8')}</div>`;
    await page.route('https://app.test/', route => route.fulfill({contentType: 'text/html', body: html + part}));
    await page.goto('https://app.test/');
    await page.locator('#part [role=option]').first().focus();
    await page.keyboard.press('c');
    // No label starts with "cx". The page around the fragment must not search for "x".
    await page.keyboard.press('x');
    expect(await page.locator(':focus').textContent()).toBe('Cat');
  }, [], {}, engine);
}

registerWindowedListbox(published);
