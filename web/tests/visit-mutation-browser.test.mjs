import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {exerciseSource} from './support/exercise-source.mjs';

const editor = name => readFileSync(new URL(`../../contract/cli/tests/it/child_state_lifetime/${name}-editor.contract`, import.meta.url), 'utf8');
const visits = editor('visit'), tabs = editor('tab');

async function save(page, id, previous = '|') {
  const sent = Promise.withResolvers();
  await page.route('https://save.example/' + id, route => { sent.resolve(route); }, {times:1});
  await page.getByTestId(id).click();
  expect(await page.getByTestId('status-' + id).textContent()).toBe('true|false|' + previous);
  return sent.promise;
}

const shows = (page, id, text) => page.locator(`[data-testid="status-${id}"]:text-is("${text}")`)
  .waitFor({state:'attached'});

for (const [place, source] of Object.entries({
  'an outlet': visits,
  'a stack loop': editor('stack'),
  'a tab panel': tabs,
})) test(`a visit in ${place} receives only its own save`, async () => {
  await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
    await page.goto('https://app.test/');
    await click('First');
    const first = await save(page, 'one');
    await click('Second');
    await shows(page, 'two', 'false|false||');
    const old = await save(page, 'two');
    await click('Close');
    await click('Second');
    await shows(page, 'two', 'false|false||');
    await old.fulfill({json:'old'});
    await first.fulfill({json:'first'});
    await shows(page, 'two', 'false|false||');
    const current = await save(page, 'two');
    await current.fulfill({status:500});
    await shows(page, 'two', 'false|true||retry');
    await click('Close');
    await shows(page, 'one', 'false|false|first|one');
  });
}, 30000);

test('a hidden tab panel receives its own save', async () => {
  await exerciseSource(tabs, [[], ['--dev']], async (page, {click}) => {
    await page.goto('https://app.test/');
    await page.getByTestId('tab-draft').click();
    const draft = await save(page, 'draft');
    await page.getByTestId('tab-home').click();
    await click('First');
    await draft.fulfill({json:'kept'});
    await shows(page, 'draft', 'false|false|kept|draft');
    expect(await page.getByTestId('status-draft').isVisible()).toBe(false);
    await shows(page, 'one', 'false|false||');
  });
}, 30000);

const rows = editor('row');

test('concurrent row saves follow their keys', async () => {
  await exerciseSource(rows, [[], ['--dev']], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    const first = await save(page, 'one');
    await show('false|false||');
    const second = await save(page, 'two');
    await second.fulfill({json:'B'});
    await show('false|false|B|two');
    await first.fulfill({json:'A'});
    await show('false|false|A|one');
    const old = await save(page, 'two', 'B|two');
    await click('Toggle');
    await click('Toggle');
    await show('false|false||');
    await old.fulfill({status:500});
    await (await save(page, 'two')).fulfill({json:'new'});
    await show('false|false|new|two');
    await show('false|false|A|one');
  });
}, 30000);

test('retired row writes count until delivery', async () => {
  await exerciseSource(rows, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const press = id => document.querySelector('[data-testid=' + id + ']').click();
      const toggle = () => document.querySelector('button').click();
      for (let i = 0; i < 64; i++) {
        press('two');
        toggle();
        toggle();
      }
      press('one');
      const limit = exact.verdict;
      const targets = document.body.sessionHost.frame().requests.map(r => r.target);
      const reply = exact.deliver(exact.capabilities[0], {status:200, body:'"old"'});
      press('one');
      return [limit, reply, exact.verdict, exact.work.length, exact.cancelled, [...new Set(targets)]];
    })).toEqual(['CommitRefused', 'Accepted', 'Accepted', 65, [], ['saved#1']]);
  });
}, 30000);

test('a pending row save can be cleared in a pruned release page', async () => {
  // Enough rows select the release runtime without the parts that serve resources.
  const large = rows.replace('  action commit:', '  action clear:\n    saved = none\n  action commit:')
    .replace('component Editor', '      text "Row"\n'.repeat(48) + 'component Editor')
    + '      button "Clear" press=clear testId=`clear-${id}`\n';
  await exerciseSource(large, [[], ['--dev']], async (page, {show}) => {
    await page.goto('https://app.test/');
    const old = await save(page, 'two');
    await page.getByTestId('clear-two').click();
    expect(await page.getByTestId('status-two').textContent()).toBe('false|false||');
    await (await save(page, 'two')).fulfill({json:'new'});
    await show('false|false|new|two');
    await old.abort();
  });
}, 30000);

test('a login change clears the save of each row', async () => {
  const manifest = JSON.parse(readFileSync(new URL('auth-cookie/app.json', import.meta.url), 'utf8'));
  const account = `type Account = { state: string, subject: string, error: string }
type Outcome = { ok: bool, code: string, message: string, retryable: bool }
` + rows.replace('  state both = true', `  state both = true
  resource account = exactAccount() as shape Account
  mutation left as shape Outcome
  action leave:
    send left = exactSignOut()`)
    .replace('      button "Toggle"', '      text account.state\n      button "Leave" press=leave\n      button "Toggle"')
    .replace('https://save.example/', 'https://app.test/api/')
    .replace('case some(v) => v', 'case some(v) => "saved"');
  await exerciseSource(account, [[], ['--dev']], async (page, {click, show}) => {
    let login = 'first'.padEnd(22, '0');
    const headers = () => ({'Exact-Login': login, 'Cache-Control': 'no-store'});
    await page.route('**/auth/session', route => route.fulfill({headers: headers(), json: {
      state: login === 'none' ? 'signed-out' : 'signed-in', subject: login === 'none' ? '' : 'alice', error: '',
    }}));
    await page.route('**/auth/sign-out', route => {
      login = 'none';
      return route.fulfill({headers: headers(), json: {ok: true, code: '', message: '', retryable: false}});
    });
    await page.route('**/api/*', route => route.fulfill({headers: headers(), json: 'mine'}));
    await page.goto('https://app.test/');
    await show('signed-in');
    await page.getByTestId('one').click();
    await show('false|false|saved|one');
    await click('Leave');
    await show('signed-out');
    expect(await page.getByTestId('status-one').textContent()).toBe('false|false||');
  }, manifest);
}, 30000);

const conflicts = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/save-conflict.contract', import.meta.url), 'utf8');

test('a row and a visit read the server refusal', async () => {
  await exerciseSource(conflicts, [[], ['--dev']], async (page, {click}) => {
    await page.route('https://save.example/*', route => {
      const id = new URL(route.request().url()).pathname.slice(1);
      return route.fulfill({status:409, json:{reason:id + '-conflict'}});
    });
    await page.goto('https://app.test/');
    await click('Open');
    for (const id of ['row', 'visit']) {
      await page.getByTestId(id).click();
      const error = page.getByTestId('error-' + id);
      await error.filter({hasText:/.+/}).waitFor();
      expect(await error.textContent()).toBe(id + '-conflict|' + id + '-conflict');
    }
  });
}, 30000);

test('retired row and visit saves drain their queues and refresh live reads', async () => {
  const queued = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/queued-editor.contract', import.meta.url), 'utf8');
  await exerciseSource(queued, [[], ['--dev']], async (page, {click}) => {
    const reads = new Map();
    await page.route('https://save.example/**', route => {
      const path = new URL(route.request().url()).pathname;
      if (path.startsWith('/list/')) {
        const count = (reads.get(path) ?? 0) + 1;
        reads.set(path, count);
        return route.fulfill({json:String(count)});
      }
      throw Error('unexpected write ' + path);
    });
    await page.goto('https://app.test/');
    for (const [id, close, reopen] of [['row', 'Toggle', 'Toggle'], ['visit', 'Close', 'Open']]) {
      if (id === 'visit') await click('Open');
      const status = page.getByTestId('status-' + id);
      const show = value => status.filter({hasText:value}).waitFor();
      await show('1|false|');
      const first = Promise.withResolvers(), second = Promise.withResolvers();
      await page.route('https://save.example/' + id, route => { first.resolve(route); }, {times:1});
      await page.route('https://save.example/second', route => { second.resolve(route); }, {times:1});
      await page.getByTestId(id).click();
      const request = await first.promise;
      await show('1|true|');
      await click(close);
      await status.waitFor({state:'detached'});
      await click(reopen);
      await show('2|false|');
      await request.fulfill({json:'first'});
      await show('3|false|');
      await (await second.promise).fulfill({json:'second'});
      await show('4|false|');
      await page.getByTestId('status-other').filter({hasText:'3|false|'}).waitFor();
      expect(await status.textContent()).toBe('4|false|');
    }
  });
}, 30000);

function collecting(source) {
  return source.replace('component App:', `component App:
  collect:
    saving: bool = any
  action before:
    if saving:
      preventDefault()`).replace('    main', '    main beforeunload=before')
    .replace('  state note', '  report:\n    saving = id != "ignore" && pending(saved)\n  state note');
}

function reports(name, source, run, files) {
  test('mounted reports ' + name, async () => {
    await exerciseSource(source, [[], ['--dev']], async (page, {click, serve}) => {
      await page.goto('https://app.test/');
      const blocked = async (expected, tab = page) => {
        const cancelled = await tab.evaluate(() => !dispatchEvent(new Event('beforeunload', {cancelable:true})));
        expect(cancelled).toBe(expected);
      };
      await run(page, click, blocked, serve);
    }, undefined, files);
  }, 30000);
}

const covered = collecting(visits).replace('component App:', `  cover "/cover" modal Cover
component App:
  provide:
    dismiss = close
    finish = finish
  state finished = false
  action finish:
    finished = true
  action middle:
    nav = push(nav, path("home"))
  action cover:
    nav = push(nav, path("cover"))`)
  .replace('  action done:', '  inject:\n    finish: action\n  action done:\n    finish()')
  .replace('      outlet', '      if finished:\n        text "Saved"\n      button "Middle" press=middle\n      button "Cover" press=cover\n      outlet')
  + `component Cover:
  inject:
    dismiss: action
  view:
    column:
      button "Dismiss" press=dismiss
`;

reports('count two visits to one address under a sheet', covered, async (page, click, blocked, serve) => {
  await blocked(false);
  const start = async () => {
    await click('First');
    const sent = Promise.withResolvers();
    await page.route('https://save.example/one', route => { sent.resolve(route); }, {times:1});
    await page.getByRole('button', {name:'Save'}).click();
    return sent.promise;
  };
  const first = await start();
  await click('Middle');
  await blocked(true);
  const second = await start();
  await first.fulfill({json:'first'});
  await page.getByText('Saved', {exact:true}).waitFor();
  await blocked(true);
  await click('Cover');
  await page.locator('dialog:modal').getByText('Dismiss').waitFor();
  await blocked(true);
  const other = await page.context().newPage();
  try {
    await other.route('https://app.test/**', serve);
    await other.goto('https://app.test/');
    await other.getByRole('button', {name:'First'}).click();
    await blocked(false, other);
  } finally {
    await other.close();
  }
  await page.getByText('Dismiss').click();
  await click('Close');
  await blocked(false);
  const next = await start();
  await second.fulfill({json:'old'});
  await (await second.request().response()).finished();
  await blocked(true);
  await next.fulfill({json:'new'});
  await shows(page, 'one', 'false|false|new|one');
  await blocked(false);
});

for (const [name, source] of [['an outlet', visits], ['a stack', editor('stack')], ['a tab panel', tabs]]) {
  reports('retire a save on pop in ' + name, collecting(source), async (page, click, blocked) => {
    await click('First');
    const old = await save(page, 'one');
    await blocked(true);
    await click('Close');
    await blocked(false);
    await click('First');
    const next = await save(page, 'one');
    await old.fulfill({status:500});
    await (await old.request().response()).finished();
    await blocked(true);
    await next.fulfill({status:500});
    await shows(page, 'one', 'false|true||retry');
    await blocked(false);
  });
}

const conditionalTabs = tabs.replace('  action open', '  state shown = true\n  action open')
  .replace(/      for t in[^]*?(?=component Editor)/, loop =>
    '      if shown:\n' + loop.replace(/^ +/gm, spaces => '  ' + spaces));
for (const [name, source] of [['a tab', tabs], ['a tab inside a condition', conditionalTabs]]) {
  reports('keep ' + name + ' until a hidden reply', collecting(source), async (page, click, blocked) => {
    await click('First');
    const request = await save(page, 'one');
    await page.getByTestId('tab-draft').click();
    await blocked(true);
    await request.fulfill({json:'done'});
    await shows(page, 'one', 'false|false|done|one');
    await blocked(false);
  });
}

reports('skip an unrelated save and a send that pops its editor', collecting(visits)
  .replace('  action open', `  mutation other as shape string
  action unrelated:
    send other = save("other")
  provide:
    dismiss = close
  action open`)
  .replace('      outlet', '      button "Other" press=unrelated\n      outlet')
  .replace('  state note', '  inject:\n    dismiss: action\n  state note')
  .replace('send saved = save(id)', 'send saved = save(id)\n    dismiss()'), async (page, click, blocked) => {
  await page.route('https://save.example/**', () => {});
  await click('Other');
  await blocked(false);
  await click('First');
  await click('Save');
  await page.getByText('Home').waitFor();
  await blocked(false);
});

const panels = `component App:
  collect:
    saving: bool = any
  state open = true
  state blocked = false
  action before:
    blocked = saving
    if saving:
      preventDefault()
  action toggle:
    open = !open
  view:
    column beforeunload=before:
      button "Toggle" press=toggle
      text \`\${blocked}\` testId="blocked"
      Editor(report=false)
      if open:
        Editor(report=true)
component Editor(report: bool):
  state dirty = true
  report:
    saving = dirty && report
  view:
    text "Editor"
`;

async function toggleReport(page, click, blocked) {
  await blocked(true);
  await click('Toggle');
  await blocked(false);
  await click('Toggle');
  await blocked(true);
}

reports('follow props and the current arm', panels, toggleReport);
reports('bind a called listener', panels.replace('=before:', '=before():'), toggleReport);
reports('shadow unimported data in a members file', panels
  .replace('component App:', 'use one from "./lib.contract"\ncomponent App:\n  state num = one()')
  .replace(/  action before:[^]*?(?=  action toggle)/, '  members "./before.contract"\n'),
  toggleReport, {
    'flag.json':'false',
    'lib.contract':'data saving: bool from "./flag.json"\nfn one() -> number = 1\n',
    'before.contract':'members App\n  action before:\n    if saving:\n      preventDefault()\n',
  });
reports('default to false without editors', panels.replace(/      Editor[^]*?(?=component Editor)/, ''),
  async (_, click, blocked) => blocked(false));
reports('read only at unload', panels.replace('      Editor(report=false)', '      button "Try" press=before'),
  async (page, click, blocked) => {
    await blocked(true);
    await click('Try');
    expect(await page.getByTestId('blocked').textContent()).toBe('false');
    await blocked(true);
  });

const timed = panels.replace('  state dirty', '  action ring:\n    dirty = false\n  task bell mount:\n    after(60000, ring)\n  state dirty');
reports('follow a condition beside a task', timed, toggleReport);
reports('follow a match beside a task', timed.replace('if open:\n        Editor(report=true)',
  'match (open ? "open" : "closed"):\n        case "open":\n          Editor(report=true)\n        case _:\n          text "Closed"'), toggleReport);

for (const [name, child, extra] of [
  ['editors', 'Editor(report=true)', ''],
  ['cards', 'Card()', 'component Card:\n  view:\n    column:\n      Editor(report=true)\n'],
]) {
  reports('include repeated ' + name, panels.replace(/      Editor[^]*?(?=component Editor)/,
    ('      ' + child + '\n').repeat(8)) + extra, async (_, click, blocked) => blocked(true));
}

test('each screen save refreshes the injected list once', async () => {
  await exerciseSource(editor('parent'), [[], ['--dev']], async (page, {click, show}) => {
    const calls = [];
    let version = 0;
    await page.route('https://save.example/**', route => {
      const path = new URL(route.request().url()).pathname;
      calls.push(path);
      return route.fulfill({json: path === '/notes' ? [`note ${version++}`] : 'ok'});
    });
    await page.goto('https://app.test/');
    await show('note 0');
    for (const next of ['note 1', 'note 2']) {
      await click('Save');
      await show(next);
    }
    expect(calls).toEqual(['/notes', '/save', '/notes', '/save', '/notes']);
  });
}, 30000);
