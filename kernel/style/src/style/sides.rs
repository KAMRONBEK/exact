//! CSS's one-to-four-value box shorthands: `padding`, `margin`, `inset`,
//! `border-width`, `border-style`, `border-color`, `scroll-padding`,
//! `scroll-margin` (CSS Box 4 §6, CSS Backgrounds 3 §4, CSS Position 3 §3.1,
//! CSS Scroll Snap 1 §6), `border-radius` (CSS Backgrounds 3 §5.1) and
//! Exact's `-exact-hit-slop`, spelled as `padding` is. The
//! compiler splits a literal, or a template at its text's white space, into
//! its four rows, as the browser expands the shorthand, and refuses another
//! computed list (LLP 1001 §1): no row splits one.

use super::{Dimension, StyleProps};
use crate::generated::StyleId;

const PADDING: [StyleId; 4] = [
    StyleId::PaddingTop,
    StyleId::PaddingRight,
    StyleId::PaddingBottom,
    StyleId::PaddingLeft,
];

/// Physical and logical edges that contribute to the content inset, excluding scroll padding.
pub fn is_padding(id: StyleId) -> bool {
    PADDING.contains(&id) || matches!(id, StyleId::PaddingInlineStart | StyleId::PaddingInlineEnd)
}

/// The shorthands' rows, in top, right, bottom, left order, and
/// `border-radius`'s corners in top-left, top-right, bottom-right,
/// bottom-left order, which CSS fills from fewer values the same way.
pub const FAMILIES: [[StyleId; 4]; 10] = [
    PADDING,
    [
        StyleId::MarginTop,
        StyleId::MarginRight,
        StyleId::MarginBottom,
        StyleId::MarginLeft,
    ],
    [
        StyleId::BorderWidthTop,
        StyleId::BorderWidthRight,
        StyleId::BorderWidthBottom,
        StyleId::BorderWidthLeft,
    ],
    [
        StyleId::BorderStyleTop,
        StyleId::BorderStyleRight,
        StyleId::BorderStyleBottom,
        StyleId::BorderStyleLeft,
    ],
    [
        StyleId::BorderColorTop,
        StyleId::BorderColorRight,
        StyleId::BorderColorBottom,
        StyleId::BorderColorLeft,
    ],
    [StyleId::Top, StyleId::Right, StyleId::Bottom, StyleId::Left],
    [
        StyleId::ScrollPaddingTop,
        StyleId::ScrollPaddingRight,
        StyleId::ScrollPaddingBottom,
        StyleId::ScrollPaddingLeft,
    ],
    [
        StyleId::ScrollMarginTop,
        StyleId::ScrollMarginRight,
        StyleId::ScrollMarginBottom,
        StyleId::ScrollMarginLeft,
    ],
    [
        StyleId::BorderRadiusTopLeft,
        StyleId::BorderRadiusTopRight,
        StyleId::BorderRadiusBottomRight,
        StyleId::BorderRadiusBottomLeft,
    ],
    [
        StyleId::HitSlopTop,
        StyleId::HitSlopRight,
        StyleId::HitSlopBottom,
        StyleId::HitSlopLeft,
    ],
];

impl StyleProps {
    /// Authored edges take precedence over the physical defaults of a control.
    fn edge<'a>(
        &'a self,
        physical: (StyleId, &'a Dimension),
        logical: (StyleId, &'a Dimension),
    ) -> (StyleId, &'a Dimension) {
        if self.written.has(logical.0)
            || (self.mask.has(logical.0) && !self.written.has(physical.0))
        {
            logical
        } else {
            physical
        }
    }

    fn inline_rows<'a>(
        &'a self,
        direction: impl FnOnce() -> super::Direction,
        mut rows: [(StyleId, &'a Dimension); 4],
        [start, end]: [(StyleId, &'a Dimension); 2],
    ) -> [(StyleId, &'a Dimension); 4] {
        let set = self.mask.union(self.written);
        if set.has(start.0) || set.has(end.0) {
            let (a, b) = if direction() == super::Direction::Rtl {
                (1, 3)
            } else {
                (3, 1)
            };
            rows[a] = self.edge(rows[a], start);
            rows[b] = self.edge(rows[b], end);
        }
        rows
    }

    /// Used edges in top, right, bottom, left order in horizontal writing.
    pub fn inset_rows(
        &self,
        direction: impl FnOnce() -> super::Direction,
    ) -> [(StyleId, &Dimension); 4] {
        use StyleId::*;
        self.inline_rows(
            direction,
            [
                self.edge(
                    (Top, &self.top),
                    (InsetBlockStart, &self.rare.inset_block_start),
                ),
                (Right, &self.right),
                self.edge(
                    (Bottom, &self.bottom),
                    (InsetBlockEnd, &self.rare.inset_block_end),
                ),
                (Left, &self.left),
            ],
            [
                (InsetInlineStart, &self.rare.inset_inline_start),
                (InsetInlineEnd, &self.rare.inset_inline_end),
            ],
        )
    }

    /// Used padding in top, right, bottom, left order.
    pub fn padding_rows(&self, direction: super::Direction) -> [&Dimension; 4] {
        use StyleId::*;
        self.inline_rows(
            || direction,
            [
                (PaddingTop, &self.padding_top),
                (PaddingRight, &self.padding_right),
                (PaddingBottom, &self.padding_bottom),
                (PaddingLeft, &self.padding_left),
            ],
            [
                (PaddingInlineStart, &self.rare.padding_inline_start),
                (PaddingInlineEnd, &self.rare.padding_inline_end),
            ],
        )
        .map(|(_, d)| d)
    }

    /// Used margins in top, right, bottom, left order.
    pub fn margin_rows(&self, direction: super::Direction) -> [&Dimension; 4] {
        use StyleId::*;
        self.inline_rows(
            || direction,
            [
                (MarginTop, &self.margin_top),
                (MarginRight, &self.margin_right),
                (MarginBottom, &self.margin_bottom),
                (MarginLeft, &self.margin_left),
            ],
            [
                (MarginInlineStart, &self.rare.margin_inline_start),
                (MarginInlineEnd, &self.rare.margin_inline_end),
            ],
        )
        .map(|(_, d)| d)
    }

    /// How far past each side of its border box, in top, right, bottom,
    /// left order, the node takes a pointer (`-exact-hit-slop`): none on a box that clips its overflow, which clips its
    /// own slop as the browser clips the pseudo-element the web draws it
    /// with. A negative length a binding gave is none.
    pub fn hit_slop(&self, env: &super::Env) -> [f32; 4] {
        if self.overflow_x != crate::generated::Overflow::Visible
            || self.overflow_y != crate::generated::Overflow::Visible
        {
            return [0.0; 4];
        }
        let Some(r) = self.rare.rows() else {
            return [0.0; 4];
        };
        [
            r.hit_slop_top.at_basis(env, 0.0).max(0.0),
            r.hit_slop_right.at_basis(env, 0.0).max(0.0),
            r.hit_slop_bottom.at_basis(env, 0.0).max(0.0),
            r.hit_slop_left.at_basis(env, 0.0).max(0.0),
        ]
    }
}

/// A shorthand's values, split where CSS splits them: at white space (CSS
/// Syntax 3 §4.2: space, tab and the three newlines, never U+0085 or a
/// no-break space) outside parentheses, so `light-dark(#fff, #000)` and
/// `calc(50% - 4px)` are one value.
pub fn values(text: &str) -> Vec<&str> {
    let (mut values, mut depth, mut start) = (Vec::new(), 0usize, None);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ' ' | '\t' | '\n' | '\r' | '\u{c}' if depth == 0 => {
                if let Some(s) = start.take() {
                    values.push(&text[s..i]);
                }
                continue;
            }
            _ => {}
        }
        start.get_or_insert(i);
    }
    if let Some(s) = start {
        values.push(&text[s..]);
    }
    values
}

/// Which of `count` values (one to four) row `index` takes. CSS: top;
/// right = top; bottom = top; left = right.
pub fn pick(count: usize, index: usize) -> usize {
    match (count, index) {
        (0 | 1, _) => 0,
        (2, i) => i % 2,
        (3, 3) => 1,
        (_, i) => i,
    }
}

/// Whether `text` has a `/` outside parentheses: `border-radius`'s
/// elliptical form (`10px / 20px`, `10px/20px`), which no row holds. One
/// inside a function (`calc(10px / 2)`) is the function's.
pub fn elliptical(text: &str) -> bool {
    let mut depth = 0usize;
    text.chars().any(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        c == '/' && depth == 0
    })
}

impl Dimension {
    /// Whether it means the same on either side: not an edge's inset (a
    /// safe area's, a layout region's, a viewport segment's), nor a math
    /// tree, which can hold one.
    pub fn directionless(&self) -> bool {
        !matches!(
            self,
            Self::Env(..) | Self::Region(..) | Self::Segment(..) | Self::Compare(..)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_split_at_css_white_space_outside_parentheses() {
        assert_eq!(values(" 1px  2px\t3px "), ["1px", "2px", "3px"]);
        assert_eq!(values("8px calc(50% - 4px)"), ["8px", "calc(50% - 4px)"]);
        // CSS white space only: U+0085 and a no-break space are in a value.
        assert_eq!(values("1px\u{85}2px\u{a0}3px").len(), 1);
        assert_eq!(values("1px\r\n\u{c}2px"), ["1px", "2px"]);
        assert_eq!([0, 1, 2, 3].map(|i| pick(3, i)), [0, 1, 2, 1]);
        assert!(elliptical("10px / 20px") && elliptical("10px/20px"));
        assert!(!elliptical("calc(20px / 2) 0"));
    }
}
