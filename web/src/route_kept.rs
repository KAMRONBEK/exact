use crate::control_emission::{optional, select_template};
use crate::events::Template;
use crate::{
    expr::Scope,
    plan::{type_key, Plan},
    route_scroll::entry_tabs,
    visit_writes,
};
use exact_plan::{ArmsId, RegionKind, RegionsId, SlotsId, StrId};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type SlotKey<'p> = (Vec<&'p str>, &'p str, [u8; 32]);
struct OwnSlot<'p> {
    index: usize,
    depth: usize,
    key: SlotKey<'p>,
}

pub(super) type Callers = BTreeMap<RegionsId, Vec<Option<ArmsId>>>;

pub(super) fn callers(plan: &Plan) -> Callers {
    let mut callers = Callers::new();
    for def in &plan.component_defs {
        callers.insert(plan.arm(def.arm).region, Vec::new());
    }
    for site in &plan.component_uses {
        let arm = plan.component_def(site.def).arm;
        let uses = callers.entry(plan.arm(arm).region).or_default();
        uses.push(plan.caller_arm(site));
    }
    for frame in &plan.component_use_frames {
        if let Some(arm) = frame.slot_arm {
            let site = plan.component_use(frame.use_id);
            let slot = callers.entry(plan.arm(arm).region);
            slot.or_insert_with(|| vec![plan.single_fill_arm(site)]);
        }
    }
    callers
}

// Every path must belong to a visit, and two uses cannot own the same route.
pub(super) fn arm_frame<'p>(
    plan: &'p Plan,
    start_arm: ArmsId,
    callers: &Callers,
) -> Option<(usize, Vec<&'p str>)> {
    let mut depth = None;
    let mut routes = BTreeSet::new();
    let mut stack = vec![(Some(start_arm), Vec::new())];
    'paths: while let Some((start, mut path)) = stack.pop() {
        for (arm, region) in plan.arm_path(start) {
            path.push(arm);
            if let Some(parents) = callers.get(&region) {
                stack.extend(parents.iter().map(|&parent| (parent, path.clone())));
                continue 'paths;
            }
        }
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.owner_paths);
        let (path_depth, path_routes) = path_frame(plan, &path)?;
        (*depth.get_or_insert(path_depth) == path_depth
            && path_routes.into_iter().all(|route| routes.insert(route)))
        .then_some(())?;
    }
    Some((depth?, routes.into_iter().collect()))
}

fn path_frame<'p>(plan: &'p Plan, path: &[ArmsId]) -> Option<(usize, Vec<&'p str>)> {
    let mut loops = path
        .iter()
        .map(|&a| plan.arm(a).region)
        .enumerate()
        .filter(|&(_, id)| plan.region(id).kind == RegionKind::Each);
    let (idx, stack) = loops.next()?;
    let outer = plan.presenting_stack(stack);
    if let Some(parent) = outer {
        (loops.next()?.1 == parent).then_some(())?;
    }
    let tabs = entry_tabs(plan, outer.unwrap_or(stack))?;
    let mut allowed = tabs;
    loops
        .all(|(_, id)| allowed.take() == Some(id))
        .then_some(())?;
    let depth = 1 + usize::from(tabs.is_some()) + usize::from(outer.is_some());
    let mut routes: Vec<_> = plan.routes.iter().map(|r| plan.str(r.name)).collect();
    for &a in &path[..idx] {
        if let Some((name, equal)) = route_guard(plan, a, stack) {
            routes.retain(|&route| (route == name) == equal);
        }
    }
    Some((depth, routes))
}

fn route_guard<'p>(plan: &'p Plan, arm: ArmsId, stack: RegionsId) -> Option<(&'p str, bool)> {
    let region = plan.region(plan.arm(arm).region);
    (region.kind == RegionKind::When).then_some(())?;
    if let Some((name, _)) = plan.visit_group(arm) {
        return Some((plan.str(name), true));
    }
    let (depth, name, equal) = crate::plan::visit_comparison(plan, region.subject)?;
    (Scope::at_arm(plan, region.arm?).frame_region(depth) == Some(stack)).then_some(())?;
    let yes = region.arms.iter().next() == Some(arm);
    Some((plan.str(StrId(name as u32)), yes == equal))
}

fn eligible<'p>(plan: &'p Plan, check_sensitive: bool) -> Result<Vec<OwnSlot<'p>>, String> {
    if plan.router.is_none() || crate::admission::auth::declared(plan) {
        return Ok(Vec::new());
    }
    let reached = crate::resource::slots(plan);
    let mut owners = BTreeMap::new();
    let callers = std::cell::LazyCell::new(|| callers(plan));
    // A visit may restore a draft from history. Its mutation observer lives
    // only in the current document and retires when the visit leaves.
    let transient: BTreeSet<_> = plan
        .conditional_mutations()
        .iter()
        .filter_map(|(&slot, &i)| plan.mutation_status(i).map(|[a, b]| [slot, a.0, b.0]))
        .flatten()
        .collect();
    let slots: Vec<_> = reached
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| {
            if transient.contains(&id) || crate::active::reached(plan).reports.contains_key(&id) {
                return None;
            }
            let owner = plan.slot(SlotsId(id)).owner?;
            let (depth, routes) = owners
                .entry(owner)
                .or_insert_with(|| arm_frame(plan, owner, &callers))
                .as_ref()?;
            Some((i, SlotsId(id), *depth, routes.clone()))
        })
        .collect();
    if slots.is_empty() || check_sensitive && visit_writes::first_sensitive_field(plan).is_some() {
        return Ok(Vec::new());
    }
    let mut keys = BTreeMap::new();
    let mut types = BTreeMap::new();
    for (index, id, depth, routes) in slots {
        let slot = plan.slot(id);
        let name = plan.str(slot.name);
        // Lifted states append the expansion number to the authored identifier.
        let name = name.split_once('#').map_or(name, |(name, _)| name);
        let key = (
            routes,
            name,
            type_key(plan, slot.ty, 0, &mut types, |kind| kind as u8)?,
        );
        // Equal declarations on disjoint routes remain distinct. Ambiguous
        // declarations within a route retain their instance keys.
        keys.entry(key)
            .and_modify(|entry| *entry = None)
            .or_insert(Some((index, depth)));
    }
    Ok(keys
        .into_iter()
        .filter_map(|(key, entry)| {
            let (index, depth) = entry?;
            Some(OwnSlot { index, depth, key })
        })
        .collect())
}

pub(crate) fn build_note(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
) -> Option<exact_diag::Diagnostic> {
    (plan.router.is_some() && plan.slots.iter().any(|slot| slot.owner.is_some())).then_some(())?;
    let site = visit_writes::first_sensitive_field(plan)?;
    let slots = eligible(plan, false).ok()?;
    let name = slots.first()?.key.0.first()?;
    let route = plan.routes.iter().find(|r| plan.str(r.name) == *name)?;
    let mut message = format!(
        "A reload loses the state of {}, such as what a person typed, because this app has a sensitive field (LLP 1172.007.000 D1). To keep it, `persist` a record in the root component that names its owner.",
        plan.str(route.pattern)
    );
    message.push_if(crate::route_scroll::path_rules(plan).is_some(), " A focus or scroll path is kept only for the document's life when an enclosing repetition belongs to neither the router's stack nor its tabs.");
    let mut note = exact_diag::Diagnostic::new(crate::diagnostic::KEPT_OFF, message);
    note.range = crate::provenance::range(map, site, app).ok();
    note.doc = "docs/site/pages/forms.md#keep-a-form-after-the-app-closes".into();
    Some(note)
}

fn restore_bounds(plan: &Plan, slots: &[OwnSlot<'_>]) -> String {
    let reached = crate::resource::slots(plan);
    slots
        .iter()
        .enumerate()
        .filter_map(|(position, slot)| {
            let id = reached[slot.index];
            let ty = plan.slot(SlotsId(id)).ty;
            let value = format!("row[{position}]");
            let guard = match plan.type_(ty).kind {
                exact_plan::TypeKind::Number => Some(format!(
                    "typeof {value}!=='number'||!Number.isFinite({value})"
                )),
                exact_plan::TypeKind::Bool => Some(format!("typeof {value}!=='boolean'")),
                // A style knows only these strings. A tab can restore one from an earlier release.
                exact_plan::TypeKind::String => crate::expr::start_strings(plan, id)
                    .map(|known| format!("!{known}.includes({value})")),
                _ => None,
            };
            if let Some(bad) = guard {
                return Some(format!("if({position} in row&&({bad}))delete {value};"));
            }
            crate::list_maximum::contains(plan, ty).then_some(())?;
            let check = crate::list_maximum::admit(plan, ty, value.clone(), "kept value");
            Some(format!(
                "if({position} in row)try{{{check};}}catch{{delete {value};}}"
            ))
        })
        .collect()
}

pub(crate) fn scope_key(plan: &Plan) -> Result<(String, bool), String> {
    let fingerprint = |key: serde_json::Value| {
        let hash = Sha256::digest(key.to_string());
        format!("{hash:x}")[..16].to_owned()
    };
    let slots = eligible(plan, true)?;
    if slots.is_empty() {
        let key = plan
            .facts
            .view
            .unowned_scope
            .get_or_init(|| fingerprint(super::record_key(plan)));
        return Ok((key.clone(), false));
    }
    let mut key = super::record_key(plan);
    let layout = slots.iter().map(|slot| &slot.key).collect::<Vec<_>>();
    key.as_array_mut()
        .expect("route scope key")
        .push(json!(layout));
    Ok((fingerprint(key), true))
}

pub(super) fn session(plan: &Plan, source: &str, dev: bool) -> Result<String, String> {
    let (fingerprint, own) = scope_key(plan)?;
    let source = select_template(source, "kept-prune", dev && own);
    let source = select_template(&source, "owner-kept", own);
    let app_key = crate::route_window::app_id_hash(plan, plan.facts.app_id.as_deref());
    let source = source.replace("/*app.key*/", &app_key);
    Ok(format!(
        "const scopeKey=\"{}\";{}",
        fingerprint,
        select_template(&source, "kept-work", dev && own)
    ))
}

#[derive(Default)]
pub(crate) struct InstanceSlots<'p> {
    kept: Vec<OwnSlot<'p>>,
    pub(crate) ordinary: bool,
}

impl<'p> InstanceSlots<'p> {
    pub(crate) fn select(plan: &'p Plan, dev: bool, instances: bool) -> Result<Self, String> {
        if !instances || plan.facts.cold_region.is_some() {
            return Ok(Self::default());
        }
        let kept = if super::activated(plan, dev) {
            eligible(plan, true)?
        } else {
            Vec::new()
        };
        let owned = crate::resource::slots(plan)
            .iter()
            .filter(|&&id| plan.slots[id as usize].owner.is_some())
            .count();
        let ordinary = owned != kept.len();
        Ok(Self { kept, ordinary })
    }

    // Cache entries have lifetimes even when the page has no instance state.
    pub(crate) fn snapshot(&self, plan: &Plan) -> bool {
        !plan.facts.binding_graph.get()
            || self.ordinary
            || self.keeps()
            || plan.slots.iter().any(|s| s.owner.is_some())
            || plan.component_def_frames.iter().any(|df| df.slots.len > 0)
    }

    pub(crate) fn keeps(&self) -> bool {
        !self.kept.is_empty()
    }

    pub(crate) fn kept_depth(&self, reached_index: usize) -> Option<usize> {
        self.kept
            .iter()
            .find(|slot| slot.index == reached_index)
            .map(|slot| slot.depth)
    }
}

pub(super) fn instances(
    plan: &Plan,
    dev: bool,
    delayed: bool,
    startup: bool,
    slots: &InstanceSlots<'_>,
) -> String {
    let positions = slots
        .kept
        .iter()
        .enumerate()
        .map(|(position, slot)| (slot.index, position))
        .collect::<BTreeMap<_, _>>();
    let graph = plan.facts.binding_graph.get();
    let source = select_template(include_str!("route-instances.js"), "graph", graph);
    let source = select_template(&source, "mixed-kept", slots.ordinary);
    let source = select_template(&source, "owner-kept", slots.keeps());
    if !slots.keeps() {
        return source;
    }
    let runtime = select_template(include_str!("route-kept.js"), "kept-work", dev);
    let runtime = select_template(&runtime, "startup", startup);
    let runtime = select_template(&runtime, "kept-initializer", delayed);
    let runtime = select_template(&runtime, "kept-bindings", graph);
    let bounds = restore_bounds(plan, &slots.kept);
    let runtime = select_template(&runtime, "kept-bounds", !bounds.is_empty());
    let bounds = optional(!bounds.is_empty(), || {
        format!("function keptBounds(row){{{bounds}return row;}}")
    });
    format!(
        "{}const routeOwn={},keptWidth={};{bounds}{}",
        source.lines().map(str::trim).collect::<String>(),
        serde_json::json!(positions),
        slots.kept.len(),
        runtime.lines().map(str::trim).collect::<String>()
    )
}

pub(super) fn wire(tail: String, commit: &str, own: bool) -> Result<String, String> {
    let finish = if own { "keptFinish();" } else { "" };
    let accepted = format!(
        "{commit}{finish}for(const key of routeLocals.keys())if(!routeSeen.has(key))routeLocals.delete(key);"
    );
    super::replace_once(&tail, commit, &accepted)
}

pub(crate) fn standalone(plan: &Plan) -> bool {
    super::joined(plan)
        && !super::input(plan)
        && !super::split::selected(plan)
        && !crate::route_window::enabled(plan)
        && plan.route_guards.is_empty()
        && plan.route_splits.is_empty()
        && !crate::commands::enabled(plan)
        && !crate::window_mode::repaints(plan)
        && plan.timers.is_empty()
        && plan.resources.is_empty()
        && plan.fetches.is_empty()
        && plan.mutations.is_empty()
        && plan.query_params.is_empty()
        && plan
            .routes
            .iter()
            .all(|r| !plan.str(r.pattern).contains(':'))
        && plan.slots.iter().all(|s| s.owner.is_none())
        && plan.derives.iter().all(|d| d.owner.is_none())
        && !crate::plan::has_prop(
            plan.bindings.iter(),
            exact_kernel_style::PropId::NavigationKey,
        )
        && plan
            .router
            .is_some_and(|router| crate::mutation::unread_router(plan, router))
}

pub(crate) fn opening_address() -> String {
    format!("try{{const d=routeURL(location.pathname+location.search,true);if(location.pathname+location.search!==d.url)history.replaceState(history.state,'',d.url+location.hash);}}catch(refusal){{r.textContent=JSON.stringify(refusal);return;}}")
}
