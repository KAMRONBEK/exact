//! Scalar leaves update through the same prepared rows and DOM patcher.
use crate::control_emission::select;
use crate::events::Template;
use crate::{active, plan::Plan, projection::props};
use exact_kernel_style::PropId;
use exact_plan::{BindingKind, NodesId, Opcode, TypeKind};
use std::collections::BTreeSet;

// Only link the incremental text writer if a text binding reads a slot
// behind an editable textarea, including through a derive.
pub(crate) fn text_preview(plan: &Plan) -> bool {
    use crate::projection::nodes;
    let visible = |n: &exact_plan::NodesRow| crate::regions::included(plan, n.parent, n.arm);
    let drafts = plan
        .view_nodes()
        .filter(|(_, n)| visible(n) && nodes::textarea(plan, n) && nodes::reads_control(plan, n))
        .filter_map(|(site, _)| props::binding(plan, site, PropId::Value))
        .flat_map(|b| crate::derive::dependencies(plan, b.expr))
        .collect::<BTreeSet<_>>();
    !drafts.is_empty()
        && plan
            .view_nodes()
            .filter(|(_, n)| visible(n))
            .filter_map(|(site, _)| props::binding(plan, site, PropId::Text))
            .any(|b| !crate::derive::dependencies(plan, b.expr).is_disjoint(&drafts))
}

// A flat leaf can retain the value in its row alone when both caches
// have exactly the same inputs. A narrower projection keeps its own entry.
pub(crate) fn row_covers_value(
    plan: &Plan,
    scope: &crate::expr::Scope,
    site: NodesId,
    binding: &exact_plan::BindingsRow,
) -> Result<bool, String> {
    if !scope.flat
        || scope.direct_rows
        || plan.facts.development
        || !plan.facts.binding_graph.get()
        || binding.kind != BindingKind::Prop
        || !matches!(
            PropId::from_wire(binding.id),
            Some(PropId::Text | PropId::Value)
        )
        || !plan.resources.is_empty()
        || !slots(plan).is_empty()
        || crate::mode::retained(plan)
        || plan.node(site).arm.is_some()
        || !matches!(plan.children(Some(site), None), ([], []))
    {
        return Ok(false);
    }
    let value = crate::derive::inputs(plan, binding.expr, scope)?;
    let row = crate::bindings::node_inputs(plan, site).collect();
    Ok(!value.is_empty() && value == crate::bindings::inputs(plan, row, scope)?)
}

pub(crate) fn flat_controls(plan: &Plan) -> bool {
    plan.router.is_none()
        && plan.fetches.is_empty()
        && plan.resources.is_empty()
        && plan.mutations.is_empty()
        && plan.derives.is_empty()
        && plan.timers.is_empty()
        && plan.slots.iter().all(|s| s.owner.is_none())
        && !plan
            .regions
            .iter()
            .any(|r| r.kind == exact_plan::RegionKind::Each)
        && crate::projection::nodes::controlled(plan)
        && plan.nodes.iter().enumerate().any(|(site, node)| {
            node.node_type == exact_kernel_style::NodeType::Control as u8
                && !crate::projection::nodes::needs_control(plan, site, &node)
        })
}
pub(crate) fn slots<'a>(plan: &'a Plan) -> &'a BTreeSet<u32> {
    plan.facts.leaf_slots.get_or_init(|| {
        let flat = flat_controls(plan);
        let mut eligible = active::writable(plan)
            .iter()
            .copied()
            .filter(|id| {
                let slot = &plan.slots[*id as usize];
                slot.owner.is_none()
                    && (plan.type_(slot.ty).kind == TypeKind::String
                        || flat
                            && matches!(
                                plan.type_(slot.ty).kind,
                                TypeKind::Bool | TypeKind::Number
                            ))
            })
            .collect::<BTreeSet<_>>();
        let mut observed = BTreeSet::new();
        let mut exclude = |reads: BTreeSet<u32>| {
            for id in reads {
                eligible.remove(&id);
            }
        };
        // A split page without binding scopes redraws its rows. Copies on that page
        // need not disable leaf updates for a loop confined to another page.
        let lists = std::cell::LazyCell::new(|| {
            plan.regions
                .iter()
                .filter(|region| region.kind == exact_plan::RegionKind::Each)
                .map(|region| crate::regions::one_page(plan, region.arm))
                .collect::<BTreeSet<_>>()
        });
        let may_link = |arm| {
            !plan.facts.tx_split
                || crate::bindings::app_needs_instances(plan)
                || crate::regions::one_page(plan, arm)
                    .is_none_or(|name| lists.contains(&None) || lists.contains(&Some(name)))
        };
        for (id, node) in plan.nodes.iter().enumerate() {
            // List styling copies each immediate row before the DOM attaches it.
            let copied = crate::grouped::copied(plan, id)
                || crate::mode::parent(plan, &node).is_some_and(|parent| {
                    let site = parent.0 as usize;
                    props::binding(plan, site, PropId::Virtualized)
                        .is_some_and(|b| crate::list_window::styles_rows(plan, site, b))
                });
            let leaf = matches!(plan.children(Some(NodesId(id as u32)), node.arm), ([], []));
            let repeated = plan.repeated(node.arm);
            for binding in crate::plan::bindings(plan, &node) {
                let reads = active::access(plan, binding.expr, Opcode::LoadSlot);
                if repeated {
                    observed.extend(reads.iter().copied());
                } else if flat {
                    observed.extend(reads.iter().copied().filter(|id| {
                        matches!(
                            plan.type_(plan.slots[*id as usize].ty).kind,
                            TypeKind::Bool | TypeKind::Number
                        )
                    }));
                }
                let body = exact_plan::bytecode::instructions(plan.code(binding.expr))
                    .map(Result::unwrap)
                    .filter(|i| i.op != Opcode::Return)
                    .collect::<Vec<_>>();
                let direct = body.first().is_some_and(|i| i.op == Opcode::LoadSlot)
                    && (body.len() == 1
                        || flat
                            && body.len() == 2
                            && body[1].op == Opcode::Call
                            && body[1].args[0] == exact_plan::Stdlib::ToString as u64);
                let plain = binding.kind == BindingKind::Prop
                    && match PropId::from_wire(binding.id) {
                        Some(PropId::Text | PropId::Value) => true,
                        Some(PropId::Checked | PropId::AccessibilityChecked) => flat,
                        _ => false,
                    };
                if !leaf || !direct || !plain || copied && may_link(node.arm) {
                    exclude(reads);
                }
            }
            for argument in crate::drawing::codes(plan, &node) {
                exclude(active::access(plan, argument, Opcode::LoadSlot));
            }
        }
        for region in &plan.regions {
            exclude(active::access(plan, region.subject, Opcode::LoadSlot));
            exclude(active::access(plan, region.key, Opcode::LoadSlot));
        }
        eligible.retain(|id| observed.contains(id));
        eligible
    })
}
/// Whether the script updates leaves. The pages of a split share the answer.
pub(crate) fn enabled(plan: &Plan) -> bool {
    !crate::viewport_list::enabled(plan)
        && crate::bindings::scoped(plan)
        && !row_slots(plan).is_empty()
}
/// Whether the rows of this view leave a slot to its leaves. A view that gets leaf updates only
/// because another page needs them still redraws its rows.
pub(crate) fn left_to_leaves(plan: &Plan, slot: u32) -> bool {
    enabled(plan)
        && plan.facts.own_instances.get().is_none_or(|own| *own)
        && row_slots(plan).contains(&slot)
}
/// The slots that some page leaves to its leaves. A row that several pages show must be a leaf on
/// all of them or on none. If one of them would redraw it, the slots of such rows stay out.
fn row_slots<'a>(plan: &'a Plan) -> &'a BTreeSet<u32> {
    plan.facts.leaf_row_slots.get_or_init(|| {
        let mut left = slots(plan).clone();
        let agree = |plan| {
            crate::bindings::app_needs_instances(plan) || crate::regions::every_page_lists(plan)
        };
        if plan.facts.tx_split && !left.is_empty() && !agree(plan) {
            let shared = plan.nodes.iter();
            for node in shared.filter(|node| crate::regions::one_page(plan, node.arm).is_none()) {
                for binding in crate::plan::bindings(plan, &node) {
                    let read = active::access(plan, binding.expr, Opcode::LoadSlot);
                    left.retain(|slot| !read.contains(slot));
                }
            }
        }
        left
    })
}
pub(crate) fn indices(plan: &Plan, codes: &[exact_plan::Code]) -> Vec<usize> {
    if !enabled(plan) {
        return vec![];
    }
    let read = codes
        .iter()
        .flat_map(|code| active::access(plan, *code, Opcode::LoadSlot))
        .collect::<BTreeSet<_>>();
    read.into_iter()
        .filter(|id| left_to_leaves(plan, *id))
        .map(|id| {
            crate::resource::slots(plan)
                .binary_search(&id)
                .expect("a read scalar is reached")
        })
        .collect()
}
pub(crate) fn turn(plan: &Plan, mut source: String) -> Result<String, String> {
    if enabled(plan) {
        source.before("patch(r,prepared);", "leafCommit();")?;
        source.patch(
            "/*turn.validate*/prepared=view();",
            "/*turn.validate*/prepared=leafPrepare(saved.slots,view);",
        )?;
    }
    Ok(source)
}
pub(crate) fn wire(plan: &Plan, mut script: String) -> Result<String, String> {
    if enabled(plan) {
        script.after("node._row=row;", "leafAttach(node,row);")?;
    }
    Ok(script)
}

pub(crate) fn runtime(plan: &Plan) -> String {
    if !enabled(plan) {
        return String::new();
    }
    let facts = &plan.facts;
    let reached = crate::resource::slots(plan);
    let inputs = crate::resource::comma(
        row_slots(plan)
            .iter()
            .map(|id| reached.binary_search(id).unwrap()),
    );
    let pages = !plan.resource_pages.is_empty() && crate::list_window::enabled(plan);
    let journal = facts.cache_journal.get();
    let runtime = select(
        include_str!("leaf-updates.js"),
        &[
            ("work", facts.development),
            ("reuse", crate::mode::changing(plan)),
            // Window stubs have no leaf bindings. Only their mounted rows do.
            ("pages", pages),
            ("flat", facts.flat_view.get()),
            ("shaped", crate::shapes::shared(plan)),
            // Every view produces a fresh outer array. Only cached child arrays need links.
            ("journal", journal),
            // Restoring a reused parent skips leaves painted directly on their mounted nodes.
            ("blur", journal && facts.route_blur.get()),
        ],
    );
    format!("const leafInputs=[{inputs}];{runtime}")
}
#[cfg(test)]
#[path = "leaf_updates_tests.rs"]
mod tests;
