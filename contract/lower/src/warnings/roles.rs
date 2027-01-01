//! What a button or a role promises a person and VoiceOver, and the
//! element does not keep (LLP 1116.004 D4): a button in a button, and a
//! dialog's role on a box; and a heading's level with no heading (LLP
//! 1115.000 D12.5), and a bar with only one tab. A control with no name is
//! refused (`names.rs`).

use super::{calls::Calls, computed, has, literal};
use crate::repeats::{Known, Once, Repeats};
use crate::LowerError;
use contract_syntax::{Attr, Component, Expr, Node, Span, VisitSpans};
use std::collections::{BTreeMap, BTreeSet};

fn elements<'a>(nodes: &'a [Node], once: &mut Once, visit: &mut impl FnMut(&'a [Attr], Span)) {
    if !once.first(nodes, || ()) {
        return;
    }
    for node in nodes {
        match node {
            Node::Element {
                attrs,
                children,
                span,
                ..
            } => {
                visit(attrs, *span);
                elements(children, once, visit);
            }
            Node::Use { .. } | Node::Children { .. } => {}
            other => {
                for list in other.child_lists() {
                    elements(list, once, visit);
                }
            }
        }
    }
}

/// The `aria-controls` the program writes (LLP 1166.000 D5), over the
/// expanded root, so a field in one file names a group in a component of
/// another and a literal a use passes through a prop is read: each id it can
/// evaluate to, with the element that writes it, and each one not a string
/// literal, without its source positions.
pub(super) struct Controlled<'a> {
    ids: BTreeSet<(Span, &'a str)>,
    exprs: Vec<(Span, Expr)>,
}

pub(super) fn controlled<'a>(view: &'a [Node], repeats: &Repeats) -> Controlled<'a> {
    let mut out = Controlled {
        ids: BTreeSet::new(),
        exprs: Vec::new(),
    };
    elements(view, &mut Once::new(repeats), &mut |attrs, span| {
        let Some(value) = attrs.iter().rev().find(|a| a.name == "aria-controls") else {
            return;
        };
        let mut ids = Vec::new();
        results(&value.value, &mut ids);
        out.ids.extend(ids.into_iter().map(|id| (span, id)));
        if !matches!(value.value, Expr::Str(..)) {
            out.exprs.push((span, unplaced(&value.value)));
        }
    });
    out
}

/// The ids a written `aria-controls` can name: the string literals it can
/// evaluate to, through `?:`, `match` and `let` (as `crate::roles` reads a
/// computed role), each an ARIA id list.
fn results<'a>(value: &'a Expr, out: &mut Vec<&'a str>) {
    match value {
        Expr::Ternary(_, yes, no, _)
        | Expr::Match {
            some: yes,
            none: no,
            ..
        } => {
            results(yes, out);
            results(no, out);
        }
        Expr::Let { body, .. } => results(body, out),
        Expr::Str(text, _) => out.extend(text.split_ascii_whitespace()),
        _ => {}
    }
}

/// An expression without its source positions, to compare with another.
fn unplaced(value: &Expr) -> Expr {
    let mut value = value.clone();
    value.visit_spans(&mut |span| *span = Span::default());
    value
}

/// Whether `nodes` hold a `keydown` or `keycapture` handler that can move the focus in the group
/// around them, through `if`, `for` and `match`. A text field handles its own editing keys, unless
/// `aria-activedescendant` says that the focus stays in it while it moves through the group. The
/// check runs on the expanded root, where a use and a slot's fill are already inlined; one met
/// unexpanded is given the benefit of the doubt, as what it holds may handle the keys.
fn keyed(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element {
            tag,
            attrs,
            children,
            ..
        } => {
            let field = matches!(
                super::names::kind(tag, attrs),
                Some(("text field" | "textbox" | "searchbox", _))
            );
            (!field || has(attrs, "aria-activedescendant"))
                && (has(attrs, "keydown") || has(attrs, "keycapture"))
                || keyed(children)
        }
        Node::Use { .. } | Node::Children { .. } => true,
        other => other.child_lists().any(keyed),
    })
}

/// Whether the app leaves the keys of a composite widget to Exact (LLP 1166.000 D5).
/// A group another element names is a field's popup, whose keys the field handles: its
/// literal `id` is among the ids an `aria-controls` can evaluate to, or its computed `id`
/// is written as some `aria-controls` is.
fn unkeyed(attrs: &[Attr], children: &[Node], span: Span, controlled: &Controlled<'_>) -> bool {
    let named = attrs
        .iter()
        .rev()
        .find(|a| a.name == "id")
        .is_some_and(|id| match &id.value {
            Expr::Str(id, _) => (controlled.ids.iter()).any(|(site, to)| *site != span && to == id),
            id => {
                let id = unplaced(id);
                (controlled.exprs.iter()).any(|(site, written)| *site != span && *written == id)
            }
        });
    !(named || has(attrs, "keydown") || has(attrs, "keycapture") || keyed(children))
}

/// Which elements the keys of a group can focus.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Any,
    /// A button, or an element with `press`.
    Press,
    /// As `Press`, without a text: a text with `press` is no control on Linux.
    PressBox,
}

/// Whether an element under `nodes` has, or may have, the role `member`. A table row counts as a
/// row, and so does a fallback list that starts with it. The other roles match as written.
fn may_hold(nodes: &[Node], member: &str, takes: Takes, roots: bool) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element {
            tag,
            attrs,
            children,
            ..
        } => {
            let matches = tag == "tr" && member == "row"
                || computed(attrs, "role")
                || literal(attrs, "role").is_some_and(|role| {
                    role == member || member == "row" && crate::roles::applied(role) == Some("row")
                });
            let focuses = takes == Takes::Any
                || tag == "button"
                || has(attrs, "press") && !(takes == Takes::PressBox && tag == "text");
            matches && focuses || !roots && may_hold(children, member, takes, false)
        }
        Node::Use { .. } | Node::Children { .. } => true,
        other => other
            .child_lists()
            .any(|nodes| may_hold(nodes, member, takes, roots)),
    })
}

/// Composite widget roles whose keyboard behavior an author must supply. The generated
/// table removes roles with built-in keys: the kernel matches its rows to the written role
/// exactly, as the web host's `[role="tablist"]` selectors do, so `role="Tablist"` or a
/// fallback list gets no keys and is warned of.
pub(super) fn keys(
    attrs: &[Attr],
    children: &[Node],
    span: Span,
    controlled: &Controlled<'_>,
    host: Option<&str>,
) -> Option<LowerError> {
    const COMPOSITES: &[&str] = &[
        "radiogroup",
        "tablist",
        "menu",
        "listbox",
        "tree",
        "treegrid",
        "grid",
        "toolbar",
        "menubar",
    ];
    let written = literal(attrs, "role")?;
    let role = crate::roles::applied(written)?;
    let has_keys = |role: &str| {
        exact_kernel_style::ROLE_KEYS
            .iter()
            .any(|row| row.role == role)
    };
    let choice = matches!(written, "listbox" | "tree");
    let virtualized =
        (attrs.iter()).any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _)));
    let on_web = choice
        && host == Some("web")
        && (written == "listbox" || !virtualized)
        && !has(attrs, "aria-activedescendant");
    let member = if written == "tree" {
        "treeitem"
    } else {
        "option"
    };
    let on_native = choice
        && matches!(
            host,
            Some("macos" | "ios" | "linux" | "windows" | "android")
        )
        && !has(attrs, "aria-activedescendant");
    let takes = match host {
        Some("linux") => Takes::PressBox,
        _ if on_native => Takes::Press,
        _ => Takes::Any,
    };
    let roots = on_native
        && virtualized
        && !(written == "listbox" && matches!(host, Some("linux" | "windows")));
    if (on_web || on_native) && may_hold(children, member, takes, roots) {
        return None;
    }
    let supplied = has_keys(written);
    if !COMPOSITES.contains(&role)
        || supplied && (role != "grid" || may_hold(children, "row", Takes::Any, false))
        || role == "toolbar" && has(attrs, "toolbarPlacement")
        || !unkeyed(attrs, children, span, controlled)
    {
        return None;
    }
    let message = if supplied {
        r#"this `role="grid"` holds no `role="row"`, so the arrows do nothing. Put each line of cells in a `row role="row"`, and give a cell the role `gridcell`, `columnheader` or `rowheader`"#.into()
    } else if on_native {
        format!(
            "This `role=\"{written}\"` has no focusable `{member}` on {}. Make each item a button with that role, or give a box the role and a `press` action.",
            host.unwrap()
        )
    } else if on_web {
        format!(
            "this `role=\"{written}\"` holds no `role=\"{member}\"`, so the arrows do nothing. Give each item the role `{member}`"
        )
    } else {
        let where_on = host
            .filter(|_| choice)
            .map_or(String::new(), |h| format!(" on {h}"));
        let exactly = if has_keys(role) {
            format!("; or write `role=\"{role}\"`, in lower case and alone, for the keys Exact supplies")
        } else {
            ".".into()
        };
        format!(
            "Exact supplies no keys for `role=\"{written}\"`{where_on}: the arrows do nothing. Give the group one Tab stop (a `tabindex=0` that follows the active member, or `aria-activedescendant` on the group) and write the keys in a `keydown` action{exactly}"
        )
    };
    Some(LowerError {
        id: "lower-role-keys",
        message,
        span,
    })
}

/// `lower-nested-button`: a `button` inside a `button`, at the inner one. HTML allows
/// no interactive content in a button (HTML § 4.10.6). Every host gives a press to the
/// innermost button alone, but the outer button's accessible name takes in the inner
/// one's words: the web reads a row labelled "Note" with a nested "Listen" button as
/// "Note Listen".
pub(super) struct NestedButtons<'a> {
    calls: &'a Calls<'a>,
    /// What a list that several places hold has in it.
    lists: Known<'a, (), Inner>,
    /// What the body of a component holds.
    bodies: BTreeMap<&'a str, Inner>,
    /// Whether a component draws its children in a button, before any other button there.
    around: BTreeMap<&'a str, bool>,
    seen: BTreeSet<Span>,
}

/// The first `button` among some nodes, and whether the `children` of a component come before it.
#[derive(Clone, Copy, Default)]
struct Inner {
    button: Option<Span>,
    children: bool,
}

impl<'a> NestedButtons<'a> {
    /// `repeats` are those of the view whose nodes are checked.
    pub(super) fn new(calls: &'a Calls<'a>, repeats: &'a Repeats) -> Self {
        NestedButtons {
            calls,
            lists: Known::new(repeats),
            bodies: BTreeMap::new(),
            around: BTreeMap::new(),
            seen: BTreeSet::new(),
        }
    }

    /// The inner button that `node` puts into another: a button by what it holds, and a call by
    /// a component that draws its children in a button.
    pub(super) fn check(&mut self, node: &'a Node) -> Option<LowerError> {
        let inner = match node {
            Node::Element { tag, children, .. } if tag == "button" => self.inner(children),
            node => {
                let (component, fill) = self.calls.read(node)?;
                (self.around(component).then(|| self.inner(fill))).unwrap_or_default()
            }
        };
        let span = inner.button.filter(|span| self.seen.insert(*span))?;
        Some(LowerError {
            id: "lower-nested-button",
            message: "this `button` is inside another `button`. A press on it is its own (the outer one does not hear it, on every host), but the outer button's accessible name reads this one's words with its own, and HTML allows no button in a button. Put the two side by side: a `row` holding the outer's content as one `button` (`flex=1`) and this one after it, as a table cell holds its accessory button".into(),
            span,
        })
    }

    /// Reads through `if`, `for`, `match` and calls.
    fn inner(&mut self, nodes: &'a [Node]) -> Inner {
        let key = self.lists.key(nodes, || ());
        if let Some(known) = self.lists.get(&key) {
            return known;
        }
        let mut found = Inner::default();
        for node in nodes {
            let next = match node {
                Node::Element { tag, span, .. } if tag == "button" => Inner {
                    button: Some(*span),
                    children: false,
                },
                Node::Children { .. } => Inner {
                    button: None,
                    children: true,
                },
                Node::Use { .. } => match self.calls.read(node) {
                    Some((component, fill)) => self.call(component, fill),
                    None => Inner::default(),
                },
                node => {
                    let lists = node.child_lists().into_iter();
                    lists.fold(Inner::default(), |found, list| match found.button {
                        Some(_) => found,
                        None => found.then(self.inner(list)),
                    })
                }
            };
            found = found.then(next);
            if found.button.is_some() {
                break;
            }
        }
        self.lists.set(key, found);
        found
    }

    fn call(&mut self, component: &'a Component, fill: &'a [Node]) -> Inner {
        let name = component.name.as_str();
        let body = match self.bodies.get(name) {
            Some(body) => *body,
            None => {
                let body = self.inner(&component.view);
                self.bodies.insert(name, body);
                body
            }
        };
        if !body.children {
            return body;
        }
        let fill = self.inner(fill);
        Inner {
            button: fill.button.or(body.button),
            children: fill.children,
        }
    }

    fn around(&mut self, component: &'a Component) -> bool {
        let name = component.name.as_str();
        if let Some(&known) = self.around.get(name) {
            return known;
        }
        let around = Node::walk(&component.view).any(|node| match node {
            Node::Element { tag, children, .. } => tag == "button" && self.inner(children).children,
            node => (self.calls.read(node))
                .is_some_and(|(called, fill)| self.around(called) && self.inner(fill).children),
        });
        self.around.insert(name, around);
        around
    }
}

impl Inner {
    /// What nodes that hold `self` and then `next` hold.
    fn then(self, next: Inner) -> Inner {
        Inner {
            button: next.button,
            children: self.children || next.children,
        }
    }
}

/// `lower-dialog-role`: `role="dialog"` or `role="alertdialog"` on an
/// element that is not a `dialog` (LLP 1116.004 D4). The role is a label:
/// the box is drawn as written, with no Escape, no focus kept inside and
/// no iOS sheet (`column role="dialog" aria-modal=true`). A popover (light dismiss and Escape; with
/// `alertdialog`, the native confirmation) and a route the router
/// presents (`navigationPresentation`) are dialogs already; a computed
/// role is the benefit of the doubt.
pub(super) fn dialog_role(tag: &str, attrs: &[Attr], span: Span) -> Option<LowerError> {
    if tag == "dialog"
        || computed(attrs, "role")
        || has(attrs, "popover")
        || has(attrs, "navigationPresentation")
    {
        return None;
    }
    let role = literal(attrs, "role").filter(|r| matches!(*r, "dialog" | "alertdialog"))?;
    Some(LowerError {
        id: "lower-dialog-role",
        message: format!(
            "`role=\"{role}\"` on a `{tag}` names a dialog without making one: the box is drawn as written, with no Escape, no focus kept inside it (Tab reaches the page behind) and no iOS sheet. A modal you lay out (a form, an editor) is a sheet, a route with `navigationPresentation=\"modal\"`: UIKit's sheet on iOS, closed by Escape on the web, the page under it inert. A confirmation of text and buttons is `dialog role=\"alertdialog\"`, opened with `showModal(id)` (`contract vocab navigation-stack`)"
        ),
        span,
    })
}

/// `lower-level-without-heading`: an `aria-level` on an element that
/// writes no `role` (LLP 1115.000 D12.5). A level alone is not a heading:
/// no host tells assistive technology it is one (`Props::heading`),
/// lowering gives it no heading style (`heading_style` reads the role), and
/// the iOS navigation bar does not take it for the route's title, so a
/// header written `text "Inbox" aria-level=1` is body text under an
/// untitled bar. `treeitem`, `row` and `listitem` take a level of their
/// own, so any written role is left alone; a computed one is the benefit of
/// the doubt.
pub(super) fn level_without_heading(tag: &str, attrs: &[Attr]) -> Option<LowerError> {
    let span = attrs.iter().find(|attr| attr.name == "aria-level")?.span;
    if has(attrs, "role") {
        return None;
    }
    Some(LowerError {
        id: "lower-level-without-heading",
        message: format!(
            "`aria-level` on a `{tag}` with no `role=\"heading\"` does not make a heading: a screen reader is not told it is one on any platform, it gets no heading style, and the iOS navigation bar does not take it for the screen's title. Write the role beside it: `text \"Results\" role=\"heading\" aria-level=2`"
        ),
        span,
    })
}
