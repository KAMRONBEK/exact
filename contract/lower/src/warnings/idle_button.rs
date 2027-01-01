//! `lower-idle-button`: a `button` that nothing happens to when a person presses it.
//!
//! A button acts by a handler, by the id of what it opens, or through an element around it that
//! hears the press. In a dialog, a menu or a popover, a button without an action is the one that
//! only closes it.

use super::{has, literal};
use crate::repeats::Once;
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node};

/// What lets a button act without a handler. A tab shows the panel of its `aria-controls`, a
/// member of a composite widget follows the widget's keys, and the page's own JavaScript can
/// listen to a button with an `id` or a `data-` attribute. A grip is dragged, not pressed.
const ACTS: [&str; 13] = [
    "id",
    "role",
    "aria-controls",
    "popovertarget",
    "commandfor",
    "interestfor",
    "contextPopover",
    "-exact-menu",
    "app-region",
    "hatch",
    "reorderFor",
    "heightDragFor",
    "transformDragFor",
];

pub(super) fn check(nodes: &[Node], once: &mut Once, out: &mut Vec<LowerError>) {
    if !once.first(nodes, || ()) {
        return;
    }
    for node in nodes {
        let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = node
        else {
            node.child_lists().for_each(|list| check(list, once, out));
            continue;
        };
        // Once for its source. The repair of another warning can also take the button away.
        let named = |out: &[LowerError]| out.iter().any(|w| w.span == node.span());
        if tag == "button" && !acts(attrs) && !named(out) {
            out.push(LowerError {
                id: "lower-idle-button",
                message: "a press on this `button` does nothing. Give it `press=` with an action, or `commandfor` or `popovertarget` with the `id` of what it opens. To go to a route, write `link` with `href`. For words that nobody presses, write `text`. While it cannot act, write `disabled=true`".into(),
                span: node.span(),
            });
        }
        if !carries(tag, attrs) {
            check(children, once, out);
        }
    }
}

fn acts(attrs: &[Attr]) -> bool {
    let off = |a: &Attr| a.name == "disabled" && matches!(a.value, Expr::Bool(true, _));
    // `onClick` is refused with its own repair.
    let hears = |a: &Attr| {
        ["on", "data-"]
            .iter()
            .any(|start| a.name.starts_with(start))
            || contract_types::is_handler(&a.name, &a.value)
    };
    attrs.iter().any(|a| hears(a) || off(a)) || ACTS.iter().any(|name| has(attrs, name))
}

/// Whether an element can act for the buttons in it.
fn carries(tag: &str, attrs: &[Attr]) -> bool {
    let hears =
        |a: &Attr| a.name.starts_with("pointer") || matches!(&*a.name, "press" | "dblclick");
    tag == "dialog"
        || has(attrs, "popover")
        || literal(attrs, "role")
            .is_some_and(|role| role.contains("dialog") || role.contains("menu"))
        || attrs.iter().any(hears)
}
