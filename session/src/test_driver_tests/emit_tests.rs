use super::*;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handwriting")
}

/// Run `steps` against the handwriting app after `edit` has changed its source.
fn drawn(edit: impl Fn(String) -> String, steps: &str) -> exact_op::Outcome {
    let dir = Dir::fresh().unwrap();
    std::fs::create_dir_all(dir.0.join("modules/handwriting")).unwrap();
    for file in ["app.json", "modules/handwriting/module.contract"] {
        std::fs::copy(fixture().join(file), dir.0.join(file)).unwrap();
    }
    let source = std::fs::read_to_string(fixture().join("app.contract")).unwrap();
    std::fs::write(dir.0.join("app.contract"), edit(source)).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        format!("test \"pad\"\n{steps}"),
    )
    .unwrap();
    exact_test(&dir.0, "app.test.contract")
}

#[track_caller]
fn fails(outcome: exact_op::Outcome, why: &str) {
    let found = format!("{:?}", outcome.findings);
    let messages = outcome.findings.iter().map(|d| &d.message);
    assert!(messages.clone().any(|m| m.contains(why)), "{why}: {found}");
}

#[track_caller]
fn passes(outcome: exact_op::Outcome) {
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

const LATE: &str = r#"  defer emit "pad" recognized with {"request": 1, "text": "A"} as first
  tap "b"
  tap "a"
  release emit first
  expect tree missing "answer"
"#;

#[test]
fn a_view_event_reaches_the_mount_that_sent_it() {
    let shipped = exact_test(&fixture(), "app.test.contract");
    assert_eq!(shipped.text, "2 tests, 0 failed", "{:?}", shipped.findings);

    // The steps catch an app that forgets to compare the request.
    let trusting =
        |source: String| source.replace("if result.request == request:", "if result.request > 0:");
    fails(drawn(trusting, LATE), "expected tree to omit \"answer\"");
    // The same steps drop the event if each letter mounts its own pad.
    let keyed = |source: String| {
        source.replace(
            "      if open:\n",
            "      for shown in [request] key=shown:\n",
        )
    };
    fails(drawn(keyed, LATE), "its mount is gone, disabled or inert");
    let refused = LATE.replace("release emit first", "release emit first expect refusal");
    passes(drawn(keyed, &refused));
    fails(
        drawn(|source| source, &refused),
        "expected the view event to be refused or dropped",
    );
}

#[test]
fn a_disabled_or_inert_view_drops_its_event() {
    for attr in ["disabled", "inert"] {
        let blocked = |source: String| {
            source.replace(
                "handwriting-pad(",
                &format!("handwriting-pad({attr}=true, "),
            )
        };
        fails(
            drawn(blocked, "  emit \"pad\" strokes with 2\n"),
            "disabled or inert",
        );
        let steps =
            "  emit \"pad\" strokes with 2 expect refusal\n  expect text \"count\" == \"0\"\n";
        passes(drawn(blocked, steps));
    }
}

#[test]
fn a_reload_drops_the_events_kept_before_it() {
    let reload = r#"  defer emit "pad" strokes with 2 as ink
  reload
  release emit ink expect refusal
  expect text "count" == "0"
"#;
    passes(drawn(|source| source, reload));
}

#[test]
fn a_test_with_an_event_the_app_cannot_take_never_runs() {
    let same = |source: String| source;
    for (step, why) in [
        (
            r#"emit "pad" recognised with 1"#,
            "2:3: the app binds no event `recognised` on \"pad\". It binds `recognized`, `strokes`.",
        ),
        // Declared by the module, but nothing in the app listens.
        (r#"emit "pad" cleared"#, "2:3: the app binds no event `cleared`"),
        (r#"emit "pat" strokes with 1"#, "2:3: no native view in the app has test ID \"pat\""),
        (r#"emit "count" strokes with 1"#, "2:3: no native view in the app"),
        (r#"emit "pad" strokes with "2""#, "2:3: `strokes` on \"pad\" cannot take \"2\""),
        (r#"emit "pad" strokes"#, "2:3: `strokes` on \"pad\" needs its payload"),
        (
            r#"defer emit "pad" recognized with {"request": 1} as first"#,
            "2:3: `recognized` on \"pad\" cannot take",
        ),
    ] {
        let outcome = drawn(same, &format!("  {step}\n"));
        assert!(outcome.result["tests"].is_null(), "{step}: {:?}", outcome.result);
        fails(outcome, why);
    }
    let silent = |source: String| {
        source
            .replace("cleared", "")
            .replace("strokes=ink, recognized=recognize, ", "")
    };
    fails(
        drawn(silent, "  emit \"pad\" strokes with 1\n"),
        "the app binds none of the events of \"pad\"",
    );
    let bare = |source: String| {
        source
            .replace(
                "  action toggle:",
                "  action wipe:\n    count = 0\n  action toggle:",
            )
            .replace("strokes=ink", "strokes=ink, cleared=wipe")
    };
    passes(drawn(
        bare,
        "  emit \"pad\" strokes with 2\n  emit \"pad\" cleared\n  expect text \"count\" == \"0\"\n",
    ));
    fails(
        drawn(bare, "  emit \"pad\" cleared with 1\n"),
        "takes no payload",
    );
}

#[test]
fn a_name_holds_one_event_until_its_release() {
    let ink = "  defer emit \"pad\" strokes with 2 as ink\n";
    let release = "  release emit ink\n";
    let twice = format!("{ink}{ink}");
    fails(drawn(|s| s, &twice), "`ink` already holds an event");
    fails(drawn(|s| s, release), "`ink` holds no event");
    let again = format!("{ink}{release}{release}");
    fails(drawn(|s| s, &again), "`ink` holds no event");
    passes(drawn(|s| s, &format!("{ink}{release}{ink}{release}")));
}

#[test]
fn a_test_id_from_a_component_or_a_row_selects_its_own_view() {
    let rows = |source: String| {
        source
            .replace(
                "      if open:\n",
                "      for name in [\"left\", \"right\"] key=name:\n",
            )
            .replace("testId=\"pad\"", "testId=`pad-${name}`")
    };
    passes(drawn(
        rows,
        "  emit \"pad-right\" strokes with 3\n  expect text \"count\" == \"3\"\n",
    ));
    // Only the running app knows that this row is absent.
    fails(
        drawn(rows, "  emit \"pad-middle\" strokes with 3\n"),
        "found no view \"pad-middle\"",
    );
    let closed = "  tap \"toggle\"\n  emit \"pad\" strokes with 3\n";
    fails(
        drawn(|source| source, closed),
        "the source has it; it is not on screen at this step",
    );
}
