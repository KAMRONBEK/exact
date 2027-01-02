//! `include/exact_library.h` in Rust (LLP 1279 D1). The carrier's tests compare the layouts.
#![no_std]
use core::ffi::c_void;

include!("constants.rs");

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bytes {
    pub data: *const u8,
    pub length: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct View {
    pub handle: u64,
    pub bytes: Bytes,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Batch {
    pub records: Bytes,
    pub views: *const View,
    pub view_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
    pub opening: u64,
    pub context: *mut c_void,
    pub wake: unsafe extern "C" fn(*mut c_void, u64),
}

#[repr(C)]
pub struct Library {
    pub version: u32,
    pub size: u32,
    pub exports: Bytes,
    pub functions: *const *const c_void,
    pub function_count: usize,
    pub open: unsafe extern "C" fn(*const Host) -> *mut c_void,
    pub turn: unsafe extern "C" fn(*mut c_void, *const Batch, *mut Batch) -> i32,
    pub release: unsafe extern "C" fn(*mut c_void),
    pub close: unsafe extern "C" fn(*mut c_void),
    pub drop_view: Option<unsafe extern "C" fn(u64)>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Platform {
    pub java_vm: *mut c_void,
    pub class_loader: *mut c_void,
}

impl Platform {
    /// Every system except Android.
    pub const NONE: Self = Self {
        java_vm: core::ptr::null_mut(),
        class_loader: core::ptr::null_mut(),
    };
}

pub type Entry = unsafe extern "C" fn(*const Platform) -> *const Library;

/// Image workers alone invoke this direct function. Its digest names
/// `(bytes,number,number)->upright-srgb-v1`. An empty view declines the format.
/// Otherwise four little-endian u32s give natural width and height and
/// raster width and height, followed by top-down straight-alpha RGBA.
/// Zero natural width precedes a UTF-8 error in place of the other fields.
pub const IMAGE_DECODER: &str = "decodeImage";
pub const IMAGE_DIGEST: &str = "9a171c4b8dbce1a3fe1b23f3016245356f225da201a168abfff277eda844a703";

/// One argument slot passed by address to a direct function generated from Contract types
/// (LLP 1279 D1). `exact_library.functions` stores `DirectFn` pointers as opaque `const void *`.
#[repr(C)]
#[derive(Clone, Copy)]
pub union DirectArg {
    pub view: View,
    pub bytes: Bytes,
    pub number: f64,
    pub boolean: u8,
}

impl DirectArg {
    pub const ZERO: Self = Self {
        view: View {
            handle: 0,
            bytes: Bytes {
                data: core::ptr::null(),
                length: 0,
            },
        },
    };
}

/// Calling convention of build-generated direct functions (`0` = ok, non-zero = exception).
pub type DirectFn = unsafe extern "C" fn(*const DirectArg, *mut c_void) -> i32;

/// Borrowed host handles lent to a [`MainFn`] callback running on the host's main thread.
/// Every pointer is valid strictly for the duration of that callback.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PlatformHandles {
    pub size: u32,
    pub platform_kind: u32,
    pub java_vm: *mut c_void,
    pub class_loader: *mut c_void,
    pub android_application: *mut c_void,
    pub android_activity: *mut c_void,
    pub ios_window_scene: *mut c_void,
    pub ios_window: *mut c_void,
    pub ios_view_controller: *mut c_void,
    pub macos_window: *mut c_void,
    pub windows_hwnd: *mut c_void,
    pub linux_gtk_window: *mut c_void,
    pub watchos_application: *mut c_void,
    pub watchos_device: *mut c_void,
}

impl PlatformHandles {
    pub const fn empty(kind: u8) -> Self {
        Self {
            size: core::mem::size_of::<Self>() as u32,
            platform_kind: kind as u32,
            java_vm: core::ptr::null_mut(),
            class_loader: core::ptr::null_mut(),
            android_application: core::ptr::null_mut(),
            android_activity: core::ptr::null_mut(),
            ios_window_scene: core::ptr::null_mut(),
            ios_window: core::ptr::null_mut(),
            ios_view_controller: core::ptr::null_mut(),
            macos_window: core::ptr::null_mut(),
            windows_hwnd: core::ptr::null_mut(),
            linux_gtk_window: core::ptr::null_mut(),
            watchos_application: core::ptr::null_mut(),
            watchos_device: core::ptr::null_mut(),
        }
    }
}

/// Callback run on the host's main thread with borrowed handles valid only during the call.
pub type MainFn = unsafe extern "C" fn(*mut c_void, *const PlatformHandles);

/// Destructor run once if an `EXACT_PLATFORM_MAIN` request is cancelled or refused before running.
pub type MainDropFn = unsafe extern "C" fn(*mut c_void);

/// Raw closure payload carried in the view of an `EXACT_PLATFORM_MAIN` work record.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MainClosureRaw {
    pub run: MainFn,
    pub drop_ctx: MainDropFn,
    pub user_data: *mut c_void,
}

// SAFETY: a library's table is constant (LLP 1279 D1).
unsafe impl Sync for Library {}
unsafe impl Send for Library {}

/// Host imports of the plain WebAssembly interface (LLP 1279 D2).
#[cfg(target_arch = "wasm32")]
pub mod wasm {
    #[link(wasm_import_module = "exact")]
    extern "C" {
        pub fn wake(opening: u64);
        pub fn read(handle: u64, from: usize, length: usize, into: *mut u8) -> i32;
    }
}
