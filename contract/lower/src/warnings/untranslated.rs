//! `lower-text-untranslated` (LLP 1060): words written in the view of an app whose strings tables
//! hold texts in two languages or more. They stay in the source's language in every one of them, and
//! the tables' own checks see only the keys that `t` reads.
//!
//! An element with `lang` says which language its words are in, so its words are quiet.

use super::calls::Calls;
use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::{BinOp, Component, Expr, Node, TemplatePart};
use contract_types::{strings::Strings, Checked};
use exact_kernel_style::PropId;
use std::collections::{BTreeMap, BTreeSet};

/// Whether a reader sees or hears the words of this attribute.
fn read(tag: &str, name: &str) -> bool {
    match name {
        // An image's is another picture.
        "placeholder" => tag != "image",
        "label" => tag == "optgroup",
        "aria-label"
        | "aria-description"
        | "aria-valuetext"
        | "-exact-accessibility-value"
        | "-exact-fallback-title"
        | "alt"
        | "title"
        | "description"
        | "tip"
        | "tipMessage" => true,
        _ => false,
    }
}

pub(super) fn check(
    checked: &Checked<'_>,
    calls: &Calls<'_>,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let tables = checked.types.shapes.strings.as_ref();
    if !tables.is_some_and(|strings| translated(strings)) {
        return;
    }
    let mut shown = Shown {
        calls,
        repeats,
        inputs: BTreeMap::new(),
    };
    // The screen that an app without one gets for an unknown address stands at its `routes` line.
    let routes = checked.file.routes.as_ref();
    let mut named = BTreeSet::new();
    for part in shown.parts(&checked.expanded.root.view) {
        let span = part.span();
        if words(part) && named.insert(span) {
            let message = match routes {
                Some(routes) if routes.span == span => {
                    let declare = if routes.rows.iter().any(|row| row.notfound) {
                        "Show"
                    } else {
                        "Add `notfound` to `routes` and show"
                    };
                    format!("the view shows no screen for an unknown address, so the app gets one with the English words \"Page not found\" and \"Go Home\" in every language. {declare} a screen for `notfound` with texts from `t(\"key\")`")
                }
                _ => "these words stay as written in every language of this app's `strings` tables. Put them in the tables and write `t(\"key\")`. If they are the same in every language, as a name is, give the element the `lang` they are in. `head` takes no `lang`: put them in the base table alone, which every other language falls back to".into(),
            };
            out.push(LowerError {
                id: "lower-text-untranslated",
                message,
                span,
            });
        }
    }
}

struct Shown<'a, 'r> {
    calls: &'r Calls<'a>,
    repeats: &'r Repeats,
    /// The names that the texts of a component read, by the component.
    inputs: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

impl<'a> Shown<'a, '_> {
    /// The parts of every text in `nodes`, in source order.
    fn parts(&mut self, nodes: &'a [Node]) -> Vec<&'a Expr> {
        let mut out = Vec::new();
        let mut once = Once::new(self.repeats);
        let mut stack: Vec<&Node> = nodes.iter().rev().collect();
        while let Some(node) = stack.pop() {
            if let Node::Element {
                tag,
                positional,
                attrs,
                ..
            } = node
            {
                if super::has(attrs, "lang") {
                    continue;
                }
                let text =
                    crate::tags::tag(tag).is_some_and(|t| t.positional == Some(PropId::Text));
                let own = positional.first().filter(|_| text);
                let attrs = attrs.iter().filter(|a| read(tag, &a.name));
                (own.into_iter().chain(attrs.map(|a| &a.value))).for_each(|e| parts(e, &mut out));
            }
            if let (Node::Use { args, .. }, Some((component, _))) = (node, self.calls.read(node)) {
                let inputs = self.inputs(component);
                let args = args.iter().filter(|a| inputs.contains(a.name.as_str()));
                args.for_each(|a| parts(&a.value, &mut out));
            }
            let lists: Vec<_> = node
                .child_lists()
                .filter(|list| once.first(list, || ()))
                .collect();
            stack.extend(lists.into_iter().flatten().rev());
        }
        out
    }

    fn inputs(&mut self, component: &'a Component) -> &BTreeSet<&'a str> {
        let name = component.name.as_str();
        if !self.inputs.contains_key(name) {
            self.inputs.insert(name, BTreeSet::new());
            let parts = self.parts(&component.view).into_iter();
            let names = parts.filter_map(|part| match part {
                Expr::Ident(name, _) => Some(name.as_str()),
                _ => None,
            });
            let mut names: BTreeSet<_> = names.collect();
            // A name that the view binds again may be read as that one.
            for node in Node::walk(&component.view) {
                let bound = match node {
                    Node::Each { var, index, .. } => [Some(var), index.as_ref()],
                    Node::Match { some, .. } => [Some(&some.0), None],
                    Node::Let { name, .. } => [Some(name), None],
                    _ => continue,
                };
                for name in bound.into_iter().flatten() {
                    names.remove(name.as_str());
                }
            }
            self.inputs.insert(name, names);
        }
        &self.inputs[name]
    }
}

/// Whether the tables hold texts in two languages. An empty table only chooses how dates and
/// numbers are written, and a region alone, as in `en` and `en-GB`, makes no second language. A
/// region that changes the script does, as in `zh-CN` and `zh-TW`.
fn translated(strings: &Strings) -> bool {
    let filled = strings.tables.iter().filter(|(_, texts)| !texts.is_empty());
    let names: Vec<_> = filled.map(|(name, _)| name).collect();
    if names.len() < 2 {
        return false;
    }
    let expander = icu_locale::LocaleExpander::new_extended();
    let languages = names.into_iter().filter_map(|name| {
        let mut id = name.parse::<icu_locale::Locale>().ok()?.id;
        expander.maximize(&mut id);
        Some((id.language, id.script))
    });
    languages.collect::<BTreeSet<_>>().len() > 1
}

/// What the text `e` is joined from, in every value it may have.
fn parts<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    let mut leaves = Vec::new();
    crate::theme::leaves(e, &mut Vec::new(), &mut leaves);
    for leaf in leaves {
        match leaf {
            Expr::Template(pieces, _) => {
                out.push(leaf);
                for piece in pieces {
                    if let TemplatePart::Expr(e) = piece {
                        parts(e, out);
                    }
                }
            }
            Expr::Binary(BinOp::Add, a, b, _) => [a, b].into_iter().for_each(|e| parts(e, out)),
            Expr::EnumMatch { arms, .. } => arms.iter().for_each(|arm| parts(&arm.body, out)),
            Expr::Typed(e, ..) | Expr::Some(e, _) => parts(e, out),
            _ => out.push(leaf),
        }
    }
}

/// Whether a part holds a word of its own: two letters or more in a row. A unit beside a number
/// can be one letter, and a symbol or an emoji reads the same in every language.
fn words(part: &Expr) -> bool {
    let word = |text: &str| {
        text.split(|c: char| !c.is_alphabetic())
            .any(|run| run.chars().nth(1).is_some())
    };
    match part {
        Expr::Str(text, _) => word(text),
        Expr::Template(pieces, _) => {
            (pieces.iter()).any(|piece| matches!(piece, TemplatePart::Text(text) if word(text)))
        }
        _ => false,
    }
}
