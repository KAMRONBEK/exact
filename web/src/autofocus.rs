//! `autofocus` when an element mounts or a dialog opens.

use crate::{
    control::unconditional,
    control_emission::pick,
    plan::Plan,
    projection::{nodes::plan_element, props::binding, Page},
    routes::select_template,
};
use exact_kernel_style::PropId;
use exact_plan::NodesRow;

/// Each possible focus request and whether its binding can change.
fn requests<'a>(plan: &'a Plan) -> impl Iterator<Item = (NodesRow, bool)> + 'a {
    plan.view_nodes().filter_map(|(site, node)| {
        let binding = binding(plan, site, PropId::Autofocus)?;
        let value = crate::expr::constant(plan, binding.expr, &Default::default())
            .and_then(|value| value.as_bool());
        (value != Some(false)).then_some((node, value.is_none()))
    })
}

/// Whether an element with `autofocus` can mount later. `all` counts those that another document of
/// the site shows.
pub(crate) fn mounts_later(plan: &Plan, all: bool) -> bool {
    requests(plan).any(|(node, _)| {
        !unconditional(plan, &node) && (all || crate::regions::emitted_node(plan, &node))
    })
}

pub(crate) fn dialog_target(plan: &Plan, transaction: bool) -> bool {
    let dialog = |node: &NodesRow| plan_element(plan, node).is_ok_and(|(tag, _)| tag == "dialog");
    let mut pending = Vec::new();
    for (node, dynamic) in requests(plan) {
        if dialog(&node) {
            return true;
        }
        if transaction && (dynamic || !unconditional(plan, &node)) {
            pending.push((node.parent, node.arm));
        }
    }
    plan.ancestors_of(pending.into_iter())
        .into_iter()
        .any(|id| dialog(&plan.node(id)))
}

/// Whether an arriving page focuses its `autofocus` element before its heading.
pub(crate) fn on_arrival(plan: &Plan) -> bool {
    crate::routes::split::editor(plan)
        || plan.facts.route_options.client_shell
            && crate::plan::has_prop(plan.view_bindings(), PropId::Autofocus)
}

fn script(plan: &Plan, root: &str, embed: bool) -> String {
    let source = select_template(include_str!("autofocus.js"), "embed", embed);
    // In a client shell the router decides about a field that comes with an answer.
    let late = crate::resource_heading::late_field(plan);
    let source = select_template(&source, "window", crate::list_window::enabled(plan));
    let dialog = plan
        .nodes
        .iter()
        .any(|node| plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "dialog"));
    let select = plan
        .view_nodes()
        .any(|(_, node)| plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "select"));
    let source = select_template(&source, "select", select);
    let source = select_template(&source, "dialog", dialog);
    let source = select_template(&source, "late-field", late);
    crate::events::compact_script(&source.replace("/*root*/null", root))
}

pub(crate) fn embedded(plan: &Plan) -> Option<String> {
    mounts_later(plan, true).then(|| script(plan, "r", true))
}

pub(crate) fn publish(plan: &Plan, page: &mut Page, census: &crate::census::Census) {
    let shared = plan.facts.tx_split || census.shared_region_url;
    if census.embed.is_some() || page.activation.is_empty() || !mounts_later(plan, shared) {
        return;
    }
    let root = crate::embed_build::script_root(census.fragment.as_deref());
    // The session adopts the page's boxes by their places, so it may not find a script there.
    let leave = pick(!page.adopts, "document.currentScript?.remove();");
    page.run_fixed(&(script(plan, &root, false) + leave));
}

#[cfg(test)]
mod tests;
