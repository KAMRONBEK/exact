//! Composable per-session Step 5a services for compiled app libraries (LLP 1279, P9, P12).
//!
//! Each capability sits behind its own Cargo feature (`timers`, `secrets`, `files`, `background`)
//! so hosts and apps link only the backends they declare (P9). All state hangs off the session's
//! [`ServiceBundle`] (P12).

use exact_library_carrier::{
    refuse_unsupported_service, BgRequest, ClockSample, FileRequest, MainClosure,
    PackageCallRequest, PackageSubscribeRequest, Replies, Request, SecretRequest, ServiceOp,
    Services, Token,
};
use std::time::Duration;

/// Timer + clock backend (OS timers on native hosts, driven clock in `exact test`).
pub trait TimerBackend: Send {
    fn clock(&mut self) -> ClockSample;
    fn set(&mut self, opening: u64, call: u64, timer_id: u64, delay: Duration);
    fn clear(&mut self, opening: u64, timer_id: u64);
    fn close_opening(&mut self, opening: u64);
}

/// Host lifecycle task backend (`UIApplication.beginBackgroundTask`, `ProcessInfo.beginActivity`).
pub trait LifeBackend: Send {
    fn begin_task(&mut self, token: Token, name: String, replies: &Replies);
    fn end_task(&mut self, opening: u64, task_id: u64);
    fn close_opening(&mut self, opening: u64);
}

/// Secrets & hardware keys backend.
pub trait SecretBackend: Send {
    fn handle(&mut self, token: Token, req: SecretRequest, replies: &Replies);
    fn stop(&mut self, token: Token);
    fn close_opening(&mut self, opening: u64);
}

/// App folders, assets, picked files, private storage, and file-watch backend.
pub trait FileBackend: Send {
    fn handle(&mut self, token: Token, req: FileRequest, replies: &Replies);
    fn stop(&mut self, token: Token);
    fn close_opening(&mut self, opening: u64);
}

/// Background work scheduling backend (`BGTaskScheduler`, `JobScheduler`, desktop, or test).
pub trait BackgroundBackend: Send {
    fn handle(&mut self, token: Token, req: BgRequest, replies: &Replies);
    fn stop(&mut self, token: Token);
    fn close_opening(&mut self, opening: u64);
}

/// WebSocket backend (`SocketsBackend` on native hosts or test server in `exact test`).
pub trait SocketBackend: Send {
    fn handle(&mut self, op: ServiceOp);
    fn close_opening(&mut self, opening: u64);
}

/// Device package call and event/stream subscription backend shared with `app.ts` providers.
pub trait PackageBackend: Send {
    fn call(&mut self, token: Token, req: PackageCallRequest, replies: &Replies);
    fn subscribe(
        &mut self,
        opening: u64,
        call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
        replies: &Replies,
    );
    fn unsubscribe(&mut self, opening: u64, sub_id: u64);
    fn stop(&mut self, token: Token);
    fn close_opening(&mut self, opening: u64);
}

/// Host main-thread closure dispatch backend lending borrowed native handles.
pub trait PlatformMainBackend: Send {
    fn run_main(&mut self, token: Token, closure: MainClosure, replies: &Replies);
    fn stop(&mut self, token: Token);
    fn close_opening(&mut self, opening: u64);
}

#[path = "mailbox_packages.rs"]
mod mailbox_packages;
pub use mailbox_packages::{
    CompiledCallReply, CompiledPackageMailbox, CompiledPackageRequest, CompiledSubEvent,
    MailboxPackageBackend,
};

/// Composes an HTTP [`Services`] core with any subset of Step 5 capability backends.
pub struct ServiceBundle<H> {
    http: H,
    replies: Replies,
    timers: Option<Box<dyn TimerBackend>>,
    life: Option<Box<dyn LifeBackend>>,
    secrets: Option<Box<dyn SecretBackend>>,
    files: Option<Box<dyn FileBackend>>,
    background: Option<Box<dyn BackgroundBackend>>,
    packages: Option<Box<dyn PackageBackend>>,
    platform: Option<Box<dyn PlatformMainBackend>>,
    sockets: Option<Box<dyn SocketBackend>>,
}

impl<H: Services> ServiceBundle<H> {
    pub fn new(http: H, replies: Replies) -> Self {
        Self {
            http,
            replies,
            timers: None,
            life: None,
            secrets: None,
            files: None,
            background: None,
            packages: None,
            platform: None,
            sockets: None,
        }
    }

    pub fn with_timers(mut self, backend: impl TimerBackend + 'static) -> Self {
        self.timers = Some(Box::new(backend));
        self
    }

    pub fn with_life(mut self, backend: impl LifeBackend + 'static) -> Self {
        self.life = Some(Box::new(backend));
        self
    }

    pub fn with_secrets(mut self, backend: impl SecretBackend + 'static) -> Self {
        self.secrets = Some(Box::new(backend));
        self
    }

    pub fn with_files(mut self, backend: impl FileBackend + 'static) -> Self {
        self.files = Some(Box::new(backend));
        self
    }

    pub fn with_background(mut self, backend: impl BackgroundBackend + 'static) -> Self {
        self.background = Some(Box::new(backend));
        self
    }

    pub fn with_packages(mut self, backend: impl PackageBackend + 'static) -> Self {
        self.packages = Some(Box::new(backend));
        self
    }

    pub fn with_platform_main(mut self, backend: impl PlatformMainBackend + 'static) -> Self {
        self.platform = Some(Box::new(backend));
        self
    }

    pub fn with_sockets(mut self, backend: impl SocketBackend + 'static) -> Self {
        self.sockets = Some(Box::new(backend));
        self
    }
}

impl<H: Services> Services for ServiceBundle<H> {
    fn send(&mut self, token: Token, request: Request) {
        self.http.send(token, request);
    }

    fn stop(&mut self, token: Token) {
        self.http.stop(token);
        if let Some(b) = &mut self.secrets {
            b.stop(token);
        }
        if let Some(b) = &mut self.files {
            b.stop(token);
        }
        if let Some(b) = &mut self.background {
            b.stop(token);
        }
        if let Some(b) = &mut self.packages {
            b.stop(token);
        }
        if let Some(b) = &mut self.platform {
            b.stop(token);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        self.http.close_opening(opening);
        if let Some(b) = &mut self.timers {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.life {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.secrets {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.files {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.background {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.packages {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.platform {
            b.close_opening(opening);
        }
        if let Some(b) = &mut self.sockets {
            b.close_opening(opening);
        }
    }

    fn clock(&mut self) -> Option<ClockSample> {
        self.timers.as_mut().map(|t| t.clock())
    }

    fn service(&mut self, op: ServiceOp) {
        match op {
            ServiceOp::TimerSet {
                opening,
                call,
                timer_id,
                delay,
            } => {
                if let Some(b) = &mut self.timers {
                    b.set(opening, call, timer_id, delay);
                } else {
                    // A timer has no reply that could carry an error, and its code waits forever.
                    eprintln!(
                        "exact: compiled app code set a timer, but the build found no use of \
                         timers in its source files and left them out"
                    );
                }
            }
            ServiceOp::TimerClear { opening, timer_id } => {
                if let Some(b) = &mut self.timers {
                    b.clear(opening, timer_id);
                }
            }
            ServiceOp::LifeBeginTask { token, name } => {
                if let Some(b) = &mut self.life {
                    b.begin_task(token, name, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::LifeBeginTask { token, name },
                        "this host does not support begin_background_task",
                    );
                }
            }
            ServiceOp::LifeEndTask { opening, task_id } => {
                if let Some(b) = &mut self.life {
                    b.end_task(opening, task_id);
                }
            }
            ServiceOp::Secret { token, req } => {
                if let Some(b) = &mut self.secrets {
                    b.handle(token, req, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::Secret { token, req },
                        "this host has no secret store configured",
                    );
                }
            }
            ServiceOp::File { token, req } => {
                if let Some(b) = &mut self.files {
                    b.handle(token, req, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::File { token, req },
                        "this host has no file service configured",
                    );
                }
            }
            ServiceOp::Bg { token, req } => {
                if let Some(b) = &mut self.background {
                    b.handle(token, req, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::Bg { token, req },
                        "this host has no background scheduler configured",
                    );
                }
            }
            ServiceOp::PackageCall { token, req } => {
                if let Some(b) = &mut self.packages {
                    b.call(token, req, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::PackageCall { token, req },
                        "this host has no device package backend attached",
                    );
                }
            }
            ServiceOp::PackageSubscribe {
                opening,
                call,
                sub_id,
                req,
            } => {
                if let Some(b) = &mut self.packages {
                    b.subscribe(opening, call, sub_id, req, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::PackageSubscribe {
                            opening,
                            call,
                            sub_id,
                            req,
                        },
                        "this host has no device package backend attached",
                    );
                }
            }
            ServiceOp::PackageUnsubscribe { opening, sub_id } => {
                if let Some(b) = &mut self.packages {
                    b.unsubscribe(opening, sub_id);
                }
            }
            ServiceOp::PlatformMain { token, closure } => {
                if let Some(b) = &mut self.platform {
                    b.run_main(token, closure, &self.replies);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        ServiceOp::PlatformMain { token, closure },
                        "this host does not provide native platform handles",
                    );
                }
            }
            op @ (ServiceOp::HttpOpen { .. }
            | ServiceOp::HttpRead { .. }
            | ServiceOp::HttpBodyChunk { .. }
            | ServiceOp::HttpCancel { .. }
            | ServiceOp::Transfer { .. }) => {
                self.http.service(op);
            }
            op @ (ServiceOp::WsConnect { .. }
            | ServiceOp::WsSend { .. }
            | ServiceOp::WsRead { .. }
            | ServiceOp::WsClose { .. }) => {
                if let Some(b) = &mut self.sockets {
                    b.handle(op);
                } else {
                    refuse_unsupported_service(
                        &self.replies,
                        op,
                        "Add a net.websocket line for this address to grants in app.json",
                    );
                }
            }
        }
    }
}

#[cfg(feature = "timers")]
#[derive(Default)]
struct TimerSlots {
    active: std::collections::BTreeMap<u64, (u64, u64)>,
    by_opening: std::collections::BTreeMap<(u64, u64), u64>,
}

/// Native OS timer backend using `kqueue` (`NOTE_CRITICAL`) on Apple and `timerfd` on Linux/Android.
#[cfg(feature = "timers")]
pub struct OsTimerBackend {
    clock: exact_service_timers::SystemClock,
    scheduler: exact_service_timers::OsTimerScheduler,
    slots: std::sync::Arc<std::sync::Mutex<TimerSlots>>,
    next_slot: u64,
}

#[cfg(feature = "timers")]
impl OsTimerBackend {
    pub fn new(replies: Replies) -> Self {
        let slots: std::sync::Arc<std::sync::Mutex<TimerSlots>> = std::sync::Arc::default();
        let slots_fire = slots.clone();
        let scheduler = exact_service_timers::OsTimerScheduler::new(move |slot| {
            let entry = {
                let mut state = slots_fire.lock().unwrap_or_else(|e| e.into_inner());
                let entry = state.active.remove(&slot);
                if let Some((opening, timer_id)) = entry {
                    if state.by_opening.get(&(opening, timer_id)) == Some(&slot) {
                        state.by_opening.remove(&(opening, timer_id));
                    }
                }
                entry
            };
            if let Some((opening, timer_id)) = entry {
                replies.fire_timer(opening, timer_id);
            }
        });
        Self {
            clock: exact_service_timers::SystemClock::new(),
            scheduler,
            slots,
            next_slot: 0,
        }
    }

    #[cfg(test)]
    fn by_opening_len(&self) -> usize {
        self.slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_opening
            .len()
    }
}

#[cfg(feature = "timers")]
pub fn clock_sample_from_snapshot(snap: exact_service_timers::ClockSnapshot) -> ClockSample {
    let mut entropy = [0u32; 8];
    if let Some(bytes) = snap.random {
        for (i, chunk) in bytes.chunks_exact(4).enumerate() {
            entropy[i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
    }
    ClockSample {
        wall_secs: snap.wall_secs.max(0) as u64,
        wall_nanos: snap.wall_nanos,
        mono_secs: snap.mono_secs,
        mono_nanos: snap.mono_nanos,
        entropy,
    }
}

#[cfg(feature = "timers")]
impl TimerBackend for OsTimerBackend {
    fn clock(&mut self) -> ClockSample {
        clock_sample_from_snapshot(self.clock.snapshot(true))
    }

    fn set(&mut self, opening: u64, _: u64, timer_id: u64, delay: Duration) {
        self.next_slot = self.next_slot.wrapping_add(1).max(1);
        let slot = self.next_slot;
        let replaced = {
            let mut state = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            let old = state.by_opening.insert((opening, timer_id), slot);
            if let Some(old) = old {
                state.active.remove(&old);
            }
            state.active.insert(slot, (opening, timer_id));
            old
        };
        if let Some(old) = replaced {
            self.scheduler.clear(old);
        }
        // Release `self.slots` before calling `scheduler.set` because `delay.is_zero()` fires
        // `on_fire` synchronously on this thread.
        self.scheduler.set(slot, delay);
    }

    fn clear(&mut self, opening: u64, timer_id: u64) {
        let old = {
            let mut state = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            let old = state.by_opening.remove(&(opening, timer_id));
            if let Some(old) = old {
                state.active.remove(&old);
            }
            old
        };
        if let Some(old) = old {
            self.scheduler.clear(old);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        let slots: Vec<u64> = {
            let mut state = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            let removed: Vec<u64> = state
                .by_opening
                .extract_if(.., |&(op, _), _| op == opening)
                .map(|(_, slot)| slot)
                .collect();
            for &slot in &removed {
                state.active.remove(&slot);
            }
            removed
        };
        for slot in slots {
            self.scheduler.clear(slot);
        }
    }
}

/// Per-session worker pool that runs blocking service calls off the library's turn thread (P12).
///
/// Reuses warm idle threads to avoid per-call thread-creation latency on repeated reads, and spawns
/// a fresh worker immediately whenever every existing worker is busy so concurrent requests always
/// run concurrently. Dropping the pool wakes idle workers without joining active ones, so session
/// close never hangs on an uninterruptible platform call.
#[cfg(any(feature = "secrets", feature = "files"))]
const SERVICE_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

#[cfg(any(feature = "secrets", feature = "files"))]
type PoolJob = Box<dyn FnOnce() + Send + 'static>;

#[cfg(any(feature = "secrets", feature = "files"))]
type ThreadSpawner = std::sync::Arc<
    dyn Fn(&str, Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<()> + Send + Sync,
>;

#[cfg(any(feature = "secrets", feature = "files"))]
#[derive(Default)]
struct PoolState {
    closed: bool,
    idle: usize,
    queue: std::collections::VecDeque<PoolJob>,
}

#[cfg(any(feature = "secrets", feature = "files"))]
struct ServicePool {
    name: &'static str,
    idle_timeout: Duration,
    shared: std::sync::Arc<(std::sync::Mutex<PoolState>, std::sync::Condvar)>,
    spawner: ThreadSpawner,
}

#[cfg(any(feature = "secrets", feature = "files"))]
impl ServicePool {
    fn new(name: &'static str) -> Self {
        Self::with_spawner(
            name,
            SERVICE_POOL_IDLE_TIMEOUT,
            std::sync::Arc::new(|thread_name, work| {
                std::thread::Builder::new()
                    .name(thread_name.to_owned())
                    .spawn(work)
                    .map(|_| ())
            }),
        )
    }

    fn with_spawner(name: &'static str, idle_timeout: Duration, spawner: ThreadSpawner) -> Self {
        Self {
            name,
            idle_timeout,
            shared: std::sync::Arc::new((
                std::sync::Mutex::new(PoolState::default()),
                std::sync::Condvar::new(),
            )),
            spawner,
        }
    }

    fn submit(&self, job: PoolJob) -> std::io::Result<()> {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "service worker pool is closed",
                ));
            }
            if state.idle > state.queue.len() {
                state.queue.push_back(job);
                drop(state);
                cvar.notify_one();
                return Ok(());
            }
        }
        let shared = self.shared.clone();
        let idle_timeout = self.idle_timeout;
        (self.spawner)(
            self.name,
            Box::new(move || Self::worker_loop(shared, idle_timeout, job)),
        )
    }

    fn worker_loop(
        shared: std::sync::Arc<(std::sync::Mutex<PoolState>, std::sync::Condvar)>,
        idle_timeout: Duration,
        first_job: PoolJob,
    ) {
        first_job();
        let (lock, cvar) = &*shared;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.closed {
                state.queue.clear();
                break;
            }
            if let Some(next) = state.queue.pop_front() {
                drop(state);
                next();
                state = lock.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            state.idle += 1;
            let (guard, timeout) = cvar
                .wait_timeout(state, idle_timeout)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            state.idle -= 1;
            if state.closed {
                state.queue.clear();
                break;
            }
            if let Some(next) = state.queue.pop_front() {
                drop(state);
                next();
                state = lock.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if timeout.timed_out() {
                break;
            }
        }
    }
}

#[cfg(any(feature = "secrets", feature = "files"))]
impl Drop for ServicePool {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            state.queue.clear();
        }
        cvar.notify_all();
    }
}

#[cfg(feature = "secrets")]
#[derive(Default)]
struct SecretState {
    closed: bool,
    in_flight: std::collections::BTreeSet<(u64, u64)>,
}

/// Grant-checked secrets + hardware keys backend wrapping [`exact_service_secrets::native::GrantedSecrets`].
#[cfg(feature = "secrets")]
pub struct NativeSecretBackend {
    secrets: std::sync::Arc<exact_service_secrets::native::GrantedSecrets>,
    state: std::sync::Arc<std::sync::Mutex<SecretState>>,
    pool: ServicePool,
}

#[cfg(feature = "secrets")]
impl NativeSecretBackend {
    pub fn new(secrets: std::sync::Arc<exact_service_secrets::native::GrantedSecrets>) -> Self {
        Self {
            secrets,
            state: std::sync::Arc::default(),
            pool: ServicePool::new("exact-secret"),
        }
    }

    #[cfg(test)]
    fn with_spawner(
        secrets: std::sync::Arc<exact_service_secrets::native::GrantedSecrets>,
        spawner: ThreadSpawner,
    ) -> Self {
        Self {
            secrets,
            state: std::sync::Arc::default(),
            pool: ServicePool::with_spawner("exact-secret", SERVICE_POOL_IDLE_TIMEOUT, spawner),
        }
    }

    fn map_accessible(code: u8) -> exact_service_secrets::native::Accessible {
        use exact_library_carrier::abi::secret_accessible as sa;
        use exact_service_secrets::native::Accessible;
        match code {
            sa::AFTER_FIRST_UNLOCK => Accessible::AfterFirstUnlock,
            sa::WHEN_UNLOCKED_THIS_DEVICE_ONLY => Accessible::WhenUnlockedThisDeviceOnly,
            sa::WHEN_UNLOCKED => Accessible::WhenUnlocked,
            sa::WHEN_PASSCODE_SET_THIS_DEVICE_ONLY => Accessible::WhenPasscodeSetThisDeviceOnly,
            _ => Accessible::AfterFirstUnlockThisDeviceOnly,
        }
    }

    fn map_unlock(code: u8) -> exact_service_secrets::native::UnlockPolicy {
        use exact_library_carrier::abi::secret_unlock as su;
        use exact_service_secrets::native::UnlockPolicy;
        match code {
            su::USER_PRESENCE => UnlockPolicy::UserPresence,
            su::BIOMETRY_ANY => UnlockPolicy::BiometryAny,
            su::BIOMETRY_CURRENT_SET => UnlockPolicy::BiometryCurrentSet,
            su::DEVICE_PASSCODE => UnlockPolicy::DevicePasscode,
            _ => UnlockPolicy::None,
        }
    }

    fn run_request(
        secrets: &exact_service_secrets::native::GrantedSecrets,
        scope: (u64, u64),
        req: SecretRequest,
    ) -> exact_library_carrier::ServiceReply {
        use exact_library_carrier::abi::secret_action as act;
        use exact_library_carrier::{SecretReply, ServiceError, ServiceReply, Table};
        use exact_plan::Value;
        use exact_service_secrets::native::{
            KeyAlgorithm, KeyInfo, KeyOptions, SecretError, SecretOptions,
        };

        let opts = SecretOptions {
            accessible: Self::map_accessible(req.options.accessible),
            unlock: Self::map_unlock(req.options.unlock),
            prompt: req.options.prompt.clone(),
            access_group: req.options.access_group.clone(),
            scope,
        };
        let kopts = KeyOptions {
            algorithm: KeyAlgorithm::P256,
            unlock: opts.unlock,
            prompt: opts.prompt.clone(),
            access_group: opts.access_group.clone(),
            require_hardware: req.options.require_hardware,
            scope,
        };
        let map_err = |e: SecretError| ServiceError::new(e.code, e.message);
        let key_meta = |info: &KeyInfo| {
            Value::list(vec![
                Value::str("P-256"),
                Value::Bool(info.hardware_backed),
                Value::Bool(info.strong_box),
            ])
        };

        let res = match req.action {
            act::READ => secrets.read(&req.key, &opts).map(|opt| match opt {
                Some(bytes) => SecretReply {
                    data: Some(Table::new(&bytes)),
                    meta: Value::Bool(true).to_bytes(),
                },
                None => SecretReply {
                    data: None,
                    meta: Value::Bool(false).to_bytes(),
                },
            }),
            act::WRITE => {
                let bytes = req.data.as_ref().map_or(&[][..], Table::bytes);
                secrets.write(&req.key, bytes, &opts).map(|()| SecretReply {
                    data: None,
                    meta: Value::Unit.to_bytes(),
                })
            }
            act::DELETE => secrets.delete(&req.key, &opts).map(|()| SecretReply {
                data: None,
                meta: Value::Unit.to_bytes(),
            }),
            act::KEY_MAKE => secrets.key_make(&req.key, &kopts).map(|info| SecretReply {
                meta: key_meta(&info).to_bytes(),
                data: Some(Table::new(&info.public_key)),
            }),
            act::KEY_PUBLIC => secrets.key_public(&req.key, &kopts).map(|opt| match opt {
                Some(info) => SecretReply {
                    meta: Value::Option(Some(std::rc::Rc::new(key_meta(&info)))).to_bytes(),
                    data: Some(Table::new(&info.public_key)),
                },
                None => SecretReply {
                    meta: Value::Option(None).to_bytes(),
                    data: None,
                },
            }),
            act::KEY_SIGN => {
                let data = req.data.as_ref().map_or(&[][..], Table::bytes);
                secrets
                    .key_sign(&req.key, data, &kopts)
                    .map(|sig| SecretReply {
                        data: Some(Table::new(&sig)),
                        meta: Value::Unit.to_bytes(),
                    })
            }
            act::KEY_DECRYPT => {
                let ct = req.data.as_ref().map_or(&[][..], Table::bytes);
                secrets
                    .key_decrypt(&req.key, ct, &kopts)
                    .map(|pt| SecretReply {
                        data: Some(Table::new(&pt)),
                        meta: Value::Unit.to_bytes(),
                    })
            }
            act::KEY_AGREE => {
                let peer = req.data.as_ref().map_or(&[][..], Table::bytes);
                secrets
                    .key_agree(&req.key, peer, &kopts)
                    .map(|shared| SecretReply {
                        data: Some(Table::new(&shared)),
                        meta: Value::Unit.to_bytes(),
                    })
            }
            act::KEY_DELETE => secrets.key_delete(&req.key, &kopts).map(|()| SecretReply {
                data: None,
                meta: Value::Unit.to_bytes(),
            }),
            other => Err(SecretError::new(
                "E_INVALID",
                format!("unknown secret action {other}"),
            )),
        };
        ServiceReply::Secret(res.map_err(map_err))
    }
}

#[cfg(feature = "secrets")]
impl SecretBackend for NativeSecretBackend {
    fn handle(&mut self, token: Token, req: SecretRequest, replies: &Replies) {
        use exact_library_carrier::{ServiceError, ServiceReply};
        let scope = (token.opening(), token.request_id());
        let secrets = self.secrets.clone();
        let replies_job = replies.clone();
        let state = self.state.clone();
        state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .insert(scope);

        if let Err(err) = self.pool.submit(Box::new(move || {
            let live = {
                let guard = state.lock().unwrap_or_else(|e| e.into_inner());
                !guard.closed && guard.in_flight.contains(&scope)
            };
            if !live {
                return;
            }
            let reply = Self::run_request(&secrets, scope, req);
            let still_live = {
                let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                !guard.closed && guard.in_flight.remove(&scope)
            };
            if still_live {
                replies_job.give_service(token, reply);
            }
        })) {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .in_flight
                .remove(&scope);
            replies.give_service(
                token,
                ServiceReply::Secret(Err(ServiceError::new(
                    "E_THREAD",
                    format!("failed to start secret worker thread: {err}"),
                ))),
            );
        }
    }

    fn stop(&mut self, token: Token) {
        let scope = (token.opening(), token.request_id());
        if self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .remove(&scope)
        {
            self.secrets.cancel_request(scope.0, scope.1);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .retain(|&(op, _)| op != opening);
        self.secrets.cancel_opening(opening);
    }
}

#[cfg(feature = "secrets")]
impl Drop for NativeSecretBackend {
    fn drop(&mut self) {
        let openings: std::collections::BTreeSet<u64> = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            let ops = state.in_flight.iter().map(|&(op, _)| op).collect();
            state.in_flight.clear();
            ops
        };
        for opening in openings {
            self.secrets.cancel_opening(opening);
        }
    }
}

#[cfg(feature = "files")]
#[derive(Default)]
struct FileState {
    closed: bool,
    watch_owners: std::collections::BTreeMap<u64, u64>,
    in_flight: std::collections::BTreeSet<(u64, u64)>,
    in_flight_picks: std::collections::BTreeSet<(u64, u64)>,
    opening_leases: std::collections::BTreeMap<u64, Vec<u64>>,
}

/// Native host file service backend wrapping [`exact_service_files::HostFileService`].
#[cfg(feature = "files")]
pub struct NativeFileBackend {
    service: std::sync::Arc<exact_service_files::HostFileService>,
    state: std::sync::Arc<std::sync::Mutex<FileState>>,
    pool: ServicePool,
}

#[cfg(feature = "files")]
impl NativeFileBackend {
    pub fn new(
        folders: exact_service_files::AppFolders,
        assets: std::sync::Arc<dyn exact_service_files::AssetBackend>,
        picker: std::sync::Arc<dyn exact_service_files::PickedBackend>,
        replies: Replies,
    ) -> Self {
        Self::new_with_pool(
            folders,
            assets,
            picker,
            replies,
            ServicePool::new("exact-file"),
        )
    }

    #[cfg(test)]
    fn with_spawner(
        folders: exact_service_files::AppFolders,
        assets: std::sync::Arc<dyn exact_service_files::AssetBackend>,
        picker: std::sync::Arc<dyn exact_service_files::PickedBackend>,
        replies: Replies,
        spawner: ThreadSpawner,
    ) -> Self {
        Self::new_with_pool(
            folders,
            assets,
            picker,
            replies,
            ServicePool::with_spawner("exact-file", SERVICE_POOL_IDLE_TIMEOUT, spawner),
        )
    }

    fn new_with_pool(
        folders: exact_service_files::AppFolders,
        assets: std::sync::Arc<dyn exact_service_files::AssetBackend>,
        picker: std::sync::Arc<dyn exact_service_files::PickedBackend>,
        replies: Replies,
        pool: ServicePool,
    ) -> Self {
        let state: std::sync::Arc<std::sync::Mutex<FileState>> = std::sync::Arc::default();
        let watch_state = state.clone();
        let service = std::sync::Arc::new(exact_service_files::HostFileService::new(
            folders,
            assets,
            picker,
            move |change| {
                let opening = {
                    let guard = watch_state.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.closed {
                        None
                    } else {
                        guard.watch_owners.get(&change.watch_id).copied()
                    }
                };
                if let Some(opening) = opening {
                    replies.push_file_changed(
                        opening,
                        exact_library_carrier::FileChangeEvent {
                            watch_id: change.watch_id,
                            kind: change.kind as u8,
                            path: change.path.to_string_lossy().into_owned(),
                        },
                    );
                }
            },
        ));
        Self {
            service,
            state,
            pool,
        }
    }

    fn close_detached_fd(fd: Option<i32>) {
        #[cfg(unix)]
        if let Some(raw) = fd {
            if raw >= 0 {
                use std::os::fd::{FromRawFd, OwnedFd};
                // SAFETY: `raw` was detached exclusively for this cancelled `open_picked` reply.
                unsafe { drop(OwnedFd::from_raw_fd(raw)) };
            }
        }
        #[cfg(not(unix))]
        let _ = fd;
    }

    fn opt_path(p: Option<std::path::PathBuf>) -> exact_plan::Value {
        use exact_plan::Value;
        match p {
            Some(path) => {
                Value::Option(Some(std::rc::Rc::new(Value::str(&path.to_string_lossy()))))
            }
            None => Value::Option(None),
        }
    }

    fn run_request(
        service: &exact_service_files::HostFileService,
        state: &std::sync::Mutex<FileState>,
        token: Token,
        req: FileRequest,
    ) -> Option<exact_library_carrier::ServiceReply> {
        use exact_library_carrier::abi::file_action as act;
        use exact_library_carrier::{FileReply, ServiceError, ServiceReply, Table};
        use exact_plan::Value;
        use exact_service_files::PickRequest;

        let map_err = |e: exact_service_files::FileError| ServiceError::new(e.code, e.message);
        let extra = Value::from_bytes(&req.extra).unwrap_or(Value::Unit);
        let opening = token.opening();
        let request_id = token.request_id();
        let scope = (opening, request_id);

        let live_before = {
            let guard = state.lock().unwrap_or_else(|e| e.into_inner());
            !guard.closed && guard.in_flight.contains(&scope)
        };
        if !live_before {
            return None;
        }

        let res = match req.action {
            act::PICK => {
                let mut pick = PickRequest {
                    persist: true,
                    ..PickRequest::default()
                };
                if let Value::List(items) = &extra {
                    if let Some(Value::Bool(dir)) = items.first() {
                        pick.is_dir = *dir;
                    }
                    if let Some(Value::Bool(multi)) = items.get(1) {
                        pick.multiple = *multi;
                    }
                    if let Some(Value::List(types)) = items.get(2) {
                        pick.types = types
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect();
                    }
                    if let Some(Value::Bool(writable)) = items.get(3) {
                        pick.writable = *writable;
                    }
                }
                let res = service.pick_for(opening, request_id, &pick).map(|items| {
                    let encoded = items
                        .into_iter()
                        .map(|item| {
                            Value::list(vec![
                                Value::str(&item.bookmark),
                                Value::str(&item.name),
                                Value::Bool(item.is_dir),
                                Self::opt_path(item.path),
                            ])
                        })
                        .collect();
                    FileReply {
                        data: None,
                        meta: Value::List(encoded).to_bytes(),
                    }
                });
                let still_live = {
                    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.in_flight_picks.remove(&scope);
                    !guard.closed && guard.in_flight.remove(&scope)
                };
                return still_live.then(|| ServiceReply::File(res.map_err(map_err)));
            }
            act::ASSET => service.read_asset(&req.arg).map(|bytes| FileReply {
                data: Some(Table::new(&bytes)),
                meta: Value::Unit.to_bytes(),
            }),
            act::OPEN_PICKED => {
                let writable = matches!(extra, Value::Bool(true));
                let opened = service.open_picked(&req.arg, writable);
                let still_live = {
                    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                    let live = !guard.closed && guard.in_flight.remove(&scope);
                    if live {
                        if let Ok(ref item) = opened {
                            if item.lease_id != 0 {
                                guard
                                    .opening_leases
                                    .entry(opening)
                                    .or_default()
                                    .push(item.lease_id);
                            }
                        }
                    }
                    live
                };
                if !still_live {
                    if let Ok(item) = opened {
                        if item.lease_id != 0 {
                            service.release_picked(item.lease_id);
                        }
                        Self::close_detached_fd(item.fd);
                    }
                    return None;
                }
                let res = opened.map(|item| FileReply {
                    data: None,
                    meta: Value::list(vec![
                        Value::Number(item.lease_id as f64),
                        Self::opt_path(item.path),
                        match item.fd {
                            Some(fd) => {
                                Value::Option(Some(std::rc::Rc::new(Value::Number(f64::from(fd)))))
                            }
                            None => Value::Option(None),
                        },
                    ])
                    .to_bytes(),
                });
                return Some(ServiceReply::File(res.map_err(map_err)));
            }
            act::CLOSE_PICKED => {
                let lease_id = match extra {
                    Value::Number(n) if n >= 0.0 => n as u64,
                    _ => 0,
                };
                if lease_id != 0 {
                    let should_release = {
                        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                        let mut removed = false;
                        if let Some(leases) = guard.opening_leases.get_mut(&opening) {
                            if let Some(pos) = leases.iter().position(|&id| id == lease_id) {
                                leases.swap_remove(pos);
                                removed = true;
                            }
                        }
                        removed
                    };
                    if should_release {
                        service.release_picked(lease_id);
                    }
                }
                Ok(FileReply {
                    data: None,
                    meta: Value::Unit.to_bytes(),
                })
            }
            act::WATCH_START => {
                let recursive = matches!(extra, Value::Bool(true));
                let path = std::path::Path::new(&req.arg);
                let watched = service.watch(path, recursive);
                let still_live = {
                    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                    let live = !guard.closed && guard.in_flight.remove(&scope);
                    if live {
                        if let Ok(watch_id) = watched {
                            guard.watch_owners.insert(watch_id, opening);
                        }
                    }
                    live
                };
                if !still_live {
                    if let Ok(watch_id) = watched {
                        service.unwatch(watch_id);
                    }
                    return None;
                }
                let res = watched.map(|watch_id| FileReply {
                    data: None,
                    meta: Value::Number(watch_id as f64).to_bytes(),
                });
                return Some(ServiceReply::File(res.map_err(map_err)));
            }
            act::WATCH_STOP => {
                let watch_id = match extra {
                    Value::Number(n) if n >= 0.0 => n as u64,
                    _ => 0,
                };
                if watch_id != 0 {
                    let removed = state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .watch_owners
                        .remove(&watch_id)
                        .is_some();
                    if removed {
                        service.unwatch(watch_id);
                    }
                }
                Ok(FileReply {
                    data: None,
                    meta: Value::Unit.to_bytes(),
                })
            }
            act::PRIVATE_READ => service.private_read(&req.arg).map(|opt| match opt {
                Some(bytes) => FileReply {
                    data: Some(Table::new(&bytes)),
                    meta: Value::Bool(true).to_bytes(),
                },
                None => FileReply {
                    data: None,
                    meta: Value::Bool(false).to_bytes(),
                },
            }),
            act::PRIVATE_WRITE => {
                let bytes = req.data.as_ref().map_or(&[][..], Table::bytes);
                service.private_write(&req.arg, bytes).map(|()| FileReply {
                    data: None,
                    meta: Value::Unit.to_bytes(),
                })
            }
            act::PRIVATE_REMOVE => service.private_remove(&req.arg).map(|()| FileReply {
                data: None,
                meta: Value::Unit.to_bytes(),
            }),
            act::PRIVATE_LIST => service.private_list(&req.arg).map(|names| FileReply {
                data: None,
                meta: Value::List(names.into_iter().map(|n| Value::str(&n)).collect()).to_bytes(),
            }),
            other => Err(exact_service_files::FileError::new(
                "E_INVALID",
                format!("unknown file action {other}"),
            )),
        };

        let still_live = {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            !guard.closed && guard.in_flight.remove(&scope)
        };
        still_live.then(|| ServiceReply::File(res.map_err(map_err)))
    }
}

#[cfg(feature = "files")]
impl FileBackend for NativeFileBackend {
    fn handle(&mut self, token: Token, req: FileRequest, replies: &Replies) {
        use exact_library_carrier::abi::file_action as act;
        use exact_library_carrier::{FileReply, ServiceError, ServiceReply};
        use exact_plan::Value;

        if req.action == act::DIRS {
            let res = self.service.dirs().map(|dirs| FileReply {
                data: None,
                meta: Value::list(vec![
                    Value::str(&dirs.data.to_string_lossy()),
                    Value::str(&dirs.caches.to_string_lossy()),
                    Value::str(&dirs.temp.to_string_lossy()),
                    Self::opt_path(dirs.shared),
                    Self::opt_path(dirs.assets),
                ])
                .to_bytes(),
            });
            replies.give_service(
                token,
                ServiceReply::File(res.map_err(|e| ServiceError::new(e.code, e.message))),
            );
            return;
        }

        let scope = (token.opening(), token.request_id());
        let is_pick = req.action == act::PICK;
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight.insert(scope);
            if is_pick {
                guard.in_flight_picks.insert(scope);
            }
        }

        let service = self.service.clone();
        let state = self.state.clone();
        let replies_job = replies.clone();
        if let Err(err) = self.pool.submit(Box::new(move || {
            if let Some(reply) = Self::run_request(&service, &state, token, req) {
                replies_job.give_service(token, reply);
            }
        })) {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight.remove(&scope);
            if is_pick {
                guard.in_flight_picks.remove(&scope);
            }
            drop(guard);
            replies.give_service(
                token,
                ServiceReply::File(Err(ServiceError::new(
                    "E_THREAD",
                    format!("failed to start file worker thread: {err}"),
                ))),
            );
        }
    }

    fn stop(&mut self, token: Token) {
        let scope = (token.opening(), token.request_id());
        let was_pick = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight.remove(&scope);
            guard.in_flight_picks.remove(&scope)
        };
        if was_pick {
            self.service.cancel_pick(scope.0, scope.1);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        let (leases, watches) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight.retain(|&(op, _)| op != opening);
            guard.in_flight_picks.retain(|&(op, _)| op != opening);
            let leases = guard.opening_leases.remove(&opening).unwrap_or_default();
            let watches: Vec<u64> = guard
                .watch_owners
                .extract_if(.., |_, &mut op| op == opening)
                .map(|(id, _)| id)
                .collect();
            (leases, watches)
        };
        self.service.cancel_opening(opening);
        for lease in leases {
            self.service.release_picked(lease);
        }
        for watch_id in watches {
            self.service.unwatch(watch_id);
        }
    }
}

#[cfg(feature = "files")]
impl Drop for NativeFileBackend {
    fn drop(&mut self) {
        let (openings, leases, watches) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.closed = true;
            let openings: std::collections::BTreeSet<u64> =
                guard.in_flight_picks.iter().map(|&(op, _)| op).collect();
            guard.in_flight.clear();
            guard.in_flight_picks.clear();
            let leases: Vec<u64> = std::mem::take(&mut guard.opening_leases)
                .into_values()
                .flatten()
                .collect();
            let watches: Vec<u64> = std::mem::take(&mut guard.watch_owners)
                .into_keys()
                .collect();
            (openings, leases, watches)
        };
        for opening in openings {
            self.service.cancel_opening(opening);
        }
        for lease in leases {
            self.service.release_picked(lease);
        }
        for watch_id in watches {
            self.service.unwatch(watch_id);
        }
    }
}

#[cfg(all(test, feature = "timers", feature = "secrets", feature = "files"))]
#[path = "services_tests.rs"]
mod tests;
