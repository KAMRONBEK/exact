//! The iOS navigation bar needs both a router and a keyed screen inside a navigation root.

use super::nested_header::WRAPPERS;
use super::width::{last, rows};
use super::{computed, has, literal};
use crate::repeats::{Once, Repeats};
use crate::{routes::NavPlace, LowerError};
use contract_syntax::{Attr, Expr, Node, StyleDecl};
use contract_types::Checked;

/// `repeats` are those of `view`.
pub(super) fn check(
    checked: &Checked<'_>,
    view: &[Node],
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let keyed = has_route(view, &NavPlace::Outside, true, &mut Once::new(repeats));
    if keyed && checked.file.routes.is_some() {
        return;
    }
    let styles = &checked.file.styles;
    let mut at = view;
    while let Some(
        node @ Node::Element {
            tag,
            attrs,
            children,
            ..
        },
    ) = super::after_metadata(at).first()
    {
        if has(attrs, "popover") {
            return;
        }
        let Some(rows) = rows(attrs, styles) else {
            return;
        };
        if none_or_computed(&rows, "display") {
            return;
        }
        if tag == "header" {
            if !none_or_computed(&rows, "appearance") && headings(children, &[]) == Some(1) {
                let repair = match (checked.file.routes.is_some(), keyed) {
                    (false, true) => "The root and screen have keys, but the app declares no `routes`. Add a `routes nav` declaration with a home route and use its entry id for the screen's `navigationKey`.",
                    (false, false) => "Declare `routes nav` with a home route. Make the first element a navigation root holding a separately keyed screen (both have `navigationKey`), with the header as the screen's first child.",
                    (true, _) => "Make the first element a navigation root holding a separately keyed screen (both have `navigationKey`), with the header as the screen's first child.",
                };
                out.push(LowerError {
                    id: "lower-header-routeless",
                    message: format!("on iOS this `header` stays in the page. {repair} To keep the header in the page, set `appearance=\"none\"` on it (`contract vocab navigation-stack`)"),
                    span: node.span(),
                });
            }
            return;
        }
        if !WRAPPERS.contains(&tag.as_str()) {
            return;
        }
        at = children;
    }
}

// A route in any branch counts, including one that is initially hidden.
fn has_route(
    nodes: &[Node],
    place: &NavPlace,
    first_root: bool,
    once: &mut Once<(String, bool)>,
) -> bool {
    // The same list in the same place had no route.
    if !once.first(nodes, || (format!("{place:?}"), first_root)) {
        return false;
    }
    nodes.iter().enumerate().any(|(index, node)| match node {
        Node::Element {
            tag,
            attrs,
            children,
            span,
            ..
        } => {
            let Ok(next) = place.enter(first_root && index == 0, tag, attrs, children, *span)
            else {
                return false;
            };
            place.is_route(attrs) || has_route(children, &next, false, once)
        }
        Node::Use { .. } | Node::Children { .. } => false,
        node => node
            .child_lists()
            .into_iter()
            .any(|list| has_route(list, place, false, once)),
    })
}

pub(super) fn none_or_computed(rows: &[&Attr], name: &str) -> bool {
    match last(rows, name).map(|a| &a.value) {
        Some(Expr::Str(value, _)) => value == "none",
        Some(_) => true,
        None => false,
    }
}

// A branch with differing counts or a computed display or role can make
// the heading count uncertain. A class that hides a heading counts only with `styles`.
// Dialogs and popovers belong to the top layer, not to the bar.
pub(super) fn headings(nodes: &[Node], styles: &[StyleDecl]) -> Option<usize> {
    let mut count = 0;
    for node in nodes {
        let (tag, attrs, children) = match node {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => (tag, attrs, children),
            Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. } => {
                let mut arms = node.child_lists().map(|arm| headings(arm, styles));
                let first = arms.next()??;
                if arms.any(|arm| arm != Some(first)) {
                    return None;
                }
                count += first;
                continue;
            }
            Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                count += headings(body, styles)?;
                continue;
            }
            Node::Each { body, .. } if headings(body, styles) == Some(0) => continue,
            _ => return None,
        };
        let styled = has(attrs, "class")
            .then(|| super::styled_attrs(tag, attrs, styles))
            .flatten();
        let attrs = styled.as_ref().unwrap_or(attrs);
        if literal(attrs, "display") == Some("none") || tag == "dialog" || has(attrs, "popover") {
            continue;
        }
        let found = if tag == "text" && computed(attrs, "role") {
            None
        } else if super::bar_heading(tag, attrs) {
            Some(1)
        } else if literal(attrs, "role") == Some("tablist") {
            Some(0)
        } else {
            headings(children, styles)
        };
        // Styles cannot supply a role. Unknown presentation cannot change
        // the heading count of a subtree that cannot contain a heading.
        if found == Some(0) {
            continue;
        }
        if computed(attrs, "display") || computed(attrs, "role") {
            return None;
        }
        count += found?;
    }
    Some(count)
}
