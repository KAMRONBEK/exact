use super::*;

#[test]
fn sign_out_and_drop_cancel_stalled_token_refresh_immediately() {
    let world = World::expiring();
    let mut host = world.launch(Startup::Active);
    host.sign_in("acct-a");
    drop(host);
    world.let_go();
    world.until_expired();

    // Hold token requests so the refresh POST stalls until explicitly cancelled.
    let mut host = world.begin();
    host.carrier.hold_tokens.store(true, SeqCst);
    host.settle();
    let refresh_ids = host.carrier.held_tokens();
    assert!(
        !refresh_ids.is_empty(),
        "expected stalled refresh request on expired relaunch"
    );

    // Sign out while refresh is stalled: generation retirement must cancel the refresh request
    // immediately instead of waiting 60 s for TOKEN_WAIT.
    host.press("sign-out");
    let settle_deadline = Instant::now() + Duration::from_secs(5);
    while !host.origin.settled() {
        assert!(
            Instant::now() < settle_deadline,
            "origin must settle promptly after sign-out cancels stalled refresh"
        );
        host.origin.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let cancelled = host.carrier.cancels();
    for id in &refresh_ids {
        assert!(
            cancelled.contains(id),
            "refresh flight {id} must be cancelled on sign-out (cancelled={cancelled:?})"
        );
    }

    // Also verify Drop cancels an in-flight refresh immediately.
    host.carrier.hold_tokens.store(false, SeqCst);
    host.sign_in("acct-a");
    drop(host);
    world.let_go();
    world.until_expired();

    let mut host2 = world.begin();
    host2.carrier.hold_tokens.store(true, SeqCst);
    host2.settle();
    let refresh_ids2 = host2.carrier.held_tokens();
    assert!(!refresh_ids2.is_empty(), "expected second stalled refresh");
    let carrier2 = host2.carrier.clone();
    drop(host2);
    let cancelled2 = carrier2.cancels();
    for id in &refresh_ids2 {
        assert!(
            cancelled2.contains(id),
            "refresh flight {id} must be cancelled on Drop (cancelled={cancelled2:?})"
        );
    }
}

#[test]
fn notes_release_edits_survive_relaunch_in_the_right_account() {
    use exact_engine_api::{Answered, Engine as _, Question};
    use exact_plan::Value;
    fn wait_for(host: &mut Host, ready: impl Fn(&mut Host) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let seen = host.signal.count();
            host.origin.pump();
            host.present();
            if ready(host) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the requested state never appeared"
            );
            host.signal.after(seen, deadline);
        }
    }
    let world = World::new();
    let mut host = signed_out_cold(&world);
    host.carrier.hold.store(true, SeqCst);
    host.sign_in("acct-a");
    host.add("original");
    wait_for(&mut host, |host| host.notes() == ["original"]);
    let Some(Value::List(rows)) = host.engine().slot("notes") else {
        panic!("no notes after add");
    };
    let Value::Record(fields) = &rows[0] else {
        panic!("a note must be a record");
    };
    let open = format!("open-{}", fields[0].as_str().unwrap());
    host.press(&open);
    post(host.engine(), "title", Some("edited"));
    host.settle();
    host.press(&open);
    assert_eq!(
        host.engine().slot("title").unwrap().as_str(),
        Some("edited")
    );
    // Observe the editor before the origin delivers the write result.
    post(host.engine(), "save", None);
    {
        let mut visible = |id: &str| {
            matches!(
                host.engine().sync(Question::Find { test_id: id.into() }),
                Ok(Answered::Node(Some(_)))
            )
        };
        assert!(visible("saving"));
        assert!(!visible("done"));
        assert!(!visible("title"));
        assert!(visible("sign-out"));
    }
    post(host.engine(), &open, None);
    assert_eq!(
        host.engine().slot("title").unwrap().as_str(),
        Some("edited")
    );
    wait_for(&mut host, |host| {
        matches!(
            host.engine().sync(Question::Find {
                test_id: "done".into()
            }),
            Ok(Answered::Node(Some(_)))
        )
    });
    host.press("done");
    assert_eq!(host.notes(), ["edited"]);
    host.press(&open);
    post(host.engine(), "title", Some("private draft"));
    host.settle();
    // The transport has already completed the first account's request when sign-out cancels it.
    let (request, reply) = host.carrier.held.lock().unwrap().pop().unwrap();
    assert!(request.url.ends_with("/api/me"));
    host.carrier.hold.store(false, SeqCst);
    post(host.engine(), "sign-out", None);
    wait_for(&mut host, |host| host.phase() == Some(Phase::Outside));
    host.carrier.pick("acct-b");
    post(host.engine(), "sign-in", None);
    wait_for(&mut host, |host| {
        host.phase() == Some(Phase::Inside)
            && host.origin.mount() != 0
            && host.profile().as_deref() == Some("acct-b")
    });
    assert!(host.notes().is_empty());
    assert!(host.draft().is_empty());
    let stale = host.origin.stale();
    reply(exact_apple_account_origin::Answer::Response {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: br#"{"subject":"acct-a"}"#.to_vec(),
    });
    host.settle();
    assert!(host.origin.stale() > stale);
    assert_eq!(host.profile().as_deref(), Some("acct-b"));
    host.add("different");
    drop(host);
    world.let_go();
    let mut host = world.launch(Startup::Active);
    assert_eq!(host.notes(), ["different"]);
    host.press("sign-out");
    host.sign_in("acct-a");
    assert_eq!(host.notes(), ["edited"]);
    drop(host);
    world.let_go();
    world.stop_idp();
    let mut offline = world.launch(Startup::Active);
    assert_eq!(offline.notes(), ["edited"]);
    offline.press(&open);
    post(offline.engine(), "title", Some("offline edit"));
    offline.settle();
    offline.press("save");
    assert_eq!(offline.notes(), ["offline edit"]);
}

#[cfg(exact_native)]
#[test]
fn controls_write_only_to_the_account_that_displayed_them() {
    use exact_apple_account_origin::{
        exact_account_view_free, exact_account_view_native, exact_account_view_run,
    };
    use exact_engine_api::{Answered, Engine, Question, Verdict};
    use exact_scene::{Acknowledgement, NativeEvent, Snapshot, Target};

    let mut world = World::local();
    let source = include_str!("../../../../host/macos/tests/account/controls.contract");
    world.app = compile_with_strings(world.port, source.into(), &[]);
    let mut host = world.launch(Startup::Active);
    host.presents = |_| false;
    host.sign_in("acct-a");
    // SAFETY: host stays in place and owns the origin until the view is freed.
    let view = unsafe { AccountOrigin::view((&mut host.origin).into()) };
    let send = |target: Target, kind: NativeEvent, value: &str| unsafe {
        exact_account_view_native(view, &target, kind as u32, 0, value.as_ptr(), value.len())
            && exact_account_view_run(view)
    };
    let mut scene = Snapshot::default();
    let mut target = |id: &str| {
        let engine = host.engine();
        while let Some(revision) = engine.take_revision().unwrap() {
            scene.apply(&revision).unwrap();
            let h = revision.header;
            assert_eq!(
                engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
                Verdict::Accepted
            );
        }
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("missing {id}")
        };
        Target::new(
            scene.header.revision,
            node,
            scene.item(node).unwrap().node.generation,
        )
    };
    for (id, value) in [
        ("alerts", "true"),
        ("preview", "true"),
        ("sort", "date"),
        ("volume", "7"),
    ] {
        let control = target(id);
        assert!(send(control, NativeEvent::ControlInput, value), "{id}");
        assert!(send(control, NativeEvent::ControlChange, value), "{id}");
    }
    let row = target("Archive");
    assert!(send(row, NativeEvent::Activate, "0,0,0,1,0,0"));
    let old = target("alerts");
    host.presents = |_| true;
    host.press("save");
    let expected = ["true/true/date/7/Archive"];
    assert_eq!(host.notes(), expected);
    host.press("sign-out");
    assert!(!send(old, NativeEvent::ControlChange, "false"));
    host.sign_in("acct-b");
    assert!(!send(old, NativeEvent::ControlChange, "false"));
    unsafe { exact_account_view_free(view) };
    assert!(host.notes().is_empty());
    host.press("sign-out");
    host.sign_in("acct-a");
    drop(host);
    world.let_go();
    let mut reopened = world.launch(Startup::Active);
    assert_eq!(reopened.notes(), expected);
}

#[test]
fn settings_example_reopens_existing_notes() {
    let mut world = World::local();
    let mut notes = signed_out_cold(&world);
    notes.sign_in("acct-a");
    notes.add("original");
    assert_eq!(notes.notes(), ["original"]);
    drop(notes);
    world.let_go();

    let source = include_str!("../../../../host/macos/tests/account/controls.contract");
    world.app = compile_with_strings(world.port, source.into(), &[]);
    let mut settings = world.launch(Startup::Active);
    assert_eq!(
        settings.phase(),
        Some(Phase::Inside),
        "{:?}",
        settings.origin.refusal()
    );
    assert_eq!(settings.notes(), ["original"]);
}

#[test]
fn a_page_and_a_note_settle_in_their_own_account() {
    let mut world = World::new();
    let app = source(world.port, false)
        .replace("source whoAmI()", "source whoAmI(after: string)")
        .replace("  header \"Authorization\"", "  header \"X-After\" \"{after}\"\n  header \"Authorization\"")
        .replace(
            r#"  resource profile = whoAmI() when account.state == "signed-in" as shape Profile else empty(subject="")"#,
            r#"  resource history = whoAmI(cursor ?? "")
    pages cursor: string
    next (page, previous) => (previous ?? "") == "" ? some(page.subject) : none
    limit 2
    when account.state == "signed-in"
  derive subjects = history.map(page => page.subject).join(",")
  action older:
    more history"#,
        )
        .replace(
            r#"        if current(profile) && profile.subject == account.subject:
          text `Profile ${profile.subject}`"#,
            r#"        button "Older" press=older testId="older"
        text subjects"#,
        );
    world.app = compile_with_strings(world.port, app, &[]);
    let mut host = world.launch(Startup::Active);
    let subjects = |host: &mut Host| {
        host.engine()
            .derive("subjects")
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    host.sign_in(ACCOUNTS[0]);
    assert_eq!(subjects(&mut host), ACCOUNTS[0]);
    host.type_draft("saved");
    host.carrier.hold.store(true, SeqCst);
    host.press("older");
    assert_eq!(host.carrier.held(), 1);
    post(host.engine(), "add", None);
    host.carrier.release();
    host.settle();
    assert_eq!(subjects(&mut host), "acct-a,acct-a");
    assert_eq!(host.notes(), ["saved"]);
    host.press("sign-out");
    assert_eq!(subjects(&mut host), "");
    host.sign_in(ACCOUNTS[1]);
    assert_eq!(subjects(&mut host), ACCOUNTS[1]);
    assert!(host.notes().is_empty());
    let sent = host.carrier.sent.lock().unwrap();
    let cursors = sent
        .iter()
        .flat_map(|request| &request.headers)
        .filter(|(name, _)| name.eq_ignore_ascii_case("X-After"))
        .map(|(_, value)| value.as_str())
        .collect::<Vec<_>>();
    assert_eq!(cursors, ["", ACCOUNTS[0], ""]);
}
