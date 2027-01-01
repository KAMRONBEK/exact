//! `lower-geometry-id`: a `frame`, `rangeFrame`, `measure`, `scrollMetrics` or `langOf` whose
//! literal id no element in the view has. The read answers `unavailable`, `none` or the
//! page's language, which looks the same as a read before the first layout, so the mistake
//! shows only as a debugging session (`frame("root")` against
//! `testId="root"`).
//!
//! `lower-command-id`: a command such as `scrollIntoView` or `focus` whose literal id no
//! element has. It does nothing; the Linux and Windows hosts look for a `testId` as well.
//! With `then=` its action still runs, with the outcome of a missing element.
//! An attribute that acts on an element by its id, such as `commandfor`, gets it too; the
//! hosts look for its `id` alone.
//!
//! A miswiring the compiler can see is a warning (@ref LLP 1116.010 D5), and
//! only what is certain is named: the reads and commands are the expanded root's actions,
//! a child's among them, and the ids are every `id` the expanded view writes,
//! a child's among them. A computed `id` may be any name that has the literal text
//! around it, as `panel-${name}` of a tab panel, and a use left unexpanded may hold
//! any name; a computed argument (a prop the caller fills included) is not checked.

use super::literal;
use crate::repeats::Repeats;
use crate::theme::scan::stmts;
use crate::LowerError;
use contract_syntax::{inline::any_command, Expr, Node, Span, TemplatePart};
use contract_types::Checked;
use std::cell::RefCell;
use std::collections::BTreeSet;

/// The geometry reads that take an element's `id` as their first argument.
const READS: [&str; 5] = ["frame", "rangeFrame", "measure", "scrollMetrics", "langOf"];

/// The commands that take an element's `id` as their first argument.
const COMMANDS: &str =
    "blur captureScreenshot clearStorageData close fastSeek focus hidePopover load navigate \
    openDevTools openFind reload requestFullscreen requestPictureInPicture flashScrollIndicators scrollBy scrollIntoView \
    selectText setRangeText setSelectionRange showModal showPicker showPopover stopLoading \
    togglePopover traverseHistory";

/// The attributes that act on the element they name, each with what a missing one means.
const ATTRIBUTES: [(&str, &str); 4] = [
    ("commandfor", "the button's command does nothing"),
    ("popovertarget", "the button controls no popover"),
    (
        "contextPopover",
        "a long press or a right click opens no menu",
    ),
    ("aria-controls", "the element controls nothing by that id"),
];

/// Each geometry read, command or attribute whose literal id no element of the view has.
pub(super) fn unnamed(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let root = &checked.expanded.root;
    // A `fn` or an action of the same name is the author's, not the read.
    let own = |name: &str| {
        checked.file.fns.iter().any(|f| f.name == name)
            || root.actions.iter().any(|a| a.name == name)
    };
    let uses = RefCell::new(Vec::new());
    let note = |name: &str, args: &[Expr]| {
        if let Some(Expr::Str(id, at)) = args.first() {
            let then = |a: &Expr| matches!(a, Expr::NamedArg(name, ..) if name == "then");
            let answered = args.iter().any(then);
            uses.borrow_mut()
                .push((name.to_owned(), id.clone(), *at, answered));
        }
        false
    };
    for action in &root.actions {
        stmts(&action.body, &mut |e| {
            e.walk().for_each(|e| {
                if let Expr::Call(name, args, _) = e {
                    let _ = READS.contains(&name.as_str()) && note(name, args);
                }
            })
        });
        any_command(&action.body, &|name, args| {
            COMMANDS.split_whitespace().any(|c| c == name) && note(name, args)
        });
    }
    let uses = uses.into_inner();
    let named = attributes(repeats.walk(&root.view));
    if uses.is_empty() && named.is_empty() {
        return;
    }
    let view = Ids::of(repeats.walk(&root.view));
    let mut seen = BTreeSet::new();
    for (name, id, at, answered) in uses {
        // A child used twice is inlined twice: one warning for its source.
        let source = (at.source_id, at.line, at.col, id.clone());
        if view.has(&id) || own(&name) || !seen.insert(source) {
            continue;
        }
        let (rule, so) = if name == "langOf" {
            (
                "lower-geometry-id",
                "the read answers the page's language on every host",
            )
        } else if READS.contains(&name.as_str()) {
            ("lower-geometry-id", "the read answers `unavailable` on every host (`none` from `scrollMetrics`), as it does before the first layout")
        } else if answered && name == "setSelectionRange" {
            (
                "lower-command-id",
                "nothing is selected and `then=` runs its action with `\"unavailable\"`",
            )
        } else if answered && name == "scrollIntoView" {
            (
                "lower-command-id",
                "nothing scrolls and `then=` runs its action with `\"removed\"`",
            )
        } else {
            (
                "lower-command-id",
                "the command does nothing, except that Linux and Windows accept a `testId` too",
            )
        };
        let repair = view.repair(&id, |near| format!("{name}(\"{near}\")"));
        out.push(LowerError {
            id: rule,
            message: format!(
                "`{name}(\"{id}\")` names no element: nothing in the view has `id=\"{id}\"`, so {so}; {repair}"
            ),
            span: at,
        });
    }
    for (name, so, value, at) in named {
        // `aria-controls` takes a list of ids, and an id has no space.
        for id in value.split_ascii_whitespace() {
            let source = (at.source_id, at.line, at.col, id.to_owned());
            if view.has(id) || !seen.insert(source) {
                continue;
            }
            let repair = view.repair(id, |near| format!("{name}=\"{near}\""));
            out.push(LowerError {
                id: "lower-command-id",
                message: format!(
                    "`{name}=\"{id}\"` names no element: nothing in the view has `id=\"{id}\"`, so {so}; {repair}"
                ),
                span: at,
            });
        }
    }
}

/// Each literal value of [`ATTRIBUTES`] in the view: the name, what a missing element means,
/// the value and where it is written.
fn attributes<'a>(
    view: impl Iterator<Item = &'a Node>,
) -> Vec<(&'static str, &'static str, &'a str, Span)> {
    let mut found = Vec::new();
    for node in view {
        let Node::Element { attrs, .. } = node else {
            continue;
        };
        for attr in attrs {
            let known = ATTRIBUTES.iter().find(|(name, _)| attr.name == *name);
            if let (Some((name, so)), Expr::Str(value, at)) = (known, &attr.value) {
                found.push((*name, *so, value.as_str(), *at));
            }
        }
    }
    found
}

/// The ids and literal test ids of a view.
#[derive(Default)]
struct Ids {
    ids: BTreeSet<String>,
    /// The text before and after the computed part of an id.
    computed: Vec<(String, String)>,
    test_ids: BTreeSet<String>,
}

impl Ids {
    fn of<'a>(view: impl Iterator<Item = &'a Node>) -> Ids {
        let mut found = Ids::default();
        for node in view {
            (found.computed).extend(matches!(node, Node::Use { .. }).then(Default::default));
            let Node::Element { attrs, .. } = node else {
                continue;
            };
            (found.test_ids).extend(literal(attrs, "testId").map(String::from));
            if let Some(id) = literal(attrs, "id") {
                found.ids.insert(id.to_string());
            } else if let Some(id) = attrs.iter().find(|a| a.name == "id") {
                let text = |part: Option<&TemplatePart>| match part {
                    Some(TemplatePart::Text(text)) => text.clone(),
                    _ => String::new(),
                };
                found.computed.push(match &id.value {
                    Expr::Template(parts, _) => (text(parts.first()), text(parts.last())),
                    _ => Default::default(),
                });
            }
        }
        found
    }

    /// Whether an element has this id, or may have it.
    fn has(&self, id: &str) -> bool {
        let may =
            |(a, b): &(String, String)| id.starts_with(a.as_str()) && id.ends_with(b.as_str());
        self.ids.contains(id) || self.computed.iter().any(may)
    }

    /// What to write for an id that no element has; `call` spells the use with a near id.
    fn repair(&self, id: &str, call: impl Fn(&str) -> String) -> String {
        if self.test_ids.contains(id) {
            format!("`testId=\"{id}\"` names an element for tests and the agent: give that element `id=\"{id}\"` as well")
        } else if let Some(near) =
            contract_syntax::suggestion(id, self.ids.iter().map(String::as_str))
        {
            let near = call(near);
            format!("did you mean `{near}`? Otherwise give the element `id=\"{id}\"`")
        } else {
            format!("give the element `id=\"{id}\"`")
        }
    }
}
