//! What data can give the plan's elements (LLP 1047.003 D1).

use super::{decides_tag, literal};
use exact_kernel::{NodeType, PropId, StyleId};
use exact_plan::{BindingKind, Plan};
use exact_web::host::template::{attributes_by_data, tags_by_data};
use std::collections::BTreeSet;

/// A folded anchor query in a plain inset row still requires a runtime effect to journal its refusal.
pub(crate) fn binding_literal(
    plan: &Plan,
    b: &exact_plan::BindingsRow,
) -> Option<exact_plan::Value> {
    literal(plan, plan.code(b.expr)).filter(|v| {
        b.kind != BindingKind::Style
            || !StyleId::from_bit(b.id as u32)
                .zip(v.as_str())
                .is_some_and(|(row, text)| {
                    exact_kernel::position_try::anchor::refuses_bound(row, text)
                })
    })
}

/// Page-style tokens for every tag a bound prop can select and every attribute
/// the web host can derive from a bound row. The build keeps their CSS whether
/// the Bun renderer or the Rust renderer writes the page (LLP 1047.003 D1).
pub fn bound_tokens(plan: &Plan) -> BTreeSet<String> {
    let mut tokens = BTreeSet::new();
    for node in plan.nodes.iter() {
        let Some(node_type) = NodeType::from_wire(node.node_type) else {
            continue;
        };
        let mut bound = false;
        for row in node.bindings.iter().map(|b| plan.binding(b)) {
            if !matches!(row.kind, BindingKind::Prop | BindingKind::Style)
                || binding_literal(plan, &row).is_some()
            {
                continue;
            }
            bound = true;
            if row.kind != BindingKind::Prop {
                continue;
            }
            if let Some(prop) = PropId::from_wire(row.id).filter(|p| {
                decides_tag(plan, &node, *p)
                    || matches!(
                        p,
                        PropId::AccessibilityRole | PropId::AccessibilityHeadingLevel
                    )
            }) {
                tokens.extend(
                    tags_by_data(node_type, prop)
                        .iter()
                        .map(|t| format!("t:{t}")),
                );
            }
        }
        if bound {
            tokens.extend(
                attributes_by_data(node_type)
                    .into_iter()
                    .map(|a| format!("a:{}", a.to_lowercase())),
            );
        }
    }
    tokens
}

/// A bound `popover` is no prop of the static tree, where the node's implied
/// position is therefore written as any box's: `css` with it as a popover's
/// (exact-web `as_popover_position`). `positioned`: its author wrote one.
pub(super) fn popover_position(
    plan: &Plan,
    node: &exact_plan::NodesRow,
    positioned: bool,
    css: &mut String,
) {
    let binds = node.bindings.iter().map(|b| plan.binding(b)).any(|b| {
        b.kind == BindingKind::Prop
            && b.id == PropId::Popover as u16
            && literal(plan, plan.code(b.expr)).is_none()
    });
    if binds && !positioned {
        *css = exact_web::host::template::as_popover_position(css);
    }
}
