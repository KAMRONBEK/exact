//! Underlines at a distance of the app's own. Pango has no attribute for it, so the presenters draw
//! them over the letters, as Pango draws its own.
use super::pango;
use crate::paint::LineLook;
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
    /// From the baseline to the top of the line, in layout pixels.
    offset: f32,
    ink: Ink,
}

impl Moved {
    pub fn new(look: &LineLook, bytes: std::ops::Range<u32>, letters: Option<u32>) -> Option<Self> {
        Some(Self {
            start: bytes.start as i32,
            end: bytes.end as i32,
            offset: look.offset?,
            ink: Ink {
                line: look.inks[0],
                letters,
            },
        })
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
        line: &pango::LayoutLine,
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
            let runs = line.runs();
            let items = runs.iter().map(|run| run.item());
            let items = items.filter(|i| i.offset() < b && i.offset() + i.length() > a);
            let fonts = items.map(|i| i.analysis().font().metrics(None).underline_thickness());
            let thickness = px(fonts.max().unwrap_or(0));
            for pair in line.x_ranges(a, b).chunks_exact(2) {
                let [from, to] = [pair[0], pair[1]].map(|at| x + px(at - left));
                if from < to {
                    out.push(Self {
                        ink: m.ink,
                        left: from,
                        right: to,
                        top: y + f64::from(m.offset),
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
