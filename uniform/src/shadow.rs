//! The shadow of a box, or of its edges inside it: its shape, blurred by a Gaussian whose deviation is half the blur
//! (CSS Backgrounds 3 §7.1.1), as a mask on the atlas.
//!
//! The integrals of the Gaussian come from a table made by arithmetic alone, because `exp` and
//! `erf` differ between machines.
use crate::{Corners, Shape};
use exact_uniform_text::Mask;
use std::sync::OnceLock;

/// The largest deviation that is drawn at full size. A mask of a larger one has cells of several
/// pixels, over which the shadow changes by less than a step.
const FULL: f64 = 32.;
/// Beyond so many deviations a shadow is less than half of 1/255.
const REACH: f64 = 3.;

/// The blurred shape of a box in cells, from a whole device pixel. Its sides are no longer than
/// they need be, because between its corners every row and every column is the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Blurred {
    pub size: [u32; 2],
    /// The bits of the box's edges, of its corners' radii in x and in y, and of the deviation.
    edges: [u64; 4],
    x: [u64; 4],
    y: [u64; 4],
    deviation: u64,
}

/// The shadow of a box outside it, or that of its edges inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub mask: Blurred,
    /// The whole device pixel of the mask's first cell.
    pub origin: [i32; 2],
    /// How many pixels wide and tall a cell is.
    pub cell: u32,
    /// The column and the row that repeat, and how often each does.
    pub middle: [u32; 2],
    pub again: [u32; 2],
    /// The box. The shadow is cut out of it, or is all that is in it and not in the mask.
    pub of: Shape,
    pub inset: bool,
    /// The index of its group in the page.
    pub group: u32,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// The Gaussian's integral and that one's, at steps of 1/`STEPS` from `-END`.
struct Table(Vec<[f64; 2]>);
const STEPS: f64 = 256.;
const END: f64 = 4.;

/// `e` to the power of `-x`, for `x` from 0 to 8.
pub(crate) fn decay(x: f64) -> f64 {
    let part = -x / 1024.;
    let mut power = 1. + part * (1. + part / 2. * (1. + part / 3. * (1. + part / 4.)));
    for _ in 0..10 {
        power *= power;
    }
    power
}

impl Table {
    fn get() -> &'static Self {
        static TABLE: OnceLock<Table> = OnceLock::new();
        TABLE.get_or_init(|| {
            let height = |x: f64| decay(x * x / 2.) * 0.398_942_280_401_432_7;
            let (mut once, mut twice) = (0., 0.);
            let count = (2. * END * STEPS) as usize + 1;
            let mut out = Vec::with_capacity(count);
            for at in 0..count {
                out.push([once, twice]);
                let [from, middle, to] = [0., 0.5, 1.].map(|by| (at as f64 + by) / STEPS - END);
                // Simpson's rule for the first, and the trapezoid's for the second.
                let next = once + (height(from) + 4. * height(middle) + height(to)) / 6. / STEPS;
                twice += (once + next) / 2. / STEPS;
                once = next;
            }
            Self(out)
        })
    }

    /// The integral, from far below up to `x`, of the Gaussian's own.
    fn twice(&self, x: f64) -> f64 {
        if x <= -END {
            return 0.;
        }
        if x >= END {
            // The Gaussian is all below, so this one rises by one in each unit.
            return x;
        }
        let at = (x + END) * STEPS;
        let (whole, part) = (at as usize, at - (at as usize) as f64);
        let next = (whole + 1).min(self.0.len() - 1);
        self.0[whole][1] + (self.0[next][1] - self.0[whole][1]) * part
    }

    /// The mean, over the cell after `at`, of what is between two edges and blurred.
    fn between(&self, [from, to]: [f64; 2], at: f64, deviation: f64) -> f64 {
        let edge = |edge: f64| {
            let after = self.twice((at + 1. - edge) / deviation);
            (after - self.twice((at - edge) / deviation)) * deviation
        };
        edge(from) - edge(to)
    }
}

/// How far a side stands in at `reach` past the centre of a corner's curve.
fn inset(reach: f64, across: f64, along: f64) -> f64 {
    if reach <= 0. || along <= 0. {
        return 0.;
    }
    let part = (reach / along).min(1.);
    across * (1. - (1. - part * part).sqrt())
}

impl Blurred {
    pub fn mask(&self) -> Mask {
        let [left, top, right, bottom] = self.edges.map(f64::from_bits);
        let [x, y] = [self.x, self.y].map(|radii| radii.map(f64::from_bits));
        let deviation = f64::from_bits(self.deviation);
        let table = Table::get();
        let [width, height] = self.size;
        // Strips of the box, each with its sides: thin ones across the corners, and one between.
        let ends = [top + y[0].max(y[1]), bottom - y[2].max(y[3])];
        let mut strips = vec![([ends[0], ends[1]], [left, right])];
        let thin = 1. / (8. / deviation).ceil().clamp(1., 16.);
        for [from, to] in [[top, ends[0]], [ends[1], bottom]] {
            let count = ((to - from) / thin).ceil();
            for nth in 0..count as u32 {
                let at = |by: f64| from + (to - from) * (f64::from(nth) + by) / count;
                let middle = at(0.5);
                let from_top =
                    |corner: usize| inset(top + y[corner] - middle, x[corner], y[corner]);
                let from_bottom =
                    |corner: usize| inset(middle - bottom + y[corner], x[corner], y[corner]);
                let sides = [
                    left + from_top(0).max(from_bottom(3)),
                    right - from_top(1).max(from_bottom(2)),
                ];
                strips.push(([at(0.), at(1.)], sides));
            }
        }
        let mut sums = vec![0.; (width * height) as usize];
        for (rows, sides) in strips
            .iter()
            .filter(|(rows, sides)| rows[1] > rows[0] && sides[1] > sides[0])
        {
            let across = (0..width).map(|at| table.between(*sides, f64::from(at), deviation));
            let across: Vec<f64> = across.collect();
            for (at, row) in sums.chunks_exact_mut(width as usize).enumerate() {
                let part = table.between(*rows, at as f64, deviation);
                if part > 1e-6 {
                    for (sum, across) in row.iter_mut().zip(&across) {
                        *sum += across * part;
                    }
                }
            }
        }
        Mask {
            left: 0,
            top: 0,
            width,
            height,
            coverage: sums
                .into_iter()
                .map(|sum: f64| (sum.clamp(0., 1.) * 255. + 0.5) as u8)
                .collect(),
        }
    }
}

/// A shape with its edges moved out by `spread`, and its corners as CSS has them.
fn spread(shape: Shape, by: f32) -> Shape {
    let Corners { x, y } = shape.corners.round();
    let corner = |radius: f32| match radius {
        radius if by <= 0. => (radius + by).max(0.),
        // A sharp corner stays sharp, and one that is nearly so stays nearly so.
        radius if radius < by => {
            let part = 1. - radius / by;
            radius + by * (1. - part * part * part)
        }
        radius => radius + by,
    };
    let [left, top, right, bottom] = shape.edges;
    Shape {
        edges: [left - by, top - by, right + by, bottom + by],
        corners: Corners {
            x: x.map(corner),
            y: y.map(corner),
        },
    }
}

/// What casts a shadow: the box moved by its offset and grown by its spread.
pub(crate) fn caster(of: Shape, offset: [f32; 2], by: f32) -> Option<Shape> {
    let mut out = spread(of, by);
    for (i, edge) in out.edges.iter_mut().enumerate() {
        *edge += offset[i % 2];
    }
    let [left, top, right, bottom] = out.edges;
    (left < right && top < bottom).then_some(out)
}

impl Shadow {
    /// `blur` is more than zero.
    pub(crate) fn new(caster: Shape, blur: f32, of: Shape, group: u32, colour: [u8; 4]) -> Self {
        let deviation = f64::from(blur) / 2.;
        let cell = (deviation / FULL).ceil().max(1.);
        let deviation = deviation / cell;
        let reach = (deviation * REACH).ceil() + 1.;
        let edges = caster.edges.map(|edge| f64::from(edge) / cell);
        let Corners { x, y } = caster.corners.round();
        let [x, y] = [x, y].map(|radii| radii.map(|radius| f64::from(radius) / cell));
        let first = [edges[0], edges[1]].map(|edge| edge.floor() - reach);
        // From each end, the cells that a corner or the end itself changes.
        let ends = [
            [x[0].max(x[3]), x[1].max(x[2])],
            [y[0].max(y[1]), y[2].max(y[3])],
        ]
        .map(|ends| ends.map(|radius| radius.ceil() + 2. * reach + 1.));
        let whole = [0, 1].map(|axis| edges[axis + 2].ceil() + reach - first[axis]);
        let again = [0, 1].map(|axis| (whole[axis] - ends[axis][0] - ends[axis][1] - 1.).max(0.));
        let edge = |i: usize| edges[i] - first[i % 2] - if i < 2 { 0. } else { again[i - 2] };
        Self {
            mask: Blurred {
                size: [0, 1].map(|axis| (whole[axis] - again[axis]) as u32),
                edges: [0, 1, 2, 3].map(|i| edge(i).to_bits()),
                x: x.map(f64::to_bits),
                y: y.map(f64::to_bits),
                deviation: deviation.to_bits(),
            },
            origin: first.map(|first| (first * cell) as i32),
            cell: cell as u32,
            middle: ends.map(|ends| ends[0] as u32),
            again: again.map(|again| again as u32),
            of,
            inset: false,
            group,
            colour,
        }
    }

    /// A whole box blurred, and not a shadow of it.
    pub(crate) fn blurred(of: Shape, deviation: f64, group: u32, colour: [u8; 4]) -> Self {
        let mut out = Self::new(of, 2. * deviation as f32, of, group, colour);
        // It is cut out of a pixel of the first cell, where nothing shows.
        let [x, y] = out.origin.map(|at| at as f32);
        out.of = Shape {
            edges: [x, y, x + 1., y + 1.],
            ..Shape::default()
        };
        out
    }

    /// The deviation of its blur, in device pixels.
    pub(crate) fn deviation(&self) -> f64 {
        f64::from_bits(self.mask.deviation) * f64::from(self.cell)
    }

    /// What casts it.
    pub(crate) fn caster(&self) -> Shape {
        let cell = f64::from(self.cell);
        let edge = |i: usize| {
            let again = if i < 2 { 0 } else { self.again[i - 2] };
            let cells = f64::from_bits(self.mask.edges[i]) + f64::from(again);
            (cells * cell) as f32 + self.origin[i % 2] as f32
        };
        let radii = |radii: [u64; 4]| radii.map(|radius| (f64::from_bits(radius) * cell) as f32);
        Shape {
            edges: [0, 1, 2, 3].map(edge),
            corners: Corners {
                x: radii(self.mask.x),
                y: radii(self.mask.y),
            },
        }
    }

    /// The box that it is drawn in, in device pixels.
    pub(crate) fn edges(&self) -> [f32; 4] {
        let [x, y] = self.origin;
        let side = |axis: usize| ((self.mask.size[axis] + self.again[axis]) * self.cell) as i32;
        [x, y, x + side(0), y + side(1)].map(|edge| edge as f32)
    }

    /// The cell of its mask that a pixel shows, from the mask's first. The outermost cells are
    /// empty, and stand for all outside.
    pub fn at(&self, x: i32, y: i32) -> [u32; 2] {
        let pixel = [x, y].map(|at| at.max(0) as u32);
        [0, 1].map(|axis| {
            let last = self.mask.size[axis] + self.again[axis] - 1;
            let (cell, middle) = ((pixel[axis] / self.cell).min(last), self.middle[axis]);
            cell.min(middle.max(cell.saturating_sub(self.again[axis])))
        })
    }
}
