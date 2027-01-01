//! Follow the actions a handler can run before choosing the page's script.
use super::*;
use crate::events::{disposition, passive, Disposition};

/// Visit each action body once, and each argument a caller binds to an action prop.
/// The id belongs to the action. Bound arguments have none.
pub(crate) fn visit_actions(
    plan: &RawPlan,
    pending: Vec<ActionsId>,
    emit: impl FnMut(Option<ActionsId>, Code),
) {
    visit_selected(plan, pending, |_| true, emit);
}

impl Plan<'_> {
    /// Direct calls are already inputs of the bytecode walk. Only a component
    /// callback needs the caller to supply its target.
    pub(crate) fn called_bodies(
        &self,
        actions: impl Iterator<Item = ActionsId>,
        shows: impl Fn(&exact_plan::ComponentUsesRow) -> bool,
    ) -> Vec<Code> {
        if self.component_use_actions.is_empty() {
            return actions.map(|id| self.action(id).body).collect();
        }
        let mut roots = Vec::new();
        visit_selected(self, actions.collect(), shows, |id, body| {
            if id.is_some() {
                roots.push(body);
            }
        });
        roots
    }
}

fn visit_selected(
    plan: &RawPlan,
    mut pending: Vec<ActionsId>,
    shows: impl Fn(&exact_plan::ComponentUsesRow) -> bool,
    mut emit: impl FnMut(Option<ActionsId>, Code),
) {
    let mut seen = BTreeSet::new();
    while let Some(action) = pending.pop() {
        if !seen.insert(action.0) {
            continue;
        }
        if let Some((def, slot)) = plan.component_action_prop(action) {
            let frames = plan.component_use_frames.iter().filter(|f| {
                let call = plan.component_use(f.use_id);
                call.def == def && shows(call)
            });
            for id in frames.filter_map(|f| f.action_args.iter().nth(slot as usize)) {
                let passed = plan.component_use_action(id);
                for arg in passed.curried.iter() {
                    emit(None, plan.arg(arg).expr);
                }
                pending.push(passed.target);
            }
        } else {
            let body = plan.action(action).body;
            emit(Some(action), body);
            let bytes = plan.code(body);
            if bytes.contains(&(Opcode::CallActionProp as u8)) {
                let calls = exact_plan::bytecode::instructions(bytes).map(Result::unwrap);
                pending.extend(
                    calls
                        .filter(|i| i.op == Opcode::CallActionProp)
                        .map(|i| ActionsId(i.args[0] as u32)),
                );
            }
        }
    }
}

fn empty(plan: &RawPlan, handler: &HandlersRow) -> bool {
    // Evaluating an argument can fail, whether the handler or a caller bound it.
    if handler.args.len != 0 {
        return false;
    }
    let returns = |body: Code| body.len == 1 && plan.code_at(body) == [Opcode::Return as u8];
    if plan.component_action_prop(handler.action).is_none() {
        return returns(plan.action(handler.action).body);
    }
    let mut found = false;
    let mut empty = true;
    visit_actions(plan, vec![handler.action], |id, body| {
        found |= id.is_some();
        empty &= id.is_some() && returns(body);
    });
    found && empty
}

pub(crate) fn omit_inert(plan: &mut RawPlan) {
    if plan.handlers.is_empty() {
        return;
    }
    let mut omitted = None;
    for node in plan.nodes.iter() {
        for id in node.handlers.iter() {
            let h = plan.handler(id);
            let omit = match disposition(h.event) {
                Disposition::Inert => true,
                Disposition::Refused(_) => false,
                Disposition::Lowered(row) => passive(plan, &node, h.event, row) && empty(plan, h),
            };
            if omit {
                let mask = omitted.get_or_insert_with(|| vec![false; plan.handlers.len()]);
                mask[id.0 as usize] = true;
            }
        }
    }
    let Some(omitted) = omitted else { return };
    // Map both ends of each node's handler range into the compacted table.
    let mut offsets = Vec::with_capacity(plan.handlers.len() + 1);
    let mut kept = 0;
    plan.handlers.retain(|_| {
        let keep = !omitted[offsets.len()];
        offsets.push(kept);
        kept += u32::from(keep);
        keep
    });
    offsets.push(kept);
    for node in plan.nodes.to_mut() {
        let range = &mut node.handlers;
        let start = offsets[range.start as usize];
        range.len = offsets[(range.start + range.len) as usize] - start;
        range.start = start;
    }
}
