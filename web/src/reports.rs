//! A report reads its own frame, even when a different page is on top.
use crate::{active::reached, census::Census, expr::Scope, plan::Plan, resource::slots};
use exact_plan::{ActionsId, EventKind};
use std::collections::BTreeMap;

/// The compiler names each reader after its collector. Its single write
/// identifies the slot whose owner supplies the reader's scope.
pub(crate) fn readers(plan: &Plan) -> BTreeMap<u32, (u32, ActionsId)> {
    if !plan
        .handlers
        .iter()
        .any(|h| h.event == EventKind::Beforeunload)
    {
        return BTreeMap::new();
    }
    let collectors: BTreeMap<_, _> = plan
        .slots
        .iter()
        .enumerate()
        .filter_map(|(id, slot)| Some((plan.str(slot.name).strip_prefix("@collect:")?, id as u32)))
        .collect();
    plan.actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| {
            let key = plan
                .str(action.name)
                .strip_prefix("@read:")?
                .split('#')
                .next()?;
            let anchor = plan.write(action.writes.iter().next()?).slot;
            Some((anchor.0, (*collectors.get(key)?, ActionsId(index as u32))))
        })
        .collect()
}

// A reader attached to an arm local follows the same commit, rollback and
// retirement as a mutation observer. It never enters browser history.
pub(crate) fn mount(
    plan: &Plan,
    census: &mut Census,
    scope: &Scope,
    id: u32,
    index: usize,
) -> Option<String> {
    let &(collector, action) = reached(plan).reports.get(&id)?;
    let body = census.action_expression(plan, action, scope, &format!("report:{id}"));
    Some(format!(
        "routeLocal({index},k).report{collector}=()=>{{{body}}}"
    ))
}

// Shadow the false slot only in the dispatched handler, before any of its writes.
pub(crate) fn snapshot(plan: &Plan, census: &mut Census, site: &str) -> String {
    let reports = &reached(plan).reports;
    let mut out = String::new();
    if reports.is_empty() {
        return out;
    }
    for (i, &id) in slots(plan).iter().enumerate() {
        if !plan
            .str(plan.slots[id as usize].name)
            .starts_with("@collect:")
        {
            continue;
        }
        let mut reads = Vec::new();
        let mut locals = false;
        for (&anchor, &(collector, action)) in reports {
            if collector != id {
                continue;
            }
            if plan.slots[anchor as usize].owner.is_some() {
                locals = true;
            } else {
                let body = census.action_expression(plan, action, &Scope::default(), site);
                reads.push(format!("(()=>{{{body}}})()"));
            }
        }
        if locals {
            reads.push(format!("(()=>{{for(const row of routeLocals.values())if(row.report{id}?.())return true;return false}})()"));
        }
        if !reads.is_empty() {
            out.push_str(&format!("const s{i}={};", reads.join("||")));
        }
    }
    out
}
