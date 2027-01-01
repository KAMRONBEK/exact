//! A border whose sides differ or have a pattern, as boxes and as masks that its colours are shown
//! through.
//!
//! A side is what of the border is between two lines, each from a corner of the box through that corner
//! of the padding box. Between the corners a solid one is a box, and only what is near a corner needs a
//! mask.
use crate::{
    Shape,
    lower::{Corners, Quad},
    outline::{Contour, Pen, arc, closed, dashes, direction, stroke},
};
use exact_scene::KernelBorderStyle;
use exact_uniform_text::{Line, Mask, Point, Rule, fill};
use exact_vector::record::{Cap, Join};
use std::sync::Arc;

/// The widest and tallest mask, in device pixels. A larger part has several.
const LONGEST: i32 = 256;
/// The sides of the box whose corner stands for that corner of every other.
const FAR: f32 = 65536.;
/// The colour of a side that is not there, or that is clear.
const NONE: u8 = 4;
/// More dashes than are ever over one point.
const MANY: i32 = 1 << 20;
/// Whether a corner is at the right and at the lower end of its box, in the order of [`Corners`].
const ENDS: [[usize; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];

/// How a side is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pattern {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl Pattern {
    /// By a side's byte of the scene's `BorderPattern`, or of none.
    pub(crate) fn of(byte: u8) -> Self {
        match KernelBorderStyle::of(byte.into()) {
            Some(KernelBorderStyle::Dashed) => Self::Dashed,
            Some(KernelBorderStyle::Dotted) => Self::Dotted,
            _ => Self::Solid,
        }
    }
}

/// The border between two boxes. Its sides are in the order top, right, bottom, left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub outer: Shape,
    pub inner: Shape,
    /// Red, green, blue and alpha of each side, not premultiplied.
    pub colours: [[u8; 4]; 4],
    pub patterns: [Pattern; 4],
    /// The index of its group in the page.
    pub group: u32,
}

/// What draws a part of a border.
pub enum Part {
    Box(Quad),
    /// A colour through a mask from this device pixel.
    Mask([i32; 2], [u8; 4], Arc<Covering>),
}

impl Border {
    /// How wide each side is.
    fn widths(&self) -> [f32; 4] {
        [1, 2, 3, 0].map(|i| (self.inner.edges[i] - self.outer.edges[i]).abs())
    }

    /// How far a corner reaches into the box.
    fn reach(&self, corner: usize) -> [f32; 2] {
        let radii = [self.outer.corners.x, self.outer.corners.y];
        [0, 1].map(|axis| {
            let edge = axis + 2 * ENDS[corner][axis];
            let width = (self.inner.edges[edge] - self.outer.edges[edge]).abs();
            width.max(radii[axis][corner])
        })
    }

    /// The boxes that draw it, and then the masks. Only the masks of colours that meet share a pixel.
    pub fn parts(&self) -> Vec<Part> {
        let widths = self.widths();
        let mut wide = (0..4).filter(|side| widths[*side] > 0.);
        let first = wide.next().map_or([0; 4], |side| self.colours[side]);
        let quad = |outer, hole, colour: [u8; 4]| {
            let group = self.group;
            let quad = Quad {
                outer,
                hole,
                group,
                colour,
            };
            (colour[3] != 0).then_some(Part::Box(quad))
        };
        let solid = |side: usize| self.patterns[side] == Pattern::Solid;
        if (0..4).all(solid) && wide.all(|side| self.colours[side] == first) {
            return quad(self.outer, self.inner, first).into_iter().collect();
        }
        let (outer, inner) = (self.outer.edges, self.inner.edges);
        // The whole pixels where the corners end, unless they meet.
        let cells = |axis: usize| {
            let far = |end: usize| {
                let corners = (0..4).filter(|corner| ENDS[*corner][axis] == end);
                corners
                    .map(|corner| self.reach(corner)[axis])
                    .fold(0., f32::max)
            };
            let [start, end] = [outer[axis], outer[axis + 2]];
            let (near, last) = ((start + far(0)).ceil(), (end - far(1)).floor());
            match near < last {
                true => vec![start.floor(), near, last, end.ceil()],
                false => vec![start.floor(), end.ceil()],
            }
        };
        let [columns, rows] = [cells(0), cells(1)];
        // A pixel that two sides are in needs a mask.
        let apart = |axis: usize| inner[axis].ceil() <= inner[axis + 2].floor();
        let across = columns.len() == 4 && apart(1);
        let down = rows.len() == 4 && apart(0);
        let mut out = vec![];
        let mut run = |side: usize, edges: [f32; 4]| {
            if !solid(side) {
                let [left, top, right, bottom] = edges;
                let pixels = [left.floor(), top.floor(), right.ceil(), bottom.ceil()];
                self.masks(pixels, &[side], None, &mut out);
            } else if widths[side] > 0. {
                let corners = Corners::default();
                let run = Shape { edges, corners };
                out.extend(quad(run, Shape::default(), self.colours[side]));
            }
        };
        if across {
            run(0, [columns[1], outer[1], columns[2], inner[1]]);
            run(2, [columns[1], inner[3], columns[2], outer[3]]);
        }
        if down {
            run(1, [inner[2], rows[1], outer[2], rows[2]]);
            run(3, [outer[0], rows[1], inner[0], rows[2]]);
        }
        let corners = columns.len() + rows.len() == 8;
        for (i, x) in columns.windows(2).enumerate() {
            for (j, y) in rows.windows(2).enumerate() {
                let between = [columns.len() == 4 && i == 1, rows.len() == 4 && j == 1];
                if between == [true, true] || between[0] && across || between[1] && down {
                    continue;
                }
                let edges = [x[0], y[0], x[1], y[1]];
                let corner = ENDS.iter().position(|ends| *ends == [i / 2, j / 2]);
                match corner
                    .filter(|_| corners)
                    .map(|corner| [corner, (corner + 3) % 4])
                {
                    // A pattern depends on how long a side is.
                    Some(sides) if sides.into_iter().all(solid) => {
                        self.masks(edges, &sides, Some(sides[0]), &mut out);
                    }
                    Some(sides) => self.masks(edges, &sides, None, &mut out),
                    None => self.masks(edges, &[0, 1, 2, 3], None, &mut out),
                }
            }
        }
        out
    }

    /// Adds the masks of what is of some sides in a box of whole pixels, which depends on nothing but
    /// `corner` if there is one.
    fn masks(&self, edges: [f32; 4], shown: &[usize], corner: Option<usize>, out: &mut Vec<Part>) {
        let widths = self.widths();
        let mut colours = vec![];
        let sides = std::array::from_fn(|side| {
            let colour = self.colours[side];
            if !shown.contains(&side) || widths[side] == 0. || colour[3] == 0 {
                return NONE;
            }
            let known = colours.iter().position(|known| *known == colour);
            known.unwrap_or_else(|| {
                colours.push(colour);
                colours.len() - 1
            }) as u8
        });
        let [left, top, right, bottom] = edges.map(|edge| edge as i32);
        let from = |start: i32, end: i32| (start..end).step_by(LONGEST as usize);
        for (x, y) in from(top, bottom).flat_map(|y| from(left, right).map(move |x| (x, y))) {
            for (nth, colour) in colours.iter().enumerate() {
                let covering = Covering {
                    border: self.moved([x, y], corner),
                    size: [(right - x).min(LONGEST), (bottom - y).min(LONGEST)],
                    sides,
                    patterns: std::array::from_fn(|side| match sides[side] {
                        NONE => Pattern::Solid,
                        _ => self.patterns[side],
                    }),
                    nth: nth as u8,
                    alphas: std::array::from_fn(|i| colours.get(i).map_or(0, |colour| colour[3])),
                };
                out.push(Part::Mask([x, y], *colour, Arc::new(covering)));
            }
        }
    }

    /// The bits of the edges and radii of both boxes from a device pixel. With a corner, they are those
    /// of a box that has only that one.
    fn moved(&self, from: [i32; 2], corner: Option<usize>) -> [[u32; 12]; 2] {
        [self.outer, self.inner].map(
            |Shape {
                 mut edges,
                 mut corners,
             }| {
                for (i, edge) in edges.iter_mut().enumerate() {
                    *edge -= from[i % 2] as f32;
                }
                if let Some(corner) = corner {
                    for axis in [0, 1] {
                        let end = ENDS[corner][axis];
                        let [near, far] = [axis + 2 * end, axis + 2 - 2 * end];
                        edges[far] = edges[near] + if end == 0 { FAR } else { -FAR };
                    }
                    for radii in [&mut corners.x, &mut corners.y] {
                        *radii = std::array::from_fn(|i| if i == corner { radii[i] } else { 0. });
                    }
                }
                let mut parts = edges.into_iter().chain(corners.x).chain(corners.y);
                std::array::from_fn(|_| parts.next().map_or(0, f32::to_bits))
            },
        )
    }
}

/// How much of each pixel one colour of a border is to be shown through. Where colours meet, each that
/// is over another hides some of it, and the mask of that one makes up for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Covering {
    /// The outer and the inner box, from the mask's corner.
    border: [[u32; 12]; 2],
    size: [i32; 2],
    /// The colour of each side.
    sides: [u8; 4],
    patterns: [Pattern; 4],
    /// Which colour this is for. Those after it are drawn over it.
    nth: u8,
    /// How opaque each is.
    alphas: [u8; 4],
}

impl Covering {
    pub fn mask(&self) -> Option<Mask> {
        let [width, height] = self.size.map(|side| side as usize);
        let sides = Sides::of(self);
        // What is covered by the sides that have this colour or a later one. Together they have no gap.
        let from = |nth: u8| {
            let mut covered = vec![0; width * height];
            let shown = (0..4).filter(|side| self.sides[*side] != NONE && self.sides[*side] >= nth);
            sides.cover(shown.collect(), self.size, &mut covered);
            covered
        };
        let mut coverage = from(self.nth);
        // How much is seen through the later ones, in steps of 1 / 255².
        let mut through = vec![255 * 255; width * height];
        let last = self.sides.into_iter().filter(|side| *side != NONE).max()?;
        let mut next = vec![0; width * height];
        for nth in (self.nth + 1..=last).rev() {
            let these = from(nth);
            let alpha = u32::from(self.alphas[usize::from(nth)]);
            for ((through, these), next) in through.iter_mut().zip(&these).zip(&next) {
                *through -= u32::from(these - next.min(these)) * alpha;
            }
            next = these;
        }
        for ((part, next), through) in coverage.iter_mut().zip(next).zip(through) {
            let own = u32::from(part.saturating_sub(next));
            *part = ((own * 255 * 255 + through / 2) / through.max(1)).min(255) as u8;
        }
        coverage.iter().any(|part| *part != 0).then_some(Mask {
            left: 0,
            top: 0,
            width: width as u32,
            height: height as u32,
            coverage,
        })
    }
}

/// A border's sides, from a mask's corner.
struct Sides {
    outer: Rounded,
    inner: Rounded,
    widths: [f64; 4],
    colours: [u8; 4],
    /// Those of sides that are too short for one are solid.
    patterns: [Pattern; 4],
    /// The line halfway between the boxes, from the top side's left end, if a corner of the padding box is
    /// round and a side has a pattern.
    middle: Option<Contour>,
    /// Around the outside, and back around the inside.
    ring: Vec<Line>,
}

impl Sides {
    fn of(covering: &Covering) -> Self {
        let [outer, inner] = covering.border.map(|bits| {
            let bits = bits.map(|bits| f64::from(f32::from_bits(bits)));
            let part = |from: usize| std::array::from_fn(|i| bits[from + i]);
            Rounded {
                edges: part(0),
                radii: [part(4), part(8)],
            }
        });
        let mut ring = closed(&outer.outline());
        let inside: Vec<Point> = inner.outline().into_iter().rev().collect();
        ring.extend(closed(&inside));
        let mut sides = Self {
            widths: [1, 2, 3, 0].map(|i| (inner.edges[i] - outer.edges[i]).abs()),
            outer,
            inner,
            colours: covering.sides,
            patterns: covering.patterns,
            middle: None,
            ring,
        };
        if sides.patterns != [Pattern::Solid; 4] {
            sides.middle = (0..4)
                .any(|corner| sides.is_round(corner))
                .then(|| sides.middle());
            sides.patterns = std::array::from_fn(|side| match sides.runs(side) {
                Some(_) => sides.patterns[side],
                None => Pattern::Solid,
            });
        }
        sides
    }

    /// Adds how much of each pixel some sides cover.
    fn cover(&self, mut left: Vec<usize>, size: [i32; 2], covered: &mut [u8]) {
        let within = [0., 0., f64::from(size[0]), f64::from(size[1])];
        while let Some(first) = left.pop() {
            let mut these = vec![first];
            let joined = |these: &[usize], left: &[usize]| {
                let joins = |side: &usize| these.iter().any(|other| self.joins(*side, *other));
                left.iter().position(joins)
            };
            while let Some(at) = joined(&these, &left) {
                these.push(left.swap_remove(at));
            }
            // A point is in the border, and in what belongs to these sides, and in a dash of theirs.
            let wedges = these.iter().flat_map(|side| closed(&self.wedge(*side)));
            let around = self.ring.iter().copied().chain(wedges);
            // Strokes wind the other way.
            let mut lines: Vec<Line> = around.map(|line| line.times(-MANY)).collect();
            let mut times = 2 * MANY;
            if self.patterns[first] != Pattern::Solid {
                times += 1;
                let count = if self.is_curved(first) {
                    1
                } else {
                    these.len()
                };
                for side in &these[..count] {
                    self.dashes(*side, within, &mut lines);
                }
            }
            let Some(mask) = fill(&lines, Rule::AtLeast(times), within) else {
                continue;
            };
            let rows = mask.coverage.chunks(mask.width as usize);
            for (row, y) in rows.zip(mask.top as usize..) {
                let from = y * size[0] as usize + mask.left as usize;
                for (part, own) in covered[from..].iter_mut().zip(row) {
                    *part = part.saturating_add(*own);
                }
            }
        }
    }

    /// Whether nothing is cut where two sides meet. Dashes of one kind and colour run on over a square
    /// corner, and around a round one they are those of one line.
    fn joins(&self, side: usize, other: usize) -> bool {
        let same = self.patterns[side] == self.patterns[other];
        same && match (self.patterns[side], self.is_curved(side)) {
            (Pattern::Solid, _) => true,
            (_, true) => self.is_curved(other) && self.pen(side) == self.pen(other),
            (_, false) => {
                let meet = (side + other) % 2 == 1 && self.colours[side] == self.colours[other];
                meet && !self.is_curved(other)
            }
        }
    }

    fn is_round(&self, corner: usize) -> bool {
        self.inner.radii(corner).iter().all(|radius| *radius > 0.)
    }

    /// Whether the dashes of a side follow the round line, as in Chrome, and not a straight one.
    fn is_curved(&self, side: usize) -> bool {
        self.is_round(side) || self.is_round((side + 1) % 4)
    }

    /// How wide the dashes of a side are along its line, and across it.
    fn pen(&self, side: usize) -> [f64; 2] {
        let width = self.widths[side];
        if !self.is_curved(side) || self.is_dots(side) {
            return [width; 2];
        }
        // More than the border there, whose edges then cut it.
        let beside = self.widths[(side + 1) % 4].max(self.widths[(side + 3) % 4]);
        [width, 2.2 * width.max(beside)]
    }

    /// Whether a side has round dots. Chrome draws smaller ones as squares.
    fn is_dots(&self, side: usize) -> bool {
        self.patterns[side] == Pattern::Dotted && self.widths[side] > 3.
    }

    /// How long the dashes of a side and the gaps between them are, or None where it is solid.
    fn runs(&self, side: usize) -> Option<Vec<f32>> {
        let width = self.widths[side];
        let closed = self.is_curved(side);
        let length = match &self.middle {
            Some(middle) if closed => {
                let next = middle.points.iter().cycle().skip(1);
                let parts = middle.points.iter().zip(next);
                parts
                    .filter_map(|(from, to)| direction(from.0, to.0))
                    .map(|(_, length)| length)
                    .sum()
            }
            _ => self.outer.edges[side % 2 + 2] - self.outer.edges[side % 2],
        };
        match self.patterns[side] {
            Pattern::Solid => None,
            _ if self.is_dots(side) => Some(dots(width, length, closed)),
            Pattern::Dotted if !closed => squares(width, length),
            pattern => {
                let [dash, gap] = match pattern {
                    Pattern::Dashed if width >= 3. => [2. * width, width],
                    Pattern::Dashed => [3. * width, 2. * width],
                    _ => [width; 2],
                };
                let least = 2. * dash + if closed { 2. } else { 1. } * gap;
                let [dash, gap] = match length {
                    _ if length <= 2. * dash => return None,
                    _ if length <= least => [dash, gap].map(|part| part * length / least),
                    _ if pattern == Pattern::Dotted => [dash, gap],
                    _ => [dash, fitted(length, dash, gap, closed)],
                };
                Some(vec![dash as f32, gap as f32])
            }
        }
    }

    /// Adds the dashes of a side that are in a box.
    fn dashes(&self, side: usize, within: [f64; 4], lines: &mut Vec<Line>) {
        let round = self.is_dots(side);
        let mut pen = Pen {
            width: self.pen(side)[1] as f32,
            cap: if round { Cap::Round } else { Cap::Butt },
            join: Join::Miter,
            miter: 4.,
            dashes: self.runs(side).unwrap_or_default(),
            offset: 0.,
        };
        // As far as a pointed corner of a dash reaches from its line.
        let reach = f64::from(pen.width * pen.miter / 2.);
        let line = match &self.middle {
            Some(middle) if self.is_curved(side) => middle.clone(),
            _ => {
                let [along, across] = [side % 2, (side + 1) % 2];
                let edge = [1, 2, 3, 0][side];
                let middle = (self.outer.edges[edge] + self.inner.edges[edge]) / 2.;
                // A dot stands with its middle on the line.
                let short = if round { self.widths[side] / 2. } else { 0. };
                let [from, to] = [along, along + 2].map(|edge| self.outer.edges[edge]);
                let from = from + short;
                let to = (to - short).min(within[along + 2] + reach);
                // A long side has thousands of dashes, so those before the box are passed over at once.
                let before = (within[along] - reach - from).max(0.);
                let passed = match pen.dashes[..] {
                    [dash, gap] => {
                        let period = f64::from(dash) + f64::from(gap);
                        (before / period).floor() * period
                    }
                    _ => {
                        pen.offset = before.floor() as f32;
                        before.floor()
                    }
                };
                let from = from + passed;
                let points = [from, to.max(from)].map(|at| {
                    let mut point = [0.; 2];
                    (point[along], point[across]) = (at, middle);
                    (point, true)
                });
                Contour {
                    points: points.into(),
                    ..Contour::default()
                }
            }
        };
        let near = |dash: &Contour| {
            (0..2).all(|axis| {
                let at = || dash.points.iter().map(|(point, _)| point[axis]);
                at().any(|at| at + reach > within[axis])
                    && at().any(|at| at - reach < within[axis + 2])
            })
        };
        for dash in dashes(&line, &pen.dashes, pen.offset)
            .iter()
            .filter(|dash| near(dash))
        {
            stroke(dash, &pen, 1., &mut |points| lines.extend(closed(points)));
        }
    }

    fn middle(&self) -> Contour {
        let edges = std::array::from_fn(|i| (self.outer.edges[i] + self.inner.edges[i]) / 2.);
        let [top, right, bottom, left] = self.widths;
        let less = |radii: [f64; 4], widths: [f64; 4]| {
            std::array::from_fn(|i| (radii[i] - widths[i] / 2.).max(0.))
        };
        let line = Rounded {
            edges,
            radii: [
                less(self.outer.radii[0], [left, right, right, left]),
                less(self.outer.radii[1], [top, top, bottom, bottom]),
            ],
        };
        let mut corners = [0, 1, 2, 3].map(|corner| line.arc(corner));
        // The line starts where the first corner ends.
        let start = corners[0].pop();
        let points = start
            .into_iter()
            .chain(corners[1..].concat())
            .chain(corners[0].clone());
        Contour {
            points: points.map(|point| (point, false)).collect(),
            closed: true,
            ..Contour::default()
        }
    }

    /// What of the box belongs to a side, clockwise.
    fn wedge(&self, side: usize) -> [Point; 5] {
        let (outer, inner) = (&self.outer, &self.inner);
        // From the box's corner through the padding box's, and into what is inside it.
        let end = |corner: usize| {
            let (from, at) = (outer.corner(corner), inner.corner(corner));
            let radii = inner.radii(corner);
            let by = [0, 1].map(|axis| at[axis] - from[axis]);
            let steps = by[0].abs() * radii[1] + by[1].abs() * radii[0];
            let more = match steps > 0. {
                true => radii[0] * radii[1] / steps,
                false => 0.,
            };
            [0, 1].map(|axis| at[axis] + by[axis] * more)
        };
        let next = (side + 1) % 4;
        let middle = [0, 1].map(|axis| (inner.edges[axis] + inner.edges[axis + 2]) / 2.);
        [
            outer.corner(side),
            outer.corner(next),
            end(next),
            middle,
            end(side),
        ]
    }
}

/// The gap that is nearest to `gap` of those that fill a line with dashes. Unless it is closed, a dash is
/// at each of its ends.
fn fitted(length: f64, dash: f64, gap: f64, closed: bool) -> f64 {
    let ends = if closed { 0. } else { 1. };
    let least = ((length + ends * gap) / (dash + gap)).floor().max(1.);
    let [wide, narrow] = [least, least + 1.].map(|count| (length - count * dash) / (count - ends));
    match narrow <= 0. || (wide - gap).abs() < (narrow - gap).abs() {
        true => wide,
        false => narrow,
    }
}

/// Each dot is a dash of no length with round ends.
fn dots(width: f64, length: f64, closed: bool) -> Vec<f32> {
    let gap = match length < 2. * width {
        true => length,
        // A hair less, so that rounding does not put the last one past the end.
        false => fitted(length, width, width, closed) * (1. - 1e-6),
    };
    vec![0., (width + gap) as f32]
}

/// Dots of whole pixels, up to three wide. Where they do not fill a line evenly, Chrome changes the gaps
/// at its ends by a pixel, and where that does not do, the dots there.
fn squares(width: f64, length: f64) -> Option<Vec<f32>> {
    let (dot, length) = (width.max(1.) as i32, length.round() as i32);
    let over = match length % (2 * dot) - dot {
        over if over == -dot && dot != 2 => dot,
        over => over,
    };
    let count = (length + dot - over) / (2 * dot);
    if count < 2 {
        return None;
    }
    let mut runs = vec![dot; 2 * count as usize];
    let last = runs.len() - 2;
    let by = over.signum();
    match over.abs() {
        _ if dot == 1 => runs[0] += over,
        1 => runs[1] += by,
        2 => {
            runs[1] += by;
            runs[last - 1] += by;
        }
        3 => [0, last - 1, last]
            .into_iter()
            .for_each(|run| runs[run] += 1),
        _ => {}
    }
    Some(runs.into_iter().map(|run| run as f32).collect())
}

/// A box with rounded corners: its left, top, right and bottom edges, and the radii across and down.
struct Rounded {
    edges: [f64; 4],
    radii: [[f64; 4]; 2],
}

impl Rounded {
    fn corner(&self, corner: usize) -> Point {
        [0, 1].map(|axis| self.edges[axis + 2 * ENDS[corner][axis]])
    }

    /// The radii of a corner. One that a wide side opposite has cut off is no wider than the box.
    fn radii(&self, corner: usize) -> Point {
        [0, 1].map(|axis| self.radii[axis][corner].min(self.edges[axis + 2] - self.edges[axis]))
    }

    /// Clockwise from the lower end of its top left corner.
    fn outline(&self) -> Vec<Point> {
        (0..4).flat_map(|corner| self.arc(corner)).collect()
    }

    fn arc(&self, corner: usize) -> Vec<Point> {
        let (at, radii) = (self.corner(corner), self.radii(corner));
        if radii[0] <= 0. || radii[1] <= 0. {
            return vec![at];
        }
        let out = ENDS[corner].map(|end| end as f64 * 2. - 1.);
        // Every other corner begins on an upright side.
        let mut ends = [[out[0], 0.], [0., out[1]]];
        if corner % 2 == 1 {
            ends.reverse();
        }
        let arc = arc(&ends, 1., radii[0].max(radii[1]));
        let place = |by: Point| [0, 1].map(|axis| at[axis] + (by[axis] - out[axis]) * radii[axis]);
        arc.into_iter().map(place).collect()
    }
}

#[cfg(test)]
#[path = "border_tests.rs"]
mod tests;
