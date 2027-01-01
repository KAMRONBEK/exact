//! Off-main app work for Apple sessions (LLP 1208, LLP 1252, P2, P14).
//! Only owned requests cross the thread boundary. Session pointers stay on the caller's thread.
#[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
use crate::url_session;
use crate::{BootBytes, Interim, Session};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Engine, Reply};
#[cfg(feature = "ibex-carrier")]
use exact_js_ibex::IbexAppCarrier;
#[cfg(any(exact_live_queries, exact_app_library))]
use std::sync::Arc;
#[cfg(exact_live_queries)]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use std::{
    ffi::{c_char, c_void, CStr},
    slice,
    sync::mpsc,
    thread,
};

#[cfg(exact_mac_store)]
mod app_store {
    // Invalidate this crate when an app library changes at the same path.
    const _: Option<&str> = option_env!("EXACT_MAC_STORE_REVISION");
    include!(env!("EXACT_MAC_STORE"));
}

enum WorkerPlan {
    Bytes(BootBytes),
    Shared(exact_plan::input::PlanRef),
}

#[cfg(feature = "ibex-carrier")]
impl WorkerPlan {
    fn carrier(self, code: Vec<u8>) -> Result<IbexAppCarrier, String> {
        match self {
            Self::Bytes(bytes) => IbexAppCarrier::from_bytes(&bytes, code, Default::default()),
            Self::Shared(plan) => IbexAppCarrier::from_shared_plan(plan, code, Default::default()),
        }
    }
}

impl From<BootBytes> for WorkerPlan {
    fn from(bytes: BootBytes) -> Self {
        Self::Bytes(bytes)
    }
}

type Ticket = <Interim as Engine>::Capability;
#[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
type Calls = exact_service_http::HttpCalls<Ticket>;
type Batch = Vec<Call<Ticket>>;
type Answers = Vec<(Ticket, Reply)>;
type Callback = unsafe extern "C" fn(*mut c_void);
type Notify = unsafe extern "C" fn(*mut c_void, bool);

struct Wake {
    context: *mut c_void,
    notify: Notify,
    release: Callback,
}

// Swift hands over a retained callback box. It can only post to the main queue, from any thread.
unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}
impl Wake {
    fn post(&self, refused: bool) {
        unsafe { (self.notify)(self.context, refused) }
    }
}
impl Drop for Wake {
    fn drop(&mut self) {
        unsafe { (self.release)(self.context) }
    }
}

#[cfg(exact_live_queries)]
pub type Queries = Box<dyn FnMut(&str, &[u8], &dyn Fn() -> bool) -> Reply>;

/// The queries that the session waits for, by ticket.
#[cfg(exact_live_queries)]
type Awaited = Mutex<std::collections::BTreeMap<u64, Ticket>>;

#[cfg(exact_live_queries)]
unsafe extern "Rust" {
    // The product crate supplies the constructor in the same Cargo build.
    safe fn exact_open_queries(wake: QueryWake) -> Queries;
}

/// Asks the session to read its live queries again. A source may call it on any thread.
#[cfg(exact_live_queries)]
pub type QueryWake = Box<dyn Fn() + Send + Sync>;

#[cfg(exact_live_queries)]
pub(super) fn open_queries(wake: QueryWake) -> Queries {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exact_open_queries(wake)))
        .unwrap_or_else(|_| {
            Box::new(|_, _, _| Runtime::unavailable("The Rust data source failed to open"))
        })
}

struct Runtime {
    #[cfg(exact_live_queries)]
    queries: Queries,
    /// Gone once the session closes its worker.
    #[cfg(exact_live_queries)]
    awaited: std::sync::Weak<Awaited>,
    #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
    http: std::sync::Weak<Calls>,
    #[cfg(exact_mac_store)]
    store: Result<app_store::Store, String>,
    #[cfg(feature = "ibex-carrier")]
    ibex: Result<IbexAppCarrier, String>,
}

impl Runtime {
    fn open(
        plan: WorkerPlan,
        bytecode: Vec<u8>,
        library: String,
        #[cfg(exact_app_secrets)] unlocks: exact_apple_keychain::Unlocks,
        #[cfg(exact_live_queries)] wake: QueryWake,
        #[cfg(exact_live_queries)] awaited: std::sync::Weak<Awaited>,
    ) -> Self {
        #[cfg(not(exact_mac_store))]
        drop(library);
        #[cfg(not(feature = "ibex-carrier"))]
        let _ = (plan, bytecode);
        Self {
            #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
            http: Default::default(),
            #[cfg(feature = "ibex-carrier")]
            ibex: plan.carrier(bytecode).and_then(|carrier| {
                #[cfg(feature = "script-streams")]
                let carrier = carrier.with_local_streams();
                #[cfg(exact_app_secrets)]
                return crate::kept_secrets::install_with(carrier, unlocks);
                #[cfg(not(exact_app_secrets))]
                Ok(carrier)
            }),
            #[cfg(exact_mac_store)]
            store: app_store::Store::open(library.into()),
            #[cfg(exact_live_queries)]
            queries: open_queries(wake),
            #[cfg(exact_live_queries)]
            awaited,
        }
    }

    fn unavailable(message: &str) -> Reply {
        Reply::Called(Err(CallFailure::new(CallFailureKind::Unavailable, message)))
    }

    #[cfg(exact_mac_store)]
    fn discard(&mut self) -> bool {
        use exact_plan::Value;
        let args = Value::list(vec![]).to_bytes();
        let Reply::Called(Ok(bytes)) = self.call(
            #[cfg(exact_live_queries)]
            0,
            None,
            "discardDraft",
            &args,
        ) else {
            return false;
        };
        Value::from_bytes(&bytes).ok() == Some(Value::Bool(true))
    }

    #[cfg(any(
        exact_mac_store,
        exact_live_queries,
        not(all(feature = "app-modules", feature = "ibex-carrier"))
    ))]
    fn call(
        &mut self,
        #[cfg(exact_live_queries)] ticket: u64,
        target: Option<(&str, exact_engine_api::Kind)>,
        name: &str,
        args: &[u8],
    ) -> Reply {
        // The compiled archive fixes which calls may reach local storage. A JavaScript
        // exception must never cause a request to fall through to the other provider.
        #[cfg(exact_mac_store)]
        if !cfg!(feature = "ibex-carrier")
            || env!("EXACT_MAC_STORE_SOURCES").lines().any(|n| n == name)
        {
            return match &mut self.store {
                Ok(store) => store.call(name, args),
                Err(error) => Self::unavailable(error),
            };
        }
        #[cfg(all(feature = "ibex-carrier", exact_live_queries))]
        compile_error!("Choose either ibex-carrier or exact_live_queries for app calls.");
        #[cfg(all(feature = "ibex-carrier", not(exact_live_queries)))]
        {
            match &mut self.ibex {
                Ok(ibex) => ibex.reply(target, name, args),
                Err(error) => Self::unavailable(error),
            }
        }
        #[cfg(exact_live_queries)]
        {
            let _ = target;
            let waits = || {
                let awaited = self.awaited.upgrade();
                awaited.is_some_and(|a| a.lock().unwrap().contains_key(&ticket))
            };
            // The engine can withdraw a send while an earlier call of its batch runs.
            if !waits() {
                return Self::unavailable("The session no longer waits for this call");
            }
            (self.queries)(name, args, &waits)
        }
        #[cfg(not(any(feature = "ibex-carrier", exact_live_queries)))]
        let _ = (target, args);
        #[cfg(not(any(feature = "ibex-carrier", exact_live_queries)))]
        Self::unavailable(&format!("No code of this app answers `{name}`"))
    }
}

#[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
mod modules;

#[cfg(exact_app_library)]
mod library;
#[cfg(exact_app_library)]
mod library_exports;
#[cfg(exact_app_library)]
pub use library_exports::*;

#[cfg(feature = "data-actor")]
pub(crate) mod actor;
#[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
use crate::actor_sockets as sockets;

enum Request {
    #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
    Configure(url_session::Sender<Ticket>),
    #[cfg(exact_app_direct)]
    DirectLibraries(Vec<exact_library_session::Library>),
    #[cfg(all(feature = "data-actor", any(exact_app_http, test)))]
    Fetched(exact_js_ibex::actor::http::FetchReply, actor::Lease, Ticket),
    #[cfg(feature = "data-actor")]
    Timer,
    #[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
    Sockets(sockets::Transport),
    #[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
    Resolved(u64, Result<sockets::Destination, String>),
    #[cfg(feature = "data-actor")]
    Socket(u64, exact_js_ibex::actor::sockets::SocketEvent),
    #[cfg(feature = "data-actor")]
    Reset(actor::Scope),
    #[cfg(feature = "data-actor")]
    Pull(exact_js_ibex::actor::ActorTicket, bool),
    #[cfg(feature = "data-actor")]
    Close,
    #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
    Complete(modules::Completion),
    Calls(Batch, #[cfg(feature = "data-actor")] actor::Lease),
    #[cfg(exact_mac_store)]
    Discard(Wake),
}

#[cfg(any(test, exact_mac_save))]
mod save;

struct Worker {
    #[cfg(any(test, exact_mac_save))]
    save: Option<Box<save::Save>>,
    #[cfg(exact_app_secrets)]
    unlocks: exact_apple_keychain::Unlocks,
    #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
    http: std::sync::Arc<Calls>,
    #[cfg(all(feature = "ibex-carrier", any(exact_app_upload, test)))]
    upload: Option<url_session::upload::Upload>,
    #[cfg(all(feature = "ibex-carrier", any(exact_app_download, test)))]
    download: Option<url_session::download::Download>,
    requests: mpsc::Sender<Request>,
    replies: mpsc::Receiver<Answers>,
    #[cfg(feature = "data-actor")]
    issued: actor::Issued,
    #[cfg(feature = "data-actor")]
    scope: actor::Scope,
    waiting: usize,
    #[cfg(feature = "script-streams")]
    readers: std::collections::BTreeSet<u64>,
    #[cfg(exact_app_library)]
    libraries: library::Libraries,
    #[cfg(exact_app_library)]
    library_plan: Option<WorkerPlan>,
    #[cfg(exact_app_direct)]
    bytecode: Vec<u8>,
    #[cfg(exact_live_queries)]
    woken: Arc<AtomicBool>,
    #[cfg(exact_live_queries)]
    awaited: Arc<Awaited>,
    #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
    nested: mpsc::Receiver<modules::Dispatch>,
}

impl Worker {
    fn start(
        plan: impl Into<WorkerPlan>,
        #[cfg(exact_app_library)] library_plan: Option<WorkerPlan>,
        bytecode: Vec<u8>,
        library: String,
        wake: Wake,
        #[cfg(feature = "data-actor")] sources: actor::Sources,
    ) -> Result<Self, String> {
        let plan = plan.into();
        let (requests, receive) = mpsc::channel();
        let (send, replies) = mpsc::channel();
        #[cfg(feature = "data-actor")]
        let (publish, reads) = mpsc::channel();
        #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
        let (dispatch, nested) = mpsc::channel();
        #[cfg(feature = "data-actor")]
        let scope = actor::Scope::default();
        #[cfg(feature = "data-actor")]
        let initial = scope.clone();
        #[cfg(feature = "data-actor")]
        let worker_sources = sources.clone();
        #[cfg(feature = "data-actor")]
        let resume = requests.clone();
        #[cfg(exact_app_secrets)]
        let unlocks = exact_apple_keychain::Unlocks::from_grants(
            &exact_js_ibex::secret_grants(&bytecode).map_err(|e| e.to_string())?,
        )?;
        #[cfg(exact_app_secrets)]
        let store = unlocks.clone();
        #[cfg(any(exact_live_queries, exact_app_library))]
        let wake = Arc::new(wake);
        #[cfg(exact_app_library)]
        let libraries = library::Libraries::new(&wake);
        #[cfg(exact_app_direct)]
        let direct_bytecode = bytecode.clone();
        #[cfg(exact_live_queries)]
        let woken = Arc::new(AtomicBool::new(false));
        #[cfg(exact_live_queries)]
        let reread: QueryWake = {
            // A thread of the source can outlive the worker, so it must not keep the callback.
            let (wake, woken) = (Arc::downgrade(&wake), woken.clone());
            Box::new(move || {
                woken.store(true, Ordering::Release);
                if let Some(wake) = wake.upgrade() {
                    wake.post(false);
                }
            })
        };
        #[cfg(exact_live_queries)]
        let awaited = Arc::<Awaited>::default();
        #[cfg(exact_live_queries)]
        let waiting = Arc::downgrade(&awaited);
        thread::Builder::new()
            .name("exact.mac.calls".into())
            .spawn(move || {
                #[cfg(feature = "data-actor")]
                let Ok(actor) = actor::Actor::new(worker_sources, initial, &bytecode, resume) else {
                    wake.post(true);
                    return;
                };
                // The shared development host has the script engine, and an app can have only libraries.
                #[cfg(feature = "ibex-carrier")]
                let scripted = !bytecode.is_empty();
                let mut runtime = Runtime::open(
                    plan,
                    bytecode,
                    library,
                    #[cfg(exact_app_secrets)]
                    store,
                    #[cfg(exact_live_queries)]
                    reread,
                    #[cfg(exact_live_queries)]
                    waiting,
                );

                #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
                let mut jobs = modules::Jobs::new(
                    dispatch,
                    #[cfg(feature = "data-actor")]
                    actor,
                );
                #[cfg(feature = "ibex-carrier")]
                if scripted && runtime.ibex.is_err() {
                    wake.post(true);
                }
                loop {
                    #[cfg(feature = "data-actor")]
                    let request = jobs.actor.next(&receive);
                    #[cfg(not(feature = "data-actor"))]
                    let request = receive.recv().ok();
                    let Some(request) = request else {
                        break;
                    };
                    #[cfg(feature = "data-actor")]
                    let mut wake_empty = true;
                    let answers = match request {
                        #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
                        Request::Configure(sender) => {
                            #[cfg(feature = "data-actor")]
                            jobs.actor.configure_http(&sender);
                            runtime.http = sender.owner.clone();
                            runtime.ibex = runtime.ibex.and_then(|ibex| {
                                ibex.with_http_transport(std::sync::Arc::new(sender))
                            });
                            if scripted && runtime.ibex.is_err() {
                                wake.post(true);
                            }
                            continue;
                        }
                        #[cfg(exact_app_direct)]
                        Request::DirectLibraries(libs) => {
                            runtime.ibex = runtime
                                .ibex
                                .and_then(|ibex| ibex.with_direct_libraries(libs));
                            if scripted && runtime.ibex.is_err() {
                                wake.post(true);
                            }
                            continue;
                        }
                        #[cfg(all(feature = "data-actor", any(exact_app_http, test)))]
                        Request::Fetched(reply, lease, cap) => {
                            jobs.actor.fetched(reply, lease, cap, &jobs.dispatch)
                        }
                        #[cfg(feature = "data-actor")]
                        Request::Timer => {
                            let (answers, dispatched) = jobs.actor.timer(&jobs.dispatch);
                            wake_empty = dispatched;
                            answers
                        }
                        #[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
                        Request::Sockets(transport) => {
                            jobs.actor.sockets.transport = Some(transport);
                            continue;
                        }
                        #[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
                        Request::Resolved(id, destination) => {
                            jobs.actor.resolved(id, destination);
                            continue;
                        }
                        #[cfg(feature = "data-actor")]
                        Request::Socket(id, event) => {
                            let (answers, dispatched) =
                                jobs.actor.socket(id, event, &jobs.dispatch);
                            wake_empty = dispatched;
                            answers
                        }
                        #[cfg(feature = "data-actor")]
                        Request::Pull(ticket, cancel) => {
                            let (answers, dispatched) =
                                jobs.actor.pull(ticket, cancel, &jobs.dispatch);
                            wake_empty = dispatched;
                            answers
                        }
                        #[cfg(feature = "data-actor")]
                        Request::Reset(scope) => jobs.actor.reset(scope),
                        #[cfg(feature = "data-actor")]
                        Request::Close => break,
                        #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
                        Request::Complete(done) => {
                            #[cfg(any(exact_app_http, test))]
                            Calls::enter(&runtime.http, done.ticket);
                            jobs.complete(done)
                        }
                        #[cfg(feature = "data-actor")]
                        Request::Calls(batch, lease) => jobs.start(&mut runtime, batch, lease),
                        #[cfg(all(
                            feature = "app-modules",
                            feature = "ibex-carrier",
                            not(feature = "data-actor")
                        ))]
                        Request::Calls(batch) => jobs.start(&mut runtime, batch),
                        #[cfg(not(all(feature = "app-modules", feature = "ibex-carrier")))]
                        Request::Calls(batch) => batch
                            .into_iter()
                            .map(|call| {
                                #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
                                Calls::enter(&runtime.http, Interim::info(&call.capability).ticket);
                                let result = runtime.call(
                                    #[cfg(exact_live_queries)]
                                    Interim::info(&call.capability).ticket,
                                    Some((&call.target, Interim::info(&call.capability).kind())),
                                    &call.source,
                                    &call.args,
                                );
                                (call.capability, result)
                            })
                            .collect::<Answers>(),
                        #[cfg(exact_mac_store)]
                        Request::Discard(done) => {
                            done.post(!runtime.discard());
                            continue;
                        }
                    };
                    #[cfg(feature = "data-actor")]
                    if !jobs.actor.publish(&publish) && answers.is_empty() && !wake_empty {
                        continue;
                    }
                    if !answers.is_empty() && send.send(answers).is_err() {
                        break;
                    }
                    wake.post(false);
                }
                #[cfg(feature = "data-actor")]
                {
                    jobs.actor.vm.begin_shutdown();
                    drop(jobs.actor.answers());
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            #[cfg(exact_app_secrets)]
            unlocks,
            requests,
            replies,
            #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
            http: Default::default(),
            #[cfg(all(feature = "ibex-carrier", any(exact_app_upload, test)))]
            upload: None,
            #[cfg(all(feature = "ibex-carrier", any(exact_app_download, test)))]
            download: None,
            #[cfg(any(test, exact_mac_save))]
            save: None,
            waiting: 0,
            #[cfg(feature = "script-streams")]
            readers: Default::default(),
            #[cfg(exact_app_library)]
            libraries,
            #[cfg(exact_app_library)]
            library_plan,
            #[cfg(exact_app_direct)]
            bytecode: direct_bytecode,
            #[cfg(exact_live_queries)]
            woken,
            #[cfg(exact_live_queries)]
            awaited,
            #[cfg(feature = "data-actor")]
            issued: actor::Issued::new(sources, reads),
            #[cfg(feature = "data-actor")]
            scope,
            #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
            nested,
        })
    }

    fn exchange(
        &mut self,
        next: impl FnOnce(&mut Self, Answers) -> Result<Batch, String>,
    ) -> Result<(), String> {
        let mut answers = Vec::new();
        while self.waiting != 0 {
            match self.replies.try_recv() {
                Ok(replies) => {
                    self.waiting -= replies.len();
                    #[cfg(feature = "script-streams")]
                    for (cap, _) in &replies {
                        self.readers.remove(&Interim::info(cap).ticket);
                    }
                    if answers.is_empty() {
                        answers = replies;
                    } else {
                        answers.extend(replies);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("Mac app worker stopped".into());
                }
            };
        }
        #[cfg(not(any(
            all(feature = "app-modules", feature = "ibex-carrier"),
            exact_app_library
        )))]
        if self.waiting != 0 {
            return Ok(());
        }
        #[cfg(exact_app_library)]
        answers.extend(self.libraries.answers());
        #[cfg(any(test, exact_mac_save))]
        if let Some(save) = &mut self.save {
            for (cap, reply) in &answers {
                save.answer(Interim::info(cap).ticket, reply);
            }
        }
        #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
        self.http
            .finish(answers.iter().map(|a| Interim::info(&a.0).ticket));
        #[cfg(exact_live_queries)]
        self.forget(answers.iter().map(|a| Interim::info(&a.0).ticket));
        #[cfg_attr(not(exact_app_library), allow(unused_mut))]
        let mut calls = next(self, answers)?;
        #[cfg(any(test, exact_mac_save))]
        if let Some(save) = &mut self.save {
            for call in &calls {
                save.issue(call, Interim::info(&call.capability).ticket);
            }
        }
        #[cfg(exact_app_library)]
        self.libraries.take(&mut calls);
        #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
        for call in &calls {
            let ticket = Interim::info(&call.capability).ticket;
            self.http.issue(ticket, call.capability.clone());
        }
        #[cfg(exact_live_queries)]
        for call in &calls {
            let ticket = Interim::info(&call.capability).ticket;
            let mut awaited = self.awaited.lock().unwrap();
            awaited.insert(ticket, call.capability.clone());
        }
        if !calls.is_empty() {
            self.waiting += calls.len();
            self.requests
                .send(Request::Calls(
                    calls,
                    #[cfg(feature = "data-actor")]
                    self.scope.capture(),
                ))
                .map_err(|_| "Mac app worker closed")?;
        }
        Ok(())
    }

    #[cfg(exact_live_queries)]
    fn forget(&self, tickets: impl Iterator<Item = u64>) {
        let mut awaited = self.awaited.lock().unwrap();
        tickets.for_each(|ticket| drop(awaited.remove(&ticket)));
    }

    #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
    fn drain_nested(&mut self) -> impl Iterator<Item = crate::app_modules::Nested<Ticket>> + '_ {
        let requests = &self.requests;
        #[cfg(feature = "script-streams")]
        let readers = &mut self.readers;
        #[cfg(feature = "script-streams")]
        let waiting = &mut self.waiting;
        self.nested.try_iter().map(move |work| {
            // Once a resource has yielded, its subscription must not hold up a save.
            #[cfg(feature = "script-streams")]
            if work.request.operation == crate::app_modules::YIELD {
                let ticket = Interim::info(&work.capability).ticket;
                match work.request.id {
                    1 => {
                        readers.insert(ticket);
                    }
                    0 => {
                        readers.remove(&ticket);
                        *waiting -= 1;
                    }
                    _ => {}
                }
            }
            work.bind(requests.clone())
        })
    }

    fn idle(&self) -> bool {
        #[cfg(feature = "data-actor")]
        let live = self.issued.live_reads();
        #[cfg(not(feature = "data-actor"))]
        let live = 0;
        #[cfg(feature = "script-streams")]
        let live = live + self.readers.len();
        self.waiting == live
    }

    fn answers<T>(
        &mut self,
        state: &mut T,
        engine: impl Fn(&mut T) -> &mut Interim,
        settle: impl Fn(&mut T, u64),
        answers: Answers,
    ) -> Result<(), String> {
        for (ticket, reply) in answers {
            #[cfg(feature = "data-actor")]
            self.sync_actor(state, &engine, &settle, &mut Vec::new())?;
            let core = engine(state);
            let before = core.next_turn_index();
            #[cfg(feature = "data-actor")]
            let reply = self.issued.answer(core, &ticket, reply);
            #[cfg(not(feature = "data-actor"))]
            let reply = Some(reply);
            if let Some(reply) = reply {
                core.deliver(&ticket, reply);
            }
            if before != core.next_turn_index() {
                settle(state, before);
            }
        }
        Ok(())
    }

    fn pump(&mut self, session: &mut Session, flush_latest: bool) -> Result<(), String> {
        #[cfg(exact_app_library)]
        {
            let engine = &mut session.engine()?.engine;
            let fenced = engine.sync_auth_fence();
            if !self.libraries.has_plan() {
                self.libraries.set_plan(engine.plan());
                self.libraries
                    .init_account(engine.navigation_epoch(), engine.account_seal());
            } else {
                self.libraries.sync_account(
                    engine.navigation_epoch(),
                    engine.account_seal(),
                    fenced,
                );
            }
            self.libraries.retain(|cap| engine.accepts_reply(cap));
        }
        #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
        {
            let engine = &session.engine()?.engine;
            self.http.retain(|cap| engine.accepts_reply(cap));
        }
        #[cfg(exact_live_queries)]
        {
            let engine = &session.engine()?.engine;
            let mut awaited = self.awaited.lock().unwrap();
            awaited.retain(|_, cap| engine.accepts_reply(cap));
        }
        #[cfg(all(feature = "app-modules", feature = "ibex-carrier"))]
        for work in self.drain_nested() {
            let pending = session.modules.as_mut().ok_or("provider host missing")?;
            pending.inbox.push(work);
        }
        #[cfg(all(
            feature = "app-modules",
            exact_app_library,
            any(test, exact_app_packages)
        ))]
        {
            let compiled_reqs = self.libraries.take_package_requests();
            if !compiled_reqs.is_empty() {
                session
                    .modules
                    .get_or_insert_default()
                    .compiled_inbox
                    .extend(compiled_reqs);
            }
        }
        #[cfg(all(exact_app_library, any(test, exact_app_streams)))]
        {
            enum StreamOp {
                Opened(Ticket, bool),
                Sample(Ticket, u64, exact_library_session::StreamSampleData),
                Ended(Ticket),
                Failed(Ticket, CallFailure),
            }
            let mut ops = Vec::new();
            self.libraries.drain_streams(flush_latest, |notice| {
                ops.push(match notice {
                    exact_library_session::StreamNotice::Opened { cap, lossless } => {
                        StreamOp::Opened(cap.clone(), lossless)
                    }
                    exact_library_session::StreamNotice::Sample {
                        cap,
                        sequence,
                        sample,
                    } => StreamOp::Sample(cap.clone(), sequence, sample),
                    exact_library_session::StreamNotice::Ended { cap } => StreamOp::Ended(cap),
                    exact_library_session::StreamNotice::Failed { cap, failure } => {
                        StreamOp::Failed(cap, failure)
                    }
                });
            });
            for op in ops {
                let settle = session.settler();
                let loaded = session.engine()?;
                let before = loaded.engine.next_turn_index();
                match op {
                    StreamOp::Opened(cap, lossless) => {
                        if loaded.engine.open_stream_read(&cap, lossless)
                            == exact_engine_api::Verdict::AppRefused
                        {
                            let rejected = Interim::info(&cap).ticket;
                            self.libraries
                                .retain(|live| Interim::info(live).ticket != rejected);
                            let _ = loaded.engine.deliver(
                                &cap,
                                Reply::Called(Err(CallFailure::new(
                                    CallFailureKind::Unavailable,
                                    "compiled source opened a stream, which this caller cannot receive",
                                ))),
                            );
                        }
                    }
                    StreamOp::Sample(cap, seq, sample) => {
                        use exact_library_session::StreamSampleData;
                        match sample {
                            StreamSampleData::Bytes(b) => {
                                let _ = loaded.engine.publish_stream_value_bytes(&cap, seq, &b);
                            }
                            StreamSampleData::Table(t) => {
                                let _ = loaded.engine.publish_stream_table(&cap, seq, &t);
                            }
                            StreamSampleData::RawBytes(b) => {
                                let _ = loaded.engine.publish_stream_bytes(&cap, seq, &b);
                            }
                        }
                    }
                    StreamOp::Ended(cap) => {
                        let _ = loaded.engine.finish_actor_read(&cap);
                    }
                    StreamOp::Failed(cap, failure) => {
                        let _ = loaded.engine.deliver(&cap, Reply::Called(Err(failure)));
                    }
                }
                if before != loaded.engine.next_turn_index() {
                    settle(loaded);
                }
            }
        }
        #[cfg(feature = "data-actor")]
        actor::fence_session(session)?;
        #[cfg(feature = "data-actor")]
        // A pull can answer immediately. Leave that value for the next wake.
        for update in self.issued.reads.try_iter().collect::<Vec<_>>() {
            let settle = session.settler();
            let loaded = session.engine()?;
            let before = loaded.engine.next_turn_index();
            if self
                .issued
                .publish(&mut loaded.engine, update, &self.requests)?
            {
                self.waiting -= 1;
            }
            if before != loaded.engine.next_turn_index() {
                settle(loaded);
            }
        }
        self.exchange(|_worker, answers| {
            let (turns, hook) = (session.turns, session.settle);
            _worker.answers(
                session.engine()?,
                |s| &mut s.engine,
                |s, _| turns.settle(s, hook),
                answers,
            )?;
            #[cfg(exact_app_library)]
            {
                let engine = &mut session.engine()?.engine;
                let fenced = engine.sync_auth_fence();
                _worker.libraries.sync_account(
                    engine.navigation_epoch(),
                    engine.account_seal(),
                    fenced,
                );
            }
            // With no query out, a source that wakes faster than it answers still gets its answers
            // shown.
            #[cfg(exact_live_queries)]
            if _worker.idle() && _worker.woken.swap(false, Ordering::AcqRel) {
                let settle = session.settler();
                let loaded = session.engine()?;
                if loaded.engine.refresh_app_sources() {
                    settle(loaded);
                }
            }
            #[cfg(all(exact_app_library, any(test, exact_app_refresh)))]
            {
                let refreshes = _worker.libraries.take_refreshes();
                if !refreshes.is_empty() {
                    let settle = session.settler();
                    let loaded = session.engine()?;
                    let before = loaded.engine.next_turn_index();
                    let refs: Vec<&str> = refreshes.iter().map(String::as_str).collect();
                    if loaded
                        .engine
                        .refresh_terminal_sources(&refs)
                        .unwrap_or(false)
                        || before != loaded.engine.next_turn_index()
                    {
                        settle(loaded);
                    }
                }
            }
            let settle = session.settler();
            let loaded = session.engine()?;
            if loaded.engine.take_adopted_settings() {
                settle(loaded);
            }
            #[cfg(not(feature = "data-actor"))]
            #[cfg_attr(not(exact_live_queries), allow(unused_mut))]
            let mut calls = session.ordinary_calls()?;
            #[cfg(feature = "data-actor")]
            #[cfg_attr(not(exact_live_queries), allow(unused_mut))]
            let mut calls = _worker.actor_calls(
                session,
                |s| &mut s.engine.as_mut().unwrap().engine,
                |s, _| turns.settle(s.engine.as_mut().unwrap(), hook),
                actor::session_calls,
            )?;
            #[cfg(exact_live_queries)]
            {
                let engine = &session.engine()?.engine;
                calls.retain(|call| engine.accepts_reply(&call.capability));
            }
            Ok(calls)
        })
    }
}

/// Forward nested app.ts calls to the thread that owns the plan and engine.
/// An idle turn leaves the shared inbox unlocked.
///
/// # Safety
/// The live app worker belongs to the session and is exclusively borrowed on main.
#[doc(hidden)]
#[cfg(feature = "app-modules")]
pub unsafe fn take_worker_modules(
    raw: *mut c_void,
    push: impl FnOnce(&mut dyn FnMut(&mut crate::app_modules::Inbox)),
) -> bool {
    let mut any = false;
    #[cfg(feature = "ibex-carrier")]
    let mut ibex_batch: Vec<_> = raw
        .cast::<Worker>()
        .as_mut()
        .map(|w| w.drain_nested().collect())
        .unwrap_or_default();
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    let mut compiled_batch: Vec<_> = raw
        .cast::<Worker>()
        .as_ref()
        .map(|w| w.libraries.take_package_requests())
        .unwrap_or_default();
    #[cfg(feature = "ibex-carrier")]
    if !ibex_batch.is_empty() {
        any = true;
    }
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    if !compiled_batch.is_empty() {
        any = true;
    }
    if any {
        push(&mut |inbox| {
            #[cfg(feature = "ibex-carrier")]
            inbox.requests.extend(std::mem::take(&mut ibex_batch));
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            inbox.compiled.extend(std::mem::take(&mut compiled_batch));
        });
        return true;
    }
    let _ = (raw, push);
    false
}

/// Report nested imports ready for Swift without redeeming any engine replies.
///
/// # Safety
/// Non-null pointers belong to the same live window, exclusively borrowed on main.
#[cfg(all(
    feature = "app-modules",
    any(feature = "ibex-carrier", all(exact_app_library, exact_app_packages))
))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_transfer(raw: *mut c_void, session: *mut c_void) -> bool {
    let (Some(worker), Some(session)) = (
        raw.cast::<Worker>().as_mut(),
        session.cast::<Session>().as_mut(),
    ) else {
        return false;
    };
    if session.engine.is_none() {
        return false;
    }
    let modules = &mut session.modules;
    #[cfg(feature = "ibex-carrier")]
    for work in worker.drain_nested() {
        modules.get_or_insert_default().inbox.push(work);
    }
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    {
        let compiled = worker.libraries.take_package_requests();
        if !compiled.is_empty() {
            modules
                .get_or_insert_default()
                .compiled_inbox
                .extend(compiled);
        }
    }
    // The last pump before a take may already have moved a request ahead of its wake.
    let mut has_pending = false;
    #[cfg(feature = "ibex-carrier")]
    {
        has_pending |= modules.as_ref().is_some_and(|p| !p.inbox.is_empty());
    }
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    {
        has_pending |= modules
            .as_ref()
            .is_some_and(|p| !p.compiled_inbox.is_empty());
    }
    has_pending
}

/// # Safety
/// The owner exclusively borrows a live worker before pumping it. The callbacks live for the
/// worker's lifetime. The sender borrows the buffers only during preparation. The delegate
/// serializes events off the worker and waits for resume before reporting any response.
#[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
#[no_mangle]
pub unsafe extern "C" fn exact_http_sender_install(
    raw: *mut c_void,
    start: url_session::Start,
    control: url_session::Control,
) -> bool {
    let Some(worker) = raw.cast::<Worker>().as_ref() else {
        return false;
    };
    let sender = url_session::Sender {
        owner: std::sync::Arc::downgrade(&worker.http),
        start,
        control,
        #[cfg(any(exact_app_upload, test))]
        upload: worker.upload,
        #[cfg(any(exact_app_download, test))]
        download: worker.download.clone(),
    };
    worker.requests.send(Request::Configure(sender)).is_ok()
}

/// Let the sender that is installed next send app files.
///
/// # Safety
/// As for [`exact_http_sender_install`]. The path and the descriptor are borrowed for the call.
#[cfg(all(feature = "ibex-carrier", any(exact_app_upload, test)))]
#[no_mangle]
pub unsafe extern "C" fn exact_http_upload_install(
    raw: *mut c_void,
    open: url_session::upload::Open,
    start: url_session::upload::Start,
) {
    if let Some(worker) = raw.cast::<Worker>().as_mut() {
        worker.upload = Some(url_session::upload::Upload { open, start });
    }
}

/// Let the sender that is installed next write replies below `folder`.
///
/// # Safety
/// As for [`exact_http_sender_install`]. The folder is `len` bytes of UTF-8 for the call.
#[cfg(all(feature = "ibex-carrier", any(exact_app_download, test)))]
#[no_mangle]
pub unsafe extern "C" fn exact_http_download_install(
    raw: *mut c_void,
    folder: *const u8,
    len: usize,
    start: url_session::Start,
) {
    if folder.is_null() {
        return;
    }
    let folder = std::str::from_utf8(std::slice::from_raw_parts(folder, len));
    if let (Some(worker), Ok(folder)) = (raw.cast::<Worker>().as_mut(), folder) {
        let folder = std::path::Path::new(folder).into();
        worker.download = Some(url_session::download::Download { folder, start });
    }
}

/// Let the actor open WebSockets.
///
/// # Safety
/// The worker is live. Both callbacks can run on any thread for as long as the process lives, and
/// borrow their bytes for the call.
#[cfg(all(feature = "data-actor", any(exact_app_socket, test)))]
#[no_mangle]
pub unsafe extern "C" fn exact_actor_socket_install(
    raw: *mut c_void,
    open: sockets::Open,
    control: sockets::Control,
) {
    if let Some(worker) = raw.cast::<Worker>().as_ref() {
        let transport = sockets::Transport { open, control };
        let _ = worker.requests.send(Request::Sockets(transport));
    }
}

/// Exchange the calls of a collection window with its app worker.
///
/// # Safety
/// The worker belongs to this window and is exclusively borrowed on main.
#[doc(hidden)]
#[cfg(any(feature = "ibex-carrier", exact_app_library))]
pub unsafe fn exchange_origin_calls<T>(
    raw: *mut c_void,
    plan: &exact_plan::Plan,
    state: &mut T,
    engine: impl Fn(&mut T) -> &mut Interim,
    settle: impl Fn(&mut T, u64),
    next: impl FnMut(&mut T) -> Result<Batch, String>,
) -> Result<(), String> {
    let worker = raw.cast::<Worker>().as_mut().ok_or("missing app worker")?;
    #[cfg(feature = "data-actor")]
    actor::fence(state, &engine, &settle);
    #[cfg(any(
        exact_app_library,
        all(feature = "ibex-carrier", any(exact_app_http, test))
    ))]
    let live = {
        let core = &*engine(state);
        move |cap: &Ticket| core.accepts_reply(cap)
    };
    #[cfg(exact_app_library)]
    {
        if !worker.libraries.has_plan() {
            worker.libraries.set_plan(plan);
        }
        worker.libraries.retain(live);
    }
    #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
    worker.http.retain(live);
    let _ = plan;
    #[cfg(feature = "data-actor")]
    for update in worker.issued.reads.try_iter().collect::<Vec<_>>() {
        let before = engine(state).next_turn_index();
        if worker
            .issued
            .publish(engine(state), update, &worker.requests)?
        {
            worker.waiting -= 1;
        }
        if before != engine(state).next_turn_index() {
            settle(state, before);
        }
    }
    worker.exchange(|worker, answers| {
        worker.answers(state, &engine, &settle, answers)?;
        #[cfg(feature = "data-actor")]
        return worker.actor_calls(state, engine, settle, next);
        #[cfg(not(feature = "data-actor"))]
        {
            let mut next = next;
            next(state)
        }
    })
}

/// Exchange owned application calls. Only the engine thread can redeem the answers.
///
/// # Safety
/// The live call worker belongs to this window and is exclusively borrowed on main.
#[doc(hidden)]
#[cfg(not(feature = "data-actor"))]
pub unsafe fn exchange_worker_calls(
    raw: *mut c_void,
    #[cfg(any(
        exact_live_queries,
        exact_app_library,
        all(feature = "ibex-carrier", any(exact_app_http, test))
    ))]
    retired: &[u64],
    next: impl FnOnce(Answers) -> Result<Batch, String>,
) -> Result<(), String> {
    let worker = raw.cast::<Worker>().as_mut().ok_or("missing app worker")?;
    #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
    worker.http.finish(retired.iter().copied());
    #[cfg(exact_live_queries)]
    worker.forget(retired.iter().copied());
    #[cfg(exact_app_library)]
    worker
        .libraries
        .retain(|cap| !retired.contains(&Interim::info(cap).ticket));
    worker.exchange(|_, answers| next(answers))
}

/// Pass a wake of the data source on through `reread`, once no query is out. A wake that
/// `reread` does not take stays for the next turn.
///
/// # Safety
/// As for [`exchange_worker_calls`].
#[doc(hidden)]
#[cfg(exact_live_queries)]
pub unsafe fn take_query_wake(raw: *mut c_void, reread: impl FnOnce() -> bool) {
    let Some(worker) = raw.cast::<Worker>().as_ref() else {
        return;
    };
    if worker.waiting == 0 && worker.woken.swap(false, Ordering::AcqRel) && !reread() {
        worker.woken.store(true, Ordering::Release);
    }
}

/// # Safety
/// The plan and optional bytecode buffers are readable for their lengths. library is null
/// or a UTF-8 C string, copied before returning. The callback box is transferred
/// even on failure. Both callbacks must be callable on the worker until release.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_start(
    plan: *const u8,
    plan_len: usize,
    input: *const u8,
    input_len: usize,
    library: *const c_char,
    context: *mut c_void,
    notify: Notify,
    release: Callback,
) -> *mut c_void {
    exact_mac_calls_start_in_app(
        std::ptr::null_mut(),
        plan,
        plan_len,
        input,
        input_len,
        library,
        context,
        notify,
        release,
    )
}

/// # Safety
/// As for [`exact_mac_calls_start`]. A non-null app must be live for this
/// call and own the same release as the bytecode. A Core app with
/// a script, library or store worker can omit the plan buffer.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_start_in_app(
    app: *mut c_void,
    plan: *const u8,
    plan_len: usize,
    input: *const u8,
    input_len: usize,
    library: *const c_char,
    context: *mut c_void,
    notify: Notify,
    release: Callback,
) -> *mut c_void {
    #[cfg(all(
        exact_core_product,
        any(feature = "ibex-carrier", exact_app_library, exact_mac_store)
    ))]
    let shared = app
        .cast::<crate::window::AppHandle>()
        .as_ref()
        .map(|handle| handle.plan().clone());
    #[cfg(not(all(
        exact_core_product,
        any(feature = "ibex-carrier", exact_app_library, exact_mac_store)
    )))]
    let shared: Option<exact_plan::input::PlanRef> = {
        let _ = app;
        None
    };
    start_with_plan(
        shared, plan, plan_len, input, input_len, library, context, notify, release,
    )
}

/// # Safety
/// As for [`exact_mac_calls_start`]. The shared plan, if present, belongs to this window.
#[doc(hidden)]
pub unsafe fn start_with_plan(
    shared: Option<exact_plan::input::PlanRef>,
    plan: *const u8,
    plan_len: usize,
    input: *const u8,
    input_len: usize,
    library: *const c_char,
    context: *mut c_void,
    notify: Notify,
    release: Callback,
) -> *mut c_void {
    let wake = Wake {
        context,
        notify,
        release,
    };
    let bytes = if plan_len == 0 || plan.is_null() {
        &[]
    } else {
        slice::from_raw_parts(plan, plan_len)
    };
    let requires_plan = !cfg!(exact_live_queries)
        && (cfg!(feature = "ibex-carrier") || cfg!(exact_mac_store) || !cfg!(exact_app_library));
    if (requires_plan && shared.is_none() && bytes.is_empty())
        || (input_len != 0 && input.is_null())
        || !cfg!(exact_app_library) && cfg!(feature = "ibex-carrier") != (input_len > 0)
        || cfg!(exact_mac_store) != !library.is_null()
    {
        return std::ptr::null_mut();
    }
    let library = if library.is_null() {
        String::new()
    } else {
        match CStr::from_ptr(library).to_str() {
            Ok(s) if !s.is_empty() => s.to_owned(),
            _ => return std::ptr::null_mut(),
        }
    };
    #[cfg(exact_app_library)]
    let library_plan = shared
        .clone()
        .map(WorkerPlan::Shared)
        .or_else(|| (!bytes.is_empty()).then(|| WorkerPlan::Bytes(BootBytes::from(bytes))));
    let plan = match shared {
        Some(plan) => WorkerPlan::Shared(plan),
        None => WorkerPlan::Bytes(BootBytes::from(if cfg!(feature = "ibex-carrier") {
            bytes
        } else {
            &[]
        })),
    };
    let input = if input_len == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(input, input_len).to_vec()
    };
    Worker::start(
        plan,
        #[cfg(exact_app_library)]
        library_plan,
        input,
        library,
        wake,
        #[cfg(feature = "data-actor")]
        actor::Sources::new(option_env!("EXACT_DATA_ACTOR").unwrap_or("")),
    )
    .map_or(std::ptr::null_mut(), |worker| {
        Box::into_raw(Box::new(worker)).cast()
    })
}

/// # Safety
/// The live, exclusive session and worker belong to the same window. Call only on main.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_pump(raw: *mut c_void, session: *mut c_void) -> bool {
    let (Some(worker), Some(session)) = (
        raw.cast::<Worker>().as_mut(),
        session.cast::<Session>().as_mut(),
    ) else {
        return false;
    };
    worker.pump(session, false).is_ok()
}

/// # Safety
/// Only the owning window may inspect the live worker on the main thread.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_idle(raw: *mut c_void) -> bool {
    raw.cast::<Worker>().as_ref().is_some_and(|worker| {
        #[cfg(exact_app_library)]
        if !worker.libraries.idle() {
            return false;
        }
        worker.idle()
    })
}

/// # Safety
/// Main owns this worker and supplies the installed NUL-separated binding.
#[cfg(any(test, exact_mac_save))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_begin_save(
    raw: *mut c_void,
    binding: *const u8,
    count: usize,
) -> bool {
    if !exact_mac_calls_idle(raw) {
        return false;
    }
    let worker = &mut *raw.cast::<Worker>();
    let Ok(names) = std::str::from_utf8(slice::from_raw_parts(binding, count)) else {
        return false;
    };
    let Some(write) = names.splitn(3, '\0').nth(2) else {
        return false;
    };
    if worker.save.is_some() {
        return false;
    }
    worker.save = Some(Box::new(save::Save::Armed(write.into())));
    true
}

/// # Safety
/// Only the owning window may inspect the live worker on the main thread.
#[cfg(any(test, exact_mac_save))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_save_answered(raw: *mut c_void) -> bool {
    let worker = &*raw.cast::<Worker>();
    matches!(worker.save.as_deref(), Some(save::Save::Finished(_)))
}

/// # Safety
/// Main owns the live worker whose review is finishing or being cancelled.
#[cfg(any(test, exact_mac_save))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_end_save(raw: *mut c_void) -> bool {
    let worker = &mut *raw.cast::<Worker>();
    matches!(
        worker.save.take().as_deref(),
        Some(save::Save::Finished(true))
    )
}

/// An acknowledged discard is never queued behind a save already publishing.
/// # Safety
/// Only the owning window may call this after the user confirms discard. As with
/// start, the worker owns the callback box even if it cannot take the request.
#[cfg(exact_mac_store)]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_discard(
    raw: *mut c_void,
    context: *mut c_void,
    notify: Notify,
    release: Callback,
) {
    let reply = Wake {
        context,
        notify,
        release,
    };
    let Some(worker) = raw.cast::<Worker>().as_mut() else {
        return;
    };
    if worker.waiting == 0
        && env!("EXACT_MAC_STORE_SOURCES")
            .lines()
            .any(|name| name == "discardDraft")
    {
        let _ = worker.requests.send(Request::Discard(reply));
    }
}

/// # Safety
/// Transfer a worker returned by start exactly once. A running call owns no session reference.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_calls_close(raw: *mut c_void) {
    if !raw.is_null() {
        let worker = Box::from_raw(raw.cast::<Worker>());
        // A concurrent start can briefly own a strong reference during close.
        #[cfg(all(feature = "ibex-carrier", any(exact_app_http, test)))]
        worker.http.retain(|_| false);
        #[cfg(exact_app_secrets)]
        worker.unlocks.revoke_all();
        #[cfg(exact_app_library)]
        worker.libraries.clear_life_targets();
        drop(worker);
    }
}

#[cfg(feature = "data-actor")]
impl Drop for Worker {
    fn drop(&mut self) {
        self.scope.invalidate();
        // Provider callbacks can still own senders after the window closes.
        let _ = self.requests.send(Request::Close);
    }
}

#[cfg(all(test, feature = "data-actor"))]
mod actor_tests;

#[cfg(exact_app_secrets)]
mod secret_unlocks;

#[cfg(all(test, exact_live_queries, not(target_os = "watchos")))]
mod live_tests;

#[cfg(all(test, feature = "ibex-carrier"))]
#[test]
fn worker_uses_the_windows_decode_and_checks_replacement_bytes() {
    use exact_core_engine::ExactApp;
    use exact_js_ibex_compile::compile_module;
    use exact_plan::{input::PlanInput, table_id::ALL_MASK, Value};
    let mut builder = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = builder.primitive(exact_plan::TypeKind::String);
    builder.source("formatNote", &[string], string);
    let bytes = builder.finish().unwrap().encode();
    let input = PlanInput::decode_product::<ALL_MASK, false>(&bytes).unwrap();
    let app = ExactApp::new(input);
    let code = compile_module(
        "app.ts",
        "export function formatNote(body: string): string { return body; }",
    )
    .unwrap()
    .bytes;
    let mut worker = WorkerPlan::Shared(app.plan().clone())
        .carrier(code.clone())
        .unwrap();
    assert!(std::ptr::eq(worker.plan(), &**app.plan()));
    drop(app);
    let reload = |plan: &[u8]| WorkerPlan::Bytes(BootBytes::from(plan)).carrier(code.clone());
    assert!(reload(&bytes[..8]).is_err());
    let standalone = reload(&bytes).unwrap();
    assert!(!std::ptr::eq(standalone.plan(), worker.plan()));
    let body = Value::str("hi");
    let args = Value::list(vec![body.clone()]).to_bytes();
    assert_eq!(
        worker.invoke_bytes("formatNote", &args).unwrap().0,
        body.to_bytes()
    );
}
