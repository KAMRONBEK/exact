use super::*;
use exact_module_schema::Target;
use std::{
    sync::mpsc::{channel, Receiver},
    thread,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(5);

fn sender(policy: StreamContract) -> (Sender<f64>, Arc<Line>, Arc<Mailbox>) {
    let (output, line, mailbox) = output(policy);
    (Sender::new(Arc::new(output)), line, mailbox)
}

/// A stream of numbers that belongs to no page.
pub fn output(policy: StreamContract) -> (Output, Arc<Line>, Arc<Mailbox>) {
    let line = Arc::new(Line::new(policy, Shape::Number));
    let mailbox = Arc::<Mailbox>::default();
    let output = Output {
        line: line.clone(),
        mailbox: mailbox.clone(),
        session: Arc::new(Mutex::new(Session {
            door: exact_module_door::ModuleDoor::new(
                1,
                1,
                Target::Windows,
                vec![],
                Default::default(),
                false,
            )
            .unwrap(),
            leases: Default::default(),
            pending: Default::default(),
        })),
        key: 1,
    };
    (output, line, mailbox)
}

fn taken(line: &Line) -> (u64, Vec<f64>) {
    let (first, values) = line.take();
    let number = |value| match value {
        Ok(Value::Number(n)) => n,
        value => panic!("{value:?}"),
    };
    (first, values.into_iter().map(number).collect())
}

#[test]
fn seeded_a_lossless_stream_waits_for_the_page_and_the_others_drop_the_oldest() {
    let latest = StreamContract::LatestValue { window_ms: 16 };
    let tolerant = StreamContract::LossTolerant { capacity: 2 };
    for (policy, kept) in [(latest, vec![4.]), (tolerant, vec![3., 4.])] {
        let (sender, line, mailbox) = sender(policy);
        for value in [1., 2., 3., 4.] {
            sender.send(value).unwrap();
        }
        assert_eq!(mailbox.take(true).len(), 1, "one wake for what waits");
        assert_eq!(taken(&line), (1, kept));
    }

    let (sender, line, mailbox) = sender(StreamContract::Lossless { capacity: 2 });
    let (woken, ready) = channel();
    mailbox.wake_with(Box::new(move || woken.send(()).unwrap()));
    let (sent, progress) = channel();
    let worker = thread::spawn(move || {
        for value in [1., 2., 3.] {
            sender.send(value).unwrap();
            sent.send(value).unwrap();
        }
    });
    let next = |progress: &Receiver<f64>| progress.recv_timeout(LIMIT).unwrap();
    assert_eq!((next(&progress), next(&progress)), (1., 2.));
    assert!(progress.recv_timeout(Duration::from_millis(50)).is_err());
    ready.recv_timeout(LIMIT).unwrap();
    assert_eq!(taken(&line), (1, vec![1., 2.]));
    assert_eq!(next(&progress), 3.);
    ready.recv_timeout(LIMIT).unwrap();
    assert_eq!(taken(&line), (3, vec![3.]));
    worker.join().unwrap();
}

#[test]
fn seeded_closing_a_stream_frees_a_waiting_sender_and_runs_its_hooks() {
    let (sender, line, _) = sender(StreamContract::Lossless { capacity: 1 });
    let (told, closed) = channel();
    let hook = told.clone();
    sender.on_close(|| panic!("a hook of the provider"));
    sender.on_close(move || hook.send("then").unwrap());
    sender.send(1.).unwrap();
    let waiting = sender.clone();
    let worker = thread::spawn(move || waiting.send(2.));
    assert!(!sender.closed());
    line.close();
    assert_eq!(closed.recv_timeout(LIMIT), Ok("then"));
    assert!(worker.join().unwrap().is_err());
    assert!(sender.closed() && sender.send(3.).is_err());
    sender.on_close(move || told.send("now").unwrap());
    assert_eq!(closed.recv_timeout(LIMIT), Ok("now"));
}

#[test]
fn overflowing_a_reader_keeps_its_first_64_values() {
    let (sender, line, mail) = sender(StreamContract::Lossless { capacity: 64 });
    for i in 0..64 {
        assert!(sender.send_or_fail(i as f64));
    }
    assert!(!sender.send_or_fail(64.));
    assert!(!sender.send_or_fail(65.));
    assert_eq!(mail.take(true).len(), 1);
    assert_eq!(taken(&line), (1, (0..64).map(f64::from).collect()));
    assert!(!sender.send_or_fail(66.));
}

#[cfg(feature = "services")]
#[test]
fn global_pointer_requires_activation_and_drains_before_overflow() {
    use crate::providers::*;
    use crate::{Answer, Calls};
    use exact_module_schema::local;
    use std::fs;
    struct Recorder(std::sync::mpsc::Sender<Sender<Json>>);
    impl Service for Recorder {
        fn invoke(&mut self, ctx: &Context, method: &str, _: &Fields) -> Result<Json, String> {
            if method == "startListening" {
                return Ok(Json::Bool(true));
            }
            assert_eq!(method, "presses");
            self.0.send(ctx.sender()?).unwrap();
            Ok(Json::Null)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // Recorder supplies the installed declaration through the native service boundary.
    let module = root.join("modules/global-pointer");
    fs::create_dir_all(module.join("windows")).unwrap();
    fs::write(module.join("windows/lib.rs"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        include_str!(
            "../../../../../modules/schema/src/local/install/global-pointer/module.contract"
        ),
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{
        "app":{"id":"example.guide","name":"Guide"},
        "packages":["local/global-pointer"],
        "grants":["device.global-pointer"]
    }"#,
    )
    .unwrap();
    let page = root.join("app.contract");
    fs::write(
        &page,
        include_str!(
            "../../../../../modules/schema/src/local/install/global-pointer/example.contract"
        ),
    )
    .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&page, "windows").unwrap()
    else {
        panic!()
    };
    let schema = local::load(root, "local/global-pointer", Target::Windows).unwrap();
    exact_module_schema::codegen::generate_windows(&schema).unwrap();
    let mut grants = SessionGrants::default();
    grants.allow_capability("device.global-pointer");
    let (send, opened) = channel();
    let package = Package {
        schema,
        open: Box::new(move || Box::new(Recorder(send))),
    };
    let mut services =
        Services::start(&plan, vec![package], grants, None, Target::Windows).unwrap();
    let mail = Arc::<Mailbox>::default();
    let source = services
        .gate
        .exports
        .iter()
        .find(|(_, e)| e.operation == "startListening")
        .unwrap()
        .0
        .clone();
    services.call(&source, &[], Answer::to(1, mail.clone()));
    let Some(Mail::Called(1, Err(error))) = mail.take(true).pop() else {
        panic!("start without a press")
    };
    assert!(
        error.message.contains("UserActivationRequired"),
        "{error:?}"
    );

    let mut host = crate::Host::boot(plan, "/", services, (), (480, 360)).unwrap();
    let (wake, ready) = channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    host.frame().unwrap();
    host.press(host.find("record").unwrap()).unwrap();
    ready.recv_timeout(LIMIT).unwrap();
    host.settle().unwrap();
    let sender = opened.recv_timeout(LIMIT).unwrap();
    for i in 0..65 {
        let value = serde_json::json!({"kind":"down","screenX":i,"screenY":0,"button":0,
            "shiftKey":false,"ctrlKey":false,"altKey":false,"metaKey":false,"time":i});
        assert_eq!(sender.send_or_fail(value), i < 64);
    }
    drop(sender);
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("steps").as_deref(), Some("Steps: 64"));
    assert!(host.find("overflow").is_some());
}
