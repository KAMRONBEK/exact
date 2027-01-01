use super::*;

#[test]
fn kept_mutations_have_independent_owners() {
    let source = format!("type Account = {{ subject: string }}\n{APP}").replace("component App:", "component App:\n  state account = Account(subject=\"\")\n  action signIn:\n    account = Account(subject=\"alice\")\n  action signOut:\n    account = Account(subject=\"\")\n  mutation publicOrder as shape Order\n    keep 1d for none\n  action buyPublic:\n    send publicOrder = shop.buy(\"public\")")
        .replace("keep 5m\n    then", "keep 5m for account.subject\n    then");
    let memory = Memory::new(163);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&source, &memory), 1, clock);
    for signed_in in [true, false] {
        window.action(if signed_in { "signIn" } else { "signOut" });
        window.action("buy");
        let private = window.work();
        window.action("buyPublic");
        let public = window.work();
        let rows: Vec<_> = memory
            .records()
            .iter()
            .filter_map(|(_, t)| exact_kept::decode(t))
            .collect();
        let owner = if signed_in { "alice" } else { "" };
        assert!(rows
            .iter()
            .any(|r| r.mutation == "bought" && r.owner == owner && private.url.contains(&r.id)));
        assert!(rows.iter().any(|r| r.mutation == "publicOrder"
            && r.owner.is_empty()
            && public.url.contains(&r.id)));
        for work in [private, public] {
            assert_eq!(
                window
                    .engine
                    .deliver_reply(&work.capability, reply(r#"{"id":"ok"}"#)),
                Verdict::Accepted
            );
        }
        window.until(|e| !e.kept_storage_waits());
    }
}

#[test]
fn kept_turn_forgets_before_told() {
    let memory = Memory::new(167);
    let source = APP.replace("result = \"done\"", "result = \"done\"\n    bought = none");
    let shared = ExactApp::new(contract::compile(&source).unwrap());
    let violation = Arc::new(std::sync::atomic::AtomicBool::new(false));
    shared.set_kept_store(Box::new(SeenStore {
        memory: memory.clone(),
        over: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        violation: violation.clone(),
        early: false,
    }));
    let mut window = Window::new(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
    window.action("buy");
    let work = window.work();
    window
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"ok"}"#));
    window.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert!(window.engine.released_http().is_empty());
    assert!(memory.records().is_empty());
    assert!(
        !violation.load(Ordering::SeqCst),
        "Told saved seen before the turn's Forget"
    );
}

#[test]
fn kept_incompatible_saved_answer_stays_lost_with_its_id() {
    let memory = Memory::new(173);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(app(APP, &memory), 1, clock.clone());
    first.action("buy");
    let work = first.work();
    first
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
    first.until(|e| result(e) == "done" && !e.kept_storage_waits());
    let before = memory.records();
    drop(first);
    let mut next = Window::new(
        app(&APP.replace("id: string", "id: number"), &memory),
        2,
        clock,
    );
    next.until(|e| !e.kept_storage_waits());
    assert_eq!(state(&next.engine), "lost");
    assert_eq!(memory.records(), before);
    assert!(next.engine.released_http().is_empty());
}

struct ReadFails {
    memory: Memory,
    readable: Arc<std::sync::atomic::AtomicBool>,
}
impl Records for ReadFails {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        if !self.readable.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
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
fn kept_failed_load_refuses_send_then_retries_the_whole_store() {
    let memory = Memory::new(179);
    let readable = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    shared.set_kept_store(Box::new(ReadFails {
        memory: memory.clone(),
        readable: readable.clone(),
    }));
    let mut window = Window::loading(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    window.until(|e| result(e) == "storage");
    assert!(window.engine.released_http().is_empty());
    assert!(memory.records().is_empty());
    readable.store(true, Ordering::Relaxed);
    window.until(|_| {
        shared
            .kept_mutations
            .0
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .launched
    });
    window.action("buy");
    assert!(durable_start(&memory, &window.work()));
}

#[test]
fn kept_calls_outlive_machine_deadlines_but_have_a_timeout() {
    let source = closing()
        .replace("keep 5m", "keep 1s")
        .replace("within 30d", "within 10s");
    let memory = Memory::new(181);
    let mut window = Window::new(
        app(&source, &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window.advance(3000);
    assert_eq!(window.engine.request_limit(&work.capability), Some(60_000));
    window.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    let close = window.work();
    assert_eq!(window.engine.request_limit(&close.capability), Some(60_000));
    window.advance(60_000);
    window.until(|e| state(e) == "lost");
    assert!(window.engine.released_http().is_empty());
}

#[test]
fn kept_old_credentials_cannot_leave_after_an_owner_change() {
    let source = APP
        .replace(
            "component App:",
            "component App:\n  state owner = \"alice\"\n  action away:\n    owner = \"bob\"",
        )
        .replace("keep 5m", "keep 5m for owner");
    let mut window = Window::new(
        app(&source, &Memory::new(191)),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    assert!(window.engine.http_owner(&work.capability).is_some());
    window.action("away");
    assert!(window.engine.http_owner(&work.capability).is_none());
    assert_eq!(
        window
            .engine
            .deliver_reply(&work.capability, reply(r#"{"id":"ok"}"#)),
        Verdict::Accepted
    );
}

#[test]
fn kept_timer_never_arms_more_than_a_day() {
    use exact_engine_api::Deadlines;
    let source = APP
        .replace(
            "component App:",
            "component App:\n  state owner = \"alice\"\n  action away:\n    owner = \"bob\"",
        )
        .replace("keep 5m", "keep 30d for owner");
    let mut window = Window::new(
        app(&source, &Memory::new(193)),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    window.action("away");
    window.until(|e| !e.kept_storage_waits());
    let arm = window.engine.armed_deadline().unwrap();
    assert_eq!(arm.time.at_ms, 86_400_000.);
}

#[test]
fn kept_pending_in_a_second_window_blocks_send_before_the_tell_turn() {
    let memory = Memory::new(197);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(DoneHeld {
        memory: memory.clone(),
        ready: Some(ready),
    }));
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(shared.clone(), 1, clock.clone());
    let mut second = Window::new(shared, 2, clock);
    first.action("buy");
    let work = first.work();
    first
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"ok"}"#));
    release.send(()).unwrap();
    second.until(|e| !e.kept_storage_waits());
    assert_eq!(result(&first.engine), "");
    second.action("buy");
    assert!(second.engine.released_http().is_empty());
    first.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert_eq!(memory.records().len(), 1);
}

#[test]
fn kept_unauthorized_is_refused_without_repeating() {
    let memory = Memory::new(199);
    let mut window = Window::new(
        app(APP, &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window.engine.deliver_reply(
        &work.capability,
        Reply::Response {
            status: 401,
            headers: Vec::new(),
            body: Vec::new(),
        },
    );
    window.until(|e| result(e) == "error" && !e.kept_storage_waits());
    window.advance(60_000);
    assert!(window.engine.released_http().is_empty());
}

pub(super) struct DoneHeld {
    pub(super) memory: Memory,
    pub(super) ready: Option<mpsc::Receiver<()>>,
}
impl Records for DoneHeld {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        self.memory.load()
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        if exact_kept::decode(text).unwrap().phase == exact_kept::Phase::Done {
            if let Some(ready) = self.ready.take() {
                ready
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(|_| std::io::Error::other("test ended"))?;
            }
        }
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
fn kept_long_call_timeout_uses_day_sized_timer_ticks() {
    use exact_engine_api::Deadlines;
    let source = APP.replace("    post", "    timeout 2147483647\n    post");
    let mut window = Window::new(
        app(&source, &Memory::new(211)),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    assert_eq!(
        window.engine.armed_deadline().unwrap().time.at_ms,
        86_400_000.
    );
    window.advance(86_400_000);
    assert_eq!(
        window.engine.request_limit(&work.capability),
        Some(2_147_483_647)
    );
}

#[test]
fn kept_closing_call_uses_its_own_source_timeout() {
    let source = closing().replace(
        "  source close() -> Order?:",
        "  source close() -> Order?:\n    timeout 4000",
    );
    let mut window = Window::new(
        app(&source, &Memory::new(223)),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    window.action("forget");
    let close = window.work();
    assert_eq!(window.engine.request_limit(&close.capability), Some(4000));
    window.advance(4000);
    assert_eq!(window.engine.request_limit(&close.capability), None);
}

#[test]
fn kept_pending_blocks_send_when_storage_tells_in_the_same_poll() {
    let memory = Memory::new(227);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(DoneHeld {
        memory: memory.clone(),
        ready: Some(ready),
    }));
    let mut window = Window::new(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
    window.action("buy");
    let work = window.work();
    window
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"ok"}"#));
    window.wakes.try_iter().for_each(drop);
    release.send(()).unwrap();
    window.wakes.recv_timeout(Duration::from_secs(5)).unwrap();
    window.action("buy");
    window.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert!(
        window.engine.released_http().is_empty(),
        "pending admitted another request before the Tell turn"
    );
    assert_eq!(memory.records().len(), 1);
}

#[test]
fn a_reply_that_switches_owner_leaves_the_invalid_server_for_the_returning_owner() {
    let source = servers().replace("action thanks:", "action thanks:\n    owner = \"other\"");
    let memory = Memory::new(17);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut window = Window::new(app(&source, &memory), 1, clock);
    window.action("valid");
    let first = window.work();
    window.action("buy");
    window
        .engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    window.until(|e| seen(&memory) && !e.kept_storage_waits());
    assert_eq!(result(&window.engine), "done ");
    window.action("back");
    assert_eq!(result(&window.engine), "done error ");
}

#[test]
fn a_failed_save_wakes_the_window_for_the_next_invalid_server() {
    let memory = Memory::new(17);
    memory.fail(true);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let source = servers().replace(
        "  action buy:",
        "  action buy:\n    send bought = shop.buy(\"https://one.example\")",
    );
    let mut window = Window::new(app(&source, &memory), 1, clock);
    window.action("buy");
    while result(&window.engine).is_empty() {
        window.wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        window.engine.poll_kept();
    }
    assert_eq!(result(&window.engine), "storage ");
    window
        .wakes
        .try_recv()
        .expect("wake for the queued failure");
    window.engine.poll_kept();
    assert_eq!(result(&window.engine), "storage error ");
    assert!(window.engine.released_http().is_empty());
    assert!(memory.records().is_empty());
}
