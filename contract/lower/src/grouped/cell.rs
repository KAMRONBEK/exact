//! The grouped sheet allows a leading symbol and a trailing accessory
//! around a title, a title and value, or a column of one or two texts.

use super::inputs::column_row;
use super::{accessory, count, hidden, symbol};
use contract_syntax::{Expr, Node};

/// A row's shown parts between a leading symbol and its trailing accessories.
pub(super) fn texts(cx: Option<&crate::cx::LowerCx>, children: &[Node]) -> Vec<Node> {
    // What the kernel reads at a row's ends, or a condition between it and
    // nothing (a checkmark shown by an `if`).
    fn either(node: &Node, part: &dyn Fn(&Node) -> bool) -> bool {
        match node {
            Node::When {
                then, otherwise, ..
            } => [then, otherwise]
                .iter()
                .all(|arm| matches!(arm.as_slice(), [] | [_]) && arm.iter().all(part)),
            other => part(other),
        }
    }
    let leading = |n: &Node| symbol(cx, n).is_some_and(|s| accessory(s).is_none());
    let trailing = |n: &Node| match n {
        Node::Element { tag, children, .. } => match tag.as_str() {
            "image" => symbol(cx, n).is_some_and(|s| accessory(s).is_some()),
            // A checkbox or switch, as the kernel's toggle is.
            "input" => matches!(n, Node::Element { attrs, .. }
                if attrs.iter().any(|a| a.name == "type" && matches!(&a.value, Expr::Str(v, _) if v.eq_ignore_ascii_case("checkbox")))),
            "button" => {
                matches!(children.as_slice(), [only] if symbol(cx, only).is_some_and(|s| s == "info.circle" || s == "info.circle.fill"))
            }
            _ => false,
        },
        _ => false,
    };
    let mut rest: Vec<Node> = children.iter().filter(|c| !hidden(c)).cloned().collect();
    if rest.first().is_some_and(|first| either(first, &leading)) {
        rest.remove(0);
    }
    if rest.last().is_some_and(|last| either(last, &trailing)) {
        rest.pop();
    }
    if rest.last().is_some_and(count::is) {
        rest.pop();
    }
    rest
}

/// Whether `nodes` show one text or two: a cell's title and its value or
/// subtitle.
pub(super) fn lines(nodes: &[Node]) -> bool {
    text_lines(nodes).is_some_and(|(low, high)| low >= 1 && high <= 2)
}

/// Whether a row's parts are one `column` of one or two texts between its
/// ends: the subtitle cell. A `column` in any other row is the author's.
pub(super) fn text_stack(cx: Option<&crate::cx::LowerCx>, children: &[Node]) -> bool {
    matches!(texts(cx, children).as_slice(), [Node::Element { tag, children, .. }]
        if tag == "column" && lines(children))
}

/// Whether to apply the sheet's standard label defaults.
pub(super) fn standard(cx: Option<&crate::cx::LowerCx>, children: &[Node]) -> bool {
    let parts = texts(cx, children);
    lines(&parts)
        || matches!(parts.as_slice(), [only] if super::pair::marked(only))
        || text_stack(cx, children)
}

/// Where and how a row's author lays it out in another way than the sheet does.
pub(super) fn own_layout(
    written: &[contract_syntax::Attr],
) -> Option<(contract_syntax::Span, &'static str)> {
    fn only(value: &Expr, plain: &[&str]) -> bool {
        match value {
            Expr::Str(value, _) => plain.contains(&value.as_str()),
            Expr::Ternary(_, yes, no, _) => only(yes, plain) && only(no, plain),
            Expr::None(_) => true,
            _ => false,
        }
    }
    let other = |name: &str, plain: &[&str], why| {
        let a = written.iter().rfind(|a| a.name == name)?;
        (!only(&a.value, plain)).then(|| (a.value.span(), why))
    };
    other(
        "display",
        &["flex", "none"],
        "the row has a `display` of its own",
    )
    .or_else(|| {
        other(
            "flex-direction",
            &["row"],
            "the row has a `flex-direction` of its own",
        )
    })
}

/// Whether `node` shows a text, at any depth.
pub(super) fn worded(node: &Node) -> bool {
    !hidden(node)
        && (matches!(node, Node::Element { tag, .. } if tag == "text")
            || node.child_lists().any(|list| list.iter().any(worded)))
}

/// Explain the sheet's decision at the authored child. `value::boxed` holds
/// a pair in a row at the outer row's span.
pub(crate) fn value_row(
    cx: &crate::cx::LowerCx,
    row: &Node,
    expanded: &[contract_syntax::Attr],
) -> Result<&'static str, (contract_syntax::Span, &'static str)> {
    let Node::Element {
        tag,
        children,
        span,
        ..
    } = row
    else {
        unreachable!()
    };
    if column_row(tag, expanded) {
        return Err((*span, "the row stacks its contents vertically"));
    }
    if let Some(own) = own_layout(expanded) {
        return Err(own);
    }
    let parts = texts(Some(cx), children);
    if matches!(parts.as_slice(), [only] if super::pair::marked(only)) {
        return Ok("the `dl` declares the title and value");
    }
    let pair = |part: &Node| -> Option<Vec<Node>> {
        match part {
            Node::Element {
                tag,
                span: at,
                children,
                ..
            } if tag == "row" && at == span => Some(
                children
                    .iter()
                    .filter(|c| !hidden(c))
                    .map(|c| match c {
                        Node::Element {
                            tag,
                            span: at,
                            children,
                            ..
                        } if tag == "row" && at == span && children.len() == 2 => {
                            children[1].clone()
                        }
                        _ => c.clone(),
                    })
                    .collect(),
            ),
            _ => None,
        }
    };
    let artwork = !parts.iter().rev().skip(1).any(worded);
    if let Some(pair) = parts.last().and_then(pair).filter(|_| artwork) {
        match text_lines(&pair) {
            Some((2, 2)) => return Ok("the title and value are direct text children"),
            Some((1, 2)) => {
                return Ok("the row lays out one or two direct texts as a title and optional value")
            }
            _ => {}
        }
    }
    let mut count = 0;
    let parts = parts
        .iter()
        .flat_map(|part| pair(part).unwrap_or_else(|| vec![part.clone()]));
    // A view without a text can stand before the title, as a symbol does.
    for child in parts.skip_while(|part| !worded(part)) {
        let text = text_lines(std::slice::from_ref(&child)) == Some((1, 1));
        if count == 2 {
            let why = if text {
                "a value-row has only one value"
            } else {
                "only an accessory can follow the value of a value-row"
            };
            return Err((child.span(), why));
        }
        if !text {
            return Err((
                child.span(),
                "a value-row needs its title and value as direct text children or as the `dt` and `dd` of one `dl`",
            ));
        }
        count += 1;
    }
    Err((
        *span,
        if count == 2 {
            "its texts have a `flex` or `width` of their own"
        } else {
            "a value-row needs both a title and a value"
        },
    ))
}

/// How many texts `nodes` show, fewest and most, an `if` or a `match`
/// showing one of them included; `None` when anything else is among them.
pub(super) fn text_lines(nodes: &[Node]) -> Option<(usize, usize)> {
    nodes.iter().try_fold((0, 0), |(low, high), c| match c {
        Node::Element { tag, .. } if tag == "text" && hidden(c) => Some((low, high)),
        Node::Element { tag, .. } if tag == "text" => Some((low + 1, high + 1)),
        Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. } => {
            let mut min_arm = usize::MAX;
            let mut max_arm = 0usize;
            for list in c.child_lists() {
                let (a, b) = text_lines(list)?;
                min_arm = min_arm.min(a);
                max_arm = max_arm.max(b);
            }
            if min_arm == usize::MAX {
                Some((low, high))
            } else {
                Some((low + min_arm, high + max_arm))
            }
        }
        _ => None,
    })
}

/// Whether a row's part is a column of one shown text.
pub(super) fn one_line(node: &Node) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if !hidden(node) && column_row(tag, attrs) && text_lines(children) == Some((1, 1)))
}

/// Whether a row's part is lines stacked in the row: a shown element that
/// lays out as a column around two parts or more (a column with nothing in
/// it is a box, as a cover's placeholder is). `part` reads an `if` through.
pub(super) fn stacks(node: &Node) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if !hidden(node) && column_row(tag, attrs) && children.iter().filter(|c| !hidden(c)).count() >= 2)
}

/// Omit the sheet only where the box value is known to be present.
/// Opaque expressions keep it: they may evaluate to `none`, which clears
/// the kernel's written bit and restores the standard subtitle cell.
fn without_box(
    attrs: &[contract_syntax::Attr],
    class: super::ClassRows<'_>,
    is_box: impl Fn(exact_kernel_style::StyleMask) -> bool,
    mut fallback: Expr,
) -> Expr {
    fn absent(value: &Expr, fallback: &Expr) -> Expr {
        match value {
            Expr::None(_) => fallback.clone(),
            Expr::Ternary(cond, yes, no, _) if matches!(cond.as_ref(), Expr::Bool(..)) => absent(
                if matches!(cond.as_ref(), Expr::Bool(true, _)) {
                    yes
                } else {
                    no
                },
                fallback,
            ),
            Expr::Ternary(cond, yes, no, span) => {
                let yes = absent(yes, fallback);
                let no = absent(no, fallback);
                if yes == no {
                    yes
                } else {
                    Expr::Ternary(cond.clone(), Box::new(yes), Box::new(no), *span)
                }
            }
            Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::Some(..) => {
                Expr::None(fallback.span())
            }
            _ => fallback.clone(),
        }
    }
    let attrs = class.own(attrs);
    let classed = class
        .expand(&attrs)
        .ok()
        .flatten()
        .map(|(_, rows)| rows)
        .unwrap_or_default();
    // Resolve longhands before testing presence: an inline shorthand can
    // clear a class's corner, and a longhand can replace part of a shorthand.
    let mut seen = exact_kernel_style::StyleMask::default();
    for a in classed.iter().chain(attrs.iter()).rev() {
        let mut written = exact_kernel_style::StyleMask::default();
        for id in crate::tags::rows(a) {
            if !seen.has(id) && a.written {
                written.set(id);
            }
            seen.set(id);
        }
        if is_box(written) {
            fallback = absent(&a.value, &fallback);
        }
    }
    fallback
}

/// The same class arm decides whether the cell supplies both its padding
/// and its fitted minimum. A custom box keeps the ordinary row or stack floor.
pub(super) fn spacing(
    row: &[contract_syntax::Attr],
    children: &[Node],
    class: super::ClassRows<'_>,
    column: bool,
    labels: bool,
    span: contract_syntax::Span,
) -> (contract_syntax::Attr, Vec<contract_syntax::Attr>) {
    fn minimum(padding: &Expr, fallback: &str) -> Expr {
        let span = padding.span();
        match padding {
            Expr::None(_) => super::mv(fallback, span),
            Expr::Ternary(cond, yes, no, _) => Expr::Ternary(
                cond.clone(),
                Box::new(minimum(yes, fallback)),
                Box::new(minimum(no, fallback)),
                span,
            ),
            _ => super::mv("cell-min-height", span),
        }
    }

    let (block, floor) = if column {
        ("stack-padding-block", "stack-min-height")
    } else {
        ("row-padding-block", "row-min-height")
    };
    let mut padding = without_box(
        row,
        class,
        |w| exact_kernel_style::grouped::authored_row_box(w, column),
        super::mv(block, span),
    );
    if !column && !matches!(padding, Expr::None(_)) {
        if let [Node::Element {
            tag,
            attrs,
            children,
            ..
        }] = texts(class.cx, children).as_slice()
        {
            if tag == "column" && lines(children) {
                padding = without_box(
                    attrs,
                    class,
                    exact_kernel_style::grouped::authored_subtitle_box,
                    padding,
                );
            }
        }
    }
    let height = if labels {
        let fitted = without_box(
            row,
            class,
            |w| w.has(super::StyleId::PaddingTop) || w.has(super::StyleId::PaddingBottom),
            padding.clone(),
        );
        super::attr("min-height", minimum(&fitted, floor), span)
    } else {
        super::m("min-height", floor, span)
    };
    let edges = if matches!(padding, Expr::None(_)) {
        Vec::new()
    } else {
        vec![
            super::attr("padding-top", padding.clone(), span),
            super::attr("padding-bottom", padding, span),
        ]
    };
    (height, edges)
}

/// A subtitle-shaped column keeps its text spacing, and takes the cell's
/// block padding unless it or its row is known to write a box.
pub(super) fn column(
    node: &Node,
    row: &[contract_syntax::Attr],
    class: super::ClassRows<'_>,
) -> Node {
    let Node::Element { attrs, span, .. } = node else {
        return node.clone();
    };
    let padding = without_box(
        row,
        class,
        |w| exact_kernel_style::grouped::authored_row_box(w, false),
        super::mv("lines-padding-block", *span),
    );
    let padding = without_box(
        attrs,
        class,
        exact_kernel_style::grouped::authored_subtitle_box,
        padding,
    );
    super::lines::subtitle(node, padding, class)
}

/// `node` with `f` applied to each element it is or holds through `if`,
/// `for`, `match`, `let`, and `with style`.
pub(super) fn over(
    node: &Node,
    f: &mut dyn FnMut(&Node) -> Result<Node, crate::LowerError>,
) -> Result<Node, crate::LowerError> {
    let all = |nodes: &[Node], f: &mut dyn FnMut(&Node) -> Result<Node, crate::LowerError>| {
        nodes
            .iter()
            .map(|n| over(n, f))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match node {
        Node::Element { .. } => f(node)?,
        Node::When {
            tag,
            cond,
            then,
            otherwise,
            span,
        } => Node::When {
            tag: *tag,
            cond: cond.clone(),
            then: all(then, f)?.into(),
            otherwise: all(otherwise, f)?.into(),
            span: *span,
        },
        Node::Each {
            tag,
            var,
            index,
            list,
            key,
            body,
            span,
        } => Node::Each {
            tag: *tag,
            var: var.clone(),
            index: index.clone(),
            list: list.clone(),
            key: key.clone(),
            body: all(body, f)?.into(),
            span: *span,
        },
        Node::Match {
            tag,
            subject,
            some,
            none,
            span,
        } => Node::Match {
            tag: *tag,
            subject: subject.clone(),
            some: (some.0.clone(), all(&some.1, f)?.into()),
            none: all(none, f)?.into(),
            span: *span,
        },
        Node::MatchArms {
            tag,
            subject,
            outcome,
            arms,
            span,
        } => Node::MatchArms {
            tag: *tag,
            subject: subject.clone(),
            outcome: outcome.clone(),
            arms: arms
                .iter()
                .map(|arm| {
                    Ok(contract_syntax::ast::vnext::ViewMatchArm {
                        pattern: arm.pattern.clone(),
                        body: all(&arm.body, f)?.into(),
                        span: arm.span,
                    })
                })
                .collect::<Result<Vec<_>, crate::LowerError>>()?,
            span: *span,
        },
        Node::Let {
            name,
            value,
            body,
            span,
        } => Node::Let {
            name: name.clone(),
            value: value.clone(),
            body: all(body, f)?.into(),
            span: *span,
        },
        Node::WithStyle { attrs, body, span } => Node::WithStyle {
            attrs: attrs.clone(),
            body: all(body, f)?.into(),
            span: *span,
        },
        Node::Use { .. }
        | Node::Children { .. }
        | Node::Empty(_)
        | Node::Section { .. }
        | Node::Slot { .. }
        | Node::Hole(_) => node.clone(),
    })
}

/// A `header` or `footer` where a row would be: in the rows, or below control
/// flow (`if`, `for`, `match`, `let`, `with style`, whichever it is).
pub(super) struct Stray {
    pub(super) tag: String,
    pub(super) span: contract_syntax::Span,
    pub(super) flow: Option<&'static str>,
}

/// Whether `node` is or holds a `header` or `footer` among the rows.
pub(super) fn stray_label(node: &Node) -> Option<Stray> {
    let flow = |flow, found: Option<Stray>| {
        found.map(|s| Stray {
            flow: s.flow.or(Some(flow)),
            ..s
        })
    };
    match node {
        Node::Element { tag, span, .. } if tag == "header" || tag == "footer" => Some(Stray {
            tag: tag.clone(),
            span: *span,
            flow: None,
        }),
        Node::Element { .. }
        | Node::Use { .. }
        | Node::Children { .. }
        | Node::Empty(_)
        | Node::Section { .. }
        | Node::Slot { .. }
        | Node::Hole(_) => None,
        Node::When {
            then, otherwise, ..
        } => flow("if", then.iter().chain(otherwise).find_map(stray_label)),
        Node::Each { body, .. } => flow("for", body.iter().find_map(stray_label)),
        Node::Match { some, none, .. } => {
            flow("match", some.1.iter().chain(none).find_map(stray_label))
        }
        Node::MatchArms { arms, .. } => flow(
            "match",
            arms.iter().flat_map(|a| &a.body).find_map(stray_label),
        ),
        Node::Let { body, .. } => flow("let", body.iter().find_map(stray_label)),
        Node::WithStyle { body, .. } => flow("with style", body.iter().find_map(stray_label)),
    }
}
