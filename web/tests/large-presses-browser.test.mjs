import {afterAll, beforeAll, expect, test} from 'bun:test';
import {createHash} from 'node:crypto';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {gzipSync} from 'node:zlib';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {tool} from '../../tools/browser/paths.mjs';

const root = resolve(import.meta.dir, '../..');
const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];
// What a new connection sends before it waits for the browser.
const flight = 14600;

const buttons = `component App:
  state added = 0
  state total = 0
  state done = false
  state here = true
  state draft = ""
  state saved = "none"
  state at = "none"
  action add:
    added = added + 1
  action once:
    done = true
    total = total + 10
  action leave:
    here = false
    total = total + 100
  action calm:
    total = total + 1000
  action edit(value: string):
    draft = value
  action save:
    saved = "saved " + draft
  action place(e: MouseEvent):
    at = e.offsetX.toString()
  action ask:
    showModal("question")
  view:
    column:
      dialog id="question" aria-label="Question":
        text "Sure?"
      button "Ask" press=ask testId="ask"
      button "Show" press=add testId="show" commandfor="question" command="show-modal"
      button press=add testId="add" commandfor="tip" command="toggle-popover":
        text \`Added \${added}\`
      button press=add aria-label="Outer" testId="outer":
        text "Outer"
        row role=(done ? "link" : "button") press=leave aria-label="Inner" testId="inner" width=40 height=20
      button "Tip" commandfor="tip" command="toggle-popover" testId="command"
      button "Once" press=once disabled=done testId="once"
      row inert=done:
        button "Calm" press=calm testId="calm"
      input value=draft input=edit testId="draft" aria-label="Draft"
      button "Save" press=save testId="save"
      text \`\${added} \${total} \${saved}\` testId="state"
      button press=place padding-left=40:
        text "Place" testId="place"
      text at testId="at"
      column id="tip" popover="manual" testId="tip":
        text "Tip"
      if here:
        button "Leave" press=leave testId="leave"
`;
// A page whose script addresses its nodes by their site, not by a key.
const sites = `component App:
  state draft = "kept"
  state total = 0
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action add:
    total = total + 1
  view:
    column:
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear testId="clear"
      button "Add" press=add testId="add"
      text draft testId="draft"
      text total testId="total"
`;
// The page is published without a query. With `other`, One and Two stand one place lower.
const asked = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state draft = ""
  state total = 0
  derive other = searchParam(top(nav), "other") == "yes"
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action one:
    total = total + 1
  action two:
    total = total + 10
  view:
    column:
      if other:
        button "First" press=one
      button "One" press=one testId="one"
      button "Two" press=two testId="two"
      if !other:
        button "Last" press=one
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear
      text total testId="count"
`;
// Text that compression cannot shorten to less than half.
const filler = Array.from({length: 24}, (_, i) => Array.from({length: 32}, (_, j) =>
  createHash('sha256').update(`${i}/${j}`).digest('base64url')).join(' '))
  .map(line => `      text "${line}"\n`).join('');

// The script of this page stays in the document and waits for the first input.
const deferred = buttons + '      for row in range(60) key=row:\n        button `Row ${row}` press=add testId="row"\n' + filler;

let work;
const pages = {}, browsers = {};
beforeAll(async () => {
  const exact = tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  work = mkdtempSync(join(tmpdir(), 'large-presses-'));
  const publish = (name, app) => {
    const built = Bun.spawnSync([exact, '--static-web', 'build', app, '--out', join(work, name)]);
    if (built.exitCode) throw Error(`${name}: ${built.stdout}${built.stderr}`);
    pages[name] = readFileSync(join(work, name, 'index.html'), 'utf8');
  };
  for (const [name, source] of Object.entries({
    small: buttons, large: buttons + filler, sites: sites + filler, asked: asked + filler,
    deferred,
  })) {
    const app = join(work, 'app-' + name);
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), '{"name":"Presses","app":{"name":"Presses","id":"dev.exact.presses"}}');
    writeFileSync(join(app, 'app.contract'), source);
    publish(name, app);
  }
  publish('turn', join(root, 'apps/web-fixture/turn'));
  for (const engine of engines) browsers[engine] = await suiteBrowser(engine);
}, 300000);
afterAll(async () => {
  for (const browser of Object.values(browsers)) await browser.close();
  if (work) rmSync(work, {recursive: true});
});

// Opens a page on a connection that stalls after its first flight and presses `early` in that
// time. Then the rest arrives and `late` is pressed. With `before`, an earlier visit presses
// those, and this one is its reload.
async function visit(engine, html, early, late, read, {refused = [], before, stops, query = ''} = {}) {
  const rest = Promise.withResolvers(), bytes = gzipSync(html);
  let stalls = !before;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, fetch(request) {
    if (new URL(request.url).pathname !== '/') return new Response(null, {status: 404});
    return new Response(new ReadableStream({async start(body) {
      body.enqueue(bytes.subarray(0, flight));
      if (stalls) await rest.promise;
      body.enqueue(bytes.subarray(flight));
      body.close();
    }}), {headers: {'content-type': 'text/html', 'content-encoding': 'gzip'}});
  }});
  const page = await browsers[engine].newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    if (before) {
      await page.goto(server.url.href);
      for (const id of before) await page.getByTestId(id).click();
      stalls = true;
      await page.reload({waitUntil: 'commit'});
    } else await page.goto(server.url.href + query, {waitUntil: 'commit'});
    for (const id of early) {
      if (id === 'type') await page.getByTestId('draft').pressSequentially('words');
      else await page.getByTestId(id).first().click();
    }
    expect(await page.evaluate(() => document.readyState), 'the script is still missing').toBe('loading');
    if (stops) await page.evaluate(() => stop());
    rest.resolve();
    // A visit that is stopped gets no load event.
    if (!stops) await page.waitForLoadState('load');
    const settled = async () => (await page.waitForFunction(read)).jsonValue();
    const states = [await settled()];
    for (const id of late) await page.getByTestId(id).click();
    states.push(await settled());
    expect(errors).toEqual(refused);
    return states;
  } finally {
    rest.resolve();
    await page.close();
    server.stop(true);
  }
}

// The length that the list of the turn page shows, and its counter. A list with entries gets its
// rail first and its rows in a later frame.
const shown = () => {
  const rows = document.querySelector('[data-testid=rows]');
  const card = rows.querySelector('[aria-posinset]')?.firstElementChild;
  return (card || !rows.firstElementChild?.offsetHeight) &&
    [card?.children[1].textContent, document.querySelector('[data-testid=count]').textContent];
};
const presses = ['load-64', 'more', 'increment', 'increment'];
const kept = [['65', '2'], ['66', '2']];
const count = () => document.readyState === 'complete' && document.querySelector('[data-testid=count]').textContent;
const ended = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=state]').textContent,
  document.body._log ?? null, (document.body.onclick ?? document.body.oninput) && 'a recorder'];
const values = () => ['draft', 'total'].map(id =>
  document.querySelector(`[data-testid=${id}]`).textContent);
const state = () => [document.querySelector('[data-testid=state]').textContent,
  document.querySelector('[data-testid=tip]').matches(':popover-open')];

function once(html, from, to) {
  if (html.split(from).length !== 2) throw Error('The seed needs one place: ' + from);
  return html.replace(from, found => to.replace('$&', () => found));
}
const seeds = {
  'no queue': html => once(html, "closest('[inert]'))q.push(", "closest('[inert]')&&0)q.push("),
  'only the last press': html => once(html, "closest('[inert]'))q.push(", "closest('[inert]'))q.splice(0,9,"),
  'reversed order': html => once(html, 'of log){', 'of log.reverse()){'),
  'delivered twice': html => once(html, 'n.onclick(e);', '{n.onclick(e);n.onclick(e);}'),
};

for (const engine of engines) {
  // WebKit does not paint the few words of this page before the rest arrives.
  if (engine !== 'webkit') test(`${engine}: a stalled page runs its early presses in order`, async () => {
    expect(await visit(engine, pages.turn, presses, ['more'], shown)).toEqual(kept);
    for (const [name, seed] of Object.entries(seeds)) {
      expect(await visit(engine, seed(pages.turn), presses, ['more'], shown), name).not.toEqual(kept);
    }
    // The start restores the visit from history.
    const before = ['search', 'home'];
    expect(await visit(engine, pages.turn, ['increment'], ['increment'], count, {before})).toEqual(['0', '1']);
    const fresh = once(pages.turn, '?.router)r.oninput()', '?.router)0');
    expect(await visit(engine, fresh, ['increment'], ['increment'], count, {before}), 'a restored visit')
      .toEqual(['1', '2']);
  }, 120000);

  test(`${engine}: an early press runs only what its button can still do`, async () => {
    // Once closes itself. Leave stands in a condition, so it counts only as the first press. The
    // browser opens the popover when Add is pressed.
    const early = ['leave', 'leave', 'once', 'once', 'save', 'add'];
    expect(await visit(engine, pages.large, early, ['save'], state))
      .toEqual([['1 110 saved ', true], ['1 110 saved ', true]]);
    // A script that ends before it delivers the presses drops them and leaves no recorder.
    const stopped = once(pages.large, 'function drain(refused){', 'throw Error("no start");$&');
    const none = ['0 0 none', null, null];
    expect((await visit(engine, stopped, ['add'], [], ended, {refused: ['no start']}))[0]).toEqual(none);
    const left = once(stopped, "addEventListener('readystatechange'", "addEventListener('never'");
    expect((await visit(engine, left, ['add'], [], ended, {refused: ['no start']}))[0], 'a recorder that stays').not.toEqual(none);
    // A visit that is stopped never gets the script. WebKit reports no end of such a document.
    if (engine !== 'webkit') {
      expect((await visit(engine, pages.large, ['add'], [], ended, {stops: true}))[0]).toEqual(none);
      const parsed = once(pages.large, "addEventListener('readystatechange'", "addEventListener('never'");
      expect((await visit(engine, parsed, ['add'], [], ended, {stops: true}))[0], 'a recorder after a stop').not.toEqual(none);
    }
    // Ask runs a command, so it waits and opens no dialog. The browser opens Show's dialog, and
    // the presses before it still count.
    expect((await visit(engine, pages.large, ['ask', 'add', 'show'], [], state))[0][0]).toBe('2 0 none');
    // Once makes the row around Calm inert.
    expect((await visit(engine, pages.large, ['calm', 'once', 'calm'], [], state))[0][0]).toBe('0 1010 none');
    const awake = once(pages.large, ':not([inert],[inert] *)', '');
    expect((await visit(engine, awake, ['calm', 'once', 'calm'], [], state))[0][0], 'an inert button').toBe('0 2010 none');
    // A press on a control inside a button is not the button's.
    expect((await visit(engine, pages.large, ['inner', 'outer'], [], state))[0][0]).toBe('1 0 none');
    // An edit ends the queue, whether the press comes before it or after it.
    const edited = [['0 0 none', false], ['0 0 saved words', false]];
    expect(await visit(engine, pages.large, ['add', 'type', 'add'], ['save'], state)).toEqual(edited);
    const endless = once(pages.large, '()=>{q.off=1;r.onclick=r.oninput=null;}', '()=>{}');
    expect(await visit(engine, endless, ['add', 'type', 'add'], ['save'], state), 'a queue beside edits')
      .not.toEqual(edited);
    expect(pages.deferred).toContain('function _boot(');
    expect(await visit(engine, pages.deferred, early, ['add'], state))
      .toEqual([['1 110 saved ', true], ['2 110 saved ', false]]);
    expect(await visit(engine, pages.deferred, [], ['add', 'add'], state))
      .toEqual([['0 0 none', false], ['2 0 none', false]]);
    expect((await visit(engine, pages.deferred, [], [], ended))[0]).toEqual(none);
    // The start gives the element of Two to One.
    const query = '?other=yes';
    expect((await visit(engine, pages.asked, ['two'], [], count, {query}))[0]).toBe('0');
    const reused = once(pages.asked, '&&at===site(k)', '');
    expect((await visit(engine, reused, ['two'], [], count, {query}))[0], 'another button').toBe('1');
    expect((await visit(engine, pages.asked, ['two'], [], count))[0]).toBe('10');
    // Tip has no action, so the press on the row is the first that runs. After it, a row can
    // stand for another item.
    expect((await visit(engine, pages.deferred, ['command', 'row'], [], state))[0][0]).toBe('1 0 none');
    expect((await visit(engine, pages.deferred, ['row', 'row', 'add'], [], state))[0][0]).toBe('2 0 none');
    expect((await visit(engine, once(pages.deferred, 'ran=1;', ''), ['row', 'row', 'add'], [], state))[0][0], 'a row after a press')
      .toBe('3 0 none');
    // Clear changes the text that a field shows.
    expect(await visit(engine, pages.sites, ['clear', 'add', 'add'], ['clear'], values))
      .toEqual([['', '2'], ['', '2']]);
    // An action reads where its button was pressed, although the text in the button took the press.
    const at = () => document.querySelector('[data-testid=at]').textContent;
    const [, place] = await visit(engine, pages.large, [], ['place'], at);
    expect((await visit(engine, pages.large, ['place'], [], at))[0]).toBe(place);
    expect((await visit(engine, once(pages.large, 'r.onclick=e=>{if(e.detail)', 'r.onclick=e=>{if(false)'), ['place'], [], at))[0], 'a late position')
      .not.toBe(place);
    const again = html => once(html, 'n.onclick(e);', 'n.click();');
    expect((await visit(engine, again(pages.large), ['add'], [], state))[0], 'a second click')
      .not.toEqual(['1 0 none', true]);
  }, 60000);
}

test('a page of one flight keeps no presses', () => {
  expect(gzipSync(pages.small).length).toBeLessThan(flight);
  expect(pages.small).not.toContain('_log');
  expect(pages.large).toContain('_log');
  expect(pages.sites).toContain('data-x=');
});
