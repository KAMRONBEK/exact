//! Android colour scopes and the names reachable from an open colour declaration.
use super::{
    fixed_role_pair, literal_pair, parse_in_column, roles, set_binding_style,
    supports_colour_roles, BindingKey, BindingsRow, ColorValue, Column, Declaration, Plan, StyleId,
    StyleProps, Value,
};

/// A computed colour can return a system role through an optional argument
/// or its fallback. Resolve those names before the product's sRGB reader runs.
pub(crate) fn open_roles(
    plan: &Plan,
    binding: &BindingsRow,
    parse: exact_core_plan::StyleLink,
    arm: &mut impl FnMut(&Value, Declaration) -> Option<()>,
    android: bool,
) -> Option<()> {
    use exact_plan::{bytecode, Opcode, StrId};
    if android {
        let mut result = Some(());
        open_words(plan, binding, |word| {
            if roles::role(word).is_some()
                || plan
                    .theme
                    .iter()
                    .any(|row| row.kind == 0 && plan.str(row.name).eq_ignore_ascii_case(word))
                || word.trim_start().starts_with("-exact-platform-color(")
            {
                let value = Value::str(word);
                // Handler arguments can include labels and other non-colour strings.
                if let Some(decl) = parse(plan, binding, &value) {
                    if !matches!(decl, Declaration::Invalid(_)) {
                        result = result.and_then(|_| arm(&value, decl));
                    }
                }
            }
        });
        result?;
    }
    let mut word = None;
    for step in bytecode::transitive_instructions(plan, &plan.code_at(binding.expr)) {
        let step = step.ok()?;
        if let Some(id) = word.take() {
            if matches!(
                step.op,
                Opcode::Return | Opcode::Jump | Opcode::DropLocal | Opcode::Some
            ) {
                let name = plan.str(id);
                if roles::role(name).is_some() {
                    let value = Value::str(name);
                    arm(&value, parse(plan, binding, &value)?)?;
                }
            }
        }
        if step.op == Opcode::Str {
            word = Some(StrId(step.args[0] as u32));
        }
    }
    Some(())
}

/// Android resolves a system caret at the field, where the palette and
/// any local accent are known. A fixed theme override still supplies a pair.
pub(crate) fn android(plan: &Plan, binding: &BindingsRow, value: &Value) -> Option<Declaration> {
    use exact_core_plan::paint::PaintOp;
    if let Some(word) = value
        .as_str()
        .filter(|_| binding.is_style(StyleId::CaretColor))
    {
        if let Some(role) = caret_role(plan, word).filter(|_| supports_colour_roles(None)) {
            return Some(Declaration::Paint(PaintOp::caret_role(role)));
        }
        if word.trim_start().starts_with("-exact-platform-color(") {
            let mut patch = StyleProps::default();
            set_binding_style(&mut patch, binding, value, plan).ok()?;
            let ColorValue::Platform(id) = patch.caret_color? else {
                return None;
            };
            let pair = literal_pair(roles::platform(id)?.fallback)?;
            return Some(Declaration::Paint(PaintOp::caret_color(Some(pair))));
        }
    }
    parse_in_column(plan, binding, value, Column::Web)
}

fn caret_role(plan: &Plan, word: &str) -> Option<u8> {
    let id = roles::role(word)?;
    fixed_role_pair(plan, roles::role_of(id)?.name)
        .is_none()
        .then_some(id + 1)
}

pub(crate) fn caret_follows_host(plan: &Plan, binding: &BindingsRow) -> bool {
    let mut found = false;
    let closed = exact_core_plan::binding_closed_values(plan, binding, |value| {
        found |= value
            .as_str()
            .is_some_and(|word| caret_role(plan, word).is_some());
        Some(())
    });
    if closed.is_none() {
        open_words(plan, binding, |word| {
            found |= caret_role(plan, word).is_some();
        });
    }
    found
}

pub(crate) fn invalid_initial_colour(plan: &Plan, binding: &BindingsRow) -> bool {
    use exact_kernel_style::StyleCodec::{ColorValue, KeywordColor, Paint};
    matches!(
        binding.style_id().map(StyleId::codec),
        Some(ColorValue | KeywordColor | Paint)
    ) && initial_word(plan, binding.expr).is_some_and(|word| {
        matches!(
            android(plan, binding, &Value::str(word)),
            None | Some(Declaration::Invalid(_))
        )
    })
}

/// A field read from a record initialized with one instruction per field.
/// Other fields can name a system colour without making this one dynamic.
fn initial_word(plan: &Plan, expr: exact_plan::Code) -> Option<&str> {
    use exact_plan::{bytecode::instructions, Opcode as Op, StrId, TypesId};
    let code = plan.code_at(expr);
    let mut steps = instructions(&code);
    let slot = steps.next()?.ok()?;
    let field = steps.next()?.ok()?;
    if (slot.op, field.op, steps.next()?.ok()?.op) != (Op::LoadSlot, Op::Field, Op::Return) {
        return None;
    }
    let init = plan.slots.get(slot.args[0] as usize)?.init;
    let code = plan.code_at(init);
    let mut word = None;
    let mut steps = instructions(&code);
    for index in 0u32.. {
        let step = steps.next()?.ok()?;
        if step.op == Op::Record {
            let count = plan.type_(TypesId(step.args[0] as u32)).fields.len;
            return (index == count && steps.next()?.ok()?.op == Op::Return).then_some(word)?;
        }
        if exact_core_eval::fixed_inputs(step.op) != Some(0) {
            return None;
        }
        if u64::from(index) == field.args[0] && step.op == Op::Str {
            word = Some(plan.str(StrId(step.args[0] as u32)));
        }
    }
    None
}

/// The words an open value can take from its expression, from the state it reads, from the
/// actions that set that state and from the arguments of their handlers. A word that only a
/// predicate reads is not one of them. A word that a local keeps may be.
fn open_words(plan: &Plan, binding: &BindingsRow, mut word: impl FnMut(&str)) {
    use exact_plan::{Opcode, StrId};
    let mut bodies = vec![(binding.expr, None)];
    let mut seen = std::collections::BTreeSet::new();
    while let Some((body, slot)) = bodies.pop() {
        if !seen.insert((body.offset, slot)) {
            continue;
        }
        let code = plan.code_at(body);
        let mut reader = exact_plan::bytes::Reader::new(&code);
        while let Ok((op, args)) = exact_core_eval::instruction(&mut reader) {
            if !matches!(op, Opcode::Str | Opcode::LoadSlot | Opcode::LoadDerive)
                || !becomes(plan, &code, reader.position(), slot)
            {
                continue;
            }
            let id = args[0] as u32;
            match op {
                Opcode::Str => word(plan.str(StrId(id))),
                Opcode::LoadDerive => {
                    bodies.extend(plan.derives.get(id as usize).map(|row| (row.body, None)));
                }
                Opcode::LoadSlot => {
                    if let Some(value) = initial_word(plan, body) {
                        word(value);
                    } else {
                        bodies.extend(plan.slots.get(id as usize).map(|row| (row.init, None)));
                    }
                    let sets = |i| plan.write(i).slot.0 == id;
                    for (at, action) in plan.actions.iter().enumerate() {
                        if action.writes.iter().any(sets) {
                            bodies.push((action.body, Some(id)));
                            action_arguments(plan, exact_plan::ActionsId(at as u32), |arg| {
                                bodies.push((arg, None));
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

// A shared component's handler names an action parameter. Each use supplies
// its target and may bind some arguments before the handler supplies the rest.
fn action_arguments(
    plan: &Plan,
    target: exact_plan::ActionsId,
    mut visit: impl FnMut(exact_plan::Code),
) {
    let mut actions = vec![target];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(action) = actions.pop() {
        if !seen.insert(action) {
            continue;
        }
        for handler in plan.handlers.iter().filter(|h| h.action == action) {
            for arg in handler.args.iter() {
                visit(plan.arg(arg).expr);
            }
        }
        for frame in plan.component_use_frames.iter() {
            let def = plan.component_use(frame.use_id).def;
            let Some(params) = plan.def_frame(def) else {
                continue;
            };
            for (param, arg) in params.action_props.iter().zip(frame.action_args.iter()) {
                let supplied = plan.component_use_action(arg);
                if supplied.target == action {
                    actions.push(param);
                    for arg in supplied.curried.iter() {
                        visit(plan.arg(arg).expr);
                    }
                }
            }
        }
    }
}

/// Whether the value just loaded is what the code returns, or what it stores in `slot`.
fn becomes(plan: &Plan, code: &[u8], mut at: usize, slot: Option<u32>) -> bool {
    use exact_plan::{Opcode as Op, TypesId};
    // Later fields sit above this value until the record consumes them.
    let mut above = 0usize;
    while let Some(rest) = code.get(at..) {
        let mut reader = exact_plan::bytes::Reader::new(rest);
        let Ok((op, args)) = exact_core_eval::instruction(&mut reader) else {
            return false;
        };
        at += reader.position();
        match op {
            Op::Return => return slot.is_none() && above == 0,
            Op::BindLocal => return true,
            Op::StoreSlot => return slot.map(u64::from) == Some(args[0]) && above == 0,
            Op::DropLocal | Op::Some | Op::JumpIfNone | Op::Field => {}
            Op::Jump if args[0] >= at as u64 => at = args[0] as usize,
            Op::Record => {
                let count = plan.type_(TypesId(args[0] as u32)).fields.len as usize;
                above = (above + 1).saturating_sub(count);
            }
            _ => match exact_core_eval::fixed_inputs(op) {
                Some(n) if n <= above => above = above - n + 1,
                _ => return false,
            },
        }
    }
    false
}
