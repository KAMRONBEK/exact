//! The text facts a box hands to its scene rows: which properties are present, and who wrote them.
use super::{
    named, range, Direction, MalformedStyle, StylePropId, StyleValue, TextFace, INHERITS_COLOR,
};
use crate::CoreFault;

/// Inherited presence and values used by the scene’s font and paragraph rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextPresentation {
    pub face: TextFace,
    pub(super) presence: u8,
    pub start: named::FontStart,
    pub(crate) precise_size: u32,
    /// The alignment a box computes, authored or not.
    pub alignment: u8,
    pub weight: u16,
}
const _: () = assert!(core::mem::size_of::<TextPresentation>() == 20);
impl TextPresentation {
    /// Take a declared `line-height`.
    pub(super) fn set_leading(&mut self, v: StyleValue) -> Result<(), CoreFault> {
        use named::LeadingKind::{self, Fallback, FallbackGap, Gap, Shorthand};
        (self.start.leading_kind, self.start.leading) = match v {
            // Room between the lines that the text has without it. A declared height gives way.
            StyleValue::Length(n) if n < 0 => {
                let multiplier = match self.start.leading_kind {
                    Fallback | Shorthand => {
                        named::multiplier_bits(f32::from_bits(self.start.leading))
                    }
                    FallbackGap | Gap => self.start.leading & 0xffff_0000,
                    _ => 0,
                };
                let loose = matches!(self.start.leading_kind, Fallback | FallbackGap);
                (
                    if loose { FallbackGap } else { Gap },
                    multiplier | !n as u32,
                )
            }
            StyleValue::Length(n) => (LeadingKind::Points, (n as f32 / 64.).to_bits()),
            StyleValue::Points(n) => (LeadingKind::Points, n),
            StyleValue::Factor(n) => (LeadingKind::Number, n),
            StyleValue::Auto => (LeadingKind::Normal, 0),
            #[cfg(exact_font_leading)]
            StyleValue::Keyword(i) => (LeadingKind::Font, u32::from(i)),
            _ => return Err(MalformedStyle),
        };
        Ok(())
    }

    pub fn font(self) -> bool {
        self.presence & 1 != 0
    }
    pub fn colour(self) -> bool {
        self.presence & 2 != 0
    }
    pub fn ink(self, light: u32, dark: u32) -> [u32; 2] {
        if self.role_ink() {
            [0; 2]
        } else if self.paired_ink() {
            [light, dark]
        } else {
            [light; 2]
        }
    }
    pub fn role_ink(self) -> bool {
        self.presence & 16 != 0
    }
    pub fn paired_ink(self) -> bool {
        self.presence & 32 != 0
    }
    /// The same text in a light and dark colour that a host found for its role.
    pub fn with_pair(mut self) -> Self {
        self.presence = self.presence & !16 | 32;
        self
    }
    pub(crate) fn ink_flags(self) -> u8 {
        (self.presence & (16 | 32)) >> 1
    }
    pub fn directed(self) -> bool {
        self.presence & 4 != 0
    }
    pub fn own_weight(self) -> bool {
        self.presence & 8 != 0
    }
    // Ownership can change without changing the inherited alignment value.
    // This bit stays local to layout. The wire uses bit 7 for the font face.
    const OWN_ALIGNMENT: u8 = (cfg!(all(
        exact_native,
        any(not(exact_core_product), exact_leading_titles)
    )) as u8)
        << 7;
    pub fn own_alignment(self) -> bool {
        self.presence & Self::OWN_ALIGNMENT != 0
    }
    pub fn aligned(self) -> bool {
        self.presence & 64 != 0
    }
    /// The nearest declaration decides each text property, even when implied.
    /// At a native control, inheritance stops for colour, size, weight,
    /// alignment, leading and face so the platform supplies omitted values.
    pub(super) fn author(
        &mut self,
        implied: u64,
        written: u64,
        kind: crate::layout_seam::LayoutKind,
        appearance: u8,
        at_body: bool,
        inherits: &mut u16,
    ) {
        use crate::layout_seam::LayoutKind as K;
        use StylePropId as P;
        /// The keyword of `appearance: none`.
        const PLAIN: u8 = 2;
        let control = match kind {
            K::Button => true,
            K::Field | K::TextArea => appearance != PLAIN,
            _ => false,
        };
        let bit = |p: StylePropId| 1u64 << (p.0 - 1);
        let stopped = |p: StylePropId| control && written & bit(p) == 0;
        let unauthored = |p: StylePropId| implied & bit(p) != 0 || stopped(p);
        // A label paints the resolved colour, including a grouped header's
        // default. Only a native control needs to supply its own ink.
        if stopped(P::COLOR) {
            self.presence &= !(2 | 16 | 32);
            *inherits &= !INHERITS_COLOR;
        }
        // A host draws a text without a size row at its body size. Any other
        // implied size is sent, or the text would wrap at another size than
        // the one it is measured at.
        if stopped(P::FONT_SIZE) || (at_body && implied & bit(P::FONT_SIZE) != 0) {
            self.presence &= !1;
        }
        if unauthored(P::WEIGHT) {
            self.weight = 0;
        }
        if stopped(P::WEIGHT) {
            self.start.weight = 0;
            self.start.set_weight_said(false);
            *inherits &= !32;
        }
        if written & bit(P::WEIGHT) == 0 {
            self.presence &= !8;
        }
        let align = bit(P::TEXT_ALIGN);
        self.presence = (self.presence & !Self::OWN_ALIGNMENT)
            | (u8::from(written & align != 0) * Self::OWN_ALIGNMENT);
        // A painted button keeps its implied centre even when href makes it a link.
        let button = kind == K::ButtonBox || (kind == K::Link && self.alignment == 2);
        if written & align != 0 || (button && implied & align != 0) {
            self.presence |= 64;
        } else if unauthored(P::TEXT_ALIGN) {
            self.presence &= !64;
        }
        if stopped(P::TEXT_ALIGN) {
            self.alignment = 0;
            *inherits &= !16;
        }
        if stopped(P::LINE_HEIGHT) {
            self.start.leading = 0;
            self.start.leading_kind = named::LeadingKind::Fallback;
            *inherits &= !64;
        }
        if stopped(P::FONT_STYLE) {
            self.face.slant = 0;
            *inherits &= !(1 << 7);
        }
        if stopped(P::FONT_VARIANT_NUMERIC) {
            self.face.numeric &= !1;
            *inherits &= !(1 << 8);
        }
        if stopped(P::FONT_FAMILY) {
            self.face.family = 0;
            *inherits &= !(1 << 9);
        }
    }
    pub fn size(self, fixed: i32) -> f32 {
        range::points(fixed, self.precise_size)
    }
    /// This text drawn at another size, which the row then states in layout units.
    #[cfg(exact_text_fit)]
    pub(crate) fn resized(mut self) -> Self {
        self.presence |= 1;
        self.precise_size = 0;
        self
    }
    pub fn scene_weight(self, heading: bool) -> u16 {
        if heading {
            0
        } else if self.weight != 0 {
            self.weight
        } else if self.start.weight != 0 && self.start.weight != 400 {
            self.start.weight
        } else {
            0
        }
    }
    /// Resolve the scene's alignment against the text direction.
    pub fn alignment(self, direction: Direction) -> u32 {
        if !self.aligned() && !self.directed() {
            return 0;
        }
        match (self.alignment, direction) {
            (0 | 5, Direction::Ltr) if self.directed() => 1,
            (0 | 5, Direction::Rtl) if self.directed() => 3,
            (6, Direction::Ltr) => 3,
            (6, Direction::Rtl) => 1,
            (code, _) => u32::from(code),
        }
    }
    pub(crate) fn flags(self) -> u8 {
        (self.presence & !(16 | 32 | Self::OWN_ALIGNMENT))
            | u8::from(self.start != Default::default()) << 4
            | u8::from(self.precise_size != 0) << 5
            | u8::from(self.face != TextFace::default() || self.ink_flags() != 0) << 7
    }
}
