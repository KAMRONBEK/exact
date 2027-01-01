//! The style properties by number, and the values that each accepts.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StylePropId(pub u16);
impl StylePropId {
    pub const WIDTH: Self = Self(1);
    pub const HEIGHT: Self = Self(2);
    pub const COLOR: Self = Self(3);
    pub const FONT_SIZE: Self = Self(4);
    pub const DIRECTION: Self = Self(5);
    pub const DISPLAY: Self = Self(6);
    pub const FLEX_DIRECTION: Self = Self(7);
    pub const ALIGN: Self = Self(8);
    pub const PADDING: Self = Self(9);
    pub const GAP: Self = Self(10);
    pub const BORDER: Self = Self(11);
    pub const BOX_SIZING: Self = Self(12);
    pub const SHRINK: Self = Self(13);
    pub const POSITION: Self = Self(14);
    pub const TEXT_ALIGN: Self = Self(15);
    pub const WEIGHT: Self = Self(16);
    pub const APPEARANCE: Self = Self(17);
    pub const SHORTHAND: Self = Self(18);
    pub const TOP: Self = Self(19);
    pub const RIGHT: Self = Self(20);
    pub const BOTTOM: Self = Self(21);
    pub const LEFT: Self = Self(22);
    pub const WRAP: Self = Self(23);
    pub const ROW_GAP: Self = Self(24);
    pub const COLUMN_GAP: Self = Self(25);
    pub const JUSTIFY: Self = Self(26);
    pub const ALIGN_CONTENT: Self = Self(27);
    pub const PAD_TOP: Self = Self(28);
    pub const PAD_RIGHT: Self = Self(29);
    pub const PAD_BOTTOM: Self = Self(30);
    pub const PAD_LEFT: Self = Self(31);
    pub const BORDER_WIDTH_TOP: Self = Self(36);
    pub const BORDER_WIDTH_RIGHT: Self = Self(37);
    pub const BORDER_WIDTH_BOTTOM: Self = Self(38);
    pub const BORDER_WIDTH_LEFT: Self = Self(39);
    pub const BORDER_STYLE_TOP: Self = Self(40);
    pub const BORDER_STYLE_RIGHT: Self = Self(41);
    pub const BORDER_STYLE_BOTTOM: Self = Self(42);
    pub const BORDER_STYLE_LEFT: Self = Self(43);
    pub const MIN_WIDTH: Self = Self(32);
    pub const MIN_HEIGHT: Self = Self(33);
    pub const MAX_WIDTH: Self = Self(34);
    pub const MAX_HEIGHT: Self = Self(35);
    pub const ALIGN_SELF: Self = Self(44);
    pub const OVERFLOW_X: Self = Self(45);
    pub const OVERFLOW_Y: Self = Self(46);
    pub const FLEX_GROW: Self = Self(47);
    pub const FLEX_BASIS: Self = Self(48);
    pub const MARGIN_TOP: Self = Self(49);
    pub const MARGIN_RIGHT: Self = Self(50);
    pub const MARGIN_BOTTOM: Self = Self(51);
    pub const MARGIN_LEFT: Self = Self(52);
    pub const LINE_HEIGHT: Self = Self(53);
    pub const FONT_STYLE: Self = Self(54);
    pub const FONT_VARIANT_NUMERIC: Self = Self(55);
    pub const FONT_FAMILY: Self = Self(56);
    pub const GRID_COLUMNS: Self = Self(57);
    pub const LETTER_SPACING: Self = Self(58);
    pub const LINE_CLAMP: Self = Self(59);
    pub const WHITE_SPACE: Self = Self(60);
    pub const TEXT_OVERFLOW: Self = Self(61);
    pub const TEXT_DECORATION: Self = Self(62);
    pub const TEXT_DECORATION_LINE: Self = Self::TEXT_DECORATION;
    pub const POINTER_EVENTS: Self = Self(63);
    pub const OPACITY: Self = Self(64);
    pub const SCROLL_SNAP_TYPE: Self = Self(65);
    pub const SCROLL_SNAP_ALIGN: Self = Self(66);
    pub const ASPECT_RATIO: Self = Self(67);
    pub const OVERFLOW_WRAP: Self = Self(68);
    pub const HYPHENS: Self = Self(69);
    pub const TEXT_WRAP_STYLE: Self = Self(70);
    pub const TEXT_TRANSFORM: Self = Self(71);
    pub const GRID_COLUMN: Self = Self(72);
    pub const GRID_ROW: Self = Self(73);
    pub const SAFE_AREA: Self = Self(74);
    pub const SCROLLBAR_WIDTH: Self = Self(75);
    pub const SCROLL_PADDING: [Self; 4] = [Self(76), Self(77), Self(78), Self(79)];
    pub const SCROLL_MARGIN: [Self; 4] = [Self(80), Self(81), Self(82), Self(83)];
    pub const JUSTIFY_ITEMS: Self = Self(84);
    pub const TEXT_BOX_TRIM: Self = Self(85);
    pub const TEXT_BOX_EDGE: Self = Self(86);
    pub const FIELD_SIZING: Self = Self(87);
    pub const SCROLL_SNAP_STOP: Self = Self(90);
    pub const FIXED_CONTAINER: Self = Self(92);
    pub const WRITING_MODE: Self = Self(93);
    pub const PAD_INLINE_START: Self = Self(94);
    pub const PAD_INLINE_END: Self = Self(95);
    pub const MARGIN_INLINE_START: Self = Self(96);
    pub const MARGIN_INLINE_END: Self = Self(97);
    pub const INSET_INLINE_START: Self = Self(98);
    pub const INSET_INLINE_END: Self = Self(99);
    pub const GRID_ROWS: Self = Self(100);
    /// The box's place among its flex or grid siblings, a signed integer's bits.
    pub const ORDER: Self = Self(101);
    pub const OVERSCROLL_BEHAVIOR_Y: Self = Self(102);
    pub const TEXT_FIT: Self = Self(103);
    /// The inherited `lang` attribute, which a text is measured and drawn with.
    pub const LANGUAGE: Self = Self(104);
    /// The modes that a box pins, as [`modes::Modes::pin`] packs them.
    pub const MODE: Self = Self(105);
    pub const FONT_VARIANT_CAPS: Self = Self(106);
    pub const SYMBOL_VARIANT: Self = Self(107);
    pub const ALLOWS_TIGHTENING: Self = Self(108);
    /// The largest text size category of a subtree, an index in the schema's body sizes.
    pub const MAX_TEXT_SIZE: Self = Self(109);
    pub const CONTENT_TRANSITION: Self = Self(111);
    pub const TEXT_DECORATION_COLOR: Self = Self(110);
    pub const TEXT_UNDERLINE_OFFSET: Self = Self(112);
    pub const VIEW_THAT_FITS: Self = Self(113);
    pub(super) const INLINE_MASK: u128 =
        (1u128 << Self::INSET_INLINE_END.0) - (1u128 << (Self::PAD_INLINE_START.0 - 1));
    const LAST_SHARED: Self = if cfg!(exact_item_order) {
        Self::ORDER
    } else if cfg!(exact_grid_rows) {
        Self::GRID_ROWS
    } else if cfg!(exact_inline_sides) {
        Self::INSET_INLINE_END
    } else {
        Self::WRITING_MODE
    };

    const OVERSCROLLS: bool = cfg!(any(not(exact_core_product), exact_host_appkit));
    pub(super) const LAST: Self = if cfg!(exact_view_that_fits) {
        Self::VIEW_THAT_FITS
    } else if cfg!(exact_decoration_ink) {
        Self::TEXT_UNDERLINE_OFFSET
    } else if cfg!(exact_numerals) {
        Self::CONTENT_TRANSITION
    } else if cfg!(exact_text_limit) {
        Self::MAX_TEXT_SIZE
    } else if cfg!(exact_face_options) {
        Self::ALLOWS_TIGHTENING
    } else if cfg!(exact_theme_modes) {
        Self::MODE
    } else if TEXT_LANGUAGE {
        Self::LANGUAGE
    } else if cfg!(exact_text_fit) {
        Self::TEXT_FIT
    } else if Self::OVERSCROLLS {
        Self::OVERSCROLL_BEHAVIOR_Y
    } else {
        Self::LAST_SHARED
    };

    // A larger cascade table does not enable an id below its end that no reader links.
    pub(super) fn available(self) -> bool {
        match self {
            Self::OVERSCROLL_BEHAVIOR_Y => Self::OVERSCROLLS,
            Self::TEXT_FIT => cfg!(exact_text_fit),
            Self::TEXT_TRANSFORM => cfg!(exact_text_transform),
            Self::LANGUAGE => TEXT_LANGUAGE,
            #[cfg(exact_theme_modes)]
            Self::MODE => true,
            Self::FONT_VARIANT_CAPS | Self::SYMBOL_VARIANT | Self::ALLOWS_TIGHTENING => {
                cfg!(exact_face_options)
            }
            Self::MAX_TEXT_SIZE => cfg!(exact_text_limit),
            Self::CONTENT_TRANSITION => cfg!(exact_numerals),
            Self::VIEW_THAT_FITS => cfg!(exact_view_that_fits),
            Self::TEXT_DECORATION_COLOR | Self::TEXT_UNDERLINE_OFFSET => {
                cfg!(exact_decoration_ink)
            }
            _ => self.0 >= 0x8000 || (Self::WIDTH.0..=Self::LAST_SHARED.0).contains(&self.0),
        }
    }

    /// The two sides share a value grammar. Only the cascade needs the actual direction.
    pub fn physical(self, direction: Direction) -> Self {
        if !cfg!(exact_inline_sides) {
            return self;
        }
        let (start, left, right) = match self {
            Self::PAD_INLINE_START | Self::PAD_INLINE_END => {
                (Self::PAD_INLINE_START, Self::PAD_LEFT, Self::PAD_RIGHT)
            }
            Self::MARGIN_INLINE_START | Self::MARGIN_INLINE_END => (
                Self::MARGIN_INLINE_START,
                Self::MARGIN_LEFT,
                Self::MARGIN_RIGHT,
            ),
            Self::INSET_INLINE_START | Self::INSET_INLINE_END => {
                (Self::INSET_INLINE_START, Self::LEFT, Self::RIGHT)
            }
            _ => return self,
        };
        if (self == start) == (direction == Direction::Ltr) {
            left
        } else {
            right
        }
    }

    pub fn grid_template(self) -> bool {
        self == Self::GRID_COLUMNS || (cfg!(exact_grid_rows) && self == Self::GRID_ROWS)
    }

    pub fn font_math(self) -> bool {
        matches!(
            self,
            Self::FONT_SIZE | Self::LINE_HEIGHT | Self::LETTER_SPACING
        ) || self.scroll_spacing()
            || self.underline_offset()
    }
    pub fn scroll_spacing(self) -> bool {
        (Self::SCROLL_PADDING[0]..=Self::SCROLL_MARGIN[3]).contains(&self)
    }
    pub fn scroll_margin(self) -> bool {
        (Self::SCROLL_MARGIN[0]..=Self::SCROLL_MARGIN[3]).contains(&self)
    }
    pub fn margin_side(self) -> Option<usize> {
        self.physical(Direction::Ltr).side(Self::MARGIN_TOP)
    }
    fn side(self, first: Self) -> Option<usize> {
        let side = self.0.checked_sub(first.0)?;
        (side < 4).then_some(usize::from(side))
    }
    pub fn limit(self) -> Option<(usize, usize)> {
        match self {
            Self::MIN_WIDTH => Some((0, 0)),
            Self::MIN_HEIGHT => Some((0, 1)),
            Self::MAX_WIDTH => Some((1, 0)),
            Self::MAX_HEIGHT => Some((1, 1)),
            _ => None,
        }
    }
    pub fn border_width_side(self) -> Option<usize> {
        self.side(Self::BORDER_WIDTH_TOP)
    }
    pub fn border_style_side(self) -> Option<usize> {
        self.side(Self::BORDER_STYLE_TOP)
    }

    pub fn padding_side(self) -> Option<usize> {
        self.physical(Direction::Ltr).side(Self::PAD_TOP)
    }
    pub fn custom(token: u16) -> Result<Self, CoreFault> {
        if token >= 0x8000 {
            return Err(MalformedStyle);
        }
        Ok(Self(token | 0x8000))
    }
    pub fn offset(self) -> bool {
        matches!(
            self.physical(Direction::Ltr),
            Self::TOP | Self::RIGHT | Self::BOTTOM | Self::LEFT
        )
    }
    pub(super) fn signed_inset(self) -> bool {
        self.offset() || self.margin_side().is_some() || self.scroll_margin()
    }
    pub(super) fn sizing(self) -> bool {
        self.limit().is_some() || matches!(self, Self::WIDTH | Self::HEIGHT | Self::FLEX_BASIS)
    }
    fn inset_length(self) -> bool {
        self.signed_inset()
            || self.scroll_spacing()
            || self.padding_side().is_some()
            || self.sizing()
    }
    /// Whether this is the distance of an underline, in a product that links one.
    pub fn underline_offset(self) -> bool {
        cfg!(exact_decoration_ink) && self == Self::TEXT_UNDERLINE_OFFSET
    }
    /// Properties whose computed length can depend on the box's resolved font.
    pub fn font_relative_length(self) -> bool {
        self.inset_length()
            || self.underline_offset()
            || matches!(
                self,
                Self::ROW_GAP | Self::COLUMN_GAP | Self::LETTER_SPACING
            )
    }
    /// Whether a font-relative or point length on this property admits `n`.
    pub fn accepts_font_relative(self, n: f32) -> bool {
        (self.font_relative_length()
            || self == Self::LINE_HEIGHT
            || self.border_width_side().is_some())
            && n.is_finite()
            && (n >= 0.
                || self.signed_inset()
                || self == Self::LETTER_SPACING
                || self.underline_offset())
    }
    /// Whether a calculation on this property can hold the live number of a binding.
    pub fn accepts_math_input(self) -> bool {
        self.offset()
            || self.padding_side().is_some()
            || self.margin_side().is_some()
            || self.sizing()
            || self == Self::FONT_SIZE
    }
    pub(super) fn accepts(self, v: StyleValue) -> bool {
        use StyleValue::*;
        if let MathPx(id, bits) = v {
            return self.accepts_math_input() && id != 0 && !f64::from_le_bytes(bits).is_nan();
        }
        if let LengthRamp(id) = v {
            return self.font_relative_length() && named::valid_length(id);
        }
        if let (Self::FONT_SIZE, Points(bits))
        | (Self::FONT_SIZE | Self::SHRINK | Self::FLEX_GROW, Factor(bits)) = (self, v)
        {
            let number = f32::from_bits(bits);
            return number.is_finite() && number >= 0.;
        }
        if let Points(bits) = v {
            return self.border_width_side().is_none()
                && self.accepts_font_relative(f32::from_bits(bits));
        }
        if let Em(bits) = v {
            return self.accepts_font_relative(f32::from_bits(bits));
        }
        if let Inset(inset) = v {
            return inset.edge < 4 && self.inset_length();
        }
        match self.physical(crate::style_ir::Direction::Ltr) {
            Self::FONT_STYLE | Self::FONT_VARIANT_NUMERIC => matches!(v, Keyword(0..=1)),
            Self::FONT_FAMILY => matches!(v, Keyword(_) | Auto),
            Self::LANGUAGE => matches!(v, Language(_)),
            p if p.grid_template() => matches!(v, GridTracks(1..)),
            Self::GRID_COLUMN | Self::GRID_ROW => match v {
                GridPlacement([start, end]) => {
                    let valid = |code: u32| -> bool {
                        match code >> 30 {
                            0 => (code & 0x3fff_ffff) == 0,
                            1 => {
                                let line = (code & 0xffff) as i16;
                                line != 0
                            }
                            2 => {
                                let span = (code & 0xffff) as u16;
                                span != 0
                            }
                            _ => false,
                        }
                    };
                    valid(start) && valid(end)
                }
                _ => false,
            },
            Self::LETTER_SPACING => {
                matches!(v, Math(1..))
                    || matches!(v, Factor(bits) | Rem(bits) if f32::from_bits(bits).is_finite())
            }
            Self::LINE_CLAMP | Self::ORDER => matches!(v, Integer(_)),
            Self::WHITE_SPACE => matches!(v, Keyword(0..=4)),
            Self::TEXT_OVERFLOW => matches!(v, Keyword(0..=2)),
            Self::TEXT_DECORATION => matches!(v, Keyword(0..=3)),
            Self::POINTER_EVENTS => matches!(v, Keyword(0..=1)),
            p if p.scroll_spacing() => {
                matches!(v, Length(_) | Rem(_) | Auto | Calc(_) | Math(1..))
                    || (!p.scroll_margin() && matches!(v, Percent(_)))
            }
            Self::SCROLL_SNAP_TYPE => matches!(v, Keyword(0..=6)),
            Self::SAFE_AREA => match v {
                Keyword(bits) | SafeAdjustment(bits, _) | ControllerAdjustment(bits, _) => {
                    bits < 64
                }
                SafePadding(_) => true,
                _ => false,
            },
            Self::SCROLL_SNAP_STOP => matches!(v, Keyword(0..=1)),
            Self::SCROLL_SNAP_ALIGN => matches!(v, Keyword(0..=15)),
            Self::SCROLLBAR_WIDTH
            | Self::OVERSCROLL_BEHAVIOR_Y
            | Self::OVERFLOW_WRAP
            | Self::HYPHENS => {
                matches!(v, Keyword(0..=2))
            }
            Self::CONTROL_SIZE => matches!(v, Keyword(1..=5)),
            Self::CONTROL_CORNER_STYLE => matches!(v, Keyword(1..=6)),
            Self::BUTTON_STYLE => matches!(v, Keyword(1..=12)),
            #[cfg(exact_view_that_fits)]
            Self::VIEW_THAT_FITS => matches!(v, Keyword(0..=3)),
            #[cfg(exact_numerals)]
            Self::CONTENT_TRANSITION => matches!(v, Keyword(0..=2)),
            Self::TEXT_WRAP_STYLE => matches!(v, Keyword(0..=2)),
            Self::WRITING_MODE | Self::FIELD_SIZING => matches!(v, Keyword(0..=1)),
            Self::TEXT_TRANSFORM | Self::TEXT_BOX_TRIM => matches!(v, Keyword(0..=3)),
            Self::TEXT_BOX_EDGE => matches!(v, Keyword(0..=6)),
            Self::ASPECT_RATIO => match v {
                Auto => true,
                Ratio([w, h]) | AutoRatio([w, h]) => {
                    let (w, h) = (f32::from_bits(w), f32::from_bits(h));
                    w.is_finite() && h.is_finite() && w >= 0.0 && h >= 0.0
                }
                _ => false,
            },
            #[cfg(exact_face_options)]
            Self::FONT_VARIANT_CAPS => matches!(v, Keyword(0..=2)),
            #[cfg(exact_face_options)]
            Self::SYMBOL_VARIANT => matches!(v, Keyword(0..=1)),
            #[cfg(exact_face_options)]
            Self::ALLOWS_TIGHTENING => matches!(v, Keyword(0..=2)),
            #[cfg(exact_text_limit)]
            Self::MAX_TEXT_SIZE => matches!(v, Keyword(n) if typography::body_at(n).is_some()),
            #[cfg(all(exact_decoration_ink, exact_theme_modes))]
            Self::TEXT_DECORATION_COLOR if matches!(v, ModeColor(1.., false)) => true,
            #[cfg(all(
                exact_decoration_ink,
                any(not(exact_core_product), exact_platform_paint)
            ))]
            Self::TEXT_DECORATION_COLOR if matches!(v, PlatformColor(..)) => true,
            #[cfg(exact_decoration_ink)]
            Self::TEXT_DECORATION_COLOR => matches!(v, ColorPair(_)),
            #[cfg(exact_decoration_ink)]
            Self::TEXT_UNDERLINE_OFFSET => {
                matches!(
                    v,
                    Auto | Length(_) | Percent(_) | Calc(_) | Math(1..) | Rem(_)
                )
            }
            #[cfg(exact_text_fit)]
            Self::TEXT_FIT => {
                matches!(v, Factor(n) if f32::from_bits(n) > 0. && f32::from_bits(n) <= 100.)
            }
            #[cfg(exact_theme_modes)]
            Self::MODE => matches!(v, Keyword(_)),
            Self::OPACITY => matches!(
                v,
                Factor(bits) if f32::from_bits(bits).is_finite()
                    && (0.0..=1.0).contains(&f32::from_bits(bits))
            ),
            Self::LINE_HEIGHT => match v {
                #[cfg(exact_font_leading)]
                Keyword(0..=1) => true,
                // Less than zero is the complement of the room between lines.
                Length(_) => true,
                Factor(bits) | Rem(bits) => {
                    f32::from_bits(bits).is_finite() && f32::from_bits(bits) >= 0.
                }
                Auto | Math(1..) => true,
                _ => false,
            },
            Self::PAD_LEFT | Self::PAD_RIGHT if matches!(v, ControllerPadding(0.., 0..)) => true,
            Self::PAD_LEFT | Self::PAD_RIGHT | Self::MARGIN_LEFT | Self::MARGIN_RIGHT
                if matches!(v, ReadableInset(0..)) =>
            {
                true
            }
            Self::MARGIN_TOP | Self::MARGIN_LEFT | Self::MARGIN_RIGHT | Self::PAD_TOP
                if matches!(v, ControllerMargin(0..)) =>
            {
                true
            }
            p if p.inset_length() => match v {
                Auto => p.signed_inset() || p.sizing(),
                Keyword(0..=2) => p.sizing(),
                _ => matches!(v, Length(_) | Percent(_) | Calc(_) | Math(1..) | Rem(_)),
            },
            Self::ROW_GAP | Self::COLUMN_GAP | Self::GAP
                if SYSTEM_SPACING && v == StyleValue::SYSTEM_GAP =>
            {
                true
            }
            Self::GAP | Self::ROW_GAP | Self::COLUMN_GAP | Self::PADDING => {
                matches!(v, Length(_) | Percent(_) | Calc(_) | Math(1..) | Rem(_))
            }
            Self::FONT_SIZE if v.is_text_style() || matches!(v, Math(1..)) => true,
            Self::BORDER | Self::FONT_SIZE => {
                matches!(v, Length(_) | Percent(_) | Calc(_) | Rem(_))
            }
            #[cfg(exact_theme_modes)]
            Self::COLOR if matches!(v, ModeColor(1.., _)) => true,
            #[cfg(any(not(exact_core_product), exact_platform_paint))]
            Self::COLOR if matches!(v, PlatformColor(..)) => true,
            Self::COLOR => matches!(v, Color(_) | ColorPair(_) | ColorRole(1..)),
            Self::DISPLAY => matches!(v, Display(_)),
            Self::FLEX_DIRECTION => matches!(v, FlexDirection(_)),
            // `safe` and `unsafe` positions.
            Self::JUSTIFY | Self::ALIGN_CONTENT
                if cfg!(exact_safe_alignment) && matches!(v, Keyword(17..=21 | 33..=37)) =>
            {
                true
            }
            Self::ALIGN_SELF | Self::JUSTIFY_ITEMS
                if cfg!(exact_safe_alignment) && matches!(v, Keyword(18..=22 | 34..=38)) =>
            {
                true
            }
            Self::JUSTIFY | Self::ALIGN_CONTENT => matches!(v, Keyword(0..=9)),
            p if p.border_width_side().is_some() => {
                matches!(v, Hairline)
                    || matches!(v, Factor(bits) | OverlayWidth(bits) | Rem(bits) if f32::from_bits(bits).is_finite() && f32::from_bits(bits)>=0.)
            }
            p if p.border_style_side().is_some() => matches!(v, Keyword(0..=5)),
            Self::ALIGN_SELF => matches!(v, Keyword(0..=8)),
            Self::JUSTIFY_ITEMS => matches!(v, Keyword(1..=8)),
            Self::OVERFLOW_X | Self::OVERFLOW_Y => matches!(v, Keyword(0..=4)),
            Self::WRAP => matches!(v, Keyword(0..=2)),
            Self::ALIGN => matches!(v, Align(_)),
            Self::DIRECTION => matches!(v, Direction(_)),
            Self::WEIGHT => matches!(v, Keyword(1..=1000) | HeadingWeight),
            Self::TEXT_ALIGN => matches!(v, Keyword(1..=6)),
            Self::APPEARANCE => matches!(v, Keyword(1..=2)),
            Self::POSITION => matches!(v, Keyword(0..=4)),
            Self::FIXED_CONTAINER => matches!(v, Keyword(1)),
            Self::BOX_SIZING | Self::SHORTHAND => matches!(v, Keyword(0 | 1)),
            Self(id) => id >= 0x8000,
        }
    }
}

impl StylePropId {
    pub(super) fn validate_operand(self, operand: StyleOperand) -> Result<(), CoreFault> {
        if !self.available() {
            return Err(MalformedStyle);
        }
        let value = match operand {
            StyleOperand::Implied(StyleValue::UNSET_ALIGNMENT) if self == Self::TEXT_ALIGN => None,
            StyleOperand::Value(v) | StyleOperand::Implied(v) => Some(v),
            StyleOperand::Var { token, fallback } => {
                StylePropId::custom(token)?;
                fallback
            }
        };
        if value.is_some_and(|v| !self.accepts(v)) {
            return Err(MalformedStyle);
        }
        Ok(())
    }
}
