//! C ABI bridge between Swift's per-session `ExactLibraryServicesHost` (`LibraryServices.swift`)
//! and Rust's `AppleServiceConfig` (LLP 1279 step 5, P12).
//!
//! Every mutable object hangs off the session's `ExactLibraryServicesHost` pointer retained by
//! `SwiftServicesHost` and released once via `release_host` when the last Rust consumer drops.

use super::{AppleBackgroundHooks, AppleLifeHooks, ApplePlatformMainHook, AppleServiceConfig};
use exact_library_session::{abi, LifeEvent, MainClosure, Replies, ServiceError};
use std::ffi::c_void;
#[cfg(any(test, all(exact_app_library, exact_app_files)))]
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};

pub type ExpireCb = unsafe extern "C" fn(*mut c_void, bool, u64);
pub type BytesDoneCb = unsafe extern "C" fn(*mut c_void, bool, *const u8, usize);
pub type PlatformInvokeCb = unsafe extern "C" fn(
    *mut c_void,
    u8,
    *const c_void,
    *const c_void,
    *const c_void,
    *const c_void,
);
pub type PlatformDropCb = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactAppleServicesHooks {
    pub release_host: unsafe extern "C" fn(*mut c_void),
    pub begin_task: unsafe extern "C" fn(
        *mut c_void,
        *const u8,
        usize,
        *mut c_void,
        ExpireCb,
        *mut u64,
        *mut i64,
    ) -> bool,
    pub end_task: unsafe extern "C" fn(*mut c_void, u64),
    pub make_la_context:
        unsafe extern "C" fn(*mut c_void, u64, u64, u8, *const u8, usize) -> *const c_void,
    pub cancel_la: unsafe extern "C" fn(*mut c_void, u64, u64),
    pub pick_files: unsafe extern "C" fn(
        *mut c_void,
        u64,
        u64,
        bool,
        bool,
        bool,
        *const u8,
        usize,
        *mut c_void,
        BytesDoneCb,
    ),
    pub cancel_pick: unsafe extern "C" fn(*mut c_void, u64, u64),
    pub open_picked: unsafe extern "C" fn(
        *mut c_void,
        *const u8,
        usize,
        bool,
        *mut u64,
        *mut c_void,
        BytesDoneCb,
    ) -> bool,
    pub release_picked: unsafe extern "C" fn(*mut c_void, u64),
    pub bg_op: unsafe extern "C" fn(
        *mut c_void,
        u8,
        *const u8,
        usize,
        *const u8,
        usize,
        *const u8,
        usize,
        i64,
        bool,
        bool,
        *mut c_void,
        BytesDoneCb,
    ) -> bool,
    pub platform_main: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        PlatformInvokeCb,
        PlatformDropCb,
        *mut c_void,
        BytesDoneCb,
    ),
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactAppleFolders {
    pub data: *const u8,
    pub data_len: usize,
    pub caches: *const u8,
    pub caches_len: usize,
    pub temp: *const u8,
    pub temp_len: usize,
    pub shared: *const u8,
    pub shared_len: usize,
    pub assets: *const u8,
    pub assets_len: usize,
}

/// Optional pooled HTTP callbacks passed to headless background runs when `exact_app_http` is set.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactAppleHttpHooks {
    pub open: unsafe extern "C" fn(
        *mut c_void,
        unsafe extern "C" fn(*mut c_void, u64, u8, u16, *const u8, usize, u64),
        unsafe extern "C" fn(*mut c_void),
    ) -> *mut c_void,
    pub start: unsafe extern "C" fn(
        *mut c_void,
        u64,
        *const u8,
        usize,
        u8,
        *const u8,
        usize,
        u64,
        i64,
        u8,
        *const u8,
        usize,
        u8,
        u64,
    ),
    pub read_next: unsafe extern "C" fn(*mut c_void, u64),
    pub push_body: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize, bool),
    pub cancel: unsafe extern "C" fn(*mut c_void, u64),
    pub close: unsafe extern "C" fn(*mut c_void),
}

struct SwiftServicesHost {
    raw: *mut c_void,
    hooks: ExactAppleServicesHooks,
}

// SAFETY: `ExactLibraryServicesHost` synchronizes all mutable state behind an internal `NSLock`
// and dispatches UIKit/AppKit operations onto the main actor.
unsafe impl Send for SwiftServicesHost {}
unsafe impl Sync for SwiftServicesHost {}

impl Drop for SwiftServicesHost {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            // SAFETY: Releases the single retained reference transferred at install time.
            unsafe { (self.hooks.release_host)(self.raw) };
        }
    }
}

/// Thread-safe handle returned to Swift for delivering OS foreground/background/memory events
/// without touching `&mut Worker` (zero aliasing UB, safe across any notification thread).
pub struct LifePusher {
    targets: Arc<Mutex<Vec<Replies>>>,
}

impl LifePusher {
    pub fn new(targets: Arc<Mutex<Vec<Replies>>>) -> Self {
        Self { targets }
    }

    pub fn push(&self, event: LifeEvent) {
        let list = self.targets.lock().unwrap_or_else(|e| e.into_inner());
        for replies in list.iter() {
            replies.push_life(None, event);
        }
    }
}

unsafe fn slice_to_string(ptr: *const u8, len: usize) -> Option<String> {
    if ptr.is_null() || len == 0 {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, len);
    String::from_utf8(bytes.to_vec()).ok()
}

#[cfg(any(test, all(exact_app_library, exact_app_files)))]
pub(crate) unsafe fn folders_from_c(
    raw: *const ExactAppleFolders,
) -> Option<exact_service_files::AppFolders> {
    let f = raw.as_ref()?;
    let data = PathBuf::from(slice_to_string(f.data, f.data_len)?);
    let caches = PathBuf::from(slice_to_string(f.caches, f.caches_len)?);
    let temp = PathBuf::from(slice_to_string(f.temp, f.temp_len)?);
    let shared = slice_to_string(f.shared, f.shared_len).map(PathBuf::from);
    let assets = slice_to_string(f.assets, f.assets_len).map(PathBuf::from);
    Some(exact_service_files::AppFolders {
        data,
        caches,
        temp,
        shared,
        assets,
    })
}

pub(crate) unsafe fn access_group_from_c(ptr: *const u8, len: usize) -> Option<String> {
    slice_to_string(ptr, len)
}

unsafe extern "C" fn expire_trampoline(ctx: *mut c_void, fire: bool, task_id: u64) {
    if !ctx.is_null() {
        // SAFETY: `ctx` was allocated by `Box::into_raw(Box::new(on_expire))` and ownership was
        // unconditionally transferred to Swift's `ExpireBox`, which invokes this trampoline
        // strictly once: either when expiring (`fire == true`) or when released (`fire == false`).
        let cb: Box<Box<dyn FnOnce(u64) + Send>> = Box::from_raw(ctx.cast());
        if fire {
            cb(task_id);
        }
    }
}

struct SyncBytesResult {
    outcome: Result<Vec<u8>, String>,
}

unsafe extern "C" fn sync_bytes_cb(ctx: *mut c_void, ok: bool, ptr: *const u8, len: usize) {
    if ctx.is_null() {
        return;
    }
    let out = &mut *ctx.cast::<SyncBytesResult>();
    let bytes = if ptr.is_null() || len == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(ptr, len).to_vec()
    };
    out.outcome = if ok {
        Ok(bytes)
    } else {
        Err(String::from_utf8_lossy(&bytes).into_owned())
    };
}

unsafe extern "C" fn platform_invoke_trampoline(
    ctx: *mut c_void,
    kind: u8,
    h0: *const c_void,
    h1: *const c_void,
    h2: *const c_void,
    h3: *const c_void,
) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` was allocated by `Box::into_raw(Box::new(closure))` and Swift's
    // `MainClosureBox` invokes either `platform_invoke_trampoline` or `platform_drop_trampoline`
    // strictly once.
    let closure: Box<MainClosure> = Box::from_raw(ctx.cast());
    let mut handles = abi::PlatformHandles::empty(kind);
    if kind == abi::platform_kind::IOS {
        handles.ios_window_scene = h0.cast_mut();
        handles.ios_window = h1.cast_mut();
        handles.ios_view_controller = h2.cast_mut();
    } else if kind == abi::platform_kind::MACOS {
        handles.macos_window = h0.cast_mut();
    }
    let _ = h3;
    (*closure).run_with(&handles);
}

unsafe extern "C" fn platform_drop_trampoline(ctx: *mut c_void) {
    if !ctx.is_null() {
        // SAFETY: Drops the unexecuted `MainClosure` once when the session closes first.
        drop(Box::from_raw(ctx.cast::<MainClosure>()));
    }
}

unsafe extern "C" fn platform_done_trampoline(
    ctx: *mut c_void,
    ok: bool,
    ptr: *const u8,
    len: usize,
) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` was allocated by `Box::into_raw(Box::new(done))` and invoked once.
    let done: Box<Box<dyn FnOnce(Result<(), ServiceError>) + Send>> = Box::from_raw(ctx.cast());
    if ok {
        done(Ok(()));
    } else {
        let raw = if ptr.is_null() || len == 0 {
            "platform main thread request cancelled".to_owned()
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
        };
        let err = match raw.split_once(':') {
            Some((code, msg)) => ServiceError::new(code, msg.trim()),
            None => ServiceError::new("E_UNAVAILABLE", raw),
        };
        done(Err(err));
    }
}

unsafe extern "C" fn async_bytes_cb(ctx: *mut c_void, ok: bool, ptr: *const u8, len: usize) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` was created with `Box::into_raw(Box::new(tx))` and is invoked exactly once.
    let tx: Box<mpsc::SyncSender<Result<Vec<u8>, String>>> = Box::from_raw(ctx.cast());
    let bytes = if ptr.is_null() || len == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(ptr, len).to_vec()
    };
    let res = if ok {
        Ok(bytes)
    } else {
        Err(String::from_utf8_lossy(&bytes).into_owned())
    };
    let _ = tx.send(res);
}

#[cfg(any(test, all(exact_app_library, exact_app_library_secrets)))]
struct SwiftLaAuthHost(Arc<SwiftServicesHost>);

#[cfg(any(test, all(exact_app_library, exact_app_library_secrets)))]
impl exact_apple_keychain::LaAuthHost for SwiftLaAuthHost {
    fn make_context(
        &self,
        opening: u64,
        request: u64,
        policy: exact_service_secrets::native::UnlockPolicy,
        prompt: Option<&str>,
    ) -> Result<*const c_void, exact_service_secrets::native::SecretError> {
        let prompt_bytes = prompt.unwrap_or("").as_bytes();
        // SAFETY: `self.0.raw` is retained by `Arc<SwiftServicesHost>`.
        let ctx = unsafe {
            (self.0.hooks.make_la_context)(
                self.0.raw,
                opening,
                request,
                policy as u8,
                prompt_bytes.as_ptr(),
                prompt_bytes.len(),
            )
        };
        if ctx.is_null() {
            return Err(exact_service_secrets::native::SecretError::new(
                "E_CANCELLED",
                "session closed before authentication started",
            ));
        }
        Ok(ctx)
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        // SAFETY: `self.0.raw` is live while `Arc<SwiftServicesHost>` lives.
        unsafe { (self.0.hooks.cancel_la)(self.0.raw, opening, request) };
    }

    fn cancel_opening(&self, opening: u64) {
        // SAFETY: `request == 0` cancels every active LAContext for `opening`.
        unsafe { (self.0.hooks.cancel_la)(self.0.raw, opening, 0) };
    }
}

#[cfg(any(test, all(exact_app_library, exact_app_files)))]
struct SwiftPickedBackend(Arc<SwiftServicesHost>);

#[cfg(any(test, all(exact_app_library, exact_app_files)))]
impl SwiftPickedBackend {
    fn decode_items(
        bytes: &[u8],
    ) -> Result<Vec<exact_service_files::PickedItem>, exact_service_files::FileError> {
        let mut at = 0usize;
        let read_u32 = |at: &mut usize| -> Result<usize, exact_service_files::FileError> {
            let s = bytes.get(*at..*at + 4).ok_or_else(|| {
                exact_service_files::FileError::new("E_IO", "truncated pick reply")
            })?;
            *at += 4;
            Ok(u32::from_le_bytes(s.try_into().unwrap()) as usize)
        };
        let read_str = |at: &mut usize| -> Result<String, exact_service_files::FileError> {
            let len = read_u32(at)?;
            let s = bytes.get(*at..*at + len).ok_or_else(|| {
                exact_service_files::FileError::new("E_IO", "truncated pick string")
            })?;
            *at += len;
            String::from_utf8(s.to_vec()).map_err(|_| {
                exact_service_files::FileError::new("E_IO", "invalid UTF-8 in pick reply")
            })
        };
        let count = read_u32(&mut at)?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            let bookmark = read_str(&mut at)?;
            let name = read_str(&mut at)?;
            let is_dir = *bytes.get(at).ok_or_else(|| {
                exact_service_files::FileError::new("E_IO", "truncated pick flag")
            })? != 0;
            at += 1;
            let path_str = read_str(&mut at)?;
            items.push(exact_service_files::PickedItem {
                lease_id: 0,
                bookmark,
                name,
                is_dir,
                path: (!path_str.is_empty()).then(|| PathBuf::from(path_str)),
                fd: None,
            });
        }
        Ok(items)
    }

    fn parse_error(msg: String) -> exact_service_files::FileError {
        if let Some((code, rest)) = msg.split_once(':') {
            let mapped = match code {
                "E_CANCELLED" => "E_CANCELLED",
                "E_UNSUPPORTED" => "E_UNSUPPORTED",
                "E_DENIED" => "E_DENIED",
                "E_INVALID" => "E_INVALID",
                _ => "E_IO",
            };
            exact_service_files::FileError::new(mapped, rest.trim().to_owned())
        } else {
            exact_service_files::FileError::new("E_IO", msg)
        }
    }
}

#[cfg(any(test, all(exact_app_library, exact_app_files)))]
impl exact_service_files::PickedBackend for SwiftPickedBackend {
    fn pick(
        &self,
        request: &exact_service_files::PickRequest,
    ) -> Result<Vec<exact_service_files::PickedItem>, exact_service_files::FileError> {
        self.pick_for(0, 0, request)
    }

    fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &exact_service_files::PickRequest,
    ) -> Result<Vec<exact_service_files::PickedItem>, exact_service_files::FileError> {
        let joined = request.types.join("\0");
        let (tx, rx) = mpsc::sync_channel::<Result<Vec<u8>, String>>(1);
        let ctx = Box::into_raw(Box::new(tx)).cast::<c_void>();
        // SAFETY: Swift invokes `async_bytes_cb(ctx, ...)` exactly once (on pick, cancel, or close).
        unsafe {
            (self.0.hooks.pick_files)(
                self.0.raw,
                opening,
                request_id,
                request.is_dir,
                request.multiple,
                request.writable,
                joined.as_ptr(),
                joined.len(),
                ctx,
                async_bytes_cb,
            );
        }
        match rx.recv() {
            Ok(Ok(bytes)) => Self::decode_items(&bytes),
            Ok(Err(msg)) => Err(Self::parse_error(msg)),
            Err(_) => Err(exact_service_files::FileError::new(
                "E_CANCELLED",
                "picker closed before returning",
            )),
        }
    }

    fn cancel_pick(&self, opening: u64, request_id: u64) {
        unsafe { (self.0.hooks.cancel_pick)(self.0.raw, opening, request_id) };
    }

    fn cancel_opening(&self, opening: u64) {
        unsafe { (self.0.hooks.cancel_pick)(self.0.raw, opening, 0) };
    }

    fn open_picked(
        &self,
        bookmark: &str,
        writable: bool,
    ) -> Result<exact_service_files::PickedItem, exact_service_files::FileError> {
        let mut lease_id = 0u64;
        let mut result = SyncBytesResult {
            outcome: Err("E_IO: open_picked returned no result".into()),
        };
        let ok = unsafe {
            (self.0.hooks.open_picked)(
                self.0.raw,
                bookmark.as_ptr(),
                bookmark.len(),
                writable,
                &mut lease_id,
                (&mut result as *mut SyncBytesResult).cast(),
                sync_bytes_cb,
            )
        };
        if !ok {
            return Err(Self::parse_error(
                result
                    .outcome
                    .err()
                    .unwrap_or_else(|| "cannot open bookmark".into()),
            ));
        }
        let path_bytes = result.outcome.map_err(Self::parse_error)?;
        let path_str = String::from_utf8(path_bytes)
            .map_err(|_| exact_service_files::FileError::new("E_IO", "invalid path UTF-8"))?;
        let path = PathBuf::from(&path_str);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        let is_dir = path.is_dir();
        Ok(exact_service_files::PickedItem {
            lease_id,
            bookmark: bookmark.to_owned(),
            name,
            is_dir,
            path: Some(path),
            fd: None,
        })
    }

    fn release_picked(&self, lease_id: u64) {
        unsafe { (self.0.hooks.release_picked)(self.0.raw, lease_id) };
    }
}

/// Builds an [`AppleServiceConfig`] backed by the Swift `ExactLibraryServicesHost` callbacks.
///
/// # Safety
/// `host` is a retained pointer released once via `hooks.release_host`; `folders` and
/// `access_group` are readable for the duration of this call.
pub unsafe fn config_from_swift(
    host: *mut c_void,
    hooks: ExactAppleServicesHooks,
    folders: *const ExactAppleFolders,
    access_group: *const u8,
    access_group_len: usize,
) -> AppleServiceConfig {
    let shared_host = Arc::new(SwiftServicesHost { raw: host, hooks });

    let begin_host = shared_host.clone();
    let end_host = shared_host.clone();
    let life = AppleLifeHooks {
        begin_task: Some(Arc::new(move |name, on_expire| {
            let mut task_id = 0u64;
            let mut remaining_ms = -1i64;
            let expire_ctx = Box::into_raw(Box::new(on_expire)).cast::<c_void>();
            let ok = unsafe {
                (begin_host.hooks.begin_task)(
                    begin_host.raw,
                    name.as_ptr(),
                    name.len(),
                    expire_ctx,
                    expire_trampoline,
                    &mut task_id,
                    &mut remaining_ms,
                )
            };
            if ok {
                let rem = (remaining_ms >= 0).then_some(remaining_ms as u64);
                Ok((task_id, rem))
            } else {
                // Ownership of `expire_ctx` is always transferred to Swift (`ExpireBox`), which
                // invokes `expire_trampoline` strictly once even when `begin_task` returns false.
                Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    "background finish task was refused by the OS",
                ))
            }
        })),
        end_task: Some(Arc::new(move |task_id| {
            unsafe { (end_host.hooks.end_task)(end_host.raw, task_id) };
        })),
    };

    let bg_call = |host: &Arc<SwiftServicesHost>,
                   action: u8,
                   task_id: &str,
                   kind: &str,
                   source: &str,
                   earliest_ms: Option<u64>,
                   req_net: bool,
                   req_power: bool|
     -> Result<(), ServiceError> {
        let mut res = SyncBytesResult {
            outcome: Ok(Vec::new()),
        };
        let earliest = earliest_ms.map_or(-1i64, |v| v.min(i64::MAX as u64) as i64);
        let ok = unsafe {
            (host.hooks.bg_op)(
                host.raw,
                action,
                task_id.as_ptr(),
                task_id.len(),
                kind.as_ptr(),
                kind.len(),
                source.as_ptr(),
                source.len(),
                earliest,
                req_net,
                req_power,
                (&mut res as *mut SyncBytesResult).cast(),
                sync_bytes_cb,
            )
        };
        if ok {
            Ok(())
        } else {
            let msg = res
                .outcome
                .err()
                .unwrap_or_else(|| "background operation failed".into());
            Err(ServiceError::new("E_UNAVAILABLE", msg))
        }
    };

    let reg_host = shared_host.clone();
    let req_host = shared_host.clone();
    let unreg_host = shared_host.clone();
    let background = AppleBackgroundHooks {
        is_ios: cfg!(any(target_os = "ios", target_os = "watchos")),
        register: Some(Arc::new(
            move |task_id, kind, source, earliest, net, power| {
                bg_call(&reg_host, 1, task_id, kind, source, earliest, net, power)
            },
        )),
        request: Some(Arc::new(move |task_id, earliest, net, power| {
            bg_call(&req_host, 2, task_id, "", "", earliest, net, power)
        })),
        unregister: Some(Arc::new(move |task_id| {
            bg_call(&unreg_host, 3, task_id, "", "", None, false, false)
        })),
    };

    let pm_host = shared_host.clone();
    let platform_main: ApplePlatformMainHook = Arc::new(move |closure, done| {
        let closure_ctx = Box::into_raw(Box::new(closure)).cast::<c_void>();
        let reply_ctx = Box::into_raw(Box::new(done)).cast::<c_void>();
        // SAFETY: Swift's `MainClosureBox` owns both boxes and invokes invoke/drop + done strictly once.
        unsafe {
            (pm_host.hooks.platform_main)(
                pm_host.raw,
                closure_ctx,
                platform_invoke_trampoline,
                platform_drop_trampoline,
                reply_ctx,
                platform_done_trampoline,
            );
        }
    });

    let _ = (folders, access_group, access_group_len);
    AppleServiceConfig {
        life: Some(life),
        background: Some(background),
        platform_main: Some(platform_main),
        packages: None,
        #[cfg(any(test, all(exact_app_library, exact_app_library_secrets)))]
        access_group: access_group_from_c(access_group, access_group_len),
        #[cfg(any(test, all(exact_app_library, exact_app_library_secrets)))]
        la_host: Some(Arc::new(SwiftLaAuthHost(shared_host.clone()))),
        #[cfg(test)]
        secrets_override: None,
        #[cfg(any(test, all(exact_app_library, exact_app_files)))]
        folders: folders_from_c(folders),
        #[cfg(any(test, all(exact_app_library, exact_app_files)))]
        picker: Some(Arc::new(SwiftPickedBackend(shared_host))),
    }
}

/// Delivers an OS lifecycle event (`EXACT_LIFE_*`) to every installed library in the session.
/// Safe to call from any thread while `pusher` is live.
///
/// # Safety
/// `pusher` must be a live pointer returned by `exact_library_services_install`.
#[no_mangle]
pub unsafe extern "C" fn exact_library_push_life(pusher: *mut c_void, kind: u8, task_id: u64) {
    if let Some(pusher) = pusher.cast::<LifePusher>().as_ref() {
        pusher.push(LifeEvent { kind, task_id });
    }
}

/// Releases a `LifePusher` returned by `exact_library_services_install`.
///
/// # Safety
/// `pusher` must be null or a pointer returned once by `exact_library_services_install`.
#[no_mangle]
pub unsafe extern "C" fn exact_library_life_free(pusher: *mut c_void) {
    if !pusher.is_null() {
        drop(Box::from_raw(pusher.cast::<LifePusher>()));
    }
}
