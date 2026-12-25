use super::*;

#[test]
fn hostless_test_reads_and_types_date_and_time_inputs() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"com.example.sample","name":"Sample"},"host":{"ios":{}}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state day = "2026-12-06"
  state liveDay = "2026-12-06"
  state log = ""
  state meal = "12:30"
  action pick(value: string):
    day = value
  action edit(value: string):
    liveDay = value
    log = "input " + value
  action commit(value: string):
    log = log + " change " + value
  action pickMeal(value: string):
    meal = value
  view:
    column:
      input type="date" value=day min="2026-01-01" max="2026-12-31" change=pick aria-label="Day" testId="day"
      input type="date" value=liveDay input=edit change=commit aria-label="Live day" testId="live-day"
      input type="date" value=day disabled=true change=pick aria-label="Disabled day" testId="disabled-day"
      input type="date" value=day readonly=true change=pick aria-label="Readonly day" testId="readonly-day"
      input type="time" value=meal change=pickMeal aria-label="Meal" testId="meal"
      text log testId="log"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "Read the date":
  expect state day == "2026-12-06"
  expect text "day" == "2026-12-06"
  expect text "meal" == "12:30"

test "Change the date":
  type "day" "2026-12-07"
  expect state day == "2026-12-07"
  expect text "day" == "2026-12-07"
  type "day" ""
  expect state day == ""
  expect text "day" == ""
  type "live-day" "2026-12-08"
  expect state liveDay == "2026-12-08"
  expect text "live-day" == "2026-12-08"
  expect text "log" == "input 2026-12-08 change 2026-12-08"
  type "meal" "08:45"
  expect state meal == "08:45"
  expect text "meal" == "08:45"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(
        outcome.findings.is_empty(),
        "date and time hostless tests must pass: {:?}",
        outcome.findings
    );
    assert_eq!(outcome.text, "2 tests, 0 failed");

    // Invalid dates, out-of-range dates, disabled, and readonly date controls are refused.
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "invalid leap day":
  type "day" "2026-02-29"

test "past max":
  type "day" "2027-01-01"

test "disabled date":
  type "disabled-day" "2026-12-07"

test "readonly date":
  type "readonly-day" "2026-12-07"
"#,
    )
    .unwrap();
    let refused = exact_test(&dir.0, "app.test.contract");
    assert_eq!(refused.text, "4 tests, 4 failed", "{:?}", refused.findings);
    assert_eq!(refused.findings.len(), 4, "{:?}", refused.findings);
    for finding in &refused.findings {
        assert!(
            finding
                .message
                .contains("the Contract test's Type was refused"),
            "unexpected finding: {finding:?}"
        );
    }
}

#[test]
fn date_input_commit_survives_checkpoint_reopen_when_change_refuses() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state day = "2026-12-06"
  state n = 1
  state log = ""
  action edit(v: string):
    day = v
    n = 0.5
  action commit(parts: string, v: string):
    log = parts + v
  view:
    input type="date" value=day input=edit change=commit(range(n).join(",")) aria-label="Day" testId="day"
"#,
    )
    .unwrap();
    let test = parse(
        &dir.0,
        "test \"boot\":\n  expect state day == \"2026-12-06\"\n",
        CompileMode::Authored,
    )
    .unwrap()
    .remove(0);
    run(
        &dir.0,
        crate::built_carrier(),
        &test,
        CompileMode::Authored,
        |client, result| {
            assert!(
                result.assertions.is_empty() && result.failures.is_empty(),
                "{result:?}"
            );
            let before = client.checkpoint();
            let node = find(client, "day")?.expect("date node");
            assert!(matches!(
                call(
                    client,
                    Op::Input(Event::Text {
                        node,
                        text: "2026-12-07".into()
                    })
                )?,
                Answer::Verdict(Verdict::Accepted)
            ));
            let after = client.checkpoint();
            assert_ne!(after, before, "committed input must advance the checkpoint");
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert_eq!(client.checkpoint(), after);
            assert!(matches!(
                call(client, Op::TestValue("day".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s == "2026-12-07"
            ));
            assert!(matches!(
                call(client, Op::TestValue("n".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Number(v))) if (v - 0.5).abs() < 1e-9
            ));
            assert!(matches!(
                call(client, Op::TestValue("log".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s.is_empty()
            ));
            assert!(matches!(
                call(client, Op::Reopen(before.clone()))?,
                Answer::Url(_)
            ));
            assert!(matches!(
                call(client, Op::TestValue("day".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(ref s))) if s == "2026-12-06"
            ));
            Ok(())
        },
    )
    .unwrap();
}
