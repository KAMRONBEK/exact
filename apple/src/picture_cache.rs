//! Account changes cross the same handoff as the requests they govern (LLP 1162.003 D3).
use super::{c_void, CoreEngine, Picture};

extern "C" {
    fn exact_picture_state(length: *mut usize) -> *const u8;
    fn exact_picture_observe(
        context: *mut c_void,
        account: *const u8,
        length: usize,
        version: u64,
        clear: bool,
    );
}

pub fn account(engine: &CoreEngine) -> Option<&str> {
    let mut len = 0;
    // SAFETY: the generated link lends a static UTF-8 literal.
    let name = unsafe { core::slice::from_raw_parts(exact_picture_state(&mut len), len) };
    engine
        .slot_by_name(core::str::from_utf8(name).ok()?)?
        .as_str()
}

/// # Safety
/// The context belongs to the carrier of the window being polled.
pub unsafe fn observe(context: *mut c_void, account: &str, version: u64, clear: bool) {
    exact_picture_observe(context, account.as_ptr(), account.len(), version, clear);
}

/// # Safety
/// The request borrows the common prefix of a live CarrierRequest. The callback copies
/// the name before returning.
#[no_mangle]
pub unsafe extern "C" fn exact_request_picture_source(
    raw: *const c_void,
    context: *mut c_void,
    read: extern "C" fn(*mut c_void, *const u8, usize, bool, u64),
) {
    if let Some(picture) = &*raw.cast::<Option<Picture>>() {
        picture.with_source(|name, refresh, version| {
            read(context, name.as_ptr(), name.len(), refresh, version);
        });
    }
}
