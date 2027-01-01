//! Type-checking for component-inline properties and erased `requires` clauses (`LLP 1196` D3b).

use super::{infer, ComponentTypes, Ref, Scope, Shapes, Sink, Ty, TypeError};
use contract_syntax::{
    Component, Expr, PropertyDecl, PropertyForm, PropertyKind, RequiresClause, Span,
};

/// Check `Action.requires` clauses in the action's scope (component + parameters).
pub(crate) fn check_requires_list(
    requires: &[RequiresClause],
    scope: &Scope,
    shapes: &Shapes,
    sink: &mut Sink,
) {
    for req in requires {
        match infer(&req.expr, scope, shapes) {
            Ok(Ty::Bool | Ty::Unknown) => {}
            Ok(other) => sink.push(TypeError::new(
                "type-requires",
                format!("`requires` expects `bool`, given `{other}`"),
                req.expr.span(),
            )),
            Err(e) => sink.push(e),
        }
    }
}

/// Check `Component.requires` and `Component.properties` in the component's scope.
pub(crate) fn check_component_properties(
    c: &Component,
    ct: &ComponentTypes,
    scope: &Scope,
    shapes: &Shapes,
    sink: &mut Sink,
) {
    check_requires_list(&c.requires, scope, shapes, sink);
    for prop in &c.properties {
        check_property(c, ct, prop, scope, shapes, sink);
    }
}

fn check_property(
    c: &Component,
    ct: &ComponentTypes,
    prop: &PropertyDecl,
    scope: &Scope,
    shapes: &Shapes,
    sink: &mut Sink,
) {
    let mut prop_scope = scope.clone();
    let allow_old = match &prop.kind {
        PropertyKind::Always => false,
        PropertyKind::Clock => true,
        PropertyKind::NeverRefuses => {
            if !c.actions.iter().any(|a| a.name == prop.name) {
                sink.push(TypeError::new(
                    "type-property-action",
                    format!(
                        "`never refuses` names unknown action `{}` in `{}`",
                        prop.name, c.name
                    ),
                    prop.span,
                ));
            }
            return;
        }
        PropertyKind::After(act_name) => {
            if let Some((ai, act)) = c
                .actions
                .iter()
                .enumerate()
                .find(|(_, a)| a.name == *act_name)
            {
                prop_scope.push(
                    act.params
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            (
                                p.name.clone(),
                                Ref::Param(i as u32),
                                ct.actions[ai][i].clone(),
                            )
                        })
                        .collect(),
                );
            } else {
                sink.push(TypeError::new(
                    "type-property-action",
                    format!("`after` names unknown action `{act_name}` in `{}`", c.name),
                    prop.span,
                ));
            }
            true
        }
    };

    for line in &prop.lines {
        match &line.form {
            PropertyForm::OnlyWrites(slots) => {
                for slot in slots {
                    let known = c.states.iter().any(|s| s.name == *slot)
                        || c.mutations.iter().any(|m| m.name == *slot);
                    if !known {
                        sink.push(TypeError::new("type-property-slot", format!(
                                "`only writes` names `{slot}`, which is not a state or mutation of `{}`",
                                c.name
                            ), line.span));
                    }
                }
            }
            PropertyForm::Expr(expr) => {
                let Some(rewritten) = strip_old_calls(expr, allow_old, c, sink) else {
                    continue;
                };
                match infer(&rewritten, &prop_scope, shapes) {
                    Ok(Ty::Bool | Ty::Unknown) => {}
                    Ok(other) => sink.push(TypeError::new(
                        "type-property-expr",
                        format!("property `expect` expects `bool`, given `{other}`"),
                        expr.span(),
                    )),
                    Err(e) => sink.push(e),
                }
            }
            PropertyForm::Hold { name, .. } => {
                if prop_scope.lookup(name).is_none() {
                    sink.push(TypeError::new(
                        "type-property-slot",
                        format!("property names unknown state/derive `{name}`"),
                        line.span,
                    ));
                }
            }
            PropertyForm::Command { .. } => {}
        }
    }
}

/// Validate `old(slot)` calls and rewrite them to their bare slot identifier for type inference.
fn strip_old_calls(expr: &Expr, allow_old: bool, c: &Component, sink: &mut Sink) -> Option<Expr> {
    match expr {
        Expr::Call(name, args, span) if name == "old" => {
            if !allow_old {
                sink.push(TypeError::new(
                    "type-property-old",
                    "`old(...)` is only allowed inside `after` properties".into(),
                    *span,
                ));
                return None;
            }
            match args.as_slice() {
                [Expr::Ident(slot, id_span)] => {
                    let known = c.states.iter().any(|s| s.name == *slot)
                        || c.derives.iter().any(|d| d.name == *slot)
                        || c.mutations.iter().any(|m| m.name == *slot);
                    if !known {
                        sink.push(TypeError::new(
                            "type-property-old",
                            format!(
                                "`old({slot})` must name a state, derive, or mutation of `{}`",
                                c.name
                            ),
                            *id_span,
                        ));
                        return None;
                    }
                    Some(Expr::Ident(slot.clone(), *id_span))
                }
                _ => {
                    sink.push(TypeError::new(
                        "type-property-old",
                        "`old(...)` takes one bare state or derive identifier".into(),
                        *span,
                    ));
                    None
                }
            }
        }
        Expr::Unary(op, inner, span) => Some(Expr::Unary(
            *op,
            Box::new(strip_old_calls(inner, allow_old, c, sink)?),
            *span,
        )),
        Expr::Binary(op, a, b, span) => Some(Expr::Binary(
            *op,
            Box::new(strip_old_calls(a, allow_old, c, sink)?),
            Box::new(strip_old_calls(b, allow_old, c, sink)?),
            *span,
        )),
        Expr::Ternary(cond, t, e, span) => Some(Expr::Ternary(
            Box::new(strip_old_calls(cond, allow_old, c, sink)?),
            Box::new(strip_old_calls(t, allow_old, c, sink)?),
            Box::new(strip_old_calls(e, allow_old, c, sink)?),
            *span,
        )),
        Expr::Call(name, args, span) => {
            let mut out = Vec::with_capacity(args.len());
            for a in args {
                out.push(strip_old_calls(a, allow_old, c, sink)?);
            }
            Some(Expr::Call(name.clone(), out.into(), *span))
        }
        Expr::Member(obj, field, span) => Some(Expr::Member(
            Box::new(strip_old_calls(obj, allow_old, c, sink)?),
            field.clone(),
            *span,
        )),
        Expr::Some(inner, span) => Some(Expr::Some(
            Box::new(strip_old_calls(inner, allow_old, c, sink)?),
            *span,
        )),
        Expr::Typed(inner, ty, span) => Some(Expr::Typed(
            Box::new(strip_old_calls(inner, allow_old, c, sink)?),
            ty.clone(),
            *span,
        )),
        Expr::ParseId {
            entity,
            carrier,
            expr: inner,
            span,
        } => Some(Expr::ParseId {
            entity: entity.clone(),
            carrier: *carrier,
            expr: Box::new(strip_old_calls(inner, allow_old, c, sink)?),
            span: *span,
        }),
        Expr::List(xs, span) => {
            let mut out = Vec::with_capacity(xs.len());
            for x in xs {
                out.push(strip_old_calls(x, allow_old, c, sink)?);
            }
            Some(Expr::List(out.into(), *span))
        }
        other => {
            // Check no nested `old(...)` hides inside other compound expressions.
            for child in other.operands() {
                if contains_old(child) {
                    sink.push(TypeError::new(
                        "type-property-old",
                        "`old(...)` is not supported inside this subexpression".into(),
                        span_of(child),
                    ));
                    return None;
                }
            }
            Some(other.clone())
        }
    }
}

fn contains_old(expr: &Expr) -> bool {
    matches!(expr, Expr::Call(name, _, _) if name == "old") || expr.operands().any(contains_old)
}

fn span_of(expr: &Expr) -> Span {
    expr.span()
}
