import { afterEach, beforeEach, expect, test } from 'bun:test';
import CATALOG from './catalog.json';
import { startStore } from './server.ts';

let api: ReturnType<typeof startStore>;
beforeEach(() => {
  api = startStore();
});
afterEach(async () => {
  await api.close();
});

async function request(path: string, body?: unknown, method = 'POST', operation = Bun.randomUUIDv7()) {
  const response = await fetch(
    api.origin + path,
    body === undefined
      ? {}
      : {
          method,
          headers: { 'content-type': 'application/json', 'idempotency-key': operation },
          body: JSON.stringify(body),
        },
  );
  return { status: response.status, body: (await response.json()) as any };
}
const checkout = (lines: string[], promo = '') => ({
  email: 'review@example.com',
  name: 'Review',
  address: '1 Test St',
  city: 'Test',
  zip: '00000',
  shipping: 'standard',
  promo,
  lines,
});
const stock = async (slug: string, size: string) =>
  (await request(`/stock/${slug}`)).body.sizes.find((s: any) => s.size === size).count;

test('orders aggregate inventory across colours and refuse without consuming other lines', async () => {
  const p = CATALOG.find((p) => p.slug === 'challenger-eco-fleece-hoodie')!;
  expect(await stock(p.slug, '2XL')).toBe(3);
  const lines = p.colors.slice(0, 2).map((c) => `${p.slug}|${c.name}|2XL|3`);
  expect((await request('/orders', checkout([`${p.slug}|${p.colors[0]!.name}|S|1`, ...lines]))).status).toBe(
    422,
  );
  expect(await stock(p.slug, '2XL')).toBe(3);
  expect(await stock(p.slug, 'S')).toBe(30);
  expect((await request('/orders', checkout([lines[0], lines[0]]))).status).toBe(422);
  expect(await stock(p.slug, '2XL')).toBe(3);
  const exact = [`${p.slug}|${p.colors[0]!.name}|2XL|1`, `${p.slug}|${p.colors[1]!.name}|2XL|2`];
  expect((await request('/orders', checkout(exact))).status).toBe(201);
  expect(await stock(p.slug, '2XL')).toBe(0);
  expect((await request('/orders', checkout(exact))).status).toBe(422);
});

test('competing orders cannot both consume the last units', async () => {
  const slug = 'go-to-tee';
  const p = CATALOG.find((p) => p.slug === slug)!;
  expect(await stock(slug, 'S')).toBe(3);
  const body = checkout([`${slug}|${p.colors[0]!.name}|S|3`]);
  const results = await Promise.all([request('/orders', body), request('/orders', body)]);
  expect(results.map((r) => r.status).sort()).toEqual([201, 422]);
  expect(await stock(slug, 'S')).toBe(0);
});

test('issued member codes discount the server-priced order', async () => {
  const account = await request('/signin', { email: 'review@example.com' });
  const p = CATALOG[0]!;
  const placed = await request(
    '/orders',
    checkout([`${p.slug}|${p.colors[0]!.name}|M|1`], account.body.code),
  );
  expect(placed.status).toBe(201);
  const order = await request(`/orders/${placed.body.id}`);
  expect(order.body.discountCents).toBe(Math.round(p.priceCents / 10));
});

test('write endpoints reject null, arrays, scalars and malformed JSON with JSON errors', async () => {
  for (const [method, path] of [
    ['POST', '/subscribe'],
    ['POST', '/signin'],
    ['PATCH', '/account'],
    ['POST', '/orders'],
    ['POST', '/notify'],
    ['POST', '/stock/check'],
  ]) {
    for (const body of ['null', '[]', '"text"', 'true', '42', '{']) {
      const response = await fetch(api.origin + path, {
        method,
        headers: { 'content-type': 'application/json' },
        body,
      });
      expect(response.status, `${method} ${path}: ${body}`).toBe(400);
      expect(((await response.json()) as any).error).toBe('Send a JSON object.');
    }
  }
});

test('catalog keys are unique and every listed photo has a thumbnail and a full-size file', async () => {
  const keys = new Set<string>();
  const images = new Set<string>();
  for (const product of CATALOG) {
    for (const color of product.colors) {
      for (const size of product.sizes) {
        const key = [product.slug, color.name, size].join('|');
        if (key.split('|').length !== 3 || key.length + 3 > 128 || keys.has(key)) throw Error('Invalid bag key ' + key);
        keys.add(key);
      }
    }
    for (const item of [product, ...product.colors]) {
      if (item !== product && !item.photo && !item.thumbnail) continue;
      if (!item.photo.startsWith('assets/p/') || item.photo.replace('/p/', '/t/') !== item.thumbnail) {
        throw Error('Incomplete photo pair for ' + product.slug);
      }
      images.add(item.photo);
      images.add(item.thumbnail);
    }
  }
  const published = new Bun.Glob('assets/{p,t}/*.jpg').scanSync(import.meta.dir);
  expect([...published].sort()).toEqual([...images].sort());
});

test('a checkout rejects unknown codes and unsupported variants before taking stock', async () => {
  const p = CATALOG[0]!;
  const line = [p.slug, p.colors[0]!.name, 'S', 1].join('|');
  const remaining = await stock(p.slug, 'S');
  expect((await request('/orders', checkout([line], 'NOTACODE'))).status).toBe(422);
  for (const invalid of [line + '|100', line.replace('|S|', '|XXXS|'), line.replace('|S|1', '|S|11')]) {
    expect((await request('/orders', checkout([invalid]))).status).toBe(422);
  }
  expect(await stock(p.slug, 'S')).toBe(remaining);
  expect((await request('/orders?email=review@example.com')).body).toEqual([]);
});

test('joining again keeps the welcome code and the account shows the subscription', async () => {
  const addr = { email: 'someone@example.com' };
  const first = await request('/subscribe', addr);
  const again = await request('/subscribe', addr);
  expect(first.body.returning).toBe(false);
  expect(again.body.returning).toBe(true);
  expect(again.body.code).toBe(first.body.code);
  expect((await request('/promo/' + first.body.code)).body.pct).toBe(15);
  expect((await request('/signin', addr)).body.subscribed).toBe(true);
});

const tee = CATALOG.find((p) => p.slug === 'go-to-tee')!;
const tees = (qty: number) => checkout([`${tee.slug}|${tee.colors[0]!.name}|S|${qty}`]);
const order = (operation: string, qty = 1) => request('/orders', tees(qty), 'POST', operation);
const close = (operation: string) => request(`/orders/${operation}/close`, {});

test('repeats of an order get its first answer and take stock once', async () => {
  const id = Bun.randomUUIDv7();
  const [first, second] = await Promise.all([order(id), order(id)]);
  expect(first).toEqual(second);
  expect(first.status).toBe(201);
  expect(await order(id)).toEqual(first);
  expect(await close(id)).toEqual({ status: 200, body: first.body });
  expect(await stock(tee.slug, 'S')).toBe(2);
});

test('a refused order stays refused when there is stock for a repeat', async () => {
  const id = Bun.randomUUIDv7();
  const refused = await order(id, 4);
  expect(refused.status).toBe(422);
  expect(await order(id, 1)).toEqual(refused);
  expect(await close(id)).toEqual({ status: 200, body: null });
  expect(await stock(tee.slug, 'S')).toBe(3);
});

test('an order that arrives after it was closed is not placed', async () => {
  const id = Bun.randomUUIDv7();
  expect(await close(id)).toEqual({ status: 200, body: null });
  expect((await order(id)).status).toBe(410);
  expect(await close(id)).toEqual({ status: 200, body: null });
  expect(await stock(tee.slug, 'S')).toBe(3);
});

test('an id without a time, or older than the store remembers, places and settles nothing', async () => {
  const day = 24 * 60 * 60 * 1000;
  for (const [id, status] of [
    ['', 400],
    [crypto.randomUUID(), 400],
    [Bun.randomUUIDv7('hex', Date.now() - 31 * day), 409],
  ] as const) {
    expect((await order(id)).status).toBe(status);
    if (id) expect((await close(id)).status).toBe(status);
  }
  expect((await order(Bun.randomUUIDv7('hex', Date.now() - 29 * day))).status).toBe(201);
  expect(await stock(tee.slug, 'S')).toBe(2);
});
