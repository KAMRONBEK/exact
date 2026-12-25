//! The controls of a page's `header` that the native bar takes.

use super::bars::{bar_disabled, is_header, search_fields};
use super::{appearance_none, has_prop, literal_string, names_role, node_styles};
use exact_apple_stamp::popovers::last_prop;
use exact_core_plan::{handles, literal_value, BindingKey, ComponentCache, Mounts};
use exact_plan::{EventKind, NodesId, NodesRow, Plan, Value};
use exact_schema::{NodeType, PropId, StyleId};
use std::collections::BTreeSet;
use std::iter::successors;

/// The headers that a page can show as its bar, by the rule of `exact_schema::bars::header_shape`.
pub(super) fn bars(plan: &Plan, mounts: &Mounts) -> BTreeSet<NodesId> {
    // The first non-metadata child supplies the bar. A conditional child can
    // disappear, so only an earlier fixed sibling rules out a header.
    let mut first = vec![u32::MAX; plan.nodes.len()];
    for node in plan.nodes.iter() {
        if let Some(parent) = node.parent {
            if !NodeType::from_wire(node.node_type).is_some_and(NodeType::is_metadata) {
                let slot = &mut first[parent.0 as usize];
                *slot = (*slot).min(node.order);
            }
        }
    }
    let page = |route: &NodesRow| {
        has_prop(plan, route, PropId::NavigationKey) && !bar_disabled(plan, route)
    };
    let mut bars = BTreeSet::new();
    mounts.visit_child_sites(|id, parent, order| {
        let header = plan.node(id);
        if order <= first[parent.0 as usize]
            && is_header(plan, &header)
            && !appearance_none(plan, &header)
            && page(&plan.node(parent))
        {
            bars.insert(id);
        }
    });
    bars
}

/// What the bar of a page can hold besides text.
#[derive(Default)]
pub struct Controls {
    /// A button or a link.
    pub action: bool,
    /// A search field.
    pub search: bool,
}

/// The controls that the engine can take out of a page with its header, by the rule of
/// `exact_schema::bars::header_shape`. A control counts when the plan cannot decide, because a
/// missed one would be visible nowhere.
pub fn controls(plan: &Plan) -> Controls {
    use PropId::{Popover, SemanticTag};
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let never = |node: &NodesRow| {
        let mut styles = node_styles(plan, node)
            .filter(|b| b.is_style(StyleId::Display))
            .peekable();
        styles.peek().is_some() && styles.all(|b| literal_string(plan, b.expr) == Some("none"))
    };
    let mut bars = bars(plan, &mounts);
    bars.retain(|&id| !never(&plan.node(id)));
    if plan.router.is_none() || bars.is_empty() {
        return Controls::default();
    }
    let is = |node: &NodesRow, prop, word| {
        last_prop(plan, node, prop).is_some_and(|b| literal_string(plan, b.expr) == Some(word))
    };
    // A popover, a dialog, a tablist and a box that is never displayed keep their controls.
    let keeps = |id| {
        let node = plan.node(id);
        has_prop(plan, &node, Popover)
            || is(&node, SemanticTag, "dialog")
            || is(&node, PropId::AccessibilityRole, "tablist")
            || never(&node)
    };
    // The bars that a node reaches without a keeper in between.
    let held = |node: &NodesRow| {
        let end = |id, _, _| keeps(id) || bars.contains(&id);
        let mut ids = mounts.ancestors_until(node.parent, node.arm, None, end);
        ids.retain(|id| bars.contains(id));
        ids
    };
    // A heading that is always there makes the first pressable around it the title.
    let shown = |node: &NodesRow| {
        !node_styles(plan, node).any(|b| {
            b.is_style(StyleId::Display)
                && literal_string(plan, b.expr).is_none_or(|value| value == "none")
        })
    };
    let around = |node: &NodesRow| {
        successors(node.parent, |&id| {
            let node = plan.node(id);
            node.parent.filter(|_| shown(&node) && !keeps(id))
        })
    };
    let titles: BTreeSet<_> = (plan.nodes.iter())
        .filter(|node| {
            node.node_type == NodeType::Text as u8
                && is(node, PropId::AccessibilityRole, "heading")
                && shown(node)
        })
        .flat_map(|node| around(&node))
        .collect();
    let mut tapped = BTreeSet::new();
    let mut nodes = (0..).map(NodesId).zip(plan.nodes.iter());
    Controls {
        action: nodes.any(|(id, node)| {
            if keeps(id) {
                return false;
            }
            let held = held(&node);
            if titles.contains(&id) && handles(plan, &node, EventKind::Press) {
                // A loop or a component can put more than one title in a bar.
                let own = around(&node).any(|id| held.contains(&id));
                return !held.is_empty() && !own || held.into_iter().any(|bar| !tapped.insert(bar));
            }
            !held.is_empty() && bar_action(plan, &node, titles.contains(&id))
        }),
        search: search_fields(plan).any(|node| !never(&node) && !held(&node).is_empty()),
    }
}

/// Whether a bar can show a node as a button. `title` is a node that always holds a heading and
/// is not the title itself.
fn bar_action(plan: &Plan, node: &NodesRow, title: bool) -> bool {
    use PropId::{AccessibilityRole, Commandfor, Disabled, Href, Popovertarget};
    let prop = |prop| last_prop(plan, node, prop);
    let named = |key| prop(key).is_some_and(|b| literal_string(plan, b.expr) != Some(""));
    let role = |name| prop(AccessibilityRole).is_some_and(|b| names_role(plan, b.expr, &[name]));
    let off = |b| literal_value(plan, &b) == Some(Value::Bool(false));
    let opens = named(Commandfor) || named(Popovertarget);
    if title || opens {
        return opens;
    }
    handles(plan, node, EventKind::Press)
        || named(Href)
        || role("link")
        || role("button") && prop(Disabled).is_some_and(|b| !off(b))
}
