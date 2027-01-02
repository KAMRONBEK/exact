//! The visits of a route as expressions, and what a resource of each visit reads.

use super::*;

/// A fixed subsection and its screen share one arm per visit. Walk substituted
/// expressions so a prop or a chain of derives cannot hide a different owner.
pub(in crate::inline) fn visit_inputs(
    root: &super::Component,
    owners: &[super::Owner],
    visits: &std::collections::BTreeMap<String, (super::Owner, String)>,
    refused: &mut super::super::Refused,
) -> Vec<(usize, usize, bool)> {
    use super::Owner;
    use std::collections::BTreeMap;
    if visits.is_empty() {
        return Vec::new();
    }
    let slots: BTreeMap<_, _> = root
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.as_str(), i))
        .collect();
    let settled: BTreeSet<_> = root
        .resources
        .iter()
        .map(|r| r.name.as_str())
        .chain(root.mutations.iter().map(|m| m.name.as_str()))
        .chain(root.derives.iter().map(|d| d.name.as_str()))
        .collect();
    let mut inputs = Vec::new();
    let mut seen = refused.len();
    'request: for (resource, r) in root.resources.iter().enumerate() {
        // A second source follows the first one and has its gate, so one refusal stands for both.
        let again = refused.len() > std::mem::replace(&mut seen, refused.len());
        if again && r.name.contains("@else") {
            continue;
        }
        let Some((owner, entry)) = visits.get(&r.name) else {
            continue;
        };
        let keyed = entry.starts_with(Node::USE_BINDER);
        let reads = r.request_reads();
        let mut pending: Vec<_> = reads.iter().map(|id| (id.clone(), None)).collect();
        let mut required = BTreeSet::new();
        while let Some((name, before)) = pending.pop() {
            let refuse = |why: &str| {
                let resource = r.name.split('#').next().unwrap();
                let input = name.split('#').next().unwrap();
                super::SyntaxError {
                    id: "syntax-child-request-state",
                    message: if keyed {
                        format!("Keyed resource `{resource}` cannot read `{input}` {why}. Pass a value from outside the arm or initialize the input from a prop.")
                    } else {
                        format!(
                            "Route resource `{resource}` cannot read `{input}` {why}. \
                         Pass a route parameter or move the source to the root."
                        )
                    },
                    span: r.span,
                }
            };
            let Some(&slot) = slots.get(name.as_str()) else {
                if before.is_some() && settled.contains(name.as_str()) {
                    refused.push((r.name.clone(), refuse("before its input state initializes")));
                    continue 'request;
                }
                if let Some((source, _)) = visits.get(&name) {
                    if source == owner && root.resources[..resource].iter().any(|r| r.name == name)
                    {
                        continue;
                    }
                    let error = match source == owner {
                        true if authored(&name) == authored(&r.name) => own(r, keyed),
                        true => later(r, &name, keyed),
                        false => refuse("unless it is an earlier resource of this visit"),
                    };
                    refused.push((r.name.clone(), error));
                    continue 'request;
                }
                if name.contains('#') && name != *entry && !settled.contains(name.as_str()) {
                    refused.push((r.name.clone(), refuse("outside its visit")));
                    continue 'request;
                }
                continue;
            };
            if owners[slot] == Owner::Root || (keyed && owners[slot] == Owner::Instance) {
                continue;
            }
            if owners[slot] != *owner || !matches!(owner, Owner::Arm { .. }) {
                refused.push((r.name.clone(), refuse("from another owner")));
                continue 'request;
            }
            if before.is_some_and(|i| slot >= i) {
                refused.push((r.name.clone(), refuse("before it initializes")));
                continue 'request;
            }
            if required.insert(slot) {
                let mut init = BTreeSet::new();
                collect_expr_idents(&root.states[slot].expr, &mut BTreeSet::new(), &mut init);
                pending.extend(init.into_iter().map(|id| (id, Some(slot))));
            }
        }
        inputs.extend(
            required
                .into_iter()
                .map(|slot| (resource, slot, !reads.contains(&root.states[slot].name))),
        );
    }
    inputs
}

/// `refresh all` names a resource that each visit of a route's screen has for itself.
pub(in crate::inline) fn shared_refreshes(
    body: &[crate::Stmt],
    resources: &[crate::ast::ResourceDecl],
    visits: &std::collections::BTreeMap<String, (super::Owner, String)>,
    errors: &mut Vec<super::SyntaxError>,
) {
    for stmt in body {
        match stmt {
            crate::Stmt::Refresh {
                target,
                all: true,
                span,
                ..
            } if !visits.contains_key(target) => {
                let Some(resource) = resources.iter().find(|r| r.name == *target) else {
                    continue;
                };
                let name = authored(target);
                let message = if resource.each.is_some() && target.contains('#') {
                    format!("Write `refresh {name}` for this row. To refresh all rows together, declare a list resource in the root.")
                } else {
                    format!(
                        "`refresh all` asks for every open visit of a route's screen, and no such \
                         screen declares `{name}`. Write `refresh {name}`, which asks for all of it."
                    )
                };
                errors.push(super::SyntaxError {
                    id: "syntax-refresh-all",
                    message,
                    span: *span,
                });
            }
            _ => {}
        }
        for block in stmt.blocks() {
            shared_refreshes(block, resources, visits, errors);
        }
    }
}

/// The name that the author wrote, also for a request of a resource with a second source.
fn authored(name: &str) -> &str {
    name.split(['#', '@']).next().unwrap()
}

fn kind(keyed: bool) -> &'static str {
    if keyed {
        "Keyed"
    } else {
        "Route"
    }
}

fn own(r: &crate::ast::ResourceDecl, keyed: bool) -> super::SyntaxError {
    let resource = r.name.split('#').next().unwrap();
    super::SyntaxError {
        id: "syntax-child-request-state",
        message: format!(
            "{} resource `{resource}` cannot read its own answer or status to decide what it \
             asks. Keep what it needs in a state, or read another resource declared above it.",
            kind(keyed)
        ),
        span: r.span,
    }
}

fn later(r: &crate::ast::ResourceDecl, read: &str, keyed: bool) -> super::SyntaxError {
    let resource = r.name.split('#').next().unwrap();
    let input = read.split('#').next().unwrap();
    // Two members of one store change places there, and one of a store moves with its line.
    let store = |name: &str| name.split_once('.').map(|(alias, _)| alias.to_owned());
    let declared = match (store(input), store(resource)) {
        (Some(a), Some(b)) if a == b => {
            let own = |name: &str| name[a.len() + 1..].to_owned();
            format!(
                "in the store, declare `{}` above `{}`",
                own(input),
                own(resource)
            )
        }
        (None, _) => format!("declare `{input}` above `{resource}`"),
        (Some(alias), _) => format!("write the line of the store `{alias}` above `{resource}`"),
    };
    super::SyntaxError {
        id: "syntax-child-request-state",
        message: format!(
            "{} resource `{resource}` reads `{input}`, which is declared below it. The requests of \
             a {} run in the order of their declarations, so {declared}.",
            kind(keyed),
            if keyed { "call" } else { "screen" }
        ),
        span: r.span,
    }
}

pub(in crate::inline) fn route_visits_expr(
    file: &File,
    routes: &RoutesDecl,
    names: &[String],
    span: Span,
) -> Expr {
    let tabbed = routes.rows.iter().any(|r| r.tab);
    let settled_guards = has_settled_route_guards(file);
    let all_entries = if tabbed {
        let tabs = Expr::Member(
            Box::new(Expr::Ident(routes.slot.clone(), span)),
            "tabs".into(),
            span,
        );
        let map_stacks = Expr::Call(
            "map".into(),
            vec![
                tabs,
                Expr::Arrow {
                    params: vec!["@rt".into()],
                    body: Box::new(Expr::Member(
                        Box::new(Expr::Ident("@rt".into(), span)),
                        "stack".into(),
                        span,
                    )),
                    span,
                },
            ]
            .into(),
            span,
        );
        Expr::Call("flat".into(), vec![map_stacks].into(), span)
    } else {
        Expr::Call(
            "stack".into(),
            vec![Expr::Ident(routes.slot.clone(), span)].into(),
            span,
        )
    };
    let rows: Vec<_> = (routes.rows.iter())
        .filter(|row| names.contains(&row.name))
        .collect();
    let name_eq = visits_any("@re", &rows, span);
    let pred = if settled_guards {
        Expr::Binary(
            BinOp::And,
            Box::new(not_route_hold(span)),
            Box::new(name_eq),
            span,
        )
    } else {
        name_eq
    };
    // Routes that share an arm share their guards.
    let pred = match not_refused(file, routes, rows[0], "@re") {
        Some(asked) => Expr::Binary(BinOp::And, Box::new(pred), Box::new(asked), span),
        None => pred,
    };
    Expr::Call(
        "filter".into(),
        vec![
            all_entries,
            Expr::Arrow {
                params: vec!["@re".into()],
                body: Box::new(pred),
                span,
            },
        ]
        .into(),
        span,
    )
}

/// The answer at `index` of a resource over a list, as a list of at most one value. `at` would
/// put an optional answer inside a second option, which no type can hold.
fn answer_at(name: &str, index: Expr, shape: &TypeExpr, span: Span) -> Expr {
    let name = Expr::Ident(name.into(), span);
    let one = |subject: Expr| Expr::Match {
        subject: crate::Part::new(subject),
        var: "@val".into(),
        some: crate::Part::new(Expr::List(
            vec![Expr::Ident("@val".into(), span)].into(),
            span,
        )),
        none: crate::Part::new(Expr::List(Default::default(), span)),
        span,
    };
    if !matches!(shape, TypeExpr::Option(..)) {
        return one(Expr::Call("at".into(), vec![name, index].into(), span));
    }
    let next = Expr::Binary(
        BinOp::Add,
        Box::new(index.clone()),
        Box::new(Expr::Number(1.0, span)),
        span,
    );
    let member = Expr::Call("slice".into(), vec![name, index, next].into(), span);
    let present = Expr::Arrow {
        params: vec!["@member".into()],
        body: Box::new(one(Expr::Ident("@member".into(), span))),
        span,
    };
    let mapped = Expr::Call("map".into(), vec![member, present].into(), span);
    Expr::Call("flat".into(), vec![mapped].into(), span)
}

/// The first of `answers`, or `fallback`. An optional answer needs no fallback: its zero is `none`.
fn first_answer(answers: Expr, shape: &TypeExpr, fallback: Expr, span: Span) -> Expr {
    let first = Expr::Call("first".into(), vec![answers].into(), span);
    if matches!(shape, TypeExpr::Option(..)) {
        return first;
    }
    answer_or(first, "@hit", fallback, span)
}

/// The answer that the row at `index` asked for.
pub(in crate::inline) fn row_answer(
    name: &str,
    index: Expr,
    shape: &TypeExpr,
    fallback: Expr,
    span: Span,
) -> Expr {
    if matches!(shape, TypeExpr::Option(..)) {
        let answers = answer_at(name, index, shape, span);
        return first_answer(answers, shape, fallback, span);
    }
    let name = Expr::Ident(name.into(), span);
    let at = Expr::Call("at".into(), vec![name, index].into(), span);
    answer_or(at, "@answer", fallback, span)
}

fn answer_or(subject: Expr, var: &str, fallback: Expr, span: Span) -> Expr {
    Expr::Match {
        subject: crate::Part::new(subject),
        var: var.into(),
        some: crate::Part::new(Expr::Ident(var.into(), span)),
        none: crate::Part::new(fallback),
        span,
    }
}

/// Lookup expression selecting the single visit-owned member from lifted
/// `each` resource `lifted_name` whose visit id matches `visit_id_expr`.
pub(in crate::inline) fn route_resource_lookup_expr(
    visits: &Expr,
    lifted_name: &str,
    visit_id_expr: Expr,
    shape: &TypeExpr,
    fallback: Expr,
    span: Span,
) -> Expr {
    let some_list = answer_at(lifted_name, Expr::Ident("@ri".into(), span), shape, span);
    let eq_id = Expr::Binary(
        BinOp::Eq,
        Box::new(Expr::Member(
            Box::new(Expr::Ident("@candidate".into(), span)),
            "id".into(),
            span,
        )),
        Box::new(visit_id_expr),
        span,
    );
    let mapped = Expr::Call(
        "map".into(),
        vec![
            visits.clone(),
            Expr::Arrow {
                params: vec!["@candidate".into(), "@ri".into()],
                body: Box::new(Expr::choice(
                    eq_id,
                    some_list,
                    Expr::List(Default::default(), span),
                    span,
                )),
                span,
            },
        ]
        .into(),
        span,
    );
    let flat = Expr::Call("flat".into(), vec![mapped].into(), span);
    first_answer(flat, shape, fallback, span)
}

/// Construct the zero (or `else empty(...)` overridden) value expression for a
/// route-component resource shape.
pub(in crate::inline) fn zero_expr_for_type(
    ty: &TypeExpr,
    placeholder: Option<&Placeholder>,
    file: &File,
    span: Span,
) -> Expr {
    let mut visiting = BTreeSet::new();
    let overrides = placeholder
        .filter(|p| p.source == "empty")
        .map(|p| p.args.as_slice())
        .unwrap_or_default();
    build_zero_expr(ty, overrides, file, span, &mut visiting)
}

// A lookup needs a value expression. Only a resource declaration can call `empty`.
fn field_value(ty: &TypeExpr, value: &Expr, file: &File, visiting: &mut BTreeSet<String>) -> Expr {
    match (ty, value) {
        (_, Expr::Call(name, args, at)) if name == "empty" => {
            build_zero_expr(ty, args, file, *at, visiting)
        }
        (TypeExpr::Option(inner, _), Expr::Some(v, at)) => {
            Expr::Some(Box::new(field_value(inner, v, file, visiting)), *at)
        }
        (TypeExpr::List(inner, _) | TypeExpr::BoundedList(inner, ..), Expr::List(items, at)) => {
            Expr::List(
                items
                    .iter()
                    .map(|v| field_value(inner, v, file, visiting))
                    .collect(),
                *at,
            )
        }
        _ => value.clone(),
    }
}

fn build_zero_expr(
    ty: &TypeExpr,
    overrides: &[Expr],
    file: &File,
    span: Span,
    visiting: &mut BTreeSet<String>,
) -> Expr {
    match ty {
        TypeExpr::Named(name, _) => match name.as_str() {
            "number" => Expr::Number(0.0, span),
            "string" => Expr::Str(String::new(), span),
            "bool" => Expr::Bool(false, span),
            other => {
                if let Some(shape) = file.shapes.iter().find(|s| s.name == other) {
                    if !visiting.insert(other.to_owned()) {
                        return Expr::Ident("?".into(), span);
                    }
                    let mut args = Vec::with_capacity(shape.fields.len());
                    for field in &shape.fields {
                        let override_val = overrides.iter().find_map(|a| match a {
                            Expr::NamedArg(n, v, _) if n == &field.name => {
                                Some(field_value(&field.ty, v, file, visiting))
                            }
                            _ => None,
                        });
                        let val = override_val.unwrap_or_else(|| {
                            build_zero_expr(&field.ty, &[], file, span, visiting)
                        });
                        args.push(Expr::NamedArg(field.name.clone(), Box::new(val), span));
                    }
                    visiting.remove(other);
                    Expr::Call(shape.name.clone(), args.into(), span)
                } else if let Some(en) = file.enums.iter().find(|e| e.name == other) {
                    if let Some(first) = en.variants.first() {
                        let vargs = first
                            .fields
                            .iter()
                            .map(|f| build_zero_expr(&f.ty, &[], file, span, visiting))
                            .collect();
                        Expr::EnumVariant {
                            enum_name: en.name.clone(),
                            variant: first.name.clone(),
                            args: vargs,
                            span,
                        }
                    } else {
                        Expr::Str(String::new(), span)
                    }
                } else {
                    Expr::Str(String::new(), span)
                }
            }
        },
        TypeExpr::Enum(values, _) => Expr::Typed(
            Box::new(Expr::Str(values.first().cloned().unwrap_or_default(), span)),
            ty.clone(),
            span,
        ),
        TypeExpr::Id(entity, carrier, _) => Expr::ParseId {
            entity: entity.clone(),
            carrier: *carrier,
            expr: Box::new(match carrier {
                IdCarrier::Number => Expr::Number(0.0, span),
                IdCarrier::String => Expr::Str(String::new(), span),
            }),
            span,
        },
        TypeExpr::Option(_, _) => Expr::Typed(Box::new(Expr::None(span)), ty.clone(), span),
        TypeExpr::List(_, _) | TypeExpr::BoundedList(_, _, _) => Expr::Typed(
            Box::new(Expr::List(Default::default(), span)),
            ty.clone(),
            span,
        ),
        TypeExpr::Action(_, _) | TypeExpr::Infer(_) => Expr::None(span),
    }
}

pub(in crate::inline) fn restoration_errors(file: &File) -> Vec<SyntaxError> {
    let mut errors = Vec::new();
    for row in file.routes.iter().flat_map(|routes| &routes.rows) {
        let mut fields = row.fields.iter().filter(|f| f.name == "restore");
        let Some(field) = fields.next() else { continue };
        let resource = row
            .component
            .as_ref()
            .and_then(|name| file.components.iter().find(|c| c.name == *name))
            .and_then(|c| {
                c.resources
                    .iter()
                    .find(|r| matches!(&field.value, Expr::Ident(n, _) if *n == r.name))
            });
        let reason = match resource {
            _ if fields.next().is_some() => "has multiple dependencies",
            None => "needs a resource declared on the route component",
            Some(r) if r.gate.is_some() || r.each.is_some() || r.pages.is_some() || r.keep => {
                "cannot wait on a gated, repeated, paginated or kept resource"
            }
            Some(r) => match file.modules.iter().find(|m| m.name == r.source) {
                Some(m) if m.live => "cannot wait on a live source",
                Some(m) if m.local_read => continue,
                _ => "requires an app module read without network grants",
            },
        };
        errors.push(SyntaxError {
            id: "syntax-route-restore",
            message: format!("`restore=` on route `{}` {reason}, so name one unconditional local lookup with `restore=position`.", row.name),
            span: field.span,
        });
    }
    errors
}
