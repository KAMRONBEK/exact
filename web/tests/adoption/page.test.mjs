import {afterAll, beforeAll, expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {observedBrowser} from './observed-browser.mjs';
import {activationScript, publications, site} from './sites.mjs';

const pages = {
  branch: `type Page = { onLine: bool }
type VP = { width: number }
component App:
  state count = 0
  resource page = exactPage() as shape Page
  resource vp = exactViewport() as shape VP
  action increment:
    count = count + 1
  view:
    column:
      text \`\${count}\`
      if current(vp) && !page.onLine:
        text "Offline"
      else:
        button "Add" press=increment
      for i in [1, 2] key=i:
        input aria-label=\`Note \${i}\`
`,
  reverse: `type Page = { onLine: bool }
type VP = { width: number }
component App:
  state count = 0
  resource page = exactPage() as shape Page
  resource vp = exactViewport() as shape VP
  action increment:
    count = count + 1
  view:
    column:
      text \`\${count}\`
      for i in (page.onLine ? [2,1] : [1,2]) key=i:
        input aria-label=\`Note \${i}\`
      input aria-label="Tail"
`,
  badge: `type Page = { navigationType: string }
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      for i in [1,2] key=i:
        Badge(ready=page.navigationType != "")
        input aria-label=\`Note \${i}\`

component Badge:
  props:
    ready: bool
  state initial = ready
  view:
    text (initial ? "Yes" : "No")
`,
  early: `type Page = { navigationType: string }
component App:
  resource page = exactPage() as shape Page
  state draft = ""
  state count = 0
  state log = ""
  action edit(v: string):
    draft = v
  action add:
    count = count + 1
    log = log + draft
  view:
    column:
      if page.navigationType == "":
        input value=draft input=edit aria-label="Draft"
        button "Add" press=add
      else:
        text "Ready"
      Badge(ready=page.navigationType != "")
      text \`\${draft}/\${count}/\${log}\`

component Badge:
  props:
    ready: bool
  state initial = ready
  view:
    text (initial ? "Yes" : "No")
`,
  choice: `type Page = { navigationType: string }
component App:
  resource page = exactPage() as shape Page
  state picked = ""
  action pick(v: string):
    picked = picked + v
  view:
    column:
      if page.navigationType == "":
        for name in ["blue"] key=name:
          Choice(name=name, pick=pick)
      text picked

component Choice:
  props:
    name: string
    pick: action(string)
  state initial = name
  view:
    button initial press=pick(initial)
`,
  retry: `type Page = { navigationType: string }
component App:
  resource page = exactPage() as shape Page
  state allowed = false
  derive value = 10 / ((page.navigationType != "" && !allowed) ? 0 : 1)
  action accept:
    allowed = true
  view:
    column:
      button "Accept" press=accept
      text \`\${value}\`
      Badge(ready=page.navigationType != "")

component Badge:
  props:
    ready: bool
  state initial = ready
  view:
    text (initial ? "Yes" : "No")
`,
  window: `type Page = { onLine: bool }
component App:
  resource page = exactPage() as shape Page
  view:
    list listStyle="none" virtualized=true height=200 estimated-item-height=100:
      for i in [1,2] key=i:
        column height=100:
          if page.onLine:
            text "Online"
          input aria-label=\`Note \${i}\`
`,
  persist: `component App:
  state ready = false persist
  state draft = "unrelated draft"
  view:
    column:
      for i in (ready ? [2,1] : [1,2]) key=i:
        input aria-label=\`Note \${i}\`
      input aria-label="Tail" value=draft
`,
};
pages.keptChoice = pages.choice.replace(`      if page.navigationType == "":
        for name in ["blue"] key=name:
          Choice`, `      for name in (page.navigationType == "" ? ["blue"] : ["green"]) key=1:
        Choice`);
pages.viewportChoice = pages.keptChoice.replace('navigationType: string', 'width: number')
  .replace('exactPage()', 'exactViewport()').replace('page.navigationType == ""', 'page.width < 1000');
pages.clockChoice = pages.keptChoice.replace('navigationType: string', 'epochAtZero: number')
  .replace('exactPage()', 'exactTime()').replace('page.navigationType == ""', 'page.epochAtZero == 0');
pages.savedChoice = pages.keptChoice.replace('resource page = exactPage() as shape Page', 'state ready = false persist')
  .replace('page.navigationType == ""', '!ready');
const savedProp = pages.savedChoice.replace('for name in (!ready ? ["blue"] : ["green"]) key=1:', 'for i in [1] key=i:')
  .replace('name=name', 'name=ready ? "green" : "blue"');
pages.coldProp = savedProp.replace('  state picked', '  resource page = exactPage() as shape Page\n  state picked')
  .replace('      text picked', '      text picked\n      text page.navigationType');
pages.savedProp = savedProp.replace('      text picked', '      text picked\n      if picked == "":\n        text "Waiting"\n      input aria-label="Tail"');
// A large routed view with a pending read defers activation until after parsing.
const startup = `routes nav:
  tab start "/" render=build
  tab other "/other"
  notfound
source read(id: number) -> number[]:
  url "https://rows.example/list/{id}"
`;
const padding = '      text ""\n'.repeat(600);
pages.startup = startup + savedProp.replace('  state ready', '  resource rows = read(0) as shape number[] else empty()\n  state ready')
  .replace('    column:', '    main navigationKey=`${top(nav).id}`:')
  .replace('      text picked', '      text picked\n      text rows.length.toString()\n' + padding);
const indexed = startup + `component App:
  state picked = 0
  resource rows = read(0) as shape number[] else empty()
  action pick(i: number):
    picked = i
  view:
    main navigationKey=\`\${top(nav).id}\`:
      text picked.toString() testId="picked"
      text rows.length.toString()
      column:
        for i in [1,2] key=i:
          row:
            text (i == picked ? "Selected" : "Available")
            button \`Pick \${i}\` press=pick(i)
` + padding;
const media = indexed + '      video src="https://rows.example/video" muted=true play=pick(2)\n';
const startupLists = {indexed, media, single: media.replace('[1,2]', '[1]')};
pages.windowRetry = pages.retry.replace('  state allowed', '  state ready = false persist\n  state allowed')
  .replace('      Badge(ready=page.navigationType != "")', `      Badge(ready=ready)
      list listStyle="none" virtualized=true height=200 estimated-item-height=100:
        for i in range(40) key=i:
          column height=100:
            if ready:
              text "Ready"
            input aria-label=\`Note \${i + 1}\``);
pages.windowRows = pages.windowRetry.split('\ncomponent Badge:')[0].replace('      Badge(ready=ready)\n', '')
  .replace('range(40)', '(ready ? [1,0,2,3] : [0,1,2,3])');
pages.windowPlatform = pages.windowRows.replace('  state ready = false persist', '  derive ready = page.navigationType != ""');
pages.counted = pages.badge.replace('  view:', `  state count = 0
  action add:
    count = count + 1
  view:`).replace('      for i', '      button "Add" press=add\n      text count.toString()\n      for i');
pages.rangeRetry = pages.retry.replace('10 / ((page.navigationType != "" && !allowed) ? 0 : 1)',
  'range((page.navigationType != "" && !allowed) ? 0.5 : 1).length');
pages.pending = pages.branch.replace('current(vp)', 'pending(page)');
pages.platform = pages.branch.replace('onLine: bool', 'platform: string, onLine: bool')
  .replace('current(vp)', 'page.platform == "web" && current(vp)');
pages.restored = pages.branch.replace('  state count', '  state ready = false persist\n  state mirror = ready\n  state count')
  .replace('current(vp) && !page.onLine', 'ready != mirror');
pages.nested = pages.reverse.replace('        input', '        for j in [1] key=j:\n          input');
pages.triple = pages.nested.replace('[2,1] : [1,2]', '[3,2,1] : [1,2,3]');
pages.retryRows = pages.reverse.replace('  action increment:', `  derive value = 10 / ((page.onLine && count == 0) ? 0 : 1)
  action increment:`).replace('text `${count}`', 'button "Accept" press=increment\n      text `${value}`');

const viewport = pages.badge.replace('component App:', 'type VP = { width: number }\ncomponent App:')
  .replace('  view:', '  resource vp = exactViewport() as shape VP\n  view:')
  .replace('        Badge(ready=page.navigationType != "")\n', '')
  .replace('      for i', '      Badge(ready=page.navigationType != "")\n      for i');
pages.viewport = viewport.replace('[1,2]', '(vp.width > 1000 ? [2,1] : [1,2])')
  .replace('\n\ncomponent Badge:', '\n      input aria-label="Tail"\n\ncomponent Badge:');
pages.resizeRetry = viewport.replace('  view:', `  derive value = 10 / ((page.navigationType != "" && vp.width > 1000) ? 0 : 1)
  view:`).replace('      Badge(', '      text `${value}`\n      Badge(');
pages.unrelated = pages.badge.replace('  view:', '  state good = true\n  view:')
  .replace('      for i', '      text (page.navigationType != "" ? "Loaded" : "Loading")\n      for i')
  .replace('ready=page.navigationType != ""', 'ready=good');

pages.routed = `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
type Page = { navigationType: string }
component App:
  resource page = exactPage() as shape Page
  state chosen = ""
  action pick(value: string):
    chosen = chosen + value
  view:
    main navigationKey=\`\${top(nav).id}\`:
      text chosen
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\`:
          if visit.name == "home":
            Choice(name=page.navigationType == "" ? "blue" : "green", pick=pick)

component Choice:${pages.choice.split("component Choice:")[1]}`;

for (const [kind, page] of Object.entries({localWrite: pages.keptChoice, visitWrite: pages.routed})) {
  pages[kind] = page.replace('  view:\n    button initial press=pick(initial)', `  derive value = 10 / (initial == "blue!" ? 0 : 1)
  action change:
    initial = initial + "!"
  view:
    column:
      button "Send" press=pick(initial)
      button "Change" press=change
      text initial
      text \`\${value}\``);
}
pages.retryLocals = pages.resizeRetry.replace('      Badge(ready=page.navigationType != "")\n', '')
  .replace('      for i', '      text (page.navigationType == "" ? "Waiting" : "Applied")\n      for i')
  .replace('        input', '        Badge(ready=page.navigationType != "")\n        input');
pages.blurRetry = pages.routed.split('type Page')[0] + pages.resizeRetry
  .replace('  derive value', '  state draft = ""\n  action clear:\n    draft = ""\n  derive value')
  .replace('    column:', '    main navigationKey=`${top(nav).id}`:')
  .replace('input aria-label', 'input blur=clear aria-label');
const blurred = page => pages.routed.split('type Page')[0] + page
  .replace('  action accept', '  state draft = ""\n  action clear:\n    draft = ""\n  action accept');
const addDraft = page => blurred(page)
  .replace('    column:', '    main navigationKey=`${top(nav).id}`:\n      input blur=clear aria-label="Draft"');
pages.blurAccept = addDraft(pages.retry);
pages.currentAccept = pages.retry.split('\ncomponent Badge:')[0]
  .replace('component App:', 'type VP = { width: number }\ncomponent App:')
  .replace('  view:', '  resource vp = exactViewport() as shape VP\n  view:')
  .replace('      button', '      if current(vp):\n        button')
  .replace('Badge(ready=page.navigationType != "")', 'text (page.navigationType != "" ? "Yes" : "No")');
pages.blurCurrent = addDraft(pages.currentAccept);
pages.blurWindow = blurred(pages.windowRows)
  .replace('    column:', '    main navigationKey=`${top(nav).id}`:')
  .replace('input aria-label', 'input blur=clear aria-label');

const opening = `routes nav:
  home "/" ?q: string = ""
source read() -> number[]:
  url "https://rows.example/list/1"
component App:
  resource items = read() as shape number[] else empty()
  state draft = ""
  view:
    main:
      input bind=draft aria-label="Draft" testId="entry"
      column width=(10 / (searchParam(top(nav), "q") == "bad" ? 0 : 1))
      if !pending(items):
        text "Ready"
`;

let browser, published;
beforeAll(async () => {
  published = publications({...pages, ...startupLists, opening});
  browser = await observedBrowser();
}, 120_000);
afterAll(async () => {
  await browser?.close();
  published?.close();
});

for (const cold of [true, false]) test(cold ? 'a cold session adopts without opening reads' :
  'a refused opening leaves no adoption for the next visit', async () => {
  const server = site(published.dirs.get('opening/development'), null, html =>
    html.replace('function adopt(parent,rows){', '$&if(parent===r)window.adoptions++;'));
  const page = await browser.newPage();
  try {
    await page.addInitScript(cold => {
      window.exactSessionCold = cold;
      window.adoptions = 0;
    }, cold);
    await page.goto(server.url + (cold ? '' : '?q=bad'));
    if (cold) {
      expect(server.counts().resources).toBe(0);
      expect(await page.locator('main').getAttribute('data-site')).toBe('0');
      expect(await page.evaluate(() => window.adoptions)).toBe(1);
    } else {
      expect(await page.evaluate(() => document.body.sessionHost.frame().verdict)).toBe('CommitRefused');
      expect(await page.evaluate(() => document.body.sessionHost.open('/'))).toEqual({Ok:'/'});
      expect(await page.evaluate(() => window.adoptions)).toBe(0);
    }
  } finally {
    server.close();
    await page.close();
  }
});

for (const kind of Object.keys(startupLists)) test(`deferred startup keeps rows and replays a press (${kind})`, async () => {
  const dir = published.dirs.get(kind + '/release');
  const html = readFileSync(join(dir, 'index.html'), 'utf8');
  expect(html).toContain('function startupBoundary(');
  expect(html).toContain('function viewportEach(');
  const server = site(dir, 'script');
  const page = await browser.newPage();
  try {
    const loaded = page.goto(server.url);
    const button = page.getByRole('button', {name:'Pick 1'});
    await button.evaluate(() => { window.buttons = [...document.querySelectorAll('button')]; });
    await button.click();
    const outcome = Promise.race([page.waitForEvent('pageerror'), page.getByText('2', {exact:true}).waitFor()]);
    server.release();
    await loaded;
    await outcome;
    expect(await page.evaluate(() => buttons.every(n => n.isConnected))).toBe(true);
    expect(await page.getByTestId('picked').innerText()).toBe('1');
  } finally {
    server.close();
    await page.close();
  }
});

for (const mode of ['release', 'development']) {
  for (const kind of Object.keys(pages).filter(k => k !== 'coldProp' || mode === 'development')) test(`${kind} at first activation in ${mode}`, async () => {
    const dir = published.dirs.get(kind + '/' + mode);
    const html = readFileSync(join(dir, 'index.html'), 'utf8');
    if (kind === 'counted') expect(html.match(/init\?init\(\):/g)).toHaveLength(1);
    if (kind === 'savedProp') expect(html).not.toContain('wanted=new Set(rows.map');
    const server = site(dir, 'script', html => kind === 'counted' ?
      html.replace('init?init():', 'init?(window.starts=(window.starts||0)+1,init()):') : html);
    const page = await browser.newPage();
    try {
      const retry = ['resizeRetry', 'retryLocals', 'blurRetry'].includes(kind);
      const writeCase = ['localWrite', 'visitWrite'].includes(kind);
      const saved = ['savedChoice', 'savedProp', 'startup'].includes(kind);
      const retryList = ['windowRetry', 'windowRows', 'windowPlatform', 'blurWindow'].includes(kind);
      const presses = ['keptChoice', 'routed'].includes(kind) ? 2 :
        saved || ['choice', 'viewportChoice', 'clockChoice'].includes(kind) ? 1 : 0;
      const refused = ['retry', 'rangeRetry', 'blurAccept', 'currentAccept', 'blurCurrent'].includes(kind);
      if (kind === 'viewport' || retry || kind === 'viewportChoice') await page.setViewportSize({width:1280, height:800});
      const loaded = page.goto(server.url);
      await page.waitForSelector('input, button');
      if (['persist', 'restored', 'windowRetry', 'windowRows', 'blurWindow', 'coldProp'].includes(kind) || saved) {
        const {src} = activationScript(html);
        const script = src ? readFileSync(join(dir, src), 'utf8') : html;
        if (kind === 'startup') expect(script).toContain('function startupBoundary(');
        const [prefix] = script.match(/exact:persist:v1:[^:]+:/);
        await page.evaluate(key => localStorage.setItem(key, 'true'), prefix + 'ready');
      }
      if (kind === 'coldProp') {
        await page.evaluate(() => { globalThis.exactSessionCold = true; });
      } else if (writeCase) {
        for (const name of ['Send', 'Change', 'Send']) await page.getByRole('button', {name}).click();
      } else if (kind === 'early') {
        for (const edit of ['A', 'B']) {
          await page.getByLabel('Draft').fill(edit);
          await page.getByRole('button').click();
        }
      } else if (presses) {
        expect(await page.getByRole('button').innerText()).toBe('blue');
        for (let i = 0; i < presses; i++) await page.getByRole('button').click();
      } else if (kind === 'rangeRetry') {
        // A refused boot consumes this press. Only the next one can accept.
        await page.getByRole('button').click();
      } else if (!refused) {
        if (['branch', 'pending', 'platform'].includes(kind)) expect(await page.innerText('body')).toBe('0\nOffline');
        await page.getByLabel('Note 1').fill('first draft');
        await page.getByLabel('Note 2').fill('second draft');
        const focused = kind === 'triple' ? 0 : 1;
        await page.getByLabel('Note ' + (focused + 1)).focus();
        await page.evaluate(i => {
          window.notes = [...document.querySelectorAll('input')];
          window.selected = notes[i];
          selected.setSelectionRange(1, 4, 'backward');
        }, focused);
      }
      server.release();
      await loaded;
      const text = () => page.innerText('body');
      if (kind === 'persist') {
        const {bodyStart, end} = activationScript(html);
        expect(html.slice(bodyStart, end).match(/unrelated draft/g)).toHaveLength(1);
      }
      if (kind === 'coldProp') {
        expect(await text()).toBe('blue');
        expect(await page.evaluate(() => document.body.sessionHost.open('/'))).toEqual({Ok:'/'});
        await page.getByRole('button').click();
        return expect(await text()).toBe('green\ngreen');
      }
      if (writeCase) {
        const picked = () => page.getByText(/^blue/).innerText();
        expect(await picked()).toBe('blueblue');
        await page.getByRole('button', {name:'Send'}).click();
        return expect(await picked()).toBe('bluebluegreen');
      }
      if (kind === 'early') return expect(await text()).toBe('Ready\nYes\nB/2/AB');
      if (kind === 'choice') {
        expect(await page.locator('button').count()).toBe(0);
        return expect(await text()).toBe('blue');
      }
      if (presses) {
        if (kind === 'startup') await page.getByText('2', {exact:true}).waitFor();
        const output = value => kind === 'routed' ? value + '\ngreen' : 'green\n' + value + (kind === 'startup' ? '\n2' : '');
        const picked = 'blue'.repeat(presses);
        expect(await text()).toBe(output(picked));
        await page.getByRole('button').click();
        return expect(await text()).toBe(output(picked + 'green'));
      }
      if (refused) {
        const value = kind === 'rangeRetry' ? 1 : 10;
        expect(await text()).toBe(`Accept\n${value}\nNo`);
        await page.getByRole('button').click();
        return expect(await text()).toBe(`Accept\n${value}\nYes`);
      }
      if (kind === 'counted') {
        await page.getByRole('button').evaluate(n => n.click());
        expect(await text()).toBe('Add\n1\nYes\nYes');
        expect(await page.evaluate(() => window.starts)).toBe(2);
      }
      if (retryList) {
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        expect(await page.locator('input').evaluateAll(nodes => nodes.map(n => notes.indexOf(n)))).toEqual([0,1,2]);
        const badge = kind === 'windowRetry';
        expect(await text()).toBe('Accept\n10' + (badge ? '\nNo' : ''));
        await page.getByRole('button').evaluate(node => node.click());
        await page.getByText('Ready', {exact:true}).nth(3).waitFor();
        expect(await text()).toBe('Accept\n10' + (badge ? '\nYes' : '') + '\nReady'.repeat(4));
      }
      if (kind === 'retryRows') {
        expect(await text()).toBe('Accept\n10');
        await page.getByRole('button').evaluate(node => node.click());
      }
      if (['branch', 'pending', 'platform', 'restored'].includes(kind)) {
        await page.getByRole('button', {name:'Add'}).evaluate(node => node.click());
        expect(await text()).toBe('1\nAdd');
      }
      if (kind === 'unrelated') expect(await text()).toBe('Loaded\nYes\nYes');
      if (kind === 'unrelated' || kind === 'blurRetry') {
        expect(html).not.toContain('awaitingSample');
      }
      if (retry) {
        const locals = kind === 'retryLocals';
        expect(await text()).toBe(locals ? '10\nWaiting\nNo\nNo' : '10\nNo');
        await page.evaluate(() => {
          window.writes = 0;
          window.stamps = new MutationObserver(records => writes += records.length);
          stamps.observe(selected, {attributes:true, attributeFilter:['data-k']});
        });
        await page.setViewportSize({width:600, height:800});
        await page.getByText(locals ? 'Applied' : 'Yes', {exact:true}).waitFor();
        if (locals) expect(await text()).toBe('10\nApplied\nYes\nYes');
        expect(await page.evaluate(() => writes + stamps.takeRecords().length)).toBe(0);
      }
      if (kind === 'viewport') expect(await text()).toBe('Yes');
      if (kind === 'badge') expect(await text()).toBe('Yes\nYes');
      if (kind === 'window') expect(await text()).toBe('Online\nOnline');
      const reverse = ['reverse', 'viewport', 'persist', 'nested', 'retryRows'].includes(kind);
      const order = retryList ? (kind === 'windowRetry' ? [0, 1, 2, -1] : [1, 0, 2, -1]) :
        kind === 'triple' ? [2, 1, 0, 3] :
        reverse ? [1, 0, 2] : [0, 1];
      expect(await page.evaluate(() => {
        const note = selected;
        return [
          [...document.querySelectorAll('input')].map(node => notes.indexOf(node)),
          ...notes.slice(0, 2).map(node => [node.ariaLabel, node.value]),
          note === document.activeElement, note.selectionStart, note.selectionEnd, note.selectionDirection,
        ];
      })).toEqual([order, ['Note 1', 'first draft'], ['Note 2', 'second draft'],
        true, 1, 4, 'backward']);
    } finally {
      server.close();
      await page.close();
    }
  });
}
