//! Repeated reads of one immutable view in a single pass.

use crate::{Frame, Scope};
use contract_syntax::Node;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(crate) type Repeats = HashSet<*const Node>;

#[derive(Default, Debug)]
pub(crate) struct Visits {
    lists: HashMap<*const Node, (usize, Vec<Arc<Frame>>)>,
    revision: usize,
}

impl Visits {
    pub(crate) fn new(repeats: &Repeats) -> Self {
        Self {
            lists: repeats.iter().map(|&p| (p, (0, Vec::new()))).collect(),
            revision: 1,
        }
    }

    /// A handler can change the parameter types that the next handler reads.
    pub(crate) fn changed(&mut self) {
        self.revision += 1;
    }

    /// Each pass has one component, set of shapes and mode. Descending through the view
    /// can only add frames, including the implicit choice type below a select. Tags and
    /// instance numbers are in the nodes themselves.
    pub(crate) fn first(&mut self, nodes: &[Node], scope: &Scope) -> bool {
        let Some((revision, frames)) = self.lists.get_mut(&nodes.as_ptr()) else {
            return true;
        };
        if *revision == self.revision {
            let same = frames.len() == scope.frames.len()
                && frames
                    .iter()
                    .zip(&scope.frames)
                    .all(|(a, b)| Arc::ptr_eq(a, b) || a.region == b.region && a.names == b.names);
            if same {
                return false;
            }
            // The last visit to an arm sets its owner's scope. After a different scope
            // overwrites it, even a cached parent must restore it on its next visit.
            self.revision += 1;
        }
        *revision = self.revision;
        frames.clone_from(&scope.frames);
        true
    }
}
