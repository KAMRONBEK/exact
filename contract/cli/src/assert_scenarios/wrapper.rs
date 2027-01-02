//! Synthesizes the root component that a scenario runs: the asserted component under a wrapper
//! that supplies its props.

use contract_syntax::ast::vnext::{AssertScenarioDecl, AssertStep};
use contract_syntax::{Action, Binding, Expr, File, Node, Param, Span, TemplatePart, TypeExpr};
use contract_types::{Checked, Ty};
use std::collections::BTreeMap;

pub(super) fn build_wrapper_file(
    checked: &Checked<'_>,
    target_idx: usize,
    sc: &AssertScenarioDecl,
) -> (File, BTreeMap<usize, usize>) {
    let mut wrapper = checked.file.clone();
    wrapper.routes = None;
    wrapper.names.authored_root = Some(checked.file.authored_root().span);
    if !wrapper
        .components
        .iter()
        .any(|c| c.mutations.iter().any(|m| m.keep.is_some()))
    {
        wrapper.sources.clear();
    }
    if wrapper.names.vnext().is_some() {
        let vn = wrapper.names.vnext_mut();
        vn.asserts.clear();
        vn.assert_scenarios.clear();
        vn.previews.clear();
        vn.app = None;
        vn.chrome.clear();
        vn.api_aliases.clear();
        vn.source_shapes.clear();
        vn.holes.clear();
        vn.refinements.clear();
        // The scenario decides for itself whether its calls need a second compile.
        vn.keep_keyed_calls = false;
        vn.share_all_calls = false;
    }

    let mut req_counts = BTreeMap::new();
    let target_ref = &checked.file.components[target_idx];
    let target_ct = &checked.types.components[target_idx];

    // Clone the target component into the root harness component:
    // - Non-action props become read-only root `state` bindings initialized to the scenario args
    //   (so target `state` initializers, `derive`s, `action`s, `requires`, and `expect`s all read them).
    // - Omitted `action(...)` props become empty `noop` actions on the root harness.
    // - Target's own states, derives, actions, and synthetic `__assert_*` derives stay at root level
    //   so `contract_lower` emits every one into `Plan` and `Runner` evaluates them on every turn.
    let mut host = wrapper.components[target_idx].clone();
    host.name = format!("__AssertHost_{}", target_ref.name);
    let orig_props = std::mem::take(&mut host.props);
    host.binding = None;
    host.slot = false;
    host.unnamed_slot = false;
    host.persist.clear();
    host.requires.clear();
    host.properties.clear();

    // A root inject reads its default in file scope, so the component's names cannot
    // capture a scenario argument.
    let host_name = host.name.clone();
    let defaults = &mut wrapper.names.vnext_mut().prop_defaults;
    let mut input = |name: String, ty: Option<TypeExpr>, value: &Expr| {
        host.injects.push(Param {
            name: name.clone(),
            ty,
            span: value.span(),
        });
        defaults.insert((host_name.clone(), name.clone()), value.clone());
        Expr::Ident(name, value.span())
    };

    let mut prop_states = Vec::new();
    for (pi, p) in orig_props.iter().enumerate() {
        if matches!(target_ct.props.get(pi), Some(Ty::Action(_))) {
            let params = match &p.ty {
                Some(TypeExpr::Action(Some(param_tys), _)) => param_tys
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| Param {
                        name: format!("__p{i}"),
                        ty: Some(ty.clone()),
                        span: sc.span,
                    })
                    .collect(),
                _ => match target_ct.props.get(pi) {
                    Some(Ty::Action(Some(tys))) => tys
                        .iter()
                        .enumerate()
                        .map(|(i, ty)| Param {
                            name: format!("__p{i}"),
                            ty: Some(ty_to_type_expr(ty, sc.span)),
                            span: sc.span,
                        })
                        .collect(),
                    _ => Vec::new(),
                },
            };
            host.actions.push(Action {
                name: p.name.clone(),
                params,
                requires: Vec::new(),
                body: Vec::new(),
                span: sc.span,
            });
        } else {
            let expr = match sc.args.iter().find(|arg| arg.name == p.name) {
                Some(arg) => input(
                    format!("__assert_prop_{}", p.name),
                    p.ty.clone(),
                    &arg.value,
                ),
                None => checked
                    .file
                    .filled_default(&target_ref.name, &p.name)
                    .expect("checked scenario supplies all required props"),
            };
            let expr = match &p.ty {
                Some(ty) => Expr::Typed(Box::new(expr), ty.clone(), p.span),
                None => expr,
            };
            prop_states.push(Binding {
                name: p.name.clone(),
                expr,
                span: p.span,
            });
        }
    }
    // Prepend prop states before target's own states so state initializers can read props.
    prop_states.extend(host.states);
    host.states = prop_states;

    // Attach synthetic `do` arg states, pre-step `Action.requires` derives, and `expect` derives.
    for (step_idx, step) in sc.steps.iter().enumerate() {
        match step {
            AssertStep::Do { action, args, .. } => {
                let mut declared = target_ref.actions.iter().zip(&target_ct.actions);
                if let Some((act, types)) = declared.find(|(a, _)| a.name == *action) {
                    // A state holds each argument, so it is evaluated once.
                    let args: Vec<_> = args
                        .iter()
                        .zip(act.params.iter().zip(types))
                        .enumerate()
                        .map(|(arg_idx, (arg, (param, inferred)))| {
                            let name = format!("__assert_arg_{step_idx}_{arg_idx}");
                            let ty = param.ty.clone();
                            let ty = ty.or_else(|| Some(ty_to_type_expr(inferred, arg.span())));
                            let read = input(format!("{name}_input"), ty, arg);
                            host.states.push(Binding {
                                name: name.clone(),
                                expr: read,
                                span: arg.span(),
                            });
                            Expr::Ident(name, arg.span())
                        })
                        .collect();
                    if !act.requires.is_empty() {
                        req_counts.insert(step_idx, act.requires.len());
                        let subst: BTreeMap<&str, &Expr> = act
                            .params
                            .iter()
                            .zip(args.iter())
                            .map(|(p, a)| (p.name.as_str(), a))
                            .collect();
                        for (req_idx, req) in act.requires.iter().enumerate() {
                            host.derives.push(Binding {
                                name: format!("__assert_req_{step_idx}_{req_idx}"),
                                expr: subst_expr(&req.expr, &subst),
                                span: req.span,
                            });
                        }
                    }
                }
            }
            AssertStep::Expect { lhs, rhs, span } => {
                host.derives.push(Binding {
                    name: format!("__assert_expect_{step_idx}_lhs"),
                    expr: lhs.clone(),
                    span: *span,
                });
                if let Some(r) = rhs {
                    host.derives.push(Binding {
                        name: format!("__assert_expect_{step_idx}_rhs"),
                        expr: r.clone(),
                        span: *span,
                    });
                }
            }
        }
    }

    // Strip `Action.requires` on the executable copy (we check them explicitly pre-step)
    // and replace any `Node::Children` in `host.view` with `Node::Empty` wrapped in a `column`.
    for act in &mut host.actions {
        act.requires.clear();
    }
    strip_children_nodes(&mut host.view);
    host.view = vec![Node::Element {
        tag: "column".to_string(),
        positional: Vec::new(),
        attrs: Vec::new(),
        children: host.view.into(),
        instance: 0,
        span: sc.span,
    }];

    wrapper.components.insert(0, host);
    (wrapper, req_counts)
}

fn strip_children_nodes(nodes: &mut [Node]) {
    for n in nodes.iter_mut() {
        match n {
            Node::Children { span } => *n = Node::Empty(*span),
            Node::Element { children, .. } | Node::Use { children, .. } => {
                strip_children_nodes(children);
            }
            Node::When {
                then, otherwise, ..
            } => {
                strip_children_nodes(then);
                strip_children_nodes(otherwise);
            }
            Node::Each { body, .. }
            | Node::Let { body, .. }
            | Node::WithStyle { body, .. }
            | Node::Section { body, .. } => strip_children_nodes(body),
            Node::Match { some, none, .. } => {
                strip_children_nodes(&mut some.1);
                strip_children_nodes(none);
            }
            Node::MatchArms { arms, .. } => {
                for arm in arms {
                    strip_children_nodes(&mut arm.body);
                }
            }
            Node::Empty(_) | Node::Slot { .. } | Node::Hole(_) => {}
        }
    }
}

fn ty_to_type_expr(ty: &Ty, span: Span) -> TypeExpr {
    match ty {
        Ty::Number => TypeExpr::Named("number".to_string(), span),
        Ty::String => TypeExpr::Named("string".to_string(), span),
        Ty::Bool => TypeExpr::Named("bool".to_string(), span),
        Ty::Record(n) | Ty::TaggedEnum(n) => TypeExpr::Named(n.clone(), span),
        Ty::Option(inner) => TypeExpr::Option(Box::new(ty_to_type_expr(inner, span)), span),
        Ty::List(inner) | Ty::BoundedList(inner, _) => {
            TypeExpr::List(Box::new(ty_to_type_expr(inner, span)), span)
        }
        Ty::Enum(vals) => TypeExpr::Enum(vals.clone(), span),
        Ty::Id(name, carrier) => TypeExpr::Id(name.clone(), *carrier, span),
        _ => TypeExpr::Named("string".to_string(), span),
    }
}

fn subst_expr(expr: &Expr, map: &BTreeMap<&str, &Expr>) -> Expr {
    if map.is_empty() {
        return expr.clone();
    }
    match expr {
        Expr::Ident(n, _) => map
            .get(n.as_str())
            .map_or_else(|| expr.clone(), |e| (*e).clone()),
        Expr::Typed(e, t, s) => Expr::Typed(Box::new(subst_expr(e, map)), t.clone(), *s),
        Expr::ParseId {
            expr: e,
            entity,
            carrier,
            span,
        } => Expr::ParseId {
            expr: Box::new(subst_expr(e, map)),
            entity: entity.clone(),
            carrier: *carrier,
            span: *span,
        },
        Expr::Some(e, s) => Expr::Some(Box::new(subst_expr(e, map)), *s),
        Expr::Unary(op, e, s) => Expr::Unary(*op, Box::new(subst_expr(e, map)), *s),
        Expr::Binary(op, a, b, s) => Expr::Binary(
            *op,
            Box::new(subst_expr(a, map)),
            Box::new(subst_expr(b, map)),
            *s,
        ),
        Expr::Ternary(c, t, e, s) => Expr::choice(
            subst_expr(c, map),
            subst_expr(t, map),
            subst_expr(e, map),
            *s,
        ),
        Expr::Member(obj, f, s) => Expr::Member(Box::new(subst_expr(obj, map)), f.clone(), *s),
        Expr::Call(n, args, s) => Expr::Call(
            n.clone(),
            args.iter().map(|a| subst_expr(a, map)).collect(),
            *s,
        ),
        Expr::RecordUpdate { base, fields, span } => Expr::RecordUpdate {
            base: Box::new(subst_expr(base, map)),
            fields: fields.iter().map(|a| subst_expr(a, map)).collect(),
            span: *span,
        },
        Expr::NamedArg(k, v, s) => Expr::NamedArg(k.clone(), Box::new(subst_expr(v, map)), *s),
        Expr::List(xs, s) => Expr::List(xs.iter().map(|x| subst_expr(x, map)).collect(), *s),
        Expr::Template(parts, s) => Expr::Template(
            parts
                .iter()
                .map(|p| match p {
                    TemplatePart::Text(t) => TemplatePart::Text(t.clone()),
                    TemplatePart::Expr(e) => TemplatePart::Expr(subst_expr(e, map)),
                })
                .collect(),
            *s,
        ),
        Expr::Let {
            name,
            value,
            body,
            span,
        } => {
            let mut inner = map.clone();
            inner.remove(name.as_str());
            Expr::Let {
                name: name.clone(),
                value: Box::new(subst_expr(value, map)),
                body: Box::new(subst_expr(body, &inner)),
                span: *span,
            }
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => {
            let mut inner = map.clone();
            inner.remove(var.as_str());
            Expr::Match {
                subject: contract_syntax::Part::new(subst_expr(subject, map)),
                var: var.clone(),
                some: contract_syntax::Part::new(subst_expr(some, &inner)),
                none: contract_syntax::Part::new(subst_expr(none, map)),
                span: *span,
            }
        }
        Expr::Arrow { params, body, span } => {
            let mut inner = map.clone();
            for p in params {
                inner.remove(p.as_str());
            }
            Expr::Arrow {
                params: params.clone(),
                body: Box::new(subst_expr(body, &inner)),
                span: *span,
            }
        }
        Expr::EnumVariant {
            enum_name,
            variant,
            args,
            span,
        } => Expr::EnumVariant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            args: args.iter().map(|a| subst_expr(a, map)).collect(),
            span: *span,
        },
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => Expr::EnumMatch {
            subject: Box::new(subst_expr(subject, map)),
            outcome: outcome.clone(),
            arms: arms
                .iter()
                .map(|a| {
                    let mut inner = map.clone();
                    for b in a.pattern.bindings() {
                        inner.remove(b.as_str());
                    }
                    contract_syntax::ast::vnext::EnumMatchArm {
                        pattern: a.pattern.clone(),
                        body: subst_expr(&a.body, &inner),
                        span: a.span,
                    }
                })
                .collect(),
            span: *span,
        },
        Expr::OutcomeIs {
            subject,
            variant,
            span,
        } => Expr::OutcomeIs {
            subject: Box::new(subst_expr(subject, map)),
            variant: *variant,
            span: *span,
        },
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(..) | Expr::Hole(..) => {
            expr.clone()
        }
    }
}
