//! An element that comes back while its exit plays goes on from what it shows (LLP 1063 D4).
use super::*;

/// Where an element with an exit stands. A new mount in the same place is the same element.
#[derive(Clone, PartialEq)]
pub(super) struct Place {
    /// The element around it, also one without a widget. The exit does not outlive it.
    pub around: Element,
    /// Its declaration and the keys around it. A node's number can go to another element.
    pub address: Option<Vec<u8>>,
}

impl Moved {
    fn stands_with(&self, other: &Self) -> bool {
        let addressed = |place: &Place| place.address.is_some();
        self.place.as_deref().is_some_and(addressed) && self.place == other.place
    }
}

impl State {
    /// Start a new box from what its last mount shows in its exit. Returns what has gone.
    pub(super) fn come_back(&mut self, key: u64) -> Vec<Moved> {
        let new = &self.boxes[&key];
        let mut boxes = self.boxes.iter();
        let gone = boxes.find(|(_, m)| m.leaving.is_some() && m.stands_with(new));
        gone.map(|(gone, _)| *gone)
            .map_or_else(Vec::new, |gone| self.turn(gone, key))
    }

    /// The new mount of a box that went and came back in one frame. The frame has placed it
    /// before this one leaves.
    pub(super) fn back(&self, gone: u64) -> Option<u64> {
        let old = self.boxes.get(&gone)?;
        let mut boxes = self.boxes.iter();
        let new = boxes
            .find(|(key, m)| **key != gone && m.new && m.leaving.is_none() && m.stands_with(old));
        new.map(|(key, _)| *key)
    }

    /// The new mount goes on as if the box had stayed. Returns what has gone.
    pub(super) fn stay(&mut self, gone: u64, key: u64) -> Vec<Moved> {
        let played = self.tracks(key);
        self.engine.stay(gone, key);
        self.changed(key, played);
        self.show(key);
        self.drop_exit(gone)
    }

    fn turn(&mut self, gone: u64, key: u64) -> Vec<Moved> {
        let old = &self.boxes[&gone];
        let count = old.exit.0.len();
        // A box with a session start time can move the clock past the end between two frames.
        let end = self.engine.exit_end(gone, count);
        if end.is_some_and(|end| end <= self.engine.now()) {
            return self.release(|_, key, _| key == gone);
        }
        let list = old.list.as_ref().map(|l| l.sample(&self.engine, gone));
        self.engine.turn_exit(gone, count, key, list.as_ref());
        self.drop_exit(gone)
    }

    fn drop_exit(&mut self, gone: u64) -> Vec<Moved> {
        if let Some(ends) = &mut self.ends {
            ends.1.cut(gone);
        }
        self.release(|_, key, _| key == gone)
    }
}
