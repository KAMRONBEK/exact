import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {heading, prose, publishedPages} from './support/published-pages.mjs';

const {newPage, publish, published} = publishedPages();

const depth = '      text `Depth ${depth(nav)}`';
// The guard reads a list, which the page keeps in a cache of its script.
const guarded = field => `routes nav:
  home "/"
  private "/private"
    when drafts == [saved] else redirect home
  denied "/denied"
    when drafts == ["b"] else redirect home
component App:
  state draft = "a"
  state saved = "a"
  derive drafts = [draft]
  action keep:
    draft = saved
  view:
    column:
${field}      text drafts.join(",")
      if top(nav).name == "home":
        h1 "Home"
      if top(nav).name == "private":
        h1 "Private"
      if top(nav).name == "denied":
        h1 "Denied"
component Counter():
  state count = 0
  action add:
    count = count + 1
  view:
    button \`\${count}\` press=add
`;
for (const [what, name, field] of [
  ['a page whose components have state', 'guard-state', '      Counter()\n      Counter()\n'],
  ['a page with a field', 'guard-field', '      input blur=keep aria-label="Draft"\n'],
]) published(`a guard over a derived list opens and refuses ${what}`, name, guarded(field), '/private',
  async page => {
    await heading(page, 'Private');
    await page.goto(new URL('/denied', page.url()).href);
    await heading(page, 'Home');
  });

const follow = `  action follow(url: string):
    nav = go(nav, url)
`;
for (const [kind, name, {read = '', next = '', pages = '', plain}] of [
  ['', '', {}],
  [' that reads the router', '-router', {read: '        text nav.tab\n', next: ' ?next: string = ""'}],
  [' in an app without a navigate handler', '-plain', {plain: true, pages: '  article "/a/:slug" render=build pages=["intro"]\n'}],
]) published(`a guard decides every visit to a page${kind}`, `guard-visits${name}`, `routes nav:
  home "/" render=request
  private "/private" render=request
    when allowed else redirect login
  item "/item/:id"
    when allowed else redirect login
${pages}  login "/login"${next} render=request
component App:
  state allowed = false
  state count = 0
  action allow:
    allowed = true
  action leave:
    allowed = false
  action add:
    count = count + 1
${plain ? '' : follow}  view:
    column${plain ? '' : ' navigationKey=`${top(nav).id}` navigate=follow'}:
      if top(nav).name == "home":
        h1 "Home"
        button \`Add \${count}\` press=add
        button "Allow" press=allow
      if top(nav).name == "private":
        h1 "Private"
${read}      if top(nav).name == "item":
        h1 "Item"
        button "Leave" press=leave
${read}      if top(nav).name == "login":
        h1 "Login"
        button "Allow" press=allow
      text \`Count \${count}\`
      link "Open" href="/private"
      link "Show" href="/item/7"
`, '/',
  async page => {
    const origin = page.url();
    const button = name => page.getByRole('button', {name}).click();
    const link = name => page.getByRole('link', {name}).click();
    const refused = async () => {
      await heading(page, 'Login');
      expect(await page.getByRole('heading').allTextContents()).toEqual(['Login']);
      expect(new URL(page.url()).pathname).toBe('/login');
    };
    const home = async () => {
      await page.goto(new URL('/', page.url()).href);
      // The page follows links itself once this module is there.
      if (await page.evaluate("typeof regionPress === 'string'")) await page.evaluate('import(regionPress).then(() => {})');
      await button('Add 0');
    };
    for (const path of ['/private', '/item/7', '/private#part']) {
      // A document is loaded each time, also where only the fragment differs.
      await page.goto('about:blank');
      await page.goto(new URL(path, origin).href);
      await refused();
    }
    if (next) expect(page.url()).toEndWith('/login?next=%2Fprivate%23part');
    await home();
    await link('Open');
    await refused();
    await page.goBack();
    await heading(page, 'Home');
    await link('Show');
    await refused();
    await button('Allow');
    await link('Open');
    await heading(page, 'Private');
    await page.getByText('Count 1', {exact: true}).waitFor();
    await link('Show');
    await heading(page, 'Item');
    await page.goBack();
    await heading(page, 'Private');
    await page.goForward();
    await heading(page, 'Item');
    await button('Leave');
    await refused();
    await page.goBack();
    expect(await page.getByRole('heading', {name: /Private|Item/}).count()).toBe(0);
    await page.evaluate(() => {
      const home = navigation.entries().find(entry => new URL(entry.url).pathname === '/');
      return navigation.traverseTo(home.key).finished.then(() => {});
    });
    await heading(page, 'Home');
    await page.getByText('Count 1', {exact: true}).waitFor();
    // The guard turns before the page that it names was ever shown.
    await home();
    await button('Allow');
    await link('Show');
    await heading(page, 'Item');
    await button('Leave');
    await refused();
    await page.getByText('Count 1', {exact: true}).waitFor();
  });

published('an action opens a page and allows it, and Back skips a refused visit', 'guard-enter', `routes nav:
  home "/" render=client
  private "/private" render=client
    when allowed else redirect login
  login "/login" render=client
component App:
  state allowed = false
  action enter:
    nav = go(nav, "/private")
    allowed = true
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "Private" href="/private"
      button "Enter" press=enter
`, '/', async page => {
    await page.getByRole('link', {name: 'Private'}).click();
    await heading(page, 'login');
    await page.goBack();
    await heading(page, 'home');
    expect(new URL(page.url()).pathname).toBe('/');
    await page.getByRole('button', {name: 'Enter'}).click();
    await heading(page, 'private');
  });

published('a refused page stays hidden while the guard of the page below it waits', 'guard-below', `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  home "/" render=client
    when session.signedIn else redirect login
  private "/private" render=client
    when allowed else redirect login
  help "/help" render=client
  login "/login" render=client
component App:
  state allowed = false
  resource session = getSession() as shape Session else empty()
  action open(url: string):
    nav = push(nav, url)
  view:
    column:
      h1 top(nav).name
      button "Help" press=open("/help")
      button "Private" press=open("/private")
`, '/', async page => {
    const answer = Promise.withResolvers();
    await page.route('https://session.invalid/session', async route => {
      await answer.promise;
      await route.fulfill({json: {signedIn: true}, headers: {'access-control-allow-origin': '*'}});
    });
    await page.goto(new URL('/help', page.url()).href);
    await page.getByRole('button', {name: 'Private'}).click();
    await page.waitForFunction(() => location.pathname !== '/help');
    expect(await page.getByRole('heading', {name: 'private'}).count()).toBe(0);
    answer.resolve();
    await heading(page, 'login');
  });

published('a page opens after a reset if a function of app.ts answers its guard', 'guard-reset-local', `routes nav:
  home "/" render=request
  private "/private" render=request
    when who == "member" else redirect home
component App:
  resource who = role() as shape string else empty()
  action restart:
    nav = reset(nav, "/private")
  view:
    column:
      h1 top(nav).name
      text \`Visit \${top(nav).id}\` testId="visit"
      button "Restart" press=restart
`, '/private', async page => {
  await heading(page, 'private');
  const visit = await page.getByTestId('visit').textContent();
  await page.getByRole('button', {name: 'Restart'}).click();
  await page.waitForFunction(visit => document.querySelector('[data-testid="visit"]')?.textContent !== visit, visit);
  await heading(page, 'private');
}, [], {'app.ts': 'export function role() { return "member" }'});

published('a page stays hidden while the guard of the page around it waits', 'guard-around', `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  tab home "/" render=client
  tab account "/account" render=client:
    when session.signedIn else redirect login
    detail "/detail" render=client
  login "/login" render=client
component App:
  resource session = getSession() as shape Session else empty()
  view:
    column:
      h1 top(nav).name
`, '/', async page => {
  const answer = Promise.withResolvers();
  await page.route('https://session.invalid/session', async route => {
    await answer.promise;
    await route.fulfill({json: {signedIn: true}, headers: {'access-control-allow-origin': '*'}});
  });
  await page.goto(new URL('/detail', page.url()).href);
  await page.locator('h1').waitFor({state: 'detached'});
  answer.resolve();
  await heading(page, 'detail');
});

for (const [what, name, tab] of [['', 'guard-no-action', ''], [' with tabs', 'guard-no-action-tabs', 'tab ']])
  published(`a login page hides the refused page under it in an app without actions${what}`, name, `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  ${tab}home "/" render=client Home
    when session.signedIn else redirect login
  ${tab}help "/help" render=client Help
  login "/login" render=client Login
component App:
  resource session = getSession() as shape Session else empty()
  view:
    column:
      outlet
component Home:
  view:
    h1 "Home"
component Help:
  view:
    h1 "Help"
component Login:
  view:
    h1 "Login"
`, '/', async page => {
    await page.route('https://session.invalid/session', route => route.fulfill({json: {signedIn: false},
      headers: {'access-control-allow-origin': '*'}}));
    await page.goto(page.url());
    await heading(page, 'Login');
    expect(await page.locator('h1').filter({visible: true}).allTextContents()).toEqual(['Login']);
  });

published('Back leads to the page before a refused one in an app with one tab', 'guard-one-tab', `routes nav:
  tab home "/" render=client:
    list "/list" render=client
    private "/private" render=client
      when allowed else redirect login
    login "/login" render=client
component App:
  state allowed = false
  action open(url: string):
    nav = go(nav, url)
  view:
    column:
      h1 top(nav).name
      button "List" press=open("/list")
      button "Private" press=open("/private")
`, '/', async page => {
    await page.getByRole('button', {name: 'List'}).click();
    await heading(page, 'list');
    await page.getByRole('button', {name: 'Private'}).click();
    await heading(page, 'login');
    await page.goBack();
    await heading(page, 'list');
  });

published('a refused visit opens a login page that is a tab in its tab', 'guard-other-tab', `routes nav:
  tab home "/" render=client:
    list "/list" render=client
    private "/private" render=client
      when allowed else redirect login
  tab login "/login" render=client
component App:
  state allowed = false
  action open(url: string):
    nav = go(nav, url)
  action home:
    nav = select(nav, "home")
  view:
    column:
      h1 top(nav).name
      button "List" press=open("/list")
      button "Private" press=open("/private")
      button "Home" press=home
`, '/', async page => {
    await page.getByRole('button', {name: 'List'}).click();
    await heading(page, 'list');
    await page.getByRole('button', {name: 'Private'}).click();
    await heading(page, 'login');
    await page.getByRole('button', {name: 'Home'}).click();
    await heading(page, 'list');
  });

published('the page that a guard names is asked for the address it opens at', 'guard-hops', `routes nav:
  home "/" render=client
  private "/private" render=client
    when "no" == "yes" else redirect invite
  invite "/invite" render=client
    when fragment(top(nav)) != "" else redirect login
  login "/login" ?next: string = "" render=client
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "Private" href="/private#ticket"
`, '/', async page => {
    await page.getByRole('link', {name: 'Private'}).click();
    await heading(page, 'login');
    expect(new URL(page.url()).search).toBe('?next=%2Fprivate%23ticket');
    await page.goBack();
    await heading(page, 'home');
  });

published('a page waits until its own guard has read the browser and a server', 'guard-reads', `type Page = {
  onLine: bool,
}
type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  tab home "/" render=client
  tab private "/private" render=client
    when page.onLine && session.signedIn else redirect home
component App:
  resource page = exactPage() as shape Page
  resource session = getSession() as shape Session else empty()
  view:
    column:
      h1 top(nav).name
`, '/', async page => {
    const asked = Promise.withResolvers(), answer = Promise.withResolvers();
    await page.route('https://session.invalid/session', async route => {
      asked.resolve();
      await answer.promise;
      await route.fulfill({json: {signedIn: true}, headers: {'access-control-allow-origin': '*'}});
    });
    await page.reload();
    await asked.promise;
    await heading(page, 'home');
    await page.goto(new URL('/private', page.url()).href);
    await page.getByRole('heading').waitFor({state: 'detached'});
    answer.resolve();
    await heading(page, 'private');
  });

published('a page that only a guard opens has its keys and its styles', 'guard-named', `routes nav:
  home "/" render=client
  private "/private" render=client
    when allowed else redirect home
component App:
  state allowed = false
  state part = "one"
  action choose(name: string):
    part = name
  view:
    column:
      h1 top(nav).name
      if top(nav).name == "home":
        row role="tablist" aria-label="Parts":
          button "One" role="tab" aria-selected=(part == "one") press=choose("one")
          button "Two" role="tab" aria-selected=(part == "two") press=choose("two")
        list listStyle="inset-grouped" testId="list":
          section:
            row:
              text part
`, '/', async page => {
    const styles = () => page.getByTestId('list').evaluate(list => [list, ...list.querySelectorAll('*')].map(node =>
      Array.from(getComputedStyle(node), name => `${name}:${getComputedStyle(node).getPropertyValue(name)}`).join(';')));
    const own = await styles();
    await page.goto(new URL('/private', page.url()).href);
    await heading(page, 'home');
    expect(await styles()).toEqual(own);
    await page.getByRole('tab', {name: 'One'}).focus();
    await page.keyboard.press('ArrowRight');
    await page.waitForFunction(() => document.activeElement.textContent === 'Two');
  });

// A document is published with its route's own view. The page that a guard names adopts none of it.
const many = Array.from({length: 60}, (_, i) => i);
// A page of this length that reads from a server starts in steps.
const longest = Array.from({length: 1200}, (_, i) => `      text "Row ${i}"\n`).join('');
// In the release the login page has a file of its own, so its first drawing is taken back and tried again.
published('a part of a page is in `next` if a server refuses the page later', 'refused-file-part', `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  home "/" render=client
  private "/private" render=client
    when session.signedIn else redirect login
  login "/login" ?next: string = "" render=client
component App:
  resource session = getSession() as shape Session else empty()
  mutation saved as shape Session
  action save:
    send saved = getSession()
  view:
    column:
      if top(nav).name == "home":
        h1 "home"
      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        h1 "login"
${many.slice(20).map(i => `        button "Field ${i} of the login page" press=save\n`).join('')}${many.map(i => `      text "Row ${i}"\n`).join('')}`, '/', async (page, mode) => {
  const answer = Promise.withResolvers();
  let files = 0;
  await page.route('https://session.invalid/session', async route => {
    await answer.promise;
    await route.fulfill({json: {signedIn: false}, headers: {'access-control-allow-origin': '*'}});
  });
  await page.route('**/*.js', async route => {
    const response = await route.fetch();
    files += (await response.text()).includes('Field 20 of the login page');
    await route.fulfill({response});
  });
  await page.goto(new URL('/private#part', page.url()).href);
  answer.resolve();
  await heading(page, 'login');
  expect(page.url()).toEndWith('/login?next=%2Fprivate%23part');
  expect(files).toBe(mode === 'release' ? 1 : 0);
});

for (const [what, name, render, view, read = '', types = ''] of [
  ['with many buttons', 'refused-buttons', 'client',
    '      h1 top(nav).name\n' + many.map(i => `      button "Row ${i}" press=open\n`).join('')],
  ['with many equal rows', 'refused-rows', 'request',
    '      h1 top(nav).name\n      button "Go" press=open\n' + many.map(i => `      text "Row ${i}"\n`).join('')],
  ['with other elements in the same places', 'refused-places', 'request', `      input aria-label="Note" value=note input=edit
      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        link "login" href="/"
`],
  ['with a server read and very many rows', 'refused-read', 'client', `      h1 top(nav).name
      for item in items key=item:
        text \`Item \${item}\`
${longest}`, '  resource items = loadItems() as shape number[] else empty()\n'],
  ...['', '      text page.navigationType\n'].map(reading => [
    `with a file for the view of the named page${reading && ' and a reading of the browser'}`,
    reading ? 'refused-file-reading' : 'refused-file', 'client', `${reading}      if top(nav).name == "home":
        h1 "home"
      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        h1 "login"
${many.slice(20).map(i => `        button "Field ${i} of the login page" press=save\n`).join('')}${many.map(i => `      text "Row ${i}"\n`).join('')}`,
    `${reading && '  resource page = exactPage() as shape Page\n'}  mutation saved as shape number[]
  action save:
    send saved = loadItems()
`, reading && 'type Page = { navigationType: string }\n']),
  // The state starts from the first reading of the browser, not from the empty one before it.
  ['with a component that keeps its first reading', 'refused-state', 'request', `      if top(nav).name == "private":
        h1 "private"
      if top(nav).name == "login":
        Reading(ready=page.navigationType != "")
component Reading(ready: bool):
  state initial = ready
  view:
    h1 (initial ? "login" : "early")
`, '  resource page = exactPage() as shape Page\n', 'type Page = { navigationType: string }\n'],
]) published(`a refused page ${what} leaves nothing behind`, name, `${types}${read.includes('loadItems') ? `source loadItems() -> number[]:
  url "https://items.invalid/items"
` : ''}routes nav:
  home "/" render=${render}
  private "/private" render=${render}
    when allowed else redirect login
  login "/login" render=${render}
component App:
  state allowed = false
  state note = ""
${read}  action edit(value: string):
    note = value
  action open:
    nav = go(nav, "/private")
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${view}`, '/private', async (page, mode) => {
  const main = page.locator('h1, a');
  const onlyLogin = async () => {
    await main.filter({hasText: 'login'}).waitFor();
    expect(await main.allTextContents()).toEqual(['login']);
    expect(new URL(page.url()).pathname).toBe('/login');
  };
  await onlyLogin();
  if (mode === 'development' || !name.startsWith('refused-file')) return;
  // The same visit while the login page's file fails to load once, and while the fragment changes
  // before that file arrives.
  for (const trouble of ['lost', 'moved']) {
    let met = false;
    await page.route('**/*.js', async route => {
      const response = await route.fetch();
      if (!met && (await response.text()).includes('Field 20 of the login page')) {
        met = true;
        if (trouble === 'lost') return route.abort();
        await page.evaluate(() => { location.hash = 'part'; });
      }
      return route.fulfill({response});
    });
    await page.goto(new URL('/private', page.url()).href);
    await onlyLogin();
    expect(met).toBe(true);
    await page.unroute('**/*.js');
  }
});

published('a guard reads the fragment of a link', 'guard-link-part', `routes nav:
  home "/" render=request
  invite "/invite" render=request
    when fragment(top(nav)) != "" else redirect home
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      h1 top(nav).name
      if top(nav).name == "home":
        button \`Count \${count}\` press=more
        link "Invite" href="/invite#ticket"
      if top(nav).name == "invite":
        text fragment(top(nav))
        text nav.tab
`, '/', async page => {
  await page.getByRole('button', {name: 'Count 0'}).click();
  await page.getByRole('button', {name: 'Count 1'}).waitFor();
  await page.getByRole('link', {name: 'Invite'}).click();
  await heading(page, 'invite');
  await page.getByText('ticket', {exact: true}).waitFor();
  expect(page.url()).toEndWith('/invite#ticket');
});

published('a guard does not read the fragment of the page that a link leaves', 'guard-left-part', `routes nav:
  home "/" render=client
  private "/private" render=client
    when fragment(top(nav)) == "" else redirect login
  login "/login" render=client
component App:
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "Private" href="/private"
`, '/#part', async page => {
  await page.getByRole('link', {name: 'Private'}).click();
  await heading(page, 'private');
  await page.goto(new URL('/private#part', page.url()).href);
  await page.reload();
  await heading(page, 'login');
});

for (const [what, name, state] of [['with', 'guard-link-stays', `  state count = 0
  action more:
    count = count + 1
`], ['without', 'guard-link-bare', '']]) {
  published(`a link that a guard refuses keeps the address, ${what} an action`, name, `routes nav:
  home "/" render=client Home
    when "no" == "yes" else redirect login
  other "/other" render=client Other
  login "/login" render=client Login
component App:
${state}  view:
    column:
${state && '      button `Count ${count}` press=more\n'}      outlet
component Home:
  view:
    h1 "home"
component Other:
  view:
    h1 "other"
component Login:
  view:
    column:
      h1 "login"
      link "Other" href="/other"
`, '/', async page => {
    await heading(page, 'login');
    // The first page is under the other one, and its guard refuses it.
    await page.getByRole('link', {name: 'Other'}).click();
    await page.waitForFunction(() => !navigation.transition && location.pathname === '/login');
    await heading(page, 'login');
  });
}

for (const [what, name, routes, paths] of [
  ['of a visitor', 'guard-sheet-page', `home "/" render=client Home`, ['/private']],
  ['of an app', 'guard-sheet-first', `home "/" render=client Home:
    when session.signedIn else redirect login`, ['/', '/private']],
  ['of a tab', 'guard-sheet-tab', `tab home "/" render=client Home
  tab account "/account" render=client Private:
    when session.signedIn else redirect login
    detail "/account/detail" render=client Private`, ['/', '/account', '/account/detail']],
]) published(`a modal login page instead of the first page ${what} is a page`, name, `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/session"
routes nav:
  ${routes}
  private "/private" render=client Private:
    when session.signedIn else redirect login
  login "/login" modal render=client Login
component App:
  resource session = getSession() as shape Session else empty()
  view:
    column:
      outlet
component Home:
  view:
    column:
      h1 "home"
      link "Private" href="/private"
component Private:
  view:
    h1 "private"
component Login:
  view:
    column:
      h1 "login"
`, '/', async page => {
  await page.route('https://session.invalid/**', route => route.fulfill({
    json: {signedIn: false}, headers: {'access-control-allow-origin': '*'},
  }));
  const login = async sheets => {
    await page.getByRole('heading', {name: 'login'}).waitFor();
    expect(page.url()).toEndWith('/login');
    expect(await page.getByRole('dialog').count()).toBe(sheets);
  };
  for (const path of paths) {
    await page.goto(new URL(path, page.url()).href);
    await login(0);
  }
  if (paths.includes('/')) return;
  // Beside a page that shows, the login page is a sheet.
  await page.goto(new URL('/', page.url()).href);
  await page.getByRole('link', {name: 'Private'}).click();
  await login(1);
  await page.locator('h1', {hasText: 'home'}).waitFor();
});

published('a modal page is a sheet only over a page that was on the screen', 'fresh-sheet', `routes nav:
  home "/" render=client Home
  item "/item" render=client Login
    edit "/item/edit" modal render=client Login
  login "/login" modal render=client Login
component App:
  action out:
    nav = reset(nav, path("login"))
  action sheet:
    nav = push(nav, path("login"))
  action edit:
    nav = open(nav, path("edit"))
  action away:
    nav = back(nav)
  view:
    column:
      outlet
      button "Out" press=out
      button "Sheet" press=sheet
      button "Edit" press=edit
      button "Away" press=away
component Home:
  view:
    column:
      h1 "home"
component Login:
  view:
    column:
      h1 "login"
`, '/', async page => {
  const press = name => page.getByRole('button', {name}).click({force: true});
  for (const [name, sheets, under] of [['Sheet', 1, 'home'], ['Out', 0, 'home'], ['Edit', 0, 'login']]) {
    await page.goto(new URL('/', page.url()).href);
    await press(name);
    await page.waitForURL(name === 'Edit' ? '**/item/edit' : '**/login');
    await page.getByRole('heading', {name: 'login'}).waitFor();
    expect(await page.getByRole('dialog').count()).toBe(sheets);
    // Back shows the page under it, and from there the modal page is a sheet.
    if (sheets) continue;
    await press('Away');
    await page.getByRole('heading', {name: under}).waitFor();
    await press('Sheet');
    await page.waitForURL('**/login');
    expect(await page.getByRole('dialog').count()).toBe(1);
  }
});

published('a page beside a guarded one knows its depth and fragment', 'guard-depth', `routes nav:
  constructor "/" render=request
  item "/item/:id" render=request
  private "/private" render=request
    when "no" == "yes" else redirect constructor
component App:
  view:
    text \`Depth \${depth(nav)} at \${fragment(top(nav))}\`
`, '/item/7#one', async page => {
  await page.getByText('Depth 2 at one', {exact: true}).waitFor();
  await page.evaluate(() => { location.hash = 'two'; });
  await page.getByText('Depth 2 at two', {exact: true}).waitFor();
  await page.goto(new URL('/private', page.url()).href);
  await page.getByText(/^Depth 1 at/).waitFor();
});

// The release gives each page a module of its own.
const modules = `routes nav:
  home "/":
    about "/about"
    item "/items/:id"
      when allowed else redirect about
type Item = { title: string }
source read(id: string) -> Item:
  url "https://items.invalid/{id}"
component App:
  state allowed = false
  derive entry = top(nav)
  derive id = entry.name == "item" ? entry.params.id : ""
  resource item = read(id) when id != "" as shape Item else empty()
  action follow(url: string):
    nav = go(nav, url)
  view:
    column:
      button "About" press=follow("/about")
      h1 entry.name
      if entry.name == "about":
${prose}
      if entry.name == "item":
        text item.title
        text "First view"
      if entry.name == "item":
        text "Second view"
`;
published('a guarded page with modules shows only after its guard is asked', 'guard-modules', modules, '/', async (page, mode) => {
  const url = new URL('/items/a', page.url()).href, files = Promise.withResolvers();
  const shown = () => page.locator('h1').evaluate(node => [node.textContent, node.checkVisibility({opacityProperty: true})]);
  await page.route('**/regions/**', async route => {
    await files.promise;
    await route.fallback();
  });
  // The release fetches its modules after the document has loaded.
  await page.goto(url, {waitUntil: mode === 'release' ? 'load' : 'commit'});
  await page.locator('h1').waitFor({state: 'attached'});
  await page.evaluate(() => new Promise(done => setTimeout(() => requestAnimationFrame(done))));
  expect(await shown()).toEqual(['item', false]);
  files.resolve();
  await heading(page, 'about');
  expect(await shown()).toEqual(['about', true]);
  // A start that fails leaves the page as it was published.
  await page.route('**/regions/**', route => route.abort());
  await page.goto(url);
  await page.waitForFunction(() => document.documentElement.style.opacity === '');
  expect(await shown()).toEqual(['item', true]);
});

published('a refused page that comes back while a file loads opens the page its guard names', 'guard-cached', modules, '/', async page => {
  const waits = Promise.withResolvers(), file = Promise.withResolvers();
  await page.route('**/regions/**', async route => {
    const response = await route.fetch(), body = await response.text();
    if (body.includes('Paragraph 44')) {
      waits.resolve();
      await file.promise;
    }
    await route.fulfill({response, body});
  });
  await page.goto(new URL('/items/a', page.url()).href, {waitUntil: 'commit'});
  await waits.promise;
  await page.evaluate(() => {
    for (const type of ['pagehide', 'pageshow']) dispatchEvent(new PageTransitionEvent(type, {persisted: true}));
  });
  file.resolve();
  await heading(page, 'about');
});

// The server holds back a document's script, so the browser can paint what came before it.
test('a guarded page shows only after its guard is asked', async () => {
  for (const render of ['client', 'request']) for (const allowed of [false, true]) for (const flags of [[], ['--dev']]) {
    const {site} = publish(`guard-paint-${render}-${allowed}`, `routes nav:
  home "/" render=${render}
  private "/private" render=${render}
    when "${allowed}" == "true" else redirect home
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      h1 top(nav).name
      button \`Count \${count}\` press=more
`, ...flags);
    let held;
    const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
      const {pathname} = new URL(request.url);
      if (pathname !== '/private') return new Response(Bun.file(join(site, pathname)));
      const html = await Bun.file(join(site, 'private/index.html')).text(), end = html.lastIndexOf('<script');
      return new Response(new ReadableStream({async start(stream) {
        stream.enqueue(new TextEncoder().encode(html.slice(0, end)));
        await held;
        stream.enqueue(new TextEncoder().encode(html.slice(end)));
        stream.close();
      }}), {headers: {'content-type': 'text/html'}});
    }});
    const url = new URL('/private', server.url).href;
    const visit = async (options, prepare, check) => {
      const page = await newPage(options);
      page.setDefaultTimeout(5000);
      let release;
      held = new Promise(resolve => { release = resolve; });
      const shown = () => page.locator('h1').evaluate(node => [node.textContent,
        node.checkVisibility({opacityProperty: true, visibilityProperty: true})]);
      try {
        await prepare(page);
        await page.goto(url, {waitUntil: 'commit'});
        await page.locator('h1').waitFor({state: 'attached'});
        const before = await shown();
        release();
        await page.waitForLoadState('load');
        await check(before, shown, page);
      } finally {
        release();
        await page.close();
      }
    };
    try {
      // `first` is the page at the moment when the document stops being transparent.
      const watch = page => page.addInitScript(() => new MutationObserver(() => {
        if (document.documentElement?.style.opacity === '') window.first ??= document.querySelector('h1')?.textContent;
      }).observe(document, {attributes: true, attributeFilter: ['style'], subtree: true}));
      await visit({}, watch, async (before, shown, page) => {
        expect(before).toEqual(['private', false]);
        const name = allowed ? 'private' : 'home';
        await heading(page, name);
        expect(await shown()).toEqual([name, true]);
        expect(await page.evaluate(() => window.first)).toBe(name);
      });
      await visit({javaScriptEnabled: false}, () => {}, async before => {
        expect(before).toEqual(['private', true]);
      });
      // A start that fails leaves the page as it was published.
      for (const prepare of [
        page => page.route('**/*.js', route => route.abort()),
        page => page.addInitScript(() => { delete Array.prototype.at; }),
      ]) await visit({}, prepare, async (before, shown, page) => {
        expect(before).toEqual(['private', false]);
        await page.waitForFunction(() => document.documentElement.style.opacity === '');
        expect((await shown())[1]).toBe(true);
      });
    } finally {
      server.stop(true);
    }
  }
}, 120000);

for (const [what, name, home, article] of [
  ['in a branch of their own', 'guard-documents', 'if top(nav).name == "home"', 'elif top(nav).name == "article"'],
  ['in the other branch of the live pages', 'guard-documents-else', 'if top(nav).name != "article"', 'else'],
]) published(`a guarded page beside documents with Markdown ${what}`, name, `routes nav:
  home "/" render=build
  article "/a/:slug" render=build pages=["first", "second"]
  recipe "/r/:slug" render=build pages=["one"]
  private "/private" render=client
    when allowed else redirect home
component App:
  state allowed = true
  state count = 0
  action leave:
    allowed = false
  action more:
    count = count + 1
  view:
    column:
      ${home}:
        h1 top(nav).name
        if top(nav).name == "recipe":
          button \`Count \${count}\` press=more
        if top(nav).name == "private":
          button "Leave" press=leave
      ${article}:
        text(top(nav).params.slug, markup="markdown")
${article === 'else' ? '' : `      else:
        h1 top(nav).name
        if top(nav).name == "recipe":
          button \`Count \${count}\` press=more
        if top(nav).name == "private":
          button "Leave" press=leave
`}`, '/private', async page => {
  await heading(page, 'private');
  await page.getByRole('button', {name: 'Leave'}).click();
  await heading(page, 'home');
  await page.goto(new URL('/r/one', page.url()).href);
  await page.getByRole('button', {name: 'Count 0'}).click();
  await page.getByRole('button', {name: 'Count 1'}).waitFor();
});

for (const [what, name, target, render, allowed = true] of [
  ['the first page', 'guard-document-home', 'home', 'build'],
  ['a live page', 'guard-document-live', 'other', 'client'],
  ['a published page', 'guard-document-built', 'other', 'build'],
  ['at once a page', 'guard-document-opening', 'other', 'client', false],
]) published(`a guard beside documents opens ${what} that the script does not draw`, name, `routes nav:
  home "/" render=build
  article "/a/:slug" render=build pages=["first", "second"]
  other "/other" render=${render}
  private "/private" render=client
    when allowed else redirect ${target}
component App:
  state allowed = ${allowed}
  action leave:
    allowed = false
  view:
    column:
      if top(nav).name != "article":
        if top(nav).name == "home":
          h1 "home"
        if top(nav).name == "other":
          h1 "other"
        if top(nav).name == "private":
          h1 "private"
          button "Leave" press=leave
      else:
        text(top(nav).params.slug, markup="markdown")
`, '/private', async page => {
  if (allowed) {
    await heading(page, 'private');
    await page.getByRole('button', {name: 'Leave'}).click();
  }
  await heading(page, target);
  expect(new URL(page.url()).pathname).toBe(target === 'home' ? '/' : '/other');
});

published('a guard that reads the fragment decides with it', 'guard-fragment', `routes nav:
  home "/" render=request
  invite "/invite" render=request
    when fragment(top(nav)) != "" else redirect home
component App:
  view:
    h1 top(nav).name
`, '/invite#ticket', async page => {
  await heading(page, 'invite');
  await page.goto(new URL('/invite', page.url()).href);
  await heading(page, 'home');
});

for (const [what, name, routes, path] of [
  ['the first page also decides the pages that open above it', 'guard-first', `  home "/" render=request
    when "no" == "yes" else redirect login
  detail "/detail" render=request`, '/detail'],
  ['the first page also decides a fixed page above it', 'guard-first-fixed', `  home "/" render=request
    when "no" == "yes" else redirect login
  detail "/detail" render=build`, '/detail'],
  ['the first page also decides the page for unknown addresses', 'guard-missing', `  home "/" render=request
    when "no" == "yes" else redirect login
  notfound render=build`, '/404.html'],
  ['the first page of a tab also decides the other tabs', 'guard-tab', `  tab detail "/" render=request
  tab account "/account" render=request
    when "no" == "yes" else redirect login`, '/'],
  ['a page above a tab that stands on another page decides', 'guard-nested-tab', `  section "/section" render=build
    tab home "/" render=request
      detail "/detail" render=client
        when "no" == "yes" else redirect login`, '/detail'],
]) published(`a guard on ${what}`, name, `routes nav:
${routes}
  login "/login" render=request
component App:
${follow}  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "First" href="/"
`, path, async page => {
  await heading(page, 'login');
  expect(new URL(page.url()).pathname).toBe('/login');
});

for (const [what, name, routes, path, to, place] of [
  ['above a refused first page', 'guard-under', `  home "/"
    when "no" == "yes" else redirect login
  login "/login"`, '/#part', '/login?next=%2F%23part', 'Depth 2'],
  ['in a tab of its own', 'guard-login-tab', `  tab home "/"
  tab account "/account"
    when "no" == "yes" else redirect login
  tab login "/login"`, '/', '/login?next=%2F', 'Depth 1 login'],
]) published(`a login page ${what} opens once`, name, `routes nav:
${routes}
    ?next: string = ""
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      h1 top(nav).name
      text \`Depth \${depth(nav)}${place.endsWith('login') ? ' \${nav.tab}' : ''}\`
      text \`Visit \${top(nav).id} count \${count}\` testId="visit"
      button "More" press=more
`, path, async page => {
  await heading(page, 'login');
  await page.getByText(place, {exact: true}).waitFor();
  const [, visit] = (await page.getByTestId('visit').textContent()).split(' ');
  await page.getByRole('button', {name: 'More'}).press('Enter');
  await page.getByText(`Visit ${visit} count 1`, {exact: true}).waitFor();
  expect(page.url()).toEndWith(to);
});

const byState = ['allowed', 'allowed = true'], byServer = ['session.signedIn', 'refresh session'];
const inTabs = guard => `  tab home "/" render=client Home
  tab account "/account" render=client Account:
    when ${guard} else redirect login
  login "/login" render=client Login`;
const first = (guard, modal = '') => `  account "/" render=client Account
    when ${guard} else redirect login
  login "/login"${modal} render=client Login`;
for (const [where, name, routes, [guard, enter], paths] of [
  ['in a closed tab', 'refused-tab-state', inTabs, byState, ['/', '/account']],
  ['in a closed tab, by the answer of a server', 'refused-tab-server', inTabs, byServer, ['/', '/account']],
  ['under the login page', 'refused-first', first, byServer, ['/', '/login']],
  ['behind a modal login page', 'refused-modal', guard => first(guard, ' modal'), byState, ['/', '/login']],
]) published(`a refused page has no view and no request ${where}`, name, `type Session = {
  signedIn: bool,
  name: string,
}
source getSession() -> Session:
  url "https://session.invalid/session"
source getProfile() -> Session:
  url "https://session.invalid/profile"
routes nav:
${routes(guard)}
component App:
  state allowed = false
  resource session = getSession() as shape Session else empty()
  action enter:
    ${enter}
  view:
    column:
      button "Enter" press=enter
      outlet
component Home:
  view:
    h1 "Home"
component Account:
  resource profile = getProfile() as shape Session
  view:
    h1 \`Account of \${profile.name}\`
component Login:
  view:
    h1 "Login"
`, '/', async page => {
  const asked = [];
  let signedIn = false;
  await page.route('https://session.invalid/**', route => {
    asked.push(new URL(route.request().url()).pathname);
    return route.fulfill({json: {signedIn, name: 'Ann'}, headers: {'access-control-allow-origin': '*'}});
  });
  // The refused page leads the app to the login page from both addresses.
  for (const path of paths) {
    const answered = page.waitForResponse('https://session.invalid/session');
    await page.goto(new URL(path, page.url()).href);
    await heading(page, 'Login');
    await answered;
    expect(await page.locator('h1', {hasText: 'Account'}).count()).toBe(0);
    expect(asked).not.toContain('/profile');
  }
  signedIn = true;
  await page.getByRole('button', {name: 'Enter'}).press('Enter');
  await page.locator('h1', {hasText: 'Account of Ann'}).waitFor({state: 'attached'});
  expect(asked.at(-1)).toBe('/profile');
});

for (const [what, history, guard, initial, from, shown, to, next] of [
  ['leaves the address around it alone', 'memory', '"no" == "yes"', '/private', '/around#part', 'login', '/around#part', '/private'],
  ['keeps the fragment it was given for the login page', 'memory', '"no" == "yes"', '/private#part', '/around', 'login', '/around', '/private#part'],
  ['does not take the fragment around it for its own', 'memory', 'fragment(top(nav)) != ""', '/private', '/around#part', 'login', '/around#part'],
  ['reads the fragment of the address it was given', 'memory', 'fragment(top(nav)) != ""', '/private#part', '/around', 'private', '/around'],
  ['reads the fragment of its address in the hash', 'hash', 'fragment(top(nav)) != ""', '/', '/around#/private#part', 'private', '/around#/private#part'],
  ['changes the address it owns', 'document', '"no" == "yes"', '/private', '/private#part', 'login', '/login?next=%2Fprivate%23part'],
]) test(`a guard of an embedded app ${what}`, async () => {
  const {site} = publish('guard-embed', `routes nav:
  home "/"
  private "/private"
    when ${guard} else redirect login
  login "/login"
    ?next: string = ""
component App:
  view:
    column:
      h1 top(nav).name
      text top(nav).url
`, '--embed', '--history', history);
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request => {
    const {pathname} = new URL(request.url);
    return pathname.endsWith('.js') ? new Response(Bun.file(join(site, pathname))) :
      new Response(`<div id="host"></div><script type="module">import {mount} from '/index.js';
mount(document.getElementById('host'), {initialUrl: '${initial}'});</script>`, {headers: {'content-type': 'text/html'}});
  }});
  const page = await newPage();
  try {
    await page.goto(new URL(from, server.url).href);
    await heading(page, shown);
    expect(page.url()).toBe(new URL(to, server.url).href);
    if (next) await page.getByText(`/login?next=${encodeURIComponent(next)}`, {exact: true}).waitFor();
  } finally {
    await page.close();
    server.stop(true);
  }
}, 120000);
