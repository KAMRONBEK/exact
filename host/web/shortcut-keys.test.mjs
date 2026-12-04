// Issue #110: an aria-keyshortcuts chord whose key types no Latin character
// (Korean 2-Set's ㅠ on KeyB, Russian, Greek) is its physical key's (`code`),
// as web apps match; a Latin character is the key wherever it is (AZERTY,
// Dvorak, German's ö), so one chord fires, never two.
import { test, expect } from 'bun:test';
import { formatShortcut, resolveShortcuts, launchPlatform, placeReporter } from './navigation/environment.js';
import { glueDeclarations, hostFixtureFile, inputFixtureSource } from './tests/glue-fixture.mjs';
import { Script } from 'node:vm';

const inputScript = new Script(`${await inputFixtureSource()}\nexact.createInputHandlers({ root, views: new Map(), retiredViews: new WeakSet(), ready: () => true, inertAncestor: () => false, dispatch() {} });`, { filename: 'input-glue.js' });
// `shown`: the buttons have boxes; `marked`: each is a Back control's mark (navigation.js): `""` where its route's bar
// stands for it, `"suppressed"` where it has no Back. A chord given as `[chord, options]` sets them for its button alone,
// and `name` is what its click records in place of the chord.
function page(chords, { shown = true, marked = null, modals = [], ariaModals = [], activeElement = null, platform = 'MacIntel' } = {}) {
  const clicks = [], listeners = [];
  const buttons = chords.map(given => {
    const [chord, own] = Array.isArray(given) ? given : [given, {}], { shown: boxed = shown, marked: mark = marked, name = chord } = own;
    const attributes = { 'aria-keyshortcuts': chord, 'data-exact-bar-back': mark };
    return { isConnected: true, disabled: false, getClientRects: () => (boxed ? [{}] : []),
      hasAttribute: key => attributes[key] != null, getAttribute: key => attributes[key] ?? null, click() { clicks.push(name); } };
  });
  const querySelectorAll = selector => selector === 'button[aria-keyshortcuts]' ? buttons
    : selector === 'dialog:modal,:popover-open' ? modals
    : selector === '[aria-modal="true"]' ? ariaModals : [];
  const context = { exact: {},
    navigator: { platform },
    document: { querySelectorAll, addEventListener(kind, fn, capture) { if (kind === 'keydown' && capture) listeners.push(fn); },
      activeElement: activeElement ?? { closest: () => null },
      getElementById: id => (id === 'exact-snap' ? {} : null), styleSheets: [], documentElement: { dataset: {} } },
    getComputedStyle: el => ({ visibility: el?.visibility ?? 'visible' }),
    // What the input glue reads as it starts that no chord here touches: its sheets' observers, hover, looks.
    MutationObserver: class { observe() {} disconnect() {} takeRecords() { return []; } },
    queueMicrotask, Element: class {}, matchMedia: () => ({ matches: false, addEventListener() {} }),
    addEventListener() {}, removeEventListener() {},
    root: { querySelectorAll, addEventListener() {}, contains: () => true },
  };
  inputScript.runInNewContext(context);
  const key = (key, code, extra = {}) => {
    const e = { key, code, metaKey: true, ctrlKey: false, altKey: false, shiftKey: false, composedPath: () => [],
      preventDefault() { this.prevented = true; }, stopImmediatePropagation() {}, ...extra };
    for (const fn of listeners) fn(e);
    return e.prevented === true;
  };
  return { clicks, key, buttons };
}

test('a non-Latin key matches the chord its physical key names', () => {
  const p = page(['Meta+B', 'Meta+A', 'Meta+1', 'Meta+/', 'Meta+Shift+B', 'Meta+Shift+#']);
  expect([p.key('ㅠ', 'KeyB'), p.key('ф', 'KeyA'), p.key('ㅂ', 'Digit1'), p.key('ㅠ', 'Slash'),
    p.key('ㅠ', 'KeyB', { shiftKey: true }), p.key('№', 'Digit3', { shiftKey: true })]).toEqual([true, true, true, true, true, true]);
  expect(p.clicks).toEqual(['Meta+B', 'Meta+A', 'Meta+1', 'Meta+/', 'Meta+Shift+B', 'Meta+Shift+#']);
});

test('a Latin key is its own chord, never its physical key\'s, while Option/Alt matches outside fields', () => {
  const p = page(['Meta+A', 'Meta+Q', 'Meta+B', 'Meta+;', 'Meta+2', 'Alt+c']);
  // AZERTY's q on KeyA, Dvorak's b on KeyN, German's ö on Semicolon, AZERTY's é on Digit2 stay logical;
  // Option's ç on KeyC matches Alt+c outside text fields (#2773).
  expect([p.key('q', 'KeyA'), p.key('b', 'KeyN'), p.key('x', 'KeyB'), p.key('ö', 'Semicolon'), p.key('é', 'Digit2'),
    p.key('ç', 'KeyC', { metaKey: false, altKey: true })]).toEqual([true, true, false, false, false, true]);
  expect(p.clicks).toEqual(['Meta+Q', 'Meta+B', 'Alt+c']);
});

test('the fallback keeps the chord\'s modifiers and refuses keys it cannot name', () => {
  const p = page(['Meta+B', 'Control+B']);
  expect([p.key('ㅠ', 'KeyB', { shiftKey: true }), p.key('ㅠ', 'KeyB', { altKey: true }), p.key('ㅠ', 'KeyB', { metaKey: false }),
    p.key('ㅠ', 'IntlRo'), p.key('ㅠ', undefined), p.key(undefined, 'KeyB'), p.key('Process', 'KeyB')]).toEqual([false, false, false, false, false, false, false]);
  expect(p.key('ㅠ', 'KeyB', { metaKey: false, ctrlKey: true })).toBe(true);
  expect(p.clicks).toEqual(['Control+B']);
});

// LLP 1116.000 D4: a Back control the bar stands for is not shown, and its chord still presses it; a button that is
// not shown otherwise takes none.
test('a Back control the bar stands for keeps its chord', () => {
  const hidden = page(['Meta+['], { shown: false }), marked = page(['Meta+['], { shown: false, marked: '' });
  expect([hidden.key('[', 'BracketLeft'), hidden.clicks, marked.key('[', 'BracketLeft'), marked.clicks]).toEqual([false, [], true, ['Meta+[']]);
});

// A split's first detail has no Back (LLP 1116.004 D1): its control takes no chord, which a shown button with it keeps.
test('a suppressed Back control leaves its chord to a shown button', () => {
  const p = page([['Meta+[', { shown: false, marked: 'suppressed', name: 'back' }], 'Meta+[']);
  expect([p.key('[', 'BracketLeft'), p.clicks]).toEqual([true, ['Meta+[']]);
  const alone = page([['Meta+[', { shown: false, marked: 'suppressed', name: 'back' }]]);
  expect([alone.key('[', 'BracketLeft'), alone.clicks]).toEqual([false, []]);
});

test('the Wasm prop writer resolves a portable list when setting and updating it', () => {
  const source = hostFixtureFile(new URL('./wasm/views.js', import.meta.url), 'utf8');
  const write = new Script(glueDeclarations(source, ['applyProps']) + '\napplyProps');
  const element = { setAttribute(k, v) { this[k] = v; }, removeAttribute(k) { delete this[k]; } };
  const key = 'aria-keyshortcuts';
  for (const [nav, primary] of [[{ platform: 'iPad' }, 'Meta'], [{ userAgentData: { platform: 'Linux' } }, 'Control']]) {
    const apply = write.runInNewContext({ host: { inputReady: true }, HTMLIFrameElement: class {}, HTMLImageElement: class {}, HTMLMediaElement: class {},
      syncMedia() {}, syncMarkup() {}, resolveShortcuts: chords => resolveShortcuts(chords, nav) });
    apply(element, { [key]: 'Escape\u0085Mod+O' });
    expect(element[key]).toBe('Escape ' + primary + '+O');
    apply(element, { [key]: 'Control+Mod\uFEFFMod+P' });
    expect(element[key]).toBe(primary + '+P');
    apply(element, { [key]: 'Escape Mod+Hyper+K Mod+𐐀' });
    expect(element[key]).toBe('Escape');
    apply(element, { [key]: 'Control+Mod' });
    expect(element[key]).toBeUndefined();
    apply(element, { [key]: 'Control+S' });
    expect(element[key]).toBe('Control+S');
    apply(element, { [key]: '' });
    expect(element[key]).toBeUndefined();
  }
});

test('named keys, functions and modifier order use the reader’s notation', () => {
  for (const [chord, apple, windows] of [
    ['Meta+Shift+Alt+Control+ArrowUp', '⌃⌥⇧⌘↑', 'Windows logo key+Ctrl+Alt+Shift+Up arrow'],
    ['Mod+ß', '⌘ß', 'Ctrl+ß'], ['Mod+Insert', '⌘Insert', 'Ctrl+Insert'],
    ['PrintScreen', 'Print Screen', 'Print Screen'],
    ['Mod+Shift+PrintScreen', '⇧⌘Print Screen', 'Ctrl+Shift+Print Screen'], ['Mod+𐐀', '', ''],
    ['Mod+Enter', '⌘↩', 'Ctrl+Enter'], ['Space', 'Space', 'Spacebar'], ['Escape', '⎋', 'Esc'],
    ['Mod++', '⌘+', 'Ctrl+Plus sign'], ['F35', 'F35', 'F35'], ['F36', '', ''],
    ['Mod+Meta+O', '', ''], ['Mod+Control+O', '', ''], ['Hyper+O', '', ''], ['Mod+O Mod+P', '', ''],
  ]) {
    expect(formatShortcut(chord, { platform: 'MacIntel' })).toBe(apple);
    expect(formatShortcut(chord, { platform: 'Win32' })).toBe(windows);
    expect(formatShortcut(chord, {})).toBe('');
  }
  expect(formatShortcut('PrintScreen', { platform: 'Linux x86_64' })).toBe('Print');
  expect(formatShortcut('Mod+Shift+PrintScreen', { platform: 'Linux x86_64' })).toBe('Ctrl+Shift+Print');
});

test('an open modal dialog blocks background shortcuts even when focus is outside it, and hidden aria-modal is ignored', () => {
  const modal = { exactOpened: 1, matches: s => s === 'dialog:modal', contains: el => el === inside };
  const coveredSheet = { getClientRects: () => [{}], visibility: 'visible', contains: el => el === behind };
  const p = page([['Control+D', { name: 'behind' }], ['Control+S', { name: 'inside' }]], { modals: [modal], ariaModals: [coveredSheet] });
  const [behind, inside] = p.buttons;
  expect(p.key('d', 'KeyD', { metaKey: false, ctrlKey: true })).toBe(false);
  expect(p.key('s', 'KeyS', { metaKey: false, ctrlKey: true })).toBe(true);
  expect(p.clicks).toEqual(['inside']);

  const hiddenSheet = { getClientRects: () => [{}], visibility: 'hidden', contains: () => false };
  const visible = page([['Control+D', { name: 'page' }]], { ariaModals: [hiddenSheet] });
  expect(visible.key('d', 'KeyD', { metaKey: false, ctrlKey: true })).toBe(true);
  expect(visible.clicks).toEqual(['page']);
});

test('prefer platform overrides formatShortcut display notation without changing real keydown resolution', () => {
  // Explicit platform overrides formatShortcut notation across Apple, Windows, Linux, Android and headless.
  expect(formatShortcut('Mod+Shift+O', { platform: 'Linux x86_64' }, 'macos')).toBe('⇧⌘O');
  expect(formatShortcut('Mod+Shift+O', { platform: 'MacIntel' }, 'windows')).toBe('Ctrl+Shift+O');
  expect(formatShortcut('Mod+Shift+PrintScreen', { platform: 'MacIntel' }, 'linux')).toBe('Ctrl+Shift+Print');
  expect(formatShortcut('Mod+Shift+O', { platform: 'MacIntel' }, 'headless')).toBe('');
  // `web` keeps the browser reader's own keyboard notation.
  expect(formatShortcut('Mod+Shift+O', { platform: 'MacIntel' }, 'web')).toBe('⇧⌘O');
  expect(formatShortcut('Mod+Shift+O', { platform: 'Win32' }, 'web')).toBe('Ctrl+Shift+O');
  // Real keydown shortcut resolution stays on the running browser's navigator.
  expect(resolveShortcuts('Mod+S', { platform: 'Linux x86_64' })).toBe('Control+S');
  expect(resolveShortcuts('Mod+S', { platform: 'MacIntel' })).toBe('Meta+S');
  // `launchPlatform` only reads `?platform` under `?agent`, validates names, and carries into `placeReporter` for wasm.
  expect(launchPlatform(new URLSearchParams('platform=macos'))).toBeNull();
  expect(launchPlatform(new URLSearchParams('agent=1&platform=macos'))).toBe('macos');
  expect(() => launchPlatform(new URLSearchParams('agent=1&platform=solaris'))).toThrow(/unknown platform/);
  expect(placeReporter(new URLSearchParams('agent=1&platform=macos'))()).toBe(['en-US', 'UTC', '1', '', 'macos'].join('\0'));
  expect(placeReporter(new URLSearchParams('agent=1'))()).toBe(['en-US', 'UTC', '1', ''].join('\0'));
});

test('Shift+Digit0..9, Option/Alt, AltGr, arrow controls, repeats and popover layers follow #2773', () => {
  // Shift+Digit0..9 matches both Shift+1 and Meta+Shift+1 when Shift produces '!'.
  const digits = page(['Shift+1', 'Meta+Shift+1', 'Control+Shift+9']);
  expect(digits.key('!', 'Digit1', { metaKey: false, shiftKey: true })).toBe(true);
  expect(digits.key('!', 'Digit1', { metaKey: true, shiftKey: true })).toBe(true);
  expect(digits.key('(', 'Digit9', { metaKey: false, ctrlKey: true, shiftKey: true })).toBe(true);
  expect(digits.clicks).toEqual(['Shift+1', 'Meta+Shift+1', 'Control+Shift+9']);

  // Option dead keys / non-ASCII match outside fields and under Meta+Alt even in fields; plain Alt stays blocked in text inputs.
  const field = { matches: s => s.includes('textarea'), closest: () => null };
  const option = page(['Alt+e', 'Meta+Alt+k', 'Alt+ç'], { activeElement: field });
  expect(option.key('Dead', 'KeyE', { metaKey: false, altKey: true })).toBe(true);
  expect(option.key('˚', 'KeyK', { metaKey: true, altKey: true, composedPath: () => [field] })).toBe(true);
  expect(option.key('Dead', 'KeyE', { metaKey: false, altKey: true, composedPath: () => [field] })).toBe(false);
  expect(option.key('ç', 'KeyC', { metaKey: false, altKey: true, composedPath: () => [field] })).toBe(false);
  expect(option.key('ç', 'KeyC', { metaKey: false, altKey: true })).toBe(true);
  expect(option.clicks).toEqual(['Alt+e', 'Meta+Alt+k', 'Alt+ç']);

  // Windows/Linux AltGr (AltGraph or Control+Alt without Meta) stays with text fields; Control+Alt works outside fields.
  const win = page(['Control+Alt+q', 'Control+Alt+c'], { platform: 'Win32' });
  expect(win.key('@', 'KeyQ', { metaKey: false, ctrlKey: true, altKey: true, composedPath: () => [field], getModifierState: m => m === 'AltGraph' })).toBe(false);
  expect(win.key('c', 'KeyC', { metaKey: false, ctrlKey: true, altKey: true, composedPath: () => [field] })).toBe(false);
  expect(win.key('c', 'KeyC', { metaKey: false, ctrlKey: true, altKey: true })).toBe(true);
  expect(win.clicks).toEqual(['Control+Alt+c']);

  // Non-text inputs (checkbox, radio, range) do not block plain shortcuts; range/radio/select/menu protect Arrow/Home/End/Page keys.
  const checkbox = { matches: s => !s.includes(':not([type=checkbox i])') && s.includes('checkbox'), closest: () => null };
  const range = { matches: s => s.includes('input[type=range i]'), closest: () => null };
  const menuItem = { matches: () => false, closest: s => s.includes('[role=menu]') ? {} : null };
  const controls = page(['s', 'ArrowRight', 'Shift+ArrowRight', 'Meta+ArrowRight'], { activeElement: checkbox });
  expect(controls.key('s', 'KeyS', { metaKey: false, composedPath: () => [checkbox] })).toBe(true);
  expect(controls.key('ArrowRight', 'ArrowRight', { metaKey: false, composedPath: () => [range] })).toBe(false);
  expect(controls.key('ArrowRight', 'ArrowRight', { metaKey: false, shiftKey: true, composedPath: () => [range] })).toBe(false);
  expect(controls.key('ArrowRight', 'ArrowRight', { metaKey: true, composedPath: () => [range] })).toBe(true);
  expect(controls.key('ArrowRight', 'ArrowRight', { metaKey: false, composedPath: () => [menuItem] })).toBe(false);
  expect(controls.clicks).toEqual(['s', 'Meta+ArrowRight']);

  // Topmost open popover outranks earlier popovers and page; auto popover lets plain Escape light-dismiss behind-popover buttons.
  const autoPop = { exactOpened: 1, matches: () => false, getAttribute: k => k === 'popover' ? 'auto' : null, contains: el => el === popK };
  const manualPop = { exactOpened: 2, matches: () => false, getAttribute: k => k === 'popover' ? 'manual' : null, contains: el => el === manualK };
  const layered = page([
    ['Control+K', { name: 'page-k' }],
    ['Control+K', { name: 'auto-k' }],
    ['Control+K', { name: 'manual-k' }],
    ['Escape', { name: 'page-esc' }],
  ], { modals: [autoPop, manualPop] });
  const [, popK, manualK] = layered.buttons;
  expect(layered.key('k', 'KeyK', { metaKey: false, ctrlKey: true })).toBe(true);
  expect(layered.key('Escape', 'Escape', { metaKey: false })).toBe(false);
  // Repeats are swallowed (prevented) without firing a second click.
  expect(layered.key('k', 'KeyK', { metaKey: false, ctrlKey: true, repeat: true })).toBe(true);
  expect(layered.clicks).toEqual(['manual-k']);

  // An Escape shortcut inside the topmost auto popover still fires; manual popovers alone do not block page Escape.
  const autoWithEsc = { exactOpened: 1, matches: () => false, getAttribute: k => k === 'popover' ? 'auto' : null, contains: el => el === innerEsc };
  const escInAuto = page([['Escape', { name: 'page-esc' }], ['Escape', { name: 'inner-esc' }]], { modals: [autoWithEsc] });
  const [, innerEsc] = escInAuto.buttons;
  expect(escInAuto.key('Escape', 'Escape', { metaKey: false })).toBe(true);
  expect(escInAuto.clicks).toEqual(['inner-esc']);

  const manualOnly = { exactOpened: 1, matches: () => false, getAttribute: k => k === 'popover' ? 'manual' : null, contains: () => false };
  const escWithManual = page([['Escape', { name: 'page-esc' }]], { modals: [manualOnly] });
  expect(escWithManual.key('Escape', 'Escape', { metaKey: false })).toBe(true);
  expect(escWithManual.clicks).toEqual(['page-esc']);
});
