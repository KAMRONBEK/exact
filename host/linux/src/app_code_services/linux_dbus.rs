//! Shared Linux D-Bus (`gio`) and dynamic symbol helpers for Step 5d services (`logind`,
//! `xdg-desktop-portal`, TPM2 `libtss2-tctildr`, GTK4 window export) (LLP 1279 step 5d, P9/P12).

use std::ffi::{c_char, c_int, c_void, CStr};

const RTLD_NOW: c_int = 2;

unsafe extern "C" {
    fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

fn last_dlerror() -> String {
    unsafe { dlerror().as_ref().map(|p| CStr::from_ptr(p)) }.map_or_else(
        || "unknown dynamic linker error".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    )
}

pub(super) fn open_so(name: &'static CStr) -> Result<*mut c_void, String> {
    let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
    if handle.is_null() {
        return Err(format!(
            "cannot load {} ({})",
            name.to_string_lossy(),
            last_dlerror()
        ));
    }
    Ok(handle)
}

pub(super) unsafe fn load_sym<T: Copy>(handle: *mut c_void, name: &CStr) -> Result<T, String> {
    let ptr = unsafe { dlsym(handle, name.as_ptr()) };
    if ptr.is_null() {
        return Err(format!(
            "missing symbol {}: {}",
            name.to_string_lossy(),
            last_dlerror()
        ));
    }
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

#[cfg(any(feature = "app-code-life", feature = "app-code-files"))]
pub(super) fn connect_bus(
    bus_type: gio::BusType,
    address_override: Option<&str>,
    cancellable: Option<&gio::Cancellable>,
) -> Result<(gio::DBusConnection, bool), String> {
    if let Some(addr) = address_override.filter(|s| !s.is_empty()) {
        let conn = gio::DBusConnection::for_address_sync(
            addr,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
            cancellable,
        )
        .map_err(|e| e.to_string())?;
        return Ok((conn, true));
    }
    let conn = gio::bus_get_sync(bus_type, cancellable).map_err(|e| e.to_string())?;
    Ok((conn, false))
}

#[cfg(any(feature = "app-code-life", feature = "app-code-files"))]
pub(super) fn close_if_private(conn: &gio::DBusConnection, is_private: bool) {
    if is_private {
        let _ = conn.close_sync(gio::Cancellable::NONE);
    }
}

#[cfg(any(feature = "app-code-life", feature = "app-code-files"))]
pub(super) fn dbus_name_available(
    conn: &gio::DBusConnection,
    target_name: &str,
) -> Result<bool, String> {
    for method in ["ListNames", "ListActivatableNames"] {
        let reply = conn
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                method,
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                2_000,
                gio::Cancellable::NONE,
            )
            .map_err(|e| e.to_string())?;
        if let Some((names,)) = reply.get::<(Vec<String>,)>() {
            if names.iter().any(|n| n == target_name) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
