//! What a host has of a layout: the first one's boxes, changed by the receipts of each later one.
use super::LayoutSession;
use exact_layout::*;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub(super) struct Scene(HashMap<SceneKey, SceneRecord>);

impl Scene {
    /// Removes what any receipt of the layout removes, then applies the rest in order.
    pub(super) fn receive(&mut self, result: &RevalidationResult) {
        let ops = || result.receipts.iter().flat_map(|(.., r)| &r.ops);
        let removed = ops().filter_map(|op| match op {
            ReceiptOp::Remove { key } => Some(key),
            _ => None,
        });
        for key in result.retired.iter().chain(removed) {
            self.0.remove(key);
        }
        for (root, whole, receipt) in &result.receipts {
            // The box may have gone with one above it.
            if !whole && !self.0.contains_key(&(*root, 0)) {
                continue;
            }
            for op in &receipt.ops {
                match op {
                    ReceiptOp::Insert { key, record } => {
                        self.0.insert(*key, record.clone());
                    }
                    ReceiptOp::Remove { .. } => {}
                    ReceiptOp::Update { key, geometry } => {
                        self.known(key).geometry = geometry.clone();
                    }
                    ReceiptOp::Replace {
                        key,
                        parent,
                        offset,
                    } => {
                        let placement = &mut self.known(key).placement;
                        (placement.parent, placement.offset) = (*parent, *offset);
                    }
                    ReceiptOp::Reorder { key, ordinal } => {
                        self.known(key).placement.ordinal = *ordinal;
                    }
                }
            }
        }
    }

    fn known(&mut self, key: &SceneKey) -> &mut SceneRecord {
        let record = self.0.get_mut(key);
        record.unwrap_or_else(|| panic!("a receipt changes {key:?}, which the host does not have"))
    }

    /// The host has the boxes of the layout, each as the layout has it, and no other.
    pub(super) fn assert_is(&self, job: &LayoutSession, root: FragmentId) {
        let mut boxes = 0;
        let mut left = vec![(root, Placement::default())];
        while let Some((id, placement)) = left.pop() {
            boxes += 1;
            job.arena().with(job.published_child(id), |f| {
                let (key, geometry) = ((f.node, f.index), Geometry::from(f));
                let record = SceneRecord {
                    geometry,
                    placement,
                };
                assert_eq!(self.0.get(&key), Some(&record), "the host's {key:?}");
                for (ordinal, child) in f.children.iter().enumerate() {
                    let placement = Placement {
                        parent: Some(key),
                        offset: child.offset,
                        ordinal,
                    };
                    left.push((child.fragment, placement));
                }
            });
        }
        assert_eq!(self.0.len(), boxes, "the boxes the host has");
    }
}
