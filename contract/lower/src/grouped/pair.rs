//! A `dl` with one `dt` and one `dd` in a grouped list is a cell's title and value. The web
//! keeps the elements. A scene has no use for their tags, so it gets plain boxes and one stop
//! for a screen reader.

use super::cell::{own_layout, text_lines, texts};
use super::value::{box_rows, cut, leave_room, takes_rest, written};
use super::{count, hidden, n, s, ClassRows, SECONDARY};
use contract_syntax::{Attr, Expr, Node, Span};

/// Marks the box around a laid out pair.
pub(super) const PAIR: &str = "ua:grouped-pair";

/// Whether `node` is a laid out pair.
pub(super) fn marked(node: &Node) -> bool {
    matches!(node, Node::Element { attrs, .. } if attrs.iter().any(|a| a.name == PAIR))
}

/// Whether `node` is a `dl` of one text and its value, without a layout of its own.
fn is_pair(node: &Node, class: ClassRows<'_>) -> bool {
    let Node::Element {
        tag,
        attrs,
        children,
        ..
    } = node
    else {
        return false;
    };
    let shows = |node: &Node, name: &str, least: usize| {
        matches!(node, Node::Element { tag, children, .. }
            if tag == name && !hidden(node)
                && text_lines(children).is_some_and(|(low, high)| low >= least && high == 1))
    };
    tag == "dl"
        && !hidden(node)
        && matches!(children.as_slice(), [title, value] if shows(title, "dt", 1) && shows(value, "dd", 0))
        && own_layout(&class.written(attrs)).is_none()
}

/// Where a `link` or `row` holds its pair, with nothing but a leading symbol and a trailing
/// accessory beside it.
fn place(row: &Node, class: ClassRows<'_>) -> Option<usize> {
    let Node::Element {
        tag,
        attrs,
        children,
        ..
    } = row
    else {
        return None;
    };
    let alone = matches!(tag.as_str(), "link" | "row")
        && matches!(texts(class.cx, children).as_slice(), [only] if is_pair(only, class))
        && own_layout(&class.written(attrs)).is_none();
    alone
        .then(|| children.iter().position(|c| is_pair(c, class)))
        .flatten()
}

/// Whether a row ends in its pair, so that it has no accessory of its author's.
pub(super) fn ends(row: &Node, class: ClassRows<'_>) -> bool {
    let Node::Element { children, .. } = row else {
        return false;
    };
    place(row, class).is_some_and(|at| children[at + 1..].iter().all(|c| hidden(c) || count::is(c)))
}

/// `row` with its pair laid out as a value cell, if it has one.
pub(super) fn laid_out(row: &Node, class: ClassRows<'_>) -> Option<Node> {
    let whole = is_pair(row, class);
    let at = if whole { 0 } else { place(row, class)? };
    let native = class.cx.is_some_and(|cx| cx.native_scene);
    let mut row = row.clone();
    let Node::Element {
        tag,
        attrs,
        children,
        span,
        instance,
        ..
    } = &mut row
    else {
        return None;
    };
    let linked = tag == "link";
    let align = class
        .written(attrs)
        .into_iter()
        .rfind(|a| a.name == "align-items");
    if whole {
        // HTML lets a `div` stand around a group in a `dl`.
        let boxed = Node::Element {
            tag: "row".into(),
            positional: Vec::new(),
            attrs: align.iter().cloned().collect(),
            children: std::mem::take(children),
            span: *span,
            instance: *instance,
        };
        children.push(boxed);
        described(tag, attrs, native, *span);
    }
    let Node::Element {
        tag: box_tag,
        attrs: box_attrs,
        children: parts,
        span: box_span,
        ..
    } = &mut children[at]
    else {
        return None;
    };
    if !whole {
        described(box_tag, box_attrs, native, *box_span);
        let own = class.written(box_attrs);
        if !own.iter().any(|a| a.name == "align-items") {
            box_attrs.extend(align);
        }
    }
    let mut sheet = box_rows(Expr::Number(1.0, *box_span), *box_span, true, class);
    sheet.push(Attr {
        name: PAIR.into(),
        value: Expr::Bool(true, *box_span),
        span: *box_span,
        written: crate::IMPLIED,
    });
    box_attrs.splice(0..0, sheet);
    let value = parts[1].child_lists().flatten();
    let keeps = cut(&value.flat_map(|c| written(c, class)).collect::<Vec<_>>());
    let yields = takes_rest(&parts[1], class) && !takes_rest(&parts[0], class);
    if yields {
        leave_room(&mut parts[1], class, *box_span);
    }
    for (part, title) in parts.iter_mut().zip([true, false]) {
        column(part, title, yields, keeps, native);
    }
    if native && !linked {
        if whole {
            crate::a11y_merge::one_stop(attrs, children, *span);
        } else {
            crate::a11y_merge::one_stop(box_attrs, parts, *box_span);
        }
    }
    Some(row)
}

/// The `dl`'s own tag and margins. A browser gives it a margin above and below.
fn described(tag: &mut String, attrs: &mut Vec<Attr>, native: bool, span: Span) {
    if native {
        *tag = "row".into();
    } else {
        attrs.splice(
            0..0,
            ["margin-top", "margin-bottom"].map(|name| n(name, 0.0, span)),
        );
    }
}

/// The `dt` or the `dd`. The title grows to push the value to the far edge, unless it `yields` the
/// line to a value that grows. Beside a value that its author cuts to a line it does not shrink,
/// since a fraction of a point breaks a word.
fn column(part: &mut Node, title: bool, yields: bool, keeps: bool, native: bool) {
    let Node::Element {
        tag, attrs, span, ..
    } = part
    else {
        return;
    };
    let span = *span;
    let mut sheet = vec![n("min-width", 0.0, span)];
    if title {
        sheet.push(n("flex-grow", if yields { 0.0 } else { 1.0 }, span));
        if keeps {
            sheet.push(n("flex-shrink", 0.0, span));
            sheet.push(s("max-width", "100%", span));
        }
    } else {
        sheet.push(s("color", SECONDARY, span));
        if !native {
            sheet.push(n("margin-inline-start", 0.0, span));
        }
    }
    if native {
        *tag = "view".into();
    }
    attrs.splice(0..0, sheet);
}
