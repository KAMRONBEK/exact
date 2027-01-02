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

test('a keyed editor owns the draft, read and hint deadline', async () => {
  await exerciseSource(editor('keyed'), [[], ['--dev']], async (page, {click, edit}) => {
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    await page.addInitScript(() => {
      // Let even a cancelled read deliver its response.
      const fetch = window.fetch;
      window.notes = [];
      window.fetch = (url, options) => {
        if (!String(url).startsWith('https://notes.example/')) return fetch(url, options);
        return new Promise(resolve => notes.push({
          path:new URL(url).pathname,
          finish:(title, status) => resolve(Response.json({title}, {status})),
        }));
      };
    });
    await page.goto('https://app.test/');
    const answer = (i, title, status = 200) =>
      page.evaluate(args => notes[args.i].finish(args.title, args.status), {i, title, status});
    const status = async text => expect(await page.getByTestId('status').textContent()).toBe(text);
    const paths = () => page.evaluate(() => notes.map(n => n.path));
    const reply = edit('Reply');
    await click('A');
    await reply.fill('draft');
    await page.clock.runFor(500);
    await click('A');
    await status('draft||-|false');
    expect(await paths()).toEqual(['/A']);
    await page.clock.runFor(500);
    await click('B');
    expect(await reply.inputValue()).toBe('');
    await reply.fill('different');
    await page.clock.runFor(1000);
    await click('A');
    expect(await reply.inputValue()).toBe('');
    expect(await paths()).toEqual(['/A', '/B', '/A']);
    await reply.fill('fresh');
    await answer(0, 'old');
    await status('fresh||-|false');
    await answer(2, 'new');
    await status('fresh||new|false');
    await answer(1, '', 500);
    await page.clock.runFor(500);
    await click('Rename');
    await page.clock.runFor(2499);
    await status('fresh||new|false');
    await page.clock.runFor(1);
    await status('fresh|second|new|false');
    await click('B');
    await page.clock.runFor(1000);
    await click('Close');
    expect(await reply.count()).toBe(0);
    await click('B');
    await answer(3, 'gone');
    await page.clock.runFor(2000);
    await status('||-|false');
    await page.clock.runFor(1000);
    await status('|second|-|false');
    expect(await paths()).toEqual(['/A', '/B', '/A', '/B', '/B']);
  });
}, 30000);

// A constant initializer leaves the page fewer reasons to give each row a full key.
for (const initial of ['id', '""']) test(`a keyed request takes the draft of the current mount, first ${initial}`, async () => {
  const source = editor('keyed')
    .replace('  task later mount:\n    after(3000, reveal)\n', '')
    .replace('state reply = ""', `state reply = ${initial}`)
    .replace('loadNote(id)', 'loadNote(reply)')
    .replace('example/{id}', 'example/x{id}');
  const first = id => initial === 'id' ? id : '';
  await exerciseSource(source, [[], ['--dev']], async (page, {click, edit, show}) => {
    const paths = [];
    await page.route('https://notes.example/**', route => {
      const title = new URL(route.request().url()).pathname.slice(1);
      paths.push(title);
      return route.fulfill({json:{title}});
    });
    const fresh = id => show(`${first(id)}||x${first(id)}|false`);
    await page.goto('https://app.test/');
    await click('A');
    await fresh('A');
    await edit('Reply').fill('draft');
    await show('draft||xdraft|false');
    await click('Rename');
    await click('B');
    await fresh('B');
    await click('A');
    await fresh('A');
    expect(paths).toEqual(['x' + first('A'), 'xdraft', 'x' + first('B'), 'x' + first('A')]);
  });
}, 30000);

// A large release page keeps the constant states of a wide row in one record.
test('a keyed request takes the draft of an editor with many states', async () => {
  const names = Array.from({length:512}, (_, i) => `pad${i}`);
  const source = editor('keyed')
    .replace('  task later mount:\n    after(3000, reveal)\n', '')
    .replace('  state reply = ""\n', names.map(name => `  state ${name} = ""\n`).join('') + '  state reply = ""\n')
    .replace('loadNote(id)', 'loadNote(reply)')
    .replace('example/{id}', 'example/x{id}')
    .replace('      input bind=reply', names.map(name => `      text ${name}\n`).join('') + '      input bind=reply');
  await exerciseSource(source, [[]], async (page, {click, edit, show}) => {
    await page.route('https://notes.example/**', route =>
      route.fulfill({json:{title:new URL(route.request().url()).pathname.slice(1)}}));
    await page.goto('https://app.test/');
    await click('A');
    await show('||x|false');
    await edit('Reply').fill('draft');
    await show('draft||xdraft|false');
    await click('B');
    await show('||x|false');
  });
}, 30000);

test('a replaced keyed editor ignores the end of its save', async () => {
  const source = rows
    .replace('      for id in (both ? ["one", "two"] : ["one"]) key=id:\n        Editor(id=id)', '      Editor(id="one") key=both')
    .replace('component App:', 'source load(id: string) -> string:\n  url "https://notes.example/{id}"\ncomponent App:')
    .replace('  state note', '  resource preview = load(id)\n  task bell mount:\n    after(100, done)\n  state note');
  await exerciseSource(source, [[], ['--dev']], async (page, {click, show}) => {
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    const first = Promise.withResolvers(), second = Promise.withResolvers();
    const reads = [first, second];
    await page.route('https://notes.example/**', route => { reads.shift().resolve(route); });
    await page.goto('https://app.test/');
    await first.promise;
    const held = await save(page, 'one');
    await page.clock.runFor(50);
    await click('Toggle');
    await second.promise;
    await show('false|false||');
    await held.fulfill({status:500});
    await page.clock.runFor(99);
    await show('false|false||');
    await page.clock.runFor(1);
    await show('false|false||one');
    expect(reads).toEqual([]);
  });
}, 30000);

test('a reader inside a keyed editor follows its draft under a match', async () => {
  const source = editor('keyed')
    .replace('component App:', 'enum Mode = Open | Closed\ncomponent App:')
    .replace('      if selected != "":\n        Editor', '      match (selected == "" ? Mode.Closed : Mode.Open):\n        Closed:\n          text "Closed"\n        Open:\n          Editor')
    .replace('key=selected', 'key=(selected == "A" ? 1 : 2)')
    .replace('  resource note = loadNote(id)\n  state reply = ""', '  state reply = id')
    .replace('      text `', `      Preview(reply=reply, hint=hint)

component Preview(reply: string, hint: string):
  resource note = loadNote(reply)
  view:
    text \``);
  await exerciseSource(source, [[], ['--dev']], async (page, {click, edit, show}) => {
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    const paths = [];
    await page.route('https://notes.example/**', route => {
      const title = new URL(route.request().url()).pathname.slice(1);
      paths.push(title);
      return route.fulfill({json:{title}});
    });
    await page.goto('https://app.test/');
    await click('A');
    await show('A||A|false');
    await edit('Reply').fill('edited');
    await show('edited||edited|false');
    await click('Rename');
    await page.clock.runFor(3000);
    await show('edited|second|edited|false');
    await click('B');
    await show('B||B|false');
    await click('Close');
    await click('B');
    await show('B||B|false');
    expect(paths).toEqual(['A', 'edited', 'B', 'B']);
  });
}, 30000);

test('a constant key scopes the child timer to each preview', async () => {
  const source = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/preview.contract', import.meta.url), 'utf8');
  await exerciseSource(source, [[], ['--dev']], async (page, {click, show}) => {
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    await page.goto('https://app.test/');
    await click('Next');
    await page.clock.runFor(500);
    await click('Next');
    await page.clock.runFor(500);
    await show('Waiting');
    await page.clock.runFor(500);
    await show('Done');
    await click('Second');
    await show('Waiting');
    await click('Next');
    await page.clock.runFor(500);
    await click('Close');
    await show('Closed');
    await click('Second');
    await page.clock.runFor(1500);
    await show('Waiting');
    await click('Next');
    await page.clock.runFor(1000);
    await show('Done');
    await click('First');
    await show('Waiting');
  });
}, 30000);

const feed = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/keyed-feed.contract', import.meta.url), 'utf8');
const posts = feed
  .replace('  resource post = feed(user.name) when current(user)\n', '')
  .replace('      text `', `      Posts(name=user.name, ready=current(user))

component Posts(name: string, ready: bool):
  resource post = feed(name) when ready
  view:
    text \``)
  .replace('${user.name}', '${name}');
for (const [form, source] of Object.entries({
  'its own call': feed,
  'a child': posts,
  'a child through a view let': posts.replace('      Posts(name=user.name,', '      let who = user.name\n      Posts(name=who,'),
})) test(`a keyed request asks with the answer of an earlier one in ${form}`, async () => {
  await exerciseSource(source, [[], ['--dev']], async (page, {click, show}) => {
    await page.addInitScript(() => {
      // Let even a cancelled read deliver its response.
      const fetch = window.fetch;
      window.asked = [];
      window.fetch = (url, options) => {
        if (!String(url).startsWith('https://notes.example/')) return fetch(url, options);
        return new Promise(resolve => asked.push({
          path:new URL(url).pathname,
          signal:options.signal,
          finish:body => resolve(Response.json(body)),
        }));
      };
    });
    await page.goto('https://app.test/');
    const answer = (i, body) => page.evaluate(args => asked[args.i].finish(args.body), {i, body});
    const asks = paths => page.waitForFunction(
      paths => JSON.stringify(asked.map(a => a.path)) === JSON.stringify(paths), paths);
    const live = () => page.evaluate(() => asked.flatMap((a, i) => a.signal.aborted ? [] : [i]));
    const paths = ['/user/a', '/user/b'];
    // The key changes while the first read waits.
    await click('A');
    await click('B');
    await asks(paths);
    expect(await live()).toEqual([1]);
    await answer(0, {name:'old'});
    await answer(1, {name:'bo'});
    paths.push('/feed/bo');
    await asks(paths);
    // The key changes while the second read waits.
    await click('A');
    paths.push('/user/a');
    await asks(paths);
    expect(await live()).toEqual([1, 3]);
    await answer(2, {title:'late'});
    await show('|-');
    // Both answer. The second asks again only for another answer of the first.
    await answer(3, {name:'al'});
    paths.push('/feed/al');
    await asks(paths);
    await answer(4, {title:'hello'});
    await show('al|hello');
    await click('Again');
    paths.push('/user/a');
    await asks(paths);
    await answer(5, {name:'al'});
    await show('al|hello');
    await click('Again');
    paths.push('/user/a');
    await asks(paths);
    await answer(6, {name:'ann'});
    paths.push('/feed/ann');
    await asks(paths);
    await answer(7, {title:'new'});
    await show('ann|new');
    // The key changes after both, and closing leaves no request either.
    await click('B');
    paths.push('/user/b');
    await asks(paths);
    await show('|-');
    await click('Close');
    await answer(8, {name:'bo'});
    await asks(paths);
    expect((await live()).includes(8)).toBe(false);
  });
}, 30000);

test('a keyed task without state fires once and ends with its key', async () => {
  const source = `component App:
  state id = 1
  state open = true
  state fired = ""
  action next:
    id = id + 1
  action toggle:
    open = !open
  action done(n: number):
    fired = \`\${fired}\${n}\`
  view:
    column:
      button "Next" press=next
      button "Toggle" press=toggle
      text \`fired \${fired}\` testId="fired"
      if open:
        Card(id=id, done=done) key=id
component Card(id: number, done: action(number)):
  action end:
    done(id)
  task later mount:
    after(3000, end)
  view:
    text "card"
`;
  await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
    await page.clock.install({time:0});
    await page.clock.pauseAt(1000);
    await page.goto('https://app.test/');
    const fired = async text => expect(await page.getByTestId('fired').textContent()).toBe('fired ' + text);
    await page.clock.runFor(1000);
    await click('Next');
    await page.clock.runFor(2999);
    await fired('');
    await page.clock.runFor(1);
    await fired('2');
    await page.clock.runFor(9000);
    await fired('2');
    await click('Next');
    await page.clock.runFor(1000);
    await click('Toggle');
    await page.clock.runFor(4000);
    await fired('2');
    await click('Toggle');
    await page.clock.runFor(2999);
    await fired('2');
    await page.clock.runFor(1);
    await fired('23');
  });
}, 30000);
