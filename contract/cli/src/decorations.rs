//! `lower-decoration-unseen`: a field with `decorations` in a file that has no `decoration`,
//! while other files of the app declare some. The names in its spans then match nothing.

use crate::{sources::Sources, CompileError};
use contract_syntax::{File, Node};
use std::path::Path;

pub(crate) fn unseen(file: &File, sources: &Sources, root: &Path) -> Option<CompileError> {
    let declared = file.decorations.first()?;
    let attrs = (file.components.iter())
        .flat_map(|c| Node::walk(&c.view))
        .filter_map(|node| match node {
            Node::Element { attrs, .. } => attrs.iter().find(|a| a.name == "decorations"),
            _ => None,
        });
    let in_scope = |id| (file.decoration_scopes.get(id)).is_none_or(|names| !names.is_empty());
    let mut unseen = attrs.filter(|attr| !in_scope(&attr.span.source_id));
    let span = unseen.next()?.span;
    let shown = |span| {
        let path = sources.path(span);
        path.strip_prefix(root).unwrap_or(path).display()
    };
    let (here, there) = (shown(span), shown(declared.span));
    let name = declared.name.split("__").next().unwrap_or_default();
    Some(CompileError::warning(contract_lower::LowerError {
        id: "lower-decoration-unseen",
        message: format!("`{here}` has no `decoration`, so this field draws none of its spans. `{there}` declares `{name}`. Import each one that the spans name, as in `use {{ {name} }} from` the path of that file, or declare it in `{here}`"),
        span,
    }))
}
