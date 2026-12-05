// @ref LLP 1094.002 D1–D4, D7, D8 — shared `plan/src/drag_accept/cases.json`
// parity suite for the Web host's `drag-accept.js` module.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  appleCustomType,
  computeVerdict,
  countMatchingItems,
  decodeDropReject,
  encodeDropReject,
  filterAndBudgetCustomItems,
  fromAppleCustomType,
  isRejectedValue,
  isReservedAppleCustomType,
  isValidCustomData,
  isValidCustomType,
  offerAccepts,
  offerTypes,
  parseDropAcceptBound,
  parseDropAcceptLiteral,
  utf8ByteLength,
  winningCustomType,
} from './drag-accept.js';

const cases = JSON.parse(readFileSync(resolve(import.meta.dir, '../../plan/src/drag_accept/cases.json'), 'utf8'));

test('custom drag type grammar matches cases.json', () => {
  for (const c of cases.custom_types) {
    expect(isValidCustomType(c.input), c.input).toBe(c.valid);
    const apple = appleCustomType(c.input);
    expect(apple !== null, c.input).toBe(c.valid);
    if (c.valid) {
      expect(fromAppleCustomType(apple), c.input).toBe(c.input);
    }
  }
});

test('Apple raw identifier bijection and reservation match cases.json', () => {
  for (const c of cases.apple_types) {
    expect(fromAppleCustomType(c.raw), c.raw).toBe(c.exact);
    expect(isReservedAppleCustomType(c.raw), c.raw).toBe(c.reserved);
  }
});

test('literal and bound dropAccept parsing match cases.json', () => {
  for (const c of cases.drop_accept_literals) {
    const res = parseDropAcceptLiteral(c.input);
    expect(res.ok, c.input).toBe(c.ok);
    if (c.ok) {
      if (c.is_none) {
        expect(res.rule.kind, c.input).toBe('none');
      } else {
        expect(res.rule.kind, c.input).toBe('tokens');
        expect(res.rule.tokens.map((t) => t.value), c.input).toEqual(c.tokens);
      }
    }
  }
  for (const c of cases.drop_accept_bound) {
    const { rule, refused } = parseDropAcceptBound(c.input);
    expect(rule.kind, String(c.input)).toBe(c.kind);
    expect(rule.tokens.map((t) => t.value), String(c.input)).toEqual(c.tokens);
    expect(refused.length, String(c.input)).toBe(c.refusals);
  }
});

test('DropReject wire encoding, decoding, and exact byte equality match cases.json', () => {
  for (const c of cases.drop_reject_wire) {
    const decoded = decodeDropReject(c.wire);
    expect(decoded, JSON.stringify(c.wire)).toEqual(c.decoded);
    if (c.decoded !== null) {
      expect(encodeDropReject(c.decoded), JSON.stringify(c.decoded)).toBe(c.wire);
      expect(decodeDropReject(encodeDropReject(c.decoded))).toEqual(c.decoded);
    }
  }
  for (const c of cases.drop_reject_equality) {
    expect(isRejectedValue(c.value, c.reject), c.value).toBe(c.rejected);
  }
});

test('per-item offer matching, offerTypes, and item counting match cases.json', () => {
  for (const c of cases.offer_matching) {
    const { rule } = parseDropAcceptBound(c.accept);
    expect(offerAccepts(c.items, rule, c.reject ?? [], Boolean(c.local_provenance)), c.name).toBe(c.expected);
    if (c.expected_types) {
      expect(offerTypes(c.items), c.name).toEqual(c.expected_types);
    }
    if (c.expected_count !== undefined) {
      expect(countMatchingItems(c.items, rule, c.reject ?? [], Boolean(c.local_provenance)), c.name).toBe(c.expected_count);
    }
  }
});

test('golden DragDataItem winner selection and budget ordering match cases.json', () => {
  for (const c of cases.golden_items) {
    const res = parseDropAcceptLiteral(c.accept);
    expect(res.ok, c.name).toBe(true);
    const winners = c.offered.map((types) => winningCustomType(res.rule, types));
    expect(winners, c.name).toEqual(c.expected_winners);
  }
  for (const c of cases.budget_ordering) {
    const reject = [
      ...(c.reject ?? []),
      ...(c.reject_repeat ?? []).map((r) => r.char.repeat(r.len)),
    ];
    const decoded = c.items.map((it) => ({
      index: it.index,
      type: it.type,
      data: it.data ?? (it.data_char ?? 'a').repeat(it.data_len),
    }));
    const { admitted, skippedBudget } = filterAndBudgetCustomItems(decoded, reject);
    expect(admitted.map((it) => it.index), c.name).toEqual(c.expected_indices);
    expect(skippedBudget, c.name).toBe(c.expected_skipped_budget);
  }
});

test('three-verdict computation covers Cancel, Copy, and Forbidden', () => {
  expect(computeVerdict(false, true, false, false, true)).toBe('cancel');
  expect(computeVerdict(true, true, true, false, true)).toBe('cancel');
  expect(computeVerdict(true, true, false, false, true)).toBe('copy');
  expect(computeVerdict(true, true, false, true, true)).toBe('copy');
  expect(computeVerdict(true, true, false, true, false)).toBe('cancel');
  expect(computeVerdict(true, true, false, false, false)).toBe('forbidden');
  expect(computeVerdict(true, false, false, false, true)).toBe('forbidden');
  expect(computeVerdict(true, false, false, true, true)).toBe('cancel');
});

test('utf8ByteLength matches TextEncoder across BMP, surrogate pairs, and lone surrogates without allocating', () => {
  const enc = new TextEncoder();
  for (const s of ['', 'abc', 'Café', '日本語', '😀🏔️', 'a\ud800b', '\udfff', 'é'.repeat(32768)]) {
    expect(utf8ByteLength(s)).toBe(enc.encode(s).length);
  }
  expect(isValidCustomData('a'.repeat(65536))).toBe(true);
  expect(isValidCustomData('a'.repeat(65537))).toBe(false);
  expect(isValidCustomData('é'.repeat(32768))).toBe(true);
  expect(isValidCustomData('é'.repeat(32768) + 'a')).toBe(false);
  expect(isValidCustomData('😀'.repeat(16384))).toBe(true);
  expect(isValidCustomData('😀'.repeat(16384) + 'a')).toBe(false);
  expect(isValidCustomData('a\ud800b')).toBe(false);
  expect(isValidCustomData('\udfff')).toBe(false);
});
