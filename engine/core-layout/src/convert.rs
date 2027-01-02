//! A computed style as the solvers' box style.
use super::CoreLayoutDriver;
use alloc::rc::Rc;
use exact_core::{
    layout_seam::LayoutKind,
    style_ir::{
        Align, ComputedStyle, Direction as CoreDir, Display as CoreDisplay,
        FlexDirection as CoreFlexDir, StylePropId, StyleValue,
    },
    CoreFault,
};
use exact_layout::*;

impl CoreLayoutDriver {
    fn auto_lengths<const N: usize>(
        &mut self,
        values: [StyleValue; N],
        signed: bool,
    ) -> Result<[LengthValue; N], CoreFault> {
        let mut out = [LengthValue::Auto; N];
        if values != [StyleValue::Auto; N] {
            for (length, value) in out.iter_mut().zip(values) {
                *length = match value {
                    StyleValue::Keyword(k) if !signed => {
                        LengthValue::Keyword(pick(&INTRINSIC, k)?.0)
                    }
                    _ => self.box_length(value, signed, LengthValue::Auto)?,
                };
            }
        }
        Ok(out)
    }

    #[inline(always)]
    fn box_length(
        &mut self,
        value: StyleValue,
        signed: bool,
        initial: LengthValue,
    ) -> Result<LengthValue, CoreFault> {
        Ok(match value {
            StyleValue::Auto => LengthValue::Auto,
            StyleValue::Length(n) => LengthValue::Px(n as f32 / 64.),
            StyleValue::Points(bits) => LengthValue::Px(f32::from_bits(bits)),
            StyleValue::Percent(bp) => LengthValue::from_basis_points(bp),
            StyleValue::Calc(c) => LengthValue::Calc(self.job.intern_calc(CalcExpression {
                px: f64::from(c.length) / 64.,
                fraction: 0.,
                percent: AuthoredPercentage::from_basis_points(c.basis_points),
            })),
            _ if let Some(input) = value.math_input() => {
                self.resolve_before_extension(input, signed, initial, None, [0; 4])?
                    .0
            }
            _ => return Err(CoreFault::MalformedStyle),
        })
    }

    /// An absolute container can keep its own solver inputs instead of
    /// replacing a shared cache entry at each position. Tables and
    /// observations can adjust solver inputs after conversion.
    pub(super) fn repositioned(
        &mut self,
        id: exact_core::SlotId,
        style: &ComputedStyle,
    ) -> Result<Option<(Rc<ComputedStyle>, Rc<BoxStyle>)>, CoreFault> {
        if !OUT_OF_FLOW
            || cfg!(exact_grid_solver) && self.tables.as_deref().is_some_and(|t| t.affects(id))
            || self.observations.as_deref().is_some_and(|o| o.affects(id))
        {
            return Ok(None);
        }
        let Some(meta) = self.nodes.find(&super::slot_key(id)) else {
            return Ok(None);
        };
        let Some(key) = meta.key else {
            return Ok(None);
        };
        if meta.kind != LayoutKind::Container
            || meta.style.insets == style.insets
            || meta.style.width != style.width
            || meta.style.height != style.height
            || meta.style.position != style.position
            || meta.style.display != style.display
        {
            return Ok(None);
        }
        let old = meta.style.insets;
        for (from, to) in old.into_iter().zip(style.insets) {
            if from != to && !(from.is_pixels() && to.is_pixels()) {
                return Ok(None);
            }
        }
        let mut next = (*meta.style).clone();
        next.insets = style.insets;
        if next != *style {
            return Ok(None);
        }
        let solved = self.solved_at(key, old, style.insets)?;
        Ok(Some((Rc::new(next), Rc::new(solved))))
    }

    /// The solver's style of a box whose insets, all pixels where they differ, become `to`.
    pub(super) fn solved_at(
        &mut self,
        key: NodeKey,
        from: [StyleValue; 4],
        to: [StyleValue; 4],
    ) -> Result<BoxStyle, CoreFault> {
        let mut solved = self.job.tree().style(key).clone();
        for i in 0..4 {
            if from[i] != to[i] {
                solved.inset[i] = self.box_length(to[i], true, LengthValue::Auto)?;
            }
        }
        Ok(solved)
    }

    /// The solver's box and new style where `to` moves a positioned container and nothing else
    /// reads its insets. The rest of `to` is known to match only if the box still has `from`.
    pub(super) fn moved(
        &mut self,
        id: exact_core::SlotId,
        from: &ComputedStyle,
        to: &ComputedStyle,
    ) -> Option<(NodeKey, BoxStyle)> {
        if !OUT_OF_FLOW {
            return None;
        }
        let meta = self.nodes.find(&super::slot_key(id))?;
        let key = meta.key?;
        let pixels = |(a, b): (StyleValue, StyleValue)| a == b || a.is_pixels() && b.is_pixels();
        if meta.kind != LayoutKind::Container
            || meta.is_caption
            || !core::ptr::eq(&*meta.style, from)
            || to.position != 2
            || !from.insets.into_iter().zip(to.insets).all(pixels)
            || cfg!(exact_grid_solver) && self.tables.as_deref().is_some_and(|t| t.affects(id))
            || self.observations.as_deref().is_some_and(|o| o.affects(id))
        {
            return None;
        }
        let special = self.solve_uncached(id, LayoutKind::Container, to, Default::default());
        if !matches!(special, Ok(None)) {
            return None;
        }
        Some((key, self.solved_at(key, from.insets, to.insets).ok()?))
    }

    fn grouped_length(
        &mut self,
        value: StyleValue,
        horizontal: bool,
        mounted: impl FnOnce([i32; 3]) -> i32,
    ) -> Result<LengthValue, CoreFault> {
        if !cfg!(exact_pane_queries) {
            return self.box_length(value, true, LengthValue::Px(0.));
        }
        let (fallback, inset) = match value {
            StyleValue::ControllerMargin(x) => (x, 0),
            StyleValue::ControllerPadding(x, y) => (x, y),
            StyleValue::ReadableInset(least) => {
                let (slot, _) = self.math_slot.ok_or(CoreFault::MalformedStyle)?;
                self.observe_query(slot);
                let [left, right] = self.observations.as_ref().unwrap().queries[&slot].readable;
                let units = least.max(mounted([left, right, 0]));
                return Ok(LengthValue::Px(units as f32 / 64.));
            }
            _ => return self.box_length(value, true, LengthValue::Px(0.)),
        };
        let (slot, _) = self.math_slot.ok_or(CoreFault::MalformedStyle)?;
        self.observe_query(slot);
        let query = &self.observations.as_ref().unwrap().queries[&slot];
        let fallback = if horizontal && query.grouped_margin != 0 {
            i32::from(query.grouped_margin) * 64
        } else {
            fallback
        };
        let units = query
            .minimum_margins
            .map_or(fallback, mounted)
            .checked_add(inset)
            .ok_or(CoreFault::IntegerOverflow)?;
        Ok(LengthValue::Px(units as f32 / 64.))
    }

    fn padding_lengths(
        &mut self,
        kind: LayoutKind,
        values: [StyleValue; 4],
        limits: &mut [Option<i32>; 4],
    ) -> Result<[LengthValue; 4], CoreFault> {
        let initial = LengthValue::Px(0.);
        if values == [StyleValue::Length(0); 4] {
            return Ok([initial; 4]);
        }
        let mut padding = [initial; 4];
        for (edge, value) in values.into_iter().enumerate() {
            if let Some(input) = value.math_input() {
                (padding[edge], limits[edge]) =
                    self.resolve_before_extension(input, false, initial, Some(edge), [0; 4])?;
            } else if let StyleValue::ControllerMargin(part) = value {
                // A compact section takes its share of the opening gap first.
                // The list supplies the rest, even when the controller clears both.
                padding[edge] = self.grouped_length(value, false, |[_, _, top]| {
                    if kind.is_scroll() {
                        (top - (exact_core::layout_seam::OwnerBlock::GROUPED_GAP - part)).max(0)
                    } else {
                        top.min(part)
                    }
                })?;
            } else if matches!(
                value,
                StyleValue::ControllerPadding(..) | StyleValue::ReadableInset(_)
            ) {
                padding[edge] = self.grouped_length(value, true, |m| m[usize::from(edge == 1)])?;
            } else {
                padding[edge] = self.box_length(value, false, initial)?;
            }
        }
        Ok(padding)
    }

    pub(crate) fn box_style(
        &mut self,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) -> Result<BoxStyle, CoreFault> {
        let uniform_border = style.border.length(0)?.unwrap_or(0).max(0);
        let sides = style.layout_border();
        let border = if uniform_border == 0 && sides == [0.0; 4] {
            LayoutSides::default()
        } else {
            let border_side = |i: usize| -> Result<LayoutUnit, CoreFault> {
                let sum = uniform_border
                    .checked_add(exact_core::layout_seam::point_units(sides[i])?)
                    .ok_or(CoreFault::IntegerOverflow)?;
                Ok(LayoutUnit::from_raw(sum))
            };
            LayoutSides {
                top: border_side(0)?,
                right: border_side(1)?,
                bottom: border_side(2)?,
                left: border_side(3)?,
            }
        };
        if kind.is_scroll() && style.flex_direction.reversed() {
            return Err(CoreFault::LayoutRefused(
                exact_core::layout_seam::LayoutRefusalKey::ReverseScroll,
            ));
        }
        let mut ov = style.overflow;
        // A page hides the lines after a `line-clamp`, so the text can shrink below its longest
        // word (CSS Overflow 4 §5.1).
        if style.typography().clamp > 0 && ov == [0, 0] {
            ov = [1, 1];
        }
        if kind.is_scroll() && !style.authored(StylePropId::OVERFLOW_Y) {
            ov[1] = 3;
        }
        let display = match style.display {
            CoreDisplay::Block => Display::Block,
            CoreDisplay::Flex => Display::Flex,
            #[cfg(exact_inline_flex)]
            CoreDisplay::InlineFlex => Display::InlineFlex,
            CoreDisplay::None => Display::None,
            CoreDisplay::Grid => Display::Grid,
        };
        let position = pick(&POSITION, u16::from(style.position))?;
        let writing = Writing {
            direction: match style.direction {
                CoreDir::Ltr => Direction::Ltr,
                CoreDir::Rtl => Direction::Rtl,
            },
            mode: WritingMode::HorizontalTb,
        };
        let (ar_auto, ar_pair) = style.aspect_ratio();
        let mut aspect_ratio = ar_pair.and_then(|[w, h]| {
            exact_core::style_ir::valid_aspect_ratio([w, h])
                .then(|| AspectRatio::new(w, h).with_auto(ar_auto))
        });
        let leaf_sizing = match kind {
            LayoutKind::Text | LayoutKind::AbsentText | LayoutKind::ProgressBar => {
                LeafSizing::BlockText
            }
            LayoutKind::Field | LayoutKind::TextArea if style.content_sized_field() => {
                LeafSizing::BlockText
            }
            LayoutKind::NativeView if position == Position::Absolute => LeafSizing::Intrinsic,
            LayoutKind::Image
            | LayoutKind::Svg
            | LayoutKind::WebView
            | LayoutKind::Video
            | LayoutKind::NativeView => LeafSizing::Replaced {
                ratio_from_host: ar_auto || aspect_ratio.is_none(),
            },
            _ => LeafSizing::Intrinsic,
        };
        if (LeafSizing::Replaced {
            ratio_from_host: true,
        }) == leaf_sizing
        {
            // The leaf answers with the natural ratio, or else with this one.
            aspect_ratio = None;
        }
        let mut flex_item_keywords = FlexItemKeywords::default();
        let flex_basis = match style.flex_basis {
            StyleValue::Keyword(k) => {
                flex_item_keywords.set_basis(Some(pick(&INTRINSIC, k)?.1));
                LengthValue::Auto
            }
            value => self.box_length(value, false, LengthValue::Auto)?,
        };
        let mut limits = [None; 4];
        let mut out = BoxStyle {
            display,
            position,
            contains_fixed: contains_fixed(kind, style),
            inset: self.auto_lengths(style.insets, true)?,
            size: self.auto_lengths([style.width, style.height], false)?,
            min_size: self.auto_lengths(style.limits[0], false)?,
            max_size: self.auto_lengths(style.limits[1], false)?,
            box_sizing: if style.border_box {
                BoxSizing::BorderBox
            } else {
                BoxSizing::ContentBox
            },
            padding: self.padding_lengths(kind, style.padding, &mut limits)?,
            border,
            overflow: [pick(&OVERFLOW, ov[0])?, pick(&OVERFLOW, ov[1])?],
            flex_direction: match style.flex_direction {
                CoreFlexDir::Row => FlexDirection::Row,
                CoreFlexDir::Column => FlexDirection::Column,
                CoreFlexDir::RowReverse => FlexDirection::RowReverse,
                CoreFlexDir::ColumnReverse => FlexDirection::ColumnReverse,
            },
            flex_wrap: pick(&FLEX_WRAP, u16::from(style.wrap))?,
            flex_grow: style.grow(),
            flex_shrink: style.shrink(),
            flex_basis,
            flex_item_keywords,
            align_items: match style.align {
                Align::Start => AlignItems::Start,
                Align::Center => AlignItems::Center,
                Align::End => AlignItems::End,
                // The initial value is `normal`, which a grid does not stretch
                // images or boxes with a ratio for (CSS Grid 2 §6.2).
                Align::Stretch
                    if display == Display::Grid && !style.authored(StylePropId::ALIGN) =>
                {
                    AlignItems::Normal
                }
                Align::Stretch => AlignItems::Stretch,
                Align::FlexStart => AlignItems::FlexStart,
                Align::FlexEnd => AlignItems::FlexEnd,
                Align::SafeCenter if SAFE_ALIGNMENT => AlignItems::SafeCenter,
                Align::SafeEnd if SAFE_ALIGNMENT => AlignItems::SafeEnd,
                Align::SafeFlexStart if SAFE_ALIGNMENT => AlignItems::SafeFlexStart,
                Align::SafeFlexEnd if SAFE_ALIGNMENT => AlignItems::SafeFlexEnd,
                // A product without the link reads no `safe` value.
                _ => AlignItems::Baseline,
            },
            align_self: self_alignment(style.align_self)?.0,
            order: style.order(),
            justify_content: match split_overflow(style.justify) {
                (code, SAFE) => pick(&CONTENT, code)?.0.safe(),
                (code, _) => pick(&CONTENT, code)?.0,
            },
            align_content: match split_overflow(style.align_content) {
                (code, SAFE) => pick(&CONTENT, code)?.1.safe(),
                (code, UNSAFE) => pick(&CONTENT, code)?.1.allow_overflow(),
                (code, _) => pick(&CONTENT, code)?.1,
            },
            writing,
            leaf_sizing,
            aspect_ratio,
            ..Default::default()
        };
        if matches!(display, Display::Flex | Display::Grid) && self.shows_every_text(kind, style) {
            // The words are the one item of such a text. A block keeps their lines, and puts them
            // where the item would stand.
            out.display = Display::Block;
            out.align_content = match out.align_items {
                _ if display == Display::Flex && out.flex_direction.is_column() => {
                    pick(&CONTENT, split_overflow(style.justify).0)?.1
                }
                AlignItems::Center => AlignContent::Center.allow_overflow(),
                AlignItems::End | AlignItems::FlexEnd => AlignContent::End.allow_overflow(),
                AlignItems::SafeCenter => AlignContent::Center,
                AlignItems::SafeEnd | AlignItems::SafeFlexEnd => AlignContent::End,
                _ => AlignContent::Normal,
            };
        }
        if kind == LayoutKind::VirtualRow {
            out.part = Some(BoxPart::VirtualRow);
            // Keep the port height in the cache key even though the wrapper sizes to content.
            out.resolved_deps.percentage[1] = 1;
        }
        // A percentage inside min(), max() or calc() has the same basis as
        // a plain percentage on a route, even when the outlet fills the window.
        if cfg!(exact_pane_queries) && style.height.math_input().is_some() {
            if let Some(available) = self.math_slot.and_then(|(slot, _)| {
                let state = self.observations.as_ref()?;
                state.owners.get(&slot)?.minimum_margins?;
                let available = state.containers.get(&slot)?.1?;
                self.observe_query(slot);
                Some(available)
            }) {
                let height = resolve_length(
                    out.size[1],
                    Some(LayoutUnit::from_raw(available)),
                    self.job.tree().calc_table(),
                )
                .map_err(|_| CoreFault::MalformedStyle)?;
                if let Some(h) = height {
                    out.size[1] = if h.raw() >= available && style.insets[2] != StyleValue::Auto {
                        LengthValue::Auto
                    } else {
                        LengthValue::Px(h.raw().min(available) as f32 / 64.)
                    };
                }
            }
        }
        if matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
            && style.extension(StylePropId::WRITING_MODE) == Some(StyleValue::Keyword(1))
        {
            out.set_vertical_text();
        }
        if style.margin != [StyleValue::Length(0); 4] {
            out.margin = [
                self.grouped_length(style.margin[0], false, |m| m[2])?,
                self.grouped_length(style.margin[1], true, |m| m[1])?,
                self.box_length(style.margin[2], true, LengthValue::Px(0.))?,
                self.grouped_length(style.margin[3], true, |m| m[0])?,
            ];
        }
        if style.gap != [StyleValue::Length(0); 2] {
            let [row, column] = style.gap;
            system_spacing! { let [row, column] = crate::spacing::gaps([row, column]); }
            out.gap = [
                self.box_length(column, false, LengthValue::Px(0.))?,
                self.box_length(row, false, LengthValue::Px(0.))?,
            ];
        }
        // A declared template with no linked resolver is refused, never laid out as none.
        if let Some(code) = style.justify_items() {
            out.grid_container.justify_items = self_alignment(code)?.1;
        }
        let resolve = |id| {
            let tracks = self.tracks.as_ref().ok_or(CoreFault::MalformedStyle)?;
            tracks(id, style.grid_rem()).ok_or(CoreFault::MalformedStyle)
        };
        if let Some(id) = style.grid_columns() {
            (out.grid.columns, out.grid_container.auto_repeat[0]) = resolve(id)?;
        }
        if let Some(id) = style.grid_rows() {
            (out.grid.rows, out.grid_container.auto_repeat[1]) = resolve(id)?;
        }
        // The block solver reads a positioned box's own alignment from the item's.
        out.grid_item.align_self = self_alignment(style.align_self)?.1;
        let decode_grid_line = |code: u32| -> GridLine {
            match code >> 30 {
                1 => GridLine::Line(i32::from((code & 0xffff) as i16)),
                2 => GridLine::Span(u32::from((code & 0xffff) as u16)),
                _ => GridLine::Auto,
            }
        };
        if let Some([s, e]) = style.grid_column() {
            out.grid_item.placement[0] = [decode_grid_line(s), decode_grid_line(e)];
        }
        if let Some([s, e]) = style.grid_row() {
            out.grid_item.placement[1] = [decode_grid_line(s), decode_grid_line(e)];
        }
        if kind == LayoutKind::ButtonBox {
            exact_layout_block::configure_button_content(&mut out)
                .map_err(|_| CoreFault::MalformedStyle)?;
        }
        if kind == LayoutKind::ProgressBar {
            let em = style.text.size(style.font_size).max(0.);
            if !style.authored(StylePropId::WIDTH) && matches!(out.size[0], LengthValue::Auto) {
                out.size[0] = LengthValue::Px(10. * em);
            }
            if !style.authored(StylePropId::HEIGHT) && matches!(out.size[1], LengthValue::Auto) {
                out.size[1] = LengthValue::Px(em);
            }
            if !style.authored(StylePropId::BOX_SIZING) {
                out.box_sizing = BoxSizing::BorderBox;
            }
        }
        // A canvas with boxes in it is no leaf (`solver_kind`), but a box of 300 by 150 with that
        // ratio: the minimum a row takes from a leaf's natural size is written here.
        if kind == LayoutKind::Canvas {
            use LengthValue::{Auto, Px};
            if out.size == [Auto; 2] {
                out.size[0] = Px(300.);
                out.box_sizing = BoxSizing::ContentBox;
            }
            if ar_auto || out.aspect_ratio.is_none() {
                out.aspect_ratio = Some(AspectRatio::new(2., 1.).with_auto(true));
            }
            if let ([Px(width), Auto], Auto, max @ (Px(_) | Auto)) =
                (out.size, out.min_size[0], out.max_size[0])
            {
                let max = if let Px(max) = max { max } else { width };
                out.min_size[0] = Px(width.min(max).min(300.));
            }
        }
        // Admission passes content sizing only for an `input` that wraps its value.
        let editor = kind == LayoutKind::TextArea
            || kind == LayoutKind::Field && style.content_sized_field();
        // No automatic minimum: an editor with lines scrolls. An `svg` hides what overflows an axis
        // the author leaves unsaid, and one such axis is enough (SVG 2 §6.8, CSS Overflow 3 §3.1).
        let overflow = [StylePropId::OVERFLOW_X, StylePropId::OVERFLOW_Y];
        let clips =
            editor || kind == LayoutKind::Svg && !overflow.iter().all(|&p| style.authored(p));
        for (axis, min) in out.min_size.iter_mut().enumerate() {
            if *min == LengthValue::Auto && (clips || axis == 0 && kind == LayoutKind::ProgressBar)
            {
                *min = LengthValue::Px(0.);
            }
        }
        if kind.is_form_control() {
            match kind.control_kind() {
                LayoutKind::Checkbox | LayoutKind::Switch => {
                    out.box_sizing = BoxSizing::BorderBox;
                    out.padding = [LengthValue::Px(0.); 4];
                }
                LayoutKind::Select
                | LayoutKind::Time
                | LayoutKind::Date
                | LayoutKind::Dates
                | LayoutKind::DateTimeLocal
                | LayoutKind::Color
                    if !style.authored(StylePropId::BOX_SIZING) =>
                {
                    out.box_sizing = BoxSizing::BorderBox;
                }
                _ => {}
            }
        }
        if kind == LayoutKind::TableCell {
            crate::table::apply_cell_padding(style, self.terminal_tables, &mut out);
        }
        if self.math.is_some() && (out.is_scroll_container() || editor) {
            if let Some((slot, _)) = self.math_slot {
                self.record_padding(slot, limits);
            }
        }
        Ok(out)
    }
}

fn pick<T: Copy>(table: &[T], index: u16) -> Result<T, CoreFault> {
    table
        .get(usize::from(index))
        .copied()
        .ok_or(CoreFault::MalformedStyle)
}

const OVERFLOW: [Overflow; 5] = [
    Overflow::Visible,
    Overflow::Hidden,
    Overflow::Scroll,
    Overflow::Auto,
    Overflow::Clip,
];

pub(crate) fn contains_fixed(kind: LayoutKind, style: &ComputedStyle) -> bool {
    kind.is_top_layer() || style.extension(StylePropId::FIXED_CONTAINER).is_some()
}

pub(crate) const POSITION: [Position; 5] = [
    Position::Static,
    Position::Relative,
    Position::Absolute,
    Position::Sticky,
    Position::Fixed,
];

const FLEX_WRAP: [FlexWrap; 3] = [FlexWrap::Nowrap, FlexWrap::Wrap, FlexWrap::WrapReverse];

const INTRINSIC: [(SizeKeyword, IntrinsicSizeKeyword); 3] = [
    (SizeKeyword::MinContent, IntrinsicSizeKeyword::MinContent),
    (SizeKeyword::MaxContent, IntrinsicSizeKeyword::MaxContent),
    (SizeKeyword::FitContent, IntrinsicSizeKeyword::FitContent),
];

/// What `exact_core` adds to an alignment keyword, in sixteens, for its `safe` and `unsafe` form.
const SAFE: u16 = 1;
const UNSAFE: u16 = 2;

/// Splits an alignment keyword into its position and `SAFE`, `UNSAFE` or 0.
pub(crate) fn split_overflow(code: u16) -> (u16, u16) {
    if SAFE_ALIGNMENT {
        (code & 15, code >> 4)
    } else {
        (code, 0)
    }
}

/// The alignment of a flex item, and that of a grid item or a positioned box.
fn self_alignment(code: u16) -> Result<(AlignSelf, GridAlignment), CoreFault> {
    let (code, overflow) = split_overflow(code);
    let align = pick(&SELF_ALIGNMENT, code)?;
    Ok(match overflow {
        SAFE => (align.safe(), GridAlignment::Safe(align)),
        UNSAFE => (align, GridAlignment::Unsafe(align)),
        _ => (align, GridAlignment::Standard(align)),
    })
}

const SELF_ALIGNMENT: [AlignSelf; 9] = [
    AlignSelf::Auto,
    AlignSelf::Normal,
    AlignSelf::Start,
    AlignSelf::End,
    AlignSelf::Center,
    AlignSelf::FlexStart,
    AlignSelf::FlexEnd,
    AlignSelf::Stretch,
    AlignSelf::Baseline,
];

const CONTENT: [(JustifyContent, AlignContent); 10] = {
    use AlignContent as A;
    use JustifyContent as J;
    [
        (J::Normal, A::Normal),
        (J::Start, A::Start),
        (J::End, A::End),
        (J::Center, A::Center),
        (J::FlexStart, A::FlexStart),
        (J::FlexEnd, A::FlexEnd),
        (J::SpaceBetween, A::SpaceBetween),
        (J::SpaceAround, A::SpaceAround),
        (J::SpaceEvenly, A::SpaceEvenly),
        (J::Stretch, A::Stretch),
    ]
};

#[cfg(test)]
mod tests;
