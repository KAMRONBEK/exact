//! Asks of `live` sources that the screen does not wait for (LLP 1016.004).
use super::*;
use exact_core::door::{CapabilityClass, Completion};
use exact_core_data::feeds::{Heard, Hearing, Tagged};
use exact_core_data::{Capability, Target, Work};

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Ask feed `index` again. Nothing on screen changes, so no settlement runs.
    pub(super) fn ask_feed(&mut self, index: usize) -> Result<Vec<SlotsId>, ActionError> {
        let work = self
            .data()
            .and_then(|data| data.feed_work(&self.plan, index));
        let work = work.ok_or(ActionError::MissingRouter)?;
        self.send_feed(index, Some(work))?;
        Ok(Vec::new())
    }

    /// Replace the ask of feed `index`, or only cancel it.
    fn send_feed(&mut self, index: usize, work: Option<Work>) -> Result<(), ActionError> {
        let (core, asks) = (&mut self.core, work.is_some());
        let data = self.state.as_mut().and_then(|s| s.data.as_deref_mut());
        let data = data.ok_or(ActionError::MissingRouter)?;
        data.ask_feed(&self.plan, index, work, self.now_ms, &mut |old| {
            core.turn(|turn| {
                if let Some(old) = old {
                    turn.cancel_work(old)?;
                }
                asks.then(|| turn.issue_work()).transpose()
            })
        })
        .map_err(ActionError::Core)
    }

    fn feed(&self, target: Target) -> Option<(&dyn exact_core_data::Book, usize)> {
        match target {
            Target::Resource(index) => Some((self.data()?, index)),
            _ => None,
        }
    }

    /// What a reply to `target` with this answer is; none when its source is not live. `same`
    /// is a status that says the answer on screen still holds.
    pub fn hearing(&self, target: Target, answer: Option<Tagged>, same: bool) -> Option<Hearing> {
        let (data, index) = self.feed(target)?;
        data.feed_hearing(index, answer, same)
    }

    /// Whether resource `index` already holds `answer`.
    pub fn shows(&self, index: usize, answer: &Value) -> bool {
        (self.resource_value(index)).is_some_and(|v| exact_core_eval::equivalent(v, answer))
    }

    /// Whether a reply to `target` is kept from the screen: the `same` answer again, or a
    /// failure that may pass.
    pub fn hides_reply(&self, target: Target, same: bool) -> bool {
        self.feed(target)
            .is_some_and(|(data, index)| data.feed_hides(index, same))
    }

    /// Spend `cap` at `now` and leave the resource as it is.
    pub fn pass_over(&mut self, cap: Capability, now: Option<f64>) -> Result<(), ActionError> {
        self.sampled(now, ActionError::MissingRouter, |s| {
            let completion = Completion {
                class: CapabilityClass::Resource,
                seq: None,
            };
            (s.core.deliver(cap.record(), completion, |_| Ok(()))).map_err(ActionError::Core)?;
            if let Some(data) = s.data_mut() {
                data.spent(cap, None, Err(None));
            }
            Ok(())
        })
    }

    /// Schedule the ask that follows a reply to `target`, `shared` when it came over HTTP/2 or 3.
    pub fn heard(&mut self, target: Target, heard: Heard<'_>, shared: bool) {
        let now = self.now_ms;
        let data = self.state.as_mut().and_then(|s| s.data.as_deref_mut());
        if let (Target::Resource(index), Some(data)) = (target, data) {
            data.feed_heard(&self.plan, index, heard, shared, now);
        }
    }

    /// Stop asking while the page is hidden, and ask at once when it or its focus returns. The
    /// server holds nothing for a hidden page. Answers whether the next deadline moved.
    pub fn show_feeds(&mut self, hidden: bool, focused: bool) -> bool {
        let now = self.now_ms;
        let moved = (self.data_mut()).is_some_and(|data| data.show_feeds(hidden, focused, now));
        if hidden {
            self.pause_feeds();
        }
        moved
    }

    pub(super) fn pause_feeds(&mut self) {
        while let Some(index) = self.data().and_then(|data| data.feed_held()) {
            if self.send_feed(index, None).is_err() {
                break;
            }
        }
    }
}
