//! The list of nodes under a node.

use crate::Node;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

static NONE: Vec<Node> = Vec::new();

/// A list of child nodes that a clone shares until either is changed. Every place where a view
/// draws the same `children` can then hold them without a copy of what is below them. It reads
/// and changes like a [`Vec`].
#[derive(Clone, Default)]
pub struct Nodes(Option<Arc<Vec<Node>>>);

impl Nodes {
    /// A list without nodes, which allocates nothing.
    pub const fn new() -> Self {
        Self(None)
    }

    /// [`Vec::as_mut_slice`], which leaves an empty list without an allocation.
    pub fn as_mut_slice(&mut self) -> &mut [Node] {
        match &mut self.0 {
            Some(list) => Arc::make_mut(list).as_mut_slice(),
            None => &mut [],
        }
    }

    /// Change each node here and below with `change`, which does the same to a node wherever it
    /// stands. Lists that several places share are changed once and stay shared.
    pub fn change_once(nodes: &mut [Node], change: &mut impl FnMut(&mut Node)) {
        fn go(
            nodes: &mut [Node],
            change: &mut impl FnMut(&mut Node),
            done: &mut HashMap<*const Vec<Node>, [Nodes; 2]>,
        ) {
            for node in nodes {
                change(node);
                for (list, _) in node.scoped_child_lists_mut() {
                    let shared = list.0.as_ref().filter(|list| Arc::strong_count(list) > 1);
                    let Some(at) = shared.map(Arc::as_ptr) else {
                        go(list.as_mut_slice(), change, done);
                        continue;
                    };
                    if let Some([_, changed]) = done.get(&at) {
                        list.clone_from(changed);
                        continue;
                    }
                    // The list from before stays, so that no other can have its address.
                    let before = list.clone();
                    go(list.as_mut_slice(), change, done);
                    done.insert(at, [before, list.clone()]);
                }
            }
        }
        go(nodes, change, &mut HashMap::new());
    }

    /// The nodes, each to change.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Node> {
        self.as_mut_slice().iter_mut()
    }
}

impl Deref for Nodes {
    type Target = Vec<Node>;

    #[inline]
    fn deref(&self) -> &Vec<Node> {
        match &self.0 {
            Some(list) => list,
            None => &NONE,
        }
    }
}

impl DerefMut for Nodes {
    fn deref_mut(&mut self) -> &mut Vec<Node> {
        Arc::make_mut(self.0.get_or_insert_default())
    }
}

impl From<Vec<Node>> for Nodes {
    fn from(nodes: Vec<Node>) -> Self {
        Self((!nodes.is_empty()).then(|| Arc::new(nodes)))
    }
}

impl From<Nodes> for Vec<Node> {
    fn from(nodes: Nodes) -> Self {
        nodes.0.map(Arc::unwrap_or_clone).unwrap_or_default()
    }
}

impl FromIterator<Node> for Nodes {
    fn from_iter<I: IntoIterator<Item = Node>>(nodes: I) -> Self {
        Vec::from_iter(nodes).into()
    }
}

impl IntoIterator for Nodes {
    type Item = Node;
    type IntoIter = std::vec::IntoIter<Node>;

    fn into_iter(self) -> Self::IntoIter {
        Vec::from(self).into_iter()
    }
}

impl<'a> IntoIterator for &'a Nodes {
    type Item = &'a Node;
    type IntoIter = std::slice::Iter<'a, Node>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Nodes {
    type Item = &'a mut Node;
    type IntoIter = std::slice::IterMut<'a, Node>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl PartialEq for Nodes {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            _ => **self == **other,
        }
    }
}

impl std::fmt::Debug for Nodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}
