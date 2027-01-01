//! The popovers that a button opens: menus, and panels that hold any content (LLP 1231.000).
use exact_core_plan::{has_role_token, node_bindings, BindingKey};
use exact_plan::{NodesRow, Plan};
use exact_schema::{NodeType, PropId};

/// Whether this build can refuse or admit a panel by name. One without either feature refuses it as
/// a menu that lacks its role, and pays nothing for panels.
const KNOWN: bool = cfg!(any(feature = "context-menus", feature = "queries"));

pub(super) const REPAIR: &str = match KNOWN {
    true => "On Linux, give a popover an `id` and a literal `popover=\"auto\"` or `popover=\"manual\"`, and name it in the `popovertarget` of a button. A menu needs `role=\"menu\"` and `popover=\"auto\"`. A hint opens from an element whose `interestfor` names it. To close either, use `popovertargetaction=\"hide\"`.",
    false => "Linux needs automatic menus with a button target and toggle or hide action",
};

pub(super) const REFUSAL: &str = "This Linux window shows menus and hints but no other popover. An app has no popover panels with live activities, server regions or a game, or with signed updates unless it has `dataActor` or compiled app code such as `app.rs`. Show the content in the page, or give a list of actions `role=\"menu\"`.";

#[derive(PartialEq)]
enum Kind {
    Menu,
    Hint,
    Panel { literal: bool },
}

fn kind(plan: &Plan, node: &NodesRow) -> Option<Kind> {
    let bound = |prop| node_bindings(plan, node).find(|b| b.is_prop(prop));
    let popover = bound(PropId::Popover)?;
    let role = bound(PropId::AccessibilityRole).map(|b| b.direct_text(plan));
    let mode = popover.direct_text(plan);
    Some(match role {
        Some(Some(role)) if has_role_token(role, "menu") => Kind::Menu,
        Some(Some(role)) if has_role_token(role, "tooltip") => Kind::Hint,
        _ if mode == Some("hint") => Kind::Hint,
        // The role decides which keys a popover takes, so the build has to know it.
        _ => Kind::Panel {
            literal: role != Some(None) && matches!(mode, Some("auto" | "manual")),
        },
    })
}

/// Whether some popover is neither a menu nor a hint. Only some presenters link the code for it.
pub fn panels(plan: &Plan) -> bool {
    if !KNOWN {
        return false;
    }
    let mut nodes = plan.nodes.iter();
    nodes.any(|n| matches!(kind(plan, &n), Some(Kind::Panel { .. })))
}

/// Whether a button can open this popover, which no `interestfor` names.
pub(super) fn opens(plan: &Plan, node: &NodesRow, ty: NodeType) -> bool {
    let bound = |prop| node_bindings(plan, node).find(|b| b.is_prop(prop));
    let auto = || bound(PropId::Popover).and_then(|b| b.direct_text(plan)) == Some("auto");
    matches!(ty, NodeType::View | NodeType::ScrollView)
        && bound(PropId::Id).is_some()
        && match KNOWN.then(|| kind(plan, node)).flatten() {
            Some(Kind::Menu) => auto(),
            Some(Kind::Panel { literal }) => literal,
            Some(Kind::Hint) => false,
            None => {
                let role = bound(PropId::AccessibilityRole);
                let role = role.and_then(|b| b.direct_text(plan));
                role.is_some_and(|role| has_role_token(role, "menu")) && auto()
            }
        }
}
