// `tree --ax` over hand-written replies: the findings, parity and transcript (moved whole from agent.test.mjs, its
// 1,500-line cap).
import { test, expect } from 'bun:test';
// @ref LLP 1080.002 D7–D9 — the findings, parity and transcript over hand-written replies.
import { axFindings, axParity, axClean, axFinish, axCoverageGaps, renderAx, webAx, axTree, nameExpectation } from '../../scripts/agent-ax.mjs';
const axReply = (elements, extra = {}) => ({ epoch: 3, incarnation: 1, clock: 0, ax: { source: 'chrome-cdp', platform: 'Chrome 1', order: 'tree',
  coverage: { roots: ['document'], complete: true, visited: elements.length }, modal: { present: false }, elements, ...extra } });
const el = (i, role, name, more = {}) => ({ i, parent: null, id: i + 10, via: 'self', role, name, states: {}, interactive: ['button', 'link', 'textbox', 'checkbox'].includes(role), native: { role }, ...more });
const axPlain = { nodes: [
  { id: 10, parent: null, props: { testId: 'play' }, children: [] },
  { id: 11, parent: null, props: { testId: 'box', inert: true }, children: [12] },
  { id: 12, parent: 11, props: { testId: 'inside' }, children: [] },
  { id: 13, parent: null, props: { testId: 'sheet' }, children: [14] },
  { id: 14, parent: 13, props: { testId: 'ok' }, children: [] },
  { id: 15, parent: null, props: { testId: 'behind' }, children: [] } ] };

test('tree --ax: unnamed fires on an interactive element with no name and is silent once named', () => {
  const unnamed = axFinish(axReply([el(0, 'button', '')]), axPlain, null).ax.findings;
  expect(unnamed.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'play']]);
  expect(axFinish(axReply([el(0, 'button', 'Play')]), axPlain, null).ax.findings).toEqual([]);
  // Text is not interactive: an empty name there is no finding.
  expect(axFinish(axReply([el(0, 'StaticText', '')]), axPlain, null).ax.findings).toEqual([]);
});

test('a name expectation uses joined platform elements from the same tree generation', async () => {
  const stamp = { generation: 2, epoch: 3, incarnation: 1 };
  const plain = { ...stamp, ...axPlain };
  const native = { ...axReply([el(0, 'button', 'Native name', { via: 'owner' }), el(1, 'text', 'Descendant', { id: 10, via: 'ancestor' })]), ...stamp };
  let reply = native;
  const s = { carrier: { host: 'android' }, async op(req) { return req.ax ? { ...reply } : plain; } };
  const read = value => nameExpectation(s, { target: 'play', value }, (nodes, target) => nodes.find(n => n.props.testId === target));
  expect(await read('Native name')).toBeNull();
  expect(await read('Descendant')).toContain('is "Native name", expected "Descendant"');
  reply = { ...native, ax: { ...native.ax, elements: [el(0, 'button', '')] } };
  expect(await read('Add')).toBe('accessible name of "play" is empty (the host exposes the element with no name), expected "Add"');
  reply = { ...native, ax: { ...native.ax, elements: [el(0, 'button', ' \t ')] } };
  expect(await read('Add')).toBe('accessible name of "play" is empty (the host exposes the element with no name), expected "Add"');
  reply = { ...native, ax: { ...native.ax, elements: [] } };
  const missing = await read('Add');
  expect(missing).toBe('accessible name of "play" is unavailable (the host\'s accessibility tree has no element for this view)');
  expect(missing).not.toContain('is empty');
  const truncated = { elements: 0, fields: 1 };
  reply = { ...native, ax: { ...native.ax, truncated } };
  expect(await read('Native name')).toBeNull();
  const cutName = 'n'.repeat(199) + '…';
  reply.ax.elements = [el(0, 'button', cutName)];
  expect(await read(cutName)).toBeNull();
  reply.ax.elements = [el(0, 'button', cutName, { nameTruncated: true })];
  expect(await read(cutName)).toContain('the accessibility name was truncated');
  reply = { ...native, generation: 1 };
  expect(await read('Native name')).toContain('view changed during the accessibility read');
  reply = { ax: { unavailable: true, reason: 'no AT-SPI tree' } };
  expect(await read('Add')).toContain('is unavailable (no AT-SPI tree)');
});

test('a UIKit name expectation scopes coverage to the selected view and resolves it again after replacement', async () => {
  const reads = [];
  let generation = 1;
  const s = { carrier: { host: 'ios' }, async op(req) {
    const stamp = { generation, epoch: 3, incarnation: 1 };
    if (req.op === 'tags') return stamp;
    const id = generation + 10;
    if (!req.ax) return { ...stamp, nodes: [{ id: 10, inactive: true, props: { testId: 'widget' } }, { id, props: { testId: 'widget' } }] };
    reads.push(req.target);
    if (req.target === 11) {
      generation++;
      throw Object.assign(new Error('tree: no view matches 11'), { reply: { error: 'no view matches 11' } });
    }
    const coverage = req.target === id ? { complete: true }
      : { complete: false, excluded: [{ root: 'bar-items', reason: 'UIKit could not join Reshape' }] };
    return { ...axReply([el(0, 'button', 'Widget', { id, via: 'owner' })], { source: 'uikit', coverage }), ...stamp };
  } };
  const result = await nameExpectation(s, { target: 'widget', value: 'Widget' },
    (nodes, target) => nodes.find(n => n.props.testId === target && !n.inactive));
  expect(result).toBeNull();
  expect(reads).toEqual([11, 12]);
});

test.each([
  ['an unshown view', { node: { unshown: 'the native navigation bar leaves this text out' }, elements: [el(0, 'text', 'Edit item')] }, 'the native navigation bar leaves this text out'],
  ['an incomplete read', { coverage: { complete: false, excluded: [{ root: 'process', reason: 'UIKit accessibility runtime is not loaded' }] }, elements: [el(0, 'text', 'Edit item')] }, 'incomplete coverage: process: UIKit accessibility runtime is not loaded'],
  ['an unexplained incomplete read', { coverage: { complete: false }, elements: [el(0, 'text', 'Edit item')] }, 'incomplete coverage)'],
  ['a UIKit modal gap outside the target', { coverage: { complete: false, excluded: [{ root: 'UILayoutContainerView', reason: 'a modal view UIKit owns: which elements VoiceOver skips beside it is not reproduced' }] }, elements: [el(0, 'text', 'Edit item')] }, 'incomplete coverage: UILayoutContainerView: a modal view UIKit owns'],
  ['two owners with the same name', { elements: [el(0, 'text', 'Edit item', { via: 'owner' }), el(1, 'text', 'Edit item', { id: 10, via: 'owner' })] }, 'is ambiguous (2 owned accessibility elements)'],
  ['a direct element and an owner', { elements: [el(0, 'text', 'Edit item'), el(1, 'text', 'Secondary', { id: 10, via: 'owner' })] }, null],
])('a name expectation handles %s', async (_description, { node, coverage, elements }, refusal) => {
  const plain = { epoch: 3, incarnation: 1, nodes: [{ ...axPlain.nodes[0], ...node }] };
  const reply = axReply(elements, { source: 'uikit', ...(coverage && { coverage }) });
  const s = { carrier: { host: 'ios' }, async op(req) { return req.ax ? reply : plain; } };
  const result = await nameExpectation(s, { target: 'play', value: 'Edit item' }, nodes => nodes[0]);
  if (refusal === null) expect(result).toBeNull();
  else expect(result).toContain(refusal);
});

test('tree --ax: exposed-hidden fires under an inert ancestor in intent and is silent outside it', () => {
  const r = axFinish(axReply([el(2, 'button', 'Hidden')]), axPlain, null);
  expect(r.ax.findings.map(f => [f.kind, f.testId, f.under])).toEqual([['exposed-hidden', 'inside', 11]]);
  expect(r.ax.intent[11]).toEqual({ inert: true, testId: 'box' });
  expect(axFinish(axReply([el(4, 'button', 'Ok')]), axPlain, null).ax.findings).toEqual([]);
});

test('tree --ax: outside-modal fires for an element outside the open modal, by the platform or UIKit\'s rule', () => {
  const sheet = el(3, 'dialog', 'Sheet'), ok = el(4, 'button', 'Ok', { parent: 0 }), behind = el(5, 'button', 'Behind');
  sheet.i = 0; ok.i = 1; behind.i = 2;
  const modal = { present: true, element: 0, id: 13, by: 'dialog:modal' };
  const web = axFinish(axReply([sheet, ok, behind], { modal }), axPlain, null).ax.findings;
  expect(web.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'behind', 'platform']]);
  // The modal's ancestor (Chrome keeps a modal dialog's `main` exposed) holds it: it is not outside it.
  const held = [el(5, 'main', ''), { ...sheet, i: 1, parent: 0 }, { ...ok, i: 2, parent: 1 }].map((e, i) => ({ ...e, i }));
  expect(axFinish(axReply(held, { modal: { ...modal, element: 1 } }), axPlain, null).ax.findings).toEqual([]);
  const kit = axFinish(axReply([sheet, ok, { ...behind, outsideModal: false }], { modal, source: 'uikit' }), axPlain, null).ax.findings;
  expect(kit).toEqual([]);
  const leak = axFinish(axReply([sheet, ok, { ...behind, outsideModal: true }], { modal, source: 'uikit' }), axPlain, null).ax.findings;
  expect(leak.map(f => [f.kind, f.basis])).toEqual([['outside-modal', 'documented-rule']]);
});

test('tree --ax: a targeted read keeps its subtree, the chain above it, and its ancestors\' intent', () => {
  const box = el(1, 'group', 'Box'), inside = el(2, 'button', 'Hidden', { parent: 0 });
  box.i = 0; inside.i = 1;
  const r = axFinish(axReply([el(0, 'button', 'Play'), box, inside].map((e, i) => ({ ...e, i, parent: e === inside ? 1 : null }))), axPlain, 12);
  expect(r.ax.elements.map(e => e.testId)).toEqual(['inside']);
  expect(r.ax.ancestors).toEqual([{ id: 11, role: 'group', name: 'Box' }]);
  expect(r.ax.intent[11].inert).toBe(true);
});

test('tree --ax: parity joins by unique testId, normalizes the fixture controls, and refuses a partial side', () => {
  const web = axReply([el(0, 'checkbox', 'Checked', { testId: 'check', states: { checked: true } }), el(1, 'button', 'Add', { testId: 'add' }), el(2, 'button', 'A', { testId: 'dup' }), el(3, 'button', 'B', { testId: 'dup' })]);
  const ios = axReply([ // UIKit's form of a checkbox: a toggle whose value is "1" (LLP 1115.000 D13.3; agent-ax.test.mjs).
    el(0, 'checkbox', 'Checked', { testId: 'check', value: '1', native: { role: ['button', 'toggleButton'] } }),
    el(1, 'button', 'Plus', { testId: 'add', native: { role: ['button'] } })], { source: 'uikit' });
  const { findings, unjoined } = axParity(web, ios);
  expect(findings.map(f => f.detail)).toEqual(['name "Add" (web) vs "Plus" (uikit)']);
  expect(unjoined).toEqual([]);
  expect(() => axParity({ ...web, spanned: true }, ios)).toThrow(/spanned/);
  // A drawn radio is a radio, its checked state the UIKit reply's own (x2apps survey #2).
  const radioWeb = axReply([el(0, 'radio', 'Red', { testId: 'red', states: { checked: true } })]);
  const radioIos = axReply([el(0, 'button', 'Red', { testId: 'red', states: { checked: true, selected: true }, native: { role: ['button', 'selected'], class: 'ExactRadio' } })], { source: 'uikit' });
  expect(axParity(radioWeb, radioIos).findings).toEqual([]);
});

test('tree --ax: no findings means clean only with complete coverage and the expected views joined', () => {
  const r = axFinish(axReply([el(0, 'button', 'Play')]), axPlain, null);
  expect(axClean(r, ['play'])).toBe(true);
  expect(axClean(r, ['missing'])).toBe(false);
  const partial = axReply([el(0, 'button', 'Play')], { truncated: { elements: 'unknown', fields: 0 } });
  expect(axClean(partial)).toBe(false);
  expect(renderAx(partial)).toContain('(no findings — coverage incomplete)');
  // Cutting a long text field at 200 characters keeps single-host coverage clean,
  // while cross-host parity still refuses truncated fields because names were shortened (#2970).
  const longText = axFinish(axReply([el(0, 'StaticText', 'x'.repeat(199) + '…')], { truncated: { elements: 0, fields: 1 } }), axPlain, null);
  expect(axClean(longText, ['play'])).toBe(true);
  expect(renderAx(longText)).not.toContain('(no findings — coverage incomplete)');
  expect(() => axParity(longText, axReply([el(0, 'StaticText', 'x'.repeat(199) + '…')], { source: 'uikit' }))).toThrow(/truncated/);
  const droppedAncestors = axReply([el(0, 'button', 'Play')], { truncated: { elements: 0, fields: 0, ancestors: 2 } });
  expect(axClean(droppedAncestors)).toBe(false);
});

test('tree --ax renders each element with its join and frame, then its findings', () => {
  const r = axFinish(axReply([el(0, 'button', '', { frame: { x: 1, y: 2, w: 3, h: 4, source: 'layout' } }), el(2, 'button', 'Hidden', { via: 'owner' }), el(5, 'textbox', 'Your name', { description: 'Required', states: { required: true } })]), axPlain, null);
  const text = renderAx(r);
  expect(text).toMatch(/^ax {7}chrome-cdp · Chrome 1 · order tree · epoch 3 · incarnation 1 · clock 0 ms · 3 elements/);
  expect(text).toContain('button "" #10 [play] 1,2 3×4');
  expect(text).toContain('button "Hidden" #12^ [inside]');
  // The accessible description (aria-describedby) is printed: the survey diary could not see it.
  expect(text).toContain('textbox "Your name" description="Required" [required] #15 [behind]');
  expect(text).toContain('! unnamed button #10 [play]');
  expect(text).toContain('! exposed while hidden: button "Hidden" under #11 (inert) #12 [inside]');
  expect(renderAx({ ax: { unavailable: true, reason: 'no AT-SPI tree (LLP 1015 §7)' } })).toBe('ax       unavailable: no AT-SPI tree (LLP 1015 §7)');
});

const fakeChrome = ({ nodes, stamps, plain }) => {
  const order = [];
  const snapshot = { strings: ['data-agent-view', '1'], documents: [{ nodes: { backendNodeId: [100], attributes: [[0, 1]], parentIndex: [-1], nodeType: [1], nodeName: [0] }, layout: { nodeIndex: [], bounds: [] } }] };
  return { order, carrier: { browser: 'chrome', axEnabled: 'Chrome 1', async call(m) { order.push(m); return m === 'Accessibility.getFullAXTree' ? { nodes } : snapshot; },
    async evaluate() { return 'Chrome/1'; }, async ask() { order.push('stamp'); return stamps.shift(); } },
    readPlain: async () => { order.push('plain'); return plain.shift(); } };
};
const button = { nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: 'Go' }, backendDOMNodeId: 100, childIds: [] };

test('a web name expectation distinguishes a clipped name from a clipped description', async () => {
  const stamp = { nonce: 1, epoch: 1, incarnation: 1 };
  const plain = { ...stamp, nodes: [{ id: 1, props: { testId: 'play' } }] };
  const value = 'n'.repeat(199) + '…';
  const read = name => {
    const f = fakeChrome({ stamps: [stamp, stamp], nodes: [{
      ...button, name: { value: name }, description: { value: 'd'.repeat(201) },
    }] });
    const s = { carrier: { ...f.carrier, host: 'web' }, async op() { return plain; } };
    return nameExpectation(s, { target: 'play', value }, nodes => nodes[0]);
  };
  expect(await read(value)).toBeNull();
  expect(await read(value + 'n')).toContain('the accessibility name was truncated');
});

test('tree --ax (web): the plain tree is read inside the document bracket, and a reload between retries the whole read', async () => {
  const stamp = (nonce, epoch = 1) => ({ nonce, epoch, incarnation: 1, clock: 0 });
  const f = fakeChrome({ nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['b'] }, button],
    stamps: [stamp(1), stamp(2), stamp(2), stamp(2)], plain: [{ epoch: 1, incarnation: 1, nodes: [] }, { epoch: 1, incarnation: 1, nodes: [{ id: 1, props: { testId: 'new' }, children: [] }] }] });
  const { reply, plain } = await webAx(f.carrier, {}, f.readPlain);
  expect(f.order.slice(0, 5)).toEqual(['stamp', 'plain', 'Accessibility.getFullAXTree', 'DOMSnapshot.captureSnapshot', 'stamp']);
  expect(reply.spanned).toBeUndefined();
  expect(plain.nodes[0].props.testId).toBe('new'); // the second document's intent, never the first's
});

test('tree --ax (web): a depth cutoff is incomplete coverage with an unknown remainder, never clean', async () => {
  const chain = Array.from({ length: 300 }, (_, k) => ({ nodeId: `g${k}`, ignored: true, role: { value: 'generic' }, childIds: [k < 299 ? `g${k + 1}` : 'b'] }));
  const f = fakeChrome({ nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['g0'] }, ...chain, button], stamps: [{ nonce: 1, epoch: 1, incarnation: 1 }, { nonce: 1, epoch: 1, incarnation: 1 }], plain: [null] });
  const { reply } = await webAx(f.carrier, {}, f.readPlain);
  expect(reply.ax.elements).toEqual([]);
  expect(reply.ax.coverage.complete).toBe(false);
  expect(reply.ax.truncated.elements).toBe('unknown');
  expect(axClean(reply)).toBe(false);
});

test('tree --ax (web): a >200-char paragraph stays clean and a >200-space button name still flags unnamed', async () => {
  const paragraph = { nodeId: 'p', ignored: false, role: { value: 'StaticText' }, name: { value: 'a'.repeat(202) }, backendDOMNodeId: 100, childIds: [] };
  const blankButton = { nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: ' '.repeat(205) }, backendDOMNodeId: 100, childIds: [] };
  const stamp = () => ({ nonce: 1, epoch: 1, incarnation: 1, clock: 0 });
  const plain = { epoch: 1, incarnation: 1, nodes: [{ id: 1, props: { testId: 'body' }, children: [] }] };
  const f1 = fakeChrome({ nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['p'] }, paragraph], stamps: [stamp(), stamp()], plain: [plain] });
  const res1 = await webAx(f1.carrier, {}, f1.readPlain);
  const done1 = axFinish(res1.reply, res1.plain, null);
  expect(done1.ax.truncated).toEqual({ elements: 0, fields: 1 });
  expect(axClean(done1, ['body'])).toBe(true);
  expect(done1.ax.findings).toEqual([]);
  const f2 = fakeChrome({ nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['b'] }, blankButton], stamps: [stamp(), stamp()], plain: [plain] });
  const res2 = await webAx(f2.carrier, {}, f2.readPlain);
  const done2 = axFinish(res2.reply, res2.plain, null);
  expect(done2.ax.elements[0].name).toBe('');
  expect(done2.ax.findings.map(f => f.kind)).toEqual(['unnamed']);
});

test('tree --ax: a target inside a modal is judged against the whole modal, not reported outside it', () => {
  const dialog = el(3, 'dialog', 'Sheet'), ok = el(4, 'button', 'Ok');
  dialog.i = 0; ok.i = 1; ok.parent = 0;
  const r = axFinish(axReply([dialog, ok], { modal: { present: true, element: 0, id: 13, by: 'dialog:modal' } }), axPlain, 14);
  expect(r.ax.elements.map(e => e.testId)).toEqual(['ok']);
  expect(r.ax.findings).toEqual([]);
});

test('tree --ax: the reply fits 256 KB of UTF-8, and its intent and findings cover only the elements it keeps', () => {
  const many = Array.from({ length: 2000 }, (_, i) => ({ ...el(0, 'button', ''), i, id: 10, description: 'é'.repeat(200) }));
  const r = axFinish(axReply(many), axPlain, null);
  expect(Buffer.byteLength(JSON.stringify(r))).toBeLessThanOrEqual(256 * 1024);
  expect(r.ax.elements.length).toBeLessThan(2000);
  expect(r.ax.findings.length).toBe(r.ax.elements.length);
  expect(r.ax.truncated.elements).toBe(2000 - r.ax.elements.length);
  expect(r.ax.coverage.complete).toBe(false);
});

test('tree --ax: parity reports a state one side can observe and does not, before comparing values', () => {
  const web = axReply([el(0, 'heading', 'Section', { testId: 'h', states: { level: 2 } }), el(1, 'checkbox', 'C', { testId: 'c', states: { checked: false } })]);
  const mac = axReply([el(0, 'heading', 'Section', { testId: 'h', states: {}, native: { role: 'AXHeading' } }), el(1, 'checkbox', 'C', { testId: 'c', states: {}, native: { role: 'AXCheckBox' } })], { source: 'appkit' });
  expect(axParity(web, mac).findings.map(f => f.detail)).toEqual(['level missing on appkit (2 vs —)', 'checked missing on appkit (false vs —)']);
  // disabled is reported only when true: its absence on both sides agrees.
  expect(axParity(web, axReply([el(0, 'heading', 'Section', { testId: 'h', states: { level: 2 } }), el(1, 'checkbox', 'C', { testId: 'c', states: { checked: false } })])).findings).toEqual([]);
});

test('tree --ax: an aria-pressed toggle is a button on every source', () => {
  const web = axReply([el(0, 'button', 'Shown', { testId: 'pressed', states: { pressed: true } })]);
  const mac = axReply([el(0, 'checkbox', 'Shown', { testId: 'pressed', states: { pressed: true }, native: { role: 'AXCheckBox', subrole: 'AXToggle' } })], { source: 'appkit' });
  const ios = axReply([el(0, 'toggleButton', 'Shown', { testId: 'pressed', value: '1', native: { role: ['toggleButton'] } })], { source: 'uikit' });
  expect(axParity(web, mac).findings).toEqual([]);
  expect(axParity(web, ios).findings).toEqual([]);
});

test('tree --ax: parity compares expanded where a side reports it, and AppKit\'s true-only report', () => {
  const web = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', states: { expanded: true } }), el(1, 'button', 'Other', { testId: 'other', states: { expanded: false } })]);
  const ios = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', states: { expanded: false }, native: { role: ['button'] } }), el(1, 'button', 'Other', { testId: 'other', states: { expanded: false }, native: { role: ['button'] } })], { source: 'uikit' });
  expect(axParity(web, ios).findings.map(f => f.detail)).toEqual(['expanded true (web) vs false (uikit)']);
  const mac = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', native: { role: 'AXButton' } }), el(1, 'button', 'Other', { testId: 'other', native: { role: 'AXButton' } })], { source: 'appkit' });
  expect(axParity(web, mac).findings.map(f => f.detail)).toEqual(['expanded true (web) vs not reported (appkit)']);
  const agree = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', states: { expanded: true }, native: { role: 'AXButton' } }), el(1, 'button', 'Other', { testId: 'other', native: { role: 'AXButton' } })], { source: 'appkit' });
  expect(axParity(web, agree).findings).toEqual([]);
});

test('tree --ax: sixty long guest-frame URLs still leave a reply within 256 KB, their truncation counted', async () => {
  const docs = Array.from({ length: 61 }, (_, k) => ({ documentURL: k + 2, nodes: { backendNodeId: [], attributes: [], parentIndex: [], nodeType: [], nodeName: [] }, layout: { nodeIndex: [], bounds: [] } }));
  const strings = ['data-agent-view', '1', ...Array.from({ length: 61 }, (_, k) => `https://example.com/${k}/` + 'x'.repeat(5000))];
  docs[0] = { nodes: { backendNodeId: [100], attributes: [[0, 1]], parentIndex: [-1], nodeType: [1], nodeName: [0] }, layout: { nodeIndex: [], bounds: [] } };
  const snapshot = { strings, documents: docs };
  const carrier = { browser: 'chrome', axEnabled: 'Chrome 1', async evaluate() { return 'Chrome/1'; },
    async call(m) { return m === 'Accessibility.getFullAXTree' ? { nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['b'] }, button] } : snapshot; },
    async ask() { return { nonce: 1, epoch: 1, incarnation: 1, clock: 0 }; } };
  const plain = { epoch: 1, incarnation: 1, nodes: [{ id: 1, props: { testId: 'play' }, children: [] }] };
  const { reply } = await webAx(carrier, {}, async () => plain);
  const r = axFinish(reply, plain, null);
  expect(Buffer.byteLength(JSON.stringify(r))).toBeLessThanOrEqual(256 * 1024);
  expect(r.ax.coverage.excluded.length).toBe(8);
  expect(r.ax.coverage.excludedMore).toBe(52);
  expect(r.ax.coverage.excluded.every(x => x.frame.length <= 200)).toBe(true);
  expect(r.ax.coverage.complete).toBe(false);
  expect(r.ax.elements.length).toBe(1);
  const s = { carrier: { ...carrier, host: 'web' }, async op() { return plain; } };
  expect(await nameExpectation(s, { target: 'play', value: 'Go' }, nodes => nodes[0])).toBeNull();
  // And a reply whose metadata alone is too big gives the metadata up, counted, never the bound.
  const huge = axReply([], { coverage: { roots: ['document'], complete: true, visited: 0, excluded: Array.from({ length: 60 }, () => ({ frame: 'x'.repeat(5000), reason: 'r' })) } });
  const h = axFinish(huge, { nodes: [] }, null);
  expect(Buffer.byteLength(JSON.stringify(h))).toBeLessThanOrEqual(256 * 1024);
  expect(h.ax.truncated.excluded).toBe(60);
});

test('tree --ax: the host resolves the target (the active route\'s view first), and the reply is scoped by that id', async () => {
  const plain = { epoch: 1, incarnation: 1, roots: [1], nodes: [
    { id: 1, parent: null, props: {}, children: [2, 3] }, { id: 2, parent: 1, props: { testId: 'dup' }, inactive: true, children: [] }, { id: 3, parent: 1, props: { testId: 'dup' }, children: [] }] };
  const native = { epoch: 1, incarnation: 1, ax: { source: 'uikit', order: 'containment', coverage: { roots: [], complete: true, visited: 3 }, modal: { present: false },
    elements: [{ ...el(0, 'button', 'Covered'), id: 2 }, { ...el(1, 'button', 'Showing'), i: 1, id: 3 }] } };
  const asked = [];
  const s = { carrier: { host: 'ios' }, async op(req) { asked.push(req); if (req.ax) return structuredClone(native); if (req.target === 'dup') return { ...plain, roots: [3] }; return req.target != null ? plain : structuredClone(plain); } };
  const r = await axTree(s, 'dup');
  expect(r.ax.elements.map(e => e.name)).toEqual(['Showing']);
  expect(r.ax.target).toBe(3);
  expect(asked.findIndex(q => q.target === 'dup')).toBeLessThan(asked.findIndex(q => q.ax)); // resolved inside the bracket, before the read
});

test('tree --ax: a 70-deep inert ancestor still hides, and targeting it keeps its deepest descendant', () => {
  const nodes = Array.from({ length: 71 }, (_, k) => ({ id: k + 1, parent: k ? k : null, props: k === 0 ? { inert: true } : k === 70 ? { testId: 'deep' } : {}, children: k < 70 ? [k + 2] : [] }));
  const reply = axReply([{ ...el(0, 'button', 'Deep'), id: 71 }]);
  const r = axFinish(reply, { nodes }, null);
  expect(r.ax.findings.map(f => [f.kind, f.under])).toEqual([['exposed-hidden', 1]]);
  expect(axClean(r)).toBe(true); // complete, and the finding is reported
  const t = axFinish(axReply([{ ...el(0, 'button', 'Deep'), id: 71 }]), { nodes }, 1);
  expect(t.ax.elements.map(e => e.testId)).toEqual(['deep']);
});

test('tree --ax: parity skips a state the runtime cannot observe (UIKit expanded before iOS 18)', () => {
  const web = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', states: { expanded: true } })]);
  const ios17 = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', native: { role: ['button'] } })], { source: 'uikit', observes: ['checked', 'disabled'] });
  expect(axParity(web, ios17).findings).toEqual([]);
  const ios18 = axReply([el(0, 'button', 'Toggle', { testId: 'toggle', native: { role: ['button'] } })], { source: 'uikit', observes: ['checked', 'disabled', 'expanded'] });
  expect(axParity(web, ios18).findings.map(f => f.detail)).toEqual(['expanded missing on uikit (true vs —)']);
});

test('tree --ax (web): keeps orientation and numeric CDP boolean/tristate states', async () => {
  const snapshot = {
    strings: ['data-agent-view', '1', '2', '3', '4', 'DIV'],
    documents: [{
      nodes: {
        backendNodeId: [100, 101, 102, 103],
        attributes: [[0, 1], [0, 2], [0, 3], [0, 4]],
        parentIndex: [-1, -1, -1, -1],
        nodeType: [1, 1, 1, 1],
        nodeName: [5, 5, 5, 5],
      },
      layout: { nodeIndex: [], bounds: [] },
    }],
  };
  const nodes = [
    { nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['s', 'f', 'c', 'b'] },
    { nodeId: 's', ignored: false, role: { value: 'slider' }, name: { value: 'Volume' }, backendDOMNodeId: 100, childIds: [],
      properties: [{ name: 'orientation', value: { type: 'token', value: 'vertical' } }] },
    { nodeId: 'f', ignored: false, role: { value: 'feed' }, name: { value: 'Events' }, backendDOMNodeId: 101, childIds: [],
      properties: [{ name: 'busy', value: { type: 'boolean', value: 1 } }] },
    { nodeId: 'c', ignored: false, role: { value: 'checkbox' }, name: { value: 'Agree' }, backendDOMNodeId: 102, childIds: [],
      properties: [
        { name: 'checked', value: { type: 'tristate', value: 1 } },
        { name: 'disabled', value: { type: 'boolean', value: 0 } },
        { name: 'orientation', value: { type: 'token', value: 'undefined' } },
      ] },
    { nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: 'Mute' }, backendDOMNodeId: 103, childIds: [],
      properties: [
        { name: 'pressed', value: { type: 'tristate', value: 1 } },
        { name: 'busy', value: { type: 'boolean', value: 0 } },
      ] },
  ];
  const stamps = [{ nonce: 1, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, epoch: 1, incarnation: 1, clock: 0 }];
  const carrier = {
    browser: 'chrome', axEnabled: 'Chrome 1',
    async evaluate() { return 'Chrome/1'; },
    async call(m) { return m === 'Accessibility.getFullAXTree' ? { nodes } : snapshot; },
    async ask() { return stamps.shift(); },
  };
  const plain = { epoch: 1, incarnation: 1, nodes: [
    { id: 1, props: { testId: 'vol' }, children: [] },
    { id: 2, props: { testId: 'feed' }, children: [] },
    { id: 3, props: { testId: 'agree' }, children: [] },
    { id: 4, props: { testId: 'mute' }, children: [] },
  ] };
  const { reply } = await webAx(carrier, {}, async () => plain);
  const done = axFinish(reply, plain, null);
  expect(done.ax.elements.map(e => [e.testId, e.states])).toEqual([
    ['vol', { orientation: 'vertical' }],
    ['feed', { busy: true }],
    ['agree', { disabled: false, checked: true }],
    ['mute', { busy: false, pressed: true }],
  ]);
  const text = renderAx(done);
  expect(text).toContain('slider "Volume" [orientation=vertical] #1 [vol]');
  expect(text).toContain('feed "Events" [busy] #2 [feed]');
});

test('tree --ax: an Android surface-window-only read is never clean because outside-modal cannot be judged', () => {
  const surface = {
    generation: 1, epoch: 1, incarnation: 1, clock: 0,
    ax: {
      source: 'android', platform: 'Android 16 (API 36)', order: 'tree',
      coverage: { roots: ['surface window'], complete: true, visited: 2 },
      modal: { present: true, by: 'window' },
      elements: [
        el(0, 'group', '', { id: 13, testId: 'confirm-dialog' }),
        el(1, 'button', 'Delete', { parent: 0, id: 18, testId: 'confirm-ok' }),
      ],
      findings: [],
    },
  };
  expect(axClean(surface)).toBe(false);
  expect(renderAx(surface)).toContain('(no findings — coverage incomplete)');
  const windowRead = {
    generation: 1, epoch: 1, incarnation: 1, clock: 0,
    ax: {
      source: 'android', platform: 'Android 16 (API 36)', order: 'tree',
      coverage: { roots: ['window'], complete: true, visited: 1 },
      modal: { present: false },
      elements: [el(0, 'button', 'Close', { id: 7, testId: 'named-btn' })],
      intent: { 7: { testId: 'named-btn' } },
      findings: [],
    },
  };
  expect(axClean(windowRead)).toBe(true);
  expect(renderAx(windowRead)).not.toContain('(no findings — coverage incomplete)');

  // A named Android element whose view ID (or an ancestor) is absent from `ax.intent` was never joined to
  // the plain tree, so its hidden ancestry was never checked and the read is never clean.
  const missingIntent = { ...windowRead, ax: { ...windowRead.ax, intent: {} } };
  expect(axClean(missingIntent)).toBe(false);
  expect(renderAx(missingIntent)).toContain('(no findings — coverage incomplete)');
  const brokenAncestor = { ...windowRead, ax: { ...windowRead.ax, intent: { 7: { testId: 'named-btn', parent: 4 } } } };
  expect(axClean(brokenAncestor)).toBe(false);

  // An authored Android control that failed view join (`id: null, via: "none"`) is never clean;
  // synthetic reader chrome (`Navigate up` ImageButton and root ScrollView) stays clean.
  const unjoinedBtn = {
    ...windowRead,
    ax: {
      ...windowRead.ax,
      elements: [
        { i: 0, parent: null, id: null, via: 'none', role: 'button', name: '', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
      ],
    },
  };
  expect(axClean(unjoinedBtn)).toBe(false);
  expect(renderAx(unjoinedBtn)).toContain('(no findings — coverage incomplete)');
  const syntheticChrome = {
    ...windowRead,
    ax: {
      ...windowRead.ax,
      elements: [
        { i: 0, parent: null, id: null, via: 'none', role: 'button', name: 'Navigate up', states: {}, interactive: true, native: { class: 'android.widget.ImageButton', actions: ['click'] } },
        { i: 1, parent: null, id: null, via: 'none', role: 'group', name: '', states: {}, interactive: true, native: { class: 'android.widget.ScrollView', actions: ['scrollForward'] } },
        el(2, 'button', 'Close', { parent: 1, id: 7, testId: 'named-btn', native: { class: 'android.widget.Button', actions: ['click'] } }),
      ],
    },
  };
  expect(axClean(syntheticChrome)).toBe(true);
});

test('tree --ax (android): axTree joins painted and aria-modal dialogs, discards mismatched state, and keeps findings when state fails', async () => {
  const stamp = { generation: 1, epoch: 1, incarnation: 1, clock: 0 };
  const plain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2] },
      { id: 2, parent: 1, props: {}, children: [5, 7, 20] },
      { id: 5, parent: 2, props: { testId: 'unnamed-btn' }, children: [] },
      { id: 7, parent: 2, props: { testId: 'named-btn' }, children: [] },
      { id: 20, parent: 2, props: { semanticTag: 'dialog', testId: 'painted-dialog' }, children: [23] },
      { id: 23, parent: 20, props: { testId: 'painted-close' }, children: [] },
    ],
  };
  const makeReply = (elements) => ({
    ...stamp,
    ax: {
      source: 'android', platform: 'Android 16 (API 36)', order: 'tree',
      coverage: { roots: ['window'], complete: true, visited: elements.length },
      modal: { present: false },
      elements,
    },
  });
  const dialogEls = [
    { i: 0, parent: null, id: 20, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } },
    { i: 1, parent: 0, id: 23, via: 'self', role: 'button', name: 'Done', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
    { i: 2, parent: null, id: 7, via: 'self', role: 'button', name: 'Close', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
  ];
  const makeSession = (elements, surface, { stateGen = 1, stateError = null, plainTree = plain, tagsGen = 1, axGen = 1, targetGen = 1, coverage = null, sheet = null } = {}) => ({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp, generation: tagsGen };
      if (req.op === 'state') {
        if (stateError) throw new Error(stateError);
        return { ...stamp, generation: stateGen, surface, bars: { sheet } };
      }
      if (req.ax) {
        const reply = { ...makeReply(structuredClone(elements)), generation: axGen };
        if (coverage) reply.ax.coverage = structuredClone(coverage);
        return reply;
      }
      if (req.target != null) {
        const hit = plainTree.nodes.find(n => n.id === req.target || n.props?.testId === req.target);
        return { ...stamp, generation: targetGen, roots: hit ? [hit.id] : [], nodes: hit ? [hit] : [] };
      }
      return structuredClone(plainTree);
    },
  });

  // Leaked background sibling is caught as outside-modal.
  const leaked = await axTree(makeSession(dialogEls, { kind: 'dialog', modal: true, node: 20 }));
  expect(leaked.ax.modal).toEqual({ present: true, element: 0, id: 20, by: 'surface' });
  expect(leaked.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'named-btn', 'platform']]);
  expect(axClean(leaked)).toBe(true);

  // Without the leaked sibling, the painted modal read is clean.
  const clean = await axTree(makeSession(dialogEls.slice(0, 2), { kind: 'dialog', modal: true, node: 20 }));
  expect(clean.ax.findings).toEqual([]);
  expect(axClean(clean)).toBe(true);

  // If the open modal's container emits no AX element (only its child does), or nothing of it at all, it cannot be
  // joined and coverage is incomplete.
  const unjoined = await axTree(makeSession([{ ...dialogEls[1], i: 0, parent: null }], { kind: 'dialog', modal: true, node: 20 }));
  expect(unjoined.ax.modal).toEqual({ present: true, id: 20, by: 'surface' });
  expect(axClean(unjoined)).toBe(false);
  expect(renderAx(unjoined)).toContain('(no findings — coverage incomplete)');
  const missedModal = await axTree(makeSession(dialogEls.slice(0, 2), { kind: 'dialog', modal: true, node: 999 }));
  expect(missedModal.ax.modal).toEqual({ present: true, id: 999, by: 'surface' });
  expect(axClean(missedModal)).toBe(false);

  // When plain tree, AX reply, and `state.surface` ALL match (gen 1) and only the final `tags` drifts to gen 2:
  // retain the matching surface so `outside-modal` is still caught alongside `spanned: true`.
  const tagsOnlyDrift = await axTree(makeSession(dialogEls, { kind: 'dialog', modal: true, node: 20 }, { stateGen: 1, tagsGen: 2 }));
  expect(tagsOnlyDrift.spanned).toBe(true);
  expect(tagsOnlyDrift.ax.modal).toEqual({ present: true, element: 0, id: 20, by: 'surface' });
  expect(tagsOnlyDrift.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'named-btn', 'platform']]);
  expect(axClean(tagsOnlyDrift)).toBe(false);

  // A generation mismatch on `state` discards the stale surface rather than joining gen-2 modal onto gen-1 elements.
  const spanned = await axTree(makeSession(dialogEls, { kind: 'dialog', modal: true, node: 20 }, { stateGen: 2, tagsGen: 2 }));
  expect(spanned.spanned).toBe(true);
  expect(spanned.ax.modal).toEqual({ present: false });
  expect(spanned.ax.findings).toEqual([]);
  expect(axClean(spanned)).toBe(false);

  // When plain tree and AX reply match (both gen 1) and only `state`/`tags` drift to gen 2, keep the gen-1 plain
  // tree join (`testId`, `exposed-hidden`), discard the drifted modal state, and retain `spanned: true`.
  const unnamedAndBtn = [
    { i: 0, parent: null, id: 5, via: 'self', role: 'button', name: '', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
    { i: 1, parent: null, id: 7, via: 'self', role: 'button', name: 'Close', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
  ];
  const inertBtnPlain = structuredClone(plain);
  inertBtnPlain.nodes[3].props = { testId: 'named-btn', inert: true };
  const stateDriftWithFinding = await axTree(makeSession(unnamedAndBtn, { kind: 'dialog', modal: true, node: 999 }, { plainTree: inertBtnPlain, stateGen: 2, tagsGen: 2 }));
  expect(stateDriftWithFinding.spanned).toBe(true);
  expect(stateDriftWithFinding.ax.modal).toEqual({ present: false });
  expect(stateDriftWithFinding.ax.findings.map(f => [f.kind, f.id, f.testId])).toEqual([['unnamed', 5, 'unnamed-btn'], ['exposed-hidden', 7, 'named-btn']]);
  expect(axClean(stateDriftWithFinding)).toBe(false);

  // When plain tree (gen 1) and AX reply (gen 2) do NOT match, drop stale plain-tree `testId`s while keeping raw findings.
  const axMismatch = await axTree(makeSession(unnamedAndBtn, { kind: 'dialog', modal: true, node: 999 }, { axGen: 2, stateGen: 2, tagsGen: 2 }));
  expect(axMismatch.spanned).toBe(true);
  expect(axMismatch.ax.modal).toEqual({ present: false });
  expect(axMismatch.ax.findings.map(f => [f.kind, f.id, f.testId])).toEqual([['unnamed', 5, undefined]]);
  expect(axClean(axMismatch)).toBe(false);

  // Targeted `tree --ax <target>` never silently widens to the whole screen when retries run out:
  // matching plain/target/AX stamps preserve target scope; mismatched stamps fail with an explicit scoped-read error.
  const scopedDrift = await axTree(makeSession(unnamedAndBtn, null, { stateGen: 2, tagsGen: 2 }), 'named-btn');
  expect(scopedDrift.spanned).toBe(true);
  expect(scopedDrift.ax.target).toBe(7);
  expect(scopedDrift.ax.elements.map(e => e.testId)).toEqual(['named-btn']);
  expect(scopedDrift.ax.findings).toEqual([]);
  await expect(axTree(makeSession(unnamedAndBtn, null, { axGen: 2, stateGen: 2, tagsGen: 2 }), 'named-btn')).rejects.toThrow(/target named-btn changed during the read/);
  await expect(axTree(makeSession(unnamedAndBtn, null, { targetGen: 2, stateGen: 2, tagsGen: 2 }), 'named-btn')).rejects.toThrow(/target named-btn changed during the read/);

  // If `state` fails, keep the tree and its findings (e.g. unnamed-btn) and mark modal coverage incomplete.
  const stateFailed = await axTree(makeSession(unnamedAndBtn, null, { stateError: 'state failed' }));
  expect(stateFailed.spanned).toBeUndefined();
  expect(stateFailed.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'unnamed-btn']]);
  expect(axClean(stateFailed)).toBe(false);
  expect(stateFailed.ax.coverage.complete).toBe(false);
  expect(stateFailed.ax.coverage.excluded).toEqual([{ root: 'modal', reason: 'modal state could not be read, so outside-modal cannot be judged' }]);

  // Authored `aria-modal=true` without observed platform modality (bare dialog or modeless popover) preserves
  // `modal.present: false` (never flags live siblings) and reports uncertainty rather than clean coverage.
  const ariaModalPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2] },
      { id: 2, parent: 1, props: {}, children: [7, 20] },
      { id: 7, parent: 2, props: { testId: 'named-btn' }, children: [] },
      { id: 20, parent: 2, props: { accessibilityRole: 'dialog', accessibilityModal: true, testId: 'aria-dialog' }, children: [23] },
      { id: 23, parent: 20, props: { testId: 'painted-close' }, children: [] },
    ],
  };
  const popoverAria = await axTree(makeSession(dialogEls, { kind: 'popover', modal: false, node: 20 }, { plainTree: ariaModalPlain }));
  expect(popoverAria.ax.modal).toEqual({ present: false });
  expect(popoverAria.ax.findings).toEqual([]);
  expect(axClean(popoverAria)).toBe(false);
  expect(renderAx(popoverAria)).toContain('(no findings — coverage incomplete)');
  const bareAria = await axTree(makeSession(dialogEls, null, { plainTree: ariaModalPlain }));
  expect(bareAria.ax.modal).toEqual({ present: false });
  expect(bareAria.ax.findings).toEqual([]);
  expect(axClean(bareAria)).toBe(false);
  // Targeting the background button beside a bare `aria-modal="true"` dialog preserves incomplete modal coverage.
  const targetedAria = await axTree(makeSession(dialogEls, null, { plainTree: ariaModalPlain }), 'named-btn');
  expect(targetedAria.ax.modal).toEqual({ present: false });
  expect(targetedAria.ax.elements.map(e => e.id)).toEqual([7]);
  expect(axClean(targetedAria)).toBe(false);
  expect(axClean(JSON.parse(JSON.stringify(targetedAria)))).toBe(false);
  expect(targetedAria.ax.coverage.excluded).toEqual([{ root: 'modal', reason: 'aria-modal is declared without platform modality, so outside-modal cannot be judged' }]);
  expect(renderAx(targetedAria)).toContain('(no findings — coverage incomplete)');

  // An `aria-hidden` modal is disqualified from claiming modality; only `exposed-hidden` fires on leaked descendants.
  const hiddenModalPlain = structuredClone(ariaModalPlain);
  hiddenModalPlain.nodes[3].props.accessibilityElementsHidden = true;
  const hiddenModal = await axTree(makeSession(dialogEls, null, { plainTree: hiddenModalPlain }));
  expect(hiddenModal.ax.modal).toEqual({ present: false });
  expect(hiddenModal.ax.findings.map(f => [f.kind, f.testId])).toEqual([['exposed-hidden', 'aria-dialog']]);

  // The presenter's top sheet (`state.bars.sheet`: a pushed route inside a tab's modal stack) is the Android modal
  // boundary even when `state.surface` is null and no element is emitted for the route container.
  const tabbedSheetPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'step2' }, children: [2, 3, 4] },
      { id: 2, parent: 1, props: { accessibilityRole: 'tablist' }, children: [5, 6] },
      { id: 5, parent: 2, props: { accessibilityRole: 'tab', accessibilityControls: 'p1' }, children: [] },
      { id: 6, parent: 2, props: { accessibilityRole: 'tab', accessibilityControls: 'p2' }, children: [] },
      { id: 3, parent: 1, props: { accessibilityRole: 'tabpanel', id: 'p1' }, inactive: true, hidden: true, children: [8] },
      { id: 8, parent: 3, props: { navigationKey: 'a', navigationPresentation: 'modal' }, inactive: true, hidden: true, children: [] },
      { id: 4, parent: 1, props: { accessibilityRole: 'tabpanel', id: 'p2' }, children: [9, 10, 11] },
      { id: 9, parent: 4, props: { navigationKey: 'home' }, inactive: true, children: [7] },
      { id: 7, parent: 9, props: { testId: 'covered-btn' }, inactive: true, children: [] },
      { id: 10, parent: 4, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, inactive: true, hidden: true, children: [] },
      { id: 11, parent: 4, props: { navigationKey: 'step2' }, children: [23] },
      { id: 23, parent: 11, props: { testId: 'step2-done' }, children: [] },
    ],
  };
  const step2Clean = await axTree(makeSession([dialogEls[1]], null, { plainTree: tabbedSheetPlain, sheet: 11 }));
  expect(step2Clean.ax.modal).toEqual({ present: true, id: 11, by: 'sheet' });
  expect(step2Clean.ax.findings).toEqual([]);
  expect(axClean(step2Clean)).toBe(true);
  const step2Leak = await axTree(makeSession([dialogEls[1], { ...dialogEls[2], i: 1 }], null, { plainTree: tabbedSheetPlain, sheet: 11 }));
  expect(step2Leak.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'covered-btn', 'sheet']]);
  // With no top sheet reported, a modal route in an unselected tab claims no modality.
  const closedTabPlain = structuredClone(tabbedSheetPlain);
  closedTabPlain.nodes[0].props.navigationKey = 'home';
  closedTabPlain.nodes[7].inactive = false;
  closedTabPlain.nodes[8].inactive = false;
  const closedTab = await axTree(makeSession([{ ...dialogEls[2], i: 0 }], null, { plainTree: closedTabPlain }));
  expect(closedTab.ax.modal).toEqual({ present: false });
  expect(closedTab.ax.findings).toEqual([]);
  expect(axClean(closedTab)).toBe(true);

  // Hosted views present in plain tree under `display: none` (not omitted by the Android reader) stay clean;
  // reader-reported `coverage.excluded` entries keep whole-screen reads incomplete while `expect name` scopes
  // hosted exclusions by owning view ID so unrelated siblings pass and self/ancestor/descendant/unscoped gaps fail.
  const displayNoneHostedPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, type: 'View', props: { testId: 'root-wrap' }, children: [2, 30, 31, 32] },
      { id: 2, parent: 1, type: 'Pressable', props: { testId: 'named-btn' }, children: [] },
      { id: 30, parent: 1, type: 'WebView', props: { src: 'https://embed.test/a', testId: 'frame-box' }, children: [] },
      { id: 31, parent: 1, type: 'NativeView', props: { nativeViewModuleName: 'map-view', testId: 'map-box' }, children: [] },
      { id: 32, parent: 1, type: 'View', props: { hatch: 'avatar', testId: 'hatch-box' }, children: [33] },
      { id: 33, parent: 32, type: 'Pressable', props: { testId: 'hatch-child' }, children: [] },
    ],
  };
  const hiddenHostedClean = await axTree(makeSession([{ ...dialogEls[2], i: 0, id: 2 }], null, { plainTree: displayNoneHostedPlain }));
  expect(axClean(hiddenHostedClean)).toBe(true);
  const frameCov = { roots: ['window'], complete: false, visited: 1, excluded: [{ frame: 'https://embed.test/a', id: 30, reason: 'hosted WebView is not read by tree --ax' }] };
  const rootCov = { roots: ['window'], complete: false, visited: 1, excluded: [{ root: 'native-view:map-view', id: 31, reason: 'hosted native view is not read by tree --ax' }] };
  const hatchCov = { roots: ['window'], complete: false, visited: 1, excluded: [{ root: 'hatch:avatar', id: 32, reason: 'hosted hatch view is not read by tree --ax' }] };
  const readerSession = (coverage, els = [{ ...dialogEls[2], i: 0, id: 2 }]) => makeSession(els, null, { plainTree: displayNoneHostedPlain, coverage });
  const byTestId = (ns, t) => ns.find(n => n.props?.testId === t);
  expect(axClean(await axTree(readerSession(frameCov)))).toBe(false);
  expect(axClean(await axTree(readerSession(rootCov)))).toBe(false);
  expect(await nameExpectation(readerSession(frameCov), { target: 'named-btn', value: 'Close' }, byTestId)).toBeNull();
  expect(await nameExpectation(readerSession(rootCov), { target: 'named-btn', value: 'Close' }, byTestId)).toBeNull();
  expect(await nameExpectation(readerSession(hatchCov), { target: 'named-btn', value: 'Close' }, byTestId)).toBeNull();
  expect(await nameExpectation(readerSession(rootCov), { target: 'map-box', value: 'Map' }, byTestId)).toContain('hosted native view');
  expect(await nameExpectation(readerSession(hatchCov), { target: 'hatch-child', value: 'Edit' }, byTestId)).toContain('hosted hatch view');
  expect(await nameExpectation(readerSession(rootCov), { target: 'root-wrap', value: 'Root' }, byTestId)).toContain('hosted native view');
  expect(await nameExpectation(readerSession({ ...rootCov, excluded: [{ root: 'native-view:map-view', reason: 'hosted native view is not read by tree --ax' }] }), { target: 'named-btn', value: 'Close' }, byTestId)).toContain('hosted native view');
  expect(await nameExpectation(readerSession({ ...rootCov, excludedMore: 1 }), { target: 'named-btn', value: 'Close' }, byTestId)).toContain('1 more excluded views');

  // Sheet with exposed route container (`element: 0`) AND top-level projected sheet bar button (`parent: null`) stays clean,
  // while a leaked covered-route button still flags `outside-modal`.
  const barSheetPlain = structuredClone(tabbedSheetPlain);
  barSheetPlain.nodes[11].children.push(24);
  barSheetPlain.nodes.push({ id: 24, parent: 11, props: { testId: 'sheet-bar-btn' }, children: [] });
  const barSheetEls = [
    { i: 0, parent: null, id: 11, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } },
    { i: 1, parent: 0, id: 23, via: 'self', role: 'button', name: 'Done', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
    { i: 2, parent: null, id: 24, via: 'self', role: 'button', name: 'Cancel', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } },
  ];
  const barSheetClean = await axTree(makeSession(barSheetEls, null, { plainTree: barSheetPlain, sheet: 11 }));
  expect(barSheetClean.ax.modal).toEqual({ present: true, element: 0, id: 11, by: 'sheet' });
  expect(barSheetClean.ax.findings).toEqual([]);
  expect(axClean(barSheetClean)).toBe(true);
  const barSheetLeak = await axTree(makeSession([...barSheetEls, { ...dialogEls[2], i: 3 }], null, { plainTree: barSheetPlain, sheet: 11 }));
  expect(barSheetLeak.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'covered-btn', 'sheet']]);

  // Unjoined element during an open navigation sheet is reported as unjoined coverage, not a false outside-modal.
  const sheetWithUnjoined = await axTree(makeSession([
    { ...dialogEls[1], i: 0 },
    { ...dialogEls[2], i: 1, id: 999 },
  ], null, { plainTree: tabbedSheetPlain, sheet: 11 }));
  expect(sheetWithUnjoined.ax.findings).toEqual([]);
  expect(axClean(sheetWithUnjoined)).toBe(false);

  // When `state` fails on a screen with an open navigation sheet, report modal state unread instead of guessing.
  const sheetStateFailed = await axTree(makeSession([dialogEls[1]], null, { plainTree: tabbedSheetPlain, stateError: 'state failed' }));
  expect(sheetStateFailed.ax.modal).toEqual({ present: false });
  expect(sheetStateFailed.ax.coverage.excluded).toEqual([{ root: 'modal', reason: 'modal state could not be read, so outside-modal cannot be judged' }]);
  expect(axClean(sheetStateFailed)).toBe(false);

  // Root-level non-modal painted popover open over an active sheet attaches `presented: [node]` so popover elements
  // stay above the sheet while covered-route leaks are still flagged `outside-modal`.
  const rootPopSheetPlain = structuredClone(tabbedSheetPlain);
  rootPopSheetPlain.nodes[0].children.push(30);
  rootPopSheetPlain.nodes.push(
    { id: 30, parent: 1, props: { popover: 'auto', testId: 'root-pop' }, children: [31] },
    { id: 31, parent: 30, props: { testId: 'pop-btn' }, children: [] },
  );
  const popEl = { i: 1, parent: null, id: 31, via: 'self', role: 'button', name: 'Share', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } };
  const sheetWithPop = await axTree(makeSession([{ ...dialogEls[1], i: 0, parent: null }, popEl], { kind: 'popover', modal: false, node: 30 }, { plainTree: rootPopSheetPlain, sheet: 11 }));
  expect(sheetWithPop.ax.modal).toEqual({ present: true, id: 11, by: 'sheet', presented: [30] });
  expect(sheetWithPop.ax.findings).toEqual([]);
  expect(axClean(sheetWithPop)).toBe(true);
  const sheetWithPopLeak = await axTree(makeSession([{ ...dialogEls[1], i: 0, parent: null }, popEl, { ...dialogEls[2], i: 2, parent: null }], { kind: 'popover', modal: false, node: 30 }, { plainTree: rootPopSheetPlain, sheet: 11 }));
  expect(sheetWithPopLeak.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'covered-btn', 'sheet']]);

  // Two `popover="manual"` panels open above the sheet (`state.surface.open`) are both presented above it; once the
  // presenter reports `30` closed, the button the reader still exposes from it is outside the modal.
  const twoPopSheetPlain = structuredClone(rootPopSheetPlain);
  twoPopSheetPlain.nodes[0].children.push(32);
  twoPopSheetPlain.nodes.push(
    { id: 32, parent: 1, props: { popover: 'manual', testId: 'second-pop' }, children: [33] },
    { id: 33, parent: 32, props: { testId: 'second-btn' }, children: [] },
  );
  twoPopSheetPlain.nodes.find(n => n.id === 30).props.popover = 'manual';
  const secondPopEl = { i: 2, parent: null, id: 33, via: 'self', role: 'button', name: 'Pin', states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } };
  const manual = (node, serial) => ({ kind: 'popover', modal: false, node, serial });
  const twoOpen = { kind: 'popover', modal: false, node: 32, open: [manual(30, 1), manual(32, 2)] };
  const twoManualOverSheet = await axTree(makeSession([{ ...dialogEls[1], i: 0, parent: null }, popEl, secondPopEl], twoOpen, { plainTree: twoPopSheetPlain, sheet: 11 }));
  expect(twoManualOverSheet.ax.modal).toEqual({ present: true, id: 11, by: 'sheet', presented: [30, 32] });
  expect(twoManualOverSheet.ax.findings).toEqual([]);
  expect(axClean(twoManualOverSheet)).toBe(true);
  const oneClosed = await axTree(makeSession([{ ...dialogEls[1], i: 0, parent: null }, popEl, secondPopEl], { ...twoOpen, open: [manual(32, 2)] }, { plainTree: twoPopSheetPlain, sheet: 11 }));
  expect(oneClosed.ax.modal).toEqual({ present: true, id: 11, by: 'sheet', presented: [32] });
  expect(oneClosed.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'pop-btn', 'sheet']]);
  expect(axClean(oneClosed)).toBe(true);
});

test('tree --ax (android): keyed dialog iframes, surface stability across walks, incomplete sheet chains, and targeted sheet coverage', async () => {
  const stamp = { generation: 1, epoch: 1, incarnation: 1, clock: 0 };
  const makeReply = elements => ({
    ...stamp,
    ax: {
      source: 'android', platform: 'Android 16 (API 36)', order: 'tree',
      coverage: { roots: ['window'], complete: true, visited: elements.length },
      modal: { present: false },
      elements,
    },
  });
  const btn = (i, id, name, parent = null) => ({ i, parent, id, via: 'self', role: 'button', name, states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } });
  const makeSession = (elements, surface, plainTree, sheet = null) => {
    let stateCalls = 0;
    return {
      carrier: { host: 'android' },
      async op(req) {
        if (req.op === 'tags') return { ...stamp };
        if (req.op === 'state') {
          const s = typeof surface === 'function' ? surface(stateCalls++) : surface;
          return { ...stamp, surface: s, bars: { sheet } };
        }
        if (req.ax) return makeReply(structuredClone(typeof elements === 'function' ? elements() : elements));
        if (req.target != null) {
          const hit = plainTree.nodes.find(n => n.id === req.target || n.props?.testId === req.target);
          return { ...stamp, roots: hit ? [hit.id] : [], nodes: hit ? [hit] : [] };
        }
        return structuredClone(plainTree);
      },
    };
  };

  // 1. Keyed modal dialog (`dialog navigationKey="sheet" navigationPresentation="modal"`), the top sheet, under
  // `state.surface === null`: it is the modal boundary, and reader-reported omitted WebView coverage is kept.
  const keyedDialogPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [7] },
      { id: 7, parent: 2, props: { testId: 'home-btn' }, inactive: true, children: [] },
      { id: 10, parent: 1, props: { semanticTag: 'dialog', navigationKey: 'sheet', navigationPresentation: 'modal', testId: 'sheet' }, children: [30, 23] },
      { id: 30, parent: 10, type: 'WebView', props: { src: 'https://embed.test/sheet', testId: 'guest' }, children: [] },
      { id: 23, parent: 10, props: { testId: 'done' }, children: [] },
    ],
  };
  const openKeyedDialog = await axTree(makeSession([btn(0, 23, 'Done')], null, keyedDialogPlain, 10));
  expect(openKeyedDialog.ax.modal).toEqual({ present: true, id: 10, by: 'sheet' });
  expect(axClean(openKeyedDialog)).toBe(true);
  const closedKeyedDialogPlain = structuredClone(keyedDialogPlain);
  closedKeyedDialogPlain.nodes[0].props.navigationKey = 'home';
  delete closedKeyedDialogPlain.nodes[1].inactive;
  delete closedKeyedDialogPlain.nodes[2].inactive;
  closedKeyedDialogPlain.nodes[3].hidden = true;
  const closedKeyedDialog = await axTree(makeSession([btn(0, 7, 'Home')], null, closedKeyedDialogPlain));
  expect(axClean(closedKeyedDialog)).toBe(true);

  // 2. Surface identity changes across the AX walk with identical runner stamps (painted dialog dismissed mid-walk):
  // retry until stable, or mark `spanned` while retaining independently established findings.
  const dialogPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2] },
      { id: 2, parent: 1, props: {}, children: [5, 7, 20] },
      { id: 5, parent: 2, props: { testId: 'unnamed-btn' }, children: [] },
      { id: 7, parent: 2, props: { testId: 'named-btn' }, children: [] },
      { id: 20, parent: 2, props: { semanticTag: 'dialog', testId: 'painted-dialog' }, children: [23] },
      { id: 23, parent: 20, props: { testId: 'painted-close' }, children: [] },
    ],
  };
  const dialogSurface = { kind: 'dialog', modal: true, node: 20 };
  const dialogWithLeak = [
    { i: 0, parent: null, id: 20, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } },
    btn(1, 23, 'Done', 0),
    btn(2, 7, 'Close'),
  ];
  // Alternating open before walk -> null after walk on all 3 attempts (same stamps): never reports clean; retains unnamed.
  const dismissedAll = await axTree(makeSession([...dialogWithLeak, btn(3, 5, '')], i => (i % 2 === 0 ? dialogSurface : null), dialogPlain));
  expect(dismissedAll.spanned).toBe(true);
  expect(axClean(dismissedAll)).toBe(false);
  expect(dismissedAll.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'unnamed-btn']]);
  // Without an unnamed control, dismissing the dialog mid-walk still never reports clean.
  const dismissedLeakOnly = await axTree(makeSession(dialogWithLeak, i => (i % 2 === 0 ? dialogSurface : null), dialogPlain));
  expect(dismissedLeakOnly.spanned).toBe(true);
  expect(axClean(dismissedLeakOnly)).toBe(false);
  // Transient surface change on attempt 1 retries and catches `outside-modal` once surface stabilizes on attempt 2.
  const surfaces = [null, dialogSurface, dialogSurface, dialogSurface];
  const stabilized = await axTree(makeSession(dialogWithLeak, i => surfaces[i] ?? dialogSurface, dialogPlain));
  expect(stabilized.spanned).toBeUndefined();
  expect(axClean(stabilized)).toBe(true);
  expect(stabilized.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'named-btn', 'platform']]);

  // 3. Incomplete `ax.intent` ancestor chain for a sheet descendant keeps coverage incomplete without falsely
  // flagging the descendant as `outside-modal`, while a completely joined sibling outside the sheet still flags.
  const brokenIntentReply = {
    ...stamp,
    ax: {
      source: 'android', platform: 'Android 16 (API 36)', order: 'tree',
      coverage: { roots: ['window'], complete: true, visited: 2 },
      modal: { present: true, id: 10, by: 'sheet' },
      elements: [
        { i: 0, parent: null, id: 22, via: 'self', role: 'StaticText', name: 'Sheet', states: {}, interactive: false, native: { class: 'android.widget.TextView', actions: [] }, testId: 'sheet-title' },
        { ...btn(1, 23, 'Save'), testId: 'save' },
      ],
      intent: { 1: {}, 10: { parent: 1 }, 22: { parent: 10, testId: 'sheet-title' }, 23: { parent: 15, testId: 'save' } },
    },
  };
  expect(axFindings(brokenIntentReply)).toEqual([]);
  expect(axClean(brokenIntentReply)).toBe(false);
  // Adding a completely joined sibling outside the sheet still catches that real leak.
  const brokenWithLeak = structuredClone(brokenIntentReply);
  brokenWithLeak.ax.elements.push({ ...btn(2, 7, 'Behind'), testId: 'home-btn' });
  brokenWithLeak.ax.intent[2] = { parent: 1 };
  brokenWithLeak.ax.intent[7] = { parent: 2, testId: 'home-btn' };
  expect(axFindings(brokenWithLeak).map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'home-btn', 'sheet']]);
  expect(axClean(brokenWithLeak)).toBe(false);

  // 4. Targeting a background button correctly hidden by an active sheet preserves the whole-walk sheet join verdict.
  const sheetPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [7] },
      { id: 7, parent: 2, props: { testId: 'home-btn' }, inactive: true, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [23] },
      { id: 23, parent: 10, props: { testId: 'sheet-done' }, children: [] },
    ],
  };
  const hiddenTarget = await axTree(makeSession([btn(0, 23, 'Done')], null, sheetPlain, 10), 'home-btn');
  expect(hiddenTarget.ax.target).toBe(7);
  expect(hiddenTarget.ax.elements).toEqual([]);
  expect(hiddenTarget.ax.findings).toEqual([]);
  expect(axClean(hiddenTarget)).toBe(true);
  expect(axClean(JSON.parse(JSON.stringify(hiddenTarget)))).toBe(true);
  expect(renderAx(hiddenTarget)).not.toContain('(no findings — coverage incomplete)');
  // When the whole walk failed to join the sheet, targeting the hidden background button still reports incomplete coverage.
  const unjoinedTarget = await axTree(makeSession([], null, sheetPlain, 10), 'home-btn');
  expect(unjoinedTarget.ax.target).toBe(7);
  expect(axClean(unjoinedTarget)).toBe(false);
  expect(renderAx(unjoinedTarget)).toContain('(no findings — coverage incomplete)');
  // When the targeted background button actually leaks, targeting it keeps the `outside-modal` finding cleanly.
  const leakedTarget = await axTree(makeSession([btn(0, 23, 'Done'), btn(1, 7, 'Behind')], null, sheetPlain, 10), 'home-btn');
  expect(leakedTarget.ax.target).toBe(7);
  expect(leakedTarget.ax.findings.map(f => [f.kind, f.testId, f.basis])).toEqual([['outside-modal', 'home-btn', 'sheet']]);
  expect(axClean(leakedTarget)).toBe(true);
});

test('tree --ax (web): spanned read preserves DOM snapshot testId for untargeted verify.accept and still refuses widening targeted reads', async () => {
  const unnamedBtn = { nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: '' }, backendDOMNodeId: 100, childIds: [] };
  const snapshot = {
    strings: ['data-agent-view', '1', 'data-testid', 'play', 'BUTTON'],
    documents: [{
      nodes: { backendNodeId: [100], attributes: [[0, 1, 2, 3]], parentIndex: [-1], nodeType: [1], nodeName: [4] },
      layout: { nodeIndex: [], bounds: [] },
    }],
  };
  const makeWeb = () => {
    const stamps = [
      { nonce: 1, generation: 1, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 2, epoch: 1, incarnation: 1, clock: 0 },
      { nonce: 1, generation: 2, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 3, epoch: 1, incarnation: 1, clock: 0 },
      { nonce: 1, generation: 3, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 4, epoch: 1, incarnation: 1, clock: 0 },
    ];
    let gen = 0;
    return {
      carrier: {
        host: 'web', browser: 'chrome', axEnabled: 'Chrome 1',
        async evaluate() { return 'Chrome/1'; },
        async call(m) { return m === 'Accessibility.getFullAXTree' ? { nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: ['b'] }, unnamedBtn] } : snapshot; },
        async ask() { return stamps.shift(); },
      },
      async op(req) {
        const g = req.target != null ? gen : ++gen;
        return req.target != null
          ? { generation: g, epoch: 1, incarnation: 1, roots: [1], nodes: [{ id: 1, props: { testId: 'play' }, children: [] }] }
          : { generation: g, epoch: 1, incarnation: 1, nodes: [{ id: 1, props: { testId: 'play' }, children: [] }] };
      },
    };
  };
  const untargeted = await axTree(makeWeb());
  expect(untargeted.spanned).toBe(true);
  expect(untargeted.ax.elements[0].testId).toBe('play');
  expect(untargeted.ax.findings.map(f => [f.kind, f.id, f.testId])).toEqual([['unnamed', 1, 'play']]);
  expect(axClean(untargeted)).toBe(false);
  await expect(axTree(makeWeb(), 'play')).rejects.toThrow(/target play changed during the read/);
});

const STAMP = { generation: 1, epoch: 1, incarnation: 1, clock: 0 };
const androidBtn = (i, id, name, parent = null) => ({ i, parent, id, via: 'self', role: 'button', name, states: {}, interactive: true, native: { class: 'android.widget.Button', actions: ['click'] } });
const androidGrp = (i, id, parent = null) => ({ i, parent, id, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } });
const androidWin = (elements, extra = {}) => ({
  ...STAMP,
  ax: { source: 'android', platform: 'Android 16 (API 36)', order: 'tree', coverage: { roots: ['window'], complete: true, visited: elements.length }, modal: { present: false }, elements, ...extra },
});
const spannedChrome = ({ axNodes, snapshot, plainNodes, nonces = [1, 1] }) => {
  const stamps = Array.from({ length: 6 }, (_, i) => ({ nonce: nonces[i % 2], generation: Math.floor((i + 1) / 2) + 1, epoch: 1, incarnation: 1, clock: 0 }));
  let gen = 0;
  return axTree({
    carrier: {
      host: 'web', browser: 'chrome', axEnabled: 'Chrome 1',
      async evaluate() { return 'Chrome/1'; },
      async ask() { return stamps.shift(); },
      async call(m) { return m === 'Accessibility.getFullAXTree' ? { nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: axNodes.map(n => n.nodeId) }, ...axNodes] } : snapshot; },
    },
    async op() { return { generation: ++gen, epoch: 1, incarnation: 1, nodes: structuredClone(plainNodes) }; },
  });
};

test('tree --ax: surface/window disagreement, spanned Chrome corroboration, aria-hidden nav roots, and targeted broken sheet ancestry', async () => {
  const stamp = STAMP, btn = androidBtn, winReply = androidWin;

  // 1. Android open surface window in state vs page-window-only AX reply: retries, then retains page findings + note if persistent.
  const pagePlain = { ...stamp, nodes: [{ id: 1, parent: null, props: {}, children: [2, 3] }, { id: 2, parent: 1, props: { testId: 'ok' }, children: [] }, { id: 3, parent: 1, props: { testId: 'blank' }, children: [] }] };
  let persistentCalls = 0;
  const persistentAlert = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: { serial: 1, kind: 'alert', node: 13 } };
      if (req.ax) { persistentCalls++; return winReply([btn(0, 2, 'Ok'), btn(1, 3, '')]); }
      return structuredClone(pagePlain);
    },
  });
  expect(persistentCalls).toBe(2);
  expect(persistentAlert.spanned).toBeUndefined();
  expect(persistentAlert.ax.coverage.complete).toBe(false);
  expect(persistentAlert.ax.coverage.excluded).toEqual([{ root: 'surface', reason: 'open alert window was not walked by tree --ax' }]);
  expect(persistentAlert.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'blank']]);
  expect(axClean(persistentAlert)).toBe(false);
  // Transient disagreement: second attempt walks the alert surface window (rooted at node 13) and reads its buttons.
  let transientCalls = 0;
  const transientAlert = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: { serial: 1, kind: 'alert', node: 13 } };
      if (req.ax) {
        return ++transientCalls === 1
          ? winReply([btn(0, 2, 'Ok')])
          : winReply([androidGrp(0, 13), btn(1, 16, '', 0)], { coverage: { roots: ['surface window'], complete: true, visited: 2 }, modal: { present: true, by: 'window' } });
      }
      return { ...stamp, nodes: [...pagePlain.nodes, { id: 13, parent: 1, props: { semanticTag: 'dialog', testId: 'confirm' }, children: [16] }, { id: 16, parent: 13, props: { testId: 'alert-ok' }, children: [] }] };
    },
  });
  expect(transientCalls).toBe(2);
  expect(transientAlert.ax.coverage.roots).toEqual(['surface window']);
  expect(transientAlert.ax.coverage.excluded).toBeUndefined();
  expect(transientAlert.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'alert-ok']]);
  expect(axClean(transientAlert)).toBe(false);

  // 2 & 3. Spanned Chrome reads corroborate testId and hidden ancestry across plain + snapshot (same document only).
  const mutatedTestId = await spannedChrome({
    axNodes: [{ nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: '' }, backendDOMNodeId: 100, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', 'data-testid', 'approved', 'BUTTON'], documents: [{ nodes: { backendNodeId: [100], attributes: [[0, 1, 2, 3]], parentIndex: [-1], nodeType: [1], nodeName: [4] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: { testId: 'action' }, children: [] }],
  });
  expect(mutatedTestId.spanned).toBe(true);
  expect(mutatedTestId.ax.elements[0].testId).toBeUndefined();
  expect(mutatedTestId.ax.findings.map(f => [f.kind, f.id, f.testId])).toEqual([['unnamed', 1, undefined]]);
  // Cross-document reload drops testId even when both documents happen to use the same id and testId.
  const reloadedTestId = await spannedChrome({
    axNodes: [{ nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: '' }, backendDOMNodeId: 100, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', 'data-testid', 'approved', 'BUTTON'], documents: [{ nodes: { backendNodeId: [100], attributes: [[0, 1, 2, 3]], parentIndex: [-1], nodeType: [1], nodeName: [4] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: { testId: 'approved' }, children: [] }],
    nonces: [1, 2],
  });
  expect(reloadedTestId.ax.findings.map(f => [f.kind, f.id, f.testId])).toEqual([['unnamed', 1, undefined]]);
  // Exposed button marked aria-hidden (or inert) in both plain and snapshot keeps exposed-hidden alongside spanned.
  const hiddenSave = await spannedChrome({
    axNodes: [{ nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: 'Save' }, backendDOMNodeId: 100, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', '2', 'aria-hidden', 'true', 'data-testid', 'save', 'DIV', 'BUTTON'], documents: [{ nodes: { backendNodeId: [99, 100], attributes: [[0, 1, 3, 4], [0, 2, 5, 6]], parentIndex: [-1, 0], nodeType: [1, 1], nodeName: [7, 8] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: { accessibilityElementsHidden: true }, children: [2] }, { id: 2, parent: 1, props: { testId: 'save' }, children: [] }],
  });
  expect(hiddenSave.spanned).toBe(true);
  expect(hiddenSave.ax.findings.map(f => [f.kind, f.testId, f.under])).toEqual([['exposed-hidden', 'save', 1]]);
  // Snapshot-only or plain-only aria-hidden is not corroborated and does not falsely fire exposed-hidden.
  const snapOnlyHidden = await spannedChrome({
    axNodes: [{ nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: 'Save' }, backendDOMNodeId: 100, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', '2', 'aria-hidden', 'true', 'data-testid', 'save', 'DIV', 'BUTTON'], documents: [{ nodes: { backendNodeId: [99, 100], attributes: [[0, 1, 3, 4], [0, 2, 5, 6]], parentIndex: [-1, 0], nodeType: [1, 1], nodeName: [7, 8] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: {}, children: [2] }, { id: 2, parent: 1, props: { testId: 'save' }, children: [] }],
  });
  expect(snapOnlyHidden.spanned).toBe(true);
  expect(snapOnlyHidden.ax.findings).toEqual([]);
  // Corroborated inert ancestor (boolean HTML attribute with empty string value in DOMSnapshot) also fires exposed-hidden.
  const inertSave = await spannedChrome({
    axNodes: [{ nodeId: 'b', ignored: false, role: { value: 'button' }, name: { value: 'Save' }, backendDOMNodeId: 100, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', '2', 'inert', '', 'data-testid', 'save', 'DIV', 'BUTTON'], documents: [{ nodes: { backendNodeId: [99, 100], attributes: [[0, 1, 3, 4], [0, 2, 5, 6]], parentIndex: [-1, 0], nodeType: [1, 1], nodeName: [7, 8] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: { inert: true }, children: [2] }, { id: 2, parent: 1, props: { testId: 'save' }, children: [] }],
  });
  expect(inertSave.ax.findings.map(f => [f.kind, f.testId, f.under])).toEqual([['exposed-hidden', 'save', 1]]);

  // 4. The top sheet under an aria-hidden navigation root, which the reader leaves out, cannot be joined: incomplete.
  const hiddenNavPlain = {
    ...stamp,
    nodes: [
      { id: 0, parent: null, props: {}, children: [1, 99] },
      { id: 1, parent: 0, props: { navigationBack: 'back', navigationKey: 'sheet', accessibilityElementsHidden: true }, children: [2, 10] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [23] },
      { id: 23, parent: 10, props: { testId: 'sheet-done' }, children: [] },
      { id: 99, parent: 0, props: { testId: 'outside-btn' }, children: [] },
    ],
  };
  const hiddenNav = await axTree({
    carrier: { host: 'android' },
    async op(req) { return req.op === 'tags' ? { ...stamp } : req.op === 'state' ? { ...stamp, surface: null, bars: { sheet: 10 } } : req.ax ? winReply([btn(0, 99, 'Outside')]) : structuredClone(hiddenNavPlain); },
  });
  expect(hiddenNav.ax.modal).toEqual({ present: true, id: 10, by: 'sheet' });
  expect(axClean(hiddenNav)).toBe(false);
  expect(axCoverageGaps(hiddenNav.ax)).toEqual(['the open modal could not be joined, so outside-modal cannot be judged']);

  // 5. Targeted Android read preserves incomplete sheet-ancestry verdict and reason when an ancestor above the sheet is missing.
  const brokenAboveSheetPlain = {
    ...stamp,
    nodes: [
      { id: 0, parent: null, props: {}, children: [2] },
      { id: 2, parent: 0, props: { testId: 'bg-btn' }, children: [] },
      { id: 1, parent: 99, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [10] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [23] },
      { id: 23, parent: 10, props: { testId: 'sheet-done' }, children: [] },
    ],
  };
  const makeBrokenSheetDriver = elements => ({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { sheet: 10 } };
      if (req.ax) return winReply(structuredClone(elements));
      if (req.target != null) return { ...stamp, roots: [2], nodes: [brokenAboveSheetPlain.nodes[1]] };
      return structuredClone(brokenAboveSheetPlain);
    },
  });
  for (const elements of [
    [btn(0, 23, 'Done'), btn(1, 2, 'Background')],
    [{ i: 0, parent: null, id: 10, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } }, btn(1, 23, 'Done', 0), btn(2, 2, 'Background')],
  ]) {
    const whole = await axTree(makeBrokenSheetDriver(elements));
    expect(whole.ax.findings).toEqual([]);
    expect(axClean(whole)).toBe(false);
    expect(axCoverageGaps(whole.ax)).toContain('the open sheet ancestor chain is incomplete, so outside-modal cannot be judged');
    const targeted = await axTree(makeBrokenSheetDriver(elements), 'bg-btn');
    expect(targeted.ax.target).toBe(2);
    expect(targeted.ax.findings).toEqual([]);
    expect(targeted.ax.modal.joined).toBe(false);
    expect(targeted.ax.modal.reason).toBe('the open sheet ancestor chain is incomplete, so outside-modal cannot be judged');
    expect(axClean(targeted)).toBe(false);
    expect(axClean(JSON.parse(JSON.stringify(targeted)))).toBe(false);
    expect(axCoverageGaps(targeted.ax)).toEqual(['the open sheet ancestor chain is incomplete, so outside-modal cannot be judged']);
    expect(renderAx(targeted)).toContain('(no findings — coverage incomplete)');
  }
  // Positive control: when sheet container is joined (`element: 0`) with complete ancestry, targeting a hidden background button stays clean.
  const completeElementSheetPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [7] },
      { id: 7, parent: 2, props: { testId: 'home-btn' }, inactive: true, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [23] },
      { id: 23, parent: 10, props: { testId: 'sheet-done' }, children: [] },
    ],
  };
  const completeElementTargeted = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { sheet: 10 } };
      if (req.ax) return winReply([{ i: 0, parent: null, id: 10, via: 'self', role: 'group', name: '', states: {}, interactive: false, native: { class: 'android.view.ViewGroup', actions: [] } }, btn(1, 23, 'Done', 0)]);
      if (req.target != null) return { ...stamp, roots: [7], nodes: [completeElementSheetPlain.nodes[2]] };
      return structuredClone(completeElementSheetPlain);
    },
  }, 'home-btn');
  expect(axClean(completeElementTargeted)).toBe(true);
  expect(axClean(JSON.parse(JSON.stringify(completeElementTargeted)))).toBe(true);
});

test('tree --ax: O(N) spanned Chrome corroboration, front-window bracketing, an aria-hidden popover above a sheet, and AX-parented target children', async () => {
  const stamp = STAMP, btn = androidBtn, grp = androidGrp, androidReply = androidWin;

  // 1. Spanned Chrome corroboration uses a shared O(N) parent index (linear Set.add on 500 vs 1,000 nested views;
  // zero Set.add when 0 AX elements are returned) and still corroborates hidden ancestors including reparented nodes.
  const measureNested = async (n, mode) => {
    const strings = ['data-agent-view', 'DIV', 'aria-hidden', 'true', ...Array.from({ length: n }, (_, i) => String(i + 1))];
    const snapshot = {
      strings,
      documents: [{
        nodes: {
          backendNodeId: Array.from({ length: n }, (_, i) => i + 1),
          attributes: Array.from({ length: n }, (_, i) => (i === 0 ? [0, i + 4, 2, 3] : [0, i + 4])),
          parentIndex: Array.from({ length: n }, (_, i) => i - 1),
          nodeType: Array.from({ length: n }, () => 1),
          nodeName: Array.from({ length: n }, () => 1),
        },
        layout: { nodeIndex: [], bounds: [] },
      }],
    };
    const plainNodes = Array.from({ length: n }, (_, i) => ({ id: i + 1, parent: i ? i : null, props: i === 0 ? { accessibilityElementsHidden: true } : {}, children: i + 1 < n ? [i + 2] : [] }));
    const axNodes = mode === 'empty' ? []
      : mode === 'leaf' ? [{ nodeId: 'leaf', ignored: false, role: { value: 'button' }, name: { value: 'Go' }, backendDOMNodeId: n, childIds: [] }]
      : Array.from({ length: n }, (_, i) => ({ nodeId: `n${i}`, ignored: false, role: { value: i === n - 1 ? 'button' : 'generic' }, name: { value: i === n - 1 ? 'Go' : '' }, backendDOMNodeId: i + 1, childIds: [] }));
    const stamps = [
      { nonce: 1, generation: 1, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 2, epoch: 1, incarnation: 1, clock: 0 },
      { nonce: 1, generation: 2, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 3, epoch: 1, incarnation: 1, clock: 0 },
      { nonce: 1, generation: 3, epoch: 1, incarnation: 1, clock: 0 }, { nonce: 1, generation: 4, epoch: 1, incarnation: 1, clock: 0 },
    ];
    let gen = 0, adds = 0;
    const origAdd = Set.prototype.add;
    Set.prototype.add = function (v) { adds++; return origAdd.call(this, v); };
    try {
      const res = await webAx({
        browser: 'chrome', axEnabled: 'Chrome 1',
        async call(m) { return m === 'Accessibility.getFullAXTree' ? { nodes: [{ nodeId: 'r', role: { value: 'RootWebArea' }, childIds: axNodes.map(x => x.nodeId) }, ...axNodes] } : snapshot; },
        async ask() { return stamps.shift(); },
      }, { limit: mode === 'all' ? 2000 : 1 }, async () => ({ generation: ++gen, epoch: 1, incarnation: 1, nodes: plainNodes }));
      return { adds, res };
    } finally {
      Set.prototype.add = origAdd;
    }
  };
  const empty500 = await measureNested(500, 'empty'), empty1000 = await measureNested(1000, 'empty');
  expect([empty500.adds, empty1000.adds, empty500.res.plain, empty1000.res.plain]).toEqual([0, 0, null, null]);
  const leaf500 = await measureNested(500, 'leaf'), leaf1000 = await measureNested(1000, 'leaf');
  expect(leaf500.adds).toBeLessThanOrEqual(600);
  expect(leaf1000.adds).toBeLessThanOrEqual(leaf500.adds * 2.2);
  expect(axFinish(leaf1000.res.reply, leaf1000.res.plain, null).ax.findings.map(f => [f.kind, f.under])).toEqual([['exposed-hidden', 1]]);
  const all500 = await measureNested(500, 'all'), all1000 = await measureNested(1000, 'all');
  expect(all500.adds).toBeLessThanOrEqual(600);
  expect(all1000.adds).toBeLessThanOrEqual(all500.adds * 2.2);
  // Intermediate node reparented away in snapshot while leaf remains under corroborated aria-hidden root #1.
  const reparentDone = await spannedChrome({
    axNodes: [{ nodeId: 'b2', ignored: false, role: { value: 'button' }, name: { value: 'Moved' }, backendDOMNodeId: 102, childIds: [] }, { nodeId: 'b3', ignored: false, role: { value: 'button' }, name: { value: 'Save' }, backendDOMNodeId: 103, childIds: [] }],
    snapshot: { strings: ['data-agent-view', '1', '2', '3', 'aria-hidden', 'true', 'DIV', 'BUTTON'], documents: [{ nodes: { backendNodeId: [101, 102, 103], attributes: [[0, 1, 4, 5], [0, 2], [0, 3]], parentIndex: [-1, -1, 0], nodeType: [1, 1, 1], nodeName: [6, 7, 7] }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [{ id: 1, parent: null, props: { accessibilityElementsHidden: true }, children: [2] }, { id: 2, parent: 1, props: { testId: 'moved' }, children: [3] }, { id: 3, parent: 2, props: { testId: 'save' }, children: [] }],
  });
  expect(reparentDone.ax.findings.map(f => [f.kind, f.id, f.under])).toEqual([['exposed-hidden', 3, 1]]);

  // 2. Bracket front-window surface reads with closing `state` and compare alert root with `state.surface.node`.
  const alertsPlain = { ...stamp, nodes: [
    { id: 1, parent: null, props: {}, children: [13, 20] },
    { id: 13, parent: 1, props: { semanticTag: 'dialog', testId: 'alert-a' }, children: [16] },
    { id: 16, parent: 13, props: { testId: 'a-ok' }, children: [] },
    { id: 20, parent: 1, props: { semanticTag: 'dialog', testId: 'alert-b' }, children: [21] },
    { id: 21, parent: 20, props: { testId: 'b-unnamed' }, children: [] },
  ] };
  const surfaceMeta = () => ({ coverage: { roots: ['surface window'], complete: true, visited: 2 }, modal: { present: true, by: 'window' } });
  let alertRaceCalls = 0;
  const alertRace = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: { serial: 2, kind: 'alert', node: 20 } };
      if (req.ax) return androidReply(++alertRaceCalls === 1 ? [grp(0, 13), btn(1, 16, 'OK', 0)] : [grp(0, 20), btn(1, 21, '', 0)], surfaceMeta());
      return structuredClone(alertsPlain);
    },
  });
  expect(alertRaceCalls).toBe(2);
  expect(alertRace.ax.coverage.excluded).toBeUndefined();
  expect(alertRace.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'b-unnamed']]);
  let persistStateCalls = 0, persistAxCalls = 0;
  const alertPersistent = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') { persistStateCalls++; return { ...stamp, surface: { serial: 2, kind: 'alert', node: 20 } }; }
      if (req.ax) { persistAxCalls++; return androidReply([grp(0, 13), btn(1, 16, 'OK', 0)], surfaceMeta()); }
      return structuredClone(alertsPlain);
    },
  });
  expect([persistStateCalls, persistAxCalls]).toEqual([4, 2]);
  expect(alertPersistent.ax.coverage.complete).toBe(false);
  expect(alertPersistent.ax.coverage.excluded).toEqual([{ root: 'surface', reason: 'open alert window did not match state.surface' }]);
  // Mid-walk switch from alert A to alert B with identical runner stamps retries and catches alert B's unnamed button.
  const midSwitchStates = [{ serial: 1, kind: 'alert', node: 13 }, { serial: 2, kind: 'alert', node: 20 }, { serial: 2, kind: 'alert', node: 20 }, { serial: 2, kind: 'alert', node: 20 }];
  let midSwitchIdx = 0;
  const alertMidSwitch = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: midSwitchStates[midSwitchIdx++] ?? midSwitchStates.at(-1) };
      if (req.ax) return androidReply(midSwitchIdx <= 1 ? [grp(0, 13), btn(1, 16, 'OK', 0)] : [grp(0, 20), btn(1, 21, '', 0)], surfaceMeta());
      return structuredClone(alertsPlain);
    },
  });
  expect(alertMidSwitch.spanned).toBeUndefined();
  expect(alertMidSwitch.ax.findings.map(f => [f.kind, f.testId])).toEqual([['unnamed', 'b-unnamed']]);
  // Stale surface window when state.surface is null reports the surface disagreement.
  const staleSurface = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null };
      if (req.ax) return androidReply([grp(0, 13), btn(1, 16, 'OK', 0)], surfaceMeta());
      return structuredClone(alertsPlain);
    },
  });
  expect(staleSurface.ax.coverage.excluded).toEqual([{ root: 'surface', reason: 'surface window did not match state.surface' }]);

  // 3. An `aria-hidden=true` manual popover open above a sheet is presented above it: only `exposed-hidden` fires.
  const hiddenManualPlain = { ...stamp, nodes: [
    { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10, 30, 32] },
    { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [7] },
    { id: 7, parent: 2, props: { testId: 'covered-btn' }, inactive: true, children: [] },
    { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [23] },
    { id: 23, parent: 10, props: { testId: 'done' }, children: [] },
    { id: 30, parent: 1, props: { popover: 'manual', accessibilityElementsHidden: true, testId: 'pop-a' }, children: [31] },
    { id: 31, parent: 30, props: { testId: 'pop-a-btn' }, children: [] },
    { id: 32, parent: 1, props: { popover: 'manual', testId: 'pop-b' }, children: [33] },
    { id: 33, parent: 32, props: { testId: 'pop-b-btn' }, children: [] },
  ] };
  const hiddenManual = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') {
        const open = [30, 32].map((node, k) => ({ kind: 'popover', modal: false, node, serial: k + 1 }));
        return { ...stamp, surface: { kind: 'popover', modal: false, node: 32, open }, bars: { sheet: 10 } };
      }
      if (req.ax) return androidReply([btn(0, 23, 'Done'), btn(1, 31, 'HiddenPop'), btn(2, 33, 'VisiblePop')]);
      return structuredClone(hiddenManualPlain);
    },
  });
  expect(hiddenManual.ax.modal).toEqual({ present: true, id: 10, by: 'sheet', presented: [30, 32] });
  expect(hiddenManual.ax.findings.map(f => [f.kind, f.testId])).toEqual([['exposed-hidden', 'pop-a-btn']]);
  expect(axClean(hiddenManual)).toBe(true);

  // 4. Targeting a sheet preserves descendants established by AX parentage (even when absent from plain tree) and their join gap.
  const targetSheetPlain = { ...stamp, nodes: [
    { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10] },
    { id: 2, parent: 1, props: { navigationKey: 'home' }, inactive: true, children: [7] },
    { id: 7, parent: 2, props: { testId: 'bg-btn' }, inactive: true, children: [] },
    { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal', testId: 'sheet' }, children: [] },
  ] };
  const makeTargetSheetDriver = elements => ({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { sheet: 10 } };
      if (req.ax) return androidReply(structuredClone(elements));
      if (req.target != null) return { ...stamp, roots: [10], nodes: [targetSheetPlain.nodes[3]] };
      return structuredClone(targetSheetPlain);
    },
  });
  const unjoinedChildEls = [grp(0, 10), btn(1, 999, '', 0), btn(2, 998, 'Nested', 1), btn(3, 7, 'Behind')];
  const wholeSheet = await axTree(makeTargetSheetDriver(unjoinedChildEls));
  const targetedSheet = await axTree(makeTargetSheetDriver(unjoinedChildEls), 'sheet');
  expect(wholeSheet.ax.findings.map(f => [f.kind, f.id])).toEqual([['unnamed', 999], ['outside-modal', 7]]);
  expect(targetedSheet.ax.elements.map(e => e.id)).toEqual([10, 999, 998]);
  expect(targetedSheet.ax.findings.map(f => [f.kind, f.id])).toEqual([['unnamed', 999]]);
  expect(axCoverageGaps(targetedSheet.ax)).toEqual(['some elements could not be joined to views']);
  expect(axClean(targetedSheet)).toBe(false);
  expect(axClean(JSON.parse(JSON.stringify(targetedSheet)))).toBe(false);
  // Even when the AX-parented unjoined child is named (or has `id: null, via: "none"`), targeting the sheet never reports clean.
  const namedUnjoinedTarget = await axTree(makeTargetSheetDriver([grp(0, 10), btn(1, 999, 'Save', 0)]), 'sheet');
  expect(namedUnjoinedTarget.ax.findings).toEqual([]);
  expect(axCoverageGaps(namedUnjoinedTarget.ax)).toEqual(['some elements could not be joined to views']);
  expect(axClean(namedUnjoinedTarget)).toBe(false);
  const nullJoinTarget = await axTree(makeTargetSheetDriver([grp(0, 10), { ...btn(1, null, 'Save', 0), via: 'none' }]), 'sheet');
  expect(axCoverageGaps(nullJoinTarget.ax)).toEqual(['some elements could not be joined to views']);
  expect(axClean(nullJoinTarget)).toBe(false);
});

test('tree --ax: swapped Chrome common ancestors, authoritative target joins, and alert expect name', async () => {
  const stamp = STAMP, btn = androidBtn, grp = androidGrp, androidReply = androidWin;

  // 1. Spanned Chrome preserves the nearest ancestor established by both plain tree and DOM snapshot across swapped sibling containers.
  const swapped = await spannedChrome({
    axNodes: [
      { nodeId: 'b4', ignored: false, role: { value: 'button' }, name: { value: 'A' }, backendDOMNodeId: 104, childIds: [] },
      { nodeId: 'b5', ignored: false, role: { value: 'button' }, name: { value: 'B' }, backendDOMNodeId: 105, childIds: [] },
      { nodeId: 'b7', ignored: false, role: { value: 'button' }, name: { value: 'Escaped' }, backendDOMNodeId: 107, childIds: [] },
    ],
    snapshot: { strings: ['data-agent-view', '0', '1', '2', '3', '4', '5', '6', '7', 'aria-hidden', 'true', 'DIV', 'BUTTON'], documents: [{ nodes: {
      backendNodeId: [100, 101, 102, 103, 104, 105, 106, 107], attributes: [[0, 1], [0, 2, 9, 10], [0, 3], [0, 4], [0, 5], [0, 6], [0, 7], [0, 8]],
      parentIndex: [-1, 0, 1, 1, 3, 2, 0, 6], nodeType: [1, 1, 1, 1, 1, 1, 1, 1], nodeName: [11, 11, 11, 11, 12, 12, 11, 12],
    }, layout: { nodeIndex: [], bounds: [] } }] },
    plainNodes: [
      { id: 0, parent: null, props: {}, children: [1, 6] }, { id: 1, parent: 0, props: { accessibilityElementsHidden: true }, children: [2, 3] },
      { id: 2, parent: 1, props: {}, children: [4, 7] }, { id: 3, parent: 1, props: {}, children: [5] },
      { id: 4, parent: 2, props: { testId: 'btn-a' }, children: [] }, { id: 5, parent: 3, props: { testId: 'btn-b' }, children: [] },
      { id: 6, parent: 0, props: {}, children: [] }, { id: 7, parent: 2, props: { testId: 'btn-escaped' }, children: [] },
    ],
  });
  expect(swapped.ax.findings.map(f => [f.kind, f.id, f.under])).toEqual([['exposed-hidden', 4, 1], ['exposed-hidden', 5, 1]]);
  // Inverted hidden/inert ancestor and non-hidden wrapper between plain and DOMSnapshot preserves `exposed-hidden` without flagging the wrapper.
  for (const [plainProp, attrPair] of [[{ accessibilityElementsHidden: true }, [4, 5]], [{ inert: true }, [6, 7]]]) {
    const inverted = await spannedChrome({
      axNodes: [
        { nodeId: 'w2', ignored: false, role: { value: 'group' }, name: { value: 'Wrap' }, backendDOMNodeId: 102, childIds: [] },
        { nodeId: 'b3', ignored: false, role: { value: 'button' }, name: { value: 'Save' }, backendDOMNodeId: 103, childIds: [] },
      ],
      snapshot: { strings: ['data-agent-view', '1', '2', '3', 'aria-hidden', 'true', 'inert', '', 'DIV', 'BUTTON'], documents: [{ nodes: {
        backendNodeId: [101, 102, 103], attributes: [[0, 1, ...attrPair], [0, 2], [0, 3]], parentIndex: [1, -1, 0], nodeType: [1, 1, 1], nodeName: [8, 8, 9],
      }, layout: { nodeIndex: [], bounds: [] } }] },
      plainNodes: [{ id: 1, parent: null, props: plainProp, children: [2] }, { id: 2, parent: 1, props: {}, children: [3] }, { id: 3, parent: 2, props: { testId: 'save' }, children: [] }],
    });
    expect(inverted.ax.findings.map(f => [f.kind, f.id, f.under])).toEqual([['exposed-hidden', 3, 1]]);
  }

  // 2. Runner-subtree membership is authoritative for joined elements (UIKit and Android); AX parentage only falls back for Android unjoined elements.
  const sibPlain = { ...stamp, nodes: [{ id: 0, parent: null, props: {}, children: [10, 20] }, { id: 10, parent: 0, props: { testId: 'grp' }, children: [] }, { id: 20, parent: 0, props: { testId: 'sib-btn' }, children: [] }] };
  const uikitTarget = axFinish({ ...stamp, ax: {
    source: 'uikit', platform: 'iOS 18', order: 'tree', coverage: { roots: ['window'], complete: true, visited: 2 }, modal: { present: false },
    elements: [{ i: 0, parent: null, id: 10, via: 'self', role: 'group', name: 'G', states: {}, interactive: false }, { i: 1, parent: 0, id: 20, via: 'self', role: 'button', name: '', states: {}, interactive: true }],
  } }, sibPlain, 10);
  expect([uikitTarget.ax.elements.map(e => e.id), uikitTarget.ax.findings]).toEqual([[10], []]);
  const androidTarget = axFinish(androidReply([grp(0, 10), btn(1, 20, '', 0), btn(2, 999, '', 1)]), sibPlain, 10, { surface: null, sheet: null });
  expect([androidTarget.ax.elements.map(e => e.id), androidTarget.ax.findings]).toEqual([[10], []]);

  // 3. Android `expect name` requests no surface state, so a stable open alert is walked once and never retried into a dismissal.
  const alertPlain = { ...stamp, nodes: [{ id: 1, parent: null, props: {}, children: [13] }, { id: 13, parent: 1, props: { semanticTag: 'dialog' }, children: [16] }, { id: 16, parent: 13, props: { testId: 'ok-btn' }, children: [] }] };
  let alertAxCalls = 0, alertStateCalls = 0;
  const alertExpect = await nameExpectation({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') { alertStateCalls++; return { ...stamp, surface: { serial: 1, kind: 'alert', node: 13 } }; }
      if (req.ax) return ++alertAxCalls === 1
        ? androidReply([grp(0, 13), btn(1, 16, 'OK', 0)], { coverage: { roots: ['surface window'], complete: true, visited: 2 }, modal: { present: true, by: 'window' } })
        : androidReply([btn(0, 99, 'Page')]);
      return structuredClone(alertPlain);
    },
  }, { target: 'ok-btn', value: 'OK' }, (nodes, t) => nodes.find(n => n.props?.testId === t));
  expect([alertExpect, alertAxCalls, alertStateCalls]).toEqual([null, 1, 0]);
});
