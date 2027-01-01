//! Hostless `exact test` Step 5a services for compiled app code (LLP 1279 step 5, P12).
//!
//! Provides deterministic test-clock timers, simulated app life and background tasks,
//! grant-checked secrets bridged into `test_faults::KeptSecrets` + `MemoryHardwareKeys`,
//! per-test isolated temporary directories persisted across `reload`, and headless background
//! wakes triggered when `clock +N` crosses a scheduled task's due time.

use crate::test_faults::{Faults, KeptSecrets};
use exact_library_session::{
    abi,
    background::run_background_task,
    services::{
        clock_sample_from_snapshot, BackgroundBackend, LifeBackend, NativeFileBackend,
        NativeSecretBackend, OsTimerBackend, PackageBackend, PlatformMainBackend, ServiceBundle,
        TimerBackend,
    },
    BgReply, BgRequest, ClockSample, DynamicEntry, LifeTaskReply, MainClosure, NoNetwork,
    PackageCallRequest, PackageEvent, PackageReply, PackageSubscribeRequest, Replies, ServiceError,
    ServiceReply, Services, Table, Token,
};
use exact_plan::Value;
use exact_service_files::{
    AppFolders, DirAssetBackend, FileError, PickRequest, PickedBackend, PickedItem,
};
use exact_service_secrets::memory_keys::MemoryHardwareKeys;
use exact_service_secrets::native::{CompatSecretStore, GrantedSecrets};
use exact_service_timers::{DrivenClock, TimerQueue, TimerQueueConfig};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// SocketsBackend calls the client synchronously during WsConnect. Carry the
// initiating call across that boundary only in the test transport.
struct TestSockets {
    backend: exact_library_session::sockets::SocketsBackend,
    connecting: Arc<AtomicU64>,
}

impl exact_library_session::services::SocketBackend for TestSockets {
    fn handle(&mut self, op: exact_library_session::ServiceOp) {
        if let exact_library_session::ServiceOp::WsConnect { call, .. } = &op {
            self.connecting.store(*call, Ordering::Relaxed);
        }
        self.backend.handle_op(op);
    }

    fn close_opening(&mut self, opening: u64) {
        self.backend.close_opening(opening);
    }
}

const TEST_WALL_EPOCH_MS: f64 = 1_700_000_000_000.0;
const TEST_RANDOM_SEED: u64 = 0x5EED_E8AC_7000_0001;

struct TimerEntry {
    owner: usize,
    opening: u64,
    call: u64,
    timer_id: u64,
    due_ns: u128,
}

struct ScheduledBgTask {
    source: String,
    interval_ms: Option<u64>,
    due_ms: f64,
}

struct TestClockHub {
    clock: DrivenClock,
    queue: TimerQueue,
    slots: BTreeMap<u64, TimerEntry>,
    by_opening: BTreeMap<(usize, u64, u64), u64>,
    next_slot: u64,
    replies: BTreeMap<usize, Replies>,
    bg_tasks: BTreeMap<String, ScheduledBgTask>,
}

impl TestClockHub {
    fn new() -> Self {
        Self {
            clock: DrivenClock::new(TEST_WALL_EPOCH_MS, TEST_RANDOM_SEED),
            queue: TimerQueue::new(TimerQueueConfig::default()),
            slots: BTreeMap::new(),
            by_opening: BTreeMap::new(),
            next_slot: 0,
            replies: BTreeMap::new(),
            bg_tasks: BTreeMap::new(),
        }
    }

    fn take_due(&mut self, now_ms: f64) -> Vec<(usize, u64, u64)> {
        self.clock.set_now_ms(now_ms);
        let now_ns = self.clock.mono_ns();
        let slots = self.queue.take_all_due(now_ns);
        let mut fired = Vec::with_capacity(slots.len());
        for slot in slots {
            if let Some(entry) = self.slots.remove(&slot) {
                if self
                    .by_opening
                    .get(&(entry.owner, entry.opening, entry.timer_id))
                    == Some(&slot)
                {
                    self.by_opening
                        .remove(&(entry.owner, entry.opening, entry.timer_id));
                }
                fired.push((entry.owner, entry.opening, entry.timer_id));
            }
        }
        fired
    }
}

/// Shared per-test Step 5a state owned by `HostlessLibraries` (survives `reload` within one test,
/// dropped and cleaned up when the test ends, P12).
pub(crate) struct TestServices {
    hub: Arc<Mutex<TestClockHub>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    grants: String,
    entries: Vec<DynamicEntry>,
    faults: Option<Faults>,
    package_sources: Arc<BTreeMap<(String, String), String>>,
    keys: Arc<MemoryHardwareKeys>,
    folders: AppFolders,
    assets_dir: Option<PathBuf>,
    _temp_guard: Option<tempfile::TempDir>,
    picker: Arc<TestPicker>,
}

impl TestServices {
    pub fn new(
        app_root: &Path,
        plan: &exact_plan::Plan,
        entries: Vec<DynamicEntry>,
        grants: String,
        faults: Option<Faults>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let mut package_sources = BTreeMap::new();
        for m in crate::test_faults::imported_modules(plan) {
            let pkg = plan.str(m.package);
            let op = plan.str(m.declared).to_owned();
            let src = plan.str(plan.source(m.source).name).to_owned();
            package_sources.insert((pkg.to_owned(), op.clone()), src.clone());
            if let Some(public) = pkg.strip_prefix("local/").filter(|s| s.starts_with('@')) {
                package_sources.insert((public.to_owned(), op), src);
            }
        }
        // Reuse the test table's per-test TempDir when running under `exact test` so files
        // survive `reload` and disappear at the end of the test.
        let (root_path, temp_guard) = if let Some(faults) = &faults {
            let dir = faults.lock().temp_dir()?;
            (dir, None)
        } else {
            let created = tempfile::tempdir().map_err(|e| e.to_string())?;
            let path = created.path().to_path_buf();
            (path, Some(created))
        };

        let assets_candidate = app_root.join("assets");
        let assets_dir = assets_candidate.is_dir().then_some(assets_candidate);
        let folders = AppFolders {
            data: root_path.join("app_data"),
            caches: root_path.join("app_caches"),
            temp: root_path.join("app_temp"),
            shared: Some(root_path.join("app_shared")),
            assets: assets_dir.clone(),
        };
        let _ = std::fs::create_dir_all(&folders.data);
        let _ = std::fs::create_dir_all(&folders.caches);
        let _ = std::fs::create_dir_all(&folders.temp);
        if let Some(shared) = &folders.shared {
            let _ = std::fs::create_dir_all(shared);
        }

        let picked_path = folders.data.join("picked-sample.txt");
        let _ = std::fs::write(&picked_path, "picked-content");

        Ok(Self {
            hub: Arc::new(Mutex::new(TestClockHub::new())),
            wake,
            grants,
            entries,
            faults,
            package_sources: Arc::new(package_sources),
            keys: Arc::new(MemoryHardwareKeys::new()),
            folders,
            assets_dir,
            _temp_guard: temp_guard,
            picker: Arc::new(TestPicker::new(picked_path)),
        })
    }

    /// Root folder matching `files::private` (`data/private`) for relative `body_file` /
    /// `save_to_file` / background transfer paths.
    pub fn private_root(&self) -> PathBuf {
        self.folders.data.join("private")
    }

    /// App-support folder persisted across `reload` within one test for background transfer journals.
    pub fn transfer_store_dir(&self) -> PathBuf {
        self.folders.data.join("exact-transfers")
    }

    /// Attaches Step 5a & 5b test services around `http` for library `owner`.
    pub fn wrap<H: Services>(
        &self,
        owner: usize,
        http: H,
        replies: Replies,
        ws_hub: Arc<Mutex<crate::libraries_net::TestWsHub>>,
    ) -> Result<
        (
            ServiceBundle<H>,
            exact_library_session::sockets::SocketCloses,
        ),
        String,
    > {
        {
            let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
            hub.replies.insert(owner, replies.clone());
        }
        let granted = self.make_granted_secrets()?;
        let assets = Arc::new(DirAssetBackend::new(self.assets_dir.clone()));
        let wake = self.wake.clone();
        let connecting = Arc::new(AtomicU64::new(abi::SESSION));
        let caller = connecting.clone();
        let make_ws: Arc<exact_library_session::sockets::MakeSocketClient> = Arc::new(move || {
            let client_id = ws_hub
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .alloc_client_id();
            Ok(Arc::new(crate::libraries_net::TestWsClient {
                owner,
                connecting: caller.clone(),
                client_id,
                hub: ws_hub.clone(),
                owned: Mutex::default(),
                wake: wake.clone(),
            }))
        });
        let (ws_backend, ws_closes) = exact_library_session::sockets::SocketsBackend::new(
            &self.grants,
            make_ws,
            replies.clone(),
        )?;
        let bundle = ServiceBundle::new(http, replies.clone())
            .with_timers(TestTimerBackend {
                owner,
                hub: self.hub.clone(),
                wake: self.wake.clone(),
            })
            .with_life(TestLifeBackend::default())
            .with_secrets(NativeSecretBackend::new(granted))
            .with_files(NativeFileBackend::new(
                self.folders.clone(),
                assets,
                self.picker.clone(),
                replies,
            ))
            .with_background(TestBackgroundBackend::new(
                &self.grants,
                self.hub.clone(),
                self.wake.clone(),
            ))
            .with_packages(TestPackageBackend {
                names: self.package_sources.clone(),
                faults: self.faults.clone(),
            })
            .with_platform_main(TestPlatformMainBackend)
            .with_sockets(TestSockets {
                backend: ws_backend,
                connecting,
            });
        Ok((bundle, ws_closes))
    }

    fn make_granted_secrets(&self) -> Result<Arc<GrantedSecrets>, String> {
        let store = Arc::new(CompatSecretStore(KeptSecrets(self.faults.clone())));
        let granted = GrantedSecrets::new(&self.grants, BTreeSet::new(), store, self.keys.clone())?;
        Ok(Arc::new(granted))
    }

    /// Syncs the driven clock to `now_ms`, fires every timer whose deadline is `<= now_ms`, and
    /// executes any due headless background task (opening a fresh library without a screen).
    pub fn advance(&self, now_ms: f64) -> bool {
        let (due_timers, due_bg, replies) = {
            let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
            let fired = hub.take_due(now_ms);
            let due_ids: Vec<String> = hub
                .bg_tasks
                .iter()
                .filter_map(|(id, task)| (task.due_ms <= now_ms).then_some(id.clone()))
                .collect();
            let mut bg = Vec::with_capacity(due_ids.len());
            for id in due_ids {
                if let Some(task) = hub.bg_tasks.remove(&id) {
                    let source = task.source.clone();
                    if let Some(interval) = task.interval_ms {
                        hub.bg_tasks.insert(
                            id,
                            ScheduledBgTask {
                                due_ms: now_ms + interval as f64,
                                ..task
                            },
                        );
                    }
                    bg.push(source);
                }
            }
            (fired, bg, hub.replies.clone())
        };

        let mut moved = false;
        for (owner, opening, timer_id) in due_timers {
            if let Some(target) = replies.get(&owner) {
                target.fire_timer(opening, timer_id);
                moved = true;
            }
        }
        for source in due_bg {
            self.run_headless_background(&source);
            moved = true;
        }
        moved
    }

    fn run_headless_background(&self, source: &str) {
        let Some(library) = self.entries.iter().find_map(|entry| {
            let lib = entry.open().ok()?;
            let owns = lib.sources().any(|name| name == source);
            owns.then_some(lib)
        }) else {
            return;
        };
        let Ok(granted) = self.make_granted_secrets() else {
            return;
        };
        let folders = self.folders.clone();
        let assets = Arc::new(DirAssetBackend::new(self.assets_dir.clone()));
        let picker = self.picker.clone();
        let hub = self.hub.clone();
        let _ = run_background_task(
            library,
            move |replies| {
                ServiceBundle::new(NoNetwork(replies.clone()), replies.clone())
                    .with_timers(HeadlessTimerBackend {
                        hub,
                        os: OsTimerBackend::new(replies.clone()),
                    })
                    .with_life(TestLifeBackend::default())
                    .with_secrets(NativeSecretBackend::new(granted))
                    .with_files(NativeFileBackend::new(folders, assets, picker, replies))
            },
            None,
            source,
            &[],
            Duration::from_secs(5),
            None,
        );
    }

    /// `(owner, call_id)` pairs currently waiting on a future test-clock timer (`due_ns > now_ns`).
    pub fn timer_parked_call_ids(&self) -> Vec<(usize, u64)> {
        let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        let now_ns = hub.clock.mono_ns();
        hub.slots
            .values()
            .filter(|e| e.due_ns > now_ns && e.call != abi::SESSION)
            .map(|e| (e.owner, e.call))
            .collect()
    }

    /// Earliest upcoming timer or background wake deadline in test-clock milliseconds.
    pub fn next_deadline_ms(&self) -> Option<f64> {
        let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        let timer_ms = hub
            .queue
            .next_due_ns()
            .map(|ns| (ns as f64 / 1_000_000.0).ceil());
        let bg_ms = hub.bg_tasks.values().map(|t| t.due_ms).reduce(f64::min);
        timer_ms.into_iter().chain(bg_ms).reduce(f64::min)
    }

    /// Clears active timers belonging to the main carrier on `reload` while keeping persisted
    /// secrets, keys, files, and scheduled background tasks.
    pub fn clear_timers(&self) {
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        hub.queue.clear_all();
        hub.slots.clear();
        hub.by_opening.clear();
    }
}

struct TestTimerBackend {
    owner: usize,
    hub: Arc<Mutex<TestClockHub>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl TimerBackend for TestTimerBackend {
    fn clock(&mut self) -> ClockSample {
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        clock_sample_from_snapshot(hub.clock.snapshot(true))
    }

    fn set(&mut self, opening: u64, call: u64, timer_id: u64, delay: Duration) {
        let fire_now = {
            let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
            let now_ns = hub.clock.mono_ns();
            let due_ns = now_ns.saturating_add(delay.as_nanos());
            if let Some(old_slot) = hub.by_opening.remove(&(self.owner, opening, timer_id)) {
                hub.queue.clear(old_slot);
                hub.slots.remove(&old_slot);
            }
            if delay.is_zero() {
                hub.replies.get(&self.owner).cloned()
            } else {
                hub.next_slot = hub.next_slot.wrapping_add(1).max(1);
                let slot = hub.next_slot;
                hub.queue.set_id(slot, now_ns, delay);
                hub.slots.insert(
                    slot,
                    TimerEntry {
                        owner: self.owner,
                        opening,
                        call,
                        timer_id,
                        due_ns,
                    },
                );
                hub.by_opening.insert((self.owner, opening, timer_id), slot);
                None
            }
        };
        if let Some(replies) = fire_now {
            replies.fire_timer(opening, timer_id);
        }
        (self.wake)();
    }

    fn clear(&mut self, opening: u64, timer_id: u64) {
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = hub.by_opening.remove(&(self.owner, opening, timer_id)) {
            hub.queue.clear(slot);
            hub.slots.remove(&slot);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        let owner = self.owner;
        let slots: Vec<u64> = hub
            .by_opening
            .extract_if(.., |&(lib, op, _), _| lib == owner && op == opening)
            .map(|(_, slot)| slot)
            .collect();
        for slot in slots {
            hub.queue.clear(slot);
            hub.slots.remove(&slot);
        }
    }
}

/// Timer backend for a short headless background task run during `clock +N`: reads the current
/// driven clock without colliding with the foreground opening's timer queue, and fires timers via
/// [`OsTimerBackend`] so background tasks using `sleep`/`timeout` complete instead of hanging.
struct HeadlessTimerBackend<T = OsTimerBackend> {
    hub: Arc<Mutex<TestClockHub>>,
    os: T,
}

impl<T: TimerBackend> TimerBackend for HeadlessTimerBackend<T> {
    fn clock(&mut self) -> ClockSample {
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        clock_sample_from_snapshot(hub.clock.snapshot(true))
    }
    fn set(&mut self, opening: u64, call: u64, timer_id: u64, delay: Duration) {
        self.os.set(opening, call, timer_id, delay);
    }
    fn clear(&mut self, opening: u64, timer_id: u64) {
        self.os.clear(opening, timer_id);
    }
    fn close_opening(&mut self, opening: u64) {
        self.os.close_opening(opening);
    }
}

#[derive(Default)]
struct TestLifeBackend {
    next_id: u64,
    active: BTreeMap<u64, Vec<u64>>,
}

impl LifeBackend for TestLifeBackend {
    fn begin_task(&mut self, token: Token, _name: String, replies: &Replies) {
        self.next_id += 1;
        let task_id = self.next_id;
        self.active
            .entry(token.opening())
            .or_default()
            .push(task_id);
        replies.give_service(
            token,
            ServiceReply::LifeTask(Ok(LifeTaskReply {
                task_id,
                remaining_ms: Some(30_000),
            })),
        );
    }

    fn end_task(&mut self, opening: u64, task_id: u64) {
        if let Some(ids) = self.active.get_mut(&opening) {
            ids.retain(|&id| id != task_id);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        self.active.remove(&opening);
    }
}

struct TestPicker {
    sample_path: PathBuf,
    next_lease: Mutex<u64>,
}

impl TestPicker {
    fn new(sample_path: PathBuf) -> Self {
        Self {
            sample_path,
            next_lease: Mutex::new(0),
        }
    }
}

impl PickedBackend for TestPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Ok(vec![PickedItem {
            lease_id: 0,
            bookmark: "test-bookmark-1".into(),
            name: "picked-sample.txt".into(),
            is_dir: false,
            path: Some(self.sample_path.clone()),
            fd: None,
        }])
    }

    fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
        if bookmark != "test-bookmark-1" {
            return Err(FileError::new(
                "E_NOT_FOUND",
                format!("unknown bookmark `{bookmark}`"),
            ));
        }
        let mut lease = self.next_lease.lock().unwrap_or_else(|e| e.into_inner());
        *lease += 1;
        Ok(PickedItem {
            lease_id: *lease,
            bookmark: bookmark.into(),
            name: "picked-sample.txt".into(),
            is_dir: false,
            path: Some(self.sample_path.clone()),
            fd: None,
        })
    }

    fn release_picked(&self, _: u64) {}
}

struct TestBackgroundBackend {
    permitted: bool,
    hub: Arc<Mutex<TestClockHub>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl TestBackgroundBackend {
    fn new(grants: &str, hub: Arc<Mutex<TestClockHub>>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let permitted = grants
            .lines()
            .any(|line| line.split_whitespace().next() == Some("background.sync"));
        Self {
            permitted,
            hub,
            wake,
        }
    }

    fn opt_ms(v: Option<&Value>) -> Option<u64> {
        match v {
            Some(Value::Option(Some(inner))) => match inner.as_ref() {
                Value::Number(n) if *n >= 0.0 => Some(*n as u64),
                _ => None,
            },
            _ => None,
        }
    }
}

impl BackgroundBackend for TestBackgroundBackend {
    fn handle(&mut self, token: Token, req: BgRequest, replies: &Replies) {
        use abi::bg_action as act;
        let extra = Value::from_bytes(&req.extra).unwrap_or(Value::Unit);
        let reply = match req.action {
            act::AVAILABILITY => Ok(BgReply {
                value: Value::list(vec![Value::str("system-relaunch"), Value::str("")]).to_bytes(),
            }),
            act::REGISTER => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else if let Value::List(items) = &extra {
                    let source = items
                        .get(1)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let earliest = Self::opt_ms(items.get(2)).unwrap_or(60_000).max(1);
                    if source.is_empty() {
                        Err(ServiceError::new(
                            "E_INVALID",
                            "background task requires a source name",
                        ))
                    } else {
                        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
                        let now = hub.clock.mono_ms();
                        hub.bg_tasks.insert(
                            req.task_id,
                            ScheduledBgTask {
                                source,
                                interval_ms: Some(earliest),
                                due_ms: now + earliest as f64,
                            },
                        );
                        drop(hub);
                        (self.wake)();
                        Ok(BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    }
                } else {
                    Err(ServiceError::new("E_INVALID", "invalid register payload"))
                }
            }
            act::REQUEST => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else if let Value::List(items) = &extra {
                    let earliest = Self::opt_ms(items.first()).unwrap_or(1_000).max(1);
                    let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
                    let now = hub.clock.mono_ms();
                    if let Some(existing) = hub.bg_tasks.get_mut(&req.task_id) {
                        existing.due_ms = now + earliest as f64;
                        drop(hub);
                        (self.wake)();
                        Ok(BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    } else {
                        Err(ServiceError::new(
                            "E_NOT_FOUND",
                            format!("background task `{}` is not registered", req.task_id),
                        ))
                    }
                } else {
                    Err(ServiceError::new("E_INVALID", "invalid request payload"))
                }
            }
            act::UNREGISTER => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else {
                    let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
                    hub.bg_tasks.remove(&req.task_id);
                    Ok(BgReply {
                        value: Value::Unit.to_bytes(),
                    })
                }
            }
            other => Err(ServiceError::new(
                "E_INVALID",
                format!("unknown background action {other}"),
            )),
        };
        replies.give_service(token, ServiceReply::Bg(reply));
    }

    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
}

struct TestPlatformMainBackend;

impl PlatformMainBackend for TestPlatformMainBackend {
    fn run_main(&mut self, token: Token, closure: MainClosure, replies: &Replies) {
        let handles = abi::PlatformHandles::empty(abi::platform_kind::HOSTLESS);
        closure.run_with(&handles);
        replies.give_service(token, ServiceReply::PlatformMain(Ok(())));
    }

    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
}

struct TestPackageBackend {
    names: Arc<BTreeMap<(String, String), String>>,
    faults: Option<Faults>,
}

impl TestPackageBackend {
    fn lookup_source(&self, pkg: &str, op: &str) -> Option<&str> {
        self.names
            .get(&(pkg.to_owned(), op.to_owned()))
            .or_else(|| {
                pkg.strip_prefix("@")
                    .and_then(|_| self.names.get(&(format!("local/{pkg}"), op.to_owned())))
            })
            .map(String::as_str)
    }

    fn decode_reply(bytes: Vec<u8>) -> Result<PackageReply, ServiceError> {
        let (arrays, val) = exact_js_ibex::carrier::arrays::split(&bytes)
            .map_err(|e| ServiceError::new("E_PROTOCOL", e))?;
        Ok(PackageReply {
            value: val.to_vec(),
            views: arrays.into_iter().map(Table::new).collect(),
        })
    }
}

impl PackageBackend for TestPackageBackend {
    fn call(&mut self, token: Token, req: PackageCallRequest, replies: &Replies) {
        let Some(source) = self.lookup_source(&req.package, &req.operation) else {
            let err = ServiceError::new(
                "E_UNKNOWN",
                format!(
                    "undeclared package operation `{}.{}`",
                    req.package, req.operation
                ),
            );
            replies.give_service(token, ServiceReply::Package(Err(err)));
            return;
        };
        let reply = if let Some(faults) = &self.faults {
            match faults.lock().local_reply(source, false) {
                Some(Ok(bytes)) => Self::decode_reply(bytes),
                Some(Err(fail)) => Err(ServiceError::new(
                    fail.source_code.as_deref().unwrap_or("E_UNAVAILABLE"),
                    fail.message,
                )),
                None => Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    crate::carried::no_host(&req.package, &req.operation),
                )),
            }
        } else {
            Err(ServiceError::new(
                "E_UNAVAILABLE",
                crate::carried::no_host(&req.package, &req.operation),
            ))
        };
        replies.give_service(token, ServiceReply::Package(reply));
    }

    fn subscribe(
        &mut self,
        opening: u64,
        _call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
        replies: &Replies,
    ) {
        let Some(source) = self.lookup_source(&req.package, &req.event) else {
            replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(ServiceError::new(
                        "E_UNKNOWN",
                        format!("undeclared package event `{}.{}`", req.package, req.event),
                    )),
                },
            );
            return;
        };
        let outcome = self
            .faults
            .as_ref()
            .and_then(|f| f.lock().local_reply(source, false));
        match outcome {
            Some(Ok(bytes)) => match Self::decode_reply(bytes) {
                Ok(rep) => {
                    replies.push_package_event(
                        opening,
                        PackageEvent {
                            sub_id,
                            kind: abi::pkg_event::ITEM,
                            payload: rep.value,
                            views: rep.views,
                            error: None,
                        },
                    );
                    replies.push_package_event(
                        opening,
                        PackageEvent {
                            sub_id,
                            kind: abi::pkg_event::END,
                            payload: Vec::new(),
                            views: Vec::new(),
                            error: None,
                        },
                    );
                }
                Err(err) => replies.push_package_event(
                    opening,
                    PackageEvent {
                        sub_id,
                        kind: abi::pkg_event::ERROR,
                        payload: Vec::new(),
                        views: Vec::new(),
                        error: Some(err),
                    },
                ),
            },
            Some(Err(fail)) => replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(ServiceError::new(
                        fail.source_code.as_deref().unwrap_or("E_UNAVAILABLE"),
                        fail.message,
                    )),
                },
            ),
            None => replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(ServiceError::new(
                        "E_UNAVAILABLE",
                        crate::carried::no_host(&req.package, &req.event),
                    )),
                },
            ),
        }
    }

    fn unsubscribe(&mut self, _opening: u64, _sub_id: u64) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clock_hub_cleans_up_fired_and_replaced_timers() {
        let hub = Arc::new(Mutex::new(TestClockHub::new()));
        let mut backend = TestTimerBackend {
            owner: 0,
            hub: hub.clone(),
            wake: Arc::new(|| {}),
        };
        for id in 1..=10u64 {
            backend.set(1, 1, id, Duration::from_millis(id * 10));
        }
        // Replace timer 5 with a later deadline.
        backend.set(1, 1, 5, Duration::from_millis(120));
        // Zero-delay timer leaves no entry behind.
        backend.set(1, 1, 11, Duration::ZERO);
        {
            let h = hub.lock().unwrap();
            assert_eq!(h.slots.len(), 10);
            assert_eq!(h.by_opening.len(), 10);
        }
        // Advance past all timers via the same `TestClockHub::take_due` path used by `advance`.
        {
            let mut h = hub.lock().unwrap();
            let fired = h.take_due(150.0);
            assert_eq!(fired.len(), 10);
            assert!(h.slots.is_empty(), "fired timers leaked in slots");
            assert!(h.by_opening.is_empty(), "fired timers leaked in by_opening");
            assert!(h.queue.is_empty(), "fired timers leaked in queue");
        }
    }

    #[derive(Default)]
    struct RecordingTimer {
        sets: Vec<(u64, u64, u64, Duration)>,
        clears: Vec<(u64, u64)>,
        closed: Vec<u64>,
    }

    impl TimerBackend for RecordingTimer {
        fn clock(&mut self) -> ClockSample {
            unreachable!("HeadlessTimerBackend reads clock from TestClockHub")
        }
        fn set(&mut self, opening: u64, call: u64, timer_id: u64, delay: Duration) {
            self.sets.push((opening, call, timer_id, delay));
        }
        fn clear(&mut self, opening: u64, timer_id: u64) {
            self.clears.push((opening, timer_id));
        }
        fn close_opening(&mut self, opening: u64) {
            self.closed.push(opening);
        }
    }

    #[test]
    fn headless_timer_backend_delegates_timers_and_reads_test_clock() {
        let hub = Arc::new(Mutex::new(TestClockHub::new()));
        hub.lock().unwrap().clock.set_now_ms(12_345.0);
        let mut backend = HeadlessTimerBackend {
            hub,
            os: RecordingTimer::default(),
        };
        let sample = backend.clock();
        assert_eq!(sample.wall_secs, 1_700_000_012);
        backend.set(2, 9, 4, Duration::from_millis(5));
        backend.clear(2, 4);
        backend.close_opening(2);
        assert_eq!(backend.os.sets, vec![(2, 9, 4, Duration::from_millis(5))]);
        assert_eq!(backend.os.clears, vec![(2, 4)]);
        assert_eq!(backend.os.closed, vec![2]);
    }

    #[test]
    fn test_package_backend_preserves_literal_at_zero_text_beside_sidecar_bytes() {
        let val = Value::record(vec![Value::str("@0"), Value::str("@0")]).to_bytes();
        let framed = exact_js_ibex::carrier::arrays::frame(&[b"PNGDATA".to_vec()], &val);
        let reply = TestPackageBackend::decode_reply(framed).unwrap();
        assert_eq!(reply.views.len(), 1);
        assert_eq!(reply.views[0].bytes(), b"PNGDATA");
        let Value::Record(fields) = Value::from_bytes(&reply.value).unwrap() else {
            panic!("expected record");
        };
        assert_eq!(fields[0].as_str(), Some("@0"));
        assert_eq!(fields[1].as_str(), Some("@0"));
    }
}
