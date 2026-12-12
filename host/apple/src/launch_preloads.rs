//! Process-start requests and their boot handoff (LLP 1162.000 D4).
use crate::executor::{
    Io, Preload, PreloadControl, PreloadFact, PreloadObservation, PreloadObserver, Preloads,
};
use exact_executor::preload::{preload_url, MAX_PRELOADS};
use exact_runner::{request::PreloadWhen, DataSource, Runner};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
#[path = "launch_rust.rs"]
mod rust;
#[path = "launch_store.rs"]
mod store;
pub use store::{Endow, StoreWatch};

const BEGUN: u8 = 1;
const PREWARM: u8 = 2;
const LAUNCHED: u8 = 4;
const OPENED: u8 = 8;
static PROCESS: OnceLock<LaunchPreloads> = OnceLock::new();

/// Environment flags that give a driver ownership of requests or select another plan.
pub const EXCLUSIONS: &[&str] = &[
    "EXACT_AGENT",
    "EXACT_PLAN",
    "EXACT_DEV_PLAN",
    "EXACT_TESTS",
    "XCTestConfigurationFilePath",
    "XCTestBundlePath",
];

/// A launch's work, shared by entry points, the store and its boot.
#[derive(Clone, Default)]
pub struct LaunchPreloads(Arc<Launch>);
#[derive(Default)]
struct Launch {
    phase: AtomicU8,
    selected_update: AtomicBool,
    set: OnceLock<Set>,
    invalidated: Mutex<BTreeMap<String, u64>>,
    rust: OnceLock<Arc<rust::Running>>,
    hosts: Mutex<Vec<std::sync::Weak<StoreWatch>>>,
    early_store: Mutex<store::EarlyStore>,
    early_store_read: Condvar,
    foreground: Mutex<Vec<rust::Prepared>>,
    #[cfg(test)]
    backend: Mutex<Option<Arc<dyn exact_data::secrets::Backend>>>,
    journal: Mutex<Vec<PreloadFact>>,
    journal_pending: AtomicBool,
    marks: Mutex<Marks>,
    #[cfg(test)]
    reader: Mutex<Option<Arc<SecretReader>>>,
}
#[cfg(test)]
type SecretReader =
    dyn Fn(&str, &str, &[exact_runner::request::Preload]) -> BTreeMap<String, String> + Send + Sync;

struct DefinitionsPending(PreloadControl);
impl Drop for DefinitionsPending {
    fn drop(&mut self) {
        self.0.definitions_pending(false);
    }
}

struct Set {
    owner: Mutex<Option<Preloads>>,
    control: PreloadControl,
}
#[derive(Default)]
struct Marks {
    entries: Vec<MarkEntry>,
    tickets: BTreeMap<u64, PreloadId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreloadKind {
    Explicit,
    Automatic,
}

struct MarkEntry {
    kind: PreloadKind,
    name: String,
    mark: LaunchMark,
}

/// Index of a definition in the launch's timing marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreloadId(usize);

impl Marks {
    fn add(&mut self, kind: PreloadKind, name: String) {
        self.entries.push(MarkEntry {
            kind,
            name,
            mark: LaunchMark::default(),
        });
    }
}

/// Seconds on CACurrentMediaTime's mach_absolute_time clock; zero means unobserved.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct LaunchMark {
    /// Handed to the fetch client.
    pub handed: f64,
    /// Complete reply received.
    pub completed: f64,
    /// The batch carrying the successful fulfillment was built.
    pub committed: f64,
    /// Last runner commit sequence in that batch.
    pub sequence: u64,
}

/// The process's handoff, if a launch entry point has run.
pub fn current() -> Option<LaunchPreloads> {
    PROCESS.get().cloned()
}

/// [`current`] as a session holds it: [`crate::link::IoLinks`]'s `preloads`.
pub fn linked() -> Option<Box<dyn LaunchWork>> {
    current().map(|launch| Box::new(launch) as Box<dyn LaunchWork>)
}

/// What a session asks of the launch's work. A session reaches it only
/// through [`crate::link::IoLinks`], so an archive that links no I/O
/// carries none of it, nor the executor behind it (LLP 1047.001).
pub trait LaunchWork: Send + Sync {
    /// Whether a launch entry point started the work.
    fn started(&self) -> bool;
    /// The launch's answer to one of the boot's requests, if it has one.
    fn answer(
        &self,
        request: &exact_runner::RequestOut,
        grants: &str,
    ) -> Option<(exact_runner::Outcome, exact_runner::CompletionTiming)>;
    /// The app selected an update: the baked plan's definitions are stale.
    fn select_update(&self);
    /// Hand what is still in flight to the session's executor.
    fn adopt(&self, executor: &dyn Io);
    /// A write changed the secret `name`.
    fn drop_secret(&self, name: &str);
    /// What happened to each definition since the last call.
    fn journal(&self) -> Vec<PreloadFact>;
    /// The definition the ticket's request came from, once.
    fn fulfilled(&self, ticket: u64) -> Option<PreloadId>;
    /// These definitions' answers reached a batch at `sequence`.
    fn committed(&self, definitions: Vec<PreloadId>, sequence: u64);
    /// Watch the launch's store writes, `pending` read under the writers' lock.
    fn watch_store(&self, pending: &dyn Fn() -> bool) -> Arc<StoreWatch>;
    /// The store as read while UIKit finished launching, with its watch, for the first boot.
    fn take_store(
        &self,
        grants: &str,
        app: &str,
    ) -> Option<(Arc<StoreWatch>, crate::store::Endowed)>;
}

impl LaunchWork for LaunchPreloads {
    fn started(&self) -> bool {
        self.0.set.get().is_some()
    }
    fn answer(
        &self,
        request: &exact_runner::RequestOut,
        grants: &str,
    ) -> Option<(exact_runner::Outcome, exact_runner::CompletionTiming)> {
        self.0
            .set
            .get()?
            .control
            .settle_with_grants(request, grants)
    }
    fn select_update(&self) {
        self.0.selected_update.store(true, Ordering::Release);
        if let Some(set) = self.0.set.get() {
            set.control.select_update();
        }
    }
    fn adopt(&self, executor: &dyn Io) {
        if let Some(set) = self.0.set.get() {
            let owner = set.owner.lock().unwrap().take();
            if let Some(owner) = owner {
                if let Err(owner) = executor.adopt_preloads(owner) {
                    *set.owner.lock().unwrap() = Some(owner);
                }
            }
        }
    }
    fn drop_secret(&self, name: &str) {
        self.invalidate(name);
    }
    fn journal(&self) -> Vec<PreloadFact> {
        LaunchPreloads::journal(self)
    }
    fn fulfilled(&self, ticket: u64) -> Option<PreloadId> {
        LaunchPreloads::fulfilled(self, ticket)
    }
    fn committed(&self, definitions: Vec<PreloadId>, sequence: u64) {
        LaunchPreloads::committed(self, definitions, sequence)
    }
    fn watch_store(&self, pending: &dyn Fn() -> bool) -> Arc<StoreWatch> {
        LaunchPreloads::watch_store(self, pending)
    }
    fn take_store(
        &self,
        grants: &str,
        app: &str,
    ) -> Option<(Arc<StoreWatch>, crate::store::Endowed)> {
        LaunchPreloads::take_store(self, grants, app)
    }
}

impl dyn LaunchWork {
    /// Answer the boot's requests the launch already holds, in ticket order,
    /// up to the first it does not; the rest are the boot's to send.
    pub(crate) fn settle<D: DataSource>(
        &self,
        runner: &mut Runner<D>,
    ) -> Result<(Vec<exact_runner::RequestOut>, Vec<PreloadId>), crate::host::HostError> {
        if !self.started() {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut pending = Vec::new();
        let mut fulfilled = Vec::new();
        let mut requests = runner.take_requests();
        if requests.is_empty() {
            return Ok((pending, fulfilled));
        }
        let grants = runner.grants();
        sort_requests(&mut requests);
        let mut requests = requests.into_iter();
        while let Some(request) = requests.next() {
            if !runner.holds(request.ticket) {
                continue;
            }
            if let Some((outcome, timing)) = request
                .request
                .continuation
                .is_none()
                .then(|| self.answer(&request, &grants))
                .flatten()
            {
                let definition = self.fulfilled(request.ticket);
                if runner
                    .fulfill_measured(request.ticket, outcome, Some(timing))
                    .map_err(crate::host::HostError::Runner)?
                    .is_some()
                {
                    fulfilled.extend(definition);
                }
            } else {
                pending.push(request);
                pending.extend(requests);
                break;
            }
        }
        pending.extend(runner.take_requests());
        sort_requests(&mut pending);
        pending.retain(|request| runner.holds(request.ticket));
        Ok((pending, fulfilled))
    }
}

// The initial requests and those issued during settlement share one sort.
#[inline(never)]
fn sort_requests(requests: &mut [exact_runner::RequestOut]) {
    requests.sort_by_key(|request| request.ticket);
}

/// Read the store for the first boot while UIKit launches
/// ([`LaunchPreloads::read_store_early`]).
pub fn read_store_early<D: DataSource>(endow: Endow, new: impl FnOnce() -> D + Send + 'static) {
    if let Some(launch) = PROCESS.get() {
        launch.read_store_early(endow, new);
    }
}

/// Discard any in-flight or ready early store read so the first boot reads for
/// itself ([`LaunchPreloads::discard_store`]).
pub fn discard_store_early() {
    if let Some(launch) = PROCESS.get() {
        launch.discard_store();
    }
}

/// Whether a driver runs this process (`EXCLUSIONS`): nothing starts at launch.
fn driven() -> bool {
    EXCLUSIONS
        .iter()
        .any(|name| std::env::var_os(name).is_some())
}

/// Run the calling thread at `QOS_CLASS_USER_INTERACTIVE` (`<sys/qos.h>`).
#[allow(unsafe_code)]
fn user_interactive() {
    #[cfg(target_vendor = "apple")]
    {
        extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        // SAFETY: changes only the calling thread's class
        unsafe {
            pthread_set_qos_class_self_np(0x21, 0);
        }
    }
}

/// Begin at the top of main; the factory is evaluated only on the launch thread.
pub fn begin<D: DataSource>(prewarm: bool, factory: impl FnOnce() -> D + Send + 'static) {
    begin_plan(prewarm, &[], factory);
}
/// [`begin`] with the baked plan bytes, so unconditional root static `GET`
/// declared sources can overlap UIKit startup automatically.
pub fn begin_plan<D: DataSource>(
    prewarm: bool,
    plan: &'static [u8],
    factory: impl FnOnce() -> D + Send + 'static,
) {
    PROCESS
        .get_or_init(LaunchPreloads::default)
        .begin_with_plan(prewarm, plan, factory);
}
/// The delegate's initializer marks the real launch after prewarming.
pub fn launched<D: DataSource>(factory: impl FnOnce() -> D + Send + 'static) {
    launched_plan(&[], factory);
}
/// [`launched`] with the baked plan bytes.
pub fn launched_plan<D: DataSource>(
    plan: &'static [u8],
    factory: impl FnOnce() -> D + Send + 'static,
) {
    PROCESS
        .get_or_init(LaunchPreloads::default)
        .signal_with_plan(false, plan, factory);
}
/// A person opened this launch; foreground definitions can now leave.
pub fn opened<D: DataSource>(factory: impl FnOnce() -> D + Send + 'static) {
    opened_plan(&[], factory);
}
/// [`opened`] with the baked plan bytes.
pub fn opened_plan<D: DataSource>(
    plan: &'static [u8],
    factory: impl FnOnce() -> D + Send + 'static,
) {
    PROCESS
        .get_or_init(LaunchPreloads::default)
        .signal_with_plan(true, plan, factory);
}

impl LaunchPreloads {
    #[cfg(test)]
    fn begin<D: DataSource>(&self, prewarm: bool, factory: impl FnOnce() -> D + Send + 'static) {
        self.begin_with_plan(prewarm, &[], factory);
    }
    fn begin_with_plan<D: DataSource>(
        &self,
        prewarm: bool,
        plan: &'static [u8],
        factory: impl FnOnce() -> D + Send + 'static,
    ) {
        let previous = self
            .0
            .phase
            .try_update(Ordering::AcqRel, Ordering::Acquire, |phase| {
                (phase & BEGUN == 0)
                    .then_some(phase | BEGUN | if prewarm { PREWARM } else { LAUNCHED })
            });
        if previous.is_ok() && (!prewarm || self.0.phase.load(Ordering::Acquire) & LAUNCHED != 0) {
            self.start(plan, factory);
        }
    }
    #[cfg(test)]
    fn signal<D: DataSource>(&self, opened: bool, factory: impl FnOnce() -> D + Send + 'static) {
        self.signal_with_plan(opened, &[], factory);
    }
    fn signal_with_plan<D: DataSource>(
        &self,
        opened: bool,
        plan: &'static [u8],
        factory: impl FnOnce() -> D + Send + 'static,
    ) {
        let previous = self
            .0
            .phase
            .fetch_or(LAUNCHED | if opened { OPENED } else { 0 }, Ordering::AcqRel);
        self.start(plan, factory);
        if opened && previous & OPENED == 0 && self.0.set.get().is_some() {
            self.start_foreground();
        }
    }
    fn start<D: DataSource>(
        &self,
        plan: &'static [u8],
        factory: impl FnOnce() -> D + Send + 'static,
    ) {
        if driven() {
            return;
        }
        let mut started = false;
        self.0.set.get_or_init(|| {
            let owner = Preloads::start(Vec::new(), "", ibex2::host::Host::new);
            let control = owner.control();
            control.definitions_pending(true);
            started = true;
            Set {
                owner: Mutex::new(Some(owner)),
                control,
            }
        });
        if !started {
            return;
        }
        if self.0.selected_update.load(Ordering::Acquire) {
            self.0.set.get().unwrap().control.select_update();
        }
        let launch = self.clone();
        let spawned = std::thread::Builder::new()
            .name("exact-launch".into())
            .spawn(move || {
                let pending = DefinitionsPending(launch.0.set.get().unwrap().control.clone());
                let data = factory();
                let definitions: Vec<_> =
                    data.preloads().iter().copied().take(MAX_PRELOADS).collect();
                let grants = data.grants().to_owned();
                let entry = data.launch();
                let app = data.app_id().to_owned();
                let (declared, declared_grants) =
                    if launch.0.selected_update.load(Ordering::Acquire) {
                        (Vec::new(), String::new())
                    } else {
                        declared_preloads(plan, &definitions, &grants)
                    };
                let secrets = if definitions.is_empty() {
                    BTreeMap::new()
                } else {
                    #[cfg(test)]
                    let custom = launch.0.reader.lock().unwrap().clone();
                    #[cfg(test)]
                    match custom {
                        Some(read) => read(&grants, &app, &definitions),
                        None => crate::store::launch_secrets(&grants, &app, &definitions),
                    }
                    #[cfg(not(test))]
                    crate::store::launch_secrets(&grants, &app, &definitions)
                };
                drop(data);
                let mut marks = launch.0.marks.lock().unwrap();
                for definition in &definitions {
                    marks.add(PreloadKind::Explicit, definition.name.into());
                }
                for definition in &declared {
                    marks.add(PreloadKind::Automatic, definition.name.clone());
                }
                drop(marks);
                let control = &launch.0.set.get().unwrap().control;
                for definition in &definitions {
                    control.defined(definition.name);
                }
                launch.start_definitions(&definitions, &secrets, &grants, PreloadWhen::Start);
                launch.start_definitions(&definitions, &secrets, &grants, PreloadWhen::Foreground);
                let automatic_count = if declared.is_empty() {
                    0
                } else {
                    control.extend_automatic(
                        declared,
                        &declared_grants,
                        launch.observer(PreloadKind::Automatic),
                    )
                };
                if let Some(entry) = entry {
                    control.handed();
                    rust::run(&launch, entry, &app, &grants, &definitions, automatic_count);
                }
                control.launch_pending(None);
                drop(pending);
            });
        if spawned.is_err() {
            self.0.set.get().unwrap().control.definitions_pending(false);
        }
    }
    fn start_definitions(
        &self,
        definitions: &[exact_runner::request::Preload],
        secrets: &BTreeMap<String, String>,
        grants: &str,
        when: PreloadWhen,
    ) {
        let invalidated = self.0.invalidated.lock().unwrap();
        let mut ready = Vec::new();
        for definition in definitions.iter().filter(|d| d.when == when) {
            if definition
                .secrets
                .iter()
                .any(|name| invalidated.contains_key(*name))
            {
                self.record_definition(definition, crate::executor::PreloadEvent::DroppedBySecret);
                continue;
            }
            match Preload::fill(definition, |name| secrets.get(name).cloned()) {
                Ok(preload) => {
                    if when == PreloadWhen::Foreground
                        && self.0.phase.load(Ordering::Acquire) & OPENED == 0
                    {
                        self.0.foreground.lock().unwrap().push(rust::Prepared {
                            preload,
                            grants: grants.into(),
                            versions: definition
                                .secrets
                                .iter()
                                .map(|s| ((*s).into(), 0))
                                .collect(),
                        });
                    } else {
                        ready.push(preload);
                    }
                }
                Err(fact) => self.record_fact(fact),
            }
        }
        if let Some(set) = self.0.set.get() {
            set.control
                .extend(ready, grants, self.observer(PreloadKind::Explicit));
        }
    }
    fn record_definition(
        &self,
        definition: &exact_runner::request::Preload,
        outcome: crate::executor::PreloadEvent,
    ) {
        let origin = definition
            .fill(|_| Some("redacted".into()), preload_url)
            .ok()
            .and_then(|r| url::Url::parse(&r.url).ok())
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();
        self.record_fact(PreloadFact {
            name: definition.name.into(),
            origin,
            outcome,
        });
    }
    fn observer(&self, kind: PreloadKind) -> PreloadObserver {
        let weak = Arc::downgrade(&self.0);
        Arc::new(move |name, observation| {
            if let Some(launch) = weak.upgrade().map(LaunchPreloads) {
                launch.observe(kind, name, observation);
            }
        })
    }
    fn observe(&self, kind: PreloadKind, name: &str, observation: PreloadObservation) {
        let at = clock();
        let mut marks = self.0.marks.lock().unwrap();
        let Some(index) = marks
            .entries
            .iter()
            .position(|entry| entry.kind == kind && entry.name == name)
        else {
            return;
        };
        match observation {
            PreloadObservation::Handed => marks.entries[index].mark.handed = at,
            PreloadObservation::Complete => marks.entries[index].mark.completed = at,
            PreloadObservation::Taken(ticket) => {
                marks.tickets.insert(ticket, PreloadId(index));
            }
        }
    }
    fn invalidate(&self, name: &str) -> u64 {
        let mut versions = self.0.invalidated.lock().unwrap();
        let version = versions.entry(name.into()).or_default();
        *version += 1;
        if let Some(set) = self.0.set.get() {
            set.control.drop_secret(name);
        }
        *version
    }
    fn with_secret_version<T>(
        &self,
        name: &str,
        expected: u64,
        write: impl FnOnce(u64) -> Result<T, String>,
    ) -> Result<T, String> {
        // Compare, persist and publish in the app writers' order (LLP 1162.000 D3).
        let mut versions = self.0.invalidated.lock().unwrap();
        let version = versions.entry(name.into()).or_default();
        if *version != expected {
            return Err("launch secret changed".into());
        }
        *version += 1;
        if let Some(set) = self.0.set.get() {
            set.control.drop_secret(name);
        }
        write(*version)
    }
    fn with_secret_write<T>(&self, name: &str, write: impl FnOnce() -> T) -> T {
        let mut versions = self.0.invalidated.lock().unwrap();
        *versions.entry(name.into()).or_default() += 1;
        if let Some(set) = self.0.set.get() {
            set.control.drop_secret(name);
        }
        write()
    }
    fn start_foreground(&self) {
        let versions = self.0.invalidated.lock().unwrap();
        let mut foreground = self.0.foreground.lock().unwrap();
        for definition in foreground.drain(..) {
            if definition
                .versions
                .iter()
                .any(|(name, version)| versions.get(name).copied().unwrap_or(0) != *version)
            {
                self.record_fact(PreloadFact {
                    name: definition.preload.name.clone(),
                    origin: rust::origin(&definition.preload.request),
                    outcome: crate::executor::PreloadEvent::DroppedBySecret,
                });
            } else {
                self.extend_rust(definition.preload, &definition.grants);
            }
        }
    }
    fn extend_rust(&self, preload: Preload, grants: &str) -> bool {
        self.0.set.get().unwrap().control.extend_one(
            preload,
            grants,
            self.observer(PreloadKind::Explicit),
        )
    }
    fn record_fact(&self, fact: PreloadFact) {
        let mut journal = self.0.journal.lock().unwrap();
        journal.push(fact);
        self.0.journal_pending.store(true, Ordering::Release);
    }
    pub(crate) fn journal(&self) -> Vec<PreloadFact> {
        let mut facts = Vec::new();
        if self.0.journal_pending.load(Ordering::Acquire) {
            let mut journal = self.0.journal.lock().unwrap();
            self.0.journal_pending.store(false, Ordering::Release);
            facts = std::mem::take(&mut *journal);
        }
        if let Some(set) = self.0.set.get() {
            facts.extend(set.control.take_journal());
        }
        facts
    }
    pub(crate) fn fulfilled(&self, ticket: u64) -> Option<PreloadId> {
        self.0.marks.lock().unwrap().tickets.remove(&ticket)
    }
    pub(crate) fn committed(&self, definitions: Vec<PreloadId>, sequence: u64) {
        if definitions.is_empty() {
            return;
        }
        let mut marks = self.0.marks.lock().unwrap();
        for PreloadId(index) in definitions {
            if let Some(entry) = marks
                .entries
                .get_mut(index)
                .filter(|entry| entry.mark.committed == 0.)
            {
                entry.mark.committed = clock();
                entry.mark.sequence = sequence;
            }
        }
    }
    /// Definition order; no request bytes cross the measurement ABI.
    pub fn mark(&self, index: usize) -> Option<(String, LaunchMark)> {
        let marks = self.0.marks.lock().unwrap();
        let entry = marks.entries.get(index)?;
        Some((entry.name.clone(), entry.mark))
    }
    /// Number of launch definitions whose marks can be read.
    pub fn count(&self) -> usize {
        self.0.marks.lock().unwrap().entries.len()
    }
}

pub(crate) fn with_secret_write<T>(name: &str, write: impl FnOnce() -> T) -> T {
    match current() {
        Some(launch) => launch.with_secret_write(name, write),
        None => write(),
    }
}

#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
fn clock() -> f64 {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    extern "C" {
        fn mach_absolute_time() -> u64;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
    }
    let mut base = Timebase { numer: 0, denom: 0 };
    // SAFETY: the system writes exactly one timebase into this local value.
    unsafe {
        if mach_timebase_info(&mut base) != 0 {
            return 0.;
        }
        mach_absolute_time() as f64 * base.numer as f64 / base.denom as f64 / 1e9
    }
}
#[cfg(not(target_vendor = "apple"))]
fn clock() -> f64 {
    static ZERO: OnceLock<std::time::Instant> = OnceLock::new();
    ZERO.get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
        + 1.
}

/// Copy the name into a caller-owned buffer; null reads only its size.
#[allow(unsafe_code, clippy::not_unsafe_ptr_arg_deref)]
pub fn copy_name(index: usize, out: *mut u8, capacity: usize) -> usize {
    let Some((name, _)) = current().and_then(|p| p.mark(index)) else {
        return 0;
    };
    if !out.is_null() {
        // SAFETY: the ABI caller supplies capacity writable bytes, without aliasing the launch name.
        unsafe {
            std::ptr::copy_nonoverlapping(name.as_ptr(), out, capacity.min(name.len()));
        }
    }
    name.len()
}

/// Synthesize process-start preloads for unconditional root-component zero-arg
/// static `GET` declared sources (`plan.fetches`), so their HTTP fetches
/// overlap UIKit startup and settle synchronously in the first boot batch.
fn declared_preloads(
    plan_bytes: &[u8],
    existing: &[exact_runner::request::Preload],
    grants: &str,
) -> (Vec<Preload>, String) {
    if plan_bytes.is_empty() || existing.len() >= MAX_PRELOADS {
        return (Vec::new(), String::new());
    }
    let Ok(plan) = exact_plan::Plan::decode(plan_bytes) else {
        return (Vec::new(), String::new());
    };
    if plan.fetches.is_empty() {
        return (Vec::new(), String::new());
    }
    let budget = MAX_PRELOADS - existing.len();
    let mut out: Vec<Preload> = Vec::new();
    for resource in &plan.resources {
        if out.len() >= budget {
            break;
        }
        if resource.owner.is_some()
            || resource.late
            || resource.gate.len != 0
            || resource.each.len != 0
            || resource.args.len != 0
            || (resource.initial.len != 0 && resource.placeholder.is_none())
        {
            continue;
        }
        let source_name = plan.str(resource.source);
        if existing.iter().any(|d| d.name == source_name)
            || out.iter().any(|d| d.name == source_name)
        {
            continue;
        }
        let Some(row) = plan.fetch_named(source_name) else {
            continue;
        };
        if plan.str(row.method) != "GET" || !plan.str(row.body).is_empty() || row.params.len != 0 {
            continue;
        }
        let url = plan.str(row.url);
        if url.contains('{') || preload_url(url).is_none() {
            continue;
        }
        let mut request = exact_runner::Request::get(url);
        request.grants = Some(format!("net.fetch {}", plan.str(row.origin)));
        let mut valid = true;
        for (name, value) in plan.fetch_parts(row.headers) {
            if value.contains('{') || value.contains(['\r', '\n', '\0']) {
                valid = false;
                break;
            }
            request.headers.push((name.to_owned(), value.to_owned()));
        }
        if !valid {
            continue;
        }
        if !request
            .headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("accept"))
        {
            request
                .headers
                .push(("Accept".into(), "application/json".into()));
        }
        out.push(Preload {
            name: source_name.to_owned(),
            request,
            deadline_ms: None,
            secrets: Vec::new(),
        });
    }
    if out.is_empty() {
        return (out, String::new());
    }
    let effective = exact_runner::grants::with_declared(grants, &plan);
    (out, effective)
}

#[cfg(test)]
#[path = "launch_preloads_tests.rs"]
mod tests;
