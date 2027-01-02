use super::*;

fn source(account: bool) -> String {
    let owner = if account { "account.subject" } else { "who" };
    let state = if account {
        "resource account = exactAccount() as shape Account else empty()"
    } else {
        "state who = \"alice\""
    };
    format!("type Account = {{ state: string, subject: string, error: string }}\nroutes nav:\n  main \"/\" Main\n    when signedIn else redirect login\n  login \"/login\" Login\n{}\ncomponent Main:\n  view:\n    text \"Main\"\ncomponent Login:\n  view:\n    text \"Login\"\n", APP.replace("component App:", &format!("component App:\n  {state}\n  derive signedIn = {owner} != \"\""))
        .replace("keep 5m", &format!("keep 5m for {owner}"))
        .replace("    text result", "    column:\n      text result\n      button \"Buy\" testId=\"buy\" press=buy\n      outlet"))
}
fn account_answer(w: &mut Window, subject: &str) {
    let call = w
        .engine
        .released_calls()
        .into_iter()
        .find(|w| w.source == "exactAccount")
        .unwrap();
    assert_eq!(
        w.engine.deliver_reply(
            &call.capability,
            Reply::Called(Ok(exact_plan::Value::record(vec![
                exact_plan::Value::str(if subject.is_empty() {
                    "signed-out"
                } else {
                    "signed-in"
                }),
                exact_plan::Value::str(subject),
                exact_plan::Value::str("")
            ])
            .to_bytes()))
        ),
        Verdict::Accepted
    );
}
fn window(shared: Arc<ExactApp>, id: u64, account: bool) -> Window {
    let mut engine = CoreEngine::new_with_accounts(
        shared.plan().clone(),
        id,
        crate::failure_tests::test_host(DEFAULT_VIEWPORT),
    )
    .unwrap();
    let (wake, wakes) = mpsc::channel();
    engine.attach_app(shared, true, move || {
        let _ = wake.send(());
    });
    engine.set_kept_epoch(1_800_000_000_000);
    engine.open("/").unwrap();
    let mut w = Window {
        engine,
        wakes,
        clock: Arc::new(AtomicI64::new(1_800_000_000_000)),
    };
    if account {
        account_answer(&mut w, "alice");
    }
    w.until(|e| !e.kept_storage_waits());
    w
}
fn press(w: &mut Window) {
    let Answered::Node(Some(node)) = w
        .engine
        .sync(Question::Find {
            test_id: "buy".into(),
        })
        .unwrap()
    else {
        panic!("buy is missing")
    };
    assert_eq!(w.engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(w.engine.run(), Verdict::Accepted);
    while w.engine.run() != Verdict::Idle {}
}
fn reset_present_owner(account: bool) {
    for other_window in [false, true] {
        let memory = Memory::new(367);
        let shared = app(&source(account), &memory);
        let mut w = window(shared.clone(), 1, account);
        press(&mut w);
        let underway = w.work();
        let mut other = other_window.then(|| window(shared, 2, account));
        assert_eq!(
            other.as_mut().unwrap_or(&mut w).engine.reset("/"),
            Verdict::Accepted
        );
        w.engine.sync_auth_fence();
        assert_eq!(
            w.engine.session.as_ref().unwrap().kept_accounts_ready(),
            account.then_some(true)
        );
        w.engine
            .deliver_reply(&underway.capability, reply(r#"{"id":"first"}"#));
        w.until(|e| result(e) == "done");
        w.action("forget");
        press(&mut w);
        let sent = w.work();
        assert!(durable_start(&memory, &sent));
        assert!(!state(&w.engine).is_empty());
        assert_eq!(
            w.engine
                .session
                .as_ref()
                .unwrap()
                .mutation_snapshot("bought")
                .unwrap()
                .0,
            exact_plan::Value::Bool(true)
        );
        // The transport's seal checks the owner's credentials again before sending.
        assert_eq!(
            memory
                .records()
                .iter()
                .filter_map(|(_, t)| exact_kept::decode(t))
                .find(|r| sent.url.contains(&r.id))
                .unwrap()
                .owner,
            "alice"
        );
    }
}

#[test]
fn reset_keeps_the_account_owner_with_guards() {
    reset_present_owner(true);
}
#[test]
fn reset_keeps_the_state_owner_with_guards() {
    reset_present_owner(false);
}
#[test]
fn reset_and_sign_out_never_tell_the_next_person() {
    for account in [false, true] {
        for reset_first in [false, true] {
            let memory = Memory::new(373);
            let shared = app(&source(account), &memory);
            let mut w = window(shared, 1, account);
            press(&mut w);
            let work = w.work();
            if reset_first {
                assert_eq!(w.engine.reset("/"), Verdict::Accepted);
            }
            change_owner(&mut w, account, "");
            if !reset_first {
                assert_eq!(w.engine.reset("/"), Verdict::Accepted);
            }
            w.engine.sync_auth_fence();
            w.engine
                .deliver_reply(&work.capability, reply(r#"{"id":"alice"}"#));
            w.until(|e| !e.kept_storage_waits());
            change_owner(&mut w, account, "bob");
            w.advance(1000);
            assert!(w.engine.released_http().is_empty());
            assert_eq!(state(&w.engine), "");
            assert_eq!(result(&w.engine), "");
            assert_eq!(
                w.engine.session.as_ref().unwrap().slot_by_name("bought"),
                Some(&exact_plan::Value::NONE)
            );
        }
    }
}

#[test]
fn a_kept_answer_leaves_the_screen_with_its_owner_while_another_window_has_them() {
    let memory = Memory::new(379);
    let shared = app(&source(false), &memory);
    let mut w = window(shared.clone(), 1, false);
    let _other = window(shared, 2, false);
    press(&mut w);
    let work = w.work();
    w.engine
        .deliver_reply(&work.capability, reply(r#"{"id":"first"}"#));
    w.until(|e| result(e) == "done" && !e.kept_storage_waits());
    let bought = |w: &Window| {
        w.engine
            .session
            .as_ref()
            .unwrap()
            .slot_by_name("bought")
            .cloned()
    };
    let answer = bought(&w);
    assert_ne!(answer, Some(exact_plan::Value::NONE));

    change_owner(&mut w, false, "bob");
    assert_eq!(bought(&w), Some(exact_plan::Value::NONE));
    change_owner(&mut w, false, "alice");
    assert_eq!(bought(&w), answer);
}

fn change_owner(w: &mut Window, account: bool, subject: &str) {
    if account {
        w.engine.refresh_account();
        w.engine.sync_auth_fence();
        account_answer(w, subject);
    } else {
        let slot = w
            .engine
            .plan
            .slots
            .iter()
            .position(|s| w.engine.plan.str(s.name) == "who")
            .unwrap();
        assert_eq!(
            w.engine.settle_root_state(vec![(
                exact_plan::SlotsId(slot as u32),
                exact_plan::Value::str(subject)
            )]),
            Verdict::Accepted
        );
    }
}
