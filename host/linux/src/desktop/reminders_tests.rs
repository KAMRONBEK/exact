use super::*;

#[test]
fn seeded_rejected_ticket_does_not_end_activation() {
    let (send, requests) = unbounded();
    let mut receiver = Receiver {
        directory: PathBuf::new(),
        requests,
        app: None,
        signal: None,
        first: None,
        token: None,
    };
    send.unbounded_send(Request::Open {
        ticket: "invalid".into(),
        id: None,
        token: Some("invalid click".into()),
    })
    .unwrap();
    send.unbounded_send(Request::Present(None)).unwrap();
    drop(send);
    glib::MainContext::new().block_on(async {
        assert_eq!(receiver.next().await, Some((None, None)));
        assert_eq!(receiver.next().await, None);
    });
}

#[test]
fn seeded_dbus_activation_opens_the_note_or_the_start_page() {
    use std::{collections::BTreeMap, fs};
    if !crate::providers::tests::private_session() {
        return;
    }
    let root = glib::user_data_dir();
    let applications = root.join("applications");
    fs::create_dir_all(&applications).unwrap();
    let link = root.join("notes");
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &link).unwrap();
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    note "/notes/:id"
component App:
  view:
    column:
      if top(nav).name == "note":
        text top(nav).params.id testId="page"
      else:
        text "Home" testId="page"
"#,
    )
    .unwrap();
    let cases = [
        ("notes", "/notes/42#cards", "42"),
        ("upgrade", "/removed", "Home"),
    ];
    for (name, _, _) in cases {
        fs::write(
            applications.join(format!("org.example.{name}.desktop")),
            format!(
                "[Desktop Entry]\nType=Application\nName=Notes\nExec={}\nDBusActivatable=true\n",
                link.display()
            ),
        )
        .unwrap();
    }
    for (name, path, expected) in cases {
        let mut app = api::describe(&root, &plan, false).unwrap();
        app.id = format!("org.example.{name}");
        let token = glib::uuid_string_random().to_string();
        let tickets = notifications::tickets(&data_dir(&app).unwrap());
        fs::create_dir_all(&tickets).unwrap();
        if name == "notes" {
            seed(&tickets, 129, 60);
            seed(&tickets, 1, 8 * 86400);
        }
        let ticket = tickets.join(&token);
        fs::write(&ticket, serde_json::to_vec(&("one", path)).unwrap()).unwrap();
        let id = app.id.clone();
        glib::idle_add_local_once(move || {
            let args = (
                "open-reminder",
                vec![token.to_variant()],
                BTreeMap::from([("activation-token", "click".to_variant())]),
            );
            let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
            bus.call(
                Some(&id),
                &format!("/org/example/{name}"),
                "org.freedesktop.Application",
                "ActivateAction",
                Some(&args.to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                5000,
                gio::Cancellable::NONE,
                |result| {
                    result.unwrap();
                },
            );
        });
        let mut entry = LaunchUrl::default();
        let receiver = Receiver::register(&app, &plan, &mut entry, true)
            .unwrap()
            .unwrap();
        assert!(!ticket.exists());
        assert_eq!(receiver.token.as_deref(), Some("click"));
        if name == "notes" {
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while fs::read_dir(&tickets).unwrap().count() != 128 {
                assert!(std::time::Instant::now() < limit, "launch kept old tickets");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let mut host: crate::Host =
            crate::Host::boot(plan.clone(), entry.url(), (), (), (540, 480)).unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("page").as_deref(), Some(expected));
    }
}

#[test]
fn seeded_each_activation_keeps_its_own_token() {
    use std::{collections::BTreeMap, fs};
    if !crate::providers::tests::private_session() {
        return;
    }
    const ID: &str = "org.example.tokens";
    let root = glib::user_data_dir();
    let applications = root.join("applications");
    fs::create_dir_all(&applications).unwrap();
    let program = std::env::current_exe().unwrap();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Tokens\nExec={}\nDBusActivatable=true\n",
        program.display()
    );
    fs::write(applications.join(format!("{ID}.desktop")), entry).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Home\"\n").unwrap();
    let mut app = api::describe(&root, &plan, false).unwrap();
    app.id = ID.into();
    let mut receiver = Receiver::register(&app, &plan, &mut LaunchUrl::default(), false)
        .unwrap()
        .unwrap();
    let ticket = glib::uuid_string_random().to_string();
    let tickets = notifications::tickets(&data_dir(&app).unwrap());
    fs::create_dir_all(&tickets).unwrap();
    fs::write(
        tickets.join(&ticket),
        serde_json::to_vec(&("one", "/")).unwrap(),
    )
    .unwrap();

    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
    let call = |method: &str, args: glib::Variant| {
        bus.call_future(
            Some(ID),
            "/org/example/tokens",
            "org.freedesktop.Application",
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            5000,
        )
    };
    let token = |key: &'static str, value: &str| BTreeMap::from([(key, value.to_variant())]);
    let click = (
        "open-reminder",
        vec![ticket.to_variant()],
        token("activation-token", "click"),
    );
    glib::MainContext::default().block_on(async {
        // All of them wait while the host is busy with an earlier click.
        call("ActivateAction", click.to_variant()).await.unwrap();
        for platform in [token("desktop-startup-id", "launch"), BTreeMap::new()] {
            call("Activate", (platform,).to_variant()).await.unwrap();
        }
        let click = Some(Tap::Open("/".into()));
        assert_eq!(receiver.next().await, Some((click, Some("click".into()))));
        assert_eq!(receiver.next().await, Some((None, Some("launch".into()))));
        assert_eq!(receiver.next().await, Some((None, None)));
    });
}

/// The arguments of a second copy of the app, in the process that is that copy.
#[cfg(feature = "login-item")]
const COPY: &str = "EXACT_REMINDER_COPY";

#[cfg(feature = "login-item")]
#[test]
fn seeded_a_second_login_start_leaves_the_running_window() {
    if !crate::providers::tests::private_session() {
        return;
    }
    const ID: &str = "org.example.again";
    let root = glib::user_data_dir();
    let applications = root.join("applications");
    std::fs::create_dir_all(&applications).unwrap();
    let program = std::env::current_exe().unwrap();
    let file = format!(
        "[Desktop Entry]\nType=Application\nName=Again\nExec={}\nDBusActivatable=true\n",
        program.display()
    );
    std::fs::write(applications.join(format!("{ID}.desktop")), file).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Home\"\n").unwrap();
    let mut app = api::describe(&root, &plan, false).unwrap();
    app.id = ID.into();
    if let Some(argument) = std::env::var_os(COPY) {
        let arguments: Vec<_> = Some(argument)
            .filter(|a| !a.is_empty())
            .into_iter()
            .collect();
        let mut entry = LaunchUrl::split(&arguments).unwrap().0;
        let copy = Receiver::register(&app, &plan, &mut entry, false).unwrap();
        assert!(copy.is_none());
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        bus.flush_sync(gio::Cancellable::NONE).unwrap();
        return;
    }
    let mut receiver = Receiver::register(&app, &plan, &mut LaunchUrl::default(), false)
        .unwrap()
        .unwrap();
    let name = std::thread::current().name().unwrap().to_owned();
    glib::MainContext::default().block_on(async {
        for argument in ["--exact-login", ""] {
            let mut copy = std::process::Command::new(&program);
            copy.args(["--nocapture", "--exact", &name])
                .env(COPY, argument);
            // The running copy answers the second one meanwhile.
            let ended = gio::spawn_blocking(move || copy.status()).await.unwrap();
            assert!(ended.unwrap().success());
        }
        let mut next = async |seconds| {
            let limit = glib::timeout_future(std::time::Duration::from_secs(seconds));
            match select(Box::pin(receiver.next()), limit).await {
                Either::Left((request, _)) => request,
                Either::Right(_) => None,
            }
        };
        assert_eq!(next(10).await, Some((None, None)), "the person's launch");
        assert_eq!(next(1).await, None, "the login asked for the window");
    });
}

fn seed(folder: &std::path::Path, count: usize, age: u64) {
    let posted = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
    for _ in 0..count {
        std::fs::File::create(folder.join(glib::uuid_string_random().as_str()))
            .unwrap()
            .set_modified(posted)
            .unwrap();
    }
}

#[test]
fn seeded_portable_launch_keeps_the_installed_copys_recent_tickets() {
    if !crate::providers::tests::private_session() {
        return;
    }
    let (_, requests) = unbounded();
    let receiver = Receiver {
        directory: glib::user_data_dir().join("org.example.shared"),
        requests,
        app: None,
        signal: None,
        first: None,
        token: None,
    };
    let folder = notifications::tickets(&receiver.directory);
    std::fs::create_dir_all(&folder).unwrap();
    seed(&folder, 129, 60);
    seed(&folder, 1, 8 * 86400);
    glib::MainContext::new().block_on(receiver.sweep()).unwrap();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 129);
}

#[cfg(feature = "origin")]
#[test]
fn a_click_that_runs_an_action_counts_as_a_press() {
    let taps = [Tap::Run(serde_json::json!({})), Tap::Open("/".into())];
    assert_eq!(
        taps.map(|tap| Action::Reminder(tap).presses()),
        [true, false]
    );
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_an_action_waits_for_the_focus_that_the_desktop_gives() {
    let context = glib::MainContext::default();
    for refused in [false, true] {
        let window = Window::new();
        if refused {
            window.connect_map(|window| window.set_visible(false));
        }
        let (_open, requests) = unbounded();
        let receiver = Receiver {
            directory: PathBuf::new(),
            requests,
            app: None,
            signal: None,
            first: Some(Tap::Run(serde_json::json!({}))),
            token: None,
        };
        let (input, actions) = std::sync::mpsc::channel();
        let hearing = Clicks::new(receiver).join(&window, input);
        let start = std::time::Instant::now();
        while actions.try_recv().is_err() {
            assert!(start.elapsed() < 5 * FOCUS, "no action");
            context.iteration(false);
        }
        assert_eq!(window.is_active(), !refused);
        drop(hearing);
        window.destroy();
    }
}

/// The desktop can open a window behind the one in use.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_click_passes_over_a_window_that_nobody_used() {
    let context = glib::MainContext::default();
    let (_open, requests) = unbounded();
    let clicks = Clicks::new(Receiver {
        directory: PathBuf::new(),
        requests,
        app: None,
        signal: None,
        first: None,
        token: None,
    });
    let (input, _actions) = std::sync::mpsc::channel();
    let go_to = |window: &Window| {
        window.present();
        let start = std::time::Instant::now();
        while !window.is_active() {
            assert!(start.elapsed() < 5 * FOCUS, "no focus");
            context.iteration(false);
        }
    };
    let [used, behind, other_app] = std::array::from_fn(|_| Window::new());
    go_to(&used);
    let _first = clicks.clone().join(&used, input.clone());
    let _second = clicks.clone().join(&behind, input);
    go_to(&other_app);
    assert!(!used.is_active());
    let last = || clicks.0.last().unwrap().0;
    assert!(last() == used);
    go_to(&behind);
    go_to(&other_app);
    assert!(last() == behind);
}
