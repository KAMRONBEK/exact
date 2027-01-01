//! The worker of one window's actor.
use super::{Actor, Event, Job, Keep, Linked, Network, Scope, Started};
use crate::answer::Mailbox;
use crate::app_files::AppFiles;
use crate::app_http::Sender;
use crate::event_streams::socket::{leave, Message, Request, Route, Socket, Told, Why};
#[cfg(feature = "services")]
use crate::providers::{Packages, FROM_ACTOR};
use exact_js_api::{ActorIdentity, EngineConfig, ExecutionMode};
use exact_js_ibex::actor::sockets::{SocketEvent, SocketMessage, SocketRequest, MESSAGE_LIMIT};
use exact_js_ibex::actor::{http::Fetch, ActorRead, ActorTicket};
#[cfg(feature = "services")]
use exact_js_ibex::{
    actor::{ActorInstance, ActorOperation},
    carrier::CLOSE,
};
use exact_js_ibex::{socket_grants, IbexActorRuntime, IbexAppCarrier};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::thread::Builder;
use std::time::Duration;

/// How long a server has to accept a WebSocket.
const CONNECT: Duration = Duration::from_secs(30);
/// Half of it passes in silence before a ping asks for a sign of life.
const IDLE: Duration = Duration::from_secs(120);

struct Work {
    app: IbexAppCarrier,
    vm: IbexActorRuntime,
    digest: [u8; 32],
    files: Arc<AppFiles>,
    /// What happens outside the worker comes back to it here.
    jobs: mpsc::Sender<Job>,
    scope: Arc<Scope>,
    answers: mpsc::Sender<Event>,
    mailbox: Arc<Mutex<Weak<Mailbox>>>,
    /// The engine's ticket for each call of the module.
    calls: BTreeMap<u64, (ActorTicket, u64)>,
    sockets: BTreeMap<u64, Socket>,
    route: Route,
    #[cfg(feature = "services")]
    packages: Option<Packages>,
    /// What the module asked of packages, by the number of each request.
    #[cfg(feature = "services")]
    asked: BTreeMap<u64, ActorOperation>,
    /// The instance of the module that asked.
    #[cfg(feature = "services")]
    asker: ActorInstance,
}

/// The realm's requests of packages belong to no call.
#[cfg(feature = "services")]
const REALM: u64 = 0;

impl<C> Actor<C> {
    pub(crate) fn open(
        plan: &Plan,
        module: &[u8],
        sources: Vec<String>,
        files: Arc<AppFiles>,
        keep: impl Keep,
        network: Network,
        linked: Linked,
    ) -> Result<Self, String> {
        let route = network.route(&socket_grants(module).map_err(|e| e.to_string())?)?;
        let (jobs, asked) = mpsc::channel();
        let (answers, events) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        #[cfg(feature = "services")]
        let gate = linked.clone();
        let scope = Arc::new(Scope {
            linked,
            ..Scope::default()
        });
        let mailbox = Arc::<Mutex<Weak<Mailbox>>>::default();
        let (plan, module) = (plan.clone(), module.to_owned());
        let work = (jobs.clone(), scope.clone(), mailbox.clone());
        let run = move || {
            let digest = Sha256::digest(&module).into();
            let open = || -> Result<_, String> {
                let app = IbexAppCarrier::from_plan(plan, module, EngineConfig::default())?;
                // Each request gets an owner of its own when it leaves.
                let app = app.with_http_transport(Arc::new(Sender {
                    owner: Weak::new(),
                    files: files.clone(),
                }))?;
                let app = keep(app)?;
                let (config, mode) = (EngineConfig::default(), ExecutionMode::StatefulActor);
                let vm = IbexActorRuntime::new(config, 0, mode, []).map_err(|e| e.to_string())?;
                Ok((app, vm))
            };
            let opened = open();
            let _ = ready.send(opened.as_ref().map(|_| ()).map_err(Clone::clone));
            let Ok((app, mut vm)) = opened else { return };
            vm.enable_http();
            let (jobs, scope, mailbox) = work;
            #[cfg(feature = "services")]
            let app = match &gate {
                Some(_) => app.with_local_arrays().with_local_streams(),
                None => app,
            };
            #[cfg(feature = "services")]
            let packages = gate.map(|gate| {
                let jobs = jobs.clone();
                let wake = Box::new(move || drop(jobs.send(Job::Replied)));
                Packages::new(gate, FROM_ACTOR, wake)
            });
            Work {
                app,
                #[cfg(feature = "services")]
                asker: vm.instance(),
                vm,
                digest,
                files,
                jobs,
                scope,
                answers,
                mailbox,
                calls: BTreeMap::new(),
                sockets: BTreeMap::new(),
                route,
                #[cfg(feature = "services")]
                packages,
                #[cfg(feature = "services")]
                asked: BTreeMap::new(),
            }
            .run(&asked);
        };
        let thread = Builder::new().name("exact-data-actor".into()).spawn(run);
        thread.map_err(|e| e.to_string())?;
        let started = started.recv();
        started.map_err(|_| "The dataActor worker stopped before startup")??;
        Ok(Self {
            sources: sources.into_iter().collect(),
            epoch: 0,
            scope,
            jobs,
            events,
            mailbox,
            pending: BTreeMap::new(),
        })
    }
}

impl Work {
    fn run(mut self, asked: &mpsc::Receiver<Job>) {
        loop {
            // A press reaches what a function asks for before it first waits.
            let mut activated = false;
            let wait = self.vm.next_timer_ms().filter(|_| !self.scope.over());
            let job = match wait.map(|ms| Duration::from_secs_f64(ms / 1000.)) {
                Some(wait) => match asked.recv_timeout(wait) {
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    job => job.ok(),
                },
                None => asked.recv().ok(),
            };
            match job {
                Some(Job::End(closing)) => {
                    leave(std::mem::take(&mut self.sockets).into_values().collect());
                    drop(closing);
                    break;
                }
                Some(Job::Reset(scope, answers)) => {
                    self.vm.retire();
                    self.calls.clear();
                    self.sockets.clear();
                    (self.scope, self.answers) = (scope, answers);
                }
                // The window has reset, so this belongs to the old client.
                _ if self.scope.over() => continue,
                None => drop(self.vm.run_timer()),
                Some(Job::Call(call)) => {
                    activated = call.activated;
                    self.start(call);
                }
                Some(Job::Pull(ticket, cancel)) => {
                    self.vm.resume_read(&ticket, cancel);
                    if cancel {
                        self.calls.remove(&ticket.id);
                    }
                }
                Some(Job::Socket(id, event)) => {
                    let read = matches!(event, SocketEvent::Message(_));
                    if matches!(event, SocketEvent::Closed { .. } | SocketEvent::Failed(_)) {
                        self.sockets.remove(&id);
                    }
                    self.vm.hear_socket(id, event);
                    // At most one message waits, so that a server cannot fill the memory.
                    if let Some(socket) = self.sockets.get(&id).filter(|_| read) {
                        socket.read();
                    }
                }
                Some(Job::Fetched(reply)) => self.vm.complete_fetch(reply),
                #[cfg(feature = "services")]
                Some(Job::Replied) => self.replied(),
            }
            self.settle(activated);
        }
        self.vm.begin_shutdown();
    }

    fn start(&mut self, call: Started) {
        self.vm.bind(ActorIdentity {
            session: call.session,
            account_partition_epoch: 0,
            bytecode_digest: self.digest,
            runtime_generation: call.generation,
        });
        let instance = self.vm.instance();
        let started = self
            .vm
            .start_local_call(&instance, &self.app, &call.source, &call.args);
        match started {
            Ok(ticket) => drop(self.calls.insert(ticket.id, (ticket, call.id))),
            Err(error) => {
                let failure = error.to_call_failure(&call.source);
                let reply = exact_engine_api::Reply::Called(Err(failure));
                let _ = self.answers.send(Event::Answer(call.id, reply));
                self.wake();
            }
        }
    }

    fn wake(&self) {
        let mailbox = self.mailbox.lock().unwrap().upgrade();
        if let Some(mailbox) = mailbox {
            mailbox.wake();
        }
    }

    /// Carry what the turn asked for, and post what it answered.
    fn settle(&mut self, activated: bool) {
        #[cfg(feature = "services")]
        self.ask(activated);
        #[cfg(not(feature = "services"))]
        let _ = activated;
        while let Some(fetch) = self.vm.take_fetch() {
            if self.fetch(fetch).is_none() {
                self.vm.retire();
            }
        }
        for (instance, error) in self.vm.take_diagnostics() {
            eprintln!("dataActor {:?}: {error}", instance.identity());
        }
        let mut posted = false;
        for (ticket, reply) in self.vm.take_replies() {
            if let Some((_, id)) = self.calls.remove(&ticket.id) {
                posted |= self.answers.send(Event::Answer(id, reply)).is_ok();
            }
        }
        for (ticket, read) in self.vm.take_reads() {
            let Some(id) = self.calls.get(&ticket.id).map(|(_, id)| *id) else {
                continue;
            };
            if matches!(read, ActorRead::End) {
                self.calls.remove(&ticket.id);
            }
            posted |= self.answers.send(Event::Read(id, ticket, read)).is_ok();
        }
        if posted {
            self.wake();
        }
        // After everything that can end the module, which closes its sockets.
        for (id, request) in self.vm.take_sockets() {
            self.socket(id, request);
        }
    }

    /// Send what the module asks of packages.
    #[cfg(feature = "services")]
    fn ask(&mut self, activated: bool) {
        let Some(packages) = &mut self.packages else {
            return;
        };
        // A new instance numbers its requests from one again, so nothing of the old one may wait.
        let instance = self.vm.instance();
        if self.asker != instance {
            self.asker = instance;
            self.asked.clear();
            packages.forget(REALM);
            self.scope.cancel_packages();
        }
        let mut requests = Vec::new();
        for (operation, request) in self.vm.take_requests() {
            if request.operation != CLOSE {
                self.asked.insert(request.id, operation);
            }
            requests.push(request);
        }
        if requests.is_empty() {
            return;
        }
        let window = self.mailbox.lock().unwrap().clone();
        let scope = &self.scope;
        packages.ask(REALM, requests, activated, &window, |package, send| {
            scope.ask(package, send)
        });
    }

    #[cfg(feature = "services")]
    fn replied(&mut self) {
        let Some(packages) = &mut self.packages else {
            return;
        };
        let replies = packages.replied();
        let mut under_way = self.scope.packages.lock().unwrap();
        under_way.retain(|&package| packages.awaits(package));
        drop(under_way);
        for reply in replies {
            if let Some(operation) = self.asked.remove(&reply.request) {
                self.vm.complete_reply(&operation, reply.result);
            }
        }
    }

    fn fetch(&self, fetch: Fetch) -> Option<()> {
        let owner = self.scope.request()?;
        let transport = Arc::new(Sender {
            owner: Arc::downgrade(&owner),
            files: self.files.clone(),
        });
        let jobs = self.jobs.clone();
        let send = move || {
            fetch.dispatch(transport, owner, |reply| {
                let _ = jobs.send(Job::Fetched(reply));
            })
        };
        let thread = Builder::new().name("exact-actor-http".into()).spawn(send);
        thread.ok().map(drop)
    }

    fn socket(&mut self, id: u64, request: SocketRequest) {
        match request {
            SocketRequest::Open { url, protocols } => {
                let jobs = self.jobs.clone();
                let tell = move |told| jobs.send(Job::Socket(id, heard(told))).ok();
                let protocols = (!protocols.is_empty()).then(|| protocols.join(", "));
                let headers = protocols.map(|names| ("Sec-WebSocket-Protocol".into(), names));
                let request = Request {
                    url,
                    route: self.route.clone(),
                    headers: headers.into_iter().collect(),
                    connect: CONNECT,
                    idle: IDLE,
                    wait: Duration::ZERO,
                    longest: MESSAGE_LIMIT,
                    binary: true,
                };
                match Socket::open(request, Arc::new(tell), |_| {}) {
                    Ok(socket) => drop(self.sockets.insert(id, socket)),
                    Err(error) => {
                        let failed = SocketEvent::Failed(error.to_string());
                        let _ = self.jobs.send(Job::Socket(id, failed));
                    }
                }
            }
            SocketRequest::Send(message) => {
                if let Some(socket) = self.sockets.get(&id) {
                    socket.send(match message {
                        SocketMessage::Text(text) => Message::Text(text),
                        SocketMessage::Binary(bytes) => Message::Binary(bytes),
                    });
                }
            }
            SocketRequest::Close { code, reason } => {
                if let Some(socket) = self.sockets.get(&id) {
                    socket.close(code, reason);
                }
            }
        }
    }
}

fn heard(told: Told) -> SocketEvent {
    match told {
        Told::Open(protocol) => SocketEvent::Open(protocol),
        Told::Message(Message::Text(text)) => SocketEvent::Message(SocketMessage::Text(text)),
        Told::Message(Message::Binary(b)) => SocketEvent::Message(SocketMessage::Binary(b)),
        // A write that failed ends the connection, which the reader reports.
        Told::Sent(_, bytes) => SocketEvent::Sent(bytes),
        Told::End(Why::Closed(code, reason)) => SocketEvent::Closed { code, reason },
        Told::End(Why::Idle) => SocketEvent::Failed("The server does not answer".into()),
        Told::End(Why::Failed(why)) => SocketEvent::Failed(why),
        Told::End(Why::Refused(_)) => {
            SocketEvent::Failed("A WebSocket message takes at most 1 MiB".into())
        }
    }
}
