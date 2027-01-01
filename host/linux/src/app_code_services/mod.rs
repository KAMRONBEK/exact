//! Per-session desktop services (`timers`, `life`, `secrets`, `files`, `background`) for compiled
//! app code on Linux and Windows (LLP 1279 step 5d, P9, P12).

#[cfg(feature = "app-code-secrets")]
pub mod crypto_util;
#[cfg(all(target_os = "linux", feature = "app-code-background"))]
pub mod linux_background;
#[cfg(all(
    target_os = "linux",
    any(
        feature = "app-code-life",
        feature = "app-code-secrets",
        feature = "app-code-files"
    )
))]
pub mod linux_dbus;
#[cfg(all(target_os = "linux", feature = "app-code-files"))]
pub mod linux_files;
#[cfg(all(target_os = "linux", feature = "app-code-life"))]
pub mod linux_life;
#[cfg(all(target_os = "linux", feature = "app-code-secrets"))]
pub mod linux_secrets;
#[cfg(all(target_os = "linux", feature = "app-code-secrets"))]
pub mod linux_tpm;
#[cfg(all(any(target_os = "linux", windows), feature = "app-code-secrets"))]
pub mod tpm2_wire;
#[cfg(all(windows, feature = "app-code-background"))]
pub mod windows_background;
#[cfg(all(windows, feature = "app-code-files"))]
pub mod windows_files;
#[cfg(all(windows, feature = "app-code-life"))]
pub mod windows_life;
#[cfg(all(windows, feature = "app-code-secrets"))]
pub mod windows_secrets;

pub use exact_library_session as library_session;
use exact_library_session::{services::ServiceBundle, LifeEvent, Replies, Services};
#[cfg(feature = "app-code-files")]
pub use exact_service_files as service_files;
#[cfg(feature = "app-code-secrets")]
pub use exact_service_secrets as service_secrets;
#[cfg(feature = "app-code-timers")]
pub use exact_service_timers as service_timers;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug)]
struct CombinedLifeState {
    window_active: bool,
    system_awake: bool,
    session_unlocked: bool,
    last_foreground: bool,
}

impl CombinedLifeState {
    fn transition(&mut self) -> Option<LifeEvent> {
        let next = self.window_active && self.system_awake && self.session_unlocked;
        if next == self.last_foreground {
            return None;
        }
        self.last_foreground = next;
        let kind = if next {
            exact_library_session::abi::life_kind::FOREGROUND
        } else {
            exact_library_session::abi::life_kind::BACKGROUND
        };
        Some(LifeEvent { kind, task_id: 0 })
    }
}

/// Thread-safe handle combining window visibility/focus with system sleep and session-lock state
/// in one place and pushing `LifeEvent`s to every installed library in a session (P12).
#[derive(Clone)]
pub struct DesktopLifePusher {
    inner: Arc<Mutex<(CombinedLifeState, Vec<Replies>)>>,
}

impl Default for DesktopLifePusher {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for DesktopLifePusher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopLifePusher").finish()
    }
}

impl DesktopLifePusher {
    pub fn new() -> Self {
        let init = CombinedLifeState {
            window_active: true,
            system_awake: true,
            session_unlocked: true,
            last_foreground: true,
        };
        Self {
            inner: Arc::new(Mutex::new((init, Vec::new()))),
        }
    }

    pub fn register(&self, replies: Replies) {
        let mut inner = lock(&self.inner);
        if !inner.0.last_foreground {
            replies.push_life(
                None,
                LifeEvent {
                    kind: exact_library_session::abi::life_kind::BACKGROUND,
                    task_id: 0,
                },
            );
        }
        inner.1.push(replies);
    }

    pub fn set_window_active(&self, active: bool) -> Option<LifeEvent> {
        self.update_state(|st| st.window_active = active)
    }

    pub fn set_system_awake(&self, awake: bool) -> Option<LifeEvent> {
        self.update_state(|st| st.system_awake = awake)
    }

    pub fn set_session_unlocked(&self, unlocked: bool) -> Option<LifeEvent> {
        self.update_state(|st| st.session_unlocked = unlocked)
    }

    pub fn is_foreground(&self) -> bool {
        lock(&self.inner).0.last_foreground
    }

    pub fn push_event(&self, opening: Option<u64>, event: LifeEvent) {
        for replies in &lock(&self.inner).1 {
            replies.push_life(opening, event);
        }
    }

    fn update_state(&self, edit: impl FnOnce(&mut CombinedLifeState)) -> Option<LifeEvent> {
        let mut inner = lock(&self.inner);
        edit(&mut inner.0);
        let event = inner.0.transition()?;
        for replies in &inner.1 {
            replies.push_life(None, event);
        }
        Some(event)
    }
}

/// Identity of the desktop app opening compiled app code (`app.id` and `dev`).
#[derive(Clone, Debug)]
pub struct AppIdentity {
    pub id: String,
    pub dev: bool,
    /// Desktop launchers clone this identity for each window of the same app.
    #[cfg(feature = "app-code-http")]
    pub(crate) transfers: Arc<crate::library_http::transfers::Journal>,
}

impl Eq for AppIdentity {}

impl PartialEq for AppIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.dev == other.dev
    }
}

impl AppIdentity {
    pub fn new(id: impl Into<String>, dev: bool) -> Self {
        Self {
            id: id.into(),
            dev,
            #[cfg(feature = "app-code-http")]
            transfers: Arc::default(),
        }
    }
}

/// Canonical per-app data folder via `exact_linux_api::app_dir`.
pub fn app_data_dir(identity: &AppIdentity) -> PathBuf {
    #[cfg(all(windows, feature = "app-code-files"))]
    if std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .is_none()
    {
        return exact_linux_api::app_dir(
            &windows_files::known_local_app_data().join("Exact"),
            &identity.id,
            identity.dev,
        );
    }
    exact_linux_api::desktop_app_dir(&identity.id, identity.dev)
}

#[derive(Clone)]
pub struct DesktopServiceConfig {
    pub identity: AppIdentity,
    pub exe_path: Option<PathBuf>,
    pub assets_dir: Option<PathBuf>,
    pub life_pusher: DesktopLifePusher,
    pub platform_main: crate::app_code::DesktopPlatformMainSlot,
}

impl std::fmt::Debug for DesktopServiceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopServiceConfig")
            .field("identity", &self.identity)
            .field("exe_path", &self.exe_path)
            .field("assets_dir", &self.assets_dir)
            .finish()
    }
}

impl DesktopServiceConfig {
    pub fn new(identity: AppIdentity) -> Self {
        let exe_path = std::env::current_exe().ok();
        let assets_dir = exe_path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|d| d.join("assets"))
            .filter(|d| d.is_dir());
        Self {
            identity,
            exe_path,
            assets_dir,
            life_pusher: DesktopLifePusher::new(),
            platform_main: Arc::default(),
        }
    }

    pub fn with_exe(mut self, exe: PathBuf) -> Self {
        self.exe_path = Some(exe);
        self
    }

    pub fn with_assets(mut self, assets: PathBuf) -> Self {
        self.assets_dir = Some(assets);
        self
    }
}

impl From<AppIdentity> for DesktopServiceConfig {
    fn from(identity: AppIdentity) -> Self {
        Self::new(identity)
    }
}

pub struct PreparedDesktopServices {
    config: DesktopServiceConfig,
    grants: String,
    #[cfg(all(any(target_os = "linux", windows), feature = "app-code-secrets"))]
    granted_secrets: Arc<exact_service_secrets::native::GrantedSecrets>,
}

pub fn prepare_desktop_services(
    grants: &str,
    config: DesktopServiceConfig,
) -> Result<PreparedDesktopServices, String> {
    #[cfg(all(any(target_os = "linux", windows), feature = "app-code-secrets"))]
    let granted_secrets = {
        let dir = app_data_dir(&config.identity);
        #[cfg(target_os = "linux")]
        let (store, keys) = (
            Arc::new(linux_secrets::LinuxSecretServiceStore::new(
                config.identity.id.clone(),
                config.identity.dev,
            )),
            Arc::new(linux_tpm::LinuxTpmKeyStore::new(
                config.identity.id.clone(),
                dir.join("tpm2"),
            )),
        );
        #[cfg(windows)]
        let (store, keys) = (
            Arc::new(windows_secrets::WindowsSecretStore::new_with_platform(
                config.identity.id.clone(),
                config.identity.dev,
                dir.join("dpapi-secrets"),
                config.platform_main.clone(),
            )),
            Arc::new(
                windows_secrets::WindowsTpmKeyStore::new_in_dir_with_platform(
                    config.identity.id.clone(),
                    config.identity.dev,
                    dir.join("tpm2"),
                    config.platform_main.clone(),
                ),
            ),
        );
        Arc::new(exact_service_secrets::native::GrantedSecrets::new(
            grants,
            std::collections::BTreeSet::new(),
            store,
            keys,
        )?)
    };
    Ok(PreparedDesktopServices {
        config,
        grants: grants.to_owned(),
        #[cfg(all(any(target_os = "linux", windows), feature = "app-code-secrets"))]
        granted_secrets,
    })
}

impl PreparedDesktopServices {
    #[allow(unused_mut)]
    pub fn attach<H: Services>(
        self,
        mut bundle: ServiceBundle<H>,
        replies: Replies,
    ) -> ServiceBundle<H> {
        let (id, dev) = (&self.config.identity.id, self.config.identity.dev);
        self.config.life_pusher.register(replies.clone());
        #[cfg(feature = "app-code-timers")]
        {
            bundle = bundle.with_timers(exact_library_session::services::OsTimerBackend::new(
                replies.clone(),
            ));
        }
        #[cfg(all(target_os = "linux", feature = "app-code-life"))]
        {
            bundle = bundle.with_life(linux_life::LinuxLifeBackend::new(
                id.clone(),
                replies.clone(),
                self.config.life_pusher.clone(),
            ));
        }
        #[cfg(all(windows, feature = "app-code-life"))]
        {
            bundle = bundle.with_life(windows_life::WindowsLifeBackend::new(
                id.clone(),
                replies.clone(),
                self.config.life_pusher.clone(),
            ));
        }
        #[cfg(all(any(target_os = "linux", windows), feature = "app-code-secrets"))]
        {
            bundle = bundle.with_secrets(
                exact_library_session::services::NativeSecretBackend::new(self.granted_secrets),
            );
        }
        #[cfg(all(any(target_os = "linux", windows), feature = "app-code-files"))]
        {
            #[cfg(target_os = "linux")]
            let (folders, picker) = (
                linux_files::xdg_app_folders(id, dev, self.config.assets_dir.clone()),
                Arc::new(linux_files::LinuxPortalPicker::new_with_platform(
                    id.clone(),
                    self.config.platform_main.clone(),
                )),
            );
            #[cfg(windows)]
            let (folders, picker) = (
                windows_files::windows_app_folders(id, dev, self.config.assets_dir.clone()),
                Arc::new(windows_files::WindowsFilePicker::new_with_platform(
                    self.config.platform_main.clone(),
                )),
            );
            let assets = Arc::new(exact_service_files::DirAssetBackend::new(
                folders.assets.clone(),
            ));
            bundle = bundle.with_files(exact_library_session::services::NativeFileBackend::new(
                folders,
                assets,
                picker,
                replies.clone(),
            ));
        }
        #[cfg(all(target_os = "linux", feature = "app-code-background"))]
        {
            bundle = bundle.with_background(linux_background::LinuxSystemdBackgroundBackend::new(
                &self.grants,
                id.clone(),
                dev,
                self.config.exe_path.clone(),
            ));
        }
        #[cfg(all(windows, feature = "app-code-background"))]
        {
            bundle = bundle.with_background(windows_background::WindowsTaskSchedulerBackend::new(
                &self.grants,
                id.clone(),
                dev,
                self.config.exe_path.clone(),
            ));
        }
        let _ = (&self.grants, id, dev);
        bundle
    }
}

#[cfg(all(any(target_os = "linux", windows), feature = "app-code-life"))]
pub(super) struct DesktopLifeTasks<G> {
    pub(super) tasks: Mutex<std::collections::BTreeMap<u64, (u64, Option<G>)>>,
    pub(super) replies: Replies,
    pub(super) life_pusher: DesktopLifePusher,
}

#[cfg(all(any(target_os = "linux", windows), feature = "app-code-life"))]
impl<G> DesktopLifeTasks<G> {
    pub(super) fn new(replies: Replies, life_pusher: DesktopLifePusher) -> Arc<Self> {
        Arc::new(Self {
            tasks: Mutex::default(),
            replies,
            life_pusher,
        })
    }

    pub(super) fn insert(&self, task_id: u64, opening: u64, guard: Option<G>) {
        lock(&self.tasks).insert(task_id, (opening, guard));
    }

    pub(super) fn end_task(&self, opening: u64, task_id: u64) {
        let mut tasks = lock(&self.tasks);
        if tasks.get(&task_id).is_some_and(|(o, _)| *o == opening) {
            tasks.remove(&task_id);
        }
    }

    pub(super) fn close_opening(&self, opening: u64) {
        lock(&self.tasks).retain(|_, (o, _)| *o != opening);
    }

    pub(super) fn emit_suspend(&self) {
        let expiring: Vec<_> = lock(&self.tasks)
            .iter()
            .map(|(&id, (o, _))| (*o, id))
            .collect();
        for (opening, task_id) in expiring {
            self.replies.push_life(
                Some(opening),
                LifeEvent {
                    kind: exact_library_session::abi::life_kind::TASK_EXPIRING,
                    task_id,
                },
            );
        }
        self.life_pusher.set_system_awake(false);
    }
}

pub fn clean_background_schedules(app_id: &str, dev: bool) -> Result<usize, String> {
    exact_linux_api::bg_names::clean_app_schedules(app_id, dev)
}

#[cfg(all(
    any(target_os = "linux", windows),
    any(feature = "app-code-files", feature = "app-code-secrets")
))]
pub(super) mod cancel_tracker {
    use super::lock;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Mutex,
    };

    pub(in crate::app_code_services) struct CancelTracker<T> {
        inner: Mutex<(BTreeMap<(u64, u64), T>, BTreeSet<(u64, u64)>)>,
    }

    impl<T> Default for CancelTracker<T> {
        fn default() -> Self {
            Self {
                inner: Mutex::default(),
            }
        }
    }

    impl<T> CancelTracker<T> {
        pub(in crate::app_code_services) fn begin(&self, op: u64, req: u64, handle: T) -> bool {
            if (op, req) == (0, 0) {
                return true;
            }
            let mut st = lock(&self.inner);
            if st.1.remove(&(op, req)) {
                return false;
            }
            st.0.insert((op, req), handle);
            true
        }

        pub(in crate::app_code_services) fn finish(&self, op: u64, req: u64) {
            if (op, req) != (0, 0) {
                let mut st = lock(&self.inner);
                st.0.remove(&(op, req));
                st.1.remove(&(op, req));
            }
        }

        pub(in crate::app_code_services) fn cancel(&self, op: u64, req: u64, f: impl FnOnce(T)) {
            if (op, req) == (0, 0) {
                return;
            }
            let hit = {
                let mut st = lock(&self.inner);
                let h = st.0.remove(&(op, req));
                if h.is_none() {
                    st.1.insert((op, req));
                }
                h
            };
            if let Some(h) = hit {
                f(h);
            }
        }

        pub(in crate::app_code_services) fn cancel_opening(
            &self,
            opening: u64,
            mut f: impl FnMut(T),
        ) {
            let doomed: Vec<_> = {
                let mut st = lock(&self.inner);
                st.1.retain(|(op, _)| *op != opening);
                let keys: Vec<_> =
                    st.0.keys()
                        .copied()
                        .filter(|&(op, _)| op == opening)
                        .collect();
                keys.into_iter().filter_map(|k| st.0.remove(&k)).collect()
            };
            for h in doomed {
                f(h);
            }
        }
    }
}

#[cfg(all(any(target_os = "linux", windows), feature = "app-code-files"))]
pub(super) mod pick_state {
    use super::cancel_tracker::CancelTracker;
    use base64::Engine;
    use exact_service_files::{FileError, PickedItem};
    use serde_json::Value as JsonValue;
    use std::{
        collections::BTreeMap,
        path::PathBuf,
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
    };

    pub(in crate::app_code_services) fn encode_bookmark(
        v: &JsonValue,
    ) -> Result<String, FileError> {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let bytes = serde_json::to_vec(v)
            .map_err(|e| FileError::new("E_IO", format!("encode bookmark: {e}")))?;
        Ok(b64.encode(bytes))
    }

    pub(in crate::app_code_services) fn decode_bookmark(
        raw: &str,
        label: &str,
    ) -> Result<JsonValue, FileError> {
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(raw)
            .map_err(|_| FileError::new("E_INVALID", format!("invalid {label} bookmark")))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| FileError::new("E_INVALID", format!("malformed {label} bookmark")))
    }

    pub(in crate::app_code_services) fn make_picked_item(
        path: PathBuf,
        bookmark: String,
        lease_id: u64,
    ) -> PickedItem {
        let is_dir = path.is_dir();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        PickedItem {
            lease_id,
            bookmark,
            name,
            is_dir,
            path: Some(path),
            fd: None,
        }
    }

    pub(in crate::app_code_services) struct PickBookkeeping<T> {
        next_lease: AtomicU64,
        leases: Mutex<BTreeMap<u64, PathBuf>>,
        pub(in crate::app_code_services) cancels: CancelTracker<T>,
    }

    impl<T> Default for PickBookkeeping<T> {
        fn default() -> Self {
            Self {
                next_lease: AtomicU64::new(0),
                leases: Mutex::default(),
                cancels: CancelTracker::default(),
            }
        }
    }

    impl<T> PickBookkeeping<T> {
        pub(in crate::app_code_services) fn begin(
            &self,
            op: u64,
            req: u64,
            handle: T,
        ) -> Result<(), FileError> {
            self.cancels
                .begin(op, req, handle)
                .then_some(())
                .ok_or_else(|| FileError::new("E_CANCELLED", "file picker cancelled"))
        }

        pub(in crate::app_code_services) fn open_lease(
            &self,
            path: PathBuf,
            bookmark: &str,
        ) -> Result<PickedItem, FileError> {
            if !path.exists() {
                return Err(FileError::new(
                    "E_NOT_FOUND",
                    format!("picked item `{}` no longer exists", path.display()),
                ));
            }
            let lease_id = self.next_lease.fetch_add(1, Ordering::Relaxed) + 1;
            super::lock(&self.leases).insert(lease_id, path.clone());
            Ok(make_picked_item(path, bookmark.to_owned(), lease_id))
        }

        pub(in crate::app_code_services) fn release_lease(&self, lease_id: u64) {
            super::lock(&self.leases).remove(&lease_id);
        }
    }
}

#[cfg(all(any(target_os = "linux", windows), feature = "app-code-background"))]
mod bg_worker {
    use exact_library_session::{
        abi::bg_action as act, services::BackgroundBackend, BgReply, BgRequest, Replies,
        ServiceError, ServiceReply, Token,
    };
    use exact_plan::Value;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::{mpsc, Arc, Mutex},
    };

    pub(in crate::app_code_services) fn check_no_control_chars(
        label: &str,
        raw: &str,
    ) -> Result<(), ServiceError> {
        if raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(ServiceError::new(
                "E_INVALID",
                format!("{label} must not contain control characters or line breaks"),
            ));
        }
        Ok(())
    }

    pub struct BgTaskSpec<'a> {
        pub task_id: &'a str,
        pub source: &'a str,
        pub earliest_ms: Option<u64>,
        pub one_shot: bool,
        pub req_net: bool,
        pub req_power: bool,
    }

    pub trait DesktopBgOps: Send + 'static {
        fn thread_name(&self) -> &'static str;
        fn availability(&self) -> (&'static str, String);
        fn schedule(&self, spec: &BgTaskSpec<'_>) -> Result<(), ServiceError>;
        fn remove(&self, task_id: &str) -> Result<(), ServiceError>;
    }

    enum BgJob {
        Availability(Token, Replies),
        Schedule(
            Token,
            String,
            Option<String>,
            Option<u64>,
            bool,
            bool,
            Replies,
        ),
        Unregister(Token, String, Replies),
    }

    fn run_bg_worker<O: DesktopBgOps>(
        ops: O,
        cancelled: Arc<Mutex<BTreeSet<(u64, u64)>>>,
        rx: mpsc::Receiver<BgJob>,
    ) {
        let is_cancelled =
            |tok: Token| super::lock(&cancelled).remove(&(tok.opening(), tok.request_id()));
        let mut sources = BTreeMap::<String, String>::new();
        while let Ok(job) = rx.recv() {
            match job {
                BgJob::Availability(tok, r) if !is_cancelled(tok) => {
                    let (lt, why) = ops.availability();
                    if !is_cancelled(tok) {
                        let value = Value::list(vec![Value::str(lt), Value::str(&why)]).to_bytes();
                        r.give_service(tok, ServiceReply::Bg(Ok(BgReply { value })));
                    }
                }
                BgJob::Schedule(tok, tid, src, earliest_ms, req_net, req_power, r)
                    if !is_cancelled(tok) =>
                {
                    let (one_shot, src_res) = match src {
                        Some(s) => {
                            sources.insert(tid.clone(), s.clone());
                            (false, Ok(s))
                        }
                        None => (
                            true,
                            sources.get(&tid).cloned().ok_or_else(|| {
                                ServiceError::new(
                                    "E_NOT_FOUND",
                                    format!("background task `{tid}` is not registered"),
                                )
                            }),
                        ),
                    };
                    let res = src_res.and_then(|s| {
                        ops.schedule(&BgTaskSpec {
                            task_id: &tid,
                            source: &s,
                            earliest_ms,
                            one_shot,
                            req_net,
                            req_power,
                        })
                        .map(|()| BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    });
                    if !is_cancelled(tok) {
                        r.give_service(tok, ServiceReply::Bg(res));
                    }
                }
                BgJob::Unregister(tok, tid, r) => {
                    sources.remove(&tid);
                    let res = ops.remove(&tid).map(|()| BgReply {
                        value: Value::Unit.to_bytes(),
                    });
                    if !is_cancelled(tok) {
                        r.give_service(tok, ServiceReply::Bg(res));
                    }
                }
                _ => {}
            }
        }
    }

    pub struct DesktopBgBackend<O: DesktopBgOps> {
        permitted: bool,
        ops: Option<O>,
        cancelled: Arc<Mutex<BTreeSet<(u64, u64)>>>,
        worker_tx: Option<mpsc::Sender<BgJob>>,
    }

    impl<O: DesktopBgOps> DesktopBgBackend<O> {
        pub(in crate::app_code_services) fn from_ops(grants: &str, ops: O) -> Self {
            Self {
                permitted: grants
                    .lines()
                    .any(|l| l.split_whitespace().next() == Some("background.sync")),
                ops: Some(ops),
                cancelled: Arc::default(),
                worker_tx: None,
            }
        }

        fn opt_ms(v: Option<&Value>) -> Option<u64> {
            match v {
                Some(Value::Option(Some(i))) => match i.as_ref() {
                    Value::Number(n) if *n >= 0.0 => Some(*n as u64),
                    _ => None,
                },
                _ => None,
            }
        }

        fn sender(&mut self) -> Result<&mpsc::Sender<BgJob>, ServiceError> {
            if self.worker_tx.is_none() {
                let ops = self.ops.take().ok_or_else(|| {
                    ServiceError::new("E_UNAVAILABLE", "background worker exited")
                })?;
                let ((tx, rx), cancelled) = (mpsc::channel(), self.cancelled.clone());
                std::thread::Builder::new()
                    .name(ops.thread_name().into())
                    .spawn(move || run_bg_worker(ops, cancelled, rx))
                    .map_err(|e| {
                        ServiceError::new("E_IO", format!("spawn background worker: {e}"))
                    })?;
                self.worker_tx = Some(tx);
            }
            Ok(self.worker_tx.as_ref().unwrap())
        }
    }

    impl<O: DesktopBgOps> BackgroundBackend for DesktopBgBackend<O> {
        fn handle(&mut self, token: Token, req: BgRequest, replies: &Replies) {
            let extra = Value::from_bytes(&req.extra).unwrap_or(Value::Unit);
            let inv = |msg: &str| Err(ServiceError::new("E_INVALID", msg));
            let job = match req.action {
                act::AVAILABILITY => Ok(BgJob::Availability(token, replies.clone())),
                act::REGISTER | act::REQUEST | act::UNREGISTER if !self.permitted => Err(
                    ServiceError::new("E_DENIED", "Add `background.sync` to grants in app.json"),
                ),
                act::REGISTER => match &extra {
                    Value::List(it) => {
                        let src = it.get(1).and_then(Value::as_str).unwrap_or("");
                        if src.is_empty() {
                            inv("background task requires a source name")
                        } else {
                            check_no_control_chars("background source", src).map(|()| {
                                BgJob::Schedule(
                                    token,
                                    req.task_id,
                                    Some(src.to_owned()),
                                    Self::opt_ms(it.get(2)),
                                    matches!(it.get(3), Some(Value::Bool(true))),
                                    matches!(it.get(4), Some(Value::Bool(true))),
                                    replies.clone(),
                                )
                            })
                        }
                    }
                    _ => inv("invalid register payload"),
                },
                act::REQUEST => match &extra {
                    Value::List(it) => Ok(BgJob::Schedule(
                        token,
                        req.task_id,
                        None,
                        Self::opt_ms(it.first()),
                        matches!(it.get(1), Some(Value::Bool(true))),
                        matches!(it.get(2), Some(Value::Bool(true))),
                        replies.clone(),
                    )),
                    _ => inv("invalid request payload"),
                },
                act::UNREGISTER => Ok(BgJob::Unregister(token, req.task_id, replies.clone())),
                other => Err(ServiceError::new(
                    "E_INVALID",
                    format!("unknown background action {other}"),
                )),
            };
            if let Err(err) = job.and_then(|j| {
                self.sender()?
                    .send(j)
                    .map_err(|_| ServiceError::new("E_UNAVAILABLE", "background worker exited"))
            }) {
                replies.give_service(token, ServiceReply::Bg(Err(err)));
            }
        }

        fn stop(&mut self, token: Token) {
            super::lock(&self.cancelled).insert((token.opening(), token.request_id()));
        }

        fn close_opening(&mut self, _: u64) {}
    }
}

#[cfg(all(any(target_os = "linux", windows), feature = "app-code-background"))]
use bg_worker::check_no_control_chars;
#[cfg(all(any(target_os = "linux", windows), feature = "app-code-background"))]
pub use bg_worker::{BgTaskSpec, DesktopBgBackend, DesktopBgOps};

#[cfg(test)]
mod desktop_service_tests {
    use crate::app_code::AppIdentity;

    #[cfg(all(feature = "app-code-timers", feature = "app-code-life"))]
    #[test]
    fn single_opener_composes_services_packages_platform_main_and_b8_life() {
        use super::DesktopLifePusher;
        use crate::app_code::abi;

        let p = DesktopLifePusher::new();
        assert!(p.is_foreground());
        assert_eq!(p.set_window_active(true), None);
        assert_eq!(
            p.set_window_active(false).map(|e| e.kind),
            Some(abi::life_kind::BACKGROUND)
        );
        // Suspend/resume and lock/unlock while hidden must never emit FOREGROUND (B.8).
        for awake in [false, true] {
            assert_eq!(p.set_system_awake(awake), None);
        }
        for unlocked in [false, true] {
            assert_eq!(p.set_session_unlocked(unlocked), None);
        }
        assert!(!p.is_foreground());
        assert_eq!(
            p.set_window_active(true).map(|e| e.kind),
            Some(abi::life_kind::FOREGROUND)
        );
        assert_eq!(p.set_window_active(true), None);
        assert_eq!(
            p.set_session_unlocked(false).map(|e| e.kind),
            Some(abi::life_kind::BACKGROUND)
        );
        assert_eq!(p.set_system_awake(false), None);
        assert_eq!(p.set_system_awake(true), None);
        assert!(!p.is_foreground());
        assert_eq!(
            p.set_session_unlocked(true).map(|e| e.kind),
            Some(abi::life_kind::FOREGROUND)
        );
        assert!(p.is_foreground());
    }

    #[test]
    fn app_identity_separates_dev_and_matches_api_app_dir() {
        for dev in [false, true] {
            let id = AppIdentity::new("com.example.identity", dev);
            let expected = exact_linux_api::desktop_app_dir("com.example.identity", dev);
            assert_eq!(super::app_data_dir(&id), expected);
            #[cfg(feature = "app-code-http")]
            assert_eq!(crate::library_http::app_state_dir(&id), expected);
        }
        assert_ne!(
            super::app_data_dir(&AppIdentity::new("com.example.identity", false)),
            super::app_data_dir(&AppIdentity::new("com.example.identity", true))
        );
    }
}
