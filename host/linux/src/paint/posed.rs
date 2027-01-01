//! A subtree that is turned, scaled or moved by part of a pixel. It is drawn upright into a clear
//! layer of its own, which is then sampled where the frame shows it.
use super::{Clip, Frame, Inherited, Native, Painted, Rect, Target};
use crate::frame::Grid;

/// The least part of its size that a box still shows at. A box has at most this many pixels.
const LEAST: f64 = 1. / 16384.;
/// The most pixels of a layer. Boxes turned inside each other can ask for more.
const MOST: i64 = 1 << 26;
/// The most pixels of a layer for one of the layout. Larger letters fail to draw.
const DENSEST: f32 = 32.;
/// Keep the numbers of a rectangle far from the end of their type.
const FAR: f64 = (1 << 28) as f64;

/// `x` and `y` of a point become `a·x + c·y + e` and `b·x + d·y + f`, as for a CSS `matrix()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose(pub(crate) [f64; 6]);

impl Pose {
    /// The six numbers, for a renderer of its own.
    pub fn matrix(self) -> [f64; 6] {
        self.0
    }

    /// Move the local origin to the box's corner in the enclosing layer.
    fn placed(self, x: f64, y: f64) -> Self {
        let [a, b, c, d, e, f] = self.0;
        Self([a, b, c, d, e + x - a * x - c * y, f + y - b * x - d * y])
    }

    fn at(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Nothing for a matrix that leaves no area.
    fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let area = a * d - b * c;
        let [a, b, c, d] = [d / area, -b / area, -c / area, a / area];
        let inverse = [a, b, c, d, -a * e - c * f, -b * e - d * f];
        let finite = inverse.iter().all(|n| n.is_finite());
        finite.then_some(Self(inverse))
    }

    /// This matrix after `first`.
    fn after(self, first: Self) -> Self {
        let [a, b, c, d, e, f] = first.0;
        let [ax, bx] = [self.at(a, b), self.at(c, d)];
        let ([_, _, _, _, x, y], moved) = (self.0, self.at(e, f));
        Self([ax.0 - x, ax.1 - y, bx.0 - x, bx.1 - y, moved.0, moved.1])
    }

    /// From layout pixels to a grid's pixels.
    fn pixels(grid: Grid) -> Self {
        let ((across, down), (left, top)) = (grid.scale(), grid.origin());
        let [e, f] = [left, top].map(|n| -f64::from(n));
        Self([across.into(), 0., 0., down.into(), e, f])
    }

    /// The smallest whole rectangle around where `r` goes.
    fn around(self, r: Rect) -> Rect {
        let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(f64::from);
        let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        let corners = corners.map(|(x, y)| self.at(x, y));
        let side = |pick: fn(&(f64, f64)) -> f64| {
            let sides = corners.iter().map(pick);
            // A turn can leave a whole edge just beyond itself.
            let low = sides.clone().fold(f64::MAX, f64::min) + 1e-6;
            let high = sides.fold(f64::MIN, f64::max) - 1e-6;
            let whole = |n: f64| n.clamp(-FAR, FAR) as i32;
            (whole(low.floor()), whole(high.ceil()))
        };
        let ((x, right), (y, bottom)) = (side(|p| p.0), side(|p| p.1));
        Rect::new(x, y, (right - x).max(0), (bottom - y).max(0))
    }
}

/// Where a target in a posed box takes the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Upright {
    /// From the frame to where the posed box was drawn upright.
    back: Pose,
    /// The whole target, and the part of it that its clips let through.
    whole: Rect,
    part: Clip,
}

impl Upright {
    pub(super) fn contains(&self, x: i32, y: i32) -> bool {
        let (x, y) = self.back.at(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let (left, right) = self.part.columns(y, x, x.saturating_add(1));
        left < right
    }

    pub(super) fn offset(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = self.back.at(x.into(), y.into());
        [
            (x - f64::from(self.whole.x)) as f32,
            (y - f64::from(self.whole.y)) as f32,
        ]
    }
}

/// What a posed box interrupts: the frame around it, and where its own targets start.
pub(super) struct Layer {
    around: Frame,
    grid: Grid,
    clip: Clip,
    /// From where the box is upright to where it shows, in layout pixels.
    turned: Pose,
    /// The other way, in layout pixels and from the frame's pixels to the layer's. Nothing for
    /// a box that does not show.
    back: Option<(Pose, Pose)>,
    targets: Targets,
    posed: usize,
    /// What lies under the box. The box covers it where it shows, and not where it is upright.
    #[cfg(feature = "native-fields")]
    covers: Option<super::fields::Covers>,
    #[cfg(feature = "pages")]
    pages: Vec<super::PageBox>,
    #[cfg(feature = "desktop-video")]
    video: Option<super::VideoBox>,
}

/// The first target of each kind inside a layer or a rounded clip.
pub(super) struct Targets {
    #[cfg(feature = "places")]
    places: usize,
    controls: usize,
    scrollers: usize,
    #[cfg(feature = "toggles")]
    labels: usize,
    #[cfg(feature = "pointing")]
    hovers: usize,
    #[cfg(feature = "pointer-events")]
    pointers: usize,
}

impl Targets {
    pub(super) fn start(out: &Painted) -> Self {
        Self {
            #[cfg(feature = "places")]
            places: out.places.len(),
            controls: out.controls.len(),
            scrollers: out.scrollers.len(),
            #[cfg(feature = "toggles")]
            labels: out.labels.len(),
            #[cfg(feature = "pointing")]
            hovers: out.hovers.len(),
            #[cfg(feature = "pointer-events")]
            pointers: out.pointers.len(),
        }
    }

    pub(super) fn clip(
        out: &Painted,
        from: Inherited,
        clip: Clip,
    ) -> Option<impl FnOnce(&mut Painted)> {
        let needed = from.posed;
        #[cfg(feature = "places")]
        let needed = needed || !out.places.is_empty();
        if !needed || clip.round.is_none() || clip.round == from.clip.round {
            return None;
        }
        let start = Self::start(out);
        Some(move |out: &mut Painted| {
            // Outside a transform only places need the rounded mask for drop hit testing.
            #[cfg(feature = "places")]
            let start = if from.posed {
                start
            } else {
                Self {
                    places: start.places,
                    ..Self::start(out)
                }
            };
            start.rounded(out, clip);
        })
    }

    fn rounded(&self, out: &mut Painted, clip: Clip) {
        self.record(out, Pose([1., 0., 0., 1., 0., 0.]), Some(clip));
    }

    fn record(&self, out: &mut Painted, back: Pose, mask: Option<Clip>) {
        let controls = out.controls.iter().enumerate().skip(self.controls);
        let controls = controls.map(|(at, c)| (Target::Control(at), c.rect, c.clip));
        let ports = out.scrollers.iter().enumerate().skip(self.scrollers);
        let ports = ports.map(|(at, s)| (Target::Scroller(at), s.port, s.port));
        let targets = controls.chain(ports);
        #[cfg(feature = "toggles")]
        let targets = targets.chain(
            out.labels
                .iter()
                .enumerate()
                .skip(self.labels)
                .map(|(at, c)| (Target::Label(at), c.rect, c.clip)),
        );
        #[cfg(feature = "pointing")]
        let targets = targets.chain(
            out.hovers
                .iter()
                .enumerate()
                .skip(self.hovers)
                .map(|(at, c)| (Target::Hover(at), c.rect, c.clip)),
        );
        #[cfg(feature = "pointer-events")]
        let targets = targets.chain(
            (out.pointers.iter().enumerate().skip(self.pointers))
                .map(|(at, (p, _))| (Target::Pointer(at), p.rect, p.clip)),
        );
        #[cfg(feature = "places")]
        let targets = targets.chain(
            (out.places.iter().enumerate().skip(self.places))
                .map(|(at, c)| (Target::Place(at), c.rect, c.clip)),
        );
        out.posed.extend(targets.map(|(target, whole, clip)| {
            let part = mask.map_or_else(
                || Clip::to(whole.intersect(clip)),
                |m| m.within(whole.intersect(clip)),
            );
            (target, Upright { back, whole, part })
        }));
    }
}

/// The part of the frame where a posed box shows.
#[cfg(feature = "drawn-elsewhere")]
pub(super) fn seen(pose: Pose, node: &exact_scene::Node, from: &Inherited) -> Rect {
    let (x, y) = (from.origin.0 + node.x, from.origin.1 + node.y);
    let turned = pose.placed(x.into(), y.into());
    let whole = turned.around(Rect::snap(x, y, node.width, node.height));
    whole.intersect(from.clip.rect)
}

/// Draw what follows into a layer, until [`close`].
pub(super) fn open(
    pose: Pose,
    node: &exact_scene::Node,
    leaf: bool,
    from: &mut Inherited,
    out: &mut Painted,
    native: &mut impl Native,
) -> Layer {
    let (x, y) = (from.origin.0 + node.x, from.origin.1 + node.y);
    let turned = pose.placed(x.into(), y.into());
    // Each unit vector gives the sampling density along that local axis.
    let [a, b, c, d, _, _] = pose.0;
    let density = [a.hypot(b), c.hypot(d)];
    let outer = native.grid();
    let shown = outer.clip(from.clip).rect.intersect(out.frame.bounds());
    let mut grid = outer;
    let mut part = Rect::default();
    let back = turned.inverse().zip(Pose::pixels(outer).inverse());
    let back = back.filter(|_| !shown.is_empty() && density.iter().all(|n| n.abs() >= LEAST));
    let back = back.and_then(|(upright, pixels)| {
        let from = upright.after(pixels);
        let mut fine = density;
        loop {
            let next = outer.denser(fine);
            // The blend at the edges reads one pixel further.
            let room = Pose::pixels(next).after(from).around(shown);
            let room = room.inset([-2; 4]);
            let (now, before) = (next.scale(), outer.scale());
            let sharp = now.0.max(now.1) > DENSEST.max(before.0).max(before.1);
            if !sharp && i64::from(room.w) * i64::from(room.h) <= MOST {
                // A translated leaf only needs its own pixels and the sampling margin.
                // Keep the same grid density and the same limit on large layers.
                let room = if leaf && [a, b, c, d] == [1., 0., 0., 1.] && native.trims_layers() {
                    let rect = Rect::snap(x, y, node.width, node.height);
                    room.intersect(next.rect(rect).inset([-2; 4]))
                } else {
                    room
                };
                (grid, part) = (next.from_pixel((room.x, room.y)), room);
                return Some((upright, Pose::pixels(grid).after(from)));
            }
            // No grid is coarser than at the least scale.
            if fine.iter().all(|n| n.abs() <= LEAST) {
                return None;
            }
            fine = fine.map(|n| n / 2.);
        }
    });
    let whole = Rect::new(0, 0, part.w, part.h);
    let seen = Pose::pixels(grid).inverse().filter(|_| back.is_some());
    let layer = Layer {
        around: std::mem::replace(&mut out.frame, Frame::clear_of(whole)),
        grid: outer,
        clip: from.clip,
        turned,
        back,
        targets: Targets::start(out),
        posed: out.posed.len(),
        #[cfg(feature = "native-fields")]
        covers: out.covers.take(),
        #[cfg(feature = "pages")]
        pages: std::mem::take(&mut out.pages),
        #[cfg(feature = "desktop-video")]
        video: out.video.take(),
    };
    native.set_grid(grid);
    from.posed = true;
    from.clip = Clip::to(seen.map_or(whole, |seen| seen.around(whole)));
    layer
}

/// Blend the layer into the frame around it, and move its targets to where they show.
pub(super) fn close(layer: Layer, out: &mut Painted, native: &mut impl Native) {
    let drawn = std::mem::replace(&mut out.frame, layer.around);
    native.set_grid(layer.grid);
    let port = |r: Rect| match layer.back {
        Some(_) if !r.is_empty() => layer.turned.around(r).intersect(layer.clip.rect),
        _ => Rect::default(),
    };
    let nested = layer.posed..out.posed.len();
    if let Some((back, _)) = layer.back {
        for (_, inner) in &mut out.posed[layer.posed..] {
            inner.back = inner.back.after(back);
        }
        layer.targets.record(out, back, None);
    }
    let boxes = out.controls[layer.targets.controls..].iter_mut();
    #[cfg(feature = "toggles")]
    let boxes = boxes.chain(&mut out.labels[layer.targets.labels..]);
    #[cfg(feature = "pointing")]
    let boxes = boxes.chain(&mut out.hovers[layer.targets.hovers..]);
    #[cfg(feature = "pointer-events")]
    let boxes = boxes.chain((out.pointers[layer.targets.pointers..].iter_mut()).map(|(p, _)| p));
    #[cfg(feature = "places")]
    let boxes = boxes.chain(&mut out.places[layer.targets.places..]);
    for target in boxes {
        // Two disjoint rectangles can have overlapping bounds after a turn.
        target.clip = port(target.rect.intersect(target.clip));
        target.rect = layer.turned.around(target.rect);
    }
    for scroller in &mut out.scrollers[layer.targets.scrollers..] {
        scroller.port = port(scroller.port);
    }
    if layer.back.is_some() {
        // The innermost entry holds the original corners. Map them through
        // the composed pose, retaining the clips of enclosing layers.
        for (target, inner) in out.posed[nested].iter().rev() {
            let Some(ahead) = inner.back.inverse() else {
                continue;
            };
            let c = match *target {
                Target::Control(i) => &mut out.controls[i],
                Target::Scroller(_) => continue,
                #[cfg(feature = "places")]
                Target::Place(i) => &mut out.places[i],
                #[cfg(feature = "toggles")]
                Target::Label(i) => &mut out.labels[i],
                #[cfg(feature = "pointing")]
                Target::Hover(i) => &mut out.hovers[i],
                #[cfg(feature = "pointer-events")]
                Target::Pointer(i) => &mut out.pointers[i].0,
            };
            c.rect = ahead.around(inner.whole);
            if !inner.part.rect.is_empty() {
                c.clip = c.clip.intersect(ahead.around(inner.part.rect));
            }
        }
        if layer.clip.round.is_some() {
            layer.targets.rounded(out, layer.clip);
        }
    }
    #[cfg(feature = "native-fields")]
    {
        out.covers = layer.covers;
    }
    #[cfg(feature = "pages")]
    {
        out.pages = layer.pages;
    }
    #[cfg(feature = "desktop-video")]
    {
        out.video = layer.video;
    }
    let Some((_, back)) = layer.back else {
        return;
    };
    let Some((ink, ahead)) = drawn.ink().zip(back.inverse()) else {
        return;
    };
    let clip = layer.grid.clip(layer.clip);
    let shown = ahead.around(ink.inset([-1; 4]));
    let shown = shown.intersect(clip.rect).intersect(out.frame.bounds());
    if shown.is_empty() {
        return;
    }
    #[cfg(any(feature = "native-fields", feature = "desktop-video"))]
    if let Some(layout) = Pose::pixels(layer.grid).inverse() {
        out.cover_native(layout.around(shown));
    }
    let mut words = vec![0; shown.w as usize * shown.h as usize];
    let [a, b, ..] = back.0;
    for (row, y) in words.chunks_mut(shown.w as usize).zip(shown.y..) {
        let from = back.at(f64::from(shown.x) + 0.5, f64::from(y) + 0.5);
        drawn.along(from, (a, b), row);
    }
    out.frame.over(shown, &words, clip);
}
