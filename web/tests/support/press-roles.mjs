import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {once} from './differential.mjs';

const widgets = `component App:
  state log = ""
  state second = false
  state kind = "row"
  action choose(value: string):
    log = log + value
  action count(event: MouseEvent):
    log = log + event.detail.toString()
  action move(key: string):
    if key == "ArrowDown":
      second = true
      kind = "custom button"
      focus("two")
    if key == "Enter":
      log = log + "K"
      if !second:
        preventDefault()
  action plain(key: string):
    log = log + "H"
  view:
    column:
      box role="button" id="add" press=count:
        text "Add"
      text "More" role="custom link" press=choose("L") id="more"
      column role="listbox" aria-label="Fruits" keydown=move:
        row role="option" id="one" tabindex=(second ? -1 : 0) press=choose("A"):
          text "Apple"
        text "Banana" role="option" id="two" tabindex=(second ? 0 : -1) press=choose("B")
      row role="option" id="parent" press=choose("R"):
        button "Edit" id="edit" press=choose("E")
      text "Open" role="treeitem" id="branch" tabindex=-1 keydown=plain press=choose("T")
      text "Toggle" role="switch" id="toggle" tabindex=-1 press=choose("S")
      text "Check" role="checkbox" id="check" press=choose("C")
      text "Unavailable" role="button" aria-disabled=true id="off" press=choose("D")
      text "Live" role=kind id="live" press=choose("V")
      list listStyle="grouped":
        section:
          box role=(second ? "option link" : "button") id="wrapped" press=choose("W"):
            text "Wrapped"
      text log testId="log"
`;

const locked = `      fieldset testId="group":
        button press=add:
          text "Add"
      text count.toString() testId="count"
`;
// Presses the button while its group is inert and then disabled, and unlocks the group again.
const pressLocked = page => page.getByText('Add', {exact:true}).evaluate(n => {
  const group = n.closest('fieldset');
  for (const lock of ['inert', 'disabled']) {
    group[lock] = true;
    n.click();
    group[lock] = false;
  }
});

export function registerPressRoles(publish, visit, build) {
  for (const dev of [false, true]) {
    test(`widget presses follow focused keys and respect authored handlers (dev=${dev})`, async () => {
      const html = publish('widget-keys-' + dev, widgets, dev);
      await visit(html, async (page, url) => {
        await page.goto(url.href);
        const log = () => page.getByTestId('log').textContent();
        const key = name => page.keyboard.press(name);
        const tab = async id => {
          await key('Tab');
          expect(await page.evaluate(() => document.activeElement.id)).toBe(id);
        };
        const liveIndex = () => page.locator('#live').getAttribute('tabindex');
        expect(await liveIndex()).toBeNull();
        const wrapped = page.locator('[data-exact-item] > #wrapped');
        expect(await wrapped.getAttribute('tabindex')).toBe('0');
        await tab('add');
        await page.keyboard.down('Enter');
        await page.keyboard.down('Enter');
        await page.keyboard.up('Enter');
        expect(await log()).toBe('0');
        await page.evaluate(() => {
          window.addEventListener('keydown', event => window.canceled = event.defaultPrevented, {once:true});
        });
        await key('Space');
        expect(await page.evaluate(() => window.canceled)).toBe(true);
        expect(await log()).toBe('00');
        for (const chord of ['Control+Enter', 'Meta+Enter', 'Alt+Enter']) await key(chord);
        for (const flags of [{isComposing:true}, {keyCode:229}]) {
          await page.locator('#add').dispatchEvent('keydown', {key:'Enter', ...flags});
        }
        await tab('more');
        if (dev) await page.locator('#more').evaluate(n => Object.defineProperty(n, 'role', {value:undefined}));
        await key('Space');
        expect(await log()).toBe('00');
        await key('Enter');
        await tab('one');
        await key('Enter');
        expect(await log()).toBe('00LK');
        await key('ArrowDown');
        expect(await page.evaluate(() => document.activeElement.id)).toBe('two');
        await key('Enter');
        expect(await log()).toBe('00LKKB');
        expect(await liveIndex()).toBe('0');
        expect(await wrapped.getAttribute('tabindex')).toBeNull();
        expect(await page.locator('#parent').getAttribute('tabindex')).toBeNull();
        await tab('edit');
        await key('Enter');
        await page.locator('#edit').click();
        expect(await log()).toBe('00LKKBEE');
        await tab('check');
        await page.locator('#branch').press('Enter');
        expect(await log()).toBe('00LKKBEEHT');
        await page.locator('#off').click({force:true});
        await page.locator('#off').press('Enter');
        expect(await log()).toBe('00LKKBEEHTDD');
      });
      const seeded = once(html, 'root.addEventListener("keydown",press,{signal})', '');
      await visit(seeded, async (page, url) => {
        await page.goto(url.href);
        await page.locator('#add').press('Enter');
        expect(await page.getByTestId('log').textContent()).toBe('');
      });
    });
  }
  test('widget presses come before app shortcuts', async () => {
    const {result, out} = build('press-shortcuts', `component App:
  state log = ""
  action add(value: string):
    log = log + value
  view:
    column:
      button "Play" aria-keyshortcuts="Enter Space" press=add("S")
      text "Apple" role="option" tabindex=0 press=add("A")
      text "More" role="custom link" press=add("L")
      text log testId="log"
`, false, {'app.json':'{"name":"Keys","app":{"id":"dev.exact.keys","name":"Keys"},"web_shortcuts":{}}'});
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    await visit(await Bun.file(join(out,'index.html')).text(), async (page, url) => {
      await page.goto(url.href);
      await page.keyboard.press('Enter');
      for (const name of ['Apple','More']) for (const key of ['Enter','Space']) {
        await page.getByText(name).press(key);
      }
      expect(await page.getByTestId('log').textContent()).toBe('SAALS');
    });
  });

  test('widget presses stay inside each embed', async () => {
    const {result, out} = build('press-embed', widgets, false, {}, ['--embed']);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const html = `<div></div><div></div><script type="module">
      import {mount} from '/index.js';
      document.querySelectorAll('div').forEach((host,i) => mount(host,{shadow:!!i}));
    </script>`;
    await visit(html, async (page, url) => {
      await page.goto(url.href);
      for (const host of await page.locator('body > div').all()) {
        await host.getByText('Open', {exact:true}).press('Enter');
        await host.getByRole('button', {name:'Add'}).press('Space');
      }
      expect(await page.getByTestId('log').allTextContents()).toEqual(['HT0','HT0']);
    }, path => path === '/index.js' ? new Response(Bun.file(join(out, path))) : undefined);
  });

  test('widget presses use the opening session after a split route mounts', async () => {
    const pad = Array.from({length:55}, (_,i) => `        text "Line ${i}"\n`).join('');
    const {result, out} = build('press-split', `routes nav:
  home "/"
  other "/other"
component App:
  state log = ""
  action follow(url: string):
    nav = go(nav, url)
  action key(k: string):
    log = log + "K"
  action pick:
    log = log + "P"
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      text log testId="log"
      if top(nav).name == "home":
        row role="tablist" aria-label="Pages":
          button "First" role="tab" press=pick
          button "Last" role="tab" press=pick
        input aria-label="Search" keydown=key
        link "More" href="/other"
${pad}      if top(nav).name == "other":
        text "Next" role="button" testId="next" keydown=key press=pick
${pad}`, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    await visit(await Bun.file(join(out,'index.html')).text(), async (page, url) => {
      await page.goto(url.href);
      await page.getByText('More').click();
      await page.getByTestId('next').press('Enter');
      expect(await page.getByTestId('log').textContent()).toBe('KP');
    }, path => path.startsWith('/regions/') ? new Response(Bun.file(join(out,path))) : undefined);
  });

  // Five documents of one app share an external script. The click comes before it loads.
  for (const shared of [false, true]) test(`widget presses wake a large page on the first click (shared=${shared})`, async () => {
    const pad = Array.from({length:shared ? 760 : 500}, (_,i) => `      text (on ? "Shown ${i}" : "Hidden ${i}")\n`).join('');
    const routes = 'routes nav:\n  home "/" render=build\n' + [...'abcd'].map(n => `  ${n} "/${n}" render=build\n`).join('');
    const {result, out} = build('press-lazy-' + shared, `${shared ? routes : ''}component App:
  state on = true
  state count = 0
  action toggle:
    on = !on
  action add:
    count = count + 1
${shared ? '  action visit:\n    nav = go(nav, "/a")\n' : ''}  view:
    column:
      text "▸" aria-hidden=true press=toggle
${locked}      if on:
        text "Active"
${shared ? '      button "Go" press=visit\n      text top(nav).name\n' : ''}${pad}`, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const loaded = Promise.withResolvers();
    let held = 0;
    await visit(await Bun.file(join(out,'index.html')).text(), async (page, url) => {
      await page.goto(url.href, {waitUntil:'commit'});
      await pressLocked(page);
      await page.getByText('▸').click();
      loaded.resolve();
      await page.waitForLoadState();
      expect(await page.getByText('Hidden 0', {exact:true}).count()).toBe(1);
      expect(await page.getByTestId('count').textContent()).toBe('0');
      await page.getByText('Add').click();
      expect(await page.getByTestId('count').textContent()).toBe('1');
      expect(held).toBe(shared ? 1 : 0);
    }, path => path.endsWith('.js') ? (held++, loaded.promise.then(() => new Response(Bun.file(join(out,path)), {headers:{'content-type':'text/javascript'}}))) : undefined);
  });

  test('a sleeping page wakes for no press on a locked button', async () => {
    const storefront = await Bun.file(new URL('../fixtures/storefront/app.contract', import.meta.url)).text();
    // Tabs would start the page at once.
    const {result, out} = build('press-wake', storefront.replaceAll(/ role="tab(list)?"/g, '')
      .replace('  state faqOpen', '  state count = 0\n  action add:\n    count = count + 1\n  state faqOpen')
      .replace('      if current.name == "home":', `${locked}      if current.name == "home":`), false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const loaded = Promise.withResolvers();
    await visit(await Bun.file(join(out,'index.html')).text(), async (page, url) => {
      await page.goto(url.href);
      await pressLocked(page);
      await page.getByText('Add', {exact:true}).click();
      loaded.resolve();
      const count = page.getByTestId('count');
      await count.filter({hasText:/[1-9]/}).waitFor();
      expect(await count.textContent()).toBe('1');
    }, path => path.endsWith('.js') ? loaded.promise.then(() => new Response(Bun.file(join(out,path)), {headers:{'content-type':'text/javascript'}})) : undefined);
  });
}
