//! Who reads all the visits that the router retains.

use super::first_page::exprs;
use crate::repeats::Repeats;
use contract_syntax::{Expr, File};

/// Whether the app's own code takes every retained visit. It does when it reads `stack(nav)`
/// or a tab's `stack` for more than its length, one visit or a slice with a limit. An
/// `outlet` is not the app's own code.
pub fn walks_visits(file: &File) -> bool {
    let mut found = false;
    let mut visit = |e: &Expr| found |= takes_all(e);
    for component in &file.components {
        exprs(component, &Repeats::default(), &mut visit);
    }
    file.fns.iter().for_each(|f| visit(&f.body));
    if let Some(routes) = &file.routes {
        let fields = routes.rows.iter().flat_map(|row| &row.fields);
        fields.chain(&routes.fields).for_each(|f| visit(&f.value));
        let guards = routes.rows.iter().filter_map(|row| row.guard.as_ref());
        guards.for_each(|guard| visit(&guard.condition));
    }
    found
}

fn takes_all(e: &Expr) -> bool {
    let limited = match e {
        Expr::Call(of, args, _) if args.first().is_some_and(is_visits) => match &**of {
            "length" | "at" | "first" | "last" => true,
            "slice" => {
                let number = |i| args.get(i).and_then(Expr::numeric_literal);
                number(1).is_some_and(|start| start < 0.0)
                    || number(2).is_some_and(|end| end >= 0.0)
            }
            _ => false,
        },
        Expr::Member(of, field, _) => field == "length" && is_visits(of),
        _ => false,
    };
    // What follows the visits, such as the position in `at`, can take them all itself.
    e.operands().skip(limited.into()).any(takes_all) || (!limited && is_visits(e))
}

fn is_visits(e: &Expr) -> bool {
    match e {
        Expr::Call(name, _, _) => name == "stack",
        Expr::Member(_, field, _) => field == "stack",
        _ => false,
    }
}
