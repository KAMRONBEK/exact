//! Which boxes are elsewhere than the layout puts them, and how their corners curve.
use exact_scene::{motion::anim_flag, KeyframeAnim, Paint, Snapshot, Transform};

/// Whether the row of a box that stays in its place says only how its corners curve.
pub fn stays(row: &Transform) -> bool {
    row.continuous != 0 && row.touch_action == 0 && row.transitions == 0 && !moved(row)
}

/// The boxes that are elsewhere than the layout puts them, and those with an animation. One with only a
/// `transition` is in its place until it changes, and one with only an `-exact-exit-animation` until it leaves.
pub fn movers(s: &Snapshot) -> impl Iterator<Item = u32> + '_ {
    let rows = s.rows::<Transform>().values();
    let elsewhere = rows.filter(|(row, _)| moved(row));
    let animated = s.rows::<KeyframeAnim>().values();
    let animated = animated.filter(|(row, _)| plays(row));
    elsewhere
        .map(|(row, _)| row.node)
        .chain(animated.map(|(row, _)| row.node))
}

/// Whether an animation moves a box while it is on the page.
pub(crate) fn plays(row: &KeyframeAnim) -> bool {
    row.flags & anim_flag::HAS_ENTER != 0
}

/// Whether a box is elsewhere than the layout puts it. The row of one that is not says how it goes there.
pub(crate) fn moved(row: &Transform) -> bool {
    let by = [row.tx, row.ty, row.tx_pct, row.ty_pct, row.tz, row.angle];
    let moved = by != [0.; 6] || [row.scale, row.scale_y] != [1.; 2];
    #[cfg(exact_box_transforms)]
    let moved = moved || row.has_list != 0;
    moved
}

/// The paint with negative radii if the corners are continuous.
pub(crate) fn curved(s: &Snapshot, mut paint: Paint) -> Paint {
    let radii = [
        &mut paint.top_left_x,
        &mut paint.top_left_y,
        &mut paint.top_right_x,
        &mut paint.top_right_y,
        &mut paint.bottom_right_x,
        &mut paint.bottom_right_y,
        &mut paint.bottom_left_x,
        &mut paint.bottom_left_y,
    ];
    if radii.iter().any(|radius| **radius > 0.) {
        let row = s.row::<Transform>(paint.node);
        if row.is_some_and(|(row, _)| row.continuous != 0) {
            radii.into_iter().for_each(|radius| *radius = -*radius);
        }
    }
    paint
}
