//! `lower-idle-button`: a `button` that nothing happens to when a person presses it.
//!
//! A button acts by a handler, by the id of what it opens, or through an element around it that
//! hears the press. In a dialog, a menu or a popover, a button without an action is the one that
//! only closes it. A `command` acts on the element of `commandfor` alone, wherever the button is.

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

const IDLE: &str = "a press on this `button` does nothing. Give it `press=` with an action, or `commandfor` or `popovertarget` with the `id` of what it opens. To go to a route, write `link` with `href`. For words that nobody presses, write `text`. While it cannot act, write `disabled=true`";
const UNAIMED: &str = "the `command` of this `button` does nothing without `commandfor`, also in the `dialog` or popover that it is for. Add `commandfor` with the `id` of that element, as in `commandfor=\"sheet\" command=\"close\"`";

pub(super) fn check(nodes: &[Node], once: &mut Once<bool>, out: &mut Vec<LowerError>) {
    below(nodes, false, once, out);
}

/// `carried` says that an element around `nodes` can act for the buttons in it.
fn below(nodes: &[Node], carried: bool, once: &mut Once<bool>, out: &mut Vec<LowerError>) {
    if !once.first(nodes, || carried) {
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
            (node.child_lists()).for_each(|list| below(list, carried, once, out));
            continue;
        };
        let message = if tag != "button" {
            None
        } else if has(attrs, "command") && !has(attrs, "commandfor") {
            Some(UNAIMED)
        } else {
            (!carried && !acts(attrs)).then_some(IDLE)
        };
        // Once for its source. The repair of another warning can also take the button away.
        if let Some(message) = message.filter(|_| out.iter().all(|w| w.span != node.span())) {
            out.push(LowerError {
                id: "lower-idle-button",
                message: message.into(),
                span: node.span(),
            });
        }
        below(children, carried || carries(tag, attrs), once, out);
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
