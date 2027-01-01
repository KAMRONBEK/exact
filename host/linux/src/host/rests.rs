//! `scroll`, `scrollsnapchange` and `scrollend` in a window that scrolls its content itself. No
//! input says that a wheel or a held key has stopped, so a movement ends when nothing has moved the
//! scroller for [`QUIET`].
use super::*;
use crate::bars::Axis;
use crate::snap::{stops, Stops, QUIET};
use exact_plan::EventKind;
use std::collections::BTreeMap;
use std::time::Instant;

/// The node and generation of the elements on the block and on the inline axis.
type Elements = [Option<(u32, u32)>; 2];

struct Snapped {
    generation: u32,
    elements: Elements,
    /// It has had an element to rest on.
    placed: bool,
}

#[derive(Default)]
pub(super) struct Rests {
    /// The scene whose scrollers were looked at.
    scene: Option<(u64, u64)>,
    /// The generation of each scroller that is moving, and when it last moved.
    moving: BTreeMap<u32, (u32, Instant)>,
    snapped: HashMap<u32, Snapped>,
    /// The generation of each scroller with a `scroll` action, and its last reported offset from
    /// the start of the content.
    told: HashMap<u32, (u32, f32)>,
    /// What a test has the clock read.
    now: Option<Instant>,
}

impl Rests {
    /// A host whose app hears no movement keeps nothing.
    pub fn of(plan: &exact_plan::Plan) -> Option<Box<Self>> {
        use EventKind::*;
        let mut handlers = plan.handlers.iter();
        handlers
            .any(|h| matches!(h.event, Scroll | Scrollend | Scrollsnapchange))
            .then(Box::default)
    }
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    fn generation(&self, node: u32) -> Option<u32> {
        Some(self.snapshot.item(node)?.node.generation)
    }

    pub(super) fn note_move(&mut self, node: u32) {
        let ends = [EventKind::Scrollend, EventKind::Scrollsnapchange];
        let generation = self.generation(node);
        let Some((rests, generation)) = self.rests.as_mut().zip(generation) else {
            return;
        };
        if ends.iter().any(|&end| self.engine.node_hears(node, end)) {
            let now = rests.now.unwrap_or_else(Instant::now);
            rests.moving.insert(node, (generation, now));
        }
    }

    pub(super) fn note_report(&mut self, node: u32, offset: f32, most: f32) {
        // The core drops this report. The offset is told once nothing covers the scroller.
        if self.rests.is_some() && self.engine.drops_scroll(node) {
            return;
        }
        let Some((rests, item)) = self.rests.as_mut().zip(self.snapshot.item(node)) else {
            return;
        };
        let offset = match self.engine.reports_scroll_x(node) {
            true => crate::paint::from_start(&item.node, offset, most),
            false => offset,
        };
        rests.told.insert(node, (item.node.generation, offset));
    }

    /// When the next movement or pull ends, if nothing moves its scroller again. A scroll bar that is
    /// held still moves it.
    pub fn rest_due(&self) -> Option<Instant> {
        let rest = self.movement_due();
        #[cfg(feature = "pull-refresh")]
        let rest = rest
            .into_iter()
            .chain(self.pulls.as_ref().and_then(|pulls| pulls.due()))
            .min();
        rest
    }

    fn movement_due(&self) -> Option<Instant> {
        let held = self.pointing.held_bar();
        let moving = self.rests.as_ref()?.moving.iter();
        let free = moving.filter(|(&node, _)| held != Some(node));
        free.map(|(_, &(_, at))| at + QUIET).min()
    }

    /// Stop the clock that times the end of a movement at `now`.
    #[doc(hidden)]
    pub fn rest_clock(&mut self, now: Instant) {
        if let Some(rests) = &mut self.rests {
            rests.now = Some(now);
        }
        #[cfg(feature = "pull-refresh")]
        if let Some(pulls) = &mut self.pulls {
            pulls.set_clock(now);
        }
    }

    /// Tell the app where its scrollers are once a frame shows it, and which came to rest. Returns
    /// whether an action was told. If it makes a frame due, the others wait until that one shows.
    pub fn report_rests(&mut self) -> Result<bool, String> {
        #[cfg(feature = "pull-refresh")]
        if self.report_pull()? {
            return Ok(true);
        }
        if self.rests.is_none() || self.stale || self.unshown.is_some() || self.awaiting_display {
            return Ok(false);
        }
        if self.look_at_scrollers() {
            self.settle()?;
            return Ok(true);
        }
        let mut told = false;
        while !self.stale {
            let now = self.rests.as_ref().and_then(|rests| rests.now);
            let now = now.unwrap_or_else(Instant::now);
            if self.movement_due().is_none_or(|at| at > now) {
                break;
            }
            let held = self.pointing.held_bar();
            let moving = &mut self.rests.as_mut().unwrap().moving;
            let ended = |(&node, &(_, at)): &(&u32, &(u32, Instant))| {
                held != Some(node) && at + QUIET <= now
            };
            let Some((&node, &(generation, _))) = moving.iter().find(ended) else {
                break;
            };
            moving.remove(&node);
            if self.generation(node) != Some(generation) {
                continue;
            }
            told = true;
            self.tell_snapped(node, generation)?;
            // The first action can have removed the scroller.
            if self.generation(node) == Some(generation) {
                self.engine.terminal_scrollend(node)?;
                self.settle()?;
            }
        }
        Ok(told)
    }

    /// Note on which elements new scrollers start, and report the offsets that the layout changed.
    /// Returns whether a report will run on the next turn.
    fn look_at_scrollers(&mut self) -> bool {
        let scene = (self.snapshot.header.session, self.snapshot.header.revision);
        let rests = self.rests.as_mut().unwrap();
        if rests.scene.replace(scene) == Some(scene) {
            return false;
        }
        let live = |node: u32, generation: u32| {
            let item = self.snapshot.item(node);
            item.is_some_and(|item| item.node.generation == generation)
        };
        rests.moving.retain(|&node, at| live(node, at.0));
        rests.snapped.retain(|&node, at| live(node, at.generation));
        rests.told.retain(|&node, at| live(node, at.0));
        let hearing = |host: &Self, event| match host.engine.hears(event) {
            true => host.engine.observers(&host.snapshot, event),
            false => Vec::new(),
        };
        for (node, generation) in hearing(self, EventKind::Scrollsnapchange) {
            let rests = self.rests.as_ref().unwrap();
            // The first elements of an empty scroller are no change, also during a movement.
            if !rests.snapped.get(&node).is_some_and(|at| at.placed) {
                let stops = stops(&self.snapshot, &self.companion, node);
                let snapped = Snapped {
                    generation,
                    placed: stops.iter().any(|axis| !axis.is_empty()),
                    elements: self.elements(node, &stops),
                };
                self.rests.as_mut().unwrap().snapped.insert(node, snapped);
            }
        }
        let mut posted = false;
        for (node, _) in hearing(self, EventKind::Scroll) {
            let axis = match self.engine.reports_scroll_x(node) {
                true => Axis::Across,
                false => Axis::Down,
            };
            let item = self.snapshot.item(node);
            let Some((item, (at, most, _))) = item.zip(self.extent(node, axis)) else {
                continue;
            };
            let offset = match axis {
                Axis::Across => crate::paint::from_start(&item.node, at, most),
                Axis::Down => at,
            };
            let told = self.rests.as_ref().unwrap().told.get(&node);
            if (offset - told.map_or(0., |told| told.1)).abs() > 0.5 {
                posted |= self.report_offset(node, at, most);
            }
        }
        posted
    }

    fn tell_snapped(&mut self, node: u32, generation: u32) -> Result<(), String> {
        let now = self.elements(node, &stops(&self.snapshot, &self.companion, node));
        let Some(snapped) = self.rests.as_mut().unwrap().snapped.get_mut(&node) else {
            return Ok(());
        };
        if snapped.generation != generation || snapped.elements == now {
            return Ok(());
        }
        snapped.elements = now;
        let nodes = now.map(|element| element.map(|(node, _)| node));
        self.engine.terminal_snapped(node, nodes)?;
        self.settle()
    }

    /// The elements that a scroller rests on.
    fn elements(&self, node: u32, stops: &[Stops; 2]) -> Elements {
        [Axis::Down, Axis::Across].map(|axis| {
            let (at, most, page) = self.extent(node, axis)?;
            let upper = (most + page).into();
            let element = stops[axis as usize].element(at.into(), page.into(), upper)?;
            Some((element, self.generation(element)?))
        })
    }
}
