//! `lower-shared-twice`: two elements that are on the screen together have one literal
//! `sharedElement` name. Neither holds the name then, so neither moves (LLP 1013.000 D1).
//!
//! Only what is certain is named: the elements are in one arm, row or screen, and nothing
//! between them can hide one alone. The arms of a choice and two screens share a name on
//! purpose, and a computed name can be a different one in each row. What `display="none"` always
//! hides is not read.

use super::{has, literal, width};
use crate::repeats::{Known, Repeats};
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};
use std::collections::BTreeMap;

pub(super) fn check(
    view: &[Node],
    styles: &[StyleDecl],
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let mut names = Names {
        styles,
        named: Known::new(repeats),
        groups: 0,
        held: BTreeMap::new(),
    };
    if !names.names(view) {
        return;
    }
    names.read(view, 0);
    for ((_, name), at) in names.held {
        let [first, others @ ..] = at.as_slice() else {
            continue;
        };
        let mut elsewhere: Vec<_> = others
            .iter()
            .filter(|at| {
                (at.source_id, at.line, at.col) != (first.source_id, first.line, first.col)
            })
            .map(|at| match at.source_id == first.source_id {
                true => format!("line {}", at.line),
                false => format!("line {} of another file", at.line),
            })
            .collect();
        elsewhere.dedup();
        let twin = match elsewhere.as_slice() {
            [] if others.is_empty() => continue,
            [] => "is on the screen more than once, because its component is".into(),
            lines => format!("is also on the element at {}", lines.join(" and ")),
        };
        out.push(LowerError {
            id: "lower-shared-twice",
            message: format!(
                "`sharedElement=\"{name}\"` {twin}, and they show together. A name moves only while one element on the screen has it, so none of them moves. Give each its own name, or show one at a time"
            ),
            span: *first,
        });
    }
}

struct Names<'a> {
    styles: &'a [StyleDecl],
    /// Whether a list that several places hold has a name. Each place is a group of its own.
    named: Known<'a, (), bool>,
    /// The groups so far. The elements of one group are on the screen together.
    groups: u32,
    held: BTreeMap<(u32, &'a str), Vec<Span>>,
}

impl<'a> Names<'a> {
    fn group(&mut self) -> u32 {
        self.groups += 1;
        self.groups
    }

    fn read(&mut self, nodes: &'a [Node], group: u32) {
        for node in nodes {
            match node {
                Node::Element { attrs, .. } if never_shown(attrs, self.styles) => {}
                Node::Element { tag, attrs, .. } => {
                    let group = match alone(tag, attrs, self.styles) {
                        true => self.group(),
                        false => group,
                    };
                    let shared = attrs.iter().rfind(|a| a.name == "sharedElement");
                    if let Some(Expr::Str(name, at)) = shared.map(|a| &a.value) {
                        if !name.is_empty() {
                            self.held.entry((group, name)).or_default().push(*at);
                        }
                    }
                    self.read_lists(node, |_| group);
                }
                Node::Let { .. } | Node::WithStyle { .. } => self.read_lists(node, |_| group),
                _ => self.read_lists(node, Self::group),
            }
        }
    }

    fn names(&mut self, nodes: &[Node]) -> bool {
        let key = self.named.key(nodes, || ());
        if let Some(known) = self.named.get(&key) {
            return known;
        }
        let named = nodes.iter().any(|node| {
            matches!(node, Node::Element { attrs, .. } if has(attrs, "sharedElement"))
                || node.child_lists().any(|list| self.names(list))
        });
        self.named.set(key, named);
        named
    }

    fn read_lists(&mut self, node: &'a Node, group: impl Fn(&mut Self) -> u32) {
        for list in node.child_lists() {
            let group = group(self);
            if !self.named.repeats.hold(list) || self.names(list) {
                self.read(list, group);
            }
        }
    }
}

/// Whether an element and all in it are off the screen in every state.
fn never_shown(attrs: &[Attr], styles: &[StyleDecl]) -> bool {
    width::rows(attrs, styles).is_some_and(|rows| {
        let display = width::last(&rows, "display").map(|a| &a.value);
        matches!(display, Some(Expr::Str(v, _)) if v.trim() == "none")
    })
}

/// Whether an element can be off the screen while the ones around it show: a screen, a panel,
/// a dialog, a popover, or a box that a style or an attribute can hide.
fn alone(tag: &str, attrs: &[Attr], styles: &[StyleDecl]) -> bool {
    let hides = |a: &Attr| {
        matches!(&*a.name, "display" | "visibility")
            && !matches!(&a.value, Expr::Str(v, _) if !matches!(v.trim(), "none" | "hidden" | "collapse"))
    };
    let class = attrs.iter().find(|a| a.name == "class");
    let by_width = |a: &Attr| {
        let named = |s: &&StyleDecl| matches!(&a.value, Expr::Ident(name, _) if *name == s.name);
        (styles.iter().filter(named)).any(|s| s.media.iter().any(hides))
    };
    matches!(tag, "dialog" | "details")
        || ["navigationKey", "hidden", "popover"]
            .iter()
            .any(|name| has(attrs, name))
        || literal(attrs, "role") == Some("tabpanel")
        || class.is_some_and(by_width)
        || width::rows(attrs, styles).is_none_or(|rows| rows.into_iter().any(hides))
}
