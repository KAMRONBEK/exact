// The guide's Convex apps (docs/site/pages/typescript.md) keep a sign-in across reloads and tabs.
// The test's server is the site, a Convex deployment with Convex Auth. It needs
// SDK_MATRIX, a directory with `convex` in its node_modules.
import { afterAll, afterEach, beforeAll, expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../../../tools/browser/launch.mjs';
import { access, blocks, connect, message, publish, swap } from './support.mjs';

const KEEP = 'Keep the Convex sign-in on the web';

const root = mkdtempSync(join(tmpdir(), 'exact-convex-'));
const site = join(root, 'app/site');
let browser, server, context, play;

/** What the servers know and how they behave in one test. */
const fresh = () => ({
  life: 3600, serial: 0, access: new Map(), sessions: new Map(), exchanges: 0, running: 0, most: 0, revoked: [],
  // A test sets one to a promise, and the answer waits for it.
  signIn: null, signOut: null, refresh: null,
});

function tokens(user, family = {}) {
  const refreshToken = 'REFRESH' + ++play.serial;
  play.newest = refreshToken;
  play.sessions.set(refreshToken, { user, used: false, family });
  return { accessToken: access(play, user), refreshToken };
}

const functions = {
  async 'auth:signInWithUsernamePassword'({ username, password }) {
    if (play.signIn) play.asked();
    await play.signIn;
    return password === 'right'
      ? { status: 'complete', tokens: tokens(username) } : { status: 'error', userError: { error: 'INVALID_CREDENTIALS' } };
  },
  async 'auth:refreshSession'({ refreshToken }) {
    const session = play.sessions.get(refreshToken);
    play.exchanges++;
    if (play.refresh) play.asked();
    await play.refresh;
    // As in Convex Auth 2.1, a token whose reply was lost works again until a later one is used.
    if (!session || session.used && session.family.used !== session) return { kind: 'noSession' };
    session.used = true;
    session.family.used = session;
    return { kind: 'rotated', tokens: tokens(session.user, session.family) };
  },
  async 'auth:signOut'({ refreshToken }) {
    play.revoked.push(refreshToken);
    if (play.signOut) play.asked();
    await play.signOut;
    play.sessions.delete(refreshToken);
    return null;
  },
};

async function mutate(name, args) {
  play.most = Math.max(play.most, ++play.running);
  const result = await functions[name](args);
  play.running--;
  return result;
}

beforeAll(async () => {
  server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request, server) {
      const { pathname } = new URL(request.url);
      if (pathname.startsWith('/api/')) {
        return connect(request, server);
      }
      const file = Bun.file(join(site, pathname));
      return new Response(await file.exists() ? file : Bun.file(join(site, 'index.html')));
    },
    websocket: { message: (socket, text) => message(play, socket, text, mutate) },
  });
  const [source] = blocks('Sign in to Convex', 'ts app.ts'), [imported, client] = blocks(KEEP, 'ts')[0].split('\n\n');
  publish(join(root, 'app'), site, server, {
    'app.ts': imported + '\n' + swap(source, 'const client = convexAccount(import.meta.env.CONVEX_URL, convexAuth(api.auth))',
      // An exchange over HTTP fails without a network, where the Convex client waits. Whatever the
      // error is called, the package asks again.
      swap(client.trim(), 'convexAuth(api.auth)', '{ ...auth, refresh: (mutate, token) => "offline" in globalThis ? Promise.reject(new DOMException("offline", "NotSupportedError")) : auth.refresh(mutate, token) }')
        .replace('const client', 'const auth = convexAuth(api.auth)\nconst client')),
  });
  browser = await suiteBrowser();
}, 300_000);
afterEach(async () => {
  await context?.close();
  context = undefined;
});
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
  rmSync(root, { recursive: true, force: true });
});

async function start(options) {
  play = Object.assign(fresh(), options);
  context = await browser.newContext();
  const errors = [];
  context.on('weberror', error => errors.push(error.error().message));
  return errors;
}
async function tab() {
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  await page.goto(server.url.href);
  return page;
}
const press = (page, name) => page.getByRole('button', { name, exact: true }).click();
async function signIn(page, name, password = 'right') {
  await page.getByLabel('Name').fill(name);
  await page.getByLabel('Password').fill(password);
  await press(page, 'Sign in');
}
const shows = (page, text) => page.getByText(text, { exact: true }).waitFor();
const signedOut = page => page.getByRole('button', { name: 'Sign in', exact: true }).waitFor();
async function exchanged(count) {
  for (const end = Date.now() + 15_000; play.exchanges < count; await Bun.sleep(50)) {
    if (Date.now() > end) throw Error(`${play.exchanges} of ${count} exchanges`);
  }
}
async function revoked(count) {
  for (const end = Date.now() + 5_000; play.revoked.length < count; await Bun.sleep(50)) {
    if (Date.now() > end) throw Error('The server heard of no sign-out');
  }
}
const stored = page => page.evaluate(() => localStorage.getItem('exact.convex messages'));
/** Runs `work` while the server holds back its answer to `name`, once it has the question. */
async function during(name, work, ask) {
  const answer = Promise.withResolvers(), asked = Promise.withResolvers();
  play[name] = answer.promise;
  play.asked = asked.resolve;
  await ask();
  await asked.promise;
  await work(answer.resolve);
  answer.resolve();
  play[name] = null;
}

const removed = page => page.waitForFunction(() => localStorage.getItem('exact.convex messages') === null);
const settled = page => page.getByRole('button', { name: 'Sign out', exact: true, disabled: false }).waitFor();
const REFUSED = 'Check the name and the password.';

test('tabs share a sign-in across reloads and resets', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signedOut(first);
  await signedOut(second);
  expect(play.exchanges).toBe(0);
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');

  await first.reload();
  await shows(first, 'for kit');
  expect(await stored(first)).toContain('REFRESH');
  expect(await stored(first)).not.toContain('SIGNATURE');

  // A reset alone starts a new client, which finds the sign-in.
  const before = play.exchanges;
  await press(first, 'Start over');
  await exchanged(before + 1);
  await shows(first, 'for kit');

  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(play.revoked).toEqual([play.newest]);
  await removed(first);
  await first.reload();
  await signedOut(first);

  // Somebody else signs in, in the other tab.
  await signIn(second, 'robin');
  await shows(second, 'for robin');
  await shows(first, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('a wrong password on top of a sign-in signs everyone out', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(second, 'for kit');
  await shows(first, 'for kit');
  await press(first, 'Enter wrongly');
  await shows(first, REFUSED);
  await signedOut(second);
  await removed(first);
  await shows(first, REFUSED);
  await first.reload();
  await signedOut(first);
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-in replaces an account that another tab is refreshing', async () => {
  const errors = await start();
  const first = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  let second;
  await during('refresh', async answer => {
    await press(first, 'Enter again');
    await first.waitForFunction(async () => (await navigator.locks.query()).pending.length === 1);
    answer();
    await shows(first, 'for robin');
  }, async () => { second = await tab(); });
  await shows(second, 'for robin');
  await first.reload();
  await shows(first, 'for robin');
  expect(play.most).toBe(1);
  expect(errors).toEqual([]);
}, 60_000);

test('one tab at a time exchanges the token, also after a reset during an exchange', async () => {
  // The client asks for the next token ten seconds before this one expires.
  const errors = await start({ life: 12 });
  const pages = [await tab(), await tab(), await tab()];
  await signIn(pages[0], 'kit');
  for (const page of pages) await shows(page, 'for kit');
  // Only the cookie store has requests to cancel.
  await pages[0].evaluate(() => {
    globalThis.controllers = 0;
    globalThis.AbortController = class extends AbortController { constructor() { super(); controllers++; } };
  });
  await exchanged(12);
  expect(play.most).toBe(1);
  expect(await pages[0].evaluate(() => controllers)).toBe(0);
  for (const page of pages) await shows(page, 'for kit');

  await pages[1].close();
  await pages[2].close();
  const [page] = pages;
  await during('refresh', async () => {
    const before = play.exchanges;
    await press(page, 'Start over');
    // The new client has the lock although the exchange before it never ended on the page.
    await exchanged(before + 1);
  }, async () => {});
  await shows(page, 'for kit');
  await exchanged(play.exchanges + 1);
  await page.reload();
  await shows(page, 'for kit');
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-out ends the session whose token another tab has exchanged', async () => {
  await start();
  const first = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  const second = await tab();
  await shows(second, 'for kit');
  expect(play.exchanges).toBe(1);
  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(play.revoked).toEqual([play.newest]);
}, 60_000);

test('a sign-out during a restore ends the session whose token another tab exchanges', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  for (const page of [first, second]) await shows(page, 'for kit');
  await during('refresh', async answer => {
    await first.reload();
    await first.waitForFunction(async () => (await navigator.locks.query()).pending.length === 1);
    await press(first, 'Leave');
    answer();
    await revoked(1);
  }, () => press(second, 'Start over'));
  for (const page of [first, second]) await signedOut(page);
  expect(play.revoked).toEqual([play.newest]);
  await removed(first);
  expect(errors).toEqual([]);
}, 60_000);

for (const answers of [true, false]) {
  test(`a sign-in during a slow sign-out ${answers ? 'with' : 'without'} an answer decides`, async () => {
    const errors = await start();
    const page = await tab();
    await signIn(page, 'kit');
    await shows(page, 'for kit');
    await during('signOut', async answer => {
      await press(page, 'Enter again');
      await shows(page, 'for robin');
      if (answers) answer();
      // The sign-out has ended once its button works again.
      await settled(page);
    }, () => press(page, 'Sign out'));
    await shows(page, 'for robin');

    await during('signOut', async answer => {
      await press(page, 'Enter wrongly');
      if (answers) answer();
      await signedOut(page);
    }, () => press(page, 'Sign out'));
    await signedOut(page);
    await removed(page);
    await page.reload();
    await signedOut(page);
    expect(errors).toEqual([]);
  }, 60_000);
}

test('a sign-out waits for a new sign-in that takes longer than its own limit', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.clock.install();
  await during('signOut', () => during('signIn', async answer => {
    await page.clock.fastForward(4000);
    answer();
    await shows(page, 'for robin');
  }, () => press(page, 'Enter again')), () => press(page, 'Sign out'));
  await settled(page);
  await shows(page, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('an exchange that failed is tried again after one second', async () => {
  await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.evaluate(() => {
    const request = navigator.locks.request.bind(navigator.locks);
    globalThis.failed = 0;
    navigator.locks.request = (...args) => request(...args).catch(error => { failed++; throw error; });
    globalThis.offline = true;
  });
  await press(page, 'Start over');
  await page.waitForFunction(() => failed === 1, undefined, { polling: 'raf' });
  await page.evaluate(() => { delete globalThis.offline; });
  await page.clock.runFor(1000);
  await exchanged(1);
  await page.clock.resume();
  await shows(page, 'for kit');
}, 60_000);

test('a sign-out without an answer ends here and in the other tab, which can sign in at once', async () => {
  await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');
  await during('signOut', async () => {
    await signedOut(first);
    await signedOut(second);
    await signIn(second, 'robin');
    await shows(second, 'for robin');
    await shows(first, 'for robin');
  }, () => press(first, 'Sign out'));
}, 60_000);

test('signing out during a restore leaves nobody signed in', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await during('refresh', async () => {
    await press(page, 'Leave');
    await signedOut(page);
    await removed(page);
    // The server ends the session of a token whose exchange still runs.
    await revoked(1);
  }, () => page.reload());
  expect(play.revoked).toEqual(['REFRESH1']);
  await page.reload();
  await signedOut(page);
  expect(play.exchanges).toBe(1);
  expect(errors).toEqual([]);
}, 60_000);

test('without storage the sign-in lasts on this page, and a token left behind is reported', async () => {
  await start();
  const page = await tab();
  const block = name => page.evaluate(name => {
    Storage.prototype[name] = () => { throw new DOMException('blocked', 'SecurityError') };
  }, name);
  await block('setItem');
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  expect(await stored(page)).toBe(null);
  await page.reload();
  await signedOut(page);

  await signIn(page, 'robin');
  await shows(page, 'for robin');
  await block('removeItem');
  await press(page, 'Sign out');
  await shows(page, 'This device may still keep the sign-in.');
  await signedOut(page);
  expect(play.revoked).toEqual([play.newest]);
}, 60_000);

test('a page that cannot read storage signs in and out', async () => {
  const errors = await start();
  const block = names => { for (const name of names) Storage.prototype[name] = () => { throw new DOMException('blocked', 'SecurityError') }; };
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.evaluate(block, ['getItem']);
  await press(page, 'Sign out');
  await signedOut(page);
  expect(play.revoked).toEqual([play.newest]);
  expect(await page.evaluate(() => 'exact.convex messages' in localStorage)).toBe(false);

  await context.addInitScript(block, ['getItem', 'setItem', 'removeItem']);
  await page.reload();
  await signedOut(page);
  await press(page, 'Leave');
  await signIn(page, 'kit', 'wrong');
  await shows(page, REFUSED);
  expect(await page.getByText('This device may still keep the sign-in.').count()).toBe(0);
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await press(page, 'Sign out');
  await signedOut(page);
  expect(play.revoked[1]).toBe(play.newest);
  expect(errors).toEqual([]);
}, 60_000);

test('a browser without Web Locks keeps and shares the sign-in', async () => {
  const errors = await start();
  await context.addInitScript(() => Object.defineProperty(navigator, 'locks', { value: undefined }));
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');
  await first.reload();
  await shows(first, 'for kit');
  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(errors).toEqual([]);
}, 60_000);

/** The package alone, with connections that open and never answer. `open` has those not closed. */
async function alone(name, run) {
  const app = join(root, name), open = new Set(), { WebSocket } = globalThis;
  mkdirSync(app);
  cpSync(join(import.meta.dir, '../index.ts'), join(app, 'index.ts'));
  symlinkSync(join(process.env.SDK_MATRIX, 'node_modules'), join(app, 'node_modules'));
  const { convexAccount } = await import(join(app, 'index.ts'));
  globalThis.WebSocket = class extends EventTarget {
    constructor() {
      super();
      open.add(this);
      setTimeout(() => this.onopen?.(), 0);
    }
    send() {}
    close() { open.delete(this); setTimeout(() => this.onclose?.({ code: 1000 }), 0); }
  };
  try { await run(auth => convexAccount('https://example.com', auth), open); } finally { Object.assign(globalThis, { WebSocket }); }
}

test('a request that throws at once leaves no connection open', () => alone('throws', async (account, open) => {
  let opened;
  const { signIn } = account({
    signIn(mutate) {
      void mutate('auth:start', {}).catch(() => {});
      opened = open.size;
      throw Error('The second request was not ready');
    },
  });
  await expect(signIn()).rejects.toThrow('not ready');
  await Bun.sleep(100);
  expect([opened, open.size]).toEqual([1, 0]);
}), 60_000);

test('a sign-out reaches the connection before a sign-in of the same turn closes it', () => alone('turn', async (account, open) => {
  const heard = [];
  const { signIn, signOut } = account({
    async signIn() { heard.push('sign-in'); return { accessToken: 'ACCESS', refreshToken: 'REFRESH' }; },
    async signOut(_, token) { heard.push(`sign-out of ${token} with ${open.size} open`); },
  });
  void signIn();
  while (!open.size) await Bun.sleep(5);
  const left = signOut();
  void signIn();
  expect(await left).toBe(true);
  expect(heard).toEqual(['sign-in', 'sign-out of REFRESH with 1 open', 'sign-in']);
  await signOut();
}), 60_000);
