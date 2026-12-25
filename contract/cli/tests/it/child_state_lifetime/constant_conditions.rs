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
