//! Which components draw the children that a use gives them.

use crate::{File, Node};
use std::collections::BTreeSet;

pub(in crate::inline) fn discarded_slots(file: &File) -> BTreeSet<String> {
    let rendered = renderers(file, false);
    file.components
        .iter()
        .filter(|component| !rendered.contains(component.name.as_str()))
        .map(|component| component.name.clone())
        .collect()
}

impl File {
    /// Components that draw their unnamed children, including through other uses.
    pub fn child_renderers(&self) -> BTreeSet<&str> {
        renderers(self, true)
    }
}

fn renderers(file: &File, children_only: bool) -> BTreeSet<&str> {
    slot_components(file, |view, rendered| {
        renders_fill(view, rendered, children_only)
    })
}

/// The slot components whose views pass `includes`, which reads the set found so far.
///
/// A cycle of components passing children to each other passes only if another path does.
/// Start from the components that pass directly, then follow forwarding through uses.
pub(in crate::inline) fn slot_components(
    file: &File,
    includes: impl Fn(&[Node], &BTreeSet<&str>) -> bool,
) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for c in file.components.iter().filter(|c| c.slot) {
            if !found.contains(c.name.as_str()) && includes(&c.view, &found) {
                found.insert(c.name.as_str());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn renders_fill(nodes: &[Node], rendered: &BTreeSet<&str>, children_only: bool) -> bool {
    let mut pending: Vec<_> = nodes.iter().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Children { .. } => return true,
            Node::Slot { .. } if !children_only => return true,
            Node::Use { name, children, .. } if !rendered.contains(name.as_str()) => {
                // A named fill can draw the caller's `children` even when the
                // callee has no unnamed slot. Its own placeholder is checked separately.
                if children_only {
                    pending.extend(
                        children
                            .iter()
                            .filter(|n| matches!(n, Node::Section { .. })),
                    );
                }
            }
            _ => pending.extend(node.child_lists().flatten()),
        }
    }
    false
}
