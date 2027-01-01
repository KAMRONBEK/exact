use super::*;
use crate::Host;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::Duration,
};
const LIMIT: Duration = Duration::from_secs(10);

#[test]
fn kept_submission_uses_saved_headers_without_a_form_warning() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let source = format!(
        r#"api shop:
  url "http://{}"
  source buy(item: string) -> string:
    post "/orders"
    header "Idempotency-Key" "{{operation}}"
    body json
component App:
  mutation bought as shape string keep 5m
  action buy:
    send bought = shop.buy("ticket")
  view:
    column:
      button "Buy" testId="buy" press=buy
      text bought ?? "" testId="order"
"#,
        server.local_addr().unwrap()
    );
    let plan = contract::compile(&source).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let operations = dir.path().join("operations");
    let shared = crate::host::ExactApp::new(plan.clone());
    shared.set_kept_folder(&operations);
    let (notice, notices) = mpsc::channel();
    let sends = Service::over(Box::new(NoForms), &plan)
        .unwrap()
        .window(
            1,
            move |n| {
                let _ = notice.send(n);
            },
            Arc::default(),
            || {},
        )
        .unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut host = Host::start_measured(
        plan,
        (1, "/", move |engine: &mut exact_core_engine::CoreEngine| {
            engine.attach_app(shared, true, move || {
                let _ = wake.send(());
            });
        }),
        (),
        sends,
        (400, 480),
        exact_linux_api::desktop_links(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    let bound = std::time::Instant::now() + Duration::from_secs(30);
    while host.engine.kept_storage_waits() {
        assert!(std::time::Instant::now() < bound, "storage did not open");
        wakes.recv_timeout(Duration::from_millis(100)).ok();
        host.settle().unwrap();
    }
    host.press(host.find("buy").unwrap()).unwrap();
    let bound = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        host.settle().unwrap();
        if !host.engine.kept_storage_waits() {
            break;
        }
        assert!(std::time::Instant::now() < bound, "storage did not settle");
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    server.set_nonblocking(true).unwrap();
    let bound = std::time::Instant::now() + LIMIT;
    let (mut stream, _) = loop {
        match server.accept() {
            Ok(stream) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    std::time::Instant::now() < bound,
                    "the kept request did not reach the server"
                );
                wakes.recv_timeout(Duration::from_millis(100)).ok();
                host.settle().unwrap();
            }
            Err(e) => panic!("{e}"),
        }
    };
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut input = BufReader::new(&stream);
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    assert_eq!(line, "POST /orders HTTP/1.1\r\n");
    let mut id = None;
    loop {
        line.clear();
        input.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("Idempotency-Key") {
                id = Some(value.trim().to_owned());
            }
        }
    }
    assert!(operations
        .join(id.expect("the saved operation header is missing"))
        .is_file());
    let mut body = vec![0; br#"{"item":"ticket"}"#.len()];
    std::io::Read::read_exact(&mut input, &mut body).unwrap();
    assert_eq!(body, br#"{"item":"ticket"}"#);
    drop(input);
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n\"order\"")
        .unwrap();
    let bound = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if host.text("order").as_deref() == Some("order") && !host.engine.kept_storage_waits() {
            break;
        }
        assert!(
            std::time::Instant::now() < bound,
            "the kept reply did not settle"
        );
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    assert!(notices.try_recv().is_err());
}

#[test]
fn kept_preflight_refusal_is_unsent() {
    let source = format!(
        r#"api shop:
  url "https://shop.example"
  source buy(item: string) -> string:
    post "/orders/{{item}}"
    header "Idempotency-Key" "{{operation}}"
component App:
  mutation bought as shape string keep 5m
  action buy:
    send bought = shop.buy("{}")
  view:
    button "Buy" testId="buy" press=buy
"#,
        "x".repeat(8200)
    );
    let plan = contract::compile(&source).unwrap();
    let memory = exact_kept_store::Memory::new(263);
    let shared = crate::host::ExactApp::new(plan.clone());
    shared.set_kept_store(Box::new(memory.clone()));
    let sends = Service::over(Box::new(NoForms), &plan)
        .unwrap()
        .window(1, |_| {}, Arc::default(), || {})
        .unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut host = Host::start_measured(
        plan,
        (1, "/", move |engine: &mut exact_core_engine::CoreEngine| {
            engine.attach_app(shared, true, move || {
                let _ = wake.send(());
            });
        }),
        (),
        sends,
        (400, 480),
        exact_linux_api::desktop_links(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    let bound = std::time::Instant::now() + Duration::from_secs(10);
    while host.engine.kept_storage_waits() {
        host.settle().unwrap();
        assert!(std::time::Instant::now() < bound);
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    host.press(host.find("buy").unwrap()).unwrap();
    loop {
        host.settle().unwrap();
        let records = memory.records();
        let attempts: Vec<_> = records
            .iter()
            .filter_map(|(_, text)| exact_kept::decode(text))
            .collect();
        if !host.engine.kept_storage_waits()
            && attempts.iter().any(|r| r.attempts > 0 && !r.may_have)
        {
            break;
        }
        assert!(
            std::time::Instant::now() < bound,
            "a preflight refusal kept may_have set"
        );
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
}

#[cfg(unix)]
#[test]
fn kept_secret_header_is_filled_at_send_and_never_saved() {
    use exact_engine_api::{Engine, Event, Verdict};
    use std::sync::atomic::{AtomicI64, Ordering};
    const SECRET: &str = "wire-secret-value";
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = server.local_addr().unwrap();
    server.set_nonblocking(true).unwrap();
    let peer = std::thread::spawn(move || {
        let mut ids = Vec::new();
        for attempt in 0..3 {
            let bound = std::time::Instant::now() + Duration::from_secs(30);
            let (mut socket, _) = loop {
                match server.accept() {
                    Ok(socket) => break socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            std::time::Instant::now() < bound,
                            "no request at attempt {attempt}"
                        );
                        std::thread::park_timeout(Duration::from_millis(50));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            socket.set_read_timeout(Some(LIMIT)).unwrap();
            let mut input = BufReader::new(&socket);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            assert_eq!(line, "POST /orders HTTP/1.1\r\n");
            let mut id = None;
            let mut credential = None;
            let mut len = 0;
            loop {
                line.clear();
                input.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.contains('\u{1}'));
                let (name, value) = line.split_once(':').unwrap();
                if name.eq_ignore_ascii_case("Idempotency-Key") {
                    id = Some(value.trim().to_owned());
                }
                if name.eq_ignore_ascii_case("X-Secret") {
                    credential = Some(value.trim().to_owned());
                }
                if name.eq_ignore_ascii_case("Content-Length") {
                    len = value.trim().parse().unwrap();
                }
            }
            assert_eq!(
                credential.as_deref(),
                Some("prefix wire-secret-value suffix")
            );
            let mut body = vec![0; len];
            std::io::Read::read_exact(&mut input, &mut body).unwrap();
            assert_eq!(body, br#"{"item":"ticket"}"#);
            ids.push(id.unwrap());
            drop(input);
            socket
                .write_all(if attempt == 2 {
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n\"ok\""
                } else {
                    b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n"
                })
                .unwrap();
        }
        assert_eq!(ids[0], ids[1]);
        assert_eq!(ids[0], ids[2]);
    });
    let source = format!(
        r#"api shop:
  url "http://{address}"
  source buy(item: string) -> string:
    post "/orders"
    header "Idempotency-Key" "{{operation}}"
    header "X-Secret" "prefix {{secret:device.key}} suffix"
    body json
component App:
  mutation bought as shape string keep 5m
  action buy:
    send bought = shop.buy("ticket")
  view:
    button "Buy" testId="buy" press=buy
"#
    );
    let plan = contract::compile(&source).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("operations");
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let boot = |id| {
        let app = crate::host::ExactApp::new(plan.clone());
        app.set_kept_folder(&folder);
        let mut engine = exact_core_engine::CoreEngine::new_with_accounts(
            plan.clone(),
            id,
            exact_core_engine::HostInputs {
                viewport: crate::host::viewport((400, 480)),
                platform: Box::new(crate::font::Measurer),
                column: exact_core_plan::StyleColumn::Neutral,
            },
        )
        .unwrap();
        let (wake, wakes) = mpsc::channel();
        engine.attach_app(app, true, move || {
            let _ = wake.send(());
        });
        let time = clock.clone();
        engine.set_kept_clock(Box::new(move || time.load(Ordering::Relaxed)));
        engine.open("/").unwrap();
        engine.enable_accounts().unwrap();
        assert_eq!(engine.plan().kept_mutations.len(), 1);
        (engine, wakes)
    };
    let (mut engine, mut wakes) = boot(1);
    let settle = |engine: &mut exact_core_engine::CoreEngine, wakes: &mpsc::Receiver<()>| {
        let bound = std::time::Instant::now() + Duration::from_secs(30);
        while engine.kept_storage_waits() {
            engine.sync_auth_fence();
            assert!(std::time::Instant::now() < bound);
            wakes.recv_timeout(Duration::from_millis(100)).ok();
        }
    };
    settle(&mut engine, &wakes);
    let node = match engine
        .sync(exact_engine_api::Question::Find {
            test_id: "buy".into(),
        })
        .unwrap()
    {
        exact_engine_api::Answered::Node(Some(node)) => node,
        other => panic!("{other:?}"),
    };
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    for attempt in 0..3 {
        let bound = std::time::Instant::now() + Duration::from_secs(30);
        let mut work = loop {
            if let Some(work) = engine.released_http().pop() {
                break work;
            }
            assert!(
                std::time::Instant::now() < bound,
                "the kept request did not start"
            );
            wakes.recv_timeout(Duration::from_millis(100)).ok();
        };
        let blocked = reads::send_saved(&work, Some(2000)).unwrap_or_else(reads::failure);
        assert!(
            matches!(
                blocked,
                Reply::Failed {
                    kind: exact_engine_api::FailureKind::Unsent,
                    ..
                }
            ),
            "an unresolved secret must not reach the wire"
        );
        work.headers = exact_auth_door::fill(
            work.headers,
            engine.account_seal().unwrap(),
            |name| name == "device.key",
            |_| Ok(Some(SECRET.into())),
        )
        .unwrap();
        let answer = reads::send_saved(&work, Some(2000)).unwrap_or_else(reads::failure);
        assert_eq!(
            engine.deliver_reply(&work.capability, answer),
            Verdict::Accepted
        );
        settle(&mut engine, &wakes);
        let texts: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path()).ok())
            .filter_map(|text| exact_kept::decode(&text))
            .collect();
        assert_eq!(texts.len(), 1);
        assert!(!format!("{:?}", texts[0]).contains(SECRET));
        assert!(!texts[0].request.contains(engine.account_seal().unwrap()));
        if attempt == 0 {
            clock.fetch_add(1000, Ordering::Relaxed);
            engine.post(Event::Clock { by_ms: Some(1000.) });
            while engine.run() != Verdict::Idle {}
        } else if attempt == 1 {
            drop(engine);
            (engine, wakes) = boot(2);
        }
    }
    peer.join().unwrap();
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
fn kept_closing_retry_wakes_its_desktop_window_once() {
    let wall = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1_800_000_000_000));
    let wall_read = wall.clone();
    use exact_engine_api::Deadlines;
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/close", server.local_addr().unwrap());
    let plan = contract::compile(CLOSING_APP).unwrap();
    let shared = crate::host::ExactApp::new(plan.clone());
    shared.set_kept_store(Box::new(closing_store(&url)));
    let sends = Service::over(Box::new(NoForms), &plan)
        .unwrap()
        .window(1, |_| {}, Arc::default(), || {})
        .unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut host = Host::start_measured(
        plan,
        (1, "/", move |e: &mut exact_core_engine::CoreEngine| {
            e.attach_app(shared, true, move || {
                let _ = wake.send(());
            });
            e.set_kept_clock(Box::new(move || {
                wall_read.load(std::sync::atomic::Ordering::SeqCst)
            }));
        }),
        (),
        sends,
        (400, 480),
        exact_linux_api::desktop_links(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let bound = std::time::Instant::now() + LIMIT;
    let first = loop {
        host.engine.sync_auth_fence();
        if let Some(work) = host.engine.released_http().pop() {
            break work;
        }
        assert!(std::time::Instant::now() < bound);
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    };
    host.engine.deliver_reply(
        &first.capability,
        Reply::Failed {
            kind: exact_engine_api::FailureKind::Network,
            message: "lost".into(),
        },
    );
    while host.engine.kept_storage_waits() {
        host.engine.sync_auth_fence();
        assert!(std::time::Instant::now() < bound);
        wakes.recv_timeout(Duration::from_millis(100)).ok();
    }
    wakes.try_iter().for_each(drop);
    let arm = host.engine.armed_deadline().unwrap();
    wall.store(
        1_800_000_000_000 + arm.time.at_ms as i64,
        std::sync::atomic::Ordering::SeqCst,
    );
    host.wake(arm.time.at_ms).unwrap();
    let started = wakes.try_iter().count();
    host.settle().unwrap();
    let idle = wakes.try_iter().count();
    drop(server);
    assert_eq!(
        started, 1,
        "the timer leaves a request without waking its window"
    );
    assert_eq!(idle, 0);
}
