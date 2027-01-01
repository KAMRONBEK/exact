//! The lists of nodes that several places of the checked view hold
//! ([`contract_syntax::Expanded::repeats`]). A check reads such a list once for each thing around
//! it that changes its answer, and not once for each place.
//!
//! A check whose findings count or compare the places themselves walks the view as it is.

use contract_syntax::Node;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The first node of each list that more than one place holds.
#[derive(Default)]
pub(crate) struct Repeats(HashSet<*const Node>);

impl Repeats {
    /// The repeats in `view`. A view without any is not read: `repeats` tells whether it has them.
    pub(crate) fn of(view: &[Node], repeats: bool) -> Self {
        let (mut met, mut several) = (HashSet::new(), HashSet::new());
        let mut pending = Vec::from_iter(repeats.then_some(view));
        while let Some(nodes) = pending.pop() {
            for list in nodes.iter().flat_map(Node::child_lists) {
                if list.is_empty() {
                    continue;
                }
                if met.insert(list.as_ptr()) {
                    pending.push(list);
                } else {
                    several.insert(list.as_ptr());
                }
            }
        }
        Self(several)
    }

    /// Whether several places hold `nodes`.
    pub(crate) fn hold(&self, nodes: &[Node]) -> bool {
        self.0.contains(&nodes.as_ptr())
    }

    /// [`Node::walk`], with each list once.
    pub(crate) fn walk<'a>(
        &self,
        nodes: &'a [Node],
    ) -> impl Iterator<Item = &'a Node> + use<'a, '_> {
        let (mut once, mut pending) = (Once::new(self), vec![nodes]);
        std::iter::from_fn(move || {
            let (node, rest) = pending.pop()?.split_first()?;
            if !rest.is_empty() {
                pending.push(rest);
            }
            for list in node.child_lists().rev() {
                if !list.is_empty() && once.first(list, || ()) {
                    pending.push(list);
                }
            }
            Some(node)
        })
    }
}

/// What a check found in each list that several places hold, by what is around the list there.
pub(crate) struct Known<'r, K, V> {
    pub(crate) repeats: &'r Repeats,
    found: BTreeMap<(*const Node, K), V>,
}

impl<'r, K: Ord, V: Clone> Known<'r, K, V> {
    pub(crate) fn new(repeats: &'r Repeats) -> Self {
        let found = BTreeMap::new();
        Self { repeats, found }
    }

    /// The key of `nodes`, if other places hold them too.
    pub(crate) fn key(
        &self,
        nodes: &[Node],
        around: impl FnOnce() -> K,
    ) -> Option<(*const Node, K)> {
        (self.repeats.hold(nodes)).then(|| (nodes.as_ptr(), around()))
    }

    pub(crate) fn get(&self, key: &Option<(*const Node, K)>) -> Option<V> {
        self.found.get(key.as_ref()?).cloned()
    }

    pub(crate) fn set(&mut self, key: Option<(*const Node, K)>, found: V) {
        self.found.extend(key.map(|key| (key, found)));
    }
}

/// The lists that a check has read, each with what was around it.
pub(crate) struct Once<'r, K = ()> {
    repeats: &'r Repeats,
    read: BTreeSet<(*const Node, K)>,
}

impl<'r, K: Ord> Once<'r, K> {
    pub(crate) fn new(repeats: &'r Repeats) -> Self {
        let read = BTreeSet::new();
        Self { repeats, read }
    }

    /// Whether `nodes` are not read yet with this around them.
    pub(crate) fn first(&mut self, nodes: &[Node], around: impl FnOnce() -> K) -> bool {
        !self.repeats.hold(nodes) || self.read.insert((nodes.as_ptr(), around()))
    }
}
