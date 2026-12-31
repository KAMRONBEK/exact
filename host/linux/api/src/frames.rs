//! What each `iframe` of a GTK window shows (LLP 1231.000 D20).
use super::{App, Plan};
use exact_core_link::reader::{self, Web};
use exact_core_plan::{frame_veto, vocab::PropId, BindingKey};
use exact_plan::EventKind::{Close, Load, Message, Navigate};
use std::{collections::BTreeMap, path::Path};

pub(super) const REFUSAL: &str = "This Linux window has no `iframe`. An app has none with a collection, an account, Rust packages or queries, live activities, build facts, signed updates, server regions or a game. Remove it from the Linux entry.";

/// The packed header holds these files, so together they stay small.
const BYTES: usize = 4 * 1024 * 1024;

/// Whether a plan has an `iframe`. Only some presenters link the code for it.
pub fn iframe(plan: &Plan) -> bool {
    reader::selected(plan)
}

/// Whether the action of a web page answers its steps in this way: `Some(true)` refuses each of them,
/// and `None` can refuse one once it has run.
pub(super) fn answers(plan: &Plan, veto: Option<bool>) -> bool {
    let mut nodes = plan.nodes.iter();
    nodes.any(|node| reader::web_page(plan, &node) && frame_veto(plan, node) == veto)
}

/// Whether a page keeps cookies and storage, which the folder of the app holds.
pub(super) fn keeps(plan: &Plan) -> bool {
    let mut sandboxes = plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::Sandbox))
        .filter_map(|b| b.direct_text(plan));
    sandboxes.any(|s| s.split_ascii_whitespace().any(|t| t == "allow-same-origin"))
}

/// Refuse a command that moves a page in an app that has none.
pub(super) fn check_moves(plan: &Plan) -> Result<(), String> {
    let moves = |name: &str, _| matches!(name, "navigate" | "traverseHistory" | "stopLoading");
    if exact_core_plan::any_command(plan, moves) && !reader::web_pages(plan) {
        return Err("`navigate`, `traverseHistory` and `stopLoading` move an `iframe` that shows a web page on Linux. This app has none. Give the `iframe` an address that starts with https:// as its first page.".into());
    }
    Ok(())
}

pub(super) fn shows(app: &App) -> bool {
    let window = match app.payload {
        None => true,
        #[cfg(feature = "script")]
        Some(super::Payload::Script(_)) => true,
        #[cfg(feature = "documents")]
        Some(super::Payload::Documents(..)) => true,
        Some(_) => false,
    };
    window && app.world.is_none() && app.regions.is_none()
}

pub(super) fn documents(plan: &Plan, root: &Path) -> Result<BTreeMap<u32, String>, String> {
    let web = Web {
        allows: &["allow-same-origin", "allow-forms", "allow-popups"],
        moves: true,
    };
    let events = &[Load, Message, Close, Navigate];
    let documents = reader::documents(plan, root, false, "Linux", events, Some(web))?;
    if documents.iter().map(|(_, html)| html.len()).sum::<usize>() > BYTES {
        return Err("The HTML files of a Linux app's `iframe` elements hold at most 4 MB.".into());
    }
    let each = documents.into_iter();
    Ok(each.map(|(site, html)| (site as u32, html)).collect())
}
