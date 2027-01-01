//! Lengths that a changing value sets, and the arms around them that never show.
use super::{fixed_value, styles};
use crate::{expr::Scope, plan::Plan};
use exact_plan::ArmsId;
use std::collections::BTreeSet;

pub(crate) fn length(binding: &exact_plan::BindingsRow) -> bool {
    use crate::projection::styles::{disposition, Disposition, Printer};
    binding.kind == exact_plan::BindingKind::Style
        && exact_kernel_style::StyleId::from_bit(binding.id.into())
            .is_some_and(|id| disposition(id) == Disposition::Print(Printer::Length))
}

pub(crate) fn live_length(plan: &Plan, binding: &exact_plan::BindingsRow) -> bool {
    (length(binding)
        || binding.kind == exact_plan::BindingKind::Style && styles::numeric(binding).is_some())
        && crate::active::depends(plan, binding.expr)
}

pub(crate) fn dead_length_arms<'a>(plan: &'a Plan<'_>) -> &'a BTreeSet<ArmsId> {
    use exact_plan::{RegionKind, Value};
    plan.facts.dead_length_arms.get_or_init(|| {
        let mut dead = BTreeSet::new();
        if plan
            .bindings
            .iter()
            .any(|b| live_length(plan, &b) || length(&b) && fixed_value(plan, b.expr).is_some())
        {
            let mut constants = plan.style_probe();
            // Script selection reads these arms. A guard's constant value is independent of both.
            constants.facts.scalar_fallback = false.into();
            constants.facts.dead_length_arms = std::rc::Rc::new(BTreeSet::new().into());
            let scope = Scope::proof_scan();
            for region in &plan.regions {
                let selected = match (
                    region.kind,
                    crate::expr::constant(&constants, region.subject, &scope),
                ) {
                    (RegionKind::When, Some(Value::Bool(test))) => Some(usize::from(!test)),
                    (RegionKind::Each, Some(Value::List(items))) if items.is_empty() => None,
                    (RegionKind::Match, Some(Value::Option(value))) => {
                        Some(usize::from(value.is_none()))
                    }
                    _ => continue,
                };
                dead.extend(
                    region
                        .arms
                        .iter()
                        .enumerate()
                        .filter_map(|(index, arm)| (selected != Some(index)).then_some(arm)),
                );
            }
        }
        dead
    })
}

pub(crate) fn dead_length_site(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    let dead = dead_length_arms(plan);
    !dead.is_empty() && plan.arm_path(node.arm).any(|(arm, _)| dead.contains(&arm))
}

pub(crate) fn reachable_length(plan: &Plan) -> bool {
    use exact_kernel_style::NodeType;
    plan.nodes.iter().any(|node| {
        crate::plan::bindings(plan, &node).any(|b| live_length(plan, &b))
            && !dead_length_site(plan, &node)
            && std::iter::successors(Some(node), |node| {
                crate::mode::parent(plan, node).map(|id| plan.node(id))
            })
            .all(|node| node.node_type != NodeType::Head as u8)
    })
}
