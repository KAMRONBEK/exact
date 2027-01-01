//! `lower-surface-unknown`: a resource reads `exactSurface("pick")` in an app whose canvases have
//! other names. No canvas publishes that record, so its fields keep their defaults: a slip in the
//! name shows as an empty app.
//!
//! An app without a canvas stays quiet, because the module of a web page can publish the record.

use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Expr, Node};
use contract_types::Checked;
use std::collections::BTreeSet;

/// The records that a host publishes itself.
const HOSTS: [&str; 2] = ["terminal", "exact.navigation"];

pub(super) fn unknown(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let root = &checked.expanded.root;
    let mut readers = Vec::new();
    for r in root.resources.iter().filter(|r| r.source == "exactSurface") {
        if let [Expr::Str(name, span)] = r.args.as_slice() {
            readers.push((name.as_str(), *span));
        }
    }
    if readers.is_empty() {
        return;
    }
    let mut drawn = BTreeSet::new();
    for node in repeats.walk(&root.view) {
        let Node::Element { tag, attrs, .. } = node else {
            continue;
        };
        for a in attrs
            .iter()
            .filter(|a| tag == "canvas" && a.name == "surface")
        {
            if let Expr::Ident(name, _) | Expr::Call(name, ..) = &a.value {
                drawn.insert(name.as_str());
            }
        }
    }
    // The compiler puts the package before the `id` of a shader's canvas.
    let names: Vec<_> = drawn
        .iter()
        .map(|name| format!("`{}`", name.rsplit(':').next().unwrap_or(name)))
        .collect();
    if names.is_empty() {
        return;
    }
    let mut said = BTreeSet::new();
    for (name, span) in readers {
        let at = (span.source_id, span.line, span.col);
        if drawn.contains(name) || HOSTS.contains(&name) || !said.insert(at) {
            continue;
        }
        out.push(LowerError {
            id: "lower-surface-unknown",
            message: format!(
                "surface `{name}` is not used by a canvas, so this record keeps its default values. The app's canvases are {}",
                names.join(", ")
            ),
            span,
        });
    }
}
