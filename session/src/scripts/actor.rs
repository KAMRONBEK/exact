//! The session actor of `app.ts` (LLP 1192 D1) in a test. It keeps its module between calls, on
//! the thread that also runs the other functions, so one of those keeps it waiting as on a
//! device. A stream follows its reader. A one-shot request can outlive the call that made it.
use super::{
    open, thrown, Ask, Faults, HttpRequest, HttpTransport, Local, Reply, Step, Streams, Transport,
};
use exact_js_api::{EngineConfig, ExecutionMode};
use exact_js_ibex::actor::http::{Fetch, FetchReply};
use exact_js_ibex::actor::sockets::{SocketEvent, SocketRequest};
use exact_js_ibex::actor::{ActorRead, ActorTicket};
use exact_js_ibex::{actor::ActorOperation, IbexActorRuntime, IbexAppCarrier, LocalRequest};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, SyncSender};
use std::sync::Arc;

pub(super) enum Input {
    Call {
        key: u64,
        source: String,
        args: Vec<u8>,
    },
    Read(u64, ActorTicket),
    Cancel(ActorTicket),
    Fetched(FetchReply),
    /// Answer an operation of a module.
    Operation(ActorOperation, LocalRequest),
    Sample(
        ActorOperation,
        Result<Vec<u8>, exact_engine_api::CallFailure>,
    ),
    /// Run the first timer that is due.
    Timer,
    /// Hear what the server of a socket did.
    Socket(u64, SocketEvent),
    /// Forget the module, and fail the calls that wait.
    Reset,
}

/// What one input led to.
#[derive(Default)]
pub(super) struct Turn {
    /// The answers, by the keys of their calls.
    pub reads: Vec<(u64, ActorTicket, ActorRead)>,
    pub replies: Vec<(u64, Reply)>,
    /// The calls that ended in this turn, and what they threw. Their answers can come later.
    pub settled: Vec<(u64, Option<String>)>,
    pub fetches: Vec<Fetch>,
    /// What it asks of streams, and the calls that can have opened a new one.
    pub asks: Vec<(ActorOperation, Ask, Vec<u64>)>,
    pub operations: Vec<(ActorOperation, LocalRequest)>,
    pub sockets: Vec<(u64, SocketRequest)>,
    /// Errors that belong to no call.
    pub faults: Vec<String>,
    /// The test's time at which the next timer is due.
    pub timer: Option<f64>,
    /// The module is gone, and with it every request.
    pub ended: bool,
}

pub(super) struct Actor {
    vm: IbexActorRuntime,
    /// The key of each call that waits, by its ticket.
    calls: BTreeMap<u64, u64>,
}

impl Actor {
    pub fn new() -> Self {
        let config = EngineConfig::default();
        let vm = IbexActorRuntime::new(config, 0, ExecutionMode::StatefulActor, []);
        let mut vm = vm.expect("the default configuration opens");
        vm.enable_http();
        Self {
            vm,
            calls: BTreeMap::new(),
        }
    }

    pub fn run(
        &mut self,
        app: &IbexAppCarrier,
        (now_ms, input): (f64, Input),
        (streams, local): (&Streams, Option<&Local>),
    ) -> Turn {
        let mut turn = Turn::default();
        self.vm.drive_timers(now_ms);
        let instance = self.vm.instance();
        let waited = self.vm.replies().len();
        match input {
            Input::Call { key, source, args } => {
                match (self.vm).start_local_call(&instance, app, &source, &args) {
                    Ok(ticket) => drop(self.calls.insert(ticket.id, key)),
                    Err(fault) => {
                        let reply = Reply::Called(Err(fault.to_call_failure(&source)));
                        turn.settled.push((key, thrown(&reply).map(str::to_owned)));
                        turn.replies.push((key, reply));
                    }
                }
            }
            Input::Read(_, ticket) => self.vm.resume_read(&ticket, false),
            Input::Cancel(ticket) => {
                self.vm.resume_read(&ticket, true);
                self.calls.remove(&ticket.id);
            }
            Input::Fetched(reply) => self.vm.complete_fetch(reply),
            Input::Operation(operation, request) => {
                let answer = local.expect("the plan declares each operation")(request);
                self.vm.complete_reply(&operation, answer);
            }
            Input::Sample(op, reply) => self.vm.complete_reply(&op, reply),
            Input::Timer => drop(self.vm.run_timer()),
            Input::Socket(id, event) => drop(self.vm.hear_socket(id, event)),
            Input::Reset => self.vm.retire(),
        }
        turn.timer = self.vm.next_timer_ms().map(|wait| now_ms + wait);
        turn.sockets = self.vm.take_sockets();
        for (op, request) in self.vm.take_requests() {
            if let Some(ask) = Ask::from_request(&request, streams) {
                let calls = self.vm.stream_callers(&op).into_iter();
                let keys = calls.filter_map(|call| self.calls.get(&call.id).copied());
                let keys = keys.collect();
                turn.asks.push((op, ask, keys));
            } else {
                turn.operations.push((op, request));
            }
        }
        turn.fetches = std::iter::from_fn(|| self.vm.take_fetch()).collect();
        turn.ended = self.vm.instance() != instance;
        for (ticket, read) in self.vm.take_reads() {
            if let Some(&key) = self.calls.get(&ticket.id) {
                if matches!(read, ActorRead::End) {
                    self.calls.remove(&ticket.id);
                }
                turn.reads.push((key, ticket, read));
            }
        }
        let settled = self.vm.replies()[waited..].iter();
        let settled = settled.filter_map(|(ticket, reply)| {
            let key = *self.calls.get(&ticket.id)?;
            Some((key, thrown(reply).map(str::to_owned)))
        });
        turn.settled.extend(settled);
        let answered = self.vm.take_replies().into_iter();
        let answered = answered.filter_map(|(t, reply)| Some((self.calls.remove(&t.id)?, reply)));
        turn.replies.extend(answered);
        let faults = self.vm.take_diagnostics().into_iter();
        turn.faults = faults.map(|(_, fault)| fault.to_string()).collect();
        turn
    }
}

impl Drop for Actor {
    fn drop(&mut self) {
        self.vm.begin_shutdown();
    }
}

/// A request of the actor on its own thread, which follows redirects and checks grants.
pub(super) struct Exchange(Receiver<Step>);

impl Exchange {
    pub fn start(fetch: Fetch) -> Result<Self, String> {
        let (step, steps) = channel();
        let run = move || {
            let transport: Arc<dyn HttpTransport> = Arc::new(Transport(step.clone()));
            let _ = step.send(Step::Fetched(fetch.send(transport)));
        };
        std::thread::Builder::new()
            .name("exact-test-fetch".into())
            .spawn(run)
            .map_err(|why| format!("send a request of app.ts: {why}"))?;
        Ok(Self(steps))
    }

    /// The next request to answer, or what the actor gets.
    pub fn next(
        &self,
        faults: Option<&Faults>,
    ) -> Result<(HttpRequest, SyncSender<Reply>), Option<FetchReply>> {
        loop {
            match self.0.recv() {
                Ok(Step::Requested(request, reply)) => return Ok((request, reply)),
                Ok(Step::Fetched(reply)) => return Err(Some(reply)),
                Ok(Step::Opens(path, reply)) => open(&path, reply, faults),
                Ok(_) => {}
                Err(_) => return Err(None),
            }
        }
    }
}
