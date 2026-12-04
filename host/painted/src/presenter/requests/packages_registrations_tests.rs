use super::*;
use serde_json::json;

thread_local! {
    static PROBE: RefCell<Option<Reply>> = const { RefCell::new(None) };
    static CALLS: RefCell<Vec<(&'static str, Option<u64>)>> = const { RefCell::new(Vec::new()) };
}

struct Fixture(Context);

impl Package for Fixture {
    fn new(context: Context) -> Self {
        Self(context)
    }

    fn later(&mut self, name: &str, args: &Json, _: Option<&Json>, reply: Reply) {
        if name == "status" {
            PROBE.with(|probe| {
                assert!(probe.replace(Some(reply)).is_none());
            });
        } else if name == "tally" {
            self.0.emit("tallied", json!([1]));
            self.0.changed("fixture.tallyStatus");
            reply.send(json!({"count": 1}));
        } else if name == "publish" {
            let file = args["file"].as_str().unwrap();
            let mut pixmap = tiny_skia::Pixmap::new(16, 16).unwrap();
            pixmap.fill(tiny_skia::Color::from_rgba8(64, 128, 192, 255));
            let encoded = pixmap.encode_png().unwrap();
            let path = self.0.temporary().join(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, &encoded).unwrap();
            let image = crate::package::PublishedImage::new(&encoded, pixmap).unwrap();
            self.0.publish_image(&format!("app:/tmp/{file}"), image);
            reply.send(json!({"published": true}));
        } else {
            CALLS.with(|calls| calls.borrow_mut().push(("install", self.0.registration())));
            reply.send(json!({"installed": true}));
        }
    }

    fn release(&mut self, name: &str, _: Option<&Json>) {
        if name == "logged" {
            self.0.log("released before reload");
        }
        CALLS.with(|calls| calls.borrow_mut().push(("release", self.0.registration())));
    }

    fn foreground(&mut self, _: bool) {
        CALLS.with(|calls| {
            calls
                .borrow_mut()
                .push(("foreground", self.0.registration()))
        });
    }
}

fn dispatch(
    packages: &mut Packages,
    body: Json,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> std::sync::mpsc::Receiver<Json> {
    let (tx, rx) = std::sync::mpsc::channel();
    let reply = exact_runner::Reply::new(move |outcome| {
        let exact_runner::Outcome::Response(response) = outcome else {
            panic!("the fixture answers JSON");
        };
        tx.send(serde_json::from_slice(&response.body).unwrap())
            .unwrap();
    });
    packages.dispatch(body.to_string().as_bytes(), reply, 0., wake);
    rx
}

#[test]
fn a_registration_closed_during_preflight_aborts_before_later() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let registration = 23;
    let read = json!({
        "extension": "fixture", "source": "read", "registration": registration,
        "admit": {"status": "status", "field": "state"}
    });
    let reply = dispatch(&mut packages, read, &wake);
    assert!(reply.try_recv().is_err());
    let status = PROBE
        .with(|probe| probe.take())
        .expect("the preflight is open");
    let close = json!({"extension": "fixture", "release": "read", "registration": registration, "args": {}});
    dispatch(&mut packages, close, &wake).try_recv().unwrap();
    status.send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(reply.try_recv().unwrap()["error"], "AbortError");
    assert_eq!(CALLS.with(RefCell::take), [("release", Some(registration))]);
}

#[test]
fn resetting_registrations_preserves_an_unnumbered_preflight() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let reply = dispatch(
        &mut packages,
        json!({"extension": "fixture", "send": "ordinary", "admit": {"status": "status", "field": "state"}}),
        &wake,
    );
    packages.reset_registrations();
    PROBE
        .with(|probe| probe.take())
        .unwrap()
        .send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(reply.try_recv().unwrap()["installed"], true);
    assert_eq!(CALLS.with(RefCell::take), [("install", None)]);
}

#[test]
fn an_installed_registration_is_released_by_its_number() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let registration = 29;
    let read = json!({
        "extension": "fixture", "source": "read", "registration": registration,
        "admit": {"status": "status", "field": "state"}
    });
    let reply = dispatch(&mut packages, read, &wake);
    PROBE
        .with(|probe| probe.take())
        .unwrap()
        .send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(reply.try_recv().unwrap()["installed"], true);
    assert_eq!(CALLS.with(RefCell::take), [("install", Some(registration))]);
    let close = json!({"extension": "fixture", "release": "read", "registration": registration, "args": {}});
    dispatch(&mut packages, close, &wake).try_recv().unwrap();
    assert_eq!(CALLS.with(RefCell::take), [("release", Some(registration))]);
    let (_, _, context) = &packages.made[0];
    assert!(context.0.registrations.borrow().is_empty());
    let read = json!({"extension": "fixture", "source": "read"});
    dispatch(&mut packages, read, &wake).try_recv().unwrap();
    assert_eq!(CALLS.with(RefCell::take), [("install", None)]);
}

#[test]
fn malformed_registration_envelopes_are_refused() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    for mut body in [
        json!({"registration": 7}),
        json!({"source": "", "registration": 9}),
        json!({"source": "read", "registration": 0}),
        json!({"source": "read", "registration": 1u64 << 53}),
        json!({"source": "read", "registration": true}),
        json!({"source": "read", "registration": "9"}),
        json!({"source": "read", "registration": 1.5}),
        json!({"source": "read", "dispose": ["x"], "registration": 9}),
        json!({"source": "read", "registration": 7, "args": []}),
        json!({"source": "read", "registration": 7, "args": null}),
        json!({"source": "read", "registration": 7, "args": "bad"}),
        json!({"source": "read", "registration": 7, "args": 1}),
        json!({"source": "read", "registration": 7, "args": true}),
        json!({"release": "read", "registration": 9}),
        json!({"release": "read", "args": {}, "foreground": false, "registration": 9}),
        json!({"send": "ordinary", "registration": 9}),
    ] {
        body["extension"] = json!("fixture");
        assert!(!is_numbered_read(body.to_string().as_bytes()), "{body}");
        let (tx, rx) = std::sync::mpsc::channel();
        packages.dispatch(
            body.to_string().as_bytes(),
            exact_runner::Reply::new(move |outcome| tx.send(outcome).unwrap()),
            0.,
            &wake,
        );
        let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
            panic!("the refusal must have a response status");
        };
        assert_eq!(response.status, 500, "{body}");
        let answer: Json = serde_json::from_slice(&response.body).unwrap();
        assert_eq!(answer["error"], "TypeError");
    }
    assert!(CALLS.with(RefCell::take).is_empty());
    assert!(packages.made.is_empty());
}

#[test]
fn queued_package_calls_announce_to_the_replacement_runner() {
    use crate::presenter::{PainterChoice, Presenter};

    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_packages(vec![Entry::of::<Fixture>("fixture")]);
    let handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    handler(
        br#"{"extension":"fixture","send":"tally","args":{"by":1}}"#.to_vec(),
        exact_runner::Reply::new(move |outcome| tx.send(outcome).unwrap()),
    );
    presenter.reload(&plan, ()).unwrap();
    presenter.modules_in();
    assert!(rx.try_recv().is_ok());
    assert!(presenter.host.runner().has_announced());
}

#[test]
fn replacing_a_runner_clears_registrations_on_the_same_adapter() {
    use crate::presenter::{PainterChoice, Presenter};

    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_packages(vec![Entry::of::<Fixture>("fixture")]);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    for registration in 1..=65 {
        let packages = &mut presenter.requests.packages;
        let body = json!({"extension": "fixture", "source": "read", "registration": registration});
        dispatch(packages, body.clone(), &wake).try_recv().unwrap();
        let released_number = registration + 65;
        let mut released_read = body.clone();
        released_read["registration"] = json!(released_number);
        dispatch(packages, released_read, &wake).try_recv().unwrap();
        assert_eq!(
            CALLS.with(RefCell::take),
            [
                ("install", Some(registration)),
                ("install", Some(released_number))
            ]
        );
        let context = packages.made[0].2.clone();
        let mut deferred = body.clone();
        deferred["admit"] = json!({"status": "status", "field": "state"});
        let reply = dispatch(packages, deferred, &wake);
        let status = PROBE
            .with(|probe| probe.take())
            .expect("the preflight is open");
        let (tx, queued) = std::sync::mpsc::channel();
        let queued_reply = exact_runner::Reply::new(move |answer| tx.send(answer).unwrap());
        let handler = presenter
            .host
            .runner()
            .native_slot()
            .extension_handler()
            .unwrap();
        handler(body.to_string().into_bytes(), queued_reply);
        let close = json!({
            "extension": "fixture", "release": "read", "args": {}, "registration": released_number,
        });
        let idle = json!({"extension": "fixture", "release": "read"});
        let (bodies, expected) = if registration % 2 == 0 {
            ([idle, close], [None, Some(released_number)])
        } else {
            ([close, idle], [Some(released_number), None])
        };
        let releases = bodies.map(|body| {
            let (tx, reply) = std::sync::mpsc::channel();
            handler(
                body.to_string().into_bytes(),
                exact_runner::Reply::new(move |answer| tx.send(answer).unwrap()),
            );
            reply
        });

        if registration == 1 {
            assert!(presenter.reload(b"invalid plan", ()).is_err());
            assert!(reply.try_recv().is_err());
            assert!(queued.try_recv().is_err());
            assert!(releases.iter().all(|reply| reply.try_recv().is_err()));
        }
        presenter.reload(&plan, ()).unwrap();
        assert_eq!(reply.try_recv().unwrap()["error"], "AbortError");
        let exact_runner::Outcome::Response(response) = queued.try_recv().unwrap() else {
            panic!("a discarded call must answer JSON");
        };
        assert_eq!(
            serde_json::from_slice::<Json>(&response.body).unwrap()["error"],
            "AbortError"
        );
        let released_before_rebind = releases.each_ref().map(|reply| reply.try_recv());
        status.send(json!({"state": "granted"}));
        presenter.modules_in();
        for release in released_before_rebind {
            let exact_runner::Outcome::Response(response) =
                release.expect("the release answered during replacement")
            else {
                panic!("a release must answer JSON");
            };
            assert_eq!(
                serde_json::from_slice::<Json>(&response.body).unwrap(),
                json!({})
            );
        }
        assert_eq!(
            CALLS.with(RefCell::take),
            expected.map(|registration| ("release", registration))
        );
        let (_, _, rebound) = &presenter.requests.packages.made[0];
        assert!(Rc::ptr_eq(&rebound.0, &context.0));
        assert!(context.0.registrations.borrow().is_empty());
    }
}

#[test]
fn app_module_messages_with_a_registration_field_survive_reload() {
    use crate::presenter::{PainterChoice, Presenter, Request};

    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_requests();
    let handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let save = |body: &str| {
        let (tx, received) = std::sync::mpsc::channel();
        handler(
            body.as_bytes().to_vec(),
            exact_runner::Reply::new(move |answer| tx.send(answer).unwrap()),
        );
        received
    };
    let queued = r#"{"operation":"save","registration":42}"#;
    let late = r#"{"operation":"save"}"#;
    let queued_reply = save(queued);
    presenter.reload(&plan, ()).unwrap();
    let late_reply = save(late);
    presenter.modules_in();
    for (body, received) in [(queued, queued_reply), (late, late_reply)] {
        assert!(
            received.try_recv().is_err(),
            "only the shell answers {body}"
        );
        let id = presenter
            .requests
            .queued
            .iter()
            .find_map(|(id, request)| {
                matches!(request, Request::Module(json) if json == body).then_some(*id)
            })
            .expect("the app module's message reached the shell");
        assert!(presenter.answer_request(id, Some(r#"{"saved":true}"#)));
        let exact_runner::Outcome::Response(response) = received.try_recv().unwrap() else {
            panic!("the shell must answer JSON");
        };
        assert_eq!(
            serde_json::from_slice::<Json>(&response.body).unwrap(),
            json!({"saved": true})
        );
    }
}

#[test]
fn numbered_emits_keep_the_captured_number_after_release() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let (tx, events) = std::sync::mpsc::channel();
    let native = exact_runner::Native::default();
    native.on_changed(Some(Arc::new(move |topic| {
        tx.send(topic.to_owned()).unwrap()
    })));
    packages.slot(native);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let registration = 17;
    let read = json!({"extension": "fixture", "source": "read", "registration": registration});
    dispatch(&mut packages, read, &wake).try_recv().unwrap();
    let captured = match CALLS.with(RefCell::take).as_slice() {
        [("install", Some(number))] => *number,
        other => panic!("expected install with captured number, got {other:?}"),
    };
    assert_eq!(captured, registration);
    let context = packages.made[0].2.clone();
    assert_eq!(context.registration(), None);
    let close =
        json!({"extension": "fixture", "release": "read", "registration": captured, "args": {}});
    dispatch(&mut packages, close, &wake).try_recv().unwrap();
    assert_eq!(CALLS.with(RefCell::take), [("release", Some(captured))]);
    assert_eq!(context.registration(), None);
    context.emit_for(captured, "down", json!(["first"]));
    context.emit("down", json!(["second"]));
    for (args, number) in [("first", json!(registration)), ("second", Json::Null)] {
        let event = events.try_recv().unwrap();
        let event: Json =
            serde_json::from_str(event.strip_prefix("exact-event:").unwrap()).unwrap();
        assert_eq!(event["args"], json!([args]));
        assert_eq!(event["registration"], number);
    }
}

#[test]
fn registration_number_is_cleared_after_read_and_release() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    dispatch(
        &mut packages,
        json!({"extension": "fixture", "source": "read", "registration": 37}),
        &wake,
    )
    .try_recv()
    .unwrap();
    dispatch(
        &mut packages,
        json!({"extension": "fixture", "foreground": false}),
        &wake,
    )
    .try_recv()
    .unwrap();
    dispatch(
        &mut packages,
        json!({"extension": "fixture", "release": "read", "args": {}, "registration": 37}),
        &wake,
    )
    .try_recv()
    .unwrap();
    dispatch(
        &mut packages,
        json!({"extension": "fixture", "foreground": true}),
        &wake,
    )
    .try_recv()
    .unwrap();
    assert_eq!(
        CALLS.with(RefCell::take),
        [
            ("install", Some(37)),
            ("foreground", None),
            ("release", Some(37)),
            ("foreground", None),
        ]
    );
}

#[test]
fn reload_preserves_order_of_unnumbered_read_and_whole_source_release() {
    use crate::presenter::{PainterChoice, Presenter};

    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_packages(vec![Entry::of::<Fixture>("fixture")]);
    let handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let (tx_read, read_rx) = std::sync::mpsc::channel();
    handler(
        json!({"extension": "fixture", "source": "getScreenDetails"})
            .to_string()
            .into_bytes(),
        exact_runner::Reply::new(move |answer| tx_read.send(answer).unwrap()),
    );
    let (tx_release, release_rx) = std::sync::mpsc::channel();
    handler(
        json!({"extension": "fixture", "release": "getScreenDetails"})
            .to_string()
            .into_bytes(),
        exact_runner::Reply::new(move |answer| tx_release.send(answer).unwrap()),
    );
    presenter.reload(&plan, ()).unwrap();
    presenter.modules_in();
    assert!(read_rx.try_recv().is_ok());
    assert!(release_rx.try_recv().is_ok());
    assert_eq!(
        CALLS.with(RefCell::take),
        [("install", None), ("release", None)]
    );
}

#[test]
fn late_worker_call_from_replaced_generation_aborts_without_inserting() {
    use crate::presenter::{PainterChoice, Presenter};

    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_packages(vec![Entry::of::<Fixture>("fixture")]);
    let old_handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    presenter.reload(&plan, ()).unwrap();

    for number in 1..=65u64 {
        let (tx, rx) = std::sync::mpsc::channel();
        old_handler(
            json!({"extension": "fixture", "source": "read", "registration": number})
                .to_string()
                .into_bytes(),
            exact_runner::Reply::new(move |answer| {
                let _ = tx.send(answer);
            }),
        );
        let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
            panic!("stale handler must answer JSON");
        };
        assert_eq!(
            serde_json::from_slice::<Json>(&response.body).unwrap()["error"],
            "AbortError"
        );
    }
    presenter.modules_in();
    assert!(CALLS.with(RefCell::take).is_empty());

    let new_handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    new_handler(
        json!({"extension": "fixture", "source": "read", "registration": 100})
            .to_string()
            .into_bytes(),
        exact_runner::Reply::new(move |answer| tx.send(answer).unwrap()),
    );
    presenter.modules_in();
    let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
        panic!("current handler must answer JSON");
    };
    assert_eq!(
        serde_json::from_slice::<Json>(&response.body).unwrap()["installed"],
        true
    );
    assert_eq!(CALLS.with(RefCell::take), [("install", Some(100))]);
}

#[test]
fn whole_source_release_aborts_pending_unnumbered_preflight() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let read = json!({
        "extension": "fixture", "source": "watch",
        "admit": {"status": "status", "field": "state"}
    });
    let reply = dispatch(&mut packages, read, &wake);
    assert!(reply.try_recv().is_err());
    let status = PROBE
        .with(|probe| probe.take())
        .expect("the preflight is open");
    let release = json!({"extension": "fixture", "release": "watch"});
    dispatch(&mut packages, release.clone(), &wake)
        .try_recv()
        .unwrap();
    assert_eq!(reply.try_recv().unwrap()["error"], "AbortError");
    status.send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(CALLS.with(RefCell::take), [("release", None)]);

    // A whole-source release must not abort a pending send or a numbered registration.
    for call in [
        json!({
            "extension": "fixture", "send": "watch", "request": 7,
            "admit": {"status": "status", "field": "state"}
        }),
        json!({
            "extension": "fixture", "source": "watch", "registration": 53,
            "admit": {"status": "status", "field": "state"}
        }),
    ] {
        let reply = dispatch(&mut packages, call.clone(), &wake);
        let status = PROBE
            .with(|probe| probe.take())
            .expect("the preflight is open");
        dispatch(&mut packages, release.clone(), &wake)
            .try_recv()
            .unwrap();
        assert!(
            reply.try_recv().is_err(),
            "{call} must survive whole release"
        );
        status.send(json!({"state": "granted"}));
        packages.dispatch_admitted(packages.take_ready(), 0., &wake);
        assert_eq!(reply.try_recv().unwrap()["installed"], true);
        let expected = call["registration"].as_u64();
        assert_eq!(
            CALLS.with(RefCell::take),
            [("release", None), ("install", expected)]
        );
    }
}

/// Produces a grouped release envelope directly from `Runner`'s `release_idle`
/// when a live reader for `0.10000000000000005` closes while `0.10000000000000003`
/// stays active.
fn release_idle_float_group_envelope() -> Vec<u8> {
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = TempDir(std::env::temp_dir().join(format!(
        "exact-painted-release-idle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    let pkg = dir.0.join("node_modules/@fixture/watch");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@fixture/watch","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        pkg.join("exact.json"),
        r#"{
          "kind": "interface",
          "name": "@fixture/watch",
          "version": "1.0.0",
          "grants": ["device.screen-info"],
          "substitute": "implementation",
          "shapes": { "Sample": { "ok": "bool" } },
          "names": [
            { "source": "watch", "live": true, "options": { "key": "number" }, "answers": "Sample" }
          ]
        }"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"use watch, Sample from "@fixture/watch"

component App
  state aOn = true
  state a = 0
  state b = 0
  resource first = watch(key=a) when aOn as shape Sample
  resource second = watch(key=b) as shape Sample
  action setKeys(x: number, y: number)
    a = x
    b = y
  action dropFirst
    aOn = false
  view
    column
      text `${first.ok}`
      text `${second.ok}`
"#,
    )
    .unwrap();
    let (plan, _) = contract::compile_path_all(&dir.0.join("app.contract"), false).unwrap();
    drop(dir);
    struct Granted;
    impl exact_runner::DataSource for Granted {
        fn query(
            &mut self,
            name: &str,
            _: &[exact_runner::Value],
        ) -> Result<exact_runner::Value, exact_runner::DataError> {
            Err(exact_runner::DataError::UnknownSource(name.into()))
        }
        fn grants(&self) -> &str {
            "device.screen-info"
        }
    }
    let mut runner = exact_runner::Runner::boot(
        plan,
        Granted,
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let seen: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let captured = seen.clone();
    runner.native_slot().host(Some(Arc::new(move |body, reply| {
        captured.lock().unwrap().push(body);
        reply.send(exact_runner::Outcome::Response(exact_runner::Response {
            status: 200,
            headers: Vec::new(),
            body: br#"{"ok":true}"#.to_vec(),
        }));
    })));
    runner.bind_extensions(&["watch"], &[]);
    let pump = |runner: &mut exact_runner::Runner<Granted>| {
        for _ in 0..8 {
            let reqs = runner.take_requests();
            if reqs.is_empty() {
                break;
            }
            for req in reqs {
                let exact_runner::Dispatch::Run(work) = runner.native_work(&req.request) else {
                    continue;
                };
                let (tx, rx) = std::sync::mpsc::channel();
                match work {
                    exact_runner::Work::Later(run) => {
                        run(exact_runner::Reply::new(move |o| tx.send(o).unwrap()));
                    }
                    exact_runner::Work::Now(run) => tx.send(run()).unwrap(),
                    _ => unreachable!(),
                }
                runner.fulfill(req.ticket, rx.recv().unwrap()).unwrap();
            }
        }
    };
    pump(&mut runner);
    runner
        .act(
            "setKeys",
            vec![
                exact_runner::Value::Number(0.10000000000000005),
                exact_runner::Value::Number(0.10000000000000003),
            ],
        )
        .unwrap();
    pump(&mut runner);
    seen.lock().unwrap().clear();
    runner.act("dropFirst", Vec::new()).unwrap();
    pump(&mut runner);
    let calls = seen.lock().unwrap();
    calls
        .iter()
        .find(|body| {
            serde_json::from_slice::<Json>(body)
                .is_ok_and(|v| v["release"] == "watch" && v.get("args").is_some())
        })
        .cloned()
        .expect("release_idle must emit a grouped release for watch")
}

#[test]
fn unnumbered_grouped_release_leaves_pending_preflight_alone() {
    let mut packages = Packages::default();
    packages.set(vec![Entry::of::<Fixture>("fixture")], false, false);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});

    // Replay the literal grouped release produced by `release_idle` for
    // `0.10000000000000005` while a read for `0.10000000000000003` awaits permission.
    let mut release_from_runner: Json =
        serde_json::from_slice(&release_idle_float_group_envelope()).unwrap();
    release_from_runner["extension"] = json!("fixture");
    let reply = dispatch(
        &mut packages,
        json!({
            "extension": "fixture", "source": "watch",
            "args": {"key": 0.10000000000000003_f64},
            "admit": {"status": "status", "field": "state"}
        }),
        &wake,
    );
    let status = PROBE
        .with(|probe| probe.take())
        .expect("the preflight is open");
    dispatch(&mut packages, release_from_runner, &wake)
        .try_recv()
        .unwrap();
    assert!(
        reply.try_recv().is_err(),
        "release_idle's grouped release must not abort a pending unnumbered watch"
    );
    status.send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(reply.try_recv().unwrap()["installed"], true);
    assert_eq!(
        CALLS.with(RefCell::take),
        [("release", None), ("install", None)]
    );

    for (read_args, release_args) in [
        (json!({"key": true}), json!({"key": 1})),
        (json!({"key": "\u{00e9}"}), json!({"key": "e\u{0301}"})),
        (json!({"a": 1, "b": true}), json!({"b": true, "a": 1})),
    ] {
        let reply = dispatch(
            &mut packages,
            json!({
                "extension": "fixture", "source": "watch", "args": read_args,
                "admit": {"status": "status", "field": "state"}
            }),
            &wake,
        );
        let status = PROBE
            .with(|probe| probe.take())
            .expect("the preflight is open");
        dispatch(
            &mut packages,
            json!({"extension": "fixture", "release": "watch", "args": release_args}),
            &wake,
        )
        .try_recv()
        .unwrap();
        assert!(
            reply.try_recv().is_err(),
            "unnumbered grouped release {release_args} must not cancel {read_args}"
        );
        status.send(json!({"state": "granted"}));
        packages.dispatch_admitted(packages.take_ready(), 0., &wake);
        assert_eq!(reply.try_recv().unwrap()["installed"], true);
        assert_eq!(
            CALLS.with(RefCell::take),
            [("release", None), ("install", None)]
        );
    }

    // Numbered reads close strictly by their registration number, even with identical args.
    let read_a = dispatch(
        &mut packages,
        json!({
            "extension": "fixture", "source": "watch", "args": {"key": 0.10000000000000003_f64},
            "registration": 41, "admit": {"status": "status", "field": "state"}
        }),
        &wake,
    );
    let status_a = PROBE.with(|probe| probe.take()).unwrap();
    let read_b = dispatch(
        &mut packages,
        json!({
            "extension": "fixture", "source": "watch", "args": {"key": 0.10000000000000003_f64},
            "registration": 42, "admit": {"status": "status", "field": "state"}
        }),
        &wake,
    );
    let status_b = PROBE.with(|probe| probe.take()).unwrap();
    dispatch(
        &mut packages,
        json!({
            "extension": "fixture", "release": "watch",
            "args": {"key": 0.10000000000000003_f64}, "registration": 41
        }),
        &wake,
    )
    .try_recv()
    .unwrap();
    assert_eq!(read_a.try_recv().unwrap()["error"], "AbortError");
    assert!(read_b.try_recv().is_err());
    status_a.send(json!({"state": "granted"}));
    status_b.send(json!({"state": "granted"}));
    packages.dispatch_admitted(packages.take_ready(), 0., &wake);
    assert_eq!(read_b.try_recv().unwrap()["installed"], true);
    assert_eq!(
        CALLS.with(RefCell::take),
        [("release", Some(41)), ("install", Some(42))]
    );
}

#[test]
fn reload_preserves_published_images_and_flushes_journal_lines_for_queued_calls() {
    use crate::presenter::{PainterChoice, Presenter};

    let file = format!("reload-publish-{}.png", std::process::id());
    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_packages(vec![Entry::of::<Fixture>("fixture")]);
    let handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let (tx_publish, publish_rx) = std::sync::mpsc::channel();
    handler(
        json!({"extension": "fixture", "send": "publish", "args": {"file": file}})
            .to_string()
            .into_bytes(),
        exact_runner::Reply::new(move |outcome| tx_publish.send(outcome).unwrap()),
    );
    let (tx_release, release_rx) = std::sync::mpsc::channel();
    handler(
        json!({"extension": "fixture", "release": "logged"})
            .to_string()
            .into_bytes(),
        exact_runner::Reply::new(move |outcome| tx_release.send(outcome).unwrap()),
    );

    presenter.reload(&plan, ()).unwrap();
    assert!(publish_rx.try_recv().is_ok());
    assert!(release_rx.try_recv().is_ok());
    assert_eq!(presenter.images.stats().resident_bytes, 1024);
    assert!(presenter
        .host
        .runner()
        .journal()
        .any(|line| line.contains("fixture: released before reload")));

    let path = crate::picker::roots()[2].join(&file);
    let _ = std::fs::remove_file(path);
    CALLS.with(RefCell::take);
}

#[test]
fn painted_inbox_and_shell_forwarding_preserve_exact_json_bytes() {
    use crate::presenter::{PainterChoice, Presenter, Request};

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0
        }
        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[(self.next() as usize) % items.len()]
        }
        fn ws(&mut self) -> &'static str {
            self.pick(&["", " ", "  ", "\t", "\n ", "\r\n\t"])
        }
        fn value(&mut self, depth: usize) -> String {
            const ATOMS: &[&str] = &[
                "0.10000000000000005",
                "0.10000000000000003",
                "0.30000000000000004",
                "1.7976931348623157e308",
                "2.2250738585072014e-308",
                "5e-324",
                "9007199254740991",
                "9007199254740992",
                "9007199254740993",
                "18446744073709551615",
                "-9223372036854775808",
                "999999999999999999999999999999",
                "-0",
                "-0.0",
                "-0e0",
                "1e0",
                "1E+05",
                "0.00e-00",
                "1.000000",
                "\"caf\\u00e9\"",
                "\"café\"",
                "\"cafe\u{0301}\"",
                "\"🧪日本語\\n\\t\\\"\\\\\\/\"",
                "true",
                "false",
                "null",
            ];
            if depth == 0 {
                return (*self.pick(ATOMS)).to_owned();
            }
            match self.next() % 5 {
                0 | 1 => (*self.pick(ATOMS)).to_owned(),
                2 => {
                    let count = (self.next() as usize % 3) + 1;
                    let parts: Vec<String> = (0..count)
                        .map(|_| format!("{}{}{}", self.ws(), self.value(depth - 1), self.ws()))
                        .collect();
                    format!("[{}]", parts.join(","))
                }
                3 => {
                    let keys = [
                        "\"dup\"",
                        "\"key\"",
                        "\"café\"",
                        "\"e\u{0301}\"",
                        "\"z\"",
                        "\"a\"",
                    ];
                    let k1 = *self.pick(&keys);
                    let k2 = if self.next().is_multiple_of(2) {
                        k1
                    } else {
                        *self.pick(&keys)
                    };
                    format!(
                        "{{{ws1}{k1}{ws2}:{ws3}{v1}{ws4},{ws5}{k2}{ws6}:{ws7}{v2}{ws8}}}",
                        ws1 = self.ws(),
                        ws2 = self.ws(),
                        ws3 = self.ws(),
                        v1 = self.value(depth - 1),
                        ws4 = self.ws(),
                        ws5 = self.ws(),
                        ws6 = self.ws(),
                        ws7 = self.ws(),
                        v2 = self.value(depth - 1),
                        ws8 = self.ws(),
                    )
                }
                _ => format!("{{\"nested\":{}}}", self.value(depth - 1)),
            }
        }
    }

    let mut deep = String::from("0.10000000000000005");
    for i in 0..64u32 {
        deep = if i.is_multiple_of(2) {
            format!("{{\"d\":{deep}}}")
        } else {
            format!("[{deep}]")
        };
    }

    let mut rng = Rng(0x5EED_1583_u64);
    let mut cases: Vec<(Vec<u8>, bool)> = vec![
        (
            br#"{"extension":"notifications","send":"setAppBadge","args":{"contents":0.10000000000000005},"origin":"app","request":1}"#.to_vec(),
            false,
        ),
        (
            format!(
                r#"{{"extension":"shell-ext","send":"deep","request":1,"args":{{"deep":{deep},"dup":1,"dup":-0.0}}}}"#
            )
            .into_bytes(),
            false,
        ),
        (
            br#"{"extension":"shell-ext","source":"read","registration":7,"args":{"n":0.10000000000000005}}"#
                .to_vec(),
            true,
        ),
    ];
    for i in 0..120u64 {
        let args = format!(
            "{{{}\"v\":{},\"v\":{}}}",
            rng.ws(),
            rng.value(3),
            rng.value(2),
        );
        let req = (i % 7) + 1;
        let body = match i % 5 {
            0 => format!(
                "{}{{\"extension\":\"notifications\",\"send\":\"setAppBadge\",\"request\":{req},\"args\":{args}}}{}",
                rng.ws(),
                rng.ws(),
            ),
            1 => format!(
                "{}{{\"extension\":\"shell-ext\",\"cancel\":{req},\"extra\":{args}}}{}",
                rng.ws(),
                rng.ws(),
            ),
            2 => format!(
                "{}{{\"extension\":\"shell-ext\",\"source\":\"watch\",\"args\":{args}}}{}",
                rng.ws(),
                rng.ws(),
            ),
            3 => format!(
                "{}{{\"operation\":\"save\",\"request\":{req},\"args\":{args}}}{}",
                rng.ws(),
                rng.ws(),
            ),
            _ => format!(
                "{}{{\"extension\":\"shell-ext\",\"source\":\"read\",\"registration\":{req},\"args\":{args}}}{}",
                rng.ws(),
                rng.ws(),
            ),
        };
        cases.push((body.into_bytes(), i % 5 == 4));
    }

    // Check inbox_handler directly on both live and stale generations.
    let inbox = Arc::new(Mutex::new(ModuleInbox::default()));
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let outgoing = inbox_handler(inbox.clone(), wake.clone());
    for (body, _) in &cases {
        outgoing(body.clone(), exact_runner::Reply::new(|_| {}));
        let queued = std::mem::take(&mut inbox.lock().unwrap().queued);
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].0, *body);
    }
    inbox.lock().unwrap().generation = 1;
    let current = inbox_handler(inbox.clone(), wake);
    for (body, numbered_read) in &cases {
        current(body.clone(), exact_runner::Reply::new(|_| {}));
        let queued = std::mem::take(&mut inbox.lock().unwrap().queued);
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].0, *body);

        if !numbered_read {
            outgoing(body.clone(), exact_runner::Reply::new(|_| {}));
            let queued = std::mem::take(&mut inbox.lock().unwrap().queued);
            assert_eq!(queued.len(), 1);
            assert_eq!(queued[0].0, *body);
        }
    }

    // Check Presenter shell forwarding across reload (`reset_package_registrations` + `modules_in`).
    let plan = crate::test_plan("component App\n  view\n    text \"live\"\n");
    let (mut presenter, error) = Presenter::boot_with(
        &plan,
        (),
        (100., 100.),
        1.,
        Default::default(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter.serve_requests();
    let handler = presenter
        .host
        .runner()
        .native_slot()
        .extension_handler()
        .unwrap();
    let non_numbered: Vec<&[u8]> = cases
        .iter()
        .filter(|(_, numbered)| !*numbered)
        .map(|(body, _)| body.as_slice())
        .collect();
    for body in &non_numbered {
        handler(body.to_vec(), exact_runner::Reply::new(|_| {}));
    }
    presenter.reload(&plan, ()).unwrap();
    presenter.modules_in();
    let forwarded: Vec<Vec<u8>> = std::mem::take(&mut presenter.requests.queued)
        .into_iter()
        .filter_map(|(_, req)| match req {
            Request::Module(text) => Some(text.into_bytes()),
            _ => None,
        })
        .collect();
    assert_eq!(forwarded.len(), non_numbered.len());
    for (got, want) in forwarded.iter().zip(non_numbered.iter()) {
        assert_eq!(got.as_slice(), *want);
    }
}
