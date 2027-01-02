//! What each window keeps in its `restore` states, and what a reset or another account gets.
use super::*;

const LIBRARY: &str = r#"
routes nav:
  home "/" Home
  library "/library" Home
  notfound Missing

component App:
  state selection = "" restore
  state collapsed = false restore
  state note: string? = none restore
  state marks = [1, 2] restore
  action first:
    selection = "A"
    collapsed = true
    note = some("line\nend")
    marks = [3]
  action second:
    selection = "B"
  view:
    main:
      text(selection, testId="selection")
      outlet

component Home:
  view:
    text "Library"

component Missing:
  props:
    url: string
  view:
    text url
"#;

#[test]
fn unnamed_windows_restore_independent_values() {
    use exact_plan::Value;
    let plan = contract::compile(LIBRARY).unwrap();
    let app = ExactApp::new(Plan::decode(&plan.encode()).unwrap());
    let open = |id, url: &str| {
        let mut window = CoreEngine::new(app.plan(), id, host(600.)).unwrap();
        window.attach_app(app.clone(), false, || {});
        window.open(url).unwrap();
        window
    };
    let check = |window: &CoreEngine, selection: &str, collapsed, url: &str| {
        assert_eq!(window.url(), url);
        assert_eq!(
            window.slot_by_name("selection"),
            Some(&Value::str(selection))
        );
        assert_eq!(
            window.slot_by_name("collapsed"),
            Some(&Value::Bool(collapsed))
        );
    };
    let mut a = open(1, "/library");
    a.act_by_name("first", &[]).unwrap();
    let saved_a = a.export_nav_snapshot().unwrap();
    let mut b = open(2, "/library");
    b.act_by_name("second", &[]).unwrap();
    let saved_b = b.export_nav_snapshot().unwrap();
    drop((a, b));
    let mut b = open(3, "/");
    b.restore_nav_snapshot(&saved_b).unwrap();
    check(&b, "B", false, "/library");
    let mut a = open(4, "/");
    a.restore_nav_snapshot(&saved_a).unwrap();
    check(&a, "A", true, "/library");
    assert_eq!(
        a.slot_by_name("marks"),
        Some(&Value::list(vec![Value::Number(3.)]))
    );
    assert_eq!(
        a.slot_by_name("note"),
        Some(&Value::some(Value::str("line\nend")))
    );
    take_and_ack(&mut a);
    let node = find_node(&mut a, "selection");
    assert!(
        matches!(a.sync(Question::Text{node}).unwrap(),Answered::Texts(values) if values.join("")=="A")
    );

    let mut fresh = open(5, "/");
    check(&fresh, "", false, "/");
    let mut corrupted = saved_a.clone();
    let at = corrupted.windows(3).position(|w| w == b"[3]").unwrap();
    corrupted[at + 1] = b'x';
    assert!(fresh.restore_nav_snapshot(&corrupted).is_err());
    let mut account = saved_a.clone();
    let at = account.iter().position(|b| *b == b'\n').unwrap();
    account[at - 1] ^= 1;
    assert!(fresh.restore_nav_snapshot(&account).is_err());
    assert!(fresh
        .restore_nav_snapshot(&saved_a[..saved_a.len() - 1])
        .is_err());
    let mut oversized = saved_a.clone();
    let at = oversized.iter().position(|b| *b == 0).unwrap();
    oversized.splice(at..at, std::iter::repeat_n(b' ', 16384));
    assert!(fresh.restore_nav_snapshot(&oversized).is_err());
    check(&fresh, "", false, "/");
    let legacy = saved_a.splitn(2, |b| *b == 0).nth(1).unwrap();
    fresh.restore_nav_snapshot(legacy).unwrap();
    check(&fresh, "", false, "/library");
    let mut explicit = open(6, "/library");
    assert!(explicit
        .restore_window_at_launch(&saved_a, Some("/library"))
        .is_err());
    check(&explicit, "", false, "/library");
    let slot = plan.restoration_state[0].slot;
    fresh.settle_root_state(vec![(slot, Value::str(&"é".repeat(8192)))]);
    // Values over the limit are not saved, but the page is.
    let page = fresh.export_nav_snapshot().unwrap();
    let mut reopened = open(8, "/");
    reopened.restore_nav_snapshot(&page).unwrap();
    check(&reopened, "", false, "/library");
    app.broadcast_fence(6, "/".into());
    assert!(a.export_nav_snapshot().is_none());
    assert!(a.restore_nav_snapshot(&saved_a).is_err());
    check(&a, "", false, "/");
    assert!(open(7, "/").restore_nav_snapshot(&saved_b).is_err());
}

#[test]
fn a_window_saved_by_another_version_keeps_the_values_that_still_fit() {
    use exact_plan::Value;
    let open = |source: &str, url: &str| {
        let mut window =
            CoreEngine::new(&contract::compile(source).unwrap(), 1, host(600.)).unwrap();
        window.open(url).unwrap();
        window
    };
    let mut old = open(LIBRARY, "/library");
    old.act_by_name("first", &[]).unwrap();
    let saved = old.export_nav_snapshot().unwrap();

    // The new version adds a state, drops `collapsed`, and keeps one text in place of the numbers.
    let next = LIBRARY
        .replace("  state collapsed = false restore\n", "  state added = 0\n")
        .replace("    collapsed = true\n", "")
        .replace("state marks = [1, 2]", "state marks = \"none\"")
        .replace("    marks = [3]\n", "");
    let mut window = open(&next, "/");
    let boundary = saved.iter().position(|b| *b == 0).unwrap();
    // The route digests in the window header and in the page must both match.
    for offset in [b"EXWS1 0 ".len(), boundary + 1 + b"EXNV".len() + 4] {
        let mut wrong = saved.clone();
        wrong[offset] ^= 1;
        assert!(window.restore_nav_snapshot(&wrong).is_err());
        assert_eq!(window.url(), "/");
    }
    window.restore_nav_snapshot(&saved).unwrap();
    assert_eq!(window.url(), "/library");
    for (name, value) in [
        ("selection", Value::str("A")),
        ("note", Value::some(Value::str("line\nend"))),
        ("marks", Value::str("none")),
    ] {
        assert_eq!(window.slot_by_name(name), Some(&value), "{name}");
    }
}

#[test]
fn a_damaged_window_record_restores_no_values() {
    let old = contract::compile(LIBRARY).unwrap();
    let mut window = CoreEngine::new(&old, 1, host(600.)).unwrap();
    window.open("/").unwrap();
    window.act_by_name("first", &[]).unwrap();
    let saved = window.window_record().unwrap();
    let updated =
        contract::compile(&LIBRARY.replace("component App:", "component App:\n  state added = 0"))
            .unwrap();
    for plan in [&old, &updated] {
        let mut fresh = CoreEngine::new(plan, 2, host(600.)).unwrap();
        fresh.open("/").unwrap();
        for broken in [
            saved.replace("collapsed=true", "selection=\"B\""),
            saved.replace("selection=\"A\"", "selection=notjson"),
            saved.replace("[3]", "[3,"),
            saved.trim_end().to_owned(),
            saved.replacen(' ', " !", 1),
        ] {
            assert!(fresh.restore_window_record(&broken).is_err(), "{broken}");
            assert_eq!(
                fresh.slot_by_name("selection"),
                Some(&exact_plan::Value::str(""))
            );
        }
    }
    let swapped = saved.replace(
        "selection=\"A\"\ncollapsed=true",
        "collapsed=true\nselection=\"A\"",
    );
    assert!(window.restore_window_record(&swapped).is_err());
}

#[test]
fn restore_requires_a_root_value_and_one_storage_policy() {
    let plan = contract::compile(LIBRARY).unwrap();
    let path = std::path::Path::new("app.contract");
    for target in ["macos", "ios", "web", "android", "linux"] {
        contract::check_plan_target(&plan, target, None, path).unwrap();
    }
    let errors = contract::check_plan_target(&plan, "windows", None, path).unwrap_err();
    assert!(
        errors[0].message.contains("`restore`") && errors[0].message.contains("ordinary `state`")
    );
    let child = LIBRARY.replace(
        "component Home:",
        "component Home:\n  state local = 0 restore",
    );
    assert_eq!(
        contract::compile(&child).err().unwrap().id,
        "type-persist-child"
    );
    for declaration in [
        "false persist restore",
        "false restore persist",
        "[[1]] restore",
        "false persist window",
    ] {
        let source = format!(
            "component App:\n  state value = {declaration}\n  view:\n    text \"Library\"\n"
        );
        let err = contract::compile(&source).err().unwrap();
        assert!(err.message.contains("restore"), "{err:?}");
    }
}

#[test]
fn returning_accounts_use_the_partition_that_keeps_settings() {
    let source = LIBRARY.replace(
        "component App:",
        r#"type Account = { state: string, subject: string, error: string }
component App:
  resource account = exactAccount() as shape Account else empty()"#,
    );
    let plan = contract::compile(&source).unwrap();
    let open = |key: &str, url: &str| {
        let mut engine = CoreEngine::new_with_accounts(&plan, 1, host(600.)).unwrap();
        engine.open_kept_for_account(url, key, &[]).unwrap();
        assert!(engine.account_seal().is_some());
        engine
    };
    let snapshot = |key| {
        let mut engine = open(key, "/library");
        engine.act_by_name("first", &[]).unwrap();
        engine.export_nav_snapshot().unwrap()
    };
    let saved = snapshot("one");
    let mut other = open("two", "/");
    assert!(other.restore_nav_snapshot(&saved).is_err());
    assert_eq!(other.url(), "/");
    assert_eq!(
        other.slot_by_name("selection"),
        Some(&exact_plan::Value::str(""))
    );
    let mut same = open("one", "/");
    same.restore_nav_snapshot(&saved).unwrap();
    assert_eq!(same.url(), "/library");
    assert_eq!(
        same.slot_by_name("selection"),
        Some(&exact_plan::Value::str("A"))
    );
    let unscoped = snapshot("");
    NavSnapshot::decode(&unscoped).expect("no partition at launch, save only visits");
    let mut returning = open("", "/");
    returning.restore_nav_snapshot(&unscoped).unwrap();
    assert_eq!(returning.url(), "/library");
    assert_eq!(
        returning.slot_by_name("selection"),
        Some(&exact_plan::Value::str(""))
    );
}

#[test]
fn a_returning_record_waits_for_the_account_that_the_host_names_later() {
    use exact_plan::Value;
    let source = LIBRARY.replace(
        "component App:",
        r#"type Account = { state: string }
component App:
  resource account = exactAccount() as shape Account
  action leave:
    nav = reset(nav, "/")"#,
    );
    let app = ExactApp::new(contract::compile(&source).unwrap());
    let open = |app: &std::sync::Arc<ExactApp>| {
        let mut window = CoreEngine::new_with_accounts(app.plan(), 1, host(600.)).unwrap();
        window.attach_app(app.clone(), true, || {});
        window.open("/").unwrap();
        window
    };
    let selection = |window: &CoreEngine| window.slot_by_name("selection").cloned().unwrap();
    // The sign-in of an app often calls `reset`, which raises the epoch of this process.
    let mut first = open(&app);
    app.broadcast_fence(1, "/".into());
    assert!(first.sync_auth_fence());
    first.set_window_account("ann");
    first.act_by_name("first", &[]).unwrap();
    let saved = first.export_nav_snapshot().unwrap();

    // The page returns before the host names the account, even after an update.
    let updated = source.replace(
        "component App:",
        "component App:\n  state added = 0 restore",
    );
    let later = ExactApp::new(contract::compile(&updated).unwrap());
    let mut again = open(&later);
    again.restore_nav_snapshot(&saved).unwrap();
    assert_eq!(selection(&again), Value::str(""));
    let turn = again.next_turn_index();
    again.set_window_account("");
    assert_eq!(again.next_turn_index(), turn, "nobody was signed in before");
    again.set_window_account("ann");
    assert_eq!(selection(&again), Value::str("A"));

    // A `reset` in this process ends what a window saved before it.
    app.broadcast_fence(2, "/".into());
    let mut stale = open(&app);
    assert!(stale.restore_nav_snapshot(&saved).is_err());
    stale.set_window_account("ann");
    assert_eq!(selection(&stale), Value::str(""));

    // So does one while the values wait, in this window or in another.
    for sibling in [false, true] {
        let later = ExactApp::new(contract::compile(&source).unwrap());
        let mut reset = open(&later);
        reset.restore_nav_snapshot(&saved).unwrap();
        if sibling {
            later.broadcast_fence(2, "/".into());
            assert!(reset.sync_auth_fence());
        } else {
            reset.act_by_name("leave", &[]).unwrap();
        }
        reset.set_window_account("ann");
        assert_eq!(selection(&reset), Value::str(""), "sibling: {sibling}");
    }

    let mut mixed = saved.clone();
    mixed[b"EXWS1 ".len()] = b'0';
    let mut refused = open(&later);
    assert!(refused.restore_nav_snapshot(&mixed).is_err());
    refused.set_window_account("ann");
    assert_eq!(selection(&refused), Value::str(""));

    // A record without its page is refused before any value waits.
    let mut paged = open(&later);
    let page = saved.iter().position(|b| *b == 0).unwrap() + 1;
    assert!(paged.restore_nav_snapshot(&saved[..page]).is_err());
    paged.set_window_account("ann");
    assert_eq!(selection(&paged), Value::str(""));

    // What somebody chose before the sign-in does not stay for an account that chose nothing.
    let mut nothing = open(&later);
    nothing.set_window_account("ann");
    let saved_nothing = nothing.export_nav_snapshot().unwrap();
    let mut before = open(&later);
    before.restore_nav_snapshot(&saved_nothing).unwrap();
    before.act_by_name("first", &[]).unwrap();
    before.set_window_account("ann");
    assert_eq!(selection(&before), Value::str(""));
    assert_eq!(before.export_nav_snapshot().unwrap(), saved_nothing);

    // An account name cannot stand for another one's record.
    let mut other = open(&later);
    let _ = other.restore_nav_snapshot(&saved);
    other.set_window_account("an");
    assert_eq!(selection(&other), Value::str(""));
}

#[test]
fn reset_uses_the_initial_values_even_before_registration() {
    let app = ExactApp::new(contract::compile(LIBRARY).unwrap());
    let mut window = CoreEngine::new(app.plan(), 1, host(600.)).unwrap();
    window.open("/library").unwrap();
    window.act_by_name("first", &[]).unwrap();
    window.attach_app(app.clone(), true, || {});
    app.broadcast_fence(2, "/".into());
    assert!(window.sync_auth_fence());
    assert_eq!(
        window.slot_by_name("selection"),
        Some(&exact_plan::Value::str(""))
    );

    let mut local = CoreEngine::new(app.plan(), 3, host(600.)).unwrap();
    local.open("/library").unwrap();
    local.act_by_name("first", &[]).unwrap();
    assert_eq!(local.reset("/"), Verdict::Accepted);
    assert_eq!(
        local.slot_by_name("selection"),
        Some(&exact_plan::Value::str(""))
    );
}

#[test]
fn the_launch_destination_is_independent_of_the_first_page() {
    let source = LIBRARY.replace(
        "home \"/\" Home",
        "home \"/home\" Home\n  redirect \"/\" -> home",
    );
    let plan = contract::compile(&source).unwrap();
    let open = |url| {
        let mut engine = CoreEngine::new(&plan, 1, host(600.)).unwrap();
        engine.open(url).unwrap();
        engine
    };
    let mut old = open("/library");
    old.act_by_name("first", &[]).unwrap();
    let saved = old.export_nav_snapshot().unwrap();
    let legacy = saved.splitn(2, |b| *b == 0).nth(1).unwrap();
    for record in [&saved[..], legacy] {
        let mut returning = open("/");
        assert_eq!(returning.url(), "/home");
        let mut explicit = open("/");
        assert!(explicit
            .restore_window_at_launch(record, Some("/"))
            .is_err());
        assert_eq!(explicit.url(), "/home");
        returning.restore_window_at_launch(record, None).unwrap();
        assert_eq!(returning.url(), "/library");
        let selection = if record == legacy { "" } else { "A" };
        assert_eq!(
            returning.slot_by_name("selection"),
            Some(&exact_plan::Value::str(selection))
        );
    }
}

#[test]
fn a_window_without_routes_validates_every_value_before_the_turn() {
    use exact_plan::Value;
    let plan = contract::compile(
        r#"component App:
  state level: enum<"a", "b"> = "a" restore
  state marks: number[2] = [1] restore
  action edit:
    level = "b"
    marks = [2]
  view:
    text level
"#,
    )
    .unwrap();
    let mut old = CoreEngine::new(&plan, 1, host(600.)).unwrap();
    old.open("/").unwrap();
    old.act_by_name("edit", &[]).unwrap();
    let saved = String::from_utf8(old.export_nav_snapshot().unwrap()).unwrap();
    let mut new = CoreEngine::new(&plan, 2, host(600.)).unwrap();
    new.open("/").unwrap();
    let turn = new.next_turn_index();
    for corrupt in [
        saved.replace("\"b\"", "\"z\""),
        saved.replace("[2]", "[1,2,3]"),
        saved.replace("[2]", "[\"NaN\"]"),
        saved.replace("[2]", "[\"Infinity\"]"),
    ] {
        assert!(
            new.restore_nav_snapshot(corrupt.as_bytes()).is_err(),
            "{corrupt}"
        );
        assert_eq!(new.refusal(turn), None, "{corrupt}");
        assert_eq!(new.next_turn_index(), turn);
        assert_eq!(new.slot_by_name("level"), Some(&Value::str("a")));
    }
    new.restore_nav_snapshot(saved.as_bytes()).unwrap();
    assert_eq!(new.slot_by_name("level"), Some(&Value::str("b")));
    assert_eq!(
        new.slot_by_name("marks"),
        Some(&Value::list(vec![Value::Number(2.)]))
    );
}

#[test]
fn restored_reader_tracks_the_existing_call_until_its_answer() {
    use exact_engine_api::Calls;
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    std::fs::create_dir_all(root.join("modules/reader/ios")).unwrap();
    std::fs::write(root.join("modules/reader/ios/Reader.swift"), "").unwrap();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.reader","name":"Reader"},"packages":["local/reader"]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("modules/reader/module.contract"),
        "module:\n  read lookup(id: string) -> number\n",
    )
    .unwrap();
    let path = root.join("app.contract");
    std::fs::write(
        &path,
        r#"use lookup from "local/reader"
routes nav:
  home "/" Home
  article "/articles/:id" Reader restore=position
  note "/notes/:id" Reader restore=position
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
component Reader:
  props:
    id: string
  resource position = lookup(id=id) as shape number else empty()
  view:
    text position.toString()
"#,
    )
    .unwrap();
    let app = ExactApp::new(contract::compile_path(&path).unwrap());
    for url in ["/articles/a", "/notes/b"] {
        let mut engine = CoreEngine::new(app.plan(), 1, host(390.)).unwrap();
        engine.open(url).unwrap();
        take_and_ack(&mut engine);
        let saved = engine.export_nav_snapshot().unwrap();
        let mut restored = CoreEngine::new(app.plan(), 2, host(390.)).unwrap();
        restored.open("/").unwrap();
        take_and_ack(&mut restored);
        assert_eq!(restored.restoration_ticket(), 0);
        restored.restore_nav_snapshot(&saved).unwrap();
        take_and_ack(&mut restored);
        let [call] = restored.take_calls().try_into().ok().expect("one lookup");
        assert_ne!(restored.restoration_ticket(), 0);
        assert_eq!(restored.restoration_ticket(), call.capability.ticket());
        let reply = Reply::Called(Ok(exact_plan::Value::Number(42.).to_bytes()));
        assert_eq!(restored.deliver(&call.capability, reply), Verdict::Accepted);
        take_and_ack(&mut restored);
        assert_eq!(restored.restoration_ticket(), 0);
        assert!(restored.take_calls().is_empty());
    }
}

#[test]
fn window_snapshots_distinguish_a_chosen_default_from_forget_and_reset() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
component App:
  state units = "C" restore
  action choose:
    units = "C"
  action change:
    units = "F"
  action clear:
    forget units
  view:
    text units
"#,
    )
    .unwrap();
    let app = ExactApp::new(plan);
    let open = || {
        let mut window = CoreEngine::new(app.plan(), 1, host(600.)).unwrap();
        window.attach_app(app.clone(), false, || {});
        window.open("/").unwrap();
        window
    };
    let round_trip = |window: &mut CoreEngine, chosen: bool| {
        let saved = window.export_nav_snapshot().unwrap();
        assert_eq!(saved.windows(6).any(|w| w == b"units="), chosen);
        let mut again = open();
        again.restore_nav_snapshot(&saved).unwrap();
        assert_eq!(again.export_nav_snapshot().unwrap(), saved);
        again
    };
    let mut window = open();
    window.act_by_name("change", &[]).unwrap();
    let mut again = round_trip(&mut window, true);
    again.act_by_name("clear", &[]).unwrap();
    round_trip(&mut again, false);
    assert_eq!(window.reset("/"), Verdict::Accepted);
    round_trip(&mut window, false);
    again.act_by_name("choose", &[]).unwrap();
    round_trip(&mut again, true);
}

#[test]
fn a_new_app_restores_the_page_and_values_saved_after_sign_out() {
    let source = LIBRARY
        .replace(
            "home \"/\" Home",
            "home \"/\" Home:\n    when signedIn else redirect library",
        )
        .replace(
            "component App:",
            r#"component App:
  state signedIn = true
  action leave:
    signedIn = false
    nav = reset(nav, "/library")"#,
        );
    let open = || {
        let app = ExactApp::new(contract::compile(&source).unwrap());
        let mut window = CoreEngine::new(app.plan(), 1, host(600.)).unwrap();
        window.attach_app(app, true, || {});
        window.open("/").unwrap();
        window
    };
    let mut old = open();
    old.act_by_name("leave", &[]).unwrap();
    assert_eq!(old.seen_auth_epoch(), 1);
    old.act_by_name("first", &[]).unwrap();
    let saved = old.export_nav_snapshot().unwrap();
    let mut again = open();
    let mut mixed = saved.clone();
    mixed[b"EXWS1 ".len()] = b'0';
    assert!(again.restore_nav_snapshot(&mixed).is_err());
    assert_eq!(again.url(), "/");
    let page = saved.splitn(2, |b| *b == 0).nth(1).unwrap();
    let mut visits = open();
    visits.restore_nav_snapshot(page).unwrap();
    assert_eq!(visits.url(), "/library");
    again.restore_nav_snapshot(&saved).unwrap();
    assert_eq!(again.seen_auth_epoch(), 0);
    assert_eq!(again.url(), "/library");
    assert_eq!(
        again.slot_by_name("selection"),
        Some(&exact_plan::Value::str("A"))
    );
}
