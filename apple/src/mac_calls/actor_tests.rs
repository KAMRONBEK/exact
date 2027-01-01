use super::*;
use crate::CoreEngine;
use exact_engine_api::{Calls, Platform};
use exact_js_ibex_compile::compile_module;
use exact_plan::{builder::PlanBuilder, TypeKind, Value};
use exact_scene::Metrics;

struct Fixed;
impl Platform for Fixed {
    fn measure(&self, _: &str, size: f32, _: f32) -> Metrics {
        Metrics {
            width: size,
            height: size,
            baseline: size,
        }
    }
}

const SOURCE: &str = r#"
let n = 0, shared;
const pending = new Map();
export function count(input) {
  if (input === "join") return shared;
  if (input === "spin") while (true) {}
  if (input === "wait") {
    const id = __exact_turn_host("local/probe#wait", "{}");
    const before = ++n;
    return shared = new Promise(resolve => pending.set(id, value => resolve(before + value)));
  }
  return ++n;
}
export function __exactLocalPump() {
  const text = __exact_turn_host("poll", "");
  if (!text) return false;
  const [id, value] = text.split(":");
  pending.get(id)(Number(value));
  pending.delete(id);
  return true;
}
export function plain() { return ++n; }
"#;

struct Host {
    engine: CoreEngine,
    jobs: modules::Jobs,
    runtime: Runtime,
    batch: Batch,
    scope: actor::Scope,
    requests: mpsc::Receiver<modules::Dispatch>,
}

fn plan() -> Vec<u8> {
    probed(
        r#"
routes nav:
  home "/"
component App:
  resource a = count("next") as shape number else empty()
  resource b = plain() as shape number else empty()
  view:
    text `${a} ${b}`
"#,
    )
}

/// The plan of `source` with the operation `wait` of `local/probe`.
fn probed(source: &str) -> Vec<u8> {
    let mut plan = PlanBuilder::from_plan(contract::compile(source).unwrap());
    let number = plan.primitive(TypeKind::Number);
    let wait = plan.source("wait", &[], number);
    plan.module(
        wait,
        ("probe", "local/probe"),
        "wait",
        true,
        false,
        "",
        "",
        "",
    );
    plan.finish().unwrap().encode()
}

fn host(session: u64, source: &str) -> Host {
    host_sharing(session, source, "count")
}

fn host_sharing(session: u64, source: &str, sources: &'static str) -> Host {
    let plan = plan();
    let code = compile_module("app.ts", source).unwrap().bytes;
    let mut engine =
        crate::core_engine(&plan, session, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
    engine.open("/").unwrap();
    let batch = engine.take_calls();
    assert_eq!(batch.len(), 2);
    let scope = actor::Scope::default();
    let actor = actor::Actor::new(
        actor::Sources::new(sources),
        scope.clone(),
        &code,
        mpsc::channel().0,
    )
    .unwrap();
    assert_eq!(actor.vm.live_vm_count(), 0);
    let runtime = Runtime {
        http: Default::default(),
        ibex: exact_js_ibex::IbexAppCarrier::from_bytes(
            &plan,
            code,
            exact_js_api::EngineConfig {
                runaway_timeout_ms: 150,
                ..Default::default()
            },
        ),
    };
    let (tx, requests) = mpsc::channel();
    Host {
        engine,
        jobs: modules::Jobs::new(tx, actor),
        runtime,
        batch,
        scope,
        requests,
    }
}

fn value(n: f64) -> Reply {
    Reply::Called(Ok(Value::Number(n).to_bytes()))
}

fn signal() -> (Wake, mpsc::Receiver<bool>) {
    type Signal = mpsc::Sender<bool>;
    unsafe extern "C" fn notify(ctx: *mut c_void, refused: bool) {
        let _ = (&*ctx.cast::<Signal>()).send(refused);
    }
    unsafe extern "C" fn release(ctx: *mut c_void) {
        drop(Box::from_raw(ctx.cast::<Signal>()));
    }
    let (tx, rx) = mpsc::channel();
    let wake = Wake {
        context: Box::into_raw(Box::new(tx)).cast(),
        notify,
        release,
    };
    (wake, rx)
}

impl Host {
    fn expect(&mut self, n: f64) {
        let replies = self
            .jobs
            .start(&mut self.runtime, self.batch.clone(), self.scope.capture());
        assert_eq!(replies.len(), 2);
        for ((_, reply), call) in replies.into_iter().zip(&self.batch) {
            assert_eq!(
                reply,
                value(if call.source == "count" { n } else { 1. }),
                "{}",
                call.source
            );
        }
    }

    fn invoke(&mut self, index: usize, input: &str) -> Answers {
        let mut call = self.batch[index].clone();
        call.source = "count".into();
        call.args = Value::list(vec![Value::str(input)]).to_bytes();
        self.jobs
            .start(&mut self.runtime, vec![call], self.scope.capture())
    }

    fn parked(&mut self, index: usize) -> modules::Completion {
        assert!(self.invoke(index, "wait").is_empty());
        let (tx, rx) = mpsc::channel();
        let nested = self.requests.try_recv().unwrap().bind(tx);
        (nested.complete.send)(Some(Ok(Value::Number(10.).to_bytes())));
        let Request::Complete(reply) = rx.try_recv().unwrap() else {
            panic!()
        };
        reply
    }
}

#[test]
fn seeded_data_actor_isolates_sibling_and_scope() {
    let mut a = host(1, SOURCE);
    a.expect(1.);
    a.expect(2.);
    host(2, SOURCE).expect(1.);
    a.expect(3.);
    let late = a.parked(0);
    let early = a.parked(1);
    let stale = a.scope.capture();
    assert!(stale.live(a.engine.navigation_epoch()));
    assert_eq!(a.engine.reset("/"), exact_engine_api::Verdict::Accepted);
    assert!(!stale.live(a.engine.navigation_epoch()));
    a.scope.advance(a.engine.navigation_epoch());
    assert!(!stale.current());
    assert!(a.jobs.complete(early).is_empty());
    let retired = a.jobs.actor.reset(a.scope.clone());
    assert_eq!(retired.len(), 2);
    assert!(retired
        .iter()
        .all(|(_, reply)| matches!(reply, Reply::Called(Err(_)))));
    assert_eq!(a.jobs.actor.vm.live_vm_count(), 0);
    a.expect(1.);
    assert!(a.jobs.complete(late).is_empty());
    a.expect(2.);
    assert_eq!(a.jobs.actor.vm.account_partition_epoch(), 1);
}

#[test]
fn seeded_data_actor_sources_share_one_realm() {
    const SOURCES: &str = "count\nplain";
    let mut h = host_sharing(1, SOURCE, SOURCES);
    let batch = h.batch.clone();
    let mut run = |lease| {
        let replies = h.jobs.start(&mut h.runtime, batch.clone(), lease);
        replies.into_iter().map(|(_, r)| r).collect::<Vec<_>>()
    };
    assert_eq!(run(h.scope.capture()), [value(1.), value(2.)]);
    assert_eq!(run(h.scope.capture()), [value(3.), value(4.)]);
    let stale = h.scope.capture();
    h.scope.advance(1);

    // Each caller learns its own source, whether its call was queued or already answered.
    let mut issued = actor::Issued::new(actor::Sources::new(SOURCES), mpsc::channel().1);
    issued.record(&batch, 0);
    let settled = batch
        .iter()
        .map(|c| issued.settle(c.capability.info().ticket, 1, value(5.)));
    for (reply, call) in run(stale)
        .into_iter()
        .chain(settled)
        .zip(batch.iter().cycle())
    {
        let Reply::Called(Err(error)) = reply else {
            panic!("{} outlived the reset", call.source)
        };
        assert_eq!(error.message, format!("{}: [js:retired]", call.source));
    }
    assert!(h.jobs.actor.reset(h.scope.clone()).is_empty());
    assert!(matches!(h.invoke(1, "next").as_slice(), [(_, r)] if *r == value(1.)));
}

#[test]
fn seeded_data_actor_replacement_retires_calls_on_reload_update_and_rollback() {
    use std::time::Duration;
    unsafe extern "C" fn notify(_: *mut c_void, _: bool) {}
    unsafe extern "C" fn release(_: *mut c_void) {}

    let batch = host(1, SOURCE).batch;
    let plan = plan();
    let changed = SOURCE.replace("return ++n;", "return n++ * 2 + 1;");
    let mut late = None;
    for (source, second) in [
        (SOURCE, 2.),
        (SOURCE, 2.),
        (changed.as_str(), 3.),
        (SOURCE, 2.),
    ] {
        let bytes = compile_module("app.ts", source).unwrap().bytes;
        let wake = Wake {
            context: std::ptr::null_mut(),
            notify,
            release,
        };
        let worker = Worker::start(
            BootBytes::from(plan.as_slice()),
            bytes,
            String::new(),
            wake,
            actor::Sources::new("count"),
        )
        .unwrap();
        if let Some(nested) = late.take() {
            let nested: crate::app_modules::Nested<Ticket> = nested;
            assert!(!nested.complete.actor.as_ref().unwrap().lease.current());
            (nested.complete.send)(Some(Ok(Value::Number(10.).to_bytes())));
        }
        let send = |calls| {
            worker
                .requests
                .send(Request::Calls(calls, worker.scope.capture()))
                .unwrap()
        };
        let limit = Duration::from_secs(10);
        for n in [1., second] {
            send(batch.clone());
            let output = worker.replies.recv_timeout(limit).unwrap();
            assert_eq!(output.len(), 2);
            for ((_, reply), call) in output.into_iter().zip(&batch) {
                assert_eq!(reply, value(if call.source == "count" { n } else { 1. }));
            }
        }
        let mut call = batch.iter().find(|c| c.source == "count").unwrap().clone();
        call.args = Value::list(vec![Value::str("wait")]).to_bytes();
        send(vec![call]);
        let work = worker.nested.recv_timeout(limit).unwrap();
        late = Some(work.bind(worker.requests.clone()));
    }
}

#[test]
fn seeded_data_actor_matches_tickets_across_awaits() {
    for reverse in [false, true] {
        let mut h = host(1, SOURCE);
        let mut pending = [(0, h.parked(0)), (1, h.parked(1))];
        if reverse {
            pending.reverse();
        }
        for (i, reply) in pending {
            let replies = h.jobs.complete(reply);
            assert_eq!(replies.len(), 1);
            assert_eq!(
                CoreEngine::info(&replies[0].0),
                CoreEngine::info(&h.batch[i].capability)
            );
            assert_eq!(replies[0].1, value(11. + i as f64));
        }
        h.expect(3.);
    }
}

#[test]
fn seeded_data_actor_timeout_fails_neighbors_and_rejects_queued_work() {
    let mut h = host(1, SOURCE);
    let late = h.parked(0);
    let queued = h.scope.capture();
    let errors = h.invoke(1, "spin");
    assert_eq!(errors.len(), 2);
    for (_, reply) in errors {
        assert!(
            matches!(reply, Reply::Called(Err(e)) if e.message.contains("count") && e.message.contains("timeout"))
        );
    }
    assert_eq!(h.jobs.actor.vm.live_vm_count(), 0);
    assert!(!queued.live(h.engine.navigation_epoch()));
    let answers = h.jobs.start(&mut h.runtime, h.batch.clone(), queued);
    assert!(answers
        .iter()
        .any(|(_, r)| matches!(r, Reply::Called(Err(e)) if e.message.contains("retired"))));
    assert!(h.jobs.complete(late).is_empty());
    h.expect(1.);
}

#[test]
fn seeded_data_actor_unknown_ticket_fails_every_parked_caller() {
    let mut h = host(1, SOURCE);
    let late = [h.parked(0), h.parked(1)];
    let lease = h.scope.capture();
    // Issue directly to the VM so the worker has no caller for this reply.
    let vm = &mut h.jobs.actor.vm;
    let app = h.runtime.ibex.as_ref().unwrap();
    let args = Value::list(vec![Value::str("next")]).to_bytes();
    vm.start_local_call(&vm.instance(), app, "count", &args)
        .unwrap();
    let replies = h.jobs.actor.answers();
    assert_eq!(replies.len(), 2);
    for (call, (cap, reply)) in h.batch.iter().zip(replies) {
        assert_eq!(call.capability.info(), cap.info());
        assert!(
            matches!(reply, Reply::Called(Err(e)) if e.message.contains("count: invalid actor ticket"))
        );
    }
    assert!(!lease.current());
    assert_eq!(h.jobs.actor.vm.live_vm_count(), 0);
    for reply in late {
        assert!(h.jobs.complete(reply).is_empty());
    }
    h.expect(1.);
}

#[test]
fn seeded_data_actor_pump_settles_both_writes_across_reset() {
    use exact_engine_api::{Acknowledgement, Answered, Event, Question, Verdict};
    let source = r#"
routes nav:
  home "/"
  detail "/detail"
component App:
  state step = 0
  mutation saved as shape number
  mutation plain as shape number
  action save:
    let now = step + 1
    step = now
    send saved = countCalls(now)
    send plain = ordinary(now)
  action resetOnly:
    nav = reset(nav, path("home"))
  action open:
    nav = push(nav, "/detail")
  view:
    column:
      text `${pending(saved) ? "saving" : failed(saved) ? "failed" : "idle"} ${match saved { case some(n) => n, case none => 0 }}` testId="actor"
      text `${pending(plain) ? "saving" : "idle"} ${match plain { case some(n) => n, case none => 0 }}` testId="ordinary"
      button "Save" press=save testId="save"
      button "Reset" press=resetOnly testId="reset"
      button "Open" press=open testId="open"
"#;
    let module = compile_module(
        "app.ts",
        r#"
let count = 0;
export function countCalls(step) { return ++count; }
export function ordinary(step) { return step * 10 + (++count); }
"#,
    )
    .unwrap();
    let start = |id, bytes: &[u8], app: &std::sync::Arc<exact_core_engine::ExactApp>| {
        let mut engine =
            crate::core_engine(bytes, id, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
        engine.attach_app(app.clone(), id == 1, || {});
        let (wake, rx) = signal();
        let worker = Worker::start(
            BootBytes::from(bytes),
            module.bytes.clone(),
            String::new(),
            wake,
            actor::Sources::new("countCalls"),
        )
        .unwrap();
        (Session::prepared::<true>(engine).unwrap(), worker, rx)
    };
    let windows = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let bytes = plan.encode();
        let app = exact_core_engine::ExactApp::new(plan);
        (start(1, &bytes, &app), start(2, &bytes, &app), app)
    };
    let node = |s: &mut Session, id: &str| {
        let Ok(Answered::Node(Some(n))) = s
            .engine()
            .unwrap()
            .sync(Question::Find { test_id: id.into() })
        else {
            panic!("missing {id}")
        };
        n
    };
    let press = |s: &mut Session, id| {
        let n = node(s, id);
        let engine = s.engine().unwrap();
        assert_eq!(engine.post(Event::Press { node: n }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    };
    let read = |s: &mut Session, id| {
        let n = node(s, id);
        let Ok(Answered::Texts(text)) = s.engine().unwrap().sync(Question::Text { node: n }) else {
            panic!("missing text")
        };
        text.join("")
    };
    let pump = |s: &mut Session, w: &mut Worker| {
        w.pump(s, false).unwrap();
        while let Some(r) = s.take() {
            s.acknowledge_revision(Acknowledgement {
                session: r.header.session,
                revision: r.header.revision,
                generation: r.header.generation,
            });
        }
    };
    let save = |s: &mut Session, w: &mut Worker, rx: &mpsc::Receiver<bool>, reset: bool| {
        press(s, "save");
        pump(s, w);
        assert_eq!(w.waiting, 2);
        // Force a successful batch into the channel before retirement, without delivering it.
        assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
        if reset {
            press(s, "reset");
        }
        pump(s, w);
        // A reset can wake the host before the batch completes.
        while w.waiting != 0 {
            assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
            pump(s, w);
        }
        (read(s, "actor"), read(s, "ordinary"))
    };
    let ((mut s, mut w, rx), (mut other, mut sibling, other_rx), app) = windows(source);
    pump(&mut s, &mut w);
    pump(&mut other, &mut sibling);
    assert_eq!(
        save(&mut s, &mut w, &rx, false),
        ("idle 1".into(), "idle 11".into())
    );
    press(&mut other, "open");
    assert_eq!(save(&mut other, &mut sibling, &other_rx, false).0, "idle 1");
    assert_eq!(save(&mut s, &mut w, &rx, false).0, "idle 2");
    assert_eq!(save(&mut s, &mut w, &rx, false).0, "idle 3");
    let (actor, ordinary) = save(&mut s, &mut w, &rx, true);
    assert!(actor.starts_with("failed "), "{actor} / {ordinary}");
    assert_eq!(ordinary, "idle 41");
    assert_eq!(app.auth_epoch(), 0);
    assert_eq!(w.scope.epoch, 1);
    assert_eq!(save(&mut other, &mut sibling, &other_rx, false).0, "idle 2");
    assert_eq!(
        save(&mut s, &mut w, &rx, false),
        ("idle 1".into(), "idle 51".into())
    );

    // With a guard, both windows depend on the shared authentication fence.
    let guarded = source
        .replace(
            r#"detail "/detail""#,
            "detail \"/detail\":\n    when signedIn else redirect home",
        )
        .replace("state step", "state signedIn = true\n  state step");
    let (mut primary, mut other, app) = windows(&guarded);
    for (s, w, rx) in [&mut primary, &mut other] {
        pump(s, w);
        press(s, "open");
        assert_eq!(save(s, w, rx, false).0, "idle 1");
        assert_eq!(save(s, w, rx, false).0, "idle 2");
    }
    press(&mut primary.0, "reset");
    assert_eq!(app.auth_epoch(), 1);
    for (s, w, rx) in [&mut primary, &mut other] {
        pump(s, w);
        assert_eq!(save(s, w, rx, false).0, "idle 1");
    }
}

#[test]
fn seeded_data_actor_shared_promise_outlives_its_first_caller() {
    use crate::app_modules::{Notice, Pending};
    let mut h = host(1, SOURCE);
    assert!(h.invoke(0, "wait").is_empty());
    assert!(h.invoke(1, "join").is_empty());
    let (tx, rx) = mpsc::channel();
    let mut pending = Pending::default();
    pending.inbox.push(h.requests.try_recv().unwrap().bind(tx));
    let first = &h.batch[0].capability;
    h.engine.deliver(first, value(42.));
    assert!(!h.engine.accepts_reply(first));
    let notices = pending.collect(&mut h.engine, false);
    let [Notice::Start { id, .. }] = notices.as_slice() else {
        panic!("provider request cancelled with its first caller")
    };
    pending.complete(&mut h.engine, *id, Ok(b"10"));
    let Request::Complete(done) = rx.try_recv().unwrap() else {
        panic!()
    };
    let replies = h.jobs.complete(done);
    assert_eq!(replies.len(), 2);
    assert!(replies
        .iter()
        .any(|(cap, reply)| cap.info() == h.batch[1].capability.info() && *reply == value(11.)));
}

/// `join` shares the first request to `/wait`, `own` sends another and `pair` two at once. A
/// test answers them through `waiting`.
fn http_code() -> Vec<u8> {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let source = r#"import { fetch } from "exact:http";
let n = 0, shared;
async function get(path) { return (await fetch("http://127.0.0.1:8000" + path, {})).status + n++; }
function count(input) {
  if (input === "join") return shared ??= get("/wait");
  if (input === "pair") return Promise.all([get("/wait"), get("/wait")]).then(([a, b]) => a + b);
  return get(input === "own" ? "/wait" : "/");
}
function plain() { return 1; }
export { count, plain };"#;
    let range = source.rfind("export").unwrap()..source.len();
    let names = ["count", "plain"].map(|name| (name.into(), name.into()));
    let input = BundleInput::admit(source, range.clone(), &names)
        .unwrap()
        .with_http();
    compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch http://127.0.0.1:8000".into()])
        .bytes
}

#[derive(Clone, Copy)]
struct Hop {
    out: *const c_void,
    event: unsafe extern "C" fn(*const c_void, u8, u16, *const u8, usize) -> bool,
}
// The channel behind `out` accepts events from any thread.
unsafe impl Send for Hop {}

impl Hop {
    fn answer(self, status: u16) {
        unsafe {
            (self.event)(self.out, 0, status, std::ptr::null(), 0);
            (self.event)(self.out, 2, 0, std::ptr::null(), 0);
        }
    }
}

static WAITING: (std::sync::Mutex<Vec<Hop>>, std::sync::Condvar) =
    (std::sync::Mutex::new(vec![]), std::sync::Condvar::new());

fn waiting() -> Hop {
    let limit = std::time::Duration::from_secs(10);
    let hops = WAITING.0.lock().unwrap();
    let (mut hops, _) = WAITING
        .1
        .wait_timeout_while(hops, limit, |hops| hops.is_empty())
        .unwrap();
    hops.pop().expect("the request never started")
}

unsafe extern "C" fn prepare(
    head: *const u8,
    len: usize,
    _: *const u8,
    _: usize,
    out: *const c_void,
    event: unsafe extern "C" fn(*const c_void, u8, u16, *const u8, usize) -> bool,
) -> *mut c_void {
    let head = std::str::from_utf8(slice::from_raw_parts(head, len)).unwrap();
    let hop = Hop { out, event };
    let parked = head.contains("/wait").then_some(hop);
    if parked.is_none() {
        hop.answer(204);
    }
    Box::into_raw(Box::new(parked)).cast()
}

unsafe extern "C" fn control(hop: *mut c_void, resume: bool) {
    let hop = hop.cast::<Option<Hop>>();
    if !resume {
        drop(Box::from_raw(hop));
    } else if let Some(hop) = *hop {
        WAITING.0.lock().unwrap().push(hop);
        WAITING.1.notify_all();
    }
}

fn http_worker() -> (Worker, mpsc::Receiver<bool>) {
    let (wake, woken) = signal();
    let mut worker = Worker::start(
        BootBytes::from(plan().as_slice()),
        http_code(),
        String::new(),
        wake,
        actor::Sources::new("count"),
    )
    .unwrap();
    assert!(unsafe {
        exact_http_sender_install((&mut worker as *mut Worker).cast(), prepare, control)
    });
    (worker, woken)
}

#[test]
fn seeded_data_actor_http_resumes_on_the_worker() {
    let (mut worker, _woken) = http_worker();
    let calls = host(1, SOURCE).batch;
    worker.exchange(|_, _| Ok(calls.clone())).unwrap();
    for (name, expected) in [("plain", 1.), ("count", 204.)] {
        let answers = worker
            .replies
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let [(cap, result)] = answers.as_slice() else {
            panic!("expected a separate answer for {name}: {answers:?}")
        };
        assert_eq!(
            cap.info(),
            calls
                .iter()
                .find(|c| c.source == name)
                .unwrap()
                .capability
                .info()
        );
        assert_eq!(*result, value(expected));
    }
}

#[test]
fn seeded_data_actor_http_reset_fails_every_caller_and_ignores_the_late_reply() {
    let limit = std::time::Duration::from_secs(10);
    let (mut worker, woken) = http_worker();
    let batch = host(1, SOURCE).batch;
    let send = |worker: &Worker, index: usize, input| {
        let mut call: Call<Ticket> = batch[index].clone();
        call.source = "count".into();
        call.args = Value::list(vec![Value::str(input)]).to_bytes();
        let calls = Request::Calls(vec![call], worker.scope.capture());
        worker.requests.send(calls).unwrap();
        assert!(!woken.recv_timeout(limit).unwrap());
    };
    send(&worker, 0, "join");
    send(&worker, 1, "join");
    let late = waiting();
    assert!(worker.replies.try_recv().is_err());

    worker.scope.advance(1);
    let reset = Request::Reset(worker.scope.clone());
    worker.requests.send(reset).unwrap();
    let retired = worker.replies.recv_timeout(limit).unwrap();
    assert_eq!(retired.len(), 2);
    for ((cap, reply), call) in retired.iter().zip(&batch) {
        assert_eq!(cap.info(), call.capability.info());
        assert!(
            matches!(reply, Reply::Called(Err(e)) if e.message.contains("[js:retired]")),
            "{reply:?}"
        );
    }
    assert!(!woken.recv_timeout(limit).unwrap());

    // The new client has a request of its own when the cancelled one answers.
    send(&worker, 0, "join");
    let fresh = waiting();
    late.answer(299);
    assert!(!woken.recv_timeout(limit).unwrap());
    assert!(worker.replies.try_recv().is_err());
    fresh.answer(204);
    let answers = worker.replies.recv_timeout(limit).unwrap();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].1, value(204.));
    assert!(!woken.recv_timeout(limit).unwrap());

    // Two requests are out, and the second reply comes first.
    send(&worker, 0, "own");
    let first = waiting();
    send(&worker, 1, "own");
    let second = waiting();
    for (hop, status, call, expected) in [(second, 202, 1, 203.), (first, 201, 0, 203.)] {
        hop.answer(status);
        let answers = worker.replies.recv_timeout(limit).unwrap();
        let [(cap, reply)] = answers.as_slice() else {
            panic!("{answers:?}")
        };
        assert_eq!(cap.info(), batch[call].capability.info());
        assert_eq!(*reply, value(expected));
        assert!(!woken.recv_timeout(limit).unwrap());
    }
    send(&worker, 0, "pair");
    for hop in [waiting(), waiting()] {
        hop.answer(200);
    }
    let answers = worker.replies.recv_timeout(limit).unwrap();
    assert_eq!(answers[0].1, value(200. + 3. + 200. + 4.));
}

#[test]
fn seeded_data_actor_http_settles_callers_when_a_reset_precedes_the_request() {
    let mut h = host(1, SOURCE);
    let sender = url_session::Sender {
        owner: Default::default(),
        start: prepare,
        control,
        upload: None,
        download: None,
    };
    let actor = &mut h.jobs.actor;
    *actor = actor::Actor::new(
        actor::Sources::new("count"),
        h.scope.clone(),
        &[],
        mpsc::channel().0,
    )
    .unwrap();
    actor.configure_http(&sender);
    h.runtime.ibex =
        exact_js_ibex::IbexAppCarrier::from_bytes(&plan(), http_code(), Default::default())
            .and_then(|ibex| ibex.with_http_transport(std::sync::Arc::new(sender)));
    // The call issues its request after the worker has checked the lease.
    let lease = h.scope.capture();
    let args = Value::list(vec![Value::str("next")]).to_bytes();
    let (token, app) = (actor.vm.instance(), h.runtime.ibex.as_ref().unwrap());
    let ticket = actor
        .vm
        .start_local_call(&token, app, "count", &args)
        .unwrap();
    let cap = h.batch[0].capability.clone();
    actor
        .calls
        .insert(ticket.id, (ticket, cap.clone(), "count".into()));
    h.scope.invalidate();
    let (answers, _) = actor.drain(token, cap.clone(), &lease, &h.jobs.dispatch);
    let [(answered, Reply::Called(Err(error)))] = answers.as_slice() else {
        panic!("the caller still waits: {answers:?}")
    };
    assert_eq!(answered.info(), cap.info());
    assert!(error.message.contains("[js:retired]"), "{error:?}");
    assert_eq!(actor.vm.live_vm_count(), 0);
}

#[test]
fn seeded_data_actor_http_reset_cancels_the_active_task_and_blocks_redirects() {
    use exact_service_http::HttpCalls;
    use std::sync::Arc;
    let mut scope = actor::Scope::default();
    let lease = scope.capture();
    let owners = [(); 2].map(|()| lease.http_owner().unwrap());
    let handles = owners.each_ref().map(Arc::downgrade);
    let task = Arc::new(());
    let start = |handle| HttpCalls::start(handle, || task.clone(), |_| {}).unwrap();
    let _active = handles.each_ref().map(start);
    assert_eq!(Arc::strong_count(&task), 3);
    scope.advance(1);
    assert_eq!(Arc::strong_count(&task), 1);
    assert!(lease.http_owner().is_none());
    for handle in &handles {
        assert!(HttpCalls::start(handle, || (), |_| panic!("retired redirect")).is_err());
    }
    assert!(scope.capture().http_owner().is_some());
}

const TIMERS: &str = r#"
let n = 0, id;
const run = () => {
  if (++n < 4) return;
  __exact_turn_host("@actor.clear", id);
  __exact_turn_host("local/probe#wait", "{}");
};
export function count(input) {
  if (input === "set") id = __exact_turn_host("@actor.set", 5, true, run);
  return n;
}
export function __exactLocalPump() { return false; }
export function plain() { return 1; }
"#;

#[test]
fn a_waiting_worker_runs_the_timers_of_its_actor() {
    use std::time::Duration;
    let batch = host(1, TIMERS).batch;
    let (wake, woken) = signal();
    let worker = Worker::start(
        BootBytes::from(plan().as_slice()),
        compile_module("app.ts", TIMERS).unwrap().bytes,
        String::new(),
        wake,
        actor::Sources::new("count"),
    )
    .unwrap();
    let limit = Duration::from_secs(10);
    let ask = |input| {
        let mut call = batch.iter().find(|c| c.source == "count").unwrap().clone();
        call.args = Value::list(vec![Value::str(input)]).to_bytes();
        let calls = Request::Calls(vec![call], worker.scope.capture());
        worker.requests.send(calls).unwrap();
        worker.replies.recv_timeout(limit).unwrap().remove(0).1
    };
    assert_eq!(ask("set"), value(0.));
    // Only the last turn dispatches work to the UI.
    worker.nested.recv_timeout(limit).unwrap();
    assert_eq!(ask("read"), value(4.));
    drop(worker);
    // Two calls and one dispatch.
    for _ in 0..3 {
        assert!(!woken.recv_timeout(limit).unwrap());
    }
    assert_eq!(
        woken.recv_timeout(limit),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

mod sockets;
#[cfg(feature = "script-streams")]
mod streams;

fn actor_worker(plan: &[u8], bytes: Vec<u8>) -> (Session, Worker, mpsc::Receiver<bool>) {
    let engine = crate::core_engine(plan, 1, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
    let session = Session::prepared::<true>(engine).unwrap();
    let (wake, rx) = signal();
    let worker = Worker::start(
        BootBytes::from(plan),
        bytes,
        String::new(),
        wake,
        actor::Sources::new("notes"),
    )
    .unwrap();
    (session, worker, rx)
}

fn read_node(s: &mut Session, id: &str) -> exact_engine_api::Node {
    use exact_engine_api::{Answered, Question};
    let Ok(Answered::Node(Some(node))) = s
        .engine()
        .unwrap()
        .sync(Question::Find { test_id: id.into() })
    else {
        panic!("{id}")
    };
    node
}

fn press_read(s: &mut Session, id: &str) {
    use exact_engine_api::{Event, Verdict};
    let node = read_node(s, id);
    let loaded = s.engine().unwrap();
    assert_eq!(loaded.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(loaded.run(), Verdict::Accepted);
}

#[test]
fn a_reset_overtaking_an_iterator_reopens_it_and_its_last_value_is_idle() {
    use exact_engine_api::{Answered, Question};
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  resource line = notes() as shape string else empty()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text line testId="line"
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap()
    .encode();
    let module = compile_module(
        "app.ts",
        r#"
export function notes() {
  let n = 0;
  return { async next() {
    if (++n > 2) await new Promise(() => {});
    return {value: "row" + n};
  }};
}
"#,
    )
    .unwrap();
    let (mut session, mut worker, rx) = actor_worker(&plan, module.bytes);
    let receive = || assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
    worker.pump(&mut session, false).unwrap();
    assert!(!worker.idle());
    // First reset with Open waiting, then with a value waiting, then during next().
    receive();
    for phase in 0..3 {
        press_read(&mut session, "reset");
        if phase == 0 {
            // Retire on the worker before the pump can cancel the stale Open.
            worker
                .scope
                .advance(session.engine().unwrap().engine.navigation_epoch());
            worker
                .requests
                .send(Request::Reset(worker.scope.clone()))
                .unwrap();
            receive();
        }
        worker.pump(&mut session, false).unwrap();
        if phase == 0 {
            // Wait until the replacement iterator has opened and returned a value.
            while worker.waiting != 1 || worker.issued.live_reads() == 0 {
                receive();
                worker.pump(&mut session, false).unwrap();
            }
            receive();
            continue;
        }
        for wanted in ["row1", "row2"] {
            loop {
                receive();
                worker.pump(&mut session, false).unwrap();
                let node = read_node(&mut session, "line");
                let Ok(Answered::Texts(text)) =
                    session.engine().unwrap().sync(Question::Text { node })
                else {
                    panic!()
                };
                if text.join("") == wanted {
                    break;
                }
            }
            assert!(worker.idle());
            assert_eq!(worker.waiting, 1);
        }
    }
}

#[test]
fn each_open_screen_keeps_its_own_iterator() {
    use exact_engine_api::{Answered, Question};
    let plan = contract::compile(
        r#"
routes nav:
  home "/" Home
  chat "/chat/:room" Chat
component App:
  action open(room: string):
    nav = push(nav, path("chat", room))
  action leave:
    nav = back(nav)
  view:
    column:
      button "A" press=open("a") testId="a"
      button "B" press=open("b") testId="b"
      button "C" press=open("c") testId="c"
      button "Back" press=leave testId="back"
      outlet
component Home:
  view:
    text "Home"
component Chat:
  props:
    room: string
  resource feed = notes(room) as shape string else empty()
  view:
    text `${feed}/${pending(feed)}/${failed(feed)}` testId="feed"
"#,
    )
    .unwrap()
    .encode();
    let module = compile_module(
        "app.ts",
        r#"
let closed = "";
export function notes(room) {
  const before = closed;
  let n = 0;
  return {
    async next() {
      if (++n > 2) await new Promise(() => {});
      return {value: room + n + before};
    },
    return() { closed += "-" + room; return {done: true}; }
  };
}
"#,
    )
    .unwrap();
    let (mut session, mut worker, rx) = actor_worker(&plan, module.bytes);
    // The number of open iterators, and the last value of the screen on top.
    for (press, open, wanted) in [
        ("a", 1, "a2/false/false"),
        ("b", 2, "b2/false/false"),
        ("back", 1, "a2/false/false"),
        ("c", 2, "c2-b/false/false"),
    ] {
        press_read(&mut session, press);
        worker.pump(&mut session, false).unwrap();
        loop {
            let node = read_node(&mut session, "feed");
            let Ok(Answered::Texts(text)) = session.engine().unwrap().sync(Question::Text { node })
            else {
                panic!()
            };
            if worker.waiting == open && worker.idle() && text.join("") == wanted {
                break;
            }
            let refused = rx.recv_timeout(std::time::Duration::from_secs(10));
            assert!(!refused.expect(press), "{press}: {text:?}");
            worker.pump(&mut session, false).unwrap();
        }
    }
}

#[test]
fn actor_worker_closes_pending_reads_and_settles_each_ticket_once() {
    use exact_engine_api::{Answered, Question};
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  state mode = "a"
  resource line = notes(mode) when mode != "off" as shape string else empty()
  action change(next: string):
    mode = next
  action resetAll:
    nav = reset(nav, path("home"))
  view:
    column:
      text `${line}/${pending(line)}/${failed(line)}` testId="line"
      button "B" press=change("b") testId="b"
      button "Hide" press=change("off") testId="off"
      button "End" press=change("end") testId="end"
      button "Reject" press=change("reject") testId="reject"
      button "Invalid" press=change("bad") testId="bad"
      button "Empty" press=change("empty") testId="empty"
      button "Once" press=change("once") testId="once"
      button "Reset" press=resetAll testId="reset"
"#,
    )
    .unwrap()
    .encode();
    let module = compile_module(
        "app.ts",
        r#"
let closed = 0, opened = 0;
export function notes(mode) {
  if (mode === "once") return "single" + opened;
  opened++;
  let first = true;
  return {
    async next() {
      if (mode === "empty") return { done: true };
      if (first) { first = false; return {value: mode + closed}; }
      if (mode === "end") return { done: true };
      if (mode === "reject") throw Error("lost");
      if (mode === "bad") return { value: 7 };
      await new Promise(() => {});
    },
    return() { closed++; return {done: true}; }
  };
}
"#,
    )
    .unwrap();
    let (mut session, mut worker, rx) = actor_worker(&plan, module.bytes);
    let receive = || assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
    let check = |s: &mut Session, w: &mut Worker, waiting, wanted| {
        for _ in 0..12 {
            let node = read_node(s, "line");
            let Ok(Answered::Texts(text)) = s.engine().unwrap().sync(Question::Text { node })
            else {
                panic!()
            };
            if w.waiting == waiting && w.idle() {
                assert_eq!(text.join(""), wanted, "waiting = {waiting}");
                return;
            }
            receive();
            w.pump(s, false).unwrap();
        }
        panic!("did not settle {wanted}");
    };
    worker.pump(&mut session, false).unwrap();
    check(&mut session, &mut worker, 1, "a0/false/false");
    for (id, waiting, wanted) in [
        ("b", 1, "b1/false/false"),
        ("off", 0, "/false/false"),
        ("end", 0, "end2/false/false"),
        ("reject", 0, "reject2/false/true"),
        ("bad", 0, "bad3/false/true"),
        ("empty", 0, "bad3/false/true"),
    ] {
        press_read(&mut session, id);
        worker.pump(&mut session, false).unwrap();
        check(&mut session, &mut worker, waiting, wanted);
    }
    // End arrived after the pump checked its inbox. Revoke the ticket first.
    press_read(&mut session, "end");
    worker.pump(&mut session, false).unwrap();
    check(&mut session, &mut worker, 1, "end4/false/false");
    receive();
    press_read(&mut session, "reset");
    worker
        .issued
        .cancel_left(&session.engine().unwrap().engine, &worker.requests)
        .unwrap();
    worker.pump(&mut session, false).unwrap();
    check(&mut session, &mut worker, 0, "end0/false/false");
    // A one-shot result is already in the inbox when its actor retires.
    press_read(&mut session, "once");
    worker.pump(&mut session, false).unwrap();
    receive();
    press_read(&mut session, "reset");
    worker.pump(&mut session, false).unwrap();
    check(&mut session, &mut worker, 0, "single0/false/false");
}

#[test]
fn a_mutation_ends_after_the_values_that_were_ready_before_it() {
    let plan = probed(
        r#"
component App:
  state saw = "nothing"
  resource line = notes() as shape string else empty()
  mutation sent as shape string then look
  action send:
    send sent = add()
  action look:
    saw = line
  view:
    column:
      text saw testId="line"
      button "Send" press=send testId="send"
"#,
    );
    // The answer and the second row come while the window has not yet taken the first row.
    let module = compile_module(
        "app.ts",
        r#"
const ready = ["row0"];
const turns = new Map(), run = id => turns.get(id)();
const at = (delay, turn) => turns.set(__exact_turn_host("@actor.set", delay, false, run), turn);
let wake;
const put = row => { ready.push(row); wake?.(); };
export function notes() {
  return { async next() {
    if (!ready.length) await new Promise(resolve => { wake = resolve; });
    return {value: ready.shift()};
  }};
}
export function add() {
  return new Promise(resolve => {
    at(1, () => put("row1"));
    at(2, () => { put("row2"); resolve("sent"); });
    at(3, () => __exact_turn_host("local/probe#wait", "{}"));
  });
}
export function __exactLocalPump() { return false; }
"#,
    )
    .unwrap();
    let limit = std::time::Duration::from_secs(10);
    let engine = crate::core_engine(&plan, 1, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let (wake, rx) = signal();
    let mut worker = Worker::start(
        BootBytes::from(plan.as_slice()),
        module.bytes,
        String::new(),
        wake,
        actor::Sources::new("notes\nadd"),
    )
    .unwrap();
    worker.pump(&mut session, false).unwrap();
    while !worker.idle() {
        rx.recv_timeout(limit).unwrap();
        worker.pump(&mut session, false).unwrap();
    }
    press_read(&mut session, "send");
    worker.pump(&mut session, false).unwrap();
    // The module call of the last timer follows both.
    worker.nested.recv_timeout(limit).unwrap();
    while read_status(&mut session) == "nothing" {
        worker.pump(&mut session, false).unwrap();
        if read_status(&mut session) == "nothing" {
            rx.recv_timeout(limit).unwrap();
        }
    }
    assert_eq!(read_status(&mut session), "row2");
}

const GUARDED_READ: &str = r#"routes nav:
  tab home "/"
  tab account "/account"
    when line != "deny" else redirect login
  login "/login"
component App:
  resource line = notes() as shape string else empty()
  action listen:
    refresh line
  view:
    column:
      text `${line}/${pending(line)}/${failed(line)}` testId="line"
      button "Listen" press=listen testId="listen"
"#;

fn read_status(s: &mut Session) -> String {
    use exact_engine_api::{Answered, Question};
    let node = read_node(s, "line");
    let Ok(Answered::Texts(text)) = s.engine().unwrap().sync(Question::Text { node }) else {
        panic!("missing status")
    };
    text.join("")
}

#[test]
fn an_iterator_guard_retires_the_worker_and_fences_other_windows() {
    let plan = contract::compile(GUARDED_READ).unwrap();
    let app = exact_core_engine::ExactApp::new(&plan);
    let module = compile_module(
        "app.ts",
        r#"
let started = false;
export function notes() {
  if (!started) { started = true; return "ready"; }
  return { async next() { return { value: "deny" }; } };
}
"#,
    )
    .unwrap();
    let (mut session, mut worker, rx) = actor_worker(&plan.encode(), module.bytes);
    session
        .engine()
        .unwrap()
        .engine
        .attach_app(app.clone(), true, || {});
    let pump = |s: &mut Session, w: &mut Worker| {
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        w.pump(s, false).unwrap();
    };
    worker.pump(&mut session, false).unwrap();
    pump(&mut session, &mut worker);
    assert_eq!(read_status(&mut session), "ready/false/false");
    press_read(&mut session, "listen");
    worker.pump(&mut session, false).unwrap();
    pump(&mut session, &mut worker); // Open
    pump(&mut session, &mut worker); // Value
    assert_eq!(app.auth_epoch(), 1);
    assert_eq!(worker.scope.epoch, 1);
    while !worker.idle() {
        pump(&mut session, &mut worker);
    }
    assert_eq!(read_status(&mut session), "ready/false/false");
}

#[test]
fn host_and_sibling_resets_clear_an_active_read_before_the_next_reply() {
    use exact_engine_api::Verdict;
    for guard in [r#"line != "deny""#, "true"] {
        let parts = r#"component App:
  resource parts = items(part) for part in ["a", "b"] key=part as shape string"#;
        let source = GUARDED_READ
            .replace(r#"line != "deny""#, guard)
            .replace("component App:", parts)
            .replace("text `", "text `${parts.join(\",\")}/${pending(parts)}/");
        let plan = contract::compile(&source).unwrap();
        let app = exact_core_engine::ExactApp::new(&plan);
        let mut windows = [1, 2].map(|id| {
            let mut engine =
                crate::core_engine(&plan.encode(), id, Box::new(Fixed), crate::DEFAULT_VIEWPORT)
                    .unwrap();
            engine.attach_app(app.clone(), id == 1, || {});
            let mut s = Session::prepared::<true>(engine).unwrap();
            let engine = &mut s.engine().unwrap().engine;
            for call in engine.take_calls() {
                let ticket = call.capability;
                assert_eq!(engine.open_actor_read(&ticket), Verdict::Accepted);
                assert_eq!(
                    engine.publish_module_value(&ticket, 1, Value::str("old")),
                    Verdict::Accepted
                );
            }
            assert_eq!(read_status(&mut s), "old,old/false/old/false/false");
            s
        });
        assert_eq!(
            windows[0].engine().unwrap().engine.reset("/"),
            Verdict::Accepted
        );
        assert!(windows[1].engine().unwrap().engine.sync_auth_fence());
        assert_eq!(
            windows.each_mut().map(read_status),
            [",/true//true/false"; 2]
        );
        for s in &mut windows {
            assert_eq!(s.engine().unwrap().engine.take_calls().len(), 3);
        }
        assert_eq!(app.auth_epoch(), 1);
    }
}

#[test]
fn reset_alone_retires_an_open_from_an_earlier_epoch() {
    let plan = contract::compile(GUARDED_READ).unwrap().encode();
    let module = compile_module(
        "app.ts",
        "export function notes() { return { async next() { return {value: 'x'}; } }; }",
    )
    .unwrap();
    let (mut session, mut worker, _) = actor_worker(&plan, module.bytes);
    worker.pump(&mut session, false).unwrap();
    let open = worker
        .issued
        .reads
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    let engine = &mut session.engine().unwrap().engine;
    assert_eq!(engine.reset("/"), exact_engine_api::Verdict::Accepted);
    let (send, requests) = mpsc::channel();
    worker.issued.publish(engine, open, &send).unwrap();
    assert!(
        requests.try_recv().is_err(),
        "reset already retires this reader"
    );
}
