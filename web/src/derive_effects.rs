use super::{arithmetic, literal_op, Code, Instruction, Opcode, Plan, Stdlib};

/// Reachable reads and refusal triggers. Route decisions stay with the caller.
#[derive(Default, Copy, Clone, PartialEq)]
pub(crate) struct Effects {
    pub(super) frames: bool,
    pub(super) needs_array: bool,
    pub(super) instance: bool,
    pub nonliteral: bool,
    // A reference disqualifies a literal body, but can still name a settled literal.
    pub(super) computed: bool,
    pub(super) refuses: bool,
    pub(super) list_work: bool,
    pub(crate) list_steps: bool,
    pub arithmetic: bool,
    pub resource: bool,
    pub concat: bool,
    /// A call whose text can be longer than its operands.
    pub lengthens: bool,
    pub range: bool,
    pub to_fixed: bool,
}

impl Effects {
    fn include(&mut self, other: Self) -> bool {
        let before = *self;
        *self = Self {
            frames: before.frames || other.frames,
            needs_array: before.needs_array || other.needs_array,
            instance: before.instance || other.instance,
            nonliteral: before.nonliteral || other.nonliteral,
            computed: before.computed || other.computed,
            refuses: before.refuses || other.refuses,
            list_work: before.list_work || other.list_work,
            list_steps: before.list_steps || other.list_steps,
            arithmetic: before.arithmetic || other.arithmetic,
            resource: before.resource || other.resource,
            concat: before.concat || other.concat,
            lengthens: before.lengthens || other.lengthens,
            range: before.range || other.range,
            to_fixed: before.to_fixed || other.to_fixed,
        };
        *self != before
    }
}

/// A worker may reach a reader before its inputs. Its counter must include
/// the list steps of those inputs even when the reader hits the cache.
pub(crate) fn list_steps(plan: &Plan, body: Code) -> bool {
    use crate::expr::Helper::ListSteps;
    if !crate::component_factories::may_split_view(plan) {
        return ListSteps.needed(plan);
    }
    let steps = effects(plan, body).list_steps;
    if steps {
        ListSteps.require(plan);
    }
    steps
}

pub(crate) fn effects(plan: &Plan, code: Code) -> Effects {
    let mut cache = plan.facts.effects.borrow_mut();
    if let Some(&known) = cache.get(&code) {
        return known;
    }
    // A body's effects are the union of its own instructions and its inputs.
    // Track readers until no new flag can cross an edge, including on cycles.
    let mut readers = std::collections::HashMap::<Code, Vec<Code>>::new();
    let mut changed = Vec::new();
    crate::active::visit_bodies(plan, vec![code], |body, ops, inputs, pending| {
        let mut e = direct(plan, ops);
        for &input in inputs {
            if let Some(&known) = cache.get(&input) {
                e.include(known);
                // At the root every known input predates this walk. Further
                // down it may still change through a cycle.
                if body == code {
                    continue;
                }
            } else {
                pending.push(input);
            }
            readers.entry(input).or_default().push(body);
        }
        cache.insert(body, e);
        if !readers.is_empty() {
            changed.push(body);
        }
    });
    while let Some(body) = changed.pop() {
        let input = cache[&body];
        for &reader in readers.get(&body).into_iter().flatten() {
            if cache.get_mut(&reader).unwrap().include(input) {
                changed.push(reader);
            }
        }
    }
    cache[&code]
}

fn direct(plan: &Plan, ops: &[Instruction]) -> Effects {
    let mut e = Effects::default();
    for i in ops {
        if literal_op(i.op) {
            e.refuses |= i.op == Opcode::List && i.args[0] > 1;
            continue;
        }
        e.nonliteral = true;
        e.computed |= i.op != Opcode::LoadDerive;
        e.arithmetic |= arithmetic(i);
        match i.op {
            Opcode::Unwrap => e.refuses = true,
            Opcode::Map | Opcode::Filter => e.list_steps = true,
            // LoadParam in a request reads the request item, never the view row.
            Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                e.frames = true;
                e.needs_array |= i.op == Opcode::LoadIndex || i.args[0] != 0;
            }
            // A local callee can refer to a different row even at depth zero.
            Opcode::LoadDerive => {
                e.needs_array |= plan.derives[i.args[0] as usize].owner.is_some();
            }
            Opcode::NativeProps => {
                e.frames = true;
                e.instance = true;
            }
            Opcode::LoadSlot => e.instance |= plan.slots[i.args[0] as usize].owner.is_some(),
            Opcode::Concat => e.concat = true,
            Opcode::Call => {
                use crate::expr::CallCheck;
                let Some(f) = Stdlib::from_wire(i.args[0] as u8) else {
                    continue;
                };
                e.list_steps |= f != Stdlib::Range && exact_plan::bytecode::stdlib_list_stepped(f);
                match crate::expr::call_check(f) {
                    CallCheck::Total => (),
                    CallCheck::Refuses => e.refuses = true,
                    CallCheck::ListWork => e.list_work = true,
                    CallCheck::StringExtent => e.lengthens = true,
                }
                match f {
                    Stdlib::PerformanceNow => {
                        e.frames = true;
                        e.instance = true;
                    }
                    Stdlib::Range => e.range = true,
                    Stdlib::ToFixed => e.to_fixed = true,
                    _ => (),
                }
            }
            op => e.resource |= crate::active::uses_resource(op),
        }
    }
    e
}

// Lists and records can serve all the children of one row. For a scalar
// called in its own row, passing items[0] at each call can cost more bytes.
pub(crate) fn takes_item(plan: &Plan, d: &exact_plan::DerivesRow) -> bool {
    use exact_plan::TypeKind::{List, Record};
    let e = effects(plan, d.body);
    plan.facts.release_single_session
        && !plan.facts.tx_split
        && !plan.facts.development
        && !plan.facts.test_hooks
        && matches!(plan.type_(d.ty).kind, List | Record)
        && e.frames
        && !e.needs_array
        && !e.instance
}

// When a map rebuilds a record, every row that captures it would otherwise
// compare its entire nested list again, even if only a label changed.
pub(super) fn mapped_groups(plan: &Plan, d: &exact_plan::DerivesRow) -> bool {
    use exact_plan::TypeKind::{List, Record};
    let ty = plan.type_(d.ty);
    ty.kind == List
        && ty.elem.is_some_and(|id| {
            let record = plan.type_(id);
            record.kind == Record
                && record
                    .fields
                    .iter()
                    .any(|f| plan.type_(plan.field(f).ty).kind == List)
        })
        && exact_plan::bytecode::instructions(plan.code(d.body))
            .any(|op| op.unwrap().op == Opcode::Map)
}

pub(super) fn group_lists(plan: &Plan) -> bool {
    let eligible = |id: usize| mapped_groups(plan, &plan.derives[id]);
    if plan.facts.tx_split {
        (0..plan.derives.len()).any(eligible)
    } else {
        plan.facts
            .derive_functions
            .borrow()
            .keys()
            .any(|&id| eligible(id as usize))
    }
}
