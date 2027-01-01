// What the delivery suite signs and stores with: deterministic keys, and an origin's storage.
import { createHash, createPrivateKey, createPublicKey, sign as edSign } from 'node:crypto';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

// A seeded run points the suite at a mutated copy of the module.
export const modulePath = process.env.EXACT_WEB_DELIVERY_MODULE ?? path.resolve(import.meta.dir, '../src/delivery.js');
export const defaultModuleUrl = pathToFileURL(modulePath).href;
export const delivery = await import(defaultModuleUrl);
export const { createDeliveryClient, parseRoot, parseTargets, parseTimestamp, storageKey } = delivery;

// One origin's exclusive lock, shared by the tabs of a storage. `queued()` resolves when a
// request arrives while the lock is held.
export function memoryLock() {
  let tail = Promise.resolve();
  let held = false;
  let waiters = [];
  const lock = (_name, fn) => {
    if (held) waiters.splice(0).forEach((resolve) => resolve());
    const run = tail.then(async () => {
      held = true;
      try {
        return await fn();
      } finally {
        held = false;
      }
    });
    tail = run.catch(() => {});
    return run;
  };
  lock.queued = () => new Promise((resolve) => waiters.push(resolve));
  return lock;
}

// An origin's CacheStorage: named caches of response bodies by request URL. Each hook runs
// before its operation and may throw, as a browser's cache may refuse.
export function memoryCaches(hooks = {}) {
  const stores = new Map();
  const urlOf = (request) => (typeof request === 'string' ? request : request.url);
  return {
    async open(name) {
      await hooks.open?.(name);
      if (!stores.has(name)) stores.set(name, new Map());
      const entries = stores.get(name);
      return {
        match: async (request) => (entries.has(urlOf(request)) ? new Response(entries.get(urlOf(request))) : undefined),
        put: async (request, response) => {
          await hooks.put?.(urlOf(request));
          entries.set(urlOf(request), new Uint8Array(await response.arrayBuffer()));
        },
        keys: async () => {
          await hooks.keys?.();
          return [...entries.keys()].map((url) => new Request(url));
        },
        delete: async (request) => entries.delete(urlOf(request)),
      };
    },
    size: () => [...stores.values()].reduce((n, entries) => n + entries.size, 0),
    urls: () => [...stores.values()].flatMap((entries) => [...entries.keys()]).sort(),
  };
}

export const BLOB_URL = 'https://exact-delivery.invalid/blob/';
export const blobUrls = (bundle) => Object.keys(bundle.blobs).map((digest) => BLOB_URL + digest).sort();

export function memoryStorage() {
  const map = new Map();
  return {
    lock: memoryLock(),
    getItem(k) {
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      map.set(k, String(v));
    },
  };
}

// Signing harness: deterministic Ed25519 keys and exact-trust-v1 envelopes.
export const DOMAIN = 'app.test';
export const CHANNEL = 'prod';
export const TARGET = 'web-static';
export const T0 = 1_700_000_000;
export const NOW = T0 + 1_000;
export const PKCS8_ED25519 = Buffer.from('302e020100300506032b657004220420', 'hex');
export const sha256hex = (data) => createHash('sha256').update(data).digest('hex');

export function signer(seed) {
  const priv = createPrivateKey({
    key: Buffer.concat([PKCS8_ED25519, Buffer.alloc(32, seed)]),
    format: 'der',
    type: 'pkcs8',
  });
  const pub = createPublicKey(priv).export({ format: 'der', type: 'spki' }).subarray(12);
  return { priv, pubHex: pub.toString('hex'), kid: sha256hex(pub) };
}

export const R1 = signer(1);
export const K1 = signer(2);
export const K2 = signer(3);
export const S1 = signer(4);
export const S2 = signer(5);
export const S3 = signer(6);

export function envelope(payload, signers) {
  const sigs = signers.map((s) => `sig ${s.kid} ${edSign(null, Buffer.from(payload), s.priv).toString('hex')}`);
  return `${payload}\n---\n${sigs.join('\n')}\n`;
}

export function roleLines(name, keys) {
  const sorted = [...keys].sort((a, b) => (a.kid < b.kid ? -1 : 1));
  return [
    `${name}_threshold ${sorted.length ? 1 : 0}`,
    `${name}_keys ${sorted.length}`,
    ...sorted.map((k) => `${k.kid} ${k.pubHex}`),
  ];
}

export function makeRoot({
  version = 1,
  root = [R1],
  targets = [K1],
  timestamp = [S1],
  signers = [R1],
  domain = DOMAIN,
  channel = CHANNEL,
  expiresAt = T0 + 90 * 86_400,
} = {}) {
  const payload = [
    'exact-trust-v1:root',
    `domain ${domain}`,
    `channel ${channel}`,
    `version ${version}`,
    `issued_at ${T0}`,
    `expires_at ${expiresAt}`,
    'freshness automated:86400',
    'max_targets_validity 86400',
    ...roleLines('root', root),
    ...roleLines('targets', targets),
    ...roleLines('timestamp', timestamp),
  ].join('\n');
  return envelope(payload, signers);
}

export const ROOT1 = makeRoot();

export function makeRelease({
  seq,
  tsSeq = seq,
  payloads = { 'app.html': `<h1>v${seq}</h1>` },
  schema = { min_read: 1, max_read: 1, writes: 1 },
  targetsKey = K1,
  tsKey = S1,
  editTargets = (lines) => lines,
  rootChain = [],
  issuedAt = T0 + seq,
}) {
  const assets = {};
  const blobs = {};
  for (const [name, text] of Object.entries(payloads)) {
    const bytes = Buffer.from(text);
    const digest = sha256hex(bytes);
    assets[name] = { sha256: digest, bytes: bytes.length };
    blobs[digest] = bytes.toString('base64');
  }
  const manifest = JSON.stringify({
    target: TARGET,
    runtime_abi: 1,
    plan_format: 1,
    grants: [],
    linked_capabilities: [],
    schema,
    assets,
  });
  const lines = editTargets([
    'exact-trust-v1:targets',
    `domain ${DOMAIN}`,
    `channel ${CHANNEL}`,
    `sequence ${seq}`,
    `issued_at ${issuedAt}`,
    `expires_at ${issuedAt + 3_600}`,
    `target ${TARGET}`,
    `commit ${'c'.repeat(40)}`,
    `manifest_sha256 ${sha256hex(manifest)}`,
    `manifest_bytes ${Buffer.byteLength(manifest)}`,
  ]);
  const targets = envelope(lines.join('\n'), [targetsKey]);
  const timestamp = envelope(
    [
      'exact-trust-v1:timestamp',
      `domain ${DOMAIN}`,
      `channel ${CHANNEL}`,
      `timestamp_seq ${tsSeq}`,
      `issued_at ${issuedAt}`,
      `expires_at ${issuedAt + 3_600}`,
      `targets_sequence ${seq}`,
      `targets_sha256 ${sha256hex(targets)}`,
    ].join('\n'),
    [tsKey],
  );
  return { root_chain: rootChain, timestamp, targets, manifest, blobs };
}

export function bootstrapFor(extra = {}) {
  return {
    domain: DOMAIN,
    channel: CHANNEL,
    origin: 'https://updates.example/update.json',
    root_version: 1,
    root_text: ROOT1,
    targets_seq_floor: 0,
    time_floor: T0,
    target: TARGET,
    runtime_abi: 1,
    plan_format: 1,
    schema_version: 1,
    grants: [],
    linked_capabilities: [],
    ...extra,
  };
}

export function tab(storage, tabId, extra = {}) {
  return createDeliveryClient({
    bootstrap: extra.bootstrap ?? bootstrapFor(),
    storage,
    lock: storage.lock,
    nowSec: () => NOW,
    tabId,
    ...extra,
  });
}

export function stored(storage) {
  return JSON.parse(storage.getItem(storageKey(DOMAIN, CHANNEL)));
}

export function edit(storage, change) {
  const st = stored(storage);
  change(st);
  storage.setItem(storageKey(DOMAIN, CHANNEL), JSON.stringify(st));
}

export const dec = new TextDecoder();

// Boots the active release in a fresh tab through first pixel and the stability window.
export async function bootHealthy(storage, tabId) {
  const t = tab(storage, tabId);
  await t.launch();
  await t.markFirstPixel(1_000);
  await t.markHealthy(31_000);
  await t.unpin();
}
