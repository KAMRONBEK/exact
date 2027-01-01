use super::{ComputedStyle, StylePropId, StyleValue};

impl StylePropId {
    pub const CONTROL_SIZE: Self = Self(88);
    pub const BUTTON_STYLE: Self = Self(89);
    pub const CONTROL_CORNER_STYLE: Self = Self(91);

    /// A bound edge can change the painted shape without moving the box.
    pub fn paints_edge(self) -> bool {
        matches!(self, Self::CONTROL_SIZE | Self::CONTROL_CORNER_STYLE)
            || self.border_width_side().is_some()
            || self.border_style_side().is_some()
    }
}

impl ComputedStyle {
    /// Edge waivers, layout padding and the signed request for the native controller.
    pub fn safe_area_policy(&self) -> (u16, Option<[u16; 4]>, [i16; 4]) {
        use StyleValue::*;
        match self.extension(StylePropId::SAFE_AREA) {
            Some(Keyword(bits) | SafeAdjustment(bits, _)) => (bits, None, [0; 4]),
            Some(ControllerAdjustment(bits, edges)) => (bits, None, edges),
            Some(SafePadding(edges)) if edges != [0; 4] => (0, Some(edges), [0; 4]),
            _ => Default::default(),
        }
    }

    pub fn safe_area_reservation(&self) -> Option<[i32; 4]> {
        match self.extension(StylePropId::SAFE_AREA)? {
            StyleValue::SafePadding(edges) if edges != [0; 4] => Some(edges.map(i32::from)),
            StyleValue::SafeAdjustment(_, edges) if edges != [0; 4] => Some(edges.map(i32::from)),
            _ => None,
        }
    }

    fn control_keyword(&self, property: StylePropId) -> u32 {
        match self.extension(property) {
            Some(StyleValue::Keyword(value)) => u32::from(value),
            _ => 0,
        }
    }

    /// Platform style ordinal and control size. Zero leaves the configuration default alone.
    pub fn button_configuration(&self) -> [u32; 2] {
        [StylePropId::BUTTON_STYLE, StylePropId::CONTROL_SIZE].map(|p| self.control_keyword(p))
    }
    /// Whether a native button stacks its symbol and title, and its gap along that axis.
    pub fn caption_axis(&self) -> (bool, StyleValue) {
        use super::FlexDirection::{Column, ColumnReverse};
        let column = matches!(self.flex_direction, Column | ColumnReverse);
        (column, self.gap[usize::from(!column)])
    }
    /// How a native button breaks its title: 1 keeps one line and ends it with an ellipsis, 2
    /// wraps, and 0 leaves it to the platform. For each property, the style of the title's `text`
    /// goes before the button's.
    pub fn title_line_break(caption: Option<&Self>, button: Option<&Self>) -> u32 {
        use StylePropId as P;
        let nearest = |property| {
            let mut styles = caption.into_iter().chain(button);
            styles.find(|s: &&Self| s.written(property))
        };
        if nearest(P::LINE_CLAMP).is_some_and(|s| s.typography().clamp == 1) {
            return 1;
        }
        match nearest(P::WHITE_SPACE).map(|s| s.white_space()) {
            // `nowrap` and `pre` do not break a line.
            Some(1 | 2) => 1,
            Some(_) => 2,
            None => 0,
        }
    }
    /// The smallest share of its font size that the title of a native button shrinks to, or zero
    /// where it keeps its size. A title that wraps does not shrink. The style of the title's
    /// `text` goes before the button's.
    pub fn title_scale(caption: Option<&Self>, button: Option<&Self>) -> f32 {
        let written = |s: &&Self| s.extension(StylePropId::TEXT_FIT).is_some();
        let nearest = caption.into_iter().chain(button).find(written);
        nearest
            .and_then(Self::text_fit)
            .filter(|_| Self::title_line_break(caption, button) == 1)
            .map_or(0., |percent| percent / 100.)
    }
    pub fn control_corner_style(&self) -> u32 {
        self.control_keyword(StylePropId::CONTROL_CORNER_STYLE)
    }
    pub fn interactive(&self) -> Option<bool> {
        match self.extension(StylePropId::POINTER_EVENTS) {
            Some(StyleValue::Keyword(on)) => Some(on != 0),
            _ => None,
        }
    }

    /// Whether the box shows only the first of its children that fits.
    pub fn view_that_fits(&self) -> bool {
        cfg!(exact_view_that_fits)
            && matches!(
                self.extension(StylePropId::VIEW_THAT_FITS),
                Some(StyleValue::Keyword(1..=3))
            )
    }

    pub fn fits_group(&self) -> bool {
        cfg!(exact_view_that_fits)
            && self.extension(StylePropId::VIEW_THAT_FITS) == Some(StyleValue::Keyword(3))
    }

    pub fn fits_height(&self) -> bool {
        cfg!(exact_view_that_fits)
            && self.extension(StylePropId::VIEW_THAT_FITS) == Some(StyleValue::Keyword(2))
    }

    pub fn content_sized_field(&self) -> bool {
        cfg!(exact_native)
            && self.extension(StylePropId::FIELD_SIZING) == Some(StyleValue::Keyword(1))
    }
}
