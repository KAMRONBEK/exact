//! What a host has of a layout: the first one's boxes, changed by the receipts of each later one.
use super::LayoutSession;
use exact_layout::*;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub(super) struct Scene(HashMap<SceneKey, SceneRecord>);

impl Scene {
    /// Removes the boxes that any receipt of the layout removes, as a box can move from the part of
    /// one receipt to that of another. Then applies the receipts in order. One that removes only
    /// further pieces of an inline box does so in its turn: an earlier one can have just inserted
    /// the same piece.
    pub(super) fn receive(&mut self, arena: &FragmentArena, result: &RevalidationResult) {
        let geometry = |shown: &ShownBox| arena.with(shown.layout, |f| Geometry::from(f));
        let removes = |receipt: &LayoutReceipt, whole: bool| -> Vec<SceneKey> {
            let keys = receipt.ops.iter().filter_map(|op| match op {
                ReceiptOp::Remove { key } => Some(*key),
                _ => None,
            });
            let all: Vec<_> = keys.collect();
            let goes = |key: &&SceneKey| all.contains(&(key.0, 0)) == whole;
            all.iter().filter(goes).copied().collect()
        };
        let boxes = result.receipts.iter().flat_map(|(.., r)| removes(r, true));
        for key in result.retired.iter().copied().chain(boxes) {
            self.0.remove(&key);
        }
        for (root, whole, receipt) in result.receipts.iter() {
            for key in removes(receipt, false) {
                self.0.remove(&key);
            }
            // The box may have gone with one above it.
            if !whole && !self.0.contains_key(&(*root, 0)) {
                continue;
            }
            for op in &receipt.ops {
                match op {
                    ReceiptOp::Insert {
                        key,
                        shown,
                        placement,
                    } => {
                        let record = SceneRecord {
                            geometry: geometry(shown),
                            placement: *placement,
                        };
                        self.0.insert(*key, record);
                    }
                    ReceiptOp::Remove { .. } => {}
                    ReceiptOp::Update { key, shown } => {
                        self.known(key).geometry = geometry(shown);
                    }
                    ReceiptOp::Replace {
                        key,
                        parent,
                        offset,
                    } => {
                        let placement = &mut self.known(key).placement;
                        (placement.parent, placement.offset) = (*parent, *offset);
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
                for child in f.children.iter() {
                    let placement = Placement {
                        parent: Some(key),
                        offset: child.offset,
                    };
                    left.push((child.fragment, placement));
                }
            });
        }
        assert_eq!(self.0.len(), boxes, "the boxes the host has");
    }
}
