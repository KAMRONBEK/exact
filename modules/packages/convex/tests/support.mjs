// What the browser tests of `@exact/convex` share: the guide's sign-in app, and the sync protocol of a
// deployment. SDK_MATRIX is a directory with `convex` in its node_modules.
import { expect } from 'bun:test';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { webPublisher } from '../../../../web/tests/support/browser.mjs';

const guide = readFileSync(join(import.meta.dir, '../../../../docs/site/pages/typescript.md'), 'utf8');
const between = (text, from, to) => {
  const start = text.indexOf(from);
  if (start < 0) throw Error('The guide has no ' + from);
  return text.slice(start + from.length, text.indexOf(to, start + from.length));
};
const section = heading => between(guide, `\n### ${heading}\n`, '\n### ');
export const blocks = (heading, name) => section(heading).split('```' + name + '\n').slice(1).map(text => text.split('```\n')[0]);

const API = `import { anyApi, type FunctionReference as F } from "convex/server"
type Tokens = { accessToken: string; refreshToken: string }
type SignIn = { status: "complete"; tokens: Tokens } | { status: "error"; userError: { error: string } }
export const api = anyApi as unknown as {
  auth: {
    signInWithUsernamePassword: F<"mutation", "public", { username: string; password: string }, SignIn>
    refreshSession: F<"mutation", "public", { refreshToken: string }, { kind: "rotated"; tokens: Tokens } | { kind: "noSession" }>
    signOut: F<"mutation", "public", { refreshToken: string }, null>
  }
  messages: { list: F<"query", "public", { channel: string }, string[]> }
}
`;

export const swap = (text, from, to) => { if (!text.includes(from)) throw Error('The guide has no ' + from); return text.replace(from, to); };

/** An unsigned token that `play.access` knows. */
export function access(play, user, claims = {}) {
  const iat = Math.floor(Date.now() / 1000), part = value => Buffer.from(JSON.stringify(value)).toString('base64url');
  const token = [part({ alg: 'none' }), part({ sub: user, iat, exp: iat + play.life, n: ++play.serial, ...claims }), 'SIGNATURE'].join('.');
  play.access.set(token, user);
  return token;
}

const stamp = n => { const bytes = Buffer.alloc(8); bytes.writeBigUInt64LE(BigInt(n)); return bytes.toString('base64'); };
function transition(socket, change) {
  const { data } = socket, wire = v => ({ ...v, ts: stamp(v.ts) }), startVersion = wire(data.version);
  data.version = { ...data.version, ...change, ts: data.version.ts + 1 };
  const modifications = !data.user ? [] : [...data.queries].map(queryId =>
    ({ type: 'QueryUpdated', queryId, value: ['for ' + data.user], logLines: [], journal: null }));
  socket.send(JSON.stringify({ type: 'Transition', startVersion, endVersion: wire(data.version), modifications }));
}
export function connect(request, server) {
  const data = { version: { querySet: 0, identity: 0, ts: 0 }, queries: new Set() };
  return server.upgrade(request, { data }) ? undefined : new Response(null, { status: 400 });
}
/** Plays the deployment. `play` has what it knows, and `mutate` runs a mutation. */
export async function message(play, socket, text, mutate) {
  const m = JSON.parse(text), { data } = socket;
  if (m.type === 'Authenticate') {
    data.user = play.access.get(m.value);
    transition(socket, { identity: m.baseVersion + 1 });
  } else if (m.type === 'ModifyQuerySet') {
    for (const { type, queryId } of m.modifications) type === 'Add' ? data.queries.add(queryId) : data.queries.delete(queryId);
    transition(socket, { querySet: m.newVersion });
  } else if (m.type === 'Mutation') {
    const result = await mutate(m.udfPath, m.args[0]);
    socket.send(JSON.stringify({ type: 'MutationResponse', requestId: m.requestId, success: true, result, ts: stamp(data.version.ts + 1), logLines: [] }));
    transition(socket, {});
  }
}

/** Publishes the guide's sign-in app to `site`. `files` has its `app.ts` and the modules beside it. */
export function publish(app, site, server, files) {
  const manifest = JSON.parse(blocks('Use Convex', 'json')[0]);
  manifest.dataActor.sources = ['messages', 'connection', 'account', 'resume', 'signIn', 'signOut'];
  // The buttons do what the guide's screen has no control for: a sign-in on top of another or during
  // a sign-out, a reset alone, and a sign-out during a restore or while nobody is signed in.
  // The texts say why a call failed.
  let contract = swap(blocks('Sign in to Convex', 'contract app.contract')[0], '    column gap=8 padding=16:\n',
    '    column gap=8 padding=16:\n      button "Enter again" press=again\n      button "Enter wrongly" press=wrongly\n      button "Start over" press=restart\n      button "Leave" press=exit\n      text resumedWhy\n      text enteredWhy\n      for row in list key=row:\n        text row\n');
  contract = swap(contract, '  action exit:\n', '  action again:\n    send entered = signIn("robin", "right")\n  action wrongly:\n    send entered = signIn("robin", "wrong")\n  action restart:\n    nav = reset(nav, path("home"))\n  action exit:\n');
  contract = swap(contract, '  action exit:\n', ['resumed', 'entered'].map(call =>
    `  derive ${call}Why = match failure(${call}) { case some(e) => e.message, case none => "" }\n`).join('') + '  action exit:\n');
  mkdirSync(join(app, 'convex/_generated'), { recursive: true });
  cpSync(join(process.env.SDK_MATRIX, 'node_modules/convex'), join(app, 'node_modules/convex'), { recursive: true });
  const written = {
    'app.json': JSON.stringify(manifest), 'app.contract': contract, 'convex/_generated/api.ts': API, ...files,
    'app.ts': swap(files['app.ts'], 'wss://happy-animal-123.convex.cloud', 'ws://127.0.0.1:' + server.port),
  };
  for (const [file, text] of Object.entries(written)) writeFileSync(join(app, file), text);
  const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site],
    { env: { ...process.env, CONVEX_URL: 'http://127.0.0.1:' + server.port } });
  expect(run.exitCode, run.stdout.toString() + run.stderr.toString()).toBe(0);
}
