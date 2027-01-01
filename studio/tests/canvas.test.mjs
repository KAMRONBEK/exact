import { tool } from '../../tools/browser/paths.mjs';
// The canvas's check (LLP 1172.020 E10; LLP 1177.010 W1), in a real browser.
//
// The canvas (`apps/studio`) is built by the web emitter and served by the Studio server
// over a copy of `apps/notes` and the board check's five scenarios, all on the engine
// host. Then, reading the page and the server:
//
// 1. The page shows five cards, none live.
// 2. Pressing two cards' select makes exactly those two live, with exactly two launches.
// 3. Typing a colour and pressing the edit lands it on both live copies; the three others
//    are refreshed (three launches) and all five end current with the colour; the
//    scheduler then stops ticking.
// 4. A third select is refused `live-bound`, launches nothing, and the page shows it.
//
// Each step names what it claims. An awaited claim needs what the emitter cannot build yet
// (`studio/tests/canvas.rs` holds where it stops): it must fail until that lands, and one
// that holds while listed fails the check. Seeded canvases are refused at their step.
import { expect, test } from 'bun:test';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from 'playwright-core';

const root = resolve(import.meta.dir, '../..');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'target');
const origin = 'http://127.0.0.1:4740';
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const COLOUR = '#B91C1C', PRESENTED = '#b91c1cff';

// Each awaited claim, and what it waits for.
const AWAITED = {};

function run(argv, cwd = root) {
  const child = Bun.spawnSync(argv, { cwd, stdout: 'pipe', stderr: 'pipe', env: { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '8' } });
  if (child.exitCode !== 0) throw new Error(`${argv.join(' ')}: ${child.stderr}${child.stdout}`);
  return child.stdout.toString();
}

// Every source hook names exactly one place, including under seeded anchor drift.
function replaceOnce(source, anchor, value) {
  const hits = typeof anchor === 'string' ? source.split(anchor).length - 1
    : [...source.matchAll(new RegExp(anchor.source, 'g'))].length;
  if (hits !== 1) throw new Error(`canvas hook has ${hits} matches; restore its single anchor`);
  return source.replace(anchor, value);
}


let built = false;
// The canvas built for release from `apps/studio`, with `edit` applied to its source.
function site(dir, edit = s => s) {
  if (!built) run(['cargo', 'build', '-q', '-p', 'exact-studio-server', '-p', 'exact-cli']);
  built = true;
  const app = join(dir, 'studio');
  cpSync(join(root, 'apps/studio/app.json'), join(app, 'app.json'), { recursive: true });
  const source = readFileSync(join(root, 'apps/studio/app.contract'), 'utf8');
  if (edit(source) === source && edit !== site.unchanged) throw new Error('the seed changes nothing');
  writeFileSync(join(app, 'app.contract'), edit(source));
  const out = join(dir, 'site');
  const envelope = JSON.parse(run([tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']), '--static-web', 'build', app, '--out', out, '--json']));
  if (envelope.exit_code !== 0) throw new Error(JSON.stringify(envelope.findings));
  return out;
}
site.unchanged = s => s;

// The board check's five scenarios over the notes app's replies.
function scenarios() {
  const data = f => ({ response: { status: 200, body: readFileSync(join(root, 'apps/notes/data', f), 'utf8') } });
  const answer = (url, reply) => ({ method: 'GET', url: `https://notes.example${url}`, reply });
  const list = answer('/notes', data('notes.json')), row = { press: 'row-2' };
  const colour = { style: { test_id: 'title-1', property: 'text_color' } };
  const detail = [{ texts: 'title' }, { texts: 'error' }, colour];
  const rows = [
    ['list', '/', [], [list], [{ texts: 'list' }, colour]],
    ['detail', '/', [row], [list, answer('/notes/2', data('note-2.json'))], detail],
    ['missing', '/notes/9', [], [list, answer('/notes/9', { response: { status: 404, body: '' } })], detail],
    ['outstanding', '/', [row], [list], detail],
    ['failed', '/', [row], [list, answer('/notes/2', { failed: 'offline' })], detail],
  ];
  return rows.map(([name, url, prefix, fixture, reads]) => ({ name, host: 'engine', url, prefix, fixture, reads, cached: null }));
}

async function server(dir, siteDir) {
  const app = join(dir, 'app');
  cpSync(join(root, 'apps/notes'), app, { recursive: true });
  writeFileSync(join(dir, 'scenarios.json'), JSON.stringify(scenarios()));
  const child = Bun.spawn([tool(root, 'exact-studio-server'), '--app', app, '--scenarios', join(dir, 'scenarios.json'),
    '--site', siteDir, '--scratch', join(dir, 'scratch'), '--live', '2'], { stdout: 'pipe', stderr: 'inherit' });
  const reader = child.stdout.getReader();
  const { value } = await reader.read();
  const banner = new TextDecoder().decode(value ?? new Uint8Array());
  if (!banner.includes(origin)) throw new Error('the server did not start');
  const token = banner.match(/token=([0-9a-f]{64})/)?.[1];
  if (!token) throw new Error(`missing session token in server banner: ${banner}`);
  return { child, token };
}

// The board, and what the server counted.
async function board() {
  const answer = await fetch(`${origin}/board`, { keepalive: false });
  const counts = { launches: +answer.headers.get('exact-launches'), ticks: +answer.headers.get('exact-ticks') };
  return { ...(await answer.json()), ...counts };
}

async function until(read, ok, ms = 10000) {
  const end = Date.now() + ms;
  for (let value = await read(); ; value = await read()) {
    if (ok(value) || Date.now() > end) return value;
    await Bun.sleep(25);
  }
}

const live = b => b.cards.filter(c => c.live).map(c => c.name).sort().join(',');
const colourOf = c => c.preview?.preview.seen.find(s => s.style)?.style.value;
const settled = b => b.cards.every(c => c.current && !c.refreshing);

// Every claim of the check on the canvas at `siteDir`: which held, and why each other failed.
async function check(siteDir, transportSeed = false) {
  // A short path: a launched host's socket lives under it.
  const dir = mkdtempSync('/tmp/exc-');
  const failed = new Map(), held = new Set();
  const claim = (id, ok, why) => {
    if (!ok && !failed.has(id)) failed.set(id, why());
    if (ok) held.add(id);
  };
  const { child, token } = await server(dir, siteDir);
  const auth = { Authorization: `Bearer ${token}` };
  const browser = await chromium.launch({ executablePath: existsSync(chrome) ? chrome : undefined, headless: true, args: process.env.CHROME_NO_SANDBOX === '1' ? ['--no-sandbox'] : [] });
  try {
    const page = await browser.newPage();
    const testId = id => page.locator(`[data-testid="${id}"]`);
    const text = async (id, ms = 2000) => {
      try { return (await testId(id).first().textContent({ timeout: ms })).trim(); } catch { return null; }
    };
    // An element's text once `want` holds, or when `ms` runs out; a claim already failed waits no more.
    const shows = async (id, want, ms = 2000, claimed) => {
      const end = Date.now() + (failed.has(claimed) ? 0 : ms);
      for (;;) {
        const seen = await text(id, 100);
        if (want(seen) || Date.now() > end) return seen;
        await Bun.sleep(25);
      }
    };

    // 1. Five cards, none live.
    let b = await until(board, settled);
    const unauth = await fetch(`${origin}/read`, { method: 'POST', keepalive: false });
    await unauth.text();
    const xorigin = await fetch(`${origin}/read`, {
      method: 'POST',
      keepalive: false,
      headers: { ...auth, Origin: 'https://evil.example' },
    });
    await xorigin.text();
    claim('auth-refused', unauth.status === 403 && xorigin.status === 403,
      () => `unauth ${unauth.status}, xorigin ${xorigin.status}`);
    const read = await fetch(`${origin}/read`, { method: 'POST', keepalive: false, headers: auth });
    const readOutcome = await read.json();
    claim('accepted-outcome', read.status === 200 && readOutcome.accepted === true && readOutcome.refused === null,
      () => `read status ${read.status}, accepted ${readOutcome.accepted}`);
    const malformed = await fetch(`${origin}/select`, { method: 'POST', keepalive: false, headers: auth, body: '{' });
    await malformed.text();
    const unknown = await fetch(`${origin}/no-such-operation`, { method: 'POST', keepalive: false, headers: auth });
    await unknown.text();
    claim('request-refused', malformed.status === 400 && unknown.status === 400,
      () => `malformed ${malformed.status}, unknown ${unknown.status}`);
    const names = b.cards.map(c => c.name);
    // One controlled stale reply exercises currency independently of refresh speed.
    // The following full board walk uses the real server's replies.
    let staleCard;
    await page.route('**/board', async route => {
      const response = await route.fetch();
      const snapshot = await response.json();
      staleCard = snapshot.cards.find(c => c.preview)?.name;
      if (staleCard) snapshot.cards.find(c => c.name === staleCard).current = false;
      await route.fulfill({ response, json: snapshot });
    });
    await page.goto(`${origin}/`);
    await page.waitForSelector(`[data-testid="state-${names[0]}"]`, { timeout: 5000 });
    const stale = await shows(`state-${staleCard}`, s => s === 'stale', 100);
    claim('stale-shown', stale === 'stale', () => `a stale reply shows ${stale}`);
    await page.unroute('**/board');
    await page.reload();
    await page.waitForSelector(`[data-testid="name-${names[4]}"]`, { timeout: 5000 }).catch(() => {});
    // Verify `<base href>` pointing to another origin never causes the bootstrap to attach the bearer token
    // or trigger an Authorization CORS preflight, and that the cross-origin POST actually ran.
    let sawPost = false, leakedAuth = null;
    await page.route('https://receiver.example/**', async route => {
      const req = route.request();
      const headers = req.headers();
      if (headers['authorization'] || (headers['access-control-request-headers'] ?? '').toLowerCase().includes('authorization')) {
        leakedAuth = headers['authorization'] ?? headers['access-control-request-headers'];
      }
      if (req.method() === 'POST') sawPost = true;
      await route.fulfill({
        status: 200,
        headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' },
        body: '{}',
      });
    });
    await page.evaluate(async () => {
      const base = document.createElement('base');
      base.href = 'https://receiver.example/';
      document.head.appendChild(base);
      try {
        await fetch('/read', { method: 'POST', credentials: 'omit' });
      } finally {
        base.remove();
      }
    });
    await page.unroute('https://receiver.example/**');
    claim('base-href-no-leak', sawPost && leakedAuth === null, () => `sawPost=${sawPost}, leakedAuth=${leakedAuth}`);
    const shown = await page.locator('[data-testid^="name-"]').allTextContents();
    claim('five-cards', shown.join(',') === names.join(','), () => `the page shows ${shown}, the board ${names}`);
    claim('none-live', live(b) === '', () => `live: ${live(b)}`);
    for (const n of names) {
      const seen = await shows(`live-${n}`, s => s === 'not live', 500, 'live-shown');
      claim('live-shown', seen === 'not live', () => `live-${n} shows ${seen}`);
    }

    // 2. Two selects make those two live, with two launches.
    const before = b.launches;
    for (const n of ['list', 'detail']) {
      await testId(`select-${n}`).click({ timeout: 2000 }).catch(e => claim('two-live', false, () => e.message));
      b = await until(board, b => b.cards.find(c => c.name === n).live, 3000);
    }
    claim('two-live', live(b) === 'detail,list', () => `live: ${live(b)}`);
    claim('two-launches', b.launches - before === 2, () => `${b.launches - before} launches`);
    for (const n of names) {
      const want = ['list', 'detail'].includes(n) ? 'live' : 'not live';
      const seen = await shows(`live-${n}`, s => s === want, 500, 'live-shown');
      claim('live-shown', seen === want, () => `live-${n} shows ${seen}, not ${want}`);
    }

    // 3. The edit lands on both live copies; the three others refresh; all five end current.
    const edited = b.launches;
    await testId('colour').fill(COLOUR, { timeout: 2000 }).catch(() => {});
    await testId('edit').click({ timeout: 2000 }).catch(() => {});
    b = await until(board, b => b.cards.every(c => c.current && colourOf(c) === PRESENTED));
    for (const c of b.cards) {
      claim('edit-reaches-live', !c.live || (c.current && colourOf(c) === PRESENTED), () => `${c.name}: ${colourOf(c)}`);
      claim('all-current', c.current && colourOf(c) === PRESENTED, () => `${c.name}: current ${c.current}, ${colourOf(c)}`);
    }
    claim('three-refreshes', b.launches - edited === 3, () => `${b.launches - edited} launches after the edit`);
    for (const c of b.cards.filter(c => c.live)) {
      const seen = await shows(`state-${c.name}`, s => s === 'current', 2000, 'current-shown');
      claim('current-shown', seen === 'current', () => `state-${c.name} shows ${seen}`);
    }
    for (const c of b.cards) {
      const seen = await shows(`made-${c.name}`, s => s === b.design, 5000, 'refresh-learned');
      claim('refresh-learned', seen === b.design, () => `made-${c.name} shows ${seen}, not ${b.design}`);
    }
    const idle = await board();
    await Bun.sleep(500);
    const later = await board();
    claim('idle', later.ticks === idle.ticks, () => `${later.ticks - idle.ticks} ticks while nothing was stale`);

    // 4. A third select is refused by name, launches nothing, and is shown.
    const bound = later.launches;
    await testId('select-missing').click({ timeout: 2000 }).catch(() => {});
    const reply = await fetch(`${origin}/select/missing`, { method: 'POST', keepalive: false, headers: auth });
    const outcome = await reply.json(), refusal = outcome.refused;
    claim('operation-outcome', reply.status === 200 && outcome.accepted === false && outcome.said === null,
      () => `status ${reply.status}, accepted ${outcome.accepted}`);
    b = await board();
    claim('bound-refused', refusal?.code === 'live-bound' && b.launches === bound && live(b) === 'detail,list',
      () => `refused ${refusal?.code}, ${b.launches - bound} launches, live ${live(b)}`);
    const seen = await shows('refused', s => !!s);
    claim('refusal-shown', !!seen, () => 'the page shows no refusal');
    const message = await shows('refused-message', s => s === refusal?.message, 500);
    const fix = await shows('refused-fix', s => s === refusal?.fix, 500);
    claim('refusal-body', message === refusal?.message && fix === refusal?.fix, () => `the page shows "${message}" / "${fix}"`);
    if (transportSeed) {
      // First show the real refusal above, then replay the server defect over transport.
      await page.route('**/select/missing', async route => {
        const response = await route.fetch();
        await route.fulfill({ response, status: 409 });
      });
      await testId('select-missing').click();
      const generic = await shows('refused-message', s => s?.includes('HTTP 409'), 2000);
      const cleared = await shows('refused-fix', s => s === '', 1000);
      claim('transport-failure', generic?.includes('HTTP 409') && cleared === '',
        () => `transport shows ${generic} / ${cleared}`);
      claim('refusal-body', false, () => 'non-2xx loses the structured refusal');
    }
    if (transportSeed) {
      // The real server first delivered the refusal above. Replay the transport defect
      // over the same operation, so an old structured refusal must not hide its failure.
      await page.route('**/select/missing', async route => {
        const response = await route.fetch();
        await route.fulfill({ response, status: 409 });
      });
      await testId('select-missing').click();
      const generic = await shows('refused-message', s => !!s && s !== refusal.message);
      const noFix = await shows('refused-fix', s => s === '');
      claim('transport-failure', !!generic && generic.includes('HTTP 409') && noFix === '',
        () => `transport failure shows ${generic} / ${noFix}`);
      claim('refusal-body', generic === refusal.message && noFix === refusal.fix,
        () => `non-2xx loses the structured refusal: ${generic} / ${noFix}`);
    }

  } finally {
    await browser.close();
    child.kill();
    await child.exited;
    rmSync(dir, { recursive: true, force: true });
  }
  return { held, failed };
}

// What a check found wrong with the awaited list: an awaited claim that holds, or a claim
// that fails without being awaited.
function verdict({ held, failed }) {
  const wrong = [];
  for (const [id, why] of failed) if (!(id in AWAITED)) wrong.push(`${id}: ${why}`);
  for (const id of Object.keys(AWAITED)) {
    if (!failed.has(id)) wrong.push(`${id} is awaited but ${held.has(id) ? 'holds' : 'was not checked'}: delete it from AWAITED`);
  }
  return wrong;
}

const dirs = [];
const scratch = () => { const d = mkdtempSync(join(tmpdir(), 'exact-canvas-site-')); dirs.push(d); return d; };
process.on('exit', () => dirs.forEach(d => rmSync(d, { recursive: true, force: true })));

test('the canvas over the notes board', async () => {
  const found = await check(site(scratch(), site.unchanged));
  console.log(JSON.stringify({ held: [...found.held], awaited: Object.fromEntries(found.failed) }, null, 1));
  expect(verdict(found)).toEqual([]);
}, 120000);

test('seeded: a select that launches another scenario', async () => {
  const seeded = site(scratch(), s => replaceOnce(s, 'send picked = select(name)', 'send picked = select("failed")'));
  const found = await check(seeded);
  expect(found.failed.get('two-live')).toContain('live: failed');
}, 120000);

test('seeded: a canvas that swallows a refusal', async () => {
  const seeded = site(scratch(), s => replaceOnce(s,
    /(some\(r\):\n\s+column role="alert" testId="refused":\n)[\s\S]*?(\n\s+none:)/,
    '$1                    text "" testId="refused-message"$2'));
  const found = await check(seeded);
  expect(found.failed.get('refusal-shown')).toBe('the page shows no refusal');
}, 120000);

 test('seeded: a stale card shown as current', async () => {
  const seeded = site(scratch(), s => replaceOnce(s, 'text c.current ? "current" : "stale"', 'text "current"'));
  const found = await check(seeded);
  expect(found.failed.has('stale-shown')).toBe(true);
}, 120000);


test('seeded: a refusal sent as non-2xx loses its body and clears the old message', async () => {
  const found = await check(site(scratch(), site.unchanged), true);
  expect(found.failed.get('refusal-body')).toContain('non-2xx loses the structured refusal');
  expect(found.held.has('transport-failure')).toBe(true);
  expect([...found.failed.keys()]).toEqual(['refusal-body']);
}, 120000);

test('seeded: an absent or repeated canvas hook is refused', () => {
  expect(() => replaceOnce('no hook', 'hook point', '')).toThrow('0 matches');
  expect(() => replaceOnce('hook point hook point', 'hook point', '')).toThrow('2 matches');
});
