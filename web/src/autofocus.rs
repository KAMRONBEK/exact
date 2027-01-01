//! `autofocus` when an element mounts or a dialog opens.

use crate::{
    control::unconditional,
    control_emission::pick,
    plan::Plan,
    projection::{nodes::plan_element, props, Page},
    routes::select_template,
};
use exact_kernel_style::PropId;
use exact_plan::NodesRow;
use std::collections::BTreeSet;

/// Each possible focus request and whether its binding can change.
fn requests<'a>(plan: &'a Plan) -> impl Iterator<Item = (usize, NodesRow, bool)> + 'a {
    plan.view_nodes().filter_map(|(site, node)| {
        let binding = props::binding(plan, site, PropId::Autofocus)?;
        let value = crate::expr::constant(plan, binding.expr, &Default::default())
            .and_then(|value| value.as_bool());
        (value != Some(false)).then_some((site, node, value.is_none()))
    })
}

/// Whether an element with `autofocus` can mount later. `all` counts those that another document of
/// the site shows.
pub(crate) fn mounts_later(plan: &Plan, all: bool) -> bool {
    requests(plan).any(|(_, node, _)| {
        !unconditional(plan, &node) && (all || crate::regions::emitted_node(plan, &node))
    })
}

fn is_dialog(plan: &Plan, node: &NodesRow) -> bool {
    plan_element(plan, node).is_ok_and(|(tag, _)| tag == "dialog")
}

pub(crate) fn dialog_target(plan: &Plan, transaction: bool) -> bool {
    let mut pending = Vec::new();
    for (_, node, dynamic) in requests(plan) {
        if is_dialog(plan, &node) {
            return true;
        }
        if transaction && (dynamic || !unconditional(plan, &node)) {
            pending.push((node.parent, node.arm));
        }
    }
    plan.ancestors_of(pending.into_iter())
        .into_iter()
        .any(|id| is_dialog(plan, &plan.node(id)))
}

/// Whether an arriving page focuses its `autofocus` element before its heading.
pub(crate) fn on_arrival(plan: &Plan) -> bool {
    crate::routes::split::editor(plan)
        || plan.facts.route_options.client_shell
            && crate::plan::has_prop(plan.view_bindings(), PropId::Autofocus)
}

struct Selection {
    mounts: bool,
    invoker: bool,
}

fn select(plan: &Plan, live: bool, shared: bool) -> Option<Selection> {
    let here = |node: &NodesRow| shared || crate::regions::emitted_node(plan, node);
    let mut mounts = false;
    let mut targets = BTreeSet::new();
    for (site, node, _) in requests(plan) {
        if here(&node) {
            mounts |= live && !unconditional(plan, &node);
            if is_dialog(plan, &node) {
                targets.insert(site);
            }
        }
    }
    // A bound commandfor can name a different dialog on a later turn.
    let invoker = !targets.is_empty()
        && plan.view_nodes().any(|(site, node)| {
            props::idref::opens_modal(plan, site)
                && here(&node)
                && props::direct(plan, site, PropId::Commandfor)
                    .and_then(|name| props::idref::target_site(plan, Some(site), name).ok())
                    .is_none_or(|target| targets.contains(&target))
        });
    (mounts || invoker).then_some(Selection { mounts, invoker })
}

fn script(plan: &Plan, root: &str, embed: bool, selected: Selection) -> String {
    let source = select_template(include_str!("autofocus.js"), "embed", embed);
    let source = select_template(&source, "invoker", selected.invoker);
    // In a client shell the router decides about a field that comes with an answer.
    let late = crate::resource_heading::late_field(plan);
    let source = select_template(&source, "window", crate::list_window::enabled(plan));
    let dialog = selected.mounts && plan.nodes.iter().any(|node| is_dialog(plan, &node));
    let select = selected.mounts
        && plan
            .view_nodes()
            .any(|(_, node)| plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "select"));
    let source = select_template(&source, "select", select);
    let source = select_template(&source, "dialog", dialog);
    let source = select_template(&source, "late-field", late);
    let source = select_template(&source, "mounts", selected.mounts);
    crate::events::compact_script(&source.replace("/*root*/null", root))
}

pub(crate) fn embedded(plan: &Plan) -> Option<String> {
    select(plan, true, true).map(|selected| script(plan, "r", true, selected))
}

pub(crate) fn publish(plan: &Plan, page: &mut Page, census: &crate::census::Census) {
    let shared = plan.facts.tx_split || census.shared_region_url;
    let live = !page.activation.is_empty();
    if census.embed.is_some() || !live && !page.autofocus {
        return;
    }
    if let Some(selected) = select(plan, live, shared) {
        let root = crate::embed_build::script_root(census.fragment.as_deref());
        let leave = pick(live && !page.adopts, "document.currentScript?.remove();");
        page.run_fixed(&(script(plan, &root, false, selected) + leave));
    }
}

#[cfg(test)]
mod tests;
