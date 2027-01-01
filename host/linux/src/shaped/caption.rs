//! The lines of one label, placed as they were measured.
use super::*;
use crate::Rect;
use pangocairo::cairo;

/// Break a presenter's own layout exactly where the measurement did, and
/// return how far across its width the text sits.
pub(crate) fn fit(
    layout: &pango::Layout,
    meta: &TerminalNodeMeta,
    (face, cut): (&ParagraphFacts, pango::EllipsizeMode),
    alignment: u32,
    width: f32,
) -> f32 {
    let wrap = wraps(meta);
    layout.set_wrap(pango::WrapMode::WordChar);
    let offer = exact_scene::text::line_offer((width * 64.).round() as i32);
    layout.set_ellipsize(cut);
    // Pango wraps a line at a width that it cannot cut it to.
    let bounded = wrap || cut != pango::EllipsizeMode::None;
    layout.set_width(if bounded {
        units(offer as f32 / 64.)
    } else {
        -1
    });
    if face.clamp != 0 {
        layout.set_height(-(face.clamp.min(i32::MAX as u32) as i32));
    }
    if face.balance && wrap {
        balanced(layout, width.ceil() as i32);
    }
    crate::font::xalign(alignment, face.rtl == Some(true))
}

/// Text broken into lines at the width that it was measured with.
pub(crate) struct Caption {
    pub layout: pango::Layout,
    pub lines: Vec<(pango::LayoutLine, f64, f64)>,
    /// Where the lines begin within the control, in layout pixels.
    pub origin: (i32, i32),
    /// Everything the glyphs and lines can touch, from the control's corner.
    pub ink: Rect,
    strokes: Vec<Stroke>,
}

impl Caption {
    /// Place the lines of a fitted layout. `edges` lie between the box and its text, `room`
    /// is the height between them, and `row` the height that a single line gets.
    pub fn lay(
        layout: pango::Layout,
        (align, face): (f32, &ParagraphFacts),
        span: f32,
        edges: [f32; 4],
        room: i32,
        row: f32,
    ) -> Self {
        let span = f64::from(span);
        let height = layout.pixel_size().1;
        // A single line without its own height sits in the middle of the
        // row the worker gave it.
        let slack = if face.line_height.is_none() && layout.line_count() <= 1 {
            let least = (1.5 * face.size).ceil().min(row) as i32;
            (least.min(room) - height).max(0) / 2
        } else {
            0
        };
        let origin = (edges[3].round() as i32, edges[0].round() as i32 + slack);
        let mut lines = Vec::with_capacity(layout.line_count() as usize);
        let mut bounds: Option<Rect> = None;
        let mut iter = layout.iter();
        loop {
            if let Some(line) = iter.line_readonly() {
                let (ink, logical) = line.extents();
                let free = span - px(logical.width());
                // A line that is too long runs past the end of its box, whatever its alignment.
                let align = match free < 0. {
                    true => f64::from(u8::from(face.rtl == Some(true))),
                    false => f64::from(align),
                };
                let x = (free * align).round() - px(logical.x());
                let y = px(iter.baseline());
                let (left, top) = (x + px(ink.x()), y + px(ink.y()));
                let (right, bottom) = (left + px(ink.width()), top + px(ink.height()));
                let (l, t) = (left.floor() as i32, top.floor() as i32);
                let ink = Rect::new(l, t, right.ceil() as i32 - l, bottom.ceil() as i32 - t);
                bounds = Some(bounds.map_or(ink, |b| b.span(ink)));
                lines.push((line, x, y));
            }
            if !iter.next_line() {
                break;
            }
        }
        let mut ink = bounds.unwrap_or_default();
        ink.x += origin.0;
        ink.y += origin.1;
        Self {
            layout,
            lines,
            origin,
            ink,
            strokes: Vec::new(),
        }
    }

    /// Add the underlines that Pango does not draw.
    pub fn underline(&mut self, moved: &[Moved]) {
        let context = self.layout.context();
        for (line, x, baseline) in &self.lines {
            let at = (
                f64::from(self.origin.0) + x,
                f64::from(self.origin.1) + baseline,
            );
            Stroke::collect((&context, line), at, moved, &mut self.strokes);
        }
        for stroke in &self.strokes {
            // Another scale can round an edge to the next pixel.
            let [left, top, right, bottom] = stroke.edges(|x, y| (x, y)).map(|edge| edge as i32);
            let rect = Rect::new(left - 1, top - 1, right - left + 2, bottom - top + 2);
            self.ink = self.ink.span(rect);
        }
    }

    /// Draw in the colour `ink`. `ctx` has layout pixels, and the control's corner is at
    /// `(left, top)`.
    pub fn draw(
        &self,
        ctx: &cairo::Context,
        (left, top): (i32, i32),
        ink: u32,
    ) -> Result<(), cairo::Error> {
        let [r, g, b, a] = ink.to_be_bytes().map(|n| f64::from(n) / 255.);
        ctx.set_source_rgba(r, g, b, a);
        let (x, y) = (
            f64::from(left + self.origin.0),
            f64::from(top + self.origin.1),
        );
        for (line, dx, baseline) in &self.lines {
            ctx.move_to(x + dx, y + baseline);
            pangocairo::functions::show_layout_line(ctx, line);
        }
        let mut strokes = self.strokes.iter();
        strokes.try_for_each(|stroke| stroke.draw(ctx, (left.into(), top.into()), ink))
    }
}
