//! CSS gradient geometry shared by style resolution and compiled paint.

/// The line through the centre whose perpendiculars touch the extreme corners.
/// A corner direction carries two signs. Its normal passes through the other
/// two corners, so the direction scales with the opposite box dimensions.
pub fn line([w, h]: [f32; 2], [x, y]: [f32; 2], corner: bool) -> [(f32, f32); 2] {
    let (cx, cy) = (w / 2., h / 2.);
    let (dx, dy) = if corner {
        let norm = w * w + h * h;
        let scale = if norm == 0. { 0. } else { w * h / norm };
        (x * h * scale, y * w * scale)
    } else {
        let half = (w * x.abs() + h * y.abs()) / 2.;
        (x * half, y * half)
    };
    [(cx - dx, cy - dy), (cx + dx, cy + dy)]
}

/// A `<length-percentage>` of a position or a radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// CSS pixels.
    Px(f32),
    /// Percent of the box's side, 0–100 (keywords are 0, 50, 100).
    Percent(f32),
}

// A parsed length is finite.
impl Eq for Length {}

impl Length {
    /// The length in CSS pixels along a side.
    pub fn resolve(self, side: f32) -> f32 {
        match self {
            Length::Px(px) => px,
            Length::Percent(p) => side * p / 100.0,
        }
    }
}

/// CSS `<radial-extent>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// `closest-side`.
    ClosestSide,
    /// `closest-corner`.
    ClosestCorner,
    /// `farthest-side`.
    FarthestSide,
    /// `farthest-corner`, the initial value.
    FarthestCorner,
}

/// CSS `<radial-size>` (CSS Images 3 §3.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialSize {
    /// An extent keyword, measured from the centre to the box.
    Extent(Extent),
    /// Horizontal and vertical radii; a circle's are one px length twice.
    Radii([Length; 2]),
}

/// The ending shape of a `radial-gradient()`, before the box is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radial {
    /// `circle`, else `ellipse`.
    pub circle: bool,
    /// How far the shape reaches.
    pub size: RadialSize,
    /// Its centre: horizontal, vertical.
    pub at: [Length; 2],
}

impl Radial {
    /// The centre and the two radii in a box. `core` has no `f32::hypot`, so the caller
    /// supplies it.
    pub fn place(self, [w, h]: [f32; 2], hypot: fn(f32, f32) -> f32) -> [(f32, f32); 2] {
        let (cx, cy) = (self.at[0].resolve(w), self.at[1].resolve(h));
        let extent = match self.size {
            RadialSize::Extent(extent) => extent,
            RadialSize::Radii([x, y]) => return [(cx, cy), (x.resolve(w), y.resolve(h))],
        };
        let (left, right) = (cx.abs(), (w - cx).abs());
        let (top, bottom) = (cy.abs(), (h - cy).abs());
        let near = (left.min(right), top.min(bottom));
        let far = (left.max(right), top.max(bottom));
        // An ellipse through the corner has the ratio of the side form.
        let ellipse = |(x, y): (f32, f32)| {
            let scale = core::f32::consts::SQRT_2;
            (x * scale, y * scale)
        };
        let circle = |r: f32| (r, r);
        let radii = match (self.circle, extent) {
            (true, Extent::ClosestSide) => circle(near.0.min(near.1)),
            (true, Extent::FarthestSide) => circle(far.0.max(far.1)),
            (true, Extent::ClosestCorner) => circle(hypot(near.0, near.1)),
            (true, Extent::FarthestCorner) => circle(hypot(far.0, far.1)),
            (false, Extent::ClosestSide) => near,
            (false, Extent::FarthestSide) => far,
            (false, Extent::ClosestCorner) => ellipse(near),
            (false, Extent::FarthestCorner) => ellipse(far),
        };
        [(cx, cy), radii]
    }
}
