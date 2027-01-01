use super::*;

// A ratio transfers an upper bound to the main axis. A column without
// a ratio can instead need its minimum width when the line breaks change.
pub(super) enum CrossLimit {
    None,
    RatioMaximum(U),
    ColumnMinimum(U),
    /// The narrowest width of a stretched table with a height of its own. The ratio raises that
    /// height only to what this width asks for, as in the pinned browser (LLP 1186.000 S5.2).
    TableMinimum(U),
}

impl Item {
    // A refit measures the combined width by layout. Only the first
    // intrinsic query can supply the minimum for that fit.
    pub(super) fn keeps_column_minimum(
        &self,
        s: &BoxStyle,
        c: &Container,
        calc: &CalcTable,
    ) -> bool {
        c.main == 1
            && c.inner[0].is_some()
            && !self.definite_main(c)
            && wraps_as_column(s)
            && (s.min_size[1].reads_basis(calc) || s.max_size[1].reads_basis(calc))
    }

    pub(super) fn stretches_own_height(&self, s: &BoxStyle) -> bool {
        self.stretch
            && self.metrics.has_ratio()
            && self.cross_size_suggestion.is_some()
            && self.metrics.size[0].is_none()
            && !s.min_size[1].is_intrinsic_keyword()
            && self.table_height(s).is_some()
    }

    /// The height that the ratio gives an item measured without it, `width` wide.
    pub(super) fn ratio_height(&self, s: &BoxStyle, width: U) -> Option<U> {
        let m = &self.metrics;
        let ratio = m.ratio(s, 1, width);
        // A table's minimum is not held to its maximum later.
        let most = m.max[1].filter(|_| s.display == Display::Table);
        // In browsers the ratio does not raise a table's own height at the width asked for.
        let CrossLimit::TableMinimum(narrowest) = self.cross_limit else {
            let asked = m.size[0].filter(|_| !s.size[0].is_intrinsic_keyword());
            let own = self.table_height(s).filter(|_| asked == Some(width));
            return ratio.min(own.or(most).or(ratio));
        };
        let narrowest = m.ratio(s, 1, narrowest);
        ratio
            .min(self.table_height(s))
            .filter(|_| s.automatic_content_minimum(1))
            .max(narrowest.min(most.or(narrowest)))
    }

    fn width_reads_height(&self, tree: &dyn LayoutTree) -> bool {
        tree.deps(self.node).available_block != 0
            || tree.hints(self.node).intrinsic_depends_on_block != 0
    }
    /// Whether a minimum in pixels decides the width of a row's item that does not grow.
    pub(super) fn at_minimum_width(&self, s: &BoxStyle) -> bool {
        let m = &self.metrics;
        s.min_size[0].is_nonneg_finite_px()
            && (m.max[0] == Some(m.min[0]) || self.base.is_some_and(|v| v + m.edges[0] <= m.min[0]))
    }
    pub(super) fn fits_column_at_height(&self) -> bool {
        matches!(self.cross_limit, CrossLimit::ColumnMinimum(_))
    }

    // Distribution can give descendants a block basis in a parallel
    // column item or an orthogonal row item. Refit the item's inline size.
    pub fn refits_inline_size(&self, s: &BoxStyle, c: &Container, tree: &dyn LayoutTree) -> bool {
        self.refits_ratio_minimum(s, c, tree)
            || self.axis == 1
                && self.cross.is_some()
                && (self.definite_main(c) || self.fits_column_at_height())
                && (self.needs_inline_fit || !self.stretch && self.metrics.size[0].is_none())
                && !self.metrics.has_ratio()
                && self.width_reads_height(tree)
    }

    /// Whether the content's narrowest width, a minimum for the width the ratio gives, can change
    /// with the height the column distributes.
    fn refits_ratio_minimum(&self, s: &BoxStyle, c: &Container, tree: &dyn LayoutTree) -> bool {
        self.uses_inline_content_minimum(s)
            && c.main == 1
            && c.inner[0].is_some()
            && !self.stretch
            && !self.stretch_bound
            && self.metrics.has_ratio()
            && self.metrics.size[0].is_none()
            && self.definite_main(c)
            && !s.leaf_sizing.is_replaced()
            && self.width_reads_height(tree)
    }

    /// Whether the item's own height, once definite, can break a wrapping column in it that
    /// resolves a percentage, which changes the width found before.
    pub fn refits_to_percentages(&self, c: &Container, tree: &dyn LayoutTree) -> bool {
        self.definite_main(c)
            && tree.hints(self.node).intrinsic_depends_on_block != 0
            && may_read_basis(tree, self.node, 1)
    }

    /// The hypothetical cross size of a flex item (Flexbox §9.4).
    pub fn cross_fit(
        &self,
        style: &BoxStyle,
        c: &Container,
        tree: &dyn LayoutTree,
        parent: &ConstraintSpace,
        kind: &mut QuestionKind,
    ) -> Option<Available> {
        let ratio_minimum = self.refits_ratio_minimum(style, c, tree);
        if self.axis != 1 || self.single_line && !self.refits_inline_size(style, c, tree) {
            return None;
        }
        let measure_stretch = self.stretch && matches!(kind, QuestionKind::Measure(_));
        let (QuestionKind::Measure(space) | QuestionKind::Layout(space)) = kind else {
            unreachable!()
        };
        let offer = if c.main == 1
            && c.inner[0].is_none()
            && parent.available[0] == Available::MaxContent
            && (self.fits_column_width(style, c)
                || style.size[0].is_intrinsic_keyword()
                || self.width_reads_height(tree))
        {
            self.use_preferred_height(style, space);
            Available::MaxContent
        } else if leaf_fits_bounds(style, 0) {
            return None;
        } else if ratio_minimum
            || style.aspect_ratio.is_none()
                && (self.needs_inline_fit
                    || self.fits_column_at_height()
                    || style.size[0].is_intrinsic_keyword()
                    || style.size[0].is_auto()
                    // The widest item sizes its line before that line stretches it.
                    && (!self.stretch
                        || !self.single_line
                            && self.definite_main(c)
                            && self.width_reads_height(tree)))
        {
            let offer = match self.cross_offer(c) {
                Some(room) => Available::Definite(room),
                None if c.main == 0 && self.fits_inline_bounds() => Available::MaxContent,
                None => return None,
            };
            space.ignore_own_size[0] = true;
            space.ignore_own_bounds[0] |= self.needs_inline_fit;
            offer
        } else if measure_stretch
            && space.fixed[0].is_none()
            && matches!(space.available[0], Available::Definite(_))
        {
            space.available[0]
        } else {
            return None;
        };
        // A cyclic block limit can change the sum of the column widths.
        // Measure with the assigned height while keeping percentages indefinite.
        if self.fits_column_at_height() {
            space.fixed[0] = None;
            space.available[0] = Available::MaxContent;
            *kind = QuestionKind::Measure(*space);
            return Some(offer);
        }
        // An image is as wide as its flexed height makes it, whether or not that is definite.
        if let Some((_, definite)) = &mut space.fixed[1] {
            definite.0 |= style.leaf_sizing.is_replaced();
        }
        // The intrinsic input drops indefinite assignments. Prevent the
        // preferred height they replaced from resolving percentages again.
        space.ignore_own_size[1] |= space.fixed[1].is_some_and(|(_, definite)| !definite.0);
        // Keep the unconstrained fit for placement. The line can relax a
        // maximum that constrained this first measurement.
        space.ignore_own_bounds[0] |= self.stretch_bound;
        *kind = QuestionKind::Intrinsic(IntrinsicInput {
            fits_nested_table: style.part == Some(BoxPart::NestedTable),
            ..intrinsic_input(tree, self.node, space, c.height_known)
        });
        Some(offer)
    }

    pub fn read_cross_fit(
        &mut self,
        style: &BoxStyle,
        c: &Container,
        ctx: &StepContext<'_>,
        offer: Available,
        height: U,
    ) -> U {
        let mut narrowest = U::ZERO;
        let sizes = match child_answer(ctx) {
            FrameAnswer::Intrinsic(sizes) => {
                narrowest = sizes.min_content;
                self.column_sizes(style, c, sizes)
            }
            FrameAnswer::Layout(id) => {
                let CrossLimit::ColumnMinimum(min_content) = self.cross_limit else {
                    unreachable!("only a column refit measures the cross size by layout")
                };
                let width = logical_size(style.writing, ctx.arena.with(id, |f| f.size))[0];
                MinMaxSizes {
                    min_content,
                    max_content: width.max(min_content),
                }
            }
        };
        let available = match offer {
            Available::Definite(width) => width,
            Available::MaxContent => sizes.max_content,
            Available::MinContent => sizes.min_content,
        };
        let preferred = if self.refits_ratio_minimum(style, c, ctx.tree) {
            let height = height + self.metrics.edges[1];
            self.metrics.ratio(style, 0, height).unwrap().max(narrowest)
        } else {
            self.cross_preference(style, available, sizes)
        };
        let fitted = self.metrics.clamp(0, preferred);
        // If the width stays the same, the original line still supplies
        // the height. Only a new fit needs to break at that height.
        if self.fits_column_at_height() && self.cross == Some(fitted) {
            self.cross_limit = CrossLimit::None;
        }
        if !self.stretch {
            self.cross = Some(if self.stretch_bound {
                preferred
            } else {
                fitted
            });
        }
        fitted
    }
}
