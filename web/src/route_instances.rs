//! Per-instance arm-local and framed-component state lowering for the static web route runtime.
use crate::events::Template;
use crate::plan::Plan;
use serde_json::json;

use super::{commit_body, enabled, kept, select_template, InstanceSlots};

#[path = "route_covered.rs"]
pub(crate) mod covered;

/// A task needs a mount that ends with its component. State that a visit keeps outlives it.
const CLOCK_MOUNT: &str = "function clockMount(identity){(/*graph{*/routeSeen.locals??=new Set()/*}else{*/routeSeen/*}graph*/).add(identity);if(!routeLocals.has(identity))routeLocals.set(identity,{});return identity;}";

// A shared component body can belong to a row through any of its callers.
fn repeated_default(plan: &Plan, reached: &[u32]) -> bool {
    let mut pending: Vec<_> = reached
        .iter()
        .filter_map(|&id| {
            let owner = plan.slots[id as usize].owner?;
            (!plan.delayed_slot(id as usize) && !plan.conditional_mutations().contains_key(&id))
                .then_some(owner)
        })
        .collect();
    let callers = std::cell::LazyCell::new(|| kept::callers(plan));
    let mut seen = std::collections::BTreeSet::new();
    while let Some(owner) = pending.pop() {
        if !seen.insert(owner) {
            continue;
        }
        if plan.repeated(Some(owner)) {
            return true;
        }
        for (_, region) in plan.arm_path(Some(owner)) {
            if let Some(arms) = callers.get(&region) {
                pending.extend(arms.iter().flatten().copied());
            }
        }
    }
    false
}

pub(crate) struct InstancePaths {
    depths: Vec<isize>,
    pub(crate) cache: bool,
    framed_only: bool,
}

impl InstanceSlots<'_> {
    pub(crate) fn paths(&self, plan: &Plan, development: bool) -> InstancePaths {
        let framed = |owner| {
            plan.component_def_frames
                .iter()
                .any(|df| plan.component_def(df.def).arm == owner)
        };
        let reached = crate::resource::slots(plan);
        let mut depths = Vec::with_capacity(reached.len());
        let mut framed_only = true;
        for (i, &id) in reached.iter().enumerate() {
            let arm = plan.slots[id as usize].owner;
            let depth = if let Some(depth) = self.kept_depth(i) {
                depth as isize
            } else if arm.is_some_and(framed) {
                -1
            } else {
                // A supplied row inherits the loops around the call. Each repeated
                // fill around it also has an outlet step in its key, before the row.
                let loops = plan
                    .lexical_arms(arm)
                    .into_iter()
                    .filter(|&(_, id)| plan.region(id).kind == exact_plan::RegionKind::Each)
                    .count();
                (loops + plan.keyed_fills_around(arm)) as isize
            };
            framed_only &= depth < 0 || arm.is_none();
            depths.push(depth);
        }
        // Only arm locals still need to parse the path.
        let cache = !development
            && plan.router.is_none()
            && depths.contains(&-1)
            && !framed_only
            && plan.keyed_fills().is_empty()
            && plan
                .component_uses
                .iter()
                .filter(|u| plan.caller_arm(u).is_none())
                .nth(3)
                .is_some();
        InstancePaths {
            depths,
            cache,
            framed_only,
        }
    }
}

pub(crate) fn instances(
    plan: &Plan,
    (head, tail): (&mut String, &mut String),
    view: String,
    development: bool,
    startup: bool,
    routed: bool,
    (slots, paths): (&InstanceSlots<'_>, InstancePaths),
) -> Result<String, String> {
    let reached = crate::resource::slots(plan);
    if plan.facts.cold_region.is_some() {
        return Ok(view);
    }
    let mut local_slots = plan
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.owner.is_some());
    let mutations = plan.conditional_mutations();
    let initializers = local_slots.clone().any(|(id, _)| plan.delayed_slot(id))
        || plan.direct_local_defaults()
            && reached
                .iter()
                .any(|&id| plan.slots[id as usize].owner.is_some() && !mutations.contains_key(&id));
    let snapshot = slots.snapshot(plan);
    let mut runtime = kept::instances(plan, development, initializers, startup, slots);
    let own = slots.keeps();
    let graph = plan.facts.binding_graph.get();
    let observers = !mutations.is_empty();
    if graph {
        runtime = crate::bindings::scope_runtime(plan, &runtime, snapshot.then_some(reached.len()));
        if observers {
            runtime.patch("routeLocals.delete(k);", "detachMutation(k);")?;
        }
    }
    let depths = &paths.depths;
    let framed_slots = depths.contains(&-1);
    let uniform =
        !development && plan.router.is_none() && framed_slots && !own && paths.framed_only;
    if framed_slots {
        // Only a component step has an unescaped ["u", marker. A row key that
        // contains the same text has its quotes escaped by JSON.stringify.
        head.push_str(r#"function framePath(key){const i=(key||'').lastIndexOf('["u",');return i<0?'[]':key.slice(0,key.indexOf(']',i)+1)+']'}"#);
        let frame = "'['+slot+','+framePath(key)+']'";
        let identity = if uniform {
            frame.to_owned()
        } else {
            let path = if paths.cache {
                head.push_str("let paths;");
                "((paths||{})[key]??=JSON.parse(key||'[]'))"
            } else {
                "JSON.parse(key||'[]')"
            };
            format!("routeDepth[slot]<0?{frame}:JSON.stringify([slot,{path}.slice(0,routeDepth[slot])])")
        };
        runtime.patch(
            "JSON.stringify([slot,JSON.parse(key||'[]').slice(0,routeDepth[slot])])",
            &identity,
        )?;
    }
    if initializers {
        if own {
            runtime.patch("keptValue(slot,key)", "keptValue(slot,key,init)")?;
        }
        // Kept visits and early input replay refer to init by name. With only
        // delayed locals, the fallback is always null (sources::initial).
        let shared = own || plan.facts.adoption.get().is_some_and(|a| a.locals);
        let (signature, value) = if shared || local_slots.any(|(id, _)| !plan.delayed_slot(id)) {
            (
                "function routeLocal(slot,key,init){",
                "{value:init?init():read()[slot]}",
            )
        } else {
            ("function routeLocal(slot,key,f){", "{value:f?f():null}")
        };
        runtime.patch("function routeLocal(slot,key){", signature)?;
        runtime.patch("{value:read()[slot]}", value)?;
        let rows = plan.facts.local_rows.borrow();
        if !rows.is_empty() {
            // Comparing inputs can read even hidden fields. Share the defaults
            // until a write needs a private cell. A snapshot copies the owner
            // shallowly, so each write must replace its cell.
            runtime.patch(signature, "function routeEntry(slot,key,init){")?;
            runtime.patch("routeLocal(slot,key)", "routeLocal(slot,key,null,true)")?;
            runtime.push_str("const localRows={");
            for (slot, owner) in rows.iter() {
                runtime.push_str(&format!("{slot}:[{owner},{{value:s{slot}}}],"));
            }
            runtime.push_str(concat!(
                "};function routeLocal(slot,key,init,write){const cell=localRows[slot];",
                "if(!cell)return routeEntry(slot,key,init);",
                "const row=routeEntry(cell[0],key,()=>null);",
                "const field=row[slot]||cell[1];",
                "return write?row[slot]={...field}:field;}"
            ));
        }
    }
    if !plan.component_def_timers.is_empty() {
        let mounts = crate::component_factories::mounts_tasks(plan, slots);
        tail.patch(
            "routeLocals=new Map(saved.instances);",
            "routeLocals=new Map(saved.instances);clockDraft=new Map(clockRows);",
        )?;
        runtime.push_if(mounts, &select_template(CLOCK_MOUNT, "graph", graph));
        runtime.patch(
            "routeLocals.set(identity,{value:",
            "routeLocals.set(identity,{identity,value:",
        )?;
    }
    let locals = !enabled(plan) || own || slots.ordinary;
    if snapshot && locals && !uniform {
        head.push_str(&format!("const routeDepth={};", json!(depths)));
    }
    let runtime = select_template(&runtime, "ordinary-local", !own || slots.ordinary);
    let mut runtime = select_template(&runtime, "route-locals", locals);
    // read() copies every slot. For wide pages, pay that cost once per view
    // with new rows. Outside a view (false), actions still read live state.
    let share = !development
        && reached.len() >= 64
        && !plan.direct_local_defaults()
        && runtime.contains("read()[slot]")
        && repeated_default(plan, reached);
    if share {
        head.push_str("let defaults=false;");
        runtime = runtime.replace(
            "read()[slot]",
            "(defaults===false?read():(defaults??=read()))[slot]",
        );
    }
    head.push_str(&runtime);
    head.push_str(&crate::visit_inputs::runtime(
        plan,
        own,
        !own || slots.ordinary,
    )?);
    let commit = commit_body(plan, routed);
    if snapshot {
        *tail = kept::wire(std::mem::take(tail), commit, own)?;
    }
    let scope = if graph {
        *tail = crate::bindings::scope_wire(plan, tail, commit, snapshot)?;
        "scopeNew()"
    } else {
        if observers {
            tail.patch(
                "if(!routeSeen.has(key))routeLocals.delete(key);",
                "if(!routeSeen.has(key))detachMutation(key);",
            )?;
        }
        "new Set()"
    };
    let covered = covered::before_view(plan);
    if share {
        Ok(format!(
            "{{{covered}routeSeen={scope};defaults=null;try{{return {view}}}finally{{defaults=false}}}}"
        ))
    } else {
        Ok(format!("{{{covered}routeSeen={scope};return {view}}}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_supplied_row_counts_the_non_route_loop_around_the_call() {
        let list = r#"list height=90 virtualized=true listStyle="none" estimated-item-height=30:"#;
        let single = format!("{list}\n      children");
        let arm = format!("{list}\n        children");
        let choice = format!("if end:\n      {arm}\n    else:\n      {arm}");
        let call = "        Feed(end=(n == 1)):\n          for item in range(100) key=item:\n            Counter()\n";
        let calls = call.repeat(4);
        for (body, depth) in [(single, 2), (choice, 3)] {
            let source = format!(
                r#"component App:
  view:
    column:
      for n in range(2) key=n:
{calls}component Counter:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button `${{taps}}` press=tap height=30 appearance="none"
component Feed(end: bool):
  slot
  view:
    {body}
"#
            );
            let raw = contract::compile(&source).unwrap();
            assert_eq!(raw.component_uses.len(), 4);
            let plan = Plan::new(&raw);
            let paths = InstanceSlots::default().paths(&plan, false);
            assert_eq!(paths.depths, vec![depth; 4]);
        }
    }
}
