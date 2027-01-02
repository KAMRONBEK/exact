//! The session's carrier (LLP 1172.005 E20) starts on the first call and restarts on the
//! first call after the session hears its end. Replies go back through the delivery door.
use crate::test_driver::CompileMode;
use crate::test_faults::Faults;
use exact_engine_api::{Call, CallFailure, CallFailureKind, CapabilityInfo, Reply, Ticket};
use exact_engine_carrier::{Answered, Asked, Carrier, Given, Heard, Nothing, SourceHost};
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
        if !app.join("data/Cargo.toml").is_file() {
            return Err("No app source implementation found. Export the source from app.ts or use exact_app::export! in app.rs beside app.contract.".into());
        }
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
pub(crate) type ModuleNotice = Arc<dyn Fn(Heard) + Send + Sync>;

enum Running {
    Process(Carrier),
    Module(ModuleAsk),
    /// Answers on the session's thread, with the verifier's answers to direct package calls.
    Inline(
        ModuleWorker,
        ModuleNotice,
        Option<crate::test_driver::DirectAnswers>,
    ),
    /// The functions of `app.ts`, whose requests the session answers.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Script(crate::scripts::Scripts),
    /// Compiled app code, alone or beside a script or live data crate.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Libraries(crate::libraries::HostlessLibraries),
}

/// Whether a reply will come.
#[inline(never)]
fn post(running: &mut Running, issued: Issued, asked: Asked) -> bool {
    match running {
        Running::Process(process) => drop(process.ask(&asked)),
        Running::Module(ask) => ask(asked),
        Running::Inline(worker, hear, _) => {
            let Asked { key, source, args } = asked;
            let Some(reply) = worker(issued, source, args) else {
                return false;
            };
            hear(Heard::Answered(Answered { key, reply }));
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Running::Script(scripts) => scripts.ask(issued, asked),
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Running::Libraries(libraries) => libraries.ask(issued, asked),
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
    /// What a query of the carrier may ask for.
    host: Box<dyn SourceHost + Send>,
    inbox: Arc<Inbox>,
    #[cfg(test)]
    work: tests::Work,
}

pub(crate) fn failed(source: &str, why: &str) -> Reply {
    let kind = CallFailureKind::Unavailable;
    let message = format!("{source}: {why}");
    Reply::Called(Err(CallFailure::new(kind, message)))
}

/// Why a session does not answer an operation of a package.
pub(crate) fn no_host(package: &str, operation: &str) -> String {
    // The compiler puts `local/` before an Exact package whose calls the session carries.
    let named = package.strip_prefix("local/");
    let package = named
        .filter(|name| name.starts_with('@'))
        .unwrap_or(package);
    format!("this session has no host whose `{package}` can answer `{operation}`; answer it in `exact test`, or run the app on a host")
}

/// The answer to a call of a session actor that a reset has ended.
pub(crate) fn retired(source: &str) -> Reply {
    failed(source, "[js:retired]")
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
            host: Box::new(Nothing),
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
            self.withheld = self.cancel(key);
        }
        vec![]
    }

    fn is_module(&self) -> bool {
        matches!(self.running, Some(Running::Module(_)))
    }

    /// The verifier's answer to a package call that Contract makes itself.
    fn direct(&self, source: &str, args: &[u8]) -> Option<Reply> {
        match &self.running {
            Some(Running::Inline(_, _, Some(answer))) => answer(source, args),
            _ => None,
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn scripts(&mut self) -> Option<&mut crate::scripts::Scripts> {
        match &mut self.running {
            Some(Running::Script(scripts)) => Some(scripts),
            _ => None,
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn libraries(&mut self) -> Option<&mut crate::libraries::HostlessLibraries> {
        match &mut self.running {
            Some(Running::Libraries(libraries)) => Some(libraries),
            _ => None,
        }
    }

    pub(super) fn pending(&self) -> bool {
        !self.sent.is_empty()
    }

    /// Whether a compiled library call is actively executing (or has an undelivered notice in the
    /// inbox) so `settle` waits for it instead of returning before the call parks or answers.
    pub fn library_busy(&self) -> bool {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if let Some(Running::Libraries(libraries)) = &self.running {
            return libraries.busy() || !self.inbox.lock().notices.is_empty();
        }
        false
    }

    /// When an open stream of compiled app code stops holding up `settle`.
    pub fn next_quiet(&self) -> Option<Instant> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if let Some(Running::Libraries(libraries)) = &self.running {
            return libraries.next_quiet();
        }
        None
    }

    /// `awaits` says whether the session still waits for the call that asks its host for something.
    fn heard(&mut self, heard: Heard, awaits: impl FnOnce(&C) -> bool) -> Vec<Delivery<C>> {
        if self.running.is_none() {
            return vec![];
        }
        match heard {
            Heard::Answered(a) => self
                .remove(a.key)
                .map_or_else(Vec::new, |(capability, _)| vec![(capability, a.reply)]),
            Heard::Needs(key, need) => {
                let given = match self.sent.get(&key).is_some_and(|(call, _)| awaits(call)) {
                    true => self.host.give(need),
                    false => {
                        self.cancel(key);
                        Given::Dropped
                    }
                };
                if let Some(Running::Process(process)) = &mut self.running {
                    drop(process.give(given));
                }
                vec![]
            }
            Heard::Woke => vec![],
            Heard::WriteFailed(why) => {
                self.write_failure = Some(why);
                if let Some(Running::Process(process)) = &mut self.running {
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

    /// Serve what the queries of a carrier process ask for.
    pub fn serving(mut self, host: impl SourceHost + Send + 'static) -> Self {
        self.host = Box::new(host);
        self
    }

    /// Forget a call and any queued answer to it.
    pub fn cancel(&mut self, key: u64) -> Option<C> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if let Some(worker) = self.libraries().and_then(|libs| libs.queries.as_mut()) {
            worker.cancel(key);
        }
        self.inbox.cancel(key);
        self.remove(key).map(|(capability, _)| capability)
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

    /// Whether the data source woke since the last take. It waits until no call is out, so
    /// that a source which wakes faster than it answers still gets its answers shown.
    pub fn take_woken(&self) -> bool {
        let mut wake = self.inbox.lock();
        wake.slots.is_empty() && std::mem::take(&mut wake.woken)
    }

    pub fn receive(
        &mut self,
        within: Duration,
        mut awaits: impl FnMut(&C) -> bool,
    ) -> Vec<Delivery<C>> {
        let started = (!within.is_zero()).then(Instant::now);
        while let Some(notice) = self
            .inbox
            .next(started.map_or(Duration::ZERO, |t| within.saturating_sub(t.elapsed())))
        {
            let replies = self.heard(notice, &mut awaits);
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
    /// The data source asks to be read again.
    woken: bool,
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
        self.woken = false;
        self.slots.clear();
        self.notices.clear();
        self.compact();
    }

    fn post(&mut self, ready: bool) -> Option<HostWake> {
        let ready = ready
            || self.released
            || !self.notices.is_empty()
            || self.woken && self.slots.is_empty();
        if self.armed && !self.posted && ready {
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
            Heard::WriteFailed(_) | Heard::Needs(..) => {}
            Heard::Woke => self.woken = true,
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
            if heard != Heard::Woke {
                let serial = wake.serial;
                wake.serial += 1;
                wake.notices.insert(serial, heard);
                self.available.notify_one();
            }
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

    /// Whether the data source asks to be read again, and no call is out.
    pub fn take_woken(&mut self) -> bool {
        self.carried.take_woken()
    }

    /// Forget a cancelled ticket and discard any queued answer for it.
    pub fn cancel(&mut self, ticket: Ticket) {
        self.carried.cancel(ticket);
    }

    /// Whether a call is waiting for the carrier to answer it.
    pub fn is_pending(&self) -> bool {
        !self.carried.sent.is_empty()
    }

    /// Wait up to `within` for typed replies or the process's failures. Each notice
    /// examines only its own ticket, except process loss, which fails each pending ticket once.
    pub fn receive(&mut self, within: Duration) -> Vec<(CapabilityInfo, Reply)> {
        // The owner cancels each ticket that it stops waiting for.
        self.carried.receive(within, |_| true)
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
    Withheld,
    Unimplemented,
    TypeScript(Vec<u8>),
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Compiled {
        library: crate::libraries::BuiltLibrary,
        script: Option<Vec<u8>>,
        queries: bool,
    },
}

/// The code of a refusal by a computer without the TypeScript tools.
const TOOLS_MISSING: &str = "[contract-ts-tools-missing]";

fn compile_ts_module(
    app: &Path,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    build: Option<crate::cli::AppBuilder>,
    keeps_secrets: bool,
    exclude_sources: &[String],
    direct: bool,
) -> Result<Vec<u8>, String> {
    use exact_js_ibex_compile::{compile_app_entry, AppEntry};

    let settings = map.app_settings()?;
    let actor = actor(map);
    let mut alone = None;
    let reason = if direct {
        " with exact:app or exact:table".into()
    } else if !actor.is_empty() {
        " with dataActor".into()
    } else if settings.is_empty() {
        let source =
            std::fs::read_to_string(app.join("app.ts")).map_err(|e| format!("read app.ts: {e}"))?;
        match compile_app_entry(&source) {
            Ok(AppEntry::Standalone(bytes)) => return Ok(bytes),
            Ok(AppEntry::NeedsBundle(import)) => format!(" importing {import:?}"),
            Err(error) => {
                alone = Some(format!("compile app.ts: {error}"));
                String::new()
            }
        }
    } else {
        " with public settings".into()
    };
    // The full build can bundle a lazy import, trap a browser read or bind
    // the runtime key checks. Keep the standalone error if the tools are absent.
    if build.is_none() {
        if let Some(why) = alone {
            return Err(why);
        }
    }
    let build = build.ok_or_else(|| {
        format!("compile app.ts{reason}: run exact test with the TypeScript build tools")
    })?;
    let mut declarations = map
        .publication_declarations_excluding(plan, true, false, exclude_sources)?
        .ok_or("missing TypeScript declarations for app.ts")?;
    match map.tested() {
        None | Some("ios" | "macos" | "android") => {
            map.declare_stream_reads(plan, &mut declarations.text, true)
        }
        Some("linux" | "windows") => map.declare_stream_reads(plan, &mut declarations.text, false),
        _ => {}
    }
    let mut sources =
        exact_core_plan::app_sources(declarations.widget_sources.as_ref().unwrap_or(plan));
    if !exclude_sources.is_empty() {
        sources.retain(|name| !exclude_sources.contains(name));
    }
    let secrets = keeps_secrets
        .then(|| -> Result<_, String> {
            Ok(crate::cli::ReservedSecrets {
                auth: contract::Manifest::read(app)?.auth()?.map(|a| a.secret),
                headers: exact_core_plan::secret_header_names(plan),
            })
        })
        .transpose()?;
    let bytes = (build.typescript)(crate::cli::TypeScriptInput {
        app,
        declarations: &declarations.text,
        sources: &sources,
        settings,
        api_bases: map.api_bases(),
        secrets,
        actor: &actor,
        direct,
    })
    .map_err(|e| format!("compile app.ts{reason}: {e}"));
    match (bytes, alone) {
        (Err(why), Some(first)) if why.contains(TOOLS_MISSING) => Err(first),
        (bytes, _) => bytes,
    }
}

fn compile_module(
    app: &Path,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    build: Option<crate::cli::AppBuilder>,
    keeps_secrets: bool,
) -> Result<Module, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let found = exact_library_build::detect_all_for(app, exact_library_build::Host::Hostless)?;
        if !found.is_empty() {
            let langs: Vec<_> = found.iter().map(|(l, _)| *l).collect();
            let plan_sources = exact_core_plan::app_sources(plan);
            let by_lang = exact_library_build::check_all_sources(
                app,
                exact_library_build::Host::Hostless,
                &plan_sources,
            )?;
            let own: Vec<String> = by_lang.into_iter().flat_map(|(_, srcs)| srcs).collect();
            let uses_direct =
                exact_library_build::uses_direct(app, exact_library_build::Host::Hostless);
            let uses_source = plan_sources.iter().any(|name| own.contains(name));
            if uses_source || uses_direct {
                let remaining: Vec<String> = plan_sources
                    .iter()
                    .filter(|name| !own.contains(name))
                    .cloned()
                    .collect();
                let has_ts = app.join("app.ts").is_file();
                let queries = !remaining.is_empty() && !has_ts;
                if queries {
                    let Some(package) = map
                        .admitted_manifest()
                        .and_then(|(m, _)| m.json.pointer("/rust/module/package")?.as_str())
                    else {
                        let files: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
                        return Err(format!(
                            "No source exports {}; export them from {} or app.ts.",
                            remaining.join(", "),
                            files.join(", ")
                        ));
                    };
                    exact_engine_carrier::live::admit(
                        app,
                        package,
                        map.collection_source().is_some(),
                    )?;
                }
                let library = crate::libraries::build_library(app, plan, &langs, &own)?;
                let script = if has_ts && (!remaining.is_empty() || uses_direct) {
                    Some(compile_ts_module(
                        app,
                        plan,
                        map,
                        build,
                        keeps_secrets,
                        &own,
                        uses_direct,
                    )?)
                } else {
                    None
                };
                return Ok(Module::Compiled {
                    library,
                    script,
                    queries,
                });
            }
        }
    }
    if app.join("data/Cargo.toml").is_file() {
        return Ok(Module::Process);
    }
    if !app.join("app.ts").is_file() {
        return Ok(Module::Unimplemented);
    }
    compile_ts_module(app, plan, map, build, keeps_secrets, &[], false).map(Module::TypeScript)
}

/// The sources that `dataActor` names.
fn actor(map: &contract::SourceMap) -> Vec<String> {
    map.admitted_manifest()
        .map_or_else(Vec::new, |(manifest, _)| manifest.data_actor())
}

/// Answers a call, or gives nothing where the reply to its HTTP request is withheld.
pub type ModuleWorker = Box<dyn Fn(Issued, String, Vec<u8>) -> Option<Reply> + Send>;

const BROWSER_RUN: &str =
    "The tests of this app need the browser run, `exact test web`, which takes the same files.";

impl crate::startup::SuiteBuild {
    /// Why an app that no engine could start cannot run in a test: `engine`, and what
    /// `app.ts` would be refused for next.
    pub(super) fn refusals(
        &self,
        engine: String,
        app: &Path,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        mode: CompileMode,
    ) -> String {
        if !mode.is_authored() || exact_core_plan::app_sources(plan).is_empty() {
            return engine;
        }
        match self.module(app, plan, map, true, mode) {
            Ok(_) => engine,
            // The engine's refusal already ends with the browser run.
            Err(why) => format!("{}\n{engine}", why.trim_end_matches(BROWSER_RUN).trim_end()),
        }
    }

    /// Share the build or its diagnostic across cases, with fresh script globals per engine.
    fn module(
        &self,
        app: &Path,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        keeps_secrets: bool,
        mode: CompileMode,
    ) -> Result<Module, String> {
        // A tool can be the only caller. Keep external programs out of the walk and
        // its replays, without caching that choice for the authored cases.
        if mode.is_verification()
            && !plan.tools.is_empty()
            && (!app.join("app.ts").is_file()
                || app.join("data/Cargo.toml").is_file()
                || exact_library_build::file(app, exact_library_build::Host::Hostless).is_some())
        {
            return Ok(Module::Withheld);
        }
        let compile = || {
            compile_module(app, plan, map, self.bundle, keeps_secrets).map_err(|why| {
                let on_web = matches!(
                    mode,
                    CompileMode::Authored | CompileMode::AuthoredFor("web")
                );
                match self.bundle {
                    Some(build) if on_web && (build.web)(app, plan, map) => {
                        format!("{why}\n{BROWSER_RUN}")
                    }
                    _ => why,
                }
            })
        };
        match &self.cache {
            Some(cell) => cell.get_or_init(compile).clone(),
            None => compile(),
        }
    }

    pub(super) fn worker(
        &self,
        app: &Path,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        native: Option<crate::test_driver::NativeAnswers>,
    ) -> Result<Option<ModuleWorker>, String> {
        let mode = CompileMode::Verification;
        let module = self.module(app, plan, map, keeps_secrets(None, mode), mode)?;
        match (module, native) {
            (Module::Withheld, None) => Ok(None),
            (module, None) => answers(module, plan, None, mode),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            (Module::TypeScript(bytes), Some(provider)) => Ok(Some(
                script(plan, bytes, None, Some(provider), Vec::new())?.withholding(),
            )),
            _ => Err(
                "a provider answers package calls from app.ts, and this app's calls run elsewhere"
                    .into(),
            ),
        }
    }

    /// Answer calls on the session's thread, which also answers their requests to a server.
    pub(super) fn carrier(
        &self,
        app: &Path,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        faults: Option<&Faults>,
        mode: CompileMode,
        tell: Tell,
        _process: &Carrying,
    ) -> Result<Option<Hostless>, String> {
        let module = self.module(app, plan, map, keeps_secrets(faults, mode), mode)?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        match module {
            Module::TypeScript(bytes) => {
                let script = script(
                    plan,
                    bytes,
                    faults,
                    self.native.as_ref().map(|open| open()),
                    Vec::new(),
                )?;
                if !mode.is_verification() {
                    let actor = actor(map);
                    let run =
                        |hear| Running::Script(crate::scripts::Scripts::new(script, actor, hear));
                    return Ok(Some(inline_carrier(run, tell)));
                }
                let worker = script.withholding();
                return Ok(Some(inline_carrier(
                    |hear| Running::Inline(worker, hear, self.direct.clone()),
                    tell,
                )));
            }
            Module::Compiled {
                library,
                script: script_bytes,
                queries,
            } => {
                let actor = actor(map);
                let native = self.native.as_ref().map(|open| open());
                let (mut carried, hear) = module_inbox();
                let mut libs = crate::libraries::HostlessLibraries::open(
                    &library,
                    plan,
                    faults,
                    script_bytes,
                    actor,
                    |bytes, direct| script(plan, bytes, faults, native, direct),
                    hear,
                    tell.clone(),
                )?;
                if queries {
                    let worker = for_process(app, Ok(_process(app)?), faults, mode);
                    arm_session(&worker, tell.clone());
                    libs.queries = Some(Box::new(worker));
                }
                carried.running = Some(Running::Libraries(libs));
                arm_session(&carried, tell);
                return Ok(Some(carried));
            }
            other => {
                let worker = answers(other, plan, faults, mode)?;
                return Ok(worker.map(|worker| {
                    inline_carrier(|hear| Running::Inline(worker, hear, None), tell)
                }));
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let worker = answers(module, plan, faults, mode)?;
            Ok(worker
                .map(|worker| inline_carrier(|hear| Running::Inline(worker, hear, None), tell)))
        }
    }
}

/// What answers the calls of an app whose module is built, or `None` for a data process.
fn answers(
    module: Module,
    plan: &exact_plan::Plan,
    faults: Option<&Faults>,
    mode: CompileMode,
) -> Result<Option<ModuleWorker>, String> {
    Ok(match module {
        Module::Process => None,
        Module::Withheld => Some(Box::new(|_, _, _| None)),
        Module::Unimplemented if !mode.is_authored() => None,
        Module::Unimplemented => {
            let faults = faults.cloned();
            Some(Box::new(move |_, source, _| {
                if let Some(faults) = &faults {
                    let mut table = faults.lock();
                    if table.calling_tool {
                        return Some(Reply::Called(Err(table.missing_module(&source))));
                    }
                }
                Some(failed(
                    &source,
                    "no app source implementation found; export the app's sources from app.ts or compiled app code (app.rs, app.c, app.swift) beside app.contract",
                ))
            }))
        }
        Module::TypeScript(bytes) => Some(script_worker(plan, bytes, faults, mode)?),
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Module::Compiled {
            library,
            script: None,
            queries: false,
        } => Some(crate::libraries::verification_worker(library, plan)),
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Module::Compiled { .. } => None,
    })
}

/// Whether an authored test or the verifier's walk runs the script, and so answers its HTTP
/// requests and keeps its secrets.
fn keeps_secrets(faults: Option<&Faults>, mode: CompileMode) -> bool {
    faults.is_some() || mode.is_verification()
}

/// The carrier of an app's data crate. Without a test, its queries get no secrets or files.
pub(crate) fn for_process(
    app: &Path,
    starts: Result<Starts, String>,
    faults: Option<&Faults>,
    mode: CompileMode,
) -> Hostless {
    let carried = Hostless::new(starts, CarrierStarts::default());
    match keeps_secrets(faults, mode) {
        true => carried.serving(crate::test_faults::served(app, faults)),
        false => carried,
    }
}

/// The verifier withholds each HTTP reply to a script, as it does for a Contract source.
fn script_worker(
    plan: &exact_plan::Plan,
    bytes: Vec<u8>,
    _faults: Option<&Faults>,
    _mode: CompileMode,
) -> Result<ModuleWorker, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if _mode.is_verification() {
        return Ok(script(plan, bytes, _faults, None, Vec::new())?.withholding());
    }
    let config = exact_js_api::EngineConfig::default();
    let worker =
        exact_js_ibex::IbexCarrierWorker::start(plan.encode(), bytes, config, "exact-test-ibex")?;
    Ok(Box::new(move |_, source, args| {
        Some(worker.call(source, args))
    }))
}

/// Authored tests supply reply tables. A verifier can run a provider instead.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn script(
    plan: &exact_plan::Plan,
    bytes: Vec<u8>,
    faults: Option<&Faults>,
    native: Option<crate::test_driver::NativeAnswers>,
    direct: Vec<exact_library_session::Library>,
) -> Result<crate::scripts::Script, String> {
    let mut names = HashMap::new();
    for m in crate::test_faults::imported_modules(plan) {
        let key = (
            plan.str(m.package).to_owned(),
            plan.str(m.declared).to_owned(),
        );
        names.insert(key, plan.str(plan.source(m.source).name).to_owned());
    }
    let table = faults.cloned();
    let mut streams = crate::scripts::loops::streams(plan);
    if let Some(table) = &table {
        for name in table.lock().loops.keys() {
            if let Some((package, operation)) = crate::test_faults::compiled_call(name) {
                streams.insert((package.into(), operation.into()), name.clone());
            }
        }
    }
    let local = (!names.is_empty() || !streams.is_empty()).then(|| {
        Box::new(move |request: exact_js_ibex::LocalRequest| {
            let key = (request.package, request.operation);
            let name = names.get(&key).ok_or_else(|| {
                CallFailure::new(CallFailureKind::UnknownSource, "undeclared local operation")
            })?;
            if let Some(table) = &table {
                if let Some(reply) = table.lock().local_reply(name, native.is_some()) {
                    return reply;
                }
            }
            if let Some(provider) = &native {
                let (package, operation) = key;
                return provider(exact_js_ibex::LocalRequest {
                    package,
                    operation,
                    ..request
                });
            }
            let why = no_host(&key.0, &key.1);
            Err(CallFailure::new(CallFailureKind::Unavailable, why))
        }) as _
    });
    let secrets = crate::test_faults::KeptSecrets(faults.cloned());
    let test = faults.and_then(|faults| {
        let table = faults.lock();
        Some((table.clock.clone()?, faults.console_sink()))
    });
    crate::scripts::Script::start(plan.encode(), bytes, local, secrets, test, direct, streams)
}

fn inline_carrier(running: impl FnOnce(ModuleNotice) -> Running, tell: Tell) -> Hostless {
    let (mut carried, hear) = module_inbox();
    carried.running = Some(running(hear));
    arm_session(&carried, tell);
    carried
}

type Tell = std::sync::mpsc::Sender<crate::Msg>;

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
        if let Some(faults) = faults {
            state.sync_test_context(faults);
        }
        let mut moved = faults.is_some_and(|f| state.serve_fetches(f));
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            if carried.as_mut().and_then(Hostless::libraries).is_some() {
                moved |= crate::libraries::run(state, carried, faults);
            } else {
                moved |= crate::scripts::run(state, carried, faults);
            }
        }
        if let Some(faults) = faults {
            state.subscribe_asked(faults);
            state.record_met(faults);
        }
        let asked = state.take_asked();
        if asked.is_empty() && !moved {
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
                    if table.presents.contains(&asked.source) && !state.pressed(asked.ticket) {
                        // The message of an Android, Linux or browser host.
                        let why = "Presentation needs a foreground user action";
                        let refused = CallFailure::new(CallFailureKind::Unavailable, why);
                        return vec![(capability, Reply::Called(Err(refused)))];
                    }
                    if table.deliver(Release::Call(&asked.source), asked.ticket, |reply, fixture| {
                        state.test_delivery(asked.ticket, reply, fixture)
                    }) {
                        return vec![];
                    }
                    if table.hold_browser && asked.source == "openBrowser" && state.hold_browser(asked.ticket) {
                        return vec![];
                    }
                    table.carrier_asks += usize::from(carried.is_some());
                }
                // A host's own module answers packages too.
                if !carried.as_ref().is_some_and(Carried::is_module) {
                    if let Some(why) = state.lacks_host(&asked.source) {
                        // A replay answers the call only where the verifier's walk does.
                        if faults.is_none() && state.mode.is_verification() {
                            let carried = carried.as_ref();
                            if let Some(reply) = carried.and_then(|c| c.direct(&asked.source, &asked.args)) {
                                return vec![(capability, reply)];
                            }
                            state.withhold(asked.ticket);
                            return vec![];
                        }
                        return vec![(capability, failed(&asked.source, &why))];
                    }
                }
                let Some(carrier) = carried.as_mut() else {
                    let why = "no app carrier is configured; start the session with the app's data carrier";
                    return vec![(capability, failed(&asked.source, why))];
                };
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if carrier.scripts().is_some_and(|scripts| scripts.shares(&asked.source))
                    || carrier
                        .libraries()
                        .is_some_and(|libraries| libraries.shares_actor(&asked.source))
                {
                    state.ask_actor(asked.ticket, &asked.source);
                }
                *key += 1;
                let ready = carrier.ask(*key, capability, asked.issued, asked.source, asked.args);
                if let Some((_, ticket)) = carrier.withheld.take() {
                    state.withhold(ticket);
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
