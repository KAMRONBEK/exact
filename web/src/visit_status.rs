//! The status of the request that each visit of a route's screen owns (LLP 1212 D2).
//!
//! The page writes the slots that the compiler declares each time it reads a family's members.
use crate::app_data::esm;
use crate::plan::Plan;
use crate::resource::sources;
use exact_plan::VisitStatus;

/// The slots that the document reads, each with its variable, resource and status.
fn told<'a>(plan: &'a Plan) -> impl Iterator<Item = (usize, usize, VisitStatus)> + 'a {
    plan.visit_status().filter_map(|(slot, resource, status)| {
        let variable = crate::resource::slots(plan).binary_search(&slot.0).ok()?;
        Some((variable, resource.0 as usize, status))
    })
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    told(plan).next().is_some()
}

/// The function of a family that lists the visits for each status that a screen reads.
pub(crate) fn member(plan: &Plan, row: &exact_plan::ResourcesRow) -> String {
    let own = |id: usize| plan.resources[id].name == row.name;
    let own: Vec<_> = told(plan).filter(|&(_, id, _)| own(id)).collect();
    if own.is_empty() {
        return String::new();
    }
    let mut tell = String::new();
    if own.iter().any(|row| row.2 == VisitStatus::Current) {
        // A closed gate drops the answer. A refresh of the same question keeps it.
        let shared = crate::control_emission::pick(
            sources::shares_answers(plan),
            "||r.answer!=null&&r.answer===$answerKey(r)",
        );
        let asked = asked(plan, row);
        tell = format!("for(const r of rows)if(!r.enabled)r.answered=null;else if((!r.pending{shared})&&!r.failed&&!r.empty)r.answered={asked};");
    }
    tell.push_str("let next;");
    for &(variable, _, status) in &own {
        let (holds, value) = match status {
            VisitStatus::Pending => ("r.pending".to_owned(), "key"),
            VisitStatus::Failed => ("r.failed".to_owned(), "key"),
            VisitStatus::Current => (
                format!("r.enabled&&r.answered==={}", asked(plan, row)),
                "key",
            ),
            VisitStatus::Failures => ("r.failed".to_owned(), "failure"),
        };
        tell.push_str(&format!("next=rows.filter(r=>{holds}).map(r=>r.{value});if(!cacheEqual(next,s{variable}))s{variable}=next;"));
    }
    format!("tell:rows=>{{{tell}}},")
}

/// What the member `r` asked last, without the values after `with`, which only repeat a request.
fn asked(plan: &Plan, row: &exact_plan::ResourcesRow) -> String {
    let own = row.args.len as usize - row.context as usize;
    if sources::tracks_inputs(plan) && !esm::resource(plan, row) {
        format!("JSON.stringify(r.identity.slice(0,{own}))")
    } else if row.context != 0 {
        format!("JSON.stringify(JSON.parse(r.signature).slice(0,{own}))")
    } else {
        "r.signature".into()
    }
}
