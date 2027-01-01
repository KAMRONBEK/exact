//! One retained TypeScript module on the Android session worker (LLP 1192 D1).
use crate::{core_engine::CoreEngine, Session};
use exact_core_engine::Capability;
use exact_engine_api::{Call, CallFailure, CallFailureKind, Engine, Reply, Verdict};
use exact_js_api::{ActorIdentity, EngineConfig, ExecutionMode};
use exact_js_ibex::{
    actor::{ActorRead, ActorTicket},
    IbexActorRuntime, IbexAppCarrier,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

type Wake = Arc<dyn Fn() + Send + Sync>;

#[cfg(exact_app_http)]
use crate::app_http::Sender;
#[cfg(exact_app_http)]
use exact_service_http::HttpCalls;

enum Job {
    #[cfg(exact_app_http)]
    Install(Sender<()>),
    #[cfg(exact_app_http)]
    Fetched(exact_js_ibex::actor::http::FetchReply),
    Reset(u64, mpsc::Sender<Vec<Event>>),
    Call(Call<Capability>),
    Pull(ActorTicket, bool),
}

enum Event {
    Answer(u64, Reply),
    Read(u64, ActorTicket, ActorRead),
}

struct Pending {
    cap: Capability,
    reader: Option<ActorTicket>,
    sequence: u64,
}

struct Worker {
    epoch: u64,
    jobs: Arc<mpsc::Sender<Job>>,
    #[cfg(exact_app_http)]
    requests: Arc<Requests>,
    events: mpsc::Receiver<Vec<Event>>,
    pending: BTreeMap<u64, Pending>,
    current: Arc<AtomicU64>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.current.fetch_add(1, Ordering::Release);
        #[cfg(exact_app_http)]
        self.requests.cancel();
    }
}

#[cfg(exact_app_http)]
#[derive(Default)]
struct Requests(std::sync::Mutex<Vec<std::sync::Weak<HttpCalls<()>>>>);

#[cfg(exact_app_http)]
impl Requests {
    fn cancel(&self) {
        for request in self.0.lock().unwrap().drain(..).filter_map(|r| r.upgrade()) {
            request.retain(|_| false);
        }
    }

    fn dispatch(
        &self,
        fetch: exact_js_ibex::actor::http::Fetch,
        sender: &Sender<()>,
        post: std::sync::Weak<mpsc::Sender<Job>>,
        active: &AtomicU64,
        epoch: u64,
    ) -> std::io::Result<()> {
        // A single fetch can serve several callers. Only retiring the realm cancels it.
        let owner = Arc::new(HttpCalls::default());
        owner.issue(0, ());
        {
            let mut live = self.0.lock().unwrap();
            if active.load(Ordering::Acquire) != epoch {
                return Ok(());
            }
            live.retain(|r| r.strong_count() != 0);
            live.push(Arc::downgrade(&owner));
        }
        let transport = Arc::new(sender.owned_by(&owner));
        std::thread::Builder::new()
            .name("exact-actor-http".into())
            .spawn(move || {
                fetch.dispatch(transport, owner, |reply| {
                    if let Some(jobs) = post.upgrade() {
                        let _ = jobs.send(Job::Fetched(reply));
                    }
                });
            })?;
        Ok(())
    }
}

pub(crate) struct Actor {
    #[cfg(exact_app_http)]
    sender: Option<Sender<()>>,
    sources: Vec<String>,
    wake: Wake,
    worker: Option<Worker>,
}

fn failed(message: &str) -> Reply {
    Reply::Called(Err(CallFailure::with_source_code(
        CallFailureKind::Unavailable,
        message,
        None,
    )))
}

impl Actor {
    pub fn new((sources, wake): (Vec<String>, Wake)) -> Box<Self> {
        Box::new(Self {
            sources,
            wake,
            worker: None,
            #[cfg(exact_app_http)]
            sender: None,
        })
    }

    #[cfg(exact_app_http)]
    pub fn install_http(&mut self, sender: Sender<()>) {
        if let Some(worker) = &self.worker {
            let _ = worker.jobs.send(Job::Install(sender.clone()));
        }
        self.sender = Some(sender);
    }

    pub fn owns(&self, name: &str) -> bool {
        self.sources.iter().any(|s| s == name)
    }

    pub fn issue(
        &mut self,
        engine: &mut CoreEngine,
        app: &IbexAppCarrier,
        call: Call<Capability>,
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
            match Worker::open(engine.navigation_epoch(), app, self.wake.clone()) {
                Ok(worker) => {
                    #[cfg(exact_app_http)]
                    if let Some(sender) = &self.sender {
                        let _ = worker.jobs.send(Job::Install(sender.clone()));
                    }
                    self.worker = Some(worker);
                }
                Err(error) => {
                    engine.deliver(&call.capability, failed(&error.to_string()));
                    return true;
                }
            }
        }
        let worker = self.worker.as_mut().unwrap();
        let cap = call.capability.clone();
        if worker.jobs.send(Job::Call(call)).is_err() {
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

    fn close(&mut self, engine: &mut CoreEngine) {
        if let Some(mut worker) = self.worker.take() {
            for pending in std::mem::take(&mut worker.pending).into_values() {
                engine.deliver(&pending.cap, failed("dataActor worker closed"));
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
        worker.current.store(worker.epoch, Ordering::Release);
        #[cfg(exact_app_http)]
        worker.requests.cancel();
        let (tx, rx) = mpsc::channel();
        worker.events = rx;
        let pending = std::mem::take(&mut worker.pending);
        if worker.jobs.send(Job::Reset(worker.epoch, tx)).is_err() {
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
        if disconnected {
            self.close(engine);
        }
        disconnected
    }

    pub fn drain(&mut self, engine: &mut CoreEngine) -> bool {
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
    vm.take_requests();
    vm.take_sockets();
}

impl Worker {
    fn open(epoch: u64, app: &IbexAppCarrier, wake: Wake) -> std::io::Result<Self> {
        let (jobs, rx) = mpsc::channel();
        let jobs = Arc::new(jobs);
        #[cfg(exact_app_http)]
        let requests = Arc::new(Requests::default());
        #[cfg(exact_app_http)]
        let (owners, resume) = (requests.clone(), Arc::downgrade(&jobs));
        let (tx, events) = mpsc::channel();
        let plan = app.plan().clone();
        let code = app.bytecode().to_vec();
        let current = Arc::new(AtomicU64::new(epoch));
        let active = current.clone();
        std::thread::Builder::new()
            .name("exact-data-actor".into())
            .spawn(move || {
                let digest = Sha256::digest(&code).into();
                let app = IbexAppCarrier::from_plan(plan, code, EngineConfig::default())
                    .map(IbexAppCarrier::with_local_arrays);
                #[cfg(exact_app_http)]
                let app = app
                    .and_then(|app| app.with_http_transport(Arc::new(crate::app_http::NoRequests)));
                let vm = IbexActorRuntime::new(
                    EngineConfig::default(),
                    epoch,
                    ExecutionMode::StatefulActor,
                    [],
                );
                let (Ok(app), Ok(mut vm)) = (app, vm) else {
                    drop(tx);
                    wake();
                    return;
                };
                #[cfg(exact_app_http)]
                vm.enable_http();
                #[cfg(exact_app_http)]
                let mut sender = None;
                let mut calls = BTreeMap::new();
                let mut epoch = epoch;
                let mut tx = tx;
                loop {
                    let job = match vm.next_timer_ms() {
                        Some(ms) if active.load(Ordering::Acquire) == epoch => {
                            match rx.recv_timeout(Duration::from_secs_f64(ms / 1000.)) {
                                Ok(job) => Some(job),
                                Err(mpsc::RecvTimeoutError::Timeout) => None,
                                Err(_) => break,
                            }
                        }
                        _ => match rx.recv() {
                            Ok(job) => Some(job),
                            Err(_) => break,
                        },
                    };
                    #[cfg(exact_app_http)]
                    let instance = vm.instance();
                    let mut batch = Vec::new();
                    match job {
                        Some(Job::Reset(next, events)) => {
                            retire(&mut vm);
                            calls.clear();
                            epoch = next;
                            tx = events;
                            continue;
                        }
                        #[cfg(exact_app_http)]
                        Some(Job::Install(client)) => {
                            sender = Some(client);
                            if active.load(Ordering::Acquire) != epoch {
                                continue;
                            }
                        }
                        _ if active.load(Ordering::Acquire) != epoch => continue,
                        #[cfg(exact_app_http)]
                        Some(Job::Fetched(reply)) => vm.complete_fetch(reply),
                        Some(Job::Call(call)) => {
                            let info = call.capability.info();
                            vm.bind(ActorIdentity {
                                session: info.session,
                                account_partition_epoch: epoch,
                                bytecode_digest: digest,
                                runtime_generation: info.generation,
                            });
                            match vm.start_local_call(
                                &vm.instance(),
                                &app,
                                &call.source,
                                &call.args,
                            ) {
                                Ok(ticket) => {
                                    calls.insert(ticket.id, call.capability.ticket());
                                }
                                Err(e) => batch.push(Event::Answer(
                                    call.capability.ticket(),
                                    Reply::Called(Err(e.to_call_failure(&call.source))),
                                )),
                            }
                        }
                        Some(Job::Pull(ticket, cancel)) => {
                            vm.resume_read(&ticket, cancel);
                            if cancel {
                                calls.remove(&ticket.id);
                            }
                        }
                        None => {
                            vm.run_timer();
                        }
                    }
                    if !vm.take_requests().is_empty() || !vm.take_sockets().is_empty() {
                        vm.retire();
                    }
                    #[cfg(exact_app_http)]
                    if instance != vm.instance() {
                        owners.cancel();
                    }
                    #[cfg(exact_app_http)]
                    if let Some(sender) = &sender {
                        while let Some(fetch) = vm.take_fetch() {
                            if owners
                                .dispatch(fetch, sender, resume.clone(), &active, epoch)
                                .is_err()
                            {
                                vm.retire();
                                owners.cancel();
                                break;
                            }
                        }
                    }
                    for (_, fault) in vm.take_diagnostics() {
                        eprintln!("dataActor: {fault}");
                    }
                    for (ticket, reply) in vm.take_replies() {
                        if let Some(id) = calls.remove(&ticket.id) {
                            batch.push(Event::Answer(id, reply));
                        }
                    }
                    for (ticket, read) in vm.take_reads() {
                        if let Some(&id) = calls.get(&ticket.id) {
                            if matches!(read, ActorRead::End) {
                                calls.remove(&ticket.id);
                            }
                            batch.push(Event::Read(id, ticket, read));
                        }
                    }
                    if !batch.is_empty() && tx.send(batch).is_ok() {
                        wake();
                    }
                }
                vm.begin_shutdown();
            })?;
        Ok(Self {
            epoch,
            jobs,
            #[cfg(exact_app_http)]
            requests,
            events,
            pending: BTreeMap::new(),
            current,
        })
    }
}

#[cfg(test)]
#[test]
fn rejected_value_cancels_once_and_reset_forgets_a_closed_worker() {
    intercept(false);
}

#[cfg(test)]
#[test]
fn failed_pull_closes_the_worker() {
    intercept(true);
}

#[cfg(test)]
fn reader_fixture() -> (exact_plan::Plan, Vec<u8>) {
    let plan = contract::compile(
        r#"
component App:
  resource line = notes() as shape string else empty()
  view:
    text line
"#,
    )
    .unwrap();
    let code = exact_js_ibex_compile::compile_module(
        "app.ts",
        r#"
export function notes() {
  return {
    next() { return {value: "row"}; },
    return() { throw Error("cleanup"); }
  };
}
"#,
    )
    .unwrap();
    (plan, code.bytes)
}

#[cfg(test)]
fn intercept(disconnect: bool) {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let (plan, code) = reader_fixture();
    let mut session = Session::boot_with_inputs(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        crate::FixedMeasure,
        crate::BootInputs {
            ibc: Some(code),
            data_actor: Some((vec!["notes".into()], Arc::new(|| {}))),
            ..Default::default()
        },
    )
    .unwrap();
    let actor = session.data_actor.as_mut().unwrap();
    let worker = actor.worker.as_mut().unwrap();
    let mut batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    let Event::Read(id, ticket, ActorRead::Open) = batch.pop().unwrap() else {
        panic!("expected an iterator");
    };
    // Intercept the pulls and supply a malformed sample after the open.
    let (jobs, pulls) = mpsc::channel();
    worker.jobs = Arc::new(jobs);
    let (tx, events) = mpsc::channel();
    worker.events = events;
    tx.send(vec![Event::Read(id, ticket.clone(), ActorRead::Open)])
        .unwrap();
    if disconnect {
        drop(pulls);
        actor.drain(&mut session.engine);
        assert!(actor.worker.is_none());
        return;
    }
    actor.drain(&mut session.engine);
    assert!(matches!(pulls.try_recv(), Ok(Job::Pull(_, false))));
    tx.send(vec![Event::Read(id, ticket, ActorRead::Value(vec![]))])
        .unwrap();
    actor.drain(&mut session.engine);
    assert!(matches!(pulls.try_recv(), Ok(Job::Pull(_, true))));
    actor.drain(&mut session.engine);
    assert!(pulls.try_recv().is_err());

    drop(pulls);
    actor.worker.as_mut().unwrap().epoch ^= 1;
    assert!(actor.reset(&mut session.engine));
    assert!(actor.worker.is_none());
}

#[cfg(test)]
#[test]
fn reset_drains_reader_cleanup_faults() {
    let (plan, code) = reader_fixture();
    let app = IbexAppCarrier::from_plan(plan, code, EngineConfig::default()).unwrap();
    let mut vm =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let args = exact_plan::Value::list(vec![]).to_bytes();
    vm.start_local_call(&vm.instance(), &app, "notes", &args)
        .unwrap();
    assert!(matches!(vm.take_reads().as_slice(), [(_, ActorRead::Open)]));
    assert!(vm.take_diagnostics().is_empty());
    retire(&mut vm);
    assert!(vm.take_requests().is_empty());
    assert!(vm.take_sockets().is_empty());
    assert!(vm.take_diagnostics().is_empty());
}
