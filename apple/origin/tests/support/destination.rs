pub fn sizing_destination() -> exact_apple_session::native_destination::Host {
    use std::ffi::c_void;
    extern "C" fn fit(
        _: *mut c_void,
        _: u64,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        width: f32,
        _: &mut f32,
    ) -> f32 {
        width / 2.
    }
    extern "C" fn changed(_: *mut c_void, _: u64) -> bool {
        true
    }
    extern "C" fn retire(_: *mut c_void, _: u64) {}
    extern "C" fn release(_: *mut c_void) {}
    exact_apple_session::native_destination::Host {
        owner: std::ptr::null_mut(),
        fit,
        changed,
        retire,
        release,
    }
}
