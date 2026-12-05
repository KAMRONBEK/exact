// @ref LLP 1094.002 D1, D2, D4 — Web custom-only lift eligibility, provisional
// `activeLift` cancellation in both listener orders, and detached-source
// `dragend` cleanup without authored `dragstart`/`dragend`.
import { afterEach, expect, test } from 'bun:test';
import { carried, listen, start } from './drag-out.js';
import { currentLift, endLift } from './page-drag.js';

const BASE = 'https://example.com/app/';
const cleanups = [];
afterEach(() => {
  for (const run of cleanups.splice(0)) run();
  endLift();
});

class MockEl {
  constructor(localName, attrs = {}, parent = null) {
    Object.assign(this, { localName, attrs, parent, nodeType: 1, isConnected: true, listeners: [] });
  }
  getAttribute(name) { return this.attrs[name] ?? null; }
  setAttribute(name, value) { this.attrs[name] = value; }
  removeAttribute(name) { delete this.attrs[name]; }
  get parentElement() { return this.parent; }
  getBoundingClientRect() { return { left: 10, top: 20 }; }
  addEventListener(type, fn, options) {
    this.listeners.push([type, fn, options === true || !!options?.capture]);
  }
  removeEventListener(type, fn, options) {
    const capture = options === true || !!options?.capture;
    this.listeners = this.listeners.filter(([t, f, c]) => t !== type || f !== fn || c !== capture);
  }
  fire(type, event) {
    event.type ??= type;
    for (const capture of [true, false]) {
      for (const [t, fn, c] of [...this.listeners]) {
        if (t === type && c === capture) fn(event);
      }
    }
  }
  matches(selector) {
    return selector.includes('[draggable="true" i]') && this.attrs.draggable?.toLowerCase() === 'true';
  }
  closest() { return null; }
  contains(other) { for (let at = other; at; at = at.parent) if (at === this) return true; return false; }
  getRootNode() { let at = this; while (at.parent) at = at.parent; return at; }
}

function mockPage() {
  const bus = () => {
    const heard = [];
    return {
      heard,
      addEventListener(type, fn, options) {
        const entry = [type, fn, options === true || !!options?.capture, options?.signal];
        heard.push(entry);
        options?.signal?.addEventListener('abort', () => {
          const i = heard.indexOf(entry);
          if (i >= 0) heard.splice(i, 1);
        }, { once: true });
      },
      removeEventListener(type, fn, options) {
        const capture = options === true || !!options?.capture;
        const i = heard.findIndex(([t, f, c]) => t === type && f === fn && c === capture);
        if (i >= 0) heard.splice(i, 1);
      },
      fire(type, event, capture = true) {
        event.type ??= type;
        for (const [t, fn, c] of [...heard]) if (t === type && c === capture) fn(event);
      },
    };
  };
  const root = Object.assign(bus(), { baseURI: BASE, defaultView: bus() });
  root.defaultView.Node = MockEl;
  return root;
}

const makeTransfer = () => {
  const data = new Map();
  return {
    data,
    items: { clear() { data.clear(); } },
    setData(k, v) { data.set(k, v); },
    setDragImage() {},
    effectAllowed: 'uninitialized',
  };
};

const makeDragstart = (target) => {
  target.ownerDocument = { elementFromPoint: () => target };
  return {
    target,
    dataTransfer: makeTransfer(),
    clientX: 20,
    clientY: 30,
    defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; },
  };
};

test('custom-only node (including empty data="") is liftable and writes setData(type, data)', () => {
  const card = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': '1001' });
  card.exactDraggable = 'true';
  expect(carried(card, BASE)).toMatchObject({ customType: 'x-exact/landmark', customData: '1001', text: '', uris: [], files: [] });
  const ev = makeDragstart(card);
  start(ev, BASE);
  expect(ev.defaultPrevented).toBe(false);
  expect(ev.dataTransfer.data.get('x-exact/landmark')).toBe('1001');

  const emptyData = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/tag', 'data-datatransferdata': '' });
  emptyData.exactDraggable = 'true';
  expect(carried(emptyData, BASE)).toMatchObject({ customType: 'x-exact/tag', customData: '' });
  const ev2 = makeDragstart(emptyData);
  start(ev2, BASE);
  expect(ev2.defaultPrevented).toBe(false);
  expect(ev2.dataTransfer.data.get('x-exact/tag')).toBe('');

  // Missing data attribute or invalid custom type refuses lift.
  const bad = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/BAD', 'data-datatransferdata': '1' });
  bad.exactDraggable = 'true';
  expect(carried(bad, BASE)).toBeNull();
  const missingData = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark' });
  missingData.exactDraggable = 'true';
  expect(carried(missingData, BASE)).toBeNull();

  const loneSurrogate = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': 'bad\ud800value' });
  loneSurrogate.exactDraggable = 'true';
  expect(carried(loneSurrogate, BASE)).toBeNull();
});

test('both dragstart cancellation orders retire provisional activeLift and source dragend listener', () => {
  const root = mockPage();
  const controller = new AbortController();
  cleanups.push(() => controller.abort());
  const timers = [], origSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (fn) => timers.push(fn);
  try {
    listen(root, () => true, { signal: controller.signal });

    // Order A: target calls stopPropagation() + preventDefault() so document bubble never runs.
    const cardA = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': '1001' }, root);
    cardA.exactDraggable = 'true';
    const evA = makeDragstart(cardA);
    root.fire('dragstart', evA, true);
    evA.preventDefault(); // target stopped propagation; document bubble does not run
    expect(cardA.listeners.filter(([t]) => t === 'dragend').length).toBeGreaterThan(0);
    // Synchronous check on next dragenter (even before timer fires) clears activeLift and source listener.
    root.defaultView.fire('dragenter', { dataTransfer: { types: ['x-exact/landmark'] } }, true);
    expect(currentLift()).toBeNull();
    for (const run of timers.splice(0)) run();
    expect(cardA.listeners.filter(([t]) => t === 'dragend')).toEqual([]);

    // Order B: later bubble listener calls preventDefault() AFTER Exact's document & window bubble ran.
    const cardB = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': '1002' }, root);
    cardB.exactDraggable = 'true';
    const evB = makeDragstart(cardB);
    root.fire('dragstart', evB, true);
    root.fire('dragstart', evB, false); // Exact's document bubble saw defaultPrevented === false
    root.defaultView.fire('dragstart', evB, false); // Exact's window bubble saw defaultPrevented === false
    evB.preventDefault(); // later listener cancels after Exact's listeners
    for (const run of timers.splice(0)) run();
    expect(currentLift()).toBeNull();
    expect(cardB.listeners.filter(([t]) => t === 'dragend')).toEqual([]);
  } finally {
    globalThis.setTimeout = origSetTimeout;
  }
});

test('detached source without dragstart/dragend listeners retires activeLift on direct source dragend', () => {
  const root = mockPage();
  const controller = new AbortController();
  cleanups.push(() => controller.abort());
  const timers = [], origSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (fn) => timers.push(fn);
  try {
    listen(root, () => true, { signal: controller.signal });
    // Note: card has NO exactDragEvents (neither dragstart nor dragend bound).
    const card = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': '1001' }, root);
    card.exactDraggable = 'true';
    const ev = makeDragstart(card);
    root.fire('dragstart', ev, true);
    root.fire('dragstart', ev, false);
    root.defaultView.fire('dragstart', ev, false);
    for (const run of timers.splice(0)) run();
    expect(currentLift()?.customData).toBe('1001');

    // Simulate WebKit removing source during drag and firing dragend ONLY on source (never bubbling to document).
    card.isConnected = false;
    card.parent = null;
    card.fire('dragend', { isTrusted: true });
    expect(currentLift()).toBeNull();
    expect(card.listeners.filter(([t]) => t === 'dragend')).toEqual([]);
  } finally {
    globalThis.setTimeout = origSetTimeout;
  }
});

test('window-bubble dragstart mutation is restored over, and stopping before window bubble retires activeLift', () => {
  const root = mockPage();
  const controller = new AbortController();
  cleanups.push(() => controller.abort());
  const timers = [], origSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (fn) => timers.push(fn);
  try {
    // Existing window-bubble listener registered BEFORE dragstart attempts to mutate custom data.
    root.defaultView.addEventListener('dragstart', (ev) => {
      ev.dataTransfer.setData('x-exact/landmark', 'blocked');
    });
    listen(root, () => true, { signal: controller.signal });

    // Case 1: Normal propagation reaches Exact's late window-bubble listener, restoring 'allowed'.
    const card1 = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': 'allowed' }, root);
    card1.exactDraggable = 'true';
    const ev1 = makeDragstart(card1);
    root.fire('dragstart', ev1, true);
    root.fire('dragstart', ev1, false);
    root.defaultView.fire('dragstart', ev1, false);
    expect(ev1.dataTransfer.data.get('x-exact/landmark')).toBe('allowed');
    for (const run of timers.splice(0)) run();
    expect(currentLift()?.customData).toBe('allowed');
    endLift();

    // Case 2: Target or document listener stops propagation before window bubble -> activeLift retired.
    const card2 = new MockEl('div', { draggable: 'true', 'data-datatransfertype': 'x-exact/landmark', 'data-datatransferdata': 'allowed' }, root);
    card2.exactDraggable = 'true';
    const ev2 = makeDragstart(card2);
    root.fire('dragstart', ev2, true);
    ev2.dataTransfer.setData('x-exact/landmark', 'blocked');
    // Skip window bubble (simulates stopPropagation / stopImmediatePropagation).
    root.defaultView.fire('dragenter', { isTrusted: true, dataTransfer: { types: ['x-exact/landmark'] } }, true);
    expect(currentLift()).toBeNull();
    for (const run of timers.splice(0)) run();
    expect(card2.listeners.filter(([t]) => t === 'dragend')).toEqual([]);
  } finally {
    globalThis.setTimeout = origSetTimeout;
  }
});
