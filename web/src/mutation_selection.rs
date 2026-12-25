//! What a page's transaction must carry, read from the plan before any script is written.
use super::unread_router;
use crate::{census::Census, plan::Plan};

/// Whether every turn settles in the page, without a delivery or a request.
pub(super) fn local(
    plan: &Plan,
    development: bool,
    cold: bool,
    no_requests: bool,
    deferred_local: bool,
    plan_hover: bool,
) -> bool {
    deferred_local
        || crate::tx_opt::no_delivery_routed(plan, development, cold)
        || crate::list_window::enabled(plan) && no_requests && plan.timers.is_empty() && !cold
        || ((!development || crate::window_mode::enabled(plan) && plan.axes.len() == 1)
            && (crate::projection::nodes::controlled(plan)
                || plan.facts.local_turn()
                || crate::mode::retained(plan))
            && !crate::commands::enabled(plan)
            && plan.router.is_none_or(|router| {
                plan.facts.local_turn()
                    && !crate::routes::enabled(plan)
                    && unread_router(plan, router)
            })
            || crate::commands::selected(plan).scheme && !crate::commands::browser(plan)
            || plan_hover)
            && no_requests
            && (plan.timers.is_empty() || plan_hover)
            && !cold
}

/// An arm owns its slots even when their initializers are constant. This
/// includes shared component frames and conditional mutation observers.
pub(super) fn instances(plan: &Plan, authored: Option<&Plan>) -> bool {
    crate::bindings::scoped(plan)
        || authored.map_or_else(
            || plan.slots.iter().any(|slot| slot.owner.is_some()),
            crate::routes::expanded,
        )
}

/// Whether a turn renders the whole view instead of its changed regions.
pub(super) fn flat(plan: &Plan, census: &Census, cold: bool) -> bool {
    // The route files give the shared cache the key and the outer names of each row.
    let shared = plan.facts.tx_split && plan.facts.binding_graph.get();
    !cold
        && (shared || !crate::regions::eligible(plan))
        && ((plan.facts.tx_split && !plan.regions.is_empty())
            || plan.regions.iter().enumerate().any(|(id, r)| {
                crate::regions::included(plan, r.parent, r.arm)
                    && (r.kind != exact_plan::RegionKind::When
                        || crate::routes::joined(plan)
                        || plan.facts.binding_graph.get()
                        || census.route_targets.contains(id))
            }))
}

/// Whether a whole document can keep its address without the route session.
pub(super) fn standalone(plan: &Plan, census: &Census) -> bool {
    census.embed.is_none()
        && census.fragment.is_none()
        && !census.split_regions
        && !census.literal_regions
        && crate::routes::standalone(plan)
}
