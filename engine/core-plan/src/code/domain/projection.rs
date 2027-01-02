//! Scalar fields whose producers bound the values available at a binding.
use super::{decode, literal, BindingsRow, Code, Opcode, Plan, Step, Value, Vec};
use crate::BindingKey;
use exact_plan::{TypeKind, TypesId};

pub(crate) fn binding_values<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    nested_slot: Option<exact_plan::SlotsId>,
    allow_identical_arms: bool,
    strict_slots: bool,
    add: impl FnMut(Value) -> Option<()>,
) -> Option<()> {
    super::values::<SELECT, true>(p, b, nested_slot, allow_identical_arms, strict_slots, add)
}

fn members(p: &Plan, ty: TypesId) -> Option<Vec<Value>> {
    let row = p.type_(ty);
    (row.kind == TypeKind::String && !row.fields.is_empty()).then(|| {
        row.fields
            .iter()
            .map(|i| Value::str(p.str(p.field(i).name)))
            .collect()
    })
}

fn optional_slot(steps: &[Step], ret: u64) -> Option<exact_plan::SlotsId> {
    let ([(_, Opcode::LoadSlot, id)], (_, Opcode::LoadLocal, 0), (_, Opcode::None, _)) =
        super::keywords::arms(steps, ret)?
    else {
        return None;
    };
    Some(exact_plan::SlotsId(*id as u32))
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn optional_angle(p: &Plan, b: &BindingsRow, arm: Option<exact_plan::ArmsId>) -> bool {
    let Some((steps, ret)) = decode(&p.code_at(b.expr)) else {
        return false;
    };
    optional_slot(&steps, ret).is_some_and(|id| {
        crate::display_scope::guard_slot::<true>(p, arm, id, false).is_some()
            && optional(p, &steps, ret).is_some()
    })
}

fn root_type(p: &Plan, key: exact_plan::SlotsId) -> Option<TypesId> {
    let slot = p.slots.get(key.0 as usize)?;
    (slot.owner.is_none() && !super::host_supplied(p, key) && p.router != Some(key))
        .then_some(slot.ty)
}

fn optional(p: &Plan, steps: &[Step], ret: u64) -> Option<Vec<Value>> {
    let key = optional_slot(steps, ret)?;
    let row = p.type_(root_type(p, key)?);
    (row.kind == TypeKind::Option).then_some(())?;
    let ty = row.elem?;
    let mut values = if let Some(values) = members(p, ty) {
        values
    } else {
        let mut values = Vec::new();
        let mut read = |steps: &[Step]| {
            match steps {
                [(_, Opcode::None, _)] => (),
                [inner @ .., (_, Opcode::Some, _)] => {
                    let value = match inner {
                        [(_, op, arg)] => literal(p, *op, *arg)?,
                        [(_, Opcode::Number, bits), (_, Opcode::Neg, _)] => {
                            Value::Number(-f64::from_bits(*bits))
                        }
                        _ => return None,
                    };
                    value.conforms(p, ty).then_some(())?;
                    values.push(value);
                }
                _ => return None,
            }
            Some(())
        };
        read(&decode(&p.code_at(p.slot(key).init))?.0)?;
        for action in p
            .actions
            .iter()
            .filter(|a| a.writes.iter().any(|i| p.write(i).slot == key))
        {
            let (steps, _) = decode(&p.code_at(action.body))?;
            let [rhs @ .., (_, Opcode::StoreSlot, target)] = steps.as_slice() else {
                return None;
            };
            (*target == u64::from(key.0)).then_some(())?;
            read(rhs)?;
        }
        values
    };
    values.push(Value::Option(None));
    Some(values)
}

fn field(p: &Plan, ty: TypesId, index: usize) -> Option<Vec<Value>> {
    let row = p.type_(ty);
    (row.kind == TypeKind::Record).then_some(())?;
    members(p, p.field(row.fields.iter().nth(index)?).ty)
}

fn records(p: &Plan, code: Code, index: usize, list: bool) -> Option<Vec<Value>> {
    let (steps, _) = decode(&p.code_at(code))?;
    let (rows, count) = match steps.as_slice() {
        [rows @ .., (_, Opcode::List, n)] if list => (rows, *n),
        rows if !list => (rows, 1),
        _ => return None,
    };
    let mut values = Vec::new();
    for row in rows.split_inclusive(|step| step.1 == Opcode::Record) {
        let [fields @ .., (_, Opcode::Record, ty)] = row else {
            return None;
        };
        let width = p.types.get(*ty as usize)?.fields.len as usize;
        if width != fields.len()
            || fields
                .iter()
                .any(|step| !matches!(step.1, Opcode::Str | Opcode::Number | Opcode::None))
        {
            return None;
        }
        let &(_, op, arg) = fields.get(index)?;
        values.push(literal(p, op, arg)?);
    }
    (count > 0 && values.len() as u64 == count).then_some(values)
}

pub(super) fn projected<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    steps: &[Step],
    ret: u64,
) -> Option<Vec<Value>> {
    use crate::vocab::PropId;
    // Other properties retain their own rules for values supplied at runtime.
    if b.kind != exact_plan::BindingKind::Style
        && !b.is_prop(PropId::AccessibilityRole)
        && !b.is_prop(PropId::Command)
        && !b.is_prop(PropId::ImageSource)
    {
        return None;
    }
    if b.is_style(super::StyleId::Animation) && matches!(steps.last(), Some((_, Opcode::Concat, _)))
    {
        return if const { SELECT & crate::GUARD_CALLS != 0 } {
            animation::<{ crate::GUARD_CALLS }>(p, b, steps)
        } else {
            animation::<0>(p, b, steps)
        };
    }
    if const { SELECT & crate::COMPONENTS != 0 } {
        projected_field::<true>(p, b, steps, ret)
    } else {
        projected_field::<false>(p, b, steps, ret)
    }
}

fn projected_field<const COMPONENTS: bool>(
    p: &Plan,
    b: &BindingsRow,
    steps: &[Step],
    ret: u64,
) -> Option<Vec<Value>> {
    if let Some(values) = optional(p, steps, ret) {
        return Some(values);
    }
    let [(_, source, id), (_, Opcode::Field, index)] = *steps else {
        return None;
    };
    let index = index as usize;
    match source {
        Opcode::LoadResource => field(p, p.resources.get(id as usize)?.ty, index),
        Opcode::LoadDerive => records(p, super::alternative_body(p, id as u32)?, index, false),
        Opcode::LoadItem => {
            // Identical bindings can share plan storage across unrelated loops.
            let mut values = Vec::new();
            for node in p
                .nodes
                .iter()
                .filter(|n| crate::node_bindings(p, n).any(|row| row == *b))
            {
                let region = crate::guard_source::<COMPONENTS>(p, node.arm, id, source)?;
                let subject = region.subject;
                let rows = if let Some(slot) = crate::direct(&p.code_at(subject), Opcode::LoadSlot)
                {
                    let ty = p.type_(root_type(p, exact_plan::SlotsId(slot as u32))?);
                    (ty.kind == TypeKind::List).then_some(())?;
                    field(p, ty.elem?, index)?
                } else {
                    records(p, subject, index, true)?
                };
                values.extend(rows);
            }
            (!values.is_empty()).then_some(values)
        }
        _ => None,
    }
}

// The compiler composes longhands into one template. Keep one varying
// string between fixed text runs, so the number of results stays linear.
fn animation<const SELECT: u32>(p: &Plan, b: &BindingsRow, steps: &[Step]) -> Option<Vec<Value>> {
    use Opcode::{Concat, LoadSlot, Str};
    let [(_, Str, first), rest @ ..] = steps else {
        return None;
    };
    let mut prefix = alloc::string::String::from(p.str(exact_plan::StrId(*first as u32)));
    let mut rest = rest;
    while let [(_, Str, part), (_, Concat, _), tail @ ..] = rest {
        prefix.push_str(p.str(exact_plan::StrId(*part as u32)));
        rest = tail;
    }
    let at = rest.iter().position(|step| step.1 == Concat)?;
    let (expr, tail) = rest.split_at(at);
    let [(join, Concat, _), parts @ ..] = tail else {
        return None;
    };
    let mut suffix = alloc::string::String::new();
    let mut parts = parts;
    while let [(_, Str, part), (_, Concat, _), tail @ ..] = parts {
        suffix.push_str(p.str(exact_plan::StrId(*part as u32)));
        parts = tail;
    }
    parts.is_empty().then_some(())?;
    let mut choices = Vec::new();
    if let [(_, LoadSlot, slot)] = expr {
        choices = members(p, root_type(p, exact_plan::SlotsId(*slot as u32))?)?;
    } else {
        super::branch::<SELECT>(p, b, expr, *join, &mut choices, &mut Default::default(), 0)?;
    }
    choices
        .into_iter()
        .map(|v| {
            let text = v.as_str()?;
            Some(Value::str(&alloc::format!("{prefix}{text}{suffix}")))
        })
        .collect()
}
