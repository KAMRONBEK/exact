import {expect} from 'bun:test';
import {heading, publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages();

function countSignals() {
  const {postMessage} = BroadcastChannel.prototype;
  window.sent = 0;
  BroadcastChannel.prototype.postMessage = function (...message) {
    if (this.name !== 'rounds') window.sent++;
    return postMessage.apply(this, message);
  };
}

// Three windows of one app. A window whose guard refuses a tab resets itself and tells the others
// with a message; a window that hears of it sends none, or they would go on for ever.
for (const [what, name, types, declarations, signOut] of [
  ['with a tab that is always refused', 'reset-refused', '', '  derive allowed = "no" == "yes"\n', ''],
  ['with a session on a server', 'reset-session', `type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://session.invalid/now"
source endSession() -> Session:
  method "POST"
  url "https://session.invalid/out"
`, `  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
    refreshes session
  derive allowed = session.signedIn
`, '    send ended = endSession()\n'],
]) published(`a sign-out in one window of an app ${what} ends in the others`, name, `${types}routes nav:
  tab home "/" render=request
  tab account "/account" render=request
    when allowed else redirect login
  login "/login" render=request
component App:
${declarations}  action follow(url: string):
    nav = go(nav, url)
  action out:
${signOut}    nav = reset(nav, "/login")
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      text \`Allowed \${allowed}\`
      button "Sign out" press=out
`, '/', async page => {
  const context = page.context(), url = new URL('/', page.url()).href;
  let signedIn = true;
  await context.route('https://session.invalid/**', route => {
    signedIn &&= !route.request().url().endsWith('/out');
    return route.fulfill({json: {signedIn}, headers: {'access-control-allow-origin': '*'}});
  });
  await context.addInitScript(countSignals);
  await context.addInitScript(() => {
    window.heard = 0;
    window.rounds = new BroadcastChannel('rounds');
    window.rounds.onmessage = () => { window.heard++; };
  });
  const windows = [], opens = types ? 'home' : 'login';
  // What each window has sent since the last reading. A window hears a round after everything that
  // was sent before it, so the answers to that are out before the next round.
  const sent = async () => {
    for (let round = 0; round < 3; round++) {
      for (const window of windows) await window.evaluate(() => { window.rounds.postMessage(0); });
      for (const window of windows) await window.waitForFunction(count => window.heard >= count, windows.length - 1);
      for (const window of windows) await window.evaluate(() => { window.heard = 0; });
    }
    return Promise.all(windows.map(window => window.evaluate(() => {
      const count = window.sent;
      window.sent = 0;
      return count;
    })));
  };
  for (let i = 0; i < 3; i++) {
    const window = i ? await context.newPage() : page;
    windows.push(window);
    await window.goto(url);
    await heading(window, opens);
    await window.getByText(`Allowed ${!!types}`, {exact: true}).waitFor();
    expect((await sent()).slice(0, i)).toEqual(Array(i).fill(0));
  }
  await page.getByRole('button', {name: 'Sign out'}).click();
  await page.getByText('Allowed false', {exact: true}).waitFor();
  for (const window of windows) await heading(window, 'login');
  const [first, ...others] = await sent();
  expect(first).toBeGreaterThan(0);
  expect(others).toEqual([0, 0]);
});

// Two windows of one app. No window asks before the request of the sign-out has ended, or it would
// hear that the visitor is still signed in. A refresh in the action of the sign-out waits too.
const session = `type Session = {
  signedIn: bool,
}
type Note = {
  text: string,
}
source getSession() -> Session:
  url "https://session.invalid/session"
source getNote(id: string) -> Note:
  url "https://session.invalid/note/{id}"
source endSession() -> Session:
  method "POST"
  url "https://session.invalid/out"
source saveDraft() -> Session:
  method "POST"
  url "https://session.invalid/save"
`;
const tabs = `routes nav:
  tab home "/" render=client
  tab account "/account" render=client:
    when session.signedIn else redirect login
  login "/login" render=client`;
const cors = {'access-control-allow-origin': '*'};
const pending = `routes nav pending=Waiting:
  tab home "/" render=client Home
  tab account "/account" render=client Account:
    when session.signedIn else redirect login
  login "/login" render=client Login`;
const pages = ['Home', 'Account', 'Login', 'Waiting'].map(name => `component ${name}:
  view:
    column:
      h1 "${name.toLowerCase()}"
`).join('');
// A tab panel lies over the buttons of the app, so the keyboard presses them.
const press = (page, name) => page.getByRole('button', {name}).press('Enter');
for (const [what, name, routes, refreshes, rows, view, views, refusal, presses] of [
  ['tabs', 'windows-tabs', tabs.replace('session.signedIn', 'current(session)'), '\n    refreshes session', '', 'column:\n      h1 top(nav).name', '', 401, 1],
  ['tabs and a pending view', 'windows-pending', pending, '', '', 'main:\n      outlet', pages, 200, 2],
  ['no tabs and a keyed resource', 'windows-keyed', `routes nav:
  home "/" render=client
  account "/account" render=client
    when !pending(session) && session.signedIn else redirect login
  login "/login" render=client`, '', '  resource notes = getNote(id) for id in ["a", "b"] key=id as shape Note\n',
  'column:\n      h1 top(nav).name\n      for note in notes key=note.text:\n        text note.text', '', 401, 1],
]) published(`a sign-out reaches another window of an app with ${what}`, name, `${session}${routes}
component App:
  resource session = getSession() as shape Session else empty() keep
${rows}  mutation ended as shape Session${refreshes}
  mutation saved as shape Session
  action save:
    send saved = saveDraft()
  action account:
    nav = go(nav, "/account")
  action home:
    nav = go(nav, "/")
  action out:
    send ended = endSession()
    refresh session
    nav = reset(nav, "/login")
  view:
    ${view}
      button "Account" press=account
      button "Home" press=home
      button "Save" press=save
      button "Sign out" press=out
${views}`, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
  other.setDefaultTimeout(5000);
  const saved = Promise.withResolvers(), out = Promise.withResolvers();
  let signedIn = true, asks = 0, asked = Promise.withResolvers(), held;
  await page.context().addInitScript(countSignals);
  await page.context().route('https://session.invalid/**', async route => {
    const {pathname} = new URL(route.request().url());
    if (pathname === '/save') await saved.promise;
    if (pathname === '/out') {
      await out.promise;
      signedIn = false;
    }
    const json = pathname.startsWith('/note/') ? {text: pathname.slice(6)} : {signedIn};
    if (pathname === '/session') {
      asks++;
      asked.resolve();
      await held?.promise;
      if (!signedIn) return route.fulfill({status: refusal, json, headers: cors});
    }
    await route.fulfill({json, headers: cors});
  });
  await page.goto(url);
  await heading(page, 'account');
  await other.goto(url);
  await heading(other, 'account');
  // A reset that the browser refuses is no sign-out, so the stored answer stays.
  const stored = () => page.evaluate(() => Object.keys(localStorage).some(key => key.startsWith('exact:kept:')));
  const kept = await stored();
  await page.evaluate(() => {
    const {pushState, replaceState} = history;
    history.pushState = history.replaceState = () => { throw new DOMException('refused', 'SecurityError'); };
    window.allow = () => Object.assign(history, {pushState, replaceState});
  });
  await press(page, 'Sign out');
  await page.evaluate(() => window.allow());
  await heading(page, 'account');
  expect(await stored()).toBe(kept);
  // This request still runs when the sign-out has ended. It does not hold up the news.
  await press(page, 'Save');
  asks = 0;
  for (let i = 0; i < presses; i++) await press(page, 'Sign out');
  const undecided = views ? 'waiting' : 'login';
  await heading(other, undecided);
  await heading(page, undecided);
  expect(asks).toBe(0);
  // A visitor who opens the page needs the answer now. The server has not signed anyone out yet.
  await press(other, 'Account');
  await heading(other, 'account');
  expect(asks).toBe(1);
  await press(page, 'Home');
  await heading(page, views ? 'waiting' : 'home');
  out.resolve();
  await heading(other, 'login');
  // A refused request leaves no answer for the next window, also not the one from just before.
  expect(await stored()).toBe(kept && refusal === 200);
  await press(other, 'Account');
  await heading(other, 'login');
  expect(new URL(other.url()).pathname).toBe('/login');
  // One message for each press and one when the request has ended. A second press replaces the
  // request of the first.
  expect(await page.evaluate(() => window.sent)).toBe(presses + 1);
  expect(await other.evaluate(() => window.sent)).toBe(0);

  // Its end only makes the other window ask again. A visitor who has signed in since then stays.
  signedIn = true;
  await other.goto(url);
  await heading(other, 'account');
  const visits = () => other.evaluate(() => JSON.stringify(navigation.currentEntry.getState().router));
  const before = await visits(), again = other.waitForResponse('https://session.invalid/session');
  saved.resolve();
  await again;
  await page.waitForFunction(count => window.sent === count, presses + 2);
  await heading(other, 'account');
  expect(await visits()).toBe(before);

  await page.goto(url);
  await heading(page, 'account');
  [asked, held] = [Promise.withResolvers(), Promise.withResolvers()];
  await other.goto(new URL('/', url).href);
  await asked.promise;
  const sent = held;
  held = undefined;
  await press(page, 'Sign out');
  await heading(page, 'login');
  sent.resolve();
  await press(other, 'Account');
  await heading(other, 'login');
  // The browser stored the session's answer for the next window.
  const later = await page.context().newPage();
  await later.goto(url);
  await heading(later, 'login');
});

// The request of the sign-out never ends. In the last two cases the server signs the visitor out only
// after the other window has asked, which must not end the wait.
const resume = window => window.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
for (const [what, name, act, asleep, late] of [
  ['after five seconds', 'windows-timer', other => other.clock.fastForward(5000)],
  ['when it is shown', 'windows-shown', resume],
  ['when it is shown and has missed the sign-out', 'windows-asleep', resume, true],
  ['when the app asks again', 'windows-refresh', other => press(other, 'Again')],
  ['when the first window goes', 'windows-closed', (_, page) => page.goto('about:blank'), false, true],
  ['when another request ends', 'windows-saved', (_, page, save) => save(), false, true],
]) published(`a window decides about a sign-out that does not end ${what}`, name, `${session}${pending}
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
  mutation saved as shape Session
  action save:
    send saved = saveDraft()
  action out:
    send ended = endSession()
    nav = reset(nav, "/login")
  action again:
    refresh session
  action account:
    nav = go(nav, "/account")
  view:
    main:
      outlet
      button "Save" press=save
      button "Sign out" press=out
      button "Again" press=again
      button "Account" press=account
${pages}`, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/', page.url()).href;
  other.setDefaultTimeout(5000);
  let signedIn = true, asks = 0;
  const saved = Promise.withResolvers();
  await page.context().addInitScript(countSignals);
  await page.context().route('https://session.invalid/**', async route => {
    const {pathname} = new URL(route.request().url());
    if (pathname === '/out') {
      signedIn = !!late;
      return;
    }
    if (pathname === '/save') await saved.promise;
    else asks++;
    return route.fulfill({json: {signedIn}, headers: cors});
  });
  if (asleep) await other.addInitScript(() => {
    delete window.BroadcastChannel;
    addEventListener('storage', event => event.stopImmediatePropagation());
  });
  await other.clock.install();
  for (const window of [page, other]) {
    await window.goto(url);
    await heading(window, 'home');
  }
  asks = 0;
  await press(page, 'Save');
  await press(page, 'Sign out');
  await page.waitForFunction(() => window.sent === 1);
  await heading(other, asleep ? 'home' : 'waiting');
  expect(asks).toBe(0);
  await act(other, page, saved.resolve);
  await heading(other, 'login');
  if (late) {
    await press(other, 'Account');
    await heading(other, 'account');
    signedIn = false;
    await resume(other);
    await heading(other, 'login');
  }
  if (name !== 'windows-timer') return;
  // The answer could still be from before the sign-out, so the window asks once more.
  const again = other.waitForResponse('https://session.invalid/session');
  await other.clock.fastForward(55000);
  await again;
});

published('a sign-out without a request makes both windows ask at once', 'windows-plain', `${session}${pending}
component App:
  resource session = getSession() as shape Session else empty()
  action out:
    nav = reset(nav, "/login")
  action account:
    nav = go(nav, "/account")
  view:
    main:
      outlet
      button "Sign out" press=out
      button "Account" press=account
${pages}`, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
  other.setDefaultTimeout(5000);
  let signedIn = true;
  await page.context().route('https://session.invalid/**', route => route.fulfill({json: {signedIn}, headers: cors}));
  for (const window of [page, other]) {
    await window.goto(url);
    await heading(window, 'account');
  }
  // The server decides, also when it still knows the visitor.
  for (const answer of [true, false]) {
    signedIn = answer;
    await press(page, 'Sign out');
    for (const window of [page, other]) {
      await heading(window, 'login');
      await press(window, 'Account');
      await heading(window, answer ? 'account' : 'login');
    }
  }
});

published('a guard that reads the browser decides in the turn of a reset', 'guard-reads-reset', `type Page = {
  onLine: bool,
}
routes nav:
  home "/" render=client
  private "/private" render=client
    when page.onLine else redirect home
component App:
  resource page = exactPage() as shape Page
  action open:
    nav = reset(nav, "/private")
  view:
    column:
      h1 top(nav).name
      button "Open" press=open
`, '/', async page => {
    await page.getByRole('button', {name: 'Open'}).click();
    await heading(page, 'private');
  });

published('the end of an earlier upload does not end the wait for a later sign-out', 'windows-later', `${session}${pending}
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
  mutation saved as shape Session
  action save:
    send saved = saveDraft()
  action out:
    send ended = endSession()
    nav = reset(nav, "/login")
  action account:
    nav = go(nav, "/account")
  view:
    main:
      outlet
      button "Save" press=save
      button "Sign out" press=out
      button "Account" press=account
${pages}`, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/', page.url()).href;
  other.setDefaultTimeout(5000);
  const saved = Promise.withResolvers();
  let signedIn = true, hangs = false;
  await page.context().route('https://session.invalid/**', async route => {
    const {pathname} = new URL(route.request().url());
    if (pathname === '/save') await saved.promise;
    if (pathname === '/out') {
      if (hangs) return;
      signedIn = false;
    }
    return route.fulfill({json: {signedIn}, headers: cors});
  });
  for (const window of [page, other]) {
    await window.goto(url);
    await heading(window, 'home');
  }
  await press(page, 'Save');
  await press(page, 'Sign out');
  for (const window of [page, other]) await heading(window, 'login');
  [signedIn, hangs] = [true, true];
  await press(other, 'Sign out');
  for (const window of [page, other]) await heading(window, 'waiting');
  saved.resolve();
  for (const window of [page, other]) {
    await heading(window, 'login');
    await press(window, 'Account');
    await heading(window, 'account');
  }
  signedIn = false;
  for (const window of [page, other]) {
    await resume(window);
    await heading(window, 'login');
  }
});

published('a view that refuses the answer of a sign-out tells the other window once', 'windows-thrown', `${session}type Rest = {
  left: number,
}
source leave() -> Rest:
  method "POST"
  url "https://session.invalid/out"
${pending}
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Rest
  derive share = 1 / (1 - (ended?.left ?? 0))
  action out:
    send ended = leave()
    nav = reset(nav, "/login")
  view:
    main:
      outlet
      text \`Share \${share}\`
      button "Sign out" press=out
${pages}`, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/', page.url()).href;
  other.setDefaultTimeout(5000);
  let signedIn = true;
  await page.context().addInitScript(countSignals);
  await page.context().route('https://session.invalid/**', route => {
    const out = route.request().url().endsWith('/out');
    signedIn &&= !out;
    return route.fulfill({json: out ? {left: 1} : {signedIn}, headers: cors});
  });
  for (const window of [page, other]) {
    await window.goto(url);
    await heading(window, 'home');
  }
  await press(page, 'Sign out');
  for (const window of [page, other]) await heading(window, 'login');
  // One message for the reset and one for the end of the request.
  expect(await page.evaluate(() => window.sent)).toBe(2);
});

// The visitor opens a guarded page while the server still says that he is signed in. When the
// sign-out has ended, its visit leaves the router, although another page is open.
for (const [what, name, routes, visits, left] of [
  ['under a page without a guard', 'windows-under', `  home "/" render=client
  account "/account" render=client
    when session.signedIn else redirect login
  help "/help" render=client
  login "/login" render=client`, ['account', 'help'], '/account'],
  ['above the first page of another tab', 'windows-behind', `  tab home "/" render=client
  tab account "/account" render=client:
    when session.signedIn else redirect login
    detail "/detail" render=client
  login "/login" render=client`, ['account tab', 'detail', 'home tab'], '/detail'],
]) published(`the end of a sign-out takes away a guarded visit ${what}`, name, `${session}routes nav:
${routes}
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
  action visit(url: string):
    nav = push(nav, url)
${visits.includes('home tab') ? `  action home:
    nav = select(nav, "home")
  action account:
    nav = select(nav, "account")
` : ''}  action out:
    send ended = endSession()
    nav = reset(nav, "/login")
  view:
    column:
      h1 top(nav).name
${visits.map(page => `      button "Open ${page}" press=${page.endsWith(' tab') ? page.slice(0, -4) : `visit("/${page}")`}\n`).join('')}      button "Sign out" press=out
`, '/', async page => {
  const other = await page.context().newPage(), url = page.url(), out = Promise.withResolvers();
  other.setDefaultTimeout(5000);
  let signedIn = true;
  await page.context().route('https://session.invalid/**', async route => {
    if (route.request().url().endsWith('/out')) {
      await out.promise;
      signedIn = false;
    }
    await route.fulfill({json: {signedIn}, headers: cors});
  });
  await page.reload();
  await other.goto(url);
  await press(other, `Open ${visits[0]}`);
  await heading(other, 'account');
  await press(page, 'Sign out');
  await heading(other, 'login');
  for (const name of visits) {
    await press(other, `Open ${name}`);
    // The sign-out has opened the login page in the first tab.
    await heading(other, name === 'home tab' ? 'login' : name.split(' ')[0]);
  }
  const kept = () => other.evaluate(left => JSON.stringify(navigation.currentEntry.getState().router).includes(left), left);
  expect(await kept()).toBe(true);
  out.resolve();
  await heading(other, 'login');
  for (const deadline = Date.now() + 5000; await kept() && Date.now() < deadline;);
  expect(await kept()).toBe(false);
});

published('of two refused tabs with different pages the first decides', 'windows-pages', `routes nav:
  tab home "/" render=client
  tab account "/account" render=client:
    when signedIn else redirect login
  tab team "/team" render=client:
    when signedIn else redirect welcome
  login "/login" render=client
  welcome "/welcome" render=client
component App:
  state signedIn = true
  state count = 0
  action out:
    signedIn = false
  action more:
    count = count + 1
  action again:
    nav = reset(nav, "/")
  view:
    column:
      h1 top(nav).name
      text \`Visit \${top(nav).id} count \${count}\` testId="visit"
      button "Sign out" press=out
      button "More" press=more
      button "Again" press=again
`, '/', async page => {
    await press(page, 'Sign out');
    await heading(page, 'login');
    const [, visit] = (await page.getByTestId('visit').textContent()).split(' ');
    for (const count of [1, 2]) {
      await press(page, 'More');
      await page.getByText(`Visit ${visit} count ${count}`, {exact: true}).waitFor();
    }
    await heading(page, 'login');
  });

published('two versions of an app that name different login pages sign out together', 'windows-versions',
  `${session}${tabs}
  welcome "/welcome" render=client
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
  action out:
    send ended = endSession()
    nav = reset(nav, "/login")
  view:
    column:
      h1 top(nav).name
      button "Sign out" press=out
`, '/', async page => {
    const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
    other.setDefaultTimeout(5000);
    let signedIn = true;
    await page.context().addInitScript(countSignals);
    await page.context().route('https://session.invalid/**', route => {
      signedIn &&= !route.request().url().endsWith('/out');
      return route.fulfill({json: {signedIn}, headers: cors});
    });
    let replaced = 0;
    await other.route(new URL('/**', url).href, async route => {
      const response = await route.fetch(), body = await response.text();
      // The import map holds the hash of the script.
      await route.fulfill({response, body: body.replace(/"integrity":\{[^}]*\}/, '"integrity":{}').replace(',"/login",0,', () => {
        replaced++;
        return ',"/welcome",0,';
      })});
    });
    for (const window of [page, other]) {
      await window.goto(url);
      await heading(window, 'account');
    }
    expect(replaced).toBe(1);
    await press(page, 'Sign out');
    await heading(other, 'welcome');
    await heading(page, 'login');
    expect(await other.evaluate(() => window.sent)).toBe(0);
  });

published('a sign-out that a field takes back sends no signal when a save ends', 'windows-kept', `${session}routes nav:
  home "/" render=client
  account "/account" render=client
    when session.signedIn else redirect login
  login "/login" render=client
component App:
  resource session = getSession() as shape Session else empty()
  state here = nav
  mutation saved as shape Session
  action save:
    send saved = endSession()
  action out:
    nav = reset(nav, "/login")
  action stay:
    nav = here
  action account:
    nav = go(nav, "/account")
  view:
    column:
      h1 top(nav).name
      text \`Saving \${pending(saved)}\`
      button "Save" press=save
      button "Sign out" press=out
      button "Account" press=account
      if top(nav).name == "home":
        input blur=stay aria-label="Draft"
`, '/', async page => {
    const saved = Promise.withResolvers();
    await page.context().addInitScript(countSignals);
    await page.context().route('https://session.invalid/**', async route => {
      if (route.request().url().endsWith('/out')) await saved.promise;
      await route.fulfill({json: {signedIn: true}, headers: cors});
    });
    await page.reload();
    await press(page, 'Save');
    await page.getByRole('textbox').focus();
    await page.getByRole('button', {name: 'Sign out'}).evaluate(node => node.click());
    await heading(page, 'home');
    saved.resolve();
    await page.getByText('Saving false', {exact: true}).waitFor();
    expect(await page.evaluate(() => window.sent)).toBe(0);
    await press(page, 'Account');
    await heading(page, 'account');
  });

// The guard of the other tab still waits for its answer when the field takes the sign-out back. The
// refusal that comes with the answer is news to the other windows.
published('a guard that refuses after a field took a sign-out back sends a signal', 'windows-refused', `${session}${tabs}
component App:
  resource session = getSession() as shape Session else empty()
  state here = nav
  action out:
    nav = reset(nav, "/login")
  action stay:
    nav = here
  view:
    column:
      h1 top(nav).name
      button "Sign out" press=out
      if top(nav).name == "home":
        input blur=stay aria-label="Draft"
`, '/', async page => {
    const asked = Promise.withResolvers(), answer = Promise.withResolvers();
    await page.context().addInitScript(countSignals);
    await page.context().route('https://session.invalid/**', async route => {
      asked.resolve();
      await answer.promise;
      await route.fulfill({json: {signedIn: false}, headers: cors});
    });
    await page.goto(new URL('/', page.url()).href);
    await asked.promise;
    await page.getByRole('textbox').focus();
    await page.getByRole('button', {name: 'Sign out'}).evaluate(node => node.click());
    expect(await page.evaluate(() => window.sent)).toBe(0);
    answer.resolve();
    await heading(page, 'login');
    expect(await page.evaluate(() => window.sent)).toBe(1);
  });

const account = `${session}routes nav:
  home "/" render=client
  account "/account" render=client
    when session.signedIn else redirect login
  login "/login" render=client
component App:
  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
  action out:
    send ended = endSession()
    nav = reset(nav, "/login")
  view:
    column:
      h1 top(nav).name
      button "Sign out" press=out
`;
// The document asks in its head. It hears no signal before its last script starts.
published('an answer from before a sign-out does not count in a page that still loads', 'windows-loading', account, '/', async (page, mode) => {
    const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
    other.setDefaultTimeout(5000);
    let signedIn = true;
    const rest = Promise.withResolvers();
    await page.context().addInitScript(countSignals);
    await page.context().route('https://session.invalid/**', route => {
      signedIn &&= !route.request().url().endsWith('/out');
      return route.fulfill({json: {signedIn}, headers: cors});
    });
    await other.route('**/rest.js', async route => {
      await rest.promise;
      await route.fulfill({contentType: 'text/javascript', body: ''});
    });
    await other.route(url, async route => {
      const response = await route.fetch(), body = await response.text();
      const start = body.lastIndexOf('<script');
      await route.fulfill({response, body: `${body.slice(0, start)}<script src="/rest.js"></script>${body.slice(start)}`});
    });
    await page.reload();
    const answer = other.waitForResponse('https://session.invalid/session'), loaded = other.goto(url);
    // Only the published page asks before its last script has arrived.
    if (mode === 'release') await answer;
    await press(page, 'Sign out');
    // The second message says that the server has signed the visitor out.
    await page.waitForFunction(() => window.sent === 2);
    rest.resolve();
    await loaded;
    await heading(other, 'login');
    expect(new URL(other.url()).pathname).toBe('/login');
  });

published('a window that opens during a sign-out asks again when the first window has gone', 'windows-opened', account, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
  other.setDefaultTimeout(5000);
  let signedIn = true;
  // The request of the sign-out never ends. The server signs the visitor out later.
  await page.context().route('https://session.invalid/**', route =>
    route.request().url().endsWith('/out') || route.fulfill({json: {signedIn}, headers: cors}));
  await other.clock.install();
  await page.reload();
  const sent = page.waitForRequest('https://session.invalid/out');
  await press(page, 'Sign out');
  await sent;
  await other.goto(url);
  await heading(other, 'account');
  await page.goto('about:blank');
  signedIn = false;
  await other.clock.fastForward(5000);
  await heading(other, 'login');
});

published('a window that opens after a sign-out asks once', 'windows-ended', account, '/', async page => {
  const other = await page.context().newPage(), url = new URL('/account', page.url()).href;
  let asks = 0;
  await page.context().addInitScript(countSignals);
  await page.context().route('https://session.invalid/**', route => {
    asks++;
    return route.fulfill({json: {signedIn: true}, headers: cors});
  });
  await other.clock.install();
  await page.reload();
  await press(page, 'Sign out');
  // The second message says that the request of the sign-out has ended.
  await page.waitForFunction(() => window.sent === 2);
  await other.goto(url);
  await heading(other, 'account');
  asks = 0;
  await other.clock.fastForward(5000);
  expect(asks).toBe(0);
});

published('an app that only reads asks again when the data of its site is cleared', 'windows-cleared', `${session}routes nav:
  home "/" render=client
  account "/account" render=client
    when session.signedIn else redirect login
  login "/login" render=client
component App:
  resource session = getSession() as shape Session else empty()
  action account:
    nav = go(nav, "/account")
  action again:
    refresh session
  view:
    column:
      h1 top(nav).name
      text \`Failed \${failed(session)}\`
      text \`Signed in \${session.signedIn}\`
      button "Account" press=account
      button "Again" press=again
`, '/', async page => {
    const other = await page.context().newPage();
    let status = 200;
    await page.context().route('https://session.invalid/**', route =>
      route.fulfill({status, json: {signedIn: true}, headers: cors}));
    await page.goto(new URL('/account', page.url()).href);
    await heading(page, 'account');
    await other.goto(page.url());
    status = 401;
    // Without a sign-out a failure leaves the last answer in place.
    await press(page, 'Again');
    await page.getByText('Failed true', {exact: true}).waitFor();
    await heading(page, 'account');
    await other.evaluate(() => {
      localStorage.setItem('any', '1');
      localStorage.clear();
    });
    await heading(page, 'home');
    await press(page, 'Account');
    await heading(page, 'login');
    // The storage is still empty at the next return to the window. That is no other sign-out.
    status = 200;
    await press(page, 'Again');
    await page.getByText('Signed in true', {exact: true}).waitFor();
    await press(page, 'Account');
    await heading(page, 'account');
    await resume(page);
    expect(await page.getByRole('heading').textContent()).toBe('account');
  });

// A page with this many rows takes another way through its first turn (`coldPatch`). The timer starts
// only if that turn has committed.
const rows = Array.from({length: 60}, (_, i) => `      text "Row ${i}"\n`).join('');
const plain = tabs.replaceAll('  tab ', '  ').replace('client:', 'client');
for (const [what, name, routes, state, out, home] of [
  ['a state', 'windows-large-state', tabs.replace('session.signedIn', 'allowed'), '  state allowed = false\n', '', 'login'],
  ['a server', 'windows-large-server', plain, `  resource session = getSession() as shape Session else empty()
  mutation ended as shape Session
`, '    send ended = endSession()\n', 'home'],
  ['a kept answer', 'windows-large-kept', plain, `  resource session = getSession() as shape Session else empty() keep
  mutation ended as shape Session
`, '    send ended = endSession()\n', 'home'],
]) published(`a large page with a guard over ${what} starts and signs out`, name, `${session}${routes}
component App:
  state ready = false
${state}  action start:
    ready = true
  action out:
${out}    nav = reset(nav, "/login")
  task begin when !ready:
    after(10, start)
  view:
    column:
      h1 top(nav).name
      text \`Ready \${ready}\`
      button "Sign out" press=out
${rows}`, '/', async page => {
  const url = page.url();
  await page.route('https://session.invalid/**', route => route.fulfill({json: {signedIn: false}, headers: cors}));
  for (const [path, title] of [['/', home], ['/login', 'login'], ['/account', 'login']]) {
    await page.goto(new URL(path, url).href);
    await heading(page, title);
    await page.getByText('Ready true', {exact: true}).waitFor();
    await press(page, 'Sign out');
    await heading(page, 'login');
  }
});

published('a guard that resets the app deletes the kept answer', 'windows-guard-kept', `${session}${tabs.replace('session.signedIn', 'session.signedIn && !locked')}
component App:
  state locked = false
  resource session = getSession() as shape Session else empty() keep
  action lock:
    locked = true
  action out:
    nav = reset(nav, "/login")
  view:
    column:
      h1 top(nav).name
      button "Lock" press=lock
      button "Sign out" press=out
`, '/', async (page, mode) => {
  // Only a release keeps answers.
  if (mode === 'development') return;
  const kept = () => page.evaluate(() => Object.keys(localStorage).filter(key => key.startsWith('exact:kept:')).length);
  await page.route('https://session.invalid/**', route => route.fulfill({json: {signedIn: true}, headers: cors}));
  await page.goto(new URL('/account', page.url()).href);
  await heading(page, 'account');
  await page.goto(new URL('/', page.url()).href);
  await heading(page, 'home');
  await page.waitForFunction(() => Object.keys(localStorage).some(key => key.startsWith('exact:kept:')));
  // The server knows the visitor no longer, so it sends nothing that could be kept.
  await page.unroute('https://session.invalid/**');
  await page.route('https://session.invalid/**', route => route.abort());
  await press(page, 'Lock');
  await heading(page, 'login');
  expect(await kept()).toBe(0);
});
