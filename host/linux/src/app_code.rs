//! Shared desktop runtime for compiled app code (`app.rs`, `app.c`, LLP 1279), used by both Linux
//! and Windows hosts over `exact_library_session::Libraries`.
use crate::answer::{Answer, Mail, Mailbox};
pub use crate::app_code_services::{AppIdentity, DesktopLifePusher, DesktopServiceConfig};
use crate::host::Calls;
use exact_engine_api::{Call, CallFailure, Reply};
pub use exact_library_session::{
    abi, PackageCallRequest, PackageEvent, PackageReply, PackageSubscribeRequest, Replies,
    ServiceError, ServiceReply, Token,
};
use exact_library_session::{
    services::{PackageBackend, PlatformMainBackend, ServiceBundle},
    AppLibraries, Libraries, Library, MainClosure, NoNetwork, Services, StreamNotice,
    StreamSampleData,
};
use exact_plan::{Plan, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
};

/// Mail produced by compiled app-code streams and `EXACT_REFRESH` wakes (LLP 1279 step 5c).
pub(crate) enum CompiledMail {
    StreamOpened {
        call: u64,
        lossless: bool,
    },
    StreamSample {
        call: u64,
        sequence: u64,
        sample: StreamSampleData,
    },
    StreamEnded {
        call: u64,
    },
    StreamFailed {
        call: u64,
        failure: CallFailure,
    },
    Refresh(Vec<String>),
}

impl CompiledMail {
    pub(crate) fn streamed(&self) -> bool {
        matches!(self, Self::StreamSample { .. })
    }
}

/// Completion callback for a single `exact_app::platform::main_thread` closure.
pub type DesktopPlatformMainDone = Box<dyn FnOnce(Result<(), ServiceError>) + Send>;

/// Hook installed by GTK (Linux) or Win32 (Windows) to run a closure on the window's UI thread
/// with live borrowed OS handles.
pub type DesktopPlatformMainHook = Arc<dyn Fn(MainClosure, DesktopPlatformMainDone) + Send + Sync>;

/// Drop guard guaranteeing every queued `MainClosure` completes exactly once even if the host
/// event loop exits before draining its pending callbacks.
pub struct PendingMainClosure {
    inner: Option<(MainClosure, DesktopPlatformMainDone)>,
}

impl PendingMainClosure {
    pub fn new(closure: MainClosure, done: DesktopPlatformMainDone) -> Self {
        Self {
            inner: Some((closure, done)),
        }
    }

    pub fn run(mut self, handles: &abi::PlatformHandles) {
        if let Some((closure, done)) = self.inner.take() {
            closure.run_with(handles);
            done(Ok(()));
        }
    }

    /// Runs the closure on the Win32 UI thread with a borrowed live `HWND`.
    pub fn run_windows(self, hwnd: *mut std::ffi::c_void) {
        let mut handles = abi::PlatformHandles::empty(abi::platform_kind::WINDOWS);
        handles.windows_hwnd = hwnd;
        self.run(&handles);
    }

    pub fn cancel(mut self, message: &'static str) {
        if let Some((closure, done)) = self.inner.take() {
            drop(closure);
            done(Err(ServiceError::new("E_CANCELLED", message)));
        }
    }
}

impl Drop for PendingMainClosure {
    fn drop(&mut self) {
        if let Some((closure, done)) = self.inner.take() {
            drop(closure);
            done(Err(ServiceError::new("E_CANCELLED", "window closed")));
        }
    }
}

/// Late-bound per-session slot for the desktop UI-thread platform-handles hook (P12).
pub type DesktopPlatformMainSlot = Arc<Mutex<Option<DesktopPlatformMainHook>>>;

struct DesktopPlatformMainBackend {
    slot: DesktopPlatformMainSlot,
    live: Arc<Mutex<std::collections::BTreeMap<(u64, u64), Arc<AtomicBool>>>>,
}

impl DesktopPlatformMainBackend {
    fn new(slot: DesktopPlatformMainSlot) -> Self {
        Self {
            slot,
            live: Arc::default(),
        }
    }
}

impl PlatformMainBackend for DesktopPlatformMainBackend {
    fn run_main(&mut self, token: Token, closure: MainClosure, replies: &Replies) {
        let hook = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(hook) = hook else {
            drop(closure);
            replies.give_service(
                token,
                ServiceReply::PlatformMain(Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    "no desktop main loop is attached",
                ))),
            );
            return;
        };
        let key = (token.opening(), token.request_id());
        let cancel = closure.cancel_handle();
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, cancel);
        let live = self.live.clone();
        let replies = replies.clone();
        hook(
            closure,
            Box::new(move |res| {
                live.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                replies.give_service(token, ServiceReply::PlatformMain(res));
            }),
        );
    }

    fn stop(&mut self, token: Token) {
        let key = (token.opening(), token.request_id());
        if let Some(cancel) = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key)
        {
            cancel.store(true, Ordering::Release);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&(op, _), cancel| {
                if op == opening {
                    cancel.store(true, Ordering::Release);
                    false
                } else {
                    true
                }
            });
    }
}

/// Session-owned bridge forwarding compiled-code package calls and streams into the host's
/// linked module `Gate` (P11: same provider implementation, zero JS engine).
pub trait DesktopPackageHost: Send + Sync {
    fn call(&self, token: Token, req: PackageCallRequest, replies: &Replies);
    fn stop(&self, token: Token);
    fn subscribe(&self, opening: u64, sub_id: u64, req: PackageSubscribeRequest, replies: &Replies);
    fn unsubscribe(&self, opening: u64, sub_id: u64);
    fn close_opening(&self, opening: u64);
}

type DesktopPackageSlot = Arc<Mutex<Option<Arc<dyn DesktopPackageHost>>>>;

struct DesktopPackageBackend {
    slot: DesktopPackageSlot,
}

impl PackageBackend for DesktopPackageBackend {
    fn call(&mut self, token: Token, req: PackageCallRequest, replies: &Replies) {
        let host = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(host) = host {
            host.call(token, req, replies);
        } else {
            replies.give_service(
                token,
                ServiceReply::Package(Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    format!(
                        "package `{}.{}` is not linked into this desktop host",
                        req.package, req.operation
                    ),
                ))),
            );
        }
    }

    fn stop(&mut self, token: Token) {
        if let Some(host) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            host.stop(token);
        }
    }

    fn subscribe(
        &mut self,
        opening: u64,
        _call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
        replies: &Replies,
    ) {
        let host = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(host) = host {
            host.subscribe(opening, sub_id, req, replies);
        } else {
            replies.push_package_event(
                opening,
                exact_library_session::PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(ServiceError::new(
                        "E_UNAVAILABLE",
                        format!(
                            "package stream `{}.{}` is not linked into this desktop host",
                            req.package, req.event
                        ),
                    )),
                },
            );
        }
    }

    fn unsubscribe(&mut self, opening: u64, sub_id: u64) {
        if let Some(host) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            host.unsubscribe(opening, sub_id);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        if let Some(host) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            host.close_opening(opening);
        }
    }
}

fn compose_desktop_services<H: Services>(
    http: H,
    replies: Replies,
    platform_main: DesktopPlatformMainSlot,
    package_host: DesktopPackageSlot,
) -> ServiceBundle<H> {
    ServiceBundle::new(http, replies)
        .with_platform_main(DesktopPlatformMainBackend::new(platform_main))
        .with_packages(DesktopPackageBackend { slot: package_host })
}

/// Exported C symbol returning the static `AppLibraries` table in a desktop app-code library.
const ENTRY_SYMBOL: &std::ffi::CStr = c"exact_app_libraries";

/// Verifies `path` against `expected` SHA-256 without loading or executing any code in it.
/// On Windows, keeps the file open with read-only sharing so nothing can swap it before load.
pub fn verify_file(path: &Path, expected: [u8; 32]) -> Result<File, String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|e| format!("{}: {e}", path.display()))?;
    if hash.finalize()[..] != expected {
        return Err(format!(
            "{} belongs to another build. Build the app again.",
            path.display()
        ));
    }
    Ok(file)
}

/// Loads `exact_app_libraries` from a verified shared library. The handle stays loaded for the
/// lifetime of the process because library threads may outlive one session.
fn load_entry(path: &Path) -> Result<&'static AppLibraries, String> {
    type EntryFn = unsafe extern "C" fn() -> *const AppLibraries;

    #[cfg(windows)]
    let ptr: *const AppLibraries = {
        use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
        type Handle = *mut c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryExW(file: *const u16, reserved: Handle, flags: u32) -> Handle;
            fn GetProcAddress(library: Handle, name: *const std::ffi::c_char) -> Handle;
        }
        const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x100;
        const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
        let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
        let wide: Vec<u16> = absolute.as_os_str().encode_wide().chain([0]).collect();
        let found = |p: Handle, what: &str| {
            if p.is_null() {
                Err(format!(
                    "{what} ({}): {}",
                    path.display(),
                    io::Error::last_os_error()
                ))
            } else {
                Ok(p)
            }
        };
        // SAFETY: The host verified this DLL against its package SHA-256 (or a test just built it).
        // Swift ships its runtime beside the library. Keep the working directory and PATH
        // out of the dependency search.
        unsafe {
            let handle = found(
                LoadLibraryExW(
                    wide.as_ptr(),
                    ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                ),
                "LoadLibraryExW",
            )?;
            let sym = found(
                GetProcAddress(handle, ENTRY_SYMBOL.as_ptr()),
                "GetProcAddress(exact_app_libraries)",
            )?;
            let entry: EntryFn = std::mem::transmute(sym);
            entry()
        }
    };

    #[cfg(not(windows))]
    let ptr: *const AppLibraries = {
        use std::ffi::{c_char, c_int, c_void, CStr, CString};
        unsafe extern "C" {
            fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
            fn dlerror() -> *const c_char;
        }
        const RTLD_NOW: c_int = 2;
        let found = |p: *mut c_void, what: &str| {
            if !p.is_null() {
                return Ok(p);
            }
            // SAFETY: `dlerror` returns a thread-local NUL-terminated string until the next call.
            let reason = unsafe { dlerror().as_ref().map(|s| CStr::from_ptr(s)) };
            let detail = reason.map_or_else(
                || "the system gave no reason".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
            Err(format!("{what} ({}): {detail}", path.display()))
        };
        let c_path =
            CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: The host verified this shared library against its package SHA-256 (or a test
        // just built it), and it exports `exact_app_libraries` with this signature.
        unsafe {
            let handle = found(dlopen(c_path.as_ptr(), RTLD_NOW), "dlopen")?;
            let sym = found(
                dlsym(handle, ENTRY_SYMBOL.as_ptr()),
                "dlsym(exact_app_libraries)",
            )?;
            let entry: EntryFn = std::mem::transmute(sym);
            entry()
        }
    };

    if ptr.is_null() {
        return Err(format!(
            "{} returned null from exact_app_libraries",
            path.display()
        ));
    }
    // SAFETY: `entry.c` returns a pointer to static storage valid for the process lifetime.
    Ok(unsafe { &*ptr })
}

struct CallSlot {
    key: u64,
    cancelled: AtomicBool,
    stream_opened: AtomicBool,
    answer: Option<Answer>,
}

impl Drop for CallSlot {
    fn drop(&mut self) {
        if self.cancelled.load(Ordering::Relaxed) || self.stream_opened.load(Ordering::Relaxed) {
            if let Some(answer) = self.answer.take() {
                answer.discard();
            }
        }
    }
}

/// Runs `f` on the attached desktop UI thread (GTK main loop or Win32 UI thread) with borrowed
/// live platform handles, returning `None` if no window hook is attached or the window closed.
pub fn query_platform_main<T: Send + 'static>(
    slot: &DesktopPlatformMainSlot,
    f: impl FnOnce(&abi::PlatformHandles) -> T + Send + 'static,
) -> Option<T> {
    let hook = slot.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    type Boxed<T> = (
        Option<Box<dyn FnOnce(&abi::PlatformHandles) -> T + Send>>,
        std::sync::mpsc::Sender<T>,
    );
    unsafe extern "C" fn run_fn<T: Send + 'static>(
        data: *mut std::ffi::c_void,
        handles: *const abi::PlatformHandles,
    ) {
        let mut boxed = unsafe { Box::from_raw(data.cast::<Boxed<T>>()) };
        if let (Some(f), Some(h)) = (boxed.0.take(), unsafe { handles.as_ref() }) {
            let _ = boxed.1.send(f(h));
        }
    }
    unsafe extern "C" fn drop_fn<T: Send + 'static>(data: *mut std::ffi::c_void) {
        drop(unsafe { Box::from_raw(data.cast::<Boxed<T>>()) });
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let payload: Box<Boxed<T>> = Box::new((Some(Box::new(f)), tx));
    let raw = abi::MainClosureRaw {
        run: run_fn::<T>,
        drop_ctx: drop_fn::<T>,
        user_data: Box::into_raw(payload).cast(),
    };
    let closure = unsafe { MainClosure::from_raw_abi(raw) };
    hook(closure, Box::new(|_| {}));
    rx.recv_timeout(std::time::Duration::from_secs(5)).ok()
}

/// Session-owned compiled app-code carrier shared by Linux and Windows.
pub struct AppCode {
    libraries: Libraries<CallSlot>,
    mailbox: Arc<Mutex<Weak<Mailbox>>>,
    platform_main: DesktopPlatformMainSlot,
    package_host: DesktopPackageSlot,
    dev_nav: Option<std::path::PathBuf>,
    _file: Option<File>,
    life_pusher: DesktopLifePusher,
}

// `AppCode` is owned by one session; panics never cross its boundary.
impl std::panic::UnwindSafe for AppCode {}

impl AppCode {
    /// Opens a compiled app-code shared library beside the host executable (or package).
    /// When `expected` is `Some`, verifies the file's SHA-256 before loading it.
    pub fn open_file(
        path: &Path,
        expected: Option<[u8; 32]>,
        plan: &Plan,
        http: bool,
        identity: impl Into<DesktopServiceConfig>,
    ) -> Result<Self, String> {
        let file = expected.map(|sha| verify_file(path, sha)).transpose()?;
        let app = load_entry(path)?;
        let mut opened = Self::open_linked(app, plan, http, identity)?;
        opened._file = file;
        Ok(opened)
    }

    /// Opens compiled app libraries from a static [`AppLibraries`] table, composing network,
    /// sockets, packages, platform handles, and any enabled desktop services in one opener.
    pub fn open_linked(
        app: &'static AppLibraries,
        plan: &Plan,
        http: bool,
        identity: impl Into<DesktopServiceConfig>,
    ) -> Result<Self, String> {
        let mut cfg = identity.into();
        let life_pusher = cfg.life_pusher.clone();
        let mailbox: Arc<Mutex<Weak<Mailbox>>> = Arc::default();
        let platform_main: DesktopPlatformMainSlot = cfg.platform_main.clone();
        cfg.platform_main = platform_main.clone();
        let package_host: DesktopPackageSlot = Arc::default();
        let wake_target = mailbox.clone();
        let mut libraries = Libraries::new(move || {
            let weak = wake_target
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(mb) = weak.upgrade() {
                mb.wake();
            }
        });
        if http {
            #[cfg(feature = "app-code-http")]
            {
                let make_client: Arc<exact_library_session::network::MakeClient> =
                    Arc::new(crate::library_http::open_client);
                let make_ws: Arc<exact_library_session::sockets::MakeSocketClient> =
                    Arc::new(crate::library_http::open_ws_client);
                let app_dir = crate::library_http::app_state_dir(&cfg.identity);
                let file_root = Some(app_dir.join("private"));
                let transfer_root = app_dir.join("transfers");
                // SAFETY: `app` points to static storage from `entry.c` or `AppLibraries::linked`.
                unsafe {
                    libraries.install(app, &abi::Platform::NONE, |grants| {
                        exact_library_session::sockets::SocketsBackend::validate_grants(grants)?;
                        let prepared = crate::app_code_services::prepare_desktop_services(
                            grants,
                            cfg.clone(),
                        )?;
                        let transfers = cfg
                            .identity
                            .transfers
                            .window(transfer_root.clone(), grants, make_client.clone())
                            .ok()
                            .map(|backend| {
                                backend as Arc<dyn exact_service_http::BackgroundTransferBackend>
                            });
                        let (make_http, http_closes) =
                            exact_library_session::network::Network::new_with_options(
                                grants,
                                make_client.clone(),
                                file_root.clone(),
                                transfers,
                            )?;
                        let grants_owned = grants.to_owned();
                        let ws_maker = make_ws.clone();
                        let ws_closes_slot: Arc<
                            Mutex<Option<exact_library_session::sockets::SocketCloses>>,
                        > = Arc::default();
                        let ws_closes_keep = ws_closes_slot.clone();
                        let pm = platform_main.clone();
                        let pkg = package_host.clone();
                        let make = move |replies: Replies| {
                            let base = make_http(replies.clone());
                            let mut bundle =
                                compose_desktop_services(base, replies.clone(), pm, pkg);
                            if let Ok((backend, ws_closes)) =
                                exact_library_session::sockets::SocketsBackend::new(
                                    &grants_owned,
                                    ws_maker,
                                    replies.clone(),
                                )
                            {
                                *ws_closes_keep.lock().unwrap_or_else(|e| e.into_inner()) =
                                    Some(ws_closes);
                                bundle = bundle.with_sockets(backend);
                            }
                            prepared.attach(bundle, replies)
                        };
                        Ok((make, (http_closes, ws_closes_slot)))
                    })?;
                }
            }
            #[cfg(not(feature = "app-code-http"))]
            {
                let _ = cfg;
                return Err(
                    "This host was built without HTTP support for compiled app code.".into(),
                );
            }
        } else {
            // SAFETY: `app` points to static storage from `entry.c` or `AppLibraries::linked`.
            unsafe {
                libraries.install(app, &abi::Platform::NONE, |grants| {
                    let prepared =
                        crate::app_code_services::prepare_desktop_services(grants, cfg.clone())?;
                    let pm = platform_main.clone();
                    let pkg = package_host.clone();
                    Ok((
                        move |replies: Replies| {
                            let bundle = compose_desktop_services(
                                NoNetwork(replies.clone()),
                                replies.clone(),
                                pm,
                                pkg,
                            );
                            prepared.attach(bundle, replies)
                        },
                        (),
                    ))
                })?;
            }
        }
        libraries.set_plan(plan);
        Ok(Self {
            libraries,
            mailbox,
            platform_main,
            package_host,
            dev_nav: None,
            _file: None,
            life_pusher,
        })
    }

    /// Runs one background task, `--background <source>`. No window opens, so the code sees an
    /// app in the background.
    pub fn run_headless(&mut self, source: &str) -> Result<Value, String> {
        self.life_pusher.set_window_active(false);
        self.run_source_blocking(source, &[], std::time::Duration::from_secs(600))
    }

    /// Runs one declared source and blocks until it answers or `timeout` elapses.
    ///
    /// A source that returns a `Table<Record>` (`Reply::CalledTable`) yields `Ok(Value::Unit)`,
    /// because a caller without a screen has no consumer for rendered table rows.
    pub fn run_source_blocking(
        &mut self,
        source: &str,
        args: &[u8],
        timeout: std::time::Duration,
    ) -> Result<Value, String> {
        if self.libraries.owner(source).is_none() {
            return Err(format!("No compiled app source named `{source}`"));
        }
        let wake_flag = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let wake_ref = wake_flag.clone();
        let mb = Arc::new(Mailbox::default());
        mb.wake_with(Box::new(move || {
            let (lock, cv) = &*wake_ref;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cv.notify_all();
        }));
        {
            let mut slot = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            *slot = Arc::downgrade(&mb);
        }
        let encoded_args = if args.is_empty() {
            Value::list(Vec::new()).to_bytes()
        } else {
            args.to_vec()
        };
        let mut calls = vec![Call {
            source: source.to_owned(),
            target: String::new(),
            args: encoded_args,
            capability: CallSlot {
                key: 1,
                cancelled: AtomicBool::new(false),
                stream_opened: AtomicBool::new(false),
                answer: None,
            },
        }];
        self.libraries.take(&mut calls, |c| c.key);
        let deadline = std::time::Instant::now() + timeout;
        loop {
            for (_slot, reply) in self.libraries.answers() {
                return match reply {
                    Reply::Called(Ok(bytes)) => {
                        Value::from_bytes(&bytes).map_err(|e| format!("{e:?}"))
                    }
                    Reply::Called(Err(err)) => Err(match err.source_code {
                        Some(code) => format!("{code}: {}", err.message),
                        None => err.message,
                    }),
                    Reply::CalledTable(_) => Ok(Value::Unit),
                    _ => Err("unexpected background reply".into()),
                };
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                self.cancel_call(1);
                return Err(format!("background source `{source}` timed out"));
            }
            let (lock, cv) = &*wake_flag;
            let mut ready = lock.lock().unwrap_or_else(|e| e.into_inner());
            if !*ready {
                let wait = deadline
                    .saturating_duration_since(now)
                    .min(std::time::Duration::from_millis(50));
                let (guard, _) = cv
                    .wait_timeout(ready, wait)
                    .unwrap_or_else(|e| e.into_inner());
                ready = guard;
            }
            *ready = false;
        }
    }

    pub fn life_pusher(&self) -> DesktopLifePusher {
        self.life_pusher.clone()
    }

    /// Installs the UI-thread platform-handles hook for this session's window.
    pub fn attach_platform_main(&self, hook: DesktopPlatformMainHook) {
        *self.platform_main.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    /// Connects this session's linked module `Gate` so compiled code can invoke device packages.
    pub fn set_package_host(&self, host: Arc<dyn DesktopPackageHost>) {
        *self.package_host.lock().unwrap_or_else(|e| e.into_inner()) = Some(host);
    }

    /// Persist and restore the router snapshot in `dir` across `exact dev` restarts.
    pub fn with_dev_nav(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.dev_nav = dir;
        self
    }

    pub fn dev_nav_dir(&self) -> Option<&Path> {
        self.dev_nav.as_deref()
    }

    /// Whether a compiled library owns the declared source `name`.
    pub fn answers(&self, name: &str) -> bool {
        self.libraries.owner(name).is_some()
    }

    /// Clones of the opened libraries, for sharing direct functions (`exact:app`, `exact:table`)
    /// with `app.ts`.
    pub fn libraries(&self) -> Vec<Library> {
        self.libraries.libraries()
    }

    #[cfg(feature = "provider-images")]
    pub fn add_decoders(
        &self,
        decoders: &mut std::collections::BTreeMap<String, exact_linux_api::providers::Decoder>,
    ) {
        use exact_linux_api::{own_dimensions, Raster};
        for (index, library) in self.libraries().iter().enumerate() {
            let Some(decoder) = library.image_decoder() else {
                continue;
            };
            let name = library
                .sources()
                .find_map(|s| {
                    s.strip_prefix("local/")?
                        .split_once('.')
                        .map(|(slug, _)| slug.to_owned())
                })
                .unwrap_or_else(|| format!("app-{index}"));
            decoders.insert(
                name,
                Arc::new(move |bytes, cover| {
                    Some(decoder.decode(bytes, cover)?.and_then(|picture| {
                        let (w, h) = picture.natural;
                        let (width, height) = picture.size;
                        own_dimensions(w, h)?;
                        own_dimensions(width, height)?;
                        Ok((
                            Raster {
                                width,
                                height,
                                rgba: picture.rgba,
                            },
                            picture.natural,
                        ))
                    }))
                }),
            );
        }
    }

    /// As `keep`, and gives app.ts the direct functions of these libraries.
    #[cfg(all(feature = "data-actor", feature = "app-code-direct"))]
    pub(crate) fn lending(
        &self,
        keep: impl crate::data_actor::Keep,
    ) -> impl crate::data_actor::Keep {
        let libraries = self.libraries();
        move |app: exact_js_ibex::IbexAppCarrier| {
            let app = keep(app)?;
            match libraries.is_empty() {
                true => Ok(app),
                false => app.with_direct_libraries(libraries.clone()),
            }
        }
    }

    /// Dispatches a call from raw plan bytes when a compiled library owns `source`, returning
    /// `Some(answer)` otherwise so another carrier (such as `app.ts`) can answer it.
    pub fn dispatch_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        if self.libraries.owner(source).is_none() {
            return Some(answer);
        }
        {
            let mut slot = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            if slot.strong_count() == 0 {
                *slot = Arc::downgrade(answer.mailbox());
            }
        }
        let slot = CallSlot {
            key: answer.key(),
            cancelled: AtomicBool::new(false),
            stream_opened: AtomicBool::new(false),
            answer: Some(answer),
        };
        let mut calls = vec![Call {
            source: source.to_owned(),
            target: String::new(),
            args: args.to_vec(),
            capability: slot,
        }];
        self.libraries.take(&mut calls, |c| c.key);
        None
    }

    pub fn cancel_call(&mut self, key: u64) {
        self.libraries.retain(|slot| {
            if slot.key == key {
                slot.cancelled.store(true, Ordering::Relaxed);
                false
            } else {
                true
            }
        });
    }

    pub fn drain_answers(&mut self, flush_latest: bool) {
        let mailbox = self
            .mailbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade();
        for (mut slot, reply) in self.libraries.answers() {
            let Some(answer) = slot.answer.take() else {
                continue;
            };
            match reply {
                Reply::Called(result) => answer.complete_quiet(result),
                Reply::CalledTable(table) => answer.complete_table_quiet(table),
                _ => {}
            }
        }
        if let Some(mb) = mailbox {
            self.libraries
                .drain_streams(flush_latest, |notice| match notice {
                    StreamNotice::Opened { cap, lossless } => {
                        cap.stream_opened.store(true, Ordering::Relaxed);
                        mb.put_quiet(Mail::Compiled(CompiledMail::StreamOpened {
                            call: cap.key,
                            lossless,
                        }));
                    }
                    StreamNotice::Sample {
                        cap,
                        sequence,
                        sample,
                    } => {
                        mb.put_quiet(Mail::Compiled(CompiledMail::StreamSample {
                            call: cap.key,
                            sequence,
                            sample,
                        }));
                    }
                    StreamNotice::Ended { cap } => {
                        mb.put_quiet(Mail::Compiled(CompiledMail::StreamEnded { call: cap.key }));
                    }
                    StreamNotice::Failed { cap, failure } => {
                        mb.put_quiet(Mail::Compiled(CompiledMail::StreamFailed {
                            call: cap.key,
                            failure,
                        }));
                    }
                });
            let refreshes = self.libraries.take_refreshes();
            if !refreshes.is_empty() {
                mb.put_quiet(Mail::Compiled(CompiledMail::Refresh(refreshes)));
            }
        }
    }

    pub fn has_pending_latest_streams(&self) -> bool {
        self.libraries.has_pending_latest_streams()
    }
}

impl Calls for AppCode {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.cancel_call(key);
    }

    fn call_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        self.dispatch_bytes(source, args, answer)
    }

    fn poll(&mut self) {
        self.drain_answers(false);
    }

    fn poll_frame(&mut self) {
        self.drain_answers(true);
    }

    fn has_pending_latest_streams(&self) -> bool {
        self.has_pending_latest_streams()
    }

    fn dev_nav_dir(&self) -> Option<&Path> {
        self.dev_nav.as_deref()
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.life_pusher.set_window_active(active);
    }

    fn attach_platform_main(&self, hook: DesktopPlatformMainHook) {
        self.attach_platform_main(hook);
    }

    fn call(&mut self, source: &str, _args: &[Value], answer: Answer) {
        answer.give(Err(format!("No compiled app source named `{source}`")));
    }
}

/// Combined carrier when both compiled app code (`app.rs`/`app.c`) and `app.ts` are present.
#[cfg(feature = "app-code-direct")]
pub struct ScriptWithAppCode<S: crate::worker::Requests = ()> {
    pub app_code: AppCode,
    pub script: crate::worker::Worker<false, S>,
}

#[cfg(feature = "app-code-direct")]
impl<S: crate::worker::Requests> std::panic::UnwindSafe for ScriptWithAppCode<S> {}

#[cfg(feature = "app-code-direct")]
impl<S: crate::worker::Requests> ScriptWithAppCode<S> {
    pub fn open(app_code: AppCode, plan: Plan, module: Vec<u8>, files: S) -> Result<Self, String> {
        let libs = app_code.libraries();
        let script = crate::worker::Worker::<false, S>::open_with_libraries(
            plan, module, None, files, libs,
        )?;
        Ok(Self { app_code, script })
    }
}

#[cfg(feature = "app-code-direct")]
impl<S: crate::worker::Requests> Calls for ScriptWithAppCode<S> {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.app_code.cancel_call(key);
        self.script.cancel(key);
    }

    fn call_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        self.app_code.dispatch_bytes(source, args, answer)
    }

    fn poll(&mut self) {
        self.app_code.drain_answers(false);
    }

    fn poll_frame(&mut self) {
        self.app_code.drain_answers(true);
    }

    fn has_pending_latest_streams(&self) -> bool {
        self.app_code.has_pending_latest_streams()
    }

    fn dev_nav_dir(&self) -> Option<&Path> {
        self.app_code.dev_nav_dir()
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.app_code.window_active(active);
    }

    fn attach_platform_main(&self, hook: DesktopPlatformMainHook) {
        self.app_code.attach_platform_main(hook);
    }

    #[cfg(feature = "app-http")]
    fn picked(&self, name: &str, copy: &Arc<File>, bytes: std::ops::Range<u64>) {
        self.script.picked(name, copy, bytes);
    }

    #[cfg(feature = "app-http")]
    fn revoke_files(&self) {
        self.script.revoke_files();
    }

    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        self.script.call(source, args, answer);
    }
}

/// Dev-only navigation snapshot persistence so `exact dev` restarts restore the current screen.
const DEV_NAV_FILE: &str = "dev-nav.bin";

pub fn read_dev_nav(dir: &Path) -> Option<Vec<u8>> {
    std::fs::read(dir.join(DEV_NAV_FILE)).ok()
}

pub fn write_dev_nav(dir: &Path, bytes: &[u8]) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = dir.join("dev-nav.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join(DEV_NAV_FILE));
    }
}

impl<
        C: Calls,
        H: crate::host::Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > crate::Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub fn export_nav_snapshot(&self) -> Option<Vec<u8>> {
        self.engine.export_nav_snapshot()
    }

    pub fn restore_nav_snapshot(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.engine.restore_nav_snapshot(bytes)?;
        self.settle()
    }
}

const _: fn() = || {
    fn assert_send<T: Send + std::panic::UnwindSafe>() {}
    assert_send::<AppCode>();
};

#[cfg(test)]
mod platform_main_tests {
    use super::*;
    use std::ffi::c_void;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    static CLOSURE_RAN: AtomicBool = AtomicBool::new(false);

    struct RawProbe {
        records: Vec<u8>,
        closure: Vec<u8>,
        views: Vec<abi::View>,
    }

    unsafe extern "C" fn run_cb(_: *mut c_void, _: *const abi::PlatformHandles) {
        CLOSURE_RAN.store(true, Ordering::SeqCst);
    }
    unsafe extern "C" fn drop_cb(_: *mut c_void) {}

    unsafe extern "C" fn open_probe(_: *const abi::Host) -> *mut c_void {
        Box::into_raw(Box::new(RawProbe {
            records: Vec::new(),
            closure: Vec::new(),
            views: Vec::new(),
        }))
        .cast()
    }

    unsafe extern "C" fn turn_probe(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        let state = &mut *app.cast::<RawProbe>();
        state.records.clear();
        state.views.clear();
        let ev = &*events;
        let bytes = if ev.records.data.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(ev.records.data, ev.records.length)
        };
        let mut out_items: Vec<Value> = Vec::new();
        if let Ok(Value::List(events_list)) = Value::from_bytes(bytes) {
            for val in events_list.iter() {
                let Value::List(fields) = val else { continue };
                let Some(Value::Number(kind)) = fields.first() else {
                    continue;
                };
                let k = *kind as u8;
                if k == abi::event::CALL {
                    let call_id = match fields.get(1) {
                        Some(Value::Number(n)) => *n,
                        _ => 1.0,
                    };
                    let raw = abi::MainClosureRaw {
                        run: run_cb,
                        drop_ctx: drop_cb,
                        user_data: std::ptr::null_mut(),
                    };
                    state.closure = std::slice::from_raw_parts(
                        (&raw as *const abi::MainClosureRaw).cast::<u8>(),
                        std::mem::size_of::<abi::MainClosureRaw>(),
                    )
                    .to_vec();
                    state.views.push(abi::View {
                        handle: 0,
                        bytes: abi::Bytes {
                            data: state.closure.as_ptr(),
                            length: state.closure.len(),
                        },
                    });
                    out_items.push(Value::list(vec![
                        Value::Number(f64::from(abi::work::PLATFORM_MAIN)),
                        Value::Number(call_id),
                        Value::Number(1.0),
                        Value::Number(0.0),
                    ]));
                } else if k == abi::event::PLATFORM_MAIN_RESULT {
                    let ok = matches!(fields.get(2), Some(Value::Bool(true)));
                    if ok {
                        out_items.push(Value::list(vec![
                            Value::Number(f64::from(abi::work::ANSWER)),
                            Value::Number(1.0),
                            Value::Unit,
                        ]));
                    } else {
                        let code = fields.get(3).and_then(|v| v.as_str()).unwrap_or("E_ERR");
                        let msg = fields.get(4).and_then(|v| v.as_str()).unwrap_or("failed");
                        out_items.push(Value::list(vec![
                            Value::Number(f64::from(abi::work::FAIL)),
                            Value::Number(1.0),
                            Value::str(code),
                            Value::str(msg),
                        ]));
                    }
                }
            }
        }
        state.records = Value::list(out_items).to_bytes();
        (*work).records = abi::Bytes {
            data: state.records.as_ptr(),
            length: state.records.len(),
        };
        (*work).views = state.views.as_ptr();
        (*work).view_count = state.views.len();
        0
    }

    unsafe extern "C" fn release_probe(_: *mut c_void) {}
    unsafe extern "C" fn close_probe(app: *mut c_void) {
        drop(Box::from_raw(app.cast::<RawProbe>()));
    }

    extern "C" fn probe_entry(_: *const abi::Platform) -> *const abi::Library {
        static EXPORTS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let exports = EXPORTS.get_or_init(|| {
            Value::list(vec![Value::list(vec![
                Value::Number(f64::from(abi::export::SOURCE)),
                Value::str("run_main"),
                Value::str(""),
            ])])
            .to_bytes()
        });
        static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
        LIB.get_or_init(|| abi::Library {
            version: abi::VERSION,
            size: std::mem::size_of::<abi::Library>() as u32,
            exports: abi::Bytes {
                data: exports.as_ptr(),
                length: exports.len(),
            },
            functions: std::ptr::null(),
            function_count: 0,
            open: open_probe,
            turn: turn_probe,
            release: release_probe,
            close: close_probe,
            drop_view: None,
        })
    }

    #[test]
    fn desktop_platform_main_without_hook_refuses_and_stop_cancels_queued() {
        static ENTRIES: [abi::Entry; 1] = [probe_entry];
        let app = AppLibraries::linked(&ENTRIES, "");

        // 1. Fault #4: without a main-loop hook, MUST refuse with E_UNAVAILABLE instead of running.
        CLOSURE_RAN.store(false, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel::<()>();
        let mut libs = Libraries::<u64>::new(move || {
            let _ = tx.send(());
        });
        let empty_slot: DesktopPlatformMainSlot = Arc::default();
        unsafe {
            libs.install(&app, &abi::Platform::NONE, |_| {
                let s = empty_slot.clone();
                Ok((
                    move |replies: Replies| {
                        ServiceBundle::new(NoNetwork(replies.clone()), replies)
                            .with_platform_main(DesktopPlatformMainBackend::new(s))
                    },
                    (),
                ))
            })
            .unwrap();
        }
        assert!(libs.ask(1, 1, "run_main", Value::list(vec![]).to_bytes()));
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut reply = None;
        while reply.is_none() && Instant::now() < deadline {
            for (id, rep) in libs.answers() {
                if id == 1 {
                    reply = Some(rep);
                }
            }
            if reply.is_none() {
                let _ = rx.recv_timeout(Duration::from_millis(10));
            }
        }
        drop(libs);
        assert!(
            !CLOSURE_RAN.load(Ordering::SeqCst),
            "DesktopPlatformMainBackend without hook MUST NOT run closure on turn thread"
        );
        match reply.expect("expected refusal reply") {
            Reply::Called(Err(fail)) => assert_eq!(fail.failure_code(), "E_UNAVAILABLE"),
            other => panic!("expected E_UNAVAILABLE, got {other:?}"),
        }

        // 2. Fault #9: stop(token) must prevent a queued closure from running.
        CLOSURE_RAN.store(false, Ordering::SeqCst);
        let queued: Arc<Mutex<Vec<(MainClosure, DesktopPlatformMainDone)>>> = Arc::default();
        let (q_tx, q_rx) = mpsc::channel::<()>();
        let q_c = queued.clone();
        let hook: DesktopPlatformMainHook = Arc::new(move |c, done| {
            q_c.lock().unwrap().push((c, done));
            let _ = q_tx.send(());
        });
        let slot: DesktopPlatformMainSlot = Arc::new(Mutex::new(Some(hook)));
        let (tx2, _rx2) = mpsc::channel::<()>();
        let mut libs2 = Libraries::<u64>::new(move || {
            let _ = tx2.send(());
        });
        unsafe {
            libs2
                .install(&app, &abi::Platform::NONE, |_| {
                    let s = slot.clone();
                    Ok((
                        move |replies: Replies| {
                            ServiceBundle::new(NoNetwork(replies.clone()), replies)
                                .with_platform_main(DesktopPlatformMainBackend::new(s))
                        },
                        (),
                    ))
                })
                .unwrap();
        }
        assert!(libs2.ask(1, 1, "run_main", Value::list(vec![]).to_bytes()));
        q_rx.recv_timeout(Duration::from_secs(2))
            .expect("closure should queue on desktop hook");
        libs2.retain(|_| false);
        std::thread::sleep(Duration::from_millis(50));
        for (c, done) in queued.lock().unwrap().drain(..) {
            let handles = abi::PlatformHandles::empty(abi::platform_kind::LINUX);
            c.run_with(&handles);
            done(Ok(()));
        }
        drop(libs2);
        assert!(
            !CLOSURE_RAN.load(Ordering::SeqCst),
            "DesktopPlatformMainBackend::stop must stop a queued closure from running"
        );
    }

    #[test]
    fn desktop_ordinary_poll_holds_latest_stream_samples_until_frame_flush() {
        // Build a minimal raw library that opens a latest-value stream and emits a sample on CALL.
        unsafe extern "C" fn open_s(_: *const abi::Host) -> *mut c_void {
            Box::into_raw(Box::new(Vec::<u8>::new())).cast()
        }
        unsafe extern "C" fn turn_s(
            app: *mut c_void,
            events: *const abi::Batch,
            work: *mut abi::Batch,
        ) -> i32 {
            let records = &mut *app.cast::<Vec<u8>>();
            records.clear();
            let ev = &*events;
            let bytes = if ev.records.data.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(ev.records.data, ev.records.length)
            };
            let mut out = Vec::new();
            if let Ok(Value::List(list)) = Value::from_bytes(bytes) {
                for item in list.iter() {
                    if let Value::List(f) = item {
                        if matches!(f.first(), Some(Value::Number(k)) if *k as u8 == abi::event::CALL)
                        {
                            let id = f.get(1).cloned().unwrap_or(Value::Number(1.0));
                            out.push(Value::list(vec![
                                Value::Number(f64::from(abi::work::STREAM_OPEN)),
                                id.clone(),
                                Value::Number(f64::from(abi::stream_kind::LATEST)),
                                Value::Number(1.0),
                            ]));
                            out.push(Value::list(vec![
                                Value::Number(f64::from(abi::work::STREAM_EMIT)),
                                id,
                                Value::Number(42.0),
                            ]));
                        }
                    }
                }
            }
            *records = Value::list(out).to_bytes();
            (*work).records = abi::Bytes {
                data: records.as_ptr(),
                length: records.len(),
            };
            (*work).views = std::ptr::null();
            (*work).view_count = 0;
            0
        }
        unsafe extern "C" fn rel_s(_: *mut c_void) {}
        unsafe extern "C" fn close_s(app: *mut c_void) {
            drop(Box::from_raw(app.cast::<Vec<u8>>()));
        }
        extern "C" fn stream_entry(_: *const abi::Platform) -> *const abi::Library {
            static EXPORTS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
            let exports = EXPORTS.get_or_init(|| {
                Value::list(vec![Value::list(vec![
                    Value::Number(f64::from(abi::export::SOURCE)),
                    Value::str("prices"),
                    Value::str(""),
                ])])
                .to_bytes()
            });
            static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
            LIB.get_or_init(|| abi::Library {
                version: abi::VERSION,
                size: std::mem::size_of::<abi::Library>() as u32,
                exports: abi::Bytes {
                    data: exports.as_ptr(),
                    length: exports.len(),
                },
                functions: std::ptr::null(),
                function_count: 0,
                open: open_s,
                turn: turn_s,
                release: rel_s,
                close: close_s,
                drop_view: None,
            })
        }
        static ENTRIES: [abi::Entry; 1] = [stream_entry];
        let app: &'static AppLibraries = Box::leak(Box::new(AppLibraries::linked(&ENTRIES, "")));
        let plan = exact_plan::builder::PlanBuilder::new(0, 0)
            .finish()
            .unwrap();
        let mb = Arc::new(Mailbox::default());
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        mb.wake_with(Box::new(move || {
            let _ = wake_tx.send(());
        }));
        let mut app_code = AppCode::open_linked(
            app,
            &plan,
            false,
            AppIdentity::new("test.desktop.streams", false),
        )
        .unwrap();
        let ans = Answer::to(1, mb.clone());
        assert!(app_code
            .dispatch_bytes("prices", &Value::list(vec![]).to_bytes(), ans)
            .is_none());

        // Wait for the library to emit StreamOpen + StreamEmit, then run ordinary `poll()`.
        let _ = wake_rx.recv_timeout(Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(30));
        app_code.poll();
        let items = mb.take(true);
        let saw_opened = items.iter().any(|m| {
            matches!(
                m,
                Mail::Compiled(CompiledMail::StreamOpened { call: 1, .. })
            )
        });
        let saw_sample = items.iter().any(|m| {
            matches!(
                m,
                Mail::Compiled(CompiledMail::StreamSample { call: 1, .. })
            )
        });
        assert!(
            saw_opened,
            "StreamOpened must go immediately on ordinary poll"
        );
        assert!(
            !saw_sample,
            "latest-value sample MUST NOT flush on ordinary poll() before a display frame"
        );
        assert!(app_code.has_pending_latest_streams());
        app_code.poll_frame();
        let frame_items = mb.take(true);
        assert!(
            frame_items.iter().any(|m| matches!(
                m,
                Mail::Compiled(CompiledMail::StreamSample { call: 1, .. })
            )),
            "poll_frame() must flush the coalesced latest-value sample"
        );
        assert!(!app_code.has_pending_latest_streams());
    }
}
