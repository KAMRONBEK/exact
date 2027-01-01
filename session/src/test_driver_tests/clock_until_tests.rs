use super::*;

const TICKS: &str = r#"component App:
  state ready = true
  state ticks = 0
  task pulse mount:
    every(100, tick)
  action tick:
    ready = false
    ticks = ticks + 1
  view:
    text `tick ${ticks}`
"#;

#[test]
fn clock_until_checks_the_current_value_without_moving_time() {
    let outcome = run_fixture(
        TICKS,
        r#"test "already true"
  clock until state ready == true within 10000
  expect state ready == true
  clock +99
  clock until state ticks == 0 within 1
  clock +1
  clock until state ready == false within 100
  expect state ticks == 1
  clock +200
  clock until state ticks == 3 within 1
"#,
    );
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn a_state_wait_reads_the_settled_value_after_a_batch_of_ticks() {
    let outcome = run_fixture(
        TICKS,
        r#"test "both ticks have committed"
  clock +200
  clock until state ticks == 1 within 1
"#,
    );
    let rows = failures(&outcome);
    assert_eq!(rows[0].1.len(), 1, "{rows:?}");
    assert!(rows[0].1[0].ends_with("last seen: 2"), "{rows:?}");
}

#[test]
fn clock_until_reports_the_last_value_and_leaves_later_timers_pending() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), TICKS).unwrap();
    let mode = CompileMode::Authored;
    let script = r#"test "one millisecond short"
  clock +99
  clock until state ticks == 1 within 5
  clock +500
"#;
    let test = parse(&dir.0, script, mode).unwrap().remove(0);
    run(
        &dir.0,
        crate::built_carrier(),
        &test,
        mode,
        |client, result| {
            assert_eq!(
                messages(result.failures),
                ["clock until state ticks == 1 within 5: not within the bound; last seen: 0"]
            );
            let Answer::Progress(progress) = call(client, Op::Progress)? else {
                panic!("expected the clock reading");
            };
            assert_eq!(progress.now_ms, 99.);
            let at = client.checkpoint();
            let clock = |arg: &str| Step::Clock {
                arg: arg.into(),
                span: Default::default(),
            };
            run_step(client, &clock("until state ticks == 0 within 1"))?;
            assert_eq!(client.checkpoint(), at);
            for (arg, reason) in [
                ("until state ticks == 3 within 0", "whole milliseconds"),
                (
                    "until state missing == null within 1",
                    "no root observation",
                ),
                ("until state ticks == 2 within -1", "whole milliseconds"),
                ("until state ticks == 2 within NaN", "whole milliseconds"),
                ("until state ticks == 2 within inf", "whole milliseconds"),
                ("held items 1s", "held requests"),
                ("500", "cannot seek"),
            ] {
                let error = run_step(client, &clock(arg)).unwrap_err();
                assert!(error.contains(reason), "{arg}: {error}");
                assert_eq!(client.checkpoint(), at, "{arg}");
            }
            run_step(client, &clock("+1"))?;
            run_step(client, &clock("until state ticks == 1 within 1"))?;
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn clock_until_times_out_without_scheduled_work_and_keeps_literal_types_distinct() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        "component App:\n  state ready = true\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "idle"
  clock until state ready == true within 10000
  expect state ready == true
  clock until state ready == "true" within 5
"#,
    )
    .unwrap();
    let start = std::time::Instant::now();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(start.elapsed() >= std::time::Duration::from_millis(5));
    let ran = failures(&outcome);
    assert_eq!(ran.len(), 1, "{outcome:?}");
    assert_eq!(
        ran[0].1,
        [r#"clock until state ready == "true" within 5: not within the bound; last seen: true"#]
    );
}

#[test]
fn clock_until_reads_scalar_paths_and_quoted_text() {
    let outcome = run_fixture(
        r#"type Item = { title: string }
type Row = { score: number? }
source item(id: string) -> Item:
  url "https://cards.example/items/{id}"
component App:
  state id = "a"
  state rows = [Row(score=some(-1.5)), Row(score=none)]
  resource shown = item(id) as shape Item else empty(title="Loading")
  view:
    text shown.title
"#,
        r#"test "reply"
  answer fetch "https://cards.example/items/a" with 200 {"title":"A == B within \"quotes\""}
  clock until state rows.0.score == -1.5 within 1
  clock until state rows.1.score == null within 1
  clock until state shown.title == "A == B within \"quotes\"" within 100
  expect state id == "a"
"#,
    );
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

fn wait_for_path(initial: &str, next: &str, condition: &str, changed: bool) -> (f64, Vec<String>) {
    let dir = Dir::fresh().unwrap();
    let app = format!(
        r#"type Popover = {{ phase: string }}
type Item = {{ title: string }}
component App:
  state popover: Popover? = {initial}
  state items: Item[] = []
  action update:
    popover = {next}
    items = [Item(title="Ready")]
  view:
    button "Update" testId="update" press=update
"#
    );
    std::fs::write(dir.0.join("app.contract"), app).unwrap();
    let session = Dir::fresh().unwrap();
    let case = Case {
        faults: Faults::default(),
        kept: Default::default(),
        settings: None,
        clock: None,
        locale: None,
    };
    let Started::New(handle) = crate::start_chosen(
        &session.0,
        &dir.0,
        (
            Hosts::default(),
            None,
            Some((case, &[])),
            None,
            CompileMode::Authored,
        ),
        crate::built_carrier(),
        crate::app_calls,
    )
    .unwrap() else {
        panic!("expected a fresh session")
    };
    let client = Client::local(&handle);
    open(&client, "/", false).unwrap();
    let step = contract::tests(&format!("test \"wait\"\n  clock until state {condition}\n"))
        .unwrap()
        .remove(0)
        .steps
        .remove(0);
    // A second client can commit an update without advancing the app clock.
    let worker = changed.then(|| {
        let update = Client::local(&handle);
        std::thread::spawn(move || {
            let tap = contract::tests("test \"reply\"\n  tap \"update\"\n")
                .unwrap()
                .remove(0)
                .steps
                .remove(0);
            run_step(&update, &tap).unwrap();
        })
    });
    let errors = run_step(&client, &step).err().into_iter().collect();
    if let Some(worker) = worker {
        worker.join().unwrap();
    }
    let Answer::Progress(progress) = call(&client, Op::Progress).unwrap() else {
        panic!("expected the clock reading");
    };
    crate::close_client(&client).unwrap();
    handle.join();
    (progress.now_ms, errors)
}

const OPEN: &str = r#"some(Popover(phase="open"))"#;

#[test]
fn path_waits_for_an_optional_record_to_appear() {
    assert_eq!(
        wait_for_path("none", OPEN, r#"popover.phase == "open" within 1000"#, true),
        (0., vec![])
    );
}

#[test]
fn path_waits_for_a_present_record_to_become_none() {
    assert_eq!(
        wait_for_path(OPEN, "none", "popover == null within 1000", true),
        (0., vec![])
    );
}

#[test]
fn path_waits_for_a_list_item_to_appear() {
    assert_eq!(
        wait_for_path(
            "none",
            OPEN,
            r#"items.0.title == "Ready" within 1000"#,
            true
        ),
        (0., vec![])
    );
}

#[test]
fn path_absent_intermediates_do_not_equal_null() {
    for (path, reason) in [
        ("popover.phase", r#"cannot read "phase" through none"#),
        ("items.0.title", "index 0 outside list of length 0"),
    ] {
        let condition = format!("{path} == null within 10");
        let (ms, errors) = wait_for_path("none", "none", &condition, false);
        assert_eq!(ms, 0., "{path}: {errors:?}");
        assert_eq!(
            errors,
            [format!(
                "clock until state {path} == null within 10: not within the bound; last seen: {reason}"
            )]
        );
    }
}

#[test]
fn path_invalid_even_when_absent_fails_before_time_moves() {
    for (path, reason) in [
        ("popover.missing", "unknown field"),
        ("items.0.missing", "unknown field"),
        ("items.bad", "invalid list index"),
        ("items.length.more", "through a list's length"),
        ("popover.phase.more", "through a scalar"),
        ("items.0.title.more", "through a scalar"),
    ] {
        let condition = format!(r#"{path} == "open" within 100"#);
        let (ms, errors) = wait_for_path("none", OPEN, &condition, false);
        assert_eq!(ms, 0., "{path}: {errors:?}");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains(reason), "{path}: {errors:?}");
    }
}

#[test]
fn a_list_wait_compares_every_element_and_inequality_needs_a_value() {
    let out = run_fixture(
        "component App:\n  state rooms = [\"Tea\", \"Bread\"]\n  state title = \"Tea\"\n  view:\n    text title\n",
        r#"test "same list"
  expect state rooms != ["Tea", "Bread"]
test "same path"
  expect state rooms.0 != state title
test "absent"
  expect state rooms.2 != "Tea"
test "wait"
  clock until state rooms == ["Tea", "Toast"] within 1
test "different"
  expect state rooms.1 != state title
  expect state rooms != ["Tea", "Toast"]
"#,
    );
    assert_eq!(out.text, "5 tests, 4 failed", "{:?}", out.findings);
    let rows = failures(&out);
    for (i, why) in ["!=", "!=", "outside list", "index 1"].iter().enumerate() {
        assert!(rows[i].1[0].contains(why), "{rows:?}");
    }
}

#[test]
fn a_list_wait_reads_each_optional_as_its_json_value() {
    let out = run_fixture(
        r#"component App:
  state items = [some("a"), none]
  view:
    text "Items"
"#,
        r#"test "optionals":
  clock until state items.0 == "a" within 100
  clock until state items == ["a", null] within 100
test "none has no value":
  clock until state items == ["a", "b"] within 1
"#,
    );
    assert_eq!(out.text, "2 tests, 1 failed", "{:?}", out.findings);
    assert!(out.findings[0].message.contains("index 1"));
}
