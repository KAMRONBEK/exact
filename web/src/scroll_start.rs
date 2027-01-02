//! A sideways `scroll` that opens at its trailing edge: `scroll-start="end"`.

use crate::{
    control_emission::pick,
    plan::Plan,
    projection::{props::direct, Page},
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{NodesId, NodesRow};

pub(crate) const ATTRIBUTE: &str = "data-exact-scroll-start";
/// A page can keep the elements of an embedded module that it has ended.
pub(crate) const ENDED: &str = "sizes.disconnect();boxes.disconnect();";

pub(crate) const SCRIPT: BoxScript = BoxScript {
    attribute: ATTRIBUTE,
    source: include_str!("scroll-start.js"),
    holds: opens_at_end,
    added:
        "const boxes=new MutationObserver(find);boxes.observe(root,{childList:true,subtree:true});",
    ended: ENDED,
};

/// The window of a virtualized list reads the word itself.
pub(crate) fn opens_at_end(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    node.node_type == NodeType::ScrollView as u8
        && direct(plan, site, PropId::ScrollStart) == Some("end")
}

/// A script for the boxes with an attribute, on the pages that have or can come to have one.
/// The source is a function body. It receives the page's element as `root` and can name the pages
/// that another one hides at `/*covered*/`.
pub(crate) struct BoxScript {
    pub attribute: &'static str,
    pub source: &'static str,
    pub holds: fn(&Plan, usize, &NodesRow) -> bool,
    /// Watches for the boxes and content that a session adds. The source takes it at `/*added*/`.
    pub added: &'static str,
    /// Stops the script of an embedded module.
    pub ended: &'static str,
}

impl BoxScript {
    pub(crate) fn selected(&self, plan: &Plan) -> bool {
        !self.sites(plan).is_empty()
    }

    fn sites(&self, plan: &Plan) -> std::sync::Arc<[u32]> {
        plan.sites(self.attribute, self.holds)
    }

    pub(crate) fn script(&self, plan: &Plan, root: &str, live: bool, more: &str) -> String {
        let source = crate::routes::select_template(
            self.source,
            "split",
            crate::routes::split::selected(plan),
        );
        let source =
            crate::routes::select_template(&source, "leading", crate::swipes::leading(plan));
        let source = source
            .replace("/*covered*/", &crate::output::covered_under_modals(plan))
            .replace("/*added*/", &(pick(live, self.added).to_owned() + more));
        // In a classic script even a function declared inside a block can replace a window property.
        let body = crate::events::compact_script(&source);
        format!("(root=>{body})({root});")
    }

    pub(crate) fn embedded(&self, plan: &Plan) -> String {
        let ended = format!(
            "routeEmbedAc.signal.addEventListener('abort',()=>{{{}}},{{once:true}});",
            self.ended
        );
        self.script(plan, "r", true, &ended)
    }

    /// Returns whether this page uses the script. An embedded module installs it itself.
    pub(crate) fn publish(
        &self,
        plan: &Plan,
        page: &mut Page,
        census: &crate::census::Census,
    ) -> bool {
        if census.embed.is_some() {
            return self.selected(plan);
        }
        if !self.wanted(plan, page) {
            return false;
        }
        let live = !page.activation.is_empty();
        let root = crate::embed_build::script_root(census.fragment.as_deref());
        // The session adopts the page's boxes by their places, so it may not find a script there.
        let leave = pick(live && !page.adopts, "document.currentScript?.remove();");
        page.run_fixed(&(self.script(plan, &root, live, "") + leave));
        true
    }

    /// Whether this page has or can come to have a box for the script.
    pub(crate) fn wanted(&self, plan: &Plan, page: &Page) -> bool {
        let live = !page.activation.is_empty();
        page.html.contains(self.attribute) || live && self.emitted(plan)
    }

    pub(crate) fn emitted(&self, plan: &Plan) -> bool {
        self.sites(plan).iter().any(|&id| {
            plan.facts.shared_templates
                || crate::regions::emitted_node(plan, &plan.node(NodesId(id)))
        })
    }
}

#[cfg(test)]
mod tests;
