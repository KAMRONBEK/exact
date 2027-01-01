use super::*;

#[test]
fn seeded_focus_and_window_intents_never_cross_sessions_or_replay() {
    use super::super::backend::Backend;
    use crate::Host;

    let plan = contract::compile(include_str!("../../tests/desktop/windows.contract")).unwrap();
    let open = |port: &Port| {
        let mut host: Host = Host::start_measured(
            plan.clone(),
            start(Some(port), Some(false), "/", &mpsc::channel().0),
            (),
            (),
            (540, 480),
            api::desktop_links(),
            Box::new(crate::font::Measurer),
        )
        .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        host
    };
    let (updates, mut events) = unbounded();
    let mut port = Port {
        files: Arc::default(),
        ticket: Ticket::default(),
        reported: 0,
        id: 1,
        url: "/".into(),
        asks: false,
        workspace: None,
        #[cfg(feature = "facts")]
        installed: None,
        updates,
    };
    let mut home = open(&port);
    home.input(Action::Active(true)).unwrap();
    home.frame().unwrap();
    assert_eq!(home.text("focus").as_deref(), Some("Active"));
    home.press(home.find("new").unwrap()).unwrap();
    home.report(&mut port);
    let Event::Update(1, 0, origin, intents) = events.try_recv().unwrap() else {
        panic!("lost window owner");
    };
    assert_eq!(origin, "/");
    let [WindowIntent::Open {
        url, reuse: false, ..
    }] = intents.as_slice()
    else {
        panic!("expected a fresh window");
    };
    assert_eq!(url, "/note");
    let mut note = open(&Port {
        files: Arc::default(),
        ticket: Ticket::default(),
        reported: 0,
        id: 2,
        url: url.to_owned(),
        asks: false,
        workspace: None,
        #[cfg(feature = "facts")]
        installed: None,
        updates: port.updates.clone(),
    });
    assert_eq!(note.text("focus").as_deref(), Some("Inactive"));
    assert!(!note.navigation.back);
    note.input(Action::Active(true)).unwrap();
    home.input(Action::Active(false)).unwrap();
    note.frame().unwrap();
    home.frame().unwrap();
    assert_eq!(home.text("focus").as_deref(), Some("Inactive"));
    assert_eq!(note.text("focus").as_deref(), Some("Active"));
    home.report(&mut port);
    assert!(events.try_recv().is_err());
    home.press(home.find("reuse").unwrap()).unwrap();
    home.report(&mut port);
    let Event::Update(1, 0, _, intents) = events.try_recv().unwrap() else {
        panic!("lost reuse request");
    };
    let [WindowIntent::Open {
        target_id: Some(id),
        reuse: true,
        ..
    }] = intents.as_slice()
    else {
        panic!("expected reuse by identity");
    };
    let (routes, _) = (exact_core_plan::ROUTES.launch)(&plan, "/").unwrap();
    assert_eq!(
        routes
            .entity_key(&note.url(), Some(true), None)
            .unwrap()
            .as_ref(),
        Some(id)
    );
    drop(home);
    note.press(note.find("edit").unwrap()).unwrap();
    note.frame().unwrap();
    assert_eq!(note.text("count").as_deref(), Some("Edits 1"));
}

#[cfg(feature = "facts")]
#[test]
fn a_window_shows_the_version_of_the_installed_app() {
    use super::super::backend::Backend;
    let source = include_str!("../../tests/desktop/windows.contract");
    let root = tempfile::tempdir().unwrap();
    let named = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    std::fs::write(root.path().join("app.json"), named).unwrap();
    let plain = contract::compile(source).unwrap();
    let mut app = api::describe(root.path(), &plain, false).unwrap();
    let installed = serde_json::json!({ "version": "2.1.0", "buildNumber": "42" });
    let installed = serde_json::from_value(installed).unwrap();
    app.payload = Some(api::Payload::Facts(Some(installed)));
    let release = "type Release = { version: string, buildNumber: string }\n\ncomponent App:
  resource release = exactDelivery() as shape Release";
    let shown = "text `${release.version} (${release.buildNumber})` testId=\"release\"";
    let source = source
        .replace("component App:", release)
        .replace("text \"Reuse\"", shown);
    let entry = root.path().join("app.contract");
    std::fs::write(&entry, &source).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    // The plan has no clock and still opens the window that reports its focus.
    #[cfg(feature = "wall-clock")]
    let (app, plan) = {
        assert!(!api::services::needs_clock(&plan));
        let bytes = api::encode(&app, &plan).unwrap();
        api::delivery::decode_for(&bytes, api::Provider::TimedCommands).unwrap()
    };
    let updates = unbounded().0;
    let port = Port::new(&app, (2, "/note".into()), Ticket::default(), updates);
    let mut host: crate::Host = crate::Host::start_measured(
        plan,
        start(Some(&port), Some(false), "/", &mpsc::channel().0),
        (),
        (),
        (540, 480),
        api::desktop_links(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("release").as_deref(), Some("2.1.0 (42)"));
    for (active, shown) in [(true, "Active"), (false, "Inactive")] {
        host.input(Action::Active(active)).unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("focus").as_deref(), Some(shown));
    }
}

#[test]
fn seeded_two_requests_from_one_commit_reuse_only_the_matched_destination() {
    let mut launch = vec![(0, "/other".to_string()), (0, "/note/1".to_string())];
    let open = |reuse| WindowIntent::Open {
        url: "/note/2".into(),
        target_id: Some("notes".into()),
        reuse,
        placement: Default::default(),
        issued_epoch: 0,
    };
    let owns = |url: &str, target: &str| target == "notes" && url.starts_with("/note/");
    let live = BTreeMap::new();
    request(open(true), 1, &live, &mut launch, owns);
    assert_eq!(launch, [(0, "/other".into()), (0, "/note/2".into())]);
    request(open(false), 1, &live, &mut launch, owns);
    assert_eq!(
        launch,
        [
            (0, "/other".into()),
            (0, "/note/2".into()),
            (0, "/note/2".into())
        ]
    );
}

#[test]
fn seeded_guarded_windows_drop_opens_from_the_sign_out_turn() {
    for held in [false, true] {
        use super::super::backend::Backend;
        let plan = contract::compile(include_str!("../../tests/desktop/guarded.contract")).unwrap();
        let (updates, mut events) = unbounded();
        let group = Group::new(&plan);
        let ticket = group.ticket(2, 0, updates.clone());
        let opener = group.ticket(1, 0, updates.clone());
        let unopened = group.ticket(3, 0, updates.clone());
        let mut port = Port {
            files: Arc::default(),
            ticket: ticket.clone(),
            reported: 0,
            id: 2,
            url: "/note".into(),
            asks: false,
            workspace: None,
            #[cfg(feature = "facts")]
            installed: None,
            updates,
        };
        let mut host: crate::Host = crate::Host::start_measured(
            plan,
            start(Some(&port), None, "/", &mpsc::channel().0),
            (),
            (),
            (540, 480),
            api::desktop_links(),
            Box::new(crate::font::Measurer),
        )
        .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("page").as_deref(), Some("Private note"));
        host.press(host.find("fresh").unwrap()).unwrap();
        host.report(&mut port);
        let Event::Update(_, issued, _, open) = events.try_recv().unwrap() else {
            panic!("missing new window request")
        };
        assert!(matches!(
            open.as_slice(),
            [WindowIntent::Open {
                issued_epoch: 0,
                ..
            }]
        ));
        host.frame().unwrap();
        host.press(host.find("edit").unwrap()).unwrap();
        if held {
            host.hold_presentation();
        }
        let turn = ticket.enter().unwrap().unwrap();
        host.press(host.find("leave").unwrap()).unwrap();
        drop(turn);
        assert!(matches!(events.try_recv(), Ok(Event::Reset(2, 1))));
        assert!(!ticket.accepts(issued));
        assert!(opener.enter().unwrap().is_none());
        assert!(unopened.enter().unwrap().is_none());
        assert!(ticket.accepts(1));
        host.revoke().unwrap();
        assert_eq!(host.text("page").as_deref(), Some("Signed out"));
        host.frame().unwrap();
        assert_eq!(host.text("page").as_deref(), Some("Signed out"));
        assert_eq!(host.text("count").as_deref(), Some("Edits 1"));
        assert_eq!(host.text("status").as_deref(), Some("Locked"));
        assert_eq!(host.engine.seen_auth_epoch(), 1);
        host.report(&mut port);
        let Event::Update(2, 1, url, intents) = events.try_recv().unwrap() else {
            panic!("expected the issuer's new URL");
        };
        assert_eq!(url, "/login");
        assert!(intents.is_empty(), "{intents:?}");
    }
}

#[test]
fn seeded_guarded_windows_only_one_old_turn_can_commit_a_reset() {
    let plan = contract::compile(include_str!("../../tests/desktop/guarded.contract")).unwrap();
    let group = Group::new(&plan);
    let (updates, mut events) = unbounded();
    let tickets = [1, 2].map(|id| group.ticket(id, 0, updates.clone()));
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for (i, ticket) in tickets.iter().enumerate() {
            let group = &group;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                if let Some(_turn) = ticket.enter().unwrap() {
                    group.app.broadcast_fence(i as u64 + 1, "/login".into());
                }
            });
        }
    });
    let Event::Reset(id, 1) = events.try_recv().unwrap() else {
        panic!("no reset registered")
    };
    assert!(events.try_recv().is_err());
    assert_eq!(group.app.auth_epoch(), 1);
    assert!(tickets[id as usize - 1].accepts(1));
    assert!(tickets[2 - id as usize].retired());
}

#[test]
fn seeded_a_setting_saved_in_one_window_reaches_the_others() {
    let source = include_str!("../../tests/desktop/windows.contract");
    assert!(Group::of(&contract::compile(source).unwrap()).is_none());
    let source = source.replace("state edits = 0", "state edits = 0 persist");
    let plan = contract::compile(&source).unwrap();
    let group = Group::of(&plan).unwrap();
    // Waiting for a sibling's whole turn is the price of a sign-out only.
    assert!(group.lane.is_none());
    let data = tempfile::tempdir().unwrap();
    let store = settings::open(&plan, || Ok(data.path().into())).unwrap();
    let (updates, _events) = unbounded();
    let (input, woken) = mpsc::channel();
    let open = |id, url: &str| {
        let port = Port {
            files: Arc::default(),
            ticket: group.ticket(id, 0, updates.clone()),
            reported: 0,
            id,
            url: url.into(),
            asks: false,
            workspace: None,
            #[cfg(feature = "facts")]
            installed: None,
            updates: updates.clone(),
        };
        let (id, url, attach) = start(Some(&port), None, "/", &input);
        let store = store.clone();
        let mut host: crate::Host = crate::Host::start_measured(
            plan.clone(),
            (id, url, |engine| {
                engine.set_root_settings(store);
                attach(engine);
            }),
            (),
            (),
            (540, 480),
            api::desktop_links(),
            Box::new(crate::font::Measurer),
        )
        .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        host
    };
    let mut home = open(1, "/");
    let mut note = open(2, "/note");
    home.press(home.find("edit").unwrap()).unwrap();
    home.frame().unwrap();
    assert!(matches!(woken.try_recv(), Ok(Action::Wake)));
    note.settle().unwrap();
    note.frame().unwrap();
    assert_eq!(note.text("count").as_deref(), Some("Edits 1"));
    note.press(note.find("edit").unwrap()).unwrap();
    note.frame().unwrap();
    home.settle().unwrap();
    home.frame().unwrap();
    assert_eq!(home.text("count").as_deref(), Some("Edits 2"));
    drop((home, note));
    assert_eq!(open(1, "/").text("count").as_deref(), Some("Edits 2"));
}

fn setting(home: &std::path::Path, space: &str) -> std::path::PathBuf {
    home.join("exact")
        .join(space)
        .join("dev.exact.kept/settings/n.json")
}

fn press_and_close(space: &str, count: &str, windows: bool) {
    use std::time::{Duration, Instant};
    let source = "component App:
  state n = 0 persist
  action add:
    n = n + 1
  view:
    button \"Add\" press=add
";
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.kept", "name": "Kept"}}"#;
    std::fs::write(root.path().join("app.json"), id).unwrap();
    let app = api::describe(root.path(), &plan, space == "dev").unwrap();
    let home = std::env::var_os("XDG_DATA_HOME").unwrap();
    let file = setting(home.as_ref(), space);
    let count = count.to_owned();
    let mut pressed = false;
    let start = Instant::now();
    glib::timeout_add_local(Duration::from_millis(20), move || {
        if start.elapsed() >= Duration::from_secs(30) {
            for window in Window::list_toplevels() {
                if let Ok(window) = window.downcast::<Window>() {
                    window.close();
                }
            }
            return glib::ControlFlow::Break;
        }
        let Some(window) = Window::list_toplevels().pop().and_downcast::<Window>() else {
            return glib::ControlFlow::Continue;
        };
        // The title bar has buttons of its own.
        let mut widgets = Vec::from_iter(window.child());
        while let (false, Some(widget)) = (pressed, widgets.pop()) {
            if let Some(button) = widget.downcast_ref::<Button>().filter(|b| b.is_mapped()) {
                button.emit_clicked();
                pressed = true;
            }
            widgets.extend(std::iter::successors(widget.first_child(), |w| {
                w.next_sibling()
            }));
        }
        if std::fs::read_to_string(&file).is_ok_and(|saved| saved == count) {
            window.close();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    match windows {
        true => run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(())),
        false => start::show::<false, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(())),
    }
    .unwrap();
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_each_presenter_opens_the_app_with_its_own_saved_state() {
    if let Ok(launch) = std::env::var("EXACT_TEST_LAUNCH") {
        let mut launch = launch.split(' ');
        let mut next = || launch.next().unwrap();
        return press_and_close(next(), next(), next() == "windows");
    }
    let name =
        "desktop::windows::tests::seeded_each_presenter_opens_the_app_with_its_own_saved_state";
    let home = tempfile::tempdir().unwrap();
    // The two presenters read what the other one saved. A dev app has its own.
    for (space, count, presenter) in [
        ("apps", 1, "single"),
        ("apps", 2, "windows"),
        ("apps", 3, "single"),
        ("dev", 1, "windows"),
        ("dev", 2, "single"),
    ] {
        let file = setting(home.path(), space);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--ignored", "--nocapture"])
            .env("XDG_DATA_HOME", home.path())
            .env("EXACT_TEST_LAUNCH", format!("{space} {count} {presenter}"))
            .status()
            .unwrap();
        assert!(status.success(), "{space} {count} {presenter}");
        let saved = std::fs::read_to_string(file).unwrap_or_default();
        assert_eq!(saved, count.to_string(), "{space} {presenter}");
    }
}

const FOCUS: &str = r#"type Page = { hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  view:
    text (page.hasFocus ? "Active" : "Inactive")
"#;

/// A window that opens behind another one never hears that it is active.
#[cfg(feature = "origin")]
#[test]
fn a_window_alone_opens_without_the_focus() {
    use super::super::origin::tests::{channels, page, target};
    let plan = contract::compile(FOCUS).unwrap();
    let root = tempfile::tempdir().unwrap();
    let images = api::describe(root.path(), &plan, false).unwrap().images;
    let (channels, mut pages) = channels(LaunchUrl::default(), true);
    let input = channels.input.clone();
    let work =
        worker::work::<false, _, ()>(plan, false, Default::default(), |_| Ok((images, (), ())));
    let font = super::super::screen::tests::facts::font();
    let worker = thread::spawn(move || work(font, channels));
    input.send(Action::Size(540, 480)).unwrap();
    assert!(target(&page(&mut pages), "Inactive").is_some());
    input.send(Action::End).unwrap();
    worker.join().unwrap().unwrap();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_window_alone_follows_its_focus() {
    use super::super::layers::tests::{in_window, labelled, Hand};
    use std::time::Duration;

    async fn shows(text: &str) -> Hand {
        for _ in 0..250 {
            let windows = Window::list_toplevels().into_iter();
            let mut windows = windows.filter_map(|w| w.downcast::<Window>().ok());
            if let Some(window) = windows.find(|w| labelled(w.upcast_ref(), text).is_some()) {
                return Hand(window);
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        panic!("no window says {text}");
    }
    let hand = async {
        let app = Hand::opened("Active").await;
        let other = new_window(&format!("Other-{}", std::process::id()));
        other.set_child(Some(&gtk4::Label::new(Some("Other"))));
        other.present();
        let other = shows("Other").await;
        for (window, text) in [(&other, "Inactive"), (&app, "Active")] {
            window.take_focus().await;
            shows(text).await;
        }
        app.0.close();
    };
    let name = "windows::tests::a_window_alone_follows_its_focus";
    in_window(name, contract::compile(FOCUS).unwrap(), hand);
}
