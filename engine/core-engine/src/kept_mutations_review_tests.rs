use super::*;

fn missing_store(attached: bool) {
    let plan = contract::compile(APP).unwrap();
    let mut engine = crate::failure_tests::grid_engine(&plan, 1, 640.);
    if attached {
        engine.attach_app(ExactApp::new(plan), true, || {});
    }
    engine.open("/").unwrap();
    let (_, wakes) = mpsc::channel();
    let mut window = Window {
        engine,
        wakes,
        clock: Arc::new(AtomicI64::new(1_800_000_000_000)),
    };
    for _ in 0..2 {
        window.action("buy");
        assert_eq!(result(&window.engine), "storage");
        assert_eq!(
            window
                .engine
                .session
                .as_ref()
                .unwrap()
                .slot_by_name("@operation:bought"),
            Some(&exact_plan::Value::NONE)
        );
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
fn review_no_app_fails_the_send_with_storage() {
    missing_store(false);
}

#[test]
fn review_no_store_fails_the_send_with_storage() {
    missing_store(true);
}

fn owned() -> String {
    APP.replace("component App:", "component App:\n  state who = \"alice\"\n  action alice:\n    who = \"alice\"\n  action bob:\n    who = \"bob\"\n  action cancelOut:\n    who = \"\"\n    bought = none\n  action cancelToBob:\n    who = \"bob\"\n    bought = none\n  action sendOut:\n    send bought = shop.buy(\"ticket\")\n    who = \"\"")
        .replace("keep 5m", "keep 5m for who")
}
fn unsent(window: &mut Window, work: &Work<Capability>) {
    assert_eq!(
        window.engine.deliver_reply(
            &work.capability,
            Reply::Failed {
                kind: FailureKind::Unsent,
                message: "nothing left".into()
            }
        ),
        Verdict::Accepted
    );
    window.until(|e| !e.kept_storage_waits());
}
fn cancel_departing_owner(cancel: &str) {
    let memory = Memory::new(233);
    let mut window = Window::new(
        app(&owned(), &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("bob");
    window.action("buy");
    let bob = window.work();
    unsent(&mut window, &bob);
    window.action("alice");
    window.action("buy");
    let alice = window.work();
    unsent(&mut window, &alice);
    window.action(cancel);
    window.until(|e| !e.kept_storage_waits());
    let records: Vec<_> = memory
        .records()
        .iter()
        .filter_map(|(_, t)| exact_kept::decode(t))
        .collect();
    assert!(
        !records.iter().any(|r| r.owner == "alice"),
        "the departing owner's order survives its cancel"
    );
    assert!(
        records.iter().any(|r| r.owner == "bob"),
        "the next owner's order was canceled"
    );
    window.action("alice");
    window.advance(1000);
    assert!(window.engine.released_http().is_empty());
    window.action("bob");
    assert_eq!(window.work().url, bob.url);
}
#[test]
fn review_intents_cancel_before_sign_out() {
    cancel_departing_owner("cancelOut");
}
#[test]
fn review_intents_cancel_before_changing_person() {
    cancel_departing_owner("cancelToBob");
}
#[test]
fn review_intents_send_before_sign_out() {
    let memory = Memory::new(239);
    let mut window = Window::new(
        app(&owned(), &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("sendOut");
    window.until(|e| !e.kept_storage_waits());
    assert!(memory
        .records()
        .iter()
        .filter_map(|(_, t)| exact_kept::decode(t))
        .all(|r| r.owner == "alice"));
    window.action("alice");
    assert!(durable_start(&memory, &window.work()));
}

fn settle_pair(alice: &mut Window, bob: &mut Window) {
    for _ in 0..32 {
        alice.engine.poll_kept();
        bob.engine.poll_kept();
        if result(&alice.engine) == "done"
            && result(&bob.engine) == "done"
            && !alice.engine.kept_storage_waits()
            && !bob.engine.kept_storage_waits()
        {
            return;
        }
        alice.wakes.recv_timeout(Duration::from_millis(100)).ok();
        bob.wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    panic!("the two owners exceeded 32 turns");
}
fn bought_id(engine: &CoreEngine) -> String {
    match engine.session.as_ref().unwrap().slot_by_name("bought") {
        Some(exact_plan::Value::Option(Some(value))) => match value.as_ref() {
            exact_plan::Value::Record(fields) => fields[0].as_str().unwrap().into(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
#[test]
fn review_windows_keep_separate_owners_and_stop_waking() {
    let memory = Memory::new(241);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let shared = app(&owned(), &memory);
    let mut alice = Window::new(shared.clone(), 1, clock.clone());
    let mut bob = Window::new(shared, 2, clock.clone());
    bob.action("bob");
    alice.action("buy");
    let a = alice.work();
    bob.action("buy");
    let b = bob.work();
    alice
        .engine
        .deliver_reply(&a.capability, reply(r#"{"id":"alice"}"#));
    bob.engine
        .deliver_reply(&b.capability, reply(r#"{"id":"bob"}"#));
    settle_pair(&mut alice, &mut bob);
    assert_eq!(bought_id(&alice.engine), "alice");
    assert_eq!(bought_id(&bob.engine), "bob");
    alice.wakes.try_iter().for_each(drop);
    bob.wakes.try_iter().for_each(drop);
    for _ in 0..16 {
        alice.engine.sync_auth_fence();
        bob.engine.sync_auth_fence();
    }
    assert_eq!(
        alice.wakes.try_iter().count() + bob.wakes.try_iter().count(),
        0,
        "owners wake each other without end"
    );
    drop(alice);
    drop(bob);
    let shared = app(&owned(), &memory);
    let mut alice = Window::new(shared.clone(), 3, clock.clone());
    let mut bob = Window::new(shared, 4, clock);
    bob.action("bob");
    alice.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("bought") != Some(&exact_plan::Value::NONE)
    });
    bob.until(|e| {
        e.session.as_ref().unwrap().slot_by_name("bought") != Some(&exact_plan::Value::NONE)
    });
    assert!(alice.engine.released_http().is_empty());
    assert!(bob.engine.released_http().is_empty());
    assert_eq!(bought_id(&alice.engine), "alice");
    assert_eq!(bought_id(&bob.engine), "bob");
}

fn send_and_forget(queue: bool) {
    for forget_first in [false, true] {
        let statements = if forget_first {
            "bought = none\n    send bought = shop.buy(\"ticket\")"
        } else {
            "send bought = shop.buy(\"ticket\")\n    bought = none"
        };
        let source = APP
            .replace("send bought = shop.buy(\"ticket\")", statements)
            .replace(
                "mutation bought as shape Order",
                if queue {
                    "mutation bought as shape Order queue"
                } else {
                    "mutation bought as shape Order"
                },
            );
        let memory = Memory::new(251);
        let mut window = Window::new(
            app(&source, &memory),
            1,
            Arc::new(AtomicI64::new(1_800_000_000_000)),
        );
        window.action("buy");
        window.until(|e| !e.kept_storage_waits());
        if forget_first {
            assert!(durable_start(&memory, &window.work()));
        } else {
            assert!(window.engine.released_http().is_empty());
            assert!(memory.records().is_empty());
        }
    }
}
#[test]
fn review_send_and_forget_follow_source_order() {
    send_and_forget(false);
}
#[test]
fn review_send_and_forget_in_a_queue_follow_source_order() {
    send_and_forget(true);
}

struct RefuseHandler(Arc<std::sync::atomic::AtomicUsize>);
impl exact_core_plan::ActionHook for RefuseHandler {
    fn commit_concluded(&mut self, _: bool) {}
    fn markers(&self, _: exact_plan::ActionsId) -> Option<&[u32]> {
        Some(&[])
    }
    fn eval_marked(
        &mut self,
        _: &exact_plan::Plan,
        _: exact_plan::ActionsId,
        _: &[exact_core_eval::Step],
        _: &mut dyn exact_core_eval::Scope,
        _: &[exact_plan::Value],
        _: &mut Vec<(exact_plan::SlotsId, exact_plan::Value)>,
        _: &mut Vec<String>,
    ) -> Result<(), exact_core_eval::Trap> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(exact_core_eval::Trap::Malformed { pc: 0 })
    }
}
#[test]
fn review_refused_reply_handlers_are_logged_once() {
    for answer in [
        reply(r#"{"id":"ok"}"#),
        Reply::Response {
            status: 422,
            headers: vec![],
            body: vec![],
        },
    ] {
        let memory = Memory::new(257);
        let shared = ExactApp::new(contract::compile(APP).unwrap());
        let (release, ready) = mpsc::channel();
        shared.set_kept_store(Box::new(super::revision::DoneHeld {
            memory: memory.clone(),
            ready: Some(ready),
        }));
        let mut window = Window::new(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)));
        window.action("buy");
        let work = window.work();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        window
            .engine
            .session
            .as_mut()
            .unwrap()
            .set_action_hook(Some(std::rc::Rc::new(std::cell::RefCell::new(
                RefuseHandler(calls.clone()),
            ))));
        window.engine.deliver_reply(&work.capability, answer);
        release.send(()).unwrap();
        window.until(|e| calls.load(Ordering::SeqCst) > 0 && !e.kept_storage_waits());
        assert_eq!(
            window.engine.log.refused.len(),
            1,
            "the kept reply lost its handler refusal"
        );
        assert!(
            window.engine.log.refused[0].0 < window.engine.next_turn_index(),
            "the refusal names no recorded turn"
        );
        for _ in 0..4 {
            window.engine.poll_kept();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn review_relaunch_routes_each_order_to_its_owner() {
    let memory = Memory::new(269);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut before = Window::new(app(&owned(), &memory), 1, clock.clone());
    before.action("buy");
    let saved = before.work();
    unsent(&mut before, &saved);
    drop(before);
    let source = owned().replacen("state who = \"alice\"", "state who = \"bob\"", 1);
    let shared = app(&source, &memory);
    let mut bob = Window::new(shared.clone(), 2, clock.clone());
    assert!(
        bob.engine.released_http().is_empty(),
        "Bob received Alice's saved request"
    );
    bob.action("buy");
    let b = bob.work();
    let mut alice = Window::new(shared, 3, clock);
    alice.action("alice");
    let a = alice.work();
    assert_eq!(a.url, saved.url);
    assert_ne!(a.url, b.url);
    alice
        .engine
        .deliver_reply(&a.capability, reply(r#"{"id":"alice"}"#));
    bob.engine
        .deliver_reply(&b.capability, reply(r#"{"id":"bob"}"#));
    settle_pair(&mut alice, &mut bob);
    assert_eq!(bought_id(&alice.engine), "alice");
    assert_eq!(bought_id(&bob.engine), "bob");
    alice.wakes.try_iter().for_each(drop);
    bob.wakes.try_iter().for_each(drop);
    for _ in 0..16 {
        alice.engine.poll_kept();
        bob.engine.poll_kept();
    }
    assert_eq!(
        alice.wakes.try_iter().count() + bob.wakes.try_iter().count(),
        0
    );
}

#[test]
fn review_tell_moves_to_a_matching_window_when_its_carrier_closes() {
    let memory = Memory::new(271);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(super::revision::DoneHeld {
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
        .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
    release.send(()).unwrap();
    second.until(|e| !e.kept_storage_waits());
    assert_eq!(result(&first.engine), "");
    drop(first);
    second.until(|e| result(e) == "done" && !e.kept_storage_waits());
    assert!(second.engine.released_http().is_empty());
}

fn action_only(window: &mut Window, name: &str) {
    let index = window
        .engine
        .plan
        .actions
        .iter()
        .position(|a| window.engine.plan.str(a.name) == name)
        .unwrap();
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .action(exact_plan::ActionsId(index as u32), &[])
        .unwrap();
}
fn queued_effect(window: &mut Window, shared: &Arc<ExactApp>, tell: bool) {
    let bound = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let mut guard = shared.kept_mutations.0.lock().unwrap();
        let runtime = guard.as_mut().unwrap();
        runtime.poll(window.clock.load(Ordering::Relaxed), false);
        if runtime.events.values().flatten().any(|e| {
            if tell {
                matches!(e, exact_kept::Effect::Tell { .. })
            } else {
                matches!(e, exact_kept::Effect::Start { .. })
            }
        }) {
            return;
        }
        drop(guard);
        assert!(std::time::Instant::now() < bound);
        window.wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
}
#[test]
fn second_pending_belongs_to_the_intents_owner() {
    let memory = Memory::new(277);
    let mut window = Window::new(
        app(&owned(), &memory),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let alice = window.work();
    action_only(&mut window, "bob");
    action_only(&mut window, "buy");
    window.engine.poll_kept();
    let bob = window.work();
    assert_ne!(bob.url, alice.url);
    assert!(memory
        .records()
        .iter()
        .filter_map(|(_, t)| exact_kept::decode(t))
        .any(|r| r.owner == "bob"));
}
#[test]
fn second_unadmitted_start_ends_and_retries() {
    let memory = Memory::new(281);
    let shared = app(APP, &memory);
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    queued_effect(&mut window, &shared, false);
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .limits()
        .outcome_records = 0;
    window.engine.poll_kept();
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .limits()
        .outcome_records = usize::MAX;
    window.advance(1000);
    let work = window.work();
    assert!(durable_start(&memory, &work));
}
#[test]
fn second_unissued_tell_retries_in_this_process() {
    let memory = Memory::new(283);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(super::revision::DoneHeld {
        memory: memory.clone(),
        ready: Some(ready),
    }));
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
    release.send(()).unwrap();
    queued_effect(&mut window, &shared, true);
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .limits()
        .outcome_records = 0;
    window.engine.poll_kept();
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .limits()
        .outcome_records = usize::MAX;
    action_only(&mut window, "buy");
    window.engine.poll_kept();
    window.until(|e| !e.kept_storage_waits());
    assert_eq!(
        memory.records().len(),
        1,
        "a send reads pending until its reply turn can run"
    );
    window.advance(1000);
    window.until(|e| result(e) == "done");
    window.until(|_| seen(&memory));
}
#[test]
fn second_wake_reports_tell_and_slot_changes_once() {
    let memory = Memory::new(293);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(super::revision::DoneHeld {
        memory: memory.clone(),
        ready: Some(ready),
    }));
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.engine.take_adopted_settings();
    window.action("buy");
    let work = window.work();
    window.engine.take_adopted_settings();
    window.engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    window.until(|e| !e.kept_storage_waits());
    assert!(
        window.engine.take_adopted_settings(),
        "slot change does not ask the host to draw"
    );
    assert!(!window.engine.take_adopted_settings());
    window.advance(1000);
    let work = window.work();
    window.engine.take_adopted_settings();
    window
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
    release.send(()).unwrap();
    queued_effect(&mut window, &shared, true);
    window.engine.sync_auth_fence();
    assert_eq!(result(&window.engine), "done");
    assert!(
        window.engine.take_adopted_settings(),
        "Tell does not ask the host to draw"
    );
    window.until(|e| !e.kept_storage_waits());
    window.engine.take_adopted_settings();
    window.engine.sync_auth_fence();
    assert!(!window.engine.take_adopted_settings());
}
fn press_keeps_its_own_turn(mode: usize) {
    let memory = Memory::new(307);
    let shared = ExactApp::new(
        contract::compile(&APP.replace(
            "    text result",
            "    column:\n      text result\n      button \"Buy\" testId=\"buy\" press=buy",
        ))
        .unwrap(),
    );
    let (release, ready) = mpsc::channel();
    if mode == 2 {
        shared.set_kept_store(Box::new(super::LoadBlocked {
            memory: memory.clone(),
            ready,
        }));
    } else {
        if mode == 1 {
            shared.set_kept_store(Box::new(exact_kept_store::Unavailable));
        } else {
            shared.set_kept_store(Box::new(memory.clone()));
        }
    }
    let mut window = if mode == 2 {
        Window::loading(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)))
    } else {
        Window::new(shared, 1, Arc::new(AtomicI64::new(1_800_000_000_000)))
    };
    let node = match window
        .engine
        .sync(Question::Find {
            test_id: "buy".into(),
        })
        .unwrap()
    {
        Answered::Node(Some(n)) => n,
        v => panic!("{v:?}"),
    };
    let before = window.engine.next_turn_index();
    assert_eq!(window.engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(window.engine.run(), Verdict::Accepted);
    if mode == 2 {
        release.send(()).unwrap();
    }
    if mode == 1 {
        assert_eq!(result(&window.engine), "storage");
    }
    let turn = window.engine.latest_turn().unwrap();
    assert!(
        matches!(turn.cause, Cause::Event(Event::Press { .. })),
        "the press was replaced by {:?}",
        turn.cause
    );
    assert_eq!(turn.verdict, Verdict::Accepted);
    assert_eq!(window.engine.next_turn_index(), before + 1);
}
#[test]
fn second_press_success_keeps_its_own_turn() {
    press_keeps_its_own_turn(0);
}
#[test]
fn second_press_storage_keeps_its_own_turn() {
    press_keeps_its_own_turn(1);
}
#[test]
fn second_press_loading_keeps_its_own_turn() {
    press_keeps_its_own_turn(2);
}

#[test]
fn second_a_stale_window_cannot_restore_a_fenced_owner() {
    let source = owned().replace(
        "  state who",
        "  action leave:\n    who = \"\"\n  state who",
    );
    let memory = Memory::new(311);
    let shared = app(&source, &memory);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut first = Window::new(shared.clone(), 1, clock.clone());
    let mut stale = Window::new(shared.clone(), 2, clock.clone());
    first.action("buy");
    let work = first.work();
    unsent(&mut first, &work);
    action_only(&mut first, "leave");
    let epoch = shared.broadcast_fence(1, "/".into());
    first.engine.window.seen_auth_epoch = epoch;
    first.engine.poll_kept();
    // This window has not joined the fence; the send seal also checks credentials.
    clock.fetch_add(1000, Ordering::Relaxed);
    stale.engine.poll_kept();
    stale.until(|e| !e.kept_storage_waits());
    assert!(
        stale.engine.released_http().is_empty(),
        "a stale window restored the signed-out owner"
    );
    stale.engine.sync_auth_fence();
    stale.advance(1000);
    assert_eq!(stale.work().url, work.url);
}

#[test]
fn second_a_refused_tell_turn_is_logged_and_told() {
    let memory = Memory::new(317);
    let shared = ExactApp::new(contract::compile(APP).unwrap());
    let (release, ready) = mpsc::channel();
    shared.set_kept_store(Box::new(super::revision::DoneHeld {
        memory: memory.clone(),
        ready: Some(ready),
    }));
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    let work = window.work();
    window
        .engine
        .deliver_reply(&work.capability, reply(r#"{"id":"order"}"#));
    release.send(()).unwrap();
    queued_effect(&mut window, &shared, true);
    let s = window.engine.session.as_mut().unwrap();
    s.limits().outcome_records = s.core().outcomes().len() + 2;
    window.engine.poll_kept();
    window
        .engine
        .session
        .as_mut()
        .unwrap()
        .limits()
        .outcome_records = usize::MAX;
    window.until(|_| seen(&memory));
    assert_eq!(result(&window.engine), "");
    assert!(!window.engine.log.refused.is_empty());
    let errors = window.engine.log.refused.len();
    for _ in 0..4 {
        window.engine.poll_kept();
    }
    assert_eq!(window.engine.log.refused.len(), errors);
    drop(window);
    let mut next = Window::new(
        app(APP, &memory),
        2,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    next.until(|e| !e.kept_storage_waits());
    assert_eq!(result(&next.engine), "");
}

#[test]
fn second_fresh_account_restores_the_same_owner_after_a_fence() {
    let source =
        format!("type Account = {{ state: string, subject: string, error: string }}\n{APP}")
            .replace(
                "component App:",
                "component App:\n  resource account = exactAccount() as shape Account else empty()",
            )
            .replace("keep 5m", "keep 5m for account.subject");
    let memory = Memory::new(331);
    let shared = app(&source, &memory);
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let mut engine = CoreEngine::new_with_accounts(
        shared.plan().clone(),
        1,
        crate::failure_tests::test_host(DEFAULT_VIEWPORT),
    )
    .unwrap();
    let (wake, wakes) = mpsc::channel();
    engine.attach_app(shared.clone(), true, move || {
        let _ = wake.send(());
    });
    let time = clock.clone();
    engine.set_kept_clock(Box::new(move || time.load(Ordering::Relaxed)));
    engine.open("/").unwrap();
    let mut window = Window {
        engine,
        wakes,
        clock,
    };
    window.until(|e| !e.kept_storage_waits());
    let account = window.engine.released_calls().pop().unwrap();
    let alice = || {
        Reply::Called(Ok(exact_plan::Value::record(vec![
            exact_plan::Value::str("signed-in"),
            exact_plan::Value::str("alice"),
            exact_plan::Value::str(""),
        ])
        .to_bytes()))
    };
    assert_eq!(
        window.engine.deliver_reply(&account.capability, alice()),
        Verdict::Accepted
    );
    let owner_code = window.engine.plan.kept_mutations[0].owner;
    assert_eq!(
        window
            .engine
            .session
            .as_ref()
            .unwrap()
            .kept_owner(owner_code),
        "alice"
    );
    window.action("buy");
    let work = window.work();
    assert!(!work.url.is_empty(), "first attempt");
    unsent(&mut window, &work);
    shared.broadcast_fence(99, "/".into());
    window.engine.refresh_account();
    window.engine.sync_auth_fence();
    window.advance(1000);
    window.until(|e| !e.kept_storage_waits());
    assert!(window.engine.released_http().is_empty());
    let fresh = window
        .engine
        .released_calls()
        .into_iter()
        .find(|c| c.source == "exactAccount")
        .unwrap();
    window.engine.sync_auth_fence();
    assert_eq!(
        window.engine.deliver_reply(&fresh.capability, alice()),
        Verdict::Accepted
    );
    assert_eq!(
        window
            .engine
            .session
            .as_ref()
            .unwrap()
            .kept_owner(owner_code),
        "alice"
    );
    assert_eq!(window.work().url, work.url);
}

#[test]
fn second_start_only_wake_reports_work_once() {
    let memory = Memory::new(337);
    let shared = app(APP, &memory);
    let mut window = Window::new(
        shared.clone(),
        1,
        Arc::new(AtomicI64::new(1_800_000_000_000)),
    );
    window.action("buy");
    queued_effect(&mut window, &shared, false);
    let id = window.engine.view.scene.session();
    let events = shared
        .kept_mutations
        .0
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .events
        .remove(&id)
        .unwrap();
    window.engine.poll_kept();
    window.engine.take_adopted_settings();
    shared
        .kept_mutations
        .0
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .events
        .insert(id, events);
    window.engine.sync_auth_fence();
    assert!(
        window.engine.take_adopted_settings(),
        "Start without a slot change does not ask the host to drain"
    );
    assert_eq!(window.engine.released_http().len(), 1);
    window.engine.sync_auth_fence();
    assert!(!window.engine.take_adopted_settings());
}
