// Android `tree --ax` surface, sheet, and target-scoping regression tests
// (split from verify-ax.test.mjs to stay under the 1,500-line cap).
// Run directly: `bun test ./scripts/verify-ax-android.test.mjs`

import test from 'node:test';
import assert from 'node:assert/strict';

import { axHere, axRead } from './verify-ax.mjs';
import { axClean, axFinish, axTree, nameExpectation } from './agent-ax.mjs';

const stamp = { generation: 1, epoch: 1, incarnation: 1, clock: 0 };
const makeBtn = (i, id, name, parent = null) => ({
  i, parent, id, via: 'self', role: 'button', name, states: {}, interactive: true,
  native: { class: 'android.widget.Button', actions: ['click'] },
});
const rawWin = (elements, extra = {}) => ({
  ...stamp,
  ax: {
    source: 'android', platform: 'Android 16 (API 36)', order: 'tree', observes: ['checked', 'disabled', 'expanded'],
    coverage: { roots: ['window'], complete: true, visited: elements.length }, modal: { present: false }, elements, ...extra,
  },
});

test('Android verify places open popovers above the top sheet, checks surface windows\' rows, and scopes expect name', async () => {
  // 1. Manual + auto painted popovers both open (`state.surface.open`) are presented above the presenter's top sheet
  // (`state.bars.sheet`) in one walk; the manual popover's unnamed button is a finding, not outside the modal.
  const twoPopPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [10, 30, 40] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [11] },
      { id: 11, parent: 10, props: { testId: 'sheet-ok' }, handlers: ['press'], children: [] },
      { id: 30, parent: 1, props: { popover: 'manual', testId: 'man-pop' }, children: [31] },
      { id: 31, parent: 30, props: { testId: 'man-unnamed' }, handlers: ['press'], children: [] },
      { id: 40, parent: 1, props: { popover: 'auto', testId: 'auto-pop' }, children: [41] },
      { id: 41, parent: 40, props: { testId: 'auto-ok' }, handlers: ['press'], children: [] },
    ],
  };
  const bothOpen = {
    kind: 'popover', modal: false, node: 40, rows: [{ id: 40 }, { id: 41 }],
    open: [{ kind: 'popover', modal: false, node: 30, serial: 1 }, { kind: 'popover', modal: false, node: 40, serial: 2 }],
  };
  let popWalks = 0;
  const multiPop = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: bothOpen, bars: { sheet: 10 } };
      if (req.ax) {
        popWalks++;
        return rawWin([makeBtn(0, 11, 'Sheet'), makeBtn(1, 41, 'Auto'), makeBtn(2, 31, '')]);
      }
      return structuredClone(twoPopPlain);
    },
  });
  assert.equal(popWalks, 1);
  assert.deepEqual(multiPop.ax.modal, { present: true, id: 10, by: 'sheet', presented: [30, 40] });
  assert.deepEqual(multiPop.ax.findings.map((f) => [f.kind, f.testId]), [['unnamed', 'man-unnamed']]);
  assert.equal(axClean(multiPop), true);

  // 2. An open popover whose content exposes nothing (decorative, `aria-hidden`) leaves the read whole, in one walk.
  const decoPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2, 30] },
      { id: 2, parent: 1, props: { testId: 'page-ok' }, children: [] },
      { id: 30, parent: 1, props: { popover: 'manual' }, children: [31] },
      { id: 31, parent: 30, props: { accessibilityElementsHidden: true }, children: [] },
    ],
  };
  let decoWalks = 0;
  const decoRes = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') {
        return {
          ...stamp,
          surface: { kind: 'popover', modal: false, node: 30, open: [{ kind: 'popover', modal: false, node: 30, serial: 1 }] },
          bars: { top: null, bottom: null, sheet: null },
        };
      }
      if (req.ax) {
        decoWalks++;
        return rawWin([makeBtn(0, 2, 'OK')]);
      }
      return structuredClone(decoPlain);
    },
  });
  assert.equal(decoWalks, 1);
  assert.equal(axClean(decoRes), true);
  assert.equal(decoRes.ax.coverage.excluded, undefined);

  // 3. Open Android select compares visible menu rows (ignoring scroll-clipped rows) rather than stopping at the listbox ID.
  const selPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [5] },
      { id: 5, parent: 1, props: { testId: 'sel' }, children: [2, 3, 4] },
      { id: 2, parent: 5, props: { testId: 'opt-2' }, children: [] },
      { id: 3, parent: 5, props: { testId: 'opt-3' }, children: [] },
      { id: 4, parent: 5, props: { testId: 'opt-4' }, children: [] },
    ],
  };
  const optEl = (id, name) => ({ i: 1, parent: 0, id, via: 'self', role: 'option', name, states: {}, interactive: true, native: { class: 'android.widget.CheckedTextView', actions: ['click'] } });
  const listEl = { i: 0, parent: null, id: 5, via: 'self', role: 'listbox', name: '', states: {}, interactive: false, native: { class: 'android.widget.ListView', actions: [] } };
  const runSel = async (persistent, surface) => {
    let walks = 0;
    const driver = {
      carrier: { host: 'android' },
      async op(req) {
        if (req.op === 'tags') return { ...stamp };
        if (req.op === 'state') return { ...stamp, surface };
        if (req.ax) {
          walks++;
          const opt = walks === 1 || persistent ? optEl(3, 'Old') : optEl(4, '');
          return rawWin([listEl, opt], { coverage: { roots: ['surface window'], complete: true, visited: 2 }, modal: { present: true, by: 'window' } });
        }
        return structuredClone(selPlain);
      },
    };
    return { res: await axTree(driver), walks };
  };
  const selSurface = { serial: 1, revision: 2, kind: 'menu', node: 5, w: 200, h: 100, rows: [
    { id: 2, title: 'Clipped', x: 0, y: -48, w: 200, h: 48, visible: false },
    { id: 4, title: '', x: 0, y: 8, w: 200, h: 48, visible: true },
  ] };
  const selTrans = await runSel(false, selSurface);
  assert.equal(selTrans.walks, 2);
  assert.deepEqual(selTrans.res.ax.findings.map((f) => [f.kind, f.testId]), [['unnamed', 'opt-4']]);
  assert.equal(selTrans.res.ax.coverage.excluded, undefined);
  const selPersist = await runSel(true, selSurface);
  assert.equal(selPersist.walks, 2);
  assert.deepEqual(selPersist.res.ax.coverage.excluded, [{ root: 'surface', reason: 'open menu window did not match state.surface' }]);
  // A row the presenter does not say shows is not expected, so a walk that exposes it leaves the read incomplete.
  const selUnsaid = await runSel(false, { serial: 1, revision: 2, kind: 'menu', node: 5, rows: [{ id: 4, title: '' }] });
  assert.equal(selUnsaid.walks, 2);
  assert.deepEqual(selUnsaid.res.ax.coverage.excluded, [{ root: 'surface', reason: 'open menu window did not match state.surface' }]);

  // 4. A sheet the presenter keeps under a `navigationKey` no route matches is its top sheet (`state.bars.sheet`): the modal boundary.
  const unmatchedSheetPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'missing' }, children: [2, 10] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, children: [7] },
      { id: 7, parent: 2, props: { testId: 'bg-leak' }, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [11] },
      { id: 11, parent: 10, props: { testId: 'sheet-btn' }, children: [] },
    ],
  };
  let sheetWalks = 0;
  const retainedSheet = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { top: null, bottom: null, sheet: 10 } };
      if (req.ax) {
        sheetWalks++;
        return rawWin([makeBtn(0, 7, 'Behind'), makeBtn(1, 11, 'Done')]);
      }
      return structuredClone(unmatchedSheetPlain);
    },
  });
  assert.equal(sheetWalks, 1);
  assert.deepEqual(retainedSheet.ax.modal, { present: true, id: 10, by: 'sheet' });
  assert.deepEqual(retainedSheet.ax.findings.map((f) => [f.kind, f.testId]), [['outside-modal', 'bg-leak']]);
  assert.equal(retainedSheet.ax.coverage.excluded, undefined);
  const noSheetUnmatched = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { top: null, bottom: null, sheet: null } };
      if (req.ax) return rawWin([makeBtn(0, 7, 'Home')]);
      return structuredClone(unmatchedSheetPlain);
    },
  });
  assert.equal(axClean(noSheetUnmatched), true);
  assert.deepEqual(noSheetUnmatched.ax.findings, []);

  // 5. Non-modal painted popover cut off by `limit` truncation over an active sheet keeps `outside-modal` in one walk.
  const truncPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10, 30] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, children: [7] },
      { id: 7, parent: 2, props: { testId: 'bg-leak' }, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [11, 12, 13, 14] },
      { id: 11, parent: 10, props: {}, children: [] }, { id: 12, parent: 10, props: {}, children: [] },
      { id: 13, parent: 10, props: {}, children: [] }, { id: 14, parent: 10, props: {}, children: [] },
      { id: 30, parent: 1, props: { popover: 'auto' }, children: [31] },
      { id: 31, parent: 30, props: {}, children: [] },
    ],
  };
  const popSurface = { kind: 'popover', modal: false, node: 30, open: [{ kind: 'popover', modal: false, node: 30, serial: 1 }] };
  let truncWalks = 0;
  const truncRes = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: popSurface, bars: { top: null, bottom: null, sheet: 10 } };
      if (req.ax) {
        truncWalks++;
        return rawWin(
          [makeBtn(0, 7, 'Leak'), makeBtn(1, 11, 'A'), makeBtn(2, 12, 'B'), makeBtn(3, 13, 'C'), makeBtn(4, 14, 'D')],
          { coverage: { roots: ['window'], complete: false, visited: 7 }, truncated: { elements: 2, fields: 0 } },
        );
      }
      return structuredClone(truncPlain);
    },
  }, null, { limit: 5 });
  assert.equal(truncWalks, 1);
  // The popover was judged above the sheet; no kept element lies under it, so the reply does not name it.
  assert.deepEqual(truncRes.ax.modal, { present: true, id: 10, by: 'sheet' });
  assert.deepEqual(truncRes.ax.findings.map((f) => [f.kind, f.testId]), [['outside-modal', 'bg-leak']]);
  assert.equal(truncRes.ax.coverage.excluded, undefined);
  assert.equal(axClean(truncRes), false);
  // A modal painted dialog the walk does not reach cannot be joined: outside-modal is not judged, and the read is incomplete.
  let modalTruncWalks = 0;
  const modalTruncRes = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: { kind: 'dialog', modal: true, node: 30, open: [{ kind: 'dialog', modal: true, node: 30, serial: 1 }] } };
      if (req.ax) {
        modalTruncWalks++;
        return rawWin([makeBtn(0, 7, 'Behind')], { coverage: { roots: ['window'], complete: false, visited: 3 }, truncated: { elements: 2, fields: 0 } });
      }
      return structuredClone(truncPlain);
    },
  }, null, { limit: 1 });
  assert.equal(modalTruncWalks, 1);
  assert.deepEqual([modalTruncRes.ax.modal, modalTruncRes.ax.findings], [{ present: true, id: 30, by: 'surface' }, []]);
  assert.equal(axRead(modalTruncRes, 'modal cut').incomplete, 'the reply was cut short; the open modal could not be joined, so outside-modal cannot be judged');

  // 6. Android `expect name` sends `target` so reader scoping excludes 9 unrelated NativeView siblings before the 8-entry cap,
  // and retries cleanly if replacement retires the selected ID.
  const ninePlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2, ...Array.from({ length: 9 }, (_, i) => 100 + i)] },
      { id: 2, parent: 1, props: { testId: 'close' }, children: [] },
      ...Array.from({ length: 9 }, (_, i) => ({ id: 100 + i, parent: 1, props: {}, children: [] })),
    ],
  };
  const sentTargets = [];
  let expectGen = 1;
  const expectErr = await nameExpectation({
    carrier: { host: 'android' },
    async op(req) {
      const curStamp = { ...stamp, generation: expectGen };
      const btnId = expectGen === 1 ? 2 : 3;
      if (req.op === 'tags') return curStamp;
      if (req.ax) {
        sentTargets.push(req.target);
        if (req.target === 2) {
          expectGen = 2;
          throw Object.assign(new Error('tree: no view matches 2'), { reply: { error: 'no view matches 2' } });
        }
        const coverage = req.target === btnId
          ? { roots: ['window'], complete: true, visited: 1 }
          : {
            roots: ['window'], complete: false, visited: 1,
            excluded: Array.from({ length: 8 }, (_, i) => ({ root: 'native-view:m', id: 100 + i, reason: 'hosted native view is not read by tree --ax' })),
            excludedMore: 1,
          };
        return { ...rawWin([makeBtn(0, btnId, 'Close')], { coverage }), ...curStamp };
      }
      return {
        ...curStamp,
        nodes: [
          { id: 1, parent: null, props: {}, children: [btnId, ...Array.from({ length: 9 }, (_, i) => 100 + i)] },
          { id: btnId, parent: 1, props: { testId: 'close' }, children: [] },
          ...ninePlain.nodes.slice(2),
        ],
      };
    },
  }, { target: 'close', value: 'Close' }, (ns, t) => ns.find((n) => n.props?.testId === t));
  assert.equal(expectErr, null);
  assert.deepEqual(sentTargets, [2, 3]);

  // 7. Nonmodal popover above a deep nested navigation sheet scales linearly in O(N) time.
  const measureSheetPop = (n) => {
    const nodes = [
      { id: 1, parent: null, props: { navigationBack: 'back', navigationKey: 'sheet' }, children: [2, 10, 9999] },
      { id: 2, parent: 1, props: { navigationKey: 'home' }, children: [] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [11] },
      { id: 9999, parent: 1, props: { popover: 'auto', testId: 'pop' }, children: [9998] },
      { id: 9998, parent: 9999, props: { testId: 'pop-btn' }, children: [] },
    ];
    const els = [makeBtn(0, 9998, 'Pop')];
    for (let k = 0; k < n; k++) {
      const id = 11 + k;
      nodes.push({ id, parent: k === 0 ? 10 : id - 1, props: {}, children: k + 1 < n ? [id + 1] : [] });
      els.push(makeBtn(k + 1, id, `B${k}`));
    }
    const origHasOwn = Object.hasOwn;
    let checks = 0;
    Object.hasOwn = (o, k) => { checks++; return origHasOwn(o, k); };
    try {
      axFinish(rawWin(els), { ...stamp, nodes }, null, { surface: { kind: 'popover', modal: false, node: 9999 }, sheet: 10 });
    } finally {
      Object.hasOwn = origHasOwn;
    }
    return checks;
  };
  const sp500 = measureSheetPop(500), sp1000 = measureSheetPop(1000);
  assert.ok(sp1000 <= sp500 * 2.2, `expected linear scaling for nested sheet + popover: n=500 (${sp500}) vs n=1000 (${sp1000})`);
});

test('Android tree --ax sends its target to the reader and names only the open popovers its elements lie under', async () => {
  // 1. The reader scopes its hosted-view exclusions to the target before their cap, so an unrelated hosted sibling
  // leaves the target's read complete.
  const savePlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [2, 100] },
      { id: 2, parent: 1, props: { testId: 'save' }, handlers: ['press'], children: [] },
      { id: 100, parent: 1, props: {}, children: [] },
    ],
  };
  const sent = [];
  const saved = await axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { top: null, bottom: null, sheet: null } };
      if (req.ax) {
        sent.push(req.target);
        const coverage = req.target === 2 ? { roots: ['window'], complete: true, visited: 1 } : {
          roots: ['window'], complete: false, visited: 1,
          excluded: [{ root: 'native-view:m', id: 100, reason: 'hosted native view is not read by tree --ax' }],
        };
        return rawWin([makeBtn(0, 2, 'Save')], { coverage });
      }
      if (req.target === 'save') return { ...stamp, roots: [2], nodes: [savePlain.nodes[1]] };
      return structuredClone(savePlain);
    },
  }, 'save');
  assert.deepEqual(sent, [2]);
  assert.equal(saved.ax.target, 2);
  assert.equal(axClean(saved), true);
  // A reader that refuses the target on every walk while the tree moves: the view was replaced during the read.
  let generation = 1;
  await assert.rejects(axTree({
    carrier: { host: 'android' },
    async op(req) {
      if (req.ax) {
        generation++;
        throw Object.assign(new Error('tree: no view matches 2'), { reply: { error: 'no view matches 2' } });
      }
      const now = { ...stamp, generation };
      if (req.target === 'save') return { ...now, roots: [2], nodes: [savePlain.nodes[1]] };
      return req.op === 'tree' ? { ...structuredClone(savePlain), ...now } : now;
    },
  }, 'save'), /^Error: tree --ax: target save changed during the read$/);

  // 2. Every popover open above the sheet is judged; the reply names only the one a kept element lies under, so
  // 40,000 open popovers still fit the reply's 262,144 bytes.
  const open = Array.from({ length: 40000 }, (_, k) => ({ kind: 'popover', modal: false, node: 200000 + k, serial: k + 1 }));
  const manyPlain = {
    ...stamp,
    nodes: [
      { id: 1, parent: null, props: {}, children: [10, 200000] },
      { id: 10, parent: 1, props: { navigationKey: 'sheet', navigationPresentation: 'modal' }, children: [11] },
      { id: 11, parent: 10, props: { testId: 'sheet-ok' }, handlers: ['press'], children: [] },
      { id: 200000, parent: 1, props: { popover: 'manual' }, children: [5] },
      { id: 5, parent: 200000, props: { testId: 'pop-ok' }, handlers: ['press'], children: [] },
    ],
  };
  const many = axFinish(rawWin([makeBtn(0, 11, 'Sheet'), makeBtn(1, 5, 'Pop')]), manyPlain, null,
    { surface: { kind: 'popover', modal: false, node: 200000, open }, sheet: 10 });
  assert.deepEqual(many.ax.modal, { present: true, id: 10, by: 'sheet', presented: [200000] });
  assert.deepEqual(many.ax.findings, []);
  assert.equal(axClean(many), true);
});

test('Android verify keeps a reader that stays behind apart from the newer tree, so verify.accept cannot take its findings', async () => {
  // The reader's tree is older than its stamp on every walk: its unnamed button is reported on the reader's word alone,
  // not under the testId the newer tree gives that view, which verify.accept would take.
  const behindPlain = { ...stamp, nodes: [{ id: 1, parent: null, props: {}, children: [7] }, { id: 7, parent: 1, props: { testId: 'later' }, handlers: ['press'], children: [] }] };
  let walks = 0;
  const driver = {
    carrier: { host: 'android' },
    async op(req) {
      if (req.op === 'tags') return { ...stamp };
      if (req.op === 'state') return { ...stamp, surface: null, bars: { top: null, bottom: null, sheet: null } };
      if (req.ax) { walks++; return { ...rawWin([makeBtn(0, 7, '')]), spanned: true }; }
      return structuredClone(behindPlain);
    },
  };
  const read = await axHere({ host: 'android', tree: (t, o) => axTree(driver, t, o) }, 'first screen', [{ finding: 'unnamed', node: 'later', why: 'x' }]);
  assert.equal(walks, 3);
  assert.deepEqual([read.findings.map((f) => [f.kind, f.id, f.testId]), read.accepted, read.incomplete],
    [[['unnamed', 7, undefined]], [], 'the screen changed during the read']);
});
