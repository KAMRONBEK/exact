use super::*;
use crate::app::ExactApp;
use exact_kept_store::{Memory, Records};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const APP: &str = r#"type Order = { id: string }
api shop:
  url "https://shop.example"
  source buy(item: string) -> Order:
    post "/orders/{operation}"
    header "Idempotency-Key" "{operation}"
    body json
component App:
  state result = ""
  mutation bought as shape Order
    keep 5m
    then thanks
    on failed(e):
      result = e.code
  action thanks:
    result = "done"
  action buy:
    send bought = shop.buy("ticket")
  action forget:
    bought = none
  view:
    text result
"#;

struct Window {
    engine: CoreEngine,
    wakes: mpsc::Receiver<()>,
    clock: Arc<AtomicI64>,
}
impl Window {
    fn new(app: Arc<ExactApp>, id: u64, clock: Arc<AtomicI64>) -> Self {
        let mut window = Self::loading(app, id, clock);
        window.until(|e| !e.kept_storage_waits());
        window
    }
    fn loading(app: Arc<ExactApp>, id: u64, clock: Arc<AtomicI64>) -> Self {
        let (wake, wakes) = mpsc::channel();
        let mut engine = crate::failure_tests::grid_engine(app.plan(), id, 640.);
        engine.attach_app(app, true, move || {
            let _ = wake.send(());
        });
        let sample = clock.clone();
        engine.set_kept_clock(Box::new(move || sample.load(Ordering::Relaxed)));
        engine.open("/").unwrap();
        Self {
            engine,
            wakes,
            clock,
        }
    }
    fn action(&mut self, name: &str) {
        let id = self
            .engine
            .plan
            .actions
            .iter()
            .position(|a| self.engine.plan.str(a.name) == name)
            .unwrap();
        self.engine
            .session
            .as_mut()
            .unwrap()
            .action(exact_plan::ActionsId(id as u32), &[])
            .unwrap();
        self.engine.poll_kept();
    }
    #[track_caller]
    fn until(&mut self, mut done: impl FnMut(&mut CoreEngine) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            self.engine.poll_kept();
            if done(&mut self.engine) {
                return;
            }
            assert!(
                std::time::Instant::now() < end,
                "kept operation did not settle: result={:?}, bought={:?}, log={:?}",
                self.engine.session.as_ref().unwrap().slot_by_name("result"),
                self.engine.session.as_ref().unwrap().slot_by_name("bought"),
                self.engine.log.refused
            );
            self.wakes.recv_timeout(Duration::from_millis(100)).ok();
        }
    }
    fn work(&mut self) -> Work<Capability> {
        let mut work = None;
        self.until(|engine| {
            work = engine.released_http().pop();
            work.is_some()
        });
        work.unwrap()
    }
    fn advance(&mut self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::Relaxed);
        // Moving the wall clock back does not rewind elapsed time.
        if ms >= 0 {
            assert_eq!(
                self.engine.post(Event::Clock {
                    by_ms: Some(ms as f64)
                }),
                Verdict::Queued
            );
            while self.engine.run() != Verdict::Idle {}
        }
        self.engine.poll_kept();
    }
}
fn app(source: &str, memory: &Memory) -> Arc<ExactApp> {
    let plan = contract::compile(source).unwrap();
    let app = ExactApp::new(plan);
    app.set_kept_store(Box::new(memory.clone()));
    app
}
fn reply(body: &str) -> Reply {
    Reply::Response {
        status: 200,
        headers: vec![],
        body: body.as_bytes().into(),
    }
}
fn durable_start(memory: &Memory, work: &Work<Capability>) -> bool {
    memory
        .records()
        .iter()
        .filter_map(|(_, t)| exact_kept::decode(t))
        .any(|r| r.phase == exact_kept::Phase::Send && r.may_have && work.url.contains(&r.id))
}
fn seen(memory: &Memory) -> bool {
    memory
        .records()
        .iter()
        .filter_map(|(_, t)| exact_kept::decode(t))
        .any(|r| r.seen)
}

#[test]
fn kept_success_and_relaunch_deliver_the_saved_answer() {
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(APP, &memory), 1, clock.clone());
    first.action("buy");
    let work = first.work();
    assert!(
        durable_start(&memory, &work),
        "a request left before its mark was saved"
    );
    assert_eq!(first.engine.request_limit(&work.capability), Some(60_000));
    assert!(work.capability.is_kept_mutation());
    assert_eq!(
        first
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#)),
        Verdict::Accepted
    );
    first.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("result") == Some(&exact_plan::Value::str("done"))
    });
    first.until(|_| seen(&memory));
    drop(first);
    let mut next = Window::new(app(APP, &memory), 2, clock);
    next.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("bought")
            == Some(&exact_plan::Value::some(exact_plan::Value::Record(
                [exact_plan::Value::str("order")].into(),
            )))
    });
    assert!(next.engine.released_http().is_empty());
}

#[test]
fn kept_lost_reply_repeats_saved_bytes_after_an_update_and_relaunch() {
    let memory = Memory::new(29);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(APP, &memory), 1, clock.clone());
    first.action("buy");
    let work = first.work();
    first.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    drop(first);
    let changed = APP
        .replace("/orders/{operation}", "/changed/{operation}")
        .replace("post \"/changed", "put \"/changed")
        .replace("Idempotency-Key", "Changed-Key")
        .replace("\"ticket\"", "\"other\"")
        .replace("source buy(", "source purchase(")
        .replace("shop.buy(", "shop.purchase(");
    let mut next = Window::new(app(&changed, &memory), 2, clock);
    let repeated = next.work();
    assert_eq!(repeated.method, work.method);
    assert_eq!(repeated.url, work.url);
    assert_eq!(repeated.headers, work.headers);
    assert_eq!(repeated.body, work.body);
    assert!(durable_start(&memory, &repeated));
    let row = &next.engine.plan.fetches[0];
    let link = next.engine.admitted.links().fetches.unwrap();
    let rebuilt = (link.request)(
        &next.engine.plan,
        row,
        &[exact_plan::Value::str("other")],
        None,
    )
    .unwrap();
    let id = memory.records()[0].0.clone();
    assert!(std::panic::catch_unwind(|| assert_eq!(
        rebuilt.url.replace("{operation}", &id),
        repeated.url
    ))
    .is_err());
    next.engine
        .deliver_reply(&repeated.capability, reply(r#"{"id":"order"}"#));
    next.until(|e| result(e) == "done");
}

#[test]
fn kept_failed_first_save_tells_storage_and_sends_nothing() {
    let memory = Memory::new(31);
    memory.fail(true);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(APP, &memory), 1, clock);
    first.action("buy");
    first.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("result")
            == Some(&exact_plan::Value::str("storage"))
    });
    assert!(first.engine.released_http().is_empty());
    assert!(memory.records().is_empty());
}

const CLOSED_SOURCE: &str = "  source close() -> Order?:\n    post \"/orders/{operation}/close\"\n";
fn closing() -> String {
    APP.replace("component App:", &format!("{CLOSED_SOURCE}component App:"))
        .replace(
            "    keep 5m",
            "    keep 5m\n    closes shop.close within 30d",
        )
}
fn state(engine: &CoreEngine) -> String {
    let value = engine
        .session
        .as_ref()
        .unwrap()
        .slot_by_name("@operation:bought");
    match value {
        Some(exact_plan::Value::Option(Some(v))) => match v.as_ref() {
            exact_plan::Value::Record(fields) => fields[3].as_str().unwrap().into(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
fn result(engine: &CoreEngine) -> String {
    engine
        .session
        .as_ref()
        .unwrap()
        .slot_by_name("result")
        .unwrap()
        .as_str()
        .unwrap()
        .into()
}

#[test]
fn kept_queue_and_second_send_without_queue() {
    for queue in [false, true] {
        let memory = Memory::new(41);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let source = if queue {
            APP.replace(
                "mutation bought as shape Order",
                "mutation bought as shape Order queue",
            )
        } else {
            APP.into()
        };
        let mut window = Window::new(app(&source, &memory), 1, clock);
        window.action("buy");
        let first = window.work();
        window.action("buy");
        if queue {
            window.until(|_| memory.records().len() == 2);
        }
        assert!(window.engine.released_http().is_empty());
        assert_eq!(memory.records().len(), if queue { 2 } else { 1 });
        window
            .engine
            .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
        if queue {
            let second = window.work();
            assert_ne!(second.url, first.url);
            assert!(durable_start(&memory, &second));
            window
                .engine
                .deliver_reply(&second.capability, reply(r#"{"id":"second"}"#));
        }
        window.until(|_| seen(&memory));
        assert_eq!(result(&window.engine), "done");
    }
}

#[test]
fn kept_first_refusal_and_repeat_refusal_close_differently() {
    for repeat in [false, true] {
        let memory = Memory::new(43);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let mut window = Window::new(app(&closing(), &memory), 1, clock);
        window.action("buy");
        let mut work = window.work();
        if repeat {
            window.engine.deliver_reply(
                &work.capability,
                Reply::Failed {
                    kind: FailureKind::Network,
                    message: "lost".into(),
                },
            );
            window.advance(1000);
            work = window.work();
        }
        window.engine.deliver_reply(
            &work.capability,
            Reply::Response {
                status: 422,
                headers: vec![],
                body: vec![],
            },
        );
        if repeat {
            let close = window.work();
            assert!(close.url.ends_with("/close"));
            window
                .engine
                .deliver_reply(&close.capability, reply("null"));
        }
        window.until(|e| result(e) == "error");
        window.until(|_| memory.records().is_empty());
    }
}

#[test]
fn kept_closing_result_forget_and_clock_limits() {
    for (back, answer) in [(false, false), (false, true), (true, false)] {
        let memory = Memory::new(47);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let mut window = Window::new(app(&closing(), &memory), 1, clock);
        window.action("buy");
        let first = window.work();
        window.engine.deliver_reply(
            &first.capability,
            Reply::Failed {
                kind: FailureKind::Network,
                message: "lost".into(),
            },
        );
        if back {
            window.advance(-3_600_000);
        } else {
            window.action("forget");
        }
        let close = window.work();
        assert!(close.url.ends_with("/close"));
        window.engine.deliver_reply(
            &close.capability,
            reply(if answer {
                r#"{"id":"closed-order"}"#
            } else {
                "null"
            }),
        );
        window.until(|e| result(e) == if answer { "done" } else { "closed" });
        assert!(window.engine.released_http().is_empty());
    }
}

#[test]
fn kept_offline_deadline_and_closing_deadline_stop_requests() {
    for offline in [false, true] {
        let memory = Memory::new(53);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let mut window = Window::new(app(&closing(), &memory), 1, clock);
        window.action("buy");
        let first = window.work();
        window.engine.deliver_reply(
            &first.capability,
            Reply::Failed {
                kind: if offline {
                    FailureKind::Unsent
                } else {
                    FailureKind::Network
                },
                message: "lost".into(),
            },
        );
        window.advance(300_001);
        if offline {
            window.until(|e| result(e) == "offline");
        } else {
            let close = window.work();
            window.engine.deliver_reply(
                &close.capability,
                Reply::Failed {
                    kind: FailureKind::Network,
                    message: "lost".into(),
                },
            );
            window.advance(30 * 86_400_000);
            window.until(|e| state(e) == "lost");
            assert_eq!(result(&window.engine), "");
        }
        assert!(window.engine.released_http().is_empty());
    }
}

#[test]
fn kept_owner_changes_and_large_answer() {
    let source = APP.replace("component App:","component App:\n  state owner = \"first\"\n  action other:\n    owner = \"other\"\n  action back:\n    owner = \"first\"").replace("keep 5m","keep 5m for some(owner)");
    let memory = Memory::new(59);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&source, &memory), 1, clock);
    window.action("buy");
    let first = window.work();
    window.action("other");
    assert_eq!(state(&window.engine), "");
    let id = "a".repeat(256 * 1024 + 1);
    window
        .engine
        .deliver_reply(&first.capability, reply(&format!("{{\"id\":\"{id}\"}}")));
    assert_eq!(result(&window.engine), "");
    window.action("back");
    window.until(|e| result(e) == "done");
    let bought = window
        .engine
        .session
        .as_ref()
        .unwrap()
        .slot_by_name("bought")
        .unwrap();
    assert!(bought.to_bytes().len() > 256 * 1024);
}

struct NoSave(Memory);
impl Records for NoSave {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        self.0.load()
    }
    fn save(&mut self, _: &str, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        self.0.remove(id)
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.0.random()
    }
}
#[test]
fn kept_send_before_save_seed_is_caught() {
    let memory = Memory::new(67);
    let app = ExactApp::new(contract::compile(APP).unwrap());
    app.set_kept_store(Box::new(NoSave(memory.clone())));
    let mut window = Window::new(app, 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
    window.action("buy");
    let work = window.work();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| assert!(durable_start(
            &memory, &work
        ))))
        .is_err()
    );
}

struct RefusedEndStore {
    memory: Memory,
    requested: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
    early: bool,
}
impl Records for RefusedEndStore {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        self.memory.load()
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.memory.random()
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        if exact_kept::decode(text).is_some_and(|r| r.phase == exact_kept::Phase::Failed) {
            Err(std::io::ErrorKind::StorageFull.into())
        } else {
            self.memory.save(id, text)
        }
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        let _ = self.requested.send(());
        if self.early {
            return Ok(());
        }
        self.release
            .recv()
            .map_err(|_| std::io::Error::other("test ended"))?;
        self.memory.remove(id)
    }
}
#[test]
fn kept_refusal_waits_for_durable_removal_and_catches_an_early_ack() {
    for early in [false, true] {
        let memory = Memory::new(71);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let (requested, requests) = mpsc::channel();
        let (release, permit) = mpsc::channel();
        let shared = ExactApp::new(contract::compile(APP).unwrap());
        shared.set_kept_store(Box::new(RefusedEndStore {
            memory: memory.clone(),
            requested,
            release: permit,
            early,
        }));
        let mut window = Window::new(shared, 1, clock.clone());
        window.action("buy");
        let first = window.work();
        window.engine.deliver_reply(
            &first.capability,
            Reply::Response {
                status: 422,
                headers: vec![],
                body: vec![],
            },
        );
        window.until(|_| requests.try_recv().is_ok());
        if !early {
            assert_eq!(result(&window.engine), "");
            assert!(durable_start(&memory, &first));
            release.send(()).unwrap();
        }
        window.until(|e| result(e) == "error");
        let proof = || {
            assert!(
                !memory
                    .records()
                    .iter()
                    .filter_map(|(_, text)| exact_kept::decode(text))
                    .any(|r| r.phase.open()),
                "failure was told while an open record remained"
            )
        };
        if early {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(proof)).is_err());
        } else {
            proof();
            window.until(|e| !e.kept_storage_waits());
            drop(window);
            let mut relaunched = Window::new(app(APP, &memory), 2, clock);
            relaunched.until(|e| !e.kept_storage_waits());
            assert!(relaunched.engine.released_http().is_empty());
        }
    }
}

struct TurnObserver {
    thanks: exact_plan::ActionsId,
    staged: bool,
    over: Arc<std::sync::atomic::AtomicBool>,
}
impl exact_core_plan::ActionHook for TurnObserver {
    fn markers(&self, action: exact_plan::ActionsId) -> Option<&[u32]> {
        (action == self.thanks).then_some(&[])
    }
    fn eval_marked(
        &mut self,
        plan: &exact_plan::Plan,
        _: exact_plan::ActionsId,
        steps: &[exact_core_eval::Step],
        scope: &mut dyn exact_core_eval::Scope,
        _: &[exact_plan::Value],
        _: &mut Vec<(exact_plan::SlotsId, exact_plan::Value)>,
        _: &mut Vec<String>,
    ) -> Result<(), exact_core_eval::Trap> {
        self.staged = true;
        exact_core_eval::run(steps, plan, scope).map(drop)
    }
    fn commit_concluded(&mut self, refused: bool) {
        if std::mem::take(&mut self.staged) && !refused {
            self.over.store(true, Ordering::SeqCst);
        }
    }
}
struct SeenStore {
    memory: Memory,
    over: Arc<std::sync::atomic::AtomicBool>,
    violation: Arc<std::sync::atomic::AtomicBool>,
    early: bool,
}
impl Records for SeenStore {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        self.memory.load()
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.memory.random()
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        self.memory.remove(id)
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        let mut r = exact_kept::decode(text).unwrap();
        if self.early && r.phase == exact_kept::Phase::Done {
            r.seen = true;
        }
        if r.seen && !self.over.load(Ordering::SeqCst) {
            self.violation.store(true, Ordering::SeqCst);
        }
        self.memory.save(id, &exact_kept::encode(&r))
    }
}
#[test]
fn kept_told_follows_the_turn_and_catches_an_early_seen_record() {
    use std::sync::atomic::AtomicBool;
    for early in [false, true] {
        let memory = Memory::new(73);
        let over = Arc::new(AtomicBool::new(false));
        let violation = Arc::new(AtomicBool::new(false));
        let shared = ExactApp::new(contract::compile(APP).unwrap());
        shared.set_kept_store(Box::new(SeenStore {
            memory: memory.clone(),
            over: over.clone(),
            violation: violation.clone(),
            early,
        }));
        let mut window = Window::new(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
        let thanks = window
            .engine
            .plan
            .actions
            .iter()
            .position(|r| window.engine.plan.str(r.name) == "thanks")
            .unwrap();
        window
            .engine
            .session
            .as_mut()
            .unwrap()
            .set_action_hook(Some(std::rc::Rc::new(std::cell::RefCell::new(
                TurnObserver {
                    thanks: exact_plan::ActionsId(thanks as u32),
                    staged: false,
                    over,
                },
            ))));
        window.action("buy");
        let work = window.work();
        window
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
        window.until(|e| result(e) == "done" && !e.kept_storage_waits());
        assert_eq!(violation.load(Ordering::SeqCst), early);
    }
}

#[test]
fn kept_forget_during_an_attempt_then_send_never_restarts_the_first() {
    let memory = Memory::new(79);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(APP, &memory), 1, clock.clone());
    window.action("buy");
    let first = window.work();
    window.action("forget");
    assert!(window.engine.released_http().is_empty());
    assert_eq!(
        window.engine.deliver_reply(
            &first.capability,
            Reply::Failed {
                kind: FailureKind::Network,
                message: "late".into()
            }
        ),
        Verdict::Accepted
    );
    window.until(|e| !e.kept_storage_waits());
    window.action("buy");
    let second = window.work();
    assert_ne!(first.url, second.url);
    assert_eq!(
        window.engine.deliver_reply(
            &first.capability,
            Reply::Failed {
                kind: FailureKind::Network,
                message: "late".into()
            }
        ),
        Verdict::Cancelled
    );
    window.engine.deliver_reply(
        &second.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    window.until(|e| !e.kept_storage_waits());
    drop(window);
    let mut relaunched = Window::new(app(APP, &memory), 2, clock);
    let repeated = relaunched.work();
    assert_eq!(repeated.url, second.url);
    assert_ne!(repeated.url, first.url);
}

#[test]
fn kept_relaunch_while_waiting_uses_the_same_id() {
    let memory = Memory::new(83);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(APP, &memory), 1, clock.clone());
    first.action("buy");
    let work = first.work();
    first.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Unsent,
            message: "offline".into(),
        },
    );
    first.until(|e| !e.kept_storage_waits());
    assert_eq!(state(&first.engine), "waiting");
    drop(first);
    let mut next = Window::new(app(APP, &memory), 2, clock);
    assert_eq!(next.work().url, work.url);
}

#[test]
fn kept_live_armed_deadline_retries_without_an_app_timer() {
    use exact_engine_api::Deadlines;
    let memory = Memory::new(89);
    let wall = Arc::new(AtomicI64::new(1_800_000_000_000));
    let monotonic = Arc::new(AtomicI64::new(0));
    let mut window = Window::new(app(APP, &memory), 1, wall.clone());
    let sample = monotonic.clone();
    window
        .engine
        .live_clock(Box::new(move || sample.load(Ordering::Relaxed) as f64));
    window.action("buy");
    let work = window.work();
    window.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    let arm = window.engine.armed_deadline().unwrap();
    monotonic.store(1000, Ordering::Relaxed);
    wall.fetch_add(1000, Ordering::Relaxed);
    assert_eq!(window.engine.post_deadline(arm, 1000.), Verdict::Queued);
    while window.engine.run() != Verdict::Idle {}
    assert_eq!(window.work().url, work.url);
}

struct LoadBlocked {
    memory: Memory,
    ready: mpsc::Receiver<()>,
}
impl Records for LoadBlocked {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        self.ready
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| std::io::Error::other("test ended"))?;
        self.memory.load()
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        self.memory.save(id, text)
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        self.memory.remove(id)
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.memory.random()
    }
}
#[test]
fn a_send_waits_until_the_records_are_read() {
    let clock = || Arc::new(AtomicI64::new(1_800_000_000_000));
    let loading = |memory: &Memory| {
        let (release, ready) = mpsc::channel();
        let shared = ExactApp::new(contract::compile(APP).unwrap());
        let memory = memory.clone();
        shared.set_kept_store(Box::new(LoadBlocked { memory, ready }));
        (Window::loading(shared, 1, clock()), release)
    };
    let pending = |w: &Window| {
        let session = w.engine.session.as_ref().unwrap();
        session.mutation_snapshot("bought").unwrap().0 == exact_plan::Value::Bool(true)
    };

    // A second press and the time until the read change nothing: there is one order.
    let memory = Memory::new(101);
    let (mut window, release) = loading(&memory);
    window.action("buy");
    window.action("buy");
    window.advance(1000);
    assert!(pending(&window) && result(&window.engine).is_empty());
    assert!(window.engine.released_http().is_empty() && memory.records().is_empty());
    release.send(()).unwrap();
    let work = window.work();
    assert!(durable_start(&memory, &work));
    assert_eq!(memory.records().len(), 1);
    assert!(pending(&window));

    // `none` takes the send back.
    let memory = Memory::new(103);
    let (mut window, release) = loading(&memory);
    window.action("buy");
    window.action("forget");
    assert!(!pending(&window));
    release.send(()).unwrap();
    window.until(|e| !e.kept_storage_waits());
    assert!(window.engine.released_http().is_empty() && memory.records().is_empty());

    // Records that cannot be read refuse it.
    let (mut window, release) = loading(&Memory::new(107));
    window.action("buy");
    drop(release);
    window.until(|e| result(e) == "storage");
    assert!(!pending(&window) && window.engine.released_http().is_empty());
}
#[test]
fn an_invalid_server_keeps_the_last_answer_and_waits_its_turn_in_a_queue() {
    use exact_plan::Value;
    let source = APP
        .replace("https://shop.example", "{item}")
        .replace("as shape Order", "as shape Order queue")
        .replace(
            "  action buy:",
            "  action valid:\n    send bought = shop.buy(\"https://one.example\")\n  action buy:",
        );
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&source, &memory), 1, clock);
    for (id, during) in [("first", false), ("second", true)] {
        window.action("valid");
        let work = window.work();
        if during {
            window.action("buy");
            let session = window.engine.session.as_ref().unwrap();
            assert_eq!(
                session.mutation_snapshot("bought"),
                Some((Value::Bool(true), Value::NONE))
            );
        }
        let answer = reply(&format!(r#"{{"id":"{id}"}}"#));
        window.engine.deliver_reply(&work.capability, answer);
        if !during {
            window.until(|e| result(e) == "done" && seen(&memory));
            window.action("buy");
        }
        window.until(|e| {
            let session = e.session.as_ref().unwrap();
            session.mutation_snapshot("bought").unwrap().1 != Value::NONE
        });
        assert_eq!(result(&window.engine), "error");
        let session = window.engine.session.as_ref().unwrap();
        assert_eq!(
            session.slot_by_name("bought"),
            Some(&Value::some(Value::Record([Value::str(id)].into())))
        );
        assert_eq!(
            session.mutation_snapshot("bought").unwrap().0,
            Value::Bool(false)
        );
        assert!(window.engine.released_http().is_empty());
    }
}

/// An app whose `result` lists each end that its handlers saw.
fn servers() -> String {
    APP.replace("https://shop.example", "{item}")
        .replace("as shape Order", "as shape Order queue")
        .replace("keep 5m", "keep 5m for owner")
        .replace("component App:", "component App:\n  state owner = \"first\"\n  action away:\n    owner = \"other\"\n  action back:\n    owner = \"first\"\n  action valid:\n    send bought = shop.buy(\"https://one.example\")")
        .replace("result = \"done\"", "result = `${result}done `")
        .replace("result = e.code", "result = `${result}${e.code} `")
}

#[test]
fn a_queued_invalid_server_follows_the_sends_before_it_and_precedes_those_after() {
    for later in [false, true] {
        let memory = Memory::new(17);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let mut window = Window::new(app(&servers(), &memory), 1, clock);
        window.action("valid");
        let first = window.work();
        window.action("buy");
        if later {
            window.action("valid");
        }
        assert_eq!(result(&window.engine), "");
        window
            .engine
            .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
        if later {
            let last = window.work();
            window.until(|e| result(e) == "done error ");
            window
                .engine
                .deliver_reply(&last.capability, reply(r#"{"id":"last"}"#));
            window.until(|e| result(e) == "done error done ");
        } else {
            window.until(|e| {
                let (pending, _) = (e.session.as_ref().unwrap())
                    .mutation_snapshot("bought")
                    .unwrap();
                let told = result(e) == "done error ";
                assert_eq!(pending, exact_plan::Value::Bool(!told));
                told
            });
        }
    }
}

#[test]
fn forgetting_the_queue_drops_a_waiting_invalid_server() {
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&servers(), &memory), 1, clock);
    window.action("valid");
    let first = window.work();
    window.action("buy");
    window.action("forget");
    window
        .engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    window.until(|_| seen(&memory));
    window.action("valid");
    let next = window.work();
    window
        .engine
        .deliver_reply(&next.capability, reply(r#"{"id":"next"}"#));
    window.until(|e| result(e).matches("done").count() == 2);
    assert!(!result(&window.engine).contains("error"));
}

#[test]
fn a_waiting_invalid_server_keeps_its_turn_while_its_owner_is_away() {
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&servers(), &memory), 1, clock);
    window.action("valid");
    let first = window.work();
    window.action("buy");
    window.action("away");
    window
        .engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    window.until(|e| !e.kept_storage_waits());
    assert_eq!(result(&window.engine), "");
    window.action("back");
    window.until(|e| result(e) == "done error ");
}

#[test]
fn an_invalid_server_fails_only_the_kept_write() {
    let source = APP.replace("https://shop.example", "{item}").replace(
        "  action buy:",
        "  state note = \"\"\n  action buy:\n    note = \"ordered\"",
    );
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&source, &memory), 1, clock);
    window.action("buy");
    window.until(|engine| !result(engine).is_empty());
    assert_eq!(result(&window.engine), "error");
    let session = window.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot_by_name("note"),
        Some(&exact_plan::Value::str("ordered"))
    );
    assert!(memory.records().is_empty());
    assert!(window.engine.released_http().is_empty());
}

#[test]
fn kept_an_oversized_request_tells_storage_without_a_record() {
    let source = APP
        .replace("action buy:", "action buy(item: string):")
        .replace("shop.buy(\"ticket\")", "shop.buy(item)");
    let memory = Memory::new(103);
    let mut window = Window::new(
        app(&source, &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    let action = window
        .engine
        .plan
        .actions
        .iter()
        .position(|r| window.engine.plan.str(r.name) == "buy")
        .unwrap();
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .action(
            exact_plan::ActionsId(action as u32),
            &[exact_plan::Value::str(&"x".repeat(exact_kept::LIMIT))],
        )
        .unwrap();
    window.until(|e| result(e) == "storage");
    assert!(window.engine.released_http().is_empty());
    assert!(memory.records().is_empty());
}

#[test]
fn kept_a_reply_turn_can_change_owner_before_told() {
    let source = APP
        .replace("component App:","component App:\n  state owner = \"first\"\n  action back:\n    owner = \"first\"\n    result = \"\"")
        .replace("mutation bought as shape Order","mutation bought as shape Order queue")
        .replace("keep 5m","keep 5m for owner")
        .replace("result = \"done\"","result = \"done\"\n    owner = \"other\"");
    let memory = Memory::new(107);
    let mut window = Window::new(
        app(&source, &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let first = window.work();
    window.action("buy");
    window
        .engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    window.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert!(window.engine.released_http().is_empty());
    assert_eq!(
        window
            .engine
            .session
            .as_ref()
            .unwrap()
            .slot_by_name("bought"),
        Some(&exact_plan::Value::NONE)
    );
    window.action("back");
    window.advance(1000);
    let second = window.work();
    assert_ne!(second.url, first.url);
    assert_eq!(result(&window.engine), "");
    window
        .engine
        .deliver_reply(&second.capability, reply(r#"{"id":"second"}"#));
    window.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert_eq!(
        window
            .engine
            .session
            .as_ref()
            .unwrap()
            .slot_by_name("bought"),
        Some(&exact_plan::Value::NONE)
    );
}

#[test]
fn kept_virtual_clock_retries_without_an_app_timer() {
    let memory = Memory::new(109);
    let mut window = Window::new(app(APP, &memory), 1, Arc::new(AtomicI64::new(0)));
    window.engine.set_kept_epoch(0);
    window.action("buy");
    let first = window.work();
    window.engine.deliver_reply(
        &first.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    assert_eq!(
        window.engine.post(Event::Clock { by_ms: Some(2000.) }),
        Verdict::Queued
    );
    while window.engine.run() != Verdict::Idle {}
    let repeated = window.work();
    assert_eq!(first.url, repeated.url);
    assert!(!window
        .engine
        .cancelled_work()
        .contains(&repeated.capability.ticket()));
    assert_eq!(
        window
            .engine
            .deliver_reply(&repeated.capability, reply(r#"{"id":"order"}"#)),
        Verdict::Accepted
    );
    window.until(|e| result(e) == "done");
}

#[test]
fn kept_two_windows_share_state_and_resume_a_closed_carrier() {
    let memory = Memory::new(61);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let shared = app(APP, &memory);
    let mut first = Window::new(shared.clone(), 1, clock.clone());
    let mut second = Window::new(shared, 2, clock);
    first.action("buy");
    let work = first.work();
    second.action("buy");
    assert!(second.engine.released_http().is_empty());
    assert_eq!(state(&first.engine), state(&second.engine));
    drop(first);
    second.advance(1000);
    let resumed = second.work();
    assert_eq!(resumed.url, work.url);
    second
        .engine
        .deliver_reply(&resumed.capability, reply(r#"{"id":"order"}"#));
    second.until(|e| result(e) == "done");
}

#[test]
fn kept_two_windows_project_the_same_operation_and_answer() {
    let memory = Memory::new(113);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let shared = app(APP, &memory);
    let mut first = Window::new(shared.clone(), 10, clock.clone());
    let mut second = Window::new(shared, 3, clock);
    second.action("buy");
    let work = second.work();
    first.until(|e| state(e) == "sending");
    assert!(first.engine.released_http().is_empty());
    let operation = |e: &CoreEngine| {
        e.session
            .as_ref()
            .unwrap()
            .slot_by_name("@operation:bought")
            .cloned()
    };
    assert_eq!(operation(&first.engine), operation(&second.engine));
    for window in [&first, &second] {
        assert_eq!(
            window
                .engine
                .session
                .as_ref()
                .unwrap()
                .mutation_snapshot("bought")
                .unwrap()
                .0,
            exact_plan::Value::Bool(true)
        );
    }
    assert_eq!(
        second
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#)),
        Verdict::Accepted
    );
    second.until(|e| result(e) == "done" && !e.kept_storage_waits());
    first.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("bought")
            == Some(&exact_plan::Value::some(exact_plan::Value::Record(
                [exact_plan::Value::str("order")].into(),
            )))
    });
    assert_eq!(operation(&first.engine), operation(&second.engine));
    assert_eq!(result(&first.engine), "");
    for window in [&mut first, &mut second] {
        assert_eq!(
            window
                .engine
                .session
                .as_ref()
                .unwrap()
                .mutation_snapshot("bought")
                .unwrap()
                .0,
            exact_plan::Value::Bool(false)
        );
        assert!(window.engine.released_http().is_empty());
    }
}

#[test]
fn kept_reply_classification_uses_status_and_validates_the_answer() {
    let mut ends = [301, 302, 408, 409, 425, 429, 500]
        .map(|status| Reply::Response {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        })
        .to_vec();
    ends.push(reply(r#"{"id":false}"#));
    ends.push(reply("{\"id\":\"cut"));
    ends.push(Reply::Failed {
        kind: FailureKind::Refused,
        message: "a transport refusal is not an HTTP refusal".into(),
    });
    for end in ends {
        let memory = Memory::new(127);
        let mut window = Window::new(
            app(APP, &memory),
            1,
            Arc::new(AtomicI64::new(1_800_000_000_000)),
        );
        window.action("buy");
        let first = window.work();
        assert_eq!(
            window.engine.deliver_reply(&first.capability, end),
            Verdict::Accepted
        );
        window.until(|e| !e.kept_storage_waits());
        assert_eq!(result(&window.engine), "");
        assert_eq!(state(&window.engine), "checking");
        window.advance(1000);
        let next = window.work();
        assert_eq!(next.url, first.url);
        assert_eq!(
            window
                .engine
                .deliver_reply(&next.capability, reply(r#"{"id":"order"}"#)),
            Verdict::Accepted
        );
        window.until(|e| result(e) == "done");
    }
}

#[test]
fn kept_unreadable_closing_payload_stays_untouched() {
    let memory = Memory::new(131);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(&closing(), &memory), 1, clock.clone());
    first.action("buy");
    let _ = first.work();
    drop(first);
    let (id, text) = memory.records().remove(0);
    let mut record = exact_kept::decode(&text).unwrap();
    record.phase = exact_kept::Phase::Closing;
    record.closing = Some("an unreadable closing request".into());
    memory
        .clone()
        .save(&id, &exact_kept::encode(&record))
        .unwrap();
    let before = memory.records();
    let mut next = Window::new(app(&closing(), &memory), 2, clock);
    next.until(|e| !e.kept_storage_waits());
    assert_eq!(state(&next.engine), "");
    assert!(next.engine.released_http().is_empty());
    assert_eq!(memory.records(), before);
}

#[test]
fn kept_inflight_answer_survives_an_account_fence() {
    let source = APP
        .replace("component App:", "component App:\n  state owner = \"first\"\n  action away:\n    owner = \"other\"\n  action back:\n    owner = \"first\"")
        .replace("keep 5m", "keep 5m for owner");
    let memory = Memory::new(137);
    let shared = app(&source, &memory);
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    shared.broadcast_fence(99, "/".into());
    window.engine.sync_auth_fence();
    assert!(window.engine.http_owner(&work.capability).is_none());
    window.action("away");
    assert_eq!(
        window
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#)),
        Verdict::Accepted
    );
    window.until(|e| !e.kept_storage_waits());
    assert_eq!(result(&window.engine), "");
    window.action("back");
    window.until(|e| result(e) == "done");
    assert!(window.engine.released_http().is_empty());
}

#[test]
fn kept_account_fence_retains_the_original_reply_proof() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let shared = app(APP, &Memory::new(139));
    let mut first = Window::new(shared.clone(), 1, clock.clone());
    let mut other = Window::new(app(APP, &Memory::new(149)), 1, clock);
    first.action("buy");
    other.action("buy");
    let work = first.work();
    let mut mismatched = other.work().capability;
    mismatched.record = work.capability.record;
    shared.broadcast_fence(99, "/".into());
    first.engine.sync_auth_fence();
    assert_eq!(
        first
            .engine
            .deliver_reply(&mismatched, reply(r#"{"id":"wrong"}"#)),
        Verdict::StaleGeneration
    );
    assert_eq!(
        first
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#)),
        Verdict::Accepted
    );
    first.until(|e| result(e) == "done");
}

#[test]
fn kept_storage_wake_does_not_retain_the_app_and_catches_a_retaining_waker() {
    for retain in [false, true] {
        let shared = ExactApp::new(contract::compile(APP).unwrap());
        let (release, ready) = mpsc::channel();
        shared.set_kept_store(Box::new(LoadBlocked {
            memory: Memory::new(151),
            ready,
        }));
        let weak = Arc::downgrade(&shared);
        let retained = retain.then(|| shared.clone());
        let (tell, heard) = mpsc::channel();
        shared.register_window(1, None, move || {
            let _ = &retained;
            let _ = tell.send(weak.strong_count());
        });
        release.send(()).unwrap();
        let owners = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        shared.unregister_window(1);
        let caught = std::panic::catch_unwind(|| assert_eq!(owners, 1)).is_err();
        assert_eq!(caught, retain);
    }
}

#[test]
fn kept_clock_rollback_does_not_extend_an_inflight_timeout() {
    use exact_engine_api::Deadlines;
    let memory = Memory::new(157);
    let wall = Arc::new(AtomicI64::new(1_800_000_000_000));
    let elapsed = Arc::new(AtomicI64::new(0));
    let mut window = Window::new(app(APP, &memory), 1, wall.clone());
    let sample = elapsed.clone();
    window
        .engine
        .live_clock(Box::new(move || sample.load(Ordering::Relaxed) as f64));
    window.action("buy");
    let work = window.work();
    let arm = window.engine.armed_deadline().unwrap();
    assert_eq!(arm.time.at_ms, 60_000.);
    elapsed.store(60_000, Ordering::Relaxed);
    wall.fetch_sub(3_600_000, Ordering::Relaxed);
    assert_eq!(window.engine.post_deadline(arm, 60_000.), Verdict::Queued);
    while window.engine.run() != Verdict::Idle {}
    window.until(|e| state(e) == "lost");
    assert!(window.engine.released_http().is_empty());
    assert_eq!(window.engine.request_limit(&work.capability), None);
}

#[test]
fn released_app_gives_up_its_folder_and_later_sends_fail_storage() {
    for release in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("operations");
        let plan = contract::compile(APP).unwrap();
        let first = ExactApp::new(plan.clone());
        first.set_kept_folder(&folder);
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let mut old = Window::new(first.clone(), 1, clock.clone());
        if release {
            first.release_kept();
        }
        let next = ExactApp::new(plan);
        next.set_kept_folder(&folder);
        let mut recovered = Window::new(next.clone(), 2, clock);
        if release {
            recovered.until(|_| {
                next.kept_mutations
                    .0
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .launched
            });
        }
        recovered.action("buy");
        if release {
            let request = recovered.work();
            assert!(request.url.contains("/orders/"));
            old.action("buy");
            old.until(|e| {
                e.session.as_ref().unwrap().slot_by_name("result")
                    == Some(&exact_plan::Value::str("storage"))
            });
            assert!(old.engine.released_http().is_empty());
        } else {
            recovered.until(|e| {
                e.session.as_ref().unwrap().slot_by_name("result")
                    == Some(&exact_plan::Value::str("storage"))
            });
            assert!(recovered.engine.released_http().is_empty());
        }
    }
}

#[test]
fn releasing_kept_storage_does_not_wait_for_its_worker() {
    struct Held {
        memory: Memory,
        entered: mpsc::Sender<std::thread::ThreadId>,
        release: mpsc::Receiver<()>,
        left: mpsc::Sender<()>,
    }
    impl Records for Held {
        fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
            self.memory.load()
        }
        fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
            self.memory.save(id, text)
        }
        fn remove(&mut self, id: &str) -> std::io::Result<()> {
            self.memory.remove(id)
        }
        fn random(&mut self) -> std::io::Result<[u8; 16]> {
            self.memory.random()
        }
    }
    impl Drop for Held {
        fn drop(&mut self) {
            self.entered.send(std::thread::current().id()).unwrap();
            self.release.recv_timeout(Duration::from_secs(10)).unwrap();
            self.left.send(()).unwrap();
        }
    }
    for synchronous in [true, false] {
        let app = ExactApp::new(contract::compile(APP).unwrap());
        let (entered, dropping) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let (left, stopped) = mpsc::channel();
        app.set_kept_store(Box::new(Held {
            memory: Memory::new(11),
            entered,
            release: released,
            left,
        }));
        let _window = Window::new(app.clone(), 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
        let (returned, result) = mpsc::channel();
        let caller = std::thread::spawn(move || {
            if synchronous {
                drop(app.kept_mutations.0.lock().unwrap().take());
            } else {
                app.release_kept();
            }
            returned.send(()).unwrap();
        });
        let worker = dropping.recv_timeout(Duration::from_secs(5)).unwrap();
        let returned = result.recv_timeout(Duration::from_secs(1));
        release.send(()).unwrap();
        stopped.recv_timeout(Duration::from_secs(5)).unwrap();
        caller.join().unwrap();
        assert_ne!(worker, std::thread::current().id());
        assert_eq!(returned.is_ok(), !synchronous, "release waits for storage");
    }
}

#[path = "kept_mutations_revision_tests.rs"]
mod revision;

#[path = "kept_mutations_review_tests.rs"]
mod review;

#[path = "kept_mutations_reset_tests.rs"]
mod reset;

#[path = "kept_mutations_retry_tests.rs"]
mod retry;
