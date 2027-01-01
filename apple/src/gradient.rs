/// # Safety
/// The caller exclusively holds the ramp and lends the interpolation string for this call.
#[no_mangle]
pub unsafe extern "C" fn exact_apple_mix_gradient(
    row: *mut exact_scene::GradientRamp,
    method: *const core::ffi::c_char,
) {
    let row = &mut *row;
    let method = core::ffi::CStr::from_ptr(method)
        .to_str()
        .unwrap_or_default();
    exact_core_engine::mix_gradient(row, method);
}
