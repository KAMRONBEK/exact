use super::*;

struct Unready {
    ready: Arc<std::sync::atomic::AtomicBool>,
    loaded: mpsc::Sender<bool>,
    memory: Memory,
}
impl Records for Unready {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        let result = if self.ready.load(Ordering::SeqCst) {
            self.memory.load()
        } else {
            Err(std::io::ErrorKind::PermissionDenied.into())
        };
        self.loaded.send(result.is_ok()).unwrap();
        result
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
fn a_press_retries_an_unreadable_store_now() {
    for sends in [false, true] {
        let memory = Memory::new(383);
        let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (loaded, reads) = mpsc::channel();
        let source = APP.replace("  action buy:", "  action wake:\n    result = \"pressed\"\n  action buy:")
            .replace("    text result", "    column:\n      text result\n      button \"Buy\" testId=\"buy\" press=buy\n      button \"Wake\" testId=\"wake\" press=wake");
        let shared = ExactApp::new(contract::compile(&source).unwrap());
        shared.set_kept_store(Box::new(Unready {
            memory: memory.clone(),
            ready: ready.clone(),
            loaded,
        }));
        let mut w = Window::new(
            shared.clone(),
            1,
            Arc::new(AtomicI64::new(1_800_000_000_000)),
        );
        assert!(!reads.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(!reads.recv_timeout(Duration::from_secs(5)).unwrap());
        ready.store(true, Ordering::SeqCst);
        let Answered::Node(Some(node)) = w
            .engine
            .sync(Question::Find {
                test_id: if sends { "buy" } else { "wake" }.into(),
            })
            .unwrap()
        else {
            panic!("press is missing")
        };
        assert_eq!(w.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(w.engine.run(), Verdict::Accepted);
        assert!(reads
            .recv_timeout(Duration::from_millis(1500))
            .expect("the press does not restart the read"));
        w.until(|_| {
            shared
                .kept_mutations
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|r| r.launched)
        });
        w.action("buy");
        assert!(durable_start(&memory, &w.work()));
    }
}

const SHOWN: &str = "  source orders() -> Order:\n    get \"/orders\"\n";
fn refreshing() -> String {
    APP.replace("component App:", &format!("{SHOWN}component App:"))
        .replace(
            "  state result",
            "  resource shown = shop.orders() as shape Order else empty(id=\"\")\n  state result",
        )
        .replace("    keep 5m", "    keep 5m\n    refreshes shown")
        .replace("    text result", "    text `${result} ${shown.id}`")
}

/// The server may have applied a lost write, so only another read can show it.
#[test]
fn a_lost_operation_asks_its_resources_again() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut w = Window::new(app(&refreshing(), &Memory::new(7)), 1, clock);
    let first = w.work();
    assert_eq!(first.method, "GET");
    w.engine
        .deliver_reply(&first.capability, reply(r#"{"id":"old"}"#));
    w.action("buy");
    let buy = w.work();
    let unanswered = Reply::Failed {
        kind: FailureKind::Network,
        message: "lost".into(),
    };
    w.engine.deliver_reply(&buy.capability, unanswered);
    w.action("forget");
    w.until(|e| state(e) == "lost");
    assert_eq!(w.work().method, "GET");
    assert_eq!(result(&w.engine), "", "a lost operation ran a handler");
}

fn refusal() -> Reply {
    Reply::Response {
        status: 422,
        headers: vec![],
        body: vec![],
    }
}

#[test]
fn a_new_send_clears_the_refusal_of_the_last_one() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let source = APP
        .replace(
            "  view:",
            r#"  derive problem = failed(bought) ? (failure(bought)?.code ?? "missing") : ""
  view:"#,
        )
        .replace("    text result", "    text problem");
    let mut w = Window::new(app(&source, &Memory::new(11)), 1, clock);
    let problem = |w: &Window| {
        let session = w.engine.session.as_ref().unwrap();
        session.derive_by_name("problem").unwrap().clone()
    };
    w.action("buy");
    let refused = w.work();
    w.engine.deliver_reply(&refused.capability, refusal());
    w.until(|e| result(e) == "error");
    assert_eq!(problem(&w), exact_plan::Value::str("error"));
    w.action("buy");
    assert_eq!(problem(&w), exact_plan::Value::str(""));
    w.work();
    assert_eq!(problem(&w), exact_plan::Value::str(""));
}

/// An ignored press or a second `none` changes no operation, so nothing would correct the flag.
#[test]
fn an_open_operation_stays_pending_through_presses_it_ignores() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut w = Window::new(app(&closing(), &Memory::new(13)), 1, clock);
    w.action("buy");
    w.work();
    for (press, phase) in [
        ("buy", "sending"),
        ("forget", "closing"),
        ("forget", "closing"),
        ("buy", "closing"),
    ] {
        w.action(press);
        assert_eq!(state(&w.engine), phase, "{press}");
        let session = w.engine.session.as_ref().unwrap();
        let (pending, _) = session.mutation_snapshot("bought").unwrap();
        assert_eq!(pending, exact_plan::Value::Bool(true), "{press} {phase}");
    }
}

/// The answer of the first send lands while the second is open, and leaves with its operation.
#[test]
fn a_refusal_in_a_queue_stays_visible() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let source = APP.replace("as shape Order\n", "as shape Order queue\n");
    let memory = Memory::new(19);
    let mut w = Window::new(app(&source, &memory), 1, clock);
    w.action("buy");
    w.action("buy");
    let first = w.work();
    w.engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    let second = w.work();
    w.engine.deliver_reply(&second.capability, refusal());
    w.until(|e| {
        let bought = e.session.as_ref().unwrap().slot_by_name("bought");
        result(e) == "error" && bought == Some(&exact_plan::Value::NONE)
    });
    let session = w.engine.session.as_ref().unwrap();
    let (pending, failure) = session.mutation_snapshot("bought").unwrap();
    assert_eq!(pending, exact_plan::Value::Bool(false));
    assert_ne!(failure, exact_plan::Value::NONE);
}

#[test]
fn an_invalid_send_leaves_the_answer_in_place_during_the_action() {
    let memory = Memory::new(31);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    // A later projection can restore the answer, so catch its absence in the send turn.
    let source = servers().replace(
        "  view:\n    text result",
        r#"  derive guard = result == "done " && (bought?.id ?? "") == "" ? 1 / 0 : 1
  view:
    text guard"#,
    );
    let mut w = Window::new(app(&source, &memory), 1, clock);
    w.action("valid");
    let first = w.work();
    w.engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    w.until(|e| result(e) == "done " && seen(&memory));
    w.action("buy");
    w.until(|e| result(e) == "done error ");
    assert!(w.engine.released_http().is_empty());
}

#[test]
fn an_ignored_send_preserves_the_value_assigned_by_the_action() {
    use exact_plan::Value;
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let source = APP.replace(
        "  action buy:",
        r#"  action again:
    bought = some(Order(id="local"))
    send bought = shop.buy("other")
  action buy:"#,
    );
    let mut w = Window::new(app(&source, &Memory::new(37)), 1, clock);
    w.action("buy");
    let first = w.work();
    w.action("again");
    let session = w.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot_by_name("bought"),
        Some(&Value::some(Value::Record([Value::str("local")].into())))
    );
    assert!(w.engine.released_http().is_empty());
    w.engine
        .deliver_reply(&first.capability, reply(r#"{"id":"first"}"#));
    w.until(|e| result(e) == "done");
}

#[test]
fn an_unseen_answer_that_no_longer_decodes_refreshes_without_a_handler() {
    let now = 1_800_000_000_000;
    let mut memory = Memory::new(47);
    let old = APP.replace("id: string", "id: number");
    let mut previous = Window::new(app(&old, &memory), 1, Arc::new(AtomicI64::new(now)));
    previous.action("buy");
    let buy = previous.work();
    previous
        .engine
        .deliver_reply(&buy.capability, reply(r#"{"id":7}"#));
    previous.until(|_| seen(&memory));
    drop(previous);
    let mut record = exact_kept::decode(&memory.records()[0].1).unwrap();
    // Relaunch after saving the answer but before acknowledging its handler.
    record.seen = false;
    memory
        .save(&record.id, &exact_kept::encode(&record))
        .unwrap();
    let (release, ready) = mpsc::channel();
    let shared = ExactApp::new(contract::compile(&refreshing()).unwrap());
    shared.set_kept_store(Box::new(LoadBlocked { memory, ready }));
    let mut w = Window::loading(shared, 1, Arc::new(AtomicI64::new(now)));
    let first = w.work();
    assert_eq!(first.method, "GET");
    w.engine
        .deliver_reply(&first.capability, reply(r#"{"id":"old"}"#));
    release.send(()).unwrap();
    w.until(|e| state(e) == "lost" && !e.kept_storage_waits());
    assert_eq!(w.work().method, "GET");
    assert_eq!(result(&w.engine), "");
}

fn failed(w: &Window) -> bool {
    let session = w.engine.session.as_ref().unwrap();
    session.mutation_snapshot("bought").unwrap().1 != exact_plan::Value::NONE
}

#[test]
fn losing_the_next_queued_write_preserves_the_refusal() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let source = APP.replace("as shape Order\n", "as shape Order queue\n");
    let mut w = Window::new(app(&source, &Memory::new(83)), 1, clock);
    w.action("buy");
    w.action("buy");
    let first = w.work();
    w.engine.deliver_reply(&first.capability, refusal());
    w.until(|e| result(e) == "error");
    let second = w.work();
    assert!(failed(&w), "missing refusal before loss");
    w.engine.deliver_reply(
        &second.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    w.advance(300_001);
    w.until(|e| state(e) == "lost" && !e.kept_storage_waits());
    assert!(failed(&w), "lost reply cleared refusal");
}

#[test]
fn a_retry_in_another_window_replaces_the_error_and_shows_its_answer() {
    use exact_plan::Value;
    for poll_during in [true, false] {
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let memory = Memory::new(127);
        let shared = app(&servers(), &memory);
        let mut first = Window::new(shared.clone(), 1, clock.clone());
        let mut other = Window::new(shared, 2, clock);
        first.action("valid");
        let work = first.work();
        let receipt = || reply(r#"{"id":"order"}"#);
        first.engine.deliver_reply(&work.capability, receipt());
        first.until(|e| result(e) == "done " && seen(&memory));
        first.action("buy");
        first.until(|e| result(e) == "done error ");
        let order = Value::some(Value::Record([Value::str("order")].into()));
        let slot = |w: &Window| {
            let session = w.engine.session.as_ref().unwrap();
            session.slot_by_name("bought").unwrap().clone()
        };
        assert_eq!(slot(&first), order);
        assert!(failed(&first));

        other.action("valid");
        let second = other.work();
        if poll_during {
            first.until(|e| state(e) == "sending");
            assert!(!failed(&first));
            assert_eq!(slot(&first), Value::NONE);
        }
        other.engine.deliver_reply(&second.capability, receipt());
        other.until(|e| result(e) == "done " && !e.kept_storage_waits());
        first.engine.poll_kept();
        assert_eq!(slot(&first), order);
        assert!(!failed(&first));
    }
}
