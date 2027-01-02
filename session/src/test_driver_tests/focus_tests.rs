use super::*;

#[test]
fn authored_field_taps_follow_focus_without_typing_or_repeating() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), r#"component App:
  state query = ""
  state history = ""
  state shown = true
  action record(part: string):
    history = history + part
  action edit(v: string):
    query = v
  action toggle:
    shown = !shown
  view:
    main:
      header:
        if shown:
          input type="search" aria-label="Search" value=query input=edit focus=record("S") blur=record("s") testId="search"
      input aria-label="Title" value=query input=edit focus=record("T") blur=record("t") testId="title"
      button "Toggle" press=toggle testId="toggle"
"#).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "field transfer"
  tap "search"
  expect focused "search"
  tap "search"
  expect state query == ""
  expect state history == "S"
  type "search" "Asia"
  tap "title"
  expect focused "title"
  expect state history == "SsT"
  expect state query == "Asia"
  tap "search"
  expect state history == "SsTtS"
  tap "toggle"
  tap "toggle"
  tap "search"
  expect state history == "SsTtSS"
  expect focused "search"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
    let mode = CompileMode::Authored;
    let wrong = parse(
        &dir.0,
        r#"test "focus requires a live mount"
  expect focused "search"
  tap "search"
  expect focused "title"
  tap "toggle"
  tap "toggle"
  expect focused "search"
  expect focused "missing"
"#,
        mode,
    )
    .unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &wrong[0],
        mode,
        |_, observed| {
            assert!(observed.failures.is_empty(), "{observed:?}");
            assert_eq!(
                messages(observed.assertions),
                [
                    "expected \"search\" to be focused",
                    "expected \"title\" to be focused",
                    "expected \"search\" to be focused",
                    "no node has test ID \"missing\"",
                ]
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn authored_field_focus_survives_replay_and_rechecks_the_target_after_blur() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state log = ""
  state live = true
  action enter:
    log = log + "A"
  action leave:
    log = log + "B"
    live = false
  action wrong:
    log = "wrong"
  view:
    main:
      input aria-label="First" focus=enter blur=leave testId="first"
      input aria-label="Disabled" disabled=true focus=wrong testId="disabled"
      column display="none":
        input aria-label="Hidden" focus=wrong testId="hidden"
      if live:
        input aria-label="Next" focus=wrong testId="next"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let test = parse(&dir.0, "test \"focus\"\n  tap \"first\"\n", mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let tap = |target: &str, want| {
                let node = find(client, target).unwrap().unwrap();
                let answer = call(client, Op::Input(Event::Press { node })).unwrap();
                assert!(
                    matches!(answer, Answer::Verdict(v) if v == want),
                    "{target}: {answer:?}"
                );
            };
            let first = client.checkpoint();
            for _ in 0..2 {
                assert!(matches!(
                    call(client, Op::TestFocus("first".into()))?,
                    Answer::TestFocus(Ok(true))
                ));
                assert_eq!(client.checkpoint(), first);
                tap("hidden", Verdict::Dropped);
                tap("disabled", Verdict::Dropped);
                tap("first", Verdict::Accepted);
                tap("next", Verdict::Accepted);
                assert!(matches!(call(client, Op::TestValue("log".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s == "AB"));
                assert!(find(client, "next")?.is_none());
                assert!(matches!(
                    call(client, Op::TestFocus("first".into()))?,
                    Answer::TestFocus(Ok(false))
                ));
                assert!(matches!(
                    call(client, Op::Reopen(first.clone()))?,
                    Answer::Url(_)
                ));
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn authored_focus_follows_autofocus_and_element_commands() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state history = ""
  state shown = true
  action record(part: string):
    history = history + part
  action move:
    shown = true
    focus("target")
  action skip:
    focus("missing")
    focus("disabled")
    focus("hidden")
    focus("label")
  action dismiss:
    blur()
  action toggle:
    shown = !shown
  view:
    main:
      if shown:
        input autofocus aria-label="Search" focus=record("S") blur=record("s") testId="search"
      button "Move" press=move testId="move"
      button "Target" press=move id="target" testId="destination" focus=record("T") blur=record("t")
      text "Label" id="label"
      input disabled=true aria-label="Disabled" id="disabled"
      column display="none":
        input aria-label="Hidden" id="hidden"
      button "Skip" press=skip testId="skip"
      button "Dismiss" press=dismiss testId="dismiss"
      button "Toggle" press=toggle testId="toggle"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let test = parse(
        &dir.0,
        r#"test "mount and transfer"
  expect focused "search"
  tap "move"
  clock settle
  expect focused "destination"
  tap "move"
  tap "skip"
  expect focused "destination"
  expect state history == "SsT"
  tap "dismiss"
  expect state history == "SsTt"
  tap "toggle"
  tap "toggle"
  expect focused "search"
  expect state history == "SsTtS"
  tap "toggle"
  tap "move"
  expect focused "destination"
  expect state history == "SsTtST"
"#,
        mode,
    )
    .unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(
                result.failures.is_empty() && result.assertions.is_empty(),
                "{result:?}"
            );
            let after = client.checkpoint();
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert!(matches!(
                call(client, Op::TestFocus("destination".into()))?,
                Answer::TestFocus(Ok(true))
            ));
            assert_eq!(client.checkpoint(), after);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn authored_autofocus_on_a_new_route_survives_blur() {
    let outcome = run_fixture(
        r#"routes nav
  home "/"
  find "/find"

component App
  state history = ""
  action record(part: string)
    history = history + part
  action open
    blur()
    nav = go(nav, "/find")
  action direct
    nav = go(nav, "/find")
  action dismiss
    blur()
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          if e.name == "find"
            column focusin=record("I") focusout=record("O")
              input aria-label="Find" testId="find" autofocus=true focus=record("F") blur=record("B")
            button "Dismiss" press=dismiss testId="dismiss"
          else
            input aria-label="Home" testId="home"
            button "Open" press=open testId="open"
            button "Direct" press=direct testId="direct"
"#,
        r#"test "blur before navigation"
  tap "open"
  clock settle
  expect focused "find"
  expect state history == "FI"
  tap "dismiss"
  clock settle
  expect state history == "FIBO"
  tap "find"
  expect state history == "FIBOFI"
test "leave a focused editor"
  tap "home"
  expect focused "home"
  tap "open"
  expect focused "find"
test "navigation alone"
  tap "direct"
  expect focused "find"
  expect state history == "FI"
"#,
    );
    assert_eq!(outcome.text, "3 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn authored_autofocus_respects_the_current_editor_and_explicit_focus() {
    let outcome = run_fixture(
        r#"component App
  state shown = false
  state history = ""
  action record(part: string)
    history = history + part
  action toggle
    shown = !shown
  action choose
    shown = true
    focus("other")
  action redirect
    history = history + "C"
    focus("first")
  action dismiss
    blur()
  view
    column
      input aria-label="Disabled" autofocus=true disabled=true focus=record("X")
      input aria-label="First" id="first" testId="first" autofocus=true focus=record("A") blur=record("a")
      if shown
        input aria-label="Next" testId="next" autofocus=true focus=record("B")
        input aria-label="Other" id="other" focus=redirect
      button "Toggle" press=toggle testId="toggle"
      button "Choose" press=choose testId="choose"
      button "Dismiss" press=dismiss testId="dismiss"
"#,
        r#"test "a retained field does not retry after dismissal"
  expect focused "first"
  tap "toggle"
  expect focused "first"
  tap "dismiss"
  expect state history == "Aa"
  tap "toggle"
  tap "toggle"
  expect focused "next"
  expect state history == "AaB"
test "a named editor takes priority and its handler can move focus"
  tap "dismiss"
  tap "choose"
  expect focused "first"
  expect state history == "AaCA"
"#,
    );
    assert_eq!(outcome.text, "2 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn selecting_the_text_of_a_field_moves_the_focus_and_the_test_goes_on() {
    let out = run_fixture(
        r#"component App:
  state name = "Draft"
  state editing = false
  state seen = 0
  action rename:
    editing = true
    selectText("name")
    seen = seen + 1
  view:
    column:
      button "Rename" press=rename testId="rename"
      if editing:
        input bind=name id="name" aria-label="Name" testId="name"
      text `${seen}` testId="seen"
"#,
        r#"test "rename":
  tap "rename"
  expect focused "name"
  expect text "seen" == "1"
  type "name" "Final"
  expect state name == "Final"
"#,
    );
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}

const EDITS: &str = r#"component App:
  state log = ""
  state first = ""
  state note = "a"
  state day = "2026-01-02"
  state shape = "line"
  state shapes = ["line"]
  state closed = false
  action mark(part: string):
    log = log + part
  action name(text: string):
    first = text
    log = log + text
  action write(text: string):
    note = text
    log = log + text
  action pick(text: string):
    day = text
    log = log + text
  action draw(text: string):
    shape = text
    log = log + text
  action load:
    shapes = ["ring", "line"]
  action close:
    closed = true
  action away:
    focus("first")
  view:
    column:
      input id="first" value=first input=name focus=mark("F;") blur=mark(";f;") aria-label="First" testId="first"
      textarea value=note input=write focus=mark("N;") aria-label="Note" testId="note"
      input type="date" value=day change=pick focus=mark("D;") aria-label="Day" testId="day"
      select value=shape change=draw focus=load aria-label="Shape" testId="shape":
        for name in shapes key=name:
          option name value=name
      input value="" input=name focus=mark("X;") readonly=true aria-label="Fixed" testId="fixed"
      input value="" input=name focus=close disabled=closed aria-label="Off" testId="off"
      input value="" input=name focus=close readonly=closed aria-label="Locked" testId="locked"
      input value="" input=name focus=away aria-label="Away" testId="away"
      if !closed:
        input value="" input=name focus=close aria-label="Gone" testId="gone"
"#;

#[test]
fn an_edit_moves_the_focus_to_its_field_first() {
    let out = run_fixture(
        EDITS,
        r#"test "the actions run in order, and once":
  type "first" "ab"
  type "first" "c" append
  type "note" paste "b"
  expect focused "note"
  expect state log == "F;ababc;f;N;ab"
test "a date and a select":
  type "day" "2026-10-10"
  expect focused "day"
  type "shape" "ring"
  expect focused "shape"
  expect state log == "D;2026-10-10ring"
test "a refused edit keeps what the focus did":
  type "day" "2026-02-30" expect refusal
  expect focused "day"
  expect state log == "D;"
  type "day" "2026-10-10"
  expect state log == "D;2026-10-10"
test "a read-only field gets no focus":
  type "fixed" "x" expect refusal
  expect state log == ""
test "the focus action takes the field away":
  type "off" "x" expect refusal
  expect state first == ""
test "the focus action locks the field":
  type "locked" "x" expect refusal
  expect state first == ""
test "the focus action removes the field":
  type "gone" "x" expect refusal
  expect state first == ""
test "the focus action moves the focus on":
  type "away" "x" expect refusal
  expect focused "first"
  expect state log == "F;"
"#,
    );
    assert_eq!(out.text, "8 tests, 0 failed", "{:?}", out.findings);
    let out = run_fixture(EDITS, "test \"lost\":\n  type \"off\" \"x\"\n");
    let why = &out.findings[0].message;
    assert!(why.contains("the target did not receive focus"), "{why}");
    let out = run_fixture(EDITS, "test \"locked\":\n  type \"locked\" \"x\"\n");
    let why = &out.findings[0].message;
    assert!(why.contains("the field is read-only"), "{why}");
}

#[test]
fn a_picker_of_a_phone_takes_no_focus() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), EDITS).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "edits":
  type "first" "a"
  type "day" "2026-10-10"
  expect state log == "F;a2026-10-10"
"#,
    )
    .unwrap();
    for target in ["ios", "android"] {
        let mut request = request(&dir.0, "app.test.contract");
        let targets = vec![target.to_string()];
        request.args = [("target", Some(exact_op::Arg::Strings(targets)))].into();
        let out = crate::cli::authored_test(&request);
        let passed = format!("{target}: 1 tests, 0 failed");
        assert_eq!(out.text, passed, "{:?}", out.findings);
    }
}

#[test]
fn append_uses_the_value_set_on_focus_and_keeps_a_password_out_of_the_record() {
    let out = run_fixture(
        r#"component App:
  state value = ""
  state complete = false
  action fill:
    value = "start"
  action edit(text: string):
    value = text
    complete = text == "start-end"
  view:
    input type="password" value=value focus=fill input=edit aria-label="Password" testId="pwd"
"#,
        r#"test "finish the password":
  type "pwd" "-end" append
  expect state complete == true
"#,
    );
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
    assert_eq!(
        out.result["tests"][0]["inputs"],
        serde_json::json!(["open /", r#"type pwd "•••""#])
    );
}

#[test]
fn an_edit_that_moves_the_focus_replays() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), EDITS).unwrap();
    let mode = CompileMode::Authored;
    let source = r#"test "boot":
  expect state closed == false
test "edits":
  type "off" "x" expect refusal
  type "first" "a"
  type "day" "2026-02-30" expect refusal
  type "day" "2026-10-10"
"#;
    let test = parse(&dir.0, source, mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let steps = &test[1].steps;
            // The field disables itself. No control retains the focus.
            let boot = client.checkpoint();
            run_step(client, &steps[0])?;
            let disabled = client.checkpoint();
            assert_ne!(disabled, boot);
            assert!(matches!(call(client, Op::Reopen(disabled))?, Answer::Url(_)));
            assert!(matches!(
                call(client, Op::TestValue("closed".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Bool(true)))
            ));
            assert!(matches!(call(client, Op::Reopen(boot))?, Answer::Url(_)));
            assert!(matches!(
                call(client, Op::TestValue("closed".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Bool(false)))
            ));
            run_step(client, &steps[1])?;
            let before = client.checkpoint();
            run_step(client, &steps[2])?;
            let refused = client.checkpoint();
            assert_ne!(before, refused);
            assert!(matches!(call(client, Op::Reopen(refused))?, Answer::Url(_)));
            assert!(matches!(
                call(client, Op::TestFocus("day".into()))?,
                Answer::TestFocus(Ok(true))
            ));
            assert!(matches!(call(client, Op::TestValue("log".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s == "F;a;f;D;"));
            run_step(client, &steps[3])?;
            let after = client.checkpoint();
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert_eq!(client.checkpoint(), after);
            assert!(matches!(call(client, Op::TestValue("log".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s == "F;a;f;D;2026-10-10"));
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn an_edit_that_cannot_follow_the_focus_runs_no_action() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), EDITS).unwrap();
    let mode = CompileMode::Authored;
    let last = |source: &str| {
        let test = parse(&dir.0, source, mode).unwrap();
        let carrier = crate::built_carrier();
        run(&dir.0, carrier, &test[0], mode, |client, _| {
            let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                panic!("no record");
            };
            Ok(turns.last().unwrap().clone())
        })
        .unwrap()
        .0
    };
    for field in ["off", "locked", "gone", "away"] {
        let source = format!("test \"lost\":\n  type \"{field}\" \"x\" expect refusal\n");
        let turn = last(&source);
        assert!(turn.skipped_action, "{field}: {turn:?}");
        assert_eq!(turn.handler, crate::api::Handler::Absent, "{field}");
    }
    // A picker takes no paste, so it gets no focus either.
    let turn = last("test \"paste\":\n  type \"day\" paste \"2026-10-10\"\n");
    assert!(turn.writes.is_empty(), "{turn:?}");
}
