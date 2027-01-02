//! The values a style declaration can hold.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalcExpr {
    pub length: i32,
    pub basis_points: i32,
}
impl CalcExpr {
    /// Lengths use 1/64 px and 10,000 basis points equal 100%.
    pub fn evaluate(self, basis: i32) -> Result<i32, CoreFault> {
        i32::try_from(self.wide(basis)).map_err(|_| CoreFault::IntegerOverflow)
    }
    /// The value before it is held to 32 bits: no length and share overflow 64.
    fn wide(self, basis: i32) -> i64 {
        i64::from(self.length) + i64::from(basis) * i64::from(self.basis_points) / 10_000
    }
}
pub(super) fn font_share(points: f32, basis_points: i32) -> f64 {
    f64::from(points) * f64::from(basis_points) / 10_000.
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Flex,
    None,
    Grid,
    #[cfg(exact_inline_flex)]
    InlineFlex,
}

impl Display {
    /// The inner formatting context, independent of placement in a line.
    pub fn blockified(self) -> Self {
        match self {
            #[cfg(exact_inline_flex)]
            Self::InlineFlex => Self::Flex,
            other => other,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    FlexStart,
    FlexEnd,
    Baseline,
    SafeCenter,
    SafeEnd,
    SafeFlexStart,
    SafeFlexEnd,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Ltr,
    Rtl,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsetLength {
    pub adjustment: i32,
    pub edge: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleValue {
    Length(i32),
    /// A grouped list’s first-section or card margin with the column’s unmounted fallback.
    ControllerMargin(i32),
    /// Outer margin fallback and inner text inset in layout units.
    ControllerPadding(i32, i32),
    /// The least inset of a row, which the readable margin of its list can widen.
    ReadableInset(i32),
    Percent(i32),
    Auto,
    Color(u32),
    /// One plus the generated host colour-role ordinal.
    ColorRole(u8),
    /// The plan string that names the platform colour, beside its fallback.
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    PlatformColor(u16, [u32; 2]),
    ColorPair([u32; 2]),
    Display(Display),
    FlexDirection(FlexDirection),
    Align(Align),
    Direction(Direction),
    Calc(CalcExpr),
    Keyword(u16),
    SafePadding([u16; 4]),
    /// Incoming edge waivers and a signed adjustment passed to children.
    SafeAdjustment(u16, [i16; 4]),
    ControllerAdjustment(u16, [i16; 4]),
    Factor(u32),
    NamedFont(u16),
    /// A named size capped in points (positive, finite f32 bits).
    CappedFont(u16, u32),
    /// A reference text style and the positive, finite base size in points.
    ScaledFont(u16, u32),
    HeadingWeight,
    /// One physical pixel in the host display grid (LLP 1115.000 D10.3).
    Hairline,
    /// A separator painted inside the box without taking space from its children.
    OverlayWidth(u32),
    /// A template in the session layout driver’s selected table.
    GridTracks(u32),
    Integer(u32),
    Inset(InsetLength),
    Em(u32),
    Points(u32),
    Ratio([u32; 2]),
    AutoRatio([u32; 2]),
    /// A host-interned CSS math or environment expression (`min()`, `max()`, `clamp()`, `env()`).
    Math(u32),
    /// A linked calculation with one px input, which can be infinite (little-endian f64).
    MathPx(u16, [u8; 8]),
    /// Root-font-relative length (`rem`), stored as `f32` bits.
    Rem(u32),
    /// Index into the schema's lengths at each body size.
    LengthRamp(u8),
    /// Packed numeric CSS grid placement `[start, end]`: top 2 bits tag (`0=Auto, 1=Line(i16), 2=Span(u16)`).
    GridPlacement([u32; 2]),
    Language(super::Language),
    /// A colour token that a mode changes, as its one-based row in the theme. The flag marks
    /// a token that is a platform role in some mode.
    #[cfg(exact_theme_modes)]
    ModeColor(u16, bool),
}
impl StyleValue {
    /// Whether the value names a text style of the kernel's table, with a positive, finite
    /// size where it gives one. Only [`named`](super::named) reads which size that is.
    pub fn is_text_style(self) -> bool {
        let sized = |bits| {
            let n = f32::from_bits(bits);
            n.is_finite() && n > 0.
        };
        match self {
            Self::NamedFont(id) => super::named::valid(id),
            Self::CappedFont(id, bits) | Self::ScaledFont(id, bits) => {
                super::named::valid(id) && sized(bits)
            }
            _ => false,
        }
    }

    /// An implied declaration that wins the cascade without supplying an alignment.
    pub const UNSET_ALIGNMENT: Self = Self::Keyword(0);

    /// `-exact-system` on a gap.
    pub const SYSTEM_GAP: Self = Self::Keyword(1);

    /// A pixel length, on the layout grid or between its lines.
    pub fn is_pixels(self) -> bool {
        matches!(self, Self::Length(_) | Self::Points(_))
    }

    pub fn math_input(self) -> Option<(u32, f64)> {
        match self {
            Self::Math(id) => Some((id, 0.)),
            Self::MathPx(id, bits) => Some((u32::from(id), f64::from_le_bytes(bits))),
            _ => None,
        }
    }

    pub fn length(self, basis: i32) -> Result<Option<i32>, CoreFault> {
        match self {
            Self::Auto => Ok(None),
            Self::Length(x) => Ok(Some(x)),
            Self::Points(bits) => {
                let n = f32::from_bits(bits);
                let units = crate::layout_seam::point_units(n.abs())?;
                Ok(Some(if n.is_sign_negative() { -units } else { units }))
            }
            Self::Percent(p) => CalcExpr {
                length: 0,
                basis_points: p,
            }
            .evaluate(basis)
            .map(Some),
            Self::Calc(c) => c.evaluate(basis).map(Some),
            _ => Err(MalformedStyle),
        }
    }
}
