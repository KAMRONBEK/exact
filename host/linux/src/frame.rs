//! A frame of whole pixels. With `smooth-pictures`, circular photos blend at the rim, and
//! with `frames` every round corner does.

use crate::font;

#[cfg(feature = "drawn-tiles")]
mod drawn;
#[cfg(feature = "drawn-tiles")]
pub use drawn::Drawn;
#[cfg(feature = "poses")]
mod layer;
#[cfg(feature = "frames")]
mod rim;

/// A rectangle of whole pixels. An empty one has no width or no height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

// Adding half a pixel in f32 would round the neighbour below 0.5 up to one.
pub(crate) fn pixel(n: f32) -> i32 {
    (f64::from(n) + 0.5_f64.copysign(n.into())) as i32
}

impl Rect {
    pub(crate) fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// A layout rectangle with each edge moved to the nearest pixel boundary, so that
    /// boxes that share an edge in layout share it on the display.
    pub fn snap(x: f32, y: f32, w: f32, h: f32) -> Self {
        let [left, top, right, bottom] = [x, y, x + w, y + h].map(pixel);
        Self {
            x: left,
            y: top,
            w: right.saturating_sub(left).max(0),
            h: bottom.saturating_sub(top).max(0),
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        let (left, top) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        Self::new(left, top, (right - left).max(0), (bottom - top).max(0))
    }

    /// The smallest rectangle that holds both.
    #[cfg(any(feature = "desktop", feature = "frames", feature = "places"))]
    pub fn span(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.w).max(other.x + other.w);
        let bottom = (self.y + self.h).max(other.y + other.h);
        Self::new(x, y, right - x, bottom - y)
    }

    /// The place of this part in `whole`, measured from the right edge in place of the left if
    /// `rtl` is set.
    pub(crate) fn mirror(self, whole: Self, rtl: bool) -> Self {
        let x = whole.x + whole.w - (self.x - whole.x) - self.w;
        Self {
            x: if rtl { x } else { self.x },
            ..self
        }
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// The rectangle `by` pixels inside each edge: top, right, bottom, left.
    pub fn inset(self, by: [i32; 4]) -> Self {
        let [top, right, bottom, left] = by;
        let w = (self.w - right - left).max(0);
        let h = (self.h - top - bottom).max(0);
        Self::new(self.x + left, self.y + top, w, h)
    }
}

/// Each painted edge and its inverse use the same whole-pixel rounding.
/// Staging and input can refer to different grids until presentation succeeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    layout: (u32, u32),
    pixels: (u32, u32),
    #[cfg(feature = "poses")]
    origin: (i32, i32),
}

impl Grid {
    pub const ONE: Self = Self {
        layout: (1, 1),
        pixels: (1, 1),
        #[cfg(feature = "poses")]
        origin: (0, 0),
    };

    pub fn new(layout: (u32, u32), pixels: (u32, u32)) -> Self {
        assert!(layout.0 != 0 && layout.1 != 0 && pixels.0 != 0 && pixels.1 != 0);
        Self {
            layout,
            pixels,
            #[cfg(feature = "poses")]
            origin: (0, 0),
        }
    }

    pub fn scale(self) -> (f32, f32) {
        (
            self.pixels.0 as f32 / self.layout.0 as f32,
            self.pixels.1 as f32 / self.layout.1 as f32,
        )
    }

    pub fn logical(self, x: i32, y: i32) -> (f32, f32) {
        // Pick the last layout edge that rounds to this pixel or earlier.
        // A centre exactly on an edge belongs to the preceding cell.
        let cell = |p: i32, layout: u32, pixels: u32| {
            let n = (2 * i128::from(p) + 1) * i128::from(layout) - 1;
            n.div_euclid(2 * i128::from(pixels)) as f32
        };
        (
            cell(x, self.layout.0, self.pixels.0),
            cell(y, self.layout.1, self.pixels.1),
        )
    }

    fn x(self, n: i32) -> i32 {
        edge(n, self.layout.0, self.pixels.0)
    }

    fn y(self, n: i32) -> i32 {
        edge(n, self.layout.1, self.pixels.1)
    }

    pub fn rect(self, r: Rect) -> Rect {
        let mut rect = r;
        if self.layout != self.pixels {
            let (x, y) = (self.x(r.x), self.y(r.y));
            rect = Rect::new(x, y, self.x(r.x + r.w) - x, self.y(r.y + r.h) - y);
        }
        #[cfg(feature = "poses")]
        {
            rect.x -= self.origin.0;
            rect.y -= self.origin.1;
        }
        rect
    }

    pub fn radii(self, radii: Radii) -> Radii {
        if self.layout == self.pixels {
            return radii;
        }
        radii.map(|(x, y)| (self.x(x), self.y(y)))
    }

    pub(crate) fn widths(self, rect: Rect, [top, right, bottom, left]: [i32; 4]) -> [i32; 4] {
        if self.layout == self.pixels {
            return [top, right, bottom, left];
        }
        let x = rect.x + rect.w;
        let y = rect.y + rect.h;
        [
            self.y(rect.y + top) - self.y(rect.y),
            self.x(x) - self.x(x - right),
            self.y(y) - self.y(y - bottom),
            self.x(rect.x + left) - self.x(rect.x),
        ]
    }

    pub fn clip(self, clip: Clip) -> Clip {
        Clip {
            rect: self.rect(clip.rect),
            round: clip
                .round
                .map(|(rect, radii)| (self.rect(rect), self.radii(radii))),
        }
    }
}

fn edge(n: i32, logical: u32, pixels: u32) -> i32 {
    let logical = i64::from(logical);
    let edge = (i64::from(n) * i64::from(pixels) + logical / 2).div_euclid(logical);
    // Leave room for the width of a rectangle.
    edge.clamp(-(1 << 29), 1 << 29) as i32
}

/// Blend a scene colour over a premultiplied frame pixel.
fn blend(pixel: &mut u32, rgba: u32) {
    *pixel = match rgba & 0xff {
        0 => return,
        255 => opaque(rgba),
        alpha => {
            // Blend two channels in separate 16-bit lanes. Rounded division
            // by 255 adds the high byte after biasing. Even 255² + 128 + 254 fits.
            let pair = |over: u32, under: u32| {
                let mask = 0x00ff_00ff;
                let sum = (over & mask) * alpha + (under & mask) * (255 - alpha) + 0x0080_0080;
                ((sum + ((sum >> 8) & mask)) >> 8) & mask
            };
            let over = opaque(rgba);
            pair(over, *pixel) | pair(over >> 8, *pixel >> 8) << 8
        }
    };
}

fn blend_row(row: &mut [u32], rgba: u32) {
    match rgba & 0xff {
        0 => {}
        255 => row.fill(opaque(rgba)),
        _ => row.iter_mut().for_each(|p| blend(p, rgba)),
    }
}

/// A scene colour, `0xRRGGBBAA`, as the frame stores an opaque one: `0xFFRRGGBB`.
pub fn opaque(rgba: u32) -> u32 {
    0xff00_0000 | rgba >> 8
}

/// `rgba` with its alpha scaled by `alpha` of 255.
pub fn faded(rgba: u32, alpha: u32) -> u32 {
    (rgba & !0xff) | ((rgba & 0xff) * alpha / 255)
}

/// Each corner's horizontal and vertical radius in whole pixels: top left, top right,
/// bottom right, bottom left.
pub type Radii = [(i32, i32); 4];

// Each row must lie inside every shape in the mask.
type Mask = [(Rect, Radii)];

/// Corners with no radius.
pub const SQUARE: Radii = [(0, 0); 4];

// Solve the ellipse at the row centre in doubled coordinates. The
// horizontal reach includes one pixel per odd half-pixel distance.
#[cold]
fn large_cut(rx: i32, ry: i32, row: i32) -> i32 {
    let (x, y, h) = (rx as u128, ry as u128, 2 * row as u128 + 1);
    let reach = (h * (4 * y - h) * x * x).isqrt() / y;
    rx - reach.div_ceil(2) as i32
}

/// How many pixels a corner of radii `(rx, ry)` cuts from the row `row` rows from its edge.
fn cut((rx, ry): (i32, i32), row: i32) -> i32 {
    if !(0..ry).contains(&row) || rx <= 0 {
        return if row < 0 { rx } else { 0 };
    }
    // A short scan is cheaper on ordinary corners. Bound both its length
    // and the products squared below, even for a nearly hidden ellipse.
    if rx > 128 || ry > 65_535 {
        return large_cut(rx, ry, row);
    }
    // Centres are at half pixels: compare in doubled units, on the ellipse's own scale.
    let (rx, ry) = (i64::from(rx), i64::from(ry));
    let dy = (2 * (ry - i64::from(row)) - 1) * rx;
    let outside = |column: &i64| {
        let dx = (2 * (rx - column) - 1) * ry;
        dx * dx + dy * dy > 4 * rx * rx * ry * ry
    };
    (0..rx).take_while(outside).count() as i32
}

/// `radii` as CSS fits them to `rect`: where two corners would overlap along a side, all
/// are scaled down together (CSS Backgrounds 3, section 5.5).
pub(crate) fn fitted(rect: Rect, radii: Radii) -> Radii {
    let [tl, tr, br, bl] = radii.map(|(rx, ry)| (rx.max(0), ry.max(0)));
    let sides = [
        (rect.w, tl.0 + tr.0),
        (rect.h, tr.1 + br.1),
        (rect.w, bl.0 + br.0),
        (rect.h, tl.1 + bl.1),
    ];
    let over = sides
        .iter()
        .filter(|(side, sum)| sum > side)
        .min_by(|a, b| (i64::from(a.0) * i64::from(b.1)).cmp(&(i64::from(b.0) * i64::from(a.1))));
    match over {
        Some(&(side, sum)) => {
            let (side, sum) = (i64::from(side.max(0)), i64::from(sum));
            [tl, tr, br, bl].map(|(rx, ry)| {
                (
                    (i64::from(rx) * side / sum) as i32,
                    (i64::from(ry) * side / sum) as i32,
                )
            })
        }
        None => [tl, tr, br, bl],
    }
}

/// The columns of `rect` inside its rounded shape on row `y`.
fn span(rect: Rect, radii: Radii, y: i32) -> (i32, i32) {
    if radii == SQUARE {
        return (rect.x, rect.x + rect.w);
    }
    let [tl, tr, br, bl] = fitted(rect, radii);
    let (above, below) = (y - rect.y, rect.y + rect.h - 1 - y);
    let left = cut(tl, above).max(cut(bl, below));
    let right = cut(tr, above).max(cut(br, below));
    (rect.x + left, rect.x + rect.w - right)
}

/// The padding edge of a box with a border: the box `widths` inside each edge (top, right,
/// bottom, left), each corner's radii less the borders beside it (CSS Backgrounds 3,
/// section 5.3). The outer radii are fitted first, as the border's outer edge is.
pub fn inner(rect: Rect, radii: Radii, widths: [i32; 4]) -> (Rect, Radii) {
    let [top, right, bottom, left] = widths;
    let [tl, tr, br, bl] = fitted(rect, radii);
    let less = |(rx, ry): (i32, i32), across: i32, down: i32| match (rx - across, ry - down) {
        (rx, ry) if rx > 0 && ry > 0 => (rx, ry),
        _ => (0, 0),
    };
    let radii = [
        less(tl, left, top),
        less(tr, right, top),
        less(br, right, bottom),
        less(bl, left, bottom),
    ];
    (rect.inset(widths), radii)
}

/// What a subtree is seen through: a rectangle, and within it the rounded padding edge
/// of the nearest box that clips with rounded corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub rect: Rect,
    pub round: Option<(Rect, Radii)>,
}

impl Clip {
    pub fn to(rect: Rect) -> Self {
        Self { rect, round: None }
    }

    /// This clip within `rect` as well.
    pub fn within(self, rect: Rect) -> Self {
        Self {
            rect: self.rect.intersect(rect),
            ..self
        }
    }

    /// The part of columns `from..to` of row `y` that shows.
    pub fn columns(self, y: i32, from: i32, to: i32) -> (i32, i32) {
        self.masked(y, from, to, &[])
    }

    fn masked(self, y: i32, from: i32, to: i32, mask: &Mask) -> (i32, i32) {
        if y < self.rect.y || y >= self.rect.y + self.rect.h {
            return (0, 0);
        }
        let (mut from, mut to) = (from.max(self.rect.x), to.min(self.rect.x + self.rect.w));
        for &(shape, radii) in self.round.iter().chain(mask) {
            let (left, right) = span(shape, radii, y);
            (from, to) = (from.max(left), to.min(right));
        }
        (from, to)
    }
}

// Only the one-pixel band at the rim needs a square root.
#[cfg(feature = "smooth-pictures")]
fn circle_alpha(circle: Rect, x: i32, y: i32, alpha: u32) -> u32 {
    let radius = f64::from(circle.w) * 0.5;
    let x = f64::from(x - circle.x) + 0.5 - radius;
    let y = f64::from(y - circle.y) + 0.5 - radius;
    let d = x * x + y * y;
    if d <= (radius - 0.5).powi(2) {
        return alpha;
    }
    if d >= (radius + 0.5).powi(2) {
        return 0;
    }
    (f64::from(alpha) * (radius + 0.5 - d.sqrt())).round() as u32
}

/// A picture an app gives for an image: its pixels row by row from the top left, each a
/// scene colour, `0xRRGGBBAA`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

fn tinted(rgba: u32, ink: u32) -> u32 {
    let coverage = rgba & 255;
    let alpha = match ink & 255 {
        255 => coverage,
        a => (coverage * a + 127) / 255,
    };
    (ink & !255) | alpha
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Sampling {
    #[default]
    Nearest,
    #[cfg(feature = "smooth-pictures")]
    Smooth,
}

/// Map destination pixel centres to source centres, clamping both taps at
/// the edges. Keep 32 fractional bits in the step, then round to eight
/// for the weights. Clipping only changes the first destination index.
#[cfg(feature = "smooth-pictures")]
fn axis(step: u64, size: usize, i: usize) -> (usize, usize, u32) {
    let centre = step * i as u64 + step / 2;
    let position = (centre.saturating_sub(1 << 31) + (1 << 23)) >> 24;
    let left = (position >> 8) as usize;
    (left, (left + 1).min(size - 1), position as u32 & 255)
}

/// Sample at odd sixteenths of the footprint. Resolve ties towards its
/// middle so a 16-fold reduction keeps both colours of alternating stripes.
#[cfg(feature = "smooth-pictures")]
fn taps(size: u32, dest: i32, i: usize) -> [usize; 8] {
    let (size, dest) = (u64::from(size), dest as u64);
    let start = i as u64 * size;
    // Scale only the remainder by 16 to keep the exact numerator in u64.
    std::array::from_fn(|k| {
        let offset = 16 * (start % dest) + (2 * k + 1) as u64 * size;
        (start / dest + (offset - u64::from(k >= 4)) / (16 * dest)) as usize
    })
}

#[cfg(feature = "smooth-pictures")]
fn filtered<const N: usize>(
    pixels: [u32; N],
    weights: [u32; N],
    scale: u32,
    tint: Option<u32>,
) -> u32 {
    if let Some(ink) = tint {
        // All taps have the same ink. Round each masked alpha before averaging.
        let coverage = (0..N)
            .map(|i| weights[i] * (tinted(pixels[i], ink) & 255))
            .sum::<u32>();
        return (ink & !255) | ((coverage + scale / 2) / scale);
    }
    if N == 4 && pixels == [pixels[0]; N] {
        return pixels[0];
    }
    // Coverage is at most 255 * 65536. Even for opaque white, channel sums
    // including the half-unit for rounding fit into a u32.
    let weighted = std::array::from_fn::<_, N, _>(|i| weights[i] * (pixels[i] & 255));
    let coverage = weighted.iter().sum::<u32>();
    if coverage == 0 {
        return 0;
    }
    let channel = |shift: u32| {
        let sum = (0..N)
            .map(|i| weighted[i] * ((pixels[i] >> shift) & 255))
            .sum::<u32>();
        ((sum + coverage / 2) / coverage) << shift
    };
    channel(24) | channel(16) | channel(8) | ((coverage + scale / 2) / scale)
}

#[cfg(feature = "smooth-pictures")]
fn thumbnail(samples: [u32; 64], tint: Option<u32>) -> u32 {
    if tint.is_some() {
        return filtered(samples, [1; 64], 64, tint);
    }
    // Two 16-bit lanes hold 64 * 255 + 32 each, including rounding.
    // Only a fully opaque block can reach the maximum alpha sum.
    let sum = |shift: u32| {
        samples
            .iter()
            .map(|p| (p >> shift) & 0x00ff_00ff)
            .sum::<u32>()
    };
    let green_alpha = sum(0);
    if green_alpha & 0xffff == 255 * 64 {
        let mean = |p: u32| ((p + 0x0020_0020) >> 6) & 0x00ff_00ff;
        return (mean(sum(8)) << 8) | mean(green_alpha);
    }
    filtered(samples, [1; 64], 64, None)
}

/// Centre the fitted picture in its box, before snapping to display pixels.
pub(crate) fn image_box(fit: u32, w: i32, h: i32, iw: f64, ih: f64) -> [f64; 4] {
    let (w, h) = (f64::from(w), f64::from(h));
    let (x, y) = (w / iw, h / ih);
    let scale = match fit {
        2 => x.min(y),
        3 => x.max(y),
        4 => 1.,
        5 => 1f64.min(x).min(y),
        _ => return [0., 0., w, h],
    };
    let (width, height) = (iw * scale, ih * scale);
    [(w - width) / 2., (h - height) / 2., width, height]
}

/// A picture's box: its layout size, its `object-fit`, and how dense the frame is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub size: (i32, i32),
    pub fit: u32,
    pub scale: (f32, f32),
}

impl Place {
    /// The frame's pixels that a picture of this size takes here, at most all that it has. A box
    /// that starts between two pixels can take one more or less.
    pub fn needs(&self, natural: (u32, u32)) -> (u32, u32) {
        let (w, h) = (natural.0.max(1), natural.1.max(1));
        let (across, down) = self.size;
        let [_, _, across, down] = image_box(self.fit, across, down, w.into(), h.into());
        let side = |n: f64, scale: f32| (n.round() * f64::from(scale)).round() as u32;
        let (across, down) = (side(across, self.scale.0), side(down, self.scale.1));
        (across.clamp(1, w), down.clamp(1, h))
    }
}

/// The pixels of one presented frame, row by row from the top left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Premultiplied `0xAARRGGBB`, opaque by default. With hardware commands, an empty
    /// buffer represents the uniform ground below the commands. A single
    /// word in a desktop viewport fills the surface until a partial draw.
    pub pixels: Vec<u32>,
    /// What [`Frame::mark`] recorded.
    #[cfg(feature = "drawn-tiles")]
    pub drawn: Drawn,
}

impl Frame {
    pub fn new(width: u32, height: u32, ground: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![opaque(ground); (width * height) as usize],
            #[cfg(feature = "drawn-tiles")]
            drawn: Drawn::default(),
        }
    }

    fn solid(&self) -> Option<u32> {
        match self.pixels.as_slice() {
            [] => Some(opaque(crate::paint::GROUND)),
            [ink] => Some(*ink),
            _ => None,
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    pub fn pixel(&self, x: i32, y: i32) -> Option<u32> {
        self.bounds().contains(x, y).then(|| {
            self.solid()
                .unwrap_or_else(|| self.pixels[(y as u32 * self.width + x as u32) as usize])
        })
    }

    /// Give each pixel a word of its own. One word stands for a frame of one colour.
    pub fn materialize(&mut self) {
        if let Some(ink) = self.solid() {
            self.pixels.resize((self.width * self.height) as usize, ink);
        }
    }

    /// Whatever writes to `pixels` first says where.
    pub fn mark(&mut self, _area: Rect) {
        #[cfg(feature = "drawn-tiles")]
        self.drawn.mark(_area.intersect(self.bounds()));
    }

    /// Fill `rect`'s rounded shape with `rgba`.
    pub fn fill(&mut self, rect: Rect, radii: Radii, clip: Clip, rgba: u32) {
        let seen = rect.intersect(clip.rect).intersect(self.bounds());
        if seen.is_empty() || rgba & 0xff == 0 {
            return;
        }
        let smooth = cfg!(feature = "frames") && radii != SQUARE;
        if rgba & 0xff == 255 && clip.round.is_none() && radii == [radii[0]; 4] && !smooth {
            // Equal corners cut the same columns on both sides. Fit once.
            let corner = fitted(rect, radii)[0];
            let ink = opaque(rgba);
            if self.pixels.len() == 1 && seen == self.bounds() && corner == (0, 0) {
                self.pixels[0] = ink;
                return;
            }
            self.materialize();
            self.mark(seen);
            for y in seen.y..seen.y + seen.h {
                let edge = (y - rect.y).min(rect.y + rect.h - 1 - y);
                let inset = cut(corner, edge);
                let left = seen.x.max(rect.x + inset);
                let right = (seen.x + seen.w).min(rect.x + rect.w - inset);
                if left < right {
                    let row = y as usize * self.width as usize;
                    self.pixels[row + left as usize..row + right as usize].fill(ink);
                }
            }
            return;
        }
        self.rows(&[(rect, radii)], clip, |_, _, row| blend_row(row, rgba));
    }

    /// Paint `rect`'s border: what its rounded shape holds outside the shape `widths`
    /// inside it (top, right, bottom, left), each side in its own colour. A corner
    /// belongs to the top or bottom side.
    pub fn border(
        &mut self,
        rect: Rect,
        radii: Radii,
        widths: [i32; 4],
        colours: [u32; 4],
        clip: Clip,
    ) {
        self.bordered(rect, radii, 0, widths, colours, clip);
    }

    /// Fill `rect`'s rounded shape with `ground`, and paint its border over that.
    pub(crate) fn bordered(
        &mut self,
        rect: Rect,
        radii: Radii,
        ground: u32,
        widths: [i32; 4],
        colours: [u32; 4],
        clip: Clip,
    ) {
        // A smooth rim takes both at once, so that the ground does not show around the border.
        #[cfg(not(feature = "frames"))]
        self.fill(rect, radii, clip, ground);
        let (inner, inner_radii) = inner(rect, radii, widths);
        let [top, right, bottom, left] = colours;
        self.rows(&[(rect, radii)], clip, |x, y, row| {
            #[cfg(feature = "frames")]
            blend_row(row, ground);
            if y < inner.y {
                blend_row(row, top);
            } else if y >= inner.y + inner.h {
                blend_row(row, bottom);
            } else {
                #[cfg(feature = "frames")]
                if inner_radii != SQUARE {
                    let shape = rim::Rim::new(&[(rect, fitted(rect, radii))], y);
                    let hole = rim::Rim::new(&[(inner, inner_radii)], y);
                    let (from, to) = hole.filled();
                    // Where the inner curves cross, the row has no hole, and the sides meet halfway.
                    let split = from.min(from.midpoint(to));
                    let split = split.clamp(inner.x, inner.x + inner.w);
                    for column in rim::edges(x, x + row.len() as i32, (from, to)) {
                        let pixel = &mut row[(column - x) as usize];
                        let mut inked = *pixel;
                        blend(&mut inked, if column < split { left } else { right });
                        // The rim blends later, so this is the border's share of the box alone.
                        let whole = shape.share(column).max(1);
                        let border = whole.saturating_sub(hole.share(column));
                        rim::mix(pixel, inked, border * 255 / whole);
                    }
                    return;
                }
                // A zero-width inset splits the row where the left border ends.
                let (from, to) = span(inner, inner_radii, y);
                let len = row.len() as i32;
                let offset = |edge: i32| (edge - x).clamp(0, len) as usize;
                blend_row(&mut row[..offset(from)], left);
                blend_row(&mut row[offset(to)..], right);
            }
        });
    }

    /// Swap ink and ground in `rect`'s rounded shape: how the display shows the control
    /// the keys are on.
    pub fn invert(&mut self, rect: Rect, radii: Radii, clip: Clip) {
        // Invert each premultiplied channel against its coverage.
        self.rows(&[(rect, radii)], clip, |_, _, row| {
            for p in row {
                *p = (*p >> 24) * 0x0101_0101 - (*p & 0x00ff_ffff);
            }
        });
    }

    pub(crate) fn clear(&mut self, rect: Rect, radii: Radii, clip: Clip) {
        self.rows(&[(rect, radii)], clip, |_, _, row| row.fill(0));
    }

    /// Blend premultiplied words, in rows as wide as `rect`, over what `clip` shows.
    #[cfg(feature = "poses")]
    pub(crate) fn over(&mut self, rect: Rect, words: &[u32], clip: Clip) {
        self.rows(&[], clip.within(rect), |x, y, row| {
            let start = (y - rect.y) * rect.w + x - rect.x;
            for (pixel, &word) in row.iter_mut().zip(&words[start as usize..]) {
                // Two 16-bit lanes hold the products and the rounding bias.
                // For n <= 255², (n + 128) * 257 >> 16 rounds n / 255.
                const PAIR: u32 = 0x00ff_00ff;
                let rest = 255 - (word >> 24);
                let pair = |under: u32, over: u32| {
                    let n = (under & PAIR) * rest + 0x0080_0080;
                    let scaled = (n + ((n >> 8) & PAIR)) >> 8;
                    let sum = (over & PAIR) + (scaled & PAIR);
                    // Saturate each lane independently on carry into bit eight.
                    let carry = (sum >> 8) & 0x0001_0001;
                    (sum | carry * 255) & PAIR
                };
                *pixel = pair(*pixel, word) | (pair(*pixel >> 8, word >> 8) << 8);
            }
        });
    }

    fn rows(&mut self, mask: &Mask, clip: Clip, paint: impl Fn(i32, i32, &mut [u32])) {
        let clip = mask
            .iter()
            .fold(clip.within(self.bounds()), |c, &(rect, _)| c.within(rect));
        if clip.rect.is_empty() {
            return;
        }
        self.materialize();
        self.mark(clip.rect);
        #[cfg(feature = "frames")]
        {
            let shapes = clip.round.iter().chain(mask);
            let mut shapes: Vec<_> = shapes.map(|&(r, radii)| (r, fitted(r, radii))).collect();
            if shapes.iter().any(|&(_, radii)| radii != SQUARE) {
                shapes.push((clip.rect, SQUARE));
                return self.smooth_rows(&shapes, clip.rect, paint);
            }
        }
        for y in clip.rect.y..clip.rect.y + clip.rect.h {
            let (from, to) = clip.masked(y, 0, self.width as i32, mask);
            if from < to {
                let row = &mut self.pixels[y as usize * self.width as usize..];
                paint(from, y, &mut row[from as usize..to as usize]);
            }
        }
    }

    /// Paint each row whole, then let what was there before show through at the rim.
    #[cfg(feature = "frames")]
    fn smooth_rows(&mut self, shapes: &Mask, area: Rect, paint: impl Fn(i32, i32, &mut [u32])) {
        let mut under = Vec::new();
        for y in area.y..area.y + area.h {
            let rim = rim::Rim::new(shapes, y);
            let (from, to) = rim.touched();
            if from == to {
                continue;
            }
            let row = &mut self.pixels[y as usize * self.width as usize..];
            let row = &mut row[from as usize..to as usize];
            under.clear();
            under.extend(rim::edges(from, to, rim.filled()).map(|x| (x, row[(x - from) as usize])));
            paint(from, y, row);
            for &(x, before) in &under {
                let pixel = &mut row[(x - from) as usize];
                let inked = std::mem::replace(pixel, before);
                rim::mix(pixel, inked, rim.share(x));
            }
        }
    }

    /// Draw one line of `text` with its top left at `(x, y)`, each font pixel `scale`
    /// frame pixels across.
    pub fn text(&mut self, text: &str, x: i32, y: i32, scale: u32, clip: Clip, rgba: u32) {
        self.text_on(Grid::ONE, text, (x, y), scale, clip, rgba);
    }

    pub(crate) fn text_on(
        &mut self,
        grid: Grid,
        text: &str,
        (x, y): (i32, i32),
        scale: u32,
        clip: Clip,
        rgba: u32,
    ) {
        self.materialize();
        let visible = if grid == Grid::ONE {
            clip.rect.intersect(self.bounds())
        } else {
            clip.rect
        };
        let clip = grid.clip(clip).within(self.bounds());
        let bottom = i64::from(y) + i64::from(font::LINE) * i64::from(scale);
        if visible.is_empty() || y >= visible.y + visible.h || bottom <= i64::from(visible.y) {
            return;
        }
        let direct = grid == Grid::ONE
            && scale == 1
            && rgba & 0xff == 255
            && clip.round.is_none()
            && y >= visible.y
            && bottom <= i64::from(visible.y + visible.h);
        // The clip crosses each row at the same columns for every glyph.
        // Scaled dots, smooth corners and tracked tiles still need fill.
        let clipped = grid == Grid::ONE
            && scale == 1
            && !direct
            && !cfg!(feature = "drawn-tiles")
            && !(cfg!(feature = "frames") && clip.round.is_some());
        let spans: Option<[_; font::LINE as usize]> = clipped
            .then(|| std::array::from_fn(|i| clip.columns(y + i as i32, 0, self.width as i32)));
        let cell_width = i64::from(u16::BITS) * i64::from(scale);
        let (scale, mut next) = (scale as i32, x);
        for character in text.chars() {
            let pen = next;
            if pen >= visible.x + visible.w {
                break;
            }
            let (advance, rows) = font::glyph(character);
            next += advance as i32 * scale;
            if i64::from(pen) + cell_width <= i64::from(visible.x) {
                continue;
            }
            // An opaque cell entirely inside a rectangular clip can write
            // its set bits directly. Each font row starts at the high bit.
            if direct && pen >= visible.x && visible.x + visible.w - pen >= 16 {
                self.mark(Rect::new(pen, y, 16, font::LINE as i32));
                let mut base = y as usize * self.width as usize + pen as usize;
                for &row in rows {
                    let mut bits = row;
                    while bits != 0 {
                        let column = 15 - bits.trailing_zeros() as usize;
                        self.pixels[base + column] = opaque(rgba);
                        bits &= bits - 1;
                    }
                    base += self.width as usize;
                }
            } else if let Some(spans) = &spans {
                for (line, (&row, &(left, right))) in rows.iter().zip(spans).enumerate() {
                    let mut bits = row;
                    while bits != 0 {
                        let x = pen + (15 - bits.trailing_zeros()) as i32;
                        if (left..right).contains(&x) {
                            let at = (y + line as i32) as usize * self.width as usize + x as usize;
                            blend(&mut self.pixels[at], rgba);
                        }
                        bits &= bits - 1;
                    }
                }
            } else {
                // Adjacent dots of one row fill a single rectangle.
                for (line, &row) in rows.iter().enumerate() {
                    let mut bits = u32::from(row);
                    while bits != 0 {
                        let gap = bits.trailing_zeros();
                        let count = (bits >> gap).trailing_ones();
                        let x = pen + (16 - gap - count) as i32 * scale;
                        let y = y + line as i32 * scale;
                        self.fill(
                            grid.rect(Rect::new(x, y, count as i32 * scale, scale)),
                            SQUARE,
                            clip,
                            rgba,
                        );
                        bits &= u32::MAX << (gap + count);
                    }
                }
            }
        }
    }

    /// Sample and draw only inside both the box and its inherited clip.
    /// Anchor cells to the box so scrolling never repartitions the backdrop.
    #[cfg(feature = "glass")]
    pub(crate) fn glass(&mut self, shape: (Rect, Radii), clip: Clip, grid: Grid) -> bool {
        let area = shape.0.intersect(clip.rect).intersect(self.bounds());
        if area.is_empty() || self.solid().is_some() {
            return self.solid().is_none_or(|p| p >> 24 == 255);
        }
        let (sx, sy) = grid.scale();
        let tiles = |origin: i32, start: i32, span: i32, scale: f32| {
            let step = (24. * scale).round().clamp(2., 256.) as i32;
            let offset = (start - origin) % step;
            let count = (span as u32 + offset as u32).div_ceil(step as u32);
            (start - offset, step, count)
        };
        let (left, dx, width) = tiles(shape.0.x, area.x, area.w, sx);
        let (top, dy, height) = tiles(shape.0.y, area.y, area.h, sy);
        let mut pixels = Vec::with_capacity((width * height) as usize);
        // Keep sums for one strip. Each row needs just one corner calculation.
        let mut columns: Vec<_> = (1..=width as i32)
            .map(|x| (left + x * dx, [0u32; 4]))
            .collect();
        for y in 0..height as i32 {
            let start = top + y * dy;
            for row in start.max(area.y)..(start + dy).min(area.y + area.h) {
                let (mut left, right) = clip.masked(row, area.x, area.x + area.w, &[shape]);
                let line = &self.pixels[row as usize * self.width as usize..];
                for (edge, sums) in &mut columns {
                    if left >= right {
                        break;
                    }
                    let end = (*edge).min(right);
                    if left >= end {
                        continue;
                    }
                    for &p in &line[left as usize..end as usize] {
                        if p >> 24 != 255 {
                            return false;
                        }
                        sums[0] += p >> 16 & 255;
                        sums[1] += p >> 8 & 255;
                        sums[2] += p & 255;
                    }
                    sums[3] += (end - left) as u32;
                    left = end;
                }
            }
            // A cell outside the curve contributes no colour to its neighbours.
            pixels.extend(columns.iter_mut().map(|(_, sums)| {
                let [r, g, b, n] = std::mem::take(sums);
                if n == 0 {
                    return 0;
                }
                let average = |v| (v + n / 2) / n;
                average(r) << 24 | average(g) << 16 | average(b) << 8 | 255
            }));
        }
        let source = Picture {
            width,
            height,
            pixels,
        };
        let dest = Rect::new(left, top, width as i32 * dx, height as i32 * dy);
        self.smooth(&source, None, dest, &[shape], clip, |pixel, rgba, _, _| {
            *pixel = opaque(rgba)
        });
        true
    }

    /// Draw `picture` over `rect`, each of the rectangle's pixels taking the picture's
    /// pixel nearest it: a picture the size of its box is drawn pixel for pixel.
    pub fn picture(&mut self, picture: &Picture, rect: Rect, clip: Clip) {
        self.blit(picture, rect, &[], clip, (255, 0, None), Sampling::Nearest);
    }

    pub(crate) fn blit(
        &mut self,
        src: &Picture,
        dest: Rect,
        mask: &Mask,
        clip: Clip,
        (alpha, background, tint): (u32, u32, Option<u32>),
        sampling: Sampling,
    ) {
        let (w, h) = (src.width as usize, src.height as usize);
        let invalid = w == 0 || h == 0 || w.checked_mul(h) != Some(src.pixels.len());
        #[cfg(feature = "smooth-pictures")]
        let (mask, clip, circular, draw) = {
            // A cover image can extend past its circular box.
            // Crop to that box, but keep sampling relative to the full picture.
            let bounds = match mask {
                [(rect, _)] => *rect,
                _ => dest,
            };
            // A second mask is the padding edge of a border already painted with its background.
            let circle = |&(r, corners): &(Rect, Radii)| {
                let radius = corners[0].0;
                mask.len() <= 1
                    && r == bounds
                    && r.w == r.h
                    && r.w >= 2
                    && radius.saturating_mul(2) >= r.w
                    && corners == [(radius, radius); 4]
            };
            let round = clip.round.as_ref().is_some_and(circle);
            let own = mask.first().is_some_and(circle);
            let circular = round || own;
            if let [(rect, corners)] = mask {
                if background & 255 != 0 && (invalid || !circular) {
                    self.fill(*rect, *corners, clip, faded(background, alpha));
                }
            }
            let clip = if round { Clip::to(clip.rect) } else { clip };
            let (mask, clip) = if own {
                (&mask[1..], clip.within(bounds))
            } else {
                (mask, clip)
            };
            // A letterboxed picture leaves part of the background uncovered.
            if !invalid && circular && background & 255 != 0 && dest.intersect(bounds) != bounds {
                self.rows(mask, clip.within(bounds), |left, y, row| {
                    for (x, pixel) in (left..).zip(row) {
                        if !dest.contains(x, y) {
                            blend(pixel, faded(background, circle_alpha(bounds, x, y, alpha)));
                        }
                    }
                });
            }
            let draw = move |pixel: &mut u32, rgba, x, y| {
                if circular {
                    let opacity = circle_alpha(bounds, dest.x + x as i32, dest.y + y as i32, alpha);
                    // Cover the background with the sample before applying the rim once.
                    let rgba = if background & 255 != 0 && rgba & 255 != 255 {
                        filtered([rgba, background], [255, 255 - (rgba & 255)], 255, None)
                    } else {
                        rgba
                    };
                    blend(pixel, faded(rgba, opacity));
                } else {
                    blend(pixel, faded(rgba, alpha));
                }
            };
            (mask, clip, circular, draw)
        };
        if invalid || dest.is_empty() {
            return;
        }
        let width = dest.w as usize;
        match sampling {
            #[cfg(feature = "smooth-pictures")]
            Sampling::Smooth if w != width || h != dest.h as usize => {
                return self.smooth(src, tint, dest, mask, clip, draw);
            }
            _ => {}
        }
        // Round the step up, so that a column on an exact boundary stays on its right side. The
        // excess after i pixels is below i / 2^64, less than the gap to the next boundary.
        let step = ((w as u128) << 64).div_ceil(width as u128);
        self.rows(mask, clip.within(dest), |x, y, row| {
            let dy = (y - dest.y) as usize;
            let src_y = dy * h / dest.h as usize;
            let samples = &src.pixels[src_y * w..][..w];
            let start = (x - dest.x) as usize;
            #[cfg(feature = "smooth-pictures")]
            if w == width && alpha == 255 && !circular && tint.is_none() {
                let span = &samples[start..][..row.len()];
                // An opaque span needs only a change of channel order.
                if span.iter().fold(u32::MAX, |all, pixel| all & pixel) & 255 == 255 {
                    for (pixel, rgba) in row.iter_mut().zip(span) {
                        *pixel = opaque(*rgba);
                    }
                    return;
                }
            }
            let mut position = step * start as u128;
            let pixels = (start..).zip(row).map(|(dx, pixel)| {
                let src_x = (position >> 64) as usize;
                position += step;
                (pixel, samples[src_x], dx)
            });
            #[cfg(not(feature = "smooth-pictures"))]
            let draw = |pixel: &mut u32, rgba, _, _| blend(pixel, faded(rgba, alpha));
            if let Some(ink) = tint {
                for (pixel, rgba, dx) in pixels {
                    // A transparent tap can still show the circle's background.
                    if (rgba | background) & 255 != 0 {
                        draw(pixel, tinted(rgba, ink), dx, dy);
                    }
                }
            } else {
                for (pixel, rgba, dx) in pixels {
                    draw(pixel, rgba, dx, dy);
                }
            }
        });
    }

    #[cfg(feature = "smooth-pictures")]
    fn smooth(
        &mut self,
        src: &Picture,
        tint: Option<u32>,
        dest: Rect,
        mask: &Mask,
        clip: Clip,
        paint: impl Fn(&mut u32, u32, usize, usize),
    ) {
        let (w, h) = (src.width as usize, src.height as usize);
        let dx = (u64::from(src.width) << 32) / dest.w as u64;
        let dy = (u64::from(src.height) << 32) / dest.h as u64;
        self.rows(mask, clip.within(dest), |x, y, row| {
            let j = (y - dest.y) as usize;
            let pixels = ((x - dest.x) as usize..).zip(row);
            if dx.min(dy) >= 8 << 32 {
                let rows = taps(src.height, dest.h, j).map(|y| y * w);
                for (i, pixel) in pixels {
                    let columns = taps(src.width, dest.w, i);
                    let mut samples = [0; 64];
                    for (row, base) in samples.chunks_exact_mut(8).zip(rows) {
                        row.copy_from_slice(&columns.map(|x| src.pixels[base + x]));
                    }
                    paint(pixel, thumbnail(samples, tint), i, j);
                }
            } else {
                let (top, bottom, fy) = axis(dy, h, j);
                let upper = &src.pixels[top * w..][..w];
                let lower = &src.pixels[bottom * w..][..w];
                for (i, pixel) in pixels {
                    let (l, r, fx) = axis(dx, w, i);
                    let colors = [upper[l], upper[r], lower[l], lower[r]];
                    let (x, y) = (256 - fx, 256 - fy);
                    paint(
                        pixel,
                        filtered(colors, [x * y, fx * y, x * fy, fx * fy], 65536, tint),
                        i,
                        j,
                    );
                }
            }
        });
    }

    /// The frame for a display `scale` times as dense: each pixel repeated `scale` times
    /// each way, so that a pixel stays a square with hard edges.
    pub fn scaled(&self, scale: u32) -> Self {
        let scale = scale.max(1);
        let (width, height) = (self.width * scale, self.height * scale);
        let mut pixels = Vec::with_capacity((width * height) as usize);
        if let Some(ink) = self.solid() {
            pixels.resize((width * height) as usize, ink);
        } else {
            for row in self.pixels.chunks(self.width.max(1) as usize) {
                let start = pixels.len();
                for &pixel in row {
                    pixels.extend(std::iter::repeat_n(pixel, scale as usize));
                }
                let end = pixels.len();
                for _ in 1..scale {
                    pixels.extend_from_within(start..end);
                }
            }
        }
        Self {
            width,
            height,
            pixels,
            #[cfg(feature = "drawn-tiles")]
            drawn: Drawn::default(),
        }
    }

    /// The frame as a binary PPM image, for a person or a test to look at.
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        if let Some(ink) = self.solid() {
            for _ in 0..self.width * self.height {
                out.extend_from_slice(&ink.to_be_bytes()[1..]);
            }
        } else {
            for pixel in &self.pixels {
                out.extend_from_slice(&pixel.to_be_bytes()[1..]);
            }
        }
        out
    }
}
