//! The resident retains work after its starting client exits; a missed wait cancels nothing.
mod support;
use exact_session::{
    api::{Answer, Code, Op, Refused},
    client::Client,
    Hosts, Started,
};
use exact_session_host::{About, Answer as HostAnswer, Answered, Host, Record, Revisions};
use serde_json::json;
use std::{
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

struct Page {
    about: About,
    url: String,
}
impl Host for Page {
    fn about(&self) -> &About {
        &self.about
    }
    fn send(&mut self, r: Record) -> HostAnswer {
        let result = match r {
            Record::Open(url) => {
                self.url = url.clone();
                Answered::Opened(Ok(url))
            }
            Record::Url => Answered::Url(self.url.clone()),
            Record::Requests => Answered::Requests(vec![]),
            Record::Cancelled => Answered::Cancelled(vec![]),
            Record::Close => Answered::Closed,
            _ => Answered::Texts(vec![]),
        };
        HostAnswer {
            at: Revisions::default(),
            result: Ok(result),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Seed {
    Early,
    Lost,
    Different,
    Cancels,
}

fn acceptance(seed: Option<Seed>) -> Vec<&'static str> {
    let mut failures = vec![];
    let scratch = support::Scratch::new(&format!("handles-{}", seed.map_or(0, |s| s as u8 + 1)));
    let app = scratch.0.join("app");
    support::copy_app(&app);
    let dir = exact_session::default_dir(&app).unwrap();
    let (release, held) = mpsc::channel();
    let held = Arc::new(Mutex::new(held));
    let hosts = Hosts::default().carrier(
        "web",
        Arc::new(move |_, _| {
            held.lock().unwrap().recv().unwrap();
            Ok(Box::new(Page {
                about: About {
                    host: "web".into(),
                    platform: Some("web".into()),
                    refuses: vec![],
                    design: "fixed".into(),
                },
                url: "/".into(),
            }))
        }),
    );
    let served = app.clone();
    let running =
        exact_session::start_with(&dir, move || exact_session::core_engine(&served), hosts)
            .unwrap();
    assert!(matches!(running, Started::New(_)));
    let start = Instant::now();
    let c = Client::connect(&dir).unwrap();
    let Answer::Handle(info) = c
        .call(Op::StartOpen {
            host: "web".into(),
            url: "/".into(),
        })
        .unwrap()
    else {
        panic!("no handle")
    };
    assert!(start.elapsed() < Duration::from_millis(200));
    drop(c);
    let c = Client::connect(&dir).unwrap();
    let mut short = c.call(Op::WaitHandle {
        handle: info.handle.clone(),
        within_ms: 1,
    });
    if seed == Some(Seed::Early) {
        short = Ok(Answer::OpenDone(exact_session::api::OpenVerdict {
            result: json!({"url":"/"}),
            text: String::new(),
            findings: vec![],
        }));
    }
    if !matches!(short, Err(ref r) if r.code == Code::Missed && r.message.contains(&info.handle) && r.message.contains("launch"))
    {
        failures.push("wait stays until verdict");
    }
    let busy = c
        .call(Op::Host {
            host: "web".into(),
            record: json!("url"),
        })
        .unwrap_err();
    assert!(busy.message.contains(&info.handle));
    let token_busy = c
        .call(Op::EditHostToken {
            host: "web".into(),
            name: "accent".into(),
            value: "#112233".into(),
            range: None,
        })
        .unwrap_err();
    assert_eq!(token_busy.code, Code::Busy);
    assert!(token_busy.message.contains(&info.handle));
    let Answer::Handles(list) = c.call(Op::Handles).unwrap() else {
        panic!("no handles")
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].state, "running");
    release.send(()).unwrap();
    let mut answer = c.call(Op::WaitHandle {
        handle: info.handle.clone(),
        within_ms: 5000,
    });
    match seed {
        Some(Seed::Lost) => {
            answer = Err(Refused::new(Code::Busy, "starting client lost the handle"))
        }
        Some(Seed::Cancels) => answer = Err(Refused::new(Code::Busy, "missed wait cancelled work")),
        Some(Seed::Different) => {
            if let Ok(Answer::OpenDone(done)) = &mut answer {
                done.text.push_str("different");
            }
        }
        _ => {}
    }
    let done = match answer {
        Ok(Answer::OpenDone(done)) => done,
        _ => {
            failures.push(if seed == Some(Seed::Lost) {
                "handle survives starting command"
            } else {
                "missed wait keeps work"
            });
            exact_session::close(&dir).unwrap();
            return failures;
        }
    };
    assert_eq!(done.result["url"], "/");
    assert_eq!(
        done.result["checkpoint"]
            .as_str()
            .unwrap()
            .split('.')
            .next(),
        Some("1")
    );
    assert!(done.findings.is_empty());
    let before = done.result["checkpoint"].clone();
    let Answer::Handles(finished) = c.call(Op::Handles).unwrap() else {
        panic!("no list")
    };
    assert_eq!(finished[0].state, "passed");
    let Answer::OpenDone(again) = c
        .call(Op::WaitHandle {
            handle: info.handle,
            within_ms: 0,
        })
        .unwrap()
    else {
        panic!("lost verdict")
    };
    assert_eq!(
        again.result, done.result,
        "waiting again retains the result"
    );
    let blocking_app = scratch.0.join("blocking");
    support::copy_app(&blocking_app);
    let blocking_dir = exact_session::default_dir(&blocking_app).unwrap();
    let registry = Hosts::default().carrier(
        "web",
        Arc::new(|_, _| {
            Ok(Box::new(Page {
                about: About {
                    host: "web".into(),
                    platform: Some("web".into()),
                    refuses: vec![],
                    design: "fixed".into(),
                },
                url: "/".into(),
            }))
        }),
    );
    let served = blocking_app.clone();
    exact_session::start_with(
        &blocking_dir,
        move || exact_session::core_engine(&served),
        registry,
    )
    .unwrap();
    let blocking = exact_session::cli::open(&exact_op::Request {
        verb: "open",
        host: Some("web"),
        target: Some("/".into()),
        flags: [("handle", false), ("live", false)].into_iter().collect(),
        args: Default::default(),
        argv: vec![],
        cwd: blocking_app,
    });
    let baseline = exact_session::api::OpenVerdict {
        result: blocking.result,
        text: blocking.text,
        findings: blocking.findings,
    };
    if serde_json::to_vec(&done).unwrap() != serde_json::to_vec(&baseline).unwrap() {
        failures.push("forms return equal answers");
    }
    exact_session::close(&blocking_dir).unwrap();
    c.call(Op::Host {
        host: "web".into(),
        record: json!("url"),
    })
    .unwrap();
    assert_eq!(
        c.checkpoint(),
        before.as_str().unwrap(),
        "listing and waits move no host checkpoint"
    );
    c.call(Op::Url).unwrap();
    assert!(
        c.checkpoint().starts_with("0."),
        "open moves no engine checkpoint"
    );
    exact_session::close(&dir).unwrap();
    failures
}

#[test]
fn handles_survive_clients_and_missed_waits() {
    assert_eq!(acceptance(None), Vec::<&str>::new());
}

#[test]
fn verify_returns_the_requested_handle_even_if_the_walk_already_finished() {
    let scratch = support::Scratch::new("verify-handle");
    let app = scratch.0.join("app");
    let front = scratch.0.join("front");
    support::copy_app(&app);
    support::copy_app(&front);
    let opened = support::exact(&app, &["open", "/"]).unwrap();
    assert_eq!(opened["exit_code"], 0, "{opened}");
    let dir = exact_session::default_dir(&app).unwrap();
    support::proxy(
        &exact_session::default_dir(&front).unwrap(),
        &dir,
        support::Seed::FinishVerifyBeforeReply,
    );

    let started = support::exact(&front, &["verify", "--handle"]).unwrap();
    let listed = support::exact(&app, &["handles"]).unwrap();
    let finished = &listed["result"]["handles"][0];
    assert!(finished["verdict"].is_object(), "{listed}");
    assert_eq!(started["result"]["handle"]["handle"], finished["handle"]);
}

#[test]
fn seeded_handle_failures_are_refused() {
    for (seed, wanted) in [
        (Seed::Early, "wait stays until verdict"),
        (Seed::Lost, "handle survives starting command"),
        (Seed::Different, "forms return equal answers"),
        (Seed::Cancels, "missed wait keeps work"),
    ] {
        assert_eq!(acceptance(Some(seed)), [wanted]);
    }
}

#[test]
fn pending_host_wait_does_not_resurrect_closed_host_or_duplicate_start_open() {
    use exact_session::api::Until;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct Counted {
        about: About,
        url: String,
        live: Arc<AtomicUsize>,
        closes: Arc<AtomicUsize>,
        gate: Option<Arc<Mutex<mpsc::Receiver<()>>>>,
    }
    impl Host for Counted {
        fn about(&self) -> &About {
            &self.about
        }
        fn send(&mut self, r: Record) -> HostAnswer {
            let result = match r {
                Record::Open(url) => {
                    if let Some(gate) = &self.gate {
                        if url == "/slow" {
                            gate.lock().unwrap().recv().unwrap();
                        }
                    }
                    self.url = url.clone();
                    Answered::Opened(Ok(url))
                }
                Record::Url => Answered::Url(self.url.clone()),
                Record::Requests => Answered::Requests(vec![]),
                Record::Cancelled => Answered::Cancelled(vec![]),
                Record::Close => {
                    self.closes.fetch_add(1, SeqCst);
                    self.live.fetch_sub(1, SeqCst);
                    Answered::Closed
                }
                _ => Answered::Texts(vec!["initial".into()]),
            };
            HostAnswer {
                at: Revisions::default(),
                result: Ok(result),
            }
        }
    }

    // Scenario 1: Record::Close with a parked Op::Wait fails the wait and never relaunches.
    let scratch = support::Scratch::new("wait-close");
    let app = scratch.0.join("app");
    support::copy_app(&app);
    let dir = exact_session::default_dir(&app).unwrap();
    let launches = Arc::new(AtomicUsize::new(0));
    let closes = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(AtomicUsize::new(0));
    let (l, c_count, lv) = (launches.clone(), closes.clone(), live.clone());
    let hosts = Hosts::default().carrier(
        "web",
        Arc::new(move |_, _| {
            l.fetch_add(1, SeqCst);
            lv.fetch_add(1, SeqCst);
            Ok(Box::new(Counted {
                about: About {
                    host: "web".into(),
                    platform: Some("web".into()),
                    refuses: vec![],
                    design: "fixed".into(),
                },
                url: "/".into(),
                live: lv.clone(),
                closes: c_count.clone(),
                gate: None,
            }))
        }),
    );
    let served = app.clone();
    exact_session::start_with(&dir, move || exact_session::core_engine(&served), hosts).unwrap();
    let c1 = Client::connect(&dir).unwrap();
    let c2 = Client::connect(&dir).unwrap();
    c1.call(Op::Host {
        host: "web".into(),
        record: json!({"open": "/"}),
    })
    .unwrap();
    assert_eq!((launches.load(SeqCst), live.load(SeqCst)), (1, 1));
    let waiter = std::thread::spawn(move || {
        c1.call(Op::Wait {
            host: Some("web".into()),
            until: Until::Shows {
                test_id: "title".into(),
                text: "never".into(),
            },
            within_ms: 10_000,
        })
    });
    std::thread::sleep(Duration::from_millis(50));
    let closed = c2
        .call(Op::Host {
            host: "web".into(),
            record: json!(Record::Close),
        })
        .unwrap();
    assert!(matches!(closed, Answer::Closed(_)), "{closed:?}");
    let waited = waiter.join().unwrap().unwrap_err();
    assert_eq!(waited.code, Code::NoHost, "{waited:?}");
    assert_eq!(
        (
            launches.load(SeqCst),
            closes.load(SeqCst),
            live.load(SeqCst)
        ),
        (1, 1, 0),
        "close with a parked wait must not resurrect the host"
    );
    // ReopenHost on a closed host must not relaunch it either.
    let reopen = c2
        .call(Op::ReopenHost {
            host: "web".into(),
            checkpoint: "0.0000000000000000".into(),
        })
        .unwrap_err();
    assert_eq!(reopen.code, Code::UnknownCheckpoint, "{reopen:?}");
    assert_eq!(launches.load(SeqCst), 1);
    exact_session::close(&dir).unwrap();

    // Scenario 2: StartOpen with a parked Op::Wait expiring mid-flight never spawns a duplicate.
    let scratch = support::Scratch::new("wait-start-open");
    let app = scratch.0.join("app");
    support::copy_app(&app);
    let dir = exact_session::default_dir(&app).unwrap();
    let launches = Arc::new(AtomicUsize::new(0));
    let closes = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(AtomicUsize::new(0));
    let max_live = Arc::new(AtomicUsize::new(0));
    let (release, gate) = mpsc::channel();
    let gate = Arc::new(Mutex::new(gate));
    let (l, c_count, lv, ml, g) = (
        launches.clone(),
        closes.clone(),
        live.clone(),
        max_live.clone(),
        gate.clone(),
    );
    let hosts = Hosts::default().carrier(
        "web",
        Arc::new(move |_, _| {
            l.fetch_add(1, SeqCst);
            let now = lv.fetch_add(1, SeqCst) + 1;
            ml.fetch_max(now, SeqCst);
            Ok(Box::new(Counted {
                about: About {
                    host: "web".into(),
                    platform: Some("web".into()),
                    refuses: vec![],
                    design: "fixed".into(),
                },
                url: "/".into(),
                live: lv.clone(),
                closes: c_count.clone(),
                gate: Some(g.clone()),
            }))
        }),
    );
    let served = app.clone();
    exact_session::start_with(&dir, move || exact_session::core_engine(&served), hosts).unwrap();
    let c1 = Client::connect(&dir).unwrap();
    let c2 = Client::connect(&dir).unwrap();
    c1.call(Op::Host {
        host: "web".into(),
        record: json!({"open": "/"}),
    })
    .unwrap();
    let waiter = std::thread::spawn(move || {
        c1.call(Op::Wait {
            host: Some("web".into()),
            until: Until::Shows {
                test_id: "title".into(),
                text: "never".into(),
            },
            within_ms: 150,
        })
    });
    std::thread::sleep(Duration::from_millis(40));
    let Answer::Handle(handle) = c2
        .call(Op::StartOpen {
            host: "web".into(),
            url: "/slow".into(),
        })
        .unwrap()
    else {
        panic!("expected open handle");
    };
    let waited = waiter.join().unwrap().unwrap_err();
    assert_eq!(waited.code, Code::Busy, "{waited:?}");
    assert_eq!(
        (launches.load(SeqCst), max_live.load(SeqCst)),
        (1, 1),
        "wait expiry during StartOpen must not spawn a second host"
    );
    release.send(()).unwrap();
    let done = c2
        .call(Op::WaitHandle {
            handle: handle.handle,
            within_ms: 5000,
        })
        .unwrap();
    assert!(matches!(done, Answer::OpenDone(_)), "{done:?}");
    exact_session::close(&dir).unwrap();
    assert_eq!(
        (
            launches.load(SeqCst),
            closes.load(SeqCst),
            live.load(SeqCst)
        ),
        (1, 1, 0),
        "the single host must close cleanly without leaks"
    );
}

fn verify_app(name: &str) -> support::Scratch {
    let scratch = support::Scratch::new(name);
    let app = &scratch.0;
    std::fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    scratch
}

/// Simulate two five-second waits without slowing the test down.
#[test]
fn verify_waits_past_a_missed_wait_for_the_walks_own_verdict() {
    use exact_session::api::{self, OpenVerdict, Reply};
    let scratch = verify_app("verify-waits");
    // On macOS `/tmp` is a link, and the client names its session after the real path.
    let app = &scratch.0.canonicalize().unwrap();
    let socket = exact_session::socket(&exact_session::default_dir(app).unwrap());
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    let walk = json!({"handle": "s/verify-1", "kind": "verify", "host": "hostless", "url": "",
        "started_at_ms": 0, "state": "running", "stage": "walk", "stage_elapsed_ms": 0});
    let done = OpenVerdict {
        result: json!({"checkpoint": "0.0"}),
        text: "the receipt".into(),
        findings: vec![exact_diag::Diagnostic::new(
            exact_diag::ids::VERIFY_FALSE,
            "no",
        )],
    };
    let replies = [
        Ok(Answer::Handle(serde_json::from_value(walk).unwrap())),
        Err(Refused::new(Code::Missed, "not within the bound")),
        Err(Refused::new(Code::Missed, "not within the bound")),
        Ok(Answer::OpenDone(done)),
    ];
    let session = std::thread::spawn(move || {
        let (mut to, _) = listener.accept().unwrap();
        let mut from = std::io::BufReader::new(to.try_clone().unwrap());
        for (seq, result) in (1..).zip(replies) {
            let request: api::Request = api::receive(&mut from).unwrap().unwrap();
            if seq > 1 {
                assert_eq!(
                    request.op,
                    Op::WaitHandle {
                        handle: "s/verify-1".into(),
                        within_ms: 5000,
                    }
                );
            }
            let reply = Reply {
                seq,
                checkpoint: "0.0".into(),
                result,
            };
            api::send(&mut to, &reply).unwrap();
        }
    });
    let output = std::process::Command::new(support::exact_binary())
        .current_dir(app)
        .args(["verify", "--json"])
        .output()
        .unwrap();
    session.join().unwrap();
    let progress = String::from_utf8(output.stderr).unwrap();
    assert_eq!(progress.matches("s/verify-1").count(), 2, "{progress}");
    let outcome: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{outcome}");
    assert_eq!(outcome["findings"][0]["id"], "verify.false");
}

#[test]
fn a_terminal_interrupt_cannot_reach_the_walks_session() {
    use rustix::process::{test_kill_process_group, Pid};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let scratch = verify_app("verify-interrupt");
    let app = &scratch.0;
    let client = Command::new(support::exact_binary())
        .args(["verify", "--handle", "--json"])
        .current_dir(app)
        .process_group(0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let group = Pid::from_raw(client.id() as i32).unwrap();
    let output = client.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    // Ctrl-C targets the client's foreground process group. Probe it without sending a signal.
    let remaining = test_kill_process_group(group);
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let handle = response["result"]["handle"]["handle"].as_str().unwrap();
    let receipt = support::exact(app, &["wait", handle, "--within", "30000"]).unwrap();
    assert_eq!(receipt["exit_code"], 0, "{receipt}");
    assert_eq!(remaining, Err(rustix::io::Errno::SRCH));
}
