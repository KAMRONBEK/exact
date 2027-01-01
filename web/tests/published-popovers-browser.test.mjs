import {expect, test} from 'bun:test';
import {press, publishedPages} from './support/published-pages.mjs';

const {published, holdScripts, publish, newPage} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

const earlyMenu = `component App:
  state log = ""
  action toggled(e: ToggleEvent):
    log = \`\${log}[\${e.oldState}-\${e.newState}]\`
  view:
    column:
      text log testId="log"
      button "Menu" popovertarget="menu"
      column id="menu" popover="auto" toggle=toggled:
        if log != "":
          text "Item" testId="item"`;

async function openBeforeScript(page) {
  await page.addInitScript(() => {
    globalThis.heard = [];
    addEventListener('toggle', e => heard.push(e.newState), true);
  });
  const start = holdScripts();
  try {
    await page.reload({waitUntil: 'commit'});
    await press(page, 'Menu');
    await page.waitForFunction(() => heard.length);
  } finally {
    start();
  }
  await page.waitForLoadState();
  await page.getByTestId('item').waitFor();
  expect(await page.evaluate(() => heard)).toEqual(['open']);
  expect(await page.getByTestId('log').textContent()).toBe('[closed-open]');
}

published('a popover opened before startup tells its app once and ignores a repeated toggle for that opening',
  'early-popover', earlyMenu, '/', async page => {
    await openBeforeScript(page);
    await page.evaluate(() => document.querySelector('[popover]').dispatchEvent(
      new ToggleEvent('toggle', {oldState: 'closed', newState: 'open'})));
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => heard.length === 3);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open][open-closed]');
  });

published('a popover opened in the task that starts the page tells its app once',
  'same-task-popover', earlyMenu, '/', async page => {
    await page.addInitScript(() => {
      globalThis.heard = [];
      addEventListener('toggle', e => heard.push(document.querySelector('[data-testid=log]').textContent), true);
      // The parser delivers these records just before it runs the script that it inserted.
      new MutationObserver((records, observer) => {
        const menu = document.querySelector('[popover]');
        if (!menu || !records.some(r => [...r.addedNodes].some(n => n.localName === 'script'))) return;
        observer.disconnect();
        menu.showPopover();
      }).observe(document, {childList: true, subtree: true});
    });
    const start = holdScripts();
    try {
      await page.reload({waitUntil: 'commit'});
      await page.locator('[popover]').waitFor({state: 'attached'});
    } finally {
      start();
    }
    await page.waitForFunction(() => heard.length);
    // The app had the opening before the browser's own event came.
    expect(await page.evaluate(() => heard)).toEqual(['[closed-open]']);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open]');
  });

published('a popover moved after startup tells its app when it opens again',
  'moved-popover', earlyMenu, '/', async page => {
    await openBeforeScript(page);
    // Moving the element closes it without sending a toggle event.
    await page.evaluate(() => {
      const menu = document.querySelector('[popover]');
      menu.parentNode.insertBefore(menu, menu.nextSibling);
    });
    await press(page, 'Menu');
    await page.waitForFunction(() => heard.length === 2);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open][closed-open]');
  });

published('each row of a component with a drawing opens its own popover',
  'popover-rows', `component App:
  view:
    column:
      for name in ["First", "Second"] key=name:
        Tip(name=name, size=4)
      for name in ["Third"] key=name:
        Tip(name=name, size=8)
component Tip(name: string, size: number):
  state n = 0
  action more:
    n = n + 1
  view:
    column:
      button name popovertarget="tip"
      svg width=20 height=20 viewBox="0 0 20 20" aria-hidden=true:
        circle cx=10 cy=10 r=size + n
      column id="tip" popover="auto" testId="tip":
        button "More" press=more
        text \`\${name} \${n}\` testId="count"
`, '/', async page => {
    const seen = () => page.evaluate(() => ({
      open: [...document.querySelectorAll('[data-testid=tip]')].map(tip => tip.matches(':popover-open')),
      text: [...document.querySelectorAll('[data-testid=count]')].map(count => count.textContent),
      radius: [...document.querySelectorAll('circle')].map(shape => shape.getBoundingClientRect().width / 2),
    }));
    expect(await seen()).toEqual(
      {open: [false, false, false], text: ['First 0', 'Second 0', 'Third 0'], radius: [4, 4, 8]});
    await press(page, 'Third');
    await press(page, 'More');
    expect(await seen()).toEqual(
      {open: [false, false, true], text: ['First 0', 'Second 0', 'Third 1'], radius: [4, 4, 9]});
    await page.keyboard.press('Escape');
    await press(page, 'Second');
    await press(page, 'More');
    expect(await seen()).toEqual(
      {open: [false, true, false], text: ['First 0', 'Second 1', 'Third 1'], radius: [4, 5, 9]});
  }, [], {'app.json': JSON.stringify({app: {id: 'dev.exact.popovers', name: 'Popovers'}, web_mounted_references: true})});

function controls(shared, target) {
  const inside = target === 'inside';
  const calls = ['one', 'two', 'three', 'four'];
  const suffix = name => shared ? '' : name;
  const body = name => `component Wrapper${suffix(name)}(value: string):
  view:
    row:
      Item${suffix(name)}(name=value)
component Item${suffix(name)}(name: string):
  state count = 0
  derive panel = \`menu-\${name}\`
  action open:
    count = count + 1
    showPopover(panel, source=\`source-\${name}\`)
  action close:
    hidePopover(panel)
  view:
    column gap=8:
      text \`\${name} \${count}\` color="#123456" testId=\`count-\${name}\`
      button "Open" id=\`source-\${name}\` testId=\`open-\${name}\` ${inside ? 'press=open' : target} appearance="none"
      button "Close" testId=\`close-\${name}\` press=close appearance="none"${inside ? `
      column id=\`menu-\${name}\` popover="manual":
        text name` : ''}`;
  return `component App:
  view:
    column:
${calls.map(name => `      Wrapper${suffix(name)}(value="${name}")`).join('\n')}
${inside ? '' : calls.map(name => `      column id="menu-${name}" popover="manual":
        text "${name}"`).join('\n')}
${(shared ? ['one'] : calls).map(body).join('\n')}`;
}

for (const target of ['inside', 'press=open', 'popovertarget=panel', 'commandfor=panel command="show-popover"']) {
  test(`shared popover controls match their copies with ${target}`, async () => {
    const run = async shared => {
      const {site} = publish(`panels-${shared}`, controls(shared, target));
      const page = await newPage();
      const errors = [];
      page.on('pageerror', e => errors.push(e.message));
      try {
        const html = await Bun.file(site + '/index.html').text();
        expect(/function _c\d+\(/.test(html)).toBe(shared);
        await page.setContent(html);
        const state = () => page.evaluate(() => [...document.querySelectorAll('[data-testid],[popover]')].map(node => {
          const {x, y, width, height} = node.getBoundingClientRect();
          const {color, display, fontSize} = getComputedStyle(node);
          return [node.textContent, x, y, width, height, color, display, fontSize,
            node === document.activeElement, node.matches(':popover-open')];
        }));
        const states = [await state()];
        for (const [button, panels] of [['open-two', ['menu-two']], ['open-one', ['menu-one', 'menu-two']],
          ['close-two', ['menu-one']], ['close-one', []]]) {
          const control = page.getByTestId(button);
          await control.focus();
          await control.press('Enter');
          await page.waitForFunction(ids =>
            [...document.querySelectorAll(':popover-open')].map(n => n.id).join() === ids.join(), panels,
            {timeout: 5000});
          states.push(await state());
        }
        expect(errors).toEqual([]);
        return states;
      } finally {
        await page.close();
      }
    };
    expect(await run(true)).toEqual(await run(false));
  }, 60000);
}
