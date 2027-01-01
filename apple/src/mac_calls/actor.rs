//! Retain the original caller for each ticket. A provider operation belongs
//! to the instance even when navigation revokes the first caller.
use super::{
    modules::Dispatch, Answers, Batch, Call, CallFailure, CallFailureKind, Interim, Reply, Request,
    Runtime, Ticket,
};
use crate::app_modules::ModuleResult;
use exact_js_api::{ActorIdentity, EngineConfig, ExecutionMode};
use exact_js_ibex::{
    actor::{
        sockets::{SocketEvent, SocketRequest},
        ActorInstance, ActorOperation, ActorRead, ActorTicket,
    },
    IbexActorRuntime, IbexAppCarrier,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, RecvTimeoutError, Sender},
    Arc,
};
use std::time::Duration;

/// Reads may open iterators. The engine owns the lifetime of every mutation.
pub(super) struct Issued {
    sources: Sources,
    read_sources: BTreeMap<u64, &'static str>,
    readers: BTreeMap<u64, (ActorTicket, Ticket, u64)>,
    pub reads: Receiver<Update>,
}

/// The worker and the reply queue share the index of names embedded by the build.
#[derive(Clone)]
pub(super) struct Sources(Arc<BTreeSet<&'static str>>);

impl Sources {
    pub fn new(names: &'static str) -> Self {
        Self(Arc::new(names.lines().collect()))
    }

    pub fn find(&self, source: &str) -> Option<&'static str> {
        self.0.get(source).copied()
    }
}

pub(super) fn session_calls(s: &mut super::Session) -> Result<Batch, String> {
    use exact_engine_api::Engine;
    let settle = s.settler();
    if let (Some(pending), Some(loaded)) = (&mut s.modules, &mut s.engine) {
        let before = loaded.engine.next_turn_index();
        let calls = pending.worker_calls(&mut loaded.engine);
        if before != loaded.engine.next_turn_index() {
            settle(loaded);
        }
        return Ok(calls);
    }
    s.ordinary_calls()
}

impl super::Worker {
    pub(super) fn actor_calls<T>(
        &mut self,
        state: &mut T,
        engine: impl Fn(&mut T) -> &mut Interim,
        settle: impl Fn(&mut T, u64),
        mut next: impl FnMut(&mut T) -> Result<Batch, String>,
    ) -> Result<Batch, String> {
        let mut ready = next(state)?;
        let mut settled = self.sync_actor(state, &engine, &settle, &mut ready)?;
        // Retirement can release a queue head or run a failure handler.
        // Only new tickets need dispatch approval.
        while settled {
            let mut calls = next(state)?;
            settled = self.sync_actor(state, &engine, &settle, &mut calls)?;
            ready.extend(calls);
        }
        Ok(ready)
    }

    pub(super) fn sync_actor<T>(
        &mut self,
        state: &mut T,
        engine: impl Fn(&mut T) -> &mut Interim,
        settle: impl Fn(&mut T, u64),
        calls: &mut Batch,
    ) -> Result<bool, String> {
        use exact_engine_api::Engine;
        let mut settled = fence(state, &engine, &settle);
        let core = engine(state);
        let sources = self.issued.sources.clone();
        // A mixed queue can release an old send even after the reset pump.
        if core.navigation_epoch() != self.scope.epoch
            || calls.iter().any(|call| {
                sources.find(&call.source).is_some() && core.actor_epoch(&call.capability).is_none()
            })
        {
            let mut row = 0;
            loop {
                let core = engine(state);
                let before = core.next_turn_index();
                let epoch = core.navigation_epoch();
                if !core
                    .retire_actor_send(&mut row, &|name| sources.find(name).is_some())
                    .map_err(|v| format!("actor mutation did not retire: {v:?}"))?
                {
                    break;
                }
                settled = true;
                settle(state, before);
                if engine(state).navigation_epoch() != epoch {
                    row = 0;
                }
            }
        }
        calls.retain(|call| {
            let Some(name) = sources.find(&call.source) else {
                return true;
            };
            let cap = &call.capability;
            let core = engine(state);
            if !core.accepts_reply(cap) {
                return false;
            }
            if core.actor_epoch(cap).is_none() {
                let before = core.next_turn_index();
                if !core.retry_actor_read(cap) {
                    core.deliver(cap, Runtime::unavailable(&format!("{name}: [js:retired]")));
                }
                settled = true;
                settle(state, before);
                return false;
            }
            if let Some(first) = core.dispatch_actor_mutation(cap) {
                return first;
            }
            self.issued.read(cap.ticket(), name);
            true
        });
        let core = engine(state);
        self.issued.cancel_left(core, &self.requests)?;
        let epoch = core.navigation_epoch();
        if epoch != self.scope.epoch {
            self.scope.advance(epoch);
            self.requests
                .send(Request::Reset(self.scope.clone()))
                .map_err(|_| "actor worker closed")?;
        }
        Ok(settled)
    }
}

impl Issued {
    pub fn new(sources: Sources, reads: Receiver<Update>) -> Self {
        Self {
            sources,
            read_sources: BTreeMap::new(),
            readers: BTreeMap::new(),
            reads,
        }
    }

    pub(super) fn read(&mut self, ticket: u64, name: &'static str) {
        self.read_sources.insert(ticket, name);
    }

    pub(super) fn answer(
        &mut self,
        core: &mut Interim,
        cap: &Ticket,
        reply: Reply,
    ) -> Option<Reply> {
        self.readers.remove(&cap.ticket());
        if let Some(name) = self.read_sources.remove(&cap.ticket()) {
            if core.actor_epoch(cap).is_none() {
                return (!core.retry_actor_read(cap))
                    .then(|| Runtime::unavailable(&format!("{name}: [js:retired]")));
            }
        }
        Some(reply)
    }
}

#[derive(Default, Clone)]
pub(super) struct Scope {
    pub epoch: u64,
    generation: Arc<AtomicU64>,
    #[cfg(any(exact_app_http, test))]
    http: Arc<std::sync::Mutex<Vec<std::sync::Weak<HttpCalls<()>>>>>,
}

impl Scope {
    pub fn advance(&mut self, epoch: u64) {
        self.invalidate();
        *self = Self {
            epoch,
            ..Self::default()
        };
    }

    pub fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        #[cfg(any(exact_app_http, test))]
        for owner in self.http.lock().unwrap().drain(..) {
            if let Some(owner) = owner.upgrade() {
                owner.retain(|_| false);
            }
        }
    }

    pub fn capture(&self) -> Lease {
        Lease(self.clone(), self.generation.load(Ordering::Acquire))
    }
}

#[derive(Clone)]
pub(crate) struct Lease(Scope, u64);

impl Lease {
    // A refresh can serve several callers. Give it its own cancellation table so
    // retiring one caller cannot interrupt another or cancel the next exchange.
    #[cfg(any(exact_app_http, test))]
    pub(super) fn http_owner(&self) -> Option<Arc<HttpCalls<()>>> {
        let mut owners = self.0.http.lock().unwrap();
        if !self.current() {
            return None;
        }
        let owner = Arc::new(HttpCalls::default());
        owner.issue(0, ());
        owners.retain(|owner| owner.strong_count() > 0);
        owners.push(Arc::downgrade(&owner));
        Some(owner)
    }

    pub fn live(&self, epoch: u64) -> bool {
        self.0.epoch == epoch && self.current()
    }

    /// Two requests with one lease have one realm, which numbers its streams.
    #[cfg(feature = "script-streams")]
    pub fn same(&self, other: &Self) -> bool {
        self.1 == other.1 && Arc::ptr_eq(&self.0.generation, &other.0.generation)
    }

    pub fn current(&self) -> bool {
        self.0.generation.load(Ordering::Acquire) == self.1
    }
}

/// What a request of the actor lasts for.
#[derive(Clone)]
pub(crate) struct Owner {
    pub lease: Lease,
    /// The calls that can have opened the stream. Shared promises can outlive their callers, so
    /// another request names none.
    #[cfg(feature = "script-streams")]
    readers: Vec<Ticket>,
}

impl Owner {
    pub fn live(&self, engine: &crate::CoreEngine, _stream: bool) -> bool {
        #[cfg(feature = "script-streams")]
        if _stream && !self.readers.iter().any(|cap| engine.accepts_reply(cap)) {
            return false;
        }
        self.lease.live(engine.navigation_epoch())
    }
}

#[cfg(any(exact_app_socket, test))]
pub(super) struct Sockets {
    pub transport: Option<super::sockets::Transport>,
    pub route: Option<super::sockets::Route>,
    open: BTreeMap<u64, Connection>,
}

#[cfg(any(exact_app_socket, test))]
enum Connection {
    Resolving(Vec<String>),
    Open(super::sockets::Socket),
}

/// The declared sources of a session in one realm. No VM is allocated until the first call.
pub(super) struct Actor {
    pub sources: Sources,
    scope: Scope,
    pub vm: IbexActorRuntime,
    digest: [u8; 32],
    #[cfg(any(exact_app_http, test))]
    http: Option<super::url_session::Sender<()>>,
    #[cfg(any(exact_app_socket, test))]
    pub(super) sockets: Sockets,
    /// What happens outside the worker comes back to it here.
    requests: Sender<super::Request>,
    pub(super) calls: BTreeMap<u64, (ActorTicket, Ticket, String)>,
    /// The last call that started. A timer and a socket work for it.
    caller: Option<(Ticket, Lease)>,
}

impl Actor {
    pub fn new(
        sources: Sources,
        scope: Scope,
        bytes: &[u8],
        requests: Sender<super::Request>,
    ) -> Result<Self, String> {
        let vm = IbexActorRuntime::new(
            EngineConfig::default(),
            scope.epoch,
            ExecutionMode::StatefulActor,
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            sources,
            scope,
            vm,
            digest: Sha256::digest(bytes).into(),
            calls: BTreeMap::new(),
            caller: None,
            #[cfg(any(exact_app_http, test))]
            http: None,
            #[cfg(any(exact_app_socket, test))]
            sockets: Sockets {
                transport: None,
                route: (!bytes.is_empty())
                    .then(|| super::sockets::Route::new(bytes))
                    .transpose()?,
                open: BTreeMap::new(),
            },
            requests,
        })
    }

    pub fn reset(&mut self, scope: Scope) -> Answers {
        self.vm.retire();
        self.scope = scope;
        self.answers()
    }

    pub fn start(
        &mut self,
        app: &IbexAppCarrier,
        call: Call<Ticket>,
        lease: &Lease,
        dispatch: &Sender<Dispatch>,
    ) -> Answers {
        let cap = call.capability;
        if !lease.current() || !Arc::ptr_eq(&lease.0.generation, &self.scope.generation) {
            return vec![(
                cap,
                Runtime::unavailable(&format!("{}: [js:retired]", call.source)),
            )];
        }
        let info = cap.info();
        #[cfg(any(exact_app_http, test))]
        if self.http.is_some() && info.kind() != exact_engine_api::Kind::OneShot {
            return vec![(
                cap,
                Runtime::unavailable("Use a one-shot call for actor HTTP"),
            )];
        }
        self.vm.bind(ActorIdentity {
            session: info.session,
            account_partition_epoch: self.scope.epoch,
            bytecode_digest: self.digest,
            runtime_generation: info.generation,
        });
        self.caller = Some((cap.clone(), lease.clone()));
        let token = self.vm.instance();
        let result = self
            .vm
            .start_local_call(&token, app, &call.source, &call.args);
        match result {
            Ok(ticket) => {
                self.calls
                    .insert(ticket.id, (ticket, cap.clone(), call.source));
            }
            Err(error) => {
                let mut answers = self.drain(token, cap.clone(), lease, dispatch).0;
                answers.push((cap, Reply::Called(Err(error.to_call_failure(&call.source)))));
                return answers;
            }
        }
        self.drain(token, cap, lease, dispatch).0
    }

    /// The next request, or a timer that is due while none waits.
    pub fn next(&self, requests: &Receiver<super::Request>) -> Option<super::Request> {
        let Some(wait) = self.vm.next_timer_ms() else {
            return requests.recv().ok();
        };
        match requests.recv_timeout(Duration::from_secs_f64(wait / 1000.)) {
            Err(RecvTimeoutError::Timeout) => Some(super::Request::Timer),
            request => request.ok(),
        }
    }

    pub fn timer(&mut self, dispatch: &Sender<Dispatch>) -> (Answers, bool) {
        self.turn(None, dispatch, IbexActorRuntime::run_timer)
    }

    pub fn socket(
        &mut self,
        id: u64,
        event: SocketEvent,
        dispatch: &Sender<Dispatch>,
    ) -> (Answers, bool) {
        #[cfg(any(exact_app_socket, test))]
        let read = matches!(event, SocketEvent::Message(_));
        #[cfg(any(exact_app_socket, test))]
        if matches!(event, SocketEvent::Closed { .. } | SocketEvent::Failed(_)) {
            self.sockets.open.remove(&id);
        }
        let answers = self.turn(None, dispatch, |vm| vm.hear_socket(id, event));
        #[cfg(any(exact_app_socket, test))]
        if let Some(Connection::Open(socket)) = self.sockets.open.get(&id).filter(|_| read) {
            socket.read();
        }
        answers
    }

    /// Timers and sockets use the last caller. Each iterator has its own caller.
    fn turn(
        &mut self,
        reader: Option<Ticket>,
        dispatch: &Sender<Dispatch>,
        run: impl FnOnce(&mut IbexActorRuntime) -> Option<ActorInstance>,
    ) -> (Answers, bool) {
        let Some((cap, lease)) = self.caller.clone().filter(|(_, lease)| lease.current()) else {
            self.vm.retire();
            return (self.answers(), false);
        };
        match run(&mut self.vm) {
            Some(token) => self.drain(token, reader.unwrap_or(cap), &lease, dispatch),
            None => (vec![], false),
        }
    }

    pub fn complete(
        &mut self,
        (op, lease, cap): (ActorOperation, Lease, Ticket),
        result: Option<ModuleResult>,
        dispatch: &Sender<Dispatch>,
    ) -> Answers {
        if !lease.current() {
            return vec![];
        }
        let token = self.vm.instance();
        let reply = result.unwrap_or_else(|| {
            Err(CallFailure::new(
                CallFailureKind::Unavailable,
                "module operation cancelled",
            ))
        });
        self.vm.complete_reply(&op, reply);
        self.drain(token, cap, &lease, dispatch).0
    }

    pub(super) fn drain(
        &mut self,
        token: ActorInstance,
        cap: Ticket,
        lease: &Lease,
        dispatch: &Sender<Dispatch>,
    ) -> (Answers, bool) {
        let mut dispatched = false;
        for (op, request) in self.vm.take_requests() {
            #[cfg(feature = "script-streams")]
            let readers: Vec<_> = (self.vm.stream_callers(&op).iter())
                .filter_map(|call| Some(self.calls.get(&call.id)?.1.clone()))
                .collect();
            #[cfg(feature = "script-streams")]
            let cap = readers.first().unwrap_or(&cap);
            let capability = cap.clone();
            let owner = Owner {
                lease: lease.clone(),
                #[cfg(feature = "script-streams")]
                readers,
            };
            if dispatch
                .send(Dispatch {
                    capability,
                    request,
                    actor: Some((op, owner)),
                })
                .is_err()
            {
                self.vm.retire();
                break;
            }
            dispatched = true;
        }
        #[cfg(any(exact_app_http, test))]
        while let Some(fetch) = self.vm.take_fetch() {
            if self.send(fetch, lease.clone(), cap.clone()).is_err() {
                self.vm.retire();
            }
        }
        if self.vm.instance() != token {
            self.scope.invalidate();
        }
        (self.answers(), dispatched)
    }

    pub fn answers(&mut self) -> Answers {
        for (instance, error) in self.vm.take_diagnostics() {
            eprintln!("dataActor {:?}: {error}", instance.identity());
        }
        let mut answers = Vec::new();
        for (ticket, reply) in self.vm.take_replies() {
            let accepted = self.calls.entry(ticket.id);
            if let std::collections::btree_map::Entry::Occupied(entry) = accepted {
                if entry.get().0 == ticket {
                    answers.push((entry.remove().1, reply));
                    continue;
                }
            }
            self.scope.invalidate();
            self.vm.retire();
            self.vm.take_replies();
            answers.extend(std::mem::take(&mut self.calls).into_values().map(
                |(_, cap, source)| {
                    let message = format!("{source}: invalid actor ticket");
                    (cap, Runtime::unavailable(&message))
                },
            ));
            break;
        }
        // After everything that can retire the actor, which closes its sockets.
        for (id, request) in self.vm.take_sockets() {
            #[cfg(any(exact_app_socket, test))]
            if self.sockets.transport.is_some() && self.sockets.route.is_some() {
                self.ask_socket(id, request);
                continue;
            }
            if let SocketRequest::Open { .. } = request {
                let why = "This build has no WebSocket. Build and install the app again";
                let failed = super::Request::Socket(id, SocketEvent::Failed(why.into()));
                let _ = self.requests.send(failed);
            }
        }
        answers
    }
}

#[cfg(any(exact_app_socket, test))]
impl Actor {
    fn fail_socket(&self, id: u64, why: String) {
        let _ = self
            .requests
            .send(super::Request::Socket(id, SocketEvent::Failed(why)));
    }

    fn ask_socket(&mut self, id: u64, request: SocketRequest) {
        if let SocketRequest::Open { url, protocols } = request {
            let requests = self.requests.clone();
            self.sockets
                .open
                .insert(id, Connection::Resolving(protocols));
            let route = self.sockets.route.as_ref().unwrap();
            if let Err(error) = route.resolve(url, move |result| {
                let _ = requests.send(super::Request::Resolved(id, result));
            }) {
                self.fail_socket(id, error.to_string());
            }
        } else if let Some(slot) = self.sockets.open.get_mut(&id) {
            match slot {
                Connection::Open(socket) => socket.ask(&request),
                Connection::Resolving(_) => {
                    self.sockets.open.remove(&id);
                    self.fail_socket(id, "The WebSocket closed before it opened".into());
                }
            }
        }
    }

    pub(super) fn resolved(
        &mut self,
        id: u64,
        result: Result<super::sockets::Destination, String>,
    ) {
        // A close or reset may have retired this opening while the name was resolving.
        let Some(Connection::Resolving(protocols)) = self.sockets.open.remove(&id) else {
            return;
        };
        if !self
            .caller
            .as_ref()
            .is_some_and(|(_, lease)| lease.current())
        {
            return;
        }
        let destination = match result {
            Ok(destination) => destination,
            Err(why) => return self.fail_socket(id, why),
        };
        let requests = self.requests.clone();
        let hear = move |event| {
            let _ = requests.send(super::Request::Socket(id, event));
        };
        if let Some(socket) =
            self.sockets
                .transport
                .unwrap()
                .connect(&destination, &protocols, None, hear)
        {
            self.sockets.open.insert(id, Connection::Open(socket));
        }
    }
}

#[cfg(any(exact_app_http, test))]
use exact_js_ibex::actor::http::{Fetch, FetchReply};
#[cfg(any(exact_app_http, test))]
use exact_service_http::HttpCalls;

#[cfg(any(exact_app_http, test))]
impl Actor {
    pub fn configure_http(&mut self, sender: &super::url_session::Sender<Ticket>) {
        self.vm.enable_http();
        self.http = Some(sender.owned_by(Default::default()));
    }

    fn send(&self, fetch: Fetch, lease: Lease, cap: Ticket) -> std::io::Result<()> {
        let mut sender = self.http.clone().unwrap();
        let resume = self.requests.clone();
        // A reset can end the lease while the turn runs. The error retires the VM.
        let owner = lease.http_owner().ok_or(std::io::ErrorKind::Interrupted)?;
        sender.owner = Arc::downgrade(&owner);
        std::thread::Builder::new()
            .name("exact.actor.http".into())
            .spawn(move || {
                fetch.dispatch(Arc::new(sender), owner, |reply| {
                    let _ = resume.send(super::Request::Fetched(reply, lease.clone(), cap.clone()));
                });
            })?;
        Ok(())
    }

    pub fn fetched(
        &mut self,
        reply: FetchReply,
        lease: Lease,
        cap: Ticket,
        dispatch: &Sender<Dispatch>,
    ) -> Answers {
        if !lease.current() {
            return vec![];
        }
        let token = self.vm.instance();
        self.vm.complete_fetch(reply);
        self.drain(token, cap, &lease, dispatch).0
    }
}

pub(super) type Update = (Ticket, ActorTicket, ActorRead);

/// Applies a login change that another window made, before an answer to the earlier login is read.
pub(super) fn fence<T>(
    state: &mut T,
    engine: impl Fn(&mut T) -> &mut super::Interim,
    settle: impl Fn(&mut T, u64),
) -> bool {
    use exact_engine_api::Engine;
    let before = engine(state).next_turn_index();
    engine(state).sync_auth_fence();
    let settled = before != engine(state).next_turn_index();
    if settled {
        settle(state, before);
    }
    settled
}

pub(super) fn fence_session(session: &mut super::Session) -> Result<(), String> {
    let (turns, hook) = (session.turns, session.settle);
    fence(
        session.engine()?,
        |s| &mut s.engine,
        |s, _| turns.settle(s, hook),
    );
    Ok(())
}

impl Actor {
    pub fn publish(&mut self, send: &Sender<Update>) -> bool {
        let mut sent = false;
        for (ticket, read) in self.vm.take_reads() {
            let Some((issued, cap, _)) = self.calls.get(&ticket.id) else {
                continue;
            };
            if issued != &ticket {
                continue;
            }
            let cap = cap.clone();
            if matches!(read, ActorRead::End) {
                self.calls.remove(&ticket.id);
            }
            sent |= send.send((cap, ticket, read)).is_ok();
        }
        sent
    }

    pub fn pull(
        &mut self,
        ticket: ActorTicket,
        cancel: bool,
        dispatch: &Sender<Dispatch>,
    ) -> (Answers, bool) {
        let Some((_, cap, _)) = self
            .calls
            .get(&ticket.id)
            .filter(|(issued, _, _)| issued == &ticket)
        else {
            return (vec![], false);
        };
        let (mut answers, dispatched) = self.turn(Some(cap.clone()), dispatch, |vm| {
            vm.resume_read(&ticket, cancel);
            Some(ticket.instance.clone())
        });
        if cancel {
            if let Some((_, cap, _)) = self.calls.remove(&ticket.id) {
                answers.push((cap, Runtime::unavailable("Actor read cancelled")));
            }
        }
        (answers, dispatched)
    }
}

impl Issued {
    pub fn live_reads(&self) -> usize {
        self.readers
            .values()
            .filter(|(_, _, seq)| *seq != 0)
            .count()
    }

    pub fn publish(
        &mut self,
        engine: &mut super::Interim,
        (cap, reader, read): Update,
        requests: &Sender<super::Request>,
    ) -> Result<bool, String> {
        use exact_engine_api::{Engine, Verdict};
        let id = cap.ticket();
        if matches!(read, ActorRead::End) {
            self.readers.remove(&id);
            self.read_sources.remove(&id);
            engine.finish_actor_read(&cap);
            return Ok(true);
        }
        let Some(epoch) = engine.actor_epoch(&cap) else {
            return Ok(false);
        };
        let accepted = epoch == engine.navigation_epoch()
            && match read {
                ActorRead::Open => {
                    self.readers.insert(id, (reader.clone(), cap.clone(), 0));
                    engine.open_actor_read(&cap) == Verdict::Accepted
                }
                ActorRead::Value(bytes) => {
                    self.readers.get_mut(&id).is_some_and(|(_, _, sequence)| {
                        *sequence += 1;
                        exact_plan::Value::from_bytes(&bytes).is_ok_and(|value| {
                            engine.publish_module_value(&cap, *sequence, value) == Verdict::Accepted
                        })
                    })
                }
                ActorRead::End => unreachable!(),
            };
        let live = engine.accepts_reply(&cap);
        if live && !accepted && epoch == engine.navigation_epoch() {
            engine.deliver(&cap, Runtime::unavailable("Invalid actor iterator result"));
        }
        let cancel = !accepted || !live;
        if cancel {
            self.readers.remove(&id);
        }
        // The value or its failure can make a guard reset navigation. Reset closes every reader.
        if epoch != engine.navigation_epoch() {
            return Ok(false);
        }
        requests
            .send(super::Request::Pull(reader, cancel))
            .map_err(|_| "actor worker closed")?;
        Ok(false)
    }

    pub fn cancel_left(
        &mut self,
        engine: &super::Interim,
        requests: &Sender<super::Request>,
    ) -> Result<(), String> {
        let mut closed = false;
        self.readers.retain(|_, (reader, cap, _)| {
            if engine.accepts_reply(cap) {
                return true;
            }
            if engine.actor_epoch(cap).is_none() {
                return false;
            }
            closed |= requests
                .send(super::Request::Pull(reader.clone(), true))
                .is_err();
            false
        });
        if closed {
            return Err("actor worker closed".into());
        }
        Ok(())
    }
}
