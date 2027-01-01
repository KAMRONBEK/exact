//! Select a GTK resource presenter from the complete plan (LLP 1231.000 D30).
use super::*;

pub use origin::needs_clock;

/// A read of exactActivities never grants authority to send.
pub fn sends(plan: &Plan) -> bool {
    use exact_plan::{Opcode, StrId};
    let mut found = false;
    if !plan.mutations.is_empty() {
        plan.each_code(&mut |code| {
            found |= exact_plan::bytecode::instructions(plan.code(code))
                .flatten()
                .any(|i| i.op == Opcode::Send && is_send(plan.str(StrId(i.args[1] as u32))));
        });
    }
    found
}

pub fn is_send(name: &str) -> bool {
    matches!(name, "startActivity" | "updateActivity" | "endActivity")
}

/// Only the resource families participate. The product must still prove every
/// required query, activity placement and installed field before opening.
pub fn select(plan: &Plan) -> Option<Provider> {
    let queries = exact_core_plan::has_app_sources(plan);
    match (sends(plan), queries) {
        #[cfg(feature = "activity-queries")]
        (true, true) => Some(Provider::ActivityQueries),
        #[cfg(feature = "activities")]
        (true, false) => Some(Provider::Activities),
        #[cfg(feature = "query-clock")]
        (false, true) if needs_clock(plan) => Some(Provider::TimedQueries),
        #[cfg(feature = "queries")]
        (false, true) if !needs_clock(plan) => Some(Provider::Queries),
        (false, false) if needs_clock(plan) => Some(Provider::TimedFacts),
        (false, false) if delivery::requested(plan) => Some(Provider::Facts),
        _ => None,
    }
}

#[cfg(feature = "app-code")]
fn queries(app: &App) -> bool {
    #[cfg(feature = "queries")]
    return matches!(&app.payload, Some(Payload::Queries(_)));
    #[cfg(not(feature = "queries"))]
    {
        let _ = app;
        false
    }
}

pub(super) fn check(app: &App, plan: &Plan) -> Result<bool, String> {
    match &app.payload {
        Some(Payload::Facts(_)) => {}
        #[cfg(feature = "queries")]
        Some(Payload::Queries(_)) => {}
        #[cfg(feature = "activities")]
        Some(Payload::Activities(_)) => {}
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(..)) => {}
        _ => return Ok(clock(app, plan)),
    }
    // Live queries beside compiled code have the presenter that they have alone.
    #[cfg(feature = "app-code")]
    if app.app_code.is_some() && !queries(app) {
        if !sends(plan) {
            return Err("Linux presenter does not match the plan's services".into());
        }
        return Ok(needs_clock(plan));
    }
    let provider = app.provider(plan);
    #[cfg(feature = "drawing-activities")]
    let provider = if provider.has_drawing() {
        Provider::ActivityQueries
    } else {
        provider
    };
    let base = match provider {
        // Its window also shows untimed build facts.
        Provider::TimedCommands if !needs_clock(plan) => Provider::Facts,
        #[cfg(feature = "query-clock")]
        Provider::QueryCommands if !needs_clock(plan) => Provider::Queries,
        _ => provider.base(),
    };
    if select(plan) != Some(base) {
        return Err("Linux presenter does not match the plan's services".into());
    }
    Ok(needs_clock(plan))
}

#[cfg(all(test, feature = "queries"))]
#[test]
fn seeded_clock_never_downgrades_a_timed_query_to_an_untimed_worker() {
    use exact_plan::{builder::PlanBuilder, BindingsRow, TypeKind, Value};
    let mut b = PlanBuilder::new(0, 0);
    let number = b.primitive(TypeKind::Number);
    b.source("train", &[], number);
    b.resource("next", "train", &[], number, None);
    assert_eq!(select(b.plan()), Some(Provider::Queries));
    let countdown = BindingsRow {
        kind: BindingKind::Prop,
        id: PropId::Datetime as u16,
        expr: b.constant(&Value::Number(1700000300000.)),
        written: true,
    };
    b.node(NodeType::Text as u8, None, None, 0, &[countdown], &[], None);
    #[cfg(feature = "query-clock")]
    assert_eq!(select(b.plan()), Some(Provider::TimedQueries));
    #[cfg(not(feature = "query-clock"))]
    assert_eq!(select(b.plan()), None);
}
