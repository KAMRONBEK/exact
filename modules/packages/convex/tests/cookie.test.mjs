// The guide's Convex app keeps a sign-in in an HttpOnly cookie of an auth server, which is the page's
// own origin or a sibling on the same site. It needs SDK_MATRIX, a directory with `convex` in its
// node_modules.
import { afterAll, afterEach, beforeAll, expect, test } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../../../tools/browser/launch.mjs';
import { access, blocks, connect, message, publish, swap } from './support.mjs';

const KEEP = 'Keep the Convex sign-in in a cookie';
const COOKIE = 'better-auth.session_token';
const ENTRY = 'exact.convex messages', MARK = 'exact.convex-left messages';
const root = mkdtempSync(join(tmpdir(), 'exact-convex-cookie-'));
const places = ['own', 'sibling'];
const host = place => place === 'own' ? 'own.site.localhost' : 'app.site.localhost';
const page = place => `http://${host(place)}:${server.port}`;
const auth = place => place === 'own' ? page(place) : `http://auth.site.localhost:${doors.port}`;
let browser, server, doors, context, play;

const TOKEN = 'convex/token', SIGN_IN = 'sign-in/email', SIGN_OUT = 'sign-out';

/**
 * What the servers know. `deaf` refuses each sign-out with a 401. `held` has a promise for each path
 * whose answer waits, and others take `delay` ms. `ill` replaces every answer, and the server does
 * nothing then.
 */
const fresh = () => ({
  ill: undefined, life: 3600, delay: 0, named: true, deaf: false, serial: 0, access: new Map(), sessions: new Map(), heard: [], revoked: [], running: 0, most: 0, held: {},
});

/** Starts a session and returns the value of its cookie. */
function session(user) {
  const secret = 'SECRET' + ++play.serial;
  play.sessions.set(secret, { id: 'session-' + user, user });
  return secret;
}

/** The routes of Better Auth. */
async function answer(request) {
  const path = new URL(request.url).pathname.slice('/api/auth/'.length);
  const headers = new Headers({
    'access-control-allow-origin': page('sibling'), 'access-control-allow-credentials': 'true',
    'access-control-allow-headers': 'content-type', 'access-control-allow-methods': 'GET, POST',
  });
  if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers });
  const secret = new Bun.CookieMap(request.headers.get('cookie') ?? '').get(COOKIE), known = play.sessions.get(secret);
  const json = (status, body) => Response.json(body, { status, headers });
  play.heard.push(path);
  if (play.ill) return await play.ill() ?? json(500, null);
  // The answer can come after the test, and must not count in the next one.
  const asked = play;
  asked.most = Math.max(asked.most, ++asked.running);
  const wait = play.held[path];
  const login = path === SIGN_IN && await request.json();
  let reply;
  if (path === TOKEN) {
    reply = known ? json(200, { token: access(play, known.user, play.named && { sessionId: known.id }) }) : json(401, null);
  } else if (path === SIGN_IN && login.password === 'right') {
    headers.append('set-cookie', `${COOKIE}=${session(login.email)}; Path=/; HttpOnly; SameSite=Lax`);
    reply = json(200, { user: { email: login.email } });
  } else if (path === SIGN_IN) reply = json(401, { code: 'INVALID_EMAIL_OR_PASSWORD' });
  else if (play.deaf) reply = json(401, null);
  else {
    if (known) play.revoked.push(known.user);
    play.sessions.delete(secret);
    headers.append('set-cookie', `${COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax`);
    reply = json(200, { success: true });
  }
  wait?.asked();
  await (wait?.answer ?? Bun.sleep(play.delay));
  asked.running--;
  return reply;
}

beforeAll(async () => {
  doors = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: answer });
  server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request, server) {
      const { pathname, hostname } = new URL(request.url);
      if (pathname.startsWith('/api/auth/')) return answer(request);
      if (pathname.startsWith('/api/')) return connect(request, server);
      const site = join(root, hostname === host('own') ? 'own' : 'sibling', 'site'), file = Bun.file(join(site, pathname));
      return new Response(await file.exists() ? file : Bun.file(join(site, 'index.html')));
    },
    websocket: { message: (socket, text) => message(play, socket, text) },
  });
  const [source] = blocks(KEEP, 'ts app.ts'), [file] = blocks(KEEP, 'ts cookie-auth.ts');
  for (const place of places) publish(join(root, place), join(root, place, 'site'), server, {
    'app.ts': source,
    // A server can also reject without an error.
    'cookie-auth.ts': swap(file, 'https://auth.example.com', auth(place)) + `
const { refresh: fetched } = cookieAuth
cookieAuth.refresh = (init) => "refusals" in globalThis ? (Object(globalThis).refusals++, Promise.reject()) : fetched(init)
`,
  });
  browser = await suiteBrowser();
}, 300_000);
afterEach(async () => {
  for (const wait of Object.values(play?.held ?? {})) wait.release();
  await context?.close();
  context = undefined;
});
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
  doors?.stop(true);
  rmSync(root, { recursive: true, force: true });
});

/** `init` runs in each page before its scripts. */
async function start(options, init) {
  play = Object.assign(fresh(), options);
  context = await browser.newContext();
  if (init) await context.addInitScript(init);
  const errors = [];
  context.on('weberror', error => errors.push(error.error().message));
  return errors;
}
async function tab(place = 'sibling') {
  const tab = await context.newPage();
  tab.setDefaultTimeout(15_000);
  await tab.goto(page(place));
  return tab;
}
const press = (tab, name) => tab.getByRole('button', { name, exact: true }).click();
async function signIn(tab, name) {
  await tab.getByLabel('Name').fill(name);
  await tab.getByLabel('Password').fill('right');
  await press(tab, 'Sign in');
}
const shows = (tab, text) => tab.getByText(text, { exact: true }).waitFor();
const signedOut = tab => tab.getByRole('button', { name: 'Sign in', exact: true }).waitFor();
/** The requests for `path`, or all. */
const count = path => play.heard.filter(heard => !path || heard === path).length;
async function heard(path, times) {
  for (const end = Date.now() + 30_000; count(path) < times; await Bun.sleep(50)) {
    if (Date.now() > end) throw Error(`${count(path)} of ${times} requests for ${path}`);
  }
}
/** Holds the answers to `path`. `asked` resolves once the server has one to hold. */
function hold(path) {
  const answer = Promise.withResolvers(), asked = Promise.withResolvers();
  const wait = play.held[path] = {
    answer: answer.promise, asked: asked.resolve, heard: asked.promise,
    release() { delete play.held[path]; answer.resolve(); },
  };
  return wait;
}
const entry = (tab, name = ENTRY) => tab.evaluate(name => localStorage.getItem(name), name);
const marked = async tab => await entry(tab, MARK) !== null;
const unmarked = tab => tab.waitForFunction(name => localStorage.getItem(name) === null, MARK);
/** No tab asks the server or waits to. */
const idle = tab => tab.waitForFunction(async () => {
  const { held, pending } = await navigator.locks.query();
  return !held.length && !pending.length;
});
/** The cookie's owner, as the server sees it. */
async function owner(place = 'sibling') {
  const cookie = (await context.cookies(auth(place))).find(({ name }) => name === COOKIE);
  return play.sessions.get(cookie?.value)?.user;
}
const cookieOf = user =>
  ({ name: COOKIE, value: session(user), domain: 'auth.site.localhost', path: '/', httpOnly: true, secure: false, sameSite: 'Lax', expires: -1 });
/** Signs somebody in on another site of the same auth server, which tells the app nothing. */
async function elsewhere(user) {
  await context.addCookies([cookieOf(user)]);
  expect(await owner()).toBe(user);
}
const WARNING = 'This device may still keep the sign-in.', ENDED = 'The sign-in ended. Sign in again.';


for (const place of places) {
  test(`tabs share a cookie that no script can read (${place} origin)`, async () => {
    const errors = await start();
    const first = await tab(place), second = await tab(place);
    await signedOut(first);
    await signedOut(second);
    expect(await first.getByText(ENDED).count()).toBe(0);
    await signIn(first, 'kit');
    await shows(first, 'for kit');
    await shows(second, 'for kit');

    await first.reload();
    await shows(first, 'for kit');
    const [cookie] = await context.cookies(auth(place));
    expect(cookie).toMatchObject({ name: COOKIE, httpOnly: true });
    const seen = await first.evaluate(() => JSON.stringify([document.cookie, { ...localStorage }, { ...sessionStorage }, document.documentElement.outerHTML]));
    for (const secret of ['SECRET', 'SIGNATURE']) expect(seen).not.toContain(secret);
    expect(await entry(first)).toBe('session-kit');

    // A reset starts a new client, which finds the sign-in.
    const before = count(TOKEN);
    await press(first, 'Start over');
    await heard(TOKEN, before + 1);
    await shows(first, 'for kit');

    await press(second, 'Sign out');
    await signedOut(second);
    await signedOut(first);
    await unmarked(second);
    expect(play.revoked).toEqual(['kit']);
    expect(await owner(place)).toBe(undefined);
    await first.reload();
    await signedOut(first);

    await signIn(second, 'robin');
    await shows(second, 'for robin');
    await shows(first, 'for robin');
    expect(play.revoked).toEqual(['kit']);
    expect(errors).toEqual([]);
  }, 60_000);

  test(`one tab at a time asks for the next token (${place} origin)`, async () => {
    // The client asks for the next token ten seconds before this one expires.
    const errors = await start({ life: 12, delay: 100 });
    const tabs = [await tab(place), await tab(place), await tab(place)];
    await signIn(tabs[0], 'kit');
    for (const tab of tabs) await shows(tab, 'for kit');
    await heard(TOKEN, count(TOKEN) + 9);
    expect(play.most).toBe(1);
    for (const tab of tabs) await shows(tab, 'for kit');
    expect(errors).toEqual([]);
  }, 60_000);
}

test('the next token of somebody else replaces the account', async () => {
  const errors = await start({ life: 12 });
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await elsewhere('robin');
  await shows(page, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-out ends the session that the cookie has now', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await elsewhere('robin');
  await press(page, 'Sign out');
  await signedOut(page);
  await unmarked(page);
  await idle(page);
  expect(play.revoked).toEqual(['robin']);
  expect(await owner()).toBe(undefined);

  // Nobody is known here, and the page asks nothing.
  await elsewhere('sam');
  await press(page, 'Leave');
  await heard(SIGN_OUT, 2);
  await idle(page);
  expect(play.revoked).toEqual(['robin', 'sam']);
  expect(await marked(page)).toBe(false);
  expect(errors).toEqual([]);
}, 60_000);

test('a start with any mark signs out, and an entry of `keptInStorage` is none', async () => {
  const errors = await start();
  const page = await tab();
  await signedOut(page);
  await idle(page);
  await elsewhere('kit');
  await page.evaluate(name => localStorage.setItem(name, '["1,2,3,4","REFRESH1"]'), ENTRY);
  const wait = hold(TOKEN);
  await page.reload();
  await wait.heard;
  play.held = {};
  await press(page, 'Leave');
  await heard(SIGN_OUT, 1);
  await idle(page);
  expect(play.revoked).toEqual(['kit']);
  expect([await entry(page), await marked(page)]).toEqual([null, false]);

  await elsewhere('robin');
  await page.evaluate(name => localStorage.setItem(name, ''), MARK);
  await page.reload();
  await signedOut(page);
  await unmarked(page);
  expect(play.revoked).toEqual(['kit', 'robin']);
  wait.release();
  expect(errors).toEqual([]);
}, 60_000);

test('a request starts once the one before it has ended', async () => {
  const errors = await start({}, () => {
    globalThis.order = [];
    const plain = fetch;
    // A request that takes a moment to stop.
    globalThis.fetch = (url, init) => {
      const path = new URL(url).pathname.slice('/api/auth/'.length);
      order.push(path);
      return plain(url, init).catch(async error => {
        await new Promise(resolve => setTimeout(resolve, 300));
        order.push('end of ' + path);
        throw error;
      });
    };
  });
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.evaluate(() => { order = []; });
  const wait = hold(SIGN_OUT);
  await press(page, 'Leave');
  await wait.heard;
  play.held = {};
  await press(page, 'Enter again');
  await shows(page, 'for robin');
  expect(await page.evaluate(() => order)).toEqual([SIGN_OUT, 'end of ' + SIGN_OUT, SIGN_OUT, SIGN_IN, TOKEN]);
  wait.release();
  await page.reload();
  await shows(page, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('a tab that has not heard of a sign-out does not undo it', async () => {
  const errors = await start();
  const first = await tab(), second = await context.newPage();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  // As if the events came after the answer.
  await second.addInitScript(() => {
    const add = globalThis.addEventListener;
    globalThis.addEventListener = (type, ...rest) => { if (type !== 'storage') add(type, ...rest); };
  });
  const wait = hold(TOKEN);
  await second.goto(page('sibling'));
  await wait.heard;
  delete play.held[TOKEN];
  await press(first, 'Sign out');
  await first.waitForFunction(name => localStorage.getItem(name) !== null, MARK);
  wait.release();
  await signedOut(first);
  await unmarked(first);
  await idle(first);
  expect(play.revoked).toEqual(['kit']);
  expect(await owner()).toBe(undefined);
  expect([await entry(first), await marked(first)]).toEqual([null, false]);
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-out that the server refuses stays unfinished', async () => {
  await start({ deaf: true });
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await press(page, 'Sign out');
  await shows(page, WARNING);
  for (const times of [1, 2]) {
    await signedOut(page);
    expect(count(SIGN_OUT)).toBe(times);
    expect(await marked(page)).toBe(true);
    expect(await owner()).toBe('kit');
    await page.reload();
    await page.getByText('An earlier sign-out is not finished.').waitFor();
  }
  play.deaf = false;
  await page.reload();
  await unmarked(page);
  await signedOut(page);
  expect(play.revoked).toEqual(['kit']);
  expect(await owner()).toBe(undefined);
}, 60_000);

test('a browser without Web Locks refuses the sign-in', async () => {
  await start({}, () => Object.defineProperty(navigator, 'locks', { value: undefined }));
  await elsewhere('kit');
  const page = await tab(), reasons = page.getByText('This page has no Web Locks (`navigator.locks`)');
  await reasons.waitFor();
  await signIn(page, 'robin');
  await reasons.nth(1).waitFor();
  await signedOut(page);
  await press(page, 'Leave');
  await shows(page, WARNING);
  expect(play.heard).toEqual([]);
}, 60_000);

test('only a sign-in that succeeds replaces the one before', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(second, 'for kit');
  await press(first, 'Enter wrongly');
  await shows(first, 'Check the name and the password.');
  expect(await owner()).toBe('kit');
  await shows(second, 'for kit');
  await first.reload();
  await shows(first, 'for kit');

  await elsewhere('sam');
  await press(first, 'Enter wrongly');
  await shows(first, 'Check the name and the password.');
  expect(await owner()).toBe('sam');
  await press(first, 'Enter again');
  for (const tab of [first, second]) await shows(tab, 'for robin');
  expect(await owner()).toBe('robin');
  expect(play.revoked).toEqual([]);
  expect(errors).toEqual([]);
}, 60_000);

test('a browser that refuses localStorage signs nobody in', async () => {
  await start({}, () => { Storage.prototype.setItem = () => { throw new DOMException('full', 'QuotaExceededError'); }; });
  const page = await tab(), reason = page.getByText('This browser cannot write localStorage');
  await signIn(page, 'robin');
  await reason.waitFor();
  await signedOut(page);
  expect(play.revoked).toEqual(['robin']);
  expect(await owner()).toBe(undefined);

  // The page did not start this session, so only a sign-out ends it.
  await elsewhere('kit');
  await page.reload();
  await reason.waitFor();
  await signedOut(page);
  expect(await owner()).toBe('kit');
  play.deaf = true;
  await press(page, 'Leave');
  await shows(page, WARNING);
  play.deaf = false;
  await press(page, 'Leave');
  await heard(SIGN_OUT, 3);
  await idle(page);
  expect(await page.getByText(WARNING).count()).toBe(0);
  expect(play.revoked).toEqual(['robin', 'kit']);
}, 60_000);

test('a token without a session identifier signs nobody in', async () => {
  await start({ named: false });
  const page = await tab(), reason = page.getByText('`sessionId` claim');
  await signedOut(page);
  await signIn(page, 'kit');
  await reason.waitFor();
  await signedOut(page);
  expect(play.revoked).toEqual(['kit']);
  expect(await entry(page)).toBe(null);

  // The page did not start this session, so only a sign-out ends it.
  await elsewhere('robin');
  const before = count(TOKEN);
  await page.reload();
  await reason.waitFor();
  await signedOut(page);
  expect(count(TOKEN)).toBe(before + 1);
  expect(await owner()).toBe('robin');
  await press(page, 'Leave');
  await heard(SIGN_OUT, 2);
  await idle(page);
  expect(play.revoked).toEqual(['kit', 'robin']);
  expect(await entry(page)).toBe(null);
}, 60_000);

test('a session that the server has ended asks for the sign-in', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  play.sessions.clear();
  const before = count(TOKEN);
  await page.reload();
  await shows(page, ENDED);
  await idle(page);
  expect(await entry(page)).toBe(null);
  expect(count(TOKEN)).toBe(before + 1);
  expect(errors).toEqual([]);
}, 60_000);

test('a request for a token that rejects without an error is tried again', async () => {
  const errors = await start({}, () => { globalThis.refusals = 0; });
  await elsewhere('kit');
  const page = await tab();
  await page.waitForFunction(() => refusals === 2);
  await page.evaluate(() => { delete globalThis.refusals; });
  await shows(page, 'for kit');
  expect(errors).toEqual([]);
}, 60_000);

/** What the page does when a step begins. The answer to the request that a state names waits. */
const BEFORE = {
  async idle() {},
  async asking(page) {
    await BEFORE['signed in'](page);
    await during(TOKEN, () => page.reload());
  },
  entering: page => during(SIGN_IN, () => signIn(page, 'sam')),
  entered: page => during(TOKEN, () => signIn(page, 'sam')),
  async 'signed in'(page) {
    await signIn(page, 'kit');
    await shows(page, 'for kit');
  },
  async leaving(page) {
    await BEFORE['signed in'](page);
    await during(SIGN_OUT, () => press(page, 'Leave'));
  },
};
/** Later requests for `path` do not wait. */
async function during(path, begin) {
  const wait = hold(path);
  await begin();
  await wait.heard;
  play.late = wait;
  play.held = {};
}
const STEPS = {
  reset: page => press(page, 'Start over'),
  reload: page => page.reload({ waitUntil: 'commit' }),
  // The client asks ten seconds before the token expires.
  async 'next token'() {},
  'sign-in': page => press(page, 'Enter again'),
  'sign-out': page => press(page, 'Leave'),
  'sign-in of a tab': (_, other) => press(other, 'Enter again'),
  'sign-out of a tab': (_, other) => press(other, 'Leave'),
};
/** How the server answers the requests of the step. */
const SERVERS = {
  'at once': {},
  late: { delay: 300 },
  'an error': { ill: () => {} },
  never: { ill: () => new Promise(() => {}) },
};
/** Who is on the screen, or `form`, or `waits`. A star is for the mark, and a `!` for the warning. */
const screen = tab => tab.evaluate(([mark, warning]) => {
  const text = document.body.innerText, form = [...document.querySelectorAll('button')].some(({ innerText }) => innerText === 'Sign in');
  return (/^for (.*)$/m.exec(text)?.[1] ?? (form ? 'form' : 'waits')) + (localStorage.getItem(mark) === null ? '' : '*') + (text.includes(warning) ? '!' : '');
}, [MARK, WARNING]);
/** Waits for `expected`, and returns what there is in the end. */
async function settles(tab, expected) {
  let seen;
  for (const end = Date.now() + 8000; Date.now() < end; await Bun.sleep(25)) {
    // A step can load the page again.
    seen = await screen(tab).catch(() => 'loads');
    if (seen === expected) break;
  }
  return seen;
}
/**
 * For each state and step: the screen after an answer, the screen after an error or no answer, the
 * owner of the cookie after a reload with a server that is well again, and whose session has ended.
 * The owner has one column for answers and one for errors.
 */
const TABLE = {
  idle: {
    reset: 'form | waits | nobody | nobody | -',
    reload: 'form | waits | nobody | nobody | -',
    'sign-in': 'robin | form | robin | nobody | -',
    'sign-out': 'form | form*! | nobody | nobody | -',
    'sign-in of a tab': 'robin | form | robin | nobody | -',
    'sign-out of a tab': 'form | form* | nobody | nobody | -',
  },
  asking: {
    reset: 'kit | waits | kit | kit | -',
    reload: 'kit | waits | kit | kit | -',
    'sign-in': 'robin | form | robin | kit | -',
    'sign-out': 'form | form*! | nobody | nobody | kit',
    'sign-in of a tab': 'robin | kit | robin | kit | -',
    'sign-out of a tab': 'form | form* | nobody | nobody | kit',
  },
  entering: {
    reset: 'form | waits | nobody | nobody | -',
    reload: 'form | waits | nobody | nobody | -',
    'sign-in': 'robin | form | robin | nobody | -',
    'sign-out': 'form | form*! | nobody | nobody | -',
    // Without its token, the sign-in of this page fails too. The cookie has it at the next start.
    'sign-in of a tab': 'robin | form | robin | sam | -',
    'sign-out of a tab': 'form | form* | nobody | nobody | sam',
  },
  entered: {
    reset: 'sam | waits | sam | sam | -',
    reload: 'sam | waits | sam | sam | -',
    'sign-in': 'robin | form | robin | sam | -',
    'sign-out': 'form | form*! | nobody | nobody | sam',
    'sign-in of a tab': 'robin | sam | robin | sam | -',
    'sign-out of a tab': 'form | form* | nobody | nobody | sam',
  },
  'signed in': {
    reset: 'kit | waits | kit | kit | -',
    reload: 'kit | waits | kit | kit | -',
    'next token': 'kit | kit | kit | kit | -',
    'sign-in': 'robin | form | robin | kit | -',
    'sign-out': 'form | form*! | nobody | nobody | kit',
    'sign-in of a tab': 'robin | kit | robin | kit | -',
    'sign-out of a tab': 'form | form* | nobody | nobody | kit',
  },
  leaving: {
    // A reset fails the calls that still wait, so the warning shows. The new client signs out.
    reset: 'form! | form*! | nobody | nobody | kit',
    reload: 'form | form* | nobody | nobody | kit',
    'sign-in': 'robin | form*! | robin | nobody | kit',
    'sign-out': 'form | form*! | nobody | nobody | kit',
    // The server ends the session before the step, and the guide's app then starts over.
    'sign-in of a tab': 'robin | waits | robin | nobody | kit',
    'sign-out of a tab': 'form | waits | nobody | nobody | kit',
  },
};
for (const [state, steps] of Object.entries(TABLE)) {
  test(`a page that is ${state} takes each step with each server`, async () => {
    const seen = [], expected = [];
    for (const [step, row] of Object.entries(steps)) for (const [how, server] of Object.entries(SERVERS)) {
      const well = !server.ill, [answered, failed, then, otherwise, ended] = row.split(' | ');
      const now = well ? answered : failed, last = well ? then : otherwise;
      const errors = await start({ life: step === 'next token' ? 12 : 3600 });
      if (how === 'never') await context.clock.install();
      const page = await tab(), other = step.endsWith('of a tab') && await tab();
      for (const each of [page, other].filter(Boolean)) {
        await signedOut(each);
        await idle(each);
      }
      await BEFORE[state](page);
      const before = count();
      Object.assign(play, server);
      await STEPS[step](page, other);
      // The other tab waits for the lock of this request.
      if (other) play.late?.release();
      await heard('', before + 1);
      if (how === 'never') await context.clock.fastForward(15_000);
      const result = [await settles(page, now)];
      // An answer that comes long after its request changes nothing.
      play.late?.release();
      Object.assign(play, { ill: undefined, delay: 0 });
      // A request that began since gets no answer either, and would keep the lock.
      if (how === 'never') await context.clock.fastForward(15_000);
      if (well) await idle(page);
      const sockets = [];
      page.on('websocket', socket => sockets.push(socket.url()));
      await page.reload();
      result.push(await settles(page, last === 'nobody' ? 'form' : last));
      await idle(page);
      result.push(await owner() ?? 'nobody', play.revoked.join() || '-', String(sockets.length > 0));
      seen.push([step, how, ...result].join(' | '));
      expected.push([step, how, now, last === 'nobody' ? 'form' : last, last, ended, String(last !== 'nobody')].join(' | '));
      expect(errors).toEqual([]);
      await context.close();
    }
    if (process.env.SHOW) console.log(state + '\n' + seen.join('\n'));
    expect(seen).toEqual(expected);
  }, 120_000);
}
