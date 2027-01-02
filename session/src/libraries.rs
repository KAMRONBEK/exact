//! Runs compiled app code (`app.rs`, `app.c`, `app.swift`) in hostless `exact test` and `exact`
//! sessions through `exact_library_session::{Libraries, network::Network, sockets::SocketsBackend}`
//! backed by the test's world (LLP 1279.000 D6, step 5b). Optionally runs `app.ts` beside it,
//! including direct functions (`exact:app` and `exact:table`).

use crate::carried::{Hostless, Issued, ModuleNotice};
use crate::libraries_net::{
    HopKey, HttpInbox, PendingHop, TestClient, TestTransferBackend, TestWsHub,
};
use crate::libraries_services::TestServices;
use crate::scripts::{Door, Script, Scripts};
use crate::state::{ActorEpoch, Seen, State};
use crate::test_faults::Faults;
use contract_syntax::StreamEvent;
use exact_engine_api::{Call as EngineCall, CapabilityInfo, Kind, Reply, Ticket, Work};
use exact_engine_carrier::{Answered, Asked, Heard};
use exact_library_build::{build_host_libraries, Host, Language};
use exact_library_session::abi;
use exact_library_session::network::{MakeClient, Network};
use exact_library_session::sockets::SocketCloses;
use exact_library_session::{
    load_dynamic_entry_named, DynamicEntry, Libraries, StreamNotice, StreamSampleData,
};
use exact_service_http::{HopError, HopEvent, HopTimeout, NetErrorKind};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) enum StreamAction {
    Opened {
        lossless: bool,
    },
    Value {
        sequence: u64,
        bytes: Vec<u8>,
    },
    Table {
        sequence: u64,
        table: exact_engine_api::SharedBytes,
    },
    RawBytes {
        sequence: u64,
        bytes: exact_engine_api::SharedBytes,
    },
    Ended,
    Failed(exact_engine_api::CallFailure),
}

/// Built host libraries shared across tests in one `SuiteBuild`.
#[derive(Clone)]
pub(crate) struct BuiltLibrary {
    pub app_root: std::path::PathBuf,
    pub entries: Vec<DynamicEntry>,
    pub grants: String,
    pub sources: Vec<String>,
}

/// Builds (or reuses from the shared `exact check` work directory) the native shared libraries for
/// every compiled language in `app` on this machine and loads each language's entry point.
pub(crate) fn build_library(
    app: &Path,
    plan: &exact_plan::Plan,
    langs: &[Language],
    exported_sources: &[String],
) -> Result<BuiltLibrary, String> {
    for &lang in langs {
        lang.check_host(Host::Hostless)?;
    }
    let grants = if app.join("app.json").is_file() {
        let manifest = contract::Manifest::read(app)?;
        exact_library_build::grants(&manifest.json)?
    } else {
        String::new()
    };
    let plans = if langs.iter().any(|lang| lang.needs_plans()) {
        Some(contract::app_code_plans(app, Some(plan), None)?)
    } else {
        None
    };
    let sdk = contract::root::sdk_root();
    let root = if sdk.join("app-library/sdk/Cargo.toml").is_file() {
        sdk.canonicalize().unwrap_or_else(|_| sdk.to_path_buf())
    } else {
        contract::root::checkout()
    };
    let built = build_host_libraries(app, &root, plans.as_ref())?;
    let mut entries = Vec::with_capacity(built.len());
    for item in built {
        entries.push(load_dynamic_entry_named(
            &item.library,
            item.language.entry_symbol(),
        )?);
    }
    Ok(BuiltLibrary {
        app_root: app.to_path_buf(),
        entries,
        grants,
        sources: exported_sources.to_vec(),
    })
}

/// The verifier caches each answer by source, arguments and target. Give an uncached call
/// a fresh opening so a previous fork cannot affect it. As for app.ts, leave calls that
/// request external work or start streams pending.
pub(crate) fn verification_worker(
    built: BuiltLibrary,
    plan: &exact_plan::Plan,
) -> crate::ModuleWorker {
    use exact_library_session::{ClockSample, Request, ServiceOp, Services, Token};

    enum Notice {
        Ready,
        Withheld,
    }
    struct Offline(Sender<Notice>);

    impl Services for Offline {
        fn send(&mut self, _: Token, _: Request) {
            let _ = self.0.send(Notice::Withheld);
        }
        fn service(&mut self, _: ServiceOp) {
            let _ = self.0.send(Notice::Withheld);
        }
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<ClockSample> {
            None
        }
    }

    let plan = plan.clone();
    let expected = built.sources.join("\n");
    Box::new(move |issued, source, args| {
        let (tell, hear) = std::sync::mpsc::channel();
        let wake = tell.clone();
        let mut libraries = Libraries::new(move || {
            let _ = wake.send(Notice::Ready);
        });
        if let Err(why) =
            libraries.install_loaded_all(&built.entries, &built.grants, &expected, |_| {
                let tell = tell.clone();
                Ok((move |_| Offline(tell), ()))
            })
        {
            return Some(crate::carried::failed(&source, &why));
        }
        libraries.set_plan(&plan);
        let call = EngineCall {
            capability: issued.capability.ticket,
            target: issued.target,
            source,
            args,
        };
        let mut calls = vec![call];
        libraries.take(&mut calls, |ticket| *ticket);
        if !calls.is_empty() {
            return None;
        }
        while let Ok(Notice::Ready) = hear.recv_timeout(crate::test_driver::VERIFY_CALL_TIMEOUT) {
            if let Some((_, reply)) = libraries.answers().pop() {
                return Some(reply);
            }
            let mut stream = false;
            libraries.drain_streams(true, |_| stream = true);
            if stream {
                break;
            }
        }
        None
    })
}

/// Synthetic capability for session-owned (`EXACT_SESSION`) requests, which belong to no call.
/// Engine tickets start at 1, so ticket 0 never collides with an engine capability.
fn session_capability() -> CapabilityInfo {
    CapabilityInfo {
        session: 0,
        generation: 0,
        owner: 0,
        ticket: 0,
        kind: Kind::OneShot,
    }
}

#[derive(Clone)]
struct LibraryCall {
    reader: Option<crate::scripts::loops::Reader>,
    key: u64,
    issued: Issued,
}

struct HeldFetch {
    hop_key: HopKey,
    /// `None` for session-owned work (`EXACT_SESSION`); `Some(ticket)` for a call's request.
    ticket: Option<Ticket>,
    /// Test-clock deadline in milliseconds when `HopTimeout::LimitMs` was requested.
    deadline: Option<f64>,
    /// Streamed chunks armed by `answer fetch ... parts [...]`, if any.
    parts: Option<Vec<(u32, StreamEvent)>>,
}

/// How long an open stream sends nothing before a test no longer waits for it. A feed stays open
/// for as long as its screen, so waiting for its end would never settle; a value that a thread
/// sends later still lands, and one that follows a timer or a reply lands with it.
const QUIET_STREAM: Duration = Duration::from_millis(100);
/// The same before a stream's first value, for which its resource shows that it is pending.
const QUIET_BEFORE_FIRST: Duration = Duration::from_secs(2);

/// Hostless session carrier for compiled app code (alone or beside `app.ts`).
pub(crate) struct HostlessLibraries {
    held_fetches: BTreeMap<u64, HeldFetch>,
    /// When each open stream may stop holding up a test.
    stream_quiet: BTreeMap<Ticket, Instant>,
    /// When [`run`] last read `stream_quiet`.
    quiet_read: Instant,
    inbox: Arc<Mutex<HttpInbox>>,
    ws_hub: Arc<Mutex<TestWsHub>>,
    services: Arc<TestServices>,
    libraries: Libraries<LibraryCall>,
    scripts: Option<Scripts>,
    pub(crate) queries: Option<Box<Hostless>>,
    next_request: u64,
    epoch: ActorEpoch,
    now_ms: f64,
    cancelled: Vec<u64>,
    hear: ModuleNotice,
}

impl HostlessLibraries {
    pub fn open(
        built: &BuiltLibrary,
        plan: &exact_plan::Plan,
        faults: Option<&Faults>,
        script_bytes: Option<Vec<u8>>,
        actor: Vec<String>,
        make_script: impl FnOnce(Vec<u8>, Vec<exact_library_session::Library>) -> Result<Script, String>,
        hear: ModuleNotice,
        tell: Sender<crate::Msg>,
    ) -> Result<Self, String> {
        let inbox: Arc<Mutex<HttpInbox>> = Arc::default();
        let ws_hub: Arc<Mutex<TestWsHub>> = Arc::default();
        let wake_tell = tell;
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = wake_tell.send(crate::Msg::Carried);
        });
        let lib_wake = wake.clone();
        let mut libraries = Libraries::new(move || lib_wake());
        libraries.notify_on_idle();

        let services = Arc::new(TestServices::new(
            &built.app_root,
            plan,
            built.entries.clone(),
            built.grants.clone(),
            faults.cloned(),
            wake.clone(),
        )?);

        let expected = built.sources.join("\n");
        let make_client_for = |owner: usize| -> Arc<MakeClient> {
            let inbox = inbox.clone();
            let wake = wake.clone();
            Arc::new(move || {
                let client_id = inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .alloc_client_id();
                Ok(Arc::new(TestClient {
                    owner,
                    client_id,
                    inbox: inbox.clone(),
                    owned: Mutex::default(),
                    wake: wake.clone(),
                }))
            })
        };
        let transfers =
            TestTransferBackend::open(services.transfer_store_dir(), make_client_for(0));
        let file_root = Some(services.private_root());
        let services_c = services.clone();
        let ws_hub_c = ws_hub.clone();
        let mut next_owner = 0usize;
        libraries.install_loaded_all(&built.entries, &built.grants, &expected, |grants| {
            let owner = next_owner;
            next_owner += 1;
            let (make_net, closes) = Network::new_with_options(
                grants,
                make_client_for(owner),
                file_root.clone(),
                Some(transfers.clone()),
            )?;
            let services = services_c.clone();
            let ws_hub = ws_hub_c.clone();
            let ws_closes_slot: Arc<Mutex<Option<SocketCloses>>> = Arc::default();
            let ws_closes_keep = ws_closes_slot.clone();
            let make = move |replies: exact_library_session::Replies| {
                let net = make_net(replies.clone());
                let (bundle, ws_closes) = services
                    .wrap(owner, net, replies, ws_hub)
                    .expect("valid test service grants");
                *ws_closes_keep.lock().unwrap_or_else(|e| e.into_inner()) = Some(ws_closes);
                bundle
            };
            Ok((make, (closes, ws_closes_slot)))
        })?;
        libraries.set_plan(plan);

        let scripts = match script_bytes {
            Some(bytes) => {
                let direct = libraries.libraries();
                let script = make_script(bytes, direct)?;
                Some(Scripts::new(script, actor, hear.clone()))
            }
            None => None,
        };

        Ok(Self {
            held_fetches: BTreeMap::new(),
            stream_quiet: BTreeMap::new(),
            quiet_read: Instant::now(),
            inbox,
            ws_hub,
            services,
            libraries,
            scripts,
            queries: None,
            // Disjoint from `Scripts`'s 1.. request ids so both share `State::held_replies`.
            next_request: 1u64 << 32,
            epoch: ActorEpoch::default(),
            now_ms: 0.0,
            cancelled: Vec::new(),
            hear,
        })
    }

    pub fn shares_actor(&self, source: &String) -> bool {
        self.scripts.as_ref().is_some_and(|s| s.shares(source))
    }

    pub fn ask(&mut self, issued: Issued, asked: Asked) {
        if self.libraries.owner(&asked.source).is_some() {
            let call = EngineCall {
                capability: LibraryCall {
                    reader: None,
                    key: asked.key,
                    issued,
                },
                target: String::new(),
                source: asked.source,
                args: asked.args,
            };
            let mut batch = vec![call];
            self.libraries.take(&mut batch, |c| c.key);
            return;
        }
        if let Some(scripts) = &mut self.scripts {
            scripts.ask(issued, asked);
        } else if let Some(worker) = &mut self.queries {
            let cap = (asked.key, issued.capability.ticket);
            for ((key, _), reply) in worker.ask(asked.key, cap, issued, asked.source, asked.args) {
                (self.hear)(Heard::Answered(Answered { key, reply }));
            }
        } else {
            let reply = crate::carried::failed(
                &asked.source,
                "no compiled library or app.ts exports this source",
            );
            (self.hear)(Heard::Answered(Answered {
                key: asked.key,
                reply,
            }));
        }
    }

    fn pop_incoming(&self) -> Option<PendingHop> {
        self.inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .incoming
            .pop_front()
    }

    fn is_hop_live(&self, hop_key: HopKey) -> bool {
        self.inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_live(hop_key)
    }

    fn deliver_http(
        &self,
        hop_key: HopKey,
        reply: Reply,
        parts: Option<Vec<(u32, StreamEvent)>>,
        now_ms: f64,
    ) {
        let events = self
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .deliver_reply(hop_key, reply, parts, now_ms);
        for (cb, ev) in events {
            cb(ev);
        }
    }

    fn advance_streams(&self, now_ms: f64) -> bool {
        let events = self
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pump_streams(now_ms);
        let moved = !events.is_empty();
        for (cb, ev) in events {
            cb(ev);
        }
        moved
    }

    fn advance_sockets(&self, now_ms: f64, faults: Option<&Faults>) -> bool {
        let events = self
            .ws_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .advance(now_ms, faults);
        let moved = !events.is_empty();
        for (cb, ev) in events {
            cb(ev);
        }
        moved
    }

    fn reset(&mut self, why: &str) {
        self.held_fetches.clear();
        self.services.clear_timers();
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.ws_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.libraries.reset(why);
    }

    fn retain_fetches(&mut self, keep: impl Fn(Option<Ticket>) -> bool) {
        let mut stale = Vec::new();
        {
            let inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            self.held_fetches.retain(|_, held| {
                let alive = keep(held.ticket) && inbox.is_live(held.hop_key);
                if !alive {
                    stale.push(held.hop_key);
                }
                alive
            });
        }
        if !stale.is_empty() {
            let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            for hop_key in stale {
                let _ = inbox.take_live(hop_key);
            }
        }
    }

    fn expire_timeouts(&mut self, now_ms: f64) -> bool {
        let expired: Vec<u64> = self
            .held_fetches
            .iter()
            .filter_map(|(&id, held)| held.deadline.is_some_and(|due| due <= now_ms).then_some(id))
            .collect();
        let mut moved = false;
        for id in expired {
            if let Some(held) = self.held_fetches.remove(&id) {
                let cb = self
                    .inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take_live(held.hop_key);
                if let Some(on_event) = cb {
                    on_event(HopEvent::Failed(HopError::new(
                        NetErrorKind::Timeout,
                        "The request timed out.",
                    )));
                    moved = true;
                }
            }
        }
        moved
    }

    fn drain_requests(&mut self, door: &mut dyn Door, faults: Option<&Faults>) -> bool {
        let mut moved = false;
        while let Some(PendingHop {
            owner,
            hop_key,
            req,
            body_bytes,
        }) = self.pop_incoming()
        {
            if !self.is_hop_live(hop_key) {
                continue;
            }
            let (ticket, capability, target) = if req.tag == abi::SESSION {
                (None, session_capability(), String::new())
            } else {
                let Some(call) = self.libraries.cap_for_call(owner, req.tag).cloned() else {
                    let _ = self
                        .inbox
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take_live(hop_key);
                    continue;
                };
                let ticket = call.issued.capability.ticket;
                if !door.live(ticket) {
                    let _ = self
                        .inbox
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take_live(hop_key);
                    continue;
                }
                (Some(ticket), call.issued.capability, call.issued.target)
            };
            let deadline = match req.timeout {
                HopTimeout::LimitMs(ms) => Some(door.now_ms() + ms as f64),
                HopTimeout::Idle | HopTimeout::None => None,
            };
            let work: Seen = Work {
                capability,
                target,
                method: req.method.as_str().into(),
                url: req.url,
                headers: req.headers,
                body: body_bytes,
                forced: false,
                cacheable: false,
            };
            let parts = faults.and_then(|f| f.lock().fetch_parts(&work));
            self.next_request += 1;
            let id = self.next_request;
            moved = true;
            match door.request(work, id, faults) {
                Some(reply) => {
                    self.deliver_http(hop_key, reply, parts, door.now_ms());
                }
                None => {
                    self.held_fetches.insert(
                        id,
                        HeldFetch {
                            hop_key,
                            ticket,
                            deadline,
                            parts,
                        },
                    );
                }
            }
        }
        moved
    }

    fn drain_answers(&mut self, faults: Option<&Faults>, plan: &exact_plan::Plan) -> bool {
        let answers = self.libraries.answers();
        if answers.is_empty() {
            return false;
        }
        for (call, reply) in answers {
            if let Some(reader) = call.reader {
                let action = match reply {
                    Reply::Called(Err(error)) => StreamAction::Failed(error),
                    _ => StreamAction::Ended,
                };
                reader.send(action, plan);
                continue;
            }
            if let Some(faults) = faults {
                match &reply {
                    Reply::Called(result) => faults.lock().called(call.issued.target, result),
                    Reply::CalledTable(_) => {
                        faults.lock().called(call.issued.target, &Ok(Vec::new()));
                    }
                    _ => {}
                }
            }
            (self.hear)(Heard::Answered(Answered {
                key: call.key,
                reply,
            }));
        }
        true
    }

    fn parked_calls(&self) -> BTreeSet<Ticket> {
        let mut parked: BTreeSet<Ticket> = self
            .held_fetches
            .values()
            .filter_map(|held| held.ticket)
            .collect();
        for (owner, call_id) in self.services.timer_parked_call_ids() {
            if let Some(call) = self.libraries.cap_for_call(owner, call_id) {
                parked.insert(call.issued.capability.ticket);
            }
        }
        for (owner, call_id) in self
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .parked_call_ids(self.now_ms)
        {
            if let Some(call) = self.libraries.cap_for_call(owner, call_id) {
                parked.insert(call.issued.capability.ticket);
            }
        }
        // A socket opened by spawn belongs to the session. Its next frame
        // cannot settle a different call still waiting for a file or a reply.
        for (owner, call_id) in self
            .ws_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .parked_call_ids(self.now_ms)
        {
            if let Some(call) = self.libraries.cap_for_call(owner, call_id) {
                parked.insert(call.issued.capability.ticket);
            }
        }
        let quiet = (self.stream_quiet.iter()).filter(|(_, at)| **at <= self.quiet_read);
        parked.extend(quiet.map(|(ticket, _)| *ticket));
        parked
    }

    fn next_deadline(&self) -> Option<f64> {
        let fetch = self
            .held_fetches
            .values()
            .filter_map(|held| held.deadline)
            .reduce(f64::min);
        let stream = self
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_deadline_ms();
        let ws = self
            .ws_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_deadline_ms();
        let svc = self.services.next_deadline_ms();
        [fetch, stream, ws, svc]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// When the next open stream stops holding up a test.
    pub fn next_quiet(&self) -> Option<Instant> {
        let times = self.stream_quiet.values().copied();
        times.filter(|at| *at > self.quiet_read).min()
    }

    /// Whether any compiled turn, incoming hop/socket work, or unparked call is still actively
    /// running.
    pub fn busy(&self) -> bool {
        if self.libraries.is_busy() || self.queries.as_ref().is_some_and(|q| q.pending()) {
            return true;
        }
        if self
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .has_pending(self.now_ms)
        {
            return true;
        }
        if self
            .ws_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .has_pending(self.now_ms)
        {
            return true;
        }
        let parked = self.parked_calls();
        self.libraries
            .has_unparked(|call| parked.contains(&call.issued.capability.ticket))
    }
}

/// Drive compiled libraries (and optional coexisting `app.ts`), routing their HTTP & WebSocket
/// requests through the test world and closing libraries on reload, navigation reset, or account
/// change.
pub(crate) fn run<E: crate::Carries + crate::Resolved + crate::Provenance>(
    state: &mut State<E>,
    carried: &mut Option<Hostless>,
    faults: Option<&Faults>,
) -> bool {
    let Some(host) = carried.as_mut().and_then(Hostless::libraries) else {
        return false;
    };
    let mut moved = false;
    loop {
        let restarted = std::mem::take(&mut state.restarted);
        let epoch = state.epoch();
        if restarted {
            host.epoch = epoch;
            host.reset("the app reloaded");
        } else if epoch != host.epoch {
            host.epoch = epoch;
            host.reset("the account changed");
        }

        if let Some(worker) = &mut host.queries {
            worker.begin_pump(true);
            for ((key, _), reply) in worker.receive(Duration::ZERO, |(_, ticket)| {
                !restarted && state.live(*ticket)
            }) {
                (host.hear)(Heard::Answered(Answered { key, reply }));
                moved = true;
            }
            if worker.take_woken() {
                (host.hear)(Heard::Woke);
            }
            worker.arm(false);
        }
        host.now_ms = state.now_ms();
        host.libraries.retain(|call| {
            !restarted
                && state.live(call.issued.capability.ticket)
                && call.reader.as_ref().is_none_or(|r| r.live())
        });
        host.stream_quiet
            .retain(|ticket, _| !restarted && state.live(*ticket));
        host.retain_fetches(|ticket| !restarted && ticket.is_none_or(|t| state.live(t)));
        moved |= host.services.advance(host.now_ms);
        moved |= host.expire_timeouts(host.now_ms);
        moved |= host.advance_streams(host.now_ms);
        moved |= host.advance_sockets(host.now_ms, faults);
        moved |= host.drain_requests(state, faults);
        moved |= host.drain_answers(faults, state.engine.read_engine().plan());
        host.libraries.drain_streams(true, |notice| {
            let (cap, action) = match notice {
                StreamNotice::Opened { cap, lossless } => (cap, StreamAction::Opened { lossless }),
                StreamNotice::Sample {
                    cap,
                    sequence,
                    sample,
                } => {
                    let act = match sample {
                        StreamSampleData::Bytes(bytes) => StreamAction::Value { sequence, bytes },
                        StreamSampleData::Table(table) => StreamAction::Table { sequence, table },
                        StreamSampleData::RawBytes(bytes) => {
                            StreamAction::RawBytes { sequence, bytes }
                        }
                    };
                    (cap, act)
                }
                StreamNotice::Ended { ref cap } => (cap, StreamAction::Ended),
                StreamNotice::Failed { ref cap, failure } => (cap, StreamAction::Failed(failure)),
            };
            let ticket = cap.issued.capability.ticket;
            let quiet = match &action {
                StreamAction::Opened { .. } => Some(QUIET_BEFORE_FIRST),
                StreamAction::Ended | StreamAction::Failed(_) => None,
                _ => Some(QUIET_STREAM),
            };
            match quiet {
                Some(quiet) => host.stream_quiet.insert(ticket, Instant::now() + quiet),
                None => host.stream_quiet.remove(&ticket),
            };
            if let Some(reader) = &cap.reader {
                reader.send(action, state.engine.read_engine().plan());
                moved = true;
            } else {
                moved |= state.apply_compiled_stream(ticket, action);
            }
        });
        let refreshes = host.libraries.take_refreshes();
        if !refreshes.is_empty() {
            moved |= state.refresh_compiled_sources(&refreshes);
        }

        if let Some(scripts) = &mut host.scripts {
            scripts.end(|ticket| !restarted && state.live(ticket));
            scripts.advance(state, faults);
            scripts.open_streams(|issued, source, args, reader| {
                host.next_request += 1;
                let call = EngineCall {
                    capability: LibraryCall {
                        key: host.next_request,
                        issued,
                        reader: Some(reader),
                    },
                    target: String::new(),
                    source,
                    args,
                };
                host.libraries.take(&mut vec![call], |c| c.key);
                moved = true;
            });
        }

        let Some(ready) = state.next_released() else {
            break;
        };
        moved = true;
        match ready.request {
            Some(id) if host.held_fetches.contains_key(&id) => {
                if let Some(held) = host.held_fetches.remove(&id) {
                    host.deliver_http(held.hop_key, ready.reply, held.parts, host.now_ms);
                }
            }
            Some(id) if host.scripts.is_some() => {
                host.scripts
                    .as_mut()
                    .unwrap()
                    .answer(id, ready.reply, state, faults);
            }
            _ => state.land_released(ready, faults),
        }
    }

    host.quiet_read = Instant::now();
    let mut calls = host.parked_calls();
    let mut requests: BTreeSet<u64> = host.held_fetches.keys().copied().collect();
    let mut timer = host.next_deadline();
    if let Some(scripts) = &mut host.scripts {
        let (s_calls, s_reqs, s_timer) = scripts.wait_state();
        calls.extend(s_calls);
        requests.extend(s_reqs);
        timer = timer.into_iter().chain(s_timer).reduce(f64::min);
        host.cancelled.extend(scripts.take_cancelled());
    }
    state.wait_for_scripts(calls, requests, timer);
    let cancelled = std::mem::take(&mut host.cancelled);
    if let Some(carried) = carried {
        for key in cancelled {
            carried.cancel(key);
        }
    }
    moved
}

#[cfg(test)]
mod notes;
