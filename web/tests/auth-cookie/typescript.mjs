import assert from 'node:assert/strict';
import {policyOf} from '../route-loading/publication-host.mjs';

const source = `type Account = { state: string, subject: string, error: string }
type Outcome = { ok: bool, code: string, message: string, retryable: bool }
type Greeting = { words: string }
component App:
  resource account = exactAccount() as shape Account
  resource hello = greet(account.subject) as shape Greeting
  resource delayed = slow(hello.words) as shape Greeting
  mutation change as shape Outcome
  action leave:
    send change = exactSignOut()
  action enter:
    send change = exactSignIn()
  view:
    column:
      text account.state testId="state"
      text account.subject testId="subject"
      text hello.words testId="hello"
      text delayed.words testId="delayed"
      text failed(hello).toString() testId="failed"
      button "Sign out" press=leave testId="sign-out"
      button "Sign in" press=enter testId="sign-in"
`;
const app = `export async function greet(subject: string) { return {words: "Hello " + subject} }
export async function slow(words: string) { return {words: "Delayed " + words} }`;

// Hold the exported functions at the module boundary so replies can arrive in either login.
const module = `
export function greet(subject) {
  calls.push(subject);
  if (subject === 'A') return {words: 'Hello A'};
  if (!subject || refuse) throw Error('greeting failed');
  return new Promise(resolve => replies.set(subject, resolve));
}
export function slow(words) {
  return new Promise(resolve => replies.set(words, resolve));
}`;

export function typescriptCases({publishPage, backend, install, openTab, pressed, text, until}) {
  const cases = {};
  for (const mode of ['release', 'development']) {
    let publication;
    const open = async (context, violations, refuse) => {
      backend.next = 'B';
      await install(context, 'A');
      const html = await (publication ??= publishPage(mode, source, app));
      const tab = await openTab(context, violations, '/greetings', async page => {
        await page.route('**/greetings', route => route.fulfill({
          headers: {'Content-Type': 'text/html', 'Content-Security-Policy': policyOf(html)}, body: html,
        }));
        await page.route('**/assets/app.*.mjs', route => route.fulfill({contentType: 'text/javascript', body: module}));
        await page.addInitScript(fail => {
          window.refuse = fail;
          window.calls = [];
          window.replies = new Map();
        }, refuse);
      });
      await tab.waitForFunction(() => replies.has('Hello A'));
      assert.equal(await text(tab, 'hello'), 'Hello A');
      return tab;
    };

    cases[`${mode} holds TypeScript reads when confirmation fails`] = async (context, violations) => {
      const tab = await open(context, violations, false);
      await tab.route('**/auth/session', route => route.fulfill({json: {state: 'signed-out', subject: '', error: ''}}));
      await pressed(tab, 'sign-out');
      await until(tab, 'error');
      assert.equal(await text(tab, 'hello'), '');
      assert.deepEqual(await tab.evaluate(() => calls), ['A']);
    };

    cases[`${mode} rejects a TypeScript reply even if rollback restores its request`] = async (context, violations) => {
      const tab = await open(context, violations, false);
      const outcome = await tab.evaluate(async () => {
        const get = id => document.querySelector('[data-testid=' + id + ']');
        const seen = [];
        let refused = false;
        Object.defineProperty(get('subject'), 'textContent', {
          configurable: true,
          set() {
            delete this.textContent;
            refused = true;
            throw Error('refuse the sign-out view');
          },
        });
        Object.defineProperty(get('delayed'), 'textContent', {set(value) { seen.push(value); }});
        // The reply runs after rollback and before the queued session check.
        replies.get('Hello A')({words: 'Delayed Hello A'});
        get('sign-out').click();
        await new Promise(requestAnimationFrame);
        return {refused, seen};
      });
      assert.equal(outcome.refused, true);
      assert.deepEqual(outcome.seen.filter(Boolean), []);
    };

    cases[`${mode} clears TypeScript answers when later greetings throw`] = async (context, violations) => {
      const tab = await open(context, violations, true);
      await pressed(tab, 'sign-out');
      await until(tab, 'true', 'failed');
      const signedOut = await text(tab, 'hello');
      await pressed(tab, 'sign-in');
      await until(tab, 'B', 'subject');
      await until(tab, 'true', 'failed');
      assert.deepEqual([signedOut, await text(tab, 'hello')], ['', '']);
      assert.deepEqual(await tab.evaluate(() => calls), ['A', '', 'B']);
    };

    cases[`${mode} drops a late TypeScript reply and accepts the new login's reply`] = async (context, violations) => {
      const tab = await open(context, violations, false);
      await pressed(tab, 'sign-out');
      await until(tab, 'true', 'failed');
      await pressed(tab, 'sign-in');
      await until(tab, 'B', 'subject');
      await tab.waitForFunction(() => replies.has('B'));
      const answer = (key, words) => tab.evaluate(async ([key, words]) => {
        replies.get(key)({words});
        await new Promise(requestAnimationFrame);
      }, [key, words]);
      await answer('Hello A', 'Delayed Hello A');
      assert.equal(await text(tab, 'delayed'), '');
      await answer('B', 'Hello B');
      await answer('Hello B', 'Delayed Hello B');
      await until(tab, 'Delayed Hello B', 'delayed');
      assert.deepEqual(await tab.evaluate(() => calls), ['A', '', 'B']);
    };
  }
  return cases;
}
