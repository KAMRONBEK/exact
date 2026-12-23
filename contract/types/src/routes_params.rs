//! The values a route passes to its component, checked against the props that
//! take them and against the declared defaults (LLP 1212 D2).

use super::super::*;
use super::validate_typed_param;
use contract_syntax::{IdCarrier, Param, RouteDecl, RouteParam, RouteParamKindAst};

/// The refusal of a route parameter its component or its own default contradicts.
pub(crate) const MISTYPED: &str = "route-param-type";

/// Refuse a prop that cannot hold what the route passes it, and a query default
/// that is not a value of its parameter's type.
pub(crate) fn check_params(file: &File, types: &Types, sink: &mut Sink) {
    for row in file.routes.iter().flat_map(|r| &r.rows) {
        let target = (row.component.as_ref())
            .and_then(|name| file.components.iter().position(|c| c.name == *name));
        let props: Vec<(&Param, &Ty)> = target
            .and_then(|i| Some((&file.components[i], types.components.get(i)?)))
            .map(|(c, ct)| c.props.iter().zip(&ct.props).collect())
            .unwrap_or_default();
        // The parameters of one path share a span, and a sink keeps one refusal for each.
        let mut refused: Vec<(Span, String)> = Vec::new();
        for (prop, ty) in &props {
            let (span, message) = match row.param(&prop.name) {
                Some(param) if receives(param.kind, ty) => continue,
                Some(param) => (param.span, mismatch(row, param, &prop.name, ty)),
                None => match supplied(row, &prop.name, ty) {
                    Some(message) => (row.span, message),
                    None => continue,
                },
            };
            match refused.iter_mut().find(|(at, _)| *at == span) {
                Some((_, said)) => said.push_str(&format!("; {message}")),
                None => refused.push((span, message)),
            }
        }
        for query in &row.query_params {
            let Some(default) = &query.default_value else {
                continue;
            };
            // An empty default marks an absent value, which a number or a bool cannot.
            let decoded = |(p, ty): &(&Param, &Ty)| {
                p.name == query.name && (is_number(ty) || **ty == Ty::Bool)
            };
            if default.is_empty() && !props.iter().any(decoded) {
                continue;
            }
            if let Err(why) = validate_typed_param(default, &query.kind, file) {
                let message = format!(
                    "`{}` on route `{}` cannot default to {default:?}: {why}",
                    query.name, row.name
                );
                refused.push((query.span, message));
            }
        }
        for (span, message) in refused {
            sink.push(TypeError::new(MISTYPED, message, span));
        }
    }
}

/// The rows whose parameters `errors` refuse. The outlet decodes each parameter at
/// its row's span, so the refusals that follow from a mistyped one are there.
pub(crate) fn mistyped_rows(file: &File, errors: &[TypeError]) -> Vec<Span> {
    let refused = |at: Span| errors.iter().any(|e| e.id == MISTYPED && e.span == at);
    (file.routes.iter().flat_map(|r| &r.rows))
        .filter(|row| refused(row.span) || row.query_params.iter().any(|q| refused(q.span)))
        .map(|row| row.span)
        .collect()
}

/// Whether a prop of type `ty` can hold what the outlet decodes from `kind`: a
/// number, a bool, or for every other pair the text of the URL.
fn receives(kind: &RouteParamKindAst, ty: &Ty) -> bool {
    match ty {
        _ if holds_text(ty) => true,
        _ if is_number(ty) => numeric(kind),
        Ty::Bool => *kind == RouteParamKindAst::Bool,
        _ => false,
    }
}

fn holds_text(ty: &Ty) -> bool {
    matches!(ty, Ty::String | Ty::Id(_, IdCarrier::String) | Ty::Unknown)
}

fn is_number(ty: &Ty) -> bool {
    matches!(ty, Ty::Number | Ty::Id(_, IdCarrier::Number))
}

/// The refusal of a prop that takes the visit's URL, id or entry by its name but
/// not by its type.
fn supplied(row: &RouteDecl, prop: &str, ty: &Ty) -> Option<String> {
    let (passed, fits) = match prop {
        "url" | "visitId" => ("string", holds_text(ty)),
        "entry" => {
            let entry = matches!(ty, Ty::Record(name) if name == "Entry");
            ("Entry", entry || *ty == Ty::Unknown)
        }
        _ => return None,
    };
    (!fits).then(|| {
        format!(
            "`{}` takes `{prop}: {ty}`, but route `{}` passes `{prop}` as `{passed}`: declare `{prop}: {passed}`",
            row.component.as_deref().unwrap_or_default(),
            row.name
        )
    })
}

fn numeric(kind: &RouteParamKindAst) -> bool {
    matches!(
        kind,
        RouteParamKindAst::SafeUint | RouteParamKindAst::SafeInt
    )
}

fn mismatch(row: &RouteDecl, param: RouteParam, prop: &str, ty: &Ty) -> String {
    let (kind, value) = match param.kind {
        RouteParamKindAst::Text => ("string", "string"),
        RouteParamKindAst::SafeUint => ("uint", "number"),
        RouteParamKindAst::SafeInt => ("int", "number"),
        RouteParamKindAst::Bool => ("bool", "bool"),
        RouteParamKindAst::Enum(name) => (name.as_str(), "string"),
    };
    let name = format!("{}{prop}", if param.is_query { "" } else { ":" });
    let held = match ty {
        Ty::Option(held) => &**held,
        _ => ty,
    };
    // The parameter type whose value the prop's own type is made of.
    let wanted = match held {
        _ if is_number(held) && !numeric(param.kind) => Some("uint"),
        Ty::Bool if *param.kind != RouteParamKindAst::Bool => Some("bool"),
        _ => None,
    };
    let keeps = wanted.is_some() || receives(param.kind, held);
    let fix = match (wanted, ty) {
        (Some(wanted), Ty::Option(_)) => {
            format!("write `{name}: {wanted}`, and declare `{prop}: {held}`")
        }
        (Some(wanted), Ty::Id(entity, _)) => {
            format!("write `{name}: {wanted}`, or declare `{prop}: Id<{entity}>`")
        }
        (Some(wanted), _) => format!("write `{name}: {wanted}`, or declare `{prop}: {value}`"),
        (None, _) if keeps => format!("declare `{prop}: {held}`"),
        (None, _) => format!("declare `{prop}: {value}`"),
    };
    let why = match (ty, param.kind) {
        (Ty::Option(_), _) => "a route always passes a value; ",
        (_, RouteParamKindAst::Enum(_)) if wanted.is_none() => {
            "a route passes an enum parameter as text; "
        }
        _ => "",
    };
    format!(
        "`{}` takes `{prop}: {ty}`, but `{name}` on route `{}` is a `{kind}`: {why}{fix}",
        row.component.as_deref().unwrap_or_default(),
        row.name
    )
}
