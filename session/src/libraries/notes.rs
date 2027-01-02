//! The Notes fixture uses the same two app libraries on Android and in a hostless session.
use super::*;
use exact_plan::Value::{self, Bool, Number};
use std::{fs, sync::mpsc};

struct Page {
    host: HostlessLibraries,
    wakes: mpsc::Receiver<crate::Msg>,
    next: u64,
}

impl Page {
    fn open(built: &BuiltLibrary, plan: &exact_plan::Plan) -> Self {
        let (tell, wakes) = mpsc::channel();
        let host = HostlessLibraries::open(
            built,
            plan,
            None,
            None,
            vec![],
            |_, _| unreachable!(),
            Arc::new(|_| unreachable!()),
            tell,
        )
        .unwrap();
        Self {
            host,
            wakes,
            next: 0,
        }
    }

    fn send(&mut self, name: &str, args: Vec<Value>) -> u64 {
        self.next += 1;
        let key = self.next;
        let issued = Issued {
            capability: session_capability(),
            target: String::new(),
        };
        let args = if args.is_empty() {
            vec![]
        } else {
            vec![Value::record(args)]
        };
        assert!(
            self.host.libraries.ask(
                key,
                LibraryCall {
                    key,
                    issued,
                    reader: None
                },
                name,
                Value::list(args).to_bytes()
            ),
            "{name}"
        );
        key
    }

    fn until<T>(&mut self, mut check: impl FnMut(&mut Libraries<LibraryCall>) -> Option<T>) -> T {
        let stop = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(value) = check(&mut self.host.libraries) {
                return value;
            }
            self.wakes
                .recv_timeout(stop.saturating_duration_since(Instant::now()))
                .unwrap();
        }
    }

    fn call(&mut self, name: &str, args: Vec<Value>) -> Result<Value, String> {
        let ticket = self.send(name, args);
        self.until(|libraries| {
            let (call, Reply::Called(result)) = libraries.answers().pop()? else {
                panic!("expected a reply")
            };
            assert_eq!(call.key, ticket, "{name} received {result:?}");
            Some(
                result
                    .map(|bytes| Value::from_bytes(&bytes).unwrap())
                    .map_err(|failure| failure.message),
            )
        })
    }

    fn stream(&mut self, name: &str, count: f64, how: &str, wanted: usize) -> Vec<Value> {
        let key = self.send(name, vec![Number(count), Value::str(how)]);
        self.read(key, wanted)
    }

    fn read(&mut self, key: u64, wanted: usize) -> Vec<Value> {
        let mut values = Vec::new();
        self.until(|libraries| {
            libraries.drain_streams(true, |notice| match notice {
                StreamNotice::Opened { cap, .. } => assert_eq!(cap.key, key),
                StreamNotice::Sample {
                    cap,
                    sample: StreamSampleData::Bytes(bytes),
                    ..
                } => {
                    assert_eq!(cap.key, key);
                    values.push(Value::from_bytes(&bytes).unwrap());
                }
                StreamNotice::Ended { .. } => assert!(values.len() >= wanted),
                StreamNotice::Failed { failure, .. } => panic!("{}", failure.message),
                _ => panic!("expected a record"),
            });
            (values.len() >= wanted).then_some(())
        });
        self.host.libraries.retain(|cap| cap.key != key);
        values
    }
}

#[test]
#[ignore = "hourly: compiles the two Android fixture providers for this host"]
fn notes_and_feed_keep_separate_state_and_release_their_calls() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/android-runtime/tests/notes");
    for module in ["my-notes", "feed"] {
        let folder = Path::new("modules").join(module);
        fs::create_dir_all(app.join(&folder)).unwrap();
        for file in ["app.rs", "Cargo.toml", "Cargo.lock", "module.contract"] {
            fs::copy(
                fixture.join(&folder).join(file),
                app.join(&folder).join(file),
            )
            .unwrap();
        }
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.notes","name":"Notes"},"packages":["local/my-notes","local/feed"]}"#,
    )
    .unwrap();
    let path = app.join("app.contract");
    fs::write(
        &path,
        r#"use count from "local/my-notes"
use sent, Sent from "local/feed"
component App:
  resource n = count() as shape number
  resource total = sent() as shape Sent
  view:
    text "Notes"
"#,
    )
    .unwrap();
    // The test calls every operation, even those unavailable to a page (bytes).
    let plan = contract::app_code_plans(app, None, None).unwrap().whole;
    let built = build_library(app, &plan, &[Language::Rust], &[]).unwrap();
    let mut page = Page::open(&built, &plan);
    let text = Value::str;
    assert_eq!(
        page.call("local/my-notes.count", vec![]).unwrap(),
        Number(1.)
    );
    let wait = page.send("local/my-notes.wait", vec![]);
    let kept = page
        .call(
            "local/my-notes.keep",
            vec![Bool(true), Number(6.), text("Heron")],
        )
        .unwrap();
    assert_eq!(
        kept,
        Value::record(vec![
            Value::Option(None),
            Bool(false),
            Number(3.),
            Value::list(vec![text("bird"), text("é😀")]),
            text("Heron")
        ])
    );
    page.host.libraries.retain(|cap| cap.key != wait);
    assert_eq!(
        page.call("local/my-notes.count", vec![]).unwrap(),
        Number(2.)
    );
    assert_eq!(
        page.call("local/my-notes.blank", vec![text("/wAB")])
            .unwrap(),
        text("AAAA")
    );
    for bad in ["AB==", "AAB=", "AA", "A===", "AA=A", "-_-_", "AAA\n"] {
        assert!(page.call("local/my-notes.blank", vec![text(bad)]).is_err());
    }
    let copy = page
        .call("local/my-notes.copy", vec![text("/wAB"), text("@0")])
        .unwrap();
    assert_eq!(
        copy,
        Value::record(vec![Value::Option(None), text("/wAB"), text("@0")])
    );
    let scan = page
        .call("local/my-notes.scan", vec![Bool(true), text("/wAB")])
        .unwrap();
    assert_eq!(
        scan,
        Value::record(vec![
            Value::Option(Some(text("AP/+").into())),
            Value::list(vec![Value::record(vec![
                Number(1.),
                Value::list(vec![text("/wAB"), text("")])
            ])]),
            text("/wAB"),
        ])
    );
    assert!(page
        .call("local/my-notes.fail", vec![text("bad note")])
        .unwrap_err()
        .contains("bad note"));
    assert_eq!(
        page.call("local/my-notes.count", vec![]).unwrap(),
        Number(3.)
    );
    let frames = page.stream("local/feed.frames", 3., "stay", 3);
    assert_eq!(frames[0], Value::record(vec![text("/wAB"), text("notes")]));
    let messages = page.stream("local/feed.messages", 12., "stay", 12);
    for (index, message) in messages.iter().enumerate() {
        assert_eq!(
            *message,
            Value::record(vec![
                Number((index + 1) as f64),
                Value::Option(Some(text("é😀").into()))
            ])
        );
    }
    assert_eq!(page.stream("local/feed.messages", 2., "hold", 1).len(), 1);
    page.call("local/feed.go", vec![]).unwrap();
    let folder = page
        .host
        .services
        .private_root()
        .parent()
        .unwrap()
        .join("modules/my-notes");
    assert!(folder.join("waits").exists());
    let services = page.host.services.clone();
    drop(page);
    let closed = folder.join("closed");
    let stop = Instant::now() + Duration::from_secs(15);
    while fs::read_to_string(&closed).unwrap_or_default().is_empty() {
        assert!(Instant::now() < stop, "the provider did not close");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(fs::read_to_string(closed).unwrap(), "3");
    drop(services);
    let mut other = Page::open(&built, &plan);
    assert_eq!(
        other.call("local/my-notes.count", vec![]).unwrap(),
        Number(1.)
    );

    // Withhold display frames until the producer has sent the whole burst.
    for (name, total, expected) in [
        ("local/feed.recent", 5., vec![Number(4.), Number(5.)]),
        ("local/feed.newest", 10., vec![Number(5.)]),
    ] {
        let ticket = other.send(name, vec![Number(5.), text("stay")]);
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let sent = other.call("local/feed.sent", vec![]).unwrap();
            let Value::Record(fields) = sent else {
                panic!("missing counters")
            };
            if fields[2] == Number(total) {
                break;
            }
            assert!(Instant::now() < deadline, "{name} stopped at {fields:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(other.read(ticket, expected.len()), expected);
    }
    let rejected = other.send("local/feed.messages", vec![Number(1.), text("refuse")]);
    let reason = other.until(|libraries| {
        let mut failure = None;
        libraries.drain_streams(true, |notice| {
            if let StreamNotice::Failed {
                cap,
                failure: reason,
                ..
            } = notice
            {
                assert_eq!(cap.key, rejected);
                failure = Some(reason.message.clone());
            }
        });
        failure
    });
    assert!(reason.contains("no such room"), "{reason}");
    // An invalid turn ends this instance. A new call opens a fresh one.
    for failure in ["infinite", "panic"] {
        assert!(other
            .call("local/my-notes.fail", vec![text(failure)])
            .is_err());
        assert_eq!(
            other.call("local/my-notes.count", vec![]).unwrap(),
            Number(1.)
        );
        let Value::Record(sent) = other.call("local/feed.sent", vec![]).unwrap() else {
            panic!("missing counters")
        };
        assert_eq!(sent[2], Number(10.));
    }
}
