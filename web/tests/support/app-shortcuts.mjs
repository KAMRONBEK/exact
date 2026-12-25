import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

export async function appShortcuts(build, visit, engine, dev) {
  const contract = readFileSync(new URL('../fixtures/shortcuts/app.contract', import.meta.url), 'utf8');
  const manifest = {
    name: 'Shortcuts', app: {id:'dev.exact.shortcuts',name:'Shortcuts'},
    web_shortcuts: {in_editors:['Control+k','Meta+k'], repeat:['ArrowRight','.',','], when_hidden:['next-frame','back-frame']},
  };
  const {result,out} = build('shortcuts-'+engine+'-'+dev, contract, dev, {'app.json': JSON.stringify(manifest)});
  expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
  await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
    await page.goto(url.href);
    const button = page.getByTestId('toolbar'), field = page.getByRole('textbox');
    const values = () => page.evaluate(() => ['played','edited','stepped'].map(id =>
      Number(document.querySelector('[data-testid="'+id+'"]').textContent)));
    const press = async (keys, counts) => {
      for (const key of keys) await page.keyboard.press(key);
      expect(await values()).toEqual(counts);
    };
    await press(['Space'], [1,0,0]);
    await button.click();
    await press(['Space'], [2,1,0]);
    await press(['Tab','Shift+Tab','Space'], [2,2,0]);
    await field.focus();
    await page.keyboard.type('a b');
    expect(await field.inputValue()).toBe('a b');
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+z' : 'Control+z');
    expect(await field.inputValue()).toBe('');
    expect(await values()).toEqual([2,2,0]);
    await press(['Control+k'], [2,3,0]);
    await field.evaluate(n => n.blur());
    const hold = async key => {
      await page.keyboard.down(key);
      await page.keyboard.down(key);
      await page.keyboard.up(key);
    };
    await hold('ArrowRight');
    expect(await values()).toEqual([2,3,2]);
    await hold('Space');
    expect(await values()).toEqual([3,3,2]);
    const ignored = await page.evaluate(() => {
      const space = {key:' ', code:'Space', bubbles:true, cancelable:true};
      const fire = init => document.body.dispatchEvent(new KeyboardEvent('keydown', {...space, ...init}));
      const composing = fire({isComposing:true});
      const candidate = fire({keyCode:229});
      // Autofill sends a keydown that is a plain event.
      const errors = [];
      addEventListener('error', e => errors.push(e.message));
      document.querySelector('input').dispatchEvent(new Event('keydown', {bubbles:true}));
      document.body.addEventListener('keydown', e => e.preventDefault(), {once:true});
      return [composing, candidate, fire({}), errors];
    });
    expect(ignored).toEqual([true,true,false,[]]);
    expect(await values()).toEqual([3,3,2]);
    for (const chord of ['.', ',']) await hold(chord);
    await press(['p'], [3,3,6]);
    await field.focus();
    await press(['.'], [3,3,6]);
    await field.evaluate(n => n.blur());
    await page.getByRole('button',{name:'Toggle toolbar'}).click();
    await press([','], [3,3,7]);
    await press(['.'], [3,4,7]);
    await page.getByRole('button',{name:'Toggle toolbar'}).click();
    const more = page.getByRole('button',{name:'More'});
    const choice = page.getByRole('button',{name:'Choice'});
    await more.press('Enter');
    await choice.waitFor();
    await choice.focus();
    await press(['Escape'], [3,4,7]);
    await choice.waitFor({state:'hidden'});
    expect(await more.evaluate(node => node === document.activeElement)).toBe(true);
    await press(['Escape'], [3,5,7]);
    const hint = page.locator('#hint');
    await hint.evaluate(node => node.showPopover());
    await press(['Shift+Escape'], [3,6,7]);
    expect(await hint.isVisible()).toBe(true);
    await press(['Escape'], [3,6,7]);
    await hint.waitFor({state:'hidden'});
    // Browsers treat unrecognized popover values as manual.
    for (const [id, edits] of [['manual',7], ['fallback',8]]) {
      const panel = page.locator('#'+id);
      await panel.evaluate(node => node.showPopover());
      await press(['Escape'], [3,edits,7]);
      expect(await panel.isVisible()).toBe(true);
      await panel.evaluate(node => node.hidePopover());
    }
    await page.getByRole('button',{name:'Dialog'}).click();
    await press(['Space','.'], [3,9,7]);
    await press(['ArrowRight'], [3,9,7]);
    expect(await page.getByRole('dialog').isVisible()).toBe(false);
    await press(['ArrowRight'], [3,9,8]);
  });
}

export async function platformShortcuts(build, visit) {
  const source = `component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button "Run" aria-keyshortcuts="Mod+K" press=add
      input aria-label="Editor"
      link "Help" href="https://example.com" aria-keyshortcuts=(n == 0 ? "Shift+Mod+H /" : "Mod+J /")
      text n.toString() testId="count"
`;
  const manifest = {
    name:'Keys', app:{id:'dev.exact.keys',name:'Keys'},
    web_shortcuts:{in_editors:['Mod+K'],repeat:['Mod+K']},
  };
  const publish = key => {
    const {result,out} = build('keys-'+key, source.replaceAll('Mod+',key+'+'), false,
      {'app.json':JSON.stringify(manifest).replaceAll('Mod+',key+'+')});
    expect(result.exitCode, result.stdout.toString()+result.stderr.toString()).toBe(0);
    return readFileSync(join(out,'index.html'),'utf8');
  };
  expect(publish('Meta')).not.toContain('navigator.platform');
  const html = publish('Mod');
  expect(html).not.toMatch(/\bMod\b|<(button|a) [^>]*aria-keyshortcuts/);
  for (const [platform, expected, hint] of [
    ['MacIntel','Meta'], ['iPad','Meta'], ['Win32','Control'], ['Win32','Meta','macOS'],
  ]) {
    await visit(html, async (page,url) => {
      await page.addInitScript(({platform,hint}) => {
        Object.defineProperty(navigator,'platform',{value:platform});
        Object.defineProperty(navigator,'userAgentData',{value:hint && {platform:hint}});
      }, {platform,hint});
      await page.goto(url.href);
      const chord = role => page.getByRole(role).getAttribute('aria-keyshortcuts');
      const count = () => page.getByTestId('count').textContent();
      expect(await chord('button')).toBe(expected+'+K');
      expect(await chord('link')).toBe('Shift+'+expected+'+H /');
      await page.keyboard.press(expected === 'Meta' ? 'Control+k' : 'Meta+k');
      expect(await count()).toBe('0');
      await page.keyboard.press(expected+'+k');
      expect(await count()).toBe('1');
      expect(await chord('link')).toBe(expected+'+J /');
      const link = page.getByRole('link');
      await link.evaluate(node => node.addEventListener('click', event => {
        event.preventDefault();
        node.dataset.clicked = 'yes';
      }));
      await page.keyboard.press(expected+'+j');
      expect(await link.getAttribute('data-clicked')).toBe('yes');
      await page.getByRole('textbox').focus();
      await page.keyboard.down(expected);
      await page.keyboard.down('k');
      await page.keyboard.down('k');
      await page.keyboard.up('k');
      await page.keyboard.up(expected);
      expect(await count()).toBe('3');
    });
  }
}

export async function explicitLink(build, visit) {
  const {result,out} = build('literal-link', 'component App:\n  view:\n    link "Help" href="https://example.com" aria-keyshortcuts="Meta+K /"\n',
    false, {'app.json':'{"name":"Keys","app":{"id":"dev.exact.keys","name":"Keys"},"web_shortcuts":{}}'});
  expect(result.exitCode, result.stdout.toString()).toBe(0);
  await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
    await page.goto(url.href);
    await page.getByRole('link').evaluate(node => node.onclick = e => { e.preventDefault(); node.textContent += '!'; });
    for (const key of ['Meta+k','/']) await page.keyboard.press(key);
    expect(await page.getByRole('link').textContent()).toBe('Help!!');
  });
}

export async function computedKeys(build, visit) {
  const fixed = build('fixed-keys', `component App:
  state keys = "Control+S"
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        button "Save" aria-keyshortcuts=keys
`, false);
  const published = readFileSync(join(fixed.out,'index.html'),'utf8');
  expect(published).toContain('aria-keyshortcuts="Control+S"');
  expect(published).not.toMatch(/\$shortcuts|navigator\.(platform|userAgentData)/);
  const {out} = build('changing-keys', `component App:
  state keys = "Control+S"
  action change(value: string):
    keys = value
  view:
    column:
      input value=keys input=change aria-label="Keys"
      button "Save" aria-keyshortcuts=keys
`, true);
  const html = readFileSync(join(out,'index.html'),'utf8');
  await visit(html, async (page,url) => {
    await page.addInitScript(() => {
      window.probes = 0;
      Object.defineProperty(navigator,'userAgentData',{get(){ window.probes++; return {platform:'macOS'}; }});
    });
    await page.goto(url.href);
    const input = page.getByRole('textbox'), button = page.getByRole('button');
    await input.fill('Control+S /');
    expect(await button.getAttribute('aria-keyshortcuts')).toBe('Control+S /');
    expect(await page.evaluate(() => window.probes)).toBe(0);
    await input.fill('FooMod+K  Shift+Ctrl+Mod+K Mod+Meta+K Mod+ Shift+Mod  + Mod++ Mod+Plus Shift+Mod+Control Shift+Mod+Mod+K /');
    expect(await button.getAttribute('aria-keyshortcuts')).toBe('+ Meta++ Meta+Plus Shift+Meta+Control Shift+Meta+Meta+K /');
    expect(await page.evaluate(() => window.probes)).toBe(1);
    expect(html).toMatch(/'aria-keyshortcuts':[^\n]*\$work\.bindings\+\+/);
  });
}

export async function invalidCommandKey(build, visit) {
  const {out} = build('invalid-keys', `component App:
  state keys = "Mod Shift+Mod /"
  state active = true
  action toggle:
    active = !active
  view:
    button "Run" aria-keyshortcuts=(active ? keys : "Control+K") press=toggle
`, false);
  const html = readFileSync(join(out,'index.html'),'utf8');
  expect(html).not.toMatch(/aria-keyshortcuts="[^"]*\bMod\b/);
  expect(html).not.toContain('navigator.platform');
  await visit(html, async (page,url) => {
    await page.goto(url.href);
    const button = page.getByRole('button');
    expect(await button.getAttribute('aria-keyshortcuts')).toBe('/');
    for (const expected of ['Control+K','/']) {
      await button.click();
      expect(await button.getAttribute('aria-keyshortcuts')).toBe(expected);
    }
  });
}

export async function embeddedKeys(build, visit) {
  const source = 'component App:\n  view:\n    button "Run" aria-keyshortcuts="Mod+K"\n';
  const {out} = build('embedded-keys', source, false, {}, ['--embed']);
  const fragment = build('fragment-keys', source, false, {}, ['--fragment','panel']);
  const html = readFileSync(join(fragment.out,'index.html'),'utf8');
  await visit(`<div id="panel"><template shadowrootmode="open">${html}</template></div><div id="host"></div>`, async (page,url) => {
    await page.addInitScript(() => Object.defineProperty(navigator,'userAgentData',{value:{platform:'macOS'}}));
    await page.goto(url.href);
    await page.evaluate(async () => (await import('/index.js')).mount(document.querySelector('#host')));
    expect(await page.getByRole('button').evaluateAll(nodes => nodes.map(b => b.getAttribute('aria-keyshortcuts'))))
      .toEqual(['Meta+K','Meta+K']);
    expect(await page.locator('[data-exact-keys]').count()).toBe(0);
  }, path => path === '/index.js' ? new Response(Bun.file(join(out,'index.js'))) : null);
}

export async function shortcutLabels(build, visit) {
  const cases = JSON.parse(readFileSync(new URL('../fixtures/shortcuts/labels.json', import.meta.url)));
  for (const live of [false,true]) {
    const source = `component App:
  ${live ? 'state' : 'derive'} label = formatShortcut("Mod+Shift+O")
  view:
    column:
      text label testId="label"
${live ? `      for chord in ${JSON.stringify(cases.map(row => row[0]))} key=chord:
        text formatShortcut(chord) testId=chord` : ''}
`;
    const {result,out} = build('shortcut-labels-'+live, source, false);
    expect(result.exitCode, result.stdout.toString()+result.stderr.toString()).toBe(0);
    const html = readFileSync(join(out,'index.html'),'utf8');
    expect(html).toMatch(/data-testid="label"[^>]*><\//);
    if (!live) expect(html).not.toContain('Print Screen');
    for (const [platform,index] of [['MacIntel',1],['iPad',1],['Win32',2],['Linux x86_64',3],['Android',4]]) {
      await visit(html, async (page,url) => {
        await page.addInitScript(platform => {
          Object.defineProperty(navigator,'platform',{value:platform});
          Object.defineProperty(navigator,'userAgentData',{value:undefined});
        }, platform);
        await page.goto(url.href);
        const label = row => row[index] ?? row[3] ?? '';
        expect(await page.getByTestId('label').textContent()).toBe(label(cases[0]));
        if (live) {
          expect(await page.locator('[data-testid]').allTextContents()).toEqual([label(cases[0]), ...cases.map(label)]);
        }
      });
    }
  }
}
