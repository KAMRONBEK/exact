import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {countDoors} from './route-loading/literal-browser.mjs';
import {edits, exerciseSource} from './support/exercise-source.mjs';

function exercise(fixture, run) {
  return exerciseSource(readFileSync(new URL(`./routes/${fixture}.contract`, import.meta.url)), [[], ['--dev']], run);
}

test('a button moves a keyed stack without a navigate handler and Back restores input', async () => {
  const pages = [`        column navigationKey=visit.id.toString() testId=visit.name:
          if visit.name == "home":
            button press=add:
              text \`Count \${count}\`
            button "Open" press=open
          else:
            text "About"
`, `        if visit.name == "home":
          column navigationKey=visit.id.toString() testId="home":
            button press=add:
              text \`Count \${count}\`
            button "Open" press=open
        else:
          column navigationKey=visit.id.toString():
            text "About"
`];
  for (const panes of pages) await exerciseSource(`routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build
component App:
  state count = 0
  action add:
    count = count + 1
  action open:
    nav = go(nav, "/about")
  view:
    main navigationKey=top(nav).id.toString():
      for visit in stack(nav) key=visit.id:
${panes}`, [[], ['--dev']], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await click('Count 0');
    await click('Open');
    await page.waitForURL('https://app.test/about');
    await show('About');
    const home = page.getByTestId('home');
    expect(await home.evaluate(node => node.inert)).toBe(true);
    expect(await home.isVisible()).toBe(false);
    await page.goBack();
    await page.waitForURL('https://app.test/');
    await click('Count 1');
    await show('Count 2');
  });
}, 20000);

test('the selected tab receives clicks and restores focus inside its page', async () => {
  await exercise('tab-outlet', async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await page.getByRole('link', {name:'More'}).click();
    const about = page.getByRole('heading', {name:'About'}).and(page.locator(':focus'));
    await about.waitFor();
    // With no saved control, traversal falls back to the page heading.
    await page.evaluate(() => document.activeElement.blur());
    await page.goBack();
    await page.getByRole('link', {name:'More'}).and(page.locator(':focus')).waitFor();
    await page.goForward();
    await about.waitFor();
    await click('Ask');
    await click('Close');
    await page.getByRole('dialog').waitFor({state:'hidden'});
    await page.getByRole('tab', {name:'Search'}).click();
    await show('Find');
    expect(await page.getByText('About', {exact:true}).isVisible()).toBe(false);
    await page.goBack();
    await show('About');
    await page.goForward();
    await show('Find');
  });
}, 20000);

test('the text event opening a release session reaches its reader once', async () => {
  const source = `routes nav:
  tab home "/"
  tab second "/two"
component App:
  state draft = ""
  state edits = 0
  state saves = 0
  action edit(s: string):
    draft = s
    edits = edits + 1
  action save(s: string):
    draft = s
    saves = saves + 1
  view:
    column:
      input value=draft input=edit aria-label="Live"
      input value=draft change=save aria-label="Commit"
      input value=draft input=edit change=save aria-label="Both"
      text \`\${edits} \${saves}:\${draft}\` testId="result"
${'      text `Row ${edits}`\n'.repeat(200)}`;
  await exerciseSource(source, [[]], async (page, {edit}) => {
    const fire = (name, type) => edit(name).evaluate((field, type) => {
      Object.defineProperty(field, '_waking', {value:'other'});
      field.value = 'Oslo';
      field.dispatchEvent(new Event(type, {bubbles:true}));
    }, type);
    const result = () => page.getByTestId('result').textContent();
    await page.goto('https://app.test/');
    await fire('Live', 'input');
    expect(await result()).toBe('1 0:Oslo');
    await page.reload();
    await fire('Commit', 'change');
    expect(await result()).toBe('0 1:Oslo');
    await page.reload();
    await fire('Both', 'input');
    expect(await result()).toBe('1 0:Oslo');
    await fire('Both', 'change');
    expect(await result()).toBe('1 1:Oslo');
    await page.reload();
    await edit('Live').evaluate(field => {
      field.value = field.defaultValue;
      field.dispatchEvent(new Event('input', {bubbles:true}));
    });
    expect(await result()).toBe('1 0:');
    await page.reload();
    await edit('Live').focus();
    await fire('Live', 'input');
    expect(await result()).toBe('1 0:Oslo');
  });
}, 45000);

test('a first checkbox click reaches the reader once before or after the shared script loads', async () => {
  // Four routes share a script large enough to load with defer.
  const source = `routes nav:
  tab home "/"
  tab second "/two"
  tab third "/three"
  tab fourth "/four"
component App:
  state on = false
  state edits = 0
  state presses = 0
  action setOn(v: bool):
    on = v
    edits = edits + 1
  action count:
    presses = presses + 1
  view:
    column:
      input type="checkbox" checked=on input=setOn aria-label="Check"
      input type="checkbox" switch checked=on change=setOn press=count aria-label="Switch"
      text \`\${on} \${edits} \${presses}\` testId="result"
${'      text `Row ${edits}`\n'.repeat(450)}`;
  await exerciseSource(source, [[]], async (page, {serve}) => {
    const held = Promise.withResolvers();
    await page.route('https://app.test/regions/*.js', async route => {
      await held.promise;
      await serve(route);
    });
    try {
      await page.goto('https://app.test/', {waitUntil:'commit'});
      await page.waitForFunction(() => document.readyState !== 'loading');
      expect(await page.locator('script[defer]').count()).toBe(1);
      await page.getByRole('checkbox').click();
    } finally {
      held.resolve();
    }
    await page.waitForLoadState('load');
    expect(await page.getByTestId('result').textContent()).toBe('true 1 0');
    expect(await page.getByRole('checkbox').isChecked()).toBe(true);

    // A click without a pointer or focus event wakes the session during dispatch.
    await page.goto('about:blank');
    await page.goto('https://app.test/');
    await page.getByRole('switch').evaluate(n => n.click());
    expect(await page.getByTestId('result').textContent()).toBe('true 1 1');
    expect(await page.getByRole('switch').isChecked()).toBe(true);
  });
}, 45000);

test('each mounted route supplies its captured ID and the edited value to a mutation', () =>
  exercise('captured-input-mutation', async page => {
    await page.route('https://tabs.example/**', route => route.fulfill({json:route.request().postDataJSON()}));
    await page.goto('https://app.test/');
    for (const [id, title] of [['a', 'First'], ['b', 'Second']]) {
      await page.getByRole('button', {name:'Product ' + id.toUpperCase()}).click();
      const [request] = await Promise.all([
        page.waitForRequest(req => req.method() === 'PATCH'),
        page.getByRole('textbox', {name:'Rename'}).fill(title),
      ]);
      expect(new URL(request.url()).pathname).toBe('/products/' + id);
      expect(request.postDataJSON()).toEqual({id, title});
      expect(await page.getByTestId('last').textContent()).toBe(id + ':' + title);
    }
  }), 45000);

test('two fixed child reads belong to each visit, including a second visit to the same URL', () =>
  exercise('visits', async (page, {click, show}) => {
    const log = [], held = [];
    await page.route('https://notes.example/**', route => {
      const id = Number(route.request().url().split('/').pop());
      log.push(id);
      const version = log.filter(item => item === id).length;
      const deliver = () => route.fulfill({json:{id, title:`Record ${id}-${version}`}});
      if (version === 3) held.push(deliver);
      else return deliver();
    });
    async function check(id, version = 1) {
      await show(`Record ${id}-${version}`);
      await show(`Record ${id + 10}-${version}`);
    }
    await page.goto('https://app.test/');
    await click('Open');
    await check(1);
    await click('Next');
    await check(2);
    await click('Next');
    await check(1, 2);
    await click('Back');
    await check(2);
    const requests = [1, 11].map(id => page.waitForRequest('https://notes.example/notes/' + id));
    await click('Next');
    await Promise.all(requests);
    await click('Back');
    await check(2);
    expect(held).toHaveLength(2);
    for (const deliver of held.reverse()) await deliver();
    await click('Back');
    await check(1);
    expect(log.sort((a,b) => a-b)).toEqual([1,1,1,2,11,11,11,12]);
  }), 45000);

test('an unresolved save outlives an editor without replaying an append or replacing a draft', () =>
  exercise('settings', async (page, {click, edit, show}) => {
    const writes = [], checks = [], reads = [];
    const rows = [null, {id:1,revision:1,summary:'A'}, {id:2,revision:1,summary:'B'}];
    const ledger = new Map();
    function decide({id, operation, base, field, value}) {
      if (!ledger.has(operation)) {
        const row = rows[id];
        const accept = row.revision === base;
        if (accept) {
          row.revision++;
          row.summary = field + '=' + value;
        }
        ledger.set(operation, {id, operation, decision:accept ? 'committed' : 'rejected', revision:row.revision});
      }
      return ledger.get(operation);
    }

    let release, delayedRead;
    await page.route('https://settings.example/**', route => {
      const request = route.request();
      const path = new URL(request.url()).pathname;
      if (path.startsWith('/read/')) {
        const id = Number(path.split('/').pop());
        reads.push(id);
        if (reads.length === 3) {
          delayedRead = () => route.fulfill({json:{id, revision:1, summary:'stale'}});
          return;
        }
        return route.fulfill({json:rows[id]});
      }
      const data = request.postDataJSON();
      if (path === '/append') {
        writes.push(data);
        if (data.operation === 1) {
          decide(data);
          release = () => route.abort('failed');
          return;
        }
        if (data.operation === 3) return route.abort('failed');
        return route.fulfill({json:decide(data)});
      }
      checks.push(data);
      if (checks.length === 1) return route.fulfill({json:{...ledger.get(1), operation:99}});
      const receipt = decide(data);
      if (checks.length === 3) return route.abort('failed');
      return route.fulfill({json:receipt});
    });
    await page.goto('https://app.test/');
    await click('Edit A');
    await show('Loaded 1 A');
    await edit('Name').fill('Alice');
    await click('Save name');
    await show('Sending 1 name');
    await click('Back');
    await click('Edit B');
    await show('Loaded 1 B');
    await edit('City').fill('Oslo');
    expect(await page.getByRole('button', {name:'Save city'}).count()).toBe(0);
    await release();
    await show('Unknown 1 name');
    await click('Resolve');
    await show('Unknown 1 name');
    await click('Resolve');
    await show('Saved 1 name');
    expect(await edit('City').inputValue()).toBe('Oslo');
    await click('Save city');
    await show('Saved 2 city');
    const asked = page.waitForRequest('https://settings.example/read/2');
    await click('Reload');
    await asked;
    await click('Reload');
    await show('Loaded 2 city=Oslo');
    await delayedRead();
    await edit('Unit').fill('kg');
    await click('Save unit');
    await show('Unknown 2 unit');
    await click('Resolve');
    await show('Unknown 2 unit');
    await click('Resolve');
    await show('Rejected 2 unit');
    expect(decide(writes[2]).decision).toBe('rejected');
    await edit('Goal').fill('10');
    await click('Save goal');
    await show('Saved 2 goal');
    expect(rows[2].revision).toBe(3);
    expect(reads).toEqual([1,2,2,2]);
    expect(writes.map(w => [w.id,w.operation,w.base,w.field,w.value])).toEqual([
      [1,1,1,'name','Alice'], [2,2,1,'city','Oslo'], [2,3,2,'unit','kg'], [2,4,2,'goal','10'],
    ]);
    expect(checks).toEqual([{id:1,operation:1},{id:1,operation:1},{id:2,operation:3},{id:2,operation:3}]);
  }), 45000);

test('two editors cannot both append against the same revision', () =>
  exercise('settings', async (page, {click, show, edit, serve}) => {
    const peer = await page.context().newPage();
    peer.setDefaultTimeout(5000);
    try {
      await peer.route('https://app.test/**', serve);
      const row = {id:1, revision:1, summary:'A'};
      const writes = [];
      let deliver;
      for (const editor of [page, peer]) {
        // Each connection has an independent operation namespace. Both edit the same row.
        await editor.route('https://settings.example/**', route => {
          const request = route.request();
          if (request.method() === 'GET') return route.fulfill({json:row});
          const {id, operation, base, value} = request.postDataJSON();
          writes.push({id, operation, base, value});
          const apply = () => {
            const accepted = base === row.revision;
            if (accepted) {
              row.summary = value;
              row.revision++;
            }
            return route.fulfill({json:{
              id, operation, revision:row.revision, decision:accepted ? 'committed' : 'rejected',
            }});
          };
          if (editor === page) deliver = apply;
          else return apply();
        });
        await editor.goto('https://app.test/');
        await editor.getByRole('button', {name:'Edit A'}).click();
        await editor.getByText('Loaded 1 A').waitFor();
      }
      await edit('Name').fill('Older');
      await Promise.all([page.waitForRequest('https://settings.example/append'), click('Save name')]);
      await peer.getByRole('textbox', {name:'Name'}).fill('Newer');
      await peer.getByRole('button', {name:'Save name'}).click();
      await peer.getByText('Saved 1 name').waitFor();
      await deliver();
      await show('Rejected 1 name');
      expect(await page.getByRole('button', {name:'Save name'}).count()).toBe(0);
      await click('Reload');
      await show('Loaded 2 Newer');
      expect(await edit('Name').inputValue()).toBe('Older');
      expect(writes).toEqual([
        {id:1, operation:1, base:1, value:'Older'},
        {id:1, operation:1, base:1, value:'Newer'},
      ]);
    } finally {
      await peer.close();
    }
  }), 45000);

// These are the producer's expected runs. Preserve spaces before each tab.
const vectors = (await Bun.file(new URL('../../markdown/tests/replies.tsv', import.meta.url)).text())
  .trimEnd().split('\n').map(line => line.split('\t').slice(1).map(field => {
    const cut = field.indexOf(':');
    const style = field.slice(0, cut);
    return {text:field.slice(cut + 1), strong:style === 'strong', code:style === 'code'};
  }));

test('history commits contiguous pages, bounds retention and restarts only by explicit snapshot', () =>
  exercise('replies', async (page, {click, show}) => {
    const entry = (seq, runs = vectors[1]) => ({seq, subject:'Build', runs});
    const endpoint = 'https://history.example/page';
    let answer, release;
    // Split the response the host reads inside a UTF-8 code point.
    await page.addInitScript(url => {
      const fetch = window.fetch;
      window.fetch = async (...args) => {
        const response = await fetch(...args);
        if (args[0] !== url || window.splitAt) return response;
        const bytes = new Uint8Array(await response.arrayBuffer());
        window.splitAt = bytes.indexOf(0xc3) + 1;
        return new Response(new ReadableStream({
          start(c) {
            c.enqueue(bytes.slice(0, window.splitAt));
            c.enqueue(bytes.slice(window.splitAt));
            c.close();
          },
        }), {headers:response.headers});
      };
    }, endpoint);
    const requests = [];
    await page.route(endpoint, route => {
      const data = route.request().postDataJSON();
      requests.push(data);
      if (answer === null) {
        release = () => route.fulfill({json:{...data, entries:[entry(2)], more:false, expired:false, current:data.feed}});
        return;
      }
      if (answer === 'drop') return route.abort('failed');
      return route.fulfill({json:{...data, more:false, expired:false, current:data.feed, ...answer}});
    });
    await page.goto('https://app.test/');
    async function load(button, response, status) {
      answer = response;
      const [request] = await Promise.all([page.waitForRequest(endpoint), click(button)]);
      await show(status);
      return request.postDataJSON();
    }
    const row = seq => page.getByTestId('entry-' + seq);
    const entries = Array.from({length:8}, (_, i) => entry(i + 1, vectors[i]));
    expect(await load('Refresh', {entries, more:true}, 'Loaded')).toEqual({feed:'first',after:0,snapshot:false});
    await show('Feed first at 8');
    expect(await page.evaluate(() => window.splitAt)).toBeGreaterThan(0);
    expect(await row(1).textContent()).toBe('BuildReady for café');
    expect(await row(2).textContent()).toBe('BuildChanged 🐚');
    expect(await row(3).textContent()).toBe('Build<b>literal</b>');
    expect(await row(4).textContent()).toBe('Build[link](https://example.org)');
    expect(await page.locator('a, b').count()).toBe(0);
    expect(await row(1).getByText('Ready').evaluate(el => getComputedStyle(el).fontWeight)).toBe('700');
    expect(await row(1).getByText('café').evaluate(el => getComputedStyle(el).fontFamily)).toContain('monospace');
    expect(await load('More', {entries:[entry(9)]}, 'Loaded')).toEqual({feed:'first',after:8,snapshot:false});
    await show('Feed first at 9');
    expect(await row(1).count()).toBe(0);
    expect(await row(2).count()).toBe(1);
    await load('Refresh', {entries:[]}, 'Up to date');
    for (const bad of [
      {entries:[entry(9)]}, {entries:[entry(11)]}, {entries:[entry(10),entry(10)]},
      {entries:[entry(10.5)]}, {entries:[],more:true}, {entries:[entry(10)],after:8},
      {entries:[entry(10)],current:'second'}, {entries:[entry(10,[])]},
      {entries:[entry(10,Array(33).fill(vectors[0][0]))]},
      {entries:[entry(10,[{...vectors[0][0],text:'x'.repeat(2049)}])]},
      {entries:Array.from({length:9}, (_,i) => entry(i + 10))},
    ]) {
      expect((await load('Refresh', bad, 'Invalid page')).after).toBe(9);
      expect(await row(10).count()).toBe(0);
    }
    await load('Refresh', {entries:[{seq:10}]}, 'Read failed');
    await load('Refresh', 'drop', 'Read failed');
    await load('Refresh', {entries:[], expired:true}, 'History expired');
    await load('Snapshot', {entries:[entry(1)]}, 'Invalid page');
    await show('Feed first at 9');
    expect(await row(9).count()).toBe(1);
    expect(await load('Snapshot', {entries:[entry(1)], current:'second'}, 'Loaded'))
      .toEqual({feed:'first',after:9,snapshot:true});
    await show('History replaced');
    await show('Feed second at 1');
    expect(await row(9).count()).toBe(0);
    answer = null;
    await Promise.all([page.waitForRequest(endpoint), click('Refresh')]);
    await show('Loading');
    expect(requests.at(-1)).toEqual({feed:'second',after:1,snapshot:false});
    await page.reload();
    await show('Feed first at 0');
    await release();
    expect(await row(2).count()).toBe(0);
  }), 45000);

test('a mounted counter survives a render that does not read it', () =>
  exercise('conditional-counter', async (page, {click}) => {
    await page.goto('https://app.test/');
    const value = page.getByTestId('value');
    expect(await value.textContent()).toBe('0');
    await click('Add');
    expect(await value.textContent()).toBe('1');
    await click('Step');
    expect(await value.textContent()).toBe('hidden');
    await click('Step');
    expect(await value.textContent()).toBe('1');
  }), 45000);

const saveSource = `source save(title: string) -> bool:
  url "https://save.example/write"
  header "X-Title" "{title}"
`;

const invalidSave = (mode = 'newest') => `${saveSource}
component App:
  state handled = 0
  mutation saved as shape bool${mode === 'parallel' ? ' parallel' : ''}
    on failed(e):
      saved = none
      handled = handled + 1
  action save:
    send saved = save("a\\nb")
  action hold:
    send saved = save("title")
  view:
    column:
      button "Save" press=save
      button "Hold" press=hold testId="hold"
      text \`\${failed(saved)} / \${handled}\` testId="status"
`;

test('two invalid sends each run a failure handler after the sending turn', async () => {
  await exerciseSource(invalidSave(), [[], ['--dev']], async (page, {show}) => {
    const sent = [];
    await page.route('https://save.example/**', route => {
      sent.push(route.request().url());
      return route.abort();
    });
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      document.querySelector('button').click();
      document.querySelector('button').click();
      return document.querySelector('[data-testid=status]').textContent;
    })).toBe('true / 0');
    await show('false / 2');
    expect(sent).toEqual([]);
  });
}, 30000);

for (const mode of ['newest', 'parallel']) {
  test(`${mode} refuses the 65th outstanding send until failure handlers run`, async () => {
    await exerciseSource(invalidSave(mode), [['--dev']], async page => {
      await page.route('https://save.example/**', route => route.abort());
      await page.goto('https://app.test/');
      const active = mode === 'parallel' ? 1 : 0;
      expect(await page.evaluate(active => {
        const {exact} = document.body;
        exact.deferLanding = true;
        if (active) document.querySelector('[data-testid=hold]').click();
        const save = () => document.querySelector('button').click();
        for (let i = active; i < 64; i++) save();
        const full = exact.verdict;
        save();
        const overflow = exact.verdict;
        exact.land();
        const drained = document.querySelector('[data-testid=status]').textContent;
        save();
        return [full, overflow, drained, exact.verdict];
      }, active)).toEqual(['Accepted', 'CommitRefused', `false / ${64 - active}`, 'Accepted']);
    });
  }, 30000);
}

test('a detached root cannot run a queued failure handler', async () => {
  await exerciseSource(invalidSave(), [['--dev']], async page => {
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const root = document.body;
      root.exact.deferLanding = true;
      root.querySelector('button').click();
      root.remove();
      root.exact.land();
      return root.querySelector('[data-testid=status]').textContent;
    })).toBe('true / 0');
  });
}, 30000);

async function signIn(page, show) {
  let login = 0;
  await page.route('https://app.test/auth/session', route => route.fulfill({
    json:{state:'signed-in', subject:'reader' + ++login, error:''},
    headers:{'Cache-Control':'no-store', 'Exact-Login':'a'.repeat(22) + login},
  }));
  await page.goto('https://app.test/');
  await show('reader1');
}

test('a new login discards queued failures from the previous login', async () => {
  const manifest = JSON.parse(readFileSync(new URL('./auth-cookie/app.json', import.meta.url)));
  const source = 'type Account = { state: string, subject: string, error: string }\n' +
    invalidSave().replace('  state handled', '  resource account = exactAccount() as shape Account\n  state handled') +
    '      text account.subject\n';
  await exerciseSource(source, [['--dev']], async (page, {show}) => {
    await signIn(page, show);
    expect(await page.evaluate(() => {
      document.querySelector('button').click();
      const queued = document.querySelector('[data-testid=status]').textContent;
      dispatchEvent(new PageTransitionEvent('pagehide', {persisted:true}));
      dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true}));
      document.querySelector('button').click();
      const {exact} = document.body;
      const held = exact.verdict;
      exact.land();
      return [queued, held, document.querySelector('[data-testid=status]').textContent];
    })).toEqual(['true / 0', 'CommitRefused', 'false / 0']);
    await show('reader2');
    expect(await page.evaluate(() => {
      document.querySelector('button').click();
      document.body.exact.land();
      return document.querySelector('[data-testid=status]').textContent;
    })).toBe('false / 1');
  }, manifest);
}, 30000);

test('a missing serving origin queues a refusal for the send', async () => {
  const save = `  state reason = ""
  mutation saved as shape bool
    on failed(e):
      reason = e.code + " / " + e.message
  action save:
    send saved = save()`;
  const controls = `      button "Save" press=save
      text \`\${failed(saved)} / \${reason}\` testId="status"`;
  const check = async (page, {file}) => {
    await page.goto(file);
    expect(await page.evaluate(() => {
      document.querySelector('button').click();
      return document.querySelector('[data-testid=status]').textContent;
    })).toBe('true / ');
    await page.getByText('true / refused / save: This source needs a serving HTTP(S) origin.').waitFor();
  };
  await exerciseSource(`source save() -> bool:
  origin serving
  url "/write"
  method "POST"

component App:
${save}
  view:
    column:
${controls}
`, [[], ['--dev']], check);

  // The home document shares its early read's formatter with the send. The file URL
  // opens the fallback route, where the read stays gated and only the button uses it.
  await exerciseSource(`routes nav:
  home "/" render=client
  notfound render=build

source save() -> bool:
  origin serving
  url "/write"

component App:
  resource initial = save() when top(nav).name == "home" as shape bool
${save}
  action follow(url: string):
    nav = replace(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      text top(nav).url
      text \`Read \${initial}\`
${controls}
`, [['--dev']], async (page, helpers) => {
    expect(readFileSync(new URL(helpers.file), 'utf8').includes('data-exact-route-requests')).toBe(true);
    await check(page, helpers);
  });
}, 30000);

test('a cycle of failed preparations stops at the engine fire limit', async () => {
  // The extra firing lets an unbounded implementation finish the test.
  const source = `${saveSource}
component App:
  state fires = 0
  mutation first as shape bool
    on failed(e):
      if fires < 4096:
        send second = save("a\\nb")
      fires = fires + 1
  mutation second as shape bool
    on failed(e):
      send first = save("a\\nb")
      fires = fires + 1
  action start:
    send first = save("a\\nb")
  view:
    column:
      button "Start" press=start
      text fires.toString() testId="fires"
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const fires = () => document.querySelector('[data-testid=fires]').textContent;
      exact.deferLanding = true;
      document.querySelector('button').click();
      return [exact.land(), fires(), exact.land(), fires(), exact.work.length];
    })).toEqual(['CommitRefused', '4096', 'Accepted', '4097', 0]);
  });
}, 30000);

test('a send leaves the action reading its starting status until settlement', async () => {
  const source = `${saveSource}
component App:
  state seen = ""
  mutation saved as shape bool
    on failed(e):
      seen = e.code
  action submit(title: string):
    send saved = save(title)
    let code = match failure(saved) { case some(f) => f.code, case none => "-" }
    seen = \`\${failed(saved)} \${pending(saved)} \${code}\`
  view:
    column:
      button "Invalid" press=submit("a\\nb")
      button "Retry" press=submit("title")
      text \`\${seen} / \${failed(saved)} \${pending(saved)}\` testId="status"
`;
  await exerciseSource(source, [[], ['--dev']], async page => {
    await page.route('https://save.example/**', route => route.abort());
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const [invalid, retry] = document.querySelectorAll('button');
      return [invalid, retry, invalid].map(button => {
        button.click();
        return document.querySelector('[data-testid=status]').textContent;
      });
    })).toEqual(['false false - / true false', 'true false error / false true', 'false true - / true false']);
  });
}, 30000);

test('a failure handler can replace the argument of a pending read', async () => {
  const source = `${saveSource}
source detail(id: string) -> string:
  url "https://save.example/detail/{id}"
  header "X-Mode" "detail"

component App:
  state selectedId = "one"
  resource item = detail(selectedId) as shape string
  mutation saved as shape bool
    on failed(e):
      selectedId = "two"
  action submit:
    send saved = save("a\\nb")
  view:
    column:
      button "Save" press=submit
      text \`\${selectedId} / \${item}\` testId="detail"
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      document.querySelector('button').click();
      exact.land();
      const reply = (cap, value) => exact.deliver(cap, {status:200, body:JSON.stringify(value), headers:[]});
      const stale = reply(exact.capabilities[0], 'old');
      if (exact.capabilities[1]) reply(exact.capabilities[1], 'new');
      return [exact.work.map(r => new URL(r.url).pathname), stale, document.querySelector('[data-testid=detail]').textContent];
    })).toEqual([['/detail/one', '/detail/two'], 'Cancelled', 'two / new']);
  });
}, 30000);

for (const [writer, mutation, start, count] of [
  ['reply', '  mutation saved as shape bool then landed\n', '    send saved = save("title")', 3],
  ['timer', '  state started = false\n  task later when started:\n    after(1, landed)\n', '    started = true', 2],
]) {
  test(`a ${writer} handler can replace the argument of a pending read`, async () => {
    const source = `${saveSource}
source detail(id: string) -> string:
  url "https://save.example/detail/{id}"
  header "X-Mode" "detail"

component App:
  state selectedId = "one"
  resource item = detail(selectedId) as shape string
${mutation}  action landed:
    selectedId = "two"
  action submit:
${start}
  view:
    column:
      button "Save" press=submit
      text \`\${selectedId} / \${item}\` testId="detail"
`;
    await exerciseSource(source, [['--dev']], async (page, {click, show}) => {
      await page.route('https://save.example/**', () => {});
      await page.goto('https://app.test/');
      await click('Save');
      await page.evaluate(() => {
        const {exact} = document.body;
        const write = exact.work.findIndex(r => new URL(r.url).pathname === '/write');
        if (write >= 0) exact.deliver(exact.capabilities[write], {status:200, body:'true', headers:[]});
      });
      await show('two /');
      expect(await page.evaluate(() => {
        const {exact} = document.body;
        const reply = (path, value) => {
          const at = exact.work.findIndex(r => new URL(r.url).pathname === path);
          return at < 0 ? 'not asked' : exact.deliver(exact.capabilities[at], {status:200, body:JSON.stringify(value), headers:[]});
        };
        return [reply('/detail/one', 'old'), reply('/detail/two', 'new'), exact.work.length,
          document.querySelector('[data-testid=detail]').textContent];
      })).toEqual(['Cancelled', 'Accepted', count, 'two / new']);
    });
  }, 30000);
}

test('a split route uses its own list arguments after request navigation', async () => {
  const source = `routes nav:
  home "/" render=request
  other "/other" render=request
  notfound render=build
component App:
  state n = 0
  action add:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      button "Add" press=add
      if top(nav).name == "home":
        link "Other" href="/other"
        Badge(paths=["First path", "First end"], count=n)
        Badge(paths=["First path", "First end"], count=n)
      else:
        link "Home" href="/"
        Badge(paths=["Second path", "Second end"], count=n)
        Badge(paths=["Second path", "Second end"], count=n)

component Badge(paths: string[], count: number):
  view:
    text \`\${first(paths) ?? ""} \${count}\`
`;
  await exerciseSource(source, [[]], async (page, {click}) => {
    await page.addInitScript(countDoors);
    await page.goto('https://app.test/');
    await page.waitForFunction(() => self.doors > 0);
    const follow = async (link, back) => {
      await page.getByRole('link', {name:link}).click();
      await page.getByRole('link', {name:back}).waitFor();
    };
    await follow('Other', 'Home');
    await click('Add');
    expect(await page.getByText('Second path 1', {exact:true}).count()).toBe(2);
    await follow('Home', 'Other');
    expect(await page.getByText('First path 1', {exact:true}).count()).toBe(2);
  });
}, 30000);

test('a split route reads the fields kept for each folded derive', async () => {
  const source = `type Pair = { a: string, b: string }
type Book = { pair: Pair, content: string }
routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
component App:
  state n = 0
  derive book = Book(pair=Pair(a="First", b="Second"), content="${'x'.repeat(1250)}")
  derive d0 = book.pair
  derive d1 = d0
  action add:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      button \`\${d0.a} \${n}\` press=add
      if top(nav).name == "home":
        link d0.a href=path("other")
      elif top(nav).name == "other":
        text \`\${d1.b} \${n}\` testId="other"
`;
  await exerciseSource(source, [[]], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await page.getByRole('link', {name: 'First'}).click();
    await page.getByTestId('other').waitFor();
    await click('First 0');
    await show('First 1');
    expect(await page.getByTestId('other').innerText()).toBe('Second 1');
  });
}, 30000);

test('a split route refuses non-finite arithmetic in a failure handler', async () => {
  // The second handler marks the end of the first attempt and makes the retry finite.
  const source = `routes nav:
  home "/" render=build
  profile "/profile" render=build
${saveSource}
component App:
  state total = 4
  state count = 0
  state average = 1
  mutation saved as shape bool
    on failed(e):
      saved = none
      average = total / count
  mutation marker as shape bool
    on failed(e):
      count = 2
  action submit:
    send saved = save("a\\nb")
    send marker = save("a\\nb")
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      link "Profile" href="/profile"
      if top(nav).name == "home":
        button "Save" press=submit
        text \`\${failed(saved)} / \${average}\` testId="status"
        text \`Count \${count}\`
      if top(nav).name == "profile":
        text "${'x'.repeat(1250)}"
`;
  await exerciseSource(source, [[]], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await click('Save');
    await show('Count 2');
    expect(await page.getByTestId('status').textContent()).toBe('true / 1');
    await click('Save');
    await show('false / 2');
  });
}, 30000);

test('a queue keeps a failure handler and the next send until a turn is accepted', async () => {
  // The page cannot show a failure before Repair, so the reply and its recovery are both refused.
  const source = `${saveSource}
component App:
  state divisor = 0
  state handled = 0
  mutation saved as shape bool queue
    on failed(e):
      handled = handled + 1
  derive witness = 1 / (failed(saved) ? divisor : 1)
  action submit:
    send saved = save("first")
    send saved = save("second")
  action repair:
    divisor = 1
  view:
    column:
      button "Save" press=submit
      button "Repair" press=repair
      text \`\${handled} / \${failed(saved)} / \${witness}\` testId="status"
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(async () => {
      const {exact} = document.body;
      const [save, repair] = document.querySelectorAll('button');
      const settled = () => new Promise(resolve => setTimeout(resolve, 0));
      const seen = () => [document.querySelector('[data-testid=status]').textContent, exact.work.length];
      save.click();
      exact.deliver(exact.capabilities[0], {status:500, body:'', headers:[]});
      await settled();
      const refused = seen();
      repair.click();
      await settled();
      return [refused, seen()];
    })).toEqual([['0 / false / 1', 1], ['1 / false / 1', 2]]);
  });
}, 30000);

test('a refused action opens no window', async () => {
  const source = `routes nav:
  home "/" render=build
  other "/other" render=build
component App:
  state items: number[2] = [0]
  action add:
    openWindow("/other")
    items = items.concat([1])
  view:
    column:
      button "Add" press=add
      text \`\${items.length} \${top(nav).url}\` testId="count"
`;
  await exerciseSource(source, [[], ['--dev']], async (page, {click}) => {
    await page.addInitScript(() => {
      self.opened = [];
      window.open = url => { self.opened.push(url); return null; };
    });
    await page.goto('https://app.test/');
    for (let i = 0; i < 2; i++) {
      await click('Add');
      expect(await page.evaluate(() => self.opened)).toEqual(['/other']);
      expect(await page.getByTestId('count').textContent()).toBe('2 /');
    }
  });
}, 20000);

test('a bound field edits the latest draft and keeps the other field', async () => {
  const source = readFileSync(new URL('../../apps/apple-fields/draft.contract', import.meta.url));
  await exerciseSource(source, [[], ['--dev']], async (page, {click, edit, show}) => {
    await page.goto('https://app.test/');
    await show('cat 猫');
    await click('Flip');
    await show('cat 犬');
    await edit('Word').fill('dog');
    await show('dog 犬');
    expect(await edit('Back').inputValue()).toBe('犬');
    await edit('Back').fill('子犬');
    await show('dog 子犬');
    expect(await edit('Front').inputValue()).toBe('dog');
    await edit('Front').fill('puppy');
    await show('puppy 子犬');
    expect(await edit('Word').inputValue()).toBe('puppy');
  });
}, 20000);

test('a bound numeric field refuses a non-finite edit and accepts the next edit', async () => {
  const source = `routes nav:
  home "/" render=build
type Draft = { amount: number }
component App:
  state draft = Draft(amount=6)
  view:
    column:
      Amount(bind=draft.amount)
      text \`Amount \${draft.amount}\` testId="result"
component Amount(value: number, edit: action(number)):
  bind value = edit
  view:
    column:
      button "Divide" press=edit(value / 0)
      button "Halve" press=edit(value / 2)
`;
  await exerciseSource(source, [[], ['--dev']], async (page, {click, show}) => {
    await page.goto('https://app.test/');
    await click('Divide');
    expect(await page.getByTestId('result').textContent()).toBe('Amount 6');
    await click('Halve');
    await show('Amount 3');
  });
}, 20000);

test('only the sending editor observes a save after closing and reopening', () =>
  exercise('conditional-editor', async (page, {click, edit}) => {
    await page.addInitScript(() => {
      window.saves = [];
      window.fetch = (url, {signal, body}) => new Promise(resolve => {
        saves.push({signal, title:JSON.parse(body).title, answer(status, ok) {
          resolve(Response.json({ok}, {status}));
        }});
      });
    });
    const title = edit('Title');
    const status = page.getByTestId('status');
    const save = async text => {
      await title.fill(text);
      await click('Save');
      expect(await status.textContent()).toBe('true|false|empty');
    };
    const reopen = async () => {
      await click('Edit');
      expect(await title.count()).toBe(0);
      await click('Edit');
      expect(await title.inputValue()).toBe('');
      expect(await status.textContent()).toBe('false|false|empty');
    };
    for (const success of [true, false]) {
      await page.goto('https://app.test/');
      await save('A');
      await reopen();
      await save('B');
      expect(await page.evaluate(() => saves.map(s => [s.title, s.signal.aborted])))
        .toEqual([['A', false], ['B', false]]);
      await page.evaluate(success => saves[0].answer(success ? 200 : 500, true), success);
      expect(await title.inputValue()).toBe('B');
      expect(await status.textContent()).toBe('true|false|empty');
      await page.evaluate(success => saves[1].answer(success ? 500 : 200, true), success);
      if (success) {
        expect(await title.inputValue()).toBe('retry');
        expect(await status.textContent()).toBe('false|true|empty');
        await reopen();
      } else {
        expect(await title.count()).toBe(0);
        await click('Edit');
      }
      await save('C');
      await page.evaluate(() => saves[2].answer(200, false));
      expect(await status.textContent()).toBe('false|false|false');
      await reopen();
      await save('D');
      await click('Clear');
      expect(await page.evaluate(() => saves[3].signal.aborted)).toBe(true);
      expect(await status.textContent()).toBe('false|false|empty');
    }
  }), 30000);

const editor = readFileSync(new URL('./routes/conditional-editor.contract', import.meta.url), 'utf8');

test('a conditional editor preserves the last root writer’s refresh on cancellation', async () => {
  const source = `source read() -> string:
  url "https://save.example/list"
source write(title: string) -> string:
  url "https://save.example/{title}"
  method "POST"
component App:
  resource latest = read() as shape string
  mutation first as shape string refreshes latest
  mutation last as shape string refreshes latest
  state open = true
  action sendBoth:
    send first = write("first")
    send last = write("last")
  action cancel:
    last = none
  view:
    column:
      button "Send" press=sendBoth
      button "Cancel" press=cancel
      text latest
      if open:
        Editor()
component Editor:
  mutation saved as shape string
  action save:
    send saved = write("editor")
  view:
    button "Save" press=save
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const [send, cancel] = document.querySelectorAll('button');
      exact.deliver(exact.capabilities[0], {status:200, body:'"initial"'});
      send.click();
      exact.deliver(exact.capabilities[1], {status:500, body:''});
      const before = exact.work.length;
      cancel.click();
      return [before, exact.cancelled, exact.work.map(w => new URL(w.url).pathname)];
    })).toEqual([3, [3], ['/list', '/first', '/last', '/list']]);
  });
}, 30000);

test('an editor reads its list again after it cancels its save', async () => {
  const source = `source read() -> string:
  url "https://save.example/list"
source write(title: string) -> string:
  url "https://save.example/{title}"
  method "POST"
component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" press=toggle
      if open:
        Editor()
component Editor:
  resource latest = read() as shape string
  mutation saved as shape string refreshes latest
  action save:
    send saved = write("editor")
  action clear:
    saved = none
  view:
    column:
      button "Save" press=save
      button "Clear" press=clear
      text latest
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const press = i => document.querySelectorAll('button')[i].click();
      const cancel = () => {
        press(1);
        press(2);
      };
      cancel();
      press(0);
      press(0);
      cancel();
      return exact.work.map(w => new URL(w.url).pathname);
    })).toEqual(['/list', '/editor', '/list', '/list', '/editor', '/list']);
  });
}, 30000);

test('parallel replies from the previous editor leave pending and failed saves alone', async () => {
  const source = editor.replace('Reply then done', 'Reply parallel').replace('disabled=pending(saved) ', '');
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://example.invalid/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const [edit, save] = document.querySelectorAll('button');
      save.click();
      save.click();
      edit.click();
      edit.click();
      document.querySelectorAll('button')[1].click();
      const reply = (index, status) => {
        exact.deliver(exact.capabilities[index], {status, body:'{"ok":true}'});
        return [document.querySelector('[data-testid=status]').textContent, document.querySelector('input').value];
      };
      return [reply(0, 500), reply(2, 500), reply(1, 200)];
    })).toEqual([['true|false|empty', ''], ['false|true|empty', 'retry'], ['false|true|empty', 'retry']]);
  });
}, 30000);

test('a detached queued header failure lets the next editor send without running the old handler', async () => {
  const source = editor.replace('Reply then done', 'Reply queue then done')
    .replace('    body json', '    header "X-Title" "{title}"\n    body json')
    .replace('    send saved = store.save(title)', `    send saved = store.save(title)
    if title == "A":
      send saved = store.save("bad\\nheader")`);
  await exerciseSource(source, [['--dev']], async (page, {click, edit}) => {
    await page.route('https://example.invalid/**', () => {});
    await page.goto('https://app.test/');
    await edit('Title').fill('A');
    await click('Save');
    await click('Edit');
    await click('Edit');
    await edit('Title').fill('B');
    await click('Save');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const before = exact.work.length;
      exact.deliver(exact.capabilities[0], {status:200, body:'{"ok":true}'});
      const titles = exact.work.map(w => new Headers(w.headers).get('X-Title'));
      return [before, titles, document.querySelector('[data-testid=status]').textContent];
    })).toEqual([1, ['A', 'B'], 'true|false|empty']);
    expect(await edit('Title').inputValue()).toBe('B');
  });
}, 30000);

for (const [build, flags] of [['release', []], ['development', ['--dev']]]) {
  for (const initiallyOpen of [true, false]) {
    const state = initiallyOpen ? 'already detached' : 'still pending';
    test(`login resets an editor whose save is ${state} in ${build}`, async () => {
      const manifest = JSON.parse(readFileSync(new URL('./auth-cookie/app.json', import.meta.url)));
      const source = 'type Account = { state: string, subject: string, error: string }\n' +
        editor.replace('  state editing = true', `  resource account = exactAccount() as shape Account\n  state editing = ${initiallyOpen}`)
          .replace('      if editing:', '      text account.subject\n      if editing:');
      await exerciseSource(source, [flags], async (page, {click, show}) => {
        await page.route('https://example.invalid/**', () => {});
        await signIn(page, show);
        if (!initiallyOpen) await click('Edit');
        await click('Save');
        const status = page.getByTestId('status');
        expect(await status.textContent()).toBe('true|false|empty');
        if (initiallyOpen) {
          await click('Edit');
          await click('Edit');
          expect(await status.textContent()).toBe('false|false|empty');
        }
        await page.evaluate(() => {
          dispatchEvent(new PageTransitionEvent('pagehide', {persisted:true}));
          dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true}));
        });
        await show('reader2');
        expect(await status.count()).toBe(initiallyOpen ? 1 : 0);
        if (!initiallyOpen) await click('Edit');
        expect(await status.textContent()).toBe('false|false|empty');
      }, manifest);
    }, 30000);
  }

  for (const owner of ['root', 'conditional']) {
    for (const {problem, header, handler} of [
      {problem:'an invalid header', header:true},
      {problem:'an invalid header with a handler', header:true, handler:true},
      {problem:'a refused width'},
    ]) {
      test(`${owner} queue sends B after ${problem} in ${build}`, async () => {
        const requests = [];
        const first = Promise.withResolvers();
        const second = Promise.withResolvers();
        const server = Bun.serve({hostname:'127.0.0.1', port:0, async fetch(request) {
          const title = request.headers.get('X-Title') ?? (await request.json()).title;
          requests.push(title);
          if (title === 'A') {
            await first.promise;
            return Response.json(header ? 24 : -1);
          }
          await second.promise;
          return Response.json(42);
        }});
        const child = `  state editing = true
  action toggle:
    editing = !editing
  view:
    column:
      button "Edit" press=toggle
      if editing:
        Editor()
component Editor:
`;
        const source = `api store:
  url "${server.url.origin}"
  source save(title: string) -> number:
    post "/notes"
    body json${header ? '\n    header "X-Title" "{title}"' : ''}
component App:
${owner === 'conditional' ? child : ''}  state handled = 0
  mutation saved as shape number queue${handler ? '\n    on failed(e):\n      handled = handled + 1' : ''}
  action first:
    send saved = store.save("A")${header ? '\n    send saved = store.save("bad\\nheader")' : ''}
  action second:
    send saved = store.save("B")
  view:
    column:
      button "Save A" press=first
      button "Save B" press=second
      text handled.toString() testId="handled"
      text \`\${pending(saved)}|\${failed(saved)}|\${match saved { case some(v) => v, case none => 0 }}\` width=(match saved { case some(v) => v, case none => 20 })
`;
        try {
          await exerciseSource(source, [flags], async (page, {serve, click, show}) => {
            await page.route(server.url.origin + '/**', route =>
              route.request().method() === 'POST' ? route.continue() : serve(route));
            await page.goto(server.url.href);
            await click('Save A');
            if (header && owner === 'conditional') {
              await click('Edit');
              await click('Edit');
            }
            await click('Save B');
            await show('true|false|0');
            const sendingB = page.waitForRequest(request => request.method() === 'POST' &&
              (request.headers()['x-title'] ?? request.postDataJSON().title) === 'B');
            first.resolve();
            await sendingB;
            const previous = header && owner === 'root' ? 24 : 0;
            await show(`true|false|${previous}`);
            expect(await page.getByTestId('handled').textContent()).toBe(handler && owner === 'root' ? '1' : '0');
            second.resolve();
            await show('false|false|42');
            expect(requests).toEqual(['A', 'B']);
            if (header) {
              await click('Save A');
              await show('false|true|24');
              expect(requests).toEqual(['A', 'B', 'A']);
            }
          });
        } finally {
          first.resolve();
          second.resolve();
          server.stop(true);
        }
      }, 30000);
    }
  }
}

test('retiring an editor drops deferred handlers and keeps outstanding saves bounded', async () => {
  await exerciseSource(editor, [['--dev']], async page => {
    await page.route('https://example.invalid/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      exact.deferLanding = true;
      const press = name => [...document.querySelectorAll('button')].find(b => b.textContent === name).click();
      const reopen = () => { press('Edit'); press('Edit'); };
      const reply = (i, status) => exact.deliver(exact.capabilities[i], {status, body:'{"ok":true}'});
      for (const [i, status] of [200, 500].entries()) {
        press('Save');
        reply(i, status);
        reopen();
        exact.land();
      }
      const title = document.querySelector('input').value;
      for (let i = 0; i < 64; i++) {
        press('Save');
        reopen();
      }
      press('Save');
      const limit = exact.verdict;
      const first = reply(2, 200);
      press('Save');
      const accepted = exact.verdict;
      press('Clear');
      return [title, limit, first, accepted, exact.work.length, exact.cancelled, reply(2, 200)];
    })).toEqual(['', 'CommitRefused', 'Accepted', 'Accepted', 67, [67], 'Consumed']);
  });
}, 30000);

test('a queued save keeps its position and refreshes the reopened editor', async () => {
  const source = `source read() -> string:
  url "https://save.example/list"
source write(title: string) -> string:
  url "https://save.example/{title}"
  method "POST"
component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" press=toggle
      if open:
        Editor()
component Editor:
  resource latest = read() as shape string
  mutation saved as shape string queue refreshes latest
  action save:
    send saved = write("first")
    send saved = write("second")
  view:
    column:
      button "Save" press=save
      text \`\${latest}|\${pending(saved)}|\${match saved { case some(v) => v, case none => "" }}\` testId="status"
`;
  await exerciseSource(source, [['--dev']], async page => {
    await page.route('https://save.example/**', () => {});
    await page.goto('https://app.test/');
    expect(await page.evaluate(() => {
      const {exact} = document.body;
      const [toggle, save] = document.querySelectorAll('button');
      const status = () => document.querySelector('[data-testid=status]').textContent;
      const reply = (i, value) => exact.deliver(exact.capabilities[i], {status:200, body:JSON.stringify(value)});
      save.click();
      toggle.click();
      toggle.click();
      const clean = status();
      document.querySelectorAll('button')[1].click();
      reply(1, 'old');
      reply(3, 'refreshed');
      const first = status();
      reply(4, 'old');
      const second = status();
      reply(6, 'current');
      return [clean, first, second, status(), exact.work.map(w => new URL(w.url).pathname)];
    })).toEqual(['|false|', 'refreshed|true|', 'refreshed|true|', 'refreshed|true|current',
      ['/list', '/first', '/list', '/list', '/second', '/list', '/first', '/list', '/second']]);
  });
}, 30000);

test('editor steps use their own list on cold entry, app Back and dismissal', () =>
  exerciseSource(readFileSync(new URL('../../contract/tests/fixtures/editor-steps.contract', import.meta.url)), [[], ['--dev']], async (page, {click, show}) => {
    await page.route('https://outside.test/', route => route.fulfill({contentType:'text/html', body:'Outside'}));
    for (const list of ['cards', 'archive']) {
      const base = 'https://app.test/' + list, editor = base + '/7/edit', sentence = editor + '/sentence';
      await page.goto('https://outside.test/');
      await page.goto(sentence);
      await show('Sentence 7');
      await page.goBack();
      await page.waitForURL('https://outside.test/');
      await page.goto(sentence);
      await show('Sentence 7');
      await click('Back');
      await page.waitForURL(editor);
      const link = page.getByRole('link', {name:'Sentence'});
      expect(await link.evaluate(a => a.href)).toBe(sentence);
      await link.click();
      await page.waitForURL(sentence);
      await click('Back');
      await page.waitForURL(editor);
      await click('Pick');
      await page.waitForURL(editor + '/picker');
      await click('Done');
      await page.waitForURL(editor);
      await click('Close');
      await page.waitForURL(base);
      await show(list === 'cards' ? 'Cards' : 'Archive');
    }
  }, {...edits, web_routes:{client_shell:true}}), 30000);
