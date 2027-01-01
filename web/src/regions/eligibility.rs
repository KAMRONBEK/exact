//! Which routed apps split, and which cold documents keep their whole activation.
use super::*;
use crate::projection::props::idref::linked_part;
use crate::route_loading::{holding, HEIGHT_DRAG, ROUTE_TESTS, RUN_TIME_DIAL, TOOLS, WINDOW_MODE};

pub(crate) fn can_defer(plan: &Plan) -> bool {
    // A local route move or stack expression can use earlier entries.
    crate::routes::input(plan)
        && !plan.any_instruction(codes_for(plan, true, &stack_views(plan)), |op| {
            router_operation(plan, op)
        })
}

/// The arms a later document of a shared publication is projected under: its own route's,
/// when the split is certain to replace its activation with a cold script. The split keeps
/// whole a document with a keyed stack view or one that needs the router, and every
/// document when a route-frame marker is guarded; those need every route's arms. Every
/// timer stands in for the cold ones, so no timer guard is evaluated twice.
pub(crate) fn own_selection(
    plan: &Plan,
    runner: &DevStyleSnapshot,
) -> Option<BTreeMap<u32, usize>> {
    #[cfg(test)]
    if plan.facts.publication_work.restrict_kept_documents {
        return Some(selection(plan, runner));
    }
    if guarded_frames(plan) || guarded_page(plan, runner) {
        return None;
    }
    let arms = selection(plan, runner);
    let mut selected = plan.selection();
    selected.facts.route_arms = Some(arms.clone()).into();
    let views = stack_views(&selected);
    let timers: Vec<_> = plan.timers.indices().collect();
    (views.is_empty() && !needs_router(&selected, &timers, &views)).then_some(arms)
}

/// Whether a route-frame marker sits under a route-name guard or an unbaked arm, so that
/// some route's template can lack it.
pub(crate) fn guarded_frames(plan: &Plan) -> bool {
    let guards = name_guards(plan);
    plan.nodes.iter().any(|node| {
        if !crate::routes::entry_frame(plan, &node) {
            return false;
        }
        plan.arm_path(node.arm).any(|(id, region)| {
            !plan.baked_arm(id)
                || guards.names.contains_key(&region.0)
                || guards.other.contains(&region.0)
        })
    })
}

/// Repeated template manifest entries a publication may carry before it shares one.
pub(crate) const REPEATED_MANIFEST: usize = 8_192;

pub(crate) fn share_url(shells: usize, documents: usize, routes: usize) -> bool {
    // At eight parameter shells the shared request replaces at least seven
    // copies of the URL code. Without it, each scripted document repeats the
    // whole template manifest, an entry per route plus the continuation and
    // press loader, so the copies are capped at a fixed count (about 600 KB).
    shells >= 8 || documents * (routes + 2) > REPEATED_MANIFEST
}

// The continuation uses the existing route session unchanged. Owned visits,
// stored values and asynchronous sources retain their existing lowering.
// A listed route can send an app with guards to the data split instead.
pub(crate) fn eligible(plan: &Plan) -> bool {
    supports_deferred_regions(plan)
        && request_render(plan)
        && !crate::routes::declared(plan).cover
        && !(guards_need_data_split(plan) && data_eligible(plan))
}

fn request_render(plan: &Plan) -> bool {
    plan.routes
        .iter()
        .any(|row| row.render == exact_plan::RenderPolicy::Request)
}

/// Mutating routes share their commit machinery. Route-addressed requests and
/// large local apps can also share activation across documents (LLP 1191 D2.3).
/// A read whose request uses only local state gives the split no route work.
/// Request-rendered reads keep inline activation (LLP 1177.022 §4.4).
/// A listed route in an app with guards can waive both rules (`guards_need_data_split`).
/// A replayed press cannot recover synchronous browser activation, window mode
/// changes or the original height drag. A client shell shows only the root page's markup
/// before its script, so it splits all the same and refuses a held press that comes too
/// late for its command (`data_split::runtime`).
pub(crate) fn data_eligible(plan: &Plan) -> bool {
    #[cfg(test)]
    if plan.facts.publication_work.exclude_data_regions {
        return supports_deferred_regions(plan) && plan.router.is_some();
    }
    data_blockers(plan).is_empty()
}

/// Every rule of the plan's own that keeps it off the data split.
pub(crate) fn data_blockers(plan: &Plan) -> Vec<&'static str> {
    if plan.router.is_none() {
        return vec![ROUTE_TESTS];
    }
    let has_request_render = request_render(plan);
    // Admit zero-resource local-state apps only when they either have statically enumerated
    // `pages="@static"` routes (Curve E2) or scale past 8 routes (Curve B1/C), so small
    // 2-3 route local-state apps keep their existing inline HTML/JS layout (`route_tests`,
    // `sensitive_fields`).
    let authored_routes = plan.routes.iter().filter(|r| !r.notfound).count();
    // A client shell has one document, so its reads share nothing. It splits to leave the other
    // views out of the first load, and the texts of fewer routes repay that too.
    let shell = plan.facts.route_options.client_shell;
    let local_state_share = (shell || plan.resources.is_empty())
        && !has_request_render
        && (authored_routes >= 8
            || crate::static_pages::has_static_pages(plan)
            || shell && crate::view_texts::heavy(plan));
    // A link can replace an earlier visit. Its return needs the session before
    // the first press, including the view selected by the replacement.
    let worthwhile = !plan.mutations.is_empty()
        || has_request_render
            && crate::routes::declared(plan).cover
            && supports_deferred_regions(plan)
        || guards_need_data_split(plan)
        || route_addressed(plan, has_request_render)
        || local_state_share;
    let unshared = if has_request_render {
        "A route has render=request"
    } else if plan.resources.is_empty() {
        "The app has only local state and fewer than eight routes"
    } else if shell {
        "No resource's request reads the route, and the app has fewer than eight routes"
    } else {
        "No resource's request reads the route"
    };
    holding([
        (!worthwhile, unshared),
        (
            !shell && crate::commands::requires_sync_activation(plan),
            "A press runs a command the browser allows only during the press",
        ),
        (!shell && crate::window_mode::enabled(plan), WINDOW_MODE),
        (!shell && crate::dial::enabled(plan), RUN_TIME_DIAL),
        (crate::height_drag::releases(plan), HEIGHT_DRAG),
        (crate::webmcp::enabled(plan), TOOLS),
    ])
}

/// Whether a resource's request or gate reads the router, through any derive, and every route
/// renders as its documents do.
fn route_addressed(plan: &Plan, has_request_render: bool) -> bool {
    #[cfg(test)]
    if plan.facts.publication_work.admit_local_reads {
        return !plan.resources.is_empty();
    }
    let Some(router) = plan.router else {
        return false;
    };
    if has_request_render {
        return false;
    }
    let inputs = plan.all_resource_inputs().collect();
    plan.any_instruction(inputs, |op| {
        op.op == Opcode::LoadSlot && op.args[0] == u64::from(router.0)
    })
}

pub(super) fn supports_deferred_regions(plan: &Plan) -> bool {
    plan.router.is_some()
        && plan.resources.is_empty()
        && plan.mutations.is_empty()
        && !crate::commands::browser(plan)
        && !crate::webmcp::enabled(plan)
        && plan.module_events.is_empty()
        // The scalar handoff cannot carry a language choice or a pending table.
        && !crate::commands::selected(plan).locale
        && !crate::window_mode::repaints(plan)
        && plan.slots.iter().all(|s| s.owner.is_none() && !s.persist)
        && plan.slots.iter().enumerate().all(|(i, s)| {
            plan.router == Some(exact_plan::SlotsId(i as u32))
                || matches!(
                    plan.type_(s.ty).kind,
                    exact_plan::TypeKind::Number
                        | exact_plan::TypeKind::String
                        | exact_plan::TypeKind::Bool
                ) && exact_plan::bytecode::is_literal(plan, plan.code(s.init))
        })
}

// The cold scalar view uses the baked markup for keyed stack views.
pub(crate) fn stack_views(plan: &Plan) -> BTreeSet<usize> {
    (0..plan.regions.len())
        .filter_map(|id| {
            let id = exact_plan::RegionsId(id as u32);
            let subject = crate::route_scroll::entry_tabs(plan, id)?.unwrap_or(id);
            let region = plan.region(subject);
            included(plan, region.parent, region.arm).then_some(subject.0 as usize)
        })
        .collect()
}

pub(crate) fn admit_stack_entry(plan: &mut Plan) -> Result<(), Box<exact_diag::Diagnostic>> {
    if !crate::routes::session_state(plan) {
        admit_baked_stack(plan)?;
    }
    // In development every page has a session.
    if plan.facts.development || crate::routes::stateful(plan) {
        let mut inputs = codes(plan);
        inputs.extend(plan.all_timer_codes());
        inputs.extend(plan.route_guards.iter().map(|guard| guard.predicate));
        // A guard reads the fragment through the refused address or the reset comparison.
        plan.facts.route_options.stack_hash = crate::routes::declared(plan).cover
            || crate::routes::refusable_tabs(plan)
            || crate::routes::codec::guards_take_next(plan)
            || (0..plan.nodes.len()).any(|site| linked_part(plan, site))
            || reads_entry_fragment(plan, inputs);
    }
    Ok(())
}

fn admit_baked_stack(plan: &Plan) -> Result<(), Box<exact_diag::Diagnostic>> {
    let views = stack_views(plan);
    if views.is_empty() {
        return Ok(());
    }
    let codes = node_codes(plan, true, &views);
    let (why, fix) = if reads_entry_fragment(plan, codes.clone()) {
        (
            "A keyed stack view needs fragment-aware route sessions",
            "Remove the fragment read or use a literal fragment link",
        )
    } else if codes
        .iter()
        .any(|&code| crate::url_inputs::reads(plan, code, false).is_some())
    {
        (
            "A keyed stack view that reads the opening URL needs a route session",
            "Add a navigate handler that forwards the URL to the router",
        )
    } else {
        return Ok(());
    };
    Err(crate::diagnostic::refusal(crate::diagnostic::STATIC, why, fix).into())
}

pub(crate) fn reads_entry_fragment(plan: &Plan, codes: Vec<Code>) -> bool {
    let Some(ty) = plan.route_entry_type() else {
        return false;
    };
    let entry = ty.0 as usize;
    let Some(fragment) = plan
        .type_(ty)
        .fields
        .iter()
        .position(|id| plan.str(plan.fields[id.0 as usize].name) == "fragment")
    else {
        return false;
    };
    // An unrelated record can use the same field position.
    let unique = plan
        .types
        .iter()
        .enumerate()
        .all(|(id, ty)| id == entry || ty.fields.len as usize <= fragment);
    let mut entry_pc = None;
    plan.any_instruction(codes, |op| {
        let previous = entry_pc;
        entry_pc = (op.op == Opcode::Call && op.args[0] == Stdlib::Top as u64
            || op.op == Opcode::LoadDerive
                && plan.derives[op.args[0] as usize].ty.0 as usize == entry)
            .then_some(op.pc);
        op.op == Opcode::Call && op.args[0] == Stdlib::Fragment as u64
            || op.op == Opcode::Field
                && op.args[0] as usize == fragment
                && (unique || previous.is_some_and(|pc| pc < op.pc))
    })
}

/// Whether a guard can refuse the page. Its document asks the guard and draws the page
/// that the guard names, so it keeps the full entry and every route's view.
pub(crate) fn guarded_page(plan: &Plan, runner: &DevStyleSnapshot) -> bool {
    route_name(runner).is_ok_and(|name| refusable(plan, &name))
}

pub(super) fn refusable(plan: &Plan, name: &str) -> bool {
    let mut rows = plan.routes.iter();
    !plan.route_guards.is_empty()
        && (rows.position(|row| plan.str(row.name) == name))
            .is_some_and(|page| opening_guards(plan, page).next().is_some())
}

/// Whether guards leave the data split as the only one that can keep the routes that
/// `web_routes.separate` names out of other pages (LLP 1177.022.000 D4). The transactional split
/// takes no guards. The continuation needs a request-rendered route and links alone to move
/// between the routes, and it keeps a page whole when a guard can refuse it.
pub(crate) fn guards_need_data_split(plan: &Plan) -> bool {
    let listed = &plan.facts.route_options.separate;
    if listed.is_empty() || plan.route_guards.is_empty() {
        return false;
    }
    let carries = |(page, row): (usize, &exact_plan::RoutesRow)| {
        let opens = super::data_split::chain(plan, page);
        refusable(plan, plan.str(row.name))
            && listed.iter().any(|name| !opens.contains(&name.as_str()))
    };
    !(supports_deferred_regions(plan) && request_render(plan) && can_defer(plan))
        || plan.routes.iter().enumerate().any(carries)
}

/// The guards that `routeGuardEnforce` asks when a page opens: its own, those of the pages below
/// it, and those of the first page of each tab.
pub(crate) fn opening_guards<'a>(
    plan: &'a Plan,
    page: usize,
) -> impl Iterator<Item = &'a exact_plan::RouteGuardsRow> {
    let below = match plan.route_guards.is_empty() {
        true => Vec::new(),
        false => super::cold::ancestors(plan, page),
    };
    plan.route_guards.iter().filter(move |guard| {
        let route = guard.route.0 as usize;
        route == page || below.contains(&route) || plan.routes[route].tab
    })
}

// A cold entry has the current route projection only.
pub(super) fn needs_router(plan: &Plan, timers: &[usize], stack_views: &BTreeSet<usize>) -> bool {
    let mut codes = node_codes(plan, true, stack_views);
    codes.extend(timers.iter().flat_map(|&i| plan.timer_codes(i)));
    if !stack_views.is_empty()
        && codes
            .iter()
            .any(|&code| crate::url_inputs::reads(plan, code, false).is_some())
    {
        return true;
    }
    // The projection knows only the fragment that the page opened with. The full entry follows it,
    // but it brings every view, which these documents leave out.
    let apart = !plan.facts.route_options.separate.is_empty()
        || crate::static_pages::has_static_pages(plan);
    if !apart && reads_entry_fragment(plan, codes.clone()) {
        return true;
    }
    let ops = active::walk(plan, codes);
    if uses_router_value(plan, &ops) {
        return true;
    }
    let writes = written_slots(&ops);
    plan.derives
        .iter()
        .filter(|d| d.owner.is_none() && !d.unsettled)
        .any(|d| {
            crate::derive::validation_candidate(plan, d.body)
                && !active::access(plan, d.body, Opcode::LoadSlot).is_disjoint(&writes)
                && uses_router_value(plan, &active::walk(plan, vec![d.body]))
        })
}

pub(super) fn uses_router_value(plan: &Plan, ops: &[exact_plan::bytecode::Instruction]) -> bool {
    ops.iter().enumerate().any(|(index, op)| {
        router_operation(plan, op)
            || op.op == Opcode::LoadSlot
                && plan.router.is_some_and(|id| u64::from(id.0) == op.args[0])
                // The emitter lowers a direct top(nav) to the cold projection.
                // The walk starts each new body at offset zero.
                && !ops.get(index + 1).is_some_and(|next| {
                    next.pc > op.pc
                        && next.op == Opcode::Call
                        && next.args[0] == Stdlib::Top as u64
                })
    })
}

fn router_operation(plan: &Plan, op: &exact_plan::bytecode::Instruction) -> bool {
    changes_router(plan, op)
        || op.op == Opcode::Call
            && matches!(
                Stdlib::from_wire(op.args[0] as u8),
                Some(Stdlib::Stack | Stdlib::Depth)
            )
}

pub(crate) fn changes_router(plan: &Plan, op: &exact_plan::bytecode::Instruction) -> bool {
    writes_router(plan, op)
        || op.op == Opcode::Call
            && Stdlib::from_wire(op.args[0] as u8).is_some_and(crate::routes::moves_router)
}

pub(super) fn writes_router(plan: &Plan, op: &exact_plan::bytecode::Instruction) -> bool {
    op.op == Opcode::StoreSlot && plan.router.is_some_and(|id| u64::from(id.0) == op.args[0])
}
