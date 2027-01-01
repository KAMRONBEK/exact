use super::*;
use exact_plan::StrId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DatasetKey {
    Absent,
    Optional,
    Present,
}

/// Whether the dataset of `node` can hold `key`. Code that cannot be read may hold any key of
/// the string pool.
pub(crate) fn may_have_dataset_key(plan: &Plan, node: &NodesRow, key: &str) -> bool {
    holds_dataset_key(plan, node, key).unwrap_or_else(|| plan.strings.iter().any(|s| s == key))
}

/// Whether the dataset of `node` can hold `key`, `None` for code that cannot be read.
pub(crate) fn holds_dataset_key(plan: &Plan, node: &NodesRow, key: &str) -> Option<bool> {
    dataset_key::<true>(plan, node, key, None).map(|found| found != DatasetKey::Absent)
}

/// Whether `key` always holds the literal `value` in the dataset of `node`.
#[cfg(not(exact_core_no_std))]
pub(crate) fn is_dataset_value(plan: &Plan, node: &NodesRow, key: &str, value: &str) -> bool {
    dataset_key::<true>(plan, node, key, Some(value)) == Some(DatasetKey::Present)
}

/// The size of a text field's hint, if its dataset gives only that, one that a host can draw, and
/// whether the hint is one of several. Zero is the size of the field.
#[cfg(not(exact_core_no_std))]
pub fn only_hint_size(plan: &Plan, node: &NodesRow) -> Option<u8> {
    use crate::native_tables::{literal_string, placeholder_size, CHOICES, HINT_SIZE_KEY};
    use crate::{page_motion::only_keys, vocab::NodeType};
    use exact_plan::{bytecode::instructions_of, Opcode};
    if node.node_type != NodeType::TextInput as u8
        || crate::color_input(plan, node)
        || !only_keys(plan, node, [CHOICES, HINT_SIZE_KEY])
    {
        return None;
    }
    if holds_dataset_key(plan, node, HINT_SIZE_KEY) == Some(false) {
        return node_bindings(plan, node)
            .any(|b| b.is_prop(PropId::Dataset))
            .then_some(0);
    }
    node_bindings(plan, node)
        .filter(|b| b.is_prop(PropId::Dataset))
        .find_map(|dataset| {
            if let Some(json) = literal_string(plan, dataset.expr) {
                return placeholder_size(json);
            }
            instructions_of(plan.code_at(dataset.expr))
                .flatten()
                .filter(|op| op.op == Opcode::Str)
                .map(|op| plan.str(StrId(op.args[0] as u32)))
                .find_map(|text| {
                    let size = text.parse().ok().filter(|size| (1..=127).contains(size))?;
                    is_dataset_value(plan, node, HINT_SIZE_KEY, text).then_some(size)
                })
        })
}

pub(super) fn dataset_key<const PRESENCE: bool>(
    plan: &Plan,
    node: &NodesRow,
    key: &str,
    expected: Option<&str>,
) -> Option<DatasetKey> {
    let mut datasets = node_bindings(plan, node).filter(|b| b.is_prop(PropId::Dataset));
    let Some(dataset) = datasets.next() else {
        return Some(DatasetKey::Absent);
    };
    if datasets.next().is_some() {
        return None;
    }
    if let Some(json) = crate::native_tables::literal_string(plan, dataset.expr) {
        let value = exact_core_eval::native_props::string_property(json, key);
        return Some(if value.is_some_and(|v| expected.is_none_or(|e| e == v)) {
            DatasetKey::Present
        } else {
            DatasetKey::Absent
        });
    }
    dataset_expression::<PRESENCE>(plan, node.arm, dataset.expr, key, expected)
}

// Dataset keys are unconditional literals. A branch may compute a value,
// but a key written on just one path cannot establish its presence.
fn dataset_expression<const PRESENCE: bool>(
    plan: &Plan,
    arm: Option<exact_plan::ArmsId>,
    code: exact_plan::Code,
    key: &str,
    expected: Option<&str>,
) -> Option<DatasetKey> {
    use exact_plan::{bytecode::instructions_of, Opcode as Op, Stdlib, TypeKind, TypesId};
    #[derive(Clone, Copy, PartialEq)]
    enum Input {
        Literal(StrId),
        Present,
        Optional,
    }
    use Input::*;
    fn merge(stack: &mut [Input], other: &[Input]) -> Option<()> {
        if stack.len() != other.len() {
            return None;
        }
        for (a, b) in stack.iter_mut().zip(other) {
            if a != b {
                *a = if *a == Optional || *b == Optional {
                    Optional
                } else {
                    Present
                };
            }
        }
        Some(())
    }
    let scalar = |kind| matches!(kind, TypeKind::String | TypeKind::Bool | TypeKind::Number);
    let mut stack = Vec::new();
    let mut joins: BTreeMap<usize, Vec<Input>> = BTreeMap::new();
    let mut callback_end = 0;
    let mut falls_through = true;
    let mut ops = instructions_of(plan.code_at(code));
    while let Some(instruction) = ops.next() {
        let op = instruction.ok()?;
        if op.pc < callback_end {
            continue;
        }
        if let Some(incoming) = joins.remove(&op.pc) {
            if falls_through {
                merge(&mut stack, &incoming)?;
            } else {
                stack = incoming;
                falls_through = true;
            }
        } else if !falls_through {
            continue;
        }
        let id = op.args[0] as usize;
        let pop = match op.op {
            Op::NativeProps => {
                if !joins.is_empty()
                    || stack.len() != 2 * id
                    || ops.next()?.ok()?.op != Op::Return
                    || ops.next().is_some()
                {
                    return None;
                }
                let mut found = DatasetKey::Absent;
                for pair in stack.chunks_exact(2) {
                    let Literal(name) = pair[0] else { return None };
                    if plan.str(name) != key || found == DatasetKey::Present {
                        continue;
                    }
                    found = match (expected, pair[1]) {
                        (Some(value), Literal(id)) if plan.str(id) != value => continue,
                        (_, Optional) => DatasetKey::Optional,
                        _ => DatasetKey::Present,
                    };
                }
                return Some(found);
            }
            Op::Jump | Op::JumpIfFalse | Op::JumpIfNone => {
                if op.op == Op::JumpIfFalse {
                    stack.pop()?;
                }
                if let Some(incoming) = joins.get_mut(&id) {
                    merge(incoming, &stack)?;
                } else {
                    joins.insert(id, stack.clone());
                }
                falls_through = op.op != Op::Jump;
                continue;
            }
            Op::Map | Op::Filter => {
                callback_end = id;
                1
            }
            Op::DropLocal => continue,
            Op::Pop | Op::BindLocal => {
                stack.pop()?;
                continue;
            }
            Op::Call => Stdlib::from_wire(id as u8)?.arity(),
            Op::List => id,
            Op::Record => plan.type_(TypesId(id as u32)).fields.len as usize,
            #[cfg(exact_functions)]
            Op::CallFn => usize::from(plan.functions.get(id)?.arity),
            op => exact_core_eval::fixed_inputs(op)?,
        };
        let start = stack.len().checked_sub(pop)?;
        stack.truncate(start);
        stack.push(match op.op {
            Op::Str if joins.is_empty() => Literal(StrId(id as u32)),
            Op::Str | Op::Bool | Op::Number | Op::Some | Op::Concat => Present,
            Op::LoadSlot if PRESENCE && scalar(plan.type_(plan.slots.get(id)?.ty).kind) => Present,
            Op::LoadItem | Op::LoadBound | Op::LoadIndex
                if PRESENCE
                    && crate::code::frame_kind(plan, arm, op.op, op.args[0])
                        .is_some_and(scalar) =>
            {
                Present
            }
            // At-read derives and component arguments can bypass settlement's type check.
            Op::LoadDerive
                if PRESENCE
                    && plan
                        .derives
                        .get(id)
                        .is_some_and(|d| !d.unsettled && scalar(plan.type_(d.ty).kind)) =>
            {
                Present
            }
            _ => Optional,
        });
    }
    None
}
