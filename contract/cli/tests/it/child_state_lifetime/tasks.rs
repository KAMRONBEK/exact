//! The state, gates and schedule of a child's task.
use super::*;

#[test]
fn a_childs_task_and_resource_share_its_root_state() {
    let src = r#"type P = {
  n: number,
}
component App:
  view:
    column:
      if true:
        Clock()
component Clock:
  state n = 0
  resource rows = items() when n > 0 as shape P[]
  action tick:
    n = n + 1
  task refresh mount:
    every(1000, tick)
  view:
    text(rows.length.toString(), testId="size")
"#;
    let mut r = boot(src);
    assert_eq!(text(&r, "size"), "0");
    r.advance_timed(1_000.0);
    assert_eq!(text(&r, "size"), "2");

    let ordinary = src.replace("  task refresh mount:\n    every(1000, tick)\n", "");
    let err = contract::compile(&ordinary).unwrap_err();
    assert_eq!(err.id, "syntax-child-request-state", "{err}");
}

#[test]
fn a_childs_task_cannot_use_an_enclosing_arms_state() {
    let src = r#"component App:
  view:
    column:
      if true:
        Outer()
component Outer:
  state s = 10
  view:
    Clock(step=s)
component Clock(step: number):
  state n = 0
  action tick:
    n = n + 1
  task refresh mount:
    every(1000, tick)
  view:
    text(n.toString())
"#;
    for (from, to) in [
        ("n + 1", "n + step"),
        ("mount", "when step > 0"),
        ("mount", "key=step"),
        ("mount:\n    every(1000", "when true:\n    after(step"),
        ("state n = 0", "state n = step"),
    ] {
        let err = contract::compile(&src.replace(from, to)).err().expect(to);
        assert_eq!(err.id, "syntax-child-request-state", "{to}: {err}");
        assert!(err.message.contains("`s`"), "{to}: {err}");
    }
}

#[test]
fn a_childs_task_checks_reads_and_writes_through_action_props() {
    let src = r#"component App:
  view:
    column:
      if true:
        Outer()
component Outer:
  state count = 0
  action bump:
    count = 1
  view:
    column:
      text(count.toString(), testId="count")
      Clock(onTick=bump)
component Clock(onTick: action):
  action tick:
    onTick()
  task refresh mount:
    every(1000, tick)
  view:
    text("clock")
"#;
    for body in ["count = 1", "let old = count"] {
        let err = contract::compile(&src.replace("count = 1", body))
            .err()
            .expect("the timer cannot reach count in the outer arm");
        assert_eq!(err.id, "syntax-child-request-state", "{err}");
        for part in ["`count`", "Declare the task in the component", "`key=`"] {
            assert!(err.message.contains(part), "{part}: {err}");
        }
    }
    let valid = src
        .replace("if true:\n        Outer()", "Outer()")
        .replace("Clock(onTick=bump)", "if true:\n        Clock(onTick=bump)");
    let mut r = boot(&valid);
    r.advance_timed(1_000.0);
    assert_eq!(text(&r, "count"), "1");
}

#[test]
fn a_task_beside_an_arms_state_keeps_it_or_starts_over_with_a_key() {
    let src = r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      if open:
        Outer()
component Outer:
  state count = 0
  action bump:
    count = count + 1
  task refresh mount:
    every(1000, bump)
  view:
    text(count.toString(), testId="count")
"#;
    let keyed = src.replace("Outer()\n", "Outer() key=\"outer\"\n");
    for (src, reopened, later) in [(src, "2", "3"), (&keyed, "0", "1")] {
        let mut r = boot(src);
        r.advance_timed(2_000.0);
        assert_eq!(text(&r, "count"), "2");
        r.act("toggle", vec![]).unwrap();
        r.advance_timed(5_000.0);
        r.act("toggle", vec![]).unwrap();
        assert_eq!(text(&r, "count"), reopened);
        r.advance_timed(6_000.0);
        assert_eq!(text(&r, "count"), later);
    }
}

#[test]
fn a_childs_task_keeps_its_schedule_literals() {
    let source = r#"component App:
  view:
    Clock(idle=5)
component Clock(idle: number):
  state n = 0
  action tick:
    n = n + 1
  task refresh mount:
    after(500, tick, wait=idle)
  view:
    text(n.toString())
"#;
    // A root's inject defaults keep the same rules.
    let (_, clock) = source.split_once("component Clock(idle: number):").unwrap();
    let root = format!("component Clock:\n  inject:\n    idle: number = 5{clock}");
    for source in [source, &root] {
        contract::compile(source).unwrap();
        let replace = |schedule| source.replace("after(500, tick, wait=idle)", schedule);
        let error = contract::compile(&replace("after(500, tick, tolerance=idle)")).unwrap_err();
        assert_eq!(error.id, "lower-timer-wait", "{error}");
        for schedule in ["every(idle, tick)", "after(idle, tick)"] {
            contract::compile(&replace(schedule)).expect(schedule);
        }
    }
}

#[test]
fn a_childs_task_reads_the_gate_key_delay_and_live_props_of_its_use() {
    let mut r = boot(
        r#"component App:
  state amount = 3
  action tick:
    amount = 9
  view:
    Clock(step=amount)
component Clock(step: number):
  state delay = 100
  state n = 0
  action tick:
    n = n + step
  action restart:
    delay = delay + 100
  task refresh when n == 0 key=delay:
    after(delay, tick)
  view:
    text(n.toString(), testId="clock", press=restart, role="button")
"#,
    );
    r.advance_timed(50.0);
    press(&mut r, "clock").unwrap();
    r.act("tick", vec![]).unwrap();
    assert_eq!(r.timer_due_ms(), Some(250.0));
    r.advance_timed(250.0);
    assert_eq!(text(&r, "clock"), "9");
    press(&mut r, "clock").unwrap();
    assert_eq!(r.timer_due_ms(), None);
}

#[test]
fn a_fixed_tab_panel_defers_its_view_but_keeps_its_childs_work() {
    let src = r#"type P = { n: number }
routes nav:
  tab home "/"
  tab draft "/draft"
component App:
  action show(tab: string):
    nav = select(nav, tab)
  view:
    main navigationKey=nav.tab navigationBack="back":
      row role="tablist":
        button "Home" id="back" role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=show("home")
        button "Draft" testId="draft" role="tab" aria-controls="panel-draft" aria-selected=(nav.tab == "draft") press=show("draft")
      column role="tabpanel" id="panel-home":
        column navigationKey="home":
          text "Home"
      column role="tabpanel" id="panel-draft":
        Editor()
component Editor:
  state n = 0
  resource rows = items() when n > 0 as shape P[]
  mutation saved as shape P[]
  action save:
    send saved = wait()
  action tick:
    n = n + 1
  task refresh mount:
    every(1000, tick)
  view:
    column navigationKey="draft":
      button "Save" press=save testId="save"
      text `${n}|${rows.length}|${pending(saved)}` testId="editor"
"#;
    let mut r = boot(src);
    // Use the tab region link to check mounting, and the runner's
    // data source below to check reads and pending sends.
    let mut session = exact_core_plan::boot_selected(
        r.plan().redecode().unwrap(),
        1,
        Default::default(),
        "/",
        0.,
        exact_core_plan::Links {
            regions: Some(exact_core_plan::TAB_REGIONS),
            columns: Some(&exact_core_plan::TAB_COLUMNS),
            ..exact_core_link::dynamic(exact_core_plan::StyleColumn::Ios)
        },
    )
    .unwrap();
    assert!(session.target("save").is_none());
    let draft = session.target("draft").unwrap();
    session
        .dispatch(draft, exact_plan::EventKind::Press, None)
        .unwrap();
    assert!(session.target("save").is_some());

    r.advance_timed(1_000.0);
    r.act("show", vec![Value::str("draft")]).unwrap();
    assert_eq!(text(&r, "editor"), "1|2|false");
    press(&mut r, "save").unwrap();
    r.act("show", vec![Value::str("home")]).unwrap();
    r.advance_timed(2_000.0);
    r.act("show", vec![Value::str("draft")]).unwrap();
    assert_eq!(text(&r, "editor"), "2|2|true");

    // A resource alone also needs the state its gate reads at launch.
    let without_timer = src.replace("  task refresh mount:\n    every(1000, tick)\n", "");
    contract::compile(&without_timer).unwrap();
}

#[test]
fn a_timer_calls_a_bound_action_prop_in_a_visit_or_a_child_frame() {
    let page = r#"routes nav:
  home "/" Home
component App:
  view:
    main:
      outlet
component Home:
  state label = "start"
  action show(value: string):
    label = value
  view:
    Clock(tick=show("fired"), label=label)
component Clock(tick: action, label: string):
  state armed = true
  task bell when armed:
    after(100, tick)
  view:
    text label testId="label"
"#;
    for source in [
        page.to_string(),
        page.replace("    Clock(", "    column:\n      Clock("),
        page.replace(
            "  view:\n    Clock(tick=show(\"fired\"), label=label)",
            "  provide:\n    tick = show(\"fired\")\n  view:\n    Clock(label=label)",
        )
        .replace(
            "Clock(tick: action, label: string):",
            "Clock(label: string):\n  inject:\n    tick: action",
        ),
    ] {
        let mut r = boot(&source);
        assert_eq!(text(&r, "label"), "start");
        r.advance_timed(100.);
        assert_eq!(text(&r, "label"), "fired");
    }
    let invalid = page
        .replace("tick: action,", "tick: action(string),")
        .replace("show(\"fired\")", "show");
    assert_eq!(
        contract::compile(&invalid).unwrap_err().id,
        "type-action-signature"
    );
}
