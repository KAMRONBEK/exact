use super::*;

#[path = "expr_effects.rs"]
mod effects;
#[path = "expr_invoke.rs"]
mod invoke;
#[path = "expr_slots.rs"]
mod slots;
use slots::{checked_arm, list_budget, Slots};

fn pop(stack: &mut Slots) -> Checked<Entry> {
    stack.pop().ok_or("resource expression stack".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn lower_ops(
    plan: &Plan,
    code: Code,
    ops: &[exact_plan::bytecode::Instruction],
    calls: &[fns::Call],
    locals: Vec<Entry>,
    scope: &Scope,
    mut errors: Option<&mut Vec<CollectedError>>,
    traps: &mut bool,
    mut navigation: Option<&mut Navigation<'_>>,
) -> Checked<Entry> {
    let mut locals = Slots::new(locals);
    let mut stack = Slots::default();
    let mut send_key = None;
    let mut choices = Vec::<(Entry, usize, usize, usize, usize)>::new();
    let mut reads: std::collections::HashMap<u32, (usize, String)> = Default::default();
    let mut statements = String::new();
    let mut callback_reads = std::collections::BTreeSet::new();
    let mut projected_record = false;
    struct Join {
        end: usize,
        callbacks: usize,
        check: std::ops::Range<usize>,
        test: Entry,
        value: Option<Entry>,
        statements: String,
        prefix: usize,
        used: usize,
        base: usize,
    }
    // Positions refer to the enclosing statement buffer. Each arm takes its
    // own final check at the split, before the next arm can reuse that space.
    let check = std::cell::Cell::new(0..0);
    let mut joins: Vec<Join> = vec![];
    let mut indexed = None;
    // Open callbacks remember the caller's stack and the start of their statements.
    type Query = Option<(usize, printer::ListQuery)>;
    let mut callbacks: Vec<(usize, Slots, String, usize, Option<usize>, Query)> = vec![];
    // Deciding whether a page needs transactions can itself lower a derive
    // that calls this pure body.
    let transactional = scope.turns || scope.fn_arity == 0 && transactional(plan);
    let action = plan.is_action_body(code);
    let format_numbers = !scope.gesture
        && ops
            .iter()
            .any(|i| i.op == Opcode::Call && i.args[0] == Stdlib::FormatNumber as u64);
    let needs_order = || ops.iter().any(|i| printer::ordered_instruction(plan, i));
    let ordered = scope.inherits_steps
        || scope.page
        || transactional && !scope.alternatives && (scope.ordered || action) && needs_order();
    let counted = scope.inherits_steps
        || scope.page
        || scope.counts_steps
        || action && ops.iter().any(printer::joins_lists);
    let mut calls = if counted && !ordered { &[] } else { calls };
    let budget = counted.then_some(scope.page);
    let direct = ops.iter().any(|i| plan.direct_call(i).is_some());
    let defer_writes = scope.shared_stores
        || direct
        || action && analysis::defer_writes(plan, code, ops, ordered, transactional);
    // A forward jump can skip a store before its target. A store at the
    // join runs once even when a branch chooses its input.
    let mut end = 0;
    let straight_stores = defer_writes
        && !scope.shared_stores
        && !direct
        && ops.iter().all(|i| {
            if fns::target(i.op) {
                end = end.max(i.args[0] as usize);
            }
            i.op != Opcode::StoreSlot || i.pc >= end
        });
    // The loop that dispatches slot and operation pairs pays for itself
    // only when it replaces several closures. A shared body adds closures.
    let stores = ops.iter().filter(|i| i.op == Opcode::StoreSlot).count();
    let queued = defer_writes && !straight_stores && !scope.shared_stores && !direct && stores > 4;
    let mut deferred_stores = String::new();
    // Both arms can use the same function-scoped variables. At a join reserve
    // the larger range so later assignments cannot overwrite a captured value.
    let next = std::cell::Cell::new(0usize);
    // Outside ordered actions, block locals already use l0, l1 and so on.
    let prefix = if ordered { "l" } else { "$" };
    let temporary = || {
        let id = next.get();
        next.set(id + 1);
        format!("{prefix}{id}")
    };
    let temporary_id = |name: &str| name.strip_prefix('l')?.parse::<usize>().ok();
    let assign = |name: &str, value: &Entry, out: &mut String| {
        use std::fmt::Write;
        if name != value.js {
            write!(out, "var {name}={};", value.js).unwrap();
        }
    };
    let save = |value: &mut Entry, out: &mut String| {
        let name = temporary();
        assign(&name, value, out);
        value.js = name;
        value.const_literal = false;
    };
    let store_input = |stack: &mut Slots, out: &mut String| -> Checked<Entry> {
        let mut value = pop(stack)?;
        // A literal has no reads or checks to preserve before the writes.
        // A known value can still wrap a check.
        if defer_writes
            && !value.const_literal
            && !queued
            && (!ordered || temporary_id(&value.js).is_none())
            && serde_json::from_str::<serde::de::IgnoredAny>(&value.js).is_err()
        {
            save(&mut value, out);
        }
        Ok(value)
    };
    let remember_check = |start, end| {
        if !scope.page && scope.budget.is_none() {
            check.set(start..end);
        }
    };
    let checked = |value: &mut Entry, out: &mut String| {
        let start = out.len();
        save(value, out);
        remember_check(start, out.len());
    };
    let prove_id_text = scope.proof_kind == Some(analysis::ProofKind::IdText)
        || ops.iter().any(|i| crate::commands::dialog_command(plan, i));
    // Keep branch, opcode and result temporaries off the stack while
    // recursively lowering the body of an uncached derive.
    let mut remaining = ops.iter().enumerate().peekable();
    'ops: while let Some((at, i)) = remaining.next() {
        scope.spend(stack.last().map_or(0, Entry::longest))?;
        let mut consumed = None;
        let mut close_branches = || -> Checked<()> {
            loop {
                if joins
                    .last()
                    .is_some_and(|j| j.end == i.pc && j.callbacks == callbacks.len())
                {
                    let join = joins.pop().unwrap();
                    let no_used = next.get();
                    next.set(no_used.max(join.used));
                    let base = join.base;
                    let test = join.test;
                    let condition = test.condition();
                    let no_check = check.take();
                    let mut no_statements = statements.split_off(join.prefix);
                    let mut yes_statements = join.statements;
                    let pure = yes_statements.is_empty() && no_statements.is_empty();
                    let staged = ordered && !pure;
                    let (local_start, prior_locals) = locals.join()?;
                    let (stack_start, prior_stack) = stack.join()?;
                    // A branch with no result and no changed outer slots owns all its
                    // temporaries. A function lets the browser compile it on first use.
                    let isolated = join.value.is_none() && base == 0 && prior_locals.is_empty();
                    if action && staged && isolated {
                        for arm in [&mut yes_statements, &mut no_statements] {
                            if arm.len() >= 16 * 1024 && !arm.contains("const $arm=") {
                                *arm = format!("const $arm=function(){{{arm}}};$arm();");
                            }
                        }
                    }
                    for (prefix, values, saved, start) in [
                        ("l", &mut locals.values[..], prior_locals, local_start),
                        ("b", &mut stack.values[..base], prior_stack, stack_start),
                    ] {
                        let name = || format!("{prefix}{}_", i.pc);
                        let arms =
                            staged.then(|| (&mut yes_statements, &mut no_statements, name()));
                        merge_entries(values, saved, start, &condition, arms, scope)?;
                    }
                    let mut emit_branch = staged || join.value.is_none();
                    match join.value {
                        Some(mut yes) => {
                            reject_if(stack.len() != base + 1, "resource branch result shape")?;
                            let mut no = pop(&mut stack)?;
                            let arms = yes_statements.len()
                                + no_statements.len()
                                + condition.printed_len();
                            scope.spend(arms + yes.js.len() + no.js.len())?;
                            let js = if staged
                                && yes.js == no.js
                                && temporary_id(&yes.js).is_some()
                                && (join.check.is_empty() || no_check.is_empty())
                            {
                                yes.js.clone()
                            } else if staged {
                                let mut names = String::new();
                                let mut peel = |out: &mut String, result: &mut String, tail| {
                                    checked_arm(out, result, join.prefix, tail, &mut names);
                                };
                                peel(&mut yes_statements, &mut yes.js, join.check);
                                if condition.subject.is_some()
                                    || yes_statements.is_empty()
                                    || yes_statements != no_statements
                                {
                                    peel(&mut no_statements, &mut no.js, no_check);
                                }
                                // A name beyond the shorter arm's range is free in that
                                // arm. Let it write directly to the longer arm's result.
                                let result = if join.used > no_used { &yes } else { &no };
                                let common = condition.subject.is_none()
                                    && !yes_statements.is_empty()
                                    && yes_statements == no_statements;
                                let name = temporary_id(&result.js)
                                    .filter(|&id| !common && id >= join.used.min(no_used))
                                    .map_or_else(temporary, |_| result.js.clone());
                                if yes_statements.is_empty() && no_statements.is_empty() {
                                    let value = condition.select(&yes.js, &no.js);
                                    statements.push_str(&format!("var {names}{name}={value};"));
                                    remember_check(join.prefix, statements.len());
                                    emit_branch = false;
                                } else if common {
                                    // Save the decision before the shared checks. The result
                                    // needs a fresh name so the checks cannot overwrite it.
                                    statements.push_str(&format!(
                                        "var {names}{name}={};{yes_statements}{name}={name}?{}:{};",
                                        condition.js, yes.js, no.js
                                    ));
                                    emit_branch = false;
                                } else {
                                    if !names.is_empty() {
                                        names.pop();
                                        statements.push_str(&format!("var {names};"));
                                    }
                                    assign(&name, &yes, &mut yes_statements);
                                    assign(&name, &no, &mut no_statements);
                                }
                                name
                            } else if pure {
                                condition.select(&yes.js, &no.js)
                            } else {
                                let yes = format!("{yes_statements}return {};", yes.js);
                                let no = format!("{no_statements}return {};", no.js);
                                format!("(()=>{{{}}})()", condition.branch(&yes, &no))
                            };
                            let mut result = entry(js, yes.scalar && no.scalar);
                            result.style_type = yes.join_type(&no);
                            result.text_bound =
                                yes.text_bound.zip(no.text_bound).map(|(a, b)| a.max(b));
                            if scope.string_choices && (yes.empty || no.empty) {
                                let empty = test.arm(yes.empty);
                                result.empty = yes.empty && no.empty
                                    || choices.iter().any(|c| c.0.arm(true) == empty)
                                    || joins.iter().any(|j| j.test.arm(false) == empty);
                            }
                            result.needs_resource_projection =
                                yes.needs_resource_projection || no.needs_resource_projection;
                            if staged {
                                result.option = yes.option || no.option;
                            }
                            result.carried = yes.carried && no.carried;
                            result.forwards = yes.forwards && no.forwards;
                            if pure {
                                // Even when both arms agree, the test can still refuse.
                                let on_true = yes.condition_taken.or_else(|| yes.literal_bool());
                                let on_false = no.condition_taken.or_else(|| no.literal_bool());
                                result.condition_taken =
                                    on_true.filter(|out| Some(*out) == on_false);
                                if let Some(taken) = test.selected_arm(scope) {
                                    stack.push(if taken { yes } else { no });
                                } else {
                                    let choice = match test.negates {
                                        Some(positive) => (*positive, no, yes),
                                        None => (condition, yes, no),
                                    };
                                    let bounded = scope.credential_alternatives.is_some();
                                    stack.push(alternatives::choice(result, choice, bounded));
                                }
                                continue;
                            }
                            stack.push(result);
                        }
                        None if stack.len() == base => (),
                        None => return Err("resource statement branch leaves a value".into()),
                    }
                    if emit_branch {
                        statements.push_str(&condition.branch(&yes_statements, &no_statements));
                    }
                } else if callbacks.last().is_some_and(|c| c.0 == i.pc) {
                    check.take(); // A callback owns its own checks.
                    let (_, caller, call, start, predicate, query) = callbacks.pop().unwrap();
                    let filter = predicate.is_some();
                    let end = at;
                    let body = pop(&mut stack)?;
                    let at = locals.len() - 2;
                    reject_if(!stack.is_empty(), "callback result")?;
                    let item = &locals[at];
                    let style_type = if filter { item } else { &body }.style_type;
                    let empty = item.empty || filter && body.value == Some(Value::Bool(false));
                    locals.truncate(at);
                    stack = caller;
                    let simple = !scope.page
                        && statements.len() == start
                        && !(ordered && call.starts_with("$range("));
                    // The outer scan owns these locals. Keep them inside its
                    // branch so repeated branches can still share a function.
                    let reads = (action && callbacks.is_empty() && !callback_reads.is_empty())
                        .then(|| {
                            let names = std::mem::take(&mut callback_reads);
                            names.into_iter().collect::<Vec<_>>().join(",")
                        });
                    // A different branch can supply the list or the count at a join.
                    if let (Some(from), Some(test)) = (predicate, ops.get(end + 2)) {
                        if simple
                            && joins.last().is_none_or(|j| j.end > test.pc)
                            && callbacks.last().is_none_or(|c| c.0 > test.pc)
                        {
                            let range = from..end;
                            let reads = reads.as_deref();
                            if let Some(hit) = printer::filtered_count(
                                plan, ops, range, &call, at, &body.js, reads,
                            ) {
                                stack.push(hit);
                                consumed = Some(test.pc);
                                return Ok(());
                            }
                        }
                    }
                    let value = if simple {
                        body.js
                    } else {
                        let effects = statements.split_off(start);
                        format!("{{{effects}return {};}}", body.js)
                    };
                    let mut callback = format!("(a{at},a{})=>{value}", at + 1);
                    if let Some(names) = reads {
                        callback = format!("(({names})=>{callback})()");
                    }
                    let call = format!("{call}{callback})");
                    let mut result = Entry {
                        style_type,
                        empty,
                        ..entry(call, false)
                    };
                    if !simple || ordered && !filter && query.is_some() {
                        // Keep callback effects and ordered searches at their evaluation point.
                        checked(&mut result, &mut statements);
                    }
                    if let Some((last, query)) = query {
                        result = query.result(result);
                        consumed = Some(last);
                    }
                    stack.push(result);
                } else {
                    return Ok(());
                }
            }
        };
        close_branches()?;
        if let Some(last) = consumed {
            while remaining.next_if(|(_, op)| op.pc <= last).is_some() {}
            continue;
        }
        if stack.last().is_some_and(|value| scope.shortens(value)) {
            scope.shorten(stack.last_mut().unwrap());
        }
        // An inline wrapper can start at the same instruction as its first call.
        while let Some(shared) = fns::Call::at(plan, &mut calls, i.pc) {
            if let Some((mut value, refuses)) =
                shared.print(plan, &locals, ordered, counted, traps)?
            {
                if refuses {
                    save(&mut value, &mut statements);
                }
                stack.push(value);
                while remaining.next_if(|(_, i)| i.pc < shared.end).is_some() {}
                continue 'ops;
            }
        }
        if !reads.is_empty() && analysis::changes_inputs(i.op, defer_writes) {
            reads.clear();
        }
        let id = i.args[0] as u32;
        let state = || {
            slots(plan)
                .binary_search(&id)
                .map_err(|_| crate::bindings::missing::why(plan, id, code))
        };
        let unlowered = || format!("resource {:?} lowering", i.op);
        let frame = scope.frame(i.args[0]);
        let is_option = |ty| plan.type_(ty).kind == TypeKind::Option;
        let in_derive_callback = scope.pending_derives.is_some() && !callbacks.is_empty();
        let index_list = |ty| {
            in_derive_callback
                && !counted
                && !plan.facts.development
                && plan.type_(ty).kind == TypeKind::List
        };
        let next = (|| -> Checked<Option<Entry>> {
            let length =
                crate::derive::length_input(plan, &ops[at..], callbacks.last().map(|c| c.0));
            Ok(match i.op {
                Opcode::Str => {
                    let text = plan.str(exact_plan::StrId(id));
                    known(Value::str(text)).map(|mut value| {
                        if let Some(test) = scope.credential_alternatives {
                            value.credential.literal = test(text);
                        }
                        if value.js.len() >= 28 && fns::shares(scope) && !scope.timer_gate {
                            value.js = fns::intern_const_table(plan, &value.js);
                        }
                        value
                    })
                }
                Opcode::Number => known(Value::Number(i.number)),
                Opcode::Bool => known(Value::Bool(id != 0)),
                Opcode::Unit => Some(entry("undefined".into(), true)),
                Opcode::BindLocal => {
                    let mut value = pop(&mut stack)?;
                    // Constant probes discard the script. Give each dynamic binding
                    // a distinct name so repeated reads do not copy its initializer.
                    if scope.proof_kind == Some(analysis::ProofKind::Constant)
                        && value.value.is_none()
                    {
                        value.js = format!("l{at}");
                        value.const_literal = false;
                    } else if !scope.alternatives
                        && value.value.is_none()
                        && !value.simple_read()
                        && reused(&ops[at + 1..], locals.len())
                    {
                        if ordered {
                            save(&mut value, &mut statements);
                        } else {
                            let name = format!("l{}", locals.len());
                            value.binding = Some((value.js, statements.len()));
                            value.js = name;
                            value.const_literal = false;
                        }
                    }
                    locals.push(value);
                    None
                }
                Opcode::DropLocal => {
                    let local = locals.pop().ok_or("resource local")?;
                    if let Some((argument, start)) = local.binding {
                        if let Some(body) = stack.last_mut() {
                            body.js = printer::bind(plan, &local.js, &argument, &body.js);
                            body.const_literal = false;
                        } else {
                            let body = statements.split_off(start);
                            statements
                                .push_str(&format!("{{const {}={argument};{body}}}", local.js));
                        }
                    }
                    None
                }
                Opcode::LoadLocal => {
                    let mut value = locals.get(id as usize).ok_or("resource local")?.clone();
                    value.binding = None; // Only the declaring scope owns the initializer.
                    if scope.root_background && !value.option {
                        if let Some(slot) = value.slot {
                            value.value = crate::option_color::payload(plan, slot).map(Value::str);
                        }
                    }
                    Some(value)
                }
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    let (test, base) = if i.op == Opcode::JumpIfNone {
                        let top = stack.last_mut().ok_or("option match")?;
                        let test = printer::option_test(top, choices.len(), scope, *traps);
                        (test, stack.len() - 1)
                    } else {
                        (pop(&mut stack)?, stack.len())
                    };
                    locals.branch();
                    stack.branch();
                    choices.push((test, statements.len(), base, next.get(), id as usize));
                    None
                }
                Opcode::Unwrap => {
                    let mut value = pop(&mut stack)?;
                    if scope.string_choices {
                        finite_eval::unfold(plan, &mut value, scope, traps)?;
                    }
                    value.option = false;
                    value.option_tag = None;
                    value.value = match (scope.string_choices, value.value) {
                        (true, Some(Value::Option(Some(payload)))) => {
                            Some(payload.as_ref().clone())
                        }
                        _ => None,
                    };
                    if ordered
                        && !at
                            .checked_sub(1)
                            .is_some_and(|prior| ops[prior].op == Opcode::JumpIfNone)
                    {
                        save(&mut value, &mut statements);
                        statements.push_str(&format!(
                            "if({}===null)throw Error('UnwrapNone');",
                            value.js
                        ));
                    }
                    Some(value)
                }
                Opcode::Pop => pop(&mut stack).map(|_| None)?,
                Opcode::Jump => {
                    let (condition, prefix, base, start, _) =
                        choices.pop().ok_or("resource branch")?;
                    let yes = match stack.len().checked_sub(base) {
                        Some(0) => None,
                        Some(1) => Some(pop(&mut stack)?),
                        _ => return Err("resource branch stack shape".into()),
                    };
                    let yes_statements = statements.split_off(prefix);
                    let clean_locals = locals.switch()?;
                    let clean_stack = stack.switch()?;
                    let used = next.get();
                    // Merging surviving slots compares their printed expressions.
                    // Distinct values there need distinct names.
                    if ordered && clean_locals && clean_stack {
                        next.set(start);
                    }
                    joins.push(Join {
                        check: check.take(),
                        end: id as usize,
                        used,
                        callbacks: callbacks.len(),
                        test: condition,
                        value: yes,
                        statements: yes_statements,
                        prefix,
                        base,
                    });
                    None
                }
                Opcode::Map | Opcode::Filter => {
                    let source = pop(&mut stack)?;
                    // Neither search can consume a lookup outside its own arm or callback.
                    let boundary = joins
                        .last()
                        .map_or(usize::MAX, |j| j.end)
                        .min(callbacks.last().map_or(usize::MAX, |c| c.0));
                    if !counted && !plan.facts.development && scope.budget.is_none() {
                        if let Some(index) =
                            printer::column_index(&ops[at..], locals.len(), boundary)
                        {
                            indexed = Some(index);
                            remaining.nth(1);
                            return Ok(Some(source));
                        }
                    }
                    if let Some(slot) = printer::selection_slot(
                        plan,
                        code,
                        &ops[at..],
                        locals.len(),
                        callbacks.last().map(|c| c.0),
                    ) {
                        let selected = printer::load_slot(plan, scope, code, slot, false)?;
                        let mut count = printer::membership_count(&source.js, &selected.js, budget);
                        if counted {
                            *traps = true;
                            save(&mut count, &mut statements);
                        }
                        remaining.nth(2);
                        // When another branch supplies a list, leave the shared
                        // length read in place. It only needs this one property.
                        if joins.last().is_some_and(|join| join.end == id as usize) {
                            return Ok(Some(entry(format!("({{length:{}}})", count.js), false)));
                        }
                        remaining.next();
                        return Ok(Some(count));
                    }
                    if !plan.facts.development && !scope.page && !scope.inherits_steps {
                        if let Some((end, mut hit)) = printer::indexed_search(
                            plan,
                            ops,
                            at,
                            locals.len(),
                            &source,
                            counted,
                            &mut callback_reads,
                        ) {
                            if counted {
                                *traps = true;
                                save(&mut hit, &mut statements);
                            }
                            while remaining.next_if(|(_, i)| i.pc <= end).is_some() {}
                            return Ok(Some(hit));
                        }
                    }
                    let filter = i.op == Opcode::Filter;
                    let end = id as usize;
                    let body = &ops[at + 1..];
                    let query = if scope.page || plan.facts.development {
                        None
                    } else if filter {
                        printer::filter_query(plan, body, end, boundary, counted, locals.len())
                    } else if !counted && scope.budget.is_none() {
                        printer::boolean_search(plan, body, end, boundary)
                    } else {
                        None
                    };
                    let call = printer::list_callback(
                        plan,
                        &ops[..at],
                        &source.js,
                        filter,
                        scope.page,
                        counted,
                        query.map(|(_, query)| query),
                    );
                    let local = locals.len();
                    locals.push(Entry {
                        style_type: source.style_type,
                        empty: source.empty,
                        ..entry(format!("a{local}"), false)
                    });
                    locals.push(Entry {
                        style_type: Some(StyleType::Number),
                        ..entry(format!("a{}", local + 1), true)
                    });
                    callbacks.push((
                        end,
                        std::mem::take(&mut stack),
                        call,
                        statements.len(),
                        filter.then_some(at + 1),
                        query,
                    ));
                    None
                }
                Opcode::LoadSlot if plan.router.is_some_and(|r| r.0 == id) => {
                    Some(entry("nav".into(), false))
                }
                Opcode::LoadSlot if plan.str(plan.slots[id as usize].name) == "#made-key" => {
                    let mut value = entry("localMadeKey()".into(), true);
                    save(&mut value, &mut statements);
                    Some(value)
                }
                Opcode::LoadSlot => {
                    let mut value = printer::load_slot(plan, scope, code, id, format_numbers)?;
                    let slot = &plan.slots[id as usize];
                    if slot.owner.is_none() && index_list(slot.ty) {
                        value.callback_list = Some(('s', id));
                    }
                    Some(value)
                }
                Opcode::LoadDerive
                    if scope.visit.is_some() && plan.derives[id as usize].owner.is_some() =>
                {
                    let read = format!("visitDerives[{id}]([,{}])", scope.visit.unwrap());
                    Some(Entry {
                        option: is_option(plan.derives[id as usize].ty),
                        ..entry(read, false)
                    })
                }
                Opcode::LoadDerive
                    if scope
                        .component_def
                        .is_some_and(|(_, start, len, _)| id >= start && id < start + len) =>
                {
                    let (_, start, _, _) = scope.component_def.unwrap();
                    let prop_idx = id - start;
                    let ty = plan.derives[id as usize].ty;
                    Some(Entry {
                        option: is_option(ty),
                        ..entry(format!("$p[{prop_idx}]"), false)
                    })
                }
                _ if length.is_some() => length.map(|js| entry(js, false)),
                Opcode::LoadDerive
                    if plan.facts.derive_cache.get()
                        && !scope.alternatives
                        && scope.component_def.is_none()
                        && !capture_thunk(plan, &plan.derives[id as usize]) =>
                {
                    let d = &plan.derives[id as usize];
                    let kind = plan.type_(d.ty).kind;
                    let option = kind == TypeKind::Option;
                    let field = ops.get(at + 1).is_some_and(|next| next.op == Opcode::Field);
                    let mut read = crate::derive::read(plan, id, scope, field)?;
                    // A callback changes its arguments but keeps the enclosing
                    // row. Read lazily so an empty list or skipped branch cannot
                    // refuse. Development charges each read of a row's list steps.
                    let action_root = action
                        && !callbacks.is_empty()
                        && !plan.facts.development
                        && !scope.page
                        && d.owner.is_none();
                    let derive_read =
                        in_derive_callback && (d.owner.is_none() || !plan.facts.development);
                    if (derive_read || action_root)
                        && (!option || d.owner.is_none() && !plan.facts.development)
                    {
                        let name = format!("$d{id}");
                        // A missing option (null) is a completed read too.
                        read = if option {
                            format!("({name}??=[{read}])[0]")
                        } else {
                            format!("({name}??={read})")
                        };
                        callback_reads.insert(name);
                    } else if let Some(reads) = &scope.range_reads {
                        if d.owner.is_none() && !option {
                            reads.borrow_mut().insert(id);
                            read = format!("($d{id}??={read})");
                        }
                    }
                    Some(Entry {
                        option,
                        callback_list: (d.owner.is_none() && index_list(d.ty)).then_some(('d', id)),
                        ..entry(read, printer::scalar_read(scope, kind))
                    })
                }
                Opcode::LoadDerive => {
                    let option = is_option(plan.derives[id as usize].ty);
                    finite_eval::lazy_derive_entry(plan, id, scope, traps, option)?
                }
                Opcode::None => Some(Entry {
                    option: true,
                    option_tag: Some(false),
                    const_literal: true,
                    value: (scope.finite_items
                        || scope.optional_style
                        || scope.authored_data.enabled())
                    .then_some(Value::NONE),
                    ..entry("null".into(), true)
                }),
                Opcode::Some => {
                    let mut value = pop(&mut stack)?;
                    if value.option {
                        return Err("nested option needs a record around its inner option".into());
                    }
                    if scope.page && !value.scalar {
                        value.js = format!("pageValue({},1)", value.js);
                        save(&mut value, &mut statements);
                    }
                    Some(Entry {
                        option: true,
                        option_tag: Some(true),
                        value: (scope.finite_items
                            || scope.string_choices
                            || scope.authored_data.enabled())
                        .then(|| value.value.map(Value::some))
                        .flatten(),
                        ..value
                    })
                }
                Opcode::List | Opcode::Record => {
                    let n = match i.op {
                        Opcode::List => id as usize,
                        _ => plan.type_(TypesId(id)).fields.len as usize,
                    };
                    let values = stack.split_off(stack.len().checked_sub(n).ok_or("list items")?);
                    // A comparison consumes two records of the same type. If no other
                    // arm can supply the right one, compare the scalar fields directly.
                    if i.op == Opcode::Record
                        && n == 1
                        && values[0].scalar
                        && !scope.page
                        // Keep known records intact for constant folding. A live
                        // tag comparison can use the same field read as a match.
                        && (!scope.string_choices
                            || stack.last().is_some_and(|left| left.value.is_none() && left.simple_read()))
                        && ops.get(at + 1).is_some_and(|next| {
                            matches!(next.op, Opcode::Eq | Opcode::Ne)
                                && !joins.last().is_some_and(|j| j.end == next.pc)
                                && !callbacks.last().is_some_and(|c| c.0 == next.pc)
                        })
                    {
                        let left = pop(&mut stack)?;
                        stack.push(left.project(plan, scope, 0)?);
                        return Ok(values.into_iter().next());
                    }
                    if i.op == Opcode::Record
                        && n > 1
                        && scope.authored_data.live()
                        && ops.get(at + 1).is_some_and(|i| i.op == Opcode::Field)
                    {
                        let field = dataset::project_record(values, ops.get(at + 1))?;
                        projected_record = true;
                        return Ok(Some(field));
                    }
                    let (mut list, const_bounded) =
                        printer::collection(plan, scope, ops, at, &values);
                    if scope.page && n > 0 {
                        list.js = format!("pageValue({})", list.js);
                        save(&mut list, &mut statements);
                    } else if ordered
                        && i.op == Opcode::List
                        && values.len() > 1
                        && !const_bounded
                        && !printer::bounded_list(&values)
                    {
                        printer::check_list(plan, &mut list);
                        save(&mut list, &mut statements);
                    }
                    if scope.string_choices
                        || scope.credential_alternatives.is_some()
                        || (scope.finite_items
                            || matches!(scope.authored_data, dataset::Scope::NativeView))
                            && i.op == Opcode::List
                    {
                        list.value = values
                            .into_iter()
                            .map(|v| v.value)
                            .collect::<Option<Vec<_>>>()
                            .map(if i.op == Opcode::List {
                                Value::list
                            } else {
                                Value::record
                            });
                    }
                    Some(list)
                }
                Opcode::PendingMutation => Some(entry(format!("mutations[{id}].pending"), true)),
                Opcode::PendingKey => {
                    let key = stack.pop().ok_or("pending key")?.js;
                    Some(entry(
                        format!("sendKeys(mutations[{id}]).includes({key})"),
                        true,
                    ))
                }
                Opcode::SendKey => {
                    send_key = Some(stack.pop().ok_or("send key")?.js);
                    None
                }
                Opcode::FailedMutation => {
                    Some(entry(format!("(mutations[{id}].failure!==null)"), true))
                }
                Opcode::FailureMutation => Some(printer::unprojected_payload(format!(
                    "mutations[{id}].failure"
                ))),
                Opcode::Send => {
                    effects::send(
                        plan,
                        code,
                        (ops, at),
                        &mut stack,
                        send_key.take(),
                        &mut statements,
                    )?;
                    None
                }
                // Root state precedes the resource array. The keyboard is already known.
                Opcode::LoadResource
                    if scope.initializing
                        && plan.str(plan.resources[id as usize].name)
                            == exact_plan::page::KEYBOARD =>
                {
                    Some(entry(format!("[{}]", crate::shortcuts::KEYBOARD), false))
                }
                Opcode::LoadResource => Some(printer::resource_value(plan, id)),
                Opcode::PendingResource => Some(entry(format!("resources[{id}].pending"), true)),
                Opcode::FailedResource => Some(entry(format!("resources[{id}].failed"), true)),
                Opcode::FailureResource => Some(printer::resource_failure(format!(
                    "resources[{id}].failure"
                ))),
                Opcode::LoadItem => {
                    let field = ops
                        .get(at + 1)
                        .filter(|next| next.op == Opcode::Field)
                        .map(|next| next.args[0]);
                    scope.record_outer_item_read(plan, i.args[0], field);
                    let js = scope.item(plan, i.args[0]).ok_or_else(unlowered)?;
                    let scalar = crate::derive::scalar_page_item(plan, scope, i.args[0]);
                    let item = entry(js, scalar || scope.fixed_fields && id == 0);
                    Some(if scope.finite_items {
                        alternatives::item_alternatives(plan, scope, i.args[0], item)?
                    } else {
                        item
                    })
                }
                Opcode::LoadIndex => Some(entry(
                    scope.index(plan, i.args[0]).ok_or_else(unlowered)?,
                    true,
                )),
                Opcode::LoadParam => Some(Entry {
                    carried: navigation.as_ref().is_some_and(|nav| nav.carried == id),
                    id_text: prove_id_text
                        .then(|| {
                            let arg = scope.command_args?.iter().nth(id as usize)?;
                            plan.with_argument_proof(|proof| {
                                id_text(proof, plan.arg(arg).expr, scope)
                            })
                            .map(Box::new)
                        })
                        .flatten(),
                    ..entry(format!("p{id}"), false)
                }),
                Opcode::LoadBound if id == 0 && frame.is_none() && !plan.mutations.is_empty() => {
                    Some(printer::unprojected_payload("v".into()))
                }
                Opcode::LoadBound => {
                    scope.record_outer_item_read(plan, i.args[0], None);
                    let Some((Some(name), _, failure, _)) = frame else {
                        return Err(unlowered());
                    };
                    let js = if (scope.flat
                        || scope.shift > 0
                        || id > 0
                        || scope.derive_callees.is_some())
                        && scope.uses_route_frames(plan)
                    {
                        format!("items[{}]", scope.frame_offset(plan, i.args[0]))
                    } else {
                        name.clone()
                    };
                    Some(Entry {
                        failure: *failure,
                        needs_resource_projection: *failure,
                        ..entry(js, false)
                    })
                }
                Opcode::Eq | Opcode::Ne => {
                    let (b, a) = (pop(&mut stack)?, pop(&mut stack)?);
                    if let (true, true, Some(va), Some(vb)) =
                        (a.pure_known(), b.pure_known(), &a.value, &b.value)
                    {
                        let eq = va == vb;
                        known(Value::Bool(if i.op == Opcode::Eq { eq } else { !eq }))
                    } else {
                        let scalar = a.scalar || b.scalar;
                        if !scalar {
                            Helper::Equal.require(plan);
                        }
                        let args = [a, b];
                        Some(Entry {
                            scalar_text: true,
                            bool_val: true,
                            condition_key: scope.string_choices.then(|| {
                                let condition_args = args.each_ref().map(Entry::condition_identity);
                                primitive(i.op, &condition_args, scalar)
                            }),
                            ..entry(primitive(i.op, &args, scalar), true)
                        })
                    }
                }
                Opcode::CountScalars => {
                    let arg = pop(&mut stack)?;
                    if let Some(text) = arg.value.as_ref().and_then(Value::as_str) {
                        known(Value::Number(exact_core_eval::strings::scalar_length(text)))
                    } else {
                        Helper::CountScalars.require(plan);
                        let mut count = entry(primitive(i.op, &[arg], true), true);
                        count.scalar_text = true;
                        Some(count)
                    }
                }
                op if let Some(n) = primitive_arity(op) => {
                    let mut args = stack.split_off(stack.len().checked_sub(n).ok_or("operands")?);
                    if op == Opcode::Not && args[0].pure_known() {
                        if let Some(Value::Bool(value)) = args[0].value {
                            return Ok(known(Value::Bool(!value)));
                        }
                    }
                    let mut value = if op == Opcode::Concat {
                        let folded = if scope.string_choices {
                            for arg in &mut args {
                                finite_eval::unfold(plan, arg, scope, traps)?;
                            }
                            finite_eval::concat_choices(&args[0], &args[1], scope)?
                        } else {
                            fold_concat(&args)
                        };
                        folded.unwrap_or_else(|| {
                            let mut value = entry(primitive(op, &args, true), true);
                            if prove_id_text && !scope.string_choices {
                                let right = args[1].id_text();
                                value.id_text =
                                    Some(Box::new(IdText::concat(args[0].id_text(), right)));
                            }
                            value
                        })
                    } else if scope.string_choices && op == Opcode::Not {
                        match &args[0].negates {
                            Some(positive) => Entry {
                                condition_key: positive.key.clone(),
                                ..entry(positive.js.clone(), true)
                            },
                            None => Entry {
                                negates: Some(Box::new(args[0].condition())),
                                ..entry(primitive(i.op, &args, true), true)
                            },
                        }
                    } else {
                        entry(primitive(op, &args, true), true)
                    };
                    if op == Opcode::Concat {
                        value.text_bound = args[0]
                            .text_bound
                            .zip(args[1].text_bound)
                            .and_then(|(a, b)| a.checked_add(b));
                        if scope.numeric_style.is_some() {
                            value.template = finite_eval::Template::join(&args[0], &args[1]);
                        }
                        if scope.credential_alternatives.is_some() {
                            value = alternatives::attach(
                                value,
                                alternatives::concat(&args[0], &args[1]),
                            );
                        }
                        let limit = exact_plan::strings::MAX_STRING;
                        if ordered && value.text_bound.is_none_or(|b| b > limit) {
                            Helper::CheckedConcat.require(plan);
                            *traps = true;
                            value.value = None;
                            value.js = checked_concat(&args[0].js, &args[1].js);
                            value.const_literal = false;
                            if !consumes_concat(
                                &ops[at + 1..],
                                &args,
                                scope,
                                calls.first().map(|c| c.start),
                                joins.last().map(|j| j.end),
                                callbacks.last().map(|c| c.0),
                            ) {
                                checked(&mut value, &mut statements);
                            }
                        }
                    } else if matches!(
                        op,
                        Opcode::Lt | Opcode::Le | Opcode::Gt | Opcode::Ge | Opcode::Not
                    ) {
                        value.scalar_text = true;
                        value.bool_val = true;
                    } else {
                        value.scalar_text = args.iter().all(|a| a.scalar_text);
                        if ordered && matches!(op, Opcode::Div | Opcode::Rem) {
                            checked(&mut value, &mut statements);
                        }
                    }
                    Some(value)
                }
                Opcode::Field if std::mem::take(&mut projected_record) => None,
                Opcode::Field => {
                    let mut record = pop(&mut stack)?;
                    // An inlined component can forward a record through several
                    // arm-owned derives. Keep the read, but inspect its fields.
                    if scope.string_choices && scope.optional_style {
                        while record.lazy_derive.is_some() {
                            finite_eval::unfold(plan, &mut record, scope, traps)?;
                        }
                    }
                    if record.failure && id == 1 && !crate::resource::sources::has_messages(plan) {
                        return Err("the page has no message for this failure".into());
                    }
                    let known = (record.value.is_some() || scope.credential_alternatives.is_some())
                        .then(|| alternatives::field(&record, id as usize));
                    let printed = record.project(plan, scope, id)?;
                    Some(match known {
                        Some(value) => alternatives::attach(printed, value),
                        None => printed,
                    })
                }
                Opcode::CallFn | Opcode::Call => Some(invoke::lower(
                    plan,
                    &ops[at..],
                    scope,
                    &mut stack,
                    &mut indexed,
                    navigation.as_deref_mut(),
                    &mut callback_reads,
                    traps,
                    ordered,
                    budget,
                    |value| checked(value, &mut statements),
                )?),
                Opcode::MoreResource | Opcode::RetryResource => {
                    let demand = choose(i.op == Opcode::MoreResource, "more", "retry");
                    statements.push_str(&format!("pageDemand({id},'{demand}');"));
                    None
                }
                Opcode::Refresh => {
                    // The store before it asks for one visit.
                    if at > 0 && crate::visit_status::asks(plan, &ops[at - 1]) == Some(id) {
                        return Ok(None);
                    }
                    let effect = match (
                        transactional,
                        scope.guarded_resource
                            || guarded(plan, None)
                            || crate::mutation::can_cycle_gates(plan),
                    ) {
                        (true, _) => format!("forced.add({id});"),
                        _ if !statements.is_empty() => {
                            return Err("resource action has several effects".into());
                        }
                        (false, true) => format!("refresh({id},true);"),
                        (false, false) => format!("ask({id},true);"),
                    };
                    statements.push_str(&effect);
                    None
                }
                Opcode::StoreSlot if plan.router.is_some_and(|r| r.0 == id) => {
                    let value = store_input(&mut stack, &mut statements)?;
                    if let Some(nav) = navigation.as_mut() {
                        nav.forwards = Some(
                            nav.forwards.is_none()
                                && value.forwards
                                && callbacks.is_empty()
                                && choices.is_empty()
                                && joins.is_empty(),
                        );
                    }
                    let capture = crate::routes::declared(plan).capture_on_write;
                    let input = if queued { "v" } else { &value.js };
                    let store = if capture {
                        format!("nav=routeStore({input})")
                    } else {
                        format!("nav={input}")
                    };
                    if queued {
                        statements.push_str(&format!("$stores.push(v=>{store},{});", value.js));
                    } else if straight_stores {
                        deferred_stores.push_str(&format!("{store};"));
                    } else if defer_writes {
                        statements.push_str(&format!("$stores.push(()=>{store});"));
                    } else {
                        statements.push_str(&format!("{store};"));
                    }
                    None
                }
                Opcode::StoreSlot => {
                    if let Some(family) = crate::visit_status::asks(plan, i) {
                        let visit = store_input(&mut stack, &mut statements)?;
                        statements.push_str(&format!("forced.add('{family}:'+{});", visit.js));
                        return Ok(None);
                    }
                    let slot = &plan.slots[id as usize];
                    if plan.str(slot.name).starts_with("#point:") {
                        let value = pop(&mut stack)?;
                        statements.push_str(&crate::local_collection::point(plan, id, &value.js)?);
                        return Ok(None);
                    }
                    // A report's destination identifies the owner. It never receives a write.
                    if plan.str(slot.name).starts_with("@report:") {
                        let value = pop(&mut stack)?;
                        statements.push_str(&format!("return {};", value.js));
                        return Ok(None);
                    }
                    let mut value = store_input(&mut stack, &mut statements)?;
                    // A queued store evaluates its input here. Only the check and the
                    // write wait until all the action's reads have completed.
                    let input = queued.then(|| std::mem::replace(&mut value.js, "v".into()));
                    let value =
                        crate::list_maximum::write(plan, slot.ty, value.js, plan.str(slot.name));
                    let site = finite_writes::Site::Store(code, i.pc);
                    let value = match finite_writes::store_check(plan, slot.ty, site) {
                        Some(check) => format!("{check}({value},{})", quote(plan.str(slot.name))),
                        None => value,
                    };
                    if !transactional && !statements.is_empty() {
                        return Err("resource action has several writes".into());
                    }
                    let value = match slot.persist {
                        true => crate::web_persist::forget(plan, &ops[at + 1..], state()?, value),
                        false => value,
                    };
                    let store = match (transactional, input.as_deref()) {
                        _ if plan
                            .conditional_mutations()
                            .get(&id)
                            .is_some_and(|&i| plan.mutation_status(i).is_some()) =>
                        {
                            let index = plan.conditional_mutations()[&id];
                            format!("write(~mutationInstance({index},k),{value});")
                        }
                        _ if (scope.instances || scope.component_def.is_some())
                            && plan.instance_value(id) =>
                        {
                            format!("routeWrite({},k,{value});", state()?)
                        }
                        (false, _) => format!("s{}={value};", state()?),
                        (true, Some(raw)) if value == "v" => {
                            // A plain write needs just its slot number and input.
                            let slot = state()?;
                            statements.push_str(&format!("$stores.push({slot},{raw});"));
                            return Ok(None);
                        }
                        (true, _) => format!("write({},{value});", state()?),
                    };
                    if let Some(input) = input {
                        statements.push_str(&format!("$stores.push(v=>{{{store}}},{input});"));
                    } else if straight_stores {
                        deferred_stores.push_str(&store);
                    } else if defer_writes {
                        statements.push_str(&format!("$stores.push(()=>{{{store}}});"));
                    } else {
                        statements.push_str(&store);
                    }
                    None
                }
                Opcode::Return => None,
                Opcode::CallActionProp => {
                    let at = stack
                        .len()
                        .checked_sub(i.args[1] as usize)
                        .ok_or("action arguments")?;
                    let args = stack.split_off(at);
                    let target = exact_plan::ActionsId(id);
                    if let Some(nav) = navigation.as_mut() {
                        let plain = callbacks.is_empty() && choices.is_empty() && joins.is_empty();
                        nav.call(plan, target, &args, plain);
                    }
                    let mut args: Vec<String> = args.into_iter().map(|v| v.js).collect();
                    if let Some((def, prop)) = plan.component_action_prop(target) {
                        if !scope.component_def.is_some_and(|d| d.0 == def.0) {
                            return Err("action prop outside its component".into());
                        }
                        let handler = scope.command_site.as_ref().map(|site| site.event);
                        if handler.is_some() || scope.callback_event {
                            args.extend(crate::commands::callback_event(plan, target, handler)?);
                        }
                        statements.push_str(&format!("$f[{prop}]({});", args.join(",")));
                    } else {
                        effects::shared_action(plan, target, transactional, scope, traps)?;
                        statements
                            .push_str(&format!("_a{id}(typeof k==='undefined'?null:k,$stores"));
                        if effects::reads_fields(plan, target) {
                            statements.push_str(choose(scope.gesture, ",e", ",{}"));
                        }
                        if crate::admission::clock::reads(plan, plan.action(target).body) {
                            // Both bodies read the time of the turn once.
                            let clock = choose(scope.timer_clock, "$clockAt", "actionElapsed()");
                            statements.push_str(&format!(",{clock}"));
                        }
                        for arg in args {
                            statements.push(',');
                            statements.push_str(&arg);
                        }
                        statements.push_str(");");
                    }
                    None
                }
                Opcode::Command => {
                    effects::command(plan, (ops, at), scope, &mut stack, &mut statements)?;
                    None
                }
                Opcode::NativeProps if scope.authored_data.group(ops, at) => Some(
                    scope.lower_group(plan, stack.arguments(2 * id as usize), id, &ops[..at])?,
                ),
                Opcode::NativeProps if errors.is_some() => {
                    stack.truncate(
                        stack
                            .len()
                            .checked_sub(id as usize * 2)
                            .ok_or("refused operation arguments")?,
                    );
                    errors.as_mut().unwrap().push(CollectedError {
                        message: unlowered(),
                        command_pc: None,
                    });
                    Some(entry("undefined".into(), true))
                }
                op => {
                    let js = page_read(plan, op, id).ok_or_else(unlowered)?;
                    let row = exact_plan::ResourcesId(id);
                    if plan.pagination(row).is_none()
                        && !(op == Opcode::CurrentResource && plan.resource(row).each.is_empty())
                    {
                        return Err("current(x) on the web cannot read a resource with `for`. Compare a field of the answer with what was asked for".into());
                    }
                    Some(if op == Opcode::FailureMoreResource {
                        printer::resource_failure(js)
                    } else {
                        entry(js, true)
                    })
                }
            })
        })();
        // A derive without a component, cached or lazy read needs its body here.
        let next = match next {
            Ok(None) if i.op == Opcode::LoadDerive => {
                printer::inline_derive(plan, id, scope, errors.as_deref_mut(), traps).map(Some)
            }
            other => other,
        };
        let push = || -> Checked<()> {
            let next = match next {
                Ok(next) => next,
                Err(e) => match errors.as_mut() {
                    None => return Err(e),
                    Some(errors) => {
                        errors.push(CollectedError {
                            message: e,
                            command_pc: matches!(i.op, Opcode::Command | Opcode::Send)
                                .then_some(i.pc),
                        });
                        match i.op {
                            Opcode::StoreSlot
                            | Opcode::Refresh
                            | Opcode::MoreResource
                            | Opcode::RetryResource
                            | Opcode::Send
                            | Opcode::SendKey
                            | Opcode::CallActionProp
                            | Opcode::Command => {
                                statements.push(';');
                                None
                            }
                            _ => Some(Entry {
                                option: i.op == Opcode::Some
                                    || i.op == Opcode::Call
                                        && Stdlib::from_wire(id as u8).is_some_and(optional_result),
                                ..entry("undefined".into(), false)
                            }),
                        }
                    }
                },
            };
            if let Some(mut value) = next {
                value.style_input(plan, scope, i);
                // A direct return already evaluates the read once, in order.
                if ordered
                    && i.op == Opcode::LoadDerive
                    && !matches!(ops, [_, ret] if ret.op == Opcode::Return)
                    && crate::derive::read_may_refuse(plan, id)
                {
                    let reader =
                        scope.pending_derives.is_some() && !scope.page && scope.budget.is_none();
                    if (action || reader)
                        && callbacks.is_empty()
                        && crate::derive::share_checked_read(plan, id)
                    {
                        if let Some((_, name)) = reads.get(&id).filter(|(end, _)| i.pc < *end) {
                            value.js.clone_from(name);
                        } else {
                            checked(&mut value, &mut statements);
                            // The innermost arm ends at its alternative or its join.
                            // Its temporary is only initialized along that path.
                            let yes = choices.last().map_or(usize::MAX, |c| c.4);
                            let no = joins.last().map_or(usize::MAX, |j| j.end);
                            reads.insert(id, (yes.min(no), value.js.clone()));
                        }
                    } else {
                        checked(&mut value, &mut statements);
                    }
                }
                stack.push(value);
            } else if matches!(i.op, Opcode::Str | Opcode::Number | Opcode::Bool) {
                return Err(unlowered());
            }
            Ok(())
        };
        push()?;
    }
    let finish = || {
        if !choices.is_empty() || !joins.is_empty() {
            return Err("unclosed resource branch".into());
        }
        if counted && !scope.inherits_steps && printer::list_work(ops) {
            statements.insert_str(0, &list_budget(plan, ops, scope.page));
        }
        if !callback_reads.is_empty() {
            let declarations = callback_reads
                .iter()
                .map(|name| format!("let {name};"))
                .collect::<String>();
            statements.insert_str(0, &declarations);
        }
        match (statements.is_empty(), stack.len()) {
            // Every input can be a literal, leaving only the deferred writes.
            (_, 0) if straight_stores => {
                statements.push_str(&deferred_stores);
                Ok(entry(statements, false))
            }
            // Writes and effects emit statements. Ordered lowering also emits
            // each required check before a local can discard its value.
            (true, 0) if action && (ordered || !needs_order()) => Ok(entry(String::new(), false)),
            (true, 1) => Ok(stack.pop().unwrap()),
            (false, 0) if defer_writes && !queued && !scope.shared_stores => Ok(entry(
                format!("const $stores=[];{statements}for(const $store of $stores)$store();"),
                false,
            )),
            (false, 0) if queued => Ok(entry(
                format!(
                    "const $stores=[];{statements}for(let i=0;i<$stores.length;){{\
                        const f=$stores[i++],v=$stores[i++];typeof f==='number'?write(f,v):f(v)}}"
                ),
                false,
            )),
            (false, 0) => Ok(entry(statements, false)),
            (false, 1) if ordered || !callback_reads.is_empty() => {
                let mut result = stack.pop().unwrap();
                result.js = format!("(()=>{{{statements}return {};}})()", result.js);
                result.const_literal = false;
                Ok(result)
            }
            _ if action => Err(
                "The web build cannot preserve this action’s result. Use the value in a state assignment or remove the unused expression.".into(),
            ),
            _ => Err("The web build needs one value here. Move state changes into an action and use a single expression.".into()),
        }
    };
    finish()
}
