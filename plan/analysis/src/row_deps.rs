//! Static dependencies of row expressions and their executable derives.

use exact_plan::{
    bytecode::instructions_of, ArmsId, Code, Opcode, Plan, RegionKind, RegionsId, Stdlib,
};
use std::collections::BTreeSet;

/// One input a settlement body reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Input {
    /// A root or row-owned state slot.
    Slot(usize),
    /// A settled derive value.
    Derive(usize),
    /// A resource's settled value.
    Resource(usize),
    /// A resource's pending flag.
    PendingResource(usize),
    /// A mutation's pending flag and failure state.
    PendingMutation(usize),
    /// A resource's failure state.
    FailedResource(usize),
    /// The evaluation clock.
    Clock,
}

/// A region body's dependencies outside its own row item and position.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RowDependencies {
    /// Plan inputs read by the expressions that [`row_dependencies`] visits.
    pub inputs: Vec<Input>,
    /// Enclosing frames, excluding the row itself (bit 63 includes every greater depth).
    pub outer_frames: u64,
    /// A read failed to decode, lacked a frame or depended on page status.
    pub opaque: bool,
}

// Resolve the read in the expression's own frame before counting from the
// row's parent. Frames within the row contribute no external dependency.
fn outer_bit(
    plan: &Plan,
    parent: Option<ArmsId>,
    reader: Option<ArmsId>,
    depth: usize,
) -> Option<u64> {
    let mut target = reader?;
    for _ in 0..depth {
        target = plan.region(plan.arm(target).region).arm?;
    }
    Some(
        plan.frame_cut(parent, Some(target))
            .map_or(0, |d| 1 << d.min(63)),
    )
}

/// Collect reads in row bindings, surface arguments, nested region subjects
/// and nested row keys. Follow executable derives in their declaring frames.
/// The scan stops at compiled component calls and skips state initializers
/// and event handler arguments.
pub fn row_dependencies(plan: &Plan, region: RegionsId) -> RowDependencies {
    let row = plan.region(region);
    let mut inputs = BTreeSet::new();
    let mut outer_frames = 0;
    let mut opaque = false;
    let mut seen = BTreeSet::new();
    let mut bodies = Vec::new();
    let mut scan = |code: Code, arm: Option<ArmsId>| {
        bodies.push((code, arm));
        while let Some((code, arm)) = bodies.pop() {
            for inst in instructions_of(plan.code_at(code)) {
                let Ok(inst) = inst else {
                    opaque = true;
                    continue;
                };
                let idx = inst.args[0] as usize;
                let input = match inst.op {
                    Opcode::LoadSlot => Input::Slot(idx),
                    Opcode::LoadDerive => {
                        if let Some(derive) = plan.unsettled_body(idx as u32) {
                            if plan.frame_cut(arm, derive.owner).is_none() {
                                opaque = true;
                            } else if seen.insert(idx) {
                                bodies.push((derive.body, derive.owner));
                            }
                            continue;
                        }
                        Input::Derive(idx)
                    }
                    Opcode::LoadResource | Opcode::CurrentResource => Input::Resource(idx),
                    Opcode::PendingResource => Input::PendingResource(idx),
                    Opcode::FailedResource | Opcode::FailureResource => Input::FailedResource(idx),
                    Opcode::PendingMutation | Opcode::FailedMutation | Opcode::FailureMutation => {
                        Input::PendingMutation(idx)
                    }
                    // A tail can change without changing the head or the page list.
                    Opcode::HasMoreResource
                    | Opcode::CappedResource
                    | Opcode::PendingMoreResource
                    | Opcode::FailedMoreResource
                    | Opcode::FailureMoreResource => {
                        opaque = true;
                        continue;
                    }
                    Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                        match outer_bit(plan, row.arm, arm, idx) {
                            Some(bit) => outer_frames |= bit,
                            None => opaque = true,
                        }
                        continue;
                    }
                    Opcode::Call
                        if Stdlib::from_wire(idx as u8) == Some(Stdlib::PerformanceNow) =>
                    {
                        Input::Clock
                    }
                    _ => continue,
                };
                inputs.insert(input);
            }
        }
    };

    // Every child has its parent's arm. Walking arms also counts branches
    // that introduce a frame without binding a value.
    let inside = |arm| {
        row.arms
            .iter()
            .any(|root| plan.frame_cut(arm, Some(root)).is_some())
    };
    for node in plan.nodes.iter().filter(|n| inside(n.arm)) {
        for binding in node.bindings.iter() {
            scan(plan.binding(binding).expr, node.arm);
        }
        if let Some(surface) = node.surface {
            for arg in plan.surface(surface).args.iter() {
                scan(plan.surface_arg(arg).expr, node.arm);
            }
        }
    }
    for nested in plan.regions.iter().filter(|r| inside(r.arm)) {
        scan(nested.subject, nested.arm);
        if nested.kind == RegionKind::Each {
            scan(nested.key, nested.arms.iter().next());
        }
    }

    RowDependencies {
        inputs: inputs.into_iter().collect(),
        outer_frames,
        opaque,
    }
}

#[cfg(test)]
mod tests;
