//! The worker of one session's `dataActor`.
#[cfg(not(exact_no_actor_modules))]
use super::ModuleRequests;
use super::{Event, Host, Idle, Job, OwnerWake, Scope, Worker};
#[cfg(exact_app_http)]
use crate::app_http::{NoRequests, Sender};
use exact_core_engine::Capability;
use exact_engine_api::{Call, Reply};
use exact_js_api::{ActorIdentity, EngineConfig, ExecutionMode};
#[cfg(exact_actor_sockets)]
use exact_js_ibex::actor::sockets::{SocketEvent, SocketMessage, SocketRequest, MESSAGE_LIMIT};
use exact_js_ibex::actor::ActorRead;
#[cfg(exact_app_http)]
use exact_js_ibex::actor::{http::Fetch, ActorInstance};
#[cfg(exact_actor_sockets)]
use exact_js_ibex::socket_grants;
use exact_js_ibex::{IbexActorRuntime, IbexAppCarrier};
#[cfg(exact_actor_sockets)]
use exact_service_http::SocketGrants;
#[cfg(exact_actor_sockets)]
use exact_service_sockets::{
    AsyncWebSocketClient, SocketOpenRequest, WsEvent, WsFrame, WsMessageKind,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::Builder;
use std::time::Duration;
#[cfg(exact_actor_sockets)]
use std::time::Instant;

#[cfg(exact_actor_sockets)]
/// How long the connections of a session that ends wait for their closing handshake.
const GOODBYE: Duration = Duration::from_secs(1);

#[cfg(exact_actor_sockets)]
struct Socket {
    open: bool,
    /// The last sign of life, or the ping that asked for one.
    heard: Instant,
    pinged: bool,
}

#[cfg(exact_app_secrets)]
struct Secrets {
    files: crate::kept_secrets::KeptFiles<crate::kept_secrets::Keystore>,
    // Only the worker switches this handle. The owner ends the scope directly.
    scope: std::sync::Mutex<Arc<Scope>>,
}

#[cfg(exact_app_secrets)]
impl exact_service_secrets::SecretStore for Secrets {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        let scope = self.scope.lock().unwrap().clone();
        scope.check_secret()?;
        let result = self.files.read(name);
        scope.check_secret()?;
        result
    }

    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String> {
        let scope = self.scope.lock().unwrap().clone();
        scope.check_secret()?;
        self.files.write_while(name, seen, value, || {
            let guard = scope.secret_guard();
            scope.check_secret()?;
            Ok(guard)
        })
    }
}

struct Work {
    #[cfg(exact_app_secrets)]
    secrets: Arc<Secrets>,
    app: IbexAppCarrier,
    vm: IbexActorRuntime,
    #[cfg(not(exact_no_actor_modules))]
    modules: ModuleRequests,
    #[cfg(not(exact_no_actor_modules))]
    activated: u64,
    #[cfg(exact_app_http)]
    /// The module of the last turn. A fault replaces it.
    instance: ActorInstance,
    digest: [u8; 32],
    #[cfg(exact_app_http)]
    http: Sender<()>,
    #[cfg(exact_actor_sockets)]
    dial: Box<dyn Fn() -> Result<Arc<dyn AsyncWebSocketClient>, String> + Send>,
    #[cfg(exact_actor_sockets)]
    client: Option<Arc<dyn AsyncWebSocketClient>>,
    #[cfg(exact_actor_sockets)]
    silence: Duration,
    wake: OwnerWake,
    posted: Arc<AtomicBool>,
    #[cfg(any(exact_app_http, exact_actor_sockets))]
    /// What happens outside the worker comes back to it here.
    jobs: mpsc::Sender<Job>,
    scope: Arc<Scope>,
    answers: mpsc::Sender<Vec<Event>>,
    /// The engine's ticket for each call of the module.
    calls: BTreeMap<u64, u64>,
    #[cfg(exact_actor_sockets)]
    sockets: BTreeMap<u64, Socket>,
}

pub(super) fn spawn(
    host: &Host,
    app: &IbexAppCarrier,
    _worker: &Worker,
    (scope, asked, answers): Idle,
) -> std::io::Result<()> {
    let (plan, code) = (app.plan().clone(), app.bytecode().to_vec());
    let wake = host.wake.clone();
    #[cfg(exact_app_http)]
    let http = host.http.clone().unwrap();
    #[cfg(exact_actor_sockets)]
    let sockets = host.sockets.clone();
    #[cfg(any(exact_app_http, exact_actor_sockets))]
    let jobs = _worker.jobs.clone();
    #[cfg(not(exact_no_actor_modules))]
    let realm = _worker.realm.clone();
    let posted = host.posted.clone();
    let (last_posted, last_wake) = (posted.clone(), wake.clone());
    let work = move || -> Result<(), String> {
        let digest = Sha256::digest(&code).into();
        #[cfg(exact_actor_sockets)]
        let grants = SocketGrants::parse(&socket_grants(&code).map_err(|e| e.to_string())?)?;
        #[cfg(exact_actor_sockets)]
        let grants = Arc::new(grants);
        let app = IbexAppCarrier::from_plan(plan, code, EngineConfig::default())?;
        #[cfg(exact_app_http)]
        // A request goes out through [`Work::fetch`], never from inside a call.
        let app = app.with_http_transport(Arc::new(NoRequests))?;
        #[cfg(exact_app_secrets)]
        let secrets = Arc::new(Secrets {
            files: crate::kept_secrets::files()?,
            scope: std::sync::Mutex::new(scope.clone()),
        });
        #[cfg(exact_app_secrets)]
        let app = app.with_secret_store(secrets.clone())?;
        let (config, mode) = (EngineConfig::default(), ExecutionMode::StatefulActor);
        let vm = IbexActorRuntime::new(config, 0, mode, []).map_err(|e| e.to_string())?;
        #[cfg(exact_app_http)]
        let vm = {
            let mut vm = vm;
            vm.enable_http();
            vm
        };
        Work {
            #[cfg(exact_app_secrets)]
            secrets,
            app: crate::local_calls::configure(app),
            #[cfg(exact_app_http)]
            instance: vm.instance(),
            vm,
            #[cfg(not(exact_no_actor_modules))]
            modules: ModuleRequests {
                realm,
                issued_by: None,
            },
            #[cfg(not(exact_no_actor_modules))]
            activated: 0,
            digest,
            #[cfg(exact_app_http)]
            http,
            #[cfg(exact_actor_sockets)]
            silence: sockets.as_ref().map_or(Duration::MAX, |s| s.silence),
            #[cfg(exact_actor_sockets)]
            dial: Box::new(move || {
                let sockets = sockets.clone();
                let sockets = sockets.ok_or("This app has no WebSocket client")?;
                let (grants, open) = (grants.clone(), sockets.open.clone());
                open(Arc::new(move |url| {
                    grants.addresses(url, &*sockets.resolve)
                }))
            }),
            #[cfg(exact_actor_sockets)]
            client: None,
            wake,
            posted,
            #[cfg(any(exact_app_http, exact_actor_sockets))]
            jobs,
            scope,
            answers,
            calls: BTreeMap::new(),
            #[cfg(exact_actor_sockets)]
            sockets: BTreeMap::new(),
        }
        .run(&asked);
        Ok(())
    };
    let run = move || {
        let why = match catch_unwind(AssertUnwindSafe(work)) {
            Ok(Ok(())) => return,
            Ok(Err(why)) => why,
            Err(panic) => match panic.downcast::<String>() {
                Ok(why) => *why,
                Err(panic) => (panic.downcast_ref::<&str>().copied())
                    .unwrap_or("the worker panicked")
                    .into(),
            },
        };
        log(why);
        // The session finds the channel closed, and fails the calls that wait.
        last_posted.store(true, Ordering::Release);
        last_wake();
    };
    let thread = Builder::new().name("exact-data-actor".into()).spawn(run);
    thread.map(drop)
}

fn log(what: impl std::fmt::Display) {
    #[cfg(any(test, exact_android_diagnostics))]
    crate::log_warning(Some(format!("dataActor: {what}").replace('\0', "")));
    #[cfg(not(any(test, exact_android_diagnostics)))]
    eprintln!("dataActor: {what}");
}

impl Work {
    fn run(mut self, asked: &mpsc::Receiver<Job>) {
        loop {
            let job = match self.wait() {
                Some(wait) => match asked.recv_timeout(wait) {
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(job) => Some(job),
                },
                None => match asked.recv() {
                    Ok(job) => Some(job),
                    Err(_) => break,
                },
            };
            let mut batch = Vec::new();
            match job {
                Some(Job::End) => break,
                Some(Job::Reset(scope, answers)) => {
                    super::retire(&mut self.vm);
                    self.calls.clear();
                    #[cfg(not(exact_no_actor_modules))]
                    self.modules.retire();
                    #[cfg(exact_actor_sockets)]
                    self.leave();
                    #[cfg(exact_app_secrets)]
                    {
                        *self.secrets.scope.lock().unwrap() = scope.clone();
                    }
                    (self.scope, self.answers) = (scope, answers);
                    continue;
                }
                // The session has reset, so this belongs to the old module.
                _ if self.scope.over() => continue,
                None => {}
                Some(Job::Call {
                    call,
                    #[cfg(not(exact_no_actor_modules))]
                    activation,
                }) => self.start(
                    call,
                    &mut batch,
                    #[cfg(not(exact_no_actor_modules))]
                    activation,
                ),
                Some(Job::Pull(ticket, cancel)) => {
                    self.vm.resume_read(&ticket, cancel);
                    if cancel {
                        self.calls.remove(&ticket.id);
                    }
                }
                #[cfg(exact_actor_sockets)]
                Some(Job::Socket(id, event)) => self.hear(id, event),
                #[cfg(exact_app_http)]
                Some(Job::Fetched(reply)) => self.vm.complete_fetch(reply),
                #[cfg(not(exact_no_actor_modules))]
                Some(Job::Completed(operation, result)) => {
                    self.vm.complete_reply(&operation, result)
                }
            }
            // A busy queue can supply a job even when the wait is zero.
            #[cfg(exact_actor_sockets)]
            self.watch();
            self.settle(batch);
            if !self.scope.over() && self.vm.run_timer().is_some() {
                self.settle(Vec::new());
            }
        }
        self.vm.begin_shutdown();
        #[cfg(exact_actor_sockets)]
        self.shutdown(asked);
    }

    #[cfg(exact_actor_sockets)]
    fn shutdown(&mut self, asked: &mpsc::Receiver<Job>) {
        let mut left = self.leave();
        let deadline = Instant::now() + GOODBYE;
        while !left.is_empty() {
            let wait = deadline.saturating_duration_since(Instant::now());
            match asked.recv_timeout(wait) {
                Ok(Job::Socket(id, WsEvent::Closed { .. } | WsEvent::Failed(_))) => {
                    left.remove(&id);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    /// How long until a timer of the module or a silent connection needs a turn.
    fn wait(&self) -> Option<Duration> {
        if self.scope.over() {
            return None;
        }
        let timer = self.vm.next_timer_ms();
        let timer = timer.map(|ms| Duration::from_secs_f64(ms / 1000.));
        #[cfg(not(exact_actor_sockets))]
        return timer;
        #[cfg(exact_actor_sockets)]
        {
            let heard = self.sockets.values().filter(|s| s.open).map(|s| s.heard);
            let silent = heard
                .min()
                .map(|heard| self.silence.saturating_sub(heard.elapsed()));
            timer.into_iter().chain(silent).min()
        }
    }

    #[cfg(exact_actor_sockets)]
    /// Ask each silent connection for a sign of life, and give up on one that gave none.
    fn watch(&mut self) {
        let Some(client) = &self.client else {
            return;
        };
        let (silence, mut lost) = (self.silence, Vec::new());
        for (&id, socket) in &mut self.sockets {
            if !socket.open || socket.heard.elapsed() < silence {
                continue;
            }
            if socket.pinged {
                client.drop_socket(id);
                lost.push(id);
                continue;
            }
            (socket.heard, socket.pinged) = (Instant::now(), true);
            let (kind, payload) = (WsMessageKind::Ping, Vec::new());
            (self.scope).sends(|| client.send(id, 0, WsFrame { kind, payload }));
        }
        for id in lost {
            self.fail(id, "The server does not answer");
        }
    }

    #[cfg(exact_actor_sockets)]
    fn fail(&mut self, id: u64, why: &str) {
        self.sockets.remove(&id);
        self.vm.hear_socket(id, SocketEvent::Failed(why.into()));
    }

    #[cfg(exact_actor_sockets)]
    /// Close the connections of the module that ends. Nobody hears how they end.
    fn leave(&mut self) -> BTreeMap<u64, Socket> {
        let left = std::mem::take(&mut self.sockets);
        if let Some(client) = &self.client {
            left.keys()
                .for_each(|&id| client.close(id, 1000, String::new()));
        }
        left
    }

    fn start(
        &mut self,
        call: Call<Capability>,
        batch: &mut Vec<Event>,
        #[cfg(not(exact_no_actor_modules))] activation: u64,
    ) {
        let (id, info) = (call.capability.ticket(), call.capability.info());
        self.vm.bind(ActorIdentity {
            session: info.session,
            account_partition_epoch: 0,
            bytecode_digest: self.digest,
            runtime_generation: info.generation,
        });
        let instance = self.vm.instance();
        #[cfg(not(exact_no_actor_modules))]
        {
            self.modules.check_realm(&self.vm, batch);
            self.activated = activation;
        }
        let started = self
            .vm
            .start_local_call(&instance, &self.app, &call.source, &call.args);
        match started {
            Ok(ticket) => drop(self.calls.insert(ticket.id, id)),
            Err(error) => {
                let failure = error.to_call_failure(&call.source);
                batch.push(Event::Answer(id, Reply::Called(Err(failure))));
            }
        }
    }

    /// Carry what the turn asked for, and post what it answered.
    fn settle(&mut self, mut batch: Vec<Event>) {
        if cfg!(exact_no_actor_modules) && self.vm.has_requests() {
            self.vm.retire();
        }
        #[cfg(exact_app_http)]
        let dispatched = {
            let instance = self.vm.instance();
            if instance != self.instance {
                Scope::cancel(self.scope.requests());
                self.instance = instance;
            }
            let mut result = Ok(());
            while let Some(fetch) = self.vm.take_fetch() {
                result = self.fetch(fetch);
                if result.is_err() {
                    Scope::cancel(self.scope.requests());
                    break;
                }
            }
            result
        };
        #[cfg(all(exact_app_http, exact_no_actor_modules))]
        if dispatched.is_err() {
            self.vm.retire();
        }
        #[cfg(not(any(exact_app_http, exact_no_actor_modules)))]
        let dispatched = Ok(());
        #[cfg(not(exact_no_actor_modules))]
        self.modules.finish_turn(
            &self.calls,
            &mut self.vm,
            std::mem::take(&mut self.activated),
            &mut batch,
            dispatched,
        );
        for (_, fault) in self.vm.take_diagnostics() {
            log(fault);
        }
        for (ticket, reply) in self.vm.take_replies() {
            if let Some(id) = self.calls.remove(&ticket.id) {
                batch.push(Event::Answer(id, reply));
            }
        }
        for (ticket, read) in self.vm.take_reads() {
            let Some(&id) = self.calls.get(&ticket.id) else {
                continue;
            };
            if matches!(read, ActorRead::End) {
                self.calls.remove(&ticket.id);
            }
            batch.push(Event::Read(id, ticket, read));
        }
        if !batch.is_empty() && self.answers.send(batch).is_ok() {
            self.posted.store(true, Ordering::Release);
            (self.wake)();
        }
        // After everything that can end the module, which closes its sockets.
        #[cfg(exact_actor_sockets)]
        {
            let scope = self.scope.clone();
            for (id, request) in self.vm.take_sockets() {
                scope.sends(|| self.ask(id, request));
            }
        }
    }

    #[cfg(exact_app_http)]
    fn fetch(&self, fetch: Fetch) -> std::io::Result<()> {
        let owner = self
            .scope
            .request()
            .ok_or(std::io::ErrorKind::Interrupted)?;
        let transport = Arc::new(self.http.owned_by(&owner));
        let jobs = self.jobs.clone();
        let send = move || {
            fetch.dispatch(transport, owner, |reply| {
                let _ = jobs.send(Job::Fetched(reply));
            })
        };
        let thread = Builder::new().name("exact-actor-http".into()).spawn(send);
        thread.map(drop)
    }
}

#[cfg(exact_actor_sockets)]
impl Work {
    fn ask(&mut self, id: u64, request: SocketRequest) {
        if let SocketRequest::Open { url, protocols } = request {
            if let Err(why) = self.open(id, url, protocols) {
                let failed = WsEvent::Failed(why.into());
                let _ = self.jobs.send(Job::Socket(id, failed));
            }
            return;
        }
        let Some(client) = self
            .client
            .as_ref()
            .filter(|_| self.sockets.contains_key(&id))
        else {
            return;
        };
        match request {
            SocketRequest::Send(message) => {
                // The report of a write names it by its length, which is what the module counts.
                let sequence = message.len() as u64 + 1;
                let (kind, payload) = match message {
                    SocketMessage::Text(text) => (WsMessageKind::Text, text.into_bytes()),
                    SocketMessage::Binary(bytes) => (WsMessageKind::Binary, bytes),
                };
                client.send(id, sequence, WsFrame { kind, payload });
            }
            SocketRequest::Close { code, reason } => client.close(id, code, reason),
            SocketRequest::Open { .. } => {}
        }
    }

    fn open(&mut self, id: u64, url: String, protocols: Vec<String>) -> Result<(), String> {
        let origin = exact_grants::origin_of(&url)?;
        let client = match &self.client {
            Some(client) => client.clone(),
            None => self.client.insert((self.dial)()?).clone(),
        };
        let (open, heard, pinged) = (false, Instant::now(), false);
        let socket = Socket {
            open,
            heard,
            pinged,
        };
        self.sockets.insert(id, socket);
        let jobs = self.jobs.clone();
        let request = SocketOpenRequest {
            url,
            origin,
            headers: Vec::new(),
            protocols,
        };
        let tell = move |event| drop(jobs.send(Job::Socket(id, event)));
        client.connect(id, request, Arc::new(tell));
        // At most one message waits, so that a server cannot fill the memory.
        client.read(id, 1);
        Ok(())
    }

    fn hear(&mut self, id: u64, event: WsEvent) {
        let (Some(client), Some(socket)) = (self.client.clone(), self.sockets.get_mut(&id)) else {
            // An open that failed has no client.
            if let WsEvent::Failed(failure) = event {
                self.fail(id, &failure.message);
            }
            return;
        };
        if !matches!(event, WsEvent::Sent { .. }) {
            (socket.heard, socket.pinged) = (Instant::now(), false);
        }
        match event {
            WsEvent::Opened(opened) => {
                socket.open = true;
                self.vm.hear_socket(id, SocketEvent::Open(opened.protocol));
            }
            WsEvent::Message(WsFrame { kind, payload }) => {
                let message = match kind {
                    _ if payload.len() > MESSAGE_LIMIT => {
                        client.close(id, 1009, String::new());
                        return self.fail(id, "A WebSocket message takes at most 1 MiB");
                    }
                    WsMessageKind::Text => {
                        // The client has checked the encoding.
                        let text = String::from_utf8_lossy(&payload).into_owned();
                        Some(SocketMessage::Text(text))
                    }
                    WsMessageKind::Binary => Some(SocketMessage::Binary(payload)),
                    WsMessageKind::Ping | WsMessageKind::Pong => None,
                };
                if let Some(message) = message {
                    self.vm.hear_socket(id, SocketEvent::Message(message));
                }
                client.read(id, 1);
            }
            // Only `read_batch` asks for these, and the actor reads one message at a time.
            WsEvent::Messages(_) | WsEvent::Packed(_) => {
                client.close(id, 1002, String::new());
                self.fail(id, "Unexpected batch of WebSocket messages");
            }
            // A write that failed ends the connection, which reports its own end.
            WsEvent::Sent { seq, .. } => {
                let bytes = seq.saturating_sub(1) as usize;
                self.vm.hear_socket(id, SocketEvent::Sent(bytes));
            }
            WsEvent::Closed { code, reason, .. } => {
                self.sockets.remove(&id);
                let reason = if code == 1006 { String::new() } else { reason };
                self.vm
                    .hear_socket(id, SocketEvent::Closed { code, reason });
            }
            WsEvent::Failed(failure) => self.fail(id, &failure.message),
        }
    }
}
