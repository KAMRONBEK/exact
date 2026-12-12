//! Stream resources and kept launch answers (LLP 1016.000 D1, #564): once
//! the host holds a resource's stream, its answers are kept only with `keep`,
//! and the entry kept for it before is forgotten once. Explicit `keep` and
//! ordinary store readers keep `origin/main`'s bytes and launch rules.

use super::*;
use crate::{Answer, Message, Outcome, Request, Response, Store, StoreWrite};
use exact_kernel::{Kernel, NodeType};
use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode, Plan, TypeKind, Value};

/// Fixed canonical `origin/main` kept-entry bytes (independent of this branch's
/// encoder): `Value::List([])` + `Value::str(...)`, plus optional `Value::str("keep")`.
const ORIGIN_SAVED: &[u8] = &[6, 0, 0, 0, 0, 2, 5, 0, 0, 0, b's', b'a', b'v', b'e', b'd'];
const ORIGIN_FRESH: &[u8] = &[6, 0, 0, 0, 0, 2, 5, 0, 0, 0, b'f', b'r', b'e', b's', b'h'];
const ORIGIN_READY: &[u8] = &[6, 0, 0, 0, 0, 2, 5, 0, 0, 0, b'r', b'e', b'a', b'd', b'y'];
const ORIGIN_KEEP_READY: &[u8] = &[
    6, 0, 0, 0, 0, 2, 5, 0, 0, 0, b'r', b'e', b'a', b'd', b'y', 2, 4, 0, 0, 0, b'k', b'e', b'e',
    b'p',
];
const ORIGIN_KEEP_SAVED: &[u8] = &[
    6, 0, 0, 0, 0, 2, 5, 0, 0, 0, b's', b'a', b'v', b'e', b'd', 2, 4, 0, 0, 0, b'k', b'e', b'e',
    b'p',
];

#[derive(Clone, Copy)]
enum Mode {
    /// Draws entropy and opens a WebSocket (`@exact/convex`'s `cx.live()`).
    EntropySocket,
    /// Turn 1 fetches an HTTP ticket (reading the store); turn 2 opens a WebSocket.
    TicketThenSocket,
    /// Starts two parallel HTTP requests; #1 opens a WebSocket in its reply while #2
    /// completes later with `"ready"` (Round 6 Finding 1).
    ParallelThenSocket,
    /// Always answers `Answer::Now(value)` after reading `token`.
    OneShot(&'static str),
    /// One-shot HTTP GET whose ask never reads the store (`row.reader == false`);
    /// its reply reads `token` (Round 6 Finding 4).
    ReplyStoreReader,
    /// Requests a socket until a later resource in settlement writes `mode`
    /// (`"offline"` -> sync `"offline"`, `"http"` -> non-stream HTTP).
    SocketUntilOffline,
}

#[derive(Clone, Copy)]
enum Setup {
    SetMode(&'static str),
    RecordLiveThenGoOffline,
}

struct StreamSource {
    ready: bool,
    mode: Mode,
    /// Extra requests handed out by `more_for` for parallel-ticket scenarios.
    more: Vec<Request>,
    /// When set, `answer` opens a socket if `args[0]` matches this string.
    stream_on_arg: Option<&'static str>,
    /// When set, `blocker` refuses the commit on this arg.
    refuse_on_arg: Option<&'static str>,
    setup: Option<Setup>,
    /// Value returned by `Answer::Now` when not streaming.
    now_value: &'static str,
    /// Number of continuation turns `parse` yields after `Outcome::Closed`.
    close_continuations: usize,
    close_step: usize,
    close_value: &'static str,
    resumed: usize,
}

impl Default for StreamSource {
    fn default() -> Self {
        Self {
            ready: false,
            mode: Mode::EntropySocket,
            more: Vec::new(),
            stream_on_arg: None,
            refuse_on_arg: None,
            setup: None,
            now_value: "fresh",
            close_continuations: 0,
            close_step: 0,
            close_value: "closed",
            resumed: 0,
        }
    }
}

impl DataSource for StreamSource {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        unreachable!("the fixture implements answer")
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if source == "blocker" {
            if args.first().and_then(|v| v.as_str()) == self.refuse_on_arg
                && self.refuse_on_arg.is_some()
            {
                return Err(DataError::Unavailable("blocked commit".into()));
            }
            return Ok(Answer::Now(Value::Bool(true)));
        }
        if source == "resume" {
            self.resumed += 1;
            return Ok(Answer::Now(Value::Bool(true)));
        }
        if source == "set_token" {
            store.set("token", "valid").unwrap();
            return Ok(Answer::Now(Value::Bool(true)));
        }
        if source == "gate_res" {
            return Ok(Answer::Now(Value::Bool(store.get("mode") != Some("close"))));
        }
        if source == "setup" {
            match self.setup {
                Some(Setup::SetMode(mode)) => store.set("mode", mode).unwrap(),
                Some(Setup::RecordLiveThenGoOffline) if store.get("mode").is_none() => {
                    store.set("token", args[0].as_str().unwrap()).unwrap();
                    store.set("mode", "offline").unwrap();
                }
                _ => {}
            }
            return Ok(Answer::Now(Value::Bool(true)));
        }
        assert!(self.ready, "deferred source must not run before readiness");
        if let Some(arg) = args.first().and_then(|v| v.as_str()) {
            if self.stream_on_arg == Some(arg) {
                let _ = store.get("token");
                return Ok(Answer::Later(Request::socket("wss://example.test/live")));
            }
        }
        Ok(match self.mode {
            Mode::EntropySocket => {
                store.observe_entropy();
                Answer::Later(Request::socket("wss://example.test/live"))
            }
            Mode::TicketThenSocket => {
                let _ = store.get("token");
                Answer::Later(Request::get("https://example.test/ticket"))
            }
            Mode::ParallelThenSocket => {
                let _ = store.get("token");
                self.more
                    .push(Request::get("https://example.test/sibling-ready"));
                Answer::Later(Request::get("https://example.test/ticket"))
            }
            Mode::OneShot(v) => {
                let _ = store.get("token");
                Answer::Now(Value::str(v))
            }
            Mode::ReplyStoreReader => Answer::Later(Request::get("https://example.test/me")),
            Mode::SocketUntilOffline => match store.get("mode") {
                Some("offline") => Answer::Now(Value::str("offline")),
                Some("http") => Answer::Later(Request::get("https://example.test/offline")),
                _ => Answer::Later(Request::socket("wss://example.test/live")),
            },
        })
    }

    fn more_for(&mut self, _: crate::Target) -> Vec<Request> {
        std::mem::take(&mut self.more)
    }

    fn parse(
        &mut self,
        store: &mut Store,
        _: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if matches!(self.mode, Mode::ReplyStoreReader) {
            return Ok(Answer::Now(Value::str(
                store.get("token").unwrap_or("signed-out"),
            )));
        }
        match outcome {
            Outcome::Response(r) if r.body == b"sibling-ready" => {
                Ok(Answer::Now(Value::str("ready")))
            }
            Outcome::Response(r) if r.body == b"offline-http" => {
                Ok(Answer::Now(Value::str("offline-http")))
            }
            Outcome::Response(r) if r.body == b"close-gate" => {
                store.set("mode", "close").unwrap();
                Ok(Answer::Later(Request::socket("wss://example.test/live")))
            }
            Outcome::Response(_) => Ok(Answer::Later(Request::socket("wss://example.test/live"))),
            Outcome::Message(m) => Ok(Answer::Now(Value::str(&m.data))),
            Outcome::Closed { .. } if self.close_continuations > 0 => {
                self.close_step = 1;
                Ok(Answer::Later(Request::continuation::<
                    crate::host_work::TestWork,
                >(1)))
            }
            Outcome::Storage(_) if self.close_step > 0 => {
                if self.close_step < self.close_continuations {
                    self.close_step += 1;
                    Ok(Answer::Later(Request::continuation::<
                        crate::host_work::TestWork,
                    >(self.close_step as u64)))
                } else {
                    self.close_step = 0;
                    Ok(Answer::Now(Value::str(self.close_value)))
                }
            }
            _ => Ok(Answer::Now(Value::str(self.now_value))),
        }
    }

    fn ready(&self) -> bool {
        self.ready
    }

    fn revision(&self) -> Option<&str> {
        Some("v1")
    }

    fn grants(&self) -> &str {
        "secret.keep token\nsecret.keep mode\nnet.fetch https://example.test\nnet.websocket wss://example.test"
    }
}

struct LivePlan {
    reader: bool,
    keep: bool,
    transient: bool,
    placeholder: Option<&'static str>,
    arg_init: Option<&'static str>,
    resume_task: bool,
    blocker: bool,
    setup_writer: bool,
    gate_from_mode: bool,
}

impl Default for LivePlan {
    fn default() -> Self {
        Self {
            reader: true,
            keep: false,
            transient: false,
            placeholder: Some("connecting"),
            arg_init: None,
            resume_task: false,
            blocker: false,
            setup_writer: false,
            gate_from_mode: false,
        }
    }
}

fn live_plan(spec: LivePlan) -> Plan {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let string = b.primitive(TypeKind::String);
    let boolean = b.primitive(TypeKind::Bool);
    let opt_bool = b.option(boolean);
    let mut args = Vec::new();
    let arg_slot = spec.arg_init.map(|init| {
        let c = b.constant(&Value::str(init));
        let slot = b.slot("key", string, c);
        let mut a = Asm::new();
        a.load_slot(slot);
        args.push(b.code(a));
        slot
    });
    let gate_res = spec.gate_from_mode.then(|| {
        let g = b.resource("gate_res", "gate_res", &[], boolean, None);
        b.set_resource_reader(g, true);
        g
    });
    let live = b.resource("live", "live", &args, string, None);
    b.set_resource_reader(live, spec.reader);
    if let Some(g) = gate_res {
        let mut a = Asm::new();
        a.load_resource(g);
        let code = b.code(a);
        b.set_resource_gate(live, code);
    }
    if spec.setup_writer {
        let mut a = Asm::new();
        a.load_resource(live);
        let arg = b.code(a);
        let s = b.resource("setup", "setup", &[arg], boolean, None);
        b.set_resource_reader(s, true);
    }
    if let Some(ph) = spec.placeholder {
        b.set_resource_placeholder_value(live, &Value::str(ph));
    }
    if spec.keep {
        b.set_resource_keep(live);
    }
    if spec.transient {
        b.set_resource_transient(live);
    }
    if let Some(slot) = arg_slot {
        if spec.blocker {
            let mut a = Asm::new();
            a.load_slot(slot);
            let b_arg = b.code(a);
            b.resource("blocker", "blocker", &[b_arg], boolean, None);
        }
        let mut body = Asm::new();
        body.load_param(0).store_slot(slot);
        let body = b.code(body);
        b.action("set_key", &[("value", string)], &[slot], body);
    }
    let mut refresh_body = Asm::new();
    refresh_body.refresh(live);
    let refresh_body = b.code(refresh_body);
    b.action("refresh_live", &[], &[], refresh_body);
    let none = b.constant(&Value::NONE);
    let tok_slot = b.slot("tok_sent", opt_bool, none);
    let tok_mut = b.mutation("tok_sent", tok_slot, boolean);
    let tok_src = b.str("set_token");
    let mut body = Asm::new();
    body.send(tok_mut, tok_src, 0);
    let body = b.code(body);
    b.action("sign_in", &[], &[tok_slot], body);
    if spec.resume_task {
        let asked_init = b.constant(&Value::Bool(false));
        let asked = b.slot("asked", boolean, asked_init);
        let res_slot = b.slot("resumed", opt_bool, none);
        let res_mut = b.mutation("resumed", res_slot, boolean);
        let res_src = b.str("resume");
        let mut body = Asm::new();
        body.bool(true).store_slot(asked).send(res_mut, res_src, 0);
        let body = b.code(body);
        let act = b.action("start_resume", &[], &[asked, res_slot], body);
        let timer = b.timer(1, act, true);
        let ready_str = b.str("ready");
        let mut gate = Asm::new();
        let nope = gate.label();
        let done = gate.label();
        gate.load_resource(live)
            .str(ready_str)
            .simple(Opcode::Eq)
            .jump_if_false(nope)
            .load_slot(asked)
            .simple(Opcode::Not)
            .jump(done)
            .place(nope)
            .bool(false)
            .place(done);
        let gate = b.code(gate);
        b.set_timer_gate(timer, Some(gate), None);
    }
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    b.finish().unwrap()
}

fn boot_stream(
    plan: Plan,
    source: StreamSource,
    snapshot: Vec<(String, Vec<u8>)>,
) -> Runner<StreamSource> {
    Runner::boot_stored(
        plan,
        source,
        Kernel::with_monospace(),
        snapshot,
        Default::default(),
        "/",
    )
    .unwrap()
}

fn activate(r: &mut Runner<StreamSource>) {
    r.data.ready = true;
    r.data_ready().unwrap();
}

fn one_shot(v: &'static str) -> StreamSource {
    StreamSource {
        mode: Mode::OneShot(v),
        ..Default::default()
    }
}

fn persist_writes(snapshot: &mut Vec<(String, Vec<u8>)>, writes: Vec<StoreWrite>) {
    for w in writes {
        snapshot.retain(|(k, _)| k != &w.name);
        if let Some(v) = w.value {
            snapshot.push((w.name, v));
        }
    }
}

fn ok_response(body: &[u8]) -> Outcome {
    Outcome::Response(Response {
        status: 200,
        body: body.to_vec(),
        headers: Vec::new(),
    })
}

fn msg(text: &str) -> Outcome {
    Outcome::Message(Message {
        data: text.into(),
        ..Message::default()
    })
}

fn closed() -> Outcome {
    Outcome::Closed {
        code: 1000,
        reason: String::new(),
        was_clean: true,
    }
}

fn kept_writes_of(writes: &[StoreWrite], key: &str) -> Vec<Option<Vec<u8>>> {
    writes
        .iter()
        .filter(|w| w.name == key)
        .map(|w| w.value.clone())
        .collect()
}

#[test]
fn unkept_stream_does_not_persist_and_convex_resume_waits_for_live_socket() {
    let key = kept::kept_name("live");
    let mut disk = Vec::new();

    // Launch 1: Convex `live` without `keep` or `transient` reaches `"ready"`.
    let mut launch1 = boot_stream(
        live_plan(LivePlan {
            resume_task: true,
            ..Default::default()
        }),
        StreamSource::default(),
        disk.clone(),
    );
    assert_eq!(launch1.resource("live"), Some(&Value::str("connecting")));
    launch1.data.ready = true;
    launch1.data_ready().unwrap();
    let reqs = launch1.take_requests();
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0].request.stream);
    launch1.fulfill(reqs[0].ticket, msg("ready")).unwrap();
    launch1.advance(10.).unwrap();
    assert_eq!(launch1.resource("live"), Some(&Value::str("ready")));
    assert_eq!(launch1.data.resumed, 1);
    let w1 = launch1.take_store_writes();
    let kept_writes = kept_writes_of(&w1, &key);
    persist_writes(&mut disk, w1);

    // Launch 2: relaunch with socket still connecting — shows `"connecting"` and
    // does not fire `resume` before the new socket answers `"ready"`.
    let mut launch2 = boot_stream(
        live_plan(LivePlan {
            resume_task: true,
            ..Default::default()
        }),
        StreamSource::default(),
        disk.clone(),
    );
    assert_eq!(launch2.resource("live"), Some(&Value::str("connecting")));
    assert!(kept_writes.is_empty());
    assert!(!launch2.resources[0].state.as_ref().unwrap().kept_seed);
    launch2.advance(10.).unwrap();
    assert_eq!(launch2.data.resumed, 0);
    launch2.data.ready = true;
    launch2.data_ready().unwrap();
    let reqs2 = launch2.take_requests();
    assert_eq!(reqs2.len(), 1);
    assert!(reqs2[0].request.stream);
    launch2.advance(20.).unwrap();
    assert_eq!(launch2.resource("live"), Some(&Value::str("connecting")));
    assert_eq!(launch2.data.resumed, 0);
    launch2.fulfill(reqs2[0].ticket, msg("ready")).unwrap();
    launch2.advance(30.).unwrap();
    assert_eq!(launch2.data.resumed, 1);
    assert!(kept_writes_of(&launch2.take_store_writes(), &key).is_empty());

    // `transient` on a stream stays legal and discards a pre-#564 entry at cold boot
    // before `advance(10.)` can fire `resume` ahead of `data_ready()`.
    let old_disk = vec![(key.clone(), ORIGIN_READY.to_vec())];
    let mut upgrade = boot_stream(
        live_plan(LivePlan {
            transient: true,
            resume_task: true,
            ..Default::default()
        }),
        StreamSource::default(),
        old_disk,
    );
    assert_eq!(upgrade.resource("live"), Some(&Value::str("connecting")));
    assert_eq!(
        kept_writes_of(&upgrade.take_store_writes(), &key),
        vec![None]
    );
    upgrade.advance(10.).unwrap();
    assert_eq!(upgrade.data.resumed, 0);
    upgrade.data.ready = true;
    upgrade.data_ready().unwrap();
    upgrade.advance(20.).unwrap();
    assert_eq!(upgrade.data.resumed, 0);
}

/// #564's two launches over the entry `origin/main` kept for the recipe's
/// unmarked `live`. The first launch on this runner shows it until the host
/// holds the stream, which forgets it; the second starts from the
/// placeholder and sends no `resume` before the new socket answers.
#[test]
fn an_older_builds_stream_entry_is_forgotten_at_the_first_handoff() {
    let key = kept::kept_name("live");
    let plan = || {
        live_plan(LivePlan {
            resume_task: true,
            ..Default::default()
        })
    };
    let mut disk = vec![(key.clone(), ORIGIN_READY.to_vec())];

    let mut first = boot_stream(plan(), StreamSource::default(), disk.clone());
    assert_eq!(first.resource("live"), Some(&Value::str("ready")));
    assert!(first.take_store_writes().is_empty());
    activate(&mut first);
    let stream = first.take_requests().remove(0);
    assert!(stream.request.stream);
    let writes = first.take_store_writes();
    assert_eq!(kept_writes_of(&writes, &key), vec![None]);
    persist_writes(&mut disk, writes);
    first.fulfill(stream.ticket, msg("ready")).unwrap();
    first.fulfill(stream.ticket, msg("closed")).unwrap();
    assert_eq!(first.resource("live"), Some(&Value::str("closed")));
    first.act("refresh_live", vec![]).unwrap();
    assert!(first.take_requests().remove(0).request.stream);
    assert!(kept_writes_of(&first.take_store_writes(), &key).is_empty());

    let mut second = boot_stream(plan(), StreamSource::default(), disk.clone());
    assert_eq!(second.resource("live"), Some(&Value::str("connecting")));
    second.advance(10.).unwrap();
    activate(&mut second);
    let stream = second.take_requests().remove(0);
    assert!(stream.request.stream);
    second.advance(20.).unwrap();
    assert_eq!(second.resource("live"), Some(&Value::str("connecting")));
    assert_eq!(second.data.resumed, 0);
    second.fulfill(stream.ticket, msg("ready")).unwrap();
    second.advance(30.).unwrap();
    assert_eq!(second.data.resumed, 1);
    assert!(kept_writes_of(&second.take_store_writes(), &key).is_empty());
}

/// A kept answer waiting for its identifying arguments is a stream's too
/// once the host holds that resource's stream: it never shows.
#[test]
fn a_waiting_entry_does_not_show_after_the_handoff() {
    let key = kept::kept_name("live");
    let plan = live_plan(LivePlan {
        arg_init: Some(""),
        ..Default::default()
    });
    let entry = kept::encode(&[Value::str("A")], &Value::str("ready"));
    let mut r = boot_stream(plan, StreamSource::default(), vec![(key.clone(), entry)]);
    assert_eq!(r.resource("live"), Some(&Value::str("connecting")));
    activate(&mut r);
    assert!(r.take_requests().remove(0).request.stream);
    assert_eq!(kept_writes_of(&r.take_store_writes(), &key), vec![None]);
    r.act("set_key", vec![Value::str("A")]).unwrap();
    assert_eq!(r.resource("live"), Some(&Value::str("connecting")));
}

#[test]
fn keep_stream_persists_seeds_reloads_and_preserves_full_byte_allowance() {
    let key = kept::kept_name("live");
    let keep_plan = || {
        live_plan(LivePlan {
            keep: true,
            ..Default::default()
        })
    };
    let mut disk = Vec::new();

    // Store-reading stream with `keep` writes exact `origin/main` marked bytes.
    let mut launch1 = boot_stream(keep_plan(), StreamSource::default(), disk.clone());
    activate(&mut launch1);
    let reqs = launch1.take_requests();
    assert!(reqs[0].request.stream);
    launch1.fulfill(reqs[0].ticket, msg("ready")).unwrap();
    let w1 = launch1.take_store_writes();
    assert_eq!(
        kept_writes_of(&w1, &key),
        vec![Some(ORIGIN_KEEP_READY.to_vec())]
    );
    persist_writes(&mut disk, w1);

    // Relaunch restores `"ready"` and survives an unchanged-plan reload before `data_ready()`.
    let launch2 = boot_stream(keep_plan(), StreamSource::default(), disk.clone());
    assert_eq!(launch2.resource("live"), Some(&Value::str("ready")));
    assert!(launch2.resources[0].state.as_ref().unwrap().kept_seed);
    let carried = launch2.carry();
    let mut reloaded = Runner::boot_carrying(
        keep_plan(),
        StreamSource::default(),
        Kernel::with_monospace(),
        &carried,
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(reloaded.resource("live"), Some(&Value::str("ready")));
    assert!(reloaded.resources[0].state.as_ref().unwrap().kept_seed);
    assert!(kept_writes_of(&reloaded.take_store_writes(), &key).is_empty());

    // Exact 262,130-byte ASCII allowance for `keep` stream (matches `origin/main`'s `"keep"` mark).
    let exact_edge = "x".repeat(256 * 1024 - 5 - 9);
    let over_edge = "x".repeat(256 * 1024 - 5 - 8);
    let mut edge_r = boot_stream(keep_plan(), StreamSource::default(), Vec::new());
    activate(&mut edge_r);
    let ereqs = edge_r.take_requests();
    edge_r.fulfill(ereqs[0].ticket, msg(&exact_edge)).unwrap();
    let stored = edge_r
        .store
        .kept(&key)
        .expect("262,130-byte keep stream fits");
    assert_eq!(stored.len(), kept::MAX_KEPT_BYTES);
    edge_r.fulfill(ereqs[0].ticket, msg(&over_edge)).unwrap();
    assert!(
        edge_r.store.kept(&key).is_none(),
        "262,131-byte keep stream must be discarded"
    );
}

#[test]
fn parallel_requests_close_continuations_and_later_sync_never_persist_after_stream() {
    let key = kept::kept_name("live");

    // 1. Round 6 Finding 1: two requests in one source call; #1 opens a WebSocket,
    // #2 completes later with `"ready"`. Neither may write to `Store::KEPT`.
    let mut disk = Vec::new();
    let mut par = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource {
            mode: Mode::ParallelThenSocket,
            ..Default::default()
        },
        disk.clone(),
    );
    par.data.ready = true;
    par.data_ready().unwrap();
    let reqs = par.take_requests();
    assert_eq!(reqs.len(), 2);
    let (t1, t2) = (reqs[0].ticket, reqs[1].ticket);
    par.fulfill(t1, ok_response(b"ticket")).unwrap();
    let ws = par.take_requests();
    assert_eq!(ws.len(), 1);
    assert!(ws[0].request.stream);
    par.fulfill(t2, ok_response(b"sibling-ready")).unwrap();
    assert_eq!(par.resource("live"), Some(&Value::str("ready")));
    let wp = par.take_store_writes();
    assert!(
        kept_writes_of(&wp, &key).is_empty(),
        "sibling ticket must not persist after another ticket of the resource opened a stream"
    );
    persist_writes(&mut disk, wp);
    let relaunch = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource::default(),
        disk,
    );
    assert_eq!(relaunch.resource("live"), Some(&Value::str("connecting")));

    // 2. Round 5 Finding 1: stream closes and its close handler yields two chained
    // continuations completing with `"closed"` — must not persist.
    let mut cont = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource {
            close_continuations: 2,
            close_value: "closed",
            ..Default::default()
        },
        Vec::new(),
    );
    cont.data.ready = true;
    cont.data_ready().unwrap();
    let ws = cont.take_requests();
    cont.fulfill(ws[0].ticket, msg("ready")).unwrap();
    cont.fulfill(ws[0].ticket, closed()).unwrap();
    let c1 = cont.take_requests();
    assert_eq!(c1.len(), 1);
    assert!(!c1[0].request.stream);
    cont.fulfill(c1[0].ticket, Outcome::Storage(Vec::new()))
        .unwrap();
    let c2 = cont.take_requests();
    assert_eq!(c2.len(), 1);
    assert!(!c2[0].request.stream);
    cont.fulfill(c2[0].ticket, Outcome::Storage(Vec::new()))
        .unwrap();
    assert_eq!(cont.resource("live"), Some(&Value::str("closed")));
    assert!(kept_writes_of(&cont.take_store_writes(), &key).is_empty());

    // 3. Subsequent `Answer::Now` after the stream opened in the same session still
    // passes through the one door and writes nothing without `keep`.
    cont.data.mode = Mode::OneShot("ready");
    cont.act("refresh_live", vec![]).unwrap();
    assert_eq!(cont.resource("live"), Some(&Value::str("ready")));
    assert!(kept_writes_of(&cont.take_store_writes(), &key).is_empty());
}

#[test]
fn refused_stream_commit_leaves_one_shot_answers_eligible() {
    let key = kept::kept_name("live");
    let seed = kept::encode(&[Value::str("A")], &Value::str("A1"));
    let mut disk = vec![(key.clone(), seed)];
    let mut r = boot_stream(
        live_plan(LivePlan {
            arg_init: Some("A"),
            blocker: true,
            ..Default::default()
        }),
        StreamSource {
            mode: Mode::OneShot("A1"),
            stream_on_arg: Some("S"),
            refuse_on_arg: Some("S"),
            ..Default::default()
        },
        disk.clone(),
    );
    r.data.ready = true;
    r.data_ready().unwrap();
    let _ = r.take_store_writes();

    // Switching to `"S"` attempts a stream, but `blocker("S")` refuses the commit.
    assert!(r.act("set_key", vec![Value::str("S")]).is_err());
    assert!(kept_writes_of(&r.take_store_writes(), &key).is_empty());

    // Subsequent one-shot store answer persists normally because no stream ever opened.
    r.data.mode = Mode::OneShot("A2");
    r.act("set_key", vec![Value::str("B")]).unwrap();
    let w = r.take_store_writes();
    assert_eq!(
        kept_writes_of(&w, &key),
        vec![Some(kept::encode(&[Value::str("B")], &Value::str("A2")))]
    );
    persist_writes(&mut disk, w);
    let launch2 = boot_stream(
        live_plan(LivePlan {
            arg_init: Some("B"),
            blocker: true,
            ..Default::default()
        }),
        StreamSource::default(),
        disk,
    );
    assert_eq!(launch2.resource("live"), Some(&Value::str("A2")));
}

#[test]
fn non_stream_sessions_match_origin_main_store_writes_and_deletions_in_order() {
    let key = kept::kept_name("live");

    // 1. Ordinary store reader: `origin/main` seed survives upgrade, fresh answer writes
    // exact `origin/main` bytes, 262,139-byte edge fits, 262,140-byte answer deletes.
    let mut ordinary = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource {
            mode: Mode::OneShot("fresh"),
            ..Default::default()
        },
        vec![(key.clone(), ORIGIN_SAVED.to_vec())],
    );
    assert_eq!(ordinary.resource("live"), Some(&Value::str("saved")));
    assert!(ordinary.take_store_writes().is_empty());
    ordinary.data.ready = true;
    ordinary.data_ready().unwrap();
    assert_eq!(
        ordinary.take_store_writes(),
        vec![StoreWrite {
            name: key.clone(),
            value: Some(ORIGIN_FRESH.to_vec()),
            durable: false,
        }]
    );
    let exact_edge = "a".repeat(256 * 1024 - 5);
    let over_edge = "a".repeat(256 * 1024 - 4);
    ordinary.keep_answer(0, &[], &Value::str(&exact_edge));
    let stored = ordinary.store.kept(&key).expect("exact 256 KiB value fits");
    assert_eq!(stored.len(), kept::MAX_KEPT_BYTES);
    let _ = ordinary.take_store_writes();
    ordinary.keep_answer(0, &[], &Value::str(&over_edge));
    assert_eq!(
        ordinary.take_store_writes(),
        vec![StoreWrite {
            name: key.clone(),
            value: None,
            durable: false,
        }]
    );

    // 2. Round 6 Finding 4: one-shot `keep` resource whose bake left `row.reader == false`
    // (reads store only in reply): cold boot forgets both read and unread entries as on `origin/main`.
    let non_reader_keep = || {
        live_plan(LivePlan {
            reader: false,
            keep: true,
            ..Default::default()
        })
    };
    let mut read_boot = boot_stream(
        non_reader_keep(),
        StreamSource {
            mode: Mode::ReplyStoreReader,
            ..Default::default()
        },
        vec![(key.clone(), ORIGIN_KEEP_SAVED.to_vec())],
    );
    assert_eq!(read_boot.resource("live"), Some(&Value::str("connecting")));
    assert_eq!(
        read_boot.take_store_writes(),
        vec![StoreWrite {
            name: key.clone(),
            value: None,
            durable: false,
        }]
    );
    let mut unread_boot = boot_stream(
        non_reader_keep(),
        StreamSource {
            mode: Mode::ReplyStoreReader,
            ..Default::default()
        },
        Vec::new(),
    );
    unread_boot.forget_unread_kept(std::slice::from_ref(&key));
    assert_eq!(
        unread_boot.take_store_writes(),
        vec![StoreWrite {
            name: key.clone(),
            value: None,
            durable: false,
        }]
    );

    // 3. Weatherlight's `"kept": true` module source (`@exact/purchases`, LLP 1133.015 D4)
    // keeps and seeds identically to `origin/main`.
    let purchases_plan = || {
        let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        let string = b.primitive(TypeKind::String);
        let source = b.source("listPurchases", &[], string);
        b.module(
            source,
            ("purchases", "purchases"),
            "listPurchases",
            false,
            true,
            "",
            "",
            "{\"kept\":true}",
        );
        b.resource("entitlement", "listPurchases", &[], string, None);
        b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
        b.finish().unwrap()
    };
    let entitlement_key = kept::kept_name("entitlement");
    let snap = vec![(
        entitlement_key.clone(),
        kept::encode(&[], &Value::str("plus")),
    )];
    let mut p = boot_stream(purchases_plan(), StreamSource::default(), snap.clone());
    assert_eq!(p.resource("entitlement"), Some(&Value::str("plus")));
    assert!(p.resources[0].state.as_ref().unwrap().kept_seed);
    assert!(p.take_store_writes().is_empty());
    assert_eq!(p.store.kept(&entitlement_key), Some(snap[0].1.as_slice()));

    // 4. Production `kept::obsolete` (not a test-only copy, Round 6 Finding 6) matches
    // `origin/main` on `transient` and reader rows.
    let mut plan = live_plan(LivePlan {
        transient: true,
        ..Default::default()
    });
    assert_eq!(kept::obsolete(&plan, [&key].into_iter()), vec![key.clone()]);
    plan.resources[0].transient = false;
    assert!(kept::obsolete(&plan, [&key].into_iter()).is_empty());
}

#[test]
fn discarded_stream_request_in_settlement_does_not_suppress_persistence() {
    let key = kept::kept_name("live");

    // 1. Round 7 Finding 1: Pass 1 requests a socket; later resource writes `mode=offline`;
    // Pass 2 answers `"offline"` synchronously and `take_requests()` is empty. Must persist.
    let offline_plan = || {
        live_plan(LivePlan {
            setup_writer: true,
            placeholder: Some("loading"),
            ..Default::default()
        })
    };
    let offline_src = |setup: &'static str| StreamSource {
        mode: Mode::SocketUntilOffline,
        setup: Some(Setup::SetMode(setup)),
        ..Default::default()
    };
    for seed in [None, Some(ORIGIN_SAVED)] {
        let mut disk: Vec<_> = seed
            .map(|b| (key.clone(), b.to_vec()))
            .into_iter()
            .collect();
        let mut r = boot_stream(offline_plan(), offline_src("offline"), disk.clone());
        let _ = r.take_store_writes();
        activate(&mut r);
        assert!(r.take_requests().is_empty());
        assert_eq!(r.resource("live"), Some(&Value::str("offline")));
        let writes = r.take_store_writes();
        assert_eq!(
            kept_writes_of(&writes, &key),
            vec![Some(kept::encode(&[], &Value::str("offline")))],
            "discarded socket request must neither delete nor suppress persisting offline"
        );
        persist_writes(&mut disk, writes);
        let relaunch = boot_stream(offline_plan(), StreamSource::default(), disk);
        assert_eq!(relaunch.resource("live"), Some(&Value::str("offline")));
    }

    // A superseding HTTP request leaves the kept answer visible until HTTP replies.
    let mut disk = vec![(key.clone(), ORIGIN_SAVED.to_vec())];
    let mut r = boot_stream(offline_plan(), offline_src("http"), disk.clone());
    let _ = r.take_store_writes();
    activate(&mut r);
    let reqs = r.take_requests();
    assert_eq!(reqs.len(), 1);
    assert!(!reqs[0].request.stream);
    assert_eq!(r.resource("live"), Some(&Value::str("saved")));
    assert!(kept_writes_of(&r.take_store_writes(), &key).is_empty());
    r.fulfill(reqs[0].ticket, ok_response(b"offline-http"))
        .unwrap();
    let writes = r.take_store_writes();
    assert_eq!(
        kept_writes_of(&writes, &key),
        vec![Some(kept::encode(&[], &Value::str("offline-http")))]
    );
    persist_writes(&mut disk, writes);
    let relaunch = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource::default(),
        disk,
    );
    assert_eq!(relaunch.resource("live"), Some(&Value::str("offline-http")));

    // 3. Pass 1 requests a socket; `setup` writes `mode=close`; Pass 2 closes `live`'s gate ->
    // keeps `"saved"` sleeping and emits no deletion.
    let gated_plan = live_plan(LivePlan {
        gate_from_mode: true,
        setup_writer: true,
        placeholder: Some("loading"),
        ..Default::default()
    });
    let mut r = boot_stream(
        gated_plan,
        offline_src("close"),
        vec![(key.clone(), ORIGIN_SAVED.to_vec())],
    );
    let _ = r.take_store_writes();
    activate(&mut r);
    assert!(r.take_requests().is_empty());
    assert_eq!(r.resource("live"), Some(&Value::str("saved")));
    assert!(kept_writes_of(&r.take_store_writes(), &key).is_empty());
}

/// Two windows of one app share the store. The first handoff in window A
/// forgets the entry once; window B's later one-shot answer, which A then
/// hears of, is not forgotten again, and A keeps none of its own.
#[test]
fn a_peer_windows_later_answer_is_not_forgotten_again() {
    let key = kept::kept_name("live");
    let mut disk = vec![(key.clone(), ORIGIN_SAVED.to_vec())];
    let mut a = boot_stream(
        live_plan(LivePlan::default()),
        StreamSource::default(),
        disk.clone(),
    );
    activate(&mut a);
    let stream = a.take_requests().remove(0);
    let writes = a.take_store_writes();
    assert_eq!(kept_writes_of(&writes, &key), vec![None]);
    persist_writes(&mut disk, writes);

    let mut b = boot_stream(
        live_plan(LivePlan::default()),
        one_shot("fresh"),
        disk.clone(),
    );
    activate(&mut b);
    let writes = b.take_store_writes();
    assert_eq!(
        kept_writes_of(&writes, &key),
        vec![Some(ORIGIN_FRESH.to_vec())]
    );
    persist_writes(&mut disk, writes);

    a.store_changed(disk.clone(), exact_plan::PersistScope::App, None)
        .unwrap();
    a.fulfill(stream.ticket, msg("ready")).unwrap();
    assert!(kept_writes_of(&a.take_store_writes(), &key).is_empty());
}

#[test]
fn another_source_cannot_observe_a_discarded_streams_placeholder() {
    let key = kept::kept_name("live");
    let plan = live_plan(LivePlan {
        setup_writer: true,
        ..Default::default()
    });
    let source = StreamSource {
        mode: Mode::SocketUntilOffline,
        setup: Some(Setup::RecordLiveThenGoOffline),
        ..Default::default()
    };
    let mut r = boot_stream(plan, source, vec![(key, ORIGIN_SAVED.to_vec())]);
    activate(&mut r);
    assert!(r.take_requests().is_empty());
    assert_eq!(r.store.get("token"), Some("saved"));
    assert_eq!(r.resource("live"), Some(&Value::str("offline")));
}

#[test]
fn a_reply_socket_retired_before_handoff_does_not_change_kept_answers() {
    let key = kept::kept_name("live");
    let snapshot = vec![(key.clone(), ORIGIN_SAVED.to_vec())];
    let plan = live_plan(LivePlan {
        gate_from_mode: true,
        ..Default::default()
    });
    let source = StreamSource {
        mode: Mode::TicketThenSocket,
        ..Default::default()
    };
    let mut r = boot_stream(plan, source, snapshot.clone());
    activate(&mut r);
    let http = r.take_requests().remove(0);
    r.fulfill(http.ticket, ok_response(b"close-gate")).unwrap();
    r.act("refresh_live", vec![]).unwrap();
    assert_eq!(r.resource("live"), Some(&Value::str("saved")));
    // A socket retired before the handoff has no ticket to land on.
    r.take_requests();
    assert!(!r.resources[0].streamed);
    assert!(kept_writes_of(&r.take_store_writes(), &key).is_empty());
    r.data.mode = Mode::OneShot("fresh");
    r.store_changed(
        [(String::from("mode"), b"open".to_vec())]
            .into_iter()
            .chain(snapshot)
            .collect(),
        exact_plan::PersistScope::App,
        None,
    )
    .unwrap();
    assert_eq!(r.resource("live"), Some(&Value::str("fresh")));
    assert_eq!(
        kept_writes_of(&r.take_store_writes(), &key),
        vec![Some(ORIGIN_FRESH.to_vec())]
    );
}
