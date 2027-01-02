//! Retained content-box measurements, in logical inline and block order.
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::*;
use alloc::rc::Rc;

mod memo;
mod simple;
mod unread;
pub use memo::measure_leaf_over;
pub use unread::is_unread;
pub(crate) use unread::{may_align_baselines, reads_baseline, GivenHeights, Role, Unread};
mod metrics;
use memo::*;
pub use metrics::*;
pub use simple::{
    is_image_in_flow, is_image_of_given_width, is_simple_absolute_image, is_simple_leaf,
    measure_open_image, measure_simple_leaf, natural_image_width,
};

type U = LayoutUnit;
const ZERO: U = U::ZERO;

type Source = Rc<dyn MeasureLeaf>;

/// A refused post: the node was written after the epoch the measurement cites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeafSuperseded;

/// Each measured node's posted source, or `None` while the node awaits a post
/// for its current font. The first post creates it, so a tree that measures no
/// leaf carries no table and links none of this.
pub(crate) trait LeafTable {
    fn get(&self, node: NodeKey) -> Option<Option<&Source>>;
    fn set(&mut self, node: NodeKey, entry: Option<Option<Source>>);
    fn save(&mut self, node: NodeKey) -> bool;
    fn saved(&self, i: usize) -> &Source;
    fn restore(&mut self, node: NodeKey, was_present: bool);
    fn clear_saved(&mut self, keep: usize);
    fn retire_saved(&mut self) -> bool;
}

#[derive(Default)]
struct MeasuredLeaves {
    entries: crate::pages::Pages<Option<Source>>,
    // Posted and awaiting entries in undo order. The job records only membership.
    saved: Vec<Option<Source>>,
}

impl LeafTable for MeasuredLeaves {
    fn get(&self, node: NodeKey) -> Option<Option<&Source>> {
        self.entries.get(&node).map(Option::as_ref)
    }
    fn set(&mut self, node: NodeKey, entry: Option<Option<Source>>) {
        match entry {
            Some(entry) => self.entries.insert(node, entry),
            None => self.entries.remove(&node),
        };
    }
    fn saved(&self, i: usize) -> &Source {
        self.saved[i].as_ref().unwrap()
    }
    fn save(&mut self, node: NodeKey) -> bool {
        let Some(entry) = self.entries.get(&node) else {
            return false;
        };
        self.saved.push(entry.clone());
        true
    }
    fn restore(&mut self, node: NodeKey, was_present: bool) {
        let entry = was_present.then(|| self.saved.pop().expect("saved measured leaf"));
        self.set(node, entry);
    }
    fn retire_saved(&mut self) -> bool {
        self.saved.pop().is_some()
    }
    fn clear_saved(&mut self, keep: usize) {
        if self.saved.capacity() > keep {
            self.saved = Vec::new();
        } else {
            self.saved.clear();
        }
    }
}

/// Whether `new` is the source a box has: posting it again changes nothing.
fn same_source(current: Option<Option<&Source>>, new: Option<&Source>) -> bool {
    match (current, new) {
        (None, None) => true,
        (Some(Some(old)), Some(new)) => core::ptr::addr_eq(Rc::as_ptr(old), Rc::as_ptr(new)),
        _ => false,
    }
}

impl SimpleTree {
    /// Whether `source` is the one `node` has.
    #[cfg(debug_assertions)]
    pub(crate) fn has_source(&self, node: NodeKey, source: Option<&Source>) -> bool {
        same_source(self.leaves.as_ref().and_then(|t| t.get(node)), source)
    }

    /// Post the host's measurement of `node`, taken against the node as it
    /// stood at `measured_at` (its epoch when the host read it), or `None` when
    /// the node is no longer a measured leaf. A post that cites an older epoch
    /// is refused, so a late write cannot replace newer metrics; reposting the
    /// installed source, or absence, changes nothing.
    pub fn set_measured_leaf(
        &mut self,
        node: NodeKey,
        measured_at: Epoch,
        source: Option<Source>,
    ) -> Result<(), LeafSuperseded> {
        assert!(self.contains(node), "measured leaf requires a live node");
        let current = self.leaves.as_ref().and_then(|t| t.get(node));
        let was = current.is_some();
        if same_source(current, source.as_ref()) {
            return Ok(());
        }
        if measured_at != self.epoch(node) {
            return Err(LeafSuperseded);
        }
        let is_noted = self.is_noted(node);
        let old_final = current.and_then(|c| c.as_ref().map(|s| s.natural_block_is_final()));
        self.install_leaf(node, source, was, old_final);
        if is_noted {
            self.end_outdated_note(node);
        }
        self.touch(node);
        Ok(())
    }

    /// Replace an existing measured leaf's source without walking ancestor epochs.
    /// Returns `true` when table membership (and therefore `SubtreeDeps`) did not
    /// change, so only `node`'s local epoch was bumped.
    pub fn replace_measured_leaf_local(&mut self, node: NodeKey, source: Option<Source>) -> bool {
        assert!(self.contains(node), "measured leaf requires a live node");
        let current = self.leaves.as_ref().and_then(|t| t.get(node));
        let was = current.is_some();
        if same_source(current, source.as_ref()) {
            return true;
        }
        let old_final = current.and_then(|c| c.as_ref().map(|s| s.natural_block_is_final()));
        let local = self.install_leaf(node, source, was, old_final);
        self.touch_new_source(node);
        local
    }

    fn install_leaf(
        &mut self,
        node: NodeKey,
        source: Option<Source>,
        was: bool,
        old_final: Option<bool>,
    ) -> bool {
        let present = source.is_some();
        let new_final = source.as_ref().map(|s| s.natural_block_is_final());
        let was_unfinal = was && old_final != Some(true);
        let now_unfinal = present && new_final != Some(true);
        self.leaves
            .get_or_insert_with(|| Box::<MeasuredLeaves>::default())
            .set(node, source.map(Some));
        if was != present {
            self.set_node_has_leaf(node, present);
            if !present {
                self.refresh_node_flags(node, None);
            }
        }
        if was != present || old_final != new_final {
            self.bump_natural_gen();
        }
        // A natural height that is final is the same whatever height is offered.
        let follows_offer = [old_final, new_final].map(|natural| natural == Some(false));
        if was_unfinal != now_unfinal || follows_offer[0] != follows_offer[1] {
            let [old, new] = follows_offer.map(|follows| SubtreeDeps {
                available_block: u32::from(follows),
                ..Default::default()
            });
            let reads_h = |unfinal: bool| SubtreeHints {
                unproven_natural_height: u32::from(unfinal),
                ..Default::default()
            };
            self.adjust(
                Some(node),
                old,
                new,
                reads_h(was_unfinal),
                reads_h(now_unfinal),
            );
        }
        was == present
    }

    /// The source posted for `node`'s current inputs, if any.
    pub fn measured_leaf(&self, node: NodeKey) -> Option<&Source> {
        self.leaves.as_ref()?.get(node)?
    }
}

struct LeafFrame {
    source: Option<Source>,
    space: ConstraintSpace,
    query: Query,
}

/// Project the formatting parent's offer into the question before cache lookup.
pub(crate) fn apply_block_offer(
    tree: &dyn LayoutTree,
    node: NodeKey,
    space: &mut ConstraintSpace,
) -> Result<(), LayoutRefusal> {
    let Available::Definite(width) = space.available[0] else {
        return Ok(());
    };
    // An orthogonal box fits its content instead of filling the offer.
    if space.fixed[0].is_some() || space.orthogonal_flow || !tree.has_measured_leaf(node) {
        return Ok(());
    }
    let style = tree.style(node);
    if style.size[0].is_intrinsic_keyword()
        || style.aspect_ratio.is_some()
        || matches!(style.position, Position::Absolute | Position::Fixed)
    {
        return Ok(());
    }
    let calc = tree.calc_table();
    let automatic = resolve_length(style.size[0], space.percent_basis[0], calc)?.is_none();
    let ignored = space.ignore_own_size[0];
    let fills = if style.leaf_sizing == LeafSizing::BlockText {
        // An aligned box with a keyword limit fits its content instead.
        let fits = space.auto_inline == AutoInline::FitContent && style.has_intrinsic_bounds(0);
        automatic && !ignored && !fits
    } else {
        automatic || ignored
    };
    if fills && fills_block(tree, node, style) {
        space.fixed[0] = Some((width, Definite(true)));
    }
    Ok(())
}

/// Whether a leaf's automatic inline size fills its offer, as a block's does in block flow.
fn fills_block(tree: &dyn LayoutTree, node: NodeKey, style: &BoxStyle) -> bool {
    let can_fill = match style.leaf_sizing {
        LeafSizing::BlockText => style.float == FloatSide::None,
        LeafSizing::Block { .. } => true,
        _ => false,
    };
    can_fill
        && tree.parent(node).is_none_or(|p| {
            matches!(
                tree.style(p).display,
                Display::Block | Display::FlowRoot | Display::InlineBlock | Display::TableCell
            )
        })
}

pub(crate) fn frame(kind: &QuestionKind, source: Option<Source>) -> Box<dyn SolverFrame> {
    let (space, query) = match kind {
        QuestionKind::Intrinsic(i) => (
            i.constraint_space(),
            Query::Intrinsic {
                max_content_only: i.max_content_only,
            },
        ),
        QuestionKind::Measure(s) | QuestionKind::Layout(s) => (*s, Query::Box),
    };
    Box::new(LeafFrame {
        source,
        space,
        query,
    })
}

pub(crate) fn answer_inline(
    kind: &QuestionKind,
    source: Option<&dyn MeasureLeaf>,
    ctx: &StepContext<'_>,
    epoch: Epoch,
    memos: &mut Pages<LeafMemo>,
    budget: &mut Budget,
) -> Result<FrameAnswer, LayoutRefusal> {
    match kind {
        QuestionKind::Intrinsic(i) => {
            let space = i.constraint_space();
            let query = Query::Intrinsic {
                max_content_only: i.max_content_only,
            };
            answer(source, &space, query, ctx, epoch, Some(memos), budget)
        }
        QuestionKind::Measure(space) | QuestionKind::Layout(space) => {
            answer(source, space, Query::Box, ctx, epoch, Some(memos), budget)
        }
    }
}

#[inline(never)]
fn read_memoized_miss(
    source: Option<&dyn MeasureLeaf>,
    ctx: &StepContext<'_>,
    (env, epoch): (EnvRevision, Epoch),
    known: [Option<U>; 2],
    block_edges: U,
    memos: &mut Pages<LeafMemo>,
) -> Result<LeafMetrics, LayoutRefusal> {
    let m = read(source, ctx, known, block_edges)?;
    let is_answer = m.cacheable(known[0]) && m.baseline != Some(Baselines::UNREAD);
    if let Some(source) = source.filter(|_| is_answer) {
        let inv = known[0].and_then(|_| invariant_from(source, ctx.tree, ctx.node, m.widest_line));
        record_memo(memos.current(ctx.node, epoch, env), known, &m, inv);
    }
    Ok(m)
}

/// Whether lines that reach past the box show there.
#[cold]
pub fn shows_overflow(source: &dyn MeasureLeaf, tree: &dyn LayoutTree, node: NodeKey) -> bool {
    source.text_can_overflow() && tree.style(node).overflow.contains(&Overflow::Visible)
}

/// The inline size from which a memoized answer holds. Below its longest line, text that
/// shows reaches past the box by another amount at each size.
fn invariant_from(
    source: &dyn MeasureLeaf,
    tree: &dyn LayoutTree,
    node: NodeKey,
    line: U,
) -> Option<U> {
    let floor = source.width_invariant_from()?;
    Some(if floor < line && shows_overflow(source, tree, node) {
        line
    } else {
        floor
    })
}

/// Measures a leaf that `is_simple_leaf` accepts, using the session `LeafMemo` cache.
/// Returns `(min_w, max_w, nat_h, baseline)` (with `min_w == max_w == w` when `known[0]` is `Some(w)`),
/// or `None` where only the general solver measures it.
#[inline(never)]
pub fn measure_leaf_cached(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    known: [Option<U>; 2],
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<(U, U, U, Option<U>)> {
    if let [Some(width), Some(height)] = known {
        let style = tree.style(node);
        if style.leaf_sizing.is_replaced() {
            // A memo keeps no answer with a ratio. At a given size only the baseline is unknown.
            let answer = src.measure(known).ok().filter(|m| m.valid(known))?;
            return Some((width, width, height, answer.baseline));
        }
        if is_unread(tree, node, style) {
            return Some((width, width, height, Some(Baselines::UNREAD)));
        }
    }
    let m = ask_memoized(tree, (node, tree.epoch(node)), src, env, known, leaf_memos)?;
    Some((
        known[0].unwrap_or(m.contributions[0].min_content),
        known[0].unwrap_or(m.contributions[0].max_content),
        m.contributions[1].max_content,
        m.baseline,
    ))
}

/// The content size of an image whose host gives its ratio, or whose source has no ratio. A size
/// that is `None` follows from the other. If both are, they are natural, and an image without a
/// natural size, such as an `svg` with a `viewBox`, is left to the general solver. So is one with a
/// natural size and no width or height in its style whose ratio is not that of its rounded size: it
/// takes its width back from its height.
#[cold]
pub fn measure_image(
    s: &BoxStyle,
    src: &dyn MeasureLeaf,
    known: [Option<U>; 2],
    edges: [U; 2],
) -> Option<[U; 2]> {
    let natural = src.measure([None; 2]).ok()?;
    let size = natural.size;
    if let Some(ratio) = s.own_image_ratio().ok()? {
        let is_plain = natural.valid([None; 2])
            && (natural.has_natural_size || known != [None; 2])
            && natural.baseline.is_none()
            && natural.contributions == size.map(MinMaxSizes::fixed);
        let across = |to: usize, from: U| {
            let border = s.transfer_border_size(ratio, edges, to, from + edges[1 - to]);
            (border - edges[to]).max(ZERO)
        };
        return match known {
            _ if !is_plain => None,
            [None, Some(h)] => Some([across(0, h), h]),
            [Some(w), h] => Some([w, h.unwrap_or_else(|| across(1, w))]),
            // A natural width takes itself back from its height, which can round it.
            [None, None] => {
                let h = across(1, size[0]);
                (across(0, h) == size[0]).then_some([size[0], h])
            }
        };
    }
    let Some(ratio) = natural.ratio else {
        // Neither size gives the other. An image that has not loaded is empty, and a video 300px by
        // 150px.
        let is_plain = natural.valid([None; 2])
            && natural.baseline.is_none()
            && natural.contributions == size.map(MinMaxSizes::fixed);
        return is_plain.then(|| [0, 1].map(|axis| known[axis].unwrap_or(size[axis])));
    };
    let parts = ratio_components(ratio, size);
    let given = |v: LengthValue| v.is_nonneg_finite_px() || v.is_percentage();
    let is_plain = natural.valid([None; 2])
        && if natural.has_natural_size {
            parts.is_some() || s.size.into_iter().any(given)
        } else {
            known != [None; 2]
        }
        && natural.baseline.is_none()
        && natural.contributions == size.map(MinMaxSizes::fixed);
    if !is_plain {
        return None;
    }
    let transfer = |axis, from| transfer_natural(ratio, parts, axis, from).ok();
    Some(match known {
        [None, None] => size,
        [Some(w), None] => [w, transfer(0, w)?],
        [None, Some(h)] => [transfer(1, h)?, h],
        [Some(w), Some(h)] => [w, h],
    })
}

/// A `natural_block_is_final()` leaf's unconstrained `(min_w, max_w, nat_h, baseline)`,
/// with `min_w` only when it is known without a host question: a source that answers
/// `unwrapped_text()` is asked for no minimum, and an invalid answer refuses. Any other
/// source is measured in full.
#[inline(never)]
pub fn measure_leaf_natural(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Result<Option<(Option<U>, U, U, Option<U>)>, LeafFailure> {
    let epoch = tree.epoch(node);
    if let Some(m) = leaf_memos.get(&node).filter(|m| {
        m.epoch == epoch
            && m.env == env
            && m.max_w != NO_LEAF_UNIT
            && baseline_safe(m.nat_baseline, m.nat_block_cap, None)
    }) {
        let h = U::from_raw(m.nat_h);
        let min = (m.min_w != NO_LEAF_UNIT).then(|| U::from_raw(m.min_w));
        return Ok(Some((
            min,
            U::from_raw(m.max_w),
            h,
            memo_baseline(m.nat_baseline),
        )));
    }
    if let Some(text) = unwrapped(src)? {
        let memo = leaf_memos.current(node, epoch, env);
        record_unwrapped(tree, node, src, text, memo);
        let [w, h, b] = text;
        return Ok(Some((None, w, h, Some(b))));
    }
    let measured = measure_leaf_cached(tree, node, src, env, [None, None], leaf_memos);
    Ok(measured.map(|(min, max, h, b)| (Some(min), max, h, b)))
}

struct LeafConstraints {
    min: [U; 2],
    max: [U; 2],
    known: [Option<U>; 2],
}

impl LeafConstraints {
    #[inline(always)]
    fn new(
        style: &BoxStyle,
        space: &ConstraintSpace,
        edges: [U; 2],
        calc: &CalcTable,
        intrinsic_query: bool,
        content_block: Option<U>,
    ) -> Result<Self, UnitDiagnostic> {
        let resolve_axis = |values: [LengthValue; 2]| -> Result<_, UnitDiagnostic> {
            let mut out = [None; 2];
            for a in 0..2 {
                let size = if values[a].is_stretch() {
                    space.border_size(style, a, values[a], edges[a], calc)?
                } else {
                    resolve_length(values[a], space.percent_basis[a], calc)?
                        .map(|v| style.specified_border_size(v, a, edges[a]))
                };
                out[a] = size.map(|v| (v - edges[a]).max(ZERO));
            }
            Ok(out)
        };
        let specified = if style.size == [LengthValue::Auto; 2] {
            [None; 2]
        } else {
            resolve_axis(style.size)?
        };
        let mut min = if (style.min_size[0].is_auto() || style.min_size[0].is_zero_px())
            && (style.min_size[1].is_auto() || style.min_size[1].is_zero_px())
        {
            [ZERO; 2]
        } else {
            let mut min = resolve_axis(style.min_size)?;
            for a in 0..2 {
                if min[a].is_none() {
                    min[a] = space
                        .border_minimum(style, a, edges[a], calc)?
                        .map(|v| (v - edges[a]).max(ZERO));
                }
            }
            min.map(Option::unwrap_or_default)
        };
        if intrinsic_query && style.leaf_sizing.is_replaced() && space.percent_basis[0].is_none() {
            if let Some(v) = resolve_length(style.min_size[0], Some(ZERO), calc)? {
                min[0] = style.box_sizing.border_size(v, edges[0]) - edges[0];
            }
        }
        let mut max = if style.max_size == [LengthValue::Auto; 2] {
            [U::MAX; 2]
        } else {
            resolve_axis(style.max_size)?.map(|v| v.unwrap_or(U::MAX))
        };
        if let Some(content) = content_block {
            if style.min_size[1].is_intrinsic_keyword() {
                min[1] = content;
            }
            if style.max_size[1].is_intrinsic_keyword() {
                max[1] = content;
            }
        }
        for a in 0..2 {
            if space.ignore_own_bounds[a] {
                (min[a], max[a]) = (ZERO, U::MAX);
            }
        }
        let clamp = |a: usize, v: U| v.min(max[a]).max(min[a]);
        let mut known = [0, 1].map(|a| {
            space.fixed[a]
                .map(|(v, _)| clamp(a, (v - edges[a]).max(ZERO)))
                .or_else(|| {
                    specified[a]
                        .filter(|_| !space.ignore_own_size[a])
                        .map(|v| clamp(a, v))
                })
        });
        // An out-of-flow box is offered its shrink-to-fit width (CSS Positioned Layout 3
        // §5.1), so its text wraps there.
        if known[0].is_none()
            && matches!(style.position, Position::Absolute | Position::Fixed)
            && !intrinsic_query
            && !style.leaf_sizing.is_replaced()
            && !style.size[0].is_intrinsic_keyword()
            && (known[1].is_none() || style.aspect_ratio.is_none())
        {
            if let Available::Definite(v) = space.available[0] {
                known[0] = Some(clamp(0, (v - edges[0]).max(ZERO)));
            }
        }
        Ok(Self { min, max, known })
    }
}

#[inline(never)]
fn read_memoized(
    source: Option<&dyn MeasureLeaf>,
    ctx: &StepContext<'_>,
    (env, epoch): (EnvRevision, Epoch),
    known: [Option<U>; 2],
    block_edges: U,
    allow_definite_reuse: bool,
    memos: Option<&mut Pages<LeafMemo>>,
) -> Result<LeafMetrics, LayoutRefusal> {
    let style = ctx.tree.style(ctx.node);
    // A memo holds what the host said, which is not the size of a contained object.
    let can_memo = !matches!(style.leaf_sizing, LeafSizing::Block { .. })
        && source.is_some_and(|s| s.natural_block_is_final())
        && contained_object(style).is_none();
    let Some(memos) = memos.filter(|_| can_memo) else {
        return read(source, ctx, known, block_edges);
    };
    if let Some(hit) = memos
        .get(&ctx.node)
        .filter(|m| m.epoch == epoch && m.env == env)
        .and_then(|m| lookup_memo(m, source, known, allow_definite_reuse))
    {
        return Ok(hit);
    }
    read_memoized_miss(source, ctx, (env, epoch), known, block_edges, memos)
}

#[cold]
#[inline(never)]
fn read_em_block(
    em: [u8; 2],
    ctx: &StepContext<'_>,
    known: [Option<U>; 2],
) -> Result<LeafMetrics, LayoutRefusal> {
    let font = f64::from(ctx.tree.text_style(ctx.node).font.size);
    let size = |a: usize| U::saturating_from_f64(f64::from(em[a]) * font, Rounding::Trunc);
    let mut answer = LeafMetrics::fixed([size(0)?, size(1)?]);
    for (size, known) in answer.size.iter_mut().zip(known) {
        *size = known.unwrap_or(*size);
    }
    Ok(answer)
}

/// The size overrides of a replaced object under size containment.
#[inline]
fn contained_object(style: &BoxStyle) -> Option<&SizeContainment> {
    if !style.leaf_sizing.is_replaced() {
        return None;
    }
    style.size_containment()
}

#[inline(never)]
fn read(
    source: Option<&dyn MeasureLeaf>,
    ctx: &StepContext<'_>,
    known: [Option<U>; 2],
    _block_edges: U,
) -> Result<LeafMetrics, LayoutRefusal> {
    let style = ctx.tree.style(ctx.node);
    if let LeafSizing::Block { em } = style.leaf_sizing {
        return read_em_block(em, ctx, known);
    }
    if let Some(size) = unread::given_size(ctx, style, known) {
        return Ok(size);
    }
    // CSS Containment 2 §3.1 removes the object's natural ratio as well as
    // its dimensions. The host is still asked, at the size this leaves, for
    // the object's baseline.
    let contained = contained_object(style)
        .map(|size| {
            let inner = [size.inline, size.block].map(|size| size.unwrap_or(ZERO));
            LeafMetrics::fixed(inner).measure(known)
        })
        .transpose()
        .map_err(LayoutRefusal::Leaf)?;
    let known = contained.map_or(known, |object| object.size.map(Some));
    let source = source.ok_or(LayoutRefusal::Leaf(LeafFailure::Unavailable))?;
    #[cfg(exact_text_fit)]
    let measured = source.measure_with_edges(known, _block_edges);
    #[cfg(not(exact_text_fit))]
    let measured = source.measure(known);
    let mut answer = measured.map_err(LayoutRefusal::Leaf)?;
    if answer.compresses {
        answer.compress(ctx.tree, ctx.node);
    }
    if !answer.valid(known) {
        return Err(LayoutRefusal::Leaf(LeafFailure::InvalidReply));
    }
    Ok(contained.map_or(answer, |object| LeafMetrics {
        baseline: answer.baseline,
        ..object
    }))
}

#[cold]
#[inline(never)]
fn check_unsupported_measurement(text: &TextStyle, writing: Writing) -> Result<(), LayoutRefusal> {
    if let Some(name) = text
        .properties
        .as_ref()
        .and_then(|props| props.unsupported_measurement(text, writing))
    {
        return Err(LayoutRefusal::UnlinkedSolver(name));
    }
    Ok(())
}

/// What a leaf is asked: an intrinsic contribution, or a box in a space.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Intrinsic { max_content_only: bool },
    Box,
}

#[inline(never)]
fn answer(
    source: Option<&dyn MeasureLeaf>,
    space: &ConstraintSpace,
    query: Query,
    ctx: &StepContext<'_>,
    epoch: Epoch,
    mut memos: Option<&mut Pages<LeafMemo>>,
    budget: &mut Budget,
) -> Result<FrameAnswer, LayoutRefusal> {
    let intrinsic_query = query != Query::Box;
    let info = ctx.tree.node_info(ctx.node);
    if !info.children.is_empty() || info.has_text {
        return Err(LayoutRefusal::Leaf(LeafFailure::HasChildren));
    }
    let style = info.style;
    if matches!(
        style.leaf_sizing,
        LeafSizing::BlockText | LeafSizing::Button
    ) {
        let text = ctx.tree.text_style(ctx.node);
        if text.properties.is_some() {
            check_unsupported_measurement(text, style.writing)?;
        }
    }
    let calc = ctx.tree.calc_table();
    let padding = resolve_nonneg_edges(&style.padding, space.padding_basis(), calc)?;
    let mut edges = edge_extents(style.writing, padding, style.padding_edge_inset());
    space.fit_edges(style, &mut edges, calc)?;
    let content =
        if style.has_content_block_limits() && !intrinsic_query && !space.ignore_own_bounds[1] {
            Some(content_block(source, space, ctx, epoch, memos.as_deref_mut(), budget)? - edges[1])
        } else {
            None
        };
    let LeafConstraints {
        min,
        max,
        mut known,
    } = LeafConstraints::new(style, space, edges, calc, intrinsic_query, content)?;
    let clamp = |a: usize, v: U| v.min(max[a]).max(min[a]);
    // Both sizes can be known and still not tell how far text reaches past them.
    let allow_definite_reuse = style.aspect_ratio.is_none()
        && !style.leaf_sizing.is_replaced()
        && !source.is_some_and(|source| source.text_can_overflow());
    let authored = AspectRatio::preferred(style.aspect_ratio)?
        .filter(|_| !style.leaf_sizing.ratio_from_host());
    let replaced = style.leaf_sizing.is_replaced();
    let intrinsic_bounds = !space.ignore_own_bounds[0] && style.has_intrinsic_bounds(0);
    let measures_text = !replaced
        && style.aspect_ratio.is_none()
        && !intrinsic_bounds
        && !matches!(style.leaf_sizing, LeafSizing::Block { .. });
    let text = source.filter(|s| measures_text && s.natural_block_is_final());
    let mut keyword = style.size[0].is_intrinsic_keyword();
    let mut measure_natural = |src: &dyn MeasureLeaf| {
        // A frame resumed without the job's memos measures into a scratch table.
        let mut scratch = Pages::default();
        let memos = memos.as_deref_mut().unwrap_or(&mut scratch);
        measure_leaf_natural(ctx.tree, ctx.node, src, space.env, memos).map_err(LayoutRefusal::Leaf)
    };
    if style.size[0] == LengthValue::Keyword(SizeKeyword::MaxContent)
        && !space.ignore_own_size[0]
        && known[0].is_none()
    {
        // The width of the text on one line, which is asked for alone, is the box's as a length is.
        if let Some((_, width, ..)) = text.map(&mut measure_natural).transpose()?.flatten() {
            known[0] = Some(clamp(0, width));
            keyword = false;
        }
    }
    let probe = if replaced
        && ((!space.ignore_own_bounds[1] && style.has_intrinsic_bounds(1))
            || (!space.ignore_own_size[1] && style.size[1].is_intrinsic_keyword()))
        && (known[0].is_none() || intrinsic_bounds)
    {
        // A host given a block target can transfer it through its own ratio
        // before we have fitted the limits or applied an authored ratio.
        [None; 2]
    } else if !replaced && intrinsic_bounds {
        // Constrained text reports the offered width as both contributions.
        [None, known[1]]
    } else {
        known
    };
    let publish =
        |size, text: &LeafMetrics| leaf_fragment(ctx, space, style, padding, size, text, known[1]);
    // A question that reads no min-content contribution takes the natural size
    // alone, so a text leaf asks its host for no minimum. A box offered a definite or
    // max-content inline size reads only the measured size.
    let reads_minimum = match query {
        Query::Intrinsic { max_content_only } => !max_content_only,
        Query::Box => {
            space.available.contains(&Available::MinContent)
                || space.orthogonal_flow && known[0].is_none()
        }
    };
    let mut natural = None;
    if !reads_minimum && probe == [None; 2] && !style.is_scroll_container() && !keyword {
        natural = text.map(measure_natural).transpose()?.flatten();
    }
    if let (Some((_, max_w, _, _)), true) = (natural, intrinsic_query) {
        return Ok(FrameAnswer::Intrinsic(MinMaxSizes {
            min_content: clamp(0, ZERO) + edges[0],
            max_content: clamp(0, max_w) + edges[0],
        }));
    }
    let mut measure = |constraints| {
        read_memoized(
            source,
            ctx,
            (space.env, epoch),
            constraints,
            edges[1],
            allow_definite_reuse,
            memos.as_deref_mut(),
        )
    };
    let answer = match natural {
        Some((_, w, h, baseline)) => LeafMetrics {
            baseline,
            ..LeafMetrics::fixed([w, h])
        },
        None => measure(probe)?,
    };
    let simple = !replaced
        && style.aspect_ratio.is_none()
        && answer.ratio.is_none()
        && !style.is_scroll_container()
        && !keyword
        && !intrinsic_bounds;
    if !simple {
        return answer_complex(
            source,
            space,
            intrinsic_query,
            ctx,
            style,
            padding,
            edges,
            min,
            max,
            known,
            authored,
            answer,
            budget,
        );
    }
    if intrinsic_query {
        let intrinsic = answer.contributions[0];
        // Every path answers a max-content-only question with the same lower bound.
        let min_content = if reads_minimum {
            intrinsic.min_content
        } else {
            ZERO
        };
        return Ok(FrameAnswer::Intrinsic(MinMaxSizes {
            min_content: known[0].unwrap_or_else(|| clamp(0, min_content)) + edges[0],
            max_content: known[0].unwrap_or_else(|| clamp(0, intrinsic.max_content)) + edges[0],
        }));
    }
    let offered = |metrics: &LeafMetrics| {
        [0, 1].map(|a| match space.available[a] {
            Available::MinContent => metrics.contributions[a].min_content,
            Available::MaxContent => metrics.contributions[a].max_content,
            // An orthogonal parent leaves the fit to the box.
            Available::Definite(room) if a == 0 && space.orthogonal_flow => {
                let widths = metrics.contributions[0];
                (room - edges[0])
                    .min(widths.max_content)
                    .max(widths.min_content)
            }
            Available::Definite(_) => metrics.size[a],
        })
    };
    let requested = offered(&answer);
    let mut size = [0, 1].map(|a| known[a].unwrap_or_else(|| clamp(a, requested[a])) + edges[a]);
    let mut measured = answer;
    if known == [None; 2] {
        let used = [0, 1].map(|a| size[a] - edges[a]);
        let measured_at = [answer.size[0], requested[1]];
        if let Some(axis) = (0..2).find(|&a| used[a] != measured_at[a]) {
            let mut constrained = [None; 2];
            constrained[axis] = Some(used[axis]);
            measured = measure(constrained)?;
            let mut revised = offered(&measured);
            revised[axis] = used[axis];
            size = [0, 1].map(|a| known[a].unwrap_or_else(|| clamp(a, revised[a])) + edges[a]);
        }
    }
    let final_known = [0, 1].map(|a| Some(size[a] - edges[a]));
    if final_known.map(Option::unwrap) != measured.size {
        measured = measure(final_known)?;
    }
    Ok(publish(size, &measured))
}

/// The border-box height of the leaf at its used width, which its `min-content` and other
/// keyword limits in the block axis refer to (CSS Sizing 3 §5.2).
#[cold]
#[inline(never)]
fn content_block(
    source: Option<&dyn MeasureLeaf>,
    space: &ConstraintSpace,
    ctx: &StepContext<'_>,
    epoch: Epoch,
    memos: Option<&mut Pages<LeafMemo>>,
    budget: &mut Budget,
) -> Result<U, LayoutRefusal> {
    let mut space = space.clone();
    space.fixed[1] = None;
    space.ignore_own_size[1] = true;
    space.ignore_own_bounds[1] = true;
    let natural = answer(source, &space, Query::Box, ctx, epoch, memos, budget)?;
    let FrameAnswer::Layout(id) = natural else {
        unreachable!("a box question returns a layout")
    };
    let vertical = ctx.tree.style(ctx.node).writing.mode.is_vertical();
    let size = ctx.arena.with(id, |f| f.size);
    ctx.arena.release(id);
    Ok(if vertical { size.width } else { size.height })
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn answer_complex(
    source: Option<&dyn MeasureLeaf>,
    space: &ConstraintSpace,
    intrinsic_query: bool,
    ctx: &StepContext<'_>,
    style: &BoxStyle,
    padding: [U; 4],
    edges: [U; 2],
    mut min: [U; 2],
    mut max: [U; 2],
    mut known: [Option<U>; 2],
    authored: Option<AspectRatio>,
    mut answer: LeafMetrics,
    _budget: &mut Budget,
) -> Result<FrameAnswer, LayoutRefusal> {
    let calc = ctx.tree.calc_table();
    let replaced = style.leaf_sizing.is_replaced();
    let measure = |known| read(source, ctx, known, edges[1]);
    let clamp_bounds = |a: usize, min: [U; 2], max: [U; 2], v: U| v.min(max[a]).max(min[a]);
    let available_inline = space.inline_offer().map(|v| (v - edges[0]).max(ZERO));
    let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
    let natural = answer.ratio.filter(|_| authored.is_none());
    let natural_components = natural
        .filter(|_| replaced)
        .and_then(|ratio| ratio_components(ratio, answer.size));
    let has_ratio = natural.is_some() || authored.is_some();
    let cyclic_inline = intrinsic_query && replaced && space.percent_basis[0].is_none();
    let cyclic_preferred =
        cyclic_inline && !space.ignore_own_size[0] && style.size[0].reads_basis(calc);
    let cyclic_maximum =
        cyclic_inline && !space.ignore_own_bounds[0] && style.max_size[0].reads_basis(calc);
    // A default width gives an image a height, and that its width.
    let round_trip_default =
        cyclic_preferred && !answer.has_natural_size && style.size[0].is_percentage_in(calc);
    // An image without a natural size fills its offer. One that has not loaded does not beside a
    // percentage width: as an item it can then shrink to nothing.
    let fills_offer = has_ratio
        && !answer.has_natural_size
        && (answer.size[0] != ZERO || !style.size[0].reads_basis(calc));
    if replaced && !answer.has_natural_size && has_ratio {
        answer.contributions[0].min_content = ZERO;
        if !style.size[0].reads_basis(calc) {
            answer.contributions[0].max_content = ZERO;
        }
    }
    let ratio_edges = if authored.is_some() && style.ratio_box_sizing() == BoxSizing::BorderBox {
        edges
    } else {
        [ZERO; 2]
    };
    let transfer = |axis: usize, value: U| -> Result<U, UnitDiagnostic> {
        let from = value + ratio_edges[axis];
        let vertical = style.writing.mode.is_vertical();
        let to_width = (axis == 1) ^ vertical;
        let to = match (natural, authored) {
            (Some(ratio), _) => transfer_natural(ratio, natural_components, axis, from)?,
            (None, Some(ratio)) => ratio.transfer(from, to_width),
            (None, None) => unreachable!("a ratio was selected"),
        };
        Ok((to - ratio_edges[1 - axis]).max(ZERO))
    };
    // The content widths of a text whose height, or limits of its height, give it others.
    let through_ratio =
        |block: Option<U>, [lo, hi]: [U; 2]| -> Result<MinMaxSizes, UnitDiagnostic> {
            let upper = match hi {
                U::MAX => U::MAX,
                hi => transfer(1, hi)?,
            };
            let fit = InlineTransfer {
                size: block.map(|v| transfer(1, v)).transpose()?,
                limits: [transfer(1, lo)?, upper],
                content_minimum: style.ratio_can_grow_to_content(0),
            };
            Ok(fit.apply(answer.contributions[0]))
        };
    if intrinsic_query && !replaced && style.uses_intrinsic_keyword(0) {
        let (preferred, specified) = if space.ignore_own_size[0] {
            (None, None)
        } else {
            (style.size[0].intrinsic_keyword(), known[0])
        };
        let content = if has_ratio && !space.ignore_own_size[0] {
            through_ratio(known[1], [min[1], max[1]])?
        } else {
            answer.contributions[0]
        };
        let sizes = content.contribution(
            style,
            [min[0], max[0]],
            space.ignore_own_bounds[0],
            preferred,
            specified,
        );
        return Ok(FrameAnswer::Intrinsic(MinMaxSizes {
            min_content: sizes.min_content + edges[0],
            max_content: sizes.max_content + edges[0],
        }));
    }
    if replaced || style.uses_intrinsic_keyword(0) {
        // Fit the definite inline size before it supplies block limits.
        // Otherwise a constrained block size can determine the inline size.
        let ratio_only = replaced && has_ratio && !answer.has_natural_size;
        let inline_limits = answer.contributions[0].inline_limits(
            style,
            [min[0], max[0]],
            available_inline,
            space.ignore_own_bounds[0],
        );
        let natural_block = || {
            let inline = if fills_offer {
                available_inline.unwrap_or(ZERO)
            } else {
                answer.contributions[0].max_content
            };
            transfer(0, inline.min(inline_limits[1]).max(inline_limits[0]))
        };
        let pending_bounds =
            replaced && !space.ignore_own_bounds[1] && style.has_intrinsic_bounds(1);
        let order: &[usize] = if !replaced {
            &[0]
        } else if known[0].is_some() {
            &[0, 1]
        } else {
            &[1, 0]
        };
        for &axis in order {
            if !style.uses_intrinsic_keyword(axis) {
                continue;
            }
            let available = match space.available[axis] {
                Available::Definite(v) => Some((v - edges[axis]).max(ZERO)),
                Available::MinContent if !replaced => Some(ZERO),
                _ => None,
            };
            let sizes = match (axis, known[1 - axis]) {
                (_, block) if has_ratio && !replaced => through_ratio(block, [min[1], max[1]])?,
                (0, Some(block))
                    if has_ratio
                        && answer.has_natural_size
                        && known[0].is_some()
                        && pending_bounds =>
                {
                    // The block target still depends on the inline fit. Start
                    // with the natural size, then transfer the fitted inline size.
                    let fit = BlockFit {
                        target: Some(block),
                        limits: [min[1], max[1]],
                    };
                    let block = fit.resolve(style, natural_block()?);
                    MinMaxSizes::fixed(transfer(1, block)?)
                }
                (_, Some(other)) if has_ratio => MinMaxSizes::fixed(transfer(1 - axis, other)?),
                // A ratio alone contributes zero during intrinsic measurement.
                // Leave the inline size automatic until layout has an offer.
                (0, None) if ratio_only => continue,
                (0, None) if replaced && has_ratio => {
                    let lower = transfer(1, min[1])?;
                    let upper = if max[1] == U::MAX {
                        U::MAX
                    } else if pending_bounds && style.min_size[1].is_intrinsic_keyword() {
                        transfer(1, max[1].max(natural_block()?))?
                    } else {
                        transfer(1, max[1])?
                    };
                    answer.contributions[0].constrained([lower, upper], None, None)
                }
                (1, None) if has_ratio => MinMaxSizes::fixed(natural_block()?),
                _ => answer.contributions[axis],
            };
            let keyword =
                |value: LengthValue| value.intrinsic_keyword()?.evaluate(sizes, available);
            if !space.ignore_own_bounds[axis] {
                if let Some(v) = keyword(style.min_size[axis]) {
                    min[axis] = min[axis].max(v);
                }
                if let Some(v) = keyword(style.max_size[axis]) {
                    max[axis] = max[axis].min(v);
                }
            }
            // A ratio-only block size follows the used inline size to avoid rounding twice.
            if !space.ignore_own_size[axis] && !(axis == 1 && ratio_only) {
                known[axis] = known[axis].or_else(|| keyword(style.size[axis]));
            }
            known[axis] = known[axis].map(|v| clamp_bounds(axis, min, max, v));
        }
    }
    if has_ratio && !replaced {
        // The block solver's steps for a preferred ratio (CSS Sizing 4 §§5.1–5.2).
        let mut size = known;
        let mut grows = [false; 2];
        if size == [None; 2] && !space.ignore_own_size[0] {
            min[0] = clamp_bounds(0, min, max, transfer(1, min[1])?);
            if max[1] != U::MAX {
                max[0] = max[0].min(transfer(1, max[1])?.max(min[0]));
            }
        }
        let clamp = |a: usize, v: U| clamp_bounds(a, min, max, v);
        if let ([None, Some(block)], false) = (size, space.ignore_own_size[0]) {
            size[0] = Some(clamp(0, transfer(1, block)?));
            grows[0] = style.automatic_content_minimum(0);
        }
        let content = if size[0].is_none() || grows[0] {
            measure([None; 2])?.contributions[0]
        } else {
            answer.contributions[0]
        };
        let inline = |content: U| match size[0] {
            Some(size) if grows[0] => size.max(clamp(0, content)),
            Some(size) => size,
            None => clamp(0, content),
        };
        let least = inline(content.min_content);
        if intrinsic_query {
            return Ok(FrameAnswer::Intrinsic(MinMaxSizes {
                min_content: least + edges[0],
                max_content: size[0].map_or_else(|| inline(content.max_content), |_| least)
                    + edges[0],
            }));
        }
        let fits = space.auto_inline == AutoInline::FitContent || space.orthogonal_flow;
        let width = match (size[0], available_inline) {
            (None, Some(offer)) if !fits && fills_block(ctx.tree, ctx.node, style) => {
                clamp(0, offer)
            }
            (None, Some(offer)) => inline(content.max_content.min(offer).max(content.min_content)),
            (None, None) if space.available[0] == Available::MaxContent => {
                inline(content.max_content)
            }
            _ => least,
        };
        let mut measured = measure([Some(width), None])?;
        let transferred = transfer(0, width)?;
        let limited = space.fit_ratio_block(style, size[1], [min[1], max[1]], || Some(transferred));
        let height = match limited.or(size[1]) {
            Some(height) => height,
            None => {
                let height = clamp(1, transferred);
                if space.ratio_block_grows_to_content(style) {
                    height.max(clamp(1, measured.size[1]))
                } else {
                    height
                }
            }
        };
        if measured.size != [width, height] {
            measured = measure([Some(width), Some(height)])?;
        }
        return Ok(leaf_fragment(
            ctx,
            space,
            style,
            padding,
            [width + edges[0], height + edges[1]],
            &measured,
            known[1],
        ));
    }
    let clamp = |a: usize, v: U| clamp_bounds(a, min, max, v);
    let size_for = |inline: U, block: U| -> Result<[U; 2], LayoutRefusal> {
        let mut size = [known[0].unwrap_or(inline), known[1].unwrap_or(block)];
        if has_ratio {
            if known[0].is_none() && known[1].is_some() {
                size[0] = transfer(1, size[1])?;
            } else if known[1].is_none() {
                if !answer.has_natural_size && known[0].is_none() {
                    size[0] = size[0].max(transfer(1, ZERO)?);
                }
                size[0] = clamp(0, size[0]);
                // An image that no limit narrows keeps its natural size. That is what it counts for
                // its container's content, and an item's width can come from either. A width that
                // a limit gave follows the rounded height, as in Chromium.
                let keeps_natural_size = authored.is_none()
                    && answer.has_natural_size
                    && known[0].is_none()
                    && size[0] == answer.size[0];
                size[1] = if keeps_natural_size {
                    answer.size[1]
                } else {
                    transfer(0, size[0])?
                };
                let block = clamp(1, size[1]);
                if known[0].is_none()
                    && (block != size[1]
                        || round_trip_default
                        || replaced
                            && (authored.is_some() || !intrinsic_query && !keeps_natural_size)
                            && (answer.has_natural_size || positioned))
                {
                    size[0] = transfer(1, block)?;
                }
            }
        }
        Ok([0, 1].map(|a| known[a].unwrap_or_else(|| clamp(a, size[a])) + edges[a]))
    };
    let intrinsic = answer.contributions[0];
    if intrinsic_query {
        let min_content = if cyclic_preferred || cyclic_maximum {
            #[cfg(debug_assertions)]
            {
                _budget.layout_work.cyclic_leaf_preferred += u32::from(cyclic_preferred);
                _budget.layout_work.cyclic_leaf_maxima += u32::from(cyclic_maximum);
            }
            min[0] + edges[0]
        } else {
            size_for(intrinsic.min_content, answer.size[1])?[0]
        };
        return Ok(FrameAnswer::Intrinsic(MinMaxSizes {
            min_content,
            max_content: size_for(intrinsic.max_content, answer.size[1])?[0],
        }));
    }
    let offered = |metrics: &LeafMetrics| {
        [0, 1].map(|a| match space.available[a] {
            Available::MinContent => metrics.contributions[a].min_content,
            Available::MaxContent => metrics.contributions[a].max_content,
            Available::Definite(_) if a == 0 && fills_offer => available_inline.unwrap(),
            Available::Definite(_)
                if a == 0
                    && (space.auto_inline == AutoInline::FitContent
                        || space.orthogonal_flow && !replaced) =>
            {
                available_inline
                    .unwrap()
                    .min(intrinsic.max_content)
                    .max(intrinsic.min_content)
            }
            Available::Definite(_) => metrics.size[a],
        })
    };
    let requested = offered(&answer);
    let mut size = size_for(requested[0], requested[1])?;
    let mut measured = answer;
    if !has_ratio && (known == [None; 2] || known[0].is_some_and(|w| w != answer.size[0])) {
        let used = [0, 1].map(|a| size[a] - edges[a]);
        let measured_at = [answer.size[0], requested[1]];
        if let Some(axis) = (0..2).find(|&a| used[a] != measured_at[a]) {
            let mut constrained = known;
            constrained[axis] = Some(used[axis]);
            measured = measure(constrained)?;
            let mut revised = offered(&measured);
            revised[axis] = used[axis];
            size = size_for(revised[0], revised[1])?;
        }
    }
    let final_known = [0, 1].map(|a| Some(size[a] - edges[a]));
    if final_known.map(Option::unwrap) != measured.size {
        measured = measure(final_known)?;
    }
    Ok(leaf_fragment(
        ctx, space, style, padding, size, &measured, known[1],
    ))
}

/// The box with the lines that show past it, or `None` where none does. A line wider than the box
/// starts at the box's start edge (CSS Text 3 §6.1), which is the top or the bottom of a vertical text.
#[inline]
fn shown_lines(
    tree: &dyn LayoutTree,
    node: NodeKey,
    measured: &LeafMetrics,
    size: LayoutSize,
    edges: [U; 4],
) -> Option<LayoutRect> {
    if measured.overflows() {
        shown_past_box(tree, node, measured, size, edges)
    } else {
        None
    }
}

#[cold]
#[inline(never)]
fn shown_past_box(
    tree: &dyn LayoutTree,
    node: NodeKey,
    measured: &LeafMetrics,
    size: LayoutSize,
    [top, right, bottom, left]: [U; 4],
) -> Option<LayoutRect> {
    let style = tree.style(node);
    let source = tree.leaf_source(node).flatten()?;
    if !shows_overflow(source.as_ref(), tree, node) || is_unread(tree, node, style) {
        return None;
    }
    let inset = style.padding_edge_inset();
    let lines = [measured.reach(), measured.contributions[1].max_content];
    let [width, height] = physical(style, lines);
    let text = LayoutSize { width, height };
    let [from_right, from_bottom] = style.writing.reversed_physical_axes();
    let x = if from_right {
        size.width - right - inset.right - width
    } else {
        left + inset.left
    };
    let y = if from_bottom {
        size.height - bottom - inset.bottom - height
    } else {
        top + inset.top
    };
    let mut bounds = ScrollContent::default();
    bounds.include(border_box(text), LayoutPoint { x, y });
    Some(bounds.border_overflow(size))
}

/// The bit of `Pages::reaches` that a text shares with others.
#[inline(always)]
fn reach_bit(node: NodeKey) -> u64 {
    1 << (node.index % u64::BITS)
}

/// [`ColdContext::show_lines`] for a text that shares its bit with one whose lines show past its box.
#[cold]
#[inline(never)]
fn show_lines(
    ctx: &StepContext<'_>,
    (node, info): (NodeKey, &NodeInfo<'_>),
    id: FragmentId,
    overflow: &mut LayoutRect,
    memos: &mut Pages<LeafMemo>,
) {
    let memo = memos.get(&node).filter(|memo| memo.epoch == info.epoch);
    if memos.reaches & reach_bit(node) == 0 || memo.is_some_and(|memo| !memo.reaches) {
        debug_assert_eq!(past_own_box(ctx, id, memos), None, "{node:?}");
        return;
    }
    if let Some(shown) = past_own_box(ctx, id, memos) {
        ctx.arena.set_overflow(id, shown);
        *overflow = ctx.arena.with(id, |f| f.overflow_for_parent(info.style));
    }
}

/// The overflow of the box in `id`, if it is a text whose lines show past it.
fn past_own_box(
    ctx: &StepContext<'_>,
    id: FragmentId,
    memos: &mut Pages<LeafMemo>,
) -> Option<LayoutRect> {
    let tree = ctx.tree;
    let (node, epoch, env, size, padding) = ctx.arena.with_space(id, |f, space| {
        (f.node, f.key.1, space.env, f.size, f.padding)
    });
    let (source, style) = (tree.leaf_source(node).flatten()?, tree.style(node));
    if !shows_overflow(source.as_ref(), tree, node) || is_unread(tree, node, style) {
        return None;
    }
    debug_assert_eq!(style.writing.mode, WritingMode::HorizontalTb);
    let inset = style.padding_edge_inset();
    let width = size.width - padding.left - padding.right - inset.left - inset.right;
    let height = size.height - padding.top - padding.bottom - inset.top - inset.bottom;
    let (memo, known) = (memos.current(node, epoch, env), [Some(width), None]);
    let kept = lookup_memo(memo, Some(source.as_ref()), known, false);
    let mut measured = kept.or_else(|| source.measure(known).ok())?;
    measured.size[1] = height;
    let edges = [padding.top, padding.right, padding.bottom, padding.left];
    shown_lines(tree, node, &measured, size, edges)
}

impl ColdContext<'_> {
    /// A text can show below its box, which was made shorter than its lines.
    pub fn note_reach(&mut self, node: NodeKey) {
        self.leaf_memos.reaches |= reach_bit(node);
        if let Some(memo) = self.leaf_memos.get_mut(&node) {
            memo.reaches = true;
        }
    }

    /// Where the box without children in `id` is a text whose lines show past it, adds them to
    /// its overflow and to `overflow`, the part of it that counts for its parent.
    #[inline(always)]
    pub fn show_lines(
        &mut self,
        ctx: &StepContext<'_>,
        child: (NodeKey, &NodeInfo<'_>),
        id: FragmentId,
        overflow: &mut LayoutRect,
    ) {
        let shares_bit = self.leaf_memos.reaches & reach_bit(child.0) != 0;
        if (shares_bit || cfg!(debug_assertions)) && child.1.has_leaf {
            show_lines(ctx, child, id, overflow, self.leaf_memos);
        }
    }
}

/// The width and the height of an inline and a block size.
#[inline]
fn physical(style: &BoxStyle, [inline, block]: [U; 2]) -> [U; 2] {
    if style.writing.mode.is_vertical() {
        [block, inline]
    } else {
        [inline, block]
    }
}

#[inline]
fn leaf_fragment(
    ctx: &StepContext<'_>,
    space: &ConstraintSpace,
    style: &BoxStyle,
    [top, right, bottom, left]: [U; 4],
    size: [U; 2],
    measured: &LeafMetrics,
    known_block: Option<U>,
) -> FrameAnswer {
    let border = style.padding_edge_inset();
    let block_start = match style.writing.mode {
        WritingMode::HorizontalTb => top + border.top,
        WritingMode::VerticalRl | WritingMode::SidewaysRl => right + border.right,
        WritingMode::VerticalLr | WritingMode::SidewaysLr => left + border.left,
    };
    // An answer to another question about the box can have a baseline and lines past it.
    let line = if is_unread(ctx.tree, ctx.node, style) {
        Some(Baselines::UNREAD)
    } else {
        measured.baseline
    };
    let baseline = line.map(|b| b + block_start);
    let [width, height] = physical(style, size);
    let size = LayoutSize { width, height };
    let scroll = style
        .is_scroll_container()
        .then(|| {
            ScrollContent::default().finish(style, size, space.writing.reversed_physical_axes())
        })
        .flatten();
    let overflow = shown_lines(
        ctx.tree,
        ctx.node,
        measured,
        size,
        [top, right, bottom, left],
    )
    .unwrap_or(border_box(size));
    FrameAnswer::Layout(ctx.arena.insert(Fragment {
        node: ctx.node,
        key: ctx.key.unwrap(),
        size,
        overflow,
        padding: LayoutSides {
            top,
            right,
            bottom,
            left,
        },
        border: style.border,
        scroll,
        baselines: Baselines {
            first: baseline,
            last: baseline,
        },
        bfc_block_offset: (!space.new_formatting_context).then(|| {
            space.bfc_offset.map_or(
                space.margin_strut.positive + space.margin_strut.negative,
                |p| p.y,
            )
        }),
        exclusions_out: space.exclusions.filter(|_| !space.new_formatting_context),
        proof: if known_block.is_some() && space.fixed[1].is_none_or(|(_, d)| d.0) {
            HeightProof::Definite
        } else {
            HeightProof::Measured
        },
        ..Default::default()
    }))
}

impl SolverFrame for LeafFrame {
    fn step(&mut self, ctx: &mut StepContext<'_>, budget: &mut Budget) -> FrameStep {
        answer(
            self.source.as_deref(),
            &self.space,
            self.query,
            ctx,
            Epoch(0),
            None,
            budget,
        )
        .map_or_else(FrameStep::Refuse, FrameStep::Finish)
    }
}
