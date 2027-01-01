use crate::{Face, font};
use skrifa::{
    GlyphId, MetadataProvider,
    instance::Size,
    outline::{DrawSettings, OutlinePen, pen::PathStyle},
};
use std::ops::Range;

/// All that a glyph's coverage depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphKey {
    pub face: Face,
    pub glyph: u16,
    /// The bits of the font size in CSS pixels, and of the device pixels in one.
    pub size: u32,
    pub scale: u32,
    /// Quarters of a device pixel that the glyph stands right of a whole one.
    pub quarter: u8,
}

/// In two words, because a page looks up each of its letters.
impl std::hash::Hash for GlyphKey {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let glyph = u64::from(self.glyph) | u64::from(self.quarter) << 16;
        state.write_u64(u64::from(self.face.index()) | u64::from(self.size) << 32);
        state.write_u64(u64::from(self.scale) | glyph << 32);
    }
}

/// The part of each device pixel that a glyph covers, in steps of 1/255. The mask's left and
/// top edges are in pixels from the glyph's origin on the baseline, down and to the right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

pub type Point = [f64; 2];

/// Which parts of the plane an outline encloses, by how often it winds around them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    NonZero,
    EvenOdd,
    /// What outlines wind around so many times, all the same way.
    AtLeast(i32),
}

/// A straight piece of an outline from its upper end to its lower one.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    from: Point,
    to: Point,
    winding: i32,
}

impl Line {
    /// The piece between two points, y down. A level one encloses nothing.
    pub fn between(from: Point, to: Point) -> Option<Self> {
        if from[1] < to[1] {
            let winding = 1;
            Some(Self { from, to, winding })
        } else if from[1] > to[1] {
            let (from, to, winding) = (to, from, -1);
            Some(Self { from, to, winding })
        } else {
            None
        }
    }

    /// The same, wound around so many times.
    pub fn times(self, turns: i32) -> Self {
        let winding = self.winding * turns;
        Self { winding, ..self }
    }

    #[inline]
    fn x(&self, y: f64) -> f64 {
        let part = (y - self.from[1]) / (self.to[1] - self.from[1]);
        self.from[0] + (self.to[0] - self.from[0]) * part
    }
}

/// Gives the straight parts of an outline in device pixels, y down.
struct Parts<F> {
    scale: f64,
    right: f64,
    start: Point,
    at: Point,
    /// Takes where a part starts and ends. None starts another contour.
    give: F,
}

impl<F: FnMut(Option<[Point; 2]>)> Parts<F> {
    fn point(&self, x: f32, y: f32) -> Point {
        [
            f64::from(x) * self.scale + self.right,
            -f64::from(y) * self.scale,
        ]
    }

    fn line(&mut self, to: Point) {
        let from = std::mem::replace(&mut self.at, to);
        (self.give)(Some([from, to]));
    }
}

impl<F: FnMut(Option<[Point; 2]>)> OutlinePen for Parts<F> {
    fn move_to(&mut self, x: f32, y: f32) {
        (self.give)(None);
        self.at = self.point(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line(self.point(x, y));
    }

    /// Enough equal steps that no line is farther than 1/256 of a pixel from its curve, which
    /// is a quarter of the second difference over the square of the steps.
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at, self.point(cx, cy), self.point(x, y));
        let bend = [0, 1].map(|i| a[i] - 2. * b[i] + c[i]);
        let bend = (bend[0] * bend[0] + bend[1] * bend[1]).sqrt();
        let steps = (bend * 64.).sqrt().ceil().max(1.);
        for step in 1..steps as u32 {
            let t = f64::from(step) / steps;
            let u = 1. - t;
            self.line([0, 1].map(|i| u * u * a[i] + 2. * u * t * b[i] + t * t * c[i]));
        }
        self.line(c);
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        unreachable!("the bundled fonts' outlines are quadratic");
    }

    fn close(&mut self) {
        self.line(self.start);
    }
}

/// The coverage of a glyph, or `None` when it has no outline, as a space.
pub fn rasterize(key: &GlyphKey) -> Option<Mask> {
    fill(&lines(key)?, Rule::NonZero, ANYWHERE)
}

/// The leftmost and rightmost place that an outline reaches between two heights. `None` when it has none
/// there.
pub fn crossing(lines: &[Line], [top, bottom]: [f64; 2]) -> Option<[f64; 2]> {
    let within = lines.iter().filter_map(|line| {
        let (from, to) = (line.from[1].max(top), line.to[1].min(bottom));
        (from < to).then(|| [line.x(from), line.x(to)])
    });
    let ends =
        |[left, right]: [f64; 2], [a, b]: [f64; 2]| [left.min(a).min(b), right.max(a).max(b)];
    let [left, right] = within.fold([f64::MAX, f64::MIN], ends);
    (left < right).then_some([left, right])
}

/// A glyph's outline, in pixels from its origin, down and to the right.
pub fn lines(key: &GlyphKey) -> Option<Vec<Line>> {
    let mut lines = vec![];
    parts(key, |part| {
        lines.extend(part.and_then(|[from, to]| Line::between(from, to)));
    })?;
    Some(lines)
}

/// The points of each of its contours, which are closed.
pub fn contours(key: &GlyphKey) -> Option<Vec<Vec<Point>>> {
    let mut contours: Vec<Vec<Point>> = vec![];
    parts(key, |part| match (part, contours.last_mut()) {
        (Some([from, to]), Some(points)) if from != to => points.push(from),
        (None, _) => contours.push(vec![]),
        _ => {}
    })?;
    Some(contours)
}

fn parts(key: &GlyphKey, give: impl FnMut(Option<[Point; 2]>)) -> Option<()> {
    let font = font(key.face.file());
    let size = f32::from_bits(key.size);
    let scale = f64::from(size) * f64::from(f32::from_bits(key.scale));
    let location = key.face.location(&font, size);
    let units = font.metrics(Size::unscaled(), &location).units_per_em;
    let mut parts = Parts {
        scale: scale / f64::from(units),
        right: f64::from(key.quarter) / 4.,
        start: [0.; 2],
        at: [0.; 2],
        give,
    };
    // This path style is the one that keeps the fractions of a varied outline.
    let settings =
        DrawSettings::unhinted(Size::unscaled(), &location).with_path_style(PathStyle::HarfBuzz);
    font.outline_glyphs()
        .get(GlyphId::from(key.glyph))?
        .draw(settings, &mut parts)
        .ok()?;
    Some(())
}

/// The whole left, top, right and bottom edges of the pixels that outlines reach.
pub fn bounds(lines: &[Line]) -> [f64; 4] {
    let ends = lines.iter().flat_map(|line| [line.from, line.to]);
    let bounds = ends.fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[left, top, right, bottom], [x, y]| [left.min(x), top.min(y), right.max(x), bottom.max(y)],
    );
    let [left, top, right, bottom] = bounds;
    [left.floor(), top.floor(), right.ceil(), bottom.ceil()]
}

/// The exact area that closed outlines enclose in each pixel. Outlines may overlap, as those of
/// a variable font do: an area is what they enclose together and not the sum. The mask holds
/// what is within these whole left, top, right and bottom edges.
pub fn fill(lines: &[Line], rule: Rule, within: [f64; 4]) -> Option<Mask> {
    let edges_of = bounds(lines);
    let (left, top) = (edges_of[0].max(within[0]), edges_of[1].max(within[1]));
    let (right, bottom) = (edges_of[2].min(within[2]), edges_of[3].min(within[3]));
    // Not a number, or less than none, is no pixels.
    let (width, height) = ((right - left) as usize, (bottom - top) as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let (coming, lines) = edges(lines);
    let mut coming = coming.into_iter().peekable();
    let mut coverage = Vec::with_capacity(width * height);
    let mut row = Row {
        left,
        rule,
        area: vec![0.; width],
        onward: vec![0.; width + 1],
    };
    let mut inside: Vec<Edge> = Vec::with_capacity(16);
    let mut cuts: Vec<f64> = Vec::with_capacity(16);
    let mut parts: Vec<Line> = Vec::with_capacity(32);
    let mut across: Vec<Across> = Vec::with_capacity(16);
    for y in 0..height {
        let (from, to) = (top + y as f64, top + (y + 1) as f64);
        inside.extend(std::iter::from_fn(|| coming.next_if(|edge| edge.top < to)));
        inside.retain(|edge| edge.bottom > from);
        if inside.is_empty() {
            coverage.resize(coverage.len() + width, 0);
            continue;
        }
        // Between these heights no edge starts or ends.
        cuts.clear();
        cuts.extend([from, to]);
        let ends = inside.iter().flat_map(|edge| [edge.top, edge.bottom]);
        cuts.extend(ends.filter(|y| *y > from && *y < to));
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        row.area.fill(0.);
        row.onward.fill(0.);
        for band in cuts.windows(2) {
            let (from, to) = (band[0], band[1]);
            parts.clear();
            across.clear();
            for edge in &mut inside {
                if edge.top <= from && edge.bottom >= to {
                    across.push(edge.across(&lines, [from, to], &mut parts));
                }
            }
            sort_few(&mut across, |edge| edge.middle);
            // One edge after the other, each has the outline on the same side all the way down.
            if across.windows(2).all(|pair| pair[0].far <= pair[1].near) {
                let mut winding = 0;
                for edge in &across {
                    row.cross(&mut winding, edge.winding, &parts[edge.parts.clone()]);
                }
            } else {
                row.cross_apart(&parts, to);
            }
        }
        let mut all = 0.;
        coverage.extend(row.area.iter().zip(&row.onward).map(|(area, onward)| {
            all += onward;
            // Half a step goes up, however the sum was rounded.
            ((area + all) * 255. + 0.500_001) as u8
        }));
    }
    Some(Mask {
        left: left as i32,
        top: top as i32,
        width: width as u32,
        height: height as u32,
        coverage,
    })
}

/// Lines that follow one another down an outline.
struct Edge {
    top: f64,
    bottom: f64,
    winding: i32,
    /// The first line that reaches below the last band.
    next: usize,
}

/// What an edge does in a band of a row.
struct Across {
    near: f64,
    far: f64,
    /// Twice the place halfway between its two ends.
    middle: f64,
    winding: i32,
    parts: Range<usize>,
}

/// The edges of outlines, the highest first, and the lines of each, from its top to its bottom.
fn edges(outlines: &[Line]) -> (Vec<Edge>, Vec<Line>) {
    let mut edges: Vec<Edge> = Vec::with_capacity(16);
    let mut lines: Vec<Line> = Vec::with_capacity(outlines.len());
    let follows = |a: &Line, b: &Line| {
        a.winding == b.winding
            && if a.winding > 0 {
                a.to == b.from
            } else {
                a.from == b.to
            }
    };
    for run in outlines.chunk_by(follows) {
        let next = lines.len();
        lines.extend(run);
        if run[0].winding < 0 {
            lines[next..].reverse();
        }
        edges.push(Edge {
            top: lines[next].from[1],
            bottom: lines[lines.len() - 1].to[1],
            winding: run[0].winding,
            next,
        });
    }
    edges.sort_by(|a, b| a.top.total_cmp(&b.top));
    (edges, lines)
}

impl Edge {
    /// Gives what this has between two heights to `parts`.
    fn across(&mut self, lines: &[Line], [from, to]: [f64; 2], parts: &mut Vec<Line>) -> Across {
        while lines[self.next].to[1] <= from {
            self.next += 1;
        }
        let (first, winding) = (parts.len(), self.winding);
        let start = lines[self.next].x(from);
        let (mut at, mut near, mut far) = ([start, from], start, start);
        for line in &lines[self.next..] {
            let ends = line.to[1] >= to;
            let end = if ends { [line.x(to), to] } else { line.to };
            parts.push(Line {
                from: at,
                to: end,
                winding,
            });
            (at, near, far) = (end, near.min(end[0]), far.max(end[0]));
            if ends {
                break;
            }
        }
        Across {
            near,
            far,
            middle: start + at[0],
            winding,
            parts: first..parts.len(),
        }
    }
}

/// Sorts a few values that are nearly in order.
fn sort_few<T>(values: &mut [T], by: impl Fn(&T) -> f64) {
    for i in 1..values.len() {
        let mut j = i;
        while j > 0 && by(&values[j - 1]) > by(&values[j]) {
            values.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// A row of pixels while its edges are crossed from left to right.
struct Row {
    left: f64,
    rule: Rule,
    /// What edges cover of the pixels they cross, and of every pixel from one on.
    area: Vec<f64>,
    onward: Vec<f64>,
}

impl Row {
    fn is_inside(&self, winding: i32) -> bool {
        match self.rule {
            Rule::NonZero => winding != 0,
            Rule::EvenOdd => winding % 2 != 0,
            Rule::AtLeast(times) => winding.abs() >= times,
        }
    }

    /// Crosses an edge of these parts. It covers what is right of it if the outline begins there, and
    /// uncovers that if the outline ends.
    fn cross(&mut self, winding: &mut i32, turn: i32, parts: &[Line]) {
        let before = self.is_inside(*winding);
        *winding += turn;
        let sign = match (before, self.is_inside(*winding)) {
            (false, true) => 1.,
            (true, false) => -1.,
            _ => return,
        };
        for part in parts {
            self.cover(part, sign);
        }
    }

    fn cover(&mut self, part: &Line, sign: f64) {
        let width = self.area.len();
        let (above, below) = (part.from[0], part.to[0]);
        let (near, far) = (above.min(below) - self.left, above.max(below) - self.left);
        let height = sign * (part.to[1] - part.from[1]);
        let past = (far.max(-1.) + 1.) as usize;
        let start = near as usize;
        if start + 1 == past && near >= 0. && past <= width {
            self.area[start] += height * (past as f64 - (near + far) / 2.);
        } else if start < past {
            let end = past.min(width);
            let slots = self.area.iter_mut().enumerate().take(end).skip(start);
            if far - near < 1e-9 {
                for (x, slot) in slots {
                    *slot += height * (x as f64 + 1. - near).clamp(0., 1.);
                }
            } else {
                for (x, slot) in slots {
                    let e = x as f64 + 1.;
                    *slot += height * ((held(e - near) - held(e - far)) / (far - near));
                }
            }
        }
        self.onward[past.min(width)] += height;
    }

    /// Crosses edges that touch or cross one another in this band. Between the ends of their parts
    /// each is straight, and is taken once, in the pieces that the others cut it into: a split of
    /// the band at each crossing would take every line again, and folds have thousands.
    fn cross_apart(&mut self, parts: &[Line], to: f64) {
        // A part begins where the last one of its edge ends, or with the band.
        let mut cuts: Vec<f64> = parts.iter().map(|part| part.from[1]).chain([to]).collect();
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        let near = |line: &Line| line.from[0].min(line.to[0]);
        let far = |line: &Line| line.from[0].max(line.to[0]);
        let (mut across, mut turns): (Vec<Line>, _) = (vec![], vec![]);
        for band in cuts.windows(2) {
            let through = |part: &&Line| part.from[1] <= band[0] && part.to[1] >= band[1];
            let straight = |part: &Line| Line {
                from: [part.x(band[0]), band[0]],
                to: [part.x(band[1]), band[1]],
                ..*part
            };
            across.clear();
            across.extend(parts.iter().filter(through).map(straight));
            across.sort_unstable_by(|a, b| near(a).total_cmp(&near(b)));
            // Lines in one order from top to bottom do not cross, however far they reach over one another.
            let apart = across.is_sorted_by(|a, b| a.from[0] <= b.from[0] && a.to[0] <= b.to[0]);
            let end = if apart { 0 } else { across.len() };
            // The first line that is not wholly left of this one, and the winding of those before it.
            let (mut first, mut passed) = (0, 0);
            for (i, line) in across.iter().enumerate() {
                while first < i && (apart || far(&across[first]) <= near(line)) {
                    passed += across[first].winding;
                    first += 1;
                }
                // The winding just left of its top. It turns wherever another line comes across.
                let mut left = passed;
                let after = (i + 1..end).take_while(|j| near(&across[*j]) < far(line));
                for j in (first..i).chain(after) {
                    #[cfg(test)]
                    tests::STEPS.set(tests::STEPS.get() + 1);
                    let [above, below] = [across[j].from, across[j].to].map(|end| end[0]);
                    let (above, below) = (above - line.from[0], below - line.to[0]);
                    // Lines in one place are in the order that they are listed in.
                    let is_left = |by| i32::from((by, j) < ([0., 0.], i)) * across[j].winding;
                    let (starts, ends) = (is_left([above, below]), is_left([below, above]));
                    left += starts;
                    if starts != ends {
                        turns.push((above / (above - below), ends - starts));
                    }
                }
                turns.sort_unstable_by(|a: &(f64, i32), b| a.0.total_cmp(&b.0));
                let mut from = line.from;
                for (part, turn) in turns.drain(..).chain([(1., 0)]) {
                    let to = [0, 1].map(|i| line.from[i] + (line.to[i] - line.from[i]) * part);
                    let piece = Line { from, to, ..*line };
                    self.cross(&mut { left }, line.winding, &[piece]);
                    (from, left) = (to, left + turn);
                }
            }
        }
    }
}

/// Edges that hold every outline.
pub const ANYWHERE: [f64; 4] = [
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
    f64::INFINITY,
    f64::INFINITY,
];

/// The integral of a value held between 0 and 1.
#[inline]
fn held(x: f64) -> f64 {
    if x <= 0. {
        0.
    } else if x < 1. {
        x * x / 2.
    } else {
        x - 0.5
    }
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
