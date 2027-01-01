use super::*;

#[test]
fn a_test_drags_and_opens_at_its_size() {
    // a drag, as the driver's `tap … drag`, and the
    // viewport a test's session opens at, as its `--size`.
    let src = "test \"board\"\n  size 1280x800\n  tap \"card\" drag 300 -60 hold 100\n  tap \"card\" drag -4.5 0 from 1 2 press 3 over 4 hold 5 release -1 2.5\n  tap \"row\" drag 0 -100 from 12 8 mouse over 300\n";
    let tests = contract::tests(src).unwrap();
    let t = &tests[0];
    assert!(
        matches!(&t.steps[0], Step::Size { width, height, .. } if *width == 1280.0 && *height == 800.0)
    );
    assert!(
        matches!(&t.steps[1], Step::Drag { dx, dy, hold: Some(h), press: None, .. } if *dx == 300.0 && *dy == -60.0 && *h == 100.0)
    );
    assert!(matches!(
        &t.steps[2],
        Step::Drag {
            dx: -4.5,
            release: Some((-1.0, 2.5)),
            ..
        }
    ));
    // Where in the node it starts, and the left button.
    assert!(
        matches!(&t.steps[3], Step::Drag { from: Some((x, y)), mouse: true, over: Some(o), .. } if *x == 12.0 && *y == 8.0 && *o == 300.0)
    );
    let json = contract::tests_json(&tests);
    assert!(
        json.contains("{\"op\":\"size\",\"width\":1280,\"height\":800,\"line\":2}"),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"op\":\"drag\",\"target\":\"card\",\"dx\":300,\"dy\":-60,\"hold\":100,\"line\":3}"
        ),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"op\":\"drag\",\"target\":\"row\",\"dx\":0,\"dy\":-100,\"from\":[12,8],\"mouse\":true,\"over\":300,\"line\":5}"
        ),
        "{json}"
    );
    assert!(json.contains(r#""release":[-1,2.5]"#), "{json}");
    for drag in [
        "1 2 release 3 4 hold 10",
        "1 2 release 3 4 release 5 6",
        "1 2 mouse release 3 4",
        "1 2 into keyboard release 3 4",
        "to \"b\" release 3 4",
        "1 2 then 3 4 release 5 6",
        "1 2 release 3",
    ] {
        let source = format!("test \"t\"\n  tap \"a\" drag {drag}\n");
        assert!(contract::tests(&source).is_err(), "{drag}");
    }
    // The session opens at its size: a later `size` is refused, as is an
    // option given twice, or a size not written as the driver's flag is.
    let e = contract::tests("test \"t\"\n  tap \"a\"\n  size 800x600\n").unwrap_err();
    assert_eq!((e.id.as_str(), e.span.line), ("syntax-expected-step", 3));
    let e = contract::tests("test \"t\"\n  tap \"a\" drag 1 2 over 10 over 20\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  tap \"a\" drag 1 2 mouse mouse\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  size 800 600\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
}

#[test]
fn a_test_pinches_holds_a_key_and_indexes_state() {
    // Pinch, a key held on the virtual clock, a drag that holds,
    // `during`, a list index and a negative number.
    let src = "test \"play\"\n  tap \"chart\" pinch 2\n  tap \"map\" pinch 1.5 at 4 -2\n  type \"board\" key \"KeyW\" down\n  type \"board\" key \"KeyW\" up\n  type \"board\" key \"Space\" for 40\n  tap \"card\" drag 10 0 hold 100 during \"clock +500\"\n  expect state items.0 == -3\n  expect state song.patterns.0.rows.0 == 3\n";
    let tests = contract::tests(src).unwrap();
    let t = &tests[0];
    assert!(matches!(
        &t.steps[0],
        Step::Tap { form: TapForm::Pinch { scale, at: None }, .. } if *scale == 2.0
    ));
    assert!(matches!(
        &t.steps[1],
        Step::Tap { form: TapForm::Pinch { scale, at: Some((x, y)) }, .. } if *scale == 1.5 && *x == 4.0 && *y == -2.0
    ));
    assert!(matches!(
        &t.steps[2],
        Step::Key { key, phase: Some(p), duration: None, .. } if key == "KeyW" && p == "down"
    ));
    assert!(matches!(
        &t.steps[3],
        Step::Key { phase: Some(p), .. } if p == "up"
    ));
    assert!(matches!(
        &t.steps[4],
        Step::Key { key, phase: None, duration: Some(ms), .. } if key == "Space" && *ms == 40.0
    ));
    assert!(matches!(
        &t.steps[5],
        Step::Drag { hold: Some(h), during, .. } if *h == 100.0 && matches!(during.as_slice(), [contract_syntax::DuringOp::Read(s)] if s == "clock +500")
    ));
    assert!(matches!(
        &t.steps[6],
        Step::ExpectState { name, value: Expr::Number(n, _), .. } if name == "items.0" && *n == -3.0
    ));
    assert!(matches!(
        &t.steps[7],
        Step::ExpectState { name, .. } if name == "song.patterns.0.rows.0"
    ));
    let json = contract::tests_json(&tests);
    assert!(
        json.contains(
            "{\"op\":\"tap\",\"target\":\"chart\",\"form\":\"pinch\",\"scale\":2,\"line\":2}"
        ),
        "{json}"
    );
    assert!(
        json.contains("\"form\":\"pinch\",\"scale\":1.5,\"at\":[4,-2]"),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"op\":\"key\",\"target\":\"board\",\"key\":\"KeyW\",\"phase\":\"down\",\"line\":4}"
        ),
        "{json}"
    );
    assert!(
        json.contains(
            "{\"op\":\"key\",\"target\":\"board\",\"key\":\"Space\",\"for\":40,\"line\":6}"
        ),
        "{json}"
    );
    assert!(
        json.contains("\"hold\":100,\"during\":[\"clock +500\"]"),
        "{json}"
    );
    assert!(
        json.contains("{\"op\":\"expect-state\",\"name\":\"items.0\",\"comparison\":\"equal\",\"value\":-3,\"line\":8}"),
        "{json}"
    );
    // `pinch` is not a leftover word on the line (stocks: syntax-expected-newline).
    let e = contract::tests("test \"t\"\n  tap \"chart\" pinch\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  tap \"a\" drag 1 0 during \"clock +1\" hold 10\n")
        .unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  tap \"a\" drag 1 0 during \"tap b\"\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  type \"a\" key \"Space\" down for 10\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  expect state n == -1 + 2\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
}

#[test]
fn a_test_wheels_back_toward_the_start() {
    // Excord on macOS: a drag selects text there, so its scroll is the agent's wheel.
    let src =
        "test \"scroll\"\n  tap \"transcript\" wheel 0 -2500\n  tap \"strip\" wheel -4.5 30\n";
    let tests = contract::tests(src).unwrap();
    let t = &tests[0];
    assert!(matches!(
        &t.steps[0],
        Step::Tap { form: TapForm::Wheel { dx, dy }, .. } if *dx == 0.0 && *dy == -2500.0
    ));
    assert!(matches!(
        &t.steps[1],
        Step::Tap { form: TapForm::Wheel { dx, dy }, .. } if *dx == -4.5 && *dy == 30.0
    ));
    let json = contract::tests_json(&tests);
    assert!(
        json.contains(
            "{\"op\":\"tap\",\"target\":\"transcript\",\"form\":\"wheel\",\"wheel\":[0,-2500],\"line\":2}"
        ),
        "{json}"
    );
    assert!(
        json.contains("\"form\":\"wheel\",\"wheel\":[-4.5,30]"),
        "{json}"
    );
    // Both deltas are required, and nothing follows them.
    let e = contract::tests("test \"t\"\n  tap \"a\" wheel 0\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-step");
    let e = contract::tests("test \"t\"\n  tap \"a\" wheel 0 10 fling\n").unwrap_err();
    assert_eq!(e.id, "syntax-expected-newline");
}

#[test]
fn a_context_menu_step_takes_a_point_or_the_keyboard() {
    let src = "test \"menu\"\n  tap \"card\" contextmenu at 4 -2\n  tap \"card\" contextmenu keyboard expect refusal\n";
    let tests = contract::tests(src).unwrap();
    let json: serde_json::Value = serde_json::from_str(&contract::tests_json(&tests)).unwrap();
    assert_eq!(
        json[0]["steps"],
        serde_json::json!([
            {"op": "tap", "target": "card", "form": "contextmenu", "at": [4, -2], "line": 2},
            {"op": "tap", "target": "card", "form": "contextmenu", "keyboard": true, "expectRefusal": true, "line": 3},
        ])
    );
    for bad in ["at 4", "at", "keyboard at 4 2", "touch"] {
        let src = format!("test \"menu\"\n  tap \"card\" contextmenu {bad}\n");
        assert!(contract::tests(&src).is_err(), "{bad}");
    }
}
