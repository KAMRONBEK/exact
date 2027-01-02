//! A grouped row's title and value stand side by side, and the value moves
//! below the title when the two do not fit, as in UIKit's value cell. They
//! are labels in an Exact row. UIKit does not mount a cell of its own.
//! A box around the pair wraps. The title grows from its words' width. Beside
//! a value that grows it keeps that width, and the value takes the rest. The
//! iOS accessibility gap forces the break. The Mac never breaks.
//! The title's sizing and margins move to the box so a trailing accessory
//! stays centred. A trailing labelled button reserves
//! space for the title before wrapping. A symbol button stays an accessory.

use super::cell::text_lines;
use super::{attr, count, field_kind, hidden, m, n, s, ClassRows, Count, MARK};
use contract_syntax::{Attr, Expr, Node, Span};

/// The width a text keeps beside its row's trailing button: about ten
/// words' letters at the default size, beside a button's label on a phone
/// through the largest standard size, and past the row's width at the
/// accessibility sizes, which put the button under the text.
const BUTTON_TITLE_BASIS: &str = "9rem";

/// The least room beside the title for a value that takes the rest of the line:
/// about ten letters. With less, the value moves below the title.
const VALUE_BASIS: &str = "5rem";

/// A `button` that holds a `text`: a labelled action, not a symbol alone.
fn worded_button(node: &Node) -> bool {
    matches!(node, Node::Element { tag, children, .. } if tag == "button"
        && children.iter().any(|c| matches!(c, Node::Element { tag, .. } if tag == "text")))
}

/// `parts` with the title and the value after it boxed, where `counts`
/// (each part's texts before and after it) say the title is a `column` or a
/// text, and the value the text straight after it. An `if` can choose either
/// text. `align` is the `align-items` that the author gave the row. Two texts
/// that both grow or both have a `width`, and a title that does not grow, are
/// the author's layout.
#[allow(clippy::too_many_arguments)]
pub(super) fn boxed(
    children: &[Node],
    mut parts: Vec<Node>,
    counts: &[(Count, Count)],
    class: ClassRows<'_>,
    align: Option<Attr>,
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
    let shown = |from: usize| (from..children.len()).find(|&k| !hidden(&children[k]));
    let Some(value) = shown(title + 1) else {
        return parts;
    };
    let button = shown(value + 1).is_none() && worded_button(&children[value]);
    // The shown texts straight after the value: a lap's time and its total.
    let (mut end, mut before) = (value, 2);
    while let Some(next) = shown(end + 1) {
        if tag(next) != Some("text") || !counted(next, before) {
            break;
        }
        (end, before) = (next, before + 1);
    }
    let texts = |k: usize| text_lines(std::slice::from_ref(&children[k]));
    // The value can be there only sometimes, as a progress bar's "Goal met" is.
    let second = |k: usize| {
        !count::is(&children[k])
            && matches!(texts(k), Some((_, 1)))
            && matches!(&counts[k].0, Count::Known(1))
    };
    let text = texts(title) == Some((1, 1));
    let rows = written(&children[title], class);
    // Two texts before a field are its labels, and that row wraps as a whole.
    let labels = || children.iter().any(|c| field_kind(c).is_some());
    let columns = || {
        let values = written(&children[value], class);
        let both = |f: &dyn Fn(&Attr) -> bool| rows.iter().any(f) && values.iter().any(f);
        both(&|a| growth(a) == Some(true)) || both(&|a| a.name == "width")
    };
    // Such as the number of a row before its title.
    let still = rows.iter().rev().find_map(growth) == Some(false);
    if !(button || second(value))
        || !(tag(title) == Some("column")
            || text && (button || !still && (end > value || !labels() && !columns())))
    {
        return parts;
    }
    let mut held: Vec<Node> = parts.drain(title..=end).collect();
    let yields = !button
        && !rows.iter().any(|a| growth(a) == Some(true))
        && children[value..=end].iter().any(|v| takes_rest(v, class));
    if yields {
        for value in &mut held[1..] {
            leave_room(value, class, span);
        }
    }
    let basis = if button {
        Some(s("flex-basis", BUTTON_TITLE_BASIS, span))
    } else if text && !yields && cut(&rows) {
        // It gives way to the value, except at the accessibility sizes.
        Some(n("flex-basis", 0.0, span))
    } else {
        None
    };
    let moved = sized_by_box(&mut held[0], class, basis.as_ref(), yields, span);
    let instance = match &held[0] {
        Node::Element { instance, .. } => *instance,
        _ => 0,
    };
    let mut attrs = box_rows(grow, span, text && !button && end == value, class);
    if lines && !moved.iter().any(|a| a.name.starts_with("margin")) {
        attrs.extend([
            m("margin-top", "lines-padding-block", span),
            m("margin-bottom", "lines-padding-block", span),
        ]);
    }
    attrs.extend(align);
    attrs.extend(moved);
    parts.insert(
        title,
        Node::Element {
            tag: "row".into(),
            positional: Vec::new(),
            attrs,
            children: held.into(),
            span,
            instance,
        },
    );
    parts
}

fn uikit(class: ClassRows<'_>) -> bool {
    class
        .cx
        .is_some_and(|cx| cx.ios_target || cx.named_host.is_none() && !cx.web_target)
}

/// In a UIKit value cell the symbol belongs to the label. Only the
/// accessory stands beside both lines. A portable plan can run on UIKit.
pub(super) fn label(parts: &mut Vec<Node>, class: ClassRows<'_>, span: Span) {
    if !uikit(class) {
        return;
    }
    let mut shown = parts.iter().enumerate().filter(|(_, n)| !hidden(n));
    let Some((icon, first)) = shown.next() else {
        return;
    };
    if !super::actions::leading(class.cx, first) {
        return;
    }
    let Some((at, pair)) = shown.next() else {
        return;
    };
    let Node::Element {
        tag,
        children,
        span: here,
        ..
    } = pair
    else {
        return;
    };
    if !super::pair::marked(pair)
        && !(tag == "row" && *here == span && matches!(text_lines(children), Some((_, 2))))
    {
        return;
    }
    let symbol = parts.remove(icon);
    let Node::Element {
        children, instance, ..
    } = &mut parts[at - 1]
    else {
        unreachable!()
    };
    let title = children.remove(0);
    let mut attrs = vec![
        s("display", "flex", span),
        s("flex-direction", "row", span),
        s("align-items", "flex-start", span),
        m("gap", "row-gap", span),
        n("flex-grow", if yielding(&title) { 0. } else { 1. }, span),
        n("min-width", 0., span),
    ];
    // The wrapping box measures the whole label against the value.
    let mut title = super::title::starts_line(&title);
    if let Node::Element { attrs: rows, .. } = &mut title {
        rows.retain(|a| {
            if matches!(
                a.name.strip_prefix(MARK),
                Some("flex-basis" | "flex-shrink" | "max-width")
            ) {
                attrs.push(a.clone());
                false
            } else {
                true
            }
        });
    }
    children.insert(
        0,
        Node::Element {
            tag: "row".into(),
            positional: Vec::new(),
            attrs,
            children: vec![symbol, title].into(),
            span,
            instance: *instance,
        },
    );
    if let Some(value) = children.iter_mut().skip(1).find(|n| !hidden(n)) {
        *value = super::title::starts_line(value);
    }
}

/// The box around a title and its value.
pub(super) fn box_rows(grow: Expr, span: Span, pair: bool, class: ClassRows<'_>) -> Vec<Attr> {
    let mut rows = vec![
        s("display", "flex", span),
        s("flex-direction", "row", span),
        m("flex-wrap", "value-wrap", span),
        s("align-items", "center", span),
        m("column-gap", "value-gap", span),
        attr("flex-grow", grow, span),
        n("flex-shrink", 1.0, span),
        n("min-width", 0.0, span),
    ];
    if pair && uikit(class) {
        // UIListContentConfiguration.valueCell() leaves four points between
        // the labels' fitted heights. The body's baseline spacing differs
        // from the height of a single line at accessibility sizes.
        rows.push(s("line-height", "normal", span));
        rows.push(n("row-gap", 4., span));
    } else {
        rows.push(m("row-gap", "stack-gap", span));
    }
    rows
}

/// Whether an attribute says how wide its element is in its row.
fn width(a: &Attr) -> bool {
    matches!(
        a.name.as_str(),
        "flex" | "flex-grow" | "flex-basis" | "width" | "min-width"
    )
}

/// What the author wrote on `node`, or on the texts that an `if` chooses from.
pub(super) fn written(node: &Node, class: ClassRows<'_>) -> Vec<Attr> {
    match node {
        Node::Element { attrs, .. } => class.written(attrs),
        _ => node
            .child_lists()
            .flatten()
            .flat_map(|node| written(node, class))
            .collect(),
    }
}

/// Whether a text with these rows is cut where it is longer than its line or lines.
pub(super) fn cut(rows: &[Attr]) -> bool {
    let last = |name: &str| rows.iter().rfind(|a| a.name == name).map(|a| &a.value);
    matches!(last("white-space"), Some(Expr::Str(v, _)) if v == "nowrap" || v == "pre")
        || last("line-clamp").is_some_and(|v| {
            !matches!(v, Expr::None(_)) && !matches!(v, Expr::Str(v, _) if v == "none")
        })
}

/// Whether `value` takes the room that its title leaves, in each text that an
/// `if` chooses from. A computed growth can be zero, and the title must then
/// push the value to the far edge, so it does not count.
pub(super) fn takes_rest(value: &Node, class: ClassRows<'_>) -> bool {
    match value {
        Node::Element { attrs, .. } => {
            let rows = class.written(attrs);
            let last = rows.iter().rfind(|a| growth(a).is_some());
            last.is_some_and(|a| {
                growth(a) == Some(true) && matches!(a.value, Expr::Number(..) | Expr::Str(..))
            })
        }
        _ => {
            let mut shown = value
                .child_lists()
                .flatten()
                .filter(|n| !hidden(n))
                .peekable();
            shown.peek().is_some() && shown.all(|n| takes_rest(n, class))
        }
    }
}

/// Starts a value that grows from nothing, as `flex=1` does, at `VALUE_BASIS`.
/// From nothing it would stay beside any title that fits the line by itself.
pub(super) fn leave_room(value: &mut Node, class: ClassRows<'_>, span: Span) {
    let Node::Element { attrs, .. } = value else {
        for node in value.child_lists_mut().flatten() {
            leave_room(node, class, span);
        }
        return;
    };
    let rows = class.written(attrs);
    let from_nothing = rows.iter().rev().find_map(|a| match (&*a.name, &a.value) {
        ("flex", Expr::Number(v, _)) => Some(*v > 0.0),
        ("flex", Expr::Str(v, _)) => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            Some(
                growth(a) == Some(true)
                    && match parts[..] {
                        [one] => one.parse::<f64>().is_ok(),
                        [_, two] => two.parse::<f64>().is_ok(),
                        [.., basis] => matches!(basis, "0" | "0px" | "0%"),
                        [] => false,
                    },
            )
        }
        ("flex" | "flex-basis", _) => Some(false),
        _ => None,
    });
    if from_nothing == Some(true) {
        attrs.push(Attr {
            name: "flex-basis".into(),
            ..s("flex-basis", VALUE_BASIS, span)
        });
    }
}

/// Whether the sheet keeps this title, or the titles an `if` chooses from, at
/// its words' width.
fn yielding(title: &Node) -> bool {
    match title {
        Node::Element { attrs, .. } => attrs
            .iter()
            .rfind(|a| a.name.strip_prefix(MARK) == Some("flex-grow"))
            .is_some_and(|a| matches!(a.value, Expr::Number(0.0, _))),
        _ => title.child_lists().flatten().any(yielding),
    }
}

/// Lets the title grow and wrap in its box, and returns the sizes that the
/// author gave it, which the box takes. A text that an `if` chooses keeps its
/// margins. A title that `yields` the line to its value keeps its sizes.
fn sized_by_box(
    title: &mut Node,
    class: ClassRows<'_>,
    basis: Option<&Attr>,
    yields: bool,
    span: Span,
) -> Vec<Attr> {
    let plain = |name: &str| match name {
        _ if yields && !name.starts_with("margin") => None,
        "flex-grow" | "flex-shrink" => Some(n(name, 1.0, span)),
        "flex-basis" => Some(basis.cloned().unwrap_or_else(|| s(name, "auto", span))),
        "min-width" | "margin-top" | "margin-bottom" => Some(n(name, 0.0, span)),
        _ => None,
    };
    let sizing = |a: &Attr| !yields && a.name == "flex" || plain(&a.name).is_some();
    let Node::Element { attrs, .. } = title else {
        for node in title.child_lists_mut().flatten() {
            let mut moved = sized_by_box(node, class, basis, yields, span);
            moved.retain(|a| a.name.starts_with("margin"));
            if let Node::Element { attrs, .. } = node {
                attrs.extend(moved);
            }
        }
        return Vec::new();
    };
    let mut moved = class.classed(attrs);
    moved.retain(sizing);
    let names: Vec<&str> = moved.iter().map(|a| a.name.as_str()).collect();
    let all = ["flex-grow", "flex-shrink", "flex-basis", "min-width"];
    let sheet = all
        .iter()
        .filter(|name| **name != "flex-basis" || basis.is_some());
    let sheet: Vec<Attr> = sheet.filter_map(|name| plain(name)).collect();
    // A class outranks the sheet, so its sizes are written over.
    let over: Vec<Attr> = all
        .iter()
        .chain(&["margin-top", "margin-bottom"])
        .filter(|name| names.contains(*name) || names.contains(&"flex") && name.starts_with("flex"))
        .filter_map(|name| plain(name))
        .map(|a| Attr {
            name: a.name[MARK.len()..].to_owned(),
            ..a
        })
        .collect();
    moved.extend(attrs.iter().filter(|a| sizing(a)).cloned());
    attrs.retain(|a| !sizing(a));
    attrs.splice(0..0, sheet);
    if yields {
        attrs.push(n("flex-grow", 0.0, span));
    }
    attrs.extend(over);
    moved
}

/// Whether the author wrote how wide `node` is in its row.
pub(super) fn sized(node: &Node) -> bool {
    matches!(node, Node::Element { attrs, .. } if attrs.iter().any(width))
}

/// Whether the author wrote that `node` grows in its row: a `flex` or
/// `flex-grow` other than none or zero, or one computed.
pub(super) fn grows(node: &Node) -> bool {
    matches!(node, Node::Element { attrs, .. } if attrs.iter().any(|a| growth(a) == Some(true)))
}

/// Whether an attribute lets its element grow in its row; `None` for any other attribute.
fn growth(a: &Attr) -> Option<bool> {
    if !matches!(a.name.as_str(), "flex" | "flex-grow") {
        return None;
    }
    Some(match &a.value {
        Expr::Number(v, _) => *v > 0.0,
        Expr::Str(v, _) => !(v.trim() == "none" || v.trim_start().starts_with('0')),
        _ => true,
    })
}
