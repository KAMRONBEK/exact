import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

// The page and the keys of the Linux and Windows hosts.
const desktop = name => readFileSync(join(import.meta.dir, '../../../host/linux/tests/desktop', name), 'utf8');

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
const mountedReferences = readFileSync(new URL('../../../apps/hello/app.json', import.meta.url), 'utf8')
  .replace('{', '{"web_mounted_references": true,');
const pageList = `component App:
  view:
    column role="listbox":
      text "Bird" role="option"
      text "Cat" role="option"
      text "Xylophone" role="option"
`;

export function registerGroupKeys(published, publishPage) {
  for (const engine of ['chromium', 'firefox', 'webkit']) {
    published(`${engine} group keys pass over the items that are off`, 'items-' + engine, desktop('items.contract'), '/', async page => {
      await page.getByRole('button', {name: 'Before'}).focus();
      for (const [keys, label, text] of JSON.parse(desktop('items.json'))) {
        // On a Mac, WebKit gives Tab to text fields alone and Option-Tab to every control.
        const tab = engine === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab';
        const press = () => page.keyboard.press(keys.replace('shift', 'Shift').replace('Tab', tab));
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
}
