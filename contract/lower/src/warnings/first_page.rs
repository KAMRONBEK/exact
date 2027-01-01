//! `lower-first-page-only`: a declared source answers with a list and an optional `next`, the
//! token that asks for the rows after it. A resource that shows the list, takes no `pages` and
//! never reads `next` stops at the end of the first page, and nothing on the screen says so.
//! One warning names every such resource of the app.
//!
//! The compiler knows the length of a page only from the maximum in its type. A page of fewer
//! than [`LONG`] rows is quiet. Its limit is mostly the length that was wanted,
//! as for the five latest. An answer handed on whole, to a component, a function or a `match`,
//! is quiet too: what takes it may read `next`. So is a resource that asks with the `next` of
//! another, because the app loads the pages itself.

use super::launch::authored;
use crate::repeats::Repeats;
use crate::theme::scan::stmts;
use crate::LowerError;
use contract_syntax::{Component, Expr, Field, File, ResourceDecl, TypeExpr};
use contract_types::Checked;
use std::collections::BTreeSet;

/// The fewest rows of a page that stands for a long list.
const LONG: u32 = 50;

pub(super) fn check(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let (file, root) = (checked.file, &checked.expanded.root);
    let next = |e: &Expr| matches!(e, Expr::Member(_, field, _) if field == "next");
    let first =
        |r: &&ResourceDecl| r.pages.is_none() && !r.args.iter().flat_map(Expr::walk).any(next);
    let (mut said, mut names) = (BTreeSet::new(), Vec::new());
    let mut span = None;
    for of in root.resources.iter().filter(first) {
        let Some(rows) = paged(file, of) else {
            continue;
        };
        let (mut shown, mut on) = (false, false);
        exprs(root, repeats, &mut |e| {
            read(e, &of.name, &mut |field| match field {
                Some("next") | None => on = true,
                Some(field) => shown |= field == rows,
            })
        });
        if shown && !on && said.insert(of.span) {
            span.get_or_insert(of.span);
            names.push(authored(&of.name));
        }
    }
    let Some(span) = span else {
        return;
    };
    let (one, all) = (names[0], names.join("`, `"));
    out.push(LowerError {
        id: "lower-first-page-only",
        message: format!(
            "only the first page is loaded of `{all}`, and nothing reads `next` there. When there are more rows, they are not shown and nothing says so. In a list sorted from old to new, the newest rows are the missing ones. Load them with `pages`, or show that there are more when `{one}.next != none`. If an answer can hold only a few rows, give its list a maximum below {LONG}, as in `Row[10]`"
        ),
        span,
    });
}

/// The long list beside an optional `next` in the answer of a declared source.
fn paged<'a>(file: &'a File, of: &ResourceDecl) -> Option<&'a str> {
    let source = file.sources.iter().find(|s| s.name == of.source)?;
    let TypeExpr::Named(answer, _) = &source.shape else {
        return None;
    };
    let fields = &file.shapes.iter().find(|s| s.name == *answer)?.fields;
    let next = |f: &Field| f.name == "next" && matches!(f.ty, TypeExpr::Option(..));
    let list = |ty: &TypeExpr| match ty {
        TypeExpr::List(..) => true,
        TypeExpr::BoundedList(_, most, _) => most.get() >= LONG,
        _ => false,
    };
    let rows = fields.iter().find(|f| match &f.ty {
        TypeExpr::Option(ty, _) => list(ty),
        ty => list(ty),
    })?;
    fields.iter().any(next).then_some(&rows.name)
}

/// The fields of `name` that `e` reads, and `None` where it hands the whole answer on.
fn read(e: &Expr, name: &str, found: &mut impl FnMut(Option<&str>)) {
    let is = |e: &Expr| matches!(e, Expr::Ident(n, _) if n == name);
    match e {
        Expr::Member(of, field, _) if is(of) => found(Some(field)),
        Expr::Call(call, args, _)
            if matches!(&**call, "current" | "pending" | "failed" | "failure")
                && args.first().is_some_and(is) => {}
        e if is(e) => found(None),
        _ => e.operands().for_each(|e| read(e, name, found)),
    }
}

/// Every expression of a component. `repeats` are those of its view.
pub(crate) fn exprs<'a>(root: &'a Component, repeats: &Repeats, visit: &mut dyn FnMut(&'a Expr)) {
    root.bindings().for_each(|b| visit(&b.expr));
    for r in &root.resources {
        r.args.iter().chain(&r.gate).for_each(&mut *visit);
        if let Some(each) = &r.each {
            std::iter::once(&each.list)
                .chain(&each.key)
                .for_each(&mut *visit);
        }
        r.pages.iter().for_each(|pages| visit(&pages.next));
    }
    for s in &root.sequences {
        s.gate.iter().chain(&s.key).for_each(&mut *visit);
        visit(&s.tracks);
        s.options.iter().for_each(|(_, e, _)| visit(e));
    }
    for t in &root.tools {
        let answers = t.returns.iter().chain(&t.fails).chain(&t.available);
        answers.for_each(&mut *visit);
    }
    for t in &root.tasks {
        t.gate.iter().chain(&t.key).for_each(&mut *visit);
    }
    for a in &root.actions {
        stmts(&a.body, &mut |e| visit(e));
    }
    for node in repeats.walk(&root.view) {
        node.exprs().for_each(&mut *visit);
    }
}
