//! Follow the strings that can reach a binding, including through state writes.
use super::{calc, StyleId};
use exact_plan::{
    bytecode::{
        stack::{Detail, Input, StackTypes},
        Instruction,
    },
    ArmsId, Code, Opcode as Op, Plan, Stdlib, StrId, TypeKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Binding,
    Arm(Option<ArmsId>),
    Action(usize),
}

fn binding_arm(plan: &Plan, index: usize) -> Option<ArmsId> {
    plan.nodes
        .iter()
        .find(|n| n.bindings.iter().any(|b| b.0 as usize == index))?
        .arm
}

impl Scope {
    fn read(self, plan: &Plan, index: usize, step: Instruction, depth: usize) -> Option<Input> {
        let load = |op, id: u32| {
            Some(Input::Declared(match op {
                Op::LoadSlot => plan.slots.get(id as usize)?.ty,
                Op::LoadDerive => plan.derives.get(id as usize)?.ty,
                Op::LoadResource => plan.resources.get(id as usize)?.ty,
                _ => return None,
            }))
        };
        let id = step.args[0] as u32;
        match step.op {
            Op::LoadItem | Op::LoadBound => {
                let arm = match self {
                    Self::Arm(arm) => arm,
                    Self::Binding => binding_arm(plan, index),
                    Self::Action(_) => return None,
                };
                let region =
                    exact_core_plan::guard_source::<true>(plan, arm, step.args[0], step.op)?;
                if let Some(input) = Input::direct_payload(plan, region, step.op, load) {
                    return Some(input);
                }
                let remaining = depth.checked_sub(1)?;
                let mut types = StackTypes::<0>::default();
                let (_, items) = types.trace(
                    plan,
                    &plan.code_at(region.subject),
                    |s| Self::Arm(region.arm).read(plan, index, s, remaining),
                    |_, _| {},
                )?;
                // The subject's local origins belong to its own walk.
                match types.element(plan, items)? {
                    (TypeKind::Record, Detail::Typed(ty)) => Some(Input::Declared(ty)),
                    (kind @ (TypeKind::Number | TypeKind::String | TypeKind::Bool), _) => {
                        Some(Input::Known((kind, Detail::Plain)))
                    }
                    _ => None,
                }
            }
            Op::LoadIndex => Some(Input::Known((TypeKind::Number, Detail::Plain))),
            Op::LoadParam => {
                let Self::Action(i) = self else { return None };
                let param = plan.actions[i].params.iter().nth(id as usize)?;
                Some(Input::Declared(plan.param(param).ty))
            }
            op if op != Op::LoadResource && exact_core_eval::reads_resource(op) => {
                Some(Input::Known((TypeKind::Bool, Detail::Plain)))
            }
            op => load(op, id),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    Literal(StrId),
    Load(Op, u32),
    Digits,
    Boolean,
    Invalid(StrId),
    Join(Detail, Detail),
    Template(StrId, StrId),
    Part(StrId),
    Partial(StrId, StrId, bool),
    Other,
}

/// Return each whole word, template or fragment and whether a guard can
/// keep it out of the binding. A held word can still supply a reader.
pub(super) fn open_results(
    plan: &Plan,
    expr: Code,
    index: usize,
    property: StyleId,
) -> Vec<(Source, bool)> {
    use Source::*;
    let font = property == StyleId::FontSize;
    let mut output = Vec::new();
    let mut bodies = vec![(expr, None, Scope::Binding, true, false)];
    let mut seen = BTreeSet::new();
    while let Some((body, slot, scope, whole, kept)) = bodies.pop() {
        if !seen.insert((body.offset, body.len, slot, scope, whole, kept)) {
            continue;
        }
        let code = plan.code_at(body);
        let mut types = StackTypes::<0>::default();
        let mut origins = BTreeMap::new();
        let mut results = Vec::new();
        let mut branches = false;
        let value = types.trace(
            plan,
            &code,
            |s| scope.read(plan, index, s, exact_plan::MAX_SITE_DEPTH),
            |step, stack| {
                branches |= matches!(step.op, Op::JumpIfFalse | Op::JumpIfNone);
                let id = step.args[0] as u32;
                let origin = match (step.op, stack) {
                    (Op::LoadDerive | Op::LoadSlot | Op::LoadParam, _) => Load(step.op, id),
                    (Op::StoreSlot, [.., value]) if slot == Some(id) => {
                        results.push((*value, whole));
                        return;
                    }
                    (Op::Call, [.., (kind, _)])
                        if Stdlib::from_wire(id as u8) == Some(Stdlib::ToString) =>
                    {
                        match kind {
                            TypeKind::Number => Digits,
                            TypeKind::Bool => Boolean,
                            _ => return,
                        }
                    }
                    (Op::Concat, [.., (_, left), (_, right)]) => Join(*left, *right),
                    _ => return,
                };
                origins.insert(step.pc, origin);
            },
        );
        if slot.is_none() {
            results.extend(value.map(|v| (v, whole)));
        }
        let mut visited = BTreeSet::new();
        let mut joined = BTreeSet::new();
        let mut before_number = BTreeSet::new();
        while let Some(((kind, detail), whole)) = results.pop() {
            if kind == TypeKind::Option {
                results.extend(types.element(plan, detail).map(|v| (v, whole)));
                continue;
            }
            if let Detail::Choice(i) = detail {
                if visited.insert((i, whole)) {
                    let (a, b) = types.choice(i);
                    results.extend([((kind, a), whole), ((kind, b), whole)]);
                }
                continue;
            }
            if let Detail::Source(pc) = detail {
                if !joined.insert((pc, whole)) {
                    continue;
                }
            }
            match source(detail, &origins) {
                Load(Op::LoadDerive, id) => {
                    let row = &plan.derives[id as usize];
                    if let Some((def, prop)) = plan.component_prop(id) {
                        for site in plan.component_uses.iter().filter(|site| site.def == def) {
                            if let Some(arg) = site.args.iter().nth(prop as usize) {
                                bodies.push((
                                    plan.arg(arg).expr,
                                    None,
                                    Scope::Arm(site.arm),
                                    whole,
                                    false,
                                ));
                            }
                        }
                    } else {
                        // A condition can keep a derive's other text out of the length.
                        let guarded = branches
                            && exact_plan::bytecode::instructions(&plan.code_at(row.body))
                                .flatten()
                                .any(|s| matches!(s.op, Op::JumpIfFalse | Op::JumpIfNone));
                        bodies.push((
                            row.body,
                            None,
                            Scope::Arm(row.owner),
                            whole,
                            kept || guarded,
                        ));
                    }
                }
                Load(Op::LoadSlot, id) => {
                    let row = plan.slot(exact_plan::SlotsId(id));
                    // A line height refuses a malformed write and keeps its value (LLP 1190).
                    let guarded = kept
                        || branches
                        || property == StyleId::LineHeight
                        || binding_arm(plan, index).is_some();
                    bodies.push((row.init, None, Scope::Arm(row.owner), whole, guarded));
                    for (at, action) in plan.actions.iter().enumerate() {
                        if action.writes.iter().any(|i| plan.write(i).slot.0 == id) {
                            bodies.push((action.body, Some(id), Scope::Action(at), whole, guarded));
                        }
                    }
                }
                Load(Op::LoadParam, id) => {
                    for node in plan.nodes.iter() {
                        for h in node.handlers.iter() {
                            let handler = plan.handler(h);
                            if Scope::Action(handler.action.0 as usize) != scope {
                                continue;
                            }
                            if let Some(arg) = handler.args.iter().nth(id as usize) {
                                bodies.push((
                                    plan.arg(arg).expr,
                                    None,
                                    Scope::Arm(node.arm),
                                    whole,
                                    false,
                                ));
                            }
                        }
                    }
                }
                Join(left, right) => {
                    let from = |d| source(d, &origins);
                    if let (Detail::Source(pc), Digits | Boolean) = (left, from(right)) {
                        before_number.insert(pc);
                    }
                    let template = || {
                        let (Join(head, input), Literal(tail)) = (from(left), from(right)) else {
                            return None;
                        };
                        let Literal(head) = from(head) else {
                            return None;
                        };
                        calc::math_function(plan.str(head))?;
                        match from(input) {
                            _ if font && whole => Some(Template(head, tail)),
                            Digits if whole => Some(Template(head, tail)),
                            Digits => {
                                let another = matches!(detail, Detail::Source(pc) if before_number.contains(&pc));
                                Some(Partial(head, tail, another))
                            }
                            Boolean => Some(Invalid(head)),
                            _ => None,
                        }
                    };
                    if let Some(term) = template() {
                        output.push((term, kept));
                        continue;
                    }
                    results.extend([left, right].map(|d| ((TypeKind::String, d), false)));
                }
                Literal(id) => output.push((if whole { Literal(id) } else { Part(id) }, kept)),
                _ => {}
            }
        }
    }
    output
}

fn source(detail: Detail, origins: &BTreeMap<usize, Source>) -> Source {
    match detail {
        Detail::Literal(id) => Source::Literal(id),
        Detail::Source(pc) => origins.get(&pc).copied().unwrap_or(Source::Other),
        _ => Source::Other,
    }
}
