use super::*;

/// # Safety
/// The snapshot must stay live and unchanged while the caller borrows the names.
/// The count pointer must be writable.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_combo_reference(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u8 {
    let scene = &(*raw.cast::<snapshot::Held>()).scene;
    let names = scene
        .row::<exact_scene::ComboReference>(node)
        .map_or("", |(_, text)| text.as_str());
    let (id, field) = names.split_once('\0').unwrap_or_default();
    let names = if scene.role(node) == Some(exact_scene::Role::Combobox) {
        field
    } else {
        id
    };
    *count = names.len();
    names.as_ptr()
}
