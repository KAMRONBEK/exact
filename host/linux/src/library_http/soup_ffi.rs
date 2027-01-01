//! Dynamic `dlopen`/`dlsym` bindings for GLib, GObject, GIO, and `libsoup-3.0` (cached once per
//! process via `OnceLock`) (LLP 1279, step 2, step 5b, and step 5d B.21).

use exact_service_http::NetErrorKind;
use std::{
    ffi::{c_char, c_int, c_ulong, c_void, CStr},
    ptr,
    sync::OnceLock,
};

pub(super) const RTLD_NOW: c_int = 2;
pub(super) const G_PRIORITY_DEFAULT: c_int = 0;
pub(super) const G_IO_ERROR_CANCELLED: c_int = 19;
pub(super) const G_IO_ERROR_WOULD_BLOCK: c_int = 27;
pub(super) const SOUP_MESSAGE_NO_REDIRECT: u32 = 1 << 1;
pub(super) const SOUP_MESSAGE_NEW_CONNECTION: u32 = 1 << 2;
pub(super) const SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE: u32 = 1 << 4;

#[repr(C)]
pub(super) struct GError {
    pub domain: u32,
    pub code: c_int,
    pub message: *const c_char,
}

#[repr(C)]
pub(super) struct GTypeInterface {
    pub g_type: usize,
    pub g_instance_type: usize,
}

#[repr(C)]
pub(super) struct GPollableInputStreamInterface {
    pub g_iface: GTypeInterface,
    pub can_poll: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    pub is_readable: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    pub create_source: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void>,
    pub read_nonblocking:
        Option<unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut *mut GError) -> isize>,
}

#[repr(C)]
pub(super) struct GInterfaceInfo {
    pub interface_init: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    pub interface_finalize: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    pub interface_data: *mut c_void,
}

#[repr(C)]
pub(super) struct GTypeQuery {
    pub type_id: usize,
    pub type_name: *const c_char,
    pub class_size: u32,
    pub instance_size: u32,
}

pub(super) const GSOURCE_ALLOC_BYTES: u32 = 256;
pub(super) const GSOURCE_TAIL_OFF: usize = 240;

#[repr(C)]
pub(super) struct GSourceFuncs {
    prepare: Option<unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int>,
    check: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    dispatch: Option<unsafe extern "C" fn(*mut c_void, Option<GSourceFunc>, *mut c_void) -> c_int>,
    finalize: Option<unsafe extern "C" fn(*mut c_void)>,
    closure_callback: Option<GSourceFunc>,
    closure_marshal: *mut c_void,
}

unsafe impl Sync for GSourceFuncs {}

impl GSourceFuncs {
    pub(super) const fn with_finalize(finalize: unsafe extern "C" fn(*mut c_void)) -> Self {
        Self {
            prepare: None,
            check: None,
            dispatch: Some(dispatch_ready_source),
            finalize: Some(finalize),
            closure_callback: Some(noop_closure_cb),
            closure_marshal: ptr::null_mut(),
        }
    }
}

pub(super) type GSourceFunc = unsafe extern "C" fn(*mut c_void) -> c_int;
pub(super) type GDestroyNotify = unsafe extern "C" fn(*mut c_void);
/// Exact two-argument `GClosureNotify` signature required by `g_signal_connect_data`.
pub(super) type GClosureNotify = unsafe extern "C" fn(*mut c_void, *mut c_void);
pub(super) type GAsyncReadyCallback = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
pub(super) type SoupHeadersForeach =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void);

unsafe extern "C" fn dispatch_ready_source(
    _source: *mut c_void,
    callback: Option<GSourceFunc>,
    user_data: *mut c_void,
) -> c_int {
    match callback {
        Some(cb) => unsafe { cb(user_data) },
        None => 0,
    }
}

unsafe extern "C" fn noop_closure_cb(_data: *mut c_void) -> c_int {
    1
}

static READY_SOURCE_FUNCS: GSourceFuncs = GSourceFuncs {
    prepare: None,
    check: None,
    dispatch: Some(dispatch_ready_source),
    finalize: None,
    closure_callback: Some(noop_closure_cb),
    closure_marshal: ptr::null_mut(),
};

unsafe extern "C" {
    fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn sigemptyset(set: *mut [u64; 16]) -> c_int;
    fn sigaddset(set: *mut [u64; 16], signum: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const [u64; 16], oldset: *mut [u64; 16]) -> c_int;
    #[cfg(all(test, feature = "http-tls"))]
    fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    #[cfg(all(test, feature = "http-tls"))]
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

macro_rules! define_soup_api {
    ($glib:ident, $gobj:ident, $gio:ident, $soup:ident; $( $(#[$meta:meta])* $lib:ident : $name:ident : $ty:ty ),* $(,)?) => {
        /// Dynamic function table resolved from GLib, GObject, GIO, and libsoup 3.
        #[derive(Clone, Copy)]
        pub(super) struct SoupApi {
            $( $(#[$meta])* pub $name: $ty, )*
        }

        impl SoupApi {
            pub(super) fn load() -> Result<Self, String> {
                CACHED_API.get_or_init(Self::load_uncached).clone()
            }

            fn load_uncached() -> Result<Self, String> {
                let $glib = open_so(c"libglib-2.0.so.0")?;
                let $gobj = open_so(c"libgobject-2.0.so.0")?;
                let $gio = open_so(c"libgio-2.0.so.0")?;
                let $soup = open_so(c"libsoup-3.0.so.0")?;
                unsafe {
                    Ok(Self {
                        $(
                            $(#[$meta])*
                            $name: load_sym($lib, concat!(stringify!($name), "\0"))?,
                        )*
                    })
                }
            }
        }
    };
}

define_soup_api! {
    glib, gobj, gio, soup;
    glib: g_main_context_new: unsafe extern "C" fn() -> *mut c_void,
    glib: g_main_context_unref: unsafe extern "C" fn(*mut c_void),
    glib: g_main_context_push_thread_default: unsafe extern "C" fn(*mut c_void),
    glib: g_main_context_pop_thread_default: unsafe extern "C" fn(*mut c_void),
    glib: g_main_context_iteration: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    glib: g_main_loop_new: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    glib: g_main_loop_run: unsafe extern "C" fn(*mut c_void),
    glib: g_main_loop_quit: unsafe extern "C" fn(*mut c_void),
    glib: g_main_loop_unref: unsafe extern "C" fn(*mut c_void),
    glib: g_source_new: unsafe extern "C" fn(*const GSourceFuncs, u32) -> *mut c_void,
    glib: g_source_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    glib: g_get_monotonic_time: unsafe extern "C" fn() -> i64,
    glib: g_source_set_ready_time: unsafe extern "C" fn(*mut c_void, i64),
    glib: g_source_set_callback: unsafe extern "C" fn(*mut c_void, Option<GSourceFunc>, *mut c_void, Option<GDestroyNotify>),
    glib: g_source_attach: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32,
    glib: g_source_destroy: unsafe extern "C" fn(*mut c_void),
    glib: g_source_unref: unsafe extern "C" fn(*mut c_void),
    glib: g_bytes_new_with_free_func: unsafe extern "C" fn(*const c_void, usize, Option<GDestroyNotify>, *mut c_void) -> *mut c_void,
    glib: g_bytes_unref: unsafe extern "C" fn(*mut c_void),
    glib: g_set_error_literal: unsafe extern "C" fn(*mut *mut GError, u32, c_int, *const c_char),
    glib: g_error_free: unsafe extern "C" fn(*mut GError),
    glib: g_quark_to_string: unsafe extern "C" fn(u32) -> *const c_char,
    gobj: g_object_get_type: unsafe extern "C" fn() -> usize,
    gobj: g_object_new: unsafe extern "C" fn(usize, *const c_char, ...) -> *mut c_void,
    gobj: g_object_set_data_full: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, Option<GDestroyNotify>),
    gobj: g_object_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    gobj: g_object_unref: unsafe extern "C" fn(*mut c_void),
    gobj: g_type_query: unsafe extern "C" fn(usize, *mut GTypeQuery),
    gobj: g_type_register_static_simple: unsafe extern "C" fn(usize, *const c_char, u32, Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>, u32, Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>, u32) -> usize,
    gobj: g_type_add_interface_static: unsafe extern "C" fn(usize, usize, *const GInterfaceInfo),
    gobj: g_type_check_instance_is_a: unsafe extern "C" fn(*mut c_void, usize) -> c_int,
    gobj: g_signal_connect_data: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, *mut c_void, Option<GClosureNotify>, u32) -> c_ulong,
    gobj: g_signal_handler_disconnect: unsafe extern "C" fn(*mut c_void, c_ulong),
    gio: g_io_error_quark: unsafe extern "C" fn() -> u32,
    gio: g_cancellable_new: unsafe extern "C" fn() -> *mut c_void,
    gio: g_cancellable_cancel: unsafe extern "C" fn(*mut c_void),
    gio: g_cancellable_is_cancelled: unsafe extern "C" fn(*mut c_void) -> c_int,
    gio: g_cancellable_set_error_if_cancelled: unsafe extern "C" fn(*mut c_void, *mut *mut GError) -> c_int,
    gio: g_task_get_cancellable: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    gio: g_task_set_check_cancellable: unsafe extern "C" fn(*mut c_void, c_int),
    gio: g_input_stream_get_type: unsafe extern "C" fn() -> usize,
    gio: g_pollable_input_stream_get_type: unsafe extern "C" fn() -> usize,
    gio: g_pollable_input_stream_can_poll: unsafe extern "C" fn(*mut c_void) -> c_int,
    gio: g_pollable_input_stream_create_source: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    gio: g_pollable_input_stream_read_nonblocking: unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_void, *mut *mut GError) -> isize,
    gio: g_pollable_source_new_full: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void,
    gio: g_input_stream_read_async: unsafe extern "C" fn(*mut c_void, *mut c_void, usize, c_int, *mut c_void, Option<GAsyncReadyCallback>, *mut c_void),
    gio: g_input_stream_read_finish: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut GError) -> isize,
    #[cfg(test)]
    gio: g_input_stream_read: unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_void, *mut *mut GError) -> isize,
    #[cfg(test)]
    gio: g_unix_input_stream_new: unsafe extern "C" fn(c_int, c_int) -> *mut c_void,
    gio: g_tls_file_database_new: unsafe extern "C" fn(*const c_char, *mut *mut GError) -> *mut c_void,
    soup: soup_session_new_with_options: unsafe extern "C" fn(*const c_char, ...) -> *mut c_void,
    soup: soup_session_abort: unsafe extern "C" fn(*mut c_void),
    soup: soup_session_remove_feature_by_type: unsafe extern "C" fn(*mut c_void, usize),
    soup: soup_session_set_tls_database: unsafe extern "C" fn(*mut c_void, *mut c_void),
    soup: soup_auth_manager_get_type: unsafe extern "C" fn() -> usize,
    soup: soup_session_send_async: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void, Option<GAsyncReadyCallback>, *mut c_void),
    soup: soup_session_send_finish: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut GError) -> *mut c_void,
    #[cfg(test)]
    soup: soup_session_send: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut *mut GError) -> *mut c_void,
    soup: soup_message_new: unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void,
    soup: soup_message_add_flags: unsafe extern "C" fn(*mut c_void, u32),
    soup: soup_message_get_status: unsafe extern "C" fn(*mut c_void) -> u32,
    soup: soup_message_get_request_headers: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    soup: soup_message_get_response_headers: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    soup: soup_message_headers_append: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char),
    soup: soup_message_headers_foreach: unsafe extern "C" fn(*mut c_void, SoupHeadersForeach, *mut c_void),
    soup: soup_message_set_request_body: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, isize),
    soup: soup_message_set_request_body_from_bytes: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void),
}

// SAFETY: Function pointers from shared libraries are immutable and safe across threads.
unsafe impl Send for SoupApi {}
unsafe impl Sync for SoupApi {}

fn last_dlerror() -> String {
    unsafe { dlerror().as_ref().map(|p| CStr::from_ptr(p)) }.map_or_else(
        || "unknown dynamic linker error".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    )
}

fn open_so(name: &CStr) -> Result<*mut c_void, String> {
    let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
    if handle.is_null() {
        return Err(format!(
            "cannot load {} ({}); install libsoup-3.0-0",
            name.to_string_lossy(),
            last_dlerror()
        ));
    }
    Ok(handle)
}

unsafe fn load_sym<T: Copy>(handle: *mut c_void, name_nul: &str) -> Result<T, String> {
    let ptr = unsafe { dlsym(handle, name_nul.as_ptr().cast()) };
    if ptr.is_null() {
        return Err(format!(
            "missing symbol {}: {}",
            name_nul.trim_end_matches('\0'),
            last_dlerror()
        ));
    }
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

static CACHED_API: OnceLock<Result<SoupApi, String>> = OnceLock::new();

/// Blocks `SIGPIPE` on the dedicated `exact-soup-http` worker thread (P12: no process-wide
/// signal handler mutation).
pub(super) fn block_sigpipe_on_current_thread() {
    const SIG_BLOCK: c_int = 0;
    const SIGPIPE: c_int = 13;
    let mut set = [0u64; 16];
    unsafe {
        let _ = sigemptyset(&mut set);
        let _ = sigaddset(&mut set, SIGPIPE);
        let _ = pthread_sigmask(SIG_BLOCK, &set, ptr::null_mut());
    }
}

#[cfg(all(test, feature = "http-tls"))]
pub(super) fn create_nonblocking_pipe(
    size: c_int,
) -> std::io::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    const O_NONBLOCK: c_int = 0x800;
    const O_CLOEXEC: c_int = 0x80000;
    const F_SETPIPE_SZ: c_int = 1031;
    let mut fds = [-1 as c_int; 2];
    if unsafe { pipe2(fds.as_mut_ptr(), O_NONBLOCK | O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let reader = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    let writer = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    let _ = unsafe { fcntl(fds[1], F_SETPIPE_SZ, size) };
    Ok((reader, writer))
}

fn decode_http_field(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

pub(super) unsafe extern "C" fn collect_header(
    name: *const c_char,
    value: *const c_char,
    user_data: *mut c_void,
) {
    if name.is_null() || value.is_null() {
        return;
    }
    let headers = unsafe { &mut *user_data.cast::<Vec<(String, String)>>() };
    let k = decode_http_field(unsafe { CStr::from_ptr(name) }.to_bytes());
    let v = decode_http_field(unsafe { CStr::from_ptr(value) }.to_bytes());
    headers.push((k, v));
}

/// Creates a `G_PRIORITY_DEFAULT` `GSource` driven purely by `g_source_set_ready_time`.
pub(super) fn create_ready_source(
    api: SoupApi,
    callback: GSourceFunc,
    data: *mut c_void,
    destroy: Option<GDestroyNotify>,
) -> *mut c_void {
    unsafe {
        let src = (api.g_source_new)(&READY_SOURCE_FUNCS, GSOURCE_ALLOC_BYTES);
        (api.g_source_set_callback)(src, Some(callback), data, destroy);
        (api.g_source_set_ready_time)(src, -1);
        src
    }
}

pub(super) fn classify_gerror(domain_name: &str, code: c_int, msg: &str) -> NetErrorKind {
    match domain_name {
        "g-resolver-error-quark" => NetErrorKind::NameNotFound,
        "g-tls-error-quark" => NetErrorKind::Tls,
        "g-io-error-quark" => match code {
            19 => NetErrorKind::Cancelled,
            24 => NetErrorKind::Timeout,
            28 => NetErrorKind::NameNotFound,
            18 | 34 | 37..=39 | 44 | 45 => NetErrorKind::NoConnection,
            _ => NetErrorKind::classify_message(msg),
        },
        "soup-session-error-quark" | "soup-http2-error-quark" => {
            let m = NetErrorKind::classify_message(msg);
            if matches!(m, NetErrorKind::Cancelled | NetErrorKind::Timeout) {
                m
            } else {
                NetErrorKind::Protocol
            }
        }
        _ => NetErrorKind::classify_message(msg),
    }
}

pub(super) fn take_gerror(api: SoupApi, err: *mut GError) -> (NetErrorKind, String) {
    if err.is_null() {
        return (NetErrorKind::Other, "HTTP request failed".into());
    }
    let (domain_name, code, msg) = unsafe {
        let d_ptr = (api.g_quark_to_string)((*err).domain);
        let d = if d_ptr.is_null() {
            String::new()
        } else {
            CStr::from_ptr(d_ptr).to_string_lossy().into_owned()
        };
        let m = (*err)
            .message
            .as_ref()
            .map(|p| CStr::from_ptr(p).to_string_lossy().into_owned())
            .unwrap_or_else(|| "HTTP request failed".to_owned());
        (d, (*err).code, m)
    };
    unsafe { (api.g_error_free)(err) };
    let kind = classify_gerror(&domain_name, code, &msg);
    (kind, msg)
}
