//! Resources that ask one `latest-value` stream the same question share its events in a test.
use super::stream_tests::{meter, run};
use super::*;

const TWO_READERS: &str = r#"use samples from "local/meter"
component Meter:
  state sensor = "left"
  state counted = true
  resource page = samples(sensor=sensor) as shape number else empty()
  resource all = samples(sensor="left") when counted as shape number else empty()
  resource detail = samples(sensor="jay") when current(page) && current(all) && page == all as shape number else empty()
  action search(value: string):
    sensor = value
  action count(on: bool):
    counted = on
  action again:
    refresh page
  view:
    column:
      text `${page} ${failed(page) ? "failed" : current(page) ? "current" : "waiting"}` testId="page"
      text `${all} ${failed(all) ? "failed" : current(all) ? "current" : "waiting"}` testId="all"
      text detail testId="detail"
      button "Right" press=search("right") testId="right"
      button "Left" press=search("left") testId="left"
      button "Hide" press=count(false) testId="hide"
      button "Show" press=count(true) testId="show"
      button "Again" press=again testId="again"
"#;

/// The messages of the only test in `script`.
fn refusals(app: &Path, script: &str) -> Vec<String> {
    std::fs::write(app.join("app.test.contract"), script).unwrap();
    let out = exact_test(app, "app.test.contract");
    failures(&out).remove(0).1
}

#[test]
fn a_call_answer_for_a_stream_shows_the_resource_and_the_initial_event() {
    let dir = meter(TWO_READERS);
    let script = "test \"Initial\":\n  answer call \"samples\" with 42\n";
    std::fs::write(dir.0.join("app.test.contract"), script).unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    let found = format!("{:?}", out.findings);
    assert!(
        found.contains(r#"answer events \"page\" with [at 0 42]"#),
        "{found}"
    );
}

#[test]
fn one_answer_reaches_a_list_and_its_count_in_one_turn() {
    let dir = meter(TWO_READERS);
    let mut script = String::new();
    // The events can name either reader. A reader that saw 3 while the other still had 2 would
    // close and open the detail again, which starts one more call.
    for name in ["page", "all"] {
        script.push_str(&format!(
            r#"test "Answer {name}":
  answer events "{name}" with [at 0 2, at 10 3]
  answer events "detail" with [at 0 7]
  expect text "page" == "2 current"
  expect text "all" == "2 current"
  expect sent samples times == 2
  clock +10
  expect text "page" == "3 current"
  expect text "all" == "3 current"
  expect text "detail" == "7"
  expect sent samples times == 2
  expect no failures
"#
        ));
    }
    script.push_str(
        r#"test "A search leaves the count its call and takes the latest value on its return":
  answer events "all" with [at 0 2, at 10 3, at 20 4]
  clock +10
  answer events "page" with [at 0 1]
  tap "right"
  expect text "page" == "1 current"
  expect text "all" == "3 current"
  expect sent samples times == 3
  tap "left"
  expect text "page" == "3 current"
  expect sent samples times == 4
  clock +10
  expect text "page" == "4 current"
  expect text "all" == "4 current"
  expect sent samples times == 4
test "The last reader ends the call":
  answer events "all" with [at 0 2, at 10 3]
  tap "hide"
  tap "show"
  expect text "all" == "2 current"
  tap "right"
  clock +10
  expect text "all" == "3 current"
  tap "hide"
  tap "show"
  expect text "all" == "2 current"
test "An error reaches both":
  answer events "all" with [at 0 2] error at 5
  clock +5
  expect text "page" == "2 failed"
  expect text "all" == "2 failed"
  expect no failures
test "A refresh restarts the call for both":
  answer events "page" with [at 0 2, at 10 3]
  clock +10
  answer events "page" with [at 0 5]
  tap "again"
  expect text "page" == "5 current"
  expect text "all" == "5 current"
test "Equal events for both":
  answer events "page" with [at 0 2]
  answer events "all" with [at 0 2]
  expect text "all" == "2 current"
"#,
    );
    run(&dir.0, &script, "7 tests, 0 failed");
}

#[test]
fn different_events_for_one_call_name_both_resources() {
    let dir = meter(TWO_READERS);
    let both = r#"test "Both at once":
  answer events "page" with [at 0 2]
  answer events "all" with [at 0 3]
  expect text "page" == "2 current"
"#;
    let joined = r#"test "One joins later":
  answer events "page" with [at 0 2]
  tap "hide"
  answer events "all" with [at 0 3]
  tap "show"
"#;
    for script in [both, joined] {
        let why = refusals(&dir.0, script);
        assert!(
            why.iter().any(
                |why| why.contains(r#""page" and "all" read one call of `samples`"#)
                    && why.contains("Keep one `answer events` of the two")
            ),
            "{why:?}"
        );
    }
}

#[test]
fn a_bad_value_fails_every_reader_of_the_call() {
    let dir = meter(TWO_READERS);
    let why = refusals(
        &dir.0,
        r#"test "A bad value":
  answer events "page" with [at 0 2, at 1 false]
  clock +1
  expect text "page" == "2 failed"
  expect text "all" == "2 failed"
  expect no failures
"#,
    );
    assert_eq!(why.len(), 2, "{why:?}");
    for (why, name) in why.iter().zip(["page", "all"]) {
        assert!(why.contains(&format!("resource {name} failed")), "{why}");
    }
}

#[test]
fn a_reader_that_cannot_take_a_value_fails_alone() {
    // A derive that is not finite refuses the value it comes from.
    let dir = meter(
        r#"use samples from "local/meter"
component Meter:
  state counted = true
  resource page = samples(sensor="left") as shape number else empty()
  resource all = samples(sensor="left") when counted as shape number else empty()
  derive next = current(all) ? 1 / all : 1
  action count(on: bool):
    counted = on
  view:
    column:
      text `${page} ${failed(page)}` testId="page"
      text `${all} ${failed(all)}` testId="all"
      text next
      button "Hide" press=count(false) testId="hide"
      button "Show" press=count(true) testId="show"
"#,
    );
    let steps = r#"test "Zero":
  answer events "page" with [at 0 2, at 1 0, at 2 4]
  clock +1
  expect text "page" == "0 false"
  expect text "all" == "2 true"
  clock +1
  expect text "page" == "4 false"
  expect text "all" == "2 true"
  tap "hide"
  tap "show"
  expect text "all" == "4 false"
  expect sent samples times == 1
"#;
    run(&dir.0, steps, "1 tests, 0 failed");
    let why = refusals(&dir.0, &format!("{steps}  expect no failures\n"));
    assert!(why.len() == 1 && why[0].contains("all"), "{why:?}");
}

#[test]
fn one_answer_written_for_a_reader_that_joins_later_reaches_both() {
    let dir = meter(TWO_READERS);
    let mut script = String::new();
    // The first reader opened the call before the test wrote its only answer.
    for (first, second, leave, join) in [
        ("page", "all", "hide", "show"),
        ("all", "page", "right", "left"),
    ] {
        script.push_str(&format!(
            r#"test "Answer {second}":
  expect text "{first}" == "0 waiting"
  tap "{leave}"
  answer events "{second}" with [at 0 3, at 10 4]
  tap "{join}"
  expect text "page" == "3 current"
  expect text "all" == "3 current"
  clock +10
  expect text "page" == "4 current"
  expect text "all" == "4 current"
"#
        ));
    }
    run(&dir.0, &script, "2 tests, 0 failed");
}

#[test]
fn a_value_that_every_reader_refuses_is_a_failure_as_for_one_reader() {
    let app = |second: &str, shown: &str| {
        meter(&format!(
            r#"use samples from "local/meter"
component Meter:
  resource page = samples(sensor="left") as shape number else empty()
{second}  derive next = current(page) ? 1 / page : 1
  view:
    column:
      text `${{page}} ${{failed(page)}}` testId="page"
      text next
{shown}"#
        ))
    };
    let script = r#"test "Zero":
  answer events "page" with [at 0 2, at 1 0]
  clock +1
  expect text "page" == "2 true"
  expect no failures
"#;
    let all = r#"  resource all = samples(sensor="left") as shape number else empty()
  derive beside = current(all) ? 1 / all : 1
"#;
    for (second, shown) in [("", ""), (all, "      text beside\n")] {
        let why = refusals(&app(second, shown).0, script);
        assert!(
            why.len() == 1 && why[0].contains("commit refused"),
            "{why:?}"
        );
    }
}

#[test]
fn a_reader_that_joins_does_not_count_as_a_start() {
    let dir = meter(TWO_READERS);
    // Each round starts the detail again and joins the shared call. Together they pass the limit
    // of 1000 starts at one time.
    let rounds = "  tap \"hide\"\n  tap \"show\"\n".repeat(501);
    let script = format!(
        r#"test "Joins":
  answer events "page" with [at 0 2]
  answer events "detail" with [at 0 7]
{rounds}  expect text "all" == "2 current"
  expect sent samples times == 503
"#
    );
    run(&dir.0, &script, "1 tests, 0 failed");
}

#[test]
fn a_value_that_closes_and_opens_the_gate_of_a_reader_keeps_the_call() {
    let dir = meter(
        r#"use samples from "local/meter"
component Meter:
  resource page = samples(sensor="left") when all != 3 || pending(detail) as shape number else empty()
  resource all = samples(sensor="left") as shape number else empty()
  resource detail = samples(sensor=all == 3 ? "jay" : "wren") as shape number else empty()
  view:
    column:
      text page testId="page"
      text all testId="all"
      text detail
"#,
    );
    let script = r#"test "Closes and opens":
  answer events "all" with [at 0 2, at 10 3, at 20 4]
  answer events "detail" with [at 5 7]
  clock +10
  expect text "page" == "3"
  expect text "all" == "3"
  expect sent samples times == 3
  clock +5
  expect text "page" == "0"
  clock +5
  expect text "page" == "4"
  expect text "all" == "4"
  expect sent samples times == 4
"#;
    run(&dir.0, script, "1 tests, 0 failed");
}
