//! Intrinsic inline contributions are separate resumable questions (§9.9).
use crate::geometry::*;
use crate::item::{child_answer, intrinsic_input, Item};
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use core::hint::cold_path;
use exact_layout::*;

pub(crate) struct Intrinsic {
    input: IntrinsicInput,
    c: Container,
    children: BoxChildren,
    pending: Option<Item>,
    sums: [LayoutSum; 2],
    count: usize,
    measuring_columns: bool,
    has_baseline_item: bool,
    has_column_child: bool,
}

impl Intrinsic {
    pub fn new(
        node: NodeKey,
        mut input: IntrinsicInput,
        ctx: &StepContext<'_>,
        children: BoxChildren,
    ) -> Result<Self, UnitDiagnostic> {
        let space = input.content_space();
        let style = ctx.tree.style(node);
        let calc = ctx.tree.calc_table();
        let mut c = Container::new(style, &space, calc)?.on_page(ctx.tree, node);
        c.height_known = input.height_known.inside(style, calc);
        input.max_content_only &= c.main == 1
            || style.flex_wrap == FlexWrap::Nowrap
            || !has_negative_margin(ctx.tree, ctx.tree.children(node));
        Ok(Self {
            input,
            c,
            children,
            pending: None,
            sums: [LayoutSum::ZERO; 2],
            count: 0,
            measuring_columns: false,
            has_baseline_item: false,
            has_column_child: false,
        })
    }
    fn accumulate(&mut self, ctx: &StepContext<'_>, mut item: Item, mut sizes: MinMaxSizes) {
        let c = &self.c;
        let [parent, s] = [ctx.node, item.node].map(|node| ctx.tree.style(node));
        let replaced = s.leaf_sizing.is_replaced();
        let orthogonal = item.axis != c.main;
        let child_inline_axis = usize::from(orthogonal);
        // A ratio transfer supplies a content basis for distribution. Only a resolved basis
        // length, or the width that an automatic basis takes, can clamp the preferred
        // contribution (§9.9.3).
        let sized = s.flex_basis.is_auto() && item.metrics.size[item.axis].is_some();
        let basis = item
            .base
            .filter(|_| c.main == 0 && (item.basis_from_length || sized))
            .map(|v| v + item.metrics.edges[item.axis]);
        let reads_offer =
            [s.min_size[0], s.max_size[0]].contains(&LengthValue::Keyword(SizeKeyword::FitContent));
        // A percentage lets a replaced item shrink to its minimum (CSS Sizing 3 §5.2.2). Only its
        // least contribution is that small: a keyword still means the width of its content.
        let calc = ctx.tree.calc_table();
        let shrinks = replaced
            && !orthogonal
            && (s.size[0].reads_basis(calc) || s.max_size[0].reads_basis(calc));
        if shrinks {
            sizes.min_content = sizes.max_content;
        }
        if let Some(outset) = &s.flex_outset {
            sizes.min_content = sizes.min_content + outset.unheld;
            sizes.max_content = sizes.max_content + outset.unheld;
        }
        let mut contribution = sizes;
        if c.main == 0 && !orthogonal {
            if !replaced && item.metrics.has_ratio() && !item.has_definite_height() {
                sizes = sizes.constrained(item.metrics.ratio_inline_limits(s), None, None);
            }
            let fitted = item.resolve_inline_keywords(s, sizes.max_content, sizes);
            if s.min_size[0] == LengthValue::Keyword(SizeKeyword::FitContent) {
                // As in Chromium, only the narrowest fit holds the flex base size.
                let edges = item.metrics.edges[0];
                item.metrics.min[0] = fitted.min_content.max(edges);
                item.minimum = Some(item.metrics.min[0] - edges);
            }
            contribution = if s.ratio_can_grow_to_content(0) {
                item.ratio_sizes(s, sizes)
            } else {
                fitted
            };
        }
        if c.main == 0 {
            item.supply_content(s, sizes.min_content, sizes.max_content);
        }
        // The narrowest width of a table's cells.
        let cells = contribution.min_content;
        let sizes = item.column_sizes(s, c, contribution);
        let pref_kw = item.keywords.preferred(child_inline_axis);
        let gap = if self.count == 0 { ZERO } else { c.gap[0] };
        let floor = item.minimum.unwrap_or(ZERO) + item.metrics.edges[item.axis];
        let basis = basis.map(|v| (v, item.metrics.clamp(child_inline_axis, v).max(floor)));
        let fits_limits = !orthogonal && (c.main == 1 || reads_offer);
        for (i, contribution) in [sizes.min_content, sizes.max_content]
            .into_iter()
            .enumerate()
        {
            let value = match pref_kw {
                Some(IntrinsicSizeKeyword::MinContent) => sizes.min_content,
                Some(IntrinsicSizeKeyword::MaxContent) => sizes.max_content,
                Some(IntrinsicSizeKeyword::FitContent) => contribution,
                None => item.metrics.size[child_inline_axis].unwrap_or(contribution),
            };
            let sum = c.main == 0 && (i == 1 || parent.flex_wrap == FlexWrap::Nowrap);
            if fits_limits {
                item.fit_width_limits(s, contribution, sizes);
            }
            let mut border = item.metrics.clamp(child_inline_axis, value);
            if shrinks && i == 0 {
                border = item.metrics.min[0].max(item.metrics.edges[0]);
            } else if c.main == 0 {
                border = border.max(floor);
            }
            if c.main == 0 {
                if let Some((base, hypothetical)) = basis.filter(|_| sum) {
                    let stays = (border > base && s.flex_grow == 0.)
                        || (border < base && s.flex_shrink == 0.);
                    if stays {
                        border = hypothetical;
                    }
                }
            } else if s.display == Display::Table {
                border = border.max(cells);
            }
            let outer = i64::from(border.raw()) + item.margin_sum(c, 0);
            self.sums[i] = LayoutSum::from_raw(if sum {
                self.sums[i].raw() + outer + i64::from(gap.raw())
            } else {
                self.sums[i].raw().max(outer)
            });
        }
        self.has_baseline_item |=
            matches!(item.align, AlignItems::Baseline | AlignItems::LastBaseline);
        self.has_column_child |= s.establishes_columns();
        self.count += 1;
    }
    pub fn step(
        &mut self,
        ctx: &StepContext<'_>,
        #[cfg(debug_assertions)] budget: &mut Budget,
    ) -> FrameStep {
        let parent = ctx.tree.style(ctx.node);
        if let Some(mut item) = self.pending.take() {
            let s = ctx.tree.style(item.node);
            let sizes = match child_answer(ctx) {
                // A row needs the orthogonal item's fitted inline size to
                // know how many lines contribute to its block size.
                FrameAnswer::Intrinsic(sizes) if item.axis != self.c.main => {
                    let offer = item.cross_offer(&self.c).unwrap_or(U::MAX);
                    let preferred = item.cross_preference(s, offer, sizes);
                    item.cross = Some(item.metrics.clamp(0, preferred));
                    let space = item.base_space(s, &self.c, self.input.env);
                    let question = item.question(s, QuestionKind::Measure(space));
                    self.pending = Some(item);
                    return FrameStep::Ask(question);
                }
                FrameAnswer::Intrinsic(sizes) => sizes,
                FrameAnswer::Layout(id) => {
                    let inline_sz = logical_size(self.c.writing, ctx.arena.with(id, |f| f.size))[0];
                    MinMaxSizes::fixed(inline_sz)
                }
            };
            self.accumulate(ctx, item, sizes);
            return FrameStep::Continue;
        }
        if let Some(key) = self.children.step(ctx.tree) {
            if let Some(node) = key {
                #[cfg(debug_assertions)]
                {
                    budget.layout_work.flex_items += 1;
                }
                let s = ctx.tree.style(node);
                if in_flow(s) {
                    let item =
                        match Item::new(node, parent, s, &self.c, ctx.tree.calc_table(), false) {
                            Ok(item) => item,
                            Err(error) => return error.into(),
                        };
                    let orthogonal = item.axis != self.c.main;
                    let can_skip = item.metrics.size[0].is_some()
                        && s.display != Display::Table
                        && !orthogonal
                        && !item.has_keywords(s, 0)
                        && s.aspect_ratio.is_none()
                        && s.leaf_sizing == LeafSizing::Intrinsic
                        && !ctx.tree.has_measured_leaf(node)
                        && ctx.tree.hints(node).intrinsic_depends_on_block == 0
                        && (self.c.main == 1 || (item.base.is_some() && item.minimum.is_some()));
                    if can_skip {
                        self.accumulate(ctx, item, MinMaxSizes::default());
                        return FrameStep::Continue;
                    }
                    // A keyword refers to the content, not to the item's own width.
                    let reads_content = item.minimum.is_none() || item.has_keywords(s, 0);
                    let mut question = if !orthogonal && self.c.main == 0 && reads_content {
                        item.content_question(s, &self.c, ctx, self.input.env, None)
                    } else {
                        let mut space = item.base_space(s, &self.c, self.input.env);
                        // The column's height is the room for the item's lines, as in the layout.
                        if let Some(height) = self
                            .c
                            .orthogonal_room()
                            .filter(|_| orthogonal && self.c.main == 1)
                        {
                            let room = i64::from(height.raw()) - item.margin_sum(&self.c, 1);
                            space.available[0] = Available::Definite(unit(room).max(ZERO));
                        }
                        let kind = if orthogonal && !item.fits_inline_bounds() {
                            // The automatic minimum refers to the content, not to the item's size.
                            space.ignore_own_size[1] |= self.c.main == 0 && item.minimum.is_none();
                            QuestionKind::Measure(space)
                        } else {
                            item.use_preferred_height(s, &mut space);
                            QuestionKind::Intrinsic(intrinsic_input(
                                ctx.tree,
                                node,
                                &space,
                                self.c.height_known,
                            ))
                        };
                        item.question(s, kind)
                    };
                    // A lower bound for each minimum keeps the minimum sums lower bounds
                    // and leaves the maximum sums exact. Only keywords read the minimum.
                    if let QuestionKind::Intrinsic(input) = &mut question.kind {
                        input.max_content_only = self.input.max_content_only
                            && !parent.uses_intrinsic_keyword(0)
                            && item.max_content_suffices(s, &self.c);
                        // The limits of such an item include what its content lacks.
                        input.ignore_inline_bounds |=
                            s.flex_outset.as_ref().is_some_and(|o| o.unheld != ZERO);
                    }
                    self.pending = Some(item);
                    return FrameStep::Ask(question);
                }
            }
            return FrameStep::Continue;
        }
        let edges = self.c.metrics.edges[0];
        // Measure content before the parent transfers an orthogonal item's
        // main limits or uses this width to resolve intrinsic height limits.
        let intrinsic_bound = !self.input.ignore_inline_bounds && parent.has_intrinsic_bounds(0);
        let content_only = self.input.ignore_preferred_inline_size
            && (self.input.definite_block.is_none()
                || !in_flow(parent)
                || intrinsic_bound
                || parent.size[1].is_intrinsic_keyword()
                || parent.has_intrinsic_bounds(1) && !parent.has_intrinsic_bounds(0)
                || parent.flex_item_keywords.preferred(1).is_some());
        let transferred = self.c.inner[1]
            .filter(|_| !content_only)
            .and_then(|v| self.c.metrics.ratio(parent, 0, v + self.c.metrics.edges[1]));
        let min =
            (self.sums[0].saturate_to_unit().max(ZERO) + edges).max(transferred.unwrap_or(edges));
        let mut max = self.sums[1].saturate_to_unit().max(ZERO) + edges;
        if self.c.main == 1
            && self.count > 1
            && parent.flex_wrap != FlexWrap::Nowrap
            && (self.c.inner[1].is_some()
                || self.c.break_height.is_some()
                || (self.has_baseline_item && !self.has_column_child))
        {
            if !self.measuring_columns {
                let mut space = self.input.content_space();
                space.late_block = self.c.height_known == HeightKnown::Late;
                self.measuring_columns = true;
                return FrameStep::Ask(Question {
                    node: ctx.node,
                    solver: Solver::Flex,
                    kind: QuestionKind::Measure(space),
                });
            }
            let FrameAnswer::Layout(id) = child_answer(ctx) else {
                panic!("expected column measurement")
            };
            max = logical_size(self.c.writing, ctx.arena.with(id, |f| f.size))[0];
        }
        let metrics = self.c.metrics;
        let limits = [metrics.min[0], metrics.max[0].unwrap_or(U::MAX)];
        let mut raw = MinMaxSizes {
            min_content: min,
            max_content: max.max(min),
        };
        if !parent.uses_intrinsic_keyword(0) {
            if !self.input.ignore_preferred_inline_size {
                if let Some(fit) = self.c.inline_transfer(parent) {
                    raw = fit.apply(raw);
                }
            }
            let sizes = raw.constrained(limits, None, None);
            return FrameStep::Finish(FrameAnswer::Intrinsic(sizes));
        }
        // A parent-assigned height sets a floor on the content range.
        // With a definite inline preference it supplies both intrinsic limits.
        let limit = transferred.filter(|_| {
            self.input.ignore_preferred_inline_size
                && parent.has_intrinsic_bounds(0)
                && self.c.metrics.size[0].is_some()
        });
        // With automatic height the block limits still constrain the range
        // used to resolve an intrinsic inline bound (CSS Sizing 4 §4.4).
        // Only the layout pass knows which margins reduce a stretch limit.
        if let Some(size) = limit {
            raw = MinMaxSizes::fixed(size);
        } else if !self.input.ignore_preferred_inline_size
            && self.input.definite_block.is_none()
            && !self.input.ignore_inline_bounds
        {
            if let Some(fit) = self.c.inline_transfer(parent) {
                raw = fit.apply(raw);
            }
        } else if transferred.is_none()
            && !content_only
            && self.input.ignore_inline_bounds
            && parent.has_intrinsic_bounds(0)
            && !parent.uses_stretch(1)
        {
            raw = raw.constrained(metrics.ratio_inline_limits(parent), None, None);
        }
        let out = self
            .input
            .inline_contribution(parent, raw, limits, metrics.size[0]);
        FrameStep::Finish(FrameAnswer::Intrinsic(out))
    }
}

#[inline]
fn empty_grid_ok(s: &BoxStyle) -> bool {
    s.grid.columns.is_empty()
        && s.grid_container.auto_repeat[0].is_none()
        && !s.grid_container.projected_subgrid
        && s.gap[0].is_zero_px()
}

/// Synchronous stack-local fast path for `QuestionKind::Intrinsic` on unrecorded flex
/// subtrees, avoiding `FlexFrame` + `Box<Intrinsic>` heap allocations and `ask` round-trips.
#[inline(never)]
pub(crate) fn try_answer_simple_intrinsic(
    node: NodeKey,
    input: &IntrinsicInput,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<MinMaxSizes> {
    if input.writing != Writing::default()
        || input.orthogonal_flow
        || input.stretch_fit != [None; 2]
        || (input.definite_block.is_some() && ctx.tree.hints(node).intrinsic_depends_on_block != 0)
        // Its answer would be the max-content width twice.
        || !input.max_content_only
            && matches!(ctx.tree.style(node).size[0], LengthValue::Keyword(SizeKeyword::MaxContent))
    {
        return None;
    }
    let enough = cold.take_enough(input);
    let mut cost = 0u32;
    let mut sizes = simple_flex_intrinsic(
        node,
        input.env,
        input.percent_basis[0],
        input.ignore_inline_bounds,
        enough,
        ctx,
        cold,
        budget,
        Some(&mut cost),
        48,
    )?;
    budget.charge(cost);
    let s = ctx.tree.style(node);
    if s.has_intrinsic_bounds(0) {
        cold_path();
        let calc = ctx.tree.calc_table();
        let [edges, mut min, mut max] = inline_box(s, input.percent_basis[0], calc)?;
        if input.ignore_inline_bounds {
            [min, max] = [edges, U::MAX];
        }
        let size = if s.fits_content() {
            LengthValue::Auto
        } else {
            s.size[0]
        };
        let size = resolve_border_axis(size, input.percent_basis[0], s.box_sizing, edges, calc)?;
        sizes = input.inline_contribution(s, sizes, [min, max], size);
    }
    if input.max_content_only {
        // The answer holds a lower bound.
        return Some(MinMaxSizes {
            min_content: ZERO,
            ..sizes
        });
    }
    Some(sizes)
}

/// Whether a side's padding depends on the containing block's width, which the width probes
/// below do not have.
fn padding_reads_width(s: &BoxStyle) -> bool {
    [s.padding[1], s.padding[3]]
        .iter()
        .any(|p| !matches!(p, LengthValue::Px(_)))
}

/// The padding and borders of a box across, and the limits of its border-box width. One that is
/// a sizing keyword refers to the content and is left out.
fn inline_box(s: &BoxStyle, basis: Option<U>, calc: &CalcTable) -> Option<[U; 3]> {
    let pad = resolve_nonneg_edges(&s.padding, basis, calc).ok()?;
    let edges = pad[3] + pad[1] + s.border.left + s.border.right;
    let floor = basis.or(Some(ZERO));
    let limit = |value: LengthValue, basis| {
        if value.is_auto() || value.is_intrinsic_keyword() {
            return Some(None);
        }
        resolve_border_axis(value, basis, s.box_sizing, edges, calc)
    };
    let min = limit(s.min_size[0], floor)?;
    let max = limit(s.max_size[0], basis)?;
    Some([edges, min.unwrap_or(edges), max.unwrap_or(U::MAX)])
}

/// The min-content border-box width of a simple subtree where that is over `enough`, else a
/// width between it and `enough`: text that fits `enough` unwrapped is not asked for its
/// minimum. With `U::MAX`, the max-content width. It writes nothing to the arena. The
/// min-content width of a box with children is that of its content, whatever its own width
/// (CSS Flexbox 1 §4.5). A box with a limit that is a keyword always answers without its own
/// width. The limits of the box are applied.
/// `basis` is the width that its percentages refer to: a maximum counts a grid's repeats.
pub(crate) fn content_width_over(
    node: NodeKey,
    (env, basis): (EnvRevision, Option<U>),
    enough: U,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    let widest = enough == U::MAX;
    let tree = ctx.tree;
    let info = tree.node_info(node);
    let s = info.style;
    if padding_reads_width(s) {
        return None;
    }
    // The widths of a box without a percentage in it follow no width around it, and a resize
    // asks for them again.
    let resized = cold.resizes() && !info.deps.reads_basis(0, false);
    if widest {
        let keeps = s.display == Display::Flex || resized;
        if let Some((_, cached)) = keeps.then(|| cold.intrinsic_memos.get(&node)).flatten() {
            return Some(cached.max_content);
        }
    } else if s.writing != Writing::default()
        || s.uses_ratio()
        || s.block.is_some()
        || s.size[0].is_intrinsic_keyword() && !s.fits_content()
        || s.leaf_sizing.is_replaced()
    {
        return None;
    }
    let empty = info.children.is_empty() && !info.has_text;
    let bounded = s.has_intrinsic_bounds(0);
    // The width of the content alone answers for a container of automatic width.
    let plain = |l: LengthValue| matches!(l, LengthValue::Auto | LengthValue::Px(_));
    let by_content = s.size[0].is_auto()
        && [s.min_size[0], s.max_size[0], s.padding[0], s.padding[2]].map(plain) == [true; 4];
    if empty || widest && !by_content {
        let calc = tree.calc_table();
        let [edges, min, max] = inline_box(s, None, calc)?;
        let clamp = |v: U| v.min(max).max(min);
        if !bounded && !s.fits_content() {
            let fixed = resolve_border_axis(s.size[0], None, s.box_sizing, edges, calc)?;
            if let Some(fixed) = fixed {
                return Some(clamp(fixed));
            }
        }
        if empty {
            if s.display == Display::Grid && (info.has_leaf || !empty_grid_ok(s)) {
                return None;
            }
            if !info.has_leaf {
                // It is as wide as its edges, and so is every limit that is a keyword.
                return Some(clamp(edges));
            }
            let src = tree.leaf_source(node).flatten()?;
            let memos = &mut *cold.leaf_memos;
            let enough = if bounded {
                s.enough_for_bounds()
            } else if max <= enough {
                U::MAX
            } else {
                enough - edges
            };
            let widths = measure_leaf_over(tree, node, src.as_ref(), env, enough, memos)?;
            let content = MinMaxSizes {
                min_content: widths.0 + edges,
                max_content: widths.1 + edges,
            };
            let sizes = content.contribution(s, [min, max], false, None, None);
            // Some leaves give their exact minimum whatever is enough.
            return Some(if widest {
                sizes.max_content
            } else {
                sizes.min_content
            });
        }
    }
    if depth == 0 {
        return None;
    }
    let sizes = match s.display {
        Display::Flex => simple_flex_intrinsic(
            node, env, None, false, enough, ctx, cold, budget, None, depth,
        )?,
        Display::Grid | Display::Block if !info.has_leaf => {
            let input = IntrinsicInput {
                writing: Writing::default(),
                epoch: info.epoch,
                env,
                percent_basis: [basis, None],
                ignore_preferred_inline_size: !widest || bounded,
                max_content_only: widest,
                ..IntrinsicInput::new(HeightKnown::First)
            };
            let child = ctx.cold_child(node);
            let mut find = |cold: &mut ColdContext<'_>| {
                cold.try_widths(s.display, input, enough, &child, 0, budget)
            };
            // Percentages inside a box as wide as its content refer to no width yet (CSS Sizing 3
            // §5.2.1), so its widths are the same in every container and at every size of the root.
            if by_content || widest && resized {
                cold.kept_widths(node, enough, widest, find)?
            } else {
                find(cold)?
            }
        }
        _ => return None,
    };
    Some(if widest {
        sizes.max_content
    } else {
        sizes.min_content
    })
}

/// Whether a box in the flow of `node` can be taller once `node` has a definite height: one
/// that takes a height, a minimum or a row gap from a percentage. A maximum only lowers
/// it, and a box of fixed height keeps it whatever is inside.
pub(crate) fn grows_by_percentage(tree: &dyn LayoutTree, node: NodeKey) -> bool {
    fn walk(tree: &dyn LayoutTree, node: NodeKey, left: &mut u8) -> bool {
        if !may_read_basis(tree, node, 1) {
            return false;
        }
        let s = tree.style(node);
        if *left == 0 || s.gap[1].reads_basis(tree.calc_table()) || s.display == Display::Grid {
            return true;
        }
        *left -= 1;
        tree.children(node).iter().any(|&ch| {
            let cs = tree.style(ch);
            if cs.display == Display::None || !in_flow(cs) {
                return false;
            }
            let calc = tree.calc_table();
            let own = [cs.size[1], cs.min_size[1], cs.flex_basis];
            let fixed = cs.size[1].is_nonneg_finite_px()
                && (cs.flex_basis.is_auto() || !cs.automatic_content_minimum(1));
            own.iter().any(|v| v.reads_basis(calc) || v.is_stretch())
                || !fixed && walk(tree, ch, left)
        })
    }
    walk(tree, node, &mut 128)
}

/// Whether a wrapping column holds a single line: its height is automatic and unbounded.
/// A flex basis is its height in a column.
fn wraps_to_one_column(s: &BoxStyle) -> bool {
    s.flex_direction.is_column()
        && s.size[1].is_auto()
        && s.max_size[1].is_auto()
        && s.flex_basis.is_auto()
}

/// Whether the content width of an image among the items of the container follows from its own
/// width, or else from its natural size or a height: one in pixels, or a percentage of one that the
/// style of the container gives. Where both its sizes are percentages, a container with a ratio takes
/// its height from this width, so the image counts with its natural one. The height of a row that
/// stretches it, which can also come from the boxes around the row, would set its width.
fn image_width_is_simple(s: &BoxStyle, container: &BoxStyle) -> bool {
    let in_row = !container.flex_direction.is_column();
    let stretched = matches!(
        s.alignment_in(container),
        AlignItems::Stretch | AlignItems::Normal
    );
    s.size[0].is_nonneg_finite_px()
        || (s.size[0].is_auto() || s.size[0].is_percentage())
            && [s.min_size[1], s.max_size[1]] == [LengthValue::Auto; 2]
            && (s.size[1].is_nonneg_finite_px()
                || s.size[1].is_auto() && !(in_row && stretched)
                || s.size[1].is_percentage()
                    && (container.size[1].is_nonneg_finite_px()
                        || s.size[0].is_percentage() && container.aspect_ratio.is_some()))
            && !(in_row && !s.flex_basis.is_auto())
}

/// The height inside a box whose style gives its height in pixels, where neither the box around it
/// gives it another nor its limits or its padding follow the sizes of that box.
#[cold]
fn given_inner_height(node: NodeKey, tree: &dyn LayoutTree) -> Option<U> {
    let (s, calc) = (tree.style(node), tree.calc_table());
    let in_pixels = |v: LengthValue| v.is_auto() || v.is_nonneg_finite_px();
    let others = [s.min_size[1], s.max_size[1], s.padding[0], s.padding[2]];
    // A `contents` box is none: its items are those of the box around it.
    let around = core::iter::successors(tree.parent(node), |&at| tree.parent(at))
        .map(|at| tree.style(at))
        .find(|around| around.display != Display::Contents);
    if !others.into_iter().all(in_pixels)
        || around.is_some_and(|around| s.may_get_height_from(around))
    {
        return None;
    }
    let space = ConstraintSpace::default();
    let metrics = BoxMetrics::new(s, [None; 2], None, calc, Some(&space)).ok()?;
    Some(metrics.clamp(1, metrics.size[1]?) - metrics.edges[1])
}

/// The min-content and max-content contributions of an item with a limit that is a keyword.
/// `sums` tells for which of the two the container adds its items up, which reads their flex
/// base sizes.
#[cold]
#[inline(never)]
fn bounded_item_widths(
    item: NodeKey,
    env: EnvRevision,
    sums: [bool; 2],
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<[U; 2]> {
    let s = ctx.tree.style(item);
    let calc = ctx.tree.calc_table();
    let in_row = sums[1];
    let fits = LengthValue::Keyword(SizeKeyword::FitContent);
    // In a row, `fit-content` also reads the flex base size.
    let reads_base = in_row
        && [s.min_size[0], s.max_size[0]].contains(&fits)
        && !(s.size[0].is_auto() && s.flex_basis.is_auto());
    if s.aspect_ratio.is_some() || s.leaf_sizing.is_replaced() || reads_base {
        return None;
    }
    let mut width =
        |enough| content_width_over(item, (env, None), enough, ctx, cold, budget, depth);
    let max_content = width(U::MAX)?;
    let content = if s.enough_for_bounds() == U::MAX {
        MinMaxSizes::fixed(max_content)
    } else {
        MinMaxSizes {
            min_content: width(ZERO)?,
            max_content,
        }
    };
    let [edges, min, max] = inline_box(s, None, calc)?;
    let length = |value| resolve_border_axis(value, None, s.box_sizing, edges, calc);
    let size = if s.fits_content() {
        None
    } else {
        length(s.size[0])?
    };
    let basis = if in_row { length(s.flex_basis)? } else { None };
    // The automatic minimum is at most the item's own size (CSS Flexbox 1 §4.5).
    let floor = if in_row && s.automatic_content_minimum(0) {
        content.min_content.min(size.unwrap_or(U::MAX))
    } else {
        ZERO
    };
    let widest = s.size[0] == LengthValue::Keyword(SizeKeyword::MaxContent);
    let contribution = |offer: U, sum: bool| {
        let [min, max] = content.inline_limits(s, [min, max], Some(offer), false);
        let mut value = size.unwrap_or(if widest { content.max_content } else { offer });
        if let Some(base) = basis.filter(|_| sum) {
            if s.flex_grow == 0. {
                value = value.min(base);
            }
            if s.flex_shrink == 0. {
                value = value.max(base);
            }
        }
        value.min(max).max(min).max(floor)
    };
    Some([
        contribution(content.min_content, sums[0]),
        contribution(content.max_content, sums[1]),
    ])
}

/// Whether the ratio of a container can give it a width from a height: one of its own, or that of its
/// edges above and below where the ratio takes them in.
#[cold]
#[inline(never)]
fn takes_width_by_ratio(tree: &dyn LayoutTree, s: &BoxStyle) -> bool {
    let calc = tree.calc_table();
    [s.size[1], s.min_size[1], s.max_size[1]] != [LengthValue::Auto; 3]
        || s.ratio_box_sizing() == BoxSizing::BorderBox
            && (s.padding[0].reads_basis(calc)
                || s.padding[2].reads_basis(calc)
                || widened_by_edges(tree, s))
}

/// Whether the ratio of an item can count for its content width in a way that only the general solver
/// knows. That of an image seldom does. That of an item without children or a size does not in a row
/// without a height, where its width is that of its text and edges, unless the edges above and below
/// it make it wider.
#[cold]
#[inline(never)]
fn reads_ratio(tree: &dyn LayoutTree, container: NodeKey, item: NodeKey) -> bool {
    let [row, s] = [container, item].map(|node| tree.style(node));
    if s.leaf_sizing.is_replaced() {
        return s.has_odd_ratio();
    }
    let in_row = !row.flex_direction.is_column();
    // Beside another basis than its own width, the ratio's minimum counts.
    if !s.uses_ratio() && (!in_row || s.flex_basis.is_auto()) {
        return false;
    }
    let info = tree.node_info(item);
    let only_edges = info.children.is_empty()
        && !info.has_leaf
        && s.size == [LengthValue::Auto; 2]
        && [s.min_size[1], s.max_size[1]] == [LengthValue::Auto; 2]
        && (s.flex_basis.is_auto() || s.flex_basis.is_percentage())
        && (s.ratio_box_sizing() == BoxSizing::ContentBox || !widened_by_edges(tree, s));
    let has_no_height = [
        row.size[1],
        row.min_size[1],
        row.max_size[1],
        row.flex_basis,
    ] == [LengthValue::Auto; 4]
        && in_flow(row)
        && !(tree.parent(container))
            .is_some_and(|parent| row.may_get_height_from(tree.style(parent)));
    !(in_row && only_edges && has_no_height)
}

/// Whether the ratio of a box gives the height of its edges a greater width than they have.
fn widened_by_edges(tree: &dyn LayoutTree, s: &BoxStyle) -> bool {
    let Ok(padding) = resolve_nonneg_edges(&s.padding, None, tree.calc_table()) else {
        return true;
    };
    let height = padding[0] + padding[2] + s.border.top + s.border.bottom;
    let width = padding[3] + padding[1] + s.border.left + s.border.right;
    let ratio = AspectRatio::preferred(s.aspect_ratio);
    ratio.map_or(true, |ratio| {
        ratio.is_some_and(|ratio| ratio.transfer(height, true) > width)
    })
}

/// The intrinsic widths of a simple flex subtree. The minimum is exact where it is over
/// `enough`. Where it is not, it is between the exact one and `enough`.
#[allow(clippy::too_many_arguments)]
fn simple_flex_intrinsic(
    node: NodeKey,
    env: EnvRevision,
    percent_basis_x: Option<U>,
    ignore_inline_bounds: bool,
    mut enough: U,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    mut cost: Option<&mut u32>,
    depth: u8,
) -> Option<MinMaxSizes> {
    let tree = ctx.tree;
    // Only the container's own padding and limits read the width around it. A first layout asks
    // once for each such width, so only turns keep the answer.
    let reads_width = || {
        let s = tree.style(node);
        let own = [s.padding[1], s.padding[3], s.min_size[0], s.max_size[0]];
        own.iter().any(|v| v.reads_basis(tree.calc_table()))
    };
    let memoizable = !ignore_inline_bounds
        && (percent_basis_x.is_none() || (cold.resizes() || cold.edits()) && !reads_width());
    if memoizable {
        if let Some((max_only, sizes)) = cold.intrinsic_memos.get(&node) {
            // A row wider than `enough` whose items each fit it is so with their widest sizes too, and
            // would be asked again for its exact minimum. An edit keeps the items' widths, so that it
            // adds them up once more for next to nothing.
            if max_only && !cold.edits() && enough < sizes.max_content {
                let s = tree.style(node);
                let one_line = !s.flex_direction.is_column() && s.flex_wrap == FlexWrap::Nowrap;
                let fits =
                    |k| (cold.intrinsic_memos.get(k)).is_none_or(|m| m.1.max_content <= enough);
                if one_line && tree.children(node).iter().all(fits) {
                    enough = U::MIN;
                }
            }
            // Without the exact minimum, it holds one that is not less.
            if !max_only || sizes.min_content <= enough {
                if let Some(c) = cost.as_deref_mut() {
                    if budget.remaining.saturating_sub(*c) < 2 {
                        cold.mark_transient_decline();
                        return None;
                    }
                    *c = c.saturating_add(1);
                }
                return Some(sizes);
            }
        }
    }
    let info = tree.node_info(node);
    let s = info.style;
    if !ignore_inline_bounds && s.has_intrinsic_bounds(0) {
        cold_path();
        let enough = s.enough_for_bounds();
        let content = simple_flex_intrinsic(
            node,
            env,
            percent_basis_x,
            true,
            enough,
            ctx,
            cold,
            budget,
            cost,
            depth,
        )?;
        let [_, min, max] = inline_box(s, percent_basis_x, tree.calc_table())?;
        let sizes = content.contribution(s, [min, max], false, None, None);
        if memoizable {
            cold.intrinsic_memos.insert(node, false, sizes);
        }
        return Some(sizes);
    }
    let is_row = !s.flex_direction.is_column();
    if s.display != Display::Flex
        || s.writing != Writing::default()
        || (s.flex_wrap != FlexWrap::Nowrap && !is_row && !wraps_to_one_column(s))
        || s.aspect_ratio.is_some() && takes_width_by_ratio(tree, s)
        || s.block.is_some()
        || s.size[0].is_intrinsic_keyword() && !s.fits_content()
        || s.flex_item_keywords != FlexItemKeywords::default()
        || s.gutter_extent(0) != ZERO
        || info.has_text
        || info.has_leaf
        || info.deps.nan_lengths != 0
    {
        return None;
    }
    let kids = info.children;
    let probe_only = cost.is_none();
    if let Some(c) = cost.as_deref() {
        let needed = (kids.len() as u32).saturating_mul(3).saturating_add(4);
        if budget.remaining.saturating_sub(*c) < needed {
            cold.mark_transient_decline();
            return None;
        }
    }
    let allow_leaf = probe_only || cold.has_builtin_leaf();
    let calc = tree.calc_table();
    let [edges, mut min_x, mut max_x] = inline_box(s, percent_basis_x, calc)?;
    if ignore_inline_bounds {
        [min_x, max_x] = [edges, U::MAX];
    }
    let gap = if is_row && !s.gap[0].is_zero_px() {
        used_gap(s.gap[0], None, calc).ok()?
    } else {
        ZERO
    };
    let sum_min = is_row && s.flex_wrap == FlexWrap::Nowrap;
    let room = (U::MIN < enough && enough < U::MAX).then_some(enough);
    // Items that fit count at more than their minimums, so where their sum does not fit, the
    // minimums are measured.
    let sum_room = room.filter(|&room| sum_min && max_x > room);
    // Such a height can break a wrapping column's lines and so set that column's width. The
    // caller answers for a height that the boxes around this one give it.
    let bounds_height = !s.size[1].is_auto() || !s.max_size[1].is_auto() || !s.flex_basis.is_auto();
    let mut sums = [0i64; 2];
    let mut count = 0usize;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || !in_flow(cs) {
            continue;
        }
        #[cfg(debug_assertions)]
        {
            budget.layout_work.content_width_items += 1;
        }
        if !matches!(
            cs.display,
            Display::Flex | Display::Block | Display::Inline | Display::Grid
        ) || cs.writing != Writing::default()
            || cs.aspect_ratio.is_some() && reads_ratio(tree, node, ch)
            || cs.block.is_some()
            || cs.size[0].is_intrinsic_keyword() && !cs.fits_content()
            || cs.flex_item_keywords != FlexItemKeywords::default()
            || cs.leaf_sizing.is_replaced() && !image_width_is_simple(cs, s)
            || cs.gutter_extent(0) != ZERO
            || cs.flex_outset.is_some()
            || cold.declines_text(&cinfo)
            || cinfo.deps.nan_lengths != 0
            || (bounds_height && holds_wrapping_column(tree, ctx.arena, ch))
            || (!is_row
                && s.flex_wrap != FlexWrap::Nowrap
                && matches!(
                    cs.alignment_in(s),
                    AlignItems::Baseline | AlignItems::LastBaseline
                ))
        {
            return None;
        }
        let cpad = resolve_nonneg_edges(&cs.padding, None, calc).ok()?;
        let cedges = cpad[3] + cpad[1] + cs.border.left + cs.border.right;
        let cm_x = if all_zero_edges(&cs.margin) {
            0
        } else {
            let cm = resolve_lengths(cs.margin, [Some(ZERO); 4], calc).ok()?;
            i64::from(cm[3].unwrap_or(ZERO).raw()) + i64::from(cm[1].unwrap_or(ZERO).raw())
        };
        if cs.has_intrinsic_bounds(0) {
            cold_path();
            let sums_basis = [sum_min, is_row];
            let widths = bounded_item_widths(
                ch,
                env,
                sums_basis,
                ctx,
                cold,
                budget,
                depth.checked_sub(1)?,
            )?;
            if let Some(c) = cost.as_deref_mut() {
                *c = c.saturating_add(2);
            }
            let item_gap = if count == 0 { 0 } else { i64::from(gap.raw()) };
            for i in 0..2 {
                let outer = i64::from(widths[i].raw()) + cm_x;
                sums[i] = if sums_basis[i] {
                    sums[i] + outer + item_gap
                } else {
                    sums[i].max(outer)
                };
            }
            count += 1;
            continue;
        }
        let cmin = if cs.min_size[0].is_zero_px() {
            cedges
        } else {
            resolve_border_axis(cs.min_size[0], Some(ZERO), cs.box_sizing, cedges, calc)?
                .unwrap_or(cedges)
        };
        let cmax = resolve_border_axis(cs.max_size[0], None, cs.box_sizing, cedges, calc)?;
        let csize = if cs.fits_content() {
            None
        } else {
            resolve_border_axis(cs.size[0], None, cs.box_sizing, cedges, calc)?
        };
        let cbasis = if is_row {
            resolve_border_axis(cs.flex_basis, None, cs.box_sizing, cedges, calc)?
        } else {
            None
        };
        let auto_min = is_row && cs.automatic_content_minimum(0);
        // An automatic minimum is at most the item's own size (CSS Flexbox 1 §4.5), which a flex
        // basis can go below.
        let sized = !auto_min || cbasis.is_none();
        let can_skip = csize.is_some() && sized && !cinfo.has_leaf;
        let clamp_c = |v: U| v.min(cmax.unwrap_or(U::MAX)).max(cmin);

        // Without a flex basis below it, such an item takes its max-content width for both.
        let widest = matches!(cs.size[0], LengthValue::Keyword(SizeKeyword::MaxContent));
        let enough = if is_row && cbasis.is_some() {
            U::MIN
        } else if widest {
            U::MAX
        } else if let Some(room) = room {
            cold_path();
            unit(i64::from((room - edges).raw()) - cm_x).min(room)
        } else {
            enough
        };
        let child_sizes = if can_skip {
            MinMaxSizes::default()
        } else if cinfo.children.is_empty() && !cinfo.has_text {
            if cinfo.has_leaf {
                if cs.display == Display::Grid
                    || !allow_leaf
                    || tree.text_style(ch).properties.is_some()
                {
                    return None;
                }
                let src = tree.leaf_source(ch).flatten()?;
                if !cs.leaf_sizing.is_replaced() && !is_simple_leaf(cs, src.as_ref()) {
                    return None;
                }
                let known_x = csize.filter(|_| sized).map(clamp_c);
                if let Some(kw) = known_x {
                    MinMaxSizes::fixed(kw)
                } else if cs.leaf_sizing.is_replaced() {
                    cold_path();
                    // Under a flex basis, the minimum also reads the image's own width.
                    if csize.is_some() {
                        return None;
                    }
                    let edges = cpad[0] + cpad[2] + cs.border.top + cs.border.bottom;
                    let given = s.size[1].is_nonneg_finite_px();
                    let basis = if cs.size[1].is_percentage() && given {
                        Some(given_inner_height(node, tree)?)
                    } else {
                        None
                    };
                    let height =
                        resolve_border_axis(cs.size[1], basis, cs.box_sizing, edges, calc)?;
                    let known = [None, height.map(|height| height - edges)];
                    let [width, _] = measure_image(cs, src.as_ref(), known, [cedges, edges])?;
                    let border = clamp_c(width + cedges);
                    // The ratio takes a natural width that a limit changes back from its height.
                    if height.is_none() && border != width + cedges && cs.uses_ratio() {
                        return None;
                    }
                    MinMaxSizes::fixed(border)
                } else {
                    let (src, memos) = (src.as_ref(), &mut *cold.leaf_memos);
                    // A column is as narrow as its widest minimum: a text no wider than those
                    // before it does not decide.
                    let decided = !is_row && sums[0] > 0 && enough != U::MAX;
                    let enough = match decided {
                        true => enough.max(unit(sums[0] - cm_x)),
                        false => enough,
                    };
                    let enough = match cmax {
                        _ if room.is_none() && !decided => enough,
                        Some(max) if max <= enough => U::MAX,
                        _ => enough - cedges,
                    };
                    let (mn, mw) = measure_leaf_over(tree, ch, src, env, enough, memos)?;
                    MinMaxSizes {
                        min_content: clamp_c(mn + cedges),
                        max_content: clamp_c(mw + cedges),
                    }
                }
            } else {
                if cs.display == Display::Grid && !empty_grid_ok(cs) {
                    return None;
                }
                MinMaxSizes::fixed(clamp_c(cedges))
            }
        } else if cs.display == Display::Flex && depth > 0 {
            let recorded = (enough == U::MAX)
                .then(|| cold.recorded_width(tree, ch, env, None))
                .flatten();
            match recorded {
                Some(width) => MinMaxSizes::fixed(width),
                None => simple_flex_intrinsic(
                    ch,
                    env,
                    None,
                    false,
                    enough,
                    ctx,
                    cold,
                    budget,
                    cost.as_deref_mut(),
                    depth - 1,
                )?,
            }
        } else if matches!(cs.display, Display::Grid | Display::Block)
            && !cinfo.has_leaf
            && depth > 0
        {
            let input = IntrinsicInput {
                writing: Writing::default(),
                epoch: cinfo.epoch,
                env,
                ignore_preferred_inline_size: auto_min && (csize.is_some() || cs.fits_content()),
                ignore_inline_bounds: auto_min
                    && cbasis.is_none()
                    && (!cs.min_size[0].is_auto() || !cs.max_size[0].is_auto()),
                max_content_only: enough == U::MAX,
                ..IntrinsicInput::new(HeightKnown::First)
            };
            let mut find = |cold: &mut ColdContext<'_>| {
                let child = ctx.cold_child(ch);
                cold.try_widths(cs.display, input, enough, &child, 0, budget)
            };
            let widest = enough == U::MAX;
            if !input.ignore_preferred_inline_size && !input.ignore_inline_bounds && cold.edits() {
                cold.kept_widths(ch, enough, widest, find)?
            } else {
                let sizes = find(cold)?;
                if widest {
                    MinMaxSizes::fixed(sizes.max_content)
                } else {
                    sizes
                }
            }
        } else {
            return None;
        };

        let auto_floor = if auto_min {
            child_sizes
                .min_content
                .min(csize.unwrap_or(U::MAX))
                .min(cmax.unwrap_or(U::MAX))
                .max(cedges)
        } else {
            cmin
        };
        let item_gap = if count == 0 { 0 } else { i64::from(gap.raw()) };
        let narrow = if widest {
            child_sizes.max_content
        } else {
            child_sizes.min_content
        };
        for (i, contrib) in [narrow, child_sizes.max_content].into_iter().enumerate() {
            let mut value = csize.unwrap_or(contrib);
            let sum = is_row && (i == 1 || sum_min);
            if let Some(base) = cbasis.filter(|_| sum) {
                if cs.flex_grow == 0. {
                    value = value.min(base);
                }
                if cs.flex_shrink == 0. {
                    value = value.max(base);
                }
            }
            let mut border = clamp_c(value);
            if is_row {
                border = border.max(auto_floor);
            }
            // A percentage lets an image shrink to its minimum (CSS Sizing 3 §5.2.2).
            if i == 0
                && cs.leaf_sizing.is_replaced()
                && (cs.size[0].reads_basis(calc) || cs.max_size[0].reads_basis(calc))
            {
                // One that cannot shrink stays at its flex base size. A percentage basis that
                // refers to no width is `content`, and the item's own width is not the base size.
                let own = csize.filter(|_| cs.flex_basis.is_auto());
                let base = cbasis.or(own).filter(|_| sum && cs.flex_shrink == 0.);
                border = base.map_or(cmin, |base| clamp_c(base).max(auto_floor));
            }
            let outer = i64::from(border.raw()) + cm_x;
            sums[i] = if sum {
                sums[i] + outer + item_gap
            } else {
                sums[i].max(outer)
            };
        }
        count += 1;
        if sum_room.is_some_and(|room| sums[0] > i64::from(room.raw())) {
            break;
        }
    }

    if let Some(c) = cost.as_deref_mut() {
        *c = c.saturating_add((count as u32).saturating_mul(2).saturating_add(2));
    }
    let min = LayoutSum::from_raw(sums[0]).saturate_to_unit().max(ZERO) + edges;
    let max = LayoutSum::from_raw(sums[1]).saturate_to_unit().max(ZERO) + edges;
    let clamp = |v: U| v.min(max_x).max(min_x);
    // A negative margin takes the sum of a wrapping row below its widest item, whose minimum
    // then decides both widths.
    let raised = min > max && min <= enough;
    let out = MinMaxSizes {
        min_content: clamp(min),
        max_content: clamp(max.max(min)),
    };
    if raised || sum_room.is_some_and(|room| out.min_content > room) {
        return simple_flex_intrinsic(
            node,
            env,
            percent_basis_x,
            ignore_inline_bounds,
            U::MIN,
            ctx,
            cold,
            budget,
            cost,
            depth,
        );
    }
    if memoizable {
        let max_only = out.min_content <= enough;
        cold.intrinsic_memos.insert(node, max_only, out);
    }
    Some(out)
}
