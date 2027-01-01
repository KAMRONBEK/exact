//! `-exact-view-that-fits` shows the first child that fits along the chosen axis (LLP 1186.009).

use crate::{mode, plan::Plan, scroll_start::BoxScript};
use exact_kernel_style::{NodeType, StyleId};
use exact_plan::NodesRow;

pub(crate) const ATTRIBUTE: &str = "data-exact-view-that-fits";

pub(crate) const SCRIPT: BoxScript = BoxScript {
    attribute: ATTRIBUTE,
    source: include_str!("view-that-fits.js"),
    holds: |plan, _, node| axis(plan, node).is_some(),
    added: "const boxes=new MutationObserver(change);\
        boxes.observe(root,{childList:true,subtree:true,characterData:true,attributes:true});\
        boxes.observe(document.documentElement,{attributeFilter:['style','class']});\
        settle=()=>boxes.takeRecords();",
    // The page can keep the boxes, so each takes its width with it.
    ended: "for(const [box,{rule}]of known)box.style.setProperty(intrinsic,rule.style.getPropertyValue(intrinsic));\
        sheet.replaceSync('');known.clear();sizes.disconnect();boxes.disconnect();document.fonts.removeEventListener('loading',loading);root.removeEventListener('load',loaded,true);",
};

/// Until the script has chosen, a box shows its first child. The script then marks the box
/// `data-exact-fit`. The grid measures natural widths. A vertical box keeps its child's margins
/// inside by establishing an independent formatting context (CSS Box Alignment 3 §5.1).
/// A dialog or a popover is in the viewport and is no version.
pub(crate) const RULE: &str = concat!(
    ":where([data-exact-fit]){contain:inline-size;min-width:0}",
    ":where([data-exact-view-that-fits=vertical]){align-content:start}",
    "[data-exact-view-that-fits]:not([data-exact-fit])>:not(:first-child,dialog,[popover]),",
    "[data-exact-fit]:not([data-exact-fit-measure])>:not([data-exact-fits],dialog,[popover]){display:none!important}",
    "[data-exact-fit-measure]>:not(dialog,[popover]){position:relative!important}",
    "[data-exact-fit-measure='']{display:grid!important;gap:0!important;grid-auto-flow:column!important;grid-auto-columns:max-content!important}",
    "[data-exact-fit-measure='']>:not(dialog,[popover]){grid-area:1/auto!important}",
    "[data-exact-fit-measure=h]{display:flow-root!important}",
);

pub(crate) fn axis(plan: &Plan, node: &NodesRow) -> Option<&'static str> {
    if node.node_type != NodeType::View as u8 {
        return None;
    }
    let row = mode::style(plan, node, StyleId::ViewThatFits)?;
    match crate::plan::literal_string(plan, row.expr)? {
        "horizontal" => Some(""),
        "vertical" => Some("vertical"),
        "horizontal-group" => Some("horizontal-group"),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
