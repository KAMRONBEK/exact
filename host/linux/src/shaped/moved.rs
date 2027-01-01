//! Underlines at a distance of the app's own, and those of several boxes under one run. Pango has no
//! attribute for either, so the presenters draw them over the letters, as Pango draws its own.
use super::pango;
use crate::paint::{LineLook, Underline};
use exact_core_engine::ParagraphFacts;
#[cfg(any(feature = "wayland-desktop", feature = "frames"))]
use pangocairo::cairo;
use pangocairo::pango::prelude::FontExt;

pub(crate) fn px(units: i32) -> f64 {
    f64::from(units) / f64::from(pango::SCALE)
}

/// The colours of a run in RGBA order.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    line: Option<u32>,
    /// Without one, the letters have the colour that the presenter gives the whole text.
    letters: Option<u32>,
}

impl Ink {
    /// Like the lines of Pango, an underline is as opaque as the letters.
    fn over(self, text: u32) -> u32 {
        let letters = self.letters.unwrap_or(text);
        self.line
            .map_or(letters, |line| line & !255 | letters & 255)
    }
}

/// The underline of some bytes of a text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moved {
    start: i32,
    end: i32,
    /// From the baseline to the top of the line, in layout pixels. Without one, the font decides.
    offset: Option<f32>,
    /// The font of the line, if it is not that of the letters.
    face: Option<ParagraphFacts>,
    ink: Ink,
}

impl Moved {
    /// Those of a run with letters of this colour, each over the ones before it.
    pub fn of(
        look: &LineLook,
        bytes: std::ops::Range<u32>,
        letters: Option<u32>,
    ) -> impl Iterator<Item = Self> + '_ {
        let (start, end) = (bytes.start as i32, bytes.end as i32);
        let line = move |line: &Underline| Self {
            start,
            end,
            offset: line.offset,
            face: line.around.map(|around| around.face),
            ink: Ink {
                line: line.ink,
                letters: line.around.map_or(letters, |around| around.letters),
            },
        };
        look.underlines.iter().map(line)
    }

    /// From the baseline to the top of the line, and its thickness, where its font puts it.
    fn metrics(
        &self,
        (context, line): (&pango::Context, &pango::LayoutLine),
        (a, b): (i32, i32),
    ) -> (f64, f64) {
        let place = |m: pango::FontMetrics| (-m.underline_position(), m.underline_thickness());
        let own = self.face.map(|face| {
            let mut font = context.font_description().unwrap_or_default();
            if let Some(family) = super::family(face.family) {
                font.set_family(&family);
            }
            if face.size > 0. {
                font.set_absolute_size(f64::from(super::units(face.size)));
            }
            if face.weight > 0 {
                font.set_weight(super::weight(face.weight));
            }
            place(context.metrics(Some(&font), None))
        });
        let (top, thickness) = own.unwrap_or_else(|| {
            let runs = line.runs();
            let items = runs.iter().map(|run| run.item());
            let items = items.filter(|i| i.offset() < b && i.offset() + i.length() > a);
            let fonts = items.map(|i| place(i.analysis().font().metrics(None)));
            fonts.fold((0, 0), |(top, thick), m| (top.max(m.0), thick.max(m.1)))
        });
        (
            self.offset.map_or_else(|| px(top), f64::from),
            px(thickness),
        )
    }
}

/// A part of an underline in one line of a text, in layout pixels.
pub(crate) struct Stroke {
    ink: Ink,
    left: f64,
    right: f64,
    top: f64,
    thickness: f64,
}

impl Stroke {
    /// Add those in a line that starts at `x` and has its baseline at `y`.
    pub fn collect(
        (context, line): (&pango::Context, &pango::LayoutLine),
        (x, y): (f64, f64),
        moved: &[Moved],
        out: &mut Vec<Self>,
    ) {
        let (start, end) = (line.start_index(), line.start_index() + line.length());
        // Pango reports these ranges from the left end of the layout.
        let left = line.x_ranges(start, end).first().copied().unwrap_or(0);
        for m in moved {
            let (a, b) = (m.start.max(start), m.end.min(end));
            if a >= b {
                continue;
            }
            let (top, thickness) = m.metrics((context, line), (a, b));
            for pair in line.x_ranges(a, b).chunks_exact(2) {
                let [from, to] = [pair[0], pair[1]].map(|at| x + px(at - left));
                if from < to {
                    out.push(Self {
                        ink: m.ink,
                        left: from,
                        right: to,
                        top: y + top,
                        thickness,
                    });
                }
            }
        }
    }

    /// The left, top, right and bottom edge in whole device pixels.
    pub fn edges(&self, device: impl Fn(f64, f64) -> (f64, f64)) -> [f64; 4] {
        let (left, top) = device(self.left, self.top);
        let (right, bottom) = device(self.right, self.top + self.thickness);
        let thickness = (bottom - top).round().max(1.);
        let top = top.round();
        [left.round(), top, right.round(), top + thickness]
    }

    /// Its colour in a text of this one.
    pub fn ink(&self, text: u32) -> u32 {
        self.ink.over(text)
    }

    /// Draw it from the corner `(x, y)` of its control, in a text of the colour `ink`.
    #[cfg(any(feature = "wayland-desktop", feature = "frames"))]
    pub fn draw(
        &self,
        ctx: &cairo::Context,
        (x, y): (f64, f64),
        ink: u32,
    ) -> Result<(), cairo::Error> {
        let [left, top, right, bottom] = self.edges(|dx, dy| ctx.user_to_device(x + dx, y + dy));
        ctx.save()?;
        let [r, g, b, a] = self.ink(ink).to_be_bytes().map(|n| f64::from(n) / 255.);
        ctx.set_source_rgba(r, g, b, a);
        ctx.identity_matrix();
        ctx.rectangle(left, top, right - left, bottom - top);
        ctx.fill()?;
        ctx.restore()
    }
}
