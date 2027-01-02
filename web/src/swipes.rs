//! The actions of a row's swipe: `scroll swipeLeading=SwipeActions(…) swipeTrailing=SwipeActions(…)`
//! (LLP 1263.004 D12, D14).

use crate::{plan::Plan, projection::props::has_prop, scroll_start::BoxScript};
use exact_core_plan::{swipes, BindingKey};
use exact_kernel_style::{PropId, StyleId};
use exact_plan::{BindingKind, NodesId, NodesRow};
use std::{collections::BTreeSet, fmt::Write};

/// Its value is the place of the content, which is the number of leading actions before it.
pub(crate) const ATTRIBUTE: &str = "data-exact-swipe";

pub(crate) const SCRIPT: BoxScript = BoxScript {
    attribute: ATTRIBUTE,
    source: include_str!("swipe-rows.js"),
    holds: |plan: &Plan, site, _| has_prop(plan, site, PropId::SwipeContent),
    added: "",
    ended: "end.abort();boxes.disconnect();",
};

pub(crate) fn row(plan: &Plan, site: usize) -> (&'static str, String) {
    let place = swipes::swipe_content(plan, NodesId(site as u32)).unwrap_or(0);
    (ATTRIBUTE, place.to_string())
}

/// The browser rests the row at its content, at its first leading action or at the end of its
/// last trailing one. A swipe past either end is not the browser's own swipe through its history.
const RULE: &str = concat!(
    "[data-exact-swipe]{overscroll-behavior-x:contain}",
    "[data-exact-swipe]>*{scroll-snap-align:none!important}",
    "[data-exact-swipe]>:last-child{scroll-snap-align:end!important}",
);

/// A fling from the actions of one edge stops at the content.
///
/// A new box snaps to the nearest snap position, which is that of the leading actions at offset 0.
/// The animation takes this position away for the first layout, so the browser rests the row at its
/// content before it paints, and follows the content from then on. An `!important` declaration wins
/// over an animation of the same property, so the animation sets a variable.
///
/// A scroll padding or margin at the start would rest the row beside its content, with a part of an
/// action in view.
const LEADING: &str = concat!(
    "[data-exact-swipe]:not([data-exact-swipe=\"0\"]){scroll-padding-inline-start:0!important}",
    "[data-exact-swipe]:not([data-exact-swipe=\"0\"])>*",
    "{scroll-snap-stop:always;scroll-margin-inline-start:0!important}",
    "[data-exact-swipe]:not([data-exact-swipe=\"0\"])>:first-child",
    "{scroll-snap-align:var(--exact-swipe,start)!important;animation:exact-swipe 1ms!important}",
    "@keyframes exact-swipe{0%,to{--exact-swipe:none}}",
);

/// Where the swipes of this plan have their content.
fn places(plan: &Plan) -> BTreeSet<usize> {
    let sites = plan.sites(ATTRIBUTE, SCRIPT.holds);
    (sites.iter())
        .filter_map(|&site| swipes::swipe_content(plan, NodesId(site)))
        .collect()
}

/// Whether a row has leading actions, so that its content is not at offset 0.
pub(crate) fn leading(plan: &Plan) -> bool {
    places(plan).last() > Some(&0)
}

pub(crate) fn rules(plan: &Plan) -> String {
    let places = places(plan);
    let mut css = RULE.to_owned();
    for place in &places {
        let child = place + 1;
        write!(css, "[data-exact-swipe=\"{place}\"]>:nth-child({child}){{scroll-snap-align:start!important}}").unwrap();
    }
    if leading(plan) {
        css.push_str(LEADING);
    }
    css
}

/// What the web does not do for the swipe of this element, and what to write instead.
pub(crate) fn refusal(
    plan: &exact_plan::Plan,
    id: NodesId,
    node: &NodesRow,
) -> Option<[&'static str; 2]> {
    if swipes::is_delete_row(plan, node) {
        return Some([
            "The web draws no swipe for `delete`.",
            "Give the row a visible Delete button, or name the button in `swipeTrailing=SwipeActions(ids=[…])` of a `scroll`",
        ]);
    }
    let bindings = || node.bindings.iter().map(|id| plan.binding(id));
    let edges = || {
        bindings().filter(|b| b.is_prop(PropId::SwipeLeading) || b.is_prop(PropId::SwipeTrailing))
    };
    if edges().next().is_none() {
        return swipes::has_swipe(plan, node).then_some([
            "On the web a swipe has actions.",
            "Name the buttons in `swipeLeading=SwipeActions(ids=[…])` or `swipeTrailing=SwipeActions(ids=[…])`",
        ]);
    }
    for edge in edges() {
        let Some(group) = swipes::swipe_group(plan, &edge) else {
            return Some([
                "The web takes the actions of a swipe only from `SwipeActions`.",
                "Write `SwipeActions(ids=[…])` with the ids of the buttons",
            ]);
        };
        if swipes::presses_at_full_swipe(group) {
            return Some([
                "On the web a full swipe shows the actions and presses none.",
                "Remove `allowsFullSwipe=true`",
            ]);
        }
    }
    let animated = |n: NodesRow| {
        let mut styles = n.bindings.iter().map(|id| plan.binding(id));
        styles.any(|b| b.kind == BindingKind::Style && b.id == StyleId::Animation as u16)
    };
    let outermost = || plan.nodes.iter().find(|n| n.parent == Some(id));
    (swipes::swipe_content(plan, id) > Some(0) && outermost().is_some_and(animated)).then_some([
        "On the web the first action of `swipeLeading` has no `animation` of its own. The page uses it to rest the row at its content.",
        "Put the `animation` on an element inside the button",
    ])
}

#[cfg(test)]
mod tests;
