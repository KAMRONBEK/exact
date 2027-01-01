use super::*;
use std::os::unix::ffi::OsStringExt;

fn parse(args: &[&str]) -> Result<LaunchUrl, String> {
    LaunchUrl::split(&args.iter().map(OsString::from).collect::<Vec<_>>()).map(|v| v.0)
}

#[test]
fn seeded_entry_requires_a_single_local_path() {
    assert_eq!(parse(&[]).unwrap().url(), "/");
    for path in [
        "",
        "notes",
        "https://example.org",
        "//remote",
        "/a#b",
        "/a\\b",
        "/a\nb",
    ] {
        assert!(parse(&["--url", path]).is_err(), "{path:?}");
    }
    assert!(parse(&["--url", &format!("/{}", "a".repeat(8192))]).is_err());
    assert!(LaunchUrl::split(&["--url".into(), OsString::from_vec(vec![b'/', 0xff])]).is_err());
    for args in [
        &["--url"][..],
        &["--url", "/", "--verify"],
        &["--dev", "--url", "/"],
    ] {
        assert!(parse(args).is_err(), "{args:?}");
    }
    let flags = [OsString::from("--protocol")];
    assert_eq!(LaunchUrl::split(&flags).unwrap().1, &flags);
}

#[test]
fn only_an_app_that_opens_at_login_takes_the_argument_of_its_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.exact");
    std::fs::write(&path, b"app").unwrap();
    let opens = |args: &[&str]| {
        let args = args.iter().map(OsString::from).collect();
        match package_at::<false>(api::Provider::Plain, args, path.clone()) {
            Ok(opened) => matches!(opened, Some((_, false, _))),
            Err(e) => {
                assert_eq!(e, "unexpected Linux host arguments");
                false
            }
        }
    };
    assert!(opens(&[]));
    assert_eq!(opens(&["--exact-login"]), cfg!(feature = "login-item"));
    for other in ["--verify", "--dev", "--dbus", "--exact-login"] {
        assert!(!opens(&["--exact-login", other]), "{other}");
    }
}

#[test]
fn seeded_the_protocol_names_context_menus_if_the_build_has_them() {
    let named = protocol(api::Provider::Commands).contains(api::CONTEXT);
    assert_eq!(named, cfg!(feature = "context-menus"));
}

#[cfg(feature = "script-actor")]
#[test]
fn a_presenter_names_the_parts_that_it_keeps_beside_the_client() {
    use api::Provider::{Documents, Script, ScriptActor};
    let transfers = cfg!(feature = "transfers");
    for (provider, drags, keeps) in [
        (Some(Script), false, false),
        (Some(ScriptActor), transfers, false),
        (Some(Documents), false, true),
        // The update presenter.
        (None, transfers, true),
    ] {
        let named = linked(String::new(), provider);
        assert_eq!(named.contains(api::TRANSFERS), drags, "{provider:?}");
        assert_eq!(named.contains(api::CLIENT), keeps, "{provider:?}");
    }
}

/// The build looks for these parts before it copies the presenter.
#[cfg(feature = "query-clock")]
#[test]
fn only_the_window_of_live_queries_names_its_requests_and_motion() {
    for (part, linked) in [
        (api::live::READS, cfg!(feature = "reads")),
        (api::live::SENDS, cfg!(feature = "sends")),
        (api::TRANSFERS, cfg!(feature = "transfers")),
        (api::live::MOTION, cfg!(feature = "query-motion")),
    ] {
        let named = |provider| protocol(provider).contains(part);
        assert_eq!(named(api::Provider::QueryCommands), linked, "{part}");
        assert!(!named(api::Provider::TimedQueries), "{part}");
    }
}

/// Compiled code that answers `sources`, sealed with a library in `root`.
#[cfg(all(feature = "queries", feature = "app-code"))]
fn code(root: &std::path::Path, sources: &[&str]) -> api::app_code::AppCode {
    let library = root.join(api::app_code::FILE);
    std::fs::write(&library, b"library").unwrap();
    let sources = sources.iter().map(|source| source.to_string()).collect();
    let mut code = api::app_code::AppCode::new(false, sources);
    code.seal(&library).unwrap();
    code
}

#[cfg(all(feature = "query-clock", feature = "commands"))]
#[test]
fn verify_refuses_live_queries_whose_requests_the_presenter_cannot_send() {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    let named = r#"{"app":{"id":"org.example.team","name":"Team"}}"#;
    std::fs::write(path("app.json"), named).unwrap();
    std::fs::write(path(api::live::FILE), b"worker").unwrap();
    let load = |method: &str| {
        format!("source load() -> string:\n  url \"https://team.example/a\"\n{method}")
    };
    let app = |call: &str, shown: &str| {
        format!("component App:\n  resource two = twice(1) as shape number\n{call}  view:\n    column pointerdown=go:\n      text two.toString()\n{shown}")
    };
    let go = "  action go:\n    preventDefault()\n";
    let read = format!("  resource names = load() as shape string\n{go}");
    let send = "  mutation names as shape string\n  action go:\n    send names = load()\n";
    let picture = "      image \"https://team.example/a.png\" width=8 height=8 alt=\"A\"\n";
    for (source, linked) in [
        (app(go, ""), true),
        (app(go, picture), cfg!(feature = "reads")),
        (load("") + &app(&read, ""), cfg!(feature = "reads")),
        (
            load("  method \"POST\"\n") + &app(send, ""),
            cfg!(feature = "sends"),
        ),
    ] {
        std::fs::write(path("app.contract"), &source).unwrap();
        let plan = contract::compile_path(&path("app.contract")).unwrap();
        let mut app = api::live::describe(root.path(), &plan, false, "sample").unwrap();
        #[cfg(feature = "app-code")]
        {
            app.app_code = Some(code(root.path(), &[]));
        }
        api::live::seal(&mut app, &plan, &path(api::live::FILE)).unwrap();
        let bytes = api::encode(&app, &plan).unwrap();
        let provider = app.provider(&plan);
        assert_eq!(provider, api::Provider::QueryCommands);
        let opens = verify_queries(&bytes, &path(api::live::FILE), provider);
        assert_eq!(opens.is_ok(), linked, "{source}{opens:?}");
    }
}

#[cfg(all(feature = "queries", feature = "app-code"))]
#[test]
fn verify_refuses_compiled_code_of_another_build_beside_live_queries() {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    let named = r#"{"app":{"id":"org.example.team","name":"Team"}}"#;
    std::fs::write(path("app.json"), named).unwrap();
    std::fs::write(path(api::live::FILE), b"worker").unwrap();
    let source = "component App:\n  resource two = twice(1) as shape number\n  resource word = word() as shape string\n  view:\n    column:\n      text word\n      text two.toString()\n";
    std::fs::write(path("app.contract"), source).unwrap();
    let plan = contract::compile_path(&path("app.contract")).unwrap();
    let code = code(root.path(), &["word"]);
    let app = api::live::product_with_app_code(root.path(), &plan, false, "sample", code, None);
    let mut app = app.map_err(String::from).unwrap();
    api::live::seal(&mut app, &plan, &path(api::live::FILE)).unwrap();
    let provider = app.provider(&plan);
    std::fs::write(path("app.exact"), api::encode(&app, &plan).unwrap()).unwrap();
    let verify = || {
        let opened = package_at::<false>(provider, vec!["--verify".into()], path("app.exact"));
        opened.map(|opened| assert!(opened.is_none()))
    };
    assert_eq!(verify(), Ok(()));
    let library = path(api::app_code::FILE);
    std::fs::write(&library, b"another").unwrap();
    let refused = verify().unwrap_err();
    assert!(refused.contains("another build"), "{refused}");
    std::fs::remove_file(&library).unwrap();
    assert!(verify().unwrap_err().contains(api::app_code::FILE));

    // A package of queries alone is not one that this window opens.
    let mut alone = api::live::describe(root.path(), &plan, false, "sample").unwrap();
    api::live::seal(&mut alone, &plan, &path(api::live::FILE)).unwrap();
    assert_eq!(alone.provider(&plan), provider);
    std::fs::write(path("app.exact"), api::encode(&alone, &plan).unwrap()).unwrap();
    assert_eq!(verify(), Err("Missing compiled app code metadata".into()));
}

#[test]
fn seeded_entry_checks_the_router_before_opening_the_first_frame() {
    let source = r#"routes nav:
  home "/":
    note "/notes/:id: uint" ?edit: bool = false
component App:
  view:
    column:
      if top(nav).name == "note":
        text "Editor" testId="editor"
      else:
        text "Home" testId="home"
"#;
    let plan = contract::compile(source).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Plain\"\n").unwrap();
    parse(&["--url", "/"]).unwrap().check(&plain).unwrap();
    for bad in ["/missing", "/notes/abc", "/notes/1?edit=wrong"] {
        let entry = parse(&["--url", bad]).unwrap();
        assert!(entry.check(&plan).is_err(), "{bad}");
    }
    let path = "/notes/42?edit=true";
    let entry = parse(&["--url", path]).unwrap();
    assert!(entry.check(&plain).is_err());
    entry.check(&plan).unwrap();
    let mut host: crate::Host = crate::Host::boot(plan, entry.url(), (), (), (540, 480)).unwrap();
    host.frame().unwrap();
    assert_eq!(host.url(), path);
    assert!(host.find("home").is_none());
    assert_eq!(host.text("editor").as_deref(), Some("Editor"));
}

#[test]
fn seeded_entry_keeps_redirects_and_declared_not_found_destinations() {
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    note "/notes/:id: uint"
  redirect "/n/:id: uint" -> note status=301
  notfound
component App:
  view:
    text top(nav).name testId="route"
"#,
    )
    .unwrap();
    for (path, destination, screen) in [
        ("/n/7", "/notes/7", "note"),
        ("/removed", "/removed", "notfound"),
    ] {
        let entry = parse(&["--url", path]).unwrap();
        entry.check(&plan).unwrap();
        let mut host: crate::Host =
            crate::Host::boot(plan.clone(), entry.url(), (), (), (540, 480)).unwrap();
        host.frame().unwrap();
        assert_eq!(host.url(), destination);
        assert_eq!(host.text("route").as_deref(), Some(screen));
    }
}

#[test]
fn seeded_package_releases_the_input_when_decode_returns() {
    use std::rc::Rc;
    for result in [Ok(42), Err(String::from("invalid package"))] {
        let bytes: Rc<[u8]> = Rc::from([42]);
        let input = Rc::downgrade(&bytes);
        let package = Package(bytes);
        let decoded = package.decode(|data| {
            assert_eq!(data, &[42]);
            result.clone()
        });
        assert_eq!(decoded, result);
        assert!(input.upgrade().is_none());
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_window_needs_a_back_button_only_for_routes_or_dialogs() {
    use gtk4::prelude::*;
    use std::{cell::Cell, rc::Rc, sync::mpsc};

    let page = "component App:\n  view:\n    main:\n      text \"Home\"\n";
    let routed = format!("routes nav:\n  home \"/\":\n    note \"/note\"\n{page}");
    let dialog = r#"component App:
  view:
    column:
      text "Page"
      dialog id="sheet" width=200 height=100:
        text "Details"
"#;
    for (source, needs_back) in [(page, false), (routed.as_str(), true), (dialog, true)] {
        let plan = contract::compile(source).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = api::describe(dir.path(), &plan, false).unwrap();
        let options = super::super::Options::single(&app, &plan, LaunchUrl::default(), false);
        let window = new_window("Title");
        let (tx, rx) = mpsc::channel();
        let visit = Rc::new(Cell::new(None));
        let button = back_button(&window, options.system_titlebar, tx, visit.clone());
        assert_eq!(window.titlebar().is_some(), needs_back, "{source}");
        assert_eq!(button.is_some(), needs_back);
        if let Some(back) = button {
            assert!(!back.is_visible());
            back.emit_clicked();
            assert!(rx.try_recv().is_err());
            for id in [1, 7] {
                visit.set(Some(id));
                back.emit_clicked();
                assert!(matches!(rx.try_recv(), Ok(super::super::Action::Back(v)) if v == id));
            }
        }
        window.destroy();
    }
}

#[test]
fn seeded_large_package_prepares_the_display_on_the_caller() {
    let caller = std::thread::current().id();
    let serial = |bytes| {
        let id = Package(bytes)
            .prepare(
                |_| Ok(std::thread::current().id()),
                || panic!("eager display"),
            )
            .unwrap();
        assert_eq!(id, caller);
    };
    serial(vec![0; (1 << 20) - 1]);
    let mut pictures = vec![0; 128 * 1024];
    pictures[64..72].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    serial(pictures.clone());
    pictures[65536..65544].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    serial(pictures[1..].to_vec());
    let id = Package(pictures)
        .prepare(
            |_| Ok(std::thread::current().id()),
            || {
                assert_eq!(std::thread::current().id(), caller);
                Ok(())
            },
        )
        .unwrap();
    assert_ne!(id, caller);

    // Neither step may finish before both have started.
    let limit = std::time::Duration::from_secs(5);
    let (ready, reading) = std::sync::mpsc::channel();
    Package(vec![0; 1 << 20])
        .prepare(
            |_| {
                assert_ne!(std::thread::current().id(), caller);
                let (resume, paused) = std::sync::mpsc::channel();
                ready.send(resume).unwrap();
                paused.recv_timeout(limit).unwrap();
                Ok(())
            },
            || {
                assert_eq!(std::thread::current().id(), caller);
                reading.recv_timeout(limit).unwrap().send(()).unwrap();
                Ok(())
            },
        )
        .unwrap();
}

#[cfg(feature = "wayland-desktop")]
#[test]
#[ignore = "requires a named Wayland display and no GTK display"]
fn seeded_large_direct_package_opens_without_gtk() {
    let dir = tempfile::tempdir().unwrap();
    let caption = "x".repeat(1 << 20);
    let source = format!("component App:\n  view:\n    text \"{caption}\"\n");
    let plan = contract::compile(&source).unwrap();
    let app = api::describe(dir.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    assert!(bytes.len() >= 1 << 20);
    let entry = LaunchUrl::default();
    let (opened, _) = Package(bytes.clone())
        .open::<false>(api::Provider::Plain, false, &entry)
        .unwrap();
    assert_eq!(opened.id, app.id);

    let error = Package(bytes)
        .open::<false>(api::Provider::Plain, true, &entry)
        .err();
    assert_eq!(error.as_deref(), Some("wrong Linux host or launch mode"));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_only_the_package_that_opens_loads_its_fonts() {
    use super::super::fonts::width;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets/fonts")).unwrap();
    let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
    std::fs::write(dir.path().join("assets/fonts/Square.ttf"), font).unwrap();
    // A package this large is read beside the display's start.
    let caption = "x".repeat(1 << 20);
    let source = format!("font \"Square\" = \"assets/fonts/Square.ttf\"\ncomponent App:\n  view:\n    text \"{caption}\" font-family=\"Square, monospace\"\n");
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let plan = contract::compile_path(&path).unwrap();
    let app = api::describe(dir.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let entry = LaunchUrl::default();
    // The list of the `text`. The font file is not beside the test program.
    let list = crate::shaped::stack(9).unwrap();
    let unknown = width(&list);
    assert_ne!(unknown, width("monospace"));
    entry.check(&plan).unwrap();
    Package::read::<false>(&bytes, api::Provider::Plain, false, &entry).unwrap();
    assert_eq!(width(&list), unknown);
    let opened = Package(bytes).open::<false>(api::Provider::Plain, false, &entry);
    assert!(opened.is_ok());
    assert_eq!(width(&list), width("monospace"));
}

#[test]
fn seeded_large_package_reports_the_package_error_first() {
    let run = |result: Result<u32, String>| {
        Package(vec![0; 1 << 20]).prepare(|_| result.clone(), || Err("display".into()))
    };
    assert_eq!(run(Err("package".into())), Err("package".into()));
    assert_eq!(run(Ok(42)), Err("display".into()));
}

#[test]
fn seeded_window_skips_theme_probes_only_for_literal_pictures() {
    use super::super::Options;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/apple-images");
    for (child, skip) in [
        (r#"image "assets/sample.png""#, true),
        (
            "svg width=30 height=30 aria-label=\"Indicator\":\n        circle cx=15 cy=15 r=10",
            true,
        ),
        ("if on:\n        image \"assets/sample.png\"", true),
        ("if on:\n        image \"symbol:home\"", false),
        (r#"image (on ? "symbol:refresh" : "symbol:add")"#, false),
        (
            "image \"assets/sample.png\"\n      if on:\n        text \"Later\"",
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    column:\n      {child}\n"
        ))
        .unwrap();
        let app = api::describe(&root, &plan, false).unwrap();
        let options = Options::single(&app, &plan, LaunchUrl::default(), false);
        assert_eq!(options.skip_theme_row, skip, "{child}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_window_measures_the_theme_unless_only_boxes_are_possible() {
    use super::super::{text, Options};

    let [row, edges] = text::theme_row(false);
    assert!(row > 0. && edges > 0.);
    for (child, expected) in [
        ("view(width=10, height=10)", 0.),
        (r#"text("Ready")"#, row),
        (r#"input(aria-label="Title", bind=title)"#, row),
        (r#"image "symbol:home""#, row),
        ("if title != \"\":\n        text(title)", row),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state title = \"\"\n  view:\n    column:\n      {child}\n"
        ))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = api::describe(dir.path(), &plan, false).unwrap();
        let options = Options::single(&app, &plan, LaunchUrl::default(), false);
        assert_eq!(
            text::theme_row(options.skip_theme_row)[0],
            expected,
            "{child}"
        );
    }
}
