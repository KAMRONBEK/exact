import {afterAll, beforeAll, describe, test, expect} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {inBrowser, publishLiteral} from './route-loading/literal-browser.mjs';
import {prose, publishedPages} from './support/published-pages.mjs';
import {departingEditor, editors, exitingSelect, selectEditor, trace, warning} from './support/command-autofocus.mjs';
import {webPublisher} from './support/browser.mjs';

// The browser confirms a Back, or refuses it, when the test says so.
const hold = () => {
  const traverse = navigation.traverseTo;
  navigation.traverseTo = key => {
    const committed = Promise.withResolvers();
    self.arrive = () => traverse.call(navigation, key).finished;
    self.refuse = () => committed.reject(new DOMException('Refused', 'AbortError'));
    return {committed: committed.promise, finished: new Promise(() => {})};
  };
};

describe('a tab that loses the focus and gets it back in one task hands it to its neighbour', () => {
  let dir, sites;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-tab-return-'));
    const source = 'routes nav:\n  home "/"\n' +
      readFileSync(new URL('./routes/focus-recovery.contract', import.meta.url), 'utf8');
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    sites = [false, true].map(dev => publishLiteral(dir, dev ? 'dev' : 'release', source, cli, dev));
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const site of sites) await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        await open('/');
        await page.evaluate(() => {
          for (const id of ['two', 'one', 'two']) document.querySelector(`[data-testid=${id}]`).focus();
        });
        // Enter removes this tab. The tab beside it is disabled.
        await page.keyboard.press('Enter');
        await page.waitForFunction(() => !document.querySelector('[data-testid=two]'));
        expect(await page.evaluate(() => [document.activeElement.dataset.testid,
          ...[...document.querySelectorAll('[role=tab]')].filter(tab => tab.tabIndex === 0).map(tab => tab.dataset.testid),
        ])).toEqual(['three', 'three']);
        expect(errors).toEqual([]);
      });
    } finally { await browser.close(); }
  }, 60000);
});

// These run in the page.
const focusedName = () => {
  const {ariaLabel, localName, textContent} = document.activeElement;
  return localName === 'body' ? localName : ariaLabel ?? textContent;
};
// A scripted click leaves the focus alone, as a reply from a server does.
const clickQuietly = name => new Promise(done => {
  [...document.querySelectorAll('a,button')].find(node => node.textContent === name).click();
  requestAnimationFrame(() => requestAnimationFrame(done));
});

const settled = page => page.evaluate(() => new Promise(done =>
  requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done)))));

describe('an autofocus field that an action mounts takes the focus', () => {
  let dir, sites;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-mounted-field-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    const source = `routes nav:
  home "/"
component App:
  state open = false
  state edited = 0
  state other = false
  state flipped = false
  state search = ""
  action toggle:
    open = !open
  action choose:
    open = true
    focus("other")
  action edit(row: number):
    edited = row
  action check(on: bool):
    other = on
  action find(text: string):
    search = text
  action flip:
    flipped = !flipped
  view:
    column:
      button "Toggle" press=toggle
      button "Choose" press=choose
      button "Other" id="other"
      input aria-label="Kept" autofocus=open
      if open:
        input aria-label="Disabled" autofocus=true disabled=true
        column display="none":
          input aria-label="Hidden" autofocus=true
        input aria-label="Name" autofocus=true
        input aria-label="Second" autofocus=true
      for row in (flipped ? [3, 2, 1] : [1, 2, 3]) key=row:
        row:
          if edited == row:
            input aria-label=\`Row \${row}\` autofocus=true
          else:
            button \`Edit \${row}\` press=edit(row)
      input type="checkbox" aria-label="Else" checked=other change=check
      if other:
        input aria-label="Reason" autofocus=true
      input aria-label="Search" value=search input=find
      if search != "":
        input aria-label="Filter" autofocus=true
      button "Flip" press=flip
      text "Words"
`;
    sites = [false, true].map(dev => publishLiteral(dir, dev ? 'dev' : 'release', source, cli, dev));
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const site of sites) await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const focused = () => page.evaluate(focusedName);
        const press = name => page.getByRole('button', {name, exact: true}).click();
        const quietly = name => page.evaluate(clickQuietly, name);
        await open('/');
        // Some browsers can still apply native autofocus at the next paint on the first mount.
        const search = page.getByLabel('Search');
        await search.press('a');
        await settled(page);
        await page.keyboard.press('b');
        expect(await search.inputValue()).toBe('ab');
        await open('/');
        await page.evaluate(() => {
          self.fields = [];
          document.addEventListener('focusin', ({target}) => {
            if (target.matches('input')) fields.push(target.ariaLabel);
          });
        });
        for (const visit of ['first', 'second']) {
          await press('Toggle');
          await settled(page);
          expect(await page.evaluate(() => fields.splice(0))).toEqual(['Name']);
          expect(await focused(), `${visit} mount, past the kept field and those that cannot take it`).toBe('Name');
          await press('Toggle');
        }
        for (const row of [1, 2]) {
          await press(`Edit ${row}`);
          expect(await focused()).toBe(`Row ${row}`);
        }
        await page.getByLabel('Else').press('Space');
        expect(await focused(), 'a checkbox gives it up').toBe('Reason');

        await page.getByLabel('Search').pressSequentially('ab');
        expect(await page.getByLabel('Filter').isVisible()).toBe(true);
        expect(await focused(), 'a field that the person types in').toBe('Search');
        await press('Choose');
        expect(await page.getByLabel('Name').isVisible()).toBe(true);
        expect(await focused(), 'a target that the action names').toBe('Other');

        await quietly('Toggle');
        await quietly('Toggle');
        expect(await page.getByLabel('Name').isVisible()).toBe(true);
        expect(await focused(), 'a control that the person did not use for this').toBe('Other');
        await page.getByText('Words').click();
        await quietly('Flip');
        expect(await focused(), 'a field that only moves').toBe('body');
        await quietly('Toggle');
        await quietly('Toggle');
        expect(await focused(), 'nothing had the focus').toBe('Name');
        expect(errors).toEqual([]);
      });
    } finally { await browser.close(); }
  }, 60000);
});

describe('autofocus during a browser command', () => {
  const {published} = publishedPages();
  const manifest = {app: {id: 'dev.example.editor', name: 'Editor'}, web_mounted_references: true};
  const checkFocus = async (page, ...names) => {
    await settled(page);
    expect(await page.evaluate(() => targets)).toEqual(names);
    expect(await page.evaluate(focusedName)).toBe(names.at(-1));
  };
  for (const engine of ['chromium', 'firefox', 'webkit']) {
    const shell = {'app.json': JSON.stringify({app: manifest.app, web_routes: {client_shell: true}})};
    for (const [name, source] of [['change', selectEditor], ['input during exit', exitingSelect]]) {
      published(`select ${name} in ${engine}`, 'select-' + name, source, '/', async page => {
        await page.evaluate(trace);
        if (source === exitingSelect) await page.getByRole('button', {name: 'Begin'}).press('Enter');
        const choice = page.getByLabel('Kind');
        await choice.focus();
        await choice.press('c');
        await page.getByLabel('Edit', {exact: true}).waitFor();
        await page.locator('dialog[open]').waitFor({state: 'detached'});
        await checkFocus(page, 'Kind', 'Edit');
      }, [], shell, engine);
    }

    published(`departing field opens a dialog in ${engine}`, 'departing', departingEditor, '/', async page => {
      await page.evaluate(trace);
      await page.getByLabel('Search').press('Enter');
      await page.waitForURL('**/detail');
      await checkFocus(page, 'Search', 'Edit');
    }, [], {}, engine);

    published(`show-modal focuses the dialog in ${engine}`, 'notice', warning, '/', async page => {
      const read = page.getByRole('button', {name: 'Read'});
      const dialog = page.locator('dialog');
      await dialog.evaluate(d => d.addEventListener('beforetoggle', e => e.preventDefault(), {once: true}));
      await read.press('Enter');
      await settled(page);
      expect(await dialog.evaluate(d => [d.open, d.inert])).toEqual([false, false]);

      await page.evaluate(trace);
      await read.press('Enter');
      await checkFocus(page, 'Notice');
      expect(await page.evaluate(() => window.invoker)).toBe('Read');
      await page.getByText('Dismiss').click();
      expect(await page.evaluate(focusedName)).toBe('Read');
    }, [], {}, engine);

    const files = name => name === 'mounted' ? {'app.json': JSON.stringify(manifest)} : {};
    for (const [name, source] of Object.entries(editors)) {
      published(`${name} dialog Begin in ${engine}`, name + '-editor', source, '/', async page => {
        await page.evaluate(trace);
        await page.getByText('Begin').click();
        await checkFocus(page, 'Edit');
      }, [], files(name), engine);
    }

    for (const name of ['transactional', 'mounted', 'ordered']) {
      const mounted = name === 'mounted';
      const ordered = name === 'ordered';
      const dialog = `      dialog id="warning" autofocus=true aria-label="Warning":
        button "Dismiss"${ordered ? ' press=dismiss' : ''}`;
      published(`${name} dialog Warn in ${engine}`, name + '-warning', `component App:
  state visible = false
  action warn:
    visible = true
    showModal("warning")${ordered ? '\n  action dismiss:\n    close("warning")' : ''}
  view:
    column:
      button "Warn" press=warn
${mounted ? '      if visible:\n' + dialog.replace(/^/gm, '  ') : dialog}
`, '/', async page => {
        await page.evaluate(trace);
        await page.getByText('Warn').click();
        await checkFocus(page, 'Warning');
        expect(await page.evaluate(() => window.requested)).toBe(true);
      }, [], files(name), engine);
    }

    published(`popover target in ${engine}`, 'popover-editor', `routes nav:
  home "/"
component App:
  state editing = false
  action begin:
    editing = true
    showPopover("editor")
  view:
    column:
      button "Previous" aria-label="Previous"
      button "Begin" press=begin
      column id="editor" popover="manual":
        button "Stop"
        if editing:
          input autofocus=true aria-label="Edit"
`, '/', async page => {
      // A pointer press need not move focus to the button.
      await page.getByRole('button', {name: 'Previous'}).focus();
      await page.getByRole('button', {name: 'Begin'}).evaluate(b => b.onmousedown = e => e.preventDefault());
      await page.getByText('Begin').click();
      expect(await page.evaluate(focusedName)).toBe('Edit');
    }, [], {}, engine);
  }

  const rows = readFileSync(new URL('./workloads/pressure.contract', import.meta.url), 'utf8')
    .replace('range(200)', 'range(200 + delivered)')
    .replace('delivered + 1', 'delivered + 5')
    .replace('state current = 0', 'state current = -5')
    .replace('button press=choose(i)', 'button autofocus=(i == current) press=choose(i)');
  published('a batch copies only the requested autofocus attributes', 'batch', rows, '/', async page => {
    await page.getByTestId('deliver').click();
    expect(await page.locator('[data-testid^=pick-][autofocus]').allTextContents()).toEqual(['Thread -5']);
  });
});

describe('an autofocus field that mounts beside a dialog, a list or a route takes the focus', () => {
  let dir, sites, transaction;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-mounted-field-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    // A focus command anywhere in the app selects the ordered command queue.
    transaction = publishLiteral(dir, 'transaction', `routes nav:
  home "/"
component App:
  state editing = false
  action begin:
    editing = true
    showModal("editor")
  view:
    column:
      button "Begin" press=begin
      dialog id="editor" aria-label="Editor":
        button "Stop" commandfor="editor" command="close"
        if editing:
          input autofocus=true aria-label="Edit"
`, cli);
    const source = `keyframes out:
  to opacity=0
routes nav:
  home "/"
  later "/later"
component App:
  state open = false
  state more = false
  state prompt = false
  action dismiss(key: string):
    if key == "Escape":
      open = true
  action shortcut(key: string):
    if key == "F2":
      prompt = true
      showModal("warns")
  action rename:
    open = true
  action act:
    open = true
    close("plain")
  action name:
    open = true
    close("plain")
    focus("other")
  action done:
    open = false
  action extra:
    more = !more
  action later:
    nav = push(nav, "/later")
  view:
    column navigationKey=\`\${top(nav).id}\`:
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\`:
          if visit.name == "home":
            button "Ask" commandfor="plain" command="show-modal"
            dialog id="plain" aria-label="Plain":
              button "Rename" keydown=dismiss press=rename commandfor="plain" command="close"
              button "Act" press=act
              button "Direct" press=name
              button "Keep" press=rename
              button "Cancel" commandfor="plain" command="close"
            button "Fade" commandfor="fades" command="show-modal"
            dialog id="fades" aria-label="Fades" -exact-exit-animation="out 40ms linear both":
              button "Leave" press=rename commandfor="fades" command="close"
            button "Shortcut" keydown=shortcut
            button "Warn" commandfor="warns" command="show-modal"
            dialog id="warns" aria-label="Warns" cancel=rename:
              button "Stay"
              if prompt:
                input autofocus=true aria-label="Confirm"
            button "Done" press=done
            button "Other" id="other"
            button "Later" press=later
            if open:
              input aria-label="Name" autofocus=true
            list virtualized=true height=300 estimated-item-height=40 aria-label="Rows":
              for i in range(400) key=i:
                row height=40:
                  if i == 30:
                    input aria-label="Cell" autofocus=true
                  else:
                    text \`Row \${i}\`
          else:
            h1 "Later"
            button "More" press=extra
            input aria-label="Title" autofocus=true
            if more:
              input aria-label="Extra" autofocus=true
`;
    sites = [[false, false], [false, true], [true, false]].map(([shell, dev]) =>
      publishLiteral(dir, `${shell}-${dev}`, source, cli, dev, {client_shell: shell}));
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      await inBrowser(browser, transaction, 'precommit', async ({page, open, errors}) => {
        await open('/');
        await page.getByText('Begin').click();
        expect(await page.evaluate(focusedName), 'a field added while opening the dialog').toBe('Edit');
        expect(errors).toEqual([]);
      });
      for (const site of sites) await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const focused = () => page.evaluate(focusedName);
        const reaches = name => page.waitForFunction(({source, name}) => (0, eval)(`(${source})`)() === name,
          {source: focusedName.toString(), name}, {timeout: 5000});
        const press = name => page.getByRole('button', {name, exact: true}).click();
        await open('/');
        for (const [opener, closer] of [['Ask', 'Rename'], ['Ask', 'Act'], ['Ask', 'Rename'], ['Fade', 'Leave']]) {
          await press(opener);
          await press(closer);
          await reaches('Name');
          await press('Done');
        }
        await press('Ask');
        await page.keyboard.press('Escape');
        await reaches('Name');
        await press('Done');
        await press('Warn');
        await page.keyboard.press('Escape');
        await reaches('Name');
        await press('Done');
        await press('Ask');
        await press('Direct');
        expect(await focused(), 'a target that the action names').toBe('Other');
        await press('Done');
        // A pointer click need not focus a button. Use the keyboard to test focus restoration.
        const enter = name => page.getByRole('button', {name, exact: true}).press('Enter');
        await page.getByRole('button', {name: 'Shortcut'}).press('F2');
        expect(await focused(), 'a field added before the queued dialog opens').toBe('Confirm');
        await page.keyboard.press('Escape');
        await reaches('Name');
        await enter('Done');
        await enter('Ask');
        await enter('Keep');
        expect(await focused(), 'a dialog that stays open').toBe('Keep');
        await enter('Cancel');
        await settled(page);
        expect(await focused(), 'the dialog closes later').toBe('Ask');

        await enter('Done');
        const cell = page.getByLabel('Cell');
        expect(await cell.count()).toBe(0);
        await page.getByLabel('Rows').evaluate(list => { list.scrollTop = 1200; });
        await cell.waitFor();
        await settled(page);
        expect(await focused(), 'a row that scrolls into view').toBe('Done');

        await press('Later');
        await reaches('Title');
        await press('More');
        expect(await focused(), 'a press on the later page').toBe('Extra');
        expect(errors).toEqual([]);
      });
    } finally { await browser.close(); }
  }, 120000);
});

describe('an autofocus field that replaces the heading of its page takes the focus', () => {
  let dir, site, shared;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-late-field-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    site = publishLiteral(dir, 'late', `routes nav:
  home "/" render=client
  book "/book" render=client
  plain "/plain" render=client
component App:
  state ready = false
  state waiting = false
  action load:
    ready = !ready
  action wait:
    waiting = true
  action dismiss:
    ready = true
    blur()
  action dismissId(id: string):
    ready = true
    blur(id)
  action follow(url: string):
    ready = false
    nav = push(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      button "Load" press=load
      button "Dismiss" press=dismiss
      button "Wait" press=wait id="wait"
      button "Dismiss heading" press=dismissId("loading")
      button "Dismiss other" press=dismissId("wait")
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\` inert=(visit.id != top(nav).id):
          header:
            if visit.name == "home":
              link "Book" href="/book" autofocus=true
              link "Plain" href="/plain"
            elif ready:
              input aria-label="Reply" autofocus=(visit.name == "book")
            elif waiting:
              text "Waiting"
            else:
              h1 "Loading" id="loading"
          text \`Words of \${visit.name}\`
          button \`Other \${visit.name}\`
`, cli, false, {client_shell: true});
    // Every book has the same heading element.
    shared = publishLiteral(dir, 'shared', `routes nav:
  home "/" render=client
  book "/book/:id" ?page: string = "" render=client
component App:
  state ready = false
  action load:
    ready = !ready
  action turnPage:
    nav = replace(nav, "/book/1?page=2")
  action follow(url: string):
    ready = false
    nav = push(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      header:
        if ready:
          input aria-label="Reply" autofocus=true
        else:
          h1 "Loading"
      if top(nav).name == "home":
        link "First" href="/book/1" autofocus=true
      link "Second" href="/book/2"
      button "Load" press=load
      button "Turn" press=turnPage
      text "Words"
`, cli, false, {client_shell: true});
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const focused = () => page.evaluate(focusedName);
        const load = () => page.evaluate(clickQuietly, 'Load');
        const visit = async name => {
          await open('/');
          // The browser spends its own autofocus on this link.
          await page.waitForFunction(() => document.activeElement.textContent === 'Book');
          await page.getByRole('link', {name}).press('Enter');
          await page.waitForFunction(() => document.activeElement.localName === 'h1');
        };
        await visit('Book');
        await load();
        await page.keyboard.type('w');
        expect(await page.getByLabel('Reply').inputValue()).toBe('w');
        // The person leaves the field. It takes the focus once.
        await page.getByText('Words of book').click();
        await load();
        await load();
        expect(await focused(), 'a second field').toBe('body');

        for (const [button, target] of [['Dismiss', 'body'], ['Dismiss other', 'Reply'], ['Dismiss heading', 'body']]) {
          await visit('Book');
          await page.evaluate(clickQuietly, button);
          expect(await page.getByLabel('Reply').isVisible()).toBe(true);
          expect(await focused(), button).toBe(target);
        }
        for (const step of ['blur', 'remove']) {
          await visit('Book');
          await page.evaluate(step => {
            const [load, , wait] = document.querySelectorAll('button');
            if (step === 'blur') document.activeElement.blur();
            else wait.click();
            load.click();
            return new Promise(resolve => requestAnimationFrame(resolve));
          }, step);
          expect(await page.getByLabel('Reply').isVisible()).toBe(true);
          expect(await focused(), `${step} before the field arrives in the same task`).toBe('body');
        }

        await visit('Book');
        await page.evaluate(() => document.addEventListener('click', e => e.stopPropagation(), {once: true}));
        await page.getByRole('button', {name: 'Other book'}).press('Enter');
        await page.evaluate(() => document.activeElement.blur());
        await load();
        expect(await focused(), 'an answer after a stopped click').toBe('body');

        // Hold the arrival frame until a second turn has mounted the field.
        await open('/');
        await page.waitForFunction(() => document.activeElement.textContent === 'Book');
        await page.evaluate(() => {
          const frame = requestAnimationFrame, pending = [];
          window.requestAnimationFrame = callback => pending.push(callback);
          window.releaseFrames = () => {
            window.requestAnimationFrame = frame;
            pending.forEach(callback => frame(callback));
          };
        });
        await page.keyboard.press('Enter');
        await page.waitForSelector('h1', {state: 'attached'});
        await page.getByRole('button', {name: 'Load', exact: true}).press('Enter');
        expect(await focused(), 'a press before the arrival frame').toBe('Reply');
        await page.evaluate(() => releaseFrames());
        await settled(page);
        expect(await focused()).toBe('Reply');

        await visit('Plain');
        await load();
        expect(await focused(), 'a field without autofocus').toBe('body');
        await visit('Book');
        await page.getByText('Words of book').click();
        await load();
        expect(await focused(), 'a press beside the heading').toBe('body');
        await visit('Book');
        await page.getByRole('button', {name: 'Other book'}).focus();
        await load();
        expect(await focused(), 'another control').toBe('Other book');
        await visit('Book');
        // This is what the page sees when its window loses the focus.
        await page.evaluate(() => document.activeElement.dispatchEvent(new FocusEvent('focusout', {bubbles: true})));
        await load();
        expect(await focused(), 'another window').toBe('Reply');
        expect(errors).toEqual([]);
      });
      await inBrowser(browser, shared, 'precommit', async ({page, open, errors}) => {
        const focused = () => page.evaluate(focusedName);
        const click = name => page.evaluate(clickQuietly, name);
        const first = async () => {
          await open('/');
          // The browser spends its own autofocus on this link.
          await page.waitForFunction(() => document.activeElement.textContent === 'First');
          await page.keyboard.press('Enter');
          await page.waitForFunction(() => document.activeElement.localName === 'h1');
        };
        await first();
        const heading = await page.evaluateHandle(() => document.activeElement);
        await page.getByText('Words').click();
        expect(await focused(), 'a press beside the first heading').toBe('body');
        await click('Second');
        expect(await heading.evaluate(node => node === document.activeElement), 'the same element').toBe(true);
        await click('Load');
        expect(await focused(), 'a heading that two visits share').toBe('Reply');

        await first();
        await click('Turn');
        expect(new URL(page.url()).search).toBe('?page=2');
        await click('Load');
        expect(await focused(), 'a new query on the same visit').toBe('Reply');
        expect(errors).toEqual([]);
      });
    } finally { await browser.close(); }
  }, 60000);
});

describe('Back returns to the control and the place that a document left', () => {
  let dir, sites, stateful;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-back-focus-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    // A password keeps the keys of ordinary rows out of the browser's history.
    sites = [false, true].map(secret => publishLiteral(dir, secret ? 'secret' : 'open', `routes nav:
  home "/":
    a "/a"
    b "/b"
  notfound render=build
component App:
  state added = false
  action add:
    added = true
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if added:
        link "Cart" href="/"
      for visit in stack(nav) key=visit.id:
        column navigationKey=\`\${visit.id}\`:
          h1 \`Page \${visit.name}\`
          link \`Home from \${visit.name}\` href="/"
          link \`B from \${visit.name}\` href="/b"
          link \`A from \${visit.name}\` href="/a"
          scroll height=100 testId=\`box-\${visit.name}\`:
            text "Box" height=1000
${['home', 'a', 'b'].map(name => `      if top(nav).name == "${name}":\n${prose}\n`).join('')}
      button "Add" press=add
${secret ? `      input type="password" autocomplete="new-password" aria-label="Secret"
      for name in ["confidential"] key=name:
        link name href="/"` : ''}
`, cli));
    // Each visit owns a count. Such an app shares its script between documents instead.
    stateful = publishLiteral(dir, 'stateful', `routes nav:
  home "/"
  a "/a"
${Array.from({length: 8}, (_, i) => `  r${i} "/r${i}"`).join('\n')}
component App:
  state draft = ""
  action edit(value: string):
    draft = value
    nav = go(nav, "/r0")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      input value=draft input=edit aria-label="Draft"
      for visit in stack(nav) key=visit.id:
        Page(name=visit.name)
component Page:
  props:
    name: string
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      h1 \`Page \${name}\`
      button \`Count \${name} \${count}\` press=add
      link \`Home from \${name}\` href="/"
`, cli);
    for (const site of [...sites, stateful]) expect(site.ok, JSON.stringify(site.findings)).toBe(true);
    for (const site of sites) expect(site.regions.single_session).toBe(true);
    expect(stateful.regions.data).toBe(true);
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    // Every visit in the stack is drawn, and the last one is on top.
    const shown = (page, name) => page.waitForFunction(heading =>
      [...document.querySelectorAll('h1')].at(-1)?.textContent === heading, `Page ${name}`);
    const follow = async (page, link, name) => {
      await page.getByRole('link', {name: link}).focus();
      await page.getByRole('link', {name: link}).press('Enter');
      await shown(page, name);
    };
    const focused = (page, text) => page.waitForFunction(text => document.activeElement.textContent === text, text);
    // A traversal can discard the document before an evaluation in it answers.
    const go = (page, steps) => page.evaluate(steps => { setTimeout(() => history.go(steps)); }, steps);
    const reloadAndBack = async page => { await page.reload(); await page.goBack(); };
    const scroll = page => page.getByTestId('box-a').evaluate(node => { node.scrollTop = 333; });
    const placed = page => page.waitForFunction(() => document.querySelector('[data-testid=box-a]')?.scrollTop === 333);
    const visit = (site, run) => inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
      await open('/a');
      await run(page);
      expect(errors).toEqual([]);
    });
    try {
      for (const site of sites) {
        await visit(site, async page => {
          await scroll(page);
          await follow(page, 'Home from a', 'home');
          await reloadAndBack(page);
          await focused(page, 'Home from a');
          await placed(page);
          // The page leaves again before its router loads. That place is newer than the first.
          await page.reload();
          await scroll(page);
          await follow(page, 'B from a', 'b');
          await reloadAndBack(page);
          await focused(page, 'B from a');
          await placed(page);
          // Now the loaded router leaves, by Forward. The place that the entry of B still holds is older.
          await page.getByRole('link', {name: 'Home from a'}).focus();
          await page.goForward();
          await shown(page, 'b');
          await reloadAndBack(page);
          await focused(page, 'Home from a');
        });
        await visit(site, async page => {
          const key = () => page.getByRole('link', {name: 'Home from a'}).evaluate(node => node.parentElement.dataset.k);
          await page.getByRole('button', {name: 'Add'}).click();
          const first = await key();
          await follow(page, 'Home from a', 'home');
          await follow(page, 'B from home', 'b');
          // Back over Home makes a new visit. The link in it takes the focus.
          await go(page, -2);
          await focused(page, 'Home from a');
          expect(await key()).not.toBe(first);
          // The reload removes a link that needs the state. The heading takes the focus.
          await follow(page, 'Cart', 'home');
          await reloadAndBack(page);
          await focused(page, 'Page a');
        });
        await visit(site, async page => {
          // Two entries end up with a capture of the last A. The first one in the history is older.
          await follow(page, 'B from a', 'b');
          await follow(page, 'A from b', 'a');
          await page.reload();
          await follow(page, 'B from a', 'b');
          await go(page, -2);
          await focused(page, 'A from b');
          await go(page, 2);
          await shown(page, 'b');
          await page.goto('about:blank');
          await go(page, -2);
          await shown(page, 'a');
          await follow(page, 'Home from a', 'home');
          await reloadAndBack(page);
          await focused(page, 'Home from a');
        });
      }
      await visit(sites[0], async page => {
        // The entry belongs to another publication, whose captures this one drops.
        await page.evaluate(() => navigation.updateCurrentEntry({state: {scope: 'other', at: 1, left: {}, mine: 1}}));
        await page.reload();
        await page.getByRole('button', {name: 'Add'}).click();
        await page.getByRole('link', {name: 'Cart'}).waitFor();
        const state = await page.evaluate(() => navigation.currentEntry.getState());
        expect(state.scope).not.toBe('other');
        expect([state.mine, state.at, state.left]).toEqual([1, undefined, undefined]);
      });
      // A reload can bring the next publication, whose elements the saved places do not describe.
      // It rewrites its own entry, and the one between still holds the places of A.
      const served = {...sites[0]};
      await visit(served, async page => {
        await scroll(page);
        await follow(page, 'Home from a', 'home');
        await follow(page, 'B from home', 'b');
        served.out = sites[1].out;
        await page.reload();
        await go(page, -2);
        await shown(page, 'a');
        await focused(page, 'Page a');
        expect(await page.getByTestId('box-a').evaluate(node => node.scrollTop)).toBe(0);
      });
      await visit(sites[1], async page => {
        await follow(page, 'confidential', 'home');
        expect(await page.evaluate(() => navigation.currentEntry.getState().left.focus)).toEqual([]);
        expect(await page.evaluate(() => JSON.stringify(navigation.entries().map(entry => entry.getState())))).not.toContain('confidential');
        await page.goBack();
        await focused(page, 'confidential');
      });
      await visit(stateful, async page => {
        await page.getByRole('button', {name: 'Count a 0'}).click();
        await page.getByRole('button', {name: 'Count a 1'}).waitFor();
        await follow(page, 'Home from a', 'home');
        await page.goBack();
        await focused(page, 'Home from a');
        await page.getByRole('button', {name: 'Count a 1'}).waitFor();
        await page.goForward();
        await shown(page, 'home');
        // Back comes before the scripts of the reloaded page, which Firefox's load event awaits.
        const scripts = Promise.withResolvers();
        await page.route('**/regions/*', route => scripts.promise.then(() => route.continue()));
        await page.reload({waitUntil: 'domcontentloaded'});
        await page.goBack({waitUntil: 'commit'});
        scripts.resolve();
        await page.getByRole('button', {name: 'Count a 1'}).waitFor();
        await focused(page, 'Home from a');
        // An edit before the scripts run keeps the focus, and its navigation adds an entry.
        await page.goForward();
        await shown(page, 'home');
        const held = Promise.withResolvers();
        await page.unroute('**/regions/*');
        await page.route('**/regions/*', route => held.promise.then(() => route.continue()));
        await page.reload({waitUntil: 'domcontentloaded'});
        await page.goBack({waitUntil: 'commit'});
        await page.getByRole('textbox', {name: 'Draft'}).fill('x');
        held.resolve();
        await shown(page, 'r0');
        expect(await page.evaluate(() => document.activeElement.getAttribute('aria-label'))).toBe('Draft');
        expect(await page.evaluate(() => navigation.entries().map(entry => new URL(entry.url).pathname))).toEqual(['/a', '/r0']);
      });
    } finally { await browser.close(); }
  }, 60000);
});

describe('A focus request of the app comes before the return to the opener', () => {
  let dir, site;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-asked-focus-'));
    site = publishLiteral(dir, 'pad', `routes nav:
  home "/":
    picker "/picker" modal:
      tone "/tone" modal
    setup "/setup"
component App:
  state draft = "ABC"
  state search = "DEF"
  action leave:
    nav = back(nav)
  action write:
    nav = back(nav)
    focus("draft")
    setSelectionRange("draft", 1, 2)
  action mark:
    nav = back(nav)
    selectText("draft")
  action find:
    nav = back(nav)
    focus("search")
    setSelectionRange("search", 1, 2)
  action ask:
    focus("draft")
  action selectQuantity:
    selectText("qty")
  action seek:
    nav = push(nav, "/picker")
    focus("search")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\`:
          if e.name == "home":
            textarea id="draft" bind=draft aria-label="Draft"
            input aria-label="Other"
            input id="qty" value="1" inputmode="decimal" focus=selectQuantity aria-label="Quantity"
            button "Ask" press=ask
            button "Seek" press=seek
            link "Emoji" href="/picker"
            link "Setup" href="/setup"
          elif e.name == "picker":
            button "Leave picker" press=leave
            button "Write from picker" press=write
            button "Mark from picker" press=mark
            input id="search" bind=search aria-label="Search"
            link "Tone" href="/tone"
          else:
            button \`Leave \${e.name}\` press=leave
            button \`Write from \${e.name}\` press=write
            button \`Mark from \${e.name}\` press=mark
            button \`Find from \${e.name}\` press=find
`, webPublisher(process.env.EXACT_WEB_PUBLISHER));
    expect(site.ok, JSON.stringify(site.findings)).toBe(true);
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const click = (role, name) => page.getByRole(role, {name, exact: true}).click();
        const focused = () => page.evaluate(() => {
          const {ariaLabel, textContent} = document.activeElement;
          return ariaLabel ?? textContent;
        });
        // Safari gives a link no focus when it is clicked, so the opener is opened with a key.
        const visit = async (link, path) => {
          await page.getByRole('link', {name: link, exact: true}).press('Enter');
          await page.waitForFunction(path => location.pathname === path, path);
        };
        const leave = async (button, {before = async () => {}, at} = {}) => {
          await click('button', button);
          if (at) expect(await focused(), `${button}, at once`).toBe(at);
          await before();
          await page.evaluate(() => self.arrive());
          return focused();
        };
        await open('/');
        // Only the click that focuses the field asks to select its text.
        const qty = page.getByLabel('Quantity');
        await qty.click();
        await page.keyboard.type('2');
        expect(await qty.inputValue()).toBe('2');
        await page.keyboard.press('ArrowLeft');
        await qty.click();
        await page.keyboard.type('3');
        expect(await qty.inputValue()).toBe('23');
        for (const [link, name] of [['Emoji', 'picker'], ['Setup', 'setup']]) for (const trip of [1, 2]) {
          await visit(link, `/${name}`);
          expect(await leave(`Write from ${name}`, {at: 'Draft'}), `${name}, trip ${trip}`).toBe('Draft');
          await page.keyboard.type('X');
          const draft = page.getByRole('textbox', {name: 'Draft'});
          expect(await draft.inputValue()).toBe('AXC');
          await draft.fill('ABC');
        }
        // `selectText` alone focuses its field too, and what is typed replaces the whole text.
        for (const [link, name] of [['Emoji', 'picker'], ['Setup', 'setup']]) {
          await visit(link, `/${name}`);
          expect(await leave(`Mark from ${name}`, {at: 'Draft'}), name).toBe('Draft');
          await page.keyboard.type('X');
          const draft = page.getByRole('textbox', {name: 'Draft'});
          expect(await draft.inputValue()).toBe('X');
          await draft.fill('ABC');
        }
        // An earlier request does not count for a later return.
        await click('button', 'Ask');
        await visit('Emoji', '/picker');
        expect(await leave('Leave picker')).toBe('Emoji');
        // A later turn can ask while the traversal is pending.
        await visit('Emoji', '/picker');
        expect(await leave('Leave picker', {before: () => click('button', 'Ask')})).toBe('Draft');
        // The person moves on while the traversal is pending.
        await visit('Emoji', '/picker');
        expect(await leave('Write from picker', {at: 'Draft', before: () => click('textbox', 'Other')})).toBe('Other');
        // The page that returns is a sheet, which opens again.
        await visit('Emoji', '/picker');
        await visit('Tone', '/tone');
        expect(await leave('Find from tone')).toBe('Search');
        await page.keyboard.type('X');
        expect(await page.getByRole('textbox', {name: 'Search'}).inputValue()).toBe('DXF');
        await visit('Tone', '/tone');
        expect(await leave('Leave tone')).toBe('Tone');
        // The first opening of a sheet honors a request too.
        await leave('Leave picker');
        await click('button', 'Seek');
        await page.waitForFunction(() => document.querySelector('dialog[open]'));
        expect(await focused()).toBe('Search');
        expect(errors).toEqual([]);
      }, {init: hold});
    } finally { await browser.close(); }
  }, 60000);
});

describe('Back gives the focus to the opener while the browser holds it', () => {
  let dir, sites;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-held-focus-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    // A password keeps the keys of ordinary rows out of the browser's history.
    sites = [['', false], ['', true], ['static', true], ['declared', false]].map(([split, secret]) =>
      ({split, ...publishLiteral(dir, `${split || 'plain'}-${secret}`, `routes nav:
  tab home "/"${split === 'declared' ? ' split width=280 minWidth=600' : ''}:
    detail "/detail"
    sheet "/sheet" modal:
      deep "/deep"
  tab other "/other"
component App:
  state opener = "ready"
  state draft = ""
  action show(url: string):
    nav = push(nav, url)
  action leave:
    nav = back(nav)
  action switchTab(name: string):
    nav = select(nav, name)
  action change(to: string):
    opener = to
  view:
    main navigationKey=\`\${top(nav).id}\` position="relative" height=600:
${split ? '' : '      dialog aria-label="Notice":\n        text "Notice"\n'}\
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=\`\${e.id}\`${split === 'static' ? ' navigationSplit=280' : ''}:
            h1 "Home"
${split ? '            dialog aria-label="Notice":\n              text "Notice"\n            column popover="manual":\n              button "Inside" press=leave\n' : ''}\
${secret ? '            input type="password" autocomplete="new-password" aria-label="Secret"\n' : ''}\
            if opener != "removed":
              for name in ["Open", "Next", "Last"] key=name:
                column inert=(opener == "inert"):
                  button name press=show("/detail") disabled=(opener == "disabled")
            button "Sheet" press=show("/sheet")
            input aria-label="Filter" bind=draft
            button "Close" press=leave
            button "Switch" press=switchTab("other")
            button "Missing" press=switchTab("missing")
        elif e.name == "sheet":
          column navigationKey=\`\${e.id}\`:
            button "Leave sheet" press=leave
            button "Deep" press=show("/deep")
            button "Again" press=show("/deep")
        else:
          column navigationKey=\`\${e.id}\`:
            h1 \`Page \${e.name}\`
            button \`Leave \${e.name}\` press=leave
            for to in ["removed", "disabled", "inert", "ready"] key=to:
              button to press=change(to)
`, cli)}));
    for (const site of sites) expect(site.ok, JSON.stringify(site.findings)).toBe(true);
    for (const history of ['memory', 'hash']) {
      const build = Bun.spawnSync([cli, '--static-web', 'build', join(dir, 'plain-false'),
        '--out', join(dir, history), '--embed', '--history', history]);
      expect(build.exitCode, build.stderr.toString()).toBe(0);
    }
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  test('only overlays outside the pages need the focus guard', async () => {
    for (const site of sites) {
      const html = await Bun.file(join(site.out, 'index.html')).text();
      expect(html).toContain('Notice');
      expect(html.includes('inPanel')).toBe(!site.split);
    }
  });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(`${engine} Back without an earlier entry or traverseTo`, async () => {
    const browser = await suiteBrowser(engine);
    const heading = page => page.evaluate(() => document.querySelector('h1:focus')?.textContent);
    try {
      await inBrowser(browser, sites[0], 'precommit', async ({page, open, errors}) => {
        await open('/detail');
        await page.getByRole('button', {name: 'Leave detail'}).press('Enter');
        expect(await heading(page)).toBe('Home');
        expect(errors).toEqual([]);
      });
      for (const init of [() => { navigation.traverseTo = undefined; }, () => { delete window.navigation; }])
        await inBrowser(browser, sites[0], 'precommit', async ({page, open, errors}) => {
          await open('/');
          const opener = page.getByRole('button', {name: 'Open'});
          const leave = page.getByRole('button', {name: 'Leave detail'});
          // A programmatic click opens the detail without first focusing the button.
          await opener.evaluate(node => node.click());
          await leave.press('Enter');
          expect(await heading(page)).toBe('Home');
          await opener.press('Enter');
          await leave.press('Enter');
          expect(await opener.evaluate(node => node.matches(':focus'))).toBe(true);
          expect(new URL(page.url()).pathname).toBe('/');
          expect(errors).toEqual([]);
        }, {init});
    } finally { await browser.close(); }
  }, 30000);

  test('the entry selected by Back owns its focus through another history write', async () => {
    const browser = await suiteBrowser();
    try {
      await inBrowser(browser, sites[0], 'precommit', async ({page, open, errors}) => {
        await open('/');
        await page.getByRole('button', {name: 'Open'}).press('Enter');
        await page.getByRole('button', {name: 'Leave detail'}).evaluate(node => {
          node.focus();
          node.click();
          const state = navigation.currentEntry.getState();
          navigation.updateCurrentEntry({state});
          navigation.updateCurrentEntry({state});
        });
        expect(errors).toEqual([]);
        expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Open');
        await page.evaluate(() => self.arrive());
        await page.waitForURL(url => url.pathname === '/');
      }, {init: hold});
    } finally { await browser.close(); }
  });

  for (const engine of ['chromium', 'firefox', 'webkit']) for (const history of ['memory', 'hash']) {
    test(`${engine} returns to the shadow tree's opener with ${history} history`, async () => {
      const browser = await suiteBrowser(engine);
      try {
        const page = await browser.newPage();
        const url = 'https://site.example/';
        if (history === 'hash') await page.addInitScript(() => {
          delete window.navigation;
          self.returned = new Promise(done => addEventListener('hashchange', event => {
            if (new URL(event.newURL).hash === '#/') done();
          }));
        });
        await page.route(url + '**', route => route.request().url().endsWith('index.js')
          ? route.fulfill({path: join(dir, history, 'index.js')})
          : route.fulfill({contentType: 'text/html', body: '<!doctype html><div id="host"></div>'}));
        await page.goto(url);
        await page.evaluate(async () => { (await import('/index.js')).mount(document.querySelector('#host')); });
        const opener = page.getByRole('button', {name: 'Open'});
        await opener.press('Enter');
        await page.getByRole('button', {name: 'Leave detail'}).press('Enter');
        if (history === 'hash') await page.evaluate(() => self.returned);
        expect(await opener.evaluate(node => document.querySelector('#host').shadowRoot.activeElement === node)).toBe(true);
        expect(page.url()).toBe(history === 'hash' ? url + '#/' : url);
      } finally { await browser.close(); }
    }, 30000);
  }

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const site of sites) await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const button = name => page.getByRole('button', {name, exact: true});
        const focused = () => page.evaluate(() => {
          const {tagName, ariaLabel, textContent} = document.activeElement;
          return tagName === 'BODY' ? tagName : ariaLabel ?? textContent;
        });
        const show = async (opener, name) => {
          await button(opener).press('Enter');
          await button(`Leave ${name}`).waitFor();
        };
        const leave = async name => {
          await button(`Leave ${name}`).press('Enter');
          return focused();
        };
        const arrive = async () => {
          await page.evaluate(() => self.arrive());
          return focused();
        };
        const filter = page.getByRole('textbox', {name: 'Filter'});
        await open('/');
        for (const width of site.split ? [1280, 500] : [1280]) {
          await page.setViewportSize({width, height: 720});
          // Enter opens the detail again. That push replaces the Back.
          await show('Open', 'detail');
          expect(await leave('detail'), 'at once').toBe('Open');
          await page.keyboard.press('Enter');
          await button('Leave detail').waitFor();
          expect(await leave('detail'), 'after the push').toBe('Open');
          expect(await arrive()).toBe('Open');
          expect(new URL(page.url()).pathname).toBe('/');
          // The entry still belongs to the detail, but the next push comes from Home.
          await show('Open', 'detail');
          expect(await leave('detail')).toBe('Open');
          await show('Sheet', 'sheet');
          expect(await leave('sheet')).toBe('Sheet');
          expect(await arrive()).toBe('Sheet');
          // Browser Back crosses both details. An ordinary push captures a new opener.
          await show('Open', 'detail');
          await leave('detail');
          await show('Sheet', 'sheet');
          await page.goBack();
          await page.waitForURL(url => url.pathname === '/detail');
          await page.goBack();
          await page.waitForURL(url => url.pathname === '/');
          expect(await focused()).toBe('Sheet');
          await show('Last', 'detail');
          expect(await leave('detail')).toBe('Last');
          expect(await arrive()).toBe('Last');
          // A refused tab change and a Back at the root open nothing.
          for (const action of ['Close', 'Missing']) {
            await show('Open', 'detail');
            await leave('detail');
            await button(action).press('Enter');
            await page.evaluate(() => document.activeElement.blur());
            if (action === 'Missing') await arrive();
            await button('Last').evaluate(node => node.click());
            expect(await leave('detail'), action).toBe('Open');
            expect(await arrive()).toBe('Open');
          }
          // The person moves on, and then types.
          await show('Open', 'detail');
          await leave('detail');
          await filter.focus();
          // The late navigate event belongs to the child. It must not read the parent's path.
          const reads = await filter.evaluateHandle(node => {
            const get = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'dataset').get;
            let count = 0;
            Object.defineProperty(node, 'dataset', {configurable: true, get() {
              count++;
              return get.call(this);
            }});
            return () => { delete node.dataset; return count; };
          });
          expect(await arrive()).toBe('Filter');
          expect(await reads.evaluate(finish => finish())).toBe(0);
          await page.keyboard.type('x');
          expect(await filter.inputValue()).toBe('x');
          await filter.fill('');
        }
        for (const change of ['removed', 'disabled', 'inert']) {
          await show('Open', 'detail');
          await button(change).click();
          expect(await leave('detail'), change).toBe('Home');
          expect(await arrive(), change).toBe('Home');
          await show('Sheet', 'sheet');
          await show('Deep', 'deep');
          await button('ready').click();
          expect(await leave('deep')).toBe('Deep');
          expect(await arrive()).toBe('Deep');
          expect(await leave('sheet')).toBe('Sheet');
          expect(await arrive()).toBe('Sheet');
        }
        // The newly chosen opener replaces the one recorded on the first trip.
        await show('Sheet', 'sheet');
        for (const opener of ['Deep', 'Again']) {
          await show(opener, 'deep');
          expect(await leave('deep')).toBe(opener);
          expect(await arrive()).toBe(opener);
        }
        // A second Back shows Home while the first still awaits the browser.
        await show('Deep', 'deep');
        await leave('deep');
        expect(await leave('sheet')).toBe('Sheet');
        await filter.focus();
        expect(await arrive()).toBe('Filter');
        expect(await arrive()).toBe('Filter');
        // With the opener gone, the control that the person chose still counts.
        await show('Open', 'detail');
        await button('removed').click();
        await leave('detail');
        await filter.focus();
        expect(await arrive()).toBe('Filter');
        await show('Sheet', 'sheet');
        await show('Deep', 'deep');
        await button('ready').click();
        await leave('deep');
        await button('Leave sheet').focus();
        expect(await arrive()).toBe('Leave sheet');
        await leave('sheet');
        await arrive();
        // The browser refuses the Back. The page still shows the opener, which still works.
        await show('Open', 'detail');
        await leave('detail');
        await page.evaluate(() => self.refuse());
        expect(await focused()).toBe('Open');
        await page.keyboard.press('Enter');
        await button('Leave detail').waitFor();
        await leave('detail');
        expect(await arrive()).toBe('Open');
        if (site.split) {
          // A control of the list that stays beside the detail keeps the focus.
          await page.setViewportSize({width: 1280, height: 720});
          await show('Open', 'detail');
          expect(await leave('detail')).toBe('Open');
          await show('Next', 'detail');
          // The detail can take the focus a frame after it opens.
          await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
          await filter.focus();
          await filter.evaluate(node => {
            self.events = [];
            for (const type of ['blur', 'focus']) node.addEventListener(type, () => events.push(type));
          });
          await button('Close').evaluate(node => node.click());
          expect(await focused()).toBe('Filter');
          expect(await arrive()).toBe('Filter');
          expect(await page.evaluate(() => events)).toEqual([]);
          // A later push records its own opener even if the filter kept focus on return.
          await show('Last', 'detail');
          expect(await leave('detail')).toBe('Last');
          expect(await arrive()).toBe('Last');
          await show('Open', 'detail');
          await filter.focus();
          await button('Switch').evaluate(node => node.click());
          expect(new URL(page.url()).pathname).toBe('/other');
          expect(await focused()).not.toBe('Filter');
        }
        expect(errors).toEqual([]);
      }, {init: hold});
    } finally { await browser.close(); }
  }, 120000);
});

describe('Back returns to the page after a dialog or popover took the focus', () => {
  let dir, sites;
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-dialog-focus-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    // A password keeps the keys of ordinary rows out of the browser's history.
    const variants = [{}, {secret: true}, {popover: true}];
    sites = variants.map(({secret, popover}, index) => ({popover, ...publishLiteral(dir, String(index), `routes nav:
  home "/":
    product "/product"
    offers "/offers"
component App:
  action show(url: string):
    nav = push(nav, url)
  action leave:
    nav = back(nav)
${popover ? `  state saved = ""
  action save(value: string):
    saved = value` : `  action suggest:
    showModal("suggestions")
  action done:
    close("suggestions")`}
  view:
    main navigationKey=\`\${top(nav).id}\`:
      ${popover ? 'column popover="auto"' : 'dialog'} id="suggestions" aria-label="Suggestions":
        button "Offers" press=show("/offers")
        button "Leave" press=leave
${popover ? `        text "Special" role="button" press=show("/offers")
        link "Deals" href="/offers"
        input change=save aria-label="Draft"
        text saved testId="saved"
` : ''}\
        button "Done" ${popover ? 'popovertarget="suggestions" popovertargetaction="hide"' : 'press=done'}
      button "Suggest" ${popover ? 'popovertarget="suggestions"' : 'press=suggest'}
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\`:
          h1 \`Page \${e.name}\`
          button "Back" press=leave
          if e.name == "home":
            link "Sale" href="/offers"
          for name in ["Product", "Another"] key=name:
            button name press=show("/product")
${secret ? '      scroll height=80:\n        text "More" height=160\n      input type="password" autocomplete="new-password" aria-label="Secret"' : ''}
`, cli)}));
    for (const site of sites) expect(site.ok, JSON.stringify(site.findings)).toBe(true);
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const site of sites) await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
        const press = name => page.getByRole('button', {name, exact: true}).last().press('Enter');
        const at = path => page.waitForFunction(path => location.pathname === path, path);
        const focused = text => page.waitForFunction(text => document.activeElement.textContent === text, text);
        await open('/');
        await press('Product');
        await at('/product');
        await page.goBack();
        await focused('Product');
        if (site.popover) {
          await press('Suggest');
          for (const [role, name] of [['link', 'Deals'], ['button', 'Special']]) {
            const item = page.getByRole(role, {name});
            await item.press('Enter');
            await at('/offers');
            await item.evaluate(n => n.addEventListener('blur', () => n.dataset.blurred = 'yes'));
            await page.goBack();
            await at('/');
            await focused(name);
            expect(await item.getAttribute('data-blurred')).toBeNull();
          }
          await press('Offers');
          await at('/offers');
          await page.getByLabel('Draft').press('x');
          await page.goBack();
          await focused('Product');
          expect(await page.getByTestId('saved').textContent()).toBe('x');
          await page.keyboard.press('Escape');
        }
        for (const close of [true, false]) {
          await press('Suggest');
          await press('Offers');
          await at('/offers');
          await focused('Offers');
          if (close) await press('Done');
          await page.goBack();
          await at('/');
          await focused(close ? 'Product' : 'Offers');
        }
        await press('Offers');
        await at('/offers');
        await press('Leave');
        await at('/');
        await focused('Leave');
        // With no opener on the entry, only the interrupted push can supply one.
        await open('/');
        await page.evaluate(hold);
        await page.getByRole('button', {name: 'Product'}).evaluate(node => node.click());
        await at('/product');
        await press('Back');
        await focused('Page home');
        await press('Another');
        await at('/product');
        await press('Back');
        expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Another');
        await page.evaluate(() => self.arrive());
        await at('/');
        // Opening the overlay leaves the most recent page opener in place.
        await press('Suggest');
        await press('Offers');
        await at('/offers');
        await press('Done');
        await press('Back');
        expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Another');
        await page.evaluate(() => self.arrive());
        await at('/');
        // An intercepted link changes the browser entry before the app handles it.
        const sale = async () => {
          await page.getByRole('link', {name: 'Sale'}).press('Enter');
          await at('/offers');
          await press('Back');
          expect(await page.evaluate(focusedName)).toBe('Sale');
        };
        await sale();
        await press('Product');
        await press('Back');
        expect(await page.evaluate(focusedName)).toBe('Product');
        await sale();
        await page.evaluate(() => self.arrive());
        expect(await page.evaluate(focusedName)).toBe('Sale');
        expect(errors).toEqual([]);
      });
    } finally { await browser.close(); }
  }, 60000);
});

test('a search field outside the panes keeps the next key while the arriving page is not mounted', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-split-search-'));
  let browser;
  try {
    const site = publishLiteral(dir, 'search', `routes nav:
  home "/" split Home width=200 minWidth=350 render=client:
    detail "/detail" Detail render=client
component App:
  state filter = ""
  state saved = 0
  action edit(value: string):
    filter = value
  action save:
    saved = saved + 1
  action submit:
    nav = push(nav, "/detail")
  view:
    column:
      input autofocus=true value=filter input=edit submit=submit blur=save aria-label="Search"
      text \`\${saved}\` testId="saved"
      if top(nav).name == "home":
        main position="relative" height=400:
          outlet
component Home:
  view:
    text "Home"
component Detail:
  view:
    text "Detail"
`, webPublisher(process.env.EXACT_WEB_PUBLISHER), false, {client_shell: true});
    browser = await suiteBrowser('chromium');
    await inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
      await open('/');
      const search = page.getByLabel('Search');
      await search.fill('a');
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => location.pathname === '/detail');
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      await page.keyboard.type('b');
      expect(await search.inputValue()).toBe('ab');
      expect(await page.getByTestId('saved').textContent()).toBe('1');
      expect(errors).toEqual([]);
    });
  } finally {
    await browser?.close();
    rmSync(dir, {recursive: true, force: true});
  }
}, 120000);
