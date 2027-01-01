//! @ref LLP 1116.020 D1, LLP 1263.004 D10–D12. A swipe scroll holds
//! one content box and its action buttons. Generated Delete takes its
//! disabled state and test identifier from the row. In a grouped list
//! the scroll owns the separator and the content owns the row insets.

use crate::list_actions::SwipeButton;
use crate::metrics::grouped as metric;
use crate::repeats::{Once, Repeats};
use crate::{tags, LowerError};
use contract_syntax::Nodes;
use contract_syntax::{Attr, BinOp, Expr, Node, Span, StyleDecl, TemplatePart, VisitSpans};
use exact_kernel_style::StyleId;
use std::borrow::Cow;

const HORIZONTAL: &[(&str, &str)] = &[
    ("display", "flex"),
    ("flex-direction", "row"),
    ("overflow-x", "scroll"),
    ("overflow-y", "hidden"),
    ("scroll-snap-type", "x mandatory"),
];

fn group(value: &Expr) -> Option<(Vec<String>, bool)> {
    let mut ids = None;
    let mut full = None;
    match value {
        Expr::Str(names, _) => ids = Some(names.split_whitespace().map(str::to_owned).collect()),
        Expr::Call(name, fields, _) if name == "SwipeActions" => {
            for field in fields {
                let Expr::NamedArg(key, value, _) = field else {
                    return None;
                };
                match (key.as_str(), &**value) {
                    ("allowsFullSwipe", Expr::Bool(b, _)) if full.is_none() => full = Some(*b),
                    ("ids", Expr::List(items, _)) if ids.is_none() => {
                        let mut names = Vec::new();
                        for item in items {
                            let Expr::Str(id, _) = item else { return None };
                            if id.is_empty() || id.contains(char::is_whitespace) {
                                return None;
                            }
                            names.push(id.clone());
                        }
                        ids = Some(names);
                    }
                    _ => return None,
                }
            }
        }
        _ => return None,
    }
    Some((ids.filter(|v| !v.is_empty())?, full.unwrap_or(false)))
}

fn edge(a: &Attr) -> bool {
    matches!(a.name.as_str(), "swipeLeading" | "swipeTrailing")
}

/// Whether [`actions`] put a group on this scroll. Its row closes on each press.
pub(super) fn closes_on_press(attrs: &[Attr]) -> bool {
    attrs
        .iter()
        .any(|a| edge(a) && !a.written && !matches!(&a.value, Expr::Str(id, _) if id == ACTION))
}

/// Whether the build made this scroll the swipe of a row, whose actions open and close.
pub(super) fn opens(attrs: &[Attr]) -> bool {
    attrs.iter().any(|a| edge(a) && !a.written)
}

/// Put the first action at the outside of each group. Both hosts can then
/// use the same child indices even when the layout direction changes.
pub(super) fn actions(
    tag: &str,
    attrs: &mut Cow<'_, [Attr]>,
    children: &[Node],
    cell: Option<(&crate::Lowerer<'_>, &mut usize)>,
    menu: &[SwipeButton],
) -> Result<Option<Vec<Node>>, LowerError> {
    let Some(at) = attrs
        .iter()
        .find(|a| edge(a) && matches!(&a.value, Expr::Call(n, ..) if n == "SwipeActions"))
        .map(|a| a.span)
    else {
        return Ok(None);
    };
    let invalid = || LowerError {
        id: "lower-attr-value",
        message: concat!(
            "Use SwipeActions(ids=[\"pin\"], allowsFullSwipe=true) on a horizontal snap scroll. ",
            "Give swipeContent and each sibling action button a distinct literal id ",
            "and name each button once."
        )
        .into(),
        span: at,
    };
    let Some(Expr::Str(content, _)) = last(attrs, "swipeContent").map(|a| a.value) else {
        return Err(invalid());
    };
    if tag != "scroll" || content.is_empty() {
        return Err(invalid());
    }
    for &(name, value) in HORIZONTAL {
        match last(attrs, name).map(|a| a.value) {
            None => attrs.to_mut().push(s(name, value, at)),
            Some(Expr::Str(v, _)) if v == value => (),
            _ => return Err(invalid()),
        }
    }
    if last(attrs, "scrollbar-width").is_none() {
        attrs.to_mut().push(s("scrollbar-width", "none", at));
    }
    let mut order = vec![content.clone()];
    for a in attrs.to_mut().iter_mut().filter(|a| edge(a)) {
        let (ids, full) = group(&a.value).ok_or_else(invalid)?;
        let policy = if full { "full" } else { "reveal" };
        *a = s(&a.name, &format!("{policy} {}", ids.join(" ")), a.span);
        if a.name == "swipeLeading" {
            order.splice(0..0, ids);
        } else {
            order.extend(ids.into_iter().rev());
        }
    }

    let mut by_id = std::collections::BTreeMap::new();
    for child in children {
        let Node::Element { tag, attrs, .. } = child else {
            return Err(invalid());
        };
        let Some(Expr::Str(id, _)) = last(attrs, "id").map(|a| a.value) else {
            return Err(invalid());
        };
        if id != content && (tag != "button" || last(attrs, "press").is_none()) {
            return Err(invalid());
        }
        if by_id.insert(id, child.clone()).is_some() {
            return Err(invalid());
        }
    }
    if let Some((lower, class_len)) = cell {
        let Some(Node::Element { attrs: inner, .. }) = by_id.get_mut(&content) else {
            return Err(invalid());
        };
        cell_padding(lower, attrs.to_mut(), class_len, inner)?;
    }
    if !menu.is_empty() {
        for id in &order {
            if id != &content && !by_id.contains_key(id) {
                by_id.insert(id.clone(), menu_action(menu, id, at)?);
            }
        }
    }
    if by_id.len() != order.len() {
        return Err(invalid());
    }
    order
        .iter()
        .map(|id| by_id.remove(id).ok_or_else(invalid))
        .collect::<Result<_, _>>()
        .map(Some)
}

// Keep vertical padding on the scroll. Move both physical and logical insets
// inside the content width, below the content's own declarations.
fn cell_padding(
    lower: &crate::Lowerer<'_>,
    outer: &mut Vec<Attr>,
    class_len: &mut usize,
    inner: &mut Vec<Attr>,
) -> Result<(), LowerError> {
    if !outer.iter().any(|a| a.name.starts_with("padding")) {
        return Ok(());
    }
    if let Some(error) = crate::lint::inset_conflict(outer) {
        return Err(error);
    }
    let mut moved = Vec::new();
    let class = *class_len;
    let mut place = |a: Attr, outer: &mut Vec<Attr>| match a.name.as_str() {
        "padding-left"
        | "padding-right"
        | "padding-inline"
        | "padding-inline-start"
        | "padding-inline-end" => moved.push(a),
        _ => outer.push(a),
    };
    for (i, a) in std::mem::take(outer).into_iter().enumerate() {
        if let Some(sides) = matches!(a.name.as_str(), "padding" | "padding-inline")
            .then(|| crate::class::longhands(&a, true))
            .flatten()
        {
            for side in sides {
                place(side, outer);
            }
        } else {
            place(a, outer);
        }
        if i + 1 == class {
            *class_len = outer.len();
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    let class = lower
        .class_rows(inner)?
        .map(|(_, rows)| rows)
        .unwrap_or_default();
    let physical = ["padding-left", "padding-right"];
    let logical = ["padding-inline-start", "padding-inline-end"];
    let owns = |side: &str| {
        class
            .iter()
            .chain(inner.iter())
            .any(|a| match a.name.as_str() {
                "padding" => physical.contains(&side),
                "padding-inline" => logical.contains(&side),
                name => name == side,
            })
    };
    for (from, to) in [(physical, logical), (logical, physical)] {
        if !to.iter().any(|side| owns(side)) {
            continue;
        }
        // Either edge can overlap when the direction changes. A symmetric
        // inset still supplies the unused edge in either direction.
        let sides = from.map(|name| last(&moved, name));
        moved.retain(|a| !from.contains(&a.name.as_str()));
        if let [Some(a), Some(b)] = sides {
            if contract_syntax::same::same(&a.value, &b.value) {
                moved.extend(to.map(|name| Attr {
                    name: name.into(),
                    ..a.clone()
                }));
            }
        }
    }
    moved.retain(|a| !owns(&a.name));
    inner.splice(0..0, moved);
    Ok(())
}

fn menu_action(menu: &[SwipeButton], id: &str, at: Span) -> Result<Node, LowerError> {
    let mut matches = menu.iter().filter(|item| {
        matches!(&item.node, Node::Element { attrs, .. }
            if crate::menus::literal(attrs, "id") == Some(id))
    });
    let invalid = || LowerError {
        id: "lower-attr-value",
        message: format!(
            "SwipeActions needs one button with id `{id}`. Put it beside the content or \
             directly in this list's contextPopover menu with a ListActionEvent press, \
             a title and an optional symbol."
        ),
        span: at,
    };
    let candidate = matches.next().ok_or_else(invalid)?;
    if matches.next().is_some() {
        return Err(invalid());
    }
    if let Some(error) = &candidate.refusal {
        return Err(error.clone());
    }
    let Node::Element {
        attrs,
        positional,
        children,
        instance,
        ..
    } = &candidate.node
    else {
        return Err(invalid());
    };
    let mut rows = vec![
        n("flex-shrink", 0., at),
        s("align-items", "center", at),
        s("justify-content", "center", at),
        s("display", "flex", at),
        s("min-width", "5rem", at),
        // VoiceOver presses the menu original so it can act on the selection.
        implied("aria-hidden", Expr::Bool(true, at), at),
    ];
    let destructive =
        last(attrs, "destructive").filter(|a| !matches!(a.value, Expr::Bool(false, _)));
    let colour =
        |name: &str, danger: &str, normal: &str| match destructive.as_ref().map(|a| &a.value) {
            None => s(name, normal, at),
            Some(Expr::Bool(true, _)) => s(name, danger, at),
            Some(condition) => {
                let role = |value: &str| Box::new(Expr::Str(value.into(), at));
                implied(
                    name,
                    Expr::Ternary(Box::new(condition.clone()), role(danger), role(normal), at),
                    at,
                )
            }
        };
    rows.push(colour(
        "background-color",
        "-exact-system-red",
        "-exact-secondary-background",
    ));
    if destructive.is_some() {
        rows.push(colour("color", "-exact-swipe-delete-color", "-exact-label"));
    }
    for a in attrs {
        match a.name.as_str() {
            // A swipe dispatches at the row site. The original press site
            // takes its keys from the menu snapshot.
            "press" => rows.push(implied("press", a.value.clone(), at)),
            "id" | "disabled" | "destructive" | "aria-label" => rows.push(a.clone()),
            "popovertarget" | "popovertargetaction" | "-exact-menu" | "accesskey" | "aria-keyshortcuts" | "testId" => (),
            _ => return crate::err(
                "lower-attr-value",
                format!("SwipeActions cannot share `{}` on `{id}`. Omit it or put a separate button beside the swipe content.", a.name),
                a.span,
            ),
        }
    }
    if !children.iter().all(|child| {
        matches!(child, Node::Element { tag, children, .. }
            if matches!(tag.as_str(), "text" | "image") && children.is_empty())
    }) {
        return Err(invalid());
    }
    Ok(Node::Element {
        tag: "button".into(),
        attrs: rows,
        positional: positional.clone(),
        children: children.clone(),
        span: at,
        instance: *instance,
    })
}

/// A card's `swipeTrailing`: a group of one that a full swipe presses. Its own policy word tells
/// Android, which reveals Delete and has no groups, that it is no `SwipeActions`.
const CARD: &str = "delete exact-swipe-delete";

/// The names the expansion gives the content and the action, where the
/// row has no `id` of its own. Every row repeats them: a swipe row's names
/// resolve inside it, on every host.
const CONTENT: &str = "exact-swipe-row";
const ACTION: &str = "exact-swipe-delete";

/// The sheet rows of a grouped row that are its box in the card, which
/// the scroll takes: its separator.
const BOX: &[&str] = &["grouped-row-separator"];

fn last(attrs: &[Attr], name: &str) -> Option<Attr> {
    attrs.iter().rev().find(|a| a.name == name).cloned()
}

fn untyped(expr: &Expr, keep_enums: bool) -> Expr {
    fn erase(expr: &mut Expr, keep_enums: bool) {
        match expr {
            Expr::Typed(inner, ty, _) => {
                if keep_enums && ty.contains_enum() {
                    erase(inner, keep_enums);
                } else {
                    *expr = untyped(inner, keep_enums);
                }
            }
            _ => {
                for e in expr.operands_mut() {
                    erase(e, keep_enums);
                }
            }
        }
    }
    let mut expr = expr.clone();
    erase(&mut expr, keep_enums);
    expr
}

fn implied(name: &str, value: Expr, span: Span) -> Attr {
    Attr {
        name: name.into(),
        value,
        span,
        written: crate::IMPLIED,
    }
}

fn s(name: &str, value: &str, span: Span) -> Attr {
    implied(name, Expr::Str(value.into(), span), span)
}

fn n(name: &str, value: f64, span: Span) -> Attr {
    implied(name, Expr::Number(value, span), span)
}

/// `testId` with `-delete` after it.
fn suffixed(id: &Expr) -> Expr {
    let tail = TemplatePart::Text("-delete".into());
    match id {
        Expr::Str(v, span) => Expr::Str(format!("{v}-delete"), *span),
        Expr::Template(parts, span) => {
            let mut parts = parts.clone();
            parts.push(tail);
            Expr::Template(parts, *span)
        }
        other => Expr::Template(vec![TemplatePart::Expr(other.clone()), tail], other.span()),
    }
}

/// A row that says `delete=`, read: the row without it, the name the
/// scroll's `swipeContent` gives it, its Delete button, and the `toggle` that
/// hears the button shown and hidden.
struct Parts {
    content: Node,
    name: Expr,
    action: Node,
    toggle: Option<Attr>,
}

/// `node`'s parts when it says `delete=`. `sheet` makes a structural row
/// of the content's a sheet row, under the author's (`grouped::split`), or
/// leaves it as it is.
fn parts(node: &Node, sheet: &dyn Fn(Attr) -> Attr) -> Option<Parts> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = node
    else {
        return None;
    };
    let delete = last(attrs, "delete").filter(|_| row_delete(tag, attrs).is_some())?;
    let at = delete.span;
    let disabled = last(attrs, "disabled");
    // A `details` and a popover keep the `toggle` of their own.
    let toggle =
        last(attrs, "toggle").filter(|_| tag != "details" && last(attrs, "popover").is_none());
    // The inset belongs inside the full width of the swipe content.
    let taken = |a: &Attr| {
        matches!(a.name.as_str(), "delete" | "disabled" | "box-sizing")
            || a.name == "toggle" && toggle.is_some()
    };
    let mut own: Vec<Attr> = attrs.iter().filter(|a| !taken(a)).cloned().collect();
    let name = match last(attrs, "id") {
        Some(id) => id.value,
        None => {
            own.push(s("id", CONTENT, *span));
            Expr::Str(CONTENT.into(), *span)
        }
    };
    let mut rows: Vec<Attr> = [
        s("width", "100%", *span),
        n("flex-shrink", 0.0, *span),
        s("scroll-snap-align", "start", *span),
        s("box-sizing", "border-box", *span),
    ]
    .into_iter()
    .map(sheet)
    .collect();
    rows.extend(own);
    let content = Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: rows,
        children: children.clone(),
        span: *span,
        instance: *instance,
    };
    let mut button = vec![
        s("id", ACTION, at),
        implied("destructive", Expr::Bool(true, at), at),
        implied("press", delete.value.clone(), at),
        s("aria-label", "Delete", at),
        n("flex-shrink", 0.0, at),
        s("scroll-snap-align", "start", at),
        s("display", "flex", at),
        s("align-items", "center", at),
        n("padding-left", 20.0, at),
        n("padding-right", 20.0, at),
        s("background-color", "-exact-system-red", at),
        s("color", "-exact-swipe-delete-color", at),
    ];
    button.extend(disabled.map(|d| Attr { span: at, ..d }));
    if let Some(id) = last(attrs, "testId") {
        button.push(implied("testId", suffixed(&id.value), at));
    }
    let action = Node::Element {
        tag: "button".into(),
        positional: Vec::new(),
        attrs: button,
        children: vec![Node::Element {
            tag: "text".into(),
            positional: vec![Expr::Str("Delete".into(), at)],
            attrs: Vec::new(),
            children: Nodes::new(),
            span: at,
            instance: *instance,
        }]
        .into(),
        span: at,
        instance: *instance,
    };
    Some(Parts {
        content,
        name,
        action,
        toggle,
    })
}

/// The scroll holding `content` and `action`, with `rows` under its own.
fn scroll(parts: Parts, rows: Vec<Attr>, trailing: &str, span: Span, instance: u32) -> Node {
    let mut attrs = rows;
    let own = |name: &str| attrs.iter().any(|a| a.name == name);
    let rest = HORIZONTAL.iter().filter(|(name, _)| !own(name));
    let rest: Vec<_> = rest.map(|(name, value)| s(name, value, span)).collect();
    attrs.extend(rest);
    attrs.extend([
        implied("swipeContent", parts.name, span),
        s("swipeTrailing", trailing, span),
        s("scrollbar-width", "none", span),
    ]);
    attrs.extend(parts.toggle);
    Node::Element {
        tag: "scroll".into(),
        positional: Vec::new(),
        attrs,
        children: vec![parts.content, parts.action].into(),
        span,
        instance,
    }
}

/// A grouped list's row: `row` styles it, and a row that says `delete=` is
/// styled so and put in its swipe. A swipe written by hand (a `scroll`
/// naming its row as `swipeContent`) is styled the same way: its row is
/// the grouped row and the scroll takes the row's box in the card.
/// `row` styles a row, and `classed` gives the rows of an element's class.
pub(crate) fn grouped(
    node: &Node,
    classed: &dyn Fn(&[Attr]) -> Vec<Attr>,
    row: &dyn Fn(&Node) -> Node,
) -> Node {
    if let Some(styled) = written(node, classed, row) {
        return styled;
    }
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    let sheet = |a: Attr| Attr {
        name: mark(&a.name),
        ..a
    };
    let Some(parts) = parts(node, &sheet) else {
        return row(node);
    };
    let (span, instance) = match node {
        Node::Element { span, instance, .. } => (*span, *instance),
        _ => unreachable!("parts reads an element"),
    };
    let (content, outer) = swiped(&parts.content, row, span);
    scroll(Parts { content, ..parts }, outer, ACTION, span, instance)
}

pub(super) fn content_matcher(name: &Expr) -> impl Fn(&[Attr]) -> bool {
    let bare = |e: &Expr| {
        let mut e = untyped(e, false);
        e.visit_spans(&mut |s| *s = Span::default());
        e
    };
    let name = bare(name);
    move |attrs| last(attrs, "id").is_some_and(|a| bare(&a.value) == name)
}

/// A hand-written swipe in a grouped list: the `scroll` whose
/// `swipeContent` names one of its children. That child is styled as the
/// row and the scroll takes the row's box in the card, the sheet's rows
/// under the author's; `None` for any other node.
pub(crate) fn written(
    node: &Node,
    classed: &dyn Fn(&[Attr]) -> Vec<Attr>,
    row: &dyn Fn(&Node) -> Node,
) -> Option<Node> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = node
    else {
        return None;
    };
    // The child whose `id` is written as `swipeContent` is (a template
    // such as `row-${n.id}` included): the same expression, where it is.
    let content = content_matcher(&last(attrs, "swipeContent")?.value);
    let named = |c: &Node| matches!(c, Node::Element { attrs, .. } if content(attrs));
    // One content, and no leading inset of the author's on the scroll, its
    // own or its class's in any arm (the form that puts the row's insets
    // there keeps them there).
    let leading = |a: &Attr| {
        matches!(
            a.name.as_str(),
            "padding" | "padding-left" | "padding-inline" | "padding-inline-start"
        )
    };
    // The content may stand in a wrapper (a row holding leading actions and
    // the content, as Messages' inbox writes it), or in an `if` or `match`
    // arm, one at a time: it is found through elements and arms. In a `for`
    // it would be several elements of one `id`, so none is the row.
    fn count(nodes: &[Node], named: &dyn Fn(&Node) -> bool) -> usize {
        nodes
            .iter()
            .map(|n| match n {
                _ if named(n) => 1,
                Node::Element { children, .. } => count(children, named),
                Node::When {
                    then, otherwise, ..
                } => count(then, named).max(count(otherwise, named)),
                Node::Match { some, none, .. } => count(&some.1, named).max(count(none, named)),
                Node::Each { body, .. } if count(body, named) > 0 => 2,
                _ => 0,
            })
            .sum()
    }
    if tag != "scroll"
        || count(children, &named) != 1
        || attrs.iter().any(leading)
        || classed(attrs).iter().any(leading)
    {
        return None;
    }
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    // Laid out as a row, so its content and actions stand side by side,
    // and sized as the row it stands for.
    let mut outer = vec![
        s(&mark("display"), "flex", *span),
        s(&mark("flex-direction"), "row", *span),
        s(&mark("box-sizing"), "border-box", *span),
    ];
    fn styled(
        nodes: &[Node],
        named: &dyn Fn(&Node) -> bool,
        row: &dyn Fn(&Node) -> Node,
        span: Span,
        outer: &mut Vec<Attr>,
    ) -> Vec<Node> {
        nodes
            .iter()
            .map(|c| match c {
                _ if named(c) => {
                    let (content, rows) = swiped(c, row, span);
                    // Each arm's content gives the scroll the same rows.
                    for r in rows {
                        if !outer.iter().any(|o| o.name == r.name) {
                            outer.push(r);
                        }
                    }
                    content
                }
                Node::When {
                    tag,
                    cond,
                    then,
                    otherwise,
                    span: at,
                } => Node::When {
                    tag: *tag,
                    cond: cond.clone(),
                    then: styled(then, named, row, span, outer).into(),
                    otherwise: styled(otherwise, named, row, span, outer).into(),
                    span: *at,
                },
                Node::Match {
                    tag,
                    subject,
                    some,
                    none,
                    span: at,
                } => Node::Match {
                    tag: *tag,
                    subject: subject.clone(),
                    some: (
                        some.0.clone(),
                        styled(&some.1, named, row, span, outer).into(),
                    ),
                    none: styled(none, named, row, span, outer).into(),
                    span: *at,
                },
                Node::Element {
                    tag,
                    positional,
                    attrs,
                    children,
                    span: at,
                    instance,
                } if count(children, named) == 1 => Node::Element {
                    tag: tag.clone(),
                    positional: positional.clone(),
                    attrs: attrs.clone(),
                    children: styled(children, named, row, span, outer).into(),
                    span: *at,
                    instance: *instance,
                },
                other => other.clone(),
            })
            .collect()
    }
    let children = styled(children, &named, row, *span, &mut outer);
    outer.extend(attrs.iter().cloned());
    Some(Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: outer,
        children: children.into(),
        span: *span,
        instance: *instance,
    })
}

/// Whether the border `value` draws nothing in each case it can take: a zero width, the style
/// `"none"`, or unset.
fn borderless(value: &Expr) -> bool {
    match value {
        Expr::Number(n, _) => *n == 0.0,
        Expr::Str(text, _) => {
            let text = text.trim();
            let number = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            text == "none" || number.parse() == Ok(0.0)
        }
        Expr::None(_) => true,
        Expr::Ternary(_, yes, no, _) => borderless(yes) && borderless(no),
        Expr::Typed(inner, ..) => borderless(inner),
        _ => false,
    }
}

/// `content` styled as the grouped row it stands for, and the sheet rows
/// its swipe's scroll takes: the row's box in the card, and the swipe's
/// leading margin. The row's own leading inset gives way to the swipe's:
/// on the scroll where the Mac's rows stand in, in the content elsewhere.
fn swiped(content: &Node, row: &dyn Fn(&Node) -> Node, span: Span) -> (Node, Vec<Attr>) {
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span: at,
        instance: own,
    } = row(content)
    else {
        unreachable!("row keeps an element")
    };
    let boxed = |a: &Attr| BOX.iter().any(|b| a.name == mark(b));
    let inset = mark("padding-left");
    let mut outer: Vec<Attr> = attrs.iter().filter(|a| boxed(a)).cloned().collect();
    // An author's border of nothing hides the line under or over the row, which is now the
    // scroll's. It draws nothing on the content.
    let hides = |a: &Attr| {
        let side = a.name.trim_end_matches("-width").trim_end_matches("-style");
        matches!(side, "border" | "border-top" | "border-bottom") && borderless(&a.value)
    };
    outer.extend(attrs.iter().filter(|a| hides(a)).cloned());
    outer.push(s(&mark("margin-left"), &metric("swipe-margin"), span));
    // A scroll written as wide as its card still ends with it.
    outer.push(s(&mark("max-width"), &metric("swipe-max-width"), span));
    let mut inner = vec![s(&inset, &metric("swipe-padding"), span)];
    inner.extend(attrs.into_iter().filter(|a| !boxed(a) && a.name != inset));
    let content = Node::Element {
        tag,
        positional,
        attrs: inner,
        children,
        span: at,
        instance: own,
    };
    (content, outer)
}

/// The rows of a list whose rows are cells, or the children of a box of cards (`cells.rs`),
/// each that says `delete=` put in its swipe by `swipe`.
pub(crate) fn in_swipes(children: &[Node], swipe: &dyn Fn(&Node) -> Node) -> Vec<Node> {
    fn expand(node: &Node, swipe: &dyn Fn(&Node) -> Node) -> Node {
        let all = |nodes: &[Node]| nodes.iter().map(|n| expand(n, swipe)).collect();
        match node {
            Node::Element { .. } => swipe(node),
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: all(then),
                otherwise: all(otherwise),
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
                body: all(body),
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
                some: (some.0.clone(), all(&some.1)),
                none: all(none),
                span: *span,
            },
            other => other.clone(),
        }
    }
    children.iter().map(|n| expand(n, swipe)).collect()
}

/// The `delete=` that a swipe runs. On a `list` with `bind` it runs for the selected rows.
fn row_delete<'a>(tag: &str, attrs: &'a [Attr]) -> Option<&'a Attr> {
    let selects = tag == "list" && attrs.iter().any(|a| a.name == "bind");
    attrs.iter().find(|a| a.name == "delete" && !selects)
}

/// Whether a child of a box, through the regions that choose or repeat it, says `delete=`.
pub(crate) fn says(child: &Node) -> bool {
    match child {
        Node::Element { tag, attrs, .. } => row_delete(tag, attrs).is_some(),
        Node::Use { .. } | Node::Children { .. } => false,
        region => region.children().any(says),
    }
}

pub(crate) fn cell(node: &Node) -> Node {
    match node {
        Node::Element { span, instance, .. } => match parts(node, &|a| a) {
            Some(parts) => scroll(parts, Vec::new(), ACTION, *span, *instance),
            None => node.clone(),
        },
        _ => node.clone(),
    }
}

type ClassRows<'a> = dyn Fn(&[Attr], &[(StyleId, Expr)]) -> Option<Vec<Attr>> + 'a;

/// A card that says `delete=`, in its swipe: the scroll takes the card's place in its
/// container, a copy of its corners, so that Delete stands inside them, and its shadow, which the
/// scroll would clip. `class` gives the rows of the card's class over its tag's own styles.
/// @ref LLP 1263.004 D13
pub(crate) fn card(node: &Node, class: &ClassRows) -> Node {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = node
    else {
        return node.clone();
    };
    // A list outside another list is no card: its `delete=` asks for a selection.
    if tag == "list" {
        return node.clone();
    }
    let mut attrs = attrs.clone();
    let fixed = tags::tag(tag).map_or(&[][..], |tag| tag.fixed_styles);
    let fixed = fixed
        .iter()
        .map(|(id, v)| (*id, Expr::Str((*v).into(), *span)));
    if let Some(rows) = class(&attrs, &fixed.collect::<Vec<_>>()) {
        attrs.retain(|a| a.name != "class");
        attrs.splice(0..0, rows);
    }
    let place = |a: &Attr| tags::rows(a).into_iter().any(placed);
    let corner = |a: &Attr| tags::rows(a).into_iter().any(rounds);
    let shadow = |a: &Attr| tags::rows(a).contains(&StyleId::BoxShadow);
    let with = |a: &Attr, value: Expr| Attr { value, ..a.clone() };
    let layers = |a: &Attr, inset: bool| {
        let value = shadows(&a.value, inset);
        (!shades_nothing(&value)).then(|| with(a, value))
    };
    let outer = attrs.iter().filter_map(|a| match a {
        a if a.name == "position" => Some(with(a, contains(&a.value))),
        a if place(a) || corner(a) => Some(a.clone()),
        a if shadow(a) => layers(a, false),
        a if a.name == "display" => Some(with(a, shown(&a.value))),
        _ => None,
    });
    let outer = outer.collect();
    let positioned = last(&attrs, "position").is_some();
    let inner = attrs.iter().filter_map(|a| match a {
        a if place(a) => None,
        a if shadow(a) => layers(a, true),
        a => Some(a.clone()),
    });
    let mut attrs: Vec<_> = inner.collect();
    if positioned {
        // The card still holds its absolutely positioned children.
        attrs.push(s("position", "relative", *span));
    }
    let card = Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs,
        children: children.clone(),
        span: *span,
        instance: *instance,
    };
    match parts(&card, &|a| a) {
        Some(parts) => scroll(parts, outer, CARD, *span, *instance),
        None => node.clone(),
    }
}

/// The layers of a card's `box-shadow` that fall inside it, or those that fall outside. A value
/// that is no text falls outside.
fn shadows(value: &Expr, inset: bool) -> Expr {
    each_value(value, &|value| match value {
        Expr::Str(text, span) => {
            let mut depth = 0;
            let layers = text.split(|c| {
                depth += i32::from(c == '(') - i32::from(c == ')');
                c == ',' && depth == 0
            });
            let kept = layers.filter(|l| l.split_whitespace().any(|word| word == "inset") == inset);
            let kept = kept.collect::<Vec<_>>().join(",");
            Expr::Str(if kept.is_empty() { "none".into() } else { kept }, *span)
        }
        Expr::None(_) => value.clone(),
        _ if inset => Expr::Str("none".into(), value.span()),
        _ => value.clone(),
    })
}

fn shades_nothing(shadow: &Expr) -> bool {
    match shadow {
        Expr::Ternary(_, then, otherwise, _) => shades_nothing(then) && shades_nothing(otherwise),
        Expr::Str(value, _) => value == "none",
        value => matches!(value, Expr::None(_)),
    }
}

/// The `position` of a card's scroll. A box that scrolls is never `static`.
fn contains(value: &Expr) -> Expr {
    each_value(value, &|value| match value {
        Expr::Str(position, _) if position != "static" => value.clone(),
        Expr::Str(..) | Expr::None(_) => Expr::Str("relative".into(), value.span()),
        _ => value.clone(),
    })
}

/// The `display` of a card's scroll: it leaves the page with the card.
fn shown(value: &Expr) -> Expr {
    each_value(value, &|value| {
        let text = |text: &str| Box::new(Expr::Str(text.into(), value.span()));
        match value {
            Expr::Str(display, _) => *text(if display == "none" { "none" } else { "flex" }),
            Expr::None(_) => *text("flex"),
            _ => {
                let hidden =
                    Expr::Binary(BinOp::Eq, value.clone().into(), text("none"), value.span());
                Expr::Ternary(hidden.into(), text("none"), text("flex"), value.span())
            }
        }
    })
}

/// `value` with `f` over each value that its conditions choose from.
fn each_value(value: &Expr, f: &dyn Fn(&Expr) -> Expr) -> Expr {
    match value {
        Expr::Ternary(cond, then, otherwise, span) => Expr::Ternary(
            cond.clone(),
            each_value(then, f).into(),
            each_value(otherwise, f).into(),
            *span,
        ),
        value => f(value),
    }
}

/// Whether a style says how a box stands in its container.
fn placed(style: StyleId) -> bool {
    use StyleId::*;
    matches!(
        style,
        MarginTop
            | MarginRight
            | MarginBottom
            | MarginLeft
            | MarginInlineStart
            | MarginInlineEnd
            | Width
            | MinWidth
            | MaxWidth
            | Height
            | MinHeight
            | MaxHeight
            | AlignSelf
            | FlexGrow
            | FlexShrink
            | FlexBasis
            | Order
            | GridColumn
            | GridRow
            | PositionType
            | Top
            | Right
            | Bottom
            | Left
            | InsetBlockStart
            | InsetBlockEnd
            | InsetInlineStart
            | InsetInlineEnd
            | ZIndex
    )
}

fn rounds(style: StyleId) -> bool {
    use StyleId::*;
    matches!(
        style,
        BorderRadiusTopLeft
            | BorderRadiusTopRight
            | BorderRadiusBottomRight
            | BorderRadiusBottomLeft
    )
}

/// Where an element stands, for `lower-delete-row`: a list's row, a
/// grouped list's section, a box of cards, or anywhere else.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum At {
    Row,
    Sections,
    Section,
    Card,
    Other,
}

impl At {
    fn row(self, tag: &str) -> bool {
        self == Self::Row || (self == Self::Section && !matches!(tag, "header" | "footer"))
    }

    fn expand<'a>(self, node: &'a Node, styles: &[StyleDecl]) -> Cow<'a, Node> {
        match node {
            Node::Element { tag, .. } if self == Self::Section && self.row(tag) => {
                let rows =
                    |attrs: &[Attr]| crate::class::rows(attrs, &crate::class::named(styles), &[]);
                let class = crate::grouped::ClassRows {
                    rows: &rows,
                    without_inherited: &|_| None,
                    inspect: false,
                    cx: None,
                    follow: crate::grouped::Follow::Never,
                };
                Cow::Owned(grouped(node, &|attrs| class.classed(attrs), &|n| {
                    crate::grouped::row(n, false, class)
                }))
            }
            Node::Element { tag, attrs, .. }
                if self == Self::Row && row_delete(tag, attrs).is_some() =>
            {
                Cow::Owned(cell(node))
            }
            Node::Element { tag, attrs, .. }
                if self == Self::Card && row_delete(tag, attrs).is_some() =>
            {
                let class = |attrs: &[Attr], fixed: &[_]| {
                    Some(
                        crate::class::rows(attrs, &crate::class::named(styles), fixed)
                            .ok()??
                            .1,
                    )
                };
                Cow::Owned(card(node, &class))
            }
            _ => Cow::Borrowed(node),
        }
    }

    fn inside(self, tag: &str, attrs: &[Attr], children: &[Node]) -> Self {
        if tag == "list" {
            match crate::grouped::style(tag, attrs) {
                Ok(Some(_)) => Self::Sections,
                Ok(None) if crate::cells::rows(tag, attrs, children, false) => Self::Row,
                Ok(None) if crate::cells::cards(tag, attrs) => Self::Card,
                _ => Self::Other,
            }
        } else if tag == "section" && self == Self::Sections {
            Self::Section
        } else if crate::cells::cards(tag, attrs) {
            Self::Card
        } else {
            Self::Other
        }
    }
}

/// Expand admitted list rows' `delete=` for the semantics embedding,
/// using the plan lowerer's swipe parts and grouped-row precedence.
/// Classes decide list admission; regions preserve the surrounding row
/// context. A `delete=` elsewhere is dropped as in plan lowering.
pub fn expand_row_deletes(view: &[Node], styles: &[StyleDecl]) -> Vec<Node> {
    fn nodes(view: &[Node], at: At, styles: &[StyleDecl]) -> Vec<Node> {
        view.iter().map(|n| node(n, at, styles)).collect()
    }
    fn node(n: &Node, at: At, styles: &[StyleDecl]) -> Node {
        match n {
            Node::Element { .. } => {
                let expanded = at.expand(n, styles);
                let Node::Element {
                    tag,
                    positional,
                    attrs,
                    children,
                    span,
                    instance,
                } = expanded.as_ref()
                else {
                    unreachable!("row expansion keeps an element")
                };
                let inside = at.inside(tag, &placing(tag, attrs, children, styles), children);
                let mut element = Node::Element {
                    tag: tag.clone(),
                    positional: positional.clone(),
                    attrs: attrs.clone(),
                    children: nodes(children, inside, styles).into(),
                    span: *span,
                    instance: *instance,
                };
                if let Node::Element { tag, attrs, .. } = &mut element {
                    if let Some(kept) = stray(tag, attrs) {
                        *attrs = kept;
                    }
                }
                element
            }
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: nodes(then, at, styles).into(),
                otherwise: nodes(otherwise, at, styles).into(),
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
                body: nodes(body, at, styles).into(),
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
                some: (some.0.clone(), nodes(&some.1, at, styles).into()),
                none: nodes(none, at, styles).into(),
                span: *span,
            },
            other => other.clone(),
        }
    }
    nodes(view, At::Other, styles)
}

/// Where the walk stands within a row a `for` repeats.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Walk {
    at: At,
    /// A `for` stands between the list or section and here, with only `if`
    /// and `match` between: an element here is a repeated row.
    repeated: bool,
    /// Inside a repeated row that says no `delete=`, outside anything that
    /// holds its own actions (a dialog, a popover, a menu, a swipe's scroll).
    advise: bool,
}

/// Who draws a row's `delete=` as a swipe, for a compilation for `target` or for no one host.
/// The other hosts refuse it.
fn swipes(target: Option<&str>) -> Option<&'static str> {
    Some(match target {
        None => "iOS, macOS and Android offer",
        Some("ios") => "iOS offers",
        Some("macos") => "macOS offers",
        Some("android") => "Android offers",
        Some(_) => return None,
    })
}

/// `lower-delete-row`: a `delete=` on an element that is no row and no card, which lowering
/// drops. Read as the expansion reads rows: a grouped list's section rows, a cell list's
/// children, a box's cards, through `if`, `for` and `match`, each list's and box's
/// attributes after its class's rows, as
/// lowering reads them (`class::rows`, over `styles`). @ref LLP 1116.021 D5 —
/// `lower-row-delete-button`: a `button destructive=true` inside the row a `for` repeats,
/// which says no `delete=`, on a host that draws the swipe. Advice, keyed on structure alone:
/// `destructive` can mean revoke, cancel or reset, so it asks rather than tells. A detail
/// screen's section is no repeated row, and an action in a row's dialog, popover, menu or swipe
/// is that surface's. A button that also invokes an element, such as a confirmation, is quiet:
/// `delete=` takes its press alone. `lower-list-section`: a `list` that would be a list of
/// cells but for its `section`s (no `appearance` and not `virtualized`) is neither form,
/// grouped or cells, and draws its rows as written: no separators, and a hand-written swipe
/// that is no row stacks its actions under the content. A windowed list's section rows, sticky
/// headers and all, are the author's (LLP 1083 D5).
pub(crate) fn unplaced(
    view: &[Node],
    styles: &[StyleDecl],
    target: Option<&str>,
    repeats: &Repeats,
) -> Vec<LowerError> {
    fn walk(
        nodes: &[Node],
        w: Walk,
        styles: &[StyleDecl],
        offer: Option<&str>,
        once: &mut Once<Walk>,
        out: &mut Vec<LowerError>,
    ) {
        if !once.first(nodes, || w) {
            return;
        }
        for node in nodes {
            match node {
                Node::Element {
                    tag, attrs, span, ..
                } => {
                    let at = w.at;
                    let row = at.row(tag);
                    let delete = row_delete(tag, attrs);
                    if let Some(a) = delete.filter(|_| !row && at != At::Card && tag != "list") {
                        out.push(LowerError {
                            id: "lower-delete-row",
                            message: "`delete=` is swipe to delete, for a row of a `list` or a card in a box whose children go down the page, and this element is neither, so it does nothing here: put it on a row of a grouped list's `section` or of a `list`, or on a child of a `column` or `scroll`. The web, Linux and Windows refuse it there (`contract vocab list-rows`)".into(),
                            span: a.span,
                        });
                    }
                    let literal = |name: &str, value: &str| {
                        attrs
                            .iter()
                            .rev()
                            .find(|a| a.name == name)
                            .is_some_and(|a| matches!(&a.value, Expr::Str(v, _) if v == value))
                    };
                    let holds_actions = tag == "dialog"
                        || attrs.iter().any(|a| a.name == "popover" || edge(a))
                        || literal("role", "menu");
                    let advise = if row {
                        w.repeated && delete.is_none() && !holds_actions
                    } else {
                        w.advise && !holds_actions
                    };
                    // Grouped-row layout precedes admission of any lists it contains.
                    let expanded = at.expand(node, styles);
                    let Node::Element {
                        tag,
                        attrs,
                        children,
                        ..
                    } = expanded.as_ref()
                    else {
                        unreachable!("row expansion keeps an element")
                    };
                    let all = placing(tag, attrs, children, styles);
                    if tag == "list" {
                        section_list(&all, children, *span, out);
                    }
                    let destructive = attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == "destructive")
                        .is_some_and(|a| matches!(a.value, Expr::Bool(true, _)));
                    let invokes = || {
                        attrs
                            .iter()
                            .any(|a| a.name == "commandfor" || a.name == "popovertarget")
                    };
                    let deletes = w.advise && !row && tag == "button" && destructive && !invokes();
                    if let Some(offer) = offer.filter(|_| deletes) {
                        out.push(LowerError {
                            id: "lower-row-delete-button",
                            message: format!("if this button deletes the row, write `delete=<its press>` on the row and {offer} it as a swipe; the web, Linux and Windows refuse `delete` (`contract vocab list-rows`)"),
                            span: *span,
                        });
                    }
                    let inside = at.inside(tag, &all, children);
                    let w = Walk {
                        at: inside,
                        repeated: false,
                        advise,
                    };
                    walk(children, w, styles, offer, once, out);
                }
                Node::Each { body, .. } => {
                    let repeated = w.repeated || matches!(w.at, At::Row | At::Section);
                    walk(body, Walk { repeated, ..w }, styles, offer, once, out)
                }
                Node::Use { children, .. } => walk(
                    children,
                    Walk {
                        at: At::Other,
                        repeated: false,
                        advise: false,
                    },
                    styles,
                    offer,
                    once,
                    out,
                ),
                node => {
                    for list in node.child_lists() {
                        walk(list, w, styles, offer, once, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let top = Walk {
        at: At::Other,
        repeated: false,
        advise: false,
    };
    walk(
        view,
        top,
        styles,
        swipes(target),
        &mut Once::new(repeats),
        &mut out,
    );
    // A component used twice is inlined twice: one warning for its source.
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|e| seen.insert((e.id, e.span)));
    out
}

/// `lower-list-section` for a `list` of the attributes `all` (its class's
/// rows first) and `children`.
fn section_list(all: &[Attr], children: &[Node], span: Span, out: &mut Vec<LowerError>) {
    let windowed =
        last(all, "virtualized").is_some_and(|a| !matches!(a.value, Expr::Bool(false, _)));
    let grouped = matches!(crate::grouped::style("list", all), Ok(Some(_)));
    if !windowed
        && crate::cells::sectioned(children)
        && crate::cells::rows("list", all, &[], grouped)
    {
        out.push(LowerError {
            id: "lower-list-section",
            message: "this `list` holds a `section` but has no `listStyle`, so it is neither a grouped list nor a list of cells: its rows are drawn as written, with none of the platform's separators or pressed-row highlight. Sections are a grouped list's: write `listStyle=\"inset-grouped\"` (`\"grouped\"`, or `\"plain\"` for a plain list's look) on the list and put each of its children in a `section`, or drop the `section` so each child of the list is a cell; rows of your own drawing say `listStyle=\"none\"` (`contract vocab list-rows`)".into(),
            span,
        });
    }
}

/// The attributes that decide what an element's children are ([`At::inside`]).
fn placing(tag: &str, attrs: &[Attr], children: &[Node], styles: &[StyleDecl]) -> Vec<Attr> {
    if tag == "list" || children.iter().any(says) {
        drawn(attrs, styles)
    } else {
        Vec::new()
    }
}

/// An element's attributes as lowering reads them: its grouped sheet,
/// class rows, then its own. A class the build refuses adds none.
fn drawn(attrs: &[Attr], styles: &[StyleDecl]) -> Vec<Attr> {
    // Only the semantics adds non-enum prop ascriptions; enum ascriptions
    // also survive the plan's expansion and must keep its admission decision.
    let attrs: Vec<Attr> = attrs
        .iter()
        .map(|a| Attr {
            value: untyped(&a.value, true),
            ..a.clone()
        })
        .collect();
    let (sheet, own) = crate::grouped::split(&attrs);
    let attrs = own.as_deref().unwrap_or(&attrs);
    let own = attrs.iter().filter(|a| a.name != "class").cloned();
    sheet
        .into_iter()
        .chain(crate::class::classed(attrs, styles))
        .chain(own)
        .collect()
}

/// An element's attributes without a `delete=` that is no row's, card's or list's,
/// which `lower-delete-row` names; `None` when it has none.
pub(crate) fn stray(tag: &str, attrs: &[Attr]) -> Option<Vec<Attr>> {
    // `-exact-row-look` speaks only to a grouped list's row (`grouped::row`), which took it out.
    let gone =
        |a: &Attr| a.name == "delete" && tag != "list" || a.name == crate::row_look::ROW_LOOK;
    attrs
        .iter()
        .any(gone)
        .then(|| attrs.iter().filter(|a| !gone(a)).cloned().collect())
}
