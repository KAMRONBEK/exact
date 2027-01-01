use super::super::tests::{channels, page, Pages};
use super::*;
use crate::desktop::wait_tests::wait;

fn fixture() -> (worker::Channels, Pages) {
    channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    )
}

fn refusal(why: Why) -> StartRefused {
    StartRefused {
        name: "notes".into(),
        path: "/private/data/Origin".into(),
        why,
    }
}

fn busy() -> StartRefused {
    refusal(Why::Store(Refused::Store(Refusal::Busy)))
}

#[test]
fn seeded_device_recovery_only_grants_one_busy_retry() {
    let (channels, mut pages) = fixture();
    let mut start = Startup::new(&channels, (540, 480));
    let late = Notify(channels.input.clone());
    channels.input.send(Action::Retry(1)).unwrap();
    late.wake();
    drop(late);
    let silent = refusal(Why::Silent);
    let message = silent.message();
    assert!(start.recover(silent, false).unwrap());
    assert_eq!(page(&mut pages).refusal.unwrap().message, message);
    drop(Notify(channels.input.clone()));
    // The window can change while the refusal is open.
    channels.input.send(Action::Screen(true)).unwrap();
    channels.input.send(Action::Retry(2)).unwrap();
    assert!(start.recover(busy(), false).unwrap());
    assert!(pages.try_recv().is_err());
    assert!(start.seen.full);
    drop(Notify(channels.input.clone()));
    channels.input.send(Action::End).unwrap();
    assert!(!start.recover(busy(), false).unwrap());
    assert_eq!(page(&mut pages).refusal.unwrap().id, 2);
}

#[test]
fn seeded_device_recovery_closes_during_grace_release_and_handoff() {
    for (why, actions, prompted) in [
        (busy(), vec![Action::End], false),
        (
            refusal(Why::Silent),
            vec![Action::Retry(1), Action::Wake, Action::End],
            true,
        ),
        (
            refusal(Why::Silent),
            vec![Action::WriterReleased, Action::Retry(1), Action::End],
            true,
        ),
    ] {
        let (channels, mut pages) = fixture();
        let mut start = Startup::new(&channels, (540, 480));
        for action in actions {
            channels.input.send(action).unwrap();
        }
        assert!(!start.recover(why, false).unwrap());
        assert_eq!(pages.try_recv().is_ok(), prompted);
    }
}

#[test]
fn seeded_device_recovery_respects_the_store_and_launcher() {
    for (why, dev) in [
        (busy(), true),
        (refusal(Why::Silent), true),
        (refusal(Why::Descriptor), false),
        (
            refusal(Why::Store(Refused::Store(Refusal::NotAByteStore))),
            false,
        ),
    ] {
        let (channels, mut pages) = fixture();
        let mut start = Startup::new(&channels, (540, 480));
        let message = why.message();
        channels.input.send(Action::End).unwrap();
        assert_eq!(start.recover(why, dev), Err(message));
        assert!(pages.try_recv().is_err());
    }
    let (channels, mut pages) = fixture();
    let mut start = Startup::new(&channels, (540, 480));
    for error in [
        Refusal::Full,
        Refusal::AccessDenied("denied".into()),
        Refusal::HostFailure("failed".into()),
    ] {
        let why = refusal(Why::Store(Refused::Store(error)));
        let message = why.message();
        channels.input.send(Action::End).unwrap();
        assert!(!start.recover(why, false).unwrap());
        assert_eq!(page(&mut pages).refusal.unwrap().message, message);
    }
}

#[cfg(feature = "script")]
#[test]
fn a_collection_script_knows_the_window_on_its_first_call() {
    use crate::desktop::screen::tests::facts;
    use exact_engine_api::Calls;
    let root = tempfile::tempdir().unwrap();
    let notes = include_str!("../../../../../apps/notes/fixtures/local/app.contract");
    let source = facts::script_source(notes, "Notebook");
    let module =
        "export function theme(s: string, reduced: boolean, full: boolean): string { return s; }";
    std::fs::write(root.path().join("app.ts"), module).unwrap();
    let (app, envelope) = super::super::tests::compiled(root.path(), &source);
    let (mut channels, _pages) = fixture();
    let system = appearance::System {
        dark: true,
        reduced: true,
        ..Default::default()
    };
    for action in [
        Action::Appearance(system),
        Action::Screen(true),
        Action::Size(540, 480),
    ] {
        channels.input.send(action).unwrap();
    }
    let size = first_size(&channels.events, |action| channels.seen.hear(action))
        .unwrap()
        .unwrap();
    let font = facts::font();
    let mut start = Startup::new(&channels, size);
    let mut session = start
        .connect(&app, envelope, root.path().join("Origin"), font, false)
        .unwrap()
        .unwrap();
    start
        .open(&mut session.engine.0, &WallPoll::start(wall::read).unwrap())
        .unwrap();
    turn(&mut session);
    let calls = session.engine.0.take_calls();
    let notify = channels.input.clone();
    drain(
        session.begin_close(move || {
            let _ = notify.send(Action::Wake);
        }),
        &channels.events,
    )
    .unwrap();
    facts::check_first_call(calls);
}

const COUNTED: &str = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource total = counted() as shape number
  view:
    column:
      text `${total}`
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          text note.title height=48
"#;

type Opened = (api::App, exact_plan::collection::CollectionPlan);

/// An app with neither app code nor packages.
fn plain(root: &std::path::Path) -> Opened {
    let source = COUNTED
        .replace("  resource total = counted() as shape number\n", "")
        .replace("${total}", "Notes");
    super::super::tests::compiled(root, &source)
}

#[cfg(feature = "script")]
fn scripted(root: &std::path::Path) -> Opened {
    let module = "export function counted(): number { return 1; }";
    std::fs::write(root.join("app.ts"), module).unwrap();
    super::super::tests::compiled(root, COUNTED)
}

#[cfg(feature = "app-code")]
fn counted() -> api::app_code::AppCode {
    api::app_code::AppCode::new(false, vec!["counted".into()])
}

/// The manifest and source of an app, compiled for this host.
#[cfg(feature = "app-code")]
fn envelope(root: &std::path::Path, manifest: serde_json::Value, source: &str) -> Vec<u8> {
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let entry = root.join("app.contract");
    std::fs::write(&entry, source).unwrap();
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported_for_target(&entry, "linux").unwrap()
    else {
        panic!("expected a collection")
    };
    compiled.envelope
}

#[cfg(feature = "app-code")]
fn compiled_code(root: &std::path::Path) -> Opened {
    let manifest = serde_json::json!({"app": {"id": "org.example.notes", "name": "Notes"}});
    let bytes = envelope(root, manifest, COUNTED);
    let (app, plan) = api::origin::describe_app_code(root, bytes, false, counted(), None).unwrap();
    api::origin::decode_app_code::<false>(&api::encode(&app, &plan).unwrap(), false).unwrap()
}

#[cfg(all(feature = "app-code", feature = "login-item"))]
fn compiled_code_and_package(root: &std::path::Path) -> Opened {
    let package = exact_module_schema::local::login_item::PACKAGE_ID;
    let manifest = serde_json::json!({
        "app": {"id": "org.example.notes", "name": "Notes"},
        "packages": [package],
    });
    let source = COUNTED
        .replace(
            "  resource total",
            "  resource login = loginItem() as shape LoginItem\n  resource total",
        )
        .replace("${total}", "${current(login)} ${total}");
    let source = format!("use loginItem, LoginItem from \"{package}\"\n{source}");
    let linked = api::providers::Linked {
        collection: Some(envelope(root, manifest, &source)),
        ..Default::default()
    };
    let envelope = linked.envelope_for(true).unwrap().unwrap();
    let app = linked
        .describe_with_app_code(root, envelope.plan(), false, Some(counted()))
        .unwrap();
    (app, envelope)
}

/// Another copy of the app holds the store. The start that follows its close reads the package
/// again.
#[test]
fn seeded_device_recovery_opens_the_collection_of_each_kind_of_app() {
    let kinds: &[(&str, fn(&std::path::Path) -> Opened)] = &[
        ("neither", plain),
        #[cfg(feature = "script")]
        ("app.ts", scripted),
        #[cfg(feature = "app-code")]
        ("app.rs", compiled_code),
        #[cfg(all(feature = "app-code", feature = "login-item"))]
        ("app.rs and a package", compiled_code_and_package),
    ];
    for (kind, open) in kinds {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Origin");
        let start = |channels: &worker::Channels, path| {
            let (app, envelope) = open(root.path());
            let font = crate::desktop::screen::tests::facts::font();
            Startup::new(channels, (540, 480)).connect(&app, envelope, path, font, false)
        };
        let close = |session: Started<Local>, channels: &worker::Channels| {
            let notify = channels.input.clone();
            let closing = session.begin_close(move || {
                let _ = notify.send(Action::Wake);
            });
            drain(closing, &channels.events).unwrap();
        };
        let (channels, _pages) = fixture();
        let first = start(&channels, path.clone()).unwrap().expect(kind);
        std::thread::scope(|scope| {
            let (waiting, mut pages) = fixture();
            let input = waiting.input.clone();
            let second = scope.spawn(move || {
                let session = start(&waiting, path)?;
                Ok::<_, String>(session.map(|session| close(session, &waiting)).is_some())
            });
            let Some(refused) = wait(pages.next()).flatten() else {
                panic!("{kind}: {:?}", second.join().unwrap());
            };
            assert_eq!(refused.unwrap().refusal.unwrap().id, 1, "{kind}");
            close(first, &channels);
            input.send(Action::Retry(1)).unwrap();
            assert_eq!(second.join().unwrap(), Ok(true), "{kind}");
        });
    }
}

/// Where another thread starts the writer, the directory can be free before the window hears why
/// the start was refused.
#[test]
fn seeded_device_recovery_remembers_a_release_that_came_first() {
    let root = tempfile::tempdir().unwrap();
    let (app, envelope) = plain(root.path());
    let (channels, mut pages) = fixture();
    let input = channels.input.clone();
    std::thread::scope(|scope| {
        let window = scope.spawn(move || {
            let tries = std::cell::Cell::new(0);
            let attempt = |start: &mut Startup, _| {
                tries.set(tries.get() + 1);
                if tries.get() == 2 {
                    return Ok(Attempt::Ready(()));
                }
                drop(Notify(channels.input.clone()));
                start.receive(None)?;
                Ok(Attempt::Refused(refusal(Why::Silent)))
            };
            Startup::new(&channels, (540, 480)).retried(&app, envelope, false, attempt)
        });
        assert_eq!(page(&mut pages).refusal.unwrap().id, 1);
        input.send(Action::Retry(1)).unwrap();
        let again = wait(pages.next()).flatten();
        // A window that asked again still waits for an answer.
        let _ = input.send(Action::End);
        assert!(again.is_none(), "the window asked again");
        assert_eq!(window.join().unwrap(), Ok(Some(())));
    });
}
