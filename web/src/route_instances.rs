//! Per-instance arm-local and framed-component state lowering for the static web route runtime.
use crate::events::Template;
use crate::plan::Plan;
use crate::resource::sources;
use exact_plan::RegionKind;
use serde_json::json;

use super::{commit_body, enabled, kept, select_template, InstanceSlots};

/// A row or a repeated fill can extend the key of the component that owns the state.
fn extends_state_key(plan: &Plan) -> bool {
    let owners: std::collections::BTreeSet<_> = plan
        .component_def_frames
        .iter()
        .filter(|df| df.slots.len > 0)
        .map(|df| plan.component_def(df.def).arm)
        .collect();
    let lists = plan
        .regions
        .iter()
        .filter(|r| r.kind == RegionKind::Each)
        .map(|r| r.arm);
    let fills = plan
        .component_use_frames
        .iter()
        .filter(|frame| frame.slot_arm.is_some())
        .map(|frame| plan.component_use(frame.use_id))
        .filter(|u| plan.keyed_fills().contains(&u.def))
        .map(|u| plan.caller_arm(u));
    lists.chain(fills).any(|arm| {
        plan.lexical_arms(arm)
            .last()
            .is_some_and(|(root, _)| owners.contains(root))
    })
}

pub(crate) struct InstancePaths {
    depths: Vec<isize>,
    pub(crate) cache: bool,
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
        for (i, &id) in reached.iter().enumerate() {
            let arm = plan.slots[id as usize].owner;
            let depth = if let Some(depth) = self.kept_depth(i) {
                depth as isize
            } else if arm.is_some_and(framed) {
                -1
            } else {
                plan.repeat_regions(arm).count() as isize
            };
            depths.push(depth);
        }
        // Four root calls save more bytes than the turn-local path table.
        let cache = !development
            && plan.router.is_none()
            && depths.contains(&-1)
            && plan.keyed_fills().is_empty()
            && plan
                .component_uses
                .iter()
                .filter(|u| plan.caller_arm(u).is_none())
                .nth(3)
                .is_some();
        InstancePaths { depths, cache }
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
    let mut local_slots = plan.slots.iter().filter(|s| s.owner.is_some());
    let delayed = local_slots.clone().any(|s| sources::delayed(plan, s));
    let snapshot = slots.snapshot(plan);
    let mut runtime = kept::instances(plan, development, delayed, startup, slots);
    let own = slots.keeps();
    let graph = plan.facts.binding_graph.get();
    let observers = !plan.conditional_mutations().is_empty();
    if graph {
        runtime =
            crate::bindings::scope_runtime(plan, &runtime, snapshot.then_some(reached.len()))?;
        if observers {
            runtime.patch("routeLocals.delete(k);", "detachMutation(k);")?;
        }
    }
    let depths = &paths.depths;
    let framed_slots = depths.contains(&-1);
    let uniform = !development
        && plan.router.is_none()
        && framed_slots
        && !own
        && reached
            .iter()
            .zip(depths)
            .all(|(&id, &depth)| depth < 0 || plan.slots[id as usize].owner.is_none());
    if framed_slots {
        let path = if paths.cache {
            head.push_str("let paths;");
            "(paths||{})[key]??=JSON.parse(key||'[]')"
        } else {
            "JSON.parse(key||'[]')"
        };
        // Slice a fresh prefix for each owner. Rows and shown children
        // extend the path after the last component step.
        let prefix = match (extends_state_key(plan), uniform) {
            (false, true) => path.to_owned(),
            (true, true) => format!("(p=>p.slice(0,p.findLastIndex(s=>s[0]==='u')+1))({path})"),
            (true, false) => format!("(p=>p.slice(0,routeDepth[slot]<0?p.findLastIndex(s=>s[0]==='u')+1:routeDepth[slot]))({path})"),
            (false, false) if !paths.cache => format!("(routeDepth[slot]<0?{path}:{path}.slice(0,routeDepth[slot]))"),
            (false, false) => format!("(p=>routeDepth[slot]<0?p:p.slice(0,routeDepth[slot]))({path})"),
        };
        runtime.patch("JSON.parse(key||'[]').slice(0,routeDepth[slot])", &prefix)?;
    }
    if delayed {
        if own {
            runtime.patch("keptValue(slot,key)", "keptValue(slot,key,init)")?;
        }
        // Kept visits and early input replay refer to init by name. With only
        // delayed locals, the fallback is always null (sources::initial).
        let shared = own || plan.facts.adoption.get().is_some_and(|a| a.locals);
        let (signature, value) = if shared || local_slots.any(|s| sources::constant(plan, s)) {
            (
                "function routeLocal(slot,key,init){",
                "{value:init?init():read()[slot]}",
            )
        } else {
            ("function routeLocal(slot,key,f){", "{value:f?f():null}")
        };
        runtime.patch("function routeLocal(slot,key){", signature)?;
        runtime.patch("{value:read()[slot]}", value)?;
    }
    if !plan.component_def_timers.is_empty() {
        tail.patch(
            "routeLocals=saved.instances;",
            "routeLocals=saved.instances;clockDraft=new Map(clockRows);",
        )?;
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
    head.push_str(&select_template(&runtime, "route-locals", locals));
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
    Ok(format!("{{routeSeen={scope};return {view}}}"))
}
