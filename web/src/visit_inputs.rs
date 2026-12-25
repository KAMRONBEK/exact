//! The state of its own visit that a route's request reads (LLP 1212 D2).
use crate::{control_emission::optional, expr::Scope, plan::Plan, resource::sources};
use exact_plan::{Code, Opcode};
use std::collections::{BTreeMap, BTreeSet};

/// `visitSlot(slot, visit)` gives the value that the visit's page holds. Before
/// that page mounts, and after it is gone, it gives the initializer's value.
pub(crate) fn runtime(plan: &Plan, kept: bool, ordinary: bool) -> Result<String, String> {
    if plan.visit_inputs.is_empty() {
        return Ok(String::new());
    }
    let mut derives = BTreeMap::new();
    let requests = plan.resources.iter();
    let mut reads: Vec<Code> = requests
        .flat_map(|row| row.args.iter().chain(row.gate.iter()))
        .map(|a| plan.arg(a).expr)
        .collect();
    let mut initial = String::new();
    let slots: BTreeSet<_> = plan.visit_inputs.iter().map(|input| input.slot.0).collect();
    for id in slots {
        let index = crate::resource::slots(plan)
            .binary_search(&id)
            .map_err(|_| "a route's request reads state that its page does not hold")?;
        let slot = &plan.slots[id as usize];
        let value = if sources::delayed(plan, slot) {
            reads.push(slot.init);
            let value = lower(plan, slot.init)?;
            crate::list_maximum::admit(plan, slot.ty, value, plan.str(slot.name))
        } else {
            format!("read()[{index}]")
        };
        initial.push_str(&format!("{index}:items=>{value},"));
    }
    while let Some(code) = reads.pop() {
        for id in crate::active::access(plan, code, Opcode::LoadDerive) {
            let derive = &plan.derives[id as usize];
            if derive.owner.is_some() && !derives.contains_key(&id) {
                derives.insert(id, lower(plan, derive.body)?);
                reads.push(derive.body);
            }
        }
    }
    let derives = optional(!derives.is_empty(), || {
        let rows = derives
            .iter()
            .map(|(id, body)| format!("{id}:items=>{body},"));
        format!("const visitDerives={{{}}};", rows.collect::<String>())
    });
    let kept = optional(kept, || {
        "const row=keptRows[visit[0]],at=routeOwn[slot];if(row&&at in row)return row[at];".into()
    });
    let ordinary = optional(ordinary, || {
        "for(const [key,local] of routeLocals)if(key.startsWith('['+slot+',')&&parseInt(JSON.parse(key)[1].at(-1)[1])===visit[0])return local.value;".into()
    });
    Ok(format!("{derives}const visitInitial={{{initial}}};function visitSlot(slot,visit){{{kept}{ordinary}return visitInitial[slot]([,visit]);}}"))
}

/// The route's arm, item 0, sits directly inside the visit's row.
fn lower(plan: &Plan, code: Code) -> Result<String, String> {
    let mut scope = Scope::default()
        .with(Some("items[1]".into()), None, false)
        .with(None, None, false);
    scope.visit = Some("items[1]");
    crate::expr::lower(plan, code, &scope)
}
