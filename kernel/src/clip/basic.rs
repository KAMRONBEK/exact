//! CSS Shapes 1 §3.1: resolve basic shapes (`ClipValue`) at the current
//! border-box size into drawing segments (`Path`) and Apple host payloads.

use crate::svg::{Path, Seg};
use exact_motion::clip::{ClipRadius, ClipValue};

fn finite(v: f64) -> f32 {
    v.clamp(-(f32::MAX as f64), f32::MAX as f64) as f32
}

/// Numeric payload length for Apple presenters (`ClipGeometry`), without
/// allocating it.
pub(super) fn value_count(shape: &ClipValue) -> usize {
    match shape {
        ClipValue::Polygon { points, .. } => points.len() * 4,
        ClipValue::Inset { .. } => 24,
        ClipValue::Circle { .. } | ClipValue::Ellipse { .. } => 8,
        ClipValue::None | ClipValue::Path { .. } => 0,
    }
}

/// Typed host payload for Apple presenters (`ClipGeometry`): shape name and
/// `[px, percent]` length pairs. Radius `[-1, 0]` is `closest-side`,
/// `[-2, 0]` `farthest-side`.
pub(super) fn data(shape: &ClipValue) -> Option<(&'static str, Vec<f32>)> {
    Some(match shape {
        ClipValue::Polygon { points, .. } => (
            "polygon",
            points.iter().flatten().flat_map(|n| n.data()).collect(),
        ),
        ClipValue::Inset { edges, rx, ry } => (
            "inset",
            edges
                .iter()
                .chain(rx)
                .chain(ry)
                .flat_map(|n| n.data())
                .collect(),
        ),
        ClipValue::Circle { center, radius } => (
            "circle",
            center
                .iter()
                .flat_map(|n| n.data())
                .chain([*radius, *radius].into_iter().flat_map(|r| r.data()))
                .collect(),
        ),
        ClipValue::Ellipse { center, radii } => (
            "ellipse",
            center
                .iter()
                .flat_map(|n| n.data())
                .chain(radii.iter().flat_map(|r| r.data()))
                .collect(),
        ),
        ClipValue::None | ClipValue::Path { .. } => return None,
    })
}

/// Resolve a basic shape at border-box size `(w, h)` into absolute path
/// segments.
pub(super) fn path(shape: &ClipValue, w: f32, h: f32) -> Path {
    match shape {
        ClipValue::Polygon { points, .. } => Path::polyline(
            &points
                .iter()
                .map(|p| (p[0].resolve(w), p[1].resolve(h)))
                .collect::<Vec<_>>(),
            true,
        ),
        ClipValue::Inset { edges, rx, ry } => {
            let [mut t, mut r, mut b, mut l] =
                std::array::from_fn(|i| edges[i].resolve(if i % 2 == 0 { h } else { w }));
            reduce(&mut t, &mut b, h);
            reduce(&mut l, &mut r, w);
            let iw = (w - l - r).max(0.);
            let ih = (h - t - b).max(0.);
            // Percentage radii use the reference box, not the inset rectangle.
            // Clamp negative overshooting mixed-unit radii at resolution time.
            let mut radii = std::array::from_fn(|i| {
                (
                    f64::from(rx[i].resolve(w).max(0.)),
                    f64::from(ry[i].resolve(h).max(0.)),
                )
            });
            let sums = [
                radii[0].0 + radii[1].0,
                radii[3].0 + radii[2].0,
                radii[0].1 + radii[3].1,
                radii[1].1 + radii[2].1,
            ];
            let mut factor = 1f64;
            for (extent, sum) in [iw, iw, ih, ih].into_iter().zip(sums) {
                if sum > 0. {
                    factor = factor.min(f64::from(extent) / sum);
                }
            }
            for (x, y) in &mut radii {
                *x *= factor;
                *y *= factor;
            }
            rounded(l, t, iw, ih, radii.map(|(x, y)| (x as f32, y as f32)))
        }
        ClipValue::Circle { center, radius } => {
            let cx = center[0].resolve(w);
            let cy = center[1].resolve(h);
            let r = match *radius {
                ClipRadius::Length(n) => n
                    .resolve(finite(
                        f64::from(w).hypot(f64::from(h)) / std::f64::consts::SQRT_2,
                    ))
                    .max(0.),
                ClipRadius::Closest => radius.resolve(cx, w).min(radius.resolve(cy, h)),
                ClipRadius::Farthest => radius.resolve(cx, w).max(radius.resolve(cy, h)),
            };
            crate::svg::ellipse(cx, cy, Some(r), Some(r)).unwrap_or_else(empty)
        }
        ClipValue::Ellipse { center, radii } => {
            let cx = center[0].resolve(w);
            let cy = center[1].resolve(h);
            let rx = radii[0].resolve(cx, w);
            let ry = radii[1].resolve(cy, h);
            crate::svg::ellipse(cx, cy, Some(rx), Some(ry)).unwrap_or_else(empty)
        }
        ClipValue::None | ClipValue::Path { .. } => empty(),
    }
}

fn reduce(a: &mut f32, b: &mut f32, extent: f32) {
    let sum = f64::from(*a) + f64::from(*b);
    if sum > f64::from(extent) {
        let f = f64::from(extent) / sum;
        *a = finite(f64::from(*a) * f);
        *b = finite(f64::from(*b) * f);
    }
}

fn empty() -> Path {
    Path(vec![Seg::Move(0., 0.), Seg::Close])
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: [(f32, f32); 4]) -> Path {
    if w <= 0. || h <= 0. {
        return empty();
    }
    let k = 0.552_284_8;
    let [(a, b), (c, d), (e, f), (g, i)] = r;
    Path(vec![
        Seg::Move(x + a, y),
        Seg::Line(x + w - c, y),
        Seg::Cubic(x + w - c + k * c, y, x + w, y + d - k * d, x + w, y + d),
        Seg::Line(x + w, y + h - f),
        Seg::Cubic(
            x + w,
            y + h - f + k * f,
            x + w - e + k * e,
            y + h,
            x + w - e,
            y + h,
        ),
        Seg::Line(x + g, y + h),
        Seg::Cubic(x + g - k * g, y + h, x, y + h - i + k * i, x, y + h - i),
        Seg::Line(x, y + b),
        Seg::Cubic(x, y + b - k * b, x + a - k * a, y, x + a, y),
        Seg::Close,
    ])
}
