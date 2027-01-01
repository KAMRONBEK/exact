//! The modes a session shows its design in. A box inherits its mode as it inherits its
//! direction, from the window's at the root, so a text colour names its token until the box
//! that paints it is styled.
use super::{ComputedStyle, CoreFault, MalformedStyle, StylePropId, StyleValue, INHERITS_MODE};
use alloc::{boxed::Box, vec::Vec};

/// One mode packs a value of each axis into its own bits of a byte. The defaults are zero.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// The mode of a box with no parent.
    pub window: u8,
    /// How many bits the axes take.
    pub bits: u32,
    /// Each colour token's value in each mode.
    pub inks: Box<[StyleValue]>,
    /// The bits of each dial's value, in the plan's order.
    #[cfg(exact_dials)]
    pub dials: Box<[u64]>,
    /// The dials that each colour token follows in some mode.
    #[cfg(exact_dials)]
    pub dialled: Box<[u8]>,
}

impl Modes {
    /// `inks` holds `1 << bits` values for each token.
    pub fn new(window: u8, bits: u32, inks: Vec<StyleValue>) -> Self {
        Self {
            window,
            bits,
            inks: inks.into(),
            #[cfg(exact_dials)]
            dials: Box::default(),
            #[cfg(exact_dials)]
            dialled: Box::default(),
        }
    }

    /// The value of a text colour that names its token, in `mode`.
    pub fn ink(&self, token: u16, mode: u8) -> Option<StyleValue> {
        let row = usize::from(token.checked_sub(1)?) << self.bits;
        self.inks.get(row + usize::from(mode)).copied()
    }

    /// The dials that a text of the one-based `token` follows. No token is zero.
    #[cfg(exact_dials)]
    pub(crate) fn dialled(&self, token: u16) -> u8 {
        let row = token.checked_sub(1).map(usize::from);
        row.and_then(|row| self.dialled.get(row))
            .map_or(0, |dials| *dials)
    }

    /// What a box declares to show its subtree in `mode` on the axes of `mask`.
    pub fn pin(mask: u8, mode: u8) -> StyleValue {
        StyleValue::Keyword(u16::from_le_bytes([mode & mask, mask]))
    }

    /// Give a box computed under `parent` its mode, and its text the colour of that mode.
    pub(crate) fn resolve(
        &self,
        style: &mut ComputedStyle,
        parent: Option<&ComputedStyle>,
    ) -> Result<(), CoreFault> {
        style.mode = parent.map_or(self.window, |p| p.mode);
        if let Some(StyleValue::Keyword(pin)) = style.extension(StylePropId::MODE) {
            let [mode, mask] = pin.to_le_bytes();
            style.mode = style.mode & !mask | mode;
        }
        let token = style.ink;
        if token != 0 {
            let value = self.ink(token, style.mode).ok_or(MalformedStyle)?;
            let (inherits, own) = (style.inherits, style.text.presence & 2);
            style.apply(StylePropId::COLOR, value, 0.)?;
            style.ink = token;
            style.inherits = inherits;
            style.text.presence = (style.text.presence & !2) | own;
        }
        // A box inside takes the colour of the line, not its token, so it keeps this mode's.
        #[cfg(exact_decoration_ink)]
        for line in super::typography::LINE_INKS {
            if let Some(StyleValue::ModeColor(token, _)) = style.extension(line) {
                let ink = match self.ink(token, style.mode) {
                    Some(StyleValue::Color(ink)) => [ink; 2],
                    Some(StyleValue::ColorPair(ink)) => ink,
                    #[cfg(any(not(exact_core_product), exact_platform_paint))]
                    Some(value @ StyleValue::PlatformColor(..)) => {
                        style.set_extension(line, value)?;
                        continue;
                    }
                    _ => return Err(MalformedStyle),
                };
                style.set_extension(line, StyleValue::ColorPair(ink))?;
            }
        }
        Ok(())
    }
}

impl ComputedStyle {
    /// The token that the box names for the colour of its lines, or zero.
    #[cfg(exact_dials)]
    pub(crate) fn line_token(&self) -> u16 {
        #[cfg(exact_decoration_ink)]
        if let Some(StyleValue::ModeColor(token, _)) =
            self.extension(StylePropId::TEXT_DECORATION_COLOR)
        {
            return token;
        }
        0
    }

    pub(super) fn mode_changes(&self, other: &Self) -> u16 {
        u16::from(self.mode != other.mode) * INHERITS_MODE
            | u16::from(self.ink != other.ink) * super::INHERITS_COLOR
    }
}
