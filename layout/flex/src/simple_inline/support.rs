//! Support helpers for the synchronous inline flex fast path: compact item model,
//! CSS §9.7 distribution, read-only intrinsic probing, and simple `position: absolute`
//! child placement.
use super::abs::abs_child_is_simple;
use super::images::image_child_is_simple;
use super::line::rises_over_ratio;
use crate::alignment::cross_offset;
use crate::distribution::{factor, PhaseShares};
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

pub(super) const MAX_INLINE_ITEMS: usize = 16;
pub(super) const MAX_VEC_INLINE_ITEMS: usize = 16_384;
/// Whether the box's own children pass `child_is_simple`.
const SIMPLE_CHILDREN_SLOT: u8 = 3;
/// Whether the box reads its height once that is given, and the same where it keeps it.
pub(super) const READS_HEIGHT: [u8; 2] = [4, 5];
pub(super) const ALLOW_BLOCK: u8 = 1 << 0;
pub(super) const ALLOW_GRID: u8 = 1 << 1;
pub(super) const ALLOW_LEAF: u8 = 1 << 2;
/// The items stand in their `order`.
pub(super) const ALLOW_ORDER: u8 = 1 << 3;
/// The general solver answers for a text that no host measures.
pub(super) const ALLOW_TEXT: u8 = 1 << 4;

/// Compact optional non-negative `LayoutUnit` (4 bytes instead of 8).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(super) struct OptU(i32);

impl OptU {
    pub(super) const NONE: Self = Self(i32::MIN);

    #[inline(always)]
    pub(super) fn from_opt(v: Option<U>) -> Self {
        match v {
            Some(u) => {
                debug_assert!(u.raw() != i32::MIN);
                Self(u.raw())
            }
            None => Self::NONE,
        }
    }

    #[inline(always)]
    pub(super) fn some(u: U) -> Self {
        debug_assert!(u.raw() != i32::MIN);
        Self(u.raw())
    }

    #[inline(always)]
    pub(super) fn get(self) -> Option<U> {
        (self.0 != i32::MIN).then(|| U::from_raw(self.0))
    }

    #[inline(always)]
    pub(super) fn is_some(self) -> bool {
        self.0 != i32::MIN
    }

    #[inline(always)]
    pub(super) fn unwrap_or(self, default: U) -> U {
        if self.0 == i32::MIN {
            default
        } else {
            U::from_raw(self.0)
        }
    }
}

macro_rules! item_flag {
    ($field:ident, $bit:literal, $get:ident, $set:ident) => {
        #[inline(always)]
        pub(super) fn $get(&self) -> bool {
            self.$field & (1 << $bit) != 0
        }

        #[inline(always)]
        pub(super) fn $set(&mut self, on: bool) {
            let mask = 1 << $bit;
            if on {
                self.$field |= mask;
            } else {
                self.$field &= !mask;
            }
        }
    };
}

#[derive(Clone, Copy)]
pub(super) struct SimpleItem {
    pub(super) obs_serial: u64,
    pub(super) through: f64,
    pub(super) node: NodeKey,
    pub(super) padding: LayoutSides,
    pub(super) border: LayoutSides,
    pub(super) edges: [U; 2],
    pub(super) margin: [U; 4],
    pub(super) min: [U; 2],
    pub(super) max: [OptU; 2],
    pub(super) size: [OptU; 2],
    pub(super) grow: f32,
    pub(super) shrink: f32,
    pub(super) base: U,
    pub(super) min_content_main: U,
    /// While its automatic minimum is unmeasured, and `min_content_main` zero, the smallest
    /// size its line has tried for it. In a column, the width of an image that follows from its
    /// height.
    pub(super) tried: OptU,
    pub(super) hypothetical: U,
    pub(super) target: U,
    pub(super) cross_known: OptU,
    pub(super) cross_used: U,
    pub(super) prebuilt_size: [U; 2],
    pub(super) prebuilt_overflow: LayoutRect,
    // A leaf replaces its natural first baseline during cross sizing. Containers
    // keep both fragment baselines. Negative margins can take either to U::MIN.
    pub(super) baselines: Baselines,
    pub(super) nat_min_w: U,
    pub(super) nat_w: U,
    pub(super) nat_h: U,
    pub(super) nat_block_cap: OptU,
    pub(super) align: AlignItems,
    pub(super) child_display: Display,
    pub(super) prebuilt_proof: HeightProof,
    pub(super) flags: u8,
    /// The sides with an automatic margin and, in bits 4 and 5 where that is recorded,
    /// whether its layout was given its width and its height. Bits 6 and 7 are flags.
    pub(super) sides: u8,
    pub(super) viol_sign: i8,
    pub(super) frozen: bool,
    pub(super) obs_flags: u8,
}

const ZERO_SIDES: LayoutSides = LayoutSides {
    top: ZERO,
    right: ZERO,
    bottom: ZERO,
    left: ZERO,
};

impl SimpleItem {
    pub(super) const EMPTY: Self = Self {
        obs_serial: 0,
        through: 0.,
        node: NodeKey {
            index: 0,
            generation: 0,
        },
        padding: ZERO_SIDES,
        border: ZERO_SIDES,
        edges: [ZERO; 2],
        margin: [ZERO; 4],
        min: [ZERO; 2],
        max: [OptU::NONE; 2],
        size: [OptU::NONE; 2],
        grow: 0.,
        shrink: 1.,
        base: ZERO,
        min_content_main: ZERO,
        tried: OptU::NONE,
        hypothetical: ZERO,
        target: ZERO,
        cross_known: OptU::NONE,
        cross_used: ZERO,
        prebuilt_size: [ZERO; 2],
        prebuilt_overflow: LayoutRect {
            x: ZERO,
            y: ZERO,
            width: ZERO,
            height: ZERO,
        },
        baselines: Baselines {
            first: None,
            last: None,
        },
        nat_min_w: ZERO,
        nat_w: ZERO,
        nat_h: ZERO,
        nat_block_cap: OptU::NONE,
        align: AlignItems::Stretch,
        child_display: Display::Flex,
        prebuilt_proof: HeightProof::Measured,
        flags: 0,
        sides: 0,
        viol_sign: 0,
        frozen: false,
        obs_flags: 0,
    };

    item_flag!(flags, 0, stretch, set_stretch);
    item_flag!(flags, 1, basis_definite, set_basis_definite);
    item_flag!(flags, 2, is_leaf, set_is_leaf);
    item_flag!(flags, 3, is_container, set_is_container);
    item_flag!(flags, 4, measured_unconstrained, set_measured_unconstrained);
    item_flag!(flags, 5, measured_constrained, set_measured_constrained);
    item_flag!(flags, 6, has_ratio, set_has_ratio);
    item_flag!(flags, 7, needs_auto_min, set_needs_auto_min);
    item_flag!(obs_flags, 0, obs_content_main, set_obs_content_main);
    item_flag!(obs_flags, 1, obs_reused_prev, set_obs_reused_prev);
    item_flag!(obs_flags, 2, has_rel_inset, set_has_rel_inset);
    // The leaf's min-content width is not measured yet: `nat_min_w` is zero and
    // `min_content_main` holds no automatic minimum until a shrinking line fills it.
    item_flag!(obs_flags, 3, min_deferred, set_min_deferred);
    // A content-sized item held at its maximum: its flex base size is unknown. A shrinking
    // line that weighs it declines; a growing one freezes it (CSS Flexbox 1 §9.7 step 2).
    item_flag!(obs_flags, 4, base_clamped, set_base_clamped);
    // A content-sized item whose subtree reads its main size once that size is definite:
    // its probe resolved those lengths against an indefinite size, so it is laid out again.
    item_flag!(obs_flags, 5, reads_definite_main, set_reads_definite_main);
    // Its layout holds an answer the cold solvers did not work out in this run.
    item_flag!(obs_flags, 6, holds_taken_answer, set_holds_taken_answer);
    // Recorded for an item its line can shrink.
    item_flag!(obs_flags, 7, shrinks, set_shrinks);
    // The width of a container follows from its max-content width, which `nat_w` holds.
    item_flag!(sides, 6, takes_widest, set_takes_widest);
    // The width a container was offered is from its min-content to its max-content width.
    item_flag!(sides, 7, takes_offer, set_takes_offer);

    /// Notes that the item's width follows from its max-content border-box `width` alone.
    pub(super) fn reads_widest(&mut self, width: U) -> U {
        self.set_takes_widest(true);
        self.nat_w = width - self.edges[0];
        width
    }

    #[inline(always)]
    pub(super) fn clamp(&self, axis: usize, border: U) -> U {
        border
            .min(self.max[axis].unwrap_or(U::MAX))
            .max(self.min[axis])
    }

    #[inline(always)]
    pub(super) fn content_minimum(&self, axis: usize, border: U) -> U {
        let (size, max) = (self.size[axis].get(), self.max[axis].get());
        content_minimum(border, size, max, self.edges[axis])
    }

    /// Whether `fits` holds for one of the two sizes that the automatic minimum is at most:
    /// the item's own and its maximum.
    #[inline(always)]
    pub(super) fn minimum_within(&self, axis: usize, fits: impl Fn(U) -> bool) -> bool {
        self.size[axis].get().is_some_and(&fits) || self.max[axis].get().is_some_and(fits)
    }

    /// Whether a content-sized container was measured held at its minimum: its flex base
    /// size is then unknown.
    #[inline]
    pub(super) fn base_held_at_minimum(&self, a: usize) -> bool {
        self.is_container()
            && !self.basis_definite()
            && self.min[a] > self.edges[a]
            && self.base + self.edges[a] <= self.min[a]
    }

    #[inline(always)]
    pub(super) fn margin_sum(&self, axis: usize) -> i64 {
        if axis == 0 {
            i64::from(self.margin[3].raw()) + i64::from(self.margin[1].raw())
        } else {
            i64::from(self.margin[0].raw()) + i64::from(self.margin[2].raw())
        }
    }

    #[inline(always)]
    pub(super) fn set_given(&mut self, space: &ConstraintSpace) {
        let [width, height] = space.fixed.map(|size| u8::from(size.is_some()));
        self.sides = self.sides & !(3 << 4) | width << 4 | height << 5;
    }

    #[inline(always)]
    pub(super) fn given(&self, axis: usize) -> bool {
        self.sides & (16 << axis) != 0
    }

    #[inline(always)]
    pub(super) fn auto_side(&self, side: usize) -> bool {
        (self.sides & (1 << side)) != 0
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct SimpleLine {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) extras: i64,
    pub(super) hyp_sum: i64,
    pub(super) grow_total: f64,
    /// How many growing items a limit can hold, an item that its content widened counted again.
    pub(super) grow_clamped: u32,
    pub(super) shrinking: u32,
    /// Whether an item has `tried`.
    pub(super) unmeasured: bool,
    /// Whether a height that the line gets later can give an image another width.
    pub(super) reads_height: bool,
    /// Whether the height of the growing item's content was read from the layout that it keeps.
    pub(super) settled: bool,
    /// Whether that content has the height of what is in an item of its own.
    pub(super) reads_inside: bool,
    pub(super) auto_main_margins: usize,
    pub(super) cross: U,
    /// Where the items that share a baseline have it.
    pub(super) baseline: Option<U>,
    pub(super) main_used: i64,
    pub(super) offset: i64,
}

/// A leaf's min-content and max-content widths, natural block size and baseline.
/// With `defer`, a leaf that can answer its natural size alone is not asked for
/// min-content: the item is marked `min_deferred` and the width reads as zero.
pub(super) fn leaf_widths(
    it: &mut SimpleItem,
    tree: &dyn LayoutTree,
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    known_b: Option<U>,
    defer: bool,
    memos: &mut Pages<LeafMemo>,
) -> Option<(U, U, U, Option<U>)> {
    if defer && known_b.is_none() && src.natural_block_is_final() {
        // An invalid reply declines to the general path, which refuses it.
        if let Some((min_w, max_w, h, b)) =
            measure_leaf_natural(tree, it.node, src, env, memos).ok()?
        {
            it.set_min_deferred(min_w.is_none());
            return Some((min_w.unwrap_or(ZERO), max_w, h, b));
        }
    }
    measure_item_leaf(tree, it.node, src, env, [None, known_b], it.edges, memos)
}

/// [`measure_leaf_cached`] for an item, which can be an image with an automatic size.
#[inline(always)]
pub(super) fn measure_item_leaf(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    known: [Option<U>; 2],
    edges: [U; 2],
    memos: &mut Pages<LeafMemo>,
) -> Option<(U, U, U, Option<U>)> {
    measure_leaf_cached(tree, node, src, env, known, memos)
        .or_else(|| measure_open_image(tree.style(node), src, known, edges))
}

/// The content-based minimum of an item whose min-content border box is `border`, without
/// its edges (CSS Flexbox 1 §4.5).
#[inline(always)]
pub(super) fn content_minimum(border: U, size: Option<U>, max: Option<U>, edges: U) -> U {
    let border = border.min(size.unwrap_or(U::MAX));
    (border.min(max.unwrap_or(U::MAX)) - edges).max(ZERO)
}

/// Measures the min-content width `leaf_widths` deferred.
pub(super) fn fill_minimum(
    it: &mut SimpleItem,
    tree: &dyn LayoutTree,
    env: EnvRevision,
    memos: &mut Pages<LeafMemo>,
) -> Option<U> {
    let src = tree.leaf_source(it.node).flatten()?;
    let (min_w, _, _, _) =
        measure_item_leaf(tree, it.node, src.as_ref(), env, [None; 2], it.edges, memos)?;
    it.set_min_deferred(false);
    it.nat_min_w = min_w;
    Some(min_w)
}

/// Measures the minimum width each deferred leaf of a shrinking row left unread and,
/// where its minimum is automatic, its content-based minimum (CSS Flexbox 1 §4.5).
pub(super) fn fill_deferred_minimums(
    line: &mut [SimpleItem],
    tree: &dyn LayoutTree,
    env: EnvRevision,
    memos: &mut Pages<LeafMemo>,
) -> Option<()> {
    for it in line.iter_mut().filter(|it| it.min_deferred()) {
        let min_w = fill_minimum(it, tree, env, memos)?;
        if tree.style(it.node).automatic_content_minimum(0) {
            it.min_content_main = it.content_minimum(0, min_w + it.edges[0]);
        }
    }
    Some(())
}

/// Reads the flex base sizes that limits hide, where a shrinking line depends on them. An item
/// over its maximum shrinks from its base size. One whose base size is under its minimum takes
/// no part in the shrinking (CSS Flexbox 1 §9.7 step 2). With the minimum for a base size it
/// does, which changes the other items only where factors sum to less than 1. Otherwise one
/// ratio of shrinking fills the line, and the item ends at its minimum at any ratio, and frozen
/// unless its share rounds to nothing ([`resolve_line_flex`]).
pub(super) fn reveal_held_bases(
    line: &mut [SimpleItem],
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<()> {
    let held = |it: &SimpleItem| it.shrink > 0. && it.base_held_at_minimum(m.a);
    let minimums = (line.iter()).any(|it| 0. < it.shrink && it.shrink < 1. && !held(it));
    for it in line.iter_mut() {
        let over = it.shrink > 0. && it.base_clamped();
        if !over && !(minimums && held(it)) {
            continue;
        }
        let info = ctx.tree.node_info(it.node);
        // The row's width limits the base size of a `fit-content` item too.
        if m.a == 1 || is_fit_content(info.style.size[0]) {
            return None;
        }
        let input = IntrinsicInput {
            epoch: info.epoch,
            env,
            percent_basis: m.item_basis,
            ignore_inline_bounds: true,
            max_content_only: true,
            ..IntrinsicInput::new(HeightKnown::First)
        };
        let child = ctx.cold_child(it.node);
        let sizes = cold.try_widths(info.style.display, input, U::MAX, &child, 0, budget)?;
        it.base = (sizes.max_content - it.edges[0]).max(ZERO);
        it.set_base_clamped(false);
    }
    Some(())
}

/// Full CSS Flexbox §9.7 freeze loop matching `distribution::Resolution` bit-for-bit.
#[inline(never)]
pub(super) fn resolve_line_flex(
    line: &mut [SimpleItem],
    capacity: i64,
    growing: bool,
    a: usize,
) -> Option<()> {
    if !growing {
        for it in line.iter() {
            if it.needs_auto_min() && factor(it.shrink) > 0. {
                return None;
            }
        }
    }
    let mut initial = capacity;
    for it in line.iter_mut() {
        let f = factor(if growing { it.grow } else { it.shrink });
        let frozen = f == 0.
            || if growing {
                it.base > it.hypothetical || it.base_clamped()
            } else {
                it.base < it.hypothetical
            };
        it.frozen = frozen;
        it.target = if frozen { it.hypothetical } else { it.base };
        if it.tried.is_some() {
            // One frozen here is at its maximum, which its minimum is not over.
            it.tried = OptU::some(U::MAX);
        }
        initial -= i64::from(it.target.raw());
    }
    loop {
        let mut free = capacity;
        let mut factors = 0.0f64;
        let mut weights = 0.0f64;
        let mut active = 0usize;
        for it in line.iter_mut() {
            if it.frozen {
                free -= i64::from(it.target.raw());
            } else {
                let base = i64::from(it.base.raw());
                free -= base;
                active += 1;
                let f = factor(if growing { it.grow } else { it.shrink });
                factors += f;
                let w = if growing {
                    f
                } else {
                    f * f64::from(it.base.raw().max(0))
                };
                weights += w;
                it.through = weights;
            }
        }
        if active == 0 {
            return Some(());
        }
        if factors < 1. {
            let part = (initial as f64 * factors) as i64;
            if part.abs() < free.abs() {
                free = part;
            }
        }
        let mut shares = PhaseShares::new(free);
        let mut violations = 0i64;
        for it in line.iter_mut().rev() {
            if it.frozen {
                continue;
            }
            let f = factor(if growing { it.grow } else { it.shrink });
            let w = if growing {
                f
            } else {
                f * f64::from(it.base.raw().max(0))
            };
            let raw = i64::from(it.base.raw()) + shares.next(w, it.through);
            let max_c = i64::from((it.max[a].unwrap_or(U::MAX) - it.edges[a]).raw());
            let min_c = i64::from(it.min_content_main.raw());
            let clamped = raw.min(max_c).max(min_c).max(0);
            it.target = U::from_raw(clamped as i32);
            if let Some(tried) = it.tried.get() {
                it.tried = OptU::some(tried.min(it.target));
            }
            let viol = clamped - raw;
            it.viol_sign = viol.signum() as i8;
            violations += viol;
        }
        if violations == 0 {
            // A share that rounds to nothing leaves an item at the minimum that stands for its
            // base size, whose weight then moved the rounding of the others.
            let hidden = |it: &SimpleItem| !it.frozen && it.base_held_at_minimum(a);
            return (growing || !line.iter().any(hidden)).then_some(());
        }
        let target_sign = violations.signum() as i8;
        for it in line.iter_mut() {
            if !it.frozen && it.viol_sign == target_sign {
                it.frozen = true;
            }
        }
    }
}

#[inline]
pub(super) fn ratio_transfer(
    r: AspectRatio,
    cs: &BoxStyle,
    edges: [U; 2],
    to: usize,
    from: U,
) -> U {
    let re = match cs.ratio_box_sizing() {
        BoxSizing::ContentBox => edges,
        BoxSizing::BorderBox => [ZERO; 2],
    };
    r.transfer(from - re[1 - to], to == 0) + re[to]
}

/// The height that the ratio of an item of a row gives it at its width in the line.
#[cold]
pub(super) fn height_from_width(it: &SimpleItem, s: &BoxStyle) -> Option<U> {
    let r = AspectRatio::preferred(s.aspect_ratio).ok()??;
    Some(it.clamp(
        1,
        ratio_transfer(r, s, it.edges, 1, it.target + it.edges[0]),
    ))
}

/// Whether an item with content has both its sizes once a line gives it one, as its ratio gives the
/// other and no automatic minimum reads the content.
pub(super) fn sized_by_ratio(s: &BoxStyle) -> bool {
    s.display == Display::Flex
        && s.uses_ratio()
        && !(0..2).any(|axis| s.automatic_content_minimum(axis))
}

/// The automatic minimum content size on `a` of a box with a preferred ratio: its size
/// transferred through the ratio, held to its own bounds.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn ratio_minimum(
    r: AspectRatio,
    cs: &BoxStyle,
    edges: [U; 2],
    a: usize,
    cross_known: Option<U>,
    min_cross: U,
    max: [Option<U>; 2],
    size: Option<U>,
) -> U {
    let across = |from| ratio_transfer(r, cs, edges, a, from);
    let mut least = edges[a].max(across(min_cross));
    if let Some(max_cross) = max[1 - a].filter(|_| a != 0 || cross_known.is_none()) {
        least = least.min(across(max_cross.max(min_cross)));
    }
    if let Some(cross) = cross_known {
        least = least.max(across(cross));
    }
    least = least
        .min(size.unwrap_or(U::MAX))
        .min(max[a].unwrap_or(U::MAX));
    (least - edges[a]).max(ZERO)
}

/// Releases any speculatively built child fragments if the fast-path bails out.
pub(super) struct PrebuiltGuard<'a> {
    pub(super) arena: &'a FragmentArena,
    pub(super) ids: &'a mut [Option<FragmentId>],
    held: usize,
    /// Whether a layout of an item left positioned boxes to a box around it.
    pub(super) hands_up: bool,
}

impl<'a> PrebuiltGuard<'a> {
    #[inline]
    pub(super) fn new(arena: &'a FragmentArena, ids: &'a mut [Option<FragmentId>]) -> Self {
        Self {
            arena,
            ids,
            held: 0,
            hands_up: false,
        }
    }
    #[inline]
    pub(super) fn set(&mut self, idx: usize, id: FragmentId) {
        if let Some(old) = self.ids[idx].replace(id) {
            self.arena.release(old);
        } else {
            self.held += 1;
        }
    }
    #[inline]
    pub(super) fn take(&mut self, idx: usize) -> Option<FragmentId> {
        let id = self.ids[idx].take();
        if id.is_some() {
            self.held -= 1;
        }
        id
    }
}

impl Drop for PrebuiltGuard<'_> {
    fn drop(&mut self) {
        if self.held == 0 {
            return;
        }
        for slot in self.ids.iter_mut() {
            if let Some(id) = slot.take() {
                self.arena.release(id);
            }
        }
    }
}

#[derive(Default, PartialEq)]
pub(super) struct SimpleBox {
    pub(super) padding: [U; 4],
    pub(super) edges: [U; 2],
    pub(super) min: [U; 2],
    pub(super) max: [Option<U>; 2],
    pub(super) size: [Option<U>; 2],
}

/// Filled in place and inlined: a box returned by value is copied for each item.
impl SimpleBox {
    #[inline(always)]
    pub(super) fn resolve_container(
        &mut self,
        s: &BoxStyle,
        no_edges: bool,
        space: &ConstraintSpace,
        calc: &CalcTable,
    ) -> Option<()> {
        self.resolve(
            s,
            no_edges,
            space.percent_basis,
            space.padding_basis(),
            space.ignore_own_bounds,
            calc,
        )
    }

    /// [`Self::resolve_container`] from the box of the item that the container is.
    #[inline(always)]
    pub(super) fn take_item(
        &mut self,
        it: &SimpleItem,
        s: &BoxStyle,
        space: &ConstraintSpace,
        calc: &CalcTable,
    ) {
        self.padding = side_array(it.padding);
        self.edges = it.edges;
        self.min = it.min;
        self.max = it.max.map(OptU::get);
        self.size = it.size.map(OptU::get);
        debug_assert!(
            {
                let mut own = Self::default();
                own.resolve_container(s, false, space, calc).is_some() && own == *self
            },
            "the box of {:?}",
            it.node
        );
    }

    /// `no_edges`: the box has neither padding nor border.
    #[inline(always)]
    pub(super) fn resolve(
        &mut self,
        s: &BoxStyle,
        no_edges: bool,
        basis: [Option<U>; 2],
        inline: Option<U>,
        ignore_bounds: [bool; 2],
        calc: &CalcTable,
    ) -> Option<()> {
        debug_assert!(self.padding == [ZERO; 4] && self.edges == [ZERO; 2]);
        if !no_edges {
            (self.padding, self.edges) = pad_and_edges(&s.padding, s.border, inline, calc).ok()?;
        }
        self.min = self.edges;
        for a in 0..2 {
            let edges = self.edges[a];
            let resolve =
                |value, basis| resolve_border_axis(value, basis, s.box_sizing, edges, calc);
            self.size[a] = match resolve(s.size[a], basis[a]) {
                Some(size) => size,
                None if s.size[a].is_intrinsic_keyword() && (a == 1 || s.fits_content()) => None,
                None => return None,
            };
            if !ignore_bounds[a] {
                if !s.min_size[a].is_zero_px() {
                    self.min[a] = resolve(s.min_size[a], basis[a].or(Some(ZERO)))?.unwrap_or(edges);
                }
                if !s.max_size[a].is_auto() {
                    core::hint::cold_path();
                    self.max[a] = resolve(s.max_size[a], basis[a])?;
                }
            }
        }
        Some(())
    }

    #[inline]
    pub(super) fn clamp(&self, axis: usize, v: U) -> U {
        v.min(self.max[axis].unwrap_or(U::MAX)).max(self.min[axis])
    }
}

pub(super) struct ContainerMetrics {
    pub(super) node: NodeKey,
    pub(super) a: usize,
    pub(super) b: usize,
    pub(super) c_pad: [U; 4],
    pub(super) c_border: LayoutSides,
    pub(super) c_edges: [U; 2],
    pub(super) c_min: [U; 2],
    pub(super) c_max: [Option<U>; 2],
    pub(super) c_inner: [Option<U>; 2],
    pub(super) c_definite: [bool; 2],
    pub(super) fit_offer: Option<U>,
    pub(super) col_max_content: bool,
    pub(super) c_gap: [U; 2],
    pub(super) item_basis: [Option<U>; 2],
    pub(super) sole_flex: Option<NodeKey>,
    pub(super) abs_count: usize,
    /// Whether the width of a box in it can depend on a height.
    pub(super) reads_height: bool,
    pub(super) has_image: bool,
    /// Whether a line of a wrapping column, itself or one in it, can break at the height found.
    pub(super) lines_break: bool,
    /// Whether its content can raise it over the height from its ratio, `c_inner[1]`.
    pub(super) rises: bool,
}

impl ContainerMetrics {
    #[inline]
    pub(super) fn clamp(&self, axis: usize, v: U) -> U {
        v.min(self.c_max[axis].unwrap_or(U::MAX))
            .max(self.c_min[axis])
    }
}

#[inline]
pub(super) fn prebuilt_info(
    arena: &FragmentArena,
    id: FragmentId,
    cs: &BoxStyle,
) -> ([U; 2], LayoutRect, Baselines, HeightProof, bool) {
    let clips = cs.overflow[0] != Overflow::Visible || cs.overflow[1] != Overflow::Visible;
    arena.with(id, |f| {
        (
            [f.size.width, f.size.height],
            if clips {
                f.overflow_for_parent(cs)
            } else {
                f.overflow
            },
            f.baselines,
            f.proof,
            f.out_of_flow.is_empty(),
        )
    })
}

impl SimpleItem {
    /// Whether the item has an automatic margin or shares the baseline of its line, which counts
    /// as an automatic margin above it. The loops over items ask only this and leave the rest to
    /// functions out of line: more values kept across them slow every flex container.
    #[inline(always)]
    pub(super) fn placed_apart(&self) -> bool {
        self.sides & 15 != 0
    }

    /// How far from the start of its line an item is that is `placed_apart`. `baseline` is the
    /// line's, `free` the room beside the item, `before` its first side.
    #[cold]
    #[inline(never)]
    pub(super) fn cross_shift(&self, baseline: Option<U>, before: usize, free: i64) -> Option<i64> {
        if self.align == AlignItems::Baseline {
            return Some(i64::from((baseline? - self.around_baseline()[0]).raw()));
        }
        Some(
            match [before, before ^ 2].map(|side| self.auto_side(side)) {
                [true, after] => free.max(0) / (1 + i64::from(after)),
                [false, true] => 0,
                _ => cross_offset(self.align, false, free),
            },
        )
    }

    /// How far a measured row item reaches above and below its baseline.
    pub(super) fn around_baseline(&self) -> [U; 2] {
        let baseline = self.baselines.first.unwrap_or(self.cross_used);
        let below = self.cross_used - baseline;
        [baseline + self.margin[0], below + self.margin[2]]
    }

    /// Reads the layout `id` into the item, and keeps it in `guard` at `idx`.
    #[inline(never)]
    pub(super) fn take_layout(
        &mut self,
        guard: &mut PrebuiltGuard<'_>,
        idx: usize,
        id: FragmentId,
        s: &BoxStyle,
    ) {
        let settled;
        (
            self.prebuilt_size,
            self.prebuilt_overflow,
            self.baselines,
            self.prebuilt_proof,
            settled,
        ) = prebuilt_info(guard.arena, id, s);
        guard.set(idx, id);
        guard.hands_up |= !settled;
    }
}

/// Whether a container laid out at its content size on `axis` is laid out the same once
/// that size is given. The cold solvers' own layouts are, unless one holds a grid at its
/// maximum height, whose rows then share that height, or it [`stretches_a_ratio`]. One that
/// holds an answer of the general solver needs that solver's natural-size proof, or for a height
/// [`any_answer_stands`] in its place. A column or a block whose height [`stays_indefinite`] needs
/// neither, but only a resize or an edit goes without: a first layout skips them for a wrapping
/// column alone, as later runs use what they keep. `id` is the container's layout.
#[inline(always)]
pub(super) fn stands_at_its_size(
    it: &SimpleItem,
    id: Option<FragmentId>,
    axis: usize,
    m: &ContainerMetrics,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
) -> bool {
    if axis == 1 {
        if it.prebuilt_proof == HeightProof::Unproved {
            return stays_indefinite(it, m) && id.is_some_and(|id| only_stretches_ratios(ctx, id));
        }
        debug_assert!(
            m.a == 0
                || m.col_max_content
                || it.cross_known.is_some()
                || it.child_display != Display::Grid,
            "a column that knows its width lays out a grid at the width it gives it"
        );
        if !cold.answers_generally() {
            // A block passes no height on that is not definite, and a column asks each of its items
            // the same again. A row does not stand: it stretches an item with a ratio, whose
            // percentages take that height only once the row is laid out again. Grids are left out
            // on purpose, as their columns can follow a height that is not definite.
            let passes_on_none = || match it.child_display {
                Display::Block => true,
                Display::Flex => ctx.tree.style(it.node).flex_direction.is_column(),
                _ => false,
            };
            return stays_indefinite(it, m) && passes_on_none()
                || any_answer_stands(it, m.a, ctx, cold);
        }
        if m.reads_height && widens_at_height(ctx.tree, ctx.arena, it.node, m.a == 1) {
            return false;
        }
    }
    !it.holds_taken_answer() || read_stands(it, id, axis, m, ctx, cold)
}

/// Whether the height that an item gets from flexing stays indefinite (CSS Flexbox 1 §9.8). It is
/// definite in a container of definite height, which is also one that a row or a grid stretches,
/// and where the item has a definite flex basis.
#[inline]
fn stays_indefinite(it: &SimpleItem, m: &ContainerMetrics) -> bool {
    m.a == 1 && !m.c_definite[1] && !it.basis_definite()
}

/// Whether the row laid out as `id` is unproved for the widths of its own items alone. The general
/// solver gives an item with a ratio another definite height once it asks the row again.
#[inline(never)]
fn only_stretches_ratios(ctx: &StepContext<'_>, id: FragmentId) -> bool {
    let tree = ctx.tree;
    let reads_height = |node, style: &BoxStyle| {
        // Lanes stretch and align their last items to it.
        style.display == Display::GridLanes
            || own_reads_block_basis(style, false, tree.calc_table())
            || holds_percentage_height(tree, node)
    };
    let stands = |child: &PlacedChild| {
        let (node, proof) = ctx.arena.with(child.fragment, |f| (f.node, f.proof));
        let style = tree.style(node);
        proof != HeightProof::Unproved
            && !(style.aspect_ratio.is_some() && reads_height(node, style))
    };
    ctx.arena.with(id, |row| row.children.iter().all(stands))
}

/// [`stands_at_its_size`] for a height, whichever solver answered: an edit does not tell a general
/// answer it finds again from the cold solvers' own. Out of line, as a first layout seldom asks.
#[cold]
#[inline(never)]
fn any_answer_stands(
    it: &SimpleItem,
    a: usize,
    cx: &StepContext<'_>,
    cold: &ColdContext<'_>,
) -> bool {
    cold.look_for_changes(cx.tree, it.node);
    stands_at_content_height(cx.tree, cx.arena, it.node, a == 1)
        && !cold.may_change(cx.tree, it.node)
        && !(it.child_display.child_solver() == Solver::Grid
            && own_reads_block_basis(cx.tree.style(it.node), false, cx.tree.calc_table()))
}

#[inline(never)]
fn read_stands(
    it: &SimpleItem,
    id: Option<FragmentId>,
    axis: usize,
    m: &ContainerMetrics,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
) -> bool {
    let node = it.node;
    let s = ctx.tree.style(node);
    if axis == 0 {
        // An edit takes answers from earlier runs, which need no proof without a column that
        // its given width can break or fit, or an image or a ratio that can follow it.
        !cold.answers_generally() && ctx.tree.hints(node).intrinsic_depends_on_block == 0
            || crate::item::natural_width_item(ctx.tree, ctx.arena, node, s)
    } else {
        let natural = || natural_height_item(ctx.tree, ctx.arena, node, s);
        // That proof looks at 64 boxes at most, and keeps what it finds for the larger items around
        // this one. Where it may succeed it is asked first, or a later resize has to do without it
        // there.
        const FEW: u32 = 4;
        let first = ctx.tree.hints(node).unproven_natural_height <= FEW;
        if stays_indefinite(it, m) && wraps_as_column(s) || first && natural() {
            return true;
        }
        // Unlike it, this takes a minimum height inside and any number of boxes.
        let stands = any_answer_stands(it, m.a, ctx, cold);
        if let Some(id) = id.filter(|_| stands) {
            // Boxes above that are laid out again ask for this layout again.
            cold.keep_layout(node, it.child_display.child_solver(), id);
        }
        stands || !first && natural()
    }
}

/// The indices of a box's sides along `axis`, from its low edge.
#[inline(always)]
pub(super) fn sides_along(axis: usize) -> [usize; 2] {
    [3 * (1 - axis), 1 + axis]
}

/// The physical axes a scroll container scrolls from their end.
#[inline]
pub(super) fn scroll_axes(s: &BoxStyle) -> [bool; 2] {
    let (reversed, column) = (s.flex_direction.is_reverse(), s.flex_direction.is_column());
    [reversed && !column, reversed && column]
}

#[inline]
pub(super) fn root_container_is_simple(info: &NodeInfo<'_>, space: &ConstraintSpace) -> bool {
    !info.has_text
        && (info.is_simple_flex()
            || space.fixed[0].is_some() && info.style.is_simple_flex_of_width())
}

/// Whether the height of an item's container `m` can break the lines of a wrapping column in
/// the item and so set its width, which its intrinsic widths, read as one line, would miss.
#[inline]
pub(super) fn height_sets_width(
    m: &ContainerMetrics,
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
    item: NodeKey,
) -> bool {
    (m.c_inner[1].is_some() || m.c_max[1].is_some())
        && holds_wrapping_column(ctx.tree, ctx.arena, item)
        && (!keeps_content_height(m, ctx, cold)
            || breaks_at_content_height(ctx.tree, ctx.arena, item))
}

/// Whether the container's height is at least its content height, which its earlier layout at
/// an automatic height found: every box in it then keeps its natural height.
#[inline(never)]
fn keeps_content_height(
    m: &ContainerMetrics,
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
) -> bool {
    let (Some(prev), [Some(width), Some(height)]) = (cold.prev, m.c_inner) else {
        return false;
    };
    let s = ctx.tree.style(m.node);
    // An edit can replay this layout without the question that found the content height.
    (!cold.recording_obs() || cold.prev_of_this_run)
        && s.size[1].is_auto()
        && s.max_size[1].is_auto()
        && ctx.arena.with(prev, |f| {
            f.key.1 == ctx.tree.epoch(m.node)
                && f.size.width == width + m.c_edges[0]
                && f.size.height <= height + m.c_edges[1]
                && ctx.arena.space(f.key.0).fixed[1].is_none()
        })
        && !crate::intrinsic::grows_by_percentage(ctx.tree, m.node)
}

/// Whether the box has children and none in flow, nor words of its own.
#[inline]
pub(super) fn block_has_only_abs_children(tree: &dyn LayoutTree, info: &NodeInfo<'_>) -> bool {
    !info.children.is_empty()
        && !info.has_text
        && info.children.iter().all(|&c| {
            let cs = tree.style(c);
            cs.display == Display::None || cs.position == Position::Absolute
        })
}

/// The solvers and leaves that the fast path can lay out children with, as `ALLOW_` flags.
#[inline(always)]
pub(super) fn allowed_solvers(cold: &mut ColdContext<'_>) -> u8 {
    (u8::from(cold.has_builtin(Solver::Block)) * ALLOW_BLOCK)
        | (u8::from(cold.has_builtin(Solver::Grid)) * ALLOW_GRID)
        | (u8::from(cold.has_builtin_leaf()) * ALLOW_LEAF)
        | (u8::from(cold.asks_generally()) * ALLOW_TEXT)
}

/// Whether the fast path can lay out a child, which can be out of flow.
#[inline(always)]
fn item_is_simple(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    if info.style.position == Position::Absolute {
        abs_child_is_simple(tree, ch, info, allowed)
    } else {
        child_is_simple::<false>(tree, parent, a, ch, info, allowed)
    }
}

/// Whether the general solver can answer for the child, a text that no host measures, and its
/// style is one that a container can have here.
#[cold]
#[inline(never)]
fn text_child_is_simple(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    allowed & ALLOW_TEXT != 0
        && info.has_text
        && !parent.uses_ratio()
        && child_is_simple::<true>(tree, parent, a, ch, info, allowed)
}

#[inline(always)]
fn child_is_simple<const TEXT: bool>(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    cinfo: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let cs = cinfo.style;
    let has_kids = TEXT || !cinfo.children.is_empty();
    let is_grid = matches!(cs.display, Display::Grid | Display::GridLanes);
    let empty_grid = cs.display == Display::Grid
        && !has_kids
        && !cinfo.has_leaf
        && !cs.is_scroll_container()
        && !cs.uses_ratio()
        && cs.grid.columns.is_empty()
        && cs.grid.rows.is_empty()
        && cs.grid_container.auto_repeat == [None, None]
        && !cs.grid_container.projected_subgrid
        && cs.gap[0].is_zero_px()
        && cs.gap[1].is_zero_px();
    let blockified_inline = cs.display == Display::Inline && !has_kids;
    if (!matches!(cs.display, Display::Block | Display::Flex)
        && !blockified_inline
        && !empty_grid
        && !(is_grid && has_kids))
        || !(cinfo.is_plain_item() || allowed & ALLOW_ORDER != 0 && cs.is_plain_once_ordered())
        || cinfo.has_text != TEXT
        || cinfo.deps.nan_lengths != 0
        || a == 0 && cs.size[0].is_intrinsic_keyword() && cs.display != Display::Flex
        || match cs.alignment_in(parent) {
            AlignItems::Baseline => a == 1,
            alignment => alignment == AlignItems::LastBaseline,
        }
    {
        return false;
    }
    if has_kids {
        let abs_ratio_ok = a == 1
            && cs.display == Display::Flex
            && !cs.size[0].is_auto()
            && cs.size[1].is_auto()
            && cs.flex_basis.is_auto()
            && cs.min_size[1].is_auto()
            && cs.max_size[1].is_auto()
            && block_has_only_abs_children(tree, cinfo);
        if cinfo.has_leaf
            || (cs.uses_ratio()
                && !abs_ratio_ok
                && !sized_by_ratio(cs)
                && !(a == 1 && rises_over_ratio(cs)))
            || !(if matches!(cs.display, Display::Flex | Display::Block | Display::Grid) {
                cs.has_no_gutter()
            } else {
                non_scrolling_overflow(cs)
            })
            || (cs.flex_basis.is_auto()
                && cs.size[a].is_auto_or_intrinsic()
                && cs.flex_grow == 0.
                && a == 0
                && !(cs.min_size[0].is_auto() || matches!(cs.min_size[0], LengthValue::Px(_)))
                && !(cs.display == Display::Block && block_has_only_abs_children(tree, cinfo)))
        {
            return false;
        }
        match cs.display {
            Display::Flex => true,
            Display::Block | Display::Grid | Display::GridLanes => {
                let solver_ok = if cs.display == Display::Block {
                    (allowed & ALLOW_BLOCK) != 0
                } else {
                    (allowed & ALLOW_GRID) != 0
                };
                if !solver_ok {
                    return false;
                }
                let known_min = !cs.automatic_content_minimum(0);
                a == 1
                    || !cs.size[0].is_auto()
                    || !cs.flex_basis.is_auto()
                    || (cs.flex_grow >= 1. && cs.flex_shrink >= 1. && known_min)
                    || (cs.display != Display::GridLanes && cinfo.deps.calc[0] == 0)
                    || (cs.display == Display::Block && block_has_only_abs_children(tree, cinfo))
            }
            _ => false,
        }
    } else {
        simple_childless_box(tree, ch, cinfo, allowed)
    }
}

#[inline(always)]
pub(super) fn simple_childless_box(
    tree: &dyn LayoutTree,
    node: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let style = info.style;
    // A scroll container with no child, or a text leaf that clips its overflow, has its
    // padding box as its scrollport unless a scrollbar gutter takes room.
    if !style.has_no_gutter() {
        return false;
    }
    if info.has_leaf {
        allowed & ALLOW_LEAF != 0
            && !style.uses_ratio()
            && tree.text_style(node).properties.is_none()
            && (tree.leaf_source(node).flatten())
                .is_some_and(|source| is_simple_leaf(style, source.as_ref()))
    } else if style.display == Display::Grid {
        allowed & ALLOW_GRID != 0
    } else {
        !matches!(style.display, Display::Block | Display::Inline) || allowed & ALLOW_BLOCK != 0
    }
}

/// An item's max-content border-box width, read without a layout and held to its bounds.
pub(super) fn held_max_content_width(
    it: &mut SimpleItem,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    let width = item_max_content_width(it.node, m, env, ctx, cold, budget, depth)?;
    it.reads_widest(width);
    Some(it.clamp(0, width))
}

/// An item's max-content border-box width, read without a layout. `m` is its
/// container's. Resizes keep that there is none, as they keep the widths.
pub(super) fn item_max_content_width(
    node: NodeKey,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    if height_sets_width(m, ctx, cold, node) {
        return None;
    }
    if cold.width_refused(ctx.tree, node) || cold.only_places(ctx.tree, node) {
        return None;
    }
    let min = ctx.tree.style(node).min_size[0];
    if matches!(min, LengthValue::Calc(_)) && !calc_minimum_holds(min, m, ctx.tree) {
        return None;
    }
    let given = (env, m.item_basis[0]);
    if let Some(width) = cold.recorded_width(ctx.tree, node, env, m.item_basis[0]) {
        return Some(width);
    }
    let width = content_width_over(node, given, U::MAX, ctx, cold, budget, depth);
    if width.is_none() {
        cold.refuse_width(ctx.tree, node, false, budget);
    }
    width
}

/// Whether the calculated minimum of an item is at least what its content's width counts for
/// it, with percentages as zero.
#[cold]
#[inline(never)]
fn calc_minimum_holds(min: LengthValue, m: &ContainerMetrics, tree: &dyn LayoutTree) -> bool {
    let at = |basis| resolve_length(min, basis, tree.calc_table()).ok().flatten();
    m.item_basis[0].is_some_and(|basis| at(Some(ZERO)) <= at(Some(basis)))
}

/// Whether the height of an item in a wrapping column can change with its width though its
/// container's does not: a wrapping column in it breaks its lines again, and a grid held at its
/// maximum height sizes its rows again.
#[cold]
#[inline(never)]
pub(super) fn breaks_at_new_width(
    it: &SimpleItem,
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
) -> bool {
    let style = ctx.tree.style(it.node);
    style.display == Display::Grid && !style.max_size[1].is_auto()
        || it.holds_taken_answer() && cold.answers_generally()
        || breaks_at_content_height(ctx.tree, ctx.arena, it.node)
}

/// Whether a width is `fit-content`.
#[inline]
pub(super) fn is_fit_content(width: LengthValue) -> bool {
    matches!(width, LengthValue::Keyword(SizeKeyword::FitContent))
}

/// The width that a row item of automatic basis takes from its content: its max-content width,
/// which `fit-content` holds to the row's if that is known.
pub(super) fn row_item_content_width(
    it: &mut SimpleItem,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    let width = item_max_content_width(it.node, m, env, ctx, cold, budget, depth)?;
    let Some(row) = m.c_inner[0] else {
        return Some(it.reads_widest(width));
    };
    let offer = unit(i64::from(row.raw()) - it.margin_sum(0));
    if width <= offer || !is_fit_content(ctx.tree.style(it.node).size[0]) {
        return Some(it.reads_widest(width));
    }
    let narrowest = content_width_over(
        it.node,
        (env, m.item_basis[0]),
        offer,
        ctx,
        cold,
        budget,
        depth,
    )?;
    Some(narrowest.max(offer))
}

pub(super) use crate::intrinsic::content_width_over;

/// Whether the fast path can lay out each child of `node`, and what the solve reads of them.
/// `again`: later runs of this tree are likely, so the answer is kept. In a first layout that
/// costs more than most checks.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn validate_flex_children(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    s: &BoxStyle,
    a: usize,
    kids: &[NodeKey],
    allowed: u8,
    again: bool,
) -> Option<(Option<NodeKey>, usize, usize, bool, bool, bool)> {
    let gen = tree.natural_gen().filter(|_| again);
    let known = gen.and_then(|gen| arena.natural_flag(node, gen, SIMPLE_CHILDREN_SLOT));
    let keep = |simple| {
        if let Some(gen) = gen.filter(|_| known.is_none()) {
            arena.set_natural_flag(node, gen, SIMPLE_CHILDREN_SLOT, simple);
        }
    };
    if known == Some(false) {
        return None;
    }
    let mut sole_flex = None;
    let mut flex_count = 0u8;
    let mut visible_kids = 0usize;
    let mut abs_count = 0usize;
    let mut has_container = false;
    let mut has_image = false;
    let mut keeps = true;
    let mut any_explicit_flex_basis = false;
    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None {
            continue;
        }
        let absolute = cs.position == Position::Absolute;
        debug_assert!(
            known.is_none() || item_is_simple(tree, s, a, ch, &cinfo, allowed),
            "a wrong mark"
        );
        if known.is_none() && !item_is_simple(tree, s, a, ch, &cinfo, allowed) {
            let text = !absolute && text_child_is_simple(tree, s, a, ch, &cinfo, allowed);
            if absolute || !text && !image_child_is_simple(tree, s, a, ch, &cinfo, allowed) {
                // Which runs can take a text is no property of the tree.
                if !cinfo.has_text {
                    keep(false);
                }
                return None;
            }
            // Without a mark, each check finds the image or the text again.
            keeps = false;
            has_image |= !text;
            has_container |= text;
        }
        if absolute {
            abs_count += 1;
            continue;
        }
        visible_kids += 1;
        has_container |= !cinfo.children.is_empty();
        any_explicit_flex_basis |= !cs.flex_basis.is_auto();
        if cs.flex_grow > 0. || cs.flex_shrink > 0. {
            flex_count = flex_count.saturating_add(1);
            sole_flex = (flex_count == 1).then_some(ch);
        }
    }
    if keeps {
        keep(true);
    }
    Some((
        sole_flex,
        visible_kids,
        abs_count,
        has_container,
        has_image,
        any_explicit_flex_basis,
    ))
}

#[inline]
pub(super) fn leaf_layout_space(
    ctx: &StepContext<'_>,
    space: &ConstraintSpace,
    m: &ContainerMetrics,
    single_line: bool,
    it: &SimpleItem,
    style: &BoxStyle,
    cross: U,
) -> ConstraintSpace {
    let (a, b) = (m.a, m.b);
    if a == 1 && it.tried.is_some() {
        return space_at_height(space.env, m, it);
    }
    // Match the question the general solver keeps. A fixed size in place
    // of the natural measurement would hide a later change in content.
    let stretch = it.stretch()
        && !(a == 0
            && (!single_line || m.c_inner[b].is_none())
            && cross == it.cross_used
            && (it.has_ratio() || natural_height_item(ctx.tree, ctx.arena, it.node, style)));
    let fitted = a == 1 && !it.stretch() && !it.has_ratio() && m.c_inner[0].is_some();
    let natural = !it.basis_definite()
        && it.target == it.base
        && (it.grow == 0. || m.c_inner[a].is_none())
        && (!stretch || it.cross_known.get() == Some(cross))
        && if a == 0 {
            space.available[0] != Available::MinContent
                && crate::item::natural_width_item(ctx.tree, ctx.arena, it.node, style)
        } else {
            ((single_line && it.stretch() && m.c_definite[0] && !it.size[0].is_some())
                || (!it.stretch() && (it.size[0].is_some() || fitted)))
                && natural_height_item(ctx.tree, ctx.arena, it.node, style)
        };
    child_layout_space(
        space.env,
        m,
        it,
        !natural,
        (stretch || fitted).then_some(cross),
    )
}

/// The space of an image that takes its width from its height. That alone is given, so that the
/// layout shows that the width follows from it.
#[cold]
#[inline(never)]
fn space_at_height(env: EnvRevision, m: &ContainerMetrics, it: &SimpleItem) -> ConstraintSpace {
    let open = SimpleItem {
        cross_known: OptU::NONE,
        ..*it
    };
    child_layout_space(env, m, &open, true, None)
}

#[inline]
pub(super) fn child_layout_space(
    env: EnvRevision,
    m: &ContainerMetrics,
    it: &SimpleItem,
    fix_main: bool,
    stretched_cross: Option<U>,
) -> ConstraintSpace {
    let (a, b) = (m.a, m.b);
    let mut child_space = ConstraintSpace {
        env,
        new_formatting_context: true,
        percent_basis: m.item_basis,
        ..Default::default()
    };
    if fix_main {
        let main = it.target + it.edges[a];
        child_space.fixed[a] = Some((main, Definite(m.c_definite[a] || it.basis_definite())));
        child_space.available[a] = Available::Definite(main);
    }
    if let Some(cb) = stretched_cross.or_else(|| it.cross_known.get()) {
        child_space.fixed[b] = Some((cb, Definite(true)));
        child_space.available[b] = Available::Definite(cb);
    } else if let Some(v) = m.c_inner[b].filter(|_| b == 0 || m.c_definite[1]) {
        child_space.ignore_own_size[b] = b == 0;
        child_space.available[b] = Available::Definite(unit(i64::from(v.raw()) - it.margin_sum(b)));
    } else if b == 0 {
        child_space.ignore_own_size[0] = true;
    }
    child_space
}

#[cfg(test)]
#[path = "support_tests.rs"]
mod tests;
