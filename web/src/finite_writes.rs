//! Which records, lists and options can get a number that is not finite.
//!
//! The runner checks every number inside an argument and a stored value. Only arithmetic
//! makes such a number from finite inputs, so this follows its results to the values that
//! an action receives and stores.
use super::Graph;
use crate::plan::Plan;
use exact_plan::{
    bytecode::Instruction, ActionsId, Code, DerivesRow, Opcode, ParamsId, Stdlib, TypesId,
};
use std::collections::{BTreeSet, HashSet};

/// Where a value enters an action or a slot.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Site {
    /// The expression of an argument.
    Argument(Code),
    /// What a child passes to a bound action, by the binding and the parameter's position.
    Passed(u32, usize),
    /// A store, by its action's body and position.
    Store(Code, usize),
    /// The record, list or option of a derive.
    Derive(u32),
}

#[derive(Default)]
pub(super) struct Numbers {
    results: Vec<usize>,
    checks: Vec<(Site, usize)>,
}

/// The number that this instruction leaves, after the one before it. The sign does not matter.
pub(super) fn literal(op: &Instruction, before: Option<f64>) -> Option<f64> {
    match op.op {
        Opcode::Number => Some(op.number),
        Opcode::Neg => before,
        _ => None,
    }
}

/// Whether every finite left operand gives a finite result with this right operand.
fn stays_finite(op: Opcode, right: Option<f64>) -> bool {
    let size = right.map_or(f64::NAN, f64::abs);
    match op {
        // Half the distance between the two largest doubles is 2^970.
        Opcode::Add | Opcode::Sub => size < 9e291,
        Opcode::Mul => size <= 1.0,
        Opcode::Div => size >= 1.0,
        Opcode::Rem => size > 0.0,
        _ => false,
    }
}

/// Whether the page always checks this derive where it reads it. A derive of a row can read a
/// field without a check.
pub(crate) fn derive_checked(plan: &Plan, derive: &DerivesRow) -> bool {
    derive.owner.is_none()
        && crate::active::numeric(plan, derive.ty)
        && crate::resource::guarded(plan, None)
        && !crate::expr::capture_thunk(plan, derive)
}

/// The operands whose numbers reach the result of a call: a bound, an index or a key does not.
fn sources<'a>(op: &Instruction, args: &'a [usize]) -> &'a [usize] {
    use Stdlib::{At, Slice, SortBy};
    let first = [At, Slice, SortBy].map(|function| function as u64);
    let call = op.op == Opcode::Call && first.contains(&op.args[0]);
    &args[..if call { 1 } else { args.len() }]
}

impl Graph {
    pub(super) fn carries(&self, function: Stdlib) -> bool {
        use Stdlib::*;
        if self.numbers.is_none() {
            return crate::address_check::carries(function);
        }
        crate::expr::scalar_math(function)
            || matches!(
                function,
                Sum | First | At | Slice | Concat | Flat | SortBy | CalendarDiff
            )
    }

    /// The value that an instruction makes from its operands.
    pub(super) fn result(&mut self, op: &Instruction, args: &[usize], right: Option<f64>) -> usize {
        if self.numbers.is_none() {
            return self.value(args.iter().copied());
        }
        let value = self.value(sources(op, args).iter().copied());
        let right = right.filter(|_| args.last() == Some(&self.clean));
        let origin = crate::derive::arithmetic(op) && !stays_finite(op.op, right);
        if let Some(numbers) = self.numbers.as_mut().filter(|_| origin) {
            numbers.results.push(value);
        }
        value
    }

    /// End a value's way at the check of its site, which refuses what is not finite.
    pub(super) fn stop(&mut self, plan: &Plan, ty: TypesId, site: Site, value: usize) {
        let checks = holds_number(plan, ty) && !known(plan, ty, site);
        if let Some(numbers) = self.numbers.as_mut().filter(|_| checks) {
            numbers.checks.push((site, value));
        }
    }

    /// The way of an argument to the parameter at this index, after the action's first one.
    pub(super) fn argument(
        &mut self,
        plan: &Plan,
        (action, index): (ActionsId, usize),
        site: Site,
        value: usize,
        first: usize,
    ) {
        let param = plan.action(action).params.iter().nth(index);
        match param.filter(|&param| self.numbers.is_some() && checks(plan, action, param)) {
            Some(param) => self.stop(plan, plan.param(param).ty, site, value),
            None => self.edge(value, first + index),
        }
    }
}

/// Whether the page checks this argument where it is written. The runner checks no captured
/// value, and it checks what a child passes when the bound action receives it. Only a page with
/// arithmetic of its own has that later check.
fn checks(plan: &Plan, action: ActionsId, param: ParamsId) -> bool {
    !plan.str(plan.param(param).name).starts_with('@')
        && (plan.component_action_prop(action).is_none() || !crate::resource::guarded(plan, None))
}

fn reached(plan: &Plan) -> Result<HashSet<Site>, String> {
    let mut graph = Graph::new(plan)?;
    let frame = |graph: &Graph, arm: usize, depth: usize| {
        let arms = plan.lexical_arms(Some(exact_plan::ArmsId(arm as u32)));
        arms.get(depth)
            .map_or(graph.clean, |(arm, _)| graph.arms + arm.0 as usize)
    };
    let arms = 0..plan.arms.len();
    graph.scopes = arms.clone().map(|arm| frame(&graph, arm, 0)).collect();
    graph.outer_arms = arms.map(|arm| frame(&graph, arm, 1)).collect();
    graph.numbers = Some(Numbers::default());
    graph.walk(plan)?;
    let numbers = graph.numbers.take().unwrap_or_default();
    let marked = graph.close(&numbers.results);
    let reached = numbers.checks.into_iter();
    Ok(reached
        .filter_map(|(site, value)| marked[value].then_some(site))
        .collect())
}

fn holds_number(plan: &Plan, ty: TypesId) -> bool {
    let (mut pending, mut seen) = (vec![ty], BTreeSet::new());
    while let Some(id) = pending.pop() {
        let ty = plan.type_(id);
        if ty.kind == exact_plan::TypeKind::Number {
            return true;
        }
        if seen.insert(id.0) {
            pending.extend(ty.elem);
            pending.extend(ty.fields.iter().map(|field| plan.field(field).ty));
        }
    }
    false
}

/// Whether the page checks a plain number here because its arithmetic can reach any of them.
fn known(plan: &Plan, ty: TypesId, site: Site) -> bool {
    let code = match site {
        Site::Argument(code) => Some(code),
        Site::Store(..) | Site::Derive(_) => None,
        Site::Passed(..) => return false,
    };
    crate::active::numeric(plan, ty) && crate::resource::guarded(plan, code)
}

/// Only a page with arithmetic carries the checks and runs every action as a turn. Without the
/// proof, as for code that the graph cannot read, it checks every value that holds a number.
fn arrives(plan: &Plan, ty: TypesId, site: Site) -> bool {
    crate::resource::guarded(plan, None) && holds_number(plan, ty) && {
        let reached = plan.facts.finite_writes.get_or_init(|| reached(plan).ok());
        (reached.as_ref()).is_none_or(|sites| sites.contains(&site))
    }
}

/// The function that refuses a value of this type.
fn function(plan: &Plan, ty: TypesId) -> &'static str {
    plan.facts.expr_finite.set(true);
    if crate::active::numeric(plan, ty) {
        return "finite";
    }
    crate::expr::Helper::FiniteParts.require(plan);
    "$finite"
}

/// The function that checks an argument before its action runs.
pub(crate) fn argument_check(
    plan: &Plan,
    action: ActionsId,
    param: ParamsId,
    site: Site,
) -> Option<&'static str> {
    let row = plan.param(param);
    (checks(plan, action, param) && store_checked(plan, row.ty, site))
        .then(|| function(plan, row.ty))
}

pub(crate) fn store_checked(plan: &Plan, ty: TypesId, site: Site) -> bool {
    known(plan, ty, site) || arrives(plan, ty, site)
}

/// The function that checks a value before its action stores it.
pub(crate) fn store_check(plan: &Plan, ty: TypesId, site: Site) -> Option<&'static str> {
    store_checked(plan, ty, site).then(|| function(plan, ty))
}

/// Check the result and count the evaluation whether the derive is inlined or cached.
pub(crate) fn finish_derive(plan: &Plan, id: u32, body: &mut String, cached: bool) -> bool {
    let row = &plan.derives[id as usize];
    let name = plan.str(row.name);
    let guarded = !crate::expr::capture_thunk(plan, row) && crate::resource::guarded(plan, None);
    // The runner checks a component value read on demand when an action receives or stores it.
    let parts = guarded
        && !row.unsettled
        && !name.starts_with('@')
        && arrives(plan, row.ty, Site::Derive(id));
    let checked = guarded && (cached || crate::active::numeric(plan, row.ty) || parts);
    if checked {
        let check = if parts {
            function(plan, row.ty)
        } else {
            plan.facts.expr_finite.set(true);
            "finite"
        };
        *body = format!("{check}({body},{})", crate::resource::quote(name));
    }
    if plan.facts.development {
        *body = format!("($work.derives[{id}]=($work.derives[{id}]||0)+1,{body})");
    }
    checked
}

#[cfg(test)]
#[path = "finite_writes_tests.rs"]
mod tests;
