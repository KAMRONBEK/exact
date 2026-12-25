//! `symbol:` literals an image reads through data (a record's field, a list, a `fn`, a
//! component's argument). The image's source is computed, so [`super::check`] and
//! [`super::roles`] cannot read it. Every host resolves an alias there as a literal source
//! does, so the plan keeps the text as written.

use super::{aliases, constant, unknown, Seen};
use crate::cx::LowerCx;
use crate::theme::scan::stmts;
use crate::LowerError;
use contract_syntax::{BinOp, Component, Expr, File, Node, Span};

/// The warnings of a literal source, and `lower-symbol-unknown`, for each complete `symbol:`
/// literal in the components the app uses and in the `fn`s they call.
pub(crate) fn in_data(
    cx: &LowerCx,
    file: &File,
    platform: &mut Vec<LowerError>,
    seen: &mut Seen,
    out: &mut Vec<LowerError>,
) {
    let mut lint = |text: String, span: Span| {
        let Some(name) = text.strip_prefix("symbol:") else {
            return;
        };
        if seen.contains(&(span, text.clone())) {
            return;
        }
        // An app refused before lowering has not read the icon tokens, whose names have a dot.
        if complete(name) && (cx.icons_read || !name.contains('.')) {
            if let Some(advice) = unknown(cx, name) {
                out.push(LowerError {
                    id: "lower-symbol-unknown",
                    message: format!(
                        "symbol `{name}` is not a role, so an image that takes it is blank; {advice}"
                    ),
                    span,
                });
            }
        }
        out.extend(aliases(cx, &Expr::Str(text, span), platform, seen));
    };
    let mut called = Vec::new();
    let mut visit = |e: &Expr| {
        called.extend(calls(e));
        literals(e, &mut lint);
    };
    let (mut used, _) = crate::components_frames::reachable_component_uses(file);
    let screens = file.routes.iter().flat_map(|r| r.components());
    let root = file.components.first().map(|c| c.name.as_str());
    for name in screens.map(|(name, _)| name).chain(root) {
        used.entry(name).or_default();
    }
    for component in &file.components {
        if used.contains_key(component.name.as_str()) {
            exprs(component, &mut visit);
        }
    }
    let mut fns: Vec<_> = file.fns.iter().collect();
    while let Some(name) = called.pop() {
        if let Some(i) = fns.iter().position(|f| f.name == name) {
            let body = &fns.swap_remove(i).body;
            called.extend(calls(body));
            literals(body, &mut lint);
        }
    }
}

/// The names `e` calls.
fn calls(e: &Expr) -> impl Iterator<Item = String> + '_ {
    e.walk().filter_map(|e| match e {
        Expr::Call(name, ..) => Some(name.clone()),
        _ => None,
    })
}

/// The expressions of `component` whose values can reach an image.
fn exprs(component: &Component, visit: &mut dyn FnMut(&Expr)) {
    for b in component
        .states
        .iter()
        .chain(&component.derives)
        .chain(component.provider_bindings())
    {
        visit(&b.expr);
    }
    for r in &component.resources {
        r.args.iter().for_each(&mut *visit);
        if let Some(p) = &r.placeholder {
            p.args.iter().for_each(&mut *visit);
        }
    }
    for a in &component.actions {
        stmts(&a.body, &mut |e| visit(e));
    }
    for node in Node::walk(&component.view) {
        match node {
            Node::Element {
                tag,
                positional,
                attrs,
                ..
            } => {
                let words = positional.iter().map(|e| (tag == "image", e));
                let attrs = attrs.iter().map(|a| (a.name == "tipImage", &a.value));
                for (source, e) in words.chain(attrs) {
                    if source {
                        visit(e);
                    } else {
                        unshown(e, visit);
                    }
                }
            }
            _ => node.exprs().for_each(&mut *visit),
        }
    }
}

/// `e` without the words it shows, such as `text "symbol:mic"`, which name no symbol.
fn unshown(e: &Expr, visit: &mut dyn FnMut(&Expr)) {
    match e {
        Expr::Str(..) | Expr::Template(..) => {}
        Expr::Ternary(cond, a, b, _) => {
            visit(cond);
            unshown(a, visit);
            unshown(b, visit);
        }
        _ => visit(e),
    }
}

/// Every string of literal text in `e`, except one that is compared with or joined to other
/// text, which may not be a source.
fn literals(e: &Expr, visit: &mut impl FnMut(String, Span)) {
    match e {
        Expr::Str(s, span) => return visit(s.clone(), *span),
        Expr::Template(parts, span) => {
            if let Some(text) = constant(parts) {
                return visit(text, *span);
            }
        }
        _ => {}
    }
    let part = match e {
        Expr::Template(..) | Expr::Binary(BinOp::Add | BinOp::Eq | BinOp::Ne, ..) => true,
        Expr::Call(name, ..) => matches!(
            name.as_str(),
            "includes" | "indexOf" | "startsWith" | "endsWith" | "split" | "replaceAll" | "concat"
        ),
        _ => false,
    };
    for operand in e.operands() {
        if !(part && matches!(operand, Expr::Str(..) | Expr::Template(..))) {
            literals(operand, visit);
        }
    }
}

/// Whether `name` reads as a whole name. Text such as `heart-` is the start of one that an
/// expression completes.
fn complete(name: &str) -> bool {
    name.ends_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}
