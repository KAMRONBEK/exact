//! Checkboxes, switches, selects and progress bars for a window that paints itself (LLP 1271.002 D5).
use super::*;
use crate::frame::Grid;

/// The tick's three points, in fractions of the box.
const TICK: [(f32, f32); 3] = [(0.24, 0.52), (0.43, 0.70), (0.76, 0.32)];

/// A select's mark, and its side in layout pixels.
const CHEVRON: [(f32, f32); 3] = [(0.12, 0.35), (0.5, 0.7), (0.88, 0.35)];
const MARK: i32 = 10;

fn distance((x, y): (f32, f32), (ax, ay): (f32, f32), (bx, by): (f32, f32)) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let along = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy);
    let t = along.clamp(0., 1.);
    (x - ax - t * dx).hypot(y - ay - t * dy)
}

/// A line through three points, drawn from the distance to each pixel.
fn bend(frame: &mut Frame, rect: Rect, clip: Clip, ink: u32, points: [(f32, f32); 3]) {
    let side = rect.w.min(rect.h) as f32;
    let [a, b, c] = points.map(|(x, y)| (x * rect.w as f32, y * rect.h as f32));
    let half = side * 0.06;
    for y in 0..rect.h {
        for x in 0..rect.w {
            let at = (x as f32 + 0.5, y as f32 + 0.5);
            let away = distance(at, a, b).min(distance(at, b, c));
            let cover = (half + 0.5 - away).clamp(0., 1.);
            let alpha = ((ink & 255) as f32 * cover).round() as u32;
            let dot = Rect::new(rect.x + x, rect.y + y, 1, 1);
            frame.fill(dot, SQUARE, clip, ink & !255 | alpha);
        }
    }
}

/// The shown option in a field's face, with a mark that says it opens.
pub(super) fn select(
    view: &View<'_>,
    frame: &mut Frame,
    id: u32,
    bounds: Rect,
    clip: Clip,
    (palette, alpha, flags): (Palette, u32, u32),
    native: &mut impl Native,
) {
    let (disabled, rtl) = (flags & flag::DISABLED != 0, flags & flag::LAYOUTRTL != 0);
    let grid = native.grid();
    let rect = grid.rect(bounds);
    let shape = grid.radii([(4, 4); 4]);
    let inside = grid.clip(clip.within(bounds));
    let ground = match disabled {
        true => [0xf3f3f3ff, 0x2d2d2dff],
        false => [0xfdfdfdff, 0x323232ff],
    };
    let ground = palette.tone(Tone::Ground, ground);
    let line = palette.tone(Tone::Edge, [0x868686ff, 0x9a9a9aff]);
    let ink = match disabled {
        true => palette.tone(Tone::Quiet, [0x767676ff, 0x9a9a9aff]),
        false => palette.canvas_text(),
    };
    frame.fill(rect, shape, inside, faded(ground, alpha));
    let edge = [faded(line, alpha); 4];
    frame.border(rect, shape, grid.widths(bounds, [1; 4]), edge, inside);
    let mark = Rect::new(
        bounds.x + bounds.w - MARK - 8,
        bounds.y + (bounds.h - MARK) / 2,
        MARK,
        MARK,
    );
    let device = grid.rect(mark.mirror(bounds, rtl));
    bend(frame, device, inside, faded(ink, alpha), CHEVRON);
    let choices = exact_core_engine::forms::Choices::read(view.snapshot, id);
    let shown = choices.and_then(|c| Some(c.options.get(c.selected?)?.lines().0.to_owned()));
    let text = shown.unwrap_or_default();
    let place = Rect::new(bounds.x + 9, bounds.y, bounds.w - MARK - 24, bounds.h);
    let place = place.mirror(bounds, rtl);
    let label = Label {
        id,
        face: id,
        text: &text,
        rect: place,
        width: place.w.max(0) as u32,
        clip: clip.within(place),
        ink: faded(ink, alpha),
        button: false,
        white_space: Pre,
        break_words: false,
        runs: &[],
    };
    if !native.label(view, frame, label, &mut None) {
        let at = grid.rect(place);
        let top = at.y + (at.h - font::LINE as i32) / 2;
        // A title that is too long goes past the edge that its direction leads to.
        let spare = at.w - font::width(&text) as i32;
        let left = at.x + if rtl { spare } else { 0 };
        frame.text(&text, left, top, 1, grid.clip(label.clip), label.ink);
    }
}

/// Paint in device pixels, so that the marks stay sharp at every scale.
pub(super) fn draw(
    frame: &mut Frame,
    grid: Grid,
    bounds: Rect,
    clip: Clip,
    (kind, on): (Kind, bool),
    (palette, alpha, flags): (Palette, u32, u32),
) {
    let disabled = flags & flag::DISABLED != 0;
    let rect = grid.rect(bounds);
    let clip = grid.clip(clip.within(bounds));
    let line = grid.widths(bounds, [1; 4]);
    let edge = palette.tone(Tone::Edge, [0x5f5f5fff, 0x9e9e9eff]);
    let quiet = palette.tone(Tone::Quiet, [0xa0a0a0ff, 0x6e6e6eff]);
    let accent = palette.tone(Tone::Accent, [0x0067c0ff, 0x60cdffff]);
    let mark = palette.tone(Tone::Mark, [0xffffffff, 0x000000ff]);
    let edge = faded(if disabled { quiet } else { edge }, alpha);
    let full = faded(if disabled { quiet } else { accent }, alpha);
    let mark = faded(mark, alpha);
    let rect = if kind == Kind::Radio {
        let side = rect.w.min(rect.h);
        Rect::new(
            rect.x + (rect.w - side) / 2,
            rect.y + (rect.h - side) / 2,
            side,
            side,
        )
    } else {
        rect
    };
    let radius = match kind {
        Kind::Switch | Kind::Radio => rect.h / 2,
        _ => (rect.h / 5).max(1),
    };
    let radii = [(radius, radius); 4];
    if on {
        frame.fill(rect, radii, clip, full);
    } else {
        frame.fill(rect, radii, clip, faded(palette.canvas(), alpha));
        frame.border(rect, radii, line, [edge; 4], clip);
    }
    if kind == Kind::Radio && on {
        let gap = rect.h / 4;
        let side = rect.h - 2 * gap;
        let dot = Rect::new(rect.x + gap, rect.y + gap, side, side);
        frame.fill(dot, [(side / 2, side / 2); 4], clip, mark);
    } else if kind == Kind::Switch {
        let gap = (rect.h / 5).max(2);
        let side = rect.h - 2 * gap;
        let x = match on {
            true => rect.x + rect.w - gap - side,
            false => rect.x + gap,
        };
        let knob = Rect::new(x, rect.y + gap, side, side);
        let knob = knob.mirror(rect, flags & flag::LAYOUTRTL != 0);
        let ink = if on { mark } else { edge };
        frame.fill(knob, [(side / 2, side / 2); 4], clip, ink);
    } else if on {
        bend(frame, rect, clip, mark, TICK);
    }
}

/// A bar for a known amount, and a still open ring for an unknown one.
pub(super) fn progress(
    frame: &mut Frame,
    grid: Grid,
    bounds: Rect,
    clip: Clip,
    done: Option<f32>,
    (palette, alpha, flags): (Palette, u32, u32),
) {
    let clip = grid.clip(clip.within(bounds));
    let accent = faded(palette.tone(Tone::Accent, [0x0067c0ff, 0x60cdffff]), alpha);
    let Some(done) = done else {
        let side = bounds.w.min(bounds.h).min(32);
        let (x, y) = (bounds.w - side, bounds.h - side);
        let rect = grid.rect(Rect::new(bounds.x + x / 2, bounds.y + y / 2, side, side));
        let radius = rect.w.min(rect.h) as f32 / 2.;
        let thick = (radius * 0.2).max(1.);
        for (x, y) in (0..rect.h).flat_map(|y| (0..rect.w).map(move |x| (x, y))) {
            let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
            // The gap is the quarter above and to the left.
            let gap = dx < 0. && dy < 0.;
            let near = thick / 2. + 0.5 - (dx.hypot(dy) - radius + thick / 2.).abs();
            if near > 0. && !gap {
                let part = faded(accent, (near.min(1.) * 255.) as u32);
                let dot = Rect::new(rect.x + x, rect.y + y, 1, 1);
                frame.fill(dot, SQUARE, clip, part);
            }
        }
        return;
    };
    let high = bounds.h.min(4);
    let track = Rect::new(bounds.x, bounds.y + (bounds.h - high) / 2, bounds.w, high);
    let rail = palette.tone(Tone::Edge, [0xc8c8c8ff, 0x5a5a5aff]);
    let track = grid.rect(track);
    let round = [(track.h / 2, track.h / 2); 4];
    frame.fill(track, round, clip, faded(rail, alpha));
    let w = (track.w as f32 * done).round() as i32;
    let done = Rect { w, ..track }.mirror(track, flags & flag::LAYOUTRTL != 0);
    frame.fill(done, round, clip, accent);
}

/// Where the sign of a refresh is, which comes down from the top of the scroller `port` with `part`
/// of a pull.
#[cfg(feature = "pull-refresh")]
pub(super) fn refresh_disc(port: Rect, part: f32) -> Rect {
    const SIDE: i32 = 36;
    let down = crate::travel::Travel::place(part, SIDE as f32).round() as i32;
    Rect::new(port.x + (port.w - SIDE) / 2, port.y + down, SIDE, SIDE)
}

/// The sign of a refresh: the ring of an unknown progress on a disc.
#[cfg(feature = "pull-refresh")]
pub(super) fn refresh(
    out: &mut Painted,
    grid: Grid,
    disc: Rect,
    clip: Clip,
    part: f32,
    (palette, alpha, flags): (Palette, u32, u32),
) {
    let alpha = (alpha as f32 * part).round() as u32;
    let rect = grid.rect(disc);
    let radii = [(rect.w / 2, rect.h / 2); 4];
    let ground = palette.tone(Tone::Ground, [0xfdfdfdff, 0x323232ff]);
    let edge = palette.tone(Tone::Edge, [0xc8c8c8ff, 0x5a5a5aff]);
    let (inside, line) = (grid.clip(clip), grid.widths(disc, [1; 4]));
    out.frame.fill(rect, radii, inside, faded(ground, alpha));
    out.frame
        .border(rect, radii, line, [faded(edge, alpha); 4], inside);
    let ring = disc.inset([8; 4]);
    progress(
        &mut out.frame,
        grid,
        ring,
        clip,
        None,
        (palette, alpha, flags),
    );
    #[cfg(feature = "pages")]
    pages::cover(&mut out.pages, disc.intersect(clip.rect));
    #[cfg(feature = "desktop-video")]
    if let Some(video) = &mut out.video {
        video.cover(disc.intersect(clip.rect));
    }
}
