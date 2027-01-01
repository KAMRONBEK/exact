//! The kept measurements of a leaf: what one records, and which later question it answers.
use super::*;

#[inline]
pub(super) fn baseline_safe(baseline: i32, cap: i32, req_h: Option<U>) -> bool {
    cap == NO_LEAF_UNIT
        || req_h.is_some_and(|h| h.raw() == cap)
        || baseline == NO_LEAF_UNIT
        || baseline < cap
}

#[inline]
pub(super) fn memo_baseline(baseline: i32) -> Option<U> {
    (baseline != NO_LEAF_UNIT).then(|| U::from_raw(baseline))
}

#[inline]
pub(super) fn lookup_memo(
    memo: &LeafMemo,
    source: Option<&dyn MeasureLeaf>,
    known: [Option<U>; 2],
    allow_definite_reuse: bool,
) -> Option<LeafMetrics> {
    let metrics = |w, nat_h, baseline| {
        let h = known[1].unwrap_or(nat_h);
        let mut out = LeafMetrics::fixed([w, h]);
        out.baseline = memo_baseline(baseline);
        if out.baseline > Some(h) && source.is_none_or(|s| s.baseline_stays_in_box()) {
            out.baseline = Some(h);
        }
        out.contributions[1] = MinMaxSizes::fixed(nat_h);
        out
    };
    if let Some(w) = known[0] {
        if memo.last_w == w.raw()
            && baseline_safe(memo.last_baseline, memo.last_block_cap, known[1])
        {
            let mut out = metrics(w, U::from_raw(memo.last_h), memo.last_baseline);
            out.widest_line = U::from_raw(memo.last_line);
            return Some(out);
        }
    }
    if !baseline_safe(memo.nat_baseline, memo.nat_block_cap, known[1]) {
        return None;
    }
    let nat_h = U::from_raw(memo.nat_h);
    if let Some(w) = known[0] {
        let holds = |from: i32| from != NO_LEAF_UNIT && w.raw() >= from;
        if holds(memo.max_w) || holds(memo.invariant_from) {
            if let Some(source) = source {
                source.reused_at(w);
            }
            return Some(metrics(w, nat_h, memo.nat_baseline));
        }
        if allow_definite_reuse && memo.max_w != NO_LEAF_UNIT {
            return Some(metrics(w, known[1]?, memo.nat_baseline));
        }
        return None;
    }
    if memo.min_w == NO_LEAF_UNIT || memo.max_w == NO_LEAF_UNIT {
        return None;
    }
    let mut out = metrics(U::from_raw(memo.max_w), nat_h, memo.nat_baseline);
    out.contributions[0].min_content = U::from_raw(memo.min_w);
    Some(out)
}

/// Whether the source of an image, or of another replaced box, answers with its natural height when
/// it is given one. It measures nothing, so a development build can ask it twice.
pub(super) fn keeps_natural_height(
    style: &BoxStyle,
    source: &dyn MeasureLeaf,
    known: [Option<U>; 2],
    answer: &LeafMetrics,
) -> bool {
    known[1].is_none()
        || !style.leaf_sizing.is_replaced()
        || (source.measure([known[0], None]))
            .is_ok_and(|free| free.contributions[1] == answer.contributions[1])
}

#[inline]
pub(super) fn record_memo(
    memo: &mut LeafMemo,
    known: [Option<U>; 2],
    m: &LeafMetrics,
    inv: Option<U>,
) {
    let baseline = m.baseline.map_or(NO_LEAF_UNIT, U::raw);
    let cap = known[1].map_or(NO_LEAF_UNIT, U::raw);
    let nat_h = m.contributions[1].max_content.raw();
    if let Some(w) = known[0] {
        memo.last_w = w.raw();
        memo.last_h = nat_h;
        memo.last_baseline = baseline;
        memo.last_block_cap = cap;
        memo.last_line = m.widest_line.raw();
        let Some(floor) = inv.filter(|&f| f <= w && cap == NO_LEAF_UNIT) else {
            return;
        };
        if memo.invariant_from == NO_LEAF_UNIT || floor.raw() < memo.invariant_from {
            memo.invariant_from = floor.raw();
        }
        if memo.max_w != NO_LEAF_UNIT && memo.nat_block_cap == NO_LEAF_UNIT {
            return;
        }
    } else {
        if memo.min_w != NO_LEAF_UNIT && cap != NO_LEAF_UNIT {
            return;
        }
        // A capped intrinsic probe can fill in the widths without replacing a known baseline.
        let has_natural = memo.max_w != NO_LEAF_UNIT || memo.invariant_from != NO_LEAF_UNIT;
        memo.min_w = m.contributions[0].min_content.raw();
        memo.max_w = m.contributions[0].max_content.raw();
        if has_natural && memo.nat_block_cap == NO_LEAF_UNIT && cap != NO_LEAF_UNIT {
            return;
        }
    }
    memo.nat_h = nat_h;
    memo.nat_baseline = baseline;
    memo.nat_block_cap = cap;
}

/// Whether the text had one line at the last width, as far as its height and baseline tell, and no
/// answer holds for other widths. Where this is wrong, only a question is lost.
#[inline]
pub(super) fn had_one_line(memo: &LeafMemo) -> bool {
    const HOST_ROUNDING: i32 = 2 * U::SCALE;
    memo.max_w == NO_LEAF_UNIT
        && memo.invariant_from == NO_LEAF_UNIT
        && memo.last_baseline != NO_LEAF_UNIT
        // Two lines are at least twice as high as the first baseline.
        && memo.last_h + HOST_ROUNDING <= 2 * memo.last_baseline
}

impl Pages<LeafMemo> {
    pub(super) fn current(
        &mut self,
        node: NodeKey,
        epoch: Epoch,
        env: EnvRevision,
    ) -> &mut LeafMemo {
        let entry = self.get_or_insert_with(node, || LeafMemo::empty(epoch, env));
        if entry.epoch != epoch || entry.env != env {
            core::hint::cold_path();
            *entry = LeafMemo::empty(epoch, env);
        }
        entry
    }
}

/// What a leaf that [`is_simple_leaf`] accepts answers, from its memo or else from its source.
#[inline(always)]
pub(super) fn ask_memoized(
    tree: &dyn LayoutTree,
    (node, epoch): (NodeKey, Epoch),
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    known: [Option<U>; 2],
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<LeafMetrics> {
    let memo = leaf_memos.current(node, epoch, env);
    let empty = memo.last_w == NO_LEAF_UNIT && memo.max_w == NO_LEAF_UNIT;
    let mut hit = (!empty).then(|| lookup_memo(memo, Some(src), known, false));
    if matches!(hit, Some(None)) && had_one_line(memo) && src.is_one_line_wherever_it_fits() {
        // Its line then answers for each width that it fits (LLP 1186, "Few questions").
        if let Some(text) = unwrapped(src).ok()? {
            record_unwrapped(tree, node, src, text, memo);
            hit = Some(lookup_memo(memo, Some(src), known, false));
        }
    }
    let m = match hit.flatten() {
        Some(m) => m,
        None => {
            let mut m = src.measure(known).ok()?;
            if m.compresses {
                m.compress(tree, node);
            }
            // A text has a baseline, and no ratio.
            let may_have_ratio = m.baseline.is_none();
            if !m.cacheable(known[0])
                || may_have_ratio && tree.style(node).own_image_ratio() != Ok(None)
            {
                return None;
            }
            let inv = known[0].and_then(|_| invariant_from(src, tree, node, m.widest_line));
            debug_assert!(keeps_natural_height(tree.style(node), src, known, &m));
            record_memo(memo, known, &m, inv);
            m
        }
    };
    if m.overflows() && shows_overflow(src, tree, node) {
        memo.reaches = true;
        leaf_memos.reaches |= reach_bit(node);
    }
    Some(m)
}

/// The `(min_w, max_w)` of a `natural_block_is_final()` leaf. A text no wider than `enough`
/// unwrapped is not asked for its minimum, and `min_w` is then its unwrapped width.
#[inline(never)]
pub fn measure_leaf_over(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    enough: U,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<(U, U)> {
    if enough < ZERO {
        // Every width is over it.
        let (min, max, _, _) = measure_leaf_cached(tree, node, src, env, [None; 2], leaf_memos)?;
        return Some((min, max));
    }
    let epoch = tree.epoch(node);
    let known = (leaf_memos.get(&node))
        .filter(|m| m.epoch == epoch && m.env == env && m.max_w != NO_LEAF_UNIT);
    if let Some(memo) = known {
        let widest = U::from_raw(memo.max_w);
        if widest <= enough {
            return Some((widest, widest));
        }
        if memo.min_w != NO_LEAF_UNIT {
            return Some((U::from_raw(memo.min_w), widest));
        }
    } else if let Some(text) = unwrapped(src).ok()? {
        if text[0] <= enough {
            let memo = leaf_memos.current(node, epoch, env);
            record_unwrapped(tree, node, src, text, memo);
            return Some((text[0], text[0]));
        }
    }
    let (min, max, _, _) = measure_leaf_cached(tree, node, src, env, [None; 2], leaf_memos)?;
    Some((min, max))
}

/// `unwrapped_text()`, checked.
#[inline]
pub(super) fn unwrapped(src: &dyn MeasureLeaf) -> Result<Option<[U; 3]>, LeafFailure> {
    let text = src.unwrapped_text()?;
    match text {
        Some([w, h, b]) if w < ZERO || b < ZERO || b > h => Err(LeafFailure::InvalidReply),
        _ => Ok(text),
    }
}

#[inline]
pub(super) fn record_unwrapped(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    [w, h, b]: [U; 3],
    memo: &mut LeafMemo,
) {
    (
        memo.max_w,
        memo.nat_h,
        memo.nat_baseline,
        memo.nat_block_cap,
    ) = (w.raw(), h.raw(), b.raw(), NO_LEAF_UNIT);
    if let Some(floor) = invariant_from(src, tree, node, w).filter(|&f| f < w) {
        memo.invariant_from = floor.raw();
    }
}
