//! The operations that act on the page or on data: a send and a command.

use super::*;
use exact_plan::bytecode::Instruction;

/// Prints the send at `ops[at]`, with its `key` if the mutation has one for each item.
pub(super) fn send(
    plan: &Plan,
    code: Code,
    (ops, at): (&[Instruction], usize),
    stack: &mut Slots,
    key: Option<String>,
    statements: &mut String,
) -> Checked<()> {
    let i = &ops[at];
    let id = i.args[0] as u32;
    let id = if plan.mutation_status(id as usize).is_some() {
        format!("mutationInstance({id},k)")
    } else {
        id.to_string()
    };
    let n = stack
        .len()
        .checked_sub(i.args[2] as usize)
        .ok_or("send arguments")?;
    let args = stack.split_off(n);
    let picture = args.get(3).and_then(|files| files.picture.clone());
    let args: Vec<_> = args.into_iter().map(|a| a.js).collect();
    let keyed = key.as_ref().map_or(String::new(), |key| format!(",{key}"));
    let name = plan.str(exact_plan::StrId(i.args[1] as u32));
    if exact_plan_analysis::page::skips_command(plan, ops, at, "web") {
        // The branch that sends this never runs on the web.
    } else if plan.facts.modules.uses_module_request(plan, name) {
        let call = plan
            .facts
            .modules
            .call(plan, name, &args)?
            .ok_or("missing module")?;
        let key = match key {
            Some(key) => key + ",",
            None => pick(plan.has_send_keys(), "undefined,").into(),
        };
        statements.push_str(&format!("moduleSend({key}{id},{call});"));
    } else if crate::text_ranges::sent(plan, i) {
        let args = args.join(",");
        statements.push_str(&format!("send({id},{},[{args}]{keyed});", quote(name)));
    } else if crate::world::permission::sent(plan, i) {
        crate::world::permission::check(plan, &args)?;
        let args = args.join(",");
        statements.push_str(&format!("send({id},{},[{args}]{keyed});", quote(name)));
    } else if crate::world::model::sent(plan, i) {
        crate::world::model::check(plan, name, &args)?;
        let args = args.join(",");
        statements.push_str(&format!("send({id},{},[{args}]{keyed});", quote(name)));
    } else if crate::outbound::sent(plan, i) {
        if let Some(picture) = picture {
            return Err(crate::outbound::picture_refusal(&picture));
        }
        let data = crate::outbound::data(plan, &args)?;
        // A test can read each argument that the app sent, also one that the
        // page leaves out.
        let data = if plan.facts.test_hooks {
            args.join(",")
        } else {
            data
        };
        statements.push_str(&format!("send({id},{},[{data}]{keyed});", quote(name)));
    } else if plan.facts.app_module.has_source(name) {
        use crate::app_data::esm;
        let args = esm::encode_arguments(plan, name, &args, |index, ty, arg| {
            let site = finite_writes::Site::Send(code, i.pc, index);
            let arg = finite_writes::send_argument(plan, ty, site, arg);
            esm::encode_arg(plan, ty, &arg, 0)
        })?;
        let args = crate::commands::ordered_send(plan, name, format!("[{args}]"));
        statements.push_str(&format!("send({id},{},{args}{keyed});", quote(name)));
    } else {
        let source = crate::resource::sources::fetch_index(plan, name)
            .ok_or("mutation needs a declared source")?;
        let args = args.join(",");
        statements.push_str(&format!("send({id},{source},[{args}]{keyed});"));
    }
    Ok(())
}

/// Prints the command at `ops[at]`.
pub(super) fn command(
    plan: &Plan,
    (ops, at): (&[Instruction], usize),
    scope: &Scope,
    stack: &mut Slots,
    statements: &mut String,
) -> Checked<()> {
    let i = &ops[at];
    let id = i.args[0] as u32;
    let count = i.args[1] as usize;
    let command = plan.str(exact_plan::StrId(id));
    let args = stack.split_off(stack.len().checked_sub(count).ok_or("command arguments")?);
    let picture = args.get(3).and_then(|files| files.picture.clone());
    let args = args
        .into_iter()
        .map(|mut value| {
            if matches!(command, "showModal" | "close") {
                if let Some(IdText::Constant(text)) = value.id_text.take().map(|proof| *proof) {
                    return quote(&text);
                }
            }
            value.js
        })
        .collect::<Vec<_>>();
    let after = exact_plan::command_result(command).is_some();
    if scope.tool && (after || contract_lower::TOOL_SKIPS.contains(&command)) {
        if !after {
            statements.push_str(&format!("$skipped.push({});", quote(command)));
        }
    } else if exact_plan_analysis::page::skips_command(plan, ops, at, "web") {
        // The branch that makes the call never runs on the web.
    } else if command.starts_with(exact_plan::SELECTION_THEN)
        || command.starts_with(exact_plan::REVEAL_THEN)
        || command.starts_with(exact_plan::MOTION_THEN)
    {
        let action = plan.result_action(command).ok_or("the action of `then=`")?;
        if scope.results.contains(&action.0) {
            let fix = if command.starts_with(exact_plan::MOTION_THEN) {
                "Use `keyframes` with `infinite` for a motion that repeats."
            } else if command.starts_with(exact_plan::REVEAL_THEN) {
                "Start the next `scrollIntoView` from a `task` whose `key` this action changes."
            } else {
                "Call `setSelectionRange` from an event of the field, such as `compositionend`."
            };
            return Err(format!(
                "The action that `then=` names cannot make the same call again. {fix}"
            ));
        }
        let mut own = scope.for_another_action();
        own.action = Some(action);
        own.results.push(action.0);
        let run = lower(plan, plan.action(action).body, &own)?;
        statements.push_str(&crate::commands::lower_result(
            plan,
            (command, action),
            &args,
            scope.command_site.as_ref(),
            &run,
        )?);
    } else if let Some(command) = crate::projection::props::idref::copied_command(
        plan,
        (command, &args),
        scope.command_site.as_ref().map(|site| site.node),
        scope.action,
        ops,
        at,
    ) {
        statements.push_str(&command);
    } else {
        if let ("share", Some(picture)) = (command, picture) {
            return Err(crate::outbound::picture_refusal(&picture));
        }
        let author = crate::commands::dialog_command(plan, &ops[at])
            .then(|| crate::projection::props::idref::command_author(plan, scope.action, ops, at));
        statements.push_str(&crate::commands::lower(
            plan,
            command,
            &args,
            scope.command_site.as_ref(),
            author.flatten(),
            scope.callback_event,
        )?);
    }
    Ok(())
}

/// Whether a shared action reads a field that a press can find newer than the state.
pub(super) fn reads_fields(plan: &Plan, target: exact_plan::ActionsId) -> bool {
    let fields = crate::control::gesture_values::slots(plan);
    !fields.is_empty()
        && plan.any_instruction(vec![plan.action(target).body], |op| {
            op.op == Opcode::LoadSlot && fields.values().any(|slot| *slot == op.args[0] as u32)
        })
}

/// Whether an action that calls `target` can lengthen a stored list.
fn caller_joins(plan: &Plan, target: exact_plan::ActionsId) -> bool {
    plan.actions.iter().any(|caller| {
        plan.any_instruction(vec![caller.body], printer::joins_lists)
            && plan.any_instruction(vec![caller.body], |op| plan.direct_call(op) == Some(target))
    })
}

// A shared body can itself call another action. Reserve its name while
// lowering and discard the reservation if a probe refuses the body.
pub(super) fn shared_action(
    plan: &Plan,
    target: exact_plan::ActionsId,
    turns: bool,
    scope: &Scope,
    traps: &mut bool,
) -> Checked<()> {
    use std::fmt::Write;
    let functions = &plan.facts.action_functions;
    let id = target.0;
    if let Some(body) = functions.borrow().get(&id) {
        return crate::diagnostic::reject_if(body.is_empty(), "recursive action call");
    }
    let callee = plan.action(target);
    let gesture = reads_fields(plan, target);
    let lists = plan.any_instruction(vec![callee.body], |op| printer::list_work(&[*op]));
    let inner = Scope {
        gesture,
        counts_steps: lists && caller_joins(plan, target),
        action: Some(target),
        shared_stores: true,
        ordered: true,
        turns,
        instances: scope.instances,
        guarded_resource: scope.guarded_resource,
        qualified_keys: scope.qualified_keys,
        timer_clock: crate::admission::clock::reads(plan, callee.body),
        ..Scope::default()
    };
    functions.borrow_mut().insert(id, String::new());
    let body = lower_checked(plan, callee.body, &inner, None, traps, None).inspect_err(|_| {
        functions.borrow_mut().remove(&id);
    })?;
    let mut decl = format!("function _a{id}(k,$stores");
    decl.push_str(pick(gesture, ",e"));
    decl.push_str(pick(inner.timer_clock, ",$clockAt"));
    for i in 0..callee.params.len {
        write!(decl, ",p{i}").unwrap();
    }
    write!(decl, "){{{}}}", body.js).unwrap();
    functions.borrow_mut().insert(id, decl);
    Ok(())
}
