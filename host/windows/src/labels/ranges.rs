//! Where DirectWrite puts a range of a field's text (LLP 1271.005 D13).
use super::*;
use display::host::ranges::{Area, FieldText};
use std::ops::Range;

impl FieldText for Measurer {
    fn boxes(
        &self,
        view: &View<'_>,
        field: u32,
        text: (&str, usize),
        size: (f32, f32),
        ranges: &[Range<usize>],
    ) -> Option<Vec<Vec<Area>>> {
        // As in `measure`, a failure refuses the next frame.
        let failed = |e: windows::core::Error| self.failure.set(Some(e.code()));
        self.ranges(view, field, text, size, ranges)
            .map_err(failed)
            .ok()
    }
}

impl Measurer {
    /// Lay the text out as `Labels::prepare` does for the painter.
    fn ranges(
        &self,
        view: &View<'_>,
        field: u32,
        (text, _start): (&str, usize),
        size: (f32, f32),
        ranges: &[Range<usize>],
    ) -> Result<Vec<Vec<Area>>> {
        let node = view.snapshot.item(field).map(|item| item.node);
        let several = node.is_some_and(|node| node.flags & flag::FIELDMULTILINE != 0);
        let meta = view.companion.node(field);
        let facts = meta.and_then(|m| m.paragraph).unwrap_or_default();
        let face = Face::of(view, field);
        let style = Style {
            face,
            // The editor of a single line has no direction of its own.
            rtl: facts.rtl.unwrap_or(false) && (several || view.focus != Some(field)),
            space: match several {
                true => WhiteSpace::PreWrap,
                false => WhiteSpace::Pre,
            },
            break_words: several,
            clamp: 0,
            balance: false,
            height: facts.line_height.filter(|&h| h > 0.),
        };
        let runs = style.single(text, language(view, field));
        let (layout, _) = self.layout(&runs, &style, size)?;
        let pitch = even_lines(self, &layout, &face, style.height)?;
        if !several {
            unsafe { layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)? };
        }
        #[cfg(feature = "field-decorations")]
        if let Some(runs) = crate::forms::decorations::shape(view, field, (text, _start), several) {
            for run in &runs {
                run.apply_style(&self.factory, &layout)?;
            }
        }
        // Font ascenders can put the hit box fractionally above the line.
        let row = |y: f32| match several {
            true => (y / pitch).round() * pitch,
            false => y,
        };
        let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); 4];
        let found = ranges.iter().map(|range| {
            if range.is_empty() {
                let (mut x, mut y) = (0., 0.);
                let hit = &mut DWRITE_HIT_TEST_METRICS::default();
                unsafe {
                    layout.HitTestTextPosition(range.start as u32, false, &mut x, &mut y, hit)?
                };
                return Ok(vec![[x, row(y), 0., pitch]]);
            }
            let range = DWRITE_TEXT_RANGE {
                startPosition: range.start as u32,
                length: range.len() as u32,
            };
            let hits = boxes(&layout, range, &mut hits)?;
            Ok(hits
                .map(|hit| [hit.left, row(hit.top), hit.width, pitch])
                .collect())
        });
        found.collect()
    }
}
