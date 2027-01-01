//! Optional tables have different numbers in different products.
use super::SwiftFiles;
use exact_plan::{EventKind::Hover, Plan};
use std::path::PathBuf;

pub(super) fn pointer(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| plan.hover_pointer(h))
}

/// Link the recognizer and report whether it needs an engine receiver.
pub(super) fn link_input(plan: &Plan, reloadable: bool, sources: &mut Vec<PathBuf>) -> bool {
    sources.swift(true, "hover/Hover");
    link_records(plan, reloadable, sources);
    reloadable || crate::selection::listens(plan, Hover)
}

/// An embedded host supplies the recognizer itself.
pub(super) fn link_records(plan: &Plan, reloadable: bool, sources: &mut Vec<PathBuf>) {
    let over = plan.handlers.iter().filter(|h| h.event == Hover);
    let takes_box =
        plan.takes_record(over, 1, |id| {
            plan.action(id).params.iter().last().is_some_and(|param| {
                plan.str(plan.type_(plan.param(param).ty).name) == "HoverEvent"
            })
        });
    sources.swift(reloadable || takes_box, "hover/HoverBox");
    sources.swift(reloadable || pointer(plan), "hover/HoverPointer");
}

pub(super) const ROW: &str = exact_scene::HOVER_HEADER;

pub(super) fn emit_uikit(
    hover: bool,
    focus: bool,
    companion: bool,
    hooks: &super::swift_hooks::SwiftHooks,
    files: &mut Vec<PathBuf>,
    header: &mut String,
    swift: &mut String,
) {
    if hover {
        emit(companion, header, swift);
    } else if focus {
        emit_paint(header, swift);
        swift.push_str(
            "func hoverLook(_: Snapshot, _: UInt32) -> ExactSceneHoverFeedback? { nil }\n",
        );
    }
    files.swift(hover || focus, "hover/HoverLook");
    if focus || hooks.control_events {
        files.swift(hooks.control_events, "keyboard/ControlEvents");
        for (class, host) in [("SessionView", "self."), ("SceneContent", "host?.")] {
            if class == "SceneContent" && !hooks.scene_content {
                continue;
            }
            *swift += &format!(
                r#"extension {class} {{
  override func didUpdateFocus(in context: UIFocusUpdateContext, with coordinator: UIFocusAnimationCoordinator) {{
    super.didUpdateFocus(in: context, with: coordinator)
"#
            );
            if focus {
                *swift += &format!("    {host}updateKeyboardLook(context.nextFocusedItem, heading: context.focusHeading)\n");
            }
            if hooks.control_events {
                *swift += &format!(
                    "    {host}controlFocusChanged(context, in: self, pairs: {})\n",
                    hooks.focus_pairs
                );
            }
            *swift += "  }\n}\n";
        }
    }
    if !focus {
        return;
    }
    files.swift(true, "focus/FocusLook");
    let prefix = if companion { "exact_images" } else { "exact" };
    *header += exact_scene::FOCUS_HEADER;
    *header += &format!(
        "const ExactSceneFocusFeedback *{prefix}_snapshot_focus_feedback(const void *, uint32_t, ExactSceneHoverFeedback *);\n"
    );
    *swift += &format!(
        r#"
func focusFeedback(_ scene: Snapshot, _ id: UInt32, _ paint: UnsafeMutablePointer<ExactSceneHoverFeedback>? = nil) -> ExactSceneFocusFeedback? {{
  {prefix}_snapshot_focus_feedback(scene.raw, id, paint)?.pointee
}}
"#
    );
}

pub fn emit(companion: bool, header: &mut String, swift: &mut String) {
    let prefix = if companion { "exact_images" } else { "exact" };
    emit_paint(header, swift);
    *header += &format!(
        "const ExactSceneHoverFeedback *{prefix}_snapshot_hover_look(const void *, uint32_t);\n"
    );
    *swift += &format!(
        r#"
func hoverLook(_ scene: Snapshot, _ id: UInt32) -> ExactSceneHoverFeedback? {{
  {prefix}_snapshot_hover_look(scene.raw, id)?.pointee
}}
"#
    );
}

pub fn emit_paint(header: &mut String, swift: &mut String) {
    *header += ROW;
    *swift +=
        include_str!("../../../hover/HoverPaint.swift").trim_start_matches("import QuartzCore\n");
}
