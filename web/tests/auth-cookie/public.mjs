import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../../tools/browser/launch.mjs';

export async function publicClient({publish, served, MANIFEST, until}) {
  const browser = await suiteBrowser('chromium', {});
  let out, challenge, seed = '', exchanges = 0;
  const requests = [], leaked = [];
  const site = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
    const path = new URL(request.url).pathname;
    for (const name of ['Authorization', 'Exact-Login']) {
      if (request.headers.has(name)) leaked.push(path);
    }
    if (path === '/api/greeting') return Response.json({subject: 'guest'});
    if (!['/profile','/exact-oauth.html','/exact-oauth-worker.js'].includes(path)) {
      return new Response(null, {status: 404});
    }
    return new Response(await served(out, path), {headers: {
      'Content-Type': path.endsWith('.js') ? 'application/javascript' : 'text/html',
    }});
  }});
  const api = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
    const {pathname, searchParams: query} = new URL(request.url);
    const headers = {'Access-Control-Allow-Origin': site.url.origin,
      'Access-Control-Allow-Headers': 'Authorization, Content-Type'};
    if (request.method === 'OPTIONS') return new Response(null, {headers});
    if (request.headers.has('Exact-Login') || request.headers.has('Cookie')) leaked.push(pathname);
    const json = data => Response.json(data, {headers});
    if (pathname === '/authorize') {
      const redirect = new URL(query.get('redirect_uri'));
      assert.equal(redirect.href, site.url.origin + '/exact-oauth.html');
      assert.equal(query.get('client_id'), 'public-browser');
      assert.equal(query.get('code_challenge_method'), 'S256');
      assert.equal(query.get('prompt'), 'select_account');
      challenge = query.get('code_challenge');
      redirect.searchParams.set('state', seed === 'state' ? 'wrong' : query.get('state'));
      redirect.searchParams.set('iss', seed === 'issuer' ? site.url.origin : api.url.origin);
      redirect.searchParams.set('code', 'approved');
      return Response.redirect(redirect);
    }
    if (pathname === '/token') {
      exchanges++;
      const body = new URLSearchParams(await request.text());
      assert.equal(body.get('code'), 'approved');
      assert.equal(body.get('resource'), 'https://example.org/books');
      assert.equal(createHash('sha256').update(body.get('code_verifier')).digest('base64url'), challenge);
      return json({access_token: 'test-only', token_type: 'Bearer', expires_in: 300});
    }
    if (pathname === '/userinfo') {
      assert.equal(request.headers.get('Authorization'), 'Bearer test-only');
      return json({sub: 'reader'});
    }
    assert.equal(pathname, '/api/me');
    const auth = request.headers.get('Authorization');
    requests.push(auth);
    return json({subject: auth ? 'private' : 'public'});
  }});
  try {
    const manifest = structuredClone(MANIFEST);
    Object.assign(manifest.auth, {issuer: api.url.origin, authorizationEndpoint: api.url.origin + '/authorize',
      userInfoEndpoint: api.url.origin + '/userinfo', tokenEndpoint: api.url.origin + '/token',
      resource: 'https://example.org/books', authorizationParameters: {prompt: 'select_account'},
      web: {kind: 'oauth2-pkce', origin: api.url.origin, clientId: 'public-browser'}});
    const source = readFileSync(join(import.meta.dir, 'routed.contract'), 'utf8')
      .replace('  origin serving\n  url "/api/me"', '  url "' + api.url.origin + '/api/me"');
    out = publish('public', source, manifest);
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(site.url.origin + '/profile');
    await until(page, 'signed-out');
    await until(page, 'public', 'profile');
    for (seed of ['issuer', 'state', '']) {
      const next = page.waitForEvent('popup');
      await page.getByTestId('sign-in').click();
      const popup = await next;
      if (!popup.isClosed()) await popup.waitForEvent('close');
      if (seed) {
        await until(page, 'signed-out');
        assert.equal(exchanges, 0);
      }
    }
    await until(page, 'reader', 'subject');
    await until(page, 'private', 'profile');
    assert.equal(exchanges, 1);
    assert.ok(requests.includes('Bearer test-only'));
    await page.getByTestId('sign-out').click();
    await until(page, 'signed-out');
    await until(page, 'public', 'profile');
    assert.equal(requests.at(-1), null);
    await page.getByTestId('sign-in').click();
    await until(page, 'reader', 'subject');
    await page.reload();
    await until(page, 'signed-out');
    await until(page, 'public', 'profile');
    assert.deepEqual(leaked, []);
    assert.deepEqual(errors, []);
  } finally {
    site.stop(true);
    api.stop(true);
    await browser.close();
  }
}
