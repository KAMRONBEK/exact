//! Read the plan and verify that the compiled host agrees on child order.
use exact_plan::Plan;
use std::path::Path;

mod child_order;
pub use child_order::needs_child_order;

/// The scene supplies translation and rotation without a live controller.
pub fn needs_gestures(plan: &Plan) -> bool {
    use exact_core_plan::{
        presentation,
        vocab::{PropId, StyleId},
        BindingKey,
    };
    plan.nodes
        .iter()
        .any(|node| presentation::may_have_gesture(plan, &node))
        || plan
            .handlers
            .iter()
            .any(|h| h.event == exact_plan::EventKind::Reorderdrop)
        || plan.bindings.iter().any(|b| {
            b.is_prop(PropId::ReorderFor)
                || b.is_prop(PropId::ReorderGroup)
                || b.is_prop(PropId::TransformDragFor)
                || b.is_prop(PropId::HeightDragFor)
                || matches!(b.style_id(), Some(StyleId::Scale | StyleId::Transition))
        })
}

pub fn read_plan(path: &Path) -> crate::Result<Plan> {
    let bytes = std::fs::read(path).map_err(|e| format!("read plan {}: {e}", path.display()))?;
    Plan::decode(&bytes).map_err(|e| format!("decode plan {}: {e}", path.display()))
}

/// The compiled halves of a host pack can come from separate builds.
pub(crate) fn check_child_order(
    dex: &std::collections::HashSet<String>,
    exports: &str,
) -> crate::Result<()> {
    let encoder = crate::verify::export_names(exports).any(|s| s == "EXACT_CHILD_ORDER");
    if encoder != dex.contains("exact.android.ChildOrder") {
        return Err(
            "Android library and DEX disagree on child order. Rebuild both together.".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_motion_or_gesture_channel_needs_the_controller() {
        for (binding, expected) in [
            ("", false),
            ("opacity=0.5", false),
            (r#"gesture="swipe(both, knee=64, commit=110)""#, true),
            ("scale=0.8", true),
            (r#"rotate="30deg""#, false),
            (r#"translate="0px 10px""#, false),
            (r#"transition="scale 200ms ease""#, true),
        ] {
            let src =
                format!("component App:\n  view:\n    column {binding}:\n      text \"Row\"\n");
            let plan = contract::compile(&src).unwrap();
            assert_eq!(needs_gestures(&plan), expected, "{binding}");
        }
    }

    #[test]
    fn only_ranks_on_mounted_children_select_two_orders() {
        let cases = [
            ("column opacity=0.9", "button \"Count\"", false),
            ("column", "view position=\"static\" opacity=1", false),
            ("column", "view position=\"absolute\"", true),
            ("column", "view position=\"relative\"", true),
            ("view display=\"block\"", "view z-index=2", false),
            ("column", "view z-index=2", true),
            ("column", "view z-index=\"auto\"", false),
            ("column", "view opacity=0.9", true),
            ("column", r#"view popover="auto" position="relative""#, true),
            ("column", r#"view popover="auto" position="absolute""#, true),
            (
                "column",
                r#"view popover="auto" position="sticky" top=0"#,
                true,
            ),
            (
                "column",
                r#"view popover="auto" position=(raised ? "relative" : "static")"#,
                true,
            ),
            ("column", r#"view popover="auto" position="static""#, false),
            (
                "column",
                r#"view popover="auto" position=(raised ? "static" : "static")"#,
                true,
            ),
            ("column", r#"view popover="auto" opacity=0.9"#, false),
            ("column", r#"view popover="auto" z-index=3"#, false),
            ("column", r#"view popover="auto" rotate="0deg""#, false),
            (
                "column",
                r##"image "assets/photo.png" popover="auto" -exact-tint-color="#ff0000""##,
                true,
            ),
            (
                "column",
                r#"view popover=(raised ? some("auto") : none) z-index=3"#,
                true,
            ),
            ("column", "view opacity=(raised ? 1 : 0.9)", true),
            ("column", "button \"OK\" buttonStyle=\"filled\"", false),
            (
                "column",
                "button \"OK\" buttonStyle=\"filled\" disabled=true",
                true,
            ),
            ("column", "view scale=1", true),
            ("column", "view rotate=\"0deg\"", true),
            ("column", "image \"symbol:star\"", true),
            ("column", "image \"assets/photo.png\"", false),
        ];
        for (root, child, selected) in cases {
            let src = format!(
                "component App:\n  state raised = true\n  view:\n    {root}:\n      {child}\n      text \"Next\"\n"
            );
            let plan = contract::compile(&src).unwrap();
            assert_eq!(needs_child_order(&plan), selected, "{root} / {child}");
        }
    }

    #[test]
    fn a_mounted_component_can_supply_a_positioned_child() {
        let plan = contract::compile(
            r#"component App:
  view:
    column:
      Badge()
      text "Next"

component Badge:
  view:
    view position="absolute"
"#,
        )
        .unwrap();
        assert!(needs_child_order(&plan));
    }
}
