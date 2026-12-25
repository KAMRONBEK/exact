//! What a page's header and navigation bar need.
use super::*;

pub(crate) fn leading_titles(plan: &Plan) -> bool {
    if plan.router.is_none() {
        return false;
    }
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let aligned = plan.nodes.iter().filter(|node| {
        node.node_type == NodeType::Text as u8
            && node_styles(plan, node).any(|b| {
                b.written
                    && b.is_style(StyleId::TextAlign)
                    && (may_return_word(plan, &b, "start") || may_return_word(plan, &b, "left"))
            })
            && node_props(plan, node).any(|b| {
                b.is_prop(PropId::AccessibilityRole) && may_return_word(plan, &b, "heading")
            })
            && exact_apple_stamp::popovers::last_prop(plan, node, PropId::AccessibilityHeadingLevel)
                .and_then(|b| exact_core_plan::literal_numbers(plan, &b))
                .is_none_or(|levels| levels.iter().any(|&level| level != 1.0))
    });
    let bars = headers::bars(plan, &mounts);
    !bars.is_empty()
        && aligned
            .flat_map(|node| mounts.ancestors(&node))
            .any(|id| bars.contains(&id))
}

pub(crate) fn prominent_header_button(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;

    let styled = plan.nodes.iter().filter(|node| {
        last_prop(plan, node, PropId::ButtonStyle)
            .is_some_and(|style| may_return_word(plan, &style, "bordered-prominent"))
    });
    in_header(plan, styled, false)
}

pub(super) fn bar_disabled(plan: &Plan, route: &NodesRow) -> bool {
    node_props(plan, route)
        .any(|b| b.is_prop(PropId::NavigationBar) && literal_string(plan, b.expr) == Some("none"))
}

pub(super) fn projects_bar(plan: &Plan, header: &NodesRow) -> bool {
    !appearance_none(plan, header)
        && !header
            .parent
            .is_some_and(|route| bar_disabled(plan, &plan.node(route)))
}

pub(super) fn is_header(plan: &Plan, node: &NodesRow) -> bool {
    node_props(plan, node)
        .any(|b| b.is_prop(PropId::SemanticTag) && literal_string(plan, b.expr) == Some("header"))
}

fn in_header(plan: &Plan, mut nodes: impl Iterator<Item = NodesRow>, bar: bool) -> bool {
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    nodes.any(|node| {
        mounts.ancestors(&node).into_iter().any(|parent| {
            let header = plan.node(parent);
            is_header(plan, &header) && (!bar || projects_bar(plan, &header))
        })
    })
}

pub fn search_controls(plan: &Plan) -> bool {
    property_values(plan, PropId::ToolbarPlacement)
        .any(|code| literal_string(plan, code) == Some("search"))
}

pub(super) fn search_fields(plan: &Plan) -> impl Iterator<Item = NodesRow> + '_ {
    fields::inputs(plan).filter(|node| {
        node_props(plan, node).any(|b| {
            b.id == PropId::Type as u16
                && literal_string(plan, b.expr).is_none_or(|value| value == "search")
        })
    })
}

pub fn header_search(plan: &Plan) -> bool {
    plan.router.is_some() && in_header(plan, search_fields(plan), false)
}

/// Whether a page can give its search field to UIKit, from its header or its bottom toolbar.
pub fn uikit_search(plan: &Plan) -> bool {
    header_search(plan) || plan.router.is_some() && toolbar_search(plan)
}

/// Whether a search field can be a direct child of a row that the engine's `publish_toolbar` takes.
fn toolbar_search(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    let mut cache = ComponentCache::default();
    let mounts: Mounts = Mounts::new(plan, &mut cache);
    let toolbar = |row: &NodesRow| {
        !appearance_none(plan, row)
            && last_prop(plan, row, PropId::AccessibilityRole)
                .is_some_and(|b| names_role(plan, b.expr, &["toolbar"]))
            && last_prop(plan, row, PropId::ToolbarPlacement)
                .is_some_and(|b| may_return_word(plan, &b, "bottom"))
    };
    search_fields(plan).any(|field| {
        let parents = mounts.ancestors_until(field.parent, field.arm, None, |_, _, _| true);
        parents.into_iter().any(|id| toolbar(&plan.node(id)))
    })
}

/// Whether a page's bar may have a subtitle, by the rule of `exact_schema::bars::header_shape`:
/// a text outside the bar's items, in a header with a heading. A text counts when the plan cannot
/// decide, because a missed subtitle would be visible nowhere.
pub fn header_subtitle(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    use PropId::{AccessibilityRole as Role, Commandfor, Href, Popover, Popovertarget};
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let text = |node: &NodesRow| node.node_type == NodeType::Text as u8;
    let titled: std::collections::BTreeSet<_> = (plan.nodes.iter())
        .filter(|node| {
            let role = last_prop(plan, node, Role).filter(|_| text(node));
            role.is_some_and(|b| names_role(plan, b.expr, &["heading"]))
        })
        .flat_map(|node| mounts.ancestors(&node))
        .collect();
    let word = |node: &NodesRow, prop| {
        let written = last_prop(plan, node, prop).and_then(|b| literal_string(plan, b.expr));
        written.filter(|word| !word.trim().is_empty())
    };
    let item = |node: &NodesRow| {
        let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
        let words = [Href, Commandfor, Popovertarget, Popover];
        events.any(|event| event == EventKind::Press)
            || words.iter().any(|&prop| word(node, prop).is_some())
            || matches!(word(node, Role), Some("link" | "status" | "tablist"))
    };
    let above = |node: &NodesRow| enclosing_row(plan, node);
    let shown = plan.nodes.iter().filter(|node| {
        // The bar reads a text beside the heading in a pressable title.
        let mut boxes = std::iter::successors(above(node), |&id| above(&plan.node(id)))
            .take_while(|&id| !is_header(plan, &plan.node(id)));
        text(node)
            && word(node, Role).is_none()
            && !item(node)
            && boxes.all(|id| titled.contains(&id) || !item(&plan.node(id)))
    });
    let bar = |id| titled.contains(&id) && is_header(plan, &plan.node(id));
    plan.router.is_some()
        && shown
            .flat_map(|node| mounts.ancestors(&node))
            .any(|id| bar(id) && projects_bar(plan, &plan.node(id)))
}

pub fn header_shortcuts(plan: &Plan) -> bool {
    let bound = |node: &NodesRow| has_prop(plan, node, PropId::AccessibilityKeyShortcuts);
    plan.router.is_some() && in_header(plan, plan.nodes.iter().filter(bound), true)
}

pub(crate) fn uikit_navigation_chrome(plan: &Plan) -> bool {
    navigation_chrome(plan) || leading_titles(plan)
}

pub fn navigation_chrome(plan: &Plan) -> bool {
    use PropId::{NavigationBar, NavigationScroll, ViewportFit};
    plan.router.is_some()
        && (native_property(plan, &[NavigationBar, NavigationScroll, ViewportFit])
            || exact_core_plan::native_tables::listeners(plan, EventKind::Navigate)
                .any(|(_, node)| node.node_type != NodeType::WebView as u8)
            || replacement_back(plan)
            || header_default(plan))
}

fn replacement_back(plan: &Plan) -> bool {
    use PropId::{AccessibilityLabel, Disabled, Id, NavigationBack, TestId};
    let replaces = |node: &NodesRow| {
        let prop = |key| crate::admit::last_prop(plan, node, key);
        prop(AccessibilityLabel)
            .is_some_and(|b| literal_string(plan, b.expr).is_none_or(|s| !s.trim().is_empty()))
            || prop(TestId).is_some_and(|b| literal_string(plan, b.expr) != Some(""))
            || prop(Disabled).is_some_and(|b| {
                exact_core_plan::literal_value(plan, &b) != Some(exact_plan::Value::Bool(false))
            })
    };
    property_values(plan, NavigationBack).any(|code| {
        let name = literal_string(plan, code);
        return_if!(name == Some("") => false);
        plan.nodes.iter().any(|node| {
            let Some(id) = crate::admit::last_prop(plan, &node, Id) else {
                return false;
            };
            name.is_none_or(|s| may_return_word(plan, &id, s)) && replaces(&node)
        })
    })
}

/// Whether a page can hide its navigation bar.
pub fn hidden_bars(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_props(plan, &node)
            .any(|b| b.is_prop(PropId::NavigationBar) && may_return_word(plan, &b, "none"))
    })
}
