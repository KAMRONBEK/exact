//! Pointer-down feedback for the pressed control, including controls mounted after startup.

use crate::{plan::Plan, projection::Page};
use exact_core_plan::active_press_cue;
use exact_plan::{EventKind, NodesId};

pub(crate) fn marker(plan: &Plan, id: NodesId, tag: &str) -> Option<&'static str> {
    let native = matches!(
        tag,
        "button" | "a" | "input" | "select" | "textarea" | "summary"
    );
    let node = plan.node(id);
    if !native && !plan.events(&node).any(|event| event == EventKind::Press) {
        return None;
    }
    if crate::plan::bindings(plan, &node).any(|b| active_press_cue(plan, &b)) {
        plan.facts.emitted_press_haptic.set(true);
        return Some("data-exact-press-haptic");
    }
    // A nested press handler owns the down even when only its parent declares a cue.
    (!native
        && *plan
            .facts
            .has_press_haptic
            .get_or_init(|| plan.view_bindings().any(|b| active_press_cue(plan, &b))))
    .then_some("data-exact-press-owner")
}

pub(crate) fn install(arguments: &str, fieldset: bool) -> String {
    let source = crate::control_emission::disabled_guard(include_str!("press-haptic.js"), fieldset);
    format!("({source})({arguments});")
}

pub(crate) fn publish(page: &mut Page, fieldset: bool) {
    page.run_once(&install("document.currentScript.parentElement", fieldset));
}
