//! Native host handles lent on the host's main thread (LLP 1279 step 5c).
//!
//! [`main_thread`] runs a closure on the host's UI/main thread and lends a [`Platform<'_>`]
//! whose handle getters return [`Handle<'_>`] values bound strictly to the closure's lifetime.
//!
//! ```compile_fail
//! use exact_app::platform;
//!
//! async fn cannot_escape() {
//!     let _leaked = platform::main_thread(|p| p.ios_window()).await;
//! }
//! ```

use crate::{abi, Error};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// Which host owns the borrowed handles in [`Platform`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind {
    Hostless,
    Ios,
    Macos,
    Android,
    Windows,
    Linux,
    Web,
    Watchos,
}

impl PlatformKind {
    pub(crate) fn from_raw(raw: u32) -> Self {
        match raw as u8 {
            abi::platform_kind::IOS => Self::Ios,
            abi::platform_kind::MACOS => Self::Macos,
            abi::platform_kind::ANDROID => Self::Android,
            abi::platform_kind::WINDOWS => Self::Windows,
            abi::platform_kind::LINUX => Self::Linux,
            abi::platform_kind::WEB => Self::Web,
            abi::platform_kind::WATCHOS => Self::Watchos,
            _ => Self::Hostless,
        }
    }
}

/// One borrowed native platform handle valid only while its [`main_thread`] closure runs.
///
/// The lifetime `'a` is invariant with the closure's stack frame and `Handle` is `!Send + !Sync`,
/// preventing handles from escaping the closure or crossing threads.
#[derive(Debug)]
pub struct Handle<'a> {
    ptr: NonNull<c_void>,
    _life: PhantomData<&'a ()>,
    _not_send: PhantomData<*mut ()>,
}

impl<'a> Handle<'a> {
    fn from_ptr(ptr: *mut c_void) -> Option<Self> {
        NonNull::new(ptr).map(|ptr| Self {
            ptr,
            _life: PhantomData,
            _not_send: PhantomData,
        })
    }

    /// Raw pointer to the borrowed native object (unretained on Apple, JNI `jobject` / `JavaVM *`
    /// on Android, `HWND` on Windows, `GtkWindow *` on Linux).
    #[inline]
    pub fn as_ptr(&self) -> *mut c_void {
        self.ptr.as_ptr()
    }

    /// Non-null raw pointer to the borrowed native object.
    #[inline]
    pub fn as_non_null(&self) -> NonNull<c_void> {
        self.ptr
    }

    /// Integer representation (convenient for Win32 `HWND(handle.as_isize() as _)`).
    #[inline]
    pub fn as_isize(&self) -> isize {
        self.ptr.as_ptr() as isize
    }
}

/// Borrowed handles for the current native host, valid strictly inside [`main_thread`].
pub struct Platform<'a> {
    raw: &'a abi::PlatformHandles,
    _not_send: PhantomData<*mut ()>,
}

impl<'a> Platform<'a> {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn from_raw(raw: &'a abi::PlatformHandles) -> Self {
        Self {
            raw,
            _not_send: PhantomData,
        }
    }

    /// Identifies the host platform running this closure.
    #[inline]
    pub fn kind(&self) -> PlatformKind {
        PlatformKind::from_raw(self.raw.platform_kind)
    }

    /// Android `JavaVM *` (null on other hosts).
    #[inline]
    pub fn java_vm(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.java_vm)
    }

    /// Android application `ClassLoader` `jobject` (null on other hosts).
    #[inline]
    pub fn class_loader(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.class_loader)
    }

    /// Android `android.app.Application` `jobject` (null on other hosts).
    #[inline]
    pub fn android_application(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.android_application)
    }

    /// Current Android `android.app.Activity` `jobject`, or `None` when headless / no Activity.
    #[inline]
    pub fn android_activity(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.android_activity)
    }

    /// iOS `UIWindowScene *` showing the screen (null on other hosts or when absent).
    #[inline]
    pub fn ios_window_scene(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.ios_window_scene)
    }

    /// iOS `UIWindow *` showing the screen (null on other hosts or when absent).
    #[inline]
    pub fn ios_window(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.ios_window)
    }

    /// iOS `UIViewController *` presenting the screen (null on other hosts or when absent).
    #[inline]
    pub fn ios_view_controller(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.ios_view_controller)
    }

    /// macOS `NSWindow *` showing the screen (null on other hosts or when absent).
    #[inline]
    pub fn macos_window(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.macos_window)
    }

    /// The watch app's shared `WKApplication`.
    #[inline]
    pub fn watchos_application(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.watchos_application)
    }

    /// The current `WKInterfaceDevice` on watchOS.
    #[inline]
    pub fn watchos_device(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.watchos_device)
    }

    /// Windows `HWND` showing the screen (null on other hosts or when absent).
    #[inline]
    pub fn windows_hwnd(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.windows_hwnd)
    }

    /// Linux `GtkWindow *` showing the screen (null on other hosts or when absent).
    #[inline]
    pub fn linux_gtk_window(&self) -> Option<Handle<'a>> {
        Handle::from_ptr(self.raw.linux_gtk_window)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use crate::runtime;
    use std::any::Any;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };

    struct MainJob<F, R> {
        func: Option<F>,
        cancelled: Arc<AtomicBool>,
        out: Arc<Mutex<Option<Result<R, Error>>>>,
    }

    struct CancelOnDrop {
        cancelled: Arc<AtomicBool>,
        armed: bool,
    }

    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            if self.armed {
                self.cancelled.store(true, Ordering::Release);
            }
        }
    }

    fn panic_message(payload: &(dyn Any + Send)) -> String {
        payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "main_thread closure panicked".into())
    }

    unsafe extern "C" fn run_trampoline<R, F>(
        user_data: *mut c_void,
        handles: *const abi::PlatformHandles,
    ) where
        F: for<'a> FnOnce(&Platform<'a>) -> R + Send + 'static,
        R: Send + 'static,
    {
        // SAFETY: `user_data` came from `Box::into_raw(Box::new(MainJob))` and the carrier
        // guarantees either `run_trampoline` or `drop_trampoline` runs exactly once.
        let mut job = unsafe { Box::from_raw(user_data.cast::<MainJob<F, R>>()) };
        if job.cancelled.swap(true, Ordering::AcqRel) {
            // The awaiting future was dropped before the main thread started this closure.
            return;
        }
        let res = if handles.is_null() {
            Err(Error::code(
                "E_UNSUPPORTED",
                "host provided null platform handles",
            ))
        } else if let Some(func) = job.func.take() {
            // SAFETY: `handles` is valid for the synchronous duration of this callback.
            let raw = unsafe { &*handles };
            let platform = Platform::from_raw(raw);
            catch_unwind(AssertUnwindSafe(|| func(&platform)))
                .map_err(|p| Error::code("E_PANIC", panic_message(&*p)))
        } else {
            Err(Error::code("E_INTERNAL", "main_thread closure already ran"))
        };
        *job.out.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
    }

    unsafe extern "C" fn drop_trampoline<R, F>(user_data: *mut c_void)
    where
        F: for<'a> FnOnce(&Platform<'a>) -> R + Send + 'static,
        R: Send + 'static,
    {
        // SAFETY: `user_data` came from `Box::into_raw` and `run_trampoline` was never called.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            drop(Box::from_raw(user_data.cast::<MainJob<F, R>>()));
        }));
    }

    /// Runs `f` on the host's main thread, lending borrowed platform handles strictly for the
    /// duration of `f`, and awaits its return value.
    pub async fn main_thread<R, F>(f: F) -> Result<R, Error>
    where
        F: for<'a> FnOnce(&Platform<'a>) -> R + Send + 'static,
        R: Send + 'static,
    {
        let out: Arc<Mutex<Option<Result<R, Error>>>> = Arc::new(Mutex::new(None));
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = Box::new(MainJob {
            func: Some(f),
            cancelled: cancelled.clone(),
            out: out.clone(),
        });
        let raw = abi::MainClosureRaw {
            run: run_trampoline::<R, F>,
            drop_ctx: drop_trampoline::<R, F>,
            user_data: Box::into_raw(job).cast(),
        };
        let mut cancel_guard = CancelOnDrop {
            cancelled,
            armed: true,
        };
        let fut = runtime::current(|rt| rt.platform_main(raw));
        fut.await?;
        cancel_guard.armed = false;
        let taken = out.lock().unwrap_or_else(|e| e.into_inner()).take();
        taken.unwrap_or_else(|| {
            Err(Error::code(
                "E_CANCELLED",
                "main_thread closure did not complete",
            ))
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::main_thread;

/// Refused on WebAssembly: a browser page has no native UI handles.
#[cfg(target_arch = "wasm32")]
pub async fn main_thread<R, F>(_f: F) -> Result<R, Error>
where
    F: for<'a> FnOnce(&Platform<'a>) -> R + Send + 'static,
    R: Send + 'static,
{
    Err(Error::code(
        "E_UNSUPPORTED",
        "A web page has no native window, activity, or view controller handles; use browser APIs or device packages instead.",
    ))
}
