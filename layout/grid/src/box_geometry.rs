//! The sizes, limits and edges of the grid container's own box.
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::{tracks::unit, *};

pub(crate) struct BoxGeometry {
    pub writing: Writing,
    pub text_orientation: TextOrientation,
    pub padding: LayoutSides,
    pub border: LayoutSides,
    pub start: [LayoutUnit; 2],
    // Track insets include the outer table spacing. CSS box sizing excludes it.
    pub edges: [LayoutUnit; 2],
    pub(super) box_edges: [LayoutUnit; 2],
    pub basis: [Option<LayoutUnit>; 2],
    pub definite_block: bool,
    /// Whether the style has a definite height where a column of automatic height gives the grid one.
    has_own_height: bool,
    pub ratio_minimum: [bool; 2],
    ratio: Option<AspectRatio>,
    ratio_edges: [LayoutUnit; 2],
    pub limits: [[LayoutUnit; 2]; 2],
    pub repeat_limits: [[LayoutUnit; 2]; 2],
    pub available: [Available; 2],
    pub env: EnvRevision,
    pub align: [ContentAlign; 2],
}

impl BoxGeometry {
    /// Whether a flex column of automatic height gives the grid an `inner` height below the
    /// `rows`. They are then sized in that height (CSS Grid 2 §12.6), but keep their sizes at the
    /// grid's own maximum height, as in the pinned browser, unless they are `refitted` to a new
    /// width or the grid's style gives it a definite height too.
    pub(super) fn shrinks_rows(&self, inner: LayoutUnit, rows: i64, refitted: bool) -> bool {
        self.limits[1] == [inner; 2]
            && (refitted || self.has_own_height || inner < self.repeat_limits[1][1])
            && unit(rows) > inner
    }

    /// Whether a flex container gives the grid a height that is not definite. The rows are stretched
    /// to it only after rows in the grid's own limits have given ratios their widths.
    pub(super) fn stretches_rows_late(&self) -> bool {
        let [min, max] = self.limits[1];
        self.basis[1].is_none() && min == max && self.limits[1] != self.repeat_limits[1]
    }

    /// Whether the grid's own maximum can keep its height below its rows'.
    pub(super) fn has_maximum_height(&self) -> bool {
        self.repeat_limits[1][1] != LayoutUnit::MAX
    }

    /// Whether nothing keeps the block size below the content's.
    pub(super) fn block_holds_content(&self) -> bool {
        self.basis[1].is_none() && self.limits[1][1] == LayoutUnit::MAX
    }

    /// The content size of an axis, where a percentage of an item can resolve against it.
    pub(crate) fn definite(&self, axis: usize) -> Option<LayoutUnit> {
        self.basis[axis].filter(|_| axis == 0 || self.definite_block)
    }

    /// The height that the ratio turns into a width. A column makes a table higher than its
    /// maximum where its rows or captions are, and its width still follows the maximum.
    fn ratio_block(
        &self,
        style: &BoxStyle,
        space: &ConstraintSpace,
        calc: &CalcTable,
    ) -> Result<Option<LayoutUnit>, UnitDiagnostic> {
        let block = self.basis[1].map(|h| h + self.edges[1]);
        if style.display != Display::Table || !space.ignore_own_bounds[1] {
            return Ok(block);
        }
        let [min, max] = space.border_limits(style, 1, self.box_edges[1], calc)?;
        Ok(block.map(|h| h.min(max).max(min)))
    }

    pub(super) fn inline_transfer(
        &self,
        style: &BoxStyle,
        space: &ConstraintSpace,
        calc: &CalcTable,
    ) -> Result<Option<InlineTransfer>, UnitDiagnostic> {
        let Some(ratio) = self.ratio else {
            return Ok(None);
        };
        let block = self.ratio_block(style, space, calc)?;
        let mut limits = self.limits[1].map(|h| h + self.edges[1]);
        // The spacing of a table without a minimum height asks for no width.
        if style.display == Display::Table && self.limits[1][0] == LayoutUnit::ZERO {
            limits[0] = self.box_edges[1];
        }
        let transfer = InlineTransfer::new(style, ratio, self.box_edges, block, limits);
        Ok(Some(transfer))
    }

    pub(super) fn intrinsic_widths(
        &self,
        style: &BoxStyle,
        input: &IntrinsicInput,
        raw: MinMaxSizes,
        calc: &CalcTable,
    ) -> Result<MinMaxSizes, UnitDiagnostic> {
        let mut sizes = raw;
        let space = input.constraint_space();
        // The columns were measured without the grid's own bounds.
        let mut limits = if input.ignore_inline_bounds {
            self.limits[0].map(|v| v + self.edges[0])
        } else {
            space.border_limits(style, 0, self.box_edges[0], calc)?
        };
        let specified = space.border_size(style, 0, style.size[0], self.box_edges[0], calc)?;
        if style.display == Display::Table {
            let mut floor = raw.min_content;
            if !input.ignore_inline_bounds {
                if let Some(fit) = self.inline_transfer(style, &space, calc)? {
                    // A definite height supplies a preferred width. Otherwise
                    // the block limits constrain the contribution of the columns.
                    if fit.size.is_none() {
                        sizes = fit.apply(raw);
                        floor = sizes.min_content;
                    } else if specified.is_none() && !input.ignore_preferred_inline_size {
                        sizes = fit.apply(raw);
                    }
                }
            }
            limits[0] = limits[0].max(floor);
        } else if !input.ignore_preferred_inline_size
            && (!input.ignore_inline_bounds
                || !style.uses_intrinsic_keyword(0)
                    && style.flex_item_keywords.preferred(0).is_none())
        {
            if let Some(fit) = self.inline_transfer(style, &space, calc)? {
                sizes = fit.apply(raw);
            }
        }
        Ok(input.inline_contribution(style, sizes, limits, specified))
    }

    pub fn new(
        style: &BoxStyle,
        kind: &QuestionKind,
        calc: &CalcTable,
    ) -> Result<Self, UnitDiagnostic> {
        let mut space = match kind {
            QuestionKind::Layout(space) | QuestionKind::Measure(space) => *space,
            QuestionKind::Intrinsic(input) => input.content_space(),
        };
        if let Some(target) = space.block_measurement_target() {
            space.fixed[1] = Some((target, Definite(true)));
            if matches!(kind, QuestionKind::Layout(_)) {
                space.ignore_own_size[1] = false;
            }
        }
        let writing = space.writing;
        let padding = resolve_nonneg_edges(&style.padding, space.padding_basis(), calc)?;
        let padding = physical_sides(padding);
        let border = style.padding_edge_inset();
        let padding_sides = logical_sides(writing, padding);
        let border_sides = logical_sides(writing, border);
        let mut start = core::array::from_fn(|a| padding_sides[a][0] + border_sides[a][0]);
        let box_edges =
            core::array::from_fn(|a| start[a] + padding_sides[a][1] + border_sides[a][1]);
        let mut edges = box_edges;
        space.fit_edges(style, &mut edges, calc)?;
        if style.display == Display::Table && !style.grid.columns.is_empty() {
            for a in 0..2 {
                let gap = used_gap(style.gap[a], None, calc)?;
                start[a] = start[a] + gap;
                edges[a] = edges[a] + gap + gap;
            }
        }
        // A height that the grid has, or takes from the box around it, lets its minimum count.
        let asked_late = match kind {
            QuestionKind::Intrinsic(input) => input.height_known == HeightKnown::Late,
            _ => false,
        };
        let late = asked_late
            && space.fixed[1].is_none()
            && !style.size[1].reads_basis(calc)
            && (space.ignore_own_size[1]
                || matches!(style.size[1], LengthValue::Auto | LengthValue::Keyword(_)))
            && style.min_size[1].reads_basis(calc);
        // A scrollbar can take more room than the box has (CSS Overflow 3 §4.1).
        let least = [0, 1].map(|a| style.least_border_size(a, LayoutUnit::ZERO));
        let mut limits = least.map(|least| [least, LayoutUnit::MAX]);
        let mut repeat_limits = limits;
        let mut basis = [None; 2];
        let (mut definite, mut has_own_height) = ([false; 2], false);
        for axis in 0..2 {
            let resolve = |value| {
                space
                    .border_size(style, axis, value, box_edges[axis], calc)
                    .map(|size| size.map(|v| (v - edges[axis]).max(least[axis])))
            };
            // Even an unclamped intrinsic contribution counts complete
            // repeats against definite limits (CSS Grid 2 §7.2.3.2), also
            // those of the other axis through a ratio. A percentage of a
            // height is none.
            // The width that a grid takes from its content follows its height limits, also where
            // the question leaves out its preferred height. Its width limits hold where a column
            // fits it to its content, which leaves out its preferred width.
            let holds = match kind {
                QuestionKind::Intrinsic(_) => axis == 1,
                _ => axis == 0,
            };
            let constrain =
                (holds || !space.ignore_own_size[axis]) && !space.ignore_own_bounds[axis];
            if constrain || style.grid_container.auto_repeat != [None, None] {
                let counts =
                    |limit: &LengthValue| constrain || axis == 0 || !limit.reads_basis(calc);
                let min = space
                    .border_minimum(style, axis, box_edges[axis], calc)?
                    .filter(|_| counts(&style.min_size[axis]) && !(late && axis == 1))
                    .map_or(least[axis], |v| (v - edges[axis]).max(least[axis]));
                let max = resolve(style.max_size[axis])?
                    .filter(|_| counts(&style.max_size[axis]))
                    .unwrap_or(LayoutUnit::MAX);
                repeat_limits[axis] = [min, max.max(min)];
                if constrain {
                    limits[axis] = repeat_limits[axis];
                }
            }
            let size = if let Some((size, fixed)) = space.fixed[axis] {
                definite[axis] = fixed.0;
                let size = (size - edges[axis]).max(LayoutUnit::ZERO);
                // A height that a flex container assigns without a definite height of its own
                // leaves the rows to size to their items first (CSS Flexbox 1 §9.8).
                if axis == 1 && !fixed.0 {
                    limits[1] = [size; 2];
                    has_own_height = resolve(style.size[1])?.is_some();
                    None
                } else {
                    Some(size)
                }
            } else if !space.ignore_own_size[axis] {
                let specified = resolve(style.size[axis])?;
                definite[axis] = specified.is_some();
                specified
            } else {
                None
            };
            let [min, max] = limits[axis];
            basis[axis] = size.map(|v| v.max(min).min(max));
        }
        let ratio = AspectRatio::preferred(style.aspect_ratio)?;
        // Gutters and outer spacing are inside the content box for ratio transfer.
        let ratio_edges = if style.ratio_box_sizing() == BoxSizing::BorderBox {
            edges
        } else {
            [0, 1].map(|a| style.gutter_extent(a) + (edges[a] - box_edges[a]))
        };
        let mut geometry = Self {
            writing,
            text_orientation: style.text_orientation,
            padding,
            border,
            start,
            edges,
            box_edges,
            basis,
            definite_block: definite[1],
            has_own_height,
            ratio_minimum: [false; 2],
            ratio,
            ratio_edges,
            limits,
            repeat_limits,
            available: space.available,
            env: space.env,
            align: [style.justify_content.into(), style.align_content.into()],
        };
        // The width limits that height limits give through the ratio.
        let transfer = |[min, max]: [LayoutUnit; 2]| {
            let width = |height| geometry.transfer(0, height);
            let bounded = max != LayoutUnit::MAX;
            let max = bounded.then(|| width(max)).flatten();
            [
                width(min).unwrap_or(least[0]),
                max.unwrap_or(LayoutUnit::MAX),
            ]
        };
        let transferred = transfer(limits[1]);
        // Chromium does not count the columns of a `max-content` width against them.
        if geometry.ratio.is_some() && style.size[0].is_auto() {
            let [least, most] = transfer(repeat_limits[1]);
            let [min, max] = &mut geometry.repeat_limits[0];
            *max = most.min(*max).max(*min);
            *min = least.min(*max).max(*min);
        }
        let inline_kw = !space.ignore_own_size[0] && style.size[0].is_intrinsic_keyword();
        let inline_bound_kw = !space.ignore_own_bounds[0] && style.has_intrinsic_bounds(0);
        if !space.ignore_own_size[0]
            && geometry.basis[0].is_none()
            && !inline_kw
            && !inline_bound_kw
        {
            if geometry.ratio.is_some() {
                let height = geometry.ratio_block(style, &space, calc)?;
                let height = height.map(|h| (h - edges[1]).max(least[1]));
                if let Some(width) = height.and_then(|h| geometry.transfer(0, h)) {
                    geometry.ratio_minimum[0] = style.automatic_content_minimum(0);
                    geometry.basis[0] = Some(geometry.clamp(0, width));
                }
            }
            // An orthogonal grid fits its columns to the offer instead of filling it.
            if geometry.basis[0].is_none()
                && !space.orthogonal_flow
                && matches!(style.display, Display::Grid | Display::GridLanes)
            {
                if let Available::Definite(width) = space.available[0] {
                    let mut width = (width - edges[0]).max(least[0]);
                    width = width.max(transferred[0]).min(transferred[1]);
                    geometry.basis[0] = Some(geometry.clamp(0, width));
                    definite[0] = true;
                }
            }
        } else if inline_bound_kw && space.fixed[0].is_none() {
            geometry.basis[0] = None;
        }
        // Propagate inline intrinsic keyword intent to available[0] when not already fixed.
        if space.fixed[0].is_none() && inline_kw {
            if let Some(SizeKeyword::MinContent) = style.size[0].intrinsic_keyword() {
                geometry.available[0] = Available::MinContent;
            } else if let Some(SizeKeyword::MaxContent) = style.size[0].intrinsic_keyword() {
                geometry.available[0] = Available::MaxContent;
            }
        }
        // Only a table's finished columns establish the width to transfer.
        if geometry.ratio.is_some() {
            if let Some(inline) = geometry.basis[0].filter(|_| style.display != Display::Table) {
                geometry.fit_ratio_block(style, &space, inline, definite[0]);
            }
        }
        if style.has_gutter() {
            geometry.fit_edges();
        }
        Ok(geometry)
    }

    /// A box smaller than its edges with the scrollbar has no room for content, and edges of its
    /// own size.
    #[cold]
    fn fit_edges(&mut self) {
        for a in 0..2 {
            let most = self.basis[a].unwrap_or_else(|| self.clamp(a, LayoutUnit::MAX));
            if most < LayoutUnit::ZERO {
                self.edges[a] = self.edges[a] + most;
                self.basis[a] = self.basis[a].map(|v| v - most);
                self.limits[a] = self.limits[a].map(|v| v - most);
            }
        }
    }

    /// Whether the grid is laid out the same once its content height `inner` is given. At its
    /// maximum the rows would share that height, unless they `fill` it by themselves. A height that
    /// a column gives without a definite one of its own is both limits.
    pub(super) fn height_proof(
        &self,
        inner: LayoutUnit,
        fill: bool,
        measured: bool,
    ) -> HeightProof {
        if self.definite_block && self.basis[1] == Some(inner) {
            HeightProof::Definite
        } else if measured && (fill || inner < self.limits[1][1]) {
            HeightProof::Measured
        } else {
            HeightProof::Unproved
        }
    }

    fn clamp(&self, axis: usize, value: LayoutUnit) -> LayoutUnit {
        let [min, max] = self.limits[axis];
        value.max(min).min(max)
    }

    pub(super) fn transfer(&self, to: usize, from: LayoutUnit) -> Option<LayoutUnit> {
        let size = from + self.ratio_edges[1 - to];
        let width = (to == 0) == (self.writing.mode == WritingMode::HorizontalTb);
        Some(self.ratio?.transfer(size, width) - self.ratio_edges[to])
    }

    /// A known inline size constrains the row count before placement.
    /// An automatic inline size can first become known after sizing columns.
    pub(super) fn fit_ratio_block(
        &mut self,
        style: &BoxStyle,
        space: &ConstraintSpace,
        inline: LayoutUnit,
        definite: bool,
    ) {
        let from_inline = self.basis[1].is_none() && definite;
        if let Some(block) = space.fit_ratio_block(style, self.basis[1], self.limits[1], || {
            self.transfer(1, inline)
        }) {
            self.basis[1] = Some(block);
            // The transferred minimum can exceed the numeric maximum.
            self.limits[1] = [block; 2];
            self.ratio_minimum[1] = false;
        } else if self.basis[1].is_none() && !space.ignore_own_size[1] {
            self.basis[1] = self.transfer(1, inline).map(|v| self.clamp(1, v));
            self.ratio_minimum[1] =
                self.basis[1].is_some() && space.ratio_block_grows_to_content(style);
        }
        self.definite_block |= from_inline && self.basis[1].is_some();
        if style.has_gutter() {
            self.fit_edges();
        }
    }
}
