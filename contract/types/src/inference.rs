//! The type of an expression, and of the arms of a choice.

use super::{
    ascribe, calls, checks, collections, enums, err, held, ids, lists, match_arms, optional_chain,
    records, routes, tagged_enums, Ref, Scope, Shapes, StatusRef, Ty, TypeError,
};
use contract_syntax::{BinOp, Expr, TemplatePart, UnOp};

/// Infer an expression's type in `scope`, refusing one no value of could
/// cross every target ([`Shapes::bounded`]): `some`, `map` and the roster's
/// options and lists are where an inferred type grows.
pub fn infer(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    let t = infer_unbounded(e, scope, shapes)?;
    shapes.bounded(&t, e.span())?;
    Ok(t)
}

fn infer_unbounded(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    Ok(match e {
        Expr::Number(..) => Ty::Number,
        Expr::Str(_, span) => shapes.defaulted_inputs.get(span).cloned().unwrap_or(Ty::String),
        Expr::Bool(..) => Ty::Bool,
        Expr::Template(parts, _) => {
            for p in parts {
                if let TemplatePart::Expr(x) = p {
                    let t = infer(x, scope, shapes)?;
                    if !matches!(t, Ty::Number | Ty::String | Ty::Enum(_) | Ty::Bool) {
                        let hint = if matches!(t, Ty::Id(..)) {
                            ": format an opaque `Id<T>` explicitly with `formatId(...)`"
                        } else {
                            ""
                        };
                        return crate::err_for_type(&t,
                            "type-template-part",
                            format!("a template part must be a number, string, or bool, not `{t}`{hint}"),
                            x.span(),
                        );
                    }
                }
            }
            Ty::String
        }
        Expr::None(_) => Ty::Option(Box::new(Ty::Unknown)),
        // `[a, b]`'s items unify as the arms of `?:` do (LLP 1088 §9.1).
        // `[]` is a `list<?>` as `none` is an `option<?>`: the other arm of a
        // `match` or `?:`, a declared `list<T>`, or a write into the state
        // it initializes fills the `?` through `unify`.
        Expr::List(items, _) => {
            let item = lists::literal(items, |_, x| infer(x, scope, shapes))?;
            if shapes.track_list_maxima {
                Ty::BoundedList(Box::new(item), items.len() as u32)
            } else {
                Ty::List(Box::new(item))
            }
        }
        Expr::Some(inner, _) => optional_chain::some(inner, scope, shapes)?,
        Expr::NamedArg(_, _, span) => {
            return err(
                "type-named-argument",
                "named arguments go to a component use, a shape's call (`Row(title=…)`), `empty(…)`, `t(…)`, a canvas `surface=` binding and `share`, `scrollIntoView`, `setSelectionRange`; another call's arguments are positional",
                *span,
            )
        }
        Expr::Hole(_) => Ty::Unknown,
        Expr::OutcomeIs { subject, span, .. } => {
            let t = infer(subject, scope, shapes)?;
            if t == Ty::Unknown {
                return Ok(Ty::Bool);
            }
            return err(
                "type-outcome-subject",
                format!(
                    "`is Ok|Pending|Failed|Idle` requires an unshadowed `resource` or `mutation`, given `{t}`"
                ),
                *span,
            );
        }
        Expr::Ident(name, span) => match scope.lookup(name) {
            Some(_) if name.strip_prefix("@operation:").is_some_and(|target| !matches!(scope.lookup(target), Some((Ref::Mutation(_), _)))) => {
                return err("type-operation-argument", "Name an unshadowed kept mutation in `operation(…)`.", *span);
            }
            Some(_) if shapes.collections.as_ref().is_some_and(|c| c.reads.contains(span)) => {
                return err(
                    "type-collection-window",
                    format!("rename the value shadowing `{name}` to read that collection in one windowed list"),
                    *span,
                );
            }
            Some((_, t)) => t.clone(),
            None => {
                if let Some(target) = name.strip_prefix("@operation:") {
                    return err("type-operation-argument", format!("`{target}` is not a kept mutation. Add `keep` to its mutation or remove `operation({target})`."), *span);
                }
                if let Some((ty, _)) = shapes.data(name) {
                    return Ok(ty.clone());
                }
                if let Some(collections) = &shapes.collections {
                    if let Some(decl) = collections.collection(name, *span) {
                        if collections.reads.contains(span) {
                            return Ok(Ty::List(Box::new(Ty::Record(decl.shape.clone()))));
                        }
                        return Err(collections::window_error(name, *span));
                    }
                    if let Some(StatusRef::Write(_)) = collections.status(name, *span) {
                        return err(
                            "type-write-result-value",
                            format!("read `{name}` with `pending({name})`, `failed({name})` or `failure({name})`"),
                            *span,
                        );
                    }
                }
                let hint = if scope.probing {
                    String::new()
                } else if name.contains('-') {
                    " (a name may contain hyphens, as in CSS, so subtraction between two names needs spaces: `a - b`)".to_owned()
                } else {
                    scope
                        .suggest(name)
                        .map(|guess| format!("; did you mean `{guess}`?"))
                        .unwrap_or_default()
                };
                return crate::err_dependent(name == "?",
                    "type-unknown-name",
                    format!("unknown name `{name}`{hint}"),
                    *span,
                );
            }
        },
        Expr::Member(obj, field, span) => {
            if let Some(site) = shapes.write_id_site(e) {
                if scope.write_id(site).is_some() {
                    return Ok(Ty::String);
                }
                return err(
                    "type-write-result-value",
                    "read a write result's `id` after a named origin `add` in the same action block",
                    obj.span(),
                );
            }
            let t = infer(obj, scope, shapes)?;
            if obj.in_optional_chain() {
                return optional_chain::field(&t, field, *span, scope, shapes);
            }
            match &t {
                Ty::Record(shape) => match shapes.field(shape, field) {
                    Some((_, ft)) => ft.clone(),
                    None => {
                        let mut e = shapes.unknown_field(shape, field, *span, scope);
                        if shape == "Params" && shapes.routes.is_some() {
                            e.message.extend(routes::query_param_hint(obj, field));
                        }
                        return Err(e);
                    }
                },
                Ty::Option(inner) => return Err(checks::option_field_error(&t, inner, field, shapes, *span)),
                other => {
                    // `xs.length`, `xs.map`: the web's properties and methods.
                    let fix = match field.as_str() {
                        "length" | "map" | "filter" | "join" | "includes" | "startsWith"
                        | "endsWith" | "concat" | "slice" | "indexOf" | "split" | "count"
                        | "size" => {
                            format!(": {}", contract_syntax::idioms::method_fix(field))
                        }
                        _ => String::new(),
                    };
                    return crate::err_for_type(other,
                        "type-not-a-record",
                        format!("`{other}` has no fields{fix}"),
                        *span,
                    )
                }
            }
        }
        Expr::Call(name, args, span) => return calls::infer_call(name, args, *span, scope, shapes),
        Expr::RecordUpdate { base, fields, span } => {
            return records::infer_record_update(base, fields, *span, scope, shapes)
        }
        Expr::Unary(op, inner, span) => {
            if let Some(e) = calls::unquoted_token(*op, inner, scope, *span) {
                return Err(e);
            }
            let t = infer(inner, scope, shapes)?;
            if t == Ty::Unknown {
                return Ok(Ty::Unknown);
            }
            let (sign, takes) = match op {
                UnOp::Neg => ("-", Ty::Number),
                UnOp::Not => ("!", Ty::Bool),
            };
            if t != takes {
                return err(
                    "type-operand",
                    format!("cannot apply `{sign}` to `{t}`"),
                    *span,
                );
            }
            t
        }
        Expr::Binary(op, a, b, span) => {
            // `==` and `!=` judge a string literal against an enum operand.
            let (ta, tb) = if matches!(op, BinOp::Eq | BinOp::Ne) {
                let ta = enums::operand(a, b, scope, shapes)?;
                (ta, enums::operand(b, a, scope, shapes)?)
            } else {
                (infer(a, scope, shapes)?, infer(b, scope, shapes)?)
            };
            if matches!(op, BinOp::Eq | BinOp::Ne) {
                held::compared(&ta, &tb, *span)?;
            }
            // An operand still `?` (a derive not yet settled in the fixpoint)
            // defers the whole expression; the fixpoint retries it.
            if ta == Ty::Unknown || tb == Ty::Unknown {
                return Ok(match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => Ty::Unknown,
                    _ => Ty::Bool,
                });
            }
            match op {
                BinOp::Add => match (&ta, &tb) {
                    (Ty::Number, Ty::Number) => Ty::Number,
                    (a, b) if a.is_string() && b.is_string() => Ty::String,
                    // @ref LLP 1116.016 D5 — `"Total: " + n` is a template.
                    (a, b)
                        if (a.is_string() && matches!(b, Ty::Number | Ty::Bool))
                            || (b.is_string() && matches!(a, Ty::Number | Ty::Bool)) =>
                    {
                        return err(
                            "type-operand",
                            format!("`+` joins two strings, given `{ta}` and `{tb}`: write a template, `` `Total: ${{n}}` `` for `\"Total: \" + n`"),
                            *span,
                        )
                    }
                    _ => {
                        if let Some(e) = ids::refuse_op("`+`", &ta, &tb, *span) {
                            return Err(e);
                        }
                        return err(
                            "type-operand",
                            format!(
                                "`+` needs two numbers or two strings, given `{ta}` and `{tb}`"
                            ),
                            *span,
                        )
                    }
                },
                BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                    if let Some(e) = ids::refuse_op("arithmetic", &ta, &tb, *span) {
                        return Err(e);
                    }
                    if ta != Ty::Number || tb != Ty::Number {
                        return err(
                            "type-operand",
                            format!("arithmetic needs numbers, given `{ta}` and `{tb}`"),
                            *span,
                        );
                    }
                    Ty::Number
                }
                // Two strings compare as JavaScript's `IsLessThan` does: in
                // UTF-16 code-unit order (LLP 1088 D1).
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if let Some(e) = ids::refuse_op("ordering", &ta, &tb, *span) {
                        return Err(e);
                    }
                    if !(ta == Ty::Number && tb == Ty::Number || ta.is_string() && tb.is_string()) {
                        return err(
                            "type-operand",
                            format!(
                                "comparison needs two numbers or two strings, given `{ta}` and `{tb}`"
                            ),
                            *span,
                        );
                    }
                    Ty::Bool
                }
                BinOp::Eq | BinOp::Ne => {
                    ids::check_eq(&ta, &tb, a.span(), b.span(), *span, shapes)?;
                    if !ids::can_unify_symmetric(&ta, &tb) {
                        return Err(checks::option_compare_error(&ta, &tb, *span));
                    }
                    Ty::Bool
                }
                BinOp::And | BinOp::Or => {
                    if ta != Ty::Bool || tb != Ty::Bool {
                        let sign = if *op == BinOp::And { "&&" } else { "||" };
                        return err(
                            "type-operand",
                            format!("`{sign}` needs bools, given `{ta}` and `{tb}`"),
                            *span,
                        );
                    }
                    Ty::Bool
                }
            }
        }
        Expr::Ternary(..) | Expr::Match { .. } => {
            let (ta, tb) = arms(e, scope, shapes, infer)?;
            ta.unify(&tb).ok_or_else(|| disagree(e, &ta, &tb))?
        }
        Expr::ParseId {
            entity,
            carrier,
            expr,
            ..
        } => ids::infer_parse_id(entity, *carrier, expr, scope, shapes)?,
        Expr::EnumVariant {
            enum_name,
            variant,
            args,
            span,
        } => tagged_enums::infer_variant(enum_name, variant, args, *span, scope, shapes)?,
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => match_arms::infer_expr_match(
            e,
            subject,
            outcome.as_deref(),
            arms,
            *span,
            scope,
            shapes,
        )?,
        Expr::Let {
            name, value, body, ..
        } => {
            let t = infer(value, scope, shapes)?;
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), t)]);
            infer(body, &inner, shapes)?
        }
        Expr::Typed(value, ty, span) => {
            let t = infer(value, scope, shapes)?;
            ascribe(&t, value, ty, shapes, *span, scope)?
        }
        Expr::Arrow { span, .. } => {
            return err(
                "type-arrow-position",
                "an arrow function is only the callback of `map`, `filter` or `sortBy`: `xs.map((item, index) => …)`, `sortBy(xs, item => key)`",
                *span,
            )
        }
    })
}

/// Infer `e`, recording every nested `Expr::Ternary`'s own inferred type into `memo`
/// in a single O(|e|) pass (`LLP 1243.000` D2.7). Lowering calls this once on the
/// outermost ternary so nested ternaries read their exact own type without O(k^2)
/// re-inference or altering mixed-carrier `Id<T>` `ToString` placement.
pub fn infer_recording_ternaries(
    e: &Expr,
    scope: &Scope,
    shapes: &Shapes,
    memo: &mut std::collections::HashMap<*const Expr, Option<Ty>>,
) -> Result<Ty, TypeError> {
    match e {
        Expr::Ternary(c, a, b, _) => {
            let tc = infer(c, scope, shapes)?;
            if tc != Ty::Bool {
                memo.insert(e as *const Expr, None);
                return crate::err_for_type(
                    &tc,
                    "type-condition",
                    format!("a condition must be a bool, given `{tc}`"),
                    c.span(),
                );
            }
            let ta = infer_recording_ternaries(a, scope, shapes, memo)?;
            let tb = infer_recording_ternaries(b, scope, shapes, memo)?;
            match ta.unify(&tb) {
                Some(ty) => {
                    memo.insert(e as *const Expr, Some(ty.clone()));
                    Ok(ty)
                }
                None => {
                    memo.insert(e as *const Expr, None);
                    Err(disagree(e, &ta, &tb))
                }
            }
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => {
            let ts = infer(subject, scope, shapes)?;
            let Ty::Option(inner) = ts else {
                return crate::err_for_type(
                    &ts,
                    "type-match-subject",
                    format!("`match` needs an option, given `{ts}`"),
                    subject.span(),
                );
            };
            let mut inner_scope = scope.clone();
            inner_scope.push(vec![(var.clone(), Ref::Local(0), (*inner).clone())]);
            let ta = infer_recording_ternaries(some, &inner_scope, shapes, memo)?;
            let tb = infer_recording_ternaries(none, scope, shapes, memo)?;
            ta.unify(&tb).ok_or_else(|| disagree(e, &ta, &tb))
        }
        Expr::Let {
            name, value, body, ..
        } => {
            let t = infer_recording_ternaries(value, scope, shapes, memo)?;
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), t)]);
            infer_recording_ternaries(body, &inner, shapes, memo)
        }
        Expr::Typed(value, ty, span) => {
            let t = infer_recording_ternaries(value, scope, shapes, memo)?;
            ascribe(&t, value, ty, shapes, *span, scope)
        }
        _ => infer(e, scope, shapes),
    }
}

/// The two arms of a ternary or a `match`, each typed by `leaf` once the
/// condition is a bool or the subject an option.
pub(crate) fn arms<T>(
    e: &Expr,
    scope: &Scope,
    shapes: &Shapes,
    leaf: fn(&Expr, &Scope, &Shapes) -> Result<T, TypeError>,
) -> Result<(T, T), TypeError> {
    match e {
        Expr::Ternary(c, a, b, _) => {
            // Naming the type defers a condition still `?` (a derive the fixpoint has
            // not settled) the way `Binary` does: the message carries `?`, the
            // round skips it, and the strict pass reports what never types.
            let tc = infer(c, scope, shapes)?;
            if tc != Ty::Bool {
                return crate::err_for_type(
                    &tc,
                    "type-condition",
                    format!("a condition must be a bool, given `{tc}`"),
                    c.span(),
                );
            }
            Ok((leaf(a, scope, shapes)?, leaf(b, scope, shapes)?))
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => {
            let ts = infer(subject, scope, shapes)?;
            let Ty::Option(inner) = ts else {
                return crate::err_for_type(
                    &ts,
                    "type-match-subject",
                    format!("`match` needs an option, given `{ts}`"),
                    subject.span(),
                );
            };
            let mut inner_scope = scope.clone();
            inner_scope.push(vec![(var.clone(), Ref::Local(0), (*inner).clone())]);
            Ok((
                leaf(some, &inner_scope, shapes)?,
                leaf(none, scope, shapes)?,
            ))
        }
        _ => unreachable!("a ternary or a `match`"),
    }
}

/// Two arm types where one was needed.
pub(crate) fn disagree(e: &Expr, ta: &Ty, tb: &Ty) -> TypeError {
    let (what, fix) = match e {
        Expr::Match { var, .. } if var.starts_with(Expr::OPT_BINDER) => (
            "the two sides of `??` disagree",
            match tb {
                Ty::Option(_) => ". End the chain with a value that is not an option, as in `a ?? b ?? c`. For an option, write `match a { case some(x) => some(x), case none => b }`",
                _ => "",
            },
        ),
        Expr::Match { .. } => ("`match` arms disagree", ""),
        _ => ("branches disagree", ""),
    };
    TypeError::new(
        "type-branches",
        format!("{what}: `{ta}` and `{tb}`{fix}"),
        e.span(),
    )
}
