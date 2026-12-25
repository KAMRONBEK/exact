//! A page that its guard refuses can stay in the router. These conditions keep it from drawing.

use super::{collect_expr_idents, is_outlet_entry};
use crate::ast::{BinOp, Expr, File, Node, RouteDecl, RouteGuardDecl, RoutesDecl, UnOp};
use std::collections::BTreeSet;

/// The names that a root expression reads, also through derives.
pub(super) fn names_read(file: &File, expr: &Expr) -> BTreeSet<String> {
    let derives = file
        .components
        .first()
        .map_or(&[][..], |root| &root.derives);
    let mut names = BTreeSet::new();
    let mut work = vec![expr];
    while let Some(expr) = work.pop() {
        let mut idents = BTreeSet::new();
        collect_expr_idents(expr, &mut BTreeSet::new(), &mut idents);
        for ident in idents {
            work.extend(
                derives
                    .iter()
                    .filter(|d| d.name == ident && !names.contains(&ident))
                    .map(|d| &d.expr),
            );
            names.insert(ident);
        }
    }
    names
}

/// The guard of a page and those of the routes around it.
pub(super) fn guards_around<'a>(
    routes: &'a RoutesDecl,
    row: &'a RouteDecl,
) -> impl Iterator<Item = &'a RouteGuardDecl> {
    let around = |r: &&'a RouteDecl| r.parent.map(|p| &routes.rows[p]);
    std::iter::successors(Some(row), around).filter_map(|r| r.guard.as_ref())
}

/// Puts the visit called `visit` where `expr` reads the open one.
fn ask_visit(expr: &mut Expr, router: &str, visit: &str) {
    match expr {
        Expr::Call(name, args, span)
            if name == "top"
                && matches!(args.as_slice(), [Expr::Ident(arg, _)] if arg == router) =>
        {
            *expr = Expr::Ident(visit.into(), *span);
        }
        _ => expr
            .operands_mut()
            .for_each(|part| ask_visit(part, router, visit)),
    }
}

/// Whether evaluating `expr` always gives a value. A guard whose condition fails refuses its page, but
/// the same condition would fail the view.
fn always_answers(expr: &Expr) -> bool {
    let known = match expr {
        Expr::Binary(op, ..) => !matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
        ),
        Expr::Unary(op, ..) => *op == UnOp::Not,
        Expr::Ident(..) | Expr::Member(..) | Expr::Ternary(..) => true,
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_) => true,
        _ => false,
    };
    known && expr.operands().all(always_answers)
}

/// Whether the view can ask a guard's condition and get the guard's answer. A name that the view binds
/// can stand for something else at the `outlet`, and so can a parameter of an action that reads the
/// page's answers. The app's own `top` does not give a visit.
fn view_can_ask(file: &File, router: &str, condition: &Expr) -> bool {
    let Some((root, pages)) = file.components.split_first() else {
        return false;
    };
    let names = names_read(file, condition);
    let mut params = pages
        .iter()
        .flat_map(|c| &c.actions)
        .flat_map(|a| &a.params);
    let binds = |node: &Node| {
        let mut lists = node.scoped_child_lists();
        lists.any(|(_, bound)| bound.iter().any(|name| names.contains(name)))
    };
    let mut derives = root.derives.iter().filter(|d| names.contains(&d.name));
    !names.contains(router)
        && always_answers(condition)
        && derives.all(|d| always_answers(&d.expr))
        && !Node::walk(&root.view).any(binds)
        && !params.any(|p| names.contains(&p.name))
        && !file.fns.iter().any(|f| f.name == "top")
}

/// The condition for drawing a visit of `row` and making its requests: the visit is open, or the page's
/// guards allow it. A refused page can stay in the router under the open one or in a closed tab. A guard
/// that the view cannot ask, such as one that reads more of the router than the visit, is left out.
pub(super) fn not_refused(
    file: &File,
    routes: &RoutesDecl,
    row: &RouteDecl,
    visit: &str,
) -> Option<Expr> {
    // An error in the condition names the line of a guard.
    let span = guards_around(routes, row).next()?.span;
    let both = |op, a, b| Expr::Binary(op, Box::new(a), Box::new(b), span);
    let allows = guards_around(routes, row).filter_map(|guard| {
        let mut allows = guard.condition.clone();
        ask_visit(&mut allows, &routes.slot, visit);
        view_can_ask(file, &routes.slot, &allows).then_some(allows)
    });
    let allows = allows.reduce(|a, b| both(BinOp::And, a, b))?;
    let id = |visit| Expr::Member(Box::new(visit), "id".into(), span);
    let slot = Expr::Ident(routes.slot.clone(), span);
    let top = id(Expr::Call("top".into(), vec![slot], span));
    let open = both(BinOp::Eq, id(Expr::Ident(visit.into(), span)), top);
    Some(both(BinOp::Or, open, allows))
}

/// Whether `nodes`, the body of a page's arm, is the branch that asks [`not_refused`].
pub fn asks_guards(nodes: &[Node]) -> bool {
    let [Node::When {
        cond: Expr::Binary(BinOp::Or, open, ..),
        ..
    }] = nodes
    else {
        return false;
    };
    let Expr::Binary(BinOp::Eq, id, ..) = &**open else {
        return false;
    };
    matches!(&**id, Expr::Member(entry, field, _)
        if field == "id" && matches!(&**entry, Expr::Ident(name, _) if is_outlet_entry(name)))
}
