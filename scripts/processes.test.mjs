import { test } from 'bun:test';
import assert from 'node:assert/strict';
import { processCommands } from './processes.mjs';

test('processCommands raises maxBuffer above 1 MiB, parses pid/command rows, and fails on ps errors', () => {
  let seen;
  const rows = processCommands({
    spawn(cmd, args, opts) {
      seen = { cmd, args, opts };
      return { status: 0, stdout: '  42 /usr/bin/bun run app\n1007 /path/with spaces --flag=1\n\n' };
    },
  });
  assert.equal(seen.cmd, 'ps');
  assert.deepEqual(seen.args, ['-axo', 'pid=,command=']);
  assert.equal(seen.opts.encoding, 'utf8');
  assert.ok(seen.opts.maxBuffer >= (64 << 20));
  assert.deepEqual(rows, [
    { pid: 42, command: '/usr/bin/bun run app', line: '  42 /usr/bin/bun run app' },
    { pid: 1007, command: '/path/with spaces --flag=1', line: '1007 /path/with spaces --flag=1' },
  ]);

  assert.throws(() => processCommands({
    spawn: () => ({ status: null, error: Object.assign(new Error('spawnSync ps ENOBUFS'), { code: 'ENOBUFS' }), stdout: '' }),
  }), /ENOBUFS/);
  assert.throws(() => processCommands({
    spawn: () => ({ status: 1, stderr: 'ps failed\n', stdout: '' }),
  }), /ps failed/);
});

test.skipIf(process.platform === 'win32')('processCommands lists the current process', () => {
  const rows = processCommands();
  assert.ok(rows.some(r => r.pid === process.pid));
});

// The app server's supervisor on Windows (QUEUE: "The Windows app-server job has run on no Windows machine"): the real
// kernel32 calls, a real job and real Bun processes, each server a small Bun script that writes its pids to a file.
const windows = process.platform === 'win32';

/** kernel32 as the tests read the job: what `processes.mjs` declares, read back independently. */
function kernel32() {
  const { dlopen } = import.meta.require('bun:ffi');
  return dlopen('kernel32.dll', {
    QueryInformationJobObject: { args: ['u64', 'i32', 'ptr', 'u32', 'ptr'], returns: 'i32' },
    GetLastError: { args: [], returns: 'u32' },
  }).symbols;
}

/** The pids in job `handle` (JobObjectBasicProcessIdList), sorted. */
function jobPids(handle) {
  const list = new Uint8Array(8 + 8 * 64);
  assert.equal(kernel32().QueryInformationJobObject(handle, 3, list, list.length, null), 1);
  const view = new DataView(list.buffer), n = view.getUint32(4, true);
  return Array.from({ length: n }, (_, i) => Number(view.getBigUint64(8 + 8 * i, true))).sort((a, b) => a - b);
}
const sorted = (pids) => [...pids].sort((a, b) => a - b);
/** Job `handle`'s members but the console hosts (`conhost.exe`) Windows starts in it: the supervisor runs with no
 * console (`detached`), so the server Bun starts gets a new console, whose host joins the job and counts in
 * `ActiveProcesses`, and exits with the last process attached to it. */
function jobMembers(handle) {
  const pids = jobPids(handle);
  const listed = Bun.spawnSync(['powershell.exe', '-NoProfile', '-NonInteractive', '-Command',
    `Get-CimInstance Win32_Process | Where-Object { @(${pids.join(',') || 0}) -contains $_.ProcessId -and $_.Name -eq 'conhost.exe' } | ForEach-Object { $_.ProcessId }`]);
  const hosts = new Set(listed.stdout.toString().split(/\s+/).filter(Boolean).map(Number));
  return { members: pids.filter((pid) => !hosts.has(pid)), hosts: [...hosts] };
}

/** Starts `processes.mjs supervise` as `scripts/app-server.mjs` does, with `script` as the server's source. */
async function supervised(script, { owner = 1, through = null } = {}) {
  const { mkdtempSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { randomUUID } = await import('node:crypto');
  const dir = mkdtempSync(join(tmpdir(), 'exact-job-'));
  const entry = join(dir, 'server.mjs');
  writeFileSync(entry, script);
  const token = randomUUID();
  const supervise = [process.execPath, join(import.meta.dir, 'processes.mjs'), 'supervise', String(owner), dir, token, process.execPath, entry, dir];
  const child = Bun.spawn(through ? [process.execPath, '-e', through, ...supervise] : supervise,
    { cwd: dir, detached: true, stdin: owner ? 'pipe' : 'ignore', stdout: 'pipe', stderr: 'inherit' });
  const reader = child.stdout.getReader();
  let text = '';
  const lines = [];
  const line = async () => {
    for (;;) {
      const at = text.indexOf('\n');
      if (at >= 0) { const one = text.slice(0, at); text = text.slice(at + 1); lines.push(one); return JSON.parse(one); }
      const { value, done } = await reader.read();
      if (done) return null;
      text += new TextDecoder().decode(value);
    }
  };
  return { child, dir, token, line, lines };
}

/** The pids a server script wrote to `pids` in its directory, once there are `n`. */
async function pids(dir, n, deadline = Date.now() + 15_000) {
  const { readFileSync } = await import('node:fs');
  for (;;) {
    let listed = [];
    try { listed = readFileSync(`${dir}/pids`, 'utf8').trim().split(/\s+/).filter(Boolean).map(Number); } catch {}
    if (listed.length >= n) return listed;
    if (Date.now() > deadline) throw new Error(`only ${listed.length} of ${n} pids`);
    await Bun.sleep(25);
  }
}

async function until(check, what, deadline = Date.now() + 15_000) {
  while (!check()) {
    if (Date.now() > deadline) throw new Error(`timed out: ${what}`);
    await Bun.sleep(25);
  }
}

// A server that starts a worker which starts a grandchild, each held alive, and writes the three pids.
const TREE = `
const { appendFileSync } = require('node:fs');
const [dir, role = 'server'] = process.argv.slice(2);
appendFileSync(dir + '/pids', process.pid + ' ');
// The grandchild is detached: libuv starts it outside Bun's own job (which allows breakaway), not outside the server's.
if (role !== 'grandchild') Bun.spawn([process.execPath, import.meta.path, dir, role === 'server' ? 'worker' : 'grandchild'], { stdio: ['ignore', 'ignore', 'inherit'], detached: role === 'worker' });
setInterval(() => {}, 1e6);
`;

test.skipIf(!windows)('Windows: the job is made as declared, holds a grandchild Bun\'s own job lets break away, and ends with its owner', async () => {
  const { alive, endJob, jobActive, jobHas, jobName, openJob, closeJob } = await import('./processes.mjs');
  const { child, dir, token, line } = await supervised(TREE);
  const started = await line();
  assert.deepEqual(started, { started: true, group: child.pid }, 'on Windows the group is the supervisor itself');
  const job = openJob(jobName(token));
  assert.ok(job, 'the job is open under its name');
  try {
    const [server, worker, grandchild] = await pids(dir, 3);
    // JOBOBJECT_EXTENDED_LIMIT_INFORMATION: 144 bytes on x64, LimitFlags at 16 with KILL_ON_JOB_CLOSE (0x2000).
    const k = kernel32();
    const limits = new Uint8Array(144);
    assert.equal(k.QueryInformationJobObject(job, 9, limits, 144, null), 1);
    assert.equal(new DataView(limits.buffer).getUint32(16, true), 0x2000);
    assert.equal(k.QueryInformationJobObject(job, 9, new Uint8Array(136), 136, null), 0, 'a shorter record is refused');
    assert.equal(k.GetLastError(), 24, 'ERROR_BAD_LENGTH');
    // JOBOBJECT_BASIC_ACCOUNTING_INFORMATION: 48 bytes, ActiveProcesses at 40: the supervisor, the three and the
    // server's console host.
    const { members, hosts } = jobMembers(job);
    assert.deepEqual(members, sorted([child.pid, server, worker, grandchild]));
    assert.equal(hosts.length, 1, 'one console host');
    const accounting = new Uint8Array(48);
    assert.equal(k.QueryInformationJobObject(job, 1, accounting, 48, null), 1);
    assert.equal(new DataView(accounting.buffer).getUint32(40, true), 5);
    assert.equal(jobActive(job), 5);
    for (const pid of [child.pid, server, worker, grandchild]) assert.ok(jobHas(job, pid), `${pid} is in the job`);
    assert.ok(!jobHas(job, process.pid), 'the test itself is not');
    // The owner's end (its pipe closed) ends every member.
    child.stdin.end();
    await child.exited;
    await until(() => jobActive(job) === 0, 'the job empties');
    for (const pid of [server, worker, grandchild]) assert.ok(!alive(pid), `${pid} ended`);
  } finally {
    try { endJob(job); } catch {}
    closeJob(job);
  }
}, 30_000);

test.skipIf(!windows)('Windows: a drive\'s server outlives a launcher that exits after starting its worker, and ends with the worker', async () => {
  const { alive, jobActive, jobName, openJob, closeJob } = await import('./processes.mjs');
  const LAUNCHER = `
const { appendFileSync } = require('node:fs');
const [dir, role = 'launcher'] = process.argv.slice(2);
appendFileSync(dir + '/pids', process.pid + ' ');
// Detached, so Bun's own job (closed, with KILL_ON_JOB_CLOSE, as the launcher exits) does not end the worker with it.
if (role === 'launcher') { Bun.spawn([process.execPath, import.meta.path, dir, 'worker'], { stdio: ['ignore', 'ignore', 'inherit'], detached: true }).unref(); setTimeout(() => process.exit(0), 200); }
else setTimeout(() => process.exit(0), 1500);
`;
  const { child, dir, token, line } = await supervised(LAUNCHER, { owner: 0 });
  assert.equal((await line()).started, true);
  const job = openJob(jobName(token));
  try {
    const [launcher, worker] = await pids(dir, 2);
    await until(() => !alive(launcher), 'the launcher exits');
    assert.deepEqual(await line(), { exitCode: 0, signalCode: null }, 'the server\'s own exit is reported');
    assert.ok(alive(worker) && child.exitCode === null, 'the supervisor waits for the worker');
    // The launcher's console host exits a moment after it: read until it has (a host that ends between the two
    // readings in `jobMembers` is counted as a member).
    const want = sorted([child.pid, worker]);
    await until(() => JSON.stringify(jobMembers(job).members) === JSON.stringify(want), `the job holds ${want}`, Date.now() + 1000);
    await child.exited;
    assert.ok(!alive(worker));
    assert.equal(jobActive(job), 0);
  } finally { closeJob(job); }
}, 30_000);

test.skipIf(!windows)('Windows: ending the job stops a launcher that keeps respawning workers, and one started during the end', async () => {
  const { alive, endJob, jobActive, jobName, openJob, closeJob } = await import('./processes.mjs');
  const RESPAWN = `
const { appendFileSync } = require('node:fs');
const [dir, role = 'launcher'] = process.argv.slice(2);
appendFileSync(dir + '/pids', process.pid + ' ');
if (role === 'launcher') setInterval(() => Bun.spawn([process.execPath, import.meta.path, dir, 'worker'], { stdio: ['ignore', 'ignore', 'inherit'] }), 20);
else setInterval(() => {}, 1e6);
`;
  const { child, dir, token, line } = await supervised(RESPAWN);
  assert.equal((await line()).started, true);
  const job = openJob(jobName(token));
  try {
    await pids(dir, 6);
    const before = jobActive(job);
    assert.ok(before >= 6, `${before} members`);
    // What `app-server.mjs` signalGroup does: one TerminateJobObject, which a process created during it cannot escape.
    endJob(job);
    await child.exited;
    await until(() => jobActive(job) === 0, 'the job empties');
    await Bun.sleep(200);
    const all = await pids(dir, 1);
    assert.deepEqual(all.filter(alive), [], `none of ${all.length} processes survive`);
  } finally { closeJob(job); }
}, 30_000);

test.skipIf(!windows)('Windows: a test server ends when its owner is killed', async () => {
  const { alive, jobActive, jobName, openJob, closeJob } = await import('./processes.mjs');
  // The owner: a Bun process holding the supervisor's stdin, as `scripts/app-server.mjs` does, then killed outright.
  const OWNER = `
const child = Bun.spawn(process.argv.slice(1), { detached: true, stdin: 'pipe', stdout: 'inherit', stderr: 'inherit' });
setInterval(() => {}, 1e6);
`;
  const { child: owner, dir, token, line } = await supervised(TREE, { through: OWNER });
  assert.equal((await line()).started, true);
  const job = openJob(jobName(token));
  try {
    const members = await pids(dir, 3);
    const supervisor = jobMembers(job).members.filter((pid) => !members.includes(pid));
    assert.equal(supervisor.length, 1, `the supervisor and the server's three: ${jobPids(job)} against ${members}`);
    owner.kill('SIGKILL');
    await owner.exited;
    const ended = Date.now();
    await until(() => jobActive(job) === 0, 'the job empties after its owner died');
    console.error(`owner killed: the job emptied in ${Date.now() - ended} ms`);
    assert.deepEqual(members.filter(alive), []);
  } finally { closeJob(job); }
}, 30_000);
