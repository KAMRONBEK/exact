//! The C interface of an app's surface library, as `game/surface/linux/src/ffi.rs` defines it.
use super::Inbox;
use crate::keymap::Value;
#[cfg(not(windows))]
use std::ffi::{c_char, c_int, CStr, CString};
use std::{ffi::c_void, path::Path, ptr, sync::Arc};

type Handle = *mut c_void;

#[cfg(windows)]
use files::Host;
#[cfg(not(windows))]
#[repr(C)]
struct Host {
    context: *mut c_void,
    signal: extern "C" fn(*mut c_void),
    release: extern "C" fn(*mut c_void),
}

// The C library of the system has these, so an app that links its own modules needs no crate more.
#[cfg(not(windows))]
unsafe extern "C" {
    fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}
#[cfg(not(windows))]
const RTLD_NOW: c_int = 2;

/// What `dlopen` or `dlsym` found, or why it found nothing.
#[cfg(not(windows))]
fn found(address: *mut c_void) -> Result<*mut c_void, String> {
    if !address.is_null() {
        return Ok(address);
    }
    // SAFETY: The text stays until this thread's next call of these functions.
    let reason = unsafe { dlerror().as_ref().map(|text| CStr::from_ptr(text)) };
    Err(reason.map_or("the system gave no reason".into(), |text| {
        text.to_string_lossy().into_owned()
    }))
}

macro_rules! library {
    ($($name:ident = $symbol:tt($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// The library stays loaded because threads the app started can still run its code.
        struct Library {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Library {
            #[cfg(windows)]
            fn open(file: &Path) -> Result<Self, String> {
                use std::{ffi::c_char, io::Error, os::windows::ffi::OsStrExt};
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn LoadLibraryExW(file: *const u16, reserved: Handle, flags: u32) -> Handle;
                    fn GetProcAddress(library: Handle, name: *const c_char) -> Handle;
                }
                const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
                let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
                let found = |p: Handle| (!p.is_null()).then_some(p).ok_or_else(|| Error::last_os_error().to_string());
                // SAFETY: The program verified the DLL against the digest of its own build.
                // Only system DLLs can supply its dependencies.
                unsafe {
                    let library = found(LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32))?;
                    Ok(Self {
                        $($name: std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(
                            found(GetProcAddress(library, $symbol.as_ptr()))?,
                        ),)*
                    })
                }
            }

            #[cfg(not(windows))]
            fn open(file: &Path) -> Result<Self, String> {
                let path = CString::new(file.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
                // SAFETY: The digest in the package says that the app's own build wrote this
                // file, which exports these functions with these types.
                unsafe {
                    let library = found(dlopen(path.as_ptr(), RTLD_NOW))?;
                    Ok(Self {
                        $($name: std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(
                            found(dlsym(library, $symbol.as_ptr()))?,
                        ),)*
                    })
                }
            }
        }
    };
}
#[cfg(windows)]
const OPEN: &std::ffi::CStr = c"exact_windows_surface_open_v2";
#[cfg(not(windows))]
const OPEN: &CStr = c"exact_linux_surface_open_v1";

library! {
    open = OPEN(*const u8, usize, Host) -> Handle;
    pass = c"exact_linux_surface_pass_v1"(Handle, u64, u8, *const u8, usize);
    key = c"exact_linux_surface_key_v1"(Handle, u64, bool, u8, *const u8, usize, *const u8, usize);
    point = c"exact_linux_surface_point_v1"(Handle, u64, u8, u8, u8, u8, u8, f32, f32, f32, f32);
    state = c"exact_linux_surface_state_v1"(Handle, u64, u8);
    frame = c"exact_linux_surface_frame_v1"(Handle, u32, u32, f32, u64, u64, *mut *const u8) -> u64;
    take = c"exact_linux_surface_take_v1"(Handle, u8, *mut *const u8, *mut usize) -> bool;
    close = c"exact_linux_surface_close_v1"(Handle);
}

/// What the library passes on, each with its number there.
#[derive(Clone, Copy)]
pub(super) enum Text {
    Args = 0,
    Message = 1,
    Draft = 2,
    Commit = 3,
    Marked = 4,
    /// The folder for the save of a game.
    Folder = 5,
    /// The place in a game that the next model goes to.
    #[cfg(feature = "surface-models")]
    Place = 6,
    /// A converted model, with the number of its request in place of the time.
    #[cfg(feature = "surface-models")]
    Model = 7,
    /// Empties the place, with the same number.
    #[cfg(feature = "surface-models")]
    NoModel = 8,
}
#[derive(Clone, Copy)]
pub(super) enum Told {
    Message = 0,
    Record = 1,
    Description = 2,
    Error = 3,
    Caret = 4,
    #[cfg(feature = "test-receipts")]
    Report = 5,
    #[cfg(feature = "surface-models")]
    Model = 6,
}

/// When to ask for the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Again {
    Rest,
    Frame,
    At(u64),
}

/// A key, whose flags are those of [`Point`]. A release needs no `key`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub code: &'static str,
    pub key: Value,
    pub flags: u8,
    pub down: bool,
}
impl Key {
    pub fn up(code: &'static str, flags: u8) -> Self {
        let (key, down) = (Value::Name(""), false);
        Self {
            code,
            key,
            flags,
            down,
        }
    }
}

/// A pointer (0), a turn of the wheel (1) or a pinch (2), in the numbers of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub kind: u8,
    pub phase: u8,
    pub contact: u8,
    pub button: u8,
    pub flags: u8,
    pub at: [f32; 2],
    pub delta: [f32; 2],
}

extern "C" fn signal(context: *mut c_void) {
    // SAFETY: `Session::open` made the context, and the library has not released it.
    unsafe { &*context.cast::<Inbox>() }.wake();
}

extern "C" fn release(context: *mut c_void) {
    // SAFETY: `Session::open` made it with `Arc::into_raw`. The library releases it once.
    drop(unsafe { Arc::from_raw(context.cast::<Inbox>()) });
}

#[cfg(windows)]
use super::FileError;
#[cfg(windows)]
#[path = "files.rs"]
mod files;

/// An open surface. The thread that opened it makes every call.
pub(super) struct Session {
    library: Library,
    handle: Handle,
}
// SAFETY, for each call below: `handle` is open until the drop, and it is not `Send`, so this is
// the thread that opened it. The library reads what a call lends only during that call.
impl Session {
    pub fn open(file: &Path, name: &str, inbox: Arc<Inbox>) -> Result<Self, String> {
        let library = Library::open(file)?;
        #[cfg(windows)]
        let host = Host::new(inbox);
        #[cfg(not(windows))]
        let host = Host {
            context: Arc::into_raw(inbox).cast_mut().cast(),
            signal,
            release,
        };
        let handle = unsafe { (library.open)(name.as_ptr(), name.len(), host) };
        Ok(Self { library, handle })
    }
    pub fn pass(&mut self, at: u64, kind: Text, bytes: &[u8]) {
        let (ptr, len) = (bytes.as_ptr(), bytes.len());
        unsafe { (self.library.pass)(self.handle, at, kind as u8, ptr, len) }
    }
    pub fn key(&mut self, at: u64, key: Key) {
        let (code, mut buffer) = (key.code, [0; 4]);
        let value = key.key.text(&mut buffer);
        let pass = self.library.key;
        unsafe {
            pass(
                self.handle,
                at,
                key.down,
                key.flags,
                code.as_ptr(),
                code.len(),
                value.as_ptr(),
                value.len(),
            )
        }
    }
    pub fn point(&mut self, at: u64, p: Point) {
        let ([x, y], [dx, dy]) = (p.at, p.delta);
        let point = self.library.point;
        unsafe {
            point(
                self.handle,
                at,
                p.kind,
                p.phase,
                p.contact,
                p.button,
                p.flags,
                x,
                y,
                dx,
                dy,
            )
        }
    }
    pub fn focus(&mut self, at: u64, focused: bool) {
        unsafe { (self.library.state)(self.handle, at, focused.into()) }
    }
    pub fn show(&mut self, at: u64, shown: bool) {
        unsafe { (self.library.state)(self.handle, at, 2 + u8::from(shown)) }
    }
    /// The rows of a new picture in RGBA8, or none while the last one stays.
    pub fn frame(
        &mut self,
        [width, height]: [u32; 2],
        scale: f32,
        at: u64,
        period: u64,
    ) -> (Option<&[u8]>, Again) {
        let mut rgba = ptr::null();
        let frame = self.library.frame;
        let next = unsafe { frame(self.handle, width, height, scale, at, period, &mut rgba) };
        let again = match next {
            0 => Again::Rest,
            1 => Again::Frame,
            at => Again::At(at),
        };
        let len = width as usize * height as usize * 4;
        let picture = (!rgba.is_null()).then(|| unsafe { std::slice::from_raw_parts(rgba, len) });
        (picture, again)
    }
    #[cfg(feature = "test-receipts")]
    pub fn report(&mut self, file: Option<&str>) -> super::Report {
        super::Report::read(&self.take(Told::Report).unwrap_or_default(), file)
    }
    pub fn take(&mut self, told: Told) -> Option<String> {
        let (mut ptr, mut len) = (ptr::null(), 0);
        let found = unsafe { (self.library.take)(self.handle, told as u8, &mut ptr, &mut len) };
        found.then(|| {
            let text = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf8_lossy(text).into_owned()
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.library.close)(self.handle) }
    }
}
