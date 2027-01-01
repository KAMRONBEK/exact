//! One part of a grouped row: its icon, title, value or accessory.

use super::{
    accessory, attr, cell, count, field_kind, grown_field, grows, hidden, m, mv, n, one_line, s,
    sized, stack_of_lines, stacks, switch, symbol, text_field, title_face, with, ClassRows, Field,
    LABEL, SECONDARY, TERTIARY,
};
use contract_syntax::{Attr, Expr, Node};

/// A row's part at `i` of `last + 1`: a leading icon, a trailing
/// accessory, the title and its value, a subtitle stack. An `if` is read
/// through, so a checkmark shown by a condition is styled as one.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) i: usize,
    pub(super) last: usize,
    /// Whether a `column` here is the row's text stack (`text_stack`).
    pub(super) stack: bool,
    pub(super) row_attrs: &'a [Attr],
    pub(super) class: ClassRows<'a>,
    /// Whether a stack of lines here takes the cell's margins (`stacks`).
    pub(super) lines: bool,
    /// The field beside the row's label, if it is such a row.
    pub(super) field: Option<Field>,
    /// Whether this part is the button that holds the row's title (D4).
    pub(super) titled: bool,
    /// Whether the row ends in a `Count` (`count`).
    pub(super) counted: bool,
    /// The row's ink over a colour: its destructive or disabled one.
    pub(super) tint: &'a dyn Fn(Expr) -> Expr,
    /// The title's `flex-grow`.
    pub(super) grow: &'a dyn Fn() -> Expr,
}

/// How many texts come before a part: known, or chosen by one `if`'s
/// condition (then, otherwise). Deeper choices count the fewer.
#[derive(Clone)]
pub(super) enum Count {
    Known(usize),
    Cond(Expr, usize, usize),
}

impl Count {
    pub(super) fn low(&self) -> usize {
        match self {
            Count::Known(n) => *n,
            Count::Cond(_, a, b) => *a.min(b),
        }
    }
}

/// Whether `node` has a width and no text.
fn artwork(node: &Node, class: ClassRows<'_>) -> bool {
    matches!(node, Node::Element { attrs, .. }
        if class.written(attrs).iter().any(|a| a.name == "width"))
        && !cell::worded(node)
}

pub(super) fn part(child: &Node, at: Place<'_>, texts: &mut Count) -> Node {
    let Place {
        i,
        last,
        stack,
        row_attrs,
        class,
        lines,
        field,
        titled,
        counted,
        tint,
        grow: title_grow,
    } = at;
    let host = class.cx.and_then(|cx| cx.shortcut_platform);
    if let Some(badge) = count::badge(child, host) {
        return badge;
    }
    if let Node::When {
        tag,
        cond,
        then,
        otherwise,
        span,
    } = child
    {
        let start = Count::Known(texts.low());
        *texts = start.clone();
        let then: Vec<Node> = then.iter().map(|c| part(c, at, texts)).collect();
        let after_then = std::mem::replace(texts, start);
        let otherwise: Vec<Node> = otherwise.iter().map(|c| part(c, at, texts)).collect();
        *texts = match (after_then, texts.clone()) {
            (Count::Known(a), Count::Known(b)) if a == b => Count::Known(a),
            (Count::Known(a), Count::Known(b)) => Count::Cond(cond.clone(), a, b),
            (a, b) => Count::Known(a.low().min(b.low())),
        };
        return Node::When {
            tag: *tag,
            cond: cond.clone(),
            then: then.into(),
            otherwise: otherwise.into(),
            span: *span,
        };
    }
    if let Node::Match {
        tag,
        subject,
        some,
        none,
        span,
    } = child
    {
        // A `match` has no condition to choose by: its arms count the
        // fewer, and a symbol in first place there is not a leading one.
        let at = Place {
            i: if i == 0 { usize::MAX } else { i },
            ..at
        };
        let start = Count::Known(texts.low());
        *texts = start.clone();
        let arm: Vec<Node> = some.1.iter().map(|c| part(c, at, texts)).collect();
        let after_some = std::mem::replace(texts, start);
        let none: Vec<Node> = none.iter().map(|c| part(c, at, texts)).collect();
        *texts = Count::Known(after_some.low().min(texts.low()));
        return Node::Match {
            tag: *tag,
            subject: subject.clone(),
            some: (some.0.clone(), arm.into()),
            none: none.into(),
            span: *span,
        };
    }
    let Node::Element { tag, span: at, .. } = child else {
        return child.clone();
    };
    let at = *at;
    match (tag.as_str(), symbol(class.cx, child)) {
        // LLP 1116.021 D4: the button that holds the title is the title.
        _ if titled => {
            *texts = Count::Known(1);
            title_face(child)
        }
        // The leading symbol: at the row's inset, in UIKit's cell and the
        // Mac's form alike, its text after it. Its tint is the platform's too.
        ("image", Some(name)) if i == 0 && accessory(name).is_none() => with(
            child,
            vec![
                m("width", "symbol-width", at),
                m("height", "symbol-height", at),
                s("object-fit", "contain", at),
                m("margin-right", "symbol-gap", at),
                n("flex-shrink", 0.0, at),
                m("color", "symbol-tint", at),
                attr("-exact-tint-color", tint(mv("symbol-tint", at)), at),
            ],
        ),
        ("image", Some(name)) if i == last && accessory(name).is_some() => {
            let check = accessory(name) == Some("checkmark");
            let (width, height) = if check {
                ("checkmark-width", "checkmark-height")
            } else {
                ("chevron-width", "chevron-height")
            };
            with(
                child,
                vec![
                    m("width", width, at),
                    m("height", height, at),
                    s("object-fit", "contain", at),
                    m("font-weight", "accessory-weight", at),
                    n("flex-shrink", 0.0, at),
                    // A checkmark's ink is the platform's: the tint in
                    // UIKit's cell, the label's in the Mac's form. A
                    // symbol is drawn in its `color` (LLP 1081 stage 2),
                    // which a custom row's chevron or checkmark shows.
                    if check {
                        m("color", "checkmark-tint", at)
                    } else {
                        s("color", TERTIARY, at)
                    },
                ],
            )
        }
        // Not shown, not counted, as the kernel reads it (D4).
        ("text", _) if hidden(child) => child.clone(),
        ("text", _) => {
            // The first text is the title: it grows, in the row's colour;
            // a later one is the value, in the secondary colour.
            let grow = |title: bool| {
                if title {
                    title_grow()
                } else {
                    Expr::Number(0.0, at)
                }
            };
            let colour = |title: bool| {
                if title {
                    tint(Expr::Str(LABEL.into(), at))
                } else {
                    Expr::Str(SECONDARY.into(), at)
                }
            };
            let choose = |c: &Expr, a: Expr, b: Expr| {
                Expr::Ternary(Box::new(c.clone()), Box::new(a), Box::new(b), at)
            };
            // Beside a field the title keeps its words' width, and the row
            // wraps instead (`field_beside_label`).
            let squeeze = || field.is_none().then(|| n("min-width", 0.0, at));
            let (mut sheet, next): (Vec<Attr>, _) = match texts.clone() {
                Count::Known(count) => (
                    if count == 0 {
                        [Some(attr("flex-grow", grow(true), at)), squeeze()]
                            .into_iter()
                            .flatten()
                            .collect()
                    } else {
                        vec![attr("color", colour(false), at)]
                    },
                    Count::Known(count + 1),
                ),
                Count::Cond(c, a, b) => (
                    [
                        Some(attr(
                            "flex-grow",
                            choose(&c, grow(a == 0), grow(b == 0)),
                            at,
                        )),
                        squeeze(),
                        Some(attr(
                            "color",
                            choose(&c, colour(a == 0), colour(b == 0)),
                            at,
                        )),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                    Count::Cond(c, a + 1, b + 1),
                ),
            };
            if counted && texts.low() == 0 {
                sheet.extend(count::cut(at));
            }
            *texts = next;
            with(child, sheet)
        }
        ("button", _)
            if i == last
                && matches!(child, Node::Element { children, .. }
            if matches!(children.as_slice(), [only] if symbol(class.cx, only).is_some_and(|s| s == "info.circle" || s == "info.circle.fill"))) =>
        {
            with(
                child,
                vec![s("button-context", "grouped-list detail accessory", at)],
            )
        }
        // A control beside the title, where the platform's form draws it
        // its own way (the Mac's: the small switch, a field's text at the
        // far edge); no row elsewhere.
        ("input", _) if i == last && switch(child) => {
            with(child, vec![m("-exact-control-size", "switch-size", at)])
        }
        // A text field beside its label is 8rem at the far edge, so the
        // fields of a section line up and the label, the author's `flex=1`
        // one too, keeps the rest; 8rem and a short label fit on one line up
        // to the largest size before the accessibility ones, and past it the
        // row wraps the field under the label. A date, time or menu keeps its
        // own width. Under the label either is as narrow as the line. An
        // author's `flex=1` on the field (the number-field recipe writes it)
        // grows it from the same basis: CSS's `1 1 0%` let the label squeeze
        // it to "…" at the accessibility sizes instead of wrapping.
        ("input", _) if texts.low() >= 1 && text_field(child) => with(
            &grown_field(child).unwrap_or_else(|| child.clone()),
            vec![
                m("text-align", "field-align", at),
                n("flex-grow", 0.0, at),
                n("flex-shrink", 1.0, at),
                s("flex-basis", "8rem", at),
                n("min-width", 0.0, at),
            ],
        ),
        // An author's `flex=1` on a menu or date grows it from its own width, as on a text
        // field: from CSS's 0% basis the row never wrapped it under its label, and at the
        // accessibility sizes it took a sliver its title broke into letters in.
        ("input" | "select", _) if texts.low() >= 1 && field_kind(child) == Some(Field::Picker) => {
            with(
                &grown_field(child).unwrap_or_else(|| child.clone()),
                vec![n("min-width", 0.0, at)],
            )
        }
        ("column", _) if stack => cell::column(child, row_attrs, class),
        // Artwork before the title keeps the width its author gave it, as a symbol does.
        ("row" | "column" | "view" | "image", _)
            if i < last && matches!(texts, Count::Known(0)) && artwork(child, class) =>
        {
            with(child, vec![n("flex-shrink", 0.0, at)])
        }
        // A column around the title's one text is the title, as a stack of lines is: a text
        // after it is the value at the far edge, not a second title sharing the row's room.
        _ if !stack && matches!(texts, Count::Known(0)) && one_line(child) => {
            *texts = Count::Known(1);
            if sized(child) {
                child.clone()
            } else {
                with(
                    child,
                    vec![attr("flex-grow", title_grow(), at), n("min-width", 0.0, at)],
                )
            }
        }
        _ if !stack && stacks(child) => {
            let mut margins = if lines {
                vec![
                    m("margin-top", "lines-padding-block", at),
                    m("margin-bottom", "lines-padding-block", at),
                ]
            } else {
                Vec::new()
            };
            // LLP 1116.020 D5: a stack before any text is the title, and grows as a title
            // does, so a text after it is the value at the far edge (`RowText` straight in a
            // section drew it mid-row). A stack its author sized is laid out as written:
            // three `flex=1` columns of figures keep CSS's `min-width: auto`, and a first one
            // given `min-width: 0` here was squeezed under its caption's width at the largest
            // text size.
            if matches!(texts, Count::Known(0)) {
                if !sized(child) {
                    margins.extend([attr("flex-grow", title_grow(), at), n("min-width", 0.0, at)]);
                }
                *texts = Count::Known(1);
            }
            // A control's lines are its label, in its own colour.
            match tag.as_str() {
                "button" | "link" => with(child, margins),
                _ => stack_of_lines(child, margins, class),
            }
        }
        // The row's one part, a box the author laid its content out in (a button's face in a
        // `row`), fills the cell, as a hand-built cell pins its stack to its content view's
        // edges. As wide as its content, a bar in it was a share of its label's width.
        ("row" | "column" | "view", _) if i == 0 && last == 0 && !sized(child) => with(
            child,
            vec![attr("flex-grow", title_grow(), at), n("min-width", 0.0, at)],
        ),
        // A box its author grows (`flex=1`) before any text is the title, the text after it
        // the value: as a second title, water-tracker's "Goal met" squeezed its bar.
        ("row" | "column" | "view", _) if matches!(texts, Count::Known(0)) && grows(child) => {
            *texts = Count::Known(1);
            child.clone()
        }
        _ => child.clone(),
    }
}
