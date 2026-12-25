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
