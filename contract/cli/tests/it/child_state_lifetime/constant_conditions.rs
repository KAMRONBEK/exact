//! Conditions that are constant where a component is used.

use super::{boot, text};

/// A child whose state starts from its parent's answer is accepted only in an arm. A
/// condition that is constant there stays in the plan and owns that state. Another one in the
/// file is still replaced.
#[test]
fn a_constant_condition_stays_when_its_arm_is_refused_alone() {
    let source = |arm: &str| {
        format!(
            r#"type P = {{
  n: number,
}}
component App:
  view:
    column:
      Panel(kind="rows")
component Panel(kind: string):
  resource rows = wait() as shape P[]
  view:
    column:
      text(kind)
{arm}
      svg viewBox="0 0 24 24":
        if true:
          Dot()
component Dot:
  state ink = "red"
  view:
    circle r=8 fill=ink
component Child(start: number):
  state n = start
  view:
    text(n.toString())
component Badge:
  view:
    text("new")
"#
        )
    };
    // The checker leaves a component used eight times unexpanded.
    for badges in ["", &"      Badge()\n".repeat(8)] {
        let refused =
            contract::compile(&source(&format!("{badges}      Child(start=rows.length)")));
        assert_eq!(refused.unwrap_err().id, "type-state-reads-request");
        for condition in ["kind == \"rows\"", "true"] {
            let arm = format!("{badges}      if {condition}:\n        Child(start=rows.length)");
            let plan = contract::compile(&source(&arm)).unwrap();
            let in_arm = plan
                .slots
                .iter()
                .map(|s| (plan.str(s.name), s.owner.is_some()));
            assert_eq!(
                in_arm.collect::<Vec<_>>(),
                [("n#2", true), ("ink#3", false)],
                "{condition}"
            );
        }
    }
}

/// A condition that stays in the plan owns the state in its arms, so an arm that never shows
/// starts nothing. The checker leaves a component used eight times unexpanded, and the plan
/// then keeps every condition.
#[test]
fn an_arm_that_never_shows_starts_no_state() {
    for badges in [0, 8] {
        let badges = "      Badge()\n".repeat(badges);
        let runner = boot(&format!(
            r#"component App:
  state n = -1
  view:
    column:
      text(n.toString(), testId="n")
{badges}      if false:
        Child(count=n)
component Badge:
  view:
    text("new")
component Child(count: number):
  state rows = range(count)
  view:
    text(rows.length.toString())
"#
        ));
        assert_eq!(text(&runner, "n"), "-1");
    }
}

/// The checker leaves a component used eight times unexpanded. An arm that never shows
/// is checked there too.
#[test]
fn an_arm_that_never_shows_is_checked_however_often_its_component_is_used() {
    for uses in [1, 2, 8] {
        for (width, accepted) in [("5", true), ("-5", false)] {
            let calls = "      Card(name=\"a\")\n".repeat(uses);
            let source = format!(
                "component App:\n  view:\n    column:\n{calls}component Card(name: string):\n  view:\n    column:\n      text(name)\n      if false:\n        column width={width}\n"
            );
            assert_eq!(contract::compile(&source).is_ok(), accepted, "{uses} uses");
        }
    }
}

/// Even a link no caller shows must have a string destination.
#[test]
fn a_settled_control_checks_the_other_controls_destination() {
    let source = r#"component App:
  view:
    column:
      Control(linked=false):
        text "Choose"
component Control(linked: bool):
  slot
  view:
    if linked:
      link href=42:
        children
    else:
      button:
        children
"#;
    let error = contract::compile(source).unwrap_err();
    assert_eq!(error.id, "lower-attr-type");
    assert_eq!(error.span.line, 10);
}

/// The differential check compares each node with the expansion in Lean.
#[test]
fn the_structural_oracle_sees_both_written_outlets() {
    let source = r#"component App:
  view:
    column:
      Frame(wide=true):
        text "label"
component Frame(wide: bool):
  slot
  view:
    if wide:
      row:
        children
    else:
      column:
        children
"#;
    let plain = contract::lean::lean_plain(source, "page").unwrap();
    assert!(plain.contains("(.when "), "{plain}");
    assert_eq!(plain.matches("\"label\"").count(), 2);
    let typed = contract::lean::lean(source, "page").unwrap();
    assert!(!typed.contains("(.when "), "{typed}");
    assert_eq!(typed.matches("\"label\"").count(), 1);
}

const EXCLUDED_BUTTON: &str = r#"component App:
  state n = 0
  action tap(e):
    n = e.detail
  view:
    column:
      Control(show=true, act=tap):
        text "Go"
component Control(show: bool, act: action):
  slot
  view:
    if show:
      link href="/help":
        children
    else:
      button press=act:
        children
"#;

#[test]
fn an_excluded_button_can_still_supply_an_actions_event_type() {
    contract::compile(EXCLUDED_BUTTON).unwrap();
}

#[test]
fn an_excluded_button_still_needs_a_row_for_a_list_action() {
    let source = EXCLUDED_BUTTON
        .replace("tap(e)", "tap(e: ListActionEvent)")
        .replace("e.detail", "e.keys.length")
        .replace("act: action", "act: action(ListActionEvent)");
    let error = contract::compile(&source).unwrap_err();
    assert_eq!(
        (error.id.as_str(), error.span.line),
        ("lower-handler-type", 16)
    );
}

#[test]
fn an_excluded_link_is_not_a_description_list_group() {
    let source = r#"component App:
  view:
    dl:
      Control(linked=false):
        dt:
          text "Term"
        dd:
          text "Description"
component Control(linked: bool):
  slot
  view:
    if linked:
      link href="/help":
        children
    else:
      view:
        children
"#;
    let error = contract::compile(source).unwrap_err();
    assert_eq!(
        (error.id.as_str(), error.span.line),
        ("lower-dl-content", 13)
    );
}

fn wrapped(view: &str, excluded: &str) -> String {
    format!(
        r#"component App:
  view:
{view}
component Control(linked: bool):
  slot
  view:
    if linked:
      {excluded}:
        children
    else:
      column:
        children
"#
    )
}

#[test]
fn an_excluded_link_must_pass_the_android_hint_check_inside_a_row() {
    let view = r#"    column:
      button "Info" interestfor="tip"
      column id="tip" popover="hint":
        row:
          Control(linked=false):
            text "Help""#;
    let source = wrapped(view, r#"link href="/help""#);
    let path = std::path::Path::new("app.contract");
    let report = contract::CompileSession::new().check_path_source_for_target(
        path,
        &source,
        Some("android"),
    );
    assert!(!report.ok);
    let error = &report.diagnostics[0].error;
    assert_eq!(
        (error.id.as_str(), error.span.line),
        ("lower-attr-value", 13)
    );
    assert!(error.message.contains("Android hints show text only"));
}

#[test]
fn a_grouped_header_checks_both_arms_of_a_settled_wrapper() {
    let view = r#"    list listStyle="inset-grouped":
      section:
        header:
          Control(linked=false):
            text "Help"
        row:
          text "One""#;
    let source = wrapped(view, r#"link href="/help""#);
    let error = contract::compile(&source).unwrap_err();
    assert_eq!(
        (error.id.as_str(), error.span.line),
        ("lower-grouped-list", 5)
    );
}

#[test]
fn an_excluded_wrappers_padding_must_fit_a_layout_length() {
    let view = r#"    column:
      Control(linked=false):
        text "Help""#;
    let source = wrapped(view, "column padding=1e40");
    let error = contract::compile(&source).unwrap_err();
    assert_eq!(
        (error.id.as_str(), error.span.line),
        ("lower-attr-value", 10)
    );
}
