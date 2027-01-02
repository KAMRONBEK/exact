//! One JavaScript function for a derive that a shared component reads more than once.
//!
//! Elsewhere a derive has a cached reader. In a component it can read the props of one call, so
//! each reader works it out again. A function passes the values it has found to the functions it
//! calls, so they work out a value once for each call from a reader, and only if a branch reads it.
use super::{entry, fns, printer, scope::NAMED, Checked, Entry, Helper, Scope};
use crate::plan::Plan;
use exact_plan::{bytecode::instructions, Opcode, TypeKind};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

/// The values found since a reader's call, each at the index of its derive.
const FOUND: &str = "$found";

#[derive(Default)]
pub(crate) struct Facts {
    /// How often the page's code reads each derive.
    readers: OnceCell<Vec<u32>>,
    /// What each derive printed in a scope passes, or `None` if its readers repeat it.
    functions: RefCell<HashMap<(u32, u8), Option<Function>>>,
}

struct Function {
    /// The places in [`environment`] of the names that the body reads.
    inputs: Vec<usize>,
    traps: bool,
}

#[cfg(test)]
thread_local! {
    /// Whether this test's builds repeat a derive at each read.
    pub(crate) static REPEATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn readers<'a>(plan: &'a Plan) -> &'a [u32] {
    plan.facts.component_derives.readers.get_or_init(|| {
        let mut readers = vec![0; plan.derives.len()];
        // Derives with equal bodies can share their code, and each of them reads its inputs.
        let derives: Vec<_> = plan.derives.iter().map(|d| d.body).collect();
        let bodies: HashSet<_> = derives.iter().copied().collect();
        let others = crate::active::reached(plan).codes.iter().copied();
        for code in others.filter(|code| !bodies.contains(code)).chain(derives) {
            for op in instructions(plan.code(code)).flatten() {
                if op.op == Opcode::LoadDerive {
                    readers[op.args[0] as usize] += 1;
                }
            }
        }
        readers
    })
}

/// A call of the function for derive `id`, or `None` if its readers repeat its body.
pub(super) fn call(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    traps: &mut bool,
) -> Checked<Option<Entry>> {
    #[cfg(test)]
    if REPEATED.get() {
        return Ok(None);
    }
    if scope.component_def.is_none()
        || !scope.shares_fns
        || scope.page
        || scope.visit.is_some()
        || scope.reply_slot.is_some()
        || scope.counts_steps
        || scope.inherits_steps
        || readers(plan)[id as usize] < 2
    {
        return Ok(None);
    }
    let d = &plan.derives[id as usize];
    let owner = scope.owner(plan, d.owner)?;
    let way = u8::from(scope.ordered)
        | u8::from(scope.turns) << 1
        | u8::from(scope.gesture) << 2
        | u8::from(scope.initializing) << 3;
    // The functions of `fn` bodies have no zero before their number.
    let name = format!("g0{}{id}", way + 10);
    let functions = &plan.facts.component_derives.functions;
    // A route hands its definitions to the page, so a later reader writes them again.
    let known = match functions.borrow().get(&(id, way)) {
        Some(function) => function.is_none() || plan.facts.printed_fns.borrow().contains_key(&name),
        None => false,
    };
    if !known {
        // The reader reports a refusal, with the place of its own code.
        let function = define(plan, id, &name, &owner).ok().flatten();
        functions.borrow_mut().insert((id, way), function);
    }
    let functions = functions.borrow();
    let Some(function) = &functions[&(id, way)] else {
        return Ok(None);
    };
    let names = environment(plan, &owner);
    let mut args: Vec<_> = function.inputs.iter().map(|&at| &*names[at]).collect();
    args.push(if scope.in_derive_function {
        FOUND
    } else {
        "[]"
    });
    if owner.shift() != 0 {
        owner.record_inherited_rows(plan, d.body);
    }
    *traps |= function.traps;
    let kind = plan.type_(d.ty).kind;
    Ok(Some(Entry {
        option: kind == TypeKind::Option,
        ..entry(
            format!("{name}({})", args.join(",")),
            printer::scalar_read(scope, kind),
        )
    }))
}

/// What the body of a derive can read of the component around it.
fn environment(plan: &Plan, owner: &Scope) -> Vec<String> {
    let mut names = vec!["k".to_owned()];
    if owner.gesture {
        names.push("e".into());
    }
    if owner
        .component_def
        .is_some_and(|(_, _, props, _)| props > 0)
    {
        names.push("$p".into());
    }
    names.extend(owner.values(plan));
    names
}

fn define(plan: &Plan, id: u32, name: &str, owner: &Scope) -> Checked<Option<Function>> {
    let mut traps = false;
    let value = printer::derive_body(plan, id, &owner.derive_function(), None, &mut traps)?;
    let names = environment(plan, owner);
    let plain = |name: &String| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'$');
    if value.js.len() <= NAMED || value.const_literal || !names.iter().all(plain) {
        return Ok(None);
    }
    let inputs = reads(&value.js, &names);
    let mut params: Vec<_> = inputs.iter().map(|&at| &*names[at]).collect();
    params.push(FOUND);
    let d = &plan.derives[id as usize];
    // Each read of an unsettled derive charges its list steps to the reader.
    let charged = d.unsettled
        && Helper::ListSteps.needed(plan)
        && crate::derive::effects(plan, d.body).list_steps;
    let body = match value.js {
        js if charged => js,
        // `none` is a value too.
        js if value.option => format!("({FOUND}[{id}]??=[{js}])[0]"),
        js => format!("{FOUND}[{id}]??={js}"),
    };
    let definition = format!("const {name}=({})=>{body};", params.join(","));
    fns::declare(plan, name, definition);
    Ok(Some(Function { inputs, traps }))
}

/// The places in `names` of those that `script` reads.
fn reads(script: &str, names: &[String]) -> Vec<usize> {
    let mut found = HashSet::new();
    fns::scan_js_code(script, |start, end| {
        let word = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$'));
        found.extend(script[start..end].split(word));
    });
    let used = (0..names.len()).filter(|&at| found.contains(&*names[at]));
    used.collect()
}
