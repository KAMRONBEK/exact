import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {heading, press, prose, publishedPages, requested, rows, sections} from './support/published-pages.mjs';

const {publish, published} = publishedPages();

const visitFields = '${top(nav).tab} ${top(nav).id} ${depth(nav)}';
const savedPost = '/posts/one?_context=%2Fsaved';
for (const [mode, render, read, saved, home] of [
  ['with the URL', '', visitFields + ' ${top(nav).url}', 'saved 2 2 ' + savedPost, 'home 3 3 /posts/one'],
  ['without the URL', '', visitFields, 'saved 2 2', 'home 3 3'],
  ['built ahead', ' render=build', '${top(nav).tab}', 'saved', 'home'],
  ['from the router', '', '${nav.tab}', 'saved', 'home'],
]) {
  published(`a page without navigation reads the tab named by its address, ${mode}`,
    'address-tab-' + mode, `routes nav:
  tab home "/":
    posts "/posts":
      post "/posts/one"${render}
  tab saved "/saved"
  notfound render=build
component App:
  view:
    text \`${read}\` testId="visit"
`, savedPost, async page => {
    const visit = () => page.getByTestId('visit').textContent();
    expect(await visit()).toBe(saved);
    await page.goto(new URL('/posts/one', page.url()).href);
    expect(await visit()).toBe(home);
  });
}

// A query in the context opens the tab again, so the page over it gets the next visit.
for (const [mode, render, query, address, id] of [
  ['the ID alone', '', '', savedPost, '2'],
  ['the ID alone, built ahead', ' render=build', '', savedPost, '2'],
  ['a tab with a query', '', ' ?q: string = ""', savedPost + '%3Fq%3D1', '3'],
  ['a tab without its query', '', ' ?q: string = ""', savedPost, '2'],
]) {
  for (const session of [false, true]) {
    published(`the visit ID of an address with a context, ${mode}, ${session ? 'with' : 'without'} a session`,
      'address-visit-' + mode + session, `routes nav:
  tab home "/":
    posts "/posts":
      post "/posts/one"${render}
  tab saved "/saved"${query}
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column${session ? ' navigationKey=`${top(nav).id}` navigate=follow' : ''}:
      text \`\${top(nav).id}\` testId="visit"
${session ? '      link "Posts" href="/posts"\n' : ''}`, address, async page => {
      expect(await page.getByTestId('visit').textContent()).toBe(id);
    });
  }
}

for (const [read, saved, home] of [
  ['top(nav).tab', 'saved', 'home'],
  ['`${top(nav).id}`', '2', '3'],
  ['`${depth(nav)}`', '2', '3'],
]) {
  published(`a page built ahead shows a state that starts with ${read}`, 'address-state-' + read.replace(/\W/g, ''), `routes nav:
  tab home "/":
    posts "/posts":
      post "/posts/one" render=build
  tab saved "/saved"
  notfound render=build
component App:
  state opened = ${read}
  state count = 0
  action next:
    count = count + 1
  view:
    column:
      text opened testId="visit"
      if top(nav).name == "posts":
        button "Next" press=next
        text \`\${count}\`
`, savedPost, async page => {
    const visit = () => page.getByTestId('visit').textContent();
    expect(await visit()).toBe(saved);
    await page.goto(new URL('/posts/one', page.url()).href);
    expect(await visit()).toBe(home);
  });
}

test('only a page that shows its place loads a script to read its context', () => {
  const routes = query => `routes nav:
  tab home "/":
    plain "/plain" render=build
    keyed "/keyed" render=build
    place "/place" render=build
  tab saved "/saved"${query}
  notfound render=build
component App:
  view:
    column:
      if top(nav).name == "plain":
        text "Plain"
      if top(nav).name == "keyed":
        column navigationKey=\`\${top(nav).id}\`:
          text "Keyed"
      if top(nav).name == "place":
        text \`\${top(nav).tab}\`
`;
  const scripted = (name, source) => {
    const {site} = publish(name, source);
    return ['plain', 'keyed', 'place'].filter(route =>
      readFileSync(join(site, route, 'index.html'), 'utf8').includes('currentScript'));
  };
  expect(scripted('address-scripts', routes(''))).toEqual(['place']);
  // An address cannot name a tab with a required query, which leaves no other tab to open.
  expect(scripted('address-required', routes(' ?q: string'))).toEqual([]);
});

// Each page is built once for its path, and its address chooses another arm of an `if`.
const arms = declared => `routes nav:
  home "/"
  notfound render=build
component App:
${declared}
  derive section = searchParam(top(nav), "page")
  action next:
    nav = go(nav, "/?page=second")
  view:
    column testId="page":
      if section == "third":
        text "Third"
      elif section == "second":
        row:
          text "Second"
          button "Two" press=next
        text "Sample"
        button "Second action" press=next
      else:
        column:
          row:
            text word
          text "More"
        row:
          button "One" press=next
        text "Footer"
`;
const second = 'Second Two Sample Second action';
const first = 'First More One Footer';
for (const [what, slug, source] of [
  ['the time', 'address-time', arms('  resource time = exactTime()\n  derive word = time.utcOffset < 9999 ? "First" : ""')],
  ['the window', 'address-window', `type Window = {width: number}\n` + arms('  resource window = exactViewport() as shape Window\n  derive word = window.width >= 0 ? "First" : ""')],
]) published(`a page with ${what} opens, reloads and returns as its address says`, slug, source, '/', async page => {
  const shows = text => page.waitForFunction(text => {
    const words = [], walk = document.createTreeWalker(document.querySelector('[data-testid=page]'), NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) words.push(walk.currentNode.data);
    return words.join(' ') === text;
  }, text, {timeout: 5000}).catch(async () => {
    expect(await page.getByTestId('page').innerText()).toBe(text);
  });
  await shows(first);
  await page.goto(new URL('/?page=second', page.url()).href);
  await shows(second);
  await page.reload();
  await shows(second);
  await page.goto(new URL('/?page=third', page.url()).href);
  await shows('Third');
  await page.goBack();
  await shows(second);
  await page.goBack();
  await shows(first);
  await page.goForward();
  await shows(second);
  await page.getByRole('button', {name: 'Second action'}).click();
  expect(new URL(page.url()).search).toBe('?page=second');
});

// Every page is built. The action sends each link to the sign-in, itself or through another action.
for (const [what, slug, actions, signIn = ''] of [
  ['an action', 'address-redirect', `  action follow(url: string):
    nav = push(nav, "/login")`],
  ['an action that it calls', 'address-redirect-called', `  action open(url: string):
    nav = push(nav, url)
  action follow(url: string):
    open("/login")`],
  ['what the person has done', 'address-redirect-state', `  state member = false
  action enter:
    member = true
  action follow(url: string):
    nav = push(nav, member ? url : "/login")`, `
        button "Sign in" press=enter`],
]) published(`a link of a built page opens the address that ${what} chooses`, slug, `routes nav:
  home "/" render=build
  about "/about" render=build
  login "/login" render=build
  notfound render=build
component App:
${actions}
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "About" href=path("about")
      if top(nav).name == "login":
        text "Members only"${signIn}
`, '/', async page => {
  const shows = async (name, path) => {
    await heading(page, name);
    expect(new URL(page.url()).pathname).toBe(path);
  };
  const about = page.getByRole('link', {name: 'About'});
  await about.click();
  await shows('login', '/login');
  await page.goBack();
  await shows('home', '/');
  const [tab] = await Promise.all([page.context().waitForEvent('page'), about.click({button: 'middle'})]);
  await heading(tab, 'about');
  expect(new URL(tab.url()).pathname).toBe('/about');
  await tab.close();
  if (!signIn) return;
  await about.click();
  await press(page, 'Sign in');
  await about.click();
  await shows('about', '/about');
});

for (const [what, slug, body, state = ''] of [
  ['does nothing', 'address-ignored', ''],
  ['makes a move that the router refuses', 'address-refused', 'nav = replace(nav, url)'],
  ['fails while forwarding the link', 'address-failed', `zero = url == "/about" ? 1 / zero : 0
    nav = push(nav, url)`, '  state zero = 0\n'],
]) published(`a built page stays when its navigate action ${what}`, slug, `routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build
component App:
${state}  action follow(url: string):
    ${body}
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      link "About" href=path("about")
`, '/', async page => {
  const about = page.getByRole('link', {name: 'About'});
  await about.click();
  await page.waitForFunction(() => navigation.entries().length === 2 && !navigation.transition);
  await heading(page, 'home');
  expect(new URL(page.url()).pathname).toBe('/');
  await page.reload();
  await heading(page, 'home');
  const [tab] = await Promise.all([page.context().waitForEvent('page'), about.click({button: 'middle'})]);
  await heading(tab, 'about');
  await tab.close();
});

published('a field can blur while the navigate action leaves the page in place', 'address-blur', `routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build
component App:
  state saved = false
  action save:
    saved = true
  action follow(url: string):
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 top(nav).name
      input blur=save aria-label="Draft"
      link "About" href=path("about")
      if saved:
        text "Saved"
`, '/', async page => {
  const home = page.url();
  await page.getByRole('textbox').focus();
  await page.getByRole('link', {name: 'About'}).click();
  await page.waitForFunction(() => navigation.entries().length === 2 && !navigation.transition);
  await page.getByText('Saved').waitFor();
  await heading(page, 'home');
  expect(page.url()).toBe(home);
});

// The page at the link has a file of its own, which the click on the link loads.
published('a link that the action lets through waits for the file of its page', 'address-split', `routes nav:
  home "/" render=build
  second "/second" render=build
${[3, 4, 5, 6, 7, 8].map(n => `  page${n} "/page${n}" render=build`).join('\n')}
  notfound render=build
${sections('', '').replace('go(nav, url)', 'push(nav, count > 0 ? "/page3" : url)')}`, '/', async page => {
  await page.evaluate(() => {
    globalThis.addresses = [];
    navigation.addEventListener('currententrychange', event => {
      if (event.navigationType) addresses.push(location.pathname);
    });
  });
  await page.getByRole('link', {name: 'Second'}).click();
  await heading(page, 'Second');
  expect(await page.evaluate(() => addresses)).toEqual(['/second']);
  await page.goBack();
  await heading(page, 'Home');
});

published('a reloaded page shows the arm that its earlier visits choose', 'address-depth', `routes nav:
  home "/" render=build
  item "/item" render=build
component App:
  resource time = exactTime()
  derive word = time.utcOffset < 9999 ? "Item" : ""
  action open:
    nav = push(nav, "/item?from=home")
  view:
    column testId="page":
      if top(nav).name == "home":
        button "Open" press=open
      elif depth(nav) > 1 && searchParam(top(nav), "from") == "home":
        text "Under home"
        button "More" press=open
      else:
        button "Open" press=open
        text word
`, '/', async page => {
  await page.getByRole('button', {name: 'Open'}).click();
  await page.waitForURL('**/item?from=home');
  await page.getByText('Under home', {exact: true}).waitFor();
  await page.reload();
  await page.getByText('Under home', {exact: true}).waitFor();
  expect(await page.getByTestId('page').innerText()).toBe('Under home\nMore');
});

published("a component's own action opens a route", 'address-relay', `routes nav:
  home "/"
  second "/second"
component App:
  action show:
    nav = go(nav, "/second")
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        link "Second" href="/second"
        Opener(go=show)
${prose}
      if top(nav).name == "second":
        h1 "Second"
        Opener(go=show)
${prose}
component Opener(go: action()):
  action open:
    go()
  view:
    button "Open" press=open
`, '/', async page => {
  await page.getByRole('button', {name: 'Open'}).click();
  await page.getByRole('heading', {name: 'Second'}).waitFor();
  expect(new URL(page.url()).pathname).toBe('/second');
});

// An app without state gets a smaller script than one with state, and both must treat an address alike.
const embeds = [['without state', '', '', ''],
  ['with state', '-state', '  state count = 0\n  action add:\n    count = count + 1\n', '      button "Add" press=add\n']];
const embedded = (engine, check) => async () => {
  const browser = await suiteBrowser(engine);
  const page = await browser.newPage();
  let site;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request =>
    new URL(request.url).pathname === '/index.js' ? new Response(Bun.file(join(site, 'index.js')))
      // The browser does not tell a later page the address of this one.
      : new Response('<!doctype html><div id="host"></div>', {headers: {'content-type': 'text/html',
        ...(new URL(request.url).pathname === '/before' && {'referrer-policy': 'no-referrer'})}})});
  const mount = initialUrl => page.evaluate(async initialUrl => {
    const {mount} = await import('/index.js'), host = document.querySelector('#host');
    globalThis.view = mount(host, {initialUrl});
    return view.url;
  }, initialUrl);
  const shows = text => page.waitForFunction(text => {
    const seen = document.querySelector('#host').shadowRoot;
    return (seen.querySelector('[data-testid=at]') ?? seen.querySelector('div')).textContent.includes(text);
  }, text, {timeout: 5000}).catch(async () => {
    expect(await page.locator('#host').innerText()).toBe(text);
  });
  try {
    await check({page, mount, shows,
      open: async (name, source, history, around) => {
        ({site} = publish(name, source, '--embed', '--history', history));
        await page.goto(new URL(around, server.url).href);
      },
      navigate: url => page.evaluate(url => view.navigate(url), url),
      end: () => page.evaluate(() => view.destroy()),
      address: () => page.evaluate(() => location.pathname + location.search + location.hash)});
  } finally {
    await page.close();
    server.stop(true);
  }
};
for (const engine of ['chromium', 'firefox']) for (const [kind, suffix, state, button] of embeds) {
  test(`${engine}: an embedded app ${kind} opens and follows its own address`, embedded(engine, async ({page, open, mount, shows, navigate, end, address}) => {
    const source = `routes nav:
  ${state ? 'tab ' : ''}home "/":
    wide "/wide"
      ?q: string = ""
    item "/item/:id"
component App:
${state}  view:
    column:
      text [top(nav).name, top(nav).url, searchParam(top(nav), "q"), top(nav).name == "item" ? top(nav).params.id : "", fragment(top(nav)), depth(nav) > 1 ? "deep" : "flat"].join("|") testId="at"
${button}`;
    const home = 'home|/||||flat', wide = 'wide|/wide?q=2|2||own|deep';
    for (const [history, around, initialUrl, first, next] of [
      ['memory', '/around?q=1#part', undefined, home, '/around?q=1#part'],
      ['memory', '/', '/wide?q=2#own', wide, '/'],
      ['memory', '/around', '/item/8', 'item|/item/8||8||deep', '/around'],
      ['hash', '/around?q=1#part', '/wide?q=2#own', wide, '/around?q=1#/item/9'],
      ['hash', '/around#/wide?q=2#own', '/', wide, '/around#/item/9'],
      ['document', '/wide?q=2#own', '/', wide, '/item/9'],
    ]) {
      await open(`embed-address${suffix}`, source, history, around);
      // A mount that never starts reports the address it would have opened.
      expect(await page.evaluate(async initialUrl => {
        const {mount} = await import('/index.js');
        return mount(document.querySelector('#host'), {initialUrl, signal: AbortSignal.abort()}).url;
      }, initialUrl)).toBe(first.split('|')[1]);
      expect(await mount(initialUrl)).toBe(first.split('|')[1]);
      await shows(first);
      expect(await address()).toBe(around);
      await navigate('/item/9');
      await shows('item|/item/9||9||deep');
      expect(await address()).toBe(next);
      const entries = await page.evaluate(() => history.length);
      await navigate('/item/9');
      expect(await page.evaluate(() => history.length)).toBe(entries);
      if (history === 'hash') {
        const type = hash => page.evaluate(hash => new Promise(done => {
          addEventListener('hashchange', () => done(), {once: true});
          location.hash = hash;
        }), hash);
        await type('#/missing');
        await shows('item|/item/9||9||deep');
        await type('#/wide?q=2#own');
        await shows(wide);
      }
      if (history === 'document') {
        await page.goBack();
        await shows(first);
        expect(await address()).toBe(around);
      }
      // A view that has ended leaves the address to the page.
      const left = await address();
      await end();
      await navigate('/item/7');
      expect(await address()).toBe(left);
    }
  }), 120000);

  // The entries around the app's own belong to the page.
  test(`${engine}: an embedded app ${kind} goes back to a page below the one it shows`, embedded(engine, async ({page, open, mount, shows, navigate, address}) => {
    const source = `routes nav:
  ${state ? 'tab ' : ''}home "/":
    list "/list":
      item "/list/:id"
component App:
${state}  view:
    column:
      text top(nav).url testId="at"
${button}`;
    const entries = () => page.evaluate(() => history.length);
    for (const [mode, places] of [
      ['memory', ['/', '/', '/']],
      ['hash', ['/', '/#/list', '/#/list/1']],
      ['document', ['/', '/list', '/list/1']],
    ]) {
      const [home, list, item] = places, grows = mode === 'memory' ? 0 : 1;
      await open(`embed-below${suffix}`, source, mode, '/before');
      await page.goto(new URL('/', page.url()).href);
      await mount('/');
      const start = await entries();
      const visit = async (url, place, count) => {
        await navigate(url);
        await shows(url);
        expect([mode, url, await address(), await entries() - start]).toEqual([mode, url, place, count * grows]);
      };
      await visit('/list', list, 1);
      await visit('/list/1', item, 2);
      await visit('/list', list, 2);
      await visit('/', home, 2);
      // The entries that were left are ahead, so a new visit takes their place.
      await visit('/list', list, 1);
      await visit('/', home, 1);
      if (grows) {
        await page.goForward();
        await shows('/list');
        await page.goBack();
        await shows('/');
      }
      await page.goBack();
      expect(await address()).toBe('/before');
      expect(await page.evaluate(() => document.querySelector('#host').shadowRoot)).toBe(null);
    }
  }), 120000);

  test(`${engine}: an embedded app ${kind} that reads only the name of its route opens every route`, embedded(engine, async ({open, mount, shows, navigate, end, address}) => {
    const source = `routes nav:
  home "/"
  wide "/wide"
component App:
${state}  view:
    column:
      text top(nav).name testId="at"
${button}`;
    for (const history of ['memory', 'hash', 'document']) {
      await open(`embed-names${suffix}`, source, history, '/wide');
      expect(await mount('/wide')).toBe('/wide');
      await shows('wide');
      await navigate('/');
      await shows('home');
      expect(await address()).toBe({memory: '/wide', hash: '/wide#/', document: '/'}[history]);
    }
    // The hash belongs to one view at a time, also when that view has refused its address.
    await open(`embed-names${suffix}`, source, 'hash', '/');
    expect(await mount('/missing')).toBe('/missing');
    await shows('UnknownRoute');
    await expect(mount('/wide')).rejects.toThrow('Only one active');
    await end();
    expect(await mount('/wide')).toBe('/wide');
    await shows('wide');
  }), 120000);
}

test('an embedded app keeps what the page stored with its history entry', embedded('chromium', async ({page, open, mount}) => {
  await open('embed-address-entry', `routes nav:
  home "/"
  wide "/wide"
component App:
  view:
    text top(nav).url testId="at"
`, 'document', '/wide?from=mail');
  await page.evaluate(() => history.replaceState({kept: 1}, ''));
  expect(await mount('/')).toBe('/wide');
  expect(await page.evaluate(() => [location.search, history.state])).toEqual(['', {kept: 1}]);
}), 120000);

// A browser leaves `crypto.randomUUID`, Web Locks and other APIs out of a page that came over plain
// HTTP from another machine. A loopback address is exempt, so these pages use an address reserved for examples.
const lan = 'http://192.0.2.20:3000';
const answered = `source greeting() -> string:
  url "https://words.example/greeting"
`;
const shown = `      if pending(words):
        text "Loading"
      else:
        text words testId="words"
`;
const paged = (declared, body, render) => `routes nav:
  home "/" render=build
  second "/second" render=${render}
component App:
  state count = 0
${declared}  action next:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${body}      button "Next" press=next
      text \`\${count}\` testId="count"
      if top(nav).name == "home":
        h1 "Home"
        link "Second" href="/second"
${prose}
      if top(nav).name == "second":
        h1 "Second"
        link "Home" href="/"
${prose}
`;
const plain = {
  resource: `${answered}component App:
  resource words = greeting()
  view:
    column:
${shown}`,
  action: `${answered}component App:
  state count = 0
  resource words = greeting()
  action next:
    count = count + 1
  view:
    column:
${shown}      button "Next" press=next
      text \`\${count}\` testId="count"
`,
  routes: answered + paged('  resource words = greeting()\n', shown, 'build'),
  deferred: paged('', '', 'build'),
  split: paged('', '', 'request'),
};
// Without a resource, a release page loads its router with the first link, in one of two ways.
// Its files hold this text.
const late = {deferred: 'regionNavPath=', split: 'function regionCapture('};
for (const engine of ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])])
  test(`${engine}: a page opens over plain HTTP from another machine`, async () => {
    const browser = await suiteBrowser(engine);
    try {
      for (const [name, source] of Object.entries(plain)) for (const flags of late[name] ? [[]] : [[], ['--dev']]) {
        const {site} = publish(`plain-http-${name}`, source, ...flags);
        const page = await browser.newPage(), errors = [], what = [name, ...flags].join(' ');
        if (late[name]) expect((await Promise.all([...new Bun.Glob('**/*.{html,js}').scanSync(site)]
          .map(file => Bun.file(join(site, file)).text()))).join('')).toContain(late[name]);
        page.setDefaultTimeout(5000);
        page.on('pageerror', error => errors.push(error.message));
        await page.route('https://words.example/greeting', route =>
          route.fulfill({json: 'Hello', headers: {'access-control-allow-origin': '*'}}));
        await page.route(lan + '/**', route => {
          const {pathname} = new URL(route.request().url());
          return route.fulfill({path: join(site, /\.\w+$/.test(pathname) ? pathname : join(pathname, 'index.html'))});
        });
        const shows = (id, text) => page.getByTestId(id).filter({hasText: text}).waitFor()
          .catch(error => { throw Error(`${what}: ${errors.join() || error.message}`); });
        const words = async () => { if (source.includes('greeting()')) await shows('words', /^Hello$/); };
        await page.goto(lan);
        expect(await page.evaluate(() => [isSecureContext, typeof crypto.randomUUID])).toEqual([false, 'undefined']);
        await words();
        if (name !== 'resource') {
          await page.getByRole('button', {name: 'Next'}).click();
          await shows('count', '1');
        }
        if (source.includes('routes nav:')) {
          await page.getByRole('link', {name: 'Second'}).click();
          await page.getByRole('heading', {name: 'Second'}).waitFor();
          await page.reload();
          await words();
          await page.goBack();
          await page.getByRole('heading', {name: 'Home'}).waitFor();
        }
        expect(errors, what).toEqual([]);
      }
    } finally {
      await browser.close();
    }
  }, 120000);

published('a page with accounts asks for HTTPS over plain HTTP', 'plain-http-account', `type Account = {state: string, error: string}
component App:
  resource account = exactAccount() as shape Account
  view:
    column:
      text account.state testId="state"
      text account.error testId="error"
`, null, async (page, mode, html) => {
  await page.route(lan + '/**', route => route.fulfill({contentType: 'text/html', body: html}));
  await page.goto(lan);
  await page.getByTestId('error').filter({hasText: 'HTTPS'}).waitFor();
  expect(await page.getByTestId('state').innerText()).toBe('error');
}, [], {'app.json': JSON.stringify({app: {id: 'test.plain', name: 'Plain'}, auth: {
  kind: 'oauth2-pkce', issuer: 'https://id.example', authorizationEndpoint: 'https://id.example/authorize',
  tokenEndpoint: 'https://id.example/token', clientId: 'plain', scopes: ['openid'], callback: 'test.plain:/oauth',
  secret: 'auth.access_token',
  web: {kind: 'cookie-session', session: '/session', signIn: '/sign-in', signOut: '/sign-out'}}})});

// An element that is drawn again loses what a person scrolled or selected before the script ran.
published('a page opened as it was built keeps every element', 'address-kept', `routes nav:
  home "/"
  other "/other" render=request
  notfound render=build
component App:
  state total = 0
  action count:
    total = total + 1
  action follow(url: string):
    nav = go(nav, url)
  task timer when true:
    after(300, count)
  view:
    column testId="page" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        link "Other" href="/other"
        Card()
        text fragment(top(nav))
${prose}
      if top(nav).name == "other":
        Card()
        text \`Count \${total} \${searchParam(top(nav), "q")}\`
${prose}
component Card:
  view:
    column height=40 overflow-y="auto":
      text "Card" height=80
`, '/', async page => {
  await page.addInitScript(() => {
    const parsed = new MutationObserver(records => {
      const nodes = records.flatMap(({addedNodes}) => [...addedNodes]);
      for (const node of nodes) node.built = true;
      // The parser has reached the script after the view, which has not run yet.
      if (nodes.some(node => node.localName === 'script' && node.previousElementSibling?.matches('[data-testid=page]'))) parsed.disconnect();
    });
    parsed.observe(document, {childList: true, subtree: true});
  });
  await page.reload();
  await page.getByText('Card', {exact: true}).waitFor();
  expect(await page.getByTestId('page').evaluate(view =>
    [...view.querySelectorAll('*')].filter(node => !node.built).map(node => node.textContent))).toEqual([]);
});

for (const shell of [false, true])
  published(`path() links open beside and at an escaped route${shell ? ' in a client shell' : ''}`, `escaped-${shell}`, `routes nav:
  root "/"
    signin "/sign-in"
    user "/users/:id"
    studio "/a%20b/studio/search"
    space "/a b/:id/detail"
    accent "/é/x"
  redirect "/old%20page" -> studio
component App:
  view:
    column:
      text \`\${top(nav).name} \${top(nav).params.id}\` testId="page"
      link "Home" href=path("root")
      link "Sign in" href=path("signin")
      link "User" href=path("user", "a b")
      link "Studio" href=path("studio")
      link "Space" href=path("space", "x")
      link "Accent" href=path("accent")
      link "Old" href="/old%20page"
`, '/', async page => {
    const shows = async (path, text) => {
      await page.waitForURL(url => url.pathname === path);
      await page.waitForFunction(text => document.querySelector('[data-testid=page]')?.textContent.trim() === text, text);
    };
    for (const [link, path, text] of [
      ['Sign in', '/sign-in', 'signin'],
      ['User', '/users/a%20b', 'user a b'],
      ['Studio', '/a%20b/studio/search', 'studio'],
      ['Space', '/a%20b/x/detail', 'space x'],
      ['Accent', '/%C3%A9/x', 'accent'],
      // The page server follows no redirect, so only the shell's own reader is asked for one.
      ...(shell ? [['Old', '/a%20b/studio/search', 'studio']] : []),
    ]) {
      const anchor = page.getByRole('link', {name: link, exact: true});
      if (link !== 'Old') expect(await anchor.getAttribute('href')).toBe(path);
      await anchor.click();
      await shows(path, text);
      await page.reload();
      await shows(path, text);
      await page.getByRole('link', {name: 'Home', exact: true}).click();
      await shows('/', 'root');
    }
  }, [], shell ? {'app.json': JSON.stringify({app: {id: 'test.paths', name: 'Paths'}, web_routes: {client_shell: true}})} : {});

published('a link keeps a fragment that arrives through a prop',
  'prop-fragment', `routes nav:
  home "/"
  item "/items/:id"
  notfound render=build

component App:
  view:
    column:
      Go(to="/items/3#top", label="Three")
      Go(to="/items/4#end", label="Four")
      text top(nav).url testId="address"

component Go(to: string, label: string):
  view:
    link label href=to
`, '/',
  async page => {
    expect(await page.getByRole('link').evaluateAll(nodes => nodes.map(node => node.getAttribute('href'))))
      .toEqual(['/items/3#top', '/items/4#end']);
    await page.getByRole('link', {name: 'Three'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=address]')?.textContent === '/items/3');
    expect(new URL(page.url()).hash).toBe('#top');
  });

test('a site of fixed pages answers its redirects and keeps its other addresses', async () => {
  const source = `routes nav:
  home "/" render=build:
    guide "/guide" render=build
    article "/articles/:slug" render=build pages=["intro"]
    closed "/closed" render=build
  redirect "/old" -> guide
  redirect "/posts/:slug" -> article
  notfound render=build

component App:
  view:
    column:
      text top(nav).name
      if top(nav).name == "closed":
        head status=410
`;
  for (const dev of [false, true]) {
    const answer = staticPublication(publish('fixed-redirects', source, ...(dev ? ['--dev'] : [])).site);
    const seen = [];
    for (const target of ['/old?from=x', '/posts/intro?from=x', '/guide', '/guide/', '/guide/index.html',
      '/articles/intro?from=x', '/articles/other', '/closed']) {
      const {status, redirect, found} = await answer(target);
      seen.push([status, redirect ?? found.route]);
    }
    expect(seen).toEqual([
      [302, '/guide?from=x'], [302, '/articles/intro?from=x'], [200, '/guide/index.html'],
      [200, '/guide/index.html'], [200, '/guide/index.html'], [200, '/articles/intro/index.html'],
      [404, '/404.html'], [410, '/closed/index.html'],
    ]);
  }
}, 120000);

const marked = (routes, link, value = 'top(nav).fragment') => `routes nav:
  home "/"${routes}
  notfound render=build

component App:
  view:
    column:
      Mark(words=${value})
      Mark(words="fixed")
${link}
component Mark(words: string):
  view:
    text words testId="mark"
`;
const marks = words => page => page.waitForFunction(words =>
  [...document.querySelectorAll('[data-testid=mark]')].map(node => node.textContent).join() === words, words);

published('a component shows the fragment of the address', 'shown-fragment',
  marked(' render=build', ''), '/#part', marks('part,fixed'));

published('a component shows the fragment beside a page that a server renders', 'shown-fragment-request',
  marked(' render=build\n  other "/other" render=request', '      link "Other" href="/other"\n'),
  '/#part', marks('part,fixed'));

published('a component shows a query value', 'shown-query',
  marked(' ?word: string = "none" render=build', '', 'searchParam(top(nav), "word")'),
  '/?word=part', marks('part,fixed'));

published('a component follows a press on a page that a server renders', 'opened-request',
  requested + sections('', `        text \`\${count}\` testId="row"
        Mark(words=\`\${count}\`)
        Mark(words="still")`) + `component Mark(words: string):
  view:
    text words testId="row"
`, '/second',
  async page => {
    await page.getByRole('button', {name: 'Next'}).click();
    await page.getByTestId('row').filter({hasText: '1'}).first().waitFor();
    expect(await rows(page)).toEqual(['1', '1', 'still']);
  });

// This static server sends `/read` to its folder `/read/`, and serves `index.html` for an address
// that it does not know.
const folders = `routes nav:
  home "/"
  read "/read"
component App:
  state name = ""
  action type(value: string):
    name = value
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      text top(nav).url testId="at"
      input aria-label="Name" value=name input=type
      text name testId="name"
      link "Home" href=path("home")
      link "Read" href=path("read")
      image "https://pictures.example/slow.png" alt="Slow"
`;
const inFolders = (slug, run, flags = []) => async () => {
  const {site} = publish(slug, folders, ...flags);
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
    const {pathname, search} = new URL(request.url);
    const file = path => Bun.file(join(site, path));
    if (/\\.\\w+$/.test(pathname)) return new Response(file(pathname));
    const page = file(join(pathname, 'index.html'));
    if (!await page.exists()) return new Response(file('index.html'));
    return pathname.endsWith('/') ? new Response(page) : new Response(null, {status: 301, headers: {location: pathname + '/' + search}});
  }});
  const browser = await suiteBrowser('chromium'), page = await browser.newPage(), errors = [];
  page.on('pageerror', error => errors.push(error.message));
  // The page starts before its \`load\` and \`pageshow\` events.
  await page.route('https://pictures.example/**', async route => {
    await page.waitForFunction(() => document.body.innerText.includes('/')).catch(() => {});
    await route.abort();
  });
  try {
    await run(page, path => new URL(path, server.url).href);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    server.stop(true);
  }
};
for (const flags of [[], ['--dev']]) {
  test(`a page opens where a server adds a slash to its address ${flags}`, inFolders('address-folder', async (page, at) => {
    for (const [asked, shown] of [['/read', '/read'], ['/read/?from=/mail/#top', '/read'], ['/', '/']]) {
      await page.goto(at(asked));
      expect(await page.getByTestId('at').textContent()).toBe(shown);
      await page.getByRole('textbox').fill('Ash');
      expect(await page.getByTestId('name').textContent()).toBe('Ash');
      expect(await page.evaluate(() => location.pathname)).toBe(shown);
    }
    await page.getByRole('link', {name: 'Read'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=at]').textContent === '/read');
    await page.reload();
    expect(await page.getByTestId('at').textContent()).toBe('/read');
    await page.goBack();
    await page.waitForFunction(() => document.querySelector('[data-testid=at]').textContent === '/');
  }, flags), 120000);
  test(`a page that refuses its address reports nothing else ${flags}`, inFolders('address-refused', async (page, at) => {
    await page.goto(at('/missing'));
    expect(await page.locator('body').textContent()).toContain('"detail":"/missing"');
  }, flags), 120000);
}

published('a path choice checks the segment after choosing the first matching prefix',
  'path-choice', await Bun.file(join(import.meta.dir, 'path-choice.contract')).text(), '/', async (page, mode) => {
    for (const [button, path] of [
      ['Red', '/red/a%20b'],
      ['Blue', '/blue/%E6%9D%B1%E4%BA%AC'],
      ['Gold', '/gold/42'],
      ['Empty', '/gold/42'],
      ['Slash', '/gold/42'],
      ['Half', '/gold/%EF%BF%BD'],
    ]) {
      await press(page, button);
      expect(new URL(page.url()).pathname).toBe(path);
      expect(await page.getByTestId('address').textContent()).toBe(path);
      expect(await page.getByTestId('url').textContent()).toBe(path);
    }
    for (const value of ['a/b', 'a\\b', 'a\0b', '%2F']) {
      await page.getByLabel('Segment').fill(value);
      await press(page, 'Red');
      const path = value === '%2F' ? '/red/%252F' : '/gold/%EF%BF%BD';
      expect(new URL(page.url()).pathname).toBe(path);
      expect(await page.getByTestId('address').textContent()).toBe(path);
    }
    await press(page, 'Half');
    await page.getByLabel('Segment').evaluate(field => {
      field.value = '\ud800';
      field.dispatchEvent(new Event('input', {bubbles: true}));
    });
    await press(page, 'Red');
    expect(new URL(page.url()).pathname).toBe('/gold/%EF%BF%BD');
    expect(await page.getByTestId('address').textContent()).toBe('/gold/%EF%BF%BD');
    if (mode === 'release') {
      // Each inlined copy of the action needs one segment check.
      const script = await page.evaluate(() => fetch('/').then(r => r.text()));
      const copies = script.match(/"\/red\/"/g)?.length;
      expect(copies).toBeGreaterThan(0);
      expect(script.match(/PathParameter:/g)).toHaveLength(copies);
    }
  });

for (const browser of ['chromium', 'firefox', 'webkit']) {
  published(`a refused href clears only the link in ${browser}`, `href-trap-${browser}`, `routes nav:
  home "/"
    chat "/chat/:id"
    lookup "/lookup" ?id: string identity
component App:
  state id = "a/b"
  action change(value: string):
    id = value
  view:
    column:
      text:
        text "Inline" role="link" href=path("chat", id) testId="inline"
      link href=(id == "東京" ? id : path("chat", id)) testId="other":
        column:
          text "Other"
      link href=path("chat", id) testId="chat":
        text "Chat"
      button "Restore" press=change("東京")
      button "Clear" press=change("")
      link "Lookup" href=path("lookup", id=id) testId="lookup"
      button "Backslash" press=change("a\\\\b")
      button "Nul" press=change("a\\u0000b")
      text top(nav).url testId="address"
`, '/', async page => {
    const inline = await page.getByTestId('inline').elementHandle();
    expect(await inline.evaluate(node => node.localName)).toBe('a');
    const other = page.getByTestId('other');
    const chat = page.getByTestId('chat');
    for (const [button, encoded] of [[null, 'a%2Fb'], ['Clear', ''], ['Backslash', 'a%5Cb'], ['Nul', 'a%00b']]) {
      if (button) await press(page, button);
      if (encoded) expect(await page.getByTestId('lookup').getAttribute('href')).toBe('/lookup?id=' + encoded);
      expect(await chat.textContent()).toBe('Chat');
      expect(await inline.getAttribute('href')).toBeNull();
      expect(await inline.getAttribute('role')).toBeNull();
      expect(await other.getAttribute('data-exact-away')).toBeNull();
      expect(await chat.getAttribute('data-exact-local')).toBeNull();
      expect(await chat.getAttribute('href')).toBeNull();
      expect(await page.getByRole('link', {name: 'Chat'}).count()).toBe(0);
      await press(page, 'Restore');
      expect(await other.getAttribute('data-exact-away')).toBe('0');
      expect(await chat.getAttribute('data-exact-local')).toBe('0');
      expect(await inline.getAttribute('href')).toBe('/chat/%E6%9D%B1%E4%BA%AC');
      expect(await chat.getAttribute('href')).toBe('/chat/%E6%9D%B1%E4%BA%AC');
    }
    await chat.click();
    expect(new URL(page.url()).pathname).toBe('/chat/%E6%9D%B1%E4%BA%AC');
  }, [], {'app.json': JSON.stringify({app: {id: 'test.paths', name: 'Paths'},
    web_routes: {external_paths: ['/outside']}})}, browser);
}

for (const browser of ['chromium', 'firefox', 'webkit']) {
  published(`a refused href keeps the server reply in ${browser}`, `href-reply-${browser}`, `routes nav:
  home "/"
  chat "/chat/:id"
source names() -> string[]:
  url "https://site.example/names"
component App:
  resource rows = names() as shape string[] else empty()
  view:
    column:
      for name in rows key=name:
        link href=path("chat", name) testId="row":
          text (name == "" ? "Empty" : name)
      text top(nav).url testId="address"
`, null, async (page, mode, html) => {
    const warnings = [];
    page.on('console', message => {
      if (message.type() === 'warning') warnings.push(message.text());
    });
    await page.route('https://site.example/', route => route.fulfill({contentType: 'text/html', body: html}));
    await page.route('https://site.example/names', route => route.fulfill({json: ['a/b', '', '%2F']}));
    await page.goto('https://site.example/');
    await page.getByText('Empty', {exact: true}).waitFor();
    expect(await rows(page)).toEqual(['a/b', 'Empty', '%2F']);
    expect(await page.getByTestId('row').evaluateAll(nodes => nodes.map(n => n.getAttribute('href'))))
      .toEqual([null, null, '/chat/%252F']);
    expect(await page.getByRole('link').count()).toBe(1);
    if (mode === 'development') expect(warnings.join(' ')).toMatch(/Unset href on node \d+.*PathParameter/);
    await page.getByRole('link').click();
    expect(new URL(page.url()).pathname).toBe('/chat/%252F');
  }, [], {}, browser);
}

published('URL validation still rejects an unsafe turn inside a guarded href', 'href-validation', `routes nav:
  home "/"
  chat "/chat/:id"
component App:
  state id = "first"
  action change:
    id = "javascript:abc"
  view:
    column:
      link href=(id == "first" ? path("chat", id) : id) testId="chat":
        column:
          text "Chat"
      button "Change" press=change
      text id testId="id"
`, '/', async page => {
  await press(page, 'Change');
  expect(await page.getByTestId('chat').getAttribute('href')).toBe('/chat/first');
  expect(await page.getByTestId('id').textContent()).toBe('first');
});
