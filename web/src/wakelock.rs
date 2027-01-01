//! A visible page shares one screen wake lock across its displayed holders (LLP 1172.008.001 D2).

use crate::{plan::Plan, projection::props, scroll_start::BoxScript};
use exact_kernel_style::PropId;

pub(crate) const ATTRIBUTE: &str = "data-exact-wakelock";

// A development build can keep a read of a derive even when its value is fixed.
pub(crate) fn constant(plan: &Plan, site: usize) -> Option<String> {
    props::constant(plan, site, PropId::Wakelock, true)
}

pub(crate) fn live(plan: &Plan, site: usize, value: &str) -> String {
    match constant(plan, site).as_deref() {
        Some("none") => String::new(),
        Some("screen") => format!(r#"'{ATTRIBUTE}':"screen""#),
        _ => format!("'{ATTRIBUTE}':({value})==='screen'?'screen':null"),
    }
}

pub(crate) const SCRIPT: BoxScript = BoxScript {
    attribute: ATTRIBUTE,
    source: include_str!("wakelock.js"),
    holds: |plan, site, _| {
        props::has_prop(plan, site, PropId::Wakelock)
            && constant(plan, site).as_deref() != Some("none")
    },
    added: "",
    ended: "document.removeEventListener('visibilitychange',settle);\
            document.removeEventListener('fullscreenchange',settle);\
            root.removeEventListener('toggle',settle,true);\
            window.removeEventListener('resize',settle);changes.disconnect();release();",
};
