use super::*;
use crate::lowering::tests::{MATH_BUTTON, TEXT_CALLS, TEXT_CALL_LABELS};
use exact_plan::strings::MAX_STRING;

#[test]
#[ignore = "Chrome compares floor, ceil, round, max and min labels with the runner across a press."]
fn standalone_action_updates_number_math_labels() {
    compare_in_browser(press(
        "number_math",
        MATH_BUTTON,
        &["price", "rounded", "bounds"],
    ));
}

#[test]
#[ignore = "Chrome compares toFixed, case, replaceAll and encodeURIComponent labels with the runner across a press."]
fn standalone_action_updates_text_call_labels() {
    compare_routes(TEXT_CALLS, &TEXT_CALL_LABELS);
}

#[test]
#[ignore = "Chrome compares the 64 MiB limit in an action and in a derive."]
fn standalone_action_checks_the_length_of_text_calls() {
    let scratch = tempfile::tempdir().unwrap();
    let action = r#"component App:
  state n = 0
  action run(v: string):
    n = v.replaceAll("a", "aa").length
  view:
    main:
      input input=run aria-label="Run" testId="run"
      text n.toString() testId="out"
"#;
    let derive = r#"component App:
  state word = ""
  derive loud = word.toUpperCase()
  action run(v: string):
    word = v
  view:
    main:
      input value=word input=run aria-label="Run" testId="run"
      text loud testId="out"
"#;
    // "aa" takes two bytes and the uppercase of "ŉ" three.
    let records = [
        ("fits", action, "a", MAX_STRING / 2, None),
        (
            "over",
            action,
            "a",
            MAX_STRING / 2 + 1,
            Some("StringTooLong"),
        ),
        (
            "derived",
            derive,
            "ŉ",
            MAX_STRING / 3 + 1,
            Some("StringTooLong"),
        ),
    ]
    .map(|(name, source, unit, length, refusal)| {
        let mut record = read_case(
            scratch.path(),
            Case {
                name,
                source,
                control: "run",
                event: Some(Event::Input(unit.repeat(length).into())),
                plan: None,
                browser_event: json!({"kind":"longEdit","length":length,"unit":unit}),
                reads: &["out"],
            },
        );
        assert_eq!(record["turnRefusal"]["reason"].as_str(), refusal, "{name}");
        // The development page keeps the larger script, which does not measure this derive.
        record["publications"].as_array_mut().unwrap().truncate(1);
        record
    });
    compare_records(scratch.path(), &records);
}

#[test]
#[ignore = "Chrome compares all three calendar units with the runner across the spring clock change."]
fn standalone_action_calendar_diff() {
    let scratch = tempfile::tempdir().unwrap();
    let (source, ids) = crate::expr_tests::days::calendar();
    let reads = ids.iter().map(String::as_str).collect::<Vec<_>>();
    let to = "2026-03-09";
    let case = Case {
        event: Some(Event::Input(to.into())),
        browser_event: json!({"kind":"edit", "value":to}),
        ..press("calendar", &source, &reads)
    };
    let record = read_case(scratch.path(), case);
    let mut input = json!({"zone":"America/New_York","records":[record]});
    drive_browser(scratch.path(), &input);

    // Local midnights straddle a 23-hour Sunday. The same edit must expose the lost hour.
    let html = &mut input["records"][0]["publications"][0]["html"];
    *html = json!(crate::events::replace_once(
        html.as_str().unwrap(),
        "(y-x)/86400000",
        "(new Date(b+'T00:00')-new Date(a+'T00:00'))/86400000"
    )
    .unwrap());
    let seeded = browser_command(scratch.path(), &input).output().unwrap();
    assert!(!seeded.status.success());
    let errors = String::from_utf8(seeded.stderr).unwrap();
    assert!(
        errors.lines().any(
            |line| line.starts_with("Unexpected: calendar release turn ")
                && line.ends_with(r#","2","1.9583333333333333"]"#)
        ),
        "{errors}"
    );
}

#[test]
#[ignore = "Chrome compares calendar shifts with the runner in New York and Tokyo."]
fn standalone_action_calendar_add() {
    let scratch = tempfile::tempdir().unwrap();
    let ids = [
        "leap", "week", "month", "year", "invalid", "fraction", "first", "last", "zero", "spring",
        "fall", "century", "span", "infinite",
    ];
    let case = press("shift", crate::expr_tests::days::CALENDAR_ADD, &ids);
    let record = read_case(scratch.path(), case);
    for zone in ["America/New_York", "Asia/Tokyo"] {
        let input = json!({"zone":zone,"records":[record]});
        drive_browser(scratch.path(), &input);
    }

    for (from, to, wrong) in [
        (
            "Math.min(day,d.getUTCDate())",
            "day",
            r#"["month","2027-02-28","2027-03-03"]"#,
        ),
        // On a 25-hour Sunday, 24 hours after local midnight is still Sunday.
        (
            "d.setUTCDate(day+n)",
            "const t=new Date(+new Date(key+'T00:00')+n*86400000);d.setTime(+t-t.getTimezoneOffset()*60000)",
            r#"["fall","2026-11-02","2026-11-01"]"#,
        ),
    ] {
        let mut input = json!({"zone":"America/New_York","records":[record]});
        let html = &mut input["records"][0]["publications"][0]["html"];
        *html = json!(crate::events::replace_once(html.as_str().unwrap(), from, to).unwrap());
        let seeded = browser_command(scratch.path(), &input).output().unwrap();
        let errors = String::from_utf8(seeded.stderr).unwrap();
        assert!(!seeded.status.success());
        let expected = format!("Unexpected: shift release turn {wrong}");
        assert!(errors.lines().any(|line| line == expected), "{errors}");
    }
}
