import { expect, jest, test } from 'bun:test';
import { compareWithFreshBuild, frameDifferences, placed, treeDifference } from './agent-rebuild.mjs';

test('a box a fresh build places elsewhere is named once, by its outermost node, whatever the rebuilt tree numbers it', () => {
  const tree = (ids) => ({ nodes: [
    { id: ids[0], parent: null, type: 'column', props: {} },
    { id: ids[1], parent: ids[0], type: 'list', props: { testId: 'info-list' } },
    { id: ids[2], parent: ids[1], type: 'row', props: {} },
    { id: ids[3], parent: ids[0], type: 'text', props: {} },
  ] });
  const frames = (ids, row) => ({ [ids[0]]: [0, 0, 364, 600], [ids[1]]: [0, 0, 364, 600], [ids[2]]: row, [ids[3]]: [16, 560, 100, 20.4] });
  const before = placed(tree([1, 2, 3, 4]), frames([1, 2, 3, 4], [0, 10, 364, 44]));
  // The same screen built again, its nodes numbered anew and the text half a point off
  const same = placed(tree([9, 10, 11, 12]), { ...frames([9, 10, 11, 12], [0, 10, 364, 44]), 12: [16, 560.5, 100, 20.4] });
  expect(treeDifference(before.nodes, same.nodes)).toBeNull();
  expect(frameDifferences(before, same)).toEqual([]);
  // The row inset as UIKit insets it when built fresh
  const inset = placed(tree([9, 10, 11, 12]), frames([9, 10, 11, 12], [20, 10, 324, 44]));
  const lines = frameDifferences(before, inset);
  expect(lines).toHaveLength(1);
  expect(lines[0]).toStartWith('row#3 is at (0, 10) 364×44 after the steps and at (20, 10) 324×44 when built fresh');
  // A list that moved names the list, not each row inside it
  const moved = placed(tree([9, 10, 11, 12]), { ...frames([9, 10, 11, 12], [20, 10, 324, 44]), 10: [20, 0, 344, 600] });
  expect(frameDifferences(before, moved).map((l) => l.split(' is at')[0])).toEqual(['info-list']);
});

test('a rebuild that shows another tree is told apart from one that shows the same', () => {
  const tree = (editing) => ({ nodes: [
    { id: 1, parent: null, type: 'column', props: {} },
    { id: 2, parent: 1, type: editing ? 'input' : 'text', props: editing ? { value: 'Towering Peaks' } : {} },
  ] });
  const editing = placed(tree(true), {}), shown = placed(tree(false), {});
  expect(treeDifference(editing.nodes, shown.nodes)).toBe('/column0/input0');
  expect(treeDifference(editing.nodes, placed(tree(true), {}).nodes)).toBeNull();
  const relabeled = placed({ nodes: [{ id: 1, parent: null, type: 'column', props: {} }, { id: 2, parent: 1, type: 'input', props: { value: 'Peaks' } }] }, {});
  expect(treeDifference(editing.nodes, relabeled.nodes)).toBe('/column0/input0');
  // A field the rebuild left without its focus: the keyboard went down with it
  const focused = placed({ nodes: [{ id: 1, parent: null, type: 'column', props: {} }, { id: 2, parent: 1, type: 'input', props: { value: 'Towering Peaks' }, focused: true }] }, {});
  expect(treeDifference(focused.nodes, editing.nodes)).toBe('/column0/input0');
});

test('a box with null coordinates (behind a perspective eye) is skipped by the fresh-build comparison while finite siblings still compare', () => {
  const tree = { nodes: [
    { id: 1, parent: null, type: 'column', props: {} },
    { id: 2, parent: 1, type: 'box', props: { testId: 'wide' } },
    { id: 3, parent: 1, type: 'box', props: { testId: 'sibling' } },
  ] };
  const before = placed(tree, { 1: [0, 0, 390, 844], 2: [null, null, null, null], 3: [60, 240, 120, 44] });
  expect(before.boxes.has('/column0/box0')).toBe(false);
  expect(before.boxes.has('/column0/box1')).toBe(true);
  const same = placed(tree, { 1: [0, 0, 390, 844], 2: [null, null, null, null], 3: [60, 240, 120, 44] });
  expect(frameDifferences(before, same)).toEqual([]);
  const shifted = placed(tree, { 1: [0, 0, 390, 844], 2: [null, null, null, null], 3: [80, 240, 120, 44] });
  expect(frameDifferences(before, shifted).map((l) => l.split(' is at')[0])).toEqual(['sibling']);
});

test('fresh-build comparison fails when a boxes reply omits the boxes map', async () => {
  const tree = { nodes: [
    { id: 1, parent: null, type: 'column', props: {} },
    { id: 2, parent: 1, type: 'box', props: { testId: 'sibling' } },
  ] };
  expect(() => placed(tree, undefined)).toThrow('boxes: missing boxes map');
  expect(() => placed(tree, null)).toThrow('boxes: missing boxes map');
  let boxesCalls = 0;
  const session = {
    clock: async () => ({ settled: true }),
    op: async ({ op }) => {
      if (op === 'tree') return tree;
      if (op === 'state') return { keyboard: { visible: false } };
      if (op === 'rebuild') return { rebuilt: true };
      if (op === 'boxes') return ++boxesCalls === 1 ? { generation: 1, boxes: { 1: [0, 0, 390, 844], 2: [60, 240, 120, 44] } } : { generation: 2 };
      return {};
    },
  };
  const notes = [], failures = [];
  await compareWithFreshBuild(session, 'missing boxes', notes, failures);
  expect(notes).toEqual([]);
  expect(failures).toHaveLength(1);
  expect(failures[0]).toContain('missing boxes: the comparison with a fresh build: boxes: missing boxes map');
});

test('props differing only in object key order at any depth compare as the same tree, while array order and nested value changes still differ', () => {
  const tree = (props) => ({ nodes: [
    { id: 1, parent: null, type: 'View', props: {} },
    { id: 2, parent: 1, type: 'TextInput', props },
  ] });
  // Top-level key order
  const topA = placed(tree({ id: 'open-file', value: '' }), {});
  const topB = placed(tree({ value: '', id: 'open-file' }), {});
  expect(treeDifference(topA.nodes, topB.nodes)).toBeNull();
  expect(topA.nodes.get('/View0/TextInput0')).toBe('[{"id":"open-file","value":""},false]');
  expect(topB.nodes.get('/View0/TextInput0')).toBe(topA.nodes.get('/View0/TextInput0'));

  // Nested objects, arrays of objects, integer-like keys, and omitted undefined fields
  const nestedA = placed(tree({
    id: 'field',
    meta: { z: 1, nested: { b: true, a: null }, '10': 'ten', '2': 'two' },
    items: [{ y: 2, x: 1 }, { d: 4, c: 3 }],
    extra: undefined,
  }), {});
  const nestedB = placed(tree({
    items: [{ x: 1, y: 2 }, { c: 3, d: 4 }],
    meta: { '2': 'two', nested: { a: null, b: true }, '10': 'ten', z: 1 },
    id: 'field',
  }), {});
  expect(treeDifference(nestedA.nodes, nestedB.nodes)).toBeNull();
  expect(nestedA.nodes.get('/View0/TextInput0')).toBe('[{"id":"field","items":[{"x":1,"y":2},{"c":3,"d":4}],"meta":{"2":"two","10":"ten","nested":{"a":null,"b":true},"z":1}},false]');
  expect(nestedB.nodes.get('/View0/TextInput0')).toBe(nestedA.nodes.get('/View0/TextInput0'));

  // Deeper nesting has no arbitrary depth cutoff
  const nest = (depth, flip, leaf = 1) => {
    let cur = flip ? { b: 2, a: leaf } : { a: leaf, b: 2 };
    for (let i = 0; i < depth; i++) cur = flip ? { level: i, child: cur } : { child: cur, level: i };
    return cur;
  };
  const deepA = placed(tree({ meta: nest(80, false) }), {});
  const deepB = placed(tree({ meta: nest(80, true) }), {});
  const deepChanged = placed(tree({ meta: nest(80, true, 99) }), {});
  expect(treeDifference(deepA.nodes, deepB.nodes)).toBeNull();
  expect(treeDifference(deepA.nodes, deepChanged.nodes)).toBe('/View0/TextInput0');

  // Array order, nested values, and missing nested keys still differ
  const reorderedArray = placed(tree({
    id: 'field',
    meta: { z: 1, nested: { a: null, b: true }, '10': 'ten', '2': 'two' },
    items: [{ c: 3, d: 4 }, { x: 1, y: 2 }],
  }), {});
  expect(treeDifference(nestedA.nodes, reorderedArray.nodes)).toBe('/View0/TextInput0');

  const changedNested = placed(tree({
    id: 'field',
    meta: { z: 1, nested: { a: null, b: false }, '10': 'ten', '2': 'two' },
    items: [{ x: 1, y: 2 }, { c: 3, d: 4 }],
  }), {});
  expect(treeDifference(nestedA.nodes, changedNested.nodes)).toBe('/View0/TextInput0');

  const missingNestedKey = placed(tree({
    id: 'field',
    meta: { z: 1, nested: { a: null }, '10': 'ten', '2': 'two' },
    items: [{ x: 1, y: 2 }, { c: 3, d: 4 }],
  }), {});
  expect(treeDifference(nestedA.nodes, missingNestedKey.nodes)).toBe('/View0/TextInput0');
});

test('fresh-build comparison runs and catches layout drift when a host returns props in different key orders', async () => {
  const trees = [
    { nodes: [
      { id: 1, parent: null, type: 'View', props: {} },
      { id: 2, parent: 1, type: 'TextInput', props: { value: '', id: 'open-file', meta: { b: 2, a: 1 } } },
    ] },
    { nodes: [
      { id: 9, parent: null, type: 'View', props: {} },
      { id: 10, parent: 9, type: 'TextInput', props: { meta: { a: 1, b: 2 }, id: 'open-file', value: '' } },
    ] },
    { nodes: [
      { id: 9, parent: null, type: 'View', props: {} },
      { id: 10, parent: 9, type: 'TextInput', props: { id: 'open-file', meta: { b: 2, a: 1 }, value: '' } },
    ] },
  ];
  const replies = [
    { boxes: { 1: [0, 0, 390, 844], 2: [0, 10, 364, 44] } },
    { boxes: { 9: [0, 0, 390, 844], 10: [0, 30, 364, 44] } },
    { boxes: { 9: [0, 0, 390, 844], 10: [0, 30, 364, 44] } },
  ];
  let treeReads = 0, boxReads = 0;
  const session = {
    clock: async () => ({ settled: true }),
    op: async ({ op }) => {
      if (op === 'tree') return trees[Math.min(treeReads++, trees.length - 1)];
      if (op === 'boxes') return replies[Math.min(boxReads++, replies.length - 1)];
      if (op === 'state') return { keyboard: { visible: false } };
      if (op === 'rebuild') return { rebuilt: true };
      return {};
    },
  };
  const notes = [], failures = [];
  jest.useFakeTimers();
  try {
    let settled = false, retries = 0;
    const compared = compareWithFreshBuild(session, 'reordered props', notes, failures).finally(() => { settled = true; });
    for (let steps = 0; !settled && steps < 10; steps++) {
      for (let ticks = 0; !settled && jest.getTimerCount() === 0 && ticks < 32; ticks++) await Promise.resolve();
      if (!settled && jest.getTimerCount() > 0) {
        retries++;
        jest.advanceTimersByTime(100);
      }
    }
    expect(settled).toBe(true);
    await compared;
    expect(retries).toBe(1);
  } finally {
    jest.useRealTimers();
  }
  expect(notes).toEqual([]);
  expect(failures).toHaveLength(1);
  expect(failures[0]).toContain('TextInput#2 is at (0, 10) 364×44 after the steps and at (0, 30) 364×44 when built fresh');
  expect(treeReads).toBe(3);
});
