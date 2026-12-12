// Named length resolution and CSS function token detection. `bun test ./host/web-js/regions.test.js`.
import { test, expect } from "bun:test";
import { cssNames, hasCssFunction } from "./regions.js";

test("named lengths replace whole CSS identifiers throughout math", () => {
  const names = { '-exact-body': '1rem', '-apple-system-body': '1rem', '-exact-hairline': 'var(--exact-hairline, 1px)' };
  expect(cssNames('clamp(12px, calc(-EXACT-body + max(-apple-system-body, 1px)), 40px)', names))
    .toBe('clamp(12px, calc(1rem + max(1rem, 1px)), 40px)');
  expect(cssNames('min(-exact-\\62 ody, 14px)', names)).toBe('min(1rem, 14px)');
  expect(cssNames('calc(-exact-hairline + var(--exact-layout-margins-inset-left, 8px))', names))
    .toBe('calc(var(--exact-hairline, 1px) + var(--exact-layout-margins-inset-left, 8px))');
  for (const value of ['"-exact-body"', "'-exact-body'", 'url(-exact-body)', 'url("-exact-body")',
    '/* -exact-body */ 16px', '--exact-body', 'x-exact-body', '-exact-body-extra', '1-exact-body',
    '#-exact-body', '@-exact-body', '-exact-body()', 'var(--exact-body)', '-exact-unknown', 'constructor']) {
    expect(cssNames(value, names)).toBe(value);
  }
});

test("hasCssFunction detects functions decoded and ignores strings, comments and urls", () => {
  expect(hasCssFunction('calc(1px + env(safe-area-inset-left))', 'env')).toBe(true);
  expect(hasCssFunction('e\\6e v(safe-area-inset-left)', 'env')).toBe(true);
  expect(hasCssFunction('"env(safe-area-inset-left)"', 'env')).toBe(false);
  expect(hasCssFunction('/* env(safe-area-inset-left) */ 16px', 'env')).toBe(false);
  expect(hasCssFunction('url(env(x))', 'env')).toBe(false);
});
