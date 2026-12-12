import { expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { appleImplementations, implementationFor, moduleInterfaces } from '../../../js/bake/src/typescript.mjs';

const pkg = resolve(import.meta.dir, '..');

// An app whose installed @exact/push interface is `version`, carrying this checkout's implementations.
function appWith(root, version) {
  const app = join(root, version), installed = join(app, 'node_modules/@exact/push');
  mkdirSync(installed, { recursive: true });
  for (const part of ['package.json', 'exact.json', 'apple', 'android']) cpSync(join(pkg, part), join(installed, part), { recursive: true });
  const iface = JSON.parse(readFileSync(join(pkg, 'exact.json'), 'utf8'));
  if (version === '1.0.0') delete iface.shapes.ApplePushSubscription.environment;
  const manifest = JSON.parse(readFileSync(join(pkg, 'package.json'), 'utf8'));
  writeFileSync(join(installed, 'exact.json'), JSON.stringify({ ...iface, version }));
  writeFileSync(join(installed, 'package.json'), JSON.stringify({ ...manifest, version }));
  return app;
}

// The Apple implementation answers `environment`, which a 1.0.0 decoder refuses as outside the shape.
test('the Apple push implementation binds to @exact/push 1.1 and is refused against 1.0.0', () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-push-binding-'));
  try {
    const current = appWith(root, '1.1.0'), old = appWith(root, '1.0.0');
    for (const target of ['ios', 'macos']) {
      expect(appleImplementations(current, target, { push: '@exact/push' }).map(i => i.className)).toEqual(['PushModule']);
      expect(() => appleImplementations(old, target, { push: '@exact/push' })).toThrow(
        'bake-implementation-mismatch: @exact/push/apple implements @exact/push@^1.1, and the installed @exact/push is 1.0.0');
    }
    // Android's subscription did not change, so its implementation still binds to 1.0.0.
    const oldInterface = moduleInterfaces(old).find(i => i.name === '@exact/push');
    expect(implementationFor(old, oldInterface, 'android')?.json.platform).toBe('android');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
