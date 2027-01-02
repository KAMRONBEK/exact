//! The app.ts module that `dataActor` keeps for a session (LLP 1192 D1). It runs on a worker of its
//! own, which also carries its timers, requests and WebSockets. A reset gives the worker a new
//! [`Scope`] and a new channel for its answers, so nothing of the old one can arrive.
#[cfg(exact_app_http)]
use crate::app_http::Sender;
use crate::{core_engine::CoreEngine, local_calls::LocalCalls, Session};
use exact_core_engine::Capability;
use exact_engine_api::{Call, CallFailure, CallFailureKind, Engine, Reply, Verdict};
#[cfg(exact_app_http)]
use exact_js_ibex::actor::http::FetchReply;
use exact_js_ibex::actor::{ActorRead, ActorTicket};
#[cfg(not(exact_no_actor_modules))]
use exact_js_ibex::{
    actor::{ActorInstance, ActorOperation},
    LocalRequest,
};
use exact_js_ibex::{IbexActorRuntime, IbexAppCarrier};
#[cfg(any(exact_app_http, exact_actor_sockets))]
use exact_service_http::HttpCalls;
#[cfg(exact_actor_sockets)]
use exact_service_sockets::{AsyncWebSocketClient, WsEvent};
use std::collections::BTreeMap;
#[cfg(exact_actor_sockets)]
use std::net::{IpAddr, SocketAddr};
#[cfg(not(exact_no_actor_modules))]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
#[cfg(any(exact_app_http, exact_actor_sockets))]
use std::sync::{Mutex, MutexGuard, Weak};
#[cfg(any(test, exact_actor_sockets))]
use std::time::Duration;

mod work;
type OwnerWake = Arc<dyn Fn() + Send + Sync>;

#[cfg(exact_actor_sockets)]
/// The addresses that a WebSocket to this URL may dial. The client dials these and does not look
/// the name up again. A lookup can block.
pub type ActorRoute = Arc<dyn Fn(&str) -> Result<Vec<SocketAddr>, String> + Send + Sync>;

#[cfg(exact_actor_sockets)]
/// How the module opens WebSockets.
pub struct ActorSockets {
    /// The addresses of a host name.
    pub resolve: Arc<dyn Fn(&str) -> Result<Vec<IpAddr>, String> + Send + Sync>,
    /// Opens the client that carries the WebSockets, for the first of them.
    pub open: Arc<MakeSockets>,
    /// A connection that is silent for this long is asked for a sign of life, and has as long
    /// again to give one.
    pub silence: Duration,
}

#[cfg(exact_actor_sockets)]
type MakeSockets =
    dyn Fn(ActorRoute) -> Result<Arc<dyn AsyncWebSocketClient>, String> + Send + Sync;

enum Job {
    Reset(Arc<Scope>, mpsc::Sender<Vec<Event>>),
    #[cfg(exact_actor_sockets)]
    Socket(u64, WsEvent),
    #[cfg(exact_app_http)]
    Fetched(FetchReply),
    End,
    Call {
        call: Call<Capability>,
        #[cfg(not(exact_no_actor_modules))]
        activation: u64,
    },
    Pull(ActorTicket, bool),
    #[cfg(not(exact_no_actor_modules))]
    Completed(ActorOperation, Result<Vec<u8>, CallFailure>),
}

enum Event {
    Answer(u64, Reply),
    Read(u64, ActorTicket, ActorRead),
    #[cfg(not(exact_no_actor_modules))]
    Request(ModuleTicket, LocalRequest, u64),
    #[cfg(not(exact_no_actor_modules))]
    /// The realm ended, and nothing waits for the module calls it made.
    Ended,
}

#[cfg(not(exact_no_actor_modules))]
#[cfg(any(
    exact_script_streams,
    not(any(target_os = "android", exact_core_product))
))]
struct Reader {
    terminal: Option<Result<Vec<u8>, CallFailure>>,
    open: u64,
    sequence: u64,
    callers: Vec<u64>,
}

#[cfg(not(exact_no_actor_modules))]
struct ModuleTicket {
    #[cfg(all(
        any(target_os = "android", exact_core_product),
        not(exact_script_streams)
    ))]
    operation: ActorOperation,
    #[cfg(any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    ))]
    // A Kotlin lease survives between pulls, when no promise needs a reply.
    operation: Option<ActorOperation>,
    #[cfg(any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    ))]
    reader: Option<Box<Reader>>,
    realm: u64,
}

#[cfg(all(
    not(exact_no_actor_modules),
    any(target_os = "android", exact_core_product),
    not(exact_script_streams)
))]
const _: () =
    assert!(std::mem::size_of::<ModuleTicket>() == std::mem::size_of::<(ActorOperation, u64)>());

#[cfg(all(
    not(exact_no_actor_modules),
    any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    )
))]
fn cancel_read(operation: ActorOperation) -> Job {
    Job::Completed(
        operation,
        Err(CallFailure::new(
            CallFailureKind::Unavailable,
            "[js:retired]",
        )),
    )
}

struct Pending {
    cap: Capability,
    reader: Option<ActorTicket>,
    sequence: u64,
}

/// What runs between two resets.
#[derive(Default)]
struct Scope {
    over: AtomicBool,
    #[cfg(exact_app_secrets)]
    changing_secret: std::sync::Mutex<()>,
    #[cfg(any(exact_app_http, exact_actor_sockets))]
    requests: Mutex<Vec<Weak<HttpCalls<()>>>>,
}

impl Scope {
    #[cfg(any(exact_app_http, exact_actor_sockets))]
    /// What the scope still owns. A panic of the worker leaves it usable.
    fn requests(&self) -> MutexGuard<'_, Vec<Weak<HttpCalls<()>>>> {
        self.requests.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(exact_app_secrets)]
    fn secret_guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.changing_secret
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(exact_app_secrets)]
    fn check_secret(&self) -> Result<(), String> {
        if self.over() {
            return Err("secret EREVOKED: the session ended".into());
        }
        Ok(())
    }

    /// Revoke access even while the worker is busy.
    fn end(&self) {
        #[cfg(any(exact_app_http, exact_actor_sockets))]
        let requests = self.requests();
        #[cfg(exact_app_secrets)]
        let _guard = self.secret_guard();
        self.over.store(true, Ordering::Release);
        #[cfg(any(exact_app_http, exact_actor_sockets))]
        Self::cancel(requests);
    }

    #[cfg(any(exact_app_http, exact_actor_sockets))]
    fn cancel(mut requests: MutexGuard<'_, Vec<Weak<HttpCalls<()>>>>) {
        for request in requests.drain(..).filter_map(|r| r.upgrade()) {
            request.retain(|_| false);
        }
    }

    fn over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    #[cfg(exact_actor_sockets)]
    /// Hand something to the network, unless the scope is over. An end waits for `send`, so nothing
    /// of the scope leaves after it.
    fn sends(&self, send: impl FnOnce()) {
        let _live = self.requests();
        if !self.over() {
            send();
        }
    }

    #[cfg(exact_app_http)]
    /// The owner of one more request, or nothing after the end.
    fn request(&self) -> Option<Arc<HttpCalls<()>>> {
        let mut requests = self.requests();
        if self.over() {
            return None;
        }
        let owner = Arc::new(HttpCalls::default());
        owner.issue(0, ());
        requests.retain(|request| request.strong_count() > 0);
        requests.push(Arc::downgrade(&owner));
        Some(owner)
    }
}

type Idle = (Arc<Scope>, mpsc::Receiver<Job>, mpsc::Sender<Vec<Event>>);

/// The session's end of a worker. Dropping it ends the module.
struct Worker {
    epoch: u64,
    scope: Arc<Scope>,
    jobs: mpsc::Sender<Job>,
    events: mpsc::Receiver<Vec<Event>>,
    pending: BTreeMap<u64, Pending>,
    /// Module calls by the ticket that Kotlin holds. Several callers can await one of them,
    /// so a one-shot call lives as long as the realm. A stream ends with its last caller.
    #[cfg(not(exact_no_actor_modules))]
    operations: BTreeMap<u64, ModuleTicket>,
    #[cfg(not(exact_no_actor_modules))]
    realm: Arc<AtomicU64>,
    /// What the thread takes when it starts. A launch can call before the host has a network.
    idle: Option<Idle>,
}

impl Worker {
    #[cfg(all(
        not(exact_no_actor_modules),
        any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        )
    ))]
    fn advance_reader(
        &mut self,
        ticket: ModuleTicket,
        request: &LocalRequest,
        calls: &mut LocalCalls,
        revoked: &mut Vec<u64>,
    ) -> Result<(), mpsc::SendError<Job>> {
        let Some(open) = crate::local_calls::reader_number(request) else {
            return Ok(());
        };
        let close = request.operation == exact_js_ibex::carrier::CLOSE;
        let Some((&id, current)) = self.operations.iter_mut().find(|(_, t)| {
            t.realm == ticket.realm && t.reader.as_ref().is_some_and(|r| r.open == open)
        }) else {
            // The last caller can leave while the worker processes a sample.
            if !close {
                if let Some(operation) = ticket.operation {
                    self.jobs.send(cancel_read(operation))?;
                }
            }
            return Ok(());
        };
        if close {
            self.operations.remove(&id);
            revoked.push(id);
        } else if let Some(result) = current.reader.as_mut().and_then(|r| r.terminal.take()) {
            self.operations.remove(&id);
            if let Some(operation) = ticket.operation {
                self.jobs.send(Job::Completed(operation, result))?;
            }
        } else {
            current.operation = ticket.operation;
            calls.pull_reader(id);
        }
        Ok(())
    }

    fn start(&mut self, host: &Host, spawn: impl FnOnce(&Self, Idle) -> std::io::Result<()>) {
        if let Some(idle) = self.idle.take() {
            // Calls queued before the host had a network already sent their jobs.
            // Wake their owner to see the disconnected reply channel.
            if spawn(self, idle).is_err() && !self.pending.is_empty() {
                host.posted.store(true, Ordering::Release);
                (host.wake)();
            }
        }
    }

    fn new(epoch: u64) -> Self {
        let (jobs, asked) = mpsc::channel();
        let (answers, events) = mpsc::channel();
        let scope = Arc::<Scope>::default();
        Self {
            epoch,
            scope: scope.clone(),
            jobs,
            events,
            pending: BTreeMap::new(),
            #[cfg(not(exact_no_actor_modules))]
            operations: BTreeMap::new(),
            #[cfg(not(exact_no_actor_modules))]
            realm: Arc::default(),
            idle: Some((scope, asked, answers)),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.scope.end();
        let _ = self.jobs.send(Job::End);
    }
}

/// What every worker of the session shares.
struct Host {
    #[cfg(exact_app_http)]
    /// The client of `exact:http`. The worker starts once there is one.
    http: Option<Sender<()>>,
    #[cfg(exact_actor_sockets)]
    sockets: Option<Arc<ActorSockets>>,
    wake: OwnerWake,
    /// The worker posted something since the last wake.
    posted: Arc<AtomicBool>,
}

pub(crate) struct Actor {
    sources: std::collections::BTreeSet<String>,
    host: Host,
    worker: Option<Worker>,
    /// Tickets increase across resets. Kotlin can only cancel calls it has received.
    #[cfg(not(exact_no_actor_modules))]
    sent_through: u64,
    /// Tickets of module calls that Kotlin has yet to cancel.
    #[cfg(not(exact_no_actor_modules))]
    revoked: Vec<u64>,
}

fn failed(message: &str) -> Reply {
    Reply::Called(Err(CallFailure::with_source_code(
        CallFailureKind::Unavailable,
        message,
        None,
    )))
}

impl Actor {
    /// `wake` runs on the worker, and the host then calls [`Session::wake_window`] on the owner
    /// thread.
    pub fn new((sources, wake): (Vec<String>, OwnerWake)) -> Box<Self> {
        Box::new(Self {
            sources: sources.into_iter().collect(),
            host: Host {
                #[cfg(exact_app_http)]
                http: None,
                #[cfg(exact_actor_sockets)]
                sockets: None,
                wake,
                posted: Arc::default(),
            },
            worker: None,
            #[cfg(not(exact_no_actor_modules))]
            sent_through: 0,
            #[cfg(not(exact_no_actor_modules))]
            revoked: Vec::new(),
        })
    }

    pub fn owns(&self, name: &str) -> bool {
        self.sources.contains(name)
    }

    pub fn issue(
        &mut self,
        engine: &mut CoreEngine,
        app: &IbexAppCarrier,
        call: Call<Capability>,
        _activation: u64,
    ) -> bool {
        #[cfg(exact_app_http)]
        if call.capability.info().kind() != exact_engine_api::Kind::OneShot {
            engine.deliver(
                &call.capability,
                failed("Use a one-shot call for actor HTTP"),
            );
            return true;
        }
        let progressed = self.reconcile(engine);
        if self.worker.is_none() {
            self.worker = Some(Worker::new(engine.navigation_epoch()));
        }
        self.start(app);
        let worker = self.worker.as_mut().unwrap();
        let cap = call.capability.clone();
        let job = Job::Call {
            call,
            #[cfg(not(exact_no_actor_modules))]
            activation: _activation,
        };
        if worker.jobs.send(job).is_err() {
            engine.deliver(&cap, failed("dataActor worker closed"));
            self.close(engine);
            return true;
        }
        worker.pending.insert(
            cap.ticket(),
            Pending {
                cap,
                reader: None,
                sequence: 0,
            },
        );
        progressed
    }

    /// Only a worker that uses the network waits for the launcher.
    fn start(&mut self, app: &IbexAppCarrier) {
        let host = &self.host;
        #[cfg(exact_app_http)]
        if host.http.is_none() {
            return;
        }
        #[cfg(all(exact_actor_sockets, not(exact_app_http)))]
        if host.sockets.is_none() {
            return;
        }
        if let Some(worker) = &mut self.worker {
            worker.start(host, |worker, idle| work::spawn(host, app, worker, idle));
        }
    }

    #[cfg(exact_app_http)]
    pub fn install_http(&mut self, http: Sender<()>, app: Option<&IbexAppCarrier>) {
        self.host.http = Some(http);
        if let Some(app) = app {
            self.start(app);
        }
    }

    /// Whether the worker posted something since the last time.
    pub fn take_posted(&self) -> bool {
        self.host.posted.swap(false, Ordering::AcqRel)
    }

    fn close(&mut self, engine: &mut CoreEngine) {
        self.end(engine, "dataActor worker closed");
    }

    pub(crate) fn end(&mut self, engine: &mut CoreEngine, reason: &str) {
        if let Some(mut worker) = self.worker.take() {
            #[cfg(not(exact_no_actor_modules))]
            self.revoked.extend(worker.operations.keys());
            for pending in std::mem::take(&mut worker.pending).into_values() {
                engine.deliver(&pending.cap, failed(reason));
            }
        }
    }

    // Disconnect the old queue before retrying. A queued value cannot enter the new session.
    fn reset(&mut self, engine: &mut CoreEngine) -> bool {
        let Some(worker) = self
            .worker
            .as_mut()
            .filter(|w| w.epoch != engine.navigation_epoch())
        else {
            return false;
        };
        worker.epoch = engine.navigation_epoch();
        worker.scope.end();
        worker.scope = Arc::default();
        let (tx, rx) = mpsc::channel();
        worker.events = rx;
        let pending = std::mem::take(&mut worker.pending);
        #[cfg(not(exact_no_actor_modules))]
        self.revoked
            .extend(std::mem::take(&mut worker.operations).into_keys());
        if worker
            .jobs
            .send(Job::Reset(worker.scope.clone(), tx))
            .is_err()
        {
            self.worker = None;
        }
        for Pending { cap, .. } in pending.into_values() {
            if !engine.retry_actor_read(&cap) {
                engine.deliver(&cap, failed("[js:retired]"));
            }
        }
        true
    }

    // A reply can revoke a reader and release another call in the same turn.
    pub fn reconcile(&mut self, engine: &mut CoreEngine) -> bool {
        if self.reset(engine) {
            return true;
        }
        let Some(worker) = &mut self.worker else {
            return false;
        };
        let mut disconnected = false;
        worker.pending.retain(|_, p| {
            if engine.accepts_reply(&p.cap) {
                return true;
            }
            if let Some(reader) = p.reader.take() {
                disconnected |= worker.jobs.send(Job::Pull(reader, true)).is_err();
            }
            false
        });
        #[cfg(not(exact_no_actor_modules))]
        #[cfg(any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        ))]
        {
            worker.operations.retain(|id, ticket| {
                if let Some(reader) = &ticket.reader {
                    if !reader
                        .callers
                        .iter()
                        .any(|id| worker.pending.contains_key(id))
                    {
                        if let Some(operation) = ticket.operation.take() {
                            disconnected |= worker.jobs.send(cancel_read(operation)).is_err();
                        }
                        self.revoked.push(*id);
                        return false;
                    }
                }
                true
            });
        }
        if disconnected {
            self.close(engine);
        }
        disconnected
    }

    pub fn drain(&mut self, engine: &mut CoreEngine, _calls: &mut LocalCalls) -> bool {
        if self.reconcile(engine) {
            return true;
        }
        let Some(worker) = &mut self.worker else {
            return false;
        };
        let batch = match worker.events.try_recv() {
            Ok(batch) => batch,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.close(engine);
                return true;
            }
        };
        // Collect only what was waiting on entry. A pull can immediately post another value.
        let batches = std::iter::once(batch)
            .chain(worker.events.try_iter())
            .collect::<Vec<_>>();
        for event in batches.into_iter().flatten() {
            match event {
                Event::Answer(id, reply) => {
                    if let Some(p) = worker.pending.remove(&id) {
                        engine.deliver(&p.cap, reply);
                    }
                }
                #[cfg(not(exact_no_actor_modules))]
                Event::Request(ticket, request, activation) => {
                    #[cfg(any(
                        exact_script_streams,
                        not(any(target_os = "android", exact_core_product))
                    ))]
                    {
                        use exact_js_ibex::carrier::{CLOSE, NEXT};
                        if matches!(request.operation.as_str(), NEXT | CLOSE) {
                            if worker
                                .advance_reader(ticket, &request, _calls, &mut self.revoked)
                                .is_err()
                            {
                                self.close(engine);
                                return true;
                            }
                            continue;
                        }
                        // The loop can close in the turn that opened it. No caller remains
                        // in that case and Kotlin must never start the provider.
                        if ticket.reader.is_none()
                            && crate::local_calls::opens_stream(engine.plan(), &request)
                        {
                            continue;
                        }
                    }
                    let id = _calls.queue(
                        &request.package,
                        &request.operation,
                        &request.args,
                        activation,
                    );
                    worker.operations.insert(id, ticket);
                }
                #[cfg(not(exact_no_actor_modules))]
                Event::Ended => self
                    .revoked
                    .extend(std::mem::take(&mut worker.operations).into_keys()),
                Event::Read(id, ticket, read) => {
                    let Some(p) = worker.pending.get_mut(&id) else {
                        // Only an unseen open still needs cancellation. For a queued
                        // value the owner already cancelled the known reader above.
                        if matches!(read, ActorRead::Open)
                            && worker.jobs.send(Job::Pull(ticket, true)).is_err()
                        {
                            self.close(engine);
                            return true;
                        }
                        continue;
                    };
                    let cap = &p.cap;
                    let accepted = match read {
                        ActorRead::Open => {
                            p.reader = Some(ticket.clone());
                            engine.open_actor_read(cap) == Verdict::Accepted
                        }
                        ActorRead::Value(bytes) => {
                            p.sequence += 1;
                            exact_plan::Value::from_bytes(&bytes).is_ok_and(|value| {
                                engine.publish_module_value(cap, p.sequence, value)
                                    == Verdict::Accepted
                            })
                        }
                        ActorRead::End => {
                            engine.finish_actor_read(cap);
                            worker.pending.remove(&id);
                            if worker.epoch != engine.navigation_epoch() {
                                break;
                            }
                            continue;
                        }
                    };
                    if !accepted && engine.accepts_reply(cap) {
                        engine.deliver(cap, failed("Invalid dataActor iterator result"));
                    }
                    let cancel = !accepted || !engine.accepts_reply(cap);
                    if cancel {
                        worker.pending.remove(&id);
                    }
                    if worker.epoch == engine.navigation_epoch()
                        && worker.jobs.send(Job::Pull(ticket, cancel)).is_err()
                    {
                        self.close(engine);
                        return true;
                    }
                }
            }
            if worker.epoch != engine.navigation_epoch() {
                break;
            }
        }
        self.reset(engine);
        true
    }
}

#[cfg(not(exact_no_actor_modules))]
impl Actor {
    /// The worker can retire a realm before the window receives its Ended event.
    pub fn awaits(&self, engine: &CoreEngine, ticket: u64) -> bool {
        self.worker.as_ref().is_some_and(|w| {
            w.epoch == engine.navigation_epoch()
                && w.operations
                    .get(&ticket)
                    .is_some_and(|call| call.realm == w.realm.load(Ordering::Acquire))
        })
    }

    pub fn revokes(&self) -> bool {
        !self.revoked.is_empty()
    }

    pub fn take_revoked(&mut self) -> Vec<u64> {
        let mut revoked = std::mem::take(&mut self.revoked);
        revoked.retain(|id| *id <= self.sent_through);
        revoked
    }

    pub fn dispatch(&mut self, engine: &CoreEngine, ticket: u64) -> bool {
        if !self.awaits(engine, ticket) {
            return false;
        }
        // A reader asks again with the ticket that opened it, which can be older.
        #[cfg(any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        ))]
        let ticket = self.sent_through.max(ticket);
        self.sent_through = ticket;
        true
    }

    #[cfg(any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    ))]
    pub(crate) fn reading(&self, id: u64) -> bool {
        self.worker
            .as_ref()
            .and_then(|w| w.operations.get(&id))
            .is_some_and(|t| t.reader.is_some())
    }

    #[cfg(any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    ))]
    pub(crate) fn sample(
        &mut self,
        engine: &mut CoreEngine,
        id: u64,
        sequence: u64,
        bytes: &[u8],
    ) -> Option<Verdict> {
        let worker = self.worker.as_mut()?;
        let ticket = worker.operations.get_mut(&id)?;
        let reader = ticket.reader.as_mut()?;
        if reader.sequence.checked_add(1)? != sequence {
            return None;
        }
        let reply = crate::local_calls::sample_reply(bytes)?;
        let operation = ticket.operation.take()?;
        reader.sequence = sequence;
        if worker
            .jobs
            .send(Job::Completed(operation, Ok(reply)))
            .is_err()
        {
            self.close(engine);
            return None;
        }
        Some(Verdict::Accepted)
    }

    pub fn complete(
        &mut self,
        engine: &mut CoreEngine,
        ticket: u64,
        result: Result<Vec<u8>, CallFailure>,
    ) -> bool {
        let Some(worker) = &mut self.worker else {
            return false;
        };
        // A provider may finish while the script still holds its last sample.
        #[cfg(any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        ))]
        if let Some(call) = worker.operations.get_mut(&ticket) {
            if call.operation.is_none() {
                let Some(reader) = &mut call.reader else {
                    return false;
                };
                if reader.terminal.is_some() {
                    return false;
                }
                reader.terminal = Some(result);
                return true;
            }
        }
        let Some(call) = worker.operations.remove(&ticket) else {
            return false;
        };
        let operation = call.operation;
        #[cfg(any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        ))]
        let Some(operation) = operation
        else {
            return false;
        };
        if worker.jobs.send(Job::Completed(operation, result)).is_err() {
            self.close(engine);
            return false;
        }
        true
    }
}

#[cfg(exact_actor_sockets)]
impl Session {
    /// Give the module of `dataActor` its WebSockets. This starts the worker of an app without
    /// requests. In an app with requests, call this before [`Session::install_app_http`], which
    /// starts it.
    pub fn install_actor_sockets(&mut self, sockets: ActorSockets) {
        if let Some(actor) = &mut self.data_actor {
            actor.host.sockets = Some(Arc::new(sockets));
            #[cfg(not(exact_app_http))]
            if let Some(app) = &self.ibex {
                actor.start(app);
            }
        }
    }
}

impl Session {
    /// Call on the session owner after the worker posts a wake.
    pub fn wake_data_actor(&mut self, now_ms: u64) {
        self.pump_loader(now_ms);
    }
}

fn retire(vm: &mut IbexActorRuntime) {
    vm.retire();
    vm.take_replies();
    vm.take_reads();
    vm.take_diagnostics();
    #[cfg(exact_app_http)]
    while vm.take_fetch().is_some() {}
    #[cfg(exact_actor_sockets)]
    vm.take_sockets();
}

#[cfg(not(exact_no_actor_modules))]
#[derive(Default)]
struct ModuleRequests {
    realm: Arc<AtomicU64>,
    issued_by: Option<ActorInstance>,
}

#[cfg(not(exact_no_actor_modules))]
impl ModuleRequests {
    fn retire(&mut self) {
        self.realm.fetch_add(1, Ordering::Release);
        self.issued_by = None;
    }

    fn check_realm(&mut self, vm: &IbexActorRuntime, batch: &mut Vec<Event>) {
        if self
            .issued_by
            .as_ref()
            .is_some_and(|old| *old != vm.instance())
        {
            self.retire();
            batch.push(Event::Ended);
        }
    }

    fn finish_turn(
        &mut self,
        _calls: &BTreeMap<u64, u64>,
        vm: &mut IbexActorRuntime,
        activation: u64,
        batch: &mut Vec<Event>,
        dispatched: std::io::Result<()>,
    ) {
        if dispatched.is_err() {
            vm.retire();
        }
        self.check_realm(vm, batch);
        for (operation, request) in vm.take_requests() {
            self.issued_by.get_or_insert_with(|| vm.instance());

            let press = if request.before_wait { activation } else { 0 };
            #[cfg(any(
                exact_script_streams,
                not(any(target_os = "android", exact_core_product))
            ))]
            let (reader, press) = {
                let callers = vm.stream_callers(&operation);
                if !callers.is_empty() {
                    (
                        Some(Box::new(Reader {
                            terminal: None,
                            open: request.id,
                            sequence: 0,
                            callers: callers
                                .iter()
                                .filter_map(|t| _calls.get(&t.id).copied())
                                .collect(),
                        })),
                        u64::MAX,
                    )
                } else {
                    (None, press)
                }
            };
            #[cfg(any(
                exact_script_streams,
                not(any(target_os = "android", exact_core_product))
            ))]
            let operation = Some(operation);
            let ticket = ModuleTicket {
                operation,
                #[cfg(any(
                    exact_script_streams,
                    not(any(target_os = "android", exact_core_product))
                ))]
                reader,
                realm: self.realm.load(Ordering::Relaxed),
            };
            batch.push(Event::Request(ticket, request, press));
        }
    }
}

#[cfg(test)]
mod tests;
