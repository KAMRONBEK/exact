//! Portability of layout transitions on virtualized rows.

use super::width;
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, StyleDecl};

pub(super) fn check(
    nodes: &[Node],
    styles: &[StyleDecl],
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    for node in repeats.walk(nodes) {
        match node {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } if crate::collection::is_virtual_list(tag, attrs) => {
                children.iter().for_each(|row| warn(row, styles, out));
            }
            _ => {}
        }
    }
}

/// `node` stands between the list and the outermost element of its rows, or is that element.
fn warn(node: &Node, styles: &[StyleDecl], out: &mut Vec<LowerError>) {
    let Node::Element { attrs, .. } = node else {
        return node.children().for_each(|n| warn(n, styles, out));
    };
    let rows = width::rows(attrs, styles).unwrap_or_default();
    let Some(Attr { value, span, .. }) = width::last(&rows, "-exact-layout-transition") else {
        return;
    };
    if matches!(value, Expr::None(_)) || matches!(value, Expr::Str(v, _) if v.trim() == "none") {
        return;
    }
    out.push(LowerError {
        id: "lower-row-motion",
        message: "in a `list virtualized=true`, iOS and macOS slide keyed rows of one loop that stay mounted and change order. On the web and Android the rows move immediately. For a short list that slides on all four platforms, put the `for` in a `column` inside a `scroll`".into(),
        span: *span,
    });
}
