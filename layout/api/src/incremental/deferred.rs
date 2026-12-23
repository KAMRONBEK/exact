//! A root's first layout records no observation below it, so a first pixel costs
//! no bookkeeping. The root settles before an edit: it is laid out again, recording
//! (LLP 1186.006).
use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

#[derive(Default)]
pub(crate) struct Deferred {
    /// Roots whose accepted layout recorded nothing below them.
    pub(crate) roots: Vec<NodeKey>,
}

impl LayoutJob {
    /// Lays out again, recording, each root whose accepted layout recorded nothing
    /// below it, and accepts the result without a receipt: the geometry is the same.
    /// A host calls it between turns, as when idle after a first frame; a turn that
    /// begins first calls it (LLP 1186.006 D3).
    pub fn settle(&mut self) {
        let between = !self.state.txn.active && self.unfinished().is_none();
        if self.state.deferred.roots.is_empty() || !between {
            return;
        }
        for node in core::mem::take(&mut self.state.deferred.roots) {
            let Some(&(space_id, solver, _)) = self.state.accepted_roots.get(&node) else {
                continue;
            };
            if !self.tree.contains(node) {
                continue;
            }
            // An answer cached without its questions below would stand in a recorded
            // layout for one whose questions were recorded.
            let mut below = alloc::vec![node];
            while let Some(key) = below.pop() {
                for key in [key, key.anonymous_text()] {
                    if let Some(cache) = self.state.caches.get_mut(&key) {
                        cache.evict_older_epochs(Epoch(u64::MAX));
                    }
                }
                below.extend_from_slice(self.tree.children(key));
            }
            let kind = QuestionKind::Layout(self.state.arena.space(space_id));
            let slices = LayoutCheckpoints::default();
            let mut counts = RevalidationResult::default();
            let answer = {
                let mut task = core::pin::pin!(self.run_isolated(
                    node,
                    solver,
                    kind,
                    None,
                    &slices,
                    &mut counts
                ));
                loop {
                    let mut budget = Budget::new(u32::MAX);
                    match slices.poll(task.as_mut(), &mut budget) {
                        core::task::Poll::Ready(answer) => break Some(answer),
                        // Waiting on the host, as for a shaping reply: the next turn
                        // lays the root out whole instead.
                        core::task::Poll::Pending if budget.spent == 0 => break None,
                        core::task::Poll::Pending => {}
                    }
                }
            };
            let Some(Ok(FrameAnswer::Layout(new_frag))) = answer else {
                self.cancel();
                continue;
            };
            // The run's reference to the new layout passes to the accepted roots.
            let Some(entry) = self.state.accepted_roots.get_mut(&node) else {
                unreachable!()
            };
            let old_frag = core::mem::replace(&mut entry.2, new_frag);
            if self.state.accepted == Some(old_frag) {
                self.state.arena.retain(new_frag);
                self.state.accepted = Some(new_frag);
                self.state.arena.release(old_frag);
            }
            self.state.arena.release(old_frag);
            self.record_root(node, solver, space_id, new_frag);
        }
        // The layouts it replaced, which no host holds.
        self.state.drain_releases(usize::MAX);
    }
}
