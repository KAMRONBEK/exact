// A client shell of 44 routes whose guards read a kept session, or wait for one from a server. The
// document asks for a view that no guard can refuse beside the runtime. Any other view waits until
// the session has asked its guard, so the module of a refused view is never requested. A press on
// an allowed page still counts once if it comes early, and a view that fails to load is tried again.
// In a shell with tabs a page brings the views that it draws: its own, those under it in a stack,
// and the first page of every tab where all tabs show at once. A page with a document of its own
// starts the same way. If its start differs, because it alone sends a request at once, the document
// names that start as one more module.
// The address and the session can change while a view loads. The page then opens as if they had been
// so from the start, and a request that the document sent is still taken over.
// A sign-in through auth.web opens its account channel once the page's view has arrived. A change of
// login never waits for a view: the private page goes at once and the sign-in page fills in later. A
// link after it waits as always. A press that waits for a view is dropped when the login changes.
import assert from 'node:assert/strict';
import {beforeAll, test} from 'bun:test';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {policyOf, withPublicationHost} from './publication-host.mjs';
import {login} from '../auth-cookie/login.mjs';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';

const names = ['home', 'verify', ...Array.from({length: 42}, (_, i) => 'page' + (i + 2))];
const view = name => `      if top(nav).name == "${name}":
        h1 "${name}" testId="title"
${Array.from({length: 24}, (_, row) => `        text "Screen ${name} row ${row}"`).join('\n')}
`;
const source = (test, read = '', pages = names) => `type Who = { id: string }
source whoami() -> Who:
  url "https://routes.example/who/me"
routes nav:
  home "/" render=client
  verify "/verify" ?next: string = "" render=client
${pages.slice(2).map(name => `  ${name} "/${name}" render=client\n    when ${test} else redirect verify\n`).join('')}component App:
  state session = "" persist
  state count = 0
${read}  action enter:
    session = "in"
    nav = push(nav, "/page3")
  action leave:
    session = ""
  action add:
    count = count + 1
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      button count.toString() press=add testId="add"
      button "Enter" press=enter testId="enter"
      button "Leave" press=leave testId="leave"
      link href="/page2" testId="open":
        text "Open"
${pages.map(view).join('')}`;

const tabs = ['home', 'find', 'cart', 'account'];
const screens = [...tabs, 'item', 'order', 'terms', 'about', 'verify'];
const shown = (test, pad) => screens.map(name => `${pad}if ${test} == "${name}":
${pad}  h1 "${name}" testId="title"
${Array.from({length: 24}, (_, row) => `${pad}  text "Screen ${name} row ${row}"`).join('\n')}
`).join('');
const stacks = role => `      for tab in nav.tabs key=tab.name:
        column${role} inert=(tab.name != nav.tab):
          for e in tab.stack key=e.id:
            column inert=(e.id != top(nav).id):
${shown('e.name', '              ')}`;
const tabbed = (view, guard = '') => `routes nav:
  tab home "/" render=client:
    item "/item" render=client
  tab find "/find" render=client
  tab cart "/cart" render=client
  tab account "/account" render=client:
${guard}    order "/account/order" render=client
  terms "/terms" render=client
  about "/about" render=client
  verify "/verify" ?next: string = "" render=client
component App:
  state session = "" persist
  state count = 0
  action enter:
    session = "in"
    nav = select(nav, "account")
  action add:
    count = count + 1
  action pick(name: string):
    nav = select(nav, name)
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      button count.toString() press=add testId="add"
      button "Enter" press=enter testId="enter"
${tabs.map(name => `      button "${name}" press=pick("${name}") testId="tab-${name}"\n`).join('')}      link href="/account/order" testId="open":
        text "Open"
${view}`;

// A shell whose session listens in loops, opens a channel, reads the clock and imports a module.
const acting = `use getInfo, DeviceInfo from "local/hardware"

type Page = { onLine: bool }
type Clock = { timeZone: string }
routes nav:
  home "/" render=client
  verify "/verify" ?next: string = "" render=client
${names.slice(2, 10).map(name => `  ${name} "/${name}" render=client\n    when session == "in" else redirect verify\n`).join('')}component App:
  resource page = exactPage() as shape Page
  resource clock = exactTime() as shape Clock
  mutation info as shape DeviceInfo
  state session = "in" persist
  state draft = ""
  action inspect:
    send info = getInfo()
  action open:
    openWindow("/page3", reuse=true)
  action write(value: string):
    draft = value
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      button "Inspect" press=inspect
      button "Window" press=open
      input value=draft input=write aria-label="Draft"
      text \`\${page.onLine} \${clock.timeZone} \${fragment(top(nav))}\`
      if !pending(info):
        text (failed(info) ? "Refused" : "Answered") testId="info"
      scroll max-height=100 overflow="auto":
        text "Long" height=400
${names.slice(0, 10).map(view).join('')}`;

// The guard asks the account that auth.web keeps.
const account = text => text.replace(' persist', '').replace('routes nav', `type Account = { state: string, subject: string, error: string }
type AuthOutcome = { ok: bool, code: string, message: string, retryable: bool }
routes nav`).replace('  state count', `  resource account = exactAccount() as shape Account
  mutation entered as shape AuthOutcome
  mutation left as shape AuthOutcome
  state count`).replace(/    session = "in"\n.*/, '    send entered = exactSignIn()')
  .replace(/(  action leave:\n.*\n)?  action add/, `  action leave:
    send left = exactSignOut()
  action add`).replace(/(.*testId="leave"\n)?      link href/, `      button "Leave" press=leave testId="leave"
      text account.state testId="state"
      text top(nav).name testId="route"
      link href="/" testId="first":
        text "First"
      link href`);
const signed = account(source('account.state == "signed-in"', '', names.slice(0, 10)));
const members = '    when account.state == "signed-in" else redirect verify\n';
const {auth} = JSON.parse(readFileSync(new URL('../auth-cookie/app.json', import.meta.url)));

// No guard, and a button and a link whose actions do more than open a page.
const free = signed.replace(/\n    when account.state == "signed-in" else redirect verify/g, '').replace('routes nav', `type Kept = { ok: bool }
source keep() -> Kept:
  url "https://routes.example/keep"
  method "POST"
routes nav`).replace('  state count', '  mutation kept as shape Kept\n  state count')
  .replace('  action visit(url: string):', `  action buy:
    count = count + 10
    send kept = keep()
    nav = push(nav, "/page3")
  action follow:
    count = count + 1
    nav = push(nav, "/page4")
  action visit(url: string):`)
  .replace('      link href="/page2"', `      button "Buy" press=buy testId="buy"
      link "Follow" href="/page4" press=follow testId="follow"
      link href="/page2"`);

// `publish` writes the app at a directory beside `work()` and returns where and its regions.
export function clientShellTests(engines, work, publish) {
  let sites;
  beforeAll(() => {
    const site = (name, text, options = {}, files = {}) => {
      const app = join(work(), name + '-app');
      mkdirSync(app);
      for (const [path, body] of Object.entries(files)) {
        mkdirSync(join(app, path, '..'), {recursive: true});
        writeFileSync(join(app, path), body);
      }
      writeFileSync(join(app, 'app.contract'), text);
      writeFileSync(join(app, 'app.json'), JSON.stringify({
        app: {id: 'test.' + name, name: 'Guarded'}, web_routes: {client_shell: true}, ...options,
      }));
      return publish(name, app);
    };
    sites = {
      kept: site('kept', source('session == "in"')),
      top: site('top', tabbed(shown('top(nav).name', '      '))),
      panel: site('panel', tabbed(stacks(' role="tabpanel"'))),
      list: site('list', tabbed(stacks(''))),
      members: site('members', tabbed(stacks(' role="tabpanel"'), '    when session == "in" else redirect verify\n')),
      entries: site('entries', source('session == "in"'), {web_entries: ['/verify', '/page3']}),
      heads: site('heads', source('session == "in"').replace('      button count', `      head title=top(nav).name
      link "Sign in" href="/verify"
      link "Third" href="/page3"
      button count`)),
      apart: site('apart', source('session == "in"',
        '  resource who = whoami() when top(nav).name == "page3" as shape Who else empty()\n'), {web_entries: ['/verify', '/page3']}),
      sent: site('sent', source('session == "in"', '  resource who = whoami() as shape Who else empty()\n', names.slice(0, 10))
        .replace('h1 "home"', 'text who.id testId="who"\n        h1 "home"')),
      acting: site('acting', acting, {packages: ['local/hardware']}, {
        'modules/hardware/module.contract': 'type DeviceInfo = {\n  os: string,\n}\n\nmodule:\n  async getInfo() -> DeviceInfo\n',
        'modules/hardware/web/index.mjs': readFileSync(new URL('../../../modules/packages/device/web/device.mjs', import.meta.url)),
      }),
      signed: site('signed', signed, {auth}),
      panels: site('panels', account(tabbed(stacks(' role="tabpanel"'), members)), {auth}),
      browser: site('browser', signed, {host: {web: {csp: {'connect-src': ['https://account.example']}}}, auth: {...auth, web: {kind: 'oauth2-pkce', origin: 'https://account.example', clientId: 'web'},
        issuer: 'https://account.example', authorizationEndpoint: 'https://account.example/authorize',
        tokenEndpoint: 'https://account.example/token', userInfoEndpoint: 'https://account.example/userinfo'}}),
      free: site('free', free, {auth}),
      asked: site('asked', source('who.id == "me"', '  resource who = whoami() as shape Who else empty()\n')),
    };
  }, 60000);

  for (const [engine, options] of Object.entries(engines)) {
    // Runs `check` on a page that records the modules it requests by the screens they hold.
    const run = (title, site, check) => test(`${engine} ${title}`, async () => {
      const {out, regions} = sites[site], browser = await suiteBrowser(engine, options);
      const holds = new Map(Object.entries(regions.templates).map(([name, url]) => [url, name]));
      const context = await browser.newContext();
      try {
        await withPublicationHost(out, async origin => {
          const open = async () => {
            const page = await context.newPage(), asked = [], errors = [];
            page.on('pageerror', error => errors.push(error.message));
            page.on('request', request => {
              const {pathname} = new URL(request.url());
              if (pathname.startsWith('/regions/') && request.method() === 'GET') asked.push(holds.get(pathname) ?? 'runtime');
            });
            const at = async (name, path = '/' + name) => {
              await page.locator('[data-testid=title]:not([inert] *)').filter({hasText: new RegExp(`^${name}$`)}).waitFor();
              const url = new URL(page.url());
              assert.equal(url.pathname + url.search, path);
            };
            return {page, asked, errors, at, module: name => '**' + regions.templates[name]};
          };
          await check({...await open(), open, origin, out});
        });
      } finally {
        await context.close();
      }
    }, 60000);

    run('fetches the runtime and one view for a page without a guard', 'kept', async ({page, asked, errors, at, origin, out}) => {
      await page.goto(origin + 'verify');
      await at('verify');
      assert.deepEqual(asked.sort(), ['runtime', 'verify']);
      const runtime = sites.kept.regions.continuation;
      for (const file of ['index.html', runtime.slice(1)])
        assert.doesNotMatch(readFileSync(join(out, file), 'utf8'), /Screen (?!home)/, file);
      // A page that the guard allows brings its own view alone.
      asked.length = 0;
      await page.getByTestId('enter').click();
      await at('page3');
      assert.deepEqual(asked, ['page3']);
      await page.reload();
      await at('page3');
      assert.deepEqual(asked, ['page3', 'runtime', 'page3']);
      assert.deepEqual(errors, []);
    });

    run('draws the page that Back opens when its view has not loaded', 'kept', async ({page, asked, errors, at, origin}) => {
      await page.goto(origin + 'verify');
      await page.getByTestId('enter').click();
      await at('page3');
      await page.reload();
      await at('page3');
      asked.length = 0;
      await page.goBack();
      await at('verify');
      assert.deepEqual(asked, ['verify']);
      assert.deepEqual(errors, []);
    });

    run('never requests the view that a guard refuses', 'kept', async ({page, asked, errors, at, origin}) => {
      await page.goto(origin + 'page2#part');
      await at('verify', '/verify?next=%2Fpage2%23part');
      assert.deepEqual(asked, ['runtime', 'verify']);
      await page.goto(origin);
      await at('home', '/');
      asked.length = 0;
      await page.getByTestId('open').click();
      await at('verify', '/verify?next=%2Fpage2');
      assert.deepEqual(asked, ['verify']);
      assert.deepEqual(errors, []);
    });

    run('seeded: a document that asks by its address alone fetches the refused view', 'kept', async ({page, asked, at, origin}) => {
      await page.route('**/page2', async route => {
        const response = await route.fetch(), original = await response.text();
        const body = original.replace(/if\(\[[^\]]*\]\.includes\(d\.row\.name\)\)return\[\];/, '');
        assert.notEqual(body, original);
        await route.fulfill({response, body, headers: {...response.headers(), 'content-security-policy': policyOf(body)}});
      });
      await page.goto(origin + 'page2');
      await at('verify', '/verify?next=%2Fpage2');
      assert.ok(asked.includes('page2'));
    });

    run('keeps presses and tries a failed view again', 'kept', async ({page, asked, at, origin, module}) => {
      await page.goto(origin);
      await page.getByTestId('enter').click();
      await at('page3');
      let tries = 0;
      const held = Promise.withResolvers(), again = Promise.withResolvers();
      await page.route(module('page2'), async route => {
        if (!tries++) return route.abort();
        again.resolve();
        await held.promise;
        await route.fallback();
      });
      asked.length = 0;
      await page.goto(origin + 'page2', {waitUntil: 'commit'});
      await again.promise;
      // The document keeps its first markup, and its script holds the presses.
      assert.equal(await page.getByTestId('title').textContent(), 'home');
      await page.getByTestId('add').click();
      await page.getByTestId('add').click();
      held.resolve();
      await at('page2');
      assert.equal(await page.getByTestId('add').textContent(), '2');
      assert.deepEqual(asked, ['runtime', 'page2', 'page2']);
    });

    run('opens the page that a sign-in elsewhere allows while a view loads', 'kept', async ({page, open, at, origin, module}) => {
      const held = Promise.withResolvers(), asked = Promise.withResolvers();
      await page.route(module('verify'), async route => {
        asked.resolve();
        await held.promise;
        await route.fallback();
      });
      await page.goto(origin + 'page2', {waitUntil: 'commit'});
      await asked.promise;
      const other = await open();
      await other.page.goto(origin);
      await other.at('home', '/');
      await other.page.getByTestId('enter').click();
      await other.at('page3');
      await page.waitForFunction(() => Object.values(localStorage).some(value => value.includes('in')));
      held.resolve();
      await at('page2');
    });

    // Opens /page2 from /page3 in a signed-in session, reloads it, and runs `change` while its view
    // is on the way. The view must not show unless `shows`.
    const reloaded = (title, change, check, shows = false) => run(title, 'kept', async ({page, open, asked, errors, at, origin, module}) => {
      await page.goto(origin);
      await page.getByTestId('enter').click();
      await at('page3');
      await page.getByTestId('open').click();
      await at('page2');
      await page.addInitScript(() => {
        new MutationObserver(() => { globalThis.seen = !!globalThis.seen || document.body?.textContent.includes('Screen page2'); })
          .observe(document, {childList: true, subtree: true, characterData: true});
        const listen = EventTarget.prototype.addEventListener;
        globalThis.heard = [];
        EventTarget.prototype.addEventListener = function(type, ...rest) {
          heard.push(type);
          return listen.call(this, type, ...rest);
        };
      });
      const held = Promise.withResolvers(), waits = Promise.withResolvers();
      await page.route(module('page2'), async route => {
        waits.resolve();
        await held.promise;
        await route.fallback();
      });
      page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
      asked.length = 0;
      await page.reload({waitUntil: 'commit'});
      await waits.promise;
      await page.getByTestId('add').click();
      await change({page, open, origin, module});
      held.resolve();
      await check({page, asked, at});
      assert.equal(await page.evaluate(() => globalThis.seen), shows);
      assert.deepEqual(errors, []);
    });

    reloaded('shows nothing of a page after a sign-out elsewhere while its view loads', async ({page, open, origin, module}) => {
      // The sign-in view comes after the refused one.
      await page.route(module('verify'), async route => {
        await page.waitForTimeout(300);
        await route.fallback();
      });
      const other = await open();
      await other.page.goto(origin);
      await other.at('home', '/');
      await other.page.getByTestId('leave').click();
      await other.page.waitForFunction(() => !Object.values(localStorage).some(value => value.includes('in')));
    }, async ({asked, at}) => {
      await at('verify', '/verify?next=%2Fpage2');
      assert.deepEqual(asked, ['runtime', 'page2', 'verify']);
    });

    reloaded('opens the page that Back reaches while a view loads', async ({page}) => {
      await page.evaluate(() => history.back());
      await page.waitForURL('**/page3', {waitUntil: 'commit'});
      // Only the document's script listens yet.
      const session = ['storage', 'navigate', 'currententrychange', 'popstate', 'pagehide'];
      assert.deepEqual(await page.evaluate(types => heard.filter(type => types.includes(type)), session), []);
    }, async ({page, asked, at}) => {
      await at('page3');
      assert.deepEqual(asked, ['runtime', 'page2', 'page3']);
      assert.equal(await page.getByTestId('add').textContent(), '1');
    });

    reloaded('drops the visits of a sign-in that ended elsewhere while a view loads', async ({page, open, origin}) => {
      const runtime = readFileSync(join(sites.kept.out, sites.kept.regions.continuation), 'utf8');
      const other = await open();
      await other.page.goto(origin);
      await other.page.evaluate(key => localStorage.setItem(key, JSON.stringify({g: String(Date.now()), n: 'other', u: '/'})),
        runtime.match(/exact:af:[0-9a-f]+/)[0]);
      await page.waitForFunction(() => Object.keys(localStorage).some(key => key.startsWith('exact:af:')));
    }, async ({page, at}) => {
      await at('page2');
      const {stack} = await page.evaluate(() => (globalThis.navigation?.currentEntry.getState() ?? history.state).router);
      assert.deepEqual(stack.map(visit => visit[1]), ['home', 'page2']);
    }, true);

    reloaded('refuses an address that the app does not know while a view loads', async ({page}) => {
      await page.evaluate(() => history.pushState(null, '', '/nope'));
    }, async ({page, asked}) => {
      await page.getByText('"reason":"UnknownRoute"').waitFor();
      assert.deepEqual(asked, ['runtime', 'page2']);
    });

    run('attaches and opens nothing before its view arrives', 'acting', async ({page, asked, errors, at, origin, module}) => {
      await page.addInitScript(() => {
        const acts = globalThis.acts = [];
        const watch = (owner, key, name = () => key) => {
          const original = owner[key];
          owner[key] = function(...args) {
            if (Error().stack.includes('/regions/')) acts.push(name(...args));
            return new.target ? new original(...args) : original.apply(this, args);
          };
        };
        watch(EventTarget.prototype, 'addEventListener', type => type);
        for (const key of ['BroadcastChannel', 'setTimeout', 'requestAnimationFrame']) watch(globalThis, key);
      });
      const held = Promise.withResolvers(), waits = Promise.withResolvers(), hosts = [];
      // The document may ask for the module host early. The host runs only for the session.
      await page.route('**/exact-modules*', async route => {
        hosts.push(route.request().url());
        const response = await route.fetch();
        await route.fulfill({response, body: 'globalThis.hostRuns = (globalThis.hostRuns ?? 0) + 1;' + await response.text()});
      });
      await page.route(module('page2'), async route => {
        waits.resolve();
        await held.promise;
        await route.fallback();
      });
      await page.goto(origin + 'page2', {waitUntil: 'commit'});
      await waits.promise;
      assert.deepEqual(await page.evaluate(() => acts), []);
      assert.equal(await page.evaluate(() => globalThis.hostRuns), undefined);
      held.resolve();
      await at('page2');
      // One session lives: each of these attaches once.
      const counts = await page.evaluate(() => Object.fromEntries(['touchmove', 'online', 'BroadcastChannel']
        .map(name => [name, acts.filter(act => act === name).length])));
      assert.deepEqual(counts, {touchmove: 1, online: 1, BroadcastChannel: 2});
      await page.getByRole('button', {name: 'Inspect'}).click();
      await page.getByTestId('info').waitFor();
      assert.equal(hosts.length, 1);
      assert.equal(await page.evaluate(() => globalThis.hostRuns), 1);
      assert.deepEqual(asked, ['runtime', 'page2']);
      assert.deepEqual(errors, []);
    });

    // Answers the account paths from a login that `account.current` holds.
    const accounts = async context => {
      const account = {current: null, posts: []};
      await context.route('**/auth/*', async route => {
        const path = new URL(route.request().url()).pathname, headers = {'exact-login': account.current?.generation ?? 'none', 'cache-control': 'no-store'};
        if (path === '/auth/session') {
          await account.held;
          return route.fulfill({headers, json: {state: account.current ? 'signed-in' : 'signed-out', subject: account.current?.subject ?? '', error: ''}});
        }
        account.posts.push(path);
        account.current = path === '/auth/sign-in' ? login('alice') : null;
        return route.fulfill({headers, json: {ok: true, code: '', message: '', retryable: false}});
      });
      return account;
    };

    run('opens the account channel once the view of the page arrives', 'signed', async ({page, asked, errors, at, origin, module}) => {
      const account = await accounts(page.context()), held = Promise.withResolvers(), waits = Promise.withResolvers();
      await page.addInitScript(() => {
        const Channel = BroadcastChannel;
        globalThis.channels = [];
        globalThis.BroadcastChannel = class extends Channel {
          constructor(name) { super(name); if (name.startsWith('exact-auth:')) channels.push(name); }
        };
      });
      await page.route(module('verify'), async route => {
        waits.resolve();
        await held.promise;
        await route.fallback();
      });
      await page.goto(origin + 'verify', {waitUntil: 'commit'});
      await waits.promise;
      assert.deepEqual(await page.evaluate(() => channels), []);
      held.resolve();
      await at('verify');
      await page.getByTestId('state').filter({hasText: 'signed-out'}).waitFor();
      assert.equal(await page.evaluate(() => channels.length), 1);
      assert.deepEqual(asked, ['runtime', 'verify']);
      await page.getByTestId('open').click();
      await at('verify', '/verify?next=%2Fpage2');
      assert.deepEqual(asked, ['runtime', 'verify']);
      asked.length = 0;
      await page.getByTestId('enter').click();
      await page.getByTestId('state').filter({hasText: 'signed-in'}).waitFor();
      await page.getByTestId('open').click();
      await at('page2');
      assert.deepEqual(asked, ['page2']);
      assert.equal(await page.evaluate(() => channels.length), 1);
      assert.deepEqual(account.posts, ['/auth/sign-in']);
      assert.deepEqual(errors, []);
    });

    for (const [site, name, path] of [['signed', 'page2', '/page2'], ['panels', 'order', '/account/order']]) run(`signs out at once while the view of the next page loads (${site})`, site, async ({page, asked, errors, at, origin, module}) => {
      const account = await accounts(page.context()), held = Promise.withResolvers(), waits = Promise.withResolvers();
      await page.goto(origin);
      await page.getByTestId('enter').click();
      await page.getByTestId('state').filter({hasText: 'signed-in'}).waitFor();
      await page.getByTestId('open').click();
      await at(name, path);
      await page.evaluate(() => {
        const set = setTimeout;
        globalThis.retries = [];
        globalThis.setTimeout = (run, delay, ...rest) => delay === 1000 ? retries.push(run) : set(run, delay, ...rest);
      });
      let tries = 0;
      await page.route(module('verify'), async route => {
        if (route.request().method() === 'HEAD') return route.fallback();
        if (!tries++) return route.abort();
        waits.resolve();
        await held.promise;
        await route.fallback();
      });
      asked.length = 0;
      await page.getByTestId('leave').click();
      await page.getByText(`Screen ${name} row 0`).waitFor({state: 'detached'});
      await page.getByTestId('state').filter({hasText: 'signed-out'}).waitFor();
      await page.waitForFunction(() => retries.length);
      // A turn meanwhile keeps the page waiting for its view and starts no fetch of its own.
      for (const count of ['1', '2']) {
        await page.getByTestId('add').click();
        await page.getByTestId('add').filter({hasText: count}).waitFor();
      }
      assert.deepEqual([tries, await page.evaluate(() => retries.length)], [1, 1]);
      await page.evaluate(() => retries.pop()());
      await waits.promise;
      assert.equal(await page.locator('[data-testid=title]:not([inert] *)').count(), 0);
      held.resolve();
      await at('verify', '/verify?next=' + encodeURIComponent(path));
      assert.deepEqual(account.posts, ['/auth/sign-in', '/auth/sign-out']);
      assert.deepEqual(asked, ['verify', 'verify']);
      assert.deepEqual(errors, []);
    });

    run('keeps the address when a new release has removed the view of the sign-in page', 'signed', async ({page, errors, at, origin, module}) => {
      const account = await accounts(page.context()), asks = Promise.withResolvers(), held = Promise.withResolvers();
      account.current = login('alice');
      await page.goto(origin + 'page2');
      await at('page2');
      let removed = true;
      page.on('request', request => { if (request.isNavigationRequest()) removed = false; });
      await page.route(module('verify'), async route => {
        if (!removed) return route.fallback();
        if (route.request().method() === 'HEAD') return route.fulfill({status: 404});
        asks.resolve();
        await held.promise;
        return route.abort();
      });
      await page.getByTestId('leave').click();
      await asks.promise;
      await page.waitForURL('**/verify?next=%2Fpage2');
      await page.evaluate(() => history.replaceState(history.state, '', '#part'));
      held.resolve();
      await at('verify', '/verify?next=%2Fpage2');
      assert.deepEqual([removed, new URL(page.url()).hash], [false, '#part']);
      assert.deepEqual(errors, []);
    });

    run('holds a link that follows a change of login until its view arrives', 'signed', async ({page, asked, errors, at, origin, module}) => {
      const account = await accounts(page.context());
      account.current = login('alice');
      await page.goto(origin + 'page2');
      await at('page2');
      const verify = await hold(page, module('verify')), home = await hold(page, module('home'));
      asked.length = 0;
      await page.getByTestId('leave').click();
      await verify.waits.promise;
      await page.getByTestId('route').filter({hasText: 'verify'}).waitFor();
      await page.getByTestId('first').click();
      await home.waits.promise;
      await page.getByTestId('add').click();
      await page.getByTestId('add').filter({hasText: '1'}).waitFor();
      assert.equal(await page.getByTestId('route').textContent(), 'verify');
      home.held.resolve();
      await at('home', '/');
      verify.held.resolve();
      await page.getByTestId('add').click();
      await page.getByTestId('add').filter({hasText: '2'}).waitFor();
      await at('home', '/');
      assert.deepEqual(asked, ['verify', 'home']);
      assert.deepEqual(errors, []);
    });

    run('starts one worker for a browser sign-in, under its policy', 'browser', async ({page, asked, errors, at, origin}) => {
      page.on('console', message => { if (/Content.Security.Policy/i.test(message.text())) errors.push(message.text()); });
      await page.addInitScript(() => {
        const Own = Worker;
        globalThis.workers = [];
        globalThis.Worker = class extends Own {
          constructor(url) { super(url); workers.push(url); }
        };
      });
      await page.goto(origin + 'page2');
      await at('verify', '/verify?next=%2Fpage2');
      await page.getByTestId('state').filter({hasText: 'signed-out'}).waitFor();
      // The start that only asks for the view opens none.
      assert.deepEqual(await page.evaluate(() => workers), ['/exact-oauth-worker.js']);
      assert.deepEqual(asked, ['runtime', 'verify']);
      assert.deepEqual(errors, []);
    });

    // Holds the fetch of a view until the test lets it go.
    const hold = async (page, view) => {
      const held = Promise.withResolvers(), waits = Promise.withResolvers();
      await page.route(view, async route => {
        waits.resolve();
        await held.promise;
        await route.fallback();
      });
      return {held, waits};
    };

    run('follows Back and Forward while the view of a link loads', 'free', async ({page, errors, at, origin, module}) => {
      await accounts(page.context());
      await page.goto(origin);
      await page.getByTestId('state').filter({hasText: 'signed-out'}).waitFor();
      const page2 = await hold(page, module('page2'));
      await page.getByTestId('open').click();
      await page2.waits.promise;
      await page.goBack();
      await at('home', '/');
      await page.goForward();
      page2.held.resolve();
      await at('page2');
      assert.deepEqual(errors, []);
    });

    run('drops what waits for a view when the login changes', 'free', async ({page, open, errors, at, origin, module}) => {
      const account = await accounts(page.context());
      let posts = 0;
      await page.context().route('https://routes.example/keep', route => {
        posts++;
        return route.fulfill({json: {ok: true}, headers: {'access-control-allow-origin': '*'}});
      });
      const state = (page, text) => page.getByTestId('state').filter({hasText: text}).waitFor();
      const ready = page => page.evaluate(() => new Promise(done => setTimeout(done)));
      const start = async page => {
        await page.goto(origin);
        await page.getByTestId('buy').waitFor();
      };
      await start(page);
      const known = async (page, act) => {
        const answered = page.waitForResponse('**/auth/session');
        await act();
        await (await answered).finished();
        await ready(page);
      };
      const stays = async (name, view) => {
        view.held.resolve();
        await page.evaluate(path => import(path), sites.free.regions.templates[name]);
        await ready(page);
        await at('home', '/');
        assert.deepEqual([posts, await page.getByTestId('add').textContent()], [0, '0']);
      };
      // A press of the old login.
      await page.getByTestId('enter').click();
      await state(page, 'signed-in');
      const page3 = await hold(page, module('page3')), page4 = await hold(page, module('page4'));
      await page.getByTestId('buy').click();
      await page3.waits.promise;
      await known(page, () => page.getByTestId('leave').click());
      await state(page, 'signed-out');
      await stays('page3', page3);
      // A press while the page does not know its next login yet.
      await page.getByTestId('enter').click();
      await state(page, 'signed-in');
      const session = Promise.withResolvers();
      account.held = session.promise;
      await page.getByTestId('leave').click();
      await state(page, 'signed-out');
      await page.getByTestId('follow').click();
      await page4.waits.promise;
      await known(page, session.resolve);
      await stays('page4', page4);
      // A link has moved the address, so its page still opens.
      await page.getByTestId('enter').click();
      await state(page, 'signed-in');
      const page2 = await hold(page, module('page2'));
      await page.getByTestId('open').click();
      await page2.waits.promise;
      await page.getByTestId('leave').click();
      await state(page, 'signed-out');
      page2.held.resolve();
      await at('page2');
      assert.deepEqual(errors, []);
      // The first answer of a document changes no login.
      const next = await open(), first = Promise.withResolvers(), view = await hold(next.page, module('page4'));
      account.held = first.promise;
      await start(next.page);
      await next.page.getByTestId('follow').click();
      await view.waits.promise;
      await known(next.page, first.resolve);
      view.held.resolve();
      await next.at('page4');
      await next.page.getByTestId('add').filter({hasText: '1'}).waitFor();
      assert.deepEqual(next.errors, []);
    });

    run('takes over the request that the document sent', 'sent', async ({page, errors, at, origin, module}) => {
      const reads = [], held = Promise.withResolvers();
      await page.route('https://routes.example/**', route => {
        reads.push(route.request().url());
        return route.fulfill({json: {id: 'me'}, headers: {'access-control-allow-origin': '*'}});
      });
      await page.route(module('home'), async route => {
        await held.promise;
        await route.fallback();
      });
      const sent = page.waitForRequest('https://routes.example/**');
      await page.goto(origin, {waitUntil: 'commit'});
      await sent;
      held.resolve();
      await at('home', '/');
      await page.getByTestId('who').filter({hasText: 'me'}).waitFor();
      assert.equal(reads.length, 1);
      assert.deepEqual(errors, []);
    });

    for (const site of ['top', 'panel']) run(`fetches the view of a tab when it first shows it (${site})`, site, async ({page, asked, errors, at, origin}) => {
      await page.goto(origin + 'find');
      await at('find');
      assert.deepEqual(asked.sort(), ['find', 'runtime']);
      asked.length = 0;
      await page.getByTestId('add').click();
      for (const name of ['cart', 'find', 'cart']) {
        await page.getByTestId('tab-' + name).click();
        await at(name);
      }
      assert.deepEqual(asked, ['cart']);
      await page.goBack();
      await at('find');
      await page.getByTestId('open').click();
      await at('order', '/account/order');
      assert.equal(await page.getByTestId('add').textContent(), '1');
      assert.deepEqual(errors, []);
    });

    run('starts with every view that a list of all tabs draws', 'list', async ({page, asked, errors, at, origin}) => {
      await page.goto(origin + 'verify');
      await at('verify');
      assert.deepEqual(asked.sort(), ['runtime', 'verify', ...tabs].sort());
      await page.goto(origin + 'find');
      await at('find');
      await page.getByTestId('open').click();
      await at('order', '/account/order');
      await page.getByTestId('tab-home').click();
      await at('home', '/');
      // The other tab still has two pages after a reload.
      asked.length = 0;
      await page.reload();
      await at('home', '/');
      await page.locator('[data-testid=title]').filter({hasText: 'order'}).waitFor({state: 'attached'});
      assert.deepEqual(asked.sort(), ['order', 'runtime', ...tabs].sort());
      assert.deepEqual(errors, []);
    });

    run('asks the guard of a tab before the view of any page', 'members', async ({page, asked, errors, at, origin}) => {
      // The account tab is clean, so its guard leaves /find open (LLP 1212.001 D1).
      await page.goto(origin + 'find');
      await at('find');
      assert.deepEqual(asked, ['runtime', 'find']);
      asked.length = 0;
      await page.goto(origin + 'account');
      await at('verify', '/verify?next=%2Faccount');
      // The page that the guard names opens above the first page.
      assert.equal(asked[0], 'runtime');
      assert.deepEqual(asked.sort(), ['home', 'runtime', 'verify']);
      asked.length = 0;
      await page.getByTestId('enter').click();
      await at('account');
      assert.deepEqual(asked, ['account']);
      await page.reload();
      await at('account');
      assert.deepEqual(asked, ['account', 'runtime', 'account']);
      assert.deepEqual(errors, []);
    });

    for (const [site, first, second] of [['entries', [], []], ['heads', [], []], ['apart', ['$start:0'], ['$start:1']]])
      run(`opens a page with a document of its own (${site})`, site, async ({page, asked, errors, at, origin}) => {
        const reads = [], titled = async name => { if (site === 'heads') await page.waitForFunction(name => document.title === name, name); };
        assert.ok(['home', 'verify', 'page3'].every(name => Object.values(sites[site].regions.entries).some(entry => entry.route === name)));
        await page.route('https://routes.example/**', route => {
          reads.push(route.request().url());
          return route.fulfill({json: {id: 'me'}, headers: {'access-control-allow-origin': '*'}});
        });
        const modules = async (names, act) => {
          asked.length = 0;
          await act();
          assert.deepEqual(asked.sort(), [...names].sort());
        };
        await modules([...first, 'runtime', 'verify'], async () => {
          await page.goto(origin + 'verify');
          assert.doesNotMatch(await (await fetch(origin + 'verify')).text(), /Screen (?!verify)/);
          await at('verify');
        });
        await modules([...second, 'runtime', 'verify'], async () => {
          await page.goto(origin + 'page3');
          await at('verify', '/verify?next=%2Fpage3');
          await titled('verify');
        });
        reads.length = 0;
        await modules(['page3'], async () => {
          await page.getByTestId('enter').click();
          await at('page3');
        });
        await modules([...second, 'runtime', 'page3'], async () => {
          await page.goto(origin + 'page3');
          await at('page3');
          await titled('page3');
        });
        await modules([...first, 'home', 'runtime'], async () => {
          await page.goto(origin);
          await at('home', '/');
        });
        await page.getByTestId('add').click();
        assert.equal(await page.getByTestId('add').textContent(), '1');
        assert.equal(reads.length, site === 'apart' ? 2 : 0);
        assert.deepEqual(errors, []);
      });

    run('fetches no view while a guard waits for its answer', 'asked', async ({page, asked, errors, at, origin}) => {
      for (const [id, name, path] of [['other', 'verify', '/verify?next=%2Fpage2'], ['me', 'page2', '/page2']]) {
        const answer = Promise.withResolvers(), waits = Promise.withResolvers();
        await page.unrouteAll();
        await page.route('https://routes.example/**', async route => {
          waits.resolve();
          await answer.promise;
          await route.fulfill({json: {id}, headers: {'access-control-allow-origin': '*'}});
        });
        asked.length = 0;
        await page.goto(origin + 'page2');
        await waits.promise;
        await page.getByTestId('title').waitFor({state: 'detached'});
        assert.deepEqual(asked, ['runtime']);
        answer.resolve();
        await at(name, path);
        assert.deepEqual(asked, ['runtime', name]);
      }
      assert.deepEqual(errors, []);
    });
  }
}
