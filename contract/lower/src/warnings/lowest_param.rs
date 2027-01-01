//! `lower-lowest-param`: `params(nav, "id").at(0)` read as the current screen's value. The list
//! starts with the lowest screen, so it is another route's value where two routes share the name.
//!
//! A route whose path continues the other's repeats its parameters, with the same values, so that
//! pair is quiet.

use super::first_page::exprs;
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Expr, RouteDecl};
use contract_types::Checked;

pub(super) fn check(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let Some(routes) = &checked.file.routes else {
        return;
    };
    let sharing = |name: &str| {
        let binds =
            |row: &&RouteDecl| (row.pattern.split('/')).any(|s| s.strip_prefix(':') == Some(name));
        let rows: Vec<_> = routes.rows.iter().filter(binds).collect();
        let apart = |a: &RouteDecl, b: &RouteDecl| !b.pattern.starts_with(&a.pattern);
        let mut pairs = (rows.iter()).flat_map(|a| rows.iter().map(move |b| (*a, *b)));
        pairs.find(|(a, b)| apart(a, b) && apart(b, a))
    };
    exprs(&checked.expanded.root, repeats, &mut |e| {
        for e in e.walk() {
            let Some((name, span)) = lowest(e) else {
                continue;
            };
            let Some((a, b)) = sharing(name) else {
                continue;
            };
            if out
                .iter()
                .any(|w| w.id == "lower-lowest-param" && w.span == span)
            {
                continue;
            }
            let (nav, a, b) = (&routes.slot, &a.name, &b.name);
            out.push(LowerError {
                id: "lower-lowest-param",
                message: format!(
                    "this is the `{name}` of the lowest screen that has one, not of the current screen. The routes `{a}` and `{b}` both have the parameter `{name}`, so with one open over the other this is the lower one's. For the current screen, read `top({nav}).params.{name}`. If you want the lower one's, give the two parameters different names"
                ),
                span,
            });
        }
    });
}

/// The parameter whose first value in the stack `e` takes.
fn lowest(e: &Expr) -> Option<(&str, contract_syntax::Span)> {
    let Expr::Call(of, args, span) = e else {
        return None;
    };
    let takes = match &**of {
        "first" => true,
        "at" => args.get(1).and_then(Expr::numeric_literal) == Some(0.0),
        _ => false,
    };
    match args.first() {
        Some(Expr::Call(list, of, _)) if takes && list == "params" => match of.get(1) {
            Some(Expr::Str(name, _)) => Some((name, *span)),
            _ => None,
        },
        _ => None,
    }
}
