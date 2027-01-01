//! What a test waits for and measures: the steps of its clock and `perf` blocks.

use contract_syntax::Step;

#[test]
fn epoch_now_is_the_machines_clock_read_by_the_driver_at_launch() {
    // A test against a live backend opts into the machine's clock; the
    // driver reads it once at launch, so the word travels as written.
    let src = "epoch now\n\ntest \"a\"\n  tap \"x\"\n\ntest \"b\"\n  epoch now\n  tap \"y\"\n";
    let tests = contract::tests(src).unwrap();
    assert!(matches!(&tests[0].steps[0], Step::Epoch { value, .. } if value == "now"));
    let json = contract::tests_json(&tests);
    assert!(
        json.starts_with(
            "[{\"name\":\"a\",\"steps\":[{\"op\":\"epoch\",\"value\":\"now\",\"line\":1},"
        ),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"name\":\"b\",\"steps\":[{\"op\":\"epoch\",\"value\":\"now\",\"line\":7},"
        ),
        "{json}"
    );
}

#[test]
fn a_test_waits_for_the_apps_data_unless_it_says_before_data() {
    // habits, pomodoro, kanban: every test's first step waits for the app's
    // data, as `clock data` does; `before data` does not wait, and
    // `clock data` lands what a step started without moving the clock.
    let src = "before data\n\ntest \"a\"\n  expect text \"x\" == \"Opening…\"\n  clock data\n\ntest \"b\"\n  before data\n  size 420x900\n  tap \"y\"\n";
    let tests = contract::tests(src).unwrap();
    assert!(matches!(&tests[0].steps[0], Step::BeforeData { .. }));
    assert!(matches!(&tests[0].steps[2], Step::Clock { arg, .. } if arg == "data"));
    let json = contract::tests_json(&tests);
    assert!(
        json.starts_with("[{\"name\":\"a\",\"steps\":[{\"op\":\"before-data\",\"line\":1},"),
        "{json}"
    );
    assert!(
        json.contains("{\"op\":\"clock\",\"arg\":\"data\",\"line\":5}"),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"name\":\"b\",\"steps\":[{\"op\":\"before-data\",\"line\":8},{\"op\":\"size\""
        ),
        "{json}"
    );
    for (src, line) in [
        ("test \"t\"\n  tap \"a\"\n  before data\n", 3),
        ("test \"t\"\n  before \"a\"\n", 2),
        ("before data\nbefore data\n", 2),
    ] {
        let e = contract::tests(src).unwrap_err();
        assert_eq!(e.span.line, line, "{src}: {e}");
    }
}

/// `clock held [<resource>…]` (LLP 1016.000 D9): the driver's `clock held`, real time with the clock frozen until each
/// held request, or each named, has had a reply; the line's names are its targets, the next line's step its own.
#[test]
fn clock_held_names_its_targets_up_to_the_line_end_and_a_bound_last() {
    let src = "test \"push\"\n  clock held\n  clock held changes uses\n  clock held changes 30s\n  clock held 500ms\n  tap \"go\"\n";
    let tests = contract::tests(src).unwrap();
    let steps = &tests[0].steps;
    assert!(matches!(&steps[0], Step::Clock { arg, .. } if arg == "held"));
    assert!(matches!(&steps[1], Step::Clock { arg, .. } if arg == "held changes uses"));
    // A bound last, as the driver takes it.
    assert!(
        matches!(&steps[2], Step::Clock { arg, .. } if arg == "held changes 30s"),
        "{:?}",
        steps[2]
    );
    assert!(
        matches!(&steps[3], Step::Clock { arg, .. } if arg == "held 500ms"),
        "{:?}",
        steps[3]
    );
    assert!(matches!(&steps[4], Step::Tap { target, .. } if target == "go"));
    // A number with no unit is no bound.
    assert!(contract::tests("test \"push\"\n  clock held changes 30\n").is_err());
}

/// `clock until state <path> == <literal> within <ms>`: the driver's words,
/// the path's fields and indexes joined by `.`, the literal as JSON text, the bound whole milliseconds; and through the
/// JSON the driver reads.
#[test]
fn clock_until_state_takes_a_path_a_json_literal_and_a_bound() {
    let src = "test \"socket\"\n  clock until state gateway.state == \"ready\" within 2000\n  clock until state rows.0.n == -3 within 500\n  clock until state ok == true within 1\n  clock until state picked == null within 10\n  clock until state say == \"a \\\"b\\\"\" within 10\n  tap \"go\"\n";
    let tests = contract::tests(src).unwrap();
    let args: Vec<_> = tests[0].steps[..5]
        .iter()
        .map(|s| match s {
            Step::Clock { arg, .. } => arg.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        args,
        [
            "until state gateway.state == \"ready\" within 2000",
            "until state rows.0.n == -3 within 500",
            "until state ok == true within 1",
            "until state picked == null within 10",
            "until state say == \"a \\\"b\\\"\" within 10",
        ]
    );
    assert!(matches!(&tests[0].steps[5], Step::Tap { target, .. } if target == "go"));
    assert!(contract::tests_json(&tests)
        .contains(r#""op":"clock","arg":"until state gateway.state == \"ready\" within 2000""#));
    let huge = format!("clock until state g == -1{} within 10", "0".repeat(400));
    let positive = huge.replace("-1", "1");
    for (bad, says) in [
        ("clock until gateway.state == 1 within 10", "takes `state"),
        ("clock until state g == 1", "expected `within <ms>`"),
        ("clock until state g == 1 within 2.5", "whole milliseconds"),
        ("clock until state g == 1 within 0", "whole milliseconds"),
        (
            "clock until state g == {} within 10",
            "a string, a number, true, false or null",
        ),
        (
            "clock until state g == none within 10",
            "a string, a number, true, false or null",
        ),
        ("clock until state g within 10", "=="),
        (huge.as_str(), "too large for a number"),
        (positive.as_str(), "too large for a number"),
    ] {
        let e = contract::tests(&format!("test \"t\"\n  {bad}\n")).unwrap_err();
        assert!(format!("{e:?}").contains(says), "{bad}: {e:?}");
    }
}

// LLP 1146 D3 and D4: a measured block, its counts, and no unarranged failures.
#[test]
fn a_perf_block_and_its_counts_parse_to_the_drivers_steps() {
    let src = "test \"lists\"\n  tap \"channel-general\"\n  perf\n    request POST \"/control/inject\" {\"what\": \"typing\"}\n    clock data\n  expect perf query channelList <= 1\n  expect perf built \"member-row\" == 0\n  expect perf evaluated \"Rail\" == 3\n  expect no failures\n";
    let tests = contract::tests(src).unwrap();
    let steps = &tests[0].steps;
    assert!(matches!(&steps[1], Step::Perf { steps, .. } if steps.len() == 2));
    assert!(
        matches!(&steps[2], Step::ExpectPerf { subject, target, at_most: true, value: 1, .. } if subject == "query" && target == "channelList")
    );
    assert!(matches!(&steps[5], Step::ExpectNoFailures { .. }));
    let json = contract::tests_json(&tests);
    assert!(
        json.contains("{\"op\":\"perf\",\"steps\":[{\"op\":\"request\""),
        "{json}"
    );
    assert!(
        json.contains("{\"op\":\"clock\",\"arg\":\"data\",\"line\":5}],\"line\":3}"),
        "{json}"
    );
    assert!(json.contains("{\"op\":\"expect-perf\",\"subject\":\"built\",\"target\":\"member-row\",\"compare\":\"==\",\"value\":0,\"line\":7}"), "{json}");
    assert!(
        json.contains("{\"op\":\"expect-no-failures\",\"line\":9}"),
        "{json}"
    );
}

#[test]
fn a_perf_block_refuses_the_wall_clock_and_counts_need_a_block() {
    for clock in [
        "clock +100 real",
        "clock held",
        "clock held board 5s",
        "clock until state ready == true within 500",
    ] {
        let e = contract::tests(&format!("test \"t\"\n  perf\n    {clock}\n")).unwrap_err();
        assert!(e.message.contains("wall clock"), "{clock}: {e}");
        assert_eq!(e.span.line, 3, "{clock}: {e}");
    }
    let e = contract::tests("test \"t\"\n  expect perf query a == 1\n").unwrap_err();
    assert!(e.message.contains("`perf` block before it"), "{e}");
    let e = contract::tests("test \"t\"\n  perf\n    clock data\n  expect perf query a == 1.5\n")
        .unwrap_err();
    assert!(e.message.contains("whole count"), "{e}");
    let e = contract::tests("test \"t\"\n  perf\n    clock data\n  expect perf time a == 1\n")
        .unwrap_err();
    assert!(e.message.contains("counts `query"), "{e}");
}

#[test]
fn test_steps_keep_tool_arguments_results_and_inequality() {
    let tests = contract::tests(
        r#"test "rooms":
  call tool "join" with {"name":"Tea"} expect failure returns ["General"]
  expect state rooms != ["Tea"]
  clock until state rooms == ["General", "a within b"] within 50
"#,
    )
    .unwrap();
    let json: serde_json::Value = serde_json::from_str(&contract::tests_json(&tests)).unwrap();
    let steps = &json[0]["steps"];
    assert_eq!(
        steps[0],
        serde_json::json!({"op":"call-tool", "name":"join", "arguments":{"name":"Tea"}, "failed":true, "returns":["General"], "line":2})
    );
    assert_eq!(steps[1]["comparison"], "not-equal");
    assert_eq!(
        steps[2]["arg"],
        r#"until state rooms == ["General","a within b"] within 50"#
    );
    for bad in [
        r#"call tool "join" with []"#,
        r#"call tool "join" with {} expect refused"#,
        "clock until state rooms == [missing] within 10",
        "expect state rooms != missing",
    ] {
        assert!(
            contract::tests(&format!("test \"rooms\":\n  {bad}\n")).is_err(),
            "{bad}"
        );
    }
}
