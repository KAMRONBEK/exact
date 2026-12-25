//! Exact keeps a grouped row's direct title and value side by side. On iOS
//! these are labels in an Exact row. UIKit does not mount a value cell.
//! A column beside a value, a swiped pair or a title with several values
//! gets a wrapping box. The title grows from its words' width and the
//! value moves below it when the two no longer fit. The iOS accessibility
//! gap forces that break. The Mac keeps the parts side by side.
//! The title's sizing and margins move to the box so a leading symbol and
//! trailing accessory stay centred. A trailing labelled button reserves
//! space for the title before wrapping. A symbol button stays an accessory.

use super::{attr, m, n, s, Count};
use contract_syntax::{Attr, Expr, Node, Span};

/// The width a text keeps beside its row's trailing button: about ten
/// words' letters at the default size, beside a button's label on a phone
/// through the largest standard size, and past the row's width at the
/// accessibility sizes, which put the button under the text.
const BUTTON_TITLE_BASIS: &str = "9rem";

/// A `button` that holds a `text`: a labelled action, not a symbol alone.
fn worded_button(node: &Node) -> bool {
    matches!(node, Node::Element { tag, children, .. } if tag == "button"
        && children.iter().any(|c| matches!(c, Node::Element { tag, .. } if tag == "text")))
}

/// `parts` with the title and the value after it boxed, where `counts`
/// (each part's texts before and after it) say the title is a `column`, or
/// a `text` in a swipe's row (`swiped`), and the value the shown `text`
/// straight after it.
pub(super) fn boxed(
    children: &[Node],
    mut parts: Vec<Node>,
    counts: &[(Count, Count)],
    swiped: bool,
    lines: bool,
    grow: Expr,
    span: Span,
) -> Vec<Node> {
    let counted = |k: usize, before: usize| matches!(&counts[k], (Count::Known(b), Count::Known(a)) if *b == before && *a == before + 1);
    let tag = |k: usize| match &children[k] {
        Node::Element { tag, .. } => Some(tag.as_str()),
        _ => None,
    };
    let Some(title) = (0..children.len()).find(|&k| counted(k, 0)) else {
        return parts;
    };
    let value = title + 1;
    let button = value + 1 == children.len() && worded_button(&children[value]);
    // The shown texts straight after the value: a lap's time and its total.
    let mut end = value;
    while end + 1 < children.len()
        && tag(end + 1) == Some("text")
        && counted(end + 1, end + 1 - title)
    {
        end += 1;
    }
    // A value shown only sometimes: an `if` holding one text and no `else`, such as a
    // progress bar's "Goal met" value.
    let sometimes = |k: usize| {
        matches!(&children[k], Node::When { then, otherwise, .. } if otherwise.is_empty()
            && matches!(then.as_slice(), [Node::Element { tag, .. }] if tag == "text"))
            && matches!(&counts[k].0, Count::Known(1))
    };
    if value >= children.len()
        || !(tag(title) == Some("column")
            || (swiped || button || end > value) && tag(title) == Some("text"))
        || !(button || tag(value) == Some("text") && counted(value, 1) || sometimes(value))
    {
        return parts;
    }
    let mut held: Vec<Node> = parts.drain(title..=end).collect();
    let sizing = |a: &Attr| {
        matches!(
            a.name.as_str(),
            "flex"
                | "flex-grow"
                | "flex-shrink"
                | "flex-basis"
                | "min-width"
                | "margin-top"
                | "margin-bottom"
        )
    };
    let mut moved = Vec::new();
    let mut instance = 0;
    if let Node::Element {
        attrs,
        instance: at,
        ..
    } = &mut held[0]
    {
        instance = *at;
        moved = attrs.iter().filter(|a| sizing(a)).cloned().collect();
        attrs.retain(|a| !sizing(a));
        attrs.splice(
            0..0,
            [
                attr("flex-grow", Expr::Number(1.0, span), span),
                n("flex-shrink", 1.0, span),
                n("min-width", 0.0, span),
            ],
        );
        if button {
            attrs.insert(0, s("flex-basis", BUTTON_TITLE_BASIS, span));
        }
    }
    let mut attrs = vec![
        s("display", "flex", span),
        s("flex-direction", "row", span),
        m("flex-wrap", "value-wrap", span),
        s("align-items", "center", span),
        m("column-gap", "value-gap", span),
        m("row-gap", "stack-gap", span),
        attr("flex-grow", grow, span),
        n("flex-shrink", 1.0, span),
        n("min-width", 0.0, span),
    ];
    if lines && !moved.iter().any(|a| a.name.starts_with("margin")) {
        attrs.extend([
            m("margin-top", "lines-padding-block", span),
            m("margin-bottom", "lines-padding-block", span),
        ]);
    }
    attrs.extend(moved);
    parts.insert(
        title,
        Node::Element {
            tag: "row".into(),
            positional: Vec::new(),
            attrs,
            children: held,
            span,
            instance,
        },
    );
    parts
}

/// Whether the author wrote how wide `node` is in its row.
pub(super) fn sized(node: &Node) -> bool {
    matches!(node, Node::Element { attrs, .. } if attrs.iter().any(|a| matches!(a.name.as_str(), "flex" | "flex-grow" | "flex-basis" | "width" | "min-width")))
}

/// Whether the author wrote that `node` grows in its row: a `flex` or
/// `flex-grow` other than none or zero, or one computed.
pub(super) fn grows(node: &Node) -> bool {
    matches!(node, Node::Element { attrs, .. } if attrs.iter().any(|a| match (a.name.as_str(), &a.value) {
        ("flex" | "flex-grow", Expr::Number(v, _)) => *v > 0.0,
        ("flex" | "flex-grow", Expr::Str(v, _)) => !(v.trim() == "none" || v.trim_start().starts_with('0')),
        ("flex" | "flex-grow", _) => true,
        _ => false,
    }))
}
