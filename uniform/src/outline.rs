//! The part of each pixel that a fill or a stroke of a vector covers.
//!
//! Curves and arcs become straight parts no farther than [`NEAR`] from them, by arithmetic and
//! square roots alone, because sines differ between machines.
use crate::{
    Shape as Box,
    shade::{over_each, part_of_255},
};
use exact_uniform_text::{GlyphKey, Line, Mask, Point, Rule, bounds, crossing, fill};
use exact_vector::record::{self, Cap, Geometry, Join, Seg, Shape};
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

/// How far a straight part may be from its curve, in device pixels.
const NEAR: f64 = 1. / 256.;

/// The widest and tallest mask, in device pixels: a texture of the atlas.
const LONGEST: i32 = 4096;

/// Where a curve that is a quarter of an ellipse has its handles, from the corner around it.
const CURVE: f32 = 1. - 0.552_284_8;

/// Maps x and y to `[a * x + c * y + e, b * x + d * y + f]`.
pub(crate) type Matrix = [f64; 6];

/// What a fill or a stroke covers, in device pixels from a whole one.
#[derive(Clone, Debug)]
pub struct Outline {
    segments: Arc<[Seg]>,
    /// Maps the shape's units to device pixels.
    matrix: Matrix,
    drawn: Drawn,
    /// The most that shows of it: its left, top, right and bottom edges.
    within: [i32; 4],
    clip: Option<Arc<Clip>>,
    /// All that its mask depends on.
    bits: Vec<u64>,
}

/// A clip path: what any of its outlines covers shows, inside the clip paths around it (CSS Masking 1 §7).
#[derive(Debug)]
pub(crate) struct Clip {
    outlines: Vec<Outline>,
    around: Option<Arc<Clip>>,
}

impl Clip {
    /// `matrix` maps the units of the node that has the clip path to device pixels.
    pub(crate) fn new(
        outlines: &[record::Outline],
        matrix: Matrix,
        within: [i32; 4],
        around: Option<Arc<Self>>,
    ) -> Self {
        let outline = |outline: &record::Outline| {
            let matrix = then(outline.transform.map(f64::from), matrix);
            let drawn = Drawn::Fill(rule(outline.even_odd));
            Outline::new(&outline.geometry, matrix, within, drawn)
        };
        Self {
            outlines: outlines.iter().map(outline).collect(),
            around,
        }
    }

    /// Takes from a mask what does not show.
    fn cut(&self, mask: &mut Mask) {
        let (width, corner) = (mask.width as usize, [mask.left, mask.top]);
        let within = [0, 1, 2, 3].map(|i| match i {
            0 | 1 => corner[i],
            2 => corner[0] + mask.width as i32,
            _ => corner[1] + mask.height as i32,
        });
        let both = |a: u8, b: u8| part_of_255(u32::from(a) * u32::from(b));
        // The part of each pixel that no outline covers.
        let mut bare = vec![255; mask.coverage.len()];
        for outline in &self.outlines {
            if let Some(part) = outline.between(within).rasterize() {
                let from = [part.left - corner[0], part.top - corner[1]];
                over_each(&mut bare, width, from, &part, |bare, part| {
                    both(bare, 255 - part)
                });
            }
        }
        for (covered, bare) in mask.coverage.iter_mut().zip(bare) {
            *covered = both(*covered, 255 - bare);
        }
        if let Some(around) = &self.around {
            around.cut(mask);
        }
    }
}

/// First `inner` and then `outer`.
pub(crate) fn then(inner: Matrix, outer: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = outer;
    let turned = |x: f64, y: f64| [a * x + c * y, b * x + d * y];
    let [x, y, moved] = [0, 2, 4].map(|i| turned(inner[i], inner[i + 1]));
    [x[0], x[1], y[0], y[1], moved[0] + e, moved[1] + f]
}

fn rule(even_odd: bool) -> Rule {
    match even_odd {
        true => Rule::EvenOdd,
        false => Rule::NonZero,
    }
}

#[derive(Clone, Debug)]
enum Drawn {
    Fill(Rule),
    Stroke(Pen),
    /// A glyph of a bundled font, which has no segments here.
    Glyph(GlyphKey),
    /// The line around one, in device pixels.
    Around(GlyphKey, Pen),
}

/// A stroke's properties (SVG 2 §13.5), in the shape's units.
#[derive(Clone, Debug)]
pub(crate) struct Pen {
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    pub dashes: Vec<f32>,
    pub offset: f32,
}

impl Outline {
    pub(crate) fn fill(shape: &Shape, matrix: Matrix, within: [i32; 4]) -> Self {
        let drawn = Drawn::Fill(rule(shape.even_odd));
        Self::new(&shape.geometry, matrix, within, drawn)
    }

    pub(crate) fn stroke(shape: &Shape, matrix: Matrix, within: [i32; 4]) -> Self {
        let pen = Pen {
            width: shape.width,
            cap: shape.cap,
            join: shape.join,
            miter: shape.miter,
            dashes: shape.dashes.clone(),
            offset: shape.dash_offset,
        };
        Self::new(&shape.geometry, matrix, within, Drawn::Stroke(pen))
    }

    /// A glyph of a platform's font, whose form is in CSS pixels from the pen. Its key alone
    /// tells it apart, because a page has many.
    pub(crate) fn letter(form: Arc<[Seg]>, key: &GlyphKey) -> Self {
        let scale = f64::from(f32::from_bits(key.scale));
        let font = u64::from(key.face.index()) << 32 | u64::from(key.size);
        let glyph = u64::from(key.glyph) << 8 | u64::from(key.quarter);
        Self {
            segments: form,
            matrix: [scale, 0., 0., scale, f64::from(key.quarter) / 4., 0.],
            drawn: Drawn::Fill(Rule::NonZero),
            within: [i32::MIN, i32::MIN, i32::MAX, i32::MAX],
            clip: None,
            bits: vec![font, glyph, key.scale.into()],
        }
    }

    /// A glyph of a bundled font that is too large for [`Item::Glyph`](crate::Item).
    pub(crate) fn glyph(key: &GlyphKey) -> Self {
        Self {
            drawn: Drawn::Glyph(*key),
            ..Self::letter(Arc::new([]), key)
        }
    }

    /// The line around a letter in place of the letter. Half of its width in CSS pixels is outside.
    pub(crate) fn around(mut self, width: f32) -> Self {
        let pen = |width| Pen {
            width,
            cap: Cap::Butt,
            join: Join::Round,
            miter: 0.,
            dashes: vec![],
            offset: 0.,
        };
        self.drawn = match self.drawn {
            Drawn::Glyph(key) => Drawn::Around(key, pen(width * self.matrix[0] as f32)),
            _ => Drawn::Stroke(pen(width)),
        };
        self.bits.push(width.to_bits().into());
        self
    }

    /// What shows of it inside a clip path.
    pub(crate) fn inside(mut self, clip: Option<Arc<Clip>>) -> Self {
        let mut next = clip.as_deref();
        while let Some(Clip { outlines, around }) = next {
            self.bits.push(outlines.len() as u64);
            for outline in outlines {
                self.bits.push(outline.bits.len() as u64);
                self.bits.extend(&outline.bits);
            }
            next = around.as_deref();
        }
        self.clip = clip;
        self
    }

    /// What it covers between these edges.
    pub(crate) fn between(&self, within: [i32; 4]) -> Self {
        let mut bits = self.bits.clone();
        bits.extend(within.map(|edge| edge as u64));
        Self {
            within,
            bits,
            ..self.clone()
        }
    }

    /// It, or parts that together cover the same, each no larger than a mask can be.
    pub(crate) fn pieces(self) -> Vec<Self> {
        let is_large = |[left, top, right, bottom]: [i32; 4]| {
            right.saturating_sub(left).max(bottom.saturating_sub(top)) > LONGEST
        };
        if !is_large(self.within) {
            return vec![self];
        }
        let Some([left, top, right, bottom]) = self.bounds().filter(|all| is_large(*all)) else {
            return vec![self];
        };
        let from = |start: i32, end: i32| (start..end).step_by(LONGEST as usize);
        let corners = from(top, bottom).flat_map(|y| from(left, right).map(move |x| [x, y]));
        let piece = |[x, y]: [i32; 2]| {
            self.between([x, y, (x + LONGEST).min(right), (y + LONGEST).min(bottom)])
        };
        corners.map(piece).collect()
    }

    /// What a box covers beside a hole in it, and the device pixel that its positions are from.
    pub(crate) fn of_box(shape: &Box, hole: &Box) -> (Self, [i32; 2]) {
        let from = [shape.edges[0], shape.edges[1]].map(f32::floor);
        let mut path = vec![];
        for Box { edges, corners } in [shape, hole].into_iter().filter(|it| !it.is_empty()) {
            let [left, top, right, bottom] = std::array::from_fn(|i| edges[i] - from[i % 2]);
            // From the end of one corner's curve to the start of the next, clockwise.
            let ends = [
                [[left, top], [0., 1.], [1., 0.]],
                [[right, top], [-1., 0.], [0., 1.]],
                [[right, bottom], [0., -1.], [-1., 0.]],
                [[left, bottom], [1., 0.], [0., -1.]],
            ];
            for (i, [at, back, on]) in ends.into_iter().enumerate() {
                let radii = [corners.x[i].abs(), corners.y[i].abs()];
                let point = |along: [f32; 2], part: f32| {
                    let [x, y] = [0, 1].map(|axis| at[axis] + along[axis] * radii[axis] * part);
                    (x, y)
                };
                let (start, end) = (point(back, 1.), point(on, 1.));
                path.push(match i {
                    0 => Seg::Move(start.0, start.1),
                    _ => Seg::Line(start.0, start.1),
                });
                if start != end {
                    let ((ax, ay), (bx, by)) = (point(back, CURVE), point(on, CURVE));
                    path.push(Seg::Cubic(ax, ay, bx, by, end.0, end.1));
                }
            }
            path.push(Seg::Close);
        }
        let size = [2, 3].map(|i| (shape.edges[i] - from[i - 2]).ceil() as i32);
        let one = [1., 0., 0., 1., 0., 0.];
        let drawn = Drawn::Fill(Rule::EvenOdd);
        let outline = Self::new(&Geometry::Path(path), one, [0, 0, size[0], size[1]], drawn);
        (outline, from.map(|at| at as i32))
    }

    /// The box that it is in, or none when it covers nothing.
    pub(crate) fn bounds(&self) -> Option<[i32; 4]> {
        let edges = bounds(&self.lines().0).map(|edge| edge as i32);
        let all: [i32; 4] = std::array::from_fn(|i| match i {
            0 | 1 => edges[i].max(self.within[i]),
            _ => edges[i].min(self.within[i]),
        });
        (all[0] < all[2] && all[1] < all[3]).then_some(all)
    }

    fn new(geometry: &Geometry, matrix: Matrix, within: [i32; 4], drawn: Drawn) -> Self {
        let mut new = Self {
            segments: geometry.segments().into(),
            matrix,
            drawn,
            within,
            clip: None,
            bits: vec![],
        };
        new.bits = new.bits();
        new
    }

    fn bits(&self) -> Vec<u64> {
        let mut out: Vec<u64> = self.matrix.iter().map(|part| part.to_bits()).collect();
        out.extend(self.within.iter().map(|edge| *edge as u64));
        let mut push = |tag: u64, parts: &[f32]| {
            out.push(tag);
            out.extend(parts.iter().map(|part| u64::from(part.to_bits())));
        };
        match &self.drawn {
            Drawn::Glyph(_) | Drawn::Around(..) => {}
            Drawn::Fill(rule) => push(u64::from(*rule == Rule::EvenOdd), &[]),
            Drawn::Stroke(pen) => {
                push(2 + pen.cap as u64 * 3 + pen.join as u64, &[pen.width]);
                push(pen.dashes.len() as u64, &pen.dashes);
                push(0, &[pen.miter, pen.offset]);
            }
        }
        for segment in self.segments.iter() {
            match *segment {
                Seg::Move(x, y) => push(0, &[x, y]),
                Seg::Line(x, y) => push(1, &[x, y]),
                Seg::Cubic(a, b, c, d, x, y) => push(2, &[a, b, c, d, x, y]),
                Seg::Close => push(3, &[]),
            }
        }
        out
    }

    /// The outline's coverage, or `None` when it covers nothing.
    pub fn rasterize(&self) -> Option<Mask> {
        let (lines, rule) = self.lines();
        let mut mask = fill(&lines, rule, self.within.map(f64::from))?;
        if let Some(clip) = &self.clip {
            clip.cut(&mut mask);
        }
        Some(mask)
    }

    /// The leftmost and rightmost place that it reaches between two heights.
    pub(crate) fn crossing(&self, heights: [f64; 2]) -> Option<[f64; 2]> {
        crossing(&self.lines().0, heights)
    }

    /// Straight parts around what it covers, in device pixels, and the rule by which they do.
    fn lines(&self) -> (Vec<Line>, Rule) {
        let [a, b, c, d, e, f] = self.matrix;
        let map = |[x, y]: Point| [a * x + c * y + e, b * x + d * y + f];
        // No part of the plane is stretched more than this.
        let scale = (a * a + b * b + c * c + d * d).sqrt();
        let contours = contours(&self.segments, scale);
        let mut lines = vec![];
        let mut close = |points: &[Point]| {
            let points: Vec<Point> = points.iter().copied().map(map).collect();
            lines.extend(closed(&points));
        };
        let rule = match &self.drawn {
            Drawn::Glyph(key) => {
                lines = exact_uniform_text::lines(key).unwrap_or_default();
                Rule::NonZero
            }
            Drawn::Around(key, pen) => {
                for points in exact_uniform_text::contours(key).unwrap_or_default() {
                    let contour = Contour {
                        points: points.into_iter().map(|point| (point, true)).collect(),
                        drawn: true,
                        closed: true,
                        along: None,
                    };
                    stroke(&contour, pen, 1., &mut |points| {
                        lines.extend(closed(points))
                    });
                }
                Rule::NonZero
            }
            Drawn::Fill(rule) => {
                for contour in &contours {
                    let points: Vec<Point> =
                        contour.points.iter().map(|(point, _)| *point).collect();
                    close(&points);
                }
                *rule
            }
            Drawn::Stroke(pen) => {
                for contour in contours {
                    let parts = match pen.dashes.is_empty() {
                        true => vec![contour],
                        false => dashes(&contour, &pen.dashes, pen.offset),
                    };
                    for part in &parts {
                        stroke(part, pen, scale, &mut close);
                    }
                }
                Rule::NonZero
            }
        };
        (lines, rule)
    }
}

impl PartialEq for Outline {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl Eq for Outline {}

impl Hash for Outline {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

/// The straight parts around what closed points enclose.
pub(crate) fn closed(points: &[Point]) -> Vec<Line> {
    let next = points.iter().cycle().skip(1);
    let lines = points.iter().zip(next);
    lines
        .filter_map(|(from, to)| Line::between(*from, *to))
        .collect()
}

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn plus(a: Point, b: Point, times: f64) -> Point {
    [a[0] + b[0] * times, a[1] + b[1] * times]
}

/// The direction from one point to another and how far it is, or `None` between equal ones.
pub(crate) fn direction(from: Point, to: Point) -> Option<(Point, f64)> {
    let by = plus(to, from, -1.);
    let length = (by[0] * by[0] + by[1] * by[1]).sqrt();
    (length > 0.).then(|| (by.map(|part| part / length), length))
}

/// Straight parts end to end. Each point says whether it is a corner of the outline, and not a
/// point of a curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Contour {
    pub points: Vec<(Point, bool)>,
    /// Whether anything is drawn from its first point, if only to where that is.
    pub drawn: bool,
    pub closed: bool,
    /// Which way a contour of no length runs.
    pub along: Option<Point>,
}

impl Contour {
    /// A point where the last one is adds nothing.
    fn push(&mut self, point: Point, corner: bool) {
        match self.points.last_mut() {
            Some((last, is_corner)) if *last == point => *is_corner |= corner,
            _ => self.points.push((point, corner)),
        }
    }
}

fn contours(segments: &[Seg], scale: f64) -> Vec<Contour> {
    let mut out: Vec<Contour> = vec![];
    let point = |x: f32, y: f32| [f64::from(x), f64::from(y)];
    let mut start = [0.; 2];
    let mut now = Contour::default();
    for segment in segments {
        if !matches!(segment, Seg::Move(..)) && now.points.is_empty() {
            // After a close, the next part starts where the closed one did.
            now.push(start, true);
        }
        now.drawn |= !matches!(segment, Seg::Move(..));
        match *segment {
            Seg::Move(x, y) => {
                out.push(std::mem::take(&mut now));
                start = point(x, y);
                now.push(start, true);
            }
            Seg::Line(x, y) => now.push(point(x, y), true),
            Seg::Cubic(ax, ay, bx, by, x, y) => {
                let from = now.points.last().expect("a start").0;
                let [a, b, to] = [point(ax, ay), point(bx, by), point(x, y)];
                // A chord is no farther from its curve than an eighth of the greatest second
                // derivative times the square of its step.
                let bend = |a: Point, b: Point, c: Point| {
                    let bend = plus(plus(a, c, 1.), b, -2.);
                    (bend[0] * bend[0] + bend[1] * bend[1]).sqrt()
                };
                let bend = bend(from, a, b).max(bend(a, b, to)) * scale;
                let steps = (bend * 0.75 / NEAR).sqrt().ceil().max(1.);
                for step in 1..steps as u32 {
                    let t = f64::from(step) / steps;
                    let u = 1. - t;
                    let parts = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
                    let at = [0, 1].map(|i| {
                        parts[0] * from[i] + parts[1] * a[i] + parts[2] * b[i] + parts[3] * to[i]
                    });
                    now.push(at, false);
                }
                now.push(to, true);
            }
            Seg::Close => {
                now.closed = true;
                if now.points.len() > 1 && now.points.last().map(|last| last.0) == Some(start) {
                    now.points.pop();
                }
                out.push(std::mem::take(&mut now));
            }
        }
    }
    out.push(now);
    out.retain(|contour| contour.drawn);
    out
}

/// The parts of a contour that its dashes draw.
pub(crate) fn dashes(contour: &Contour, lengths: &[f32], offset: f32) -> Vec<Contour> {
    let lengths: Vec<f64> = lengths.iter().map(|length| f64::from(*length)).collect();
    let period: f64 = lengths.iter().sum();
    if period <= 0. || !period.is_finite() {
        return vec![contour.clone()];
    }
    // Where in the list of dashes and gaps the contour starts.
    let mut left = f64::from(offset) - (f64::from(offset) / period).floor() * period;
    let mut at = 0;
    // A dash of no length at the very start is a dot there.
    while left >= lengths[at] && (left > 0. || lengths[at] > 0.) {
        left -= lengths[at];
        at = (at + 1) % lengths.len();
    }
    left = lengths[at] - left;
    let mut out: Vec<Contour> = vec![];
    let starts_drawn = at % 2 == 0;
    let mut now = starts_drawn.then(Contour::default);
    let ends = contour
        .points
        .iter()
        .chain(contour.points.first().filter(|_| contour.closed));
    for (&(from, corner), &(to, _)) in ends.clone().zip(ends.skip(1)) {
        if let Some(now) = &mut now {
            now.push(from, corner);
        }
        let Some((along, length)) = direction(from, to) else {
            continue;
        };
        let mut gone = 0.;
        while gone + left < length {
            gone += left;
            let cut = plus(from, along, gone);
            now = match now.take() {
                Some(mut dash) => {
                    dash.push(cut, true);
                    dash.along = Some(along);
                    out.push(dash);
                    None
                }
                None => {
                    let mut dash = Contour::default();
                    dash.push(cut, true);
                    Some(dash)
                }
            };
            at = (at + 1) % lengths.len();
            left = lengths[at];
        }
        left -= length - gone;
    }
    if let Some(mut last) = now {
        let end = match contour.closed {
            true => contour.points[0],
            false => *contour.points.last().expect("a contour has points"),
        };
        last.push(end.0, end.1);
        match out.first_mut() {
            // A dash runs on over the start of a closed contour.
            Some(first) if contour.closed && starts_drawn => {
                last.points.pop();
                last.points.append(&mut first.points);
                first.points = last.points;
            }
            None if contour.closed && starts_drawn => return vec![contour.clone()],
            _ => out.push(last),
        }
    }
    out
}

/// Gives the closed outlines whose union a stroke of a contour covers. They wind one way.
///
/// The union is that of a rectangle for each straight part, and of what each join and cap adds.
/// Edges that two of these share cancel, which leaves the two sides of the stroke.
pub(crate) fn stroke(contour: &Contour, pen: &Pen, scale: f64, close: &mut impl FnMut(&[Point])) {
    let radius = f64::from(pen.width) / 2.;
    let beside = |[x, y]: Point| [-y * radius, x * radius];
    let points = &contour.points;
    let count = points.len();
    let parts: Vec<Part> = (0..if contour.closed { count } else { count - 1 })
        .filter_map(|i| {
            let ((from, corner), (to, _)) = (points[i], points[(i + 1) % count]);
            let (along, length) = direction(from, to)?;
            Some(Part {
                from,
                to,
                along,
                length,
                corner,
            })
        })
        .collect();
    let cap = |at: Point, out: Point| -> Vec<Point> {
        let side = beside(out);
        let other = side.map(|part| -part);
        let ahead = out.map(|part| part * radius);
        let by = match pen.cap {
            Cap::Butt => vec![side, other],
            Cap::Square => vec![side, plus(side, ahead, 1.), plus(other, ahead, 1.), other],
            Cap::Round => arc(&[side, ahead, other], radius, scale),
        };
        by.into_iter().map(|by| plus(at, by, 1.)).collect()
    };
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        // A contour of no length shows its caps (SVG 2 §13.5.2).
        let (at, along) = (points[0].0, contour.along.unwrap_or([1., 0.]));
        close(&[cap(at, along), cap(at, along.map(|part| -part))].concat());
        return;
    };
    // The sides at 90 degrees one way from the direction of the contour and the other.
    let mut sides = [vec![], vec![]];
    for (i, part) in parts.iter().enumerate() {
        let before = match i {
            0 if contour.closed => last,
            0 => part,
            _ => &parts[i - 1],
        };
        let turn = cross(before.along, part.along);
        let along = before.along[0] * part.along[0] + before.along[1] * part.along[1];
        for (points, side) in sides.iter_mut().zip([1., -1.]) {
            let [from, to] = [before, part].map(|part| beside(part.along).map(|by| by * side));
            // The outer side is the one that the contour turns away from.
            let is_outer = if turn > 0. { side < 0. } else { side > 0. };
            let by = if is_outer {
                join(pen, [before, part], [from, to], along, radius, scale)
            } else if along > 0.
                && before.length.min(part.length) > radius * turn.abs() / (1. + along)
            {
                // The rectangles overlap, and their sides meet.
                vec![plus(from, to, 1.).map(|part| part / (1. + along))]
            } else {
                vec![from, [0.; 2], to]
            };
            points.extend(by.into_iter().map(|by| plus(part.from, by, 1.)));
        }
    }
    let [mut side, mut other] = sides;
    if contour.closed {
        other.reverse();
        close(&side);
        close(&other);
    } else {
        side.extend(cap(last.to, last.along));
        side.extend(other.into_iter().rev());
        side.extend(cap(first.from, first.along.map(|part| -part)));
        close(&side);
    }
}

/// A straight part of a contour.
struct Part {
    from: Point,
    to: Point,
    along: Point,
    length: f64,
    /// Whether it starts at a corner of the outline.
    corner: bool,
}

/// The points from the outer side of one part to that of the next, from where the two meet.
fn join(
    pen: &Pen,
    [before, part]: [&Part; 2],
    [from, to]: [Point; 2],
    along: f64,
    radius: f64,
    scale: f64,
) -> Vec<Point> {
    let limit = f64::from(pen.miter);
    match if part.corner { pen.join } else { Join::Round } {
        // Straight back, the arc is half a circle.
        Join::Round if along <= -1. + 1e-12 => {
            let ahead = before.along.map(|part| part * radius);
            arc(&[from, ahead, to], radius, scale)
        }
        Join::Round => arc(&[from, to], radius, scale),
        // The tip is as far as half the width over the sine of half the angle inside.
        Join::Miter if 2. <= limit * limit * (1. + along) => {
            let tip = plus(from, to, 1.).map(|part| part / (1. + along));
            vec![from, tip, to]
        }
        Join::Miter | Join::Bevel => vec![from, to],
    }
}

/// Points on a circle about the origin, from the first of these to the last, near enough to
/// each other that straight lines between them are near the circle. Each is less than half a
/// circle from the next.
pub(crate) fn arc(points: &[Point], radius: f64, scale: f64) -> Vec<Point> {
    let mut points = points.to_vec();
    loop {
        // The middles between neighbours, where a straight line would be too far.
        let middles: Vec<Option<Point>> = points
            .windows(2)
            .map(|pair| {
                let (along, length) = direction([0.; 2], plus(pair[0], pair[1], 1.))?;
                let is_far = (radius - length / 2.) * scale > NEAR;
                is_far.then(|| along.map(|part| part * radius))
            })
            .collect();
        if middles.iter().all(Option::is_none) {
            return points;
        }
        let middles = middles.into_iter().chain([None]);
        points = std::iter::zip(points, middles)
            .flat_map(|(point, middle)| [Some(point), middle])
            .flatten()
            .collect();
    }
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
