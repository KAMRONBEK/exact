use super::*;
use exact_scene::ScrollZoom;

/// # Safety
/// The snapshot is live. Zero means that this scroll has no zoom declaration.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_scroll_zoom(raw: *const c_void, node: u32) -> f32 {
    (*raw.cast::<snapshot::Held>())
        .scene
        .row::<ScrollZoom>(node)
        .map_or(0., |(row, _)| row.max)
}

/// # Safety
/// The returned row is borrowed from a live snapshot.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_zoom_settings(
    raw: *const c_void,
    node: u32,
) -> *const ScrollZoom {
    (*raw.cast::<snapshot::Held>())
        .scene
        .row::<ScrollZoom>(node)
        .map_or(core::ptr::null(), |(row, _)| row as *const _)
}

/// # Safety
/// The revision is live and count writable. The rows are borrowed until release.
#[no_mangle]
pub unsafe extern "C" fn exact_revision_scroll_zooms(
    raw: *const c_void,
    count: *mut usize,
) -> *const ScrollZoom {
    const _: () =
        assert!(size_of::<ScrollZoom>() == 24 && core::mem::offset_of!(ScrollZoom, max) == 4);
    let rows = &(*raw.cast::<Revision>()).scroll_zooms;
    *count = rows.len();
    rows.as_ptr()
}
