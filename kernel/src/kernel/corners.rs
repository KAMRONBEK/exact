//! A box's corner variants (LLP 1123 D8, D10): how far UIKit's corner adaptation raises a
//! region of a box, by the rule plain UIKit apps follow on the iPhone 18 Pro (iOS 27.0) and the
//! iPhone Duo (iOS 27.1). The host reports the window's corners; the kernel places each box
//! against them through its owner's window map.
use super::super::area::{self, Space};
use super::super::regions::{RegionKind, ReservedRegion};
use super::super::window_map::WindowMap;
use crate::arena::NodeArena;

/// What a host reports of the corners of an owner's window, in the window's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowCorners {
    /// The window's width and height.
    pub size: [f32; 2],
    /// Its corner radii, top left, top right, bottom right, bottom left (on UIKit, the
    /// `effectiveRadius(corner:)` of a view that fills the window with a container-concentric
    /// corner configuration).
    pub radii: [f32; 4],
}

impl WindowCorners {
    /// Whether every length is finite and none is negative.
    pub(super) fn valid(&self) -> bool {
        let lengths = self.size.iter().chain(&self.radii);
        lengths.into_iter().all(|v| v.is_finite() && *v >= 0.0)
    }
}

/// The distance a square corner moves along one axis to meet the middle of an arc of radius 1.
const INSET_PER_RADIUS: f64 = 1.0 - std::f64::consts::FRAC_1_SQRT_2;

/// How far corner adaptation raises each edge of `slot`'s regions, top right bottom left, in
/// its owner's units: first from the window's rounded corners (top and bottom as vertical
/// adaptation does, left and right as horizontal adaptation does), and second from active
/// occlusion regions at the window's edges (as the iPhone Duo's camera housing is) for margins
/// and readable content outside a scroll view. Each corner of the box has the window's radius
/// there less the corner's distance from the window's, the larger of the two axes', and at most
/// half the box's width and height; an edge takes the larger of its two corners' insets, rounded
/// to the pixel. Nothing where the owner's map into its window is unknown or turns it.
pub(super) fn insets(
    arena: &NodeArena,
    slot: u32,
    space: &Space,
    corners: &WindowCorners,
    margins: [f32; 4],
) -> ([f32; 4], [f32; 4]) {
    let Some((map, [x, y, w, h])) = placed(arena, slot, space) else {
        return ([0.0; 4], [0.0; 4]);
    };
    let [width, height] = corners.size.map(f64::from);
    let (sx, sy) = (f64::from(map.0[0]), f64::from(map.0[3]));
    // The box clipped to the window: a corner's radius fits inside both the box and its visible
    // part in the window, so a box wholly outside the window takes no corner inset
    let (vx0, vy0) = (x.max(0.0), y.max(0.0));
    let (vx1, vy1) = ((x + w).min(width), (y + h).min(height));
    let (vw, vh) = ((vx1 - vx0).max(0.0), (vy1 - vy0).max(0.0));
    let (left, top) = (vx0, vy0);
    let (right, bottom) = ((width - vx1).max(0.0), (height - vy1).max(0.0));
    let (cap_w, cap_h) = ((w / 2.0).min(vw), (h / 2.0).min(vh));
    let radius = |corner: usize, dx: f64, dy: f64| {
        (f64::from(corners.radii[corner]) - dx.max(dy))
            .min(cap_w)
            .min(cap_h)
            .max(0.0)
    };
    let (tl, tr) = (radius(0, left, top), radius(1, right, top));
    let (br, bl) = (radius(2, right, bottom), radius(3, left, bottom));
    let scale = f64::from(
        arena
            .display_scale_next
            .or(arena.display_scale)
            .unwrap_or(1.0),
    );
    let inset = |a: f64, b: f64, per_unit: f64| {
        let points = a.max(b) * INSET_PER_RADIUS;
        (((points * scale).round() / scale) / per_unit) as f32
    };
    let corner = [
        inset(tl, tr, sy),
        inset(tr, br, sx),
        inset(br, bl, sy),
        inset(bl, tl, sx),
    ];
    let occlusion = occlusion_insets(
        arena,
        slot,
        space.owner,
        map,
        [vx0, vy0, vx1, vy1],
        [width, height],
        margins,
    );
    (corner, occlusion)
}

/// How far corner adaptation raises each edge of `slot`'s margins and readable content to clear
/// active occlusion regions at the window's edges that `margins` meet, outside a scroll view.
/// A box whose margins come from its safe area already clears such a region.
fn occlusion_insets(
    arena: &NodeArena,
    slot: u32,
    owner: Option<u32>,
    map: WindowMap,
    frame: [f64; 4],
    [width, height]: [f64; 2],
    margins: [f32; 4],
) -> [f32; 4] {
    let mut insets = [0.0f32; 4];
    let Some(owner) = owner else {
        return insets;
    };
    let Some(regions) = arena.observations.regions.get(&owner) else {
        return insets;
    };
    let occludes = |r: &&ReservedRegion| r.active && r.kind == RegionKind::Occlusion;
    if !regions.iter().any(|r| occludes(&r)) || scrolled(arena, slot, owner) {
        return insets;
    }
    let (sx, sy) = (f64::from(map.0[0]), f64::from(map.0[3]));
    let [top, right, bottom, left] = margins.map(f64::from);
    let inner = [
        frame[0] + left * sx,
        frame[1] + top * sy,
        frame[2] - right * sx,
        frame[3] - bottom * sy,
    ];
    if inner[0] >= inner[2] || inner[1] >= inner[3] {
        return insets;
    }
    let near = f64::from(area::tolerance(arena));
    for region in regions.iter().filter(occludes) {
        let [rx, ry, rw, rh] = map.rect(region.frame.map(f64::from));
        if !(inner[0] < rx + rw && rx < inner[2] && inner[1] < ry + rh && ry < inner[3]) {
            continue;
        }
        // The window's edges the region lies at decide which of the box's edges clear it
        let clear = [
            (ry <= near).then_some((ry + rh - frame[1]) / sy),
            (rx + rw >= width - near).then_some((frame[2] - rx) / sx),
            (ry + rh >= height - near).then_some((frame[3] - ry) / sy),
            (rx <= near).then_some((rx + rw - frame[0]) / sx),
        ];
        for (inset, clear) in insets.iter_mut().zip(clear) {
            *inset = inset.max(clear.unwrap_or(0.0) as f32);
        }
    }
    insets
}

/// The owner's map into its window where it only moves and scales it, with `slot`'s frame in
/// the window, x y width height.
fn placed(arena: &NodeArena, slot: u32, space: &Space) -> Option<(WindowMap, [f64; 4])> {
    let map = *arena.observations.window_maps.get(&space.owner?)?;
    let [a, b, c, d, _, _] = map.0;
    if b != 0.0 || c != 0.0 || a <= 0.0 || d <= 0.0 {
        return None;
    }
    let edges = space.edges(arena, slot);
    let (width, height) = space.size;
    let frame = [
        edges[3],
        edges[0],
        width - edges[1] - edges[3],
        height - edges[0] - edges[2],
    ];
    Some((map, map.rect(frame.map(f64::from))))
}

/// Whether a scroll view lies between `slot` and its owner's root.
fn scrolled(arena: &NodeArena, slot: u32, owner: u32) -> bool {
    let mut at = slot;
    while at != owner {
        let Some(parent) = arena.parent(at) else {
            return false;
        };
        if area::scroll_view(arena, parent) {
            return true;
        }
        at = parent;
    }
    false
}
