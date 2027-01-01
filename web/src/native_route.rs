//! A cold render and the instructions of each `navigate` action determine whether a page can stay static.
use crate::plan::Plan;
use exact_core_engine::DevStyleSnapshot;
use exact_kernel_style::PropId;
use exact_plan::{EventKind, Opcode, RenderPolicy, Value};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    Static,
    NotCandidate,
    Refused(Reason),
}

impl Proof {
    pub(crate) fn is_static(&self) -> bool {
        matches!(self, Self::Static)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct NodeLocation {
    pub(crate) node: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SlotReason {
    Owner,
    Persist,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Reason {
    Resource {
        resource: String,
    },
    Mutation {
        mutation: String,
    },
    Slot {
        slot: String,
        why: SlotReason,
    },
    Timer {
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<String>,
    },
    PendingRequest {
        #[serde(skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
    },
    StateBinding {
        #[serde(flatten)]
        location: NodeLocation,
        slot: String,
    },
    UrlInputBinding {
        #[serde(flatten)]
        location: NodeLocation,
        input: &'static str,
    },
    Handler {
        #[serde(flatten)]
        location: NodeLocation,
        action: String,
    },
    /// The `navigate` action does more than open the address of the link.
    LinkAction {
        target: String,
    },
    BootFailed,
    UnmappedNode,
    Unproved {
        why: &'static str,
    },
}

/// What region splitting did to each document's script: the query shells it wrote, by the
/// document each came from, and the documents left with none.
#[derive(Default)]
pub(crate) struct SplitOutcome {
    pub shells: Vec<(String, String)>,
    pub stripped: BTreeSet<String>,
    /// The cold documents that carry a region boot, whose policies are read once each is final.
    pub scripted: Vec<String>,
    pub verified_template_modules: bool,
    pub file_mask: Option<crate::projection::props::artwork::Retry>,
}

pub(crate) struct RouteRecord {
    url: String,
    file: String,
    proof: Option<Proof>,
    skip_why: Option<&'static str>,
    activation_script: bool,
    shape_script: bool,
    fixed_script: bool,
    /// The routes that this page cannot open in place.
    pub(crate) undrawn: BTreeSet<String>,
}

impl RouteRecord {
    pub(crate) fn new(
        url: String,
        file: String,
        proof: Option<Proof>,
        route_draws: bool,
        repaints: Option<&'static str>,
        page: &crate::projection::Page,
        has_viewport_script: bool,
    ) -> Self {
        let skip_why = proof
            .is_none()
            .then_some(())
            .and_then(|()| route_draws.then_some("route draws").or(repaints));
        Self {
            url,
            file,
            proof,
            skip_why,
            activation_script: !page.activation.is_empty(),
            shape_script: !page.shape_data.is_empty(),
            fixed_script: page.has_inline_script
                || page.fixed_script
                || !page.request_head.html.is_empty()
                || page.host_head.contains("<script")
                || has_viewport_script,
            undrawn: BTreeSet::new(),
        }
    }

    fn scripted(&self, split: &SplitOutcome) -> bool {
        self.activation_script && !split.stripped.contains(&self.file)
    }

    fn route(&self, plan: &Plan) -> Option<usize> {
        (plan.route_pattern(&self.url)).or_else(|| plan.route_index().fallback())
    }
}

fn candidate_route(plan: &Plan, url: &str) -> Option<usize> {
    plan.router?;
    let selected = plan
        .route_pattern(url)
        .or_else(|| plan.route_index().fallback())?;
    let row = &plan.routes[selected];
    (crate::static_pages::is_static_pages_route(plan, row)
        || row.render == RenderPolicy::Build && !plan.str(row.pattern).contains(':'))
    .then_some(selected)
}

fn is_candidate(plan: &Plan, url: &str) -> bool {
    candidate_route(plan, url).is_some()
}

fn node_location(site: exact_plan::NodesId, map: &contract::SourceMap, app: &Path) -> NodeLocation {
    let span = map.node(site.0 as usize);
    NodeLocation {
        node: site.0,
        file: span
            .as_ref()
            .and_then(|(path, _)| path.strip_prefix(app).ok())
            .map(|p| p.to_string_lossy().into_owned()),
        line: span.as_ref().map(|(_, (first, _))| first.line),
        column: span.map(|(_, (first, _))| first.col),
    }
}

fn authored_name(name: &str) -> String {
    // A leading # belongs to a synthetic slot such as #locale.
    name.split_once('#')
        .filter(|(base, _)| !base.is_empty())
        .map_or(name, |(base, _)| base)
        .into()
}

fn persist_tainted_slots(plan: &Plan) -> BTreeSet<u32> {
    let mut tainted: BTreeSet<u32> = plan
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.persist)
        .map(|(i, _)| i as u32)
        .collect();
    if tainted.is_empty() {
        return tainted;
    }
    loop {
        let before = tainted.len();
        for (i, slot) in plan.slots.iter().enumerate() {
            if !tainted.contains(&(i as u32))
                && crate::active::access(plan, slot.init, Opcode::LoadSlot)
                    .iter()
                    .any(|id| tainted.contains(id))
            {
                tainted.insert(i as u32);
            }
        }
        if tainted.len() == before {
            break;
        }
    }
    tainted
}

fn expr_may_change_post_boot(
    plan: &Plan,
    code: exact_plan::Code,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
) -> bool {
    #[cfg(test)]
    plan.facts
        .publication_work
        .native_route_timer_checks
        .update(|n| n + 1);
    plan.any_instruction(vec![code], |i| {
        let id = i.args[0] as u32;
        if i.op != Opcode::LoadSlot || plan.router == Some(exact_plan::SlotsId(id)) {
            return crate::active::reads_request_state(i.op);
        }
        let slot = &plan.slots[id as usize];
        slot.owner.is_some()
            || slot.persist
            || persisted.contains(&id)
            || written.contains(&id)
            || plan.mutations.iter().any(|m| m.slot.0 == id)
    }) || crate::url_inputs::reads(plan, code, false).is_some()
}

#[derive(Clone, Default)]
struct Written {
    actions: BTreeSet<u32>,
    slots: BTreeSet<u32>,
    mutations: BTreeSet<u32>,
}

/// Route-invariant inputs of `prove`, computed once per plan.
pub(crate) struct Invariants {
    persisted: BTreeSet<u32>,
    boot: Written,
    persist_refusal: Option<Reason>,
}

/// Extend `written` with the actions in `pending`, the mutations they send and
/// the timers that can then fire, until nothing new is reached.
fn extend_written(
    plan: &Plan,
    persisted: &BTreeSet<u32>,
    mut written: Written,
    pending: impl IntoIterator<Item = u32>,
) -> Written {
    let mut pending: Vec<u32> = pending
        .into_iter()
        .filter(|&id| written.actions.insert(id))
        .collect();
    loop {
        while let Some(aid) = pending.pop() {
            #[cfg(test)]
            plan.facts
                .publication_work
                .native_route_actions
                .update(|n| n + 1);
            let action = &plan.actions[aid as usize];
            for w in action.writes.iter() {
                written.slots.insert(plan.write(w).slot.0);
            }
            for ins in crate::active::walk(plan, vec![action.body]) {
                if ins.op != Opcode::Send {
                    continue;
                }
                let mid = ins.args[0] as u32;
                if !written.mutations.insert(mid) {
                    continue;
                }
                let mutation = &plan.mutations[mid as usize];
                written.slots.insert(mutation.slot.0);
                for id in plan.mutation_arms(mid as usize) {
                    if written.actions.insert(id.0) {
                        pending.push(id.0);
                    }
                }
            }
        }
        for t in plan.timers.iter() {
            if !written.actions.contains(&t.action.0)
                && (t.gate.len == 0
                    || expr_may_change_post_boot(plan, t.gate, persisted, &written.slots)
                    || (t.change
                        && expr_may_change_post_boot(plan, t.key, persisted, &written.slots)))
            {
                written.actions.insert(t.action.0);
                pending.push(t.action.0);
            }
        }
        if pending.is_empty() {
            return written;
        }
    }
}

fn invariants<'a>(plan: &'a Plan) -> &'a Invariants {
    plan.facts.view.native_route.get_or_init(|| {
        #[cfg(test)]
        plan.facts
            .publication_work
            .native_route_invariants
            .update(|n| n + 1);
        let persisted = persist_tainted_slots(plan);
        let boot_actions = plan.external_actions().map(|a| a.0);
        let mut written = Written::default();
        written.slots.extend(crate::texts::writes(plan));
        let boot = extend_written(plan, &persisted, written, boot_actions);
        let resources = plan.all_resource_inputs();
        let timers = plan.timers.indices().flat_map(|i| plan.timer_inputs(i));
        let persist_refusal = (!persisted.is_empty())
            .then(|| {
                resources
                    .chain(timers)
                    .flat_map(|code| crate::active::access(plan, code, Opcode::LoadSlot))
                    .find(|id| persisted.contains(id))
            })
            .flatten()
            .map(|slot| Reason::Slot {
                slot: authored_name(plan.str(plan.slots[slot as usize].name)),
                why: SlotReason::Persist,
            });
        Invariants {
            persisted,
            boot,
            persist_refusal,
        }
    })
}

fn check_expr_reason(
    plan: &Plan,
    code: exact_plan::Code,
    arm: Option<exact_plan::ArmsId>,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
    location: Option<NodeLocation>,
) -> Option<Reason> {
    let mut visiting = BTreeSet::new();
    check_expr_reason_inner(plan, code, arm, persisted, written, location, &mut visiting)
}

fn check_expr_reason_inner(
    plan: &Plan,
    code: exact_plan::Code,
    arm: Option<exact_plan::ArmsId>,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
    location: Option<NodeLocation>,
    visiting: &mut BTreeSet<u32>,
) -> Option<Reason> {
    // A resource refusal takes precedence even if a mutation is read first.
    let reads = crate::active::walk(plan, vec![code]);
    if let Some(i) = reads.iter().find(|i| crate::active::reads_resource(i.op)) {
        return Some(Reason::Resource {
            resource: authored_name(plan.str(plan.resources[i.args[0] as usize].name)),
        });
    }
    if let Some(i) = reads.iter().find(|i| crate::active::reads_mutation(i.op)) {
        return Some(Reason::Mutation {
            mutation: authored_name(plan.str(plan.mutations[i.args[0] as usize].name)),
        });
    }
    for slot in crate::active::access(plan, code, Opcode::LoadSlot)
        .into_iter()
        .filter(|&id| plan.router != Some(exact_plan::SlotsId(id)))
    {
        if let Some(mutation) = plan.mutations.iter().find(|m| m.slot.0 == slot) {
            return Some(Reason::Mutation {
                mutation: authored_name(plan.str(mutation.name)),
            });
        }
        let row = &plan.slots[slot as usize];
        if row.owner.is_some() || row.persist || persisted.contains(&slot) {
            return Some(Reason::Slot {
                slot: authored_name(plan.str(row.name)),
                why: if row.owner.is_some() {
                    SlotReason::Owner
                } else {
                    SlotReason::Persist
                },
            });
        }
        if written.contains(&slot) {
            return Some(match location {
                Some(location) => Reason::StateBinding {
                    location,
                    slot: authored_name(plan.str(row.name)),
                },
                None => Reason::Unproved {
                    why: "dynamic region or guard state",
                },
            });
        }
        if visiting.insert(slot) {
            if let Some(reason) = check_expr_reason_inner(
                plan,
                row.init,
                None,
                persisted,
                written,
                location.clone(),
                visiting,
            ) {
                return Some(reason);
            }
        }
    }
    if let Some(input) = crate::url_inputs::reads_in(plan, code, arm, false) {
        return Some(match location {
            Some(location) => Reason::UrlInputBinding { location, input },
            None => Reason::Unproved {
                why: "dynamic region or guard url input",
            },
        });
    }
    None
}

/// Whether a page can open with another value of `gate` than the published one, because `gate` reads
/// a resource, a stored state or a part of the address that the markup lacks.
pub(crate) fn opens_otherwise(plan: &Plan, gate: exact_plan::Code) -> bool {
    expr_may_change_post_boot(plan, gate, &persist_tainted_slots(plan), &BTreeSet::new())
        || crate::url_inputs::opens_with(plan, gate)
}

/// Whether `gate` reads a `pending` flag. A page shows a read as pending until the app settles
/// its gate, so the page cannot tell whether such a gate is closed.
fn reads_pending(plan: &Plan, gate: exact_plan::Code) -> bool {
    plan.any_instruction(vec![gate], |i| i.op == Opcode::PendingResource)
}

/// The component uses on this page. A use belongs to an open arm of a region, or to a component
/// or a slot fill that another use mounts.
fn mounted_uses<'a>(
    plan: &'a Plan,
    runner: &DevStyleSnapshot,
    visible: &BTreeSet<exact_plan::NodesId>,
) -> Vec<&'a exact_plan::ComponentUsesRow> {
    let open = |&(region, index, _): &(_, usize, _)| plan.region(region).arms.iter().nth(index);
    let mut arms: BTreeSet<_> = runner.active_regions().iter().filter_map(open).collect();
    let mut waiting: Vec<_> = plan.component_uses.iter().enumerate().collect();
    waiting.retain(|(_, site)| site.parent.is_none_or(|id| visible.contains(&id)));
    let mut mounted = vec![];
    loop {
        let (found, rest): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .partition(|(_, site)| plan.caller_arm(site).is_none_or(|arm| arms.contains(&arm)));
        if found.is_empty() {
            return mounted;
        }
        waiting = rest;
        for (id, site) in found {
            arms.insert(plan.component_def(site.def).arm);
            let frame = plan.use_frame(exact_plan::ComponentUsesId(id as u32));
            arms.extend(frame.and_then(|frame| frame.slot_arm));
            mounted.push(site);
        }
    }
}

fn active_timer_task(plan: &Plan, snap: &DevStyleSnapshot) -> Option<Option<String>> {
    let mut best: Option<(f64, String)> = None;
    for timer in plan.timers.iter() {
        if timer.change {
            continue;
        }
        let gate_ok = timer.gate.len == 0
            || reads_pending(plan, timer.gate)
            // The publisher knows no fragment. The page can open with one.
            || crate::regions::reads_entry_fragment(plan, vec![timer.gate])
            || matches!(snap.eval_root(timer.gate), Ok(Value::Bool(true)));
        if !gate_ok {
            continue;
        }
        let due = f64::from(timer.interval_ms);
        let name = authored_name(plan.str(timer.name));
        if best.as_ref().is_none_or(|(b, _)| due < *b) {
            best = Some((due, name));
        }
    }
    best.map(|(_, name)| Some(name))
}

/// Match routes::NATIVE_LINK. The browser owns links to another window.
pub(crate) fn local_link<'a>(
    plan: &Plan,
    node: &'a exact_core_engine::SsrNode<'_>,
) -> Option<&'a str> {
    if node
        .props
        .str(PropId::Target)
        .is_some_and(|t| !t.is_empty() && !t.eq_ignore_ascii_case("_self"))
    {
        return None;
    }
    crate::routes::local_target(plan, node.props.str(PropId::Href))
}

pub(crate) fn prove(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    url: &str,
    booted: Option<&DevStyleSnapshot>,
) -> Proof {
    let Some(selected_route) = candidate_route(plan, url) else {
        return Proof::NotCandidate;
    };
    if plan
        .redirects
        .iter()
        .any(|rd| plan.str(rd.from_pattern) == url)
    {
        return Proof::Refused(Reason::Unproved {
            why: "route redirect",
        });
    }
    let Invariants {
        persisted,
        boot,
        persist_refusal,
    } = invariants(plan);
    // Ordinary siblings use the base table and open translated links as documents.
    let fixed = map.language_documents();
    let mut document;
    let boot = if fixed {
        document = boot.clone();
        for slot in crate::texts::writes(plan) {
            document.slots.remove(&slot);
        }
        &document
    } else {
        boot
    };
    if let Some(reason) = persist_refusal {
        return Proof::Refused(reason.clone());
    }
    let owned_runner;
    let runner = match booted {
        Some(existing) => existing,
        None => match plan.boot(url) {
            Ok(r) => {
                owned_runner = r;
                &owned_runner
            }
            Err(_) => return Proof::Refused(Reason::BootFailed),
        },
    };
    // A page without a script can only show its own route. A page whose Markdown no live view can
    // draw asks its own guards alone.
    let own = |guard: &&exact_plan::RouteGuardsRow| guard.route.0 as usize == selected_route;
    let asked: Vec<_> = crate::regions::opening_guards(plan, selected_route).collect();
    let live = asked.iter().all(own) || crate::regions::has_live_view(plan, runner);
    for guard in asked.into_iter().filter(|guard| live || own(guard)) {
        if let Some(reason) =
            check_expr_reason(plan, guard.predicate, None, persisted, &boot.slots, None)
        {
            return Proof::Refused(reason);
        }
        if !matches!(runner.eval_root(guard.predicate), Ok(Value::Bool(true))) {
            return Proof::Refused(Reason::Unproved {
                why: "route redirect",
            });
        }
    }
    if let Some(task) = active_timer_task(plan, &runner) {
        return Proof::Refused(Reason::Timer { task });
    }
    for r in &plan.resources {
        let active = r.gate.iter().all(|id| {
            let gate = plan.arg(id).expr;
            reads_pending(plan, gate) || !matches!(runner.eval_root(gate), Ok(Value::Bool(false)))
        });
        if active {
            return Proof::Refused(Reason::PendingRequest {
                resource: Some(authored_name(plan.str(r.name))),
            });
        }
    }
    let visible_nodes = crate::routes::split::visible_views(plan, runner);
    if crate::routes::split::modal_input(plan, runner, &visible_nodes) {
        return Proof::Refused(Reason::Unproved {
            why: "modal navigation",
        });
    }
    let mut followed = None;
    let (mut visible_sites, mut active_arms) = (BTreeSet::new(), BTreeSet::new());
    if let Some(reason) = crate::routes::split::scripted_width(plan, runner) {
        return Proof::Refused(reason);
    }
    for &id in &visible_nodes {
        let Some(site) = runner.view_site(id) else {
            return Proof::Refused(Reason::UnmappedNode);
        };
        visible_sites.insert(site);
        if let Some(arm) = plan.node(site).arm {
            active_arms.insert(arm);
        }
    }
    let mut handlers = visible_sites
        .iter()
        .flat_map(|&site| plan.node(site).handlers.iter())
        .map(|id| plan.handler(id))
        .filter(|h| h.event != EventKind::Navigate && !boot.actions.contains(&h.action.0))
        .map(|h| h.action.0)
        .peekable();
    let extended = handlers
        .peek()
        .is_some()
        .then(|| extend_written(plan, persisted, boot.clone(), handlers).slots);
    let written = extended.as_ref().unwrap_or(&boot.slots);
    for id in visible_nodes {
        let site = runner.view_site(id).unwrap();
        let row = plan.node(site);
        let node = runner.view_node(id).unwrap();
        if crate::list_window::unfinished(plan, runner, id, false) {
            return Proof::Refused(Reason::Unproved {
                why: "virtualized list",
            });
        }
        let arm = row.arm;
        for binding in crate::plan::bindings(plan, &row) {
            if let Some(reason) = check_expr_reason(
                plan,
                binding.expr,
                arm,
                persisted,
                written,
                Some(node_location(site, map, app)),
            ) {
                return Proof::Refused(reason);
            }
        }
        for handler in row.handlers.iter().map(|h| plan.handler(h)) {
            if handler.event != EventKind::Navigate
                && !crate::snapshot::navigation(plan, site, node.props.str(PropId::Href).is_some())
            {
                return Proof::Refused(Reason::Handler {
                    location: node_location(site, map, app),
                    action: authored_name(plan.str(plan.action(handler.action).name)),
                });
            }
        }
        if let Some(target) = local_link(plan, &node) {
            followed.get_or_insert_with(|| target.to_owned());
        }
    }
    for region in &plan.regions {
        if region
            .parent
            .is_none_or(|parent| visible_sites.contains(&parent))
            && region.arm.is_none_or(|arm| active_arms.contains(&arm))
        {
            let location = region.parent.map(|site| node_location(site, map, app));
            let arm = region.arm;
            for code in [region.subject, region.key] {
                if let Some(reason) =
                    check_expr_reason(plan, code, arm, persisted, written, location.clone())
                {
                    return Proof::Refused(reason);
                }
            }
        }
    }
    // A shared component shows what the uses on this page give it.
    for site in mounted_uses(plan, runner, &visible_sites) {
        let arm = plan.caller_arm(site);
        for arg in site.args.iter() {
            let location = site.parent.map(|site| node_location(site, map, app));
            let code = plan.arg(arg).expr;
            if let Some(reason) = check_expr_reason(plan, code, arm, persisted, written, location) {
                return Proof::Refused(reason);
            }
        }
    }
    if let Some(target) = followed.filter(|_| crate::regions::redirects(plan)) {
        return Proof::Refused(Reason::LinkAction { target });
    }
    let bindings = visible_sites
        .iter()
        .flat_map(|&site| crate::plan::bindings(plan, &plan.node(site)).map(|b| b.expr));
    let regions = plan.regions.iter().flat_map(|r| [r.subject, r.key]);
    if !fixed
        && crate::texts::translated(plan, bindings.chain(regions))
        && crate::texts::redraws(plan, url, runner)
    {
        return Proof::Refused(Reason::Unproved {
            why: "translated text",
        });
    }
    if shows_context(plan, url, runner) {
        return Proof::Refused(Reason::Unproved {
            why: "the address can open this page over another tab",
        });
    }
    Proof::Static
}

/// Whether an address can open a page over another tab. `_context` cannot name a tab with a
/// required query.
pub(crate) fn page_contexts(plan: &Plan) -> bool {
    let needs_query = |route: usize| {
        let mut params = plan.route_params.iter();
        params.any(|p| p.route.0 as usize == route && p.is_query && p.required)
    };
    let mut named = (plan.routes.iter().enumerate())
        .filter(|(id, row)| row.tab && !row.notfound && !needs_query(*id));
    named.nth(1).is_some() && plan.routes.iter().any(|r| !r.notfound && !r.tab)
}

/// Whether `_context` in the address of the page at `url` can change what it shows.
pub(crate) fn shows_context(plan: &Plan, url: &str, runner: &DevStyleSnapshot) -> bool {
    page_contexts(plan)
        && (plan.route_pattern(url)).is_some_and(|id| !plan.routes[id].tab)
        && crate::active::reads_context(plan, crate::regions::shown_codes(plan, runner))
}

/// For a page without a script of its own. A link can have opened it in the document of the page before.
/// After a reload the two still share one, so Back changes the address and draws nothing. The event also
/// tells of a link to a part of the page, which loads nothing.
pub(crate) const RELOAD: &str = concat!("<script>", include_str!("back-reload.js"), "</script>");

/// The pages that can open another one in place: those with a script, if an action writes the
/// address or the app follows its links itself. Each has its route and the routes it cannot draw.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Openers(Vec<(Option<usize>, BTreeSet<String>)>);

impl Openers {
    pub(crate) fn new(plan: &Plan, records: &[RouteRecord], split: &SplitOutcome) -> Self {
        let written =
            (plan.router).is_some_and(|slot| crate::active::writable(plan).contains(&slot.0));
        // Without the route session every link loads its document.
        if !crate::routes::activated(plan, false)
            || !(written || crate::routes::input(plan) && crate::routes::stateful(plan))
        {
            return Self::default();
        }
        let opens = |page: &RouteRecord| {
            // The query shell of a page draws every route.
            let undrawn = match split.shells.iter().any(|(file, _)| *file == page.file) {
                true => BTreeSet::new(),
                false if page.scripted(split) => page.undrawn.clone(),
                false => return None,
            };
            Some((page.route(plan), undrawn))
        };
        Self(records.iter().filter_map(opens).collect())
    }

    /// Whether one of them opens `route`. The pages of the `bare` routes are served without a script.
    pub(crate) fn open(&self, plan: &Plan, route: Option<usize>, bare: &BTreeSet<usize>) -> bool {
        let name = route.map_or("", |route| plan.str(plan.routes[route].name));
        let opens = |(at, undrawn): &(Option<usize>, BTreeSet<String>)| {
            !at.is_some_and(|at| bare.contains(&at)) && !undrawn.contains(name)
        };
        self.0.iter().any(opens)
    }
}

/// Follow links from live pages and the pages that Back can reveal. A link
/// outside a known route guard can occur on any page. An unknown address
/// keeps the Back listener on every possible destination.
fn link_targets(plan: &Plan, openers: &Openers) -> Option<BTreeSet<usize>> {
    if !crate::routes::split::modal_session(plan)
        || !plan.route_guards.is_empty()
        || !plan.redirects.is_empty()
        || crate::region_tx::moves_without_a_link(plan, plan.router?)
        || crate::regions::redirects(plan)
    {
        return None;
    }
    let mut links = BTreeMap::<_, Vec<_>>::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        if crate::markup::may_have_links(plan, site) {
            return None;
        }
        if crate::plan::first_prop(plan, &node, PropId::Href).is_some() {
            let href = crate::projection::props::constant(plan, site, PropId::Href, true)?;
            if let Some(url) = crate::routes::local_target(plan, Some(&href)) {
                let from = crate::regions::one_page(plan, node.arm);
                links
                    .entry(from)
                    .or_default()
                    .push(plan.route_pattern(url)?);
            }
        }
    }
    let name = |id: usize| Some(plan.str(plan.routes[id].name));
    let mut pending = vec![None];
    for &(route, _) in &openers.0 {
        pending.extend(crate::regions::opened_stack(plan, route?).map(name));
    }
    let mut targets = BTreeSet::new();
    while let Some(from) = pending.pop() {
        for route in links.remove(&from).unwrap_or_default() {
            if targets.insert(route) {
                pending.push(name(route));
            }
        }
    }
    Some(targets)
}

/// The documents that need [`RELOAD`]: those without a script that another page can open in place.
pub(crate) fn reloads(
    plan: &Plan,
    records: &[RouteRecord],
    split: &SplitOutcome,
    openers: &Openers,
) -> BTreeSet<String> {
    let bare = records.iter().filter(|page| !page.scripted(split));
    let targets = std::cell::LazyCell::new(|| link_targets(plan, openers));
    bare.filter(|page| {
        let route = page.route(plan);
        openers.open(plan, route, &BTreeSet::new())
            && targets
                .as_ref()
                .zip(route)
                .is_none_or(|(set, id)| set.contains(&id))
    })
    .map(|page| page.file.clone())
    .collect()
}

pub(crate) fn settle_reasons(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    records: Vec<RouteRecord>,
    split: &SplitOutcome,
    tab_scripted: &BTreeSet<String>,
    literal_regions: bool,
) -> BTreeMap<String, Reason> {
    let mut reasons = BTreeMap::new();
    for record in records {
        if !is_candidate(plan, &record.url) {
            continue;
        }
        let stripped = split.stripped.contains(&record.file);
        let file_scripted = record.fixed_script
            || tab_scripted.contains(&record.file)
            || (record.activation_script && !stripped)
            || (record.shape_script && !(literal_regions && stripped));
        let mut targets = Vec::new();
        if file_scripted {
            targets.push(record.file.clone());
        }
        for (source, shell) in &split.shells {
            if *source == record.file {
                targets.push(shell.clone());
            }
        }
        if targets.is_empty() {
            continue;
        }
        let reason = match record.proof {
            Some(Proof::Refused(reason)) => reason,
            Some(Proof::Static) => Reason::Unproved {
                why: if tab_scripted.contains(&record.file) {
                    "tab keys helper script"
                } else {
                    "document helper script"
                },
            },
            Some(Proof::NotCandidate) => continue,
            None => {
                if let Some(why) = record.skip_why {
                    Reason::Unproved { why }
                } else {
                    match prove(plan, map, app, &record.url, None) {
                        Proof::Refused(reason) => reason,
                        Proof::Static => Reason::Unproved {
                            why: "scalar publisher kept script",
                        },
                        Proof::NotCandidate => continue,
                    }
                }
            }
        };
        for target in targets {
            reasons.insert(target, reason.clone());
        }
    }
    reasons
}

#[cfg(test)]
#[path = "native_route_tests.rs"]
mod tests;
