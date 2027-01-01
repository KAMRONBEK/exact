//! What a measuring frame asked stands in the record of a child until the child changes, and each
//! run the child has from then on shares the serial of an earlier one. Its records and those below
//! would hold the questions of every width a page has had. So a resize that lays a box out anew
//! forgets what stands since before it.
#[cfg(debug_assertions)]
use super::children::contains_positioned;
use super::deferred::Resize;
use super::*;
use crate::job::Asking;
use crate::no_std_collections::HashMap;

impl<T: LayoutTree> Asking<'_, T> {
    /// Before `resize` is recorded: takes out the questions that stand, and the older answers of
    /// the box that asked them. An edit below would find neither to ask again. Where the pass took
    /// an older answer of a box, that box keeps what it has, and so do those inside.
    pub(super) fn forget_standing(&mut self, resize: &Resize) {
        let records = &resize.records;
        // A layout that an earlier pass made has a run too, of a lower number.
        let ran = |rec: &&ColdObs| (rec.child_run).is_some_and(|run| run.get() > resize.runs.start);
        let Some(first) = records.iter().filter(ran).map(|rec| rec.fragment).min() else {
            return;
        };
        let start = resize.runs.start;
        let older = |node: NodeKey, layout: FragmentId| {
            let obs = self.state.caches.last_observation(&node);
            layout < first || obs.is_some_and(|obs| obs.held_before(start, layout))
        };
        let mut keeps = HashMap::new();
        keeps.insert(resize.root, false);
        for rec in records {
            let older = rec.fragment < first
                // Widths have no fragment that tells when they were made.
                || rec.intrinsic_sizes.is_some()
                || rec.ineligible
                || match rec.content_height {
                    ContentHeight::Unread => false,
                    // Without a measurement, the pass read the layout that it made.
                    ContentHeight::Shown => {
                        (self.content_layout(rec)).is_some_and(|id| older(rec.child, id))
                    }
                    _ => (self.content_layout(rec)).is_none_or(|id| older(rec.child, id)),
                };
            // The pass can have asked the box more than once.
            *keeps.entry(rec.child).or_insert(false) |= older;
        }
        let mut forgotten = alloc::vec::Vec::new();
        // A box's answer is recorded after what it asked.
        for rec in records.iter().rev() {
            if keeps.get(&rec.parent) != Some(&false) {
                keeps.insert(rec.child, true);
                continue;
            }
            let Some(obs) = self.state.caches.observation(&rec.child) else {
                continue;
            };
            // The box above was only measured by the run that waits. The run that laid it out was
            // handed over, and recorded at once: what that asked is no older.
            if resize.runs.start < obs.parent_run {
                keeps.insert(rec.child, true);
                continue;
            }
            if obs.standing == 0 {
                continue;
            }
            #[cfg(debug_assertions)]
            {
                let edits = self.state.edited.len();
                let up = |&at: &NodeKey| self.tree.parent(at);
                let chain = core::iter::successors(Some(rec.child), up).collect();
                self.state.forgotten.push((chain, first, edits));
            }
            forgotten.push(rec.child);
            // A box further up that was measured has a question that stands, too.
            if let Some(cache) = self.state.caches.get_mut(&rec.parent) {
                cache.forget_before(first, start);
            }
        }
        // Until here the records tell which answers are older.
        for child in forgotten {
            self.state.save_observed_for_txn(child);
            let obs = self.state.caches.observation_mut(&child).unwrap();
            obs.clear_questions(&self.state.arena);
        }
    }

    /// An older layout of a box around a forgotten one can answer again until an edit in that one:
    /// nobody then knows whether the layout would still be the same.
    #[cfg(debug_assertions)]
    pub(super) fn assert_not_forgotten(&self, node: NodeKey, layout: FragmentId) {
        // Of a box taken out, the edit walked up from the box around it.
        let within = |at: NodeKey, box_: NodeKey| {
            // The static boxes between a positioned box and its containing block read nothing of it.
            let around = |&at: &NodeKey| {
                let position = self.tree.style(at).position;
                let positioned = matches!(position, Position::Absolute | Position::Fixed);
                let (mut inside, mut above) = (at, self.tree.parent(at)?);
                while positioned && !contains_positioned(self.tree, above, inside, position) {
                    // The root lays out what no box contains.
                    let Some(next) = self.tree.parent(above) else {
                        break;
                    };
                    (inside, above) = (above, next);
                }
                Some(above)
            };
            self.tree.contains(at) && core::iter::successors(Some(at), around).any(|at| at == box_)
        };
        // No layout reads a box inside a hidden one, and an edit there goes up from the box that asked
        // it before. To hide or show a box is an edit of that box.
        let hidden = |at: NodeKey, below: NodeKey| {
            core::iter::successors(self.tree.parent(at), |&up| self.tree.parent(up))
                .take_while(|&up| up != below)
                .any(|up| self.tree.style(up).display == Display::None)
        };
        for (chain, first, edits) in &self.state.forgotten {
            // The older layouts of a box that it has moved into since then never held it.
            let child = chain[0];
            if layout < *first && chain[1..].contains(&node) && within(child, node) {
                let mut since = self.state.edited[*edits..].iter();
                assert!(
                    !since.any(|&at| within(at, child) && !hidden(at, child)),
                    "{node:?} still answers {layout:?}, but {child:?} forgot why"
                );
            }
        }
    }
}

impl crate::job::JobState {
    /// Whether the accepted layout of the box `above` holds an answer of `node` to another question
    /// than the one on record, and no edit has ended below since it was made.
    #[cfg(debug_assertions)]
    pub(super) fn places_another(
        &self,
        node: NodeKey,
        obs: &ObservedNode,
        above: &ObservedNode,
    ) -> bool {
        let (Some(layout), Some(list)) = (obs.accepted(), above.accepted()) else {
            return false;
        };
        let arena = &self.arena;
        let live = (self.patched_live.get(&node)).is_some_and(|p| p.0 == layout);
        let another = |held| arena.with_pair(held, layout, |a, b| a.key.0 != b.key.0);
        !live
            && !above.held.below()
            && arena.with(list, |f| {
                let mut held = f.children.iter().map(|child| child.fragment);
                held.any(|c| arena.with(c, |f| f.node) == node && another(c))
            })
    }

    /// After a resize is recorded: a box whose record counts as complete holds the question that
    /// placed it, so that an edit in it can stop there.
    #[cfg(debug_assertions)]
    pub(super) fn assert_placed(&self, resize: &Resize) {
        for rec in &resize.records {
            let Some(obs) = self.caches.observation(&rec.child) else {
                continue;
            };
            let above = obs
                .parent()
                .and_then(|above| self.caches.observation(&above));
            let Some(above) = above.filter(|above| above.run_serial == obs.parent_run) else {
                continue;
            };
            let known = obs.missed.nothing_but_height() && !above.mixed();
            let several = obs.several_layouts() || above.several_layouts();
            assert!(
                !known || several || !self.places_another(rec.child, obs, above),
                "{:?} is not recorded as {:?} has placed it",
                rec.child,
                rec.parent
            );
        }
    }
}
