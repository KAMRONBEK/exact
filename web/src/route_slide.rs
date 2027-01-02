use crate::{diagnostic::unsupported, plan::Plan};
use exact_kernel_style::PropId;
use exact_plan::{bytecode::Instruction, EventKind, HandlersRow, NodesId, Opcode, Stdlib};

pub(crate) fn admit(plan: &Plan, standalone: bool) -> Result<(), Box<exact_diag::Diagnostic>> {
    if !plan.facts.route_options.slide {
        return Ok(());
    }
    if !standalone
        || !plan.facts.route_options.client_shell
        || super::multiple_roots(plan)
        || super::split::selected(plan)
        || crate::page_motion::presents(plan)
        || plan.routes.iter().any(|r| r.tab)
    {
        return Err(unsupported(
            "web_routes.transition needs one web client stack",
            "Set web_routes.client_shell to true and use one standalone stack without tabs, splits or modals, or remove web_routes.transition",
        ));
    }
    if !plan.view_nodes().any(|(_, node)| {
        crate::plan::first_prop(plan, &node, PropId::Href).is_none()
            && node
                .handlers
                .iter()
                .any(|id| press(plan, &plan.handler(id)))
    }) {
        return Err(unsupported(
            "web_routes.transition needs a navigation press",
            "In App, bind a button directly to an action that only calls push or back on the live router and assigns it the result, or remove web_routes.transition",
        ));
    }
    Ok(())
}

/// Ends the wait of an earlier press for its picture. A reply, a stream or a timer does this before it
/// checks that the page still wants it, because the change of that press can retire it.
pub(crate) fn settle(plan: &Plan) -> &'static str {
    crate::control_emission::pick(plan.facts.route_options.slide, "slideFlush();")
}

/// Whether the slide also moves an element from page to page (LLP 1013.000 D8).
pub(crate) fn shared(plan: &Plan) -> bool {
    plan.facts.route_options.page_slide
        && plan
            .view_bindings()
            .any(|b| crate::grouped::is_prop(&b, PropId::SharedElement))
}

/// Whether the script finds this page by its visit.
pub(crate) fn names_page(plan: &Plan, site: usize) -> bool {
    shared(plan) && crate::output::is_page(plan, &plan.node(NodesId(site as u32)))
}

/// Why the web would leave a `sharedElement` on this node where it is, and the fix.
pub(crate) fn shared_refusal(plan: &Plan, site: NodesId) -> Option<[&'static str; 2]> {
    if !plan.facts.route_options.page_slide {
        return Some([
            "The web moves a `sharedElement` only while pages slide",
            "Set web_routes.client_shell to true and web_routes.transition to \"slide\" in app.json, or leave `sharedElement` out on the web",
        ]);
    }
    // Every call of a component around it has to be on a page.
    let mut index = Default::default();
    let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut index);
    let off_page = |id| id == site || !crate::output::is_page(plan, &plan.node(id));
    mounts.can_mount_through(site, off_page).then_some([
        "The web moves a `sharedElement` only between two pages of a stack",
        "Put it inside a page with a `navigationKey`. To move an element on one page, keep it mounted with `-exact-layout-transition`",
    ])
}

// The browser captures before starting this turn. Keep commands, event
// arguments and unrelated writes on the synchronous event path. A fade also
// waits with writes to other state, because every later turn ends its wait.
pub(crate) fn press(plan: &Plan, handler: &HandlersRow) -> bool {
    if !plan.facts.route_options.slide || handler.event != EventKind::Press {
        return false;
    }
    let Some(router) = plan.router else {
        return false;
    };
    let action = plan.action(handler.action);
    if action.params.len != handler.args.len {
        return false;
    }
    let code = exact_plan::bytecode::instructions(plan.code(action.body))
        .flatten()
        .collect::<Vec<_>>();
    if plan.facts.route_options.page_fade {
        let router = u64::from(router.0);
        let moves = |i: &Instruction| i.op == Opcode::StoreSlot && i.args[0] == router;
        let other = |i: &Instruction| i.op != Opcode::StoreSlot && super::moves::statement(i.op);
        return code.iter().any(moves) && !code.iter().any(other);
    }
    let [args @ .., call, store, end] = code.as_slice() else {
        return false;
    };
    end.op == Opcode::Return
        && store.op == Opcode::StoreSlot
        && store.args[0] == u64::from(router.0)
        && call.op == Opcode::Call
        && matches!(
            Stdlib::from_wire(call.args[0] as u8),
            Some(Stdlib::Push | Stdlib::Back)
        )
        && !args.iter().any(|i| super::moves::statement(i.op))
        && super::moves::stores_live(plan, &code, u64::from(router.0), true).is_some()
}

/// Whether the press of a link waits for the capture. The browser follows a link as soon as its
/// event ends, so the event has to refuse that before the action runs.
pub(crate) fn link_waits(plan: &Plan, h: &HandlersRow) -> bool {
    plan.facts.route_options.page_fade && press(plan, h)
}

pub(crate) fn handler(plan: &Plan, h: &HandlersRow, mode: &str, body: &str, link: bool) -> String {
    let turn = format!("turn(({mode})=>{{{body}}})");
    let waits = if link {
        link_waits(plan, h)
    } else {
        press(plan, h)
    };
    if !waits {
        return turn;
    }
    let plain = link.then(|| format!("if({})e.preventDefault();", super::plain_link(plan)));
    plain.unwrap_or_default() + &format!("routeSlide(()=>{turn})")
}
