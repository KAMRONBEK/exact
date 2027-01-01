//! Operands of host commands in a lowered action.
use exact_plan::{
    bytecode::{js_binary_operator, Instruction},
    Opcode, Plan, StrId,
};

pub fn primitive_arity(op: Opcode) -> Option<usize> {
    match op {
        Opcode::Neg | Opcode::Not => Some(1),
        #[cfg(exact_count_scalars)]
        Opcode::CountScalars => Some(1),
        Opcode::Eq | Opcode::Ne => Some(2),
        _ => js_binary_operator(op).map(|_| 2),
    }
}

/// Operands consumed and whether a value replaces them on the fallthrough path.
/// Map and filter account for their callback as one operation. A return ends
/// the path, leaving the result for the analysis to inspect.
pub fn stack_effect(
    plan: &exact_plan::Plan,
    ins: &exact_plan::bytecode::Instruction,
) -> Option<(usize, bool)> {
    use exact_plan::Opcode as O;
    let id = ins.args[0] as usize;
    Some(match ins.op {
        O::Jump
        | O::JumpIfNone
        | O::DropLocal
        | O::Refresh
        | O::MoreResource
        | O::RetryResource
        | O::Return => (0, false),
        O::JumpIfFalse | O::Pop | O::BindLocal | O::StoreSlot => (1, false),
        #[cfg(exact_send_keys)]
        O::SendKey => (1, false),
        O::Command | O::CallActionProp => (ins.args[1] as usize, false),
        O::Send => (ins.args[2] as usize, false),
        O::Call => (exact_plan::Stdlib::from_wire(id as u8)?.arity(), true),
        O::Number
        | O::Bool
        | O::Str
        | O::None
        | O::Unit
        | O::LoadSlot
        | O::LoadDerive
        | O::LoadParam
        | O::LoadItem
        | O::LoadIndex
        | O::LoadBound
        | O::LoadLocal => (0, true),
        #[cfg(exact_send_keys)]
        O::PendingKey => (1, true),
        op if op.operands() == [exact_plan::Operand::Idx("resources")] || op.reads_mutation() => {
            (0, true)
        }
        O::Field | O::Some | O::Unwrap | O::Map | O::Filter => (1, true),
        O::List => (id, true),
        #[cfg(exact_functions)]
        O::CallFn => (usize::from(plan.functions.get(id)?.arity), true),
        O::NativeProps => (id * 2, true),
        O::Record => (plan.types[id].fields.len as usize, true),
        op => (primitive_arity(op)?, true),
    })
}

/// Follow forward branches, skipping map and filter callbacks. Report whether every target was reached.
pub fn forward<T: Clone + Default>(
    code: impl Iterator<Item = Option<exact_plan::bytecode::Instruction>>,
    join: impl Fn(&mut T, T) -> Option<()>,
    mut visit: impl FnMut(&mut T, &exact_plan::bytecode::Instruction) -> Option<()>,
) -> Option<bool> {
    use exact_plan::Opcode as O;
    let mut stack = Some(T::default());
    let mut joins = std::collections::BTreeMap::new();
    for op in code {
        let op = op?;
        if let Some(incoming) = joins.remove(&op.pc) {
            if let Some(stack) = &mut stack {
                join(stack, incoming)?;
            } else {
                stack = Some(incoming);
            }
        }
        let Some(current) = &mut stack else { continue };
        visit(current, &op)?;
        let branch = match op.op {
            O::JumpIfFalse | O::JumpIfNone => current.clone(),
            O::Jump | O::Map | O::Filter => stack.take()?,
            O::Return => {
                stack = None;
                continue;
            }
            _ => continue,
        };
        let target = op.args[0] as usize;
        (target > op.pc).then_some(())?;
        if let Some(incoming) = joins.get_mut(&target) {
            join(incoming, branch)?;
        } else {
            joins.insert(target, branch);
        }
    }
    Some(joins.is_empty())
}

/// `showPopover`, `togglePopover` or `hidePopover` in an action.
#[derive(Default)]
pub struct PopoverCommand<'a> {
    pub hides: bool,
    /// `None` is a computed name.
    pub target: Option<&'a str>,
    /// `None` is a computed name, or no source.
    pub source: Option<&'a str>,
    /// It names a part of its source.
    pub part: bool,
    /// The part is a range of the text in a field.
    pub range: bool,
}

pub fn opens_or_closes_popover(command: &str) -> bool {
    matches!(command, "showPopover" | "togglePopover" | "hidePopover")
}

pub fn popover_commands(plan: &Plan) -> Vec<PopoverCommand<'_>> {
    let mut found = Vec::new();
    if !plan.strings.iter().any(opens_or_closes_popover) {
        return found;
    }
    // The literal text of each value on the stack. Paths that meet with different texts leave none.
    let join = |stack: &mut Vec<Option<&str>>, other: Vec<Option<&str>>| {
        let pairs = stack.iter_mut().zip(other);
        pairs.for_each(|(text, other)| *text = text.filter(|text| Some(*text) == other));
        Some(())
    };
    for row in plan.actions.iter() {
        let code = exact_plan::bytecode::instructions_of(plan.code_at(row.body)).map(Result::ok);
        let read = forward(code, join, |stack, ins| {
            let (taken, left) = stack_effect(plan, ins)?;
            let first = stack.len().checked_sub(taken)?;
            let text = || plan.str(StrId(ins.args[0] as u32));
            if ins.op == Opcode::Command && opens_or_closes_popover(text()) {
                // The two names come last, after the part of the source.
                let mut names = stack[first..].iter().copied().skip(taken.saturating_sub(2));
                found.push(PopoverCommand {
                    hides: text() == "hidePopover",
                    target: names.next().flatten(),
                    source: names.next().flatten(),
                    part: taken > 2,
                    range: taken > 3,
                });
            }
            stack.truncate(first);
            stack.extend(left.then(|| (ins.op == Opcode::Str).then(text)));
            Some(())
        });
        // Code that cannot be followed can name any popover.
        if read.is_none() {
            found.push(PopoverCommand::default());
        }
    }
    found
}

/// A shared Apple host checks the loaded plan with the same rule as a standalone build.
pub fn plan_shares_files(plan: &Plan, host: &str, can_share_files: bool) -> bool {
    plan.actions.iter().any(|row| {
        let ops: Vec<_> = exact_plan::bytecode::instructions_of(plan.code_at(row.body))
            .flatten()
            .collect();
        shares_files_with_capability(plan, &ops, host, can_share_files)
    })
}

/// Only an explicit fourth argument to a reachable share needs file support.
pub fn shares_files(plan: &Plan, ops: &[Instruction], host: &str) -> bool {
    let files = matches!(host, "web" | "ios" | "macos" | "android");
    shares_files_with_capability(plan, ops, host, files)
}

/// An update without read grants can still include a share guarded by `canShareFiles`.
pub fn shares_files_with_capability(
    plan: &Plan,
    ops: &[Instruction],
    host: &str,
    files: bool,
) -> bool {
    let apple = matches!(host, "ios" | "macos");
    reaches_files(plan, ops, host, files, apple)
}

fn reaches_files(
    plan: &Plan,
    ops: &[Instruction],
    host: &str,
    files: bool,
    skip_pictures: bool,
) -> bool {
    share_argument(
        plan,
        ops.iter().copied().map(Some),
        3,
        skip_pictures,
        |op| {
            let at = ops.partition_point(|other| other.pc < op.pc);
            !crate::page::skips_with_file_sharing(plan, ops, at, host, files)
        },
    )
}

/// Whether a share that `host` can reach names something other than an element.
pub fn plan_shares_app_files(plan: &Plan, host: &str) -> bool {
    plan.actions.iter().any(|row| {
        let ops: Vec<_> = exact_plan::bytecode::instructions_of(plan.code_at(row.body))
            .flatten()
            .collect();
        reaches_files(plan, &ops, host, true, true)
    })
}

/// The fifth argument carries HTML. A parallel key is consumed before the send.
pub fn sends_share_html(plan: &Plan) -> bool {
    plan.actions.iter().any(|row| {
        let ops = exact_plan::bytecode::instructions_of(plan.code_at(row.body));
        share_argument(plan, ops.map(Result::ok), 4, false, |op| {
            op.op == Opcode::Send
        })
    })
}

fn share_argument(
    plan: &Plan,
    ops: impl Iterator<Item = Option<Instruction>>,
    index: usize,
    skip_pictures: bool,
    applies: impl Fn(&Instruction) -> bool,
) -> bool {
    let mut shares = false;
    // For each value on the stack, whether it is an argument that the call leaves out.
    let join = |omitted: &mut Vec<bool>, other: Vec<bool>| {
        (omitted.len() == other.len()).then_some(())?;
        omitted.iter_mut().zip(other).for_each(|(a, b)| *a &= b);
        Some(())
    };
    forward(ops, join, |omitted, op| {
        let (taken, left) = stack_effect(plan, op)?;
        let first = omitted.len().checked_sub(taken)?;
        let shares_here = op.op == Opcode::Send
            && plan.str(StrId(op.args[1] as u32)) == exact_plan::SHARE_SEND
            || op.op == Opcode::Command
                && plan.str(exact_plan::StrId(op.args[0] as u32)) == "share";
        if shares_here && omitted.get(first + index) == Some(&false) {
            shares |= applies(op);
        }
        // On Apple a list made only of picture references needs no file reader.
        let skip = op.op == Opcode::None
            || skip_pictures
                && match op.op {
                    Opcode::Str => plan.str(StrId(op.args[0] as u32)).starts_with('#'),
                    Opcode::List => omitted[first..].iter().all(|&picture| picture),
                    _ => false,
                };
        omitted.truncate(first);
        omitted.extend(left.then_some(skip));
        Some(())
    });
    shares
}

/// Check every reachable target. A load takes precedence because it needs network access.
pub fn model_call<'a>(
    plan: &'a exact_plan::Plan,
    host: &str,
    mut check: impl FnMut(&'a str, &'a str) -> Result<(), String>,
) -> Result<Option<&'a str>, String> {
    use exact_plan::{
        bytecode::instructions_of, Opcode, StrId, LOAD_MODEL_SEND, UNLOAD_MODEL_SEND,
    };

    use crate::page::skips_command;
    let model = |name| matches!(name, LOAD_MODEL_SEND | UNLOAD_MODEL_SEND);
    if !plan
        .sources
        .iter()
        .any(|source| model(plan.str(source.name)))
    {
        return Ok(None);
    }
    let mut call = None;
    for action in plan.actions.iter() {
        let ops: Vec<_> = instructions_of(plan.code_at(action.body))
            .flatten()
            .collect();
        let mut calls = ops
            .iter()
            .enumerate()
            .filter(|(at, op)| {
                op.op == Opcode::Send
                    && model(plan.str(StrId(op.args[1] as u32)))
                    && !skips_command(plan, &ops, *at, host)
            })
            .peekable();
        if calls.peek().is_none() {
            continue;
        }
        // Place and URL expressions can branch. Preserve a literal only when
        // both arms leave the same string at that stack position.
        type Stack = Vec<Option<StrId>>;
        let join = |stack: &mut Stack, other: Stack| {
            (stack.len() == other.len()).then_some(())?;
            for (value, incoming) in stack.iter_mut().zip(other) {
                if *value != incoming {
                    *value = None;
                }
            }
            Some(())
        };
        let mut refusal = None;
        let checked = forward(ops.iter().copied().map(Some), join, |stack, op| {
            let (taken, left) = stack_effect(plan, op)?;
            let first = stack.len().checked_sub(taken)?;
            if calls.next_if(|(_, send)| send.pc == op.pc).is_some() {
                let send = plan.str(StrId(op.args[1] as u32));
                if call.is_none() || send == LOAD_MODEL_SEND {
                    call = Some(send);
                }
                let name = &send[1..];
                let target = plan.str((*stack.get(first)?)?);
                if let Err(why) = check(name, target) {
                    refusal = Some(why);
                    return None;
                }
            }
            stack.truncate(first);
            stack.extend(left.then(|| (op.op == Opcode::Str).then(|| StrId(op.args[0] as u32))));
            Some(())
        });
        if let Some(why) = refusal {
            return Err(why);
        }
        if checked != Some(true) || calls.next().is_some() {
            return Err(format!(
                "Use a literal canvas name for {host} loadModel and unloadModel calls."
            ));
        }
    }
    Ok(call)
}
