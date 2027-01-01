//! The app.ts module that `dataActor` keeps for a window (LLP 1192 D1). It runs on a worker of its
//! own, which also carries its timers, requests and WebSockets. A reset gives the worker a new
//! [`Scope`] and a new channel for its answers, so nothing of the old one can arrive.
use crate::answer::{Answer, Mailbox};
use crate::app_files::AppFiles;
use crate::event_streams::socket::{Route, GOODBYE};
use crate::worker::{Store, Worker};
use crate::{Calls, Host, Http};
use exact_core_engine::Capability;
use exact_engine_api::{Call, CallFailure, CallFailureKind, Reply, Verdict};
use exact_js_ibex::actor::{http::FetchReply, sockets::SocketEvent, ActorRead, ActorTicket};
use exact_js_ibex::IbexAppCarrier;
use exact_plan::{Plan, Value};
use exact_service_http::{HttpCalls, SocketGrants};
use exact_service_secrets::SecretStore;
use std::collections::BTreeMap;
use std::io;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};

mod owner;
mod secrets;
mod work;
pub(crate) use owner::Owner;
pub use secrets::Kept;

/// The worker of the sources that `dataActor` does not name.
pub type Plain = Worker<false, Arc<AppFiles>>;

/// The calls of a window whose app.ts keeps a client. `rest` answers the sources that `dataActor`
/// does not name, as it does without the client.
pub struct Script<W = Plain> {
    pub(crate) rest: W,
    pub(crate) actor: Actor,
}

impl<W> std::panic::UnwindSafe for Script<W> {}

/// The packages that app.ts can call, in a program that links any.
#[cfg(feature = "services")]
pub(crate) type Linked = Option<Arc<crate::providers::Gate>>;
#[cfg(not(feature = "services"))]
pub(crate) type Linked = ();

/// What each interpreter of the module gets beside its transport.
pub trait Keep:
    Fn(IbexAppCarrier) -> Result<IbexAppCarrier, String> + Clone + Send + 'static
{
}
impl<F: Fn(IbexAppCarrier) -> Result<IbexAppCarrier, String> + Clone + Send + 'static> Keep for F {}

/// `secrets` serves the names that the module keeps.
pub fn keeping(secrets: Option<Arc<dyn SecretStore>>) -> impl Keep {
    move |app: IbexAppCarrier| match &secrets {
        Some(store) => app.with_secret_store(store.clone()),
        None => Ok(app),
    }
}

/// Start the realm of `sources`, and the worker of the module's other sources and of `native`.
pub(crate) fn open<const DURABLE: bool, C>(
    plan: &Plan,
    module: Vec<u8>,
    native: Option<(Vec<String>, Store)>,
    sources: Vec<String>,
    files: Arc<AppFiles>,
    keep: impl Keep,
    network: Network,
) -> Result<(Worker<DURABLE, Arc<AppFiles>>, Actor<C>), String> {
    let linked = Linked::default();
    let actor = Actor::open(
        plan,
        &module,
        sources,
        files.clone(),
        keep.clone(),
        network,
        linked,
    )?;
    let worker = Worker::open_with(plan.clone(), module, native, files, keep)?;
    Ok((worker, actor))
}

/// How the WebSockets of the client reach the network.
pub struct Network {
    development: bool,
    /// The addresses of a host name.
    resolve: Box<Resolve>,
}

type Resolve = dyn Fn(&str) -> Result<Vec<IpAddr>, String> + Send + Sync;

impl Network {
    pub fn new(development: bool) -> Self {
        Self {
            development,
            resolve: Box::new(crate::app_http::resolve_ips),
        }
    }

    /// The way of every connection, which `grants` limit.
    fn route(self, grants: &[String]) -> Result<Route, String> {
        let grants = SocketGrants::parse(grants)?;
        Ok(Arc::new(move |url| {
            if !self.development && url.starts_with("ws:") {
                let why = "Use wss:// for a WebSocket. Only `exact dev linux` opens ws://";
                return Err(io::Error::other(why));
            }
            grants
                .addresses(url, &self.resolve)
                .map_err(io::Error::other)
        }))
    }
}

impl Script {
    /// Run `sources` in one realm. `secrets` serves the names that the module keeps.
    pub fn open(
        plan: &Plan,
        module: Vec<u8>,
        sources: Vec<String>,
        files: Arc<AppFiles>,
        secrets: Option<Arc<dyn SecretStore>>,
        network: Network,
    ) -> Result<Self, String> {
        let (rest, actor) = open(
            plan,
            module,
            None,
            sources,
            files,
            keeping(secrets),
            network,
        )?;
        Ok(Self { rest, actor })
    }
}

impl<W: Calls> Calls for Script<W> {
    fn durable() -> bool {
        W::durable()
    }

    fn cancellable() -> bool {
        W::cancellable()
    }

    fn cancel(&mut self, key: u64) {
        self.rest.cancel(key);
    }

    #[cfg(feature = "app-code")]
    fn call_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        self.rest.call_bytes(source, args, answer)
    }

    #[cfg(feature = "app-code")]
    fn poll(&mut self) {
        self.rest.poll();
    }

    #[cfg(feature = "app-code")]
    fn poll_frame(&mut self) {
        self.rest.poll_frame();
    }

    #[cfg(feature = "app-code")]
    fn has_pending_latest_streams(&self) -> bool {
        self.rest.has_pending_latest_streams()
    }

    #[cfg(feature = "app-code")]
    fn attach_platform_main(&self, hook: crate::app_code::DesktopPlatformMainHook) {
        self.rest.attach_platform_main(hook);
    }

    #[cfg(feature = "app-code")]
    fn dev_nav_dir(&self) -> Option<&std::path::Path> {
        self.rest.dev_nav_dir()
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.rest.window_active(active);
    }

    fn picked(&self, name: &str, copy: &Arc<std::fs::File>, bytes: std::ops::Range<u64>) {
        self.rest.picked(name, copy, bytes);
    }

    fn revoke_files(&self) {
        self.rest.revoke_files();
    }

    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer) {
        self.rest.call(source, arguments, answer);
    }

    fn actor(&mut self) -> Option<&mut Actor> {
        Some(&mut self.actor)
    }
}

/// A call of one of the actor's sources.
pub(crate) struct Started {
    /// The engine's ticket.
    id: u64,
    session: u64,
    generation: u64,
    source: String,
    args: Vec<u8>,
    /// Whether a press started it.
    activated: bool,
}

enum Job {
    /// Start over in this scope, and answer here.
    Reset(Arc<Scope>, mpsc::Sender<Event>),
    Call(Started),
    /// Ask an iterator for its next value, or end it.
    Pull(ActorTicket, bool),
    Socket(u64, SocketEvent),
    Fetched(FetchReply),
    /// A package has answered.
    #[cfg(feature = "services")]
    Replied,
    /// Close the sockets, drop this and stop.
    End(mpsc::Sender<()>),
}

enum Event {
    Answer(u64, Reply),
    Read(u64, ActorTicket, ActorRead),
}

/// What runs between two resets.
#[derive(Default)]
struct Scope {
    over: AtomicBool,
    requests: Mutex<Vec<Weak<HttpCalls<()>>>>,
    /// The calls of packages that have yet to answer.
    #[cfg(feature = "services")]
    packages: Mutex<Vec<u64>>,
    linked: Linked,
}

impl Scope {
    /// Cancel the requests, even while the worker is busy.
    fn end(&self) {
        let mut requests = self.requests.lock().unwrap();
        self.over.store(true, Ordering::Release);
        for request in requests.drain(..).filter_map(|r| r.upgrade()) {
            request.retain(|_| false);
        }
        drop(requests);
        #[cfg(feature = "services")]
        self.cancel_packages();
    }

    /// Cancel what the client has asked of packages.
    #[cfg(feature = "services")]
    fn cancel_packages(&self) {
        if let Some(gate) = &self.linked {
            let asked = std::mem::take(&mut *self.packages.lock().unwrap());
            asked.into_iter().for_each(|package| gate.cancel(package));
        }
    }

    /// The scope after this one.
    fn next(&self) -> Self {
        Self {
            linked: self.linked.clone(),
            ..Self::default()
        }
    }

    /// Let `send` give the package a call, unless the scope is over. The end of the scope finds
    /// the call, or comes first.
    #[cfg(feature = "services")]
    fn ask(&self, package: u64, send: &mut dyn FnMut()) -> bool {
        let mut packages = self.packages.lock().unwrap();
        if self.over() {
            return false;
        }
        packages.push(package);
        send();
        true
    }

    fn over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    /// The owner of one more request, or nothing after the end.
    fn request(&self) -> Option<Arc<HttpCalls<()>>> {
        let mut requests = self.requests.lock().unwrap();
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

/// A call that the window waits for.
struct Pending<C> {
    cap: C,
    reader: Option<ActorTicket>,
    /// The number of its last value.
    sequence: u64,
}

/// The window's end of the worker. Dropping it ends the client. `C` is what the window's engine
/// knows a call by.
pub struct Actor<C = Capability> {
    sources: std::collections::BTreeSet<String>,
    epoch: u64,
    scope: Arc<Scope>,
    jobs: mpsc::Sender<Job>,
    events: mpsc::Receiver<Event>,
    /// The window's mail, whose wake follows each answer.
    mailbox: Arc<Mutex<Weak<Mailbox>>>,
    pending: BTreeMap<u64, Pending<C>>,
}

impl<C> Drop for Actor<C> {
    fn drop(&mut self) {
        self.scope.end();
        let (closing, closed) = mpsc::channel();
        let _ = self.jobs.send(Job::End(closing));
        // The program can exit next, which would cut the sockets off.
        let _ = closed.recv_timeout(GOODBYE);
    }
}

fn failed(message: &str) -> Reply {
    let kind = CallFailureKind::Unavailable;
    Reply::Called(Err(CallFailure::new(kind, message)))
}

impl<C: Clone> Actor<C> {
    /// Issue the calls of the actor's sources, and give the engine what arrived. A stream can send
    /// faster than the page settles, so only a turn with `streams` takes what waits. With `press`
    /// the calls can ask a package for what needs a press of the person. Returns
    /// whether the engine has something new.
    pub(crate) fn turn(
        &mut self,
        engine: &mut impl Owner<Capability = C>,
        mailbox: &Arc<Mailbox>,
        calls: &mut Vec<Call<C>>,
        press: bool,
        streams: bool,
    ) -> bool {
        // Another window of the app can have signed the person out.
        let mut acted = engine.sync();
        acted |= self.reset(engine);
        self.cancel_left(engine);
        let mut rest = Vec::new();
        for call in calls.drain(..) {
            if !self.sources.contains(&call.source) {
                rest.push(call);
                continue;
            }
            acted = true;
            let cap = call.capability;
            let mut job = engine.started(&cap, call.source, call.args);
            job.activated = press;
            let id = job.id;
            *self.mailbox.lock().unwrap() = Arc::downgrade(mailbox);
            if self.jobs.send(Job::Call(job)).is_err() {
                engine.deliver(&cap, failed("The dataActor worker stopped"));
                continue;
            }
            let pending = Pending {
                cap,
                reader: None,
                sequence: 0,
            };
            self.pending.insert(id, pending);
        }
        *calls = rest;
        // Each pull can bring one more at once. The wake of what comes later is still to come.
        let waiting = streams.then(|| self.events.try_iter().collect::<Vec<_>>());
        for event in waiting.into_iter().flatten() {
            acted = true;
            self.hear(engine, event);
            // The old answers behind this one belong to nobody.
            if self.reset(engine) {
                break;
            }
        }
        acted
    }

    fn reset(&mut self, engine: &mut impl Owner<Capability = C>) -> bool {
        if self.epoch == engine.epoch() {
            return false;
        }
        self.epoch = engine.epoch();
        self.scope.end();
        self.scope = Arc::new(self.scope.next());
        let (answers, events) = mpsc::channel();
        self.events = events;
        let _ = self.jobs.send(Job::Reset(self.scope.clone(), answers));
        for Pending { cap, .. } in std::mem::take(&mut self.pending).into_values() {
            // The new client answers what is still on screen. A write may have reached the server.
            if !engine.retry(&cap) {
                engine.deliver(&cap, failed("[js:retired]"));
            }
        }
        true
    }

    /// End the iterators whose readers have left.
    fn cancel_left(&mut self, engine: &impl Owner<Capability = C>) {
        self.pending.retain(|_, pending| {
            let waits = engine.accepts(&pending.cap);
            if let Some(reader) = pending.reader.take_if(|_| !waits) {
                let _ = self.jobs.send(Job::Pull(reader, true));
            }
            waits
        });
    }

    fn hear(&mut self, engine: &mut impl Owner<Capability = C>, event: Event) {
        let (id, ticket, read) = match event {
            Event::Answer(id, reply) => {
                if let Some(pending) = self.pending.remove(&id) {
                    engine.deliver(&pending.cap, reply);
                }
                return;
            }
            Event::Read(id, ticket, read) => (id, ticket, read),
        };
        let Some(pending) = self.pending.get_mut(&id) else {
            // The reader left before the call told that it is an iterator. `cancel_left` ended one
            // that was known.
            if matches!(read, ActorRead::Open) {
                let _ = self.jobs.send(Job::Pull(ticket, true));
            }
            return;
        };
        let cap = &pending.cap;
        let verdict = match read {
            ActorRead::Open => {
                pending.reader = Some(ticket.clone());
                engine.open(cap)
            }
            ActorRead::Value(bytes) => {
                pending.sequence += 1;
                match Value::from_bytes(&bytes) {
                    Ok(value) => engine.publish(cap, pending.sequence, value),
                    Err(_) => Verdict::AppRefused,
                }
            }
            ActorRead::End => {
                engine.finish(cap);
                self.pending.remove(&id);
                return;
            }
        };
        if verdict != Verdict::Accepted && engine.accepts(cap) {
            engine.deliver(cap, failed("Invalid dataActor iterator result"));
        }
        let ends = verdict != Verdict::Accepted || !engine.accepts(cap);
        if ends {
            self.pending.remove(&id);
        }
        // A value that resets the page is the last one of its client.
        if self.epoch == engine.epoch() {
            let _ = self.jobs.send(Job::Pull(ticket, ends));
        }
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Let the actor take its own calls out of `calls`.
    pub(crate) fn run_actor(
        &mut self,
        calls: &mut Vec<Call<Capability>>,
        press: bool,
        streams: bool,
    ) -> bool {
        let Some(actor) = self.calls.actor() else {
            return false;
        };
        let acted = actor.turn(&mut self.engine, &self.mailbox, calls, press, streams);
        self.deliveries += u64::from(acted);
        acted
    }
}

#[cfg(test)]
pub(crate) mod tests;
