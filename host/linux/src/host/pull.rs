//! Pull to refresh in a window that paints itself (LLP 1271.005 D16). A finger says when it lifts.
//! A touchpad does not, so its pull ends when it rests for [`QUIET`].
use super::*;
use crate::{snap::QUIET, travel::Travel};
use std::time::Instant;

/// Whether an app has `refresh` or `refreshing`.
pub fn uses(plan: &exact_plan::Plan) -> bool {
    exact_core_link::plan_uses_refresh(plan)
}

/// What moves a pull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Puller {
    Finger,
    /// The finger lifted. Momentum can still scroll the page.
    Lifted,
    Touchpad,
}

struct Pull {
    node: u32,
    generation: u32,
    travel: Travel,
    /// When a touchpad last moved it.
    at: Option<Instant>,
}

/// The refresh indicators borrowed by a paint view.
#[derive(Default)]
pub struct Pulls {
    pull: Option<Pull>,
    /// The scrollers whose `refreshing` is true.
    busy: Vec<u32>,
    /// The last turn of a touchpad, which tells a new swipe from the momentum of an old one.
    swiped: Option<Instant>,
    /// What a test has the clock read.
    now: Option<Instant>,
}

impl Pulls {
    /// A host whose app has no pull keeps nothing.
    pub(super) fn of(plan: &exact_plan::Plan) -> Option<Box<Self>> {
        uses(plan).then(Box::default)
    }

    fn now(&self) -> Instant {
        self.now.unwrap_or_else(Instant::now)
    }

    pub(super) fn set_clock(&mut self, now: Instant) {
        self.now = Some(now);
    }

    /// When a touchpad that stays still ends its pull.
    pub(super) fn due(&self) -> Option<Instant> {
        Some(self.pull.as_ref()?.at? + QUIET)
    }

    /// How far the sign of a scroller is out, from 0 to 1, if it shows one.
    pub(crate) fn sign(&self, node: u32) -> Option<f32> {
        let pull = self.pull.as_ref().filter(|pull| pull.node == node);
        let busy = self.busy.contains(&node).then_some(1.);
        busy.or_else(|| Some(pull?.travel.part().min(1.)))
    }
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// A finger or a touchpad moved the content under a point by `by` pixels, down when positive.
    /// At the top a move up pulls the sign out. Returns false for a move that scrolls instead.
    pub fn pull(&mut self, x: f32, y: f32, by: f32, puller: Puller) -> Result<bool, String> {
        let takes = self.takes_pull(x, y, by, puller);
        self.note_swipe(puller);
        if takes {
            self.move_pull(x, y, by, puller);
        } else if puller == Puller::Lifted {
            self.end_pull()?;
        }
        Ok(takes)
    }

    /// Whether [`Self::pull`] moves the sign, and not the content.
    pub fn takes_pull(&self, x: f32, y: f32, by: f32, puller: Puller) -> bool {
        let Some(pulls) = &self.pulls else {
            return false;
        };
        if puller == Puller::Lifted {
            return false;
        }
        if pulls.pull.is_some() {
            return true;
        }
        let rested = |at: Instant| pulls.now().saturating_duration_since(at) >= QUIET;
        by < 0.
            && (puller == Puller::Finger || pulls.swiped.is_none_or(rested))
            && self.pulled(x, y).is_some()
    }

    /// Keep when a touchpad last turned.
    pub fn note_swipe(&mut self, puller: Puller) {
        if let Some(pulls) = self.pulls.as_mut().filter(|_| puller == Puller::Touchpad) {
            pulls.swiped = Some(pulls.now());
        }
    }

    fn move_pull(&mut self, x: f32, y: f32, by: f32, puller: Puller) {
        let begins = || {
            let node = self.pulled(x, y)?;
            Some(Pull {
                node,
                generation: self.snapshot.item(node)?.node.generation,
                travel: Travel::default(),
                at: None,
            })
        };
        let pulls = self.pulls.as_ref();
        let begun = pulls
            .filter(|pulls| pulls.pull.is_none())
            .and_then(|_| begins());
        let Some(pulls) = &mut self.pulls else {
            return;
        };
        pulls.pull = pulls.pull.take().or(begun).and_then(|mut pull| {
            pull.travel = pull.travel.plus(-by)?;
            pull.at = pulls.swiped.filter(|_| puller == Puller::Touchpad);
            Some(pull)
        });
        self.stale = true;
    }

    /// The innermost scroller under a point that a pull refreshes. It and each scroller in it
    /// there are at the top.
    fn pulled(&self, x: f32, y: f32) -> Option<u32> {
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let mut ports = self.ports_at(x, y).rev().map(|port| port.node);
        let top = ports.next()?;
        std::iter::once(top)
            .chain(ports.filter(|&node| self.inside(top, node)))
            .take_while(|&node| self.offset(node) <= 0.)
            .find(|&node| self.refreshes(node))
    }

    pub fn has_pulls(&self) -> bool {
        self.pulls.is_some()
    }

    /// Whether a finger pulls this scroller, or could before its refresh began.
    pub fn hears_refresh(&self, node: u32) -> bool {
        let pull = self.engine.pull_state(node);
        pull.busy || pull.pulls
    }

    /// Whether an element follows the press of a finger.
    #[cfg(feature = "pointer-events")]
    pub fn follows_pointer(&self, node: u32) -> bool {
        self.handlers(node).any()
    }

    /// Whether a finger drags something in this control: the thumb of a slider or a selection.
    pub fn drags(&self, node: u32) -> bool {
        self.enabled(node) && (self.editable(node) || self.kind(node) == Some(Kind::Range))
    }

    fn refreshes(&self, node: u32) -> bool {
        self.enabled(node) && !self.inert(node) && self.engine.pull_state(node).pulls
    }

    /// The pull ended, by a release or by a touchpad that rests.
    fn end_pull(&mut self) -> Result<(), String> {
        let Some(pull) = self.pulls.as_mut().and_then(|pulls| pulls.pull.take()) else {
            return Ok(());
        };
        self.stale = true;
        let item = self.snapshot.item(pull.node);
        let lives = item.is_some_and(|item| item.node.generation == pull.generation);
        if pull.travel.part() >= 1. && lives && self.refreshes(pull.node) {
            self.engine.terminal_refresh(pull.node)?;
        }
        self.settle()
    }

    /// The window lost the finger.
    pub fn drop_pull(&mut self) {
        let pull = self.pulls.as_mut().and_then(|pulls| pulls.pull.take());
        self.stale |= pull.is_some();
    }

    /// End the pull of a touchpad that rested. Returns whether there was one.
    pub(super) fn report_pull(&mut self) -> Result<bool, String> {
        let pulls = self.pulls.as_ref();
        let ended = pulls.is_some_and(|pulls| pulls.due().is_some_and(|at| at <= pulls.now()));
        if ended {
            self.end_pull()?;
        }
        Ok(ended)
    }

    /// F5: refresh the innermost scroller around the focus or, without a focus, the first in view.
    pub(super) fn refresh_by_key(&mut self) -> Result<(), String> {
        if self.pulls.is_none() {
            return Ok(());
        }
        let ports = || self.presented.iter().flat_map(|frame| &frame.scrollers);
        let seen = |node: u32| ports().any(|port| port.node == node && !port.port.is_empty());
        let node = match self.live_focus() {
            Some(focus) => std::iter::successors(Some(focus), |&node| self.snapshot.parent(node))
                .find(|&node| seen(node) && self.refreshes(node)),
            None => ports()
                .map(|port| port.node)
                .find(|&node| seen(node) && self.refreshes(node)),
        };
        match node {
            Some(node) => self.engine.terminal_refresh(node),
            None => Ok(()),
        }
    }

    /// Show the sign of each scroller whose `refreshing` is true. A change of it can leave the
    /// scene as it was.
    pub(super) fn follow_refreshing(&mut self) {
        let Some(pulls) = &mut self.pulls else {
            return;
        };
        let states = self.engine.pull_states(&self.snapshot);
        let busy: Vec<u32> = states.iter().filter(|(_, s)| s.busy).map(|s| s.0).collect();
        if pulls.busy != busy {
            pulls.busy = busy;
            self.stale = true;
        }
    }
}
