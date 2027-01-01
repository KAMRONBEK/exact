//! A boolean field known at publication can select a view arm.
use crate::plan::{direct, pair};
use exact_plan::{
    builder::{PlanBuilder, GUARDS},
    Code, Opcode, Plan, RegionKind, Value,
};

// Component properties compile to chains of derive reads. Follow just those
// aliases, then require one field of a resource whose lifetime was proved fixed.
fn resource_field(plan: &Plan, mut code: Code) -> Option<(usize, usize)> {
    for _ in 0..=plan.derives.len() {
        if let Some(op) = direct(plan, code) {
            (op.op == Opcode::LoadDerive).then_some(())?;
            code = plan.derives[op.args[0] as usize].body;
        } else {
            let [source, field] = pair(plan, code)?;
            return (source.op == Opcode::LoadResource && field.op == Opcode::Field)
                .then_some((source.args[0] as usize, field.args[0] as usize));
        }
    }
    None
}

fn answer(plan: &Plan, code: Code, selected: &[bool]) -> Option<bool> {
    let (resource, field) = resource_field(plan, code)?;
    selected[resource].then_some(())?;
    let row = &plan.resources[resource];
    let Value::Record(fields) = Value::from_bytes(plan.bytes(row.initial)).ok()? else {
        return None;
    };
    fields.get(field)?.as_bool()
}

// This fact is constant only for a browser document. The shared snapshot
// also feeds native hosts, where the same field is live.
pub(crate) fn browser_branch(plan: &Plan, subject: Code) -> Option<usize> {
    branch(plan, subject).or_else(|| {
        let (resource, index) = resource_field(plan, subject)?;
        let row = &plan.resources[resource];
        (plan.str(row.source) == exact_plan_analysis::viewport::SOURCE).then_some(())?;
        let field = plan.field(plan.type_(row.ty).fields.iter().nth(index)?);
        (plan.str(field.name) == "arrangementAvailable"
            && plan.type_(field.ty).kind == exact_plan::TypeKind::Bool)
            .then_some(1)
    })
}

// Keep the compiler's arm and site identities for cold settlement, scoped
// bindings and diagnostics. The reserved derive carries the decision with the
// specialized plan through the evaluator and the separate document projections.
pub(crate) fn mark(b: &mut PlanBuilder, selected: &[bool]) -> Vec<(usize, Code)> {
    let decided: Vec<_> = b
        .plan()
        .regions
        .iter()
        .enumerate()
        .filter(|(_, row)| row.kind == RegionKind::When)
        .filter_map(|(id, row)| answer(b.plan(), row.subject, selected).map(|test| (id, test)))
        .collect();
    guards(b, decided)
}

/// The subject that carries each decision.
pub(crate) fn guards(b: &mut PlanBuilder, decided: Vec<(usize, bool)>) -> Vec<(usize, Code)> {
    let mut codes = [None, None];
    decided
        .into_iter()
        .map(|(id, test)| {
            let code = codes[usize::from(test)].get_or_insert_with(|| b.guard(test));
            (id, *code)
        })
        .collect()
}

pub(crate) fn branch(plan: &Plan, subject: Code) -> Option<usize> {
    let op = direct(plan, subject)?;
    (op.op == Opcode::LoadDerive).then_some(())?;
    let derive = &plan.derives[op.args[0] as usize];
    GUARDS.contains(&plan.str(derive.name)).then_some(())?;
    let op = direct(plan, derive.body)?;
    (op.op == Opcode::Bool).then_some(usize::from(op.args[0] == 0))
}
