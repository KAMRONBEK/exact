use super::*;

#[test]
fn a_newer_walk_stops_the_older_one_and_every_walk_answers() {
    const BOUND: Duration = Duration::from_secs(20);
    let session = tempfile::tempdir().unwrap();
    let (began, started) = std::sync::mpsc::channel();
    let (go, release) = std::sync::mpsc::channel();
    let release = std::sync::Mutex::new(release);
    let walks: Verifier = Arc::new(move |_, request, cancelled| {
        let states = request.states.unwrap();
        began.send(states).unwrap();
        match states {
            1 => release.lock().unwrap().recv_timeout(BOUND).unwrap(),
            3 => panic!("a walk that panics"),
            4 => {
                let limit = Instant::now() + BOUND;
                while !cancelled.load(Ordering::Relaxed) {
                    assert!(Instant::now() < limit, "close did not stop the walk");
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            _ => panic!("a superseded walk started"),
        }
        assert!(cancelled.load(Ordering::Relaxed));
        OpenVerdict {
            result: serde_json::json!({"receipt": "late"}),
            text: String::new(),
            findings: vec![],
        }
    });
    let mut handles = Handles::default();
    let (calls, ended) = std::sync::mpsc::channel();
    let start = |handles: &mut Handles, states| {
        let request = VerifyRequest {
            states: Some(states),
            ..Default::default()
        };
        let dir = session.path();
        let made = handles.verify(Some(&walks), Some(dir), dir, request, calls.clone());
        made.unwrap().handle
    };
    let first = start(&mut handles, 1);
    assert_eq!(started.recv_timeout(BOUND).unwrap(), 1);
    let second = start(&mut handles, 2);
    let third = start(&mut handles, 3);
    go.send(()).unwrap();
    assert_eq!(started.recv_timeout(BOUND).unwrap(), 3);
    for expected in [&first, &third] {
        let Msg::Verified(handle, done, at) = ended.recv_timeout(BOUND).unwrap() else {
            panic!("a walk ends as Verified");
        };
        assert_eq!(&handle, expected);
        if handle == first {
            assert!(done.findings.is_empty(), "the first walk saw cancellation");
        }
        handles.finish(&handle, done, at);
    }
    for (older, newer) in [(&first, &second), (&second, &third)] {
        let kept = &handles.work[older].info;
        assert_eq!(kept.state, "refused");
        let finding = &kept.verdict.as_ref().unwrap().findings[0];
        assert_eq!(finding.id, "session.refused");
        assert!(finding.message.contains(newer), "{finding:?}");
    }
    let panic = handles.work[&third].info.verdict.as_ref().unwrap();
    assert_eq!(panic.findings[0].id, ids::CLI_INTERNAL.name);

    let last = start(&mut handles, 4);
    assert_eq!(started.recv_timeout(BOUND).unwrap(), 4);
    handles.join();
    let Ok(Msg::Verified(handle, stopped, _)) = ended.try_recv() else {
        panic!("close waits for the last walk");
    };
    assert_eq!((handle, stopped.findings.len()), (last, 0));
}
