//! `Count` of `exact:content` (LLP 1084 D4): how many wait behind a link in a grouped list.
//! It is an accessory of the row, before the chevron. It is never the row's value, so the row
//! keeps its implied chevron, and the title is cut before the count loses a digit.

use super::{actions, cell, hidden, n, s};
use crate::repeats::Repeats;
use crate::{class::classed, row_look::ROW_LOOK, swipe_rows, warnings::class_rows, LowerError};
use contract_syntax::{platform_view, Attr, Expanded, Expr, File, Node, Span, StyleDecl};
use exact_plan::page::PLATFORMS;
use std::cell::RefCell;
use std::collections::BTreeMap;

fn look(node: &Node) -> Option<&Expr> {
    let Node::Element { tag, attrs, .. } = node else {
        return None;
    };
    if tag != "text" {
        return None;
    }
    let mut value = &attrs.iter().find(|a| a.name == ROW_LOOK)?.value;
    while let Expr::Typed(inner, ..) = value {
        value = inner;
    }
    Some(value)
}

fn prominence(node: &Node) -> Option<&str> {
    let Expr::Str(value, _) = look(node)? else {
        return None;
    };
    match value.as_str() {
        "count" | "standard" | "increased" | "decreased" => Some(value),
        _ => None,
    }
}

/// The text that `Count` draws.
pub(crate) fn text(node: &Node) -> bool {
    prominence(node).is_some()
}

/// Whether `node` is a count, or a condition or `match` between one and nothing.
pub(super) fn is(node: &Node) -> bool {
    if !matches!(
        node,
        Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. }
    ) {
        return text(node);
    }
    let arms = node.child_lists().map(|arm| {
        let mut shown = arm.iter().filter(|c| !hidden(c));
        let first = shown.next();
        (first, first.is_none_or(is) && shown.next().is_none())
    });
    let arms: Vec<_> = arms.collect();
    arms.iter().all(|arm| arm.1) && arms.iter().any(|arm| arm.0.is_some())
}

/// Keeps a title on one line, cut where the count needs the room.
pub(super) fn cut(span: Span) -> [Attr; 3] {
    [
        s("white-space", "nowrap", span),
        s("overflow", "hidden", span),
        s("text-overflow", "ellipsis", span),
    ]
}

/// A count (`is`) as the badge that `host` draws in its sidebar, for a host that has one. Its
/// height is in the `em` of its digits, so it grows with the text size.
pub(super) fn badge(node: &Node, host: Option<&str>) -> Option<Node> {
    if !matches!(node, Node::Element { .. }) {
        if !is(node) {
            return None;
        }
        let mut choice = node.clone();
        let mut changed = false;
        for part in choice.child_lists_mut().flatten() {
            if let Some(arm) = badge(part, host) {
                *part = arm;
                changed = true;
            }
        }
        return changed.then_some(choice);
    }
    // The digits' size, the badge's height, its padding, and its ink and fill.
    let (size, height, padding, ink, fill) = match (host, prominence(node)?) {
        (_, "decreased") => return None,
        // The `.indicator` of libadwaita's AdwViewSwitcherSidebar. Its fill is the row's text
        // colour at 40 %, which is 80 % black in a light window.
        (Some("linux"), _) => (
            "0.8333em",
            "1.6em",
            6.0,
            "#ffffff",
            "light-dark(rgb(0 0 6 / 0.32), rgb(255 255 255 / 0.4))",
        ),
        // WinUI's InfoBadge has digits of 11 and a height of 16 beside a title of any size.
        (Some("windows"), _) => (
            "0.6875rem",
            "1.4545em",
            4.0,
            "AccentColorText",
            "AccentColor",
        ),
        (Some("ios"), "increased") => ("0.8824em", "1.3333em", 5.0, "#ffffff", "-exact-system-red"),
        (Some("macos"), "increased") => {
            ("0.8462em", "1.5455em", 5.0, "#ffffff", "-exact-system-red")
        }
        (_, "increased") => ("0.875em", "1.5em", 5.0, "AccentColorText", "AccentColor"),
        _ => return None,
    };
    let mut badge = node.clone();
    let Node::Element { attrs, span, .. } = &mut badge else {
        return None;
    };
    let at = *span;
    attrs.retain(|a| a.name != "color");
    attrs.extend([
        s("color", ink, at),
        s("background-color", fill, at),
        s("font-size", size, at),
        s("height", height, at),
        s("line-height", height, at),
        s("min-width", height, at),
        s("box-sizing", "border-box", at),
        n("padding-left", padding, at),
        n("padding-right", padding, at),
        n("border-radius", 999.0, at),
        // A host is told only of an alignment that is written.
        Attr {
            written: true,
            ..s("text-align", "center", at)
        },
    ]);
    if host == Some("linux") {
        attrs.push(n("font-weight", 700.0, at));
    }
    Some(badge)
}

/// Each `Count` that is not the last part of a link's row, at its call. An arm of
/// `exactPage().platform` counts only on the hosts that show it. Without a `host` the place
/// must be right on each of them.
pub(crate) fn refusals(
    ex: &Expanded,
    repeats: &Repeats,
    file: &File,
    host: Option<&str>,
) -> Vec<LowerError> {
    if !repeats.walk(&ex.root.view).any(|node| look(node).is_some()) {
        return Vec::new();
    }
    let hosts = host.as_ref().map_or(&PLATFORMS[..], std::slice::from_ref);
    let mut out: Vec<LowerError> = Vec::new();
    for host in hosts {
        let view = platform_view(file, &ex.root, host, &PLATFORMS);
        for node in Node::walk(&view) {
            let Node::Element { instance, .. } = node else {
                continue;
            };
            let Some(value) = look(node) else { continue };
            if matches!(value, Expr::Str(..))
                || ex.instances[*instance as usize].component != "Count"
            {
                continue;
            }
            let span = value.span();
            if !out.iter().any(|error| error.span == span) {
                out.push(LowerError {
                    id: "lower-count",
                    message: "Write Count prominence as a literal, `\"increased\"` or `\"decreased\"`, or omit it. To change it, choose between calls with `if`.".into(),
                    span,
                });
            }
        }
        let mut found = BTreeMap::new();
        walk(&view, At::Page, &file.styles, &mut found);
        for (instance, placed) in found {
            let span = ex.instances[instance as usize].call;
            if placed || out.iter().any(|refused| refused.span == span) {
                continue;
            }
            out.push(LowerError {
                id: "lower-count",
                message: "Put `Count` directly in a `link` that is a row of a `list` with a grouped `listStyle`, after the title. Only `image \"symbol:forward-chevron\"` can follow it. Elsewhere write a `text`.".into(),
                span,
            });
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum At {
    Page,
    Sections,
    Rows,
}

/// Collects each count's instance, and whether its place is right.
fn walk(nodes: &[Node], at: At, styles: &[StyleDecl], found: &mut BTreeMap<u32, bool>) {
    for node in nodes {
        let Node::Element {
            tag,
            attrs,
            children,
            instance,
            ..
        } = node
        else {
            for list in node.child_lists() {
                walk(list, at, styles, found);
            }
            continue;
        };
        if text(node) {
            found.entry(*instance).or_insert(false);
        }
        let rows = || class_rows(attrs, styles);
        let inside = match tag.as_str() {
            "list" if matches!(super::style(tag, &rows()), Ok(Some(_))) => At::Sections,
            "section" if at == At::Sections => At::Rows,
            _ => At::Page,
        };
        let row = at == At::Rows && tag == "link" && cell::own_layout(&rows()).is_none();
        match placed(children).filter(|_| row) {
            Some(count) => {
                let counts = Node::walk(std::slice::from_ref(count)).filter(|n| text(n));
                found.extend(counts.filter_map(|n| match n {
                    Node::Element { instance, .. } => Some((*instance, true)),
                    _ => None,
                }));
                let others = children.iter().filter(|c| !std::ptr::eq(*c, count));
                others.for_each(|c| walk(std::slice::from_ref(c), inside, styles, found));
            }
            None => walk(children, inside, styles, found),
        }
        if at == At::Rows {
            // The link that a hand-written swipe holds is the row.
            let content = RefCell::new(Vec::new());
            swipe_rows::written(node, &|attrs| classed(attrs, styles), &|row| {
                content.borrow_mut().push(row.clone());
                row.clone()
            });
            walk(&content.into_inner(), at, styles, found);
        }
    }
}

/// The count after the title in a link's row, where only a chevron follows it.
fn placed(children: &[Node]) -> Option<&Node> {
    let shown: Vec<&Node> = children.iter().filter(|c| !hidden(c)).collect();
    match shown.as_slice() {
        [_, .., count, last] if is(count) && actions::ends_in(last, &actions::chevron(None)) => {
            Some(count)
        }
        [_, .., count] if is(count) => Some(count),
        _ => None,
    }
}
