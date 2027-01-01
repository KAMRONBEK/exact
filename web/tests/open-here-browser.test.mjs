// `openURL(url, target="_self")` moves the page itself, also for an answer that arrives after the
// press has expired. An answer that nobody waits for any more moves nothing.
import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {documentFor} from './routes-publication.mjs';
import {press, publishedPages} from './support/published-pages.mjs';

const source = `routes nav:
  home "/" render=build
  cart "/cart" render=build
  notfound render=build
type Order = { url: string }
api store:
  url "https://api.example.com"
  source checkout() -> Order:
    post "/checkout"
component App:
  state heard = "nothing"
  state count = 0
  action visit(url: string):
    nav = push(nav, url)
  action forget:
    heard = "nothing"
  action open(url: string):
    openURL(url, "pay", target="_self")
  action hear(value: string):
    heard = value
  action next:
    count = count + 1
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=visit:
      button "Next" press=next
      text \`\${count}\` testId="count"
      if top(nav).name == "home":
        link "Cart" href="/cart" press=visit("/cart")
        column id="pay" change=hear:
          for url, i in ADDRESSES key=i:
            button \`Open \${i}\` press=open(url)
          button "Forget" press=forget
          text heard testId="heard"
      if top(nav).name == "cart":
        link "Home" href="/" press=visit("/")
        Cart()
component Cart:
  mutation order as shape Order then follow
  action start:
    send order = store.checkout()
  action cancel:
    order = none
  action follow:
    match order:
      case some(v)
        openURL(v.url, target="_self")
      case none
        cancel()
  view:
    column:
      button "Continue" press=start
      button "Cancel" press=cancel
`;
const bad = ['javascript:alert(1)', 'java\nscript:alert(1)', 'data:text/html,hi', 'checkout', '//pay.example.com/1',
  'https://user:word@pay.example.com/1', 'ht\ttps://pay.example.com/1'];
// The browser stays on the page when an address answers 204. The app has a page for the last
// address, and the one before it belongs to the server.
const addresses = [...bad, 'https://pay.example.com/empty', '/pay/start', '/cart'];

const {publish, published: pages} = publishedPages('chromium');
let sites;
// The engines share the two builds.
const published = () => sites ??= [[], ['--dev']].map(flags =>
  publish('open-here', source.replace('ADDRESSES', JSON.stringify(addresses)), ...flags).site);

for (const engine of ['chromium', 'firefox', 'webkit']) {
  test(`an address opens in the current tab of ${engine}`, async () => {
    const browser = await suiteBrowser(engine);
    try {
      await Promise.all(published().map(site => visit(browser, site)));
    } finally {
      await browser.close();
    }
  }, 120000);
}

// In a release this page has no route session.
pages('an address opens from a page whose route never changes', 'open-here-still', `routes nav:
  home "/" render=build
  cart "/cart" render=build
  notfound render=build
component App:
  state count = 0
  action next:
    count = count + 1
  action open:
    openURL("/cart", target="_self")
  view:
    column:
      button "Next" press=next
      button "Open" press=open
      text \`\${count}\` testId="count"
`, '/', async page => {
  await press(page, 'Next');
  await press(page, 'Open');
  await page.waitForURL('**/cart');
  expect(await page.getByTestId('count').textContent()).toBe('0');
});

async function visit(browser, site) {
  const table = await Bun.file(join(site, 'routes.json')).json();
  // Each journey has a browser context of its own, and may not open another page in it.
  const journey = async (path, steps) => {
    const context = await browser.newContext(), errors = [], asked = [], paid = [];
    await context.route('https://app.test/**', route => {
      const {pathname} = new URL(route.request().url());
      if (pathname === '/pay/start') return route.fulfill({contentType: 'text/html', body: '<h1>Start</h1>'});
      return route.fulfill({path: join(site, /\.\w+$/.test(pathname) ? pathname : documentFor(table, pathname).document)});
    });
    await context.route('https://api.example.com/**', route => { asked.push(route); });
    await context.route('https://pay.example.com/**', route => {
      const {pathname} = new URL(route.request().url());
      paid.push(pathname);
      return route.fulfill(pathname === '/empty' ? {status: 204} : {contentType: 'text/html', body: '<h1>Pay</h1>'});
    });
    const page = await context.newPage();
    page.setDefaultTimeout(10000);
    page.on('pageerror', error => errors.push(error.message));
    await page.goto('https://app.test' + path);
    await steps({
      page, paid,
      async order() {
        const before = asked.length;
        await press(page, 'Continue');
        while (asked.length === before) await Bun.sleep(20);
      },
      reply: (at, url) => asked[at].fulfill({
        headers: {'access-control-allow-origin': '*'}, contentType: 'application/json', body: JSON.stringify({url}),
      }).catch(() => {}), // The page can have given this request up.
      async stays(address) {
        await press(page, 'Next');
        await page.waitForFunction(() => document.querySelector('[data-testid=count]').textContent === '1');
        expect([page.url(), paid]).toEqual(['https://app.test' + address, []]);
      },
    });
    expect(context.pages()).toHaveLength(1);
    expect(errors).toEqual([]);
    await context.close();
  };

  await Promise.all([
    journey('/cart', async ({page, order, reply}) => {
      await order();
      await page.waitForFunction(() => !navigator.userActivation.isActive);
      await reply(0, 'https://pay.example.com/late');
      await page.waitForURL('https://pay.example.com/late');
    }),
    journey('/cart', async ({page, order, reply, stays}) => {
      await order();
      await press(page, 'Cancel');
      await reply(0, 'https://pay.example.com/cancelled');
      await stays('/cart');
    }),
    journey('/cart', async ({page, paid, order, reply}) => {
      await order();
      await order();
      await reply(0, 'https://pay.example.com/replaced');
      await reply(1, 'https://pay.example.com/newest');
      await page.waitForURL('https://pay.example.com/newest');
      expect(paid).toEqual(['/newest']);
    }),
    journey('/', async ({page, order, reply, stays}) => {
      await page.getByRole('link', {name: 'Cart'}).click();
      await order();
      await page.goBack();
      await page.getByRole('link', {name: 'Cart'}).waitFor();
      await reply(0, 'https://pay.example.com/left');
      await stays('/');
    }),
    journey('/', async ({page, paid}) => {
      const heard = value => page.waitForFunction(value =>
        document.querySelector('[data-testid=heard]').textContent === value, value);
      for (const i of bad.keys()) {
        await press(page, `Open ${i}`);
        await heard('failed');
        // The next press has to answer for itself.
        await press(page, 'Forget');
        await heard('nothing');
      }
      expect([page.url(), paid]).toEqual(['https://app.test/', []]);
      await press(page, `Open ${bad.length}`);
      await heard('opened');
      await press(page, `Open ${bad.length + 1}`);
      await page.getByRole('heading', {name: 'Start'}).waitFor();
    }),
    journey('/', async ({page}) => {
      await press(page, 'Next');
      await press(page, `Open ${bad.length + 2}`);
      await page.getByRole('button', {name: 'Continue'}).waitFor();
      // A new document starts over, and a link of the app keeps its state.
      expect(await page.getByTestId('count').textContent()).toBe('0');
      await press(page, 'Next');
      await page.getByRole('link', {name: 'Home'}).click();
      await page.getByRole('link', {name: 'Cart'}).waitFor();
      expect(await page.getByTestId('count').textContent()).toBe('1');
    }),
  ]);
}
