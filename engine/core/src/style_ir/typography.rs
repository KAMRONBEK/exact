use super::{range, BodyFont, ComputedStyle, StylePropId as P, StyleValue as V};
use crate::CoreFault;

impl Default for BodyFont {
    fn default() -> Self {
        Self::plain(range::Ranged {
            units: 16 * 64,
            precise: 0,
        })
    }
}
impl BodyFont {
    fn plain(size: range::Ranged) -> Self {
        Self {
            size,
            #[cfg(any(test, exact_material_type))]
            material: None,
        }
    }
    /// A positive size in points: `None` at zero and the range's refusal outside it.
    pub fn at(points: f32) -> Result<Option<Self>, CoreFault> {
        let size = range::font_size(f64::from(points))?;
        Ok((points > 0.).then_some(Self::plain(size)))
    }
    /// A positive size inside the range.
    pub fn from_points(points: f32) -> Option<Self> {
        Self::at(points).ok().flatten()
    }
    // Sizes are positive. Keep the source in the unused sign bit so switching
    // between equal host and app sizes still invalidates native control fonts.
    #[cfg(exact_host_appkit)]
    pub fn from_app(mut self) -> Self {
        self.size.precise |= 1 << 31;
        self
    }
    #[cfg(exact_host_appkit)]
    pub fn app_selected(self) -> bool {
        self.size.precise >> 31 != 0
    }
    pub(super) fn precise(self) -> u32 {
        if cfg!(exact_host_appkit) {
            self.size.precise & 0x7fff_ffff
        } else {
            self.size.precise
        }
    }
    pub fn points(self) -> f32 {
        range::points(self.size.units, self.precise())
    }
    /// This body, no larger than the platform's body at a text size category. Zero sets no limit.
    pub fn limited(self, category: u16) -> Self {
        #[cfg(exact_text_limit)]
        if let Some(most) = category
            .checked_sub(1)
            .and_then(|_| Self::from_points(body_at(category)?))
            .filter(|most| most.points() < self.points())
        {
            return Self {
                size: most.size,
                ..self
            };
        }
        let _ = category;
        self
    }
}

// The kernel's body sizes, one for each text size category.
include!(concat!(env!("OUT_DIR"), "/bodies.rs"));

/// The body size of the text size category at `index`.
#[cfg(exact_text_limit)]
pub(super) fn body_at(index: u16) -> Option<f32> {
    BODIES.get(usize::from(index)).copied()
}

/// Apply CSS `text-transform` (`0=none, 1=uppercase, 2=lowercase, 3=capitalize`) to `text`
/// (LLP 1064 D5). Zero allocation when `transform == 0`.
pub fn apply_text_transform(text: &str, transform: u8) -> alloc::borrow::Cow<'_, str> {
    use alloc::{borrow::Cow, string::String};
    if !cfg!(exact_text_transform) {
        return Cow::Borrowed(text);
    }
    match transform {
        1 => Cow::Owned(text.to_uppercase()),
        2 => Cow::Owned(text.to_lowercase()),
        3 => {
            let mut out = String::with_capacity(text.len());
            let mut at_word = true;
            let (mut chars, mut prev) = (text.chars().peekable(), '\0');
            while let Some(ch) = chars.next() {
                // A word goes on through `_` and its kin (UAX #29 WB13a, WB13b), and
                // across an apostrophe or middle dot between two letters (WB6, WB7).
                // Browsers also end a word at Han, kana and Hangul.
                let cjk = matches!(prev, '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
                let extend = matches!(ch, '_' | '\u{202f}' | '\u{203f}' | '\u{2040}' | '\u{2054}')
                    || matches!(
                        ch,
                        '\u{fe33}' | '\u{fe34}' | '\u{fe4d}'..='\u{fe4f}' | '\u{ff3f}'
                    );
                let mid = matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{2024}' | '\u{fe52}')
                    || matches!(
                        ch,
                        '\u{ff07}' | '\u{b7}' | '\u{387}' | '\u{55f}' | '\u{5f4}'
                    )
                    || matches!(ch, '\u{2027}' | '\u{fe13}' | '\u{55a}' | '\u{5f3}');
                let joins = extend
                    || mid
                        && prev.is_alphabetic()
                        && !cjk
                        && chars.peek().is_some_and(|c| c.is_alphabetic());
                prev = ch;
                if joins {
                    out.push(ch);
                } else if ch.is_alphanumeric() {
                    if at_word {
                        for up in ch.to_uppercase() {
                            out.push(up);
                        }
                        at_word = false;
                    } else {
                        out.push(ch);
                    }
                } else {
                    out.push(ch);
                    at_word = true;
                }
            }
            Cow::Owned(out)
        }
        _ => Cow::Borrowed(text),
    }
}

#[cfg(any(exact_typography, exact_decoration_ink))]
const ANCESTOR_DECORATION: P = P(0x7ffc);
/// In `ANCESTOR_DECORATION`: a box around this one underlines text, but not the text in this one.
#[cfg(any(exact_typography, exact_decoration_ink))]
const OUT_OF_UNDERLINE: u8 = 4;
/// The colours of the underline and the line through a text, each from the box that draws the line.
#[cfg(exact_decoration_ink)]
pub(super) const LINE_INKS: [P; 2] = [P(0x7ffa), P(0x7ffb)];
/// How far below the baseline the underline is, in points, from the box that draws it.
#[cfg(exact_decoration_ink)]
const LINE_OFFSET: P = P(0x7ff9);

/// Resolved rows for native text measurement and presentation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypographyRows {
    pub spacing: u32,
    pub clamp: u32,
    pub whitespace: u8,
    pub overflow: u8,
    pub decoration: u8,
    pub overflow_wrap: u8,
    /// `0` = unset (`manual`), otherwise `1 + Hyphens` wire ordinal (`1=none, 2=manual, 3=auto`).
    pub hyphens: u8,
    /// `0` = `auto`, `1` = `balance`, `2` = `pretty` (CSS Text 4 `text-wrap-style`).
    pub text_wrap_style: u8,
    /// Two trim bits, three edge bits, vertical writing and two numeric transition bits.
    pub text_box: u8,
    /// `0` = `none`, `1` = `uppercase`, `2` = `lowercase`, `3` = `capitalize`.
    pub text_transform: u8,
    /// Counts the changes of [`ComputedStyle::line_inks`] and [`ComputedStyle::underline_offset`],
    /// outside the layout wire format.
    #[cfg(exact_decoration_ink)]
    pub line_inks: u8,
    pub language: super::Language,
}

impl TypographyRows {
    pub fn text_box_trim(&self) -> u8 {
        self.text_box & 3
    }

    pub fn text_box_edge(&self) -> u8 {
        (self.text_box >> 2) & 7
    }

    pub fn writing_mode(&self) -> u8 {
        (self.text_box >> 5) & 1
    }

    #[cfg(exact_numerals)]
    pub fn content_transition(&self) -> u8 {
        self.text_box >> 6
    }
}

const FIRST_TYPOGRAPHY: u16 = P::LETTER_SPACING.0 | 0x8000;

impl ComputedStyle {
    pub fn typography(&self) -> TypographyRows {
        let mut rows = self.measurement_typography().unwrap_or_default();
        rows.decoration = self.text_decoration_line();
        #[cfg(exact_numerals)]
        if let Some(V::Keyword(mode)) = self.extension(P::CONTENT_TRANSITION) {
            rows.text_box |= (mode as u8) << 6;
        }
        rows
    }

    /// Terminal-order white-space code (`0=normal, 1=nowrap, 2=pre, 3=pre-wrap, 4=pre-line`).
    pub fn white_space(&self) -> u8 {
        match self.text_keyword(P::WHITE_SPACE) {
            2 => 1,
            4 => 2,
            1 => 3,
            3 => 4,
            _ => 0,
        }
    }

    pub fn text_overflow(&self) -> u8 {
        self.text_keyword(P::TEXT_OVERFLOW)
    }

    pub fn text_decoration_line(&self) -> u8 {
        self.text_keyword(P::TEXT_DECORATION)
    }

    pub fn text_transform(&self) -> u8 {
        self.text_keyword(P::TEXT_TRANSFORM)
    }

    fn text_keyword(&self, property: P) -> u8 {
        match self.extension(property) {
            Some(V::Keyword(k)) => k as u8,
            _ => 0,
        }
    }

    pub fn opacity(&self) -> f32 {
        f32::from(self.opacity_u8) / 255.0
    }

    fn may_have_typography(&self) -> bool {
        self.tokens
            .last()
            .is_some_and(|(id, _)| *id >= FIRST_TYPOGRAPHY)
    }

    pub fn measurement_typography(&self) -> Option<TypographyRows> {
        if !self.may_have_typography() {
            return None;
        }
        let start = self
            .tokens
            .partition_point(|(id, _)| *id < FIRST_TYPOGRAPHY);
        let mut rows = TypographyRows::default();
        for &(id, value) in &self.tokens[start..] {
            match (P(id & 0x7fff), value) {
                (P::LETTER_SPACING, Some(V::Factor(n))) => rows.spacing = n,
                (P::LINE_CLAMP, Some(V::Integer(n))) => rows.clamp = n,
                (P::WHITE_SPACE, Some(V::Keyword(n))) => rows.whitespace = n as u8,
                (P::TEXT_OVERFLOW, Some(V::Keyword(n))) => rows.overflow = n as u8,
                (P::OVERFLOW_WRAP, Some(V::Keyword(n))) => rows.overflow_wrap = n as u8,
                (P::HYPHENS, Some(V::Keyword(n))) => rows.hyphens = n as u8 + 1,
                (P::TEXT_WRAP_STYLE, Some(V::Keyword(n))) => rows.text_wrap_style = n as u8,
                (P::WRITING_MODE, Some(V::Keyword(n))) => rows.text_box |= (n as u8) << 5,
                (P::TEXT_BOX_TRIM, Some(V::Keyword(n))) => rows.text_box |= n as u8,
                (P::TEXT_BOX_EDGE, Some(V::Keyword(n))) => rows.text_box |= (n as u8) << 2,
                (P::TEXT_TRANSFORM, Some(V::Keyword(n))) => rows.text_transform = n as u8,
                (P::LANGUAGE, Some(V::Language(n))) => rows.language = n,
                _ => continue,
            }
        }
        (rows != TypographyRows::default()).then_some(rows)
    }

    /// The largest text size category in force on the box, or zero.
    pub fn text_limit(&self) -> u16 {
        match self.extension(P::MAX_TEXT_SIZE) {
            Some(V::Keyword(category)) if cfg!(exact_text_limit) => category,
            _ => 0,
        }
    }

    /// The body size that the box's text size category allows.
    #[cfg(exact_text_limit)]
    pub fn most_body(&self) -> f32 {
        match self.text_limit() {
            0 => f32::INFINITY,
            category => body_at(category).unwrap_or(f32::INFINITY),
        }
    }

    /// The smallest percentage of its font size that this text shrinks to (`text-fit`), where it
    /// shrinks at all.
    pub fn text_fit(&self) -> Option<f32> {
        match self.extension(P::TEXT_FIT) {
            Some(V::Factor(limit)) if cfg!(exact_text_fit) => {
                Some(f32::from_bits(limit)).filter(|limit| *limit < 100.)
            }
            _ => None,
        }
    }

    /// The positive minimum height in layout units and whether it includes the edges.
    /// Only layout knows the containing width for percentage padding.
    pub fn text_fit_minimum(&self) -> Option<(i32, bool)> {
        let minimum = self.limits[0][1];
        if self.height != V::Auto || !minimum.is_pixels() || self.white_space() == 1 {
            return None;
        }
        let height = minimum.length(0).ok()??;
        (height > 0).then_some((height, self.border_box))
    }

    /// Whether both styles measure a text of the same font alike.
    pub fn measures_text_as(&self, other: &Self) -> bool {
        self.measurement_typography() == other.measurement_typography()
            && self.text_fit() == other.text_fit()
            // Two line heights that agree at the authored size can differ at a smaller one.
            && (self.text_fit().is_none()
                || self.text.start == other.text.start && self.text_fit_minimum() == other.text_fit_minimum())
    }

    /// The lines of this box and of those around it.
    pub fn effective_decoration(&self) -> u8 {
        #[cfg(any(exact_typography, exact_decoration_ink))]
        return self.text_decoration_line() | self.text_keyword(ANCESTOR_DECORATION) & 3;
        #[cfg(not(any(exact_typography, exact_decoration_ink)))]
        self.text_decoration_line()
    }

    /// Two platform names can have the same fallback pair.
    #[cfg(exact_decoration_ink)]
    pub(crate) fn line_ink_changed(&self, old: &Self) -> bool {
        LINE_INKS
            .into_iter()
            .chain([LINE_OFFSET])
            .any(|key| self.extension(key) != old.extension(key))
            || self.underline_start() != old.underline_start()
    }

    /// What the underline of this box does in a box that underlines text too: 1 if it lies over that
    /// underline, and 2 if this box is out of the flow and shows its own alone.
    pub fn underline_start(&self) -> u8 {
        #[cfg(exact_decoration_ink)]
        if self.text_decoration_line() & 1 != 0 {
            let around = self.text_keyword(ANCESTOR_DECORATION);
            return around & 1 | (around & OUT_OF_UNDERLINE) >> 1;
        }
        0
    }

    /// The box whose lines this one continues. A box out of the flow continues none (CSS Text
    /// Decoration 3 §2).
    #[cfg(any(exact_typography, exact_decoration_ink))]
    fn decorating<'a>(&self, parent: Option<&'a Self>) -> Option<&'a Self> {
        parent.filter(|_| !matches!(self.position, 2 | 4))
    }

    /// The light and dark colour of the underline and of the line through the text, where the box
    /// that draws the line sets one. The others have the colour of the letters.
    pub fn line_inks(&self) -> [Option<[u32; 2]>; 2] {
        #[cfg(exact_decoration_ink)]
        return LINE_INKS.map(|line| match self.extension(line) {
            Some(V::ColorPair(ink)) => Some(ink),
            #[cfg(any(not(exact_core_product), exact_platform_paint))]
            Some(V::PlatformColor(_, ink)) => Some(ink),
            _ => None,
        });
        #[cfg(not(exact_decoration_ink))]
        [None; 2]
    }

    /// Platform names follow the declaring box just as the fallback pairs do.
    #[cfg(exact_platform_paint)]
    pub fn platform_lines(&self) -> [Option<u16>; 2] {
        #[cfg(exact_decoration_ink)]
        return LINE_INKS.map(|line| match self.extension(line) {
            Some(V::PlatformColor(key, _)) => Some(key),
            _ => None,
        });
        #[cfg(not(exact_decoration_ink))]
        [None; 2]
    }

    /// How far the top of the underline is below the baseline, in points, where the box that draws
    /// the line sets it. The font decides otherwise.
    pub fn underline_offset(&self) -> Option<f32> {
        #[cfg(exact_decoration_ink)]
        if let Some(V::Points(offset)) = self.extension(LINE_OFFSET) {
            return Some(f32::from_bits(offset));
        }
        None
    }

    /// The offset that the box gives an underline of its own. A percentage is of its font size.
    #[cfg(exact_decoration_ink)]
    fn own_offset(
        &mut self,
        resolve: impl Fn((u32, f64), f32) -> Option<crate::layout_seam::FontCalculation>,
    ) -> Result<Option<V>, CoreFault> {
        let size = self.text.size(self.font_size);
        let share =
            |basis_points: i32| (f64::from(size) * f64::from(basis_points) / 10_000.) as f32;
        let points = match self.extension(P::TEXT_UNDERLINE_OFFSET) {
            Some(V::Length(units)) => super::range::points(units, 0),
            Some(V::Points(bits)) => f32::from_bits(bits),
            Some(V::Percent(share_of_font)) => share(share_of_font),
            Some(V::Calc(sum)) => super::range::points(sum.length, 0) + share(sum.basis_points),
            Some(value) if let Some(calculation) = value.math_input() => {
                let used = resolve(calculation, size).ok_or(super::MalformedStyle)?;
                let read = match self.extension(super::INSETS_READ) {
                    Some(V::Keyword(read)) => read,
                    _ => 0,
                };
                let read = read | u16::from(used.readers());
                if read != 0 {
                    self.set_extension(super::INSETS_READ, V::Keyword(read))?;
                }
                used.points
            }
            _ => return Ok(None),
        };
        Ok(Some(V::Points(points.to_bits())))
    }

    /// The looks of the lines on this box, its own and those of the boxes around it.
    #[cfg(exact_decoration_ink)]
    pub(super) fn resolve_line_inks(
        &mut self,
        parent: Option<&Self>,
        resolve: impl Fn((u32, f64), f32) -> Option<crate::layout_seam::FontCalculation>,
    ) -> Result<(), CoreFault> {
        let own = self.text_decoration_line();
        let parent = self.decorating(parent);
        for (i, line) in LINE_INKS.into_iter().enumerate() {
            let ink = if own & (1 << i) != 0 {
                self.extension(P::TEXT_DECORATION_COLOR)
            } else {
                parent.and_then(|p| p.extension(line))
            };
            if let Some(ink) = ink {
                self.set_extension(line, ink)?;
            }
        }
        let offset = if own & 1 != 0 {
            self.own_offset(resolve)?
        } else {
            parent.and_then(|p| p.extension(LINE_OFFSET))
        };
        if let Some(offset) = offset {
            self.set_extension(LINE_OFFSET, offset)?;
        }
        Ok(())
    }

    pub(super) fn typography_changes(&self, other: &Self) -> bool {
        if !self.may_have_typography() && !other.may_have_typography() {
            return false;
        }
        #[cfg(any(exact_typography, exact_decoration_ink))]
        if self.effective_decoration() != other.effective_decoration()
            || self.underline_start() != other.underline_start()
        {
            return true;
        }
        [
            P::LETTER_SPACING,
            P::WHITE_SPACE,
            P::OVERFLOW_WRAP,
            P::HYPHENS,
            P::TEXT_WRAP_STYLE,
            P::WRITING_MODE,
            P::TEXT_TRANSFORM,
            P::TEXT_BOX_EDGE,
            P::LANGUAGE,
            #[cfg(exact_face_options)]
            P::FONT_VARIANT_CAPS,
            #[cfg(exact_face_options)]
            P::SYMBOL_VARIANT,
            #[cfg(exact_text_limit)]
            P::MAX_TEXT_SIZE,
            #[cfg(exact_decoration_ink)]
            LINE_INKS[0],
            #[cfg(exact_decoration_ink)]
            LINE_INKS[1],
            #[cfg(exact_decoration_ink)]
            LINE_OFFSET,
            #[cfg(exact_decoration_ink)]
            P::TEXT_UNDERLINE_OFFSET,
        ]
        .iter()
        .any(|&p| self.extension(p) != other.extension(p))
    }

    pub(super) fn finish_typography(
        &mut self,
        parent: Option<&Self>,
        kind: crate::layout_seam::LayoutKind,
    ) -> Result<(), CoreFault> {
        const _: () = assert!(
            P::WHITE_SPACE.0 >= P::LETTER_SPACING.0
                && P::TEXT_DECORATION.0 >= P::LETTER_SPACING.0
                && P::OVERFLOW_WRAP.0 >= P::LETTER_SPACING.0
                && P::HYPHENS.0 >= P::LETTER_SPACING.0
                && P::TEXT_WRAP_STYLE.0 >= P::LETTER_SPACING.0
                && P::WRITING_MODE.0 >= P::LETTER_SPACING.0
                && P::TEXT_TRANSFORM.0 >= P::LETTER_SPACING.0
                && P::TEXT_BOX_EDGE.0 >= P::LETTER_SPACING.0
                && P::LANGUAGE.0 >= P::LETTER_SPACING.0
        );
        self.inherit_typography(parent, kind)?;
        #[cfg(exact_face_options)]
        {
            use crate::layout_seam::LayoutKind::Image;
            let set = |prop| self.text_keyword(prop);
            let options = match kind {
                Image => set(P::SYMBOL_VARIANT) << 3,
                _ => set(P::FONT_VARIANT_CAPS) << 1 | set(P::ALLOWS_TIGHTENING) << 4,
            };
            // An inherited face brings its parent's options.
            self.text.face.numeric = self.text.face.numeric & 1 | options;
        }
        Ok(())
    }

    fn inherit_typography(
        &mut self,
        parent: Option<&Self>,
        kind: crate::layout_seam::LayoutKind,
    ) -> Result<(), CoreFault> {
        #[cfg(exact_face_options)]
        use crate::layout_seam::LayoutKind::Button;
        use crate::layout_seam::LayoutKind::{Field, TextArea};

        let Some(parent) = parent.filter(|p| p.may_have_typography()) else {
            return Ok(());
        };
        let start = parent
            .tokens
            .partition_point(|(id, _)| *id < FIRST_TYPOGRAPHY);
        #[cfg(any(exact_typography, exact_decoration_ink))]
        let mut parent_dec = 0u8;
        for &(id, value) in &parent.tokens[start..] {
            let prop = P(id & 0x7fff);
            match (prop, value) {
                // Browsers start each text control with `letter-spacing: normal`.
                (P::LETTER_SPACING, _) if matches!(kind, Field | TextArea) => {}
                // A native control starts with the platform's font.
                #[cfg(exact_face_options)]
                (P::FONT_VARIANT_CAPS, _) if matches!(kind, Button | Field | TextArea) => {}
                #[cfg(exact_face_options)]
                (P::FONT_VARIANT_CAPS | P::SYMBOL_VARIANT, Some(v)) => {
                    if self.extension(prop).is_none() {
                        self.set_extension(prop, v)?;
                    }
                }
                (
                    P::LETTER_SPACING
                    | P::WHITE_SPACE
                    | P::OVERFLOW_WRAP
                    | P::HYPHENS
                    | P::TEXT_WRAP_STYLE
                    | P::WRITING_MODE
                    | P::TEXT_TRANSFORM
                    | P::TEXT_BOX_EDGE
                    | P::LANGUAGE,
                    Some(v),
                ) => {
                    if self.extension(prop).is_none() {
                        self.set_extension(prop, v)?;
                    }
                }
                #[cfg(exact_decoration_ink)]
                (P::TEXT_UNDERLINE_OFFSET, Some(v)) => {
                    if self.extension(prop).is_none() {
                        self.set_extension(prop, v)?;
                    }
                }
                // An inner limit can only lower an outer one.
                #[cfg(exact_text_limit)]
                (P::MAX_TEXT_SIZE, Some(v @ V::Keyword(outer))) => {
                    if self.text_limit().wrapping_sub(1) >= outer.wrapping_sub(1) {
                        self.set_extension(prop, v)?;
                    }
                }
                #[cfg(any(exact_typography, exact_decoration_ink))]
                (P::TEXT_DECORATION | ANCESTOR_DECORATION, Some(V::Keyword(lines))) => {
                    parent_dec |= lines as u8;
                }
                _ => {}
            }
        }
        #[cfg(any(exact_typography, exact_decoration_ink))]
        {
            parent_dec &= 3;
            if self.decorating(Some(parent)).is_none() {
                parent_dec = (parent_dec & 1) * OUT_OF_UNDERLINE;
            }
            if parent_dec != 0 {
                self.set_extension(ANCESTOR_DECORATION, V::Keyword(parent_dec.into()))?;
            }
        }
        Ok(())
    }
}
