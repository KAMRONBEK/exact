//! `lower-row-inset`: a list row that a native app sets in from both edges, though the row is drawn
//! for the full width.
//!
//! A native list of cells ([`crate::cells`]) pads a row whose outermost element writes no horizontal
//! padding, as the system's list rows are. The web adds none. Most rows want it. This names a row
//! whose only child is a box that fills it and writes its own padding or paints a card, where the
//! inset adds to the author's.

use super::{calls::Calls, plain_field::paints, width};
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};

/// The attributes that write the padding at the left, and at the right.
const SIDES: [[&str; 4]; 2] = [
    [
        "padding",
        "padding-inline",
        "padding-left",
        "padding-inline-start",
    ],
    [
        "padding",
        "padding-inline",
        "padding-right",
        "padding-inline-end",
    ],
];

pub(super) fn check(
    nodes: &[Node],
    styles: &[StyleDecl],
    calls: &Calls<'_>,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    for node in repeats.walk(nodes) {
        if let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = node
        {
            // A class that the check cannot read may make the list a strip or a grid.
            let cells = tag == "list"
                && width::rows(attrs, styles).is_some_and(|rows| {
                    let rows: Vec<_> = rows.into_iter().cloned().collect();
                    crate::cells::rows(tag, &rows, children, false)
                });
            if cells {
                let mut within = Vec::new();
                (children.iter()).for_each(|row| warn(row, styles, calls, &mut within, out));
            }
        }
    }
}

/// `node` stands between the list and the outermost element of its rows, or is that element.
/// `within` names the components whose bodies it is in.
fn warn<'a>(
    node: &'a Node,
    styles: &'a [StyleDecl],
    calls: &Calls<'a>,
    within: &mut Vec<&'a str>,
    out: &mut Vec<LowerError>,
) {
    let Node::Element {
        tag,
        attrs,
        children,
        span,
        ..
    } = node
    else {
        // The children of a call stand inside the body's box.
        if !matches!(node, Node::Use { .. }) {
            return (node.children()).for_each(|n| warn(n, styles, calls, within, out));
        }
        if let Some((component, _)) = calls.read(node) {
            if !within.contains(&component.name.as_str()) {
                within.push(&component.name);
                (component.view.iter()).for_each(|n| warn(n, styles, calls, within, out));
                within.pop();
            }
        }
        return;
    };
    // A row that swipes is a `scroll`, whose content takes the inset. A field takes none.
    if tag == "scroll" || crate::fields::field(tag, attrs) {
        return;
    }
    // A class that the check cannot read may write the padding.
    let Some(rows) = width::rows(attrs, styles) else {
        return;
    };
    let [Node::Element { attrs: inner, .. }] = children.as_slice() else {
        return;
    };
    let mut inner = width::rows(inner, styles).unwrap_or_default();
    // These take back the borders written before them.
    let borderless = |a: &&Attr| match (a.name.as_str(), &a.value) {
        ("border-style", Expr::Str(style, _)) => matches!(style.as_str(), "none" | "hidden"),
        ("border-width", Expr::Number(width, _)) => *width == 0.0,
        _ => false,
    };
    if let Some(at) = inner.iter().rposition(borderless) {
        let before = inner.drain(..at).collect::<Vec<_>>();
        let kept = (before.into_iter()).filter(|a| !a.name.starts_with("border"));
        inner = kept.chain(inner).collect();
    }
    // The inset makes a box of a width of its own no narrower.
    let fills = width::last(&inner, "width")
        .is_none_or(|a| matches!(&a.value, Expr::Str(width, _) if width.ends_with('%')));
    let painted = |a: &&Attr| {
        paints(a) && width::last(&inner, &a.name).is_some_and(|last| std::ptr::eq(last, *a))
    };
    let painted = inner.iter().any(painted);
    let insets = width::may_inset(&inner);
    let doubled = |side: usize| {
        let written = rows.iter().any(|a| SIDES[side].contains(&a.name.as_str()));
        !written && (painted || insets[side])
    };
    if fills && (doubled(0) || doubled(1)) {
        out.push(warning(*span));
    }
}

fn warning(span: Span) -> LowerError {
    LowerError {
        id: "lower-row-inset",
        message: "a native app sets this row of a `list` in by 16 points at each side where the row's outermost element has no padding, and the web does not. Write the padding on this element, where `padding=0` makes the row as wide as the list, or write `listStyle=\"none\"` on the list".into(),
        span,
    }
}
