use super::*;

worker_ffi! {
    /// # Safety
    /// The session and shown target are live. The value is readable and queued is writable.
    unsafe fn exact_worker_native(
        &mut s,
        target: *const Target,
        identity: *const ShownIdentity,
        kind: u32,
        request: u64,
        value: *const u8,
        len: usize,
        queued: *mut bool,
    ) -> bool {
        *queued = false;
        #[cfg(not(exact_host_appkit))]
        let bound = None;
        #[cfg(exact_host_appkit)]
        let (bound, _shown_rev) = {
            let mac = &s.meta.0.lock().unwrap().appkit;
            (mac.bound, mac.visible.as_ref().map(|frame| frame.revision))
        };
        match exact_apple_session::captured_session::native_input(
            *target, kind, request, value, len, bound,
        ) {
            #[cfg(exact_mac_selection)]
            // A shared field editor can detach while a newer scene is being applied.
            Ok(Event::Native {
                target,
                kind: exact_scene::NativeEvent::SelectionChange,
                ..
            } | Event::Native {
                target,
                kind: exact_scene::NativeEvent::RangeReplacement,
                request: 1..,
                ..
            }) if _shown_rev != Some(target.revision) => false,
            Ok(input) => s.queue_input(*target, identity, input, queued),
            Err(error) => {
                s.error = error;
                false
            }
        }
    }
}
