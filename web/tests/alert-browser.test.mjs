import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const alert = (id, rows, label = '"Remove this person?"') => `
      button "${id}" testId="open-${id}" commandfor="${id}" command="show-modal"
      dialog id="${id}" testId="${id}" role="alertdialog"${label ? ` aria-label=${label}` : ''}:
${rows.map(row => `        ${row}\n`).join('')}        text "They can no longer open it."
        button "Remove" press=rename commandfor="${id}" command="close" testId="remove-${id}"
        button "Cancel" commandfor="${id}" command="close"`;
const source = `type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state who = "Robin"
  state cancels = 0
  state draft = ""
  state suppress = false
  state busy = true
  action abandon:
    cancels = cancels + 1
  action rename:
    who = "Sam"
  action ask:
    busy = !busy
    showModal("busy")
  view:
    column accent-color="#245683":${alert('plain', [])}${alert('live', [], '`Remove ${who}?`')}${alert('titled', ['h2 "Remove?"'])}${
  alert('elsewhere', ['if page.platform == "ios":', '  h2 "Remove?"'])}${
  alert('styled', []).replace('role=', 'background-color="#102030" padding=7 role=')}${
  alert('named', ['text "Remove?" id="name"'], '').replace('id="named"', 'id="named" aria-labelledby="name"')}
      button "Delete…" commandfor="delete" command="show-modal"
      dialog id="delete" role="alertdialog" aria-label="Delete Folder":
        text "This will delete the folder and its contents."
        button "Cancel" commandfor="delete" command="close"
        button "Delete" -exact-return-presses="default" commandfor="delete" command="close" press=rename destructive=true
        button "Delete including all shared files" commandfor="delete" command="close" press=rename destructive=true
      button "Choices" commandfor="choose" command="show-modal"
      dialog id="choose" role="alertdialog" aria-label="Choose":
        button "One" commandfor="choose" command="close" press=rename
        button "Two" commandfor="choose" command="close" press=abandon
      button "Paint" commandfor="paint" command="show-modal"
      dialog id="paint" role="alertdialog" aria-label="Remove?":
        ::backdrop:
          background-color="#112233"
        text "Remove?" role="heading"
        button "Keep" commandfor="paint" command="close"
        button "Remove" commandfor="paint" command="close" press=rename destructive=true color="#123456" background-color="#abcdef" min-height=53
      button "sheet" testId="open-sheet" commandfor="sheet" command="show-modal"
      dialog id="sheet" testId="sheet" aria-label="Details":
        text "Details"
        button "Close" commandfor="sheet" command="close"
      button "Rename" testId="open" commandfor="edit" command="show-modal"
      dialog id="edit" role="alertdialog" aria-label="Rename":
        input aria-label="Name"
        button "Save" press=rename commandfor="edit" command="close"
        button "Keep name" press=abandon -exact-button-role="cancel" commandfor="edit" command="close"
      text cancels.toString() testId="cancels"
      text who testId="who"
      button "Prompt" commandfor="prompt" command="show-modal"
      dialog id="prompt" role="alertdialog" aria-label="Enter a name":
        input aria-label="Name" bind=draft
        button "Cancel" commandfor="prompt" command="close"
        if draft == "":
          button "Save" -exact-return-presses="default" press=rename commandfor="prompt" command="close" disabled=true
        else:
          button "Save name" -exact-return-presses="default" press=rename commandfor="prompt" command="close"
      button "Search" commandfor="search" command="show-modal"
      dialog id="search" role="alertdialog" aria-label="Search":
        input aria-label="Query" submit=abandon
        button "Find" -exact-return-presses="default" press=rename commandfor="search" command="close"
        button "Cancel" commandfor="search" command="close"
      button "Busy" commandfor="busy" command="show-modal"
      button "Check" press=ask
      dialog id="busy" role="alertdialog" aria-label="Save changes?":
        text "Waiting for a connection."
        button "Cancel" commandfor="busy" command="close"
        button "Save" disabled=busy -exact-return-presses="default" press=rename commandfor="busy" command="close"
      button "Suppress" commandfor="suppress" command="show-modal"
      dialog id="suppress" role="alertdialog" aria-label="Rename?":
        text "The link will change."
        input type="checkbox" bind=suppress aria-label="Do not ask again"
        button "Cancel" commandfor="suppress" command="close"
        button "Rename" -exact-return-presses="default" press=rename commandfor="suppress" command="close"
      button "Account" commandfor="account" command="show-modal"
      dialog id="account" role="alertdialog" aria-label="Choose account":
        input autocomplete="username" aria-label="User"
        button "Cancel" commandfor="account" command="close"
        button "Next" -exact-return-presses="default" press=rename commandfor="account" command="close"
      input type="password" autocomplete="current-password" aria-label="Password" submit=abandon
`;

const dir = mkdtempSync(join(tmpdir(), 'exact-alert-'));
let server;
function publish(name, code, userInterfaceStyle) {
  writeFileSync(join(dir, 'app.json'), JSON.stringify({
    app: {id: 'dev.exact.test.alert', name: 'Alert'}, host: {web: {}}, userInterfaceStyle,
  }));
  writeFileSync(join(dir, 'app.contract'), code);
  const args = ['--static-web', 'build', dir, '--out', join(dir, name)];
  if (name === 'site--dev') args.push('--dev');
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), ...args], {cwd: root});
  expect(built.exitCode, built.stdout.toString()).toBe(0);
}
beforeAll(() => {
  publish('site', source);
  publish('site--dev', source);
  const confirm = `    column:
      button "Open" commandfor="ask" command="show-modal"
      dialog id="ask" role="alertdialog" aria-label="Delete?":
        text "This cannot be undone."
        button "Cancel" commandfor="ask" command="close"
        button "Delete" destructive=true press=remove commandfor="ask" command="close"
`;
  const app = `component App:
  state deleted = false
  action remove:
    deleted = true
`;
  publish('fixed', app + '  view:\n' + confirm, 'light');
  const siblings = confirm.replace('column:', 'column color-scheme="dark":')
    + confirm.replaceAll('ask', 'other').replace('Open', 'Alternate');
  publish('parent', app + '  view:\n    column:\n' + siblings.replace(/^ /gm, '   '));
  publish('slot', app + '  view:\n    column:\n' + confirm.replace('column:', 'Frame():').replace(/^ /gm, '   ') + `
      Frame():
        text "Other"
component Frame:
  slot
  view:
    column color-scheme="dark":
      children
`);
  publish('choice', app + `  action dark:
    setScheme("dark")
  view:
` + confirm + '      button "Dark" press=dark\n');
  server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
    const {pathname} = new URL(request.url);
    const file = Bun.file(join(dir, pathname.endsWith('/') ? pathname + 'index.html' : pathname));
    return new Response(...await file.exists() ? [file] : [null, {status: 404}]);
  }});
}, 60000);
afterAll(() => {
  server?.stop(true);
  rmSync(dir, {recursive: true, force: true});
});

const look = (page, id) => page.getByTestId(id).evaluate(node => {
  const {paddingTop, borderTopWidth, backgroundColor} = getComputedStyle(node);
  return [paddingTop, borderTopWidth, backgroundColor, node.querySelector('button').offsetHeight >= 44];
});
const question = (page, id) => page.getByTestId(id).evaluate(node => getComputedStyle(node, '::before').content);

const engines = (process.env.EXACT_DIALOG_ENGINES ?? 'chromium,firefox').split(',');
for (const engine of engines) for (const mode of ['', '--dev']) {
  test(`${engine}${mode}: an alert shows its aria-label unless it has a heading`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site${mode}/`);
    const seen = {};
    for (const id of ['plain', 'live', 'titled', 'elsewhere', 'styled', 'named', 'sheet']) {
      await page.getByTestId('open-' + id).click();
      seen[id] = await question(page, id);
      if (id === 'plain') {
        expect(await look(page, id)).toEqual(['20px', '1px', 'rgb(255, 255, 255)', true]);
        const buttons = await page.getByTestId(id).evaluate(node => {
          const button = node.querySelector('button');
          return ['7px', ''].map(padding => {
            node.style.padding = padding;
            return button.offsetHeight >= 44;
          });
        });
        expect(buttons).toEqual([false, true]);
      }
      if (id === 'styled') expect(await look(page, id)).toEqual(['7px', '3px', 'rgb(16, 32, 48)', false]);
      if (id === 'live') {
        await page.getByTestId('remove-live').click();
        await page.getByTestId('open-live').click();
        seen.renamed = await question(page, id);
      }
      await page.getByTestId(id).evaluate(node => node.close());
    }
    expect(seen).toEqual({
      plain: '"Remove this person?" / ""', live: '"Remove Robin?" / ""', renamed: '"Remove Sam?" / ""', titled: 'none',
      elsewhere: '"Remove this person?" / ""',
      styled: '"Remove this person?" / ""', named: 'none', sheet: 'none',
    });
    await page.close();
  }, 60000);
}

test('a prompt counts its Cancel button and Escape once each', async () => {
  const page = await (await suiteBrowser('chromium')).newPage();
  await page.goto(`http://127.0.0.1:${server.port}/site/`);
  const dialog = page.locator('#edit');
  for (const [choice, count] of [['Keep name', '1'], ['Escape', '2'], ['Save', '2'], ['close', '2']]) {
    await page.getByTestId('open').click();
    if (choice === 'Escape') await page.keyboard.press(choice);
    else if (choice === 'close') await dialog.evaluate(node => node.close());
    else await dialog.getByRole('button', {name: choice}).click();
    await dialog.waitFor({state: 'hidden'});
    expect(await page.getByTestId('cancels').textContent()).toBe(count);
  }
  await page.close();
});

test('a screen reader hears the question as the name of the alert and not again in it', async () => {
  const browser = await suiteBrowser('chromium');
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.port}/site/`);
  await page.getByTestId('open-plain').click();
  const cdp = await page.context().newCDPSession(page);
  const {nodes} = await cdp.send('Accessibility.getFullAXTree');
  const heard = nodes.filter(node => !node.ignored && node.name?.value.includes('Remove this person?'));
  expect(heard.map(node => node.role.value)).toEqual(['alertdialog']);
  await page.close();
}, 30000);

for (const engine of engines) {
  test(`${engine}: showModal keeps the preferred action across disabled and enabled openings`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site/`);
    const open = page.getByRole('button', {name: 'Check'});
    const dialog = page.locator('#busy');
    for (const enabled of [true, false, true]) {
      await open.click();
      expect(await dialog.evaluate(d => d === document.activeElement ? 'dialog' : document.activeElement.textContent))
        .toBe(enabled ? 'Save' : 'dialog');
      await page.keyboard.press('Enter');
      expect(await dialog.isVisible()).toBe(!enabled);
      if (!enabled) await page.keyboard.press('Escape');
    }
    await page.close();
  });

  test(`${engine}: a username paired with an outside password still presses the prompt default`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site/`);
    await page.getByRole('button', {name: 'Account'}).click();
    expect(await page.getByLabel('User').evaluate(e => !!e.form && !e.closest('form'))).toBe(true);
    await page.keyboard.press('Enter');
    expect(await page.getByTestId('who').textContent()).toBe('Sam');
    expect(await page.getByTestId('cancels').textContent()).toBe('0');
    await page.close();
  });

  test(`${engine}: a disabled default leaves Return to the focused button`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site/`);
    await page.getByRole('button', {name: 'Busy'}).click();
    const cancel = page.getByRole('button', {name: 'Cancel'});
    expect(await page.locator('#busy').evaluate(d => d === document.activeElement)).toBe(true);
    await page.keyboard.press('Enter');
    expect(await cancel.isVisible()).toBe(true);
    await cancel.focus();
    await page.keyboard.press('Enter');
    expect(await cancel.isVisible()).toBe(false);
    await page.close();
  });

  test(`${engine}: a cancelled opening releases autofocus before a suppression alert reopens`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site/`);
    const open = page.getByRole('button', {name: 'Suppress'});
    const dialog = page.locator('#suppress');
    await dialog.evaluate(d => d.addEventListener('beforetoggle', e => e.preventDefault(), {once: true}));
    await open.click();
    expect(await dialog.isVisible()).toBe(false);
    await dialog.locator('[autofocus]').waitFor({state: 'detached', timeout: 2000});
    await open.click();
    expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Rename');
    await page.keyboard.press('Enter');
    expect(await page.getByTestId('who').textContent()).toBe('Sam');
    await page.close();
  });

  test(`${engine}: the card and destructive ink follow the app over the system`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    const schemes = {};
    for (const [site, system] of [['fixed', 'dark'], ['choice', 'light'], ['parent', 'light'], ['slot', 'light']]) {
      await page.emulateMedia({colorScheme: system});
      await page.goto(`http://127.0.0.1:${server.port}/${site}/`);
      if (site === 'choice') await page.getByRole('button', {name: 'Dark'}).click();
      await page.getByRole('button', {name: 'Open'}).click();
      schemes[site] = await page.locator('dialog, [data-destructive]').evaluateAll(
        nodes => nodes.map(node => getComputedStyle(node).colorScheme));
    }
    expect(schemes).toEqual({
      fixed: ['light', 'light'], choice: ['dark', 'dark'], parent: ['dark', 'dark', 'light dark', 'light dark'],
      slot: ['dark', 'dark'],
    });
    await page.close();
  });

  test(`${engine}: a three-action alert stacks full-width targets and keeps destructive text legible`, async () => {
    const page = await (await suiteBrowser(engine)).newPage({viewport: {width: 320, height: 568}});
    await page.goto(`http://127.0.0.1:${server.port}/site/`);
    await page.getByRole('button', {name: 'Delete…'}).click();
    const dialog = page.getByRole('alertdialog', {name: 'Delete Folder'});
    expect(await page.locator('body').evaluate(b => getComputedStyle(b).colorScheme)).toBe('normal');
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({colorScheme});
      const result = await dialog.evaluate(d => {
        const paint = document.createElement('canvas').getContext('2d');
        function pixel(color) {
          paint.fillStyle = color;
          paint.fillRect(0, 0, 1, 1);
          return paint.getImageData(0, 0, 1, 1).data;
        }
        function luminance(rgb) {
          const [r, g, b] = Array.from(rgb, v => v / 255).map(v =>
            v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        }
        const surface = getComputedStyle(d).backgroundColor;
        const dark = luminance(pixel(surface)) < 0.5;
        const box = d.getBoundingClientRect();
        const buttons = [...d.querySelectorAll('button')].map(b => {
          const {backgroundColor, color} = getComputedStyle(b);
          pixel(surface);
          const fill = luminance(pixel(backgroundColor));
          const rgb = pixel(color);
          const ink = luminance(rgb);
          const rect = b.getBoundingClientRect();
          return {
            label: b.textContent, top: rect.top, bottom: rect.bottom, width: rect.width,
            fits: rect.height >= 44 && b.scrollWidth <= b.clientWidth,
            red: rgb[0] > rgb[1] && rgb[0] > rgb[2],
            contrast: (Math.max(ink, fill) + .05) / (Math.min(ink, fill) + .05),
          };
        });
        return {buttons, dark, modal: d.matches(':modal'), fits: d.scrollWidth <= d.clientWidth,
          centered: Math.abs(box.left * 2 + box.width - innerWidth) < 2 && Math.abs(box.top * 2 + box.height - innerHeight) < 2,
          dim: getComputedStyle(d, '::backdrop').backgroundColor};
      });
      expect(result.dark).toBe(colorScheme === 'dark');
      expect(result.centered && result.modal && result.fits).toBe(true);
      expect(result.dim).toBe('rgba(0, 0, 0, 0.4)');
      const {buttons} = result;
      expect(buttons.map(b => b.label)).toEqual(['Cancel', 'Delete', 'Delete including all shared files']);
      expect(buttons.map(b => b.red)).toEqual([false, true, true]);
      for (const [i, b] of buttons.entries()) {
        expect(b.fits).toBe(true);
        expect(b.contrast).toBeGreaterThanOrEqual(4.5);
        expect(b.width).toBe(buttons[0].width);
        if (i) expect(b.top).toBeGreaterThanOrEqual(buttons[i - 1].bottom);
      }
    }
    const preferred = dialog.getByRole('button', {name: 'Delete', exact: true});
    expect(await preferred.evaluate(b => [document.activeElement === b, getComputedStyle(b).fontWeight,
      getComputedStyle(b).borderTopColor])).toEqual([true, '700', 'rgb(36, 86, 131)']);
    await page.keyboard.press('Enter');
    await dialog.waitFor({state: 'hidden'});
    expect(await page.getByTestId('who').textContent()).toBe('Sam');
    await page.getByRole('button', {name: 'Choices'}).click();
    expect(await page.locator('#choose').evaluate(d => {
      const [first, second] = d.querySelectorAll('button');
      return first.offsetTop === second.offsetTop;
    })).toBe(true);
    await page.keyboard.press('Escape');
    await page.getByRole('button', {name: 'Paint'}).click();
    expect(await page.locator('#paint').evaluate(d => {
      const b = getComputedStyle(d.querySelector('button:last-child'));
      return [getComputedStyle(d, '::before').content, getComputedStyle(d, '::backdrop').backgroundColor,
        b.color, b.backgroundColor, b.minHeight];
    })).toEqual(['none', 'rgb(17, 34, 51)', 'rgb(18, 52, 86)', 'rgb(171, 205, 239)', '53px']);
    await page.close();
  });
}

for (const engine of engines) for (const mode of engine === 'chromium' ? ['', '--dev'] : ['']) {
  test(`${engine}${mode}: Return presses the enabled default unless the field submits`, async () => {
    const page = await (await suiteBrowser(engine)).newPage();
    await page.goto(`http://127.0.0.1:${server.port}/site${mode}/`);
    await page.getByRole('button', {name: 'Prompt'}).click();
    const field = page.getByRole('alertdialog').getByRole('textbox');
    await page.keyboard.press('Enter');
    expect(await field.isVisible()).toBe(true);
    await field.fill('Sam');
    await field.dispatchEvent('keydown', {key: 'Enter', isComposing: true});
    expect(await field.isVisible()).toBe(true);
    await page.keyboard.press('Enter');
    await field.waitFor({state: 'hidden'});
    expect(await page.getByTestId('who').textContent()).toBe('Sam');
    await page.getByRole('button', {name: 'Search'}).click();
    await page.keyboard.press('Enter');
    expect(await field.isVisible()).toBe(true);
    expect(await page.getByTestId('cancels').textContent()).toBe('1');
    await page.close();
  });
}
