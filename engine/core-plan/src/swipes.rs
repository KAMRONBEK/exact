//! The swipe actions of a row (LLP 1263.004). The plan alone answers, also without std.
use crate::{
    sites::{node_bindings, BindingKey},
    vocab::PropId,
};
use exact_plan::{BindingsRow, NodesRow, Plan};

/// The policy word of the Delete that `delete=` gives a card.
const CARD_DELETE: &str = "delete";

/// Whether `b` is a group that its author wrote with `SwipeActions`.
pub fn authored_swipe_group(plan: &Plan, b: &BindingsRow) -> bool {
    let policy = |b| Some(BindingsRow::direct_text(b, plan)?.split_once(' ')?.0);
    swipe_group(plan, b).is_some() && policy(b) != Some(CARD_DELETE)
}

pub fn swipe_group(plan: &Plan, b: &BindingsRow) -> Option<u32> {
    if b.written || !(b.is_prop(PropId::SwipeLeading) || b.is_prop(PropId::SwipeTrailing)) {
        return None;
    }
    // Lowering orders the buttons around the content. A list row's generated Delete
    // has a single id without a policy and keeps its own release rule.
    let (policy, ids) = b.direct_text(plan)?.split_once(' ')?;
    let full = matches!(policy, "full" | CARD_DELETE);
    let edge = if b.is_prop(PropId::SwipeLeading) {
        ((ids.split_whitespace().count() as u32) << 11) | (u32::from(full) << 9)
    } else {
        u32::from(full) << 10
    };
    Some(256 | edge)
}

/// Whether a full swipe presses the outermost action of this [`swipe_group`].
pub fn presses_at_full_swipe(group: u32) -> bool {
    group & (1 << 9 | 1 << 10) != 0
}

/// Whether `node` is the scroll of a row's swipe actions.
pub fn has_swipe(plan: &Plan, node: &NodesRow) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(PropId::SwipeContent))
}

/// Whether `node` is the scroll that a `delete=` made. Its children are the content and then Delete.
/// A scroll whose author wrote `swipeContent` can hold others.
pub fn is_delete_row(plan: &Plan, node: &NodesRow) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(PropId::SwipeContent) && !b.written)
}

/// Why `system`, which draws no swipe, refuses this part of the swipe that a `delete=` made.
#[cfg(not(exact_core_no_std))]
pub fn delete_refusal(plan: &Plan, b: &BindingsRow, system: &str) -> Option<String> {
    let made = !b.written
        && [
            PropId::SwipeContent,
            PropId::SwipeLeading,
            PropId::SwipeTrailing,
        ]
        .iter()
        .any(|&prop| b.is_prop(prop))
        && !authored_swipe_group(plan, b);
    made.then(|| format!("{system} draws no swipe for `delete`. Remove `delete` from the {system} entry and show a Delete button in its place."))
}

/// Whether a row has `delete=`.
pub fn has_delete_rows(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| is_delete_row(plan, &n))
}

/// The place of the content among the children of a row's swipe, whose leading buttons come first.
pub fn swipe_content(plan: &Plan, id: exact_plan::NodesId) -> Option<usize> {
    let node = plan.node(id);
    has_swipe(plan, &node).then(|| {
        let groups = node_bindings(plan, &node).filter_map(|b| swipe_group(plan, &b));
        groups.map(|group| group as usize >> 11).sum()
    })
}

/// Whether a host offers the buttons of this swipe to assistive technology on the row's content:
/// the buttons of a `SwipeActions`, or the Delete of `delete=`.
pub fn offers_buttons(plan: &Plan, id: exact_plan::NodesId) -> bool {
    let node = plan.node(id);
    is_delete_row(plan, &node)
        || node_bindings(plan, &node).any(|b| swipe_group(plan, &b).is_some())
}

/// Whether an element of an Android app offers the press of a button to assistive technology:
/// one that `aria-actions` names, or the Delete of its row.
pub fn android_actions(plan: &Plan) -> bool {
    crate::access_actions(plan) || has_delete_rows(plan)
}

/// Whether a row hears its swipe actions open and close.
pub fn has_swipe_toggles(plan: &Plan) -> bool {
    let hears = |n: &NodesRow| {
        let toggle = exact_plan::EventKind::Toggle;
        n.handlers.iter().any(|h| plan.handler(h).event == toggle)
    };
    plan.nodes.iter().any(|n| has_swipe(plan, &n) && hears(&n))
}

pub fn has_swipe_groups(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|b| swipe_group(plan, &b).is_some())
}

#[cfg(test)]
mod tests {
    use crate::{presentation, AdmissionHost};

    #[test]
    fn uikit_marks_cards_and_leaves_list_rows_to_the_list() {
        let list = "list:\n        row delete=go HEARS:\n          text \"Row\"";
        let grouped = "list listStyle=\"inset-grouped\":\n        section:\n          row delete=go HEARS:\n            text \"Row\"";
        let card = "column delete=go HEARS:\n        text \"Card\"";
        for (view, hears, marks) in [
            (list, "toggle=changed", 0),
            (list, "", 0),
            (grouped, "toggle=changed", 0),
            (grouped, "", 0),
            (card, "toggle=changed", 256),
            (card, "", 256),
        ] {
            let source = format!(
                "component App:\n  state shown = false\n  action go:\n    shown = false\n  action changed(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    column width=390 height=600:\n      {}\n",
                view.replace("HEARS", hears).replace(" :", ":")
            );
            let plan = contract::compile(&source).unwrap();
            let rows = presentation::resolve_for(&plan, None, AdmissionHost::UIKit);
            let found: Vec<_> = plan
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| super::has_swipe(&plan, n))
                .map(|(i, _)| {
                    let row = rows.iter().find(|(site, _)| *site == i as u32);
                    row.map_or(0, |(_, p)| p.grouped_edges) & (256 | 512)
                })
                .collect();
            assert_eq!(found, [marks], "{source}");
        }
    }
}
