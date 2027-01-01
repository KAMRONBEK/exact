//! A gradient that the CPU makes a picture of: a radial, a conic or a repeating one. A device cannot
//! find a distance or an angle in whole numbers, and none may round its own way (LLP 1172.023.007 D3).
use crate::{
    Bytes, Corners, Image, Page, Quad, RasterKey, Shape,
    gradient::{multiplied, opacity},
    picture::Enlarged,
};
use exact_painted::Form;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// How far apart a large box is cut, in device pixels, so that only the parts near the screen are made.
const PART: f32 = 1024.;
/// The most pixels of a side, and of a picture that is not made smaller than it is shown.
const WIDEST: u32 = 4095;
const SMALL: f32 = 16384.;
/// The most pixels from one that is made to the next.
const COARSEST: u32 = 16;

/// The colours of one part of a gradient's box.
#[derive(Clone, Debug, PartialEq)]
pub struct Wash {
    /// The picture's. It is the same for all that look the same.
    pub key: RasterKey,
    form: Form,
    /// Where the line starts from the middle of the first pixel, and how far right and down it ends from
    /// there, in device pixels.
    line: [f64; 4],
    /// Where each stop is, and its red, green, blue and alpha.
    stops: Arc<[(f32, [u8; 4])]>,
    /// How many pixels are from one that is made to the next, right and down, or 0 where all are alike.
    every: [u32; 2],
}

/// Adds what draws a gradient in a box. `line` is where it starts and ends in parts of the box.
pub(crate) fn wash(
    shape: Shape,
    gradient: (Form, [f32; 4], &[(f32, u32)]),
    group: u32,
    page: &mut Page,
) {
    let (form, line, stops) = gradient;
    let stops = stops.iter().map(|(at, colour)| (*at, colour.to_be_bytes()));
    let stops: Arc<[_]> = stops.collect();
    let Some((_, last)) = stops.last().copied() else {
        return;
    };
    let edges = shape.edges.map(f64::from);
    let [start, end] = [0, 2].map(|end| {
        [0, 1].map(|axis| {
            let side = edges[axis + 2] - edges[axis];
            f64::from(line[end + axis]) * side + edges[axis]
        })
    });
    let [right, down] = [end[0] - start[0], end[1] - start[1]];
    let plain = |outer: Shape, colour: [u8; 4], page: &mut Page| {
        if colour[3] != 0 {
            page.push_quad(Quad {
                outer,
                hole: Shape::default(),
                group,
                colour,
            });
        }
    };
    let long = length(right, down);
    if form == Form::Repeating && long < 1. {
        // CSS Images 3 §3.3: what repeats within a pixel shows its mean.
        return plain(shape, mean(&stops), page);
    }
    for part in parts(shape) {
        let edges = part.edges.map(f64::from);
        let near = [0, 1].map(|i| start[i].clamp(edges[i], edges[i + 2]) - start[i]);
        if form == Form::Radial && length(near[0] / right, near[1] / down) >= 1. {
            plain(part, last, page);
            continue;
        }
        let first = [edges[0].floor(), edges[1].floor()];
        let shown = [edges[2].ceil() - first[0], edges[3].ceil() - first[1]];
        // Along its line alone, if that is level or upright.
        let level = |across: f64, axis: usize| {
            form == Form::Repeating && (across / long * shown[axis]).abs() < 1. / 256.
        };
        let coarse = match form {
            Form::Radial => coarse(&stops, right.abs().min(down.abs())),
            Form::Repeating => coarse(&stops, long),
            _ => 1,
        };
        let coarse = match (shown[0] * shown[1]) as f32 >= SMALL {
            true => coarse,
            false => 1,
        };
        let every = [0, 1].map(|axis| match level([right, down][axis], axis) {
            true => 0,
            false => {
                let least = (shown[axis] / f64::from(WIDEST - 1)).ceil() as u32;
                coarse.max(least.next_power_of_two())
            }
        });
        let size = [0, 1].map(|axis| match every[axis] {
            0 => 1,
            every => (shown[axis] as u32 - 1).div_ceil(every) + 1,
        });
        let mut wash = Wash {
            key: RasterKey::wash([0; 4], size),
            form,
            line: [
                start[0] - first[0] - 0.5,
                start[1] - first[1] - 0.5,
                right,
                down,
            ],
            stops: stops.clone(),
            every,
        };
        wash.key = RasterKey::wash(wash.name(), size);
        page.push_image(Image {
            key: wash.key,
            enlarged: (every != [1; 2]).then(|| Enlarged::every(every, size)),
            tint: None,
            shape: part,
            group,
        });
        page.washes.push(wash);
    }
}

/// By a root, which every machine rounds alike. `hypot` differs between them.
fn length(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// A box in parts that meet at whole pixels. No corner is cut.
fn parts(shape: Shape) -> Vec<Shape> {
    let Shape { edges, corners } = shape;
    // With three radii of a side, a part has all of a continuous corner.
    let [x, y] = [corners.x, corners.y].map(|radii| radii.map(|radius| radius.max(radius * -3.)));
    let cuts = |from: f32, to: f32, radii: [[f32; 2]; 2]| {
        let [near, far] = radii.map(|[one, other]| one.max(other));
        let cut = |nth: u32| from.floor() + nth as f32 * PART;
        let cuts = (1..).map(cut).take_while(|cut| *cut < to - far);
        let mut cuts: Vec<f32> = cuts.filter(|cut| *cut >= from + near).collect();
        cuts.insert(0, from);
        cuts.push(to);
        cuts
    };
    let columns = cuts(edges[0], edges[2], [[x[0], x[3]], [x[1], x[2]]]);
    let rows = cuts(edges[1], edges[3], [[y[0], y[1]], [y[2], y[3]]]);
    let part = |across: &[f32], down: &[f32]| {
        let part = [across[0], down[0], across[1], down[1]];
        let has = |edge: usize| part[edge] == edges[edge];
        let held = [
            has(0) && has(1),
            has(2) && has(1),
            has(2) && has(3),
            has(0) && has(3),
        ];
        let only = |radii: [f32; 4]| std::array::from_fn(|i| if held[i] { radii[i] } else { 0. });
        Shape {
            edges: part,
            corners: Corners {
                x: only(x),
                y: only(y),
            },
        }
    };
    rows.windows(2)
        .flat_map(|down| columns.windows(2).map(move |across| part(across, down)))
        .collect()
}

/// How many pixels apart the colours are made of a gradient whose line has this many. No two that are
/// made beside each other differ by more than 2/255, so what the device puts between them is within a
/// step or so, also where the colours turn.
fn coarse(stops: &[(f32, [u8; 4])], long: f64) -> u32 {
    let colours: Vec<_> = stops.iter().map(multiplied).collect();
    let steps = colours.windows(2).map(|pair| {
        let ((from, one), (to, other)) = (pair[0], pair[1]);
        let most = (0..4).map(|i| (one[i] - other[i]).abs()).fold(0., f64::max);
        match most > 0. {
            true => most / ((to - from) * long),
            false => 0.,
        }
    });
    let steepest = steps.fold(0., f64::max);
    let mut every = COARSEST;
    while every > 1 && f64::from(every) * steepest > 2. {
        every /= 2;
    }
    every
}

/// The mean of a gradient's colours, not premultiplied.
fn mean(stops: &[(f32, [u8; 4])]) -> [u8; 4] {
    let colours: Vec<_> = stops.iter().map(multiplied).collect();
    let mut sum = [0.; 4];
    for pair in colours.windows(2) {
        let ((from, one), (to, other)) = (pair[0], pair[1]);
        sum = std::array::from_fn(|i| sum[i] + (one[i] + other[i]) / 2. * (to - from));
    }
    let alpha = sum[3];
    let own = |channel: f64| (channel / alpha.max(1e-9) * 255. + 0.5) as u8;
    [own(sum[0]), own(sum[1]), own(sum[2]), (alpha + 0.5) as u8]
}

/// The part of a turn from one direction to another, clockwise, which are at an angle with this cosine
/// and sine, both times some length. By arithmetic alone, for sines and their inverses differ between
/// machines, and without branches, so that a row is made by vectors.
#[inline(always)]
fn turn(cosine: f64, sine: f64) -> f64 {
    let (across, up) = (cosine.abs(), sine.abs());
    let steep = across < up;
    let (short, long) = if steep { (across, up) } else { (up, across) };
    // At the centre all is 0 but this.
    let long = long + f64::MIN_POSITIVE;
    // The tangent of half the angle to the nearer axis, which is at most 0.42, and its arc's series.
    let tangent = short / (long + (long * long + short * short).sqrt());
    let square = tangent * tangent;
    let mut series = 0.;
    for nth in (0..12).rev() {
        series = 1. / f64::from(2 * nth + 1) - square * series;
    }
    let part = tangent * series / std::f64::consts::PI;
    let part = if steep { 0.25 - part } else { part };
    let part = if cosine < 0. { 0.5 - part } else { part };
    if sine < 0. { 1. - part } else { part }
}

/// A place in a turn or a period. One that only rounding keeps from the next is at its start.
#[inline(always)]
fn begun(at: f64) -> f64 {
    if at > 1. - 1e-6 { 0. } else { at }
}

impl Page {
    /// The gradient that a picture is of.
    pub(crate) fn wash(&self, image: &Image) -> Option<&Wash> {
        self.washes.iter().find(|wash| wash.key == image.key)
    }
}

impl Wash {
    pub(crate) fn opacity(&self) -> u8 {
        opacity(&self.stops)
    }

    /// As good as unique to what it looks like.
    fn name(&self) -> [u32; 4] {
        let half = |salt: u8| {
            let mut hasher = DefaultHasher::new();
            salt.hash(&mut hasher);
            (self.form as u8, self.every, self.key.size).hash(&mut hasher);
            self.line.map(f64::to_bits).hash(&mut hasher);
            for (at, colour) in &*self.stops {
                (at.to_bits(), colour).hash(&mut hasher);
            }
            hasher.finish()
        };
        let [one, other] = [0, 1].map(half);
        [one, one >> 32, other, other >> 32].map(|bits| bits as u32)
    }

    /// Rows of red, green, blue and alpha, premultiplied: the colours that CSS gives the middles of the
    /// pixels (CSS Images 4 §3).
    pub fn pixels(&self) -> Bytes {
        let stretches = stretches(&self.stops);
        let [width, height] = self.key.size;
        let [left, top, right, down] = self.line;
        let square = right * right + down * down;
        let columns = (0..width).map(|x| f64::from(x * self.every[0]) - left);
        let columns: Vec<f64> = columns.collect();
        let mut places = vec![0.; width as usize];
        let mut out = Bytes::zeros(self.key.pixels() as usize * 4);
        let rows = out.as_chunks_mut::<4>().0.chunks_mut(width as usize);
        let mut nth = 0;
        for (row, y) in rows.zip(0..height) {
            let y = f64::from(y * self.every[1]) - top;
            // All of a row at once, which the compiler gives to a processor's vectors.
            let places = &mut places[..];
            match self.form {
                Form::Radial => {
                    let (across, up) = (1. / right, (y / down) * (y / down));
                    for (at, x) in places.iter_mut().zip(&columns) {
                        *at = ((x * across) * (x * across) + up).sqrt();
                    }
                }
                Form::Conic => {
                    for (at, x) in places.iter_mut().zip(&columns) {
                        *at = begun(turn(x * right + y * down, y * right - x * down));
                    }
                }
                Form::Linear | Form::Repeating => {
                    for (at, x) in places.iter_mut().zip(&columns) {
                        let turns = (x * right + y * down) / square;
                        *at = begun(turns - turns.floor());
                    }
                }
            }
            for (pixel, at) in row.iter_mut().zip(places) {
                // The next pixel is in the same stretch most often.
                while *at >= stretches[nth].end {
                    nth += 1;
                }
                while *at < stretches[nth].start {
                    nth -= 1;
                }
                let Stretch {
                    start,
                    colour,
                    more,
                    ..
                } = &stretches[nth];
                let at = (*at - start) as f32;
                *pixel = std::array::from_fn(|i| (colour[i] + more[i] * at).to_bits() as u8);
            }
        }
        out
    }
}

/// The last bits of an `f32` that is up to 255 more than this are the nearest whole number to the rest.
const WHOLE: f32 = 12_582_912.;

/// The colours between two stops, or before the first, or after the last.
struct Stretch {
    start: f64,
    end: f64,
    /// The premultiplied colour at the start and [`WHOLE`].
    colour: [f32; 4],
    /// How much is added along a whole line.
    more: [f32; 4],
}

/// One after the other, from before every place on a line to after it.
fn stretches(stops: &[(f32, [u8; 4])]) -> Vec<Stretch> {
    let stops: Vec<_> = stops.iter().map(multiplied).collect();
    let flat = |start: f64, end: f64, colour: [f64; 4]| Stretch {
        start,
        end,
        colour: colour.map(|channel| channel as f32 + WHOLE),
        more: [0.; 4],
    };
    let mut out = vec![];
    if let [(first, colour), ..] = stops[..] {
        out.push(flat(f64::NEG_INFINITY, first, colour));
    }
    for pair in stops.windows(2) {
        let ((start, from), (end, to)) = (pair[0], pair[1]);
        // None is between two stops at one place.
        if start < end {
            out.push(Stretch {
                more: std::array::from_fn(|i| ((to[i] - from[i]) / (end - start)) as f32),
                ..flat(start, end, from)
            });
        }
    }
    if let [.., (last, colour)] = stops[..] {
        out.push(flat(last, f64::INFINITY, colour));
    }
    out
}

#[cfg(test)]
#[path = "wash_tests.rs"]
mod tests;
