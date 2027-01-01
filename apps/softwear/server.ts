import { Database } from 'bun:sqlite';
import { readdirSync } from 'node:fs';
import CATALOG from './catalog.json';
import { resolve } from 'node:path';
import { staticPublication, webContentType } from '../../web/serve/serve.mjs';

// Each instance owns its stock and orders. A test can run a store on an ephemeral port.
export function startStore(port = 0, database = ':memory:', site?: string) {
  const publication = site ? staticPublication(resolve(site)) : null;
  // The zoom module takes the same catalog path on every host. Web publishes
  // the images under fingerprinted names, which the regular image view resolves.
  const photos = new Map<string, string>();
  if (site) {
    for (const file of readdirSync(resolve(site, 'assets/p'))) {
      const path = '/assets/p/' + file;
      photos.set(path.replace(/\.[a-f0-9]{12}\.jpg$/, '.jpg'), path);
    }
  }
  const db = new Database(database);
  db.run(
    'CREATE TABLE IF NOT EXISTS stock (slug TEXT NOT NULL, size TEXT NOT NULL, count INTEGER NOT NULL, PRIMARY KEY (slug, size))',
  );
  db.run(
    'CREATE TABLE IF NOT EXISTS subscribers (email TEXT PRIMARY KEY, code TEXT NOT NULL, at TEXT NOT NULL)',
  );
  db.run(
    'CREATE TABLE IF NOT EXISTS accounts (email TEXT PRIMARY KEY, name TEXT NOT NULL, code TEXT NOT NULL, since TEXT NOT NULL)',
  );
  db.run(
    'CREATE TABLE IF NOT EXISTS orders (id TEXT PRIMARY KEY, email TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL)',
  );
  db.run(
    'CREATE TABLE IF NOT EXISTS operations (id TEXT PRIMARY KEY, until INTEGER NOT NULL, status INTEGER NOT NULL, body TEXT NOT NULL)',
  );
  db.run(
    'CREATE TABLE IF NOT EXISTS restock (email TEXT NOT NULL, slug TEXT NOT NULL, at TEXT NOT NULL, PRIMARY KEY (email, slug))',
  );

  // Every new database has the same sold-out and low-stock sizes.
  const hash = (s: string) => {
    let h = 2166136261;
    for (const c of s) {
      h ^= c.charCodeAt(0);
      h = Math.imul(h, 16777619) >>> 0;
    }
    return h;
  };
  const seeded = (slug: string, size: string) => {
    const h = hash(`${slug}/${size}`) % 100;
    return h < 8 ? 0 : h < 28 ? 1 + (h % 3) : 6 + (h % 30);
  };
  const seedStock = db.transaction(() => {
    const insert = db.query('INSERT OR IGNORE INTO stock (slug, size, count) VALUES (?, ?, ?)');
    for (const p of CATALOG) for (const size of p.sizes) insert.run(p.slug, size, seeded(p.slug, size));
  });
  seedStock();

  const CODES: Record<string, number> = { WELCOME15: 15, FLEECE10: 10 };
  const pctOf = (code: string) =>
    Object.hasOwn(CODES, code)
      ? CODES[code]!
      : db.query('SELECT 1 FROM accounts WHERE code = ?').get(code) !== null
        ? 10
        : 0;
  const FREE_SHIPPING_FROM = 7500,
    STANDARD = 600,
    EXPRESS = 1400;
  const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
  const send = (body: unknown, status = 200) =>
    Response.json(body, { status, headers: { 'cache-control': 'no-store' } });
  // JSON can be null, an array or a scalar even when parsing succeeds.
  const readBody = async (req: Request): Promise<Record<string, unknown> | null> => {
    if (req.headers.get('content-type')?.split(';')[0] !== 'application/json') return null;
    const body: unknown = await req.json().catch(() => null);
    return body !== null && typeof body === 'object' && !Array.isArray(body)
      ? (body as Record<string, unknown>)
      : null;
  };
  const email = (v: unknown) => (typeof v === 'string' && EMAIL.test(v.trim()) ? v.trim().toLowerCase() : '');
  const now = () => new Date().toISOString();

  // An app repeats an order with the same id until it has an answer. The id is a UUID of version 7,
  // which begins with its time in milliseconds.
  const REMEMBER = 30 * 24 * 60 * 60 * 1000;
  const UUID7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
  type Reply = { status: number; body: unknown };
  /** Does the work of an id once, in the transaction that stores its answer. A repeat gets that answer. */
  const once = db.transaction((id: string, work: () => Reply): Reply => {
    if (!UUID7.test(id)) return { status: 400, body: { error: 'Send an operation id.' } };
    const started = parseInt(id.slice(0, 8) + id.slice(9, 13), 16);
    const at = Date.now();
    db.query('DELETE FROM operations WHERE until <= ?').run(at);
    const first = db.query('SELECT status, body FROM operations WHERE id = ?').get(id) as {
      status: number;
      body: string;
    } | null;
    if (first) return { status: first.status, body: JSON.parse(first.body) };
    // It may have been done and forgotten, so the answer proves nothing. An app reads 409 that way.
    if (started + REMEMBER <= at) return { status: 409, body: { error: 'This order is too old to repeat.' } };
    const reply = work();
    db.query('INSERT INTO operations (id, until, status, body) VALUES (?, ?, ?, ?)').run(
      id,
      Math.max(at, started) + REMEMBER,
      reply.status,
      JSON.stringify(reply.body),
    );
    return reply;
  });

  type Line = { slug: string; name: string; color: string; size: string; qty: number; priceCents: number };
  type Order = {
    found: boolean;
    id: string;
    email: string;
    name: string;
    placedAt: string;
    status: string;
    shipping: string;
    subtotalCents: number;
    discountCents: number;
    shippingCents: number;
    totalCents: number;
    lines: Line[];
  };
  const NO_ORDER: Order = {
    found: false,
    id: '',
    email: '',
    name: '',
    placedAt: '',
    status: '',
    shipping: '',
    subtotalCents: 0,
    discountCents: 0,
    shippingCents: 0,
    totalCents: 0,
    lines: [],
  };

  const stockOf = (slug: string) =>
    db.query('SELECT size, count FROM stock WHERE slug = ?').all(slug) as { size: string; count: number }[];
  const account = (addr: string) => {
    const row = db.query('SELECT email, name, code, since FROM accounts WHERE email = ?').get(addr) as {
      email: string;
      name: string;
      code: string;
      since: string;
    } | null;
    if (!row) return null;
    const subscribed = db.query('SELECT 1 FROM subscribers WHERE email = ?').get(addr) !== null;
    return {
      ok: true,
      error: '',
      email: row.email,
      name: row.name,
      code: row.code,
      memberSince: row.since,
      subscribed,
    };
  };
  const orderRow = (row: { id: string; body: string } | null): Order =>
    row ? { ...NO_ORDER, ...(JSON.parse(row.body) as Partial<Order>), found: true, id: row.id } : NO_ORDER;
  const personalCode = (addr: string) => `FRIEND${(hash(addr) % 9000) + 1000}`;

  function parseLines(lines: unknown): Line[] | string {
    if (!Array.isArray(lines) || lines.length === 0) return 'Your bag is empty.';
    if (lines.length > 50) return 'A bag holds up to 50 lines.';
    const out: Line[] = [];
    for (const raw of lines) {
      if (typeof raw !== 'string') return 'A line in the bag is not readable.';
      const [slug, color, size, qtyText, extra] = raw.split('|');
      if (extra !== undefined) return 'A line in the bag is not readable.';
      const product = CATALOG.find((p) => p.slug === slug),
        qty = Number(qtyText);
      if (!product) return `There is no product called ${slug}.`;
      if (!product.sizes.includes(size ?? '')) return `${product.name} doesn't come in size ${size}.`;
      if (!product.colors.some((c) => c.name === color)) return `${product.name} doesn't come in ${color}.`;
      if (!Number.isSafeInteger(qty) || qty < 1 || qty > 10) return `Choose 1 to 10 of ${product.name}.`;
      out.push({
        slug: product.slug,
        name: product.name,
        color: color!,
        size: size!,
        qty,
        priceCents: product.priceCents,
      });
    }
    return out;
  }

  // 409 would mean that the order is still being placed, so a refusal is 422.
  const refuse = (error: string): Reply => ({ status: 422, body: { ok: false, error, id: '' } });
  function placeOrder(body: Record<string, unknown>): Reply {
    const addr = email(body.email);
    const name = typeof body.name === 'string' ? body.name.trim() : '';
    const address = typeof body.address === 'string' ? body.address.trim() : '';
    const city = typeof body.city === 'string' ? body.city.trim() : '';
    const zip = typeof body.zip === 'string' ? body.zip.trim() : '';
    const shipping = body.shipping === 'express' ? 'express' : 'standard';
    const promo = typeof body.promo === 'string' ? body.promo.trim().toUpperCase() : '';
    if (!addr) return refuse('Enter an email address for the receipt.');
    if (!name || !address || !city || !zip)
      return refuse('Fill in the name and address the order ships to.');
    const lines = parseLines(body.lines);
    if (typeof lines === 'string') return refuse(lines);
    const pct = promo ? pctOf(promo) : 0;
    if (promo && pct === 0) return refuse(`${promo} isn't a code we know.`);
    // Colours share the stock row for a style and size. Check the combined demand,
    // including repeated lines, in the transaction that consumes it.
    const demand = new Map<string, Line>();
    for (const l of lines) {
      const key = `${l.slug}|${l.size}`,
        previous = demand.get(key);
      demand.set(key, { ...l, qty: (previous?.qty ?? 0) + l.qty });
    }
    const subtotalCents = lines.reduce((sum, l) => sum + l.priceCents * l.qty, 0);
    const discountCents = Math.round((subtotalCents * pct) / 100);
    const shippingCents =
      shipping === 'express'
        ? EXPRESS
        : subtotalCents - discountCents >= FREE_SHIPPING_FROM
          ? 0
          : STANDARD;
    for (const l of demand.values()) {
      const left =
        (
          db.query('SELECT count FROM stock WHERE slug = ? AND size = ?').get(l.slug, l.size) as {
            count: number;
          } | null
        )?.count ?? 0;
      if (left < l.qty)
        return refuse(
          left <= 0
            ? `${l.name} in ${l.size} just sold out.`
            : `Only ${left} left of ${l.name} in ${l.size}.`,
        );
    }
    const id = `SW-${String(10000 + (db.query('SELECT count(*) AS n FROM orders').get() as { n: number }).n + 1)}`;
    const order: Order = {
      found: true,
      id,
      email: addr,
      name,
      placedAt: now(),
      status: 'confirmed',
      shipping,
      subtotalCents,
      discountCents,
      shippingCents,
      totalCents: subtotalCents - discountCents + shippingCents,
      lines,
    };
    for (const l of demand.values())
      db.query('UPDATE stock SET count = count - ? WHERE slug = ? AND size = ?').run(l.qty, l.slug, l.size);
    db.query('INSERT INTO orders (id, email, at, body) VALUES (?, ?, ?, ?)').run(
      id,
      addr,
      order.placedAt,
      JSON.stringify(order),
    );
    if (!account(addr))
      db.query('INSERT INTO accounts (email, name, code, since) VALUES (?, ?, ?, ?)').run(
        addr,
        name,
        personalCode(addr),
        now(),
      );
    return { status: 201, body: { ok: true, error: '', id } };
  }

  const server = Bun.serve({
    hostname: '127.0.0.1',
    port,
    async fetch(req) {
      if (!publication || (req.method !== 'GET' && req.method !== 'HEAD'))
        return new Response(null, { status: 404 });
      const { pathname, search, hostname } = new URL(req.url);
      if (port && hostname === '127.0.0.1' && process.env.API_BASE_URL === 'http://localhost:' + port) {
        return Response.redirect(process.env.API_BASE_URL + pathname + search, 307);
      }
      const { status, found, redirect } = await publication((photos.get(pathname) ?? pathname) + search);
      if (redirect) return new Response(null, { status, headers: { location: redirect } });
      if (!found) return new Response(null, { status });
      const headers = new Headers({
        'content-type': webContentType(found.route),
        'x-content-type-options': 'nosniff',
      });
      if (found.policy) headers.set('content-security-policy', found.policy);
      if (found.permissions) headers.set('permissions-policy', found.permissions);
      return new Response(req.method === 'HEAD' ? null : found.body, { status, headers });
    },
    routes: {
      '/api/health': () => new Response('ok'),
      '/api/stock/:slug': {
        GET: (req) => {
          const sizes = stockOf(req.params.slug);
          return sizes.length
            ? send({ slug: req.params.slug, ready: true, sizes })
            : send({ error: 'No such product.' }, 404);
        },
      },
      '/api/stock/check': {
        POST: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const keys = Array.isArray(body.keys)
            ? body.keys.filter((k): k is string => typeof k === 'string').slice(0, 50)
            : [];
          return send(
            keys.map((key) => {
              const [slug, , size] = key.split('|');
              const row = db
                .query('SELECT count FROM stock WHERE slug = ? AND size = ?')
                .get(slug ?? '', size ?? '') as { count: number } | null;
              return { key, count: row?.count ?? 0 };
            }),
          );
        },
      },
      '/api/promo/:code': {
        GET: (req) => {
          const code = req.params.code.trim().toUpperCase();
          return send({ code, pct: pctOf(code) });
        },
      },
      '/api/notify': {
        POST: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const addr = email(body.email),
            slug = typeof body.slug === 'string' ? body.slug : '';
          if (!addr)
            return send({ ok: false, error: 'Enter an email address, like you@example.com.', slug }, 400);
          if (!CATALOG.some((p) => p.slug === slug))
            return send({ ok: false, error: 'No such product.', slug }, 404);
          db.query('INSERT OR IGNORE INTO restock (email, slug, at) VALUES (?, ?, ?)').run(addr, slug, now());
          return send({ ok: true, error: '', slug }, 201);
        },
      },
      '/api/subscribe': {
        POST: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const addr = email(body.email);
          if (!addr)
            return send({ ok: false, error: 'Enter an email address, like you@example.com.', code: '' }, 400);
          const known = db.query('SELECT code FROM subscribers WHERE email = ?').get(addr) as {
            code: string;
          } | null;
          if (known) return send({ ok: true, error: '', code: known.code, returning: true });
          db.query('INSERT INTO subscribers (email, code, at) VALUES (?, ?, ?)').run(
            addr,
            'WELCOME15',
            now(),
          );
          return send({ ok: true, error: '', code: 'WELCOME15', returning: false }, 201);
        },
      },
      '/api/signin': {
        // This demo accepts any email and creates the account on first use.
        POST: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const addr = email(body.email);
          if (!addr)
            return send(
              {
                ok: false,
                error: 'Enter an email address, like you@example.com.',
                email: '',
                name: '',
                code: '',
                memberSince: '',
                subscribed: false,
              },
              400,
            );
          if (!account(addr))
            db.query('INSERT INTO accounts (email, name, code, since) VALUES (?, ?, ?, ?)').run(
              addr,
              '',
              personalCode(addr),
              now(),
            );
          return send(account(addr));
        },
      },
      '/api/account': {
        GET: (req) => {
          const addr = email(new URL(req.url).searchParams.get('email'));
          const found = addr ? account(addr) : null;
          return found ? send(found) : send({ error: 'No such account.' }, 404);
        },
        PATCH: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const addr = email(body.email);
          if (!addr || !account(addr)) return send({ error: 'No such account.' }, 404);
          db.query('UPDATE accounts SET name = ? WHERE email = ?').run(
            typeof body.name === 'string' ? body.name.trim().slice(0, 80) : '',
            addr,
          );
          return send(account(addr));
        },
      },
      '/api/orders': {
        GET: (req) => {
          const addr = email(new URL(req.url).searchParams.get('email'));
          const rows = addr
            ? (db
                .query('SELECT id, body FROM orders WHERE email = ? ORDER BY at DESC, rowid DESC LIMIT 50')
                .all(addr) as { id: string; body: string }[])
            : [];
          return send(rows.map(orderRow));
        },
        POST: async (req) => {
          const body = await readBody(req);
          if (!body) return send({ error: 'Send a JSON object.' }, 400);
          const { status, body: answer } = once.immediate(req.headers.get('idempotency-key') ?? '', () =>
            placeOrder(body),
          );
          return send(answer, status);
        },
      },
      // Settles an order for good: its result, or `null`, after which it is never placed.
      '/api/orders/:id/close': {
        POST: (req) => {
          const closed = () => ({ status: 410, body: { error: 'This order was closed.' } });
          const { status, body } = once.immediate(req.params.id, closed);
          if (status === 400 || status === 409) return send(body, status);
          return send(status === 201 ? body : null);
        },
      },
      '/api/orders/:id': {
        GET: (req) => {
          const row = db.query('SELECT id, body FROM orders WHERE id = ?').get(req.params.id) as {
            id: string;
            body: string;
          } | null;
          return send(orderRow(row));
        },
      },
    },
  });
  return {
    origin: 'http://127.0.0.1:' + server.port + '/api',
    async close() {
      await server.stop(true);
      db.close();
    },
  };
}

if (import.meta.main) {
  const url = new URL(process.env.API_BASE_URL ?? 'http://localhost:4399');
  startStore(Number(url.port), process.env.DB, process.argv[2]);
  console.log(`Softwear is running at ${url.origin}`);
}
