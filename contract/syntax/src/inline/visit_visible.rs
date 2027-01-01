//! `visitVisible()` in the `when` of a task or a resource (LLP 1212.000 D2).
//!
//! A component that asks takes a hidden input. Each visit that an `outlet` draws provides it, from
//! a root state in which the engine keeps the visits that are not on screen.

use super::*;

/// The call as an app writes it.
pub const VISIT_VISIBLE: &str = "visitVisible";
/// The input of a component that asks.
pub const VISIT_VISIBLE_INPUT: &str = "@visitVisible";
/// The root state that lists the visits not on screen.
pub const COVERED_VISITS: &str = "@coveredVisits";

/// Replaces the calls by reads of a hidden input. A call anywhere else stays, and is refused with
/// the types.
pub(crate) fn declare(file: &mut File) {
    if file.fns.iter().any(|f| f.name == VISIT_VISIBLE) {
        return;
    }
    // A store is checked alone, where it cannot know whether the root owns it. The root's copy of
    // its members keeps the call.
    for c in file.components.iter_mut().skip(1) {
        let tasks = c.tasks.iter_mut().filter_map(|t| t.gate.as_mut());
        let resources = c.resources.iter_mut().filter(|r| !reads_device(r));
        let resources = resources.filter_map(|r| r.gate.as_mut());
        let mut at = None;
        for gate in tasks.chain(resources) {
            replace(gate, &mut at);
        }
        if let Some(span) = at.filter(|_| asked(c).is_none()) {
            c.injects.push(Param {
                name: VISIT_VISIBLE_INPUT.into(),
                ty: Some(TypeExpr::Named("bool".into(), span)),
                span,
            });
        }
    }
}

fn replace(e: &mut Expr, asked: &mut Option<crate::Span>) {
    match e {
        Expr::Call(name, args, span) if name == VISIT_VISIBLE && args.is_empty() => {
            asked.get_or_insert(*span);
            *e = Expr::Ident(VISIT_VISIBLE_INPUT.into(), *span);
        }
        _ => e.operands_mut().for_each(|part| replace(part, asked)),
    }
}

/// The first call in a component that asks if its visit is on screen.
pub fn asked(c: &Component) -> Option<crate::Span> {
    let input = c.injects.iter().find(|p| p.name == VISIT_VISIBLE_INPUT);
    input.map(|p| p.span)
}

/// The state that the engine writes.
pub(super) fn state(span: crate::Span) -> Binding {
    let number = TypeExpr::Named("number".into(), span);
    Binding {
        name: COVERED_VISITS.into(),
        expr: Expr::Typed(
            Box::new(Expr::List(Default::default(), span)),
            TypeExpr::List(Box::new(number), span),
            span,
        ),
        span,
    }
}

/// What the visit of an `outlet` provides to the components on it.
pub(super) fn provided(visit: &RouteVisit, span: crate::Span) -> Expr {
    let id = Expr::Member(
        Box::new(Expr::Ident(visit.entry.clone(), span)),
        "id".into(),
        span,
    );
    let covered = vec![Expr::Ident(COVERED_VISITS.into(), span), id];
    let covered = Expr::Call("includes".into(), covered.into(), span);
    Expr::Unary(crate::ast::UnOp::Not, Box::new(covered), span)
}
