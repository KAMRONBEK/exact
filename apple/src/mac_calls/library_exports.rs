//! What the Swift hosts call to give a call worker its compiled app libraries and their services
//! (LLP 1279).

use super::*;

/// Installs the pooled `URLSession` transport for compiled app code (LLP 1279, step 2).
///
/// # Safety
/// The owner exclusively borrows a live worker before installing libraries. The callbacks live
/// for the process lifetime and follow the `LibraryHttpPool` ownership contract.
#[cfg(exact_app_http)]
#[no_mangle]
pub unsafe extern "C" fn exact_library_http_install(
    raw: *mut c_void,
    http: *const crate::library_http::ExactLibraryHttpHooks,
    transfers: *const crate::library_http::ExactLibraryTransferHooks,
    data_dir: *const u8,
    data_dir_len: usize,
    caches_dir: *const u8,
    caches_dir_len: usize,
) -> bool {
    let (Some(worker), Some(http)) = (raw.cast::<Worker>().as_ref(), http.as_ref()) else {
        return false;
    };
    let read_path = |ptr: *const u8, len: usize| -> Option<String> {
        if ptr.is_null() || len == 0 {
            None
        } else {
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            std::str::from_utf8(slice).ok().map(str::to_owned)
        }
    };
    worker.libraries.send_with(
        crate::library_http::Hooks {
            http: *http,
            transfers: transfers.as_ref().copied(),
        },
        read_path(data_dir, data_dir_len),
        read_path(caches_dir, caches_dir_len),
    );
    true
}

/// Installs the per-session Apple WebSocket pool (`LibrarySocketsPool`) for compiled app code
/// (LLP 1279 step 5b, P9).
///
/// # Safety
/// The owner exclusively borrows a live worker before installing libraries. The callbacks live
/// for the process lifetime and follow the `LibrarySocketsPool` ownership contract.
#[cfg(exact_app_sockets)]
#[no_mangle]
pub unsafe extern "C" fn exact_library_sockets_install(
    raw: *mut c_void,
    hooks: *const crate::library_sockets::ExactLibrarySocketsHooks,
) -> bool {
    let (Some(worker), Some(hooks)) = (raw.cast::<Worker>().as_ref(), hooks.as_ref()) else {
        return false;
    };
    worker.libraries.sockets_with(*hooks);
    true
}

/// Gives the libraries the services of the host that their grants name.
///
/// # Safety
/// The owner exclusively borrows a live worker before installing libraries. The hooks live for the
/// process lifetime, and `host` is released through them.
#[cfg(any(
    exact_app_timers,
    exact_app_life,
    exact_app_library_secrets,
    exact_app_files,
    exact_app_background,
    exact_app_packages,
    exact_app_platform,
    exact_app_streams,
    exact_app_refresh
))]
#[no_mangle]
pub unsafe extern "C" fn exact_library_services_install(
    raw: *mut c_void,
    host: *mut c_void,
    hooks: *const crate::library_services::bridge::ExactAppleServicesHooks,
    folders: *const crate::library_services::bridge::ExactAppleFolders,
    access_group: *const u8,
    access_group_len: usize,
) -> *mut c_void {
    let (Some(worker), Some(hooks)) = (raw.cast::<Worker>().as_ref(), hooks.as_ref()) else {
        if !host.is_null() {
            if let Some(hooks) = hooks.as_ref() {
                (hooks.release_host)(host);
            }
        }
        return std::ptr::null_mut();
    };
    let config = crate::library_services::bridge::config_from_swift(
        host,
        *hooks,
        folders,
        access_group,
        access_group_len,
    );
    let pusher = worker.libraries.install_services(config);
    Box::into_raw(Box::new(pusher)).cast()
}

/// Give the session the libraries of its app. Null means that it has none.
///
/// # Safety
/// The live worker is exclusively borrowed, and has no call yet. `libraries` is what the build
/// linked for this app, and lives as long as the process.
#[no_mangle]
pub unsafe extern "C" fn exact_app_libraries_install(
    raw: *mut c_void,
    libraries: *const library::AppLibraries,
) -> bool {
    let (Some(worker), libraries) = (raw.cast::<Worker>().as_mut(), libraries.as_ref()) else {
        return false;
    };
    let mut staged = worker.libraries.sibling();
    if let Some(app) = libraries {
        if let Err(why) = staged.install(app) {
            eprintln!("exact: this app's compiled code did not open: {why}");
            return false;
        }
    }
    #[cfg(exact_app_direct)]
    let direct_libs = {
        let bytecode = std::mem::take(&mut worker.bytecode);
        if bytecode.is_empty() {
            None
        } else {
            let opened = staged.libraries();
            if let Err(why) =
                exact_js_ibex::capsec_direct::check_direct_libraries(&bytecode, &opened)
            {
                eprintln!("exact: this app's compiled code did not open: {why}");
                return false;
            }
            Some(opened)
        }
    };
    if let Some(plan) = worker.library_plan.take().filter(|_| !staged.is_empty()) {
        match plan {
            WorkerPlan::Shared(plan) => staged.set_plan(&plan),
            WorkerPlan::Bytes(bytes) => {
                if let Ok(plan) = exact_plan::Plan::decode(&bytes) {
                    staged.set_plan(&plan);
                }
            }
        }
    }
    worker.libraries = staged;
    #[cfg(exact_app_direct)]
    if let Some(libs) = direct_libs {
        if worker
            .requests
            .send(Request::DirectLibraries(libs))
            .is_err()
        {
            return false;
        }
    }
    true
}

/// Flushes coalesced `latest-value` stream samples on a display frame (LLP 1279 step 5c).
///
/// # Safety
/// The live, exclusive session and worker belong to the same window. Call only on main.
#[cfg(any(test, exact_app_streams))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_pump_frame(
    raw: *mut c_void,
    session: *mut c_void,
) -> bool {
    let (Some(worker), Some(session)) = (
        raw.cast::<Worker>().as_mut(),
        session.cast::<Session>().as_mut(),
    ) else {
        return false;
    };
    worker.pump(session, true).is_ok()
}

/// Whether any `latest-value` stream has an undelivered sample waiting for the next frame.
///
/// # Safety
/// Only the owning window may inspect the live worker on the main thread.
#[cfg(any(test, exact_app_streams))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_has_pending_latest(raw: *mut c_void) -> bool {
    raw.cast::<Worker>()
        .as_ref()
        .is_some_and(|worker| worker.libraries.has_pending_latest_streams())
}
