//! The session's carrier (LLP 1172.005 E20) starts on the first call and restarts on the
//! first call after the session hears its end. Replies go back through the delivery door.
use crate::test_driver::CompileMode;
use crate::test_faults::Faults;
use exact_engine_api::{Call, CallFailure, CallFailureKind, CapabilityInfo, Reply, Ticket};
use exact_engine_carrier::{Answered, Asked, Carrier, Heard};
use exact_session_host::HostWake;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// What starts an app's carrier: given the app's directory, a command for each start, or why
/// none can start (no data crate, or one that does not build). Called once per session, and
/// only for an app whose plan has an app source; building is long work, done then.
pub type Carrying = Arc<dyn Fn(&Path) -> Result<Starts, String> + Send + Sync>;
/// A fresh command for each start of a carrier.
pub type Starts = Box<dyn Fn() -> Command + Send>;

/// The carrier `exact-session` runs: the app's data crate, built by
/// [`exact_engine_carrier::built`].
pub fn built() -> Carrying {
    Arc::new(|app| {
        let exe = exact_engine_carrier::built(app, &contract::root::checkout())?;
        Ok(Box::new(move || Command::new(&exe)))
    })
}

/// The app-source carriers a session host links. A host that serves only ordinary
/// plans can link a module factory without the collection engine that uses one.
pub struct AppCarriers {
    pub(crate) process: Carrying,
    pub(crate) build: Option<crate::cli::AppBuilder>,
    pub(crate) origin: Option<crate::origin::ProcessLink>,
    pub(crate) prepare_collection: Option<crate::origin::PrepareLink>,
    pub(crate) module: Option<ModuleFactory>,
}

impl From<Carrying> for AppCarriers {
    fn from(process: Carrying) -> Self {
        Self {
            process,
            build: None,
            origin: Some(crate::origin::start),
            prepare_collection: Some(crate::origin::PreparedCollection::compile_in),
            module: None,
        }
    }
}

impl<F> From<Arc<F>> for AppCarriers
where
    F: Fn(&Path) -> Result<Starts, String> + Send + Sync + 'static,
{
    fn from(process: Arc<F>) -> Self {
        let process: Carrying = process;
        Self::from(process)
    }
}

impl AppCarriers {
    /// Let a CLI session build imported scripts and fixed Rust queries.
    pub fn with_builder(process: Carrying, build: crate::cli::AppBuilder) -> Self {
        Self {
            build: Some(build),
            ..Self::from(process)
        }
    }

    /// A process carrier for a Rust data crate and a module factory for app.ts.
    pub fn with_module<F, M>(process: Carrying, module: F) -> Self
    where
        F: FnOnce(&Path, Vec<u8>, ModuleNotice) -> Result<M, String> + Send + 'static,
        M: FnMut(Asked) + Send + 'static,
    {
        Self {
            process,
            build: None,
            origin: None,
            prepare_collection: None,
            module: Some(Box::new(move |app, plan| {
                module_carrier(|hear| module(app, plan.encode(), hear))
            })),
        }
    }

    /// Link the writer-backed engine for a development host serving collection plans.
    pub fn with_collection_module(mut self) -> Self {
        self.origin = Some(crate::origin::start);
        self.prepare_collection = Some(crate::origin::PreparedCollection::compile_in);
        self
    }
}

type ModuleFactory = Box<dyn FnOnce(&Path, &exact_plan::Plan) -> Result<Hostless, String> + Send>;
type ModuleAsk = Box<dyn FnMut(Asked) + Send>;

/// Development observation of successful starts by a session's carrier launcher.
#[derive(Clone, Default)]
pub struct CarrierStarts {
    #[cfg(debug_assertions)]
    count: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

#[cfg(debug_assertions)]
impl CarrierStarts {
    pub fn counting() -> Self {
        Self {
            count: Some(Arc::default()),
        }
    }

    pub fn count(&self) -> usize {
        self.count
            .as_ref()
            .expect("observe starts with CarrierStarts::counting")
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

pub(crate) type Delivery<C> = (C, Reply);

/// The resource or mutation a call answers. Requests the call makes carry its capability.
#[derive(Clone)]
pub struct Issued {
    pub capability: CapabilityInfo,
    pub target: String,
}
type ModuleNotice = Arc<dyn Fn(Heard) + Send + Sync>;

enum Running {
    Process(Carrier),
    Module(ModuleAsk),
    /// Answers on the session's thread.
    Inline(ModuleWorker, ModuleNotice),
}

/// Whether a reply will come.
#[inline(never)]
fn post(running: &mut Running, issued: Issued, asked: Asked) -> bool {
    match running {
        Running::Process(process) => drop(process.ask(&asked)),
        Running::Module(ask) => ask(asked),
        Running::Inline(worker, hear) => {
            let Asked { key, source, args } = asked;
            let Some(reply) = worker(issued, source, args) else {
                return false;
            };
            hear(Heard::Answered(Answered { key, reply }));
        }
    }
    true
}

pub(crate) struct Carried<C> {
    starts: Result<Starts, String>,
    running: Option<Running>,
    #[cfg(debug_assertions)]
    starts_seen: CarrierStarts,
    generation: u64,
    sent: BTreeMap<u64, (C, String)>,
    /// The call just asked, if its HTTP reply is withheld. It never gets an answer.
    withheld: Option<C>,
    write_failure: Option<String>,
    inbox: Arc<Inbox>,
    #[cfg(test)]
    work: tests::Work,
}

pub(crate) fn failed(source: &str, why: &str) -> Reply {
    let kind = CallFailureKind::Unavailable;
    let message = format!("{source}: {why}");
    Reply::Called(Err(CallFailure::new(kind, message)))
}

impl<C> Carried<C> {
    pub fn new(starts: Result<Starts, String>, starts_seen: CarrierStarts) -> Self {
        #[cfg(not(debug_assertions))]
        let _ = starts_seen;
        Self {
            starts,
            running: None,
            #[cfg(debug_assertions)]
            starts_seen,
            generation: 0,
            sent: BTreeMap::new(),
            withheld: None,
            write_failure: None,
            inbox: Arc::default(),
            #[cfg(test)]
            work: tests::Work::default(),
        }
    }

    pub fn ask(
        &mut self,
        key: u64,
        capability: C,
        issued: Issued,
        source: String,
        args: Vec<u8>,
    ) -> Vec<Delivery<C>> {
        #[cfg(test)]
        self.work.lookup(&self.sent);
        if self.sent.contains_key(&key) {
            return vec![];
        }
        if let Err(why) = self.started() {
            return vec![(capability, failed(&source, &why))];
        }
        self.sent.insert(key, (capability, source.clone()));
        self.inbox.lock().slots.insert(key, None);
        #[cfg(test)]
        self.work.change_and_send();
        let asked = Asked { key, source, args };
        if !post(self.running.as_mut().expect("started"), issued, asked) {
            self.inbox.cancel(key);
            self.withheld = self.remove(key).map(|(capability, _)| capability);
        }
        vec![]
    }

    fn heard(&mut self, heard: Heard) -> Vec<Delivery<C>> {
        let Some(running) = self.running.as_mut() else {
            return vec![];
        };
        match heard {
            Heard::Answered(a) => self
                .remove(a.key)
                .map_or_else(Vec::new, |(capability, _)| vec![(capability, a.reply)]),
            Heard::WriteFailed(why) => {
                self.write_failure = Some(why);
                if let Running::Process(process) = running {
                    process.interrupt();
                }
                vec![]
            }
            Heard::Ended(why) => {
                let why = self.write_failure.take().unwrap_or(why);
                self.ended(why)
            }
        }
    }

    fn remove(&mut self, key: u64) -> Option<(C, String)> {
        #[cfg(test)]
        self.work.remove();
        self.sent.remove(&key)
    }

    fn started(&mut self) -> Result<(), String> {
        if self.running.is_some() {
            return Ok(());
        }
        let starts = self.starts.as_ref().map_err(String::clone)?;
        self.generation += 1;
        let generation = self.generation;
        self.inbox.lock().reset(generation);
        let inbox = self.inbox.clone();
        self.running = Some(Running::Process(Carrier::start(starts(), move |heard| {
            inbox.put(generation, heard);
        })?));
        #[cfg(debug_assertions)]
        if let Some(count) = &self.starts_seen.count {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(test)]
        self.work.start();
        Ok(())
    }

    fn ended(&mut self, why: String) -> Vec<Delivery<C>> {
        self.inbox.lock().reset(0);
        let why = match self.running.take() {
            Some(Running::Process(process)) => {
                let status = process.end();
                format!("the carrier ended ({why}; {status}); the next call starts another")
            }
            _ => why,
        };
        #[cfg(test)]
        self.work.visit(self.sent.len());
        std::mem::take(&mut self.sent)
            .into_values()
            .map(|(capability, source)| (capability, failed(&source, &why)))
            .collect()
    }
    pub fn set_wake(&self, tell: Option<HostWake>) {
        let mut wake = self.inbox.lock();
        wake.armed = false;
        wake.posted = false;
        wake.tell = tell;
    }

    pub fn begin_pump(&self, notified: bool) -> bool {
        let mut wake = self.inbox.lock();
        wake.armed = false;
        if notified {
            wake.posted = false;
        }
        std::mem::take(&mut wake.released)
    }

    pub fn arm(&self, ready: bool) {
        let tell = {
            let mut wake = self.inbox.lock();
            wake.armed = true;
            wake.post(ready)
        };
        if let Some(tell) = tell {
            tell();
        }
    }

    pub fn receive(&mut self, within: Duration) -> Vec<Delivery<C>> {
        let started = (!within.is_zero()).then(Instant::now);
        while let Some(notice) = self
            .inbox
            .next(started.map_or(Duration::ZERO, |t| within.saturating_sub(t.elapsed())))
        {
            let replies = self.heard(notice);
            if !replies.is_empty() || started.is_none_or(|t| t.elapsed() >= within) {
                return replies;
            }
        }
        vec![]
    }
}

#[derive(Default)]
struct Inbox {
    wake: Mutex<Wake>,
    available: Condvar,
}

#[derive(Default)]
struct Wake {
    tell: Option<HostWake>,
    generation: u64,
    serial: u64,
    slots: HashMap<Ticket, Option<u64>>,
    // A cancellation can remove any queued reply while holding the wake lock.
    notices: BTreeMap<u64, Heard>,
    ended: bool,
    armed: bool,
    posted: bool,
    /// The app has released a call that the owner has not been asked to take.
    released: bool,
    #[cfg(test)]
    admit_unmatched: bool,
}

impl Wake {
    fn compact(&mut self) {
        if self.slots.is_empty() && self.slots.capacity() > 256 {
            self.slots.shrink_to(64);
        }
    }

    fn reset(&mut self, generation: u64) {
        self.generation = generation;
        self.serial = 0;
        self.ended = false;
        self.slots.clear();
        self.notices.clear();
        self.compact();
    }

    fn post(&mut self, ready: bool) -> Option<HostWake> {
        if self.armed && !self.posted && (ready || self.released || !self.notices.is_empty()) {
            let tell = self.tell.clone()?;
            self.posted = true;
            return Some(tell);
        }
        None
    }

    fn admit(&mut self, heard: &Heard) -> bool {
        match heard {
            Heard::Answered(answer) => {
                #[cfg(test)]
                if self.admit_unmatched {
                    return true;
                }
                let Some(slot @ None) = self.slots.get_mut(&answer.key) else {
                    return false;
                };
                *slot = Some(self.serial);
            }
            Heard::Ended(_) => self.ended = true,
            Heard::WriteFailed(_) => {}
        }
        true
    }
}

impl Inbox {
    fn lock(&self) -> std::sync::MutexGuard<'_, Wake> {
        self.wake.lock().expect("carrier wake")
    }

    fn put(&self, generation: u64, heard: Heard) {
        let tell = {
            let mut wake = self.lock();
            if generation != wake.generation || wake.ended || !wake.admit(&heard) {
                return;
            }
            let serial = wake.serial;
            wake.serial += 1;
            wake.notices.insert(serial, heard);
            self.available.notify_one();
            wake.post(false)
        };
        if let Some(tell) = tell {
            tell();
        }
    }

    fn release(&self) {
        let tell = {
            let mut wake = self.lock();
            wake.released = true;
            wake.post(false)
        };
        if let Some(tell) = tell {
            tell();
        }
    }

    fn next(&self, within: Duration) -> Option<Heard> {
        let mut wake = self.lock();
        if !within.is_zero() && wake.notices.is_empty() {
            wake = self
                .available
                .wait_timeout_while(wake, within, |wake| wake.notices.is_empty())
                .expect("carrier wake")
                .0;
        }
        let (_, heard) = wake.notices.pop_first()?;
        if let Heard::Answered(answer) = &heard {
            wake.slots.remove(&answer.key);
        }
        wake.compact();
        Some(heard)
    }

    fn cancel(&self, key: Ticket) {
        let mut wake = self.lock();
        if let Some(Some(serial)) = wake.slots.remove(&key) {
            wake.notices.remove(&serial);
        }
        wake.compact();
    }
}

/// A resident host's carrier channel. Each call uses its engine ticket within one open
/// generation. Replies retain their own capability and enter only through the host's door.
pub struct CarrierChannel {
    carried: Carried<CapabilityInfo>,
    owned: bool,
}

impl CarrierChannel {
    /// The starter runs on the first ask and on the first ask after observed process loss.
    pub fn new(starts: Starts) -> Self {
        Self::with_starts(starts, CarrierStarts::default())
    }

    /// Prepare a channel whose launcher reports starts to the owning session.
    pub fn with_starts(starts: Starts, starts_seen: CarrierStarts) -> Self {
        Self {
            carried: Carried::new(Ok(starts), starts_seen),
            owned: false,
        }
    }

    /// A mailbox that can wake the owner when a notice arrives outside a record.
    pub fn waking(starts: Starts, starts_seen: CarrierStarts) -> Self {
        Self::with_starts(starts, starts_seen)
    }

    pub fn set_wake(&mut self, tell: Option<HostWake>) {
        self.carried.set_wake(tell);
        self.owned = true;
    }

    pub fn session_owned(&self) -> bool {
        self.owned
    }

    /// A record waits on the mailbox itself. An owner notice also consumes its posted signal.
    /// Whether [`Self::release_notice`] was called since the last pump.
    pub fn begin_pump(&mut self, notified: bool) -> bool {
        self.carried.begin_pump(notified)
    }

    /// Call this when the app releases a call outside a record. The owner is woken to take
    /// it once no pump runs.
    pub fn release_notice(&self) -> HostWake {
        let inbox = self.carried.inbox.clone();
        Arc::new(move || inbox.release())
    }

    /// Rearm after leaving the pump. The lock covers the race with a notice sent just
    /// before the pump ended. Ready replies already in the owner may also need a turn.
    pub fn arm(&mut self, ready: bool) {
        self.carried.arm(ready);
    }

    /// Send one typed call and return any immediate failures for separate delivery.
    pub fn ask(&mut self, call: Call<CapabilityInfo>) -> Vec<(CapabilityInfo, Reply)> {
        self.carried.ask(
            call.capability.ticket,
            call.capability.clone(),
            Issued {
                capability: call.capability,
                target: call.target,
            },
            call.source,
            call.args,
        )
    }

    /// Forget a cancelled ticket and discard any queued answer for it.
    pub fn cancel(&mut self, ticket: Ticket) {
        self.carried.inbox.cancel(ticket);
        self.carried.remove(ticket);
    }

    /// Whether a call is waiting for the carrier to answer it.
    pub fn is_pending(&self) -> bool {
        !self.carried.sent.is_empty()
    }

    /// Wait up to `within` for typed replies or the process's failures. Each notice
    /// examines only its own ticket, except process loss, which fails each pending ticket once.
    pub fn receive(&mut self, within: Duration) -> Vec<(CapabilityInfo, Reply)> {
        self.carried.receive(within)
    }

    /// Retire the carrier and discard pending work. The next start advances the generation.
    pub fn retire(&mut self) {
        self.carried.inbox.lock().reset(0);
        self.carried.running = None;
        self.carried.write_failure = None;
        #[cfg(test)]
        self.carried.work.visit(self.carried.sent.len());
        self.carried.sent.clear();
    }

    /// Open a hostless session with a caller-provided TypeScript carrier.
    /// With no app.ts the process launcher opens the app.
    pub fn start_app_with<F, M>(
        dir: &Path,
        app: &Path,
        hosts: crate::Hosts,
        module: F,
    ) -> Result<crate::Started, String>
    where
        F: FnOnce(&Path, Vec<u8>, ModuleNotice) -> Result<M, String> + Send + 'static,
        M: FnMut(Asked) + Send + 'static,
    {
        let carriers = AppCarriers::with_module(built(), module).with_collection_module();
        crate::start_app_verifying(dir, app, hosts, carriers, None)
    }
}

pub(super) const COLLECTION_LINK: &str =
    "An origin collection requires the collection host. Open it with the collection host entry point.";

impl AppCarriers {
    pub(super) fn select(&mut self, app: &Path) -> Result<(), String> {
        if self.module.is_none() {
            return Ok(());
        }
        let exists = |name| {
            app.join(name)
                .try_exists()
                .map_err(|why| format!("{name}: {why}"))
        };
        if !exists("app.ts")? {
            self.module = None;
        } else if exists("data/Cargo.toml")? {
            return Err(
                "Both app.ts and data/Cargo.toml exist. Keep one app source implementation.".into(),
            );
        }
        Ok(())
    }
}

fn module_carrier<M: FnMut(Asked) + Send + 'static>(
    start: impl FnOnce(ModuleNotice) -> Result<M, String>,
) -> Result<Hostless, String> {
    let (mut carried, hear) = module_inbox();
    carried.running = Some(Running::Module(Box::new(start(hear)?)));
    Ok(carried)
}

fn module_inbox() -> (Hostless, ModuleNotice) {
    let carried = Hostless::new(
        Err("The module closed. Reopen the session.".into()),
        CarrierStarts::default(),
    );
    let inbox = carried.inbox.clone();
    (carried, Arc::new(move |heard| inbox.put(0, heard)))
}

pub(crate) fn arm_session(carrier: &Hostless, tell: std::sync::mpsc::Sender<crate::Msg>) {
    carrier.set_wake(Some(Arc::new(move || {
        let _ = tell.send(crate::Msg::Carried);
    })));
    carrier.arm(false);
}

#[derive(Clone)]
pub(super) enum Module {
    Process,
    TypeScript(Vec<u8>),
    Fixed(Arc<crate::cli::RustAnswers>),
}

fn compile_module(
    app: &Path,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    build: Option<crate::cli::AppBuilder>,
) -> Result<Module, String> {
    use exact_js_ibex_compile::{compile_app_entry, AppEntry};

    if let Some(build) = build {
        if let Some(answers) = (build.rust)(app, plan)? {
            return Ok(Module::Fixed(Arc::new(answers)));
        }
    }
    if !app.join("app.ts").is_file() || app.join("data/Cargo.toml").is_file() {
        return Ok(Module::Process);
    }
    let settings = map.app_settings()?;
    let reason = if settings.is_empty() {
        let source =
            std::fs::read_to_string(app.join("app.ts")).map_err(|e| format!("read app.ts: {e}"))?;
        match compile_app_entry(&source).map_err(|e| format!("compile app.ts: {e}"))? {
            AppEntry::Standalone(bytes) => return Ok(Module::TypeScript(bytes)),
            AppEntry::NeedsBundle(import) => format!("importing {import:?}"),
        }
    } else {
        "with public settings".into()
    };
    let build = build.ok_or_else(|| {
        format!("compile app.ts {reason}: run exact test with the TypeScript build tools")
    })?;
    let declarations = map
        .publication_declarations(plan, true, false)?
        .ok_or("missing TypeScript declarations for app.ts")?;
    let sources =
        exact_core_plan::app_sources(declarations.widget_sources.as_ref().unwrap_or(plan));
    let bytes = (build.typescript)(crate::cli::TypeScriptInput {
        app,
        declarations: &declarations.text,
        sources: &sources,
        settings,
        api_bases: map.api_bases(),
    })
    .map_err(|e| format!("compile app.ts {reason}: {e}"))?;
    Ok(Module::TypeScript(bytes))
}

/// Answers a call, or gives nothing where the reply to its HTTP request is withheld.
pub type ModuleWorker = Box<dyn Fn(Issued, String, Vec<u8>) -> Option<Reply> + Send>;

impl crate::startup::SuiteBuild {
    /// Share the build or its diagnostic across cases, with fresh script globals per engine.
    pub(super) fn worker(
        &self,
        app: &Path,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        faults: Option<&Faults>,
        mode: CompileMode,
    ) -> Result<Option<ModuleWorker>, String> {
        let compile = || compile_module(app, plan, map, self.bundle);
        let module = match &self.cache {
            Some(cell) => cell.get_or_init(compile).clone()?,
            None => compile()?,
        };
        Ok(match module {
            Module::Process => None,
            Module::Fixed(answers) => Some(Box::new(move |_, source, args| {
                let key = (source, args);
                Some(match answers.get(&key) {
                    Some(bytes) => Reply::Called(Ok(bytes.clone())),
                    None => failed(&key.0, "Missing Rust answer for these arguments"),
                })
            })),
            Module::TypeScript(bytes) => Some(script_worker(plan, bytes, faults, mode)?),
        })
    }
}

/// In an authored test the test answers what the script requests. The verifier withholds
/// each HTTP reply, as it does for a Contract source.
fn script_worker(
    plan: &exact_plan::Plan,
    bytes: Vec<u8>,
    _faults: Option<&Faults>,
    _mode: CompileMode,
) -> Result<ModuleWorker, String> {
    use exact_js_ibex::IbexCarrierWorker;
    let config = exact_js_api::EngineConfig::default();
    let thread = "exact-test-ibex";
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if _faults.is_some() || matches!(_mode, CompileMode::Verification) {
        use exact_js_ibex::carrier::{HostlessReplies, LocalRequest};
        let mut names = HashMap::new();
        for m in crate::test_faults::imported_modules(plan) {
            let key = (
                plan.str(m.package).to_owned(),
                plan.str(m.declared).to_owned(),
            );
            names.insert(key, plan.str(plan.source(m.source).name).to_owned());
        }
        let local = _faults.filter(|_| !names.is_empty()).cloned().map(|table| {
            Box::new(move |request: LocalRequest| {
                let key = (request.package, request.operation);
                let name = names.get(&key).ok_or_else(|| {
                    CallFailure::new(CallFailureKind::UnknownSource, "undeclared local operation")
                })?;
                table.lock().local_reply(name)
            }) as _
        });
        let replies = _faults.filter(|_| !matches!(_mode, CompileMode::Verification));
        let http = crate::test_http::Http::new(replies.cloned());
        let issued = http.clone();
        let replies = HostlessReplies {
            http: Arc::new(http.clone()),
            issued: Box::new(move || issued.target()),
            local,
        };
        let worker =
            IbexCarrierWorker::start_hostless(plan.encode(), bytes, config, thread, replies)?;
        return Ok(Box::new(move |issued, source, args| {
            http.begin(issued);
            http.end(worker.call(source, args))
        }));
    }
    let worker = IbexCarrierWorker::start(plan.encode(), bytes, config, thread)?;
    Ok(Box::new(move |_, source, args| {
        Some(worker.call(source, args))
    }))
}

pub(super) fn inline_carrier(
    worker: ModuleWorker,
    tell: std::sync::mpsc::Sender<crate::Msg>,
) -> Hostless {
    let (mut carried, hear) = module_inbox();
    carried.running = Some(Running::Inline(worker, hear));
    arm_session(&carried, tell);
    carried
}

/// Hand the calls the engine released to the carrier, and deliver what fails at once, until
/// nothing more is released.
pub(crate) fn ask<E: crate::Carries + crate::Resolved + crate::Provenance>(
    state: &mut crate::state::State<E>,
    carried: &mut Option<Hostless>,
    key: &mut u64,
    faults: Option<&Faults>,
) {
    use crate::test_faults::Release;
    loop {
        let fetched = faults.is_some_and(|f| state.serve_fetches(f));
        let asked = state.take_asked();
        if asked.is_empty() && !fetched {
            return;
        }
        let replies: Vec<_> = asked
            .into_iter()
            .flat_map(|asked| {
                let capability = (asked.epoch, asked.ticket);
                if let Some(reply) = asked.saved {
                    return vec![(capability, reply)];
                }
                if let Some(faults) = faults {
                    if !state.test_live(asked.ticket) {
                        return vec![];
                    }
                    let mut table = faults.lock();
                    if table.deliver(Release::Call(&asked.source), |reply, fixture| {
                        state.test_delivery(asked.ticket, reply, fixture)
                    }) {
                        return vec![];
                    }
                    if table.hold_browser && asked.source == "openBrowser" && state.hold_browser(asked.ticket) {
                        return vec![];
                    }
                    table.carrier_asks += usize::from(carried.is_some());
                }
                let Some(carrier) = carried.as_mut() else {
                    let why = "no app carrier is configured; start the session with the app's data carrier";
                    return vec![(capability, failed(&asked.source, why))];
                };
                *key += 1;
                let ready = carrier.ask(*key, capability, asked.issued, asked.source, asked.args);
                if let Some((_, ticket)) = carrier.withheld.take() {
                    state.withhold(ticket);
                }
                if let Some(faults) = faults {
                    state.sent(&mut faults.lock().sent);
                }
                ready
            })
            .collect();
        for ((epoch, ticket), reply) in replies {
            state.called(epoch, ticket, reply);
        }
    }
}

pub(crate) type Hostless = Carried<(u64, Ticket)>;

#[cfg(test)]
#[path = "carried_tests.rs"]
mod tests;
