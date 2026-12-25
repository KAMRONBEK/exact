//! Host selection for session verbs (LLP 1172.025 A2a) and other verbs with optional hosts.
mod support;

use exact_cli::parse::{parse, Grammar};
use exact_cli::spec::{Cancellation, OpSpec, Progress, TargetSpec};
use exact_diag::Applicability;
use exact_op::{Outcome, Request};
use std::path::Path;

fn nothing(_: &Request) -> Outcome {
    Outcome::default()
}

/// A session verb that takes a test id, aimed at `hosts` or at the engine.
fn session(verb: &'static str, hosts: &'static [&'static str]) -> OpSpec {
    let target = TargetSpec {
        name: "test-id",
        required: true,
        help: "h",
    };
    OpSpec {
        verb,
        summary: "s",
        description: "d",
        handler: nothing,
        hosts,
        engine: true,
        without_host: None,
        target: Some(target),
        flags: &[],
        args: &[],
        side_effects: &[],
        progress: Progress::None,
        cancellation: Cancellation::Instant,
        refusals: &[],
        output: "{}",
        refused: None,
    }
}

fn line(words: &str) -> Result<Request, Vec<exact_diag::Diagnostic>> {
    let ops: &'static [OpSpec] = Box::leak(Box::new([
        OpSpec {
            engine: false,
            target: None,
            ..session("help", &[])
        },
        session("show", &["web"]),
        session("press", &[]),
    ]));
    let grammar = Grammar {
        ops,
        hosts: &["web", "ios"],
        global_flags: &[],
    };
    let args: Vec<String> = words.split_whitespace().map(String::from).collect();
    parse(&grammar, &args, Path::new(".")).map(|(_, r)| r)
}

#[test]
fn a_session_verb_with_no_host_acts_on_the_engine_and_takes_a_host_its_row_names() {
    let r = line("show list").unwrap();
    assert_eq!((r.host, r.target.as_deref()), (None, Some("list")));
    let r = line("show web list").unwrap();
    assert_eq!((r.host, r.target.as_deref()), (Some("web"), Some("list")));
    assert_eq!(line("press row-1").unwrap().host, None);
}

#[test]
fn a_host_the_session_cannot_hold_is_refused_by_name() {
    let errors = line("press ios row-1").unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].id, "cli.host-unsupported");
    let message = "`press` acts on the session's engine, and the session holds no `ios`";
    assert_eq!(errors[0].message, message);
    assert_eq!(errors[0].host_fact.as_ref().unwrap().host, "ios");
    assert_eq!(
        errors[0].fixes[0].applicability,
        Applicability::PossiblyWrong
    );
    let errors = line("show ios list").unwrap_err();
    assert_eq!(errors[0].message, "`show` does not run on `ios`");
}

/// The parser hands each accepted host to the session.
#[test]
fn session_rows_take_the_hosts_they_list() {
    let session_rows = exact_cli::table::OPERATIONS.iter().filter(|o| o.engine);
    let listed: Vec<(&str, usize)> = session_rows.map(|o| (o.verb, o.hosts.len())).collect();
    assert_eq!(listed.len(), 23, "{listed:?}");
    for op in exact_cli::table::OPERATIONS.iter().filter(|op| op.engine) {
        let hosts: &[&str] = match op.verb {
            "record" => &["ios"],
            "select" | "deselect" | "undo" => &["web"],
            _ => &["web", "ios"],
        };
        assert_eq!(op.hosts, hosts, "{}", op.verb);
    }

    let run = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        exact_cli::run(&words, Path::new("."))
    };
    let envelope = run(&["record", "web", "2"]);
    assert_eq!(envelope.findings[0].id, "cli.host-unsupported");
    let message = "`record` does not run on `web`";
    assert_eq!(envelope.findings[0].message, message);
    let missing_session = if cfg!(unix) {
        "session.no-app"
    } else {
        "cli.host-unsupported"
    };
    let envelope = run(&["open", "web", "/"]);
    assert_eq!(envelope.findings[0].id, missing_session);
    let envelope = run(&["set-token", "web", "note.ink", "--value", "#fff"]);
    assert_eq!(envelope.findings[0].id, missing_session);
}

#[test]
fn help_and_input_schemas_explain_each_optional_host() {
    for (verb, action) in [
        ("check", "checks Contract and configured hosts"),
        ("build", "builds for the web"),
        ("dev", "serves the app interactively"),
        ("test", "runs hostless"),
    ] {
        let op = exact_cli::operation(verb).unwrap();
        let help = exact_cli::help::verb(op);
        let host = &exact_cli::schema::input(op)["properties"]["host"];
        assert!(
            help.contains(&format!("optional (with none, {action}).")),
            "{verb}: {help}"
        );
        assert_eq!(
            host["description"],
            format!("When the host is null, the command {action}."),
            "{verb}: {host}"
        );
    }
}

#[cfg(unix)]
#[test]
fn live_ios_open_keeps_input_and_reads_out_of_replay() {
    use exact_session_host::{About, Answer, Answered, Host, Record, Revisions, Through, Verdict};
    use std::sync::Arc;

    struct Device {
        about: About,
        dir: std::path::PathBuf,
        reads: usize,
        states: usize,
        revisions: usize,
        live: bool,
        url: String,
    }
    impl Host for Device {
        fn about(&self) -> &About {
            &self.about
        }

        fn send(&mut self, record: Record) -> Answer {
            // A refused answer keeps the last revisions that the host presented.
            let refused = |message: &str| Answer {
                at: Revisions {
                    applied: 1,
                    presented: 1,
                },
                result: Err(Box::new(exact_diag::Diagnostic::new(
                    exact_diag::ids::SESSION_REFUSED,
                    message,
                ))),
            };
            let slow = || std::thread::sleep(std::time::Duration::from_millis(400));
            let result = match record {
                Record::Requests => Answered::Requests(vec![]),
                Record::LiveRequests if self.live => Answered::Requests(vec![]),
                Record::Cancelled if self.url == "/uncancelled" => {
                    return refused("The host stopped after its first frame.");
                }
                Record::Revisions if self.url == "/stopped" => {
                    return refused("The host stopped.");
                }
                Record::State(_) => {
                    self.states += 1;
                    if self.states > 2 {
                        slow();
                    }
                    Answered::State(Ok(vec![(self.states != 2).to_string()]))
                }
                Record::Revisions => {
                    self.revisions += 1;
                    if self.revisions > 1 {
                        slow();
                    }
                    Answered::Revisions
                }
                Record::Cancelled => Answered::Cancelled(vec![]),
                Record::Url => Answered::Url("/".into()),
                Record::OpenLive(url) => {
                    self.live = true;
                    self.url.clone_from(&url);
                    if url == "/bad" {
                        return refused("The first frame failed after clock setup.");
                    }
                    match exact_session_host::stage::read(&self.dir) {
                        Ok(stage) if stage.name != "first scene" => {
                            return refused(&format!("opened in the stage {}", stage.name));
                        }
                        _ => {}
                    }
                    Answered::Opened(Ok(url))
                }
                Record::Open(url) if !self.live => Answered::Opened(Ok(url)),
                Record::Drag {
                    test_id,
                    by,
                    duration_ms,
                } if self.live => {
                    assert_eq!((test_id.as_str(), by, duration_ms), ("s", 100., 100));
                    Answered::Scrolled {
                        position: exact_session_host::ScrollPosition {
                            offset: 123.,
                            maximum: 500.,
                        },
                        through: Through::Platform,
                    }
                }
                Record::StartFrames { span, scroll } if self.live => {
                    assert_eq!(scroll.as_deref(), (span != "display").then_some("s"));
                    Answered::Recording
                }
                Record::StopFrames(span) if self.live => {
                    let scroll = (span != "display").then(|| "s".to_string());
                    let moving = span == "pager";
                    // A late interval before the pan and another after the cadence changes.
                    let mut samples: Vec<_> = [(0., 15.), (30., 40.), (50., 70.), (60., 80.)]
                        .map(
                            |(timestamp_ms, target_ms)| exact_session_host::DisplayFrame {
                                timestamp_ms,
                                target_ms,
                                offset: scroll.as_ref().map(|_| timestamp_ms),
                                dragging: moving && timestamp_ms == 30.,
                                decelerating: moving && timestamp_ms == 50.,
                            },
                        )
                        .into();
                    match span.as_str() {
                        "short" => samples.truncate(1),
                        "bad-budget" => samples[0].target_ms = 0.,
                        "bad-gap" => samples[1].timestamp_ms = 0.,
                        _ => {}
                    }
                    Answered::Frames(exact_session_host::FrameSpan {
                        samples,
                        observer_ms: 0.25,
                        scroll,
                    })
                }
                Record::Press(_) if self.live => Answered::Input {
                    verdict: Verdict::Accepted,
                    through: Through::Platform,
                },
                Record::Texts(id) => {
                    self.reads += 1;
                    if id == "slow" {
                        slow();
                    }
                    Answered::Texts(vec![self.reads.to_string()])
                }
                Record::Clock { .. } if !self.live => Answered::Clocked { now_ms: 1. },
                Record::Close => Answered::Closed,
                Record::Build => Answered::Url("no build record".into()),
                other => panic!("unexpected {other:?}"),
            };
            Answer {
                at: Revisions::default(),
                result: Ok(result),
            }
        }
    }

    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    std::fs::write(
        app.join("app.contract"),
        "component App\n  state on = true\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    let dir = exact_session::default_dir(app).unwrap();
    let hosts = exact_session::Hosts::default().carrier(
        "ios",
        Arc::new(|_, dir| {
            match exact_session_host::stage::read(dir) {
                Ok(stage) if stage.name != "launch" => {
                    return Err(format!("launched in the stage {}", stage.name))
                }
                _ => {}
            }
            let block = dir.with_file_name("block-stage");
            if block.exists() {
                let stage = dir.with_file_name("ios.open-stage.json");
                std::fs::remove_file(&stage).unwrap();
                std::fs::rename(block, stage).unwrap();
            }
            Ok(Box::new(Device {
                dir: dir.to_owned(),
                reads: 0,
                states: 0,
                revisions: 0,
                live: false,
                url: String::new(),
                about: About {
                    host: "ios".into(),
                    platform: Some("ios".into()),
                    refuses: vec![],
                    design: String::new(),
                },
            }))
        }),
    );
    let engine = exact_session::core_engine_for(app, &dir);
    let server = exact_session::start_with(&dir, engine, hosts).unwrap();
    let run = |line: &str| {
        let args = line
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        exact_cli::run(&args, app)
    };
    // The launch leaves a directory where the next stage must be written.
    std::fs::create_dir_all(dir.join("block-stage")).unwrap();
    let failed = run("open ios / --live");
    assert_ne!(failed.exit_code, 0, "{failed:?}");
    assert_eq!(failed.result["checkpoint"], "", "{failed:?}");
    std::fs::rename(dir.join("ios.open-stage.json"), dir.join("blocked-stage")).unwrap();
    // An ordinary open after each failure proves that no live host remains.
    for url in ["/bad", "/uncancelled"] {
        let failed = run(&format!("open ios {url} --live"));
        assert_ne!(failed.exit_code, 0, "{failed:?}");
        assert_eq!(failed.result["checkpoint"], "", "{failed:?}");
        let held = run("open ios /");
        assert_ne!(held.result["checkpoint"], "live", "{held:?}");
        assert_eq!(held.exit_code, 0, "{held:?}");
        assert_eq!(run("close ios").exit_code, 0);
    }
    let drag = "scroll ios s --by 100 --drag-ms 100";
    let refused = run(drag);
    assert_eq!(refused.findings[0].id, "session.refused", "{refused:?}");
    assert!(refused.findings[0].message.contains("--live"));
    assert_eq!(refused.result["checkpoint"], "", "{refused:?}");
    let capture = "record ios pager --frames start --scroll s";
    let refused = run(capture);
    assert_eq!(refused.findings[0].id, "session.refused", "{refused:?}");
    assert!(refused.findings[0].message.contains("--live"));
    let open_handle = |line: &str, before: &str| {
        let start = run(line);
        assert_eq!(start.result["checkpoint"], before, "{start:?}");
        let handle = start.result["handle"]["handle"].as_str().unwrap();
        let done = run(&format!("wait {handle} --within 2000"));
        assert_eq!(done.result["checkpoint"], "live", "{done:?}");
    };
    open_handle("open ios / --live --handle", "");
    for bad in [
        "record ios --frames start",
        "record pager --frames start",
        "record ios pager --frames start --since",
        "record ios pager --frames stop --scroll s",
        "record ios pager --frames pause",
        "scroll web s --by 10 --drag-ms 100",
        "scroll ios s --to end --drag-ms 100",
        "scroll ios s --by 0 --drag-ms 100",
    ] {
        assert_eq!(run(bad).findings[0].id, "session.conflicting-arguments");
    }
    let frames = |line: &str| {
        let envelope = run(line);
        let schema = exact_cli::schema::output(exact_cli::operation("record").unwrap());
        let errors = support::validate(&schema, &serde_json::json!(envelope));
        assert!(errors.is_empty(), "{errors:?}");
        envelope.result
    };
    assert_eq!(frames(capture)["recording"], true);
    let dragged = run(drag);
    assert_eq!(dragged.result["through"], "platform", "{dragged:?}");
    assert_eq!(dragged.result["position"]["offset"], 123.);
    assert_eq!(dragged.result["checkpoint"], "live");
    let press = run("press ios start");
    assert_eq!(press.result["through"], "platform", "{press:?}");
    assert_eq!(press.result["checkpoint"], "live");
    let report = frames("record ios pager --frames stop --json");
    assert_eq!(report["checkpoint"], "live");
    assert_eq!(report["span"], "pager");
    assert_eq!(report["duration_ms"], 60.);
    assert_eq!(report["observer_ms"], 0.25);
    assert_eq!(report["worst_ms"], 30.);
    assert_eq!(report["late_share"], 2. / 3.);
    assert_eq!(report["frames"][0]["hitch_ms"], 15.);
    assert_eq!(report["frames"][1]["target_ms"], 40.);
    assert_eq!(report["frames"][1]["hitch_ms"], 10.);
    assert_eq!(report["scroll_frames"], 2);
    assert_eq!(report["scroll_worst_ms"], 20.);
    assert_eq!(report["scroll_late_share"], 0.5);
    for (span, option) in [("display", ""), ("idle", "--scroll s")] {
        assert_eq!(
            frames(&format!("record ios {span} --frames start {option}"))["recording"],
            true
        );
        let idle = frames(&format!("record ios {span} --frames stop --json"));
        assert_eq!(idle["scroll_frames"], 0);
        for key in ["scroll_worst_ms", "scroll_late_share"] {
            assert_eq!(idle.get(key), Some(&serde_json::Value::Null));
        }
    }
    for (span, why) in [
        ("short", "longer span"),
        ("bad-budget", "Invalid display"),
        ("bad-gap", "Invalid display"),
    ] {
        let refused = run(&format!("record ios {span} --frames stop"));
        assert_ne!(refused.exit_code, 0, "{refused:?}");
        assert!(refused.findings[0].message.contains(why), "{refused:?}");
    }
    // Three observations require the wait to notice changes without another input.
    let wait = run("wait ios reading --shows 3 --within 2000");
    assert_eq!(wait.exit_code, 0, "{wait:?}");
    assert_eq!(run("show ios reading").result["texts"][0], "4");
    // The reading ends after the bound, so nothing shows that the value was there in time.
    let late = run("wait ios slow --shows 5 --within 100");
    let missed = late.findings.first().map(|f| f.id.as_str());
    assert_eq!(missed, Some("session.wait-missed"), "{late:?}");
    assert_eq!(run("wait ios slow --shows 6 --within 0").exit_code, 0);
    // The first reading decides: a later one is slow, and by then the app has changed.
    for line in ["--state on --within 200", "--presented --within 200"] {
        let first = run(&format!("wait ios {line}"));
        assert_eq!(first.exit_code, 0, "{first:?}");
    }
    let once = run("wait ios --state on --within 0");
    let missed = once.findings.first().map(|f| f.id.as_str());
    assert_eq!(missed, Some("session.wait-missed"), "{once:?}");
    // A later live open that fails keeps the live host and its app.
    let failed = run("open ios /uncancelled --live");
    assert_ne!(failed.exit_code, 0, "{failed:?}");
    assert_eq!(failed.result["checkpoint"], "live", "{failed:?}");
    assert_eq!(run("show ios reading").result["texts"][0], "7");
    for line in [
        "clock ios +1",
        "clock ios settle",
        "reopen ios live",
        "set-token ios ink --value red",
        "set-style ios reading --property gap --value 12",
    ] {
        let refused = run(line);
        assert!(
            refused.findings[0].message.contains("close ios"),
            "{refused:?}"
        );
        assert_eq!(refused.result["checkpoint"], "live");
    }
    open_handle("open ios / --live --handle", "live");
    open_handle("open ios / --handle", "live");
    open_handle("open ios /stopped --handle", "live");
    let stopped = run("wait ios 1 --presented --within 0");
    let missed = stopped.findings.first().map(|f| f.id.as_str());
    assert_eq!(missed, Some("session.wait-missed"), "{stopped:?}");
    assert_eq!(run("close ios").exit_code, 0);
    let read = run("requests ios");
    assert!(read.result["checkpoint"]
        .as_str()
        .unwrap()
        .starts_with("0."));
    for url in ["/bad", "/"] {
        let refused = run(&format!("open ios {url} --live"));
        assert!(
            refused.findings[0].message.contains("close ios"),
            "{refused:?}"
        );
        assert_eq!(refused.result["checkpoint"], read.result["checkpoint"]);
    }
    let held = run("open ios /");
    assert!(held.result["checkpoint"]
        .as_str()
        .unwrap()
        .starts_with("1."));
    assert_eq!(run("open ios / --live").findings[0].id, "session.refused");
    for line in ["open / --live", "open web / --live"] {
        assert_eq!(run(line).findings[0].id, "session.conflicting-arguments");
    }
    let client = exact_session::client::Client::connect(&dir).unwrap();
    client
        .call(exact_session::api::Op::Host {
            host: "ios#2".into(),
            record: serde_json::json!({"open_live": "/"}),
        })
        .unwrap();
    assert_eq!(client.checkpoint(), "live");
    let held = client.call(exact_session::api::Op::Host {
        host: "ios#2".into(),
        record: serde_json::json!({"clock": {"by_ms": 1.0}}),
    });
    let held = held.unwrap_err().message;
    assert!(held.contains("close ios#2"), "{held}");
    let asking = exact_session::client::Client::connect(&dir).unwrap();
    let why = exact_session::api::Op::Why("ios#2/publication".into());
    asking.call(why).unwrap();
    assert_eq!(asking.checkpoint(), "live");
    drop(asking);
    assert_eq!(run("clock ios +1").result["now_ms"], 1.);
    // The second device closes by its name, and the first keeps its count of reads.
    let reads = || run("show ios reading").result["texts"][0].clone();
    assert_eq!(reads(), "1");
    let closed = run("close ios#2");
    assert_eq!(closed.exit_code, 0, "{closed:?}");
    assert_eq!(closed.result["closed"], serde_json::json!(["ios#2"]));
    assert_eq!(closed.result["session"], "running");
    assert_eq!(reads(), "2");
    assert_eq!(
        run("close ios ios#2").findings[0].id,
        "session.conflicting-arguments"
    );
    assert_ne!(run("close phone").exit_code, 0);
    drop(client);
    exact_session::close(&dir).unwrap();
    if let exact_session::Started::New(handle) = server {
        handle.join();
    }
}
