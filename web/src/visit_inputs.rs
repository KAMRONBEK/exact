//! A request reads the state of its keyed call or route visit (LLP 1191 S4b, LLP 1212 D2).
use crate::{control_emission::optional, expr::Scope, plan::Plan};
use exact_plan::{ArmsId, Code, Opcode, RegionKind};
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
    let mut calls = String::new();
    let slots: BTreeSet<_> = plan.visit_inputs.iter().map(|input| input.slot.0).collect();
    for id in slots {
        let index = crate::resource::slots(plan)
            .binary_search(&id)
            .map_err(|_| "a route's request reads state that its page does not hold")?;
        let slot = &plan.slots[id as usize];
        if let Some(region) = plan.keyed_input_region(slot) {
            calls.push_str(&format!("{index}:{},", region.0));
        }
        let value = if plan.delayed_slot(id as usize) {
            reads.push(slot.init);
            let value = lower(plan, slot.init, slot.owner)?;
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
                derives.insert(id, lower(plan, derive.body, derive.owner)?);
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
    // A component key supplies the whole path. Before the view commits the
    // replacement, only the previous key has a local in this slot.
    let regions = optional(!calls.is_empty(), || {
        format!("const callRegions={{{calls}}};")
    });
    let keyed = optional(!calls.is_empty(), || {
        "if(!Array.isArray(visit)){const path=[[callRegions[slot],JSON.stringify(visit)+':0']],local=routeLocals.get(JSON.stringify([slot,path]));return local?local.value:visitInitial[slot]([,visit]);}".into()
    });
    let kept = optional(kept, || {
        "const row=keptRows[visit[0]],at=routeOwn[slot];if(row&&at in row)return row[at];".into()
    });
    let ordinary = optional(ordinary, || {
        "for(const [key,local] of routeLocals)if(key.startsWith('['+slot+',')&&parseInt(JSON.parse(key)[1].at(-1)[1])===visit[0])return local.value;".into()
    });
    Ok(format!("{derives}{regions}const visitInitial={{{initial}}};function visitSlot(slot,visit){{{keyed}{kept}{ordinary}return visitInitial[slot]([,visit]);}}"))
}

/// The page's owner is the route's arm in the visit's row, or a guard's condition in that arm.
/// The callers pass the visit in one place, so its frame names it at either depth.
fn lower(plan: &Plan, code: Code, mut owner: Option<ArmsId>) -> Result<String, String> {
    let mut scope = Scope::default().with(Some("items[1]".into()), None, false);
    (scope.visit, scope.fixed_fields) = (Some("items[1]"), true);
    while let Some(arm) = owner {
        let region = plan.region(plan.arm(arm).region);
        if region.kind == RegionKind::Each {
            break;
        }
        scope = scope.with(None, None, false);
        owner = region.arm;
    }
    crate::expr::lower(plan, code, &scope)
}
