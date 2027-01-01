//! Width-invariant measurement lookup for plain text leaves.
use super::CoreLeaf;
use exact_core::{
    layout_seam::{LayoutKind, Measurement, OwnedTextRun, TextSource},
    style_ir::TypographyRows,
};
use exact_layout::{LayoutUnit, LeafFailure, LeafMetrics, MeasureLeaf};

/// Whether every byte is an ASCII letter, digit, sign or space.
fn is_printable_ascii(text: &[u8]) -> bool {
    const ONE: u64 = u64::from_ne_bytes([1; 8]);
    const TOP: u64 = ONE << 7;
    // Of a byte below 0x80, adding 0x60 sets the top bit from 0x20 up, adding 1 only at 0x7f. No
    // sum of such a byte carries into the next one.
    let eight = |bytes: &[u8; 8]| {
        let x = u64::from_ne_bytes(*bytes);
        (x | x.wrapping_add(ONE)) & TOP == 0 && x.wrapping_add(0x60 * ONE) & TOP == TOP
    };
    let (blocks, rest) = text.as_chunks::<8>();
    blocks.iter().all(eight) && rest.iter().all(|b| (b' '..=b'~').contains(b))
}

impl CoreLeaf {
    pub(super) fn width_invariant_floor(
        &self,
        typo: Option<&TypographyRows>,
    ) -> Option<LayoutUnit> {
        let measurer = self.measurer.borrow();
        if !matches!(self.kind, LayoutKind::Text | LayoutKind::AbsentText)
            || self.font.field()
            || self.font.is_markdown()
            || self.reservation().is_some()
            || measurer.uses_custom_measurer()
        {
            return None;
        }
        // Android wraps pre at a finite offer. Only the grid and AppKit
        // guarantee unwrapped pre here, even below the intrinsic width.
        let invariant = if measurer.uses_default_grid() {
            typo.is_some_and(|t| matches!(t.whitespace, 2 | 4))
        } else {
            let ws = self.font.white_space();
            ws == 1 || (cfg!(exact_host_appkit) && ws == 2)
        };
        if invariant {
            return Some(LayoutUnit::ZERO);
        }
        if typo.is_some_and(|t| t.clamp == 1) && !self.text.is_ascii() {
            return None;
        }
        self.intrinsic
            .get()
            .map(|(n, _)| n.width)
            .or_else(|| self.one_line_width(typo))
            .map(LayoutUnit::from_raw)
    }

    /// The width of the text if its last answer at a width had one whole line. Every host rounds
    /// that width up, or within the unit that `line_offer` adds, so the line fits from there up.
    fn one_line_width(&self, typo: Option<&TypographyRows>) -> Option<i32> {
        let (_, m) = self.at_width.get().filter(|(w, m)| m.width <= *w)?;
        let leading = self.font.leading().filter(|l| *l >= 0.);
        // One font's lines are equally high, and none ends above its baseline, so two are at least
        // twice the first baseline. A host may round the height and the baseline by 1 px each.
        let one = m.height + 2 * 64 <= 2 * m.baseline
            // A baseline can lie below a line lower than its font. Two such lines are two leadings
            // high, less a rounding that four pixels outweigh.
            && leading.is_none_or(|l| l >= 4. && (m.height as f32) < 1.5 * 64. * l);
        let plain = |t: &TypographyRows| {
            let mut t = *t;
            (t.decoration, t.overflow_wrap, t.hyphens, t.text_transform) = (0, 0, 0, 0);
            // A clamp to one line can hide the lines after it.
            if t.clamp > 1 {
                t.clamp = 0;
            }
            t == TypographyRows::default()
        };
        // No line is lower than a line height that is set, whatever its fonts. Without one, the text
        // keeps to letters that the platform's fonts have. Families from 8 up are an app's own.
        let expected = |c| match c {
            '\0'..='\u{1f}' | '\u{7f}'..='\u{a0}' | '\u{ad}' => false,
            '\u{2013}' | '\u{2014}' | '\u{2018}'..='\u{201d}' | '\u{2026}' => true,
            _ => c <= '\u{17f}' || leading.is_some() && (c == ' ' || !c.is_whitespace()),
        };
        (one && (leading.is_some() || self.font.face.family < 8)
            && self.font.white_space() + self.font.text_overflow() == 0
            && typo.is_none_or(plain)
            // The only white space in letters that are all expected is a space.
            && !(self.text.starts_with(' ') || self.text.ends_with(' '))
            && (is_printable_ascii(self.text.as_bytes()) || self.text.chars().all(expected)))
        .then_some(m.width)
    }

    /// Whether a host gives text on one line the same height with and without a width. Pango cuts
    /// lines from a clamped text only at a width. Its widest line leaves out a letter spacing that
    /// it counts where it breaks lines. It can break a line that fits at a soft hyphen, to make room
    /// for the hyphen.
    pub(super) fn line_holds(&self, typo: Option<&TypographyRows>) -> bool {
        !self.font.is_markdown()
            && typo.is_none_or(|t| t.clamp == 0 && t.spacing == 0)
            && !self.text.contains('\u{ad}')
    }

    /// Whether the text is as narrow as it is wide because no line of it wraps: it is one word, or
    /// its `white-space` is `nowrap` or `pre` (CSS Text 3 §3). The grid that stands in for a host
    /// breaks a word anywhere.
    pub(super) fn never_wraps(&self, host: &TextSource, typo: Option<&TypographyRows>) -> bool {
        let unwrapped = match typo {
            Some(t) if t.whitespace != 0 => matches!(t.whitespace, 2 | 4),
            _ => matches!(self.font.white_space(), 1 | 2),
        };
        host.point_geometry()
            && !self.font.is_markdown()
            && (unwrapped && typo.is_none_or(|t| t.writing_mode() == 0) || self.is_one_word(typo))
    }

    /// Whether no host breaks the text, so that its narrowest line is its only line: ASCII letters
    /// and digits, in a style that breaks no word. CSS allows no break between them (UAX #14, LB23,
    /// LB25 and LB28). Hosts differ in how letter spacing, a clamp and an ellipsis change that line.
    fn is_one_word(&self, typo: Option<&TypographyRows>) -> bool {
        let keeps_words = |t: &TypographyRows| {
            const MANUAL: u8 = 2;
            let mut t = *t;
            if t.hyphens <= MANUAL {
                t.hyphens = 0;
            }
            (t.decoration, t.text_transform, t.whitespace) = (0, 0, 0);
            t.language = Default::default();
            t == TypographyRows::default()
        };
        self.font.text_overflow() == 0
            && !self.text.is_empty()
            && self.text.bytes().all(|b| b.is_ascii_alphanumeric())
            && typo.is_none_or(keeps_words)
    }

    pub(super) fn cached_at_width(
        &self,
        w: LayoutUnit,
        typo: Option<&TypographyRows>,
        runs_empty: bool,
    ) -> Option<Measurement> {
        let cached = self.at_width.get();
        if let Some((_, m)) = cached.filter(|(width, _)| *width == w.raw()) {
            return Some(m);
        }
        if cached.is_none() && self.intrinsic.get().is_none() {
            return None;
        }
        let floor = runs_empty
            .then(|| self.width_invariant_floor(typo))
            .flatten()?;
        if let Some((_, m)) = cached.filter(|(width, _)| w >= floor && *width >= floor.raw()) {
            self.multiple_widths.set(true);
            return Some(m);
        }
        let (natural, _) = self.intrinsic.get()?;
        (w.raw() >= natural.width).then_some(natural)
    }
}

pub(super) struct TypographicLeaf {
    pub(super) base: CoreLeaf,
    pub(super) typography: Option<TypographyRows>,
    pub(super) runs: Option<alloc::rc::Rc<[OwnedTextRun]>>,
}

impl MeasureLeaf for TypographicLeaf {
    fn text_offer(
        &self,
        width: Option<LayoutUnit>,
    ) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        self.base
            .text_offer_with(width, self.typography.as_ref(), self.runs.as_deref())
    }
    fn text_can_overflow(&self) -> bool {
        self.base.text_can_overflow()
    }
    fn is_one_line_wherever_it_fits(&self) -> bool {
        self.runs.is_none() && self.base.line_holds(self.typography.as_ref())
    }
    fn first_line(&self) -> i32 {
        self.base.first_line()
    }
    fn natural_block_is_final(&self) -> bool {
        self.base.natural_block_is_final()
    }
    fn baseline_stays_in_box(&self) -> bool {
        self.base.baseline_stays_in_box()
    }
    fn width_invariant_from(&self) -> Option<LayoutUnit> {
        self.runs
            .is_none()
            .then(|| self.base.width_invariant_floor(self.typography.as_ref()))
            .flatten()
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        (self.base).unwrapped_text_with(self.typography.as_ref(), self.runs.as_deref())
    }
    fn reused_at(&self, w: LayoutUnit) {
        self.base.reused_at(w);
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.base
            .measure_with(known, self.typography.as_ref(), self.runs.as_deref())
    }
    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    fn cuts_text(
        &self,
        room: [LayoutUnit; 2],
        _block_edges: LayoutUnit,
        ellipsis: bool,
    ) -> Result<bool, LeafFailure> {
        super::cut::cuts(self, room, ellipsis)
    }
}

#[cfg(test)]
#[test]
fn a_text_is_plain_if_each_of_its_bytes_is() {
    assert!(is_printable_ascii(b""));
    for len in 1..=17 {
        for at in 0..len {
            for byte in 0..=u8::MAX {
                let mut text = [b' ', b'~'].repeat(9);
                text[at] = byte;
                let plain = byte == b' ' || byte.is_ascii_graphic();
                assert_eq!(
                    is_printable_ascii(&text[..len]),
                    plain,
                    "{byte:#x} {at}/{len}"
                );
            }
        }
    }
}
