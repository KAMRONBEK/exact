//! Expressions over local state, rows and streams use the shared Android session linker.
use exact_plan::{
    bytecode, Code, EventKind, Opcode, Plan, RegionKind, ResourcesRow, SlotsId, Stdlib, StrId,
    TypeKind,
};

#[derive(PartialEq)]
enum Body {
    Initializer,
    Read,
    Argument,
    Action,
}

fn supports(plan: &Plan, code: Code, body: Body) -> bool {
    use Opcode::*;
    let mut reads = false;
    let streams = !plan.resources.is_empty() && body != Body::Initializer;
    for step in bytecode::instructions_of(plan.code_at(code)) {
        let Ok(step) = step else { return false };
        match step.op {
            Number | Bool | Str | Return => {}
            List | Neg if body == Body::Initializer => {}
            LoadParam | List | Record | Field | None if body == Body::Action => {}
            Command if body == Body::Action => {
                let name = plan.str(StrId(step.args[0] as u32));
                if !exact_plan::SOUND_COMMANDS.contains(&name) {
                    return false;
                }
            }
            LoadResource if streams => reads = true,
            // A stream has no value until its first event.
            None | Some | Unwrap | Field | Jump | JumpIfNone | JumpIfFalse if streams => {}
            BindLocal | LoadLocal | DropLocal | Pop if streams => {}
            LoadItem if body == Body::Read => reads = true,
            LoadSlot if body != Body::Initializer => reads = true,
            Add | Sub | Eq | Ne | Lt | Le | Gt | Ge | Not | Concat => {}
            Call if step.args[0] == Stdlib::ToString as u64 => {}
            Call if streams && step.args[0] == Stdlib::Concat as u64 => {}
            StoreSlot if body == Body::Action => {}
            _ => return false,
        }
    }
    body != Body::Read || reads
}

pub(super) fn local_read(plan: &Plan, code: Code) -> bool {
    supports(plan, code, Body::Read)
}

pub(super) fn slot_read(plan: &Plan, code: Code, kind: TypeKind) -> bool {
    exact_core_plan::direct(&plan.code_at(code), Opcode::LoadSlot)
        .is_some_and(|id| plan.type_(plan.slot(SlotsId(id)).ty).kind == kind)
}

/// Whether `rows`, the `event_streams` that a build carries, has this resource.
pub(super) fn stream(plan: &Plan, resource: &ResourcesRow, rows: &str) -> bool {
    let name = plan.str(resource.name);
    rows.lines().any(|row| row.split(' ').next() == Some(name))
        && (resource.args.iter().chain(resource.gate.iter()))
            .all(|id| supports(plan, plan.arg(id).expr, Body::Argument))
}

pub(super) fn supported(plan: &Plan) -> bool {
    if plan.has_restoration_state() {
        return false;
    }
    plan.slots.iter().all(|s| {
        !s.persist && !s.late && s.owner.is_none() && supports(plan, s.init, Body::Initializer)
    }) && plan.actions.iter().all(|a| {
        a.params.len <= 1
            && a.params.iter().all(|id| {
                matches!(
                    plan.type_(plan.param(id).ty).kind,
                    TypeKind::String | TypeKind::Record
                )
            })
            && supports(plan, a.body, Body::Action)
    }) && plan.handlers.iter().all(|h| {
        let param = plan
            .action(h.action)
            .params
            .iter()
            .next()
            .map(|id| plan.type_(plan.param(id).ty).kind);
        h.args.is_empty()
            && matches!(
                (h.event, param),
                (EventKind::Press, None | Some(TypeKind::Record))
                    | (EventKind::Submit, None)
                    | (EventKind::Input, Some(TypeKind::String))
            )
    }) && plan
        .regions
        .iter()
        .zip(plan.component_regions())
        .all(|(r, component)| {
            component
                || match r.kind {
                    RegionKind::When => local_read(plan, r.subject),
                    RegionKind::Each => {
                        slot_read(plan, r.subject, TypeKind::List)
                            && bytecode::instructions_of(plan.code_at(r.key))
                                .map(|step| step.ok().map(|s| (s.op, s.args[0])))
                                .eq([Some((Opcode::LoadItem, 0)), Some((Opcode::Return, 0))])
                    }
                    _ => false,
                }
        })
}
