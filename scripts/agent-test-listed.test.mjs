// Authored `tap listed <state> "<key>" [kind <kind>] [<choice>]` (#2454):
// unit checks on `listedEntry` plus end-to-end driver execution against a real
// `@exact/global-shortcuts` app manifest compiled through `contract tests`.
import { beforeAll, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { listedEntry } from './agent-test.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));

beforeAll(() => {
  const built = spawnSync('cargo', ['build', '-q', '-p', 'contract', '--bin', 'contract'], {
    cwd: root,
    encoding: 'utf8',
  });
  if (built.status !== 0) throw new Error(`building contract failed:\n${built.stderr}`);
}, 600_000);

test('listedEntry resolves runtime ref by keyField, disambiguates kind, and reports live keys on miss', () => {
  const state = {
    globalShortcuts: [{ id: 'capture', keys: 'Meta+Shift+2', registered: true, ref: 7 }],
    backgroundSync: [
      { tag: 'upload', kind: 'sync', ref: 11 },
      { tag: 'upload', kind: 'periodicsync', ref: 12 },
    ],
    alarms: [{ tag: 'wake', ref: 15 }],
  };
  expect(listedEntry(state, { state: 'globalShortcuts', key: 'capture', keyField: 'id' })).toEqual({ ref: 7 });
  expect(listedEntry(state, { state: 'alarms', key: 'wake', keyField: 'tag' })).toEqual({ ref: 15 });
  expect(listedEntry(state, { state: 'backgroundSync', key: 'upload', kind: 'periodicsync', keyField: 'tag' })).toEqual({ ref: 12 });

  const ambiguous = listedEntry(state, { state: 'backgroundSync', key: 'upload', keyField: 'tag' });
  expect(ambiguous.message).toContain('2 entries match');
  expect(ambiguous.message).toContain('kind sync');

  const missing = listedEntry(state, { state: 'globalShortcuts', key: 'other', keyField: 'id' });
  expect(missing.message).toContain('no matching entry');
  expect(missing.message).toContain('"capture"');

  const noList = listedEntry({}, { state: 'globalShortcuts', key: 'capture', keyField: 'id' });
  expect(noList.message).toContain('no "globalShortcuts" list');
});

test('authored tap listed compiles with @exact/global-shortcuts and drives @ref with optional down/up choices', () => {
  mkdirSync(join(root, 'target'), { recursive: true });
  const dir = mkdtempSync(join(root, 'target/listed-step-test-'));
  const file = join(dir, 'app.test.contract');
  const script = join(dir, 'check.mjs');
  try {
    mkdirSync(join(dir, 'node_modules/@exact'), { recursive: true });
    symlinkSync(resolve(root, 'packages/global-shortcuts'), join(dir, 'node_modules/@exact/global-shortcuts'));
    writeFileSync(join(dir, 'package.json'), JSON.stringify({
      name: 'listed-step-fixture',
      dependencies: { '@exact/global-shortcuts': 'file:./node_modules/@exact/global-shortcuts' },
    }));
    writeFileSync(join(dir, 'app.contract'), `use globalShortcut, globalshortcut, globalshortcutup, GlobalShortcut, GlobalShortcutEvent from "@exact/global-shortcuts"

component App
  state presses = 0
  state lifts = 0
  resource sc = globalShortcut(id="capture", keys="Meta+Shift+2") as shape GlobalShortcut
  action onPress(id: string, ev: GlobalShortcutEvent)
    presses = presses + 1
  action onRelease(id: string, ev: GlobalShortcutEvent)
    lifts = lifts + 1
  view
    column globalshortcut=onPress globalshortcutup=onRelease
      text "ok"
`);
    writeFileSync(file, `test "press and release shortcut"
  tap listed globalShortcuts "capture"
  expect state presses == 1
  expect state lifts == 1
  tap listed globalShortcuts "capture" down
  expect state presses == 2
  expect state lifts == 1
  tap listed globalShortcuts "capture" up
  expect state lifts == 2
test "missing shortcut fails cleanly"
  tap listed globalShortcuts "nope"
`);
    writeFileSync(script, `
      import assert from 'node:assert/strict';
      import { mock } from 'bun:test';
      import * as agent from ${JSON.stringify(fileURLToPath(new URL('./agent.mjs', import.meta.url)))};
      let sessionInput;
      mock.module(${JSON.stringify(fileURLToPath(new URL('./agent.mjs', import.meta.url)))}, () => ({
        ...agent,
        open: async () => {
          let presses = 0, lifts = 0;
          const s = {
            host: 'macos', now: 0,
            state: async () => ({
              globalShortcuts: [{ id: 'capture', keys: 'Meta+Shift+2', registered: true, ref: 42 }],
              slots: { presses, lifts },
              mutationRequests: 0,
            }),
            op: async (req) => {
              if (req.op === 'state') return s.state();
              if (req.op === 'tap' && req.ticket === 42) {
                if (req.choice === 'down') presses += 1;
                else if (req.choice === 'up') lifts += 1;
                else { presses += 1; lifts += 1; }
                return { ref: 42, delivery: 'substituted' };
              }
              return { clock: 0, lines: [] };
            },
            clock: async () => ({ settled: true }),
            landed: (r) => ({ ...r, delivery: 'substituted' }),
            declaration: async () => null,
            logs: async () => ({ lines: [] }),
            close: async () => {},
          };
          Object.assign(s, sessionInput(s, { carrier: {}, host: 'macos', timing: 'agent' }));
          return s;
        },
      }));
      const { runTests } = await import(${JSON.stringify(fileURLToPath(new URL('./agent-test.mjs', import.meta.url)))});
      ({ sessionInput } = await import(${JSON.stringify(fileURLToPath(new URL('./agent-input.mjs', import.meta.url)))}));
      const r = await runTests({ host: 'macos', app: ${JSON.stringify(dir)}, file: ${JSON.stringify(file)}, url: 'https://fixture.test/' });
      assert.equal(r.passed, 1, JSON.stringify(r));
      assert.equal(r.failed, 1, JSON.stringify(r));
      assert.match(r.results[1].failures.join(' '), /no matching entry.*"capture"/);
    `);
    const ran = spawnSync(process.execPath, [script], { cwd: root, encoding: 'utf8' });
    expect(ran.status, ran.stderr + ran.stdout).toBe(0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}, 60_000);
