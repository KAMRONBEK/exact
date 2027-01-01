//! What `clip-path: inset()` leaves of a text or a button, and a box that clips of its content.
use crate::Frame;
use exact_scene::{ClipRect, Snapshot};

/// What shows of the content of `node`, from its corner, if it clips that.
pub(crate) fn port(s: &Snapshot, node: u32) -> Option<Frame> {
    let (port, _) = s.row::<ClipRect>(node)?;
    let (x, y) = past(s, node);
    let (width, height) = (port.width + 2. * x, port.height + 2. * y);
    Some((port.x - x, port.y - y, width, height))
}

/// How far past its edges a scroller shows its content (`-exact-scroll-clip-margin`). A scene has such rows
/// under this condition (`publish` in `engine/core-engine/src/viewport.rs`).
#[cfg(any(
    exact_scroll_clip,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours)),
))]
fn past(s: &Snapshot, node: u32) -> (f32, f32) {
    s.row::<exact_scene::ScrollClip>(node)
        .map_or((0., 0.), |(row, _)| (row.x, row.y))
}

#[cfg(not(any(
    exact_scroll_clip,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours)),
)))]
fn past(_: &Snapshot, _: u32) -> (f32, f32) {
    (0., 0.)
}

/// What shows of a node whose frame in the window is `frame`, if the app cuts it. Only the scene of a
/// build whose app does has the rows.
#[cfg(exact_inset_clip)]
pub(crate) fn inset(s: &Snapshot, node: u32, (x, y, width, height): Frame) -> Option<Frame> {
    let (row, _) = s.row::<exact_scene::InsetClip>(node)?;
    let edge = |at: f32, bit: u32, of: f32| match row.percent & bit {
        0 => at,
        _ => at / 100. * of,
    };
    let (left, top) = (edge(row.left, 8, width), edge(row.top, 1, height));
    let right = width - edge(row.right, 2, width);
    let bottom = height - edge(row.bottom, 4, height);
    let (width, height) = ((right - left).max(0.), (bottom - top).max(0.));
    Some((x + left, y + top, width, height))
}

/// Whether the app cuts any.
#[cfg(exact_inset_clip)]
pub(crate) fn has_insets(s: &Snapshot) -> bool {
    !s.rows::<exact_scene::InsetClip>().is_empty()
}

#[cfg(not(exact_inset_clip))]
pub(crate) fn inset(_: &Snapshot, _: u32, _: Frame) -> Option<Frame> {
    None
}

#[cfg(not(exact_inset_clip))]
pub(crate) fn has_insets(_: &Snapshot) -> bool {
    false
}
