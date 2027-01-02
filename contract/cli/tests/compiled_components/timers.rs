//! Each mount runs its own tasks on the root's clock. Unkeyed calls can
//! also run inline, giving both implementations the same clock trace.

use super::super::*;

/// Text of the views `ids` name, for clock tests.
fn texts<const N: usize>(r: &Runner<StubData>, ids: [&str; N]) -> [Option<String>; N] {
    ids.map(|id| {
        find_by_test_id(r, id)
            .and_then(|v| (r.kernel().node(v).unwrap().props.str(PropId::Text)).map(str::to_owned))
    })
}

/// A shared def's `every` and `after` tasks fire per instance at the times the inline
/// plan fires them: each instance's gate reads its own prop, so they arm at different
/// times. A def timer the engine never arms leaves the shared counts at 0.
#[test]
fn shared_def_timers_fire_per_instance_as_inline_does() {
    let src = r#"component App:
  state on = true
  action flip:
    on = !on
  view:
    column:
      button "flip" press=flip testId="flip"
      Blink(label="a", on=on)
      Blink(label="b", on=!on)
component Blink:
  props:
    label: string
    on: bool
  state n = 0
  state done = false
  action tick:
    n = n + 1
  action land:
    done = true
  task beat when on:
    every(100, tick)
  task once when on:
    after(250, land)
  view:
    text `${label} ${n} ${done}` testId=label
"#;
    let shared = contract::compile_at_tier(src, contract::ComponentTier::Frames).unwrap();
    assert_eq!(shared.component_defs.len(), 1, "Blink is shared");
    assert_eq!(shared.component_def_timers.len(), 1);
    let inline = contract::compile_inline(src).unwrap();
    let mut runs = [
        boot(shared.redecode().unwrap()).unwrap(),
        boot(inline).unwrap(),
    ];
    let mut seen = Vec::new();
    for (at, flip) in [
        (150., false),
        (260., true),
        (420., false),
        (700., true),
        (1000., false),
    ] {
        let mut pair = Vec::new();
        for r in runs.iter_mut() {
            r.advance(at).unwrap();
            if flip {
                let button = find_by_test_id(r, "flip").unwrap();
                r.dispatch(button, Event::Press).unwrap();
            }
            pair.push(texts(r, ["a", "b"]));
        }
        assert_eq!(pair[0], pair[1], "shared and inline differ at {at} ms");
        seen.push(pair.remove(0));
    }
    assert_eq!(
        seen[0],
        [Some("a 1 false".into()), Some("b 0 false".into())]
    );
    assert_eq!(seen[1][0].as_deref(), Some("a 2 true"));
}

/// Two instances of one shared def keep their own clocks: one started by a press fires
/// on its own beat while the other's `after` has already landed, as inline.
#[test]
fn shared_def_timers_keep_each_instance_on_its_own_clock() {
    let src = r#"component App:
  view:
    column:
      Blink(label="a")
      Blink(label="b")
component Blink:
  props:
    label: string
  state n = 0
  state running = false
  state done = false
  action start:
    running = true
  action tick:
    n = n + 1
  action land:
    done = true
  task beat when running:
    every(100, tick)
  task once when running:
    after(250, land)
  view:
    button appearance="none" press=start testId=`${label}-go`:
      text `${label} ${n} ${done}` testId=label
"#;
    let shared = contract::compile_at_tier(src, contract::ComponentTier::Frames).unwrap();
    assert_eq!(shared.component_defs.len(), 1);
    let inline = contract::compile_inline(src).unwrap();
    let mut runs = [
        boot(shared.redecode().unwrap()).unwrap(),
        boot(inline).unwrap(),
    ];
    let mut seen = Vec::new();
    for (at, press) in [(30., Some("a-go")), (160., Some("b-go")), (450., None)] {
        let mut pair = Vec::new();
        for r in runs.iter_mut() {
            r.advance(at).unwrap();
            if let Some(id) = press {
                let button = find_by_test_id(r, id).unwrap();
                r.dispatch(button, Event::Press).unwrap();
            }
            pair.push(texts(r, ["a", "b"]));
        }
        assert_eq!(pair[0], pair[1], "shared and inline differ at {at} ms");
        seen.push(pair.remove(0));
    }
    assert_eq!(seen[2], [Some("a 4 true".into()), Some("b 2 true".into())]);
}

/// Shared and inline runs of `src`, booted at 0 ms.
fn shared_and_inline(src: &str) -> [Runner<StubData>; 2] {
    let shared = contract::compile_at_tier(src, contract::ComponentTier::Frames).unwrap();
    assert_eq!(
        shared.component_def_timers.len(),
        1,
        "the def is shared with its tasks"
    );
    let inline = contract::compile_inline(src).unwrap();
    [
        boot(shared.redecode().unwrap()).unwrap(),
        boot(inline).unwrap(),
    ]
}

/// A late live wake runs each instance's `every` once and skips the beats it missed, as
/// the root's timers do. A separate per-instance schedule ran every missed beat.
#[test]
fn a_late_live_wake_fires_each_shared_instance_once_as_inline_does() {
    use exact_engine_api::{Deadlines, Engine};
    let src = r#"component App:
  view:
    column:
      Beat(label="a")
      Beat(label="b")
component Beat:
  props:
    label: string
  state n = 0
  action tick:
    n = n + 1
  task beat mount:
    every(100, tick)
  view:
    text `${label} ${n}` testId=label
"#;
    let mut seen = Vec::new();
    for mut r in shared_and_inline(src) {
        let now = std::rc::Rc::new(std::cell::Cell::new(0.));
        let clock = now.clone();
        r.engine.live_clock(Box::new(move || clock.get()));
        now.set(450.);
        let arm = r.engine.armed_deadline().expect("an armed wake");
        r.engine.post_deadline(arm, 450.);
        r.engine.run();
        r.advance(450.).unwrap();
        seen.push((texts(&r, ["a", "b"]), r.timer_due_ms()));
    }
    assert_eq!(
        seen[0], seen[1],
        "shared and inline differ after the wake at 450 ms"
    );
    assert_eq!(seen[1].0, [Some("a 1".into()), Some("b 1".into())]);
    assert_eq!(seen[1].1, Some(500.));
}

/// Changing an instance's key re-arms its `after` with the delay the turn reads, and a
/// delay the timer refuses refuses the turn and keeps the deadline, as inline.
#[test]
fn a_shared_instance_rekey_reads_its_delay_inside_the_turn_as_inline_does() {
    let src = r#"component App:
  view:
    column:
      Bell(label="a")
      Bell(label="b")
component Bell:
  props:
    label: string
  state key = 0
  state ms = 100
  state rings = 0
  action ring:
    rings = rings + 1
  action later:
    key = 1
    ms = 250
  action never:
    key = 2
    ms = 4294967296
  task t key=key:
    after(ms, ring)
  view:
    column:
      button "later" press=later testId=`${label}-later`
      button "never" press=never testId=`${label}-never`
      text `${label} ${key} ${rings}` testId=label
"#;
    let mut seen = Vec::new();
    for mut r in shared_and_inline(src) {
        let mut trace = Vec::new();
        for (at, press) in [(30., "a-later"), (60., "a-never")] {
            r.advance(at).unwrap();
            let button = find_by_test_id(&r, press).unwrap();
            let verdict = r.dispatch(button, Event::Press).is_ok();
            trace.push((verdict, r.timer_due_ms(), texts(&r, ["a", "b"])));
        }
        r.advance(300.).unwrap();
        trace.push((true, r.timer_due_ms(), texts(&r, ["a", "b"])));
        seen.push(trace);
    }
    assert_eq!(seen[0], seen[1], "shared and inline differ");
    assert_eq!(seen[1][0].1, Some(100.), "b's first deadline comes first");
    assert!(!seen[1][1].0, "a delay above the maximum refuses the turn");
    assert_eq!(
        seen[1][2].2[0].as_deref(),
        Some("a 1 1"),
        "a rang at 280 ms"
    );
}

#[test]
fn a_definition_cannot_split_its_timers_between_two_ranges() {
    let mut plan = contract::compile(
        r#"component App:
  view:
    column:
      Child()
      Child()
component Child:
  state n = 0
  action tick:
    n = n + 1
  task first mount:
    after(100, tick)
  task second mount:
    after(200, tick)
  view:
    text n.toString()
"#,
    )
    .unwrap();
    let rows = &mut plan.component_def_timers;
    assert_eq!(rows[0].timers.len, 2);
    rows[0].timers.len = 1;
    let mut second = rows[0].clone();
    second.timers.start += 1;
    rows.push(second);
    assert!(plan.validate().is_err());
}

#[test]
fn tasks_without_local_state_reach_the_callers_action() {
    let src = r#"component App:
  state total = 0
  action add:
    total = total + 1
  view:
    column:
      text total.toString()
      Alarm(callback=add)
      Alarm(callback=add)
component Alarm(callback: action()):
  action ring:
    callback()
  task retry mount:
    after(100, ring)
  view:
    text "waiting"
"#;
    let mut runner = boot(contract::compile(src).unwrap()).unwrap();
    runner.advance(100.).unwrap();
    assert_eq!(runner.slot("total"), Some(&Value::Number(2.)));
}

const KEYED_CARD: &str = include_str!("keyed_card.contract");

#[test]
fn a_keyed_card_restarts_on_replacement_and_keeps_its_deadline_on_edit_or_refusal() {
    let nested = KEYED_CARD.replace(
        "  state revealed",
        "  view:
    column:
      Hint(id=id, title=title)

component Hint(id: string, title: string):
  state revealed",
    );
    for source in [KEYED_CARD, &nested] {
        check_card_deadline(source);
    }
}

fn check_card_deadline(source: &str) {
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.root_timers(), 0);
    assert_eq!(plan.component_def_timers.len(), 1);
    let mut host = exact_core_link::dynamic(exact_core_plan::StyleColumn::Web);
    host.property_mask &= !exact_core_plan::TIMERS;
    assert!(!host.admit(&plan).unwrap().missing.is_empty());

    let mut r = boot(plan.redecode().unwrap()).unwrap();
    let press = |r: &mut Runner<StubData>, id| {
        let button = find_by_test_id(r, id).unwrap();
        r.dispatch(button, Event::Press)
    };
    let hint = |r: &Runner<StubData>| {
        let [text] = texts(r, ["hint"]);
        text.unwrap()
    };
    for at in [1000., 2000.] {
        r.advance(at).unwrap();
        press(&mut r, "switch").unwrap();
        assert_eq!(r.timer_due_ms(), Some(at + 3000.));
    }
    r.advance(3000.).unwrap();
    assert_eq!(hint(&r), "first Hidden");
    press(&mut r, "edit").unwrap();
    assert_eq!(hint(&r), "second Hidden");
    assert_eq!(r.timer_due_ms(), Some(5000.));
    r.advance(4000.).unwrap();
    assert!(press(&mut r, "invalid").is_err());
    assert_eq!(r.timer_due_ms(), Some(5000.));
    r.advance(4999.).unwrap();
    assert_eq!(hint(&r), "second Hidden");
    r.advance(5000.).unwrap();
    assert_eq!(hint(&r), "second A");
    press(&mut r, "switch").unwrap();
    assert_eq!(hint(&r), "second Hidden");
    assert_eq!(r.timer_due_ms(), Some(8000.));
}

#[test]
fn a_keyed_task_needs_one_supported_frame() {
    let rows = KEYED_CARD.replace(
        "      Card(",
        "      for row in [1, 2] key=row:\n        Card(",
    );
    let live = boot(contract::compile(&rows).unwrap()).unwrap();
    assert_eq!(live.timer_due_ms(), Some(3000.));
    let request = KEYED_CARD.replace(
        "  state revealed",
        "  resource items = items() as shape string[]\n  state revealed",
    );
    let plan = contract::compile(&request).unwrap();
    assert_eq!(plan.timers.len(), 2);
    assert_eq!(plan.resources.len(), 1);
}

/// A row runs a task in a component frame, which has no scheduling options.
#[test]
fn a_task_in_a_row_takes_no_scheduling_option() {
    let rows = KEYED_CARD.replace(
        "      Card(",
        "      for row in [1, 2] key=row:\n        Card(",
    );
    for (option, name) in [("wait=update", "wait="), ("tolerance=50", "tolerance=")] {
        let source = rows.replace("3000, reveal", &format!("3000, reveal, {option}"));
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "syntax-child-request-place");
        let remedy = format!("remove `{name}` from all tasks in `Card`");
        assert!(error.message.contains(&remedy), "{error}");
    }
}

/// The card declares no state, so the call expands and its arm mounts the task.
#[test]
fn a_keyed_task_runs_without_state() {
    let card = r#"component App:
  state id = 1
  state open = true
  state fired = ""
  action next:
    id = id + 1
  action toggle:
    open = !open
  action done(n: number):
    fired = `${fired}${n}`
  view:
    column:
      button "Next" press=next testId="next"
      button "Toggle" press=toggle testId="toggle"
      text fired testId="fired"
      if open:
        Card(id=id, done=done) key=id
component Card(id: number, done: action(number)):
  action end:
    done(id)
  task later mount:
    after(3000, end)
  view:
    text "card"
"#;
    let inner = "component Card(id: number, done: action(number)):\n  state shown = true\n  view:\n    column:\n      if shown:\n        Timer(id=id, done=done)\ncomponent Timer(";
    let nested = card.replace("component Card(", inner);
    let passed = card
        .replace("  action end:\n    done(id)\n", "")
        .replace("3000, end", "3000, done")
        .replace("done: action(number)", "done: action")
        .replace("done=done", "done=done(id)");
    for source in [card, &nested, &passed] {
        let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        assert_eq!((plan.root_timers(), plan.timers.len()), (0, 1));
        let mut r = boot(plan.redecode().unwrap()).unwrap();
        let press = |r: &mut Runner<StubData>, id| {
            let button = find_by_test_id(r, id).unwrap();
            r.dispatch(button, Event::Press).unwrap();
        };
        let fired = |r: &Runner<StubData>| texts(r, ["fired"])[0].clone().unwrap();
        r.advance(1000.).unwrap();
        press(&mut r, "next");
        assert_eq!(r.timer_due_ms(), Some(4000.));
        r.advance(3999.).unwrap();
        assert_eq!(fired(&r), "");
        r.advance(4000.).unwrap();
        assert_eq!(fired(&r), "2");
        assert_eq!(r.timer_due_ms(), None);
        r.advance(9000.).unwrap();
        assert_eq!(fired(&r), "2");
        // Closing the arm ends the task, and the same key then starts it afresh.
        press(&mut r, "next");
        press(&mut r, "toggle");
        assert_eq!(r.timer_due_ms(), None);
        r.advance(10000.).unwrap();
        press(&mut r, "toggle");
        assert_eq!(r.timer_due_ms(), Some(13000.));
    }
}

/// A host refuses an option that it does not run by the option's name. macOS runs `wait=update`.
#[test]
fn a_keyed_task_keeps_its_scheduling_options() {
    for (option, fields) in [
        ("wait=update", (2, 0, 0)),
        ("wait=idle, max=500", (4, 500, 0)),
        ("tolerance=50", (0, 0, 50)),
    ] {
        let source = KEYED_CARD.replace("3000, reveal", &format!("3000, reveal, {option}"));
        let plan = contract::compile(&source).unwrap();
        let timers = || {
            plan.timers
                .iter()
                .map(|t| (t.wait, t.max_ms, t.tolerance_ms))
        };
        assert!(timers().any(|found| found == fields), "{option}");
        assert_eq!(plan.root_timers(), 0);
        let live = boot(plan).unwrap();
        assert_eq!(live.timer_due_ms(), Some(3000.));
    }
}

#[test]
fn a_constant_delay_is_checked_at_the_keyed_childs_task() {
    let source = KEYED_CARD
        .replace("id == \"invalid\" ? 4294967296 : 1000", "100 + 200")
        .replace("check when id == \"invalid\"", "check when !revealed");
    let runner = boot(contract::compile(&source).unwrap()).unwrap();
    assert_eq!(runner.timer_due_ms(), Some(300.));
    let bad = source.replace("100 + 200", "100 - 100");
    let error = contract::compile(&bad).unwrap_err();
    assert_eq!(error.id, "lower-timer-interval");
    assert!(bad
        .lines()
        .nth(error.span.line as usize - 1)
        .unwrap()
        .contains("100 - 100"));
}

#[test]
fn an_inlined_delay_keeps_its_span_after_a_retained_call() {
    let source = r#"component App:
  view:
    column:
      First() key=1
      Later()
component First:
  state n = 0
  action act:
    n = 1
  task t mount:
    after(3000, act)
  view:
    text n.toString()
component Later:
  state n = 0
  action act:
    n = 1
  task t when n == 0:
    after(100 - 100, act)
  view:
    text n.toString()
"#;
    let shared = source.replace("First() key=1", "First()\n      First()");
    for src in [source, &shared] {
        let error = contract::compile(src).unwrap_err();
        assert_eq!(error.id, "lower-timer-interval");
        assert_eq!(
            src.lines().nth(error.span.line as usize - 1),
            Some("    after(100 - 100, act)")
        );
    }
}

#[test]
fn keyed_tasks_cannot_read_the_clock_at_commit() {
    let card = format!("fn clock() -> number = performanceNow()\n{KEYED_CARD}")
        .replace(
            "  action reveal:",
            "  derive now = clock()\n  action reveal:",
        )
        .replace("title=title", "title=performanceNow().toString()");
    contract::compile(&card).unwrap();
    for (gate, delay, id) in [
        (
            "when performanceNow() > 0",
            "3000",
            "analyze-task-gate-clock",
        ),
        ("key=now", "3000", "analyze-task-gate-clock"),
        ("key=id", "clock()", "analyze-task-delay-clock"),
        ("when title == \"first\"", "3000", "analyze-task-gate-clock"),
    ] {
        let source = card
            .replace("hint mount", &format!("hint {gate}"))
            .replace("3000, reveal", &format!("{delay}, reveal"));
        assert_eq!(
            contract::compile(&source).err().expect(gate).id,
            id,
            "{gate}"
        );
    }
}

const ROWS: &str = include_str!("row_timers.contract");

#[test]
fn row_deadlines_follow_mounts_through_reorder_and_removal() {
    for (added, edit, first, both) in [
        (300., "swap", "z", "za"),
        (300., "drop", "", "a"),
        (0., "swap", "za", "za"),
    ] {
        let plan = contract::compile(ROWS).unwrap();
        let mut r = boot(plan.redecode().unwrap()).unwrap();
        let press = |r: &mut Runner<StubData>, id| {
            let button = find_by_test_id(r, id).unwrap();
            r.dispatch(button, Event::Press).unwrap();
        };
        r.advance(added).unwrap();
        press(&mut r, "add");
        r.advance(500.).unwrap();
        press(&mut r, edit);
        let log = |r: &Runner<StubData>| texts(r, ["log"])[0].clone().unwrap();
        r.advance(599.).unwrap();
        assert_eq!(log(&r), "");
        r.advance(600.).unwrap();
        assert_eq!(log(&r), first);
        if added != 0. {
            assert_eq!(r.timer_due_ms(), Some(900.));
            assert_eq!(texts(&r, ["a"])[0].as_deref(), Some("-"));
        }
        r.advance(900.).unwrap();
        assert_eq!(log(&r), both);
        assert_eq!(texts(&r, ["a"])[0].as_deref(), Some("a"));
        assert_eq!(r.timer_due_ms(), None);
    }
}

const CHANGES: &str = include_str!("row_changes.contract");

/// A `change` task runs once when its row mounts and once for each new key, in mount order.
/// Moving a row does not run it, and a row that leaves in the same commit never does.
#[test]
fn a_change_task_runs_in_each_row_that_stays() {
    let mut r = boot(contract::compile(CHANGES).unwrap()).unwrap();
    let mut now = 0.;
    r.advance(now).unwrap();
    assert_eq!(
        texts(&r, ["log", "a", "b"]),
        ["ab", "stop", "-"].map(|s| Some(s.into()))
    );
    for (edit, log, b) in [
        ("swap", "ab", "-"),
        ("pick", "abab", "stop"),
        ("leave", "ababb", "-"),
    ] {
        let button = find_by_test_id(&r, edit).unwrap();
        r.dispatch(button, Event::Press).unwrap();
        now += 1.;
        r.advance(now).unwrap();
        assert_eq!(
            texts(&r, ["log", "b"]),
            [Some(log.into()), Some(b.into())],
            "{edit}"
        );
        assert_eq!(r.timer_due_ms(), None);
    }
}

/// Calls outside a row keep the order of the page, whichever component they use. A keyed call
/// in a fill that no receiver places does not count.
#[test]
fn change_tasks_outside_rows_run_in_the_order_of_the_calls() {
    let calls = r#"      Item(id="a", selected=selected, report=log)
      Last(selected=selected, report=log)
      Item(id="b", selected=selected, report=log)
      Empty():
        Item(id="c", selected=selected, report=log) key=selected
"#;
    let source = CHANGES.replace(
        "      for name in names key=name:\n        Item(id=name, selected=selected, report=log)\n",
        calls,
    ) + r#"
component Empty:
  slot
  view:
    text "empty"
component Last(selected: string, report: action(string)):
  action sync:
    report("z")
  task follow key=selected:
    change(sync)
  view:
    text "z"
"#;
    let plan = contract::compile(&source).unwrap();
    assert!(plan.component_def_timers.is_empty());
    let mut r = boot(plan).unwrap();
    r.advance(0.).unwrap();
    assert_eq!(texts(&r, ["log"])[0].as_deref(), Some("azb"));
}

/// The key of the call and the key of the task change apart: one mounts the child again, the
/// other runs its task.
#[test]
fn a_keyed_call_runs_its_change_task_for_each_mount_and_each_key() {
    let source = CHANGES.replace(
        "      for name in names key=name:\n        Item(id=name, selected=selected, report=log)\n",
        "      Item(id=names.join(\"\"), selected=selected, report=log) key=names.join(\"\")\n",
    );
    let mut r = boot(contract::compile(&source).unwrap()).unwrap();
    for (now, edit, log) in [
        (0., None, "ab"),
        (1., Some("pick"), "abab"),
        (2., Some("swap"), "ababba"),
        (3., Some("swap"), "ababba"),
    ] {
        if let Some(edit) = edit {
            let button = find_by_test_id(&r, edit).unwrap();
            r.dispatch(button, Event::Press).unwrap();
        }
        r.advance(now).unwrap();
        assert_eq!(texts(&r, ["log"])[0].as_deref(), Some(log), "{now}");
    }
}

/// A row's task that changes its own key would never settle. The compiler refuses it, as it
/// does for a child outside a row.
#[test]
fn a_change_task_in_a_row_cannot_change_its_own_key() {
    for (from, to) in [
        (
            "ran = ran + name",
            r#"selected = selected == name ? "-" : name"#,
        ),
        ("follow key=selected", "follow key=tabStop"),
    ] {
        let error = contract::compile(&CHANGES.replace(from, to)).unwrap_err();
        assert_eq!(error.id, "analyze-change-cycle", "{to}");
    }
}

#[test]
fn simultaneous_row_turns_present_once() {
    use exact_engine_api::{Deadlines, Engine, Verdict};
    let src = include_str!("bells.contract");
    let mut r = boot(contract::compile(src).unwrap()).unwrap();
    let engine = &mut r.engine;
    let before = engine.next_turn_index();
    let arm = engine.armed_deadline().unwrap();
    engine.post_deadline(arm, 100.);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.next_turn_index() - before, 200);
    let mut presentations = 0;
    while let Some(rev) = engine.take_revision().unwrap() {
        let h = rev.header;
        engine.acknowledge(exact_engine_api::Acknowledgement::new(
            h.session,
            h.revision,
            h.generation,
        ));
        presentations += 1;
    }
    assert_eq!(presentations, 1);
}

#[test]
fn row_timers_follow_the_order_of_calls_and_loops() {
    let source = ROWS.replace(
        "        Avatar(name=name, report=log)",
        "        Avatar(name=name, report=log)\n      Avatar(name=\"end\", report=log)",
    );
    let mut r = boot(contract::compile(&source).unwrap()).unwrap();
    r.advance(600.).unwrap();
    assert_eq!(texts(&r, ["log"])[0].as_deref(), Some("zend"));
}

#[test]
fn a_manual_route_stack_is_not_a_data_row() {
    for list in ["stack(nav)", "stack(nav).slice(0, 1)"] {
        let source = format!(
            "routes nav:\n  home \"/\"\n  detail \"/detail\"\n{}",
            include_str!("bells.contract")
        )
        .replace("id in range(200) key=id", &format!("e in {list} key=e.id"))
        .replace(
            "        Bell()",
            "        column navigationKey=`${e.id}`:\n          Bell()",
        );
        let refused = contract::compile(&source).unwrap_err();
        assert_eq!(refused.id, "syntax-child-request-place");
        assert!(refused.message.contains("with `inject`"), "{refused}");
    }
}

#[test]
fn a_virtualized_tab_panel_is_not_a_data_row() {
    let source = include_str!("bells.contract")
        .replace(
            "    column:",
            r#"    column navigationKey="none" navigationBack="back":
      list role="tabpanel" id="panel" virtualized=true height=144 estimated-item-height=48:"#,
        )
        .replace("      for id", "        for id")
        .replace("        Bell()", "          Bell()");
    assert_eq!(
        contract::compile(&source).unwrap_err().id,
        "syntax-child-request-place"
    );
}

#[test]
fn a_timed_row_does_not_change_other_lists() {
    let source = include_str!("bells.contract").replace(
        "        Bell()",
        r#"        Bell()
      list virtualized=true height=144 estimated-item-height=48:
        for i in range(20) key=i:
          column:
            Label()
            Label()
component Label:
  view:
    text "item""#,
    );
    let plan = contract::compile(&source).unwrap();
    assert!(plan
        .component_defs
        .iter()
        .all(|d| plan.str(d.name) != "Label"));
}

#[test]
fn a_timed_row_without_a_state_is_told_to_declare_one() {
    let stateful = r#"component App:
  state said = ""
  action note(id: string):
    said = `${said}${id}`
  view:
    column:
      text said
      for id in ["a", "b"] key=id:
        Alert(id=id, note=note)
component Alert(id: string, note: action(string)):
  state seen = 0
  task follow key=id:
    change(sync)
  action sync:
    note(id)
  view:
    text id
"#;
    contract::compile(stateful).unwrap();
    let refused = contract::compile(&stateful.replace("  state seen = 0\n", "")).unwrap_err();
    assert_eq!(refused.id, "syntax-child-request-place");
    let remedy = "declare a `state` in `Alert`";
    assert!(refused.message.contains(remedy), "{refused}");
}

#[test]
fn shared_gate_conjunct_stays_lazy_across_rekey_and_cancellation() {
    let src = r#"component App:
  state p1 = false
  state p2 = false
  state route = "details"
  state tab = "overview"
  state n = -1
  state k = 1
  state a_hits = 0
  state b_hits = 0
  action arm_a:
    p1 = true
    n = 2
  action cancel_a:
    p1 = false
    n = -1
  action rekey_a:
    k = k + 1
  action arm_b:
    p2 = true
    n = 2
  action on_a:
    a_hits = a_hits + 1
  action on_b:
    b_hits = b_hits + 1
  task t1 when p1 && (range(n).length > 0 && route == "details" || route == "edit" || route == "review" || route == "settings" || tab == "overview") key=k:
    after(100, on_a)
  task t2 when p2 && (range(n).length > 0 && route == "details" || route == "edit" || route == "review" || route == "settings" || tab == "overview") && b_hits == 0:
    after(200, on_b)
  view:
    column:
      button "ArmA" press=arm_a testId="arm-a"
      button "CancelA" press=cancel_a testId="cancel-a"
      button "RekeyA" press=rekey_a testId="rekey-a"
      button "ArmB" press=arm_b testId="arm-b"
      text `${a_hits}:${b_hits}` testId="out"
"#;
    let plan = contract::compile(src).unwrap();
    plan.validate().unwrap();
    // Swapping two alternatives keeps their byte lengths but prevents sharing.
    let separate = src.replacen(
        r#"route == "edit" || route == "review""#,
        r#"route == "review" || route == "edit""#,
        1,
    );
    let unshared = contract::compile(&separate).unwrap();
    assert!(plan.encode().len() < unshared.encode().len());
    assert!(plan
        .derives
        .iter()
        .any(|d| plan.str(d.name).starts_with("@gate:")));
    let mut r = boot(plan).unwrap();
    assert_eq!(r.timer_due_ms(), None);
    let click = |r: &mut Runner<StubData>, id: &str| {
        let node = find_by_test_id(r, id).unwrap();
        r.dispatch(node, Event::Press).unwrap();
    };
    click(&mut r, "arm-a");
    assert_eq!(r.timer_due_ms(), Some(100.));
    r.advance(50.).unwrap();
    click(&mut r, "rekey-a");
    assert_eq!(r.timer_due_ms(), Some(150.));
    r.advance(100.).unwrap();
    click(&mut r, "cancel-a");
    assert_eq!(r.timer_due_ms(), None);
    assert_eq!(texts(&r, ["out"])[0].as_deref(), Some("0:0"));
    click(&mut r, "arm-b");
    assert_eq!(r.timer_due_ms(), Some(300.));
    r.advance(300.).unwrap();
    assert_eq!(texts(&r, ["out"])[0].as_deref(), Some("0:1"));
}

#[test]
fn identical_timer_gates_already_share_one_body() {
    let plan = contract::compile(
        r#"component App:
  state on = false
  state n = 1
  action stop:
    on = false
  task first when on && (n == 1 || n == 2 || n == 3 || n == 4):
    after(100, stop)
  task second when on && (n == 1 || n == 2 || n == 3 || n == 4):
    after(200, stop)
  view:
    text "Timers"
"#,
    )
    .unwrap();
    assert!(!plan
        .derives
        .iter()
        .any(|d| plan.str(d.name).starts_with("@gate:")));
}

#[test]
fn framed_task_infers_and_delivers_action_prop_captures() {
    let keyed = r#"component App:
  state k = "first"
  view:
    Child(label=k)

component Child(label: string):
  state seen = ""
  action act:
    seen = label
  view:
    column:
      TimerArm(on=true, ms=50, fire=act) key=0
      text seen testId="out"

component TimerArm(on: bool, ms: number, fire: action):
  state frame = 0
  task arm when on:
    after(ms, go)
  action go:
    fire()
  view:
    view display="none"
"#;
    let mut r = boot(contract::compile(keyed).unwrap()).unwrap();
    assert_eq!(texts(&r, ["out"]), [Some("".into())]);
    r.advance(50.).unwrap();
    assert_eq!(texts(&r, ["out"]), [Some("first".into())]);

    let for_row = r#"component App:
  state names = ["a", "b"]
  state log = ""
  action record(item: string):
    log = log + item
  view:
    column:
      text log testId="log"
      for name in names key=name:
        Row(onDone=record(name))

component Row(onDone: action):
  state done = false
  task arm mount:
    after(50, go)
  action go:
    done = true
    onDone()
  view:
    text (done ? "ok" : "-")
"#;
    let mut r = boot(contract::compile(for_row).unwrap()).unwrap();
    assert_eq!(texts(&r, ["log"]), [Some("".into())]);
    r.advance(50.).unwrap();
    assert_eq!(texts(&r, ["log"]), [Some("ab".into())]);

    let incompatible = for_row.replace("record(name)", "record(1)");
    assert_eq!(
        contract::compile(&incompatible).unwrap_err().id,
        "type-argument"
    );
}

/// A `match` that holds a `select` is read again once its subject has a type. The task of a row
/// in it then types its callback, and the callback types the action it calls.
#[test]
fn framed_task_takes_a_capture_from_a_match_typed_late() {
    let src = r#"type Deck = { id: Id<Deck> }
component App:
  state deck = parseId<Deck>("a")
  state picked = none
  state kept = ""
  action init(id):
    picked = some(id)
  action choose(value):
    deck = value
  action keep(id: Id<Deck>):
    kept = formatId(id)
  view:
    column:
      text kept testId="kept"
      match picked:
        some(id):
          column:
            select value=id change=choose aria-label="Deck":
              option "A" value=parseId<Deck>("a")
            for row in ["one"] key=row:
              Row(onDone=keep(id))
      button "Go" press=init(parseId<Deck>("a")) testId="go"

component Row(onDone: action):
  state done = false
  task arm mount:
    after(50, go)
  action go:
    done = true
    onDone()
  view:
    text (done ? "ok" : "-")
"#;
    let untyped = src.replace("keep(id: Id<Deck>)", "keep(id)");
    for src in [src, &untyped] {
        let mut r = boot(contract::compile(src).unwrap()).unwrap();
        let go = find_by_test_id(&r, "go").unwrap();
        r.dispatch(go, Event::Press).unwrap();
        assert_eq!(texts(&r, ["kept"]), [Some("".into())]);
        r.advance(50.).unwrap();
        assert_eq!(texts(&r, ["kept"]), [Some("a".into())]);
    }
}

#[test]
fn only_the_replacement_key_delivers_its_captured_arguments() {
    let source = include_str!("keyed_callback.contract");
    let mut r = boot(contract::compile(source).unwrap()).unwrap();
    r.advance(60.).unwrap();
    let button = find_by_test_id(&r, "switch").unwrap();
    r.dispatch(button, Event::Press).unwrap();
    for (at, log) in [
        (159., ""),
        (160., "b! 0 - 0 - reset"),
        (400., "b! 0 - 0 - reset"),
    ] {
        r.advance(at).unwrap();
        assert_eq!(texts(&r, ["log"]), [Some(log.into())], "{at} ms");
    }
}
