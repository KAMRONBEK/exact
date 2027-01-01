//! The main actor supplies one weak destination per measuring session.
use alloc::boxed::Box;
use core::ffi::c_void;
use exact_core::{layout_seam::NativeDestination, SlotId};

// A new mount can measure before the previous occupant of its slot retires.
fn key(id: SlotId) -> u64 {
    (u64::from(id.generation) << 32) | u64::from(id.slot)
}

#[repr(C)]
pub struct Host {
    pub owner: *mut c_void,
    pub fit: unsafe extern "C" fn(
        *mut c_void,
        u64,
        *const u8,
        usize,
        *const u8,
        usize,
        f32,
        &mut f32,
    ) -> f32,
    pub changed: unsafe extern "C" fn(*mut c_void, u64) -> bool,
    pub retire: unsafe extern "C" fn(*mut c_void, u64),
    pub release: unsafe extern "C" fn(*mut c_void),
}

struct Binding(Host);

impl Drop for Binding {
    fn drop(&mut self) {
        // SAFETY: update takes exactly one retain from the host.
        unsafe { (self.0.release)(self.0.owner) }
    }
}

impl NativeDestination for Binding {
    fn measure(
        &self,
        slot: SlotId,
        tag: &str,
        props: &str,
        width: f32,
    ) -> Option<(f32, Option<f32>)> {
        let mut baseline = -1.;
        // SAFETY: The host and the slices live through this synchronous call.
        let height = unsafe {
            (self.0.fit)(
                self.0.owner,
                key(slot),
                tag.as_ptr(),
                tag.len(),
                props.as_ptr(),
                props.len(),
                width,
                &mut baseline,
            )
        };
        (height > 0.).then_some((height, (baseline >= 0.).then_some(baseline)))
    }

    fn changed(&self, slot: SlotId) -> bool {
        // SAFETY: Only direct sessions call back, on the same main actor.
        unsafe { (self.0.changed)(self.0.owner, key(slot)) }
    }

    fn retire(&self, slot: SlotId) {
        // SAFETY: As for changed, the host owns this callback for the session.
        unsafe { (self.0.retire)(self.0.owner, key(slot)) }
    }
}

/// # Safety
/// A non-null pointer transfers a retained owner and its callbacks. A null
/// pointer requests layout with the destination already installed. The
/// callbacks must remain valid until release, including on a failed bind.
pub unsafe fn update(engine: Option<&mut crate::CoreEngine>, host: *const Host) -> bool {
    let host = (!host.is_null()).then(|| Binding(host.read()));
    let Some(engine) = engine else { return false };
    if let Some(host) = host {
        engine.bind_native_destination(Box::new(host));
    }
    engine.fonts_changed(exact_core_layout::refresh_native_views)
}

/// # Safety
/// The caller owns a live direct session and meets the contract of [update].
#[no_mangle]
pub unsafe extern "C" fn exact_session_native_destination(
    raw: *mut c_void,
    host: *const Host,
) -> bool {
    let session = &mut *raw.cast::<crate::Session>();
    update(session.engine().ok().map(|s| &mut s.engine), host)
}
