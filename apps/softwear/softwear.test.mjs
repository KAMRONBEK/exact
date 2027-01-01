import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { webPublisher } from '../../web/tests/support/browser.mjs';
import { startStore } from './server.ts';
import { decode, encode } from '../../web/src/kept.js';

const origin = 'http://localhost:4399';
const slug = 'challenger-eco-fleece-hoodie';
let browser, site, scratch;

beforeAll(async () => {
  if (process.env.EXACT_WEB_DIST) {
    site = resolve(process.env.EXACT_WEB_DIST);
  } else {
    scratch = mkdtempSync(join(tmpdir(), 'softwear-'));
    site = join(scratch, 'site');
    const build = Bun.spawnSync(
      [webPublisher(), '--static-web', 'build', '.', '--dev', '--out', site, '--json'],
      {
        cwd: import.meta.dir,
      },
    );
    if (build.exitCode !== 0) throw Error(build.stdout.toString() + build.stderr.toString());
    writeFileSync(site + '.json', build.stdout);
  }
  browser = await suiteBrowser();
}, 600_000);

afterAll(async () => {
  try {
    await browser?.close();
  } finally {
    if (scratch) rmSync(scratch, { recursive: true, force: true });
  }
});

async function visit(path, width, check) {
  const store = startStore(0, ':memory:', site);
  const context = await browser.newContext({ viewport: { width, height: 844 } });
  try {
    const page = await context.newPage();
    // Keep the compiled origin in the browser. Each test owns a different port and database.
    const local = new URL(store.origin).origin;
    const forward = async (route) => {
      const url = new URL(route.request().url());
      return route.fulfill({ response: await route.fetch({ url: local + url.pathname + url.search }) });
    };
    await context.route(origin + '/**', forward);
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(origin + path);
    const id = (name) => page.getByTestId(name).filter({ visible: true });
    await check(page, id, (name) => id(name).click(), forward, context, store);
    expect(errors).toEqual([]);
  } finally {
    // Let pending module and image responses finish before disposing of their request context.
    await context.unrouteAll({ behavior: 'wait' });
    await context.close();
    await store.close();
  }
}

test('the mobile collection opens a zoomable photo of the selected colour', async () => {
  await visit('/shop?c=hoodies', 390, async (page, id, tap) => {
    await id('shop-count').filter({ hasText: '7 styles' }).waitFor();
    expect(await id('shop-title').textContent()).toBe('Hoodies');
    expect(await id('shop-grid').getByTestId('card-eco-fleece-dodgeball-joggers').count()).toBe(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
    await id('shop-grid').getByRole('link', { name: 'Challenger Eco-Fleece Hoodie, $74.00' }).click();
    await tap('add-to-bag');
    await id('size-hint').waitFor();
    await tap('color-2');
    await tap('zoom-open');
    const photo = id('zoom').locator('img');
    await photo.evaluate((image) => image.decode());
    expect(await photo.getAttribute('src')).toContain(slug + '--eco-true-navy');
    await photo.dblclick();
    await id('zoom').locator('.stage.zoomed').waitFor();
    await tap('zoom-close');
    expect(await id('shown-color').textContent()).toBe('Shown in Eco True Navy');
    await tap('save');
    await tap('nav-account');
    await id('saved-title').waitFor();
    await id('card-' + slug).waitFor();
    await page.reload();
    await id('card-' + slug).waitFor();
  });
}, 30_000);

test('Back crosses more pages than the storefront keeps mounted', async () => {
  await visit('/', 390, async (page, id, tap) => {
    await tap('hero-hoodies');
    await id('sort').selectOption('price-asc');
    await page.waitForURL((url) => url.searchParams.get('s') === 'price-asc');
    const collection = page.url();
    await tap('card-' + slug);
    await tap('zoom-open');
    await id('zoom').waitFor();
    expect(await page.locator('#panel-shop > *').count()).toBe(3);
    await page.goBack();
    await id('product-name').waitFor();
    expect(page.url()).toBe(origin + '/p/' + slug);
    await page.goBack();
    await id('shop-title').waitFor();
    expect(page.url()).toBe(collection);
    expect(await id('sort').inputValue()).toBe('price-asc');
    await page.goBack();
    await id('hero-hoodies').waitFor();
    expect(page.url()).toBe(origin + '/');
  });
}, 30_000);

test('a refused checkout retains the discounted bag and retry places one order', async () => {
  await visit('/', 1280, async (page, id, tap) => {
    await tap('hero-hoodies');
    await id('shop-grid').getByTestId('card-' + slug).click();
    await tap('size-S');
    await tap('add-to-bag');
    await tap('nav-bag');
    await id('promo').fill('fleece10');
    await tap('apply-promo');
    await id('promo-note').filter({ hasText: '10% off' }).waitFor();
    expect(await id('total').textContent()).toBe('$72.60');
    await tap('checkout');
    await tap('demo-details');
    await page.route(
      origin + '/api/orders',
      (route) =>
        route.fulfill({
          status: 422,
          json: { ok: false, error: 'Check the quantity and try again.', id: '' },
        }),
      { times: 1 },
    );
    await tap('place-order');
    await id('co-error').filter({ hasText: 'Check the quantity and try again.' }).waitFor();
    expect(await id('bag-count').textContent()).toBe('1');
    expect(await id('co-total').textContent()).toBe('$72.60');
    await tap('place-order');
    expect(await id('order-total').textContent()).toBe('$72.60');
    expect(new URL(page.url()).pathname).toBe('/order/SW-10001');
    expect(await id('bag-count').count()).toBe(0);
    await tap('order-account');
    await id('order-SW-10001').waitFor();
    expect(await id('member').textContent()).toBe('shopper@example.com');
  });
}, 30_000);

test('the published collection has all its photos and the style number is searchable', async () => {
  await visit('/shop', 1280, async (page, id, tap) => {
    await id('shop-count').filter({ hasText: '46 styles' }).waitFor();
    expect(await id('shop-title').textContent()).toBe('Everything');
    await id('shop-grid').getByTestId('card-eco-fleece-dodgeball-joggers').waitFor();
    const images = id('shop-grid').locator('img');
    expect(await images.count()).toBe(46);
    await images.evaluateAll((nodes) =>
      Promise.all(
        nodes.map((img) => {
          img.loading = 'eager';
          return img.decode();
        }),
      ),
    );
    await tap('nav-search');
    await id('search').fill('9595F2');
    await id('card-' + slug).waitFor();
    expect(new URL(page.url()).searchParams.get('q')).toBe('9595F2');
    await page.reload();
    await id('card-' + slug).waitFor();
    expect(await id('card-rocky-eco-fleece-zip-hoodie').count()).toBe(0);
  });
}, 30_000);

test('a reload keeps the discounted bag and clears the checkout details', async () => {
  await visit('/', 390, async (page, id, tap) => {
    const email = 'sample-member@example.com';
    await id('home-join-email').fill(email);
    await tap('home-join');
    await tap('home-join-apply');
    await tap('nav-account');
    await id('signin-email').fill(email);
    await tap('signin');
    await id('account-list').filter({ hasText: "You're on it" }).waitFor();
    await tap('home');
    await tap('hero-challenger');
    await tap('size-S');
    await tap('add-to-bag');
    await tap('nav-bag');
    await tap('checkout');
    await tap('demo-details');
    await tap('ship-express');
    expect(await id('co-email').inputValue()).toBe(email);
    expect(await id('co-total').textContent()).toBe('$76.90');
    await page.reload();
    await id('co-total').filter({ hasText: '$76.90' }).waitFor();
    expect(await id('bag-count').textContent()).toBe('1');
    for (const field of ['email', 'name', 'address', 'city', 'zip']) {
      expect(await id('co-' + field).inputValue()).toBe('');
    }
    expect(await id('place-order').isDisabled()).toBe(true);
  });
}, 30_000);

test('a late receipt removes only the submitted quantity', async () => {
  await visit('/p/' + slug, 390, async (page, id, tap, forward) => {
    const received = Promise.withResolvers();
    const release = Promise.withResolvers();
    await page.route(
      origin + '/api/orders',
      async (route) => {
        received.resolve();
        await release.promise;
        await forward(route);
      },
      { times: 1 },
    );
    try {
      await tap('size-S');
      await tap('add-to-bag');
      await tap('nav-bag');
      await tap('checkout');
      await tap('demo-details');
      await tap('place-order');
      await received.promise;
      await tap('nav-bag');
      await tap('qty-more-0');
      await id('subtotal').filter({ hasText: '$148.00' }).waitFor();
    } finally {
      release.resolve();
    }
    await id('order-title').waitFor();
    expect(await id('order-total').textContent()).toBe('$80.00');
    await tap('nav-bag');
    expect(await id('qty-0').inputValue()).toBe('1');
    expect(await id('subtotal').textContent()).toBe('$74.00');
  });
}, 30_000);

async function checkout(tap) {
  await tap('size-S');
  await tap('add-to-bag');
  await tap('nav-bag');
  await tap('checkout');
  await tap('demo-details');
}

async function orders(store, email = 'shopper@example.com') {
  return (await fetch(store.origin + '/orders?email=' + email)).json();
}

test('an answer lost after placement survives reload and leaves later additions in the bag', async () => {
  await visit('/p/' + slug, 390, async (page, id, tap, forward, context, store) => {
    const placed = Promise.withResolvers();
    await page.route(origin + '/api/orders', async route => {
      const url = new URL(route.request().url());
      const response = await route.fetch({ url: new URL(store.origin).origin + url.pathname });
      expect(response.status()).toBe(201);
      await context.setOffline(true);
      await route.abort('connectionreset');
      placed.resolve(route.request().headers()['idempotency-key']);
    }, { times: 1 });
    await checkout(tap);
    await tap('place-order');
    const operation = await placed.promise;
    expect(operation).toMatch(/^[0-9a-f-]{36}$/);
    await tap('nav-bag');
    await tap('qty-more-0');
    await page.reload();
    await id('qty-0').filter({ visible: true }).waitFor();
    await context.setOffline(false);
    await id('order-title').waitFor();
    expect(new URL(page.url()).pathname).toBe('/order/SW-10001');
    expect((await orders(store)).map(o => o.id)).toEqual(['SW-10001']);
    await tap('nav-bag');
    expect(await id('qty-0').inputValue()).toBe('1');
    await page.reload();
    expect(await id('qty-0').inputValue()).toBe('1');
    await tap('nav-account');
    await id('order-SW-10001').waitFor();
    expect(await id('member').textContent()).toBe('shopper@example.com');
    await tap('signout');
    await page.goto(origin + '/api/health');
    const text = await page.evaluate(id => new Promise((resolve, reject) => {
      const open = indexedDB.open('exact-kept:com.example.softwear');
      open.onerror = () => reject(open.error);
      open.onsuccess = () => {
        const db = open.result, get = db.transaction('records').objectStore('records').get(id);
        get.onerror = () => reject(get.error);
        get.onsuccess = () => { db.close(); resolve(get.result); };
      };
    }), operation);
    const record = decode(text);
    expect(record?.phase).toBe('Done');
    record.seen = false;
    await page.evaluate(([id, text]) => new Promise((resolve, reject) => {
      const open = indexedDB.open('exact-kept:com.example.softwear');
      open.onerror = () => reject(open.error);
      open.onsuccess = () => {
        const db = open.result, tx = db.transaction('records', 'readwrite');
        tx.objectStore('records').put(text, id);
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onerror = () => reject(tx.error);
      };
    }), [operation, encode(record)]);
    await page.goto(origin + '/bag');
    await id('order-title').waitFor();
    await tap('nav-bag');
    expect(await id('qty-0').inputValue()).toBe('1');
    expect((await orders(store)).map(o => o.id)).toEqual(['SW-10001']);
  });
}, 30_000);

test('an offline order waits across reload and is placed when the connection returns', async () => {
  await visit('/p/' + slug, 390, async (page, id, tap, forward, context, store) => {
    await checkout(tap);
    await context.setOffline(true);
    await tap('place-order');
    await id('co-operation').filter({ hasText: 'Saved. Waiting for a connection.' }).waitFor();
    expect(await id('place-order').isDisabled()).toBe(true);
    expect(await orders(store)).toEqual([]);
    await page.reload();
    await id('co-operation').filter({ hasText: 'Saved. Waiting for a connection.' }).waitFor();
    await context.setOffline(false);
    await id('order-title').waitFor();
    expect((await orders(store)).map(o => o.id)).toEqual(['SW-10001']);
    expect(await id('bag-count').count()).toBe(0);
  });
}, 30_000);

test('cancelling an offline order leaves no order after reconnecting and reloading', async () => {
  await visit('/p/' + slug, 390, async (page, id, tap, forward, context, store) => {
    await checkout(tap);
    await context.setOffline(true);
    await tap('place-order');
    await id('co-operation').filter({ hasText: 'Saved. Waiting for a connection.' }).waitFor();
    await tap('cancel-order');
    await id('co-operation').waitFor({ state: 'hidden' });
    // The screen changes at once, and the browser drops a write that a reload overtakes.
    await page.waitForFunction(() => new Promise((resolve, reject) => {
      const open = indexedDB.open('exact-kept:com.example.softwear');
      open.onerror = () => reject(open.error);
      open.onsuccess = () => {
        const db = open.result, count = db.transaction('records').objectStore('records').count();
        count.onerror = () => reject(count.error);
        count.onsuccess = () => { db.close(); resolve(count.result === 0); };
      };
    }));
    await context.setOffline(false);
    await page.reload();
    await id('co-total').filter({ hasText: '$80.00' }).waitFor();
    expect(await id('bag-count').textContent()).toBe('1');
    expect(await orders(store)).toEqual([]);
    expect(await id('co-operation').count()).toBe(0);
  });
}, 30_000);
