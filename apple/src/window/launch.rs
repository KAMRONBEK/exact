use super::{c_void, Viewport};

#[derive(Clone)]
pub struct AppHandle {
    pub(super) product: alloc::sync::Arc<crate::core_product::WindowProduct>,
    #[cfg(exact_host_appkit)]
    pub(super) window_name: Option<String>,
}

/// # Safety
/// The caller owns a live app handle for this call. Clone before handing off to a worker.
pub unsafe fn retain_app(raw: *mut c_void) -> Option<AppHandle> {
    raw.cast::<AppHandle>().as_ref().cloned()
}

// Windows share the app's plan (LLP 1212.000 D1).
pub(super) fn window(
    handle: &AppHandle,
    id: u64,
    primary: bool,
    rooted: bool,
    viewport: Viewport,
    platform: impl crate::core_product::Measurer,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<crate::CoreEngine, String> {
    let mut engine = handle.product.window(id, platform, viewport)?;
    engine.set_rooted(rooted);
    engine.attach_app(handle.product.app.clone(), primary, wake);
    Ok(engine)
}

/// Construct and register one styled window on its engine's owning thread.
pub fn styled_window(
    handle: AppHandle,
    id: u64,
    primary: bool,
    rooted: bool,
    viewport: Viewport,
    platform: Box<dyn exact_engine_api::StyledPlatform>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<crate::CoreEngine, String> {
    #[allow(unused_mut)]
    let mut engine = window(&handle, id, primary, rooted, viewport, platform, wake)?;
    #[cfg(exact_host_appkit)]
    if let Some(name) = handle.window_name {
        engine.set_window_name(name);
    }
    Ok(engine)
}

/// A launch handle shares the app but binds one immutable window name. Each
/// worker can claim its own copy without racing another window's launch.
///
/// # Safety
/// `raw` is a live app handle and `bytes` is readable for `len`. Release
/// the returned handle with `exact_app_destroy` after creating the session.
#[cfg(exact_host_appkit)]
#[no_mangle]
pub unsafe extern "C" fn exact_app_for_window(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> *mut c_void {
    let (Some(mut handle), Ok(name)) = (retain_app(raw), super::read(bytes, len)) else {
        return core::ptr::null_mut();
    };
    handle.window_name = Some(name.to_owned());
    Box::into_raw(Box::new(handle)).cast()
}

#[cfg(exact_host_appkit)]
#[repr(C)]
pub struct ExactWindowCandidate {
    id: u64,
    opening: *const core::ffi::c_char,
}

/// # Safety
/// Supply a live app, readable URL bytes and front-to-back candidates. Each
/// non-null opening URL is a C string valid for this call. On success write
/// the chosen session or zero for a new window to `recipient`.
#[cfg(exact_host_appkit)]
#[no_mangle]
pub unsafe extern "C" fn exact_app_protocol_window(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
    candidates: *const ExactWindowCandidate,
    count: usize,
    recipient: *mut u64,
) -> bool {
    let (Some(handle), Ok(url), Some(out)) = (
        raw.cast::<AppHandle>().as_ref(),
        super::read(bytes, len),
        recipient.as_mut(),
    ) else {
        return false;
    };
    let rows = if count == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(candidates, count)
    };
    let windows = rows.iter().map(|row| {
        let start = (!row.opening.is_null())
            .then(|| core::ffi::CStr::from_ptr(row.opening).to_str().ok())
            .flatten();
        (row.id, start)
    });
    let Ok(id) = handle.product.app.inbound_window(url, windows) else {
        return false;
    };
    *out = id.unwrap_or(0);
    true
}
