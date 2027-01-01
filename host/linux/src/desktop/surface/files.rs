use super::{release, signal, FileError, Inbox};
use std::{ffi::c_void, sync::Arc};

#[repr(C)]
pub(super) struct Host {
    pub(super) context: *mut c_void,
    signal: extern "C" fn(*mut c_void),
    pub(super) open_file: extern "C" fn(*mut c_void, *const u8, usize) -> *mut c_void,
    pub(super) release: extern "C" fn(*mut c_void),
}

impl Host {
    pub(super) fn new(inbox: Arc<Inbox>) -> Self {
        Self {
            context: Arc::into_raw(inbox).cast_mut().cast(),
            signal,
            open_file,
            release,
        }
    }
}

extern "C" fn open_file(context: *mut c_void, name: *const u8, len: usize) -> *mut c_void {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::ptr;
    if len == 0 || name.is_null() {
        return ptr::null_mut();
    }
    let read = || {
        // SAFETY: The verified library borrows the name and the live inbox for this call.
        let (inbox, bytes) = unsafe {
            (
                &*context.cast::<Inbox>(),
                std::slice::from_raw_parts(name, len),
            )
        };
        let name = std::str::from_utf8(bytes).map_err(|_| FileError::Unavailable)?;
        let open = inbox.open_file.as_ref().ok_or(FileError::Denied);
        let file = open.and_then(|open| open(name));
        #[cfg(feature = "test-receipts")]
        inbox.asked_file(file.as_ref().err());
        file
    };
    match catch_unwind(AssertUnwindSafe(read)) {
        Ok(Ok(file)) => {
            #[cfg(windows)]
            let handle = std::os::windows::io::IntoRawHandle::into_raw_handle(file);
            #[cfg(not(windows))]
            let handle = Box::into_raw(Box::new(file)).cast();
            handle
        }
        Ok(Err(FileError::Denied)) => std::ptr::without_provenance_mut(usize::MAX),
        _ => ptr::null_mut(),
    }
}
