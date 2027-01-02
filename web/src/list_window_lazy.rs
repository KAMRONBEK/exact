//! Lazy virtualized row materialization and same-frame slot recycling helpers.
use crate::list_window::Window;
use crate::plan::Plan;
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{BindingKind, EventKind, NodesId, NodesRow, Opcode};

pub(super) fn classify(
    plan: &Plan,
    arm: exact_plan::ArmsId,
    row: &NodesRow,
    root: usize,
    region: &exact_plan::RegionsRow,
    fragments: bool,
) -> (bool, bool) {
    let parent = Some(NodesId(root as u32));
    // Any deeper descendant must first pass through a child or a region.
    let composite = plan.nodes_at(parent, row.arm).next().is_some()
        || plan
            .regions
            .iter()
            .any(|r| r.parent == parent && r.arm == row.arm);
    let pages = crate::derive::page_view(plan, region.subject).is_some();
    // The same list under the same parent key can see a new parent item or index.
    let item_only_key = own_key(plan.code(region.key));
    let lazy = (composite && (!fragments || item_only_key) || pages && item_only_key)
        && !arm_has_owned(plan, arm);
    (lazy, item_only_key)
}

/// Only a direct field has a height we can read without running the view.
pub(super) fn height_field(plan: &Plan, row: &NodesRow) -> Option<u32> {
    let height = crate::plan::first_style(plan, row, exact_kernel_style::StyleId::Height)?;
    let [item, field] = crate::plan::pair(plan, height.expr)?;
    (item.op == Opcode::LoadItem && item.args[0] == 0 && field.op == Opcode::Field)
        .then_some(field.args[0] as u32)
}

/// Whether a key reads only its own item and index, on either side of a condition.
fn own_key(code: &[u8]) -> bool {
    use exact_core_regions::template::delivered;
    exact_plan::bytecode::instructions(code).all(|step| {
        step.is_ok_and(|i| match i.op {
            Opcode::LoadItem | Opcode::LoadIndex => i.args[0] == 0,
            Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone => true,
            op => delivered::pure(op, i.args[0] as u32),
        })
    })
}

pub(super) fn special(plan: &Plan, node: &NodesRow) -> bool {
    let recyclable = match NodeType::from_wire(node.node_type) {
        Some(NodeType::View | NodeType::Text | NodeType::Pressable | NodeType::Image) => true,
        // A native button keeps no state of its own. Other controls hold a value or a selection.
        Some(NodeType::Control) => {
            crate::projection::nodes::plan_element(plan, node).is_ok_and(|(tag, _)| tag == "button")
        }
        _ => false,
    };
    !recyclable
        || node.handlers.len > 1
        || plan.events(node).any(|event| event != EventKind::Press)
        || crate::active::events::form(plan, node)
        || plan.facts.drawings.admits(plan, node)
        || plan.facts.worlds.admits(plan, node)
        || crate::plan::bindings(plan, node).any(|b| {
            b.kind == BindingKind::Prop
                && (b.id == PropId::Autofocus as u16 || b.id == PropId::Mode as u16)
        })
}

pub(super) fn image(plan: &Plan, node: &NodesRow) -> bool {
    NodeType::from_wire(node.node_type) == Some(NodeType::Image)
        && crate::plan::bindings(plan, node).any(|b| {
            b.kind == BindingKind::Prop
                && b.id == PropId::ImageSource as u16
                && !exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
        })
}

fn arm_has_owned(plan: &Plan, root: exact_plan::ArmsId) -> bool {
    let inside = |arm| plan.arm_path(arm).any(|(id, _)| id == root);
    plan.slots.iter().any(|slot| inside(slot.owner)) || plan.timed_arms().contains(&root)
}

pub(crate) fn lazy_parent(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<exact_plan::ArmsId>,
    has_outlet: bool,
) -> Option<Window> {
    let window = match parent {
        Some(p) if has_outlet && crate::resource::navigation_shell(plan, p) => None,
        Some(p) => crate::list_window::pitch(plan, p),
        None => return crate::list_window::filled(plan, arm).find(|w| w.lazy),
    };
    window.filter(|w| w.lazy)
}

/// Give a recycled element the identity, artwork and styles of its new row.
pub(crate) fn wire_recycling(
    windows: &mut String,
    plan: &Plan,
    census: &crate::census::Census,
    rows: crate::projection::nodes::LiveRows,
) -> Result<(), String> {
    use crate::events::Template;

    if !census.list_windows.recycle {
        return Ok(());
    }
    let artwork = crate::projection::nodes::reused_artwork(plan, rows);
    windows.patch("/*list.artwork*/", artwork)?;
    if plan.facts.mounted_refs {
        windows.after("node._row=row;", "scopedIds.delete(node);")?;
    }
    if crate::commands::selected(plan).focus {
        // The slot is detached. The focus observer indexes its IDs when it rejoins the list.
        windows.after(
            "node._row=row;",
            "if(row.focus)focusRows.set(node,row.focus);else focusRows.delete(node);",
        )?;
    }
    if crate::projection::props::image_aliases(plan) {
        // The new row owns its spelling. A previous row's error cannot trigger a retry.
        windows.before(
            "if(node.getAttribute(name)!==s)",
            "if(name==='$source')continue;if(name==='src')node._source=attrs.$source;",
        )?;
    }
    if !crate::expr::Helper::Custom.needed(plan) {
        return Ok(());
    }
    // A recycled node changes owners even when both rows have a style attribute.
    windows.after(
        "function windowReuse(node,row){",
        "if(node._customAttrs||row.attrs.$css)node.removeAttribute('style');node._customStyle=node._customAttrs=node._row=null;",
    )?;
    let mut step = crate::bindings::custom_step(plan).to_owned();
    if census.sdui_document {
        windows.after("function windowReuse(node,row){", "node._x3st=null;")?;
        if !census.development {
            let write = crate::sdui::publish::ROW_STYLE;
            step.push_str(&format!("if(name==='style'){{{write}continue;}}"));
        }
    }
    windows.after("const value=attrs[name];", &step)
}

#[cfg(test)]
#[path = "list_window_lazy_tests.rs"]
mod tests;
