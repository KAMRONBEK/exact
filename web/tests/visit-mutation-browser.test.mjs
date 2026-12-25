import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {exerciseSource} from './support/exercise-source.mjs';

const visits = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/visit-editor.contract', import.meta.url), 'utf8');

async function save(page, id, previous = '|') {
  const sent = Promise.withResolvers();
  await page.route('https://save.example/' + id, route => { sent.resolve(route); }, {times:1});
  await page.getByTestId(id).click();
  expect(await page.getByTestId('status-' + id).textContent()).toBe('true|false|' + previous);
  return sent.promise;
}

test('a visit receives only its own save', async () => {
  await exerciseSource(visits, [[], ['--dev']], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await click('First');
    const first = await save(page, 'one');
    await click('Second');
    await show('false|false||');
    const old = await save(page, 'two');
    await click('Close');
    await click('Second');
    await show('false|false||');
    await old.fulfill({json:'old'});
    await first.fulfill({json:'first'});
    expect(await page.getByTestId('status-two').textContent()).toBe('false|false||');
    const current = await save(page, 'two');
    await current.fulfill({status:500});
    await show('false|true||retry');
    await click('Close');
    await show('false|false|first|one');
  });
}, 30000);

const rows = readFileSync(new URL('../../contract/cli/tests/it/child_state_lifetime/row-editor.contract', import.meta.url), 'utf8');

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
