use super::*;

#[test]
fn kept_presses_keep_the_captured_input_verdict() {
    use exact_kept_store::{Memory, Records};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    struct Held {
        memory: Memory,
        ready: Option<mpsc::Receiver<()>>,
    }
    impl Records for Held {
        fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
            if let Some(ready) = self.ready.take() {
                ready.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            self.memory.load()
        }
        fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
            self.memory.save(id, text)
        }
        fn remove(&mut self, id: &str) -> std::io::Result<()> {
            self.memory.remove(id)
        }
        fn random(&mut self) -> std::io::Result<[u8; 16]> {
            self.memory.random()
        }
    }
    let plan = contract::compile(
        r#"source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
component App:
  mutation bought as shape string keep 1d
  action buy:
    send bought = buy()
  view:
    button "Buy" testId="buy" press=buy
"#,
    )
    .unwrap();
    for mode in 0..3 {
        let memory = Memory::new(313);
        memory.fail(mode == 1);
        let app = exact_core_engine::app::ExactApp::new(plan.clone());
        let (release, ready) = mpsc::channel();
        if mode == 1 {
            app.set_kept_store(Box::new(exact_kept_store::Unavailable));
        } else {
            app.set_kept_store(Box::new(Held {
                memory,
                ready: (mode == 2).then_some(ready),
            }));
        }
        let mut engine = exact_apple_session::core_engine(
            &plan.encode(),
            31,
            Box::new(Measured),
            Viewport {
                width: 390.,
                height: 700.,
                font: 17.,
            },
        )
        .unwrap();
        let (wake, wakes) = mpsc::channel();
        engine.attach_app(app, true, move || {
            let _ = wake.send(());
        });
        engine.open("/").unwrap();
        if mode != 2 {
            let bound = Instant::now() + Duration::from_secs(5);
            while engine.kept_storage_waits() {
                engine.sync_auth_fence();
                assert!(Instant::now() < bound);
                wakes.recv_timeout(Duration::from_millis(100)).ok();
            }
        }
        let node = match engine
            .sync(Question::Find {
                test_id: "buy".into(),
            })
            .unwrap()
        {
            Answered::Node(Some(n)) => n,
            v => panic!("{v:?}"),
        };
        let before = engine.next_turn_index();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        let verdicts = captured::run_posted(&mut engine, Engine::run);
        if mode == 2 {
            release.send(()).unwrap();
        }
        assert_eq!(
            verdicts,
            (Verdict::Accepted, Verdict::Accepted),
            "mode {mode}"
        );
        assert_eq!(engine.next_turn_index(), before + 1);
        assert!(matches!(
            engine.latest_turn().unwrap().cause,
            Cause::Event(Event::Press { .. })
        ));
    }
}

const CLOSING_APP: &str = r#"api shop:
  url "https://shop.example"
  source buy() -> string:
    post "/buy/{operation}"
  source close() -> string?:
    post "/close/{operation}"
component App:
  mutation bought as shape string keep 1s closes shop.close within 1d
  view:
    text bought ?? ""
"#;
fn closing_store(url: &str) -> exact_kept_store::Memory {
    use exact_kept_store::Records;
    let mut memory = exact_kept_store::Memory::new(379);
    let request = serde_json::json!({"version":1,"pointer":"","graphql":false,
        "mutation":"bought","owner":"","source":"shop.close","method":"POST",
        "url":url,"headers":[],"body":"","timeout":60000})
    .to_string();
    let mut record = exact_kept::Record::new(
        "01900000-0000-7000-8000-000000000001".into(),
        "bought".into(),
        "".into(),
        1_800_000_000_000,
        1_800_000_001_000,
        request.clone(),
    );
    record.phase = exact_kept::Phase::Closing;
    record.closing = Some(request);
    record.close_until = 1_800_086_400_000;
    record.may_have = true;
    memory
        .save(&record.id, &exact_kept::encode(&record))
        .unwrap();
    memory
}

#[test]
fn kept_closing_retry_wakes_its_captured_window_once() {
    let wall = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1_800_000_000_000));
    let wall_read = wall.clone();
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    let plan = contract::compile(CLOSING_APP).unwrap();
    let app = exact_core_engine::app::ExactApp::new(plan.clone());
    app.set_kept_store(Box::new(closing_store("https://shop.example/close")));
    let mut engine =
        exact_apple_session::core_engine(&plan.encode(), 37, Box::new(Measured), DEFAULT_VIEWPORT)
            .unwrap();
    let (wake, wakes) = mpsc::channel();
    engine.attach_app(app, true, move || {
        let _ = wake.send(());
    });
    engine.set_kept_clock(Box::new(move || {
        wall_read.load(std::sync::atomic::Ordering::SeqCst)
    }));
    let mut session = Session::prepared::<true>(engine).unwrap();
    let clock = fixture_clock(&mut session, 0.);
    let bound = Instant::now() + Duration::from_secs(5);
    let work = loop {
        let e = &mut session.engine().unwrap().engine;
        e.sync_auth_fence();
        if let Some(work) = e.released_http().pop() {
            break work;
        }
        assert!(Instant::now() < bound);
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    };
    session.engine().unwrap().engine.deliver_reply(
        &work.capability,
        Reply::Failed {
            kind: FailureKind::Network,
            message: "lost".into(),
        },
    );
    while session.engine().unwrap().engine.kept_storage_waits() {
        session.engine().unwrap().engine.sync_auth_fence();
        assert!(Instant::now() < bound);
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    wakes.try_iter().for_each(drop);
    let arm = session.engine().unwrap().engine.armed_deadline().unwrap();
    assert!(arm.time.at_ms < 1000.);
    wall.store(
        1_800_000_000_000 + arm.time.at_ms as i64,
        std::sync::atomic::Ordering::SeqCst,
    );
    clock.set(arm.time.at_ms);
    let mut ran = false;
    let now = session.uptime_at_zero() + arm.time.at_ms;
    assert!(captured::run_wake(&mut session, arm, now, &mut ran));
    assert_eq!(
        wakes.try_iter().count(),
        1,
        "the timer leaves a request without waking its window"
    );
    let retry = session.engine().unwrap().engine.released_http();
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].url, work.url);
    session.engine().unwrap().engine.sync_auth_fence();
    session.engine().unwrap().engine.sync_auth_fence();
    assert_eq!(wakes.try_iter().count(), 0);
}
