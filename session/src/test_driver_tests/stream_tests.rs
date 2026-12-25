use super::*;

fn run(app: &Path, script: &str, expected: &str) {
    std::fs::write(app.join("app.test.contract"), script).unwrap();
    let out = exact_test(app, "app.test.contract");
    assert_eq!(out.text, expected, "{:?}", out.findings);
}

#[test]
fn chat_events_follow_the_subscription_clock_and_retire_with_the_reader() {
    let dir = Dir::fresh().unwrap();
    let app = &dir.0;
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.chat","name":"Chat"},
        "event_streams":{"message":{"on_open":"opened","on_event":"received","on_end":"ended"}}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"type Message = { text: string }
source chat() -> Message:
  url "https://chat.example/messages"
routes nav:
  tab chat "/":
    away "/away"
component Chat:
  state visible = true
  state history = ""
  state opens = 0
  state ends = 0
  state outcome = ""
  state atDeadline = ""
  state label = ""
  resource message = chat() when visible && top(nav).name == "chat" as shape Message else empty()
  derive formatted = "[" + message.text + "]"
  task later mount:
    after(100, snapshot)
  action snapshot:
    atDeadline = history
  action opened:
    opens = opens + 1
  action received:
    history = history + message.text
    label = formatted
    visible = message.text != "stop"
  action ended:
    ends = ends + 1
    outcome = failed(message) ? "failed" : "closed"
  action leave:
    nav = push(nav, "/away")
  action reconnect:
    refresh message
  view:
    column:
      text history testId="history"
      text message.text testId="latest"
      text (failed(message) ? "failed" : pending(message) ? "waiting" : "ready") testId="status"
      button "Leave" press=leave testId="leave"
      button "Reconnect" press=reconnect testId="reconnect"
"#,
    )
    .unwrap();
    run(
        app,
        r#"answer events "message" with [at 99 {"text":"Hi"}, at 100 {"text":"!"}] close at 101
test "Two chat messages":
  expect state opens == 1
  expect fetch "https://chat.example/messages" has header "Accept"
  expect text "status" == "waiting"
  clock +98
  expect text "history" == ""
  clock +1
  expect text "history" == "Hi"
  expect text "status" == "ready"
  clock +1
  expect text "history" == "Hi!"
  expect state ends == 0
  clock +10000
  expect state ends == 1
  expect state outcome == "closed"
  expect text "latest" == "!"
  expect fetch "https://chat.example/messages" times == 1
  expect no failures
test "A single advance visits each deadline, timers first":
  clock +200
  expect state atDeadline == "Hi"
  expect state label == "[!]"
  expect text "history" == "Hi!"
test "Reload drops the old reader":
  clock +99
  reload
  clock +98
  expect text "history" == ""
  clock +1
  expect text "history" == "Hi"
  expect state ends == 0
  expect fetch "https://chat.example/messages" times == 2
test "Leaving chat retires the reader":
  clock +99
  tap "leave"
  clock +200
  expect state ends == 0
  expect text "history" == "Hi"
  back
  clock +98
  expect text "history" == "Hi"
  clock +3
  expect text "history" == "HiHi!"
  expect state ends == 1
  expect fetch "https://chat.example/messages" times == 2
test "Before data":
  before data
  answer events "message" with [at 0 {"text":"Hello"}]
  expect state opens == 0
  clock data
  expect state opens == 1
  expect text "history" == "Hello"
test "A replacement rule affects only the next subscription":
  clock +99
  answer events "message" with [at 1 {"text":"B"}]
  clock +1
  expect text "history" == "Hi!"
  tap "reconnect"
  clock settle
  expect text "history" == "Hi!B"
  expect state ends == 0
  expect fetch "https://chat.example/messages" times == 2
test "Reject the second value and ignore the rest":
  answer events "message" with [at 0 {"text":"A"}, at 1 {"text":false}, at 1 {"text":"B"}]
  clock +1
  expect text "history" == "A"
  expect text "latest" == "A"
  expect text "status" == "failed"
  expect state outcome == "failed"
  expect state ends == 1
test "An explicit refresh retries a failed subscription":
  answer events "message" with [] error at 10
  clock +100
  expect state opens == 1
  expect state outcome == "failed"
  answer events "message" with [at 2 {"text":"stop"}, at 2 {"text":"late"}] close at 2
  tap "reconnect"
  clock +2
  expect state opens == 2
  expect text "history" == "stop"
  expect state ends == 1
  expect no failures
"#,
        "8 tests, 0 failed",
    );
    std::fs::write(
        app.join("app.test.contract"),
        r#"test "Unknown resource":
  answer events "typo" with []
  clock +1
"#,
    )
    .unwrap();
    let out = exact_test(app, "app.test.contract");
    assert!(
        out.findings
            .iter()
            .any(|d| d.message.contains("No stream resource named \"typo\"")),
        "{:?}",
        out.findings
    );
}

#[test]
fn a_local_module_stream_uses_the_same_schedule_and_its_own_type() {
    let dir = Dir::fresh().unwrap();
    let app = &dir.0;
    std::fs::create_dir_all(app.join("modules/meter/apple")).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.meter","name":"Meter"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("modules/meter/apple/Meter.swift"),
        "struct Meter {}",
    )
    .unwrap();
    std::fs::write(
        app.join("modules/meter/module.contract"),
        "module:\n  stream samples(sensor: string): number latest-value\n",
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use samples from "local/meter"
component Meter:
  state sensor = "left"
  resource reading = samples(sensor=sensor) as shape number else empty()
  action change:
    sensor = "right"
  action retry:
    refresh reading
  view:
    column:
      text reading testId="value"
      text (failed(reading) ? "failed" : current(reading) ? "current" : "waiting") testId="status"
      button "Retry" testId="retry" press=retry
      button "Change" testId="change" press=change
"#,
    )
    .unwrap();
    run(
        app,
        r#"test "A disconnected meter keeps its last reading":
  answer events "reading" with [at 0 42] error at 10
  expect text "value" == "42"
  expect text "status" == "current"
  clock +10
  expect text "value" == "42"
  expect text "status" == "failed"
  expect sent samples times == 1
  answer events "reading" with [at 1 43, at 2 false]
  tap "retry"
  expect sent samples times == 2
  clock +1
  expect text "status" == "current"
  clock +1
  expect text "value" == "43"
  expect text "status" == "failed"
test "Changing sensors retires pending samples and errors":
  answer events "reading" with [at 99 10, at 100 20] error at 101
  clock +99
  tap "change"
  expect sent samples times == 2
  clock +98
  expect text "status" == "waiting"
  clock +1
  expect text "value" == "10"
  clock +1
  expect text "value" == "20"
  clock +1
  expect text "status" == "failed"
"#,
        "2 tests, 0 failed",
    );
    std::fs::write(
        app.join("app.test.contract"),
        r#"test "Read a subscription's argument":
  answer events "reading" with []
  expect sent samples.0 == "left"
"#,
    )
    .unwrap();
    let out = exact_test(app, "app.test.contract");
    assert!(
        failures(&out)[0].1[0].contains("`expect sent samples times == N`"),
        "{:?}",
        out.findings
    );
}

/// `share` cannot be computed once `ratio` is zero, so a callback that writes zero refuses.
const REFUSING: &str = r#"type Message = { text: string }
source chat() -> Message:
  url "https://chat.example/messages"
component Chat:
  state divisor = 1
  state ratio = 1
  state seen = ""
  state atEnd = "none"
  resource message = chat() as shape Message else empty()
  derive share = 10 / ratio
  action received:
    seen = seen + message.text
    ratio = message.text == "zero" ? 0 : 1
  action ended:
    atEnd = current(message) ? "current" : "placeholder"
    ratio = divisor
  action breakEnd:
    divisor = 0
  action reconnect:
    refresh message
  view:
    column:
      text (failed(message) ? "failed" : pending(message) ? "waiting" : "ready") testId="status"
      text (current(message) ? "current" : "placeholder") testId="current"
      text seen testId="seen"
      text share testId="share"
      button "Break" press=breakEnd testId="break"
      button "Reconnect" press=reconnect testId="reconnect"
"#;

fn refusing_app() -> Dir {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.chat","name":"Chat"},
        "event_streams":{"message":{"on_event":"received","on_end":"ended"}}}"#,
    )
    .unwrap();
    std::fs::write(dir.0.join("app.contract"), REFUSING).unwrap();
    dir
}

#[test]
fn a_refusing_callback_fails_the_stream_and_the_test_goes_on() {
    let dir = refusing_app();
    let app = &dir.0;
    run(
        app,
        r#"answer events "message" with [at 1 {"text":"a"}] close at 2
test "The end callback refuses":
  tap "break"
  clock +2
  expect text "status" == "failed"
  expect state atEnd == "none"
  expect state seen == "a"
  tap "reconnect"
  clock +1
  expect text "status" == "ready"
  expect state seen == "aa"
test "The event callback refuses":
  answer events "message" with [at 1 {"text":"a"}, at 2 {"text":"zero"}, at 3 {"text":"late"}]
  clock +5
  expect text "status" == "failed"
  expect text "current" == "current"
  expect state seen == "a"
  expect state atEnd == "current"
test "Both callbacks refuse":
  answer events "message" with [at 2 {"text":"zero"}]
  tap "break"
  clock +2
  expect text "status" == "failed"
  expect text "current" == "placeholder"
  expect state atEnd == "none"
"#,
        "3 tests, 0 failed",
    );
    std::fs::write(
        app.join("app.test.contract"),
        r#"answer events "message" with [at 1 {"text":"a"}] close at 2
test "end":
  tap "break"
  clock +2
  expect no failures
test "event":
  answer events "message" with [at 1 {"text":"zero"}]
  clock +1
  expect no failures
test "both":
  answer events "message" with [at 1 {"text":"zero"}]
  tap "break"
  clock +1
  expect no failures
test "value":
  answer events "message" with [at 1 {"text":1}]
  clock +1
  expect no failures
test "arranged":
  answer events "message" with [] error at 1
  clock +1
  expect no failures
"#,
    )
    .unwrap();
    let out = exact_test(app, "app.test.contract");
    let rows = failures(&out);
    let counts: Vec<_> = rows.iter().map(|(_, why)| why.len()).collect();
    assert_eq!(counts, [1, 1, 2, 1, 0], "{rows:?}");
    for (_, why) in &rows[..3] {
        assert!(
            why.iter()
                .all(|w| w.contains("turn ") && w.contains("NonFiniteValue")),
            "{why:?}"
        );
    }
    assert!(rows[3].1[0].contains("resource message failed"), "{rows:?}");
}

#[test]
fn a_refused_stream_turn_reopens_from_the_journal() {
    let dir = refusing_app();
    let mode = CompileMode::Authored;
    let tests = parse(
        &dir.0,
        r#"test "refused end"
  answer events "message" with [at 1 {"text":"zero"}] close at 2
  tap "break"
  clock +2
"#,
        mode,
    )
    .unwrap();
    super::run(
        &dir.0,
        crate::built_carrier(),
        &tests[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let turns = recorded(client, Range::Since(None))?;
            let refused = |turns: &[Recorded]| {
                (turns.iter())
                    .filter(|t| matches!(t.commit, Commit::Refused { .. }))
                    .count()
            };
            assert_eq!(refused(&turns), 2);
            call(client, Op::Reopen(turns.last().unwrap().checkpoint.clone()))?;
            assert_eq!(refused(&recorded(client, Range::Since(None))?), 2);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn a_close_before_any_event_leaves_the_placeholder() {
    let dir = refusing_app();
    run(
        &dir.0,
        r#"test "Nothing arrived":
  answer events "message" with [] close at 10
  expect text "status" == "waiting"
  clock +10
  expect text "status" == "ready"
  expect text "current" == "placeholder"
  expect state atEnd == "placeholder"
  expect no failures
test "A failure keeps the last event current":
  answer events "message" with [at 1 {"text":"a"}] error at 2
  clock +2
  expect text "status" == "failed"
  expect text "current" == "current"
  expect state atEnd == "current"
  tap "reconnect"
  expect text "current" == "current"
"#,
        "2 tests, 0 failed",
    );
}

#[test]
fn a_callback_that_refreshes_is_refused() {
    let dir = refusing_app();
    let app = &dir.0;
    let source = REFUSING.replace("    ratio = divisor\n", "    refresh message\n");
    std::fs::write(app.join("app.contract"), source).unwrap();
    std::fs::write(
        app.join("app.test.contract"),
        "test \"open\":\n  expect state seen == \"\"\n",
    )
    .unwrap();
    let out = exact_test(app, "app.test.contract");
    let text = format!("{} {:?}", out.text, out.findings);
    assert!(text.contains("never refresh"), "{text}");
}

#[test]
fn a_real_clock_step_keeps_its_slices_beside_a_stream() {
    let dir = refusing_app();
    let mode = CompileMode::Authored;
    let tests = parse(
        &dir.0,
        "test \"open\"\n  answer events \"message\" with [at 10 {\"text\":\"a\"}, at 60 {\"text\":\"b\"}]\n  clock +50 real\n  expect state seen == \"a\"\n  clock +10 real\n  expect state seen == \"ab\"\n",
        mode,
    )
    .unwrap();
    super::run(
        &dir.0,
        crate::built_carrier(),
        &tests[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let Answer::Turns(turns) = call(client, Op::Turns(0))? else {
                panic!("the session did not list its turns");
            };
            let slices: Vec<f64> = (turns.iter())
                .filter_map(|turn| match &turn.cause {
                    exact_engine_api::Cause::Event(Event::Clock { by_ms }) => *by_ms,
                    _ => None,
                })
                .collect();
            assert_eq!(slices, [50., 10.]);
            Ok(())
        },
    )
    .unwrap();
}
