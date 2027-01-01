//! The status of the request that each visit of a route's screen owns (LLP 1212 D2).
//!
//! The page writes the slots that the compiler declares each time it reads a family's members.
use crate::app_data::esm;
use crate::plan::Plan;
use crate::resource::sources;
use exact_plan::{bytecode::Instruction, Opcode, VisitStatus};

/// The slots that the document reads, each with its variable, resource and status.
fn told<'a>(plan: &'a Plan) -> impl Iterator<Item = (usize, usize, VisitStatus)> + 'a {
    let listed = (plan.visit_status()).filter(|row| row.2 != VisitStatus::Asks);
    listed.filter_map(|(slot, resource, status)| {
        let variable = crate::resource::slots(plan).binary_search(&slot.0).ok()?;
        Some((variable, resource.0 as usize, status))
    })
}

/// The resource that an action asks for again after `store`, which names the visit.
pub(crate) fn asks(plan: &Plan, store: &Instruction) -> Option<u32> {
    // Every action asks this of each store, so look at that slot alone.
    let slot = (store.op == Opcode::StoreSlot).then(|| &plan.slots[store.args[0] as usize])?;
    let name = plan.str(slot.name);
    let of = name.strip_prefix(VisitStatus::Asks.prefix())?;
    let resource = plan.resources.iter().position(|r| plan.str(r.name) == of)?;
    Some(resource as u32)
}

/// The gates of a family also ask again for the visit that an action names.
pub(crate) fn gates(plan: &Plan, gates: &mut String) {
    if plan.visit_status().any(|row| row.2 == VisitStatus::Asks) {
        *gates = gates.replace(
            "forced.has(family)",
            "(forced.has(family)||forced.has(family+':'+row.key))",
        );
    }
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    told(plan).next().is_some()
}

pub(crate) fn reads_current(plan: &Plan) -> bool {
    told(plan).any(|(_, _, status)| status == VisitStatus::Current)
}

/// A rejected call has no JSON signature from which to remove the context.
pub(crate) fn keeps_arguments(plan: &Plan) -> bool {
    told(plan).any(|(_, id, status)| {
        let row = &plan.resources[id];
        status == VisitStatus::Current && row.context != 0 && esm::resource(plan, row)
    })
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
            VisitStatus::Asks => unreachable!("the page writes no slot for it"),
        };
        tell.push_str(&format!("next=rows.filter(r=>{holds}).map(r=>r.{value});if(!cacheEqual(next,s{variable}))s{variable}=next;"));
    }
    format!("tell:rows=>{{{tell}}},")
}

/// What the member `r` asked last, without the values after `with`, which only repeat a request.
fn asked(plan: &Plan, row: &exact_plan::ResourcesRow) -> String {
    let own = row.args.len as usize - row.context as usize;
    if sources::tracks_inputs(plan)
        && (!esm::resource(plan, row) || row.context != 0 && sources::checks_calls(plan))
    {
        format!("pageKey(r.identity.slice(0,{own}))")
    } else if row.context != 0 {
        format!("JSON.stringify(JSON.parse(r.signature).slice(0,{own}))")
    } else {
        "r.signature".into()
    }
}

#[cfg(test)]
mod tests {
    use crate::regressions_tests::fixture;

    /// The page takes the visit from the store itself, so its script holds no variable for it.
    #[test]
    fn asking_for_one_visit_adds_no_state_to_the_page() {
        let states = |refresh: &str| {
            let (_temp, mut request) = fixture(&format!(
                r#"source lookup(term: string) -> string:
  url "https://notes.example/search?q={{term}}"

routes nav:
  search "/" ?q: string = "" Search

component App:
  view:
    main:
      outlet

component Search:
  props:
    q: string
  state draft = ""
  resource hits = lookup(q) as shape string
  action again:
    {refresh} hits
  view:
    column:
      input bind=draft aria-label="Draft"
      text hits
      button "Again" press=again
"#
            ));
            request.development = false;
            let site = crate::prepare(&request).unwrap();
            let page = String::from_utf8(site.files["index.html"].to_vec()).unwrap();
            assert!(page.contains("forced.add("), "{page}");
            let held = page.split("const read=()=>[").nth(1).unwrap();
            held.split(']').next().unwrap().to_owned()
        };
        assert_eq!(states("refresh"), states("refresh all"));
    }
}
