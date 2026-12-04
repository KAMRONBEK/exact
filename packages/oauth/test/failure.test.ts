// An `OAuthError` thrown from a resource or mutation source carries its `code`
// as `reason`, so `failure(x).code` and `failure(x).reason` read that code on
// both the native JS seam (`js/src/reply.js`) and the web JS target
// (`host/web-js/resources.js` + `shape.js`).
import { afterAll, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createContext, runInContext } from 'node:vm';
import { oauth, OAuthError, type OAuthStore } from '../index.ts';
import { failureCode, failureReason } from '../../../host/web-js/shape.js';
import { runtimeSource, stageRuntime } from '../../../host/web/tests/stand-ins.mjs';

const replyPath = resolve(import.meta.dirname, '../../../js/src/reply.js');
const replySource = readFileSync(replyPath, 'utf8');
const oauthModule = pathToFileURL(resolve(import.meta.dirname, '../index.ts')).href;

function nativeReplySeam() {
  const context = createContext({});
  runInContext(replySource, context);
  return runInContext(
    '__exact_reply({ keptReply: (r) => JSON.stringify(r), replyStringLimit: 1e9 })',
    context,
  ) as { fail: (e: unknown) => string };
}

function memory(initial?: Record<string, string>): OAuthStore {
  const values = new Map<string, string>(Object.entries(initial ?? {}));
  return {
    get: key => values.get(key) ?? null,
    set: (key, value) => { values.set(key, value); },
    forget: key => { values.delete(key); },
  };
}

const tempDirs: string[] = [];
afterAll(() => {
  for (const dir of tempDirs) rmSync(dir, { recursive: true, force: true });
});

test('OAuthError carries its code as reason across the native reply seam and web shape helpers', async () => {
  const seam = nativeReplySeam();
  const check = (error: unknown, expectedReason: string, expectedExposedCode = expectedReason || 'error') => {
    expect(error).toBeInstanceOf(OAuthError);
    if (!(error instanceof OAuthError)) throw new Error('expected OAuthError');
    expect(error.code).toBe(expectedReason);
    expect(error.reason).toBe(expectedReason);

    const nativeReply = JSON.parse(seam.fail(error)) as { tag: number; failure: string; reason: string; message: string };
    expect(nativeReply.tag).toBe(2);
    expect(nativeReply.reason).toBe(expectedReason);
    expect(nativeReply.reason || nativeReply.failure).toBe(expectedExposedCode);

    expect(failureReason(error)).toBe(expectedReason);
    expect(failureReason(error) || failureCode(error)).toBe(expectedExposedCode);
  };

  check(new OAuthError('signed_out', 'Sign in again', 401, false, true), 'signed_out');
  check(new OAuthError('network', 'api.example.com did not answer.', 0, true), 'network');
  // Empty `reason` falls back to the infrastructure class (`"error"`).
  check(new OAuthError('', 'Failed'), '', 'error');

  // Real rejections from `provider.json`: signed out, offline, and 500. The
  // post-refresh 401 case marks the refreshed token in module-level
  // `refusedFresh`, so it runs in the disposable process below instead.
  const make = (transport: (url: string, init: RequestInit) => Promise<Response>) => oauth({
    issuer: 'https://login.example.com',
    endpoints: { authorization: 'https://login.example.com/authorize', token: 'https://login.example.com/token' },
    clientId: 'client',
    scopes: [],
    key: 'oauth.session',
    apis: ['https://api.example.com'],
    fetch: transport,
  });

  const signedIn = () => memory({
    'oauth.session': JSON.stringify({
      accessToken: 'tok',
      refreshToken: 'ref',
      tokenEndpoint: 'https://login.example.com/token',
      login: 'l1',
    }),
  });

  const catchErr = (p: Promise<unknown>) => p.then(() => { throw new Error('expected rejection'); }, e => e);

  check(await catchErr(make(() => Promise.resolve(new Response('{}'))).json(memory(), 'https://api.example.com/me')), 'signed_out');
  check(await catchErr(make(() => Promise.reject(new TypeError('offline'))).json(signedIn(), 'https://api.example.com/me')), 'network');
  check(await catchErr(make(() => Promise.resolve(new Response('oops', { status: 500 }))).json(signedIn(), 'https://api.example.com/me')), 'server');
});

test('a resource whose source throws OAuthError exposes its code through failure(r)', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-oauth-failure-'));
  tempDirs.push(dir);
  const real = [
    'rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js',
    'strings.js', 'request-send.js', 'presence-bindings.js', 'rows.js', 'uploads.js', 'held.js',
    'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js',
    'shape.js', 'resource-inspection.js', 'rt-link.js', 'ts-link.js', 'each.js', 'ts-fetch.js',
  ];
  const stated = {
    'admission.js': {
      createSecretFacade: '(store) => ({ read: false, get: k => store.get(k) ?? null, set: (k, v) => store.set(k, v), forget: k => store.set(k, null) })',
      hasGrant: '() => false',
      setAppGrantSet: 'g => g',
      overlaying: '{ on: false }',
      inOverlay: 'api => new Error(api)',
      trimGrant: 'line => line.trim()',
      grantWords: 'line => line.trim().split(/\\s+/).filter(Boolean)',
      FetchError: 'class FetchError extends Error {}',
      fetchTarget: 'input => input',
      fetchWith: '() => Promise.reject(new Error("no fetch"))',
      ownWithout: 'o => ({ ...o })',
      redirectOf: '() => "follow"',
      signalDeadline: '{ arm: () => null }',
      socketProtocols: '() => []',
    },
    'admission-data.js': { tsGrantSet: '{}' },
    'names.js': { sourceTypes: JSON.stringify({ probe: [['s'], 's'] }) },
  };
  stageRuntime(dir, real, stated, ['ts-data.js']);
  writeFileSync(resolve(dir, 'app.mjs'), `
    import { oauth, OAuthError } from ${JSON.stringify(oauthModule)};
    export const appId = 'test.oauth.failure';
    const provider = oauth({
      issuer: 'https://login.example.com',
      endpoints: { authorization: 'https://login.example.com/authorize', token: 'https://login.example.com/token' },
      clientId: 'client',
      scopes: [],
      key: 'oauth.session',
      apis: ['https://api.example.com'],
      fetch: () => Promise.reject(new TypeError('offline')),
    });
    let refreshCalls = 0;
    let apiCalls = 0;
    const unauthorizedProvider = oauth({
      issuer: 'https://login.example.com',
      endpoints: { authorization: 'https://login.example.com/authorize', token: 'https://login.example.com/token' },
      clientId: 'client',
      scopes: [],
      key: 'oauth.session',
      apis: ['https://api.example.com'],
      fetch: (url) => {
        if (url.endsWith('/token')) {
          refreshCalls++;
          return Promise.resolve(Response.json({ access_token: 'tok2', token_type: 'Bearer' }));
        }
        apiCalls++;
        return Promise.resolve(new Response(null, { status: 401 }));
      },
    });
    function signedInMemory() {
      const values = new Map([['oauth.session', JSON.stringify({
        accessToken: 'tok',
        refreshToken: 'ref',
        tokenEndpoint: 'https://login.example.com/token',
        login: 'l1',
      })]]);
      return {
        get: k => values.get(k) ?? null,
        set: (k, v) => { values.set(k, v); },
        forget: k => { values.delete(k); },
      };
    }
    let lastUnauthorized;
    export const unauthorizedError = () => lastUnauthorized;
    export const unauthorizedCounts = () => ({ refreshCalls, apiCalls });
    export function answer(name, args, store) {
      if (name !== 'probe') throw new Error('unknown ' + name);
      const [mode] = args;
      if (mode === 'signed_out') throw new OAuthError('signed_out', 'Sign in again', 401, false, true);
      if (mode === 'empty_code') throw new OAuthError('', 'Failed');
      if (mode === 'network') return Promise.reject(new OAuthError('network', 'api.example.com did not answer.', 0, true));
      if (mode === 'provider_signed_out') return provider.json(store, 'https://api.example.com/me');
      if (mode === 'provider_network') return provider.json(signedInMemory(), 'https://api.example.com/me');
      if (mode === 'provider_unauthorized') {
        return unauthorizedProvider.json(signedInMemory(), 'https://api.example.com/me').catch((e) => {
          lastUnauthorized = e;
          throw e;
        });
      }
      return 'ok';
    }
  `);
  const tsData = "import './ts-link.js';\n" + runtimeSource('ts-data.js')
    .replace("'__APP_TS__'", "'./app.mjs'")
    .replace("'__FETCH_MODULE__'", "'./ts-fetch.js'")
    .replace('__AUTH_IMPORT__', '')
    .replace('__AUTH_INSTALL__', '');
  writeFileSync(resolve(dir, 'ts-data.js'), tsData);

  // Run the staged web-JS runtime and the post-refresh 401 case in a disposable
  // process so runtime globals, listeners, and module-level `refusedFresh` state
  // never leak into this test process. Refuse `setTimeout` to prove settlement
  // waits on ticket promises rather than polling timers.
  writeFileSync(resolve(dir, 'drive.mjs'), `
    import { readFileSync } from 'node:fs';
    import { createContext, runInContext } from 'node:vm';
    import { OAuthError } from ${JSON.stringify(oauthModule)};
    globalThis.setTimeout = () => { throw new Error('unexpected timer'); };
    Object.assign(globalThis, {
      location: new URL('https://app.example/'),
      document: { querySelector: () => null, getElementById: () => ({}), querySelectorAll: () => [] },
      exact: {},
    });
    const rt = await import('./rt.js');
    const ts = await import('./ts-data.js');
    const app = await import('./app.mjs');
    const { failureCode, failureReason } = await import('./shape.js');
    rt.clock.agent = true;
    ts.install(rt.data);

    const settleTicket = async (ticket) => {
      if (!ticket?.promise) throw new Error('expected an in-flight ticket promise');
      await ticket.promise.catch(() => {});
      if (rt.inflight.n !== 0) throw new Error('expected inflight.n == 0, got ' + rt.inflight.n);
    };

    const mode = rt.sig('ok', 's');
    const r = rt.res('r', 'probe', () => [mode()], undefined, undefined, 's', '');
    rt.commit(() => r(), 'initial');
    const initial = { value: r(), failure: r.e() };

    rt.commit(() => { rt.W(mode, 'signed_out'); r(); }, 'sync signed_out');
    const syncSignedOut = r.e();

    rt.commit(() => { rt.W(mode, 'empty_code'); r(); }, 'sync empty_code');
    const syncEmptyCode = r.e();

    rt.commit(() => { rt.W(mode, 'network'); r(); }, 'async network');
    await settleTicket(r.r.ticket);
    const asyncNetwork = r.e();

    rt.commit(() => { rt.W(mode, 'provider_signed_out'); r(); }, 'provider signed_out');
    await settleTicket(r.r.ticket);
    const providerSignedOut = r.e();

    rt.commit(() => { rt.W(mode, 'provider_network'); r(); }, 'provider network');
    await settleTicket(r.r.ticket);
    const providerNetwork = r.e();

    rt.commit(() => { rt.W(mode, 'provider_unauthorized'); r(); }, 'provider unauthorized');
    await settleTicket(r.r.ticket);
    const providerUnauthorized = r.e();

    const err = app.unauthorizedError();
    const vmContext = createContext({});
    runInContext(readFileSync(${JSON.stringify(replyPath)}, 'utf8'), vmContext);
    const seam = runInContext('__exact_reply({ keptReply: (r) => JSON.stringify(r), replyStringLimit: 1e9 })', vmContext);
    const nativeReply = JSON.parse(seam.fail(err));
    const unauthorizedSeam = {
      isOAuthError: err instanceof OAuthError,
      code: err?.code,
      reason: err?.reason,
      nativeTag: nativeReply.tag,
      nativeReason: nativeReply.reason,
      nativeExposedCode: nativeReply.reason || nativeReply.failure,
      webReason: failureReason(err),
      webExposedCode: failureReason(err) || failureCode(err),
    };

    const slot = rt.sig(null, ['?', 's']);
    const m = rt.mut('m', slot, [], 's');
    rt.commit(() => rt.M(m, 'probe', ['signed_out']), 'mutation signed_out');
    const mutationSignedOut = m.e();

    rt.commit(() => rt.M(m, 'probe', ['network']), 'mutation network');
    await settleTicket(m.ticket);
    const mutationNetwork = m.e();

    process.stdout.write(JSON.stringify({
      initial,
      syncSignedOut,
      syncEmptyCode,
      asyncNetwork,
      providerSignedOut,
      providerNetwork,
      providerUnauthorized,
      unauthorizedCounts: app.unauthorizedCounts(),
      unauthorizedSeam,
      mutationSignedOut,
      mutationNetwork,
    }));
  `);

  const watchedGlobals = [
    'captureCanvas', 'acknowledgeShare', 'location', 'document',
    'exact', '__exact_ordinary', '__exact_async_context', '__exact_module',
  ];
  const before = watchedGlobals.map(k => Object.getOwnPropertyDescriptor(globalThis, k));

  const run = Bun.spawnSync([process.execPath, resolve(dir, 'drive.mjs')], {
    env: { ...process.env, NO_COLOR: '1' },
  });
  expect({ code: run.exitCode, err: run.stderr.toString() }).toEqual({ code: 0, err: '' });

  const after = watchedGlobals.map(k => Object.getOwnPropertyDescriptor(globalThis, k));
  expect(after).toEqual(before);

  const out = JSON.parse(run.stdout.toString()) as {
    initial: { value: string; failure: unknown };
    syncSignedOut: [string, string, string];
    syncEmptyCode: [string, string, string];
    asyncNetwork: [string, string, string];
    providerSignedOut: [string, string, string];
    providerNetwork: [string, string, string];
    providerUnauthorized: [string, string, string];
    unauthorizedCounts: { refreshCalls: number; apiCalls: number };
    unauthorizedSeam: {
      isOAuthError: boolean;
      code: string;
      reason: string;
      nativeTag: number;
      nativeReason: string;
      nativeExposedCode: string;
      webReason: string;
      webExposedCode: string;
    };
    mutationSignedOut: [string, string, string];
    mutationNetwork: [string, string, string];
  };
  expect(out.initial).toEqual({ value: 'ok', failure: null });
  expect(out.syncSignedOut).toEqual(['signed_out', 'Sign in again', 'signed_out']);
  expect(out.syncEmptyCode).toEqual(['error', 'Failed', '']);
  expect(out.asyncNetwork).toEqual(['network', 'api.example.com did not answer.', 'network']);
  expect(out.providerSignedOut).toEqual(['signed_out', 'Not signed in.', 'signed_out']);
  expect(out.providerNetwork[0]).toBe('network');
  expect(out.providerNetwork[2]).toBe('network');
  expect(out.providerUnauthorized).toEqual(['unauthorized', 'https://api.example.com answered 401.', 'unauthorized']);
  expect(out.unauthorizedCounts).toEqual({ refreshCalls: 1, apiCalls: 2 });
  expect(out.unauthorizedSeam).toEqual({
    isOAuthError: true,
    code: 'unauthorized',
    reason: 'unauthorized',
    nativeTag: 2,
    nativeReason: 'unauthorized',
    nativeExposedCode: 'unauthorized',
    webReason: 'unauthorized',
    webExposedCode: 'unauthorized',
  });
  expect(out.mutationSignedOut).toEqual(['signed_out', 'Sign in again', 'signed_out']);
  expect(out.mutationNetwork).toEqual(['network', 'api.example.com did not answer.', 'network']);
});
