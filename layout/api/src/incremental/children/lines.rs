//! Whether an edited text that breaks its own lines leaves the widths around it as they are.
use super::*;

impl LayoutJob {
    /// Whether a text that breaks its own lines answers for its content widths as before the edit.
    /// Its cache holds that answer.
    pub(super) fn keeps_widths_of_lines(&mut self, node: NodeKey, _above: NodeKey) -> bool {
        if !self.registry.beside_fast_paths
            || self.state.txn.other_dirty
            || self.tree.text(node).is_empty()
            || !self.tree.children(node).is_empty()
            || !self.has_one_question_of_widths(node)
        {
            return false;
        }
        let cache = self.state.caches.get(&node);
        let accepted = (self.state.caches.observation(&node)).and_then(ObservedNode::accepted);
        let (Some(cache), Some(accepted)) = (cache, accepted) else {
            return false;
        };
        let (space, epoch) = self.state.arena.with(accepted, |f| f.key);
        let mut input = IntrinsicInput {
            epoch,
            env: self.state.arena.space(space).env,
            ..IntrinsicInput::new(HeightKnown::First)
        };
        let solver = self.tree.style(node).display.child_solver();
        let was = cache.widths(solver, &mut input);
        let Some((was, _)) = was.filter(|_| epoch != self.tree.epoch(node)) else {
            return false;
        };
        let same = self.widths_of_lines(node, solver, input) == Some(was);
        // Another text of the turn can change the widths around it, and then tells so itself.
        #[cfg(debug_assertions)]
        if same && self.state.txn.edits_one_text() {
            let before = (self.state.widths_asked_alone, self.state.txn.spent_alone);
            assert_ne!(self.asks_as_wide(&mut { _above }), Some(false));
            (self.state.widths_asked_alone, self.state.txn.spent_alone) = before;
        }
        same
    }
}
