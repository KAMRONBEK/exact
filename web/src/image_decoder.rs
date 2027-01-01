//! Pictures that the browser cannot read and `web/image-decoder` of a local module can
//! (LLP 1172.008.003).

use crate::{plan::Plan, projection::Page, scroll_start::BoxScript};
use exact_kernel_style::{NodeType, PropId};

/// The decoders run in workers, so they stand outside `exact-pkg/local/`, whose scripts run in the
/// page.
pub(crate) const FILES: &str = "exact-pkg/image-decoder/";
pub(crate) const WORKER: &str = include_str!("image-decoder-worker.js");

const SCRIPT: BoxScript = BoxScript {
    attribute: "<img ",
    source: include_str!("image-decoder.js"),
    holds: |plan, site, node| {
        node.node_type == NodeType::Image as u8
            && crate::plan::first_prop(plan, node, PropId::ImageSource)
                .is_some_and(|b| crate::projection::props::artwork::address(plan, site, b.expr))
    },
    added: "",
    ended: "sources.disconnect();boxes.disconnect();root.removeEventListener('error',failed,true);root.removeEventListener('load',loaded,true);for(const decoder of decoders)decoder.free();/*sources{*/for(const src of answers.keys())URL.revokeObjectURL(src);/*}else{*//*}sources*/",
};

pub(crate) fn has_images(plan: &Plan) -> bool {
    plan.has_pictures() || SCRIPT.selected(plan)
}

pub(crate) fn selected(plan: &Plan) -> bool {
    !plan.facts.modules.image_decoders.is_empty() && has_images(plan)
}

fn with_addresses(plan: &Plan, script: String, embed: bool, standalone: bool) -> String {
    let files = plan.facts.modules.image_decoders.iter();
    let files =
        files.map(|file| crate::resource::quote(&crate::modules::address(plan, file, standalone)));
    // An embedded module finds the files beside itself, also on a page of another origin.
    let script = crate::control_emission::select_template(&script, "embed", embed);
    let script = crate::control_emission::select_template(&script, "sources", plan.has_pictures());
    script.replace(
        "/*decoders*/[]",
        &format!("[{}]", crate::resource::comma(files)),
    )
}

pub(crate) fn embedded(plan: &Plan) -> String {
    with_addresses(plan, SCRIPT.embedded(plan), true, false)
        .replace("/*signal*/stop.signal", "__sig(stop.signal)")
}

/// Puts the script before everything else in the page's element, so that no `error` of an image comes
/// before it.
pub(crate) fn publish(plan: &Plan, page: &mut Page, census: &crate::census::Census) {
    let live = !page.activation.is_empty();
    if census.embed.is_some() || !selected(plan) {
        return;
    }
    let probe = live && plan.has_pictures();
    if !probe && !SCRIPT.wanted(plan, page, census) {
        return;
    }
    let root = crate::embed_build::script_root(census.fragment.as_deref());
    let script = SCRIPT.script(plan, &root, live, "");
    let script = with_addresses(plan, script, false, census.fragment.is_none());
    page.open_with(&script);
}
